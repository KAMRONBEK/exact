//! Draw the shared vector compiler's bounded records on the GTK surface.
use super::*;
use exact_core_engine::VectorNodeRow;
use exact_scene::{Kind, Snapshot};
use exact_vector::{
    record::{self, Align, Cap, Dynamic, Join, Paint, Record, Seg},
    shapes::{Drawing, Element},
};
use gtk4::cairo;
use std::sync::Arc;

pub(super) type Catalogue = HashMap<u32, Arc<Drawing>>;
type Ink = (u32, u32, u32);

pub(super) fn symbols(images: &api::Images) -> Result<HashMap<String, Arc<Record>>, String> {
    images
        .files
        .iter()
        .filter(|(key, _)| key.starts_with("symbol:"))
        .map(|(key, bytes)| Ok((key.clone(), Arc::new(record::decode_runtime(bytes)?))))
        .collect()
}

pub(super) fn decode(app: &api::App) -> Result<Catalogue, String> {
    app.vectors
        .iter()
        .map(|(&site, bytes)| Ok((site, Arc::new(Drawing::read(bytes)?))))
        .collect()
}

#[derive(Clone, PartialEq)]
pub(super) struct Graphic {
    record: Arc<Record>,
    current: Ink,
    paint: Vec<Ink>,
    size: (i32, i32),
}

/// The colours that a platform role has in `palette`, light and dark. Another ink stays as it is.
fn resolved(ink: Ink, palette: impl FnOnce() -> crate::paint::Palette) -> Ink {
    let (2, role, _) = ink else {
        return ink;
    };
    let palette = palette();
    let shown = |dark| crate::paint::Palette { dark, ..palette }.tint(None, Some(role as u8));
    match (shown(false), shown(true)) {
        (Some(light), Some(dark)) => (1, light, dark),
        _ => (0, 0, 0),
    }
}

