use super::*;

/// The list is as tall as its rows, in a box that scrolls them from the bottom.
fn list_in_a_port(rows: usize) -> Node {
    let row = || {
        let mut line = flex(FlexDirection::Row);
        line.align_items = AlignItems::FlexStart;
        let growing = BoxStyle {
            flex_grow: 1.,
            flex_basis: LengthValue::Percent(0.),
            min_size: [px(0.), LengthValue::Auto],
            ..flex(FlexDirection::Row)
        };
        node(
            line,
            vec![node(growing, vec![text(style(Display::Block), 9)])],
        )
    };
    let list = node(
        flex(FlexDirection::Column),
        (0..rows).map(|_| row()).collect(),
    );
    let page = BoxStyle {
        flex_shrink: 0.,
        min_size: [LengthValue::Auto, LengthValue::Percent(1.)],
        ..flex(FlexDirection::Column)
    };
    let port = BoxStyle {
        flex_grow: 1.,
        flex_basis: LengthValue::Percent(0.),
        min_size: [LengthValue::Auto, px(0.)],
        overflow: [Overflow::Auto; 2],
        ..flex(FlexDirection::ColumnReverse)
    };
    let root = BoxStyle {
        size: [px(300.), px(400.)],
        ..flex(FlexDirection::Column)
    };
    node(root, vec![node(port, vec![node(page, vec![list])])])
}

/// A row that grows has the list measured, then laid out. The records of the other rows
/// still make each a boundary.
#[test]
fn a_contained_edit_after_one_that_grew_a_row_costs_the_same_in_a_longer_list() {
    let words = |row: usize, words| Edit::Text(6 + 3 * row, words);
    let edits = [
        words(1, 60),
        words(2, 60),
        words(3, 8),
        words(4, 60),
        words(5, 8),
        words(6, 8),
    ];
    let contained = |rows| {
        let work = assert_fresh(list_in_a_port(rows), &edits);
        work.map(|charges| [charges[3], charges[5], charges[6]])
    };
    assert_eq!(contained(10), contained(60));
}

/// The list holds a boundary that was laid out since, and a row grows. Only that row is laid
/// out again.
#[test]
fn a_row_that_grows_after_a_contained_edit_does_not_lay_out_the_others() {
    let words = |row: usize, words| Edit::Text(6 + 3 * row, words);
    let edits = [
        words(1, 60),
        words(2, 60),
        words(3, 60),
        words(4, 8),
        words(5, 60),
    ];
    let [work, _] = assert_fresh(list_in_a_port(60), &edits);
    assert!(work[1..].iter().all(|w| w * 4 < work[0]), "{work:?}");
}

/// A row of a column that grows or shrinks, alone or with another far from it, has the boxes
/// of a fresh layout. The others are not laid out again for one row.
#[test]
fn a_row_of_a_long_column_that_changes_its_height_leaves_the_others() {
    for boxed in [0, 1] {
        let edited = |rows: usize| {
            let row = || match boxed {
                0 => text(style(Display::Block), 9),
                _ => node(
                    flex(FlexDirection::Row),
                    vec![text(style(Display::Block), 9)],
                ),
            };
            let column = flex(FlexDirection::Column);
            let list = node(column, (0..rows).map(|_| row()).collect());
            let page = node(style(Display::Block), vec![list]);
            let root = node(style(Display::Block), vec![page]);
            let words = |row: usize, words| Edit::Text(3 + row * (1 + boxed) + boxed, words);
            let last = rows - 1;
            let edits = [
                words(last, 60),
                words(last, 9),
                Edit::AtOnce(vec![words(0, 60), words(last, 30)]),
                words(rows / 2, 60),
            ];
            let [work, _] = assert_fresh(root, &edits);
            [work[1], work[2]]
        };
        assert_eq!(edited(16), edited(80), "{boxed}");
    }
}

/// The absolute child keeps its place, as in a fresh layout, when an item before it grows.
#[test]
fn an_absolute_child_at_the_end_of_a_long_list_does_not_move_with_the_items() {
    let wrapping = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..flex(FlexDirection::Row)
    };
    let lists = [
        flex(FlexDirection::Column),
        wrapping,
        style(Display::Block),
        grid(Display::Grid, 1),
        grid(Display::GridLanes, 1),
    ];
    for list in lists {
        let list = BoxStyle {
            position: Position::Relative,
            ..list
        };
        let badge = BoxStyle {
            position: Position::Absolute,
            inset: [px(7.), LengthValue::Auto, LengthValue::Auto, px(3.)],
            ..sized(px(10.), px(10.))
        };
        let content = |height| sized(LengthValue::Auto, px(height));
        let item = || {
            node(
                sized(px(40.), LengthValue::Auto),
                vec![node(content(10.), vec![])],
            )
        };
        let mut children: Vec<_> = (0..15).map(|_| item()).collect();
        children.push(node(badge, vec![]));
        assert_fresh(node(list, children), &[Edit::Style(2, content(30.))]);
    }
}

