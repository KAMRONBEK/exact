//! An owner's segments (LLP 1123 D16), read by `--exact-viewport-segment-*`,
//! driven through the kernel's leaf as lowering produces it.
use super::*;
use crate::kernel::{FitCandidate, FitLimits, FitState, OwnerUpdate};
use crate::style::{env::SegmentGrid, Rect};

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

/// Two columns side by side, the second starting at `left`.
fn columns(left: f32) -> SegmentGrid {
    SegmentGrid {
        cols: 2,
        rows: 1,
        rects: vec![
            rect(0.0, 0.0, 190.0, 844.0),
            rect(left, 0.0, 390.0 - left, 844.0),
        ],
    }
}

/// `id` pads its top by `name`, 7 where it is unavailable.
fn pads(id: ViewId, name: &str) -> Op {
    let text = format!("var({name}, 7px)");
    style(id, vec![], &[(StyleId::PaddingTop, &text)])
}

#[test]
fn an_owners_segment_reads_its_report_and_follows_it() {
    // 3, in the owner 2, pads by the second column's left edge: unavailable until the owner
    // reports two segments, then each report's, then unavailable again where it lies on one
    let mut ops = create(3..=3);
    ops.push(pads(3, "--exact-viewport-segment-left-1-0"));
    ops.extend([children(1, &[2]), children(2, &[3])]);
    let mut k = owner(390.0, 844.0, ops);
    lay_out(&mut k);
    assert_eq!(top(&k, 3), 7.0);
    assert!(k.set_owner_segments(2, Some(columns(210.0))).unwrap());
    lay_out(&mut k);
    assert_eq!(top(&k, 3), 210.0);
    assert!(
        !k.set_owner_segments(2, Some(columns(210.0))).unwrap(),
        "the same report"
    );
    assert!(k.set_owner_segments(2, Some(columns(220.0))).unwrap());
    lay_out(&mut k);
    assert_eq!(top(&k, 3), 220.0);
    assert!(k.set_owner_segments(2, None).unwrap());
    lay_out(&mut k);
    assert_eq!(top(&k, 3), 7.0, "an owner on one segment has none");
}

#[test]
fn a_box_outside_every_owner_reads_the_documents_segments_and_a_capture_its_holders() {
    // 3 is outside every owner and pads by the document's first segment's width; 5, in the
    // owner 2, pads by `--s`, which 4 above it declares from its holder's second column
    let mut ops = create(3..=5);
    ops.extend([
        pads(3, "--exact-viewport-segment-width-0-0"),
        style(
            4,
            vec![],
            &[(
                StyleId::SafeAreaProperties,
                "--s: var(--exact-viewport-segment-left-1-0, 3px)",
            )],
        ),
        pads(5, "--s"),
    ]);
    ops.extend([children(1, &[2, 3]), children(2, &[4]), children(4, &[5])]);
    let mut k = owner(390.0, 844.0, ops);
    let document = vec![rect(0.0, 0.0, 180.0, 844.0), rect(200.0, 0.0, 190.0, 844.0)];
    k.set_segments(2, 1, document).unwrap();
    k.set_owner_segments(2, Some(columns(210.0))).unwrap();
    lay_out(&mut k);
    assert_eq!([top(&k, 3), top(&k, 5)], [180.0, 210.0]);
    let wider = vec![rect(0.0, 0.0, 185.0, 844.0), rect(205.0, 0.0, 185.0, 844.0)];
    assert!(k.set_segments(2, 1, wider).unwrap());
    k.set_owner_segments(2, Some(columns(230.0))).unwrap();
    lay_out(&mut k);
    assert_eq!([top(&k, 3), top(&k, 5)], [185.0, 230.0]);
}

#[test]
fn a_malformed_segment_grid_is_refused() {
    let mut k = owner(390.0, 844.0, create(3..=3));
    let one = SegmentGrid {
        cols: 1,
        rows: 1,
        rects: vec![rect(0.0, 0.0, 390.0, 844.0)],
    };
    let short = SegmentGrid {
        rects: vec![rect(0.0, 0.0, 190.0, 844.0)],
        ..columns(210.0)
    };
    let wide = SegmentGrid {
        cols: 17,
        ..columns(210.0)
    };
    let mut nonfinite = columns(210.0);
    nonfinite.rects[1].width = f32::NAN;
    for grid in [one, short, wide, nonfinite] {
        assert!(
            k.set_owner_segments(2, Some(grid.clone())).is_err(),
            "{grid:?}"
        );
    }
}

