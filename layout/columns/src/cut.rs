//! One column of a multi-column flow, cut from the unbroken column content
//! (CSS Fragmentation 3 §§3–4). The content is laid out once at the column
//! width; a column is the band of it from the previous break to the break
//! this module chooses. A box the band cuts is a piece: it keeps the part of
//! its border box inside the band, fills to the column's end when it
//! continues, and its block-start and block-end decorations stay with its
//! first and last pieces (`box-decoration-break: slice`).
mod constrained;
mod edges;
use super::RowKind;
use constrained::Band;
pub(super) use constrained::ConstrainedBlock;
mod margins;
mod paragraph;
mod pieces;
mod resume;
mod scope;
pub(super) use edges::edge_break;
use margins::following_margin;
pub(super) use margins::inset_overhang;
pub(super) use scope::parallel_row;
pub(super) mod leading;
use exact_layout::*;
use exact_layout_block::{is_inline, lines as line_output, positioned, sides};

type U = LayoutUnit;
const Z: U = U::ZERO;

/// The last slice of a positive extent divided into equal columns.
/// An exact multiple ends with a full column.
fn last_slice(size: U, limit: U) -> U {
    U::from_raw((size.raw() - 1) % limit.raw() + 1)
}

fn point(x: U, y: U) -> LayoutPoint {
    LayoutPoint { x, y }
}

/// Break appeal, best last: a column breaks at the latest possible point of
/// the best appeal whose content before it fits.
const LAST_RESORT: u8 = 0;
const VIOLATES_AVOID_AND_WIDOWS: u8 = 1;
const VIOLATES_AVOID: u8 = 2;
const VIOLATES_LINES: u8 = 3;
const PERFECT: u8 = 4;

/// Where a column resumes: its ordinal, the block offset in the unbroken
/// content where it starts, and the next ordinal of each box the previous
/// break cut. The default is the first column.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resume {
    column: u32,
    /// Height used by the row's constrained block or by the continuing
    /// top-level containing block with a definite height.
    used: U,
    start: U,
    after: Option<Break>,
    open: Vec<OpenBox>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct OpenBox {
    node: NodeKey,
    index: u32,
    end: BlockEnd,
    /// Minimum block size from borders and padding still owed by later pieces.
    remaining_edges: U,
    /// Space left under an automatic block's resolved maximum border height.
    remaining_max: Option<U>,
}

/// A negative margin can leave a piece with no height even when it
/// still has in-flow content. Remember what remains across the break.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BlockEnd {
    /// The block can continue from its leading margin or through its content.
    InFlow = 0,
    /// The end decoration travels with the trailing out-of-flow children.
    Deferred = 1,
    /// Only out-of-flow children remain. The previous piece kept the end.
    Placed = 2,
    /// The break leaves a definite height to divide. Later siblings
    /// can overflow the remaining height of this containing block.
    Following = 3,
}

/// A forced break before trailing floats or static positions belongs to
/// the inner block if a sibling follows it inside an unfinished ancestor.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TailPath {
    Enclosed,
    BeforeSibling,
    Overflowing,
}

fn definite_container(style: &BoxStyle) -> bool {
    style.position == Position::Relative
        && style.float == FloatSide::None
        && !style.size[1].is_auto()
}

pub(super) fn box_parent(tree: &dyn LayoutTree, node: NodeKey) -> Option<NodeKey> {
    let mut parent = tree.parent(node)?;
    while tree.style(parent).display == Display::Contents {
        parent = tree.parent(parent)?;
    }
    Some(parent)
}

fn last_box_child(tree: &dyn LayoutTree, node: NodeKey) -> Option<NodeKey> {
    last_matching_child(tree, node, |_| true)
}

fn last_matching_child(
    tree: &dyn LayoutTree,
    node: NodeKey,
    accepts: impl Fn(&BoxStyle) -> bool,
) -> Option<NodeKey> {
    for &key in tree.children(node).iter().rev() {
        let style = tree.style(key);
        match style.display {
            Display::None => continue,
            Display::Contents => {
                let mut children = BoxChildren::measured(node);
                return std::iter::from_fn(|| children.step(tree))
                    .flatten()
                    .filter(|&n| accepts(tree.style(n)))
                    .last();
            }
            _ if accepts(style) => return Some(key),
            _ => {}
        }
    }
    None
}

pub(super) fn automatic_max(
    ctx: &StepContext<'_>,
    frag: &Fragment,
) -> Result<Option<U>, LayoutRefusal> {
    let style = ctx.tree.style(frag.node);
    if !style.size[1].is_auto() || style.max_size[1].is_auto() {
        return Ok(None);
    }
    let edges = frag.padding.top + frag.padding.bottom + frag.border.top + frag.border.bottom;
    let basis = ctx.arena.space(frag.key.0).percent_basis[1];
    let maximum = resolve_length(style.max_size[1], basis, ctx.tree.calc_table())?;
    Ok(maximum.map(|v| {
        style
            .specified_border_size(v, 1, edges)
            .max(frag.size.height)
    }))
}

/// A break's identity, which its position alone does not give when boxes
/// have no block size: the box it is inside, the index of the child (or
/// line) after it, `u32::MAX` for a division of the box's own block size,
/// and whether the break is forced. A forced division leaves trailing
/// floats, static positions and any unfinished end edge in the next piece.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Break {
    pub owner: NodeKey,
    pub ordinal: u32,
    pub forced: bool,
}

/// A sibling break separates boxes in tree order, including floats.
/// Negative margins can put their border edges in the opposite order.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Boundary {
    Before(usize),
    Inside(usize),
}

impl Boundary {
    fn start(self) -> usize {
        match self {
            Self::Before(i) | Self::Inside(i) => i,
        }
    }
    fn end(self) -> usize {
        match self {
            Self::Before(i) => i,
            Self::Inside(i) => i + 1,
        }
    }
}

fn ends_block(ctx: &StepContext<'_>, frag: &Fragment, i: usize) -> bool {
    resume::last_in_flow_box(ctx, frag, i) && !edges::absolute_tail(ctx, frag.node)
}

