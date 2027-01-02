//! Resizes in which the fast path leaves a box to the general solver. Its frames record at once
//! what they ask below the box, and the records of the fast pass around it still wait.
use super::*;

/// A word of 40, whose height in a narrower box is a range. Only the general solver lays that out.
struct Word;
impl MeasureLeaf for Word {
    fn natural_block_is_final(&self) -> bool {
        true
    }
    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        let width = known[0].unwrap_or(px(40));
        let mut metrics = LeafMetrics::fixed([width, known[1].unwrap_or(px(16))]);
        metrics.contributions[1] = MinMaxSizes::fixed(px(16));
        if width < px(40) {
            metrics.contributions[1].min_content = px(8);
        }
        Ok(metrics)
    }
}

/// A column of rows, each with a box that takes a share of its width. That box holds a word, and
/// three boxes in one another around one with half of its width. Returns the innermost boxes.
fn columns(shares: &[f32]) -> (LayoutSession, NodeKey, Vec<NodeKey>) {
    let part = |share, height| BoxStyle {
        size: [LengthValue::Percent(share), height],
        ..block()
    };
    let column = BoxStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        ..block()
    };
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, column.clone());
    let inner = (shares.iter())
        .map(|&share| {
            // The margin keeps the root from saving its rows, which its frames go on with.
            let mut row = block();
            row.margin[2] = LengthValue::Px(4.);
            let row = tree.insert(Some(root), row);
            let mut around = column.clone();
            around.size[0] = LengthValue::Percent(share);
            let around = tree.insert(Some(row), around);
            let mut text = block();
            text.leaf_sizing = LeafSizing::BlockText;
            let word = tree.insert(Some(around), text);
            let epoch = tree.epoch(word);
            let source = Some(std::rc::Rc::new(Word) as std::rc::Rc<dyn MeasureLeaf>);
            tree.set_measured_leaf(word, epoch, source).unwrap();
            let mut at = around;
            for _ in 0..3 {
                at = tree.insert(Some(at), part(1., LengthValue::Auto));
            }
            tree.insert(Some(at), part(0.5, LengthValue::Px(10.)))
        })
        .collect();
    let mut registry = SolverRegistry::new(exact_layout_block::block_factory_with_measured_leaves);
    exact_layout_block::register_block(&mut registry);
    exact_layout_flex::register_flex(&mut registry);
    registry.register_measured_leaves();
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    turn(&mut job, root, 400);
    job.settle();
    (job, root, inner)
}

/// The boxes that wait where all are laid out by the fast path, and where the first is not.
const ALL: usize = 14;
const ONE: usize = 9;

/// One resize after another in which the general solver lays out the same box.
#[test]
fn the_records_around_a_box_left_to_the_general_solver_wait() {
    let (mut job, root, inner) = columns(&[0.25, 1.]);
    for width in [120, 100, 120, 80] {
        turn(&mut job, root, width);
        assert_eq!(waiting(&job), ONE, "{width}");
    }
    assert_eq!(width_of(&job, inner[0]), px(10));
    assert_edit_holds(&mut job, root, inner[1], 80);
    assert_edit_holds(&mut job, root, inner[0], 80);
}

/// The box is left to the general solver only while it is narrow. What a wider resize asked below
/// it is recorded, or is asked again, before an edit there.
#[test]
fn a_box_left_to_the_general_solver_after_a_resize_that_waits() {
    for last in [96, 200] {
        let (mut job, root, inner) = columns(&[0.25, 1.]);
        for (width, waits) in [(300, ALL), (120, ONE), (280, ONE), (100, ONE), (last, 0)] {
            turn(&mut job, root, width);
            if waits != 0 {
                assert_eq!(waiting(&job), waits, "{width}");
            }
        }
        assert_eq!(width_of(&job, inner[0]), px(last / 8));
        assert_edit_holds(&mut job, root, inner[0], last);
        assert_edit_holds(&mut job, root, inner[1], last);
    }
}

/// A turn's resizes in which the general solver takes part are rolled back. The resize that waits
/// as the turn starts waits again, also where the turn's edit has recorded it.
#[test]
fn a_resize_that_the_general_solver_takes_part_in_rolls_back() {
    let turns = [
        (300, &[70][..]),
        (120, &[110]),
        (120, &[130, 60]),
        (120, &[300, 70]),
        (70, &[60, 130, 66]),
    ];
    for (before, widths) in turns {
        for edited in [false, true] {
            let (mut job, root, inner) = columns(&[0.25, 0.5, 1.]);
            turn(&mut job, root, before);
            let state = job.state_text();
            job.begin_txn();
            for &width in widths {
                revalidated_at(&mut job, root, width);
                assert_eq!(width_of(&job, inner[2]), px(width / 2));
            }
            if edited {
                job.txn_set_style(inner[0], sized(20., 10.));
                revalidated_at(&mut job, root, widths[0]);
                assert!(!job.state_text().contains("\nwaits"));
            }
            while job.rollback_txn(&mut Budget::new(1)).is_none() {}
            assert_eq!(job.state_text(), state, "{before} {widths:?} {edited}");
            assert_edit_holds(&mut job, root, inner[1], before);
            assert_edit_holds(&mut job, root, inner[0], before);
        }
    }
}

/// The general solver lays out the root, which records at once as before.
#[test]
fn a_root_left_to_the_general_solver_has_nothing_that_waits() {
    let (mut job, root, inner) = columns(&[1.]);
    turn(&mut job, root, 300);
    assert_ne!(waiting(&job), 0);
    let mut reversed = job.tree().style(root).clone();
    reversed.flex_wrap = FlexWrap::WrapReverse;
    job.begin_txn();
    job.txn_set_style(root, reversed);
    revalidated_at(&mut job, root, 300);
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    for width in [200, 220] {
        turn(&mut job, root, width);
        assert_eq!(waiting(&job), 0);
    }
    assert_edit_holds(&mut job, root, inner[0], 220);
}

#[test]
fn a_later_handoff_preserves_the_first_rows_run() {
    let (mut job, root, inner) = columns(&[1., 0.25]);
    turn(&mut job, root, 120);
    assert_eq!(width_of(&job, inner[0]), px(60));
    assert_eq!(width_of(&job, inner[1]), px(15));
    assert_edit_holds(&mut job, root, inner[0], 120);
}
