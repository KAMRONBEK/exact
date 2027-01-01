//! Edited layouts equal a fresh layout of the edited tree. Whole turns let the cold paths
//! answer; a fresh layout a step at a time is the general solvers'. The receipts of the edits
//! give the host the same boxes.
use exact_layout::*;
use std::rc::Rc;

#[path = "edited_and_fresh/after_resizes.rs"]
mod after_resizes;
#[path = "edited_and_fresh/another_display.rs"]
mod another_display;
#[path = "edited_and_fresh/app_shells.rs"]
mod app_shells;
#[path = "edited_and_fresh/asked_widths.rs"]
mod asked_widths;
#[path = "edited_and_fresh/baseline_rows.rs"]
mod baseline_rows;
#[path = "edited_and_fresh/begins_to_count.rs"]
mod begins_to_count;
#[path = "edited_and_fresh/buttons.rs"]
mod buttons;
#[path = "edited_and_fresh/contained_edits.rs"]
mod contained_edits;
#[path = "edited_and_fresh/content_heights.rs"]
mod content_heights;
#[path = "edited_and_fresh/declined.rs"]
mod declined;
#[path = "edited_and_fresh/edges.rs"]
mod edges;
#[path = "edited_and_fresh/empty_containers.rs"]
mod empty_containers;
#[path = "edited_and_fresh/environments.rs"]
mod environments;
#[path = "edited_and_fresh/equal_shares.rs"]
mod equal_shares;
#[path = "edited_and_fresh/filled_columns.rs"]
mod filled_columns;
#[path = "edited_and_fresh/fitted_boxes.rs"]
mod fitted_boxes;
#[path = "edited_and_fresh/fitted_positioned.rs"]
mod fitted_positioned;
#[path = "edited_and_fresh/grid_edits.rs"]
mod grid_edits;
#[path = "edited_and_fresh/grid_tracks.rs"]
mod grid_tracks;
#[path = "edited_and_fresh/grids_in_rows.rs"]
mod grids_in_rows;
#[path = "edited_and_fresh/growing_columns.rs"]
mod growing_columns;
#[path = "edited_and_fresh/growing_items.rs"]
mod growing_items;
#[path = "edited_and_fresh/handed_over.rs"]
mod handed_over;
#[path = "edited_and_fresh/handed_up.rs"]
mod handed_up;
#[path = "edited_and_fresh/heights_in_grids.rs"]
mod heights_in_grids;
#[path = "edited_and_fresh/heights_in_rows.rs"]
mod heights_in_rows;
#[path = "edited_and_fresh/held_below.rs"]
mod held_below;
#[path = "edited_and_fresh/held_items.rs"]
mod held_items;
#[path = "edited_and_fresh/held_widths.rs"]
mod held_widths;
#[path = "edited_and_fresh/images.rs"]
mod images;
#[path = "edited_and_fresh/kept_rows.rs"]
mod kept_rows;
#[path = "edited_and_fresh/least_sizes.rs"]
mod least_sizes;
#[path = "edited_and_fresh/left_waiting.rs"]
mod left_waiting;
#[path = "edited_and_fresh/long_lists.rs"]
mod long_lists;
#[path = "edited_and_fresh/measured_anew.rs"]
mod measured_anew;
#[path = "edited_and_fresh/natural_heights.rs"]
mod natural_heights;
#[path = "edited_and_fresh/new_heights.rs"]
mod new_heights;
#[path = "edited_and_fresh/old_baselines.rs"]
mod old_baselines;
#[path = "edited_and_fresh/order.rs"]
mod order;
#[path = "edited_and_fresh/own_alignment.rs"]
mod own_alignment;
#[path = "edited_and_fresh/percent_of_vertical_text.rs"]
mod percent_of_vertical_text;
#[path = "edited_and_fresh/positioned_rows.rs"]
mod positioned_rows;
#[path = "edited_and_fresh/random.rs"]
mod random;
#[path = "edited_and_fresh/ratio_frames.rs"]
mod ratio_frames;
#[path = "edited_and_fresh/records.rs"]
mod records;
#[path = "edited_and_fresh/repeated_edits.rs"]
mod repeated_edits;
#[path = "edited_and_fresh/root_sizes.rs"]
mod root_sizes;
#[path = "edited_and_fresh/scene.rs"]
mod scene;
#[path = "edited_and_fresh/scrolled_rows.rs"]
mod scrolled_rows;
#[path = "edited_and_fresh/shown_again.rs"]
mod shown_again;
#[path = "edited_and_fresh/shown_items.rs"]
mod shown_items;
#[path = "edited_and_fresh/shown_lines.rs"]
mod shown_lines;
#[path = "edited_and_fresh/shrinking_items.rs"]
mod shrinking_items;
#[path = "edited_and_fresh/sidebars.rs"]
mod sidebars;
#[path = "edited_and_fresh/sticky.rs"]
mod sticky;
#[path = "edited_and_fresh/stretched_columns.rs"]
mod stretched_columns;
#[path = "edited_and_fresh/stretched_images.rs"]
mod stretched_images;
#[path = "edited_and_fresh/two_roots.rs"]
mod two_roots;
#[path = "edited_and_fresh/unloaded_images.rs"]
mod unloaded_images;
#[path = "edited_and_fresh/unread_texts.rs"]
mod unread_texts;
#[path = "edited_and_fresh/wrappers.rs"]
mod wrappers;
#[path = "edited_and_fresh/wrapping_columns.rs"]
mod wrapping_columns;

fn px(n: f32) -> LengthValue {
    LengthValue::Px(n)
}

fn units(n: i32) -> LayoutUnit {
    LayoutUnit::from_raw(n * 64)
}

fn style(display: Display) -> BoxStyle {
    BoxStyle {
        display,
        ..Default::default()
    }
}

fn sized(width: LengthValue, height: LengthValue) -> BoxStyle {
    BoxStyle {
        size: [width, height],
        ..style(Display::Block)
    }
}

fn grid(display: Display, columns: usize) -> BoxStyle {
    let mut s = style(display);
    s.grid.columns = (0..columns)
        .map(|_| {
            GridTrackSize::MinMax(Box::new((
                GridTrackSize::Length(px(0.)),
                GridTrackSize::Fr(1.),
            )))
        })
        .collect();
    s
}

