//! The page's environment (LLP 1001 §2): an `env(safe-area-inset-*)` length
//! resolves against the insets the host sets, and a change of the insets
//! lays the tree out again — only the nodes that read them.

use exact_kernel::{
    Dimension, Edge, Env, Kernel, KernelError, LayoutError, MonospaceMeasurer, NodeType, Offer, Op,
    Rect, SegmentVar, StyleId, StyleProps, StyleValue,
};

/// A root padded by the insets (top plain, bottom plus 12) with one child.
fn tree() -> Kernel {
    let mut kernel = Kernel::with_monospace();
    let mut root = StyleProps::default();
    root.set_dynamic(
        StyleId::PaddingTop,
        &StyleValue::Text("env(safe-area-inset-top)".into()),
    )
    .unwrap();
    root.set_dynamic(
        StyleId::PaddingBottom,
        &StyleValue::Text("calc(env(safe-area-inset-bottom) + 12px)".into()),
    )
    .unwrap();
    root.set_dynamic(StyleId::Height, &StyleValue::Percent(100.0))
        .unwrap();
    root.set_dynamic(StyleId::BoxSizing, &StyleValue::Text("border-box".into()))
        .unwrap();
    let mut child = StyleProps::default();
    child
        .set_dynamic(StyleId::Height, &StyleValue::Number(40.0))
        .unwrap();
    let ops = vec![
        Op::CreateView {
            id: 1,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 1,
            patch: Box::new(root),
        },
        Op::CreateView {
            id: 2,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 2,
            patch: Box::new(child),
        },
        Op::SetChildren {
            id: 1,
            children: vec![2],
        },
        Op::AttachRoot { id: 1 },
    ];
    kernel.apply(0, 1, &ops).unwrap();
    kernel
}

fn frame(kernel: &Kernel, id: u32) -> (f32, f32, f32, f32) {
    let f = kernel.node(id).unwrap().frame;
    (f.x, f.y, f.width, f.height)
}

#[test]
fn env_lengths_are_zero_until_the_host_sets_the_insets() {
    let mut kernel = tree();
    assert_eq!(kernel.env(), Env::default());
    assert_eq!(
        kernel.node(1).unwrap().style.padding_top,
        Dimension::Env(Edge::Top, 0.0)
    );
    assert_eq!(
        kernel.node(1).unwrap().style.padding_bottom,
        Dimension::Env(Edge::Bottom, 12.0)
    );
    kernel
        .compute_layout(1, Offer::definite(390.0, 844.0))
        .unwrap();
    assert_eq!(frame(&kernel, 2), (0.0, 0.0, 390.0, 40.0));
}

#[test]
fn setting_the_insets_relayouts_the_nodes_that_read_them() {
    let mut kernel = tree();
    kernel
        .compute_layout(1, Offer::definite(390.0, 844.0))
        .unwrap();
    assert!(kernel.set_env(Env::new(62.0, 0.0, 34.0, 0.0)).unwrap());
    assert_eq!(
        kernel.env(),
        Env {
            viewport_width: 390.0,
            viewport_height: 844.0,
            ..Env::new(62.0, 0.0, 34.0, 0.0)
        }
    );
    let receipt = kernel
        .compute_layout(1, Offer::definite(390.0, 844.0))
        .unwrap();
    assert_eq!(
        frame(&kernel, 2),
        (0.0, 62.0, 390.0, 40.0),
        "the child sits under the top inset"
    );
    assert_eq!(
        receipt.changed.len(),
        1,
        "only the child moved: {receipt:?}"
    );
    // The same insets again: nothing to re-derive.
    assert!(!kernel.set_env(Env::new(62.0, 0.0, 34.0, 0.0)).unwrap());
    // A rotation: new insets, a new layout.
    assert!(kernel.set_env(Env::new(0.0, 62.0, 21.0, 62.0)).unwrap());
    kernel
        .compute_layout(1, Offer::definite(844.0, 390.0))
        .unwrap();
    assert_eq!(frame(&kernel, 2), (0.0, 0.0, 844.0, 40.0));
}

#[test]
fn a_tree_without_env_lengths_has_nothing_to_relayout() {
    let mut kernel = Kernel::with_monospace();
    let mut root = StyleProps::default();
    root.set_dynamic(StyleId::PaddingTop, &StyleValue::Number(8.0))
        .unwrap();
    kernel
        .apply(
            0,
            1,
            &[
                Op::CreateView {
                    id: 1,
                    node_type: NodeType::View,
                },
                Op::SetStyle {
                    id: 1,
                    patch: Box::new(root),
                },
                Op::AttachRoot { id: 1 },
            ],
        )
        .unwrap();
    assert!(!kernel.set_env(Env::new(62.0, 0.0, 34.0, 0.0)).unwrap());
    assert_eq!(kernel.env().top, 62.0, "the environment is kept regardless");
}

#[test]
fn a_non_finite_inset_is_refused_and_the_environment_survives_a_reset() {
    let mut kernel = tree();
    assert_eq!(
        kernel.set_env(Env::new(f32::NAN, 0.0, 0.0, 0.0)),
        Err(KernelError::from(LayoutError::InvalidEnv))
    );
    kernel.set_env(Env::new(62.0, 0.0, 34.0, 0.0)).unwrap();
    kernel.reset();
    assert_eq!(
        kernel.env(),
        Env::new(62.0, 0.0, 34.0, 0.0),
        "the host's, not the tree's"
    );
    // A rehydrated kernel carries it too, and lays out the same.
    let mut kernel = tree();
    kernel.set_env(Env::new(62.0, 0.0, 34.0, 0.0)).unwrap();
    kernel
        .compute_layout(1, Offer::definite(390.0, 844.0))
        .unwrap();
    let mut again = kernel.rehydrate(Box::new(MonospaceMeasurer::default()));
    assert_eq!(again.env(), kernel.env());
    again
        .compute_layout(1, Offer::definite(390.0, 844.0))
        .unwrap();
    assert_eq!(frame(&again, 2), frame(&kernel, 2));
}

