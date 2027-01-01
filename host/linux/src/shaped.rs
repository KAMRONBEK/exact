//! One Pango attribute mapping for the runs that layout measures and the labels that a
//! window or a frame draws.
use exact_core_engine::{ParagraphFacts, TerminalNodeMeta};
use exact_scene::{
    text::{AxisOffer, Measurement, Paragraph, ResolvedStyle, StyledPlatform, WhiteSpace},
    Metrics, TextLanguage,
};
use exact_schema::Language;
use pangocairo::pango::{self, prelude::FontMapExt};
use std::{borrow::Cow, cell::RefCell, collections::HashMap, rc::Rc};

#[cfg(any(feature = "wayland-desktop", feature = "frames"))]
mod caption;
#[cfg(any(feature = "desktop", feature = "frames"))]
mod moved;
#[cfg(any(feature = "wayland-desktop", feature = "frames"))]
pub(crate) use caption::{fit, Caption};
#[cfg(any(feature = "desktop", feature = "frames"))]
pub(crate) use moved::{px, Moved, Stroke};

// The core prefixes padded runs with the room on either side, in pixels.
fn room(raw: &str) -> Option<([f32; 2], &str)> {
    let (edges, body) = raw.strip_prefix('\u{fdd0}')?.split_once('\u{fdd0}')?;
    let (before, after) = edges.split_once(' ')?;
    let edges: [f32; 2] = [before.parse().ok()?, after.parse().ok()?];
    edges
        .iter()
        .all(|n| n.is_finite() && *n >= 0.)
        .then_some((edges, body))
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Space {
    pub byte: u32,
    pub width: f32,
    pub height: f32,
}

pub(crate) const JOIN: &str = "\u{2060}";
impl Space {
    pub fn apply(self, attrs: &pango::AttrList, text: &str) {
        let rect = pango::Rectangle::new(
            0,
            -units(self.height),
            units(self.width),
            units(self.height),
        );
        let mut shape: pango::Attribute = pango::AttrShape::new(&rect, &rect).into();
        shape.set_start_index(self.byte);
        shape.set_end_index(self.byte + JOIN.len() as u32);
        attrs.insert(shape);
        if self.height > 0. {
            // Keep the symbol with the following word, including a space before the word.
            let tail = self.byte as usize + JOIN.len();
            if let Some((i, ch)) = text[tail..].char_indices().find(|(_, ch)| *ch != ' ') {
                let mut join: pango::Attribute = pango::AttrInt::new_allow_breaks(false).into();
                join.set_start_index(self.byte);
                join.set_end_index((tail + i + ch.len_utf8()) as u32);
                attrs.insert(join);
            }
        }
    }
}

pub(crate) fn append_spaced(
    text: &mut String,
    body: &str,
    [before, after]: [f32; 2],
    height: f32,
    mut add: impl FnMut(Space),
) {
    let image = body == JOIN;
    let mut insert = |text: &mut String, width: f32, height: f32| {
        if width > 0. {
            add(Space {
                byte: text.len() as u32,
                width,
                height,
            });
            // Pango can break before an object, but a word joiner forbids a break on either side.
            text.push_str(if height > 0. { "\u{fffc}" } else { JOIN });
        }
    };
    insert(text, before, if image { height } else { 0. });
    if !image {
        text.push_str(body);
    }
    insert(text, after, 0.);
}

const SCALE: f32 = pango::SCALE as f32;
pub(crate) fn units(px: f32) -> i32 {
    (px * SCALE).round() as i32
}

/// A bit of [`Run::decoration`]: its owner keeps a [`LineLook`](crate::paint::LineLook) for it.
pub(crate) const OWN_LINES: u8 = 4;

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct Run {
    pub end: u32,
    pub face: ParagraphFacts,
    pub italic: bool,
    /// The lines as in `text_decoration_line`, and [`OWN_LINES`].
    pub decoration: u8,
    pub ink: Option<u32>,
    language: Language,
}

impl Run {
    #[cfg(feature = "wayland-desktop")]
    pub(crate) fn plain_ink(self) -> Option<u32> {
        let ink = self.ink.unwrap_or(0x202020ff);
        (self.face.spacing == 0. && self.decoration == 0 && ink & 255 == 255).then_some(ink)
    }

    /// How far a glyph of this size can extend beyond its line.
    #[cfg(feature = "wayland-desktop")]
    pub(crate) fn reach(&self) -> i32 {
        self.face.size.ceil() as i32
    }

    #[cfg(feature = "wayland-desktop")]
    pub(crate) fn opening(size: u32, ink: u32) -> Self {
        let mut run = Self {
            ink: Some(ink),
            ..Self::default()
        };
        run.face.size = size as f32;
        run.whole()
    }

    #[cfg(feature = "desktop")]
    pub(crate) fn whole(mut self) -> Self {
        self.end = u32::MAX;
        self
    }

    #[cfg(feature = "desktop")]
    pub(crate) fn attributes(self) -> pango::AttrList {
        let attrs = pango::AttrList::new();
        self.apply(&attrs, 0);
        attrs
    }

    /// The face in the properties of a GTK style sheet, whose weights are whole hundreds.
    #[cfg(feature = "desktop")]
    pub(crate) fn push_face(&self, css: &mut String) {
        use std::fmt::Write;
        if let Some(family) = family(self.face.family) {
            write!(css, "font-family: {family};").unwrap();
        }
        if self.face.weight > 0 {
            let weight = ((self.face.weight + 50) / 100 * 100).clamp(100, 900);
            write!(css, "font-weight: {weight};").unwrap();
        }
        if self.italic {
            css.push_str("font-style: italic;");
        }
    }

    /// Pango has no opacity for a line, which takes the opacity of the letters.
    pub(crate) fn colour_lines(&self, attrs: &pango::AttrList, from: u32, inks: &[Option<u32>; 2]) {
        let colours = [
            pango::AttrColor::new_underline_color,
            pango::AttrColor::new_strikethrough_color,
        ];
        for (rgba, new) in inks.iter().zip(colours) {
            let Some(rgba) = rgba else { continue };
            let [r, g, b, _] = rgba.to_be_bytes().map(|n| u16::from(n) * 257);
            let mut attr: pango::Attribute = new(r, g, b).into();
            attr.set_start_index(from);
            attr.set_end_index(self.end);
            attrs.insert(attr);
        }
    }

    pub(crate) fn apply(&self, attrs: &pango::AttrList, from: u32) {
        let add = |mut attr: pango::Attribute| {
            attr.set_start_index(from);
            attr.set_end_index(self.end);
            attrs.insert(attr);
        };
        let f = self.face;
        if f.size > 0. {
            add(pango::AttrSize::new_size_absolute(units(f.size)).into());
        }
        if let Some(family) = family(f.family) {
            add(pango::AttrString::new_family(&family).into());
        }
        if f.weight > 0 {
            add(pango::AttrInt::new_weight(weight(f.weight)).into());
        }
        if self.italic {
            add(pango::AttrInt::new_style(pango::Style::Italic).into());
        }
        if f.spacing != 0. {
            add(pango::AttrInt::new_letter_spacing(units(f.spacing)).into());
        }
        if let Some(height) = f.line_height {
            add(pango::AttrInt::new_line_height_absolute(units(height)).into());
        }
        if f.numeric != 0 {
            add(pango::AttrFontFeatures::new("tnum=1").into());
        }
        if let Some(language) = spoken(self.language) {
            add(language.into());
        }
        if self.decoration & 1 != 0 {
            add(pango::AttrInt::new_underline(pango::Underline::Single).into());
        }
        if self.decoration & 2 != 0 {
            add(pango::AttrInt::new_strikethrough(true).into());
        }
        if let Some(rgba) = self.ink {
            let channel = |shift: u32| (((rgba >> shift) & 255) * 257) as u16;
            add(pango::AttrColor::new_foreground(channel(24), channel(16), channel(8)).into());
            add(pango::AttrInt::new_foreground_alpha(channel(0)).into());
        }
    }
}

pub(crate) fn weight(css: u16) -> pango::Weight {
    use pango::Weight::*;
    match css {
        ..=149 => Thin,
        150..=249 => Ultralight,
        250..=349 => Light,
        350..=449 => Normal,
        450..=549 => Medium,
        550..=649 => Semibold,
        650..=749 => Bold,
        750..=849 => Ultrabold,
        _ => Heavy,
    }
}

/// The family of a wire value, for Pango and for a style sheet.
fn family(wire: u16) -> Option<Cow<'static, str>> {
    match wire {
        3 | 4 => Some("serif".into()),
        5 | 6 => Some("monospace".into()),
        1 | 2 => Some("sans-serif".into()),
        _ => stack(wire).map(Cow::from),
    }
}