/// This many words of 40 by 16. Of a negative number, the text has a baseline and answers its
/// unwrapped size without its minimum.
struct Words(i32);
impl MeasureLeaf for Words {
    fn natural_block_is_final(&self) -> bool {
        true
    }
    fn text_can_overflow(&self) -> bool {
        true
    }
    fn baseline_stays_in_box(&self) -> bool {
        false
    }
    fn unwrapped_text(&self) -> Result<Option<[LayoutUnit; 3]>, LeafFailure> {
        Ok((self.0 < 0).then(|| [units(-40 * self.0), units(16), units(12)]))
    }
    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        MEASURED.set(MEASURED.get() + 1);
        let words = self.0.abs();
        let width = known[0].unwrap_or(units(40 * words));
        let fit = (width.raw() / 64 / 40).max(1);
        let natural = units(16 * ((words + fit - 1) / fit));
        let mut metrics = LeafMetrics::fixed([width, known[1].unwrap_or(natural)]);
        metrics.contributions[1] = MinMaxSizes::fixed(natural);
        metrics.widest_line = width.max(units(40));
        metrics.baseline = (self.0 < 0).then(|| units(12));
        if known[0].is_none() {
            metrics.contributions[0].min_content = units(40);
        }
        Ok(metrics)
    }
}

#[derive(Clone)]
struct Node(BoxStyle, i32, Vec<Node>);

fn text(mut s: BoxStyle, words: i32) -> Node {
    s.leaf_sizing = LeafSizing::BlockText;
    Node(s, words, vec![])
}

fn node(s: BoxStyle, children: Vec<Node>) -> Node {
    Node(s, 0, children)
}

fn insert(tree: &mut SimpleTree, parent: Option<NodeKey>, node: &Node, all: &mut Vec<NodeKey>) {
    let key = tree.insert(parent, node.0.clone());
    all.push(key);
    if node.1 != 0 {
        let epoch = tree.epoch(key);
        let source = images::source(node.1);
        tree.set_measured_leaf(key, epoch, source).unwrap();
    }
    for child in &node.2 {
        insert(tree, Some(key), child, all);
    }
}

/// A change to the box at an index in tree order.
#[derive(Clone)]
enum Edit {
    Style(usize, BoxStyle),
    Text(usize, i32),
    /// The window gets this width.
    Window(i32),
    /// Puts the box into the box at the second index, at a place among its children.
    Move(usize, usize, usize),
    /// Adds a box, whose index is the next one, at the end of the box at this index.
    Add(usize, BoxStyle),
    /// Takes out a box, which has none inside.
    Remove(usize),
    /// One turn, laid out after each edit and then rolled back.
    Undone(Vec<Edit>),
    /// One turn, laid out after each edit.
    Together(Vec<Edit>),
    /// One turn, laid out after its last edit.
    AtOnce(Vec<Edit>),
}

type Boxes = Vec<(NodeKey, LayoutPoint, LayoutSize, (LayoutRect, Baselines))>;

