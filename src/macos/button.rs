use std::panic::{catch_unwind, AssertUnwindSafe};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSBezelStyle, NSButton, NSCellImagePosition, NSControlBorderShape, NSImage, NSTintProminence,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString};

use super::{native_glass_available, ns_color, InCallback};
use crate::{Color, Prominence, Shape};

type Callback = Box<dyn Fn()>;

define_class!(
    // SAFETY: NSObject has no subclassing requirements. The ivar is only read
    // on the main thread, which `MainThreadOnly` enforces.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = class_name!("ActionTarget")]
    #[ivars = Callback]
    struct ActionTarget;

    impl ActionTarget {
        #[unsafe(method(fire:))]
        fn fire(&self, _sender: Option<&AnyObject>) {
            // The callback may drop its own GlassButton, which releases this
            // target. Holding it for the call keeps the closure alive until it
            // returns, without relying on AppKit to retain it. Marking the
            // callback lets an element dropped in it, the button included,
            // outlive AppKit's handling of this click (see `remove_view`).
            let this = self.retain();
            let _in_callback = InCallback::enter();
            // Unwinding into Objective-C is undefined behavior, so a panicking
            // callback aborts instead.
            if catch_unwind(AssertUnwindSafe(|| (this.ivars())())).is_err() {
                eprintln!("liquid-glass: a button callback panicked; aborting");
                std::process::abort();
            }
        }
    }
);

impl ActionTarget {
    fn new(mtm: MainThreadMarker, callback: Callback) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(callback);
        unsafe { msg_send![super(this), init] }
    }
}

/// A native push button with the Liquid Glass bezel. On macOS before 26 it
/// uses the standard push button bezel.
pub struct GlassButton {
    button: Retained<NSButton>,
    // NSButton holds its target weakly, so the button keeps the callback alive.
    _target: Retained<ActionTarget>,
}

impl GlassButton {
    /// A button titled `title` that calls `on_click` on the main thread when
    /// pressed.
    pub fn new(mtm: MainThreadMarker, title: &str, on_click: impl Fn() + 'static) -> Self {
        let target = ActionTarget::new(mtm, Box::new(on_click));
        // SAFETY: `fire:` takes one object argument, as an action must, and
        // `target` lives as long as the button through `_target`.
        let button = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(title),
                Some(&target),
                Some(sel!(fire:)),
                mtm,
            )
        };
        if native_glass_available() {
            button.setBezelStyle(NSBezelStyle::Glass);
        }
        Self {
            button,
            _target: target,
        }
    }

    pub fn set_title(&self, title: &str) {
        self.button.setTitle(&NSString::from_str(title));
        self.update_image_position();
    }

    /// Shows an SF Symbol (e.g. `"play.fill"`, `"gearshape"`) beside the
    /// title, or alone if the title is empty. Returns `false` if the symbol
    /// doesn't exist on this system.
    pub fn set_symbol(&self, name: &str) -> bool {
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(name),
            None,
        );
        self.button.setImage(image.as_deref());
        self.update_image_position();
        image.is_some()
    }

    /// A symbol sits alone when there's no title and beside it otherwise.
    /// Called whenever the title or the symbol changes, so the two never get
    /// out of step.
    fn update_image_position(&self) {
        self.button
            .setImagePosition(if self.button.image().is_none() {
                NSCellImagePosition::NoImage
            } else if self.button.title().length() == 0 {
                NSCellImagePosition::ImageOnly
            } else {
                NSCellImagePosition::ImageLeading
            });
    }

    /// How strongly the button shows its tint: [`Prominence::Primary`] for
    /// the main action.
    pub fn set_prominence(&self, prominence: Prominence) {
        if self.button.respondsToSelector(sel!(setTintProminence:)) {
            self.button.setTintProminence(match prominence {
                Prominence::Automatic => NSTintProminence::Automatic,
                Prominence::None => NSTintProminence::None,
                Prominence::Primary => NSTintProminence::Primary,
                Prominence::Secondary => NSTintProminence::Secondary,
            });
        }
    }

    pub fn set_shape(&self, shape: Shape) {
        if self.button.respondsToSelector(sel!(setBorderShape:)) {
            self.button.setBorderShape(match shape {
                Shape::Automatic => NSControlBorderShape::Automatic,
                Shape::Capsule => NSControlBorderShape::Capsule,
                Shape::RoundedRectangle => NSControlBorderShape::RoundedRectangle,
            });
        }
    }

    /// The color used to tint the button. `None` uses the accent color.
    pub fn set_tint(&self, color: Option<Color>) {
        self.button.setBezelColor(color.map(ns_color).as_deref());
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.button.setEnabled(enabled);
    }
}

element!(GlassButton, |this| &this.button, on_drop: |this| {
    // The target is freed with this struct, while the NSButton may live on
    // until AppKit finishes the current event. Disarm it, so a click that
    // completes meanwhile does nothing instead of sending `fire:` up the
    // responder chain.
    // SAFETY: a nil target and action are allowed.
    unsafe {
        this.button.setTarget(None);
        this.button.setAction(None);
    }
});
