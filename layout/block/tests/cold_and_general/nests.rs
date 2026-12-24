//! Boxes the fast path declines inside ones it takes, far down.
use super::*;

/// Columns and rows, blocks or grids inside each other, each beside an empty box. Every
/// `every`th also holds lines packed in reverse, which the fast path declines.
fn nest(levels: usize, every: usize, display: Display) -> Node {
    let small = || {
        let mut s = style(Display::Block);
        s.size = [px(20.), px(10.)];
        node(s, vec![])
    };
    let mut inner = small();
    for i in (1..=levels).rev() {
        let mut level = style(if i % 2 == 0 { display } else { Display::Flex });
        if i / 7 % 2 == 0 {
            level.flex_direction = FlexDirection::Column;
        }
        let mut children = vec![inner, small()];
        if i % every == 0 {
            let mut reverse = style(Display::Flex);
            reverse.flex_wrap = FlexWrap::WrapReverse;
            children.push(node(reverse, vec![small(), small()]));
        }
        inner = node(level, children);
    }
    inner
}

/// Lays out a tree in a first layout, a resize and an edit. Apps lay out on small stacks.
fn fits_a_small_stack(root_solver: Solver, nested: impl FnOnce() -> Node + Send + 'static) {
    let lay_out = move || {
        let mut tree = SimpleTree::default();
        let root = insert(&mut tree, None, &nested());
        let mut innermost = root;
        while let Some(&next) = tree.children(innermost).first() {
            innermost = next;
        }
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        for (node, width) in [(root, 300.), (root, 310.), (innermost, 30.), (root, 290.)] {
            job.begin_txn();
            let mut style = job.tree().style(node).clone();
            style.size[0] = px(width);
            job.txn_set_style(node, style);
            let slices = LayoutCheckpoints::default();
            let roots = [(root, viewport(), root_solver)];
            let mut task = job.txn_revalidate_roots(&roots, &slices);
            slices
                .run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX))
                .unwrap();
            drop(task);
            while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
        }
    };
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(lay_out)
        .unwrap()
        .join()
        .unwrap();
}

/// Each answer for a declined box nests the general solver in the fast path.
#[test]
fn declined_boxes_inside_each_other_fit_a_small_stack() {
    for every in 1..=6 {
        for display in [Display::Flex, Display::Block, Display::Grid] {
            fits_a_small_stack(Solver::Flex, move || nest(200, every, display));
        }
    }
}

/// An absolute box in a nest of blocks stands as many levels down as its block.
#[test]
fn absolute_boxes_inside_nested_blocks_fit_a_small_stack() {
    fits_a_small_stack(Solver::Block, || {
        (1..=200)
            .rev()
            .fold(node(style(Display::Block), vec![]), |inner, i| {
                let mut level = style(Display::Block);
                if i % 5 == 0 {
                    (level.position, level.inset) = (Position::Absolute, [px(0.); 4]);
                } else {
                    level.position = Position::Relative;
                }
                node(level, vec![inner])
            })
    });
}

/// A debug build's frames are several times as large.
const STACK: usize = if cfg!(debug_assertions) {
    2 << 20
} else {
    256 << 10
};
