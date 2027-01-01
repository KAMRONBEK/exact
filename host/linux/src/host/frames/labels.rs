//! Pango text over a frame that may be clear beneath it.
use crate::font::{ParagraphFacts, SIZE};
use crate::frame::{Frame, Grid, Rect};
use crate::paint::{Label, Native, Quad, Run, View};
use crate::shaped::{ellipsize, fit, from_meta, language, Caption, Measurer, Moved};
use exact_core_engine::TerminalNodeMeta;
use exact_scene::{Text, TextStyle};
use pangocairo::{cairo, pango, pango::prelude::FontMapExt};
use std::collections::HashMap;

/// The labels of one session, in the font context that measured them.
pub(super) struct Labels {
    measure: Measurer,
    pub grid: Grid,
    /// Why a label could not be drawn.
    pub failure: Option<String>,
    stamp: (u32, u32, u32),
    revision: u64,
    bounds: HashMap<u32, Bounds>,
}

struct Bounds {
    width: u32,
    height: i32,
    ink: Rect,
    saved: Option<Box<(Box<str>, Face)>>,
}

#[derive(PartialEq)]
struct Face {
    run: crate::shaped::Run,
    alignment: u32,
    wrap: bool,
    cut: pango::EllipsizeMode,
}

fn face(view: &View<'_>, id: u32) -> Face {
    let plain = TerminalNodeMeta::plain();
    let meta = view.companion.node(id).unwrap_or(&plain);
    let run = from_meta(meta, u32::MAX, None, language(view.snapshot, id));
    Face {
        run,
        alignment: alignment(view, id),
        wrap: crate::shaped::wraps(meta),
        cut: ellipsize(meta, run.face.clamp),
    }
}

fn alignment(view: &View<'_>, id: u32) -> u32 {
    view.snapshot
        .row::<TextStyle>(id)
        .map_or(0, |(row, _)| row.alignment)
}

/// The one text among a button's children, which has the button's font.
fn title(view: &View<'_>, button: u32) -> Option<u32> {
    let children = &view.snapshot.item(button)?.children;
    let mut texts = (children.iter()).filter(|&&id| view.snapshot.row::<Text>(id).is_some());
    texts.next().filter(|_| texts.next().is_none()).copied()
}

impl Labels {
    pub fn new(measure: Measurer, grid: Grid) -> Result<Self, String> {
        // The desktop's subpixel order would colour the edges of a glyph over a clear ground.
        let mut options = cairo::FontOptions::new().map_err(|why| why.to_string())?;
        options.set_antialias(cairo::Antialias::Gray);
        pangocairo::functions::context_set_font_options(&measure.context, Some(&options));
        Ok(Self {
            measure,
            grid,
            failure: None,
            stamp: Default::default(),
            revision: 0,
            bounds: HashMap::new(),
        })
    }

    /// `shared` if each run has the font of `face`.
    fn layout(
        &self,
        view: &View<'_>,
        (face, shared): (u32, bool),
        text: &str,
        runs: &[Run],
    ) -> pango::Layout {
        let plain = TerminalNodeMeta::plain();
        let meta = |id| view.companion.node(id).unwrap_or(&plain);
        let run = |id, end, ink| {
            let mut run = from_meta(meta(id), end, ink, language(view.snapshot, id));
            if run.face.size <= 0. {
                run.face.size = SIZE;
            }
            run
        };
        let attrs = pango::AttrList::new();
        if runs.is_empty() {
            run(face, u32::MAX, None).apply(&attrs, 0);
        }
        for part in runs {
            let (start, end) = (part.bytes.start as u32, part.bytes.end as u32);
            let node = if shared { face } else { part.node };
            let mut run = run(node, end, Some(part.ink));
            run.decoration = part.decoration;
            run.apply(&attrs, start);
            if let Some(look) = &part.line_look {
                run.colour_lines(&attrs, start, &look.inks);
            }
            // A highlight inside another one covers it.
            if let Some(rgba) = part.backgrounds.last() {
                let [r, g, b, a] = rgba.to_be_bytes().map(|n| u16::from(n) * 257);
                let fill: pango::Attribute = pango::AttrColor::new_background(r, g, b).into();
                for mut attr in [fill, pango::AttrInt::new_background_alpha(a).into()] {
                    attr.set_start_index(start);
                    attr.set_end_index(end);
                    attrs.insert(attr);
                }
            }
        }
        let layout = pango::Layout::new(&self.measure.context);
        layout.set_text(text);
        layout.set_attributes(Some(&attrs));
        layout
    }