#[test]
fn env_lengths_travel_the_wire() {
    use exact_kernel::wire;
    let mut kernel = tree();
    kernel.set_env(Env::new(62.0, 0.0, 34.0, 0.0)).unwrap();
    let bytes = kernel.export(None).unwrap();
    assert!(!bytes.is_empty());
    // The same tree through a frame: the rows decode to the same lengths.
    let mut root = StyleProps::default();
    root.set_dynamic(
        StyleId::MarginLeft,
        &StyleValue::Text("calc(env(safe-area-inset-left) - 2px)".into()),
    )
    .unwrap();
    let ops = vec![
        Op::CreateView {
            id: 7,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 7,
            patch: Box::new(root),
        },
        Op::AttachRoot { id: 7 },
    ];
    let frame = wire::encode(0, 2, &ops);
    let mut other = Kernel::with_monospace();
    other.apply_frame(&frame).unwrap();
    assert_eq!(
        other.node(7).unwrap().style.margin_left,
        Dimension::Env(Edge::Left, -2.0)
    );
}

/// LLP 1078 D3: a root with two panes sized by the segment variables — the
/// detail pane positioned at the second segment's left — and the host's
/// `set_segments`, `set_env`'s twin.
fn segmented_tree() -> Kernel {
    exact_kernel::link_segments();
    let mut kernel = Kernel::with_monospace();
    let mut root = StyleProps::default();
    root.set_dynamic(StyleId::Height, &StyleValue::Percent(100.0))
        .unwrap();
    let mut list = StyleProps::default();
    list.set_dynamic(
        StyleId::Width,
        &StyleValue::Text("env(viewport-segment-width 0 0)".into()),
    )
    .unwrap();
    list.set_dynamic(StyleId::Height, &StyleValue::Number(40.0))
        .unwrap();
    let mut detail = StyleProps::default();
    detail
        .set_dynamic(StyleId::PositionType, &StyleValue::Text("absolute".into()))
        .unwrap();
    detail
        .set_dynamic(
            StyleId::Left,
            &StyleValue::Text("env(viewport-segment-left 1 0)".into()),
        )
        .unwrap();
    detail
        .set_dynamic(
            StyleId::Top,
            &StyleValue::Text("env(viewport-segment-top 1 0)".into()),
        )
        .unwrap();
    detail
        .set_dynamic(
            StyleId::Width,
            &StyleValue::Text("calc(env(viewport-segment-width 1 0) - 10px)".into()),
        )
        .unwrap();
    detail
        .set_dynamic(StyleId::Height, &StyleValue::Number(40.0))
        .unwrap();
    let mut plain = StyleProps::default();
    plain
        .set_dynamic(StyleId::Height, &StyleValue::Number(20.0))
        .unwrap();
    let ops = vec![
        Op::CreateView {
            id: 1,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 1,
            patch: Box::new(root),
        },
        Op::CreateView {
            id: 2,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 2,
            patch: Box::new(list),
        },
        Op::CreateView {
            id: 3,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 3,
            patch: Box::new(detail),
        },
        Op::CreateView {
            id: 4,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 4,
            patch: Box::new(plain),
        },
        Op::SetChildren {
            id: 1,
            children: vec![2, 3, 4],
        },
        Op::AttachRoot { id: 1 },
    ];
    kernel.apply(0, 1, &ops).unwrap();
    kernel
}

/// The Duo at 130°: two 455.5-point columns with a 40-point band between.
fn duo_segments() -> Vec<Rect> {
    vec![
        Rect::new(0.0, 0.0, 455.5, 669.0),
        Rect::new(495.5, 0.0, 455.5, 669.0),
    ]
}

#[test]
fn segment_lengths_take_initial_values_until_the_host_sets_segments() {
    let mut kernel = segmented_tree();
    assert_eq!(kernel.env().cols, 1);
    kernel
        .compute_layout(1, Offer::definite(951.0, 669.0))
        .unwrap();
    // One segment: `width` is auto (a block fills; an empty absolute box
    // shrinks to nothing), `left` and `top` are auto (the static position,
    // after the list), the calc width is auto too.
    assert_eq!(frame(&kernel, 2), (0.0, 0.0, 951.0, 40.0));
    assert_eq!(frame(&kernel, 3), (0.0, 40.0, 0.0, 40.0));
    assert_eq!(frame(&kernel, 4), (0.0, 40.0, 951.0, 20.0));
}

#[test]
fn setting_the_segments_relayouts_the_nodes_that_read_them() {
    let mut kernel = segmented_tree();
    kernel
        .compute_layout(1, Offer::definite(951.0, 669.0))
        .unwrap();
    assert!(kernel.set_segments(2, 1, duo_segments()).unwrap());
    let env = kernel.env();
    assert_eq!((env.cols, env.rows, env.segments.len()), (2, 1, 2));
    let receipt = kernel
        .compute_layout(1, Offer::definite(951.0, 669.0))
        .unwrap();
    assert_eq!(frame(&kernel, 2), (0.0, 0.0, 455.5, 40.0), "the list pane");
    assert_eq!(
        frame(&kernel, 3),
        (495.5, 0.0, 445.5, 40.0),
        "the detail pane, past the band"
    );
    assert_eq!(frame(&kernel, 4), (0.0, 40.0, 951.0, 20.0), "untouched");
    assert_eq!(receipt.changed.len(), 2, "the two panes: {receipt:?}");
    // The same grid again: nothing to re-derive.
    assert!(!kernel.set_segments(2, 1, duo_segments()).unwrap());
    // Flat: one segment, the initial values return.
    assert!(kernel.set_segments(1, 1, vec![]).unwrap());
    kernel
        .compute_layout(1, Offer::definite(951.0, 669.0))
        .unwrap();
    assert_eq!(frame(&kernel, 2), (0.0, 0.0, 951.0, 40.0));
    // The insets are their own call, and leave the grid alone (every
    // `env()` reader is re-derived either way).
    kernel.set_segments(2, 1, duo_segments()).unwrap();
    assert!(kernel.set_env(Env::new(0.0, 84.0, 34.0, 0.0)).unwrap());
    assert_eq!(kernel.env().cols, 2);
    assert_eq!(kernel.env().right, 84.0);
}

