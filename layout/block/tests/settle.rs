//! A polled first layout records as it goes. Synchronous layouts can defer recording
//! until acknowledgement or the next edit (LLP 1186.006).
#![forbid(unsafe_code)]
#[path = "settle/added_columns.rs"]
mod added_columns;
#[path = "settle/cells.rs"]
mod cells;
#[path = "settle/declined.rs"]
mod declined;
#[path = "settle/early.rs"]
mod early;
#[path = "settle/framed.rs"]
mod framed;
#[path = "settle/into_flow.rs"]
mod into_flow;
#[path = "settle/kept.rs"]
mod kept;
#[path = "settle/own_lines.rs"]
mod own_lines;
use crate::common::{block, px, registry, sized, space};
use exact_layout::*;

fn revalidated(job: &mut LayoutJob, root: NodeKey, whole: bool) -> (RevalidationResult, u32) {
    lay_out(job, root, space(600), whole)
}

fn lay_out(
    job: &mut LayoutJob,
    root: NodeKey,
    space: ConstraintSpace,
    whole: bool,
) -> (RevalidationResult, u32) {
    let slices = LayoutCheckpoints::default();
    let roots = [(root, space, Solver::Block)];
    let mut fut = job.txn_revalidate_roots(&roots, &slices);
    let mut budget = Budget::new(u32::MAX);
    let result = if whole {
        slices.run_to_completion(fut.as_mut(), &mut budget)
    } else {
        loop {
            if let std::task::Poll::Ready(res) = slices.poll(fut.as_mut(), &mut budget) {
                break res;
            }
        }
    };
    (result.unwrap(), budget.spent)
}

/// Count solver dispatches outside the transaction budget too. The first layout
/// yields after every charge, even when the host runs the edits synchronously.
#[test]
fn the_first_polled_layout_leaves_no_work_for_the_first_edit() {
    for whole_edit in [false, true] {
        for acknowledge in [false, true] {
            let mut tree = SimpleTree::default();
            let root = tree.insert(None, block());
            let mut leaf = root;
            for _ in 0..128 {
                let row = tree.insert(Some(root), block());
                leaf = tree.insert(Some(row), sized(100., 10.));
            }
            let calls = std::rc::Rc::new(std::cell::Cell::new(0));
            let count = calls.clone();
            let registry = registry().with_guarded_configured_factory(
                move || {
                    count.set(count.get() + 1);
                    false
                },
                |_| None,
            );
            let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
            job.begin_txn();
            revalidated(&mut job, root, false);
            while !job.commit_txn(&mut Budget::new(1)) {}
            assert!(calls.take() >= 257);
            let edits = [90., 80.].map(|width| {
                if acknowledge {
                    job.settle();
                }
                let ack = calls.get();
                job.begin_txn();
                let begin = calls.get() - ack;
                job.txn_set_style(leaf, sized(width, 10.));
                let (result, spent) = revalidated(&mut job, root, whole_edit);
                let mut commit = Budget::new(1);
                while !job.commit_txn(&mut commit) {
                    commit.remaining = 1;
                }
                assert_eq!((result.full_roots, result.short_circuits), (0, 1));
                (
                    (
                        ack,
                        begin,
                        calls.take(),
                        result.nodes_revalidated,
                        result.child_questions,
                        spent,
                    ),
                    commit.spent,
                )
            });
            let [(first, release_first), (second, release_second)] = edits;
            assert_eq!(
                first, second,
                "whole_edit={whole_edit} acknowledge={acknowledge}"
            );
            assert_eq!((first.0, first.1), (0, 0));
            // A later commit may also release the fragment the first edit replaced.
            assert!(release_first <= release_second, "{edits:?}");
        }
    }
}

/// A text of this many lines, whatever its width.
struct Lines(i32);
impl MeasureLeaf for Lines {
    fn natural_block_is_final(&self) -> bool {
        true
    }
    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        let natural = [px(100), px(10 * self.0)];
        let size = [0, 1].map(|axis| known[axis].unwrap_or(natural[axis]));
        Ok(LeafMetrics::fixed(size))
    }
}

