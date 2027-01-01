//! Text in the fonts that the shell lends. Layout and the painter break lines with one function,
//! so a measured line is the painted line.
use exact_core::style_ir::named::line_and_room;
use exact_core_engine::TerminalNodeMeta;
use exact_layout::{
    FeatureSetId, FontId, FontMetrics, FontStyle, Glyph, Lang, LayoutUnit, OverflowWrap, Rounding,
    Segmentation, ShapeRequest, ShapedRun, Shaper, ShaperCapabilities, TextStyle,
};
use exact_linux::font::ParagraphFacts;
use exact_linux::frame::{Clip, Frame, Grid, SQUARE};
use exact_linux::paint::{Label, Native, Quad, View};
use exact_linux::Rect;
use exact_scene::text::{AxisOffer, Measurement, StyledPlatform, WhiteSpace};
use exact_scene::{Metrics, Text};
use exact_text::{
    items::Items,
    lines::{Line, Settings},
};
use exact_text_tables::{grapheme_break_class, is_mn_or_mc, GraphemeBreakClass};
use exact_text_typeset::{lines, EngineTypesetter};
use exact_uniform_text::{fill, Line as Edge, Mask, Point, Rule, ANYWHERE};
use harfrust::{Direction, Feature, ShapeOptions, ShaperData, ShaperInstance, Tag, UnicodeBuffer};
use skrifa::instance::{Location, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use std::{cell::RefCell, collections::HashMap, ops::Range, rc::Rc};

/// What the shell is asked for: a font that has `character`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Wanted {
    pub character: char,
    /// 0 is the system's font, 1 sans-serif, 2 serif and 3 monospace.
    pub family: u16,
    pub weight: u16,
    pub italic: bool,
}

