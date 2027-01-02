use crate::common::*;
use exact_layout::*;
use exact_layout_block::anchor::{AnchorAxis, AnchorSide, AnchorSizes, InsetEdge};

fn absolute() -> BoxStyle {
    BoxStyle {
        position: Position::Absolute,
        ..block()
    }
}

fn percentage(decimal: &str) -> AnchorSide {
    AnchorSide::Percentage(decimal.parse().unwrap())
}

#[test]
fn the_last_available_anchor_follows_tree_order_across_positioned_subtrees() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(
        None,
        BoxStyle {
            position: Position::Relative,
            ..block()
        },
    );
    let early = tree.insert(Some(root), absolute());
    let first = tree.insert(Some(root), sized(12., 25.));
    let inner = tree.insert(Some(first), absolute());
    let relative = tree.insert(
        Some(root),
        BoxStyle {
            position: Position::Relative,
            ..block()
        },
    );
    let nested = tree.insert(
        Some(relative),
        BoxStyle {
            position: Position::Absolute,
            ..sized(19., 16.)
        },
    );
    let late = tree.insert(Some(root), absolute());
    let last = tree.insert(Some(late), sized(36., 24.));
    let end = tree.insert(Some(root), absolute());
    let mut job = session(tree);
    run(&mut job, root, 300, 3);
    let scope = AnchorSizes::from_layout(&job).unwrap();
    let width = |target| {
        scope
            .resolve(target, &[last, first, nested], AnchorAxis::Width)
            .unwrap()
    };
    assert_eq!(width(early), Some(px(19)));
    assert_eq!(width(inner), Some(px(19)));
    assert_eq!(width(late), Some(px(19)));
    assert_eq!(width(end), Some(px(36)));
    assert_eq!(scope.resolve(inner, &[late], AnchorAxis::Width), Ok(None));
}

#[test]
fn logical_anchor_sizes_follow_the_target_and_its_container() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(
        None,
        BoxStyle {
            position: Position::Relative,
            ..block()
        },
    );
    let anchor = tree.insert(
        Some(root),
        BoxStyle {
            padding: [LengthValue::Px(2.); 4],
            ..sized(31., 17.)
        },
    );
    let mut target = absolute();
    target.writing.mode = WritingMode::VerticalRl;
    let child = tree.insert(Some(root), target);
    let mut job = session(tree);
    run(&mut job, root, 250, 5);
    let scope = AnchorSizes::from_layout(&job).unwrap();
    use AnchorAxis::*;
    for (axis, expected) in [
        (Width, 35),
        (Height, 21),
        (Inline, 35),
        (Block, 21),
        (SelfInline, 21),
        (SelfBlock, 35),
    ] {
        assert_eq!(
            scope.resolve(child, &[anchor], axis),
            Ok(Some(px(expected)))
        );
    }
}

#[test]
fn anchor_sizes_keep_subpixel_edges_until_the_caller_reads_them() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(
        None,
        BoxStyle {
            position: Position::Relative,
            ..block()
        },
    );
    let anchor = tree.insert(Some(root), sized(21.015625, 14.));
    let query = tree.insert(Some(root), absolute());
    let mut job = session(tree);
    run(&mut job, root, 200, 1);
    let scope = AnchorSizes::from_layout(&job).unwrap();
    assert_eq!(
        scope.resolve(query, &[anchor], AnchorAxis::Width),
        Ok(Some(px(21) + LayoutUnit::from_raw(1)))
    );
}

