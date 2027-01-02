//! Grid items with children that fit their content, as the buttons at the ends of a header do.
//! An edit in one stops there while the item keeps its width.
use super::*;

const TEXT: usize = 3;
const BOX: usize = 4;

fn fitted(align: AlignSelf, display: Display) -> BoxStyle {
    BoxStyle {
        grid_item: GridItemStyle {
            justify_self: GridAlignment::Standard(align),
            ..Default::default()
        },
        ..style(display)
    }
}

/// The item at the start can be 150px wide where the columns share 300px.
fn page(columns: [&GridTrackSize; 2]) -> Node {
    let of_width = |width| node(sized(px(width), px(10.)), vec![]);
    let content = vec![text(style(Display::Block), 2), of_width(20.)];
    let start = node(fitted(AlignSelf::Start, Display::Block), content);
    let end = node(fitted(AlignSelf::End, Display::Flex), vec![of_width(24.)]);
    let mut grid = style(Display::Grid);
    grid.grid.columns = columns.map(Clone::clone).into();
    let grid = node(grid, vec![start, end]);
    node(sized(px(300.), LengthValue::Auto), vec![grid])
}

fn columns() -> [GridTrackSize; 3] {
    let from_zero = (GridTrackSize::Length(px(0.)), GridTrackSize::Fr(1.));
    let from_zero = GridTrackSize::MinMax(Box::new(from_zero));
    [GridTrackSize::Fr(1.), from_zero, GridTrackSize::Auto]
}

fn holds(width: f32) -> Edit {
    Edit::Style(BOX, sized(px(width), px(10.)))
}

/// The text is narrower than its room, or breaks into lines in it. The box is narrower than the
/// text, or wider than the text, than half of the grid and than the grid.
#[test]
fn a_fitted_item_follows_each_width_that_its_content_gets() {
    let widths = [20., 149., 150., 151., 290., 310.];
    for columns in columns()
        .each_ref()
        .map(|first| columns().map(|last| [first.clone(), last]))
    {
        for [first, last] in &columns {
            for words in [1, 2, 20] {
                let mut edits = vec![Edit::Text(TEXT, words)];
                for from in widths {
                    edits.extend(widths.iter().flat_map(|&to| [holds(from), holds(to)]));
                }
                let narrow = Edit::Style(0, sized(px(200.), LengthValue::Auto));
                edits.insert(9, narrow);
                edits.push(Edit::Text(TEXT, 3));
                assert_fresh(page([first, last]), &edits);
            }
        }
    }
}

/// Each of four columns gets 1/256px less than 120px and the margin of `item`, which is in the one
/// that is rounded up to that.
fn in_a_column_over_its_share(item: BoxStyle, words: i32) -> Node {
    let mut row = style(Display::Grid);
    row.grid.columns = vec![GridTrackSize::Fr(1.); 4].into();
    let LengthValue::Px(margin) = item.margin[3] else {
        unreachable!()
    };
    let width = px(4. * (120. + margin) - 1. / 64.);
    let mut items = vec![node(style(Display::Block), vec![]); 4];
    items[1] = node(item, vec![text(style(Display::Block), words)]);
    node(sized(width, LengthValue::Auto), vec![node(row, items)])
}

/// A word of 120px is over the share of its column, so the others share what it leaves.
#[test]
fn the_columns_follow_a_word_over_the_share_of_its_column() {
    let [one_word, three_words] = wrapping_columns::UNBROKEN;
    for align in [AlignSelf::Start, AlignSelf::Center, AlignSelf::End] {
        for margin in [0., 20.] {
            let mut item = fitted(align, Display::Block);
            item.margin[3] = px(margin);
            let root = in_a_column_over_its_share(item, three_words);
            assert_fresh_in(in_width(600), root, &[Edit::Text(4, one_word)]);
        }
    }
}

/// With a minimum of its own, its content does not hold the column.
#[test]
fn an_edit_stops_at_a_fitted_item_with_a_minimum_over_the_share_of_its_column() {
    let mut item = fitted(AlignSelf::Start, Display::Block);
    item.min_size[0] = px(0.);
    let root = in_a_column_over_its_share(item, 4);
    let edits = [5, 6, 5].map(|words| Edit::Text(4, words));
    let [work, _] = assert_fresh_in(in_width(600), root, &edits);
    assert!(work[2..].iter().all(|&work| work < 30), "{work:?}");
}

/// The column is as wide as the text on one line. The margin takes a tenth of that, so the text
/// breaks in the rest. A longer text breaks too, and still makes the column wider.
#[test]
fn a_column_follows_a_text_that_breaks_beside_a_margin_in_percent() {
    let mut row = style(Display::Grid);
    row.justify_content = JustifyContent::Center;
    let mut item = fitted(AlignSelf::Center, Display::Block);
    item.margin[3] = LengthValue::Percent(0.1);
    let content = vec![text(style(Display::Block), 4)];
    let root = node(row, vec![node(item, content)]);
    assert_fresh(root, &[5, 6, 3].map(|words| Edit::Text(2, words)));
}

/// A text that is aligned itself has no boxes in it, and its own width follows each edit.
#[test]
fn a_fitted_text_follows_its_words_in_columns_that_do_not() {
    let [share, from_zero, _] = columns();
    for column in [share, from_zero] {
        let mut grid = style(Display::Grid);
        grid.grid.columns = vec![column; 2].into();
        let item = |align| text(fitted(align, Display::Block), 1);
        let items = [AlignSelf::Start, AlignSelf::End].map(item);
        let root = node(
            sized(px(300.), LengthValue::Auto),
            vec![node(grid, items.into())],
        );
        let edits = [2, 3, 1, 9, 3, 2, 12, 1].map(|words| Edit::Text(2, words));
        assert_fresh(root, &edits);
    }
}

/// Also right after a resize. A column of `1fr` is at least as wide as its content, so this is not
/// so of a text that breaks in it.
#[test]
fn an_edit_that_keeps_the_width_of_a_fitted_item_stops_there() {
    let [share, from_zero, _] = columns();
    for (column, words) in [(&share, 2), (&from_zero, 2), (&from_zero, 20)] {
        let wide = Edit::Style(0, sized(px(340.), LengthValue::Auto));
        let text = Edit::Text(TEXT, words);
        let edits = [text, holds(21.), holds(22.), wide, holds(23.), holds(24.)];
        let [work, _] = assert_fresh(page([column, column]), &edits);
        for edit in [2, 3, 5, 6] {
            assert!(work[edit] < 30, "edit {edit} of {work:?} lays out the grid");
        }
    }
}
