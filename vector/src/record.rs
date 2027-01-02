//! The vector record: what a host needs to draw one `svg` subtree, computed
//! at build so that no host parses SVG (SVG 2 §8.2, §9.3, §10, §13).
//!
//! A record is bounded: at most 65,535 nodes, each a group or one shape, in
//! document order, every parent before its children.

use serde::Serialize;

/// One `svg` element's drawing.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Record {
    /// `viewBox` as min-x, min-y, width, height; `None` draws user units as points.
    pub view_box: Option<[f32; 4]>,
    /// `preserveAspectRatio`'s alignment.
    pub align: Align,
    /// `preserveAspectRatio`'s `slice` (otherwise `meet`).
    pub slice: bool,
    /// The literal accessible name, if present. Android and UIKit read bound names
    /// from the scene so instances can share a drawing.
    pub label: Option<String>,
    /// Groups and shapes in document order.
    pub nodes: Vec<Node>,
    /// The values the engine sets after build, each a row (see [`Row`]).
    pub rows: Vec<Row>,
}

impl Record {
    /// The shapes whose dashes are bound, or follow a bound outline or offset. Core Animation cuts
    /// them as they change. The host cuts other dashes into their outline once.
    pub(crate) fn live_dashes(&self) -> std::collections::BTreeSet<u16> {
        let bound = self.rows.iter().filter_map(|row| match row.what {
            Dynamic::Path(n) | Dynamic::Radius(n) | Dynamic::DashOffset(n) | Dynamic::Dashes(n) => Some(n),
            _ => None,
        });
        let shape = |n: u16| self.nodes.get(usize::from(n))?.shape.as_ref();
        let listed = |n| self.rows.iter().any(|row| row.what == Dynamic::Dashes(n));
        bound
            .filter(|&n| shape(n).is_some_and(|s| s.stroke != Paint::None && (!s.dashes.is_empty() || listed(n))))
            .collect()
    }
}

/// `preserveAspectRatio`'s alignment: `none`, or x and y each min, mid or max.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Align {
    None,
    /// x then y, each 0 (min), 1 (mid) or 2 (max).
    Fit(u8, u8),
}

impl Default for Align {
    fn default() -> Self {
        Self::Fit(1, 1)
    }
}

/// A group or a shape.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Node {
    /// Index of the enclosing group; `None` for a child of the `svg`.
    pub parent: Option<u16>,
    /// The node's own `transform` as `[a, b, c, d, e, f]`; ancestors' are theirs.
    pub transform: Option<[f32; 6]>,
    /// Group opacity, composited as one layer (SVG 2 §13.6, CSS Color 4 §15).
    pub opacity: f32,
    /// `None` for a group (`g`).
    pub shape: Option<Shape>,
}

/// A shape with its resolved paint: SVG's inherited paint properties are
/// resolved at build, so a host never cascades.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shape {
    pub geometry: Geometry,
    pub fill: Paint,
    pub fill_opacity: f32,
    pub even_odd: bool,
    pub stroke: Paint,
    pub stroke_opacity: f32,
    /// Stroke width in user units: the host's transform scales it once.
    pub width: f32,
    pub cap: Cap,
    pub join: Join,
    pub miter: f32,
    /// Dash lengths in user units, already repeated to an even count; empty is solid.
    pub dashes: Vec<f32>,
    pub dash_offset: f32,
}

impl Shape {
    pub(crate) fn blank(fill: Paint, width: f32) -> Self {
        Self {
            geometry: Geometry::Path(Vec::new()),
            fill,
            fill_opacity: 1.0,
            even_odd: false,
            stroke: Paint::None,
            stroke_opacity: 1.0,
            width,
            cap: Cap::Butt,
            join: Join::Miter,
            miter: 4.0,
            dashes: Vec::new(),
            dash_offset: 0.0,
        }
    }
}

/// What a shape draws, in its own user units.
///
/// Path data, points, `line`, `polyline` and `polygon` are segments. A
/// circle, an ellipse and a rect keep their compact forms: 4 and 6 numbers
/// against 26 and up to 34 as segments. Their outline, start point and
/// direction are SVG 2 §10's, rebuilt by [`Geometry::segments`] and by the host.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum Geometry {
    Path(Vec<Seg>),
    Ellipse { cx: f32, cy: f32, rx: f32, ry: f32 },
    Rect { x: f32, y: f32, w: f32, h: f32, rx: f32, ry: f32 },
}

impl Geometry {
    pub(crate) fn wire_kind(&self) -> u8 {
        match self {
            Geometry::Path(_) => 1,
            Geometry::Ellipse { .. } => 2,
            Geometry::Rect { .. } => 3,
        }
    }

    pub(crate) fn write(&self, o: &mut Vec<u8>) {
        match self {
            Geometry::Path(segs) => write_segs(o, segs.iter().copied()),
            Geometry::Ellipse { cx, cy, rx, ry } => push_f32s(o, &[*cx, *cy, *rx, *ry]),
            Geometry::Rect { x, y, w, h, rx, ry } => push_f32s(o, &[*x, *y, *w, *h, *rx, *ry]),
        }
    }
}

/// One absolute segment. Relative and shorthand commands, implicit repeats,
/// quadratics (elevated exactly) and arcs (as cubics of at most 90°) are
/// resolved by the build.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub enum Seg {
    Move(f32, f32),
    Line(f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Close,
}

