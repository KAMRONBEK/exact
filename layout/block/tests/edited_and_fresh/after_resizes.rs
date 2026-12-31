//! What resizes leave in the records, and what an edit after them costs.
use super::*;

/// Each width has the column inside measured, and the children keep no question asked for the
/// widths before. The edited text is one of many boxes in it.
#[test]
fn an_edit_after_many_widths_costs_what_it_does_after_one() {
    let growing = BoxStyle {
        flex_grow: 1.,
        flex_basis: LengthValue::Percent(0.),
        ..flex(FlexDirection::Column)
    };
    let page = BoxStyle {
        min_size: [LengthValue::Auto, px(844.)],
        ..flex(FlexDirection::Column)
    };
    let words = |n| text(style(Display::Block), n);
    let mut inside = vec![node(sized(px(50.), px(300.)), vec![words(1)]), words(30)];
    inside.extend((0..40).map(|_| block(vec![words(1)])));
    let page = node(growing, vec![node(page, inside), words(2)]);
    let tree = node(
        wide_column(300.),
        vec![node(style(Display::Grid), vec![page])],
    );
    let after = |widths: i32| {
        let mut edits: Vec<_> = (0..widths)
            .map(|n| Edit::Style(0, wide_column(500. - 7. * (widths - n) as f32)))
            .collect();
        edits.extend([Edit::Text(5, 2), Edit::Text(5, 3), Edit::Text(5, 2)]);
        let work = assert_fresh(tree.clone(), &edits);
        work.map(|charges| [charges[0], *charges.last().unwrap()])
    };
    let once = after(1);
    for [first, edit] in once {
        assert!(edit * 4 < first, "{once:?}");
    }
    assert_eq!(once, after(40));
}

/// A width asks the boxes in the growing one for their sizes. Their records take these questions
/// from a few widths and then start again, so an edit never costs a first layout. The next one
/// never costs twice that after one width.
#[test]
fn a_resize_leaves_few_questions_in_the_records() {
    let words = |n| text(style(Display::Block), n);
    let port = || node(sized(px(50.), px(30.)), vec![words(1)]);
    let list = block((0..10).map(|_| block(vec![port()])).collect());
    let growing = BoxStyle {
        flex_grow: 1.,
        flex_basis: LengthValue::Percent(0.),
        flex_wrap: FlexWrap::Wrap,
        ..flex(FlexDirection::Row)
    };
    let page = BoxStyle {
        min_size: [LengthValue::Auto, px(844.)],
        ..flex(FlexDirection::Column)
    };
    let inner = node(page, vec![port(), words(30), list]);
    let growing = node(growing, vec![inner, words(2)]);
    let tree = node(
        wide_column(300.),
        vec![node(flex(FlexDirection::Column), vec![growing])],
    );
    let width = |n: usize| wide_column(157. + 7. * n as f32);
    let edited = [1, 2, 3, 4, 5, 6].map(|widths| {
        let mut edits: Vec<_> = (0..widths).map(|n| Edit::Style(0, width(n))).collect();
        edits.extend([Edit::Text(5, 29), Edit::Text(5, 30)]);
        let [work, _] = assert_fresh(tree.clone(), &edits);
        [work[0], work[widths + 1], work[widths + 2]]
    });
    let [first, _, again] = edited[0];
    assert!(again * 4 < first, "{edited:?}");
    for [_, edit, next] in edited {
        assert!(edit < first && next < 2 * again, "{edited:?}");
    }
    // The caches hold the layouts at a few widths.
    let [one, many] = [1, 40].map(|n| layouts_after(&tree, (0..n).map(width)));
    assert!(many < 4 * one, "{one} layouts held, then {many}");
}

/// Each width asks the growing column of a row two questions. The records of two widths have
/// room for them, so an edit after a resize stops at the wrapping row of the text.
#[test]
fn an_edit_after_a_resize_stops_where_it_did_before() {
    let words = |n| text(style(Display::Block), n);
    let growing = || BoxStyle {
        flex_grow: 1.,
        flex_basis: LengthValue::Percent(0.),
        min_size: [px(0.), LengthValue::Auto],
        ..flex(FlexDirection::Column)
    };
    let wrapping = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..flex(FlexDirection::Row)
    };
    let line = || node(wrapping.clone(), vec![words(3), words(2)]);
    let message = || {
        let beside = node(growing(), vec![line(), words(20)]);
        row(vec![node(sized(px(32.), px(32.)), vec![]), beside])
    };
    let list = (0..12).map(|_| message()).collect();
    let list = node(flex(FlexDirection::Column), list);
    let content = BoxStyle {
        flex_shrink: 0.,
        min_size: [LengthValue::Auto, LengthValue::Percent(1.)],
        ..flex(FlexDirection::Column)
    };
    let page = |width| BoxStyle {
        size: [px(width), px(400.)],
        ..flex(FlexDirection::Column)
    };
    let content = node(content, vec![list]);
    let tree = node(page(500.), vec![node(growing(), vec![content])]);
    let edits = [Edit::Style(0, page(490.)), Edit::Text(8, 4)];
    let [cold, general] = assert_fresh(tree, &edits);
    for work in [cold, general] {
        assert!(work[2] * 8 < work[0], "{work:?}");
    }
}