/// The name that Fontconfig has for a list of families of the plan. The first eight stacks are
/// the generic families.
pub(crate) fn stack(wire: u16) -> Option<String> {
    (wire >= 8).then(|| format!("-exact-stack-{wire}"))
}

pub(crate) struct Font {
    /// The least height of a control of the theme.
    pub row: f32,
    /// What an entry of the theme adds above and below its text.
    pub edges: f32,
    /// The theme's height for a slider, or 0 where the plan has none.
    pub slider: f32,
    pub round: bool,
    pub theme: Option<pango::FontDescription>,
}

pub(crate) type LabelKey = (u32, u32, Paragraph, ResolvedStyle);

pub(crate) struct LabelMetrics {
    pub key: Rc<LabelKey>,
    /// The last result for each kind of offer, with the width of a fixed one.
    widths: [Option<(f32, Metrics)>; 3],
}

#[derive(Default)]
pub(crate) struct Labels {
    last: Option<Rc<LabelKey>>,
    pub pages: [HashMap<Box<str>, LabelMetrics>; 2],
}

pub(crate) struct Measurer {
    pub labels: Option<Box<RefCell<Labels>>>,
    pub context: pango::Context,
    pub row: f32,
    edges: f32,
    slider: f32,
}

impl Font {
    #[cfg(feature = "desktop")]
    pub(crate) fn prepare(&self, plan: &exact_plan::Plan) -> Option<Measurer> {
        use exact_schema::NodeType;
        plan.nodes
            .iter()
            .any(|node| {
                matches!(
                    NodeType::from_wire(node.node_type),
                    Some(NodeType::Text | NodeType::TextInput)
                )
            })
            .then(|| {
                let measure = self.for_plan(plan);
                if let Some(face) = &self.theme {
                    let _ = measure.context.load_font(face);
                }
                measure
            })
    }

