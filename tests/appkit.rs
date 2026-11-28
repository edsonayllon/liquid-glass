//! AppKit behaviour tests. AppKit views must be made on the main thread, which
//! libtest's worker threads aren't, so this file runs its own `main`
//! (`harness = false` in Cargo.toml).

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    // A hang (e.g. a context menu that never closes) fails the run instead
    // of blocking `cargo test` forever. The whole file normally takes about
    // a second.
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(60));
        eprintln!("appkit tests: still running after 60 s; aborting");
        extern "C" {
            fn _exit(status: i32) -> !;
        }
        // SAFETY: _exit ends the process at once. Unlike exit, it runs no
        // atexit handlers or static destructors, which would race with the
        // main thread still inside AppKit.
        unsafe { _exit(124) }
    });
    let mtm = liquid_glass::MainThreadMarker::new().expect("tests run on the main thread");
    objc2_app_kit::NSApplication::sharedApplication(mtm);
    macos::title_after_symbol_shows_title(mtm);
    macos::title_without_symbol_has_no_image_position(mtm);
    macos::callback_can_drop_its_own_button(mtm);
    macos::dropped_elements_are_freed_on_the_next_run_loop_pass(mtm);
    macos::elements_dropped_in_a_callback_outlive_it(mtm);
    macos::elements_dropped_during_mouse_tracking_outlive_it(mtm);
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
        // Removing the symbol (a name that doesn't exist clears it) must not
        // leave the button icon-only, which would hide a title set later.
        assert!(!b.set_symbol("no.such.symbol.liquid-glass"));
        b.set_title("Play");
        assert_ne!(
            ns_button(&b).imagePosition(),
            NSCellImagePosition::ImageOnly,
            "a button without a symbol shows its title"
        );
    }

    pub fn title_without_symbol_has_no_image_position(mtm: MainThreadMarker) {
        let b = GlassButton::new(mtm, "Play", || {});
        b.set_title("Pause");
        assert_eq!(ns_button(&b).imagePosition(), NSCellImagePosition::NoImage);
        assert_eq!(ns_button(&b).title().to_string(), "Pause");
    }

    pub fn class_names_carry_the_crate_version(mtm: MainThreadMarker) {
        // Make one of each so both classes are registered.
        let _b = GlassButton::new(mtm, "x", || {});
        let host = NSView::new(mtm);
        let _o = Overlay::attach_to_view(mtm, &host);
        let _g = liquid_glass::GlassContainer::new(mtm);
        let mut kinds = vec!["FlippedView", "ActionTarget"];
        if liquid_glass::is_native_glass_available() {
            kinds.push("GlassContainerView");
        }
        for kind in kinds {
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

        // If the host stops and restarts layer-backing, the overlay must stay
        // in front, whether or not AppKit gives it a new layer.
        let host = NSView::new(mtm);
        host.setWantsLayer(true);
        let overlay = Overlay::attach_to_view(mtm, &host);
        host.setWantsLayer(false);
        host.setWantsLayer(true);
        assert!(
            z_position(overlay.ns_view()) > 0.0,
            "the overlay stays in front when the host's layers are rebuilt"
        );

        // And when the overlay's own layer is replaced, the new one gets it.
        let first = layer_ptr(overlay.ns_view());
        overlay.ns_view().setWantsLayer(false);
        overlay.ns_view().setWantsLayer(true);
        assert_ne!(
            layer_ptr(overlay.ns_view()),
            first,
            "AppKit made a new layer"
        );
        assert!(
            z_position(overlay.ns_view()) > 0.0,
            "a recreated overlay layer stays in front"
        );
    }

    fn layer_ptr(view: &NSView) -> *const AnyObject {
        // SAFETY: `layer` returns the view's CALayer, or nil.
        let layer: Option<Retained<AnyObject>> = unsafe { msg_send![view, layer] };
        layer.map_or(std::ptr::null(), |l| Retained::as_ptr(&l))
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
                // Cancelling here can come before AppKit's menu loop starts,
                // and is then ignored. So cancel from the run loop once that
                // loop is spinning (the common modes include AppKit's
                // event-tracking mode). Only this one request is made per
                // open, so none is left over for a later menu.
                let modes =
                    objc2_foundation::NSArray::from_retained_slice(&[NSString::from_str(
                        "kCFRunLoopCommonModes",
                    )]);
                // SAFETY: cancelTrackingWithoutAnimation takes no argument;
                // performSelector:withObject:afterDelay:inModes: retains the
                // menu until it runs.
                unsafe {
                    let _: () = msg_send![
                        menu,
                        performSelector: objc2::sel!(cancelTrackingWithoutAnimation),
                        withObject: std::ptr::null::<AnyObject>(),
                        afterDelay: 0.0f64,
                        inModes: &*modes
                    ];
                }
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

        // Glass without a menu: absorbed, even when the app's view behind
        // the overlay has a menu of its own.
        let renderer_menu = NSMenu::new(mtm);
        renderer_menu.setDelegate(Some(ProtocolObject::<dyn NSMenuDelegate>::from_ref(&*spy)));
        // SAFETY: main thread; the menu outlives the view.
        unsafe { renderer.setMenu(Some(&renderer_menu)) };
        click(NSEventType::RightMouseDown, 200.0, 250.0, none);
        click(NSEventType::LeftMouseDown, 200.0, 250.0, control);
        assert_eq!(counts(), ((2, 2), 0), "glass absorbs clicks");

        // Glass with a menu: a right-click opens it, and nothing reaches the
        // renderer. NSWindow intercepts a synthesized control-click before it
        // reaches any view (with or without a menu), so whether a real one
        // opens the menu needs a real click; here it must only stay absorbed.
        // Set on the glass view itself, as an app would through
        // `Element::ns_view`; the click lands on the view inside it.
        // SAFETY: main thread; the menu outlives the view.
        unsafe { glass.ns_view().setMenu(Some(&menu)) };
        click(NSEventType::RightMouseDown, 200.0, 250.0, none);
        assert_eq!(counts(), ((2, 2), 1), "right-click opens the glass's menu");
        click(NSEventType::LeftMouseDown, 200.0, 250.0, control);
        click(NSEventType::LeftMouseDown, 200.0, 250.0, none);
        assert_eq!(
            counts().0,
            (2, 2),
            "left clicks on glass with a menu stay absorbed"
        );

        window.orderOut(None);
    }

    /// A label whose view nothing else holds: made in a pool of its own and
    /// drained, so the pool's reference from creation is gone.
    fn lone_label(mtm: MainThreadMarker) -> (liquid_glass::Label, objc2::rc::Weak<NSView>) {
        objc2::rc::autoreleasepool(|_| {
            let label = liquid_glass::Label::new(mtm, "Bye");
            let watch = objc2::rc::Weak::from_retained(&label.ns_view().retain());
            (label, watch)
        })
    }

    /// Runs the main run loop in its default mode, as the app's event loop
    /// does between events, until `done` holds (or 2 s pass).
    fn run_event_loop_until(done: impl Fn() -> bool) {
        // SAFETY: NSDefaultRunLoopMode is an immutable Foundation constant.
        let mode = unsafe { objc2_foundation::NSDefaultRunLoopMode };
        let start = std::time::Instant::now();
        while !done() && start.elapsed().as_secs_f64() < 2.0 {
            let soon = objc2_foundation::NSDate::dateWithTimeIntervalSinceNow(0.05);
            objc2_foundation::NSRunLoop::currentRunLoop().runMode_beforeDate(mode, &soon);
        }
    }

    pub fn dropped_elements_are_freed_on_the_next_run_loop_pass(mtm: MainThreadMarker) {
        // No autorelease pool here, as in an app that pumps its own loop:
        // the release mustn't depend on one being drained.
        let (labels, watches): (Vec<_>, Vec<_>) = (0..3).map(|_| lone_label(mtm)).unzip();
        let all_freed = || watches.iter().all(|w| w.load().is_none());
        drop(labels);
        assert!(
            watches.iter().all(|w| w.load().is_some()),
            "dropped elements' views live until the event loop runs again"
        );
        run_event_loop_until(all_freed);
        assert!(all_freed(), "and are all freed once it has");

        // And the next drop is released too, after the list was emptied.
        let (label, watch) = lone_label(mtm);
        drop(label);
        run_event_loop_until(|| watch.load().is_none());
        assert!(watch.load().is_none(), "a later drop is freed as well");
    }

    pub fn elements_dropped_in_a_callback_outlive_it(mtm: MainThreadMarker) {
        let (label, watch) = lone_label(mtm);
        let slot = Rc::new(RefCell::new(Some(label)));
        let alive_after_drop = Rc::new(Cell::new(None));
        let (slot2, alive2) = (Rc::clone(&slot), Rc::clone(&alive_after_drop));
        let watch2 = watch.clone();
        let button = objc2::rc::autoreleasepool(|_| {
            GlassButton::new(mtm, "Remove", move || {
                drop(slot2.borrow_mut().take());
                alive2.set(Some(watch2.load().is_some()));
            })
        });
        objc2::rc::autoreleasepool(|_| {
            // SAFETY: main thread; the sender may be nil.
            unsafe { ns_button(&button).performClick(None) };
        });
        assert_eq!(
            alive_after_drop.get(),
            Some(true),
            "an element dropped in a callback lives until AppKit is done with the event"
        );
        run_event_loop_until(|| watch.load().is_none());
        assert!(
            watch.load().is_none(),
            "and is freed once AppKit is done with it"
        );
    }

    // Runs a Rust closure when its `fire:` is sent, standing in for a timer or
    // other app code that isn't one of this crate's callbacks.
    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = RefCell<Option<Box<dyn FnOnce()>>>]
        struct Later;

        impl Later {
            #[unsafe(method(fire:))]
            fn fire(&self, _arg: Option<&AnyObject>) {
                if let Some(f) = self.ivars().borrow_mut().take() {
                    f();
                }
            }
        }
    );

    pub fn elements_dropped_during_mouse_tracking_outlive_it(mtm: MainThreadMarker) {
        let (label, watch) = lone_label(mtm);
        let alive_after_drop = Rc::new(Cell::new(None));
        let (alive2, watch2) = (Rc::clone(&alive_after_drop), watch.clone());
        let later: Retained<Later> = {
            let f: Box<dyn FnOnce()> = Box::new(move || {
                drop(label);
                alive2.set(Some(watch2.load().is_some()));
            });
            let this = Later::alloc(mtm).set_ivars(RefCell::new(Some(f)));
            // SAFETY: NSObject's init.
            unsafe { msg_send![super(this), init] }
        };
        // SAFETY: NSEventTrackingRunLoopMode is an immutable AppKit constant.
        let tracking = unsafe { objc2_app_kit::NSEventTrackingRunLoopMode };
        let modes = objc2_foundation::NSArray::from_slice(&[tracking]);
        objc2::rc::autoreleasepool(|_| {
            // Fires only in AppKit's event-tracking mode, as a timer firing
            // while the mouse is held down on a button would.
            // SAFETY: fire: takes one object argument (nil here).
            unsafe {
                let _: () = msg_send![
                    &*later,
                    performSelector: objc2::sel!(fire:),
                    withObject: std::ptr::null::<AnyObject>(),
                    afterDelay: 0.0f64,
                    inModes: &*modes
                ];
            }
            // Each pass may handle other run-loop work first, so keep going
            // until it has fired (or 2 s pass).
            let until = objc2_foundation::NSDate::dateWithTimeIntervalSinceNow(2.0);
            let start = std::time::Instant::now();
            while alive_after_drop.get().is_none() && start.elapsed().as_secs_f64() < 2.0 {
                objc2_foundation::NSRunLoop::currentRunLoop().runMode_beforeDate(tracking, &until);
            }
        });
        assert_eq!(
            alive_after_drop.get(),
            Some(true),
            "an element dropped during mouse tracking lives until AppKit is done"
        );
        // The tracking loop keeps going, draining its own autorelease pools
        // on every pass: the view must survive those too.
        for _ in 0..5 {
            objc2::rc::autoreleasepool(|_| {
                let soon = objc2_foundation::NSDate::dateWithTimeIntervalSinceNow(0.02);
                objc2_foundation::NSRunLoop::currentRunLoop().runMode_beforeDate(tracking, &soon);
            });
        }
        assert!(
            watch.load().is_some(),
            "it lives on while the tracking loop runs and drains its pools"
        );
        run_event_loop_until(|| watch.load().is_none());
        assert!(
            watch.load().is_none(),
            "and is freed once the event loop runs again after tracking"
        );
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
        let closure_freed_during_call = Rc::new(Cell::new(None));
        let button_freed_during_call = Rc::new(Cell::new(None));
        let disarmed_after_drop = Rc::new(Cell::new(None));
        let watch: Rc<RefCell<Option<objc2::rc::Weak<NSButton>>>> = Rc::default();
        let (slot2, freed2, closure2, button2, disarmed2, watch2) = (
            Rc::clone(&slot),
            Rc::clone(&freed),
            Rc::clone(&closure_freed_during_call),
            Rc::clone(&button_freed_during_call),
            Rc::clone(&disarmed_after_drop),
            Rc::clone(&watch),
        );
        let guard = DropFlag(Rc::clone(&freed));
        // Made in a drained pool, so the pool's reference from creation
        // can't be what keeps the button alive during the click.
        let button = objc2::rc::autoreleasepool(|_| {
            GlassButton::new(mtm, "Close", move || {
                let _keep = &guard;
                // Drops the button (and its target) from inside its own callback.
                let taken = slot2.borrow_mut().take();
                drop(taken);
                closure2.set(Some(freed2.get()));
                // AppKit is still inside the button's own code after this
                // returns, so the NSButton must outlive the callback too, and
                // be disarmed now that its target is gone.
                let ns = watch2.borrow().as_ref().unwrap().load();
                button2.set(Some(ns.is_none()));
                disarmed2.set(ns.map(|b| b.target().is_none() && b.action().is_none()));
            })
        });
        *watch.borrow_mut() = Some(objc2::rc::Weak::from_retained(&ns_button(&button).retain()));
        let ptr: *const NSButton = ns_button(&button);
        *slot.borrow_mut() = Some(button);
        objc2::rc::autoreleasepool(|_| {
            // SAFETY: main thread; the sender may be nil. The slot keeps the
            // button alive until its own callback drops it; the test holds no
            // reference of its own, as an app wouldn't.
            unsafe { (*ptr).performClick(None) };
        });
        assert_eq!(
            closure_freed_during_call.get(),
            Some(false),
            "the callback was freed while it was still running"
        );
        assert_eq!(
            button_freed_during_call.get(),
            Some(false),
            "the button was freed while AppKit was still handling its click"
        );
        assert_eq!(
            disarmed_after_drop.get(),
            Some(true),
            "a dropped button has no target or action left"
        );
        assert!(freed.get(), "the callback is freed once it returns");
    }
}
