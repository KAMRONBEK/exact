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
