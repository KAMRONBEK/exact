//! A wrapping column breaks its line at a height once that is given, and gets wider.
use super::*;

/// A column with a height, which gives each item its own.
fn root(items: Vec<Node>) -> Node {
    let given = BoxStyle {
        size: [px(320.), px(400.)],
        ..column()
    };
    node(given, items)
}

fn row() -> BoxStyle {
    BoxStyle {
        flex_shrink: 0.,
        ..style(Display::Flex)
    }
}

fn limited(s: BoxStyle) -> BoxStyle {
    BoxStyle {
        max_size: [LengthValue::Auto, px(25.)],
        ..s
    }
}

fn wrapping(items: Vec<Node>) -> Node {
    let wraps = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        flex_shrink: 0.,
        min_size: [LengthValue::Auto, px(0.)],
        ..column()
    };
    node(wraps, items)
}

fn rigid(width: f32, height: f32) -> Node {
    let s = BoxStyle {
        flex_shrink: 0.,
        ..sized(px(width), px(height))
    };
    node(s, vec![])
}

/// The column is 26 high, and breaks once the 25 of the box around it are given.
#[test]
fn a_limit_that_becomes_a_height_breaks_the_line() {
    let around = BoxStyle {
        size: [px(90.), LengthValue::Auto],
        ..limited(row())
    };
    let items = vec![text(style(Display::Block), 2), rigid(200., 10.)];
    let centered = BoxStyle {
        align_items: AlignItems::Center,
        ..row()
    };
    let given = BoxStyle {
        size: [LengthValue::Auto, px(60.)],
        ..column()
    };
    assert_fresh(
        node(centered, vec![node(around, vec![wrapping(items)])]),
        &[Edit::Style(0, given)],
    );
}

/// The edited row keeps its size, and the one around it gives it that as a height all the
/// same. In Chromium the edited row is then 80 wide, for columns of 40 and 20 and a sibling.
#[test]
fn a_row_of_the_same_size_is_asked_for_the_height_it_is_given() {
    let given = BoxStyle {
        size: [LengthValue::Auto, px(60.)],
        ..row()
    };
    let inside = vec![
        wrapping(vec![rigid(40., 16.), rigid(20., 20.)]),
        rigid(20., 20.),
    ];
    let tall = rigid(20., 70.);
    assert_fresh(
        root(vec![node(row(), vec![node(given, inside), tall])]),
        &[Edit::Style(2, limited(row()))],
    );
}

/// The width of a grid in a row follows the height that the row gives it: 60 in Chromium.
#[test]
fn a_grid_around_a_wrapping_column_reads_its_height() {
    let grid = BoxStyle {
        flex_shrink: 0.,
        ..style(Display::Grid)
    };
    let around = node(grid, vec![wrapping(vec![rigid(40., 16.), rigid(20., 20.)])]);
    assert_fresh(
        root(vec![node(row(), vec![around])]),
        &[Edit::Style(1, limited(row()))],
    );
}

/// A search that finds no wrapping column keeps that for every box below, until a turn brings one
/// there or, undone, brings one back.
#[test]
fn a_wrapping_column_is_looked_for_again_in_a_turn_and_after_it_is_undone() {
    type Job = LayoutJob<SimpleTree>;
    let wraps = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..column()
    };
    let picture = BoxStyle {
        aspect_ratio: Some(AspectRatio::new(1., 1.)),
        ..style(Display::Block)
    };
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, style(Display::Block));
    let [outer, aside] = [(); 2].map(|_| tree.insert(Some(root), style(Display::Block)));
    let card = tree.insert(Some(outer), style(Display::Block));
    let first = tree.insert(Some(card), picture.clone());
    let wrapping = tree.insert(Some(aside), wraps.clone());
    let registry = SolverRegistry::new(exact_layout_block::block_factory_with_measured_leaves);
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    // The search from the outer box looks into the card.
    let holds =
        |job: &Job| [outer, card].map(|node| holds_wrapping_column(job.tree(), job.arena(), node));
    let undone = |job: &mut Job, change: &dyn Fn(&mut Job), before: bool| {
        assert_eq!(holds(job), [before; 2]);
        job.begin_txn();
        change(job);
        assert_eq!(holds(job), [!before; 2]);
        while job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
        assert_eq!(holds(job), [before; 2]);
    };
    undone(
        &mut job,
        &|job| job.txn_set_style(first, wraps.clone()),
        false,
    );
    undone(&mut job, &|job| job.txn_reparent(wrapping, card, 0), false);
    let add = |job: &mut Job| {
        job.txn_insert(Some(card), wraps.clone());
    };
    undone(&mut job, &add, false);
    job.begin_txn();
    job.txn_reparent(wrapping, card, 0);
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    let to_picture = |job: &mut Job| job.txn_set_style(wrapping, picture.clone());
    undone(&mut job, &to_picture, true);
    undone(&mut job, &|job| job.txn_reparent(wrapping, aside, 0), true);
    let remove = |job: &mut Job| {
        job.txn_remove_begin(wrapping);
        while !job.txn_remove_step() {}
    };
    undone(&mut job, &remove, true);
}

/// The row takes its height from a layout at the 100px that its column offers, where its boxes
/// have a line each at the larger maximum. It is then stretched to 120px, where they share one.
#[test]
fn a_stretched_row_follows_its_height_at_the_width_it_was_offered() {
    let wraps = |direction| BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..flex(direction)
    };
    let mut narrow = wraps(FlexDirection::Column);
    narrow.max_size[0] = px(100.);
    let first = text(sized(px(40.), LengthValue::Auto), 2);
    let hidden = text(style(Display::None), 6);
    let row = node(wraps(FlexDirection::Row), vec![first, hidden]);
    let above = node(sized(px(120.), px(10.)), vec![]);
    let root = block(vec![node(narrow, vec![above, row])]);
    let edits = [0.6, 0.9].map(|share| {
        let mut shown = sized(px(70.), LengthValue::Auto);
        shown.max_size[0] = LengthValue::Percent(share);
        Edit::Style(5, shown)
    });
    assert_fresh(root, &edits);
}

