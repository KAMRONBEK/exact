//! DirectWrite layout for software and device painting (LLP 1197 D3–D4).
mod button;
pub(crate) mod ground;
#[cfg(feature = "quads")]
pub mod hardware;
mod kept;
#[cfg(feature = "forms")]
mod lines;
#[cfg(exact_markdown_labels)]
mod markdown;
#[cfg(feature = "tray")]
mod ranges;
mod runs;
#[cfg(feature = "forms")]
mod scrolled;
#[cfg(all(feature = "pointers", feature = "copy-text"))]
mod select;
#[cfg(feature = "forms")]
pub(crate) use runs::generic;
pub use runs::Face;
use runs::{Runs, Span};

use display::{
    font::ParagraphFacts,
    frame::{inner, Clip, Grid, Radii},
    paint::{fill_inline, finish, Label, Native, Palette, Quad, View},
    Frame, Rect,
};
use exact_scene::{
    flag,
    text::{AxisOffer, Measurement, StyledPlatform, WhiteSpace},
    Kind, Metrics, TextStyle,
};
use exact_schema::Language;
use std::{
    cell::Cell,
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};
use windows::{
    core::{w, Result, HRESULT},
    Win32::{
        Foundation::ERROR_INSUFFICIENT_BUFFER,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Imaging::*,
        },
        System::Com::*,
    },
};
use windows_numerics::{Matrix3x2, Vector2};
#[cfg(feature = "forms")]
use {crate::Fonts, exact_windows_editor::tsf::FontList, std::sync::Arc};

#[derive(Clone)]
pub struct Measurer {
    factory: IDWriteFactory,
    failure: Rc<Cell<Option<HRESULT>>>,
    /// The fonts of an app that packs its own.
    #[cfg(feature = "forms")]
    fonts: Option<Arc<Fonts>>,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Style {
    pub face: Face,
    pub rtl: bool,
    pub space: WhiteSpace,
    pub break_words: bool,
    /// The most lines to show, or zero for all of them.
    pub clamp: u32,
    pub balance: bool,
    pub height: Option<f32>,
}

impl Style {
    fn single(&self, text: &str, lang: Language) -> Runs {
        let mut runs = Runs::default();
        runs.push(text, self.space, self.face, None, lang);
        runs.finish(self.space)
    }

    fn wraps(&self) -> bool {
        !matches!(self.space, WhiteSpace::Pre | WhiteSpace::Nowrap)
    }

    pub fn format(&self, factory: &IDWriteFactory) -> Result<IDWriteTextFormat> {
        self.format_with(
            factory,
            #[cfg(feature = "forms")]
            None,
        )
    }

    fn format_with(
        &self,
        factory: &IDWriteFactory,
        #[cfg(feature = "forms")] list: Option<&FontList>,
    ) -> Result<IDWriteTextFormat> {
        let face = &self.face;
        let weight = DWRITE_FONT_WEIGHT(face.weight.into());
        let choice = (face.family(), None, weight, face.slant());
        #[cfg(feature = "forms")]
        let choice = list.map_or(choice, |list| list.lead().asked());
        let (family, collection, weight, slant) = choice;
        unsafe {
            let format = factory.CreateTextFormat(
                family,
                collection,
                weight,
                slant,
                DWRITE_FONT_STRETCH_NORMAL,
                self.face.size.max(0.01),
                w!(""),
            )?;
            if self.rtl {
                format.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT)?;
            }
            format.SetWordWrapping(match self.wraps() {
                false => DWRITE_WORD_WRAPPING_NO_WRAP,
                true if self.break_words => DWRITE_WORD_WRAPPING_EMERGENCY_BREAK,
                true => DWRITE_WORD_WRAPPING_WHOLE_WORD,
            })?;
            Ok(format)
        }
    }
}

impl Measurer {
    pub fn new() -> Result<Self> {
        Ok(Self {
            factory: unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? },
            failure: Rc::default(),
            #[cfg(feature = "forms")]
            fonts: None,
        })
    }

    #[cfg(feature = "forms")]
    pub fn with_fonts(mut self, fonts: Option<Arc<Fonts>>) -> Self {
        self.fonts = fonts;
        self
    }

    /// The fonts that draw `face`, in an app that packs its own.
    #[cfg(feature = "forms")]
    pub(crate) fn list(&self, face: &Face) -> Result<Option<FontList>> {
        let list =
            |fonts: &Arc<Fonts>| fonts.list(face.family, face.weight, face.italic, face.size);
        self.fonts.as_ref().map(list).transpose()
    }

    pub fn check(&self) -> std::result::Result<(), String> {
        match self.failure.get() {
            Some(code) => Err(format!("Windows label failed: {code:?}")),
            None => Ok(()),
        }
    }

    /// Lay out a paragraph as both measurement and painting see it.
    fn layout(
        &self,
        runs: &Runs,
        style: &Style,
        (width, height): (f32, f32),
    ) -> Result<(IDWriteTextLayout, Metrics)> {
        let factory = &self.factory;
        let layout = unsafe {
            let format = style.format_with(
                factory,
                #[cfg(feature = "forms")]
                self.list(&style.face)?.as_ref(),
            )?;
            factory.CreateTextLayout(&runs.chars, &format, width.max(1.), height.max(1.))?
        };
        runs.apply(self, &layout, &style.face)?;
        let (mut metrics, gap) = space_lines(&layout, style.height)?;
        if style.balance && style.wraps() {
            runs::balance(&layout)?;
        }
        if style.clamp > 0 && style.wraps() {
            metrics.height = (runs::clamp(factory, &layout, style.clamp)? - gap).ceil();
        }
        Ok((layout, metrics))
    }

    fn metrics(&self, request: &Measurement<'_>) -> Result<Metrics> {
        let paragraph = request.paragraph;
        let (_, break_words) = ParagraphFacts::measurement(request);
        let runs = Runs::measured(request);
        #[cfg(exact_markdown_labels)]
        let lead = paragraph.strut;
        #[cfg(not(exact_markdown_labels))]
        let lead = request.runs.first().map_or(paragraph.strut, |r| r.style);
        let style = Style {
            face: Face::styled(&lead),
            rtl: paragraph.direction as u8 != 0,
            space: paragraph.white_space,
            break_words,
            clamp: paragraph.line_clamp,
            balance: paragraph.balances_lines() && matches!(request.width, AxisOffer::Definite(_)),
            height: lead.line_height.filter(|&h| h != 0.),
        };
        let width = match request.width {
            AxisOffer::MinContent => 1.,
            AxisOffer::MaxContent => 16_777_216.,
            AxisOffer::Definite(width) => width.round(),
        };
        Ok(self.layout(&runs, &style, (width, 16_777_216.))?.1)
    }
}

