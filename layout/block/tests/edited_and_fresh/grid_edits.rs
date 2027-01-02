//! Edits that change the columns or the rows of a grid, though the edited content is no larger than
//! the cell that it was in.
use super::grid_tracks::at;
use super::*;

/// The `1fr` column takes what the least width of the item over both, 250, needs beside the least
/// width of the automatic one. That is the edited content, or a word of 40. The columns are 130 and
/// 270 with content of 120, and 210 and 190 with 10.
#[test]
fn a_narrower_least_width_in_an_automatic_column_widens_the_flexible_one() {
    let block = || style(Display::Block);
    let content = |width| sized(px(width), px(10.));
    for [flexible, auto] in [[1, 2], [2, 1]] {
        let mut grid = sized(px(400.), LengthValue::Auto);
        grid.display = Display::Grid;
        grid.grid.columns = vec![GridTrackSize::Fr(1.), GridTrackSize::Auto];
        if auto == 1 {
            grid.grid.columns.reverse();
        }
        let mut wide = at(block(), 1, 2);
        wide.min_size[0] = px(250.);
        let items = vec![
            node(wide, vec![]),
            node(at(block(), auto, 1), vec![text(block(), 9)]),
            node(at(block(), flexible, 1), vec![]),
            node(at(block(), auto, 1), vec![node(content(120.), vec![])]),
        ];
        let edits = [10., 120., 119.].map(|width| Edit::Style(6, content(width)));
        assert_fresh(node(grid, items), &edits);
    }
}

/// The shares of 6,689 units are whole numbers of them, with what is left carried on. An unchanged
/// item as wide as the third column, which has a carried unit, holds it at that width once no wider
/// one does. The fourth then begins a unit earlier.
#[test]
fn an_unchanged_item_holds_the_unit_that_its_column_was_given() {
    let units = |units: i32| px(units as f32 / 64.);
    let block = || style(Display::Block);
    let mut grid = sized(units(6_689), LengthValue::Auto);
    grid.display = Display::Grid;
    grid.grid.columns = [1., 1., 1., 2.].map(GridTrackSize::Fr).into();
    grid.grid_container.auto_tracks[1] = vec![GridTrackSize::Length(px(40.))];
    let least = |line, width| {
        let mut item = at(block(), line, 1);
        item.min_size[0] = units(width);
        node(item, vec![])
    };
    let content = |width| sized(units(width), px(10.));
    let items = vec![
        least(4, 2_676),
        least(3, 1_337),
        node(at(block(), 3, 1), vec![]),
        node(at(block(), 1, 2), vec![]),
        node(at(block(), 1, 1), vec![node(content(1_338), vec![])]),
    ];
    assert_fresh(node(grid, items), &[Edit::Style(6, content(64))]);
}

/// An item over so many rows around a box of a height. `clipped`, its minimum is lower than that.
fn around(rows: u32, clipped: bool, height: f32) -> Node {
    let mut s = style(Display::Block);
    s.grid_item.placement[1][0] = GridLine::Span(rows);
    if clipped {
        s.overflow = [Overflow::Hidden; 2];
    }
    node(s, vec![node(sized(LengthValue::Auto, px(height)), vec![])])
}

/// The same, with content that reads the height of the rows.
fn reads_rows(mut item: Node) -> Node {
    item.2[0].0.max_size[1] = LengthValue::Percent(1.);
    item
}

/// Two columns of one width, whose items are packed so.
fn packed(packing: GridPacking) -> BoxStyle {
    let mut s = grid(Display::Grid, 2);
    s.grid_container.auto_flow.packing = packing;
    s
}

/// The new content is as tall as its row was, which had grown to that for the item over two rows.
/// The rows are 40 each, then 50 and 30.
#[test]
fn content_as_tall_as_its_row_leaves_less_to_an_item_over_several() {
    let mut items = vec![around(2, false, 80.)];
    items.extend([20., 20., 10., 10.].map(|height| around(1, false, height)));
    let edits = [40., 20.].map(|height| Edit::Style(4, sized(LengthValue::Auto, px(height))));
    assert_fresh(node(packed(GridPacking::Dense), items), &edits);
}

/// An item stays as tall as the two rows that it is over, but its minimum raises them. The grid is
/// 60 high, then 70, and beside a flexible row 90.
#[test]
fn a_minimum_raises_the_rows_that_an_item_is_over() {
    let least = |clipped| {
        let mut s = around(2, clipped, 40.).0;
        s.min_size[1] = px(40.);
        s
    };
    let flexible = vec![GridTrackSize::Auto, GridTrackSize::Fr(1.)];
    for (rows, clipped, after) in [
        (vec![], true, around(2, false, 40.).0),
        (vec![], true, least(true)),
        (flexible, false, least(false)),
    ] {
        let mut s = packed(GridPacking::Dense);
        s.grid.rows = rows;
        let wide = || {
            let mut item = around(1, false, 10.);
            item.0.grid_item.placement[0][0] = GridLine::Span(2);
            item
        };
        let before = around(2, clipped, 40.);
        let edits = [after, before.0.clone()].map(|s| Edit::Style(1, s));
        let items = vec![reads_rows(before), around(1, true, 30.), wide(), wide()];
        assert_fresh(node(s, items), &edits);
    }
}

