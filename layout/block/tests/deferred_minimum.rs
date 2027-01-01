//! A minimum is asked for only where it can change a size (LLP 1186, "Few questions").
use exact_layout::*;
use std::cell::Cell;
use std::rc::Rc;

fn px(v: i32) -> LayoutUnit {
    LayoutUnit::from_raw(v * 64)
}

/// The budget of a poll. The fast paths need one for the whole of a box, so polls of one unit
/// are answered by the general solvers.
const FAST: u32 = u32::MAX;
const GENERAL: u32 = 1;

/// Words of `word` px laid on lines 16 px tall. Counts the min-content questions.
struct Text {
    natural: i32,
    word: i32,
    unwrapped: bool,
    minimums: Rc<Cell<usize>>,
}

impl MeasureLeaf for Text {
    fn natural_block_is_final(&self) -> bool {
        true
    }
    fn unwrapped_text(&self) -> Result<Option<[LayoutUnit; 3]>, LeafFailure> {
        Ok(self.unwrapped.then(|| [px(self.natural), px(16), px(12)]))
    }
    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        let Some(w) = known[0] else {
            self.minimums.set(self.minimums.get() + 1);
            let mut m = LeafMetrics::fixed([px(self.natural), px(16)]);
            m.contributions[0].min_content = px(self.word);
            m.size[1] = known[1].unwrap_or(m.size[1]);
            m.baseline = Some(px(12).min(m.size[1]));
            return Ok(m);
        };
        let fit = self.word.max(w.raw() / 64 / self.word * self.word);
        let lines = match w < px(self.natural) {
            true => (self.natural + fit - 1) / fit,
            false => 1,
        };
        let mut m = LeafMetrics::fixed([w, px(16 * lines)]);
        m.contributions[1] = MinMaxSizes::fixed(m.size[1]);
        m.size[1] = known[1].unwrap_or(m.size[1]);
        m.baseline = Some(px(12).min(m.size[1]));
        Ok(m)
    }
}

fn registry() -> SolverRegistry {
    let mut r = SolverRegistry::new(exact_layout_block::block_factory);
    exact_layout_block::register_block(&mut r);
    exact_layout_flex::register_flex(&mut r);
    exact_layout_grid::register_grid(&mut r);
    r.register_measured_leaves();
    r
}

fn row(width: Option<i32>) -> BoxStyle {
    BoxStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Row,
        size: [
            width.map_or(LengthValue::Auto, |w| LengthValue::Px(w as f32)),
            LengthValue::Auto,
        ],
        ..Default::default()
    }
}

fn text() -> BoxStyle {
    BoxStyle {
        display: Display::Block,
        leaf_sizing: LeafSizing::BlockText,
        ..Default::default()
    }
}

/// A box with children, or a text of a natural width in words of 30 px.
enum Node {
    Box(BoxStyle, Vec<Node>),
    Text(BoxStyle, i32),
}

/// `root` holding three texts, the first two in a nested row when `nested`, laid out
/// once in `width` px. Returns each box's offset and size in its parent, and the
/// minimums asked.
fn lay_out(
    budget: u32,
    [root, text]: [BoxStyle; 2],
    width: i32,
    nested: bool,
    unwrapped: bool,
) -> (Vec<[LayoutUnit; 4]>, usize) {
    let texts = |all: &[i32]| -> Vec<Node> {
        let one = |&n| Node::Text(text.clone(), n);
        all.iter().map(one).collect()
    };
    let children = if nested {
        let mut children = vec![Node::Box(row(None), texts(&[120, 90]))];
        children.extend(texts(&[150]));
        children
    } else {
        texts(&[120, 90, 150])
    };
    lay_out_tree(budget, &Node::Box(root, children), width, unwrapped)
}

fn insert(tree: &mut SimpleTree, parent: Option<NodeKey>, node: &Node, source: &Text) -> NodeKey {
    match node {
        Node::Box(style, children) => {
            let key = tree.insert(parent, style.clone());
            for child in children {
                insert(tree, Some(key), child, source);
            }
            key
        }
        Node::Text(style, natural) => {
            let key = tree.insert(parent, style.clone());
            let text = Rc::new(Text {
                natural: *natural,
                minimums: source.minimums.clone(),
                ..*source
            });
            let epoch = tree.epoch(key);
            tree.set_measured_leaf(key, epoch, Some(text)).unwrap();
            key
        }
    }
}

fn lay_out_tree(
    budget: u32,
    root: &Node,
    width: i32,
    unwrapped: bool,
) -> (Vec<[LayoutUnit; 4]>, usize) {
    let (boxes, minimums, _) = lay_out_and_count(budget, root, width, unwrapped);
    (boxes, minimums)
}

