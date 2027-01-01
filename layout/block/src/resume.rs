//! Incremental resume for plain horizontal block containers whose children form
//! an independent vertical flow with non-self-collapsing boxes.
use super::content_alignment;
use super::geometry::*;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use exact_layout::*;

const BASELINE_SCAN: usize = 16;
/// In a scroll container. All rows of a list more than twice as long are laid out where it finds
/// none.
const SCROLL_BASELINE_SCAN: usize = 1024;

#[inline]
fn plain_flow(s: &BoxStyle, space: &ConstraintSpace) -> bool {
    s.display == Display::Block
        && s.writing == Writing::default()
        && s.aspect_ratio.is_none()
        && s.block.is_none()
        && !content_alignment::Alignment::new(s).is_active()
        && plain_justify_items(s)
        && space.fragmentainer.is_none()
        && space.incoming_break.is_none()
        && space.exclusions.is_none()
        && space.clearance_floor.is_none()
        && space.writing == Writing::default()
}

pub(crate) fn container(
    metrics: &Metrics,
    s: &BoxStyle,
    space: &ConstraintSpace,
    separate: bool,
) -> bool {
    separate
        && !s.is_scroll_container()
        && plain_flow(s, space)
        && metrics.inner(0).is_some()
        && !metrics.grows[0]
        && metrics.size[1].is_none()
        && metrics.block_bounds()[1] == U::MAX
        && metrics.min[1] == metrics.edges[1]
}

pub(crate) fn scroll_container(
    tree: &dyn LayoutTree,
    node: NodeKey,
    metrics: &Metrics,
    s: &BoxStyle,
    space: &ConstraintSpace,
) -> bool {
    // In forward flow the leading edge clips each child's bounds. The
    // trailing edge enters only at publication, once the port has a height.
    s.is_scroll_container()
        && plain_flow(s, space)
        // In an orthogonal flow, percentage padding reads the basis of percentage heights.
        && !space.orthogonal_flow
        && s.scrollbar_gutter == LayoutSides::default()
        && !space.content_block_limits(s).any()
        && metrics.definite == [true; 2]
        && matches!(
            space.fixed,
            [Some((_, Definite(true))), Some((_, Definite(true)))]
        )
        // The parent has fixed the port's height. Check descendants at each row.
        && (!tree.deps(node).reads_basis(1, false)
            || s.only_height_reads_block_basis(tree.calc_table()))
}

pub(crate) fn independent_height(
    tree: &dyn LayoutTree,
    node: NodeKey,
    s: &BoxStyle,
    quirks: bool,
) -> bool {
    let (deps, hints) = (tree.deps(node), tree.hints(node));
    if hints.unproven_natural_height == 0 && !deps.reads_basis(1, false)
        || ConstraintSpace::keeps_no_outer_height(deps, hints)
    {
        return true;
    }
    // A plain auto-height section offers its children an indefinite height.
    // Quirks mode can forward the port's percentage basis through that section.
    !quirks
        && s.display == Display::Block
        && s.position == Position::Static
        && s.size == [LengthValue::Auto; 2]
        && !s.uses_intrinsic_keyword(0)
        && s.min_size[1].is_auto()
        && s.max_size[1].is_auto()
        && s.aspect_ratio.is_none()
        && s.block.is_none()
        && s.overflow == [Overflow::Visible; 2]
        && s.leaf_sizing == LeafSizing::Intrinsic
        && !tree.has_measured_leaf(node)
        && !tree.children(node).is_empty()
}

/// Whether nothing but its content and limits in px gives a button its width.
fn button_width_ok(s: &BoxStyle) -> bool {
    s.aspect_ratio.is_none()
        && !s.has_intrinsic_bounds(0)
        && !s.uses_intrinsic_keyword(0)
        && !s.uses_stretch(0)
        && !s.uses_stretch(1)
}

#[inline]
pub(crate) fn child_style_ok(s: &BoxStyle) -> bool {
    reusable_row(s, false)
}

