//! Plain value types shared by every platform.

/// A rectangle in points (not pixels), with a **top-left** origin relative to
/// the element's parent, the same convention winit, egui and most Rust UI
/// code use.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// An sRGB color with components from `0.0` to `1.0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Color {
    pub const fn rgba(r: f64, g: f64, b: f64, a: f64) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: f64, g: f64, b: f64) -> Self {
        Self::rgba(r, g, b, 1.0)
    }
}

/// The look of a glass surface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GlassStyle {
    /// The standard glass, readable over any content.
    #[default]
    Regular,
    /// More transparent glass, for surfaces over rich media where you control
    /// legibility yourself.
    Clear,
}

/// How strongly a control shows the accent tint (`NSTintProminence`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Prominence {
    /// The system decides.
    #[default]
    Automatic,
    /// No tint.
    None,
    /// Filled with the tint: use for the main action.
    Primary,
    /// A subtler tint.
    Secondary,
}

/// The outline of a control's border (`NSControlBorderShape`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shape {
    /// The system decides from the control's size.
    #[default]
    Automatic,
    /// Fully rounded ends.
    Capsule,
    /// A rounded rectangle.
    RoundedRectangle,
}
