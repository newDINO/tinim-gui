//! Input translation from winit's [`WindowEvent`] to [`tinim_gui::RawInput`].
//!
//! The mouse and every touch contact are forwarded as independent pointers with stable ids.
//! Touch contacts press on `Started`, move while held, and release on `Ended` or `Cancelled`;
//! touch dragging is not converted into wheel scrolling here.
//!
//! On native platforms, IME events are forwarded as composition state and committed text, and
//! [`PlatformOutput::ime`] enables IME input while a text widget is focused and positions the
//! candidate window at its caret.
//!
//! winit 0.30's web backend does not implement IME requests and does not emit [`WindowEvent::Ime`],
//! so on the web this crate cannot open a mobile soft keyboard or forward composition events.
//! Browsers only open the keyboard for a focused editable DOM element; a workaround requires a
//! hidden `<input>` or `contenteditable` bridge outside winit. See the repository README for
//! details.
//!
//! This crate does not create a window, a wgpu surface or an event loop. The application owns
//! those and forwards events here; see the `tinim-demo-native` and `tinim-demo-web` crates.
//!
//! [`WinitPlatform`] combines the input, output and clipboard integrations. With the `clipboard`
//! feature it reads the system clipboard on Ctrl/Cmd+V when the previous frame reported
//! [`PlatformOutput::text_input_focused`], and writes [`PlatformOutput::copy_text`] after building
//! a frame. Native targets use `copypasta`; wasm targets use the browser Clipboard API.
//!
//! On Linux, the `x11` feature enables copypasta's X11 backend and the `wayland` feature enables
//! its Wayland backend. Copypasta's own default features stay disabled so X11-only builds do not
//! pull in its Wayland dependencies, and Wayland-only builds do not pull in X11. The backend is
//! selected at runtime from the window's display handle. Without either feature, `Clipboard` is a
//! no-op.

use std::ops::Range;

use tinim_gui::{
    CursorIcon, ImeInput, ImeOutput, Key, KeyEvent, KeyState, Modifiers, PlatformOutput, PointerId,
    PointerSnapshot, PointerKind, Pos2, RawInput, Rect, Vec2, pos2, vec2,
};
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::window::{CursorIcon as WinitCursorIcon, Window};

#[cfg(feature = "clipboard")]
mod clipboard;

#[cfg(feature = "clipboard")]
pub use clipboard::Clipboard;

/// One wheel line is translated to this many logical points.
const LINE_HEIGHT: f32 = 50.0;

/// Applies the platform output of a frame to a winit window.
///
/// Each part is applied through its own state, so outputs such as the cursor and IME state stay
/// independent instead of turning this into one monolithic handler. Create one `WinitOutput` per
/// window.
#[derive(Debug, Default)]
pub struct WinitOutput {
    cursor: CursorState,
    ime: ImeState,
}

impl WinitOutput {
    /// Applies `output` to `window`.
    ///
    /// Only values that differ from the previously applied state reach the platform.
    pub fn apply(&mut self, window: &Window, output: &PlatformOutput) {
        self.cursor.apply(window, output.cursor_icon);
        self.ime.apply(window, output.ime);
    }

    /// Forgets the applied state so the next [`WinitOutput::apply`] updates the window even when
    /// nothing changed. Use this after the platform may have reset its state.
    pub fn invalidate(&mut self) {
        self.cursor.invalidate();
        self.ime.invalidate();
    }
}

/// Applies the cursor requested by [`PlatformOutput::cursor_icon`] to a winit window.
///
/// The requested icon is compared with the last applied icon so the platform cursor is only
/// changed when it actually differs. Create one `CursorState` per window.
#[derive(Debug, Default)]
pub struct CursorState {
    current: CursorIcon,
    /// Forces the next apply even when the requested icon equals `current`.
    dirty: bool,
}

impl CursorState {
    /// Applies `icon` when it differs from the icon applied previously.
    pub fn apply(&mut self, window: &Window, icon: CursorIcon) {
        if !self.dirty && self.current == icon {
            return;
        }
        window.set_cursor(cursor_icon(icon));
        self.current = icon;
        self.dirty = false;
    }

    /// Forgets the last applied icon, forcing the next [`CursorState::apply`] to update the
    /// window. Use this after the platform may have reset the cursor, or when reusing the state
    /// with a different window.
    pub fn invalidate(&mut self) {
        self.dirty = true;
    }
}

