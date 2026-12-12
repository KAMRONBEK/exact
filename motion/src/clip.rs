//! A box's `clip-path` as an animatable value (LLP 1003.003 D2, D4).
//!
//! @ref CSS Masking 1 §5.1 (`clip-path`, "Animation type: by computed
//! value"); CSS Shapes 1 §3 (basic shapes, "Interpolation of Basic Shapes")
//!
//! One grammar parses `none`, basic shapes (`inset()`, `polygon()`,
//! `circle()`, `ellipse()` with `px` / `%` lengths) and `path([<fill-rule>,]?
//! <string>)`, shared by `exact-motion` (`@keyframes` and `transition`) and
//! `exact-kernel` (`ClipPath`). Each length keeps `[px, pct]` so mixed units
//! interpolate componentwise as CSS `calc()`, matching `ClipGeometry.swift`.

use crate::path::{PathValue, MAX_PATH_COMMANDS};
use std::fmt::Write as _;

/// Most vertices one animated `polygon()` keyframe may carry.
pub const MAX_POLYGON_POINTS: usize = 1024;

/// A CSS `<length-percentage>` in `clip-path`: `px + pct%` of the reference
/// box dimension. Keeping both components lets `px` and `%` interpolate
/// smoothly without knowing the box size during motion sampling.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ClipLength {
    /// Fixed offset in CSS pixels.
    pub px: f64,
    /// Percentage of the reference extent (`100.0` is `100%`).
    pub pct: f64,
}

impl ClipLength {
    /// `0px`.
    pub const ZERO: Self = Self { px: 0.0, pct: 0.0 };

    /// A fixed CSS pixel length.
    pub fn px(v: f64) -> Self {
        Self {
            px: clean_zero(v),
            pct: 0.0,
        }
    }

    /// A percentage length.
    pub fn pct(v: f64) -> Self {
        Self {
            px: 0.0,
            pct: clean_zero(v),
        }
    }

    /// Whether both components are zero.
    pub fn is_zero(self) -> bool {
        self.px == 0.0 && self.pct == 0.0
    }

    /// Whether both components are finite.
    pub fn is_finite(self) -> bool {
        self.px.is_finite() && self.pct.is_finite()
    }

    /// Whether either component is negative: for a parsed length, which has
    /// one unit, whether it is.
    fn is_negative(self) -> bool {
        self.px < 0.0 || self.pct < 0.0
    }

    /// Componentwise linear interpolation (an easing that overshoots
    /// extrapolates), each component held to `f32`'s range, which the hosts
    /// receive. A large pixel part and percentage part can cancel at the
    /// box's size, so neither is limited further before [`Self::resolve`].
    pub fn lerp(self, to: Self, progress: f64) -> Self {
        let lerp = |a: f64, b: f64| clean_zero((a + (b - a) * progress).clamp(-F32_MAX, F32_MAX));
        Self {
            px: lerp(self.px, to.px),
            pct: lerp(self.pct, to.pct),
        }
    }

    /// [`Self::lerp`] for nonnegative radii: clamps pure-unit overshoots at 0
    /// so a negative pixel radius never collides with Apple's `[-1, 0]` /
    /// `[-2, 0]` keyword sentinels; mixed-unit pairs clamp at box resolution.
    pub fn lerp_nonnegative(self, to: Self, progress: f64) -> Self {
        let mut out = self.lerp(to, progress);
        if out.pct == 0.0 {
            out.px = out.px.max(0.0);
        } else if out.px == 0.0 {
            out.pct = out.pct.max(0.0);
        } else if out.px < 0.0 && out.pct < 0.0 {
            out = Self::ZERO;
        }
        out
    }

    /// Resolve against a reference box extent in pixels.
    pub fn resolve(self, basis: f32) -> f32 {
        finite_f32(self.px + self.pct * f64::from(basis) / 100.0)
    }

    /// Typed `[px, pct]` payload sent to Apple presenters (`ClipGeometry`).
    pub fn data(self) -> [f32; 2] {
        [self.px as f32, self.pct as f32]
    }

