use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{msg_send, MainThreadMarker};
use objc2_app_kit::NSView;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::flipped::FlippedView;
use super::{add_child, Element, Error};
use crate::Rect;

/// A transparent layer on top of a window's content where native elements
/// go. It covers the whole window, follows its size, uses a top-left origin,
/// and lets clicks on empty areas through to your renderer.
///
/// Dropping the overlay removes it, and everything in it, from the window.
pub struct Overlay {
    view: Retained<FlippedView>,
}

impl Overlay {
    /// Attaches an overlay to any window that implements [`HasWindowHandle`]
    /// and has an AppKit handle (winit, eframe, tao, iced, Slint, SDL, ...).
    /// Native elements draw above the window's own content, including wgpu
    /// (Metal) and OpenGL surfaces.
    pub fn attach(mtm: MainThreadMarker, window: &impl HasWindowHandle) -> Result<Self, Error> {
        let RawWindowHandle::AppKit(handle) = window.window_handle()?.as_raw() else {
            return Err(Error::NotAppKit);
        };
        // SAFETY: an AppKit window handle's `ns_view` is a valid NSView for as
        // long as the handle is, and we're on the main thread. The retain only
        // covers this call: once attached, the host keeps the overlay alive
        // (as a subview), not the other way round.
        let host: Retained<NSView> = unsafe { Retained::retain(handle.ns_view.as_ptr().cast()) }
            .expect("AppKit window handle has a null ns_view");
        Ok(Self::attach_to_view(mtm, &host))
    }

    /// Attaches an overlay to an `NSView` you already have.
    pub fn attach_to_view(mtm: MainThreadMarker, host: &NSView) -> Self {
        let view = FlippedView::filling(mtm, host, true);
        host.addSubview(&view);
        keep_above_renderer(&view);
        Self { view }
    }

    /// Adds an element at `frame` (points, top-left origin).
    pub fn add(&self, element: &impl Element, frame: Rect) {
        add_child(&self.view, element, frame);
    }

    /// The overlay's own view.
    pub fn ns_view(&self) -> &NSView {
        &self.view
    }
}

/// Renderers draw into a layer they add to the host view's layer (softbuffer,
/// wgpu and raw-window-metal all do). One created or recreated after the
/// overlay, e.g. lazily on the first frame or after a lost GPU device, would
/// otherwise sit in front of the overlay and hide every element. A sibling
/// layer with a higher `zPosition` always draws in front, whatever order the
/// layers were added in. Hit testing follows the view tree and is unaffected.
fn keep_above_renderer(view: &NSView) {
    view.setWantsLayer(true);
    // SAFETY: a view with `wantsLayer` set has a CALayer, and `zPosition` is a
    // CGFloat property of CALayer.
    unsafe {
        let layer: Option<Retained<AnyObject>> = msg_send![view, layer];
        if let Some(layer) = layer {
            let _: () = msg_send![&*layer, setZPosition: OVERLAY_Z_POSITION];
        }
    }
}

/// Far above anything a renderer sets (they leave it at 0), and small enough
/// that it doesn't disturb any perspective transform the host may use.
const OVERLAY_Z_POSITION: f64 = 1000.0;

impl Drop for Overlay {
    fn drop(&mut self) {
        self.view.removeFromSuperview();
    }
}
