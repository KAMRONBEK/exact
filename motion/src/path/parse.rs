//! SVG path data to absolute drawing segments and to absolute commands: one
//! parser for an SVG element's `d` (the kernel's) and for `clip-path: path()`
//! (here, where `@keyframes` parse it, LLP 1003.003 D2).
//!
//! @ref LLP 1055 D1; SVG 2 §9.3 (the grammar), §9.5.4 (error handling:
//! render up to the last good segment), Implementation Notes §B.2.4–B.2.5
//! (arcs to centre form, out-of-range radii)
//!
//! Quadratics and arcs become cubics, so a painter needs four verbs.
//!
//! Every coordinate of a parsed path is finite. A coordinate `f32` cannot
//! hold (a relative sum, a reflected control point, an arc's cubic) is an
//! error, as a number it cannot hold is, and ends the path there (§9.5.4).
//! A moving path, whose numbers stay inside ±2^24 (LLP 1003.003 D2), has
//! none: a reflected control point lies at most twice that range beyond
//! the one it reflects, and a scaled arc draws no further than `arc` allows.

use crate::path::{PathCommand, PathValue};

/// One absolute flattened drawing segment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathSeg {
    /// Start a subpath.
    Move(f32, f32),
    /// A straight line to a point.
    Line(f32, f32),
    /// A cubic Bézier: two control points, then the end.
    Cubic(f32, f32, f32, f32, f32, f32),
    /// Close the subpath back to its start.
    Close,
}

impl PathSeg {
    /// Whether every coordinate lies within ±`range`.
    pub fn within(&self, range: f32) -> bool {
        let inside = |coordinates: &[f32]| coordinates.iter().all(|v| v.abs() <= range);
        match *self {
            PathSeg::Move(x, y) | PathSeg::Line(x, y) => inside(&[x, y]),
            PathSeg::Cubic(x1, y1, x2, y2, x, y) => inside(&[x1, y1, x2, y2, x, y]),
            PathSeg::Close => true,
        }
    }
}

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
}

impl Lexer<'_> {
    fn skip(&mut self) {
        while self.i < self.s.len()
            && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r' | b'\x0c')
        {
            self.i += 1;
        }
    }
    fn skip_sep(&mut self) {
        self.skip();
        if self.i < self.s.len() && self.s[self.i] == b',' {
            self.i += 1;
            self.skip();
        }
    }
    fn number(&mut self) -> Option<f32> {
        self.skip_sep();
        let start = self.i;
        let s = self.s;
        let mut i = self.i;
        if i < s.len() && matches!(s[i], b'+' | b'-') {
            i += 1;
        }
        let digits = |i: &mut usize| {
            let from = *i;
            while *i < s.len() && s[*i].is_ascii_digit() {
                *i += 1;
            }
            *i > from
        };
        let int = digits(&mut i);
        let mut frac = false;
        if i < s.len() && s[i] == b'.' {
            i += 1;
            frac = digits(&mut i);
        }
        if !int && !frac {
            return None;
        }
        if i < s.len() && matches!(s[i], b'e' | b'E') {
            let mut j = i + 1;
            if j < s.len() && matches!(s[j], b'+' | b'-') {
                j += 1;
            }
            if digits(&mut j) {
                i = j;
            }
        }
        let text = std::str::from_utf8(&s[start..i]).ok()?;
        let v = exact_num::parse_f64(text).ok()? as f32;
        self.i = i;
        v.is_finite().then_some(v)
    }
    fn flag(&mut self) -> Option<bool> {
        self.skip_sep();
        let f = match self.s.get(self.i)? {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };
        self.i += 1;
        Some(f)
    }
    fn command(&mut self) -> Option<u8> {
        self.skip_sep();
        let c = *self.s.get(self.i)?;
        c.is_ascii_alphabetic().then(|| {
            self.i += 1;
            c
        })
    }
    fn at_number(&mut self) -> bool {
        self.skip_sep();
        self.s
            .get(self.i)
            .is_some_and(|c| c.is_ascii_digit() || matches!(c, b'+' | b'-' | b'.'))
    }
}

/// Cursor state shared by parsing from text and flattening a [`PathValue`].
#[derive(Default)]
struct Cursor {
    cx: f32,
    cy: f32,
    sx: f32,
    sy: f32,
    last_ctrl: Option<(u8, f32, f32)>,
    open: bool,
}

