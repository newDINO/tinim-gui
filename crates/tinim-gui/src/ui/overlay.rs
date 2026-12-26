//! Deferred overlays placed near an anchor point.

use tinim_paint::{Pos2, Rect, Vec2, vec2};

use super::Ui;
use crate::style::FrameStyle;

/// Placement options for [`Ui::defer_overlay_with`](crate::Ui::defer_overlay_with).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayOptions {
    /// Distance between the anchor point and the overlay, in logical points.
    pub offset: f32,
    /// Minimum distance between the overlay and the viewport edges, in logical points.
    pub margin: f32,
}

impl Default for OverlayOptions {
    fn default() -> Self {
        Self {
            offset: 12.0,
            margin: 8.0,
        }
    }
}

impl Ui<'_> {
    /// Queues a fixed-size overlay anchored at `anchor`, usually the mouse position.
    ///
    /// The overlay is painted as a deferred overlay, above the main build. `size` is the outer
    /// overlay size before clamping: the effective size is capped at the viewport minus the
    /// margins, then the overlay opens to the right and below `anchor`. If that would leave the
    /// viewport it flips to the left and/or above, and finally clamps to the viewport margins.
    ///
    /// `build` receives a fresh root [`Ui`] positioned at the final overlay rectangle. Its
    /// [`Ui::origin`] is the rectangle's top-left corner, [`Ui::size`] is the effective overlay
    /// size, and its clip and painter clip are limited to that rectangle. The closure is
    /// responsible for painting the overlay's background and content; anything painted outside
    /// the rectangle is clipped. Content may be arbitrary `Ui` shapes and widgets, not just text.
    ///
    /// `build` is stored until the end of the frame, so it must be `'static` and capture only
    /// owned or static data. Like [`Ui::defer`], the fresh `Ui` does not inherit pointer claims,
    /// consumed key events or remaining scroll from the main build, so this is intended for
    /// display overlays rather than interactive panels. Use [`Ui::defer_overlay_with`] to change
    /// the anchor offset and viewport margin.
    ///
    /// # Example
    ///
    /// ```
    /// # use tinim_gui::{Color32, Context, RawInput, Rect, RectShape, Shape, TextureId, vec2};
    /// # let mut context = Context::new(TextureId(1));
    /// let _frame = context.run(vec2(320.0, 200.0), 1.0, RawInput::default(), |ui| {
    ///     let response = ui.button("Hover me");
    ///     if response.hovered
    ///         && let Some(pointer) = ui.input().mouse_pos()
    ///     {
    ///         ui.defer_overlay(pointer, vec2(120.0, 60.0), |ui| {
    ///             let rect = Rect::from_min_size(ui.origin(), ui.size());
    ///             ui.paint_shape(Shape::Rect(RectShape::new(rect, Color32::WHITE)));
    ///             ui.text_in("card", rect, tinim_gui::Align2::CENTER, Color32::BLACK);
    ///         });
    ///     }
    /// });
    /// ```
    pub fn defer_overlay(
        &mut self,
        anchor: Pos2,
        size: Vec2,
        build: impl for<'u> FnOnce(&mut Ui<'u>) + 'static,
    ) {
        self.defer_overlay_with(anchor, size, OverlayOptions::default(), build);
    }

    /// Queues a fixed-size overlay with explicit placement options.
    ///
    /// See [`Ui::defer_overlay`] for the layout, clipping and lifetime rules.
    pub fn defer_overlay_with(
        &mut self,
        anchor: Pos2,
        size: Vec2,
        options: OverlayOptions,
        build: impl for<'u> FnOnce(&mut Ui<'u>) + 'static,
    ) {
        self.defer(move |ui| {
            let viewport = Rect::from_min_size(Pos2::ZERO, ui.size());
            let margin = non_negative(options.margin);
            let offset = non_negative(options.offset);
            let available = Vec2::new(
                (viewport.width() - margin * 2.0).max(0.0),
                (viewport.height() - margin * 2.0).max(0.0),
            );
            let overlay_size = Vec2::new(
                non_negative(size.x).min(available.x),
                non_negative(size.y).min(available.y),
            );
            let pos = place_overlay(anchor, overlay_size, viewport, offset, margin);
            ui.place_at(pos, move |ui| {
                let _ = ui.pane(overlay_size, Vec2::ZERO, |ui| build(ui));
            });
        });
    }

    /// Queues a measured deferred overlay whose size comes from the previous frame.
    ///
    /// This builds on [`Ui::defer_overlay`]'s placement and clipping, but derives the overlay
    /// size automatically from a content-sized [`Ui::frame`] with `frame` as its outer style.
    /// `build` populates the frame's content in normal flow (labels, widgets, shapes, etc.); the
    /// library paints the frame around the measured content, so the closure does not need to
    /// paint its own outer background.
    ///
    /// `max_size` bounds the content layout and is also the placement estimate on the first frame
    /// (or when no measured overlay was queued in the previous frame). Each deferred build
    /// measures the actual outer frame size and stores it in the context; the next frame places
    /// the overlay using that previous size, so it hugs the anchor more closely and flips/clamps
    /// with its actual footprint. If content grows beyond the previous estimate, it may be clipped
    /// at the viewport edge for one frame while still staying inside the window; the following
    /// frame uses the new measurement.
    ///
    /// `build` must be `'static` and capture only owned or static data. The fresh deferred `Ui`
    /// does not inherit pointer claims, consumed key events or remaining scroll, so this is for
    /// display overlays rather than interactive panels.
    ///
    /// # One overlay per frame
    ///
    /// The context owns the single size cache, so call sites do not need to create or pass a
    /// state object for every hoverable region. Only the first call in a frame queues an overlay
    /// and returns `true`; later calls in the same frame are ignored and return `false`. This also
    /// means a page or list can queue its hovered item directly without a separate `queued` flag.
    /// If no measured overlay is queued in a frame, the cached size is dropped, so the next
    /// appearance starts from `max_size`. Switching directly between two overlays uses the
    /// previous overlay's size as a one-frame placement estimate before the new measurement is
    /// written back.
    ///
    /// # Example
    ///
    /// ```
    /// # use tinim_gui::{Color32, Context, FrameStyle, RawInput, TextureId, vec2};
    /// # let mut context = Context::new(TextureId(1));
    /// let frame = FrameStyle {
    ///     background: Color32::WHITE,
    ///     ..FrameStyle::default()
    /// };
    /// let _output = context.run(vec2(320.0, 200.0), 1.0, RawInput::default(), |ui| {
    ///     let first = ui.button("First");
    ///     if first.hovered
    ///         && let Some(pointer) = ui.input().mouse_pos()
    ///     {
    ///         ui.defer_measured_overlay(
    ///             pointer,
    ///             vec2(220.0, 160.0),
    ///             frame,
    ///             |ui| {
    ///                 ui.label("Measured overlay content");
    ///             },
    ///         );
    ///     }
    /// });
    /// ```
    pub fn defer_measured_overlay(
        &mut self,
        anchor: Pos2,
        max_size: Vec2,
        frame: FrameStyle,
        build: impl for<'u> FnOnce(&mut Ui<'u>) + 'static,
    ) -> bool {
        self.defer_measured_overlay_with(anchor, max_size, frame, OverlayOptions::default(), build)
    }

    /// Queues a measured deferred overlay with explicit placement options.
    ///
    /// See [`Ui::defer_measured_overlay`] for layout, measurement, single-overlay-per-frame and
    /// lifetime rules.
    pub fn defer_measured_overlay_with(
        &mut self,
        anchor: Pos2,
        max_size: Vec2,
        frame: FrameStyle,
        options: OverlayOptions,
        build: impl for<'u> FnOnce(&mut Ui<'u>) + 'static,
    ) -> bool {
        if self.ctx.measured_overlay_queued {
            return false;
        }
        self.ctx.measured_overlay_queued = true;
        let previous_size = self.ctx.measured_overlay_size;
        self.defer(move |ui| {
            let viewport = Rect::from_min_size(Pos2::ZERO, ui.size());
            let margin = non_negative(options.margin);
            let offset = non_negative(options.offset);
            let available = Vec2::new(
                (viewport.width() - margin * 2.0).max(0.0),
                (viewport.height() - margin * 2.0).max(0.0),
            );
            let max_size = Vec2::new(
                non_negative(max_size.x).min(available.x),
                non_negative(max_size.y).min(available.y),
            );
            let estimate = match previous_size {
                Some(size) => Vec2::new(
                    non_negative(size.x).min(max_size.x),
                    non_negative(size.y).min(max_size.y),
                ),
                None => max_size,
            };
            let pos = place_overlay(anchor, estimate, viewport, offset, margin);
            let actual = ui.place_at(pos, move |ui| {
                let (actual, _) = ui.pane(max_size, Vec2::ZERO, move |ui| {
                    let (_, response) = ui.frame(frame, build);
                    response.rect.size()
                });
                actual
            });
            let actual = Vec2::new(
                non_negative(actual.x).min(max_size.x),
                non_negative(actual.y).min(max_size.y),
            );
            ui.ctx.measured_overlay_size = Some(actual);
        });
        true
    }
}

