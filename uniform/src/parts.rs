//! Which of the page's shaders draws which pixels, and in what order.
//!
//! The exact shader takes a GPU several times as long for a pixel as the small one, and a GPU that
//! draws the screen in parts changes from one shader to the other in each of them. So the small one
//! draws all whole pixels, and what is left waits until something is drawn over it.
use crate::{
    lower::{Corners, Group, Placed, Quad, Shape},
    render::{DRAWN, Draws, NO_MASK, Texels},
};
use std::ops::Range;

/// Which pixels of an instance only the exact shader can draw, if nothing cuts it.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Needs {
    None,
    /// Those at its edges.
    Edges,
    /// All that it shows, which is a box.
    Box,
    /// All that it shows, which has a mask of its own.
    All,
}

impl Needs {
    #[inline(always)]
    pub fn of(Quad { outer, hole, .. }: &Quad, mask: u32) -> Self {
        // What shows the atlas and has no hole is the box of a mask, whose edges are whole.
        let whole = mask < DRAWN || outer.edges.iter().all(|edge| *edge as i64 as f32 == *edge);
        match *hole == Shape::default() && mask != DRAWN {
            true if whole && outer.corners == Corners::default() => Needs::None,
            true => Needs::Edges,
            false if mask == NO_MASK => Needs::Box,
            false => Needs::All,
        }
    }
}

/// The part of its instances that a draw shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Part {
    All,
    /// The whole pixels of those with no corners.
    Whole,
    /// Those of the others.
    Core,
    /// What is left of boxes and pictures.
    Edge,
    /// And of the rest.
    Mixed,
    /// `Whole` and `Core` of those that nothing under them shows through.
    WholeOpaque,
    CoreOpaque,
}

impl Part {
    /// The vertex shader and fragment shader of each pipeline, in the order of their handles.
    pub const ENTRIES: [[&str; 2]; 5] = [
        ["vs_main", "fs_main"],
        ["vs_core", "fs_core"],
        ["vs_edge", "fs_box"],
        ["vs_edge", "fs_main"],
        ["vs_core", "fs_core"],
    ];
    /// The pipeline that does not blend. A GPU then leaves out what is under what it draws.
    pub const OPAQUE: u32 = 4;

    /// Its pipeline, and how many vertices that makes of an instance.
    pub fn drawn(self) -> (u32, u32) {
        match self {
            Part::All => (0, 4),
            Part::Whole => (1, 4),
            Part::Core => (1, 14),
            Part::Edge => (2, 26),
            Part::Mixed => (3, 26),
            Part::WholeOpaque => (Self::OPAQUE, 4),
            Part::CoreOpaque => (Self::OPAQUE, 14),
        }
    }

    /// The same for what nothing under it shows through.
    pub fn opaque(self) -> Self {
        match self {
            Part::Whole => Part::WholeOpaque,
            Part::Core => Part::CoreOpaque,
            other => other,
        }
    }
}

pub(crate) type Edges = [f32; 4];

fn past(edges: Edges, i: usize, edge: f32) -> bool {
    match i {
        0 | 1 => edges[i] < edge,
        _ => edges[i] > edge,
    }
}

fn is_within(a: Edges, b: Edges) -> bool {
    (0..4).all(|i| !past(a, i, b[i]))
}

/// The rounded boxes that cut a group, each by the rows between its corners.
fn rows<'a>(
    groups: &'a [Group],
    placed: &'a [Placed],
    group: usize,
) -> impl Iterator<Item = Edges> + 'a {
    let rounds =
        std::iter::successors(Some(placed[group].round), |round| Some(placed[*round].next));
    rounds.take_while(|round| *round != 0).map(|round| {
        let [left, top, right, bottom] = placed[round].edges;
        let y = groups[round].corners.reaches().y;
        [left, top + y[0].max(y[1]), right, bottom - y[2].max(y[3])]
    })
}

/// Whether a clip may cut what has these edges in a group elsewhere than between two pixels.
pub(crate) fn splits_pixels(
    groups: &[Group],
    placed: &[Placed],
    group: usize,
    edges: Edges,
) -> bool {
    let Placed { offset, clip, .. } = placed[group];
    let edges = std::array::from_fn(|i| edges[i] + offset[i % 2]);
    (0..4).any(|i| clip[i].fract() != 0. && past(edges, i, clip[i]))
        || rows(groups, placed, group).any(|rows| !is_within(edges, rows))
}

/// What the small shader draws of an instance, as `page.wgsl` finds it, or the inside of a hole:
/// the whole pixels in the rows between its corners and those in the columns between them.
#[derive(Clone, Copy)]
pub(crate) struct Cross {
    /// The pixels that the instance touches.
    hull: Edges,
    rows: Edges,
    columns: Edges,
}

impl Cross {
    /// That of nothing, in what shows between these edges.
    pub fn none(shown: Edges) -> Self {
        let hull: Edges = std::array::from_fn(|i| match i {
            0 | 1 => shown[i].floor(),
            _ => shown[i].ceil(),
        });
        let [x, y, ..] = hull;
        Self {
            hull,
            rows: [x, y, x, y],
            columns: [x, y, x, y],
        }
    }