    pub(crate) fn for_plan(&self, plan: &exact_plan::Plan) -> Measurer {
        let mut measure = self.measurer();
        if exact_core_plan::lists::uses_window(plan) {
            measure.labels = Some(Box::default());
        }
        measure
    }

    pub fn measurer(&self) -> Measurer {
        // Each thread has a font map, so a change of the app's fonts reaches every measurer on it.
        let context = pangocairo::FontMap::default().create_context();
        context.set_round_glyph_positions(self.round);
        let face = self
            .theme
            .clone()
            .unwrap_or_else(|| pango::FontDescription::from_string("Sans 10"));
        context.set_font_description(Some(&face));
        Measurer {
            labels: None,
            context,
            row: self.row,
            edges: self.edges,
            slider: self.slider,
        }
    }
}

// Find the narrowest whole-pixel measure with the same number of lines.
pub(crate) fn balanced(layout: &pango::Layout, width: i32) -> i32 {
    let count = layout.line_count();
    if !(2..=6).contains(&count) || layout.text().contains('\n') {
        return width;
    }
    let (mut low, mut high) = (1, width);
    while low < high {
        let mid = low + (high - low) / 2;
        layout.set_width(units(mid as f32));
        if layout.line_count() > count {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    layout.set_width(units(high as f32));
    high
}

impl StyledPlatform for Measurer {
    fn measure(&self, m: &Measurement<'_>) -> Metrics {
        self.label(m, || {
            self.layout(m, (1.5 * m.paragraph.strut.font_size).ceil().min(self.row))
        })
    }
    fn measure_single_line_field(&self, m: &Measurement<'_>) -> Metrics {
        let text = self.layout(m, 0.);
        let height = (text.height + self.edges).max(self.row);
        let above = (height - text.height) / 2.;
        Metrics::new(text.width, height, text.baseline + above)
    }
    fn measure_field(&self, m: &Measurement<'_>) -> Metrics {
        self.layout(m, self.row)
    }
    // The painter of a frame places no room beside a run.
    #[cfg(target_os = "linux")]
    fn measures_room(&self) -> bool {
        cfg!(feature = "desktop")
    }
    #[cfg(target_os = "linux")]
    fn styles_markdown(&self) -> bool {
        cfg!(feature = "desktop")
    }

    fn slider_height(&self) -> f32 {
        self.slider
    }
}

impl Measurer {
    // A virtual list can remount a caption on a different node. Keep its
    // measurements on this worker, independent of node identity.
    pub fn label(&self, m: &Measurement<'_>, shape: impl FnOnce() -> Metrics) -> Metrics {
        let (Some(labels), [run]) = (&self.labels, m.runs) else {
            return shape();
        };
        let (offer, width) = match m.width {
            AxisOffer::MaxContent => (0, 0.),
            AxisOffer::MinContent => (1, 0.),
            AxisOffer::Definite(width) => (2, width),
        };
        if run.text.len() > 128
            || run.inline.is_some()
            || !run.edges.is_empty()
            || m.height != AxisOffer::MaxContent
            || !m.exclusions.is_empty()
            || m.atoms != Default::default()
        {
            return shape();
        }
        let key = (
            self.context.serial(),
            self.context.font_map().map_or(0, |map| map.serial()),
            m.paragraph,
            run.style,
        );
        let Labels { last, pages } = &mut *labels.borrow_mut();
        let text = run.text.as_ref();
        // Adjacent rows usually share typography. A different style on the
        // next row must not evict measurements for the rest of the list.
        let mut fresh = || {
            if last.as_deref() != Some(&key) {
                *last = Some(Rc::new(key));
            }
            LabelMetrics {
                key: last.as_ref().unwrap().clone(),
                widths: [None; 3],
            }
        };
        let entry = if let Some(entry) = pages.iter_mut().find_map(|p| p.get_mut(text)) {
            if *entry.key != key {
                *entry = fresh();
            }
            entry
        } else {
            // Drop the older half together so a reversal at the limit stays warm.
            if pages[0].len() == 512 {
                pages.swap(0, 1);
                pages[0].clear();
            }
            pages[0].entry(text.into()).or_insert_with(fresh)
        };
        match entry.widths[offer] {
            Some((last, metrics)) if last == width => metrics,
            _ => entry.widths[offer].insert((width, shape())).1,
        }
    }

    pub fn layout(&self, m: &Measurement<'_>, minimum: f32) -> Metrics {
        let p = m.paragraph;
        let layout = pango::Layout::new(&self.context);
        let attrs = pango::AttrList::new();
        let mut text = String::new();
        let mut spaces = Vec::new();
        let mut spacing = 0.0_f32;
        for run in m.runs {
            let start = text.len() as u32;
            let raw = run.text.as_ref();
            if let Some((room, body)) = room(raw) {
                append_spaced(&mut text, body, room, run.style.font_size, |place| {
                    spaces.push(place)
                });
            } else {
                text.push_str(raw);
            }
            let s = run.style;
            spacing = spacing.max(s.letter_spacing);
            Run {
                end: text.len() as u32,
                face: ParagraphFacts {
                    size: s.font_size,
                    family: s.font_family,
                    weight: s.font_weight,
                    line_height: s.line_height,
                    spacing: s.letter_spacing,
                    numeric: s.font_variant_numeric,
                    ..Default::default()
                },
                italic: s.font_style as u8 != 0,
                language: s.language,
                ..Default::default()
            }
            .apply(&attrs, start);
        }
        for space in spaces {
            space.apply(&attrs, &text);
        }
        layout.set_text(&text);
        layout.set_attributes(Some(&attrs));
        let wrap = !matches!(p.white_space, WhiteSpace::Nowrap | WhiteSpace::Pre);
        if wrap {
            match m.width {
                AxisOffer::Definite(w) => {
                    layout.set_wrap(pango::WrapMode::WordChar);
                    layout.set_width(units(w.max(1.)));
                    if p.balances_lines() {
                        balanced(&layout, w.ceil() as i32);
                    }
                }
                AxisOffer::MinContent => layout.set_width(1),
                AxisOffer::MaxContent => {}
            }
        }
        if p.line_clamp > 0 {
            layout.set_height(-(p.line_clamp.min(i32::MAX as u32) as i32));
            layout.set_ellipsize(pango::EllipsizeMode::End);
        }
        let (_, h) = layout.pixel_size();
        let mut w = (layout.size().0 as f32 / SCALE).ceil();
        let mut height = h as f32;
        if p.strut.line_height.is_none() && layout.line_count() <= 1 {
            height = height.max(minimum);
        }
        let baseline =
            (layout.baseline() as f32 / SCALE + (height - h as f32) / 2.).clamp(0., height);
        // Pango can omit the outer letter spacing from the reported width
        // and still count it when deciding where to break the line.
        if wrap && spacing > 0. {
            let limit = match layout.width() {
                -1 => f32::INFINITY,
                px => px as f32 / SCALE,
            };
            if w < limit {
                let lines = (layout.line_count(), layout.is_ellipsized());
                layout.set_wrap(pango::WrapMode::WordChar);
                layout.set_width(units(w));
                if (layout.line_count(), layout.is_ellipsized()) > lines {
                    w = (w + spacing).min(limit).ceil();
                }
            }
        }
        Metrics::new(w, height, baseline)
    }
}

/// Pango reads an unspecified language from the process locale.
pub(crate) fn spoken(language: Language) -> Option<pango::AttrLanguage> {
    (language != Language::default())
        .then(|| pango::AttrLanguage::new(&pango::Language::from_string(language.tag())))
}

/// The language a text inherits.
pub(crate) fn language(scene: &exact_scene::Snapshot, node: u32) -> Language {
    scene
        .row::<TextLanguage>(node)
        .map_or_else(Language::default, |(_, tag)| Language::parse(tag))
}

pub(crate) fn from_meta(
    m: &TerminalNodeMeta,
    end: u32,
    ink: Option<u32>,
    language: Language,
) -> Run {
    let mut face = m.paragraph.unwrap_or_default();
    if m.semantic_tag.as_deref() == Some("strong") && face.weight == 0 {
        face.weight = 700;
    }
    Run {
        end,
        face,
        italic: m.font_slant != 0 || m.semantic_tag.as_deref() == Some("em"),
        decoration: m.text_decoration_line,
        ink,
        language,
    }
}

pub(crate) fn wraps(meta: &TerminalNodeMeta) -> bool {
    !matches!(meta.white_space, 1 | 2)
}

/// Which part of a text gives way to an ellipsis. A `line-clamp` always shows one, and another
/// line only for its `text-overflow`.
pub(crate) fn ellipsize(meta: &TerminalNodeMeta, clamp: u32) -> pango::EllipsizeMode {
    let one_line = !wraps(meta);
    match meta.text_overflow {
        2 if clamp != 0 || one_line => pango::EllipsizeMode::Middle,
        1 if one_line => pango::EllipsizeMode::End,
        _ if clamp != 0 => pango::EllipsizeMode::End,
        _ => pango::EllipsizeMode::None,
    }
}

/// The whole pixels that a box `span` pixels wide offered its lines. Its snapped edges can be a
/// pixel nearer, depending on where it starts.
#[cfg(feature = "desktop")]
pub(crate) fn offered(span: f32) -> i32 {
    let units = exact_scene::text::line_offer((span * 64.).round() as i32);
    crate::font::pixels(units as f32 / 64.) as i32
}
