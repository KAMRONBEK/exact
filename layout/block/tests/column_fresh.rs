//! Edited against fresh where it can go wrong: generated multi-column
//! documents with floats, paragraphs at depth, negative margins, overlapping
//! siblings, forced and avoided breaks, orphans and widows, sequential and
//! balanced fill and spanners, under every kind of edit. After each edit
//! the session's layout is compared byte for byte (canonical fragment tree)
//! with a fresh session's layout of the same tree, a refusal with a
//! refusal. The readers' counter-examples run by name.
use crate::common;

use common::{block, px, space};
use exact_layout::*;
use std::num::{NonZeroU16, NonZeroU8};

fn registry() -> SolverRegistry {
    let mut registry = common::registry();
    exact_layout_columns::register_columns(&mut registry);
    registry
}

type Outcome = Result<CanonicalTree, LayoutRefusal>;

/// Lays out to completion: the canonical tree or the refusal, and the
/// columns cut and taken back (development builds only).
fn read(job: &mut LayoutJob, root: NodeKey) -> (Outcome, [u32; 2]) {
    // A write queued behind a running layout applies when that layout
    // ends: finish it, then lay the written tree out.
    while job.start(root, space(300), Solver::Block) == Err(LayoutRefusal::Busy) {
        let _ = read_current(job);
    }
    read_current(job)
}

fn read_current(job: &mut LayoutJob) -> (Outcome, [u32; 2]) {
    let mut work = [0; 2];
    loop {
        let mut budget = Budget::new(8);
        let answer = job.step(&mut budget);
        #[cfg(debug_assertions)]
        {
            work[0] += budget.layout_work.column_answers;
            work[1] += budget.layout_work.column_retained;
        }
        match answer {
            Poll::Done(layout) => {
                let mut tree = canonicalize_fragment_tree(job.arena(), layout.root);
                for fragment in &mut tree.fragments {
                    fragment.key.1 = Epoch(0);
                }
                return (Ok(tree), work);
            }
            Poll::Refused(refusal) => return (Err(refusal), work),
            Poll::Yielded => (),
            Poll::NeedsShaping(batch) => {
                for (ticket, input) in batch.requests {
                    let shaped = DeterministicShaper::default().shape(&input.request());
                    job.deliver_shaping(ticket, Ok(shaped)).unwrap();
                }
            }
        }
    }
}

fn fresh(tree: SimpleTree, root: NodeKey) -> (Outcome, [u32; 2]) {
    let releases = LayoutReleases::default();
    let mut job = releases.job(1, 1, tree, registry());
    read(&mut job, root)
}

struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
}

fn set_break(style: &mut BoxStyle, side: usize, value: ColumnBreak) {
    style.column_style_mut().breaks[side] = value;
}

fn set_count(style: &mut BoxStyle, count: u16, fill: ColumnFill) {
    style.column_style_mut().count = NonZeroU16::new(count);
    style.column_style_mut().fill = fill;
}

fn set_spans(style: &mut BoxStyle) {
    style.column_style_mut().spans_all = true;
}

fn text_style(r: &mut Random) -> TextStyle {
    let lines = |r: &mut Random| LineCount(std::num::NonZeroU8::new(1 + r.below(4) as u8).unwrap());
    TextStyle {
        white_space: WhiteSpace::PreWrap,
        line_height: Some(px(20)),
        orphans: lines(r),
        widows: lines(r),
        ..Default::default()
    }
}

fn breaks(style: &mut BoxStyle, r: &mut Random) {
    for side in 0..2 {
        let value = match r.below(6) {
            0 => ColumnBreak::Force,
            1 => ColumnBreak::Avoid,
            _ => ColumnBreak::Auto,
        };
        set_break(style, side, value);
    }
}

fn paragraph(tree: &mut SimpleTree, parent: NodeKey, r: &mut Random) -> NodeKey {
    let mut style = block();
    breaks(&mut style, r);
    let node = tree.insert(Some(parent), style);
    tree.set_text_style(node, text_style(r));
    tree.set_text(node, vec!["xx"; 1 + r.below(9) as usize].join("\n"));
    node
}

fn leaf(r: &mut Random) -> BoxStyle {
    let mut style = block();
    style.size[1] = LengthValue::Px(4. + r.below(70) as f32);
    if r.below(3) == 0 {
        style.margin[0] = LengthValue::Px(r.below(20) as f32 - 10.);
    }
    if r.below(4) == 0 {
        style.padding[0] = LengthValue::Px(3.);
        style.border.bottom = px(2);
    }
    breaks(&mut style, r);
    style
}

/// One child of the column content, of one of five kinds.
fn add_child(tree: &mut SimpleTree, parent: NodeKey, r: &mut Random, depth: u32) -> NodeKey {
    match r.below(6) {
        0 | 1 => paragraph(tree, parent, r),
        2 if depth < 3 => {
            let mut style = leaf(r);
            style.size[1] = LengthValue::Auto;
            let node = tree.insert(Some(parent), style);
            for _ in 0..1 + r.below(3) {
                add_child(tree, node, r, depth + 1);
            }
            node
        }
        3 => {
            let mut style = leaf(r);
            style.float = if r.below(2) == 0 {
                FloatSide::Left
            } else {
                FloatSide::Right
            };
            style.size[0] = LengthValue::Px(30. + r.below(100) as f32);
            style.size[1] = LengthValue::Px(4. + r.below(30) as f32);
            tree.insert(Some(parent), style)
        }
        4 if depth == 0 && r.below(3) == 0 => {
            let mut style = leaf(r);
            set_spans(&mut style);
            tree.insert(Some(parent), style)
        }
        _ => tree.insert(Some(parent), leaf(r)),
    }
}

fn build(seed: u64) -> (SimpleTree, NodeKey) {
    let mut r = Random(seed);
    let mut tree = SimpleTree::default();
    let height = if r.below(3) == 0 {
        LengthValue::Auto
    } else {
        LengthValue::Px(40. + r.below(140) as f32)
    };
    let mut style = common::sized(300., 0.);
    style.size[1] = height;
    let fill = if r.below(2) == 0 {
        ColumnFill::Auto
    } else {
        ColumnFill::Balance
    };
    set_count(&mut style, 2 + r.below(3) as u16, fill);
    let root = tree.insert(None, style);
    for _ in 0..3 + r.below(7) {
        add_child(&mut tree, root, &mut r, 0);
    }
    (tree, root)
}

