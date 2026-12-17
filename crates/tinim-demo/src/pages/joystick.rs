//! Screen-space virtual joysticks built from public `tinim-gui` APIs.

use tinim_gui::{
    Align2, CircleShape, Color32, CursorIcon, PointerId, PointerKind, PointerState, Rect, Shape,
    Stroke, Ui, Vec2, pos2,
};

use crate::Theme;

pub(crate) struct JoystickPage {
    left: Joystick,
    right: Joystick,
    fire_count: u32,
}

struct Joystick {
    capture: PointerState,
    value: Vec2,
    pointer: Option<PointerId>,
    kind: Option<PointerKind>,
}

impl JoystickPage {
    pub(crate) fn new() -> Self {
        Self {
            left: Joystick::new(),
            right: Joystick::new(),
            fire_count: 0,
        }
    }

    pub(crate) fn draw(&mut self, ui: &mut Ui<'_>, theme: Theme) {
        // Screen-space HUD: absolute rectangles at the bottom corners, built before the
        // interactive page controls so each stick claims its own pointer first.
        let viewport = ui.size();
        let radius = (viewport.x.min(viewport.y) * 0.16).clamp(44.0, 82.0);
        let margin = 20.0_f32.min(viewport.x * 0.04);
        let left_center = pos2(margin + radius, viewport.y - margin - radius);
        let right_center = pos2(viewport.x - margin - radius, viewport.y - margin - radius);
        let diameter = radius * 2.0;

        let left_rect = Rect::from_center_size(left_center, Vec2::splat(diameter));
        let right_rect = Rect::from_center_size(right_center, Vec2::splat(diameter));

        draw_joystick(ui, left_rect, &mut self.left, theme);
        draw_joystick(ui, right_rect, &mut self.right, theme);

        ui.label(
            "Virtual joysticks: a custom widget built with pointer_interact(), Shape::Circle and paint_shape().",
        );
        ui.label(
            "Drag a stick with the mouse, or hold both sticks with two touch fingers while pressing Fire with a third.",
        );

        if ui.button("Fire").pressed {
            self.fire_count = self.fire_count.saturating_add(1);
        }
        ui.label(&format!("Fire presses: {}", self.fire_count));
        ui.label(&format!(
            "left: ({:+.2}, {:+.2}) {} | right: ({:+.2}, {:+.2}) {}",
            self.left.value.x,
            self.left.value.y,
            pointer_label(&self.left),
            self.right.value.x,
            self.right.value.y,
            pointer_label(&self.right),
        ));
        ui.label("The sticks use absolute screen coordinates and ignore the layout flow.");
    }
}

impl Joystick {
    fn new() -> Self {
        Self {
            capture: PointerState::new(),
            value: Vec2::ZERO,
            pointer: None,
            kind: None,
        }
    }
}

fn pointer_label(joystick: &Joystick) -> String {
    match (joystick.pointer, joystick.kind) {
        (Some(id), Some(kind)) => format!("{kind:?}#{}", id.0),
        _ => "-".to_owned(),
    }
}

fn draw_joystick(ui: &mut Ui<'_>, base: Rect, state: &mut Joystick, theme: Theme) -> Vec2 {
    let response = ui.pointer_interact(base, &mut state.capture);
    let radius = base.width().min(base.height()) * 0.5;
    let knob_radius = radius * 0.36;
    let travel = (radius - knob_radius - 2.0).max(0.0);

    if response.hovered {
        ui.set_cursor_icon(CursorIcon::Pointer);
    }

    if response.active {
        state.pointer = response.pointer;
        state.kind = response.kind;
        if let Some(pos) = response.pos {
            let offset = (pos - base.center()).clamp_length_max(travel);
            state.value = if travel > 0.0 {
                offset / travel
            } else {
                Vec2::ZERO
            };
        }
    } else {
        state.value = Vec2::ZERO;
        state.pointer = None;
        state.kind = None;
    }

    let (base_fill, base_stroke, knob_fill, knob_stroke, knob_active, label) = match theme {
        Theme::Default => (
            Color32::from_rgb(34, 34, 42),
            Color32::from_rgb(92, 92, 108),
            Color32::from_rgb(124, 196, 255),
            Color32::from_rgb(200, 224, 255),
            Color32::from_rgb(255, 214, 120),
            Color32::from_rgb(150, 150, 164),
        ),
        Theme::Plain => (
            Color32::from_rgb(246, 246, 250),
            Color32::from_rgb(170, 170, 180),
            Color32::from_rgb(40, 110, 220),
            Color32::from_rgb(20, 70, 160),
            Color32::from_rgb(230, 140, 20),
            Color32::from_rgb(90, 90, 100),
        ),
    };

    ui.paint_shape(Shape::Circle(
        CircleShape::new(base.center(), radius, base_fill)
            .with_stroke(Stroke::new(2.0, base_stroke)),
    ));
    // A smaller guide ring makes the travel range visible.
    if travel > 0.0 {
        ui.paint_shape(Shape::Circle(
            CircleShape::new(base.center(), travel, Color32::TRANSPARENT)
                .with_stroke(Stroke::new(1.0, base_stroke)),
        ));
    }

    let knob_center = base.center() + state.value * travel;
    let knob_color = if response.active {
        knob_active
    } else {
        knob_fill
    };
    ui.paint_shape(Shape::Circle(
        CircleShape::new(knob_center, knob_radius, knob_color)
            .with_stroke(Stroke::new(2.0, knob_stroke)),
    ));

    ui.text_in(
        if state.capture.pointer().is_some() {
            "HELD"
        } else {
            "DRAG"
        },
        Rect::from_center_size(
            pos2(base.center().x, base.max.y + 10.0),
            Vec2::new(radius * 2.0, 14.0),
        ),
        Align2::CENTER,
        label,
    );

    state.value
}
