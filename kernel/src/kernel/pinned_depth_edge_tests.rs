//! Edge-case and regression tests for D14 pinned depth (LLP 1123 D14).
use super::*;

#[test]
fn d12_bar_absolute_child_zero_opacity_ancestor_and_static_clip_path_cover_nothing() {
    // Absolute child inside a D12 bottom bar is excluded with the bar.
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
                    (StyleId::PositionType, "relative"),
                    (StyleId::Height, "56"),
                ],
            ),
            (6, NodeType::View, bar_rows("absolute", "0", "56")),
        ],
        &[(2, &[3]), (3, &[4, 5]), (5, &[6])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));

    // Ancestor with opacity: 0 hides its absolute bottom bar descendant.
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, vec![(StyleId::Opacity, "0")]),
            (6, NodeType::View, bar_rows("absolute", "0", "56")),
        ],
        &[(2, &[3, 5]), (3, &[4]), (5, &[6])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));

    // Static ancestor with clip-path applies a non-rectangular clip to an absolute child.
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (
                5,
                NodeType::View,
                vec![(StyleId::ClipPath, "circle(50% at 50% 50%)")],
            ),
            (6, NodeType::View, bar_rows("absolute", "0", "56")),
        ],
        &[(2, &[3, 5]), (3, &[4]), (5, &[6])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));
}

#[test]
fn scroll_attachment_excludes_fixed_cb_scroller_static_scroller_and_sticky_descendants() {
    // A `fixed` child inside a scroller that establishes a fixed CB (`translate`) scrolls with it.
    let mut fixed_cb_scroller = scroller_rows();
    fixed_cb_scroller.push((StyleId::Translate, "0px 0px"));
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, fixed_cb_scroller),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, bar_rows("fixed", "0", "56")),
        ],
        &[(2, &[3]), (3, &[4, 5])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));

    // An `absolute` child inside a `position: static` scroller scrolls with that scroller on hosts.
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, bar_rows("absolute", "0", "56")),
        ],
        &[(2, &[3]), (3, &[4, 5])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));

    // A `position: sticky` painted descendant inside a transparent overlay moves differently from
    // the overlay under a scrollable enclosing port, so it does not contribute to coverage.
    let mut transparent_ov = bar_rows("absolute", "0", "56");
    transparent_ov.retain(|(id, _)| *id != StyleId::BackgroundColor);
    let sticky_fill = vec![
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
            (
                4,
                NodeType::View,
                vec![
                    (StyleId::Display, "flex"),
                    (StyleId::FlexDirection, "column"),
                    (StyleId::Height, "1400"),
                    (StyleId::PositionType, "relative"),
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
            (7, NodeType::View, transparent_ov),
            (8, NodeType::View, sticky_fill),
        ],
        &[(2, &[3]), (3, &[4]), (4, &[5, 7]), (5, &[6]), (7, &[8])],
        None,
    );
    assert_eq!(depth_of(&k, 5), Some(0.0));
}

