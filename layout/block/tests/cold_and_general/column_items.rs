//! Items whose content sizes a grid's columns. The boxes are Chromium's and Firefox's.
use super::implicit_column::{assert_cold, box_of};
use super::*;

/// A grid of 320px with `item` in its first column and a box of 30px in its second.
fn beside(tracks: [GridTrackSize; 2], item: Node) -> Node {
    let mut grid = style(Display::Grid);
    grid.grid.columns = tracks.into();
    node(grid, vec![item, box_of(30., 10.)])
}

/// A text in `depth` grids inside each other.
fn nested(depth: usize) -> Node {
    (0..depth).fold(text(style(Display::Block)), |inner, _| {
        node(style(Display::Grid), vec![inner])
    })
}

/// A percentage adds nothing to the column that it reads (CSS Sizing 3 §5.2.1). The two
/// columns share 90px of free space.
#[test]
fn a_percentage_is_of_a_column_sized_without_it() {
    let mut padded = style(Display::Grid);
    padded.padding = [0., 0.1, 0., 0.1].map(LengthValue::Percent);
    let mut half = style(Display::Block);
    half.size[0] = LengthValue::Percent(0.5);
    let mut apart = style(Display::Block);
    apart.margin = padded.padding;
    for (item, boxes) in [
        (padded, [[0., 0., 245., 32.], [24.5, 0., 196., 32.]]),
        (half, [[0., 0., 122.5, 32.], [0., 0., 122.5, 32.]]),
        (apart, [[24.5, 0., 196., 32.], [0., 0., 196., 32.]]),
    ] {
        let grid = || {
            let item = node(item.clone(), vec![text(style(Display::Block))]);
            beside([GridTrackSize::Auto, GridTrackSize::Auto], item)
        };
        assert_cold(&grid());
        let boxes = [&[[0., 0., 320., 32.]], &boxes[..], &[[245., 0., 30., 10.]]];
        assert_boxes(grid(), &boxes.concat());
    }
}

/// A percentage minimum is zero while the column is sized, and replaces the automatic one.
#[test]
fn a_percentage_minimum_does_not_hold_a_column_to_its_words() {
    for (track, minimum, width) in [
        (GridTrackSize::Auto, LengthValue::Percent(0.5), 24.),
        (GridTrackSize::Fr(1.), LengthValue::Percent(0.5), 24.),
        (GridTrackSize::Auto, LengthValue::Auto, 40.),
        (GridTrackSize::Fr(1.), LengthValue::Auto, 40.),
    ] {
        let grid = || {
            let mut grid = style(Display::Grid);
            grid.size[0] = px(24.);
            grid.grid.columns = vec![track.clone()];
            let mut item = style(Display::Block);
            item.min_size[0] = minimum;
            node(grid, vec![node(item, vec![text(style(Display::Block))])])
        };
        let inner = [0., 0., width, 80.];
        assert_boxes(grid(), &[[0., 0., 24., 80.], inner, inner]);
    }
}

#[test]
fn grids_inside_an_item_give_a_column_the_width_of_their_text() {
    for depth in [0, 1, 8] {
        for (first, second, width, height) in [
            (GridTrackSize::Auto, GridTrackSize::Auto, 245., 16.),
            (
                GridTrackSize::Fr(1.),
                GridTrackSize::Length(px(280.)),
                40.,
                80.,
            ),
        ] {
            let grid = || beside([first.clone(), second.clone()], nested(depth));
            assert_cold(&grid());
            let mut boxes = vec![[0., 0., 320., height]];
            boxes.extend(vec![[0., 0., width, height]; depth + 1]);
            boxes.push([width, 0., 30., 10.]);
            assert_boxes(grid(), &boxes);
        }
    }
}

/// A table is at least as wide as its cells (CSS Tables 3 §3.8), and its container with it.
#[test]
fn a_table_holds_a_column_to_the_width_of_its_cells() {
    let auto = LengthValue::Auto;
    let flex = style(Display::Flex);
    let mut tracks = style(Display::Grid);
    tracks.grid.columns = vec![GridTrackSize::Auto, GridTrackSize::Fr(1.)];
    for (width, min, max, used) in [
        (px(50.), auto, auto, 86.),
        (px(100.), auto, auto, 100.),
        (px(50.), px(95.), auto, 95.),
        (px(50.), auto, px(40.), 86.),
        (px(200.), auto, px(120.), 120.),
        (auto, auto, auto, 86.),
    ] {
        for (around, inside) in [(&flex, false), (&flex, true), (&tracks, false)] {
            let mut table = style(Display::Table);
            table.box_sizing = BoxSizing::BorderBox;
            table.grid.columns = vec![GridTrackSize::Auto];
            [table.size[0], table.min_size[0], table.max_size[0]] = [width, min, max];
            let cell = node(style(Display::TableCell), vec![box_of(86., 10.)]);
            let mut item = node(table, vec![cell]);
            let held = [0., 0., used, 10.];
            let mut boxes = vec![[0., 0., 320., 10.], held, held, held, [0., 0., 86., 10.]];
            if inside {
                item = node(style(Display::Block), vec![item]);
                boxes.insert(1, held);
            }
            let grid = node(style(Display::Grid), vec![item]);
            assert_boxes(node(around.clone(), vec![grid]), &boxes);
        }
    }
}