/// Every node below the root, in document order.
fn descendants(tree: &SimpleTree, root: NodeKey) -> Vec<NodeKey> {
    let mut out = Vec::new();
    let mut stack: Vec<NodeKey> = tree.children(root).iter().rev().copied().collect();
    while let Some(node) = stack.pop() {
        out.push(node);
        stack.extend(tree.children(node).iter().rev().copied());
    }
    out
}

pub const KINDS: [&str; 14] = [
    "text",
    "width",
    "height",
    "margin",
    "float",
    "break",
    "orphans-widows",
    "add",
    "remove",
    "move",
    "container-inline",
    "container-block",
    "cancelled",
    "two-edits",
];

#[derive(Clone, Copy, Debug)]
struct Op {
    kind: usize,
    pick: usize,
    extra: u64,
}

fn restyle(tree: &mut SimpleTree, node: NodeKey, f: impl FnOnce(&mut BoxStyle)) {
    let mut style = tree.style(node).clone();
    f(&mut style);
    tree.set_style(node, style);
}

fn apply(tree: &mut SimpleTree, root: NodeKey, op: Op) {
    let nodes = descendants(tree, root);
    let pick = nodes[op.pick % nodes.len()];
    let extra = op.extra;
    match op.kind {
        0 => {
            if tree.children(pick).is_empty() {
                let mut r = Random(extra);
                tree.set_text_style(pick, text_style(&mut r));
                tree.set_text(pick, vec!["x"; 1 + extra as usize % 8].join("\n"));
            }
        }
        1 => restyle(tree, pick, |s| {
            s.size[0] = LengthValue::Px(20. + (extra % 200) as f32)
        }),
        2 => restyle(tree, pick, |s| {
            s.size[1] = LengthValue::Px(2. + (extra % 120) as f32)
        }),
        3 => restyle(tree, pick, |s| {
            s.margin[extra as usize % 2 * 2] = LengthValue::Px((extra % 30) as f32 - 15.)
        }),
        4 => restyle(tree, pick, |s| {
            s.float = match extra % 3 {
                0 => FloatSide::None,
                1 => FloatSide::Left,
                _ => FloatSide::Right,
            };
            if s.size[0] == LengthValue::Auto {
                s.size[0] = LengthValue::Px(60.);
            }
        }),
        5 => restyle(tree, pick, |s| {
            let value =
                [ColumnBreak::Auto, ColumnBreak::Avoid, ColumnBreak::Force][extra as usize % 3];
            set_break(s, extra as usize / 3 % 2, value)
        }),
        6 => {
            let mut style = tree.text_style(pick).clone();
            style.orphans = LineCount(std::num::NonZeroU8::new(1 + extra as u8 % 5).unwrap());
            style.widows = LineCount(std::num::NonZeroU8::new(1 + (extra / 5) as u8 % 5).unwrap());
            tree.set_text_style(pick, style);
        }
        7 => {
            let mut r = Random(extra);
            let parent = if extra % 2 == 0 { root } else { pick };
            add_child(tree, parent, &mut r, 1);
        }
        8 => {
            if nodes.len() > 2 {
                tree.remove(pick);
            }
        }
        9 => {
            let parent = tree.parent(pick).unwrap();
            let to = if extra % 2 == 0 { root } else { parent };
            let room = tree.children(to).len() - usize::from(tree.parent(pick) == Some(to));
            tree.reparent(pick, to, extra as usize % (room + 1));
        }
        10 => restyle(tree, root, |s| {
            s.size[0] = LengthValue::Px(150. + (extra % 150) as f32)
        }),
        _ => restyle(tree, root, |s| {
            s.size[1] = match extra % 4 {
                0 => LengthValue::Auto,
                _ => LengthValue::Px(30. + (extra % 150) as f32),
            }
        }),
    }
}

/// The ops of one generated step: one edit, or for the last two kinds a
/// pair of edits (the first's layout cancelled midway, or never started).
fn step_ops(r: &mut Random) -> (usize, Vec<Op>) {
    let kind = r.below(KINDS.len() as u64) as usize;
    let mut op = || Op {
        kind: r.below(12) as usize,
        pick: r.below(1 << 20) as usize,
        extra: r.below(1 << 20),
    };
    let ops = match kind {
        12 | 13 => vec![op(), op()],
        _ => {
            let mut one = op();
            one.kind = kind;
            vec![one]
        }
    };
    (kind, ops)
}

#[derive(Default, Debug)]
struct Tally {
    compared: u32,
    refused: u32,
    reasons: std::collections::BTreeMap<String, u32>,
    differing: Vec<(u64, usize, &'static str)>,
    edited_cuts: u64,
    fresh_cuts: u64,
    taken_back: u64,
}

fn run(seeds: std::ops::Range<u64>, steps: usize) -> Tally {
    let mut tally = Tally::default();
    for seed in seeds {
        let (tree, root) = build(seed);
        let releases = LayoutReleases::default();
        let mut job = releases.job(1, 1, tree, registry());
        let _ = read(&mut job, root);
        let mut r = Random(seed ^ 0x5eed);
        let mut history = Vec::new();
        for step in 0..steps {
            let (kind, ops) = step_ops(&mut r);
            if kind == 12 {
                let first = ops[0];
                assert_eq!(
                    job.write(move |t| apply(t, root, first)),
                    WriteDisposition::Applied
                );
                job.start(root, space(300), Solver::Block).unwrap();
                for _ in 0..1 + step % 5 {
                    if !matches!(job.step(&mut Budget::new(8)), Poll::Yielded) {
                        break;
                    }
                }
                let second = ops[1];
                assert_eq!(
                    job.write(move |t| apply(t, root, second)),
                    WriteDisposition::Applied
                );
            } else {
                for &op in &ops {
                    assert_eq!(
                        job.write(move |t| apply(t, root, op)),
                        WriteDisposition::Applied
                    );
                }
            }
            history.extend(ops);
            // A layout that panics differs from the fresh one; the session
            // is spent, so the sequence ends there.
            let attempt =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| read(&mut job, root)));
            let Ok((edited, work)) = attempt else {
                tally.compared += 1;
                tally.differing.push((seed, step, KINDS[kind]));
                break;
            };
            let (mut expected, _) = build(seed);
            for &op in &history {
                apply(&mut expected, root, op);
            }
            let (fresh, fresh_work) = fresh(expected, root);
            tally.edited_cuts += u64::from(work[0]);
            tally.fresh_cuts += u64::from(fresh_work[0]);
            tally.taken_back += u64::from(work[1]);
            tally.compared += 1;
            if let Err(refusal) = &fresh {
                tally.refused += 1;
                *tally.reasons.entry(format!("{refusal:?}")).or_default() += 1;
            }
            if edited != fresh {
                tally.differing.push((seed, step, KINDS[kind]));
            }
        }
    }
    tally
}