#[derive(Clone, Copy, Debug)]
struct WholeEnd {
    bottom: U,
    /// A negative margin trapped by end padding shortens the first piece.
    holds_margin: bool,
}

#[derive(Clone, Copy, Debug)]
struct Candidate {
    /// The final whole child's end limits the shortage before the end decoration.
    whole_end: Option<WholeEnd>,
    /// Where the next column starts.
    pos: U,
    /// Where the content before the break ends.
    fit: U,
    appeal: u8,
    forced: bool,
    at: Break,
}

/// One column cut from unbroken content: its pieces at offsets from the
/// column's top, its used block size and where the next column resumes.
pub struct Column {
    pub children: Vec<PlacedChild>,
    pub next: Option<Resume>,
    /// The growth needed for the next break of equal or better appeal,
    /// or for a trailing edge that must stay with its contents.
    pub shortage: Option<U>,
    /// Balancing grows past an avoid violation or an edge that does
    /// not fit the column, even when the row has enough columns.
    pub violates: bool,
    /// The farthest point of the unbroken content the cut read: the column
    /// end or the last break point it weighed.
    pub reach: U,
    /// Only out-of-flow children remain in the last top-level block.
    pub(super) tail_only: bool,
    /// A gap after a divided leaf or before a partial end decoration
    /// changes how much of the maximum the next column can use.
    pub(super) capped_gap: bool,
    /// Pieces this column inserted, released by `release` once the caller
    /// holds what it placed.
    inserted: Vec<FragmentId>,
}

impl Column {
    /// After a maximum is spent, a soft break leaves the bottom edge
    /// in its earlier column. A forced break starts another run.
    pub(crate) fn holds_end(&self, from: &Resume, node: NodeKey) -> bool {
        from.forced_end(node) != Some(BlockEnd::Placed)
            && (from.forced() || !from.maximum_exhausted(node))
            && self.next.as_ref().is_none_or(|next| {
                next.open
                    .iter()
                    .all(|b| b.node != node || b.end == BlockEnd::Placed)
            })
    }

    pub fn release(self, arena: &FragmentArena) {
        for id in self.inserted {
            arena.release(id);
        }
    }
}

/// The deepest box nesting a cut visits; deeper content is refused by
/// name, so no tree, however deep, exhausts the native stack.
pub const MAX_DEPTH: u32 = 64;

/// The last top-level box between spanners, including floats. An earlier
/// box can still need its unbroken edge to position the following sibling.
#[derive(Clone, Copy)]
struct RowEnd {
    last: Option<NodeKey>,
    kind: RowKind,
    /// Earlier pieces count toward this block’s height, including
    /// the space left before a child that moved whole.
    split: bool,
    /// A lifted block can leave only its end decoration for the next column.
    separate_end: bool,
}

impl RowEnd {
    fn can_defer_edge(self, node: NodeKey) -> bool {
        self.separate_end && self.last == Some(node)
    }

    fn uses_remaining_height(self, node: NodeKey, kind: BlockEnd) -> bool {
        kind == BlockEnd::Following
            || kind == BlockEnd::InFlow && self.split && self.last == Some(node)
    }
}

#[derive(Clone, Copy)]
struct FloatEdge {
    ordinal: u32,
    top: U,
    end: U,
}

#[derive(Clone, Copy)]
struct Previous {
    id: FragmentId,
    top: U,
    /// Overflow or a break inside a sibling can change the edge that
    /// must fit. After a forced break before a float, this edge still
    /// belongs to the preceding in-flow block.
    fit: U,
    holds_content: bool,
}

/// End edges of enclosing blocks up to the first gap, excluding the
/// block being scanned. A negative margin can overlap those edges.
#[derive(Clone, Copy, Default)]
struct EnclosingEnd {
    decoration: U,
    height: U,
    capped: bool,
    clamped: bool,
    shared_margin: bool,
}

impl EnclosingEnd {
    fn include(
        self,
        ctx: &StepContext<'_>,
        parent: &Fragment,
        last: &PlacedChild,
        child: &Fragment,
        end: Option<edges::AttachedEnd>,
    ) -> Result<Self, LayoutRefusal> {
        let own = parent.padding.bottom + parent.border.bottom;
        let gap = parent.size.height - own - bottom(child, last.offset.y);
        let strut = child.end_margin_strut;
        let maximum = automatic_max(ctx, parent)?;
        // A descendant's margin can reach the padding through an
        // automatic block. A maximum can truncate that margin.
        let shared = if own > Z && strut != MarginStrut::default() {
            let margin =
                margins::with_end_strut(margins::end_margin(ctx, parent, child.node)?, child);
            let bounded = maximum == Some(parent.size.height)
                && parent.size.height > own + parent.padding.top + parent.border.top;
            margin != Z && (gap == margin || bounded)
        } else {
            false
        };
        let touches = match end {
            Some(edge) => edge.space <= own + strut.positive,
            None => gap < Z && shared && ctx.tree.style(parent.node).size[1].is_auto(),
        };
        if !touches {
            return Ok(Self::default());
        }
        // A collapsed margin can leave only the border and padding
        // even though the last child has a positive height.
        let lifted = gap != Z || strut.negative < Z || end.is_some_and(|e| e.space < own);
        let clamped = lifted && margins::collapsed_to_edges(ctx, parent)?;
        Ok(Self {
            decoration: self.decoration + own,
            height: self.height.max(parent.size.height),
            capped: self.capped || maximum.is_some(),
            clamped: self.clamped || clamped,
            shared_margin: self.shared_margin || shared,
        })
    }
}

#[derive(Clone, Copy)]
struct Attached {
    start: U,
    end: U,
    ancestors: EnclosingEnd,
}

struct Sibling {
    index: usize,
    parent_top: U,
    fragment: FragmentId,
    top: U,
    limit: U,
    preceding_float: Option<FloatEdge>,
    last_in_flow: bool,
    outer: EnclosingEnd,
}