/// Also returns the items read for the content widths of flex boxes, which only debug builds count.
fn lay_out_and_count(
    budget: u32,
    root: &Node,
    width: i32,
    unwrapped: bool,
) -> (Vec<[LayoutUnit; 4]>, usize, u32) {
    let minimums = Rc::new(Cell::new(0));
    let mut tree = SimpleTree::default();
    let source = Text {
        natural: 0,
        word: 30,
        unwrapped,
        minimums: minimums.clone(),
    };
    let root = insert(&mut tree, None, root, &source);
    let solver = tree.style(root).display.child_solver();
    let releases = LayoutReleases::default();
    let mut job = releases.job(1, 1, tree, registry());
    let space = ConstraintSpace::root(
        [Available::Definite(px(width)), Available::MaxContent],
        EnvRevision(0),
    );
    job.start(root, space, solver).unwrap();
    let mut read = 0;
    let answer = loop {
        let mut budget = Budget::new(budget);
        let polled = job.step(&mut budget);
        #[cfg(debug_assertions)]
        {
            read += budget.layout_work.content_width_items;
        }
        match polled {
            Poll::Done(answer) => break answer,
            Poll::Yielded => {}
            other => panic!("expected a layout: {other:?}"),
        }
    };
    let mut boxes = vec![];
    let mut stack = vec![answer.root];
    while let Some(id) = stack.pop() {
        job.arena().with(id, |f| {
            for c in f.children.iter() {
                job.arena().with(c.fragment, |child| {
                    boxes.push([c.offset.x, c.offset.y, child.size.width, child.size.height]);
                });
                stack.push(c.fragment);
            }
        });
    }
    (boxes, minimums.get(), read)
}

#[test]
fn a_row_that_fits_asks_no_minimum_and_one_that_shrinks_honours_it() {
    // The items' max-content widths sum to 360 px. Their minimums are 30 px each.
    for (width, nested) in [400, 360, 200, 60]
        .into_iter()
        .flat_map(|w| [(w, false), (w, true)])
    {
        let (deferred, asked) = lay_out(FAST, [row(Some(width)), text()], width, nested, true);
        let (eager, _) = lay_out(FAST, [row(Some(width)), text()], width, nested, false);
        let tree = if nested { "nested" } else { "flat" };
        assert_eq!(
            deferred, eager,
            "a deferred minimum moved a box in the {tree} row at {width} px"
        );
        if width >= 360 {
            assert_eq!(
                asked, 0,
                "the {tree} row asked for a minimum at {width} px, where it fits"
            );
        } else {
            assert!(
                asked > 0,
                "the {tree} row read no minimum at {width} px, where it shrinks"
            );
        }
    }
}

/// Checks that `root` has the same boxes from the fast path with and without texts that answer
/// their unwrapped size alone, and from the general solver. Returns the minimums asked.
#[track_caller]
fn minimums_asked(root: &Node, width: i32) -> usize {
    let (boxes, asked) = lay_out_tree(FAST, root, width, true);
    for (budget, unwrapped) in [(FAST, false), (GENERAL, true)] {
        let (others, _) = lay_out_tree(budget, root, width, unwrapped);
        assert_eq!(boxes, others, "{width} px");
    }
    asked
}

fn item(flex: [f32; 2], basis: LengthValue, children: Vec<Node>) -> Node {
    let style = BoxStyle {
        flex_direction: FlexDirection::Column,
        flex_grow: flex[0],
        flex_shrink: flex[1],
        flex_basis: basis,
        ..row(None)
    };
    Node::Box(style, children)
}

fn words(natural: i32) -> Node {
    Node::Text(text(), natural)
}

/// An empty block of a given width.
fn wide(width: i32) -> Node {
    let mut style = row(Some(width));
    style.display = Display::Block;
    Node::Box(style, vec![])
}

/// Two columns share a row from a zero basis. Only the texts wider than their column are asked,
/// and a column stays at its minimum where its share is less. A text as wide as a longest word before
/// it is never asked.
#[test]
fn a_column_that_grows_asks_only_the_texts_that_wrap() {
    let zero = || LengthValue::Px(0.);
    let column = |texts: [i32; 3]| item([1., 1.], zero(), texts.map(words).into());
    let root = Node::Box(
        row(None),
        vec![column([60, 210, 90]), column([30, 120, 30])],
    );
    let asked = [460, 420, 300, 160, 100, 40].map(|width| minimums_asked(&root, width));
    assert_eq!(asked, [0, 0, 1, 3, 4, 5]);
}

/// The same where the items shrink from the widths of their content.
#[test]
fn a_column_that_shrinks_asks_only_the_texts_that_wrap() {
    let column = |texts: [i32; 3]| item([0., 1.], LengthValue::Auto, texts.map(words).into());
    let root = Node::Box(
        row(None),
        vec![column([60, 210, 90]), column([30, 120, 30])],
    );
    let asked = [330, 260, 100, 40].map(|width| minimums_asked(&root, width));
    assert_eq!(asked, [0, 2, 3, 5]);
}

