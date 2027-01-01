//! Texts whose size follows the environment, as with the text size that a user sets.
use super::*;
use std::cell::{Cell, RefCell};
use std::{collections::BTreeSet, task::Poll};

/// This many words of 40 by 16. In the first environment the first line is 24 high, and the first
/// two words stay together, as with a character of another font.
struct Scaled(i32, Rc<Cell<bool>>);
impl Scaled {
    fn first(&self) -> [i32; 2] {
        if self.1.get() {
            [16, self.0.min(1)]
        } else {
            [24, self.0.min(2)]
        }
    }
}
impl MeasureLeaf for Scaled {
    fn natural_block_is_final(&self) -> bool {
        true
    }
    fn text_can_overflow(&self) -> bool {
        true
    }
    fn baseline_stays_in_box(&self) -> bool {
        false
    }
    fn unwrapped_text(&self) -> Result<Option<[LayoutUnit; 3]>, LeafFailure> {
        let [line, _] = self.first();
        Ok(Some([40 * self.0, line, line - 4].map(units)))
    }
    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        let [line, together] = self.first();
        let width = known[0].unwrap_or(units(40 * self.0));
        let fit = (width.raw() / 64 / 40).max(1);
        let rest = (self.0 - fit.max(together)).max(0);
        let natural = units(line + 16 * ((rest + fit - 1) / fit));
        let mut metrics = LeafMetrics::fixed([width, known[1].unwrap_or(natural)]);
        metrics.contributions[1] = MinMaxSizes::fixed(natural);
        metrics.widest_line = width.min(units(40 * self.0)).max(units(40 * together));
        metrics.baseline = Some(units(line - 4));
        if known[0].is_none() {
            metrics.contributions[0].min_content = units(40 * together);
        }
        Ok(metrics)
    }
}

/// The page with texts of so many words at these places.
fn page(
    root: &Node,
    texts: &[(usize, i32)],
    later: &Rc<Cell<bool>>,
) -> (LayoutSession, Vec<NodeKey>) {
    let mut registry = SolverRegistry::new(exact_layout_block::block_factory_with_measured_leaves);
    registry.flex = exact_layout_flex::flex_factory;
    exact_layout_grid::register_grid(&mut registry);
    registry.register_measured_leaves();
    let (mut tree, mut all) = (SimpleTree::default(), vec![]);
    insert(&mut tree, None, root, &mut all);
    for &(at, words) in texts {
        let epoch = tree.epoch(all[at]);
        let source: Rc<dyn MeasureLeaf> = Rc::new(Scaled(words, later.clone()));
        tree.set_measured_leaf(all[at], epoch, Some(source))
            .unwrap();
    }
    let job = LayoutReleases::default().into_job(1, 1, tree, registry);
    (job, all)
}

/// Lays the page out and leaves the turn open. The number of boxes that were checked or laid out.
fn lay(job: &mut LayoutSession, root: NodeKey, width: i32, later: bool, steps: bool) -> u32 {
    lay_in(job, root, 1 + u64::from(later), width, steps)
}

/// The same in the environment `env`.
fn lay_in(job: &mut LayoutSession, root: NodeKey, env: u64, width: i32, steps: bool) -> u32 {
    let space = ConstraintSpace {
        env: EnvRevision(env),
        ..in_width(width)
    };
    let slices = LayoutCheckpoints::default();
    let roots = [(root, space, Solver::Block)];
    let mut task = job.txn_revalidate_roots(&roots, &slices);
    let result = if steps {
        loop {
            if let Poll::Ready(result) = slices.poll(task.as_mut(), &mut Budget::new(1)) {
                break result;
            }
        }
    } else {
        slices.run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX))
    };
    result.unwrap().nodes_revalidated
}

fn commit(job: &mut LayoutSession, root: NodeKey) -> Boxes {
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    let mut seen = vec![];
    let root = job.accepted_fragment(root).unwrap();
    boxes(job, root, LayoutPoint::default(), &mut seen, &mut vec![]);
    seen
}