/// A resize lays out a row whose items grow, and reads only that their automatic minimums fit. An
/// edit in one stops there while its minimum fits, and goes on to the row once it does not.
#[test]
fn an_edit_after_a_resize_stops_at_a_growing_item_of_a_row() {
    let words = |n| text(style(Display::Block), n);
    let growing = |grow| BoxStyle {
        flex_grow: grow,
        flex_basis: px(0.),
        ..flex(FlexDirection::Column)
    };
    for beside in [growing(1.), growing(2.), sized(px(90.), px(20.))] {
        let content = node(
            growing(1.),
            vec![words(3), node(sized(px(10.), px(10.)), vec![])],
        );
        let items = row(vec![content, node(beside, vec![words(2)])]);
        let below = (0..40).map(|_| words(3));
        let tree = Node(
            style(Display::Block),
            0,
            [items].into_iter().chain(below).collect(),
        );
        let edits = [
            Edit::Style(0, wide_column(500.)),
            Edit::Style(0, wide_column(470.)),
            Edit::Text(3, 2),
            Edit::Style(4, sized(px(260.), px(10.))),
            Edit::Style(0, wide_column(450.)),
            Edit::Style(4, sized(px(400.), px(10.))),
            Edit::Text(3, 1),
        ];
        let [work, _] = assert_fresh(tree, &edits);
        assert!(work[3] * 4 < work[0], "{work:?}");
    }
    // The item is itself a text or an image.
    let image = |width| images::loaded(width, 2);
    let images = [image(6), image(8), image(30), image(6)];
    for (contents, most) in [([3, 2, 4, 1], 5), (images, u32::MAX)] {
        let items = row(vec![
            text(growing(1.), contents[0]),
            node(growing(1.), vec![words(2)]),
        ]);
        let below = (0..40).map(|_| words(3));
        let tree = Node(
            style(Display::Block),
            0,
            [items].into_iter().chain(below).collect(),
        );
        let edits = [
            Edit::Style(0, wide_column(500.)),
            Edit::Style(0, wide_column(470.)),
            Edit::Text(2, contents[1]),
            Edit::Text(2, contents[2]),
            Edit::Text(2, contents[3]),
        ];
        let [work, _] = assert_fresh(tree, &edits);
        assert!(work[3] <= most, "{work:?}");
    }
}

/// The edited text keeps its size at the first width, so no box above it changes. The grid at the
/// second width is left to the general solver, for the word is wider than its column. The next
/// turn asks for that width again, where the text has one line and not three.
#[test]
fn a_resize_that_is_undone_with_an_edit_before_it_leaves_no_layout() {
    let words = |n| text(style(Display::Block), OFFERED + n);
    let columns = vec![block(vec![words(1)]), words(1)];
    let page = |width| sized(px(width), LengthValue::Auto);
    let tree = node(page(300.), vec![node(grid(Display::Grid, 2), columns)]);
    let narrow = || Edit::Style(0, page(60.));
    let undone = Edit::Undone(vec![Edit::Text(3, OFFERED + 3), narrow()]);
    assert_fresh(tree, &[undone, narrow()]);
}

/// A growing item is laid out at its content height and then at the height it grows to. The first
/// layout stays in the cache for the case that the item is asked again.
#[test]
fn a_growing_box_keeps_no_content_height_of_an_edit_that_is_undone() {
    let words = text(style(Display::Block), OFFERED + 5);
    assert_growing_box_is_fresh(words, 2, &[80.]);
}

/// The first layout of the growing item gives the height in percent no base and the second does, so
/// each asks the box between it and the text a question of its own.
#[test]
fn a_box_in_a_growing_box_keeps_no_height_of_an_edit_that_is_undone() {
    let words = text(style(Display::Block), OFFERED + 5);
    let half = sized(LengthValue::Auto, LengthValue::Percent(0.5));
    let child = node(half, vec![words]);
    assert_growing_box_is_fresh(child.clone(), 3, &[80.]);
    // The second resize of the turn takes the place of the first one's records.
    assert_growing_box_is_fresh(child, 3, &[80., 300.]);
}

/// `child` is in the growing item of a page. The text at `at` gets fewer words in a turn that is
/// undone, and then the page these widths. The new words keep the text's size at the page's first
/// width and take a line from it at the first of `widths`, which the next turn sets again.
#[track_caller]
fn assert_growing_box_is_fresh(child: Node, at: usize, widths: &[f32]) {
    let page = |width| BoxStyle {
        size: [px(width), px(400.)],
        ..flex(FlexDirection::Column)
    };
    let item = BoxStyle {
        flex_grow: 0.5,
        ..style(Display::Block)
    };
    let tree = node(page(300.), vec![node(item, vec![child])]);
    let mut undone = vec![Edit::Text(at, OFFERED + 3)];
    undone.extend(widths.iter().map(|&width| Edit::Style(0, page(width))));
    let again = Edit::Style(0, page(widths[0]));
    assert_fresh(tree, &[Edit::Undone(undone), again]);
}

/// The source of so many [`Offered`] words.
pub const OFFERED: i32 = 1_000_000;

/// Words that tell what they answered at the only width they were asked for, as an app's do. An
/// edit that finds the same answer there lays nothing out.
pub struct Offered {
    words: i32,
    widths: std::cell::RefCell<std::collections::BTreeSet<LayoutUnit>>,
}

impl Offered {
    pub fn new(words: i32) -> Self {
        let widths = Default::default();
        Self { words, widths }
    }
}

impl MeasureLeaf for Offered {
    fn natural_block_is_final(&self) -> bool {
        true
    }
    fn text_can_overflow(&self) -> bool {
        true
    }
    fn text_offer(&self, at: Option<LayoutUnit>) -> Result<Option<[LayoutUnit; 3]>, LeafFailure> {
        if at.is_some() {
            self.measure([at, None])?;
        }
        let widths = self.widths.borrow();
        let only = widths
            .first()
            .filter(|&&width| widths.len() == 1 && width >= units(40));
        let height = |width| {
            Words(self.words)
                .measure([Some(width), None])
                .map(|m| m.size[1])
        };
        only.map(|&width| Ok([width, height(width)?, units(0)]))
            .transpose()
    }
    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        self.widths.borrow_mut().extend(known[0]);
        Words(self.words).measure(known)
    }
}

/// The source of so many [`Plain`] words.
pub const PLAIN: i32 = 2_000_000;

/// Words with a baseline that say nothing of themselves until they are measured.
pub struct Plain(pub i32);

impl MeasureLeaf for Plain {
    fn natural_block_is_final(&self) -> bool {
        true
    }
    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        let mut metrics = Words(self.0).measure(known)?;
        metrics.baseline = Some(units(12).min(metrics.size[1]));
        Ok(metrics)
    }
}