/// Converts a backend-neutral [`CursorIcon`] to winit's cursor icon.
pub fn cursor_icon(icon: CursorIcon) -> WinitCursorIcon {
    match icon {
        CursorIcon::Default => WinitCursorIcon::Default,
        CursorIcon::Pointer => WinitCursorIcon::Pointer,
        CursorIcon::Text => WinitCursorIcon::Text,
        CursorIcon::ResizeHorizontal => WinitCursorIcon::EwResize,
    }
}

/// Applies IME state requested by [`PlatformOutput::ime`].
///
/// IME input is enabled while a text input is focused and disabled otherwise. The cursor area is
/// kept in logical points and only forwarded when it moves, so the candidate window follows the
/// caret without redundant platform calls.
#[derive(Debug, Default)]
struct ImeState {
    enabled: bool,
    cursor_rect: Option<Rect>,
    /// Forces the next apply even when the requested state equals `enabled`/`cursor_rect`.
    dirty: bool,
}

impl ImeState {
    fn apply(&mut self, window: &Window, output: Option<ImeOutput>) {
        match output {
            Some(ime) => {
                if self.dirty || !self.enabled {
                    window.set_ime_allowed(true);
                    self.enabled = true;
                }
                if self.dirty || self.cursor_rect != Some(ime.cursor_rect) {
                    window.set_ime_cursor_area(
                        LogicalPosition::new(
                            ime.cursor_rect.min.x as f64,
                            ime.cursor_rect.min.y as f64,
                        ),
                        LogicalSize::new(
                            ime.cursor_rect.width() as f64,
                            ime.cursor_rect.height() as f64,
                        ),
                    );
                    self.cursor_rect = Some(ime.cursor_rect);
                }
            }
            None => {
                if self.dirty || self.enabled {
                    window.set_ime_allowed(false);
                    self.enabled = false;
                    self.cursor_rect = None;
                }
            }
        }
        self.dirty = false;
    }

    fn invalidate(&mut self) {
        self.dirty = true;
    }
}

/// One tracked pointer in the winit input adapter.
#[derive(Clone, Debug)]
struct PointerEntry {
    id: PointerId,
    kind: PointerKind,
    /// The winit touch id for touch contacts; `None` for the mouse.
    touch_id: Option<u64>,
    pos: Option<Pos2>,
    down: bool,
    pressed: bool,
    released: bool,
    delta: Vec2,
    remove_after_take: bool,
}

impl PointerEntry {
    fn mouse() -> Self {
        Self {
            id: PointerId::MOUSE,
            kind: PointerKind::Mouse,
            touch_id: None,
            pos: None,
            down: false,
            pressed: false,
            released: false,
            delta: Vec2::ZERO,
            remove_after_take: false,
        }
    }

    fn touch(id: PointerId, touch_id: u64, pos: Pos2) -> Self {
        Self {
            id,
            kind: PointerKind::Touch,
            touch_id: Some(touch_id),
            pos: Some(pos),
            down: true,
            pressed: true,
            released: false,
            delta: Vec2::ZERO,
            remove_after_take: false,
        }
    }

    fn update_position(&mut self, pos: Pos2) {
        if let Some(old) = self.pos {
            self.delta += pos - old;
        }
        self.pos = Some(pos);
    }
}

/// Accumulates winit events until the next frame.
#[derive(Debug)]
pub struct WinitInput {
    scale_factor: f32,
    pointers: Vec<PointerEntry>,
    next_pointer_id: u64,
    scroll: Vec2,
    modifiers: Modifiers,
    text: String,
    keys: Vec<KeyEvent>,
    /// Composition string currently shown by the IME, if any.
    ime_preedit: String,
    /// Cursor range within `ime_preedit` reported by the IME.
    ime_preedit_selection: Option<Range<usize>>,
    /// Text committed by the IME since the previous [`Self::take`].
    ime_commit: String,
    /// Timestamp of the previous [`Self::take`], used to report the frame duration.
    last_frame: web_time::Instant,
}

impl Default for WinitInput {
    fn default() -> Self {
        Self::new(1.0)
    }
}

impl WinitInput {
    /// `scale_factor` is physical pixels per logical point, usually `window.scale_factor()`.
    pub fn new(scale_factor: f32) -> Self {
        Self {
            scale_factor: sanitize_scale(scale_factor),
            pointers: vec![PointerEntry::mouse()],
            next_pointer_id: 1,
            scroll: Vec2::ZERO,
            modifiers: Modifiers::default(),
            text: String::new(),
            keys: Vec::new(),
            ime_preedit: String::new(),
            ime_preedit_selection: None,
            ime_commit: String::new(),
            last_frame: web_time::Instant::now(),
        }
    }

    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    /// The modifier keys currently held.
    pub fn modifiers(&self) -> Modifiers {
        self.modifiers
    }

