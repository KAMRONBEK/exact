//! An edit shows in a box whose record holds a part of what it was asked.
use super::*;

/// A positioned box is laid out at the width it is offered, then at the width its content
/// takes there. At the second the inner box is as wide with an automatic width as before.
#[test]
fn an_edit_shows_in_the_layout_that_only_sized_its_container() {
    let tree = block(vec![positioned(vec![positioned(vec![block(vec![
        block(vec![]),
    ])])])]);
    let wide = sized(px(200.), LengthValue::Auto);
    let edits = [Edit::Style(4, wide), Edit::Style(4, style(Display::Block))];
    assert_fresh(tree, &edits);
}

/// The first edit has the row place an earlier layout of the inner row again, and not ask
/// for the box in it.
#[test]
fn an_edit_shows_where_its_container_has_an_earlier_layout() {
    let mut margin = style(Display::Block);
    margin.margin[2] = px(-8.);
    let mut aligned = margin.clone();
    aligned.align_items = AlignItems::FlexStart;
    let tall = node(least(LengthValue::Auto, px(50.)), vec![]);
    let tree = row(vec![tall, row(vec![node(margin, vec![])])]);
    let edits = [
        Edit::Style(1, style(Display::Block)),
        Edit::Style(3, aligned),
    ];
    assert_fresh(tree, &edits);
}

/// After the first edit the inner row's answers are not all of its last run.
#[test]
fn an_edit_shows_where_its_container_answered_from_two_runs() {
    let half = BoxStyle {
        min_size: [LengthValue::Auto, LengthValue::Percent(0.5)],
        ..flex(FlexDirection::Row)
    };
    let tree = block(vec![row(vec![row(vec![
        node(sized(LengthValue::Auto, px(60.)), vec![]),
        node(half, vec![block(vec![hidden(vec![]), hidden(vec![])])]),
    ])])]);
    let mut padded = style(Display::Block);
    padded.padding[2] = px(3.);
    let edits = [Edit::Style(3, style(Display::None)), Edit::Style(6, padded)];
    assert_fresh_in(ConstraintSpace::default(), tree, &edits);
}

/// The second edit asks the box two questions. The run that answers the second does not ask
/// the unedited text again.
#[test]
fn an_edit_shows_in_a_box_that_an_earlier_edit_did_not_ask() {
    let text = |display| {
        let unshrinking = BoxStyle {
            flex_shrink: 0.,
            ..style(display)
        };
        text(unshrinking, 5)
    };
    let tree = block(vec![positioned(vec![
        hidden(vec![text(Display::Block)]),
        text(Display::None),
    ])]);
    let shrinking = BoxStyle {
        leaf_sizing: LeafSizing::BlockText,
        ..style(Display::Block)
    };
    let edits = [
        Edit::Style(2, flex(FlexDirection::Row)),
        Edit::Text(4, 6),
        Edit::Style(3, shrinking),
    ];
    assert_fresh_in(ConstraintSpace::default(), tree, &edits);
}

/// Another run of the innermost row comes between two that share a serial, and its record
/// of the block no longer holds what the first asked.
#[test]
fn an_edit_shows_in_a_box_asked_by_another_run_in_between() {
    let grows = |height| BoxStyle {
        flex_grow: 1.,
        size: [LengthValue::Auto, height],
        ..flex(FlexDirection::Row)
    };
    let mut padded = style(Display::Block);
    padded.padding[2] = px(4.);
    let inner = node(
        grows(LengthValue::Auto),
        vec![block(vec![node(padded, vec![])])],
    );
    let outer = node(grows(LengthValue::Auto), vec![hidden(vec![]), inner]);
    let tree = block(vec![block(vec![row(vec![outer])])]);
    let edits = [
        Edit::Style(5, grows(LengthValue::Percent(1.))),
        Edit::Style(7, style(Display::Block)),
    ];
    assert_fresh_in(ConstraintSpace::default(), tree, &edits);
}

/// At its content height the inner column has a line for each item, and at the row's a
/// second one. It asks its last item more questions than a record holds.
#[test]
fn an_edit_shows_in_a_box_asked_more_than_its_record_holds() {
    let mut top = flex(FlexDirection::Row);
    top.align_items = AlignItems::FlexStart;
    let columns = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        max_size: [LengthValue::Percent(0.6), LengthValue::Auto],
        ..flex(FlexDirection::Column)
    };
    let mut pushed = style(Display::Block);
    pushed.margin[2] = LengthValue::Auto;
    let tree = node(
        top,
        vec![node(
            columns,
            vec![row(vec![
                node(least(LengthValue::Auto, px(10.)), vec![]),
                node(
                    pushed,
                    vec![node(least(px(10.), LengthValue::Auto), vec![])],
                ),
            ])],
        )],
    );
    let edits = [Edit::Style(4, flex(FlexDirection::Column))];
    assert_fresh_in(ConstraintSpace::default(), tree, &edits);
}

/// The first box is stretched to 48, is as tall as its line in the turn's first layout, and is
/// stretched to 64 in the second. What it was asked for its own height still counts.
#[test]
fn an_edit_shows_after_a_turn_laid_out_twice() {
    let clip = |display, words| {
        let clip = BoxStyle {
            size: [px(60.), LengthValue::Auto],
            overflow: [Overflow::Hidden; 2],
            ..style(display)
        };
        node(clip, vec![text(style(Display::Block), words)])
    };
    let row = |inside| node(style(Display::Flex), inside);
    let first = row(vec![clip(Display::Flex, 1)]);
    assert_fresh_in(
        ConstraintSpace::default(),
        block(vec![row(vec![first, clip(Display::Block, 3)])]),
        &[
            Edit::Together(vec![Edit::Text(6, 1), Edit::Text(6, 4)]),
            Edit::Text(4, 7),
        ],
    );
}

/// In the first layout the fast path finds content widths for the outer row, then has the
/// general solver lay out the block with the table. The rows in its cells find more. None of
/// them may answer a later turn.
#[test]
fn an_edit_shows_beside_and_inside_a_table_in_a_row() {
    // Its base size is its max-content width.
    let label = |words| {
        let mut label = flex(FlexDirection::Row);
        label.min_size[0] = px(0.);
        label.flex_grow = 1.;
        node(label, vec![text(style(Display::Block), words)])
    };
    let mut table = style(Display::Table);
    table.grid.columns = vec![GridTrackSize::Auto; 2];
    let cell = || block(vec![row(vec![label(1), label(2)])]);
    let mut rest = least(px(0.), LengthValue::Auto);
    rest.flex_grow = 1.;
    rest.flex_basis = px(0.);
    let tree = block(vec![row(vec![
        label(2),
        node(rest, vec![node(table, vec![cell(), cell()])]),
        label(1),
    ])]);
    // The texts before the table, in its cells and after it.
    let [before, cells @ .., after] = [3, 9, 11, 15, 17, 19];
    assert_fresh(
        tree,
        &[
            Edit::Text(cells[0], 3),
            Edit::Text(after, 2),
            Edit::Text(before, 1),
            Edit::Undone(vec![Edit::Text(cells[1], 1), Edit::Text(after, 1)]),
            Edit::Together(vec![Edit::Text(cells[2], 2), Edit::Text(cells[3], 1)]),
            Edit::Text(cells[2], 1),
        ],
    );
}