fn boxes(
    job: &LayoutSession,
    id: FragmentId,
    at: LayoutPoint,
    out: &mut Boxes,
    placed: &mut Vec<(NodeKey, FragmentId)>,
) {
    let id = job.published_child(id);
    let children: Vec<_> = job.arena().with(id, |f| {
        out.push((f.node, at, f.size, (f.overflow, f.baselines)));
        placed.push((f.node, id));
        f.children.iter().copied().collect()
    });
    for child in children {
        boxes(job, child.fragment, child.offset, out, placed);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Lay {
    /// After the first layout and each edit. As in an app, what a layout puts off is done once it is
    /// shown, before the next turn.
    Edited,
    /// As `Edited`, by an app whose turns come sooner than that.
    Early,
    EditedInSteps,
    /// As `Edited`, by a job whose fast paths hand boxes to the general solvers in edits too, as a
    /// page does that breaks its own lines.
    HandedOver,
    /// As `Edited`, by scrollers whose rows stay where they were when one above them changes.
    RowsStay,
    /// Once, with every edit made.
    Fresh,
    FreshInSteps,
}

/// The boxes after each turn, and what it was charged.
fn turns(space: &ConstraintSpace, root: &Node, edits: &[Edit], how: Lay) -> (Vec<Boxes>, Vec<u32>) {
    let (_, _, out, work) = job_after(space, root, edits, how);
    (out, work)
}

fn job_after(
    space: &ConstraintSpace,
    root: &Node,
    edits: &[Edit],
    how: Lay,
) -> (LayoutSession, Vec<NodeKey>, Vec<Boxes>, Vec<u32>) {
    let fresh = matches!(how, Lay::Fresh | Lay::FreshInSteps);
    let lines = asked_widths::has_a_line(root);
    let mut registry = SolverRegistry::new(if lines {
        exact_layout_block::block_factory
    } else {
        exact_layout_block::block_factory_with_measured_leaves
    });
    let in_steps = matches!(how, Lay::EditedInSteps | Lay::FreshInSteps);
    registry.flex = if in_steps {
        exact_layout_flex::general_flex_factory
    } else {
        exact_layout_flex::flex_factory
    };
    exact_layout_grid::register_grid(&mut registry);
    exact_layout_columns::register_columns(&mut registry);
    registry.table = registry.grid;
    registry.register_measured_leaves();
    let handed_over = how == Lay::HandedOver;
    if handed_over {
        registry = registry.with_factory_beside_fast_paths(|_| None);
    }
    if how == Lay::RowsStay {
        registry = scrolled_rows::rows_stay(registry);
    }
    let (mut tree, mut all) = (SimpleTree::default(), vec![]);
    insert(&mut tree, None, root, &mut all);
    let words = images::source;
    let mut space = space.clone();
    if fresh {
        let one_by_one = edits.iter().flat_map(|edit| match edit {
            Edit::Together(edits) | Edit::AtOnce(edits) => &edits[..],
            edit => core::slice::from_ref(edit),
        });
        for edit in one_by_one {
            match edit {
                Edit::Style(i, s) => tree.set_style(all[*i], s.clone()),
                Edit::Text(i, n) => {
                    let epoch = tree.epoch(all[*i]);
                    tree.set_measured_leaf(all[*i], epoch, words(*n)).unwrap();
                }
                Edit::Move(i, parent, at) => tree.reparent(all[*i], all[*parent], *at),
                Edit::Add(parent, s) => all.push(tree.insert(Some(all[*parent]), s.clone())),
                Edit::Remove(i) => tree.remove(all[*i]),
                Edit::Window(width) => space = in_width(*width),
                Edit::Undone(_) | Edit::Together(_) | Edit::AtOnce(_) => {}
            }
        }
    }
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    if lines {
        job.set_shaper(Some(Box::new(DeterministicShaper::default())));
    }
    let (mut out, mut work) = (vec![], vec![]);
    let mut scene = scene::Scene::default();
    let after = if fresh { &[] } else { edits };
    for edit in core::iter::once(None).chain(after.iter().map(Some)) {
        if how != Lay::Early {
            job.settle();
        }
        job.begin_txn();
        let (now, undone) = match edit {
            None => (&[][..], false),
            Some(Edit::Undone(edits)) => (&edits[..], true),
            Some(Edit::Together(edits) | Edit::AtOnce(edits)) => (&edits[..], false),
            Some(edit) => (core::slice::from_ref(edit), false),
        };
        let at_once = matches!(edit, Some(Edit::AtOnce(_)));
        let mut charges = 0;
        let before = undone.then(|| scene.clone());
        for edit in core::iter::once(None)
            .chain(now.iter().map(Some))
            .skip(now.len().min(1))
        {
            match edit {
                None => {}
                Some(Edit::Style(i, s)) => root_sizes::restyle(&mut job, all[*i], s, in_steps),
                Some(Edit::Text(i, n)) => job.txn_set_leaf(all[*i], words(*n)),
                Some(Edit::Window(width)) => space = in_width(*width),
                Some(Edit::Move(i, parent, at)) => {
                    job.txn_reparent(all[*i], all[*parent], *at);
                }
                Some(Edit::Add(parent, s)) => {
                    all.push(job.txn_insert(Some(all[*parent]), s.clone()));
                }
                Some(Edit::Remove(i)) => {
                    job.txn_remove_begin(all[*i]);
                    while !job.txn_remove_step() {}
                }
                Some(Edit::Undone(_) | Edit::Together(_) | Edit::AtOnce(_)) => unreachable!(),
            }
            if at_once && !core::ptr::eq(edit.unwrap(), now.last().unwrap()) {
                continue;
            }
            let solver = job.tree().style(all[0]).display.child_solver();
            let (roots, slices) = (
                [(all[0], space.clone(), solver)],
                LayoutCheckpoints::default(),
            );
            #[cfg(debug_assertions)]
            let asked = job.widths_asked_alone();
            let mut task = job.txn_revalidate_roots(&roots, &slices);
            let result = if in_steps {
                loop {
                    charges += 1;
                    if let std::task::Poll::Ready(result) =
                        slices.poll(task.as_mut(), &mut Budget::new(1))
                    {
                        break result.unwrap();
                    }
                }
            } else {
                let mut budget = Budget::new(u32::MAX);
                #[cfg(debug_assertions)]
                let measured = MEASURED.get();
                let result = slices
                    .run_to_completion(task.as_mut(), &mut budget)
                    .unwrap();
                charges += u32::MAX - budget.remaining;
                #[cfg(debug_assertions)]
                if !fresh && !handed_over && how != Lay::Early {
                    let items = budget.layout_work.content_width_items;
                    WIDTH_ITEMS.with_borrow_mut(|all| all.push([items, MEASURED.get() - measured]));
                }
                result
            };
            drop(task);
            #[cfg(debug_assertions)]
            if matches!(how, Lay::Edited) {
                let asked = job.widths_asked_alone() - asked;
                QUESTIONS.with_borrow_mut(|all| all.push(result.child_questions + asked));
            }
            if !handed_over && how != Lay::Early {
                SPENT.with_borrow_mut(|all| all.push(result.spent));
            }
            scene.receive(job.arena(), &result);
        }
        work.push(charges);
        if let Some(before) = before {
            scene = before;
            while job.rollback_txn(&mut Budget::new(u32::MAX)).is_none() {}
        } else {
            while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
        }
        let (mut now, mut placed) = (vec![], vec![]);
        let accepted = job.accepted_fragment(all[0]).unwrap();
        scene.assert_is(&job, accepted);
        boxes(
            &job,
            accepted,
            LayoutPoint::default(),
            &mut now,
            &mut placed,
        );
        let proof = |&(_, id): &(NodeKey, FragmentId)| job.arena().with(id, |f| f.proof);
        if !handed_over && how != Lay::Early {
            PROOFS.with_borrow_mut(|all| all.push(placed.iter().map(proof).collect()));
        }
        // The deepest boxes first, so that those above are looked for.
        for (node, id) in placed.into_iter().rev() {
            assert_eq!(job.accepted_fragment(node), Some(id), "{node:?}");
        }
        // The baseline of a box that is no text can be of before an edit if nobody reads it.
        for (node, .., (_, baselines)) in &mut now {
            if !baseline_is_read(job.tree(), *node) {
                *baselines = Baselines::default();
            }
        }
        out.push(now);
    }
    (job, all, out, work)
}

std::thread_local! {
    /// How often texts were measured.
    static MEASURED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// What each layout knows of the height of each box.
    static PROOFS: std::cell::RefCell<Vec<Vec<HeightProof>>> =
        const { std::cell::RefCell::new(vec![]) };
    /// What the boxes of each layout were charged, with those asked only for their widths.
    static SPENT: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(vec![]) };
}
#[cfg(debug_assertions)]
std::thread_local! {
    /// Of each layout of an edited tree in one go, the items whose content widths were read, and
    /// how often a text was measured.
    static WIDTH_ITEMS: std::cell::RefCell<Vec<[u32; 2]>> =
        const { std::cell::RefCell::new(vec![]) };
    /// Of each layout of an edited tree in one go, how many questions about boxes it asked.
    static QUESTIONS: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(vec![]) };
}

/// After each edit, the record of each box holds what a fresh layout answers. The edits add and
/// take out no box.
#[track_caller]
fn assert_kept(root: &Node, edits: &[Edit]) {
    assert_kept_by(Lay::Edited, root, edits);
    assert_kept_by(Lay::HandedOver, root, edits);
}

#[track_caller]
fn assert_kept_by(how: Lay, root: &Node, edits: &[Edit]) {
    assert_kept_in(&in_width(320), how, root, edits);
}

#[track_caller]
fn assert_kept_in(space: &ConstraintSpace, how: Lay, root: &Node, edits: &[Edit]) {
    for n in 1..=edits.len() {
        let [(job, all, ..), (mut fresh, same, ..)] =
            [how, Lay::Fresh].map(|how| job_after(space, root, &edits[..n], how));
        for (node, same) in all.into_iter().zip(same) {
            if let Err(kept) = job.compare_observations(node, &mut fresh, same) {
                panic!("edit {n}: {node:?} {kept}");
            }
        }
    }
}

/// Returns what the first layout and each edit were charged, in whole turns and in steps.
#[track_caller]
fn assert_fresh(root: Node, edits: &[Edit]) -> [Vec<u32>; 2] {
    assert_fresh_in(in_width(320), root, edits)
}

fn in_width(width: i32) -> ConstraintSpace {
    ConstraintSpace {
        available: [Available::Definite(units(width)), Available::MaxContent],
        percent_basis: [Some(units(width)), None],
        new_formatting_context: true,
        ..Default::default()
    }
}

#[track_caller]
fn assert_fresh_in(space: ConstraintSpace, root: Node, edits: &[Edit]) -> [Vec<u32>; 2] {
    let fresh: Vec<_> = (1..=edits.len())
        .map(|n| {
            [Lay::Fresh, Lay::FreshInSteps]
                .map(|how| turns(&space, &root, &edits[..n], how).0.remove(0))
        })
        .collect();
    let edited = [Lay::HandedOver, Lay::Early, Lay::Edited, Lay::EditedInSteps];
    let [.., work, in_steps] = edited.map(|how| {
        let (edited, work) = turns(&space, &root, edits, how);
        for (n, fresh) in fresh.iter().enumerate() {
            for fresh in fresh {
                assert_eq!(&edited[n + 1], fresh, "edit {}", n + 1);
            }
        }
        work
    });
    [work, in_steps]
}