impl Cursor {
    /// Draw one absolute command into `out`; `false`, drawing nothing, for a
    /// verb that is not one, a number that is not finite, or a segment past
    /// `f32` (§9.5.4).
    fn push(&mut self, verb: u8, args: &[f32; 7], out: &mut Vec<PathSeg>) -> bool {
        if crate::path::arity(verb).is_none() || !args.iter().all(|v| v.is_finite()) {
            return false;
        }
        let before = out.len();
        if verb != b'M' && verb != b'Z' && !self.open {
            // Drawing after a close continues from the subpath's start.
            out.push(PathSeg::Move(self.cx, self.cy));
            self.open = true;
        }
        let mut ctrl = None;
        match verb {
            b'M' => {
                let (x, y) = (args[0], args[1]);
                out.push(PathSeg::Move(x, y));
                (self.cx, self.cy, self.sx, self.sy) = (x, y, x, y);
                self.open = true;
            }
            b'Z' => {
                if self.open {
                    out.push(PathSeg::Close);
                }
                (self.cx, self.cy) = (self.sx, self.sy);
                self.open = false;
            }
            b'L' => {
                let (x, y) = (args[0], args[1]);
                out.push(PathSeg::Line(x, y));
                (self.cx, self.cy) = (x, y);
            }
            b'H' => {
                let x = args[0];
                out.push(PathSeg::Line(x, self.cy));
                self.cx = x;
            }
            b'V' => {
                let y = args[0];
                out.push(PathSeg::Line(self.cx, y));
                self.cy = y;
            }
            b'C' => {
                let (x1, y1, x2, y2, x, y) = (args[0], args[1], args[2], args[3], args[4], args[5]);
                out.push(PathSeg::Cubic(x1, y1, x2, y2, x, y));
                ctrl = Some((b'C', x2, y2));
                (self.cx, self.cy) = (x, y);
            }
            b'S' => {
                let (x1, y1) = match self.last_ctrl {
                    Some((b'C', px, py)) => (reflect(self.cx, px), reflect(self.cy, py)),
                    _ => (self.cx, self.cy),
                };
                let (x2, y2, x, y) = (args[0], args[1], args[2], args[3]);
                out.push(PathSeg::Cubic(x1, y1, x2, y2, x, y));
                ctrl = Some((b'C', x2, y2));
                (self.cx, self.cy) = (x, y);
            }
            b'Q' => {
                let (qx, qy, x, y) = (args[0], args[1], args[2], args[3]);
                out.push(quad(self.cx, self.cy, qx, qy, x, y));
                ctrl = Some((b'Q', qx, qy));
                (self.cx, self.cy) = (x, y);
            }
            b'T' => {
                let (qx, qy) = match self.last_ctrl {
                    Some((b'Q', px, py)) => (reflect(self.cx, px), reflect(self.cy, py)),
                    _ => (self.cx, self.cy),
                };
                let (x, y) = (args[0], args[1]);
                out.push(quad(self.cx, self.cy, qx, qy, x, y));
                ctrl = Some((b'Q', qx, qy));
                (self.cx, self.cy) = (x, y);
            }
            b'A' => {
                let (rx, ry, rot) = (args[0], args[1], args[2]);
                let large = args[3] != 0.0;
                let sweep = args[4] != 0.0;
                let (x, y) = (args[5], args[6]);
                arc(out, (self.cx, self.cy), rx, ry, rot, large, sweep, (x, y));
                (self.cx, self.cy) = (x, y);
            }
            _ => unreachable!("`arity` admits only the ten absolute verbs"),
        }
        if !out[before..].iter().all(|seg| seg.within(f32::MAX)) {
            out.truncate(before);
            return false;
        }
        self.last_ctrl = ctrl;
        true
    }
}