/// A box that moves inside its containing block is still laid out by it, not by its new parent,
/// and so is what changes in it later.
#[test]
fn an_edit_inside_an_absolute_box_shows_after_the_box_has_moved() {
    let block = || style(Display::Block);
    let absolute = BoxStyle {
        position: Position::Absolute,
        ..block()
    };
    let relative = BoxStyle {
        position: Position::Relative,
        ..block()
    };
    let line = || node(sized(px(20.), px(10.)), vec![]);
    for around in [block(), relative] {
        let menu = node(absolute.clone(), vec![node(block(), vec![line(), line()])]);
        let list = node(block(), vec![menu, node(block(), vec![])]);
        let root = node(block(), vec![node(around, vec![node(block(), vec![list])])]);
        // Boxes 6 and 7 are the lines of the menu, box 4, and box 8 lies beside it.
        let edits = [
            Edit::Move(4, 8, 0),
            Edit::Remove(7),
            Edit::Style(6, sized(px(30.), px(12.))),
        ];
        assert_fresh(root, &edits);
    }
}

/// The box that placed an absolute box asks it no more once another box places it. Until then the
/// receipt of a box put inside goes to the old place, from which the turn takes the absolute box.
#[test]
fn a_box_put_into_an_absolute_box_that_moved_reaches_the_host() {
    let block = || style(Display::Block);
    let positioned = |position| BoxStyle {
        position,
        ..block()
    };
    // Box 3 is the menu, in box 2. Box 5 is relative, and box 7 is the line in it.
    for moved in [3, 2] {
        let line = || node(block(), vec![]);
        let menu = node(positioned(Position::Absolute), vec![line()]);
        let old = node(block(), vec![node(block(), vec![menu])]);
        let list = node(block(), vec![line()]);
        let new = node(positioned(Position::Relative), vec![list]);
        let edits = vec![Edit::Move(moved, 5, 0), Edit::Move(7, 3, 0)];
        assert_fresh(node(block(), vec![old, new]), &[Edit::AtOnce(edits)]);
    }
}

/// The list was laid out in two widths for one edit, and the last answer of its line is the narrow
/// one. A line that joins it later leaves the layout in the other width as it was.
#[test]
fn a_line_keeps_the_width_of_the_layout_that_another_line_joins() {
    let (block, column) = (|| style(Display::Block), || flex(FlexDirection::Column));
    let list = |s| node(s, vec![text(block(), 1)]);
    let half = node(sized(LengthValue::Auto, LengthValue::Percent(0.5)), vec![]);
    let lists = node(column(), vec![half, list(block()), list(block())]);
    let root = node(column(), vec![node(column(), vec![lists])]);
    let narrow = BoxStyle {
        size: [px(250.), LengthValue::Auto],
        ..column()
    };
    // Box 5 is the line of the list 4, and box 6 is the other list.
    let edits = [
        Edit::Style(0, narrow),
        Edit::Text(5, 2),
        Edit::Style(0, block()),
        Edit::Move(6, 4, 0),
    ];
    assert_fresh(root, &edits);
}

/// The percentage inset of a static box moves nothing, so its list may keep the layout at its
/// content height. Once the box is relative the inset is a tenth of the height of the row.
#[test]
fn a_percentage_inset_moves_a_box_that_becomes_relative() {
    let none = || style(Display::None);
    let shown = BoxStyle {
        margin: [px(4.), px(0.), px(0.), px(0.)],
        inset: [
            LengthValue::Percent(0.1),
            LengthValue::Auto,
            LengthValue::Auto,
            LengthValue::Auto,
        ],
        ..sized(px(90.), px(10.))
    };
    let relative = BoxStyle {
        position: Position::Relative,
        ..shown.clone()
    };
    let list = node(style(Display::Block), vec![node(none(), vec![])]);
    let row = node(style(Display::Flex), vec![list]);
    let root = node(
        style(Display::Block),
        vec![node(style(Display::Block), vec![row, node(none(), vec![])])],
    );
    // Box 3 is the list, box 4 the hidden box in it, and box 6 the one added.
    let edits = [
        Edit::Add(3, none()),
        Edit::Move(4, 6, 0),
        Edit::Style(6, shown),
        Edit::Style(6, relative),
    ];
    assert_fresh(root, &edits);
}

/// A flex container has no use for grid rows, so only the percentage gap has it read the height
/// of its content once that is definite. The text is then a tenth of 16px down, as in Chromium.
#[test]
fn a_percentage_gap_in_the_place_of_unused_grid_rows_moves_an_item() {
    let mut rows = column();
    rows.grid.rows = vec![GridTrackSize::Length(LengthValue::Percent(0.25))];
    let mut gap = column();
    gap.gap[1] = LengthValue::Percent(0.1);
    for around in [
        vec![style(Display::Flex)],
        vec![style(Display::Flex), column()],
        vec![grid(Display::Grid, 1), column()],
    ] {
        let at = around.len();
        let items = vec![
            node(style(Display::Block), vec![]),
            text(style(Display::Block), 2),
        ];
        let root = (around.into_iter().rev())
            .fold(node(rows.clone(), items), |inside, s| node(s, vec![inside]));
        let edits = [gap.clone(), rows.clone()].map(|s| Edit::Style(at, s));
        assert_fresh(root, &edits);
    }
}

/// An absolute box without insets follows the box before it, and one with a `top` stays.
#[test]
fn an_absolute_box_without_insets_follows_the_flow_after_an_edit() {
    let mut relative = style(Display::Block);
    relative.position = Position::Relative;
    let placed = |top| {
        let mut s = sized(px(20.), px(5.));
        s.position = Position::Absolute;
        s.inset[0] = top;
        node(s, vec![])
    };
    let mut lower = style(Display::Block);
    lower.margin[2] = px(12.);
    for before in [1, 20] {
        let mut children: Vec<_> = (0..before)
            .map(|_| text(style(Display::Block), 2))
            .collect();
        children.push(placed(LengthValue::Auto));
        children.push(placed(px(3.)));
        let root = node(relative.clone(), children);
        let spaced = sized(LengthValue::Auto, px(7.));
        assert_fresh(
            node(style(Display::Block), vec![root]),
            &[
                Edit::Text(before + 1, 9),
                Edit::Style(
                    before + 1,
                    BoxStyle {
                        leaf_sizing: LeafSizing::BlockText,
                        ..lower.clone()
                    },
                ),
                Edit::Style(
                    before + 2,
                    BoxStyle {
                        position: Position::Absolute,
                        ..spaced
                    },
                ),
            ],
        );
    }
}

