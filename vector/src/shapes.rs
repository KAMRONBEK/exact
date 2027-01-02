//! Drawings of a desktop host, whose shapes can follow the state of an app.

use crate::{
    course::{Course, Mover},
    lower::{dashes, dashes::to_user_units, Lowered},
    record::*,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Once},
};

mod copies;
use copies::Template;

/// What state gives one shape. The numbers are bits, so that equal rows compare equal.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct ShapeValues {
    /// Radius, stroke width, stroke opacity and dash offset.
    pub metrics: [u32; 4],
    /// The record of [`crate::lower::path_wire`], or empty for an outline that cannot be drawn.
    pub outline: Vec<u8>,
    /// Lengths, one space apart, or `None` for a solid stroke.
    pub dashes: Option<Arc<str>>,
}

/// The `svg` or an element in it, as the scene has it now.
#[derive(Debug, Clone, Copy)]
pub struct Element<'a> {
    pub node: u32,
    pub parent: Option<u32>,
    pub site: u32,
    pub shape: &'a ShapeValues,
}

/// What a drawing shows now.
#[derive(Debug)]
pub struct Now {
    pub record: Arc<Record>,
    /// What shows of a node, by its place in the record.
    pub clips: Arc<Clips>,
    /// In the order of their shapes.
    pub gradients: Arc<[Gradient]>,
    /// The place in the elements of the one that gives each row of the record its value.
    pub from: Vec<Option<usize>>,
    /// The values that have a transition.
    pub motions: Vec<(Mover, Motion)>,
}

/// A record with its clips and gradients, and the `pathLength` of its shapes whose dashes or outlines
/// come from state.
#[derive(Debug, Clone)]
pub struct Drawing {
    record: Arc<Record>,
    clips: Arc<Clips>,
    gradients: Arc<[Gradient]>,
    path_lengths: BTreeMap<u16, f32>,
    motions: Arc<[Motion]>,
    /// What each element inside a loop draws, by site.
    templates: BTreeMap<u32, Template>,
    /// Whether the log names a stroke of too many dashes.
    reported: Arc<Once>,
}

impl Lowered {
    /// The bytes that [`Drawing::read`] takes.
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        let mut bytes = try_encode(&self.record)?;
        append_clips(&mut bytes, &self.clips)?;
        append_gradients(&mut bytes, &self.gradients)?;
        append_motions(&mut bytes, &self.motions)?;
        append_path_lengths(&mut bytes, &self.path_lengths)?;
        append_parts(&mut bytes, &self.parts)?;
        Ok(bytes)
    }
}

const SOLID: &str = "An SVG stroke of more than 1,000 dashes and gaps is drawn solid. Use a longer stroke-dasharray.";

