//! `var(--exact-safe-area-inset-*)`: box-level safe-area observations, read
//! per node (LLP 1123 D5, D9).
use super::*;
use crate::id::{Frame, Offer};
use crate::wire::Op;
use crate::{BlockAxis, HostBlock, NodeType, StyleId, StyleValue};

pub(in crate::kernel) fn style(id: ViewId, rows: &[(StyleId, &str)]) -> Op {
    let mut patch = StyleProps::default();
    for (row, value) in rows {
        let value = match value.parse::<f64>() {
            Ok(n) => StyleValue::Number(n),
            Err(_) => StyleValue::Text((*value).into()),
        };
        patch.set_dynamic(*row, &value).unwrap();
    }
    Op::SetStyle {
        id,
        patch: Box::new(patch),
    }
}

pub(in crate::kernel) fn create(ids: impl IntoIterator<Item = ViewId>) -> Vec<Op> {
    (ids.into_iter())
        .map(|id| Op::CreateView {
            id,
            node_type: NodeType::View,
        })
        .collect()
}

pub(in crate::kernel) fn children(id: ViewId, children: &[ViewId]) -> Op {
    Op::SetChildren {
        id,
        children: children.to_vec(),
    }
}

const TOP: StyleId = StyleId::PaddingTop;

fn full_block() -> HostBlock {
    HostBlock {
        tactic: Default::default(),
        width: BlockAxis::Is(390.0),
        height: BlockAxis::Is(844.0),
    }
}

/// 1 the root, 2 a route ignoring the container, 3 a box in the route that
/// pads its top with its safe-area observation, 4 a box in 3; 5 a box outside
/// the route that does the same.
fn page() -> Kernel {
    let mut k = Kernel::with_monospace();
    let mut ops = create(1..=5);
    ops.push(style(1, &[(StyleId::Height, "844")]));
    ops.push(style(2, &[(StyleId::SafeAreaIgnore, "container")]));
    ops.push(style(3, &[(TOP, "var(--exact-safe-area-inset-top)")]));
    ops.push(style(4, &[(StyleId::Height, "10")]));
    ops.push(style(5, &[(TOP, "var(--exact-safe-area-inset-top)")]));
    ops.extend([children(1, &[2, 5]), children(2, &[3]), children(3, &[4])]);
    ops.push(Op::AttachRoot { id: 1 });
    k.apply(0, 1, &ops).unwrap();
    k
}

fn layout(k: &mut Kernel) {
    k.compute_layout(1, Offer::definite(390.0, 844.0)).unwrap();
}

fn y(k: &Kernel, id: ViewId) -> f32 {
    k.node(id).unwrap().frame.y
}

#[test]
fn outside_every_owner_the_observation_is_the_sessions() {
    let mut k = page();
    assert!(k.set_session_band([59.0, 0.0, 34.0, 0.0]).unwrap());
    layout(&mut k);
    assert_eq!(y(&k, 4), 59.0);
    assert_eq!(
        k.observation(3),
        Some([Some(59.0), Some(0.0), Some(0.0), Some(0.0)])
    );
    assert!(k.set_session_band([-1.0, 0.0, 0.0, 0.0]).is_err());
}

/// A box whose corner radius reads its safe area keeps its frame as the band moves, so only
/// `restyled` names it, in the receipt of the layout after, once.
#[test]
fn a_layouts_receipt_names_the_boxes_whose_readings_restyled_them() {
    let mut k = Kernel::with_monospace();
    let mut ops = create(1..=3);
    ops.push(style(1, &[(StyleId::Height, "844")]));
    let radius = (
        StyleId::BorderRadiusTopLeft,
        "var(--exact-safe-area-inset-bottom)",
    );
    ops.push(style(2, &[(StyleId::Height, "40"), radius]));
    // The reader ends at the root's bottom edge, where the band lies
    ops.push(style(3, &[(StyleId::Height, "804")]));
    ops.push(children(1, &[3, 2]));
    ops.push(Op::AttachRoot { id: 1 });
    k.apply(0, 1, &ops).unwrap();
    let offer = Offer::definite(390.0, 844.0);
    k.compute_layout(1, offer).unwrap();
    let reader = k.node(2).unwrap().key;
    assert!(k.set_session_band([0.0, 0.0, 34.0, 0.0]).unwrap());
    let receipt = k.compute_layout(1, offer).unwrap();
    assert!(!receipt.updated.contains(&reader), "{receipt:?}");
    assert_eq!(receipt.restyled, [reader]);
    assert_eq!(k.compute_layout(1, offer).unwrap().restyled, []);
}