/// The outer row or grid asks the column for its content height, and for its layout at the height
/// it then gives it only while that can be another. There the box with the ratio is 50px wide, as
/// in Chromium, and the column no wider than before.
#[test]
fn an_edit_shows_where_a_column_passes_its_height_to_a_ratio() {
    let ratio = BoxStyle {
        aspect_ratio: Some(AspectRatio::new(1., 1.)),
        ..style(Display::Block)
    };
    let limited = BoxStyle {
        max_size: [px(30.), LengthValue::Auto],
        ..ratio.clone()
    };
    let of_grid = BoxStyle {
        display: Display::Grid,
        ..ratio.clone()
    };
    let (row, column) = (flex(FlexDirection::Row), flex(FlexDirection::Column));
    let (fixed, plain) = (sized(LengthValue::Auto, px(50.)), style(Display::Block));
    let wrap = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..row.clone()
    };
    for outer in [row.clone(), wrap, grid(Display::Grid, 1)] {
        let tree = |inner: &BoxStyle, item: &BoxStyle| {
            let content = block(vec![node(fixed.clone(), vec![])]);
            let inner = node(inner.clone(), vec![node(item.clone(), vec![content])]);
            node(outer.clone(), vec![node(column.clone(), vec![inner])])
        };
        for item in [&ratio, &limited, &of_grid] {
            let becomes = |s: &BoxStyle| Edit::Style(2, s.clone());
            // The inner box is as wide before as after where it has both sizes. It then changes
            // nothing for the column, which the outer box has kept at its content height.
            for fixed in [&fixed, &sized(px(50.), px(50.))] {
                let edits = [becomes(&row), becomes(fixed), becomes(&row)];
                assert_fresh(tree(fixed, item), &edits);
            }
            let edits = [&plain, item].map(|s| Edit::Style(3, s.clone()));
            assert_fresh(tree(&row, item), &edits);
        }
    }
    // An item 220px wide shrinks to its minimum, the 162px of its height, and not to the 150px of
    // the column.
    let wide = BoxStyle {
        size: [px(220.), LengthValue::Auto],
        ..ratio
    };
    let narrow = BoxStyle {
        size: [px(150.), LengthValue::Auto],
        ..column
    };
    let content = block(vec![node(sized(LengthValue::Auto, px(162.)), vec![])]);
    let inner = node(fixed, vec![node(wide, vec![content])]);
    let tree = node(row.clone(), vec![node(narrow, vec![inner])]);
    assert_fresh(tree, &[Edit::Style(2, row)]);
}

/// The fast path declines a box beside the edited one, in a grid of a given height.
#[test]
fn an_edit_stays_in_its_box_beside_one_the_fast_path_declines() {
    let words = |n| text(style(Display::Block), n);
    let column = |children| node(flex(FlexDirection::Column), children);
    let reverse = BoxStyle {
        flex_wrap: FlexWrap::WrapReverse,
        ..flex(FlexDirection::Row)
    };
    let around = BoxStyle {
        size: [LengthValue::Auto, px(200.)],
        ..grid(Display::Grid, 2)
    };
    let tree = block(vec![node(
        around,
        vec![
            column(vec![column(vec![words(3)])]),
            node(reverse, vec![column(vec![words(4)]), words(5)]),
        ],
    )]);
    // The first box holds the text at 4, the declined one those at 7 and 8.
    let edits = [(8, 4), (4, 2), (7, 5), (4, 3), (8, 5), (4, 2), (4, 3)];
    let [work, _] = assert_fresh(tree, &edits.map(|(at, words)| Edit::Text(at, words)));
    let most = [2, 4, 6, 7].map(|n| work[n]).into_iter().max();
    assert!(most < Some(work[1] / 8), "{work:?}");
}

/// The edited text is in a grid whose columns are automatic, or beside an absolute box with
/// automatic margins. After an edit that grew the text, one that leaves its size as it is
/// lays out nothing around it.
#[test]
fn an_edit_that_changes_no_size_stays_in_its_box_after_one_that_grew_it() {
    let words = |n| text(style(Display::Block), n);
    let grid = block(vec![words(3), words(2)]);
    let grid = node(style(Display::Grid), vec![grid, words(4)]);
    let centered = BoxStyle {
        position: Position::Absolute,
        inset: [px(0.), px(0.), LengthValue::Auto, px(0.)],
        margin: [px(0.), LengthValue::Auto, px(0.), LengthValue::Auto],
        ..sized(px(100.), LengthValue::Auto)
    };
    let relative = BoxStyle {
        position: Position::Relative,
        ..flex(FlexDirection::Row)
    };
    let beside = node(
        relative,
        vec![block(vec![words(4)]), node(centered, vec![words(3)])],
    );
    for (tree, at) in [
        (
            block(vec![node(flex(FlexDirection::Column), vec![grid])]),
            4,
        ),
        (block(vec![beside]), 3),
    ] {
        let [work, _] = assert_fresh(tree, &[Edit::Text(at, 60), Edit::Text(at, 60)]);
        assert!(work[2] * 8 < work[1], "{work:?}");
    }
}

/// Columns of a row and of a grid whose texts were not asked for their minimums, since each
/// column was as wide as its content. A longer label takes their room, and then they are.
#[test]
fn an_edit_makes_columns_need_minimums_they_were_not_asked_for() {
    let label = |words| text(style(Display::Block), words);
    let column = |grow: f32, words: [i32; 2]| {
        let mut column = flex(FlexDirection::Column);
        column.flex_grow = grow;
        if grow > 0. {
            column.flex_basis = px(0.);
        }
        node(column, words.map(label).into())
    };
    let mut fixed = flex(FlexDirection::Row);
    fixed.flex_shrink = 0.;
    let fixed = || node(fixed.clone(), vec![label(-1)]);
    let grows = row(vec![fixed(), column(1., [-1, -2]), column(1., [-1, -1])]);
    let shrinks = row(vec![fixed(), column(0., [-1, -2]), column(0., [-1, -1])]);
    let mut auto = style(Display::Grid);
    auto.grid.columns = vec![GridTrackSize::Auto; 3];
    let tracks = node(auto, vec![label(-1), label(-2), label(-1)]);
    // One text already wraps in the only automatic column. The label beside it still fits.
    let beside = |room: f32| {
        let mut style = style(Display::Grid);
        style.size[0] = px(100. + room);
        style.grid.columns = vec![GridTrackSize::Length(px(100.)), GridTrackSize::Auto];
        node(style, [-1, -1, -1, -3].map(label).into())
    };
    for (root, label, inner) in [
        (grows, 3, 6),
        (shrinks, 3, 6),
        (tracks, 2, 3),
        (beside(60.), 3, 5),
        (beside(30.), 3, 5),
    ] {
        assert_fresh(
            block(vec![root]),
            &[
                Edit::Text(label, -7),
                Edit::Text(inner, -3),
                Edit::Text(label, -5),
                Edit::Text(label, -1),
                Edit::Undone(vec![Edit::Text(label, -7)]),
                Edit::Text(inner, -1),
                Edit::Together(vec![Edit::Text(label, -7), Edit::Text(inner, -4)]),
            ],
        );
    }
}

/// A strip of tabs as wide as its content in a long column, by a keyword or an alignment. After
/// an edit elsewhere in the column, one that changes no tab's size stays in the strip.
#[test]
fn an_edit_stays_in_a_column_item_as_wide_as_its_content() {
    let words = |n| text(style(Display::Block), n);
    let keyword = |keyword| BoxStyle {
        size: [LengthValue::Keyword(keyword), LengthValue::Auto],
        max_size: [LengthValue::Percent(1.), LengthValue::Auto],
        margin: [px(8.); 4],
        ..flex(FlexDirection::Row)
    };
    let mut aligned = flex(FlexDirection::Row);
    aligned.align_self = AlignSelf::Center;
    for strip in [
        keyword(SizeKeyword::FitContent),
        keyword(SizeKeyword::MaxContent),
        aligned,
    ] {
        let tab = |n| node(flex(FlexDirection::Column), vec![words(1), words(n)]);
        let mut items = vec![node(strip, vec![tab(1), tab(3), tab(1)])];
        items.extend((0..40).map(|_| row(vec![block(vec![words(3)]), block(vec![words(2)])])));
        let column = BoxStyle {
            size: [px(400.), px(900.)],
            ..flex(FlexDirection::Column)
        };
        // Box 7 is the longer line of a tab, 6 the shorter one, 13 a text further down.
        let edits = [(6, 2), (7, 5), (13, 30), (6, 3), (7, 9), (7, 2)];
        let edits = edits.map(|(at, n)| Edit::Text(at, n));
        let [work, _] = assert_fresh(node(column, items), &edits);
        assert!(work[4] * 3 < work[5], "{work:?}");
    }
}

