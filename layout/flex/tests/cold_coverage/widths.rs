//! Columns and rows whose items' sizes depend on a width found from their content.

use super::*;

/// A text of `self.0` words, each 40 px wide on a 16 px line.
struct Text(i32);
impl MeasureLeaf for Text {
    fn natural_block_is_final(&self) -> bool {
        true
    }
    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        let word = px(40.).raw();
        let width = known[0].map_or(word * self.0, LayoutUnit::raw);
        let lines = |width: i32| {
            let on_a_line = (width / word).max(1);
            px(16. * ((self.0 + on_a_line - 1) / on_a_line) as f32)
        };
        let height = lines(width);
        let mut m = LeafMetrics::fixed([LayoutUnit::from_raw(width), known[1].unwrap_or(height)]);
        if known[0].is_none() {
            m.contributions[0].min_content = px(40.);
        }
        m.contributions[1] = MinMaxSizes::fixed(height);
        Ok(m)
    }
}

/// A flex box that neither shrinks nor has a minimum size.
fn flex(direction: FlexDirection, edit: impl Fn(&mut BoxStyle)) -> BoxStyle {
    let mut s = BoxStyle {
        display: Display::Flex,
        flex_direction: direction,
        flex_shrink: 0.,
        min_size: [LengthValue::Px(0.); 2],
        ..Default::default()
    };
    edit(&mut s);
    s
}
pub(super) fn row(edit: impl Fn(&mut BoxStyle)) -> BoxStyle {
    flex(FlexDirection::Row, edit)
}
pub(super) fn column(edit: impl Fn(&mut BoxStyle)) -> BoxStyle {
    flex(FlexDirection::Column, edit)
}
pub(super) fn root() -> (SimpleTree, NodeKey) {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, row(|s| s.size[0] = LengthValue::Px(300.)));
    (tree, root)
}
pub(super) fn text(
    tree: &mut SimpleTree,
    parent: NodeKey,
    words: i32,
    edit: impl Fn(&mut BoxStyle),
) {
    let mut style = row(edit);
    style.display = Display::Block;
    style.leaf_sizing = LeafSizing::BlockText;
    let leaf = tree.insert(Some(parent), style);
    tree.set_measured_leaf(leaf, tree.epoch(leaf), Some(std::rc::Rc::new(Text(words))))
        .unwrap();
}

/// The root's height, on which both solvers agree with every other box.
fn height(build: impl Fn() -> (SimpleTree, NodeKey)) -> LayoutUnit {
    let (fast, reference, _) = solve(build);
    assert_eq!(shapes(&fast), shapes(&reference));
    reference.fragments[reference.root.0 as usize].size.height
}

#[test]
fn a_column_narrowed_by_its_maximum_is_as_tall_as_its_wrapped_text() {
    let build = || {
        let (mut tree, root) = root();
        let outer = tree.insert(Some(root), column(|_| ()));
        let narrow = tree.insert(
            Some(outer),
            column(|s| s.max_size[0] = LengthValue::Px(50.)),
        );
        text(&mut tree, narrow, 2, |_| ());
        (tree, root)
    };
    assert_eq!(height(build), px(32.));
}

#[test]
fn a_column_is_as_tall_as_its_items_at_the_width_of_the_widest() {
    // The growing item is 30 px wide by itself, where its two words take two lines. The
    // 120 px text beside it in the column gives it room for one.
    let build = || {
        let (mut tree, root) = root();
        let outer = tree.insert(Some(root), row(|_| ()));
        let both = tree.insert(Some(outer), column(|_| ()));
        text(&mut tree, both, 3, |_| ());
        let line = tree.insert(Some(both), row(|_| ()));
        let grown = tree.insert(
            Some(line),
            column(|s| {
                s.size[0] = LengthValue::Px(30.);
                s.flex_grow = 1.;
            }),
        );
        text(&mut tree, grown, 2, |_| ());
        (tree, root)
    };
    assert_eq!(height(build), px(32.));
}

