//! A contiguous inline run shares a paragraph and asks the frame stack for its atomics.
use super::{
    geometry::*,
    inline_cache::{Kept, PreparedCacheKey, PreparedCoreCache},
    plain_text::PlainText,
    shaper::BatchShaper,
    *,
};
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use alloc::collections::BTreeMap;
use core::task::Poll as Ready;
use exact_layout::no_std_collections::HashMap;
use exact_text::{
    items::{ItemKind, Items},
    lines::{BalancedLines, BreakFilter, LineJob, LineStart, Preparation, Prepared, Settings},
};

/// Leaves what a paragraph has prepared for its next layout.
pub(crate) fn keep(
    slot: &InlineCacheSlot,
    key: PreparedCacheKey,
    kept: Kept,
    arena: &FragmentArena,
) {
    let evicted = slot.with_or_init(PreparedCoreCache::default, |cache| cache.insert(key, kept));
    if !evicted.is_empty() {
        arena.retire_values(evicted);
    }
}

struct Span {
    node: NodeKey,
    next: usize,
    style: Option<usize>,
}
/// Where a paragraph's lines go on once a float with content before it is placed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AfterFloat {
    NextLine,
    /// The line that holds the float is broken again beside it.
    LineAgain,
    /// As `LineAgain`, and the line stays at this block offset if its content before the
    /// float, which ends at this cell, fits there.
    LineStays(U, usize),
}
pub(crate) struct Paragraph {
    items: Items,
    minimum_items: Option<Box<Items>>,
    root_style: TextStyle,
    styles: Option<alloc::rc::Rc<Vec<TextStyle>>>,
    /// The styles on their way to the larger place `styles` has taken for them.
    moving: Option<Box<alloc::vec::IntoIter<TextStyle>>>,
    stack: Vec<Span>,
    atomic: Option<(NodeKey, usize)>,
    shrink: Option<(NodeKey, usize)>,
    float: Option<Child>,
    /// Float encountered inside an inline run during an intrinsic query: its
    /// source offset and node key, accumulated into `inline_floats` rather
    /// than emitted as an atomic inline box.
    intrinsic_float: Option<(usize, NodeKey)>,
    /// Intrinsic floats encountered during this paragraph, in source order:
    /// `(source_offset, node, contribution)` so `max-content` sums floats on
    /// the same line with their line text and applies side-aware clearance.
    inline_floats: Vec<(usize, NodeKey, U)>,
    /// Pre-paragraph active float run carried in from preceding block-level
    /// floats, consumed by the first line in `max-content`.
    leading_float_run: [U; 2],
    leading_float_peak: U,
    text_cursor: Option<(NodeKey, usize, usize)>,
    fragments: BTreeMap<NodeKey, FragmentId>,
    arena: FragmentArena,
    piece_indices: HashMap<NodeKey, u32>,
    prepared: Option<Prepared>,
    preparing: Option<
        Box<(
            Preparation<BatchShaper>,
            alloc::rc::Rc<crate::shaper::PreparationReply>,
        )>,
    >,
    job: LineJob,
    min_pass: bool,
    has_varying_atomic: bool,
    min_filter: Option<(usize, usize)>,
    intrinsic_width: U,
    shaper: BatchShaper,
    waiting: bool,
    configured: usize,
    source: usize,
    committed: usize,
    /// What the last line has below the end that its paragraph is trimmed to.
    below: U,
    /// Where the line in hand begins, and the gaps kept from what stands before it.
    line_start: LineStart,
    bands_before: Option<U>,
    start: LayoutPoint,
    initialized: bool,
    /// The line in hand moved below a float.
    moved: bool,
    /// Only floats with content of the line in hand before them stand beside it.
    own_floats: bool,
    emit: Option<crate::line_output::LineOutput>,
    balanced: Option<Box<BalancedLines>>,
    /// By text style index: the inline boxes with block-axis padding or
    /// border that enclose its text, each as the text style that gives its
    /// content area and the padding plus border above and below it.
    box_edges: HashMap<usize, Vec<(usize, [U; 2])>>,
    shifts: Option<crate::line_output::Shifts>,
    /// The `calc()` vertical alignments, renumbered for the paragraph.
    vertical_calc: Vec<CalcExpression>,
    /// Floats with content before them in the paragraph, by source offset:
    /// each enters the exclusion space when the line holding it is broken.
    deferred: alloc::collections::VecDeque<(usize, NodeKey)>,
    /// A deferred float being laid out, and where the line job goes on after it.
    placing: Option<(Child, AfterFloat)>,
    /// The run was opened by its first box, which it takes whatever follows.
    opener: bool,
    /// In-flow inline content has been met in the run.
    inline_met: bool,
    /// Index of this inline run within its owning block frame.
    run_index: u32,
    /// Default-deny gate (`LLP 1186.004` D3): remains `true` strictly for plain
    /// single-style text runs with zero inline boxes, floats, positioned boxes,
    /// atomics, or `display: contents` nodes.
    plain_cacheable: bool,
    /// Incremental O(1)-per-node digest of visited text node versions/epochs.
    text_digest: u64,
    /// Deferred single leaf text node awaiting a `PreparedCoreCache` probe before copying.
    deferred_text: Option<NodeKey>,
}
pub(crate) enum InlineStep {
    Work(FrameStep),
    Done,
}

/// The inline phase a frame built with inline formatting starts.
/// What a frame with an inline phase keeps between its runs.
#[derive(Default)]
pub(crate) struct Held {
    pub(crate) balance: Option<exact_text::lines::BalancePolicy>,
    /// The look-ahead of the positioned boxes before a run, made and read
    /// only by a frame registered with it.
    pub(crate) lookahead: Option<Box<dyn core::any::Any>>,
}

/// The inline phase of a run that starts at the frame's cursor, with the most lines it shows.
fn start(
    f: &mut MeasuredBlockFrame,
    ctx: &StepContext<'_>,
    text: Option<NodeKey>,
    limit: Option<core::num::NonZeroU32>,
) -> Box<dyn InlinePhase> {
    let y = if f.adjoins {
        f.cursor()
    } else {
        f.cursor() + sum(f.pending)
    };
    let run_index = f.inline_run_index;
    f.inline_run_index = f.inline_run_index.wrapping_add(1);
    f.own_text = false;
    f.phase = Phase::Inline;
    let start = point(f.metrics.start.x, y);
    if let Some(plain) = PlainText::new(f, ctx, start, text, run_index, limit) {
        return Box::new(plain);
    }
    let whole = f.walk().is_empty();
    let mut p = Paragraph::new(ctx, start, text, f.intrinsic(), run_index, whole);
    if f.intrinsic() {
        p.leading_float_run = core::mem::take(&mut f.float_run);
        p.leading_float_peak = core::mem::take(&mut f.float_run_peak);
    }
    p.shown(limit)
}