/// Such a strip with a layer over it that clips its text. The strip is as wide whatever the layer
/// holds, so an edit in it stays there. In the flow, the longest text widens the strip.
#[test]
fn an_edit_stays_in_a_layer_over_a_box_as_wide_as_its_content() {
    let words = |n| text(style(Display::Block), n);
    let work = |position| {
        let strip = BoxStyle {
            align_self: AlignSelf::Center,
            position: Position::Relative,
            ..flex(FlexDirection::Column)
        };
        let layer = BoxStyle {
            position,
            inset: [px(0.); 4],
            overflow: [Overflow::Hidden; 2],
            size: [LengthValue::Auto, px(20.)],
            ..style(Display::Block)
        };
        let layer = node(layer, vec![words(2)]);
        let mut items = vec![node(strip, vec![words(4), layer])];
        items.extend((0..40).map(|_| words(3)));
        // Box 2 is the text of the strip, 4 that of the layer and 5 one further down.
        let edits = [(2, 5), (4, 3), (5, 30), (4, 1), (2, 4), (4, 9)];
        let edits = edits.map(|(at, n)| Edit::Text(at, n));
        let page = BoxStyle {
            size: [px(400.), px(900.)],
            ..flex(FlexDirection::Column)
        };
        assert_fresh(node(page, items), &edits)[0].clone()
    };
    let [over, flows] = [Position::Absolute, Position::Static].map(work);
    for edit in [2, 4, 6] {
        assert!(over[edit] * 4 < over[1], "{over:?}");
    }
    assert!(over[6] * 4 < flows[6], "{over:?} {flows:?}");
}

/// A strip of buttons, each a grid whose centred lines name their rows. After an edit that widens
/// a button and two more, one that changes no button's size costs the same beside few buttons and
/// many.
#[test]
fn an_edit_stays_in_a_grid_whose_items_name_their_rows() {
    let line = |row, n| {
        let mut s = style(Display::Block);
        s.grid_item.placement = [1, row].map(|at| [GridLine::Line(at), GridLine::Auto]);
        s.min_size[0] = px(0.);
        s.overflow = [Overflow::Clip; 2];
        text(s, n)
    };
    let mut button = grid(Display::Grid, 1);
    button.grid.columns = [GridTrackSize::Auto].into();
    button.justify_content = JustifyContent::Center;
    button.align_items = AlignItems::Center;
    button.min_size = [px(36.), px(30.)];
    button.flex_grow = 1.;
    let mut strip = flex(FlexDirection::Row);
    strip.size[0] = LengthValue::Keyword(SizeKeyword::FitContent);
    let column = BoxStyle {
        size: [px(9000.), px(900.)],
        ..flex(FlexDirection::Column)
    };
    let [few, many] = [12, 40].map(|count| {
        let button = |_| node(button.clone(), vec![line(1, 1), line(2, 3)]);
        let strip = node(strip.clone(), (0..count).map(button).collect());
        // Boxes 3, 6 and 9 are the shorter lines of the buttons, 7 is a longer one.
        let edits = [(7, 5), (6, 2), (3, 2), (9, 2), (6, 1), (6, 3)];
        let edits = edits.map(|(at, n)| Edit::Text(at, n));
        assert_fresh(node(column.clone(), vec![strip]), &edits)[0].clone()
    });
    assert_eq!(few[2..], many[2..]);
}

/// A column's item of the height its content takes is held at its minimum, or grown. An edit that
/// leaves the item's height as it is costs the same beside few items and many.
#[test]
fn an_edit_stays_in_a_column_item_taller_than_its_content() {
    let words = |n| text(style(Display::Block), n);
    let mut tall = least(LengthValue::Auto, px(160.));
    tall.flex_basis = LengthValue::Percent(0.);
    tall.flex_grow = 1.;
    for (leaf, least_height) in [(false, 9000.), (false, 0.), (true, 0.)] {
        let column = BoxStyle {
            min_size: [LengthValue::Auto, px(least_height)],
            ..flex(FlexDirection::Column)
        };
        let [few, many] = [2, 40].map(|count| {
            let (item, at) = if leaf {
                (text(tall.clone(), 2), 1)
            } else {
                (node(tall.clone(), vec![words(2)]), 2)
            };
            let others = (0..count).map(|_| words(3));
            let tree = node(
                column.clone(),
                core::iter::once(item).chain(others).collect(),
            );
            let edits = [9, 8, 9].map(|n| Edit::Text(at, n));
            assert_fresh(tree, &edits)[0][2..].to_vec()
        });
        assert_eq!(few, many, "{leaf} {least_height}");
    }
}

/// The same for a column that takes the room left in one of a definite size, as the messages of a
/// chat do between a header and a field. The edited text is always lower than the one before it, and
/// the row has its baselines from the first and the last.
#[test]
fn an_edit_stays_in_a_column_that_grows_in_a_column() {
    let words = |n| text(sized(px(100.), LengthValue::Auto), n);
    let grows = |inside| {
        let s = BoxStyle {
            flex_grow: 1.,
            ..column()
        };
        node(s, inside)
    };
    for align_items in [AlignItems::Normal, AlignItems::FlexStart] {
        for height in [9000., 100.] {
            let outer = BoxStyle {
                size: [px(300.), px(height)],
                align_items,
                ..column()
            };
            let [few, many] = [2, 40].map(|count| {
                let line = BoxStyle {
                    align_items: AlignItems::FlexStart,
                    ..flex(FlexDirection::Row)
                };
                let line = node(line, vec![words(40), words(2), words(1)]);
                // Heights are weighed only where several items grow.
                let mut items = vec![grows(vec![line]), grows(vec![words(1)])];
                items.extend((0..count).map(|_| words(1)));
                let tree = block(vec![node(outer.clone(), items)]);
                // After the first edit the records are the fast path's.
                let edits = [(4, 50), (5, 9), (5, 3), (5, 9)].map(|(at, n)| Edit::Text(at, n));
                assert_fresh(tree, &edits)[0][2..].to_vec()
            });
            assert_eq!(few, many, "{align_items:?} {height}");
        }
    }
}

/// The rows of a list each hold rows that are stretched to the highest. An edit in one that leaves
/// it lower than that costs the same beside few and many, though its boxes are laid out twice.
#[test]
fn an_edit_stays_in_a_stretched_container_of_a_row() {
    let words = |n| text(sized(px(100.), LengthValue::Auto), n);
    let cell = |inside| {
        let s = BoxStyle {
            flex_shrink: 0.,
            size: [px(300.), LengthValue::Auto],
            ..flex(FlexDirection::Row)
        };
        node(s, inside)
    };
    let [few, many] = [2, 40].map(|count| {
        let mut cells = vec![cell(vec![row(vec![words(4), words(2), words(1)])])];
        cells.push(cell(vec![words(60)]));
        cells.extend((0..count).map(|_| cell(vec![words(1)])));
        let tree = block(vec![row(cells)]);
        // After the first edit the records are the fast path's.
        let edits = [(4, 6), (5, 3), (5, 5), (5, 3)].map(|(at, n)| Edit::Text(at, n));
        assert_fresh(tree, &edits)[0][2..].to_vec()
    });
    assert_eq!(few, many);
}