/// A text by the widths of its words.
pub struct Uneven(&'static [i32]);
/// At 100px the second has a line more, and their content widths are the same.
pub const UNEVEN: [i32; 2] = [998, 999];
/// As wide as each other on one line. The first cannot break.
pub const UNBROKEN: [i32; 2] = [996, 997];
/// One word of 10px, which is higher than it is wide.
pub const NARROW: i32 = 993;
/// One word of 160, 40 and 120px.
pub const ONE_WORD: [i32; 3] = [994, 995, 996];
impl Uneven {
    pub fn of(n: i32) -> Option<Self> {
        let words: [&[i32]; 7] = [
            &[10],
            &[160],
            &[40],
            &[120],
            &[40, 40, 40],
            &[60, 40, 40, 40],
            &[60, 60, 60],
        ];
        let at = usize::try_from(n - NARROW).ok()?;
        words.get(at).copied().map(Self)
    }
}
impl MeasureLeaf for Uneven {
    fn natural_block_is_final(&self) -> bool {
        true
    }
    fn baseline_stays_in_box(&self) -> bool {
        false
    }
    fn unwrapped_text(&self) -> Result<Option<[LayoutUnit; 3]>, LeafFailure> {
        Ok(Some([units(self.0.iter().sum()), units(16), units(12)]))
    }
    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        let width = known[0].unwrap_or(units(self.0.iter().sum()));
        let (mut lines, mut used) = (1, 0);
        for word in self.0 {
            if used > 0 && units(used + word) > width {
                (lines, used) = (lines + 1, 0);
            }
            used += word;
        }
        let height = units(16 * lines);
        let mut metrics = LeafMetrics::fixed([width, known[1].unwrap_or(height)]);
        metrics.contributions[1] = MinMaxSizes::fixed(height);
        metrics.baseline = Some(units(12));
        if known[0].is_none() {
            metrics.contributions[0].min_content = units(*self.0.iter().max().unwrap());
        }
        Ok(metrics)
    }
}

/// So does a text whose content widths, and whose lines at the width of 120px, stay as they are.
#[test]
fn a_stretched_text_follows_its_height_at_the_width_it_was_offered() {
    let mut narrow = column();
    narrow.flex_wrap = FlexWrap::Wrap;
    narrow.max_size[0] = px(100.);
    let above = node(sized(px(120.), px(10.)), vec![]);
    let words = text(style(Display::Block), 1);
    let root = block(vec![node(narrow, vec![above, words])]);
    assert_fresh(root, &UNEVEN.map(|words| Edit::Text(3, words)));
}

/// The first item is a quarter of the column, but counts at the width of its content while the column
/// is measured. Its ratio makes it higher there than in its layout, so the two items take a line each
/// once the column's height is definite, and the column fills the 50px it is in. The widths are
/// Chromium's; Firefox keeps one line.
#[test]
fn an_item_lowered_by_its_ratio_breaks_a_column_that_is_given_its_height() {
    let quarter = LengthValue::Percent(0.25);
    let sized_by_ratio = || BoxStyle {
        aspect_ratio: Some(AspectRatio::new(2., 1.)),
        ..style(Display::Block)
    };
    let words = |s| node(s, vec![text(style(Display::Block), 1)]);
    let image = BoxStyle {
        min_size: [px(0.), LengthValue::Auto],
        leaf_sizing: LeafSizing::Replaced {
            ratio_from_host: true,
        },
        ..style(Display::Block)
    };
    let items = [
        words(BoxStyle {
            size: [quarter, LengthValue::Auto],
            ..sized_by_ratio()
        }),
        words(BoxStyle {
            max_size: [quarter, LengthValue::Auto],
            ..sized_by_ratio()
        }),
        node(
            sized(quarter, LengthValue::Auto),
            vec![words(sized_by_ratio())],
        ),
        node(
            BoxStyle {
                size: [quarter, LengthValue::Auto],
                ..flex(FlexDirection::Row)
            },
            vec![Node(image, super::images::loaded(4, 3), vec![])],
        ),
    ];
    for item in items {
        let around = |align_items| BoxStyle {
            align_items,
            size: [px(100.), LengthValue::Auto],
            ..flex(FlexDirection::Row)
        };
        let half = BoxStyle {
            align_items: AlignItems::Center,
            size: [LengthValue::Percent(0.5), LengthValue::Auto],
            ..column()
        };
        let wraps = BoxStyle {
            flex_wrap: FlexWrap::Wrap,
            ..column()
        };
        let empty = node(least(px(20.), LengthValue::Auto), vec![]);
        let [center, stretch] = [AlignItems::Center, AlignItems::Stretch].map(around);
        let edits = [stretch, center.clone()].map(|s| Edit::Style(0, s));
        let wrapping = node(wraps, vec![item, empty]);
        let root = node(center, vec![node(half, vec![wrapping])]);
        assert_fresh(root.clone(), &edits);
        let space = ConstraintSpace::root(
            [Available::Definite(units(320)), Available::MaxContent],
            EnvRevision(0),
        );
        let widths: Vec<_> = (turns(&space, &root, &edits, Lay::Edited).0.iter())
            .map(|boxes| [2, 3].map(|at| boxes[at].2.width.raw() as f32 / 64.))
            .collect();
        assert_eq!(widths, [[40., 10.], [50., 12.5], [40., 10.]]);
    }
}