/// The layouts held after `root` has had each of `widths`.
fn layouts_after(root: &Node, widths: impl Iterator<Item = BoxStyle>) -> usize {
    let mut registry = SolverRegistry::new(exact_layout_block::block_factory_with_measured_leaves);
    registry.flex = exact_layout_flex::flex_factory;
    registry.register_measured_leaves();
    let (mut tree, mut all) = (SimpleTree::default(), vec![]);
    insert(&mut tree, None, root, &mut all);
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    let whole = || Budget::new(u32::MAX);
    for width in widths {
        job.begin_txn();
        job.txn_set_style(all[0], width);
        let slices = LayoutCheckpoints::default();
        let roots = [(all[0], ConstraintSpace::default(), Solver::Flex)];
        let mut task = job.txn_revalidate_roots(&roots, &slices);
        slices
            .run_to_completion(task.as_mut(), &mut whole())
            .unwrap();
        drop(task);
        while !job.commit_txn(&mut whole()) {}
    }
    job.arena().fragment_count()
}

/// The second width finds a layout again that the first one made. The box around it asks for it
/// on the fast path and then by the general solver, which records at once.
#[test]
fn a_layout_found_by_both_solvers_is_recorded_after_two_widths() {
    let width = |n| Edit::Style(0, sized(px(n), LengthValue::Auto));
    let words = |n| text(style(Display::Block), n);
    let mut full = flex(FlexDirection::Row);
    full.size[1] = LengthValue::Percent(1.);
    let mut low = style(Display::Block);
    low.max_size[1] = px(50.);
    let half = node(
        sized(LengthValue::Percent(0.5), LengthValue::Auto),
        vec![words(1)],
    );
    let item = node(
        style(Display::Block),
        vec![half, node(full, vec![text(low, 7)])],
    );
    let page = node(
        sized(px(60.), LengthValue::Auto),
        vec![node(grid(Display::Grid, 2), vec![item])],
    );
    let row = Edit::Style(2, flex(FlexDirection::Row));
    let edits = [
        row,
        width(260.),
        width(165.),
        Edit::Text(4, 3),
        Edit::Text(6, 5),
    ];
    assert_fresh(page, &edits);
}

/// The proof that a list keeps its content height looks at 64 boxes at most, and an item that
/// has been proven counts as one of them. So the first layout has to ask for a proof of each item.
#[test]
fn a_resize_takes_the_height_of_a_long_list_as_it_does_that_of_a_short_one() {
    let work = [10, 20, 40].map(|lines| {
        let words = |n| text(style(Display::Block), n);
        // The general solver lays out both rows. The grid has no proof without a walk to it.
        let mut row = flex(FlexDirection::Row);
        row.flex_wrap = FlexWrap::WrapReverse;
        let line = || {
            let grid = node(style(Display::Grid), vec![]);
            node(
                column(),
                vec![node(row.clone(), vec![words(9), grid, words(3)])],
            )
        };
        let mut last = style(Display::Block);
        last.align_self = AlignSelf::LastBaseline;
        let list = node(column(), (0..lines).map(|_| line()).collect());
        let page = node(flex(FlexDirection::Row), vec![list, text(last, 2)]);
        let edits = [310., 330., 350.].map(|width| Edit::Style(0, wide_column(width)));
        assert_fresh(node(wide_column(300.), vec![page]), &edits)[0].clone()
    });
    for resize in 1..=3 {
        let [short, middle, long] = [0, 1, 2].map(|i| work[i][resize]);
        assert_eq!(long - middle, 2 * (middle - short), "{work:?}");
    }
}

/// The text is as high as its row, which its own height decides: measured without a height, then
/// laid out at that of the row. An edit that makes it shorter reaches the row, which is then 48 high
/// in Chromium and Firefox.
#[test]
fn a_shorter_text_lowers_the_row_that_gives_it_a_height() {
    for from in [390., 360., 320., 280.] {
        let mut clip = flex(FlexDirection::Row);
        clip.overflow = [Overflow::Hidden; 2];
        let mut col = flex(FlexDirection::Column);
        col.overflow = [Overflow::Hidden; 2];
        let tall = text(sized(px(60.), LengthValue::Percent(1.)), 8);
        let beside = text(style(Display::Block), 6);
        let page = |w: f32| sized(px(w), LengthValue::Auto);
        let row3 = node(clip, vec![node(col, vec![tall]), beside]);
        let root = node(
            page(from),
            vec![node(
                flex(FlexDirection::Row),
                vec![node(flex(FlexDirection::Row), vec![row3])],
            )],
        );
        let edits = [
            Edit::Text(6, 9),
            Edit::Style(0, page(300.)),
            Edit::Text(5, 7),
            Edit::Text(5, 3),
        ];
        assert_fresh(root, &edits);
    }
}

/// The first edit of the text keeps the size of the box around it, whose height the row then has
/// from before. The next one lays that box out at another height. The last one still reaches the
/// row, which is then 48 high in Chromium and Firefox.
#[test]
fn a_longer_text_raises_the_row_that_measured_it_before_an_edit() {
    let clipped = |s: BoxStyle| BoxStyle {
        overflow: [Overflow::Hidden; 2],
        ..s
    };
    let grows = || BoxStyle {
        flex_grow: 1.,
        flex_shrink: 0.,
        ..clipped(style(Display::Flex))
    };
    let tall = text(clipped(sized(px(144.), LengthValue::Percent(1.))), 1);
    let beside = text(style(Display::Block), 7);
    let inner = node(grows(), vec![node(grows(), vec![tall]), beside]);
    let mut page = style(Display::Grid);
    page.grid.columns = vec![GridTrackSize::Length(px(110.))];
    let edits = [Edit::Text(3, 2), Edit::Text(4, 1), Edit::Text(3, 8)];
    assert_fresh(node(page, vec![inner]), &edits);
}