/// The rows of a list keep their records where an edit lays the list out again: the lower rows as
/// they were, or all of them at another height.
#[test]
fn an_edit_stays_in_a_row_that_an_earlier_edit_stretched_again() {
    let words = |n| text(sized(px(100.), LengthValue::Auto), n);
    let cell = |inside| {
        let s = BoxStyle {
            flex_shrink: 0.,
            size: [px(300.), LengthValue::Auto],
            ..flex(FlexDirection::Row)
        };
        node(s, inside)
    };
    // Of the texts, 4 to 6 are the first cell's and 8 is the highest cell's.
    for (at, lines, each) in [(4, [30, 34], 3), (8, [80, 90], 9)] {
        let [few, many] = [2, 40].map(|count| {
            let mut cells = vec![cell(vec![row(vec![words(4), words(2), words(1)])])];
            cells.push(cell(vec![words(60)]));
            cells.extend((0..count).map(|_| cell(vec![words(1)])));
            let tree = block(vec![row(cells)]);
            let edits = [(4, 6), (at, lines[0]), (5, 3), (at, lines[1]), (5, 5)];
            let edits = edits.map(|(at, n)| Edit::Text(at, n));
            assert_fresh(tree, &edits)[0].clone()
        });
        assert_eq!([few[3], few[5]], [many[3], many[5]], "{at}");
        for again in [2, 4] {
            let more = many[again] - few[again];
            assert!(more <= 38 * each, "{at}: {more} for 38 more rows");
        }
    }
}

/// The rows of a grid are as high as their highest cell. An edit in a lower one stays in it, also
/// after edits that laid the row or the whole grid out again.
#[test]
fn an_edit_stays_in_a_stretched_cell_of_a_grid() {
    let words = |n| text(sized(px(100.), LengthValue::Auto), n);
    let mut two = grid(Display::Grid, 2);
    two.grid.columns = vec![GridTrackSize::Length(px(300.)); 2].into();
    for cell in [flex(FlexDirection::Row), style(Display::Block)] {
        let [few, many] = [2, 40].map(|count| {
            let cell = |inside| node(cell.clone(), vec![inside]);
            let mut cells = vec![cell(row(vec![words(4), words(2), words(1)]))];
            cells.push(cell(words(60)));
            cells.extend((0..count).map(|_| cell(words(1))));
            let tree = block(vec![node(two.clone(), cells)]);
            // The highest cell's text is 8.
            let edits = [
                (4, 6),
                (5, 3),
                (4, 30),
                (5, 5),
                (8, 80),
                (5, 3),
                (4, 6),
                (5, 5),
            ];
            assert_fresh(tree, &edits.map(|(at, n)| Edit::Text(at, n)))[0].clone()
        });
        for at in [2, 4, 6, 8] {
            assert_eq!(few[at], many[at], "{few:?} {many:?}");
        }
        // These lay the row or the grid out again.
        for at in [3, 5, 7] {
            assert!(many[at] - few[at] <= 38 * 3, "{few:?} {many:?}");
        }
    }
}

/// An item with a height of its own reads nothing of its row, so an edit stays in it.
#[test]
fn an_edit_stays_in_a_cell_with_a_height_of_its_own() {
    let words = |n| text(sized(px(100.), LengthValue::Auto), n);
    let mut two = grid(Display::Grid, 2);
    two.grid.columns = vec![GridTrackSize::Length(px(300.)); 2];
    let [few, many] = [2, 40].map(|count| {
        let cell = |n| node(sized(LengthValue::Auto, px(40.)), vec![words(n)]);
        let mut cells = vec![cell(2), words(12)];
        cells.extend((0..count).flat_map(|_| [cell(1), words(3)]));
        let tree = block(vec![node(two.clone(), cells)]);
        assert_fresh(tree, &[4, 2, 3, 1].map(|n| Edit::Text(3, n)))[0].clone()
    });
    assert_eq!(few[2..], many[2..]);
}

/// Two items share the room of a column by the heights of their content. The text of the first is
/// lower than its minimum, and its height shows only in the second.
#[test]
fn an_edit_below_a_minimum_shows_in_the_item_that_grows_beside_it() {
    let grows = |least_height| BoxStyle {
        flex_grow: 1.,
        flex_basis: LengthValue::Percent(0.),
        ..least(LengthValue::Auto, px(least_height))
    };
    let column = BoxStyle {
        min_size: [LengthValue::Auto, px(400.)],
        ..flex(FlexDirection::Column)
    };
    for least_height in [150., 200., 230.] {
        let items = vec![text(grows(least_height), 2), text(grows(0.), 3)];
        let edits = [12, 30, 2, 50, 12].map(|n| Edit::Text(1, n));
        assert_fresh(node(column.clone(), items), &edits);
    }
}

/// A layer that automatic margins centre over the first item of a list. After a resize, an edit
/// that keeps an item's size stays in it as where the layer has no margins.
#[test]
fn an_edit_stays_beside_a_layer_with_automatic_margins() {
    let words = |n| text(style(Display::Block), n);
    let page = |width| BoxStyle {
        size: [px(width), px(4000.)],
        ..flex(FlexDirection::Column)
    };
    let work = |margin| {
        let layer = BoxStyle {
            position: Position::Absolute,
            inset: [px(0.); 4],
            margin: [margin; 4],
            ..sized(px(20.), px(5.))
        };
        let around = BoxStyle {
            position: Position::Relative,
            ..style(Display::Block)
        };
        let mut items: Vec<_> = (0..20).map(|_| block(vec![words(3)])).collect();
        items.insert(0, node(layer, vec![]));
        let edits = [
            Edit::Style(0, page(290.)),
            Edit::Text(4, 9),
            Edit::Text(6, 2),
            Edit::Style(0, page(280.)),
            Edit::Text(4, 10),
            Edit::Text(6, 4),
            Edit::Text(4, 9),
        ];
        assert_fresh(node(page(300.), vec![node(around, items)]), &edits)[0].clone()
    };
    assert_eq!(work(LengthValue::Auto), work(px(0.)));
}

/// A box keeps its size at a share of the box around it, whose own width is its content's. A
/// text as wide as the last one is laid out alone.
#[test]
fn an_edit_shows_in_the_width_of_the_box_around_one_that_keeps_its_size() {
    let root = BoxStyle {
        size: [px(300.), LengthValue::Auto],
        ..flex(FlexDirection::Row)
    };
    let mut inner = style(Display::Block);
    inner.max_size[0] = LengthValue::Percent(0.6);
    let as_wide = LengthValue::Keyword(SizeKeyword::MaxContent);
    // Below zero, a text tells its width without its minimum.
    for (width, sign) in [(as_wide, 1), (as_wide, -1), (LengthValue::Auto, 1)] {
        let mut item = flex(FlexDirection::Row);
        item.size[0] = width;
        let item = node(item, vec![text(style(Display::Block), 6 * sign)]);
        let mut edits = vec![Edit::Style(0, root.clone()), Edit::Style(2, inner.clone())];
        edits.extend([4, 5, 5, 4].map(|n| Edit::Text(2, n * sign)));
        let [work, _] = assert_fresh(node(style(Display::Block), vec![item]), &edits);
        assert!(width != as_wide || work[5] * 2 < work[4], "{work:?}");
    }
}