/// A column is as narrow as the widest minimum in it, so a text no wider than one before it is not
/// asked for its longest word, 30 px here (CSS Flexbox 1 §9.9.2, CSS Sizing 3 §5.1).
#[test]
fn a_text_no_wider_than_a_minimum_before_it_is_not_asked_for_its_own() {
    // A box around the children that has no room, so that its width is its minimum.
    let asked = |display, direction, first: Node, limit: fn(&mut BoxStyle), natural| {
        let mut style = text();
        limit(&mut style);
        let mut inner = row(None);
        (inner.display, inner.flex_direction) = (display, direction);
        let inner = Node::Box(inner, vec![first, Node::Text(style, natural)]);
        let narrow = item([0., 1.], LengthValue::Auto, vec![inner]);
        minimums_asked(&Node::Box(row(None), vec![narrow]), 10)
    };
    use FlexDirection::{Column, Row};
    let plain = |_: &mut BoxStyle| ();
    let padded = |s: &mut BoxStyle| s.padding[1] = LengthValue::Px(10.);
    let shifted = |s: &mut BoxStyle| s.margin[3] = LengthValue::Px(10.);
    let pulled = |s: &mut BoxStyle| s.margin[3] = LengthValue::Px(-10.);
    type Limit = fn(&mut BoxStyle);
    // The least length more than 10 px.
    let more = |s: &mut BoxStyle| s.padding[1] = LengthValue::Px(10. + 1. / 64.);
    let cases: [(Limit, i32); 5] = [
        (plain, 60),
        (padded, 50),
        (more, 49),
        (shifted, 50),
        (pulled, 70),
    ];
    for (display, direction) in [(Display::Flex, Column), (Display::Block, Row)] {
        for (limit, widest) in cases {
            let count = |natural| asked(display, direction, wide(60), limit, natural);
            assert_eq!(
                [count(widest), count(widest + 1)],
                [0, 1],
                "{display:?} {widest}"
            );
        }
        // The longest word of a text before it counts too, and that text itself is asked.
        let count = |natural| asked(display, direction, words(90), plain, natural);
        assert_eq!([count(30), count(31)], [1, 2], "{display:?}");
        assert_eq!(asked(display, direction, wide(0), plain, 40), 1);
        // A maximum keeps a wider text from deciding.
        let held = |s: &mut BoxStyle| s.max_size[0] = LengthValue::Px(60.);
        let looser = |s: &mut BoxStyle| s.max_size[0] = LengthValue::Px(61.);
        let count = |limit| asked(display, direction, wide(60), limit, 200);
        assert_eq!([count(held), count(looser)], [0, 1], "{display:?}");
    }
    // The minimums of a row add up.
    assert_eq!(asked(Display::Flex, Row, wide(60), plain, 40), 1);
}

/// Texts in a row fit a column together, and a text that fits in one round of the line is asked
/// where the next leaves it less.
#[test]
fn what_is_enough_for_a_text_depends_on_the_boxes_around_it() {
    let shared = |first: Node, second: Node| {
        let column = |child| item([1., 1.], LengthValue::Px(0.), vec![child]);
        Node::Box(row(None), vec![column(first), column(second)])
    };
    // The minimum of 200 px leaves the text 100 px after 150 px in the first round.
    let next_round = shared(wide(200), words(120));
    assert_eq!(minimums_asked(&next_round, 300), 1);
    let texts = |all: [i32; 2]| Node::Box(row(None), all.map(words).into());
    let asked = [160, 100, 80, 50].map(|half| {
        let root = shared(texts([60, 90]), wide(0));
        minimums_asked(&root, half * 2)
    });
    assert_eq!(asked, [0, 2, 2, 2]);
    // A block in the column asks only the text that wraps, and so does a grid of one column.
    for (display, columns) in [(Display::Block, 1), (Display::Grid, 1), (Display::Grid, 2)] {
        let mut inner = row(None);
        inner.display = display;
        inner.grid.columns = vec![GridTrackSize::Auto; columns];
        let root = shared(Node::Box(inner, [60, 120].map(words).into()), wide(0));
        let asked = [360, 160].map(|width| minimums_asked(&root, width));
        assert_eq!(asked, [0, columns]);
    }
}

/// A minimum that takes the whole line leaves none of the room that its sibling had before.
#[test]
fn a_minimum_that_fills_the_line_leaves_its_sibling_no_room() {
    let empty = item([1., 0.], LengthValue::Px(0.), vec![]);
    let column = item([1., 0.], LengthValue::Px(0.), vec![wide(200)]);
    let root = Node::Box(row(None), vec![column, empty]);
    minimums_asked(&root, 100);
}

/// Shrink factors under one share only part of the overflow, so the size that the line ends at
/// can be over a minimum that an earlier round went below.
#[test]
fn a_minimum_counts_in_every_round_of_the_line() {
    let column = |natural, shrink, minimum| {
        let children = vec![words(natural), wide(minimum)];
        item([0., shrink], LengthValue::Auto, children)
    };
    let root = Node::Box(
        row(None),
        vec![
            column(240, 0.1, 90),
            column(150, 0.25, 90),
            column(30, 1., 30),
        ],
    );
    minimums_asked(&root, 240);
}