/// A fill or stroke.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Paint {
    None,
    /// `currentColor` where the subtree sets no `color`: the host's
    /// inherited text colour, which follows light and dark.
    Current,
    /// RGBA under a light and a dark scheme (equal when fixed).
    Color {
        light: u32,
        dark: u32,
    },
    /// A value the engine supplies: the index of a [`Row`].
    Row(u16),
    /// A system colour, which an Apple host resolves for the appearance and contrast of the view. One plus
    /// the schema's colour role.
    System(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Cap {
    Butt,
    Round,
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Join {
    Miter,
    Round,
    Bevel,
}

/// A value bound to state: the engine evaluates the binding and the host
/// updates the corresponding layer without replacing the vector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Row {
    /// The plan node whose binding supplies the value.
    pub site: u32,
    pub what: Dynamic,
}

/// The properties that may change after build.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Dynamic {
    Fill,
    Stroke,
    /// `color`, which every `currentColor` below it reads.
    Color,
    /// Bound path data in a baked catalogue names its receiving shape.
    Path(u16),
    Radius(u16),
    StrokeWidth(u16),
    StrokeOpacity(u16),
    DashOffset(u16),
    /// A bound dash list. The record has none for the shape.
    Dashes(u16),
}

impl Dynamic {
    pub(crate) fn tag(self) -> u8 {
        match self {
            Self::Fill => 0,
            Self::Stroke => 1,
            Self::Color => 2,
            Self::Path(_) => 3,
            Self::Radius(_) => 4,
            Self::StrokeWidth(_) => 5,
            Self::StrokeOpacity(_) => 6,
            Self::DashOffset(_) => 7,
            Self::Dashes(_) => 8,
        }
    }

    /// The shape that a bound outline or stroke metric changes.
    pub fn shape(self) -> Option<u16> {
        match self {
            Self::Fill | Self::Stroke | Self::Color => None,
            Self::Path(n)
            | Self::Radius(n)
            | Self::StrokeWidth(n)
            | Self::StrokeOpacity(n)
            | Self::DashOffset(n)
            | Self::Dashes(n) => Some(n),
        }
    }

    /// The same value of the shape that `place` gives for its own.
    pub(crate) fn moved(self, place: impl Fn(u16) -> u16) -> Self {
        match self {
            Self::Fill | Self::Stroke | Self::Color => self,
            Self::Path(n) => Self::Path(place(n)),
            Self::Radius(n) => Self::Radius(place(n)),
            Self::StrokeWidth(n) => Self::StrokeWidth(place(n)),
            Self::StrokeOpacity(n) => Self::StrokeOpacity(place(n)),
            Self::DashOffset(n) => Self::DashOffset(place(n)),
            Self::Dashes(n) => Self::Dashes(place(n)),
        }
    }
}

const KAPPA: f32 = 0.552_284_8;

