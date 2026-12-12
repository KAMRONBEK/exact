//! A vertical scroller's pinned depth (LLP 1123 D14, "The pinned depth"): how far up from its
//! reached scrollport's bottom edge qualifying pinned overlays cover the port across its laid-out
//! width, so a focused-editor reveal keeps clear of them without making them scroll insets at rest.
use super::*;
use crate::kernel::{Keyboard, KeyboardPolicy};

type Rows = Vec<(StyleId, &'static str)>;

/// Build an owner root 2 (390 × 844, clearing `band`), with arbitrary extra nodes `(id, node_type,
/// rows)` and parent->child wiring `links`, plus optional docked keyboard `(policy, top)`.
fn scene(
    band: [f32; 4],
    root_rows: &[(StyleId, &'static str)],
    nodes: &[(ViewId, NodeType, Rows)],
    links: &[(ViewId, &[ViewId])],
    keyboard: Option<(KeyboardPolicy, f32)>,
) -> Kernel {
    let mut own = vec![
        (StyleId::SafeAreaIgnore, "none"),
        (StyleId::Display, "flex"),
        (StyleId::FlexDirection, "column"),
        (StyleId::Height, "100%"),
    ];
    own.extend_from_slice(root_rows);
    let mut ops: Vec<Op> = nodes
        .iter()
        .map(|&(id, node_type, _)| Op::CreateView { id, node_type })
        .collect();
    ops.push(style(2, vec![], &own));
    for (id, _, rows) in nodes {
        if !rows.is_empty() {
            ops.push(style(*id, vec![], rows));
        }
    }
    ops.push(children(1, &[2]));
    for &(parent, kids) in links {
        ops.push(children(parent, kids));
    }
    let mut k = owner(390.0, 844.0, ops);
    k.set_owner_band(2, Some(band), &[]).unwrap();
    if let Some((policy, top)) = keyboard {
        k.set_keyboard_policy(Some(policy));
        k.set_owner_keyboard(
            2,
            Some(Keyboard {
                frame: [0.0, top, 390.0, 844.0 - top],
                docked: true,
            }),
        )
        .unwrap();
    }
    lay_out(&mut k);
    k
}

fn depth_of(k: &Kernel, id: ViewId) -> Option<f32> {
    let key = k.node(id)?.key;
    k.scroll_terms(key)?.pinned_depth
}

fn scroller_rows() -> Rows {
    vec![
        (StyleId::FlexGrow, "1"),
        (StyleId::OverflowY, "scroll"),
        (StyleId::SafeAreaReach, "edges"),
        (StyleId::SafeAreaReachEdges, "none"),
    ]
}

fn tall_content() -> Rows {
    vec![(StyleId::Height, "1500"), (StyleId::FlexShrink, "0")]
}

fn bar_rows(pos: &'static str, bottom: &'static str, height: &'static str) -> Rows {
    vec![
        (StyleId::PositionType, pos),
        (StyleId::Left, "0"),
        (StyleId::Right, "0"),
        (StyleId::Bottom, bottom),
        (StyleId::Height, height),
        (StyleId::BackgroundColor, "#222222"),
    ]
}

#[test]
fn horizontal_scroller_is_none_and_uncovered_vertical_scroller_is_zero() {
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (
                5,
                NodeType::View,
                vec![
                    (StyleId::Height, "100"),
                    (StyleId::OverflowX, "scroll"),
                    (StyleId::OverflowY, "hidden"),
                    (StyleId::SafeAreaReach, "edges"),
                    (StyleId::SafeAreaReachEdges, "none"),
                ],
            ),
            (6, NodeType::View, vec![(StyleId::Width, "800")]),
        ],
        &[(2, &[3, 5]), (3, &[4]), (5, &[6])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));
    assert_eq!(depth_of(&k, 5), None);
}

#[test]
fn absolute_and_fixed_bottom_bars_report_their_height() {
    for pos in ["absolute", "fixed"] {
        let k = scene(
            [0.0; 4],
            &[],
            &[
                (3, NodeType::View, scroller_rows()),
                (4, NodeType::View, tall_content()),
                (5, NodeType::View, bar_rows(pos, "0", "56")),
            ],
            &[(2, &[3, 5]), (3, &[4])],
            None,
        );
        assert_eq!(depth_of(&k, 3), Some(56.0), "{pos}");
    }
}

#[test]
fn sticky_stretched_and_d12_bars_do_not_qualify() {
    // Sticky never qualifies; top+bottom stretched overlay never qualifies; D12 bar never qualifies
    let sticky = vec![
        (StyleId::PositionType, "sticky"),
        (StyleId::Bottom, "0"),
        (StyleId::Height, "56"),
        (StyleId::BackgroundColor, "#222222"),
    ];
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, sticky),
        ],
        &[(2, &[3]), (3, &[4, 5])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));

    let mut stretched = bar_rows("absolute", "0", "auto");
    stretched.push((StyleId::Top, "0"));
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, stretched),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));

    // A D12 bar (and its painted child) covers nothing in pinned_depth
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (
                5,
                NodeType::View,
                vec![
                    (StyleId::SafeAreaBar, "bottom"),
                    (StyleId::Height, "56"),
                    (StyleId::BackgroundColor, "#222222"),
                ],
            ),
            (
                6,
                NodeType::View,
                vec![
                    (StyleId::Height, "56"),
                    (StyleId::BackgroundColor, "#333333"),
                ],
            ),
        ],
        &[(2, &[3]), (3, &[4, 5]), (5, &[6])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));
}