enum PreviousPiece {
    Full,
    Lifted { end: U, edges: U },
    Leaf { end: U, below_limit: bool },
}

struct CappedEnd {
    previous: PreviousPiece,
    decorated: U,
    limit: U,
}

struct Cutter<'a, 'b> {
    ctx: &'a StepContext<'b>,
    depth: u32,
    used: U,
    start: U,
    end: U,
    /// Whether another column stands before this one.
    later: bool,
    candidates: Vec<Candidate>,
    /// The forced break on the last in-flow path can carry end padding
    /// through enclosing blocks. Floats preserve it. The next in-flow
    /// sibling consumes it even if that sibling leaves the offset unchanged.
    pending_tail: Option<usize>,
    band: Option<Band>,
    done: bool,
    tallest: U,
    /// The equal share and the available height while finding the balancing floor.
    balance_limits: Option<(U, U)>,
    capped_ends: Vec<CappedEnd>,
    whole_floor: Option<margins::WholeFloor>,
    /// The last block's fit in unbroken coordinates. The scan records
    /// it once for the sibling and row checks in `fit_end`.
    resumed_end: Option<U>,
    required_growth: Option<U>,
    /// A break below a float can free space for this block's end edge.
    /// Ancestors can still need a taller column for their own edges.
    cleared_block: Option<NodeKey>,
    /// The current run can start above or below the row's origin.
    run_start: U,
    /// An empty run can end at its own starting position.
    after_forced: bool,
    /// Whether the content holds a nested multi-column container.
    nested: bool,
    /// The break this column starts after, and whether the scan has passed
    /// it: a later break at the column's start is one only when a box lies
    /// between the two.
    after: Option<Break>,
    started: bool,
    /// An empty continuation shares its break with the next in-flow sibling.
    resume_tail: bool,
    open: &'a [OpenBox],
    /// The content's top-level children this cut may take: the run between
    /// two column spanners.
    segment: std::ops::Range<usize>,
    row: RowEnd,
}

fn refuse(reason: &'static str) -> LayoutRefusal {
    LayoutRefusal::UnsupportedFragmentation(reason)
}

fn inner_flow(tree: &dyn LayoutTree, node: NodeKey) -> bool {
    tree.style(node).establishes_columns()
        && (!tree.children(node).is_empty() || !tree.text(node).is_empty())
}

/// A box no break enters: it moves whole to the next column, and overflows
/// one it is taller than.
pub(crate) fn monolithic(tree: &dyn LayoutTree, node: NodeKey) -> bool {
    let style = tree.style(node);
    style.leaf_sizing == LeafSizing::Button
        || style.size_containment().is_some()
        || style.is_scroll_container()
        || style.leaf_sizing.is_replaced()
        || tree.has_measured_leaf(node)
        || !matches!(
            style.display,
            Display::Block | Display::Flex | Display::Grid
        )
        || inner_flow(tree, node)
}

fn bottom(frag: &Fragment, top: U) -> U {
    top + frag.size.height
}

/// The index to start visiting a box's children from for a band starting
/// at `y`. A forced break keeps the following margin, which can lift the
/// entire next child above `y`. Its ordinal still belongs to this band.
fn first_reaching(
    ctx: &StepContext<'_>,
    frag: &Fragment,
    top: U,
    y: U,
    after: Option<Boundary>,
) -> usize {
    let limit = after.map_or(frag.children.len(), Boundary::start);
    frag.children
        .iter()
        .take(limit)
        .position(|c| bottom(&ctx.arena.borrow(c.fragment), top + c.offset.y) >= y)
        .unwrap_or(limit)
}

impl<'a, 'b> Cutter<'a, 'b> {
    /// A forced break before a float can keep the block's end here
    /// when the maximum leaves room for the preceding content. An
    /// oversized whole child can fill the column and still overflow it.
    fn float_fits_maximum(
        &self,
        parent: &Fragment,
        previous: FragmentId,
        fit: U,
    ) -> Result<bool, LayoutRefusal> {
        let style = self.ctx.tree.style(parent.node);
        // The previous column already consumed this forced break.
        // Exhausting the maximum must not create another sibling break.
        if self
            .after
            .is_some_and(|at| at.owner == parent.node && at.leaves_tail())
        {
            return Ok(true);
        }
        if style.max_size[1].is_auto() || !style.size[1].is_auto() || fit > self.end {
            return Ok(false);
        }
        let child = self.ctx.arena.borrow(previous);
        if child.size.height > self.end - self.start
            && edges::indivisible_contents(self.ctx, &child)
        {
            return Ok(false);
        }
        if edges::before_float(self.ctx, &child, None) > child.size.height {
            return Ok(true);
        }
        let maximum = automatic_max(self.ctx, parent)?;
        let open = self.open.iter().find(|b| b.node == parent.node);
        // A definite containing block can continue beside the float
        // after its capped child has finished.
        let enclosed = open.is_none()
            && box_parent(self.ctx.tree, parent.node)
                .is_some_and(|n| definite_container(self.ctx.tree.style(n)));
        Ok((enclosed || maximum.is_none_or(|m| m > parent.size.height))
            && open.is_none_or(|b| b.remaining_max.is_none_or(|m| m >= fit - self.start)))
    }

    fn new(
        ctx: &'a StepContext<'b>,
        content: &Fragment,
        segment: std::ops::Range<usize>,
        (start, end): (U, U),
        resume: Option<&'a Resume>,
    ) -> Self {
        let after = resume.and_then(|r| r.after);
        let cap = resume.map_or(0, |_| segment.len().min(128));
        let last = segment
            .clone()
            .next_back()
            .and_then(|i| content.children.get(i))
            .map(|c| ctx.arena.borrow(c.fragment));
        let row = RowEnd {
            last: last.as_ref().map(|f| f.node),
            kind: RowKind::new(
                ctx.tree.style(ctx.node),
                segment.end < content.children.len(),
            ),
            split: resume
                .zip(last.as_ref())
                .is_some_and(|(r, f)| r.divides_last(ctx, f, end - start)),
            separate_end: false,
        };
        Self {
            depth: 0,
            used: resume.map_or(Z, |r| r.used),
            candidates: Vec::with_capacity(cap),
            pending_tail: None,
            band: None,
            segment,
            row,
            ctx,
            start,
            end,
            later: start > Z || resume.is_some_and(|r| r.column > 0),
            done: false,
            tallest: Z,
            balance_limits: None,
            capped_ends: Vec::new(),
            whole_floor: None,
            resumed_end: None,
            required_growth: None,
            cleared_block: None,
            run_start: start,
            after_forced: false,
            nested: false,
            after,
            started: after.is_none(),
            resume_tail: false,
            open: resume.map_or(&[], |r| &r.open),
        }
    }