fn padded(n: f32) -> BoxStyle {
    BoxStyle {
        padding: [px(n); 4],
        ..style(Display::Block)
    }
}

/// An item of a percentage height is laid out at the row's, which its content gave.
#[test]
fn a_grid_row_follows_the_content_of_an_item_of_a_percentage_height() {
    let item = || {
        node(
            style(Display::Block),
            vec![node(sized(LengthValue::Auto, px(16.)), vec![])],
        )
    };
    let mut percent = sized(LengthValue::Auto, LengthValue::Percent(0.5));
    percent.overflow = [Overflow::Hidden; 2];
    assert_fresh(
        node(grid(Display::Grid, 2), vec![item(), item()]),
        &[
            Edit::Style(3, sized(LengthValue::Auto, px(2.))),
            Edit::Style(1, percent),
            Edit::Style(2, sized(LengthValue::Auto, px(40.))),
            Edit::Style(2, sized(LengthValue::Auto, px(6.))),
        ],
    );
}

#[test]
fn a_grid_item_fitted_to_its_text_follows_it() {
    let mut fitted = style(Display::Block);
    fitted.grid_item.justify_self = GridAlignment::Standard(AlignSelf::End);
    for display in [Display::Grid, Display::GridLanes] {
        for height in [LengthValue::Auto, px(20.)] {
            let item = BoxStyle {
                size: [LengthValue::Auto, height],
                ..fitted.clone()
            };
            assert_fresh(
                node(grid(display, 1), vec![text(item, 5)]),
                &[Edit::Text(1, 1), Edit::Text(1, 3)],
            );
        }
    }
}

#[test]
fn a_block_beside_hidden_ones_keeps_its_place_after_an_edit() {
    let hidden = |pad| BoxStyle {
        display: Display::None,
        ..padded(pad)
    };
    let mut children = vec![node(hidden(0.), vec![])];
    children.extend((0..3).map(|_| text(style(Display::Block), 5)));
    let mut moved = style(Display::Block);
    moved.margin[0] = px(7.);
    assert_fresh(
        node(style(Display::Block), children),
        &[Edit::Style(1, hidden(3.)), Edit::Style(4, moved)],
    );
}

/// `count` boxes 10 tall, each around one as tall.
fn rows(count: usize) -> Vec<Node> {
    let inner = || node(sized(LengthValue::Auto, px(10.)), vec![]);
    (0..count)
        .map(|_| node(style(Display::Block), vec![inner()]))
        .collect()
}

#[test]
fn a_last_block_moved_by_an_inset_does_not_lengthen_its_container() {
    let mut moved = style(Display::Block);
    moved.position = Position::Relative;
    moved.inset[0] = px(1.);
    let mut unmoved = style(Display::Block);
    unmoved.flex_grow = 1.;
    assert_fresh(
        node(padded(3.), rows(18)),
        &[Edit::Style(35, moved), Edit::Style(7, unmoved)],
    );
}

/// What an earlier box overflowed was inside its container until a later one got shorter.
#[test]
fn overflow_shows_once_its_container_is_shorter() {
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    let mut lines = style(Display::Flex);
    lines.flex_wrap = FlexWrap::Wrap;
    for container in [style(Display::Block), column, lines, grid(Display::Grid, 1)] {
        let mut children = rows(20);
        let wide = sized(LengthValue::Percent(1.), LengthValue::Auto);
        for child in &mut children {
            child.0 = wide.clone();
        }
        // Reaches 30 below its box, 20 above the bottom of the last one.
        children[17] = node(
            sized(LengthValue::Percent(1.), px(10.)),
            vec![node(sized(LengthValue::Auto, px(40.)), vec![])],
        );
        children[19].2[0].0.size[1] = px(40.);
        assert_fresh(
            node(container, children),
            &[Edit::Style(40, sized(LengthValue::Auto, px(5.)))],
        );
    }
}

/// An item that no longer aligns by its baseline gives the other one in its row its place back,
/// at the top of the row in Chromium.
#[test]
fn an_item_moves_back_when_no_other_shares_its_baseline() {
    let mut container = grid(Display::Grid, 2);
    container.align_items = AlignItems::Baseline;
    let tall = sized(LengthValue::Auto, px(10.));
    let mut stretched = tall.clone();
    stretched.align_self = AlignSelf::Stretch;
    // Their heights tell a later layout where the row above ends.
    let below = sized(LengthValue::Auto, LengthValue::Percent(1.));
    let items = [style(Display::Block), tall, below.clone(), below];
    assert_fresh(
        node(container, items.map(|s| node(s, vec![])).into()),
        &[Edit::Style(2, stretched)],
    );
}

#[test]
fn a_grid_held_at_its_maximum_height_sizes_its_rows_for_it() {
    let mut limited = grid(Display::Grid, 1);
    limited.max_size[1] = px(20.);
    let mut clipped = style(Display::Block);
    clipped.overflow = [Overflow::Hidden; 2];
    let row = |width| BoxStyle {
        size: [px(width), LengthValue::Auto],
        ..style(Display::Flex)
    };
    let item = |s: &BoxStyle| BoxStyle {
        size: [px(80.), LengthValue::Auto],
        ..s.clone()
    };
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    assert_fresh(
        node(
            row(300.),
            vec![node(item(&limited), vec![text(clipped, 5)])],
        ),
        &[Edit::Style(0, row(310.)), Edit::Style(0, column)],
    );
}

/// A width the container had before finds its old layout again, not what it recorded then.
#[test]
fn a_box_is_not_asked_a_question_from_another_width() {
    let width = |w| sized(px(w), LengthValue::Auto);
    let hidden = |pad| BoxStyle {
        display: Display::None,
        ..padded(pad)
    };
    let tree = node(
        width(320.),
        vec![node(
            style(Display::Block),
            vec![node(
                style(Display::Block),
                vec![text(style(Display::Block), 5), node(hidden(0.), vec![])],
            )],
        )],
    );
    assert_fresh(
        tree,
        &[
            Edit::Style(0, width(200.)),
            Edit::Style(0, width(310.)),
            Edit::Style(0, width(200.)),
            Edit::Style(4, hidden(1.)),
            Edit::Text(3, 6),
        ],
    );
}