/// Rows without room for all their content share the height from their minimums on, and an edit
/// changes these though the content is as tall as its row.
#[test]
fn rows_too_low_for_their_content_share_a_height_again() {
    let clips = |clips| Edit::Style(1, around(1, clips, 50.).0);
    let grows = |height| Edit::Style(2, sized(LengthValue::Auto, px(height)));
    for packing in [GridPacking::Sparse, GridPacking::Dense] {
        let page = |s: BoxStyle, clipped, height| {
            let mut items = vec![around(1, clipped, height)];
            items.extend([80.; 3].map(|height| around(1, true, height)));
            node(s, items)
        };
        let mut low = packed(packing);
        low.size[1] = px(100.);
        low.align_content = AlignContent::Start;
        // The rows are 50 each, then 75 and 25.
        assert_fresh(page(low.clone(), true, 50.), &[clips(false), clips(true)]);
        // They are 72.5 and 27.5, then 80 and 20.
        assert_fresh(page(low.clone(), false, 45.), &[grows(72.5), grows(45.)]);
        // A height that is only a limit, or a minimum as well.
        for least in [LengthValue::Auto, px(100.)] {
            let mut limited = low.clone();
            limited.size[1] = LengthValue::Auto;
            limited.min_size[1] = least;
            limited.max_size[1] = px(100.);
            assert_fresh(page(limited, true, 50.), &[clips(false), clips(true)]);
        }
        // The rows are 50, 50 and 20, then 75, 25 and 20: the last one holds its content.
        low.size[1] = px(120.);
        low.align_content = AlignContent::Normal;
        let mut page = page(low, true, 50.);
        let last = || reads_rows(around(1, false, 20.));
        page.2.extend([last(), last()]);
        assert_fresh(page, &[clips(false), clips(true)]);
    }
}

/// The edited item is over two rows and gets as tall as both. The second row holds no other item
/// but takes a part of the height, as the item beside the first can be lower than its content.
#[test]
fn an_item_as_tall_as_its_rows_shares_its_height_among_them_again() {
    let least = |height| {
        let mut item = around(1, false, 120.);
        item.0.min_size[1] = px(height);
        item
    };
    let mut wide = style(Display::Block);
    wide.grid_item.placement[0][0] = GridLine::Span(2);
    for beside in [around(1, true, 120.), least(0.), least(60.)] {
        for [from, to] in [[10., 125.], [0., 120.], [40., 140.], [10., 120.]] {
            let mut items = vec![around(2, false, from), beside.clone()];
            items.extend(vec![node(wide.clone(), vec![]); 2]);
            let edits = [to, from].map(|h| Edit::Style(2, sized(LengthValue::Auto, px(h))));
            assert_fresh(node(packed(GridPacking::Dense), items), &edits);
        }
    }
}

/// The item over a `max-content` and an `auto` row gets a lower least height, but its content
/// stays as tall as both rows.
#[test]
fn an_item_with_a_lower_least_height_shares_its_height_among_its_rows_again() {
    let content = node(sized(LengthValue::Auto, px(80.)), vec![]);
    let whole = sized(LengthValue::Auto, LengthValue::Percent(1.));
    let empty = |span| {
        let mut s = style(Display::Block);
        s.grid_item.placement[0][0] = GridLine::Span(span);
        node(s, vec![])
    };
    let tracks = [GridTrackSize::MaxContent, GridTrackSize::Auto];
    for rows in [tracks.to_vec(), tracks.into_iter().rev().collect()] {
        let mut grid = packed(GridPacking::Dense);
        grid.grid.rows = rows;
        let item = around(2, false, 0.).0;
        let mut lower = item.clone();
        lower.min_size[1] = px(0.);
        let items = vec![
            node(item, vec![node(whole.clone(), vec![content.clone()])]),
            empty(1),
            empty(1),
            empty(2),
        ];
        for lower in [lower, around(2, true, 0.).0] {
            assert_fresh(node(grid.clone(), items.clone()), &[Edit::Style(1, lower)]);
        }
    }
}

/// Three columns that the width of the grid gives, and automatic rows.
fn given_columns(items: Vec<Node>) -> Node {
    let mut grid = sized(px(300.), LengthValue::Auto);
    grid.display = Display::Grid;
    let share =
        GridTrackSize::MinMax((GridTrackSize::Length(px(0.)), GridTrackSize::Fr(1.)).into());
    grid.grid.columns = vec![share; 3];
    node(grid, items)
}