#[test]
fn reached_enclosing_scroller_downward_bar_horizontal_bounds_and_narrow_fab() {
    // Reached iPhone enclosing scroller (34pt bottom band, 810 -> 844) with a fixed 84pt bottom
    // bar spanning y = 760..844 (`bottom: -34` from root's 810 content bottom): outer claims 84pt
    // and nested scroller deduplicates cleanly to 0 (not None).
    let k = scene(
        [0.0, 0.0, 34.0, 0.0],
        &[],
        &[
            (
                3,
                NodeType::View,
                vec![(StyleId::FlexGrow, "1"), (StyleId::OverflowY, "scroll")],
            ),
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
                    (StyleId::Height, "810"),
                    (StyleId::FlexShrink, "0"),
                    (StyleId::OverflowY, "scroll"),
                    (StyleId::SafeAreaReach, "edges"),
                    (StyleId::SafeAreaReachEdges, "none"),
                ],
            ),
            (6, NodeType::View, tall_content()),
            (7, NodeType::View, bar_rows("fixed", "-34", "84")),
        ],
        &[(2, &[3, 7]), (3, &[4]), (4, &[5]), (5, &[6])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(84.0));
    assert_eq!(depth_of(&k, 5), Some(0.0));

    // A bar extending 10pt below the enclosing scroller's bottom still stays contained inside its
    // scrollport strip (clipped to the scrollport), so nested scroller resolves to 0 (not None).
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
                    (StyleId::Height, "844"),
                    (StyleId::FlexShrink, "0"),
                    (StyleId::OverflowY, "scroll"),
                    (StyleId::SafeAreaReach, "edges"),
                    (StyleId::SafeAreaReachEdges, "none"),
                ],
            ),
            (6, NodeType::View, tall_content()),
            (7, NodeType::View, bar_rows("absolute", "-10", "66")),
        ],
        &[(2, &[3, 7]), (3, &[4]), (4, &[5]), (5, &[6])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(56.0));
    assert_eq!(depth_of(&k, 5), Some(0.0));

    // Horizontally offset nested scroller past outer's laid-out width (x = 400..790 vs 0..390):
    // outer's strip at x = 0..390 must not deduplicate a bar covering the off-screen inner port.
    let mut wide_outer = scroller_rows();
    wide_outer.push((StyleId::OverflowX, "scroll"));
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, wide_outer),
            (
                4,
                NodeType::View,
                vec![
                    (StyleId::Display, "flex"),
                    (StyleId::FlexDirection, "row"),
                    (StyleId::Width, "800"),
                    (StyleId::Height, "844"),
                    (StyleId::PositionType, "relative"),
                ],
            ),
            (
                9,
                NodeType::View,
                vec![(StyleId::Width, "400"), (StyleId::FlexShrink, "0")],
            ),
            (
                5,
                NodeType::View,
                vec![
                    (StyleId::Width, "390"),
                    (StyleId::Height, "844"),
                    (StyleId::FlexShrink, "0"),
                    (StyleId::OverflowY, "scroll"),
                    (StyleId::SafeAreaReach, "edges"),
                    (StyleId::SafeAreaReachEdges, "none"),
                ],
            ),
            (6, NodeType::View, tall_content()),
            (7, NodeType::View, bar_rows("absolute", "0", "56")),
            (
                8,
                NodeType::View,
                vec![
                    (StyleId::PositionType, "absolute"),
                    (StyleId::Left, "400"),
                    (StyleId::Width, "390"),
                    (StyleId::Bottom, "0"),
                    (StyleId::Height, "44"),
                    (StyleId::BackgroundColor, "#222222"),
                ],
            ),
        ],
        &[(2, &[3, 7]), (3, &[4]), (4, &[9, 5, 8]), (5, &[6])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(56.0));
    // Outer's strip at x = 0..390 covers root bar 7 while inner 5 at x = 400..790 keeps its own
    // inner bar 8 (not clipped away by outer's scroll-0 viewport and not falsely deduplicated).
    assert_eq!(depth_of(&k, 5), Some(44.0));

    // Below-the-fold nested scroller (y = 1000..1400 inside 844-tall outer scroller) keeps its
    // own inner pinned bar (not clipped away by outer's scroll-0 viewport).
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
                    (StyleId::PositionType, "relative"),
                ],
            ),
            (
                9,
                NodeType::View,
                vec![(StyleId::Height, "1000"), (StyleId::FlexShrink, "0")],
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
            (8, NodeType::View, bar_rows("absolute", "0", "44")),
        ],
        &[(2, &[3]), (3, &[4]), (4, &[9, 5, 8]), (5, &[6])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));
    assert_eq!(depth_of(&k, 5), Some(44.0));

    // A narrow 56x56 root FAB never forces a nested scroller unavailable, and an inner narrow FAB
    // does not prevent deduplicating a full-width outer bar.
    let fab = vec![
        (StyleId::PositionType, "absolute"),
        (StyleId::Right, "16"),
        (StyleId::Bottom, "16"),
        (StyleId::Width, "56"),
        (StyleId::Height, "56"),
        (StyleId::BackgroundColor, "#222222"),
    ];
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
                    (StyleId::PositionType, "relative"),
                ],
            ),
            (
                5,
                NodeType::View,
                vec![
                    (StyleId::Height, "844"),
                    (StyleId::FlexShrink, "0"),
                    (StyleId::OverflowY, "scroll"),
                    (StyleId::SafeAreaReach, "edges"),
                    (StyleId::SafeAreaReachEdges, "none"),
                ],
            ),
            (6, NodeType::View, tall_content()),
            (7, NodeType::View, fab.clone()),
        ],
        &[(2, &[3, 7]), (3, &[4]), (4, &[5]), (5, &[6])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));
    assert_eq!(depth_of(&k, 5), Some(0.0));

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
            (8, NodeType::View, fab),
        ],
        &[(2, &[3, 7]), (3, &[4]), (4, &[5, 8]), (5, &[6])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(56.0));
    assert_eq!(depth_of(&k, 5), Some(0.0));
}

