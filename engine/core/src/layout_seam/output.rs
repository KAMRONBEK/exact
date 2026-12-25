//! What layout publishes for a box.

use super::*;

/// A committed scroll container's inner clip and furthest offsets in pixels.
pub struct ScrollPort {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub horizontal_maximum: f64,
    pub maximum: f64,
    /// Resolved physical padding in top, right, bottom, left order.
    pub padding: [f32; 4],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutOutput {
    pub precise: Option<PointFrame>,
    #[cfg(exact_typography)]
    pub(crate) content_baseline: u32,
    pub text: crate::style_ir::TextPresentation,
    pub appearance: u8,
    pub relative: bool,
    pub parent: Option<SlotId>,
    pub rect: Rect,
    pub baseline: i32,
    pub color: u32,
    pub dark: u32,
    pub font_size: i32,
    pub direction: Direction,
    pub display: Display,
}
/// What a host is given beside a node's layout where the node has it, held apart from the
/// record so that a node with neither pays nothing (`1190/quiet-head`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Extended {
    /// Body size in binary32 bits for a root-relative paint, or zero without one.
    pub paint_body: u32,
    /// The border a host paints, resolved to the widths and colours a paint is built
    /// from, which can differ where the layout units do not.
    pub border: BorderPaint,
    // Scrollports, text interiors and route boxes are mutually exclusive.
    // Each keeps four edges in `padding`. A field uses the two vertical edges for its
    // reveal margins. Only a scrollport sets the scroll presence bit.
    pub(super) bounds: ScrollBounds,
    pub typography: crate::style_ir::TypographyRows,
    pub interactive: Option<bool>,
    /// Native decoration propagated through ancestors, kept beside the authored wire row.
    #[cfg(exact_typography)]
    pub decoration: u8,
    /// Snap type in bits 0–2, stop in bit 3 and alignment in bits 4–7.
    pub snap: u8,
    /// Keep scroll presence and indicator policy in their wire bits. This leaves
    /// room for a frozen root size without growing the stored extension.
    pub(super) edge_flags: u8,
}
// The reporting axis can change at identical bounds. Keep it for change
// detection beside snap state, outside the layout wire format.
pub(super) const HORIZONTAL_SCROLL: u8 = 1 << 7;
// Taking the bottom edge can leave a fitted route’s frame unchanged.
pub(super) const IGNORES_BOTTOM: u8 = 1 << 6;
// These bits belong to typography and pointer events on the layout wire.
// Keep the vertical boundary policy here only for native change detection.
pub(super) const OVERSCROLL_Y: u8 = 3 << 2;
const EXTRA_EDGES: u8 = HORIZONTAL_SCROLL | IGNORES_BOTTOM | OVERSCROLL_Y;

impl Extended {
    #[cfg(exact_native)]
    pub fn ignores_bottom(&self) -> bool {
        self.edge_flags & IGNORES_BOTTOM != 0
    }

    /// Extra fields kept beside the wire row for change detection and native projection.
    pub(crate) fn has_extra(&self) -> bool {
        #[cfg(exact_typography)]
        if self.decoration != 0 {
            return true;
        }
        self.snap != 0
            || self.edge_flags & EXTRA_EDGES != 0
            || self.bounds.padding != [0; 4]
            || self.field_margin_units() != [0; 2]
    }
    /// The nonempty sections, in wire order: border, scroll bounds, typography,
    /// pointer events and root paint. Indicator width occupies bits 4–5 with no payload.
    pub(crate) fn bits(&self) -> u8 {
        u8::from(self.border.painted())
            | (self.edge_flags & !EXTRA_EDGES)
            | u8::from(self.typography != Default::default()) << 2
            | u8::from(self.interactive.is_some()) << 3
            | u8::from(self.paint_body != 0) << 6
    }
    /// The bytes that follow a record's layout for these bits.
    pub(crate) fn wire_size(bits: u8) -> usize {
        usize::from(bits != 0)
            + usize::from(bits & 1) * 49
            + usize::from(bits >> 1 & 1) * 28
            + usize::from(bits >> 2 & 1) * 11
            + usize::from(bits >> 3 & 1)
            + usize::from(bits >> 6 & 1) * 4
    }
}
#[cfg(not(exact_typography))]
const _: () = assert!(core::mem::size_of::<LayoutOutput>() <= 88);

impl LayoutOutput {
    // Bits 4 and 5 distinguish ordinary sticky boxes, a field at zero top,
    // and a box that also meets the drawn header constraints (LLP 1263.004).
    pub(super) const STICKY: u8 = 1 << 4;
    pub(super) const STICKY_FIELD_TOP: u8 = 1 << 5;
    pub(super) const STICKY_BOX_TOP: u8 = Self::STICKY | Self::STICKY_FIELD_TOP;
    pub(super) const PINNED_BOTTOM: u8 = 1 << 6;
    /// Keep demand changes visible even when the image frame stays the same.
    pub const IMAGE_SIZE: u8 = 1 << 7;

    /// A height change moves the top edge of an absolute box with only a bottom inset.
    #[cfg(exact_native)]
    pub fn pinned_bottom(&self) -> bool {
        self.appearance & Self::PINNED_BOTTOM != 0
    }

    pub(crate) fn wire_size(self) -> usize {
        38 + usize::from(self.precise.is_some()) * 20
            + usize::from(self.has_presentation()) * 5
            + usize::from(self.text.start != Default::default()) * 7
            + usize::from(cfg!(exact_typography)) * 4
            + self.text.face.wire_size(self.text.ink_flags())
    }
    /// The first line's baseline in points as bits, which a host's text style is given.
    #[cfg(exact_typography)]
    pub fn first_line(self) -> u32 {
        self.content_baseline
    }
    /// The clip a host draws a scroll container's children in and its furthest
    /// offsets, from this record and the scroll bounds beside it.
    pub fn scroll_port(self, extended: Option<Extended>) -> ScrollPort {
        let s = extended.and_then(|e| e.scroll()).unwrap_or(ScrollBounds {
            width: self.rect.width,
            height: self.rect.height,
            overflow_width: self.rect.width,
            overflow_height: self.rect.height,
            overflow_bottom: self.rect.height,
            ..ScrollBounds::default()
        });
        let (horizontal_maximum, maximum) = s.travel();
        ScrollPort {
            left: points(s.left),
            top: points(s.top),
            width: points(s.width),
            height: points(s.height),
            horizontal_maximum,
            maximum,
            padding: s.padding.map(points),
        }
    }
    pub(crate) fn has_presentation(self) -> bool {
        self.text != Default::default() || self.relative || self.appearance != 0
    }
    #[inline]
    pub fn sticky_top_edge(self) -> bool {
        self.appearance & Self::STICKY_BOX_TOP == Self::STICKY_BOX_TOP
    }
    #[cfg(exact_native)]
    pub fn sticky_field_top(self) -> bool {
        self.appearance & Self::STICKY_FIELD_TOP != 0
    }
    #[inline]
    pub fn sticky(self) -> bool {
        self.appearance & Self::STICKY_BOX_TOP != 0
    }
}