/// A text that gets taller asks no other row of its column, however many there are.
#[test]
fn a_text_that_grows_in_a_column_costs_the_same_in_a_longer_one() {
    let edit = |rows: i32| {
        let text = |lines| Some(std::rc::Rc::new(Lines(lines)) as std::rc::Rc<dyn MeasureLeaf>);
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, block());
        let column = BoxStyle {
            display: Display::Flex,
            flex_direction: FlexDirection::Column,
            ..Default::default()
        };
        let page = tree.insert(Some(root), block());
        let column = tree.insert(Some(page), column);
        let texts: Vec<_> = (0..rows)
            .map(|_| {
                let leaf = BoxStyle {
                    leaf_sizing: LeafSizing::BlockText,
                    ..block()
                };
                let leaf = tree.insert(Some(column), leaf);
                let epoch = tree.epoch(leaf);
                tree.set_measured_leaf(leaf, epoch, text(1)).unwrap();
                leaf
            })
            .collect();
        let mut registry =
            SolverRegistry::new(exact_layout_block::block_factory_with_measured_leaves);
        exact_layout_flex::register_flex(&mut registry);
        registry.register_measured_leaves();
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
        revalidated(&mut job, root, true);
        job.settle();
        job.begin_txn();
        job.txn_set_leaf(*texts.last().unwrap(), text(3));
        let (result, spent) = revalidated(&mut job, root, true);
        let laid_out = job.accepted_fragment(column).unwrap();
        let height = job.arena().get(laid_out).size.height;
        assert_eq!(height, px(10 * (rows + 2)));
        (result.child_questions, spent)
    };
    let cost = edit(8);
    assert_eq!([64, 512].map(edit), [cost; 2]);
}

/// The fast paths lay a root out again as it settles, so it asks what the first layout
/// asked. The first edit then costs what the second does.
#[test]
fn a_root_settles_on_the_fast_path() {
    let mut tree = SimpleTree::default();
    let mut boxes = Vec::new();
    for depth in 0..12 {
        let style = BoxStyle {
            display: Display::Flex,
            flex_direction: match depth % 2 {
                0 => FlexDirection::Column,
                _ => FlexDirection::Row,
            },
            align_items: AlignItems::FlexStart,
            ..block()
        };
        boxes.push(tree.insert(boxes.last().copied(), style));
    }
    let leaf = tree.insert(boxes.last().copied(), sized(100., 10.));
    let root = boxes[0];
    let calls = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = calls.clone();
    let mut registry = SolverRegistry::new(exact_layout_block::block_factory_with_measured_leaves);
    exact_layout_flex::register_flex(&mut registry);
    let registry = registry.with_guarded_configured_factory(
        move || {
            count.set(count.get() + 1);
            false
        },
        |_| None,
    );
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    turn(&mut job, root, 200);
    let first = calls.take();
    job.settle();
    assert_eq!(calls.take(), first);
    let edits = [90., 80.].map(|width| {
        job.begin_txn();
        job.txn_set_style(leaf, sized(width, 10.));
        revalidated_at(&mut job, root, 200);
        while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
        calls.take()
    });
    assert_eq!(edits[0], edits[1]);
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
    revalidated(&mut job, root, true);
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
    let (held, _) = revalidated(&mut job, root, false);
    assert_eq!((held.full_roots, held.short_circuits), (0, 1));
}

/// A box takes a new root, is laid out there and then edited, in that turn or, with new letters,
/// in the next one. Its record names a box above its old parent, its containing block, until its
/// new root records.
#[test]
fn an_edit_reaches_the_root_that_a_turn_gave_a_positioned_box() {
    for (whole, letters) in [(false, false), (true, false), (true, true)] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, block());
        let body = tree.insert(Some(root), block());
        let mut positioned = block();
        positioned.position = Position::Absolute;
        let moved = tree.insert(Some(body), positioned);
        let leaf = tree.insert(Some(moved), sized(100., 10.));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        job.begin_txn();
        revalidated(&mut job, root, false);
        while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
        job.begin_txn();
        let own = job.txn_insert(None, block());
        job.txn_reparent(moved, own, 0);
        let mut at = space(600);
        lay_out(&mut job, own, at, whole);
        if letters {
            while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
            at.env = EnvRevision(at.env.0 + 1);
            job.set_environment(at.env);
            job.begin_txn();
            lay_out(&mut job, own, at, whole);
        }
        assert_eq!(width_of(&job, moved), px(100));
        job.txn_set_style(leaf, sized(50., 10.));
        lay_out(&mut job, own, at, whole);
        assert_eq!(width_of(&job, moved), px(50), "{whole} {letters}");
    }
}

