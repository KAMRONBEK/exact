//! A box the cold path declines is answered by the general solver on its own, so the boxes
//! above it stay on the cold path (LLP 1186.007 E7).
use super::*;

fn plain(direction: FlexDirection) -> BoxStyle {
    BoxStyle {
        flex_direction: direction,
        size: [LengthValue::Auto; 2],
        min_size: [LengthValue::Px(0.); 2],
        ..container()
    }
}

/// Boxes inside each other, each beside an empty one. The cold path declines a level whose
/// flag is set: the level also holds lines packed in reverse.
fn nest(levels: impl Iterator<Item = (BoxStyle, bool)>) -> (SimpleTree, NodeKey) {
    let root_style = BoxStyle {
        size: [LengthValue::Px(300.), LengthValue::Px(400.)],
        ..plain(FlexDirection::Column)
    };
    let (mut tree, root) = flat(root_style, &[]);
    let mut at = root;
    for (style, declines) in levels {
        at = tree.insert(Some(at), style);
        tree.insert(Some(at), sized([LengthValue::Px(20.); 2]));
        if declines {
            let reverse = BoxStyle {
                flex_wrap: FlexWrap::WrapReverse,
                ..plain(FlexDirection::Row)
            };
            let reverse = tree.insert(Some(at), reverse);
            tree.insert(Some(reverse), item(30.));
            tree.insert(Some(reverse), item(40.));
        }
    }
    (tree, root)
}

/// The charges and the general solver's steps in a whole first layout.
fn work((tree, root): (SimpleTree, NodeKey)) -> (u32, usize) {
    works(tree, root, &[])[0]
}

/// As [`work`], followed by the same for each width then given to the root.
fn works(tree: SimpleTree, root: NodeKey, widths: &[f32]) -> Vec<(u32, usize)> {
    works_in(ConstraintSpace::default(), tree, root, widths)
}

/// As [`works`], in `space`.
pub(super) fn works_in(
    space: ConstraintSpace,
    tree: SimpleTree,
    root: NodeKey,
    widths: &[f32],
) -> Vec<(u32, usize)> {
    let resized = |&width| {
        let mut style = tree.style(root).clone();
        style.size[0] = LengthValue::Px(width);
        (root, style)
    };
    let edits: Vec<_> = widths.iter().map(resized).collect();
    works_after(space, tree, root, &edits)
}

/// As [`work`], followed by the same for each edit.
fn works_of(tree: SimpleTree, root: NodeKey, edits: &[(NodeKey, BoxStyle)]) -> Vec<(u32, usize)> {
    works_after(ConstraintSpace::default(), tree, root, edits)
}

fn works_after(
    space: ConstraintSpace,
    tree: SimpleTree,
    root: NodeKey,
    edits: &[(NodeKey, BoxStyle)],
) -> Vec<(u32, usize)> {
    let mut registry = SolverRegistry::new(|node, q| {
        let block = exact_layout_block::block_factory_with_measured_leaves(node, q)?;
        Ok(Box::new(Counted(block)))
    });
    registry.flex = counted;
    registry.grid = |_, q| {
        Ok(Box::new(Counted(Box::new(
            exact_layout_grid::GridFrame::new(q),
        ))))
    };
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    let mut lay_out = |edit: Option<&(NodeKey, BoxStyle)>| {
        job.begin_txn();
        if let Some((node, style)) = edit {
            job.txn_set_style(*node, style.clone());
        }
        let slices = LayoutCheckpoints::default();
        let roots = [(root, space.clone(), Solver::Flex)];
        let mut budget = Budget::new(u32::MAX);
        STEPS.with(|s| s.set(0));
        let mut task = job.txn_revalidate_roots(&roots, &slices);
        slices
            .run_to_completion(task.as_mut(), &mut budget)
            .unwrap();
        drop(task);
        let work = (u32::MAX - budget.remaining, STEPS.with(|s| s.get()));
        while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
        work
    };
    core::iter::once(None)
        .chain(edits.iter().map(Some))
        .map(&mut lay_out)
        .collect()
}

pub(super) fn check(build: impl Fn() -> (SimpleTree, NodeKey)) -> (u32, usize) {
    let (fast, reference, _) = solve(&build);
    assert_eq!(shapes(&fast), shapes(&reference));
    work(build())
}

#[test]
fn a_declined_box_leaves_the_boxes_above_it_on_the_fast_path() {
    let columns = |depth| {
        let (_, steps) =
            check(|| nest((1..=depth).map(|i| (plain(FlexDirection::Column), i == depth))));
        steps
    };
    assert_eq!(columns(4), columns(16));
}