/// The bytes of a font file and the index of the font in it.
pub type Lent = (&'static [u8], u32);
pub type Ask = Box<dyn FnMut(Wanted) -> Option<Lent>>;

struct Face {
    lent: Lent,
    weight: u16,
    font: FontRef<'static>,
    data: ShaperData,
    variation: ShaperInstance,
    location: Location,
}

/// The fonts that one session has asked for. A [`FontId`] is an index here.
pub struct Fonts {
    ask: Ask,
    faces: Vec<Face>,
    found: HashMap<Wanted, Option<u32>>,
    /// Why text could not be set.
    pub failure: Option<String>,
}

/// A character that stays in the font of the text before it.
fn joins(ch: char) -> bool {
    ch.is_whitespace()
        || ch.is_control()
        || is_mn_or_mc(ch)
        || grapheme_break_class(ch) == GraphemeBreakClass::Extend
        || matches!(ch, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}')
}

/// A style names a family in the upper part of its font, as a request.
fn wanted(style: &FontStyle, character: char) -> Wanted {
    let (family, italic) = style.font.generic_spec().unwrap_or_default();
    Wanted {
        character,
        family: family.into(),
        weight: style.weight,
        italic,
    }
}

impl Fonts {
    pub fn new(ask: Ask) -> Self {
        Self {
            ask,
            faces: Vec::new(),
            found: HashMap::new(),
            failure: None,
        }
    }

    fn find(&mut self, wanted: Wanted) -> Option<u32> {
        if let Some(&known) = self.found.get(&wanted) {
            return known;
        }
        let lent = (self.ask)(wanted);
        let found = lent.and_then(|lent| self.open(lent, wanted.weight));
        self.found.insert(wanted, found);
        found
    }

    fn open(&mut self, lent: Lent, weight: u16) -> Option<u32> {
        let same = |face: &Face| {
            std::ptr::eq(face.lent.0, lent.0) && (face.lent.1, face.weight) == (lent.1, weight)
        };
        if let Some(at) = self.faces.iter().position(same) {
            return Some(at as u32);
        }
        let font = match FontRef::from_index(lent.0, lent.1) {
            Ok(font) => font,
            Err(why) => {
                self.failure = Some(format!("the shell gave a font that does not open: {why}"));
                return None;
            }
        };
        let location = font.axes().location([("wght", f32::from(weight))]);
        self.faces.push(Face {
            lent,
            weight,
            data: ShaperData::new(&font),
            variation: ShaperInstance::from_coords(&font, location.coords().iter().copied()),
            font,
            location,
        });
        Some(self.faces.len() as u32 - 1)
    }

    fn face(&self, font: FontId) -> Option<&Face> {
        self.faces.get(font.0 as usize)
    }

    fn has(&self, font: FontId, ch: char) -> bool {
        self.face(font)
            .is_some_and(|face| face.font.charmap().map(ch).is_some())
    }

    /// A glyph's coverage, `quarter` quarters of a pixel right of a whole one.
    fn rasterize(&self, font: FontId, glyph: u32, size: f32, quarter: u8) -> Option<Mask> {
        let face = self.face(font)?;
        let mut pen = Outline {
            right: f64::from(quarter) / 4.,
            start: [0.; 2],
            at: [0.; 2],
            edges: Vec::new(),
        };
        let settings = DrawSettings::unhinted(Size::new(size), &face.location);
        let outline = face.font.outline_glyphs().get(GlyphId::new(glyph))?;
        outline.draw(settings, &mut pen).ok()?;
        fill(&pen.edges, Rule::NonZero, ANYWHERE)
    }
}

impl Shaper for Fonts {
    fn shape(&mut self, request: &ShapeRequest<'_>) -> ShapedRun {
        let mut run = ShapedRun {
            glyphs: Box::default(),
            font: request.font,
            unsafe_to_break: None,
            unsafe_to_concat: None,
        };
        let Some(face) = self.face(request.font) else {
            return run;
        };
        let mut buffer = UnicodeBuffer::new();
        for (at, ch) in request.paragraph[request.target.clone()].char_indices() {
            buffer.add(ch, (request.target.start + at) as u32);
        }
        buffer.guess_segment_properties();
        buffer.set_direction(match request.level.0 & 1 {
            0 => Direction::LeftToRight,
            _ => Direction::RightToLeft,
        });
        let tabular = [Feature::new(Tag::new(b"tnum"), 1, ..)];
        let features = match request.features.has(FeatureSetId::TABULAR) {
            true => &tabular[..],
            false => &[],
        };
        let shaper = face.data.shaper(&face.font);
        let shaper = shaper.instance(Some(&face.variation)).build();
        let px = request.font.size() / shaper.units_per_em() as f32;
        let shaped = shaper.shape(buffer, ShapeOptions::new().features(features));
        let glyphs = shaped.glyph_infos().iter().zip(shaped.glyph_positions());
        run.glyphs = glyphs
            .map(|(info, place)| Glyph {
                id: info.glyph_id,
                advance: place.x_advance as f32 * px,
                x_offset: place.x_offset as f32 * px,
                y_offset: place.y_offset as f32 * px,
                cluster: info.cluster,
            })
            .collect();
        run
    }

    fn metrics(&mut self, font: FontId) -> FontMetrics {
        let size = font.size();
        let found = self.face(font);
        let found = found.map(|face| face.font.metrics(Size::new(size), &face.location));
        // Browsers round a line's extents to whole pixels, and they are layout's oracle.
        let whole = |extent: f32| (extent + 0.5).floor();
        let (ascent, descent) = found.map_or((size, 0.), |m| (whole(m.ascent), whole(-m.descent)));
        FontMetrics {
            ascent,
            descent,
            line_gap: found.map_or(0., |m| whole(m.leading)),
            x_height: found.and_then(|m| m.x_height).unwrap_or(ascent / 2.),
            alphabetic_baseline: 0.,
            ideographic_baseline: -descent,
            hanging_baseline: ascent,
        }
    }

    fn primary(&mut self, style: &FontStyle) -> FontId {
        let found = self.find(wanted(style, 'x'));
        if found.is_none() && self.failure.is_none() {
            self.failure = Some("the shell gave no font for the letter x".into());
        }
        FontId(found.unwrap_or(u32::MAX >> 1)).at_size(style.size)
    }

    fn fallback(&mut self, text: &str, style: &FontStyle, _: Lang) -> Vec<(Range<usize>, FontId)> {
        let primary = self.primary(style);
        let mut parts: Vec<(Range<usize>, FontId)> = Vec::new();
        for (at, ch) in text.char_indices() {
            let end = at + ch.len_utf8();
            let font = match parts.last() {
                Some(&(_, font)) if joins(ch) => font,
                _ if joins(ch) || self.has(primary, ch) => primary,
                _ => (self.find(wanted(style, ch)))
                    .map_or(primary, |face| FontId(face).at_size(style.size)),
            };
            match parts.last_mut() {
                Some((part, last)) if *last == font => part.end = end,
                _ => parts.push((at..end, font)),
            }
        }
        parts
    }

    fn word_boundaries(&mut self, _: &str, _: Lang) -> Option<Segmentation> {
        None
    }

    fn capabilities(&self) -> ShaperCapabilities {
        ShaperCapabilities::default()
    }
}

/// Collects an outline as straight edges, y down.
struct Outline {
    right: f64,
    start: Point,
    at: Point,
    edges: Vec<Edge>,
}

impl Outline {
    fn point(&self, x: f32, y: f32) -> Point {
        [f64::from(x) + self.right, -f64::from(y)]
    }

    fn line(&mut self, to: Point) {
        self.edges.extend(Edge::between(self.at, to));
        self.at = to;
    }

    /// Equal steps, no farther than 1/256 of a pixel from the curve.
    fn curve(&mut self, b: Point, c: Point, d: Point) {
        let a = self.at;
        let bend =
            |p: Point, q: Point, r: Point| (p[0] - 2. * q[0] + r[0]).hypot(p[1] - 2. * q[1] + r[1]);
        let steps = (192. * bend(a, b, c).max(bend(b, c, d))).sqrt().ceil();
        for step in 1..steps as u32 {
            let t = f64::from(step) / steps;
            let u = 1. - t;
            let on =
                |i: usize| u * u * u * a[i] + 3. * u * t * (u * b[i] + t * c[i]) + t * t * t * d[i];
            self.line([on(0), on(1)]);
        }
        self.line(d);
    }
}

impl OutlinePen for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.at = self.point(x, y);
        self.start = self.at;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.line(self.point(x, y));
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (from, by, to) = (self.at, self.point(cx, cy), self.point(x, y));
        let toward = |end: Point| [0, 1].map(|i| end[i] + (by[i] - end[i]) * 2. / 3.);
        self.curve(toward(from), toward(to), to);
    }

    fn curve_to(&mut self, bx: f32, by: f32, cx: f32, cy: f32, x: f32, y: f32) {
        self.curve(self.point(bx, by), self.point(cx, cy), self.point(x, y));
    }

    fn close(&mut self) {
        self.line(self.start);
    }
}

