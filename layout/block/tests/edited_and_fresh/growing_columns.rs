//! Columns whose only growing item is a column again, each with a line of texts above it: the
//! screen, the pane and the page of an app, all of `flex: 1`. Its basis is `0%` on the web and
//! `0px` where an app writes it so.
use super::*;

const BASES: [LengthValue; 2] = [LengthValue::Percent(0.), LengthValue::Px(0.)];

fn growing(display: Display, basis: LengthValue, least: LengthValue) -> BoxStyle {
    BoxStyle {
        min_size: [LengthValue::Auto, least],
        flex_grow: 1.,
        flex_basis: basis,
        flex_direction: match display {
            Display::Flex => FlexDirection::Column,
            _ => FlexDirection::Row,
        },
        ..style(display)
    }
}

/// A column `height` tall. The texts of the lines are at 2, 5, 8 and so on. The innermost text,
/// of this many words, is the last box.
/// Every other column has the other basis, from the innermost, which has the first.
fn nested(
    depth: usize,
    height: f32,
    words: i32,
    bases: [LengthValue; 2],
    least: LengthValue,
) -> Node {
    let mut inside = vec![text(style(Display::Block), words)];
    for level in 0..depth {
        let basis = bases[level % 2];
        let title = text(growing(Display::Block, basis, LengthValue::Auto), 2);
        let line = node(flex(FlexDirection::Row), vec![title]);
        inside = vec![line, node(growing(Display::Flex, basis, least), inside)];
    }
    node(screen(height), inside)
}

/// The same basis everywhere, and each inside the other.
fn both_ways() -> [[LengthValue; 2]; 4] {
    let [percent, pixels] = BASES;
    [
        [percent; 2],
        [pixels; 2],
        [percent, pixels],
        [pixels, percent],
    ]
}

fn screen(height: f32) -> BoxStyle {
    BoxStyle {
        size: [px(200.), px(height)],
        ..flex(FlexDirection::Column)
    }
}

#[test]
fn an_edit_and_a_resize_show_in_columns_that_grow_in_each_other() {
    let last = |depth: usize| 3 * depth + 1;
    for depth in 1..=3 {
        for height in [40., 200., 700.] {
            let edits = [
                Edit::Text(last(depth), 60),
                Edit::Text(2, 30),
                Edit::Style(0, screen(120.)),
                Edit::Text(last(depth), 1),
                Edit::Style(0, screen(900.)),
                Edit::Text(2, 1),
            ];
            for bases in both_ways() {
                assert_fresh(nested(depth, height, 9, bases, LengthValue::Auto), &edits);
            }
        }
    }
}

/// What the first layout and each resize are charged, beside the same page with `min-height: 0`,
/// where no item asks for its content's height.
#[track_caller]
fn charges(page: impl Fn(LengthValue) -> Node, heights: [f32; 2]) -> [Vec<u32>; 2] {
    let resizes = heights.map(|height| Edit::Style(0, screen(height)));
    [LengthValue::Auto, px(0.)].map(|least| {
        let [whole, _] = assert_fresh(page(least), &resizes);
        whole
    })
}

/// Where the content fits, the page costs what it does without the question, but for one column
/// in a resize.
#[track_caller]
fn assert_laid_out_once(page: impl Fn(LengthValue) -> Node, heights: [f32; 2]) {
    let [asks, least] = charges(page, heights);
    let once = asks[0] == least[0]
        && asks
            .iter()
            .zip(&least)
            .all(|(&asks, least)| asks <= least + 9);
    assert!(once, "{asks:?} beside {least:?}");
}

/// Where it does not fit, some boxes are laid out up to twice more, however deep they stand.
#[track_caller]
fn assert_laid_out_thrice_at_most(page: impl Fn(LengthValue) -> Node, heights: [f32; 2]) {
    let [asks, least] = charges(page, heights);
    let bounded = asks[0] <= 3 * least[0] && asks[1..] <= least[1..];
    assert!(bounded, "{asks:?} beside {least:?}");
}