#[test]
fn transparent_hidden_zero_opacity_thin_border_and_narrow_fab_cover_nothing() {
    let cases: [(&str, Rows); 5] = [
        (
            "transparent wrapper",
            vec![
                (StyleId::PositionType, "absolute"),
                (StyleId::Left, "0"),
                (StyleId::Right, "0"),
                (StyleId::Bottom, "0"),
                (StyleId::Height, "56"),
            ],
        ),
        (
            "visibility hidden",
            vec![
                (StyleId::PositionType, "absolute"),
                (StyleId::Left, "0"),
                (StyleId::Right, "0"),
                (StyleId::Bottom, "0"),
                (StyleId::Height, "56"),
                (StyleId::BackgroundColor, "#222222"),
                (StyleId::Visibility, "hidden"),
            ],
        ),
        (
            "opacity zero",
            vec![
                (StyleId::PositionType, "absolute"),
                (StyleId::Left, "0"),
                (StyleId::Right, "0"),
                (StyleId::Bottom, "0"),
                (StyleId::Height, "56"),
                (StyleId::BackgroundColor, "#222222"),
                (StyleId::Opacity, "0"),
            ],
        ),
        (
            "thin hairline border on transparent wrapper",
            vec![
                (StyleId::PositionType, "absolute"),
                (StyleId::Left, "0"),
                (StyleId::Right, "0"),
                (StyleId::Bottom, "0"),
                (StyleId::Height, "56"),
                (StyleId::BorderWidthTop, "1"),
                (StyleId::BorderColorTop, "#222222"),
            ],
        ),
        (
            "floating action button narrower than port",
            vec![
                (StyleId::PositionType, "absolute"),
                (StyleId::Right, "16"),
                (StyleId::Bottom, "0"),
                (StyleId::Width, "56"),
                (StyleId::Height, "56"),
                (StyleId::BackgroundColor, "#222222"),
            ],
        ),
    ];
    for (name, rows) in cases {
        let k = scene(
            [0.0; 4],
            &[],
            &[
                (3, NodeType::View, scroller_rows()),
                (4, NodeType::View, tall_content()),
                (5, NodeType::View, rows),
            ],
            &[(2, &[3, 5]), (3, &[4])],
            None,
        );
        assert_eq!(depth_of(&k, 3), Some(0.0), "{name}");
    }
}