/// Parse SVG path data `d`, returning its flattened segments, each authored
/// command's end index in the segment list, whether every byte was consumed
/// cleanly, and the absolute [`PathCommand`]s.
pub fn parse_svg(d: &str) -> (Vec<PathSeg>, Vec<usize>, bool, Vec<PathCommand>) {
    let mut ends = Vec::new();
    let mut commands = Vec::new();
    let mut lx = Lexer {
        s: d.as_bytes(),
        i: 0,
    };
    let mut out = Vec::new();
    let mut cursor = Cursor::default();
    let mut cmd: Option<u8> = None;
    let mut clean = false;
    loop {
        let start = lx.i;
        let c = if let Some(c) = lx.command() {
            c
        } else if let Some(previous) = cmd.filter(|_| lx.at_number()) {
            // An implicit repeat; a repeated move is a line.
            match previous {
                b'M' => b'L',
                b'm' => b'l',
                b'Z' | b'z' => break, // closepath has no implicit arguments
                c => c,
            }
        } else {
            clean = true; // between commands: every other `break` is an error
            break;
        };
        if out.is_empty() && !matches!(c, b'M' | b'm') {
            break;
        }
        let rel = c.is_ascii_lowercase();
        let (ox, oy) = if rel {
            (cursor.cx, cursor.cy)
        } else {
            (0.0, 0.0)
        };
        let upper = c.to_ascii_uppercase();
        macro_rules! num {
            () => {
                match lx.number() {
                    Some(v) => v,
                    None => break,
                }
            };
        }
        let mut args = [0f32; 7];
        match upper {
            b'M' | b'L' | b'T' => {
                args[0] = num!() + ox;
                args[1] = num!() + oy;
            }
            b'Z' => {}
            b'H' => args[0] = num!() + ox,
            b'V' => args[0] = num!() + oy,
            b'C' => {
                args[0] = num!() + ox;
                args[1] = num!() + oy;
                args[2] = num!() + ox;
                args[3] = num!() + oy;
                args[4] = num!() + ox;
                args[5] = num!() + oy;
            }
            b'S' | b'Q' => {
                args[0] = num!() + ox;
                args[1] = num!() + oy;
                args[2] = num!() + ox;
                args[3] = num!() + oy;
            }
            b'A' => {
                let (rx, ry, rot) = (num!(), num!(), num!());
                let Some(large) = lx.flag() else { break };
                let Some(sweep) = lx.flag() else { break };
                let (x, y) = (num!() + ox, num!() + oy);
                let flag = |f: bool| if f { 1.0 } else { 0.0 };
                args = [rx, ry, rot, flag(large), flag(sweep), x, y];
            }
            _ => break,
        }
        if !cursor.push(upper, &args, &mut out) {
            break;
        }
        debug_assert!(lx.i > start, "a path command must consume input");
        cmd = Some(c);
        commands.push(PathCommand {
            verb: upper,
            args: args.map(f64::from),
        });
        ends.push(out.len());
    }
    let whole = clean && lx.i == lx.s.len() && !d.trim_end().ends_with(',');
    (out, ends, whole, commands)
}

