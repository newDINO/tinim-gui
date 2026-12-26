//! A tiny immediate-mode GUI built on [`tinim_paint`], [`tinim_text`] and [`tinim_paint_text`].
//!
//! # Current design
//! There are no widget ids or built-in centralized widget state storage.
//!
//! 1. Widgets are made stateless when possible.
//!    A button only reports a press edge, click/press-release pairing is not implemented.
//!    A label can't be selected.
//!    Future versions may implement stateful version of these widgets to support these features.
//!
//! 2. When a widget truly needs state, it is provided by the user.
//!    For example, [`Ui::scrollable`] takes `&mut ScrollState` as an argument.
//!    [`ScrollState`] contains necessary states for the scrollable, e.g. scroll position.
//!    [`Ui::text_edit_singleline`] and [`Ui::text_edit_multiline`] take the edited
//!    `&mut String` plus a [`TextEditState`] for the caret, selection and scroll offset.
//!    [`Ui::drag_value`] takes a [`DragValueState`] for its drag and text-edit state.
//!
//! ## Hashing
//!
//! Internal caches use `rustc-hash` by default. Disable the default `rustc-hash` feature to use
//! the standard library's randomly seeded hasher instead.

mod context;
mod cursor;
mod hash;
mod input;
mod platform;
mod style;
mod text_cache;
mod texture;
mod ui;

pub use tinim_paint::{
    CircleShape, Color32, ImageShape, LineShape, PaintList, Pos2, Rect, RectShape, Shape, Stroke,
    TextureAddressMode, TextureDescriptor, TextureFilter, TextureId, TextureOptions, TexturesDelta,
    Vec2, pos2, vec2,
};
pub use tinim_paint_text;
pub use tinim_text;

pub use context::{Context, FullOutput};
pub use cursor::CursorIcon;
pub use input::{
    ImeInput, Key, KeyEvent, KeyState, Modifiers, PointerId, PointerSnapshot, PointerKind, RawInput,
};
pub use platform::{ImeOutput, PlatformOutput};
pub use style::{
    ButtonStyle, CheckboxStyle, DragValueStyle, Edges, FrameStyle, NumberInputStyle, RadioStyle,
    ScrollBarStyle, SeparatorStyle, SliderStyle, Style, TextEditStyle, TooltipStyle,
};
pub use texture::{ImageData, TextureHandle};
pub use ui::{
    Align, Align2, DragValueOptions, DragValueResponse, DragValueState, FlowConfig, FlowSize,
    FrameResponse, ImageFit, ImageOptions, NumberInputResponse, NumberInputState, OverlayOptions,
    PaneResponse, PointerResponse, PointerState, Response, ScrollBarAxis, ScrollBars, ScrollResponse,
    ScrollState, SliderState, TextEditResponse, TextEditState, Ui,
};
