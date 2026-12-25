//! Local gradient paint. A definition is read once, then resolved to the user
//! space of each shape it paints, so that no host looks up an ID or a unit.

use super::*;

/// A coordinate before the shape or viewport that measures it is known.
#[derive(Clone, Copy)]
enum Coordinate {
    Number(f32),
    Fraction(f32),
}

pub(super) struct Source {
    radial: bool,
    user_space: bool,
    /// `x1 y1 x2 y2`, or `cx cy r`.
    at: [Coordinate; 4],
    transform: svg::Affine,
    stops: Vec<Stop>,
}

fn coordinate(v: Value) -> Option<Coordinate> {
    if let Value::Str(s) = v {
        if let Some(n) = s.trim().strip_suffix('%') {
            return n.parse().ok().filter(|n: &f32| n.is_finite()).map(|n| Coordinate::Fraction(n / 100.0));
        }
    }
    length(v).map(Coordinate::Number)
}

impl<'a, const META: bool> Lowering<'a, META> {
    /// The index of a gradient reference, when `v` is one this catalogue draws.
    pub(super) fn gradient_reference(&mut self, site: u32, style: StyleId, v: Value) -> Option<u16> {
        let Value::Str(text) = v else { return None };
        let Some(KPaint::Url(id)) = KPaint::parse(text).filter(|_| self.catalogue == Catalogue::Uikit) else {
            return None;
        };
        if text.split_once(')').is_some_and(|(_, rest)| !rest.trim().is_empty()) {
            let what = format!("the fallback colour in {} {text:?}", attribute_name(style));
            self.refuse_binding(site, BindingKind::Style, style as u16, what, "Write url(#id) alone");
        }
        let index = u16::try_from(self.scratch.paints.len()).ok();
        match index {
            Some(_) => self.scratch.paints.push((site, style, id)),
            None => self.refuse(site, "more than 65,535 gradient references", "Set the paint once on a group"),
        }
        index
    }

    /// Read a `linearGradient` or `radialGradient` and its stops.
    pub(super) fn gradient(&mut self, site: u32, ty: NodeType, inherited: &Inherited) {
        let (plan, tag) = (self.plan, ty.svg_tag().unwrap_or("gradient"));
        self.refuse_regions(site);
        let mut b = Bindings::default();
        b.fill(plan, site);
        let radial = ty == NodeType::SvgRadialGradient;
        let full = if radial { 0.5 } else { 0.0 };
        let mut source = Source {
            radial,
            user_space: false,
            at: [full, full, if radial { 0.5 } else { 1.0 }, 0.0].map(Coordinate::Fraction),
            transform: svg::IDENTITY,
            stops: Vec::new(),
        };
        let mut name = None;
        for &(id, v) in &b.props {
            let prop = PropId::from_wire(id);
            let axis = [PropId::X1, PropId::Y1, PropId::X2, PropId::Y2].iter().position(|&p| prop == Some(p));
            let fix = match (prop, v) {
                (Some(PropId::TestId), _) => continue,
                (Some(PropId::Id), Value::Str(id)) => {
                    name = Some(id);
                    continue;
                }
                (Some(PropId::Id), _) => continue,
                (Some(PropId::GradientUnits), Value::Str(units @ ("userSpaceOnUse" | "objectBoundingBox"))) => {
                    source.user_space = units == "userSpaceOnUse";
                    continue;
                }
                (Some(PropId::GradientUnits), _) => "Write objectBoundingBox or userSpaceOnUse",
                (Some(PropId::SpreadMethod), Value::Str("pad")) => continue,
                (Some(PropId::SpreadMethod), _) => "Repeat the stops, or remove it: the end colours fill the rest",
                (Some(PropId::GradientTransform), Value::Str(t)) => match TransformList::parse(t).map(|l| l.matrix()) {
                    Some(m) if m.iter().all(|v| v.is_finite()) => {
                        source.transform = m;
                        continue;
                    }
                    _ => "Write translate, scale, rotate, skewX, skewY or matrix",
                },
                (Some(PropId::Fx | PropId::Fy | PropId::Fr), _) => {
                    "Remove it: the vector catalogue starts a radial gradient at cx and cy"
                }
                (Some(_), v) if axis.is_some() && !radial => match coordinate(v) {
                    Some(c) => {
                        source.at[axis.unwrap()] = c;
                        continue;
                    }
                    None => "Write a literal number or percentage",
                },
                _ => "Remove it",
            };
            let what = prop.map_or_else(|| format!("property id {id}"), attribute_name);
            self.refuse_binding(site, BindingKind::Prop, id, format!("{what} {v:?} on <{tag}>"), fix);
        }
        let mut current = inherited.current;
        for &(id, v) in &b.styles {
            let style = StyleId::from_bit(id.into());
            let axis = [StyleId::Cx, StyleId::Cy, StyleId::R].iter().position(|&s| style == Some(s));
            let fix = match (style, axis) {
                (Some(StyleId::TextColor), _) if v != Value::Bound => {
                    current = self.color(site, Dynamic::Color, v, current).unwrap_or(current);
                    continue;
                }
                (_, Some(i)) if radial => match coordinate(v) {
                    Some(c) => {
                        source.at[i] = c;
                        continue;
                    }
                    None => "Write a literal number or percentage",
                },
                _ => "Remove it, or write a literal color",
            };
            let what = style.map_or_else(|| format!("style id {id}"), attribute_name);
            self.refuse_binding(site, BindingKind::Style, id, format!("{what} {v:?} on <{tag}>"), fix);
        }
        for &(_, _, child) in slice_by_site(self.children, site, |&(p, _, _)| p) {
            self.stop(child, current, &mut b, &mut source.stops);
        }
        self.define(site, ty, name, Vec::new(), Some(source));
    }