#[test]
fn a_malformed_grid_is_refused_and_the_segments_survive_a_reset() {
    let mut kernel = segmented_tree();
    let refused = Err(KernelError::from(LayoutError::InvalidSegments));
    assert_eq!(kernel.set_segments(2, 1, vec![]), refused);
    assert_eq!(kernel.set_segments(0, 1, vec![]), refused);
    assert_eq!(
        kernel.set_segments(1, 1, vec![Rect::new(0.0, 0.0, 1.0, 1.0)]),
        refused
    );
    assert_eq!(
        kernel.set_segments(
            2,
            1,
            vec![
                Rect::new(0.0, 0.0, f32::NAN, 1.0),
                Rect::new(0.0, 0.0, 1.0, 1.0)
            ]
        ),
        refused
    );
    assert_eq!(kernel.env().cols, 1, "nothing applied");
    kernel.set_segments(2, 1, duo_segments()).unwrap();
    kernel.reset();
    assert_eq!(
        kernel.env().segments,
        duo_segments(),
        "the host's, not the tree's"
    );
    let mut kernel = segmented_tree();
    kernel.set_segments(2, 1, duo_segments()).unwrap();
    kernel
        .compute_layout(1, Offer::definite(951.0, 669.0))
        .unwrap();
    let mut again = kernel.rehydrate(Box::new(MonospaceMeasurer::default()));
    assert_eq!(again.env(), kernel.env());
    again
        .compute_layout(1, Offer::definite(951.0, 669.0))
        .unwrap();
    assert_eq!(frame(&again, 3), frame(&kernel, 3));
}

#[test]
fn segment_lengths_travel_the_wire() {
    use exact_kernel::wire;
    exact_kernel::link_segments();
    let mut root = StyleProps::default();
    root.set_dynamic(
        StyleId::MarginLeft,
        &StyleValue::Text("calc(env(viewport-segment-right 0 1) - 2px)".into()),
    )
    .unwrap();
    let ops = vec![
        Op::CreateView {
            id: 7,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 7,
            patch: Box::new(root),
        },
        Op::AttachRoot { id: 7 },
    ];
    let frame = wire::encode(0, 2, &ops);
    let mut other = Kernel::with_monospace();
    other.apply_frame(&frame).unwrap();
    assert_eq!(
        other.node(7).unwrap().style.margin_left,
        Dimension::Segment(SegmentVar::Right, 0, 1, -2.0)
    );
    let bytes = other.export(None).unwrap();
    assert!(!bytes.is_empty());
}

#[test]
fn viewport_lengths_resolve_against_the_window_and_follow_resize() {
    let mut k = Kernel::with_monospace();
    let mut root = StyleProps::default();
    root.set_dynamic(StyleId::Width, &StyleValue::Text("50vw".into()))
        .unwrap();
    root.set_dynamic(StyleId::Height, &StyleValue::Text("25dvh".into()))
        .unwrap();
    root.set_dynamic(StyleId::PaddingTop, &StyleValue::Text("5vmin".into()))
        .unwrap();
    k.apply(
        0,
        1,
        &[
            Op::CreateView {
                id: 1,
                node_type: NodeType::View,
            },
            Op::SetStyle {
                id: 1,
                patch: Box::new(root),
            },
            Op::AttachRoot { id: 1 },
        ],
    )
    .unwrap();
    k.compute_layout(1, Offer::definite(800.0, 600.0)).unwrap();
    assert_eq!(frame(&k, 1), (0.0, 0.0, 400.0, 180.0));
    k.compute_layout(1, Offer::definite(400.0, 800.0)).unwrap();
    assert_eq!(frame(&k, 1), (0.0, 0.0, 200.0, 220.0));
}

#[test]
fn compact_inset_sums_clamp_only_at_the_largest_length() {
    for (inset, offset, expected) in [
        (3e38, 1e38, 33_554_432.0),
        (-3e38, -1e38, -33_554_432.0),
        (3e38, -3e38, 0.0),
        (24.0, -32.0, -8.0),
        (24.0, 12.0, 36.0),
    ] {
        let env = Env::new(inset, 0.0, 0.0, 0.0);
        assert!(env.is_finite());
        // Spell the exact compact f32 value, not a decimal that math retains
        // at f64 precision until the completed calculation is narrowed.
        let offset = f64::from(offset as f32);
        let source = format!("calc(env(safe-area-inset-top) + {offset}px)");
        let d = Dimension::parse_env(&source).unwrap();
        assert_eq!(d.resolve(&env), Dimension::Points(expected), "{source}");
    }
}

#[test]
fn compact_segment_sums_clamp_and_undefined_segments_stay_auto() {
    exact_kernel::link_segments();
    for (width, offset, expected) in [
        (3e38, 1e38, 33_554_432.0),
        (-3e38, -1e38, -33_554_432.0),
        (3e38, -3e38, 0.0),
        (24.0, -32.0, -8.0),
        (24.0, 12.0, 36.0),
    ] {
        let env = Env::default().with_segments(
            2,
            1,
            vec![Rect::new(0.0, 0.0, width, 100.0), Rect::default()],
        );
        assert!(env.is_finite());
        let offset = f64::from(offset as f32);
        let source = format!("calc(env(viewport-segment-width 0 0) + {offset}px)");
        let d = Dimension::parse_env(&source).unwrap();
        assert_eq!(d.resolve(&env), Dimension::Points(expected), "{source}");
        assert_eq!(d.resolve(&Env::default()), Dimension::Auto);
    }
}

#[test]
fn a_compact_env_sum_keeps_positioned_layout_finite() {
    let mut kernel = Kernel::with_monospace();
    let mut child = StyleProps::default();
    for (id, value) in [
        (StyleId::PositionType, "absolute"),
        (StyleId::Left, "calc(env(safe-area-inset-left) + 1e38px)"),
        (StyleId::Top, "calc(env(safe-area-inset-top) - 1e38px)"),
        (StyleId::Width, "10px"),
        (StyleId::Height, "10px"),
    ] {
        child
            .set_dynamic(id, &StyleValue::Text(value.into()))
            .unwrap();
    }
    kernel
        .apply(
            0,
            1,
            &[
                Op::CreateView {
                    id: 1,
                    node_type: NodeType::View,
                },
                Op::CreateView {
                    id: 2,
                    node_type: NodeType::View,
                },
                Op::SetStyle {
                    id: 2,
                    patch: Box::new(child),
                },
                Op::SetChildren {
                    id: 1,
                    children: vec![2],
                },
                Op::AttachRoot { id: 1 },
            ],
        )
        .unwrap();
    kernel.set_env(Env::new(-3e38, 0.0, 0.0, 3e38)).unwrap();
    kernel
        .compute_layout(1, Offer::definite(400.0, 800.0))
        .unwrap();
    // Censored to the largest length, Chrome's 2^25 px, and finite.
    assert_eq!(frame(&kernel, 2), (33_554_432.0, -33_554_432.0, 10.0, 10.0));
}