/// Automatic columns that hold their unwrapped texts ask for no minimum, and a flexible column
/// asks where its share is less than its text.
#[test]
fn grid_columns_ask_for_minimums_where_they_do_not_fit() {
    let grid = |columns: Vec<GridTrackSize>| {
        let mut style = row(None);
        style.display = Display::Grid;
        style.grid.columns = columns;
        let texts = [60, 210, 90, 30].map(words);
        Node::Box(style, texts.into())
    };
    let auto = grid(vec![GridTrackSize::Auto; 2]);
    let asked = [310, 300, 200, 40].map(|width| minimums_asked(&auto, width));
    assert_eq!(asked, [0, 0, 4, 4]);
    let shared = grid(vec![GridTrackSize::Auto, GridTrackSize::Fr(1.)]);
    let asked = [400, 200, 40].map(|width| minimums_asked(&shared, width));
    assert_eq!(asked, [0, 4, 4]);
    let [narrow, wide] = [1., 3.].map(GridTrackSize::Fr);
    let uneven = grid(vec![GridTrackSize::Auto, narrow, wide]);
    let asked = [1000, 400].map(|width| minimums_asked(&uneven, width));
    assert_eq!(asked, [0, 4]);
    // A column that grows to a fixed width fits only at that width.
    let limits = [50., 100.].map(|w| GridTrackSize::Length(LengthValue::Px(w)));
    let limited = GridTrackSize::MinMax(Box::new(limits.into()));
    let mut style = row(None);
    style.display = Display::Grid;
    style.grid.columns = vec![limited, GridTrackSize::Auto];
    let limited = Node::Box(style, vec![words(60), words(150)]);
    let asked = [250, 210].map(|width| minimums_asked(&limited, width));
    assert_eq!(asked, [0, 1]);
}

fn columns(columns: Vec<GridTrackSize>, width: Option<i32>, texts: &[i32]) -> Node {
    let mut style = row(width);
    style.display = Display::Grid;
    style.grid.columns = columns;
    Node::Box(style, texts.iter().map(|&n| words(n)).collect())
}

fn length(width: f32) -> GridTrackSize {
    GridTrackSize::Length(LengthValue::Px(width))
}

/// A column that grows from a length to its content reads no minimum, not even where the grid
/// is asked for its own (CSS Grid 2 §12.5).
#[test]
fn a_column_with_a_length_for_its_minimum_asks_for_none() {
    use GridTrackSize::{Auto, Fr, MinMax};
    let from = |min, max| MinMax(Box::new((length(min), max)));
    for (column, reads_minimums) in [
        (from(0., Fr(1.)), false),
        (from(20., Auto), false),
        (Auto, true),
    ] {
        // The grid is an item that shrinks to its minimum.
        let grid = columns(vec![column; 2], None, &[60, 210, 90, 30]);
        let root = Node::Box(row(None), vec![grid, words(90)]);
        for width in [600, 200, 40] {
            let (boxes, asked) = lay_out_tree(GENERAL, &root, width, true);
            // The text beside the grid is asked where the line shrinks.
            assert_eq!(asked > 1, reads_minimums, "{asked} at {width} px");
            assert_eq!(boxes, lay_out_tree(GENERAL, &root, width, false).0);
            minimums_asked(&root, width);
        }
    }
}

/// Such a column still asks for the minimum of an item with a ratio. The grid sizes its columns
/// again once it has its rows, and an item of normal alignment is then as wide as its row's
/// height makes it, but at least as wide as its min-content width, here 30.
#[test]
fn a_ratio_in_a_low_row_leaves_an_item_as_wide_as_its_longest_word() {
    let from_zero = GridTrackSize::MinMax(Box::new((length(0.), GridTrackSize::Fr(1.))));
    let mut grid = columns(vec![from_zero], None, &[90]);
    let Node::Box(style, items) = &mut grid else {
        unreachable!()
    };
    style.grid.rows = vec![length(10.)];
    let Node::Text(style, _) = &mut items[0] else {
        unreachable!()
    };
    style.size[0] = LengthValue::Percent(1.);
    style.aspect_ratio = Some(AspectRatio::new(1., 1.));
    let root = Node::Box(row(None), vec![grid]);
    minimums_asked(&root, 300);
    let (boxes, _) = lay_out_tree(GENERAL, &root, 300, true);
    assert_eq!(boxes[1][2], px(30));
}

