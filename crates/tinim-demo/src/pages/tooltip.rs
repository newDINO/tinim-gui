//! Text tooltip and generic overlay showcase.

use tinim_gui::{
    Align, Align2, CircleShape, Color32, CursorIcon, FlowConfig, Rect, RectShape, Response,
    ScrollState, Shape, Ui, vec2,
};

use super::page;
use crate::Theme;

const LONG_TOOLTIP: &str = "Long tooltips wrap at the configured maximum width. Near the right \
    or bottom edge of the window they flip to the other side and clamp to the viewport margin, \
    so the whole box stays visible.";

pub(crate) struct TooltipPage {
    scroll: ScrollState,
}

impl TooltipPage {
    pub(crate) fn new() -> Self {
        Self {
            scroll: ScrollState::new(),
        }
    }

    pub(crate) fn draw(&mut self, ui: &mut Ui, theme: Theme) {
        page(ui, &mut self.scroll, theme, |ui| {
            ui.label(
                "Hover a control to show a tooltip anchored at the mouse pointer. Fixed text \
                 tooltips measure their text before placement; auto-sized overlays reuse the \
                 previous frame's measured size.",
            );
            let measured = ui.measure_text(LONG_TOOLTIP, Some(220.0));
            ui.label(&format!(
                "Wrapped text size at 220 px: {:.1} x {:.1}",
                measured.x, measured.y
            ));

            let short = ui.button("Hover for a short tooltip");
            show_tooltip(
                ui,
                short,
                "A short tooltip that opens below and to the right.",
            );

            let long = ui.button("Hover for a wrapped tooltip");
            show_tooltip(ui, long, LONG_TOOLTIP);

            ui.label(
                "Auto-sized overlays below use the context's shared size cache: only the first \
                 hovered button queues an overlay per frame. The first frame uses the maximum \
                 size; later frames use the last measurement.",
            );
            ui.horizontal(|ui| {
                let small = ui.button("Small overlay");
                if small.hovered
                    && let Some(pointer) = ui.input().mouse_pos()
                {
                    ui.defer_measured_overlay(
                        pointer,
                        vec2(260.0, 160.0),
                        theme.panel_frame(),
                        |ui| {
                            ui.label("A short auto-sized overlay.");
                        },
                    );
                }

                let long = ui.button("Long text");
                if long.hovered
                    && let Some(pointer) = ui.input().mouse_pos()
                {
                    ui.defer_measured_overlay(
                        pointer,
                        vec2(260.0, 160.0),
                        theme.panel_frame(),
                        |ui| {
                            ui.label(LONG_TOOLTIP);
                        },
                    );
                }

                let swatches = ui.button("Shape panel");
                if swatches.hovered
                    && let Some(pointer) = ui.input().mouse_pos()
                {
                    ui.defer_measured_overlay(
                        pointer,
                        vec2(260.0, 160.0),
                        theme.panel_frame(),
                        |ui| {
                            ui.label("Content-sized overlay with shapes:");
                            ui.horizontal(|ui| {
                                for color in [
                                    Color32::from_rgb(232, 93, 93),
                                    Color32::from_rgb(96, 190, 120),
                                    Color32::from_rgb(92, 140, 230),
                                ] {
                                    let rect = ui.allocate_space(vec2(28.0, 28.0));
                                    ui.paint_shape(Shape::Rect(RectShape::new(rect, color)));
                                }
                            });
                            ui.label("The frame shrinks to fit this content.");
                        },
                    );
                }
            });

            let card = ui.button("Hover for a non-text overlay");
            if card.hovered
                && let Some(pointer) = ui.input().mouse_pos()
            {
                ui.defer_overlay(pointer, vec2(240.0, 140.0), move |ui| {
                    let rect = Rect::from_min_size(ui.origin(), ui.size());
                    let frame = theme.panel_frame();
                    ui.paint_frame(rect, frame);
                    let content = frame.content_rect(rect);
                    ui.text_in(
                        "Non-text overlay",
                        content,
                        Align2::LEFT_TOP,
                        theme.text_color(),
                    );

                    for (index, color) in [
                        Color32::from_rgb(232, 93, 93),
                        Color32::from_rgb(96, 190, 120),
                        Color32::from_rgb(92, 140, 230),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let swatch = Rect::from_min_size(
                            content.min + vec2(index as f32 * 36.0, 28.0),
                            vec2(28.0, 28.0),
                        );
                        ui.paint_shape(Shape::Rect(
                            RectShape::new(swatch, color).with_corner_radius(4),
                        ));
                    }

                    let center = content.min + vec2(content.width() - 32.0, 42.0);
                    ui.paint_shape(Shape::Circle(CircleShape::new(
                        center,
                        16.0,
                        Color32::from_rgb(245, 196, 84),
                    )));
                    ui.paint_shape(Shape::Circle(CircleShape::new(
                        center,
                        7.0,
                        Color32::from_rgb(38, 38, 44),
                    )));

                    let caption = Rect::from_min_size(
                        content.min + vec2(0.0, 68.0),
                        vec2(content.width(), (content.height() - 68.0).max(0.0)),
                    );
                    ui.text_in(
                        "Arbitrary Ui shapes and text inside a fixed 240 x 140 box.",
                        caption,
                        Align2::LEFT_TOP,
                        theme.text_color(),
                    );
                });
            }

            let panel = ui.frame(theme.panel_frame(), |ui| {
                ui.label("This framed panel is also a hover target.");
            });
            let hit = ui.interact(panel.1.rect);
            if hit.hovered {
                ui.set_cursor_icon(CursorIcon::Pointer);
            }
            show_tooltip(
                ui,
                hit,
                "Tooltips are deferred overlays: they paint above the page frame and scroll clip.",
            );

            ui.label("The next button sits at the right edge of the page content:");
            let width = ui.available_size().x;
            ui.sized_flow(
                vec2(width, 32.0),
                FlowConfig::horizontal().align(Align::End),
                |ui| {
                    let edge = ui.button("Hover near the right edge");
                    show_tooltip(
                        ui,
                        edge,
                        "This tooltip flips to the left of the pointer when the right side runs \
                         out of room.",
                    );
                },
            );

            let custom = ui.allocate_space(vec2(width, 72.0));
            ui.paint_frame(custom, theme.panel_frame());
            let hit = ui.interact(custom);
            if hit.hovered {
                ui.set_cursor_icon(CursorIcon::Pointer);
            }
            ui.text_in(
                "Custom painted hover area using measure_text() / text_in()",
                theme.panel_frame().content_rect(custom),
                Align2::CENTER,
                theme.text_color(),
            );
            show_tooltip(
                ui,
                hit,
                "The tooltip style comes from Style::tooltip and follows the active theme.",
            );
        });
    }
}

fn show_tooltip(ui: &mut Ui<'_>, response: Response, text: &str) {
    if response.hovered
        && let Some(pointer) = ui.input().mouse_pos()
    {
        ui.defer_tooltip(pointer, text);
    }
}