/// An item as wide as its content follows an edit inside it, also where the layout before
/// came after a first one that was rolled back.
#[test]
fn a_first_layout_rolled_back_leaves_no_unrecorded_answer() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, block());
    let mut grid = block();
    grid.display = Display::Grid;
    let grid = tree.insert(Some(root), grid);
    let mut at_the_end = block();
    at_the_end.margin[3] = LengthValue::Auto;
    let item = tree.insert(Some(grid), at_the_end);
    let inner = tree.insert(Some(item), block());
    let leaf = tree.insert(Some(inner), sized(100., 10.));
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    job.begin_txn();
    revalidated(&mut job, root, true);
    while job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
    let mut narrower = block();
    narrower.size[0] = LengthValue::Px(400.);
    for (edited, style, width) in [(root, narrower, 100), (leaf, sized(50., 10.), 50)] {
        job.begin_txn();
        job.txn_set_style(edited, style);
        revalidated(&mut job, root, false);
        while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
        assert_eq!(width_of(&job, item), px(width));
    }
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

/// The run that settles a column and the cold run of an edit in it give the untouched items
/// the same space, so the first edit keeps their layouts.
#[test]
fn the_first_edit_in_a_settled_column_keeps_its_other_items() {
    let column = BoxStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        ..block()
    };
    // A column of positioned items is laid out from its start again, by the cold path.
    let item = BoxStyle {
        position: Position::Relative,
        min_size: [LengthValue::Auto, LengthValue::Px(0.)],
        ..column.clone()
    };
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, column);
    let [edited, other] = [(); 2].map(|()| {
        let outer = tree.insert(Some(root), item.clone());
        let inner = tree.insert(Some(outer), item.clone());
        [inner, tree.insert(Some(inner), sized(100., 10.))]
    });
    let mut registry = SolverRegistry::new(exact_layout_block::block_factory_with_measured_leaves);
    exact_layout_flex::register_flex(&mut registry);
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    turn(&mut job, root, 200);
    job.settle();
    let kept = other.map(|node| job.accepted_fragment(node).unwrap());
    job.begin_txn();
    job.txn_set_style(edited[1], sized(100., 20.));
    revalidated_at(&mut job, root, 200);
    assert_eq!(other.map(|node| job.accepted_fragment(node).unwrap()), kept);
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

/// The turn holds a box that an earlier turn held, twice. No fragment is lost or left over.
#[test]
fn a_box_held_again_has_its_former_answer_after_a_rollback() {
    let (mut job, root, rows) = settled();
    let node = rows[3][1];
    assert_edit_holds(&mut job, root, node, 200);
    let before = (job.state_text(), job.arena().fragment_count());
    for commit in [false, true] {
        job.begin_txn();
        for width in [30., 40.] {
            job.txn_set_style(node, sized(width, 10.));
            let held = revalidated_at(&mut job, root, 200);
            assert_eq!((held.full_roots, held.short_circuits), (0, 1));
        }
        if commit {
            while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
        } else {
            while job.rollback_txn(&mut Budget::new(1)).is_none() {}
            assert_eq!(job.state_text(), before.0);
        }
        assert_eq!((waiting(&job), job.arena().fragment_count()), (0, before.1));
    }
    assert_eq!(width_of(&job, node), px(40));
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
        // A rollback restores the record from before the turn, and with it the width.
        assert_eq!(lay_out(&mut job, 220), (px(after), 0));
        commit(&mut job);
    }
}