    /// That of a shape in a group.
    pub fn of(
        shape: &Shape,
        (groups, placed, group): (&[Group], &[Placed], usize),
        shown: Edges,
    ) -> Self {
        let Self { hull, .. } = Self::none(shown);
        let Placed { offset, clip, .. } = placed[group];
        let limit = rows(groups, placed, group).fold(clip, |limit, rows| {
            std::array::from_fn(|i| match i {
                0 | 1 => limit[i].max(rows[i]),
                _ => limit[i].min(rows[i]),
            })
        });
        let Corners { x: rx, y: ry } = shape.corners.reaches();
        let axis = |axis: usize, corners: [f32; 2]| {
            let [from, to] = [axis, axis + 2].map(|i| shape.edges[i] + offset[axis]);
            let start = from
                .max(limit[axis])
                .ceil()
                .clamp(hull[axis], hull[axis + 2]);
            let end = to.min(limit[axis + 2]).floor().clamp(start, hull[axis + 2]);
            let narrow = (from + corners[0]).ceil().clamp(start, end);
            [
                start,
                narrow,
                (to - corners[1]).floor().clamp(narrow, end),
                end,
            ]
        };
        let x = axis(0, [rx[0].max(rx[3]), rx[1].max(rx[2])]);
        let y = axis(1, [ry[0].max(ry[1]), ry[2].max(ry[3])]);
        Self {
            hull,
            rows: [x[0], y[1], x[3], y[2]],
            columns: [x[1], y[0], x[2], y[3]],
        }
    }

    /// Whether none of the hull's other pixels is between these edges.
    fn has(&self, edges: Edges) -> bool {
        !meet(self.hull, edges) || is_within(edges, self.rows) || is_within(edges, self.columns)
    }
}

/// Whether two boxes have a part in common.
pub(crate) fn meet(a: Edges, b: Edges) -> bool {
    (0..2).all(|i| a[i] < b[i + 2] && b[i] < a[i + 2])
}

/// The parts to draw of a chunk that is for one instance or, unless it is `alone`, for several. When
/// something opaque of the same shape is drawn over it at once, only its edges show. `cut` says
/// whether a clip splits its pixels.
pub(crate) fn parts_of(
    needs: Needs,
    alone: bool,
    covered: bool,
    cut: impl FnOnce() -> bool,
) -> &'static [Part] {
    let parts: &[Part] = match needs {
        Needs::All => return &[Part::Mixed],
        Needs::Box => return &[Part::Edge],
        Needs::None if !cut() => &[Part::Whole],
        Needs::None if !alone => return &[Part::All],
        Needs::None | Needs::Edges => &[Part::Core, Part::Edge],
    };
    // The first is what is inside.
    if covered { &parts[1..] } else { parts }
}

/// How many draws wait at most. Each draw looks at them all.
const WAITING: usize = 64;

/// The draws of a target while they are made.
#[derive(Default)]
pub(crate) struct Making {
    draws: Draws,
    /// What the exact shader draws once something is drawn over it, or at the end.
    waiting: Vec<(Cross, Texels, Part, Range<u32>)>,
}

fn push(draws: &mut Draws, texels: Texels, part: Part, instances: Range<u32>, hull: Edges) {
    use Part::{Whole, WholeOpaque};
    use Texels::{Any, Atlas};

    if let Some((last, of, range, touched)) = draws.last_mut()
        && range.end == instances.start
        && (*last == texels || [*last, texels].contains(&Any))
        && (*of == part
            || matches!(
                (*last, *of, texels, part),
                (Any, WholeOpaque, Atlas(_), Whole) | (Atlas(_), Whole, Any, WholeOpaque)
            ))
    {
        // A fully opaque box replaces the destination even with blending on.
        // Keep the mask and box in order on the same atlas texture.
        if *of != part {
            *of = Whole;
        }
        range.end = instances.end;
        *touched = std::array::from_fn(|i| match i {
            0 | 1 => touched[i].min(hull[i]),
            _ => touched[i].max(hull[i]),
        });
        if *last == Any {
            *last = texels;
        }
        return;
    }
    draws.push((texels, part, instances, hull));
}

impl Making {
    /// Instances that show `cross`.
    pub fn draw(&mut self, texels: Texels, part: Part, instances: Range<u32>, cross: &Cross) {
        let shows = match part {
            Part::Edge | Part::Mixed => {
                if self.waiting.len() == WAITING {
                    self.draw_waiting();
                }
                self.waiting.push((*cross, texels, part, instances));
                return;
            }
            Part::All | Part::Whole | Part::WholeOpaque => [cross.hull; 2],
            Part::Core | Part::CoreOpaque => [cross.rows, cross.columns],
        };
        if !self
            .waiting
            .iter()
            .all(|(under, ..)| shows.iter().all(|shows| under.has(*shows)))
        {
            self.draw_waiting();
        }
        push(&mut self.draws, texels, part, instances, cross.hull);
    }

    fn draw_waiting(&mut self) {
        for (cross, texels, part, instances) in self.waiting.drain(..) {
            push(&mut self.draws, texels, part, instances, cross.hull);
        }
    }

    pub fn finish(mut self) -> Draws {
        self.draw_waiting();
        self.draws
    }
}