/// The last edit asks the growing row again at its content width, which changes. The turn then lays
/// the row out at the width of its column and measures its height by that layout, not the first one.
#[test]
fn a_row_laid_out_again_in_a_turn_is_measured_by_its_later_layout() {
    let grows = BoxStyle {
        flex_grow: 1.,
        ..flex(FlexDirection::Row)
    };
    let words = |n| text(style(Display::Block), n);
    let wide = text(sized(px(144.), LengthValue::Auto), 1);
    let growing = node(grows, vec![row(vec![wide]), words(6)]);
    let column = node(flex(FlexDirection::Column), vec![growing]);
    let page = |w| {
        let mut s = sized(w, LengthValue::Auto);
        s.display = Display::Grid;
        s.grid.columns = vec![GridTrackSize::Fr(1.), GridTrackSize::Fr(2.)];
        s
    };
    let unshown = text(style(Display::None), 5);
    let root = node(
        page(LengthValue::Auto),
        vec![row(vec![column, words(9)]), unshown],
    );
    let edits = [
        Edit::Text(5, 8),
        Edit::Style(0, page(px(90.))),
        Edit::Text(8, 7),
        Edit::Style(0, page(px(200.))),
        Edit::Text(5, 6),
    ];
    assert_fresh(root, &edits);
}

/// The grid measures its first item with a given height before the text in it, half as high, has
/// changed. A resize back to that width finds a new question to the text, and an edit then asks
/// again what every box above answered, however many there are.
#[test]
fn an_edit_after_a_resize_back_reaches_every_box_above() {
    let page = |width| {
        let mut s = grid(Display::Grid, 0);
        s.size[0] = width;
        s.grid.columns = vec![GridTrackSize::Length(px(23.)), GridTrackSize::Fr(2.)];
        s
    };
    let half = BoxStyle {
        min_size: [px(99.), LengthValue::Auto],
        ..sized(px(144.), LengthValue::Percent(0.5))
    };
    let kinds: [fn(i32) -> i32; 4] = [|n| n, |n| -n, |n| OFFERED + n, |n| PLAIN + n];
    for (rows, words) in (1..4).flat_map(|rows| kinds.map(|words| (rows, words))) {
        let inner = text(half.clone(), words(5));
        let item = (0..rows).fold(inner, |inner, _| row(vec![inner]));
        let other = text(style(Display::Block), words(5));
        let root = node(page(LengthValue::Auto), vec![item, other]);
        let (inner, other) = (rows + 1, rows + 2);
        let edits = [
            Edit::Style(0, page(px(90.))),
            Edit::Text(other, words(9)),
            Edit::Text(inner, words(8)),
            Edit::Style(0, page(px(250.))),
            Edit::Text(other, words(9)),
            Edit::Text(inner, words(3)),
            Edit::Style(0, page(px(90.))),
            Edit::Text(other, words(4)),
            Edit::Text(inner, words(7)),
        ];
        assert_fresh(root, &edits);
    }
}

/// The fast path declines the row of a page that grows to its least height, so each width of the
/// page is measured and stands in the records below. An edit after many of them asks no more than
/// one does before the first.
#[test]
fn an_edit_after_many_widths_asks_what_it_did_before_them() {
    let words = |n| text(style(Display::Block), n);
    let growing = BoxStyle {
        flex_grow: 1.,
        flex_basis: LengthValue::Percent(0.),
        ..flex(FlexDirection::Column)
    };
    let page = BoxStyle {
        min_size: [LengthValue::Auto, px(844.)],
        ..flex(FlexDirection::Column)
    };
    let declined = BoxStyle {
        align_items: AlignItems::LastBaseline,
        ..flex(FlexDirection::Row)
    };
    let list = block((0..12).map(|_| block(vec![words(1)])).collect());
    let page = node(page, vec![node(declined, vec![list, words(2)]), words(2)]);
    let root = node(wide_column(300.), vec![node(growing, vec![page, words(2)])]);
    let resize = |n: i32| Edit::Style(0, wide_column(300. - 5. * n as f32));
    let turn = |n| [resize(n), Edit::Text(6, 2), Edit::Text(6, 1)];
    let mut edits: Vec<_> = (0..3).flat_map(turn).collect();
    edits.extend((3..17).map(resize));
    edits.extend((17..20).flat_map(turn));
    let [work, _] = assert_fresh(root, &edits);
    for turns in work[4..10].chunks(3).chain(work[24..].chunks(3)) {
        assert_eq!(turns[1..], [work[3]; 2], "{work:?}");
    }
}

/// The grid is measured as high as its content, then laid out at its largest height, which is less.
/// The record of its first item holds a question of each height, and an edit that wraps the text
/// in it has to find both.
#[test]
fn a_text_wraps_after_a_resize_that_measured_its_grid_higher() {
    let mut half = sized(LengthValue::Auto, LengthValue::Percent(0.5));
    half.display = Display::Grid;
    half.overflow = [Overflow::Hidden; 2];
    half.grid.columns = vec![
        GridTrackSize::Fr(1.),
        GridTrackSize::Fr(1.),
        GridTrackSize::Length(px(34.)),
    ];
    let mut limited = style(Display::Grid);
    limited.grid.columns = vec![GridTrackSize::Fr(1.), GridTrackSize::Auto];
    limited.size[0] = px(123.);
    limited.max_size[1] = px(30.);
    limited.flex_grow = 1.;
    let page = |width| BoxStyle {
        size: [width, LengthValue::Auto],
        ..flex(FlexDirection::Row)
    };
    let words = |n| text(style(Display::Block), n);
    let first = block(vec![block(vec![words(1)])]);
    let tall = node(half, vec![block(vec![block(vec![words(2)])])]);
    let root = node(
        page(LengthValue::Auto),
        vec![node(limited, vec![first, tall])],
    );
    let edits = [
        Edit::Text(4, 1),
        Edit::Style(0, page(px(150.))),
        Edit::Text(4, 1),
        Edit::Text(4, 6),
        Edit::Text(4, 9),
    ];
    assert_fresh(root, &edits);
}