pub(crate) fn paragraph(f: &mut MeasuredBlockFrame, ctx: &StepContext<'_>, text: Option<NodeKey>) {
    f.paragraph = Some(start(f, ctx, text, None));
}

struct ClampedParagraph(Paragraph, core::num::NonZeroU32);

pub(crate) fn clamped_paragraph(
    f: &mut MeasuredBlockFrame,
    ctx: &StepContext<'_>,
    text: Option<NodeKey>,
) {
    let limit = ctx.tree.paragraph_limit(ctx.node);
    f.paragraph = Some(start(f, ctx, text, limit));
}

impl InlinePhase for ClampedParagraph {
    fn step(
        &mut self,
        frame: &mut MeasuredBlockFrame,
        ctx: &StepContext<'_>,
        budget: &mut Budget,
        scan: &mut ScanText<'_>,
    ) -> InlineStep {
        let paragraph = &mut self.0;
        // A word of a hidden line counts for the least width, up to the widest line shown.
        let least = frame.intrinsic() && paragraph.min_pass;
        let last = !least && paragraph.committed == self.1.get() as usize;
        if last && paragraph.emit.is_none() {
            return paragraph.finish_pass(frame, ctx);
        }
        let step = paragraph.step(frame, ctx, budget, scan);
        if least {
            let sizes = &mut frame.intrinsics;
            sizes.min_content = sizes.min_content.min(sizes.max_content);
        }
        step
    }
}

impl InlinePhase for Paragraph {
    fn step(
        &mut self,
        f: &mut MeasuredBlockFrame,
        ctx: &StepContext<'_>,
        budget: &mut Budget,
        scan: &mut ScanText<'_>,
    ) -> InlineStep {
        Paragraph::step(self, f, ctx, budget, scan)
    }
}
impl Paragraph {
    /// The phase that shows the first `limit` lines of the paragraph, or all of them.
    pub fn shown(self, limit: Option<core::num::NonZeroU32>) -> Box<dyn InlinePhase> {
        match limit {
            Some(limit) => Box::new(ClampedParagraph(self, limit)),
            None => Box::new(self),
        }
    }
    /// Takes the run of the paragraph's text, asked for before the paragraph was made.
    pub fn know(&mut self, input: ShapeInput, result: ShapeResult) {
        self.shaper.know(&self.root_style, input, result);
    }
    pub fn new(
        ctx: &StepContext<'_>,
        start: LayoutPoint,
        text: Option<NodeKey>,
        intrinsic: bool,
        run_index: u32,
        walk_empty: bool,
    ) -> Self {
        let mut p = Self {
            items: Preparation::<BatchShaper>::collect_items(ctx.arena.clone()),
            minimum_items: intrinsic
                .then(|| Box::new(Preparation::<BatchShaper>::collect_items(ctx.arena.clone()))),
            root_style: baseline(ctx.tree.text_style(ctx.node)),
            styles: None,
            moving: None,
            stack: vec![],
            atomic: None,
            shrink: None,
            float: None,
            intrinsic_float: None,
            inline_floats: Vec::new(),
            leading_float_run: [Z; 2],
            leading_float_peak: Z,
            text_cursor: None,
            fragments: BTreeMap::new(),
            arena: ctx.arena.clone(),
            piece_indices: HashMap::new(),
            prepared: None,
            preparing: None,
            job: LineJob::default(),
            min_pass: false,
            has_varying_atomic: false,
            min_filter: None,
            intrinsic_width: Z,
            shaper: BatchShaper::default(),
            waiting: false,
            configured: 0,
            source: 0,
            committed: 0,
            below: Z,
            line_start: LineStart::default(),
            bands_before: None,
            start,
            initialized: false,
            moved: false,
            own_floats: false,
            emit: None,
            box_edges: HashMap::new(),
            shifts: None,
            vertical_calc: Vec::new(),
            deferred: Default::default(),
            placing: None,
            balanced: None,
            opener: text.is_none(),
            inline_met: text.is_some(),
            run_index,
            plain_cacheable: true,
            text_digest: 0,
            deferred_text: None,
        };
        if let Some(node) = text {
            if ctx.inline_cache.is_some()
                && walk_empty
                && node == ctx.node
                && ctx.tree.children(ctx.node).is_empty()
            {
                let (s, version, _) = ctx.tree.text_source(node);
                p.text_digest =
                    crate::inline_cache::mix_text_node(0, node, ctx.tree.epoch(node), version);
                p.source = s.len();
                p.deferred_text = Some(node);
                p.initialized = true;
            } else {
                p.anonymous_text(ctx, node);
            }
        }
        p
    }
    #[inline]
    fn styles_slice(&self) -> &[TextStyle] {
        self.styles
            .as_deref()
            .map_or(core::slice::from_ref(&self.root_style), Vec::as_slice)
    }
    fn styles_mut(&mut self) -> &mut Vec<TextStyle> {
        let root = &self.root_style;
        alloc::rc::Rc::make_mut(
            self.styles
                .get_or_insert_with(|| alloc::rc::Rc::new(vec![root.clone()])),
        )
    }
    /// Whether a long list of styles has no room for the two that a step of `collect`
    /// can add, or is on its way to a larger place.
    #[inline]
    fn styles_full(&self) -> bool {
        let full = |styles: &alloc::rc::Rc<Vec<TextStyle>>| {
            styles.len() >= 1024 && styles.capacity() - styles.len() < 2
        };
        self.moving.is_some() || self.styles.as_ref().is_some_and(full)
    }
    /// Moves 256 of the styles.
    #[cold]
    fn move_styles(&mut self) {
        let moving = self.moving.take();
        let styles = self.styles_mut();
        let mut moving = moving.unwrap_or_else(|| {
            let room = Vec::with_capacity(2 * styles.len());
            Box::new(core::mem::replace(styles, room).into_iter())
        });
        styles.extend(moving.by_ref().take(256));
        if moving.len() > 0 {
            self.moving = Some(moving);
        }
    }
    fn text(&mut self, s: &str, style: usize) {
        self.items.push_text(s, self.source, style);
        if let Some(m) = &mut self.minimum_items {
            m.push_text(s, self.source, style)
        }
        self.source += s.len();
    }
    fn push(&mut self, k: ItemKind, style: usize) {
        self.items.push(k.clone(), self.source..self.source, style);
        if let Some(m) = &mut self.minimum_items {
            m.push(k, self.source..self.source, style)
        }
    }
    fn bidi(&mut self, ctx: &StepContext<'_>, n: NodeKey, style: usize, opening: bool) {
        let mode = self.styles_slice()[style].unicode_bidi;
        let dir = ctx.tree.style(n).writing.direction;
        self.items
            .push_bidi_edge(mode, dir, opening, self.source, style);
        if let Some(m) = &mut self.minimum_items {
            m.push_bidi_edge(mode, dir, opening, self.source, style)
        }
    }
    fn intern_style(&mut self, style: TextStyle, reusable: bool) -> usize {
        if reusable {
            let styles = self.styles_slice();
            if styles.first() == Some(&style) && !self.box_edges.contains_key(&0) {
                return 0;
            }
            let last = styles.len() - 1;
            if last > 0 && styles[last] == style && !self.box_edges.contains_key(&last) {
                return last;
            }
        }
        let styles = self.styles_mut();
        let index = styles.len();
        styles.push(style);
        index
    }

