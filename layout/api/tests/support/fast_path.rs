//! The fast path answers only for the default solvers, and a suite that gives a solver fonts or
//! options of its own switches it off. This lays a tree out without them, by the general solvers
//! and then on the fast path, in the synchronous turn that a product runs.
use exact_layout::*;

pub type Roots = [(NodeKey, ConstraintSpace, Solver); 1];

/// Panics unless both ways give each box the same fragment. Returns the tree.
#[track_caller]
pub fn check(
    tree: SimpleTree,
    roots: &Roots,
    registry: impl Fn() -> SolverRegistry,
    shaper: impl Fn() -> Option<Box<dyn Shaper>>,
) -> SimpleTree {
    // A factory that configures nothing still leaves every box to the general solvers.
    let general = registry().with_configured_factory(|_| None);
    let (tree, general) = solve_in_turn(tree, roots, general, shaper());
    let (tree, fast) = solve_in_turn(tree, roots, registry(), shaper());
    if let (Ok(fast), Ok(general)) = (&fast, &general) {
        for (fast, general) in fast.iter().zip(general) {
            assert_eq!(fast, general, "the fast path, then the general solvers");
        }
    }
    assert_eq!(fast, general, "the fast path, then the general solvers");
    tree
}

fn solve_in_turn(
    tree: SimpleTree,
    roots: &Roots,
    registry: SolverRegistry,
    shaper: Option<Box<dyn Shaper>>,
) -> (SimpleTree, Result<Vec<Fragment>, LayoutRefusal>) {
    let whole = || Budget::new(u32::MAX);
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    job.set_shaper(shaper);
    job.begin_txn();
    let slices = LayoutCheckpoints::default();
    let mut task = job.txn_revalidate_roots(roots, &slices);
    let result = slices.run_to_completion(task.as_mut(), &mut whole());
    drop(task);
    let result = match result {
        Ok(_) => {
            while !job.commit_txn(&mut whole()) {}
            let root = job.accepted_fragment(roots[0].0).unwrap();
            let mut fragments = canonicalize_fragment_tree(job.arena(), root).fragments;
            // The two ways may ask for a box in spaces that differ and mean the same, and one
            // may prove a height that the other does not.
            for fragment in &mut fragments {
                fragment.key = Default::default();
                fragment.proof = Default::default();
            }
            Ok(fragments)
        }
        Err(refusal) => {
            while job.rollback_txn(&mut whole()).is_none() {}
            Err(refusal)
        }
    };
    let taken = std::rc::Rc::new(std::cell::RefCell::new(SimpleTree::default()));
    let slot = taken.clone();
    let written = job.write(move |tree| std::mem::swap(tree, &mut slot.borrow_mut()));
    assert_eq!(written, WriteDisposition::Applied);
    (taken.take(), result)
}
