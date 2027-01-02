//! Grids asked for the width of their content, whose columns share it or are as wide as their own.
use super::*;
use std::cell::RefCell;

/// A grid in a column of this width that aligns it in the middle, with a text, a box of 50px and a
/// text whose minimum is zero.
fn page(tracks: &[GridTrackSize], width: f32) -> Node {
    let mut around = style(Display::Flex);
    around.flex_direction = FlexDirection::Column;
    around.align_items = AlignItems::Center;
    around.size[0] = px(width);
    let mut grid = style(Display::Grid);
    grid.grid.columns = tracks.to_vec();
    grid.gap[0] = px(10.);
    let mut wide = style(Display::Block);
    wide.size = [px(50.), px(10.)];
    let mut shrinks = style(Display::Block);
    shrinks.min_size[0] = px(0.);
    let items = vec![
        text(style(Display::Block)),
        node(wide, vec![]),
        text(shrinks),
    ];
    node(around, vec![node(grid, items)])
}

fn fr(factor: f32) -> GridTrackSize {
    GridTrackSize::Fr(factor)
}

fn between(least: GridTrackSize, most: GridTrackSize) -> GridTrackSize {
    GridTrackSize::MinMax(Box::new((least, most)))
}

/// The widths of the grid in Chromium and Firefox, in 10, 100, 320 and 2000px. The widest share of
/// a flexible column sizes all of them (CSS Grid 2 §12.7.1), and none in the least width.
#[test]
fn flexible_and_min_content_columns_give_a_grid_its_content_width() {
    let length = |width| GridTrackSize::Length(px(width));
    let from_zero = |factor| between(length(0.), fr(factor));
    let least = || GridTrackSize::MinContent;
    let most = || GridTrackSize::MaxContent;
    let auto = || GridTrackSize::Auto;
    for (tracks, widths) in [
        (vec![from_zero(1.)], [10., 100., 200., 200.]),
        (vec![fr(1.)], [50., 100., 200., 200.]),
        (vec![fr(2.)], [50., 100., 200., 200.]),
        (vec![length(20.), from_zero(1.)], [30., 80., 80., 80.]),
        (vec![from_zero(1.), from_zero(1.)], [10., 100., 320., 410.]),
        (vec![fr(1.), fr(1.)], [100., 100., 320., 410.]),
        (vec![from_zero(1.), from_zero(2.)], [10., 100., 320., 610.]),
        (vec![fr(2.), fr(1.)], [100., 100., 310., 310.]),
        (vec![fr(1.), auto()], [100., 100., 260., 260.]),
        (vec![from_zero(1.), auto()], [60., 100., 260., 260.]),
        (vec![least()], [50.; 4]),
        (vec![least(), fr(1.)], [100.; 4]),
        (vec![least(), from_zero(1.)], [50., 100., 100., 100.]),
        (vec![fr(1.), least()], [100., 100., 260., 260.]),
        (vec![length(20.), least()], [80.; 4]),
        (vec![between(length(0.), least())], [10., 50., 50., 50.]),
        (
            vec![between(least(), fr(1.)), fr(1.)],
            [100., 100., 320., 410.],
        ),
        (
            vec![between(length(10.), fr(1.)), fr(3.)],
            [70., 100., 320., 810.],
        ),
        (vec![fr(1.5), fr(1.), fr(1.)], [110., 110., 320., 720.]),
        (vec![between(most(), fr(1.))], [200.; 4]),
        (vec![between(most(), least())], [200.; 4]),
        (
            vec![between(most(), fr(1.)), fr(1.)],
            [260., 260., 320., 410.],
        ),
        (
            vec![between(length(100.), fr(1.)), from_zero(1.)],
            [110., 110., 320., 410.],
        ),
    ] {
        for (width, expected) in [10., 100., 320., 2000.].into_iter().zip(widths) {
            let page = page(&tracks, width);
            for layout in [
                solve(&page, u32::MAX),
                solve(&page, 1),
                solve_in_turn(&page),
            ] {
                assert_eq!(boxes(&layout)[1][2], expected, "{tracks:?} in {width}");
            }
        }
    }
}

/// Asking such a grid takes as little work as asking one with an automatic column.
#[test]
fn a_grid_with_a_flexible_column_is_asked_without_a_layout() {
    let work = |track| solve_and_charge(&page(&[track], 2000.), u32::MAX).1;
    let automatic = work(GridTrackSize::Auto);
    assert_eq!(work(fr(1.)), automatic);
    assert_eq!(
        work(between(GridTrackSize::Length(px(0.)), fr(1.))),
        automatic
    );
}