/// The line weighs the width of a text's content where a limit holds the text itself.
#[test]
fn a_text_held_at_a_limit_still_gives_its_line_its_content_width() {
    let mut row = style(Display::Flex);
    row.size[0] = px(130.);
    let mut most = style(Display::Block);
    most.max_size[0] = px(116.);
    most.size[1] = LengthValue::Percent(0.5);
    most.max_size[1] = px(40.);
    let edits = [Edit::Text(2, 4), Edit::Text(2, 7)];
    let beside = || text(style(Display::Block), 5);
    assert_fresh(node(row.clone(), vec![beside(), text(most, 5)]), &edits);

    let mut least = style(Display::Block);
    least.min_size[0] = px(100.);
    least.flex_grow = 1.;
    row.size[0] = px(320.);
    let mut grows = style(Display::Block);
    grows.flex_grow = 1.;
    assert_fresh(
        node(row, vec![text(grows, 2), text(least, 1)]),
        &[Edit::Text(2, 2), Edit::Text(2, 1)],
    );
}

fn flex(direction: FlexDirection) -> BoxStyle {
    BoxStyle {
        flex_direction: direction,
        ..style(Display::Flex)
    }
}

fn column() -> BoxStyle {
    flex(FlexDirection::Column)
}

/// A percentage height resolves in a flex item that no longer has a height of its own.
#[test]
fn a_flex_item_that_loses_its_basis_is_laid_out_at_its_content_height() {
    let low = |flex_basis| BoxStyle {
        flex_basis,
        min_size: [LengthValue::Auto, px(10.)],
        ..style(Display::Block)
    };
    let full = sized(LengthValue::Auto, LengthValue::Percent(1.));
    let tree = |direction| {
        let inside = vec![
            node(full.clone(), vec![]),
            node(low(LengthValue::Auto), vec![]),
        ];
        let item = node(low(px(0.)), inside);
        node(style(Display::Flex), vec![node(direction, vec![item])])
    };
    assert_fresh(tree(column()), &[Edit::Style(2, style(Display::Block))]);
    assert_fresh(tree(column()), &[Edit::Style(1, style(Display::Block))]);
    assert_fresh(tree(style(Display::Flex)), &[Edit::Style(1, column())]);
}

/// A percentage flex basis is a height once the box that holds the item is a column.
#[test]
fn a_flex_basis_that_becomes_a_height_resolves() {
    let half = BoxStyle {
        flex_basis: LengthValue::Percent(0.5),
        min_size: [LengthValue::Auto, px(0.)],
        ..style(Display::Block)
    };
    let item = node(half, vec![node(sized(px(40.), px(16.)), vec![])]);
    let row = || style(Display::Flex);
    assert_fresh(
        node(row(), vec![node(row(), vec![node(row(), vec![item])])]),
        &[Edit::Style(2, column())],
    );
}

/// How far an item shrinks follows from its basis without its padding.
#[test]
fn padding_inside_a_flex_basis_changes_how_far_the_item_shrinks() {
    let item = |left| BoxStyle {
        padding: [px(0.), px(0.), px(0.), px(left)],
        flex_basis: px(200.),
        box_sizing: BoxSizing::BorderBox,
        overflow: [Overflow::Hidden; 2],
        ..style(Display::Block)
    };
    assert_fresh(
        node(
            style(Display::Flex),
            (0..2)
                .map(|_| {
                    node(
                        item(0.),
                        vec![node(sized(LengthValue::Auto, px(8.)), vec![])],
                    )
                })
                .collect(),
        ),
        &[Edit::Style(1, item(40.))],
    );
}

/// An item without a size fills its area whatever its margins were before, as in Chromium.
#[test]
fn a_stretched_item_fills_its_area_with_another_margin() {
    let mut tall = style(Display::Block);
    tall.max_size[1] = px(48.);
    for display in [Display::Grid, Display::GridLanes, Display::Block] {
        let mut container = grid(display, 2);
        container.grid_container.auto_flow.packing = GridPacking::Dense;
        for margin in [px(-4.), px(9.), LengthValue::Auto] {
            for side in 0..4 {
                let mut edited = text(style(Display::Block), 1).0;
                edited.margin[side] = margin;
                edited.grid_item.justify_self = GridAlignment::Standard(AlignSelf::Stretch);
                let row = || [text(tall.clone(), 9), text(style(Display::Block), 1)];
                let items = (0..3).flat_map(|_| row()).collect();
                let edits = [4, 6].map(|i| Edit::Style(i, edited.clone()));
                assert_fresh(node(container.clone(), items), &edits);
            }
        }
    }
}

/// Lanes that a box no longer holds show outside it.
#[test]
fn grid_lanes_overflow_a_box_that_gets_narrower() {
    let mut lanes = grid(Display::GridLanes, 0);
    lanes.grid.columns = vec![GridTrackSize::Length(px(60.))];
    let narrow = BoxStyle {
        size: [px(30.), LengthValue::Auto],
        ..lanes.clone()
    };
    assert_fresh(
        node(
            style(Display::Block),
            vec![node(lanes, vec![node(padded(8.), vec![])])],
        ),
        &[Edit::Style(1, narrow)],
    );
}

/// An item wider than its lane that moves to the last one shows outside the box.
#[test]
fn a_wide_item_that_moves_to_the_last_lane_overflows() {
    let row = |height| sized(LengthValue::Auto, px(height));
    assert_fresh(
        node(
            grid(Display::GridLanes, 2),
            vec![
                node(row(10.), vec![]),
                node(row(20.), vec![]),
                node(sized(px(200.), px(10.)), vec![]),
            ],
        ),
        &[Edit::Style(1, row(60.))],
    );
}

/// An item with a negative margin that moves to the first lane shows outside the box.
#[test]
fn an_item_that_moves_to_the_first_lane_overflows_its_start() {
    let row = |height| sized(LengthValue::Auto, px(height));
    let mut pulled = row(10.);
    pulled.margin[3] = px(-3.);
    let items = [row(40.), row(10.), pulled].map(|s| node(s, vec![]));
    assert_fresh(
        node(grid(Display::GridLanes, 2), items.into()),
        &[Edit::Style(2, row(80.))],
    );
}

/// An answer that an edit takes from an earlier run can come from the general solver, which
/// sizes a wrapping column that its maximum width cuts short.
#[test]
fn a_wrapping_column_wider_than_its_maximum_is_laid_out_at_it() {
    let wrapping = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        max_size: [px(120.), LengthValue::Auto],
        position: Position::Relative,
        ..column()
    };
    let positioned = BoxStyle {
        position: Position::Absolute,
        ..style(Display::Block)
    };
    let padded = BoxStyle {
        padding: [px(0.), px(2.), px(0.), px(0.)],
        ..style(Display::Block)
    };
    let inside = node(wrapping, vec![node(positioned, vec![text(padded, 3)])]);
    assert_fresh(
        node(
            style(Display::Flex),
            vec![node(style(Display::None), vec![inside])],
        ),
        &[
            Edit::Style(1, column()),
            Edit::Style(3, style(Display::Block)),
        ],
    );
}

