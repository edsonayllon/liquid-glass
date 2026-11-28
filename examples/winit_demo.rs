//! Native Liquid Glass elements over a winit window that draws its own
//! content (here with softbuffer; wgpu, OpenGL or Metal work the same way).
//!
//! Run with `cargo run --example winit_demo`.

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("This example shows macOS UI; run it on macOS.");
}

#[cfg(target_os = "macos")]
fn main() {
    use winit::event_loop::EventLoop;
    println!(
        "native Liquid Glass: {}",
        liquid_glass::is_native_glass_available()
    );
    let event_loop = EventLoop::new().unwrap();
    event_loop.run_app(&mut demo::App::default()).unwrap();
}

#[cfg(target_os = "macos")]
mod demo {
    use std::cell::Cell;
    use std::num::NonZeroU32;
    use std::rc::Rc;

    use liquid_glass::{
        Element, GlassButton, GlassContainer, GlassStyle, GlassView, Label, MainThreadMarker,
        Overlay, Prominence, Rect, Shape, Weight,
    };
    use winit::application::ApplicationHandler;
    use winit::event::WindowEvent;
    use winit::event_loop::ActiveEventLoop;
    use winit::platform::macos::WindowAttributesExtMacOS;
    use winit::window::{Window, WindowId};

    const SIDEBAR_WIDTH: f64 = 220.0;
    const MARGIN: f64 = 12.0;
    /// Room for the window buttons, since the content runs under the titlebar.
    const TITLEBAR: f64 = 40.0;

    struct Ui {
        // Declared first so it's dropped (and removed) before its elements.
        overlay: Overlay,
        sidebar: GlassView,
        _sidebar_title: Label,
        toolbar: GlassContainer,
        _toolbar_buttons: [GlassButton; 2],
        card: GlassView,
        _card_title: Label,
        _count: Rc<Label>,
        _button: GlassButton,
    }

    impl Ui {
        fn new(mtm: MainThreadMarker, window: &Window) -> Self {
            let overlay = Overlay::attach(mtm, window).expect("attach overlay");

            let sidebar = GlassView::new(mtm);
            sidebar.set_corner_radius(18.0);
            let sidebar_title = Label::new(mtm, "Library");
            sidebar_title.set_font(13.0, Weight::Semibold);
            sidebar.add(&sidebar_title, Rect::new(16.0, TITLEBAR, 180.0, 18.0));

            // Round glass buttons grouped in a glass container, like a toolbar.
            let toolbar = GlassContainer::new(mtm);
            toolbar.set_spacing(16.0);
            let make = |symbol: &'static str, x: f64| {
                let button = GlassButton::new(mtm, "", move || println!("clicked {symbol}"));
                button.set_symbol(symbol);
                button.set_shape(Shape::Capsule);
                toolbar.add(&button, Rect::new(x, 0.0, 36.0, 36.0));
                button
            };
            let toolbar_buttons = [make("square.and.arrow.up", 0.0), make("gearshape", 44.0)];

            let card = GlassView::new(mtm);
            card.set_style(GlassStyle::Regular);
            card.set_corner_radius(24.0);
            let card_title = Label::new(mtm, "Liquid Glass from Rust");
            card_title.set_font(22.0, Weight::Bold);
            card.add(&card_title, Rect::new(24.0, 24.0, 320.0, 28.0));
            let count = Rc::new(Label::new(mtm, "Not clicked yet"));
            count.set_font(14.0, Weight::Regular);
            card.add(&*count, Rect::new(24.0, 60.0, 320.0, 20.0));
            let clicks = Cell::new(0);
            let count_for_click = Rc::clone(&count);
            let button = GlassButton::new(mtm, "Click me", move || {
                clicks.set(clicks.get() + 1);
                let n = clicks.get();
                count_for_click.set_text(&format!(
                    "Clicked {n} time{}",
                    if n == 1 { "" } else { "s" }
                ));
            });
            button.set_symbol("hand.tap.fill");
            button.set_prominence(Prominence::Primary);
            button.set_shape(Shape::Capsule);
            card.add(&button, Rect::new(24.0, 100.0, 130.0, 32.0));
            // A context menu on the card (right-click, or Control-click), set
            // on its native view since the crate doesn't wrap menus yet.
            let menu = objc2_app_kit::NSMenu::new(mtm);
            menu.setAutoenablesItems(false);
            for title in ["Card menu", "Opened from the glass"] {
                // SAFETY: a nil action is allowed; the items just close the menu.
                unsafe {
                    menu.addItemWithTitle_action_keyEquivalent(
                        &objc2_foundation::NSString::from_str(title),
                        None,
                        &objc2_foundation::NSString::from_str(""),
                    );
                }
            }
            // SAFETY: the view keeps its own reference to the menu.
            unsafe { card.ns_view().setMenu(Some(&menu)) };