/// The content width of the column counts the first item with the height it has beside its flex
/// basis: 75px, and with the 16px below two lines in the 56px that the column is given. The layout
/// takes the basis of 40px, which leaves one. The widths are Chromium's; Firefox keeps 40px. An item
/// without a ratio counts with its basis in both.
#[test]
fn an_item_with_a_ratio_counts_at_its_height_beside_a_flex_basis() {
    let auto = LengthValue::Auto;
    let item = |basis, width, height, ratio: Option<f32>| BoxStyle {
        flex_basis: px(basis),
        size: [width, height],
        aspect_ratio: ratio.map(|ratio| AspectRatio::new(ratio, 1.)),
        ..style(Display::Block)
    };
    for (first, stretched) in [
        (item(40., auto, px(75.), Some(0.5)), 77.5),
        (item(0., auto, px(75.), Some(0.5)), 77.5),
        (item(40., px(30.), px(75.), None), 40.),
    ] {
        let around = |align_items| BoxStyle {
            align_items,
            ..flex(FlexDirection::Row)
        };
        let fitted = BoxStyle {
            align_items: AlignItems::FlexStart,
            size: [px(220.), auto],
            ..column()
        };
        let wraps = BoxStyle {
            flex_wrap: FlexWrap::Wrap,
            ..column()
        };
        let below = node(sized(px(40.), px(16.)), vec![]);
        let wrapping = node(wraps, vec![node(first, vec![]), below]);
        let [start, stretch] = [AlignItems::FlexStart, AlignItems::Stretch].map(around);
        let root = node(start.clone(), vec![node(fitted, vec![wrapping])]);
        let edits = [stretch, start].map(|s| Edit::Style(0, s));
        assert_widths(&root, &edits, 2, &[40., stretched, 40.]);
    }
}

/// A grid takes as many rows as its height holds. At the content height of the row around it that is
/// one, with two columns. Once the row is stretched to that same height it is seven, with one column.
/// The edit gives what a first layout gives. Chromium and Firefox keep 130px here
/// (issues/20261223-layout-differs-from-chromium.md).
#[test]
fn a_grid_of_as_many_rows_as_fit_follows_the_height_of_a_stretched_row() {
    let around = |align_items| BoxStyle {
        align_items,
        ..flex(FlexDirection::Row)
    };
    let mut grid = style(Display::Grid);
    grid.grid_container.auto_flow.axis = GridFlowAxis::Column;
    grid.grid_container.auto_repeat[1] = Some(GridAutoRepeat {
        at: 0,
        tracks: vec![GridTrackSize::Length(px(20.))],
        fit: false,
    });
    let items = [(90., 20.), (40., 40.)].map(|(w, h)| node(sized(px(w), px(h)), vec![]));
    let row = BoxStyle {
        size: [px(180.), LengthValue::Auto],
        ..flex(FlexDirection::Row)
    };
    let beside = node(sized(px(47.), px(141.)), vec![]);
    let [start, stretch] = [AlignItems::FlexStart, AlignItems::Stretch].map(around);
    let root = node(
        start.clone(),
        vec![node(row, vec![beside, node(grid, items.to_vec())])],
    );
    let edits = [stretch, start].map(|s| Edit::Style(0, s));
    assert_widths(&root, &edits, 3, &[130., 90., 130.]);
}

/// Checks the widths of a box after the first layout and each edit, and that each is a fresh one.
#[track_caller]
pub fn assert_widths(root: &Node, edits: &[Edit], at: usize, expected: &[f32]) {
    assert_fresh(root.clone(), edits);
    let space = ConstraintSpace::root(
        [Available::Definite(units(320)), Available::MaxContent],
        EnvRevision(0),
    );
    let after = turns(&space, root, edits, Lay::Edited).0;
    let widths: Vec<_> = (after.iter())
        .map(|boxes| boxes[at].2.width.raw() as f32 / 64.)
        .collect();
    assert_eq!(widths, expected);
}

/// The edited item is on neither the first nor the last line, and the lines stand, so the column
/// keeps its size and baselines. With the height proof of a fresh layout too, it holds the edit,
/// and the box around it is not laid out again.
#[test]
fn an_edit_in_a_long_column_of_a_given_height_ends_there() {
    let above = BoxStyle {
        size: [px(320.), px(100.)],
        ..column()
    };
    let list = BoxStyle {
        flex_grow: 1.,
        flex_basis: px(0.),
        min_size: [LengthValue::Auto, px(0.)],
        flex_wrap: FlexWrap::Wrap,
        ..column()
    };
    // Two of 36 to a line, also where one has a line of text more.
    let item = |words| {
        let fixed = BoxStyle {
            size: [px(80.), LengthValue::Auto],
            flex_shrink: 0.,
            padding: [px(10.), px(0.), px(10.), px(0.)],
            ..column()
        };
        let inside = text(style(Display::Block), words);
        node(fixed, vec![node(column(), vec![inside])])
    };
    let session = |words| {
        let mut items: Vec<_> = (0..16).map(|_| item(2)).collect();
        items[2] = item(words);
        let boxes = node(above.clone(), vec![node(list.clone(), items)]);
        let (mut tree, mut all) = (SimpleTree::default(), vec![]);
        insert(&mut tree, None, &boxes, &mut all);
        let mut registry =
            SolverRegistry::new(exact_layout_block::block_factory_with_measured_leaves);
        registry.flex = exact_layout_flex::flex_factory;
        registry.register_measured_leaves();
        let job = LayoutReleases::default().into_job(1, 1, tree, registry);
        (job, all)
    };
    // The roots laid out, and the layout of the column without the epochs of its boxes.
    let lay_out = |job: &mut LayoutSession, all: &[NodeKey], edit: Option<(NodeKey, i32)>| {
        let space = ConstraintSpace {
            available: [Available::Definite(units(320)), Available::MaxContent],
            new_formatting_context: true,
            ..Default::default()
        };
        job.begin_txn();
        if let Some((key, words)) = edit {
            job.txn_set_leaf(key, images::source(words));
        }
        let slices = LayoutCheckpoints::default();
        let roots = [(all[0], space, Solver::Flex)];
        let mut task = job.txn_revalidate_roots(&roots, &slices);
        let result = slices.run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX));
        drop(task);
        while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
        let accepted = job.accepted_fragment(all[1]).unwrap();
        let mut layout = canonicalize_fragment_tree(job.arena(), accepted);
        for fragment in &mut layout.fragments {
            fragment.key.1 = Default::default();
        }
        (result.unwrap().full_roots, layout)
    };
    let (mut edited, all) = session(2);
    lay_out(&mut edited, &all, None);
    for words in [4, 1, 3] {
        let (roots, layout) = lay_out(&mut edited, &all, Some((all[10], words)));
        let (mut fresh, keys) = session(words);
        assert!(layout == lay_out(&mut fresh, &keys, None).1, "{words}");
        assert_eq!(roots, 0, "{words}");
    }
}