/// The edited item takes another number of cells, or none, so those after it move to other cells
/// without an edit of their own.
#[test]
fn items_move_to_the_cells_that_an_edited_one_leaves_them() {
    let item = |span, height| {
        let mut s = sized(LengthValue::Auto, px(height));
        s.grid_item.placement[0][0] = GridLine::Span(span);
        s
    };
    let mut hidden = item(1, 20.);
    hidden.display = Display::None;
    let mut last = item(1, 20.);
    last.order = 1;
    let heights = [20., 30., 20., 10., 40., 20., 50.];
    let items = heights.map(|height| node(item(1, height), vec![]));
    let edits = [
        item(2, 30.),
        item(1, 30.),
        hidden,
        item(3, 5.),
        last,
        item(1, 20.),
    ];
    let edits = edits.map(|s| Edit::Style(2, s));
    assert_fresh(given_columns(items.into()), &edits);
}

/// The row is as tall as the edited item, then as the tallest of the others, which nothing kept.
#[test]
fn a_row_falls_to_its_next_tallest_item() {
    let content = |height| sized(LengthValue::Auto, px(height));
    let item = |height| node(style(Display::Block), vec![node(content(height), vec![])]);
    let heights = [20., 90., 35., 10., 40., 20., 50.];
    let edits = [30., 35., 90., 0., 36.].map(|height| Edit::Style(4, content(height)));
    assert_fresh(given_columns(heights.map(item).into()), &edits);
}

/// What an edit is charged that gives the content of the fourth item of 60 another height. Laid out
/// again, the grid costs more than its items are many.
fn charge(grid: BoxStyle, item: impl Fn(usize) -> BoxStyle) -> u32 {
    let content = |height| sized(LengthValue::Auto, px(height));
    let items = (0..60).map(|i| {
        let mut s = item(i);
        if i == 3 {
            // A stretched item of a row of a given height keeps the edit to itself.
            s.align_self = AlignSelf::Start;
        }
        node(s, vec![node(content(20.), vec![])])
    });
    let edits = [30., 10.].map(|height| Edit::Style(9, content(height)));
    let page = block(vec![node(grid, items.collect())]);
    let [work, _] = assert_fresh(page, &edits);
    work[1].max(work[2])
}

/// Three columns that follow from the width of the grid.
fn shares() -> BoxStyle {
    grid(Display::Grid, 3)
}

fn least(min: GridTrackSize, max: GridTrackSize) -> GridTrackSize {
    GridTrackSize::MinMax((min, max).into())
}

#[test]
fn an_edit_lays_out_one_row_of_a_grid_whose_rows_stand_apart() {
    let length = |v| GridTrackSize::Length(px(v));
    let mut lengths = shares();
    lengths.grid.columns[0] = length(60.);
    lengths.grid.columns[1] = GridTrackSize::Length(LengthValue::Percent(0.25));
    let mut flexible = shares();
    flexible.grid.columns[1] = GridTrackSize::Fr(1.);
    let mut given = shares();
    given.grid_container.auto_tracks[1] = vec![length(25.), length(40.)];
    let mut held = given.clone();
    held.size[1] = px(900.);
    let mut mixed = shares();
    mixed.grid.rows = vec![length(25.), GridTrackSize::Auto];
    let mut dense = shares();
    dense.grid_container.auto_flow.packing = GridPacking::Dense;
    for (name, grid) in [
        ("shares", shares()),
        ("lengths", lengths),
        ("1fr", flexible),
        ("given rows", given),
        ("given rows in a height", held),
        ("given and automatic rows", mixed),
        ("dense", dense),
    ] {
        let work = charge(grid, |_| style(Display::Block));
        assert!(work <= 50, "{name}: {work}");
    }
}

/// One thing in each ties the rows or the columns to other items.
#[test]
fn an_edit_lays_out_a_grid_again_whose_items_share_its_space() {
    let length = |v| GridTrackSize::Length(px(v));
    let with = |change: &dyn Fn(&mut BoxStyle)| {
        let mut grid = shares();
        change(&mut grid);
        grid
    };
    let grids = [
        ("auto", with(&|g| g.grid.columns[1] = GridTrackSize::Auto)),
        ("height", with(&|g| g.size[1] = px(900.))),
        ("least height", with(&|g| g.min_size[1] = px(100.))),
        ("greatest height", with(&|g| g.max_size[1] = px(900.))),
        (
            "row up to a height",
            with(&|g| g.grid_container.auto_tracks[1] = vec![least(length(10.), length(50.))]),
        ),
    ];
    for (name, grid) in grids {
        let work = charge(grid, |_| style(Display::Block));
        assert!(work > 60, "{name}: {work}");
    }
    let items: [(_, fn(usize, &mut BoxStyle)); 3] = [
        ("over rows", |i, s| {
            s.grid_item.placement[1][0] = GridLine::Span(if i == 58 { 2 } else { 1 })
        }),
        ("dense and wide", |i, s| {
            s.grid_item.placement[0][0] = GridLine::Span(if i == 59 { 2 } else { 1 })
        }),
        ("named rows", |i, s| {
            let [row, column] = [19 - i / 3, i % 3].map(|line| GridLine::Line(line as i32 + 1));
            (s.grid_item.placement[0][0], s.grid_item.placement[1][0]) = (column, row);
        }),
    ];
    for (name, change) in items {
        let mut grid = shares();
        if name == "dense and wide" {
            grid.grid_container.auto_flow.packing = GridPacking::Dense;
        }
        let work = charge(grid, |i| {
            let mut s = style(Display::Block);
            change(i, &mut s);
            s
        });
        assert!(work > 60, "{name}: {work}");
    }
}