#[test]
fn compact_segment_edges_preserve_cancellation_before_narrowing() {
    exact_kernel::link_segments();
    for var in ["right", "bottom"] {
        for (origin, size, offset, expected) in [
            // Cancelled before it is narrowed, then censored to the largest
            // length (2^25 px).
            (3e38, 3e38, -3e38, 33_554_432.0),
            (-3e38, -3e38, 3e38, -33_554_432.0),
            (3e38, 3e38, 0.0, 33_554_432.0),
            (-3e38, -3e38, 0.0, -33_554_432.0),
            (20.0, 40.0, -70.0, -10.0),
        ] {
            let env = Env::default().with_segments(
                2,
                1,
                vec![Rect::new(origin, origin, size, size), Rect::default()],
            );
            assert!(env.is_finite());
            let source = format!("calc(env(viewport-segment-{var} 0 0) + {offset}px)");
            let d = Dimension::parse_env(&source).unwrap();
            assert_eq!(d.resolve(&env), Dimension::Points(expected), "{source}");
            assert_eq!(d.resolve(&Env::default()), Dimension::Auto);
        }
    }
}

#[test]
fn an_authored_offset_is_not_rounded_to_the_environment_precision() {
    let env = Env::new(16_777_216., 0., 0., 0.);
    let d = Dimension::parse_env("calc(env(safe-area-inset-top) - 16777217px)").unwrap();
    assert_eq!(d.resolve(&env), Dimension::Points(-1.));
}

/// An escaped space ends no name: `safe-area-inset-left\20` (or `\a0`, a
/// no-break space) is another variable, as CSS tokenizes it, so a
/// declaration that names it fares as one naming any unknown variable does,
/// never reading the inset; a fallback's own `env()` is held to the same.
#[test]
fn an_escaped_space_in_a_name_is_another_variable() {
    exact_kernel::link_segments();
    let accepted = |text: &str| {
        let mut style = StyleProps::default();
        style
            .set_dynamic(StyleId::PaddingLeft, &StyleValue::Text(text.into()))
            .is_ok()
    };
    for space in [r"\20", r"\a0"] {
        for (escaped, unknown) in [
            (
                "env(safe-area-inset-left{}, 30px)",
                "env(safe-area-inset-lefts, 30px)",
            ),
            (
                "max(1px, env(safe-area-inset-left{}, 30px))",
                "max(1px, env(safe-area-inset-lefts, 30px))",
            ),
            (
                "calc(env(-exact-layout-margins-inset-left{}) + 7px)",
                "calc(env(-exact-layout-margins-inset-lefts) + 7px)",
            ),
            (
                "env(viewport-segment-width{} 0 0, 30px)",
                "env(viewport-segment-widths 0 0, 30px)",
            ),
            (
                "env(viewport-segment-width 1 0, env(safe-area-inset-left{}, 30px))",
                "env(viewport-segment-width 1 0, env(safe-area-inset-lefts, 30px))",
            ),
        ] {
            let escaped = escaped.replace("{}", space);
            assert!(!accepted(unknown), "{unknown}");
            assert!(!accepted(&escaped), "{escaped}");
        }
    }
    for known in [
        "env(viewport-segment-width 1 0, env(safe-area-inset-left, 30px))",
        "env(safe-area-inset-left, env(viewport-segment-width +0 0, 30px))",
        "env(viewport-segment-width +1 +0)",
        r"env(safe-\61rea-inset-left, 30px)",
    ] {
        assert!(accepted(known), "{known}");
    }
}

/// LLP 1121 stage 11 (c): under the terminal's space rule a padding that
/// resolves to points (a `calc()` of an `env()` included) lays out in whole
/// cells, rows down; turning the rule on or off after a layout lays every
/// box out again, plain px included.
#[test]
fn the_terminal_space_rule_rounds_resolved_spaces_and_relays_when_it_turns() {
    let mut kernel = tree();
    let mut child = StyleProps::default();
    child
        .set_dynamic(StyleId::MarginTop, &StyleValue::Number(8.0))
        .unwrap();
    child
        .set_dynamic(StyleId::MarginLeft, &StyleValue::Number(12.0))
        .unwrap();
    kernel
        .apply(
            0,
            2,
            &[Op::SetStyle {
                id: 2,
                patch: Box::new(child),
            }],
        )
        .unwrap();
    kernel
        .compute_layout(1, Offer::definite(320.0, 480.0))
        .unwrap();
    // Off: the inset is 0, so the top padding is 0 and the bottom's calc
    // 12 px; the child's own margins 8 down and 12 across.
    assert_eq!(frame(&kernel, 2), (12.0, 8.0, 308.0, 40.0));
    kernel.set_cell_spaces(true);
    kernel
        .compute_layout(1, Offer::definite(320.0, 480.0))
        .unwrap();
    // On: 8 px down is none, 12 px across one column (8); the root's 12 px
    // bottom a row, its content shorter by 4.
    assert_eq!(frame(&kernel, 2), (8.0, 0.0, 312.0, 40.0));
    let root = kernel.node(1).unwrap().key;
    assert_eq!(kernel.resolved_padding(root).map(|p| p.3), Some(16.0));
    kernel.set_cell_spaces(false);
    kernel
        .compute_layout(1, Offer::definite(320.0, 480.0))
        .unwrap();
    assert_eq!(frame(&kernel, 2), (12.0, 8.0, 308.0, 40.0));
    assert_eq!(kernel.resolved_padding(root).map(|p| p.3), Some(12.0));
}

/// LLP 1121 stage 11 (c): a multi-column box's gap is a space across too,
/// whole columns under the terminal's rule (12 px is one, 8).
#[test]
fn a_multicol_gap_is_whole_columns_under_the_terminal_space_rule() {
    let gap_of = |cells: bool| {
        let mut kernel = Kernel::with_monospace();
        kernel.set_cell_spaces(cells);
        let mut root = StyleProps::default();
        for (id, v) in [
            (StyleId::Width, StyleValue::Number(320.0)),
            (StyleId::ColumnCount, StyleValue::Number(2.0)),
            (StyleId::ColumnGap, StyleValue::Number(12.0)),
        ] {
            root.set_dynamic(id, &v).unwrap();
        }
        let mut child = StyleProps::default();
        child
            .set_dynamic(StyleId::Height, &StyleValue::Number(40.0))
            .unwrap();
        let ops = vec![
            Op::CreateView {
                id: 1,
                node_type: NodeType::View,
            },
            Op::SetStyle {
                id: 1,
                patch: Box::new(root),
            },
            Op::CreateView {
                id: 2,
                node_type: NodeType::View,
            },
            Op::SetStyle {
                id: 2,
                patch: Box::new(child),
            },
            Op::SetChildren {
                id: 1,
                children: vec![2],
            },
            Op::AttachRoot { id: 1 },
        ];
        kernel.apply(0, 1, &ops).unwrap();
        kernel
            .compute_layout(1, Offer::definite(320.0, 480.0))
            .unwrap();
        let key = kernel.node(1).unwrap().key;
        kernel.columns(key).map(|c| c.gap)
    };
    assert_eq!(gap_of(false), Some(12.0));
    assert_eq!(gap_of(true), Some(8.0));
}

