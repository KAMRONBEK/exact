//! A content owner's root laid out in its content root: its allocation less
//! the band its host clears (LLP 1123 D3), and the edges its root takes
//! (D4).
use super::*;
use crate::{PropId, PropValue};

/// The owner 2, whose root clears its band and has the rows `root`,
/// holding 3, which pads its top by its own observation.
fn clearing(root: &[(StyleId, &str)]) -> Kernel {
    let mut rows = vec![(StyleId::SafeAreaIgnore, "none")];
    rows.extend_from_slice(root);
    let pad = vec![(StyleId::PaddingTop, observed(Edge::Top, None))];
    let mut ops = create(3..=3);
    ops.push(style(2, vec![], &rows));
    ops.push(style(3, pad, &[(StyleId::Height, "10")]));
    ops.extend([children(1, &[2]), children(2, &[3])]);
    owner(390.0, 844.0, ops)
}

const BAND: [f32; 4] = [47.0, 10.0, 34.0, 20.0];

#[test]
fn an_owners_root_is_laid_out_in_its_allocation_less_its_band() {
    let mut k = clearing(&[
        (StyleId::Width, "100%"),
        (StyleId::Height, "100%"),
        (StyleId::PaddingLeft, "16"),
        (StyleId::PaddingRight, "16"),
    ]);
    // D3's example: 83 cleared at the bottom of 844 leaves a `height: 100%`
    // root 761 tall, and a `content-box` root's padding overflows its width
    // by 32, as anywhere
    k.set_owner_band(2, Some([0.0, 0.0, 83.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2), (0.0, 0.0, 422.0, 761.0));
    // The root sits inside a band on every edge, and the box in it, clear
    // of the band, observes 0: padding by its observation pads nothing
    k.set_owner_band(2, Some(BAND), &[]).unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2), (20.0, 47.0, 392.0, 763.0));
    assert_eq!((frame(&k, 3).1, top(&k, 3)), (47.0, 0.0));
    assert_eq!(k.host_block_size(2), Some((390.0, 844.0)));
    // A host weighing another block measures what layout would give
    let measured = k.measure_block(2, block(BlockAxis::Is(390.0), BlockAxis::Is(600.0)));
    assert_eq!(measured.unwrap().border, (392.0, 519.0));
    // A band that moves the content root without resizing it moves the
    // root's subtree with it
    k.set_owner_band(2, Some([57.0, 10.0, 24.0, 20.0]), &[])
        .unwrap();
    lay_out(&mut k);
    assert_eq!((frame(&k, 2).1, frame(&k, 3).1), (57.0, 57.0));
    // An unavailable band clears nothing, nor does a band once the block
    // is given back, the root laid out in the document again
    k.set_owner_band(2, None, &[]).unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2), (0.0, 0.0, 422.0, 844.0));
    k.set_owner_band(2, Some(BAND), &[]).unwrap();
    k.set_host_block(2, None).unwrap();
    lay_out(&mut k);
    assert_eq!((frame(&k, 2).0, frame(&k, 2).1), (0.0, 0.0));
}

#[test]
fn an_absolute_child_can_overlap_a_band_its_route_clears() {
    let mut k = clearing(&[
        (StyleId::PositionType, "relative"),
        (StyleId::Height, "100%"),
    ]);
    k.set_owner_band(2, Some([0.0, 0.0, 34.0, 0.0]), &[])
        .unwrap();
    k.apply(
        0,
        2,
        &[style(
            3,
            vec![(StyleId::PaddingBottom, observed(Edge::Bottom, None))],
            &[
                (StyleId::PositionType, "absolute"),
                (StyleId::Bottom, "-12"),
            ],
        )],
    )
    .unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2).3, 810.0);
    let (_, y, _, height) = frame(&k, 3);
    assert_eq!(y + height, 822.0);
    assert_eq!(k.observation(3).unwrap()[2], Some(12.0));
}

#[test]
fn a_root_is_not_cleared_where_it_takes_its_container_region() {
    let mut k = clearing(&[(StyleId::Height, "100%")]);
    k.set_owner_band(2, Some(BAND), &[]).unwrap();
    // `end` is the inline end under the direction the root inherits
    let ops = [
        style(1, vec![], &[(StyleId::Direction, "rtl")]),
        style(2, vec![], &[(StyleId::SafeAreaIgnore, "container end")]),
    ];
    k.apply(0, 2, &ops).unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2), (0.0, 47.0, 380.0, 763.0));
    let mut txn = 2;
    let mut takes = |k: &mut Kernel, ignore: &str, direction: &str| {
        txn += 1;
        let rows = [
            (StyleId::SafeAreaIgnore, ignore),
            (StyleId::Direction, direction),
        ];
        k.apply(0, txn, &[style(2, vec![], &rows)]).unwrap();
        lay_out(k);
        frame(k, 2)
    };
    assert_eq!(takes(&mut k, "none", "ltr"), (20.0, 47.0, 360.0, 763.0));
    assert_eq!(takes(&mut k, "container", "ltr"), (0.0, 0.0, 390.0, 844.0));
    // Naming no region takes both, and the keyboard's leaves the band
    let top = (20.0, 0.0, 360.0, 810.0);
    assert_eq!(takes(&mut k, "container top", "ltr"), top);
    assert_eq!(takes(&mut k, "top", "ltr"), top);
    assert_eq!(takes(&mut k, "keyboard", "ltr"), (20.0, 47.0, 360.0, 763.0));
    // `start` is the inline start: the left, or under `rtl` the right
    let start = takes(&mut k, "container start", "ltr");
    assert_eq!(start, (0.0, 47.0, 380.0, 763.0));
    let start = takes(&mut k, "container start", "rtl");
    assert_eq!(start, (20.0, 47.0, 370.0, 763.0));
    // An ignore on the root applies to its content root, whatever the root's
    // size: half of what is left once the bottom is not cleared
    let rows = [(StyleId::Height, "50%")];
    k.apply(0, 20, &[style(2, vec![], &rows)]).unwrap();
    let half = takes(&mut k, "container bottom", "ltr");
    assert_eq!(half, (20.0, 47.0, 360.0, 398.5));
}