    fn push(&mut self, candidate: Candidate, holds_content: bool) {
        if self.done {
            return;
        }
        if Some(candidate.at) == self.after
            && (candidate.pos == self.start || candidate.at.leaves_tail())
        {
            self.started = true;
            return;
        }
        // A block can divide again before the scan leaves it. Earlier
        // siblings cannot supply another break, even if their edges are lower.
        if !self.started && self.after != Some(candidate.at) {
            return;
        }
        // The boundary the column resumes after is spent: its other break
        // point, past a forced break's kept margin, is a last resort, taken
        // only when the box after the margin does not fit.
        let mut candidate = candidate;
        if self.after.is_some_and(|after| {
            (after.owner, after.ordinal) == (candidate.at.owner, candidate.at.ordinal)
                && after.ordinal != u32::MAX
        }) {
            candidate.appeal = LAST_RESORT;
        }
        // A forced break can resume above the previous origin. Its ordinal
        // must still advance past at least one box.
        let advances =
            self.started && holds_content && (candidate.forced || candidate.pos == self.start);
        if candidate.pos <= self.start && !advances {
            return;
        }
        // When a block divides at the column end, a later sibling
        // lifted above that end cannot displace the block's continuation.
        // Keep the first point that does not fit for the shortage.
        if candidate.fit > self.end
            && (candidate.appeal == PERFECT
                || self
                    .candidates
                    .last()
                    .is_some_and(|b| b.at.ordinal == u32::MAX && b.fit >= self.end))
        {
            self.done = true;
        }
        self.pending_tail = candidate.at.leaves_tail().then_some(self.candidates.len());
        self.candidates.push(candidate);
    }

    /// Return `Ok(false)` for positioned boxes the column solver places separately.
    fn check(&self, node: NodeKey, parent: &Fragment) -> Result<bool, LayoutRefusal> {
        let style = self.ctx.tree.style(node);
        let top_level = parent.node == self.ctx.node;
        super::scope::fragment_child(self.ctx.tree, self.ctx.node, node, parent.node)?;
        if positioned(style) {
            if !top_level {
                let tree = self.ctx.tree;
                let direct = box_parent(tree, parent.node) == Some(self.ctx.node)
                    && super::positioned_flow::can_place(
                        tree.style(parent.node),
                        tree.style(self.ctx.node),
                    );
                let indefinite_item = tree.style(parent.node).display != Display::Block
                    && !(matches!(style.inset[0], LengthValue::Px(_))
                        && matches!(style.inset[3], LengthValue::Px(_)));
                if !direct
                    || indefinite_item
                    || ((!tree.text(node).is_empty() || !tree.children(node).is_empty())
                        && !(parent.overflow.y + parent.overflow.height <= parent.size.height
                            && style.position == Position::Absolute
                            && matches!(style.inset[0], LengthValue::Px(_))
                            && matches!(style.inset[3], LengthValue::Px(_))
                            && style.size.iter().all(|s| matches!(s, LengthValue::Px(_)))))
                    || style.size.iter().any(|s| s.is_percentage())
                    || (style.inset[0] == LengthValue::Auto
                        && style.inset[2] == LengthValue::Auto
                        && !matches!(style.margin[0], LengthValue::Auto | LengthValue::Px(0.)))
                {
                    return Err(refuse("positioned subtree in fragmented flow"));
                }
            }
            return Ok(false);
        }
        if style.position == Position::Relative
            && style.inset.iter().any(|inset| *inset != LengthValue::Auto)
        {
            return Err(refuse("relative positioning across columns"));
        }
        if style.column_style().spans_all && !top_level {
            return Err(refuse("column spanner inside a child"));
        }
        Ok(true)
    }

    fn push_division(&mut self, node: NodeKey, pos: U, avoid: bool) {
        self.push_division_with_fit(node, pos, pos, avoid);
    }

    fn push_division_with_fit(&mut self, node: NodeKey, pos: U, fit: U, avoid: bool) {
        let avoid = avoid || self.ctx.tree.style(node).column_style().avoid_inside;
        self.push(
            Candidate {
                whole_end: None,
                pos,
                fit,
                appeal: if avoid { VIOLATES_AVOID } else { PERFECT },
                forced: false,
                at: Break {
                    owner: node,
                    ordinal: u32::MAX,
                    forced: false,
                },
            },
            false,
        );
    }

    /// A grid container with items side by side divides at the column end
    /// when every item the end crosses is an empty box that divides there
    /// too; otherwise it moves whole, as a flex row does.
    fn slice_parallel(&mut self, frag: &Fragment, top: U, avoid: bool) {
        let ctx = self.ctx;
        let floor = (top + frag.border.top + frag.padding.top).max(self.start);
        let ceiling = bottom(frag, top) - frag.border.bottom - frag.padding.bottom;
        if !(floor < self.end && self.end < ceiling) {
            return;
        }
        let divides = frag.children.iter().all(|c| {
            let item = ctx.arena.borrow(c.fragment);
            let item_top = top + c.offset.y;
            let crossed = item_top < self.end && self.end < bottom(&item, item_top);
            !crossed
                || (positioned(ctx.tree.style(item.node))
                    && super::positioned_flow::aligned_leaf(ctx, &item).is_some())
                || (item.children.is_empty()
                    && item.lines.is_none()
                    && !monolithic(ctx.tree, item.node)
                    && !ctx.tree.style(item.node).column_style().avoid_inside)
        });
        if divides {
            self.push_division(frag.node, self.end, avoid);
        }
    }