    /// Feed one window event. Events not related to input are ignored.
    pub fn on_window_event(&mut self, event: &WindowEvent) {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let pos = pos2(
                    position.x as f32 / self.scale_factor,
                    position.y as f32 / self.scale_factor,
                );
                self.pointers[0].update_position(pos);
            }
            WindowEvent::CursorLeft { .. } => {
                self.pointers[0].pos = None;
            }
            WindowEvent::MouseInput { state, button, .. } if *button == MouseButton::Left => {
                let mouse = &mut self.pointers[0];
                match state {
                    ElementState::Pressed => {
                        if !mouse.down {
                            mouse.pressed = true;
                        }
                        mouse.down = true;
                    }
                    ElementState::Released => {
                        if mouse.down {
                            mouse.released = true;
                        }
                        mouse.down = false;
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.scroll += match delta {
                    MouseScrollDelta::LineDelta(x, y) => vec2(x * LINE_HEIGHT, y * LINE_HEIGHT),
                    MouseScrollDelta::PixelDelta(position) => vec2(
                        position.x as f32 / self.scale_factor,
                        position.y as f32 / self.scale_factor,
                    ),
                };
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                let state = modifiers.state();
                self.modifiers = Modifiers {
                    shift: state.shift_key(),
                    ctrl: state.control_key(),
                    alt: state.alt_key(),
                    logo: state.super_key(),
                };
            }
            WindowEvent::KeyboardInput { event, .. } => {
                self.on_key_event(
                    &event.logical_key,
                    event.text.as_deref(),
                    event.state,
                    event.repeat,
                );
            }
            WindowEvent::Ime(ime) => self.on_ime(ime),
            WindowEvent::Touch(touch) => self.on_touch(touch),
            WindowEvent::Focused(false) => {
                let mouse = &mut self.pointers[0];
                mouse.down = false;
                mouse.pressed = false;
                mouse.released = false;
                mouse.delta = Vec2::ZERO;
                self.pointers.retain(|pointer| pointer.touch_id.is_none());
                self.ime_preedit.clear();
                self.ime_preedit_selection = None;
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale_factor = sanitize_scale(*scale_factor as f32);
                // The old logical pointer positions are no longer meaningful.
                let mouse = &mut self.pointers[0];
                mouse.pos = None;
                mouse.down = false;
                mouse.pressed = false;
                mouse.released = false;
                mouse.delta = Vec2::ZERO;
                self.pointers.retain(|pointer| pointer.touch_id.is_none());
            }
            _ => {}
        }
    }

    /// Translates one touch contact into a pointer with its own id. Multiple contacts remain
    /// independent and can drive different widgets in the same frame.
    fn on_touch(&mut self, touch: &winit::event::Touch) {
        let position = pos2(
            touch.location.x as f32 / self.scale_factor,
            touch.location.y as f32 / self.scale_factor,
        );

        match touch.phase {
            TouchPhase::Started => {
                if let Some(pointer) = self
                    .pointers
                    .iter_mut()
                    .find(|pointer| pointer.touch_id == Some(touch.id))
                {
                    pointer.update_position(position);
                    return;
                }
                let id = PointerId(self.next_pointer_id);
                self.next_pointer_id = self.next_pointer_id.wrapping_add(1).max(1);
                self.pointers
                    .push(PointerEntry::touch(id, touch.id, position));
            }
            TouchPhase::Moved => {
                if let Some(pointer) = self
                    .pointers
                    .iter_mut()
                    .find(|pointer| pointer.touch_id == Some(touch.id))
                {
                    pointer.update_position(position);
                }
            }
            TouchPhase::Ended => {
                if let Some(pointer) = self
                    .pointers
                    .iter_mut()
                    .find(|pointer| pointer.touch_id == Some(touch.id))
                {
                    pointer.update_position(position);
                    pointer.down = false;
                    pointer.released = true;
                    pointer.remove_after_take = true;
                }
            }
            TouchPhase::Cancelled => {
                if let Some(pointer) = self
                    .pointers
                    .iter_mut()
                    .find(|pointer| pointer.touch_id == Some(touch.id))
                {
                    // A cancelled contact must not look like a press or a completed tap.
                    pointer.pos = None;
                    pointer.down = false;
                    pointer.pressed = false;
                    pointer.released = true;
                    pointer.remove_after_take = true;
                }
            }
        }
    }