/// In a page narrower than its content, a grid is asked for its widths twice: for the greater one,
/// of which a flex container among the items leaves out the least, and then for both. It keeps
/// them, so that a block around it asks its items no more than that. Where every column starts at
/// a length it knows the least width at once, and asks them once, as in a wide page.
#[test]
fn a_grid_asks_its_items_no_more_than_needed() {
    let work = |tracks: &[GridTrackSize], rows: usize, width, in_block| {
        let row = |_| {
            let mut items = page(tracks, width).2.remove(0).2;
            let words = node(style(Display::Flex), vec![items.remove(0)]);
            [words, items.remove(0)]
        };
        let mut page = page(tracks, width);
        page.2[0].2 = (0..rows).flat_map(row).collect();
        if in_block {
            // Only a flex container inside another asks it both questions.
            let block = node(style(Display::Block), page.2);
            page.2 = vec![node(page.0.clone(), vec![block])];
            page.2[0].0.size[0] = LengthValue::Auto;
        }
        let whole = boxes(&solve(&page, u32::MAX));
        assert_eq!(whole, boxes(&solve(&page, 1)), "{tracks:?}");
        solve_and_charge(&page, u32::MAX).1
    };
    let from_zero = || between(GridTrackSize::Length(px(0.)), fr(1.));
    for tracks in [
        [from_zero(), from_zero()],
        [from_zero(), fr(1.)],
        [fr(1.), from_zero()],
        [fr(1.), fr(1.)],
    ] {
        let of_items = |width, in_block| {
            work(&tracks, 20, width, in_block) - work(&tracks, 2, width, in_block)
        };
        let narrow = of_items(60., false);
        assert!(of_items(60., true) <= narrow, "{tracks:?}");
        if tracks == [from_zero(), from_zero()] {
            // The content of an item that does not fit is asked once more, for its least width.
            let wide = of_items(2000., false);
            assert!(wide <= narrow && narrow * 2 < wide * 3, "{narrow} {wide}");
        }
    }
}

thread_local! {
    /// What [`Asks`] still asks, and the answers it had.
    static ASKED: RefCell<(Vec<IntrinsicInput>, Vec<MinMaxSizes>)> = RefCell::default();
}

/// Asks its only child the questions of [`ASKED`], in place of a flex container.
struct Asks;
impl SolverFrame for Asks {
    fn step(&mut self, ctx: &mut StepContext<'_>, _: &mut Budget) -> FrameStep {
        ASKED.with_borrow_mut(|(questions, answers)| {
            if let Some(answer) = ctx.child.take() {
                let Ok(FrameAnswer::Intrinsic(widths)) = answer else {
                    panic!("{answer:?}")
                };
                answers.push(widths);
            }
            if questions.is_empty() {
                let done = Fragment {
                    node: ctx.node,
                    key: ctx.key.unwrap(),
                    ..Default::default()
                };
                return FrameStep::Finish(FrameAnswer::Layout(ctx.arena.insert(done)));
            }
            FrameStep::Ask(Question {
                node: ctx.tree.children(ctx.node)[0],
                solver: Solver::Grid,
                kind: QuestionKind::Intrinsic(questions.remove(0)),
            })
        })
    }
}

/// The widths that a grid keeps do not answer a question that leaves out its own width or its
/// limits, or that has another width for a percentage in it.
#[test]
fn a_grid_does_not_answer_with_widths_kept_for_another_question() {
    let plain = || IntrinsicInput::new(HeightKnown::First);
    let within = |width| IntrinsicInput {
        percent_basis: [Some(units(width)), None],
        ..plain()
    };
    let without_width = IntrinsicInput {
        ignore_preferred_inline_size: true,
        ..plain()
    };
    let without_limits = IntrinsicInput {
        ignore_inline_bounds: true,
        ..plain()
    };
    let cases: [(fn(&mut BoxStyle), _); 3] = [
        (|s| s.size[0] = px(150.), [plain(), without_width]),
        (|s| s.max_size[0] = px(20.), [plain(), without_limits]),
        (
            |s| s.padding[1] = LengthValue::Percent(0.1),
            [within(100), within(300)],
        ),
    ];
    for (own, [one, other]) in cases {
        let answers = |questions: &[IntrinsicInput]| {
            let mut page = page(&[fr(1.), fr(1.)], 60.);
            own(&mut page.2[0].0);
            let mut tree = SimpleTree::default();
            let root = insert(&mut tree, None, &page);
            ASKED.set((questions.to_vec(), vec![]));
            let mut registry = registry();
            registry.flex = |_, _| Ok(Box::new(Asks));
            let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
            job.start(root, viewport(), Solver::Flex).unwrap();
            let done = job.step(&mut Budget::new(u32::MAX));
            assert!(matches!(done, Poll::Done(_)));
            ASKED.take().1
        };
        let [one_alone, other_alone] = [&one, &other].map(|q| answers(&[*q])[0]);
        assert_ne!(one_alone, other_alone);
        assert_eq!(answers(&[one, other]), [one_alone, other_alone]);
        assert_eq!(answers(&[other, one]), [other_alone, one_alone]);
    }
}