/// Resizes measure an absolute box that fits its content once while its room holds its least
/// width, and again in less room, where that width is needed. An edit in it does too. A percentage
/// of an item in it does not read the room.
#[test]
fn resizes_keep_the_content_widths_of_an_absolute_box() {
    let limits = [LengthValue::Auto, LengthValue::Percent(1.)];
    let forms = [Display::Block, Display::Flex].map(|around| limits.map(|limit| (around, limit)));
    for (around, limit) in forms.into_iter().flatten() {
        let item = |width| BoxStyle {
            max_size: [limit, LengthValue::Auto],
            ..sized(width, 10.)
        };
        let (mut job, root, _) = settled();
        let around = BoxStyle {
            display: around,
            position: Position::Relative,
            ..block()
        };
        let mut row = BoxStyle {
            display: Display::Flex,
            position: Position::Absolute,
            flex_wrap: FlexWrap::Wrap,
            ..block()
        };
        row.inset[3] = LengthValue::Px(0.);
        row.max_size[0] = LengthValue::Px(80.);
        job.begin_txn();
        let around = job.txn_insert(Some(root), around);
        let row = job.txn_insert(Some(around), row);
        let items = [(); 3].map(|()| job.txn_insert(Some(row), item(30.)));
        let turns = [
            (200, 80, 3),
            (201, 80, 0),
            (60, 60, 0),
            (20, 30, 3),
            (90, 80, 0),
            (91, 70, 3),
            (92, 70, 0),
        ];
        for (width, expected, measured) in turns {
            if width != 200 {
                job.begin_txn();
            }
            if width == 91 {
                job.txn_set_style(items[0], item(10.));
            }
            let mut budget = Budget::new(u32::MAX);
            laid_out(&mut job, root, width, &mut budget);
            while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
            #[cfg(debug_assertions)]
            assert_eq!(budget.layout_work.content_width_items, measured, "{width}");
            #[cfg(not(debug_assertions))]
            let _ = measured;
            assert_eq!(width_of(&job, row), px(expected), "{width}");
        }
    }
}

/// The fast path has no content width for a row with a ratio that takes its width from a height.
/// Resizes ask for it once.
#[test]
fn a_resize_keeps_that_a_row_has_no_simple_content_width() {
    let (mut job, root, _) = settled();
    let row = BoxStyle {
        display: Display::Flex,
        align_self: AlignSelf::FlexStart,
        ..block()
    };
    let ratio = BoxStyle {
        size: [LengthValue::Auto, LengthValue::Px(10.)],
        aspect_ratio: Some(AspectRatio::new(2., 1.)),
        ..block()
    };
    job.begin_txn();
    let row = job.txn_insert(Some(root), row);
    job.txn_insert(Some(row), sized(30., 10.));
    let last = job.txn_insert(Some(row), ratio);
    #[cfg(debug_assertions)]
    let mut read = vec![];
    for width in 200..205 {
        if width > 200 {
            job.begin_txn();
        }
        if width == 203 {
            job.txn_set_style(last, sized(40., 10.));
        }
        let mut budget = Budget::new(u32::MAX);
        laid_out(&mut job, root, width, &mut budget);
        let wide = if width < 203 { 50 } else { 70 };
        assert_eq!(width_of(&job, row), px(wide));
        #[cfg(debug_assertions)]
        read.push(budget.layout_work.content_width_items);
        while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    }
    // The fourth turn edits the row.
    #[cfg(debug_assertions)]
    assert_eq!(read, [2, 0, 0, 2, 0]);
}

/// The pass that settles a root finds no content width for a grid of flexible columns, and cannot
/// ask the general solver. The resizes after it can, so the fast path lays out all boxes.
#[test]
fn resizes_ask_again_for_a_width_that_settling_did_not_find() {
    let resizes = |columns: Vec<GridTrackSize>| {
        let column = BoxStyle {
            display: Display::Flex,
            flex_direction: FlexDirection::Column,
            ..block()
        };
        let mut grid = BoxStyle {
            display: Display::Grid,
            align_self: AlignSelf::FlexStart,
            ..block()
        };
        grid.grid.columns = columns;
        // The height of the general solver's layout of this box is not known to stay as it is.
        let ratio = BoxStyle {
            size: [LengthValue::Px(20.), LengthValue::Auto],
            aspect_ratio: Some(AspectRatio::new(1., 1.)),
            ..block()
        };
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, column.clone());
        let page = (0..6).fold(root, |page, _| {
            let list = tree.insert(Some(page), block());
            for _ in 0..10 {
                tree.insert(Some(list), sized(30., 10.));
            }
            tree.insert(Some(page), column.clone())
        });
        let grid = tree.insert(Some(page), grid);
        for _ in 0..3 {
            tree.insert(Some(grid), sized(30., 10.));
        }
        tree.insert(Some(page), ratio);
        let mut registry = registry_with_leaves();
        exact_layout_grid::register_grid(&mut registry);
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
        turn(&mut job, root, 200);
        job.settle();
        [201, 202, 203, 204].map(|width| {
            let mut budget = Budget::new(u32::MAX);
            job.begin_txn();
            laid_out(&mut job, root, width, &mut budget);
            while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
            budget.spent
        })
    };
    let flexible = [0.7, 1., 1.].map(GridTrackSize::Fr);
    let fixed = [40.; 3].map(|w| GridTrackSize::Length(LengthValue::Px(w)));
    assert_eq!(resizes(flexible.to_vec()), resizes(fixed.to_vec()));
}

