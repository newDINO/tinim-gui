//! The per-frame UI builder.
//!
//! v0.1 deliberately has no ids and no persistent widget state. Widgets are rebuilt every frame;
//! text layout is the only cached thing.

mod containers;
mod layout;
mod overlay;
mod pointer;
mod response;
mod tooltip;
mod widgets;

#[cfg(test)]
mod test_util;

pub use containers::{
    FrameResponse, PaneResponse, ScrollBarAxis, ScrollBars, ScrollResponse, ScrollState,
};
pub use layout::{Align, Align2, FlowConfig, FlowSize};
pub use overlay::OverlayOptions;
pub use pointer::{PointerResponse, PointerState};
pub use response::Response;
pub use widgets::{
    DragValueOptions, DragValueResponse, DragValueState, ImageFit, ImageOptions,
    NumberInputResponse, NumberInputState, SliderState, TextEditResponse, TextEditState,
};

use tinim_paint::{Pos2, Rect, Shape, Vec2, vec2};

use crate::context::Context;
use crate::cursor::CursorIcon;
use crate::input::{KeyEvent, PointerId, RawInput};
use crate::style::{Edges, Style};

use layout::{Axis, Direction, Layout, allocate_space, available_size, next_pos, sanitize_extent};

/// Builds one frame's widgets.
///
/// Widgets normally follow the current region's flow, or start at an absolute position with
/// [`Ui::place_at`] or an offset from the region origin with [`Ui::place_relative`]. Overlapping
/// widgets are painted in declaration order. A pointer that presses, is held, or is released
/// inside a widget is claimed by the first interactive widget built at that position, so later
/// widgets ignore that pointer for the frame. Hovering alone does not claim a pointer, so
/// overlapping widgets may both report `hovered`.
///
/// Key events are consumed in build order too. A widget reads the events that earlier widgets
/// left behind with [`Ui::key_events`] and marks events it handles with
/// [`Ui::consume_key_events`]. Containers that want children to have priority should build their
/// children first and handle their own keys afterwards.
pub struct Ui<'a> {
    ctx: &'a mut Context,
    /// Layout state of the region currently being built. Nested containers swap it out and restore
    /// the parent when they finish.
    layout: Layout,
    /// Clip shared by painting and hit testing. Flow containers leave it untouched; clipped
    /// viewports narrow it for the duration of their `build` closure.
    clip: Rect,
    /// Scroll delta not yet consumed by a scrollable.
    scroll_remaining: Vec2,
    /// Pointers already claimed by an interactive widget during this frame.
    claimed_pointers: Vec<PointerId>,
    /// Indices into `ctx.input.keys` already consumed during this frame.
    consumed_keys: Vec<usize>,
}

impl<'a> Ui<'a> {
    pub(crate) fn new(ctx: &'a mut Context) -> Self {
        let rect = Rect::from_min_size(Pos2::ZERO, ctx.size());
        let scroll_remaining = if ctx.input.scroll.is_finite() {
            ctx.input.scroll
        } else {
            Vec2::ZERO
        };
        Self {
            ctx,
            layout: Layout::new(rect, rect.min, FlowConfig::vertical()),
            clip: rect,
            scroll_remaining,
            claimed_pointers: Vec::new(),
            consumed_keys: Vec::new(),
        }
    }

    /// Whether `id` has already been claimed by an interactive widget this frame.
    pub(crate) fn pointer_claimed(&self, id: PointerId) -> bool {
        self.claimed_pointers.contains(&id)
    }

