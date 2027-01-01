//! A table cell with a width, on a page that breaks its own lines. A word wider than that width makes
//! the column wider (CSS 2.2 §17.5.2.2).
use super::added_columns::{breaking_its_own_lines, turn, widths};
use super::*;

/// A table with one cell of 20 px in a box, in another that is as wide as its content. Returns
/// those two, the table and the text of the cell.
fn page(around: BoxStyle, inside: BoxStyle, text: BoxStyle, words: &str) -> Page {
    let mut table = block();
    exact_layout_grid::set_table_tracks(1, [2.; 2], &mut table);
    let mut cell = block();
    cell.size[0] = LengthValue::Px(20.);
    exact_layout_grid::set_part_sizes(BoxPart::TableCell, &CalcTable::default(), &mut cell);
    let mut tree = SimpleTree::default();
    let page = tree.insert(None, block());
    let around = tree.insert(Some(page), around);
    let inside = tree.insert(Some(around), inside);
    let table = tree.insert(Some(inside), table);
    let cell = tree.insert(Some(table), cell);
    let text = tree.insert(Some(cell), text);
    tree.set_text(text, words.into());
    let boxes = [around, inside, table, text];
    (breaking_its_own_lines(tree), page, boxes)
}

type Page = (LayoutSession, NodeKey, [NodeKey; 4]);

fn fitted() -> BoxStyle {
    let mut fitted = block();
    fitted.size[0] = LengthValue::Keyword(SizeKeyword::FitContent);
    fitted
}

fn shown_as(display: Display) -> BoxStyle {
    BoxStyle { display, ..block() }
}

#[test]
fn a_word_wider_than_its_cell_widens_the_boxes_around_the_table() {
    for resized in [false, true] {
        let new = |words| {
            let mut around = block();
            around.position = Position::Absolute;
            page(around, shown_as(Display::Flex), block(), words)
        };
        let (mut job, root, boxes) = new("abcd ab");
        turn(&mut job, root, 320, |_| ());
        if resized {
            turn(&mut job, root, 300, |job| {
                job.txn_set_text(boxes[3], "abcde ab".into())
            });
        }
        for words in ["ab ab", "abcdefgh abc", "a"] {
            turn(&mut job, root, 300, |job| {
                job.txn_set_text(boxes[3], words.into())
            });
            let (mut fresh, root, same) = new(words);
            turn(&mut fresh, root, 300, |_| ());
            assert_eq!(widths(&job, boxes), widths(&fresh, same), "{words}");
        }
    }
}

/// The box around the table becomes a grid with a percentage padding.
#[test]
fn a_shorter_text_in_a_cell_narrows_the_boxes_around_a_new_grid() {
    let mut grid = shown_as(Display::Grid);
    grid.padding[1] = LengthValue::Percent(0.05);
    let mut unbroken = block();
    unbroken.min_size[0] = LengthValue::Keyword(SizeKeyword::MaxContent);
    let before = BoxStyle {
        display: Display::Block,
        ..grid.clone()
    };
    let (mut job, root, boxes) = page(fitted(), before, unbroken.clone(), "abcde a abcd");
    turn(&mut job, root, 150, |_| ());
    turn(&mut job, root, 150, |job| {
        job.txn_set_style(boxes[1], grid.clone())
    });
    turn(&mut job, root, 150, |job| {
        job.txn_set_text(boxes[3], "ab ab abc a".into())
    });
    let (mut fresh, root, same) = page(fitted(), grid.clone(), unbroken, "ab ab abc a");
    turn(&mut fresh, root, 150, |_| ());
    assert_eq!(widths(&job, boxes), widths(&fresh, same));
}

#[test]
fn a_shorter_text_in_a_cell_narrows_the_boxes_around_the_table() {
    let new = |words| page(fitted(), shown_as(Display::Flex), block(), words);
    let (mut job, root, boxes) = new("abcd ab");
    turn(&mut job, root, 150, |_| ());
    turn(&mut job, root, 150, |job| {
        job.txn_set_text(boxes[3], "ab ab".into())
    });
    let (mut fresh, root, same) = new("ab ab");
    turn(&mut fresh, root, 150, |_| ());
    assert_eq!(widths(&job, boxes), widths(&fresh, same));
}