/// The height and baseline of a field's line. They depend only on the font, so
/// the text stays in place as other scripts are typed, and the painter and the
/// editor agree.
pub(crate) fn line_box(
    factory: &IDWriteFactory,
    face: &Face,
    height: Option<f32>,
    #[cfg(feature = "forms")] list: Option<&FontList>,
) -> Result<(f32, f32)> {
    let style = Style {
        face: *face,
        rtl: false,
        space: WhiteSpace::Pre,
        clamp: 0,
        balance: false,
        break_words: false,
        height,
    };
    let mut lines = [DWRITE_LINE_METRICS::default()];
    unsafe {
        let format = style.format_with(
            factory,
            #[cfg(feature = "forms")]
            list,
        )?;
        let layout = factory.CreateTextLayout(&[u16::from(b'x')], &format, 1e6, 1e6)?;
        layout.GetLineMetrics(Some(&mut lines), &mut 0)?;
    }
    let natural = lines[0].height;
    let height = height.unwrap_or(natural);
    Ok((height, lines[0].baseline + (height - natural) / 2.))
}

/// Give each line of a field the height and the baseline of `face`, whatever fonts it shows.
fn even_lines(
    measure: &Measurer,
    layout: &IDWriteTextLayout,
    face: &Face,
    height: Option<f32>,
) -> Result<f32> {
    let (height, baseline) = line_box(
        &measure.factory,
        face,
        height,
        #[cfg(feature = "forms")]
        measure.list(face)?.as_ref(),
    )?;
    unsafe { layout.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, height, baseline)? };
    Ok(height)
}

// Split extra leading equally above and below the natural line.
fn space_lines(layout: &IDWriteTextLayout, height: Option<f32>) -> Result<(Metrics, f32)> {
    let (height, gap) = height.map_or((None, 0.), exact_core::style_ir::named::line_and_room);
    let mut m = DWRITE_TEXT_METRICS::default();
    unsafe {
        layout.GetMetrics(&mut m)?;
        let mut lines = vec![DWRITE_LINE_METRICS::default(); m.lineCount as usize];
        layout.GetLineMetrics(Some(&mut lines), &mut m.lineCount)?;
        let line = lines.first().copied().unwrap_or_default();
        let mut baseline = line.baseline;
        if height.is_some() || gap > 0. {
            let h = height.unwrap_or(line.height);
            baseline += (h - line.height) / 2.;
            layout.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, h + gap, baseline)?;
            layout.GetMetrics(&mut m)?;
        }
        // DirectWrite counts a full advance for the final line too.
        Ok((
            Metrics::new(m.width.ceil(), (m.height - gap).ceil(), baseline),
            gap,
        ))
    }
}

impl StyledPlatform for Measurer {
    fn measure(&self, request: &Measurement<'_>) -> Metrics {
        self.metrics(request).unwrap_or_else(|e| {
            // Measurement is infallible. Refuse the entire frame before publication.
            self.failure.set(Some(e.code()));
            Metrics::new(0., 0., 0.)
        })
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

// Bound scratch space even for a paragraph much larger than the viewport.
const TILE_WIDTH: i32 = 1024;
const TILE_HEIGHT: i32 = 64;
/// How many tiles one drawing holds, below one another.
const TILES: i32 = 16;
/// A page keeps more layouts than it shows while it scrolls.
const LAYOUTS: usize = 512;
fn language(view: &View<'_>, id: u32) -> Language {
    view.snapshot
        .row::<exact_scene::TextLanguage>(id)
        .map_or_else(Language::default, |(_, tag)| Language::parse(tag))
}

/// The last part is the size of a hint that has its own.
type Shape = (Style, i32, i32, bool, u32, bool, Language, Option<u8>);

/// One label's layout, and the last frame that drew it.
struct Laid {
    text: Box<str>,
    shape: Shape,
    #[cfg(feature = "field-decorations")]
    decorations: Option<Box<[exact_windows_editor::Decoration]>>,
    layout: IDWriteTextLayout,
    frame: u64,
}

fn hash(text: &str, (style, w, h, single, alignment, ellipsis, lang, _): &Shape) -> u64 {
    let mut hasher = DefaultHasher::new();
    let face = &style.face;
    let real = [face.size, face.spacing, style.height.unwrap_or(-1.)].map(f32::to_bits);
    let words = (
        style.space as u8,
        style.clamp,
        style.balance,
        style.break_words,
        style.rtl,
    );
    let drawn = (
        face.weight,
        face.italic,
        face.family,
        face.tabular,
        face.decoration,
    );
    (
        text, real, words, drawn, w, h, single, alignment, ellipsis, lang,
    )
        .hash(&mut hasher);
    hasher.finish()
}

/// Per-window DirectWrite metrics and drawing on the window's STA thread.
pub struct Labels {
    /// A toolbar that shares the current surface's system backdrop.
    #[cfg(feature = "titlebar")]
    pub toolbar: Option<u32>,
    /// Map layout units to the client pixels of the next frame.
    pub grid: Grid,
    #[cfg(feature = "dialog-blur")]
    pub(super) blur: bool,
    pub(super) shown: Grid,
    #[cfg(all(feature = "pointers", feature = "copy-text"))]
    selection: Option<Box<select::Selection>>,
    measure: Measurer,
    layouts: HashMap<u64, Laid>,
    kept: kept::Kept,
    pub(super) ground: ground::Ground,
    frame: u64,
    software: Option<Software>,
    pub(super) pending: Vec<Ink>,
    /// Draws the page instead, but for its controls.
    #[cfg(all(windows, feature = "uniform"))]
    pub(super) uniform: Option<crate::uniform::Uniform>,
    /// The CPU draws this frame, so the walk can record throughout.
    pub(super) records: bool,
    #[cfg(feature = "forms")]
    pub(super) fields: HashMap<u32, crate::forms::FieldPaint>,
    _apartment: Apartment,
}

impl Labels {
    pub fn new() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let apartment = Apartment;
            Ok(Self {
                #[cfg(feature = "titlebar")]
                toolbar: None,
                grid: Grid::ONE,
                #[cfg(feature = "dialog-blur")]
                blur: false,
                shown: Grid::ONE,
                #[cfg(all(feature = "pointers", feature = "copy-text"))]
                selection: None,
                measure: Measurer::new()?,
                layouts: HashMap::new(),
                kept: Default::default(),
                ground: Default::default(),
                frame: 0,
                software: None,
                pending: Vec::new(),
                #[cfg(all(windows, feature = "uniform"))]
                uniform: None,
                records: false,
                #[cfg(feature = "forms")]
                fields: HashMap::new(),
                _apartment: apartment,
            })
        }
    }

