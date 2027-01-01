//! Texts that the block solver breaks into lines, which the fast paths hand to it one by one.
use super::*;
use exact_layout_block::BlockFrame;

pub(super) fn lines(q: &Question) -> Option<Result<Box<dyn SolverFrame>, LayoutRefusal>> {
    (q.solver == Solver::Block).then(|| {
        let frame = BlockFrame::new(&q.kind)
            .with_paragraph_clamping()
            .with_block_alignment()
            .with_font_services(Box::new(DeterministicShaper::default()));
        Ok(Box::new(frame) as Box<dyn SolverFrame>)
    })
}

/// A window so wide, or one as wide as its page.
fn window(width: Option<i32>) -> ConstraintSpace {
    ConstraintSpace {
        available: [
            width.map_or(Available::MaxContent, |w| Available::Definite(units(w))),
            Available::MaxContent,
        ],
        percent_basis: [width.map(units), None],
        ..viewport()
    }
}

/// The boxes and their baselines in the second window: on the fast paths, after the first window
/// and on a new page, and by the general solvers on a new page.
fn laid_out(root: &Node, windows: [ConstraintSpace; 2]) -> [Vec<([f32; 4], Baselines)>; 3] {
    let lay = |registry, windows: &[ConstraintSpace]| {
        let mut tree = SimpleTree::default();
        let key = insert(&mut tree, None, root);
        let solver = tree.style(key).display.child_solver();
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
        job.set_shaper(Some(Box::new(DeterministicShaper::default())));
        for &window in windows {
            job.begin_txn();
            let slices = LayoutCheckpoints::default();
            let roots = [(key, window, solver)];
            let mut task = job.txn_revalidate_roots(&roots, &slices);
            slices
                .run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX))
                .unwrap();
            drop(task);
            while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
            job.settle();
        }
        let layout = job.accepted_fragment(key).unwrap();
        let tree = canonicalize_fragment_tree(job.arena(), layout);
        let baselines = tree.fragments.iter().map(|f| f.baselines);
        boxes(&tree).into_iter().zip(baselines).collect()
    };
    let fast = || registry().with_factory_beside_fast_paths(lines);
    let general = registry().with_configured_factory(lines);
    [
        lay(fast(), &windows),
        lay(fast(), &windows[1..]),
        lay(general, &windows[1..]),
    ]
}

/// Two texts, each in every kind of box, in every kind of container. A text can hold a box that is
/// not in its lines.
#[test]
fn the_fast_paths_leave_texts_where_the_general_solvers_do() {
    use SizeKeyword::{FitContent, MaxContent, MinContent};
    let keyword = LengthValue::Keyword;
    let with = |display, change: fn(&mut BoxStyle)| {
        let mut s = style(display);
        change(&mut s);
        s
    };
    let boxes = [
        style(Display::Block),
        with(Display::Block, |s| {
            s.size[0] = LengthValue::Keyword(FitContent)
        }),
        style(Display::Flex),
        with(Display::Flex, |s| s.align_items = AlignItems::Baseline),
        with(Display::Flex, |s| s.flex_wrap = FlexWrap::Wrap),
        with(Display::Flex, |s| s.flex_direction = FlexDirection::Column),
        columns(Display::Grid, &[40., 40.]),
        with(Display::Grid, |s| {
            s.grid.columns = vec![GridTrackSize::Auto, GridTrackSize::Fr(1.)];
            s.align_items = AlignItems::Baseline;
        }),
    ];
    let texts: [&dyn Fn(&mut BoxStyle); 9] = [
        &|_| {},
        &|s| s.min_size[0] = keyword(MinContent),
        &|s| s.max_size[0] = keyword(FitContent),
        &|s| s.size[0] = keyword(MaxContent),
        &|s| s.size[0] = LengthValue::Percent(0.5),
        &|s| s.size[1] = px(50.),
        &|s| s.padding = [px(3.); 4],
        &|s| s.flex_grow = 1.,
        &|s| s.aspect_ratio = Some(AspectRatio::new(2., 1.)),
    ];
    let absolute = with(Display::Block, |s| {
        s.position = Position::Absolute;
        s.size = [px(10.); 2];
    });
    for container in &boxes {
        for around in [None, Some(&boxes[1]), Some(&boxes[5]), Some(&boxes[7])] {
            for (at, text) in texts.iter().enumerate() {
                for inside in 0..3 {
                    let item = |change: &dyn Fn(&mut BoxStyle)| {
                        let mut s = style(Display::Block);
                        change(&mut s);
                        s.position = Position::Relative;
                        let inside = match inside {
                            0 => vec![],
                            1 => vec![node(style(Display::None), vec![])],
                            _ => vec![node(absolute.clone(), vec![])],
                        };
                        let text = Node(s, Source::Lines, inside);
                        match around {
                            Some(s) => node(s.clone(), vec![text]),
                            None => text,
                        }
                    };
                    // The container is the page itself, which alone is laid out in an unlimited width.
                    let page = node(container.clone(), vec![item(text), item(&|_| {})]);
                    for width in [Some(60), Some(130), None] {
                        let windows = [Some(300), width].map(window);
                        let [resized, new, general] = laid_out(&page, windows);
                        let around = around.map(|s| s.display);
                        let page = (container.display, around, at, inside, width);
                        assert_eq!(new, general, "{page:?}");
                        assert_eq!(resized, general, "resized {page:?}");
                    }
                }
            }
        }
    }
}

