//! An edit that a box of a definite size contains shows, and costs no layout above that box.
use super::*;

/// A contained edit leaves the boxes above it with a layout that holds the old one. Another
/// edit brings that layout up to date and does not lay them out again.
#[test]
fn an_edit_beside_a_contained_one_costs_what_it_does_alone() {
    let tree = || {
        let port = || {
            node(
                sized(px(50.), px(30.)),
                vec![block(vec![text(padded(0.), 1)])],
            )
        };
        let rows = (0..24).map(|_| block(vec![port(), port()])).collect();
        let list = node(flex(FlexDirection::Column), rows);
        let beside = node(sized(px(50.), px(10.)), vec![]);
        node(flex(FlexDirection::Column), vec![beside, list])
    };
    let taller = || Edit::Style(1, sized(px(50.), px(20.)));
    // The first word of the list.
    let contained = Edit::Text(6, 2);
    let alone = assert_fresh(tree(), &[taller()]);
    let after = assert_fresh(tree(), &[contained, taller()]);
    for (after, alone) in after.iter().zip(&alone) {
        assert!(after[2] <= alone[1] + 8, "{after:?} {alone:?}");
    }
}

/// As above, after an edit in each of many cells in a scroller, which gets another height.
#[test]
fn an_edit_beside_many_contained_ones_costs_what_it_does_beside_one() {
    const CELLS: usize = 40;
    let work = |edited: usize| {
        let port = BoxStyle {
            max_size: [LengthValue::Auto, LengthValue::Percent(1.)],
            ..sized(px(50.), px(30.))
        };
        let port = node(port, vec![block(vec![text(padded(0.), 1)])]);
        let cell = BoxStyle {
            flex_grow: 1.,
            flex_basis: LengthValue::Percent(0.45),
            ..flex(FlexDirection::Column)
        };
        let lines = BoxStyle {
            flex_wrap: FlexWrap::Wrap,
            ..flex(FlexDirection::Row)
        };
        let cell = node(cell, vec![port, text(padded(0.), 1)]);
        let list = node(
            flex(FlexDirection::Column),
            vec![node(lines, vec![cell; CELLS])],
        );
        let scroller = BoxStyle {
            overflow: [Overflow::Hidden, Overflow::Auto],
            flex_grow: 1.,
            flex_basis: px(0.),
            min_size: [LengthValue::Auto, px(0.)],
            ..style(Display::Block)
        };
        let page = BoxStyle {
            size: [px(200.), px(400.)],
            ..flex(FlexDirection::Column)
        };
        let beside = node(sized(px(50.), px(10.)), vec![]);
        let tree = node(page, vec![beside, node(scroller, vec![list])]);
        let mut edits: Vec<_> = (0..edited).map(|i| Edit::Text(8 + 5 * i, 2)).collect();
        edits.push(Edit::Style(1, sized(px(50.), px(20.))));
        let work = assert_fresh(tree, &edits);
        *work[0].last().unwrap()
    };
    assert!(work(CELLS) <= work(1) + 8);
}

/// Without content alignment, a block reaches under a float beside it, and the margin of its
/// first child moves it.
#[test]
fn content_alignment_moves_the_block_that_gains_or_loses_it() {
    let aligned = |align_content| BoxStyle {
        align_content,
        ..sized(LengthValue::Auto, px(10.))
    };
    let float = BoxStyle {
        float: FloatSide::Left,
        ..sized(px(20.), px(40.))
    };
    let below = BoxStyle {
        margin: [px(6.), px(0.), px(0.), px(0.)],
        ..style(Display::Block)
    };
    let (normal, center) = (AlignContent::Normal, AlignContent::Center);
    for (from, to, beside, inside) in [
        (normal, center, float, vec![]),
        (
            center,
            normal,
            style(Display::Block),
            vec![node(below, vec![])],
        ),
    ] {
        let boxes = vec![node(beside, vec![]), node(aligned(from), inside)];
        let tree = node(wide_column(100.), vec![block(boxes)]);
        assert_fresh(tree, &[Edit::Style(3, aligned(to))]);
    }
}