/// Two columns of items with content of these heights, the first two in the edited row.
fn rows_of(change: impl Fn(usize, &mut BoxStyle), heights: &[f32]) -> Node {
    let items = heights.iter().enumerate().map(|(i, &height)| {
        let mut s = style(Display::Block);
        change(i, &mut s);
        node(s, vec![node(sized(LengthValue::Auto, px(height)), vec![])])
    });
    node(grid(Display::Grid, 2), items.collect())
}

/// The edited row ends where the next one starts, which an item in that one does not always show.
#[test]
fn a_row_ends_where_the_next_one_starts() {
    let content = |height| sized(LengthValue::Auto, px(height));
    let edits = [30., 5., 70.].map(|height| Edit::Style(2, content(height)));
    let heights = [20., 10., 10., 50., 20., 20.];
    // Centered in a row of 50, 20 below its start.
    let centered = |i, s: &mut BoxStyle| {
        if i == 2 {
            s.align_self = AlignSelf::Center;
        }
    };
    // 15 below the start of the row, on the baseline of the item beside it.
    let on_a_line = |i, s: &mut BoxStyle| {
        if i == 2 || i == 3 {
            s.align_self = AlignSelf::Baseline;
        }
        if i == 3 {
            s.padding[0] = px(15.);
        }
    };
    // No item shows the start of the next row. One shows that of the row after it.
    let hidden = |i, s: &mut BoxStyle| {
        if i == 2 || i == 3 {
            s.align_self = AlignSelf::End;
        }
    };
    let changes: [&dyn Fn(usize, &mut BoxStyle); 3] = [&centered, &on_a_line, &hidden];
    for change in changes {
        assert_fresh(rows_of(change, &heights), &edits);
    }
    let mut page = rows_of(on_a_line, &heights);
    for item in &mut page.2[2..4] {
        item.2 = vec![text(style(Display::Block), -1)];
    }
    assert_fresh(page, &edits);
}

/// The rows of the template after the last item are part of the height of the grid.
#[test]
fn the_last_row_with_items_ends_before_the_empty_ones() {
    let mut page = rows_of(|_, _| (), &[20., 10., 20., 10.]);
    let given = GridTrackSize::Length(px(30.));
    page.0.grid.rows = vec![GridTrackSize::Auto, GridTrackSize::Auto, given];
    let edits = [30., 5.].map(|height| Edit::Style(6, sized(LengthValue::Auto, px(height))));
    assert_fresh(page, &edits);
}

/// The edited item stands alone in its row, so only its own place shows where the row starts.
#[test]
fn an_item_with_another_margin_keeps_the_start_of_its_row() {
    let mut page = rows_of(|_, _| (), &[20., 10., 20., 10.]);
    page.0.grid.columns.truncate(1);
    let edits = [12., 0., 7.].map(|margin| {
        let mut s = style(Display::Block);
        s.margin[0] = px(margin);
        Edit::Style(5, s)
    });
    assert_fresh(page, &edits);
}

/// The content of the first item is 60 high in a row of 10, which shows once the grid is lower.
#[test]
fn content_that_leaves_its_row_overflows_a_grid_that_gets_lower() {
    let mut page = rows_of(|_, _| (), &[60., 10., 90., 10.]);
    page.0.grid.rows = vec![GridTrackSize::Length(px(10.))];
    let edits = [5., 90., 20.].map(|height| Edit::Style(6, sized(LengthValue::Auto, px(height))));
    assert_fresh(page, &edits);
}

/// Every second item is in the first row, and the others in the second.
#[test]
fn a_row_of_named_items_is_as_tall_as_the_tallest_of_them() {
    let named = |i, s: &mut BoxStyle| {
        let [row, column] = [i % 2, i / 2].map(|line| GridLine::Line(line as i32 + 1));
        (s.grid_item.placement[0][0], s.grid_item.placement[1][0]) = (column, row);
    };
    let page = rows_of(named, &[60., 20., 40., 20.]);
    let edits = [10., 50., 0.].map(|height| Edit::Style(2, sized(LengthValue::Auto, px(height))));
    assert_fresh(page, &edits);
}