impl Geometry {
    /// The outline as segments, as SVG 2 §10 defines each shape's path.
    pub fn segments(&self) -> Vec<Seg> {
        use Seg::*;
        match *self {
            Geometry::Path(ref s) => s.clone(),
            Geometry::Ellipse { cx, cy, rx, ry } => {
                let (kx, ky) = (rx * KAPPA, ry * KAPPA);
                vec![
                    Move(cx + rx, cy),
                    Cubic(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry),
                    Cubic(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy),
                    Cubic(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry),
                    Cubic(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy),
                    Close,
                ]
            }
            Geometry::Rect { x, y, w, h, rx, ry } => {
                if rx <= 0.0 || ry <= 0.0 {
                    return vec![Move(x, y), Line(x + w, y), Line(x + w, y + h), Line(x, y + h), Close];
                }
                let (kx, ky, r, b) = (rx * KAPPA, ry * KAPPA, x + w, y + h);
                vec![
                    Move(x + rx, y),
                    Line(r - rx, y),
                    Cubic(r - rx + kx, y, r, y + ry - ky, r, y + ry),
                    Line(r, b - ry),
                    Cubic(r, b - ry + ky, r - rx + kx, b, r - rx, b),
                    Line(x + rx, b),
                    Cubic(x + rx - kx, b, x, b - ry + ky, x, b - ry),
                    Line(x, y + ry),
                    Cubic(x, y + ry - ky, x + rx - kx, y, x + rx, y),
                    Close,
                ]
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Outline {
    pub transform: [f32; 6],
    pub even_odd: bool,
    pub geometry: Geometry,
}

/// What a transition moves on one shape layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum Moving {
    Fill,
    Stroke,
    Outline,
    DashOffset,
}

/// How a bound value of a shape moves to its next value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    pub node: u16,
    pub what: Moving,
    pub timing: exact_motion::NativeTiming,
}

pub type Clips = std::collections::BTreeMap<u16, Vec<Outline>>;

/// The nodes that draw one element inside a loop. The host copies them for each such element in
/// the scene. A loop has a group in the record, which is the parent of its outermost parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Part {
    /// The plan node of the element.
    pub site: u32,
    pub node: u16,
    /// A shape whose fill and stroke have a layer each has a group before them.
    pub nodes: u8,
}

/// A gradient that replaces the one paint of its shape node.
///
/// Colours are interpolated in sRGB without premultiplying them by alpha, SVG 2
/// §14.2's default. The end colours fill the rest of the outline.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Gradient {
    pub node: u16,
    /// From the centre of the unit circle to its edge; otherwise from (0, 0) to (1, 0).
    pub radial: bool,
    /// The map from that circle or line to the shape's user space.
    pub matrix: [f32; 6],
    /// At least two, their offsets never decreasing.
    pub stops: Vec<Stop>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Stop {
    pub offset: f32,
    pub opacity: f32,
    pub paint: Paint,
}

/// The binary form a host reads: little-endian, no padding.
///
/// ```text
/// record  := flags:u8 align:u8 nodes:u16 rows:u16 [viewBox:4f32] [label:u16 len, utf8]
///            node* row* [clipCount:u16 clip*] [gradientCount:u16 gradient*]
///            ... [partCount:u16 part*]
/// clip    := target:u16 count:u16 (kind:u8 evenOdd:u8 transform:6f32 geometry)*
/// gradient := target:u16 radial:u8 stops:u16 matrix:6f32 (offset:f32 opacity:f32 paint)*
/// flags   := 1 viewBox | 2 slice | 4 label | 8 static clips | 16 gradients | 32 system colours
///            (8 and 16 UIKit only, 32 UIKit and AppKit)
/// align   := (0 none | 1 + x + 3y (x, y in 0..3)) | 128 parts of loops (baked catalogues only)
/// part    := node:u16 nodes:u8 site:u32
/// node    := parent:u16 (0xffff none) kind:u8 (0 group 1 path 2 ellipse 3 rect)
///            bits:u8 [transform:6f32] [opacity:f32] shape?
/// bits    := 1 transform | 2 opacity | 4 even-odd | 8 stroke | 16 dashes
///            | 32 fill-opacity | 64 stroke-opacity | 128 dashes that the host cuts as they change
/// shape   := paint(fill) [fill-opacity:f32] [paint(stroke) width:f32 cap:u8 join:u8
///            miter:f32 [count:u8 dash:f32* offset:f32] [stroke-opacity:f32]] geometry
/// paint   := 0 none | 1 current | 2 rgba:u32 | 3 light:u32 dark:u32 | 4 row:u16
///            | 5 role:u8 (with flag 32)
/// path    := count:u16 verb:u8* point:2f32* (verbs 0 move 1 line 2 cubic 3 close)
/// ellipse := 4f32; rect := 6f32
/// row     := site:u32 what:u8 (0 fill 1 stroke 2 color 3 path 4 r 5 width 6 alpha 7 dash offset
///            8 dashes) [shape target:u16]
/// ```
pub fn encode(r: &Record) -> Vec<u8> {
    try_encode(r).expect("vector record exceeds binary wire limits")
}

fn encoded_capacity(r: &Record) -> Result<usize, String> {
    let paint_len = |p| match p {
        Paint::None | Paint::Current => 1,
        Paint::Row(_) => 3,
        Paint::System(_) => 2,
        Paint::Color { light, dark } if light == dark => 5,
        Paint::Color { .. } => 9,
    };
    let mut cap = 6 + usize::from(r.view_box.is_some()) * 16;
    if let Some(label) = &r.label {
        if label.len() > u16::MAX as usize {
            return Err(format!(
                "accessible label is {} bytes (limit 65535); shorten the svg aria-label to at most 65,535 UTF-8 bytes",
                label.len()
            ));
        }
        cap += 2 + label.len();
    }
    for n in &r.nodes {
        cap += 4 + usize::from(n.transform.is_some()) * 24 + usize::from(n.opacity != 1.0) * 4;
        let Some(s) = &n.shape else { continue };
        cap += paint_len(s.fill) + usize::from(s.fill_opacity != 1.0) * 4;
        if s.stroke != Paint::None {
            if s.dashes.len() > u8::MAX as usize {
                return Err(format!(
                    "stroke-dasharray has {} entries (limit 255); shorten the dash list to at most 255 entries",
                    s.dashes.len()
                ));
            }
            let dash = if s.dashes.is_empty() { 0 } else { 5 + s.dashes.len() * 4 };
            cap += paint_len(s.stroke) + 10 + dash + usize::from(s.stroke_opacity != 1.0) * 4;
        }
        cap += match &s.geometry {
            Geometry::Path(segs) => {
                if segs.len() > u16::MAX as usize {
                    return Err(format!(
                        "path has {} segments (limit 65535); simplify or split the path to at most 65,535 segments",
                        segs.len()
                    ));
                }
                2 + segs.len() + segs.iter().copied().map(seg_coord_bytes).sum::<usize>()
            }
            Geometry::Ellipse { .. } => 16,
            Geometry::Rect { .. } => 24,
        };
    }
    // A bound dash list leaves the count and the offset of an empty one.
    let row_len = |what: Dynamic| 5 + usize::from(what.tag() >= 3) * 2 + usize::from(what.tag() == 8) * 5;
    Ok(cap + r.rows.iter().map(|row| row_len(row.what)).sum::<usize>())
}

#[inline]
pub(crate) fn seg_coord_bytes(seg: Seg) -> usize {
    match seg {
        Seg::Move(..) | Seg::Line(..) => 8,
        Seg::Cubic(..) => 24,
        Seg::Close => 0,
    }
}

#[inline]
fn push_f32s(o: &mut Vec<u8>, vals: &[f32]) {
    let mut chunks = vals.chunks_exact(2);
    for p in &mut chunks {
        o.extend_from_slice(&(u64::from(p[0].to_bits()) | (u64::from(p[1].to_bits()) << 32)).to_le_bytes());
    }
    if let [last] = chunks.remainder() {
        o.extend_from_slice(&last.to_le_bytes());
    }
}

pub(crate) fn write_segs<I: ExactSizeIterator<Item = Seg> + Clone>(o: &mut Vec<u8>, segs: I) {
    o.extend_from_slice(&(segs.len() as u16).to_le_bytes());
    o.extend(segs.clone().map(|seg| match seg {
        Seg::Move(..) => 0,
        Seg::Line(..) => 1,
        Seg::Cubic(..) => 2,
        Seg::Close => 3,
    }));
    for seg in segs {
        match seg {
            Seg::Move(x, y) | Seg::Line(x, y) => push_f32s(o, &[x, y]),
            Seg::Cubic(a, b, c, d, e, g) => push_f32s(o, &[a, b, c, d, e, g]),
            Seg::Close => {}
        }
    }
}

/// Checked binary encoding into an existing buffer; refuses any record that exceeds the wire format's integer limits.
pub(crate) fn try_encode_into(r: &Record, o: &mut Vec<u8>) -> Result<(), String> {
    let node_count = u16::try_from(r.nodes.len()).map_err(|_| {
        format!("record has {} nodes (limit {}); simplify the svg to at most 65,535 nodes", r.nodes.len(), u16::MAX)
    })?;
    let row_count = u16::try_from(r.rows.len()).map_err(|_| {
        format!(
            "record has {} dynamic paint rows (limit {}); reduce state-bound paints to at most 65,535",
            r.rows.len(),
            u16::MAX
        )
    })?;
    let cap = encoded_capacity(r)?;
    o.clear();
    o.reserve(cap);
    let align_byte = match r.align {
        Align::None => 0,
        Align::Fit(x, y) => 1 + x + 3 * y,
    };
    o.extend([r.view_box.is_some() as u8 | (r.slice as u8) << 1 | (r.label.is_some() as u8) << 2, align_byte]);
    o.extend(node_count.to_le_bytes());
    o.extend(row_count.to_le_bytes());
    if let Some(vb) = r.view_box {
        push_f32s(o, &vb);
    }
    if let Some(label) = &r.label {
        o.extend((label.len() as u16).to_le_bytes());
        o.extend(label.as_bytes());
    }
    let live = r.live_dashes();
    for (i, n) in r.nodes.iter().enumerate() {
        if n.parent == Some(u16::MAX) {
            return Err(
                "node parent 0xffff collides with the root sentinel; simplify the svg to at most 65,535 nodes".into()
            );
        }
        o.extend(n.parent.unwrap_or(u16::MAX).to_le_bytes());
        let s = n.shape.as_ref();
        let kind = s.map_or(0, |shape| shape.geometry.wire_kind());
        let stroke = s.is_some_and(|s| s.stroke != Paint::None);
        let live = live.contains(&(i as u16));
        let dashed = live || stroke && s.is_some_and(|s| !s.dashes.is_empty());
        let bits = n.transform.is_some() as u8
            | ((n.opacity != 1.0) as u8) << 1
            | (s.is_some_and(|s| s.even_odd) as u8) << 2
            | (stroke as u8) << 3
            | (dashed as u8) << 4
            | (s.is_some_and(|s| s.fill_opacity != 1.0) as u8) << 5
            | ((stroke && s.is_some_and(|s| s.stroke_opacity != 1.0)) as u8) << 6
            | (live as u8) << 7;
        o.extend([kind, bits]);
        if let Some(t) = n.transform {
            push_f32s(o, &t);
        }
        if n.opacity != 1.0 {
            push_f32s(o, &[n.opacity]);
        }
        let Some(s) = s else { continue };
        paint(o, s.fill);
        if s.fill_opacity != 1.0 {
            push_f32s(o, &[s.fill_opacity]);
        }
        if stroke {
            paint(o, s.stroke);
            push_f32s(o, &[s.width]);
            o.extend([s.cap as u8, s.join as u8]);
            push_f32s(o, &[s.miter]);
            if dashed {
                o.push(s.dashes.len() as u8);
                push_f32s(o, &s.dashes);
                push_f32s(o, &[s.dash_offset]);
            }
            if s.stroke_opacity != 1.0 {
                push_f32s(o, &[s.stroke_opacity]);
            }
        }
        s.geometry.write(o);
    }
    for row in &r.rows {
        o.extend(row.site.to_le_bytes());
        o.push(row.what.tag());
        if let Some(node) = row.what.shape() {
            if r.nodes.get(node as usize).is_none_or(|n| n.shape.is_none()) {
                return Err("invalid path row target".into());
            }
            o.extend(node.to_le_bytes());
        }
    }
    Ok(())
}

pub(crate) fn append_clips(o: &mut Vec<u8>, clips: &Clips) -> Result<(), String> {
    if !clips.is_empty() {
        o[0] |= 8;
        o.extend(u16::try_from(clips.len()).map_err(|_| "too many clips")?.to_le_bytes());
        for (&target, shapes) in clips {
            o.extend(target.to_le_bytes());
            o.extend(u16::try_from(shapes.len()).map_err(|_| "too many clip shapes")?.to_le_bytes());
            for shape in shapes {
                o.push(shape.geometry.wire_kind());
                o.push(shape.even_odd as u8);
                push_f32s(o, &shape.transform);
                shape.geometry.write(o);
            }
        }
    }
    Ok(())
}

pub(crate) fn append_gradients(o: &mut Vec<u8>, gradients: &[Gradient]) -> Result<(), String> {
    if !gradients.is_empty() {
        o[0] |= 16;
        o.extend(u16::try_from(gradients.len()).map_err(|_| "too many gradients")?.to_le_bytes());
        for g in gradients {
            o.extend(g.node.to_le_bytes());
            o.push(g.radial as u8);
            o.extend(u16::try_from(g.stops.len()).map_err(|_| "too many gradient stops")?.to_le_bytes());
            push_f32s(o, &g.matrix);
            for stop in &g.stops {
                push_f32s(o, &[stop.offset, stop.opacity]);
                paint(o, stop.paint);
            }
        }
    }
    Ok(())
}

pub(crate) fn append_motions(o: &mut Vec<u8>, motions: &[Motion]) -> Result<(), String> {
    if !motions.is_empty() {
        o[0] |= 64;
        o.extend(u16::try_from(motions.len()).map_err(|_| "too many transitions")?.to_le_bytes());
        for Motion { node, what, timing: t } in motions {
            o.extend(node.to_le_bytes());
            o.extend([*what as u8, t.curve as u8]);
            push_f32s(o, &[t.duration, t.delay]);
            match t.curve {
                5 => push_f32s(o, &[t.stiffness, t.damping, t.mass]),
                6 => push_f32s(o, &t.points),
                _ => {}
            }
        }
    }
    Ok(())
}

/// Appends (shape, `pathLength`) and sets flag 128.
pub(crate) fn append_path_lengths(o: &mut Vec<u8>, lengths: &[(u16, f32)]) -> Result<(), String> {
    if !lengths.is_empty() {
        o[0] |= 128;
        o.extend(u16::try_from(lengths.len()).map_err(|_| "too many path lengths")?.to_le_bytes());
        for (node, units) in lengths {
            o.extend(node.to_le_bytes());
            push_f32s(o, &[*units]);
        }
    }
    Ok(())
}

/// Appends the parts of loops and sets the high bit of the alignment, which a reader without them refuses.
pub(crate) fn append_parts(o: &mut Vec<u8>, parts: &[Part]) -> Result<(), String> {
    if !parts.is_empty() {
        o[1] |= 128;
        o.extend(u16::try_from(parts.len()).map_err(|_| "too many shapes in loops")?.to_le_bytes());
        for part in parts {
            o.extend(part.node.to_le_bytes());
            o.push(part.nodes);
            o.extend(part.site.to_le_bytes());
        }
    }
    Ok(())
}

/// Checked binary encoding; refuses any record that exceeds the wire format's integer limits.
pub fn try_encode(r: &Record) -> Result<Vec<u8>, String> {
    let mut o = Vec::new();
    try_encode_into(r, &mut o)?;
    Ok(o)
}

/// Runtime ceilings for untrusted/streamed `VectorScene` records (`LLP 1210.000` D6.2).
pub const RUNTIME_MAX_NODES: usize = 256;
pub const RUNTIME_MAX_SEGMENTS: usize = 2_048;
/// Ceilings for an outline that follows an app's own state. They bound what one drawing can cost.
pub const OUTLINE_MAX_SEGMENTS: usize = 16_384;
pub const OUTLINE_MAX_BYTES: usize = 524_288;
pub const RUNTIME_MAX_DEPTH: usize = 8;
pub const RUNTIME_MAX_WIRE_BYTES: usize = 65_536;
pub const RUNTIME_MAX_COMPUTED_DASHES: usize = 1_000;
pub const RUNTIME_MIN_DASH_PERIOD: f32 = 0.25;
pub const RUNTIME_MAX_COORD: f32 = 100_000.0;
pub const RUNTIME_MAX_STROKE_WIDTH: f32 = 64.0;
pub const RUNTIME_MAX_MITER_LIMIT: f32 = 10.0;

#[inline]
fn step_seg_len(seg: Seg, (x, y, sx, sy): &mut (f32, f32, f32, f32)) -> f32 {
    match seg {
        Seg::Move(nx, ny) => {
            (*x, *y, *sx, *sy) = (nx, ny, nx, ny);
            0.0
        }
        Seg::Line(nx, ny) => {
            let d = (nx - *x).hypot(ny - *y);
            (*x, *y) = (nx, ny);
            d
        }
        Seg::Cubic(x1, y1, x2, y2, nx, ny) => {
            let d = (x1 - *x).hypot(y1 - *y) + (x2 - x1).hypot(y2 - y1) + (nx - x2).hypot(ny - y2);
            (*x, *y) = (nx, ny);
            d
        }
        Seg::Close => {
            let d = (*sx - *x).hypot(*sy - *y);
            (*x, *y) = (*sx, *sy);
            d
        }
    }
}

/// Conservative upper bound on a shape's perimeter/arc length for dash-budgeting.
pub fn estimate_path_length(g: &Geometry) -> f32 {
    match g {
        Geometry::Ellipse { rx, ry, .. } if rx.is_finite() && ry.is_finite() && *rx > 0.0 && *ry > 0.0 => {
            std::f32::consts::TAU * rx.hypot(*ry)
        }
        Geometry::Rect { w, h, .. } if w.is_finite() && h.is_finite() && *w > 0.0 && *h > 0.0 => 2.0 * (w + h),
        Geometry::Path(segs) => {
            let mut st = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            segs.iter().map(|&seg| step_seg_len(seg, &mut st)).sum()
        }
        _ => 0.0,
    }
}

const TOO_MANY_DASHES: &str = "stroke-dasharray exceeds maximum 1,000 computed dashes";

fn check_dash_budget_parts(len: f32, count: usize, period: f32, bad: bool) -> Result<(), &'static str> {
    if count == 0 {
        Ok(())
    } else if bad {
        Err("stroke-dasharray entry must be finite and non-negative")
    } else if !period.is_finite() {
        Err("stroke-dasharray period must be finite")
    } else if period < RUNTIME_MIN_DASH_PERIOD {
        Err("stroke-dasharray period is below minimum 0.25 user units")
    } else if !len.is_finite() || (len / period) * (count as f32) > RUNTIME_MAX_COMPUTED_DASHES as f32 {
        Err(TOO_MANY_DASHES)
    } else {
        Ok(())
    }
}