/// The outer block keeps an answer at each width it was laid out at.
#[test]
fn a_contained_edit_shows_at_a_width_from_before() {
    let tree = node(
        wide_column(300.),
        vec![block(vec![block(vec![block(vec![])])])],
    );
    let edits = [
        Edit::Style(0, wide_column(200.)),
        Edit::Style(3, sized(px(90.), LengthValue::Auto)),
        Edit::Style(0, wide_column(300.)),
    ];
    assert_fresh(tree, &edits);
}

/// So many boundaries held that the outer block is laid out again instead.
#[test]
fn many_contained_edits_show_at_a_width_from_before() {
    let inside = (0..160).map(|_| block(vec![block(vec![])])).collect();
    let tree = node(wide_column(300.), vec![block(inside)]);
    let mut edits = vec![Edit::Style(0, wide_column(200.))];
    edits.extend((0..160).map(|i| Edit::Style(3 + 2 * i, sized(px(90.), LengthValue::Auto))));
    edits.push(Edit::Style(0, wide_column(300.)));
    edits.push(Edit::Style(0, wide_column(200.)));
    assert_fresh(tree, &edits);
}

/// A contained edit in a list of more rows than an update visits has the list laid out again,
/// but not on every later turn.
#[test]
fn a_long_list_is_not_laid_out_again_on_every_turn_after_a_contained_edit() {
    let port = || node(sized(px(50.), px(40.)), vec![text(padded(0.), 1)]);
    let list = block((0..2400).map(|_| port()).collect());
    let items = vec![node(sized(px(50.), px(10.)), vec![]), list];
    let tree = node(grid(Display::Grid, 1), items);
    let mut edits = vec![Edit::Text(4, 2)];
    edits.extend([20., 30., 40.].map(|h| Edit::Style(1, sized(px(50.), px(h)))));
    for work in assert_fresh(tree, &edits) {
        assert!(work[4] * 10 < work[2], "{work:?}");
    }
}

/// The row is laid out again for the last edit alone: what it asked before the contained edit
/// adds nothing.
#[test]
fn an_edit_that_is_not_contained_costs_the_same_after_one_that_was() {
    let words = |n| text(padded(0.), n);
    let port = || node(sized(px(50.), px(40.)), vec![words(1)]);
    let tree = || {
        let items = (0..8).map(|_| block(vec![port(), words(1)])).collect();
        block(vec![node(sized(px(50.), px(10.)), vec![]), row(items)])
    };
    let taller = || Edit::Style(1, sized(px(50.), px(30.)));
    let alone = assert_fresh(tree(), &[taller(), Edit::Text(6, 3)]);
    let edits = [
        Edit::Text(5, 2),
        taller(),
        Edit::Text(5, 1),
        Edit::Text(6, 3),
    ];
    let after = assert_fresh(tree(), &edits);
    for (after, alone) in after.iter().zip(&alone) {
        assert!(after[4] <= alone[2] + 8, "{after:?} {alone:?}");
    }
}

/// A line that wraps inside a box of fixed width changes heights and no width. The turn before
/// asked the boxes above for their widths again, and laid them out as they stood.
#[test]
fn a_text_that_wraps_shows_after_a_turn_that_asked_for_widths() {
    let wide = |width| BoxStyle {
        size: [width, LengthValue::Auto],
        ..flex(FlexDirection::Row)
    };
    let tree = || {
        let port = node(wide(px(60.)), vec![text(padded(0.), 1)]);
        let narrow = node(wide(px(30.)), vec![row(vec![port])]);
        row(vec![row(vec![narrow])])
    };
    let auto = || Edit::Style(2, wide(LengthValue::Auto));
    for above in [
        Edit::Style(0, style(Display::Block)),
        Edit::Style(0, wide(px(30.))),
        Edit::Style(1, wide(px(30.))),
    ] {
        let edits = [auto(), above, Edit::Text(5, 3)];
        assert_fresh_in(ConstraintSpace::default(), tree(), &edits);
        assert_fresh(tree(), &edits);
    }
}