/// The margins a keyed jump reads (`Kernel::laid_margins`): as layout reads
/// them, whole cells under the terminal's rule, a percentage none.
#[test]
fn laid_margins_are_whole_cells_and_a_percentage_none() {
    let mut kernel = tree();
    let mut child = StyleProps::default();
    for (id, v) in [
        (StyleId::MarginTop, StyleValue::Number(8.0)),
        (StyleId::MarginBottom, StyleValue::Number(14.0)),
        (
            StyleId::MarginLeft,
            StyleValue::Text("calc(10% + 14px)".into()),
        ),
        (StyleId::MarginRight, StyleValue::Number(12.0)),
    ] {
        child.set_dynamic(id, &v).unwrap();
    }
    kernel
        .apply(
            0,
            2,
            &[Op::SetStyle {
                id: 2,
                patch: Box::new(child),
            }],
        )
        .unwrap();
    assert_eq!(kernel.laid_margins(2), Some([8.0, 12.0, 14.0, 0.0]));
    kernel.set_cell_spaces(true);
    assert_eq!(kernel.laid_margins(2), Some([0.0, 8.0, 16.0, 0.0]));
}

mod viewport_translate {
    use super::*;
    use exact_kernel::style::relative::TranslateLength::{self, Points, Viewport};
    use exact_kernel::{motion_node, CommitReceipt, NodeKey, StyleMask, Vec2, ViewportUnit};
    use exact_motion::{Engine, Property, Value};

    fn vw(n: f32) -> [TranslateLength; 2] {
        [Viewport(ViewportUnit::Vw, n), Points(0.0)]
    }

    fn vh(n: f32) -> [TranslateLength; 2] {
        [Points(0.0), Viewport(ViewportUnit::Vh, n)]
    }

    fn v2(x: f32, y: f32) -> Vec2 {
        Vec2 { x, y }
    }

    fn xy(x: f64, y: f64) -> Option<Value> {
        Some(Value::four(x, y, 0.0, 0.0))
    }

    fn view_op(id: u32) -> Op {
        Op::CreateView {
            id,
            node_type: NodeType::View,
        }
    }

    fn style_op(id: u32, patch: StyleProps) -> Op {
        Op::SetStyle {
            id,
            patch: Box::new(patch),
        }
    }

    fn vp_style(row: StyleId, axes: [TranslateLength; 2], transition: bool) -> StyleProps {
        let mut s = StyleProps::default();
        s.set_viewport_translate(row, axes).unwrap();
        if transition {
            let tr = StyleValue::Text("translate 1s linear".into());
            s.set_dynamic(StyleId::Transition, &tr).unwrap();
        }
        s
    }

    fn mount(k: &mut Kernel, styled: Vec<(u32, StyleProps)>) -> Vec<NodeKey> {
        let mut ops = vec![view_op(1)];
        let children: Vec<u32> = styled.iter().map(|(id, _)| *id).collect();
        for (id, patch) in styled {
            ops.push(view_op(id));
            ops.push(style_op(id, patch));
        }
        ops.push(Op::SetChildren {
            id: 1,
            children: children.clone(),
        });
        ops.push(Op::AttachRoot { id: 1 });
        k.apply(0, 1, &ops).unwrap();
        children
            .into_iter()
            .map(|id| k.node(id).unwrap().key)
            .collect()
    }

    fn seed(k: &Kernel, keys: &[NodeKey]) -> Engine {
        let mut engine = Engine::new();
        let mut sync = exact_kernel::MotionSync::default();
        for &key in keys {
            k.motion_sync_node(key, &mut sync);
        }
        sync.apply(&mut engine).unwrap();
        engine
    }

    fn tr(e: &Engine, k: NodeKey) -> Option<Value> {
        e.value(motion_node(k), Property::Translate)
    }

    fn drain(k: &mut Kernel, e: &mut Engine, first_frame: bool) {
        let entries = k.take_restated();
        k.motion_sync_restated(&entries)
            .apply_restated(e, first_frame)
            .unwrap();
    }

    #[test]
    fn restates_only_changed_live_rows_and_survives_slot_reuse() {
        let mut bad = StyleProps::default();
        let bad_cases = [
            (StyleId::Width, vh(50.0)),
            (
                StyleId::Translate,
                [Viewport(ViewportUnit::Cqw, 50.0), Points(0.0)],
            ),
            (StyleId::Translate, [Points(f32::NAN), Points(0.0)]),
        ];
        for (row, axes) in bad_cases {
            assert!(bad.set_viewport_translate(row, axes).is_err());
        }
        bad.set_viewport_translate(StyleId::Translate, [Points(12.0), Points(34.0)])
            .unwrap();
        assert!(bad.relative.is_empty());
        assert_eq!(bad.translate, v2(12.0, 34.0));

        let mut k = Kernel::with_monospace();
        k.set_viewport_basis(400.0, 200.0).unwrap();
        let mut p3 = vp_style(StyleId::Translate, vh(50.0), false);
        p3.set_viewport_translate(StyleId::PressTranslate, vh(10.0))
            .unwrap();
        let mut styled = vec![
            (2, vp_style(StyleId::Translate, vw(50.0), false)),
            (3, p3),
            (4, vp_style(StyleId::PressTranslate, vh(5.0), false)),
        ];
        styled.extend((10..20).map(|id| (id, vp_style(StyleId::Translate, vh(25.0), false))));
        let keys = mount(&mut k, styled);
        let (k3, k4) = (keys[1], keys[2]);
        assert!(k.restated_is_empty());
        assert_eq!(k.node(2).unwrap().style.translate, v2(200.0, 0.0));
        assert_eq!(k.node(3).unwrap().style.translate, v2(0.0, 100.0));
        assert_eq!(k.node(3).unwrap().style.press_translate, v2(0.0, 20.0));

        // Height-only changes restate vh nodes (never vw-only node 2) without owing layout.
        assert!(!k.set_viewport_basis(400.0, 600.0).unwrap());
        let mut reuse = vec![Op::SetChildren {
            id: 1,
            children: vec![2, 3, 4],
        }];
        reuse.extend((10..20).map(|id| Op::DestroyView { id }));
        reuse.push(view_op(30));
        reuse.push(Op::SetChildren {
            id: 1,
            children: vec![2, 3, 4, 30],
        });
        k.apply(1, 2, &reuse).unwrap();
        assert!(!k.set_viewport_basis(400.0, 800.0).unwrap());
        let both = StyleMask::of(StyleId::Translate).union(StyleMask::of(StyleId::PressTranslate));
        let press = StyleMask::of(StyleId::PressTranslate);
        assert_eq!(k.take_restated(), vec![(k3, both), (k4, press)]);
        assert!(k.restated_is_empty());
        assert_eq!(k.motion_sync_restated(&[(k4, press)]).changes.len(), 0);
        assert_eq!(k.node(3).unwrap().style.translate, v2(0.0, 400.0));
        assert_eq!(k.node(3).unwrap().style.press_translate, v2(0.0, 80.0));
        assert_eq!(k.node(4).unwrap().style.press_translate, v2(0.0, 40.0));
        assert!(!k.set_viewport_basis(400.0, 800.0).unwrap());
        assert!(k.restated_is_empty());
    }

