//! The container view behind the overlay, glass contents and glass groups:
//! transparent, flipped (top-left origin), and either click-through or
//! click-absorbing.

use objc2::rc::Retained;
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSEvent, NSEventModifierFlags, NSResponder, NSView,
};
use objc2_foundation::{NSObject, NSPoint};

/// Which events may open the view's context menu (`menuForEvent:`, e.g. one
/// set with `setMenu`), as AppKit's own views do.
#[derive(Clone, Copy)]
enum MenuTrigger {
    Never,
    /// A right-click.
    Always,
    /// A left click with Control held.
    WithControl,
}

/// Declares `FlippedView` with one forwarding method per mouse event:
/// `selector => rust_name, menu trigger;`.
///
/// AppKit passes events a view doesn't handle (e.g. a click on a label or on
/// bare glass) up to its superview and eventually to the renderer's view. A
/// click-absorbing view stops them here, so clicking a glass panel doesn't
/// also click the game or canvas behind it, except for a click that opens the
/// view's own context menu, which AppKit handles. A click-through view
/// forwards everything as usual.
macro_rules! define_flipped_view {
    ($($selector:ident => $method:ident, $menu:ident;)*) => {
        define_class!(
            // SAFETY: NSView has no subclassing requirements beyond main-thread
            // use, which `MainThreadOnly` enforces. The class name carries the
            // crate's major and minor version, read from Cargo.toml, so two
            // semver-incompatible copies of the crate in one binary don't
            // collide when registering it.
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

                /// A click-through view never returns itself, only a subview
                /// under the point, so the renderer underneath gets mouse events
                /// on empty areas.
                #[unsafe(method_id(hitTest:))]
                fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
                    let hit: Option<Retained<NSView>> =
                        unsafe { msg_send![super(self), hitTest: point] };
                    let me: &NSView = self;
                    let click_through = *self.ivars();
                    hit.filter(|v| !(click_through && std::ptr::eq(&**v, me)))
                }

                $(
                    #[unsafe(method($selector:))]
                    fn $method(&self, event: &NSEvent) {
                        if self.passes_on(event, MenuTrigger::$menu) {
                            // SAFETY: NSView implements every one of these
                            // NSResponder methods, taking one NSEvent.
                            let _: () = unsafe { msg_send![super(self), $selector: event] };
                        }
                    }
                )*
            }
        );
    };
}

define_flipped_view! {
    mouseDown => mouse_down, WithControl;
    mouseUp => mouse_up, Never;
    mouseDragged => mouse_dragged, Never;
    rightMouseDown => right_mouse_down, Always;
    rightMouseUp => right_mouse_up, Never;
    rightMouseDragged => right_mouse_dragged, Never;
    otherMouseDown => other_mouse_down, Never;
    otherMouseUp => other_mouse_up, Never;
    otherMouseDragged => other_mouse_dragged, Never;
    scrollWheel => scroll_wheel, Never;
}

impl FlippedView {
    /// Whether to hand `event` to the superclass: always when click-through,
    /// otherwise only when it opens this view's context menu.
    fn passes_on(&self, event: &NSEvent, menu: MenuTrigger) -> bool {
        let opens_menu = match menu {
            MenuTrigger::Never => false,
            MenuTrigger::Always => true,
            MenuTrigger::WithControl => event
                .modifierFlags()
                .contains(NSEventModifierFlags::Control),
        };
        *self.ivars() || (opens_menu && self.menuForEvent(event).is_some())
    }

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