#[inline]
pub(crate) fn reusable_row(s: &BoxStyle, scroll: bool) -> bool {
    matches!(s.display, Display::Block | Display::Flex | Display::Grid)
        && (s.position == Position::Static
            || scroll && s.position == Position::Sticky
            || scroll && s.position == Position::Relative && s.inset == [LengthValue::Auto; 4])
        && !s.margin.contains(&LengthValue::Auto)
        && plain_placement(s)
}

#[inline]
pub(crate) fn child_placed_ok(
    f: &Fragment,
    cs: &BoxStyle,
    m: LayoutSides,
    x: U,
    inner_w: U,
    left: U,
) -> bool {
    f.provisional.is_none()
        && f.exclusions_out.is_none()
        && child_fits(&ChildSummary::new(f, cs), m, x, inner_w, left)
}

/// `child_placed_ok` for a child that the fast path has answered.
#[inline]
pub(crate) fn child_fits(f: &ChildSummary, m: LayoutSides, x: U, inner_w: U, left: U) -> bool {
    if f.self_collapsing
        || f.hands_up
        || f.proof == HeightProof::Unproved
        || m.top < Z
        || m.bottom < Z
        // A descendant's negative margin moves the box, or ends the content inside it.
        || f.bfc_block_offset.is_some_and(|lead| lead < Z)
        || f.end_margin_strut.negative != Z
    {
        return false;
    }
    let r = f.overflow;
    r.y >= Z
        && i64::from(r.y.raw()) + i64::from(r.height.raw()) <= i64::from(f.size.height.raw())
        && i64::from(x.raw()) + i64::from(r.x.raw()) >= i64::from(left.raw())
        && i64::from(x.raw()) + i64::from(r.x.raw()) + i64::from(r.width.raw())
            <= i64::from(left.raw()) + i64::from(inner_w.raw())
}

pub(crate) enum ResumeStep {
    Continue,
    Ask(Question),
    Done(ChildList, U, Baselines),
    Abort,
    Error(UnitDiagnostic),
}

/// Resumed block layout, held opaquely behind a trait object so binaries that
/// never call `resume` link none of it (P9).
pub(crate) trait Resuming {
    fn step(
        &mut self,
        ctx: &StepContext<'_>,
        metrics: &Metrics,
        space: &ConstraintSpace,
        scroll: Option<&mut ScrollContent>,
    ) -> ResumeStep;
    fn receive(
        &mut self,
        ctx: &StepContext<'_>,
        metrics: &Metrics,
        space: &ConstraintSpace,
        scroll: Option<&mut ScrollContent>,
        answer: FrameAnswer,
    ) -> ResumeStep;
}

pub(crate) struct Resume {
    list: ChildList,
    end: usize,
    same_len: bool,
    index: usize,
    cursor: LayoutSum,
    pending: MarginStrut,
    /// State saved for the child currently being asked.
    asking: Option<AskingChild>,
    /// Whether the rows read percentage heights as in quirks mode.
    quirks: bool,
}

struct AskingChild {
    node: NodeKey,
    m: LayoutSides,
    strut: MarginStrut,
    bfc: bool,
    base: U,
}

impl AskingChild {
    fn space(&self, inner_w: U, metrics: &Metrics, space: &ConstraintSpace) -> ConstraintSpace {
        let avail_w = (inner_w - self.m.left - self.m.right).max(Z);
        let inner_h = metrics.child_block_basis(space);
        ConstraintSpace {
            available: [
                Available::Definite(avail_w),
                inner_h.map_or(Available::MaxContent, Available::Definite),
            ],
            percent_basis: [Some(inner_w), inner_h],
            new_formatting_context: self.bfc,
            margin_strut: if self.bfc {
                MarginStrut::default()
            } else {
                self.strut
            },
            writing: Writing::default(),
            env: space.env,
            ..Default::default()
        }
    }
}