/// The only column that is not fixed takes the room beside the others, whatever its minimums
/// are within that room.
#[test]
fn the_only_automatic_column_asks_only_the_texts_that_do_not_fit() {
    let beside = |width| {
        columns(
            vec![length(100.), GridTrackSize::Auto],
            Some(width),
            &[60, 210, 90, 120],
        )
    };
    let asked = [310, 250, 210, 110].map(|width| minimums_asked(&beside(width), 400));
    assert_eq!(asked, [0, 1, 2, 2]);
    // Five texts in a row are at least 150 px wide, 10 px more than the room beside the gap.
    let grid = |column, span| {
        let mut style = row(Some(260));
        style.display = Display::Grid;
        style.gap[0] = LengthValue::Px(20.);
        style.grid.columns = vec![column, GridTrackSize::Auto];
        let (mut over_both, mut spaced) = (text(), text());
        over_both.grid_item.placement[0] = [GridLine::Span(span), GridLine::Auto];
        spaced.margin[1] = LengthValue::Px(20.);
        let texts = (0..5).map(|_| words(60)).collect();
        let items = vec![
            words(60),
            Node::Box(row(None), texts),
            Node::Text(over_both, 330),
            words(160),
            words(60),
            Node::Text(spaced, 150),
        ];
        Node::Box(style, items)
    };
    for span in [1, 2] {
        let grid = grid(length(100.), span);
        minimums_asked(&grid, 400);
        let (boxes, _) = lay_out_tree(FAST, &grid, 400, true);
        let second = |b: &[LayoutUnit; 4]| b[0] == px(120) && b[2] == px(150);
        assert!(boxes.iter().any(second), "{boxes:?}");
    }
    // A margin takes from the room.
    let mut spaced = text();
    spaced.margin[1] = LengthValue::Px(20.);
    let mut beside = columns(vec![length(100.), GridTrackSize::Auto], Some(250), &[60]);
    let Node::Box(_, items) = &mut beside else {
        unreachable!()
    };
    items.push(Node::Text(spaced, 140));
    minimums_asked(&beside, 400);
    // A column that grows to a fixed width shares the room.
    let limits = [length(50.), length(100.)];
    let grows = GridTrackSize::MinMax(Box::new(limits.into()));
    minimums_asked(
        &columns(vec![grows, GridTrackSize::Auto], Some(200), &[60, 140]),
        400,
    );
}

/// The general solver answers for a box around an item with a keyword limit. The block and the
/// grid around it still ask no text that fits.
#[test]
fn a_box_that_declines_its_widths_leaves_the_texts_around_it_unasked() {
    let mut limited = text();
    limited.max_size[0] = LengthValue::Keyword(SizeKeyword::MaxContent);
    let mut block = row(None);
    block.display = Display::Block;
    let declines = Node::Box(row(None), vec![Node::Text(limited, 60)]);
    let inner = vec![declines, words(90)];
    let mut grid = columns(vec![length(100.), GridTrackSize::Auto], Some(400), &[60]);
    let Node::Box(_, items) = &mut grid else {
        unreachable!()
    };
    items.extend([Node::Box(block, inner), words(60), words(120)]);
    assert_eq!(minimums_asked(&grid, 400), 1);
}

/// A box that shrinks to fit takes the room where it is wider unwrapped, so no text that fits the
/// room shows its minimum (CSS 2 §10.3.7, CSS Sizing 3 §5.2).
#[test]
fn a_box_that_shrinks_to_fit_asks_no_text_that_fits_its_room() {
    // Two lines, so that the row does not shrink its texts.
    let texts = |naturals: [i32; 2]| {
        let mut style = row(None);
        style.flex_wrap = FlexWrap::Wrap;
        Node::Box(style, naturals.map(words).into())
    };
    let absolute = |mut node| {
        let (Node::Box(style, _) | Node::Text(style, _)) = &mut node;
        style.position = Position::Absolute;
        node
    };
    let around = |display, direction, node| {
        let mut style = row(Some(200));
        (style.display, style.flex_direction) = (display, direction);
        style.align_items = AlignItems::FlexStart;
        style.position = Position::Relative;
        Node::Box(style, vec![node])
    };
    use FlexDirection::{Column, Row};
    for (root, asked) in [
        (around(Display::Flex, Row, absolute(words(90))), 0),
        (around(Display::Flex, Row, absolute(words(240))), 1),
        (around(Display::Flex, Row, absolute(texts([90, 150]))), 0),
        (around(Display::Block, Row, absolute(words(90))), 0),
        (around(Display::Block, Row, absolute(texts([90, 150]))), 0),
        (around(Display::Flex, Column, texts([90, 150])), 0),
        (around(Display::Flex, Column, texts([90, 240])), 1),
    ] {
        assert_eq!(minimums_asked(&root, 400), asked);
    }
}

