//! A root's first layout records no observations until it settles, and a resize none until
//! the next edit below the root (LLP 1186.006).
#![forbid(unsafe_code)]
mod common;
use common::{block, px, registry, sized, space};
use exact_layout::*;

fn revalidated(job: &mut LayoutJob, root: NodeKey) -> RevalidationResult {
    let slices = LayoutCheckpoints::default();
    let roots = [(root, space(600), Solver::Block)];
    let mut fut = job.txn_revalidate_roots(&roots, &slices);
    loop {
        if let std::task::Poll::Ready(res) = slices.poll(fut.as_mut(), &mut Budget::new(u32::MAX)) {
            return res.unwrap();
        }
    }
}

/// Every box of a first layout answers, and the root settles to the same geometry
/// before an edit, which then holds at the box it changed.
#[test]
fn a_first_layout_settles_to_the_same_geometry_before_an_edit() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, block());
    let rows: Vec<_> = (0..8)
        .map(|_| {
            let row = tree.insert(Some(root), block());
            tree.insert(Some(row), sized(100., 10.));
            row
        })
        .collect();
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    revalidated(&mut job, root);
    let first = job.accepted_root().unwrap();
    for &row in &rows {
        let id = job.accepted_fragment(row).expect("a box of a first layout");
        assert_eq!(job.arena().get(id).size.height, px(10));
    }
    let geometry = canonicalize_fragment_tree(job.arena(), first);
    job.settle();
    let settled = job.accepted_root().unwrap();
    assert_ne!(settled, first);
    assert_eq!(canonicalize_fragment_tree(job.arena(), settled), geometry);
    job.begin_txn();
    let leaf = job.tree().children(rows[3])[0];
    job.txn_set_style(leaf, sized(50., 10.));
    let held = revalidated(&mut job, root);
    assert_eq!((held.full_roots, held.short_circuits), (0, 1));
}

/// A column 200 wide that has settled, of rows no wider than 300. Each holds a box of half
/// its width, and that one another.
fn settled() -> (LayoutSession, NodeKey, Vec<[NodeKey; 2]>) {
    let mut tree = SimpleTree::default();
    let column = BoxStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        ..block()
    };
    let root = tree.insert(None, column);
    let half = BoxStyle {
        size: [LengthValue::Percent(0.5), LengthValue::Px(10.)],
        ..block()
    };
    let rows = (0..8)
        .map(|_| {
            let mut limited = block();
            limited.max_size[0] = LengthValue::Px(300.);
            limited.margin[2] = LengthValue::Px(4.);
            let row = tree.insert(Some(root), limited);
            let outer = tree.insert(Some(row), half.clone());
            [row, tree.insert(Some(outer), half.clone())]
        })
        .collect();
    let mut registry = SolverRegistry::new(exact_layout_block::block_factory_with_measured_leaves);
    exact_layout_flex::register_flex(&mut registry);
    registry.register_measured_leaves();
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    turn(&mut job, root, 200);
    job.settle();
    (job, root, rows)
}

/// Lays out in one call, as a host does when it resizes.
fn revalidated_at(job: &mut LayoutJob, root: NodeKey, width: i32) -> RevalidationResult {
    laid_out(job, root, width, &mut Budget::new(u32::MAX))
}

fn laid_out(
    job: &mut LayoutJob,
    root: NodeKey,
    width: i32,
    whole: &mut Budget,
) -> RevalidationResult {
    let slices = LayoutCheckpoints::default();
    let roots = [(root, space(width), Solver::Flex)];
    let mut fut = job.txn_revalidate_roots(&roots, &slices);
    slices.run_to_completion(fut.as_mut(), whole).unwrap()
}

fn turn(job: &mut LayoutJob, root: NodeKey, width: i32) -> RevalidationResult {
    job.begin_txn();
    let result = revalidated_at(job, root, width);
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    result
}

/// What resizes have asked and not recorded.
fn waiting(job: &LayoutJob) -> usize {
    let state = job.state_text();
    assert!(state.contains("their owners []; owners of no fragment []"));
    state.lines().filter(|l| l.starts_with("waits")).count()
}

fn width_of(job: &LayoutJob, node: NodeKey) -> LayoutUnit {
    let placed = job.accepted_fragment(node).unwrap();
    job.arena().with(placed, |f| f.size.width)
}

/// Changes a box's width, and expects that no box above its parent is laid out.
#[track_caller]
fn assert_edit_holds(job: &mut LayoutJob, root: NodeKey, node: NodeKey, width: i32) {
    job.begin_txn();
    job.txn_set_style(node, sized(20., 10.));
    let held = revalidated_at(job, root, width);
    assert_eq!((held.full_roots, held.short_circuits), (0, 1));
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    assert_eq!((waiting(job), width_of(job, node)), (0, px(20)));
}

/// However often the root is resized, only the last layout is recorded.
#[test]
fn an_edit_after_resizes_records_the_last_of_them() {
    let (mut job, root, rows) = settled();
    for width in 201..=220 {
        turn(&mut job, root, width);
        assert_eq!(waiting(&job), 24);
        assert_eq!(width_of(&job, rows[3][0]), px(width));
    }
    assert_eq!(width_of(&job, rows[3][1]), px(55));
    assert_edit_holds(&mut job, root, rows[3][1], 220);
}