/// A flex box that an earlier run left to the general solver is checked again in a resize,
/// though its parent's other checks are kept: it holds a text the cold path cannot place.
#[test]
fn a_resize_checks_a_box_that_an_earlier_run_did_not_look_into() {
    let positioned = BoxStyle {
        position: Position::Absolute,
        inset: [px(0.), px(-5.), px(0.), px(10.)],
        align_self: AlignSelf::Center,
        ..style(Display::Block)
    };
    let around = BoxStyle {
        position: Position::Relative,
        ..style(Display::Flex)
    };
    let growing = BoxStyle {
        flex_grow: 2.,
        min_size: [px(0.), LengthValue::Auto],
        ..style(Display::Block)
    };
    let padded = BoxStyle {
        padding: [px(0.), px(0.), px(0.), px(2.)],
        ..style(Display::Block)
    };
    let root = |width| sized(px(width), LengthValue::Auto);
    let inside = node(
        around,
        vec![node(style(Display::None), vec![]), text(positioned, 2)],
    );
    let row = vec![
        node(padded, vec![]),
        node(growing, vec![node(style(Display::None), vec![inside])]),
    ];
    assert_fresh(
        node(
            root(300.),
            vec![node(
                style(Display::Block),
                vec![node(style(Display::Flex), row)],
            )],
        ),
        &[
            Edit::Style(5, style(Display::Flex)),
            Edit::Style(3, style(Display::None)),
            Edit::Style(0, root(500.)),
        ],
    );
}

/// An automatic column gives up the room that a flexible column's item needs, and takes it
/// back when the item needs less.
#[test]
fn an_automatic_column_follows_the_minimum_of_a_flexible_one() {
    let mut columns = grid(Display::Grid, 0);
    columns.grid.columns = vec![GridTrackSize::Auto, GridTrackSize::Fr(1.)];
    let item = |width| BoxStyle {
        size: [px(width), px(10.)],
        ..style(Display::Block)
    };
    assert_fresh(
        node(
            columns,
            vec![
                text(style(Display::Block), 6),
                node(style(Display::Block), vec![]),
                text(style(Display::Block), 2),
                node(item(120.), vec![]),
            ],
        ),
        &[Edit::Style(4, item(60.))],
    );
}

/// A positioned box in a grid keeps its place when a row changes.
#[test]
fn a_positioned_box_in_a_grid_is_no_item_of_its_rows() {
    let positioned = BoxStyle {
        position: Position::Absolute,
        inset: [px(16.), px(18.), LengthValue::Auto, px(18.)],
        ..style(Display::Block)
    };
    assert_fresh(
        node(
            grid(Display::Grid, 3),
            vec![
                node(style(Display::Block), vec![]),
                text(style(Display::Block), 1),
                node(style(Display::Block), vec![]),
                node(positioned, vec![]),
            ],
        ),
        &[Edit::Text(2, 4)],
    );
}

/// A text moved down by a percentage of its container reads the height that the container's
/// content gives it.
#[test]
fn a_text_moved_by_a_percentage_reads_the_content_height_of_a_flex_item() {
    let moved = BoxStyle {
        position: Position::Relative,
        inset: [
            LengthValue::Percent(0.1),
            LengthValue::Auto,
            LengthValue::Auto,
            LengthValue::Auto,
        ],
        ..style(Display::Block)
    };
    let root = |width| BoxStyle {
        size: [px(width), px(200.)],
        ..column()
    };
    let inside = vec![
        text(moved, 1),
        node(sized(LengthValue::Auto, px(84.)), vec![]),
    ];
    assert_fresh(
        node(root(100.), vec![node(column(), inside)]),
        &[Edit::Style(0, root(150.))],
    );
}

/// An item that keeps its layout in a fixed lane still widens the flexible one for the
/// `max-content` box inside it.
#[test]
fn a_flexible_lane_holds_a_max_content_box_after_a_resize() {
    let lanes = |width| {
        let mut s = grid(Display::GridLanes, 0);
        s.grid.columns = vec![GridTrackSize::Length(px(60.)), GridTrackSize::Fr(1.)];
        s.size[0] = px(width);
        s
    };
    let wide = sized(LengthValue::Keyword(SizeKeyword::MaxContent), px(8.));
    let item = node(style(Display::Block), vec![text(wide, 5)]);
    let row = sized(LengthValue::Auto, px(8.));
    assert_fresh(
        node(lanes(100.), vec![item, node(row, vec![])]),
        &[Edit::Style(0, lanes(200.))],
    );
}

/// A flexible column is no narrower than the padding of an item that clips its content.
#[test]
fn padding_of_an_item_that_clips_its_content_changes_a_flexible_column() {
    for display in [Display::Grid, Display::GridLanes] {
        for width in [LengthValue::Auto, LengthValue::Percent(1.)] {
            let item = |padding| {
                let mut s = BoxStyle {
                    box_sizing: BoxSizing::BorderBox,
                    overflow: [Overflow::Hidden; 2],
                    ..sized(width, px(8.))
                };
                s.padding[3] = px(padding);
                s.margin[1] = px(3.);
                s
            };
            let mut columns = grid(display, 0);
            columns.grid.columns = vec![GridTrackSize::Fr(1.); 2];
            columns.size[0] = px(100.);
            assert_fresh(
                node(columns, vec![node(item(80.), vec![])]),
                &[Edit::Style(1, item(60.))],
            );
        }
    }
}

/// A grid that its own row stretched is measured again at the height of its content.
#[test]
fn a_stretched_grid_whose_item_grows_is_measured_at_its_content_height() {
    let mut inner = grid(Display::Grid, 1);
    inner.size[1] = LengthValue::Auto;
    let empty = || node(style(Display::Block), vec![]);
    let items = vec![empty(), empty(), text(style(Display::Block), 1), empty()];
    let rows = vec![
        empty(),
        empty(),
        node(sized(LengthValue::Auto, px(25.)), vec![]),
        node(inner, items),
    ];
    assert_fresh(
        node(grid(Display::Grid, 2), rows),
        &[Edit::Style(6, sized(LengthValue::Auto, px(4.)))],
    );
}

fn least(width: LengthValue, height: LengthValue) -> BoxStyle {
    BoxStyle {
        min_size: [width, height],
        ..style(Display::Block)
    }
}

fn block(inside: Vec<Node>) -> Node {
    node(style(Display::Block), inside)
}

fn row(inside: Vec<Node>) -> Node {
    node(flex(FlexDirection::Row), inside)
}

fn hidden(inside: Vec<Node>) -> Node {
    node(style(Display::None), inside)
}

fn positioned(inside: Vec<Node>) -> Node {
    let mut s = style(Display::Block);
    s.position = Position::Absolute;
    node(s, inside)
}