#[test]
fn stacked_inner_bar_and_host_dependent_inner_control_report_unavailable_while_scrolling_root_resolves(
) {
    // Scrollable outer scroller with a root bottom bar plus a detached inner bar moving with the
    // outer scroller: scrolling outer stacks inner onto outer above outer's strip -> unavailable.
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
                    (StyleId::PositionType, "relative"),
                ],
            ),
            (
                9,
                NodeType::View,
                vec![(StyleId::Height, "500"), (StyleId::FlexShrink, "0")],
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
            (7, NodeType::View, bar_rows("absolute", "0", "56")),
            // Positioned inside content 4 at y = 800..844 (56px above inner 5's bottom at 900).
            (8, NodeType::View, bar_rows("absolute", "556", "44")),
        ],
        &[(2, &[3, 7]), (3, &[4]), (4, &[9, 5, 8]), (5, &[6])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(56.0));
    assert_eq!(depth_of(&k, 5), None);

    // Non-scrolling outer scroller with a Visible outer bar and a matching HostDependent inner
    // Control moving with outer: deduplication depends on host paint -> unavailable.
    let inner_ctrl = vec![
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
            (8, NodeType::Control, inner_ctrl),
        ],
        &[(2, &[3, 7]), (3, &[4]), (4, &[5, 8]), (5, &[6])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(56.0));
    assert_eq!(depth_of(&k, 5), None);

    // Outside owners, when the document root itself scrolls (so the page viewport does not scroll),
    // a fixed bottom bar resolves to its height instead of returning None.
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
        style(
            1,
            vec![],
            &[
                (StyleId::Width, "390"),
                (StyleId::Height, "844"),
                (StyleId::OverflowY, "scroll"),
                (StyleId::SafeAreaReach, "edges"),
                (StyleId::SafeAreaReachEdges, "none"),
            ],
        ),
        style(2, vec![], &tall_content()),
        style(3, vec![], &bar_rows("fixed", "0", "60")),
        children(1, &[2, 3]),
        Op::AttachRoot { id: 1 },
    ];
    k.apply(0, 1, &ops).unwrap();
    lay_out(&mut k);
    assert_eq!(depth_of(&k, 1), Some(60.0));
}

#[test]
fn own_paint_handles_backdrop_dashed_border_image_canvas_platform_color_and_inset_host_box() {
    crate::style::link_backdrop_filter();
    // Frosted backdrop-filter bar with transparent background counts as visible.
    let backdrop_bar = vec![
        (StyleId::PositionType, "absolute"),
        (StyleId::Left, "0"),
        (StyleId::Right, "0"),
        (StyleId::Bottom, "0"),
        (StyleId::Height, "56"),
        (StyleId::BackdropFilter, "blur(20px)"),
    ];
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, backdrop_bar),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(56.0));

    // A full-height dashed border leaves transparent gaps -> 0.
    let dashed = vec![
        (StyleId::PositionType, "absolute"),
        (StyleId::Left, "0"),
        (StyleId::Right, "0"),
        (StyleId::Bottom, "0"),
        (StyleId::Height, "56"),
        (StyleId::BorderWidthTop, "56"),
        (StyleId::BorderStyleTop, "dashed"),
        (StyleId::BorderColorTop, "#222222"),
    ];
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, dashed),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));

    // Bare Image without ImageSource covers nothing; Canvas is host-dependent (None).
    let bare_box = vec![
        (StyleId::PositionType, "absolute"),
        (StyleId::Left, "0"),
        (StyleId::Right, "0"),
        (StyleId::Bottom, "0"),
        (StyleId::Width, "390"),
        (StyleId::Height, "56"),
    ];
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::Image, bare_box.clone()),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));

    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::Canvas, bare_box),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), None);

    // Control with padding + content-box visible background still has a host-dependent outer ring.
    let mut inset_ctrl = bar_rows("absolute", "0", "56");
    inset_ctrl.extend([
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
            (5, NodeType::Control, inset_ctrl),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), None);

    // Platform color naming a native color (such as clearColor) is host-dependent -> None.
    let plat_lit = "-exact-platform-color(ios clearColor, #222222)";
    crate::style::roles::intern_literals(plat_lit);
    let mut plat_bar = bar_rows("absolute", "0", "56");
    plat_bar.retain(|(id, _)| *id != StyleId::BackgroundColor);
    plat_bar.push((StyleId::BackgroundColor, plat_lit));
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, plat_bar),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), None);
}