/// Counts the dashes along an outline of `path_length` dash units, whatever its length in user units.
pub(crate) fn check_dash_count(path_length: f32, dashes: &[f32]) -> Result<(), &'static str> {
    let count = path_length / dashes.iter().sum::<f32>() * dashes.len() as f32;
    (count <= RUNTIME_MAX_COMPUTED_DASHES as f32).then_some(()).ok_or(TOO_MANY_DASHES)
}

/// Validates dash-array period and total computed dash count before 64x path expansion.
pub fn check_dash_budget(g: &Geometry, dashes: &[f32]) -> Result<(), &'static str> {
    let (period, bad) = dashes.iter().fold((0.0f32, false), |(p, b), &d| (p + d, b || !d.is_finite() || d < 0.0));
    let len = if dashes.is_empty() || bad { 0.0 } else { estimate_path_length(g) };
    check_dash_budget_parts(len, dashes.len(), period, bad)
}

/// Validates a binary vector record against runtime security ceilings without panicking.
pub fn validate_runtime_wire(bytes: &[u8]) -> Result<(), &'static str> {
    parse_runtime::<false, false>(bytes).map(|_| ())
}

/// Decodes and validates a binary vector record against runtime security ceilings without panicking.
pub fn decode_runtime(bytes: &[u8]) -> Result<Record, &'static str> {
    parse_runtime::<true, false>(bytes).map(|r| r.expect("record built").record)
}

