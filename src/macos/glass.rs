use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSGlassEffectContainerView, NSGlassEffectView, NSGlassEffectViewStyle, NSResponder, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint};

use super::flipped::FlippedView;
use super::{add_child, native_glass_available, ns_color, Element};
use crate::{Color, GlassStyle, Rect};

enum Backing {
    Native(Retained<NSGlassEffectView>),
    /// macOS before 26: blur that approximates glass.
    Fallback(Retained<NSVisualEffectView>),
}

/// A Liquid Glass surface (`NSGlassEffectView`): a panel, card, sidebar or
/// floating bar that refracts what's behind it. Put labels, buttons and other
/// elements on it with [`GlassView::add`].
pub struct GlassView {
    backing: Backing,
    content: Retained<FlippedView>,
}

impl GlassView {
    pub fn new(mtm: MainThreadMarker) -> Self {
        let (backing, root): (Backing, Retained<NSView>) = if native_glass_available() {
            let glass = NSGlassEffectView::new(mtm);
            let root = Retained::clone(&glass).into_super();
            (Backing::Native(glass), root)
        } else {
            let effect = NSVisualEffectView::new(mtm);
            effect.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
            effect.setState(NSVisualEffectState::Active);
            effect.setWantsLayer(true);
            let root = Retained::clone(&effect).into_super();
            (Backing::Fallback(effect), root)
        };

        let content = FlippedView::filling(mtm, &root, false);
        match &backing {
            Backing::Native(glass) => glass.setContentView(Some(&content)),
            Backing::Fallback(effect) => effect.addSubview(&content),
        }

        let view = Self { backing, content };
        view.set_style(GlassStyle::Regular);
        view
    }

    /// Whether this is real Liquid Glass (macOS 26+) rather than the blur
    /// fallback.
    pub fn is_native(&self) -> bool {
        matches!(self.backing, Backing::Native(_))
    }

    pub fn set_style(&self, style: GlassStyle) {
        match &self.backing {
            Backing::Native(glass) => glass.setStyle(match style {
                GlassStyle::Regular => NSGlassEffectViewStyle::Regular,
                GlassStyle::Clear => NSGlassEffectViewStyle::Clear,
            }),
            Backing::Fallback(effect) => effect.setMaterial(match style {
                GlassStyle::Regular => NSVisualEffectMaterial::Popover,
                GlassStyle::Clear => NSVisualEffectMaterial::FullScreenUI,
            }),
        }
    }

    /// Rounds the corners, in points.
    pub fn set_corner_radius(&self, radius: f64) {
        match &self.backing {
            Backing::Native(glass) => glass.setCornerRadius(radius),
            Backing::Fallback(effect) => unsafe {
                let layer: Option<Retained<AnyObject>> = msg_send![&**effect, layer];
                if let Some(layer) = layer {
                    let _: () = msg_send![&*layer, setCornerRadius: radius];
                    let _: () = msg_send![&*layer, setMasksToBounds: true];
                }
            },
        }
    }

    /// Tints the glass, e.g. with your accent color. `None` clears it.
    /// Ignored by the pre-macOS 26 fallback.
    pub fn set_tint(&self, color: Option<Color>) {
        if let Backing::Native(glass) = &self.backing {
            glass.setTintColor(color.map(ns_color).as_deref());
        }
    }

    /// Makes the glass react to touches and clicks (it flexes and brightens
    /// under the pointer), like glass controls do. Needs macOS 27; returns
    /// whether the system supports it.
    pub fn set_interactive(&self, interactive: bool) -> bool {
        match &self.backing {
            Backing::Native(glass) if glass.respondsToSelector(sel!(setEffectIsInteractive:)) => {
                // SAFETY: the selector exists (checked above) and takes a BOOL.
                let _: () = unsafe { msg_send![&**glass, setEffectIsInteractive: interactive] };
                true
            }
            _ => false,
        }
    }

    /// Adds an element on top of the glass at `frame` (points, top-left
    /// origin relative to this view).
    pub fn add(&self, element: &impl Element, frame: Rect) {
        add_child(&self.content, element, frame);
    }

    /// The view inside the glass that holds added elements, for adding your
    /// own AppKit views.
    pub fn content_view(&self) -> &NSView {
        &self.content
    }
}

impl Element for GlassView {
    fn ns_view(&self) -> &NSView {
        match &self.backing {
            Backing::Native(glass) => glass,
            Backing::Fallback(effect) => effect,
        }
    }
}

impl Drop for GlassView {
    fn drop(&mut self) {
        self.ns_view().removeFromSuperview();
    }
}

/// Groups [`GlassView`]s so they render as one sheet of glass: nearby shapes
/// blend into each other and share one light source, the way grouped toolbar
/// buttons do (`NSGlassEffectContainerView`). Glass views closer than
/// [`spacing`](GlassContainer::set_spacing) merge.
///
/// Clicks on the gaps between its elements pass through to your renderer.
pub struct GlassContainer {
    root: Retained<NSView>,
    container: Option<Retained<NSGlassEffectContainerView>>,
    content: Retained<FlippedView>,
}

define_class!(
    // SAFETY: NSGlassEffectContainerView has no subclassing requirements
    // beyond main-thread use, which `MainThreadOnly` enforces. The class is
    // registered on first use, which only happens on macOS 26 and later,
    // where its superclass exists. The name carries the crate's major and
    // minor version (see flipped.rs).
    #[unsafe(super(NSGlassEffectContainerView, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = concat!(
        "LiquidGlassRust_",
        env!("CARGO_PKG_VERSION_MAJOR"),
        "_",
        env!("CARGO_PKG_VERSION_MINOR"),
        "_GlassContainerView"
    )]
    struct ClickThroughContainer;

    impl ClickThroughContainer {
        /// Never returns itself, only an element under the point. Otherwise a
        /// click in a gap lands on the container, which refuses the click that
        /// activates a window, so the renderer behind never gets it.
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            let me: &NSView = self;
            hit.filter(|v| !std::ptr::eq(&**v, me))
        }
    }
);

impl ClickThroughContainer {
    fn new_as_container(mtm: MainThreadMarker) -> Retained<NSGlassEffectContainerView> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: NSView's initializer chain starts at init.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.into_super()
    }
}

impl GlassContainer {
    pub fn new(mtm: MainThreadMarker) -> Self {
        if native_glass_available() {
            let container = ClickThroughContainer::new_as_container(mtm);
            let root = Retained::clone(&container).into_super();
            let content = FlippedView::filling(mtm, &root, true);
            container.setContentView(Some(&content));
            Self {
                root,
                container: Some(container),
                content,
            }
        } else {
            let content = FlippedView::new(mtm, true);
            let root = Retained::clone(&content).into_super();
            Self {
                root,
                container: None,
                content,
            }
        }
    }

    /// The distance, in points, within which glass views start to merge.
    pub fn set_spacing(&self, spacing: f64) {
        if let Some(container) = &self.container {
            container.setSpacing(spacing);
        }
    }

    /// Adds an element (usually a [`GlassView`]) at `frame` (points, top-left
    /// origin relative to the container).
    pub fn add(&self, element: &impl Element, frame: Rect) {
        add_child(&self.content, element, frame);
    }
}

impl Element for GlassContainer {
    fn ns_view(&self) -> &NSView {
        &self.root
    }
}

impl Drop for GlassContainer {
    fn drop(&mut self) {
        self.root.removeFromSuperview();
    }
}
