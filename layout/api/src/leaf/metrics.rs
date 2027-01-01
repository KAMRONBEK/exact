//! What a leaf answers when it is measured, and how its sizes relate.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LeafSizing {
    #[default]
    Intrinsic,
    /// A block whose content size is `em` multiples of its own font size,
    /// whatever its host reports, and whose automatic inline size in a block
    /// container fills the offer (a determinate progress: 10 by 1).
    Block {
        em: [u8; 2],
    },
    /// A block-level host-measured text leaf: in block flow (or as a layout root)
    /// its automatic inline size fills a definite inline offer and wraps there,
    /// while still answering intrinsic min/max contributions and constrained
    /// widths from the host source.
    BlockText,
    Replaced {
        ratio_from_host: bool,
    },
    /// HTML button sizing uses the anonymous content box and keeps it
    /// monolithic in an enclosing fragmentation context.
    Button,
}

impl LeafSizing {
    pub fn is_replaced(self) -> bool {
        matches!(self, Self::Replaced { .. })
    }

    pub fn ratio_from_host(self) -> bool {
        matches!(
            self,
            Self::Replaced {
                ratio_from_host: true
            }
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeafFailure {
    Unavailable,
    InvalidReply,
    HasChildren,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LeafMetrics {
    pub size: [U; 2],
    pub has_natural_size: bool,
    /// Whether a percentage width resolves against zero in the least contribution (CSS Sizing 3
    /// §5.2.2), as a text field's does.
    pub compresses: bool,
    pub contributions: [MinMaxSizes; 2],
    pub ratio: Option<f64>,
    pub baseline: Option<U>,
    /// The widest line of text, which can exceed the inline size it was given. An answer
    /// read from a memo can have zero: its lines fit, or its style shows none past the box.
    pub widest_line: U,
}

/// A read of immutable, already acquired host data. A changed source is installed
/// through a tree write. A constrained answer must echo each known content size.
pub trait MeasureLeaf {
    /// The sole inline offer, natural block size and unclamped baseline if
    /// these determine every retained answer. Recheck at the given width.
    fn text_offer(&self, _: Option<U>) -> Result<Option<[U; 3]>, LeafFailure> {
        Ok(None)
    }
    /// Whether the source is text that shows past its box, not a control that scrolls it.
    fn text_can_overflow(&self) -> bool {
        false
    }
    /// Unwrapped text width, height and baseline when no minimum is requested.
    fn unwrapped_text(&self) -> Result<Option<[U; 3]>, LeafFailure> {
        Ok(None)
    }
    /// Whether text on one line has the height of `unwrapped_text` at every width that line fits.
    fn is_one_line_wherever_it_fits(&self) -> bool {
        true
    }
    /// The last measured first line from the content top, wherever the box puts its baseline.
    fn first_line(&self) -> i32 {
        0
    }
    /// At a fixed inline size the source has no ratio and both block contributions equal its natural height.
    /// Supplying the returned block size again preserves the size and baseline.
    fn natural_block_is_final(&self) -> bool {
        false
    }
    /// Whether the baseline moves up to the bottom edge of a box too short for it, as a control's
    /// does. A line of text overflows such a box and keeps its baseline.
    fn baseline_stays_in_box(&self) -> bool {
        true
    }
    /// Minimum inline width from which the most recent constrained measurement is guaranteed
    /// width-invariant (e.g. `Some(ZERO)` for `white-space: nowrap|pre`, or an unwrapped line's
    /// intrinsic width), allowing `LeafMemo` to reuse it across wider or equal offers.
    fn width_invariant_from(&self) -> Option<U> {
        None
    }
    /// A kept answer was used at this width without asking the source, so the width that
    /// `text_offer` knows is not the only one.
    fn reused_at(&self, _: U) {}
    /// Whether a line limit or an ellipsis leaves out part of the text in a content box of this size.
    #[cfg(any(not(exact_core_product), exact_geometry_observers))]
    fn cuts_text(&self, _: [U; 2], _block_edges: U, _ellipsis: bool) -> Result<bool, LeafFailure> {
        Ok(false)
    }
    /// A text fitting a border-box minimum needs the resolved block edges even at a fixed
    /// content width. Such a source must return false from `natural_block_is_final`.
    #[cfg(exact_text_fit)]
    fn measure_with_edges(
        &self,
        known: [Option<U>; 2],
        _block_edges: U,
    ) -> Result<LeafMetrics, LeafFailure> {
        self.measure(known)
    }
    /// The size of the content, on each axis the one given if there is one, and its contributions.
    /// A height that is given does not change the block contributions: those are the natural height
    /// at this width, which is kept to answer for other heights.
    fn measure(&self, known: [Option<U>; 2]) -> Result<LeafMetrics, LeafFailure>;
}

impl LeafMetrics {
    pub fn fixed(size: [U; 2]) -> Self {
        Self {
            size,
            has_natural_size: true,
            compresses: false,
            contributions: size.map(MinMaxSizes::fixed),
            ratio: None,
            baseline: None,
            widest_line: ZERO,
        }
    }

    /// Whether an image of this natural size has a ratio, of its own or of its style, and no size.
    pub fn has_only_a_ratio(&self, style: &BoxStyle) -> bool {
        !self.has_natural_size && (self.ratio.is_some() || style.uses_ratio())
    }

    #[cold]
    pub(super) fn compress(&mut self, tree: &dyn LayoutTree, node: NodeKey) {
        let (style, calc) = (tree.style(node), tree.calc_table());
        let width = resolve_length(style.size[0], Some(ZERO), calc);
        let edges = box_edges(style, Some(ZERO), calc);
        if let (true, Ok(Some(width)), Ok([edges, _])) =
            (style.size[0].reads_basis(calc), width, edges)
        {
            let widths = &mut self.contributions[0];
            widths.min_content = style.box_sizing.border_size(width, edges) - edges;
            widths.max_content = widths.max_content.max(widths.min_content);
        }
    }

    /// How far the lines reach across. One within a unit of its offer fits.
    #[inline]
    pub(super) fn reach(&self) -> U {
        let past = self.widest_line > self.size[0] + U::from_raw(1);
        if past {
            self.widest_line
        } else {
            self.size[0]
        }
    }

    /// Whether lines reach past the box.
    #[inline]
    pub(super) fn overflows(&self) -> bool {
        self.reach() > self.size[0] || self.contributions[1].max_content > self.size[1]
    }

    pub(super) fn cacheable(&self, width: Option<U>) -> bool {
        self.ratio.is_none()
            && self.has_natural_size
            && self.contributions[1].min_content == self.contributions[1].max_content
            && (width.is_some() || self.size[0] == self.contributions[0].max_content)
    }

    pub(crate) fn valid(&self, known: [Option<U>; 2]) -> bool {
        self.ratio.is_none_or(|r| r.is_finite() && r > 0.)
            && (0..2).all(|a| {
                let pair = self.contributions[a];
                self.size[a] >= ZERO
                    && known[a].is_none_or(|v| v == self.size[a])
                    && pair.min_content >= ZERO
                    && pair.min_content <= pair.max_content
            })
    }
}

pub(super) fn ratio_components(ratio: f64, size: [U; 2]) -> Option<[U; 2]> {
    let [inline, block] = size;
    (inline > ZERO && block > ZERO && ratio == inline.to_f64() / block.to_f64()).then_some(size)
}

pub(super) fn transfer_natural(
    ratio: f64,
    components: Option<[U; 2]>,
    axis: usize,
    from: U,
) -> Result<U, UnitDiagnostic> {
    if let Some(parts) = components {
        let [num, den] = [parts[1 - axis].raw(), parts[axis].raw()].map(i64::from);
        return Ok(mul_div(from, num, den, Rounding::Trunc).0);
    }
    let from = from.to_f64();
    let scaled = if axis == 0 {
        from / ratio
    } else {
        from * ratio
    };
    U::saturating_from_f64(scaled, Rounding::Trunc)
}

/// Deterministic fixed metrics, optionally related by a natural content-box ratio.
impl MeasureLeaf for LeafMetrics {
    fn measure(&self, known: [Option<U>; 2]) -> Result<LeafMetrics, LeafFailure> {
        let mut answer = *self;
        if !self.valid([None; 2]) {
            return Err(LeafFailure::InvalidReply);
        }
        for axis in 0..2 {
            if let Some(v) = known[axis] {
                answer.size[axis] = v;
                if let Some(ratio) = self.ratio.filter(|_| known[1 - axis].is_none()) {
                    answer.size[1 - axis] =
                        transfer_natural(ratio, ratio_components(ratio, self.size), axis, v)
                            .map_err(|_| LeafFailure::InvalidReply)?;
                    answer.contributions[1 - axis] = MinMaxSizes::fixed(answer.size[1 - axis]);
                }
            }
        }
        Ok(answer)
    }
}
