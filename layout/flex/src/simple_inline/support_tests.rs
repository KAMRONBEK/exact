use super::*;

#[test]
fn a_keyword_basis_stretch_size_or_intrinsic_limit_requires_general_sizing() {
    use LengthValue::{Auto, Keyword, Px};
    let stretch = Keyword(SizeKeyword::Stretch);
    let allowed = ALLOW_BLOCK | ALLOW_GRID | ALLOW_LEAF;
    for (min, max, basis) in [
        (Auto, Auto, Auto),
        (stretch, Auto, Auto),
        (Keyword(SizeKeyword::MinContent), Auto, Auto),
        (Auto, stretch, Auto),
        (Auto, Auto, stretch),
        (Auto, Auto, Keyword(SizeKeyword::Content)),
    ] {
        let mut tree = SimpleTree::default();
        let flex = BoxStyle {
            display: Display::Flex,
            size: [Px(100.), Px(40.)],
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
        for node in [root, inner] {
            let arena = FragmentArena::default();
            let simple = if node == root {
                min == Auto && basis == Auto
            } else {
                max == Auto
            };
            // The second time, by the mark of the first.
            for _ in 0..2 {
                let kids = tree.children(node);
                let style = tree.style(node);
                let found =
                    validate_flex_children(&tree, &arena, node, style, 0, kids, allowed, true);
                assert_eq!(found.is_some(), simple, "{min:?} {max:?} {basis:?}");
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