/// An item of a width around a box of a height.
fn item(width: f32, height: f32) -> Node {
    node(
        sized(px(width), LengthValue::Auto),
        vec![node(sized(LengthValue::Auto, px(height)), vec![])],
    )
}

/// These items, then others of 20 by 10 to 16 in all.
fn wrapping_row(mut items: Vec<Node>) -> Node {
    let row = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..flex(FlexDirection::Row)
    };
    while items.len() < 16 {
        items.push(item(20., 10.));
    }
    node(row, items)
}

/// The item grew to 20, and is 10 wide without that, as in Chromium and Firefox.
#[test]
fn an_item_of_a_long_wrapping_row_that_no_longer_grows_gets_its_own_width() {
    let mut grown = item(10., 10.);
    let narrow = grown.0.clone();
    grown.0.flex_grow = 1.;
    assert_fresh(wrapping_row(vec![grown]), &[Edit::Style(1, narrow)]);
}

/// The item is 40 wide, as its content, then 30, as its basis, as in Chromium and Firefox.
#[test]
fn an_item_of_a_long_wrapping_row_returns_to_its_basis_when_its_content_gets_narrower() {
    let mut first = item(0., 0.);
    (first.0.size[0], first.0.flex_basis) = (LengthValue::Auto, px(30.));
    first.2[0].0 = sized(px(40.), px(10.));
    assert_fresh(
        wrapping_row(vec![first]),
        &[Edit::Style(2, sized(px(20.), px(10.)))],
    );
}

/// All items get 30 tall, as in Chromium and Firefox. The item without a width starts where the
/// next one does.
#[test]
fn an_item_without_a_width_is_on_the_line_of_the_items_around_it() {
    let items = vec![item(20., 10.), item(0., 10.), item(20., 10.)];
    assert_fresh(
        wrapping_row(items),
        &[Edit::Style(6, sized(LengthValue::Auto, px(30.)))],
    );
}

/// The line gets as tall as the content, 40, and the percentage is 20 of it, as in Chromium and
/// Firefox.
#[test]
fn a_percentage_reads_the_height_of_an_item_that_gives_its_line_one() {
    let mut first = item(20., 0.);
    let half = sized(LengthValue::Auto, LengthValue::Percent(0.5));
    let content = |height| sized(LengthValue::Auto, px(height));
    first.2 = vec![node(half, vec![node(content(10.), vec![])])];
    assert_fresh(wrapping_row(vec![first]), &[Edit::Style(3, content(40.))]);
}

/// The second item moves from 5 to -5, as in Chromium and Firefox, above the top of the list.
#[test]
fn an_item_that_moves_above_a_long_list_overflows_it() {
    let row = |s| node(s, vec![node(sized(LengthValue::Auto, px(20.)), vec![])]);
    let block = || style(Display::Block);
    let mut raised = block();
    raised.margin[0] = px(-15.);
    let items = [block(), raised].into_iter();
    let items = items.chain((0..14).map(|_| block())).map(row).collect();
    // The first edit records the layout that the second one can keep.
    let height = |at, height| Edit::Style(at, sized(LengthValue::Auto, px(height)));
    assert_fresh(
        node(flex(FlexDirection::Column), items),
        &[height(2, 21.), height(2, 10.)],
    );
}

/// Two items of a long column change in one turn, and one grows by what the other shrinks. The
/// column keeps its height, and an item between them still moves out of it with its content.
#[test]
fn an_item_moves_out_of_a_long_column_whose_height_stays() {
    let of = |height| sized(LengthValue::Auto, px(height));
    let row = |height| node(style(Display::Block), vec![node(of(height), vec![])]);
    let around = |below| {
        let content = node(of(0.), vec![node(of(below), vec![])]);
        node(style(Display::Block), vec![node(of(20.), vec![]), content])
    };
    let mut raised = row(20.);
    raised.0.margin[0] = px(-15.);
    let small = || (0..16).map(|_| row(1.));
    let start = |items: Vec<Node>| items.into_iter().chain(small()).collect();
    let end = |items: Vec<Node>| small().chain(items).collect();
    // The box with a height in each of the two items, and the first height before and after.
    let cases: [(&str, Vec<Node>, [usize; 2], [f32; 2]); 3] = [
        (
            "below, an item that stays",
            end(vec![row(20.), around(30.), row(40.)]),
            [35, 41],
            [20., 60.],
        ),
        (
            "below, the item that grows",
            end(vec![around(30.), row(40.)]),
            [35, 39],
            [20., 60.],
        ),
        (
            "above, an item that stays",
            start(vec![row(20.), raised, row(40.)]),
            [3, 7],
            [20., 5.],
        ),
    ];
    for (name, items, [first, second], [from, to]) in cases {
        let turn = |change| {
            Edit::AtOnce(vec![
                Edit::Style(first, of(from + change)),
                Edit::Style(second, of(40. - change)),
            ])
        };
        println!("{name}");
        let list = node(flex(FlexDirection::Column), items);
        // The first turn records the layout that the second one can keep.
        assert_fresh(
            node(style(Display::Block), vec![list]),
            &[turn(1.), turn(to - from)],
        );
    }
}