#[test]
fn a_band_change_owes_a_layout_where_it_moves_the_content_root() {
    // No box reads an observation, and the root takes the top
    let rows = [
        (StyleId::SafeAreaIgnore, "container top"),
        (StyleId::Height, "100%"),
    ];
    let mut k = owner(
        390.0,
        844.0,
        vec![children(1, &[2]), style(2, vec![], &rows)],
    );
    let band = |k: &mut Kernel, band| k.set_owner_band(2, Some(band), &[]).unwrap();
    assert!(!band(&mut k, [47.0, 0.0, 0.0, 0.0]), "a taken edge");
    lay_out(&mut k);
    assert!(band(&mut k, [47.0, 0.0, 34.0, 0.0]), "a cleared edge");
    // A measure waits for that layout, which restyles the block
    let whole = block(BlockAxis::Is(390.0), BlockAxis::Is(844.0));
    assert!(k.measure_block(2, whole).is_err());
    lay_out(&mut k);
    assert_eq!(frame(&k, 2), (0.0, 0.0, 390.0, 810.0));
    assert_eq!(k.measure_block(2, whole).unwrap().used, (390.0, 844.0));
    // A band that moves the root without resizing it, where no reader's
    // layout changes, still places it anew
    band(&mut k, [47.0, 10.0, 34.0, 20.0]);
    lay_out(&mut k);
    band(&mut k, [47.0, 20.0, 34.0, 10.0]);
    lay_out(&mut k);
    assert_eq!(frame(&k, 2), (10.0, 0.0, 360.0, 810.0));
}

#[test]
fn a_sheets_content_root_leaves_its_band_inside_its_maximum() {
    let mut k = clearing(&[(StyleId::Height, "300")]);
    let sheet = |most| block(BlockAxis::Is(390.0), BlockAxis::AtMost(most));
    k.set_host_block(2, Some(sheet(800.0))).unwrap();
    k.set_owner_band(2, Some([0.0, 0.0, 34.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);
    // The sheet is as tall as its content and the band below it
    assert_eq!(k.host_block_size(2), Some((390.0, 334.0)));
    // Content taller than the maximum stops at the maximum less the band
    let rows = [(StyleId::Height, "900")];
    k.apply(0, 2, &[style(2, vec![], &rows)]).unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2).3, 766.0);
    assert_eq!(k.host_block_size(2), Some((390.0, 800.0)));
    // A deeper band lowers that ceiling
    k.set_owner_band(2, Some([0.0, 0.0, 50.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2).3, 750.0);
    // A host weighing another maximum measures what layout would give
    let measured = k.measure_block(2, sheet(600.0)).unwrap();
    assert_eq!(
        (measured.used, measured.border),
        ((390.0, 600.0), (390.0, 550.0))
    );
}

#[test]
fn a_top_layer_box_is_no_owner_and_is_not_cleared() {
    // The popover 3, under a band reported for it
    let rows = [(StyleId::Width, "50"), (StyleId::Height, "10")];
    let mut ops = create(3..=3);
    ops.extend([style(3, vec![], &rows), popover(3)]);
    ops.extend([children(1, &[2]), children(2, &[3])]);
    let mut k = owner(390.0, 844.0, ops);
    k.set_owner_band(3, Some(BAND), &[]).unwrap();
    lay_out(&mut k);
    // Its block is the viewport the kernel implies, no host's
    assert_eq!(frame(&k, 3), (0.0, 0.0, 50.0, 10.0));
    let given = block(BlockAxis::Is(100.0), BlockAxis::Is(100.0));
    k.set_host_block(3, Some(given)).unwrap();
    lay_out(&mut k);
    assert!(k.is_top_layer(3));
    assert_eq!(frame(&k, 3), (0.0, 0.0, 50.0, 10.0));
}

#[test]
fn a_fitted_block_and_a_width_maximum_hold_their_band() {
    // The root asks for 500 by 300, in a width at most 300 and a fitted height
    let mut k = clearing(&[(StyleId::Width, "500"), (StyleId::Height, "300")]);
    let fitted = block(BlockAxis::AtMost(300.0), BlockAxis::Fit(844.0));
    k.set_host_block(2, Some(fitted)).unwrap();
    k.set_owner_band(2, Some(BAND), &[]).unwrap();
    lay_out(&mut k);
    // Its width stops at the maximum less the band, its authored height
    // stands, and the block holds the band around both
    assert_eq!(frame(&k, 2), (20.0, 47.0, 270.0, 300.0));
    assert_eq!(k.host_block_size(2), Some((300.0, 381.0)));
    // In a region its authored width stands; a percentage margin is of the
    // content root's width
    let region = block(BlockAxis::Region(300.0), BlockAxis::Fit(844.0));
    k.set_host_block(2, Some(region)).unwrap();
    let rows = [(StyleId::MarginLeft, "10%")];
    k.apply(0, 2, &[style(2, vec![], &rows)]).unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2), (47.0, 47.0, 500.0, 300.0));
    assert_eq!(k.host_block_size(2), Some((557.0, 381.0)));
}