/// The fast path has the widths of a grid with an item over two `fr` columns, but not over two
/// `min-content` columns. The general solver gives those, in six steps for each grid.
#[test]
fn a_declined_box_leaves_the_grids_above_it_on_the_fast_path() {
    let zero = GridTrackSize::Length(LengthValue::Px(0.));
    let given = GridTrackSize::MinMax(Box::new((zero, GridTrackSize::Fr(1.))));
    let automatic = GridTrackSize::Fr(1.);
    for (column, over, each) in [
        (given, 1, 0),
        (automatic.clone(), 1, 0),
        (automatic, 2, 0),
        (GridTrackSize::MinContent, 2, 6),
    ] {
        let mut grid = BoxStyle {
            display: Display::Grid,
            ..Default::default()
        };
        grid.grid.columns = vec![column; over as usize];
        grid.grid_item.placement[0] = [GridLine::Span(over), GridLine::Auto];
        let steps = |depth| work(nest((1..=depth).map(|i| (grid.clone(), i == depth)))).1;
        let columns = &grid.grid.columns;
        assert_eq!(steps(16) - steps(4), 12 * each, "{columns:?}");
    }
}

/// So does a declined absolute box, of a given width or as wide as its content, for the box that
/// places it and the rows of that. One that fits its content is not declined, in a first layout or
/// in a resize.
#[test]
fn an_absolute_box_leaves_its_container_on_the_fast_path() {
    let steps = |rows, around, direction, fits: bool, width| {
        let build = || {
            let root_style = BoxStyle {
                size: [300., 400.].map(LengthValue::Px),
                ..plain(direction)
            };
            let (mut tree, root) = flat(root_style, &[]);
            let block = BoxStyle {
                display: Display::Block,
                position: Position::Relative,
                ..Default::default()
            };
            let around = BoxStyle {
                display: around,
                flex_direction: FlexDirection::Column,
                ..block.clone()
            };
            let around = tree.insert(Some(root), around);
            for _ in 0..rows {
                let row = BoxStyle {
                    position: Position::Static,
                    ..block.clone()
                };
                let row = tree.insert(Some(around), row);
                let line = BoxStyle {
                    display: Display::Block,
                    ..sized([LengthValue::Px(20.); 2])
                };
                tree.insert(Some(row), line);
            }
            let reverse = BoxStyle {
                flex_wrap: FlexWrap::WrapReverse,
                ..plain(FlexDirection::Row)
            };
            let bar = if fits { block } else { reverse };
            let bar = tree.insert(
                Some(around),
                BoxStyle {
                    position: Position::Absolute,
                    size: [width, LengthValue::Auto],
                    max_size: [LengthValue::Px(200.), LengthValue::Auto],
                    ..bar
                },
            );
            tree.insert(Some(bar), item(30.));
            tree.insert(Some(bar), item(40.));
            (tree, root)
        };
        let (tree, root) = build();
        let resize = fits.then(|| works(tree, root, &[310.])[1].1);
        (check(build).1, resize)
    };
    // In a row the container is as wide as its content, so it first stands at another width.
    for (around, direction) in [
        (Display::Block, FlexDirection::Column),
        (Display::Flex, FlexDirection::Column),
        (Display::Flex, FlexDirection::Row),
    ] {
        for (fits, width) in [
            (false, LengthValue::Percent(1.)),
            (false, LengthValue::Auto),
            (true, LengthValue::Auto),
        ] {
            let steps = |rows| steps(rows, around, direction, fits, width);
            assert_eq!(
                steps(4),
                steps(16),
                "{around:?} in {direction:?}, fits: {fits}, {width:?}"
            );
        }
    }
}

/// A box can begin and stop being declined by an edit, and be edited while it is, with the
/// boxes around it kept or laid out again.
#[test]
fn edits_in_and_around_a_declined_box_give_a_fresh_layout() {
    let wrapping = |flex_wrap| BoxStyle {
        flex_wrap,
        ..plain(FlexDirection::Row)
    };
    let small = |height| sized([200., height].map(LengthValue::Px));
    let build = |styles: &[BoxStyle; 4]| {
        let (mut tree, root) = nest((0..3).map(|_| (plain(FlexDirection::Column), false)));
        tree.set_style(root, styles[0].clone());
        let mut at = root;
        while let Some(&next) = tree.children(at).first() {
            at = next;
        }
        let outer = tree.parent(at).unwrap();
        let declined = tree.insert(Some(outer), styles[1].clone());
        let inside = tree.insert(Some(declined), styles[2].clone());
        tree.insert(Some(declined), small(30.));
        let beside = tree.insert(Some(outer), styles[3].clone());
        (tree, [root, declined, inside, beside])
    };
    let root_style = |width| BoxStyle {
        size: [width, 400.].map(LengthValue::Px),
        ..container()
    };
    let steps = [
        (1, wrapping(FlexWrap::WrapReverse)),
        (2, small(50.)),
        (0, root_style(500.)),
        (3, small(70.)),
        (2, small(10.)),
        (0, root_style(380.)),
        (1, wrapping(FlexWrap::Wrap)),
        (0, root_style(300.)),
        (1, wrapping(FlexWrap::WrapReverse)),
        (0, root_style(420.)),
    ];
    for first in [FlexWrap::Wrap, FlexWrap::WrapReverse] {
        let start = [root_style(300.), wrapping(first), small(20.), small(40.)];
        let mut now = start.clone();
        let mut edits = vec![];
        for (at, style) in &steps {
            let (tree, nodes) = build(&start);
            edits.push((nodes[*at], style.clone()));
            now[*at] = style.clone();
            let edited = edits::relaid_by(flex_factory, true, tree, nodes[0], &edits);
            let (tree, nodes) = build(&now);
            let fresh = turn(tree, nodes[0], general_flex_factory, false);
            assert_eq!(edited, shapes(&fresh), "after {} edits", edits.len());
        }
    }
}