/// The generated sequences: every edited layout equals the fresh one.
#[test]
fn generated_edits_equal_fresh_layouts() {
    let tally = run(0..120, 10);
    let mut by_kind = std::collections::BTreeMap::new();
    for (_, _, kind) in &tally.differing {
        *by_kind.entry(*kind).or_insert(0) += 1;
    }
    println!(
        "compared {}, refused {} {:?}, differing {} {by_kind:?}; columns cut edited {} fresh {}, pieces taken back {}",
        tally.compared,
        tally.refused,
        tally.reasons,
        tally.differing.len(),
        tally.edited_cuts,
        tally.fresh_cuts,
        tally.taken_back
    );
    assert_eq!(tally.compared, 1200);
    // The generator feeds the check: most documents are accepted.
    assert!(tally.refused * 2 < tally.compared, "{}", tally.refused);
    assert!(tally.differing.is_empty(), "{:?}", tally.differing);
}

fn sequential(height: f32) -> (SimpleTree, NodeKey) {
    let mut tree = SimpleTree::default();
    let mut style = common::sized(300., height);
    set_count(&mut style, 3, ColumnFill::Auto);
    style.column_style_mut().gap = LengthValue::Px(0.);
    let root = tree.insert(None, style);
    (tree, root)
}

/// Lays out the tree `make` builds, applies `edit` to the node it names,
/// and compares the edited layout with a fresh one of the edited tree.
fn edited_equals_fresh(
    make: fn() -> (SimpleTree, NodeKey, NodeKey),
    edit: fn(&mut SimpleTree, NodeKey),
) -> [u32; 2] {
    let (tree, root, node) = make();
    let releases = LayoutReleases::default();
    let mut job = releases.job(1, 1, tree, registry());
    let (before, _) = read(&mut job, root);
    assert_eq!(job.write(move |t| edit(t, node)), WriteDisposition::Applied);
    let (edited, work) = read(&mut job, root);
    let (mut expected, _, _) = make();
    edit(&mut expected, node);
    let (fresh, _) = fresh(expected, root);
    println!("before the edit {:?}", before.as_ref().err());
    assert_eq!(edited, fresh);
    work
}

fn contained(height: f32) -> BoxStyle {
    let mut style = common::sized(100., height);
    style.size_containment_mut();
    style
}

fn parallel_row_with_a_distant_sibling() -> (SimpleTree, NodeKey, NodeKey) {
    let mut tree = SimpleTree::default();
    let mut columns = common::sized(300., 40.);
    set_count(&mut columns, 2, ColumnFill::Auto);
    columns.column_style_mut().gap = LengthValue::Px(0.);
    let root = tree.insert(None, columns);
    let mut flex = common::sized(150., 60.);
    flex.display = Display::Flex;
    let row = tree.insert(Some(root), flex);
    for _ in 0..2 {
        tree.insert(Some(row), common::sized(75., 60.));
    }
    tree.insert(Some(root), common::sized(150., 60.));
    let after = tree.insert(Some(root), common::sized(150., 20.));
    (tree, root, after)
}

#[test]
fn resizing_a_distant_empty_sibling_keeps_the_parallel_cut() {
    let work = edited_equals_fresh(parallel_row_with_a_distant_sibling, |tree, after| {
        restyle(tree, after, |s| s.size[1] = LengthValue::Px(21.));
    });
    if cfg!(debug_assertions) {
        assert!(work[1] > 0);
    }
}

#[test]
fn a_distant_sibling_can_change_whether_a_parallel_row_may_divide() {
    edited_equals_fresh(parallel_row_with_a_distant_sibling, |tree, after| {
        tree.insert(Some(after), block());
    });
}

#[test]
fn a_break_after_a_distant_sibling_can_invalidate_a_parallel_cut() {
    edited_equals_fresh(parallel_row_with_a_distant_sibling, |tree, after| {
        restyle(tree, after, |s| set_break(s, 1, ColumnBreak::Force));
    });
}

#[test]
fn a_hidden_sibling_can_change_whether_a_parallel_row_may_divide() {
    edited_equals_fresh(
        || {
            let (tree, root, _) = parallel_row_with_a_distant_sibling();
            (tree, root, root)
        },
        |tree, root| {
            let mut hidden = block();
            hidden.display = Display::None;
            tree.insert(Some(root), hidden);
        },
    );
}

fn columns_with_a_positioned_flex_child(
    width: f32,
    fill: ColumnFill,
    margin: f32,
) -> (SimpleTree, NodeKey, NodeKey) {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, common::sized(width, 100.));
    let mut style = block();
    style.size[1] = LengthValue::Px(50.);
    let columns = style.column_style_mut();
    columns.width = Some(px(100));
    columns.gap = LengthValue::Px(0.);
    columns.fill = fill;
    let container = tree.insert(Some(root), style);
    let mut row = block();
    row.display = Display::Flex;
    row.position = Position::Relative;
    row.margin[0] = LengthValue::Px(margin);
    let parent = tree.insert(Some(container), row);
    tree.insert(Some(parent), common::sized(50., 100. - margin));
    let mut child = common::sized(20., 30.);
    child.position = Position::Absolute;
    child.inset[0] = LengthValue::Px(10.);
    child.inset[3] = LengthValue::Px(0.);
    tree.insert(Some(parent), child);
    tree.insert(Some(container), common::sized(100., 20. - margin));
    (tree, root, container)
}