impl Drawing {
    pub fn read(bytes: &[u8]) -> Result<Self, &'static str> {
        let Baked { record, clips, gradients, path_lengths, parts, motions } = decode_drawing(bytes)?;
        let templates = copies::templates(&record, &parts);
        Ok(Self {
            record: Arc::new(record),
            clips: Arc::new(clips),
            gradients: gradients.into(),
            path_lengths,
            motions: motions.into(),
            templates,
            reported: Default::default(),
        })
    }

    /// Reads what [`crate::bake_uikit`] and its like write: each site's drawing.
    pub fn read_catalogue(bytes: &[u8]) -> Result<Vec<(u32, Self)>, &'static str> {
        const SHORT: &str = "a catalogue of drawings is cut short";
        let mut rest = bytes;
        let number = |rest: &mut &[u8]| {
            let (four, after) = rest.split_first_chunk().ok_or(SHORT)?;
            *rest = after;
            Ok::<u32, &'static str>(u32::from_le_bytes(*four))
        };
        let mut drawings: Vec<(u32, Self)> = vec![];
        for _ in 0..number(&mut rest)? {
            let (site, length) = (number(&mut rest)?, number(&mut rest)? as usize);
            // A drawing like an earlier one names the site of that.
            let (from, mut drawing) = if length == 0 {
                let earlier = number(&mut rest)?;
                let (from, drawing) = drawings
                    .iter()
                    .find(|(site, _)| *site == earlier)
                    .ok_or("a drawing names one that is not there")?;
                (*from, drawing.clone())
            } else {
                let record = rest.split_at_checked(length).ok_or(SHORT)?;
                rest = record.1;
                (0, Self::read(record.0)?)
            };
            let moved = |of: u32| of - from + site;
            for row in &mut Arc::make_mut(&mut drawing.record).rows {
                row.site = moved(row.site);
            }
            let templates = std::mem::take(&mut drawing.templates);
            drawing.templates = templates.into_iter().map(|(of, template)| (moved(of), template)).collect();
            drawings.push((site, drawing));
        }
        Ok(drawings)
    }

    /// The values that follow state, colours among them.
    pub fn rows(&self) -> &[Row] {
        &self.record.rows
    }

    /// Whether the elements of the scene decide which shapes the record has.
    pub fn has_loops(&self) -> bool {
        !self.templates.is_empty()
    }

    /// The record with the values that each shape has now. `elements` are in document order. A value with a
    /// transition is where that ends.
    pub fn now(&self, elements: &[Element<'_>]) -> Now {
        self.on_course(elements, &mut Course::default())
    }

    /// [`Self::now`] with the outlines and the dash offsets on their way. The renderer asks for the colours.
    pub fn on_course(&self, elements: &[Element<'_>], course: &mut Course) -> Now {
        if self.has_loops() {
            let copies::Copies { record, clips, gradients, from, path_lengths, motions } = copies::of(self, elements);
            let record = self.fill(&Arc::new(record), &path_lengths, &from, elements, (&motions, course));
            return Now { record, clips: Arc::new(clips), gradients: gradients.into(), from, motions };
        }
        let from = |row: &Row| elements.iter().position(|e| e.site == row.site);
        let from: Vec<_> = self.record.rows.iter().map(from).collect();
        let root = elements.first().map_or(0, |root| root.node);
        let motions = self.motions.iter().map(|motion| (Mover { node: root, place: motion.node }, *motion));
        let motions: Vec<_> = motions.collect();
        let record = self.fill(&self.record, &self.path_lengths, &from, elements, (&motions, course));
        Now { record, clips: self.clips.clone(), gradients: self.gradients.clone(), from, motions }
    }

    fn fill(
        &self,
        record: &Arc<Record>,
        path_lengths: &BTreeMap<u16, f32>,
        from: &[Option<usize>],
        elements: &[Element<'_>],
        (motions, course): (&[(Mover, Motion)], &mut Course),
    ) -> Arc<Record> {
        let mut now = record.clone();
        let mut bound = BTreeSet::new();
        for (row, from) in record.rows.iter().zip(from) {
            let Some(n) = row.what.shape() else { continue };
            let shape = Arc::make_mut(&mut now).nodes[usize::from(n)].shape.as_mut().expect("a row names a shape");
            let values = from.map(|i| elements[i].shape);
            let metric =
                |i: usize| values.map(|v| f32::from_bits(v.metrics[i])).filter(|n| n.is_finite()).unwrap_or(0.0);
            bound.insert(n);
            match row.what {
                Dynamic::Radius(_) => {
                    let r = metric(0);
                    if let Geometry::Ellipse { rx, ry, .. } = &mut shape.geometry {
                        (*rx, *ry) = (r, r);
                    }
                }
                Dynamic::Path(_) => {
                    let outline = values.and_then(|v| decode_drawing(&v.outline).ok());
                    let drawn = outline.and_then(|mut r| r.record.nodes.pop()?.shape);
                    shape.geometry = drawn.map_or(Geometry::Path(Vec::new()), |s| s.geometry);
                }
                Dynamic::StrokeWidth(_) => {
                    let width = metric(1);
                    shape.width = if (0.0..=RUNTIME_MAX_STROKE_WIDTH).contains(&width) { width } else { 0.0 };
                }
                Dynamic::StrokeOpacity(_) => shape.stroke_opacity = metric(2).clamp(0.0, 1.0),
                Dynamic::DashOffset(_) => shape.dash_offset = metric(3),
                Dynamic::Dashes(_) => {
                    let list = values.and_then(|v| v.dashes.as_deref());
                    shape.dashes = list.and_then(dashes).unwrap_or_default();
                }
                Dynamic::Fill | Dynamic::Stroke | Dynamic::Color => {}
            }
        }
        for (mover, Motion { node, what, timing }) in motions {
            let Some(shape) = Arc::make_mut(&mut now).nodes[usize::from(*node)].shape.as_mut() else { continue };
            match what {
                Moving::Outline => course.outline(*mover, *timing, &mut shape.geometry),
                Moving::DashOffset => course.dash_offset(*mover, *timing, &mut shape.dash_offset),
                Moving::Fill | Moving::Stroke => {}
            }
        }
        for n in bound {
            let shape = Arc::make_mut(&mut now).nodes[usize::from(n)].shape.as_mut().expect("a row names a shape");
            let shows = match shape.geometry {
                Geometry::Ellipse { cx, cy, rx, ry } => {
                    rx > 0.0 && ry > 0.0 && cx.abs().max(cy.abs()) + rx.max(ry) <= RUNTIME_MAX_COORD
                }
                Geometry::Rect { w, h, .. } => w > 0.0 && h > 0.0,
                Geometry::Path(_) => true,
            };
            if !shows {
                shape.geometry = Geometry::Path(Vec::new());
            }
            if shape.dashes.is_empty() {
                continue;
            }
            let units = path_lengths.get(&n).copied();
            let length = units.unwrap_or_else(|| estimate_path_length(&shape.geometry));
            if check_dash_count(length, &shape.dashes).is_err() {
                shape.dashes.clear();
                self.reported.call_once(|| eprintln!("{SOLID}"));
            } else if let Some(units) = units {
                let outline = shape.geometry.clone();
                // Cairo ends a gap that has less than 1/512 of a unit left. A gap as long as the outline
                // would end inside it, and the cap of the next dash would show.
                to_user_units(shape, &outline, units, 1.0 / 256.0);
            }
        }
        now
    }
}
