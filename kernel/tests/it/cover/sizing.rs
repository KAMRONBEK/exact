use super::{route, style};
use crate::browser_cases::{css_rows, props};
use exact_kernel::{BlockAxis, HostBlock, HostCover, Kernel, Offer, Op, StyleId, StyleValue};

const OFFER: Offer = Offer::definite(390.0, 951.0);
const COVER: HostCover = HostCover::Edges([20.0, 30.0, 49.0, 10.0]);

fn fixture(display: &str, css: &str) -> Kernel {
    let mut k = route();
    let container = format!("display:{display};flex-direction:column;padding:7px");
    let child = format!("position:absolute;{css}");
    k.apply(
        1,
        2,
        &[
            Op::SetStyle {
                id: 2,
                patch: Box::new(props(&css_rows(&container))),
            },
            Op::SetStyle {
                id: 4,
                patch: Box::new(props(&css_rows(&child))),
            },
            Op::SetChildren {
                id: 2,
                children: vec![4],
            },
        ],
    )
    .unwrap();
    k
}

fn frame(k: &Kernel, id: u32) -> [f32; 4] {
    let f = k.node(id).unwrap().frame;
    [f.x, f.y, f.width, f.height]
}

// Chrome 156.0.8078.4, 2026-11-13: literal CSS in a positioned inner box
// at (10, 20), 350 by 882, border-box with padding 7. The same nine cases
// give these frames for block, flex-column and grid containers.
#[test]
fn absolute_sizes_constraints_and_insets_match_the_browser_inside_the_cover() {
    let cases = [
        ("left:0;bottom:0;width:100%;height:100%", [10., 20., 350., 882.]),
        (
            "left:0;bottom:0;width:100%;height:2000px;max-height:calc(100% - 500px)",
            [10., 520., 350., 382.],
        ),
        (
            "left:0;top:0;width:1px;height:1px;min-width:50%;min-height:50%",
            [10., 20., 175., 441.],
        ),
        (
            "left:0;bottom:0;width:2000px;height:2000px;max-width:calc(50% - 10px);max-height:clamp(100px,75%,700px)",
            [10., 240.5, 165., 661.5],
        ),
        (
            "left:calc(10% + 3px);top:25%;width:calc(50% - 5px);height:min(80%,700px)",
            [48., 240.5, 170., 700.],
        ),
        (
            "top:0;right:0;bottom:0;left:0;min-width:25%;max-width:75%;min-height:25%;max-height:75%;margin-left:auto;margin-right:auto;margin-top:auto;margin-bottom:auto",
            [53.75, 130.25, 262.5, 661.5],
        ),
        (
            "left:0;top:0;width:100%;height:50%;padding:10%;border-width:2px;border-style:solid",
            [10., 20., 424., 515.],
        ),
        (
            "left:0;top:0;width:100%;height:50%;padding:10%;border-width:2px;border-style:solid;box-sizing:border-box",
            [10., 20., 350., 441.],
        ),
        ("top:0;right:0;bottom:0;left:0", [10., 20., 350., 882.]),
    ];
    let mut failures = Vec::new();
    for display in ["block", "flex", "grid"] {
        for (css, want) in cases {
            let mut k = fixture(display, css);
            k.compute_layout(1, OFFER).unwrap();
            let authored = frame(&k, 4);
            for cover in [Some(COVER), None, Some(COVER), None] {
                k.set_host_cover(2, cover).unwrap();
                k.compute_layout(1, OFFER).unwrap();
                let expected = if cover.is_some() { want } else { authored };
                let got = frame(&k, 4);
                if got != expected {
                    failures.push(format!(
                        "{display}, {css}, {cover:?}: {got:?}, want {expected:?}"
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn nested_positioned_boxes_and_host_blocks_take_clearance_once() {
    let mut k = fixture("flex", "left:0;bottom:0;width:100%;height:100%");
    k.apply(
        1,
        3,
        &[
            Op::CreateView {
                id: 5,
                node_type: exact_kernel::NodeType::View,
            },
            Op::SetStyle {
                id: 4,
                patch: Box::new(style(&[
                    (StyleId::PositionType, StyleValue::Text("relative".into())),
                    (StyleId::BoxSizing, StyleValue::Text("border-box".into())),
                ])),
            },
            Op::SetStyle {
                id: 5,
                patch: Box::new(props(&css_rows(
                    "position:absolute;left:0;bottom:0;width:100%;height:100%",
                ))),
            },
            Op::SetChildren {
                id: 4,
                children: vec![5],
            },
        ],
    )
    .unwrap();
    k.set_host_cover(2, Some(COVER)).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(frame(&k, 4), [17., 27., 336., 868.]);
    assert_eq!(
        frame(&k, 5),
        frame(&k, 4),
        "the positioned parent already cleared it"
    );

    k.set_host_block(
        4,
        Some(HostBlock {
            tactic: Default::default(),
            width: BlockAxis::Is(600.),
            height: BlockAxis::Is(500.),
        }),
    )
    .unwrap();
    for cover in [
        Some(COVER),
        Some(HostCover::Edges([30., 40., 60., 20.])),
        None,
    ] {
        k.set_host_cover(2, cover).unwrap();
        k.compute_layout(1, OFFER).unwrap();
        assert_eq!(
            frame(&k, 5),
            [0., 0., 600., 500.],
            "a host block has its own allocation"
        );
    }
    k.set_host_cover(4, Some(HostCover::Edges([0., 0., 49., 0.])))
        .unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(
        frame(&k, 5),
        [0., 0., 600., 500.],
        "an owner root ignores HostCover::Edges and clears through its band"
    );
    k.set_owner_band(4, Some([0., 0., 49., 0.]), &[]).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(
        frame(&k, 5),
        [0., 0., 600., 451.],
        "its own band clears its content root"
    );
    k.set_owner_band(4, None, &[]).unwrap();
    k.set_host_block(4, None).unwrap();
    k.set_host_cover(4, None).unwrap();
    k.set_host_cover(2, Some(COVER)).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(frame(&k, 5), [17., 27., 336., 868.]);
}

#[test]
fn resizing_changes_the_percentage_basis() {
    let mut k = fixture("flex", "left:0;bottom:0;width:100%;height:100%");
    k.set_host_cover(2, Some(COVER)).unwrap();
    for (width, height) in [(390., 951.), (700., 1000.), (390., 951.)] {
        k.compute_layout(1, Offer::definite(width, height)).unwrap();
        assert_eq!(frame(&k, 4), [10., 20., width - 40., height - 69.]);
    }
    k.set_host_cover(2, None).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(frame(&k, 4), [0., 0., 390., 951.]);
}

#[test]
fn grid_track_edges_are_already_inside_the_cover() {
    let mut k = fixture(
        "grid",
        "top:0;left:0;width:100%;height:100%;grid-column:1 / 2;grid-row:1 / 2",
    );
    k.apply(
        1,
        3,
        &[Op::SetStyle {
            id: 2,
            patch: Box::new(props(&css_rows(
                "grid-template-columns:100px 1fr;grid-template-rows:100px 1fr",
            ))),
        }],
    )
    .unwrap();
    k.set_host_cover(2, Some(COVER)).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(frame(&k, 4), [17., 27., 100., 100.]);
    k.apply(
        1,
        4,
        &[Op::SetStyle {
            id: 4,
            patch: Box::new(props(&css_rows("grid-column:2 / auto;grid-row:2 / auto"))),
        }],
    )
    .unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(frame(&k, 4), [117., 127., 243., 775.]);
}