    /// Draw with the fonts that the app packs. Set them before `platform`.
    #[cfg(feature = "forms")]
    pub fn with_fonts(mut self, fonts: Option<Arc<Fonts>>) -> Self {
        self.measure = self.measure.with_fonts(fonts);
        self
    }

    /// Start a frame. Forget the pixels of what neither of the last two frames drew, and
    /// its layouts too once there are many.
    pub(super) fn begin(&mut self, grid: Grid, _palette: Palette) {
        #[cfg(all(feature = "pointers", feature = "copy-text"))]
        if let Some(s) = &mut self.selection {
            s.begin(_palette);
        }
        self.grid = grid;
        self.frame += 1;
        let recent = self.frame.saturating_sub(2);
        self.kept.begin(recent);
        if self.layouts.len() > LAYOUTS {
            self.layouts.retain(|_, laid| laid.frame >= recent);
        }
    }

    #[cfg(feature = "tray")]
    pub(crate) fn measurer(&self) -> Measurer {
        self.measure.clone()
    }

    /// Use these metrics when creating the engine for this window.
    pub fn platform(&self) -> Box<dyn StyledPlatform> {
        Box::new(self.measure.clone())
    }

    /// Check both measurement and drawing before presenting the frame.
    pub fn check(&self) -> std::result::Result<(), String> {
        self.measure.check()
    }

