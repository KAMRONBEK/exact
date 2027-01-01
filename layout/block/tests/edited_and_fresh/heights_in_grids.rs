//! An item that is as high as its row before a grid gives it that height. It keeps its layout
//! unless something in it follows from a height that is given.
use super::*;

const HALF: LengthValue = LengthValue::Percent(0.5);
const FULL: LengthValue = LengthValue::Percent(1.);

fn fixed(width: LengthValue, height: f32) -> Node {
    node(sized(width, px(height)), vec![])
}

pub fn high(height: f32) -> Node {
    fixed(LengthValue::Auto, height)
}

pub fn with(mut s: BoxStyle, edit: impl Fn(&mut BoxStyle)) -> BoxStyle {
    edit(&mut s);
    s
}

fn page(width: f32) -> BoxStyle {
    sized(px(width), LengthValue::Auto)
}

/// A grid of one column as wide as itself around `item`, in a page of 300px.
fn in_a_grid(item: Node) -> Node {
    let mut around = style(Display::Grid);
    around.grid.columns = [GridTrackSize::Length(FULL)].into_iter().collect();
    node(page(300.), vec![node(around, vec![item])])
}

/// The box at `left` in the order of the tree.
fn nth<'a>(at: &'a Node, left: &mut usize) -> Option<&'a Node> {
    if *left == 0 {
        return Some(at);
    }
    *left -= 1;
    at.2.iter().find_map(|child| nth(child, left))
}