fn has_edge_baselines(
    arena: &FragmentArena,
    tree: &dyn LayoutTree,
    children: &[NodeKey],
    list: &ChildList,
) -> bool {
    let len = list.len();
    if len <= BASELINE_SCAN * 2 {
        return true;
    }
    let has_first = (0..BASELINE_SCAN).any(|i| {
        list.get(i)
            .is_some_and(|p| arena.with(p.fragment, |f| f.baselines.first.is_some()))
    });
    if !has_first {
        return false;
    }
    (len - BASELINE_SCAN..len).rev().any(|i| {
        let Some(p) = list.get(i) else { return false };
        let Some(&ch) = children.get(i) else {
            return false;
        };
        let disp = tree.style(ch).display;
        arena.with(p.fragment, |f| {
            super::alignment_baseline(disp, f.baselines).is_some()
        })
    })
}

/// A placed child's offset without its relative inset, where that reads no percentage.
fn y_in_flow(placed: &PlacedChild, style: &BoxStyle, calc: &CalcTable) -> Option<U> {
    if style.position != Position::Relative || style.inset == [LengthValue::Auto; 4] {
        return Some(placed.offset.y);
    }
    let [top, _, bottom, _] = style.inset;
    if top.reads_basis(calc) || bottom.reads_basis(calc) {
        return None;
    }
    let shift = relative_offset(style.inset, [None; 2], Writing::default(), calc).ok()?;
    Some(placed.offset.y - shift.y)
}

pub(crate) fn compute_baselines(
    arena: &FragmentArena,
    tree: &dyn LayoutTree,
    children: &[NodeKey],
    list: &ChildList,
) -> Option<Baselines> {
    baselines_within(BASELINE_SCAN, arena, tree, children, list)
}

/// The baselines of the first and the last child with one, among this many at each end: `None`
/// where a longer list has none there.
fn baselines_within(
    scan: usize,
    arena: &FragmentArena,
    tree: &dyn LayoutTree,
    children: &[NodeKey],
    list: &ChildList,
) -> Option<Baselines> {
    let len = children.len();
    if list.len() != len {
        return None;
    }
    let mut bl = Baselines::default();
    if len == 0 {
        return Some(bl);
    }
    // Vertical text gives a horizontal block no baseline.
    let vertical = |i: usize| tree.style(children[i]).writing.mode.is_vertical();
    let front_end = if len <= scan * 2 { len } else { scan };
    for i in 0..front_end {
        let p = list.get(i)?;
        let first = arena.with(p.fragment, |f| f.baselines.first);
        if let Some(first) = first.filter(|_| !vertical(i)) {
            bl.first = Some(y_in_flow(p, tree.style(children[i]), tree.calc_table())? + first);
            break;
        }
    }
    if bl.first.is_none() && len > scan * 2 {
        return None;
    }
    let back_start = if len <= scan * 2 { 0 } else { len - scan };
    for i in (back_start..len).rev() {
        let p = list.get(i)?;
        let disp = tree.style(children[i]).display;
        let last = arena.with(p.fragment, |f| super::alignment_baseline(disp, f.baselines));
        if let Some(last) = last.filter(|_| !vertical(i)) {
            bl.last = Some(y_in_flow(p, tree.style(children[i]), tree.calc_table())? + last);
            break;
        }
    }
    if bl.last.is_none() && len > scan * 2 {
        return None;
    }
    Some(bl)
}

/// The margins of a child that `resume` can place, in a scroll container or not: with none below
/// zero.
pub(crate) fn flow_margins(
    style: &BoxStyle,
    inner_w: U,
    calc: &CalcTable,
    scroll: bool,
) -> Option<LayoutSides> {
    if !reusable_row(style, scroll) {
        return None;
    }
    let m = block_margins(style, Some(inner_w), calc).ok()?;
    (m.top >= Z && m.bottom >= Z).then_some(m)
}

