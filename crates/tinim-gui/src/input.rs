//! Backend-neutral input for one frame.
//!
//! Coordinates are logical points. A backend such as `tinim-winit` converts physical
//! coordinates and event edges into this snapshot.

use std::ops::Range;

use tinim_paint::{Pos2, Vec2};

/// The modifier keys held at the end of the frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub logo: bool,
}

impl Modifiers {
    /// Whether a Ctrl/Cmd shortcut is active without Alt.
    ///
    /// AltGr commonly arrives as Ctrl+Alt, so Alt is excluded to keep it available for text input.
    pub fn command(&self) -> bool {
        (self.ctrl || self.logo) && !self.alt
    }
}

/// A non-text key.
///
/// Printable text is delivered separately through [`RawInput::text`]. Keys are reported here so
/// widgets such as text editors can handle editing commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Backspace,
    Delete,
    Enter,
    Escape,
    Tab,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Home,
    End,
    /// A character key, normalized to lowercase, for shortcuts such as Ctrl+A.
    Character(char),
}

/// Whether a [`KeyEvent`] is a press or a release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyState {
    Pressed,
    Released,
}

/// One non-text key press or release during a frame.
///
/// Events are listed in the order the backend received them. A repeated press while a key is
/// held has [`KeyEvent::repeat`] set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyEvent {
    pub key: Key,
    pub state: KeyState,
    /// Whether this is an auto-repeat press generated while the key stays held.
    pub repeat: bool,
}

impl KeyEvent {
    /// A key press event.
    pub const fn pressed(key: Key) -> Self {
        Self {
            key,
            state: KeyState::Pressed,
            repeat: false,
        }
    }

    /// A key release event.
    pub const fn released(key: Key) -> Self {
        Self {
            key,
            state: KeyState::Released,
            repeat: false,
        }
    }

    /// Sets whether this event is an auto-repeat press.
    pub const fn with_repeat(mut self, repeat: bool) -> Self {
        self.repeat = repeat;
        self
    }

    /// Whether this is a key press.
    pub const fn is_pressed(self) -> bool {
        matches!(self.state, KeyState::Pressed)
    }

    /// Whether this is a key release.
    pub const fn is_released(self) -> bool {
        matches!(self.state, KeyState::Released)
    }
}

/// Text produced by an input method editor (IME).
///
/// While the IME is composing, `preedit` contains the composition string. It is displayed by the
/// focused text widget but is not part of the edited string until the IME commits it. A backend
/// should keep the current preedit in every frame until the IME changes or clears it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImeInput {
    /// Composition text, shown inline in the focused text input.
    ///
    /// Empty when the IME is not composing.
    pub preedit: String,
    /// Byte range within `preedit` selected by the IME.
    ///
    /// The caret is drawn at the end of the range. `None` means the IME did not report a cursor.
    pub preedit_selection: Option<Range<usize>>,
    /// Text committed by the IME during this frame.
    ///
    /// This is inserted into the focused text input at the caret, replacing any selection.
    pub commit: String,
}

impl ImeInput {
    /// Whether the IME is currently composing text.
    pub fn is_composing(&self) -> bool {
        !self.preedit.is_empty()
    }
}

/// Stable identity of one pointer during a gesture.
///
/// The mouse, pen and each touch contact have different ids. A backend assigns a new id to each
/// touch contact; the mouse uses [`PointerId::MOUSE`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PointerId(pub u64);

impl PointerId {
    /// The id used by the mouse pointer.
    pub const MOUSE: Self = Self(0);
}

/// The device kind that produced a pointer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PointerKind {
    #[default]
    Mouse,
    Touch,
    Pen,
}

/// One pointer in the frame's input snapshot.
///
/// `pressed` and `released` are edges: they are true only on the frame in which the pointer
/// changed between up and down. `down` is the state at the end of the frame. `pos` is `None` when
/// the pointer has left the window or its position is otherwise unknown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerSnapshot {
    pub id: PointerId,
    pub kind: PointerKind,
    /// Position in logical points, relative to the window's top-left corner.
    pub pos: Option<Pos2>,
    /// Whether the pointer is currently held down.
    pub down: bool,
    /// The pointer was pressed during this frame.
    pub pressed: bool,
    /// The pointer was released during this frame.
    pub released: bool,
    /// Movement of the pointer during this frame in logical points.
    pub delta: Vec2,
}

impl Default for PointerSnapshot {
    fn default() -> Self {
        Self {
            id: PointerId::MOUSE,
            kind: PointerKind::Mouse,
            pos: None,
            down: false,
            pressed: false,
            released: false,
            delta: Vec2::ZERO,
        }
    }
}

impl PointerSnapshot {
    /// A mouse pointer at `pos` with no button held.
    pub fn mouse(pos: Pos2) -> Self {
        Self {
            id: PointerId::MOUSE,
            kind: PointerKind::Mouse,
            pos: Some(pos),
            ..Self::default()
        }
    }

    /// A touch contact with pointer id `id` at `pos`.
    pub fn touch(id: PointerId, pos: Pos2) -> Self {
        Self {
            id,
            kind: PointerKind::Touch,
            pos: Some(pos),
            ..Self::default()
        }
    }