#[test]
fn a_column_edit_that_clips_overflow_keeps_the_positioned_child() {
    edited_equals_fresh(
        || columns_with_a_positioned_flex_child(300., ColumnFill::Auto, 0.),
        |tree, node| restyle(tree, node, |s| s.overflow = [Overflow::Hidden; 2]),
    );
}

#[test]
fn a_rolled_back_column_style_keeps_the_positioned_child() {
    fn layout(job: &mut LayoutJob, root: NodeKey) {
        let roots = [(root, space(300), Solver::Block)];
        let steps = LayoutCheckpoints::default();
        let mut task = job.txn_revalidate_roots(&roots, &steps);
        steps
            .run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX))
            .unwrap();
    }

    let (mut tree, root, container) =
        columns_with_a_positioned_flex_child(300., ColumnFill::Auto, 0.);
    let row = tree.children(container)[0];
    let child = tree.children(row)[1];
    let last = tree.insert(Some(container), common::sized(100., 8.));
    let visible = tree.style(container).clone();
    restyle(&mut tree, container, |s| s.overflow = [Overflow::Hidden; 2]);
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    job.begin_txn();
    layout(&mut job, root);
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    assert!(job.accepted_fragment(child).is_some());

    job.begin_txn();
    job.txn_set_style(container, visible);
    layout(&mut job, root);
    while job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
    assert!(job.accepted_fragment(child).is_some());

    // Reusing the abandoned first column would drop the positioned child.
    job.begin_txn();
    job.txn_set_style(last, common::sized(100., 25.));
    layout(&mut job, root);
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    assert!(job.accepted_fragment(child).is_some());
}

#[test]
fn a_column_edit_that_keeps_the_used_height_can_change_positioning() {
    edited_equals_fresh(
        || columns_with_a_positioned_flex_child(300., ColumnFill::Auto, 0.),
        |tree, node| restyle(tree, node, |s| s.size[1] = LengthValue::Percent(0.5)),
    );
}

#[test]
fn a_column_edit_can_add_a_track_without_changing_track_width() {
    edited_equals_fresh(
        || {
            let (tree, root, _) =
                columns_with_a_positioned_flex_child(100., ColumnFill::Balance, 10.);
            (tree, root, root)
        },
        |tree, root| restyle(tree, root, |s| s.size[0] = LengthValue::Px(200.)),
    );
}

#[test]
fn a_padded_block_spends_the_same_height_when_an_edit_moves_it_to_the_row_start() {
    fn make(lead: f32) -> (SimpleTree, NodeKey, NodeKey) {
        let mut tree = SimpleTree::default();
        let mut columns = common::sized(600., 22.);
        set_count(&mut columns, 2, ColumnFill::Balance);
        columns.column_style_mut().gap = LengthValue::Px(0.);
        let root = tree.insert(None, columns);
        let first = tree.insert(Some(root), contained(lead));
        let mut padded = block();
        padded.max_size[1] = LengthValue::Px(46.);
        padded.padding[0] = LengthValue::Px(5.);
        padded.padding[2] = LengthValue::Px(4.);
        let parent = tree.insert(Some(root), padded);
        tree.insert(Some(parent), common::sized(100., 30.));
        tree.insert(Some(parent), contained(14.));
        tree.insert(Some(root), common::sized(100., 3.));
        (tree, root, first)
    }

    let (tree, root, first) = make(18.);
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    read(&mut job, root).0.unwrap();
    for (lead, x) in [(0., 600), (18., 900)] {
        assert_eq!(
            job.write(move |t| restyle(t, first, |s| s.size[1] = LengthValue::Px(lead))),
            WriteDisposition::Applied
        );
        let (edited, work) = read(&mut job, root);
        let (expected, _, _) = make(lead);
        let (fresh, _) = fresh(expected, root);
        assert_eq!(edited, fresh);
        let tree = edited.unwrap();
        let row = tree.fragments.iter().find(|f| f.node == root).unwrap();
        let sibling = row.children.get(row.children.len() - 1).unwrap();
        // Two full columns spend 44 px of the 55 px border-box maximum.
        assert_eq!((sibling.offset.x, sibling.offset.y), (px(x), px(11)));
        if cfg!(debug_assertions) {
            assert!(work[1] > 0);
        }
    }
}

#[test]
fn adding_a_third_track_reconsiders_the_cut_before_a_whole_child() {
    fn make(width: f32, following: bool) -> (SimpleTree, NodeKey, NodeKey) {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, common::sized(width, 100.));
        let mut style = block();
        let columns = style.column_style_mut();
        columns.width = Some(px(100));
        columns.gap = LengthValue::Px(0.);
        columns.fill = ColumnFill::Balance;
        let container = tree.insert(Some(root), style);
        tree.insert(Some(container), contained(6.));
        let mut capped = block();
        capped.max_size[1] = LengthValue::Px(31.);
        capped.padding[2] = LengthValue::Px(2.);
        let parent = tree.insert(Some(container), capped);
        tree.insert(Some(parent), common::sized(100., 6.));
        tree.insert(Some(parent), contained(25.));
        if following {
            tree.insert(Some(container), contained(1.));
        }
        (tree, root, container)
    }

    fn columns(tree: &CanonicalTree, node: NodeKey) -> &Fragment {
        tree.fragments.iter().find(|f| f.node == node).unwrap()
    }
    for (width, following) in [(200., true), (200., false), (300., false)] {
        let (tree, root, container) = make(width, following);
        let releases = LayoutReleases::default();
        let mut job = releases.job(1, 1, tree, registry());
        let (before, _) = read(&mut job, root);
        let before = before.unwrap();
        let row = columns(&before, container);
        assert_eq!(row.size.height, px(25));
        if following {
            // The first piece, including the gap, spends 19 px of the 33 px limit.
            let sibling = row.children.get(row.children.len() - 1).unwrap();
            assert_eq!((sibling.offset.x, sibling.offset.y), (px(100), px(14)));
        }
        let wider = width + 100.;
        assert_eq!(
            job.write(move |tree| restyle(tree, root, |s| s.size[0] = LengthValue::Px(wider))),
            WriteDisposition::Applied
        );
        let (edited, work) = read(&mut job, root);
        let (expected, _, _) = make(wider, following);
        let (fresh, _) = fresh(expected, root);
        if following {
            assert_eq!(
                fresh,
                Err(LayoutRefusal::UnsupportedFragmentation(
                    "overflow across a following column sibling"
                ))
            );
        } else {
            assert_eq!(
                columns(fresh.as_ref().unwrap(), container).size.height,
                px(25)
            );
        }
        assert_eq!(edited, fresh);
        if cfg!(debug_assertions) {
            assert_eq!(work[1] > 0, width == 300.);
        }
    }
}

