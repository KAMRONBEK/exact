use super::*;

/// Below the only root, the cache leads to the answers that a walk drops. Only a box without
/// children keeps its own, unless it is the root. The text box in it does not.
#[test]
fn the_cache_and_a_walk_drop_the_same_answers() {
    for depth in 0..3 {
        let left = [false, true].map(|walks| {
            let mut tree = SimpleTree::default();
            let root = tree.insert(None, BoxStyle::default());
            let mut boxes = alloc::vec![root];
            for _ in 0..depth {
                let parent = boxes.last().copied();
                boxes.extend([(); 2].map(|()| tree.insert(parent, BoxStyle::default())));
            }
            let registry = SolverRegistry::new(|_, _| unreachable!("no solver needed"));
            let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
            let arena = job.state.arena.clone();
            let asked = IntrinsicInput::new(HeightKnown::First);
            let keys = boxes.iter().flat_map(|key| [*key, key.anonymous_text()]);
            let keys: Vec<_> = keys.collect();
            for key in &keys {
                let cache = job.state.caches.cache_for(&arena, *key);
                cache.store_intrinsic(Solver::Block, asked, MinMaxSizes::default());
            }
            match walks {
                true => job.drop_answers_below(root, false),
                false => job.drop_cached_answers(root),
            }
            let kept = |key: &NodeKey| {
                let cache = job.state.caches.get(key).unwrap();
                cache.intrinsic(Solver::Block, asked).is_some()
            };
            keys.iter().map(kept).collect::<Vec<_>>()
        });
        assert_eq!(left[0], left[1]);
        let childless = if depth == 0 { 0 } else { depth + 1 };
        assert_eq!(left[0].iter().filter(|kept| **kept).count(), childless);
    }
}
