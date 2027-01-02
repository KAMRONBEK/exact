//! Two roots in one tree, as an app with two windows has, each resized on its own.
use super::*;

type Change = Box<dyn Fn(&mut LayoutSession, &[NodeKey])>;

fn change(change: impl Fn(&mut LayoutSession, &[NodeKey]) + 'static) -> Change {
    Box::new(change)
}

/// A new job of two rows, each around a row 220 wide, that one around a box 50 tall, which fills it,
/// and this around a text. The boxes come in tree order.
fn two_roots() -> (LayoutSession, Vec<NodeKey>) {
    let held = BoxStyle {
        flex_grow: 1.,
        ..sized(px(60.), px(50.))
    };
    let row = BoxStyle {
        size: [px(220.), LengthValue::Auto],
        ..style(Display::Flex)
    };
    let list = || {
        let words = text(style(Display::Block), 6);
        node(row.clone(), vec![node(held.clone(), vec![words])])
    };
    let root = || node(style(Display::Flex), vec![list()]);
    job_of(&[root(), root()])
}

fn job_of(roots: &[Node]) -> (LayoutSession, Vec<NodeKey>) {
    let (mut tree, mut all) = (SimpleTree::default(), vec![]);
    for root in roots {
        insert(&mut tree, None, root, &mut all);
    }
    let mut registry = SolverRegistry::new(exact_layout_block::block_factory_with_measured_leaves);
    registry.flex = exact_layout_flex::flex_factory;
    exact_layout_grid::register_grid(&mut registry);
    registry.table = registry.grid;
    registry.register_measured_leaves();
    let job = LayoutReleases::default().into_job(1, 1, tree, registry);
    (job, all)
}

/// The boxes of both roots, laid out at these widths after `changes`.
fn turn(job: &mut LayoutSession, all: &[NodeKey], changes: &[(Change, [i32; 2])]) -> [Boxes; 2] {
    job.begin_txn();
    changes.iter().for_each(|(change, _)| change(job, all));
    let widths = changes.last().unwrap().1;
    // The last of the two, as a box may have been removed from the first.
    let second = all.iter().rfind(|&&at| job.tree().parent(at).is_none());
    let roots = [(all[0], widths[0]), (*second.unwrap(), widths[1])].map(|(root, width)| {
        let space = ConstraintSpace {
            available: [Available::Definite(units(width)), Available::MaxContent],
            percent_basis: [Some(units(width)), None],
            new_formatting_context: true,
            ..Default::default()
        };
        let solver = job.tree().style(root).display.child_solver();
        (root, space, solver)
    });
    let slices = LayoutCheckpoints::default();
    let mut task = job.txn_revalidate_roots(&roots, &slices);
    let done = slices.run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX));
    drop(task);
    done.unwrap();
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    roots.map(|(root, ..)| {
        let (accepted, mut now) = (job.accepted_fragment(root).unwrap(), vec![]);
        boxes(job, accepted, LayoutPoint::default(), &mut now, &mut vec![]);
        now
    })
}

/// The edit ends at a box of fixed size. The first resize after it that lays out the box's root
/// takes nothing from before the edit, though the other root was resized in between, and though
/// the box was moved, removed or hidden.
#[test]
fn a_root_resized_after_the_other_shows_an_edit_made_before() {
    for after in 0..4 {
        let (mut job, all) = two_roots();
        let text = |n| change(move |job, all| job.txn_set_leaf(all[3], Some(Rc::new(Words(n)))));
        let none = || change(|_, _| {});
        let moved = change(move |job, all| match after {
            0 => {}
            1 => job.txn_reparent(all[2], all[5], 1),
            2 => {
                job.txn_remove_begin(all[2]);
                while !job.txn_remove_step() {}
            }
            _ => job.txn_set_style(all[2], style(Display::None)),
        });
        let changes = [
            (none(), [300, 300]),
            (none(), [280, 300]),
            (none(), [300, 300]),
            (text(1), [300, 300]),
            (none(), [300, 280]),
            (none(), [280, 280]),
            (none(), [300, 280]),
            (text(12), [300, 280]),
            (moved, [300, 280]),
            (none(), [300, 300]),
            (none(), [280, 300]),
            (none(), [300, 300]),
            (none(), [300, 280]),
        ];
        for n in 0..changes.len() {
            let edited = turn(&mut job, &all, &changes[n..=n]);
            let (mut new, all) = two_roots();
            assert_eq!(
                edited,
                turn(&mut new, &all, &changes[..=n]),
                "{after}, turn {n}"
            );
        }
    }
}