    /// Parse a single CSS `<length-percentage>` (`px`, `%`, or unitless `0`).
    fn parse(s: &str) -> Option<Self> {
        let (n, percent, unit) = if let Some(n) = s.strip_suffix('%') {
            (n, true, true)
        } else if let Some(n) = s.strip_suffix("px") {
            (n, false, true)
        } else {
            (s, false, false)
        };
        if !is_css_number(n) {
            return None;
        }
        let value = exact_num::parse_f32(n).ok()?;
        if !value.is_finite() || (!unit && value != 0.0) {
            return None;
        }
        Some(if value == 0.0 {
            Self::ZERO
        } else if percent {
            Self::pct(f64::from(value))
        } else {
            Self::px(f64::from(value))
        })
    }

    /// Canonical CSS text (`0px`, `50%`, `12px`, or `calc(4px + 25%)`).
    pub fn to_css(self) -> String {
        if self.pct == 0.0 {
            format!("{}px", exact_num::Shortest32(self.px as f32))
        } else if self.px == 0.0 {
            format!("{}%", exact_num::Shortest32(self.pct as f32))
        } else {
            format!(
                "calc({}px + {}%)",
                exact_num::Shortest32(self.px as f32),
                exact_num::Shortest32(self.pct as f32)
            )
        }
    }
}

/// A `circle()` or `ellipse()` radius: a length-percentage or a side keyword.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ClipRadius {
    /// An explicit nonnegative `<length-percentage>`.
    Length(ClipLength),
    /// `closest-side`.
    Closest,
    /// `farthest-side`.
    Farthest,
}

impl ClipRadius {
    fn parse(s: &str) -> Option<Self> {
        match s {
            "closest-side" => Some(Self::Closest),
            "farthest-side" => Some(Self::Farthest),
            _ => ClipLength::parse(s)
                .filter(|v| !v.is_negative())
                .map(Self::Length),
        }
    }

    /// CSS Shapes 1, "Interpolation of Basic Shapes": circle and ellipse
    /// radii interpolate only when neither end is `closest-side` or
    /// `farthest-side`.
    pub fn interpolable(self, other: Self) -> bool {
        matches!((self, other), (Self::Length(_), Self::Length(_)))
    }

    /// Interpolate two [`Self::Length`] radii.
    pub fn lerp(self, to: Self, progress: f64) -> Self {
        match (self, to) {
            (Self::Length(a), Self::Length(b)) => Self::Length(a.lerp_nonnegative(b, progress)),
            _ => {
                debug_assert!(false, "ClipRadius::lerp requires two Length radii");
                self
            }
        }
    }

    /// Whether numeric components are finite.
    pub fn is_finite(self) -> bool {
        match self {
            Self::Length(v) => v.is_finite(),
            Self::Closest | Self::Farthest => true,
        }
    }

    /// Resolve against center coordinate and box extent.
    pub fn resolve(self, center: f32, extent: f32) -> f32 {
        let a = center.abs();
        let b = finite_f32(f64::from(extent) - f64::from(center)).abs();
        match self {
            Self::Closest => a.min(b),
            Self::Farthest => a.max(b),
            Self::Length(v) => v.resolve(extent).max(0.0),
        }
    }

    /// Typed `[px, pct]` payload sent to Apple presenters: `[-1, 0]` for
    /// `closest-side`, `[-2, 0]` for `farthest-side`.
    pub fn data(self) -> [f32; 2] {
        match self {
            Self::Closest => [-1.0, 0.0],
            Self::Farthest => [-2.0, 0.0],
            Self::Length(v) => v.data(),
        }
    }

    /// Canonical CSS text.
    pub fn to_css(self) -> String {
        match self {
            Self::Closest => "closest-side".into(),
            Self::Farthest => "farthest-side".into(),
            Self::Length(v) => v.to_css(),
        }
    }
}