/// How one run of text looks.
#[derive(Clone, Copy)]
struct Look {
    size: f32,
    weight: u16,
    italic: bool,
    family: u16,
    tabular: bool,
    spacing: f32,
    height: Option<f32>,
}

impl Look {
    fn of(meta: &TerminalNodeMeta) -> Self {
        let face = meta.paragraph.unwrap_or_default();
        let tag = meta.semantic_tag.as_deref();
        Self {
            size: if face.size > 0. { face.size } else { 16. },
            weight: match face.weight {
                0 if tag == Some("strong") => 700,
                0 => 400,
                weight => weight,
            },
            italic: meta.font_slant != 0 || tag == Some("em"),
            family: face.family,
            tabular: face.numeric != 0,
            spacing: face.spacing,
            height: face.line_height,
        }
    }

    fn style(&self, space: WhiteSpace, wrap: OverflowWrap) -> TextStyle {
        // The plan's families come in pairs, and the first eight are the generic ones.
        let family = match self.family {
            family @ 1..=6 => (family as u8).div_ceil(2),
            _ => 0,
        };
        let mut style = TextStyle {
            font: FontStyle {
                font: FontId::generic(family, self.italic),
                size: self.size,
                weight: self.weight,
                features: match self.tabular {
                    true => FeatureSetId::TABULAR,
                    false => FeatureSetId(0),
                },
            },
            white_space: match space {
                WhiteSpace::Normal => exact_layout::WhiteSpace::Normal,
                WhiteSpace::Nowrap => exact_layout::WhiteSpace::Nowrap,
                WhiteSpace::Pre => exact_layout::WhiteSpace::Pre,
                WhiteSpace::PreWrap => exact_layout::WhiteSpace::PreWrap,
                WhiteSpace::PreLine => exact_layout::WhiteSpace::PreLine,
            },
            overflow_wrap: wrap,
            letter_spacing: unit(self.spacing),
            ..Default::default()
        };
        let height = self.height.and_then(|height| line_and_room(height).0);
        style.line_height = height.map(unit);
        style
    }
}