    fn caption(&self, view: &View<'_>, label: &Label<'_>) -> Caption {
        let face = if label.button {
            title(view, label.id).unwrap_or(label.face)
        } else {
            label.face
        };
        let layout = self.layout(view, (face, label.button), label.text, label.runs);
        let room = label.rect.h;
        let mut caption = if label.button {
            let height = layout.pixel_size().1;
            let edges = [((room - height) / 2) as f32, 0., 0., 0.];
            let middle = (0.5, &ParagraphFacts::default());
            Caption::lay(layout, middle, label.rect.w as f32, edges, height, 0.)
        } else {
            let width = label.width as f32;
            let (align, face) = fit_text(&layout, view, label.id, width);
            Caption::lay(layout, (align, &face), width, [0.; 4], room, 0.)
        };
        let moved = label.runs.iter().filter_map(|run| {
            let bytes = run.bytes.start as u32..run.bytes.end as u32;
            Some(Moved::of(run.line_look.as_deref()?, bytes, Some(run.ink)))
        });
        caption.underline(&moved.flatten().collect::<Vec<_>>());
        caption
    }

    fn revalidate(&mut self, view: &View<'_>) {
        let scene = &view.snapshot.header;
        let context = &self.measure.context;
        let stamp = (
            scene.generation,
            context.serial(),
            context.font_map().map_or(0, |map| map.serial()),
        );
        if stamp != self.stamp {
            self.stamp = stamp;
            self.bounds.clear();
        }
        if self.revision != scene.revision {
            self.revision = scene.revision;
            self.bounds.retain(|&id, bounds| {
                let Some((text, old)) = bounds.saved.as_deref() else {
                    return false;
                };
                view.snapshot
                    .row::<Text>(id)
                    .is_some_and(|(_, now)| now == text.as_ref() && face(view, id) == *old)
            });
        }
    }

    fn draw(
        &mut self,
        view: &View<'_>,
        frame: &mut Frame,
        label: &Label<'_>,
    ) -> Result<(), cairo::Error> {
        // Glyphs may reach outside the label's box, but never outside its clip.
        let clip = self.grid.clip(label.clip);
        let visible = clip.rect.intersect(frame.bounds());
        if visible.is_empty() || label.ink & 255 == 0 && label.runs.is_empty() {
            return Ok(());
        }
        let grid = self.grid;
        let area = |ink: Rect| {
            // Antialiasing can reach one pixel beyond the ink.
            let around = Rect::new(
                label.rect.x + ink.x - 1,
                label.rect.y + ink.y - 1,
                ink.w + 2,
                ink.h + 2,
            );
            grid.rect(around).intersect(visible)
        };
        // Only plain labels are completely described by one text row and its face.
        let plain = || {
            !label.button
                && label.runs.is_empty()
                && label.id == label.face
                && view
                    .snapshot
                    .row::<Text>(label.id)
                    .is_some_and(|(_, text)| text == label.text)
        };
        if !self.bounds.is_empty() && plain() {
            self.revalidate(view);
            if let Some(b) = self.bounds.get(&label.id) {
                if b.width == label.width && b.height == label.rect.h && area(b.ink).is_empty() {
                    return Ok(());
                }
            }
        }
        let caption = self.caption(view, label);
        let mut ink = caption.ink;
        if label.runs.iter().any(|run| !run.backgrounds.is_empty()) {
            let (width, height) = caption.layout.pixel_size();
            let line = Rect::new(
                caption.origin.0,
                caption.origin.1,
                label.rect.w.max(width),
                height,
            );
            ink = ink.span(line);
        }
        let area = area(ink);
        if area.is_empty() {
            if plain() {
                if self.bounds.is_empty() {
                    self.revalidate(view);
                }
                let saved = (label.text.len() <= 128 && self.bounds.len() < 4096)
                    .then(|| Box::new((label.text.into(), face(view, label.id))));
                self.bounds.insert(
                    label.id,
                    Bounds {
                        width: label.width,
                        height: label.rect.h,
                        ink,
                        saved,
                    },
                );
            }
            return Ok(());
        }
        let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, area.w, area.h)?;
        {
            let ctx = cairo::Context::new(&surface)?;
            let (sx, sy) = self.grid.scale();
            let (left, top) = self.grid.origin();
            ctx.translate(-f64::from(left + area.x), -f64::from(top + area.y));
            ctx.scale(sx.into(), sy.into());
            caption.draw(&ctx, (label.rect.x, label.rect.y), label.ink)?;
            ctx.status()?;
        }
        surface.flush();
        let data = surface.data().map_err(|_| cairo::Error::SurfaceFinished)?;
        // An ARGB32 row has no padding, and its words are the frame's.
        frame.over(area, bytemuck::cast_slice(&data), clip);
        Ok(())
    }
}