/// The receipt of a resize takes all its room at once: that of the last one's operations.
#[test]
fn a_receipt_of_any_length_starts_with_the_room_the_last_one_needed() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(
        None,
        BoxStyle {
            display: Display::Flex,
            flex_direction: FlexDirection::Column,
            ..block()
        },
    );
    for _ in 0..300 {
        tree.insert(Some(root), block());
    }
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    turn(&mut job, root, 200);
    turn(&mut job, root, 201);
    let result = turn(&mut job, root, 202);
    let [(_, _, receipt)] = &*result.receipts else {
        panic!("a receipt for the root alone")
    };
    assert_eq!((receipt.ops.len(), receipt.ops.capacity()), (301, 301));
}

/// A box whose column gives it its width is not laid out again while that stays the same,
/// though the percentage it comes from has another basis. Any other percentage of a width that
/// it reads still counts.
#[test]
fn a_box_held_to_its_maximum_width_is_kept_when_its_container_is_resized() {
    use LengthValue::{Percent, Px};
    let cases: [(&str, bool, fn(&mut BoxStyle, LengthValue)); 8] = [
        ("width", true, |_, _| {}),
        ("calc", true, |s, calc| s.size[0] = calc),
        ("padding", false, |s, _| {
            s.box_sizing = BoxSizing::BorderBox;
            s.padding[3] = Percent(0.1);
        }),
        ("margin", false, |s, _| s.margin[3] = Percent(0.1)),
        ("minimum", false, |s, _| s.min_size[0] = Percent(0.9)),
        ("maximum", false, |s, _| s.max_size[0] = Percent(0.5)),
        ("no maximum", false, |s, _| {
            s.max_size[0] = LengthValue::Auto
        }),
        ("calc minimum", false, |s, calc| s.min_size[0] = calc),
    ];
    let root_style = |display| BoxStyle {
        display,
        flex_direction: FlexDirection::Column,
        ..block()
    };
    let build = |edit: fn(&mut BoxStyle, LengthValue), display, root_display| {
        let mut tree = SimpleTree::default();
        let calc = LengthValue::Calc(tree.calc.insert(CalcExpression {
            px: 6.,
            percent: "90".parse().unwrap(),
            ..Default::default()
        }));
        let root = tree.insert(None, root_style(root_display));
        let mut held = BoxStyle {
            display,
            size: [Percent(1.), LengthValue::Auto],
            max_size: [Px(300.), LengthValue::Auto],
            margin: [Px(0.), LengthValue::Auto, Px(0.), LengthValue::Auto],
            ..block()
        };
        edit(&mut held, calc);
        let held = tree.insert(Some(root), held);
        let contents = BoxStyle {
            display: Display::Contents,
            ..block()
        };
        let contents = tree.insert(Some(held), contents);
        let mut half = sized(0., 10.);
        half.size[0] = Percent(0.5);
        half.margin[3] = Percent(0.1);
        let half = tree.insert(Some(contents), half);
        tree.insert(Some(held), sized(20., 10.));
        let job = LayoutReleases::default().into_job(1, 1, tree, registry());
        (job, root, [held, half])
    };
    let lay_out = |job: &mut LayoutJob, root, width| {
        let solver = job.tree().style(root).display.child_solver();
        let slices = LayoutCheckpoints::default();
        let roots = [(root, space(width), solver)];
        let mut run = job.txn_revalidate_roots(&roots, &slices);
        slices
            .run_to_completion(run.as_mut(), &mut Budget::new(u32::MAX))
            .unwrap();
        drop(run);
        while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
        let laid_out = job.accepted_fragment(root).unwrap();
        let boxes = canonicalize_fragment_tree(job.arena(), laid_out).fragments;
        let geometry = |f: Fragment| {
            let places: Vec<_> = f.children.iter().map(|c| c.offset).collect();
            (f.node, f.size, f.overflow, places)
        };
        boxes.into_iter().map(geometry).collect::<Vec<_>>()
    };
    for (name, kept, edit) in cases {
        for display in [Display::Block, Display::Flex, Display::Grid] {
            let (mut job, root, [held, half]) = build(edit, display, Display::Flex);
            let mut before = None;
            // A block leaves the box to find its width, which the column gives it.
            for (parent, width) in [
                (Display::Flex, 400),
                (Display::Flex, 420),
                (Display::Block, 420),
                (Display::Block, 440),
                (Display::Flex, 440),
                (Display::Flex, 300),
                (Display::Flex, 460),
                (Display::Flex, 480),
            ] {
                job.begin_txn();
                job.txn_set_style(root, root_style(parent));
                let edited = lay_out(&mut job, root, width);
                let (mut fresh, root, _) = build(edit, display, parent);
                fresh.begin_txn();
                assert_eq!(
                    edited,
                    lay_out(&mut fresh, root, width),
                    "{name} {display:?} {width}"
                );
                // A key without the basis lays the box out without it, a first time too.
                let used = |node| edited.iter().find(|b| b.0 == node).unwrap().1.width;
                let padding = if name == "padding" { width / 10 } else { 0 };
                let off = used(held) - px(padding) - used(half) - used(half);
                assert!(off.raw().abs() < 3, "{name} {display:?} {width}: {off:?}");
                let now = job.accepted_fragment(held);
                // The first resize lays out every box: a first layout has recorded nothing.
                if kept && width == 480 {
                    assert_eq!(now, before, "{name} {display:?}");
                }
                before = now;
            }
        }
    }
}

