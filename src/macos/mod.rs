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

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{define_class, msg_send, sel, MainThreadOnly, Message};
use objc2_app_kit::NSColor;
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize};

use crate::{Color, Rect};

/// Something that can go in an [`Overlay`], [`GlassContainer`] or
/// [`GlassView`].
///
/// Each element owns its native view: dropping the Rust value removes the view
/// from the window at once. Keep elements alive (e.g. in your app state) for
/// as long as they should be on screen.
///
/// The view's memory is freed the next time your event loop runs, once AppKit
/// is done with it (it may be mid-click). During a live window resize or a
/// modal panel, that's when the resize or panel ends.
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
    /// Views removed from the window and waiting to be released (see
    /// [`remove_view`]).
    static PENDING_RELEASE: RefCell<Vec<Retained<NSView>>> = const { RefCell::new(Vec::new()) };
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this is only
    // used on the main thread, which `MainThreadOnly` enforces.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = class_name!("DeferredRelease")]
    struct DeferredRelease;

    impl DeferredRelease {
        /// Releases every view waiting to be released.
        #[unsafe(method(releaseViews))]
        fn release_views(&self) {
            // Taken out before any is released, so a view's release can't
            // find the list borrowed; anything queued meanwhile is scheduled
            // afresh.
            let views = PENDING_RELEASE.with(|pending| std::mem::take(&mut *pending.borrow_mut()));
            drop(views);
        }
    }
);

/// Removes a dropped element's (or the overlay's) view from the window at
/// once, and releases the view itself on the main run loop's next pass in its
/// default mode.
///
/// The view may be one AppKit is still working on when it's dropped: a button
/// dropped in its own click, a label dropped by an app handler that AppKit
/// called while forwarding a click on it, or anything dropped by a timer while
/// the mouse is held down. AppKit's mouse and menu tracking loops run in other
/// run-loop modes, so a default-mode pass only comes once the current event,
/// and any tracking, is over. This doesn't depend on autorelease pools, so
/// nothing leaks when elements are dropped outside AppKit's event handling
/// either: they're released the next time the app's event loop runs (or at
/// exit, if it never does again).
///
/// Views dropped before that pass wait in one list, released by a single
/// scheduled call, so an app that rebuilds many elements per frame doesn't
/// pay for a timer per element.
pub(crate) fn remove_view(view: &NSView) {
    view.removeFromSuperview();
    let first = PENDING_RELEASE.with(|pending| {
        let mut pending = pending.borrow_mut();
        pending.push(view.retain());
        pending.len() == 1
    });
    if !first {
        return; // a release is scheduled already
    }
    let mtm = objc2::MainThreadMarker::from(view);
    let releaser = DeferredRelease::alloc(mtm).set_ivars(());
    // SAFETY: NSObject's init.
    let releaser: Retained<DeferredRelease> = unsafe { msg_send![super(releaser), init] };
    // SAFETY: releaseViews takes no argument. performSelector:withObject:
    // afterDelay: (default run-loop mode) retains the target until it has run.
    unsafe {
        let _: () = msg_send![
            &*releaser,
            performSelector: sel!(releaseViews),
            withObject: std::ptr::null::<AnyObject>(),
            afterDelay: 0.0f64
        ];
    }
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
