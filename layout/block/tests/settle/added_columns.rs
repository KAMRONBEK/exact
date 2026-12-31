//! Grids with an item in a column that no style names, on a page that breaks its own lines.
use super::*;
use exact_layout_block::BlockFrame;

/// The page with a grid of one named column in a box as wide as its content. The first item adds a
/// second column, in which the last text stands. With `deep`, each text is in a box of its item.
/// Returns the box around the grid, the grid, both texts and a box below the grid.
fn page(words: [usize; 2], deep: bool) -> (LayoutSession, NodeKey, [NodeKey; 5]) {
    let mut around = block();
    around.size[0] = LengthValue::Keyword(SizeKeyword::MaxContent);
    let mut grid = BoxStyle {
        display: Display::Grid,
        ..block()
    };
    grid.grid.columns = vec![GridTrackSize::Length(LengthValue::Px(60.))];
    let mut over = block();
    over.grid_item.placement[0][1] = GridLine::Span(2);
    let mut tree = SimpleTree::default();
    let page = tree.insert(None, block());
    let around = tree.insert(Some(page), around);
    let grid = tree.insert(Some(around), grid);
    tree.insert(Some(grid), over);
    let [first, second] = words.map(|count| {
        let item = tree.insert(Some(grid), block());
        let text = match deep {
            true => tree.insert(Some(item), block()),
            false => item,
        };
        tree.set_text(text, text_of(count));
        text
    });
    let below = tree.insert(Some(around), block());
    let job = breaking_its_own_lines(tree);
    (job, page, [around, grid, first, second, below])
}

/// A session for a page that breaks its own lines.
pub(super) fn breaking_its_own_lines(tree: SimpleTree) -> LayoutSession {
    let registry = registry().with_factory_beside_fast_paths(|q| {
        (q.solver == Solver::Block).then(|| {
            let shaper = Box::new(DeterministicShaper::default());
            let frame = BlockFrame::new(&q.kind).with_font_services(shaper);
            Ok(Box::new(frame) as Box<dyn SolverFrame>)
        })
    });
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    job.set_shaper(Some(Box::new(DeterministicShaper::default())));
    job
}

fn text_of(words: usize) -> String {
    vec!["word"; words].join(" ")
}

pub(super) fn turn(
    job: &mut LayoutSession,
    page: NodeKey,
    width: i32,
    edit: impl Fn(&mut LayoutSession),
) {
    job.begin_txn();
    edit(job);
    lay_out(job, page, space(width), true);
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    job.settle();
}

pub(super) fn widths<const N: usize>(job: &LayoutSession, boxes: [NodeKey; N]) -> [LayoutUnit; N] {
    let layouts = boxes.map(|node| job.accepted_fragment(node).unwrap());
    layouts.map(|id| job.arena().get(id).size.width)
}

/// An edit after a resize gives the last text fewer words. `beside` is what the resize's turn edits.
fn assert_narrows(deep: bool, beside: impl Fn(&mut LayoutSession, [NodeKey; 5])) {
    let (mut job, root, boxes) = page([5, 7], deep);
    turn(&mut job, root, 320, |_| ());
    turn(&mut job, root, 90, |job| beside(job, boxes));
    turn(&mut job, root, 90, |job| {
        job.txn_set_text(boxes[3], text_of(1))
    });
    let (mut fresh, root, same) = page([5, 1], deep);
    turn(&mut fresh, root, 90, |_| ());
    assert_eq!(widths(&job, boxes), widths(&fresh, same));
}

#[test]
fn a_shorter_text_in_an_added_column_narrows_the_boxes_around_the_grid() {
    assert_narrows(false, |job, boxes| job.txn_set_text(boxes[2], text_of(4)));
}

#[test]
fn a_shorter_text_inside_an_item_in_an_added_column_narrows_them_too() {
    assert_narrows(true, |job, boxes| {
        let mut below = block();
        below.margin[2] = LengthValue::Px(1.);
        job.txn_set_style(boxes[4], below);
    });
}