/// A turn that resizes both roots records at once what they ask. What the resize before it asked
/// is recorded first, or the edit would take the older layout of the row for its last one.
#[test]
fn a_turn_that_resizes_both_roots_comes_after_the_resize_before_it() {
    let window = |height| BoxStyle {
        size: [LengthValue::Auto, px(height)],
        ..flex(FlexDirection::Column)
    };
    let row = BoxStyle {
        size: [LengthValue::Auto, LengthValue::Percent(0.5)],
        ..style(Display::Flex)
    };
    let roots = || {
        let words = text(style(Display::Block), 60);
        job_of(&[
            node(window(120.), vec![node(row.clone(), vec![words])]),
            block(vec![]),
        ])
    };
    let resize = |height| change(move |job, all| job.txn_set_style(all[0], window(height)));
    let words = change(|job, all| job.txn_set_leaf(all[2], Some(Rc::new(Words(1)))));
    let changes = [
        (change(|_, _| {}), [320, 320]),
        (resize(700.), [320, 320]),
        (resize(60.), [320, 300]),
        (words, [320, 300]),
    ];
    let (mut job, all) = roots();
    for n in 0..changes.len() {
        let edited = turn(&mut job, &all, &changes[n..=n]);
        let (mut new, all) = roots();
        assert_eq!(edited, turn(&mut new, &all, &changes[..=n]), "turn {n}");
    }
}

/// Every three turns of these: one window or both take another width in place, or a text in one of
/// them changes, alone or as the window is resized.
#[test]
fn two_windows_resized_in_place_keep_their_waiting_records_apart() {
    let window = |width: i32, words| {
        let half = BoxStyle {
            size: [LengthValue::Percent(0.5), LengthValue::Auto],
            ..style(Display::Flex)
        };
        let held = BoxStyle {
            flex_grow: 1.,
            ..sized(px(60.), px(50.))
        };
        let inner = node(held, vec![text(style(Display::Block), words)]);
        let words = text(style(Display::Block), 9);
        node(
            sized(px(width as f32), px(300.)),
            vec![node(half, vec![inner]), words],
        )
    };
    let job_at = |widths: [i32; 2], words: [i32; 2]| {
        job_of(&[window(widths[0], words[0]), window(widths[1], words[1])])
    };
    // Which windows are resized, and in which a text changes.
    let steps = [
        ([true, false], [false; 2]),
        ([false, true], [false; 2]),
        ([true; 2], [false; 2]),
        ([false; 2], [true, false]),
        ([false; 2], [false, true]),
        ([true, false], [true, false]),
        ([true, false], [false, true]),
    ];
    for order in 0..steps.len().pow(3) {
        let (mut widths, mut words) = ([300; 2], [6; 2]);
        let (mut job, all) = job_at(widths, words);
        turn(&mut job, &all, &[(change(|_, _| {}), widths)]);
        for n in 0..3 {
            let (resized, edited) = steps[order / steps.len().pow(n) % steps.len()];
            for i in 0..2 {
                if resized[i] {
                    widths[i] = 500 - widths[i];
                }
                if edited[i] {
                    words[i] = 7 - words[i];
                }
            }
            let changes = change(move |job, all| {
                for i in 0..2 {
                    if resized[i] {
                        assert!(job.txn_resize_root(all[5 * i], [widths[i] as f32, 300.]));
                    }
                    if edited[i] {
                        job.txn_set_leaf(all[5 * i + 3], Some(Rc::new(Words(words[i]))));
                    }
                }
            });
            let kept = turn(&mut job, &all, &[(changes, widths)]);
            let (mut new, all) = job_at(widths, words);
            let fresh = turn(&mut new, &all, &[(change(|_, _| {}), widths)]);
            assert_eq!(kept, fresh, "{order}, turn {n}");
        }
    }
}