/// A share of the width in binary32 can come out one unit below the item that asked for it. The
/// column of an item with a width of its own then keeps its minimum.
#[test]
fn a_share_that_rounds_below_its_item_keeps_that_width() {
    for (factor, given) in [1.1, 1.3, 7.].map(|f| [(f, false), (f, true)]).concat() {
        for width in 0..64 {
            let mut item = style(Display::Block);
            let width = px(width as f32 + 1. / 64.);
            if given {
                item.size[0] = width;
            } else {
                item.padding[3] = width;
            }
            let item = node(item, vec![text(style(Display::Block))]);
            let mut page = page(&[fr(factor)], 2000.);
            page.2[0].2 = vec![item];
            let whole = boxes(&solve(&page, u32::MAX));
            let general = boxes(&solve(&page, 1));
            assert_eq!(whole, general, "{factor}fr, {width:?}");
        }
    }
}

/// The general solver sizes equal columns without an item by their sum, the fast path one by one.
#[test]
fn equal_columns_beside_an_item_share_alike_in_both_solvers() {
    for [wide, equal] in [[1.5, 1.], [3., 1.], [1.3, 1.], [1., 1.3], [1.1, 2.2]] {
        for units in 1..200 {
            let mut item = style(Display::Block);
            item.size[0] = px(units as f32 / 64.);
            let mut page = page(&[fr(wide), fr(equal), fr(equal), fr(equal)], 2000.);
            page.2[0].2 = vec![node(item, vec![])];
            let whole = boxes(&solve(&page, u32::MAX));
            let general = boxes(&solve(&page, 1));
            assert_eq!(whole, general, "{wide}fr, {equal}fr, {units}/64px");
        }
    }
}

/// So many equal shares lose no unit, whether they are added up one by one or together.
#[test]
fn many_equal_columns_are_as_wide_as_the_item_makes_them() {
    let mut item = style(Display::Block);
    item.size[0] = px(975. / 64.);
    item.grid_item.placement[0] = [GridLine::Line(8), GridLine::Auto];
    let mut page = page(&vec![fr(1.3); 31], 2000.);
    page.2[0].2 = vec![node(item, vec![])];
    for steps in [1, u32::MAX] {
        let boxes = boxes(&solve(&page, steps));
        assert_eq!(boxes[1][2], 300. + 31. * 975. / 64., "{steps}");
    }
}