/// Moving an edge no reader observes, or a pure custom-property declarer with no length rows of
/// its own, names only the descendants whose lengths actually read what moved.
#[test]
fn pure_captures_and_unaffected_readers_stay_out_of_restyled() {
    let mut k = Kernel::with_monospace();
    let mut ops = create(1..=6);
    ops.push(style(1, &[(StyleId::Height, "844")]));
    // 2 declares a capture at the bottom without any length rows of its own.
    ops.push(style(
        2,
        &[(
            StyleId::SafeAreaProperties,
            "--foot: var(--exact-safe-area-inset-bottom)",
        )],
    ));
    // 3 reads the capture; 4 is plain; 5 reads the bottom inset at the top of the page (always 0).
    ops.push(style(
        3,
        &[
            (StyleId::Height, "40"),
            (StyleId::BorderRadiusTopLeft, "var(--foot)"),
        ],
    ));
    ops.push(style(4, &[(StyleId::Height, "764")]));
    ops.push(style(
        5,
        &[
            (StyleId::Height, "40"),
            (
                StyleId::BorderRadiusTopLeft,
                "var(--exact-safe-area-inset-bottom)",
            ),
        ],
    ));
    // 6 declares an unused capture so even a moved declarer with zero readers stays silent.
    ops.push(style(
        6,
        &[(
            StyleId::SafeAreaProperties,
            "--unused: var(--exact-safe-area-inset-bottom)",
        )],
    ));
    ops.extend([children(1, &[5, 4, 2, 6]), children(2, &[3])]);
    ops.push(Op::AttachRoot { id: 1 });
    k.apply(0, 1, &ops).unwrap();
    let offer = Offer::definite(390.0, 844.0);
    k.compute_layout(1, offer).unwrap();
    let reader = k.node(3).unwrap().key;
    // Moving only the top band moves no bottom reader's observation.
    assert!(k.set_session_band([40.0, 0.0, 0.0, 0.0]).unwrap());
    assert_eq!(k.compute_layout(1, offer).unwrap().restyled, []);
    // Moving the bottom band names only 3 (neither 2, 4, 5, nor 6).
    assert!(k.set_session_band([40.0, 0.0, 24.0, 0.0]).unwrap());
    let receipt = k.compute_layout(1, offer).unwrap();
    assert_eq!(receipt.restyled, [reader]);
    assert_eq!(k.compute_layout(1, offer).unwrap().restyled, []);
}

/// Trial layouts (`measure_block`, `measure_owner`) and `Kernel::reset` never leak restyled keys
/// into committed layout receipts.
#[test]
fn trials_and_reset_do_not_leak_restyled_boxes() {
    let mut k = Kernel::with_monospace();
    let mut ops = create(1..=4);
    ops.push(style(1, &[(StyleId::Height, "844")]));
    ops.push(style(2, &[(StyleId::SafeAreaIgnore, "container")]));
    ops.push(style(3, &[(StyleId::Height, "804")]));
    ops.push(style(
        4,
        &[
            (StyleId::Height, "40"),
            (
                StyleId::BorderRadiusTopLeft,
                "var(--exact-safe-area-inset-bottom)",
            ),
        ],
    ));
    ops.extend([children(1, &[2]), children(2, &[3, 4])]);
    ops.push(Op::AttachRoot { id: 1 });
    k.apply(0, 1, &ops).unwrap();
    k.set_host_block(2, Some(full_block())).unwrap();
    let offer = Offer::definite(390.0, 844.0);
    k.compute_layout(1, offer).unwrap();

    // A trial with a new candidate band restyles 4 inside the trial copy only.
    let candidate = crate::OwnerUpdate {
        band: Some([0.0, 0.0, 34.0, 0.0]),
        ..Default::default()
    };
    k.measure_owner(2, full_block(), candidate, &[]).unwrap();
    k.measure_block(2, full_block()).unwrap();
    assert_eq!(k.compute_layout(1, offer).unwrap().restyled, []);

    // Pending restyled keys do not survive `Kernel::reset`.
    let env = k.env().with_insets(0.0, 0.0, 20.0, 0.0);
    assert!(k.set_env(env).unwrap());
    k.reset();
    let mut ops = create(1..=2);
    ops.push(style(1, &[(StyleId::Height, "100")]));
    ops.push(style(2, &[(StyleId::Height, "40")]));
    ops.push(children(1, &[2]));
    ops.push(Op::AttachRoot { id: 1 });
    k.apply(0, 1, &ops).unwrap();
    assert_eq!(k.compute_layout(1, offer).unwrap().restyled, []);
}