#[test]
fn a_percentage_width_set_by_an_edit_reads_the_width_of_the_widest_item() {
    // A column holds a 120 px text and an empty row, which an edit makes as wide as the
    // column. It went wrong only in a tree that already had a percentage, so
    // another box has one.
    let solvers = [flex_factory as SolverFactory, general_flex_factory];
    for (factory, whole) in solvers.into_iter().flat_map(|f| [(f, true), (f, false)]) {
        let (mut tree, root) = root();
        let half = row(|s| s.max_size[0] = LengthValue::Percent(0.5));
        tree.insert(Some(root), half);
        let both = tree.insert(Some(root), column(|_| ()));
        let line = tree.insert(Some(both), row(|_| ()));
        text(&mut tree, line, 3, |_| ());
        let empty = tree.insert(Some(both), row(|_| ()));
        let full = row(|s| s.size[0] = LengthValue::Percent(1.));
        let edited = edits::relaid_by(factory, whole, tree, root, &[(empty, full)]);
        let (_, size, _) = edited.iter().find(|s| s.0 == empty).unwrap();
        assert_eq!(size.width, px(120.));
    }
}

#[test]
fn a_stretched_item_shorter_at_the_width_of_the_line_shortens_its_column() {
    // The two words take two lines at 30 px and one at the 200 px of the box below them.
    let build = || {
        let (mut tree, root) = root();
        let both = tree.insert(Some(root), column(|s| s.min_size[0] = LengthValue::Auto));
        let line = tree.insert(Some(both), row(|_| ()));
        text(&mut tree, line, 2, |s| {
            s.size[0] = LengthValue::Px(30.);
            s.flex_grow = 1.;
        });
        tree.insert(Some(both), row(|s| s.size[0] = LengthValue::Px(200.)));
        (tree, root)
    };
    assert_eq!(height(build), px(16.));
}

#[test]
fn a_negative_margin_leaves_a_wrapping_row_as_wide_as_its_widest_item() {
    let build = || {
        let (mut tree, root) = root();
        let outer = tree.insert(Some(root), row(|_| ()));
        let wrapping = tree.insert(Some(outer), row(|s| s.flex_wrap = FlexWrap::Wrap));
        tree.insert(Some(wrapping), row(|s| s.margin[1] = LengthValue::Px(-3.)));
        text(&mut tree, wrapping, 1, |_| ());
        (tree, root)
    };
    let (fast, reference, _) = solve(build);
    assert_eq!(shapes(&fast), shapes(&reference));
    // The wrapping row comes third from last, before the two boxes around it.
    let wrapping = shapes(&reference).into_iter().rev().nth(2).unwrap();
    assert_eq!(wrapping.1.width, px(40.));
}

#[test]
fn a_wrapping_column_measures_its_items_at_its_own_width() {
    let build = || {
        let (mut tree, root) = root();
        let wrapping = tree.insert(
            Some(root),
            column(|s| {
                s.flex_wrap = FlexWrap::Wrap;
                s.size[0] = LengthValue::Px(120.);
            }),
        );
        text(&mut tree, wrapping, 5, |_| ());
        (tree, root)
    };
    assert_eq!(height(build), px(32.));
}

#[test]
fn a_percentage_height_reads_the_height_its_parent_stretched_to() {
    // The 16 px box makes the line's height. The column stretches to it, in a row whose own
    // height is indefinite.
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, column(|s| s.size[0] = LengthValue::Px(300.)));
    let line = tree.insert(Some(root), row(|_| ()));
    tree.insert(Some(line), row(|s| s.size = [LengthValue::Px(16.); 2]));
    let stretched = tree.insert(Some(line), column(|_| ()));
    let half = [LengthValue::Px(20.), LengthValue::Percent(0.5)];
    let half = tree.insert(Some(stretched), row(|s| s.size = half));
    let layout = turn(tree, root, flex_factory, true);
    let half = layout.fragments.iter().find(|f| f.node == half).unwrap();
    assert_eq!(half.size.height, px(8.));
}