/// A wrapping column lays the box out as wide as its content, then stretches it to the line. At
/// the first width the edited text takes two lines, at the second it takes one. The other text
/// keeps the width.
#[test]
fn an_edit_shows_in_the_height_of_a_box_that_is_then_stretched() {
    let words = |n| text(style(Display::Block), n);
    let column = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..flex(FlexDirection::Column)
    };
    let half = sized(LengthValue::Percent(0.5), LengthValue::Auto);
    let item = block(vec![words(4), node(half, vec![words(1)])]);
    let tree = block(vec![node(column, vec![item])]);
    let edits = [2, 3, 1, 3].map(|n| Edit::Text(5, n));
    assert_fresh(tree, &edits);
}

/// The text of a tile of fixed width in a card as wide as its content. The card is not asked for
/// its width again.
#[test]
fn an_edit_in_a_box_of_fixed_width_asks_no_width_around_it() {
    let words = |n| text(style(Display::Block), n);
    let tile = node(sized(px(130.), LengthValue::Auto), vec![words(1)]);
    let mut centered = flex(FlexDirection::Column);
    centered.align_items = AlignItems::Center;
    let mut inside = vec![tile];
    inside.extend((0..20).map(|_| block(vec![words(2)])));
    let mut card = flex(FlexDirection::Row);
    card.size[0] = LengthValue::Keyword(SizeKeyword::MaxContent);
    let card = node(card, vec![node(centered, inside)]);
    let root = node(
        BoxStyle {
            size: [px(900.), LengthValue::Auto],
            ..flex(FlexDirection::Row)
        },
        vec![card, row(vec![words(4)])],
    );
    // Box 46 is the text beside the card. Its edit records the card's width.
    let edits = [(46, 5), (4, 3), (4, 1), (4, 2)].map(|(at, n)| Edit::Text(at, n));
    let [work, _] = assert_fresh(root, &edits);
    assert!(work[2..].iter().all(|of| of * 4 < work[1]), "{work:?}");
}

/// A box that was hidden is shown, which makes the boxes around it as wide as its text. A shorter
/// text then makes them narrower. The hidden box beside them, with a box inside, is needed for
/// the records that once hid the last change.
#[test]
fn an_edit_shows_around_a_box_that_an_earlier_edit_showed() {
    let mut ends = flex(FlexDirection::Column);
    ends.align_items = AlignItems::FlexEnd;
    let mut root = ends.clone();
    root.size[0] = px(300.);
    let mut unseen = style(Display::Block);
    unseen.display = Display::None;
    // Below zero, a text tells its width without its minimum.
    for sign in [1, -1] {
        let words = |n: i32| text(style(Display::Block), n * sign);
        let mut hidden = words(7);
        let shown = hidden.0.clone();
        hidden.0.display = Display::None;
        let item = block(vec![node(ends.clone(), vec![hidden]), words(1)]);
        let tree = node(
            root.clone(),
            vec![item, node(unseen.clone(), vec![words(1)])],
        );
        let mut edits = vec![Edit::Style(3, shown)];
        edits.extend([4, 7, 4].map(|n| Edit::Text(3, n * sign)));
        assert_fresh(tree, &edits);
    }
}

/// A column of a wrapping row with a percentage as its basis and its maximum. No content raises
/// its width, so an edit in it asks nothing beside it. One of its basis or maximum shows.
#[test]
fn an_edit_stops_in_an_item_held_at_its_maximum() {
    let share = |basis: f32, max: f32| BoxStyle {
        flex_basis: LengthValue::Percent(basis),
        flex_shrink: 0.,
        size: [LengthValue::Percent(1.), px(100.)],
        max_size: [LengthValue::Percent(max), LengthValue::Auto],
        ..style(Display::Block)
    };
    let words = |n| text(style(Display::Block), n);
    let rows = (0..40).map(|_| block(vec![words(2)])).collect();
    let wrapping = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..flex(FlexDirection::Row)
    };
    let items = vec![
        node(share(0.25, 0.25), vec![words(1), words(3)]),
        node(share(0.75, 0.75), rows),
    ];
    let edits = [
        Edit::Text(3, 9),
        Edit::Text(3, 1),
        Edit::Style(2, share(0.25, 0.5)),
        Edit::Text(3, 5),
        Edit::Style(2, share(0.1, 0.5)),
        Edit::Text(3, 1),
        Edit::Style(2, share(0.25, 0.25)),
    ];
    let [work, _] = assert_fresh(block(vec![node(wrapping, items)]), &edits);
    assert!(work[1] * 8 < work[0], "{work:?}");
}

/// The column is as wide as its widest item, and lays out the row in it again at that width.
/// The row holds a box with a ratio, whose width can follow a height. The column has no height
/// of its own, so the row's does not become definite, and the row keeps its layout.
#[test]
fn a_column_without_a_height_keeps_a_row_around_a_ratio() {
    let square = BoxStyle {
        aspect_ratio: Some(AspectRatio::new(1., 1.)),
        ..style(Display::Block)
    };
    let words = |n| text(style(Display::Block), n);
    let mut inner = flex(FlexDirection::Row);
    inner.align_items = AlignItems::FlexStart;
    let inner = node(inner, vec![words(2), node(square, vec![])]);
    let wide = node(sized(px(300.), px(12.)), vec![]);
    let column = node(flex(FlexDirection::Column), vec![inner, wide]);
    let mut outer = flex(FlexDirection::Row);
    outer.position = Position::Absolute;
    let tree = block(vec![node(outer, vec![words(2), column])]);
    let edits = [(2, 3), (5, 4), (5, 1), (2, 1)].map(|(at, words)| Edit::Text(at, words));
    assert_fresh(tree, &edits);
}