#[test]
fn split_and_stacked_bars_combine_while_gaps_break_coverage() {
    // Two side-by-side halves (0..195 and 195..390) combine to cover full 390 width
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (
                5,
                NodeType::View,
                vec![
                    (StyleId::PositionType, "absolute"),
                    (StyleId::Left, "0"),
                    (StyleId::Width, "195"),
                    (StyleId::Bottom, "0"),
                    (StyleId::Height, "56"),
                    (StyleId::BackgroundColor, "#222222"),
                ],
            ),
            (
                6,
                NodeType::View,
                vec![
                    (StyleId::PositionType, "absolute"),
                    (StyleId::Right, "0"),
                    (StyleId::Width, "195"),
                    (StyleId::Bottom, "0"),
                    (StyleId::Height, "56"),
                    (StyleId::BackgroundColor, "#222222"),
                ],
            ),
        ],
        &[(2, &[3, 5, 6]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(56.0));

    // A 10-point horizontal gap breaks full-width coverage
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (
                5,
                NodeType::View,
                vec![
                    (StyleId::PositionType, "absolute"),
                    (StyleId::Left, "0"),
                    (StyleId::Width, "190"),
                    (StyleId::Bottom, "0"),
                    (StyleId::Height, "56"),
                    (StyleId::BackgroundColor, "#222222"),
                ],
            ),
            (
                6,
                NodeType::View,
                vec![
                    (StyleId::PositionType, "absolute"),
                    (StyleId::Right, "0"),
                    (StyleId::Width, "190"),
                    (StyleId::Bottom, "0"),
                    (StyleId::Height, "56"),
                    (StyleId::BackgroundColor, "#222222"),
                ],
            ),
        ],
        &[(2, &[3, 5, 6]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));

    // Two stacked bars (0..40 and 40..70) combine to 70; a vertical gap stops at the lower bar
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, bar_rows("absolute", "0", "40")),
            (6, NodeType::View, bar_rows("absolute", "40", "30")),
        ],
        &[(2, &[3, 5, 6]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(70.0));

    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, bar_rows("absolute", "0", "40")),
            (6, NodeType::View, bar_rows("absolute", "48", "30")),
        ],
        &[(2, &[3, 5, 6]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(40.0));
}

#[test]
fn paint_order_governs_whether_overlay_paints_above_scroller() {
    // Earlier sibling with default z-index paints behind the scroller when scroller is positioned
    let mut scroller = scroller_rows();
    scroller.push((StyleId::PositionType, "relative"));
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (5, NodeType::View, bar_rows("absolute", "0", "56")),
            (3, NodeType::View, scroller.clone()),
            (4, NodeType::View, tall_content()),
        ],
        &[(2, &[5, 3]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));

    // Lifting the earlier sibling with z-index: 1 puts it above the scroller
    let mut lifted = bar_rows("absolute", "0", "56");
    lifted.push((StyleId::ZIndex, "1"));
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (5, NodeType::View, lifted),
            (3, NodeType::View, scroller.clone()),
            (4, NodeType::View, tall_content()),
        ],
        &[(2, &[5, 3]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(56.0));

    // Later sibling with z-index: -1 paints behind the scroller
    let mut behind = bar_rows("absolute", "0", "56");
    behind.push((StyleId::ZIndex, "-1"));
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, behind),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));
}

#[test]
fn reached_port_and_keyboard_inner_edge_measure_from_reached_bottom() {
    // Scroller reaches 34pt into bottom band; bar of 50pt sits on laid-out bottom -> 34 + 50 = 84
    let k = scene(
        [0.0, 0.0, 34.0, 0.0],
        &[],
        &[
            (
                3,
                NodeType::View,
                vec![(StyleId::FlexGrow, "1"), (StyleId::OverflowY, "scroll")],
            ),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, bar_rows("absolute", "0", "50")),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    let key = k.node(3).unwrap().key;
    let terms = k.scroll_terms(key).unwrap();
    assert_eq!(terms.reach[2], 34.0);
    assert_eq!(terms.pinned_depth, Some(84.0));

    // Under resizes-visual with a 300-point docked keyboard, the keyboard's inner edge at y = 544
    // (300 above reached bottom 844) anchors a 48-point bar sitting on top of the keys: 300 + 48
    let k = scene(
        [0.0, 0.0, 34.0, 0.0],
        &[],
        &[
            (
                3,
                NodeType::View,
                vec![(StyleId::FlexGrow, "1"), (StyleId::OverflowY, "scroll")],
            ),
            (4, NodeType::View, tall_content()),
            // Content root bottom is 810, so bottom: 266 places the bar's bottom at 544 (keys' top)
            (5, NodeType::View, bar_rows("absolute", "266", "48")),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        Some((KeyboardPolicy::ResizesVisual, 544.0)),
    );
    let key = k.node(3).unwrap().key;
    let terms = k.scroll_terms(key).unwrap();
    assert_eq!(terms.keyboard[2], 300.0);
    assert_eq!(terms.pinned_depth, Some(348.0));
}

#[test]
fn axis_aligned_transform_maps_and_rotation_counts_for_nothing() {
    // A 60px bar translated down by 10px covers the bottom 50px of the port (clipped at bottom)
    let mut translated = bar_rows("absolute", "0", "60");
    translated.push((StyleId::Translate, "0px 10px"));
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, translated),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(50.0));

    // A rotated bar cannot be represented as a rectangle and counts for nothing
    let mut rotated = bar_rows("absolute", "0", "60");
    rotated.push((StyleId::Rotate, "15deg"));
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, rotated),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));
}