    fn stop(&mut self, site: u32, inherited: Paint, b: &mut Bindings<'a>, stops: &mut Vec<Stop>) {
        self.refuse_regions(site);
        b.fill(self.plan, site);
        let unit = |v| match coordinate(v)? {
            Coordinate::Number(n) | Coordinate::Fraction(n) => Some(n.clamp(0.0, 1.0)),
        };
        let mut stop = Stop { offset: 0.0, opacity: 1.0, paint: Paint::Color { light: 0xff, dark: 0xff } };
        for &(id, v) in &b.props {
            match (PropId::from_wire(id), unit(v)) {
                (Some(PropId::TestId | PropId::Id), _) => {}
                (Some(PropId::Offset), Some(n)) => stop.offset = n,
                (p, _) => self.refuse_binding(
                    site,
                    BindingKind::Prop,
                    id,
                    format!("{} {v:?} on <stop>", p.map_or_else(|| format!("property id {id}"), attribute_name)),
                    "Write a literal offset from 0 to 1 or a percentage",
                ),
            }
        }
        // `currentColor` reads the stop's own `color`, whatever the order they are written in.
        let get = |s: StyleId| b.styles.iter().find(|&&(id, v)| id == s as u16 && v != Value::Bound).map(|&(_, v)| v);
        let current =
            get(StyleId::TextColor).and_then(|v| self.color(site, Dynamic::Color, v, inherited)).unwrap_or(inherited);
        for &(id, v) in &b.styles {
            match (StyleId::from_bit(id.into()), unit(v)) {
                (Some(StyleId::TextColor | StyleId::StopColor), _) if v != Value::Bound => {}
                (Some(StyleId::StopOpacity), Some(n)) => stop.opacity = n,
                (s, _) => self.refuse_binding(
                    site,
                    BindingKind::Style,
                    id,
                    format!("{} {v:?} on <stop>", s.map_or_else(|| format!("style id {id}"), attribute_name)),
                    "Write a literal stop-color and a literal stop-opacity from 0 to 1",
                ),
            }
        }
        if let Some(v) = get(StyleId::StopColor) {
            // Reading it as a `color` refuses `none` and references, which a stop cannot take.
            stop.paint = self.color(site, Dynamic::Color, v, current).unwrap_or(current);
        }
        // An offset below an earlier one moves up to it (SVG 2 §14.2.4).
        stop.offset = stops.last().map_or(stop.offset, |s| s.offset.max(stop.offset));
        stops.push(stop);
    }