    /// Gathers the break points of a box at `top` in document order, until
    /// the first whose content does not fit. During balancing, `attached`
    /// carries the enclosing block's start and end lengths that stay with
    /// this box. `None` disables that accounting. `tail` tracks which
    /// enclosing blocks must fit to break before out-of-flow children.
    /// `limit` is the earliest end allowed by their remaining maxima.
    fn scan(
        &mut self,
        frag: &Fragment,
        top: U,
        avoid: bool,
        attached: Option<&Attached>,
        tail: TailPath,
        limit: U,
    ) -> Result<(), LayoutRefusal> {
        if self.depth >= MAX_DEPTH {
            return Err(refuse("boxes nested deeper than a cut visits"));
        }
        self.depth += 1;
        let result = self.scan_box(frag, top, avoid, attached, tail, limit);
        self.depth -= 1;
        result
    }

    fn first_box(&mut self, child: &Fragment, index: usize, top: U, child_top: U) {
        if index == 0 && child.self_collapsing {
            self.tallest = self.tallest.max(child_top - top);
        }
        if self.after.is_some() || child_top <= top || child.lines.is_some() {
            return;
        }
        let initial = index == 0 && child.children.is_empty() && child.out_of_flow.is_empty();
        let empty = self.segment.start == 0 && child.size.height == Z && self.row.kind.balances();
        if !(initial || empty) || !monolithic(self.ctx.tree, child.node) {
            return;
        }
        // Under a cap smaller than the leading margin and the first
        // indivisible box, the margin can end a column of its own.
        let end = bottom(child, child_top);
        self.tallest = self.tallest.max(end - top);
        if end > self.end {
            self.push(
                Candidate {
                    whole_end: None,
                    pos: child_top,
                    fit: top,
                    appeal: PERFECT,
                    forced: false,
                    at: Break {
                        owner: self.ctx.node,
                        ordinal: index as u32,
                        forced: false,
                    },
                },
                false,
            );
        }
    }