/// A box's `clip-path` value for motion and parsing: `none`, CSS Shapes 1
/// basic shapes, or `path()`.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum ClipValue {
    /// `none` — no clipping.
    #[default]
    None,
    /// `path([<fill-rule>,]? <string>)`, every command absolute.
    Path {
        /// `evenodd` rather than the default `nonzero`.
        even_odd: bool,
        /// The path data, every command absolute.
        path: PathValue,
    },
    /// `polygon([<fill-rule>,]? <x> <y>, …)`.
    Polygon {
        /// `evenodd` rather than the default `nonzero`.
        even_odd: bool,
        /// Vertices `[x, y]`, at least one.
        points: Vec<[ClipLength; 2]>,
    },
    /// `inset(<edges> [round <rx> / <ry>])`.
    Inset {
        /// Top, right, bottom, left offsets.
        edges: [ClipLength; 4],
        /// Horizontal corner radii (TL, TR, BR, BL).
        rx: [ClipLength; 4],
        /// Vertical corner radii (TL, TR, BR, BL).
        ry: [ClipLength; 4],
    },
    /// `circle(<radius> at <cx> <cy>)`.
    Circle {
        /// Center `[cx, cy]`.
        center: [ClipLength; 2],
        /// Radius or side keyword.
        radius: ClipRadius,
    },
    /// `ellipse(<rx> <ry> at <cx> <cy>)`.
    Ellipse {
        /// Center `[cx, cy]`.
        center: [ClipLength; 2],
        /// Horizontal and vertical radii or side keywords.
        radii: [ClipRadius; 2],
    },
}

impl ClipValue {
    /// Whether this is `none`.
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    /// Parse CSS `clip-path` for a box (`none`, basic shapes, or `path()`).
    /// Returns `None` on malformed syntax, unsupported functions or `url()`.
    pub fn parse(css: &str) -> Option<Self> {
        let css = css.trim();
        if css.eq_ignore_ascii_case("none") {
            return Some(Self::None);
        }
        // `path()` preserves case inside its quoted SVG data (`m` != `M`).
        if let Some(inner) = exact_color::function_args(css, "path") {
            let inner = inner.trim();
            let (even_odd, inner) = match inner.split_once(',') {
                Some((rule, rest)) if !rule.trim_start().starts_with(['"', '\'']) => {
                    (parse_fill_rule(rule.trim())?, rest.trim())
                }
                _ => (false, inner),
            };
            let quote = inner.chars().next()?;
            if quote != '\'' && quote != '"' {
                return None;
            }
            let data = inner.strip_prefix(quote)?.strip_suffix(quote)?;
            if data.contains(quote) {
                return None;
            }
            let path = PathValue::parse_whole(data)?;
            return Some(Self::Path { even_odd, path });
        }
        parse_basic(css)
    }

    /// Whether the two clips interpolate smoothly (CSS Shapes 1,
    /// "Interpolation of Basic Shapes"): same kind, matching fill rule,
    /// matching vertex/command structure, and
    /// no `closest-side`/`farthest-side` keywords on `circle()`/`ellipse()`.
    pub fn interpolable(&self, other: &ClipValue) -> bool {
        match (self, other) {
            (Self::None, Self::None) => true,
            (
                Self::Path {
                    even_odd: a,
                    path: pa,
                },
                Self::Path {
                    even_odd: b,
                    path: pb,
                },
            ) => a == b && pa.interpolable(pb),
            (
                Self::Polygon {
                    even_odd: a,
                    points: pa,
                },
                Self::Polygon {
                    even_odd: b,
                    points: pb,
                },
            ) => a == b && pa.len() == pb.len(),
            (Self::Inset { .. }, Self::Inset { .. }) => true,
            (Self::Circle { radius: a, .. }, Self::Circle { radius: b, .. }) => a.interpolable(*b),
            (Self::Ellipse { radii: a, .. }, Self::Ellipse { radii: b, .. }) => {
                a[0].interpolable(b[0]) && a[1].interpolable(b[1])
            }
            _ => false,
        }
    }