/// A size from its content as its basis takes the place of an item's own (CSS Flexbox 1 §7.2.3).
#[test]
fn an_item_of_a_long_list_with_a_basis_from_its_content_follows_it() {
    let words = |n| text(style(Display::Block), n);
    let mut column = flex(FlexDirection::Column);
    column.size[1] = px(5000.);
    let mut rows = flex(FlexDirection::Row);
    rows.flex_wrap = FlexWrap::Wrap;
    for (axis, list) in [(1, column), (0, rows)] {
        for keyword in [
            IntrinsicSizeKeyword::MinContent,
            IntrinsicSizeKeyword::MaxContent,
            IntrinsicSizeKeyword::FitContent,
        ] {
            let mut first = style(Display::Block);
            first.size[axis] = px(100.);
            first.flex_item_keywords.set_basis(Some(keyword));
            let row = || node(sized(px(200.), LengthValue::Auto), vec![words(1)]);
            // 0 page > { 1 box, 2 list > { 3 first > 4 text, 5 row > 6 text, ... } }
            let mut items = vec![node(first, vec![words(1)])];
            items.extend((0..15).map(|_| row()));
            let above = |height| BoxStyle {
                min_size: [LengthValue::Auto, px(height)],
                ..style(Display::Block)
            };
            let list = node(list.clone(), items);
            let page = node(style(Display::Block), vec![node(above(10.), vec![]), list]);
            // An edit in one item lays out a wrapping row again only with a new style in the page.
            let with_style = |height, words| {
                Edit::AtOnce(vec![Edit::Style(1, above(height)), Edit::Text(4, words)])
            };
            println!("axis {axis}, {keyword:?}");
            assert_fresh(page, &[with_style(20., 60), with_style(10., 1)]);
        }
    }
}

/// A box that holds this many words, one on a line where it is 40 wide, and `below` them.
fn words(s: BoxStyle, words: i32, below: Vec<Node>) -> Node {
    let first = text(style(Display::Block), words);
    node(s, core::iter::once(first).chain(below).collect())
}

/// Twenty items beside a text. The text of item `i` is box `3 + 2 * i`.
fn in_a_column(column: BoxStyle, align: AlignItems, item: impl Fn(usize) -> Node) -> Node {
    let row = BoxStyle {
        align_items: align,
        ..flex(FlexDirection::Row)
    };
    let column = node(column, (0..20).map(item).collect());
    node(row, vec![column, text(style(Display::Block), 1)])
}

fn narrow() -> BoxStyle {
    BoxStyle {
        flex_shrink: 0.,
        ..sized(px(40.), LengthValue::Auto)
    }
}

/// A line holds six items of four words.
fn column(flex_wrap: FlexWrap) -> BoxStyle {
    BoxStyle {
        flex_wrap,
        flex_shrink: 0.,
        size: [px(200.), px(400.)],
        ..flex(FlexDirection::Column)
    }
}

#[test]
fn one_item_of_a_long_column_of_given_height_is_laid_out_alone() {
    for wrap in [FlexWrap::Nowrap, FlexWrap::Wrap] {
        for align in [AlignItems::Baseline, AlignItems::LastBaseline] {
            for at in [0, 7, 19] {
                // No item changes its line.
                let edits = [5, 3, 4].map(|n| Edit::Text(3 + 2 * at, n));
                let list = in_a_column(column(wrap), align, |_| words(narrow(), 4, vec![]));
                let [work, _] = assert_fresh(list, &edits);
                assert!(work[1..].iter().all(|w| w * 3 < work[0]), "{at} {work:?}");
            }
        }
    }
}