#[test]
fn the_wire_and_the_parser_carry_a_segments_leaf() {
    // A segment's leaf reads back as written, its indices from 0 to 15 as written
    let parsed = |text: &str| crate::style::Dimension::parse_calc(text);
    let leaf = parsed("var(--exact-viewport-segment-bottom-15-0, 2px)").expect("a segment");
    let crate::style::Dimension::Compare(c) = leaf else {
        panic!("a tree: {leaf:?}");
    };
    let mut w = crate::wire::codec::Writer::new();
    c.encode(&mut w);
    let bytes = w.into_vec();
    let mut r = crate::wire::codec::Reader::new(&bytes);
    let read = crate::style::calc::Comparison::decode(&mut r, StyleId::PaddingTop);
    assert_eq!(read.ok(), Some(c));
    for name in [
        "bottom-16-0",
        "bottom-01-0",
        "middle-0-0",
        "width-0",
        "width-0-0-0",
    ] {
        let text = format!("var(--exact-viewport-segment-{name}, 2px)");
        assert_eq!(parsed(&text), None, "{name}");
    }
}

#[test]
fn a_box_given_a_block_gives_its_readers_its_segments() {
    // 3, in the owner 2, holds the reader 4; 3's own report applies while 3 holds a block of
    // its own, and 2's when it gives it back
    let mut ops = create(3..=4);
    ops.push(style(3, vec![], &[(StyleId::Height, "100")]));
    ops.push(pads(4, "--exact-viewport-segment-left-1-0"));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 844.0, ops);
    k.set_owner_segments(2, Some(columns(210.0))).unwrap();
    k.set_owner_segments(3, Some(columns(250.0))).unwrap();
    lay_out(&mut k);
    assert_eq!(top(&k, 4), 210.0);
    let block = block(BlockAxis::Is(390.0), BlockAxis::Is(100.0));
    k.set_host_block(3, Some(block)).unwrap();
    lay_out(&mut k);
    assert_eq!(top(&k, 4), 250.0);
    k.set_host_block(3, None).unwrap();
    lay_out(&mut k);
    assert_eq!(top(&k, 4), 210.0);
}

/// The document's two columns, the second at 200.
fn document_columns(k: &mut Kernel) {
    let rects = vec![rect(0.0, 0.0, 180.0, 844.0), rect(200.0, 0.0, 190.0, 844.0)];
    k.set_segments(2, 1, rects).unwrap();
}

#[test]
fn a_segment_beside_a_percentage_reads_its_holders() {
    // 3, in the owner 2, pads by 10% of its 390-point containing block and its holder's second
    // column: 249, and 46 once the owner lies on one segment, not the document's 239
    let mut ops = create(3..=3);
    let padding = "calc(10% + var(--exact-viewport-segment-left-1-0, 7px))";
    ops.push(style(3, vec![], &[(StyleId::PaddingTop, padding)]));
    ops.extend([children(1, &[2]), children(2, &[3])]);
    let mut k = owner(390.0, 844.0, ops);
    document_columns(&mut k);
    k.set_owner_segments(2, Some(columns(210.0))).unwrap();
    lay_out(&mut k);
    assert_eq!(top(&k, 3), 249.0);
    k.set_owner_segments(2, None).unwrap();
    lay_out(&mut k);
    assert_eq!(top(&k, 3), 46.0);
}

#[test]
fn a_box_that_takes_a_block_gives_its_readers_none_under_the_documents_segments() {
    // 4, below 3 outside every owner, reads the document's second column, 200; when 3 takes a
    // block and so becomes an owner that has reported none, 4 takes its fallback, and the
    // document's again when 3 gives it back
    let mut ops = create(3..=4);
    ops.push(style(3, vec![], &[(StyleId::Height, "100")]));
    ops.push(pads(4, "--exact-viewport-segment-left-1-0"));
    ops.extend([children(1, &[2, 3]), children(3, &[4])]);
    let mut k = owner(390.0, 844.0, ops);
    document_columns(&mut k);
    lay_out(&mut k);
    assert_eq!(top(&k, 4), 200.0);
    let block = block(BlockAxis::Is(390.0), BlockAxis::Is(100.0));
    k.set_host_block(3, Some(block)).unwrap();
    lay_out(&mut k);
    assert_eq!(top(&k, 4), 7.0);
    k.set_host_block(3, None).unwrap();
    lay_out(&mut k);
    assert_eq!(top(&k, 4), 200.0);
}

