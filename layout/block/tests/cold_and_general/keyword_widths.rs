//! Flex items with a width of `max-content` or `fit-content`.
use super::*;

const LAYOUTS: [fn(&Node) -> CanonicalTree; 3] = [
    |root| solve(root, u32::MAX),
    |root| solve(root, 1),
    solve_in_turn,
];

fn keyword(keyword: SizeKeyword) -> LengthValue {
    LengthValue::Keyword(keyword)
}

fn flex(direction: FlexDirection) -> BoxStyle {
    let mut s = style(Display::Flex);
    s.flex_direction = direction;
    s
}

/// Rows and columns with automatic and given sizes, wide and narrow.
fn containers(direction: FlexDirection) -> Vec<BoxStyle> {
    let mut out = vec![flex(direction)];
    for width in [60., 250.] {
        for height in [LengthValue::Auto, px(90.)] {
            for wrap in [FlexWrap::Nowrap, FlexWrap::Wrap] {
                let mut s = flex(direction);
                s.size = [px(width), height];
                s.gap[0] = px(5.);
                s.flex_wrap = wrap;
                out.push(s);
            }
        }
    }
    out
}

/// What a flex item can combine with such a width.
fn items() -> Vec<BoxStyle> {
    let changes: [fn(&mut BoxStyle); 12] = [
        |_| {},
        |s| s.min_size[0] = px(0.),
        |s| s.min_size[0] = px(120.),
        |s| s.max_size[0] = LengthValue::Percent(100.),
        |s| s.max_size[0] = px(50.),
        |s| s.margin[3] = LengthValue::Auto,
        |s| s.margin[1] = px(7.),
        |s| s.flex_grow = 1.,
        |s| s.flex_shrink = 0.,
        |s| s.flex_basis = px(30.),
        |s| s.padding = [px(3.); 4],
        |s| s.overflow = [Overflow::Hidden; 2],
    ];
    let mut out = vec![];
    for (i, first) in changes.iter().enumerate() {
        for second in &changes[i..] {
            let mut s = flex(FlexDirection::Row);
            first(&mut s);
            second(&mut s);
            out.push(s);
        }
    }
    out
}

fn percentage() -> Node {
    let mut half = style(Display::Block);
    half.size[0] = LengthValue::Percent(50.);
    node(half, vec![text(BoxStyle::default())])
}

/// Each container around the item and a text, and that pair in a row that fits its content.
fn trees(container: &BoxStyle, item: &BoxStyle) -> Vec<Node> {
    let contents: [fn() -> Vec<Node>; 4] = [
        Vec::new,
        || vec![text(BoxStyle::default()), text(BoxStyle::default())],
        || {
            vec![node(
                flex(FlexDirection::Column),
                vec![text(BoxStyle::default())],
            )]
        },
        || vec![percentage(), text(BoxStyle::default())],
    ];
    let mut out = vec![];
    for content in contents {
        let tree = || {
            let item = node(item.clone(), content());
            node(container.clone(), vec![item, text(BoxStyle::default())])
        };
        out.push(tree());
        out.push(node(flex(FlexDirection::Row), vec![tree()]));
    }
    out
}

/// Checks every path against the general solvers, and the item against `equal` in the trees
/// that are the `same`.
fn compare(container: &BoxStyle, item: &BoxStyle, equal: &BoxStyle, same: impl Fn(usize) -> bool) {
    let pairs = trees(container, item)
        .into_iter()
        .zip(trees(container, equal));
    for (i, (a, b)) in pairs.enumerate() {
        let case = || format!("{i} {}", brief(container, item));
        let general = boxes(&solve(&a, 1));
        for layout in LAYOUTS {
            assert_eq!(boxes(&layout(&a)), general, "{}", case());
        }
        if same(i) {
            assert_eq!(general, boxes(&solve(&b, 1)), "{}", case());
        }
    }
}

