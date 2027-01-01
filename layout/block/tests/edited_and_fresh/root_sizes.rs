//! A window is resized: only the pixels of the root's size change, which `txn_resize_root` sets
//! without a whole style.
use super::*;

std::thread_local! {
    /// How often a style was set in place, in a test that counts it.
    static IN_PLACE: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

/// Sets the style in place where it can be, but whole in a layout that goes a step at a time,
/// so that the tests of windows cover both. Those that count set it in place in either.
pub(super) fn restyle(job: &mut LayoutSession, key: NodeKey, next: &BoxStyle, in_steps: bool) {
    let mut with_size = job.tree().style(key).clone();
    with_size.size = next.size;
    let pixels = next.size.map(|v| match v {
        LengthValue::Px(px) => px,
        _ => f32::NAN,
    });
    let counted = IN_PLACE.get();
    let in_place = !in_steps || counted.is_some();
    if in_place && with_size == *next && job.txn_resize_root(key, pixels) {
        IN_PLACE.set(counted.map(|n| n + 1));
        assert_eq!(job.tree().style(key), next);
    } else {
        job.txn_set_style(key, next.clone());
    }
}

#[track_caller]
fn assert_in_place(times: u32, root: Node, edits: &[Edit]) {
    IN_PLACE.set(Some(0));
    assert_fresh(root, edits);
    // `assert_fresh` makes the edits four times: as whole turns, also after a handed-over first layout
    // and before what it put off is done, and in steps.
    assert_eq!(IN_PLACE.take(), Some(4 * times));
}

fn window(display: Display, width: f32, height: f32) -> BoxStyle {
    BoxStyle {
        display,
        position: Position::Relative,
        size: [px(width), px(height)],
        ..Default::default()
    }
}

/// What reads the window's width and height: percentages, offsets of a positioned box, texts that
/// wrap, items that grow.
fn page() -> Vec<Node> {
    let half = sized(LengthValue::Percent(0.5), LengthValue::Percent(0.25));
    let corner = BoxStyle {
        position: Position::Absolute,
        inset: [LengthValue::Auto, px(5.), px(5.), LengthValue::Auto],
        ..sized(px(20.), px(20.))
    };
    let grows = BoxStyle {
        flex_grow: 1.,
        ..style(Display::Block)
    };
    vec![
        row(vec![text(grows, 9), node(sized(px(40.), px(10.)), vec![])]),
        node(half, vec![text(style(Display::Block), 7)]),
        node(corner, vec![]),
        text(style(Display::Block), 12),
    ]
}

const SIZES: [[f32; 2]; 7] = [
    [200., 300.],
    [100., 300.],
    [320., 300.],
    [100., 150.],
    [0., 150.],
    [200., 0.],
    [320., 300.],
];

#[test]
fn a_page_follows_its_window_there_and_back() {
    for display in [Display::Block, Display::Flex, Display::Grid] {
        let limited = |mut s: BoxStyle| {
            s.min_size = [px(120.), LengthValue::Percent(0.5)];
            s.max_size[0] = px(300.);
            s.padding = [px(3.), LengthValue::Percent(0.1), px(3.), px(3.)];
            s
        };
        for with in [|s| s, limited] {
            let edits: Vec<_> = SIZES
                .iter()
                .flat_map(|&[w, h]| {
                    [
                        Edit::Style(0, with(window(display, w, h))),
                        Edit::Text(3, w as i32 / 40 + 1),
                    ]
                })
                .collect();
            let root = node(with(window(display, 320., 300.)), page());
            assert_in_place(SIZES.len() as u32, root, &edits);
        }
    }
}

/// An edit of long lanes takes up their last layout where nothing changed. A window of another size
/// takes up none, also in a space that stays.
#[test]
fn a_long_page_is_laid_out_again_in_a_resized_window() {
    for display in [Display::Block, Display::Flex, Display::GridLanes] {
        let at = |w, h| {
            let mut s = window(display, w, h);
            s.flex_direction = FlexDirection::Column;
            s.grid.columns = vec![GridTrackSize::Fr(1.); 2];
            s
        };
        let list = (0..40).map(|_| text(style(Display::Block), 5)).collect();
        let mut edits = vec![];
        for (n, [w, h]) in SIZES.into_iter().enumerate() {
            let wider = Edit::Style(0, at(w + 30., h));
            edits.extend([
                Edit::Text(20 + n, 9),
                Edit::Style(0, at(w, h)),
                Edit::Text(30 - n, 2),
                Edit::AtOnce(vec![wider, Edit::Text(35, n as i32 + 1)]),
            ]);
        }
        assert_in_place(2 * SIZES.len() as u32, node(at(320., 200.), list), &edits);
    }
}

/// The records of the resize before still wait when the turn changes a text as well.
#[test]
fn a_window_is_resized_in_a_turn_that_edits_its_page() {
    let sized = |w| Edit::Style(0, window(Display::Block, w, 300.));
    let words = |n| Edit::Text(3, n);
    for turn in [
        vec![sized(100.), words(3)],
        vec![words(3), sized(100.)],
        vec![sized(200.), words(3), sized(100.)],
    ] {
        let resizes = turn.iter().filter(|e| matches!(e, Edit::Style(..))).count() as u32;
        for back in [100., 200., 320.] {
            for edits in [
                vec![sized(200.), Edit::AtOnce(turn.clone()), sized(back)],
                vec![
                    sized(200.),
                    Edit::Together(turn.clone()),
                    words(5),
                    sized(back),
                ],
            ] {
                let root = node(window(Display::Block, 320., 300.), page());
                assert_in_place(2 + resizes, root, &edits);
            }
        }
    }
}

/// The rollback gives the window its size of before the turn, whatever else the turn set in it.
#[test]
fn a_resize_that_is_undone_leaves_the_page_as_it_was() {
    let at = |w| window(Display::Block, w, 300.);
    let padded = |w| BoxStyle {
        padding: [px(7.); 4],
        ..at(w)
    };
    let sized = |w| Edit::Style(0, at(w));
    let set = |w| Edit::Style(0, padded(w));
    let mixed = [
        (vec![sized(100.), sized(200.)], 2),
        (vec![sized(100.), set(100.)], 1),
        (vec![set(320.), set(100.)], 1),
        (vec![sized(100.), set(100.), set(200.)], 2),
        (vec![sized(100.), Edit::Text(3, 4), sized(200.)], 2),
    ];
    for (turn, times) in mixed {
        for edits in [
            vec![Edit::Undone(turn.clone()), Edit::Text(3, 2)],
            vec![sized(150.), Edit::Undone(turn.clone()), sized(320.)],
            vec![Edit::Undone(turn.clone()), sized(100.), sized(320.)],
        ] {
            let after = edits.iter().filter(|e| matches!(e, Edit::Style(..)));
            let times = times + after.count() as u32;
            assert_in_place(times, node(at(320.), page()), &edits);
        }
    }
}

/// `false` leaves the box, its epoch and the other boxes with its style as they were.
#[test]
fn a_box_that_is_no_window_is_not_resized_in_place() {
    let auto = |mut s: BoxStyle| {
        s.size[1] = LengthValue::Auto;
        s
    };
    let at = window(Display::Block, 320., 300.);
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, at.clone());
    let child = tree.insert(Some(root), at.clone());
    let as_tall_as_its_content = tree.insert(None, auto(at.clone()));
    let mut job = LayoutReleases::default().into_job(
        1,
        1,
        tree,
        SolverRegistry::new(exact_layout_block::block_factory_with_measured_leaves),
    );
    job.begin_txn();
    let shared = Rc::new(at.clone());
    let twins = [(); 2].map(|()| job.txn_insert_shared(None, shared.clone()));
    drop(shared);
    let refused = [
        (child, [100., 300.]),
        (as_tall_as_its_content, [100., 300.]),
        (twins[0], [100., 300.]),
        (root, [-1., 300.]),
        (root, [100., f32::NAN]),
        (root, [100., f32::INFINITY]),
    ];
    for (key, size) in refused {
        let before = (job.tree().style(key).clone(), job.tree().epoch(key));
        assert!(!job.txn_resize_root(key, size), "{key:?} {size:?}");
        assert_eq!(
            (job.tree().style(key).clone(), job.tree().epoch(key)),
            before
        );
    }
    assert_eq!(*job.tree().style(twins[1]), at);
}