/// A column of a wrapping row is measured again in the turn that laid it out, and the item in it
/// then at the height it is stretched to. The row placed the item at its content's height. The last
/// two edits, of the same size as before, still stay in the item.
#[test]
fn an_edit_stays_in_an_item_that_was_measured_after_its_layout() {
    // Words that also know their size on one line.
    let words = |n: i32| text(style(Display::Block), -n);
    let growing = |grow, least| BoxStyle {
        flex_grow: grow,
        flex_basis: LengthValue::Percent(0.),
        min_size: [px(least), LengthValue::Auto],
        ..flex(FlexDirection::Column)
    };
    let wrapping = || BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..flex(FlexDirection::Row)
    };
    let column = |children| node(flex(FlexDirection::Column), children);
    let mut picture = sized(px(32.), px(32.));
    picture.leaf_sizing = LeafSizing::Replaced {
        ratio_from_host: true,
    };
    picture.overflow = [Overflow::Clip; 2];
    let picture = Node(picture, 2313, vec![]);
    let item = column(vec![words(17), words(1), picture]);
    let mut padded = padded(12.);
    (padded.padding[0], padded.padding[2]) = (px(5.6), px(5.6));
    (padded.margin[1], padded.margin[2]) = (px(8.), px(8.));
    let padded = text(padded, -1);
    let tags = node(wrapping(), vec![words(1), padded, words(1), words(1)]);
    let mut around = wrapping();
    around.max_size[0] = px(1140.);
    around.size[0] = LengthValue::Percent(1.);
    (around.margin[1], around.margin[3]) = (LengthValue::Auto, LengthValue::Auto);
    (around.padding[1], around.padding[3]) = (px(15.), px(15.));
    around.box_sizing = BoxSizing::BorderBox;
    around.gap = [px(30.); 2];
    let columns = vec![
        node(growing(3., 300.), vec![item]),
        node(growing(1., 200.), vec![tags]),
    ];
    let page = BoxStyle {
        size: [px(1280.), px(800.)],
        ..flex(FlexDirection::Column)
    };
    let tree = node(page, vec![column(vec![node(around, columns)])]);
    // Boxes 5 and 6 are the texts of the item, 10 to 12 the first three tags.
    let edits = [(11, 3), (12, 1), (10, 2), (5, 18), (6, 1)];
    let edits = edits.map(|(at, n): (_, i32)| Edit::Text(at, -n));
    let space = ConstraintSpace::root(
        [Available::Definite(units(1280)), Available::MaxContent],
        EnvRevision(0),
    );
    let [work, _] = assert_fresh_in(space, tree, &edits);
    assert!(work[4..].iter().all(|n| n * 8 < work[3]), "{work:?}");
}

/// A column asks an item for both its content widths, then for the wider alone, and again
/// without its preferred height, which no width here depends on. The item's record holds that as
/// one question, so an edit that changes none of its sizes stops there.
#[test]
fn an_edit_stops_at_an_item_asked_for_its_widths_in_several_ways() {
    let words = |n| text(style(Display::Block), n);
    let port = || node(sized(px(50.), px(30.)), vec![words(1)]);
    let list = block((0..10).map(|_| block(vec![port()])).collect());
    let inner = node(grid(Display::Grid, 1), vec![port(), words(30), list]);
    let inside = node(centering(), vec![inner, words(2)]);
    let tree = node(wide_column(300.), vec![node(centering(), vec![inside])]);
    let [work, _] = assert_fresh(tree, &[29, 30, 29, 30].map(|words| Edit::Text(5, words)));
    assert!(work[4] * 2 < work[0], "{work:?}");
}

fn centering() -> BoxStyle {
    BoxStyle {
        align_items: AlignItems::Center,
        ..flex(FlexDirection::Column)
    }
}

/// The row, the column and the flex item in it each lay out what is in them more than once, and
/// the box asked last gets more than six questions. Its record holds them all, so an edit that
/// changes none of its sizes stops there.
#[test]
fn an_edit_stops_at_a_box_asked_more_than_six_questions() {
    let words = |n| text(style(Display::Block), n);
    let port = || node(sized(px(50.), px(30.)), vec![words(1)]);
    let list = block((0..10).map(|_| block(vec![port()])).collect());
    let growing = BoxStyle {
        flex_grow: 1.,
        flex_basis: LengthValue::Percent(0.),
        ..flex(FlexDirection::Column)
    };
    let inner = node(growing, vec![port(), words(30), list]);
    let inside = node(centering(), vec![inner, words(2)]);
    let tree = node(wide_column(300.), vec![row(vec![inside])]);
    let mut edits = vec![Edit::Style(0, wide_column(157.))];
    edits.extend([29, 30, 29, 30].map(|words| Edit::Text(5, words)));
    let [work, _] = assert_fresh(tree, &edits);
    assert!(work[5] * 4 < work[0], "{work:?}");
}

/// A row gives its first item the width of what is in it. An edit there moves the item beside,
/// also after an edit beside it or a resize, and leaves out the boxes below the row.
#[test]
fn an_edit_in_a_block_that_a_row_sizes_by_its_content_moves_the_item_beside() {
    let words = |n| text(style(Display::Block), n);
    let row = |width| BoxStyle {
        size: [px(width), LengthValue::Auto],
        ..flex(FlexDirection::Row)
    };
    let edits = [
        Edit::Text(4, 4),
        Edit::Text(5, 2),
        Edit::Text(9, 3),
        Edit::Text(4, 2),
        Edit::Style(1, row(500.)),
        Edit::Text(4, 5),
        Edit::Text(9, 1),
        Edit::Style(1, row(200.)),
        Edit::Text(4, 1),
        Edit::Text(5, 6),
    ];
    for flex_shrink in [0., 1.] {
        let item = |first| {
            let share = sized(LengthValue::Percent(0.5), px(4.));
            let shrinks = BoxStyle {
                flex_shrink,
                ..style(Display::Block)
            };
            node(shrinks, vec![block(first), node(share, vec![])])
        };
        let first = item(vec![words(3), words(1)]);
        let line = node(row(600.), vec![first, item(vec![words(2)])]);
        let below = (0..40).map(|_| words(2));
        let tree = block([line].into_iter().chain(below).collect());
        let [work, _] = assert_fresh(tree, &edits);
        assert!(
            work[1..=4].iter().all(|edit| edit * 2 < work[0]),
            "{work:?}"
        );
    }
}

/// An item's own width can keep its automatic minimum below its content (CSS Flexbox 1 §4.5). The
/// row then reads no limit for the content: an assertion fails where one is recorded.
#[test]
fn a_row_records_no_limit_that_the_content_of_an_item_is_over() {
    let held = BoxStyle {
        flex_grow: 0.5,
        flex_basis: px(0.),
        size: [LengthValue::Percent(0.5), LengthValue::Auto],
        ..column()
    };
    let words = |n| text(style(Display::Block), n);
    let item = node(held, vec![words(1), words(998)]);
    let mut centred = row(vec![item]);
    centred.0.align_items = AlignItems::Center;
    let mut grown = row(vec![centred]);
    grown.0.flex_grow = 1.;
    let tree = node(sized(px(100.), LengthValue::Auto), vec![row(vec![grown])]);
    assert_fresh(tree, &[998, 997].map(|words| Edit::Text(5, words)));
}

/// A wrapping column is wider once its height makes it wrap. The general solver asks its widths
/// before that, and the record of the answer is not the width that the box has.
#[test]
fn an_edit_beside_a_column_that_wraps_leaves_the_width_that_its_height_gave_it() {
    let columns = |flex_wrap| BoxStyle {
        flex_wrap,
        align_content: AlignContent::FlexStart,
        ..column()
    };
    let wraps = BoxStyle {
        flex_basis: px(0.),
        min_size: [LengthValue::Auto, px(0.)],
        ..columns(FlexWrap::Wrap)
    };
    let mut narrow = style(Display::Flex);
    narrow.min_size[0] = px(10.);
    let inner = node(
        wraps,
        vec![text(style(Display::Block), 1), node(narrow, vec![])],
    );
    let around = node(columns(FlexWrap::Wrap), vec![inner]);
    let hidden = node(style(Display::None), vec![text(style(Display::None), 3)]);
    let inside = vec![hidden, node(column(), vec![around])];
    let tree = node(
        wide_column(300.),
        vec![node(column(), vec![node(column(), inside)])],
    );
    assert_fresh(tree, &[4, 5, 6].map(|words| Edit::Text(4, words)));
}