fn unit(px: f32) -> LayoutUnit {
    LayoutUnit::saturating_from_f64(px.into(), Rounding::NearestAway).unwrap_or(LayoutUnit::ZERO)
}

/// What a paragraph's lines depend on besides its runs.
struct Paragraph {
    /// None is as wide as the text.
    width: Option<f32>,
    space: WhiteSpace,
    wrap: OverflowWrap,
    clamp: u32,
    rtl: bool,
}

struct Laid {
    lines: Vec<Line>,
    /// The room between two lines.
    room: f32,
    size: (f32, f32),
}

impl Laid {
    fn top(&self, line: usize) -> f32 {
        self.lines[line].block.to_f64() as f32 + self.room * line as f32
    }
}

fn lay(fonts: &Rc<RefCell<Fonts>>, runs: &[(&str, Look)], paragraph: &Paragraph) -> Laid {
    let (mut items, mut styles, mut at) = (Items::default(), Vec::new(), 0);
    for (index, (text, look)) in runs.iter().enumerate() {
        items.push_text(text, at, index);
        styles.push(look.style(paragraph.space, paragraph.wrap));
        at += text.len();
    }
    let settings = Settings {
        width: paragraph.width.map_or(LayoutUnit::MAX, unit),
        direction: match paragraph.rtl {
            true => exact_layout::Direction::Rtl,
            false => exact_layout::Direction::Ltr,
        },
        ..Default::default()
    };
    let mut typesetter = EngineTypesetter(fonts.clone());
    let mut found = match at {
        0 => Vec::new(),
        _ => lines(&mut typesetter, &items, &styles, &settings, None).unwrap_or_else(|why| {
            fonts.borrow_mut().failure = Some(format!("text cannot be laid out with {}", why.0));
            Vec::new()
        }),
    };
    if paragraph.clamp != 0 {
        found.truncate(paragraph.clamp as usize);
    }
    let height = runs.first().and_then(|(_, look)| look.height);
    let room = height.map_or(0., |height| line_and_room(height).1);
    let widest = found.iter().map(|line| line.max_content_used).max();
    let mut laid = Laid {
        size: (widest.map_or(0., |w| w.to_f64() as f32), 0.),
        lines: found,
        room,
    };
    if let Some(last) = laid.lines.last() {
        laid.size.1 = laid.top(laid.lines.len() - 1) + last.height.to_f64() as f32;
    }
    laid
}

/// Gives layout the sizes of text.
pub struct Measurer(pub Rc<RefCell<Fonts>>);

impl StyledPlatform for Measurer {
    fn measure(&self, request: &Measurement<'_>) -> Metrics {
        let paragraph = &request.paragraph;
        let (_, breaks) = ParagraphFacts::measurement(request);
        let looks = request.runs.iter().map(|run| {
            let look = Look {
                size: run.style.font_size,
                weight: run.style.font_weight,
                italic: run.style.font_style as u8 != 0,
                family: run.style.font_family,
                tabular: run.style.font_variant_numeric != 0,
                spacing: run.style.letter_spacing,
                height: run.style.line_height.filter(|&height| height != 0.),
            };
            (run.text.as_ref(), look)
        });
        let laid = lay(
            &self.0,
            &looks.collect::<Vec<_>>(),
            &Paragraph {
                width: match request.width {
                    AxisOffer::MinContent => Some(0.),
                    AxisOffer::MaxContent => None,
                    // The painter breaks lines in a box of whole pixels.
                    AxisOffer::Definite(width) => Some(width.round()),
                },
                space: paragraph.white_space,
                wrap: wrap(breaks),
                clamp: paragraph.line_clamp,
                rtl: paragraph.direction as u8 != 0,
            },
        );
        let first = laid.lines.first();
        let baseline = first.map_or(0., |line| line.baseline.to_f64() as f32);
        Metrics::new(laid.size.0.ceil(), laid.size.1.ceil(), baseline)
    }
}