#[test]
fn anchor_insets_round_from_the_low_edge_before_measuring_from_either_side() {
    use AnchorSide::Edge;
    use InsetEdge::{Left, Right, Top};
    use LengthValue::{Auto, Px};

    let mut tree = SimpleTree::default();
    let root = tree.insert(None, block());
    let cb = tree.insert(
        Some(root),
        BoxStyle {
            position: Position::Relative,
            writing: Writing {
                direction: Direction::Rtl,
                ..Writing::default()
            },
            border: physical_sides([px(1), px(3), px(2), px(5)]),
            padding: [Px(4.); 4],
            ..sized(100., 40.)
        },
    );
    let anchor = tree.insert(
        Some(cb),
        BoxStyle {
            position: Position::Absolute,
            inset: [Px(0.), Auto, Auto, Px(-2.)],
            ..sized(10.015625, 15.)
        },
    );
    let target = tree.insert(Some(cb), absolute());
    let mut job = session(tree);
    run(&mut job, root, 200, 1);
    let scope = AnchorSizes::from_layout(&job).unwrap();
    let inset = |edge, side| scope.resolve_inset(target, &[anchor], edge, side);
    let center = px(3) + LayoutUnit::from_raw(1);
    assert_eq!(inset(Left, percentage("50")), Ok(Some(center)));
    assert_eq!(inset(Right, percentage("50")), Ok(Some(px(108) - center)));
    assert_eq!(inset(Left, percentage("100")), Ok(Some(px(-2))));
    assert_eq!(
        inset(Left, percentage("150")),
        Ok(Some(px(-2) - LayoutUnit::from_raw(321)))
    );
    assert_eq!(inset(Left, Edge(Left)), Ok(Some(px(-2))));
    assert_eq!(inset(Left, Edge(Top)), Ok(None));
    assert_eq!(inset(Left, percentage("1e50")), Err("anchor percentage"));
}

#[test]
fn hoisted_anchors_follow_the_shifted_container_and_the_query_axes() {
    use InsetEdge::{Left, Top};
    use LengthValue::{Auto, Px};

    let mut tree = SimpleTree::default();
    let root = tree.insert(
        None,
        BoxStyle {
            position: Position::Relative,
            ..block()
        },
    );
    let shifted = tree.insert(
        Some(root),
        BoxStyle {
            position: Position::Relative,
            inset: [Px(3.), Auto, Auto, Px(5.)],
            writing: Writing {
                mode: WritingMode::VerticalRl,
                direction: Direction::Rtl,
            },
            ..sized(160., 200.)
        },
    );
    let wrapper = tree.insert(Some(shifted), sized(30., 20.));
    let anchor = tree.insert(
        Some(wrapper),
        BoxStyle {
            position: Position::Absolute,
            inset: [Px(20.), Auto, Auto, Px(40.)],
            ..sized(80., 100.)
        },
    );
    let inner = tree.insert(Some(shifted), absolute());
    let outer = tree.insert(Some(root), absolute());
    let mut job = session(tree);
    run(&mut job, root, 250, 1);
    let scope = AnchorSizes::from_layout(&job).unwrap();
    let inset = |target, edge| scope.resolve_inset(target, &[anchor], edge, percentage("25"));
    assert_eq!(inset(inner, Left), Ok(Some(px(100))));
    assert_eq!(inset(inner, Top), Ok(Some(px(95))));
    assert_eq!(inset(outer, Left), Ok(Some(px(65))));
    assert_eq!(inset(outer, Top), Ok(Some(px(48))));
}

#[test]
fn anchor_insets_use_the_same_cleared_padding_box_as_absolute_placement() {
    use AnchorSide::Edge;
    use InsetEdge::{Bottom, Left, Right, Top};
    use LengthValue::{Auto, Px};

    for (width, height, right, bottom) in [(100., 40., 56, 15), (20., 10., -14, -14)] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(
            None,
            BoxStyle {
                position: Position::Relative,
                overflow: [Overflow::Scroll; 2],
                border: physical_sides([px(1), px(3), px(2), px(5)]),
                scrollbar_gutter: physical_sides([px(2), px(8), px(1), px(6)]),
                absolute_clearance: physical_sides([px(5), px(7), px(3), px(9)]),
                ..sized(width, height)
            },
        );
        let anchor = tree.insert(
            Some(root),
            BoxStyle {
                position: Position::Absolute,
                inset: [Px(6.), Auto, Auto, Px(4.)],
                ..sized(10., 8.)
            },
        );
        let target = tree.insert(Some(root), absolute());
        let credited = tree.insert(
            Some(root),
            BoxStyle {
                positioned_flags: 1 << Top as usize,
                ..absolute()
            },
        );
        let mut job = session(tree);
        run(&mut job, root, 200, 1);
        let scope = AnchorSizes::from_layout(&job).unwrap();
        assert_eq!(
            scope.resolve_inset(credited, &[anchor], Top, Edge(Top)),
            Err("anchor clearance")
        );
        assert_eq!(
            scope.resolve_inset(credited, &[anchor], Left, Edge(Left)),
            Ok(Some(px(4)))
        );
        for (edge, distance) in [(Top, 6), (Left, 4), (Right, right), (Bottom, bottom)] {
            assert_eq!(
                scope.resolve_inset(target, &[anchor], edge, Edge(edge)),
                Ok(Some(px(distance))),
                "{width} × {height} {edge:?}"
            );
        }
    }
}

