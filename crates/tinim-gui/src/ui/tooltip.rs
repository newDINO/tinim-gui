//! Automatic placement for text tooltips.

use tinim_paint::{Pos2, Rect, Vec2, vec2};

use super::Ui;
use super::layout::Align2;
use super::overlay::{non_negative, place_overlay};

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
        let pos = place_overlay(anchor, frame_size, viewport, offset, margin);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::test_util::context;
    use crate::{RawInput, pos2};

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