    /// `nested` holds the runs of a joined paragraph or a title.
    fn prepare(
        &mut self,
        _opacity: u32,
        view: &View<'_>,
        frame: &mut Frame,
        label: Label<'_>,
        nested: Option<Runs>,
        batch: &mut Option<&mut Vec<Quad>>,
    ) -> Result<Option<Ink>> {
        let clip = self.grid.clip(label.clip).within(frame.bounds());
        #[cfg(feature = "field-decorations")]
        let decorated = self.fields.get(&label.id).is_some_and(|paint| {
            #[cfg(feature = "field-markdown")]
            if paint.markdown.is_some() {
                return true;
            }
            paint.runs.as_ref().is_some_and(|runs| !runs.is_empty())
        });
        #[cfg(not(feature = "field-decorations"))]
        let decorated = false;
        let blank =
            label.text.is_empty() || (!decorated && label.runs.is_empty() && label.ink & 255 == 0);
        // Tab needs the line positions even when a scrollport hides the paragraph.
        let hidden = clip.rect.is_empty();
        if blank || hidden && !label.runs.iter().any(|run| run.tracks_hits()) {
            return Ok(None);
        }
        let snapshot = view.snapshot;
        let id = if label.button { label.face } else { label.id };
        let meta = view.companion.node(id);
        let facts = meta.and_then(|m| m.paragraph).unwrap_or_default();
        let face = match &nested {
            Some(runs) => runs.spans[0].face,
            None => Face::of(view, id),
        };
        #[cfg(feature = "forms")]
        let hint = meta.and_then(|m| label.hint_size(view, m));
        #[cfg(not(feature = "forms"))]
        let hint = None;
        let shown = Face {
            size: hint.map_or(face.size, f32::from),
            ..face
        };
        // Measurement also takes the line height from the first run.
        let lead = match label.runs {
            [] => Some(facts),
            _ => view.companion.node(label.face).and_then(|m| m.paragraph),
        };
        // Only a paragraph can balance or clamp its lines.
        let body = !label.button && !label.field(view);
        let height = lead
            .and_then(|p| p.line_height)
            .filter(|&h| h > 0. || body && h < 0.);
        #[cfg(all(feature = "forms", feature = "field-markdown"))]
        let height = if label.field(view) && meta.is_some_and(|m| m.markup_markdown) {
            crate::forms::line_height(height, face.size, true)
        } else {
            height
        };
        // Only a field of several lines keeps its spaces and still wraps.
        #[cfg(feature = "forms")]
        let (label, scrolled) = match label.field(view) && label.white_space == WhiteSpace::PreWrap
        {
            true => {
                let pitch = height.unwrap_or(shown.size);
                let top = self
                    .fields
                    .get(&label.id)
                    .map(|p| p.top)
                    .unwrap_or_default();
                let (text, part) = scrolled::part(label.text, top, label.rect.h as f32 / pitch);
                (Label { text, ..label }, Some(part))
            }
            false => (label, None),
        };
        #[cfg(feature = "forms")]
        let several = scrolled.is_some();
        #[cfg(not(feature = "forms"))]
        let several = false;
        let style = Style {
            face,
            rtl: facts.rtl.unwrap_or_else(|| {
                // A select has no paragraph facts.
                let item = snapshot.item(id).filter(|_| cfg!(feature = "toggles"));
                item.is_some_and(|item| {
                    Kind::of(item.node.kind) == Some(Kind::Select)
                        && item.node.flags & flag::LAYOUTRTL != 0
                })
            }),
            space: label.white_space,
            break_words: label.break_words,
            clamp: if body { facts.clamp } else { 0 },
            balance: body && facts.balance,
            height,
        };
        #[cfg(exact_markdown_labels)]
        let wire = snapshot
            .row::<exact_scene::MarkdownRuns>(id)
            .map(|r| r.1.as_str());
        let rect = Rect {
            w: label.width as i32,
            ..label.rect
        };
        let alignment = if label.button {
            view.caption_alignment(label.id)
        } else if label.field(view) {
            // An input does not inherit an alignment, and its editor has none.
            0
        } else {
            snapshot.row::<TextStyle>(id).map_or(0, |s| s.0.alignment)
        };
        let ellipsis = meta.is_some_and(|m| m.text_overflow == 1) && !style.wraps();
        let lang = language(view, label.face);
        let key = (
            style, rect.w, rect.h, !body, alignment, ellipsis, lang, hint,
        );
        // The same layout may still be in a displayed text layer. Set its
        // alignments only on a miss. Every paint recomputes origin and clip.
        let plain = nested.as_ref().is_none_or(Runs::plain);
        #[cfg(all(feature = "pointers", feature = "copy-text"))]
        let selectable = body
            && !hidden
            && view.companion.caption(id).selectable
            && view
                .companion
                .open_modals
                .iter()
                .rev()
                .find_map(|name| view.companion.dialog(name))
                .is_none_or(|dialog| {
                    std::iter::successors(Some(id), |&n| snapshot.parent(n)).any(|n| n == dialog)
                });
        #[cfg(all(feature = "pointers", feature = "copy-text"))]
        let plain = plain && !selectable;
        #[cfg(feature = "forms")]
        let plain = plain && label.runs.iter().all(|run| run.line_look.is_none());
        #[cfg(feature = "field-decorations")]
        let decorations = self.fields.get_mut(&label.id).and_then(|paint| {
            let start = scrolled.as_ref().map_or(0, |part| part.start);
            #[cfg(feature = "field-markdown")]
            paint.prepare_markdown(start, label.text);
            let runs = paint.runs.as_deref()?;
            let disabled = snapshot
                .item(id)
                .is_some_and(|item| item.node.flags & flag::DISABLED != 0);
            crate::forms::decorations::visible(runs, start, label.text, _opacity, disabled)
        });
        // Keep a separate slot for each decorated input and each hint with its own size, even for
        // equal strings.
        let per_field = several || hint.is_some();
        #[cfg(feature = "field-decorations")]
        let per_field = per_field || decorations.is_some();
        let place = if per_field {
            label.id.into()
        } else {
            hash(label.text, &key)
        };
        let now = self.frame;
        let cached = self
            .layouts
            .get_mut(&place)
            .filter(|laid| plain && laid.shape == key && laid.text.as_ref() == label.text);
        #[cfg(exact_markdown_labels)]
        let cached = cached.filter(|_| wire.is_none());
        #[cfg(feature = "field-decorations")]
        let cached = cached.filter(|laid| {
            crate::forms::decorations::reusable(
                laid.decorations.as_deref().unwrap_or_default(),
                decorations.as_deref().unwrap_or_default(),
            )
        });
        let mut inks = Vec::new();
        #[cfg(feature = "field-decorations")]
        for run in decorations.iter().flatten().filter(|r| r.rgba as u8 != 0) {
            inks.push((run.text_range(), run.rgba));
        }
        let (layout, lasting) = if let Some(laid) = cached {
            laid.frame = now;
            (laid.layout.clone(), true)
        } else {
            let cacheable = plain && (several || label.text.len() <= 256);
            let own;
            let runs = if let Some(runs) = &nested {
                runs
            } else {
                own = Style {
                    face: shown,
                    ..style
                }
                .single(label.text, lang);
                &own
            };
            let size = (rect.w as f32, rect.h as f32);
            let (layout, _) = self.measure.layout(runs, &style, size)?;
            #[cfg(exact_markdown_labels)]
            if let Some(wire) = wire.filter(|_| style.space.preserves()) {
                markdown::paint(&layout, style.face, label.text, wire)?;
                space_lines(&layout, style.height)?;
            }
            unsafe {
                if alignment == 2 {
                    layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                } else if alignment == 6
                    || matches!(alignment, 1 | 3) && (alignment == 3) != style.rtl
                {
                    layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
                }
                if label.field(view) {
                    // A hint in one line has the baseline of the text that replaces it.
                    let lead = if several { shown } else { face };
                    even_lines(&self.measure, &layout, &lead, style.height)?;
                }
                if !body && !several {
                    layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                }
                if ellipsis {
                    runs::ellipsis(&self.measure.factory, &layout)?;
                }
            }
            inks.extend(runs.spans.iter().filter_map(|s| Some((s.range, s.ink?))));
            #[cfg(exact_markdown_labels)]
            let cacheable = cacheable && wire.is_none();
            #[cfg(feature = "field-decorations")]
            for run in decorations.iter().flatten() {
                run.apply_style(&self.measure.factory, &layout)?;
            }
            // Drawing effects hold brushes owned by a single render target.
            let cacheable = cacheable && inks.is_empty();
            if cacheable {
                let laid = Laid {
                    text: label.text.into(),
                    shape: key,
                    #[cfg(feature = "field-decorations")]
                    decorations: decorations.clone(),
                    layout: layout.clone(),
                    frame: now,
                };
                self.layouts.insert(place, laid);
            }
            (layout, cacheable)
        };
        // A balanced paragraph is narrower than its box. Place it as its lines align.
        let spare = if style.balance {
            rect.w as f32 - unsafe { layout.GetMaxWidth() }
        } else {
            0.
        };
        let shift = match alignment {
            2 => spare / 2.,
            3 => spare,
            0 if style.rtl => spare,
            _ => 0.,
        };
        let (sx, sy) = self.grid.scale();
        #[cfg(feature = "forms")]
        let above = match &scrolled {
            Some(part) => part.above(&layout, rect.h as f32)? * sy,
            None => 0.,
        };
        #[cfg(not(feature = "forms"))]
        let above = 0.;
        let rect = self.grid.rect(rect);
        #[cfg(feature = "field-decorations")]
        if let Some(runs) = &decorations {
            let mut hits = vec![DWRITE_HIT_TEST_METRICS::default(); 4];
            for run in runs {
                let Some(style) = &run.source else { continue };
                if style.background as u8 == 0 {
                    continue;
                }
                for hit in boxes(&layout, run.text_range(), &mut hits)? {
                    let area = Rect::snap(
                        rect.x as f32 + hit.left * sx,
                        rect.y as f32 + hit.top * sy - above,
                        hit.width * sx,
                        hit.height * sy,
                    );
                    fill_inline::<true>(frame, batch, self, area, clip, style.background);
                }
            }
        }
        if let Some(runs) = &nested {
            fragments(&layout, label, runs, |hit, run| {
                if run.tracks_hits() {
                    run.record_hit(Rect::snap(
                        label.rect.x as f32 + hit.left + shift,
                        label.rect.y as f32 + hit.top,
                        hit.width,
                        hit.height,
                    ));
                }
                if hidden {
                    return;
                }
                let area = Rect::snap(
                    rect.x as f32 + (hit.left + shift) * sx,
                    rect.y as f32 + hit.top * sy,
                    hit.width * sx,
                    hit.height * sy,
                );
                for &rgba in &run.backgrounds {
                    fill_inline::<true>(frame, batch, self, area, clip, rgba);
                }
            })?;
        }
        #[cfg(all(feature = "pointers", feature = "copy-text"))]
        if selectable {
            let text = nested
                .as_ref()
                .map_or_else(|| style.single(label.text, lang).chars, |r| r.chars.clone());
            let origin = (rect.x as f32 + shift * sx, rect.y as f32);
            let generation = snapshot.item(id).unwrap().node.generation;
            if let Some(range) = self.remember(
                (id, generation),
                rect.intersect(clip.rect),
                origin,
                &layout,
                text,
            ) {
                use windows::Win32::Graphics::Gdi::{
                    GetSysColor, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT,
                };
                let system = |key| {
                    let [r, g, b, _] = unsafe { GetSysColor(key) }.to_le_bytes();
                    u32::from_be_bytes([r, g, b, 255])
                };
                let mut hits = vec![Default::default(); 4];
                let contrast = self.selection.as_ref().and_then(|s| s.contrast);
                let ground = contrast.map_or_else(|| system(COLOR_HIGHLIGHT), |c| c.highlight);
                for hit in boxes(&layout, range, &mut hits)? {
                    let area = Rect::snap(
                        origin.0 + hit.left * sx,
                        origin.1 + hit.top * sy,
                        hit.width * sx,
                        hit.height * sy,
                    );
                    fill_inline::<true>(frame, batch, self, area, clip, ground);
                }
                let ink =
                    contrast.map_or_else(|| system(COLOR_HIGHLIGHTTEXT), |c| c.highlight_text);
                inks.push((range, ink));
            }
        }
        #[cfg(feature = "forms")]
        let rules = match &nested {
            Some(runs) if !hidden => lines::rules(&self.measure, &layout, label, runs)?,
            _ => Vec::new(),
        };
        // The brush of a run holds its own opacity.
        let mixed = !inks.is_empty();
        #[cfg(feature = "forms")]
        let mixed = mixed || !rules.is_empty();
        if hidden || !mixed && label.ink & 255 == 0 {
            return Ok(None);
        }
        unsafe {
            let mut edges = layout.GetOverhangMetrics()?;
            // DirectWrite excludes decorations from glyph ink. Include the text
            // bounds before scaling so the raster margin stays in device pixels.
            let decorated =
                face.decoration != 0 || label.runs.iter().any(|run| run.decoration != 0);
            #[cfg(feature = "field-decorations")]
            let decorated = decorated
                || decorations
                    .iter()
                    .flatten()
                    .any(|run| run.needs_text_bounds());
            if decorated {
                let mut text = DWRITE_TEXT_METRICS::default();
                layout.GetMetrics(&mut text)?;
                edges.top = edges.top.max(-text.top);
                edges.left = edges.left.max(-text.left);
                edges.bottom = edges.bottom.max(text.top + text.height - text.layoutHeight);
                edges.right = edges
                    .right
                    .max(text.left + text.widthIncludingTrailingWhitespace - text.layoutWidth);
            }
            #[cfg(feature = "forms")]
            for rule in &rules {
                let [top, right, bottom, left] =
                    rule.reach(layout.GetMaxWidth(), layout.GetMaxHeight());
                edges.top = edges.top.max(top);
                edges.right = edges.right.max(right);
                edges.bottom = edges.bottom.max(bottom);
                edges.left = edges.left.max(left);
            }
            // A clamp changes the layout height from which DirectWrite measures bottom overhang.
            let bottom = if style.clamp > 0 {
                (layout.GetMaxHeight() + edges.bottom) * sy - rect.h as f32
            } else {
                edges.bottom * sy
            };
            let edge = |v: f32| -(v.ceil() as i32) - 2;
            let ink = rect.inset([
                edge(edges.top * sy + above),
                edge((edges.right + shift - spare) * sx),
                edge(bottom - above),
                edge(edges.left * sx),
            ]);
            let whole = ink.intersect(Rect {
                x: 0,
                w: frame.width as i32,
                ..ink
            });
            let ink = whole.intersect(clip.rect);
            if ink.is_empty() {
                return Ok(None);
            }
            Ok(Some(Ink {
                layout,
                transform: Matrix3x2::scale(sx, sy)
                    * Matrix3x2::translation(rect.x as f32 + shift * sx, rect.y as f32 - above),
                inks,
                #[cfg(feature = "forms")]
                rules,
                color: color(if mixed { label.ink } else { label.ink | 255 }),
                opacity: if mixed { 255 } else { label.ink & 255 },
                clip,
                whole,
                bounds: ink,
                lasting,
                at: 0,
            }))
        }
    }