/// A declined box around a box that every edit changes. Before the last edits it stops being
/// declined.
fn often_declined() -> (impl Fn() -> (SimpleTree, NodeKey), Vec<(NodeKey, BoxStyle)>) {
    let small = |height| sized([200., height].map(LengthValue::Px));
    let build = move || {
        let (mut tree, root) = nest((0..3).map(|i| (plain(FlexDirection::Column), i == 2)));
        let reverse = declined_in(&tree, root);
        tree.insert(Some(reverse), small(50.));
        (tree, root)
    };
    let (tree, root) = build();
    let declined = declined_in(&tree, root);
    let inside = *tree.children(declined).last().unwrap();
    let mut edits: Vec<_> = (0..40)
        .map(|i| (inside, small([60., 70., 80.][i % 3])))
        .collect();
    let wrapping = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..plain(FlexDirection::Row)
    };
    edits.insert(24, (declined, wrapping));
    (build, edits)
}

/// The last box of the last box, down to the declined one.
fn declined_in(tree: &SimpleTree, root: NodeKey) -> NodeKey {
    let mut at = root;
    while tree.style(at).flex_wrap != FlexWrap::WrapReverse {
        let inner = |&&child: &&NodeKey| !tree.children(child).is_empty();
        at = *tree.children(at).iter().find(inner).unwrap();
    }
    at
}

/// After some declines the general solver answers the box at once, also when it was hidden
/// for some edits.
#[test]
fn a_box_declined_many_times_is_laid_out_as_in_a_fresh_layout() {
    let (build, mut edits) = often_declined();
    let (tree, root) = build();
    let declined = declined_in(&tree, root);
    let shown = tree.style(declined).clone();
    let mut hidden = shown.clone();
    hidden.display = Display::None;
    edits.insert(16, (declined, hidden));
    edits.insert(20, (declined, shown));
    for n in 1..=edits.len() {
        let (tree, root) = build();
        let edited = edits::relaid_by(flex_factory, true, tree, root, &edits[..n]);
        let (mut tree, root) = build();
        for (node, style) in &edits[..n] {
            tree.set_style(*node, style.clone());
        }
        let fresh = turn(tree, root, general_flex_factory, false);
        assert_eq!(edited, shapes(&fresh), "after {n} edits");
    }
}

/// The box is left out for a while only.
#[test]
fn a_box_that_stops_being_declined_comes_back_to_the_fast_path() {
    let (build, edits) = often_declined();
    let (tree, root) = build();
    let works = works_of(tree, root, &edits);
    assert!(works[1..=24].iter().all(|&(_, steps)| steps > 0));
    assert_eq!(works.last().unwrap().1, 0, "{works:?}");
}

/// A 300 px column around `outer`, each inside the one before it, and `boxes` in the last.
fn boxes_in(
    align_items: AlignItems,
    outer: &[BoxStyle],
    boxes: &[BoxStyle],
) -> (SimpleTree, NodeKey) {
    let root_style = BoxStyle {
        size: [LengthValue::Px(300.), LengthValue::Auto],
        align_items,
        ..plain(FlexDirection::Column)
    };
    let (mut tree, root) = flat(root_style, &[]);
    let mut at = root;
    for style in outer {
        at = tree.insert(Some(at), style.clone());
    }
    for style in boxes {
        tree.insert(Some(at), style.clone());
    }
    (tree, root)
}

fn rigid(direction: FlexDirection) -> BoxStyle {
    BoxStyle {
        flex_shrink: 0.,
        ..plain(direction)
    }
}

fn sized(size: [LengthValue; 2]) -> BoxStyle {
    BoxStyle {
        size,
        ..rigid(FlexDirection::Row)
    }
}

/// A column wrapped at its content height wraps again once a height is given.
#[test]
fn a_general_answer_at_a_content_height_is_not_reused_at_a_given_one() {
    let outer = [
        rigid(FlexDirection::Row),
        rigid(FlexDirection::Column),
        BoxStyle {
            flex_wrap: FlexWrap::Wrap,
            ..rigid(FlexDirection::Column)
        },
    ];
    let overlapping = BoxStyle {
        margin: [-3., 0., 0., 0.].map(LengthValue::Px),
        ..rigid(FlexDirection::Row)
    };
    let boxes = [
        sized([40., 16.].map(LengthValue::Px)),
        sized([120., 16.].map(LengthValue::Px)),
        overlapping,
    ];
    check(|| boxes_in(AlignItems::FlexEnd, &outer, &boxes));
}