    fn scan_box(
        &mut self,
        frag: &Fragment,
        top: U,
        avoid: bool,
        attached: Option<&Attached>,
        tail: TailPath,
        mut limit: U,
    ) -> Result<(), LayoutRefusal> {
        let ctx = self.ctx;
        if let Some(lines) = frag.lines {
            return self.scan_lines(frag, lines, top, avoid);
        }
        if self.end != U::MAX
            && frag.node != ctx.node
            && !ctx.tree.style(frag.node).max_size[1].is_auto()
        {
            let maximum = match self.open.iter().find(|b| b.node == frag.node) {
                Some(open) => open.remaining_max,
                None => automatic_max(ctx, frag)?,
            };
            if let Some(maximum) = maximum {
                limit = limit.min(top.max(self.start) + maximum);
            }
        }
        if frag.children.is_empty() {
            // An empty content box has no break between its two decorated edges.
            let edges =
                frag.border.top + frag.padding.top + frag.padding.bottom + frag.border.bottom;
            if frag.size.height == edges {
                self.tallest = self.tallest.max(edges);
            }
        }
        // A sliced block keeps its entire start edge on its first piece.
        if frag.node != ctx.node && attached.is_some() {
            self.tallest = self.tallest.max(frag.padding.top + frag.border.top);
        }
        self.before_first_child(frag.node);
        let boundary = self.after.and_then(|at| at.boundary(ctx, frag));
        let moved = self.after.and_then(|at| at.moved_child(ctx, frag));
        let reaching = first_reaching(ctx, frag, top, self.start, boundary);
        let start = if self.started { 0 } else { reaching };
        let mut content_end = U::MIN;
        let mut previous = None;
        let mut preceding_float = None;
        let attached = attached.filter(|_| {
            frag.node == ctx.node || ctx.tree.style(frag.node).display == Display::Block
        });
        let last = if attached.is_some() && frag.node != ctx.node {
            edges::attached_end(ctx, frag)?
        } else {
            None
        };
        // If all the content ends above the column, the remaining piece
        // includes the end decoration but none of the lifted boxes.
        if let Some(outer) = attached {
            if last.is_some_and(|edge| {
                let c = frag.children.get(edge.index).unwrap();
                edge.index <= reaching
                    && bottom(&ctx.arena.borrow(c.fragment), top + c.offset.y) <= self.start
            }) {
                self.tallest = self
                    .tallest
                    .max(frag.padding.bottom + frag.border.bottom)
                    .max(outer.start + frag.size.height + outer.end);
            }
        }
        let last_flow = if frag.node == ctx.node
            || tail == TailPath::BeforeSibling && self.balance_limits.is_none()
        {
            None
        } else {
            edges::last_in_flow_index(ctx, frag)
        };
        for (index, c) in frag.children.iter().enumerate().skip(start) {
            if frag.node == ctx.node && !self.segment.contains(&index) {
                continue;
            }
            let child = ctx.arena.borrow(c.fragment);
            if !self.check(child.node, frag)? {
                continue;
            }
            let resumes = boundary == Some(Boundary::Before(index));
            self.started |= resumes;
            let style = ctx.tree.style(child.node);
            let mut child_top = top + c.offset.y;
            if moved == Some(index) {
                child_top = child_top.max(self.start);
            }
            let child_bottom = bottom(&child, child_top);
            // A float is beside the flow: the only break point between it
            // and the sibling before it is a forced one.
            let float = style.float != FloatSide::None;
            if frag.node == ctx.node && !float && previous.is_none() {
                self.first_box(&child, index, top, child_top);
            }
            let enclosing = attached.filter(|_| !float);
            let keeps_edges = enclosing.is_some() && style.size_containment().is_some();
            let next = Sibling {
                index,
                parent_top: top,
                fragment: c.fragment,
                top: child_top,
                limit,
                preceding_float,
                last_in_flow: last_flow == Some(index),
                outer: enclosing.map_or_else(EnclosingEnd::default, |e| e.ancestors),
            };
            preceding_float = float.then_some(FloatEdge {
                ordinal: index as u32,
                top: child_top,
                end: child_bottom,
            });
            let mut leading = (child_top - self.run_start).min(Z);
            let mut overlap = None;
            self.resume_tail |= resumes && self.after.is_some_and(|b| b.forced);
            if !float && std::mem::take(&mut self.resume_tail) {
                self.after_forced_break(frag, &next, avoid)?;
            } else if let Some(previous) = previous {
                (leading, overlap) =
                    self.between_siblings(frag, previous, &next, avoid, attached.is_some())?;
            }
            if self.done {
                return Ok(());
            }
            content_end = content_end.max(child_bottom);
            let parallel = self.check_child(frag, &child, previous, &next, avoid)?;
            if self.done {
                return Ok(());
            }
            // Slicing keeps the enclosing block's edges with its first and last
            // pieces (CSS Fragmentation 3 §5.4).
            let final_edge = last.filter(|edge| edge.index == index);
            let ancestors = match enclosing {
                Some(outer) if last_flow == Some(index) => {
                    outer.ancestors.include(ctx, frag, c, &child, final_edge)?
                }
                _ => EnclosingEnd::default(),
            };
            let kept = enclosing.map(|outer| {
                let lead = if previous.is_none() {
                    outer.start + c.offset.y
                } else {
                    leading
                };
                let trail = final_edge.map_or(Z, |edge| {
                    self.attached_space(frag, top, c, edge, [lead, outer.end], overlap)
                });
                // A lifted block can leave its end decoration in a
                // separate column. Pass the deduction down to cancel
                // that edge when its last child sets the height floor.
                let detached = self.lifted_decoration(frag.node, previous, c, child_top);
                Attached {
                    start: lead,
                    end: trail - detached,
                    ancestors,
                }
            });
            if parallel || monolithic(ctx.tree, child.node) {
                let (lead, trail) = kept
                    .filter(|_| keeps_edges)
                    .map_or((Z, Z), |e| (e.start, e.end));
                // A capped block can end inside the last child. With
                // no gap after a forced break the edge still needs room.
                let forced_end = overlap.is_some()
                    && lead <= Z
                    && self.row.last == Some(frag.node)
                    && ends_block(ctx, frag, index)
                    && !ctx.tree.style(frag.node).max_size[1].is_auto();
                if keeps_edges && (final_edge.is_some() || forced_end) {
                    self.tallest = self.tallest.max(frag.padding.bottom + frag.border.bottom);
                }
                // When the capped block fits, its first child can overflow it.
                // A negative margin still lifts the child above the column start.
                let overflow = keeps_edges
                    && index == 0
                    && self.row.last == Some(frag.node)
                    && margins::overflowing_child_offset(ctx, frag, &child).is_some();
                let lead = if lead > Z && (lead + trail <= Z || overflow) {
                    Z
                } else {
                    lead
                };
                if index >= reaching || keeps_edges {
                    self.tallest = self.tallest.max(lead + child.size.height + trail.max(Z));
                }
            } else if child_bottom > self.start
                || (self.started && !child.children.is_empty())
                || boundary == Some(Boundary::Inside(index))
                || (kept.is_some()
                    && child_top + child.overflow.y + child.overflow.height > self.start)
            {
                // Balancing takes a box that avoids breaks inside for one
                // that has none.
                if style.column_style().avoid_inside {
                    self.tallest = self.tallest.max(child.size.height);
                }
                let avoid = avoid || style.column_style().avoid_inside;
                let path =
                    if tail == TailPath::BeforeSibling || last_flow.is_some_and(|i| index < i) {
                        TailPath::BeforeSibling
                    } else if tail == TailPath::Enclosed
                        && self.can_break_in_child(frag, top, &child, child_top)
                    {
                        TailPath::Enclosed
                    } else {
                        TailPath::Overflowing
                    };
                // A float's parallel flow cannot consume a sibling break.
                let pending_tail = self.pending_tail.take_if(|_| float);
                let resume_tail = float && std::mem::take(&mut self.resume_tail);
                self.scan(&child, child_top, avoid, kept.as_ref(), path, limit)?;
                if float {
                    self.pending_tail = pending_tail;
                    self.resume_tail = resume_tail;
                }
                if self.done {
                    if !float {
                        self.share_static_break(
                            frag,
                            top,
                            index,
                            child.end_margin_strut,
                            child_bottom,
                        )?;
                    }
                    return Ok(());
                }
            }
            if !float {
                if let Some(at) = self
                    .after
                    .filter(|at| at.owner == child.node && at.ordinal == u32::MAX)
                {
                    self.started = true;
                    self.resume_tail =
                        at.forced && !self.open.iter().any(|b| b.end == BlockEnd::Deferred);
                }
                // The remaining height separates the nested break from
                // the sibling that follows this containing block.
                if self.resume_tail
                    && frag.node == ctx.node
                    && self
                        .open
                        .last()
                        .is_some_and(|b| b.node == child.node && b.end == BlockEnd::Following)
                {
                    self.resume_tail = false;
                }
                previous = Some(Previous {
                    id: c.fragment,
                    top: child_top,
                    fit: self.fit_end(&child, child_top),
                    holds_content: self.started,
                });
            } else if let Some(p) = &mut previous {
                // A forced break before the float is offered once; the next
                // boundary is after the float.
                if edge_break(ctx, p.id, 1) == ColumnBreak::Force {
                    p.id = c.fragment;
                    p.top = child_top;
                    p.holds_content = self.started;
                }
            }
        }
        if let Some(previous) = previous {
            self.trailing_break(frag, top, previous, tail != TailPath::Overflowing, limit)?;
            content_end =
                self.end_at_margin(frag, top, previous, content_end, attached.is_some())?;
        }
        self.block_end(frag, top, content_end, avoid)
    }
}