#[test]
fn an_edit_in_a_long_column_moves_every_item_it_makes_room_for() {
    // Item 6, alone or like all others, has this style. The item `at` has `from` words, as they
    // all do, and then each number of `to`.
    let change = |column: &BoxStyle, s: BoxStyle, at: usize, from: i32, to: &[i32]| {
        let edits: Vec<_> = to.iter().map(|&n| Edit::Text(3 + 2 * at, n)).collect();
        for other in [narrow(), s.clone()] {
            let items = |i| words(if i == 6 { &s } else { &other }.clone(), from, vec![]);
            assert_fresh(
                in_a_column(column.clone(), AlignItems::Stretch, items),
                &edits,
            );
        }
    };
    let [straight, wrapping] = [FlexWrap::Nowrap, FlexWrap::Wrap].map(column);
    // An item leaves its line and comes back, and the first of a line joins the one before.
    change(&wrapping, narrow(), 2, 4, &[6, 4, 1, 4]);
    change(&wrapping, narrow(), 6, 4, &[1, 4, 30, 4]);
    change(&column(FlexWrap::WrapReverse), narrow(), 2, 4, &[5, 3]);
    // With five gaps, six items fill the height exactly once item 2 has three words.
    let mut spaced = wrapping.clone();
    spaced.gap[1] = px(6.4);
    change(&spaced, narrow(), 2, 4, &[3]);
    // The lines of a row share its height.
    let row = BoxStyle {
        flex_direction: FlexDirection::Row,
        ..wrapping.clone()
    };
    change(&row, narrow(), 2, 4, &[6, 1]);
    // It joins that line too where it is drawn further down.
    let lowered = BoxStyle {
        position: Position::Relative,
        inset: [
            px(500.),
            LengthValue::Auto,
            LengthValue::Auto,
            LengthValue::Auto,
        ],
        ..narrow()
    };
    change(&wrapping, lowered, 2, 4, &[1]);
    // The items share what is left or missing.
    for (flex_grow, flex_shrink) in [(1., 0.), (0., 1.)] {
        let s = BoxStyle {
            flex_grow,
            flex_shrink,
            min_size: [LengthValue::Auto, px(0.)],
            ..narrow()
        };
        change(&straight, s.clone(), 2, 4, &[6, 1, 40]);
        change(&wrapping, s, 2, 4, &[5, 3, 40]);
    }
    let centered = BoxStyle {
        justify_content: JustifyContent::Center,
        ..straight.clone()
    };
    change(&centered, narrow(), 2, 4, &[6, 1]);
    let mut pushed = narrow();
    pushed.margin[0] = LengthValue::Auto;
    change(&straight, pushed, 2, 1, &[2, 1]);
    // The content of its items sets the width of a line.
    let mut fitted = sized(LengthValue::Auto, LengthValue::Auto);
    fitted.padding[0] = px(20.);
    change(&wrapping, fitted, 2, 1, &[2, 3, 1]);

    // A box in the item is half as high as the item turns out.
    let half = || node(sized(px(10.), LengthValue::Percent(0.5)), vec![]);
    let items = |_| words(narrow(), 4, vec![half()]);
    let list = in_a_column(straight, AlignItems::Stretch, items);
    assert_fresh(list, &[Edit::Text(3, 6)]);
    // An item without a height begins no line.
    let mut free = wrapping;
    free.size[1] = LengthValue::Auto;
    let items = |i| words(narrow(), if i == 5 { 0 } else { 4 }, vec![]);
    let list = in_a_column(free, AlignItems::FlexStart, items);
    assert_fresh(list, &[Edit::Text(7, 6)]);
}

/// The first edit in an item keeps its size, so the list is not laid out for it. The next one
/// moves another item by its inset, and the list has both to see to.
#[test]
fn an_item_with_a_new_inset_moves_though_another_is_laid_out() {
    let wrapping = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..flex(FlexDirection::Row)
    };
    let lists = [
        flex(FlexDirection::Column),
        column(FlexWrap::Nowrap),
        column(FlexWrap::Wrap),
        wrapping,
        style(Display::Block),
        grid(Display::Grid, 1),
        grid(Display::GridLanes, 1),
    ];
    let own = BoxStyle {
        flex_shrink: 0.,
        ..sized(px(40.), LengthValue::Auto)
    };
    let relative = |top| BoxStyle {
        position: Position::Relative,
        inset: [px(top), LengthValue::Auto, LengthValue::Auto, px(0.)],
        ..own.clone()
    };
    for list in lists {
        for moved in [3, 15] {
            let item = |i| {
                let inside = node(sized(px(3.), px(3.)), vec![]);
                let held = node(sized(LengthValue::Auto, px(10.)), vec![inside]);
                let own = if i == moved {
                    relative(0.)
                } else {
                    own.clone()
                };
                node(own, vec![held])
            };
            let above = flex(FlexDirection::Column);
            let root = node(
                above.clone(),
                vec![node(list.clone(), (0..16).map(item).collect())],
            );
            let padded = BoxStyle {
                padding: [px(1.); 4],
                ..above
            };
            // Item i is box 2 + 3 i.
            let edits = [
                Edit::Style(0, padded),
                Edit::Style(2 + 3 * 5 + 2, sized(px(4.), px(4.))),
                Edit::Style(2 + 3 * moved, relative(-4.)),
            ];
            assert_fresh(root, &edits);
        }
    }
}