/// Flatten an already-normalized [`PathValue`] directly into drawing segments
/// without formatting and re-lexing CSS text. Returns `None` if empty or if any
/// command is invalid or overflows `f32::MAX`.
pub fn flatten(path: &PathValue) -> Option<Vec<PathSeg>> {
    if path.0.is_empty() || path.0[0].verb != b'M' {
        return None;
    }
    let mut out = Vec::with_capacity(path.0.len());
    let mut cursor = Cursor::default();
    for cmd in &path.0 {
        let mut args = [0f32; 7];
        for (slot, &v) in args.iter_mut().zip(&cmd.args) {
            let f = v as f32;
            if !f.is_finite() {
                return None;
            }
            *slot = f;
        }
        if !cursor.push(cmd.verb, &args, &mut out) {
            return None;
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Parse SVG `points`: pairs of numbers; an odd trailing coordinate is dropped,
/// and a syntax error ends the list, as browsers do.
pub fn parse_points(text: &str) -> Vec<(f32, f32)> {
    let mut lx = Lexer {
        s: text.as_bytes(),
        i: 0,
    };
    let mut out = Vec::new();
    while let Some(x) = lx.number() {
        let Some(y) = lx.number() else { break };
        out.push((x, y));
    }
    out
}

/// `p` reflected in `c`. In `f64`: twice `c` can be past `f32` where the
/// point is not.
fn reflect(c: f32, p: f32) -> f32 {
    (2.0 * f64::from(c) - f64::from(p)) as f32
}

/// A quadratic as the cubic that draws it. In `f64`: each control point
/// lies between two of the quadratic's points, whose difference can be past
/// `f32`.
fn quad(x0: f32, y0: f32, qx: f32, qy: f32, x: f32, y: f32) -> PathSeg {
    let raise =
        |end: f32, q: f32| (f64::from(end) + 2.0 / 3.0 * (f64::from(q) - f64::from(end))) as f32;
    PathSeg::Cubic(
        raise(x0, qx),
        raise(y0, qy),
        raise(x, qx),
        raise(y, qy),
        x,
        y,
    )
}

/// An elliptical arc as cubics (SVG 2 Implementation Notes §B.2.4–B.2.5).
///
/// Radii too small to span the end points are scaled up until they do
/// (§B.2.5 step 3), so as one radius nears zero the other grows without
/// bound: an `rx` of 1e-40 across 100 units scales an `ry` of 10 to 5e42.
/// A scaled arc draws where its cubics stay inside ±2^24
/// ([`PathValue::LIMIT`]). One that leaves that range may reach as far from
/// its centre as the end points are from it and from the origin together,
/// which is as far as the arc's own numbers reach, and 2^24 further. Past
/// that the arc is the line a zero radius draws (§B.2.5 step 1).
#[allow(clippy::too_many_arguments)]
fn arc(
    out: &mut Vec<PathSeg>,
    (x1, y1): (f32, f32),
    rx: f32,
    ry: f32,
    rotation: f32,
    large: bool,
    sweep: bool,
    (x2, y2): (f32, f32),
) {
    if x1 == x2 && y1 == y2 {
        return;
    }
    let (mut rx, mut ry) = (rx.abs() as f64, ry.abs() as f64);
    if rx == 0.0 || ry == 0.0 {
        out.push(PathSeg::Line(x2, y2));
        return;
    }
    let phi = (rotation as f64).to_radians();
    let (sin, cos) = phi.sin_cos();
    let (x1d, y1d, x2d, y2d) = (x1 as f64, y1 as f64, x2 as f64, y2 as f64);
    let dx = (x1d - x2d) / 2.0;
    let dy = (y1d - y2d) / 2.0;
    let x1p = cos * dx + sin * dy;
    let y1p = -sin * dx + cos * dy;
    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    let mut far = false;
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
        let from_origin = [x1d, y1d, x2d, y2d]
            .iter()
            .fold(0.0, |m: f64, v| m.max(v.abs()));
        far = rx.max(ry) > dx.hypot(dy) + from_origin + PathValue::LIMIT;
    }
    let num = (rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p).max(0.0);
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let mut coef = if den == 0.0 { 0.0 } else { (num / den).sqrt() };
    if large == sweep {
        coef = -coef;
    }
    let cxp = coef * rx * y1p / ry;
    let cyp = -coef * ry * x1p / rx;
    let cx = cos * cxp - sin * cyp + (x1d + x2d) / 2.0;
    let cy = sin * cxp + cos * cyp + (y1d + y2d) / 2.0;
    let angle = |ux: f64, uy: f64, vx: f64, vy: f64| {
        let dot = ux * vx + uy * vy;
        let len = (ux * ux + uy * uy).sqrt() * (vx * vx + vy * vy).sqrt();
        let a = (dot / len).clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 {
            -a
        } else {
            a
        }
    };
    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;
    let theta1 = angle(1.0, 0.0, ux, uy);
    let mut delta = angle(ux, uy, vx, vy) % std::f64::consts::TAU;
    if !sweep && delta > 0.0 {
        delta -= std::f64::consts::TAU;
    } else if sweep && delta < 0.0 {
        delta += std::f64::consts::TAU;
    }
    let pieces = (delta.abs() / std::f64::consts::FRAC_PI_2).ceil().max(1.0) as usize;
    let step = delta / pieces as f64;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let point = |t: f64| {
        let (s, c) = t.sin_cos();
        (
            cx + rx * c * cos - ry * s * sin,
            cy + rx * c * sin + ry * s * cos,
        )
    };
    let deriv = |t: f64| {
        let (s, c) = t.sin_cos();
        (-rx * s * cos - ry * c * sin, -rx * s * sin + ry * c * cos)
    };
    let first = out.len();
    let mut t = theta1;
    for i in 0..pieces {
        let t2 = t + step;
        let (p0, d0) = (point(t), deriv(t));
        let (p3, d3) = (point(t2), deriv(t2));
        let end = if i + 1 == pieces { (x2d, y2d) } else { p3 };
        out.push(PathSeg::Cubic(
            (p0.0 + k * d0.0) as f32,
            (p0.1 + k * d0.1) as f32,
            (p3.0 - k * d3.0) as f32,
            (p3.1 - k * d3.1) as f32,
            end.0 as f32,
            end.1 as f32,
        ));
        t = t2;
    }
    let limit = PathValue::LIMIT as f32;
    if far && !out[first..].iter().all(|seg| seg.within(limit)) {
        out.truncate(first);
        out.push(PathSeg::Line(x2, y2));
    }
}
