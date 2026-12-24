#[path = "../../../api/tests/support/fast_path.rs"]
mod fast_path;

use exact_layout::*;

pub fn px(v: f32) -> LayoutUnit {
    LayoutUnit::from_f32(v, Rounding::Trunc).unwrap()
}

pub fn container() -> BoxStyle {
    BoxStyle {
        display: Display::Flex,
        size: [LengthValue::Px(100.), LengthValue::Auto],
        ..Default::default()
    }
}

pub fn item(basis: f32) -> BoxStyle {
    BoxStyle {
        display: Display::Flex,
        flex_basis: LengthValue::Px(basis),
        size: [LengthValue::Auto, LengthValue::Px(10.)],
        min_size: [LengthValue::Px(0.); 2],
        ..Default::default()
    }
}

pub fn run(
    tree: SimpleTree,
    root: NodeKey,
    space: ConstraintSpace,
    factory: SolverFactory,
    slice: u32,
) -> (CanonicalTree, usize) {
    run_with(tree, root, space, factory, |job| {
        job.step(&mut Budget::new(slice))
    })
}

pub fn run_with(
    tree: SimpleTree,
    root: NodeKey,
    space: ConstraintSpace,
    factory: SolverFactory,
    step: impl FnMut(&mut LayoutJob) -> Poll,
) -> (CanonicalTree, usize) {
    let default = || {
        let mut registry = SolverRegistry::new(|_, _| Err(LayoutRefusal::UnlinkedSolver("block")));
        registry.flex = exact_layout_flex::balanced_flex_factory;
        registry
    };
    let tree = fast_path::check(tree, &[(root, space, Solver::Flex)], default, || None);
    run_only(tree, root, space, factory, step)
}

/// Leaves the epochs of the tree alone, which a check on the fast path advances.
pub fn run_only(
    tree: SimpleTree,
    root: NodeKey,
    space: ConstraintSpace,
    factory: SolverFactory,
    mut step: impl FnMut(&mut LayoutJob) -> Poll,
) -> (CanonicalTree, usize) {
    let mut registry = SolverRegistry::new(|_, _| Err(LayoutRefusal::UnlinkedSolver("block")));
    registry.flex = factory;
    let releases = LayoutReleases::default();
    let mut job = releases.job(1, 1, tree, registry);
    job.start(root, space, Solver::Flex).unwrap();
    for yields in 0..100_000 {
        match step(&mut job) {
            Poll::Refused(error) => panic!("unexpected layout refusal: {error:?}"),
            Poll::Yielded => (),
            Poll::Done(answer) => {
                return (canonicalize_fragment_tree(job.arena(), answer.root), yields)
            }
            Poll::NeedsShaping(_) => panic!("unexpected shaping request"),
        }
    }
    panic!("solver did not finish")
}

pub fn flat(parent: BoxStyle, children: &[BoxStyle]) -> (SimpleTree, NodeKey) {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, parent);
    for child in children {
        tree.insert(Some(root), child.clone());
    }
    (tree, root)
}
