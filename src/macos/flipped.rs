//! The container view behind the overlay, glass contents and glass groups:
//! transparent, flipped (top-left origin), and either click-through or
//! click-absorbing.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSResponder, NSView};
use objc2_foundation::{NSObject, NSPoint};

define_class!(
    // SAFETY: NSView has no subclassing requirements beyond main-thread use,
    // which `MainThreadOnly` enforces. The class name carries the crate's
    // major and minor version, read from Cargo.toml, so two semver-
    // incompatible copies of the crate in one binary don't collide when
    // registering it.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = concat!(
        "LiquidGlassRust_",
        env!("CARGO_PKG_VERSION_MAJOR"),
        "_",
        env!("CARGO_PKG_VERSION_MINOR"),
        "_FlippedView"
    )]
    /// The ivar is whether the view is click-through.
    #[ivars = bool]
    pub(crate) struct FlippedView;

    impl FlippedView {
        /// Top-left origin, like the Rust UI code that positions elements.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        /// A click-through view never returns itself, only a subview under the
        /// point, so the renderer underneath gets mouse events on empty areas.
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            let me: &NSView = self;
            let click_through = *self.ivars();
            hit.filter(|v| !(click_through && std::ptr::eq(&**v, me)))
        }

        // AppKit passes events a view doesn't handle (e.g. a click on a label
        // or on bare glass) up to its superview and eventually to the
        // renderer's view. A click-absorbing view stops them here, so clicking
        // a glass panel doesn't also click the game or canvas behind it. A
        // click-through view forwards them as usual.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &AnyObject) {
            if *self.ivars() {
                let _: () = unsafe { msg_send![super(self), mouseDown: event] };
            }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &AnyObject) {
            if *self.ivars() {
                let _: () = unsafe { msg_send![super(self), mouseUp: event] };
            }
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &AnyObject) {
            if *self.ivars() {
                let _: () = unsafe { msg_send![super(self), mouseDragged: event] };
            }
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &AnyObject) {
            if *self.ivars() {
                let _: () = unsafe { msg_send![super(self), rightMouseDown: event] };
            }
        }

        #[unsafe(method(rightMouseUp:))]
        fn right_mouse_up(&self, event: &AnyObject) {
            if *self.ivars() {
                let _: () = unsafe { msg_send![super(self), rightMouseUp: event] };
            }
        }

        #[unsafe(method(rightMouseDragged:))]
        fn right_mouse_dragged(&self, event: &AnyObject) {
            if *self.ivars() {
                let _: () = unsafe { msg_send![super(self), rightMouseDragged: event] };
            }
        }

        #[unsafe(method(otherMouseDown:))]
        fn other_mouse_down(&self, event: &AnyObject) {
            if *self.ivars() {
                let _: () = unsafe { msg_send![super(self), otherMouseDown: event] };
            }
        }

        #[unsafe(method(otherMouseUp:))]
        fn other_mouse_up(&self, event: &AnyObject) {
            if *self.ivars() {
                let _: () = unsafe { msg_send![super(self), otherMouseUp: event] };
            }
        }

        #[unsafe(method(otherMouseDragged:))]
        fn other_mouse_dragged(&self, event: &AnyObject) {
            if *self.ivars() {
                let _: () = unsafe { msg_send![super(self), otherMouseDragged: event] };
            }
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &AnyObject) {
            if *self.ivars() {
                let _: () = unsafe { msg_send![super(self), scrollWheel: event] };
            }
        }
    }
);

impl FlippedView {
    pub(crate) fn new(mtm: MainThreadMarker, click_through: bool) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(click_through);
        unsafe { msg_send![super(this), init] }
    }

    /// A view that fills `parent` and follows its size.
    pub(crate) fn filling(
        mtm: MainThreadMarker,
        parent: &NSView,
        click_through: bool,
    ) -> Retained<Self> {
        let view = Self::new(mtm, click_through);
        view.setFrame(parent.bounds());
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        view
    }
}
