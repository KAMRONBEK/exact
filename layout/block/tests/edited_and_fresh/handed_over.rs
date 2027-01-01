//! Edits after which the fast paths hand a box to the general solvers.
use super::*;

/// At the height of its content the grid has one row of 30px, and its other two items get rows of
/// their own. At that same height, given by the row around it, three rows of 30px fit. An edit of
/// the text beside it leaves them there.
#[test]
fn an_edit_beside_a_grid_that_changes_at_its_content_height_keeps_its_rows() {
    let mut rows = style(Display::Grid);
    rows.grid_container.auto_repeat[1] = Some(GridAutoRepeat {
        at: 0,
        tracks: vec![GridTrackSize::Length(px(30.))],
        fit: false,
    });
    let items = (0..3).map(|_| node(sized(px(20.), px(35.)), vec![]));
    let tree = node(
        style(Display::Block),
        vec![node(
            flex(FlexDirection::Row),
            vec![node(rows, items.collect()), text(style(Display::Block), 2)],
        )],
    );
    let edits = [1, 3, 2, 40, 2].map(|words| Edit::Text(6, words));
    assert_fresh(tree.clone(), &edits);
    let after = turns(&in_width(320), &tree, &edits[..1], Lay::HandedOver).0;
    let tops = [3, 4, 5].map(|at| after[1][at].1.y.raw() as f32 / 64.);
    assert_eq!(tops, [0., 30., 60.]);
}

/// A row of a wrapping column and of a block with a text. The edit lays out the column by itself,
/// then the row lays it out again within an answer of the general solver.
#[test]
fn a_column_handed_over_after_its_own_question_keeps_its_records() {
    let own = |s, words| Node(s, words, vec![]);
    let mut column = flex(FlexDirection::Column);
    column.flex_wrap = FlexWrap::Wrap;
    let mut half = style(Display::Block);
    half.min_size[1] = LengthValue::Percent(0.5);
    let inner = row(vec![
        node(column.clone(), vec![own(half, 9)]),
        block(vec![own(style(Display::Block), 3)]),
    ]);
    let page = row(vec![node(column, vec![inner])]);
    let edits = [12, 3, 12].map(|words| Edit::Text(6, words));
    assert_kept_in(&in_width(120), Lay::HandedOver, &page, &edits);
    assert_fresh_in(in_width(120), page, &edits);
}

/// The general solver records at once what it asked of a box that the run around it had laid out
/// before and records later.
#[test]
fn a_box_handed_over_keeps_the_records_of_its_last_layout() {
    let own = |s, words| Node(s, words, vec![]);
    let mut column = flex(FlexDirection::Column);
    column.flex_wrap = FlexWrap::Wrap;
    let mut start = flex(FlexDirection::Row);
    start.align_items = AlignItems::Start;
    let mut low = style(Display::Block);
    low.size[1] = px(10.);
    let mut wide = style(Display::Block);
    wide.size[0] = px(100.);
    let inner = node(
        start,
        vec![
            node(column, vec![node(wide, vec![]), own(low, 5)]),
            block(vec![own(style(Display::Block), 3)]),
        ],
    );
    let grid = node(style(Display::Grid), vec![inner]);
    let page = block(vec![block(vec![row(vec![grid])])]);
    let edits = [3, 9, 5].map(|words| Edit::Text(7, words));
    assert_kept_in(&in_width(160), Lay::HandedOver, &page, &edits);
    assert_fresh_in(in_width(160), page, &edits);
}

/// The second edit patches the layout of the innermost column at its content height, and the general
/// solver then lays that column out at half the height of the one around it. A longer text changes
/// neither, and the column keeps the later one.
#[test]
fn a_column_handed_over_after_a_patch_keeps_the_records_of_its_last_layout() {
    let inner = BoxStyle {
        align_items: AlignItems::FlexStart,
        ..column()
    };
    let half = BoxStyle {
        size: [LengthValue::Auto, LengthValue::Percent(0.5)],
        flex_basis: LengthValue::Percent(0.),
        ..inner.clone()
    };
    let low = BoxStyle {
        size: [LengthValue::Auto, px(40.)],
        ..column()
    };
    let inside = vec![
        block(vec![node(sized(LengthValue::Auto, px(16.)), vec![])]),
        node(sized(px(130.), px(4.)), vec![]),
        text(style(Display::Block), 1),
    ];
    let outer = node(column(), vec![node(column(), vec![node(inner, inside)])]);
    let edits = [Edit::Style(4, half), Edit::Style(2, low), Edit::Text(8, 2)];
    assert_fresh(block(vec![row(vec![outer])]), &edits);
}

/// A resize takes the place of one that waits, and that one's layouts are gone when the resize is
/// recorded.
#[test]
fn a_resize_after_an_undone_one_is_recorded_without_the_layouts_of_the_first() {
    let own = |words| Node(style(Display::Block), words, vec![]);
    let nested = |boxes, inner| (0..boxes).fold(inner, |inner, _| block(vec![inner]));
    let page_of = |width| BoxStyle {
        size: [width, LengthValue::Auto],
        ..grid(Display::Grid, 1)
    };
    let mut scrolled = grid(Display::Grid, 2);
    scrolled.size[1] = LengthValue::Percent(1.);
    scrolled.overflow = [Overflow::Auto; 2];
    let page = block(vec![
        nested(5, block(vec![])),
        node(scrolled, vec![block(vec![])]),
        nested(3, own(2)),
        nested(3, own(2)),
    ]);
    let edits = [
        Edit::AtOnce(vec![
            Edit::Text(16, 5),
            Edit::Add(6, sized(px(20.), px(9.))),
        ]),
        Edit::Style(0, page_of(LengthValue::Auto)),
        Edit::Undone(vec![Edit::Style(0, page_of(px(200.)))]),
        Edit::Text(12, 9),
    ];
    assert_kept_by(Lay::HandedOver, &page, &edits);
    assert_fresh(page, &edits);
}

/// A turn takes the table around a block away and then puts the block, which has no parent now, in
/// another box. The next edit hands the block over, and its record names the table that is gone.
#[test]
fn a_box_handed_over_can_have_lost_the_table_that_asked_for_it() {
    let table = || style(Display::Table);
    let low = || sized(px(20.), px(9.));
    let page = block(vec![node(table(), vec![block(vec![])]), block(vec![])]);
    let edits = [
        Edit::Add(2, table()),
        Edit::AtOnce(vec![Edit::Remove(1), Edit::Move(2, 3, 0)]),
        Edit::Add(2, low()),
    ];
    let moved = block(vec![node(table(), vec![]), node(low(), vec![])]);
    let new = block(vec![block(vec![moved])]);
    let last = |page: &Node, edits: &[Edit], how| {
        let boxes = turns(&in_width(320), page, edits, how).0.pop().unwrap();
        let places = boxes
            .into_iter()
            .map(|(_, at, size, more)| (at, size, more));
        places.collect::<Vec<_>>()
    };
    for how in [Lay::Edited, Lay::EditedInSteps, Lay::HandedOver] {
        assert_eq!(last(&page, &edits, how), last(&new, &[], Lay::Fresh));
    }
}