/// Pending `restyled` keys partition per layout root and drop destroyed nodes.
#[test]
fn restyled_boxes_are_scoped_per_root_and_drop_destroyed_nodes() {
    let mut k = Kernel::with_monospace();
    let mut ops = create(1..=5);
    let env_radius = (StyleId::BorderRadiusTopLeft, "env(safe-area-inset-bottom)");
    ops.push(style(1, &[(StyleId::Height, "100")]));
    ops.push(style(2, &[(StyleId::Height, "40"), env_radius]));
    ops.push(style(3, &[(StyleId::Height, "40"), env_radius]));
    ops.push(style(4, &[(StyleId::Height, "100")]));
    ops.push(style(5, &[(StyleId::Height, "40"), env_radius]));
    ops.extend([
        children(1, &[2, 3]),
        children(4, &[5]),
        Op::AttachRoot { id: 1 },
        Op::AttachRoot { id: 4 },
    ]);
    k.apply(0, 1, &ops).unwrap();
    let offer = Offer::definite(390.0, 100.0);
    k.compute_layout(1, offer).unwrap();
    k.compute_layout(4, offer).unwrap();

    let (k2, k5) = (k.node(2).unwrap().key, k.node(5).unwrap().key);
    let env = k.env().with_insets(0.0, 0.0, 18.0, 0.0);
    assert!(k.set_env(env).unwrap());
    // Destroy 3 before either root lays out.
    k.apply(0, 2, &[children(1, &[2]), Op::DestroyView { id: 3 }])
        .unwrap();

    assert_eq!(k.compute_layout(1, offer).unwrap().restyled, [k2]);
    assert_eq!(k.compute_layout(4, offer).unwrap().restyled, [k5]);
    assert_eq!(k.compute_layout(1, offer).unwrap().restyled, []);
    assert_eq!(k.compute_layout(4, offer).unwrap().restyled, []);
}