/// Four texts in two rows of a given height. The edits move the line of the one with the number.
fn lines_after(change: impl Fn(&mut [Node]), edited: usize) {
    let words = |top| {
        let mut s = style(Display::Block);
        s.padding[0] = px(top);
        text(s, -1)
    };
    let mut items = [2., 4., 6., 8.].map(|top| node(style(Display::Block), vec![words(top)]));
    change(&mut items);
    let mut page = node(grid(Display::Grid, 2), items.into());
    page.0.grid_container.auto_tracks[1] = vec![GridTrackSize::Length(px(60.))];
    let edits = [20., 0., 11.].map(|top| Edit::Style(edited, words(top).0));
    assert_fresh(page, &edits);
}

/// The first and the last row give the grid its baselines: by an item on a baseline before
/// another, and by the second item where the first is a projected subgrid without content.
#[test]
fn a_grid_takes_its_baselines_from_the_same_items_after_an_edit() {
    let first = |items: &mut [Node]| items[1].0.align_self = AlignSelf::Baseline;
    lines_after(first, 2);
    let last = |items: &mut [Node]| items[2].0.align_self = AlignSelf::LastBaseline;
    lines_after(last, 8);
    let projected = |items: &mut [Node]| {
        items[0] = node(style(Display::Grid), vec![]);
        items[0].0.grid_container.projected_subgrid = true;
    };
    lines_after(projected, 3);
}

/// Content that leaves its row, which has a given height, and then the grid.
#[test]
fn content_that_leaves_its_row_shows_below_the_grid() {
    let mut page = rows_of(|_, s| s.align_self = AlignSelf::Start, &[10.; 6]);
    page.0.grid_container.auto_tracks[1] = vec![GridTrackSize::Length(px(20.))];
    let edits = [30., 90., 15.].map(|height| Edit::Style(6, sized(LengthValue::Auto, px(height))));
    assert_fresh(page, &edits);
}

/// The item is as wide as its content, which has to be measured first.
#[test]
fn an_item_at_the_start_of_its_column_follows_its_content() {
    let start = |_, s: &mut BoxStyle| {
        s.grid_item.justify_self = GridAlignment::Standard(AlignSelf::Start);
    };
    let mut page = rows_of(start, &[10.; 6]);
    page.0.grid_container.auto_tracks[1] = vec![GridTrackSize::Length(px(20.))];
    let edits = [30., 90., 15.].map(|width| Edit::Style(6, sized(px(width), px(10.))));
    assert_fresh(page, &edits);
}

/// The item beside the edited one is 40 wide, and half of that above its content: 30 high in all,
/// but 60 at the width of its column, as high as the row was.
#[test]
fn an_item_at_the_start_of_its_column_is_measured_at_its_own_width() {
    let mut page = rows_of(|_, _| (), &[60., 10., 10., 10.]);
    page.0.grid.columns = vec![GridTrackSize::Length(px(100.)); 2];
    let beside = &mut page.2[1];
    beside.0.grid_item.justify_self = GridAlignment::Standard(AlignSelf::Start);
    let mut below = style(Display::Block);
    below.padding[0] = LengthValue::Percent(0.5);
    beside.2 = vec![node(sized(px(40.), px(10.)), vec![]), node(below, vec![])];
    let edits = [10., 45., 60.].map(|height| Edit::Style(2, sized(LengthValue::Auto, px(height))));
    assert_fresh(page, &edits);
}

/// The item is a grid with content above its greatest height. Another height given to it would
/// change its rows, so neither its own height nor that of the grid around it is proved, until the
/// content is lower again.
#[test]
fn an_edited_item_at_its_greatest_height_leaves_the_grid_unproved() {
    let mut page = rows_of(|_, _| (), &[10.; 4]);
    page.0.grid_container.align_items = GridAlignment::Standard(AlignSelf::Start);
    page.0.grid_container.auto_tracks[1] = vec![GridTrackSize::Length(px(60.))];
    page.2[0].0 = grid(Display::Grid, 1);
    page.2[0].0.max_size[1] = px(30.);
    let edits = [50., 10.].map(|height| Edit::Style(2, sized(LengthValue::Auto, px(height))));
    for (n, proof) in [(1, HeightProof::Unproved), (2, HeightProof::Measured)] {
        let proofs = [Lay::Fresh, Lay::Edited].map(|how| {
            PROOFS.take();
            turns(&in_width(320), &page, &edits[..n], how);
            PROOFS.take().pop().unwrap()
        });
        assert_eq!(proofs[0][0], proof);
        assert_eq!(proofs[0], proofs[1]);
    }
}

/// A positioned box inside an item refers to the grid or to a box around it. Below the edited row
/// it moves with its item, and at the bottom of the grid with that.
#[test]
fn a_positioned_box_inside_an_item_follows_a_row_that_changes() {
    for around in [Position::Static, Position::Relative] {
        for bottom in [LengthValue::Auto, px(3.)] {
            let mut page = rows_of(|_, _| (), &[60., 20., 40., 20.]);
            page.0.position = around;
            let mut badge = sized(px(10.), px(10.));
            badge.position = Position::Absolute;
            badge.inset[2] = bottom;
            page.2[2].2.push(node(badge, vec![]));
            let content = |height| sized(LengthValue::Auto, px(height));
            let edits = [10., 90., 60.].map(|height| Edit::Style(2, content(height)));
            assert_fresh(page.clone(), &edits);
            assert_fresh(
                block(vec![page]),
                &edits.map(|edit| match edit {
                    Edit::Style(i, s) => Edit::Style(i + 1, s),
                    edit => edit,
                }),
            );
        }
    }
}