/// A record with its clips and gradients, the `pathLength` of its shapes that follow state, and the
/// parts of its loops.
pub(crate) struct Baked {
    pub record: Record,
    pub clips: Clips,
    /// In the order of their shapes.
    pub gradients: Vec<Gradient>,
    pub path_lengths: std::collections::BTreeMap<u16, f32>,
    pub parts: Vec<Part>,
    pub motions: Vec<Motion>,
}

/// Reads a record of an app's own catalogue, which can bind its shapes.
pub(crate) fn decode_drawing(bytes: &[u8]) -> Result<Baked, &'static str> {
    parse_runtime::<true, true>(bytes).map(|r| r.expect("record built"))
}

#[inline]
fn take<'a>(bytes: &'a [u8], at: &mut usize, n: usize) -> Result<&'a [u8], &'static str> {
    let end = at.checked_add(n).filter(|&e| e <= bytes.len()).ok_or("truncated")?;
    let slice = &bytes[*at..end];
    *at = end;
    Ok(slice)
}

#[inline]
fn read_coords<const N: usize>(bytes: &[u8], at: &mut usize) -> Result<[f32; N], &'static str> {
    let raw = take(bytes, at, N * 4)?;
    let mut out = [0.0f32; N];
    for (slot, chunk) in out.iter_mut().zip(raw.chunks_exact(4)) {
        let v = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        if !(v.abs() <= RUNTIME_MAX_COORD) {
            return Err(if v.is_finite() { "coordinate out of [-1e5, 1e5] range" } else { "non-finite float" });
        }
        *slot = v;
    }
    Ok(out)
}

