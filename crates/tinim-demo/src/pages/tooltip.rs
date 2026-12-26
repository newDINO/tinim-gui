//! Text tooltip showcase.

use tinim_gui::{Align, Align2, CursorIcon, FlowConfig, Response, ScrollState, Ui, vec2};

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
                "Hover a control to show a deferred text tooltip anchored at the mouse pointer. \
                 Tooltip size is measured with measure_text() before placement.",
            );
            let measured = ui.measure_text(LONG_TOOLTIP, Some(220.0));
            ui.label(&format!(
                "measure_text(LONG_TOOLTIP, Some(220.0)): {:.1} x {:.1}",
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