#[test]
fn a_change_of_fill_reconsiders_an_empty_leading_column() {
    fn make(fill: ColumnFill) -> (SimpleTree, NodeKey, NodeKey) {
        let (mut tree, root) = sequential(20.);
        restyle(&mut tree, root, |s| s.column_style_mut().fill = fill);
        let mut child = contained(0.);
        child.margin[0] = LengthValue::Px(30.);
        let parent = tree.insert(Some(root), child);
        tree.insert(Some(parent), common::sized(100., 5.));
        (tree, root, root)
    }
    edited_equals_fresh(
        || make(ColumnFill::Balance),
        |tree, root| restyle(tree, root, |s| s.column_style_mut().fill = ColumnFill::Auto),
    );
    edited_equals_fresh(
        || make(ColumnFill::Auto),
        |tree, root| {
            restyle(tree, root, |s| {
                s.column_style_mut().fill = ColumnFill::Balance
            })
        },
    );
}

#[test]
fn a_forced_break_after_a_lifted_child_moves_the_next_sibling() {
    edited_equals_fresh(
        || {
            let (mut tree, root) = sequential(20.);
            let mut first = contained(10.);
            set_break(&mut first, 1, ColumnBreak::Force);
            tree.insert(Some(root), first);
            let mut lifted = contained(7.);
            lifted.margin[0] = LengthValue::Px(-20.);
            let node = tree.insert(Some(root), lifted);
            tree.insert(Some(root), contained(8.));
            (tree, root, node)
        },
        |tree, node| restyle(tree, node, |s| set_break(s, 1, ColumnBreak::Force)),
    );
}

#[test]
fn a_forced_break_reads_the_following_margin_beyond_the_column_end() {
    edited_equals_fresh(
        || {
            let (mut tree, root) = sequential(20.);
            let mut first = contained(21.);
            first.margin[2] = LengthValue::Px(3.);
            tree.insert(Some(root), first);
            let mut second = contained(7.);
            second.margin[0] = LengthValue::Px(2.);
            set_break(&mut second, 0, ColumnBreak::Force);
            let node = tree.insert(Some(root), second);
            (tree, root, node)
        },
        |tree, node| restyle(tree, node, |s| s.margin[0] = LengthValue::Px(31.)),
    );
}

#[test]
fn a_paragraph_keeps_its_lines_when_the_box_before_its_column_is_lifted() {
    edited_equals_fresh(
        || {
            let (mut tree, root) = sequential(65.);
            let first = tree.insert(Some(root), contained(50.));
            let mut style = block();
            set_break(&mut style, 0, ColumnBreak::Force);
            let words = tree.insert(Some(root), style);
            let limit = |n| LineCount(NonZeroU8::new(n).unwrap());
            let text = TextStyle {
                white_space: WhiteSpace::PreWrap,
                line_height: Some(px(20)),
                orphans: limit(1),
                widows: limit(4),
                ..Default::default()
            };
            tree.set_text_style(words, text);
            tree.set_text(words, ["xx"; 5].join("\n"));
            (tree, root, first)
        },
        |tree, first| restyle(tree, first, |s| s.margin[0] = LengthValue::Px(-50.)),
    );
}

#[test]
fn a_new_sibling_changes_the_resume_offset_of_an_empty_continuation() {
    edited_equals_fresh(
        || {
            let (mut tree, root) = sequential(20.);
            let parent = tree.insert(
                Some(root),
                BoxStyle {
                    position: Position::Relative,
                    ..block()
                },
            );
            let mut first = contained(10.);
            first.margin[2] = LengthValue::Px(26.);
            set_break(&mut first, 1, ColumnBreak::Force);
            tree.insert(Some(parent), first);
            let mut absolute = common::sized(10., 6.);
            absolute.position = Position::Absolute;
            tree.insert(Some(parent), absolute);
            (tree, root, root)
        },
        |tree, root| {
            tree.insert(Some(root), contained(4.));
        },
    );
}

#[test]
fn a_distant_sibling_changes_the_cut_inside_the_preceding_block() {
    fn row(column: f32, height: f32) -> (SimpleTree, NodeKey, NodeKey) {
        let (mut tree, root) = sequential(column);
        for _ in 0..3 {
            tree.insert(Some(root), contained(column));
        }
        tree.insert(Some(root), contained(10.));
        let mut relative = common::sized(100., height);
        relative.position = Position::Relative;
        let parent = tree.insert(Some(root), relative);
        let wrapper = tree.insert(Some(parent), block());
        tree.insert(Some(wrapper), common::sized(100., 10.));
        let mut child = contained(15.);
        set_break(&mut child, 1, ColumnBreak::Force);
        tree.insert(Some(wrapper), child);
        let mut absolute = common::sized(10., 1.);
        absolute.position = Position::Absolute;
        tree.insert(Some(wrapper), absolute);
        (tree, root, root)
    }

    fn append_after_break(tree: &mut SimpleTree, root: NodeKey) -> NodeKey {
        let mut sibling = common::sized(100., 1.);
        sibling.margin[0] = LengthValue::Px(10.);
        set_break(&mut sibling, 0, ColumnBreak::Force);
        tree.insert(Some(root), sibling)
    }

    let appended = edited_equals_fresh(
        || row(32., 20.),
        |tree, root| {
            append_after_break(tree, root);
        },
    );
    let removed = edited_equals_fresh(
        || {
            let (mut tree, root, _) = row(35., 30.);
            let sibling = append_after_break(&mut tree, root);
            (tree, root, sibling)
        },
        SimpleTree::remove,
    );
    if cfg!(debug_assertions) {
        assert!(appended[1] > 0 && removed[1] > 0);
    }
}