/// A row's item sized by its content has no given width, so a column wrapping in it is not
/// answered on its own: the row takes the general solver's answer.
#[test]
fn a_declined_box_without_a_given_width_declines_the_boxes_up_to_one_with_it() {
    let outer = [
        rigid(FlexDirection::Row),
        BoxStyle {
            min_size: [LengthValue::Auto, LengthValue::Px(0.)],
            ..rigid(FlexDirection::Column)
        },
        BoxStyle {
            flex_wrap: FlexWrap::Wrap,
            flex_basis: LengthValue::Px(0.),
            ..rigid(FlexDirection::Column)
        },
    ];
    let boxes = [
        sized([40., 16.].map(LengthValue::Px)),
        sized([LengthValue::Px(200.), LengthValue::Auto]),
    ];
    check(|| boxes_in(AlignItems::Stretch, &outer, &boxes));
}

/// Around a box whose content height is not proved to stand, a row lays out its item at
/// that height and again with the height given. An answer that was not kept would double
/// the work at every row.
#[test]
fn boxes_inside_each_other_around_a_declined_one_do_not_multiply_the_work() {
    let filling = BoxStyle {
        flex_grow: 1.,
        flex_basis: LengthValue::Px(0.),
        ..plain(FlexDirection::Column)
    };
    let levels = [
        plain(FlexDirection::Row),
        filling,
        plain(FlexDirection::Column),
    ];
    let bottom = [
        BoxStyle {
            flex_wrap: FlexWrap::Wrap,
            ..rigid(FlexDirection::Column)
        },
        BoxStyle {
            flex_wrap: FlexWrap::WrapReverse,
            ..plain(FlexDirection::Row)
        },
    ];
    let cost = |depth| {
        let outer = levels.iter().cycle().take(depth).chain(&bottom);
        let outer: Vec<_> = outer.cloned().collect();
        let boxes = [40., 120.].map(|width| sized([width, 16.].map(LengthValue::Px)));
        check(|| boxes_in(AlignItems::Stretch, &outer, &boxes)).0
    };
    let (shallow, deep) = (cost(12), cost(24));
    assert!(
        deep <= 3 * shallow,
        "{shallow} charges at 12 levels, {deep} at 24"
    );
}

/// With no box declined, a box laid out again at a given height asks its item once more for
/// the content height it had.
#[test]
fn boxes_inside_each_other_laid_out_again_do_not_multiply_the_work() {
    let levels = [
        BoxStyle {
            flex_grow: 1.,
            flex_basis: LengthValue::Px(0.),
            ..plain(FlexDirection::Column)
        },
        plain(FlexDirection::Column),
        BoxStyle {
            flex_wrap: FlexWrap::Wrap,
            ..plain(FlexDirection::Row)
        },
    ];
    let boxes = [
        sized([LengthValue::Px(40.), LengthValue::Percent(1.)]),
        sized([40., 16.].map(LengthValue::Px)),
    ];
    let cost = |depth| {
        let outer: Vec<_> = levels.iter().cycle().take(depth).cloned().collect();
        let (charges, steps) = check(|| boxes_in(AlignItems::Stretch, &outer, &boxes));
        assert_eq!(steps, 0);
        charges
    };
    let (shallow, deep) = (cost(12), cost(24));
    assert!(
        deep <= 3 * shallow,
        "{shallow} charges at 12 levels, {deep} at 24"
    );
}

/// A positioned box reads its container's final height, so a percentage height of one does
/// not have the boxes around it laid out again. Deeper than the search for a reader goes,
/// each box around it is laid out again once.
#[test]
fn a_positioned_box_far_inside_does_not_lay_out_the_boxes_around_it_again() {
    let cost = |depth, height| {
        let mut outer = vec![rigid(FlexDirection::Column); depth];
        outer[0].size[1] = LengthValue::Px(300.);
        outer[depth - 1].position = Position::Relative;
        let positioned = BoxStyle {
            position: Position::Absolute,
            ..sized([LengthValue::Px(20.), height])
        };
        let boxes = [sized([40., 16.].map(LengthValue::Px)), positioned];
        check(|| boxes_in(AlignItems::Stretch, &outer, &boxes)).0
    };
    let percent = |depth| cost(depth, LengthValue::Percent(1.));
    assert_eq!(percent(14), cost(14, LengthValue::Px(16.)));
    let (shallow, deep) = (percent(24), percent(48));
    assert!(
        deep <= 3 * shallow,
        "{shallow} charges at 24 levels, {deep} at 48"
    );
}