#[test]
fn a_root_its_own_placement_sets_in_clears_only_what_it_does_not() {
    // A route set off past an 80-point column beside it, whose host's band holds that column, as UIKit
    // gives a view the safe area its own frame overlaps: it lies where its inset puts it, not past the band
    // and the inset both, and past the band where the band is deeper
    let inset = |rows: &[(StyleId, &str)]| {
        let mut all = vec![
            (StyleId::PositionType, "absolute"),
            (StyleId::Top, "0"),
            (StyleId::Right, "0"),
            (StyleId::Bottom, "0"),
        ];
        all.extend_from_slice(rows);
        clearing(&all)
    };
    let left = |k: &mut Kernel, band: f32| {
        k.set_owner_band(2, Some([47.0, 0.0, 34.0, band]), &[])
            .unwrap();
        lay_out(k);
        frame(k, 2).0
    };
    let mut k = inset(&[(StyleId::Left, "80")]);
    assert_eq!((left(&mut k, 80.0), frame(&k, 2).2), (80.0, 310.0));
    assert_eq!(k.root_offsets(), vec![(2, [0.0, 0.0, 0.0, 80.0])]);
    assert_eq!(left(&mut k, 100.0), 100.0);
    // `fixed` is absolutely positioned too; a margin places it with the inset; a negative sum places
    // nothing, and a percentage, which reads the content root, places nothing either
    for (rows, at) in [
        (
            &[(StyleId::PositionType, "fixed"), (StyleId::Left, "80")][..],
            80.0,
        ),
        (
            &[(StyleId::Left, "60"), (StyleId::MarginLeft, "20")][..],
            80.0,
        ),
        (&[(StyleId::Left, "-20")][..], 60.0),
        (&[(StyleId::Left, "20%")][..], 80.0 + 0.2 * (390.0 - 80.0)),
    ] {
        let mut k = inset(rows);
        assert_eq!(left(&mut k, 80.0), at, "{rows:?}");
    }
    // A root its own width fixes, pinned at its left, lies 80 in from the right edge with nothing
    // cleared: a right band of 80 moves it nowhere and its placement stays as the band comes and goes
    let mut k = clearing(&[
        (StyleId::PositionType, "absolute"),
        (StyleId::Left, "0"),
        (StyleId::Width, "310"),
    ]);
    for band in [0.0, 80.0, 0.0] {
        k.set_owner_band(2, Some([0.0, band, 0.0, 0.0]), &[])
            .unwrap();
        lay_out(&mut k);
        assert_eq!(frame(&k, 2).0 + frame(&k, 2).2, 310.0, "{band}");
        assert_eq!(k.root_offsets(), vec![(2, [0.0, 80.0, 0.0, 0.0])], "{band}");
    }
    // In flow, a margin sets the root in as an inset does, and an automatic width stretches between them
    let mut k = clearing(&[(StyleId::MarginLeft, "80"), (StyleId::Height, "100%")]);
    assert_eq!(left(&mut k, 80.0), 80.0);
    // A root in flow is not placed by its bottom margin, which a fixed or percentage height overflows: it
    // clears the band whole
    let mut k = clearing(&[(StyleId::Height, "100%"), (StyleId::MarginBottom, "16")]);
    k.set_owner_band(2, Some([0.0, 0.0, 34.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2).3, 844.0 - 34.0);
}

#[test]
fn a_root_set_in_keeps_its_subtree_out_of_the_band_it_clears() {
    // The scroller 3 fills a root set 80 points in from its block's left: beside an 80-point band it
    // reaches nothing under it (D13), and beside a 100-point band only the 20 points the root clears
    let mut ops = create(3..=3);
    let set_in = [
        (StyleId::SafeAreaIgnore, "none"),
        (StyleId::PositionType, "absolute"),
        (StyleId::Top, "0"),
        (StyleId::Right, "0"),
        (StyleId::Bottom, "0"),
        (StyleId::Left, "80"),
    ];
    ops.push(style(2, vec![], &set_in));
    let fills = [
        (StyleId::OverflowY, "scroll"),
        (StyleId::Width, "100%"),
        (StyleId::Height, "100%"),
    ];
    ops.push(style(3, vec![], &fills));
    ops.extend([children(1, &[2]), children(2, &[3])]);
    let mut k = owner(390.0, 844.0, ops);
    let reach = |k: &mut Kernel, left: f32| {
        k.set_owner_band(2, Some([0.0, 0.0, 0.0, left]), &[])
            .unwrap();
        lay_out(k);
        k.scroll_terms(k.arena.key(slot(k, 3))).unwrap().reach[3]
    };
    assert_eq!(reach(&mut k, 80.0), 0.0);
    assert_eq!(reach(&mut k, 100.0), 20.0);
}

#[test]
fn a_block_that_sizes_the_root_or_a_row_that_moves_with_the_band_places_nothing_past_it() {
    // A block that fills its root's width gives way to no end inset: the right band is cleared whole
    let mut k = clearing(&[
        (StyleId::PositionType, "absolute"),
        (StyleId::Left, "0"),
        (StyleId::Right, "80"),
    ]);
    k.set_host_block(2, Some(block(BlockAxis::Fill(390.0), BlockAxis::Is(844.0))))
        .unwrap();
    k.set_owner_band(2, Some([0.0, 80.0, 0.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);
    assert_eq!(k.root_offsets(), vec![(2, [0.0; 4])]);
    let (x, _, width, _) = frame(&k, 2);
    assert!(x + width <= 310.0, "{x} {width}");
    // A margin that reads an observation moves as the band does: it places nothing, under any band
    let mut ops = create(3..=3);
    let reads = vec![(StyleId::MarginLeft, observed(Edge::Left, None))];
    let rows = [
        (StyleId::SafeAreaIgnore, "none"),
        (StyleId::PositionType, "absolute"),
        (StyleId::Top, "0"),
        (StyleId::Right, "0"),
        (StyleId::Bottom, "0"),
        (StyleId::Left, "20"),
    ];
    ops.push(style(2, reads, &rows));
    ops.push(style(3, vec![], &[(StyleId::Height, "10")]));
    ops.extend([children(1, &[2]), children(2, &[3])]);
    let mut k = owner(390.0, 844.0, ops);
    for band in [40.0, 80.0] {
        k.set_owner_band(2, Some([0.0, 0.0, 0.0, band]), &[])
            .unwrap();
        lay_out(&mut k);
        assert_eq!(k.root_offsets(), vec![(2, [0.0; 4])], "{band}");
    }
}

#[test]
fn in_flow_fixed_size_without_margin_counts_its_far_offset_and_cached_offset_tracks_style_updates()
{
    // An in-flow root with a fixed width and no explicit margin row counts its far offset (D3),
    // matching the same root with `margin-left: 0`; min-width bounds the size so it counts none.
    let mut k = clearing(&[(StyleId::Width, "310")]);
    k.set_owner_band(2, Some([0.0, 80.0, 0.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);
    assert_eq!(k.root_offsets(), vec![(2, [0.0, 80.0, 0.0, 0.0])]);
    assert_eq!(frame(&k, 2).0 + frame(&k, 2).2, 310.0);

    let mut bounded = clearing(&[(StyleId::Width, "310"), (StyleId::MinWidth, "400")]);
    bounded
        .set_owner_band(2, Some([0.0, 80.0, 0.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut bounded);
    assert_eq!(bounded.root_offsets(), vec![(2, [0.0; 4])]);

    // Updating the root's own offset under a zero band refreshes the cached offset on the next
    // layout so both `root_offsets()` and scroller reach stops see the new offset.
    let mut ops = create(3..=3);
    let set_in = [
        (StyleId::SafeAreaIgnore, "none"),
        (StyleId::PositionType, "absolute"),
        (StyleId::Top, "0"),
        (StyleId::Right, "0"),
        (StyleId::Bottom, "0"),
        (StyleId::Left, "80"),
    ];
    ops.push(style(2, vec![], &set_in));
    ops.push(style(
        3,
        vec![],
        &[
            (StyleId::OverflowY, "scroll"),
            (StyleId::Width, "100%"),
            (StyleId::Height, "100%"),
        ],
    ));
    ops.extend([children(1, &[2]), children(2, &[3])]);
    let mut moved = owner(390.0, 844.0, ops);
    moved
        .set_owner_band(2, Some([0.0, 0.0, 0.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut moved);
    assert_eq!(moved.root_offsets(), vec![(2, [0.0, 0.0, 0.0, 80.0])]);
    moved
        .apply(0, 2, &[style(2, vec![], &[(StyleId::Left, "40")])])
        .unwrap();
    lay_out(&mut moved);
    assert_eq!(moved.root_offsets(), vec![(2, [0.0, 0.0, 0.0, 40.0])]);
    moved
        .set_owner_band(2, Some([0.0, 0.0, 0.0, 100.0]), &[])
        .unwrap();
    lay_out(&mut moved);
    assert_eq!(
        moved
            .scroll_terms(moved.arena.key(slot(&moved, 3)))
            .unwrap()
            .reach[3],
        60.0
    );
}

#[test]
fn an_offset_root_places_bars_region_bars_and_stacked_reservations_from_its_border_edge() {
    use crate::kernel::{BarRegion, Keyboard, KeyboardPolicy};

    // 1. Top bar on a root set 60 points down under a 47-point top band: bar sits at 60..110 and
    // a box below observes the bar's 50-point depth.
    let mut ops = create(3..=4);
    ops.push(style(
        2,
        vec![],
        &[
            (StyleId::SafeAreaIgnore, "none"),
            (StyleId::PositionType, "absolute"),
            (StyleId::Top, "60"),
            (StyleId::Right, "0"),
            (StyleId::Bottom, "0"),
            (StyleId::Left, "0"),
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "column"),
        ],
    ));
    ops.push(style(
        3,
        vec![],
        &[(StyleId::SafeAreaBar, "top"), (StyleId::Height, "50")],
    ));
    ops.push(style(
        4,
        vec![(StyleId::PaddingLeft, observed(Edge::Top, None))],
        &[
            (StyleId::PositionType, "absolute"),
            (StyleId::Top, "0"),
            (StyleId::Height, "10"),
        ],
    ));
    ops.extend([children(1, &[2]), children(2, &[3, 4])]);
    let mut k = owner(390.0, 844.0, ops);
    k.set_owner_band(2, Some([47.0, 0.0, 0.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2).1, 60.0);
    assert_eq!((frame(&k, 3).1, frame(&k, 3).3), (60.0, 50.0));
    assert_eq!(k.observation(4).unwrap()[0], Some(50.0));

    // 2. Region bar on an offset root (`left: 80`, `bottom: 20` under `[0, 0, 34, 80]`): both the
    // region's bottom distance (24) and its left side (100) are measured from the root's own edge
    // (`clear + offset = [0, 0, 34, 80]`), placing the bar at x=100, y=595..645 in a 951×669 block.
    let mut ops = create(3..=4);
    ops.push(style(
        2,
        vec![],
        &[
            (StyleId::SafeAreaIgnore, "none"),
            (StyleId::PositionType, "absolute"),
            (StyleId::Top, "0"),
            (StyleId::Right, "0"),
            (StyleId::Bottom, "20"),
            (StyleId::Left, "80"),
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "column"),
        ],
    ));
    ops.push(style(4, vec![], &[(StyleId::FlexGrow, "1")]));
    ops.push(style(
        3,
        vec![],
        &[
            (StyleId::SafeAreaBar, "bottom region"),
            (StyleId::Height, "50"),
        ],
    ));
    ops.extend([children(1, &[2]), children(2, &[4, 3])]);
    let mut k = owner(951.0, 669.0, ops);
    k.set_owner_band(2, Some([0.0, 0.0, 34.0, 80.0]), &[])
        .unwrap();
    k.set_owner_bar_regions(
        2,
        [
            None,
            None,
            Some(BarRegion {
                distance: 24.0,
                sides: [100.0, 16.0],
            }),
            None,
        ],
    )
    .unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 3), (100.0, 595.0, 835.0, 50.0));

    // 3. Stacking: additional inset (+20) and safe-area padding (+12) on an offset root (`top: 60`)
    // under a 47-point band clear `(47 + 20 - 60).max(0) + 12 = 19`, putting the root at 79.
    let mut k = clearing(&[
        (StyleId::PositionType, "absolute"),
        (StyleId::Top, "60"),
        (StyleId::Right, "0"),
        (StyleId::Bottom, "0"),
        (StyleId::Left, "0"),
        (StyleId::AdditionalSafeAreaTop, "20"),
        (StyleId::SafeAreaPaddingTop, "12"),
    ]);
    k.set_owner_band(2, Some([47.0, 0.0, 0.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2).1, 79.0);

    // 4. Taken edge (`container left`) with `left: 80` under a 100-point band: root stays at 80 and
    // a scroller inside it stops reaching at the root's own offset (reach 0, not 80).
    let mut ops = create(3..=3);
    ops.push(style(
        2,
        vec![],
        &[
            (StyleId::SafeAreaIgnore, "container left"),
            (StyleId::PositionType, "absolute"),
            (StyleId::Top, "0"),
            (StyleId::Right, "0"),
            (StyleId::Bottom, "0"),
            (StyleId::Left, "80"),
        ],
    ));
    ops.push(style(
        3,
        vec![],
        &[
            (StyleId::OverflowY, "scroll"),
            (StyleId::Width, "100%"),
            (StyleId::Height, "100%"),
        ],
    ));
    ops.extend([children(1, &[2]), children(2, &[3])]);
    let mut k = owner(390.0, 844.0, ops);
    k.set_owner_band(2, Some([0.0, 0.0, 0.0, 100.0]), &[])
        .unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2).0, 80.0);
    assert_eq!(
        k.scroll_terms(k.arena.key(slot(&k, 3))).unwrap().reach[3],
        0.0
    );

    // 5. Keyboard under `resizes-content` (`top = 516`, depth 328) with `bottom: 100`: clearance is
    // `328 - 100 = 228`, so the root's bottom edge lands at 516 (the keyboard's top).
    let mut k = clearing(&[
        (StyleId::PositionType, "absolute"),
        (StyleId::Top, "0"),
        (StyleId::Right, "0"),
        (StyleId::Bottom, "100"),
        (StyleId::Left, "0"),
    ]);
    k.set_owner_band(2, Some([0.0, 0.0, 34.0, 0.0]), &[])
        .unwrap();
    k.set_keyboard_policy(Some(KeyboardPolicy::ResizesContent));
    k.set_owner_keyboard(
        2,
        Some(Keyboard {
            frame: [0.0, 516.0, 390.0, 328.0],
            docked: true,
        }),
    )
    .unwrap();
    lay_out(&mut k);
    let (_, y, _, h) = frame(&k, 2);
    assert_eq!(y + h, 516.0);

    // 6. Taken top edge with `band > offset` (`top: 20`, `band[0] = 60`): root stays at 20 while
    // its top bar slot begins past `untaken - clear = 40` from the root's border (y = 60..104).
    let mut ops = create(3..=3);
    ops.push(style(
        2,
        vec![],
        &[
            (StyleId::SafeAreaIgnore, "container top"),
            (StyleId::PositionType, "absolute"),
            (StyleId::Top, "20"),
            (StyleId::Right, "0"),
            (StyleId::Bottom, "0"),
            (StyleId::Left, "0"),
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "column"),
        ],
    ));
    ops.push(style(
        3,
        vec![],
        &[(StyleId::SafeAreaBar, "top"), (StyleId::Height, "44")],
    ));
    ops.extend([children(1, &[2]), children(2, &[3])]);
    let mut k = owner(390.0, 844.0, ops);
    k.set_owner_band(2, Some([60.0, 0.0, 0.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2).1, 20.0);
    assert_eq!(frame(&k, 3), (0.0, 60.0, 390.0, 44.0));
}

#[test]
fn fixed_size_offset_roots_place_region_bars_and_keep_pre_layout_offsets_coherent() {
    use crate::kernel::BarRegion;
    // 1. In-flow fixed-height root (`height: 750` in `390 x 844`):
    //    - Under `band = [47, 0, 34, 0]`, root lays out at `y = 47..797` (47pt from block bottom).
    //      A bottom region at `distance = 24` (`y = 820`) places a 50pt bar at `y = 770..820`
    //      (y = 723 in root space), not shifted 47pt below the region.
    let make_region_root = |root_rows: &[(StyleId, &str)], band: [f32; 4], region: BarRegion| {
        let mut ops = create(3..=3);
        ops.push(style(2, vec![], root_rows));
        ops.push(style(
            3,
            vec![],
            &[
                (StyleId::SafeAreaBar, "bottom region"),
                (StyleId::Height, "50"),
            ],
        ));
        ops.extend([children(1, &[2]), children(2, &[3])]);
        let mut k = owner(390.0, 844.0, ops);
        k.set_owner_band(2, Some(band), &[]).unwrap();
        k.set_owner_bar_regions(2, [None, None, Some(region), None])
            .unwrap();
        lay_out(&mut k);
        k
    };
    let k1 = make_region_root(
        &[
            (StyleId::SafeAreaIgnore, "none"),
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "column"),
            (StyleId::Height, "750"),
        ],
        [47.0, 0.0, 34.0, 0.0],
        BarRegion {
            distance: 24.0,
            sides: [16.0, 16.0],
        },
    );
    let root1 = frame(&k1, 2);
    let bar1 = frame(&k1, 3);
    assert_eq!(root1, (0.0, 47.0, 390.0, 750.0));
    assert_eq!(bar1.1 + bar1.3, 820.0);
    assert_eq!((bar1.0, bar1.2), (16.0, 358.0));

    //    - Under `band = [0, 0, 120, 0]`, `clear[2] = 26`, root stays at `y = 0..750` (94pt from
    //      block bottom). A bottom region at `distance = 100` (`y = 744`) places the bar at
    //      `y = 694..744`.
    let k2 = make_region_root(
        &[
            (StyleId::SafeAreaIgnore, "none"),
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "column"),
            (StyleId::Height, "750"),
        ],
        [0.0, 0.0, 120.0, 0.0],
        BarRegion {
            distance: 100.0,
            sides: [16.0, 16.0],
        },
    );
    let root2 = frame(&k2, 2);
    let bar2 = frame(&k2, 3);
    assert_eq!(root2, (0.0, 0.0, 390.0, 750.0));
    assert_eq!(bar2.1 + bar2.3, 744.0);

    //    - In-flow fixed-width root (`width: 310`) under `band = [0, 100, 0, 0]` (`clear[1] = 20`,
    //      right border 80pt from block right) with `sides: [16, 110]`: bar spans `x = 16..280`
    //      (width 264, 30pt inset from root's right border at 310).
    let mut k3 = make_region_root(
        &[
            (StyleId::SafeAreaIgnore, "none"),
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "column"),
            (StyleId::Width, "310"),
            (StyleId::Height, "100%"),
        ],
        [0.0, 100.0, 0.0, 0.0],
        BarRegion {
            distance: 24.0,
            sides: [16.0, 110.0],
        },
    );
    let bar3 = frame(&k3, 3);
    assert_eq!((bar3.0, bar3.2), (16.0, 264.0));

    // 2. Updating bar regions without laying out makes `measure_block` reject with "a layout is
    //    due first" because `Blocks::slots_moved` checks `b.regions`.
    let moved_region = BarRegion {
        distance: 40.0,
        sides: [16.0, 110.0],
    };
    assert!(k3
        .set_owner_bar_regions(2, [None, None, Some(moved_region), None])
        .unwrap());
    let resize = HostBlock {
        tactic: Default::default(),
        width: BlockAxis::Is(390.0),
        height: BlockAxis::Is(844.0),
    };
    assert!(k3.measure_block(2, resize).is_err());

    // 3. Resizing an owner's host block before layout keeps the cached last-laid-out offset and
    //    scroller reach coherent with the previous layout's frames until the next layout runs.
    let mut ops = create(3..=3);
    ops.push(style(
        2,
        vec![],
        &[
            (StyleId::SafeAreaIgnore, "none"),
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "column"),
            (StyleId::Width, "310"),
            (StyleId::Height, "100%"),
        ],
    ));
    ops.push(style(
        3,
        vec![],
        &[
            (StyleId::OverflowY, "scroll"),
            (StyleId::Width, "100%"),
            (StyleId::Height, "100%"),
        ],
    ));
    ops.extend([children(1, &[2]), children(2, &[3])]);
    let mut k = owner(390.0, 844.0, ops);
    k.set_owner_band(2, Some([0.0, 100.0, 0.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);
    assert_eq!(k.root_offsets(), vec![(2, [0.0, 80.0, 0.0, 0.0])]);
    assert_eq!(
        k.scroll_terms(k.arena.key(slot(&k, 3))).unwrap().reach[1],
        0.0
    );
    k.set_host_block(
        2,
        Some(HostBlock {
            tactic: Default::default(),
            width: BlockAxis::Is(350.0),
            height: BlockAxis::Is(844.0),
        }),
    )
    .unwrap();
    assert_eq!(k.root_offsets(), vec![(2, [0.0, 80.0, 0.0, 0.0])]);
    assert_eq!(
        k.scroll_terms(k.arena.key(slot(&k, 3))).unwrap().reach[1],
        0.0
    );
    lay_out(&mut k);
    assert_eq!(k.root_offsets(), vec![(2, [0.0, 40.0, 0.0, 0.0])]);
    assert_eq!(
        k.scroll_terms(k.arena.key(slot(&k, 3))).unwrap().reach[1],
        0.0
    );
}

#[test]
fn owner_cleared_reports_allocation_clearance_for_ignore_reservations_and_transparent_bar() {
    let mut ops = create(3..=3);
    ops.push(style(
        2,
        vec![],
        &[
            (StyleId::SafeAreaIgnore, "none"),
            (StyleId::MarginLeft, "80"),
            (StyleId::Width, "310"),
            (StyleId::Height, "100%"),
        ],
    ));
    ops.push(style(3, vec![], &[(StyleId::Height, "10")]));
    ops.extend([children(1, &[2]), children(2, &[3])]);
    let mut k = owner(390.0, 844.0, ops);
    let band = [98.0, 20.0, 34.0, 16.0];
    k.set_owner_band(2, Some(band), &[]).unwrap();
    lay_out(&mut k);

    // Content-root clearance from allocation edges ignores root's own margin-left offset,
    // unlike the root's frame which already clears the 16pt left band via its 80pt margin.
    assert_eq!(k.owner_cleared(), vec![(2, band)]);
    assert_eq!(frame(&k, 2).0, 80.0);
    assert_eq!(frame(&k, 2).1, 98.0);

    // Ignoring container top clears top to 0 while keeping the other edges intact.
    k.apply(
        0,
        2,
        &[style(
            2,
            vec![],
            &[(StyleId::SafeAreaIgnore, "container top")],
        )],
    )
    .unwrap();
    lay_out(&mut k);
    assert_eq!(k.owner_cleared(), vec![(2, [0.0, 20.0, 34.0, 16.0])]);

    // A root safe-area padding reservation applies after ignore.
    k.apply(
        0,
        3,
        &[style(
            2,
            vec![],
            &[
                (StyleId::SafeAreaIgnore, "container top"),
                (StyleId::SafeAreaPaddingTop, "12"),
            ],
        )],
    )
    .unwrap();
    lay_out(&mut k);
    assert_eq!(k.owner_cleared(), vec![(2, [12.0, 20.0, 34.0, 16.0])]);

    // `navigationBar="transparent"` clears 0 on top without an explicit ignore prop while
    // preserving right, bottom, and left clearance.
    k.apply(
        0,
        4,
        &[
            style(
                2,
                vec![],
                &[
                    (StyleId::SafeAreaIgnore, "none"),
                    (StyleId::SafeAreaPaddingTop, "0"),
                ],
            ),
            Op::SetProp {
                id: 2,
                prop: PropId::NavigationBar,
                value: PropValue::Str("transparent".into()),
            },
        ],
    )
    .unwrap();
    lay_out(&mut k);
    assert_eq!(k.owner_cleared(), vec![(2, [0.0, 20.0, 34.0, 16.0])]);
}

#[test]
fn transparent_bar_owner_clears_nothing_on_top_and_passes_band_through_scroller_and_toggles() {
    // Owner 2 (`navigationBar="transparent"`) holds top-touching vertical scroller 3 with child 4
    // reading `--exact-safe-area-inset-top` and `--exact-safe-area-inset-bottom`.
    let mut ops = create(3..=4);
    ops.push(style(
        2,
        vec![],
        &[
            (StyleId::SafeAreaIgnore, "none"),
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "column"),
            (StyleId::Width, "100%"),
            (StyleId::Height, "100%"),
        ],
    ));
    ops.push(Op::SetProp {
        id: 2,
        prop: PropId::NavigationBar,
        value: PropValue::Str("transparent".into()),
    });
    ops.push(style(
        3,
        vec![],
        &[
            (StyleId::OverflowY, "scroll"),
            (StyleId::FlexGrow, "1"),
            (StyleId::Width, "100%"),
            (
                StyleId::SafeAreaProperties,
                "--foot: var(--exact-safe-area-inset-bottom)",
            ),
        ],
    ));
    ops.push(style(
        4,
        vec![
            (StyleId::PaddingTop, observed(Edge::Top, None)),
            (StyleId::PaddingBottom, observed(Edge::Bottom, None)),
        ],
        &[(StyleId::Height, "1200")],
    ));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 844.0, ops);
    k.set_owner_band(2, Some([98.0, 0.0, 34.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);

    // Owner top is uncleared (y = 0) while bottom is cleared (height = 844 - 34 = 810),
    // scroller cancels top container adjustment while keeping bottom/sides, and descendant
    // inside the top-touching scroller observes 98pt on top and 0pt on bottom.
    assert_eq!(frame(&k, 2), (0.0, 0.0, 390.0, 810.0));
    let terms = k.scroll_terms(k.arena.key(slot(&k, 3))).unwrap();
    assert_eq!(terms.container, [false, true, true, true]);
    assert_eq!(terms.reach[0], 0.0);
    assert_eq!(frame(&k, 3), (0.0, 0.0, 390.0, 810.0));
    assert_eq!(terms.reach[2], 34.0);
    assert!(terms.band_reaches[2]);
    assert_eq!(k.observation(3).unwrap()[2], Some(0.0));
    assert_eq!(top(&k, 4), 98.0);
    assert_eq!(k.resolved_padding(k.arena.key(slot(&k, 4))).unwrap().3, 0.0);

    // Toggling `navigationBar` to `"auto"` restores top clearance, scroller top container
    // adjustment, and hides top observation inside the scroller.
    k.apply(
        0,
        2,
        &[Op::SetProp {
            id: 2,
            prop: PropId::NavigationBar,
            value: PropValue::Str("auto".into()),
        }],
    )
    .unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2), (0.0, 98.0, 390.0, 712.0));
    let terms = k.scroll_terms(k.arena.key(slot(&k, 3))).unwrap();
    assert_eq!(terms.container, [true, true, true, true]);
    assert_eq!(top(&k, 4), 0.0);

    // Toggling back to `"transparent"` re-invalidates band observations cleanly.
    k.apply(
        0,
        3,
        &[Op::SetProp {
            id: 2,
            prop: PropId::NavigationBar,
            value: PropValue::Str("transparent".into()),
        }],
    )
    .unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2), (0.0, 0.0, 390.0, 810.0));
    assert_eq!(
        k.scroll_terms(k.arena.key(slot(&k, 3))).unwrap().container,
        [false, true, true, true]
    );
    assert_eq!(top(&k, 4), 98.0);

    // Clearing `navigationBar` restores normal top clearance and stops passing top band.
    k.apply(
        0,
        4,
        &[Op::ClearProp {
            id: 2,
            prop: PropId::NavigationBar,
        }],
    )
    .unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2), (0.0, 98.0, 390.0, 712.0));
    assert_eq!(
        k.scroll_terms(k.arena.key(slot(&k, 3))).unwrap().container,
        [true, true, true, true]
    );
    assert_eq!(top(&k, 4), 0.0);
}