/// The boxes inside a fragment, each at its place in the one around it.
fn boxes(job: &LayoutJob, of: FragmentId, out: &mut Vec<(LayoutPoint, LayoutSize, LayoutRect)>) {
    let of = job.published_child(of);
    let children: Vec<_> = (job.arena()).with(of, |f| f.children.iter().copied().collect());
    for child in children {
        out.push((job.arena()).with(child.fragment, |f| (child.offset, f.size, f.overflow)));
        boxes(job, child.fragment, out);
    }
}

/// Wrapping lines, which ask their item for its height and then lay it out at the height of its
/// line: a box in it reads that. Returns the boxes in its other rows, as wide and high as given.
fn asked_twice(leaves: [(f32, f32); 8]) -> (LayoutSession, NodeKey, Vec<NodeKey>) {
    let row = |flex_wrap| BoxStyle {
        display: Display::Flex,
        flex_wrap,
        ..block()
    };
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, row(FlexWrap::Wrap));
    let whole = BoxStyle {
        size: [LengthValue::Percent(1.), LengthValue::Auto],
        ..block()
    };
    let item = tree.insert(Some(root), whole);
    let leaves = (leaves.into_iter())
        .map(|(width, height)| {
            let line = tree.insert(Some(item), row(FlexWrap::default()));
            let outer = tree.insert(Some(line), sized(50., height));
            tree.insert(Some(outer), sized(width, height))
        })
        .collect();
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    turn(&mut job, root, 400);
    job.settle();
    (job, root, leaves)
}

/// Gives the item of [`asked_twice`] a box as high as itself.
fn read_height(job: &mut LayoutJob, root: NodeKey) {
    let item = job.tree().children(root)[0];
    let full = BoxStyle {
        size: [LengthValue::Px(10.), LengthValue::Percent(1.)],
        ..block()
    };
    job.begin_txn();
    job.txn_insert(Some(item), full);
    revalidated_at(job, root, 400);
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
}

/// Edits held in an item earlier do not have a resize lay out its boxes twice.
#[test]
fn a_resize_after_edits_lays_out_no_more_than_one_without_them() {
    let resize_after = |edits: usize| {
        let (mut job, root, leaves) = asked_twice([(30., 10.); 8]);
        for &leaf in &leaves[..edits] {
            assert_edit_holds(&mut job, root, leaf, 400);
        }
        read_height(&mut job, root);
        let mut budget = Budget::new(u32::MAX);
        job.begin_txn();
        laid_out(&mut job, root, 390, &mut budget);
        budget.spent
    };
    assert_eq!(resize_after(8), resize_after(0));
}