/// A reader that comes before the layout sees by the epochs that the last one is outdated. The
/// rollback takes them back, and keeps no layout of the turn.
#[test]
fn an_undone_resize_leaves_nothing() {
    for charge in [1, u32::MAX] {
        let (mut tree, mut all) = (SimpleTree::default(), vec![]);
        let page = node(window(Display::Block, 320., 300.), page());
        insert(&mut tree, None, &page, &mut all);
        let root = all[0];
        let mut solvers =
            SolverRegistry::new(exact_layout_block::block_factory_with_measured_leaves);
        solvers.flex = exact_layout_flex::flex_factory;
        solvers.register_measured_leaves();
        let mut job = LayoutReleases::default().into_job(1, 1, tree, solvers);
        let lay_out = |job: &mut LayoutSession| {
            let roots = [(root, in_width(320), Solver::Block)];
            let slices = LayoutCheckpoints::default();
            let mut task = job.txn_revalidate_roots(&roots, &slices);
            let result = loop {
                let step = slices.poll(task.as_mut(), &mut Budget::new(charge));
                if let std::task::Poll::Ready(result) = step {
                    break result;
                }
            };
            result.unwrap();
        };
        job.begin_txn();
        lay_out(&mut job);
        while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
        let made = |job: &LayoutSession| {
            let tree = job.tree();
            let epochs = [tree.epoch(root), tree.style_epoch(root)];
            (tree.style(root).size, epochs, job.arena().fragment_count())
        };
        let before = made(&job);
        job.begin_txn();
        assert!(job.txn_resize_root(root, [100., 300.]));
        let (size, epochs, _) = made(&job);
        assert_eq!(
            (size, epochs),
            ([px(100.), px(300.)], [job.tree().turn(); 2])
        );
        assert!(before.1.iter().all(|&epoch| epoch < job.tree().turn()));
        lay_out(&mut job);
        while job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
        assert_eq!(made(&job), before, "{charge}");
    }
}

