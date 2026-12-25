//! The rows and columns of a grid share its free space again when the content of one changes.
use super::*;

/// Two columns, whose rows share what a height of 60 leaves.
fn root(s: BoxStyle, heights: &[f32]) -> Node {
    let item = |&height| {
        let content = node(sized(LengthValue::Auto, px(height)), vec![]);
        node(style(Display::Block), vec![content])
    };
    node(s, heights.iter().map(item).collect())
}

/// The new content is as tall as its row was, which had grown to that by its share.
#[test]
fn content_as_tall_as_its_stretched_row_takes_from_the_other_rows() {
    let base = grid(Display::Grid, 2);
    let tall = BoxStyle {
        size: [LengthValue::Auto, px(60.)],
        ..base.clone()
    };
    let least = BoxStyle {
        min_size: [LengthValue::Auto, px(60.)],
        ..base
    };
    let mut dense = tall.clone();
    dense.grid_container.auto_flow.packing = GridPacking::Dense;
    // The rows are 26 and 34, then 32 and 28.
    for s in [tall.clone(), least, dense] {
        let root = root(s, &[10., 14., 22., 0.]);
        assert_fresh(root, &[Edit::Style(4, sized(LengthValue::Auto, px(26.)))]);
    }
    // The row in the middle is as tall as its content, and takes no share. The others are 21 and
    // 29, then 24.5 and 25.5.
    let mut fixed = tall;
    fixed.grid.rows = vec![
        GridTrackSize::Auto,
        GridTrackSize::Length(px(10.)),
        GridTrackSize::Auto,
    ];
    let root = root(fixed, &[10., 14., 10., 10., 22., 0.]);
    assert_fresh(root, &[Edit::Style(4, sized(LengthValue::Auto, px(21.)))]);
}

/// The new content is as wide as its column was, which had grown to that by its share. The columns
/// are 120 and 200, then 160 each, as in Chromium and Firefox.
#[test]
fn content_as_wide_as_its_stretched_column_takes_from_the_other_columns() {
    let mut s = style(Display::Grid);
    s.grid.columns = vec![GridTrackSize::Auto; 2];
    s.grid.rows = vec![GridTrackSize::Length(px(16.)); 2];
    let items = [1, 2, 1, 3].map(|words| text(style(Display::Block), words));
    assert_fresh(node(s, items.into()), &[Edit::Text(3, 3)]);
}

/// The second column is 120 wide while an item in it spans an implicit one as well, then 240, as in
/// Chromium and Firefox.
#[test]
fn an_item_that_leaves_an_implicit_column_takes_the_column_away() {
    let mut s = style(Display::Grid);
    s.grid.columns = vec![GridTrackSize::Length(px(80.)), GridTrackSize::Auto];
    let mut placed = style(Display::Block);
    placed.grid_item.placement[0] = [GridLine::Line(2), GridLine::Span(2)];
    let mut root = root(s, &[10.; 7]);
    root.2.push(node(style(Display::Block), vec![]));
    root.2.push(node(placed, vec![]));
    assert_fresh(root, &[Edit::Style(16, style(Display::Block))]);
}

/// The first item leaves the second row, which is then 10 high instead of 30, as in Chromium and
/// Firefox.
#[test]
fn an_item_that_spans_one_row_less_takes_its_height_from_the_next_row() {
    let height = |h| sized(LengthValue::Auto, px(h));
    let item = |s| node(s, vec![node(height(10.), vec![])]);
    for flow in [GridPacking::Dense, GridPacking::Sparse] {
        let mut s = grid(Display::Grid, 2);
        s.grid_container.auto_flow.packing = flow;
        let mut tall = height(60.);
        tall.grid_item.placement[1][0] = GridLine::Span(2);
        let mut second = style(Display::Block);
        second.grid_item.placement[0][0] = GridLine::Line(2);
        let auto = || style(Display::Block);
        let items = [tall, auto(), second, auto(), auto()].map(item);
        assert_fresh(node(s, items.into()), &[Edit::Style(1, height(10.))]);
    }
}

/// The baseline of a row is that of the item aligned to its baseline, or else of its first or
/// last item.
#[test]
fn an_item_that_leaves_the_baseline_no_longer_gives_the_grid_its_own() {
    let plain = style(Display::Block);
    let styles = [AlignSelf::Baseline, AlignSelf::LastBaseline].map(|align| {
        let (mut own, mut in_grid) = (plain.clone(), plain.clone());
        own.align_self = align;
        in_grid.grid_item.align_self = GridAlignment::Standard(align);
        [own, in_grid]
    });
    for aligned in styles.into_iter().flatten() {
        let item = |i| match i {
            5 => text(plain.clone(), 1),
            _ => node(plain.clone(), vec![]),
        };
        let edits = [&aligned, &plain, &aligned, &plain].map(|s| Edit::Style(5, s.clone()));
        // The place of the text beside the grid shows the baseline.
        for align in [AlignItems::Baseline, AlignItems::LastBaseline] {
            let mut row = style(Display::Flex);
            row.align_items = align;
            let mut s = grid(Display::Grid, 3);
            s.size[0] = px(240.);
            let grid = node(s, (0..6).map(item).collect());
            let root = node(row, vec![grid, text(plain.clone(), 1)]);
            assert_fresh(root, &edits);
        }
    }
}