    #[test]
    fn basis_resolves_new_nodes_coalesces_commits_and_drives_motion_restates() {
        let mut k = Kernel::with_monospace();
        let mut env = Env::default();
        env.screen = Some((1000.0, 800.0));
        k.set_env(env).unwrap();
        let bad = Err(KernelError::from(LayoutError::InvalidEnv));
        assert_eq!(k.set_viewport_basis(f32::NAN, 400.0), bad);
        assert_eq!(k.set_viewport_basis(-1.0, 400.0), bad);
        k.set_viewport_basis(400.0, 200.0).unwrap();
        assert_eq!(k.env().screen, Some((1000.0, 800.0)));
        k.set_env(Env::default()).unwrap();

        let keys = mount(
            &mut k,
            vec![
                (
                    2,
                    vp_style(StyleId::Translate, [Points(0.0), Points(0.0)], true),
                ),
                (3, vp_style(StyleId::Translate, vh(50.0), true)),
            ],
        );
        let (k2, k3) = (keys[0], keys[1]);
        let mut engine = seed(&k, &keys);

        // Before first frame: first_frame = true settles without transition.
        k.set_viewport_basis(400.0, 400.0).unwrap();
        drain(&mut k, &mut engine, true);
        assert!(engine.quiescent());
        assert_eq!(
            engine.target(motion_node(k3), Property::Translate),
            xy(0.0, 200.0)
        );

        // Start a 1s transition on node 2 (0 -> 50vw = 200px at width 400) and advance to 0.5s.
        let op = style_op(2, vp_style(StyleId::Translate, vw(50.0), false));
        let start = k.apply(1, 2, &[op]).unwrap();
        k.motion_sync(&start).apply(&mut engine).unwrap();
        engine.advance(0.5).unwrap();
        assert_eq!(tr(&engine, k2), xy(100.0, 0.0));
        assert_eq!(engine.settle_time(), Some(1.0));

        // Resize to 800x1000: switch node 2 to 25vw (200px, keeping deadline 1.0s)
        // and mount node 4 directly at 50vh (500px).
        k.set_viewport_basis(800.0, 1000.0).unwrap();
        let commit = [
            style_op(2, vp_style(StyleId::Translate, vw(25.0), false)),
            view_op(4),
            style_op(4, vp_style(StyleId::Translate, vh(50.0), true)),
            Op::SetChildren {
                id: 1,
                children: vec![2, 3, 4],
            },
        ];
        let receipt = k.apply(2, 3, &commit).unwrap();
        let k4 = k.node(4).unwrap().key;
        assert_eq!(k.node(4).unwrap().style.translate, v2(0.0, 500.0));
        assert_eq!(k.node(2).unwrap().style.translate, v2(200.0, 0.0));
        k.coalesce_restated(&receipt, &mut engine, false);
        k.motion_sync(&receipt).apply(&mut engine).unwrap();
        assert_eq!(tr(&engine, k4), xy(0.0, 500.0));
        assert_eq!(engine.settle_time(), Some(1.0));

        let entries = k.take_restated();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, k3);
        k.motion_sync_restated(&entries)
            .apply_restated(&mut engine, false)
            .unwrap();
        engine.advance(1.0).unwrap();
        assert_eq!(tr(&engine, k2), xy(200.0, 0.0));
        assert_eq!(tr(&engine, k3), xy(0.0, 350.0));
        assert_eq!(tr(&engine, k4), xy(0.0, 500.0));