/// Every restyle path outside a commit names its restyled boxes and inherited `Dimension`
/// descendants in `LayoutReceipt::restyled`, and `owner::moved` and `set_root_font_size` name
/// theirs in `CommitReceipt::touched`.
#[test]
fn same_class_restyled_paths_name_their_boxes_in_receipts() {
    let mut k = Kernel::with_monospace();
    let mut ops = create(1..=11);
    ops.push(Op::CreateView {
        id: 12,
        node_type: NodeType::Text,
    });
    ops.push(Op::CreateView {
        id: 13,
        node_type: NodeType::Text,
    });
    ops.push(Op::CreateView {
        id: 14,
        node_type: NodeType::Text,
    });
    ops.push(Op::CreateView {
        id: 15,
        node_type: NodeType::Text,
    });
    ops.push(style(1, &[(StyleId::Height, "844")]));
    // 2: plain sibling; 3: env() reader + inherited TextUnderlineOffset -> 12
    ops.push(style(2, &[(StyleId::Height, "20")]));
    ops.push(style(
        3,
        &[
            (StyleId::Height, "20"),
            (StyleId::BorderRadiusTopLeft, "env(safe-area-inset-bottom)"),
            (StyleId::TextUnderlineOffset, "env(safe-area-inset-bottom)"),
        ],
    ));
    // 4: registered target reader; 5: owner route with container-unit reader (6) and segment reader (7)
    ops.push(style(
        4,
        &[
            (StyleId::Height, "20"),
            (
                StyleId::BorderRadiusTopLeft,
                "var(--exact-target-dock-safe-area-inset-bottom, 0px)",
            ),
        ],
    ));
    ops.push(style(5, &[(StyleId::Height, "200")]));
    ops.push(style(
        6,
        &[
            (StyleId::Height, "20"),
            (StyleId::BorderRadiusTopLeft, "10cqh"),
        ],
    ));
    ops.push(style(
        7,
        &[
            (StyleId::Height, "20"),
            (
                StyleId::BorderRadiusTopLeft,
                "var(--exact-viewport-segment-width-0-0, 0px)",
            ),
        ],
    ));
    // 8 & 9: custom property scopes for `owner::moved`; 10 reads `--pad` on border-radius & underline offset (inherited by 13)
    ops.push(style(8, &[(StyleId::SafeAreaProperties, "--pad: 4px")]));
    ops.push(style(9, &[(StyleId::SafeAreaProperties, "--pad: 16px")]));
    ops.push(style(
        10,
        &[
            (StyleId::Height, "20"),
            (StyleId::BorderRadiusTopLeft, "var(--pad)"),
            (StyleId::TextUnderlineOffset, "var(--pad)"),
        ],
    ));
    // 11: rem-based TextUnderlineOffset container (inherited by 14) + bar-item readout (15)
    ops.push(style(
        11,
        &[
            (StyleId::Height, "20"),
            (StyleId::TextUnderlineOffset, "calc(0.5rem + 2px)"),
        ],
    ));
    ops.extend([
        children(3, &[12]),
        children(5, &[6, 7]),
        children(8, &[10]),
        children(10, &[13]),
        children(11, &[14]),
        children(1, &[2, 3, 4, 5, 8, 9, 11, 15]),
        Op::AttachRoot { id: 1 },
    ]);
    k.apply(0, 1, &ops).unwrap();
    let route_block = HostBlock {
        tactic: Default::default(),
        width: BlockAxis::Is(390.0),
        height: BlockAxis::Is(200.0),
    };
    k.set_host_block(5, Some(route_block)).unwrap();
    let item_block = HostBlock {
        tactic: Default::default(),
        width: BlockAxis::AtMost(120.0),
        height: BlockAxis::AtMost(44.0),
    };
    k.set_host_block(15, Some(item_block)).unwrap();
    let offer = Offer::definite(390.0, 844.0);
    k.compute_layout(1, offer).unwrap();

    let key = |k: &Kernel, id| k.node(id).unwrap().key;
    let (k2, k3, k4, k6, k7, k10, k11, k12, k13, k14, k15) = (
        key(&k, 2),
        key(&k, 3),
        key(&k, 4),
        key(&k, 6),
        key(&k, 7),
        key(&k, 10),
        key(&k, 11),
        key(&k, 12),
        key(&k, 13),
        key(&k, 14),
        key(&k, 15),
    );

    // 1. `set_env` names 3 and its TextUnderlineOffset descendant 12, not plain sibling 2.
    let mut env = k.env().with_insets(0.0, 0.0, 12.0, 0.0);
    env.bar_item_font = Some(crate::ControlFont {
        family: "System".into(),
        family_id: 1,
        size: 17.0,
        weight: 600,
        style: crate::FontStyle::Normal,
    });
    assert!(k.set_env(env).unwrap());
    let r = k.compute_layout(1, offer).unwrap();
    assert!(r.restyled.contains(&k3), "{:?}", r.restyled);
    assert!(r.restyled.contains(&k12), "{:?}", r.restyled);
    assert!(!r.restyled.contains(&k2), "{:?}", r.restyled);

    // 2. Registered target names 4.
    assert!(k
        .set_registered_target(
            "dock",
            Some(crate::style::targets::NativeTarget {
                id: 1,
                generation: 1,
                insets: Some([0.0, 0.0, 22.0, 0.0]),
                frame: None,
            }),
        )
        .unwrap());
    assert_eq!(k.compute_layout(1, offer).unwrap().restyled, [k4]);

    // 3. Owner band shrinking content root resizes container unit reader 6.
    assert!(k
        .set_owner_band(5, Some([40.0, 0.0, 0.0, 0.0]), &[])
        .unwrap());
    assert_eq!(k.compute_layout(1, offer).unwrap().restyled, [k6]);

    // 4. Owner segments names 7.
    let grid = crate::style::env::SegmentGrid {
        cols: 2,
        rows: 1,
        rects: vec![
            crate::Rect::new(0.0, 0.0, 190.0, 200.0),
            crate::Rect::new(200.0, 0.0, 190.0, 200.0),
        ],
    };
    assert!(k.set_owner_segments(5, Some(grid)).unwrap());
    assert_eq!(k.compute_layout(1, offer).unwrap().restyled, [k7]);

    // 5. `set_bar_item` names the bar readout 15.
    assert!(k.set_bar_item(15, true).unwrap());
    assert_eq!(k.compute_layout(1, offer).unwrap().restyled, [k15]);

    // 6. `owner::moved` names 10 and its inheriting text descendant 13 in `CommitReceipt::touched`.
    let commit = k
        .apply(0, 2, &[children(8, &[]), children(9, &[10])])
        .unwrap();
    assert!(commit.touched.contains(&k10), "{:?}", commit.touched);
    assert!(commit.touched.contains(&k13), "{:?}", commit.touched);

    // 7. `set_root_font_size` propagates `TextUnderlineOffset` (`rem`) to 14 in `CommitReceipt::touched`.
    assert!(k.set_root_font_size(24.0).unwrap());
    let commit = k.apply(0, 3, &[]).unwrap();
    assert!(commit.touched.contains(&k11), "{:?}", commit.touched);
    assert!(commit.touched.contains(&k14), "{:?}", commit.touched);
}