/// Items go into the columns by `order`, and each column is as wide as the items that it then has.
/// That costs about as much as the same items in that order in the document. The boxes are
/// Chromium's and Firefox's.
#[test]
fn an_order_decides_which_items_size_a_column() {
    let item = |order, width, start, span| {
        let mut s = style(Display::Block);
        s.order = order;
        s.grid_item.placement[0] = [start, span];
        let mut content = style(Display::Block);
        content.size = [px(width), px(10.)];
        node(s, vec![node(content, vec![])])
    };
    let auto = GridLine::Auto;
    let page = |items: Vec<Node>| {
        let mut fitting = style(Display::Block);
        (fitting.margin[1], fitting.margin[3]) = (LengthValue::Auto, LengthValue::Auto);
        let mut grid = style(Display::Grid);
        grid.grid.columns = vec![GridTrackSize::Auto; 2];
        let mut around = style(Display::Flex);
        around.flex_direction = FlexDirection::Column;
        node(around, vec![node(fitting, vec![node(grid, items)])])
    };
    // The items in the order of the document, and the places they take by `order`.
    type Item = (i32, f32, GridLine, GridLine);
    let check =
        |items: [Item; 4], places: [usize; 4], width: f32, height: f32, at: [[f32; 3]; 4]| {
            let ordered = page(items.map(|(o, w, a, b)| item(o, w, a, b)).into());
            let sorted = places.map(|i| items[i]);
            let sorted = page(sorted.map(|(_, w, a, b)| item(0, w, a, b)).into());
            let mut boxes = vec![[0., 0., 320., height]];
            boxes.push([(320. - width) / 2., 0., width, height]);
            boxes.push([0., 0., width, height]);
            for i in places {
                let [x, y, column] = at[i];
                boxes.extend([[x, y, column, 10.], [0., 0., items[i].1, 10.]]);
            }
            let work = [&ordered, &sorted].map(|page| solve_and_charge(page, u32::MAX).1);
            assert_boxes(ordered, &boxes);
            assert_boxes(sorted, &boxes);
            assert!(work[0] <= work[1] + work[1] / 10, "{work:?}");
        };
    let swapped = [
        [30., 10., 90.],
        [30., 0., 90.],
        [0., 10., 30.],
        [0., 0., 30.],
    ];
    for start in [auto, GridLine::Line(2)] {
        let items = [
            (2, 90., auto, auto),
            (1, 50., start, auto),
            (1, 20., auto, auto),
            (-1, 30., auto, auto),
        ];
        check(items, [3, 1, 2, 0], 120., 20., swapped);
    }
    let over_both = [
        (1, 20., auto, auto),
        (0, 50., auto, auto),
        (-1, 200., auto, GridLine::Span(2)),
        (0, 30., auto, auto),
    ];
    let at = [
        [0., 20., 110.],
        [0., 10., 110.],
        [0., 0., 200.],
        [110., 10., 90.],
    ];
    check(over_both, [2, 1, 3, 0], 200., 30., at);
}

/// A card as wide as the exact share of its column. Where the column was rounded up, it holds the
/// column if its share is less in binary32. The other column then gets its factor of what is left,
/// as the factor is below 1 (CSS Grid 2 §12.7.1). Widths in 1/64 px, as in Chromium. Those of
/// Firefox differ by up to 1.1/64 px.
#[test]
fn a_card_of_the_exact_share_can_hold_its_column() {
    for (width, factors, [column, card], expected) in [
        (209, [0.7, 1.2], [1, 8447], [4927, 8449]),
        (209, [0.7, 1.2], [1, 8448], [3449, 8448]),
        (209, [0.7, 1.2], [1, 8449], [3448, 8449]),
        (209, [1.2, 0.7], [0, 8447], [8448, 4927]),
        (209, [1.2, 0.7], [0, 8448], [8448, 3449]),
        (170, [0.7, 1.], [1, 6400], [4480, 6400]),
        (170, [0.7, 1.], [1, 6401], [3135, 6401]),
        (300, [0.5, 1.], [1, 12800], [6400, 12800]),
    ] {
        let mut grid = style(Display::Grid);
        grid.size[0] = px(width as f32);
        grid.grid.columns = factors.map(fr).to_vec();
        let mut wide = style(Display::Block);
        wide.size = [px(card as f32 / 64.), px(4.)];
        let mut items = [vec![], vec![]].map(|inside| node(style(Display::Block), inside));
        items[column].2.push(node(wide, vec![]));
        let page = node(grid, items.into());
        for (path, layout) in [
            ("cold", solve(&page, u32::MAX)),
            ("general", solve(&page, 1)),
            ("turn", solve_in_turn(&page)),
        ] {
            let boxes = boxes(&layout);
            let widths = [1, 3 - column].map(|at| (boxes[at][2] * 64.) as i32);
            assert_eq!(
                widths, expected,
                "{path}: {factors:?} in {width} px, {card}"
            );
        }
    }
}

/// Three columns of `1.1fr`, each of a share of 5037/64 px. In binary32 it is less, so a square as
/// wide as its column holds that, and the first column loses 1/64 px. As in Chromium.
#[test]
fn a_square_of_the_exact_share_holds_its_column() {
    let share = 5037. / 64.;
    let mut grid = style(Display::Grid);
    grid.size[0] = px(3. * share);
    grid.grid.columns = vec![fr(1.1); 3];
    let mut low = style(Display::Block);
    low.size[1] = px(12.);
    let mut square = style(Display::Block);
    square.size[0] = LengthValue::Percent(1.);
    square.aspect_ratio = Some(AspectRatio::new(1., 1.));
    let first = share - 1. / 64.;
    assert_boxes(
        node(grid, vec![node(low, vec![]), node(square, vec![])]),
        &[
            [0., 0., 3. * share, share],
            [0., 0., first, 12.],
            [first, 0., share, share],
        ],
    );
}
