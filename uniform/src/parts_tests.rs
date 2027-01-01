use super::*;

/// The pipelines of [`crate::parts::Part`], and the instances that each of them draws, in order.
fn passes(frame: &Frame) -> Vec<(&'static str, u32, u32)> {
    let (mut pipeline, mut first) = ("", 0);
    let mut out = vec![];
    for command in &frame.commands {
        match command {
            Command::SetPipeline(handle) => {
                pipeline = ["all", "core", "edge", "mixed", "opaque"][handle.index as usize - 1];
            }
            Command::SetVertexBuffer(_, _, offset, _) => first = *offset as u32 / 108,
            Command::Draw(_, instances) => out.push((pipeline, first, first + instances.end)),
            _ => {}
        }
    }
    out
}

const NAVY: [u8; 4] = [0, 0, 128, 255];

fn rounded(edges: [f32; 4], radius: f32) -> Quad {
    Quad {
        outer: Shape {
            edges,
            corners: Corners {
                x: [radius; 4],
                y: [radius; 4],
            },
        },
        hole: Shape::default(),
        group: 0,
        colour: NAVY,
    }
}

fn drawn_of(quads: &[Quad]) -> Vec<(&'static str, u32, u32)> {
    let mut built = page(vec![]);
    for quad in quads {
        built.push_quad(*quad);
    }
    passes(&Host::new().show(&built, 0))
}

#[test]
fn edges_wait_for_what_is_drawn_over_them_and_no_longer() {
    let card = rounded([4., 4., 60., 30.], 8.);
    let beside = rounded([4., 34., 60., 60.], 8.);
    let row = rounded([4., 12., 60., 22.], 0.);
    let column = rounded([12., 4., 52., 30.], 0.);
    let corner = rounded([4., 4., 10., 10.], 0.);
    // The cores of two cards, and what is between the corners of one, need none of the edges.
    for over in [row, column] {
        assert_eq!(
            drawn_of(&[card, beside, over]),
            [("opaque", 0, 2), ("opaque", 2, 3), ("edge", 0, 2)]
        );
    }
    assert_eq!(
        drawn_of(&[card, beside, corner]),
        [("opaque", 0, 2), ("edge", 0, 2), ("opaque", 2, 3)]
    );
}

#[test]
fn a_border_waits_too_and_what_is_in_it_does_not() {
    let mut border = rounded([4., 4., 60., 60.], 0.);
    border.hole.edges = [6., 6., 58., 58.];
    let inside = rounded([6., 6., 58., 58.], 0.);
    let over = rounded([5., 6., 58., 58.], 0.);
    assert_eq!(
        drawn_of(&[border, inside]),
        [("opaque", 1, 2), ("edge", 0, 1)]
    );
    assert_eq!(
        drawn_of(&[border, over]),
        [("edge", 0, 1), ("opaque", 1, 2)]
    );
}

#[test]
fn a_box_between_pixels_has_edges_and_one_on_them_has_none() {
    let whole = rounded([4., 4., 60., 60.], 0.);
    let between = rounded([4., 4., 60., 60.5], 0.);
    assert_eq!(drawn_of(&[whole; 3]), [("opaque", 0, 3)]);
    assert_eq!(drawn_of(&[between]), [("opaque", 0, 1), ("edge", 0, 1)]);
}

#[test]
fn only_what_something_can_show_through_blends() {
    let solid = rounded([4., 4., 60., 60.], 0.);
    let mut faint = solid;
    faint.colour[3] = 254;
    assert_eq!(
        drawn_of(&[solid, faint]),
        [("core", 0, 2)],
        "boxes of one draw"
    );
    assert_eq!(drawn_of(&[solid]), [("opaque", 0, 1)]);

    // A picture without a clear pixel, and one with some at two of its sides.
    for (fit, drawn) in [(1, "opaque"), (2, "core")] {
        let known = pictures::having(&pictures::halves(4, 2));
        let node = pictures::image((0., 0., 32., 32.), fit);
        let page = lower(&[node], &[], &known, &Vectors::default(), Scheme::Light, 1.);
        let mut host = Host::new();
        host.show(&page.unwrap(), 0);
        pictures::give(&mut host, 0);
        assert_eq!(passes(&host.draw(0)), [(drawn, 0, 1)]);
    }
}

/// The shader of a box's edges knows no masks.
#[test]
fn a_lone_glyph_that_a_rounded_clip_cuts_has_the_shader_that_knows_masks() {
    let clip = |radius| {
        let mut shown = page(text("l", &FontStyle::default()));
        shown.groups.push(Group {
            node: 7,
            within: 0,
            clip: [0., 0., 64., 64.],
            corners: Corners {
                x: [radius; 4],
                y: [radius; 4],
            },
            scrolls: false,
        });
        for item in &mut shown.items {
            if let Item::Glyph(glyph) = item {
                glyph.group = 1;
                glyph.origin = [0, 16];
            }
        }
        passes(&Host::new().show(&shown, 0))
    };
    assert_eq!(clip(0.), [("core", 0, 1)]);
    assert_eq!(clip(32.), [("all", 0, 1)]);
}

#[test]
fn atlas_masks_and_solid_boxes_share_one_blended_draw() {
    use crate::parts::{Cross, Making, Part::*};
    use crate::render::Texels::*;

    let mut making = Making::default();
    let first = Cross::none([0., 0., 10., 10.]);
    let next = Cross::none([12., 2., 22., 8.]);
    making.draw(Any, WholeOpaque, 0..1, &first);
    making.draw(Atlas(1), Whole, 1..3, &first);
    making.draw(Any, WholeOpaque, 3..4, &next);
    making.draw(Atlas(2), Whole, 4..5, &next);
    let draws = making.finish();
    assert_eq!(draws.len(), 2);
    assert!(draws[0].0 == Atlas(1));
    assert_eq!(draws[0].1, Whole);
    assert_eq!(draws[0].2, 0..4);
    assert_eq!(draws[0].3, [0., 0., 22., 10.]);
    assert!(draws[1].0 == Atlas(2));
    assert_eq!(draws[1].2, 4..5);
}

#[test]
fn atlas_batches_stop_at_gaps_and_different_geometry() {
    use crate::parts::{Cross, Making, Part::*};
    use crate::render::Texels::*;

    let mut making = Making::default();
    let bounds = Cross::none([0., 0., 10., 10.]);
    making.draw(Any, CoreOpaque, 0..1, &bounds);
    making.draw(Atlas(0), Whole, 1..3, &bounds);
    making.draw(Any, WholeOpaque, 4..5, &bounds);
    making.draw(Picture(1), Whole, 5..6, &bounds);
    let parts: Vec<_> = making
        .finish()
        .into_iter()
        .map(|(_, part, range, _)| (part, range))
        .collect();
    assert_eq!(
        parts,
        [
            (CoreOpaque, 0..1),
            (Whole, 1..3),
            (WholeOpaque, 4..5),
            (Whole, 5..6)
        ]
    );
}