/// A wrapping column looks for its content width before its item has a width. The words in the item
/// have a flex basis of zero there and break into more lines, so the column breaks at the height of
/// fewer.
#[test]
fn a_wrapping_column_breaks_where_a_flex_basis_makes_its_words_shorter() {
    let column = || BoxStyle {
        flex_direction: FlexDirection::Column,
        ..style(Display::Flex)
    };
    let whole = |mut s: BoxStyle| {
        s.size[0] = LengthValue::Percent(1.);
        s
    };
    let share = || BoxStyle {
        flex_grow: 1.,
        flex_basis: px(0.),
        min_size: [px(0.), LengthValue::Auto],
        ..style(Display::Block)
    };
    let words = Node(share(), Source::Lines, vec![]);
    let row = node(
        whole(style(Display::Flex)),
        vec![node(share(), vec![]), words],
    );
    let wide = BoxStyle {
        size: [px(400.), px(0.)],
        ..style(Display::Block)
    };
    let wrapping = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..column()
    };
    let centered = BoxStyle {
        align_items: AlignItems::Center,
        ..whole(column())
    };
    let inner = node(wrapping, vec![row, node(wide, vec![])]);
    let page = node(style(Display::Flex), vec![node(centered, vec![inner])]);
    let [_, new, general] = laid_out(&page, [Some(500); 2].map(window));
    assert_eq!(new, general);
    assert_eq!(general[2].0[2], 500.);
}

/// Words of a column's own are an item. A child as high as the column is higher than its content
/// beside them, and grows with the column. Chromium and Firefox do the same.
#[test]
fn a_child_as_high_as_a_column_with_words_of_its_own_is_stretched_with_it() {
    let mut text = style(Display::Block);
    text.size[1] = LengthValue::Percent(1.);
    text.flex_shrink = 0.;
    let mut column = style(Display::Flex);
    column.size[0] = LengthValue::Percent(0.5);
    column.flex_direction = FlexDirection::Column;
    let text = Node(text, Source::Lines, vec![]);
    let column = Node(column, Source::Lines, vec![text]);
    let page = node(
        style(Display::Block),
        vec![node(style(Display::Flex), vec![column])],
    );
    let [resized, new, general] = laid_out(&page, [Some(300), Some(120)].map(window));
    let [column, own, text] = [2, 3, 4].map(|at| general[at].0);
    assert_eq!(
        [own[3], text[1], text[3]],
        [column[3] / 2., column[3] / 2., column[3]]
    );
    assert_eq!(new, general);
    assert_eq!(resized, general);
}