/// The last item goes, and another one changes in the same turn.
#[test]
fn an_edit_beside_an_item_that_goes_lays_out_the_rows_that_are_left() {
    let mut page = rows_of(|_, _| (), &[60., 20., 40., 20., 30.]);
    page.2[4].2.clear();
    page.2[4].0.size[1] = px(30.);
    let content = |height| sized(LengthValue::Auto, px(height));
    let edits = [
        Edit::AtOnce(vec![Edit::Remove(9), Edit::Style(2, content(10.))]),
        Edit::Style(6, content(70.)),
    ];
    assert_fresh(page, &edits);
}

/// The content of an item leaves it, which only the grid as a whole can hand on, and comes back.
#[test]
fn content_that_becomes_positioned_leaves_its_row() {
    let page = rows_of(|_, _| (), &[60., 20., 40., 20.]);
    let content = sized(px(10.), px(50.));
    let mut away = content.clone();
    away.position = Position::Absolute;
    assert_fresh(page, &[away, content].map(|s| Edit::Style(2, s)));
}

/// A grid with hidden overflow can be scrolled by its host, as far as its content reaches.
#[test]
fn a_grid_with_hidden_overflow_keeps_the_range_that_it_scrolls_in() {
    let mut page = rows_of(
        |_, s| s.align_self = AlignSelf::Start,
        &[60., 20., 40., 20.],
    );
    page.0.overflow = [Overflow::Hidden; 2];
    page.0.grid_container.auto_tracks[1] = vec![GridTrackSize::Length(px(60.))];
    for height in [LengthValue::Auto, px(50.)] {
        page.0.size[1] = height;
        for flex in unread_texts::FLEX_SOLVERS {
            let (mut job, all) = unread_texts::job(&page, flex);
            unread_texts::lay(&mut job, all[0], |_| ()).unwrap();
            let mut fresh = page.clone();
            fresh.2[2].2[0].0.size[1] = px(55.);
            let edited = unread_texts::lay(&mut job, all[0], |job| {
                job.txn_set_style(all[6], sized(LengthValue::Auto, px(55.)));
            });
            let fresh = unread_texts::seen(&fresh, flex).unwrap();
            assert!(fresh.0[0].1 .2.is_some());
            assert_eq!(edited.unwrap().0, fresh.0);
        }
    }
}

/// Its share of the height, in single precision, can be less than its content.
#[test]
fn a_flexible_row_takes_its_rounded_share_after_an_edit() {
    let clipped = |_, s: &mut BoxStyle| s.overflow = [Overflow::Hidden; 2];
    let edits = [48., 20., 47.].map(|height| Edit::Style(4, sized(LengthValue::Auto, px(height))));
    for factor in [1.3, 1., 0.7] {
        let mut page = rows_of(clipped, &[20., 10., 20., 10.]);
        page.0.grid.rows = vec![GridTrackSize::Fr(factor)];
        assert_fresh(page, &edits);
    }
}

/// The grid contains it, so its earlier layout has as many children as it has items afterwards.
#[test]
fn a_positioned_child_that_becomes_an_item_adds_a_row() {
    let mut page = rows_of(|_, _| (), &[10.; 5]);
    page.0.position = Position::Relative;
    page.0.padding[2] = px(40.);
    page.0.grid_container.auto_tracks[1] = vec![GridTrackSize::Length(px(25.))];
    let mut last = sized(LengthValue::Auto, px(5.));
    last.align_self = AlignSelf::Start;
    let mut away = last.clone();
    away.position = Position::Absolute;
    page.2[4] = node(away.clone(), vec![]);
    assert_fresh(page, &[Edit::Style(9, last), Edit::Style(9, away)]);
}

/// It adds a column after those of the style, and its content gives the grid another width.
#[test]
fn an_item_over_more_columns_than_the_style_has_widens_the_grid() {
    let content = |width| sized(px(width), px(10.));
    let mut page = rows_of(|_, _| (), &[10.; 4]);
    page.0.size[0] = LengthValue::Keyword(SizeKeyword::FitContent);
    page.0.grid.columns = vec![GridTrackSize::Length(px(25.)); 2];
    page.2[3].0.grid_item.placement[0][0] = GridLine::Span(3);
    page.2[3].2 = vec![node(content(90.), vec![])];
    let edits = [Edit::Style(8, content(120.)), Edit::Style(4, content(10.))];
    assert_fresh(page, &edits);
}