    /// Handles one key press or release. Kept separate from [`Self::on_window_event`] so tests
    /// can feed logical keys without constructing winit's `KeyEvent`, which has private fields.
    fn on_key_event(
        &mut self,
        logical_key: &winit::keyboard::Key,
        text: Option<&str>,
        state: ElementState,
        repeat: bool,
    ) {
        if let Some(key) = translate_key(logical_key) {
            // Repeats are useful for held Backspace/Delete/arrow keys.
            self.keys.push(KeyEvent {
                key,
                state: match state {
                    ElementState::Pressed => KeyState::Pressed,
                    ElementState::Released => KeyState::Released,
                },
                repeat,
            });
        }
        if state == ElementState::Pressed
            && !repeat
            && let Some(text) = text
        {
            // Enter, Backspace and friends may carry control characters as text.
            self.text.extend(text.chars().filter(|ch| !ch.is_control()));
        }
    }

    /// Updates the composition state from one IME event.
    ///
    /// `Preedit` replaces the current composition. `Commit` ends it and queues the committed text
    /// for the next [`Self::take`]; winit usually sends an empty preedit before a commit, but
    /// platforms that do not are handled here as well.
    fn on_ime(&mut self, ime: &Ime) {
        match ime {
            Ime::Enabled | Ime::Disabled => {
                self.ime_preedit.clear();
                self.ime_preedit_selection = None;
            }
            Ime::Preedit(text, cursor) => {
                self.ime_preedit.clone_from(text);
                self.ime_preedit_selection = cursor.map(|(start, end)| start..end);
            }
            Ime::Commit(text) => {
                self.ime_preedit.clear();
                self.ime_preedit_selection = None;
                self.ime_commit.push_str(text);
            }
        }
    }

    /// Takes this frame's input. Edges, deltas, scroll and text are cleared; pointer positions,
    /// held state and modifiers are kept.
    pub fn take(&mut self) -> RawInput {
        let now = web_time::Instant::now();
        // Clamp the step so a stalled tab does not make animations jump.
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0001, 0.1);
        self.last_frame = now;

        let pointers = self
            .pointers
            .iter()
            .filter(|pointer| {
                pointer.pos.is_some() || pointer.down || pointer.pressed || pointer.released
            })
            .map(|pointer| PointerSnapshot {
                id: pointer.id,
                kind: pointer.kind,
                pos: pointer.pos,
                down: pointer.down,
                pressed: pointer.pressed,
                released: pointer.released,
                delta: pointer.delta,
            })
            .collect();

        for pointer in &mut self.pointers {
            pointer.pressed = false;
            pointer.released = false;
            pointer.delta = Vec2::ZERO;
        }
        self.pointers.retain(|pointer| !pointer.remove_after_take);

        RawInput {
            pointers,
            scroll: std::mem::take(&mut self.scroll),
            modifiers: self.modifiers,
            text: std::mem::take(&mut self.text),
            ime: ImeInput {
                preedit: self.ime_preedit.clone(),
                preedit_selection: self.ime_preedit_selection.clone(),
                commit: std::mem::take(&mut self.ime_commit),
            },
            keys: std::mem::take(&mut self.keys),
            pasted_text: None,
            dt,
        }
    }
}

/// A winit window's input, output and clipboard integration.
///
/// This keeps the platform-specific clipboard handling out of the application: events go through
/// [`WinitPlatform::on_window_event`], [`WinitPlatform::take_input`] supplies the frame's
/// [`RawInput`] (including pasted text) and [`WinitPlatform::apply_output`] applies the frame's
/// [`PlatformOutput`].
///
/// With the `clipboard` feature, a paste shortcut is only read while the previous frame reported
/// [`PlatformOutput::text_input_focused`]. That keeps Ctrl/Cmd+V from touching the clipboard when
/// no text input is active and starts browser reads from the keyboard event, where user activation
/// is still valid.
pub struct WinitPlatform {
    input: WinitInput,
    output: WinitOutput,
    #[cfg(feature = "clipboard")]
    clipboard: Clipboard,
    #[cfg(feature = "clipboard")]
    text_input_focused: bool,
}

impl WinitPlatform {
    /// `window` supplies the scale factor and, with the `clipboard` and `wayland` features, the
    /// display handle used to create the system clipboard.
    pub fn new(window: &std::sync::Arc<Window>) -> Self {
        Self {
            input: WinitInput::new(window.scale_factor() as f32),
            output: WinitOutput::default(),
            #[cfg(feature = "clipboard")]
            clipboard: Clipboard::new(window),
            #[cfg(feature = "clipboard")]
            text_input_focused: false,
        }
    }