/// The row of the page is as high as the first item after the resize, then as the longer second
/// text, and after the last edit as the first item again, whose text has grown since.
#[test]
fn an_item_gives_its_row_the_height_it_has_after_an_edit_that_kept_it() {
    let words = |n| text(style(Display::Block), n);
    let half = text(sized(LengthValue::Auto, LengthValue::Percent(0.5)), 5);
    let grows = BoxStyle {
        flex_grow: 1.,
        ..style(Display::Block)
    };
    let unseen = text(style(Display::None), 5);
    let grows = node(grows, vec![block(vec![half]), unseen]);
    let page = |width| {
        let mut s = grid(Display::Grid, 0);
        s.size[0] = width;
        s.grid.columns = vec![GridTrackSize::Auto, GridTrackSize::Fr(2.)];
        s
    };
    let column = node(flex(FlexDirection::Column), vec![grows, words(7)]);
    let root = node(page(LengthValue::Auto), vec![row(vec![column]), words(1)]);
    let edits = [
        Edit::Text(5, 1),
        Edit::Style(0, page(px(250.))),
        Edit::Text(6, 1),
        Edit::Text(8, 9),
        Edit::Text(5, 6),
        Edit::Text(8, 1),
    ];
    assert_fresh(root, &edits);
}

/// Both resizes leave the clipped column to the general solver, which asks its first text twice.
/// The second one asks only one of these questions anew. The record of the text still has to hold
/// the other, which placed it: a debug build asserts that.
#[test]
fn a_text_keeps_the_question_that_placed_it_when_a_resize_asks_only_the_other() {
    let words = |n| text(style(Display::Block), n);
    let page = |width| BoxStyle {
        size: [width, LengthValue::Auto],
        ..style(Display::Block)
    };
    let mut clipped = flex(FlexDirection::Column);
    clipped.overflow = [Overflow::Hidden; 2];
    let half = text(sized(px(144.), LengthValue::Percent(0.5)), 4);
    let column = node(clipped, vec![half, words(9)]);
    let beside = block(vec![row(vec![column, words(7)])]);
    let root = node(page(LengthValue::Auto), vec![beside, words(8)]);
    let edits = [
        Edit::Text(7, 8),
        Edit::Style(0, page(px(230.))),
        Edit::Text(7, 1),
        Edit::Style(0, page(px(250.))),
        Edit::Text(4, 9),
    ];
    assert_fresh_in(in_width(480), root, &edits);
}

/// The second turn is laid out at its new width, then again after its edit. The first layout hands
/// the clipped column over, which records at once the question that placed the half as high box.
/// What the turn before asked of it is recorded later, and must not take its place: a debug build
/// asserts that.
#[test]
fn a_box_keeps_the_question_that_placed_it_when_an_older_resize_is_recorded_after_it() {
    let words = |n| text(style(Display::Block), n);
    let page = |width| BoxStyle {
        size: [width, LengthValue::Auto],
        ..style(Display::Block)
    };
    let mut clipped = flex(FlexDirection::Column);
    clipped.overflow = [Overflow::Hidden; 2];
    let half = sized(px(144.), LengthValue::Percent(0.5));
    let column = node(clipped, vec![node(half, vec![words(2)]), words(3)]);
    let beside = block(vec![row(vec![column, words(6)])]);
    let root = node(page(LengthValue::Auto), vec![beside, words(2)]);
    let edits = [
        Edit::Text(8, 2),
        Edit::Style(0, page(px(200.))),
        Edit::Together(vec![Edit::Style(0, page(px(300.))), Edit::Text(5, 9)]),
    ];
    assert_fresh(root, &edits);
}

/// The first resize lays out the clipped column twice: at its height, where the column around it is
/// measured, and then lower. The second one finds the first of these layouts again.
#[test]
fn an_edit_reaches_a_layout_that_measured_a_box_before_the_one_that_placed_it() {
    let auto = LengthValue::Auto;
    let percent = LengthValue::Percent;
    let least = BoxStyle {
        min_size: [auto, percent(0.9)],
        ..column()
    };
    let high = |width, height| BoxStyle {
        size: [width, px(height)],
        ..column()
    };
    let clipped = BoxStyle {
        overflow: [Overflow::Hidden; 2],
        ..high(auto, 120.)
    };
    let at_most = |height| BoxStyle {
        max_size: [auto, px(height)],
        ..sized(px(20.), percent(1.))
    };
    let half = node(sized(auto, percent(0.5)), vec![node(at_most(45.), vec![])]);
    let tall = node(sized(auto, px(200.)), vec![]);
    let low = block(vec![node(sized(px(20.), px(100.)), vec![])]);
    let low = node(sized(auto, px(15.)), vec![low]);
    let page = node(least, vec![node(clipped, vec![tall, half]), low]);
    let root = |width, height| high(px(width), height);
    let low = |width| Edit::Style(8, sized(px(width), px(100.)));
    let edits = [
        low(30.),
        Edit::Style(0, root(90., 100.)),
        low(20.),
        Edit::Style(0, root(90., 200.)),
        Edit::Style(5, at_most(50.)),
    ];
    assert_fresh(node(root(300., 200.), vec![page]), &edits);
}