/// A row of buttons in a column, which another box makes wider than the row. The page asks the
/// column's width. Words in place of others in a button leave it, so that the edit does not ask it
/// again. Words that go or come do. After each edit every box is where it is on a new page.
#[test]
fn words_in_place_of_others_leave_the_widths_around_their_button() {
    let mut button = style(Display::Flex);
    button.flex_grow = 1.;
    button.flex_basis = px(0.);
    button.size[1] = px(44.);
    let button = || {
        let text = Node(style(Display::Block), Source::Lines, vec![]);
        node(
            button.clone(),
            vec![node(style(Display::Block), vec![text])],
        )
    };
    let mut wide = style(Display::Block);
    wide.size = [px(4000.), px(9.)];
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    column.flex_grow = 1.;
    let new_job = |words: &str| {
        let row = node(style(Display::Flex), (0..30).map(|_| button()).collect());
        let column = node(column.clone(), vec![row, node(wide.clone(), vec![])]);
        let page = node(style(Display::Flex), vec![column]);
        let mut tree = SimpleTree::default();
        let root = insert(&mut tree, None, &page);
        let mut text = root;
        for at in [0, 0, 1, 0, 0] {
            text = tree.children(text)[at];
        }
        tree.set_text(text, words.into());
        let registry = registry().with_factory_beside_fast_paths(lines);
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
        job.set_shaper(Some(Box::new(DeterministicShaper::default())));
        job.begin_txn();
        (job, root, text)
    };
    // The boxes and what the turn was charged.
    let turn = |job: &mut LayoutSession, root| {
        let slices = LayoutCheckpoints::default();
        let roots = [(root, window(Some(5000)), Solver::Flex)];
        let mut task = job.txn_revalidate_roots(&roots, &slices);
        let done = slices
            .run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX))
            .unwrap();
        drop(task);
        while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
        let mut boxes = vec![];
        let page = job.accepted_fragment(root).unwrap();
        let mut next = vec![(page, LayoutPoint::default())];
        while let Some((layout, at)) = next.pop() {
            job.arena().with(job.published_child(layout), |f| {
                boxes.push((f.node, at, f.size, f.baselines));
                next.extend(f.children.iter().map(|c| (c.fragment, c.offset)));
            });
        }
        (boxes, done.spent)
    };
    let (mut job, root, text) = new_job("ab cde f");
    turn(&mut job, root);
    let mut edit = |words: &str| {
        job.begin_txn();
        job.txn_set_text(text, words.into());
        let (edited, spent) = turn(&mut job, root);
        let (mut new, root, _) = new_job(words);
        assert_eq!(edited, turn(&mut new, root).0, "{words:?}");
        spent
    };
    // The first edit makes the records that the later ones read.
    edit("ab");
    let replaced = ["cde f", "ab", "\u{a0}", "cde f"].map(&mut edit);
    let taken = ["  ", "ab", "", "f"].map(&mut edit);
    let most = taken.into_iter().min().unwrap() * 3 / 4;
    assert!(
        replaced.iter().all(|&spent| spent < most),
        "{replaced:?} {taken:?}"
    );
}

/// A turn can lay its page out more than once before its host takes a layout. A box that the fast
/// path handed over the first time can be in the lines around it by then, which hold its words. Then
/// it has no record, and the pass that settles the page has reached all boxes without one.
#[test]
fn a_box_can_become_part_of_the_lines_around_it_within_the_first_turn() {
    let span = |display| {
        let mut s = style(display);
        s.position = Position::Static;
        s
    };
    let page = |display| {
        let words = Node(span(display), Source::Lines, vec![]);
        let text = Node(style(Display::Block), Source::Lines, vec![words]);
        node(style(Display::Flex), vec![text])
    };
    let mut tree = SimpleTree::default();
    let root = insert(&mut tree, None, &page(Display::Block));
    let text = tree.children(root)[0];
    let words = tree.children(text)[0];
    let registry = registry().with_factory_beside_fast_paths(lines);
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    job.set_shaper(Some(Box::new(DeterministicShaper::default())));
    let lay = |job: &mut LayoutJob, width| {
        let slices = LayoutCheckpoints::default();
        let roots = [(root, window(Some(width)), Solver::Flex)];
        let mut task = job.txn_revalidate_roots(&roots, &slices);
        slices
            .run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX))
            .unwrap();
    };
    job.begin_txn();
    lay(&mut job, 300);
    job.txn_set_style(words, span(Display::Inline));
    lay(&mut job, 300);
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    job.settle();
    job.begin_txn();
    lay(&mut job, 60);
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    let edited = canonicalize_fragment_tree(job.arena(), job.accepted_fragment(root).unwrap());
    let general = &laid_out(&page(Display::Inline), [300, 60].map(|w| window(Some(w))))[2];
    let general: Vec<_> = general.iter().map(|at| at.0).collect();
    assert_eq!(boxes(&edited), general);
}