/// Back at a width it had before, a text is asked for that width alone.
#[test]
fn an_edit_between_two_widths_costs_what_it_does_at_one() {
    let width = |w| sized(px(w), LengthValue::Auto);
    let tree = |w| {
        let text = text(style(Display::Block), 6);
        node(width(w), vec![block(vec![block(vec![text])])])
    };
    let resize = |w| Edit::Style(0, width(w));
    let edit = |words| Edit::Text(3, words);
    let stays = assert_fresh(tree(200.), &[edit(9), edit(6)]);
    let edits = [
        resize(200.),
        edit(9),
        edit(6),
        resize(320.),
        edit(9),
        edit(6),
        resize(200.),
        edit(9),
        edit(6),
    ];
    let moves = assert_fresh(tree(320.), &edits);
    for (stays, moves) in stays.iter().zip(&moves) {
        assert_eq!([&stays[1..], &stays[1..]], [&moves[2..4], &moves[8..]]);
    }
}

/// The row lays the column out at its content height, then at its own. No line but the
/// text's own is laid out again.
#[test]
fn an_edit_that_one_line_absorbs_costs_the_same_beside_more_lines() {
    let edits = [2, 3, 2].map(|words| Edit::Text(4, words));
    let work = |lines: usize| {
        let mut line = flex(FlexDirection::Row);
        line.align_items = AlignItems::Center;
        let lines = (0..lines)
            .map(|_| {
                let text = text(style(Display::Block), 3);
                node(line.clone(), vec![block(vec![text])])
            })
            .collect();
        let column = BoxStyle {
            flex_grow: 1.,
            flex_basis: px(0.),
            min_size: [px(0.); 2],
            ..flex(FlexDirection::Column)
        };
        let tall = node(sized(px(20.), px(400.)), vec![]);
        let work = assert_fresh(row(vec![node(column, lines), tall]), &edits);
        work.map(|charges| charges[1..].to_vec())
    };
    assert_eq!(work(1), work(24));
}

fn wide_column(width: f32) -> BoxStyle {
    BoxStyle {
        size: [px(width), LengthValue::Auto],
        ..flex(FlexDirection::Column)
    }
}

/// Each level is laid out once by itself and once by the level above, not once by every
/// level above.
#[test]
fn an_edit_that_changes_every_level_costs_a_few_layouts_of_them() {
    let growing = |flex_direction| BoxStyle {
        flex_grow: 1.,
        ..flex(flex_direction)
    };
    let (rows, columns) = (FlexDirection::Row, FlexDirection::Column);
    for levels in [
        vec![flex(columns)],
        vec![flex(rows)],
        vec![style(Display::Block)],
        vec![flex(rows), flex(columns)],
        vec![growing(columns), growing(rows)],
    ] {
        let mut tree = text(style(Display::Block), 9);
        for level in levels.iter().cycle().take(24) {
            let beside = node(sized(px(4.), px(3.)), vec![]);
            tree = node(level.clone(), vec![tree, beside]);
        }
        let edits = [17, 9, 25].map(|words| Edit::Text(25, words));
        for work in assert_fresh(block(vec![tree]), &edits) {
            assert!(work[1..].iter().all(|&w| 2 * w <= 5 * work[0]), "{work:?}");
        }
    }
}

/// A grid lays out an item at its content height and again at its row's. Each level here is
/// taller than the one inside it, so it lays out every level below it again, but only once.
/// A first layout does so also around a box that the fast path declines.
#[test]
fn grids_inside_each_other_do_not_multiply_the_work() {
    let mut reverse = flex(FlexDirection::Row);
    reverse.flex_wrap = FlexWrap::WrapReverse;
    let work = |levels: u8, declined: bool| {
        let mut columns = grid(Display::Grid, 2);
        columns.grid.columns[1] = GridTrackSize::Length(px(4.));
        let mut tree = text(style(Display::Block), 9);
        if declined {
            tree = node(reverse.clone(), vec![tree, text(style(Display::Block), 2)]);
        }
        for level in 1..=levels {
            let taller = node(sized(px(4.), px(200. + 20. * f32::from(level))), vec![]);
            tree = node(columns.clone(), vec![tree, taller]);
        }
        let edit = Edit::Text(usize::from(levels) + 1 + usize::from(declined), 17);
        assert_fresh(block(vec![tree]), &[edit])[0].clone()
    };
    for declined in [false, true] {
        let (shallow, deep) = (work(8, declined), work(16, declined));
        assert!(deep[0] <= 4 * shallow[0], "{shallow:?} {deep:?}");
        // In an edit the general solver lays out the grids around a declined box as well. It
        // asks more than twice as much for four levels more, here and in a first layout alone.
        let most = if declined { 8 * shallow[1] } else { deep[0] };
        assert!(deep[1] <= most, "{shallow:?} {deep:?}");
    }
}

/// Its height is given, and `min-content` then limits it to the height of its rows.
#[test]
fn a_scroll_container_limited_to_its_content_keeps_that_limit_in_a_shorter_grid() {
    let of = |height| BoxStyle {
        size: [px(57.), height],
        ..grid(Display::Grid, 1)
    };
    let port = BoxStyle {
        overflow: [Overflow::Hidden; 2],
        max_size: [
            LengthValue::Auto,
            LengthValue::Keyword(SizeKeyword::MinContent),
        ],
        ..style(Display::Block)
    };
    let row = node(sized(px(20.), px(80.)), vec![]);
    let tree = node(of(px(109.)), vec![node(port, vec![row])]);
    assert_fresh(
        tree,
        &[
            Edit::Style(0, of(LengthValue::Auto)),
            Edit::Style(0, of(px(40.))),
        ],
    );
}

/// `stretch` gives a text with a ratio the width of its parent, not one from its height.
#[test]
fn a_stretched_text_with_a_ratio_keeps_its_width_after_an_edit() {
    let square = |padding| BoxStyle {
        aspect_ratio: Some(AspectRatio::new(1., 1.)),
        padding: [px(0.), px(0.), px(0.), px(padding)],
        size: [LengthValue::Auto, px(74.)],
        ..style(Display::Block)
    };
    let mut parent = style(Display::Block);
    parent.grid_container.justify_items = GridAlignment::Standard(AlignSelf::Stretch);
    let edited = text(square(0.), 1).0;
    let tree = node(parent, vec![text(square(7.), 1)]);
    assert_fresh(tree, &[Edit::Style(1, edited)]);
}