/// Its rows give a box with a ratio a width, and so the columns, once its height is definite.
#[test]
fn a_grid_that_stretches_a_ratio_has_no_natural_height() {
    let mut ratio = style(Display::Block);
    ratio.aspect_ratio = Some(AspectRatio::new(3., 1.));
    for (item, natural) in [(style(Display::Block), true), (ratio, false)] {
        let mut tree = SimpleTree::default();
        let s = grid(Display::Grid, 2);
        let grid = tree.insert(None, s.clone());
        tree.insert(Some(grid), item);
        let arena = FragmentArena::default();
        assert_eq!(natural_height_item(&tree, &arena, grid, &s), natural);
    }
}

/// The widest text of the first column gets shorter. A box as wide as the longest word of its text
/// does not hold the column at 120, though that text is 120 wide in one line. The columns are 80
/// each, as in Chromium.
#[test]
fn a_box_as_wide_as_its_longest_word_does_not_hold_its_column() {
    let mut s = BoxStyle {
        size: [px(160.), LengthValue::Auto],
        ..style(Display::Grid)
    };
    s.grid.columns = vec![GridTrackSize::Auto; 2];
    s.grid.rows = vec![GridTrackSize::Length(px(48.)); 3];
    let word = sized(
        LengthValue::Keyword(SizeKeyword::MinContent),
        LengthValue::Auto,
    );
    let limited = BoxStyle {
        max_size: [
            LengthValue::Keyword(SizeKeyword::MinContent),
            LengthValue::Auto,
        ],
        ..style(Display::Block)
    };
    let line = |words| text(style(Display::Block), words);
    let around = |s| node(s, vec![line(3)]);
    for word in [around(word.clone()), around(limited), text(word, 3)] {
        let long = around(style(Display::Block));
        let items = vec![long, line(1), line(1), line(1), word, line(1)];
        assert_fresh(node(s.clone(), items), &[Edit::Text(2, 1)]);
    }
}

/// `align-content` puts space before the first row and between the rows, so an edited row
/// alone in its row starts where the browsers have it, not at the edge or a gap from the next.
#[test]
fn an_edited_row_stays_where_align_content_puts_it() {
    for align in [
        AlignContent::End,
        AlignContent::Center,
        AlignContent::SpaceBetween,
        AlignContent::SpaceEvenly,
    ] {
        for size in [[px(200.), LengthValue::Auto], [LengthValue::Auto, px(200.)]] {
            let mut rows = grid(Display::Grid, 1);
            rows.align_content = align;
            [rows.size[1], rows.min_size[1]] = size;
            rows.grid.rows = vec![GridTrackSize::Length(px(20.)); 5];
            let item = || node(style(Display::Block), vec![text(style(Display::Block), 1)]);
            let tree = node(rows, (0..5).map(|_| item()).collect());
            for row in 0..5 {
                assert_fresh(block(vec![tree.clone()]), &[Edit::Text(3 + 2 * row, 30)]);
            }
        }
    }
}

/// The general solver gives the widths of a box whose lines are packed in reverse. An edit in
/// it moves the columns, though no other size shows it: the rows have given heights.
#[test]
fn the_widths_of_a_box_the_fast_path_declines_size_its_column_after_an_edit() {
    let reverse = |words| {
        let s = BoxStyle {
            flex_wrap: FlexWrap::WrapReverse,
            ..flex(FlexDirection::Row)
        };
        node(s, vec![text(style(Display::Block), words)])
    };
    for columns in [
        [GridTrackSize::Auto, GridTrackSize::Fr(1.)],
        [GridTrackSize::Fr(1.), GridTrackSize::Fr(1.)],
        [GridTrackSize::MaxContent, GridTrackSize::Auto],
    ] {
        let mut s = sized(px(200.), px(60.));
        s.display = Display::Grid;
        s.grid.columns = columns.to_vec();
        s.grid.rows = vec![GridTrackSize::Length(px(30.)); 2];
        let around = block(vec![reverse(1)]);
        let line = text(style(Display::Block), 1);
        let tree = node(s, vec![around, line, reverse(2)]);
        let edits = [(3, 3), (3, 1), (6, 4), (6, 1), (3, 2)];
        assert_fresh(tree, &edits.map(|(at, words)| Edit::Text(at, words)));
    }
}