    /// Physical pixels per logical point.
    pub fn scale_factor(&self) -> f32 {
        self.input.scale_factor()
    }

    /// Feed one window event before building the next frame.
    pub fn on_window_event(&mut self, event: &WindowEvent) {
        #[cfg(feature = "clipboard")]
        if self.text_input_focused && is_paste_shortcut(event, self.input.modifiers()) {
            self.clipboard.request_read();
        }

        self.input.on_window_event(event);
    }

    /// Takes this frame's input.
    ///
    /// The returned [`RawInput::pasted_text`] contains clipboard text requested by an earlier
    /// frame, if any. Browser reads may complete after this call and arrive next frame.
    pub fn take_input(&mut self) -> RawInput {
        #[cfg(feature = "clipboard")]
        let mut input = self.input.take();
        #[cfg(not(feature = "clipboard"))]
        let input = self.input.take();

        #[cfg(feature = "clipboard")]
        {
            input.pasted_text = self.clipboard.take_read();
        }
        input
    }

    /// Applies the frame's platform output to `window`.
    pub fn apply_output(&mut self, window: &Window, output: &PlatformOutput) {
        self.output.apply(window, output);

        #[cfg(feature = "clipboard")]
        {
            if let Some(text) = output.copy_text.as_deref() {
                self.clipboard.write(text);
            }
            self.text_input_focused = output.text_input_focused;
        }
    }
}

/// Whether `event` is the start of a Ctrl/Cmd+V paste.
#[cfg(feature = "clipboard")]
fn is_paste_shortcut(event: &WindowEvent, modifiers: Modifiers) -> bool {
    let WindowEvent::KeyboardInput { event, .. } = event else {
        return false;
    };
    event.state == ElementState::Pressed
        && !event.repeat
        && modifiers.command()
        && matches!(
            &event.logical_key,
            winit::keyboard::Key::Character(text) if text.eq_ignore_ascii_case("v")
        )
}

/// Translates a winit logical key into the subset the GUI understands.
fn translate_key(key: &winit::keyboard::Key) -> Option<Key> {
    use winit::keyboard::{Key as WinitKey, NamedKey};

    match key {
        WinitKey::Named(NamedKey::Backspace) => Some(Key::Backspace),
        WinitKey::Named(NamedKey::Delete) => Some(Key::Delete),
        WinitKey::Named(NamedKey::Enter) => Some(Key::Enter),
        WinitKey::Named(NamedKey::Escape) => Some(Key::Escape),
        WinitKey::Named(NamedKey::Tab) => Some(Key::Tab),
        WinitKey::Named(NamedKey::ArrowLeft) => Some(Key::ArrowLeft),
        WinitKey::Named(NamedKey::ArrowRight) => Some(Key::ArrowRight),
        WinitKey::Named(NamedKey::ArrowUp) => Some(Key::ArrowUp),
        WinitKey::Named(NamedKey::ArrowDown) => Some(Key::ArrowDown),
        WinitKey::Named(NamedKey::Home) => Some(Key::Home),
        WinitKey::Named(NamedKey::End) => Some(Key::End),
        WinitKey::Character(text) => text
            .chars()
            .next()
            .map(|ch| Key::Character(ch.to_ascii_lowercase())),
        _ => None,
    }
}

fn sanitize_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

pub use winit;

#[cfg(test)]
mod tests {
    use super::*;
    use winit::dpi::PhysicalPosition;
    use winit::event::{DeviceId, Touch};
    use winit::keyboard::{Key as WinitKey, NamedKey};

    fn touch(id: u64, phase: TouchPhase, x: f64, y: f64) -> WindowEvent {
        WindowEvent::Touch(Touch {
            device_id: DeviceId::dummy(),
            phase,
            location: PhysicalPosition::new(x, y),
            force: None,
            id,
        })
    }

