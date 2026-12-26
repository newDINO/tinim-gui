//! Automatic placement for text tooltips.

use tinim_paint::{Pos2, Rect, Vec2, vec2};

use super::Ui;
use super::layout::Align2;

impl Ui<'_> {
    /// Queues a text tooltip anchored at `anchor`, usually the mouse position.
    ///
    /// The tooltip is painted as a deferred overlay, above the main build. Its text is measured
    /// with [`Ui::measure_text`] using the current [`Style::tooltip`](crate::Style::tooltip)
    /// settings, wrapping at the smaller of the configured maximum width and the viewport width
    /// minus margins. The box opens to the right and below `anchor`; when that would leave the
    /// viewport it flips to the left and/or above, then clamps to the viewport margins.
    ///
    /// `text` is stored until the deferred build runs, so owned or static text works without
    /// borrowing frame-local state. For arbitrary overlay content, use [`Ui::defer`] together
    /// with [`Ui::measure_text`] to lay out the box yourself.
    ///
    /// # Example
    ///
    /// ```
    /// # use tinim_gui::{Context, RawInput, TextureId, vec2};
    /// # let mut context = Context::new(TextureId(1));
    /// let _frame = context.run(vec2(320.0, 200.0), 1.0, RawInput::default(), |ui| {
    ///     let response = ui.button("Hover me");
    ///     if response.hovered
    ///         && let Some(pointer) = ui.input().mouse_pos()
    ///     {
    ///         ui.defer_tooltip(pointer, "A tooltip near the mouse pointer.");
    ///     }
    /// });
    /// ```
    pub fn defer_tooltip(&mut self, anchor: Pos2, text: impl Into<String>) {
        let text = text.into();
        self.defer(move |ui| ui.paint_text_tooltip(anchor, &text));
    }

    fn paint_text_tooltip(&mut self, anchor: Pos2, text: &str) {
        let style = self.ctx.style().tooltip.clone();
        let viewport = Rect::from_min_size(Pos2::ZERO, self.size());
        let margin = non_negative(style.margin);
        let offset = non_negative(style.offset);
        let available = Vec2::new(
            (viewport.width() - margin * 2.0).max(0.0),
            (viewport.height() - margin * 2.0).max(0.0),
        );
        let inset = style.frame.inset().size();
        let max_outer_width = non_negative(style.max_width).min(available.x);
        let max_text_width = (max_outer_width - inset.x).max(0.0);
        let text_size = self.measure_text(text, Some(max_text_width));
        let frame_size = Vec2::new(
            (text_size.x + inset.x).min(available.x),
            (text_size.y + inset.y).min(available.y),
        );
        let pos = place_tooltip(anchor, frame_size, viewport, offset, margin);
        let rect = Rect::from_min_size(pos, frame_size);
        let content = style.frame.content_rect(rect);
        let text_rect = Rect::from_min_size(content.min, vec2(max_text_width, content.height()));

        self.paint_frame(rect, style.frame);
        self.place_at(pos, |ui| {
            ui.pane(frame_size, Vec2::ZERO, |ui| {
                ui.text_in(text, text_rect, Align2::LEFT_TOP, style.text_color);
            });
        });
    }
}

/// Places a tooltip of `size` near `anchor`, flipping to stay inside `viewport` and then clamping
/// to `margin` away from every edge.
fn place_tooltip(anchor: Pos2, size: Vec2, viewport: Rect, offset: f32, margin: f32) -> Pos2 {
    let min = viewport.min + vec2(margin, margin);
    let max = (viewport.max - vec2(margin, margin) - size).max(min);
    if !anchor.x.is_finite() || !anchor.y.is_finite() {
        return min;
    }

    let mut pos = anchor + vec2(offset, offset);
    if pos.x + size.x > viewport.max.x - margin {
        pos.x = anchor.x - offset - size.x;
    }
    if pos.y + size.y > viewport.max.y - margin {
        pos.y = anchor.y - offset - size.y;
    }
    Pos2::new(pos.x.clamp(min.x, max.x), pos.y.clamp(min.y, max.y))
}

fn non_negative(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::test_util::context;
    use crate::{RawInput, pos2};

    #[test]
    fn placement_prefers_the_lower_right_and_flips_at_the_edges() {
        let viewport = Rect::from_min_size(Pos2::ZERO, vec2(200.0, 100.0));
        let size = vec2(50.0, 20.0);

        assert_eq!(
            place_tooltip(pos2(10.0, 20.0), size, viewport, 12.0, 8.0),
            pos2(22.0, 32.0)
        );
        assert_eq!(
            place_tooltip(pos2(190.0, 90.0), size, viewport, 12.0, 8.0),
            pos2(128.0, 58.0)
        );
        assert_eq!(
            place_tooltip(pos2(190.0, 20.0), size, viewport, 12.0, 8.0),
            pos2(128.0, 32.0)
        );
        assert_eq!(
            place_tooltip(pos2(10.0, 90.0), size, viewport, 12.0, 8.0),
            pos2(22.0, 58.0)
        );
    }

    #[test]
    fn placement_clamps_to_the_margins_when_both_sides_do_not_fit() {
        let viewport = Rect::from_min_size(Pos2::ZERO, vec2(200.0, 100.0));

        assert_eq!(
            place_tooltip(pos2(-50.0, -50.0), vec2(80.0, 40.0), viewport, 12.0, 8.0),
            pos2(8.0, 8.0)
        );
        assert_eq!(
            place_tooltip(pos2(500.0, 500.0), vec2(80.0, 40.0), viewport, 12.0, 8.0),
            pos2(112.0, 52.0)
        );
    }

    #[test]
    fn deferred_tooltip_paints_inside_the_viewport() {
        let mut context = context();
        let frame = context.run(vec2(200.0, 100.0), 1.0, RawInput::default(), |ui| {
            ui.defer_tooltip(pos2(190.0, 90.0), "hello tooltip");
        });

        assert!(!frame.paint.vertices.is_empty());
        assert!(
            frame
                .paint
                .vertices
                .iter()
                .all(|vertex| vertex.pos[0] >= 0.0
                    && vertex.pos[0] <= 200.0
                    && vertex.pos[1] >= 0.0
                    && vertex.pos[1] <= 100.0)
        );
    }
}