    fn paint(&mut self, frame: &mut Frame, ink: &Ink) -> Result<()> {
        let software = Software::ready(&mut self.software)?;
        frame.materialize();
        frame.mark(ink.bounds);
        if ink.lasting && self.kept.paint(software, frame, ink, self.frame)? {
            return Ok(());
        }
        software.rows(&[(ink, ink.bounds)], |_, x, y, row| {
            lay(frame, ink, x, y, words(row))
        })
    }

    /// Paint labels between the fills that come before and after them.
    fn paint_all(&mut self, frame: &mut Frame, inks: &[Ink], quads: &[Quad]) -> Result<()> {
        if !inks.is_empty() {
            let software = Software::ready(&mut self.software)?;
            let lasting = inks.iter().filter(|ink| ink.lasting);
            self.kept.gather(software, frame, lasting, self.frame)?;
        }
        // A fill of the whole frame replaces the one colour of an empty frame.
        let bounds = frame.bounds();
        let first = inks.first().map_or(quads.len(), |ink| ink.at);
        let whole = quads[..first].iter().take_while(|quad| {
            let covers = quad.rect.intersect(quad.clip).intersect(bounds) == bounds;
            covers && quad.radius == 0 && quad.rgba & 255 == 255
        });
        let mut start = whole.count();
        for quad in &quads[..start] {
            quad.rasterize(frame);
        }
        self.ground.fill(frame);
        for ink in inks {
            for quad in &quads[start..ink.at] {
                quad.rasterize(frame);
            }
            self.paint(frame, ink)?;
            start = ink.at;
        }
        for quad in &quads[start..] {
            quad.rasterize(frame);
        }
        Ok(())
    }

    fn draw(
        &mut self,
        view: &View<'_>,
        frame: &mut Frame,
        label: Label<'_>,
        nested: Option<Runs>,
        batch: &mut Option<&mut Vec<Quad>>,
    ) -> Result<()> {
        self.draw_with_opacity(255, view, frame, label, nested, batch)
    }