#[test]
fn a_reader_moved_into_another_owner_reads_its_segments() {
    // 4 moves from the owner 2 (210) into the owner 3 (250)
    let mut ops = create(3..=4);
    ops.push(pads(4, "--exact-viewport-segment-left-1-0"));
    ops.extend([children(1, &[2, 3]), children(2, &[4])]);
    let mut k = owner(390.0, 844.0, ops);
    let block = block(BlockAxis::Is(390.0), BlockAxis::Is(844.0));
    k.set_host_block(3, Some(block)).unwrap();
    k.set_owner_segments(2, Some(columns(210.0))).unwrap();
    k.set_owner_segments(3, Some(columns(250.0))).unwrap();
    lay_out(&mut k);
    assert_eq!(top(&k, 4), 210.0);
    k.apply(0, 2, &[children(2, &[]), children(3, &[4])])
        .unwrap();
    lay_out(&mut k);
    assert_eq!(top(&k, 4), 250.0);
}

#[test]
fn a_box_its_host_places_in_the_top_layer_gives_its_readers_no_segments() {
    // 3, in the owner 2, reads 210; when 2 joins the top layer keeping its block, its host
    // places it where the kernel is not told, so 3 takes its fallback, not the document's 200
    let mut ops = create(3..=3);
    ops.push(pads(3, "--exact-viewport-segment-left-1-0"));
    ops.extend([children(1, &[2]), children(2, &[3])]);
    let mut k = owner(390.0, 844.0, ops);
    document_columns(&mut k);
    k.set_owner_segments(2, Some(columns(210.0))).unwrap();
    lay_out(&mut k);
    assert_eq!(top(&k, 3), 210.0);
    k.apply(0, 2, &[popover(2)]).unwrap();
    lay_out(&mut k);
    assert_eq!(top(&k, 3), 7.0);
}

#[test]
fn every_field_of_a_grid_reads_and_one_with_no_fallback_is_invalid() {
    // A 2 × 2 grid: 3 to 6 pad by the second row's fields, and 7's width, which has no
    // fallback, is the segment's, then `auto` once the owner lies on one segment; no read
    // takes a round of the solve
    let mut ops = create(3..=7);
    let fields = [
        (3, "top-1-1"),
        (4, "bottom-0-1"),
        (5, "right-1-1"),
        (6, "height-0-1"),
    ];
    for (id, name) in fields {
        ops.push(pads(id, &format!("--exact-viewport-segment-{name}")));
    }
    let width = "var(--exact-viewport-segment-width-1-1)";
    ops.push(style(
        7,
        vec![],
        &[(StyleId::Width, width), (StyleId::Height, "10")],
    ));
    ops.extend([children(1, &[2]), children(2, &[3, 4, 5, 6, 7])]);
    let mut k = owner(390.0, 844.0, ops);
    let grid = SegmentGrid {
        cols: 2,
        rows: 2,
        rects: vec![
            rect(0.0, 0.0, 190.0, 400.0),
            rect(210.0, 0.0, 180.0, 400.0),
            rect(0.0, 420.0, 190.0, 424.0),
            rect(210.0, 420.0, 180.0, 424.0),
        ],
    };
    k.set_owner_segments(2, Some(grid)).unwrap();
    lay_out(&mut k);
    let tops = [3, 4, 5, 6].map(|id| top(&k, id));
    assert_eq!(tops, [420.0, 844.0, 390.0, 424.0]);
    assert_eq!(frame(&k, 7).2, 180.0);
    assert_eq!(k.arena.observations.rounds, 0);
    k.set_owner_segments(2, None).unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 7).2, 390.0, "an invalid width is `auto`");
}