/// Reads an outline of at most `left` segments, and its length if `measure` asks for that.
fn read_geometry<const BUILD: bool>(
    kind: u8,
    bytes: &[u8],
    at: &mut usize,
    left: &mut usize,
    measure: bool,
) -> Result<(Geometry, f32), &'static str> {
    let count = match kind {
        1 => usize::from(u16::from_le_bytes(take(bytes, at, 2)?.try_into().unwrap())),
        2 => 6,
        3 => 10,
        _ => return Err("unknown node kind"),
    };
    *left = left.checked_sub(count).ok_or("total segments exceed 2,048 limit")?;
    let geometry = match kind {
        1 => {
            let verbs = take(bytes, at, count)?;
            let mut segs = Vec::with_capacity(usize::from(BUILD) * count);
            let (mut st, mut total) = ((0.0f32, 0.0f32, 0.0f32, 0.0f32), 0.0f32);
            for &v in verbs {
                let seg = match v {
                    0 => read_coords(bytes, at).map(|[x, y]| Seg::Move(x, y))?,
                    1 => read_coords(bytes, at).map(|[x, y]| Seg::Line(x, y))?,
                    2 => read_coords(bytes, at).map(|[a, b, c, d, x, y]| Seg::Cubic(a, b, c, d, x, y))?,
                    3 => Seg::Close,
                    _ => return Err("unknown path verb"),
                };
                if measure {
                    total += step_seg_len(seg, &mut st);
                }
                if BUILD {
                    segs.push(seg);
                }
            }
            return Ok((Geometry::Path(segs), total));
        }
        2 => read_coords(bytes, at).map(|[cx, cy, rx, ry]| Geometry::Ellipse { cx, cy, rx, ry })?,
        _ => read_coords(bytes, at).map(|[x, y, w, h, rx, ry]| Geometry::Rect { x, y, w, h, rx, ry })?,
    };
    let length = if measure { estimate_path_length(&geometry) } else { 0.0 };
    Ok((geometry, length))
}