/// The lines of vertical text in a row are as long as the page is high (CSS Writing Modes 4 §7.3.1).
/// A root on a page as high as its content moves into a page 100 high, and is a root again once the
/// box around it goes. A move that is undone leaves nothing to lay out.
#[test]
fn a_box_reads_the_height_of_the_page_that_it_is_in() {
    let mut tree = SimpleTree::default();
    let page = tree.insert(None, style(Display::Block));
    let around = tree.insert(Some(page), style(Display::Block));
    let moved = tree.insert(None, style(Display::Block));
    let row = tree.insert(Some(moved), flex(FlexDirection::Row));
    let mut vertical = style(Display::Block);
    vertical.writing.mode = WritingMode::VerticalRl;
    let words = tree.insert(Some(row), vertical);
    tree.set_text(words, "one two three four".into());
    let mut registry = SolverRegistry::new(exact_layout_block::block_factory);
    registry.flex = exact_layout_flex::flex_factory;
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    job.set_shaper(Some(Box::new(DeterministicShaper::default())));
    let mut turn = |edit: fn(&mut LayoutSession, [NodeKey; 2]), root, height, undone: bool| {
        job.begin_txn();
        edit(&mut job, [moved, around]);
        let mut space = in_width(320);
        space.available[1] = height;
        let slices = LayoutCheckpoints::default();
        let roots = [(root, space, Solver::Block)];
        let mut task = job.txn_revalidate_roots(&roots, &slices);
        let done = slices.run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX));
        drop(task);
        let spent = done.unwrap().spent;
        if undone {
            while job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
        } else {
            while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
        }
        let text = job.accepted_fragment(words).unwrap();
        (job.arena().get(text).size.height, spent)
    };
    let (alone, _) = turn(|_, _| {}, moved, Available::MaxContent, false);
    assert!(alone > units(100));
    let into =
        |job: &mut LayoutSession, [moved, around]: [_; 2]| job.txn_reparent(moved, around, 0);
    turn(into, page, Available::Definite(units(100)), true);
    let again = turn(|_, _| {}, moved, Available::MaxContent, false);
    assert_eq!(again, (alone, 0));
    let (inside, _) = turn(into, page, Available::Definite(units(100)), false);
    assert!(inside <= units(100), "{inside:?}");
    let out = |job: &mut LayoutSession, [_, around]: [_; 2]| {
        job.txn_remove_begin(around);
        while !job.txn_remove_step() {}
    };
    let (out, _) = turn(out, moved, Available::MaxContent, false);
    assert_eq!(out, alone);
}

/// A turn that gives a page another root and another height is undone. The first root then settles
/// at the height its page had, which breaks the lines of vertical text.
#[test]
fn a_root_that_comes_back_settles_at_the_height_of_its_page() {
    let mut vertical = style(Display::Block);
    vertical.writing.mode = WritingMode::VerticalRl;
    vertical.leaf_sizing = LeafSizing::BlockText;
    let (mut job, all) = job_of(&[block(vec![text(vertical, 9)])]);
    let lay_out = |job: &mut LayoutSession, root, height| {
        let mut space = in_width(320);
        space.available[1] = Available::Definite(units(height));
        let (roots, slices) = ([(root, space, Solver::Block)], LayoutCheckpoints::default());
        let mut task = job.txn_revalidate_roots(&roots, &slices);
        let done = slices.run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX));
        drop(task);
        done.unwrap();
    };
    let shown = |job: &LayoutSession| {
        let (accepted, mut now) = (job.accepted_fragment(all[0]).unwrap(), vec![]);
        boxes(job, accepted, LayoutPoint::default(), &mut now, &mut vec![]);
        now
    };
    job.begin_txn();
    lay_out(&mut job, all[0], 60);
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    let first = shown(&job);

    job.begin_txn();
    // After an edit of the root itself, the turn's other edits do not settle it.
    job.txn_set_style(all[0], sized(px(300.), LengthValue::Auto));
    let other = job.txn_insert(None, style(Display::Block));
    job.txn_reparent(all[1], other, 0);
    job.txn_remove_begin(all[0]);
    while !job.txn_remove_step() {}
    lay_out(&mut job, other, 400);
    while job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
    job.settle();
    assert_eq!(shown(&job), first);
}