fn wrap(breaks: bool) -> OverflowWrap {
    match breaks {
        true => OverflowWrap::Anywhere,
        false => OverflowWrap::Normal,
    }
}

/// A font, a glyph, the bits of its size in pixels, and its quarter of a pixel.
type Key = (u32, u32, u32, u8);

/// More than a page shows. They are all dropped together.
const MASKS: usize = 8192;

/// Draws labels into the frame of one session.
pub struct Labels {
    pub fonts: Rc<RefCell<Fonts>>,
    pub grid: Grid,
    /// The dialog that the shell shows in place of the painter.
    pub elsewhere: Option<u32>,
    masks: HashMap<Key, Option<Mask>>,
}

impl Labels {
    pub fn new(fonts: Rc<RefCell<Fonts>>, grid: Grid) -> Self {
        Self {
            fonts,
            grid,
            elsewhere: None,
            masks: HashMap::new(),
        }
    }

    fn glyph(&mut self, frame: &mut Frame, key: Key, at: (i32, i32), clip: Clip, ink: u32) {
        if self.masks.len() >= MASKS {
            self.masks.clear();
        }
        let (font, glyph, size, quarter) = key;
        let fonts = &self.fonts;
        let mask = self.masks.entry(key).or_insert_with(|| {
            let fonts = fonts.borrow();
            fonts.rasterize(FontId(font), glyph, f32::from_bits(size), quarter)
        });
        let Some(mask) = mask else { return };
        let (left, width) = (at.0 + mask.left, mask.width as usize);
        for (row, coverage) in mask.coverage.chunks_exact(width).enumerate() {
            let y = at.1 + mask.top + row as i32;
            if y < 0 || y >= frame.height as i32 {
                continue;
            }
            let (from, to) = clip.columns(
                y,
                left.max(0),
                (left + width as i32).min(frame.width as i32),
            );
            for x in from..to {
                let part = u32::from(coverage[(x - left) as usize]) * (ink & 255) / 255;
                let pixel = &mut frame.pixels[y as usize * frame.width as usize + x as usize];
                *pixel = over(*pixel, ink >> 8, part);
            }
        }
    }
}

/// `rgb` with `alpha` of 255 over a premultiplied pixel.
fn over(under: u32, rgb: u32, alpha: u32) -> u32 {
    let channel = |shift: u32| {
        let (over, under) = ((0xff00_0000 | rgb) >> shift & 255, under >> shift & 255);
        ((over * alpha + under * (255 - alpha) + 127) / 255) << shift
    };
    channel(24) | channel(16) | channel(8) | channel(0)
}

/// The one text among a button's children, which has the font of its caption.
fn caption(view: &View<'_>, button: u32) -> Option<u32> {
    let children = &view.snapshot.item(button)?.children;
    let mut texts = (children.iter()).filter(|&&id| view.snapshot.row::<Text>(id).is_some());
    texts.next().filter(|_| texts.next().is_none()).copied()
}

impl Native for Labels {
    fn grid(&self) -> Grid {
        self.grid
    }

    fn shapes(&self) -> bool {
        true
    }

    fn presents(&self, dialog: u32) -> bool {
        self.elsewhere == Some(dialog)
    }

    fn title_height(&mut self, view: &View<'_>, id: u32, text: &str, width: f32) -> f32 {
        let plain = TerminalNodeMeta::plain();
        let look = Look::of(view.companion.node(id).unwrap_or(&plain));
        let paragraph = Paragraph {
            width: Some(width),
            space: WhiteSpace::Normal,
            wrap: OverflowWrap::Normal,
            clamp: 0,
            rtl: false,
        };
        lay(&self.fonts, &[(text, look)], &paragraph).size.1
    }