/// The second edit asks the 60px box for its own height again and for no more, as the row has not
/// changed. The third asks it for the row's height alone, and the row above still holds the other.
#[test]
fn a_text_that_wraps_shows_in_a_box_last_asked_for_its_row_s_height() {
    let port = |width, above, words| {
        let size = [px(width), LengthValue::Auto];
        node(BoxStyle { size, ..above }, vec![text(padded(0.), words)])
    };
    let line = || flex(FlexDirection::Row);
    let items = node(
        style(Display::None),
        vec![port(60., line(), 1), port(90., line(), 3)],
    );
    let first = block(vec![port(90., style(Display::Block), 1)]);
    let edits = [
        Edit::Style(5, line()),
        Edit::Text(9, 1),
        Edit::Text(4, 3),
        Edit::Text(7, 3),
    ];
    assert_fresh(block(vec![row(vec![first, items])]), &edits);
}

/// The boundary held two levels below a block that is placed again as it stands.
#[test]
fn a_contained_edit_shows_in_a_box_that_is_placed_again() {
    let end = |width| BoxStyle {
        align_items: AlignItems::FlexEnd,
        ..wide_column(width)
    };
    let inside = block(vec![block(vec![]), hidden(vec![])]);
    let tree = node(end(300.), vec![block(vec![block(vec![inside])])]);
    let edits = [
        Edit::Style(4, style(Display::None)),
        Edit::Style(0, end(310.)),
    ];
    assert_fresh(tree, &edits);
}

/// The item is placed from an earlier layout of the row, made for a measure.
#[test]
fn a_contained_edit_shows_where_an_earlier_layout_is_read_again() {
    let flexible = BoxStyle {
        flex_basis: px(0.),
        ..least(LengthValue::Auto, px(0.))
    };
    let inside = node(flexible, vec![block(vec![]), hidden(vec![])]);
    let row = |flex_direction| BoxStyle {
        size: [px(300.), LengthValue::Auto],
        ..flex(flex_direction)
    };
    let tree = node(
        row(FlexDirection::RowReverse),
        vec![text(padded(0.), 1), node(column(), vec![inside])],
    );
    let edits = [
        Edit::Style(4, style(Display::None)),
        Edit::Style(0, row(FlexDirection::Row)),
    ];
    assert_fresh(tree, &edits);
}

/// The item's accepted layout answers another question than the one the row placed it by.
#[test]
fn a_contained_edit_shows_when_a_row_becomes_a_column() {
    let above = BoxStyle {
        padding: [px(0.), px(0.), px(2.), px(0.)],
        ..style(Display::Block)
    };
    let item = row(vec![block(vec![block(vec![]), hidden(vec![])])]);
    let tree = block(vec![row(vec![node(above, vec![]), item])]);
    let edits = [
        Edit::Style(5, style(Display::None)),
        Edit::Style(1, column()),
    ];
    assert_fresh_in(ConstraintSpace::default(), tree, &edits);
}

/// The turn's first edit stops at the block round it, so the outer block keeps its epoch. The
/// second gives the outer block a width that it is given again after the rollback.
#[test]
fn a_contained_edit_that_is_rolled_back_leaves_no_answer() {
    let outer = block(vec![block(vec![block(vec![])])]);
    let tree = block(vec![node(wide_column(300.), vec![outer])]);
    let narrower = || Edit::Style(1, wide_column(200.));
    let contained = Edit::Style(4, sized(px(90.), LengthValue::Auto));
    assert_fresh(
        tree,
        &[Edit::Undone(vec![contained, narrower()]), narrower()],
    );
}

/// The first edit lays the item out again, while its row still holds its height from before. The
/// boxes around it have few children, so the fast path looks at those again. The second edit changes
/// no line.
#[test]
fn a_contained_edit_costs_little_after_one_that_was_not() {
    let words = |n| text(padded(0.), n);
    let port = || node(sized(px(50.), px(30.)), vec![words(1)]);
    let list = node(flex(FlexDirection::Column), vec![port(), words(3), port()]);
    let item = BoxStyle {
        flex_grow: 3.,
        flex_basis: LengthValue::Percent(0.),
        min_size: [px(300.), LengthValue::Auto],
        ..flex(FlexDirection::Column)
    };
    let inside = row(vec![node(item, vec![list, words(2)])]);
    let tree = node(flex(FlexDirection::Column), vec![words(2), inside]);
    let [whole, _] = assert_fresh(tree, &[Edit::Text(10, 9), Edit::Text(7, 2)]);
    assert!(whole[1] * 3 < whole[0] * 2, "{whole:?}");
    assert!(whole[2] * 10 < whole[0], "{whole:?}");
}