#[test]
fn a_sibling_changes_how_a_margin_at_the_first_column_break_is_cut() {
    fn after_margin(tree: &mut SimpleTree, root: NodeKey) {
        let mut child = common::sized(100., 10.);
        child.margin[0] = LengthValue::Px(30.);
        tree.insert(Some(root), child);
    }
    let single = || {
        let (mut tree, root) = sequential(20.);
        after_margin(&mut tree, root);
        (tree, root, root)
    };
    edited_equals_fresh(single, |tree, root| {
        let first = tree.insert(Some(root), contained(20.));
        tree.reparent(first, root, 0);
    });
    edited_equals_fresh(single, |tree, root| {
        tree.insert(Some(root), contained(20.));
    });
    edited_equals_fresh(
        || {
            let (mut tree, root) = sequential(20.);
            let first = tree.insert(Some(root), contained(20.));
            after_margin(&mut tree, root);
            (tree, root, first)
        },
        SimpleTree::remove,
    );
}

#[test]
fn a_retained_column_leaves_its_pending_padding_for_the_next_piece() {
    let work = edited_equals_fresh(
        || {
            let (mut tree, root) = sequential(10.);
            let mut relative = block();
            relative.position = Position::Relative;
            relative.padding[2] = LengthValue::Px(6.);
            let parent = tree.insert(Some(root), relative);
            let mut first = contained(10.);
            set_break(&mut first, 1, ColumnBreak::Force);
            tree.insert(Some(parent), first);
            let mut absolute = common::sized(10., 6.);
            absolute.position = Position::Absolute;
            tree.insert(Some(parent), absolute);
            tree.insert(Some(root), common::sized(100., 8.));
            let last = tree.insert(Some(root), contained(1.));
            (tree, root, last)
        },
        |tree, node| restyle(tree, node, |s| s.size[1] = LengthValue::Px(3.)),
    );
    if cfg!(debug_assertions) {
        assert!(work[1] > 0);
    }
}

#[test]
fn a_retained_column_keeps_the_static_position_before_a_lifted_sibling() {
    let work = edited_equals_fresh(
        || {
            let (mut tree, root) = sequential(15.);
            restyle(&mut tree, root, |s| s.position = Position::Relative);
            let mut first = contained(13.);
            first.margin[2] = LengthValue::Px(4.);
            tree.insert(Some(root), first);
            let mut absolute = common::sized(10., 2.);
            absolute.position = Position::Absolute;
            tree.insert(Some(root), absolute);
            let mut second = contained(15.);
            second.margin[0] = LengthValue::Px(-4.);
            tree.insert(Some(root), second);
            tree.insert(Some(root), contained(15.));
            tree.insert(Some(root), contained(15.));
            let last = tree.insert(Some(root), contained(4.));
            (tree, root, last)
        },
        |tree, node| restyle(tree, node, |s| s.size[1] = LengthValue::Px(6.)),
    );
    if cfg!(debug_assertions) {
        assert!(work[1] >= 2);
    }
}

#[test]
fn a_reused_tail_has_the_same_column_breaks_as_a_fresh_layout() {
    fn columns(first_height: f32) -> (SimpleTree, NodeKey, NodeKey) {
        let (mut tree, root) = sequential(20.);
        let first = tree.insert(Some(root), common::sized(100., first_height));
        for _ in 0..4 {
            tree.insert(Some(root), contained(20.));
        }
        (tree, root, first)
    }
    let breaks = |job: &LayoutJob, root| {
        job.arena()
            .column_record(root)
            .unwrap()
            .columns
            .iter()
            .map(|c| c.next.clone())
            .collect::<Vec<_>>()
    };
    for (before, after) in [(20., 40.), (40., 20.)] {
        let (tree, root, first) = columns(before);
        let mut edited = LayoutReleases::default().into_job(1, 1, tree, registry());
        read(&mut edited, root).0.unwrap();
        assert_eq!(
            edited.write(move |t| restyle(t, first, |s| s.size[1] = LengthValue::Px(after))),
            WriteDisposition::Applied
        );
        let (result, work) = read(&mut edited, root);
        let (tree, fresh_root, _) = columns(after);
        let mut fresh = LayoutReleases::default().into_job(1, 1, tree, registry());
        assert_eq!(result.unwrap(), read(&mut fresh, fresh_root).0.unwrap());
        if cfg!(debug_assertions) {
            assert!(work[1] > 0);
        }
        assert_eq!(breaks(&edited, root), breaks(&fresh, fresh_root));
    }
}

#[test]
fn a_saved_column_keeps_the_remaining_maximum_height() {
    let work = edited_equals_fresh(
        || {
            let (mut tree, root) = sequential(20.);
            let mut outer = block();
            outer.max_size[1] = LengthValue::Px(29.);
            outer.padding[2] = LengthValue::Px(2.);
            let outer = tree.insert(Some(root), outer);
            let mut inner = block();
            inner.padding[2] = LengthValue::Px(8.);
            inner.margin[2] = LengthValue::Px(-6.);
            let inner = tree.insert(Some(outer), inner);
            tree.insert(Some(inner), common::sized(100., 10.));
            let mut whole = contained(14.);
            set_break(&mut whole, 1, ColumnBreak::Force);
            tree.insert(Some(inner), whole);
            let mut float = common::sized(50., 3.);
            float.float = FloatSide::Left;
            tree.insert(Some(outer), float);
            tree.insert(Some(root), common::sized(100., 8.));
            let last = tree.insert(Some(root), contained(1.));
            (tree, root, last)
        },
        |tree, node| restyle(tree, node, |s| s.size[1] = LengthValue::Px(4.)),
    );
    if cfg!(debug_assertions) {
        assert!(work[1] > 0);
    }
}

/// A tall float first and a block beside it: the block's width changes.
#[test]
fn a_block_beside_a_tall_float_is_cut_again() {
    let _ = edited_equals_fresh(
        || {
            let (mut tree, root) = sequential(50.);
            let float = BoxStyle {
                float: FloatSide::Left,
                size: [LengthValue::Px(40.), LengthValue::Px(150.)],
                ..block()
            };
            tree.insert(Some(root), float);
            let beside = tree.insert(Some(root), common::sized(30., 10.));
            (tree, root, beside)
        },
        |t, beside| restyle(t, beside, |s| s.size[0] = LengthValue::Px(20.)),
    );
}