fn fit_text(layout: &pango::Layout, view: &View<'_>, id: u32, width: f32) -> (f32, ParagraphFacts) {
    let plain = TerminalNodeMeta::plain();
    let paragraph = view.companion.node(id).unwrap_or(&plain);
    let face = paragraph.paragraph.unwrap_or_default();
    let alignment = alignment(view, id);
    let cut = ellipsize(paragraph, face.clamp);
    let align = fit(layout, paragraph, (&face, cut), alignment, width);
    (align, face)
}

impl Native for Labels {
    fn grid(&self) -> Grid {
        self.grid
    }

    fn set_grid(&mut self, grid: Grid) {
        self.grid = grid;
    }

    fn trims_layers(&self) -> bool {
        true
    }

    fn title_height(&mut self, view: &View<'_>, id: u32, text: &str, width: f32) -> f32 {
        let layout = self.layout(view, (id, false), text, &[]);
        fit_text(&layout, view, id, width);
        layout.pixel_size().1 as f32
    }

    fn label(
        &mut self,
        view: &View<'_>,
        frame: &mut Frame,
        label: Label<'_>,
        _batch: &mut Option<&mut Vec<Quad>>,
    ) -> bool {
        if let Err(why) = self.draw(view, frame, &label) {
            self.failure = Some(format!("could not draw {:?}: {why}", label.text));
        }
        true
    }

    fn shapes(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Frames, Size};

    #[test]
    fn seeded_a_change_shapes_no_other_label_below_the_fold() {
        let source = r#"component App
  state changed = false
  action change
    changed = true
  view
    column width=60 height=40 overflow-y="scroll" color="white"
      text (changed ? "after" : "before") height=60 flex-shrink=0
      text "same" height=20 flex-shrink=0
      text (changed ? "new" : "old") height=20 flex-shrink=0
"#;
        let size = Size {
            width: 64,
            height: 48,
            scale: 1.,
        };
        let mut frames: Frames = Frames::open(contract::compile(source).unwrap(), size).unwrap();
        frames.frame();
        // Shaping a label again replaces this mark, which is far below the fold.
        let mark = 1_000_000;
        assert_eq!(frames.labels.bounds.len(), 2);
        for bounds in frames.labels.bounds.values_mut() {
            bounds.ink.y = mark;
        }
        frames.act("change", &[]).unwrap();
        frames.frame();
        let kept = |text: &str| {
            let saved = frames.labels.bounds.values();
            let mut saved = saved.filter(|b| b.saved.as_ref().unwrap().0.as_ref() == text);
            saved.next().map(|bounds| bounds.ink.y == mark)
        };
        let found = ["same", "old", "new"].map(kept);
        assert_eq!(found, [Some(true), None, Some(false)]);
    }
}