#[test]
fn a_host_that_starts_or_stops_placing_a_top_layer_box_moves_its_readers() {
    // 3, outside every owner, is a popover holding 4, which reads the document's second
    // column, 200, under the block the kernel implies; once its host gives it a block and
    // places it, where the kernel is not told, 4 takes its fallback, and the document's
    // again when the host gives the block back
    let mut ops = create(3..=4);
    ops.extend([popover(3), pads(4, "--exact-viewport-segment-left-1-0")]);
    ops.extend([children(1, &[2, 3]), children(3, &[4])]);
    let mut k = owner(390.0, 844.0, ops);
    document_columns(&mut k);
    lay_out(&mut k);
    assert_eq!(top(&k, 4), 200.0);
    let given = block(BlockAxis::Is(200.0), BlockAxis::Is(100.0));
    k.set_host_block(3, Some(given)).unwrap();
    lay_out(&mut k);
    assert_eq!(top(&k, 4), 7.0);
    k.set_host_block(3, None).unwrap();
    lay_out(&mut k);
    assert_eq!(top(&k, 4), 200.0);
}

/// A fitted route at the foot of a 900-point window with a hinge at 300 to 312: each candidate's allocation is its
/// value tall, its update the hinge's two rows clipped to it.
fn at_the_foot(value: f32) -> FitCandidate {
    let top = 900.0 - value;
    let upper = (300.0 - top).max(0.0);
    let segments = (upper > 0.0).then(|| SegmentGrid {
        cols: 1,
        rows: 2,
        rects: vec![
            rect(0.0, 0.0, 390.0, upper),
            rect(0.0, upper + 12.0, 390.0, value - upper - 12.0),
        ],
    });
    FitCandidate {
        block: block(BlockAxis::Is(390.0), BlockAxis::Is(value)),
        update: OwnerUpdate {
            segments,
            ..OwnerUpdate::default()
        },
        covers: Vec::new(),
        below: 0.0,
    }
}

#[test]
fn a_waiting_route_settles_its_fitted_value_in_a_private_copy() {
    // 3, a route in 2 that waits for its block, holds 4, `calc(660px + var(--exact-viewport-segment-height-0-0)
    // * 0.5)` tall: from the window's 900 points, its value settles where the upper segment it reads leaves it as tall
    // as its allocation, 720 (660 plus half of 120). The kernel keeps it waiting, with no block or frame
    let mut ops = create(3..=4);
    let height = "calc(660px + var(--exact-viewport-segment-height-0-0, 0px) * 0.5)";
    ops.push(style(4, vec![], &[(StyleId::Height, height)]));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let limits = FitLimits {
        seed: 900.0,
        most: 900.0,
        pixel: 1.0 / 3.0,
        invariant: true,
    };
    let fit = k
        .solve_owner_fit(3, limits, &mut |v| Some(at_the_foot(v)))
        .unwrap();
    assert!(fit.settled, "{fit:?}");
    assert!((fit.value - 720.0).abs() <= 1.0 / 6.0, "{fit:?}");
    assert!(fit.rounds > 2 && fit.rounds <= 24, "{fit:?}");
    assert_eq!(k.host_block(3), None);
    lay_out(&mut k);
    assert!(
        k.laid_out_frame(k.node(3).unwrap().key).is_none(),
        "it still waits"
    );
}

#[test]
fn a_fitted_sheet_over_a_fold_with_a_grabber_settles_at_768_in_816() {
    // V7: 900-point fixture, horizontal hinge 300..312, 48-point top band (grabber),
    // no foot, content `calc(660px + var(--exact-viewport-segment-height-0-0) * 0.5)`:
    // at 816 allocation the upper segment is 300 - (900 - 816) = 216, content is
    // 660 + 108 = 768, and 768 + 48 = 816 (LLP 1123 D7, V7).
    let mut ops = create(3..=4);
    let height = "calc(660px + var(--exact-viewport-segment-height-0-0, 0px) * 0.5)";
    ops.push(style(4, vec![], &[(StyleId::Height, height)]));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let limits = FitLimits {
        seed: 900.0,
        most: 900.0,
        pixel: 1.0 / 3.0,
        invariant: true,
    };
    let fit = k
        .solve_owner_fit(3, limits, &mut |v| {
            let mut c = at_the_foot(v);
            c.update.band = Some([48.0, 0.0, 0.0, 0.0]);
            Some(c)
        })
        .unwrap();
    assert!(fit.settled, "{fit:?}");
    assert!((fit.value - 816.0).abs() <= 1.0 / 6.0, "{fit:?}");
    let mut c = at_the_foot(fit.value);
    c.update.band = Some([48.0, 0.0, 0.0, 0.0]);
    k.set_host_block(3, Some(c.block)).unwrap();
    k.update_owner(3, c.update).unwrap();
    k.adopt_fit(fit.carry);
    lay_out(&mut k);
    assert!(
        (frame(&k, 3).3 - 768.0).abs() <= 1.0 / 6.0,
        "{:?}",
        frame(&k, 3)
    );
    assert!(
        (frame(&k, 4).3 - 768.0).abs() <= 1.0 / 6.0,
        "{:?}",
        frame(&k, 4)
    );
    assert_eq!(k.host_block_size(3), Some((390.0, 816.0)));
}