    /// Give each painted node its gradient, or the one colour or none that the gradient amounts to.
    pub(super) fn resolve_gradients(&mut self) -> Vec<Gradient> {
        let mut out = Vec::new();
        let mut budget = usize::from(u16::MAX);
        let paints = std::mem::take(&mut self.scratch.paints);
        for (site, style, id) in &paints {
            match self.scratch.definitions.get_mut(id.as_str()) {
                Some(def) if def.gradient.is_some() => def.used = true,
                _ => self.refuse_binding(
                    *site,
                    BindingKind::Style,
                    *style as u16,
                    format!("{} with missing gradient {id:?}", attribute_name(style)),
                    "Define one linearGradient or radialGradient with that id in the same svg",
                ),
            }
        }
        for (node, reference) in std::mem::take(&mut self.scratch.painted) {
            let (site, _, id) = &paints[usize::from(reference)];
            let Some(source) = self.scratch.definitions.get(id.as_str()).and_then(|d| d.gradient.as_ref()) else {
                continue;
            };
            let view = self.scratch.record.view_box.map(|[_, _, w, h]| (w, h));
            let shape = self.scratch.record.nodes[usize::from(node)].shape.as_mut().unwrap();
            let stroke = shape.fill == Paint::None;
            let last = source.stops.last();
            let (paint, opacity) = match (source.matrix(&shape.geometry, view), last) {
                (Err(what), _) => {
                    let fix = "Add a viewBox and keep coordinates within 100,000 user units";
                    self.refuse(*site, what, fix);
                    continue;
                }
                (Ok(Fill::Nothing), _) | (_, None) => (Paint::None, 1.0),
                (Ok(Fill::Matrix(matrix)), Some(_)) if source.stops.len() > 1 => {
                    let Some(left) = budget.checked_sub(source.stops.len()) else {
                        self.refuse(*site, "more than 65,535 gradient stops across its shapes", "Use fewer stops");
                        return out;
                    };
                    budget = left;
                    out.push(Gradient { node, radial: source.radial, matrix, stops: source.stops.clone() });
                    continue;
                }
                (Ok(_), Some(s)) => (s.paint, s.opacity),
            };
            if stroke {
                (shape.stroke, shape.stroke_opacity) = (paint, shape.stroke_opacity * opacity);
            } else {
                (shape.fill, shape.fill_opacity) = (paint, shape.fill_opacity * opacity);
            }
        }
        out
    }
}

enum Fill {
    Nothing,
    /// The last stop alone, where the gradient has no length (SVG 2 §14.2.2 and §14.2.3).
    Last,
    Matrix(svg::Affine),
}

impl Source {
    /// The map from the gradient's unit line or unit circle to the shape's user space.
    fn matrix(&self, geometry: &Geometry, view: Option<(f32, f32)>) -> Result<Fill, &'static str> {
        let (units, basis) = if self.user_space {
            (svg::IDENTITY, view)
        } else {
            let Some((x, y, w, h)) = bounds(geometry).filter(|b| b.2 > 0.0 && b.3 > 0.0) else {
                return Ok(Fill::Nothing);
            };
            ([w, 0.0, 0.0, h, x, y], Some((1.0, 1.0)))
        };
        let read = |i: usize| match (self.at[i], basis) {
            (Coordinate::Number(n), _) => Ok(n),
            (Coordinate::Fraction(0.0), _) => Ok(0.0),
            (Coordinate::Fraction(n), Some((w, h))) => Ok(n * match (i, self.radial) {
                (0, _) | (2, false) => w,
                (2, true) => ((w * w + h * h) / 2.0).sqrt(),
                _ => h,
            }),
            (Coordinate::Fraction(_), None) => Err("a gradient percentage in user space without a viewBox"),
        };
        let [a, b, c, d] = [read(0)?, read(1)?, read(2)?, read(3)?];
        let line = if self.radial { [c, 0.0, 0.0, c, a, b] } else { [c - a, d - b, b - d, c - a, a, b] };
        let outer = svg::mul(units, self.transform);
        let matrix = svg::mul(outer, line);
        if !matrix.iter().all(|v| v.abs() <= RUNTIME_MAX_COORD) {
            return Err("a gradient outside the drawing's coordinate range");
        }
        Ok(match (outer[0] * outer[3] - outer[1] * outer[2] == 0.0, line[0] == 0.0 && line[1] == 0.0) {
            (true, _) => Fill::Nothing,
            (_, true) => Fill::Last,
            _ => Fill::Matrix(matrix),
        })
    }
}

/// The fill box of SVG 2 §8.10: x, y, width and height.
fn bounds(geometry: &Geometry) -> Option<(f32, f32, f32, f32)> {
    match *geometry {
        Geometry::Ellipse { cx, cy, rx, ry } => Some((cx - rx, cy - ry, 2.0 * rx, 2.0 * ry)),
        Geometry::Rect { x, y, w, h, .. } => Some((x, y, w, h)),
        Geometry::Path(ref segs) => svg::Path(
            segs.iter()
                .map(|s| match *s {
                    Seg::Move(x, y) => KSeg::Move(x, y),
                    Seg::Line(x, y) => KSeg::Line(x, y),
                    Seg::Cubic(a, b, c, d, x, y) => KSeg::Cubic(a, b, c, d, x, y),
                    Seg::Close => KSeg::Close,
                })
                .collect(),
        )
        .bounds(),
    }
}