/// A relative inset moves a box and not the baseline of its list. In Chromium, beside a box of
/// 40, the list stands at 27 by its first baseline, and by its last at 171 of the row's 200.
#[test]
fn a_moved_line_at_either_end_of_a_long_block_leaves_its_baseline() {
    let line = |inset| {
        let s = BoxStyle {
            position: Position::Relative,
            inset,
            ..flex(FlexDirection::Row)
        };
        node(s, vec![node(sized(px(10.), px(12.)), vec![])])
    };
    let auto = LengthValue::Auto;
    let up = [auto, auto, px(3.), auto];
    let share = [LengthValue::Percent(0.1), auto, auto, auto];
    for (align, at) in [(AlignItems::Baseline, 1), (AlignItems::LastBaseline, 14)] {
        for inset in [[px(2.), auto, auto, auto], up, share] {
            let row = BoxStyle {
                align_items: align,
                size: [auto, px(200.)],
                ..flex(FlexDirection::Row)
            };
            let empty = || node(sized(auto, px(1.)), vec![]);
            let mut items: Vec<_> = (0..17).map(|_| empty()).collect();
            items.insert(at, line(inset));
            let list = node(sized(px(100.), auto), items);
            let beside = node(sized(px(5.), px(40.)), vec![]);
            let grown = sized(auto, px(4.));
            assert_fresh(
                node(row, vec![list, beside]),
                &[Edit::Style(12, grown.clone()), Edit::Style(13, grown)],
            );
        }
    }
}

/// An item that moves takes its own width and margins to its new place.
#[test]
fn an_item_that_moves_in_a_long_column_keeps_its_own_size() {
    let content = || vec![node(sized(LengthValue::Auto, px(10.)), vec![])];
    let mut wide = style(Display::Block);
    wide.margin[2] = px(4.);
    for height in [LengthValue::Auto, px(900.)] {
        let list = BoxStyle {
            size: [LengthValue::Auto, height],
            ..flex(FlexDirection::Column)
        };
        let mut children = vec![
            node(wide.clone(), content()),
            node(sized(px(40.), LengthValue::Auto), content()),
        ];
        children.extend((0..16).map(|_| node(style(Display::Block), content())));
        let root = node(style(Display::Block), vec![node(list, children)]);
        assert_fresh(root, &[Edit::Move(4, 1, 0), Edit::Move(2, 1, 2)]);
    }
}

/// The last item of the list takes the place of a positioned one that moves into another item.
#[test]
fn a_positioned_box_that_moves_into_an_item_is_still_laid_out() {
    let list = BoxStyle {
        position: Position::Relative,
        ..style(Display::Block)
    };
    let positioned = BoxStyle {
        position: Position::Absolute,
        ..style(Display::Block)
    };
    let mut children: Vec<_> = (0..15)
        .map(|_| node(style(Display::Block), vec![]))
        .collect();
    children.insert(7, node(positioned, vec![]));
    children[15] = node(sized(LengthValue::Auto, px(16.)), vec![]);
    let root = node(flex(FlexDirection::Column), vec![node(list, children)]);
    let added = Edit::Add(1, sized(LengthValue::Auto, px(16.)));
    let edits = [Edit::Move(9, 4, 0), added];
    assert_fresh(root, &edits);
}

/// Content that overflows an item shows below the list once the last item leaves it.
#[test]
fn an_item_overflows_a_long_list_that_ends_earlier_after_an_edit() {
    let line = |words| text(style(Display::Block), words);
    let mut children: Vec<_> = (0..16)
        .map(|_| node(style(Display::Block), vec![line(1)]))
        .collect();
    children.push(node(sized(LengthValue::Auto, px(0.)), vec![line(1)]));
    children.push(line(1));
    let root = node(
        flex(FlexDirection::Column),
        vec![node(style(Display::Block), children)],
    );
    let edits = [
        Edit::Text(3, 9),
        Edit::Style(4, sized(px(320.), LengthValue::Auto)),
        Edit::Move(36, 0, 1),
    ];
    assert_fresh(root, &edits);
}

/// Items of a column that share their last baseline share its start edge too, also one added later.
/// Chromium and Firefox place the added item at 280.
#[test]
fn an_item_added_to_a_column_shares_the_last_baseline() {
    let last = |s| BoxStyle {
        align_self: AlignSelf::LastBaseline,
        ..s
    };
    let item = node(last(sized(px(40.), px(16.))), vec![]);
    let root = node(
        style(Display::Block),
        vec![node(flex(FlexDirection::Column), vec![item])],
    );
    assert_fresh(root, &[Edit::Add(1, last(style(Display::Block)))]);
}