/// The end of a placed child, and the margins after it that the next can collapse with.
pub(crate) fn flow_after(
    arena: &FragmentArena,
    placed: &PlacedChild,
    style: &BoxStyle,
    inner_w: U,
    calc: &CalcTable,
    scroll: bool,
) -> Option<(LayoutSum, MarginStrut)> {
    let m = flow_margins(style, inner_w, calc, scroll)?;
    let (height, end, self_collapsing) = arena.with(placed.fragment, |f| {
        (f.size.height, f.end_margin_strut, f.self_collapsing)
    });
    let cursor = LayoutSum::ZERO.add_unit(placed.offset.y).add_unit(height);
    (!self_collapsing).then(|| (cursor, margin(end, m.bottom)))
}

impl Resume {
    pub fn new(ctx: ChildResume<'_>, space: &ConstraintSpace, quirks: bool) -> Option<Self> {
        let parent = ctx.tree.style(ctx.node);
        let calc = ctx.tree.calc_table();
        let metrics = Metrics::new(parent, space, calc).ok()?;
        let sep = ctx.tree.parent(ctx.node).is_none()
            || space.new_formatting_context
            || super::separate(parent);
        let scrolls = ctx.scroll.is_some();
        let resumes = if scrolls {
            scroll_container(ctx.tree, ctx.node, &metrics, parent, space)
        } else {
            container(&metrics, parent, space, sep)
        };
        if !resumes {
            return None;
        }
        let list = ctx.children;
        let children = ctx.tree.children(ctx.node);
        if ctx.first > list.len() || children.is_empty() {
            return None;
        }
        let same_len = children.len() == list.len();
        if same_len && !scrolls && !has_edge_baselines(ctx.arena, ctx.tree, children, &list) {
            return None;
        }
        let end = if same_len { ctx.end } else { children.len() };
        let inner_w = metrics.inner(0)?;
        let (cursor, pending) = if let Some(prev_i) = ctx.first.checked_sub(1) {
            let prev_style = ctx.tree.style(*children.get(prev_i)?);
            let prev = list.get(prev_i)?;
            flow_after(ctx.arena, prev, prev_style, inner_w, calc, scrolls)?
        } else {
            (
                LayoutSum::ZERO.add_unit(metrics.start.y),
                MarginStrut::default(),
            )
        };
        Some(Self {
            list,
            end,
            same_len,
            index: ctx.first,
            cursor,
            pending,
            asking: None,
            quirks,
        })
    }

    fn finish_layout(
        &mut self,
        ctx: &StepContext<'_>,
        metrics: &Metrics,
        scroll: Option<&mut ScrollContent>,
    ) -> ResumeStep {
        let children = ctx.tree.children(ctx.node);
        let len = children.len();
        let Some(last) = self.list.get(len - 1) else {
            return ResumeStep::Abort;
        };
        let last_style = ctx.tree.style(children[len - 1]);
        let calc = ctx.tree.calc_table();
        let scrolls = scroll.is_some();
        let Some((cursor, pending)) = metrics
            .inner(0)
            .and_then(|inner_w| flow_after(ctx.arena, last, last_style, inner_w, calc, scrolls))
        else {
            return ResumeStep::Abort;
        };
        let end_cur = cursor.add_unit(sum(pending));
        let height = metrics.used(1, end_cur.sub_unit(metrics.start.y).saturate_to_unit());
        let scan = if scrolls {
            SCROLL_BASELINE_SCAN
        } else {
            BASELINE_SCAN
        };
        let baselines = baselines_within(scan, ctx.arena, ctx.tree, children, &self.list);
        let Some(baselines) = baselines else {
            return ResumeStep::Abort;
        };
        if let Some(content) = scroll {
            // No row reaches below the last one, unless their offsets saturate.
            let end = end_cur.add_unit(metrics.padding.bottom);
            if end.saturate_to_unit() == U::MAX {
                return ResumeStep::Abort;
            }
            content.include_block_flow_end(end);
        }
        let list = core::mem::take(&mut self.list);
        ResumeStep::Done(list, height, baselines)
    }