    /// The clip at `progress` from `self` to `to`, which must be
    /// [`ClipValue::interpolable`] with it.
    pub fn lerp(&self, to: &ClipValue, progress: f64) -> ClipValue {
        debug_assert!(self.interpolable(to));
        match (self, to) {
            (Self::None, Self::None) => Self::None,
            (Self::Path { even_odd, path: a }, Self::Path { path: b, .. }) => Self::Path {
                even_odd: *even_odd,
                path: a.lerp(b, progress),
            },
            (
                Self::Polygon {
                    even_odd,
                    points: a,
                },
                Self::Polygon { points: b, .. },
            ) => Self::Polygon {
                even_odd: *even_odd,
                points: a
                    .iter()
                    .zip(b)
                    .map(|(p, q)| [p[0].lerp(q[0], progress), p[1].lerp(q[1], progress)])
                    .collect(),
            },
            (
                Self::Inset {
                    edges: ea,
                    rx: rxa,
                    ry: rya,
                },
                Self::Inset {
                    edges: eb,
                    rx: rxb,
                    ry: ryb,
                },
            ) => Self::Inset {
                edges: std::array::from_fn(|i| ea[i].lerp(eb[i], progress)),
                rx: std::array::from_fn(|i| rxa[i].lerp_nonnegative(rxb[i], progress)),
                ry: std::array::from_fn(|i| rya[i].lerp_nonnegative(ryb[i], progress)),
            },
            (
                Self::Circle {
                    center: ca,
                    radius: ra,
                },
                Self::Circle {
                    center: cb,
                    radius: rb,
                },
            ) => Self::Circle {
                center: [ca[0].lerp(cb[0], progress), ca[1].lerp(cb[1], progress)],
                radius: ra.lerp(*rb, progress),
            },
            (
                Self::Ellipse {
                    center: ca,
                    radii: ra,
                },
                Self::Ellipse {
                    center: cb,
                    radii: rb,
                },
            ) => Self::Ellipse {
                center: [ca[0].lerp(cb[0], progress), ca[1].lerp(cb[1], progress)],
                radii: [ra[0].lerp(rb[0], progress), ra[1].lerp(rb[1], progress)],
            },
            _ => unreachable!("ClipValue::lerp requires interpolable values"),
        }
    }

    /// Whether every numeric component is finite.
    pub fn is_finite(&self) -> bool {
        match self {
            Self::None => true,
            Self::Path { path, .. } => path.is_finite(),
            Self::Polygon { points, .. } => {
                points.iter().all(|p| p[0].is_finite() && p[1].is_finite())
            }
            Self::Inset { edges, rx, ry } => {
                edges.iter().chain(rx).chain(ry).all(|l| l.is_finite())
            }
            Self::Circle { center, radius } => {
                center[0].is_finite() && center[1].is_finite() && radius.is_finite()
            }
            Self::Ellipse { center, radii } => {
                center[0].is_finite()
                    && center[1].is_finite()
                    && radii[0].is_finite()
                    && radii[1].is_finite()
            }
        }
    }

    /// Check keyframe and wire payload invariants (nonempty paths/polygons,
    /// valid command verbs, finite numbers, nonnegative radii, and explicit
    /// size caps). A keyframe's value is authored, so each radius has one
    /// unit and is negative when either part is: CSS Shapes 1 refuses a
    /// negative radius, and Apple reads `[-1, 0]` and `[-2, 0]` as the side
    /// keywords ([`ClipRadius::data`]).
    pub fn validate_keyframe(&self) -> Result<(), crate::animation::AnimationError> {
        use crate::animation::AnimationError;
        if !self.is_finite() {
            return Err(AnimationError::NonFinite("keyframe value"));
        }
        let negative = |r: &ClipRadius| matches!(r, ClipRadius::Length(l) if l.is_negative());
        match self {
            Self::Inset { rx, ry, .. } if rx.iter().chain(ry).any(|l| l.is_negative()) => {
                return Err(AnimationError::InvalidClip);
            }
            Self::Circle { radius, .. } if negative(radius) => {
                return Err(AnimationError::InvalidClip);
            }
            Self::Ellipse { radii, .. } if radii.iter().any(negative) => {
                return Err(AnimationError::InvalidClip);
            }
            _ => {}
        }
        match self {
            Self::Path { path, .. } => {
                if path.0.len() > MAX_PATH_COMMANDS {
                    return Err(AnimationError::TooManyPathCommands);
                }
                if path.0.is_empty()
                    || path.0[0].verb != b'M'
                    || !path.0.iter().all(|c| crate::path::arity(c.verb).is_some())
                {
                    return Err(AnimationError::InvalidClip);
                }
            }
            Self::Polygon { points, .. } => {
                if points.len() > MAX_POLYGON_POINTS {
                    return Err(AnimationError::TooManyPolygonPoints);
                }
                if points.is_empty() {
                    return Err(AnimationError::InvalidClip);
                }
            }
            Self::None | Self::Inset { .. } | Self::Circle { .. } | Self::Ellipse { .. } => {}
        }
        Ok(())
    }

