//! An edit that changes only how far its content reaches out of the boxes around it.
use super::*;

/// The single edits in `edit`, each with whether a layout follows it.
pub fn singly(edit: &Edit) -> Vec<(Option<&Edit>, bool)> {
    let (Edit::Undone(all) | Edit::Together(all) | Edit::AtOnce(all)) = edit else {
        return vec![(Some(edit), true)];
    };
    let mut single: Vec<_> = all.iter().flat_map(singly).collect();
    if let (Edit::AtOnce(_), Some((_, before))) = (edit, single.split_last_mut()) {
        before.iter_mut().for_each(|edit| edit.1 = false);
    }
    single
}

/// A box 20px high around a text, which reaches below it once it has more than a line.
fn held(words: i32) -> Node {
    node(
        sized(px(20.), px(20.)),
        vec![text(style(Display::Block), words)],
    )
}

fn reaching(words: i32) -> Node {
    block(vec![block(vec![held(words)])])
}

fn column_of(inside: Vec<Node>) -> Node {
    node(column(), inside)
}

fn containers() -> [BoxStyle; 5] {
    let mut lines = flex(FlexDirection::Row);
    lines.flex_wrap = FlexWrap::Wrap;
    [
        style(Display::Block),
        flex(FlexDirection::Column),
        lines,
        grid(Display::Grid, 1),
        grid(Display::GridLanes, 1),
    ]
}

/// The list reaches as far as before, until its last row gets shorter.
#[test]
fn a_row_of_a_long_list_reaches_further() {
    for container in containers() {
        let both = [held(1), block(vec![held(1)])];
        // The general solver lays out a list with a box as wide as its longest word.
        for (row, general) in both
            .iter()
            .cloned()
            .flat_map(|row| [(row.clone(), false), (row, true)])
        {
            let mut list = rows(17);
            if general {
                list[0].0.size[0] = LengthValue::Keyword(SizeKeyword::MinContent);
            }
            let last = 38 + row.2.len() + row.2[0].2.len();
            list.extend([row, node(sized(px(20.), px(60.)), vec![])]);
            let page = block(vec![column_of(vec![node(container.clone(), list)])]);
            let text = |words| Edit::Text(last - 1, words);
            let last = |height| Edit::Style(last, sized(px(20.), px(height)));
            // Once an edit has laid the list out, a later one resumes that layout.
            for edits in [
                vec![text(3), last(5.), text(1), text(5)],
                vec![last(50.), text(3), last(5.), text(1), last(50.)],
                vec![
                    last(50.),
                    text(3),
                    Edit::Undone(vec![text(1), last(5.)]),
                    last(5.),
                ],
            ] {
                assert_fresh(page.clone(), &edits);
            }
        }
    }
}

/// Up to the first box that clips, and to a scroll container, which scrolls to there.
#[test]
fn a_text_reaches_further_in_boxes_that_clip_scroll_and_move() {
    for overflow in [Overflow::Visible, Overflow::Clip, Overflow::Hidden] {
        for direction in [Direction::Ltr, Direction::Rtl] {
            for position in [Position::Static, Position::Relative, Position::Sticky] {
                let mut outer = sized(px(100.), px(40.));
                (outer.overflow, outer.writing.direction) = ([overflow; 2], direction);
                let mut moved = style(Display::Block);
                (moved.position, moved.inset[0]) = (position, px(-7.));
                let inner = node(moved, vec![reaching(1), reaching(2)]);
                let page = block(vec![node(outer, vec![block(vec![inner])]), reaching(1)]);
                assert_fresh(page, &[9, 1, 20, 2].map(|words| Edit::Text(7, words)));
            }
        }
    }
}

#[test]
fn grid_lanes_reach_no_further_than_their_box_after_a_new_item_and_a_lower_maximum() {
    let item = || sized(LengthValue::Auto, px(5.));
    let mut lanes = grid(Display::GridLanes, 2);
    lanes.min_size[1] = px(20.);
    let page = block(vec![node(lanes.clone(), vec![node(item(), vec![])])]);
    (lanes.min_size[1], lanes.max_size[1]) = (LengthValue::Auto, px(8.));
    let edits = vec![Edit::Add(1, item()), Edit::Style(1, lanes)];
    assert_fresh(page, &[Edit::AtOnce(edits)]);
}

/// The edit lays out the boxes inside the one that holds its height, and none above it.
#[cfg(debug_assertions)]
#[test]
fn an_edit_that_reaches_further_lays_out_no_box_above() {
    let asked = |depth: usize, beside: usize| {
        let mut inside = reaching(1);
        for _ in 0..depth {
            let mut all = vec![inside];
            all.extend(rows(beside));
            inside = block(all);
        }
        let page = block(vec![inside]);
        QUESTIONS.take();
        assert_fresh(page, &[3, 1, 9].map(|words| Edit::Text(depth + 4, words)));
        QUESTIONS.take()
    };
    // The text, the box around it and the one that is 20px high.
    for (depth, beside) in [(1, 1), (6, 1), (3, 20)] {
        let asked = asked(depth, beside);
        assert!(asked[1..].iter().all(|&boxes| boxes <= 3), "{asked:?}");
    }
}