/// A box is measured at its content height and then laid out at the height it is given. A
/// resize reuses the first layout in the second, as a first layout does.
#[test]
fn a_resize_of_boxes_inside_each_other_costs_what_their_first_layout_did() {
    let growing = |flex_direction| BoxStyle {
        flex_grow: 1.,
        ..plain(flex_direction)
    };
    let wrapping = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..plain(FlexDirection::Row)
    };
    let [row, column] = [FlexDirection::Row, FlexDirection::Column].map(growing);
    let root_style = BoxStyle {
        size: [300., 400.].map(LengthValue::Px),
        ..plain(FlexDirection::Column)
    };
    for levels in [
        &[column.clone()][..],
        &[column.clone(), row.clone()],
        &[column.clone(), wrapping.clone()],
        &[column.clone(), column, row, wrapping],
    ] {
        let (mut tree, root) = flat(root_style.clone(), &[]);
        let mut at = root;
        for style in levels.iter().cycle().take(24) {
            at = tree.insert(Some(at), style.clone());
            tree.insert(Some(at), item(20.));
        }
        let works = works(tree, root, &[310., 290.]);
        assert!(works
            .iter()
            .all(|&(charges, steps)| charges <= works[0].0 && steps == 0));
    }
}

/// A growing row takes the height of a taller box beside it. It holds a wrapping column as
/// wide as its content, whose line that height does not break.
#[test]
fn a_resize_around_a_wrapping_column_stays_on_the_fast_path() {
    let root_style = BoxStyle {
        size: [LengthValue::Px(300.), LengthValue::Auto],
        ..plain(FlexDirection::Row)
    };
    let row = BoxStyle {
        flex_grow: 1.,
        flex_basis: LengthValue::Px(0.),
        ..plain(FlexDirection::Row)
    };
    let wrapping = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..rigid(FlexDirection::Column)
    };
    let (mut tree, root) = flat(root_style, &[]);
    tree.insert(Some(root), sized([20., 60.].map(LengthValue::Px)));
    let row = tree.insert(Some(root), row);
    let column = tree.insert(Some(row), wrapping);
    for _ in 0..3 {
        tree.insert(Some(column), sized([12., 4.].map(LengthValue::Px)));
    }
    let works = works(tree, root, &[310., 290.]);
    assert!(works.iter().all(|&(_, steps)| steps == 0));
}

/// A box of a given width beside a taller one is asked its content height and then given its
/// height. Resizes leave its width as it is, and the later ones lay out nothing inside.
#[test]
fn a_resize_lays_out_nothing_in_a_box_whose_width_stays() {
    let growing = |flex_direction| BoxStyle {
        flex_grow: 1.,
        ..plain(flex_direction)
    };
    let wrapping = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..plain(FlexDirection::Column)
    };
    let last_resize = |inside: &[BoxStyle]| {
        let root_style = BoxStyle {
            size: [300., 400.].map(LengthValue::Px),
            ..plain(FlexDirection::Column)
        };
        let (mut tree, root) = flat(root_style, &[]);
        let outer = tree.insert(Some(root), growing(FlexDirection::Column));
        let row = tree.insert(Some(outer), rigid(FlexDirection::Row));
        let tall = BoxStyle {
            flex_grow: 1.,
            ..sized([0., 60.].map(LengthValue::Px))
        };
        tree.insert(Some(row), tall);
        let mut at = tree.insert(Some(row), sized([LengthValue::Px(40.), LengthValue::Auto]));
        for style in inside {
            at = tree.insert(Some(at), style.clone());
        }
        let widths = [310., 290., 280., 270.];
        works(tree, root, &widths)[widths.len()]
    };
    let inside = [
        growing(FlexDirection::Column),
        growing(FlexDirection::Column),
        growing(FlexDirection::Row),
        wrapping,
        sized([12., 4.].map(LengthValue::Px)),
    ];
    assert_eq!(last_resize(&inside), last_resize(&[]));
}

/// A growing box is laid out at its content height, where a box in it that starts from zero has
/// none, and then at its own. Items' percentages refer to the height of the box they are in,
/// so the second layout finds the content height that the first found further in.
#[test]
fn a_content_height_is_found_once_for_every_height_around_the_box() {
    let growing = |flex_basis| BoxStyle {
        flex_grow: 1.,
        flex_basis,
        min_size: [0.; 2].map(LengthValue::Px),
        ..plain(FlexDirection::Column)
    };
    let [by_content, from_zero] = [LengthValue::Auto, LengthValue::Px(0.)].map(growing);
    let filling = BoxStyle {
        size: [LengthValue::Auto, LengthValue::Percent(1.)],
        ..plain(FlexDirection::Column)
    };
    let mut grid = rigid(FlexDirection::Column);
    grid.display = Display::Grid;
    grid.grid.columns = vec![GridTrackSize::Fr(1.)];
    let layouts = |outer: &[BoxStyle], container: &BoxStyle, boxes: usize| {
        let root_style = BoxStyle {
            size: [300., 400.].map(LengthValue::Px),
            ..plain(FlexDirection::Column)
        };
        let (mut tree, root) = flat(root_style, &[]);
        tree.insert(Some(root), by_content.clone());
        let mut at = root;
        for style in outer.iter().chain([container, &filling]) {
            at = tree.insert(Some(at), style.clone());
        }
        for _ in 0..boxes {
            let row = tree.insert(Some(at), rigid(FlexDirection::Row));
            tree.insert(Some(row), item(20.));
        }
        works(tree, root, &[310., 290.])
    };
    let for_ten_boxes = |outer: &[BoxStyle], container: &BoxStyle| {
        let (few, many) = (layouts(outer, container, 10), layouts(outer, container, 20));
        let mut both = few.iter().zip(&many);
        // An item as tall as its row takes the grid to the general solver.
        let general = container.display == Display::Grid;
        assert!(both.all(|(few, many)| general || few.1 == 0 && many.1 == 0));
        let added = few.iter().zip(&many).map(|(few, many)| many.0 - few.0);
        added.collect::<Vec<_>>()
    };
    let outer = [by_content.clone(), from_zero];
    for container in [rigid(FlexDirection::Column), grid] {
        assert_eq!(
            for_ten_boxes(&outer, &container),
            for_ten_boxes(&[], &container)
        );
    }
}