/// A paragraph that crosses a column boundary: its text changes without
/// moving the boundary.
#[test]
fn a_paragraph_across_a_boundary_is_cut_again() {
    let _ = edited_equals_fresh(
        || {
            let (mut tree, root) = sequential(50.);
            tree.insert(Some(root), common::sized(30., 10.));
            let p = tree.insert(Some(root), block());
            let mut r = Random(1);
            let mut text = text_style(&mut r);
            text.orphans = LineCount(std::num::NonZeroU8::new(1).unwrap());
            text.widows = LineCount(std::num::NonZeroU8::new(1).unwrap());
            tree.set_text_style(p, text);
            tree.set_text(p, "aa\nbb\ncc\ndd".into());
            tree.insert(Some(root), common::sized(30., 10.));
            (tree, root, p)
        },
        |t, p| t.set_text(p, "aa\nbb\nzzzz\ndd".into()),
    );
}

/// A float that crosses a column boundary: its height changes while the
/// boundary stays.
#[test]
fn a_float_across_a_boundary_is_cut_again() {
    let _ = edited_equals_fresh(
        || {
            let (mut tree, root) = sequential(50.);
            let float = BoxStyle {
                float: FloatSide::Left,
                size: [LengthValue::Px(40.), LengthValue::Px(70.)],
                ..block()
            };
            let f = tree.insert(Some(root), float);
            for _ in 0..4 {
                tree.insert(Some(root), common::sized(300., 30.));
            }
            (tree, root, f)
        },
        |t, f| restyle(t, f, |s| s.size[1] = LengthValue::Px(80.)),
    );
}

/// A divisible child that grows from one column to eight.
#[test]
fn a_divisible_child_that_grows_is_cut_again() {
    let work = edited_equals_fresh(
        || {
            let (mut tree, root) = sequential(9.);
            let child = tree.insert(Some(root), common::sized(300., 9.));
            (tree, root, child)
        },
        |t, child| restyle(t, child, |s| s.size[1] = LengthValue::Px(72.)),
    );
    // The edit law's count: the eight columns it now fills, none taken back.
    if cfg!(debug_assertions) {
        assert_eq!(work, [8, 0], "columns cut, pieces taken back");
    }
}

#[test]
fn moving_the_second_column_past_zero_rechecks_positioned_overflow() {
    edited_equals_fresh(
        || {
            let (mut tree, root) = sequential(20.);
            restyle(&mut tree, root, |s| s.overflow = [Overflow::Hidden; 2]);
            let mut first = contained(10.);
            first.margin[0] = LengthValue::Px(-10.);
            set_break(&mut first, 1, ColumnBreak::Force);
            let first = tree.insert(Some(root), first);
            let mut row = contained(10.);
            row.display = Display::Flex;
            row.position = Position::Relative;
            let row = tree.insert(Some(root), row);
            let mut child = common::sized(30., 5.);
            child.position = Position::Absolute;
            child.inset[0] = LengthValue::Px(0.);
            child.inset[3] = LengthValue::Px(90.);
            let child = tree.insert(Some(row), child);
            tree.insert(Some(child), common::sized(5., 5.));
            (tree, root, first)
        },
        |tree, first| restyle(tree, first, |s| s.size[1] = LengthValue::Px(15.)),
    );
}

fn forced_column_before_a_split(height: f32) -> (SimpleTree, NodeKey, NodeKey) {
    let (mut tree, root) = sequential(20.);
    let mut first = contained(height);
    set_break(&mut first, 1, ColumnBreak::Force);
    let first = tree.insert(Some(root), first);
    tree.insert(Some(root), common::sized(100., 30.));
    (tree, root, first)
}

#[test]
fn moving_a_cut_into_saturated_coordinates_rechecks_the_final_column() {
    edited_equals_fresh(
        || forced_column_before_a_split(20.),
        |tree, first| restyle(tree, first, |s| s.size[1] = LengthValue::Px(33_554_420.)),
    );
}

#[test]
fn moving_a_cut_out_of_saturated_coordinates_rechecks_the_final_column() {
    edited_equals_fresh(
        || forced_column_before_a_split(33_554_420.),
        |tree, first| restyle(tree, first, |s| s.size[1] = LengthValue::Px(20.)),
    );
}

#[test]
fn a_cut_below_the_coordinate_limit_still_moves_with_its_column() {
    let work = edited_equals_fresh(
        || forced_column_before_a_split(20.),
        |tree, first| restyle(tree, first, |s| s.size[1] = LengthValue::Px(33_554_350.)),
    );
    if cfg!(debug_assertions) {
        assert!(work[1] > 0);
    }
}

#[test]
fn a_shift_can_clip_a_descendant_outside_scrollable_overflow() {
    const FIRST: f32 = -33_554_282.;
    const SECOND: f32 = FIRST - 100.;

    fn row(clipped: bool, margin: f32) -> (SimpleTree, NodeKey, NodeKey) {
        let (mut tree, root) = sequential(40.);
        restyle(&mut tree, root, |s| set_count(s, 2, ColumnFill::Auto));
        tree.insert(Some(root), common::sized(100., 10.));
        let mut previous = common::sized(100., 10.);
        previous.margin[0] = LengthValue::Px(margin);
        set_break(&mut previous, 1, ColumnBreak::Force);
        let previous = tree.insert(Some(root), previous);

        let mut group = common::sized(100., 10.);
        group.box_sizing = BoxSizing::BorderBox;
        group.padding[0] = LengthValue::Px(1.);
        let mut parent = tree.insert(Some(root), group.clone());
        if clipped {
            group.overflow = [Overflow::Clip; 2];
            parent = tree.insert(Some(parent), group);
        }
        let mut leaf = common::sized(if clipped { 100. } else { 0. }, 130.);
        leaf.margin[0] = LengthValue::Px(-101.);
        tree.insert(Some(parent), leaf);
        tree.insert(Some(root), contained(50.));
        (tree, root, previous)
    }

    for clipped in [false, true] {
        let (tree, root, previous) = row(clipped, FIRST);
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        read(&mut job, root).0.unwrap();
        for margin in [SECOND, FIRST] {
            let write = job.write(move |tree| {
                restyle(tree, previous, |s| s.margin[0] = LengthValue::Px(margin))
            });
            assert_eq!(write, WriteDisposition::Applied);
            let edited = read(&mut job, root).0.unwrap();
            let expected = fresh(row(clipped, margin).0, root).0.unwrap();
            assert_eq!(edited, expected, "clipped {clipped}, margin {margin}");
        }
    }
}