/// A column that wraps, or does not stretch the grid, asks for the width that the squares take from
/// the height of the grid. It does so in every layout, also after one that is undone.
#[test]
fn a_column_asks_a_grid_of_squares_for_its_width_at_a_height() {
    let square = BoxStyle {
        aspect_ratio: Some(AspectRatio::new(1., 1.)),
        ..sized(LengthValue::Percent(1.), LengthValue::Auto)
    };
    let mut board = grid(Display::Grid, 5);
    board.grid.columns.fill(GridTrackSize::Fr(1.));
    let wraps = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..column()
    };
    let starts = BoxStyle {
        align_items: AlignItems::FlexStart,
        ..column()
    };
    let around = BoxStyle {
        position: Position::Absolute,
        ..style(Display::Flex)
    };
    let page = |width| sized(px(width), LengthValue::Auto);
    let to = |width| Edit::Style(0, page(width));
    let columns = [column(), wraps, starts];
    for least in [LengthValue::Auto, px(49.)] {
        board.min_size[0] = least;
        for (before, after) in (columns.iter()).flat_map(|a| columns.iter().map(move |b| (a, b))) {
            let squares = (0..7).map(|_| node(square.clone(), vec![])).collect();
            let boards = node(before.clone(), vec![node(board.clone(), squares)]);
            let row = node(around.clone(), vec![text(style(Display::Block), 5), boards]);
            let tree = node(page(200.), vec![row]);
            let undone = Edit::Undone(vec![to(40.)]);
            let edits = [
                to(120.),
                undone,
                to(260.),
                Edit::Style(3, after.clone()),
                to(90.),
            ];
            assert_fresh(tree, &edits);
        }
    }
}

/// At its content width the column has one line under its maximum. The 90 px of the row make the
/// first text two lines high, so the line breaks, and the row is 37 px high. At that height,
/// definite in a column of a given height, the content is as wide as both lines. The boxes are
/// Chromium's.
#[test]
fn a_maximum_height_breaks_a_column_that_its_row_shrinks() {
    let wraps = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        max_size: [LengthValue::Auto, px(60.)],
        gap: [px(5.), px(4.)],
        ..column()
    };
    let margins = BoxStyle {
        margin: [px(0.), px(3.), px(5.), px(2.)],
        ..style(Display::Block)
    };
    let texts = vec![text(margins, 2), text(style(Display::Block), 4)];
    let row = BoxStyle {
        size: [px(90.), LengthValue::Auto],
        ..style(Display::Flex)
    };
    let empty = node(sized(px(10.), LengthValue::Auto), vec![]);
    let given = BoxStyle {
        size: [LengthValue::Auto, px(200.)],
        ..column()
    };
    let page = node(given, vec![node(row, vec![empty, node(wraps, texts)])]);
    for how in [Lay::Fresh, Lay::FreshInSteps] {
        let boxes = turns(&in_width(300), &page, &[], how).0.remove(0);
        let widths: Vec<_> = boxes[2..]
            .iter()
            .map(|b| b.2.width.raw() as f32 / 64.)
            .collect();
        assert_eq!(widths, [3.46875, 86.53125, 80., 86.53125]);
    }
}

/// Under a maximum width the line is as wide as its widest item, 162 px in Chromium. The fast path
/// cannot tell the least width of that item in the resize, whether the column has a height or not.
#[test]
fn a_line_stays_wider_than_a_maximum_width_after_a_resize() {
    for heights in [[LengthValue::Auto; 2], [px(50.), px(90.)]] {
        let limited = BoxStyle {
            flex_wrap: FlexWrap::Wrap,
            size: [LengthValue::Auto, heights[0]],
            max_size: [px(111.), heights[1]],
            padding: [px(0.), LengthValue::Percent(0.1), px(0.), px(0.)],
            ..column()
        };
        let lanes = node(grid(Display::Grid, 2), vec![]);
        let wide = node(sized(px(162.), LengthValue::Auto), vec![lanes]);
        let page = |width| sized(px(width), LengthValue::Auto);
        let column = node(limited, vec![block(vec![wide])]);
        let inside = node(style(Display::Flex), vec![column]);
        assert_fresh(
            node(page(400.), vec![inside]),
            &[Edit::Style(0, page(300.))],
        );
    }
}

fn as_wide_as_its_content(flex_wrap: FlexWrap) -> BoxStyle {
    BoxStyle {
        flex_wrap,
        ..column()
    }
}