            let ui = Self {
                overlay,
                sidebar,
                _sidebar_title: sidebar_title,
                toolbar,
                _toolbar_buttons: toolbar_buttons,
                card,
                _card_title: card_title,
                _count: count,
                _button: button,
            };
            ui.overlay.add(&ui.sidebar, Rect::default());
            ui.overlay.add(&ui.toolbar, Rect::default());
            ui.overlay.add(&ui.card, Rect::default());
            ui.layout(window);
            ui
        }

        /// Positions everything for the window's current size, in points.
        fn layout(&self, window: &Window) {
            let size = window.inner_size().to_logical::<f64>(window.scale_factor());
            self.sidebar.set_frame(Rect::new(
                MARGIN,
                MARGIN,
                SIDEBAR_WIDTH,
                size.height - 2.0 * MARGIN,
            ));
            self.toolbar
                .set_frame(Rect::new(size.width - MARGIN - 80.0, MARGIN, 80.0, 36.0));
            let content_x = MARGIN + SIDEBAR_WIDTH;
            let content_w = size.width - content_x;
            self.card.set_frame(Rect::new(
                content_x + (content_w - 380.0) / 2.0,
                (size.height - 160.0) / 2.0,
                380.0,
                160.0,
            ));
        }
    }

    #[derive(Default)]
    pub struct App {
        window: Option<Rc<Window>>,
        surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
        ui: Option<Ui>,
    }

    impl ApplicationHandler for App {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            if self.window.is_some() {
                return;
            }
            let attributes = Window::default_attributes()
                .with_title("Liquid Glass")
                .with_inner_size(winit::dpi::LogicalSize::new(960.0, 600.0))
                .with_titlebar_transparent(true)
                .with_title_hidden(true)
                .with_fullsize_content_view(true);
            let window = Rc::new(event_loop.create_window(attributes).unwrap());
            let context = softbuffer::Context::new(Rc::clone(&window)).unwrap();
            self.surface = Some(softbuffer::Surface::new(&context, Rc::clone(&window)).unwrap());

            let mtm = MainThreadMarker::new().expect("winit runs on the main thread");
            self.ui = Some(Ui::new(mtm, &window));
            self.window = Some(window);
        }

        fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
            let (Some(window), Some(surface)) = (&self.window, &mut self.surface) else {
                return;
            };
            match event {
                WindowEvent::CloseRequested => event_loop.exit(),
                // Clicks outside the native elements still reach winit.
                WindowEvent::MouseInput {
                    state: winit::event::ElementState::Pressed,
                    ..
                } => {
                    println!("clicked the background");
                }
                WindowEvent::Resized(_) => {
                    if let Some(ui) = &self.ui {
                        ui.layout(window);
                    }
                    window.request_redraw();
                }
                WindowEvent::RedrawRequested => {
                    let size = window.inner_size();
                    let (Some(w), Some(h)) =
                        (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
                    else {
                        return;
                    };
                    surface.resize(w, h).unwrap();
                    let mut buffer = surface.buffer_mut().unwrap();
                    paint_background(&mut buffer, size.width, size.height, window.scale_factor());
                    buffer.present().unwrap();
                }
                _ => {}
            }
        }
    }

    /// Bold diagonal stripes and blobs, so the glass has something to bend.
    fn paint_background(buffer: &mut [u32], width: u32, height: u32, scale: f64) {
        let blobs = [
            (0.25, 0.3, 0.22, (255, 94, 58)),
            (0.7, 0.35, 0.18, (52, 120, 246)),
            (0.55, 0.8, 0.25, (48, 209, 88)),
            (0.9, 0.85, 0.15, (255, 214, 10)),
        ];
        let (fw, fh) = (width as f64, height as f64);
        for y in 0..height {
            for x in 0..width {
                let (px, py) = (x as f64, y as f64);
                let stripe = (((px + py) / (28.0 * scale)) as i64) % 2 == 0;
                let (mut r, mut g, mut b) = if stripe {
                    (28.0, 24.0, 48.0)
                } else {
                    (44.0, 38.0, 72.0)
                };
                for (cx, cy, radius, (cr, cg, cb)) in blobs {
                    let dx = px - cx * fw;
                    let dy = py - cy * fh;
                    let d = (dx * dx + dy * dy).sqrt() / (radius * fw.min(fh) * 1.6);
                    let t = (1.0 - d).clamp(0.0, 1.0);
                    r += (cr as f64 - r) * t;
                    g += (cg as f64 - g) * t;
                    b += (cb as f64 - b) * t;
                }
                buffer[(y * width + x) as usize] =
                    ((r as u32) << 16) | ((g as u32) << 8) | b as u32;
            }
        }
    }
}
