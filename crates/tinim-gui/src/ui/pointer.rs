//! Pointer capture for custom widgets.

use tinim_paint::{Pos2, Rect, Vec2};

use crate::input::{PointerId, PointerKind};

/// Caller-owned capture state for a widget that drags one pointer.
///
/// A widget passes its state to [`Ui::pointer_interact`](crate::Ui::pointer_interact). Once a
/// pointer presses inside the widget's rectangle it is captured until release, even if the
/// pointer leaves the rectangle or the current clip. Other widgets do not receive the captured
/// pointer in the same frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PointerState {
    pub(crate) active: Option<PointerId>,
}

impl PointerState {
    /// No pointer is captured.
    pub const fn new() -> Self {
        Self { active: None }
    }

    /// The captured pointer's id, if any.
    pub fn pointer(&self) -> Option<PointerId> {
        self.active
    }

    /// Whether a pointer is currently captured.
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// Releases the capture without waiting for the pointer to go up.
    pub fn cancel(&mut self) {
        self.active = None;
    }
}

/// What [`Ui::pointer_interact`](crate::Ui::pointer_interact) reports for this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerResponse {
    pub rect: Rect,
    pub hovered: bool,
    /// A pointer is captured and held down this frame.
    pub active: bool,
    /// A pointer was captured by pressing inside the rectangle this frame.
    pub pressed: bool,
    /// The captured pointer is down this frame.
    pub down: bool,
    /// The captured pointer was released (or disappeared) this frame.
    pub released: bool,
    /// The captured pointer's id, including on the release frame.
    pub pointer: Option<PointerId>,
    /// The captured pointer's position in logical points.
    pub pos: Option<Pos2>,
    /// The captured pointer's movement during this frame.
    pub delta: Vec2,
    pub kind: Option<PointerKind>,
}