/// In the last turn but one, a run of the clipped column takes the number of one from before that
/// turn. The column has asked its table in between, and what it measured then still stands. The
/// table's next run has to share the number of that one (`joins_standing`), or its record names a
/// layout that the column did not place: a debug build asserts that.
#[test]
fn a_table_measured_by_a_run_in_between_is_placed_as_its_record_says() {
    let auto = LengthValue::Auto;
    let percent = LengthValue::Percent;
    let least = BoxStyle {
        min_size: [auto, percent(0.9)],
        ..column()
    };
    let high = |width, height| BoxStyle {
        size: [width, px(height)],
        ..column()
    };
    let clipped = BoxStyle {
        overflow: [Overflow::Hidden; 2],
        ..high(auto, 120.)
    };
    let as_high = sized(px(20.), percent(1.));
    let table = node(style(Display::Table), vec![node(as_high.clone(), vec![])]);
    let tall = node(sized(auto, px(200.)), vec![]);
    let low = node(sized(auto, px(15.)), vec![block(vec![block(vec![])])]);
    let page = node(least, vec![node(clipped, vec![tall, table]), low]);
    let resized = |width, height| Edit::Style(0, high(px(width), height));
    let mut padded = sized(auto, px(15.));
    padded.padding[0] = px(6.);
    let capped = BoxStyle {
        max_size: [auto, px(45.)],
        ..as_high
    };
    let edits = [
        Edit::Style(7, sized(px(45.), auto)),
        resized(90., 60.),
        Edit::Style(3, sized(px(30.), px(200.))),
        Edit::Together(vec![
            resized(150., 80.),
            Edit::Style(6, padded),
            resized(150., 200.),
        ]),
        Edit::Style(5, capped),
    ];
    assert_fresh(node(high(px(300.), 200.), vec![page]), &edits);
}

/// 0 grid > 1 block > { 2 box, 3 lanes, 4 text }
/// The resize forgets what the block had asked of the text, and the text is then taken out.
#[test]
fn a_box_that_a_resize_measured_can_be_removed() {
    let page = |width| {
        let mut page = grid(Display::Grid, 2);
        page.size[0] = px(width);
        page
    };
    let words = |n| text(style(Display::Block), n);
    let tree = node(
        page(300.),
        vec![block(vec![
            node(sized(px(127.), LengthValue::Auto), vec![]),
            node(grid(Display::GridLanes, 3), vec![]),
            words(5),
        ])],
    );
    for removed in [2, 3, 4] {
        for width in [250., 310.] {
            let edits = [Edit::Style(0, page(width)), Edit::Remove(removed)];
            assert_fresh(tree.clone(), &edits);
        }
    }
}

/// 0 block > 1 grid > 2 block > { 3 box, 4 lanes, 5 block > { 6 block > 7 text, 8 text } }
/// The text at index 7 was last asked by the root, before 6 was hidden and 5 contained it. The
/// second resize forgets what 2 had asked of 5, and an edit of that text passes the boxes between.
#[test]
fn an_edit_in_a_hidden_box_leaves_the_layouts_from_before_a_resize() {
    let with = |display, position| BoxStyle {
        position,
        ..style(display)
    };
    let shown = || style(Display::Block);
    let inside = node(shown(), vec![text(shown(), 3)]);
    let tree = block(vec![node(
        grid(Display::Grid, 2),
        vec![block(vec![
            node(sized(px(127.), LengthValue::Auto), vec![]),
            node(grid(Display::GridLanes, 3), vec![]),
            block(vec![inside, text(shown(), 4)]),
        ])],
    )]);
    let edits = [
        Edit::Style(7, with(Display::Block, Position::Absolute)),
        Edit::Style(6, with(Display::None, Position::Static)),
        Edit::Style(5, with(Display::Block, Position::Sticky)),
        Edit::Window(300),
        Edit::Text(8, 5),
        Edit::Window(250),
        Edit::Text(7, 2),
        Edit::Window(300),
        Edit::Style(6, shown()),
        Edit::Text(8, 2),
    ];
    assert_fresh(tree, &edits);
}

/// A grid keeps the widths that resizes gave it on record. An edit in one of its cards goes on to
/// the box around the grid, which asks for one width, and lays no grid out at each of them.
#[test]
fn an_edit_in_a_large_box_does_not_lay_it_out_at_every_width_on_record() {
    assert_edits_cost_less_than_a_page(|width, _, _| width);
    // An app that sets a text from the width of its window does both in one turn.
    assert_edits_cost_less_than_a_page(|width, _, text| Edit::Together(vec![width, text]));
    // A bar beside the grid becomes wider, and the page stays as wide as it is.
    assert_edits_cost_less_than_a_page(|_, bar, _| bar);
}

/// `resize` makes a turn from a new width of the page, one of the bar beside the grid, and a text
/// in a card.
fn assert_edits_cost_less_than_a_page(resize: impl Fn(Edit, Edit, Edit) -> Edit) {
    let words = |n| text(style(Display::Block), n);
    let page = |width| sized(px(width), LengthValue::Auto);
    let wrapping = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..flex(FlexDirection::Row)
    };
    let clipped = BoxStyle {
        overflow: [Overflow::Hidden; 2],
        ..flex(FlexDirection::Column)
    };
    let half = BoxStyle {
        leaf_sizing: LeafSizing::BlockText,
        ..sized(px(60.), LengthValue::Percent(0.5))
    };
    let card = |n| {
        let line = node(wrapping.clone(), vec![words(3), words(2)]);
        node(style(Display::Grid), vec![words(8 + n % 5), line])
    };
    let mut cards: Vec<_> = (0..24).map(card).collect();
    // The solver for simple boxes refuses this one.
    let refused = node(clipped, vec![text(half, 3), words(2)]);
    cards[1].2.push(row(vec![refused, words(2)]));
    let beside = block(vec![words(4), node(grid(Display::Grid, 4), cards)]);
    let line = row(vec![node(sized(px(100.), px(50.)), vec![]), beside]);
    let tree = node(page(1280.), vec![block(vec![line, words(1)])]);
    let last = 131;
    let mut edits = vec![];
    for n in 0..6 {
        let bar = sized(px(110. + 10. * n as f32), px(50.));
        edits.push(resize(
            Edit::Style(0, page(1270. - 10. * n as f32)),
            Edit::Style(3, bar),
            Edit::Text(126, 5 + n as i32 % 3),
        ));
        edits.push(Edit::Text(28 + 5 * n, 9 + n as i32 % 2));
        edits.push(Edit::Text(last, 3 + n as i32 % 3));
    }
    for work in assert_fresh(tree, &edits) {
        let in_cards = work[2..].iter().step_by(3);
        assert!(in_cards.max() <= Some(&work[0]), "{work:?}");
    }
}