#[test]
fn columns_that_grow_in_each_other_are_not_laid_out_twice_at_each_level() {
    for bases in both_ways() {
        for depth in [4, 12] {
            let page = |words| move |least| nested(depth, 1000., words, bases, least);
            assert_laid_out_once(page(9), [990., 980.]);
            assert_laid_out_thrice_at_most(page(400), [990., 980.]);
        }
    }
}

/// A growing block in the growing column, around one block with margins of its own and in it. The
/// innermost text is the last box.
fn around_a_block(
    height: f32,
    words: i32,
    bases: [LengthValue; 2],
    least: LengthValue,
    aligned: AlignContent,
) -> Node {
    let mut line = style(Display::Block);
    line.margin = [px(7.), px(0.), px(11.), px(0.)];
    let mut card = style(Display::Block);
    card.margin = [px(3.), px(0.), px(5.), px(0.)];
    let list = node(
        card,
        vec![text(style(Display::Block), 2), text(line, words)],
    );
    let title = text(style(Display::Block), 2);
    let mut inner = growing(Display::Block, bases[0], least);
    inner.align_content = aligned;
    let page = node(
        growing(Display::Flex, bases[1], least),
        vec![title, node(inner, vec![list])],
    );
    node(screen(height), vec![page])
}

#[test]
fn an_edit_and_a_resize_show_in_a_block_that_grows_in_a_growing_column() {
    for height in [40., 100., 400.] {
        let edits = [
            Edit::Text(6, 60),
            Edit::Text(2, 9),
            Edit::Style(0, screen(90.)),
            Edit::Text(6, 1),
            Edit::Style(0, screen(900.)),
        ];
        for bases in both_ways() {
            for aligned in [AlignContent::Normal, AlignContent::Center] {
                let page = around_a_block(height, 9, bases, LengthValue::Auto, aligned);
                assert_fresh(page, &edits);
            }
        }
    }
}

/// Boxes that do not shrink show how much taller than its share the content of a column is.
#[test]
fn a_growing_box_is_as_tall_as_content_that_does_not_shrink() {
    for display in [Display::Flex, Display::Block] {
        for depth in 1..=3 {
            for basis in BASES {
                let mut inside = text(rigid(style(Display::Block)), 60);
                for level in 0..depth {
                    let display = if level == 0 { display } else { Display::Flex };
                    let grows = rigid(growing(display, basis, LengthValue::Auto));
                    // A block has no text beside another box.
                    let around = node(rigid(style(Display::Block)), vec![inside]);
                    inside = node(grows, vec![around]);
                }
                let mut narrow = screen(100.);
                narrow.size[0] = px(160.);
                let edits = [
                    Edit::Text(2 * depth + 1, 9),
                    Edit::Style(0, narrow),
                    Edit::Text(2 * depth + 1, 60),
                    Edit::Style(0, screen(900.)),
                    Edit::Text(2 * depth + 1, 200),
                    Edit::Style(0, screen(50.)),
                ];
                assert_fresh(node(screen(100.), vec![inside]), &edits);
            }
        }
    }
}

/// The page at many heights, so that the content is a little taller than its share in some.
#[track_caller]
fn assert_fresh_at_heights(root: impl Fn(f32) -> BoxStyle, inside: Vec<Node>) {
    let edits: Vec<_> = (1..=24)
        .map(|n| Edit::Style(0, root(8. * n as f32)))
        .collect();
    assert_fresh(node(root(400.), inside), &edits);
}

/// A growing item in a growing column.
fn in_a_page(item: Node, basis: LengthValue) -> Vec<Node> {
    let page = rigid(growing(Display::Flex, basis, LengthValue::Auto));
    vec![node(page, vec![item])]
}