/// The session band is observed, never applied: an absolutely positioned
/// box none of whose rows read it keeps the place CSS gives it (LLP 1123 D3,
/// "Outside every owner").
#[test]
fn the_session_band_leaves_absolute_boxes_where_css_places_them() {
    let auto_inset_box = &[
        (StyleId::PositionType, "absolute"),
        (StyleId::Width, "10"),
        (StyleId::Height, "10"),
    ];
    let frame = |x, y, width, height| Frame {
        x,
        y,
        width,
        height,
    };
    for (case, last_id, rows, expected) in [
        (
            "an auto-inset box whose static position is below in-flow content",
            3,
            vec![
                style(1, &[(StyleId::Height, "844")]),
                style(3, &[(StyleId::Height, "100")]),
                style(2, auto_inset_box),
                children(1, &[3, 2]),
            ],
            frame(0.0, 100.0, 10.0, 10.0),
        ),
        (
            "an auto-inset box at a padded flex container's start",
            2,
            vec![
                style(
                    1,
                    &[
                        (StyleId::Display, "flex"),
                        (StyleId::PaddingTop, "20"),
                        (StyleId::PaddingLeft, "20"),
                    ],
                ),
                style(2, auto_inset_box),
                children(1, &[2]),
            ],
            frame(20.0, 20.0, 10.0, 10.0),
        ),
        (
            "an inset: 0 box in a grid area inside the safe area",
            2,
            vec![
                style(
                    1,
                    &[
                        (StyleId::Display, "grid"),
                        (StyleId::Height, "844"),
                        (StyleId::GridTemplateRows, "100px 200px 1fr"),
                    ],
                ),
                style(
                    2,
                    &[
                        (StyleId::PositionType, "absolute"),
                        (StyleId::Top, "0"),
                        (StyleId::Right, "0"),
                        (StyleId::Bottom, "0"),
                        (StyleId::Left, "0"),
                        (StyleId::GridRow, "2 / 3"),
                    ],
                ),
                children(1, &[2]),
            ],
            frame(0.0, 100.0, 390.0, 200.0),
        ),
        (
            "an inset: 0 box that covers the root",
            2,
            vec![
                style(1, &[(StyleId::Height, "844")]),
                style(
                    2,
                    &[
                        (StyleId::PositionType, "absolute"),
                        (StyleId::Top, "0"),
                        (StyleId::Right, "0"),
                        (StyleId::Bottom, "0"),
                        (StyleId::Left, "0"),
                    ],
                ),
                children(1, &[2]),
            ],
            frame(0.0, 0.0, 390.0, 844.0),
        ),
    ] {
        for band in [[0.0; 4], [62.0, 0.0, 34.0, 0.0]] {
            let mut k = Kernel::with_monospace();
            let mut ops = create(1..=last_id);
            ops.extend(rows.iter().cloned());
            ops.push(Op::AttachRoot { id: 1 });
            k.apply(0, 1, &ops).unwrap();
            k.set_env(Env::new(0.0, 0.0, 0.0, 0.0)).unwrap();
            k.set_session_band(band).unwrap();
            layout(&mut k);
            assert_eq!(k.node(2).unwrap().frame, expected, "{case}, {band:?}");
        }
    }
}

/// A box inside a route its host clears reads none of the band the route's content root clears, so padding by its own
/// observation adds nothing to the clearance: in a route with a 62-point left band, a column padded by
/// `var(--exact-safe-area-inset-left)` starts its content at x = 62 (LLP 1123 D3, D9).
#[test]
fn a_box_inside_a_cleared_route_pads_none_of_the_band() {
    let mut k = Kernel::with_monospace();
    let mut ops = create(1..=4);
    ops.push(style(1, &[(StyleId::Height, "844")]));
    ops.push(style(
        3,
        &[(StyleId::PaddingLeft, "var(--exact-safe-area-inset-left)")],
    ));
    ops.push(style(4, &[(StyleId::Height, "10")]));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    ops.push(Op::AttachRoot { id: 1 });
    k.apply(0, 1, &ops).unwrap();
    k.set_host_block(2, Some(full_block())).unwrap();
    k.set_owner_band(2, Some([0.0, 0.0, 0.0, 62.0]), &[])
        .unwrap();
    layout(&mut k);
    // Frames are absolute, from the root's origin
    assert_eq!(
        k.node(4).unwrap().frame.x,
        62.0,
        "the content root clears the band once"
    );
    assert_eq!(
        k.observation(3).unwrap()[3],
        Some(0.0),
        "the column observes none of it"
    );
}

