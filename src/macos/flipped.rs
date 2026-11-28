//! The container view behind the overlay, glass contents and glass groups:
//! transparent, flipped (top-left origin), and either click-through or
//! click-absorbing.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSEvent, NSEventModifierFlags, NSMenu, NSResponder, NSView,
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

pub(crate) struct Ivars {
    /// Clicks on the view itself (not on a subview) go to whatever is behind.
    click_through: bool,
    /// Draws in front of sibling layers added later (the overlay).
    on_top: bool,
}

/// Far above anything a renderer sets (they leave it at 0), and small enough
/// that it doesn't disturb any perspective transform the host may use.
const ON_TOP_Z_POSITION: f64 = 1000.0;

/// What a view's `hitTest:` should return when it mustn't catch clicks itself:
/// `hit` (from the superclass), unless that's `view`, so clicks on empty areas
/// go to whatever is behind.
pub(crate) fn hit_excluding_self(
    view: &NSView,
    hit: Option<Retained<NSView>>,
) -> Option<Retained<NSView>> {
    hit.filter(|v| !std::ptr::eq(&**v, view))
}

/// Declares `FlippedView` with one handler per mouse event:
/// `selector => rust_name, menu trigger;`.
///
/// AppKit passes events a view doesn't handle (e.g. a click on a label or on
/// bare glass) up to its superview and eventually to the renderer's view. A
/// click-absorbing view stops them here, so clicking a glass panel doesn't
/// also click the game or canvas behind it. A click that opens the view's
/// own context menu opens it here, and goes no further either. A
/// click-through view forwards everything as usual.
macro_rules! define_flipped_view {
    ($($selector:ident => $method:ident, $menu:ident;)*) => {
        define_class!(
            // SAFETY: NSView has no subclassing requirements beyond main-thread
            // use, which `MainThreadOnly` enforces.
            #[unsafe(super(NSView, NSResponder, NSObject))]
            #[thread_kind = MainThreadOnly]
            #[name = class_name!("FlippedView")]
            #[ivars = Ivars]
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
                    // SAFETY: NSView's hitTest: takes a point and returns a view.
                    let hit: Option<Retained<NSView>> =
                        unsafe { msg_send![super(self), hitTest: point] };
                    if self.ivars().click_through {
                        hit_excluding_self(self, hit)
                    } else {
                        hit
                    }
                }

                /// AppKit calls this whenever it (re)creates the view's layer,
                /// so the overlay stays in front even if the layer is replaced.
                #[unsafe(method_id(makeBackingLayer))]
                fn make_backing_layer(&self) -> Retained<AnyObject> {
                    // SAFETY: NSView's makeBackingLayer returns a CALayer, and
                    // zPosition is a CGFloat property of CALayer.
                    unsafe {
                        let layer: Retained<AnyObject> = msg_send![super(self), makeBackingLayer];
                        if self.ivars().on_top {
                            let _: () = msg_send![&*layer, setZPosition: ON_TOP_Z_POSITION];
                        }
                        layer
                    }
                }

                $(
                    #[unsafe(method($selector:))]
                    fn $method(&self, event: &NSEvent) {
                        if self.ivars().click_through {
                            // SAFETY: NSView implements every one of these
                            // NSResponder methods, taking one NSEvent.
                            let _: () = unsafe { msg_send![super(self), $selector: event] };
                        } else if let Some((menu, owner)) =
                            self.context_menu(event, MenuTrigger::$menu)
                        {
                            NSMenu::popUpContextMenu_withEvent_forView(&menu, event, &owner);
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
    /// The menu `event` should open, and the view it belongs to: this view's
    /// own, or else the nearest one set on a view it sits in, e.g. on the
    /// glass view (`Element::ns_view`) this is the content of. AppKit's own
    /// views find it the same way, by passing an unhandled right-click to
    /// their superview. The search stops at the overlay: the app's views
    /// behind it don't get clicks that land on glass, so their menus don't
    /// open either.
    fn context_menu(
        &self,
        event: &NSEvent,
        trigger: MenuTrigger,
    ) -> Option<(Retained<NSMenu>, Retained<NSView>)> {
        let opens_menu = match trigger {
            MenuTrigger::Never => false,
            MenuTrigger::Always => true,
            MenuTrigger::WithControl => event
                .modifierFlags()
                .contains(NSEventModifierFlags::Control),
        };
        if !opens_menu {
            return None;
        }
        let mut view: Retained<NSView> = Retained::into_super(self.retain());
        loop {
            if view
                .downcast_ref::<FlippedView>()
                .is_some_and(|v| v.ivars().on_top)
            {
                return None; // the overlay
            }
            // The window's frame view, the one view with no superview, isn't
            // asked either: its menus belong to the title bar.
            // SAFETY: main thread (these are all views in this view's window).
            let parent = unsafe { view.superview() }?;
            if let Some(menu) = view.menuForEvent(event) {
                return Some((menu, view));
            }
            view = parent;
        }
    }

    fn with(mtm: MainThreadMarker, click_through: bool, on_top: bool) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            click_through,
            on_top,
        });
        // SAFETY: NSView's initializer chain starts at init.
        unsafe { msg_send![super(this), init] }
    }

    pub(crate) fn new(mtm: MainThreadMarker, click_through: bool) -> Retained<Self> {
        Self::with(mtm, click_through, false)
    }

    /// A view that fills `parent` and follows its size.
    pub(crate) fn filling(
        mtm: MainThreadMarker,
        parent: &NSView,
        click_through: bool,
    ) -> Retained<Self> {
        Self::fill(Self::new(mtm, click_through), parent)
    }

    /// The overlay: click-through, fills `parent`, and layer-backed with its
    /// layer in front of any the renderer adds to `parent` later.
    ///
    /// Renderers draw into a layer they add to the host view's layer
    /// (softbuffer, wgpu and raw-window-metal all do). One created or
    /// recreated after the overlay, e.g. lazily on the first frame or after a
    /// lost GPU device, would otherwise sit in front of the overlay and hide
    /// every element. A sibling layer with a higher `zPosition` always draws
    /// in front, whatever order the layers were added in. Hit testing follows
    /// the view tree and is unaffected.
    pub(crate) fn overlay(mtm: MainThreadMarker, parent: &NSView) -> Retained<Self> {
        let view = Self::fill(Self::with(mtm, true, true), parent);
        view.setWantsLayer(true);
        view
    }

    fn fill(view: Retained<Self>, parent: &NSView) -> Retained<Self> {
        view.setFrame(parent.bounds());
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        view
    }
}