#[test]
fn a_fitted_route_that_reads_nothing_of_its_owner_takes_its_first_measurement() {
    // 4 is 500 points tall whatever its allocation: one candidate decides it
    let mut ops = create(3..=4);
    ops.push(style(4, vec![], &[(StyleId::Height, "500")]));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let limits = FitLimits {
        seed: 900.0,
        most: 900.0,
        pixel: 1.0 / 3.0,
        invariant: true,
    };
    let fit = k
        .solve_owner_fit(3, limits, &mut |v| Some(at_the_foot(v)))
        .unwrap();
    assert_eq!(
        (fit.value, fit.settled, fit.rounds),
        (500.0, true, 1),
        "{fit:?}"
    );
}

#[test]
fn a_fitted_route_whose_author_gives_its_height_a_length_keeps_it() {
    // 3's author makes it 400 points tall around a 100-point child, then 50% tall: a length stands, and a percentage
    // is of the sheet's 900-point maximum, in the measure and in the layout of the block a sheet at its fitted stop
    // publishes, at most that maximum tall (LLP 1115.002 D8.2)
    for (height, value) in [("400", 400.0), ("50%", 450.0)] {
        let mut ops = create(3..=4);
        ops.push(style(3, vec![], &[(StyleId::Height, height)]));
        ops.push(style(4, vec![], &[(StyleId::Height, "100")]));
        ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
        let mut k = owner(390.0, 900.0, ops);
        assert!(k.set_pending(3, true).unwrap());
        lay_out(&mut k);
        let limits = FitLimits {
            seed: 900.0,
            most: 900.0,
            pixel: 1.0,
            invariant: true,
        };
        // Each candidate's block is at most the maximum, as a sheet at its fitted stop is
        let published = block(BlockAxis::Is(390.0), BlockAxis::AtMost(900.0));
        let fit = k
            .solve_owner_fit(3, limits, &mut |v| {
                Some(FitCandidate {
                    block: published,
                    ..at_the_foot(v)
                })
            })
            .unwrap();
        assert_eq!(fit.value, value, "{height}: {fit:?}");
        k.set_host_block(3, Some(published)).unwrap();
        lay_out(&mut k);
        assert_eq!(k.node(3).unwrap().frame.height, value, "{height}");
    }
}

#[test]
fn a_fitted_value_rounds_up_and_its_uncapped_value_does_not() {
    // 4 is 200.4 points tall: its value is 201, held whole, and the value a terminal `fit-content` weighs its stops by
    // stays 200.4
    let mut ops = create(3..=4);
    ops.push(style(4, vec![], &[(StyleId::Height, "200.4")]));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let limits = FitLimits {
        seed: 900.0,
        most: 900.0,
        pixel: 1.0,
        invariant: true,
    };
    let fit = k
        .solve_owner_fit(3, limits, &mut |v| Some(at_the_foot(v)))
        .unwrap();
    assert_eq!(fit.value, 201.0, "{fit:?}");
    assert!((fit.natural - 200.4).abs() < 1e-3, "{fit:?}");
}

#[test]
fn a_fitted_routes_root_fills_its_width_when_measured() {
    // 3 is in flow with an automatic width, and 4 is as wide as it and half as tall: 3 fills the sheet's 390 points
    // when measured, as in its layout, so 4 is 195 tall (LLP 1115.002 D8.2)
    let mut ops = create(3..=4);
    ops.push(style(
        4,
        vec![],
        &[(StyleId::Width, "100%"), (StyleId::AspectRatio, "2")],
    ));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let limits = FitLimits {
        seed: 900.0,
        most: 900.0,
        pixel: 1.0,
        invariant: true,
    };
    let published = block(BlockAxis::Is(390.0), BlockAxis::AtMost(900.0));
    let fit = k
        .solve_owner_fit(3, limits, &mut |v| {
            Some(FitCandidate {
                block: published,
                ..at_the_foot(v)
            })
        })
        .unwrap();
    assert_eq!(fit.value, 195.0, "{fit:?}");
}