/// The rows of a list are not asked again when only the box that scrolls them gets another
/// height, though the fast path declines each row, nor those that it takes.
#[test]
fn a_scrolled_list_keeps_its_declined_rows_at_a_new_height() {
    let root = |height| BoxStyle {
        size: [px(300.), px(height)],
        ..flex(FlexDirection::Column)
    };
    let port = BoxStyle {
        flex_grow: 1.,
        flex_basis: px(0.),
        min_size: [LengthValue::Auto, px(0.)],
        overflow: [Overflow::Auto; 2],
        ..style(Display::Block)
    };
    let work = |rows: usize, align_self| {
        let item = BoxStyle {
            align_self,
            ..style(Display::Block)
        };
        let rows = (0..rows).map(|_| row(vec![text(item.clone(), 1)]));
        let page = node(root(400.), vec![node(port.clone(), rows.collect())]);
        let edits = [380., 360.].map(|height| Edit::Style(0, root(height)));
        assert_fresh(page, &edits).map(|charges| charges[1..].to_vec())
    };
    for align in [AlignSelf::LastBaseline, AlignSelf::Auto] {
        let [short, long] = [20, 60].map(|rows| work(rows, align).concat());
        let same = short.iter().zip(&long).all(|(s, l)| *l <= s + 1);
        assert!(same, "{short:?} {long:?}");
    }
}

/// Words that count how often they are measured.
struct Counted(Words, Rc<std::cell::Cell<u32>>);
impl MeasureLeaf for Counted {
    fn natural_block_is_final(&self) -> bool {
        true
    }
    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        self.1.set(self.1.get() + 1);
        self.0.measure(known)
    }
}

/// A resize back to a width finds the texts laid out there, past the ones edited since.
#[test]
fn a_block_resized_back_measures_only_the_edited_texts() {
    let measured = Rc::new(std::cell::Cell::new(0));
    let words = |n| Some(Rc::new(Counted(Words(n), measured.clone())) as Rc<dyn MeasureLeaf>);
    let page = |width| BoxStyle {
        size: [px(width), LengthValue::Auto],
        ..style(Display::Block)
    };
    for edited in [0, 1, 20, 39] {
        let texts = vec![text(style(Display::Block), 9); 40];
        let (mut tree, mut all) = (SimpleTree::default(), vec![]);
        insert(&mut tree, None, &node(page(300.), texts), &mut all);
        for &key in &all[1..] {
            let epoch = tree.epoch(key);
            tree.set_measured_leaf(key, epoch, words(9)).unwrap();
        }
        let mut registry =
            SolverRegistry::new(exact_layout_block::block_factory_with_measured_leaves);
        registry.register_measured_leaves();
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
        let mut turn = |change: &dyn Fn(&mut LayoutSession)| {
            // As once the host shows the last layout: the widths of the first one are then on record.
            job.settle();
            measured.set(0);
            job.begin_txn();
            change(&mut job);
            let slices = LayoutCheckpoints::default();
            let roots = [(all[0], ConstraintSpace::default(), Solver::Block)];
            let mut task = job.txn_revalidate_roots(&roots, &slices);
            let done = slices.run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX));
            drop(task);
            done.unwrap();
            while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
            measured.get()
        };
        turn(&|_| {});
        assert_eq!(turn(&|job| job.txn_set_style(all[0], page(200.))), 40);
        turn(&|job| job.txn_set_leaf(all[1 + edited], words(3)));
        let back = turn(&|job| job.txn_set_style(all[0], page(300.)));
        assert_eq!(back, 1, "{edited}");
    }
}

/// A grid finds the height of its row before it stretches an item to it. That measurement lays
/// out what is in the item, and the item at the row's height takes it. The box of a percentage
/// height has the grid measure the item.
#[test]
fn a_stretched_item_lays_out_its_content_once() {
    let row = || block(vec![text(style(Display::Block), 2)]);
    let share = sized(LengthValue::Auto, LengthValue::Percent(0.5));
    let list = || {
        (0..100)
            .map(|_| row())
            .chain([node(share.clone(), vec![row()])])
    };
    let item = || block(vec![block(vec![block(list().collect())])]);
    let beside = || node(sized(px(4.), px(9.)), vec![]);
    let of = |tree| assert_fresh(tree, &[Edit::Text(5, 17)]);
    let alone = of(block(vec![item(), beside()]));
    let stretched = of(node(grid(Display::Grid, 2), vec![item(), beside()]));
    for (stretched, alone) in stretched.iter().flatten().zip(alone.iter().flatten()) {
        assert!(stretched * 4 <= alone * 5, "{stretched} {alone}");
    }
}

/// A column finds the height of its content, and is then laid out at the height it is given.
/// The second layout takes the texts of the first.
#[test]
fn a_column_measured_first_lays_out_its_content_once() {
    let page = |height| {
        let rows = || (0..100).map(|_| text(style(Display::Block), 2)).collect();
        let list = node(flex(FlexDirection::Column), rows());
        let growing = BoxStyle {
            flex_grow: 1.,
            flex_basis: LengthValue::Percent(0.),
            ..flex(FlexDirection::Column)
        };
        let port = BoxStyle {
            size: [px(300.), height],
            ..flex(FlexDirection::Column)
        };
        let port = node(port, vec![node(growing, vec![list])]);
        assert_fresh(block(vec![port]), &[Edit::Text(5, 17)])[0][0]
    };
    let [given, automatic] = [px(500.), LengthValue::Auto].map(page);
    assert!(given * 4 <= automatic * 5, "{given} {automatic}");
}