/// Raise the initial share to fit the tallest line or monolithic box
/// with the edges and margins that stay on its piece. The cutter cannot
/// balance through a nested multi-column container.
pub fn balance_floor(
    ctx: &StepContext<'_>,
    content: &Fragment,
    segment: std::ops::Range<usize>,
    row_start: U,
    share: U,
    maximum: U,
) -> Result<U, LayoutRefusal> {
    let mut cutter = Cutter::new(ctx, content, segment, (row_start, U::MAX), None);
    cutter.tallest = share;
    cutter.balance_limits = Some((share, maximum));
    cutter.scan(
        content,
        Z,
        false,
        Some(&Attached {
            start: Z - row_start,
            end: Z,
            ancestors: EnclosingEnd::default(),
        }),
        TailPath::Enclosed,
        U::MAX,
    )?;
    if cutter.nested {
        return Err(refuse("a nested multi-column container in a balanced row"));
    }
    // Each capped end uses the same trial height, including the
    // minimum height set by later siblings.
    let trial = cutter.tallest;
    Ok(cutter.capped_ends.into_iter().fold(trial, |height, edge| {
        let remaining = match edge.previous {
            // A negative margin can shorten an unsplit first piece to its
            // own edges. A split before the break spends a full column.
            PreviousPiece::Lifted { end, edges } if end <= trial => edge.limit - edges,
            // A leaf across the first cut costs at least two columns.
            // At the maximum only placement can measure the gap.
            PreviousPiece::Leaf { end, below_limit } if end > trial => {
                if !below_limit {
                    return height;
                }
                edge.limit - trial - trial
            }
            _ => edge.limit - trial,
        };
        height.max(edge.decorated.min(remaining))
    }))
}

#[derive(Copy, Clone, PartialEq, Eq)]
pub(super) enum CutPurpose {
    /// An unbounded cut between forced breaks.
    Measure {
        row_start: U,
    },
    Balance {
        last: bool,
        pair: bool,
    },
    Place(ColumnPlacement),
}

impl CutPurpose {
    fn measuring(self) -> bool {
        matches!(self, Self::Measure { .. })
    }

    fn placing(self) -> bool {
        matches!(self, Self::Place(_))
    }
}

#[derive(Clone, Copy)]
struct ChildCut {
    open: Option<OpenBox>,
    whole: bool,
    continues: bool,
}

struct Pieces<'a, 'b> {
    used: U,
    row: RowEnd,
    single_row: bool,
    ctx: &'a StepContext<'b>,
    start: U,
    end: U,
    stop: Option<U>,
    stop_at: Option<Break>,
    next_start: U,
    capped_gap: bool,
    required_growth: Option<U>,
    whole_end: Option<WholeEnd>,
    /// Negative end margin kept on this side of a sibling break.
    /// Enclosing pieces use the same shortened column extent.
    break_margin: U,
    after: Option<Break>,
    open: &'a [OpenBox],
    next: Vec<OpenBox>,
    inserted: Vec<FragmentId>,
    depth: u32,
    purpose: CutPurpose,
    band: Option<Band>,
    /// The cut leaves only out-of-flow children and possible end decoration
    /// until an enclosing block has another in-flow child.
    tail_only: bool,
    stop_forced: bool,
    stop_perfect: bool,
    /// The first column, which also holds what a negative margin lifts
    /// above the content's top.
    first: bool,
    /// Inside a box starting in this column. A negative margin can lift
    /// any of its children above the column's start.
    lifted: bool,
}

impl Drop for Pieces<'_, '_> {
    fn drop(&mut self) {
        for id in self.inserted.drain(..) {
            self.ctx.arena.release(id);
        }
    }
}

pub(super) fn union(a: LayoutRect, b: LayoutRect) -> LayoutRect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    LayoutRect {
        x,
        y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}

impl Cutter<'_, '_> {
    /// A definite block can fit while a size-contained child
    /// crosses the column end. Keep the cut before that child available
    /// without extending the block's own height or moving a sibling.
    fn whole_child_end(&self, frag: &Fragment, top: U) -> Option<U> {
        if !self.open.is_empty()
            || self.row.last != Some(frag.node)
            || !definite_container(self.ctx.tree.style(frag.node))
        {
            return None;
        }
        // The scan keeps one break beyond the column to measure the shortage.
        let cut = self.candidates.iter().rev().find(|c| c.fit <= self.end)?;
        if cut.at.owner != frag.node || cut.forced {
            return None;
        }
        let c = frag.children.get(cut.at.ordinal as usize)?;
        let child = self.ctx.arena.borrow(c.fragment);
        let y = top + c.offset.y;
        (self.start < y
            && y <= self.end
            && self.ctx.tree.style(child.node).size_containment().is_some()
            && edges::in_flow(self.ctx, c.fragment))
        .then(|| bottom(&child, y))
    }

    fn content_end(&self, content: &Fragment, resume: &Resume) -> U {
        if let Some(band) = self.band {
            return band.content_end;
        }
        // A negative margin can lift this column above a finished sibling.
        // Use the same first child for fitting and placement, including floats.
        let ctx = self.ctx;
        let first = resume.first_child(ctx, content).unwrap_or(0);
        let lines = content.lines.map_or(self.start, |lines| {
            line_output::line_boxes(&ctx.arena.lines(lines))
                .last()
                .map_or(self.start, |&(y, h)| y + h)
        });
        content
            .children
            .iter()
            .take(self.segment.end)
            .skip(first.max(self.segment.start))
            .filter_map(|c| {
                let child = ctx.arena.borrow(c.fragment);
                let style = ctx.tree.style(child.node);
                if positioned(style) {
                    return None;
                }
                let end = self.fit_end(&child, c.offset.y);
                // A whole box already at the start cannot move. Its
                // overflow alone must not force a break between siblings
                // that fit beside it.
                if self.row.kind.balances()
                    && c.offset.y <= self.start
                    && style.float == FloatSide::None
                    && monolithic(ctx.tree, child.node)
                {
                    return Some(end.min(self.end));
                }
                if end <= self.end {
                    if let Some(whole) = self.whole_child_end(&child, c.offset.y) {
                        return Some(end.max(whole));
                    }
                }
                Some(end)
            })
            .max()
            .unwrap_or(self.start)
            .max(lines)
    }