/// A growing item is laid out at the height left to it as long as its content fits. A margin
/// above its last box shows nowhere in that layout, only in the flex base size, which its
/// container reads.
#[test]
fn a_growing_item_whose_content_no_longer_fits_takes_its_height() {
    let growing = BoxStyle {
        flex_grow: 1.,
        flex_shrink: 0.,
        min_size: [px(0.); 2],
        justify_content: JustifyContent::FlexEnd,
        ..flex(FlexDirection::Column)
    };
    let around = BoxStyle {
        size: [px(300.), px(200.)],
        ..flex(FlexDirection::Column)
    };
    let last = |above| {
        let mut s = sized(px(20.), px(10.));
        s.margin[0] = px(above);
        s
    };
    let inside = vec![
        node(sized(px(20.), px(40.)), vec![]),
        node(growing, vec![node(last(0.), vec![])]),
    ];
    let edits = [100., 300., 0., 151.].map(|above| Edit::Style(4, last(above)));
    assert_fresh(
        node(style(Display::Block), vec![node(around, inside)]),
        &edits,
    );
}

/// The outer block answers from the layout it kept, so the box inside it is not asked again.
#[test]
fn a_box_has_the_layout_of_its_width_after_a_resize_back() {
    let half = || node(sized(LengthValue::Percent(0.5), px(10.)), vec![]);
    let tree = node(wide_column(400.), vec![block(vec![half()])]);
    let edits = [420., 440., 300., 440.].map(|width| Edit::Style(0, wide_column(width)));
    assert_fresh(tree, &edits);
}

/// The root places the positioned box, which is found there from below.
#[test]
fn a_positioned_box_is_found_in_the_layout_that_placed_it() {
    let root = |width| BoxStyle {
        position: Position::Relative,
        ..wide_column(width)
    };
    let half = |display| BoxStyle {
        display,
        position: Position::Absolute,
        ..sized(LengthValue::Percent(0.5), px(10.))
    };
    let inside = vec![node(sized(px(7.), px(7.)), vec![])];
    let around = vec![
        hidden(vec![block(vec![])]),
        node(half(Display::Block), inside),
        block(vec![]),
    ];
    let tree = node(root(400.), vec![block(vec![block(around)])]);
    let edits = [
        Edit::Style(0, root(300.)),
        Edit::Style(5, half(Display::None)),
        Edit::Style(0, root(400.)),
        Edit::Style(5, half(Display::Block)),
        Edit::Style(0, root(300.)),
    ];
    assert_fresh(tree, &edits);
}

/// A row laid out again at its own height stretches a box to it, which then has a width by
/// its ratio. Chromium's box of ratio 2 is 40 by 20 before and after the edit.
#[test]
fn a_ratio_box_keeps_its_width_when_a_limit_beside_its_row_changes() {
    let ratio = |ratio| BoxStyle {
        aspect_ratio: ratio,
        ..style(Display::Block)
    };
    let row = node(
        style(Display::Flex),
        vec![
            node(sized(LengthValue::Auto, px(20.)), vec![]),
            node(ratio(Some(AspectRatio::new(2., 1.))), vec![]),
        ],
    );
    let first = ratio(Some(AspectRatio::new(3., 2.)));
    let limited = BoxStyle {
        max_size: [px(30.), LengthValue::Auto],
        ..first.clone()
    };
    let item = node(column(), vec![node(first, vec![]), row]);
    assert_fresh(
        node(style(Display::Flex), vec![item]),
        &[Edit::Style(2, limited)],
    );
}

/// A text that gets a height still wraps at its maximum width: its lines reach 80px down, as
/// in Chromium.
#[test]
fn a_text_that_gets_a_height_shows_all_its_lines() {
    let mut limited = BoxStyle::default();
    limited.max_size[0] = px(50.);
    let mut edited = limited.clone();
    edited.size[1] = px(20.);
    let inner = node(column(), vec![text(limited, 5)]);
    let inner = node(flex(FlexDirection::Row), vec![inner]);
    assert_fresh(
        node(flex(FlexDirection::Row), vec![inner]),
        &[Edit::Style(3, edited)],
    );
}

/// A word 1/64px wider than its box fits, whether the text is measured or remembered.
#[test]
fn a_line_that_fits_by_a_unit_reaches_no_further_after_an_edit() {
    let narrow = LengthValue::Px(40. - 1. / 64.);
    let lines = text(sized(LengthValue::Percent(1.), LengthValue::Auto), 5);
    let mut row = flex(FlexDirection::Row);
    row.size = [narrow, px(20.)];
    assert_fresh(
        node(
            style(Display::Block),
            vec![node(sized(narrow, LengthValue::Auto), vec![lines])],
        ),
        &[Edit::Style(1, row)],
    );
}

/// A text keeps no width from the row it grew in once the row is a block: in Chromium its
/// ratio makes it 22.5px wide under a height of 15px, and `max-content` as wide as its word.
#[test]
fn a_text_that_grew_in_a_row_gets_its_own_width_in_a_block() {
    let mut row = flex(FlexDirection::Row);
    row.size[1] = px(60.);
    let block = sized(LengthValue::Auto, px(60.));
    let mut item = style(Display::Block);
    item.flex_grow = 1.;
    item.align_self = AlignSelf::FlexStart;
    item.max_size[1] = px(15.);
    let mut ratio = item.clone();
    ratio.aspect_ratio = Some(AspectRatio::new(3., 2.));
    item.size[0] = LengthValue::Keyword(SizeKeyword::MaxContent);
    for item in [ratio, item] {
        assert_fresh(
            node(row.clone(), vec![text(item, 1)]),
            &[Edit::Style(0, block.clone())],
        );
    }
}

/// An empty item has no content to measure. Its first child gives it an automatic minimum width,
/// though its height stays.
#[test]
fn an_empty_flex_item_is_as_wide_as_the_first_box_added_to_it() {
    let narrow = |direction| BoxStyle {
        size: [px(30.), LengthValue::Auto],
        align_items: AlignItems::FlexStart,
        ..flex(direction)
    };
    let mut grows = style(Display::Block);
    grows.flex_grow = 1.;
    for direction in [FlexDirection::Row, FlexDirection::Column] {
        for item in [style(Display::Block), grows.clone()] {
            let list = node(flex(direction), vec![node(item, vec![])]);
            let edits = [
                Edit::Style(1, narrow(direction)),
                Edit::Add(2, sized(px(200.), px(0.))),
            ];
            assert_fresh(node(style(Display::Block), vec![list]), &edits);
        }
    }
}

/// The root contains a float two boxes down. The float still makes it taller after an edit of the
/// box between them, which reuses the layout of the box around the float.
#[test]
fn a_float_reaches_the_root_through_a_box_with_new_padding() {
    let float = BoxStyle {
        float: FloatSide::Left,
        ..sized(px(60.), px(16.))
    };
    let around = node(style(Display::Block), vec![node(float, vec![])]);
    let root = node(
        style(Display::Block),
        vec![node(style(Display::Block), vec![around])],
    );
    let narrow = sized(px(200.), LengthValue::Auto);
    let padded = BoxStyle {
        padding: [px(0.), px(5.), px(0.), px(0.)],
        ..narrow.clone()
    };
    assert_fresh(root, &[Edit::Style(1, narrow), Edit::Style(1, padded)]);
}
