//! Native macOS **Liquid Glass** UI elements for Rust apps.
//!
//! Swift and SwiftUI apps get Apple's Liquid Glass look for free. This crate
//! gives the same native AppKit elements to Rust apps, whatever they draw with,
//! through [`raw-window-handle`](raw_window_handle). It's tested with winit +
//! softbuffer and with eframe/egui on its wgpu and OpenGL renderers.
//!
//! These are the real system views (`NSGlassEffectView`,
//! `NSGlassEffectContainerView`, `NSButton` with the glass bezel), not a shader
//! imitation, so they refract, adapt to light and dark content, and follow
//! system accessibility settings (Reduce Transparency, Increase Contrast) the
//! same way they do in Swift apps.
//!
//! # Platforms
//!
//! The UI types exist only on macOS. On every other target the crate still
//! builds, so a cross-platform app can depend on it unconditionally and gate
//! its calls with `#[cfg(target_os = "macos")]`. [`is_native_glass_available`]
//! is available everywhere.
//!
//! Liquid Glass needs macOS 26 or later. On older macOS the elements fall back
//! to `NSVisualEffectView` blur, and buttons to the standard bezel, instead of
//! crashing.
//!
//! # Example
//!
//! ```no_run
//! # #[cfg(target_os = "macos")]
//! # fn demo(window: &impl raw_window_handle::HasWindowHandle) -> Result<(), liquid_glass::Error> {
//! use liquid_glass::{GlassButton, GlassView, MainThreadMarker, Overlay, Rect};
//!
//! let mtm = MainThreadMarker::new().expect("AppKit UI must be built on the main thread");
//! // A click-through layer above your renderer, with a top-left origin.
//! let overlay = Overlay::attach(mtm, window)?;
//!
//! let panel = GlassView::new(mtm);
//! panel.set_corner_radius(20.0);
//! overlay.add(&panel, Rect::new(16.0, 16.0, 280.0, 120.0));
//!
//! let button = GlassButton::new(mtm, "Play", || println!("clicked"));
//! overlay.add(&button, Rect::new(16.0, 152.0, 120.0, 32.0));
//! # Ok(()) }
//! ```

#![cfg_attr(docsrs, feature(doc_cfg))]

mod types;
pub use types::{Color, GlassStyle, Prominence, Rect, Shape};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

/// Whether this system has Apple's native Liquid Glass views (macOS 26+).
///
/// Always `false` off macOS. When this is `false` on macOS, the elements still
/// work but render with the older `NSVisualEffectView` blur.
pub fn is_native_glass_available() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::native_glass_available()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}