    fn find_pointer<'a>(frame: &'a RawInput, kind: PointerKind, pos: Pos2) -> &'a PointerSnapshot {
        frame
            .pointers
            .iter()
            .find(|pointer| pointer.kind == kind && pointer.pos == Some(pos))
            .expect("pointer not found in frame")
    }

    #[test]
    fn touch_presses_on_start_and_releases_on_end() {
        let mut input = WinitInput::new(1.0);

        input.on_window_event(&touch(7, TouchPhase::Started, 10.0, 20.0));
        let frame = input.take();
        assert_eq!(frame.pointers.len(), 1);
        let pointer = &frame.pointers[0];
        assert_eq!(pointer.kind, PointerKind::Touch);
        assert_eq!(pointer.pos, Some(pos2(10.0, 20.0)));
        assert!(pointer.down);
        assert!(pointer.pressed);
        assert!(!pointer.released);

        // The press edge is reported once while the finger remains down.
        let frame = input.take();
        let pointer = &frame.pointers[0];
        assert!(pointer.down);
        assert!(!pointer.pressed);
        assert!(!pointer.released);

        input.on_window_event(&touch(7, TouchPhase::Ended, 10.0, 20.0));
        let frame = input.take();
        let pointer = &frame.pointers[0];
        assert_eq!(pointer.pos, Some(pos2(10.0, 20.0)));
        assert!(!pointer.down);
        assert!(!pointer.pressed);
        assert!(pointer.released);
        assert_eq!(frame.scroll, Vec2::ZERO);

        // The ended contact is removed after its release frame.
        let frame = input.take();
        assert!(frame.pointers.is_empty());
    }

    #[test]
    fn dragging_moves_the_touch_pointer_without_wheel_scroll() {
        let mut input = WinitInput::new(1.0);

        input.on_window_event(&touch(7, TouchPhase::Started, 100.0, 100.0));
        input.take();

        input.on_window_event(&touch(7, TouchPhase::Moved, 100.0, 80.0));
        let frame = input.take();
        assert_eq!(frame.scroll, Vec2::ZERO);
        assert!(frame.dt > 0.0 && frame.dt <= 0.1);
        let pointer = &frame.pointers[0];
        assert_eq!(pointer.pos, Some(pos2(100.0, 80.0)));
        assert_eq!(pointer.delta, vec2(0.0, -20.0));
        assert!(pointer.down);
        assert!(!pointer.pressed);

        input.on_window_event(&touch(7, TouchPhase::Moved, 100.0, 60.0));
        let frame = input.take();
        assert_eq!(frame.scroll, Vec2::ZERO);
        assert_eq!(frame.pointers[0].delta, vec2(0.0, -20.0));

        input.on_window_event(&touch(7, TouchPhase::Ended, 100.0, 60.0));
        let frame = input.take();
        let pointer = &frame.pointers[0];
        assert!(!pointer.down);
        assert!(!pointer.pressed);
        assert!(pointer.released);
    }

    #[test]
    fn touch_coordinates_are_logical_points() {
        let mut input = WinitInput::new(2.0);
        input.on_window_event(&touch(7, TouchPhase::Started, 100.0, 100.0));
        input.take();

        input.on_window_event(&touch(7, TouchPhase::Moved, 120.0, 140.0));
        let frame = input.take();
        let pointer = &frame.pointers[0];
        assert_eq!(pointer.pos, Some(pos2(60.0, 70.0)));
        assert_eq!(pointer.delta, vec2(10.0, 20.0));
    }

    #[test]
    fn small_touch_movement_stays_a_pointer_drag() {
        let mut input = WinitInput::new(1.0);
        input.on_window_event(&touch(7, TouchPhase::Started, 10.0, 10.0));
        input.on_window_event(&touch(7, TouchPhase::Moved, 12.0, 12.0));
        let frame = input.take();
        assert_eq!(frame.scroll, Vec2::ZERO);
        let pointer = &frame.pointers[0];
        assert_eq!(pointer.pos, Some(pos2(12.0, 12.0)));
        assert_eq!(pointer.delta, vec2(2.0, 2.0));
        assert!(pointer.down);
        assert!(pointer.pressed);

        input.on_window_event(&touch(7, TouchPhase::Ended, 12.0, 12.0));
        let frame = input.take();
        let pointer = &frame.pointers[0];
        assert!(!pointer.down);
        assert!(!pointer.pressed);
        assert!(pointer.released);
    }

    #[test]
    fn multiple_touches_are_independent_pointers() {
        let mut input = WinitInput::new(1.0);
        input.on_window_event(&touch(1, TouchPhase::Started, 10.0, 10.0));
        input.on_window_event(&touch(2, TouchPhase::Started, 90.0, 90.0));
        let started = input.take();
        assert_eq!(started.pointers.len(), 2);
        input.on_window_event(&touch(2, TouchPhase::Moved, 80.0, 80.0));
        input.on_window_event(&touch(2, TouchPhase::Ended, 80.0, 80.0));
        let frame = input.take();
        assert_eq!(frame.scroll, Vec2::ZERO);
        assert_eq!(frame.pointers.len(), 2);

        let first = find_pointer(&frame, PointerKind::Touch, pos2(10.0, 10.0));
        assert!(first.down);
        assert!(!first.pressed);
        assert!(!first.released);

        let second = find_pointer(&frame, PointerKind::Touch, pos2(80.0, 80.0));
        assert_ne!(first.id, second.id);
        assert!(!second.down);
        assert!(!second.pressed);
        assert!(second.released);
        assert_eq!(second.delta, vec2(-10.0, -10.0));

        // The ended second touch is gone while the first stays down.
        let frame = input.take();
        assert_eq!(frame.pointers.len(), 1);
        assert_eq!(frame.pointers[0].pos, Some(pos2(10.0, 10.0)));
        assert!(frame.pointers[0].down);

        input.on_window_event(&touch(1, TouchPhase::Ended, 10.0, 10.0));
        let frame = input.take();
        assert_eq!(frame.pointers.len(), 1);
        assert!(!frame.pointers[0].down);
        assert!(frame.pointers[0].released);
    }

    #[test]
    fn cancelled_touch_does_not_press() {
        let mut input = WinitInput::new(1.0);
        input.on_window_event(&touch(1, TouchPhase::Started, 10.0, 10.0));
        input.on_window_event(&touch(1, TouchPhase::Cancelled, 10.0, 10.0));
        let frame = input.take();
        assert_eq!(frame.pointers.len(), 1);
        assert_eq!(frame.pointers[0].pos, None);
        assert!(!frame.pointers[0].down);
        assert!(!frame.pointers[0].pressed);
        assert!(frame.pointers[0].released);

        let frame = input.take();
        assert!(frame.pointers.is_empty());
    }

    #[test]
    fn touch_does_not_disturb_a_held_mouse_button() {
        let mut input = WinitInput::new(1.0);
        input.on_window_event(&WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: PhysicalPosition::new(5.0, 5.0),
        });
        input.on_window_event(&WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state: ElementState::Pressed,
            button: MouseButton::Left,
        });
        input.on_window_event(&touch(1, TouchPhase::Started, 10.0, 10.0));
        input.on_window_event(&touch(1, TouchPhase::Ended, 10.0, 10.0));
        let frame = input.take();
        let mouse = find_pointer(&frame, PointerKind::Mouse, pos2(5.0, 5.0));
        assert!(mouse.down);
        assert!(mouse.pressed);
        assert!(!mouse.released);
        assert_eq!(mouse.id, PointerId::MOUSE);
        let touch = find_pointer(&frame, PointerKind::Touch, pos2(10.0, 10.0));
        assert!(touch.released);
    }

    #[test]
    fn mouse_drag_reports_delta_and_release_edge() {
        let mut input = WinitInput::new(2.0);
        input.on_window_event(&WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: PhysicalPosition::new(20.0, 40.0),
        });
        input.on_window_event(&WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state: ElementState::Pressed,
            button: MouseButton::Left,
        });
        let frame = input.take();
        let mouse = find_pointer(&frame, PointerKind::Mouse, pos2(10.0, 20.0));
        assert!(mouse.pressed && mouse.down);

        input.on_window_event(&WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: PhysicalPosition::new(40.0, 60.0),
        });
        let frame = input.take();
        let mouse = find_pointer(&frame, PointerKind::Mouse, pos2(20.0, 30.0));
        assert_eq!(mouse.delta, vec2(10.0, 10.0));
        assert!(!mouse.pressed && mouse.down);

        input.on_window_event(&WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state: ElementState::Released,
            button: MouseButton::Left,
        });
        let frame = input.take();
        let mouse = find_pointer(&frame, PointerKind::Mouse, pos2(20.0, 30.0));
        assert!(!mouse.down && !mouse.pressed && mouse.released);
    }

    #[test]
    fn named_keys_are_translated_and_text_is_kept() {
        let mut input = WinitInput::new(1.0);
        input.on_key_event(
            &WinitKey::Named(NamedKey::Backspace),
            Some("\u{8}"),
            ElementState::Pressed,
            false,
        );
        input.on_key_event(
            &WinitKey::Named(NamedKey::ArrowLeft),
            None,
            ElementState::Pressed,
            false,
        );
        input.on_key_event(
            &WinitKey::Named(NamedKey::ArrowUp),
            None,
            ElementState::Pressed,
            false,
        );
        input.on_key_event(
            &WinitKey::Named(NamedKey::ArrowDown),
            None,
            ElementState::Pressed,
            false,
        );
        input.on_key_event(
            &WinitKey::Character("A".into()),
            Some("A"),
            ElementState::Pressed,
            false,
        );

        let frame = input.take();
        assert_eq!(
            frame.keys,
            vec![
                KeyEvent::pressed(Key::Backspace),
                KeyEvent::pressed(Key::ArrowLeft),
                KeyEvent::pressed(Key::ArrowUp),
                KeyEvent::pressed(Key::ArrowDown),
                KeyEvent::pressed(Key::Character('a')),
            ]
        );
        assert_eq!(frame.text, "A", "control characters are not text");
    }

    #[test]
    fn key_repeats_are_reported_but_text_is_not_duplicated() {
        let mut input = WinitInput::new(1.0);
        input.on_key_event(
            &WinitKey::Named(NamedKey::Backspace),
            None,
            ElementState::Pressed,
            true,
        );
        input.on_key_event(
            &WinitKey::Character("a".into()),
            Some("a"),
            ElementState::Pressed,
            true,
        );

        let frame = input.take();
        assert_eq!(
            frame.keys,
            vec![
                KeyEvent::pressed(Key::Backspace).with_repeat(true),
                KeyEvent::pressed(Key::Character('a')).with_repeat(true),
            ]
        );
        assert!(frame.text.is_empty());
    }

    #[test]
    fn key_releases_are_reported_without_text() {
        let mut input = WinitInput::new(1.0);
        input.on_key_event(
            &WinitKey::Character("a".into()),
            Some("a"),
            ElementState::Pressed,
            false,
        );
        input.on_key_event(
            &WinitKey::Character("a".into()),
            Some("a"),
            ElementState::Released,
            false,
        );

        let frame = input.take();
        assert_eq!(
            frame.keys,
            vec![
                KeyEvent::pressed(Key::Character('a')),
                KeyEvent::released(Key::Character('a')),
            ]
        );
        assert_eq!(frame.text, "a", "releases do not produce text");
    }

    #[test]
    fn ime_preedit_is_reported_until_it_changes() {
        let mut input = WinitInput::new(1.0);
        input.on_window_event(&WindowEvent::Ime(Ime::Preedit(
            "にほん".into(),
            Some((3, 9)),
        )));

        let frame = input.take();
        assert_eq!(frame.ime.preedit, "にほん");
        assert_eq!(frame.ime.preedit_selection, Some(3..9));
        assert!(frame.ime.commit.is_empty());

        // Preedit state persists across frames until the IME updates or clears it.
        let frame = input.take();
        assert_eq!(frame.ime.preedit, "にほん");
        assert_eq!(frame.ime.preedit_selection, Some(3..9));

        input.on_window_event(&WindowEvent::Ime(Ime::Preedit("日本".into(), None)));
        let frame = input.take();
        assert_eq!(frame.ime.preedit, "日本");
        assert_eq!(frame.ime.preedit_selection, None);
    }

    #[test]
    fn ime_commit_clears_the_preedit_and_is_reported_once() {
        let mut input = WinitInput::new(1.0);
        input.on_window_event(&WindowEvent::Ime(Ime::Preedit(
            "にほん".into(),
            Some((3, 9)),
        )));
        input.on_window_event(&WindowEvent::Ime(Ime::Commit("日本".into())));

        let frame = input.take();
        assert_eq!(frame.ime.preedit, "");
        assert_eq!(frame.ime.preedit_selection, None);
        assert_eq!(frame.ime.commit, "日本");

        let frame = input.take();
        assert_eq!(frame.ime.preedit, "");
        assert!(
            frame.ime.commit.is_empty(),
            "a commit is delivered in one frame only"
        );
    }

    #[test]
    fn disabled_ime_and_window_blur_clear_the_preedit() {
        let mut input = WinitInput::new(1.0);
        input.on_window_event(&WindowEvent::Ime(Ime::Preedit("に".into(), Some((0, 3)))));
        input.on_window_event(&WindowEvent::Ime(Ime::Disabled));
        assert!(input.take().ime.preedit.is_empty());

        input.on_window_event(&WindowEvent::Ime(Ime::Preedit("ほ".into(), Some((0, 3)))));
        input.on_window_event(&WindowEvent::Focused(false));
        let frame = input.take();
        assert!(frame.ime.preedit.is_empty());
        assert_eq!(frame.ime.preedit_selection, None);
    }
}