/// Two runs of the general solver lay out the item with a percentage height inside: one measures
/// its content, the other gives the layout that is placed. The records inside hold what one of them
/// asked, and must not name the layout of the other.
#[test]
fn records_after_two_widths_and_an_edit_are_those_of_a_fresh_layout() {
    let words = |n| text(style(Display::Block), n);
    let page = |width| Edit::Style(0, sized(px(width), LengthValue::Auto));
    let half = sized(LengthValue::Auto, LengthValue::Percent(0.5));
    let item = block(vec![node(half, vec![words(3)])]);
    let items = vec![words(6), words(2), item, words(2)];
    let tree = node(
        sized(px(200.), LengthValue::Auto),
        vec![node(grid(Display::Grid, 2), items)],
    );
    let edits = [
        Edit::Together(vec![page(200.), Edit::Text(7, 12)]),
        page(140.),
        Edit::Text(2, 11),
        Edit::Together(vec![page(90.), Edit::Text(6, 4)]),
        Edit::Text(6, 6),
    ];
    assert_kept(&tree, &edits);
}

/// A resize leaves the layout of each card at the height of its content. A percentage height in the
/// cards has the edit after it go on to their grid, which measures every card and finds that layout.
#[test]
fn a_grid_measures_its_items_by_the_layouts_that_a_resize_left() {
    let page = |width| Edit::Style(0, sized(px(width), LengthValue::Auto));
    let half = sized(LengthValue::Auto, LengthValue::Percent(0.5));
    let line = |n| node(half.clone(), vec![text(style(Display::Block), n)]);
    let card = |n| node(grid(Display::Grid, 1), (0..12).map(|_| line(n)).collect());
    let cards = node(grid(Display::Grid, 1), (1..5).map(card).collect());
    let tree = block(vec![node(grid(Display::Grid, 1), vec![cards])]);
    let edits = [page(300.), Edit::Text(5, 9), page(280.), Edit::Text(5, 2)];
    let [work, _] = assert_fresh(tree, &edits);
    assert!(work[2].max(work[4]) < work[0], "{work:?}");
}

/// Two pictures share a row, and what is in them is as high as they are, so a height that is given
/// to the row could change them. The columns around it keep heights that are not definite, and a
/// resize lays each out once, as around a box that reads no height.
#[test]
fn columns_of_indefinite_height_are_laid_out_once_around_pictures() {
    let full = || node(sized(LengthValue::Auto, LengthValue::Percent(1.)), vec![]);
    let picture = || BoxStyle {
        flex_grow: 1.,
        flex_basis: LengthValue::Percent(0.),
        min_size: [px(0.); 2],
        aspect_ratio: Some(AspectRatio::new(3., 2.)),
        ..flex(FlexDirection::Column)
    };
    let pictures = || {
        row(vec![
            node(picture(), vec![full()]),
            node(picture(), vec![full()]),
        ])
    };
    let plain = || node(sized(LengthValue::Auto, px(40.)), vec![]);
    let column = || BoxStyle {
        flex_shrink: 0.,
        ..flex(FlexDirection::Column)
    };
    let resize = |feed: Node, columns: usize| {
        let narrow = BoxStyle {
            size: [px(100.), LengthValue::Auto],
            ..column()
        };
        let mut page = node(narrow, vec![feed]);
        for _ in 0..columns {
            page = node(column(), vec![page]);
        }
        let page = node(wide_column(300.), vec![page]);
        let widths = [290., 280.].map(|width| Edit::Style(0, wide_column(width)));
        let [work, _] = assert_fresh(page, &widths);
        work[2]
    };
    let around = |feed: &dyn Fn() -> Node| resize(feed(), 8) - resize(feed(), 4);
    assert_eq!(around(&pictures), around(&plain));
}

/// So is a block around an image that reads a height, as if the image read none.
#[test]
fn blocks_in_a_column_of_indefinite_height_are_laid_out_once_around_images() {
    let resize = |height, items: usize| {
        let image = BoxStyle {
            leaf_sizing: LeafSizing::Replaced {
                ratio_from_host: true,
            },
            ..sized(LengthValue::Auto, height)
        };
        let item = || block(vec![Node(image.clone(), images::loaded(4, 2), vec![])]);
        let list = node(column(), (0..items).map(|_| item()).collect());
        let widths = [290., 280.].map(|width| Edit::Style(0, wide_column(width)));
        let [work, _] = assert_fresh(node(wide_column(300.), vec![list]), &widths);
        work[2]
    };
    let around = |height| resize(height, 8) - resize(height, 4);
    assert_eq!(around(LengthValue::Percent(1.)), around(LengthValue::Auto));
}

/// The item is higher than its ratio makes it, and the row stretches it. Its percentage takes the
/// height that this gives, but only once the row is laid out again at the height it has.
#[test]
fn a_resize_lays_out_a_row_again_around_an_item_higher_than_its_ratio() {
    let item = BoxStyle {
        flex_grow: 1.,
        flex_basis: px(0.),
        min_size: [px(0.), LengthValue::Auto],
        aspect_ratio: Some(AspectRatio::new(2., 1.)),
        ..style(Display::Block)
    };
    let half = node(sized(px(20.), LengthValue::Percent(0.5)), vec![]);
    let high = node(sized(px(20.), px(60.)), vec![]);
    let feed = node(column(), vec![row(vec![node(item, vec![half, high])])]);
    let page = block(vec![node(sized(LengthValue::Auto, px(200.)), vec![feed])]);
    let widths = [150., 320.].map(|width| Edit::Style(0, sized(px(width), LengthValue::Auto)));
    assert_fresh(page, &widths);
}

