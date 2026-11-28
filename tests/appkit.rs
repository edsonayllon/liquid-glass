//! AppKit behaviour tests. AppKit views must be made on the main thread, which
//! libtest's worker threads aren't, so this file runs its own `main`
//! (`harness = false` in Cargo.toml).

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    let mtm = liquid_glass::MainThreadMarker::new().expect("tests run on the main thread");
    objc2_app_kit::NSApplication::sharedApplication(mtm);
    macos::title_after_symbol_shows_title(mtm);
    macos::title_without_symbol_leaves_image_position_alone(mtm);
    macos::callback_can_drop_its_own_button(mtm);
    macos::class_names_carry_the_crate_version(mtm);
    macos::overlay_draws_above_later_renderer_layers(mtm);
    println!("appkit tests passed");
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use std::ffi::CString;

    use liquid_glass::{Element, GlassButton, MainThreadMarker, Overlay};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::{msg_send, Message};
    use objc2_app_kit::{NSButton, NSCellImagePosition, NSView};

    fn ns_button(b: &GlassButton) -> &NSButton {
        // SAFETY: a GlassButton's view is an NSButton.
        unsafe { &*(b.ns_view() as *const _ as *const NSButton) }
    }

    pub fn title_after_symbol_shows_title(mtm: MainThreadMarker) {
        let b = GlassButton::new(mtm, "", || {});
        assert!(b.set_symbol("gearshape"));
        assert_eq!(
            ns_button(&b).imagePosition(),
            NSCellImagePosition::ImageOnly
        );
        b.set_title("Settings");
        assert_eq!(
            ns_button(&b).imagePosition(),
            NSCellImagePosition::ImageLeading
        );
        b.set_title("");
        assert_eq!(
            ns_button(&b).imagePosition(),
            NSCellImagePosition::ImageOnly
        );
    }

    pub fn title_without_symbol_leaves_image_position_alone(mtm: MainThreadMarker) {
        let b = GlassButton::new(mtm, "Play", || {});
        let before = ns_button(&b).imagePosition();
        b.set_title("Pause");
        assert_eq!(ns_button(&b).imagePosition(), before);
        assert_eq!(ns_button(&b).title().to_string(), "Pause");
    }

    pub fn class_names_carry_the_crate_version(mtm: MainThreadMarker) {
        // Make one of each so both classes are registered.
        let _b = GlassButton::new(mtm, "x", || {});
        let host = NSView::new(mtm);
        let _o = Overlay::attach_to_view(mtm, &host);
        for kind in ["FlippedView", "ActionTarget"] {
            let name = format!(
                "LiquidGlassRust_{}_{}_{kind}",
                env!("CARGO_PKG_VERSION_MAJOR"),
                env!("CARGO_PKG_VERSION_MINOR")
            );
            let c = CString::new(name.clone()).unwrap();
            assert!(AnyClass::get(&c).is_some(), "class {name} isn't registered");
        }
    }

    fn z_position(view: &NSView) -> f64 {
        // SAFETY: zPosition is a CGFloat property of CALayer.
        unsafe {
            let layer: Option<Retained<AnyObject>> = msg_send![view, layer];
            msg_send![&*layer.expect("view has a layer"), zPosition]
        }
    }

    pub fn overlay_draws_above_later_renderer_layers(mtm: MainThreadMarker) {
        let host = NSView::new(mtm);
        host.setWantsLayer(true);
        let overlay = Overlay::attach_to_view(mtm, &host);
        // A renderer adding its layer after the overlay, as a lazily created
        // or recreated wgpu/softbuffer surface does. Core Animation draws a
        // sibling with a higher zPosition in front, whatever the order.
        let renderer = NSView::new(mtm);
        renderer.setWantsLayer(true);
        host.addSubview(&renderer);
        assert!(z_position(overlay.ns_view()) > z_position(&renderer));
    }

    /// Sets the flag when the closure's captured state is freed.
    struct DropFlag(Rc<Cell<bool>>);
    impl Drop for DropFlag {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }

    pub fn callback_can_drop_its_own_button(mtm: MainThreadMarker) {
        let slot: Rc<RefCell<Option<GlassButton>>> = Rc::default();
        let freed = Rc::new(Cell::new(false));
        let freed_during_call = Rc::new(Cell::new(None));
        let (slot2, freed2, during2) = (
            Rc::clone(&slot),
            Rc::clone(&freed),
            Rc::clone(&freed_during_call),
        );
        let guard = DropFlag(Rc::clone(&freed));
        let button = GlassButton::new(mtm, "Close", move || {
            let _keep = &guard;
            // Drops the button (and its target) from inside its own callback.
            let taken = slot2.borrow_mut().take();
            drop(taken);
            during2.set(Some(freed2.get()));
        });
        let ns: objc2::rc::Retained<NSButton> = ns_button(&button).retain();
        *slot.borrow_mut() = Some(button);
        objc2::rc::autoreleasepool(|_| {
            // SAFETY: main thread; the sender may be nil.
            unsafe { ns.performClick(None) };
        });
        assert_eq!(
            freed_during_call.get(),
            Some(false),
            "the callback was freed while it was still running"
        );
        assert!(freed.get(), "the callback is freed once it returns");
    }
}
