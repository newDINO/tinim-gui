//! Opening a subpage and returning to the previous page.

use tinim_gui::{Key, ScrollState, Ui};

use super::page;
use crate::Theme;

pub(crate) struct NavigationPage {
    scroll: ScrollState,
    subpage_scroll: ScrollState,
    subpage_open: bool,
    inner_count: u32,
    outer_count: u32,
}

impl NavigationPage {
    pub(crate) fn new() -> Self {
        Self {
            scroll: ScrollState::new(),
            subpage_scroll: ScrollState::new(),
            subpage_open: false,
            inner_count: 0,
            outer_count: 0,
        }
    }

    pub(crate) fn draw(&mut self, ui: &mut Ui, theme: Theme) {
        if self.subpage_open {
            let mut go_back = false;

            page(ui, &mut self.subpage_scroll, theme, |ui| {
                ui.label("New page");
                ui.label(
                    "This page was opened by the button on the previous page. \
                     Press Esc or click Back to return.",
                );

                ui.frame(theme.panel_frame(), |ui| {
                    ui.label(
                        "Nested keyboard consumption: press X. The inner panel consumes X first; \
                         the outer page also listens for X but only sees events left over.",
                    );
                    let mut consumed = 0u32;
                    ui.consume_key_events(|event| {
                        let matches = event.is_pressed() && event.key == Key::Character('x');
                        if matches {
                            consumed += 1;
                        }
                        matches
                    });
                    self.inner_count = self.inner_count.saturating_add(consumed);
                    ui.label(&format!("Inner panel handled X: {}", self.inner_count));
                });

                // The outer page handles its keys after building the inner panel, so it only
                // sees events the inner panel did not consume.
                let mut leftover = 0u32;
                ui.consume_key_events(|event| {
                    let matches = event.is_pressed() && event.key == Key::Character('x');
                    if matches {
                        leftover += 1;
                    }
                    matches
                });
                self.outer_count = self.outer_count.saturating_add(leftover);
                ui.label(&format!(
                    "Outer page handled X from leftovers: {}",
                    self.outer_count
                ));

                let mut escape_pressed = false;
                ui.consume_key_events(|event| {
                    let matches = event.is_pressed() && event.key == Key::Escape;
                    if matches {
                        escape_pressed = true;
                    }
                    matches
                });
                if escape_pressed || ui.button("Back (Esc)").pressed {
                    go_back = true;
                }
            });

            if go_back {
                self.subpage_open = false;
            }
        } else {
            let mut open = false;
            page(ui, &mut self.scroll, theme, |ui| {
                ui.label("Page navigation demo");
                ui.label(
                    "Press the button below to replace this page with a new page. \
                     Press Esc or the Back button there to return.",
                );
                if ui.button("Open new page").pressed {
                    open = true;
                }
            });

            if open {
                self.subpage_open = true;
                self.inner_count = 0;
                self.outer_count = 0;
            }
        }
    }
}