/// The item's width is its flex base size, as wide as an automatic one (CSS Flexbox 1 §9.2.3).
/// The row that holds it can be wider at its min-content width.
#[test]
fn a_row_item_as_wide_as_its_content_is_sized_as_an_automatic_one() {
    for container in containers(FlexDirection::Row) {
        for automatic in items() {
            let mut item = automatic.clone();
            item.size[0] = keyword(SizeKeyword::MaxContent);
            compare(&container, &item, &automatic, |i| i % 2 == 0);
            item.size[0] = keyword(SizeKeyword::FitContent);
            compare(&container, &item, &automatic, |_| false);
        }
    }
}

/// The base size fits the row between the item's margins, and is at least the min-content
/// width. Chromium's and Firefox's sizes.
#[test]
fn a_row_item_that_fits_its_content_is_no_wider_than_the_row() {
    let mut item = flex(FlexDirection::Row);
    item.size[0] = keyword(SizeKeyword::FitContent);
    item.flex_shrink = 0.;
    let cases: [(f32, fn(&mut BoxStyle), f32); 8] = [
        (500., |_| {}, 400.),
        (320., |_| {}, 320.),
        (50., |_| {}, 80.),
        (320., |s| s.margin[1] = px(7.), 313.),
        (50., |s| s.margin = [px(0.), px(7.), px(0.), px(7.)], 80.),
        (320., |s| s.min_size[0] = px(350.), 350.),
        (320., |s| s.max_size[0] = px(90.), 90.),
        (320., |s| s.padding = [px(0.), px(3.), px(0.), px(3.)], 320.),
    ];
    for (width, change, expected) in cases {
        let mut row = flex(FlexDirection::Row);
        row.size[0] = px(width);
        let mut item = item.clone();
        change(&mut item);
        let texts = vec![text(BoxStyle::default()), text(BoxStyle::default())];
        let tree = node(row, vec![node(item, texts), text(BoxStyle::default())]);
        for layout in LAYOUTS {
            assert_eq!(boxes(&layout(&tree))[1][2], expected, "in {width}");
        }
    }
}

/// A column stretches only an automatic width (CSS Flexbox 1 §9.4.11).
#[test]
fn a_column_item_that_fits_its_content_is_not_stretched() {
    for container in containers(FlexDirection::Column) {
        for mut automatic in items() {
            automatic.align_self = AlignSelf::Start;
            let mut item = automatic.clone();
            item.align_self = AlignSelf::Stretch;
            item.size[0] = keyword(SizeKeyword::FitContent);
            compare(&container, &item, &automatic, |_| true);
        }
    }
}

#[test]
fn a_column_item_as_wide_as_its_content_overflows_the_column() {
    for container in containers(FlexDirection::Column) {
        for automatic in items() {
            let mut item = automatic.clone();
            item.size[0] = keyword(SizeKeyword::MaxContent);
            compare(&container, &item, &automatic, |_| false);
        }
    }
}

/// The text beside the item changes its size with it.
#[test]
fn an_edit_turns_such_a_width_into_an_automatic_one_and_back() {
    for direction in [FlexDirection::Row, FlexDirection::Column] {
        for container in containers(direction) {
            for automatic in items() {
                for width in [SizeKeyword::MaxContent, SizeKeyword::FitContent] {
                    let mut item = automatic.clone();
                    item.size[0] = keyword(width);
                    for tree in trees(&container, &item).into_iter().step_by(2) {
                        assert_edit(tree, &[0], automatic.clone());
                    }
                    for tree in trees(&container, &automatic).into_iter().step_by(2) {
                        assert_edit(tree, &[0], item.clone());
                    }
                }
            }
        }
    }
}

/// The properties of the two that the tests vary.
fn brief(container: &BoxStyle, item: &BoxStyle) -> String {
    let c = (container.size, container.flex_wrap);
    let limits = [item.min_size[0], item.max_size[0], item.flex_basis];
    let flex = [item.flex_grow, item.flex_shrink];
    let edges = (item.margin, item.padding[0], item.overflow[0]);
    format!(
        "{c:?}, item {:?} {limits:?} {flex:?} {edges:?}",
        item.size[0]
    )
}