    fn draw_with_opacity(
        &mut self,
        opacity: u32,
        view: &View<'_>,
        frame: &mut Frame,
        label: Label<'_>,
        nested: Option<Runs>,
        batch: &mut Option<&mut Vec<Quad>>,
    ) -> Result<()> {
        let Some(mut ink) = self.prepare(opacity, view, frame, label, nested, batch)? else {
            return Ok(());
        };
        let plain = self.records || (ink.clip.round.is_none() && ink.opacity == 255);
        if !plain || self.pending.len() == 4096 {
            finish::<true>(frame, batch, self);
        }
        if let Some(quads) = batch {
            ink.at = quads.len();
            self.pending.push(ink);
            Ok(())
        } else {
            self.paint(frame, &ink)
        }
    }
}

// Each line or bidi segment of a marked range has its own rectangle.
// Resolve it on every paint, even when the layout's text is unchanged.
fn fragments(
    layout: &IDWriteTextLayout,
    label: Label<'_>,
    runs: &Runs,
    mut visit: impl FnMut(&DWRITE_HIT_TEST_METRICS, &display::paint::Run),
) -> Result<()> {
    let mut hits = vec![DWRITE_HIT_TEST_METRICS::default(); 4];
    let marked = runs
        .of(label)
        .filter(|(run, _)| !run.backgrounds.is_empty() || run.tracks_hits());
    for (run, Span { range, .. }) in marked {
        for hit in boxes(layout, *range, &mut hits)? {
            visit(hit, run);
        }
    }
    Ok(())
}

fn boxes<'a>(
    layout: &IDWriteTextLayout,
    range: DWRITE_TEXT_RANGE,
    hits: &'a mut Vec<DWRITE_HIT_TEST_METRICS>,
) -> Result<impl Iterator<Item = &'a DWRITE_HIT_TEST_METRICS>> {
    let mut count = 0;
    let query = |out: &mut [DWRITE_HIT_TEST_METRICS], n: &mut u32| unsafe {
        layout.HitTestTextRange(range.startPosition, range.length, 0., 0., Some(out), n)
    };
    if let Err(e) = query(hits, &mut count) {
        if e.code() != HRESULT::from_win32(ERROR_INSUFFICIENT_BUFFER.0) {
            return Err(e);
        }
        hits.resize(count as usize, Default::default());
        query(hits, &mut count)?;
    }
    Ok(hits[..count as usize]
        .iter()
        .filter(|hit| !hit.isTrimmed.as_bool()))
}

pub(super) struct Ink {
    layout: IDWriteTextLayout,
    transform: Matrix3x2,
    /// Runs with their own ink. The label's ink covers the rest.
    inks: Vec<(DWRITE_TEXT_RANGE, u32)>,
    /// The lines that DirectWrite does not draw.
    #[cfg(feature = "forms")]
    rules: Vec<lines::Rule>,
    color: D2D1_COLOR_F,
    opacity: u32,
    clip: Clip,
    /// All that the label draws within the width of the frame, and the part that shows.
    whole: Rect,
    bounds: Rect,
    /// The layout stays the same object in later frames.
    lasting: bool,
    at: usize,
}

impl Ink {
    /// Give each run its brush. A brush belongs to the target that draws it.
    fn dye(&self, target: &ID2D1RenderTarget) -> Result<()> {
        for &(range, ink) in &self.inks {
            unsafe {
                let brush = target.CreateSolidColorBrush(&color(ink), None)?;
                self.layout.SetDrawingEffect(&brush, range)?;
            }
        }
        Ok(())
    }

    fn draw(&self, target: &ID2D1RenderTarget, brush: &ID2D1SolidColorBrush, x: i32, y: i32) {
        // Translate a tile without changing the logical line breaks.
        unsafe {
            let to = Matrix3x2 {
                M31: self.transform.M31 - x as f32,
                M32: self.transform.M32 - y as f32,
                ..self.transform
            };
            #[cfg(feature = "forms")]
            self.rule(target, brush, &to, false);
            target.SetTransform(&to);
            brush.SetColor(&self.color);
            target.DrawTextLayout(
                Vector2::default(),
                &self.layout,
                brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
            #[cfg(feature = "forms")]
            self.rule(target, brush, &to, true);
        }
    }

    /// Draw its own lines under the letters, or those over them.
    #[cfg(feature = "forms")]
    fn rule(
        &self,
        target: &ID2D1RenderTarget,
        brush: &ID2D1SolidColorBrush,
        to: &Matrix3x2,
        over: bool,
    ) {
        let mut rules = self
            .rules
            .iter()
            .filter(|rule| rule.over == over)
            .peekable();
        if rules.peek().is_some() {
            unsafe { target.SetTransform(&Matrix3x2::identity()) };
            rules.for_each(|rule| rule.draw(target, brush, to));
        }
    }
}

fn color(rgba: u32) -> D2D1_COLOR_F {
    let [r, g, b, a] = rgba.to_be_bytes().map(|v| f32::from(v) / 255.);
    D2D1_COLOR_F { r, g, b, a }
}

const PREMULTIPLIED_BGRA: D2D1_PIXEL_FORMAT = D2D1_PIXEL_FORMAT {
    format: DXGI_FORMAT_B8G8R8A8_UNORM,
    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
};

struct Software {
    target: ID2D1RenderTarget,
    bitmap: IWICBitmap,
    brush: ID2D1SolidColorBrush,
    #[cfg(test)]
    drawings: usize,
}

impl Software {
    fn ready(kept: &mut Option<Self>) -> Result<&mut Self> {
        if kept.is_none() {
            *kept = Some(Self::new()?);
        }
        Ok(kept.as_mut().unwrap())
    }

    fn new() -> Result<Self> {
        unsafe {
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let bitmap = wic.CreateBitmap(
                TILE_WIDTH as u32,
                (TILE_HEIGHT * TILES) as u32,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = d2d.CreateWicBitmapRenderTarget(
                &bitmap,
                &D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    pixelFormat: PREMULTIPLIED_BGRA,
                    dpiX: 96.,
                    dpiY: 96.,
                    ..Default::default()
                },
            )?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Ok(Self {
                brush: target.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?,
                target,
                bitmap,
                #[cfg(test)]
                drawings: 0,
            })
        }
    }