/// A shrinking column needs the content heights of its items, which it has laid out, and a
/// row the content width of an item it holds to a maximum. An item can also be at least as
/// tall as the column. A resize reads all three on the fast path.
#[test]
fn a_resize_of_items_sized_by_their_content_stays_on_the_fast_path() {
    let block = BoxStyle {
        display: Display::Block,
        ..Default::default()
    };
    let bounded = BoxStyle {
        max_size: [LengthValue::Px(250.), LengthValue::Auto],
        ..rigid(FlexDirection::Row)
    };
    let filling = BoxStyle {
        min_size: [LengthValue::Auto, LengthValue::Percent(1.)],
        ..rigid(FlexDirection::Column)
    };
    for (direction, item) in [
        (FlexDirection::Column, block.clone()),
        (FlexDirection::Row, bounded),
        (FlexDirection::Column, filling),
    ] {
        let build = || {
            let root_style = BoxStyle {
                size: [300., 200.].map(LengthValue::Px),
                ..plain(direction)
            };
            let (mut tree, root) = flat(root_style, &[]);
            for _ in 0..2 {
                let item = tree.insert(Some(root), item.clone());
                let inside = tree.insert(Some(item), block.clone());
                tree.insert(Some(inside), sized([110., 110.].map(LengthValue::Px)));
            }
            (tree, root)
        };
        check(build);
        let (tree, root) = build();
        let works = works(tree, root, &[310., 290.]);
        assert!(works[1..].iter().all(|&(_, steps)| steps == 0), "{works:?}");
    }
}

/// Growing items inside each other, whose flex base sizes are their content heights, are laid
/// out once each while that content fits, and no more than twice where it does not.
#[test]
fn growing_boxes_inside_each_other_are_laid_out_at_the_height_left_to_them() {
    let growing = |basis| BoxStyle {
        flex_grow: 1.,
        flex_basis: basis,
        flex_shrink: 0.,
        ..plain(FlexDirection::Column)
    };
    let cost = |basis, height| {
        let build = || {
            let root_style = BoxStyle {
                size: [300., 400.].map(LengthValue::Px),
                ..plain(FlexDirection::Column)
            };
            let (mut tree, root) = flat(root_style, &[]);
            let mut at = root;
            for _ in 0..12 {
                at = tree.insert(Some(at), growing(basis));
                tree.insert(Some(at), sized([20., 10.].map(LengthValue::Px)));
            }
            tree.insert(Some(at), sized([20., height].map(LengthValue::Px)));
            (tree, root)
        };
        check(build);
        let (tree, root) = build();
        works(tree, root, &[310., 290.])
    };
    let zero = cost(LengthValue::Px(0.), 16.);
    assert_eq!(cost(LengthValue::Auto, 16.), zero);
    let tall = cost(LengthValue::Auto, 500.);
    assert!(
        tall.iter()
            .zip(&zero)
            .all(|(tall, zero)| tall.0 <= 2 * zero.0),
        "{tall:?} against {zero:?}"
    );
}

/// A page whose column `[1]` holds a percentage height that does not read the column's, and a
/// box `[2]` of 40 by 16 pixels. `[0]` is the root.
fn page_with_a_percentage() -> (LayoutSession, [NodeKey; 3]) {
    let mut inner = sized([LengthValue::Px(20.), LengthValue::Percent(1.)]);
    inner.position = Position::Absolute;
    let root_style = BoxStyle {
        size: [300., 400.].map(LengthValue::Px),
        ..plain(FlexDirection::Column)
    };
    let (mut tree, root) = flat(root_style, &[]);
    let holder = BoxStyle {
        position: Position::Relative,
        ..rigid(FlexDirection::Column)
    };
    let outer = tree.insert(Some(root), rigid(FlexDirection::Column));
    let holder = tree.insert(Some(outer), holder);
    let fixed = tree.insert(Some(holder), sized([40., 16.].map(LengthValue::Px)));
    tree.insert(Some(holder), inner);
    let mut registry = SolverRegistry::new(exact_layout_block::block_factory_with_measured_leaves);
    registry.flex = flex_factory;
    let job = LayoutReleases::default().into_job(1, 1, tree, registry);
    (job, [root, outer, fixed])
}