#[test]
fn an_owners_band_reaches_its_subtree_and_nothing_else() {
    let mut k = page();
    k.set_host_block(2, Some(full_block())).unwrap();
    k.set_session_band([59.0, 0.0, 34.0, 0.0]).unwrap();
    assert!(k
        .set_owner_band(2, Some([106.0, 0.0, 83.0, 0.0]), &[])
        .unwrap());
    layout(&mut k);
    assert_eq!(y(&k, 4), 106.0, "the route's, under its bar");
    let five = k.node(5).unwrap().frame;
    assert_eq!(five.height, 59.0, "the session's, outside the route");
    // A change re-derives the readers: the bar shrinks to an inline title
    assert!(k
        .set_owner_band(2, Some([54.0, 0.0, 83.0, 0.0]), &[])
        .unwrap());
    layout(&mut k);
    assert_eq!(y(&k, 4), 54.0);
    assert!(!k
        .set_owner_band(2, Some([54.0, 0.0, 83.0, 0.0]), &[])
        .unwrap());
    assert!(k.set_owner_band(2, Some([f32::NAN; 4]), &[]).is_err());
    // Taken back, the route is no owner and reads the session's again
    k.set_host_block(2, None).unwrap();
    layout(&mut k);
    assert_eq!(y(&k, 4), 59.0);
}

#[test]
fn a_percentage_beside_an_observation_is_resolved_at_layout() {
    let mut k = Kernel::with_monospace();
    let mut ops = create(1..=3);
    ops.push(style(
        1,
        &[(StyleId::Width, "200"), (StyleId::Height, "100")],
    ));
    ops.push(style(2, &[(StyleId::SafeAreaIgnore, "container")]));
    ops.push(style(
        3,
        &[(
            StyleId::Width,
            "calc(50% + var(--exact-safe-area-inset-left))",
        )],
    ));
    ops.extend([children(1, &[2]), children(2, &[3])]);
    ops.push(Op::AttachRoot { id: 1 });
    k.apply(0, 1, &ops).unwrap();
    k.set_host_block(
        2,
        Some(HostBlock {
            tactic: Default::default(),
            width: BlockAxis::Is(200.0),
            height: BlockAxis::Is(100.0),
        }),
    )
    .unwrap();
    k.set_owner_band(2, Some([0.0, 0.0, 0.0, 20.0]), &[])
        .unwrap();
    layout(&mut k);
    assert_eq!(k.node(3).unwrap().frame.width, 120.0);
    let min = "min(10%, var(--exact-safe-area-inset-left))";
    k.apply(0, 2, &[style(3, &[(StyleId::Width, min)])])
        .unwrap();
    layout(&mut k);
    assert_eq!(k.node(3).unwrap().frame.width, 20.0);
}

#[test]
fn the_term_parses_writes_back_and_crosses_the_wire() {
    use crate::style::Comparison;
    for text in [
        "var(--exact-safe-area-inset-top)",
        "var(--exact-safe-area-inset-top, 4px)",
        "var(--exact-safe-area-inset-start)",
        "var(--exact-safe-area-inset-end, 8px)",
        "max(16px, var(--exact-safe-area-inset-bottom))",
        "calc(-1 * var(--exact-safe-area-inset-left))",
        "calc(env(safe-area-inset-right) + var(--exact-safe-area-inset-right))",
    ] {
        let Some(Dimension::Compare(c)) = Dimension::parse_calc(text) else {
            panic!("{text}");
        };
        let mut css = String::new();
        c.css(&mut css);
        assert_eq!(Comparison::from_css(&css), Some(c.clone()), "{css}");
        let mut w = crate::wire::codec::Writer::new();
        c.encode(&mut w);
        let bytes = w.into_vec();
        let mut r = crate::wire::codec::Reader::new(&bytes);
        assert_eq!(Comparison::decode(&mut r, TOP).unwrap(), c);
    }
    let mut env = Env::new(1.0, 2.0, 3.0, 4.0);
    let mut obs = [None; crate::style::calc::COMPONENTS];
    obs[0] = Some(10.0);
    obs[1] = Some(20.0);
    obs[2] = Some(30.0);
    obs[3] = Some(40.0);
    env.observed = Some(obs);
    let at = |text: &str, env: &Env| Dimension::parse_calc(text).unwrap().at_basis(env, 0.0);
    assert_eq!(at("var(--exact-safe-area-inset-left)", &env), 40.0);
    assert_eq!(at("var(--exact-safe-area-inset-start)", &env), 40.0);
    assert_eq!(
        at("max(16px, var(--exact-safe-area-inset-top))", &env),
        16.0
    );
    env.observed = Some([None; crate::style::calc::COMPONENTS]);
    assert_eq!(at("var(--exact-safe-area-inset-top, 4px)", &env), 4.0);
    for refused in ["var(--exact-accent)", "var(--exact-safe-area-inset-middle)"] {
        let mut props = StyleProps::default();
        let text = StyleValue::Text(refused.into());
        assert!(props.set_dynamic(TOP, &text).is_err(), "{refused}");
    }
    // Custom property names are case-sensitive: this is an author's, which a
    // node may declare (LLP 1123 D5)
    let mut props = StyleProps::default();
    let text = StyleValue::Text("calc(var(--Exact-safe-area-inset-top) + 1px)".into());
    assert!(props.set_dynamic(TOP, &text).is_ok());
}