#[test]
fn a_fit_that_ends_at_the_bound_spends_no_more_rounds_on_its_publication() {
    // Under the route 3, 6 sits beside a 60-point box in a 100-point wrapping row pulled up into the route's band, as
    // wide as 30 points plus twice its top overlap: past 5 it wraps below the 20-point band and back on the first line it overlaps 20, so it has no
    // fixed point (`a_reader_with_no_fixed_point_is_left_unsettled`). The fit spends D9's rounds on it, and the
    // publication's layout, going on from the round the fit ended at, spends none on it and leaves it unsettled, while 7,
    // outside the route, 10 points tall plus its top overlap of the page's 20-point band, which comes with the
    // publication, takes its own rounds
    // (LLP 1123 D7)
    let width = Node::Sum(vec![
        px(30.0),
        Node::Product(vec![number(2.0), observed(Edge::Top, None)]),
    ]);
    let mut ops = create(3..=7);
    let grows = Node::Sum(vec![px(10.0), observed(Edge::Top, None)]);
    ops.push(style(7, vec![(StyleId::Height, grows)], &[]));
    ops.push(style(
        4,
        vec![],
        &[
            (StyleId::Display, "flex"),
            (StyleId::FlexWrap, "wrap"),
            (StyleId::Width, "100"),
            (StyleId::MarginTop, "-20"),
        ],
    ));
    ops.push(style(
        5,
        vec![],
        &[
            (StyleId::Width, "60"),
            (StyleId::Height, "50"),
            (StyleId::FlexShrink, "0"),
        ],
    ));
    ops.push(style(
        6,
        vec![(StyleId::Width, width)],
        &[(StyleId::Height, "50"), (StyleId::FlexShrink, "0")],
    ));
    ops.extend([
        children(1, &[2]),
        children(2, &[7, 3]),
        children(3, &[4]),
        children(4, &[5, 6]),
    ]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let published = block(BlockAxis::Is(390.0), BlockAxis::AtMost(900.0));
    let candidate = |v: f32| {
        Some(FitCandidate {
            block: published,
            update: OwnerUpdate {
                band: Some([20.0, 0.0, 0.0, 0.0]),
                ..OwnerUpdate::default()
            },
            ..at_the_foot(v)
        })
    };
    let limits = FitLimits {
        seed: 900.0,
        most: 900.0,
        pixel: 1.0,
        invariant: true,
    };
    let fit = k.solve_owner_fit(3, limits, &mut |v| candidate(v)).unwrap();
    assert!(!fit.settled && fit.rounds >= MAX_ROUNDS, "{fit:?}");
    k.update_owner(3, candidate(fit.value).unwrap().update)
        .unwrap();
    k.set_host_block(3, Some(published)).unwrap();
    k.adopt_fit(fit.carry);
    k.update_owner(
        2,
        OwnerUpdate {
            band: Some([20.0, 0.0, 0.0, 0.0]),
            ..OwnerUpdate::default()
        },
    )
    .unwrap();
    lay_out(&mut k);
    assert!(k.arena.observations.rounds > 0);
    assert_eq!(k.node(7).unwrap().frame.height, 30.0);
    assert_eq!(k.safe_area_unsettled(), vec![6]);
}

#[test]
fn a_fit_refuses_limits_and_candidates_it_cannot_measure() {
    let mut ops = create(3..=4);
    ops.push(style(4, vec![], &[(StyleId::Height, "100")]));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let limits = FitLimits {
        seed: 900.0,
        most: 900.0,
        pixel: 1.0,
        invariant: true,
    };
    let nan = FitLimits {
        most: f32::NAN,
        ..limits
    };
    assert!(k
        .solve_owner_fit(3, nan, &mut |v| Some(at_the_foot(v)))
        .is_err());
    let below = |v: f32| {
        Some(FitCandidate {
            below: f32::NAN,
            ..at_the_foot(v)
        })
    };
    assert!(k.solve_owner_fit(3, limits, &mut |v| below(v)).is_err());
}

#[test]
fn a_fit_reaches_a_maximum_between_whole_points() {
    // 4 is 800 points tall, past a maximum of 742⅓ points, as a 3x screen's can be: from a 300-point first candidate
    // the fit takes that maximum as measured, not the whole point below it
    let mut ops = create(3..=4);
    ops.push(style(4, vec![], &[(StyleId::Height, "800")]));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let most = 742.0 + 1.0 / 3.0;
    let limits = FitLimits {
        seed: 300.0,
        most,
        pixel: 1.0,
        invariant: false,
    };
    let fit = k
        .solve_owner_fit(3, limits, &mut |v| Some(at_the_foot(v)))
        .unwrap();
    assert_eq!((fit.value, fit.settled), (most, true), "{fit:?}");
}

#[test]
fn a_fit_clamped_to_a_fractional_maximum_on_a_later_round_keeps_the_maximum() {
    // 4's height is 620 plus the upper segment (`value - 600`), so every candidate below the maximum has a constant
    // +20 residual: candidate 1 (700) substitutes 720, and candidate 2 (720) takes the secant's slope-1 jump to the
    // fractional maximum 742⅓, which stays 742⅓ rather than rounding down to 742
    let mut ops = create(3..=4);
    let height = "calc(620px + var(--exact-viewport-segment-height-0-0, 0px))";
    ops.push(style(4, vec![], &[(StyleId::Height, height)]));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let most = 742.0 + 1.0 / 3.0;
    let limits = FitLimits {
        seed: 700.0,
        most,
        pixel: 1.0,
        invariant: false,
    };
    let fit = k
        .solve_owner_fit(3, limits, &mut |v| Some(at_the_foot(v)))
        .unwrap();
    assert_eq!((fit.value, fit.settled), (most, true), "{fit:?}");
}

#[test]
fn a_fitted_sheets_adopted_whole_taker_keeps_whole_on_publication() {
    // 3 is a baseline-aligned row under a 47-point top band: 4 ignores top with 16-point top padding and 10-point
    // height beside 5 (20-point height). Filling 4's padding drops its baseline and moves it clear of the band, so
    // the fit leaves 4 keeping its padding whole; adopting that carry on publication skips `reopen_whole` once,
    // spending 0 solve rounds instead of replaying take and release, and a later edit reopens it normally
    let mut ops = create(3..=5);
    ops.push(style(
        3,
        vec![],
        &[
            (StyleId::Display, "flex"),
            (StyleId::AlignItems, "baseline"),
        ],
    ));
    ops.push(style(
        4,
        vec![],
        &[
            (StyleId::SafeAreaIgnore, "container top"),
            (StyleId::PaddingTop, "16"),
            (StyleId::Height, "10"),
        ],
    ));
    ops.push(style(5, vec![], &[(StyleId::Height, "20")]));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4, 5])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let published = block(BlockAxis::Is(390.0), BlockAxis::AtMost(900.0));
    let update = OwnerUpdate {
        band: Some([47.0, 0.0, 0.0, 0.0]),
        ..OwnerUpdate::default()
    };
    let limits = FitLimits {
        seed: 900.0,
        most: 900.0,
        pixel: 1.0,
        invariant: true,
    };
    let fit = k
        .solve_owner_fit(3, limits, &mut |v| {
            Some(FitCandidate {
                block: published,
                update: update.clone(),
                ..at_the_foot(v)
            })
        })
        .unwrap();
    assert!(fit.settled, "{fit:?}");
    assert!(!fit.carry.is_empty());
    k.set_host_block(3, Some(published)).unwrap();
    k.update_owner(3, update).unwrap();
    assert!(k.adopt_fit(fit.carry));
    lay_out(&mut k);
    let slot4 = k.arena.slot_of(4).unwrap();
    assert_eq!(k.arena.observations.rounds, 0);
    assert_eq!(
        k.arena.observations.taken(slot4).map(|t| t.whole),
        Some([true, false, false, false])
    );
    assert_eq!((frame(&k, 4).1, frame(&k, 4).3), (0.0, 73.0));
    // A subsequent edit dirtying 3 reopens `whole` normally, since `adopted` drained on publication
    k.apply(0, 2, &[style(4, vec![], &[(StyleId::PaddingTop, "0")])])
        .unwrap();
    lay_out(&mut k);
    assert_eq!(k.arena.observations.taken(slot4), None);
}

