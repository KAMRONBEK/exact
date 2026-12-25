//! The items of grid lanes: their sizes, their alignment and what they overflow.
use super::*;

/// CSS Grid 3 §6.2 aligns in the grid axis as a grid does, and CSS Grid 2 §6.2 sizes an
/// item that does not stretch as fit-content.
#[test]
fn a_grid_lanes_item_that_does_not_stretch_fits_its_content() {
    let lanes = |item| node(columns(Display::GridLanes, &[50.]), vec![item]);
    let end = |s| justify(s, AlignSelf::End);
    assert_boxes(
        lanes(text(end(BoxStyle::default()))),
        &[[0., 0., 320., 80.], [0., 0., 50., 80.]],
    );
    let mut auto_margin = BoxStyle::default();
    auto_margin.margin[3] = LengthValue::Auto;
    assert_boxes(
        lanes(text(auto_margin)),
        &[[0., 0., 320., 80.], [0., 0., 50., 80.]],
    );
    let mut padded = style(Display::Block);
    padded.padding = [px(3.); 4];
    assert_boxes(
        lanes(node(end(padded), vec![])),
        &[[0., 0., 320., 6.], [44., 0., 6., 6.]],
    );
    let mut inner = style(Display::Block);
    inner.size = [px(20.), px(9.)];
    assert_boxes(
        lanes(node(end(style(Display::Block)), vec![node(inner, vec![])])),
        &[[0., 0., 320., 9.], [30., 0., 20., 9.], [0., 0., 20., 9.]],
    );
}

/// Content past a maximum height overflows the box (CSS Overflow 3 §2.2).
#[test]
fn grid_lanes_content_past_the_maximum_height_overflows() {
    let mut lanes = columns(Display::GridLanes, &[50.]);
    lanes.max_size[1] = px(50.);
    assert_root(
        node(lanes, vec![text(style(Display::Block))]),
        |f| [f.size.height, f.overflow.height],
        [50, 80].map(units),
    );
}

/// An item that stretches along row lanes keeps the height its row was sized for (CSS Grid 3
/// §3.4): five lines at its maximum width of 75px, though one line would do at 320px.
#[test]
fn an_item_stretched_along_its_lanes_keeps_its_height() {
    let mut lanes = style(Display::GridLanes);
    lanes.grid.rows = vec![GridTrackSize::Auto];
    let mut item = justify(style(Display::Block), AlignSelf::Stretch);
    item.max_size[0] = px(75.);
    for align in [AlignSelf::Stretch, AlignSelf::Start] {
        item.grid_item.align_self = GridAlignment::Standard(align);
        assert_boxes(
            node(lanes.clone(), vec![text(item.clone())]),
            &[[0., 0., 320., 80.], [0., 0., 320., 80.]],
        );
    }
}

/// A grid-lanes scroll container scrolls what a grid does: the lanes, the items' boxes
/// and its end padding (CSS Overflow 3 §2.2).
#[test]
fn a_grid_lanes_scroll_container_has_scroll_geometry() {
    let lanes = |tracks: &[f32], child: Vec<Node>| {
        let mut lanes = columns(Display::GridLanes, tracks);
        lanes.overflow = [Overflow::Hidden; 2];
        lanes.padding = [px(3.); 4];
        lanes.size = [px(100.), px(20.)];
        node(lanes, child)
    };
    let item = |top: f32| {
        let mut s = style(Display::Block);
        s.size[1] = px(25.);
        s.margin = [px(2.); 4];
        s.position = Position::Relative;
        s.inset[0] = px(top);
        vec![node(s, vec![])]
    };
    let scrolled = |f: &Fragment| {
        let overflow = f.scroll.as_ref().unwrap().overflow;
        [overflow.width, overflow.height]
    };
    assert_root(lanes(&[50.], vec![]), scrolled, [106, 26].map(units));
    assert_root(lanes(&[50.], item(0.)), scrolled, [106, 35].map(units));
    assert_root(
        lanes(&[50., 400.], item(40.)),
        scrolled,
        [456, 70].map(units),
    );
}

/// A record of the lanes numbers their items as the container's children.
#[test]
fn an_edit_beside_a_hidden_grid_lanes_item_places_each_item_once() {
    let hidden = node(style(Display::None), vec![]);
    let item = node(style(Display::Block), vec![]);
    let mut taller = style(Display::Block);
    taller.size[1] = px(100.);
    assert_edit(
        node(columns(Display::GridLanes, &[50.]), vec![hidden, item]),
        &[1],
        taller,
    );
}