#[test]
fn bordered_keyboard_anchor_rotations_toolbar_lift_fractional_seam_centered_round_and_dense() {
    // Scroller with 10px bottom border + 300pt keyboard (top = 544) + 48pt bar on y = 496..544.
    let mut bordered = scroller_rows();
    bordered.extend([
        (StyleId::BorderWidthBottom, "10"),
        (StyleId::BorderStyleBottom, "solid"),
        (StyleId::BorderColorBottom, "#444444"),
    ]);
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, bordered),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, bar_rows("absolute", "300", "48")),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        Some((KeyboardPolicy::ResizesVisual, 544.0)),
    );
    assert_eq!(depth_of(&k, 3), Some(348.0));

    // 180deg rotation and cancelling rotate + transform stay axis-aligned; 3D rotate counts for 0.
    let mut r180 = bar_rows("absolute", "0", "56");
    r180.push((StyleId::Rotate, "180deg"));
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, r180),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(56.0));

    let mut r_cancel = bar_rows("absolute", "0", "56");
    r_cancel.push((StyleId::Rotate, "15deg"));
    r_cancel.push((StyleId::Transform, "rotate(-15deg)"));
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, r_cancel),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(56.0));

    let mut r3d = bar_rows("absolute", "0", "56");
    r3d.push((StyleId::RotateAxis, "x"));
    r3d.push((StyleId::Rotate, "180deg"));
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, r3d),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));

    // Lifted keyboard toolbar under `overlays-content`: at rest it covers bottom 48pt; when the
    // owner holds the editor it lifts up off the bottom edge by 300pt so pinned depth drops to 0.
    let mut k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, bar_rows("absolute", "0", "48")),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        Some((KeyboardPolicy::OverlaysContent, 544.0)),
    );
    k.apply(
        0,
        9,
        &[Op::SetProp {
            id: 5,
            prop: crate::PropId::ToolbarPlacement,
            value: "keyboard".into(),
        }],
    )
    .unwrap();
    lay_out(&mut k);
    assert_eq!(depth_of(&k, 3), Some(48.0));
    k.set_owner_holds_editor(2, true).unwrap();
    assert_eq!(depth_of(&k, 3), Some(0.0));

    // Fractional 0.15pt gap at bottom edge bridges within D9 tolerance at 3x (tol = 0.1667pt),
    // while a 1pt gap breaks coverage.
    let mut k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, bar_rows("absolute", "0.15", "56")),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    k.set_display_scale(3.0).unwrap();
    lay_out(&mut k);
    let d = depth_of(&k, 3).unwrap();
    assert!((d - 56.15).abs() < 0.05, "expected ~56.15, got {d}");

    let mut k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, bar_rows("absolute", "1", "56")),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    k.set_display_scale(3.0).unwrap();
    lay_out(&mut k);
    assert_eq!(depth_of(&k, 3), Some(0.0));

    // Rounded 390pt container with a centered 200pt scroller (x = 95..295): the full-width bar
    // does not enter the container's 16pt rounded corners over the scroller's horizontal span.
    let mut centered_scroller = scroller_rows();
    centered_scroller.extend([(StyleId::Width, "200"), (StyleId::AlignSelf, "center")]);
    let k = scene(
        [0.0; 4],
        &[
            (StyleId::OverflowX, "hidden"),
            (StyleId::OverflowY, "hidden"),
            (StyleId::BorderRadiusBottomLeft, "16"),
            (StyleId::BorderRadiusBottomRight, "16"),
        ],
        &[
            (3, NodeType::View, centered_scroller),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, bar_rows("absolute", "0", "56")),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(56.0));

    // Dense scroller (500 rows) + nested overlay: `all_scroll_terms()` matches `scroll_terms()`.
    let mut nodes: Vec<(ViewId, NodeType, Rows)> = vec![
        (3, NodeType::View, scroller_rows()),
        (5, NodeType::View, bar_rows("absolute", "0", "56")),
        (6, NodeType::View, bar_rows("absolute", "0", "56")),
    ];
    let mut row_ids = Vec::with_capacity(500);
    for i in 0..500u32 {
        let id = 100 + i;
        row_ids.push(id);
        nodes.push((
            id,
            NodeType::View,
            vec![(StyleId::Height, "20"), (StyleId::FlexShrink, "0")],
        ));
    }
    let k = scene(
        [0.0; 4],
        &[],
        &nodes,
        &[(2, &[3, 5]), (3, &row_ids), (5, &[6])],
        None,
    );
    let key3 = k.node(3).unwrap().key;
    let single = k.scroll_terms(key3).unwrap();
    let all = k.all_scroll_terms();
    assert_eq!(single.pinned_depth, Some(56.0));
    assert_eq!(all, vec![(key3, single)]);
}