/// A positioned text in a room of 50px. One that fits its box's own least width unwrapped makes the
/// box that wide whatever its longest word is.
#[test]
fn a_text_that_fits_the_least_width_of_its_box_is_not_asked_for_its_minimum() {
    let px = LengthValue::Px;
    let asked = |natural, least, limit: fn(&mut BoxStyle)| {
        let mut style = text();
        (style.position, style.min_size[0]) = (Position::Absolute, least);
        limit(&mut style);
        let mut around = row(Some(50));
        around.position = Position::Relative;
        let badge = Node::Text(style, natural);
        minimums_asked(&Node::Box(around, vec![badge]), 400)
    };
    let padded = |s: &mut BoxStyle| s.padding = [LengthValue::Px(10.); 4];
    let bordered = |s: &mut BoxStyle| {
        s.padding = [LengthValue::Px(10.); 4];
        s.box_sizing = BoxSizing::BorderBox;
    };
    let cases: [(i32, LengthValue, fn(&mut BoxStyle), usize); 9] = [
        (90, LengthValue::Auto, |_| (), 1),
        (90, px(60.), |_| (), 1),
        (90, px(90.), |_| (), 0),
        (120, px(100.), |_| (), 1),
        (90, LengthValue::Percent(2.), |_| (), 0),
        (90, px(90.), padded, 0),
        // The padding leaves 80px of the least width.
        (90, px(100.), bordered, 1),
        (60, px(100.), bordered, 0),
        // A minimum is over a maximum.
        (90, px(90.), |s| s.max_size[0] = LengthValue::Px(40.), 0),
    ];
    for (natural, least, limit, count) in cases {
        assert_eq!(asked(natural, least, limit), count, "{natural} {least:?}");
    }
}

/// `width: max-content` is as wide as the text on one line (CSS Sizing 3 §3.2). A limit narrows it
/// as it does a length.
#[test]
fn a_text_as_wide_as_its_one_line_is_not_asked_for_its_minimum() {
    let asked = |position, width, limit: fn(&mut BoxStyle)| {
        let mut style = text();
        (style.position, style.size[0]) = (position, LengthValue::Keyword(width));
        limit(&mut style);
        let (mut counts, mut widths) = (vec![], vec![]);
        for (display, direction) in [
            (Display::Block, FlexDirection::Row),
            (Display::Flex, FlexDirection::Row),
            (Display::Flex, FlexDirection::Column),
            (Display::Grid, FlexDirection::Row),
        ] {
            let mut around = row(Some(70));
            (around.display, around.flex_direction) = (display, direction);
            around.position = Position::Relative;
            let root = Node::Box(around, vec![Node::Text(style.clone(), 150)]);
            counts.push(minimums_asked(&root, 400));
            widths.push(lay_out_tree(FAST, &root, 400, true).0[0][2]);
        }
        (counts, widths)
    };
    let absolute = Position::Absolute;
    let widest = SizeKeyword::MaxContent;
    type Case = (
        Position,
        SizeKeyword,
        fn(&mut BoxStyle),
        [usize; 4],
        [i32; 4],
    );
    let cases: [Case; 8] = [
        (absolute, widest, |_| (), [0; 4], [150; 4]),
        (
            absolute,
            widest,
            |s| s.max_size[0] = LengthValue::Px(40.),
            [0; 4],
            [40; 4],
        ),
        (
            absolute,
            widest,
            |s| s.min_size[0] = LengthValue::Px(200.),
            [0; 4],
            [200; 4],
        ),
        (
            absolute,
            widest,
            |s| s.padding = [LengthValue::Px(5.); 4],
            [0; 4],
            [160; 4],
        ),
        // An item of a row or of an `auto` column can be narrower (CSS Flexbox 1 §4.5, CSS Grid 2
        // §6.6).
        (
            Position::Static,
            widest,
            |_| (),
            [0, 1, 0, 1],
            [150, 70, 150, 150],
        ),
        (absolute, SizeKeyword::MinContent, |_| (), [1; 4], [30; 4]),
        (absolute, SizeKeyword::FitContent, |_| (), [1; 4], [70; 4]),
        (
            absolute,
            widest,
            |s| s.max_size[0] = LengthValue::Keyword(SizeKeyword::MinContent),
            [1; 4],
            [30; 4],
        ),
    ];
    for (position, width, limit, counts, widths) in cases {
        assert_eq!(
            asked(position, width, limit),
            (counts.to_vec(), widths.map(px).to_vec()),
            "{position:?} {width:?}"
        );
    }
}

/// A `max-content` column is as wide as its items on one line, which is over every minimum
/// (CSS Grid 2 §12.5).
#[test]
fn a_max_content_column_asks_no_minimum() {
    use GridTrackSize::{Fr, MaxContent, MinContent};
    let free = || GridTrackSize::MinMax(Box::new((MaxContent, Fr(1.))));
    let to = |min, max| GridTrackSize::MinMax(Box::new((min, max)));
    for (first, count) in [
        (MaxContent, 0),
        (free(), 0),
        (to(MaxContent, GridTrackSize::Auto), 0),
        (to(MinContent, MaxContent), 2),
        (MinContent, 2),
    ] {
        let grid = columns(vec![first, length(50.)], Some(400), &[60, 40, 150, 40]);
        assert_eq!(minimums_asked(&grid, 400), count);
    }
    // Over two columns an item's minimum can go to one of them alone.
    let mut grid = columns(vec![MaxContent, MaxContent], Some(400), &[150]);
    let Node::Box(_, items) = &mut grid else {
        unreachable!()
    };
    let (Node::Box(style, _) | Node::Text(style, _)) = &mut items[0];
    style.grid_item.placement[0] = [GridLine::Auto, GridLine::Span(2)];
    assert_eq!(minimums_asked(&grid, 400), 1);
}