/// An item's containing block has the container's height in the stacking axis
/// (CSS Grid 3 §4.4), and a percentage needs that height to be definite.
#[test]
fn a_grid_lanes_item_resolves_percentages_against_a_definite_height() {
    let lanes = |height| {
        let mut half = style(Display::Block);
        half.size[1] = LengthValue::Percent(0.5);
        let mut minimum = style(Display::Block);
        minimum.min_size[1] = LengthValue::Percent(0.75);
        let mut moved = style(Display::Block);
        moved.position = Position::Relative;
        moved.inset[0] = LengthValue::Percent(0.25);
        let mut content = style(Display::Block);
        content.size[1] = px(20.);
        let mut lanes = columns(Display::GridLanes, &[50., 40., 40.]);
        lanes.size[1] = height;
        let moved = node(moved, vec![node(content, vec![])]);
        node(lanes, vec![node(half, vec![]), text(minimum), moved])
    };
    assert_boxes(
        lanes(px(120.)),
        &[
            [0., 0., 320., 120.],
            [0., 0., 50., 60.],
            [50., 0., 40., 90.],
            [90., 30., 40., 20.],
            [0., 0., 40., 20.],
        ],
    );
    assert_boxes(
        lanes(LengthValue::Auto),
        &[
            [0., 0., 320., 80.],
            [0., 0., 50., 0.],
            [50., 0., 40., 80.],
            [90., 0., 40., 20.],
            [0., 0., 40., 20.],
        ],
    );
    for (from, to) in [
        (px(120.), px(200.)),
        (px(120.), LengthValue::Auto),
        (LengthValue::Auto, px(120.)),
    ] {
        assert_edit(lanes(from), &[], lanes(to).0);
    }
}

/// Fixed tracks keep their size whatever their items hold, a text in a row lane fits the
/// container, and an absolute child moves to its insets (CSS Grid 3 §3, §4).
#[test]
fn grid_lanes_size_their_tracks_and_items_as_a_grid() {
    let sized = |width, height| {
        let mut s = style(Display::Block);
        s.size = [px(width), px(height)];
        s
    };
    let rows = |track| {
        let mut s = style(Display::GridLanes);
        s.grid.rows = vec![GridTrackSize::Length(px(track))];
        s
    };
    let item = node(style(Display::Block), vec![node(sized(50., 10.), vec![])]);
    assert_boxes(
        node(rows(20.), vec![item]),
        &[[0., 0., 320., 20.], [0., 0., 50., 20.], [0., 0., 50., 10.]],
    );
    let lanes = node(
        columns(Display::GridLanes, &[20.]),
        vec![node(sized(50., 10.), vec![])],
    );
    assert_boxes(
        node(style(Display::Flex), vec![lanes]),
        &[[0., 0., 320., 10.], [0., 0., 20., 10.], [0., 0., 50., 10.]],
    );
    let mut narrow = rows(20.);
    narrow.size[0] = px(100.);
    assert_boxes(
        node(
            style(Display::Block),
            vec![node(narrow, vec![text(BoxStyle::default())])],
        ),
        &[
            [0., 0., 320., 20.],
            [0., 0., 100., 20.],
            [0., 0., 100., 20.],
        ],
    );
    let mut square = style(Display::GridLanes);
    square.position = Position::Relative;
    square.size = [px(100.); 2];
    let mut corner = sized(10., 10.);
    corner.position = Position::Absolute;
    (corner.inset[1], corner.inset[2]) = (px(0.), px(0.));
    let square = node(square, vec![node(corner, vec![])]);
    assert_boxes(
        node(style(Display::Block), vec![square]),
        &[
            [0., 0., 320., 100.],
            [0., 0., 100., 100.],
            [90., 90., 10., 10.],
        ],
    );
}

/// An item aligns in the space up to the next one in its lanes, or up to the container's
/// end. `stretch` ignores the maximum size, as in Chromium.
#[test]
fn a_grid_lanes_item_aligns_in_the_space_after_it() {
    let lanes = |align, item: BoxStyle| {
        let mut lanes = columns(Display::GridLanes, &[100.]);
        lanes.size[1] = px(90.);
        lanes.grid_container.align_items = GridAlignment::Standard(align);
        node(lanes, vec![text(item)])
    };
    let mut low = style(Display::Block);
    low.max_size[1] = px(20.);
    assert_boxes(
        lanes(AlignSelf::Stretch, low),
        &[[0., 0., 320., 90.], [0., 0., 100., 90.]],
    );
    assert_boxes(
        lanes(AlignSelf::Center, style(Display::Block)),
        &[[0., 0., 320., 90.], [0., 21., 100., 48.]],
    );
}

/// A negative margin takes room from the gap after its item, but does not move the next
/// item up past the start of this one.
#[test]
fn a_negative_margin_takes_the_gap_after_a_grid_lanes_item() {
    let lanes = |heights: &[(f32, f32)]| {
        let mut lanes = columns(Display::GridLanes, &[100.]);
        lanes.gap[1] = px(2.);
        let items = heights.iter().map(|&(margin, height)| {
            let mut item = style(Display::Block);
            item.margin[0] = px(margin);
            item.size[1] = px(height);
            node(item, vec![])
        });
        node(lanes, items.collect())
    };
    assert_boxes(
        lanes(&[(-4., 3.), (0., 0.)]),
        &[[0., 0., 320., 1.], [0., -4., 100., 3.], [0., 1., 100., 0.]],
    );
    assert_boxes(
        lanes(&[(0., 10.), (-4., 1.), (0., 0.)]),
        &[
            [0., 0., 320., 12.],
            [0., 0., 100., 10.],
            [0., 8., 100., 1.],
            [0., 12., 100., 0.],
        ],
    );
}
