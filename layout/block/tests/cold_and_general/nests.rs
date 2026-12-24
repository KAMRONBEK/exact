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

/// Each answer for a declined box nests the general solver in the fast path, in a first
/// layout, a resize and an edit. Apps lay out on small stacks.
#[test]
fn declined_boxes_inside_each_other_fit_a_small_stack() {
    let lay_out = |every: usize, display: Display| {
        let mut tree = SimpleTree::default();
        let root = insert(&mut tree, None, &nest(200, every, display));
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
            let roots = [(root, viewport(), Solver::Flex)];
            let mut task = job.txn_revalidate_roots(&roots, &slices);
            slices
                .run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX))
                .unwrap();
            drop(task);
            while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
        }
    };
    for every in 1..=6 {
        for display in [Display::Flex, Display::Block, Display::Grid] {
            std::thread::Builder::new()
                .stack_size(STACK)
                .spawn(move || lay_out(every, display))
                .unwrap()
                .join()
                .unwrap();
        }
    }
}

/// A debug build's frames are several times as large.
const STACK: usize = if cfg!(debug_assertions) {
    2 << 20
} else {
    256 << 10
};