        // Flip-and-restore back to the current target leaves a running transition undisturbed.
        let deadline = engine.settle_time();
        k.set_viewport_basis(800.0, 1200.0).unwrap();
        k.set_viewport_basis(800.0, 1000.0).unwrap();
        drain(&mut k, &mut engine, false);
        assert_eq!(engine.settle_time(), deadline);
    }

    #[test]
    fn creation_restate_before_first_frame_does_not_release_a_spring() {
        let mut k = Kernel::with_monospace();
        k.set_viewport_basis(400.0, 200.0).unwrap();
        let mut style = vp_style(StyleId::Translate, vh(50.0), false);
        for (row, text) in [
            (StyleId::Transition, "translate -exact-spring(300, 30, 1)"),
            (StyleId::TranslateVelocity, "0 800"),
        ] {
            style
                .set_dynamic(row, &StyleValue::Text(text.into()))
                .unwrap();
        }
        let receipt = k.apply(0, 1, &[view_op(1), style_op(1, style)]).unwrap();
        k.set_viewport_basis(400.0, 600.0).unwrap();
        let mut engine = Engine::new();
        k.coalesce_restated(&receipt, &mut engine, true);
        k.motion_sync(&receipt).apply(&mut engine).unwrap();
        engine.advance(0.05).unwrap();
        assert_eq!(tr(&engine, k.node(1).unwrap().key), xy(0.0, 300.0));
        assert!(engine.quiescent());
        assert!(k.restated_is_empty());
    }

    #[test]
    fn a_held_translate_keeps_its_hold_through_a_first_frame_restate() {
        let mut k = Kernel::with_monospace();
        k.set_viewport_basis(400.0, 200.0).unwrap();
        let rows = [2, 3].map(|id| (id, vp_style(StyleId::Translate, vh(10.0), true)));
        let keys = mount(&mut k, rows.to_vec());
        let mut engine = seed(&k, &keys);
        let held: Vec<_> = (keys.iter())
            .map(|key| {
                let start = engine.begin_hold(motion_node(*key), Property::Translate, 0.0, None);
                start.unwrap().unwrap().token
            })
            .collect();
        // Before the first frame, height 200 -> 600: node 2 restated alone, node 3
        // coalesced into a commit that touches it
        k.set_viewport_basis(400.0, 600.0).unwrap();
        let mut opacity = StyleProps::default();
        opacity
            .set_dynamic(StyleId::Opacity, &StyleValue::Number(0.5))
            .unwrap();
        let receipt = k.apply(1, 2, &[style_op(3, opacity)]).unwrap();
        k.coalesce_restated(&receipt, &mut engine, true);
        k.motion_sync(&receipt).apply(&mut engine).unwrap();
        drain(&mut k, &mut engine, true);
        for (key, token) in keys.iter().zip(held) {
            let node = motion_node(*key);
            assert!(engine.has_hold(token));
            assert_eq!(tr(&engine, *key), xy(0.0, 20.0));
            assert_eq!(engine.target(node, Property::Translate), xy(0.0, 60.0));
        }
    }

    #[test]
    fn coalesce_pre_first_frame_overlap_and_renewed_press_translate() {
        let mut k = Kernel::with_monospace();
        k.set_viewport_basis(400.0, 200.0).unwrap();
        let mut p3 = vp_style(StyleId::Translate, vh(50.0), true);
        p3.set_viewport_translate(StyleId::PressTranslate, vh(10.0))
            .unwrap();
        let keys = mount(
            &mut k,
            vec![
                (2, vp_style(StyleId::Translate, vh(50.0), true)),
                (3, p3),
                (4, vp_style(StyleId::PressTranslate, vh(10.0), false)),
                (5, vp_style(StyleId::Translate, vh(50.0), false)),
            ],
        );
        let (k2, k3, k4, k5) = (keys[0], keys[1], keys[2], keys[3]);
        let mut engine = seed(&k, &keys);

        // Before first frame, height 200 -> 600 then an opacity-only commit on node 2
        // seeds 300 px immediately with a quiescent engine.
        k.set_viewport_basis(400.0, 600.0).unwrap();
        let mut opacity = StyleProps::default();
        opacity
            .set_dynamic(StyleId::Opacity, &StyleValue::Number(0.5))
            .unwrap();
        let receipt = k.apply(1, 2, &[style_op(2, opacity)]).unwrap();
        k.coalesce_restated(&receipt, &mut engine, true);
        k.motion_sync(&receipt).apply(&mut engine).unwrap();
        assert_eq!(tr(&engine, k2), xy(0.0, 300.0));
        assert_eq!(
            engine.value(motion_node(k2), Property::Opacity),
            Some(Value::scalar(0.5))
        );
        assert!(engine.quiescent());

        // Renewed-only list nodes clear Translate (dropping k5) while preserving PressTranslate
        // on k3 and k4; created or touched nodes drop PressTranslate too.
        let mut renewed_only = CommitReceipt::default();
        renewed_only.renewed = vec![k3, k4, k5];
        k.coalesce_restated(&renewed_only, &mut engine, true);
        k.motion_sync(&renewed_only).apply(&mut engine).unwrap();
        assert_eq!(tr(&engine, k3), xy(0.0, 300.0));
        assert!(engine.quiescent());
        let press = StyleMask::of(StyleId::PressTranslate);
        assert_eq!(k.node(4).unwrap().style.press_translate, v2(0.0, 60.0));
        assert_eq!(k.take_restated(), vec![(k3, press), (k4, press)]);
        assert!(k.restated_is_empty());

        k.set_viewport_basis(400.0, 800.0).unwrap();
        let mut with_style = CommitReceipt::default();
        with_style.renewed = vec![k3, k4];
        with_style.touched = vec![k3];
        with_style.created = vec![k4];
        k.coalesce_restated(&with_style, &mut engine, false);
        let tr_only = StyleMask::of(StyleId::Translate);
        assert_eq!(k.take_restated(), vec![(k2, tr_only), (k5, tr_only)]);
        assert!(k.restated_is_empty());
    }

    #[test]
    fn set_viewport_basis_touches_only_retained_translates_and_preserves_region() {
        use exact_kernel::{
            ContentRegion, Overflow, PositionType, PropId, PropValue, RegionInputs, TextMetrics,
        };
        use std::rc::Rc;

        let mut k = Kernel::with_monospace();
        let sized = |w: f32, h: f32| {
            let mut s = StyleProps::default();
            s.width = Dimension::Points(w);
            s.height = Dimension::Points(h);
            s.mask.set(StyleId::Width);
            s.mask.set(StyleId::Height);
            s
        };
        let mut owner_style = sized(300.0, 200.0);
        owner_style.position_type = PositionType::Relative;
        owner_style.overflow_x = Overflow::Hidden;
        owner_style.overflow_y = Overflow::Hidden;
        owner_style.mask.set(StyleId::PositionType);
        owner_style.mask.set(StyleId::OverflowX);
        owner_style.mask.set(StyleId::OverflowY);
        let mut pending_style = StyleProps::default();
        pending_style.position_type = PositionType::Absolute;
        pending_style.mask.set(StyleId::PositionType);
        let mut text_style = StyleProps::default();
        text_style
            .set_dynamic(StyleId::FontSize, &StyleValue::Text("10vh".into()))
            .unwrap();
        let mut em_panel = StyleProps::default();
        em_panel
            .set_dynamic(StyleId::FontSize, &StyleValue::Text("10vh".into()))
            .unwrap();
        em_panel
            .set_dynamic(StyleId::Height, &StyleValue::Text("1em".into()))
            .unwrap();
        em_panel
            .set_viewport_translate(StyleId::Translate, vh(50.0))
            .unwrap();
        let ops = vec![
            Op::CreateView {
                id: 1,
                node_type: NodeType::View,
            },
            Op::CreateView {
                id: 2,
                node_type: NodeType::View,
            },
            Op::CreateView {
                id: 3,
                node_type: NodeType::View,
            },
            Op::CreateView {
                id: 4,
                node_type: NodeType::Text,
            },
            Op::CreateView {
                id: 5,
                node_type: NodeType::Text,
            },
            Op::CreateView {
                id: 6,
                node_type: NodeType::View,
            },
            style_op(1, sized(400.0, 200.0)),
            style_op(2, owner_style),
            style_op(3, sized(300.0, 200.0)),
            style_op(4, text_style),
            style_op(5, pending_style),
            style_op(6, em_panel),
            Op::SetProp {
                id: 4,
                prop: PropId::Text,
                value: PropValue::Str("hello region".into()),
            },
            Op::SetProp {
                id: 5,
                prop: PropId::Text,
                value: PropValue::Str("pending".into()),
            },
            Op::SetChildren {
                id: 3,
                children: vec![4],
            },
            Op::SetChildren {
                id: 2,
                children: vec![3, 5],
            },
            Op::SetChildren {
                id: 1,
                children: vec![2, 6],
            },
            Op::AttachRoot { id: 1 },
        ];
        k.apply(1, 1, &ops).unwrap();
        let binding = ContentRegion {
            owner: k.node(2).unwrap().key,
            content: k.node(3).unwrap().key,
            pending: k.node(5).unwrap().key,
        };
        k.set_content_region(Some(binding)).unwrap();
        let inputs = RegionInputs {
            catalog: 1,
            consumer_revision: 0,
        };
        k.compute_region_layout(1, Offer::definite(400.0, 200.0), inputs)
            .unwrap();
        let _ = k.take_restated();
        assert_eq!(k.node(4).unwrap().style.font_size, 20.0);
        assert_eq!(k.node(6).unwrap().style.font_size, 20.0);
        assert_eq!(k.node(6).unwrap().style.height, Dimension::Points(20.0));
        assert_eq!(k.node(6).unwrap().style.translate, v2(0.0, 100.0));
        let first = k.region_text_request().cloned().expect("pending request");
        let rev_before = first.stamp().metric_revision();

        // Speculative basis change touches only retained translate rows;
        // font-size, em height, paragraph metric revision and pending region
        // request all wait for layout.
        assert!(!k.set_viewport_basis(400.0, 600.0).unwrap());
        assert_eq!(k.node(6).unwrap().style.translate, v2(0.0, 300.0));
        assert_eq!(k.node(4).unwrap().style.font_size, 20.0);
        assert_eq!(k.node(6).unwrap().style.font_size, 20.0);
        assert_eq!(k.node(6).unwrap().style.height, Dimension::Points(20.0));
        assert!(!k.set_viewport_basis(400.0, 200.0).unwrap());
        let _ = k.take_restated();
        assert_eq!(k.node(6).unwrap().style.translate, v2(0.0, 100.0));
        assert!(k.region_text_request() == Some(&first));
        assert_eq!(
            k.node(4)
                .unwrap()
                .paragraph_stamp()
                .unwrap()
                .metric_revision(),
            rev_before,
            "refused resize rollback must not bump paragraph metric_revision"
        );
        // The original in-flight answer resolves and publishes in one pass.
        let metrics = TextMetrics {
            width: 80.0,
            height: 20.0,
            first_baseline: Some(16.0),
            pending: false,
        };
        assert!(k.resolve_region_text(&first, metrics, Rc::new(())).unwrap());
        let pub_receipt = k
            .compute_region_layout(1, Offer::definite(400.0, 200.0), inputs)
            .unwrap();
        assert!(pub_receipt.current);
        assert!(k.region_text_request().is_none());

        // Committed basis change updates translate immediately, then layout
        // resolves font-size/em-height and invalidates the region.
        assert!(!k.set_viewport_basis(400.0, 600.0).unwrap());
        assert_eq!(k.node(6).unwrap().style.translate, v2(0.0, 300.0));
        assert_eq!(k.node(6).unwrap().style.height, Dimension::Points(20.0));
        k.compute_region_layout(1, Offer::definite(400.0, 600.0), inputs)
            .unwrap();
        assert_eq!(k.node(4).unwrap().style.font_size, 60.0);
        assert_eq!(k.node(6).unwrap().style.font_size, 60.0);
        assert_eq!(k.node(6).unwrap().style.height, Dimension::Points(60.0));
        assert_eq!(k.node(6).unwrap().style.translate, v2(0.0, 300.0));
        let second = k.region_text_request().cloned().expect("reissued request");
        assert!(second != first);
        assert!(k
            .resolve_region_text(&second, metrics, Rc::new(()))
            .unwrap());
    }

    #[test]
    fn layout_offer_reconciles_stale_early_translate_basis_and_screen_clear() {
        let mut k = Kernel::with_monospace();
        let keys = mount(
            &mut k,
            vec![(2, vp_style(StyleId::Translate, vh(50.0), false))],
        );
        let k2 = keys[0];
        k.compute_layout(1, Offer::definite(400.0, 200.0)).unwrap();
        let _ = k.take_restated();
        assert_eq!(k.node(2).unwrap().style.translate, v2(0.0, 100.0));

        // Early basis moves translate to 300, then layout at the old offer (400x200)
        // clears the early basis and restates translate back to 100.
        k.set_viewport_basis(400.0, 600.0).unwrap();
        let _ = k.take_restated();
        assert_eq!(k.node(2).unwrap().style.translate, v2(0.0, 300.0));
        k.compute_layout(1, Offer::definite(400.0, 200.0)).unwrap();
        assert_eq!(k.node(2).unwrap().style.translate, v2(0.0, 100.0));
        assert_eq!(
            k.take_restated(),
            vec![(k2, StyleMask::of(StyleId::Translate))]
        );

        // Clearing env.screen while an early translate basis is set resolves
        // against that early basis rather than the older layout env.
        let mut env = Env::default();
        env.screen = Some((1000.0, 800.0));
        k.set_env(env).unwrap();
        let _ = k.take_restated();
        assert_eq!(k.node(2).unwrap().style.translate, v2(0.0, 400.0));
        k.set_viewport_basis(400.0, 600.0).unwrap();
        assert!(k.restated_is_empty());
        k.set_env(Env::default()).unwrap();
        assert_eq!(k.node(2).unwrap().style.translate, v2(0.0, 300.0));
        assert_eq!(
            k.take_restated(),
            vec![(k2, StyleMask::of(StyleId::Translate))]
        );
    }
}