/// The fast path declines the innermost container for its styles. A resize lays out the columns
/// around it about as if it took that container too.
#[test]
fn resizes_do_not_try_again_the_boxes_around_one_declined_for_its_styles() {
    let words = |n| text(style(Display::Block), n);
    let page = |width| BoxStyle {
        size: [px(width), LengthValue::Auto],
        ..flex(FlexDirection::Column)
    };
    let nested = |mut inner: Node| {
        for _ in 0..6 {
            let list = node(
                flex(FlexDirection::Column),
                (0..10).map(|_| words(3)).collect(),
            );
            inner = node(flex(FlexDirection::Column), vec![list, inner]);
        }
        let edits = [290., 280., 270., 260., 250.].map(|width| Edit::Style(0, page(width)));
        assert_fresh(node(page(300.), vec![inner]), &edits)
    };
    let row = flex(FlexDirection::Row);
    let of_words = |innermost| node(innermost, vec![words(2), words(1)]);
    let taken = nested(of_words(row.clone()));
    let columns = grid(Display::Grid, 2);
    let mut rows = columns.clone();
    let fit = GridTrackSize::FitContent(px(30.));
    rows.grid.rows = [fit].into_iter().collect();
    let declined = [
        BoxStyle {
            align_items: AlignItems::LastBaseline,
            ..row.clone()
        },
        BoxStyle {
            flex_wrap: FlexWrap::WrapReverse,
            ..row.clone()
        },
        BoxStyle {
            flex_wrap: FlexWrap::Wrap,
            max_size: [LengthValue::Auto, px(900.)],
            ..flex(FlexDirection::Column)
        },
        style(Display::Grid),
        BoxStyle {
            align_items: AlignItems::LastBaseline,
            ..columns
        },
        rows.clone(),
    ];
    // A row also declines an item for the width of what is in it.
    let holder = node(row, vec![block(vec![of_words(rows)]), words(1)]);
    for innermost in declined.map(of_words).into_iter().chain([holder]) {
        let [work, _] = nested(innermost);
        // The first resize also asks for the width of the block in a row, and keeps it.
        assert_eq!(work[2..5], work[3..]);
        assert!(work[2] <= work[1], "{work:?}");
        assert!(work[1] * 4 < taken[0][1] * 5, "{work:?} {taken:?}");
    }
}

/// A resize that changes only the height leaves the rows of a list where they are, though the
/// fast path declines one of them.
#[test]
fn a_resize_in_height_after_one_in_width_patches_a_list() {
    let words = |n| text(style(Display::Block), n);
    let page = |width, height| BoxStyle {
        size: [px(width), px(height)],
        ..flex(FlexDirection::Row)
    };
    let line = BoxStyle {
        align_items: AlignItems::LastBaseline,
        ..flex(FlexDirection::Row)
    };
    let mut rows: Vec<_> = (0..40).map(|_| block(vec![words(3)])).collect();
    rows.push(node(line, vec![words(2), words(1)]));
    let growing = BoxStyle {
        flex_grow: 1.,
        flex_basis: LengthValue::Percent(0.),
        ..flex(FlexDirection::Column)
    };
    let list = node(growing, rows);
    let sizes = [(290., 400.), (280., 400.), (280., 500.), (280., 450.)];
    let edits = sizes.map(|(width, height)| Edit::Style(0, page(width, height)));
    let [work, _] = assert_fresh(node(page(300., 400.), vec![list]), &edits);
    assert!(work[3] * 2 < work[2], "{work:?}");
}

/// Every resize lays out the column twice, the second time as high as its neighbour, and leaves
/// only the line in it to the general solver.
#[test]
fn a_column_placed_again_stays_declined_for_its_styles() {
    let words = |n| text(style(Display::Block), n);
    let page = |width| BoxStyle {
        size: [px(width), LengthValue::Auto],
        ..flex(FlexDirection::Row)
    };
    let line = BoxStyle {
        align_items: AlignItems::LastBaseline,
        ..flex(FlexDirection::Row)
    };
    let growing = BoxStyle {
        flex_grow: 1.,
        flex_basis: LengthValue::Percent(0.),
        ..flex(FlexDirection::Column)
    };
    let mut inner: Vec<_> = (0..12).map(|_| words(3)).collect();
    inner.push(node(line, vec![words(2), words(1)]));
    let sibling = node(growing.clone(), (0..30).map(|_| words(3)).collect());
    let edits: Vec<_> = (1..12)
        .map(|n| Edit::Style(0, page(400. - n as f32)))
        .collect();
    let [work, _] = assert_fresh(
        node(page(400.), vec![node(growing, inner), sibling]),
        &edits,
    );
    assert_eq!(work[1..11], work[2..]);
    assert!(work[1] <= work[0], "{work:?}");
}