    /// Draw an area of each label, in as few drawings as the bitmap allows. Pass on the pixels of
    /// each line of each tile with the index of their label and their place.
    fn rows(
        &mut self,
        labels: &[(&Ink, Rect)],
        mut row: impl FnMut(usize, i32, i32, &[u8]),
    ) -> Result<()> {
        // Where each tile starts in the coordinates of its label, and the part of it to draw.
        let mut tiles = Vec::new();
        for (index, &(label, area)) in labels.iter().enumerate() {
            label.dye(&self.target)?;
            // A changing clip must not shift the subpixel origin of a glyph.
            let first = area.x / TILE_WIDTH * TILE_WIDTH;
            for y in (area.y..area.y + area.h).step_by(TILE_HEIGHT as usize) {
                for x in (first..area.x + area.w).step_by(TILE_WIDTH as usize) {
                    let (w, h) = (TILE_WIDTH, TILE_HEIGHT);
                    let tile = Rect { x, y, w, h };
                    tiles.push((index, x, y, tile.intersect(area)));
                }
            }
        }
        for tiles in tiles.chunks(TILES as usize) {
            #[cfg(test)]
            {
                self.drawings += 1;
            }
            let placed = || tiles.iter().zip((0..).step_by(TILE_HEIGHT as usize));
            unsafe {
                self.target.BeginDraw();
                for (&(index, x, y, part), top) in placed() {
                    let clip = D2D_RECT_F {
                        left: (part.x - x) as f32,
                        top: top as f32,
                        right: (part.x + part.w - x) as f32,
                        bottom: (top + part.h) as f32,
                    };
                    self.target.SetTransform(&Matrix3x2::identity());
                    self.target
                        .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
                    self.target.Clear(None);
                    labels[index].0.draw(&self.target, &self.brush, x, y - top);
                    self.target.PopAxisAlignedClip();
                }
                self.target.EndDraw(None, None)?;
                let drawn = WICRect {
                    X: 0,
                    Y: 0,
                    Width: TILE_WIDTH,
                    Height: tiles.len() as i32 * TILE_HEIGHT,
                };
                // The drawing stays locked until these tiles are read.
                let lock = self.bitmap.Lock(&drawn, WICBitmapLockRead.0 as u32)?;
                let stride = lock.GetStride()? as usize;
                let (mut size, mut data) = (0, std::ptr::null_mut());
                lock.GetDataPointer(&mut size, &mut data)?;
                // SAFETY: the lock owns this many readable bytes until it drops.
                let pixels = std::slice::from_raw_parts(data, size as usize);
                for (&(index, x, _, part), top) in placed() {
                    for dy in 0..part.h {
                        let start = (top + dy) as usize * stride + (part.x - x) as usize * 4;
                        let line = &pixels[start..start + part.w as usize * 4];
                        row(index, part.x, part.y + dy, line);
                    }
                }
            }
        }
        Ok(())
    }
}

/// The `0xAARRGGBB` words of a line that Direct2D drew.
fn words(row: &[u8]) -> impl ExactSizeIterator<Item = u32> + '_ {
    row.chunks_exact(4)
        .map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]]))
}

/// Blend one line of a label's pixels over the part of the frame that its clip leaves.
fn lay(frame: &mut Frame, label: &Ink, x: i32, y: i32, row: impl ExactSizeIterator<Item = u32>) {
    let (from, to) = label.clip.columns(y, x, x + row.len() as i32);
    if from >= to {
        return;
    }
    let line = y as usize * frame.width as usize;
    let pixels = &mut frame.pixels[line + from as usize..line + to as usize];
    let over = pixels.iter_mut().zip(row.skip((from - x) as usize));
    match label.opacity {
        255 => over.for_each(|(pixel, ink)| *pixel = cover(*pixel, ink)),
        opacity => over.for_each(|(pixel, ink)| blend(pixel, ink, opacity)),
    }
}

/// [`blend`] at full opacity, two channels at a time.
fn cover(pixel: u32, ink: u32) -> u32 {
    let rest = 255 - (ink >> 24);
    let pair = |under: u32| {
        // Each half holds at most 255 * 255 + 127, where `(v + 1 + (v >> 8)) >> 8` is `v / 255`.
        let sum = (under & 0xff_00ff) * rest + 0x7f_007f;
        (sum + 0x1_0001 + (sum >> 8 & 0xff_00ff)) >> 8 & 0xff_00ff
    };
    // No channel of premultiplied ink is above its alpha, so no sum passes 255.
    ink + (pair(pixel) | pair(pixel >> 8) << 8)
}

/// Blend a premultiplied pixel over another.
fn blend(pixel: &mut u32, ink: u32, opacity: u32) {
    let alpha = (ink >> 24) * opacity;
    if alpha == 0 {
        return;
    }
    let channel = |i: usize| {
        let shift = i * 8;
        let sum = (ink >> shift & 255) * opacity * 255 + (*pixel >> shift & 255) * (65025 - alpha);
        ((sum + 32512) / 65025).min(255) << shift
    };
    *pixel = channel(3) | channel(2) | channel(1) | channel(0);
}

/// A dialog's title, in the size and weight that Windows gives its own.
#[cfg(feature = "shell")]
fn heading(view: &View<'_>, id: u32, text: &str) -> (Runs, Style) {
    let style = Style {
        face: Face {
            size: 20.,
            weight: 600,
            ..Face::of(view, id)
        },
        rtl: false,
        space: WhiteSpace::Normal,
        clamp: 0,
        balance: false,
        break_words: false,
        height: None,
    };
    let mut runs = Runs::default();
    runs.push(text, style.space, style.face, None, language(view, id));
    (runs.finish(style.space), style)
}

impl Native for Labels {
    #[cfg(feature = "dialog-blur")]
    fn blur_backdrop(&mut self, frame: &mut Frame, radius: f32) {
        #[cfg(all(windows, feature = "uniform"))]
        if let Some(uniform) = &mut self.uniform {
            if self.blur {
                uniform.blur(frame, radius * self.grid.scale().1);
            }
            return;
        }
        crate::backdrop::blur(frame, radius, self.grid, self.blur);
    }

    #[cfg(feature = "titlebar")]
    fn is_backdrop(&self, node: u32) -> bool {
        self.toolbar == Some(node)
    }

    fn focus(&self, frame: &mut Frame, rect: Rect, radii: Radii, clip: Clip, palette: Palette) {
        let scale = self.grid.scale().1;
        let width = |dips: f32| [((dips * scale).round() as i32).max(1); 4];
        let outer = width(2.);
        let ink = palette.tone(display::paint::Tone::Edge, [0x000000ff, 0xffffffff]);
        frame.border(rect, radii, outer, [ink; 4], clip);
        let (rect, radii) = inner(rect, radii, outer);
        frame.border(rect, radii, width(1.), [ink ^ 0xffffff00; 4], clip);
    }