    fn anonymous_text(&mut self, ctx: &StepContext<'_>, node: NodeKey) {
        let style = if node == ctx.node {
            0
        } else {
            self.intern_style(baseline(ctx.tree.text_style(node)), true)
        };
        if style != 0 {
            self.plain_cacheable = false;
        }
        if self.stack.iter().any(|span| span.style.is_some()) {
            self.items.begin_text(self.source, style);
            if let Some(m) = &mut self.minimum_items {
                m.begin_text(self.source, style);
            }
        }
        let (_, version, _) = ctx.tree.text_source(node);
        self.text_digest = crate::inline_cache::mix_text_node(
            self.text_digest,
            node,
            ctx.tree.epoch(node),
            version,
        );
        self.text_cursor = Some((node, 0, style));
    }
    fn next_node(
        &mut self,
        f: &mut MeasuredBlockFrame,
        ctx: &StepContext<'_>,
        scan: &mut ScanText<'_>,
    ) -> Result<FlowChild, LayoutRefusal> {
        if let Some(top) = self.stack.last_mut() {
            let n = ctx.tree.children(top.node).get(top.next).copied();
            top.next += 1;
            return Ok(n.map_or(FlowChild::End, FlowChild::Box));
        }
        Ok(match f.peek(ctx, scan) {
            FlowChild::Box(n) => {
                // A positioned box of either level is in the run whose
                // in-flow inline content stands before it or follows it:
                // its hypothetical static box sits on a line (CSS 2.2
                // §10.3.7).
                let s = ctx.tree.style(n);
                let opened = positioned(s) && core::mem::take(&mut self.opener);
                let kept = self.inline_met && f.applies(BlockRule::InlineBeforePlaceKeepsIt);
                let mut placed = positioned(s) && (opened || kept);
                let decided = kept || (opened && (f.follows.is_some() || f.inline_place(s)));
                if positioned(s) && !decided {
                    // The look-ahead decides, reading a sibling a step; a
                    // frame registered without it refuses the box by name.
                    let Some(follows) = f.follows else {
                        return Err(LayoutRefusal::UnlinkedSolver("place"));
                    };
                    let Some(follows) = follows(f, ctx) else {
                        return Ok(FlowChild::Advanced);
                    };
                    placed = follows;
                }
                let keep_float = f.intrinsic()
                    && !positioned(s)
                    && s.float != FloatSide::None
                    && self.inline_met;
                if !is_inline(s) && !placed && !keep_float && s.display != Display::None {
                    return Ok(FlowChild::End);
                }
                self.inline_met |= is_inline(s);
                f.bump();
                FlowChild::Box(n)
            }
            FlowChild::Text(n) => {
                self.inline_met = true;
                FlowChild::Text(n)
            }
            other => other,
        })
    }
    fn collect(
        &mut self,
        f: &mut MeasuredBlockFrame,
        ctx: &StepContext<'_>,
        scan: &mut ScanText<'_>,
    ) -> Result<Option<FrameStep>, UnitDiagnostic> {
        if self.styles_full() {
            self.move_styles();
            return Ok(Some(FrameStep::Continue));
        }
        if let Some((n, at, style)) = self.text_cursor.take() {
            let s = ctx.tree.text(n);
            let end = s.floor_char_boundary((at + 1024).min(s.len()));
            self.text(&s[at..end], style);
            if end < s.len() {
                self.text_cursor = Some((n, end, style));
            }
            return Ok(Some(FrameStep::Continue));
        }
        if let Some((at, n)) = self.intrinsic_float.take() {
            let FrameAnswer::Intrinsic(v) = ctx.child.unwrap().unwrap() else {
                unreachable!()
            };
            let outer = f.intrinsic_child_contribution(ctx, n, v)?;
            f.intrinsics.min_content = f.intrinsics.min_content.max(outer.min_content);
            self.inline_floats.push((at, n, outer.max_content));
            return Ok(Some(FrameStep::Continue));
        }
        if let Some(mut float) = self.float.take() {
            let step = float.step(f, ctx);
            if matches!(f.phase, Phase::Children) {
                f.phase = Phase::Inline
            } else {
                self.float = Some(float)
            }
            return Ok(Some(step));
        }
        if let Some((n, style)) = self.shrink.take() {
            let parent_writing = ctx.tree.style(ctx.node).writing;
            let intr = match ctx.child.unwrap().unwrap() {
                FrameAnswer::Intrinsic(intr) => intr,
                FrameAnswer::Layout(id) => {
                    let sz = ctx.arena.with(id, |frag| {
                        logical::logical_size(parent_writing, frag.size)[0]
                    });
                    MinMaxSizes::fixed(sz)
                }
            };
            let mut space = f.child_space(ctx, n);
            space.new_formatting_context = true;
            let child_style = ctx.tree.style(n);
            let m = sides(
                child_style.margin,
                space.percent_basis[0],
                ctx.tree.calc_table(),
            )?;
            let lm = logical::LogicalMargins::from_physical(parent_writing, m);
            if !logical::is_orthogonal(parent_writing, child_style.writing) {
                let offer = match space.available[0] {
                    Available::Definite(w) => {
                        Available::Definite(w - lm.inline_low - lm.inline_high)
                    }
                    offer => offer,
                };
                space.fixed[0] = Some((intr.fit(offer), Definite(false)));
            }
            self.atomic = Some((n, style));
            return Ok(Some(f.ask_box(ctx, n, space)));
        }
        if let Some((n, style)) = self.atomic.take() {
            let (sizes, h, base) = match ctx.child.unwrap().expect("completed atomic child answer")
            {
                FrameAnswer::Layout(id) => {
                    let s = ctx.tree.style(n);
                    let parent = ctx.tree.style(ctx.node);
                    let parent_writing = parent.writing;
                    let m = sides(s.margin, f.inline_basis(), ctx.tree.calc_table())?;
                    let lm = logical::LogicalMargins::from_physical(parent_writing, m);
                    let (frag_size, baselines) = ctx.arena.with(id, |a| {
                        let mut baselines = a.baselines;
                        crate::button::add_baseline(s, a, &mut baselines);
                        (a.size, baselines)
                    });
                    let [width, height] = logical::logical_size(parent_writing, frag_size);
                    f.hold(ctx, id);
                    self.fragments.insert(n, id);
                    let h = height + lm.block_start + lm.block_end;
                    let mode = parent_writing.mode;
                    let baseline = if mode == s.writing.mode && s.overflow == [Overflow::Visible; 2]
                    {
                        super::alignment_baseline(s.display, baselines)
                    } else {
                        None
                    };
                    let base = match baseline {
                        Some(v) => logical::line_offset(mode, h, lm.block_start + v),
                        None if parent.text_orientation.uses_central_baseline(mode) => {
                            // The midpoint truncates from the left. Line-over
                            // is on the right in both vertical writing modes.
                            h - U::from_raw(h.raw() / 2)
                        }
                        None => h,
                    };
                    let outer = MinMaxSizes::fixed(width + lm.inline_low + lm.inline_high);
                    (outer, h, base)
                }
                FrameAnswer::Intrinsic(v) => (f.intrinsic_child_contribution(ctx, n, v)?, Z, Z),
            };
            let vertical_align = self.styles_slice()[style].vertical_align;
            let kind = |width| ItemKind::AtomicInline {
                node: n,
                width,
                height: h,
                baseline: base,
                vertical_align,
                out_of_flow: false,
            };
            self.items
                .push(kind(sizes.max_content), self.source..self.source + 1, style);
            if sizes.min_content != sizes.max_content {
                self.has_varying_atomic = true;
            }
            if let Some(m) = &mut self.minimum_items {
                m.push(kind(sizes.min_content), self.source..self.source + 1, style)
            }
            self.source += 1;
        }
        let next = match self.next_node(f, ctx, scan) {
            Ok(next) => next,
            Err(refusal) => return Ok(Some(FrameStep::Refuse(refusal))),
        };
        let node = match next {
            FlowChild::Box(n) => Some(n),
            FlowChild::Text(n) => {
                self.anonymous_text(ctx, n);
                return Ok(Some(FrameStep::Continue));
            }
            FlowChild::Advanced => return Ok(Some(FrameStep::Continue)),
            FlowChild::End => None,
        };
        if let Some(n) = node {
            // Strict default-deny (`LLP 1186.004` D3): any element child
            // (inline box, float, positioned box, atomic, display: contents,
            // or display: none) disables plain single-style PreparedCore caching.
            self.plain_cacheable = false;
            let s = ctx.tree.style(n);
            if s.display == Display::None {
                return Ok(Some(FrameStep::Continue));
            }
            if s.display == Display::Contents {
                if !ctx.tree.text(n).is_empty() {
                    self.anonymous_text(ctx, n);
                }
                self.stack.push(Span {
                    node: n,
                    next: 0,
                    style: None,
                });
                return Ok(Some(FrameStep::Continue));
            }
            let mut text_style = ctx.tree.text_style(n).clone();
            if let VerticalAlign::Length(LengthValue::Calc(id)) = text_style.vertical_align {
                // The text engine resolves one linear entry against the line
                // height. Other calculation trees need the owning table.
                if ctx.tree.calc_table().get(id).fraction.is_infinite() {
                    return Ok(Some(FrameStep::Refuse(LayoutRefusal::UnlinkedSolver(
                        "vertical-align calculation tree",
                    ))));
                }
                let at = CalcId(self.vertical_calc.len() as u32);
                self.vertical_calc.push(*ctx.tree.calc_table().get(id));
                text_style.vertical_align = VerticalAlign::Length(LengthValue::Calc(at));
            }
            if positioned(s) {
                if !f.intrinsic() {
                    if let Err(refusal) = f.place_alignment(ctx, n) {
                        return Ok(Some(FrameStep::Refuse(refusal)));
                    }
                }
                // Its zero-width place can separate two intrinsic contributions.
                let style = self.intern_style(text_style, true);
                self.push(
                    ItemKind::AtomicInline {
                        node: n,
                        width: Z,
                        height: Z,
                        baseline: Z,
                        vertical_align: VerticalAlign::Baseline,
                        out_of_flow: f.applies(BlockRule::SpaceBeforePlaceTrails),
                    },
                    style,
                );
                return Ok(Some(FrameStep::Continue));
            }
            if s.float != FloatSide::None {
                if f.intrinsic() {
                    self.intrinsic_float = Some((self.source, n));
                    return Ok(Some(f.ask_intrinsic(ctx, n)));
                }
                // A float is placed no higher than the line holding it
                // (CSS 2 §9.5.1): one after content waits for its line.
                if self.source > 0 {
                    self.deferred.push_back((self.source, n));
                } else {
                    self.float = Some(Child::new(f, ctx, n)?);
                }
                return Ok(Some(FrameStep::Continue));
            }
            let atomic = s.display != Display::Inline || ctx.tree.has_measured_leaf(n);
            if let Some(around) = ctx.tree.parent(n).filter(|_| atomic) {
                // Whether a line can break beside it is its parent's to say (CSS Text 3 §5.1).
                let around = ctx.tree.text_style(around);
                text_style.white_space = around.white_space;
                text_style.text_wrap = around.text_wrap;
            }
            let style = self.intern_style(text_style, atomic);
            if atomic {
                let parent_writing = ctx.tree.style(ctx.node).writing;
                if f.intrinsic() {
                    self.atomic = Some((n, style));
                    return Ok(Some(f.ask_intrinsic(ctx, n)));
                }
                let parallel = !logical::is_orthogonal(parent_writing, s.writing);
                if parallel && s.size[0].is_auto() && !s.leaf_sizing.is_replaced() {
                    self.shrink = Some((n, style));
                    return Ok(Some(f.ask_intrinsic(ctx, n)));
                }
                self.atomic = Some((n, style));
                let mut space = f.child_space(ctx, n);
                space.new_formatting_context = true;
                if parallel && s.leaf_sizing.is_replaced() {
                    if let Available::Definite(width) = space.available[0] {
                        let m = sides(s.margin, space.percent_basis[0], ctx.tree.calc_table())?;
                        let lm = logical::LogicalMargins::from_physical(parent_writing, m);
                        space.available[0] =
                            Available::Definite((width - lm.inline_low - lm.inline_high).max(Z));
                    }
                }
                return Ok(Some(f.ask_box(ctx, n, space)));
            }
            let basis = f.inline_basis();
            let calc = ctx.tree.calc_table();
            let p = paddings(s, basis, calc)?;
            let m = sides(s.margin, basis, calc)?;
            let start = |sides: LayoutSides| match s.writing.direction {
                Direction::Ltr => sides.left,
                Direction::Rtl => sides.right,
            };
            self.bidi(ctx, n, style, true);
            let box_va = self.styles_slice()[style].vertical_align;
            self.push(
                ItemKind::InlineBoxStart {
                    node: n,
                    direction: s.writing.direction,
                    continuation: false,
                    padding_start: start(p),
                    border_start: start(s.border),
                    margin_start: start(m),
                    vertical_align: box_va,
                    paint_only: culled(ctx, n, p, m)?,
                },
                style,
            );
            // vertical-align is not inherited: the box shifts its text.
            let mut text = style;
            if box_va != VerticalAlign::Baseline {
                let inherited = baseline(&self.styles_slice()[style]);
                let styles = self.styles_mut();
                text = styles.len();
                styles.push(inherited);
            }
            // An inline box's border box extends its content area by its
            // block-axis padding and border (CSS Inline 3 §5, CSS Overflow 3
            // §2.2).
            // An enclosing box's edges extend the content inside it too.
            let mut chain = self
                .stack
                .iter()
                .rev()
                .find_map(|span| span.style)
                .and_then(|outer| self.box_edges.get(&outer))
                .cloned()
                .unwrap_or_default();
            let edges = [p.top + s.border.top, p.bottom + s.border.bottom];
            if edges != [Z; 2] {
                chain.push((text, edges));
            }
            if !chain.is_empty() {
                self.box_edges.insert(style, chain.clone());
                self.box_edges.insert(text, chain);
            }
            self.text_cursor = Some((n, 0, text));
            self.stack.push(Span {
                node: n,
                next: 0,
                style: Some(style),
            });
            Ok(Some(FrameStep::Continue))
        } else if let Some(top) = self.stack.pop() {
            let Some(style) = top.style else {
                return Ok(Some(FrameStep::Continue));
            };
            let s = ctx.tree.style(top.node);
            let basis = f.inline_basis();
            let calc = ctx.tree.calc_table();
            let end = |sides: LayoutSides| match s.writing.direction {
                Direction::Ltr => sides.right,
                Direction::Rtl => sides.left,
            };
            self.push(
                ItemKind::InlineBoxEnd {
                    node: top.node,
                    padding_end: end(paddings(s, basis, calc)?),
                    border_end: end(s.border),
                    margin_end: end(sides(s.margin, basis, calc)?),
                },
                style,
            );
            self.bidi(ctx, top.node, style, false);
            Ok(Some(FrameStep::Continue))
        } else {
            self.initialized = true;
            Ok(None)
        }
    }
    fn request(&mut self, ctx: &StepContext<'_>) -> InlineStep {
        self.waiting = true;
        InlineStep::Work(self.shaper.batch(ctx.node))
    }
    pub fn step(
        &mut self,
        f: &mut MeasuredBlockFrame,
        ctx: &StepContext<'_>,
        budget: &mut Budget,
        scan: &mut ScanText<'_>,
    ) -> InlineStep {
        if let Some((mut float, after)) = self.placing.take() {
            let step = float.step(f, ctx);
            if matches!(f.phase, Phase::Children) {
                f.phase = Phase::Inline;
                if after != AfterFloat::NextLine {
                    // Break the line in hand again, with the float in the
                    // exclusions. The lines before it stay: one without height
                    // shares the float's top, but was there first.
                    let job = LineJob::from_line(self.line_start);
                    self.job = match after {
                        AfterFloat::LineStays(block, float) => job.stay(block, float),
                        _ => job,
                    };
                    let ex = f.extras();
                    ex.dirty_exclusions |= ex.bands_from != self.bands_before;
                    ex.bands_from = self.bands_before;
                }
            } else {
                self.placing = Some((float, after));
            }
            return InlineStep::Work(step);
        }
        if let Some(output) = &mut self.emit {
            let shifts = self.shifts.get_or_insert_with(Default::default);
            match shifts.advance(f, ctx, self.prepared.as_ref().unwrap()) {
                Ok(true) => (),
                Ok(false) => return InlineStep::Work(FrameStep::Continue),
                Err(error) => return InlineStep::Work(error.into()),
            }
            match output.step(
                f,
                ctx,
                &self.fragments,
                &mut self.piece_indices,
                self.prepared.as_ref().unwrap(),
                &self.box_edges,
                self.shifts.as_ref().unwrap(),
                &mut self.shaper,
                budget,
            ) {
                Ok(true) => self.emit = None,
                Ok(false) => (),
                Err(error) => return InlineStep::Work(error.into()),
            }
            return InlineStep::Work(FrameStep::Continue);
        }
        if !self.initialized {
            match self.collect(f, ctx, scan) {
                Ok(Some(step)) => return InlineStep::Work(step),
                Err(error) => return InlineStep::Work(error.into()),
                Ok(None) => (),
            }
        }
        let style_count = self.styles_slice().len();
        if self.configured < style_count {
            if self.configured == 0 {
                let style = ctx.tree.style(ctx.node);
                self.shaper.vertical_orientation = style
                    .writing
                    .mode
                    .is_vertical()
                    .then_some(style.text_orientation);
                self.shaper.services = f.font_services.take();
                self.shaper.releases = Some(ctx.arena.clone());
            }
            self.configured = self.shaper.configure(
                self.styles
                    .as_deref()
                    .map_or(core::slice::from_ref(&self.root_style), Vec::as_slice),
                self.configured,
                f.space.env,
                ctx.tree.epoch(ctx.node),
            );
            if self.configured < style_count {
                return InlineStep::Work(FrameStep::Continue);
            }
        }
        if self.waiting {
            if let Some(prep) = &self.preparing {
                if !prep.1.receive(ctx.shaping) {
                    return InlineStep::Work(FrameStep::Continue);
                }
            } else {
                self.shaper.deliver(ctx.shaping);
            }
            self.waiting = false;
        }
        if let Some((mut cursor, mut kept)) = self.min_filter.take() {
            let p = self.prepared.as_mut().unwrap();
            if p.switch_to_min_intrinsic_step(&mut cursor, &mut kept, budget) {
                self.job = p.job();
            } else {
                self.min_filter = Some((cursor, kept));
            }
            return InlineStep::Work(FrameStep::Continue);
        }
        if self.prepared.is_none() {
            let cache_key = self.cache_key(f, ctx);
            if self.preparing.is_none() {
                if (f.has_content || f.preceding_block)
                    && self.styles_slice()[0]
                        .properties
                        .as_ref()
                        .is_some_and(|p| p.indent != TextIndent::default())
                {
                    return InlineStep::Work(FrameStep::Refuse(LayoutRefusal::UnlinkedSolver(
                        "text-indent",
                    )));
                }
                let settings = Settings {
                    width: f.metrics.inner(0).unwrap_or(match f.space.available[0] {
                        Available::MinContent => Z,
                        _ => U::MAX,
                    }),
                    direction: ctx.tree.style(ctx.node).writing.direction,
                    vertical_calc: self.vertical_calc.as_slice().into(),
                    #[cfg(debug_assertions)]
                    omitted: f.omitted_place(),
                    ..Default::default()
                };
                let kept = cache_key.and_then(|key| {
                    let slot = ctx.inline_cache?;
                    slot.with_if_present(|cache: &mut PreparedCoreCache| cache.get(key))?
                });
                let cached = match kept {
                    Some(Kept::Core(core)) => Some(core),
                    // The text fitted its width before. Its run is still good.
                    Some(Kept::Plain(plain)) => {
                        self.know(plain.input.clone(), Ok(plain.run.clone()));
                        None
                    }
                    None => None,
                };
                let cached = cached.filter(|core| {
                    core.styles.as_slice() == self.styles_slice()
                        && core.direction == settings.direction
                        && core.itemization.boxes.is_empty()
                });
                if let Some(core) = cached {
                    if self.styles.is_none() {
                        self.styles = Some(core.styles.clone());
                    }
                    let resolved = match Prepared::resolve_settings(
                        self.styles_slice(),
                        settings,
                        f.inline_basis(),
                        Some(ctx.tree.calc_table()),
                    ) {
                        Ok(s) => s,
                        Err(reason) => return InlineStep::Work(FrameStep::Refuse(reason)),
                    };
                    let mut p = Prepared::from_core(core, resolved, BreakFilter::Layout);
                    if f.intrinsic() {
                        p.set_filter(if self.min_pass {
                            BreakFilter::MinContent
                        } else {
                            BreakFilter::MaxContent
                        });
                    }
                    let _ = core::mem::take(&mut self.items);
                    let _ = self.minimum_items.take();
                    self.deferred_text = None;
                    self.prepared = Some(p);
                } else if let Some(node) = self.deferred_text.take() {
                    self.source = 0;
                    self.text_cursor = Some((node, 0, 0));
                    self.initialized = false;
                    return InlineStep::Work(FrameStep::Continue);
                } else {
                    let items = if self.min_pass {
                        *self.minimum_items.take().unwrap()
                    } else {
                        core::mem::take(&mut self.items)
                    };
                    let io = alloc::rc::Rc::new(crate::shaper::PreparationReply::new(
                        ctx.node,
                        ctx.arena.clone(),
                    ));
                    self.shaper.preparation = Some(io.clone());
                    let root = &self.root_style;
                    let styles = self
                        .styles
                        .get_or_insert_with(|| alloc::rc::Rc::new(vec![root.clone()]))
                        .clone();
                    let job = Preparation::new(
                        items,
                        styles,
                        settings,
                        core::mem::take(&mut self.shaper),
                        f.inline_basis(),
                        ctx.tree.calc_table(),
                        f.intrinsic().then_some(if self.min_pass {
                            Available::MinContent
                        } else {
                            Available::MaxContent
                        }),
                        ctx.arena.clone(),
                    );
                    match job {
                        Ok(job) => self.preparing = Some(Box::new((job, io))),
                        Err(reason) => return InlineStep::Work(FrameStep::Refuse(reason)),
                    }
                }
            }
            if self.prepared.is_none() {
                let (job, io) = &mut **self.preparing.as_mut().unwrap();
                let Ready::Ready(result) = job.step(budget) else {
                    if let Some(request) = io.take_post() {
                        self.waiting = true;
                        return InlineStep::Work(request);
                    }
                    return InlineStep::Work(FrameStep::Continue);
                };
                self.preparing = None;
                let (p, shaper) = match result {
                    Ok(pair) => pair,
                    Err(reason) => return InlineStep::Work(FrameStep::Refuse(reason)),
                };
                if shaper.undefined_metrics {
                    return InlineStep::Work(UnitDiagnostic::NanInput.into());
                }
                self.shaper = shaper;
                self.shaper.preparation = None;
                self.piece_indices.reserve(
                    p.itemization
                        .boxes
                        .len()
                        .saturating_sub(self.piece_indices.len()),
                );
                if let Some((key, slot)) = cache_key.zip(ctx.inline_cache) {
                    if p.shape_failure.is_none()
                        && ctx.provisional.is_none()
                        && p.styles.len() == 1
                        && p.itemization.boxes.is_empty()
                    {
                        keep(slot, key, Kept::Core(p.core.clone()), ctx.arena);
                    }
                }
                self.prepared = Some(p);
            }
            self.bands_before = f.extras.as_deref().and_then(|ex| ex.bands_from);
        }
        let p = self.prepared.as_ref().unwrap();
        // A line beside floats is measured below, which adds their widths to it.
        let beside_floats = !self.inline_floats.is_empty()
            || self.leading_float_run != [Z; 2]
            || self.leading_float_peak != Z
            || !f.rects().is_empty();
        if f.intrinsic() && !beside_floats {
            match self
                .job
                .try_intrinsic_width(p, self.shaper.capabilities(), budget)
            {
                Ready::Ready(Some(width)) => {
                    self.committed += 1;
                    self.intrinsic_width = self.intrinsic_width.max(width);
                    return InlineStep::Work(FrameStep::Continue);
                }
                Ready::Pending => return InlineStep::Work(FrameStep::Continue),
                Ready::Ready(None) => (),
            }
        }
        let origin = translate(f.origin(), self.start);
        let retained = f.extras.as_deref();
        let retained = retained.map(|ex| (ex.bands_from, ex.dirty_exclusions));
        if let Some(ex) = f.extras.as_deref_mut().filter(|ex| !ex.rects.is_empty()) {
            if ex.index_floats() {
                return InlineStep::Work(FrameStep::Continue);
            }
            ex.query_bands(origin.y + self.job.block);
        }
        // A zero-width line's one interval is the float band's edge whichever
        // resolver is linked: a shape resolver has no interval of width zero.
        let rects = f.rects();
        let floats = f
            .extras
            .as_deref()
            .and_then(|ex| Some((ex.float_index.as_deref()?, ex.bands_from)));
        let gaps = |top: U, bottom: U, most: usize| match (f.shape_bands, floats) {
            (Some(policy), _) if p.settings.width > Z => {
                policy(rects, origin, top, bottom, p.settings.width)
            }
            (_, Some((index, from_top))) => {
                index.line_gaps(rects, origin, [top, bottom], &p.settings, from_top, most)
            }
            _ => vec![(Z, p.settings.width)],
        };
        let bands = |top: U, bottom: U| gaps(top, bottom, crate::bands::LINE_GAPS);
        let policy = f
            .held
            .as_ref()
            .and_then(|held| held.downcast_ref::<Held>())
            .and_then(|held| held.balance)
            .filter(|_| {
                // Balanced lines are chosen together, which a float after the first ones
                // would undo.
                !f.intrinsic()
                    && self.deferred.is_empty()
                    && (self.committed == 0 || self.balanced.is_some())
                    && self.styles_slice()[0].text_wrap == TextWrap::Balance
                    && rects.is_empty()
            });
        let result = if let Some(policy) = policy {
            self.balanced.get_or_insert_with(Default::default).next(
                p,
                &mut self.shaper,
                policy,
                budget,
            )
        } else if rects.is_empty() {
            self.job.next(p, &mut self.shaper, None, budget)
        } else {
            // Inspect one band at a time. A word that fits no segment can start
            // at the next float bottom, even midway through the previous strut.
            let old = self.job.block;
            let mut probe = Budget::new(budget.remaining.min(1));
            let result = self.job.next(p, &mut self.shaper, Some(&bands), &mut probe);
            budget.charge(probe.spent);
            if result.is_pending() && self.job.block > old {
                self.moved = true;
                if let Some(next) =
                    floats.and_then(|(index, _)| index.bands.next_bottom(origin.y + old))
                {
                    self.job.block = next - origin.y;
                }
            }
            result
        };
        if !self.shaper.pending.is_empty() {
            return self.request(ctx);
        }
        match result {
            Ready::Pending => InlineStep::Work(FrameStep::Continue),
            Ready::Ready(Some(line)) => {
                let moved = core::mem::take(&mut self.moved);
                // A line without height meets a float as one unit tall.
                let top = line.block;
                let bottom = top + line.height.max(U::from_raw(1));
                // The gaps outlast a line only if it took the first of them. Each gap is wider
                // than the one before, so the line's offer tells which it took.
                let indent = if self.committed == 0 {
                    p.settings.indent
                } else {
                    Z
                };
                let offer = line.available + indent;
                let first = |bottom: U| gaps(top, bottom, 1).first().copied();
                let kept = !moved
                    && floats.is_none_or(|(index, _)| {
                        index.is_only_gap(rects, origin.y + top, origin.y + bottom)
                            || first(top + U::from_raw(1)).is_some_and(|gap| {
                                (gap.1 - gap.0).max(Z) == offer && first(bottom) == Some(gap)
                            })
                    });
                if let Some(&(at, node)) = self.deferred.front().filter(|&&(at, _)| {
                    !f.intrinsic()
                        && at >= line.source.start
                        && (at < line.source.end || at == line.source.end && !line.forced)
                }) {
                    self.deferred.pop_front();
                    match Child::new(f, ctx, node) {
                        Ok(child) => {
                            // A line beside an earlier float can move below that one.
                            self.own_floats =
                                offer >= p.settings.width || self.own_floats && !moved;
                            let content = p.float_after_content(line.bytes.start, at);
                            let after = match content.filter(|_| self.own_floats) {
                                Some(float) => {
                                    self.moved = moved;
                                    AfterFloat::LineStays(line.block, float)
                                }
                                None => AfterFloat::LineAgain,
                            };
                            self.placing = Some((child, after));
                        }
                        Err(error) => return InlineStep::Work(error.into()),
                    }
                } else {
                    self.committed += 1;
                    self.own_floats = false;
                    if f.intrinsic() {
                        let indent = if self.committed == 1 {
                            p.settings.indent
                        } else {
                            Z
                        };
                        let width = if self.min_pass {
                            p.minimum_line_width(&line)
                        } else {
                            let [from, to] = [line.source.start, line.source.end];
                            line.max_content_used
                                + self.inline_line_float_width(ctx, from, to, !line.forced)
                        };
                        self.intrinsic_width = self.intrinsic_width.max(indent + width);
                    } else {
                        #[cfg(debug_assertions)]
                        {
                            budget.layout_work.line_boxes += 1;
                        }
                        if let Some(rows) = &p.styles[0].properties {
                            let [over, under] = rows.trim;
                            if let Some(over) = over.filter(|_| self.committed == 1) {
                                self.start.y = self.start.y - (line.baseline - over);
                            }
                            let below = |under| line.height - line.baseline - under;
                            self.below = under.map_or(Z, below);
                        }
                        let direction = p.line_direction(&line);
                        // An overfull line stays aligned to the start edge of
                        // its paragraph's resolved base, whatever `text-align`
                        // says (CSS Text 3 §6.1). A right-to-left start is the
                        // right end of the line's own offer.
                        let inline_shift = if direction == Direction::Rtl {
                            let offer = if rects.is_empty() {
                                p.settings.width
                            } else {
                                gaps(top, bottom, 0)
                                    .first()
                                    .map_or(p.settings.width, |&(_, right)| right)
                            };
                            (offer - line.origin - line.used).min(Z)
                        } else {
                            Z
                        };
                        // Only positioned boxes' places: no glyph, no forced
                        // break, no box of its own on the line.
                        let placeholders = f.applies(BlockRule::PlaceholderPhantomLine)
                            && !line.forced
                            && line.glyphs.is_empty()
                            && !line.atomics.is_empty()
                            && line
                                .atomics
                                .iter()
                                .all(|a| !self.fragments.contains_key(&a.node))
                            && line.pieces.iter().all(|piece| piece.atomic.is_some());
                        if !kept {
                            let ex = f.extras();
                            ex.dirty_exclusions |= ex.bands_from.take().is_some();
                        }
                        self.line_start = self.job.line_start();
                        self.bands_before = f.extras.as_deref().and_then(|ex| ex.bands_from);
                        self.emit = Some(crate::line_output::LineOutput::new(
                            f,
                            line,
                            self.start,
                            inline_shift,
                            placeholders,
                            direction,
                        ));
                    }
                }
                InlineStep::Work(FrameStep::Continue)
            }
            Ready::Ready(None) => {
                // The end of the text is no line, and leaves the gaps as they were.
                if let Some((ex, retained)) = f.extras.as_deref_mut().zip(retained) {
                    (ex.bands_from, ex.dirty_exclusions) = retained;
                }
                let Some((_, node)) = self.deferred.pop_front() else {
                    return self.finish_pass(f, ctx);
                };
                match Child::new(f, ctx, node) {
                    Ok(child) => self.placing = Some((child, AfterFloat::NextLine)),
                    Err(error) => return InlineStep::Work(error.into()),
                }
                InlineStep::Work(FrameStep::Continue)
            }
        }
    }