#[test]
fn a_growing_block_ends_where_the_last_of_its_boxes_does() {
    let boxed = |s: BoxStyle| node(s, vec![text(style(Display::Block), 14)]);
    let mut margins = style(Display::Block);
    margins.margin = [px(20.), px(0.), px(30.), px(0.)];
    let mut moved = style(Display::Block);
    moved.position = Position::Relative;
    moved.inset[0] = px(-20.);
    let mut floats = style(Display::Block);
    floats.float = FloatSide::Left;
    floats.size = [px(40.), LengthValue::Auto];
    let card = || boxed(style(Display::Block));
    let contents: [&dyn Fn() -> Vec<Node>; 5] = [
        &|| vec![card(), boxed(margins.clone())],
        &|| vec![card(), node(margins.clone(), vec![])],
        &|| vec![card(), boxed(moved.clone())],
        &|| vec![boxed(floats.clone()), card()],
        &|| vec![card(), text(style(Display::Block), 14)],
    ];
    use AlignContent::{Center, End, Normal};
    for basis in BASES {
        for boxes in contents {
            for aligned in [Normal, Center, End] {
                let mut block = rigid(growing(Display::Block, basis, LengthValue::Auto));
                block.align_content = aligned;
                assert_fresh_at_heights(screen, in_a_page(node(block, boxes()), basis));
            }
        }
    }
}

/// After a resize the records say whether the column read the height of the item's content.
#[test]
fn an_edit_after_a_resize_shows_where_the_content_outgrows_its_share() {
    let page = |width| BoxStyle {
        size: [px(width), LengthValue::Auto],
        ..style(Display::Block)
    };
    let mut tall = style(Display::Block);
    tall.min_size[1] = px(50.);
    tall.margin[2] = px(20.);
    for basis in [LengthValue::Percent(0.), px(0.), px(24.)] {
        for display in [Display::Block, Display::Flex] {
            let words = text(style(Display::Block), 1);
            let grows = node(growing(display, basis, LengthValue::Auto), vec![words]);
            let mut column = screen(60.);
            column.size[0] = LengthValue::Auto;
            let column = node(column, vec![grows]);
            let edits = [
                Edit::Style(0, page(180.)),
                Edit::Style(3, tall.clone()),
                Edit::Style(0, page(170.)),
                Edit::Style(3, style(Display::Block)),
                Edit::Text(3, 60),
            ];
            assert_fresh(node(page(190.), vec![column]), &edits);
        }
    }
}

#[test]
fn a_growing_text_is_as_tall_as_its_lines() {
    for basis in BASES {
        let words = text(rigid(growing(Display::Block, basis, LengthValue::Auto)), 30);
        assert_fresh_at_heights(screen, in_a_page(words, basis));
    }
}

/// The innermost column is as tall as its content where the height around it is not definite,
/// and else as tall as the one around it, which is empty.
#[test]
fn a_column_lower_than_its_content_reads_a_definite_height() {
    let [percent, pixels] = BASES;
    let words = vec![text(rigid(style(Display::Block)), 30)];
    let inner = node(rigid(growing(Display::Flex, percent, px(0.))), words);
    let clips = node(rigid(growing(Display::Flex, pixels, px(0.))), vec![inner]);
    let title = text(rigid(style(Display::Block)), 9);
    let around = node(rigid(flex(FlexDirection::Column)), vec![title, clips]);
    assert_fresh_at_heights(screen, vec![around]);
}

/// Two growing items in a column with a least or a greatest height, or neither.
#[test]
fn growing_items_share_the_height_of_a_column_as_tall_as_its_content() {
    let auto = LengthValue::Auto;
    let tall = |[least, most]: [LengthValue; 2]| BoxStyle {
        size: [px(200.), auto],
        min_size: [auto, least],
        max_size: [auto, most],
        ..flex(FlexDirection::Column)
    };
    let roots: [&dyn Fn(f32) -> BoxStyle; 3] = [
        &|height| tall([px(height), auto]),
        &|height| tall([auto, px(height)]),
        &|_| tall([auto; 2]),
    ];
    for root in roots {
        for basis in BASES {
            for [least, shrinks] in [[auto; 2], [auto, px(0.)], [px(0.), auto], [px(0.); 2]] {
                for display in [Display::Flex, Display::Block] {
                    for height in [auto, LengthValue::Percent(0.5)] {
                        let half = sized(auto, height);
                        let half = node(half, vec![text(style(Display::Block), 14)]);
                        let inner = node(growing(display, basis, least), vec![half]);
                        let first = node(growing(Display::Flex, basis, auto), vec![inner]);
                        let words = vec![text(style(Display::Block), 30)];
                        let second = node(growing(Display::Flex, basis, shrinks), words);
                        assert_fresh_at_heights(root, vec![first, second]);
                    }
                }
            }
        }
    }
}