/// The second resize reuses the rows, which the first made as wide as they go.
#[test]
fn a_row_that_a_resize_reuses_keeps_what_an_earlier_one_asked() {
    let (mut job, root, rows) = settled();
    for width in [400, 410, 420] {
        turn(&mut job, root, width);
        assert_eq!(waiting(&job), 24);
    }
    assert_eq!(width_of(&job, rows[3][1]), px(75));
    assert_edit_holds(&mut job, root, rows[3][1], 420);
}

/// A second change of the root alone finds every row where the first left it.
#[test]
fn a_row_that_two_changes_of_the_root_reuse_is_recorded() {
    let (mut job, root, rows) = settled();
    turn(&mut job, root, 210);
    for padding in [1., 2.] {
        let mut style = job.tree().style(root).clone();
        style.padding[2] = LengthValue::Px(padding);
        job.begin_txn();
        job.txn_set_style(root, style);
        revalidated_at(&mut job, root, 210);
        while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    }
    assert_edit_holds(&mut job, root, rows[3][1], 210);
}

/// A resize rolled back leaves the one before it to be recorded.
#[test]
fn a_resize_rolled_back_leaves_the_one_before() {
    let (mut job, root, rows) = settled();
    turn(&mut job, root, 210);
    let before = job.state_text();
    job.begin_txn();
    revalidated_at(&mut job, root, 220);
    revalidated_at(&mut job, root, 240);
    assert_eq!(width_of(&job, rows[3][1]), px(60));
    while job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
    assert_eq!(job.state_text(), before);
    assert_edit_holds(&mut job, root, rows[3][1], 210);
}

/// An edit after a resize in one turn, rolled back, keeps what the turns before recorded.
#[test]
fn an_edit_after_a_resize_in_one_turn_rolls_back() {
    let (mut job, root, rows) = settled();
    turn(&mut job, root, 212);
    job.begin_txn();
    revalidated_at(&mut job, root, 220);
    job.txn_set_style(rows[3][1], sized(20., 10.));
    revalidated_at(&mut job, root, 220);
    while job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
    assert_eq!((waiting(&job), width_of(&job, rows[3][1])), (0, px(53)));
    assert_edit_holds(&mut job, root, rows[3][1], 212);
}

/// The resize that waits as the turn starts is recorded by the turn's edit, and stands when
/// the turn, laid out twice, is rolled back. No answer of the turn does.
#[test]
fn a_turn_laid_out_twice_after_a_resize_rolls_back() {
    let (mut job, root, rows) = settled();
    turn(&mut job, root, 212);
    assert_eq!(waiting(&job), 24);
    job.begin_txn();
    job.txn_set_style(rows[3][1], sized(20., 10.));
    revalidated_at(&mut job, root, 212);
    job.txn_set_style(rows[0][1], sized(30., 10.));
    revalidated_at(&mut job, root, 220);
    assert_eq!(width_of(&job, rows[3][1]), px(20));
    while job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
    assert_eq!((waiting(&job), width_of(&job, rows[3][1])), (0, px(53)));
    turn(&mut job, root, 220);
    assert_eq!(width_of(&job, rows[3][1]), px(55));
    assert_edit_holds(&mut job, root, rows[3][1], 220);
}

/// A row as wide as its content is measured once for any number of resizes, and again
/// after an edit in it or the rollback of one.
#[test]
fn a_resize_keeps_content_widths_and_an_edit_does_not() {
    let (mut job, root, _) = settled();
    let row = |align| BoxStyle {
        display: Display::Flex,
        align_self: align,
        ..block()
    };
    job.begin_txn();
    let outer = job.txn_insert(Some(root), row(AlignSelf::FlexStart));
    let inner = job.txn_insert(Some(outer), row(AlignSelf::Auto));
    let leaf = job.txn_insert(Some(inner), sized(30., 10.));
    // Lays out in the open turn, and returns the row's width and the items measured.
    let lay_out = |job: &mut LayoutJob, width| {
        let mut budget = Budget::new(u32::MAX);
        laid_out(job, root, width, &mut budget);
        #[cfg(debug_assertions)]
        let read = budget.layout_work.content_width_items;
        #[cfg(not(debug_assertions))]
        let read = 0;
        (width_of(job, outer), read)
    };
    let commit = |job: &mut LayoutJob| while !job.commit_txn(&mut Budget::new(u32::MAX)) {};
    let measured = if cfg!(debug_assertions) { 2 } else { 0 };
    lay_out(&mut job, 200);
    commit(&mut job);
    for width in 201..=203 {
        job.begin_txn();
        assert_eq!(lay_out(&mut job, width), (px(30), 0));
        commit(&mut job);
    }
    for (rolls_back, after) in [(true, 30), (false, 50)] {
        job.begin_txn();
        job.txn_set_style(leaf, sized(50., 10.));
        assert_eq!(lay_out(&mut job, 210), (px(50), measured));
        if rolls_back {
            while job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
        } else {
            commit(&mut job);
        }
        job.begin_txn();
        let read = if rolls_back { measured } else { 0 };
        assert_eq!(lay_out(&mut job, 220), (px(after), read));
        commit(&mut job);
    }
}
