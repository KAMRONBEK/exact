//! A containing block that loses a positioned box as it gains another box, and so lays out
//! as many as before. What it asked the box that left counts no more. Nor does it where the run
//! that laid out the box in its new container was given up, or where a box above it was hidden.
use super::*;

/// 0 root > { 1 list > { 2 row, 3 wrapper > 4 popup > 5 text, 6 hidden box }, 7 hidden row }
fn page() -> Node {
    let popup = node(positioned(Position::Absolute), vec![text(shown(), 3)]);
    let wrapper = node(shown(), vec![popup]);
    let list = vec![text(shown(), 2), wrapper, node(hidden(), vec![])];
    node(shown(), vec![node(shown(), list), text(hidden(), 2)])
}

fn shown() -> BoxStyle {
    style(Display::Block)
}

fn hidden() -> BoxStyle {
    style(Display::None)
}

fn positioned(position: Position) -> BoxStyle {
    BoxStyle {
        position,
        ..shown()
    }
}

/// `left` takes the popup from the root in the turn that shows the row. After the other
/// turns the host has the boxes of a fresh layout.
fn as_the_row_comes(left: Edit, then: Vec<Edit>) {
    let mut edits = vec![Edit::AtOnce(vec![left, Edit::Style(7, shown())])];
    edits.extend(then);
    assert_fresh(page(), &edits);
}

#[test]
fn a_hidden_popup_is_shown_in_the_flow() {
    as_the_row_comes(Edit::Style(4, hidden()), vec![Edit::Style(4, shown())]);
}

#[test]
fn a_popup_in_a_hidden_box_enters_the_flow() {
    as_the_row_comes(
        Edit::Style(3, hidden()),
        vec![Edit::Style(4, shown()), Edit::Style(3, shown())],
    );
}

#[test]
fn a_popup_in_a_hidden_box_gets_another_containing_block() {
    as_the_row_comes(
        Edit::Style(3, hidden()),
        vec![Edit::AtOnce(vec![
            Edit::Style(3, positioned(Position::Relative)),
            Edit::Text(5, 1),
        ])],
    );
}

#[test]
fn a_popup_moved_into_a_hidden_box_enters_the_flow() {
    as_the_row_comes(
        Edit::Move(4, 6, 0),
        vec![Edit::Style(4, shown()), Edit::Style(6, shown())],
    );
}

/// The box around the popup is taken out before the popup moves, so the popup is in no box when it
/// does. A fresh tree moves it first, as a box taken out there takes along what is inside.
#[test]
fn a_popup_whose_box_was_taken_out_enters_the_flow() {
    let [out, moved] = [Edit::Remove(3), Edit::Move(4, 6, 0)];
    let turns_from = |first: [&Edit; 2]| {
        let mut turn = first.map(Edit::clone).to_vec();
        turn.push(Edit::Style(7, shown()));
        [
            Edit::AtOnce(turn),
            Edit::Style(4, shown()),
            Edit::Style(6, shown()),
        ]
    };
    let (edits, fresh) = (turns_from([&out, &moved]), turns_from([&moved, &out]));
    for how in [Lay::HandedOver, Lay::Edited, Lay::EditedInSteps] {
        let edited = turns(&in_width(320), &page(), &edits, how).0;
        for n in 1..=edits.len() {
            let fresh = turns(&in_width(320), &page(), &fresh[..n], Lay::Fresh).0;
            assert_eq!(edited[n], fresh[0], "edit {n}");
        }
    }
}