/// The content of a column as tall as it is taller than a negative margin, and lower.
#[test]
fn growing_items_follow_a_content_that_passes_a_negative_margin() {
    let page = |width| BoxStyle {
        size: [px(width), LengthValue::Auto],
        ..flex(FlexDirection::Column)
    };
    for bases in both_ways() {
        for display in [Display::Flex, Display::Block] {
            let mut items = bases.map(|basis| {
                let inside = node(style(Display::Block), vec![text(style(Display::Block), 9)]);
                node(growing(display, basis, LengthValue::Auto), vec![inside])
            });
            items[0].0.margin[0] = px(-100.);
            let mut edits = vec![];
            for (n, words) in [40, 9, 60, 1, 25, 9].into_iter().enumerate() {
                edits.push(Edit::Text(3, words));
                edits.push(Edit::Style(0, page(190. - 8. * n as f32)));
                edits.push(Edit::Text(6, [30, 1][n % 2]));
            }
            assert_fresh(node(page(200.), Vec::from(items)), &edits);
        }
    }
}

fn rigid(style: BoxStyle) -> BoxStyle {
    BoxStyle {
        flex_shrink: 0.,
        ..style
    }
}

#[test]
fn a_block_that_grows_in_a_growing_column_is_laid_out_once() {
    for bases in both_ways() {
        let page = |height, words| {
            move |least| around_a_block(height, words, bases, least, AlignContent::Normal)
        };
        assert_laid_out_once(page(900., 9), [800., 700.]);
        assert_laid_out_thrice_at_most(page(100., 90), [90., 80.]);
    }
}

/// Nothing is in the innermost block but a column that is empty and clips. The column
/// is a formatting context of its own, so no margin goes through it (CSS 2 §8.3.1).
#[test]
fn a_growing_block_around_an_empty_column_is_laid_out_once() {
    let page = |least| {
        let mut clips = flex(FlexDirection::Column);
        clips.overflow = [Overflow::Hidden; 2];
        let mut card = style(Display::Block);
        card.position = Position::Relative;
        card.margin = [px(3.), px(0.), px(5.), px(0.)];
        let card = node(card, vec![node(clips, vec![])]);
        let [outer, inner] = [Display::Flex, Display::Block].map(|d| growing(d, BASES[0], least));
        node(
            screen(400.),
            vec![node(outer, vec![node(inner, vec![card])])],
        )
    };
    assert_laid_out_once(page, [300., 200.]);
}

