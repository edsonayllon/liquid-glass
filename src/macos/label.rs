use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSFont, NSFontWeightBold, NSFontWeightRegular, NSFontWeightSemibold, NSTextField, NSView,
};
use objc2_foundation::NSString;

use super::{ns_color, Element};
use crate::Color;

/// A native text label in the system font. Its default color adapts to light
/// and dark mode and stays readable on glass.
pub struct Label {
    field: Retained<NSTextField>,
}

/// Font weight for a [`Label`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Weight {
    #[default]
    Regular,
    Semibold,
    Bold,
}

impl Label {
    pub fn new(mtm: MainThreadMarker, text: &str) -> Self {
        let field = NSTextField::labelWithString(&NSString::from_str(text), mtm);
        Self { field }
    }

    pub fn set_text(&self, text: &str) {
        self.field.setStringValue(&NSString::from_str(text));
    }

    /// Sets the system font's size (points) and weight.
    pub fn set_font(&self, size: f64, weight: Weight) {
        let weight = unsafe {
            match weight {
                Weight::Regular => NSFontWeightRegular,
                Weight::Semibold => NSFontWeightSemibold,
                Weight::Bold => NSFontWeightBold,
            }
        };
        self.field
            .setFont(Some(&NSFont::systemFontOfSize_weight(size, weight)));
    }

    /// Overrides the text color. `None` restores the adaptive default.
    pub fn set_color(&self, color: Option<Color>) {
        match color {
            Some(c) => self.field.setTextColor(Some(&ns_color(c))),
            None => self
                .field
                .setTextColor(Some(&objc2_app_kit::NSColor::labelColor())),
        }
    }
}

impl Element for Label {
    fn ns_view(&self) -> &NSView {
        &self.field
    }
}

impl Drop for Label {
    fn drop(&mut self) {
        self.field.removeFromSuperview();
    }
}