/// Places an overlay of `size` near `anchor`, flipping to stay inside `viewport` and then
/// clamping to `margin` away from every edge.
pub(super) fn place_overlay(
    anchor: Pos2,
    size: Vec2,
    viewport: Rect,
    offset: f32,
    margin: f32,
) -> Pos2 {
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

pub(super) fn non_negative(value: f32) -> f32 {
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
    use crate::{Color32, RawInput, Shape, pos2};

    #[test]
    fn placement_prefers_the_lower_right_and_flips_at_the_edges() {
        let viewport = Rect::from_min_size(Pos2::ZERO, vec2(200.0, 100.0));
        let size = vec2(50.0, 20.0);

        assert_eq!(
            place_overlay(pos2(10.0, 20.0), size, viewport, 12.0, 8.0),
            pos2(22.0, 32.0)
        );
        assert_eq!(
            place_overlay(pos2(190.0, 90.0), size, viewport, 12.0, 8.0),
            pos2(128.0, 58.0)
        );
        assert_eq!(
            place_overlay(pos2(190.0, 20.0), size, viewport, 12.0, 8.0),
            pos2(128.0, 32.0)
        );
        assert_eq!(
            place_overlay(pos2(10.0, 90.0), size, viewport, 12.0, 8.0),
            pos2(22.0, 58.0)
        );
    }

    #[test]
    fn placement_clamps_to_the_margins_when_both_sides_do_not_fit() {
        let viewport = Rect::from_min_size(Pos2::ZERO, vec2(200.0, 100.0));

        assert_eq!(
            place_overlay(pos2(-50.0, -50.0), vec2(80.0, 40.0), viewport, 12.0, 8.0),
            pos2(8.0, 8.0)
        );
        assert_eq!(
            place_overlay(pos2(500.0, 500.0), vec2(80.0, 40.0), viewport, 12.0, 8.0),
            pos2(112.0, 52.0)
        );
    }

    #[test]
    fn deferred_overlay_gets_a_rooted_clipped_rectangle() {
        use std::sync::{Arc, Mutex};

        let mut context = context();
        let seen = Arc::new(Mutex::new(None));
        let seen_in_overlay = seen.clone();
        let color = Color32::from_rgb(200, 80, 40);
        let frame = context.run(vec2(200.0, 100.0), 1.0, RawInput::default(), |ui| {
            ui.defer_overlay(pos2(190.0, 90.0), vec2(60.0, 30.0), move |ui| {
                *seen_in_overlay.lock().unwrap() = Some((ui.origin(), ui.size()));
                let rect = Rect::from_min_size(ui.origin(), ui.size());
                ui.paint_shape(Shape::Rect(crate::RectShape::new(rect, color)));
            });
        });

        let (origin, size) = seen.lock().unwrap().unwrap();
        assert_eq!(origin, pos2(118.0, 48.0));
        assert_eq!(size, vec2(60.0, 30.0));
        assert_eq!(
            frame.paint.draws.last().unwrap().clip_rect,
            Rect::from_min_size(origin, size)
        );
        assert!(
            frame
                .paint
                .vertices
                .iter()
                .any(|vertex| { vertex.color == color.to_array() && vertex.pos == [118.0, 48.0] })
        );
    }

    #[test]
    fn deferred_overlay_clamps_its_size_to_the_viewport_margins() {
        use std::sync::{Arc, Mutex};

        let mut context = context();
        let seen = Arc::new(Mutex::new(None));
        let seen_in_overlay = seen.clone();
        let frame = context.run(vec2(200.0, 100.0), 1.0, RawInput::default(), |ui| {
            ui.defer_overlay_with(
                pos2(10.0, 10.0),
                vec2(500.0, 500.0),
                OverlayOptions {
                    offset: 4.0,
                    margin: 3.0,
                },
                move |ui| {
                    *seen_in_overlay.lock().unwrap() = Some((ui.origin(), ui.size()));
                },
            );
        });

        let (origin, size) = seen.lock().unwrap().unwrap();
        assert_eq!(size, vec2(194.0, 94.0));
        assert_eq!(origin, pos2(3.0, 3.0));
        assert!(frame.paint.draws.is_empty());
    }

    #[test]
    fn measured_overlay_uses_previous_size_for_placement() {
        let mut context = context();
        let frame_style = FrameStyle {
            background: Color32::WHITE,
            ..FrameStyle::default()
        };

        let frame = context.run(vec2(300.0, 200.0), 1.0, RawInput::default(), |ui| {
            ui.defer_measured_overlay(pos2(200.0, 20.0), vec2(150.0, 100.0), frame_style, |ui| {
                ui.label("hi");
            });
        });
        let first_x = frame
            .paint
            .vertices
            .iter()
            .map(|vertex| vertex.pos[0])
            .fold(f32::INFINITY, f32::min);
        // Without a measurement the fallback max width flips the overlay to the left.
        assert_eq!(first_x, 200.0 - 12.0 - 150.0);
        drop(frame);
        let first_size = context.measured_overlay_size.unwrap();
        assert!(first_size.x < 80.0);

        let frame = context.run(vec2(300.0, 200.0), 1.0, RawInput::default(), |ui| {
            ui.defer_measured_overlay(pos2(200.0, 20.0), vec2(150.0, 100.0), frame_style, |ui| {
                ui.label("hi");
            });
        });
        let second_x = frame
            .paint
            .vertices
            .iter()
            .map(|vertex| vertex.pos[0])
            .fold(f32::INFINITY, f32::min);
        // With the previous measured size it fits on the right side of the pointer.
        assert_eq!(second_x, 200.0 + 12.0);
    }

    #[test]
    fn measured_overlay_layout_can_grow_beyond_the_previous_size() {
        let mut context = context();
        let frame_style = FrameStyle {
            background: Color32::WHITE,
            ..FrameStyle::default()
        };

        let frame = context.run(vec2(300.0, 200.0), 1.0, RawInput::default(), |ui| {
            ui.defer_measured_overlay(pos2(10.0, 10.0), vec2(200.0, 120.0), frame_style, |ui| {
                ui.label("hi");
            });
        });
        drop(frame);
        let small = context.measured_overlay_size.unwrap();

        let frame = context.run(vec2(300.0, 200.0), 1.0, RawInput::default(), |ui| {
            ui.defer_measured_overlay(pos2(10.0, 10.0), vec2(200.0, 120.0), frame_style, |ui| {
                ui.label("Much longer content should measure wider than the previous frame.");
            });
        });
        assert!(
            frame
                .paint
                .vertices
                .iter()
                .all(|vertex| vertex.pos[0] >= 0.0
                    && vertex.pos[0] <= 300.0
                    && vertex.pos[1] >= 0.0
                    && vertex.pos[1] <= 200.0)
        );
        drop(frame);
        let large = context.measured_overlay_size.unwrap();
        assert!(large.x > small.x, "small: {small:?}, large: {large:?}");
        assert!(large.x <= 200.0);
        assert!(large.y <= 120.0);
    }

    #[test]
    fn only_the_first_measured_overlay_in_a_frame_is_queued() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let mut context = context();
        let frame_style = FrameStyle {
            background: Color32::WHITE,
            ..FrameStyle::default()
        };
        let second_ran = Arc::new(AtomicBool::new(false));
        let second_ran_in_closure = second_ran.clone();
        let mut first_queued = false;
        let mut second_queued = true;

        let _frame = context.run(vec2(300.0, 200.0), 1.0, RawInput::default(), |ui| {
            first_queued = ui.defer_measured_overlay(
                pos2(10.0, 10.0),
                vec2(200.0, 120.0),
                frame_style,
                |ui| {
                    ui.label("first");
                },
            );
            second_queued = ui.defer_measured_overlay(
                pos2(10.0, 10.0),
                vec2(200.0, 120.0),
                frame_style,
                move |ui| {
                    second_ran_in_closure.store(true, Ordering::Relaxed);
                    ui.label("second");
                },
            );
        });

        assert!(first_queued);
        assert!(!second_queued);
        assert!(!second_ran.load(Ordering::Relaxed));
    }

    #[test]
    fn measured_overlay_cache_clears_after_a_frame_without_one() {
        let mut context = context();
        let frame_style = FrameStyle {
            background: Color32::WHITE,
            ..FrameStyle::default()
        };

        let frame = context.run(vec2(300.0, 200.0), 1.0, RawInput::default(), |ui| {
            ui.defer_measured_overlay(pos2(10.0, 10.0), vec2(200.0, 120.0), frame_style, |ui| {
                ui.label("hi");
            });
        });
        drop(frame);
        assert!(context.measured_overlay_size.is_some());

        let _ = context.run(vec2(300.0, 200.0), 1.0, RawInput::default(), |_| {});
        assert_eq!(context.measured_overlay_size, None);
    }
}