/// Boxes in an item of a column as tall as its content, with sizes and places that follow a height
/// once it is definite. A basis of `0px` gives the item a definite height, and one of `0%` stands
/// for `content` there (CSS Flexbox 1 §7.2.3, §9.8). The numbers are Chromium's. Firefox has
/// those of `0px` only for a ratio in a row itself, and those of `0%` for the others.
#[test]
fn an_item_of_a_basis_of_0px_gives_its_content_a_definite_height() {
    let high = |height| node(sized(LengthValue::Auto, px(height)), vec![]);
    let with = |edit: &dyn Fn(&mut BoxStyle)| {
        let mut s = style(Display::Block);
        edit(&mut s);
        s
    };
    let wraps = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..flex(FlexDirection::Column)
    };
    let raised = with(&|s| {
        s.margin[0] = LengthValue::Auto;
        s.margin[2] = px(-3.);
    });
    let edge = with(&|s| s.padding[2] = px(2.));
    let boxes = [style(Display::Block), edge, raised.clone()].map(|s| node(s, vec![]));
    let breaks = node(wraps, boxes.into());
    let mut repeats = style(Display::Grid);
    repeats.grid_container.auto_repeat[1] = Some(GridAutoRepeat {
        at: 0,
        tracks: vec![GridTrackSize::Length(px(20.))],
        fit: false,
    });
    let repeats = node(repeats, [30., 10., 10., 10.].map(high).into());
    let wide = with(&|s| {
        s.aspect_ratio = Some(AspectRatio::new(2., 1.));
        s.flex_shrink = 0.;
    });
    let beside_40 = |inside| {
        let tall = node(sized(px(7.), px(40.)), vec![]);
        node(flex(FlexDirection::Row), vec![inside, tall])
    };
    let row = node(
        rigid(flex(FlexDirection::Row)),
        vec![node(wide.clone(), vec![])],
    );
    let ratio = beside_40(node(wide.clone(), vec![]));
    let deeper = beside_40(row);
    // Each with the box that brings in the cause, and the box to look at: its x, y and width under
    // `0px`, then under `0%`.
    let cases = [
        (breaks, 4, 3, [[150, 0, 150], [0, 0, 300]]),
        (repeats, 1, 5, [[0, 50, 300], [0, 40, 300]]),
        (ratio, 2, 3, [[80, 0, 7], [0, 0, 7]]),
        (deeper, 3, 4, [[80, 0, 7], [0, 0, 7]]),
    ];
    let page = |width| BoxStyle {
        size: [px(width), LengthValue::Auto],
        ..flex(FlexDirection::Column)
    };
    for (mut item, cause, at, expected) in cases {
        for (basis, expected) in [px(0.), LengthValue::Percent(0.)].into_iter().zip(expected) {
            for grow in [0., 1.] {
                item.0.flex_basis = basis;
                item.0.flex_grow = grow;
                let tree = node(page(300.), vec![item.clone()]);
                for how in [Lay::Fresh, Lay::FreshInSteps] {
                    let first = turns(&ConstraintSpace::default(), &tree, &[], how).0;
                    let (_, place, size, _) = &first[0][at];
                    let found = [place.x, place.y, size.width];
                    assert_eq!(
                        found,
                        expected.map(units),
                        "box {at} at a basis of {basis:?}"
                    );
                }
                let (mut with, mut without) = (wide.clone(), style(Display::Block));
                match cause {
                    1 => {
                        with = item.0.clone();
                        without = with.clone();
                        without.grid_container = style(Display::Grid).grid_container;
                    }
                    4 => with = raised.clone(),
                    _ => {}
                }
                let [with, without] = [with, without].map(|s| Edit::Style(cause, s));
                let edits = [
                    without.clone(),
                    with.clone(),
                    Edit::Style(0, page(290.)),
                    without,
                    Edit::Style(0, page(280.)),
                    with,
                ];
                assert_fresh(tree, &edits);
            }
        }
    }
}

/// `repeat(auto-fill)` and `repeat(auto-fit)` rows fill a definite height, and the boxes past them
/// move down. A basis of `0px` makes the height of a column's item definite, one of `0%` does not,
/// and a row always gives its height to the grid in it. The places are Chromium's; Firefox never
/// repeats these rows.
#[test]
fn repeated_rows_fill_the_height_that_a_basis_of_0px_makes_definite() {
    let around = |s: BoxStyle, inside: Node| node(s, vec![inside]);
    let grid = |fit, width, basis| {
        let mut s = rigid(style(Display::Grid));
        (s.size[0], s.flex_basis) = (width, basis);
        s.grid_container.auto_repeat[1] = Some(GridAutoRepeat {
            at: 0,
            tracks: vec![GridTrackSize::Length(px(20.))],
            fit,
        });
        let kids = [30., 10., 10., 10.].map(|h| node(sized(LengthValue::Auto, px(h)), vec![]));
        node(s, kids.into())
    };
    let bases = [px(0.), LengthValue::Percent(0.)];
    let (fills, stays) = ([0, 20, 40, 50], [0, 20, 30, 40]);
    // The box that is the item, if it is not the grid itself, and the places under each basis.
    let cases = [
        (None, [fills, stays]),
        (Some(flex(FlexDirection::Column)), [fills, stays]),
        (Some(flex(FlexDirection::Row)), [fills, fills]),
        (Some(style(Display::Block)), [stays, stays]),
    ];
    let widths = [LengthValue::Auto, LengthValue::Percent(1.)];
    for ((holder, expected), width, fit) in cases
        .iter()
        .flat_map(|case| widths.iter().map(move |width| (case, width)))
        .flat_map(|(case, width)| [false, true].map(|fit| (case, width.clone(), fit)))
    {
        let item = |basis: LengthValue| match holder {
            None => grid(fit, width.clone(), basis),
            Some(s) => around(
                BoxStyle {
                    flex_basis: basis,
                    ..s.clone()
                },
                grid(fit, width.clone(), LengthValue::Auto),
            ),
        };
        let page = |basis: &LengthValue| {
            let column = BoxStyle {
                size: [px(300.), LengthValue::Auto],
                ..flex(FlexDirection::Column)
            };
            around(column, item(basis.clone()))
        };
        let first = 2 + usize::from(holder.is_some());
        for (basis, expected) in bases.iter().zip(expected) {
            for how in [Lay::Fresh, Lay::FreshInSteps] {
                let boxes = turns(&ConstraintSpace::default(), &page(basis), &[], how).0;
                let found = [0, 1, 2, 3].map(|i| boxes[0][first + i].1.y);
                assert_eq!(
                    found,
                    expected.map(units),
                    "{holder:?} {width:?} {basis:?}, fit: {fit}"
                );
            }
        }
        let [to_px, to_percent] = bases.clone().map(|b| Edit::Style(1, item(b).0));
        for (from, edits) in bases
            .iter()
            .zip([[to_percent.clone(), to_px.clone()], [to_px, to_percent]])
        {
            assert_fresh(page(from), &edits);
        }
    }
}