/// The charges of a turn that gives `node` another size on `axis`.
fn given(job: &mut LayoutSession, root: NodeKey, node: NodeKey, axis: usize, size: f32) -> u32 {
    job.begin_txn();
    let mut style = job.tree().style(node).clone();
    style.size[axis] = LengthValue::Px(size);
    job.txn_set_style(node, style);
    let slices = LayoutCheckpoints::default();
    let roots = [(root, ConstraintSpace::default(), Solver::Flex)];
    let mut budget = Budget::new(u32::MAX);
    let mut task = job.txn_revalidate_roots(&roots, &slices);
    slices
        .run_to_completion(task.as_mut(), &mut budget)
        .unwrap();
    drop(task);
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    u32::MAX - budget.remaining
}

/// Whether a box reads its height takes a search of the boxes in it. A first layout asks that
/// about once of each. The layout after it keeps the answer for the turns that follow.
#[test]
fn a_first_layout_does_not_keep_which_boxes_read_their_height() {
    let (mut job, [root, outer, _]) = page_with_a_percentage();
    let known = |job: &LayoutSession| {
        let gen = job.tree().natural_gen().unwrap();
        [4, 5].map(|slot| job.arena().natural_flag(outer, gen, slot))
    };
    given(&mut job, root, root, 0, 300.);
    assert_eq!(known(&job), [None, None]);
    job.settle();
    assert_eq!(known(&job), [None, Some(false)]);
}

/// Checks that a turn that gives the box at `node` of the page another size takes the kept answer.
/// A wrong one has it lay the column out twice; a development build searches again and refuses it.
fn takes_the_kept_answer(node: usize, axis: usize, size: f32) {
    let work = |wrong: bool| {
        let (mut job, keys) = page_with_a_percentage();
        let [root, outer, _] = keys;
        given(&mut job, root, root, 0, 300.);
        job.settle();
        if wrong {
            let gen = job.tree().natural_gen().unwrap();
            job.arena().set_natural_flag(outer, gen, 5, true);
        }
        given(&mut job, root, keys[node], axis, size)
    };
    assert!(work(true) > work(false));
}

#[test]
#[cfg_attr(debug_assertions, should_panic(expected = "the answer kept of"))]
fn a_resize_takes_what_is_known_of_heights() {
    takes_the_kept_answer(0, 0, 310.);
}

#[test]
#[cfg_attr(debug_assertions, should_panic(expected = "the answer kept of"))]
fn an_edit_takes_what_is_known_of_heights() {
    takes_the_kept_answer(2, 1, 18.);
}

/// The only item of a column as tall as its content has that height at `100%` too, so the
/// column is not laid out again once its height is given.
#[test]
fn an_only_item_of_full_height_leaves_its_column_as_it_is() {
    use LengthValue::{Auto, Percent, Px};
    let cost = |height, change: fn(&mut [BoxStyle; 2])| {
        let mut styles = [
            rigid(FlexDirection::Column),
            BoxStyle {
                size: [Auto, height],
                box_sizing: BoxSizing::BorderBox,
                ..rigid(FlexDirection::Column)
            },
        ];
        change(&mut styles);
        let [column, full] = &styles;
        let root_style = BoxStyle {
            size: [300., 400.].map(Px),
            ..plain(FlexDirection::Column)
        };
        check(|| {
            let (mut tree, root) = flat(root_style.clone(), &[]);
            let column = tree.insert(Some(root), column.clone());
            let full = tree.insert(Some(column), full.clone());
            tree.insert(Some(full), sized([40., 16.].map(Px)));
            tree.insert(Some(full), rigid(FlexDirection::Column));
            (tree, root)
        })
        .0
    };
    let same: [fn(&mut [BoxStyle; 2]); 3] = [
        |_| {},
        |[_, full]| full.padding = [Px(3.); 4],
        |[column, _]| column.padding = [Px(3.); 4],
    ];
    for change in same {
        assert_eq!(cost(Percent(1.), change), cost(Auto, change));
    }
    let taller: [fn(&mut [BoxStyle; 2]); 4] = [
        |[column, _]| column.min_size[1] = Px(50.),
        |[_, full]| full.margin[0] = Px(5.),
        |[_, full]| {
            full.padding = [Px(3.); 4];
            full.box_sizing = BoxSizing::ContentBox;
        },
        |[_, full]| full.size[1] = Percent(0.5),
    ];
    for change in taller {
        assert!(cost(Percent(1.), change) > cost(Auto, |_| {}));
    }
}