#[test]
fn unrelated_unavailable_outer_clipped_shared_scroller_tolerance_cb_padding_and_role_cycles() {
    // Unrelated host-dependent control at the bottom of the outer scroller makes Outer unavailable,
    // while Inner (whose strip is covered only by paint moving with Outer) still resolves.
    let wrap = vec![
        (StyleId::PositionType, "relative"),
        (StyleId::Width, "390"),
        (StyleId::Height, "400"),
        (StyleId::FlexShrink, "0"),
    ];
    let inner_scroll = vec![
        (StyleId::OverflowY, "scroll"),
        (StyleId::Width, "390"),
        (StyleId::Height, "400"),
    ];
    let outer_ctrl = vec![
        (StyleId::PositionType, "absolute"),
        (StyleId::Bottom, "0"),
        (StyleId::Left, "0"),
        (StyleId::Right, "0"),
        (StyleId::Height, "56"),
    ];
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, wrap.clone()),
            (5, NodeType::View, inner_scroll.clone()),
            (6, NodeType::View, tall_content()),
            (7, NodeType::View, bar_rows("absolute", "0", "44")),
            (8, NodeType::Control, outer_ctrl),
        ],
        &[(2, &[3, 8]), (3, &[4]), (4, &[5, 7]), (5, &[6])],
        None,
    );
    assert_eq!(depth_of(&k, 3), None);
    assert_eq!(depth_of(&k, 5), Some(44.0));

    // Overflow: hidden ancestor above a shared vertical scroller keeps a below-the-fold inner bar.
    let spacer = vec![(StyleId::Height, "1000"), (StyleId::FlexShrink, "0")];
    let content = vec![
        (StyleId::FlexDirection, "column"),
        (StyleId::Width, "390"),
        (StyleId::Height, "1400"),
        (StyleId::FlexShrink, "0"),
    ];
    let k = scene(
        [0.0; 4],
        &[
            (StyleId::OverflowX, "hidden"),
            (StyleId::OverflowY, "hidden"),
        ],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, content.clone()),
            (5, NodeType::View, spacer.clone()),
            (6, NodeType::View, wrap.clone()),
            (7, NodeType::View, inner_scroll.clone()),
            (8, NodeType::View, tall_content()),
            (9, NodeType::View, bar_rows("absolute", "0", "44")),
        ],
        &[(2, &[3]), (3, &[4]), (4, &[5, 6]), (6, &[7, 9]), (7, &[8])],
        None,
    );
    assert_eq!(depth_of(&k, 7), Some(44.0));

    // Position: static shared scroller in `dst_tail` (absent from an absolute bar's `cb_chain`):
    // the absolute bar at y = 1356..1400 (bottom: -556 from 844-tall OwnerRoot) still covers Inner.
    let k = scene(
        [0.0; 4],
        &[
            (StyleId::PositionType, "relative"),
            (StyleId::OverflowX, "hidden"),
            (StyleId::OverflowY, "hidden"),
        ],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, content),
            (5, NodeType::View, spacer),
            (6, NodeType::View, inner_scroll),
            (7, NodeType::View, tall_content()),
            (8, NodeType::View, bar_rows("absolute", "-556", "44")),
        ],
        &[(2, &[3]), (3, &[4]), (4, &[5, 6, 8]), (6, &[7])],
        None,
    );
    assert_eq!(depth_of(&k, 6), Some(44.0));

    // Side-edge tolerance is `tol` (0.5pt at 1x), not `2 * tol`: 1pt inset fails, 0.5pt passes.
    let mut inset_1 = bar_rows("absolute", "0", "56");
    inset_1.extend([(StyleId::Left, "1"), (StyleId::Right, "1")]);
    let mut k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, inset_1),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    k.set_display_scale(1.0).unwrap();
    lay_out(&mut k);
    assert_eq!(depth_of(&k, 3), Some(0.0));

    let mut inset_half = bar_rows("absolute", "0", "56");
    inset_half.extend([(StyleId::Left, "0.5"), (StyleId::Right, "0.5")]);
    let mut k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, inset_half),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    k.set_display_scale(1.0).unwrap();
    lay_out(&mut k);
    assert_eq!(depth_of(&k, 3), Some(56.0));

    // Narrow port (0.4pt <= 2 * tol at 1x): an off-midpoint sliver [0.39, 10] does not qualify.
    let mut narrow_port = scroller_rows();
    narrow_port.push((StyleId::Width, "0.4"));
    let sliver = vec![
        (StyleId::PositionType, "absolute"),
        (StyleId::Bottom, "0"),
        (StyleId::Left, "0.39"),
        (StyleId::Width, "10"),
        (StyleId::Height, "56"),
        (StyleId::BackgroundColor, "#222222"),
    ];
    let mut k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, narrow_port),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, sliver),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    k.set_display_scale(1.0).unwrap();
    lay_out(&mut k);
    assert_eq!(depth_of(&k, 3), Some(0.0));

    // `background-clip: content-box` with `padding-top: 10%` on a `position: fixed` View mounted
    // inside a 1000px-wide wrapper keeps Taffy's 39pt (10% of 390px CB) rather than 100pt.
    let wide_parent = vec![
        (StyleId::PositionType, "absolute"),
        (StyleId::Top, "0"),
        (StyleId::Left, "0"),
        (StyleId::Width, "1000"),
        (StyleId::Height, "100"),
    ];
    let mut pct_bar = bar_rows("fixed", "0", "60");
    pct_bar.extend([
        (StyleId::BoxSizing, "border-box"),
        (StyleId::PaddingTop, "10%"),
        (StyleId::BackgroundClip, "content-box"),
    ]);
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, wide_parent),
            (6, NodeType::View, pct_bar),
        ],
        &[(2, &[3, 5]), (3, &[4]), (5, &[6])],
        None,
    );
    let d = depth_of(&k, 3).unwrap();
    assert!((d - 21.0).abs() < 0.05, "expected ~21.0, got {d}");

    // Cyclic role overrides terminate as HostDependent (`None`) without recursing infinitely, and a
    // tint role follows an AccentColor override via `painted_override`.
    struct ClearOverrides;
    impl Drop for ClearOverrides {
        fn drop(&mut self) {
            crate::style::roles::set_overrides(Vec::new());
        }
    }
    let _clear = ClearOverrides;
    let ra = crate::style::roles::role("Canvas").unwrap();
    let rb = crate::style::roles::role("CanvasText").unwrap();
    let rc = crate::style::roles::role("GrayText").unwrap();
    crate::style::roles::set_overrides(vec![
        (ra, crate::style::ColorValue::Role(rb)),
        (rb, crate::style::ColorValue::Role(rc)),
        (rc, crate::style::ColorValue::Role(ra)),
    ]);
    let mut cyclic_bar = bar_rows("absolute", "0", "56");
    cyclic_bar.push((StyleId::BackgroundColor, "Canvas"));
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, cyclic_bar),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), None);

    let accent = crate::style::roles::accent();
    crate::style::roles::set_overrides(vec![(
        accent,
        crate::style::ColorValue::Fixed(crate::style::Color::TRANSPARENT),
    )]);
    let mut tint_bar = bar_rows("absolute", "0", "56");
    tint_bar.push((StyleId::BackgroundColor, "LinkText"));
    let k = scene(
        [0.0; 4],
        &[],
        &[
            (3, NodeType::View, scroller_rows()),
            (4, NodeType::View, tall_content()),
            (5, NodeType::View, tint_bar),
        ],
        &[(2, &[3, 5]), (3, &[4])],
        None,
    );
    assert_eq!(depth_of(&k, 3), Some(0.0));
}