/// A row as wide as its content reads its items for its widest size and, where that does not fit, once
/// more for its least (CSS Sizing 3 §5.1). In a column, or a row that wraps, a text that fits is not
/// asked for its longest word.
#[test]
#[cfg(debug_assertions)]
fn a_row_that_does_not_fit_reads_its_items_once_more() {
    let held = |direction, wrap, texts: [i32; 5]| {
        let mut style = row(None);
        style.size[0] = LengthValue::Keyword(SizeKeyword::FitContent);
        (style.flex_direction, style.flex_wrap) = (direction, wrap);
        let mut around = row(None);
        around.flex_direction = FlexDirection::Column;
        Node::Box(around, vec![Node::Box(style, texts.map(words).into())])
    };
    let read = |root, width| lay_out_and_count(FAST, root, width, true).2;
    let chips = held(FlexDirection::Row, FlexWrap::Nowrap, [60; 5]);
    assert_eq!(
        [300, 200, 100].map(|width| read(&chips, width)),
        [5, 10, 10]
    );
    for (direction, wrap) in [
        (FlexDirection::Column, FlexWrap::Nowrap),
        (FlexDirection::Row, FlexWrap::Wrap),
    ] {
        let texts = held(direction, wrap, [60, 60, 300, 60, 60]);
        assert_eq!(minimums_asked(&texts, 200), 1, "{direction:?}");
    }
}

/// Only the first row of a grid that does not fit is asked a second time, and none where one
/// column takes the room.
#[test]
#[cfg(debug_assertions)]
fn a_grid_that_does_not_fit_asks_its_items_once() {
    for (columns, again) in [(1, 0), (2, 4)] {
        let mut style = row(None);
        style.display = Display::Grid;
        style.grid.columns = vec![GridTrackSize::Auto; columns];
        let line = || Node::Box(row(None), [60, 120].map(words).into());
        let grid = Node::Box(style, (0..8).map(|_| line()).collect());
        let read = [2000, 100].map(|width| lay_out_and_count(FAST, &grid, width, true).2);
        assert_eq!(read, [16, 16 + again], "{columns}");
    }
}

/// The least height of a text is that of its lines, not its narrowest width. The boxes
/// are Chromium's.
#[test]
fn a_column_that_shrinks_keeps_the_height_of_its_texts() {
    let column = |align_items| BoxStyle {
        flex_direction: FlexDirection::Column,
        align_items,
        size: [100., 40.].map(LengthValue::Px),
        ..row(None)
    };
    let center = || column(AlignItems::Center);
    let (mut margin, mut max, mut ratio) = (text(), text(), text());
    margin.margin[1] = LengthValue::Auto;
    max.max_size[0] = LengthValue::Px(60.);
    ratio.aspect_ratio = Some(AspectRatio::new(2., 1.));
    let wide = |x| [[0, 0, 100, 32], [x, 32, 90, 16], [0, 48, 100, 32]];
    let limited = [[20, 0, 60, 32], [20, 32, 60, 32], [20, 64, 60, 48]];
    let halved = [[0, 0, 100, 50], [5, 50, 90, 45], [0, 95, 100, 50]];
    for (case, styles, boxes) in [
        ("center", [center(), text()], wide(5)),
        ("end", [column(AlignItems::End), text()], wide(10)),
        (
            "auto margin",
            [column(AlignItems::Stretch), margin],
            wide(0),
        ),
        ("max-width", [center(), max], limited),
        ("ratio", [center(), ratio], halved),
    ] {
        for budget in [FAST, GENERAL] {
            for unwrapped in [true, false] {
                let (laid_out, _) = lay_out(budget, styles.clone(), 100, false, unwrapped);
                assert_eq!(laid_out, boxes.map(|b| b.map(px)), "{case}, {unwrapped}");
            }
        }
    }
}

/// A negative margin takes the sum of a wrapping row, its max-content width, below the width
/// of its widest item, whose minimum then bounds the sum (CSS Flexbox 1 §9.9.1).
#[test]
fn a_minimum_that_is_not_exact_does_not_widen_a_wrapping_row() {
    let wrapping = |margin: f32, texts: &[i32]| {
        let mut empty = row(None);
        empty.margin[1] = LengthValue::Px(-margin);
        let mut style = row(None);
        style.flex_wrap = FlexWrap::Wrap;
        let mut items = vec![Node::Box(empty, vec![])];
        items.extend(texts.iter().map(|&n| words(n)));
        Node::Box(style, items)
    };
    let block = |child| {
        let style = BoxStyle {
            display: Display::Block,
            ..row(None)
        };
        Node::Box(style, vec![child])
    };
    let grid = |child| {
        let mut style = row(None);
        style.display = Display::Grid;
        style.grid.columns = vec![GridTrackSize::Auto];
        style.justify_content = JustifyContent::Start;
        Node::Box(style, vec![child])
    };
    for width in [600, 205, 100] {
        let asked = minimums_asked(&grid(wrapping(7., &[210])), width);
        assert_eq!(asked, 1, "{width} px");
        minimums_asked(&grid(block(wrapping(7., &[210]))), width);
        minimums_asked(&grid(wrapping(190., &[210])), width);
        minimums_asked(&grid(grid(wrapping(7., &[210, 30]))), width);
    }
    let asked = minimums_asked(&grid(wrapping(7., &[210, 90])), 600);
    assert_eq!(asked, 0, "the sum is over every item");
}

