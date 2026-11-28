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
    macos::glass_opens_its_menu_and_absorbs_other_clicks(mtm);
    println!("appkit tests passed");
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use std::ffi::CString;

    use liquid_glass::{
        Element, GlassButton, GlassContainer, GlassView, MainThreadMarker, Overlay, Rect,
    };
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, ProtocolObject};
    use objc2::{define_class, msg_send, DefinedClass, MainThreadOnly, Message};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSButton,
        NSCellImagePosition, NSEvent, NSEventModifierFlags, NSEventType, NSMenu, NSMenuDelegate,
        NSResponder, NSView, NSWindow, NSWindowStyleMask,
    };
    use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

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

    // A window's content view that counts the clicks reaching it, standing in
    // for the app's renderer.
    define_class!(
        #[unsafe(super(NSView, NSResponder, NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = Cell<(u32, u32)>]
        struct Renderer;

        impl Renderer {
            // Like winit's view: the click that activates the window counts.
            #[unsafe(method(acceptsFirstMouse:))]
            fn accepts_first_mouse(&self, _e: Option<&AnyObject>) -> bool {
                true
            }

            #[unsafe(method(mouseDown:))]
            fn mouse_down(&self, _e: &AnyObject) {
                let (l, r) = self.ivars().get();
                self.ivars().set((l + 1, r));
            }

            #[unsafe(method(rightMouseDown:))]
            fn right_mouse_down(&self, _e: &AnyObject) {
                let (l, r) = self.ivars().get();
                self.ivars().set((l, r + 1));
            }
        }
    );

    // Counts menus opening, and closes each one straight away so the test
    // doesn't wait for a click.
    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = Cell<u32>]
        struct MenuSpy;

        unsafe impl NSObjectProtocol for MenuSpy {}

        unsafe impl NSMenuDelegate for MenuSpy {
            #[unsafe(method(menuWillOpen:))]
            fn menu_will_open(&self, menu: &NSMenu) {
                let n = self.ivars();
                n.set(n.get() + 1);
                menu.cancelTrackingWithoutAnimation();
            }
        }
    );

    /// Sends synthesized clicks through a real window (it shows briefly).
    pub fn glass_opens_its_menu_and_absorbs_other_clicks(mtm: MainThreadMarker) {
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        let frame = NSRect::new(NSPoint::new(200.0, 200.0), NSSize::new(400.0, 300.0));
        // SAFETY: a plain titled window, released by Rust, not on close.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: Rust owns the window, so AppKit mustn't release it on close.
        unsafe { window.setReleasedWhenClosed(false) };
        let renderer: Retained<Renderer> = {
            let this = Renderer::alloc(mtm).set_ivars(Cell::new((0, 0)));
            // SAFETY: NSView's designated initializer chain starts at init.
            unsafe { msg_send![super(this), init] }
        };
        window.setContentView(Some(&renderer));
        window.makeKeyAndOrderFront(None);

        let overlay = Overlay::attach_to_view(mtm, &renderer);
        let glass = GlassView::new(mtm);
        // Top 200 points of the 300-point-tall content area.
        overlay.add(&glass, Rect::new(0.0, 0.0, 400.0, 200.0));
        // An empty glass group in the bottom-left corner: its gaps are
        // click-through, so clicks there are forwarded up to the renderer.
        let group = GlassContainer::new(mtm);
        overlay.add(&group, Rect::new(0.0, 200.0, 200.0, 100.0));
        let button = GlassButton::new(mtm, "In group", || {});
        group.add(&button, Rect::new(0.0, 0.0, 100.0, 32.0));
        renderer.layoutSubtreeIfNeeded();

        let spy: Retained<MenuSpy> = {
            let this = MenuSpy::alloc(mtm).set_ivars(Cell::new(0));
            // SAFETY: NSObject's init.
            unsafe { msg_send![super(this), init] }
        };
        let menu = NSMenu::new(mtm);
        // SAFETY: a nil action is allowed.
        unsafe {
            menu.addItemWithTitle_action_keyEquivalent(
                &NSString::from_str("Item"),
                None,
                &NSString::from_str(""),
            );
        };
        menu.setDelegate(Some(ProtocolObject::<dyn NSMenuDelegate>::from_ref(&*spy)));

        // Window coordinates have a bottom-left origin: y 250 is on the glass;
        // (100, 50) is in the glass group and (300, 50) on the bare renderer.
        let click = |kind: NSEventType, x: f64, y: f64, flags: NSEventModifierFlags| {
            let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind,
                NSPoint::new(x, y),
                flags,
                0.0,
                window.windowNumber(),
                None,
                0,
                1,
                1.0,
            )
            .expect("mouse event");
            window.sendEvent(&event);
        };
        let none = NSEventModifierFlags::empty();
        let control = NSEventModifierFlags::Control;
        let counts = || (renderer.ivars().get(), spy.ivars().get());

        // A point on the button (window y 84 is 16 points into the group)
        // still hits the button, not the group or the renderer.
        // SAFETY: main thread; the renderer is the window's content view.
        let frame_view = unsafe { renderer.superview() }.expect("window frame view");
        let on_button = frame_view.convertPoint_fromView(NSPoint::new(50.0, 84.0), None);
        let hit = frame_view.hitTest(on_button).expect("something is hit");
        assert!(
            std::ptr::eq(&*hit, button.ns_view()),
            "a click on a button in a glass group reaches the button"
        );

        // Bare renderer and the group's gaps: clicks get through.
        click(NSEventType::RightMouseDown, 300.0, 50.0, none);
        click(NSEventType::LeftMouseDown, 300.0, 50.0, none);
        assert_eq!(
            counts(),
            ((1, 1), 0),
            "clicks off the glass reach the renderer"
        );
        click(NSEventType::RightMouseDown, 100.0, 50.0, none);
        click(NSEventType::LeftMouseDown, 100.0, 50.0, none);
        assert_eq!(
            counts(),
            ((2, 2), 0),
            "clicks in a glass group's gaps reach the renderer"
        );

        // Glass without a menu: absorbed.
        click(NSEventType::RightMouseDown, 200.0, 250.0, none);
        click(NSEventType::LeftMouseDown, 200.0, 250.0, control);
        assert_eq!(counts(), ((2, 2), 0), "glass absorbs clicks");

        // Glass with a menu: a right-click opens it, and other clicks are
        // still absorbed. (A synthesized control-click doesn't open a menu
        // even on a plain NSView, so that path needs a real click to test.)
        // SAFETY: main thread; the menu outlives the view.
        unsafe { glass.content_view().setMenu(Some(&menu)) };
        click(NSEventType::RightMouseDown, 200.0, 250.0, none);
        assert_eq!(counts(), ((2, 2), 1), "right-click opens the glass's menu");
        click(NSEventType::LeftMouseDown, 200.0, 250.0, control);
        click(NSEventType::LeftMouseDown, 200.0, 250.0, none);
        assert_eq!(counts().0, (2, 2), "left clicks on glass stay absorbed");

        window.orderOut(None);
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