/// A column that grows in its own column is taller than its content, and an item at `100%` is
/// as tall as the column.
#[test]
fn an_item_of_full_height_fills_a_column_that_grew() {
    use LengthValue::{Percent, Px};
    let min = |outer: &mut BoxStyle, _: &mut BoxStyle| outer.min_size[1] = Px(50.);
    let margin = |_: &mut BoxStyle, column: &mut BoxStyle| column.margin[0] = Px(-20.);
    let changes: [fn(&mut BoxStyle, &mut BoxStyle); 2] = [min, margin];
    for change in changes {
        let mut outer = rigid(FlexDirection::Column);
        let mut column = BoxStyle {
            flex_grow: 1.,
            ..rigid(FlexDirection::Column)
        };
        change(&mut outer, &mut column);
        check(|| {
            let root_style = BoxStyle {
                size: [300., 400.].map(Px),
                ..plain(FlexDirection::Column)
            };
            let (mut tree, root) = flat(root_style, &[]);
            let outer = tree.insert(Some(root), outer.clone());
            let column = tree.insert(Some(outer), column.clone());
            let full = BoxStyle {
                size: [LengthValue::Auto, Percent(1.)],
                ..rigid(FlexDirection::Column)
            };
            let full = tree.insert(Some(column), full);
            tree.insert(Some(full), sized([40., 16.].map(Px)));
            (tree, root)
        });
    }
}

/// The box lays out its item, then declines at its absolute child, whose width a wrapping
/// column sets. The general solver finds the item's layout and does not repeat it.
#[test]
fn a_box_that_declines_at_its_absolute_child_keeps_the_layouts_of_its_items() {
    let charges = |depth, wrap| {
        let (charges, _) = check(|| {
            let (mut tree, root) = nest((0..depth).map(|_| (plain(FlexDirection::Column), false)));
            let absolute = BoxStyle {
                position: Position::Absolute,
                ..plain(FlexDirection::Column)
            };
            let mut positioned = tree.style(root).clone();
            positioned.position = Position::Relative;
            tree.set_style(root, positioned);
            let absolute = tree.insert(Some(root), absolute);
            let wrapping = BoxStyle {
                flex_wrap: wrap,
                ..plain(FlexDirection::Column)
            };
            let wrapping = tree.insert(Some(absolute), wrapping);
            tree.insert(Some(wrapping), sized([LengthValue::Px(20.); 2]));
            (tree, root)
        });
        charges
    };
    let inside = |wrap| charges(16, wrap) - charges(4, wrap);
    assert_eq!(inside(FlexWrap::Wrap), inside(FlexWrap::Nowrap));
}

/// The general solver takes no step for an item whose ratio agrees with its two sizes.
#[test]
fn a_ratio_that_both_sizes_agree_with_declines_nothing() {
    for direction in [FlexDirection::Row, FlexDirection::Column] {
        let build = || {
            let narrow = BoxStyle {
                size: [LengthValue::Px(50.); 2],
                ..plain(direction)
            };
            let square = BoxStyle {
                size: [LengthValue::Px(40.); 2],
                min_size: [LengthValue::Auto; 2],
                flex_shrink: 1.,
                aspect_ratio: Some(AspectRatio::new(1., 1.)),
                ..plain(direction)
            };
            let (mut tree, root) = flat(narrow, &[]);
            for _ in 0..2 {
                let square = tree.insert(Some(root), square.clone());
                tree.insert(Some(square), sized([LengthValue::Px(20.); 2]));
            }
            (tree, root)
        };
        let (_, steps) = check(build);
        assert_eq!(steps, 0, "{direction:?}");
    }
}

/// The general solver takes no step for an item of `max-content` or `fit-content`, which
/// scrolls where it is wider than the container, in the first layout and in a resize.
#[test]
fn a_width_that_fits_the_content_declines_nothing() {
    use LengthValue::{Auto, Keyword, Percent};
    for direction in [FlexDirection::Row, FlexDirection::Column] {
        for keyword in [SizeKeyword::MaxContent, SizeKeyword::FitContent] {
            let build = || {
                let mut fitted = BoxStyle {
                    size: [Keyword(keyword), Auto],
                    max_size: [Percent(100.), Auto],
                    overflow: [Overflow::Auto; 2],
                    ..plain(FlexDirection::Row)
                };
                fitted.margin[3] = Auto;
                let page = BoxStyle {
                    size: [LengthValue::Px(100.), Auto],
                    ..plain(FlexDirection::Column)
                };
                let (mut tree, root) = flat(page, &[]);
                let outer = tree.insert(Some(root), plain(direction));
                let fitted = tree.insert(Some(outer), fitted);
                for _ in 0..3 {
                    tree.insert(Some(fitted), item(60.));
                }
                tree.insert(Some(outer), item(30.));
                (tree, root)
            };
            check(build);
            let (tree, root) = build();
            let works = works(tree, root, &[300., 120., 500.]);
            let steps: Vec<_> = works.iter().map(|work| work.1).collect();
            assert_eq!(steps, [0; 4], "{direction:?} {keyword:?}");
        }
    }
}