fn parse_runtime<const BUILD: bool, const SHAPES: bool>(bytes: &[u8]) -> Result<Option<Baked>, &'static str> {
    // An app's own build made its drawings, so they have no ceilings.
    let most = |runtime: usize| if SHAPES { usize::MAX } else { runtime };
    if bytes.len() > most(RUNTIME_MAX_WIRE_BYTES) {
        return Err("vector wire exceeds 64 KiB budget");
    }
    let mut at = 0usize;
    let u8r = |at: &mut usize| Ok(take(bytes, at, 1)?[0]);
    let u16r = |at: &mut usize| Ok(u16::from_le_bytes(take(bytes, at, 2)?.try_into().unwrap()));
    let u32r = |at: &mut usize| Ok(u32::from_le_bytes(take(bytes, at, 4)?.try_into().unwrap()));
    let f32r = |at: &mut usize| {
        let v = f32::from_le_bytes(take(bytes, at, 4)?.try_into().unwrap());
        v.is_finite().then_some(v).ok_or("non-finite float")
    };
    let flags = u8r(&mut at)?;
    let align = u8r(&mut at)?;
    let loops = SHAPES && align & 128 != 0;
    let align = match (if SHAPES { flags & 7 } else { flags }, if loops { align & !128 } else { align }) {
        (0..=7, 0) => Align::None,
        (0..=7, b @ 1..=9) => Align::Fit((b - 1) % 3, (b - 1) / 3),
        _ => return Err("unknown flags or alignment"),
    };
    let (count, row_count) = (usize::from(u16r(&mut at)?), usize::from(u16r(&mut at)?));
    if count > most(RUNTIME_MAX_NODES) {
        return Err("node count exceeds 256 limit");
    }
    let view_box = if flags & 1 != 0 { Some(read_coords::<4>(bytes, &mut at)?) } else { None };
    let label = if flags & 4 != 0 {
        let n = usize::from(u16r(&mut at)?);
        let s = core::str::from_utf8(take(bytes, &mut at, n)?).map_err(|_| "invalid utf8 label")?;
        BUILD.then(|| s.to_string())
    } else {
        None
    };
    let read_paint = |at: &mut usize| match u8r(at)? {
        0 => Ok(Paint::None),
        1 => Ok(Paint::Current),
        2 => u32r(at).map(|c| Paint::Color { light: c, dark: c }),
        3 => Ok(Paint::Color { light: u32r(at)?, dark: u32r(at)? }),
        4 => u16r(at)
            .and_then(|i| (usize::from(i) < row_count).then_some(Paint::Row(i)).ok_or("paint row index out of range")),
        5 if flags & 32 != 0 => u8r(at).map(Paint::System),
        _ => Err("unknown paint tag"),
    };
    // Each parent needs only its depth and one high bit to mark a shape.
    let (mut few, mut any) = ([0u8; RUNTIME_MAX_NODES], Vec::new());
    let meta: &mut [u8] = if SHAPES {
        any.resize(count, 0);
        &mut any
    } else {
        &mut few
    };
    let mut nodes: Vec<Node> = Vec::with_capacity(usize::from(BUILD) * count.min((bytes.len() - at) / 4));
    let mut moving = std::collections::BTreeSet::new();
    let mut segments = most(RUNTIME_MAX_SEGMENTS);
    for i in 0..count {
        let parent_raw = u16r(&mut at)?;
        let (parent, depth) = if parent_raw == u16::MAX {
            (None, 0u8)
        } else {
            let p = usize::from(parent_raw);
            if p >= i {
                return Err("parent must precede child");
            } else if meta[p] & 0x80 != 0 {
                return Err("parent must be a group");
            }
            (Some(parent_raw), ((meta[p] & 0x7f) + 1).min(0x7f))
        };
        if usize::from(depth) > most(RUNTIME_MAX_DEPTH) {
            return Err("group nesting exceeds depth 8");
        }
        let (kind, bits) = (u8r(&mut at)?, u8r(&mut at)?);
        meta[i] = depth | (u8::from(kind != 0) << 7);
        let transform = if bits & 1 != 0 { Some(read_coords::<6>(bytes, &mut at)?) } else { None };
        let opacity = if bits & 2 != 0 { f32r(&mut at)? } else { 1.0 };
        let shape = if kind != 0 {
            let mut s = Shape::blank(read_paint(&mut at)?, 0.0);
            s.fill_opacity = if bits & 32 != 0 { f32r(&mut at)? } else { 1.0 };
            s.even_odd = bits & 4 != 0;
            let (mut dash_count, mut dash_period, mut neg_dash) = (0usize, 0.0f32, false);
            if bits & 8 != 0 {
                s.stroke = read_paint(&mut at)?;
                s.width = f32r(&mut at)?;
                if !(0.0..=if SHAPES { f32::MAX } else { RUNTIME_MAX_STROKE_WIDTH }).contains(&s.width) {
                    return Err("stroke width exceeds 64 limit");
                }
                const CAPS: [Cap; 3] = [Cap::Butt, Cap::Round, Cap::Square];
                const JOINS: [Join; 3] = [Join::Miter, Join::Round, Join::Bevel];
                s.cap = CAPS.get(usize::from(u8r(&mut at)?)).copied().unwrap_or(Cap::Butt);
                s.join = JOINS.get(usize::from(u8r(&mut at)?)).copied().unwrap_or(Join::Miter);
                s.miter = f32r(&mut at)?;
                if !(1.0..=if SHAPES { f32::MAX } else { RUNTIME_MAX_MITER_LIMIT }).contains(&s.miter) {
                    return Err("miter limit out of [1, 10]");
                }
                if bits & 128 != 0 && !SHAPES {
                    return Err("moving dashes need a baked record");
                }
                if bits & 16 != 0 {
                    dash_count = usize::from(u8r(&mut at)?);
                    s.dashes.reserve(usize::from(BUILD) * dash_count.min((bytes.len() - at) / 4));
                    for _ in 0..dash_count {
                        let d = f32r(&mut at)?;
                        neg_dash |= d < 0.0;
                        dash_period += d;
                        if BUILD {
                            s.dashes.push(d);
                        }
                    }
                    s.dash_offset = f32r(&mut at)?;
                }
                if bits & 64 != 0 {
                    s.stroke_opacity = f32r(&mut at)?;
                }
            }
            let (geometry, path_len) = read_geometry::<BUILD>(kind, bytes, &mut at, &mut segments, dash_count > 0)?;
            if bits & 128 == 0 {
                check_dash_budget_parts(path_len, dash_count, dash_period, neg_dash)?;
            } else if neg_dash {
                return Err("stroke-dasharray entry must be finite and non-negative");
            } else {
                // They are counted with the values of the shape.
                moving.insert(i as u16);
            }
            s.geometry = geometry;
            BUILD.then_some(s)
        } else {
            None
        };
        if BUILD {
            nodes.push(Node { parent, transform, opacity, shape });
        }
    }
    if row_count > (bytes.len() - at) / 5 {
        return Err("truncated");
    }
    let mut rows = Vec::with_capacity(usize::from(BUILD) * row_count);
    for _ in 0..row_count {
        let site = u32r(&mut at)?;
        const ROWS: [Dynamic; 3] = [Dynamic::Fill, Dynamic::Stroke, Dynamic::Color];
        const SHAPE_ROWS: [fn(u16) -> Dynamic; 6] = [
            Dynamic::Path,
            Dynamic::Radius,
            Dynamic::StrokeWidth,
            Dynamic::StrokeOpacity,
            Dynamic::DashOffset,
            Dynamic::Dashes,
        ];
        let tag = usize::from(u8r(&mut at)?);
        let what = match (ROWS.get(tag), SHAPE_ROWS.get(tag.wrapping_sub(3))) {
            (Some(what), _) => *what,
            (None, Some(what)) if SHAPES => {
                let n = u16r(&mut at)?;
                if usize::from(n) >= count || meta[usize::from(n)] & 0x80 == 0 {
                    return Err("a row for no shape");
                }
                what(n)
            }
            _ => return Err("invalid runtime vector row"),
        };
        if BUILD {
            rows.push(Row { site, what });
        }
    }
    let mut clips = Clips::new();
    if flags & 8 != 0 {
        for _ in 0..u16r(&mut at)? {
            let (target, outlines) = (u16r(&mut at)?, u16r(&mut at)?);
            if usize::from(target) >= count {
                return Err("a clip for no node");
            }
            let mut read = || {
                let (kind, even_odd) = (u8r(&mut at)?, u8r(&mut at)? != 0);
                let transform = read_coords(bytes, &mut at)?;
                let (geometry, _) = read_geometry::<BUILD>(kind, bytes, &mut at, &mut segments, false)?;
                Ok(Outline { transform, even_odd, geometry })
            };
            clips.insert(target, (0..outlines).map(|_| read()).collect::<Result<_, &str>>()?);
        }
    }
    let mut gradients: Vec<Gradient> = Vec::new();
    if flags & 16 != 0 {
        for _ in 0..u16r(&mut at)? {
            let (node, radial, stops) = (u16r(&mut at)?, u8r(&mut at)? != 0, u16r(&mut at)?);
            if meta.get(usize::from(node)).is_none_or(|meta| meta & 0x80 == 0) || stops == 0 {
                return Err("a gradient for no shape");
            } else if gradients.last().is_some_and(|last| last.node >= node) {
                return Err("gradients out of the order of their shapes");
            }
            let matrix = read_coords(bytes, &mut at)?;
            let mut read = || Ok(Stop { offset: f32r(&mut at)?, opacity: f32r(&mut at)?, paint: read_paint(&mut at)? });
            let stops = (0..stops).map(|_| read()).collect::<Result<_, &str>>()?;
            gradients.push(Gradient { node, radial, matrix, stops });
        }
    }
    let mut motions = Vec::new();
    if flags & 64 != 0 {
        for _ in 0..u16r(&mut at)? {
            const MOVING: [Moving; 4] = [Moving::Fill, Moving::Stroke, Moving::Outline, Moving::DashOffset];
            let node = u16r(&mut at)?;
            let what = *MOVING.get(usize::from(u8r(&mut at)?)).ok_or("a transition of an unknown value")?;
            if meta.get(usize::from(node)).is_none_or(|meta| meta & 0x80 == 0) {
                return Err("a transition for no shape");
            }
            let mut timing = exact_motion::NativeTiming { curve: u8r(&mut at)?.into(), ..Default::default() };
            [timing.duration, timing.delay] = [f32r(&mut at)?, f32r(&mut at)?];
            match timing.curve {
                5 => [timing.stiffness, timing.damping, timing.mass] = [f32r(&mut at)?, f32r(&mut at)?, f32r(&mut at)?],
                6 => timing.points = [f32r(&mut at)?, f32r(&mut at)?, f32r(&mut at)?, f32r(&mut at)?],
                _ => {}
            }
            motions.push(Motion { node, what, timing });
        }
    }
    let mut path_lengths = std::collections::BTreeMap::new();
    if flags & 128 != 0 {
        for _ in 0..u16r(&mut at)? {
            let (n, units) = (u16r(&mut at)?, f32r(&mut at)?);
            if !rows.iter().any(|row: &Row| row.what.shape() == Some(n)) || units <= 0.0 {
                return Err("a path length for no bound shape");
            }
            path_lengths.insert(n, units);
        }
    }
    let mut parts = Vec::new();
    if loops {
        for _ in 0..u16r(&mut at)? {
            parts.push(Part { node: u16r(&mut at)?, nodes: u8r(&mut at)?, site: u32r(&mut at)? });
        }
        check_parts(&parts, &nodes, &rows)?;
    }
    if at != bytes.len() {
        return Err("trailing bytes");
    }
    let record = Record { view_box, align, slice: flags & 2 != 0, label, nodes, rows };
    if SHAPES && moving != record.live_dashes() {
        return Err("moving dashes need a row of their shape");
    }
    Ok(BUILD.then_some(Baked { record, clips, gradients, path_lengths, parts, motions }))
}