/// The gap is nothing until the column has its content height, and then breaks its line. In
/// Chromium the column takes the 160 px it is offered, and its second item is 125 px from the
/// first.
#[test]
fn a_percentage_gap_breaks_a_column_at_its_content_height() {
    let gaps = BoxStyle {
        gap: [px(5.), LengthValue::Percent(0.1)],
        align_self: AlignSelf::FlexStart,
        ..as_wide_as_its_content(FlexWrap::Wrap)
    };
    let items = vec![rigid(120., 16.), rigid(120., 16.)];
    let around = node(column(), vec![rigid(160., 16.), node(gaps, items)]);
    let row = BoxStyle {
        display: Display::Flex,
        ..sized(px(320.), px(400.))
    };
    let page = node(row, vec![around]);
    for how in [Lay::Fresh, Lay::FreshInSteps] {
        let boxes = turns(&in_width(320), &page, &[], how).0.remove(0);
        assert_eq!(boxes[3].2.width, units(160));
        assert_eq!(boxes[5].1.x - boxes[4].1.x, units(125));
    }
}

/// Without a height nothing breaks the line. An edit that leaves the column as wide as it was then
/// costs what it does without the wrap.
#[test]
fn an_edit_in_a_column_that_can_wrap_costs_no_more() {
    let work = |wrap, at, words| {
        let inside = [2, 3, 4].map(|n| text(style(Display::Block), n)).to_vec();
        let column = node(as_wide_as_its_content(wrap), inside);
        let page = node(style(Display::Flex), vec![column]);
        assert_fresh(page, &[Edit::Text(at, words)])[0].clone()
    };
    for (at, words) in [(2, 1), (3, 2), (2, 4)] {
        let [wraps, nowrap] = [FlexWrap::Wrap, FlexWrap::Nowrap].map(|wrap| work(wrap, at, words));
        assert_eq!(wraps, nowrap, "text {at}");
    }
}

/// A height, a maximum and the height of the row around it break the line, and give it back.
#[test]
fn a_column_as_wide_as_its_content_breaks_and_joins_its_line() {
    let column = as_wide_as_its_content(FlexWrap::Wrap);
    let card = |width| node(style(Display::Flex), vec![rigid(width, 20.)]);
    let inside = node(column.clone(), vec![card(30.), card(70.)]);
    let row = style(Display::Flex);
    let page = node(style(Display::Block), vec![node(row.clone(), vec![inside])]);
    let high = |s: &BoxStyle, height| BoxStyle {
        size: [LengthValue::Auto, height],
        ..s.clone()
    };
    let edits = [
        Edit::Style(2, high(&column, px(30.))),
        Edit::Style(2, column.clone()),
        Edit::Style(2, limited(column.clone())),
        Edit::Style(2, column.clone()),
        Edit::Style(1, high(&row, px(30.))),
        Edit::Style(2, high(&column, LengthValue::Percent(1.))),
        Edit::Style(1, high(&row, px(60.))),
        Edit::Style(4, rigid(30., 50.).0),
        Edit::Style(1, row),
    ];
    assert_fresh(page, &edits);
}

/// An item with a percentage padding is as wide as its content in a wrapping column of 70 px, also
/// under a maximum height. The general solver lays out the lanes and the column around both, and
/// asks for the wrapping one again at its content's height. The width is Chromium's and Firefox's.
#[test]
fn an_item_wider_than_its_wrapping_column_keeps_its_width_under_a_maximum_height() {
    let wraps = BoxStyle {
        size: [px(70.), LengthValue::Auto],
        ..limited(wrapping(vec![]).0)
    };
    let mut padded = style(Display::Block);
    padded.padding[1] = LengthValue::Percent(0.1);
    let item = node(padded, vec![rigid(75., 20.)]);
    let lanes = |height| BoxStyle {
        size: [LengthValue::Auto, height],
        ..style(Display::GridLanes)
    };
    let beside = node(lanes(LengthValue::Auto), vec![]);
    let page = node(column(), vec![beside, node(wraps, vec![item])]);
    let edits = [
        Edit::Style(1, lanes(px(5.))),
        Edit::Style(4, rigid(75., 22.).0),
    ];
    assert_widths(&page, &edits, 3, &[82.; 3]);
}

/// A percentage height is nothing until the wrapping column has its content height, 30 px or 50 px,
/// and then breaks its line: the column around it is 78 px high and as wide as its content. The
/// widths are Chromium's. Firefox gives the column of two lines the 50 px of its second one.
#[test]
fn a_percentage_height_breaks_a_column_at_its_content_height() {
    let start = BoxStyle {
        align_items: AlignItems::FlexStart,
        ..column()
    };
    let high = |s: BoxStyle| BoxStyle {
        size: [LengthValue::Auto, px(78.)],
        ..s
    };
    let wraps = as_wide_as_its_content(FlexWrap::Wrap);
    let at_start = BoxStyle {
        align_self: AlignSelf::FlexStart,
        ..wraps.clone()
    };
    let flex = style(Display::Flex);
    for (row, around, wraps, inside) in [
        (high(flex.clone()), start.clone(), wraps.clone(), vec![]),
        (
            high(flex.clone()),
            start.clone(),
            wraps.clone(),
            vec![rigid(20., 20.)],
        ),
        (high(flex.clone()), column(), at_start, vec![]),
        (flex, high(start), wraps, vec![]),
    ] {
        let second = |height| BoxStyle {
            size: [px(50.), height],
            ..style(Display::Block)
        };
        let items = vec![
            rigid(10., 30.),
            node(second(LengthValue::Percent(0.5)), inside),
        ];
        let around = node(around, vec![rigid(120., 16.), node(wraps, items)]);
        let page = node(row, vec![around]);
        let edits = [px(30.), LengthValue::Percent(0.5)].map(|h| Edit::Style(5, second(h)));
        assert_widths(&page, &edits, 3, &[60., 50., 60.]);
    }
}