    /// Iterates over key events not yet consumed by an earlier widget this frame.
    ///
    /// The events are yielded in event order. This only reads the remaining events; use
    /// [`Ui::consume_key_event`], [`Ui::consume_key_events`] or [`Ui::consume_all_key_events`]
    /// to mark them as handled.
    /// Widgets are checked in build order, so a container that wants its children to receive key
    /// events first should read and consume its own keys after building them.
    ///
    /// The iterator borrows the `Ui`. Collect it into a `Vec` when the events are needed after
    /// mutating the `Ui`.
    pub fn key_events(&self) -> impl Iterator<Item = KeyEvent> + '_ {
        let consumed = &self.consumed_keys;
        self.ctx
            .input
            .keys
            .iter()
            .enumerate()
            .filter(move |(index, _)| !consumed.contains(index))
            .map(|(_, event)| *event)
    }

    /// Consumes the first remaining key event matching `should_consume`.
    ///
    /// Remaining events are checked in event order until `should_consume` returns `true`. That
    /// event is marked as handled, so later widgets do not see it through [`Ui::key_events`] or
    /// consume it again, and `true` is returned. Unmatched events and later events stay
    /// available. `should_consume` is not called for events after the matched one.
    pub fn consume_key_event(&mut self, mut should_consume: impl FnMut(&KeyEvent) -> bool) -> bool {
        for (index, event) in self.ctx.input.keys.iter().enumerate() {
            if self.consumed_keys.contains(&index) {
                continue;
            }
            if should_consume(event) {
                self.consumed_keys.push(index);
                return true;
            }
        }
        false
    }

    /// Consumes the first remaining key event equal to `event`.
    ///
    /// Equality compares the key, state and repeat flag, so an auto-repeat press does not match
    /// [`KeyEvent::pressed`] for the same key. Returns whether a matching event was consumed.
    pub fn consume_key_event_exact(&mut self, event: KeyEvent) -> bool {
        self.consume_key_event(|candidate| *candidate == event)
    }

    /// Consumes the remaining key events matching `should_consume` and returns how many were
    /// consumed.
    ///
    /// Every remaining event is passed to `should_consume` in event order. Matching events are
    /// marked as handled, so later widgets do not see them through [`Ui::key_events`] or consume
    /// them again. Unmatched events stay available.
    pub fn consume_key_events(
        &mut self,
        mut should_consume: impl FnMut(&KeyEvent) -> bool,
    ) -> usize {
        let mut consumed = 0;
        for (index, event) in self.ctx.input.keys.iter().enumerate() {
            if self.consumed_keys.contains(&index) || !should_consume(event) {
                continue;
            }
            self.consumed_keys.push(index);
            consumed += 1;
        }
        consumed
    }

    /// Consumes all remaining key events equal to `event` and returns how many were consumed.
    ///
    /// Equality compares the key, state and repeat flag, so an auto-repeat press does not match
    /// [`KeyEvent::pressed`] for the same key.
    pub fn consume_key_events_exact(&mut self, event: KeyEvent) -> usize {
        self.consume_key_events(|candidate| *candidate == event)
    }

    /// Consumes all remaining key events and returns how many were consumed.
    ///
    /// To inspect the events while consuming them, collect them with [`Ui::key_events`] before
    /// calling this.
    pub fn consume_all_key_events(&mut self) -> usize {
        self.consume_key_events(|_| true)
    }

    /// Claims `id` for the rest of this frame.
    pub(crate) fn claim_pointer(&mut self, id: PointerId) {
        if !self.claimed_pointers.contains(&id) {
            self.claimed_pointers.push(id);
        }
    }

    /// Whether any pointer is positioned inside `rect` and the current clip.
    pub(crate) fn pointer_inside(&self, rect: Rect) -> bool {
        self.ctx.input.pointers.iter().any(|pointer| {
            pointer
                .pos
                .is_some_and(|pos| rect.contains(pos) && self.clip.contains(pos))
        })
    }

    /// Paint a shape with absolute coordinate.
    pub fn paint_shape(&mut self, shape: Shape) {
        self.ctx.painter.add(shape);
    }

    /// Queues `build` to run after the main frame build, in a fresh root [`Ui`].
    ///
    /// Deferred builders run after the closure passed to [`Context::run`] returns, in the order
    /// they were queued, so anything they paint appears above the main UI. A builder queued by
    /// another deferred builder runs in a later pass and therefore above it.
    ///
    /// Each builder receives a new `Ui` covering the full viewport with an unmodified layout and
    /// clip, and the painter's clip is reset before it runs. This makes `build` suitable for
    /// overlays such as tooltip boxes that must escape the pane or scroll viewport of the widget
    /// that queued them.
    ///
    /// `build` is `'static` because it is stored until the end of the frame. Capture only owned or
    /// static data; clone small values or allocate the text when queuing. The callback runs after
    /// the whole main build, so it observes the final state and style of the frame. It should
    /// only paint: the fresh `Ui` does not inherit pointer claims, consumed key events or remaining
    /// scroll from the main build or from earlier deferred builders, and state mutations made
    /// here do not affect widgets that were already built. Check `Response::hovered` when queuing
    /// and only queue the overlay for the frames in which it should be visible.
    ///
    /// # Example
    ///
    /// ```
    /// # use tinim_gui::{Context, RawInput, Rect, TextureId, vec2};
    /// # let mut context = Context::new(TextureId(1));
    /// let _frame = context.run(vec2(200.0, 100.0), 1.0, RawInput::default(), |ui| {
    ///     let response = ui.button("Save");
    ///     if response.hovered {
    ///         let anchor = response.rect;
    ///         ui.defer(move |ui| {
    ///             ui.text_in(
    ///                 "保存当前文件",
    ///                 Rect::from_min_size(anchor.min, vec2(100.0, 20.0)),
    ///                 tinim_gui::Align2::LEFT_TOP,
    ///                 ui.style().text_color,
    ///             );
    ///         });
    ///     }
    /// });
    /// ```
    pub fn defer(&mut self, build: impl for<'u> FnOnce(&mut Ui<'u>) + 'static) {
        self.ctx.deferred.push(Box::new(build));
    }

    /// The input snapshot used by the current frame.
    ///
    /// Custom widgets can read the pointer position and button edges here instead of receiving
    /// a second copy of [`RawInput`] from the application. Hit testing helpers such as
    /// [`Ui::interact`] already read the same snapshot.
    ///
    /// This returns the full snapshot, including key events that earlier widgets have already
    /// consumed. Use [`Ui::key_events`] to inspect only the key events still available.
    pub fn input(&self) -> &RawInput {
        &self.ctx.input
    }

    /// The style used by subsequently built widgets.
    pub fn style(&self) -> &Style {
        self.ctx.style()
    }

    /// Mutable access to the style used by subsequently built widgets.
    ///
    /// Changes persist beyond the current frame because the style lives on [`Context`]. Use
    /// [`Ui::with_style`] for temporary overrides.
    pub fn style_mut(&mut self) -> &mut Style {
        self.ctx.style_mut()
    }

    /// Runs `build` with a temporary style change.
    ///
    /// `change_style` receives the current style, which is restored when `build` returns. Changes
    /// apply to widgets and layout built inside `build`, including [`Style::spacing`], and to
    /// nested [`Ui::with_style`] scopes. Widgets built before the call are not affected.
    ///
    /// The style lives on the [`Context`], so it is restored on normal return but not if `build`
    /// panics.
    pub fn with_style<R>(
        &mut self,
        change_style: impl FnOnce(&mut Style),
        build: impl FnOnce(&mut Ui<'_>) -> R,
    ) -> R {
        let previous = self.ctx.style().clone();
        change_style(self.ctx.style_mut());
        let result = build(self);
        *self.ctx.style_mut() = previous;
        result
    }

    /// Absolute position of the current region's content origin.
    ///
    /// This is the point relative coordinates are measured from. In an ordinary region it is the
    /// region's top-left corner; inside a [`Ui::pane`] it is shifted by the pane's offset. Custom
    /// widgets that paint in absolute screen space can use it to convert local coordinates.
    pub fn origin(&self) -> Pos2 {
        self.layout.origin
    }

    /// Reserves a rectangle in the current region and advances the cursor.
    pub fn allocate_space(&mut self, size: Vec2) -> Rect {
        let spacing = self.spacing();
        allocate_space(&mut self.layout, size, spacing)
    }

    /// Hit-tests an arbitrary rectangle against the pointers.
    ///
    /// `rect` is in absolute logical coordinates, like the rectangles returned by widgets. The
    /// result is clipped to the current region, so the part of `rect` outside a [`Ui::pane`] does
    /// not react. This does not allocate space, advance the cursor or paint anything, which makes
    /// it useful for containers and custom widgets whose rectangle is already known.
    ///
    /// Pointers that press, are held, or are released inside `rect` are claimed for the rest of
    /// the frame so later widgets do not react to the same pointer. Hovering alone does not claim
    /// a pointer.
    ///
    /// This only reports the pointer state. Interactable regions that want a cursor can call
    /// [`Ui::set_cursor_icon`] while this response is hovered.
    pub fn interact(&mut self, rect: Rect) -> Response {
        let mut hovered = false;
        let mut pressed = false;
        let mut down = false;
        let mut released = false;
        let mut to_claim = Vec::new();

        for pointer in &self.ctx.input.pointers {
            if self.pointer_claimed(pointer.id) {
                continue;
            }
            let Some(pos) = pointer.pos else {
                continue;
            };
            if !rect.contains(pos) || !self.clip.contains(pos) {
                continue;
            }
            hovered = true;
            if pointer.pressed {
                pressed = true;
                to_claim.push(pointer.id);
            }
            if pointer.down {
                down = true;
                to_claim.push(pointer.id);
            }
            if pointer.released {
                released = true;
                to_claim.push(pointer.id);
            }
        }
        for id in to_claim {
            self.claim_pointer(id);
        }

        Response {
            rect,
            hovered,
            pressed,
            down,
            released,
        }
    }

    /// Captures one pointer that presses inside `rect`.
    ///
    /// While `state` holds a captured pointer, the pointer keeps updating the response even after
    /// it leaves `rect` or the current clip, and it is claimed so other widgets ignore it. On the
    /// frame the pointer goes up (or disappears from the input snapshot), `released` is true and
    /// the capture is cleared for the next frame.
    ///
    /// The returned `pos` is the captured pointer's logical position. It is `None` when the
    /// captured pointer has no position (for example after the cursor left the window).
    pub fn pointer_interact(&mut self, rect: Rect, state: &mut PointerState) -> PointerResponse {
        let mut response = PointerResponse {
            rect,
            hovered: false,
            active: false,
            pressed: false,
            down: false,
            released: false,
            pointer: None,
            pos: None,
            delta: Vec2::ZERO,
            kind: None,
        };

        if let Some(id) = state.active {
            self.claim_pointer(id);
            let pointer = self.ctx.input.pointers.iter().find(|p| p.id == id).copied();
            response.pointer = Some(id);
            match pointer {
                Some(pointer) => {
                    response.kind = Some(pointer.kind);
                    response.pos = pointer.pos;
                    response.delta = pointer.delta;
                    response.hovered = pointer
                        .pos
                        .is_some_and(|pos| rect.contains(pos) && self.clip.contains(pos));
                    response.down = pointer.down;
                    if pointer.down {
                        response.active = true;
                    } else {
                        response.released = true;
                        state.active = None;
                    }
                }
                None => {
                    response.released = true;
                    state.active = None;
                }
            }
            return response;
        }

        let mut candidate = None;
        for pointer in &self.ctx.input.pointers {
            if self.pointer_claimed(pointer.id) {
                continue;
            }
            let Some(pos) = pointer.pos else {
                continue;
            };
            if !rect.contains(pos) || !self.clip.contains(pos) {
                continue;
            }
            response.hovered = true;
            if pointer.pressed && pointer.down && candidate.is_none() {
                candidate = Some(*pointer);
            }
        }

        if let Some(pointer) = candidate {
            self.claim_pointer(pointer.id);
            state.active = Some(pointer.id);
            response.active = true;
            response.pressed = true;
            response.down = true;
            response.hovered = true;
            response.pointer = Some(pointer.id);
            response.pos = pointer.pos;
            response.delta = pointer.delta;
            response.kind = Some(pointer.kind);
        }

        response
    }

    /// Requests the mouse cursor icon used while the pointer is over a widget.
    ///
    /// The last request of a frame wins, so later widgets override earlier ones. Widgets only
    /// request an icon while they are hovered; the context resets to
    /// [`CursorIcon::Default`](crate::CursorIcon::Default) at the start of every frame.
    pub fn set_cursor_icon(&mut self, icon: CursorIcon) {
        self.ctx.platform.cursor_icon = icon;
    }

    /// Space between children in the current style, clamped to a non-negative value.
    fn spacing(&self) -> f32 {
        self.ctx.style().spacing.max(0.0)
    }

    /// Size of the current region.
    ///
    /// This is the full extent of the region, independent of how much of it has already been
    /// used. For the remaining space, use [`Ui::available_size`].
    pub fn size(&self) -> Vec2 {
        self.layout.rect.size()
    }

    /// Space left in the current region.
    pub fn available_size(&self) -> Vec2 {
        available_size(&self.layout, self.spacing())
    }

    /// Builds a content-sized region, inset by `inset` and optionally fixed on either axis.
    ///
    /// `size.main` fixes the flow's arrangement axis and `size.cross` fixes the other axis.
    /// `None` keeps an axis content-sized. This changes layout only; the clip is inherited
    /// unchanged.
    ///
    /// The parent flow advances by the rectangle reserved by the children, expanded by `inset`.
    /// Fixed extents are always reserved, so a fixed-width column or a fixed-height row keeps its
    /// space. Content-sized cross axes use only the measured part. The second return value is
    /// that outer rectangle, or a zero-size rectangle at the region's minimum corner when nothing
    /// was placed.
    ///
    /// Reverse parents grow from their minimum corner toward the cursor. A matching reverse child
    /// then anchors at `rect.max`, which is the current cursor rather than the parent's far
    /// corner. A fixed extent on the parent's main axis lets the region anchor its far edge at the
    /// cursor instead, so opposite-direction flows can be nested without measuring them first.
    fn content_region<R>(
        &mut self,
        inset: Edges,
        size: FlowSize,
        config: FlowConfig,
        build: impl FnOnce(&mut Ui<'_>) -> R,
    ) -> (R, Rect) {
        let parent_direction = self.layout.direction;
        let parent_axis = parent_direction.axis();
        let child_axis = config.direction.axis();
        let cross_axis = parent_axis.other();

        let start = next_pos(&self.layout, self.spacing());
        let content_start = self.layout.origin + vec2(inset.left, inset.top);
        let content_end =
            (self.layout.rect.max - vec2(inset.right, inset.bottom)).max(content_start);

        // Express the requested extents in the parent's axes. A fixed extent on the parent's
        // main axis is what anchors an opposite-direction child without measuring it first.
        let (main_size, cross_size) = if child_axis == parent_axis {
            (size.main, size.cross)
        } else {
            (size.cross, size.main)
        };
        let main_size = main_size.map(sanitize_extent);
        let cross_size = cross_size.map(sanitize_extent);

        // The cursor-side inset is the one facing the cursor: top/left for forward flows and
        // bottom/right for reverse ones.
        let cursor_inset = match (parent_axis, parent_direction.is_reverse()) {
            (Axis::Vertical, false) => inset.top,
            (Axis::Vertical, true) => inset.bottom,
            (Axis::Horizontal, false) => inset.left,
            (Axis::Horizontal, true) => inset.right,
        };
        let anchor = parent_axis.value(start);
        let (main_start, main_end) = if parent_direction.is_reverse() {
            match main_size {
                Some(extent) => {
                    let end = anchor - cursor_inset;
                    (end - extent, end)
                }
                None => {
                    let available_start = parent_axis.value(content_start);
                    let end = (anchor - cursor_inset).max(available_start);
                    (available_start, end)
                }
            }
        } else {
            match main_size {
                Some(extent) => {
                    let start = anchor + cursor_inset;
                    (start, start + extent)
                }
                None => {
                    let available_end = parent_axis.value(content_end);
                    let start = anchor + cursor_inset;
                    (start, available_end.max(start))
                }
            }
        };

        // Fixed cross extents are aligned inside the parent's cross axis just like any allocated
        // widget. An explicit extent wins over `Stretch`, which only affects content-sized axes.
        let cross_start = cross_axis.value(content_start);
        let cross_end = cross_axis.value(content_end);
        let cross_extent = (cross_end - cross_start).max(0.0);
        let (cross_start, cross_end) = match cross_size {
            Some(extent) => {
                let offset = match self.layout.align {
                    Align::Start | Align::Stretch => 0.0,
                    Align::Center => (cross_extent - extent) * 0.5,
                    Align::End => cross_extent - extent,
                };
                let start = cross_start + offset;
                (start, start + extent)
            }
            None => (cross_start, cross_end),
        };

        let min = parent_axis.point(main_start, cross_start);
        let rect = Rect::from_min_max(min, parent_axis.point(main_end, cross_end).max(min));
        let origin = rect.min;

        let (result, used) = self.layout_at(rect, origin, config, build);

        let used = if used.is_positive() {
            used
        } else {
            Rect::from_min_size(origin, Vec2::ZERO)
        };
        // Reserve fixed extents even when the content is smaller. Content-sized axes use only the
        // measured part, which is how a content-sized cross axis follows its children.
        let reserved_main = if main_size.is_some() {
            (main_start, main_end)
        } else {
            (parent_axis.value(used.min), parent_axis.value(used.max))
        };
        let reserved_cross = if cross_size.is_some() {
            (cross_start, cross_end)
        } else {
            (cross_axis.value(used.min), cross_axis.value(used.max))
        };
        let reserved = Rect::from_min_max(
            parent_axis.point(reserved_main.0, reserved_cross.0),
            parent_axis.point(reserved_main.1, reserved_cross.1),
        );
        let outer = Rect::from_min_max(
            reserved.min - vec2(inset.left, inset.top),
            reserved.max + vec2(inset.right, inset.bottom),
        );

        if outer.is_positive() {
            match parent_direction {
                Direction::Vertical => {
                    self.layout.cursor.y = self.layout.cursor.y.max(outer.max.y);
                }
                Direction::VerticalReverse => {
                    self.layout.cursor.y = self.layout.cursor.y.min(outer.min.y);
                }
                Direction::Horizontal => {
                    self.layout.cursor.x = self.layout.cursor.x.max(outer.max.x);
                }
                Direction::HorizontalReverse => {
                    self.layout.cursor.x = self.layout.cursor.x.min(outer.min.x);
                }
            }
            self.layout.has_children = true;
            self.layout.used = if self.layout.used.is_positive() {
                self.layout.used.union(outer)
            } else {
                outer
            };
        }

        (result, outer)
    }

    /// Builds a child layout covering `rect`, with relative coordinates measured from `origin`.
    ///
    /// The current layout is replaced for the duration of `build` and restored afterwards, so the
    /// parent layout state lives on this call frame. The clip is not changed. Returns the closure's
    /// result and the rectangle used by in-flow children. The parent's cursor and used rectangle
    /// are not touched; callers decide whether the region participates in the parent's flow.
    fn layout_at<R>(
        &mut self,
        rect: Rect,
        origin: Pos2,
        config: FlowConfig,
        build: impl FnOnce(&mut Ui<'_>) -> R,
    ) -> (R, Rect) {
        let parent = std::mem::replace(&mut self.layout, Layout::new(rect, origin, config));

        let result = build(self);
        let child = std::mem::replace(&mut self.layout, parent);

        (result, child.used)
    }

    /// Builds a child layout covering `rect` and narrows the clip to it.
    ///
    /// Used by viewports and placed regions. The previous clip is restored afterwards.
    fn clipped_layout_at<R>(
        &mut self,
        rect: Rect,
        origin: Pos2,
        config: FlowConfig,
        build: impl FnOnce(&mut Ui<'_>) -> R,
    ) -> (R, Rect) {
        let clip = self.clip.intersect(rect);
        let previous_painter_clip = self.ctx.painter.clip_rect();
        self.ctx.painter.set_clip_rect(clip);
        let previous_clip = std::mem::replace(&mut self.clip, clip);

        let (result, used) = self.layout_at(rect, origin, config, build);

        self.clip = previous_clip;
        self.ctx.painter.set_clip_rect(previous_painter_clip);

        (result, used)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::test_util::context;
    use crate::{Color32, Key, KeyEvent, RawInput, pos2, vec2};

    #[test]
    fn custom_widget_can_read_input_and_paint_shapes() {
        let mut context = context();
        let mut seen_pointer = None;
        let pointer = pos2(25.0, 35.0);
        let input = RawInput {
            pointers: vec![crate::PointerSnapshot::mouse(pointer)],
            ..Default::default()
        };
        let _ = context.run(vec2(100.0, 100.0), 1.0, input, |ui| {
            seen_pointer = ui.input().pointers.first().and_then(|pointer| pointer.pos);
            ui.paint_shape(crate::Shape::Circle(crate::CircleShape::new(
                pointer,
                10.0,
                Color32::WHITE,
            )));
        });

        assert_eq!(seen_pointer, Some(pointer));
    }

    #[test]
    fn interact_reports_release_edge_only_while_hovered() {
        let mut context = context();
        let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(40.0, 20.0));
        let mut inside = None;
        let mut outside = None;

        let inside_input = RawInput {
            pointers: vec![crate::PointerSnapshot::mouse(pos2(15.0, 15.0)).with_released(true)],
            ..Default::default()
        };
        let _ = context.run(vec2(200.0, 200.0), 1.0, inside_input, |ui| {
            inside = Some(ui.interact(rect));
        });
        assert!(inside.unwrap().released);

        let outside_input = RawInput {
            pointers: vec![crate::PointerSnapshot::mouse(pos2(150.0, 150.0)).with_released(true)],
            ..Default::default()
        };
        let _ = context.run(vec2(200.0, 200.0), 1.0, outside_input, |ui| {
            outside = Some(ui.interact(rect));
        });
        assert!(!outside.unwrap().released);
    }

    #[test]
    fn with_style_restores_the_previous_style() {
        let mut context = context();
        let default = context.style().button.normal;
        let red = Color32::from_rgb(200, 0, 0);
        let mut inside = None;
        let mut after = None;

        let _ = context.run(vec2(200.0, 100.0), 1.0, RawInput::default(), |ui| {
            ui.with_style(
                |style| style.button.normal = red,
                |ui| {
                    inside = Some(ui.style().button.normal);
                },
            );
            after = Some(ui.style().button.normal);
        });

        assert_eq!(inside, Some(red));
        assert_eq!(after, Some(default));
        assert_eq!(context.style().button.normal, default);
    }

    #[test]
    fn nested_styles_restore_in_order() {
        let mut context = context();
        let default = context.style().button.normal;
        let red = Color32::from_rgb(200, 0, 0);
        let blue = Color32::from_rgb(0, 0, 200);
        let mut outer = None;
        let mut inner = None;
        let mut restored = None;
        let mut after = None;

        let _ = context.run(vec2(200.0, 100.0), 1.0, RawInput::default(), |ui| {
            ui.with_style(
                |style| style.button.normal = red,
                |ui| {
                    outer = Some(ui.style().button.normal);
                    ui.with_style(
                        |style| style.button.normal = blue,
                        |ui| {
                            inner = Some(ui.style().button.normal);
                        },
                    );
                    restored = Some(ui.style().button.normal);
                },
            );
            after = Some(ui.style().button.normal);
        });

        assert_eq!(outer, Some(red));
        assert_eq!(inner, Some(blue));
        assert_eq!(restored, Some(red));
        assert_eq!(after, Some(default));
    }

    #[test]
    fn with_style_spacing_applies_inside_the_scope() {
        let mut context = context();
        let default = context.style().spacing;
        let mut first = Rect::NOTHING;
        let mut second = Rect::NOTHING;
        let mut after = Rect::NOTHING;

        let _ = context.run(vec2(200.0, 200.0), 1.0, RawInput::default(), |ui| {
            ui.with_style(
                |style| style.spacing = 2.0,
                |ui| {
                    first = ui.button("one").rect;
                    second = ui.button("two").rect;
                },
            );
            after = ui.button("three").rect;
        });

        assert_eq!(second.min.y, first.max.y + 2.0);
        assert_eq!(after.min.y, second.max.y + default);
    }

    #[test]
    fn with_style_applies_to_widget_painting() {
        let mut context = context();
        let red = Color32::from_rgb(200, 0, 0);
        let frame = context.run(vec2(200.0, 100.0), 1.0, RawInput::default(), |ui| {
            ui.with_style(
                |style| {
                    style.button.normal = red;
                    style.button.corner_radius = 0;
                },
                |ui| {
                    ui.button("x");
                },
            );
        });

        assert!(
            frame
                .paint
                .vertices
                .iter()
                .any(|vertex| vertex.color == red.to_array())
        );
    }

    #[test]
    fn style_mut_persists_for_subsequent_widgets() {
        let mut context = context();
        let mut first = Rect::NOTHING;
        let mut second = Rect::NOTHING;

        let _ = context.run(vec2(200.0, 200.0), 1.0, RawInput::default(), |ui| {
            ui.style_mut().spacing = 3.0;
            first = ui.button("one").rect;
            second = ui.button("two").rect;
        });

        assert_eq!(second.min.y, first.max.y + 3.0);
        assert_eq!(context.style().spacing, 3.0);
    }

    #[test]
    fn interact_reports_pointer_state_for_an_arbitrary_rect() {
        let mut context = context();
        let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(40.0, 20.0));
        let outside = Rect::from_min_size(pos2(100.0, 100.0), vec2(10.0, 10.0));
        let mut inside_response = None;
        let mut outside_response = None;

        let input = RawInput {
            pointers: vec![
                crate::PointerSnapshot::mouse(pos2(15.0, 15.0))
                    .with_down(true)
                    .with_pressed(true),
            ],
            ..Default::default()
        };
        let _ = context.run(vec2(200.0, 200.0), 1.0, input, |ui| {
            inside_response = Some(ui.interact(rect));
            outside_response = Some(ui.interact(outside));
        });

        let inside = inside_response.unwrap();
        assert_eq!(inside.rect, rect);
        assert!(inside.hovered);
        assert!(inside.pressed);
        assert!(inside.down);

        let outside = outside_response.unwrap();
        assert_eq!(
            outside.rect,
            Rect::from_min_size(pos2(100.0, 100.0), vec2(10.0, 10.0))
        );
        assert!(!outside.hovered);
        assert!(!outside.pressed);
        assert!(!outside.down);
    }

    #[test]
    fn interact_is_clipped_to_the_current_region() {
        let mut context = context();
        let rect = Rect::from_min_size(pos2(0.0, 40.0), vec2(20.0, 20.0));
        let mut hovered_at = |pointer| {
            let mut hovered = None;
            let input = RawInput {
                pointers: vec![crate::PointerSnapshot::mouse(pointer)],
                ..Default::default()
            };
            let _ = context.run(vec2(200.0, 200.0), 1.0, input, |ui| {
                ui.pane(vec2(100.0, 50.0), Vec2::ZERO, |ui| {
                    hovered = Some(ui.interact(rect).hovered);
                });
            });
            hovered.unwrap()
        };

        assert!(hovered_at(pos2(10.0, 45.0)));
        // The pointer is over `rect`, but the pane's clip ends at y=50.
        assert!(!hovered_at(pos2(10.0, 55.0)));
    }

    #[test]
    fn pointer_interact_captures_one_pointer_beyond_the_rect() {
        let mut context = context();
        let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(40.0, 40.0));
        let mut state = PointerState::new();
        let touch = crate::PointerSnapshot::touch(crate::PointerId(1), pos2(15.0, 15.0))
            .with_down(true)
            .with_pressed(true);
        let other = crate::PointerSnapshot::touch(crate::PointerId(2), pos2(110.0, 110.0))
            .with_down(true)
            .with_pressed(true);
        let mut first = None;
        let input = RawInput {
            pointers: vec![touch, other],
            ..Default::default()
        };
        let _ = context.run(vec2(200.0, 200.0), 1.0, input, |ui| {
            first = Some(ui.pointer_interact(rect, &mut state));
        });
        let first = first.unwrap();
        assert!(first.pressed);
        assert!(first.active);
        assert_eq!(first.pointer, Some(touch.id));

        // The captured pointer leaves the rect while another pointer presses inside it.
        let moved = crate::PointerSnapshot {
            pos: Some(pos2(150.0, 150.0)),
            delta: vec2(135.0, 135.0),
            ..touch
        };
        let input = RawInput {
            pointers: vec![moved, other],
            ..Default::default()
        };
        let mut second = None;
        let _ = context.run(vec2(200.0, 200.0), 1.0, input, |ui| {
            second = Some(ui.pointer_interact(rect, &mut state));
        });
        let second = second.unwrap();
        assert!(second.active);
        assert!(!second.pressed);
        assert_eq!(second.pointer, Some(touch.id));
        assert_eq!(second.pos, Some(pos2(150.0, 150.0)));
        assert_eq!(second.delta, vec2(135.0, 135.0));

        let released = crate::PointerSnapshot {
            pos: Some(pos2(150.0, 150.0)),
            down: false,
            released: true,
            ..moved
        };
        let input = RawInput {
            pointers: vec![released],
            ..Default::default()
        };
        let mut third = None;
        let _ = context.run(vec2(200.0, 200.0), 1.0, input, |ui| {
            third = Some(ui.pointer_interact(rect, &mut state));
        });
        let third = third.unwrap();
        assert!(third.released);
        assert!(!third.active);
        assert!(!state.is_active());
    }

    #[test]
    fn one_pointer_does_not_activate_two_overlapping_widgets() {
        let mut context = context();
        let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(40.0, 40.0));
        let input = RawInput {
            pointers: vec![
                crate::PointerSnapshot::mouse(pos2(20.0, 20.0))
                    .with_down(true)
                    .with_pressed(true),
            ],
            ..Default::default()
        };
        let mut first = None;
        let mut second = None;
        let _ = context.run(vec2(200.0, 200.0), 1.0, input, |ui| {
            first = Some(ui.interact(rect));
            second = Some(ui.interact(rect));
        });
        let first = first.unwrap();
        let second = second.unwrap();
        assert!(first.pressed);
        assert!(!second.hovered);
        assert!(!second.pressed);
        assert!(!second.down);
    }

    #[test]
    fn two_pointers_can_capture_two_widgets_in_the_same_frame() {
        let mut context = context();
        let left = Rect::from_min_size(pos2(0.0, 0.0), vec2(50.0, 50.0));
        let right = Rect::from_min_size(pos2(100.0, 0.0), vec2(50.0, 50.0));
        let mut left_state = PointerState::new();
        let mut right_state = PointerState::new();
        let touch1 = crate::PointerSnapshot::touch(crate::PointerId(1), pos2(10.0, 10.0))
            .with_down(true)
            .with_pressed(true);
        let touch2 = crate::PointerSnapshot::touch(crate::PointerId(2), pos2(110.0, 10.0))
            .with_down(true)
            .with_pressed(true);
        let input = RawInput {
            pointers: vec![touch1, touch2],
            ..Default::default()
        };
        let mut left_response = None;
        let mut right_response = None;
        let _ = context.run(vec2(200.0, 200.0), 1.0, input, |ui| {
            left_response = Some(ui.pointer_interact(left, &mut left_state));
            right_response = Some(ui.pointer_interact(right, &mut right_state));
        });
        let left_response = left_response.unwrap();
        let right_response = right_response.unwrap();
        assert!(left_response.pressed);
        assert_eq!(left_response.pointer, Some(touch1.id));
        assert!(right_response.pressed);
        assert_eq!(right_response.pointer, Some(touch2.id));
    }

    #[test]
    fn key_events_are_consumed_in_build_order() {
        let mut context = context();
        let input = RawInput {
            keys: vec![
                KeyEvent::pressed(Key::Character('a')),
                KeyEvent::released(Key::Character('a')),
                KeyEvent::pressed(Key::Enter),
            ],
            ..Default::default()
        };
        let mut first = Vec::new();
        let mut remaining = Vec::new();
        let mut rest = Vec::new();
        let mut after_all = Vec::new();
        let mut consumed_count = 0;
        let mut all_count = 0;

        let _ = context.run(vec2(200.0, 100.0), 1.0, input, |ui| {
            consumed_count = ui.consume_key_events(|event| {
                if event.key == Key::Character('a') {
                    first.push(*event);
                    true
                } else {
                    false
                }
            });
            remaining = ui.key_events().collect();
            rest = ui.key_events().collect();
            all_count = ui.consume_all_key_events();
            after_all = ui.key_events().collect();
        });

        assert_eq!(
            first,
            vec![
                KeyEvent::pressed(Key::Character('a')),
                KeyEvent::released(Key::Character('a')),
            ]
        );
        assert_eq!(consumed_count, 2);
        assert_eq!(remaining, vec![KeyEvent::pressed(Key::Enter)]);
        assert_eq!(rest, vec![KeyEvent::pressed(Key::Enter)]);
        assert_eq!(all_count, 1);
        assert!(after_all.is_empty());
    }

    #[test]
    fn consume_key_event_stops_after_first_match() {
        let mut context = context();
        let input = RawInput {
            keys: vec![
                KeyEvent::pressed(Key::Character('a')),
                KeyEvent::pressed(Key::Character('a')),
                KeyEvent::pressed(Key::Enter),
            ],
            ..Default::default()
        };
        let mut visited = Vec::new();
        let mut found = false;
        let mut remaining = Vec::new();

        let _ = context.run(vec2(200.0, 100.0), 1.0, input, |ui| {
            found = ui.consume_key_event(|event| {
                visited.push(*event);
                event.key == Key::Character('a')
            });
            remaining = ui.key_events().collect();
        });

        assert!(found);
        assert_eq!(visited, vec![KeyEvent::pressed(Key::Character('a'))]);
        assert_eq!(
            remaining,
            vec![
                KeyEvent::pressed(Key::Character('a')),
                KeyEvent::pressed(Key::Enter),
            ]
        );
    }

    #[test]
    fn consume_key_event_returns_false_without_match() {
        let mut context = context();
        let input = RawInput {
            keys: vec![
                KeyEvent::pressed(Key::Character('a')),
                KeyEvent::released(Key::Character('a')),
            ],
            ..Default::default()
        };
        let mut visited = Vec::new();
        let mut found = true;
        let mut remaining = Vec::new();

        let _ = context.run(vec2(200.0, 100.0), 1.0, input, |ui| {
            found = ui.consume_key_event(|event| {
                visited.push(*event);
                false
            });
            remaining = ui.key_events().collect();
        });

        assert!(!found);
        assert_eq!(
            visited,
            vec![
                KeyEvent::pressed(Key::Character('a')),
                KeyEvent::released(Key::Character('a')),
            ]
        );
        assert_eq!(
            remaining,
            vec![
                KeyEvent::pressed(Key::Character('a')),
                KeyEvent::released(Key::Character('a')),
            ]
        );
    }

    #[test]
    fn consume_key_event_exact_compares_state_and_repeat() {
        let mut context = context();
        let press = KeyEvent::pressed(Key::Character('a'));
        let repeat = press.with_repeat(true);
        let release = KeyEvent::released(Key::Character('a'));
        let input = RawInput {
            keys: vec![repeat, press, press, release],
            ..Default::default()
        };
        let mut results = Vec::new();
        let mut remaining = Vec::new();

        let _ = context.run(vec2(200.0, 100.0), 1.0, input, |ui| {
            results.push(ui.consume_key_event_exact(press));
            results.push(ui.consume_key_event_exact(release));
            results.push(ui.consume_key_event_exact(press));
            results.push(ui.consume_key_event_exact(press));
            remaining = ui.key_events().collect();
        });

        assert_eq!(results, vec![true, true, true, false]);
        assert_eq!(remaining, vec![repeat]);
    }

    #[test]
    fn consume_key_events_exact_consumes_all_equal_events() {
        let mut context = context();
        let press = KeyEvent::pressed(Key::Character('a'));
        let repeat = press.with_repeat(true);
        let release = KeyEvent::released(Key::Character('a'));
        let input = RawInput {
            keys: vec![press, repeat, press, release],
            ..Default::default()
        };
        let mut consumed = 0;
        let mut remaining = Vec::new();

        let _ = context.run(vec2(200.0, 100.0), 1.0, input, |ui| {
            consumed = ui.consume_key_events_exact(press);
            remaining = ui.key_events().collect();
        });

        assert_eq!(consumed, 2);
        assert_eq!(remaining, vec![repeat, release]);
    }

    #[test]
    fn consume_key_events_visits_matching_events_eagerly() {
        let mut context = context();
        let input = RawInput {
            keys: vec![
                KeyEvent::pressed(Key::Character('a')),
                KeyEvent::released(Key::Character('a')),
            ],
            ..Default::default()
        };
        let mut pressed = Vec::new();
        let mut remaining = Vec::new();

        let _ = context.run(vec2(200.0, 100.0), 1.0, input, |ui| {
            ui.consume_key_events(|event| {
                if event.is_pressed() {
                    pressed.push(*event);
                    true
                } else {
                    false
                }
            });
            remaining = ui.key_events().collect();
        });

        assert_eq!(pressed, vec![KeyEvent::pressed(Key::Character('a'))]);
        assert_eq!(remaining, vec![KeyEvent::released(Key::Character('a'))]);
    }

    #[test]
    fn size_reports_the_current_region_extent() {
        let mut context = context();
        let mut root = Vec2::ZERO;
        let mut inside = Vec2::ZERO;

        let _ = context.run(vec2(200.0, 100.0), 1.0, RawInput::default(), |ui| {
            root = ui.size();
            ui.sized_flow(vec2(80.0, 40.0), FlowConfig::vertical(), |ui| {
                inside = ui.size();
            });
        });

        assert_eq!(root, vec2(200.0, 100.0));
        assert_eq!(inside, vec2(80.0, 40.0));
    }

    #[test]
    fn deferred_builders_run_after_the_build_in_registration_order() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let mut context = context();
        let red = Color32::from_rgb(200, 0, 0);
        let blue = Color32::from_rgb(0, 0, 200);
        let green = Color32::from_rgb(0, 200, 0);
        let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(20.0, 20.0));
        let build_finished = Arc::new(AtomicBool::new(false));
        let build_finished_in_deferred = build_finished.clone();

        let frame = context.run(vec2(100.0, 100.0), 1.0, RawInput::default(), |ui| {
            ui.paint_shape(Shape::Rect(crate::RectShape::new(rect, red)));
            ui.defer(move |ui| {
                assert!(
                    build_finished_in_deferred.load(Ordering::Relaxed),
                    "deferred builders run after the main build returns"
                );
                ui.paint_shape(Shape::Rect(crate::RectShape::new(rect, blue)));
                ui.defer(move |ui| {
                    ui.paint_shape(Shape::Rect(crate::RectShape::new(rect, green)));
                });
            });
            ui.defer(move |ui| {
                ui.paint_shape(Shape::Rect(crate::RectShape::new(rect, red)));
            });
            build_finished.store(true, Ordering::Relaxed);
        });

        let colors: Vec<_> = frame
            .paint
            .vertices
            .iter()
            .map(|vertex| vertex.color)
            .collect();
        let red = red.to_array();
        let blue = blue.to_array();
        let green = green.to_array();
        let first_blue = colors.iter().position(|c| *c == blue).unwrap();
        let main_red = colors[..first_blue]
            .iter()
            .rposition(|c| *c == red)
            .unwrap();
        let last_blue = colors.iter().rposition(|c| *c == blue).unwrap();
        let deferred_red = colors.iter().rposition(|c| *c == red).unwrap();
        let first_green = colors.iter().position(|c| *c == green).unwrap();
        assert!(
            main_red < first_blue,
            "deferred overlay paints above the main build"
        );
        assert!(
            last_blue < deferred_red,
            "the second deferred overlay paints above the first"
        );
        assert!(
            deferred_red < first_green,
            "a nested deferred overlay paints above the overlay that queued it"
        );
    }

    #[test]
    fn deferred_builders_use_a_fresh_root_ui_and_clip() {
        let mut context = context();
        let full = Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0));
        let overlay = Rect::from_min_size(pos2(80.0, 80.0), vec2(10.0, 10.0));
        let color = Color32::from_rgb(0, 200, 0);

        let frame = context.run(vec2(100.0, 100.0), 1.0, RawInput::default(), |ui| {
            ui.pane(vec2(40.0, 40.0), vec2(5.0, 5.0), |ui| {
                assert!(ui.clip != full);
                ui.defer(move |ui| {
                    assert_eq!(ui.origin(), Pos2::ZERO);
                    assert_eq!(ui.size(), vec2(100.0, 100.0));
                    assert_eq!(ui.clip, full);
                    ui.paint_shape(Shape::Rect(crate::RectShape::new(overlay, color)));
                });
            });
        });

        assert!(
            frame
                .paint
                .vertices
                .iter()
                .any(|vertex| vertex.pos == [80.0, 80.0])
        );
        assert_eq!(frame.paint.draws.last().unwrap().clip_rect, full);
    }
}