    fn cache_key(&self, f: &MeasuredBlockFrame, ctx: &StepContext<'_>) -> Option<PreparedCacheKey> {
        #[cfg(debug_assertions)]
        if f.omitted_place().is_some() {
            return None;
        }
        if !self.plain_cacheable
            || self.styles_slice().len() != 1
            || !self.box_edges.is_empty()
            || !self.vertical_calc.is_empty()
            || !self.deferred.is_empty()
            || !self.fragments.is_empty()
            || self.has_varying_atomic
        {
            return None;
        }
        let (run, digest) = (self.run_index, self.text_digest);
        Some(PreparedCacheKey::new(f, ctx, run, digest, self.source))
    }

    fn inline_line_float_width(
        &mut self,
        ctx: &StepContext<'_>,
        line_start: usize,
        line_end: usize,
        include_end: bool,
    ) -> U {
        let dir = ctx.tree.style(ctx.node).writing.direction;
        let (mut run, mut peak) = if self.committed <= 1 {
            (
                core::mem::take(&mut self.leading_float_run),
                core::mem::take(&mut self.leading_float_peak),
            )
        } else {
            ([Z; 2], Z)
        };
        peak = peak.max(run[0] + run[1]);
        let mut next = 0usize;
        while let Some(&(at, node, max_outer)) = self.inline_floats.get(next) {
            let on_line = at >= line_start && (at < line_end || (at == line_end && include_end));
            if !on_line {
                if at < line_start {
                    next += 1;
                    continue;
                }
                break;
            }
            let style = ctx.tree.style(node);
            let clear_left = clears(style.clear, true, dir);
            let clear_right = clears(style.clear, false, dir);
            if (clear_left && run[0] > Z) || (clear_right && run[1] > Z) {
                let sum = run[0] + run[1];
                if clear_left {
                    run[0] = Z;
                }
                if clear_right {
                    run[1] = Z;
                }
                peak = if run == [Z; 2] && clear_left && clear_right {
                    Z
                } else {
                    peak.max(sum)
                };
            }
            let side = usize::from(!left(style.float, dir));
            run[side] = run[side] + max_outer;
            peak = peak.max(run[0] + run[1]);
            next += 1;
        }
        if next > 0 {
            self.inline_floats.drain(..next);
        }
        peak
    }