    /// The clip as CSS writes it (for `@keyframes` emission and debugging).
    pub fn to_css(&self) -> String {
        let list = |v: &[ClipLength]| v.iter().map(|n| n.to_css()).collect::<Vec<_>>().join(" ");
        match self {
            Self::None => "none".into(),
            Self::Path { even_odd, path } => {
                let rule = if *even_odd { "evenodd, " } else { "" };
                format!("path({rule}'{}')", path.to_d())
            }
            Self::Polygon { even_odd, points } => {
                let mut out = String::from("polygon(");
                if *even_odd {
                    out.push_str("evenodd, ");
                }
                for (i, p) in points.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    let _ = write!(out, "{} {}", p[0].to_css(), p[1].to_css());
                }
                out.push(')');
                out
            }
            Self::Inset { edges, rx, ry } => {
                let has_round = rx.iter().chain(ry).any(|r| !r.is_zero());
                if has_round {
                    format!("inset({} round {} / {})", list(edges), list(rx), list(ry))
                } else {
                    format!("inset({})", list(edges))
                }
            }
            Self::Circle { center, radius } => {
                format!("circle({} at {})", radius.to_css(), list(center))
            }
            Self::Ellipse { center, radii } => format!(
                "ellipse({} {} at {})",
                radii[0].to_css(),
                radii[1].to_css(),
                list(center)
            ),
        }
    }
}

