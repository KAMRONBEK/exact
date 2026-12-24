use super::*;

#[test]
fn a_keyword_basis_stretch_size_or_intrinsic_limit_requires_general_sizing() {
    use LengthValue::{Auto, Keyword, Px};
    let stretch = Keyword(SizeKeyword::Stretch);
    let allowed = ALLOW_BLOCK | ALLOW_GRID | ALLOW_LEAF;
    for (width, min, max, basis, simple) in [
        (Px(100.), Auto, Auto, Auto, true),
        (stretch, Auto, Auto, Auto, false),
        (Px(100.), stretch, Auto, Auto, false),
        (
            Px(100.),
            Keyword(SizeKeyword::MinContent),
            Auto,
            Auto,
            false,
        ),
        (Px(100.), Auto, stretch, Auto, false),
        (Px(100.), Auto, Auto, stretch, false),
        (Px(100.), Auto, Auto, Keyword(SizeKeyword::Content), false),
    ] {
        let mut tree = SimpleTree::default();
        let flex = BoxStyle {
            display: Display::Flex,
            size: [width, Px(40.)],
            ..Default::default()
        };
        let root = tree.insert(None, flex.clone());
        let inner = tree.insert(
            Some(root),
            BoxStyle {
                size: [Px(40.), Px(20.)],
                min_size: [Auto, min],
                flex_basis: basis,
                ..flex
            },
        );
        tree.insert(
            Some(inner),
            BoxStyle {
                display: Display::Block,
                size: [Px(30.), Px(10.)],
                max_size: [max, Auto],
                ..Default::default()
            },
        );
        let arena = FragmentArena::default();
        let generation = tree.natural_gen().unwrap();
        let result = can_simple_flex_subtree(&tree, &arena, root, 32, allowed, None);
        assert_eq!(
            matches!(result, SubtreeCheck::Yes(_)),
            simple,
            "{width:?} {min:?} {max:?} {basis:?}"
        );
        assert_eq!(
            arena.natural_flag(root, generation, SIMPLE_FLEX_SLOT),
            Some(simple)
        );
        for node in [root, inner] {
            let arena = FragmentArena::default();
            let validate = |validated| {
                validate_flex_children(
                    &tree,
                    &arena,
                    node,
                    tree.style(node),
                    0,
                    tree.children(node),
                    None,
                    32,
                    allowed,
                    validated,
                    false,
                )
                .is_some()
            };
            let eligible = if node == root {
                min == Auto && basis == Auto
            } else {
                max == Auto
            };
            assert_eq!(validate(true), eligible);
            if width != stretch {
                let simple = if node == root { simple } else { max == Auto };
                assert_eq!(validate(false), simple);
                let kept = arena.natural_flag(node, generation, SIMPLE_FLEX_SLOT);
                assert_eq!(kept, Some(simple));
            }
        }
    }
}

#[test]
fn simple_flex_limits_match_the_general_solver_with_an_indefinite_height() {
    use LengthValue::{Calc, Percent, Px};
    let mut calc = CalcTable::default();
    let limit = Calc(calc.insert(CalcExpression {
        px: 13.,
        percent: "10".parse().unwrap(),
        ..Default::default()
    }));
    for box_sizing in [BoxSizing::ContentBox, BoxSizing::BorderBox] {
        let style = BoxStyle {
            display: Display::Flex,
            box_sizing,
            size: [Percent(0.5), LengthValue::Auto],
            min_size: [limit, limit],
            max_size: [Px(74.), Percent(0.75)],
            padding: [Px(2.), Percent(0.05), Px(4.), Px(1.)],
            ..Default::default()
        };
        for ignore_own_bounds in [[false, false], [false, true], [true, false]] {
            let space = ConstraintSpace {
                percent_basis: [Some(U::from_raw(100 * U::SCALE)), None],
                ignore_own_bounds,
                ..Default::default()
            };
            let mut simple = SimpleBox::default();
            simple.resolve_container(&style, &space, &calc).unwrap();
            let fresh = Container::new(&style, &space, &calc).unwrap().metrics;
            assert_eq!(simple.padding, side_array(fresh.padding));
            assert_eq!(simple.edges, fresh.edges);
            assert_eq!(simple.size, fresh.size);
            assert_eq!(simple.min, fresh.min);
            assert_eq!(simple.max, fresh.max);
        }
    }
}

/// An unchanged box is taken as its earlier layout shows it, and a changed one is looked into,
/// though it has an earlier layout too. The mark this leaves says nothing of the boxes further
/// down, so only a check with an earlier layout ends at it.
#[test]
fn a_check_goes_into_the_changed_boxes_below() {
    let flex = BoxStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        ..Default::default()
    };
    for (unfit, marked) in [(false, false), (true, false), (true, true)] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, flex.clone());
        let list = tree.insert(Some(root), flex.clone());
        let [(beside, _), (outer, inner)] = [0; 2].map(|_| {
            let outer = tree.insert(Some(list), flex.clone());
            let inner = tree.insert(Some(outer), flex.clone());
            tree.insert(Some(inner), flex.clone());
            (outer, inner)
        });
        let mut registry = SolverRegistry::new(exact_layout_block::block_factory);
        crate::register_flex(&mut registry);
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
        job.begin_txn();
        let slices = LayoutCheckpoints::default();
        let roots = [(root, ConstraintSpace::default(), Solver::Flex)];
        let mut task = job.txn_revalidate_roots(&roots, &slices);
        slices
            .run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX))
            .unwrap();
        drop(task);
        while !job.commit_txn(&mut Budget::new(u32::MAX)) {}

        job.begin_txn();
        let placed = job.accepted_fragment(root).unwrap();
        let (prev, _) = job.arena().prev_child_at(placed, 0, list).unwrap();
        let padding = [LengthValue::Px(1.); 4];
        job.txn_set_style(
            outer,
            BoxStyle {
                padding,
                ..flex.clone()
            },
        );
        job.txn_set_style(
            inner,
            BoxStyle {
                padding,
                aspect_ratio: unfit.then(|| AspectRatio::new(1., 1.)),
                ..flex.clone()
            },
        );
        let (tree, arena) = (job.tree(), job.arena());
        let gen = tree.natural_gen().unwrap();
        if marked {
            arena.set_natural_flag(list, gen, SIMPLE_CHILDREN_SLOT, true);
        }
        let check = |prev| can_simple_flex_subtree(tree, arena, list, 32, ALLOW_BLOCK, prev);
        let looked = || [beside, outer].map(|node| arena.natural_flag(node, gen, SIMPLE_FLEX_SLOT));
        let passes = !unfit || marked;
        assert_eq!(check(Some(prev)) != SubtreeCheck::No, passes);
        assert_eq!(looked(), [None, (!marked).then_some(!unfit)]);
        assert_eq!(check(None) != SubtreeCheck::No, !unfit);
        if !unfit {
            assert_eq!(looked(), [Some(true); 2]);
        }
    }
}
