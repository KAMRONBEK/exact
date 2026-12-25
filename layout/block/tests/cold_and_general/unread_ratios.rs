//! Boxes with a ratio whose two sizes are lengths.
use super::*;

const LAYOUTS: [fn(&Node) -> CanonicalTree; 3] = [
    |root| solve(root, u32::MAX),
    |root| solve(root, 1),
    solve_in_turn,
];

/// Leaves and containers of the style in the container, each beside a box of 30 by 70.
fn inside(container: &BoxStyle, inner: &BoxStyle) -> Vec<Node> {
    let tall = || node(sized([30., 70.]), vec![]);
    let mut flex = inner.clone();
    flex.display = Display::Flex;
    let items = [
        node(inner.clone(), vec![]),
        text(inner.clone()),
        node(inner.clone(), vec![tall()]),
        node(flex, vec![tall()]),
    ];
    items
        .into_iter()
        .map(|item| node(container.clone(), vec![item, tall()]))
        .collect()
}

fn sized(size: [f32; 2]) -> BoxStyle {
    let mut s = style(Display::Block);
    s.size = size.map(px);
    s
}

fn square(size: [f32; 2]) -> BoxStyle {
    let mut s = sized(size);
    s.aspect_ratio = Some(AspectRatio::new(1., 1.));
    s
}

#[test]
fn a_ratio_changes_nothing_in_a_block_or_grid_where_both_sizes_are_given() {
    let mut fractions = style(Display::Grid);
    fractions.grid.columns = vec![GridTrackSize::Fr(1.); 2];
    let mut automatic = style(Display::Grid);
    automatic.grid.columns = vec![GridTrackSize::Auto; 2];
    automatic.justify_content = JustifyContent::Start;
    let containers = [
        style(Display::Block),
        fractions,
        automatic,
        columns(Display::Grid, &[10., 60.]),
    ];
    for size in [[40., 16.], [16., 40.], [60., 90.]] {
        for sizing in [BoxSizing::BorderBox, BoxSizing::ContentBox] {
            let [with, without] = [square(size), sized(size)].map(|mut s| {
                s.box_sizing = sizing;
                s.padding[3] = px(6.);
                s
            });
            assert!(!with.uses_ratio());
            for container in &containers {
                let pairs = inside(container, &with).into_iter();
                for (a, b) in pairs.zip(inside(container, &without)) {
                    for layout in LAYOUTS {
                        assert_eq!(boxes(&layout(&a)), boxes(&layout(&b)), "{size:?}");
                    }
                    let charges = |root| solve_and_charge(root, u32::MAX).1;
                    assert_eq!(charges(&a), charges(&b), "the fast path declined {size:?}");
                }
            }
        }
    }
}

/// The automatic minimum of a flex item is its own size, or less where its content and the size
/// from its ratio are both less (CSS Flexbox 1 §4.5, CSS Sizing 4 §5.1). Chromium's and
/// Firefox's sizes.
#[test]
fn a_ratio_holds_a_flex_item_with_both_sizes_to_its_minimum() {
    let mut row = style(Display::Flex);
    row.size[0] = px(50.);
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    column.size[1] = px(30.);
    // The item's size without children, then around a box of 30 by 70.
    for (container, size, empty, filled) in [
        (&row, [16., 40.], [16., 40.], [16., 40.]),
        (&row, [60., 90.], [60., 90.], [60., 90.]),
        (&row, [40., 40.], [40., 40.], [40., 40.]),
        (&column, [40., 16.], [40., 16.], [40., 16.]),
        (&column, [16., 40.], [16., 16.], [16., 40.]),
        (&column, [60., 90.], [60., 60.], [60., 70.]),
    ] {
        for basis in [LengthValue::Auto, px(16.)] {
            let mut item = square(size);
            item.flex_basis = basis;
            let trees = inside(container, &item);
            for (tree, expected) in [(&trees[0], empty), (&trees[2], filled), (&trees[3], filled)] {
                for layout in LAYOUTS {
                    let [_, _, width, height] = boxes(&layout(tree))[1];
                    assert_eq!([width, height], expected, "{size:?} {basis:?}");
                }
            }
        }
    }
}

/// So is the width that the item gives a row sized to its content. Chromium's and Firefox's.
#[test]
fn a_row_is_as_wide_as_the_ratio_holds_its_items() {
    let mut automatic = style(Display::Grid);
    automatic.grid.columns = vec![GridTrackSize::Auto];
    automatic.justify_content = JustifyContent::Start;
    for basis in [LengthValue::Auto, px(0.)] {
        let mut item = square([60., 90.]);
        item.flex_basis = basis;
        let row = node(style(Display::Flex), vec![node(item, vec![])]);
        assert_boxes(
            node(automatic.clone(), vec![row]),
            &[[0., 0., 320., 90.], [0., 0., 60., 90.], [0., 0., 60., 90.]],
        );
    }
}

/// Every size and limit counts again once an edit gives the ratio something to decide.
#[test]
fn every_path_lays_out_a_ratio_beside_one_size_or_a_limit() {
    let mut row = style(Display::Flex);
    row.size[0] = px(50.);
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    let edits: [fn(&mut BoxStyle); 6] = [
        |s| s.size[0] = LengthValue::Auto,
        |s| s.size[1] = LengthValue::Auto,
        |s| s.min_size[0] = px(70.),
        |s| s.max_size[1] = px(20.),
        |s| s.flex_basis = LengthValue::Percent(0.5),
        |s| s.size[1] = LengthValue::Percent(0.5),
    ];
    for container in [
        style(Display::Block),
        row,
        column,
        columns(Display::Grid, &[60., 60.]),
    ] {
        for edit in edits {
            let mut item = square([40., 16.]);
            edit(&mut item);
            assert!(item.uses_ratio());
            for tree in inside(&container, &item) {
                let [fast, general, turn] = LAYOUTS.map(|layout| boxes(&layout(&tree)));
                assert_eq!([&fast, &turn], [&general; 2]);
            }
        }
    }
}