#[test]
fn adopt_fit_skips_starts_for_an_empty_carry_from_a_fit() {
    let mut ops = create(3..=4);
    ops.push(style(4, vec![], &[(StyleId::Height, "100")]));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let limits = FitLimits {
        seed: 900.0,
        most: 900.0,
        pixel: 1.0,
        invariant: true,
    };
    let fit = k
        .solve_owner_fit(3, limits, &mut |v| Some(at_the_foot(v)))
        .unwrap();
    assert!(fit.settled && fit.rounds == 1 && fit.carry.is_empty());
    // A real carry from `solve_owner_fit` carries `key: Some` and `rounds == 1`, yet holds nothing
    // to adopt, so `adopt_fit` returns false and inserts no start round (LLP 1123 D7)
    assert!(!k.adopt_fit(fit.carry));
    assert_eq!(k.pending_fit_starts(), 0);
}

#[test]
fn reads_under_ignores_an_unrelated_bar_outside_the_fitted_route() {
    // A bar parent outside the fitted route must not forfeit the route's single-measurement path
    let mut ops = create(3..=6);
    ops.push(style(4, vec![], &[(StyleId::Height, "100")]));
    ops.push(style(
        6,
        vec![],
        &[(StyleId::SafeAreaBar, "bottom"), (StyleId::Height, "40")],
    ));
    ops.extend([
        children(1, &[2, 5]),
        children(2, &[3]),
        children(3, &[4]),
        children(5, &[6]),
    ]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let limits = FitLimits {
        seed: 900.0,
        most: 900.0,
        pixel: 1.0,
        invariant: true,
    };
    let fit = k
        .solve_owner_fit(3, limits, &mut |v| Some(at_the_foot(v)))
        .unwrap();
    assert!(fit.settled);
    assert_eq!(fit.value, 100.0);
    assert_eq!(fit.rounds, 1);
}

#[test]
fn a_fitted_sheet_settles_at_a_fractional_maximum_from_a_nearby_seed() {
    // A whole-point seed 1/3 point below a fractional maximum (742 vs 742 1/3) must advance to the
    // maximum rather than settling 1/3 point short with its content clipped (LLP 1123 D7)
    let mut ops = create(3..=4);
    ops.push(style(
        4,
        vec![],
        &[(
            StyleId::Height,
            "calc(800px + var(--exact-viewport-segment-height-0-0, 0px))",
        )],
    ));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let most = 742.0 + 1.0 / 3.0;
    let limits = FitLimits {
        seed: 742.0,
        most,
        pixel: 1.0,
        invariant: false,
    };
    let mut seen = Vec::new();
    let fit = k
        .solve_owner_fit(3, limits, &mut |v| {
            seen.push(v);
            Some(at_the_foot(v))
        })
        .unwrap();
    assert!(fit.settled, "{fit:?} {seen:?}");
    assert!((fit.value - most).abs() < 1e-4, "{fit:?} vs {most}");
    assert_eq!(seen.len(), 2, "{seen:?}");
}

#[test]
fn a_failing_layout_clears_adopted_fit_state_and_starts() {
    let mut ops = create(3..=4);
    ops.push(style(
        4,
        vec![],
        &[
            (StyleId::SafeAreaIgnore, "container top"),
            (StyleId::PaddingTop, "25"),
            (StyleId::Height, "10"),
        ],
    ));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let published = block(BlockAxis::Is(390.0), BlockAxis::AtMost(900.0));
    let update = OwnerUpdate {
        band: Some([47.0, 0.0, 0.0, 0.0]),
        ..OwnerUpdate::default()
    };
    let limits = FitLimits {
        seed: 900.0,
        most: 900.0,
        pixel: 1.0,
        invariant: true,
    };
    let fit = k
        .solve_owner_fit(3, limits, &mut |v| {
            Some(FitCandidate {
                block: published,
                update: update.clone(),
                ..at_the_foot(v)
            })
        })
        .unwrap();
    assert!(k.adopt_fit(fit.carry));
    assert_eq!(k.pending_fit_starts(), 1);
    assert!(k
        .compute_layout(1, Offer::definite(f32::NAN, 900.0))
        .is_err());
    assert_eq!(k.pending_fit_starts(), 0);
    assert!(k.arena.observations.takings.adopted.is_empty());
}

#[path = "step_fit_tests.rs"]
mod step_fit;