/// A row lays out a wrapping column before the column has a width. An item that takes its width from
/// its height by a ratio has that width only once the column has one. The widths of both browsers.
#[test]
fn an_item_of_a_wrapping_column_takes_its_width_from_its_height_after_an_edit() {
    let auto = || LengthValue::Auto;
    let item = |flex_grow, basis: f32, height| BoxStyle {
        flex_basis: px(basis),
        flex_grow,
        ..sized(auto(), height)
    };
    let ratio = |ratio, s| {
        let aspect_ratio = Some(AspectRatio::new(ratio, 1.));
        Node(BoxStyle { aspect_ratio, ..s }, 0, vec![])
    };
    let image = |mut s: BoxStyle| {
        let ratio_from_host = true;
        s.leaf_sizing = LeafSizing::Replaced { ratio_from_host };
        Node(s, images::loaded(4, 2), vec![])
    };
    // At its own height narrower than the box beside it, which then gives the column its width.
    let narrow = |image: Node| Node(image.0, images::loaded(2, 4), vec![]);
    let start = |mut node: Node| {
        node.0.align_self = AlignSelf::FlexStart;
        node
    };
    let half = LengthValue::Percent(0.5);
    let flex = || style(Display::Flex);
    let grown = BoxStyle {
        flex_grow: 1.,
        ..sized(auto(), px(40.))
    };
    for (item, width) in [
        (start(ratio(2., item(0., 20., auto()))), 40.),
        (ratio(2., item(1., 0., auto())), 140.),
        (ratio(0.5, item(0., 0., half)), 44.),
        (start(ratio(0.5, item(0., 0., px(40.)))), 0.),
        (image(item(0., 30., auto())), 60.),
        (start(image(item(1., 0., auto()))), 140.),
        (start(narrow(image(item(1., 30., px(40.))))), 35.),
        (start(narrow(image(grown))), 35.),
    ] {
        let wide = BoxStyle {
            size: [px(40.), item.0.size[1].clone()],
            ..item.0.clone()
        };
        let own = item.0.clone();
        let wraps = BoxStyle {
            size: [auto(), px(80.)],
            ..as_wide_as_its_content(FlexWrap::Wrap)
        };
        for rows in [1, 2] {
            let around = |inside, _| node(flex(), vec![inside]);
            let page = |item: Node| {
                let column = node(wraps.clone(), vec![rigid(44., 10.), item]);
                node(
                    sized(px(300.), auto()),
                    vec![(0..rows).fold(column, around)],
                )
            };
            let at = 3 + rows;
            let edits = [&wide, &own, &wide, &own].map(|s| Edit::Style(at, s.clone()));
            let widths = [width, 40., width, 40., width];
            assert_widths(&page(item.clone()), &edits, at, &widths);
            // The fast path can lay out the column of the first page, before it has a width.
            let given = Node(wide.clone(), item.1, vec![]);
            assert_widths(&page(given), &edits[1..], at, &widths[1..]);
        }
    }
}

/// A drawing with a ratio and no size takes its height from its width. A wrapping column that looks
/// for its own width breaks its lines with that height (CSS Flexbox 1 §9.9.2), whether or not the
/// box around the drawing has an inset. The widths are Chromium's. Firefox has 25 for each.
#[test]
fn a_wrapping_column_is_as_wide_as_its_lines_with_the_height_of_a_drawing() {
    let auto = || LengthValue::Auto;
    let drawing = |shape| {
        let mut s = style(Display::Block);
        let ratio_from_host = true;
        s.leaf_sizing = LeafSizing::Replaced { ratio_from_host };
        Node(s, shape, vec![])
    };
    let around = [
        as_wide_as_its_content(FlexWrap::Wrap),
        column(),
        style(Display::Flex),
        style(Display::Block),
        style(Display::Grid),
    ];
    for around in around {
        let wide = BoxStyle {
            min_size: [px(25.), auto()],
            padding: [px(0.), px(0.), px(6.), px(0.)],
            position: Position::Relative,
            ..around
        };
        let moved = |inset| BoxStyle {
            inset: [auto(), inset, auto(), auto()],
            ..wide.clone()
        };
        let wraps = BoxStyle {
            gap: [px(5.); 2],
            size: [auto(), px(60.)],
            ..as_wide_as_its_content(FlexWrap::Wrap)
        };
        let holder = node(wide.clone(), vec![drawing(images::drawing(1, 1))]);
        let lines = node(wraps, vec![holder, node(sized(auto(), px(30.)), vec![])]);
        let page = node(style(Display::Flex), vec![lines]);
        let edits = [
            Edit::Style(2, moved(LengthValue::Percent(0.1))),
            Edit::Style(2, moved(px(3.))),
            Edit::Text(3, images::drawing(1, 2)),
            Edit::Style(2, wide.clone()),
        ];
        assert_widths(&page, &edits, 1, &[30.; 5]);
    }
}