    fn place_and_advance(
        &mut self,
        ctx: &StepContext<'_>,
        metrics: &Metrics,
        scroll: Option<&mut ScrollContent>,
        cs: &BoxStyle,
        id: FragmentId,
        m: LayoutSides,
        strut: MarginStrut,
        bfc: bool,
        base: U,
    ) -> bool {
        let Some(inner_w) = metrics.inner(0) else {
            return false;
        };
        let x = metrics.start.x + m.left;
        let (ok, size, end_strut, bfc_off) = ctx.arena.with(id, |f| {
            (
                child_placed_ok(f, cs, m, x, inner_w, metrics.start.x),
                f.size,
                f.end_margin_strut,
                f.bfc_block_offset,
            )
        });
        if !ok {
            return false;
        }
        let lead = if bfc {
            sum(strut)
        } else {
            bfc_off.unwrap_or_else(|| sum(strut))
        };
        let offset_y = base + lead;
        let placed = PlacedChild {
            fragment: id,
            offset: point(x, offset_y),
        };
        if let Some(content) = scroll {
            content.include_flow(placed.offset, size, m, metrics.padding, [false; 2]);
        }
        if self.index < self.list.len() {
            self.list.replace(ctx.arena, self.index, placed);
        } else {
            self.list.extend([(ctx.arena, placed)]);
        }
        self.cursor = (self.cursor)
            .add_unit(offset_y - base)
            .add_unit(size.height);
        self.pending = margin(end_strut, m.bottom);
        self.index += 1;
        true
    }

    /// Goes on with the next row, which needs no answer where its last layout stands.
    #[inline(always)]
    fn row(
        &mut self,
        ctx: &StepContext<'_>,
        metrics: &Metrics,
        space: &ConstraintSpace,
        mut scroll: Option<&mut ScrollContent>,
    ) -> ResumeStep {
        let children = ctx.tree.children(ctx.node);
        let len = children.len();
        if self.index == len {
            return self.finish_layout(ctx, metrics, scroll);
        }
        let key = children[self.index];
        let cs = ctx.tree.style(key);
        let scrolls = scroll.is_some();
        if !reusable_row(cs, scrolls) {
            return ResumeStep::Abort;
        }
        let Some(inner_w) = metrics.inner(0) else {
            return ResumeStep::Abort;
        };
        let m = match block_margins(cs, Some(inner_w), ctx.tree.calc_table()) {
            Ok(m) => m,
            Err(e) => return ResumeStep::Error(e),
        };
        if m.top < Z || m.bottom < Z {
            return ResumeStep::Abort;
        }
        let bfc = super::separate(cs) || ctx.tree.has_measured_leaf(key);
        let strut = margin(self.pending, m.top);
        let base = self.cursor.saturate_to_unit();

        // Untouched tail child: check the 4-condition margin-strut early stop or slide.
        if self.same_len && self.index >= self.end {
            let Some(old) = self.list.get(self.index).copied() else {
                return ResumeStep::Abort;
            };
            let (old_node, old_space_id, old_h, old_end, old_sc, old_bfc_off, old_ok) =
                ctx.arena.with(old.fragment, |f| {
                    (
                        f.node,
                        f.key.0,
                        f.size.height,
                        f.end_margin_strut,
                        f.self_collapsing,
                        f.bfc_block_offset,
                        child_placed_ok(f, cs, m, old.offset.x, inner_w, metrics.start.x),
                    )
                });
            if old_node != key || old_sc || !old_ok {
                return ResumeStep::Abort;
            }
            let strut_matches = bfc || ctx.arena.space(old_space_id).margin_strut == strut;
            if strut_matches {
                let lead = if bfc {
                    sum(strut)
                } else {
                    old_bfc_off.unwrap_or_else(|| sum(strut))
                };
                let offset_y = base + lead;
                // 4-condition early stop: same length, non-self-collapsing, identical
                // incoming margin strut, and identical block offset -> untouched tail stands.
                if self.index > 0 && offset_y == old.offset.y {
                    return self.finish_layout(ctx, metrics, scroll);
                }
                let x = metrics.start.x + m.left;
                let placed = PlacedChild {
                    fragment: old.fragment,
                    offset: point(x, offset_y),
                };
                self.list.replace(ctx.arena, self.index, placed);
                self.cursor = self.cursor.add_unit(offset_y - base).add_unit(old_h);
                self.pending = margin(old_end, m.bottom);
                self.index += 1;
                return ResumeStep::Continue;
            }
            // Margin strut changed into a non-BFC tail child: re-layout this tail child.
        } else if scrolls && !independent_height(ctx.tree, key, cs, self.quirks) {
            return ResumeStep::Abort;
        } else if self.index < self.end {
            // Inside edited range: reuse previous child if its observed inputs still stand.
            if let Some(fragment) = ctx.previous_child(key) {
                let strut_matches =
                    bfc || (ctx.arena).with_space(fragment, |_, space| space.margin_strut == strut);
                let row = scroll.as_deref_mut();
                if strut_matches
                    && self.place_and_advance(ctx, metrics, row, cs, fragment, m, strut, bfc, base)
                {
                    return ResumeStep::Continue;
                }
            }
        }

        let fits = super::button_fits(cs);
        if fits && !button_width_ok(cs) {
            return ResumeStep::Abort;
        }
        let ask = AskingChild {
            node: key,
            m,
            strut,
            bfc,
            base,
        };
        let child_space = ask.space(inner_w, metrics, space);
        self.asking = Some(ask);
        ResumeStep::Ask(if fits {
            let known = HeightKnown::First;
            super::MeasuredBlockFrame::width_question(ctx, key, &child_space, known, true)
        } else {
            Question {
                node: key,
                solver: super::solver(cs),
                kind: QuestionKind::Layout(child_space),
            }
        })
    }
}