/// A run takes its own first layout of an item as it is, and not one from an earlier run of the
/// same turn, or of a turn that rolled back.
#[test]
fn a_second_question_goes_on_from_the_same_run_only() {
    let now = |job: &LayoutJob, root| {
        let mut placed = vec![];
        boxes(job, job.accepted_fragment(root).unwrap(), &mut placed);
        placed
    };
    let (mut job, root, leaves) = asked_twice([(30., 10.); 8]);
    for &leaf in &leaves {
        assert_edit_holds(&mut job, root, leaf, 400);
    }
    read_height(&mut job, root);
    let edit = |job: &mut LayoutJob, n: usize, height, width| {
        job.txn_set_style(leaves[n], sized(20., height));
        let outer = job.tree().parent(leaves[n]).unwrap();
        job.txn_set_style(outer, sized(50., height));
        revalidated_at(job, root, width);
    };
    for keep in [false, true] {
        job.begin_txn();
        revalidated_at(&mut job, root, 390);
        edit(&mut job, 3, 40., 390);
        edit(&mut job, 5, 25., 380);
        edit(&mut job, 3, 15., 390);
        if keep {
            while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
        } else {
            while job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
        }
        let mut edited = [(20., 10.); 8];
        if keep {
            (edited[3].1, edited[5].1) = (15., 25.);
        }
        let (mut fresh, same, _) = asked_twice(edited);
        read_height(&mut fresh, same);
        turn(&mut fresh, same, 390);
        turn(&mut job, root, 390);
        assert_eq!(now(&job, root), now(&fresh, same), "kept: {keep}");
    }
}

/// An item asked twice is looked for in its container's last layout too, which can have it as it
/// was before an edit held in it. Nor does the item before it leave it unchecked.
#[test]
fn an_item_asked_twice_shows_its_edit() {
    let mut cells = BoxStyle {
        display: Display::Grid,
        ..block()
    };
    cells.grid.columns = vec![GridTrackSize::Fr(1.)];
    let lines = BoxStyle {
        display: Display::Flex,
        flex_wrap: FlexWrap::Wrap,
        ..block()
    };
    for (around, width, edited) in [
        (&lines, LengthValue::Percent(1.), 0),
        (&lines, LengthValue::Percent(1.), 1),
        (&cells, LengthValue::Auto, 0),
        (&cells, LengthValue::Auto, 1),
    ] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, around.clone());
        let leaves = [0, 1].map(|_| {
            let whole = BoxStyle {
                size: [width, LengthValue::Auto],
                ..block()
            };
            let item = tree.insert(Some(root), whole);
            let outer = tree.insert(Some(item), sized(50., 10.));
            let leaf = tree.insert(Some(outer), sized(30., 10.));
            let full = BoxStyle {
                size: [LengthValue::Px(10.), LengthValue::Percent(1.)],
                ..block()
            };
            tree.insert(Some(item), full);
            [outer, leaf]
        });
        let solver = tree.style(root).display.child_solver();
        let lay_out = |job: &mut LayoutJob, node, width, height| {
            job.begin_txn();
            job.txn_set_style(node, sized(width, height));
            let slices = LayoutCheckpoints::default();
            let roots = [(root, space(400), solver)];
            let mut fut = job.txn_revalidate_roots(&roots, &slices);
            slices
                .run_to_completion(fut.as_mut(), &mut Budget::new(u32::MAX))
                .unwrap();
            drop(fut);
            while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
        };
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        lay_out(&mut job, leaves[edited][1], 30., 10.);
        job.settle();
        lay_out(&mut job, leaves[edited][1], 20., 10.);
        lay_out(&mut job, leaves[1 - edited][0], 50., 12.);
        let mut placed = vec![];
        boxes(&job, job.accepted_fragment(root).unwrap(), &mut placed);
        let shown = [0, 1].map(|item| placed[item * 4 + 2].1.width);
        let mut widths = [px(30); 2];
        widths[edited] = px(20);
        assert_eq!(shown, widths, "{solver:?}");
    }
}