// Site numbers identify the drawing. Node numbers distinguish repeated
// instances of that drawing, each with its own paint and shapes.
pub(super) fn resolve(
    scene: &Snapshot,
    catalogue: &Catalogue,
    rows: &[VectorNodeRow],
    palette: impl Fn(u32) -> crate::paint::Palette,
) -> Result<HashMap<u32, Graphic>, String> {
    let mut roots = HashMap::new();
    let mut parts = HashMap::<u32, (Vec<Element<'_>>, Vec<&VectorNodeRow>)>::new();
    for row in rows {
        let mut id = row.node;
        loop {
            let item = scene.item(id).ok_or("vector node left its scene")?;
            if Kind::of(item.node.kind) == Some(Kind::Svg) {
                if id == row.node {
                    let size = (
                        item.node.width.round() as i32,
                        item.node.height.round() as i32,
                    );
                    let current = resolved(row.current, || palette(id));
                    roots.insert(id, (row.site, current, size));
                }
                let (elements, rows) = parts.entry(id).or_default();
                elements.push(Element {
                    node: row.node,
                    parent: scene.parent(row.node),
                    site: row.site,
                    shape: &row.shape,
                });
                rows.push(row);
                break;
            }
            id = scene.parent(id).ok_or("vector part has no root")?;
        }
    }
    roots
        .into_iter()
        .map(|(id, (site, current, size))| {
            let (elements, rows) = &parts[&id];
            let now = catalogue
                .get(&site)
                .ok_or("vector has no compiled geometry")?
                .now(elements);
            let mut paint = Vec::with_capacity(now.from.len());
            for (key, from) in now.record.rows.iter().zip(now.from) {
                let value = rows[from.ok_or("missing dynamic vector paint")?];
                let ink = match key.what {
                    Dynamic::Fill => value.fill,
                    Dynamic::Stroke => value.stroke,
                    // A row of a shape keeps its place, because a paint names its row by number.
                    _ => value.current,
                };
                paint.push(resolved(ink, || palette(value.node)));
            }
            Ok((
                id,
                Graphic {
                    record: now.record,
                    current,
                    paint,
                    size,
                },
            ))
        })
        .collect()
}

/// Render a validated vector without dynamic paint bindings.
#[cfg(feature = "showcase")]
pub fn draw_static(
    record: &Arc<Record>,
    area: &DrawingArea,
    cr: &cairo::Context,
    width: f64,
    height: f64,
) -> Result<(), cairo::Error> {
    let dark = area.settings().is_gtk_application_prefer_dark_theme();
    cr.save()?;
    Graphic::symbol(record, None, (0, 0)).draw(cr, width, height, dark, area.color())?;
    cr.restore()
}

impl Graphic {
    pub(super) fn symbol(record: &Arc<Record>, tint: Option<[u32; 2]>, size: (i32, i32)) -> Self {
        Self {
            record: record.clone(),
            current: tint.map_or((0, 0, 0), |[day, night]| (1, day, night)),
            paint: Vec::new(),
            size,
        }
    }

    pub(super) fn illustration(record: Record) -> Self {
        Self {
            record: Arc::new(record),
            current: (0, 0, 0),
            paint: Vec::new(),
            size: (0, 0),
        }
    }

    pub fn label(&self) -> &str {
        self.record.label.as_deref().unwrap_or_default()
    }

    pub fn apply(&self, widget: &Widget, dark: bool) {
        let area = super::drawing_area(widget);
        area.set_content_width(self.size.0);
        area.set_content_height(self.size.1);
        let graphic = self.clone();
        area.set_draw_func(move |area, cr, width, height| {
            let foreground = area.color();
            let _ = graphic.draw(cr, width.into(), height.into(), dark, foreground);
        });
        area.queue_draw();
    }

    fn source(&self, paint: Paint, dark: bool, foreground: gdk::RGBA) -> Option<gdk::RGBA> {
        let (defined, light, night) = match paint {
            Paint::None | Paint::System(_) => return None,
            Paint::Current => self.current,
            Paint::Color { light, dark } => (1, light, dark),
            Paint::Row(id) => *self.paint.get(id as usize)?,
        };
        if defined == 0 {
            return Some(foreground);
        }
        Some(raster::rgba(if dark { night } else { light }))
    }

    pub(super) fn draw(
        &self,
        cr: &cairo::Context,
        width: f64,
        height: f64,
        dark: bool,
        foreground: gdk::RGBA,
    ) -> Result<(), cairo::Error> {
        if let Some(box_) = self.record.view_box {
            let [x, y, w, h] = box_.map(f64::from);
            if w <= 0. || h <= 0. {
                return Ok(());
            }
            let (sx, sy) = (width / w, height / h);
            match self.record.align {
                Align::None => cr.scale(sx, sy),
                Align::Fit(ax, ay) => {
                    let scale = if self.record.slice {
                        sx.max(sy)
                    } else {
                        sx.min(sy)
                    };
                    cr.translate(
                        (width - w * scale) * f64::from(ax) / 2.,
                        (height - h * scale) * f64::from(ay) / 2.,
                    );
                    cr.scale(scale, scale);
                }
            }
            cr.translate(-x, -y);
        }
        let close = |alpha: f32| {
            if alpha < 1. {
                cr.pop_group_to_source()?;
                cr.paint_with_alpha(alpha.into())?;
            }
            cr.restore()
        };
        let mut stack = Vec::new();
        for (i, node) in self.record.nodes.iter().enumerate() {
            while stack.last().map(|&(index, _)| index) != node.parent {
                let Some((_, opacity)) = stack.pop() else {
                    return Ok(());
                };
                close(opacity)?;
            }
            cr.save()?;
            if let Some(matrix) = node.transform {
                let [a, b, c, d, e, f] = matrix.map(f64::from);
                cr.transform(cairo::Matrix::new(a, b, c, d, e, f));
            }
            if node.opacity < 1. {
                cr.push_group();
            }
            let Some(shape) = &node.shape else {
                stack.push((i as u16, node.opacity));
                continue;
            };
            for command in shape.geometry.segments() {
                match command {
                    Seg::Move(x, y) => cr.move_to(x.into(), y.into()),
                    Seg::Line(x, y) => cr.line_to(x.into(), y.into()),
                    Seg::Cubic(a, b, c, d, x, y) => {
                        cr.curve_to(a.into(), b.into(), c.into(), d.into(), x.into(), y.into())
                    }
                    Seg::Close => cr.close_path(),
                }
            }
            let set = |c: gdk::RGBA, opacity: f32| {
                cr.set_source_rgba(
                    c.red().into(),
                    c.green().into(),
                    c.blue().into(),
                    (c.alpha() * opacity).into(),
                )
            };
            if let Some(color) = self.source(shape.fill, dark, foreground) {
                set(color, shape.fill_opacity);
                cr.set_fill_rule(if shape.even_odd {
                    cairo::FillRule::EvenOdd
                } else {
                    cairo::FillRule::Winding
                });
                cr.fill_preserve()?;
            }
            if let Some(color) = self
                .source(shape.stroke, dark, foreground)
                .filter(|_| shape.width > 0.)
            {
                set(color, shape.stroke_opacity);
                cr.set_line_width(shape.width.into());
                cr.set_line_cap(match shape.cap {
                    Cap::Butt => cairo::LineCap::Butt,
                    Cap::Square => cairo::LineCap::Square,
                    Cap::Round => cairo::LineCap::Round,
                });
                cr.set_line_join(match shape.join {
                    Join::Miter => cairo::LineJoin::Miter,
                    Join::Round => cairo::LineJoin::Round,
                    Join::Bevel => cairo::LineJoin::Bevel,
                });
                cr.set_miter_limit(shape.miter.into());
                let dashes = shape
                    .dashes
                    .iter()
                    .copied()
                    .map(f64::from)
                    .collect::<Vec<_>>();
                cr.set_dash(&dashes, shape.dash_offset.into());
                cr.stroke()?;
            } else {
                cr.new_path();
            }
            close(node.opacity)?;
        }
        while let Some((_, opacity)) = stack.pop() {
            close(opacity)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "vector_tests.rs"]
pub(super) mod tests;