/// The numbers are Chromium's: the x, y, width and height of each box in the item, in the order of
/// the tree. Firefox has the same but for two: it gives the ratio in the inner row no room beside
/// it, and does not stretch the last box along its column.
#[test]
fn what_follows_the_height_of_an_item_is_laid_out_at_the_height_of_its_row() {
    let plain = || style(Display::Block);
    let picture = with(sized(px(40.), LengthValue::Auto), |s| {
        s.leaf_sizing = LeafSizing::Replaced {
            ratio_from_host: true,
        };
    });
    let rigid = |s| with(s, |s| s.flex_shrink = 0.);
    let tall = || fixed(px(7.), 40.);
    let half = || node(sized(px(9.), HALF), vec![high(10.)]);
    let wide = with(plain(), |s| {
        s.aspect_ratio = Some(AspectRatio::new(2., 1.));
        s.flex_shrink = 0.;
    });
    let ratio = || node(wide.clone(), vec![]);
    let raised = with(plain(), |s| {
        s.margin[0] = LengthValue::Auto;
        s.margin[2] = px(-3.);
    });
    let edge = with(plain(), |s| s.padding[2] = px(2.));
    let repeating = with(style(Display::Grid), |s| {
        s.grid_container.auto_repeat[1] = Some(GridAutoRepeat {
            at: 0,
            tracks: vec![GridTrackSize::Length(px(20.))],
            fit: false,
        });
    });
    let wrapping = with(column(), |s| s.flex_wrap = FlexWrap::Wrap);
    let capped = with(column(), |s| s.max_size[1] = px(50.));
    let gaping = with(column(), |s| s.gap[1] = LengthValue::Percent(0.1));
    let full = with(rigid(plain()), |s| s.size[1] = FULL);
    let around = |s: &BoxStyle, inside: Node| node(s.clone(), vec![inside]);
    let empty = |s: &BoxStyle| node(s.clone(), vec![]);
    // Each with the box that brings in the cause, and what that box is without it.
    let cases: Vec<(Node, usize, BoxStyle, Vec<[f32; 4]>)> = vec![
        (
            node(
                wrapping,
                vec![empty(&plain()), empty(&edge), empty(&raised)],
            ),
            5,
            plain(),
            vec![
                [0., 0., 150., 0.],
                [150., 0., 150., 2.],
                [150., 3., 150., 0.],
            ],
        ),
        (
            node(repeating, [30., 10., 10., 10.].map(high).into()),
            2,
            style(Display::Grid),
            vec![
                [0., 0., 300., 30.],
                [0., 20., 300., 10.],
                [0., 40., 300., 10.],
                [0., 50., 300., 10.],
            ],
        ),
        (
            row(vec![ratio(), tall()]),
            3,
            plain(),
            vec![[0., 0., 80., 40.], [80., 0., 7., 40.]],
        ),
        (
            row(vec![
                around(&rigid(flex(FlexDirection::Row)), ratio()),
                tall(),
            ]),
            4,
            plain(),
            vec![[0., 0., 80., 40.], [0., 0., 80., 40.], [80., 0., 7., 40.]],
        ),
        (
            node(plain(), vec![half(), high(60.)]),
            3,
            plain(),
            vec![[0., 0., 9., 35.], [0., 0., 9., 10.], [0., 35., 300., 60.]],
        ),
        (
            row(vec![node(plain(), vec![half()]), fixed(px(7.), 60.)]),
            4,
            plain(),
            vec![
                [0., 0., 9., 60.],
                [0., 0., 9., 30.],
                [0., 0., 9., 10.],
                [9., 0., 7., 60.],
            ],
        ),
        (
            around(&capped, around(&full, high(70.))),
            3,
            rigid(plain()),
            vec![[0., 0., 300., 50.], [0., 0., 300., 70.]],
        ),
        (
            node(gaping, vec![high(10.), high(60.)]),
            2,
            column(),
            vec![[0., 0., 300., 9.], [0., 16., 300., 54.]],
        ),
        (
            node(
                column(),
                vec![
                    node(
                        sized(px(9.), LengthValue::Keyword(SizeKeyword::Stretch)),
                        vec![high(10.)],
                    ),
                    high(60.),
                ],
            ),
            3,
            plain(),
            vec![
                [0., 0., 9., 37.6875],
                [0., 0., 9., 10.],
                [0., 37.6875, 300., 32.3125],
            ],
        ),
        (
            node(
                with(flex(FlexDirection::Row), |s| s.size[0] = px(100.)),
                vec![
                    Node(picture.clone(), images::loaded(1, 4), vec![]),
                    node(rigid(sized(px(90.), px(60.))), vec![]),
                ],
            ),
            3,
            with(picture, |s| s.min_size[0] = px(0.)),
            vec![[0., 0., 15., 60.], [15., 0., 90., 60.]],
        ),
    ];
    for (item, cause, without, expected) in cases {
        let tree = in_a_grid(item);
        for how in [Lay::Fresh, Lay::FreshInSteps] {
            let first = turns(&ConstraintSpace::default(), &tree, &[], how).0;
            let found: Vec<_> = (first[0][3..].iter())
                .map(|(_, at, size, _)| [at.x, at.y, size.width, size.height])
                .collect();
            let expected: Vec<_> = expected
                .iter()
                .map(|all| all.map(|v| LayoutUnit::from_raw((v * 64.) as i32)))
                .collect();
            assert_eq!(found, expected, "the cause is in box {cause}");
        }
        let from = nth(&tree, &mut { cause }).unwrap();
        let [with, without] = [from.0.clone(), without].map(|s| Edit::Style(cause, s));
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

/// Each further grid adds as much to the first layout and to a resize as it does where nothing in
/// the item has a percentage. A percentage in the item refers to a box in it. The general solver
/// takes the resize in both, as each grid has more than four items and no columns of its own.
#[test]
fn an_item_as_high_as_its_row_is_laid_out_once() {
    let work = |around: Display, height: LengthValue, depth: usize| {
        let part = node(sized(px(20.), height), vec![high(10.)]);
        let item = node(style(Display::Block), vec![part]);
        let mut inside = node(style(around), vec![item, fixed(px(20.), 60.)]);
        for _ in 0..depth {
            let mut items = vec![node(column(), vec![inside])];
            items.extend((0..4).map(|_| high(0.)));
            inside = node(style(Display::Grid), items);
        }
        let narrower = [Edit::Style(0, page(290.))];
        assert_fresh(node(page(300.), vec![inside]), &narrower)[0].clone()
    };
    for around in [Display::Flex, Display::Block] {
        let added = |height: LengthValue| {
            let [more, less] = [3, 2].map(|depth| work(around, height.clone(), depth));
            [0, 1].map(|turn| more[turn] - less[turn])
        };
        assert_eq!(added(HALF), added(LengthValue::Auto));
    }
}

/// A minimum height of `100%` has a grid laid out again once the height around it is known, and a
/// `1fr` row then has a height before its item. The second time finds the item that stands, so a
/// further row in the item adds as much as where the grid is laid out once.
#[test]
fn an_item_that_stands_is_found_when_its_grid_is_laid_out_again() {
    let work = |least: LengthValue, rows: usize| {
        let growing = with(style(Display::Block), |s| {
            (s.flex_grow, s.flex_basis) = (1., LengthValue::Percent(0.));
        });
        let line = || row(vec![node(growing.clone(), vec![high(10.)])]);
        let item = node(column(), (0..rows).map(|_| line()).collect());
        let grid = with(style(Display::Grid), |s| {
            (s.flex_shrink, s.min_size[1]) = (0., least.clone());
            s.grid.rows = vec![GridTrackSize::Fr(1.)];
        });
        let inner = with(column(), |s| s.flex_shrink = 0.);
        let around = |s| {
            node(
                s,
                vec![node(
                    inner.clone(),
                    vec![node(grid.clone(), vec![item.clone()])],
                )],
            )
        };
        let sized = |width| with(column(), |s| s.size = [px(width), px(200.)]);
        let narrower = [Edit::Style(0, sized(290.))];
        assert_fresh(around(sized(300.)), &narrower)[0].clone()
    };
    let added = |least: LengthValue| {
        let [more, less] = [3, 2].map(|rows| work(least.clone(), rows));
        [0, 1].map(|turn| more[turn] - less[turn])
    };
    assert_eq!(added(FULL), added(px(20.)));
}

/// An edit in a card after a resize costs as much for each further card as where no box in the
/// cards has a percentage height. Here the percentage refers to a box in the card. The general
/// solver takes the edit, as the grid has more than four cards and no columns of its own.
#[test]
fn an_edit_after_a_resize_lays_out_no_other_card() {
    let work = |height: LengthValue, cards: usize| {
        let card = || {
            let part = node(sized(px(20.), height), vec![high(10.)]);
            let words = text(style(Display::Block), 3);
            node(
                style(Display::Block),
                vec![node(style(Display::Grid), vec![part]), words],
            )
        };
        let cards = (0..cards).map(|_| card()).collect();
        let edits = [Edit::Style(0, page(200.)), Edit::Text(6, 9)];
        let root = node(page(300.), vec![node(style(Display::Grid), cards)]);
        assert_fresh(root, &edits)[0].clone()
    };
    let added = |height: LengthValue| {
        let [more, less] = [12, 8].map(|cards| work(height.clone(), cards));
        more[2] - less[2]
    };
    assert_eq!(added(HALF), added(LengthValue::Auto));
}

/// A wrapping column breaks its lines at the height by its ratio, and has others at the height of
/// its row, which is that of its content.
#[test]
fn a_stretched_column_with_a_ratio_has_the_lines_of_its_row() {
    let wraps = with(sized(px(80.), LengthValue::Auto), |s| {
        s.display = Display::Flex;
        s.flex_direction = FlexDirection::Column;
        s.flex_wrap = FlexWrap::Wrap;
        s.aspect_ratio = Some(AspectRatio::new(1., 1.));
        s.grid_item.align_self = GridAlignment::Standard(AlignSelf::Stretch);
    });
    let item = node(wraps, vec![node(style(Display::Block), vec![]), high(90.)]);
    let edits = [
        Edit::Style(0, page(200.)),
        Edit::Style(3, sized(LengthValue::Auto, px(5.))),
    ];
    assert_fresh(in_a_grid(item), &edits);
}

/// The rule counts every box in the item that can take a width from its height. An absolute one
/// counts too, but its item keeps its layout, and is laid out again once a text beside it runs
/// down the page.
#[test]
fn a_text_that_turns_beside_an_absolute_ratio_has_the_item_laid_out_again() {
    let placed = with(sized(px(20.), LengthValue::Auto), |s| {
        s.position = Position::Absolute;
        s.aspect_ratio = Some(AspectRatio::new(2., 1.));
    });
    let level = text(style(Display::Block), 1);
    let down = with(level.0.clone(), |s| {
        s.writing.mode = WritingMode::VerticalRl
    });
    for turned in [
        down,
        with(level.0.clone(), |s| {
            s.aspect_ratio = Some(AspectRatio::new(2., 1.))
        }),
    ] {
        let words = text(style(Display::Block), 1);
        let inner = node(style(Display::Grid), vec![words, level.clone()]);
        let mut around = sized(px(9.), px(9.));
        around.position = Position::Relative;
        let beside = node(around, vec![node(placed.clone(), vec![])]);
        let mut item = row(vec![inner, beside, fixed(px(7.), 90.)]);
        for _ in 0..3 {
            item = node(style(Display::Block), vec![item]);
        }
        let tree = in_a_grid(item);
        let edits = [turned, level.0.clone()].map(|s| Edit::Style(8, s));
        assert_fresh(tree, &edits);
    }
}

/// The source of so many [`Short`] words.
pub const SHORT: i32 = 3_000_000;

/// Words of 8 by 16.
pub struct Short(pub i32);

impl MeasureLeaf for Short {
    fn natural_block_is_final(&self) -> bool {
        true
    }
    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        let width = known[0].unwrap_or(units(8 * self.0));
        let fit = (width.raw() / 64 / 8).max(1);
        let natural = units(16 * ((self.0 + fit - 1) / fit));
        let mut metrics = LeafMetrics::fixed([width, known[1].unwrap_or(natural)]);
        metrics.contributions[1] = MinMaxSizes::fixed(natural);
        if known[0].is_none() {
            metrics.contributions[0].min_content = units(8);
        }
        Ok(metrics)
    }
}

/// A text that runs down the page is as wide as its shortest lines need where a row asks for its
/// width, and the grid around it with it. The item is laid out again at the height of its row. The
/// numbers are Chromium's; Firefox gives the grid the width of the level text.
#[test]
fn a_text_that_runs_down_the_page_is_as_wide_as_its_shortest_lines() {
    let down = with(style(Display::Block), |s| {
        s.writing.mode = WritingMode::VerticalRl;
    });
    let level = text(style(Display::Block), SHORT + 5);
    let tree = |second: BoxStyle| {
        let inner = vec![level.clone(), text(second, SHORT + 5)];
        let item = row(vec![node(style(Display::Grid), inner)]);
        node(page(300.), vec![node(style(Display::Grid), vec![item])])
    };
    for how in [Lay::Fresh, Lay::FreshInSteps] {
        let boxes = turns(&in_width(320), &tree(down.clone()), &[], how).0;
        let sizes: Vec<_> = (boxes[0][3..].iter())
            .map(|(_, _, size, _)| [size.width, size.height])
            .collect();
        let expected = [[80, 56], [80, 16], [80, 40]].map(|size| size.map(units));
        assert_eq!(sizes, expected);
    }
    let edits = [down, level.0.clone()].map(|s| Edit::Style(5, s));
    assert_fresh(tree(level.0.clone()), &edits);
}

/// A percentage flex basis in a column counts once the column has the height of its row. The boxes
/// are those of Chromium and Firefox.
#[test]
fn a_percentage_flex_basis_counts_in_the_row_of_a_column() {
    let basis = with(style(Display::Block), |s| {
        s.flex_basis = LengthValue::Percent(1.5);
        s.flex_shrink = 0.;
        s.border.top = units(1);
        s.border.bottom = units(1);
    });
    let mut around = style(Display::Grid);
    around.grid.columns = vec![GridTrackSize::Length(px(20.))];
    let item = node(column(), vec![node(basis, vec![high(10.)])]);
    let tree = node(style(Display::Block), vec![node(around, vec![item])]);
    for how in [Lay::Fresh, Lay::FreshInSteps] {
        let boxes = turns(&in_width(320), &tree, &[], how).0;
        let sizes: Vec<_> = (boxes[0][2..].iter())
            .map(|(_, _, size, _)| [size.width, size.height])
            .collect();
        assert_eq!(
            sizes,
            [[20, 12], [20, 20], [20, 10]].map(|size| size.map(units))
        );
    }
}

/// A table cell without a height of its own fills its row, but that height is not definite, also
/// where the table is a grid. The cell keeps the layout that measured the row.
#[test]
fn a_cell_as_high_as_its_row_keeps_its_layout() {
    let cell = |inside| {
        let part = Some(BoxPart::TableCell);
        node(with(style(Display::Block), |s| s.part = part), inside)
    };
    let picture = node(sized(px(20.), FULL), vec![]);
    let small = node(style(Display::Grid), vec![picture, high(30.)]);
    let mut table = style(Display::Grid);
    table.grid.columns = vec![GridTrackSize::Length(px(100.)); 2];
    let words = text(style(Display::Block), SHORT + 5);
    let tree = |height| {
        let cells = vec![
            cell(vec![small.clone(), words.clone()]),
            cell(vec![high(height)]),
        ];
        node(style(Display::Block), vec![node(table.clone(), cells)])
    };
    let edits = [90., 10.].map(|height| Edit::Style(8, high(height).0));
    assert_fresh(tree(10.), &edits);
}

/// A percentage row of lanes has no height until the lanes have that of their row, and then
/// half of it. What can be scrolled in them follows. The numbers are Chromium's.
#[test]
fn a_percentage_row_of_lanes_counts_in_the_row_of_the_lanes() {
    let lanes = with(style(Display::GridLanes), |s| {
        s.overflow = [Overflow::Auto; 2];
        s.grid.rows = vec![
            GridTrackSize::Length(px(40.)),
            GridTrackSize::Length(HALF),
            GridTrackSize::Auto,
        ];
    });
    let words = text(style(Display::Block), SHORT + 5);
    let hidden = node(style(Display::None), vec![]);
    for (inside, height, scrolled) in [(hidden, 0, 40), (words, 72, 92)] {
        let item = node(lanes.clone(), vec![inside]);
        let tree = node(style(Display::Grid), vec![item]);
        for how in [Lay::Fresh, Lay::FreshInSteps] {
            let boxes = turns(&in_width(320), &tree, &[], how).0;
            let (_, _, size, (over, _)) = &boxes[0][1];
            assert_eq!([size.height, over.height], [height, scrolled].map(units));
        }
    }
}

/// Texts in one flexible column, narrower than it, whose height follows from that of their row.
#[test]
fn an_edit_in_a_flexible_column_shows_at_a_height_that_follows_the_row() {
    let ratio = |s: &mut BoxStyle| s.aspect_ratio = Some(AspectRatio::new(2., 1.));
    let half = |s: &mut BoxStyle| s.size[1] = HALF;
    let full = |s: &mut BoxStyle| s.size[1] = FULL;
    for given in [&ratio as &dyn Fn(&mut BoxStyle), &half, &full] {
        let words = |n| text(with(style(Display::Block), given), n);
        let mut around = style(Display::Grid);
        around.grid.columns = vec![GridTrackSize::Fr(1.); 2];
        let items = vec![words(3), high(50.), words(5), words(2)];
        let tree = node(page(300.), vec![node(around, items)]);
        let width = |width| Edit::Style(0, page(width));
        let edits = [
            Edit::Text(2, 9),
            width(200.),
            Edit::Text(4, 12),
            Edit::Text(2, 1),
            width(90.),
            Edit::Text(5, 7),
            Edit::Style(3, high(20.).0),
            Edit::Text(4, 2),
        ];
        assert_fresh(tree, &edits);
    }
}

/// An image with a percentage height is as wide as its source until its row is sized, and then makes
/// its column narrower. The grid keeps the height of the rows before, and they are stretched to it.
/// The heights are those of Chromium.
#[test]
fn an_edit_beside_rows_stretched_to_an_earlier_height_sizes_all_of_them() {
    let image = |size: [LengthValue; 2], source| {
        let mut s = sized(size[0], size[1]);
        s.leaf_sizing = LeafSizing::Replaced {
            ratio_from_host: true,
        };
        Node(s, source, vec![])
    };
    let wide = |source| image([FULL, LengthValue::Auto], source);
    let mut around = style(Display::Grid);
    around.grid.columns = vec![GridTrackSize::Fr(1.); 3];
    let by_row = image([LengthValue::Auto, HALF], images::loaded(8, 7));
    let by_column = image([HALF, LengthValue::Auto], 0).0;
    let sources = [(6, 5), (11, 10), (10, 5)].map(|(w, h)| wide(images::loaded(w, h)));
    let items = [vec![by_row], sources.to_vec()].concat();
    let tree = node(page(160.), vec![node(around, items)]);
    let edits = [Edit::Style(2, by_column)];
    assert_fresh(tree.clone(), &edits);
    let heights = turns(&in_width(300), &tree, &edits, Lay::Edited).0;
    let heights = heights.iter().map(|boxes| boxes[1].2.height.to_f64());
    assert_eq!(heights.collect::<Vec<_>>(), [110., 75.125]);
}