impl Resuming for Resume {
    fn step(
        &mut self,
        ctx: &StepContext<'_>,
        metrics: &Metrics,
        space: &ConstraintSpace,
        mut scroll: Option<&mut ScrollContent>,
    ) -> ResumeStep {
        for _ in 0..CHUNK_SIZE {
            let step = self.row(ctx, metrics, space, scroll.as_deref_mut());
            if !matches!(step, ResumeStep::Continue) {
                return step;
            }
        }
        ResumeStep::Continue
    }

    fn receive(
        &mut self,
        ctx: &StepContext<'_>,
        metrics: &Metrics,
        space: &ConstraintSpace,
        scroll: Option<&mut ScrollContent>,
        answer: FrameAnswer,
    ) -> ResumeStep {
        let Some(ask) = self.asking.take() else {
            return ResumeStep::Abort;
        };
        let cs = ctx.tree.style(ask.node);
        let id = match answer {
            FrameAnswer::Layout(id) => id,
            FrameAnswer::Intrinsic(sizes) => {
                let Some(inner_w) = metrics.inner(0) else {
                    return ResumeStep::Abort;
                };
                let mut child_space = ask.space(inner_w, metrics, space);
                let own = match Metrics::new(cs, &child_space, ctx.tree.calc_table()) {
                    Ok(own) => own,
                    Err(e) => return ResumeStep::Error(e),
                };
                let width = own.clamp(0, sizes.fit(child_space.available[0]));
                child_space.fixed[0] = Some((width, Definite(true)));
                child_space.available[0] = Available::Definite(width);
                if cs.display.is_grid_like() {
                    child_space.auto_inline = AutoInline::FitContent;
                }
                let question = Question {
                    node: ask.node,
                    solver: super::solver(cs),
                    kind: QuestionKind::Layout(child_space),
                };
                self.asking = Some(ask);
                return ResumeStep::Ask(question);
            }
        };
        if !self.place_and_advance(
            ctx, metrics, scroll, cs, id, ask.m, ask.strut, ask.bfc, ask.base,
        ) {
            return ResumeStep::Abort;
        }
        ResumeStep::Continue
    }
}