/// A turn can be undone while its layout is under way, also when the window has its new layout and
/// nothing has accepted it yet.
#[test]
fn a_resize_undone_during_its_layout_leaves_nothing() {
    let (mut tree, mut all) = (SimpleTree::default(), vec![]);
    let page = node(window(Display::Block, 320., 300.), page());
    insert(&mut tree, None, &page, &mut all);
    let mut solvers = SolverRegistry::new(exact_layout_block::block_factory_with_measured_leaves);
    solvers.flex = exact_layout_flex::flex_factory;
    solvers.register_measured_leaves();
    let mut job = LayoutReleases::default().into_job(1, 1, tree, solvers);
    let roots = [(all[0], in_width(320), Solver::Block)];
    // Whether the layout ends within so many polls.
    let lay_out = |job: &mut LayoutSession, polls: usize| {
        let slices = LayoutCheckpoints::default();
        let mut task = job.txn_revalidate_roots(&roots, &slices);
        (0..polls).any(|_| slices.poll(task.as_mut(), &mut Budget::new(1)).is_ready())
    };
    job.begin_txn();
    assert!(lay_out(&mut job, usize::MAX));
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    job.settle();
    let before = job.arena().fragment_count();
    for polls in 0.. {
        job.begin_txn();
        assert!(job.txn_resize_root(all[0], [100., 300.]));
        let done = lay_out(&mut job, polls);
        while job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
        assert_eq!(job.arena().fragment_count(), before, "after {polls} polls");
        if done {
            break;
        }
    }
}