/// Items in three `1fr` columns, each around content of these widths in units, two boxes deep. The
/// box between clips it, so that content wider than an item shows in no overflow of the item.
/// `change` gives an item its style.
fn cards(widths: &[i32], change: impl Fn(usize, &mut BoxStyle)) -> Node {
    let mut s = style(Display::Grid);
    s.grid.columns = vec![GridTrackSize::Fr(1.); 3];
    let items = widths.iter().enumerate().map(|(i, &width)| {
        let mut item = style(Display::Block);
        change(i, &mut item);
        let mut around = style(Display::Block);
        around.overflow = [Overflow::Hidden; 2];
        let inner = node(card_content(width), vec![]);
        node(item, vec![node(around, vec![inner])])
    });
    node(s, items.collect())
}

fn card_content(width: i32) -> BoxStyle {
    sized(px(width as f32 / 64.), px(10.))
}

/// The columns share 320 as 6,826 or 6,827 units each. An edit that keeps the content within that
/// asks the item alone, however many others there are. An item that clips has no such limit, and one
/// over two flexible columns neither.
#[test]
fn content_that_leaves_its_flexible_column_as_wide_asks_no_other_item() {
    let clips = |_: usize, s: &mut BoxStyle| s.overflow = [Overflow::Hidden; 2];
    let over_two = |i: usize, s: &mut BoxStyle| {
        if i == 0 {
            s.grid_item.placement[0][0] = GridLine::Span(2);
        }
    };
    let changes: [(&dyn Fn(usize, &mut BoxStyle), _); 3] = [
        (&|_, _| (), [3_200, 6_400, 640]),
        (&clips, [3_200, 9_000, 640]),
        (&over_two, [3_200, 15_000, 640]),
    ];
    for (change, widths) in changes {
        let edits = widths.map(|width| Edit::Style(3, card_content(width)));
        let [few, many] = [6, 60].map(|count| {
            let [work, _] = assert_fresh(cards(&vec![1_280; count], change), &edits);
            work[1..].to_vec()
        });
        assert_eq!(few, many);
    }
}

/// Each width is laid out after a narrower and a wider one.
#[test]
fn content_wider_than_its_share_widens_a_flexible_column_after_edits_within_it() {
    let widths = [
        6000, 6825, 6826, 6827, 6828, 640, 6827, 9000, 6826, 640, 9000,
    ];
    let plain = |_: usize, _: &mut BoxStyle| ();
    let margins = |_: usize, s: &mut BoxStyle| s.margin[1] = px(2.);
    let padding = |_: usize, s: &mut BoxStyle| s.padding[3] = px(3.);
    let fitted = |_: usize, s: &mut BoxStyle| {
        s.grid_item.justify_self = GridAlignment::Standard(AlignSelf::FlexStart);
    };
    let least = |_: usize, s: &mut BoxStyle| s.min_size[0] = px(20.);
    let over_two = |i: usize, s: &mut BoxStyle| {
        if i == 1 {
            s.grid_item.placement[0][0] = GridLine::Span(2);
        }
    };
    let changes: [&dyn Fn(usize, &mut BoxStyle); 6] =
        [&plain, &margins, &padding, &fitted, &least, &over_two];
    for change in changes {
        for item in 0..3 {
            for less in [0, 128, 192] {
                let content = |&width| Edit::Style(3 * item + 3, card_content(width - less));
                let edits: Vec<_> = widths.iter().map(content).collect();
                assert_fresh(cards(&[1280; 6], change), &edits);
            }
        }
    }
}

/// A flexible column can be wider than its exact share by the unit that the ones before it carry on.
/// Content of that width holds it there, and moves the columns after it.
#[test]
fn content_as_wide_as_a_carried_unit_holds_its_column_after_an_edit_within_it() {
    let mut page = cards(&[640; 4], |_, _| ());
    page.0.size[0] = px(6_689. / 64.);
    page.0.grid.columns = [1., 1., 1., 2.].map(GridTrackSize::Fr).into();
    for item in 0..4 {
        for width in [1_336, 1_337, 1_338, 1_339, 2_674, 2_675, 2_676] {
            let edits =
                [700, width, 640].map(|width| Edit::Style(3 * item + 3, card_content(width)));
            assert_fresh(page.clone(), &edits);
        }
    }
}

/// Not stretched, it is as wide as its words, which stay far within its share. The height of the row
/// hides that they would wrap at the width before.
#[test]
fn a_text_at_the_start_of_a_flexible_column_gets_the_width_of_its_words() {
    let mut start = style(Display::Block);
    start.grid_item.justify_self = GridAlignment::Standard(AlignSelf::FlexStart);
    let mut page = cards(&[], |_, _| ());
    page.0.grid_container.auto_tracks[1] = vec![GridTrackSize::Length(px(40.))];
    page.2 = vec![text(start, 1); 6];
    let edits = [2, 1, 2].map(|words| Edit::Text(2, words));
    assert_fresh(page, &edits);
}

