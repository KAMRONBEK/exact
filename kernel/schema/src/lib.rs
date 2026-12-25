//! Exact's pure `#![no_std]` schema vocabulary, symbol paths, and metric tables
//! generated from `kernel/tables/schema.json` (single table authority, P15).
//!
//! Zero layout, CSS parser, or kernel runtime dependencies: every crate that
//! only needs `NodeType`, `PropId`, `StyleId`, enum vocabularies, `Icon` /
//! `symbol_path_in`, or metric/type-ramp tables depends on `exact-schema`
//! without linking `exact-kernel` or `taffy`.

#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;

#[allow(missing_docs, clippy::all)]
mod generated {
    include!(concat!(env!("OUT_DIR"), "/schema.rs"));
}

pub use generated::*;

/// An ARIA state or property of a composite widget.
pub struct WidgetAria {
    /// Attribute as written in Contract and HTML.
    pub name: &'static str,
    /// Kernel property carrying this attribute.
    pub prop: PropId,
    /// Lower bound for counts and indices. Other attributes have no numeric range.
    pub min: Option<i32>,
}

impl WidgetAria {
    /// Whether a number is a valid count or index for this attribute.
    pub fn accepts_number(&self, n: f64) -> bool {
        self.min.is_some_and(|min| {
            n % 1.0 == 0.0 && (f64::from(min)..=f64::from(i32::MAX)).contains(&n)
        })
    }
}

pub mod bars;
pub mod confirmation;
pub mod control;
pub mod decorations;
pub mod detents;
mod enums;
pub mod font_features;
pub mod font_variations;
pub mod gradient;
pub mod metrics;
mod node;
pub mod paint_order;
pub mod rotation;
pub mod safe_area;
mod scroll_edge;
pub mod spacing;
mod symbols;
pub mod text;

pub use control::ControlKind;
pub use enums::{DialogAction, IdHasher, OverEdge, SnapAlign, UnderEdge};
pub use font_features::FontFeatures;
pub use font_variations::FontVariations;
pub use symbols::{apple_symbol_name, symbol_path, symbol_path_in, Icon, SymbolPath, SymbolSet};
pub use text::{
    AxisOffer, ButtonFonts, ControlFont, ControlTextStyles, FontEdges, InlineBox, InlineEdges,
    Markup, MarkupAtoms, Offer, Paragraph, SymbolRequest, TextEdges, TextMeasureRequest,
    TextMetrics, TextRun, TextStyle, INLINE_BOX_TEXT,
};