    fn finish_pass(&mut self, f: &mut MeasuredBlockFrame, ctx: &StepContext<'_>) -> InlineStep {
        if f.intrinsic() && !self.min_pass {
            // Floats after the last line, or all floats of a paragraph without lines.
            if self.committed == 0 || !self.inline_floats.is_empty() {
                let float_width = self.inline_line_float_width(ctx, 0, usize::MAX, true);
                self.intrinsic_width = self.intrinsic_width.max(float_width);
            }
            f.intrinsics.max_content = f.intrinsics.max_content.max(self.intrinsic_width);
            self.min_pass = true;
            self.intrinsic_width = Z;
            self.committed = 0;
            self.shifts = None;
            if self.has_varying_atomic {
                self.prepared = None;
                self.job = LineJob::default();
            } else {
                self.min_filter = Some((0, 0));
            }
            InlineStep::Work(FrameStep::Continue)
        } else {
            if f.intrinsic() {
                f.intrinsics.min_content = f.intrinsics.min_content.max(self.intrinsic_width);
            } else if self.below != Z {
                f.cursor = LayoutSum::ZERO.add_unit(f.cursor() - self.below);
            }
            f.font_services = self.shaper.services.take();
            InlineStep::Done
        }
    }
}
/// A box with no padding, border or margin on any side, not positioned,
/// none of whose inline children has an inline margin, another font or a
/// shifted baseline, generates no box of its own: its rectangles are its
/// contents' (the pinned browser's culled-inline controls).
fn culled(
    ctx: &StepContext<'_>,
    n: NodeKey,
    padding: LayoutSides,
    margin: LayoutSides,
) -> Result<bool, UnitDiagnostic> {
    let s = ctx.tree.style(n);
    if padding != LayoutSides::default()
        || s.border != LayoutSides::default()
        || margin != LayoutSides::default()
        || s.position != Position::Static
    {
        return Ok(false);
    }
    let font = &ctx.tree.text_style(n).font;
    for &child in ctx.tree.children(n) {
        let c = ctx.tree.style(child);
        if c.display != Display::Inline || ctx.tree.has_measured_leaf(child) {
            continue;
        }
        let text = ctx.tree.text_style(child);
        let [left, right] = [c.margin[3], c.margin[1]];
        let zero = |v: LengthValue| match v {
            LengthValue::Px(px) => px == 0.,
            LengthValue::Percent(p) => p == 0.,
            LengthValue::Auto => true,
            _ => false,
        };
        if !zero(left)
            || !zero(right)
            || text.font != *font
            || text.vertical_align != VerticalAlign::Baseline
        {
            return Ok(false);
        }
    }
    Ok(true)
}
fn baseline(style: &TextStyle) -> TextStyle {
    TextStyle {
        vertical_align: VerticalAlign::Baseline,
        ..style.clone()
    }
}

impl Drop for Paragraph {
    fn drop(&mut self) {
        self.preparing = None;
        self.prepared = None;
        if let Some(styles) = self.moving.take() {
            self.arena.retire_values(*styles);
        }
        if let Some(styles) = self.styles.take() {
            if styles.len() > 8 {
                if let Ok(styles) = alloc::rc::Rc::try_unwrap(styles) {
                    self.arena.retire_values(styles);
                }
            }
        }
        if !self.fragments.is_empty() {
            self.arena
                .retire_values(core::mem::take(&mut self.fragments));
        }
    }
}