/// Beside a box with a ratio, an edit still ends in a wrapping column that had its width when it was
/// asked, and in a column that cannot wrap: it costs the same beside no box and beside six.
#[test]
fn an_edit_ends_in_a_column_that_had_its_width_or_cannot_wrap() {
    let auto = LengthValue::Auto;
    let squared = |s: BoxStyle, words| {
        let ratio = BoxStyle {
            aspect_ratio: Some(AspectRatio::new(2., 1.)),
            ..s
        };
        text(ratio, words)
    };
    let beside = |column: &Node, boxes: usize| {
        let mut all = vec![column.clone()];
        all.extend((0..boxes).map(|_| rigid(20., 20.)));
        all
    };
    let costs_the_same = |page: &dyn Fn(usize) -> Node, edits: &[Edit]| {
        let [alone, among] = [0, 6].map(|boxes| assert_fresh(page(boxes), edits));
        assert_eq!(alone[0][1..], among[0][1..]);
    };

    let wraps = BoxStyle {
        min_size: [px(120.), auto],
        ..as_wide_as_its_content(FlexWrap::Wrap)
    };
    let inside = squared(style(Display::Block), UNBROKEN[1]);
    let column = node(wraps, vec![inside]);
    costs_the_same(
        &|boxes| node(sized(px(60.), auto), beside(&column, boxes)),
        &[Edit::Text(2, UNEVEN[0]), Edit::Text(2, UNBROKEN[0])],
    );

    let padded = |s| BoxStyle {
        padding: [px(3.); 4],
        ..s
    };
    let high = BoxStyle {
        flex_basis: px(0.),
        margin: [px(0.), px(4.), px(0.), px(0.)],
        ..sized(auto, px(40.))
    };
    let wide = BoxStyle {
        flex_basis: px(20.),
        min_size: [px(120.), auto],
        max_size: [px(100.), auto],
        ..sized(LengthValue::Percent(1.), auto)
    };
    let centered = BoxStyle {
        size: [px(100.), auto],
        align_self: AlignSelf::Center,
        ..super::column()
    };
    let inside = vec![squared(padded(high), 3), squared(padded(wide), UNBROKEN[0])];
    let column = node(centered, inside);
    let grid = BoxStyle {
        size: [auto, px(40.)],
        ..style(Display::Grid)
    };
    costs_the_same(
        &|boxes| {
            node(
                sized(px(260.), auto),
                vec![node(grid.clone(), beside(&column, boxes))],
            )
        },
        &[Edit::Text(3, 1), Edit::Text(3, UNEVEN[0])],
    );
}

/// The basis of an item stands in for its `height: 50%`. The item, or the column in it, begins to
/// break its lines at that height, and ends to.
#[test]
fn a_column_begins_to_wrap_at_a_height_that_a_basis_replaces() {
    let centered = BoxStyle {
        align_self: AlignSelf::Center,
        ..column()
    };
    let item = BoxStyle {
        size: [LengthValue::Auto, LengthValue::Percent(0.5)],
        min_size: [LengthValue::Auto, px(0.)],
        flex_basis: LengthValue::Percent(0.),
        flex_grow: 1.,
        ..column()
    };
    let wraps = |s: &BoxStyle| BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..s.clone()
    };
    let sized = |width, height| node(super::sized(px(width), px(height)), vec![]);
    let boxes = vec![sized(40., 16.), sized(20., 20.)];
    let high = BoxStyle {
        size: [LengthValue::Auto, px(400.)],
        ..column()
    };
    let around = |item| {
        let centered = node(centered.clone(), vec![item]);
        node(high.clone(), vec![node(column(), vec![centered])])
    };
    let own = around(node(item.clone(), boxes.clone()));
    let edits = [wraps(&item), item.clone(), wraps(&item)];
    assert_fresh(own, &edits.map(|s| Edit::Style(3, s)));
    let row = BoxStyle {
        flex_direction: FlexDirection::Row,
        ..item
    };
    let inside = around(node(row, vec![node(column(), boxes)]));
    let edits = [wraps(&column()), column(), wraps(&column())];
    assert_fresh(inside, &edits.map(|s| Edit::Style(4, s)));
}

/// A resize lays out a wrapping column deep in a list of percentage height no more often than one in
/// a list of automatic height: neither list gives it a height.
#[test]
fn a_percentage_height_around_a_list_lays_out_no_wrapping_column_again() {
    let work = |height| {
        let page = |width| BoxStyle {
            size: [px(width), px(30.)],
            ..column()
        };
        let list = BoxStyle {
            size: [LengthValue::Auto, height],
            flex_grow: 1.,
            ..column()
        };
        let row = BoxStyle {
            flex_shrink: 0.,
            ..flex(FlexDirection::Row)
        };
        let wrapping = BoxStyle {
            flex_wrap: FlexWrap::Wrap,
            ..column()
        };
        let boxes = [40., 20.].map(|width| node(super::sized(px(width), px(20.)), vec![]));
        let row = node(row, vec![node(wrapping, boxes.into())]);
        let content = BoxStyle {
            flex_shrink: 0.,
            ..column()
        };
        let list = node(
            content.clone(),
            vec![node(list, vec![node(content, vec![row])])],
        );
        let widths = [280., 260., 240.].map(|width| Edit::Style(0, page(width)));
        let [work, _] = assert_fresh(node(page(300.), vec![list]), &widths);
        work
    };
    assert_eq!(work(LengthValue::Percent(1.)), work(LengthValue::Auto));
}

/// A row of automatic height gives its stretched column a height, at half of which a wrapping column
/// in it breaks while its width is found. That is so in a new page and in one that was wider.
#[test]
fn a_row_that_stretches_a_column_breaks_a_wrapping_column_in_it() {
    let centered = BoxStyle {
        align_self: AlignSelf::Center,
        ..column()
    };
    let wrapping = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        size: [LengthValue::Auto, LengthValue::Percent(0.5)],
        min_size: [LengthValue::Auto, px(0.)],
        flex_basis: LengthValue::Percent(0.),
        flex_grow: 1.,
        ..column()
    };
    let sized = |width, height| node(super::sized(px(width), height), vec![]);
    let boxes = vec![sized(40., LengthValue::Auto), sized(20., px(36.))];
    let centered = node(centered, vec![node(wrapping, boxes)]);
    let item = node(column(), vec![centered, sized(55., LengthValue::Auto)]);
    let row = |width| BoxStyle {
        size: [px(width), LengthValue::Auto],
        ..flex(FlexDirection::Row)
    };
    let widths = [180., 320.].map(|width| Edit::Style(0, row(width)));
    assert_fresh(node(row(320.), vec![item]), &widths);
}