/// The box in the row is laid out twice, first to find the row's height. The root then declines the
/// other text for its automatic margin, and the records of the run go. The first layout of the box
/// must go with them: it holds the text in the popup, which the next edit changes.
#[test]
fn a_fixed_text_enters_the_flow_in_a_run_that_is_given_up() {
    let mut grows = positioned(Position::Relative);
    grows.flex_grow = 2.;
    grows.margin[0] = px(-3.);
    let mut popup = flex(FlexDirection::Row);
    popup.position = Position::Absolute;
    let popup = node(popup, vec![text(positioned(Position::Fixed), 5)]);
    let mut centered = positioned(Position::Absolute);
    centered.margin[1] = LengthValue::Auto;
    let root = BoxStyle {
        position: Position::Relative,
        ..sized(px(300.), LengthValue::Auto)
    };
    let row = row(vec![node(grows, vec![popup])]);
    let tree = node(root, vec![text(centered, 4), block(vec![row])]);
    let edits = [Edit::Style(6, shown()), Edit::Text(6, 3)];
    assert_fresh_in(ConstraintSpace::default(), tree, &edits);
}

/// One turn hides a box around the popup, not a child of the root, and makes the grid in the popup
/// higher, so that no box asks for the popup's new layout. An edit in the grid then goes on to the
/// popup. The record that says otherwise shows by a debug assertion alone.
#[test]
fn an_edit_in_a_hidden_box_reaches_a_popup_that_kept_its_layout() {
    let grid = |width| BoxStyle {
        size: [width, LengthValue::Auto],
        ..style(Display::Grid)
    };
    let popup = BoxStyle {
        inset: [LengthValue::Auto, px(8.), px(8.), px(8.)],
        ..positioned(Position::Absolute)
    };
    let grids = vec![node(grid(LengthValue::Auto), vec![text(shown(), 3)])];
    let around = node(shown(), vec![node(popup, grids)]);
    let page = node(shown(), vec![node(shown(), vec![around])]);
    let hides = vec![Edit::Style(2, hidden()), Edit::Style(4, grid(px(20.)))];
    let edits = [
        Edit::AtOnce(hides),
        Edit::Text(5, 2),
        Edit::Style(2, shown()),
        Edit::Text(5, 7),
    ];
    assert_fresh(page, &edits);
}

/// Without a hidden box, the box around the popup has asked for the popup's new layout, and the
/// records in it stand: an edit that changes no size there stops below the popup.
#[test]
fn an_edit_stays_in_a_popup_whose_new_layout_was_asked_for() {
    let popup = BoxStyle {
        inset: [LengthValue::Auto, px(8.), px(8.), px(8.)],
        ..positioned(Position::Absolute)
    };
    let of_height = |height| sized(LengthValue::Auto, px(height));
    let panels = vec![node(of_height(50.), vec![text(shown(), 3)])];
    let around = node(shown(), vec![node(popup, panels)]);
    let page = node(shown(), vec![node(shown(), vec![around])]);
    let edits = [
        Edit::Style(4, of_height(90.)),
        Edit::Text(5, 4),
        Edit::Text(5, 3),
    ];
    let spent = assert_fresh(page, &edits);
    assert_eq!(spent[0][2], spent[0][3]);
}

/// A row that is shown again and only measured has asked its items anew for their widths alone. An
/// edit in an item still has to change the item's layout.
#[test]
fn an_edit_in_an_item_of_a_row_shown_again_reaches_the_text() {
    let held = BoxStyle {
        size: [px(90.), px(50.)],
        ..flex(FlexDirection::Row)
    };
    let mut item = grid(Display::Grid, 0);
    item.size[0] = px(80.);
    item.min_size[0] = px(0.);
    item.flex_basis = LengthValue::Percent(0.);
    let item = node(item, vec![block(vec![text(style(Display::Block), 5)])]);
    let mut wraps = column();
    wraps.flex_wrap = FlexWrap::Wrap;
    let around = row(vec![
        block(vec![]),
        node(held.clone(), vec![item, node(wraps, vec![])]),
    ]);
    let root = node(
        sized(px(300.), LengthValue::Auto),
        vec![block(vec![around])],
    );
    let edits = [
        Edit::Style(4, style(Display::None)),
        Edit::Style(4, held),
        Edit::Style(1, flex(FlexDirection::Row)),
        Edit::Text(7, 6),
    ];
    assert_fresh(root, &edits);
}
