//! Grids without a column template: their items share one column, which
//! `grid-auto-columns` sizes. The boxes are Chromium's.
use super::*;

/// A grid that only its cold path may answer.
struct Cold(exact_layout_grid::GridFrame);
impl SolverFrame for Cold {
    fn prepare_for_pool(&mut self) -> bool {
        self.0.prepare_for_pool()
    }
    fn recycle(&mut self, node: NodeKey, kind: &QuestionKind) -> bool {
        self.0.recycle(node, kind)
    }
    fn try_answer_cold_inline(
        &self,
        kind: &QuestionKind,
        ctx: &StepContext<'_>,
        cold: &mut ColdContext<'_>,
        budget: &mut Budget,
    ) -> Option<Result<FrameAnswer, LayoutRefusal>> {
        self.0.try_answer_cold_inline(kind, ctx, cold, budget)
    }
    fn allows_cold_inline_dispatch(&self) -> bool {
        self.0.allows_cold_inline_dispatch()
    }
    fn step(&mut self, _: &mut StepContext<'_>, _: &mut Budget) -> FrameStep {
        panic!("the general solver laid out a grid")
    }
}

pub(super) fn assert_cold(root: &Node) {
    let mut tree = SimpleTree::default();
    let key = insert(&mut tree, None, root);
    let solver = tree.style(key).display.child_solver();
    let mut registry = registry();
    registry.grid = |_, kind| Ok(Box::new(Cold(exact_layout_grid::GridFrame::new(kind))));
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    job.start(key, viewport(), solver).unwrap();
    assert!(matches!(
        job.step(&mut Budget::new(u32::MAX)),
        Poll::Done(_)
    ));
}

fn spaced(auto_columns: Vec<GridTrackSize>) -> BoxStyle {
    let mut grid = style(Display::Grid);
    grid.grid_container.auto_tracks[0] = auto_columns;
    grid.gap = [px(7.), px(4.)];
    grid
}

pub(super) fn box_of(width: f32, height: f32) -> Node {
    let mut item = style(Display::Block);
    item.size = [px(width), px(height)];
    node(item, vec![])
}

#[test]
fn a_grid_without_a_template_has_one_column() {
    let fixed = |width| GridTrackSize::Length(px(width));
    let flexible = GridTrackSize::MinMax(Box::new((fixed(0.), GridTrackSize::Fr(1.))));
    for (auto_columns, column, height) in [
        (vec![], 320., 16.),
        (vec![GridTrackSize::Auto, fixed(9.)], 320., 16.),
        (vec![fixed(90.), fixed(9.)], 90., 48.),
        (vec![flexible], 320., 16.),
    ] {
        let grid = || {
            let items = vec![text(style(Display::Block)), box_of(30., 10.)];
            node(spaced(auto_columns.clone()), items)
        };
        assert_cold(&grid());
        let boxes = [
            [0., 0., 320., height + 14.],
            [0., 0., column, height],
            [0., height + 4., 30., 10.],
        ];
        assert_boxes(grid(), &boxes);
    }
}

#[test]
fn a_grid_without_a_template_is_as_wide_as_its_widest_item() {
    let row = || {
        let items = vec![box_of(30., 10.), text(style(Display::Block))];
        let grid = node(spaced(vec![]), items);
        node(style(Display::Flex), vec![grid, box_of(20., 5.)])
    };
    assert_cold(&row());
    let boxes = [
        [0., 0., 320., 30.],
        [0., 0., 200., 30.],
        [0., 0., 30., 10.],
        [0., 14., 200., 16.],
        [200., 0., 20., 5.],
    ];
    assert_boxes(row(), &boxes);
}

/// An item past the first column makes more of them (CSS Grid 2 §7.5).
#[test]
fn an_item_over_two_columns_adds_one_to_a_grid_without_a_template() {
    let mut wide = style(Display::Block);
    wide.size[1] = px(10.);
    wide.grid_item.placement[0][0] = GridLine::Span(2);
    let small = |height| {
        let mut item = style(Display::Block);
        item.size[1] = px(height);
        node(item, vec![])
    };
    let items = vec![small(6.), node(wide, vec![]), small(8.)];
    assert_boxes(
        node(spaced(vec![]), items),
        &[
            [0., 0., 320., 32.],
            [0., 0., 156.5, 6.],
            [0., 10., 320., 10.],
            [0., 24., 156.5, 8.],
        ],
    );
}