/// A maximum height around gives the middle column a height, but no definite one. That shrinks the
/// wrapping column, which then breaks and is as wide as its lines.
#[test]
fn a_height_that_is_not_definite_breaks_a_column_that_it_shrinks() {
    let limited = |max| BoxStyle {
        max_size: [LengthValue::Auto, px(max)],
        ..column()
    };
    let wraps = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        align_self: AlignSelf::FlexStart,
        min_size: [LengthValue::Auto, LengthValue::Percent(0.5)],
        ..column()
    };
    let page = |max, middle, items| {
        let inside = node(middle, vec![node(wraps.clone(), items)]);
        node(
            style(Display::Block),
            vec![node(limited(max), vec![inside])],
        )
    };
    let low = BoxStyle {
        min_size: [LengthValue::Auto, px(0.)],
        ..column()
    };
    let none = BoxStyle {
        size: [LengthValue::Auto, px(0.)],
        flex_basis: LengthValue::Percent(0.),
        ..column()
    };
    let pages = [
        page(30., low, vec![rigid(55., 20.), rigid(40., 20.)]),
        page(0., none, vec![rigid(40., 0.), rigid(55., 20.)]),
    ];
    for page in pages {
        assert_fresh(page.clone(), &[Edit::Window(300)]);
        let width = turns(&in_width(320), &page, &[], Lay::Fresh).0[0][3]
            .2
            .width;
        assert_eq!(width, units(95));
    }
}

/// The rows of a grid at its maximum height shrink around a wrapping column only if that holds a
/// box, which can be positioned. Chromium's heights; Firefox's are the same around an empty one.
#[test]
fn an_empty_wrapping_column_shrinks_no_row() {
    let mut wrapping = column();
    wrapping.flex_wrap = FlexWrap::Wrap;
    let mut grid = style(Display::Grid);
    grid.grid.columns = vec![GridTrackSize::Auto; 2];
    grid.max_size[1] = px(6.);
    let mut clips = style(Display::Block);
    clips.overflow = [Overflow::Hidden; 2];
    let mut positioned = style(Display::Block);
    positioned.position = Position::Absolute;
    let high = node(sized(px(5.), px(20.)), vec![]);
    for nested in [false, true] {
        let page = |inside: &[BoxStyle]| {
            let inside = inside.iter().map(|s| node(s.clone(), vec![])).collect();
            let mut item = node(wrapping.clone(), inside);
            if nested {
                item = node(flex(FlexDirection::Row), vec![item]);
            }
            let beside = node(clips.clone(), vec![high.clone()]);
            node(
                style(Display::Block),
                vec![node(grid.clone(), vec![beside, item])],
            )
        };
        // The boxes are the page, the grid, the one beside, its content, the item.
        let at = 4 + usize::from(nested);
        let height = |inside: &[BoxStyle], edits: &[Edit]| {
            let after = turns(&in_width(320), &page(inside), edits, Lay::Edited).0;
            after.last().unwrap()[2].2.height
        };
        for shown in [style(Display::Block), positioned.clone()] {
            assert_eq!(height(&[], &[]), units(20));
            assert_eq!(height(&[style(Display::None)], &[]), units(20));
            assert_eq!(height(core::slice::from_ref(&shown), &[]), units(6));
            let (add, remove) = (Edit::Add(at, shown.clone()), Edit::Remove(at + 1));
            assert_fresh(page(&[]), &[add, remove]);
            let turns = [style(Display::None), shown.clone()].map(|s| Edit::Style(at + 1, s));
            assert_fresh(page(&[shown.clone()]), &turns);
            let moves = [Edit::Move(at + 1, 0, 0), Edit::Move(at + 1, at, 0)];
            assert_fresh(page(&[shown.clone()]), &moves);
            let hidden = page(&[style(Display::None), shown]);
            let turns =
                [style(Display::None), style(Display::Block)].map(|s| Edit::Style(at + 2, s));
            assert_fresh(hidden, &turns);
        }
    }
}

/// The column is as wide as the image at its written height. The image shrinks to the height of its
/// source and stretches over its share of the width. The sizes are Chromium's.
#[test]
fn an_image_in_a_column_that_wraps_is_measured_at_the_height_of_the_column() {
    for height in [100, 60] {
        let mut list = flex(FlexDirection::Column);
        list.flex_wrap = FlexWrap::Wrap;
        list.size = [
            LengthValue::Keyword(SizeKeyword::FitContent),
            px(height as f32),
        ];
        let mut image = sized(LengthValue::Auto, px(200.));
        image.leaf_sizing = LeafSizing::Replaced {
            ratio_from_host: true,
        };
        let image = Node(image, images::loaded(40, 10), vec![]);
        let texts = [2, 3].map(|n| text(style(Display::Block), n));
        let list = node(list, std::iter::once(image).chain(texts).collect());
        let tree = block(vec![list]);
        let (boxes, _) = turns(&in_width(4000), &tree, &[], Lay::Fresh);
        let size = |at: usize| boxes[0][at].2;
        let pixels = |width, height| LayoutSize {
            width: LayoutUnit::from_raw(64 * width),
            height: LayoutUnit::from_raw(64 * height),
        };
        assert_eq!(size(2), pixels(600, 100), "{height}");
        assert_eq!(size(1), pixels(920, height), "{height}");
        assert_fresh(tree, &[Edit::Text(3, 6), Edit::Text(4, 1)]);
    }
}