/// The column is laid out once, from its layout before the turn, however long it is.
#[test]
fn a_text_reaches_further_beside_another_edit_in_a_long_column() {
    // Each card has a text in a box of a given height, and one that gives the card its height.
    let card = || block(vec![held(1), text(style(Display::Block), 2)]);
    // Either text of the next card, or of one before.
    for second in [4 + 2, 4 + 3, -8 + 2, -8 + 3] {
        let work = [20, 60, 200].map(|cards: usize| {
            // 0 and 1 are around the cards of four boxes each.
            let first = 2 + 4 * (cards / 2);
            let second = first.strict_add_signed(second);
            let edits = [5, 9, 2, 12].map(|words| {
                let both = [first + 2, second].map(|text| Edit::Text(text, words));
                Edit::AtOnce(both.to_vec())
            });
            let list = column_of(vec![card(); cards]);
            let [work, _] = assert_fresh(block(vec![list]), &edits);
            // After the first edit, which records the column.
            work[2..].to_vec()
        });
        assert!(work.iter().all(|w| *w == work[0]), "{second}: {work:?}");
    }
}

/// A line reaches further below its baseline than a box that stands on it.
#[test]
fn a_box_in_a_line_reaches_further_than_the_line() {
    let mut inline = held(1);
    inline.0.display = Display::InlineBlock;
    let around = node(sized(px(50.), px(5.)), vec![inline]);
    let page = block(vec![block(vec![around])]);
    assert_fresh(page, &[9, 1, 20, 2].map(|words| Edit::Text(4, words)));
}

/// The positions a box can leave from, and each way to leave: `at` and what is inside it.
fn leaving(at: usize, elsewhere: usize, gone: bool) -> Vec<(BoxStyle, Vec<Edit>)> {
    let positions = [
        (Position::Static, FloatSide::None),
        (Position::Static, FloatSide::Left),
        (Position::Relative, FloatSide::None),
        (Position::Fixed, FloatSide::None),
        (Position::Absolute, FloatSide::None),
    ];
    let all = positions.map(|(position, float)| {
        let mut shown = style(Display::Block);
        (shown.position, shown.float) = (position, float);
        let (mut hidden, mut other) = (shown.clone(), shown.clone());
        hidden.display = Display::None;
        other.position = match position {
            Position::Absolute => Position::Static,
            _ => Position::Absolute,
        };
        let mut ways = vec![
            Edit::Move(at, elsewhere, 0),
            Edit::Move(at, 1, 0),
            Edit::Style(at, hidden),
            Edit::Style(at, other),
        ];
        if gone {
            ways.push(Edit::Remove(at));
        }
        (shown, ways)
    });
    all.into()
}

/// Lays out `first`, then `leave` with a longer text before or after it, in the same turn and
/// in the next.
fn assert_leaves(page: &Node, first: Edit, text: usize, leave: &[Edit], undone: bool) {
    for before in [true, false] {
        let mut both = leave.to_vec();
        both.insert(if before { 0 } else { leave.len() }, Edit::Text(text, 9));
        let turn = vec![first.clone(), Edit::AtOnce(both)];
        let after = Edit::Text(text, 1);
        assert_fresh(page.clone(), &[&turn[..], &[after.clone()]].concat());
        assert_fresh(page.clone(), &[Edit::Together(turn.clone()), after.clone()]);
        if undone {
            assert_fresh(page.clone(), &[Edit::Undone(turn), after]);
        }
    }
}

/// The box that places both is laid out after the text, and until then places what left.
#[test]
fn a_text_reaches_further_while_a_box_beside_it_leaves() {
    let mut around = style(Display::Block);
    around.position = Position::Relative;
    for old in [true, false] {
        // 0, 1 `around`, 2 to 5 the text in its boxes, 6 the box of the one that leaves.
        let (at, elsewhere) = if old { (7, 8) } else { (8, 7) };
        for (leaves, ways) in leaving(at, elsewhere, true) {
            let beside = if old {
                vec![node(leaves.clone(), vec![])]
            } else {
                vec![]
            };
            let inside = vec![reaching(1), block(beside)];
            let page = block(vec![node(around.clone(), inside), block(vec![])]);
            let first = if old {
                Edit::Text(5, 3)
            } else {
                Edit::Add(6, leaves)
            };
            for way in ways {
                let undone = old && !matches!(way, Edit::Remove(_));
                assert_leaves(&page, first.clone(), 5, &[way], undone);
            }
        }
    }
}

/// The box that placed it can be gone as well.
#[test]
fn a_text_reaches_further_in_a_box_that_leaves() {
    let mut around = style(Display::Block);
    around.position = Position::Relative;
    // 0, 1 `around`, 2, 3 the one that leaves, 4 to 7 the text in its boxes.
    for (leaves, ways) in leaving(3, 8, false) {
        let inside = block(vec![node(leaves, vec![reaching(1)])]);
        let page = block(vec![node(around.clone(), vec![inside]), block(vec![])]);
        for way in ways {
            let moves_out = matches!(way, Edit::Move(_, 8, _));
            assert_leaves(&page, Edit::Text(7, 3), 7, &[way.clone()], true);
            if moves_out {
                assert_leaves(&page, Edit::Text(7, 3), 7, &[way, Edit::Remove(2)], false);
            }
        }
    }
}
