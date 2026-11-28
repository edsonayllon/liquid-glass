//! The AppKit implementation. Everything here is main-thread only, which the
//! [`MainThreadMarker`] argument on every constructor enforces.

/// The Objective-C name for one of this crate's classes. It carries the
/// crate's major and minor version, read from Cargo.toml, so two
/// semver-incompatible copies of the crate in one binary don't collide when
/// registering their classes.
macro_rules! class_name {
    ($name:literal) => {
        concat!(
            "LiquidGlassRust_",
            env!("CARGO_PKG_VERSION_MAJOR"),
            "_",
            env!("CARGO_PKG_VERSION_MINOR"),
            "_",
            $name
        )
    };
}

/// Implements [`Element`] for a type whose native view is `$view` (an
/// expression over `$this`), plus the `Drop` that removes that view from the
/// window (see [`remove_view`]). Every element type goes through this, so
/// none can forget either. `on_drop` runs first, for anything else a type
/// must undo.
macro_rules! element {
    ($ty:ty, |$this:ident| $view:expr) => {
        element!($ty, |$this| $view, on_drop: |_this| {});
    };
    ($ty:ty, |$this:ident| $view:expr, on_drop: |$dropped:ident| $on_drop:block) => {
        impl $crate::macos::Element for $ty {
            fn ns_view(&self) -> &objc2_app_kit::NSView {
                let $this = self;
                $view
            }
        }

        impl Drop for $ty {
            fn drop(&mut self) {
                {
                    let $dropped = &*self;
                    $on_drop
                }
                $crate::macos::remove_view($crate::macos::Element::ns_view(self));
            }
        }
    };
}

mod button;
mod flipped;
mod glass;
mod label;
mod overlay;

pub use button::GlassButton;
pub use glass::{GlassContainer, GlassView};
pub use label::{Label, Weight};
pub use overlay::Overlay;

/// Proof that the caller is on the main thread, which AppKit requires. Get one
/// with `MainThreadMarker::new()` (returns `None` off the main thread).
pub use objc2::MainThreadMarker;
/// The raw AppKit types, for anything this crate doesn't wrap yet.
pub use objc2_app_kit::NSView;

use objc2::runtime::AnyClass;
use objc2_app_kit::NSColor;
use objc2_foundation::{NSPoint, NSRect, NSSize};

use crate::{Color, Rect};

/// Something that can go in an [`Overlay`], [`GlassContainer`] or
/// [`GlassView`].
///
/// Each element owns its native view: dropping the Rust value removes the view
/// from the window. Keep elements alive (e.g. in your app state) for as long
/// as they should be on screen.
pub trait Element {
    /// The underlying AppKit view, for customizing beyond this crate's API.
    fn ns_view(&self) -> &NSView;

    /// Moves and resizes the element within its parent, in points with a
    /// top-left origin.
    fn set_frame(&self, frame: Rect) {
        self.ns_view().setFrame(ns_rect(frame));
    }

    /// Shows or hides the element.
    fn set_hidden(&self, hidden: bool) {
        self.ns_view().setHidden(hidden);
    }
}

/// An error attaching to a window.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The window couldn't give out its handle (e.g. it isn't created yet).
    WindowHandle(raw_window_handle::HandleError),
    /// The handle isn't an AppKit window handle.
    NotAppKit,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::WindowHandle(e) => write!(f, "couldn't get the window handle: {e}"),
            Error::NotAppKit => f.write_str("the window handle isn't an AppKit handle"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::WindowHandle(e) => Some(e),
            Error::NotAppKit => None,
        }
    }
}

impl From<raw_window_handle::HandleError> for Error {
    fn from(e: raw_window_handle::HandleError) -> Self {
        Error::WindowHandle(e)
    }
}

thread_local! {
    /// How many of this crate's callbacks (e.g. a button's click) are
    /// running on this thread.
    static CALLBACK_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Marks a callback as running until the guard is dropped (see
/// [`remove_view`]).
pub(crate) struct InCallback;

impl InCallback {
    pub(crate) fn enter() -> Self {
        CALLBACK_DEPTH.with(|d| d.set(d.get() + 1));
        InCallback
    }
}

impl Drop for InCallback {
    fn drop(&mut self) {
        CALLBACK_DEPTH.with(|d| d.set(d.get() - 1));
    }
}

/// Removes a dropped element's (or the overlay's) view from the window and
/// lets it go.
///
/// The view may be one AppKit is still working on when it's dropped:
/// - from inside one of this crate's callbacks, e.g. a button dropped in its
///   own click;
/// - from other code while AppKit tracks the mouse or a context menu (its
///   loop runs in the event-tracking mode), e.g. a timer that fires while the
///   mouse is held on a button.
///
/// In those cases it's autoreleased, so AppKit frees it when it's done.
/// Anywhere else it's released on the spot, so an app that builds and drops
/// elements outside AppKit's event handling (e.g. pumping its own loop with
/// no autorelease pool) doesn't leak them.
pub(crate) fn remove_view(view: &NSView) {
    view.removeFromSuperview();
    if CALLBACK_DEPTH.with(|d| d.get()) > 0 || in_event_tracking() {
        let _ = objc2::rc::Retained::autorelease_ptr(objc2::Message::retain(view));
    }
}

/// Whether the main run loop is running AppKit's mouse or menu tracking.
fn in_event_tracking() -> bool {
    let mode = objc2_foundation::NSRunLoop::currentRunLoop().currentMode();
    // SAFETY: NSEventTrackingRunLoopMode is an immutable AppKit constant.
    let tracking = unsafe { objc2_app_kit::NSEventTrackingRunLoopMode };
    mode.is_some_and(|m| m.isEqualToString(tracking))
}

pub(crate) fn native_glass_available() -> bool {
    AnyClass::get(c"NSGlassEffectView").is_some()
}

pub(crate) fn ns_rect(r: Rect) -> NSRect {
    NSRect::new(NSPoint::new(r.x, r.y), NSSize::new(r.width, r.height))
}

pub(crate) fn ns_color(c: Color) -> objc2::rc::Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(c.r, c.g, c.b, c.a)
}

/// Adds `child` to `parent` at `frame`. `parent` must be flipped (all of this
/// crate's container views are) so the frame's top-left origin is right.
pub(crate) fn add_child(parent: &NSView, child: &impl Element, frame: Rect) {
    let view = child.ns_view();
    view.setFrame(ns_rect(frame));
    parent.addSubview(view);
}
