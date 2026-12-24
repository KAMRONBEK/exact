//! Boxes whose width follows a height: by a ratio, or as an image. In every container, first
//! layouts and edits must size them as a fresh general layout does.
use super::*;

type Change = (&'static str, fn(&mut BoxStyle));

const CHANGES: [Change; 15] = [
    ("none", |_| {}),
    ("width 50%", |s| s.size[0] = LengthValue::Percent(0.5)),
    ("width 200px", |s| s.size[0] = px(200.)),
    ("width min-content", |s| {
        s.size[0] = LengthValue::Keyword(SizeKeyword::MinContent)
    }),
    ("height 50%", |s| s.size[1] = LengthValue::Percent(0.5)),
    ("height 30px", |s| s.size[1] = px(30.)),
    ("min-width 0", |s| s.min_size[0] = px(0.)),
    ("max-width 50%", |s| {
        s.max_size[0] = LengthValue::Percent(0.5)
    }),
    ("min-height 100%", |s| {
        s.min_size[1] = LengthValue::Percent(1.)
    }),
    ("min-height 120px", |s| s.min_size[1] = px(120.)),
    ("max-height 50%", |s| {
        s.max_size[1] = LengthValue::Percent(0.5)
    }),
    ("flex-basis 0", |s| s.flex_basis = px(0.)),
    ("flex-grow 1", |s| s.flex_grow = 1.),
    ("flex-shrink 0", |s| s.flex_shrink = 0.),
    ("align-self start", |s| s.align_self = AlignSelf::Start),
];

const CONTAINERS: [&str; 11] = [
    "block",
    "absolute",
    "row",
    "column",
    "wrapping row",
    "flexible grid",
    "automatic grid",
    "grid with a row",
    "flexible lanes",
    "automatic lanes",
    "table",
];

fn container(name: &str) -> BoxStyle {
    let mut s = style(match name {
        "block" | "absolute" => Display::Block,
        "row" | "column" | "wrapping row" => Display::Flex,
        "flexible lanes" | "automatic lanes" => Display::GridLanes,
        "table" => Display::Table,
        _ => Display::Grid,
    });
    match name {
        "absolute" => s.position = Position::Absolute,
        "column" => {
            s.flex_direction = FlexDirection::Column;
            s.align_items = AlignItems::FlexStart;
        }
        "wrapping row" => s.flex_wrap = FlexWrap::Wrap,
        "flexible grid" | "flexible lanes" => s.grid.columns = vec![GridTrackSize::Fr(1.); 2],
        "table" => s.grid.columns = vec![GridTrackSize::Auto; 2],
        "automatic grid" | "grid with a row" | "automatic lanes" => {
            s.grid.columns = vec![GridTrackSize::Auto; 2];
            s.justify_content = JustifyContent::Start;
        }
        _ => {}
    }
    if name == "grid with a row" {
        s.grid.rows = vec![GridTrackSize::Length(px(60.))];
    }
    s
}

/// An image with natural dimensions and no `aspect-ratio`.
fn plain_image(s: BoxStyle) -> Node {
    let mut image = image(s);
    image.0.aspect_ratio = None;
    image
}

fn boxed(is_image: bool, change: Change) -> Node {
    let mut s = style(Display::Block);
    change.1(&mut s);
    if is_image {
        return plain_image(s);
    }
    s.aspect_ratio = Some(AspectRatio::new(3., 1.));
    node(s, vec![])
}

#[test]
fn a_width_that_follows_a_height_is_the_same_on_every_path() {
    for name in CONTAINERS {
        for (direction, height) in [
            (None, LengthValue::Auto),
            (Some(FlexDirection::Row), px(87.)),
            (Some(FlexDirection::Row), LengthValue::Percent(1.)),
            (Some(FlexDirection::Column), px(87.)),
        ] {
            for is_image in [false, true] {
                let tree = |change| {
                    let mut item = boxed(is_image, change);
                    if let Some(direction) = direction {
                        let mut s = style(Display::Flex);
                        s.flex_direction = direction;
                        s.size[1] = height;
                        item = node(s, vec![item]);
                    }
                    let first = node(style(Display::Block), vec![]);
                    let mut s = container(name);
                    s.size[1] = px(120.);
                    node(style(Display::Block), vec![node(s, vec![first, item])])
                };
                let path: &[usize] = if direction.is_some() {
                    &[0, 1, 0]
                } else {
                    &[0, 1]
                };
                for change in CHANGES {
                    // The last line that a failure prints names its tree.
                    println!(
                        "{name}, {direction:?} {height:?}, image {is_image}, {}",
                        change.0
                    );
                    let boxes = |budget| {
                        let answer = solve(&tree(change), budget);
                        answer.fragments.iter().map(placed).collect::<Vec<_>>()
                    };
                    assert_eq!(boxes(u32::MAX), boxes(1));
                    assert_edit(tree(CHANGES[0]), path, boxed(is_image, change).0);
                    assert_edit(tree(change), path, boxed(is_image, CHANGES[0]).0);
                }
            }
        }
    }
}

/// The least width that a percentage gives an image (CSS Sizing 3 §5.2.2) is not the size that
/// `min-content` names. The boxes are Chromium's and Firefox's.
#[test]
fn an_image_of_min_content_width_and_a_percentage_maximum_keeps_its_column_wide() {
    let mut s = style(Display::Block);
    s.size[0] = LengthValue::Keyword(SizeKeyword::MinContent);
    s.max_size[0] = LengthValue::Percent(0.5);
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    let mut row = style(Display::Flex);
    row.size[1] = px(87.);
    assert_boxes(
        node(row, vec![node(column, vec![plain_image(s)])]),
        &[[0., 0., 320., 87.], [0., 0., 40., 87.], [0., 0., 20., 10.]],
    );
}

/// The height that stretches an image raises its automatic minimum width up to its own width
/// (CSS Flexbox 1 §4.5). The boxes are Chromium's and Firefox's.
#[test]
fn a_stretched_image_with_a_flex_basis_widens_its_grid_column() {
    let mut s = style(Display::Block);
    s.size[0] = px(200.);
    s.flex_basis = px(0.);
    let mut grid = container("flexible grid");
    grid.size[1] = px(120.);
    let first = node(style(Display::Block), vec![]);
    let row = node(style(Display::Flex), vec![plain_image(s)]);
    assert_boxes(
        node(grid, vec![first, row]),
        &[
            [0., 0., 320., 120.],
            [0., 0., 120., 120.],
            [120., 0., 200., 120.],
            [0., 0., 200., 120.],
        ],
    );
}