/// A float stands beside a text after it, though the box between them, or the one around the
/// float, is no float.
#[test]
fn a_float_further_up_still_narrows_an_edited_text() {
    let mut float = sized(px(10.), px(10.));
    float.float = FloatSide::Right;
    let float = || node(float.clone(), vec![]);
    let row = |height| node(sized(LengthValue::Auto, px(height)), vec![]);
    let mut higher = style(Display::Block);
    higher.padding[2] = px(2.);
    higher.leaf_sizing = LeafSizing::BlockText;
    for (last, at) in [
        (vec![float(), row(9.)], 16),
        (vec![node(style(Display::Block), vec![float()])], 16),
        (
            vec![node(style(Display::Block), vec![float()]), row(9.)],
            17,
        ),
    ] {
        let mut rows = vec![row(0.); 13];
        rows.extend(last);
        rows.push(text(style(Display::Block), 9));
        rows.push(row(5.));
        let page = node(style(Display::Block), rows);
        assert_fresh(page, &[Edit::Text(at, 7), Edit::Style(at, higher.clone())]);
    }
}

/// A word wider than an item keeps the item at its own width, though the line is narrower.
/// With shorter words the item shrinks to the line.
#[test]
fn an_edit_shrinks_an_item_that_a_long_word_held_wider_than_its_line() {
    let mut narrow = flex(FlexDirection::Row);
    (narrow.flex_wrap, narrow.size[0]) = (FlexWrap::Wrap, px(40.));
    narrow.padding[1] = px(60.);
    let mut items: Vec<_> = (0..20)
        .map(|_| node(style(Display::Block), vec![]))
        .collect();
    let words = text(style(Display::Block), 1);
    items[5] = node(sized(px(90.), LengthValue::Auto), vec![words]);
    let [word, _] = wrapping_columns::UNBROKEN;
    let edits = [2, word, 2, word, 1].map(|n| Edit::Text(8, n));
    assert_fresh(block(vec![node(narrow, items)]), &edits);
}

/// The first layout asks a block in a row for its content width, which reads all the boxes in it.
/// The resizes do not, also after an edit in the block.
#[test]
fn a_resize_does_not_ask_a_block_in_a_row_for_its_width() {
    let words = |n| text(style(Display::Block), n);
    let page = |width| BoxStyle {
        size: [px(width), LengthValue::Auto],
        ..flex(FlexDirection::Row)
    };
    let resize = |width| Edit::Style(0, page(width));
    let work = |levels| {
        let nest = (0..levels).fold(words(2), |inner, _| block(vec![inner, words(1)]));
        let held = block(vec![words(1), nest]);
        let edits = [
            resize(99.),
            resize(98.),
            Edit::Text(2, 9),
            resize(97.),
            resize(96.),
        ];
        let [work, _] = assert_fresh(node(page(100.), vec![held, words(1)]), &edits);
        work
    };
    let (few, many) = (work(5), work(15));
    let asks = many[0] - few[0];
    for resize in [1, 2, 4, 5] {
        let keeps = many[resize] - few[resize];
        assert!(keeps * 4 < asks * 3, "{few:?} {many:?}");
    }
}

/// The titles of the lists in a scroll container have a negative margin, which keeps the general
/// solver from going on behind an edited row. The fast path then lays out the rows, though an
/// earlier edit ended in the container.
#[test]
fn edits_show_in_a_scroll_container_whose_rows_overlap() {
    let mut port = sized(LengthValue::Percent(1.), LengthValue::Percent(1.));
    port.overflow = [Overflow::Auto; 2];
    port.position = Position::Absolute;
    let title = || {
        let mut title = flex(FlexDirection::Row);
        title.margin = [px(32.), px(0.), px(-24.), px(0.)];
        node(title, vec![text(style(Display::Block), 1)])
    };
    let list = || {
        let mut list = padded(4.);
        list.margin = [px(32.), px(0.), px(32.), px(0.)];
        let held = node(
            sized(px(40.), px(10.)),
            vec![text(style(Display::Block), 1)],
        );
        node(list, vec![text(style(Display::Block), 2), held])
    };
    let rows = (0..8).flat_map(|_| [title(), list()]).collect();
    let page = node(sized(px(100.), px(200.)), vec![node(port, rows)]);
    // The third list begins at 16. Its last box keeps its size, whatever is in it.
    let turn = |held, words| [Edit::Text(19, held), Edit::Text(17, words)];
    let edits = [turn(3, 20), turn(2, 2), turn(5, 20), turn(1, 2)].concat();
    assert_fresh(page.clone(), &edits);
    assert_kept(&page, &edits);
}