/// An edit of a word measures that word alone and looks up the width of no other, however many
/// are beside it.
#[test]
#[cfg(debug_assertions)]
fn a_width_around_an_edited_row_takes_the_one_that_the_edit_found_for_it() {
    let row = |items| node(flex(FlexDirection::Row), items);
    let shrinks = BoxStyle {
        min_size: [px(0.), LengthValue::Auto],
        ..column()
    };
    let wraps = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..flex(FlexDirection::Row)
    };
    let read = |count: usize| {
        let words = (0..count).map(|_| row(vec![text(style(Display::Block), 1)]));
        let words = node(wraps.clone(), words.collect());
        let bubble = node(shrinks.clone(), vec![text(style(Display::Block), 2), words]);
        let tree = node(wide_column(300.), vec![row(vec![bubble])]);
        // The first word stands in the page, the line, the bubble, the words and its own row.
        let edits = [2, 1, 3, 1, 2, 3].map(|words| Edit::Text(6, words));
        assert_fresh(tree, &edits);
        WIDTH_ITEMS.take()
    };
    let [few, many] = [10, 30].map(read);
    assert!(few[0][0] > 10 && many[0][0] > 30, "{few:?} {many:?}");
    assert_eq!(few[1..], many[1..]);
    assert!(
        few[1..]
            .iter()
            .all(|&[items, texts]| items <= 2 && texts == 1),
        "{few:?}"
    );
}

/// While the row of 130px has a height of its own, nothing around it follows a height, and the boxes
/// around keep their layouts once they are stretched. With a minimum height instead, a stretched
/// column gives the row its height, and from that the box with a ratio its width: 100px, as in
/// Chromium. The column is as high as before, so the edit has to look at the boxes further up
/// that kept a layout, also where they were asked at a definite height for an earlier one.
#[test]
fn an_edit_shows_where_boxes_further_up_kept_their_content_height() {
    let [row, block] = [flex(FlexDirection::Row), style(Display::Block)];
    let given = BoxStyle {
        size: [px(390.), px(130.)],
        ..row.clone()
    };
    let least = BoxStyle {
        size: [px(390.), LengthValue::Auto],
        min_size: [LengthValue::Auto, px(130.)],
        ..row.clone()
    };
    let limited = BoxStyle {
        max_size: [LengthValue::Auto, px(50.)],
        ..row.clone()
    };
    let ratio = BoxStyle {
        aspect_ratio: Some(AspectRatio::new(2., 1.)),
        ..block.clone()
    };
    let high = BoxStyle {
        min_size: [LengthValue::Auto, px(130.)],
        ..column()
    };
    let page = |width| BoxStyle {
        size: [px(width), LengthValue::Auto],
        ..block.clone()
    };
    for above in [
        vec![&row, &row],
        vec![&row, &row, &row],
        vec![&row, &column(), &row],
        vec![&high, &row],
        vec![&grid(Display::Grid, 1), &block, &row],
    ] {
        let inner = node(limited.clone(), vec![node(ratio.clone(), vec![])]);
        let mut tree = node(column(), vec![node(least.clone(), vec![inner])]);
        for style in above.iter().rev() {
            tree = node((*style).clone(), vec![tree]);
        }
        let at = above.len() + 2;
        let edits = [
            Edit::Style(at, given.clone()),
            Edit::Style(0, page(100.)),
            Edit::Style(at, least.clone()),
        ];
        let tree = node(page(320.), vec![tree]);
        assert_fresh(tree.clone(), &edits);
        let after = turns(&ConstraintSpace::default(), &tree, &edits, Lay::Edited).0;
        assert_eq!(after[3][at + 1].2.width, units(100));
    }
}

/// In a column of unknown width, the least width of a text of `width: max-content` is that width
/// too, by its record as when it is asked again.
#[test]
fn an_edit_shows_in_a_text_as_wide_as_all_its_words() {
    let of_width = |keyword| {
        let mut s = style(Display::Flex);
        s.size[0] = LengthValue::Keyword(keyword);
        s
    };
    let widest = || Edit::Style(3, of_width(SizeKeyword::MaxContent));
    let column = BoxStyle {
        flex_direction: FlexDirection::Column,
        ..style(Display::Flex)
    };
    let words = text(of_width(SizeKeyword::MinContent), 4);
    let tree = node(
        style(Display::Block),
        vec![block(vec![node(column, vec![words])])],
    );
    for edits in [
        vec![widest(), Edit::Text(3, 6), Edit::Text(3, 2)],
        vec![Edit::Text(3, 2), widest(), Edit::Text(3, 5)],
    ] {
        assert_fresh_in(ConstraintSpace::default(), tree.clone(), &edits);
    }
}

/// A row shrinks such a text to its longest word.
#[test]
fn an_edit_shows_in_the_longest_word_of_a_text_as_wide_as_all_its_words() {
    let [unbroken, broken] = wrapping_columns::UNBROKEN;
    for display in [Display::Block, Display::Flex, Display::Grid] {
        let mut s = style(display);
        s.size[0] = LengthValue::Keyword(SizeKeyword::MaxContent);
        let narrow = sized(px(60.), LengthValue::Auto);
        let tree = block(vec![node(narrow, vec![row(vec![text(s, unbroken)])])]);
        let edits = [broken, unbroken, broken].map(|words| Edit::Text(3, words));
        assert_fresh(tree.clone(), &edits);
        assert_kept(&tree, &edits);
    }
}

/// The last edit lays out a box twice in one turn. The text in it keeps no answer from before the
/// edit.
#[test]
fn an_edit_leaves_no_older_answer_in_a_record() {
    let page = |w| {
        let mut s = sized(w, LengthValue::Auto);
        s.display = Display::Grid;
        s.grid.columns = vec![GridTrackSize::Length(px(60.)), GridTrackSize::Fr(2.)];
        s
    };
    let wide = text(sized(px(144.), LengthValue::Auto), 8);
    let mut held = style(Display::Block);
    held.min_size[0] = px(40.);
    let inner = node(style(Display::Flex), vec![node(held, vec![wide])]);
    let item = node(style(Display::Flex), vec![inner]);
    let root = node(
        page(LengthValue::Auto),
        vec![item, text(style(Display::Block), 1)],
    );
    let edits = [
        Edit::Text(5, 6),
        Edit::Text(4, 9),
        Edit::Style(0, page(px(140.))),
        Edit::Text(4, 5),
    ];
    assert_kept(&root, &edits);
}

/// One turn gives the root another width and edits a box in it. The resize before it waits, and is
/// recorded between the two. An answer at the earlier width is of the content before the edit.
#[test]
fn a_new_width_with_an_edit_leaves_no_answer_of_the_width_before() {
    let root = |width| Edit::Style(0, sized(px(width), LengthValue::Auto));
    // With few boxes the edit records all that waits, with many only what is around it.
    for groups in [1, 8] {
        let rows = || (0..8).map(|_| block(vec![text(style(Display::Block), 5)]));
        let page = block((0..groups).map(|_| block(rows().collect())).collect());
        let edits = [
            root(120.),
            Edit::AtOnce(vec![root(160.), Edit::Text(3, 1)]),
            Edit::Text(3, 5),
            root(120.),
        ];
        assert_fresh(page.clone(), &edits);
        assert_kept(&page, &edits);
    }
}