/// A row lays out its column twice, first to measure it. That run keeps the item's first layout, and
/// the next run lays the item out again at a definite height, for the box in it that reads one. An
/// edit in the item stops there, as the records of both layouts are joined.
#[test]
fn an_edit_after_a_resize_stops_in_an_item_that_two_runs_of_its_column_laid_out() {
    let words = |n| text(style(Display::Block), n);
    let rigid = || BoxStyle {
        flex_shrink: 0.,
        ..flex(FlexDirection::Column)
    };
    let half = node(sized(LengthValue::Auto, LengthValue::Percent(0.5)), vec![]);
    let item = node(rigid(), vec![words(9), half]);
    let growing = BoxStyle {
        flex_grow: 1.,
        flex_basis: px(0.),
        ..rigid()
    };
    let rows = (0..20).map(|_| words(4));
    let feed = node(growing, [item].into_iter().chain(rows).collect());
    let page = node(wide_column(480.), vec![row(vec![feed])]);
    let edits = [
        Edit::Style(0, wide_column(300.)),
        Edit::Text(4, 1),
        Edit::Text(4, 3),
    ];
    let [work, _] = assert_fresh(page, &edits);
    assert!(work[3] * 4 < work[0], "{work:?}");
}

/// Two resizes in one turn. After them one box has a layout from the first of the two, and the
/// other one from the resize before the turn. The next resize replaces only the latter, and the
/// edit after it must not read the records of the layout that is gone.
#[test]
fn an_edit_after_two_resizes_in_one_turn_reads_no_record_of_a_layout_that_is_gone() {
    let window = |width, height| sized(px(width), px(height));
    let words = || vec![text(style(Display::Block), 3)];
    // Its width is the same in each window that is wide enough for it.
    let wide = BoxStyle {
        min_size: [px(0.), LengthValue::Auto],
        ..sized(px(110.), LengthValue::Auto)
    };
    let high = sized(px(50.), LengthValue::Percent(0.5));
    let page = node(
        window(80., 100.),
        vec![
            node(style(Display::Flex), vec![node(wide, words())]),
            node(high, words()),
        ],
    );
    let resize = |width, height| Edit::Style(0, window(width, height));
    let edits = [
        resize(90., 200.),
        Edit::Together(vec![resize(110., 200.), resize(130., 200.)]),
        resize(170., 300.),
        Edit::Text(3, 1),
    ];
    assert_fresh_in(in_width(600), page, &edits);
}

/// An edit records part of a resize, and a turn that is undone records the rest: it lays a box out
/// on the general solver at its width and edits a text. The records left then wait again. The next
/// resize keeps the same layouts as the one that waits, and must find their records.
#[test]
fn a_resize_after_an_undone_turn_finds_the_records_that_wait_again() {
    let window = |width| sized(px(width), px(300.));
    // As wide in each window from 240 on.
    let limited = BoxStyle {
        max_size: [px(120.), LengthValue::Auto],
        ..sized(LengthValue::Percent(0.5), LengthValue::Auto)
    };
    let words = || text(style(Display::Block), 3);
    let reverse = BoxStyle {
        flex_wrap: FlexWrap::WrapReverse,
        ..flex(FlexDirection::Row)
    };
    let mut rows = vec![node(limited.clone(), vec![node(reverse, vec![words()])])];
    // Enough records for an edit to leave most of them waiting.
    rows.extend((0..12).map(|n| {
        let inside = vec![block(vec![words(), words()]), words(), words()];
        let limited = Some(limited.clone()).filter(|_| n % 2 == 0);
        node(limited.unwrap_or_else(|| style(Display::Block)), inside)
    }));
    let resize = |width| Edit::Style(0, window(width));
    let [middle, last] = [39, 75];
    let edits = [
        resize(250.),
        resize(261.),
        Edit::Text(middle, 1),
        Edit::Undone(vec![resize(200.), Edit::Text(last, 2)]),
        resize(270.),
        resize(290.),
        Edit::Text(last, 1),
    ];
    assert_fresh_in(in_width(600), node(window(100.), rows), &edits);
}

/// A resize forgets why the layout of the page at the width before was right. An edit below then
/// takes that layout out, but not one that was dropped halfway and undone.
#[test]
fn an_older_layout_answers_again_after_an_edit_that_was_dropped_and_undone() {
    let mut item = style(Display::Block);
    item.margin[3] = px(-15.);
    let text_in_grid = node(style(Display::Grid), vec![text(item, -1)]);
    let page = block(vec![row(vec![row(vec![text_in_grid])])]);
    let (mut job, all, ..) = job_after(&in_width(320), &page, &[], Lay::Edited);
    let mut turn = |width, words: Option<i32>, polls: Option<usize>| {
        job.begin_txn();
        if let Some(words) = words {
            job.txn_set_leaf(all[4], images::source(words));
        }
        let roots = [(all[0], in_width(width), Solver::Block)];
        let slices = LayoutCheckpoints::default();
        let mut task = job.txn_revalidate_roots(&roots, &slices);
        if let Some(polls) = polls {
            for _ in 0..polls {
                assert!(slices.poll(task.as_mut(), &mut Budget::new(1)).is_pending());
            }
            drop(task);
            while job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
        } else {
            let done = slices.run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX));
            drop(task);
            done.unwrap();
            while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
        }
        let (mut now, accepted) = (vec![], job.accepted_fragment(all[0]).unwrap());
        boxes(
            &job,
            accepted,
            LayoutPoint::default(),
            &mut now,
            &mut vec![],
        );
        now.into_iter().map(|b| (b.1, b.2)).collect::<Vec<_>>()
    };
    turn(340, None, None);
    turn(340, Some(9), Some(3));
    turn(320, None, None);
    let now = turn(320, Some(3), None);
    let (fresh, _) = turns(&in_width(320), &page, &[Edit::Text(4, 3)], Lay::Fresh);
    let fresh: Vec<_> = fresh[0].iter().map(|b| (b.1, b.2)).collect();
    assert_eq!(now, fresh);
}
