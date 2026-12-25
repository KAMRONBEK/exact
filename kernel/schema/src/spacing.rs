//! The distances of `-exact-system`: what SwiftUI puts between the views of a `VStack` or an
//! `HStack` without `spacing`, and around a view with `.padding()`.
//!
//! The numbers were read from iOS 27.0 and macOS 27.2, at every text style and size category
//! and at one, two and three pixels to a point. Apple documents that the distance depends on
//! the views and the platform, and gives no number. `apple/tool/tests/system_spacing.rs` asks
//! SwiftUI for each distance again, so a system that moves one fails there.

/// The word that asks for them: `gap="-exact-system" padding="-exact-system"`.
pub const NAME: &str = "-exact-system";

/// `.padding()` on each side, in points.
pub const PADDING: f64 = 16.;

/// Between two boxes that are not text, and between any two boxes of a row, in points.
pub const BETWEEN_BOXES: f32 = 8.;

/// What a box in a column shows the box above or below it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    /// Anything but text.
    Box,
    /// Text.
    Text {
        /// Its font size in points.
        size: f32,
        /// The line height in points that the system gives its text style, if it has one.
        line: Option<f32>,
        /// The line height that a text style gives its line box, and not its font.
        laid: Option<f32>,
    },
}

/// The system font's extents at a size of one point.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    ascent: f32,
    descent: f32,
    capital: f32,
    whole_points: bool,
}

/// The system font of iOS.
pub const IOS: Face = Face {
    ascent: 0.952_148_44,
    descent: 0.241_210_94,
    capital: 0.704_589_84,
    whole_points: false,
};

/// The system font of macOS.
pub const MACOS: Face = Face {
    ascent: 0.966_796_9,
    descent: 0.210_937_5,
    capital: 0.704_589_84,
    whole_points: true,
};

impl Face {
    fn height(self, size: f32) -> f32 {
        (self.ascent + self.descent) * size
    }

    /// The points between a box and the one below it, at `scale` pixels to a point. Text is
    /// measured from its ascent and its descent.
    pub fn distance(self, above: Edge, below: Edge, scale: f32) -> f32 {
        let apart = |size| self.descent * size + whole_pixels(0.1 * self.height(size), scale);
        match (above, below) {
            (Edge::Box, Edge::Box) => BETWEEN_BOXES,
            (Edge::Box, Edge::Text { size, .. }) => apart(size),
            (Edge::Text { size, .. }, Edge::Box) => {
                apart(size) + (self.ascent - self.capital) * size
            }
            (Edge::Text { .. }, Edge::Text { size, line, .. }) => {
                line.map_or(0., |line| whole_pixels(line - self.height(size), scale))
            }
        }
    }

    /// The height that SwiftUI gives a line of text in a text style. On macOS it has at least
    /// the ascent and the descent, each rounded to whole points.
    pub fn text_height(self, size: f32, scale: f32) -> f32 {
        let height = whole_pixels(self.height(size), scale);
        if !self.whole_points {
            return height;
        }
        let ascent = (self.ascent * size + 0.5) as i32 as f32;
        height.max(ascent + whole_pixels(self.descent * size, 1.))
    }

    /// What a line of a text style has on each side beyond the height that SwiftUI gives it.
    pub fn half_leading(self, edge: Edge, scale: f32) -> f32 {
        let Edge::Text { size, line, laid } = edge else {
            return 0.;
        };
        // The font's own line has a whole number of points on macOS, and of pixels on iOS.
        let grid = if self.whole_points { 1. } else { scale };
        let height = match (laid, line) {
            (Some(laid), _) => laid,
            (None, Some(_)) => whole_pixels(self.height(size), grid),
            // SwiftUI gives text without a text style its font's own line too.
            (None, None) => return 0.,
        };
        (height - self.text_height(size, scale)) / 2.
    }
}

/// `points` rounded up to a pixel. A line height arrives as an `f32` ratio of the size, so an
/// excess below a thousandth of a pixel is an error of the arithmetic.
fn whole_pixels(points: f32, scale: f32) -> f32 {
    let pixels = points * scale - 0.001;
    let whole = pixels as i32 as f32;
    (whole + f32::from(u8::from(whole < pixels))) / scale
}