    /// Sets whether the pointer is held down.
    pub fn with_down(mut self, down: bool) -> Self {
        self.down = down;
        self
    }

    /// Sets the press edge.
    pub fn with_pressed(mut self, pressed: bool) -> Self {
        self.pressed = pressed;
        self
    }

    /// Sets the release edge.
    pub fn with_released(mut self, released: bool) -> Self {
        self.released = released;
        self
    }

    /// Sets the frame movement delta.
    pub fn with_delta(mut self, delta: Vec2) -> Self {
        self.delta = delta;
        self
    }
}

/// Everything the GUI needs to know about input for one frame.
///
/// `pointers` contains every pointer visible or active in this frame. Multiple touch contacts are
/// separate entries with distinct [`PointerId`]s, so widgets can capture one pointer while other
/// pointers continue to interact elsewhere.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RawInput {
    /// All active or visible pointers in this frame.
    pub pointers: Vec<PointerSnapshot>,
    /// Wheel scroll delta in logical points. Positive x scrolls right, positive y scrolls up.
    ///
    /// Touch dragging is reported through [`RawInput::pointers`], not through `scroll`.
    pub scroll: Vec2,
    pub modifiers: Modifiers,
    /// Text produced by keyboard input during this frame.
    pub text: String,
    /// Text composed or committed by an input method editor during this frame.
    pub ime: ImeInput,
    /// Non-text key press and release events during this frame, in event order.
    ///
    /// Widgets normally inspect these through [`Ui::key_events`](crate::Ui::key_events) and
    /// [`Ui::consume_key_events`](crate::Ui::consume_key_events) so earlier widgets can consume
    /// events before later ones see them.
    pub keys: Vec<KeyEvent>,
    /// Clipboard text supplied in response to a paste request.
    ///
    /// A backend reads the clipboard when it observes Ctrl/Cmd+V while the previous frame
    /// reported [`PlatformOutput::text_input_focused`](crate::PlatformOutput::text_input_focused).
    /// Native reads are immediate; browser reads are asynchronous, so the text may arrive in a
    /// later frame. `None` means no paste was requested or the clipboard was unavailable.
    pub pasted_text: Option<String>,
    /// Seconds since the previous frame. Used to animate scroll inertia; zero when unknown.
    pub dt: f32,
}

impl RawInput {
    /// Whether a Ctrl/Cmd shortcut is active without Alt.
    ///
    /// AltGr commonly arrives as Ctrl+Alt, so Alt is excluded to keep it available for text input.
    pub fn command(&self) -> bool {
        self.modifiers.command()
    }

    /// Returns the pointer with `id`, if it is present in this frame.
    pub fn pointer(&self, id: PointerId) -> Option<&PointerSnapshot> {
        self.pointers.iter().find(|pointer| pointer.id == id)
    }

    /// The mouse pointer's position in logical points, relative to the window's top-left corner.
    ///
    /// Returns `None` when the mouse is not present in this frame or has left the window.
    pub fn mouse_pos(&self) -> Option<Pos2> {
        self.pointer(PointerId::MOUSE).and_then(|pointer| pointer.pos)
    }

    /// A snapshot with one pointer and no other input.
    pub fn with_pointer(pointer: PointerSnapshot) -> Self {
        Self {
            pointers: vec![pointer],
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tinim_paint::{pos2, vec2};

    #[test]
    fn command_accepts_ctrl_or_logo_but_not_altgr() {
        assert!(
            Modifiers {
                ctrl: true,
                ..Default::default()
            }
            .command()
        );
        assert!(
            Modifiers {
                logo: true,
                ..Default::default()
            }
            .command()
        );
        assert!(
            !Modifiers {
                ctrl: true,
                alt: true,
                ..Default::default()
            }
            .command()
        );
        assert!(!Modifiers::default().command());
    }

    #[test]
    fn pointer_constructors_set_kind_and_id() {
        let mouse = PointerSnapshot::mouse(pos2(1.0, 2.0));
        assert_eq!(mouse.id, PointerId::MOUSE);
        assert_eq!(mouse.kind, PointerKind::Mouse);

        let touch = PointerSnapshot::touch(PointerId(1), pos2(3.0, 4.0));
        assert_eq!(touch.id, PointerId(1));
        assert_ne!(touch.id, PointerId::MOUSE);
        assert_eq!(touch.kind, PointerKind::Touch);
        assert_eq!(touch.delta, vec2(0.0, 0.0));
    }

    #[test]
    fn mouse_pos_reads_the_mouse_and_ignores_other_pointers() {
        assert_eq!(RawInput::default().mouse_pos(), None);

        let input = RawInput::with_pointer(PointerSnapshot::touch(PointerId(1), pos2(3.0, 4.0)));
        assert_eq!(input.mouse_pos(), None);

        let input = RawInput::with_pointer(PointerSnapshot::mouse(pos2(1.0, 2.0)));
        assert_eq!(input.mouse_pos(), Some(pos2(1.0, 2.0)));

        let mut hidden = PointerSnapshot::default();
        hidden.pos = None;
        assert_eq!(RawInput::with_pointer(hidden).mouse_pos(), None);
    }
}