impl super::MeasuredBlockFrame {
    #[cold]
    #[inline(never)]
    pub(crate) fn try_resume(&mut self, saved: &SavedChildren<'_>) -> bool {
        #[cfg(debug_assertions)]
        if self.omitted.is_some() {
            return false;
        }
        if !matches!(self.kind, super::QuestionTag::Layout) {
            return false;
        }
        if let Some((children, baselines, content)) = saved.resized_scroll() {
            let ex = self.extras();
            ex.scroll_content = Some(content);
            ex.shared_chunks = children.len().div_ceil(CHUNK_SIZE) as u32;
            self.children = children;
            self.baselines = baselines;
            return true;
        }
        let resumed = saved.placements().and_then(|ctx| {
            let scroll = ctx.scroll;
            let resume = Resume::new(ctx, &self.space, self.quirks_percentage_heights)?;
            Some((resume, scroll))
        });
        if let Some((resume, scroll)) = resumed {
            let ex = self.extras();
            ex.scroll_content = scroll;
            ex.resume = Some(Box::new(resume));
            true
        } else {
            false
        }
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn step_resume(&mut self, ctx: &StepContext<'_>, answering: bool) -> FrameStep {
        let ex = self.extras.as_deref_mut().unwrap();
        let mut resume = ex.resume.take().unwrap();
        let scroll = ex.scroll_content.as_mut();
        let step = if answering {
            let answer = ctx.child.unwrap().expect("resumed block child answer");
            resume.receive(ctx, &self.metrics, &self.space, scroll, answer)
        } else {
            resume.step(ctx, &self.metrics, &self.space, scroll)
        };
        match step {
            ResumeStep::Continue => {
                self.extras().resume = Some(resume);
                self.phase = super::Phase::Resume;
                FrameStep::Continue
            }
            ResumeStep::Ask(q) => {
                self.extras().resume = Some(resume);
                self.phase = super::Phase::ResumeAnswer;
                FrameStep::Ask(q)
            }
            ResumeStep::Done(children, height, baselines) => {
                self.children = children;
                self.height = height;
                self.baselines = baselines;
                self.has_content = true;
                self.adjoins = false;
                self.independent = true;
                self.phase = super::Phase::Publish;
                FrameStep::Continue
            }
            ResumeStep::Error(e) => e.into(),
            ResumeStep::Abort => {
                drop(resume);
                if let Some(content) = self.scroll_content_mut() {
                    *content = ScrollContent::default();
                }
                self.children = ChildList::with_hint(ctx.tree.children(ctx.node).len());
                self.index = 0;
                self.cursor = LayoutSum::ZERO.add_unit(self.metrics.start.y);
                self.pending = MarginStrut::default();
                self.has_content = false;
                self.adjoins = !self.separate && self.metrics.start.y == Z;
                if self.adjoins {
                    self.pending = self.leading;
                }
                self.baselines = Baselines::default();
                self.overflow = LayoutRect::default();
                self.independent = false;
                self.phase = super::Phase::Children;
                FrameStep::Continue
            }
        }
    }
}

#[test]
fn a_measured_block_frame_has_no_raw_text_cursor() {
    let node = NodeKey::default();
    let kind = QuestionKind::Layout(ConstraintSpace::default());
    let measured = super::block_factory_with_measured_leaves(node, &kind).unwrap();
    let raw = super::block_factory_without_inline(node, &kind).unwrap();
    let measured_bytes = std::mem::size_of_val(&*measured);
    let raw_bytes = std::mem::size_of_val(&*raw);
    println!("block frame: measured {measured_bytes} B, raw {raw_bytes} B");
    assert!(measured_bytes < raw_bytes);
}

/// The limit is what a plain block needs. A scroll container or a button adds nothing to it.
#[test]
fn a_resumed_block_holds_no_scroll_state() {
    let bytes = std::mem::size_of::<Resume>();
    println!("resumed block: {bytes} B");
    assert!(bytes <= 144);
}