#[test]
fn transparent_bar_owner_preserves_ancestor_bars_and_reservations_on_scrollers() {
    // Case A: Owner 2 (`navigationBar="transparent"`, band [98, 0, 34, 0]) holds an owner-level
    // `-exact-safe-area-bar: top` (5, height 40 at y = 98..138) beside scroller 3. Because an
    // ancestor bar reserves top, scroller 3 must keep `container[0] == true`, clear 138pt (so its
    // content is not buried 40pt behind bar 5), and pass 0pt top to descendant 4.
    let mut ops = create(3..=5);
    ops.push(style(
        2,
        vec![],
        &[
            (StyleId::SafeAreaIgnore, "none"),
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "column"),
            (StyleId::Width, "100%"),
            (StyleId::Height, "100%"),
        ],
    ));
    ops.push(Op::SetProp {
        id: 2,
        prop: PropId::NavigationBar,
        value: PropValue::Str("transparent".into()),
    });
    ops.push(style(
        3,
        vec![],
        &[
            (StyleId::OverflowY, "scroll"),
            (StyleId::FlexGrow, "1"),
            (StyleId::Width, "100%"),
        ],
    ));
    ops.push(style(
        4,
        vec![(StyleId::PaddingTop, observed(Edge::Top, None))],
        &[(StyleId::Height, "1200")],
    ));
    ops.push(style(
        5,
        vec![],
        &[
            (StyleId::SafeAreaBar, "top"),
            (StyleId::Height, "40"),
            (StyleId::Width, "100%"),
        ],
    ));
    ops.extend([children(1, &[2]), children(2, &[3, 5]), children(3, &[4])]);
    let mut k = owner(390.0, 844.0, ops);
    k.set_owner_band(2, Some([98.0, 0.0, 34.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);

    assert_eq!(frame(&k, 5).1, 98.0);
    let terms = k.scroll_terms(k.arena.key(slot(&k, 3))).unwrap();
    assert_eq!(terms.container, [true, true, true, true]);
    assert_eq!(terms.reserved[0], Some(138.0));
    assert_eq!(top(&k, 4), 0.0);

    // Case B: Nested card 4 at y = 200 (clear of the transparent nav bar) with its own
    // `-exact-safe-area-bar: top` (6, height 40) holding inner scroller 5 with reader 7:
    // the transparent owner must not cancel card 4's top bar on scroller 5 or leak it to 7.
    let mut ops = create(3..=7);
    ops.push(style(
        2,
        vec![],
        &[
            (StyleId::SafeAreaIgnore, "none"),
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "column"),
            (StyleId::Width, "100%"),
            (StyleId::Height, "100%"),
        ],
    ));
    ops.push(Op::SetProp {
        id: 2,
        prop: PropId::NavigationBar,
        value: PropValue::Str("transparent".into()),
    });
    ops.push(style(3, vec![], &[(StyleId::Height, "200")]));
    ops.push(style(
        4,
        vec![],
        &[
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "column"),
            (StyleId::Height, "400"),
            (StyleId::Width, "100%"),
        ],
    ));
    ops.push(style(
        5,
        vec![],
        &[
            (StyleId::OverflowY, "scroll"),
            (StyleId::FlexGrow, "1"),
            (StyleId::Width, "100%"),
        ],
    ));
    ops.push(style(
        6,
        vec![],
        &[
            (StyleId::SafeAreaBar, "top"),
            (StyleId::Height, "40"),
            (StyleId::Width, "100%"),
        ],
    ));
    ops.push(style(
        7,
        vec![(StyleId::PaddingTop, observed(Edge::Top, None))],
        &[(StyleId::Height, "800")],
    ));
    ops.extend([
        children(1, &[2]),
        children(2, &[3, 4]),
        children(4, &[5, 6]),
        children(5, &[7]),
    ]);
    let mut k2 = owner(390.0, 844.0, ops);
    k2.set_owner_band(2, Some([98.0, 0.0, 34.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k2);

    let inner = k2.scroll_terms(k2.arena.key(slot(&k2, 5))).unwrap();
    assert!(inner.container[0]);
    assert_eq!(inner.reserved[0], Some(40.0));
    assert_eq!(top(&k2, 7), 0.0);

    // Case C: Quiet early-return clears `observations.passing` when the last transparent owner
    // turns off with no readers or ignoring boxes in the tree.
    let mut ops = create(3..=4);
    ops.push(style(
        2,
        vec![],
        &[
            (StyleId::SafeAreaIgnore, "none"),
            (StyleId::Width, "100%"),
            (StyleId::Height, "100%"),
        ],
    ));
    ops.push(Op::SetProp {
        id: 2,
        prop: PropId::NavigationBar,
        value: PropValue::Str("transparent".into()),
    });
    ops.push(style(
        3,
        vec![],
        &[
            (StyleId::OverflowY, "scroll"),
            (StyleId::Width, "100%"),
            (StyleId::Height, "100%"),
        ],
    ));
    ops.push(style(4, vec![], &[(StyleId::Height, "1200")]));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k3 = owner(390.0, 844.0, ops);
    k3.set_owner_band(2, Some([98.0, 0.0, 34.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k3);
    assert!(!k3.arena.observations.passing.is_empty());
    k3.apply(
        0,
        2,
        &[Op::ClearProp {
            id: 2,
            prop: PropId::NavigationBar,
        }],
    )
    .unwrap();
    lay_out(&mut k3);
    assert!(
        k3.arena.observations.passing.is_empty(),
        "quiet solve clears stale passing entries when last transparent owner turns off"
    );
}

#[test]
fn a_bar_above_a_routes_bottom_band_reads_its_height_by_take_capture_or_owner_target() {
    use crate::style::targets::{ChainEntry, NativeTarget, NativeTargets};

    let build = |main_props: &str,
                 route_rows: &[(StyleId, &str)],
                 bar_rows: &[(StyleId, &str)]|
     -> Kernel {
        let mut ops = create(3..=5);
        if !main_props.is_empty() {
            ops.push(style(
                1,
                vec![],
                &[(StyleId::SafeAreaProperties, main_props)],
            ));
        }
        ops.push(style(2, vec![], route_rows));
        ops.push(style(
            3,
            vec![],
            &[(StyleId::FlexGrow, "1"), (StyleId::MinHeight, "0")],
        ));
        ops.push(style(4, vec![], bar_rows));
        ops.push(style(5, vec![], &[(StyleId::Height, "44")]));
        ops.extend([children(1, &[2]), children(2, &[3, 4]), children(4, &[5])]);
        let mut k = owner(390.0, 844.0, ops);
        k.set_session_band([62.0, 0.0, 34.0, 0.0]).unwrap();
        k.set_owner_band(2, Some([62.0, 0.0, 34.0, 0.0]), &[])
            .unwrap();
        k
    };
    let field_bottom = |k: &Kernel| {
        let f = frame(k, 5);
        f.1 + f.3
    };
    let bar_bottom = |k: &Kernel| {
        let f = frame(k, 4);
        f.1 + f.3
    };
    let scroll_bottom = |k: &Kernel| {
        let f = frame(k, 3);
        f.1 + f.3
    };
    let owner_target = |bottom: f32| NativeTargets {
        chain: vec![ChainEntry {
            target: NativeTarget {
                id: 1,
                generation: 1,
                insets: Some([62.0, 0.0, bottom, 0.0]),
                frame: None,
            },
            kinds: 0,
        }],
        relations: Vec::new(),
    };

    // 0. Reproduction (#3721): a route keeping its bottom safe area clears the 34-point band, so
    //    both the bar and a capture on the route read 0 and the bar pads 40 instead of 6.
    let mut k = build(
        "",
        &[
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "column"),
            (StyleId::Width, "100%"),
            (StyleId::Height, "100%"),
            (StyleId::SafeAreaIgnore, "container top"),
            (
                StyleId::SafeAreaProperties,
                "--foot: var(--exact-safe-area-inset-bottom)",
            ),
        ],
        &[
            (StyleId::PaddingTop, "8px"),
            (
                StyleId::PaddingBottom,
                "max(6px, calc(40px - var(--exact-safe-area-inset-bottom)))",
            ),
        ],
    );
    lay_out(&mut k);
    assert_eq!(bar_bottom(&k), 810.0);
    assert_eq!(field_bottom(&k), 770.0, "pads 40 above the 34-point band");
    k.apply(
        0,
        2,
        &[style(
            4,
            vec![],
            &[(StyleId::PaddingBottom, "max(6px, calc(40px - var(--foot)))")],
        )],
    )
    .unwrap();
    lay_out(&mut k);
    assert_eq!(
        field_bottom(&k),
        770.0,
        "a capture on a route that keeps bottom also reads 0"
    );

    // A band deeper than 34 points must increase the extended bar's padding past 40.
    let mut k = build(
        "",
        &[
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "column"),
            (StyleId::Width, "100%"),
            (StyleId::Height, "100%"),
            (StyleId::SafeAreaIgnore, "container top"),
        ],
        &[
            (StyleId::SafeAreaIgnore, "container bottom"),
            (StyleId::PaddingTop, "8px"),
            (
                StyleId::PaddingBottom,
                "max(40px, calc(6px + var(--exact-safe-area-inset-bottom)))",
            ),
        ],
    );
    lay_out(&mut k);
    assert_eq!(bar_bottom(&k), 844.0, "bar extends through the band");
    assert_eq!(field_bottom(&k), 804.0, "field ends 40 from bottom");
    assert_eq!(
        scroll_bottom(&k),
        frame(&k, 4).1,
        "scroll ends flush above the bar"
    );
    for (band, padding) in [(24.0, 40.0), (0.0, 40.0), (50.0, 56.0)] {
        k.set_owner_band(2, Some([62.0, 0.0, band, 0.0]), &[])
            .unwrap();
        lay_out(&mut k);
        assert_eq!(
            (bar_bottom(&k), bar_bottom(&k) - field_bottom(&k)),
            (844.0, padding),
            "extended bar at band {band}"
        );
    }

    // 2. Keeping the bar above the band on every host by ignoring and padding bottom on the route
    //    and capturing `--foot` there: covers iOS (34), Android (24), a tab bar (83) and 0.
    let mut k = build(
        "",
        &[
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "column"),
            (StyleId::BoxSizing, "border-box"),
            (StyleId::Width, "100%"),
            (StyleId::Height, "100%"),
            (StyleId::SafeAreaIgnore, "container top bottom"),
            (
                StyleId::PaddingBottom,
                "var(--exact-safe-area-inset-bottom)",
            ),
            (
                StyleId::SafeAreaProperties,
                "--foot: var(--exact-safe-area-inset-bottom)",
            ),
        ],
        &[
            (StyleId::PaddingTop, "8px"),
            (StyleId::PaddingBottom, "max(6px, calc(40px - var(--foot)))"),
        ],
    );
    for (bottom, want_bar, want_field) in [
        (34.0, 810.0, 804.0),
        (24.0, 820.0, 804.0),
        (83.0, 761.0, 755.0),
        (0.0, 844.0, 804.0),
    ] {
        k.set_owner_band(2, Some([62.0, 0.0, bottom, 0.0]), &[])
            .unwrap();
        lay_out(&mut k);
        assert_eq!(frame(&k, 2).1, 0.0, "route still takes the top band");
        assert_eq!(
            (bar_bottom(&k), field_bottom(&k)),
            (want_bar, want_field),
            "route capture at band {bottom}"
        );
    }

    // 3. Capturing `--foot` outside every owner (on `main`) reads the session's band (34 / 24),
    //    not a sheet's own 0; pairing it as the fallback of `--exact-owner-safe-area-inset-bottom`
    //    reads the owner's raw inset on Apple (34, 83, 0 in a sheet) and `--foot` on painted hosts
    //    where native targets are unavailable.
    let mut k = build(
        "--foot: var(--exact-safe-area-inset-bottom)",
        &[
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "column"),
            (StyleId::Width, "100%"),
            (StyleId::Height, "100%"),
            (StyleId::SafeAreaIgnore, "container top"),
        ],
        &[
            (StyleId::PaddingTop, "8px"),
            (
                StyleId::PaddingBottom,
                "max(6px, calc(40px - var(--exact-owner-safe-area-inset-bottom, var(--foot, 0px))))",
            ),
        ],
    );
    // Painted host (no native targets): falls back to `main`'s session band (34, then Android's 24).
    lay_out(&mut k);
    assert_eq!((bar_bottom(&k), field_bottom(&k)), (810.0, 804.0));
    k.set_session_band([52.0, 0.0, 24.0, 0.0]).unwrap();
    k.set_owner_band(2, Some([52.0, 0.0, 24.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);
    assert_eq!((bar_bottom(&k), field_bottom(&k)), (820.0, 804.0));
    // Apple host (owner target reported): reads the owner's raw inset, including 0 on a sheet
    // while the session's bottom band stays 34.
    k.set_session_band([62.0, 0.0, 34.0, 0.0]).unwrap();
    k.set_owner_band(2, Some([0.0; 4]), &[]).unwrap();
    k.set_owner_targets(2, owner_target(0.0)).unwrap();
    lay_out(&mut k);
    assert_eq!(
        (bar_bottom(&k), field_bottom(&k)),
        (844.0, 804.0),
        "sheet reads its own raw 0, not the session's 34"
    );
    k.set_owner_band(2, Some([62.0, 0.0, 83.0, 0.0]), &[])
        .unwrap();
    k.set_owner_targets(2, owner_target(83.0)).unwrap();
    lay_out(&mut k);
    assert_eq!(
        (bar_bottom(&k), field_bottom(&k)),
        (761.0, 755.0),
        "tab route reads its raw 83 and pads 6 above the tab bar"
    );
    // By contrast, falling back to `var(--exact-safe-area-inset-bottom)` with no native targets
    // reads 0 inside the route.
    let mut k_android = build(
        "",
        &[
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "column"),
            (StyleId::Width, "100%"),
            (StyleId::Height, "100%"),
            (StyleId::SafeAreaIgnore, "container top"),
        ],
        &[
            (StyleId::PaddingTop, "8px"),
            (
                StyleId::PaddingBottom,
                "max(6px, calc(40px - var(--exact-owner-safe-area-inset-bottom, var(--exact-safe-area-inset-bottom))))",
            ),
        ],
    );
    k_android
        .set_owner_band(2, Some([52.0, 0.0, 24.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k_android);
    assert_eq!(
        (bar_bottom(&k_android), field_bottom(&k_android)),
        (820.0, 780.0),
        "with no native targets, falling back to the cleared local inset reads 0"
    );
}