/// The last edit leaves the text on one line at the page's first width, and takes five of its six
/// lines at the second.
#[test]
fn an_edit_of_a_text_is_read_at_the_width_that_it_has_now() {
    let page = |width| BoxStyle {
        size: [px(width), LengthValue::Auto],
        ..style(Display::Block)
    };
    let mut edited = style(Display::Block);
    edited.margin[0] = LengthValue::Auto;
    let mut around = flex(FlexDirection::Column);
    around.flex_basis = LengthValue::Percent(0.);
    let mut screen = flex(FlexDirection::Column);
    screen.size[1] = px(20.);
    let texts = vec![text(edited, 6), text(style(Display::Block), 6)];
    let inside = node(flex(FlexDirection::Column), texts);
    let tree = node(
        page(300.),
        vec![node(screen, vec![node(around, vec![inside])])],
    );
    let edits = [
        Edit::Style(0, page(70.)),
        Edit::Text(5, 12),
        Edit::Style(2, flex(FlexDirection::Column)),
        Edit::Text(4, 1),
    ];
    assert_fresh(tree, &edits);
}

/// The height of a text's lines stays below it in a layout at a given height, whether the text is a
/// block or a column of its own.
#[test]
fn a_growing_text_that_is_a_column_keeps_its_item_as_tall_as_its_lines() {
    for basis in [LengthValue::Percent(0.), px(0.), LengthValue::Auto] {
        for display in [Display::Flex, Display::Block] {
            let lines = text(growing(display, basis, LengthValue::Auto), 60);
            let item = node(
                growing(Display::Flex, px(0.), LengthValue::Auto),
                vec![lines],
            );
            let below = text(style(Display::Block), 2);
            let page = node(screen(60.), vec![item, below]);
            assert_fresh(page, &[Edit::Text(2, 90), Edit::Text(2, 1)]);
        }
    }
}

/// A box that reaches beyond its place adds only its place to the content of a growing item.
#[test]
fn a_growing_item_is_no_higher_for_a_box_in_it_that_reaches_up() {
    let mut reaches = column();
    reaches.flex_outset = Some(Box::new(FlexOutset {
        by: [units(20), units(0), units(0), units(0)],
        fixed: units(0),
        unheld: units(0),
    }));
    (reaches.padding[2], reaches.flex_shrink) = (px(20.), 0.);
    let inner = node(sized(px(30.), px(10.)), vec![]);
    let grows = growing(Display::Flex, LengthValue::Percent(0.), LengthValue::Auto);
    let grows = node(grows, vec![node(reaches, vec![inner])]);
    for (height, item) in [(0., 10), (15., 15)] {
        let page = node(screen(height), vec![grows.clone()]);
        let found = turns(&in_width(320), &page, &[], Lay::Fresh).0;
        assert_eq!(found[0][1].2.height, units(item));
    }
}