/// A wrapping column that its row squeezes makes an item lower that holds a box with a ratio. At the
/// content height of the squeezed column its items then take two lines, which the first layout has to
/// find like the one that records. The widths are Chromium's.
#[test]
fn a_first_layout_breaks_a_squeezed_column_around_a_box_with_a_ratio() {
    let auto = LengthValue::Auto;
    let percent = LengthValue::Percent;
    let flex = |flex_direction, flex_wrap| BoxStyle {
        display: Display::Flex,
        flex_direction,
        flex_wrap,
        ..Default::default()
    };
    let row = || flex(FlexDirection::Row, FlexWrap::Nowrap);
    let column = || flex(FlexDirection::Column, FlexWrap::Nowrap);
    let limited = |width, limit| BoxStyle {
        size: [width, auto],
        max_size: [limit, auto],
        ..block()
    };
    let mut narrow = column();
    narrow.size[0] = percent(0.8);
    let mut narrow_row = row();
    narrow_row.size[0] = percent(0.8);
    let shapes = [
        // An image of 120px by 60px, in a column, a block, a row, and as the item itself.
        (
            true,
            limited(percent(0.75), auto),
            Some(column()),
            [152, 152, 160],
        ),
        (
            true,
            limited(percent(0.75), auto),
            Some(block()),
            [152, 152, 160],
        ),
        (
            true,
            limited(percent(0.75), auto),
            Some(row()),
            [152, 152, 160],
        ),
        (
            true,
            limited(auto, percent(1.)),
            Some(block()),
            [152, 152, 160],
        ),
        (true, limited(percent(0.75), auto), None, [152, 152, 160]),
        // Its column of 80% stretches it.
        (true, limited(auto, auto), Some(narrow), [168, 168, 168]),
        (true, limited(auto, auto), Some(block()), [120, 120, 120]),
        // Given a width of 200px: held to its column, and shrunk in a row of 80%.
        (
            true,
            limited(LengthValue::Px(200.), percent(1.)),
            Some(column()),
            [200, 200, 208],
        ),
        (
            true,
            limited(LengthValue::Px(200.), auto),
            Some(narrow_row),
            [248, 248, 248],
        ),
        // A box with a ratio around three words of 40px.
        (false, limited(auto, auto), Some(block()), [152, 152, 160]),
        (false, limited(auto, auto), Some(row()), [152, 152, 160]),
        (false, limited(auto, auto), None, [152, 152, 160]),
        (
            false,
            limited(percent(0.75), auto),
            Some(block()),
            [104, 104, 160],
        ),
    ];
    for (is_image, mut style, around, expected) in shapes {
        for (page, expected) in [0., 60., 100.].into_iter().zip(expected) {
            let mut tree = SimpleTree::default();
            let root = tree.insert(None, limited(LengthValue::Px(page), auto));
            let outer = tree.insert(Some(root), row());
            let inner = tree.insert(Some(outer), row());
            let mut wraps = flex(FlexDirection::Column, FlexWrap::Wrap);
            wraps.flex_shrink = 0.4;
            let wraps = tree.insert(Some(inner), wraps);
            tree.insert(Some(wraps), sized(80., 16.));
            let item = around
                .iter()
                .fold(wraps, |at, s| tree.insert(Some(at), s.clone()));
            if is_image {
                style.leaf_sizing = LeafSizing::Replaced {
                    ratio_from_host: true,
                };
            } else {
                style.aspect_ratio = Some(AspectRatio::new(2., 1.));
            }
            let last = tree.insert(Some(item), style.clone());
            if is_image {
                let mut image = LeafMetrics::fixed([px(120), px(60)]);
                image.ratio = Some(2.);
                let epoch = tree.epoch(last);
                let image = Some(std::rc::Rc::new(image) as std::rc::Rc<dyn MeasureLeaf>);
                tree.set_measured_leaf(last, epoch, image).unwrap();
            } else {
                let line = tree.insert(Some(last), flex(FlexDirection::Row, FlexWrap::Wrap));
                for _ in 0..3 {
                    tree.insert(Some(line), sized(40., 16.));
                }
            }
            let mut job = LayoutReleases::default().into_job(1, 1, tree, registry_with_leaves());
            revalidated(&mut job, root, true);
            let width = |job: &LayoutJob| {
                let id = job.accepted_fragment(wraps).unwrap();
                job.arena().get(id).size.width
            };
            assert_eq!(width(&job), px(expected));
            job.settle();
            assert_eq!(width(&job), px(expected));
        }
    }
}

fn registry_with_leaves() -> SolverRegistry {
    let mut registry = SolverRegistry::new(exact_layout_block::block_factory_with_measured_leaves);
    exact_layout_flex::register_flex(&mut registry);
    registry.register_measured_leaves();
    registry
}