#[test]
fn a_wrapping_column_takes_items_of_fixed_width_on_the_fast_path() {
    // Three items of 32 px break into two lines of a 70 px column.
    let build = || {
        let column = BoxStyle {
            flex_direction: FlexDirection::Column,
            flex_wrap: FlexWrap::Wrap,
            size: [LengthValue::Px(300.), LengthValue::Px(70.)],
            ..container()
        };
        let (mut tree, root) = flat(column, &[]);
        for _ in 0..3 {
            let boxed = tree.insert(
                Some(root),
                BoxStyle {
                    display: Display::Flex,
                    flex_direction: FlexDirection::Column,
                    size: [LengthValue::Percent(0.5), LengthValue::Auto],
                    ..Default::default()
                },
            );
            let text = tree.insert(
                Some(boxed),
                BoxStyle {
                    display: Display::Block,
                    leaf_sizing: LeafSizing::BlockText,
                    ..Default::default()
                },
            );
            tree.set_measured_leaf(text, tree.epoch(text), Some(std::rc::Rc::new(Words)))
                .unwrap();
        }
        (tree, root)
    };
    let (fast, reference, took_fast) = solve(build);
    assert_eq!(shapes(&fast), shapes(&reference));
    assert_eq!(shapes(&fast).last().unwrap().2[2].x, px(150.));
    assert!(took_fast);
}

#[test]
fn a_percentage_padding_adds_to_a_width_found_from_the_content() {
    // 10% of 300 px beside a 40 px word.
    for direction in [FlexDirection::Row, FlexDirection::Column] {
        let build = || {
            let mut tree = SimpleTree::default();
            let root = tree.insert(
                None,
                flex(direction, |s| {
                    s.size[0] = LengthValue::Px(300.);
                    s.align_items = AlignItems::FlexStart;
                }),
            );
            let padded = tree.insert(
                Some(root),
                row(|s| s.padding[1] = LengthValue::Percent(0.1)),
            );
            text(&mut tree, padded, 1, |_| ());
            (tree, root)
        };
        let (fast, reference, _) = solve(build);
        assert_eq!(shapes(&fast), shapes(&reference), "{direction:?}");
        let padded = shapes(&reference).into_iter().rev().nth(1).unwrap();
        assert_eq!(padded.1.width, px(70.), "{direction:?}");
    }
}

#[test]
fn a_column_item_with_a_negative_margin_inside_holds_its_widest_text() {
    // The row's max-content sum is 37 px, less than its 40 px word.
    let mut tree = SimpleTree::default();
    let sized = |s: &mut BoxStyle| {
        s.size[0] = LengthValue::Px(300.);
        s.align_items = AlignItems::FlexEnd;
    };
    let root = tree.insert(None, column(sized));
    let wrapping = tree.insert(Some(root), row(|s| s.flex_wrap = FlexWrap::Wrap));
    text(&mut tree, wrapping, 1, |_| ());
    let narrowing = row(|s| s.margin[1] = LengthValue::Px(-3.));
    tree.insert(Some(wrapping), narrowing);
    let layout = shapes(&turn(tree, root, general_flex_factory, false));
    let wrapping = layout.iter().find(|s| s.0 == wrapping).unwrap();
    assert_eq!(wrapping.1.width, px(40.));
}