#[test]
fn anchor_center_rounds_the_span_to_browser_precision_before_halving() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(
        None,
        BoxStyle {
            position: Position::Relative,
            ..block()
        },
    );
    let mut style = sized(262_144., 10.);
    style.padding[1] = LengthValue::Px(0.015625);
    let anchor = tree.insert(Some(root), style);
    let target = tree.insert(Some(root), absolute());
    let mut job = session(tree);
    run(&mut job, root, 200, 1);
    let scope = AnchorSizes::from_layout(&job).unwrap();
    assert_eq!(
        scope.resolve(target, &[anchor], AnchorAxis::Width),
        Ok(Some(px(262_144) + LayoutUnit::from_raw(1)))
    );
    assert_eq!(
        scope.resolve_inset(target, &[anchor], InsetEdge::Left, AnchorSide::Center),
        Ok(Some(px(131_072)))
    );
}

#[test]
fn anchor_percentages_narrow_only_the_final_inset() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(
        None,
        BoxStyle {
            position: Position::Relative,
            ..block()
        },
    );
    let mut style = sized(20_000_000., 10.);
    style.position = Position::Absolute;
    style.inset[3] = LengthValue::Px(-20_000_000.);
    let anchor = tree.insert(Some(root), style);
    let target = tree.insert(Some(root), absolute());
    let mut job = session(tree);
    run(&mut job, root, 200, 1);
    let scope = AnchorSizes::from_layout(&job).unwrap();
    let inset = |side| scope.resolve_inset(target, &[anchor], InsetEdge::Left, side);
    assert_eq!(inset(percentage("200")), Ok(Some(px(20_000_000))));
    assert_eq!(inset(percentage("300")), Err("anchor distance"));
}

#[test]
fn a_static_containing_block_limits_anchor_lookup_and_supplies_the_inline_axis() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(
        None,
        BoxStyle {
            position: Position::Relative,
            ..block()
        },
    );
    let container = tree.insert(
        Some(root),
        BoxStyle {
            contains_fixed: true,
            writing: Writing {
                mode: WritingMode::VerticalRl,
                ..Writing::default()
            },
            ..sized(100., 150.)
        },
    );
    let inside = tree.insert(Some(container), sized(20., 31.));
    let target = tree.insert(Some(container), absolute());
    let outside = tree.insert(Some(root), sized(80., 63.));
    let mut job = session(tree);
    run(&mut job, root, 250, 5);
    let scope = AnchorSizes::from_layout(&job).unwrap();
    let anchors = [inside, outside];
    assert_eq!(
        scope.resolve(target, &anchors, AnchorAxis::Width),
        Ok(Some(px(20)))
    );
    assert_eq!(
        scope.resolve(target, &anchors, AnchorAxis::Inline),
        Ok(Some(px(31)))
    );
}

#[test]
fn anchor_lookup_requires_a_complete_block_tree() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, block());
    let child = tree.insert(Some(root), sized(20., 10.));
    let mut job = session(tree);
    assert_eq!(
        AnchorSizes::from_layout(&job).err(),
        Some("anchor layout root")
    );
    run(&mut job, child, 100, 2);
    assert_eq!(
        AnchorSizes::from_layout(&job).err(),
        Some("anchor layout root")
    );

    let mut columns = block();
    columns.column_style_mut().count = std::num::NonZeroU16::new(2);
    let mut contained = block();
    contained.size_containment_mut().block = Some(px(12));
    for style in [columns, contained] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, block());
        tree.insert(Some(root), style);
        let mut solvers = registry();
        exact_layout_columns::register_columns(&mut solvers);
        let mut job = LayoutReleases::default().into_job(1, 1, tree, solvers);
        run(&mut job, root, 100, 2);
        assert_eq!(
            AnchorSizes::from_layout(&job).err(),
            Some("anchor block flow")
        );
    }
}