#[test]
fn host_dependent_control_returns_none_alone_but_resolves_inside_painted_bar() {
    // A bare host-dependent Control at bottom leaves coverage ambiguous -> None (unavailable)
    let bare_control = vec![
        (StyleId::PositionType, "absolute"),
        (StyleId::Left, "0"),
        (StyleId::Right, "0"),
        (StyleId::Bottom, "0"),
        (StyleId::Height, "56"),
    ];
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::Control, bare_control),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), None);

    // Inside a visibly painted 56px bar, both visible-only and with-host strips agree -> Some(56)
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, bar_rows("absolute", "0", "56")),
            (6, NodeType::Control, vec![(StyleId::Height, "40")]),
        ],
        &[(2, &[3, 5]), (3, &[4]), (5, &[6])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(56.0));
}

#[test]
fn nested_vertical_scrollers_deduplicate_enclosing_strip_and_keep_inner_strip() {
    // Outer scroller 3 holds a non-scrolling content box 4 (height 844) holding inner scroller 5
    // (height 844) with tall content 6. Bar 7 is pinned to root 2 (fixed against outer 3).
    // Outer 3 claims 56; inner 5's strip is contained in outer 3's strip and stays fixed against 3,
    // so inner 5's pinned_depth is 0 while outer 3's is 56.
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (
                4,
                NodeType::View,
                vec![
                    (StyleId::Display, "flex"),
                    (StyleId::FlexDirection, "column"),
                    (StyleId::Height, "844"),
                    (StyleId::PositionType, "relative"),
                ],
            ),
            (5, NodeType::View, scroller_rows()),
            (6, NodeType::View, tall_content()),
            (7, NodeType::View, bar_rows("absolute", "0", "56")),
        ],
        &[(2, &[3, 7]), (3, &[4]), (4, &[5]), (5, &[6])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(56.0));
    assert_eq!(depth_of(&k, 5), Some(0.0));

    // When bar 8 is pinned inside outer scroller 3's content box 4 (so it moves WITH outer 3),
    // outer 3 does NOT claim it, and inner 5 keeps its 44-point strip.
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (
                4,
                NodeType::View,
                vec![
                    (StyleId::Display, "flex"),
                    (StyleId::FlexDirection, "column"),
                    (StyleId::Height, "844"),
                    (StyleId::PositionType, "relative"),
                ],
            ),
            (5, NodeType::View, scroller_rows()),
            (6, NodeType::View, tall_content()),
            (8, NodeType::View, bar_rows("absolute", "0", "44")),
        ],
        &[(2, &[3]), (3, &[4]), (4, &[5, 8]), (5, &[6])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));
    assert_eq!(depth_of(&k, 5), Some(44.0));
}

#[test]
fn scrollable_enclosing_port_with_uncovered_relative_overlay_is_unavailable() {
    // Outer scroller 3 scrolls (content 1400 > 844). Inner scroller 5 sits at the top of 3 (0..400).
    // Overlay 7 is pinned to root 2 (bottom: 444, height: 50, so y = 350..400) — it covers inner 5's
    // bottom edge at scroll 0, NOT outer 3's bottom edge (844), so outer 3 has no strip containing
    // it; because outer 3's unknown live scroll offset moves 5 relative to 7, inner 5 returns None.
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (
                4,
                NodeType::View,
                vec![
                    (StyleId::Display, "flex"),
                    (StyleId::FlexDirection, "column"),
                    (StyleId::Height, "1400"),
                ],
            ),
            (
                5,
                NodeType::View,
                vec![
                    (StyleId::Height, "400"),
                    (StyleId::FlexShrink, "0"),
                    (StyleId::OverflowY, "scroll"),
                    (StyleId::SafeAreaReach, "edges"),
                    (StyleId::SafeAreaReachEdges, "none"),
                ],
            ),
            (6, NodeType::View, tall_content()),
            (7, NodeType::View, bar_rows("absolute", "444", "50")),
        ],
        &[(2, &[3, 7]), (3, &[4]), (4, &[5]), (5, &[6])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));
    assert_eq!(depth_of(&k, 5), None);
}