/// Three columns of at least 100 fit into 320. An edit lays out the edited row alone, however many
/// others there are.
#[test]
fn an_edit_lays_out_one_row_of_columns_that_fill_a_grid() {
    let content = |height| sized(LengthValue::Auto, px(height));
    let edits = [30., 5., 10., 40.].map(|height| Edit::Style(4, content(height)));
    let [few, many] = [9, 60].map(|count| {
        let mut page = rows_of(|_, _| (), &vec![10.; count]);
        let least = GridTrackSize::Length(px(100.));
        page.0.grid.columns = vec![];
        page.0.grid_container.auto_repeat[0] = Some(GridAutoRepeat {
            at: 0,
            tracks: vec![GridTrackSize::MinMax(Box::new((
                least,
                GridTrackSize::Fr(1.),
            )))],
            fit: false,
        });
        let [work, _] = assert_fresh(page, &edits);
        work[1..].to_vec()
    });
    assert_eq!(few, many);
}

/// Lanes that a box no longer holds show outside it.
#[test]
fn grid_lanes_overflow_a_box_that_gets_narrower() {
    let mut lanes = grid(Display::GridLanes, 0);
    lanes.grid.columns = vec![GridTrackSize::Length(px(60.))];
    let narrow = BoxStyle {
        size: [px(30.), LengthValue::Auto],
        ..lanes.clone()
    };
    assert_fresh(
        node(
            style(Display::Block),
            vec![node(lanes, vec![node(padded(8.), vec![])])],
        ),
        &[Edit::Style(1, narrow)],
    );
}

/// An item wider than its lane that moves to the last one shows outside the box.
#[test]
fn a_wide_item_that_moves_to_the_last_lane_overflows() {
    let row = |height| sized(LengthValue::Auto, px(height));
    assert_fresh(
        node(
            grid(Display::GridLanes, 2),
            vec![
                node(row(10.), vec![]),
                node(row(20.), vec![]),
                node(sized(px(200.), px(10.)), vec![]),
            ],
        ),
        &[Edit::Style(1, row(60.))],
    );
}

/// An item with a negative margin that moves to the first lane shows outside the box.
#[test]
fn an_item_that_moves_to_the_first_lane_overflows_its_start() {
    let row = |height| sized(LengthValue::Auto, px(height));
    let mut pulled = row(10.);
    pulled.margin[3] = px(-3.);
    let items = [row(40.), row(10.), pulled].map(|s| node(s, vec![]));
    assert_fresh(
        node(grid(Display::GridLanes, 2), items.into()),
        &[Edit::Style(2, row(80.))],
    );
}

/// An item that keeps its layout in a fixed lane still widens the flexible one for the
/// `max-content` box inside it.
#[test]
fn a_flexible_lane_holds_a_max_content_box_after_a_resize() {
    let lanes = |width| {
        let mut s = grid(Display::GridLanes, 0);
        s.grid.columns = vec![GridTrackSize::Length(px(60.)), GridTrackSize::Fr(1.)];
        s.size[0] = px(width);
        s
    };
    let wide = sized(LengthValue::Keyword(SizeKeyword::MaxContent), px(8.));
    let item = node(style(Display::Block), vec![text(wide, 5)]);
    let row = sized(LengthValue::Auto, px(8.));
    assert_fresh(
        node(lanes(100.), vec![item, node(row, vec![])]),
        &[Edit::Style(0, lanes(200.))],
    );
}

/// A flexible column is no narrower than the padding of an item that clips its content.
#[test]
fn padding_of_an_item_that_clips_its_content_changes_a_flexible_column() {
    for display in [Display::Grid, Display::GridLanes] {
        for width in [LengthValue::Auto, LengthValue::Percent(1.)] {
            let item = |padding| {
                let mut s = BoxStyle {
                    box_sizing: BoxSizing::BorderBox,
                    overflow: [Overflow::Hidden; 2],
                    ..sized(width, px(8.))
                };
                s.padding[3] = px(padding);
                s.margin[1] = px(3.);
                s
            };
            let mut columns = grid(display, 0);
            columns.grid.columns = vec![GridTrackSize::Fr(1.); 2];
            columns.size[0] = px(100.);
            assert_fresh(
                node(columns, vec![node(item(80.), vec![])]),
                &[Edit::Style(1, item(60.))],
            );
        }
    }
}

/// A grid that its own row stretched is measured again at the height of its content.
#[test]
fn a_stretched_grid_whose_item_grows_is_measured_at_its_content_height() {
    let mut inner = grid(Display::Grid, 1);
    inner.size[1] = LengthValue::Auto;
    let empty = || node(style(Display::Block), vec![]);
    let items = vec![empty(), empty(), text(style(Display::Block), 1), empty()];
    let rows = vec![
        empty(),
        empty(),
        node(sized(LengthValue::Auto, px(25.)), vec![]),
        node(inner, items),
    ];
    assert_fresh(
        node(grid(Display::Grid, 2), rows),
        &[Edit::Style(6, sized(LengthValue::Auto, px(4.)))],
    );
}