/// The offset and height of each child of `columns` after each turn, which gives that box the
/// next of `styles`.
fn turns(
    (tree, root, columns): (SimpleTree, NodeKey, NodeKey),
    styles: &[&BoxStyle],
) -> Vec<Vec<(LayoutPoint, LayoutUnit)>> {
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    let turn = |style: &&BoxStyle| {
        job.begin_txn();
        job.txn_set_style(columns, BoxStyle::clone(style));
        let slices = LayoutCheckpoints::default();
        let roots = [(root, space(300), Solver::Block)];
        let mut task = job.txn_revalidate_roots(&roots, &slices);
        slices
            .run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX))
            .unwrap();
        drop(task);
        while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
        let layout = job.arena().get(job.accepted_fragment(columns).unwrap());
        let child = |c: &PlacedChild| (c.offset, job.arena().get(c.fragment).size.height);
        layout.children.iter().map(child).collect()
    };
    styles.iter().map(turn).collect()
}

/// Lays out a box cut between two columns, then without the columns, and both once more.
fn switch_columns(set: impl FnOnce(&mut BoxStyle)) {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, block());
    let columns = tree.insert(Some(root), block());
    tree.insert(Some(columns), common::sized(20., 10.));
    let mut style = block();
    style.column_style_mut().gap = LengthValue::Px(0.);
    set(&mut style);
    let found = turns((tree, root, columns), &[&style, &block(), &style, &block()]);
    let at = |x, height| (LayoutPoint { x: px(x), y: px(0) }, px(height));
    let (cut, whole) = (vec![at(0, 5), at(150, 5)], vec![at(0, 10)]);
    assert_eq!(found, [cut.clone(), whole.clone(), cut, whole]);
}

#[test]
fn a_child_is_whole_again_without_a_column_count() {
    switch_columns(|style| set_count(style, 2, ColumnFill::Balance));
}

#[test]
fn a_child_is_whole_again_without_a_column_width() {
    switch_columns(|style| style.column_style_mut().width = Some(px(150)));
}

/// Two words stand beside each other in a column, then below each other, where a break between the
/// columns would divide them: the box with columns is refused after its content was laid out. The
/// turn is undone, and no cache keeps the content's layout: the next turn checks that.
#[test]
fn a_refused_turn_leaves_no_layout_of_the_content_of_columns() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, block());
    let mut style = block();
    set_count(&mut style, 2, ColumnFill::Balance);
    let columns = tree.insert(Some(root), style);
    let flex = BoxStyle {
        display: Display::Flex,
        ..block()
    };
    let words = tree.insert(Some(columns), flex);
    tree.set_text(words, "aaaa aaaa".into());
    let one = LineCount(NonZeroU8::new(1).unwrap());
    let text = TextStyle {
        orphans: one,
        widows: one,
        ..Default::default()
    };
    tree.set_text_style(words, text);
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    job.set_shaper(Some(Box::new(DeterministicShaper::default())));
    let layout = |job: &mut LayoutSession, width| {
        let slices = LayoutCheckpoints::default();
        let roots = [(root, space(width), Solver::Block)];
        let mut task = job.txn_revalidate_roots(&roots, &slices);
        let answer = slices.run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX));
        answer.map(|_| ())
    };
    job.begin_txn();
    layout(&mut job, 320).unwrap();
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    job.settle();
    job.begin_txn();
    let reason = "anonymous flex paragraph across a column break";
    let refused = LayoutRefusal::UnsupportedFragmentation(reason);
    assert_eq!(layout(&mut job, 200), Err(refused));
    while job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
    job.begin_txn();
    layout(&mut job, 320).unwrap();
}

/// A box that was positioned is laid out again alone, with the questions that its record holds. Where the
/// edit takes its columns away, another solver answers. Two columns of 12 px and their gap are as
/// wide as 20 px at a ratio of 2: the answer on its widths holds, and its layout is asked next.
#[test]
fn a_box_whose_columns_go_is_asked_as_what_it_is_now() {
    let page = |style: BoxStyle| {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, block());
        let parent = tree.insert(Some(root), block());
        let columns = tree.insert(Some(parent), style);
        let mut child = block();
        child.margin = [LengthValue::Px(6.); 4];
        tree.insert(Some(columns), child);
        let job = LayoutReleases::default().into_job(1, 1, tree, registry());
        (job, root, columns)
    };
    let turn = |job: &mut LayoutSession, root, edit: Option<(NodeKey, BoxStyle)>| {
        job.begin_txn();
        if let Some((key, style)) = edit {
            job.txn_set_style(key, style);
        }
        let slices = LayoutCheckpoints::default();
        let roots = [(root, space(320), Solver::Block)];
        let mut task = job.txn_revalidate_roots(&roots, &slices);
        slices
            .run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX))
            .unwrap();
        drop(task);
        while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
        let id = job.accepted_fragment(root).unwrap();
        let fragments = canonicalize_fragment_tree(job.arena(), id).fragments;
        let boxes = fragments.into_iter().map(|f| (f.node, f.size, f.children));
        boxes.collect::<Vec<_>>()
    };
    let mut plain = block();
    plain.size[1] = LengthValue::Px(20.);
    plain.aspect_ratio = Some(AspectRatio::new(2., 1.));
    let flex = BoxStyle {
        display: Display::Flex,
        ..plain.clone()
    };
    let mut with_columns = block();
    with_columns.position = Position::Absolute;
    set_count(&mut with_columns, 2, ColumnFill::Balance);
    for style in [plain, flex] {
        let (mut job, root, columns) = page(with_columns.clone());
        turn(&mut job, root, None);
        let edited = turn(&mut job, root, Some((columns, style.clone())));
        let (mut fresh, root, _) = page(style);
        assert_eq!(edited, turn(&mut fresh, root, None));
    }
}