    fn choose(&self, content_end: U) -> Option<(usize, Candidate)> {
        let fitting = || {
            self.candidates
                .iter()
                .copied()
                .enumerate()
                .filter(|(_, c)| c.fit <= self.end)
        };
        if let Some(forced) = fitting().find(|(_, c)| c.forced) {
            return Some(forced);
        }
        // A definite block can fit while an inner forced break still
        // lies beyond this column. Take the earlier cut to reach it.
        // A negative margin can also lift the next run to or above
        // this origin. The forced break still advances by sibling.
        let pending = self
            .candidates
            .last()
            .is_some_and(|c| c.at.leaves_tail() || c.forced && c.pos <= self.start);
        if content_end <= self.end && !pending {
            return None;
        }
        // An overlapping box can resume above the preceding border
        // edge. Rank that break by the space already occupied.
        fitting()
            .max_by_key(|(i, c)| (c.appeal, c.pos.max(c.fit), *i))
            .or_else(|| {
                let mut first = *self.candidates.first()?;
                first.appeal = LAST_RESORT;
                Some((0, first))
            })
    }
}

/// Cuts a column from the top-level children in `segment` only.
///
/// Balancing probes search for the height. Publication judges unsupported
/// divisions at the height actually used.
pub fn column_in(
    ctx: &StepContext<'_>,
    content: &Fragment,
    resume: &Resume,
    limit: U,
    segment: std::ops::Range<usize>,
    block: Option<&ConstrainedBlock>,
    purpose: CutPurpose,
) -> Result<Column, LayoutRefusal> {
    if segment == (0..1) {
        if let Some(column) = leading::split(ctx, content, resume, limit) {
            return Ok(column);
        }
    }
    if let Some(column) = block.and_then(|b| b.before_block(ctx, resume, limit, segment.start)) {
        return Ok(column);
    }
    let start = resume.start;
    let end = start + limit;
    let mut cutter = Cutter::new(ctx, content, segment.clone(), (start, end), Some(resume));
    let band = block.map(|b| b.band(ctx, resume, limit));
    cutter.band = band;
    cutter.scan(content, Z, false, None, TailPath::Enclosed, U::MAX)?;
    let content_end = cutter.content_end(content, resume);
    let chosen = cutter.choose(content_end);
    // Balancing stretches past a broken break-avoidance rule, not past a
    // line rule, as the pinned browser does.
    let mut violates = chosen.is_some_and(|(_, c)| {
        !c.forced && matches!(c.appeal, VIOLATES_AVOID_AND_WIDOWS | VIOLATES_AVOID)
    });
    // How much taller the column had to be to reach the next point no worse
    // than the chosen one (or the next perfect point when avoiding a break
    // rule violation), or the content's end.
    let mut shortage = chosen.filter(|(_, c)| !c.forced).map(|(i, c)| {
        let min_appeal = if violates { PERFECT } else { c.appeal };
        let next = cutter.candidates[i + 1..]
            .iter()
            .find(|n| n.appeal >= min_appeal && n.fit > end)
            .map_or(content_end, |n| n.fit);
        let next = c
            .whole_end
            .filter(|w| w.bottom > end)
            .map_or(next, |w| next.min(w.bottom));
        (next - end).max(U::from_raw(1))
    });
    if let Some((block, band)) = block.zip(band) {
        if let Some((needed, grow)) = block.shortage(resume, limit, chosen.map(|(_, c)| c.at), band)
        {
            violates |= grow;
            shortage = Some(needed);
        }
    }
    let reach = cutter
        .candidates
        .iter()
        .map(|c| c.pos.max(c.fit))
        .fold(end, U::max);
    let chosen = chosen.map(|(_, c)| c);
    let stop = chosen.map(|c| {
        if c.at.leaves_tail() {
            c.fit
        } else {
            c.pos.max(c.fit)
        }
    });
    let mut pieces = Pieces {
        used: resume.used,
        row: cutter.row,
        single_row: segment.start == 0 && segment.end == content.children.len(),
        ctx,
        band,
        start,
        end,
        stop,
        stop_at: chosen.map(|c| c.at),
        next_start: chosen.map_or(Z, |c| c.pos),
        capped_gap: false,
        required_growth: cutter.required_growth,
        whole_end: chosen.and_then(|c| c.whole_end),
        break_margin: Z,
        tail_only: chosen.is_some_and(|c| c.at.leaves_tail()),
        stop_forced: chosen.is_some_and(|c| c.forced),
        stop_perfect: chosen.is_some_and(|c| c.appeal == PERFECT),
        after: resume.after,
        open: &resume.open,
        next: Vec::new(),
        inserted: Vec::new(),
        depth: 0,
        purpose,
        first: resume.after.is_none() && resume.open.is_empty() && start == Z,
        lifted: false,
    };
    let children = pieces.children(content, Z, start, segment)?;
    // A maximum or negative margin can hide an oversized child. Its
    // forced break still separates siblings even at the column origin.
    if purpose.placing() && chosen.is_none() && cutter.candidates.last().is_some_and(|c| c.forced) {
        return Err(refuse("uncut forced break inside a fitting row"));
    }
    if let Some(needed) = pieces.required_growth {
        violates = true;
        shortage = Some(needed);
    }
    Ok(Column {
        children,
        tail_only: pieces.tail_only,
        capped_gap: pieces.capped_gap,
        next: chosen.map(|chosen| Resume {
            column: resume.column + 1,
            used: band.map_or(pieces.used, |b| resume.used + b.extent),
            start: pieces.next_start,
            after: Some(chosen.at),
            open: std::mem::take(&mut pieces.next),
        }),
        inserted: std::mem::take(&mut pieces.inserted),
        shortage,
        violates,
        reach,
    })
}