#[test]
fn shared_rotated_ancestor_cancels_while_port_only_rotation_returns_zero() {
    // Both scroller 4 and bar 6 sit inside rotated container 3: the shared rotation cancels in 4's
    // coordinates, so the 56-point bottom bar still measures 56.
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (
                3,
                NodeType::View,
                vec![
                    (StyleId::FlexGrow, "1"),
                    (StyleId::Display, "flex"),
                    (StyleId::FlexDirection, "column"),
                    (StyleId::PositionType, "relative"),
                    (StyleId::Rotate, "90deg"),
                ],
            ),
            (4, NodeType::View, scroller_rows()),
            (5, NodeType::View, tall_content()),
            (6, NodeType::View, bar_rows("absolute", "0", "56")),
        ],
        &[(2, &[3]), (3, &[4, 6]), (4, &[5])],
        None,
    );
    assert_eq!(depth_of(&k, 4), Some(56.0));

    // When only scroller 3 is rotated relative to sibling bar 5, the bar's transform into 3's
    // coordinates is not axis-aligned, so it counts for nothing (Some(0.0), not None).
    let mut rotated_scroller = scroller_rows();
    rotated_scroller.push((StyleId::Rotate, "15deg"));
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, rotated_scroller),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, bar_rows("absolute", "0", "56")),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));
}

#[test]
fn rounded_ancestor_clip_rejects_bar_touching_rounded_corners_but_keeps_square_bottom() {
    // Top-only border-radius with overflow: hidden leaves the bottom bar's clip rectangular.
    let k = scene(
        [0.0; 4],
        &[
            (StyleId::OverflowX, "hidden"),
            (StyleId::OverflowY, "hidden"),
            (StyleId::BorderRadiusTopLeft, "16"),
            (StyleId::BorderRadiusTopRight, "16"),
        ],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, bar_rows("absolute", "0", "56")),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(56.0));

    // Rounded bottom corners cut the bottom bar's clip into arcs: non-rectangular, counts for 0.
    let k = scene(
        [0.0; 4],
        &[
            (StyleId::OverflowX, "hidden"),
            (StyleId::OverflowY, "hidden"),
            (StyleId::BorderRadiusBottomLeft, "16"),
            (StyleId::BorderRadiusBottomRight, "16"),
        ],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, bar_rows("absolute", "0", "56")),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));
}

#[test]
fn background_clip_content_box_with_padding_does_not_cover_border_box_edges() {
    let mut clipped_bar = bar_rows("absolute", "0", "56");
    clipped_bar.extend([
        (StyleId::PaddingLeft, "8"),
        (StyleId::PaddingRight, "8"),
        (StyleId::PaddingBottom, "8"),
        (StyleId::BackgroundClip, "content-box"),
    ]);
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, clipped_bar),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));
}

#[test]
fn fixed_overlay_outside_owners_is_unavailable_when_document_scrolls_and_resolved_when_still() {
    let run = |doc_height: &'static str| {
        let mut k = Kernel::with_monospace();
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
                node_type: NodeType::View,
            },
            style(
                1,
                vec![],
                &[
                    (StyleId::Display, "flex"),
                    (StyleId::FlexDirection, "column"),
                    (StyleId::Width, "390"),
                ],
            ),
            style(
                2,
                vec![],
                &[
                    (StyleId::Width, "390"),
                    (StyleId::Height, doc_height),
                    (StyleId::FlexShrink, "0"),
                    (StyleId::OverflowY, "scroll"),
                    (StyleId::SafeAreaReach, "edges"),
                    (StyleId::SafeAreaReachEdges, "none"),
                ],
            ),
            style(3, vec![], &tall_content()),
            style(4, vec![], &bar_rows("fixed", "0", "60")),
            children(1, &[2, 4]),
            children(2, &[3]),
            Op::AttachRoot { id: 1 },
        ];
        k.apply(0, 1, &ops).unwrap();
        lay_out(&mut k);
        depth_of(&k, 2)
    };
    assert_eq!(run("844"), Some(60.0));
    assert_eq!(run("1600"), None);
}

#[path = "pinned_depth_edge_tests.rs"]
mod edge;