/// An edit after a turn in another environment asks no question of the earlier one again: the texts
/// would answer it in the later one.
#[test]
fn an_edit_asks_nothing_of_an_earlier_environment() {
    let mut low = flex(FlexDirection::Column);
    (low.size[1], low.align_items) = (px(8.), AlignItems::Baseline);
    let mut grows = style(Display::Block);
    grows.flex_grow = 1.;
    let words = |n| text(style(Display::Block), n);
    let around = node(style(Display::Block), vec![words(1), words(4)]);
    let root = block(vec![node(low, vec![node(grows, vec![around])])]);
    let later = Rc::new(Cell::new(false));
    let row = flex(FlexDirection::Row);

    let (mut kept, all) = page(&root, &[(4, 1), (5, 4)], &later);
    kept.begin_txn();
    lay(&mut kept, all[0], 160, false, false);
    commit(&mut kept, all[0]);
    // In steps, the general solver leaves what it asked of the texts on record.
    kept.begin_txn();
    kept.txn_set_style(all[3], row.clone());
    lay(&mut kept, all[0], 160, false, true);
    commit(&mut kept, all[0]);
    later.set(true);
    kept.begin_txn();
    lay(&mut kept, all[0], 320, true, false);
    commit(&mut kept, all[0]);
    kept.begin_txn();
    kept.txn_set_leaf(all[4], Some(Rc::new(Scaled(2, later.clone()))));
    // The text has another width. The answers of its row in the later environment hold.
    assert_eq!(lay(&mut kept, all[0], 320, true, false), 2);
    let now = commit(&mut kept, all[0]);

    let (mut fresh, all) = page(&root, &[(4, 2), (5, 4)], &later);
    fresh.begin_txn();
    fresh.txn_set_style(all[3], row);
    lay(&mut fresh, all[0], 320, true, false);
    assert_eq!(now, commit(&mut fresh, all[0]));
}

/// The same for an edit in the turn that changes the environment.
#[test]
fn an_edit_in_another_environment_asks_nothing_of_the_earlier_one() {
    let words = |n| text(style(Display::Block), n);
    let mut wide = style(Display::Block);
    wide.aspect_ratio = Some(AspectRatio::new(3., 1.));
    let grid = node(
        style(Display::Grid),
        vec![words(1), node(wide, vec![words(1)])],
    );
    let root = block(vec![block(vec![grid])]);
    let later = Rc::new(Cell::new(false));

    let (mut kept, all) = page(&root, &[(3, 1), (5, 1)], &later);
    kept.begin_txn();
    lay(&mut kept, all[0], 120, false, false);
    commit(&mut kept, all[0]);
    kept.begin_txn();
    kept.txn_set_leaf(all[5], Some(Rc::new(Scaled(1, later.clone()))));
    lay(&mut kept, all[0], 120, false, false);
    while kept.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
    later.set(true);
    kept.begin_txn();
    kept.txn_set_leaf(all[3], Some(Rc::new(Scaled(0, later.clone()))));
    lay(&mut kept, all[0], 320, true, false);
    let now = commit(&mut kept, all[0]);

    let (mut fresh, all) = page(&root, &[(3, 0), (5, 1)], &later);
    fresh.begin_txn();
    lay(&mut fresh, all[0], 320, true, false);
    assert_eq!(now, commit(&mut fresh, all[0]));
}

/// A page whose first layout has recorded nothing is resized in a turn that is undone, and the job
/// hears of another environment before or after that. Nothing of the undone layout or of the
/// earlier environment stays, whether the next turn resizes the page or edits a text of it too.
#[test]
fn a_resize_undone_before_the_environment_changes_leaves_no_answer() {
    let words = |n| text(style(Display::Block), n);
    let row = node(flex(FlexDirection::Row), vec![words(2), words(3)]);
    let root = block(vec![block(vec![row]), words(4)]);
    for (told_first, edits) in [(false, false), (false, true), (true, false), (true, true)] {
        let later = Rc::new(Cell::new(false));
        let texts = |last| [(3, 2), (4, 3), (5, last)];
        let (mut kept, all) = page(&root, &texts(4), &later);
        kept.set_environment(EnvRevision(1));
        let change = |job: &mut LayoutJob| {
            later.set(true);
            job.set_environment(EnvRevision(2));
        };
        kept.begin_txn();
        lay(&mut kept, all[0], 320, false, false);
        commit(&mut kept, all[0]);
        if told_first {
            change(&mut kept);
        }
        kept.begin_txn();
        lay(&mut kept, all[0], 90, told_first, false);
        while kept.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
        if !told_first {
            change(&mut kept);
        }
        kept.begin_txn();
        let mut last = 4;
        if edits {
            last = 6;
            kept.txn_set_leaf(all[5], Some(Rc::new(Scaled(last, later.clone()))));
        }
        lay(&mut kept, all[0], 90, true, false);
        let now = commit(&mut kept, all[0]);

        let (mut fresh, all) = page(&root, &texts(last), &later);
        fresh.begin_txn();
        lay(&mut fresh, all[0], 90, true, false);
        assert_eq!(now, commit(&mut fresh, all[0]), "{told_first} {edits}");
    }
}