/// The grid asks again for the width of an item whose content reads a height, once the rows
/// are sized. The two answers differ only in a minimum that nobody asked for, so the column
/// did not change, and the rows keep their sizes at the grid's maximum height. They shrink where
/// the item is the column that wraps, or a row that stretches it. The heights are Chromium's.
#[test]
fn a_minimum_that_was_not_asked_for_does_not_size_the_rows_again() {
    let (stretch, start) = (Some(AlignSelf::Stretch), Some(AlignSelf::Start));
    for (in_row, height) in [(None, 28), (stretch, 28), (start, 32)] {
        let mut grid = columns(
            vec![GridTrackSize::MinMax(Box::new((
                length(48.),
                GridTrackSize::Auto,
            )))],
            Some(120),
            &[],
        );
        let Node::Box(style, items) = &mut grid else {
            unreachable!()
        };
        style.max_size[1] = LengthValue::Px(60.);
        let mut short = text();
        short.min_size[1] = LengthValue::Px(15.);
        let mut narrow = text();
        narrow.min_size[0] = LengthValue::Px(10.);
        let mut column = row(None);
        column.flex_direction = FlexDirection::Column;
        column.flex_wrap = FlexWrap::Wrap;
        items.push(Node::Text(short, 150));
        column.align_self = in_row.unwrap_or_default();
        let wrapping = Node::Box(column, vec![Node::Text(narrow, 150)]);
        items.push(match in_row {
            Some(_) => Node::Box(row(None), vec![wrapping]),
            None => wrapping,
        });
        minimums_asked(&grid, 120);
        let (boxes, _) = lay_out_tree(FAST, &grid, 120, true);
        assert_eq!(boxes[0], [px(0), px(0), px(120), px(height)]);
    }
}

/// An item of `max-content` width is no narrower for a row, and as wide in the row's own
/// min-content width. A flex basis can make it narrower there, down to its content.
#[test]
fn an_item_as_wide_as_its_content_asks_for_no_minimum() {
    let strip = |change: fn(&mut BoxStyle)| {
        let mut style = row(None);
        style.size[0] = LengthValue::Keyword(SizeKeyword::MaxContent);
        change(&mut style);
        let rigid = BoxStyle {
            flex_shrink: 0.,
            ..text()
        };
        let tabs = [120, 90, 150].map(|n| Node::Text(rigid.clone(), n));
        Node::Box(style, tabs.into())
    };
    let limited = |s: &mut BoxStyle| {
        s.min_size[0] = LengthValue::Px(0.);
        s.max_size[0] = LengthValue::Percent(100.);
    };
    let mut wrapping = row(None);
    wrapping.flex_wrap = FlexWrap::Wrap;
    let mut column = row(None);
    column.flex_direction = FlexDirection::Column;
    let shrinks = item([0., 1.], LengthValue::Auto, vec![]);
    let Node::Box(shrinks, _) = shrinks else {
        unreachable!()
    };
    for outer in [row(None), wrapping, column] {
        let tree = |strip| Node::Box(outer.clone(), vec![strip]);
        let around = |strip| {
            Node::Box(
                row(None),
                vec![Node::Box(shrinks.clone(), vec![tree(strip)])],
            )
        };
        for width in [600, 100] {
            let limited = [tree(strip(limited)), around(strip(limited))];
            for (i, tree) in limited.iter().enumerate() {
                let asked = minimums_asked(tree, width);
                assert_eq!(asked, 0, "{i} in {width} px, {:?}", outer.flex_direction);
            }
            minimums_asked(&tree(strip(|_| {})), width);
            minimums_asked(&around(strip(|_| {})), width);
            minimums_asked(
                &around(strip(|s| s.flex_basis = LengthValue::Px(20.))),
                width,
            );
        }
    }
}

/// An automatic minimum is at most the item's maximum, so it raises no base that reaches that.
#[test]
fn an_item_whose_base_reaches_its_maximum_asks_no_minimum() {
    let wrapping = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..row(Some(200))
    };
    let asked = |max: f32| {
        let half = BoxStyle {
            flex_basis: LengthValue::Percent(0.5),
            flex_shrink: 0.,
            size: [LengthValue::Percent(1.), LengthValue::Auto],
            max_size: [LengthValue::Percent(max), LengthValue::Auto],
            ..text()
        };
        let texts = [120, 90].map(|natural| Node::Text(half.clone(), natural));
        minimums_asked(&Node::Box(wrapping.clone(), texts.into()), 200)
    };
    assert_eq!(asked(0.5), 0);
    assert!(asked(0.6) > 0);
}