#[test]
fn a_box_moved_or_mounted_into_an_owner_reads_its_insets() {
    let mut k = page();
    k.set_host_block(2, Some(full_block())).unwrap();
    k.set_owner_band(2, Some([106.0, 0.0, 83.0, 0.0]), &[])
        .unwrap();
    // 5 moves from the root into the route (at top of route, after removing 3)
    k.apply(0, 2, &[children(1, &[2]), children(2, &[5])])
        .unwrap();
    layout(&mut k);
    assert_eq!(k.node(5).unwrap().frame.height, 106.0);
    // A subtree made and styled before it is mounted in the route at the bottom
    let mut ops = create(6..=7);
    ops.push(style(
        2,
        &[
            (StyleId::SafeAreaIgnore, "container"),
            (StyleId::Height, "844"),
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "column"),
        ],
    ));
    ops.push(style(
        6,
        &[
            (StyleId::FlexGrow, "1"),
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "column"),
            (StyleId::JustifyContent, "flex-end"),
        ],
    ));
    ops.push(style(7, &[(TOP, "var(--exact-safe-area-inset-bottom)")]));
    ops.extend([children(6, &[7]), children(2, &[5, 6])]);
    k.apply(0, 3, &ops).unwrap();
    layout(&mut k);
    assert_eq!(k.node(7).unwrap().frame.height, 83.0);
}

/// A sticky box's inset that reads its observation sticks below its route's
/// band: the constraint resolves where the box is.
#[test]
fn a_sticky_inset_reads_its_owners_inset() {
    let mut k = Kernel::with_monospace();
    let mut ops = create(1..=5);
    ops.push(style(1, &[(StyleId::Height, "844")]));
    ops.push(style(
        2,
        &[
            (StyleId::SafeAreaIgnore, "container"),
            (StyleId::Height, "844"),
        ],
    ));
    ops.push(style(
        3,
        &[
            (StyleId::Height, "844"),
            (StyleId::OverflowY, "scroll"),
            (StyleId::SafeAreaIgnore, "container"),
        ],
    ));
    ops.push(style(
        4,
        &[
            (StyleId::PositionType, "sticky"),
            (StyleId::Top, "var(--exact-safe-area-inset-top)"),
            (StyleId::Height, "20"),
        ],
    ));
    ops.push(style(5, &[(StyleId::Height, "2000")]));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4, 5])]);
    ops.push(Op::AttachRoot { id: 1 });
    k.apply(0, 1, &ops).unwrap();
    k.set_host_block(2, Some(full_block())).unwrap();
    k.set_owner_band(2, Some([106.0, 0.0, 0.0, 0.0]), &[])
        .unwrap();
    layout(&mut k);
    let key = k.node(4).unwrap().key;
    let constraint = k.sticky_constraint(key).expect("a sticky box");
    assert_eq!(constraint.insets[0], Some(106.0));
}

/// The document's environment has no box observations: a reader that resolves
/// a box's length against it, not the box's own (`NodeArena::env_of`),
/// stops a test instead of silently reading unavailable.
#[test]
#[should_panic(expected = "resolved against the document's environment")]
fn an_observation_read_against_the_documents_environment_stops() {
    let k = page();
    let length = Dimension::parse_calc("var(--exact-safe-area-inset-top)").unwrap();
    let _ = length.at_basis(k.arena.env(), 0.0);
}

/// The per-node resolver, for a box whose lengths read none, is the
/// document's, and for one that reads one carries its observations.
#[test]
fn the_node_resolver_carries_a_boxs_observations_only_where_it_reads_them() {
    let mut k = page();
    k.set_host_block(2, Some(full_block())).unwrap();
    k.set_owner_band(2, Some([106.0, 0.0, 0.0, 0.0]), &[])
        .unwrap();
    layout(&mut k);
    let slot = |k: &Kernel, id| k.arena.slot_of(id).unwrap();
    let route = k.arena.env_of(slot(&k, 2)).observed;
    assert!(route.is_none(), "the route reads none");
    let reader = k.arena.env_of(slot(&k, 3)).observed;
    assert_eq!(reader.unwrap()[0], Some(106.0));
    assert!(k.env_of(2).observed.is_some(), "a host's always does");
}