/// Each part is a node in a group with the shapes it splits into. Its rows name only those.
fn check_parts(parts: &[Part], nodes: &[Node], rows: &[Row]) -> Result<(), &'static str> {
    let mut inside = vec![false; nodes.len()];
    let mut end = 0;
    for part in parts {
        let (first, next) = (usize::from(part.node), usize::from(part.node) + usize::from(part.nodes));
        if part.nodes == 0 || first < end || next > nodes.len() || nodes[first].parent.is_none() {
            return Err("a part of a loop outside its group");
        }
        if nodes[first + 1..next].iter().any(|n| n.parent != Some(part.node)) {
            return Err("a part of a loop with nodes of another");
        }
        let own = |n: u16| (first..next).contains(&usize::from(n));
        if rows.iter().any(|r| r.what.shape().is_some_and(|n| own(n) != (r.site == part.site))) {
            return Err("a row for a shape of another part");
        }
        inside[first..next].fill(true);
        end = next;
    }
    let strays = nodes.iter().enumerate().any(|(i, n)| !inside[i] && n.parent.is_some_and(|p| inside[usize::from(p)]));
    if strays {
        Err("a node inside a loop belongs to no part")
    } else {
        Ok(())
    }
}

/// `o` starts with the flags of the record.
fn paint(o: &mut Vec<u8>, p: Paint) {
    match p {
        Paint::None => o.push(0),
        Paint::Current => o.push(1),
        Paint::Color { light, dark } if light == dark => {
            o.push(2);
            o.extend(light.to_le_bytes());
        }
        Paint::Color { light, dark } => {
            o.push(3);
            o.extend(light.to_le_bytes());
            o.extend(dark.to_le_bytes());
        }
        Paint::Row(i) => {
            o.push(4);
            o.extend(i.to_le_bytes());
        }
        Paint::System(role) => {
            o[0] |= 32;
            o.extend([5, role]);
        }
    }
}