fn clean_zero(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

const F32_MAX: f64 = f32::MAX as f64;

fn finite_f32(v: f64) -> f32 {
    v.clamp(-F32_MAX, F32_MAX) as f32
}

/// CSS Syntax 3 §4.3.3 `<number>`: `[+-]?(\d+|\d*\.\d+)([eE][+-]?\d+)?`.
fn is_css_number(n: &str) -> bool {
    let unsigned = n.strip_prefix(['+', '-']).unwrap_or(n);
    if unsigned.is_empty() {
        return false;
    }
    let (mantissa, exp) = match unsigned.split_once(['e', 'E']) {
        Some((m, e)) => (m, Some(e)),
        None => (unsigned, None),
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let valid_mantissa = match mantissa.split_once('.') {
        Some((int, frac)) => (int.is_empty() || digits(int)) && digits(frac),
        None => digits(mantissa),
    };
    let valid_exp = match exp {
        Some(e) => digits(e.strip_prefix(['+', '-']).unwrap_or(e)),
        None => true,
    };
    valid_mantissa && valid_exp
}

fn parse_fill_rule(s: &str) -> Option<bool> {
    if s.eq_ignore_ascii_case("nonzero") {
        Some(false)
    } else if s.eq_ignore_ascii_case("evenodd") {
        Some(true)
    } else {
        None
    }
}

fn four_lengths(s: &str, positive: bool) -> Option<[ClipLength; 4]> {
    let v: Vec<_> = s
        .split_ascii_whitespace()
        .map(ClipLength::parse)
        .collect::<Option<_>>()?;
    if positive && v.iter().any(|n| n.is_negative()) {
        return None;
    }
    Some(match v.as_slice() {
        [a] => [*a; 4],
        [a, b] => [*a, *b, *a, *b],
        [a, b, c] => [*a, *b, *c, *b],
        [a, b, c, d] => [*a, *b, *c, *d],
        _ => return None,
    })
}

fn parse_position(tokens: &[&str]) -> Option<[ClipLength; 2]> {
    let axis = |s: &str, low: &str, high: &str| match s {
        "center" => Some(ClipLength::pct(50.0)),
        s if s == low => Some(ClipLength::ZERO),
        s if s == high => Some(ClipLength::pct(100.0)),
        s => ClipLength::parse(s),
    };
    match tokens {
        [] => None,
        ["top" | "bottom"] => Some([ClipLength::pct(50.0), axis(tokens[0], "top", "bottom")?]),
        [x] => Some([axis(x, "left", "right")?, ClipLength::pct(50.0)]),
        [x, y] => {
            if matches!(*x, "top" | "bottom") || matches!(*y, "left" | "right") {
                if !matches!(*x, "top" | "bottom" | "center")
                    || !matches!(*y, "left" | "right" | "center")
                {
                    return None;
                }
                Some([axis(y, "left", "right")?, axis(x, "top", "bottom")?])
            } else {
                Some([axis(x, "left", "right")?, axis(y, "top", "bottom")?])
            }
        }
        _ => None,
    }
}

fn parse_basic(css: &str) -> Option<ClipValue> {
    let lower = css.to_ascii_lowercase();
    let (name, body) = lower.split_once('(')?;
    let body = body.strip_suffix(')')?.trim();
    if body.contains(['(', ')']) {
        return None;
    }
    match name {
        "polygon" => {
            let mut even_odd = false;
            let mut parts = body.split(',').peekable();
            if let Some(r) = parts.peek().and_then(|p| parse_fill_rule(p.trim())) {
                even_odd = r;
                parts.next();
            }
            let points = parts
                .map(|part| {
                    let v: Vec<_> = part.split_ascii_whitespace().collect();
                    match v.as_slice() {
                        [x, y] => Some([ClipLength::parse(x)?, ClipLength::parse(y)?]),
                        _ => None,
                    }
                })
                .collect::<Option<Vec<_>>>()?;
            if points.is_empty() {
                return None;
            }
            Some(ClipValue::Polygon { even_odd, points })
        }
        "inset" => {
            if let Some((before, after)) = body.split_once("round") {
                if !before.ends_with(char::is_whitespace) || !after.starts_with(char::is_whitespace)
                {
                    return None;
                }
            }
            let (edges, round) = body
                .split_once("round")
                .map_or((body, None), |(e, r)| (e, Some(r)));
            let edges = four_lengths(edges, false)?;
            let (rx, ry) = if let Some(r) = round {
                let (x, y) = r.split_once('/').unwrap_or((r, r));
                (four_lengths(x, true)?, four_lengths(y, true)?)
            } else {
                ([ClipLength::ZERO; 4], [ClipLength::ZERO; 4])
            };
            Some(ClipValue::Inset { edges, rx, ry })
        }
        "circle" | "ellipse" => {
            let tokens: Vec<_> = body.split_ascii_whitespace().collect();
            let at = tokens
                .iter()
                .position(|s| *s == "at")
                .unwrap_or(tokens.len());
            let center = if at == tokens.len() {
                [ClipLength::pct(50.0); 2]
            } else {
                parse_position(&tokens[at + 1..])?
            };
            if name == "circle" {
                let radius = match &tokens[..at] {
                    [] => ClipRadius::Closest,
                    [r] => ClipRadius::parse(r)?,
                    _ => return None,
                };
                Some(ClipValue::Circle { center, radius })
            } else {
                let radii = match &tokens[..at] {
                    [] => [ClipRadius::Closest; 2],
                    [x, y] => [ClipRadius::parse(x)?, ClipRadius::parse(y)?],
                    _ => return None,
                };
                Some(ClipValue::Ellipse { center, radii })
            }
        }
        _ => None,
    }
}