#[test]
fn stale_anchor_fragments_cannot_supply_a_new_width() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(
        None,
        BoxStyle {
            position: Position::Relative,
            ..block()
        },
    );
    let anchor = tree.insert(Some(root), sized(20., 10.));
    let target = tree.insert(Some(root), absolute());
    let mut job = session(tree);
    run(&mut job, root, 100, 2);
    job.begin_txn();
    job.txn_set_style(anchor, sized(36., 10.));
    while !job.commit_txn(&mut Budget::new(64)) {}
    assert!(AnchorSizes::from_layout(&job).is_err());
    run(&mut job, root, 100, 2);
    let scope = AnchorSizes::from_layout(&job).unwrap();
    assert_eq!(
        scope.resolve(target, &[anchor], AnchorAxis::Width),
        Ok(Some(px(36)))
    );
}

#[test]
fn the_winning_anchor_must_share_coordinates_with_the_containing_block() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(
        None,
        BoxStyle {
            position: Position::Relative,
            ..block()
        },
    );
    let early = tree.insert(Some(root), sized(16., 15.));
    let transformed = tree.insert(
        Some(root),
        BoxStyle {
            contains_fixed: true,
            ..sized(50., 50.)
        },
    );
    let nested = tree.insert(Some(transformed), sized(20., 31.));
    let unknown = tree.insert(
        Some(transformed),
        BoxStyle {
            contains_fixed: true,
            ..sized(12., 8.)
        },
    );
    let late = tree.insert(Some(root), sized(45., 23.));
    let target = tree.insert(Some(root), absolute());
    let mut job = session(tree);
    run(&mut job, root, 250, 5);
    let scope = AnchorSizes::from_layout(&job).unwrap();
    for anchor in [transformed, nested] {
        assert_eq!(
            scope.resolve(target, &[early, anchor], AnchorAxis::Width),
            Err("anchor coordinate space")
        );
        assert_eq!(
            scope.resolve(target, &[late, anchor], AnchorAxis::Width),
            Ok(Some(px(45)))
        );
        assert_eq!(
            scope.resolve_inset(target, &[early, anchor], InsetEdge::Top, percentage("0")),
            Err("anchor coordinate space")
        );
    }
    let mapped = scope.with_identity_transforms([transformed]).unwrap();
    let top = |node| mapped.resolve_inset(target, &[node], InsetEdge::Top, percentage("0"));
    assert_eq!(top(nested), Ok(Some(px(15))));
    assert_eq!(top(unknown), Err("anchor coordinate space"));
    assert_eq!(
        mapped.with_identity_transforms([early]).err(),
        Some("anchor transform")
    );
}

#[test]
fn a_partial_layout_cannot_define_an_anchor_scope() {
    struct RootOnly;
    impl SolverFrame for RootOnly {
        fn step(&mut self, ctx: &mut StepContext<'_>, _: &mut Budget) -> FrameStep {
            let root = ctx.arena.insert(Fragment {
                node: ctx.node,
                key: ctx.key.unwrap(),
                ..Default::default()
            });
            FrameStep::Finish(FrameAnswer::Layout(root))
        }
    }

    let mut tree = SimpleTree::default();
    let root = tree.insert(None, block());
    tree.insert(Some(root), sized(24., 13.));
    let solvers = SolverRegistry::new(|_, _| Ok(Box::new(RootOnly)));
    let mut job = LayoutReleases::default().into_job(1, 1, tree, solvers);
    run(&mut job, root, 100, 2);
    assert_eq!(
        AnchorSizes::from_layout(&job).err(),
        Some("missing anchor fragment")
    );
}