    #[cfg(all(feature = "pointers", feature = "copy-text"))]
    fn cover_selection(&mut self, seen: Rect) {
        if let Some(s) = &mut self.selection {
            s.cover(seen);
        }
    }

    fn grid(&self) -> Grid {
        self.grid
    }

    #[cfg(feature = "scales")]
    fn set_grid(&mut self, grid: Grid) {
        self.grid = grid;
    }

    #[cfg(feature = "scales")]
    fn trims_layers(&self) -> bool {
        // Selection covers use positions in the original layer.
        #[cfg(all(feature = "pointers", feature = "copy-text"))]
        if self.selection.is_some() {
            return false;
        }
        !self.composes()
    }

    #[cfg(all(windows, feature = "uniform"))]
    fn composes(&self) -> bool {
        self.uniform.is_some()
    }

    #[cfg(all(windows, feature = "uniform"))]
    fn delegate_scoped(&mut self, _: u32, kind: Kind, _: Rect, palette: Palette) -> bool {
        let uniform = self.uniform.as_mut();
        uniform.is_some_and(|uniform| uniform.draws(kind, palette))
    }

    #[cfg(all(windows, feature = "uniform"))]
    fn lift(&mut self, frame: &mut Frame, boxes: &[(u32, (f32, f32))]) {
        if let Some(uniform) = &mut self.uniform {
            uniform.lift(frame, boxes);
        }
    }

    #[cfg(all(windows, feature = "uniform"))]
    fn shows(&mut self, id: u32, kind: Kind, seen: Rect, hides: bool) -> bool {
        let uniform = self.uniform.as_mut();
        uniform.is_some_and(|uniform| uniform.shows(id, kind, seen, hides))
    }

    #[cfg(all(windows, feature = "uniform"))]
    fn shows_posed(&mut self, id: u32, seen: Rect, paints: bool) -> bool {
        let uniform = self.uniform.as_mut();
        uniform.is_some_and(|uniform| uniform.shows_posed(id, seen, paints))
    }

    #[cfg(all(windows, feature = "uniform"))]
    fn turn(&mut self, frame: &mut Frame) {
        if let Some(uniform) = &mut self.uniform {
            uniform.turn(frame);
        }
    }

    #[cfg(all(windows, feature = "uniform"))]
    fn sticks(&mut self, id: u32, from: f32, to: f32) {
        if let Some(uniform) = &mut self.uniform {
            uniform.sticks(id, from, to);
        }
    }

    #[cfg(all(windows, feature = "uniform"))]
    fn leaves(&mut self, left: Option<&display::host::motion::exits::Leaving>) {
        if let Some(uniform) = &mut self.uniform {
            uniform.leaves(left);
        }
    }

    #[cfg(all(windows, feature = "uniform"))]
    fn hovers(&self, id: u32) -> bool {
        let uniform = self.uniform.as_ref();
        uniform.is_some_and(|uniform| uniform.hovers(id))
    }

    #[cfg(all(windows, feature = "uniform"))]
    fn waits(&self, area: Rect) -> bool {
        let mut inks = self.pending.iter();
        inks.any(|ink| !ink.bounds.intersect(area).is_empty())
    }

    fn label(
        &mut self,
        view: &View<'_>,
        frame: &mut Frame,
        label: Label<'_>,
        batch: &mut Option<&mut Vec<Quad>>,
    ) -> bool {
        #[cfg(all(windows, feature = "uniform"))]
        if let Some(uniform) = &mut self.uniform {
            if uniform.text(view, label) {
                return true;
            }
        }
        if label.button {
            if let Err(e) = self.button(view, frame, label, batch) {
                self.measure.failure.set(Some(e.code()));
            }
            return true;
        }
        let nested = (!label.runs.is_empty()).then(|| Runs::joined(view, label));
        if let Err(e) = self.draw(view, frame, label, nested, batch) {
            self.measure.failure.set(Some(e.code()));
        }
        true
    }

    #[cfg(feature = "field-decorations")]
    fn field_label(
        &mut self,
        view: &View<'_>,
        frame: &mut Frame,
        label: Label<'_>,
        opacity: u32,
        batch: &mut Option<&mut Vec<Quad>>,
    ) -> bool {
        if let Err(e) = self.draw_with_opacity(opacity, view, frame, label, None, batch) {
            self.measure.failure.set(Some(e.code()));
        }
        true
    }

    fn shapes(&self) -> bool {
        true
    }

    #[cfg(feature = "shell")]
    fn title_height(&mut self, view: &View<'_>, id: u32, text: &str, width: f32) -> f32 {
        let (runs, style) = heading(view, id, text);
        match self.measure.layout(&runs, &style, (width, 1e6)) {
            Ok((_, metrics)) => metrics.height,
            Err(e) => {
                self.measure.failure.set(Some(e.code()));
                0.
            }
        }
    }

    #[cfg(feature = "shell")]
    fn title(
        &mut self,
        view: &View<'_>,
        frame: &mut Frame,
        label: Label<'_>,
        batch: &mut Option<&mut Vec<Quad>>,
    ) -> bool {
        let (runs, _) = heading(view, label.id, label.text);
        if let Err(e) = self.draw(view, frame, label, Some(runs), batch) {
            self.measure.failure.set(Some(e.code()));
        }
        true
    }

    #[cfg(feature = "artwork")]
    fn caption_size(&self, view: &View<'_>, button: u32, text: &str) -> (f32, f32) {
        let node = view.captions(button).next().map_or(button, |(id, _)| id);
        match self.caption_metrics(view, node, text, WhiteSpace::Nowrap, 1e6) {
            Ok(metrics) => (metrics.width, metrics.height),
            Err(e) => {
                self.measure.failure.set(Some(e.code()));
                (0., 0.)
            }
        }
    }

    fn pending(&self) -> bool {
        !self.pending.is_empty()
    }

    fn records(&self) -> bool {
        self.records
    }

    fn replay(&mut self, frame: &mut Frame, quads: &[Quad]) {
        let inks = std::mem::take(&mut self.pending);
        if let Err(e) = self.paint_all(frame, &inks, quads) {
            self.measure.failure.set(Some(e.code()));
        }
    }
}

#[cfg(test)]
#[path = "../tests/labels/cache.rs"]
mod cache;
#[cfg(test)]
#[path = "../tests/labels/ligatures.rs"]
mod ligatures;