/// An item whose content is smaller than its minimum takes no part in the shrinking (CSS
/// Flexbox 1 §9.7 step 2), so the others shrink more. That shows where a shrink factor is
/// less than 1. The sizes are Chromium's.
#[test]
fn an_item_under_its_minimum_leaves_the_shrinking_to_the_others() {
    let px = LengthValue::Px;
    let auto = LengthValue::Auto;
    let [row_, column_] = [0, 1];
    // The axis, the line's size and its items: words, shrink factor, basis, minimum and maximum.
    let cases = [
        (
            row_,
            80.,
            [40., 40., 120.],
            [
                (4, 0.4, auto, auto, auto),
                (1, 1., auto, auto, auto),
                (1, 1., auto, px(120.), auto),
            ],
        ),
        // Content as wide as the minimum takes part.
        (
            row_,
            100.,
            [72., 40., 120.],
            [
                (4, 0.4, auto, auto, auto),
                (1, 1., auto, auto, auto),
                (3, 1., auto, px(120.), auto),
            ],
        ),
        (
            row_,
            60.,
            [80., 90., 40.],
            [
                (6, 0.4, px(400.), px(30.), px(80.)),
                (1, 0.4, auto, px(90.), auto),
                (3, 0.3, px(180.), auto, auto),
            ],
        ),
        (
            column_,
            20.,
            [48., 128., 45.609375],
            [
                (3, 0.3, auto, px(48.), auto),
                (5, 0., px(128.), px(48.), auto),
                (4, 0.4, px(180.), px(0.), auto),
            ],
        ),
    ];
    for (case, (a, line, expected, items)) in cases.into_iter().enumerate() {
        let (fast, reference, took_fast) = solve(|| {
            let mut tree = SimpleTree::default();
            let style = flex([FlexDirection::Row, FlexDirection::Column][a], |s| {
                s.size[0] = px(200.);
                s.size[a] = px(line);
            });
            let root = tree.insert(None, style);
            for (words, shrink, basis, min, max) in items {
                let item = column(|s| {
                    (s.flex_shrink, s.flex_basis) = (shrink, basis);
                    (s.min_size[a], s.max_size[a]) = (min, max);
                });
                let item = tree.insert(Some(root), item);
                text(&mut tree, item, words, |_| {});
            }
            (tree, root)
        });
        assert_eq!(shapes(&fast), shapes(&reference), "case {case}");
        assert_eq!(took_fast, a == 0, "case {case}");
        let children = &fast.fragments[fast.root.0 as usize].children;
        let sizes: Vec<_> = (children.iter())
            .map(|c| fast.fragments[c.fragment.0 as usize].size)
            .map(|size| [size.width, size.height][a].to_f64())
            .collect();
        assert_eq!(sizes, expected, "case {case}");
    }
}

/// An item narrower than its content is laid out at that width only, not at its content's first.
#[test]
fn a_line_that_shrinks_its_item_costs_what_one_with_room_does() {
    let px = LengthValue::Px;
    let work = |width| {
        declined::check(|| {
            let mut tree = SimpleTree::default();
            let root = tree.insert(None, row(|s| s.size[0] = px(width)));
            let mut at = root;
            for level in 1..=4 {
                let limited = row(|s| {
                    (s.flex_shrink, s.min_size[0]) = (1., LengthValue::Auto);
                    s.max_size[0] = px(2000.);
                    if level == 4 {
                        s.flex_wrap = FlexWrap::Wrap;
                    }
                });
                at = tree.insert(Some(at), limited);
            }
            for _ in 0..4 {
                tree.insert(Some(at), row(|s| s.size = [px(90.), px(10.)]));
            }
            (tree, root)
        })
    };
    assert_eq!(work(200.), work(1000.));
}

/// The width that a line of indefinite width gives an item is indefinite. The column takes the
/// fast path at it, since nothing in it reads a percentage of that width.
#[test]
fn an_item_that_keeps_its_width_in_a_line_of_indefinite_width_takes_the_fast_path() {
    let steps = |definite| {
        let mut tree = SimpleTree::default();
        let line = tree.insert(None, row(|_| ()));
        let limited = column(|s| s.max_size[0] = LengthValue::Px(2000.));
        let item = tree.insert(Some(line), limited);
        tree.insert(Some(item), row(|s| s.size = [LengthValue::Px(90.); 2]));
        let space = ConstraintSpace {
            fixed: [Some((px(600.), Definite(definite))), None],
            ..Default::default()
        };
        declined::works_in(space, tree, line, &[])[0].1
    };
    assert_eq!(steps(false), steps(true));
}