/// The widths that a box above the edit answered in an earlier environment do not tell whether it
/// is as wide as before.
#[test]
fn an_edit_compares_no_width_of_an_earlier_environment() {
    let words = |n| text(style(Display::Block), n);
    let mut float = style(Display::Block);
    float.float = FloatSide::Right;
    let inner = node(style(Display::Block), vec![words(2), words(1)]);
    let beside = node(style(Display::Grid), vec![]);
    let around = node(style(Display::Block), vec![inner]);
    let root = block(vec![node(float, vec![around, beside])]);
    let later = Rc::new(Cell::new(false));

    let (mut kept, all) = page(&root, &[(4, 2), (5, 1)], &later);
    kept.begin_txn();
    lay(&mut kept, all[0], 160, false, false);
    commit(&mut kept, all[0]);
    kept.begin_txn();
    kept.txn_set_style(all[3], flex(FlexDirection::Column));
    lay(&mut kept, all[0], 160, false, false);
    commit(&mut kept, all[0]);
    later.set(true);
    kept.begin_txn();
    lay(&mut kept, all[0], 80, true, false);
    commit(&mut kept, all[0]);
    for words in [2, 1, 3, 2] {
        kept.begin_txn();
        kept.txn_set_leaf(all[5], Some(Rc::new(Scaled(words, later.clone()))));
        lay(&mut kept, all[0], 80, true, false);
        let now = commit(&mut kept, all[0]);

        let (mut fresh, all) = page(&root, &[(4, 2), (5, words)], &later);
        fresh.begin_txn();
        fresh.txn_set_style(all[3], flex(FlexDirection::Column));
        lay(&mut fresh, all[0], 80, true, false);
        assert_eq!(now, commit(&mut fresh, all[0]), "{words}");
    }
}

/// [`Scaled`] words that offer what they answer at the only width they were asked for, as an app's
/// texts do.
struct Offers(Scaled, RefCell<BTreeSet<Option<LayoutUnit>>>);
impl MeasureLeaf for Offers {
    fn natural_block_is_final(&self) -> bool {
        true
    }
    fn text_can_overflow(&self) -> bool {
        true
    }
    fn text_offer(&self, at: Option<LayoutUnit>) -> Result<Option<[LayoutUnit; 3]>, LeafFailure> {
        let mut widths = self.1.borrow_mut();
        widths.extend(at.map(Some));
        let only = widths.first().copied().flatten();
        let Some(width) = only.filter(|_| widths.len() == 1) else {
            return Ok(None);
        };
        let metrics = self.0.measure([Some(width), None])?;
        let baseline = metrics.baseline.unwrap();
        Ok(Some([metrics.widest_line, metrics.size[1], baseline]))
    }
    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        self.1.borrow_mut().insert(known[0]);
        self.0.measure(known)
    }
}

/// A box that keeps answers of two environments is not asked again on its own: its texts would
/// answer the earlier one as they do in the later one.
#[test]
fn an_edit_asks_no_box_with_a_question_of_an_earlier_environment() {
    let words = || text(style(Display::Block), 1);
    let (column, mut wraps) = (flex(FlexDirection::Column), flex(FlexDirection::Column));
    wraps.flex_wrap = FlexWrap::Wrap;
    let mut start = style(Display::Block);
    start.align_self = AlignSelf::FlexStart;
    let start = node(
        start,
        vec![node(wraps, vec![block(vec![words()]), words()])],
    );
    let row = node(flex(FlexDirection::Row), vec![node(column, vec![start])]);
    let root = block(vec![row]);
    // Of each turn: its environment, its width, the words of the two texts, and whether it is
    // undone. The second text ends with one word.
    type Turn<'a> = (u64, i32, &'a [(usize, i32)], bool);
    let lays = |turns: &[Turn]| {
        let later = Rc::new(Cell::new(false));
        let (mut job, all) = page(&root, &[], &later);
        let mut seen = vec![];
        for &(env, width, texts, undone) in turns {
            later.set(env == 2);
            job.begin_txn();
            for &(at, words) in texts {
                let source = Offers(Scaled(words, later.clone()), Default::default());
                job.txn_set_leaf(all[at], Some(Rc::new(source)));
            }
            lay_in(&mut job, all[0], env, width, false);
            if undone {
                while job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
                continue;
            }
            seen = commit(&mut job, all[0]);
            job.settle();
        }
        seen
    };
    let edited = lays(&[
        (1, 320, &[(6, 4), (7, 1)], false),
        (1, 120, &[], false),
        (2, 120, &[(7, 3)], false),
        (2, 120, &[(7, 3)], false),
        (2, 320, &[], true),
        (3, 120, &[], false),
        (3, 120, &[(7, 1)], false),
    ]);
    assert_eq!(edited, lays(&[(3, 120, &[(6, 4), (7, 1)], false)]));
}
