//! Boxes with a preferred ratio (CSS Sizing 4 §4) at the sizes Chromium and Firefox give.
use super::*;

const MIN_CONTENT: LengthValue = LengthValue::Keyword(SizeKeyword::MinContent);

fn ratio(display: Display, width: f32, height: f32) -> BoxStyle {
    BoxStyle {
        aspect_ratio: Some(AspectRatio::new(width, height)),
        ..style(display)
    }
}

fn block(inside: Node) -> Node {
    node(style(Display::Block), vec![inside])
}

/// The content of an aligned box is a minimum for the width its ratio gives.
#[test]
fn an_aligned_box_is_no_narrower_than_its_content() {
    let mut aligned = justify(ratio(Display::Block, 1., 3.), AlignSelf::Start);
    aligned.size[1] = px(18.);
    let line = [0., 0., 320., 18.];
    let fitted = [0., 0., 40., 18.];
    assert_boxes(block(text(aligned.clone())), &[line, fitted]);
    assert_boxes(
        block(node(aligned, vec![text(style(Display::Block))])),
        &[line, fitted, [0., 0., 40., 80.]],
    );
}

/// Both browsers leave the margin out of the content height, and it does not leave the box
/// either: for collapsing, the height from a ratio is not automatic (CSS Sizing 4 §4.2.1).
#[test]
fn a_last_margin_does_not_lengthen_a_box_that_its_content_does() {
    let mut narrow = ratio(Display::Block, 1., 2.);
    narrow.size[0] = px(19.);
    let mut last = style(Display::Block);
    last.margin[2] = px(3.);
    let mut line = style(Display::Block);
    line.size[1] = px(5.);
    assert_boxes(
        node(
            style(Display::Block),
            vec![node(narrow, vec![text(last)]), node(line, vec![])],
        ),
        &[
            [0., 0., 320., 85.],
            [0., 0., 19., 80.],
            [0., 0., 19., 80.],
            [0., 80., 320., 5.],
        ],
    );
}

#[test]
fn a_texts_keyword_height_limit_is_the_height_from_its_ratio() {
    let mut limited = ratio(Display::Block, 1., 2.);
    limited.max_size[1] = MIN_CONTENT;
    assert_boxes(block(text(limited)), &[[0., 0., 320., 640.]; 2]);
}

/// The limits pass through the ratio to the content width, and a given height replaces it.
#[test]
fn a_texts_min_content_width_reads_its_ratio() {
    let of = |sizes: fn(&mut BoxStyle), ratio_of: (f32, f32), size: [f32; 2]| {
        let mut s = ratio(Display::Block, ratio_of.0, ratio_of.1);
        s.size[0] = MIN_CONTENT;
        sizes(&mut s);
        assert_boxes(
            block(text(s)),
            &[[0., 0., 320., size[1]], [0., 0., size[0], size[1]]],
        );
    };
    of(|s| s.min_size[1] = px(67.), (3., 2.), [100.5, 67.]);
    of(|s| s.max_size[1] = px(20.), (1., 3.), [6.65625, 20.]);
    of(|s| s.size[1] = px(34.), (1., 2.), [40., 34.]);
}

/// A percentage inside waits for the width that its box takes from its content.
#[test]
fn content_is_measured_before_its_percentages_resolve() {
    let mut quarter = style(Display::Block);
    quarter.size[0] = LengthValue::Percent(0.25);
    let mut square = ratio(Display::Block, 1., 1.);
    square.size[1] = px(12.);
    assert_boxes(
        block(node(square, vec![text(quarter)])),
        &[[0., 0., 320., 12.], [0., 0., 40., 12.], [0., 0., 10., 80.]],
    );
    let mut fifth = ratio(Display::Grid, 1., 3.);
    fifth.size[1] = px(39.);
    fifth.grid.columns = vec![GridTrackSize::Length(LengthValue::Percent(0.2))];
    assert_boxes(
        block(node(fifth, vec![text(style(Display::Block))])),
        &[[0., 0., 320., 39.], [0., 0., 40., 39.], [0., 0., 8., 80.]],
    );
}

/// The container's height gives an item its own, and so the width it counts with.
#[test]
fn a_lane_holds_the_width_that_a_percentage_height_gives() {
    let item = |height| {
        let mut s = ratio(Display::Block, 3., 2.);
        s.size[1] = LengthValue::Percent(height);
        node(s, vec![])
    };
    let mut lanes = style(Display::GridLanes);
    lanes.grid.columns = vec![GridTrackSize::Auto; 3];
    lanes.size[1] = px(186.);
    assert_boxes(
        node(lanes, vec![item(0.5)]),
        &[[0., 0., 320., 186.], [0., 0., 139.5, 93.]],
    );
    let mut row = style(Display::Flex);
    row.size[1] = px(68.);
    assert_boxes(
        node(row, vec![node(style(Display::GridLanes), vec![item(1.)])]),
        &[
            [0., 0., 320., 68.],
            [0., 0., 102., 68.],
            [0., 0., 102., 68.],
        ],
    );
}

/// A percentage height without a basis is automatic, so CSS Sizing 4 §4.3 gives the block
/// and the grid 80px, as Firefox does. Chromium gives neither a minimum.
#[test]
fn a_percentage_height_without_a_basis_has_no_content_minimum() {
    for (display, line) in [
        (Display::Block, 80.),
        (Display::Flex, 58.),
        (Display::Grid, 80.),
    ] {
        let mut of = ratio(display, 3., 2.);
        of.size = [px(87.), LengthValue::Percent(1.)];
        let mut narrow = style(Display::Block);
        narrow.size[0] = px(61.);
        assert_boxes(
            block(node(of, vec![text(narrow)])),
            &[[0., 0., 320., 58.], [0., 0., 87., 58.], [0., 0., 61., line]],
        );
    }
}