/// A route (2) under the root (1) whose band has top 106 and left 20,
/// holding what `ops` makes (`ids`), laid out.
fn in_route(k: &mut Kernel, ids: impl IntoIterator<Item = ViewId>, ops: Vec<Op>) {
    let mut all = create(1..=2);
    all.extend(create(ids));
    all.push(style(1, &[(StyleId::Height, "844")]));
    all.push(style(2, &[(StyleId::SafeAreaIgnore, "container")]));
    all.push(children(1, &[2]));
    all.extend(ops);
    all.push(Op::AttachRoot { id: 1 });
    k.apply(0, 1, &all).unwrap();
    k.set_host_block(2, Some(full_block())).unwrap();
    k.set_owner_band(2, Some([106.0, 0.0, 0.0, 20.0]), &[])
        .unwrap();
    layout(k);
}

fn prop(id: ViewId, prop: crate::PropId, value: &str) -> Op {
    Op::SetProp {
        id,
        prop,
        value: crate::PropValue::Str(value.into()),
    }
}

/// [`style`], with the rows marked as the author's.
fn written(id: ViewId, rows: &[(StyleId, &str)]) -> Op {
    let Op::SetStyle { id, mut patch } = style(id, rows) else {
        unreachable!()
    };
    for (row, _) in rows {
        patch.written.set(*row);
    }
    Op::SetStyle { id, patch }
}

/// A native button's padding reads its own observation in what it asks the host
/// to measure and in the face the host draws.
#[test]
fn a_buttons_face_reads_its_own_inset() {
    use std::sync::{Arc, Mutex};
    struct Host(Arc<Mutex<Vec<crate::Dimension>>>);
    impl crate::TextMeasurer for Host {
        fn measure(&mut self, _: &crate::TextMeasureRequest<'_>) -> crate::TextMetrics {
            crate::TextMetrics::default()
        }
        fn button_measure(
            &mut self,
            r: &crate::ButtonMeasureRequest,
        ) -> Option<crate::ButtonMeasure> {
            (self.0.lock().unwrap()).push(r.style.button.padding_top.clone());
            Some(crate::ButtonMeasure {
                width: 100.0,
                height: 30.0,
                provisional: false,
            })
        }
    }
    let asked = Arc::new(Mutex::new(Vec::new()));
    let mut k = Kernel::new(Box::new(Host(asked.clone())));
    let ops = vec![
        Op::CreateView {
            id: 3,
            node_type: NodeType::Control,
        },
        prop(3, crate::PropId::Type, "button"),
        written(3, &[(TOP, "var(--exact-safe-area-inset-top)")]),
        children(2, &[3]),
    ];
    in_route(&mut k, [], ops);
    let top = crate::Dimension::Points(106.0);
    assert!(!asked.lock().unwrap().is_empty(), "the host measured it");
    assert_eq!(asked.lock().unwrap().last(), Some(&top));
    let slot = k.arena.slot_of(3).unwrap();
    let face = k.arena.button_face_style(slot).unwrap();
    assert_eq!(face.button.padding_top, top);
}

/// A grouped list's section margins are the section's lengths, read where
/// the section is: the list itself reads no inset.
#[test]
fn a_sections_margin_reads_its_own_inset() {
    let mut k = Kernel::with_monospace();
    let ops = vec![
        prop(3, crate::PropId::ListStyle, "inset-grouped"),
        prop(4, crate::PropId::SemanticTag, "section"),
        written(
            4,
            &[(StyleId::MarginTop, "var(--exact-safe-area-inset-left)")],
        ),
        children(2, &[3]),
        children(3, &[4]),
    ];
    in_route(&mut k, 3..=4, ops);
    let list = k.grouped_list(3).unwrap();
    assert_eq!(list.sections[0].space_above, Some(20.0));
}

/// A caption spans its table's padding box, whose padding is the table's
/// length, read where the table is: as a written 20 would place it.
#[test]
fn a_caption_takes_its_tables_padding_in_the_tables_environment() {
    let caption = |padding: &str| {
        let mut k = Kernel::with_monospace();
        let ops = vec![
            prop(3, crate::PropId::SemanticTag, "table"),
            written(3, &[(StyleId::PaddingLeft, padding)]),
            prop(4, crate::PropId::SemanticTag, "caption"),
            written(5, &[(StyleId::Width, "10"), (StyleId::Height, "10")]),
            prop(6, crate::PropId::SemanticTag, "tr"),
            prop(7, crate::PropId::SemanticTag, "td"),
            written(8, &[(StyleId::Width, "60"), (StyleId::Height, "10")]),
            children(2, &[3]),
            children(3, &[4, 6]),
            children(4, &[5]),
            children(6, &[7]),
            children(7, &[8]),
        ];
        in_route(&mut k, 3..=8, ops);
        k.node(4).unwrap().frame
    };
    let written = caption("20");
    assert_ne!(caption("0"), written, "the padding places the caption");
    assert_eq!(caption("var(--exact-safe-area-inset-left)"), written);
}