    fn label(
        &mut self,
        view: &View<'_>,
        frame: &mut Frame,
        label: Label<'_>,
        _: &mut Option<&mut Vec<Quad>>,
    ) -> bool {
        let clip = self.grid.clip(label.clip);
        if clip.rect.intersect(frame.bounds()).is_empty() {
            return true;
        }
        let plain = TerminalNodeMeta::plain();
        let meta = |id| view.companion.node(id).unwrap_or(&plain);
        let face = match label.button {
            true => caption(view, label.id).unwrap_or(label.face),
            false => label.face,
        };
        let lead = meta(face).paragraph.unwrap_or_default();
        let mut runs = vec![(label.text, Look::of(meta(face)))];
        // The end of each run, its colour and its lines.
        let mut inks = vec![(label.text.len(), label.ink, meta(face).text_decoration_line)];
        if !label.runs.is_empty() {
            let parts = label.runs.iter();
            runs = (parts
                .clone()
                .map(|run| (&label.text[run.bytes.clone()], Look::of(meta(run.node)))))
            .collect();
            let mut end = 0;
            inks = parts
                .map(|run| {
                    end += run.bytes.len();
                    (end, run.ink, run.decoration)
                })
                .collect();
        }
        let single = label.button || label.field(view) && label.white_space == WhiteSpace::Pre;
        let rtl = lead.rtl == Some(true);
        let paragraph = Paragraph {
            width: (!single).then_some(label.width as f32),
            space: label.white_space,
            wrap: wrap(label.break_words),
            clamp: lead.clamp,
            rtl,
        };
        let laid = lay(&self.fonts, &runs, &paragraph);
        let align = match view.snapshot.row::<exact_scene::TextStyle>(label.id) {
            _ if label.button => 0.5,
            Some((row, _)) if row.alignment == 1 => 0.,
            Some((row, _)) if row.alignment == 2 => 0.5,
            Some((row, _)) if row.alignment == 3 => 1.,
            _ => f32::from(rtl),
        };
        let (sx, sy) = self.grid.scale();
        let middle = match single {
            true => (label.rect.h as f32 - laid.size.1) / 2.,
            false => 0.,
        };
        // The end of a long value stays in view while a person types. A placeholder keeps its start.
        let hint = meta(label.id).placeholder.as_deref();
        let typing = single && !label.button && view.focus == Some(label.id) && !rtl;
        let tail = f32::from(typing && hint != Some(label.text));
        frame.materialize();
        for (index, line) in laid.lines.iter().enumerate() {
            let room = label.rect.w as f32 - line.used.to_f64() as f32;
            let spare = room.max(0.) * align + room.min(0.) * tail;
            let left = label.rect.x as f32 + spare - line.origin.to_f64() as f32;
            let top = label.rect.y as f32 + middle + laid.top(index);
            for placed in &line.glyphs {
                let run = inks.iter().position(|(end, ..)| placed.source.start < *end);
                let (_, ink, decoration) = inks[run.unwrap_or(inks.len() - 1)];
                let size = placed.font.size();
                let pen = left + placed.inline.to_f64() as f32;
                let x = (pen + placed.glyph.x_offset) * sx;
                let baseline = top + placed.baseline.to_f64() as f32;
                let y = ((baseline - placed.glyph.y_offset) * sy).round() as i32;
                let quarter = ((x - x.floor()) * 4.) as u8;
                let key = (
                    placed.font.0,
                    placed.glyph.id,
                    (size * sy).to_bits(),
                    quarter,
                );
                self.glyph(frame, key, (x.floor() as i32, y), clip, ink);
                // Under and through the text.
                for (bit, rise) in [(1, -0.1), (2, 0.3)] {
                    if decoration & bit != 0 {
                        let [from, to] =
                            [pen, pen + placed.glyph.advance].map(|x| (x * sx).round());
                        let y = ((baseline - rise * size) * sy).round() as i32;
                        let thick = (size * sy / 16.).round().max(1.) as i32;
                        let rect = Rect {
                            x: from as i32,
                            y,
                            w: (to - from) as i32,
                            h: thick,
                        };
                        frame.fill(rect, SQUARE, clip, ink);
                    }
                }
            }
        }
        true
    }
}
