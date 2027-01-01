//! A field keeps its author's type while the editor is over it (LLP 1271.002 D1).
use super::{caret, format::Format, text_change, FontList, History, Reveal, Store};
use crate::{Decoration, Document, Field, Top};
use std::cell::RefMut;
use windows::Win32::Graphics::DirectWrite::*;
use windows_core::{Result, PCWSTR};

/// The type of a field without a `Typeface`, in layout units.
pub(super) const PLAIN_SIZE: f32 = 16.;
pub(super) const PLAIN_LINE: f32 = 22.;
pub(super) const PLAIN_BASELINE: f32 = 17.;

/// One font and one uniform line box, in layout units.
#[derive(Clone, PartialEq)]
pub struct Typeface {
    pub family: PCWSTR,
    /// The fonts that draw the text in place of `family`, in an app that packs its own.
    pub list: Option<FontList>,
    pub size: f32,
    pub weight: i32,
    pub italic: bool,
    pub rtl: bool,
    pub spacing: f32,
    pub tabular: bool,
    pub height: f32,
    pub baseline: f32,
    /// The width at which a multiline field breaks its lines. The painter
    /// breaks them at the same one, whatever the window's pixels round to.
    pub wrap: Option<f32>,
}

impl Typeface {
    pub(super) unsafe fn format(&self, factory: &IDWriteFactory, scale: f32) -> Result<Format> {
        let slant = match self.italic {
            true => DWRITE_FONT_STYLE_ITALIC,
            false => DWRITE_FONT_STYLE_NORMAL,
        };
        let (family, collection, weight, slant) = match &self.list {
            Some(list) => list.lead().asked(),
            None => (self.family, None, DWRITE_FONT_WEIGHT(self.weight), slant),
        };
        let text = factory.CreateTextFormat(
            family,
            collection,
            weight,
            slant,
            DWRITE_FONT_STRETCH_NORMAL,
            self.size * scale,
            windows_core::w!(""),
        )?;
        if self.rtl {
            text.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT)?;
        }
        text.SetLineSpacing(
            DWRITE_LINE_SPACING_METHOD_UNIFORM,
            self.height * scale,
            self.baseline * scale,
        )?;
        Ok(Format {
            text,
            spacing: self.spacing * scale,
            tabular: self.tabular,
            list: self.list.clone(),
        })
    }
}

/// The type of a placeholder with a size of its own.
#[derive(Clone, PartialEq)]
pub struct HintFace {
    pub size: f32,
    /// The fonts for that size, in an app that packs its own.
    pub list: Option<FontList>,
    /// The height and baseline of each line in a textarea. None keeps the editor's
    /// line, so a one-line hint has the baseline of the text.
    pub line: Option<(f32, f32)>,
}

impl HintFace {
    /// For a field without a `Typeface`.
    pub fn plain(size: f32, multiline: bool) -> Self {
        let em = size / PLAIN_SIZE;
        Self {
            size,
            list: None,
            line: multiline.then_some((PLAIN_LINE * em, PLAIN_BASELINE * em)),
        }
    }

    /// Set what differs from the editor, whose first line is in `editor`.
    pub(super) unsafe fn apply(
        &self,
        layout: &IDWriteTextLayout,
        text: &[u16],
        editor: &IDWriteTextLayout,
        scale: f32,
    ) -> Result<()> {
        let range = DWRITE_TEXT_RANGE {
            startPosition: 0,
            length: text.len() as u32,
        };
        layout.SetFontSize(self.size * scale, range)?;
        if let Some(list) = &self.list {
            list.set(layout, range)?;
            list.share(layout, text, 0)?;
        }
        let (height, baseline) = match self.line {
            Some((height, baseline)) => (height * scale, baseline * scale),
            None => {
                let mut line = [DWRITE_LINE_METRICS::default()];
                editor.GetLineMetrics(Some(&mut line), &mut 0)?;
                (line[0].height, line[0].baseline)
            }
        };
        layout.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, height, baseline)
    }
}

impl Decoration {
    pub fn text_range(&self) -> DWRITE_TEXT_RANGE {
        DWRITE_TEXT_RANGE {
            startPosition: self.range.start as u32,
            length: self.range.len() as u32,
        }
    }

    /// The editor and the page must break lines with the same letters.
    pub fn apply_style(&self, factory: &IDWriteFactory, layout: &IDWriteTextLayout) -> Result<()> {
        let range = self.text_range();
        unsafe {
            #[cfg(feature = "decorations")]
            if let Some(style) = &self.source {
                if let Some(weight) = style.weight {
                    layout.SetFontWeight(DWRITE_FONT_WEIGHT(weight.clamp(1, 999).into()), range)?;
                }
                if style.normal {
                    layout.SetFontStyle(DWRITE_FONT_STYLE_NORMAL, range)?;
                }
                #[cfg(feature = "markdown")]
                if (1..=6).contains(&style.heading) {
                    let scale = exact_markdown::EDITOR_HEADING_SCALES[style.heading as usize - 1];
                    let base = IDWriteTextFormat::GetFontSize(layout);
                    layout.SetFontSize(base * scale as f32, range)?;
                }
                if style.monospace {
                    // A bundled face has a private collection without system fonts.
                    let mut system = None;
                    factory.GetSystemFontCollection(&mut system, false)?;
                    layout.SetFontCollection(system.as_ref(), range)?;
                    layout.SetFontFamilyName(windows_core::w!("Consolas"), range)?;
                }
                if style.underline {
                    layout.SetUnderline(true, range)?;
                }
            }
            if self.bold {
                layout.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range)?;
            }
            if self.strike {
                layout.SetStrikethrough(true, range)?;
            }
            if self.italic {
                layout.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, range)?;
            }
        }
        Ok(())
    }
}

/// A field's state while another field has the editor.
pub struct Parked {
    document: Document,
    history: Option<History>,
}

impl Parked {
    pub fn new(field: Field, text: &str) -> std::result::Result<Self, crate::Refused> {
        let mut document = Document::new(field, 0, text)?;
        document.select(document.units()..document.units())?;
        Ok(Self {
            document,
            history: None,
        })
    }
}

impl Store {
    #[cfg(feature = "decorations")]
    pub fn decorate(&self, text: &str, mut runs: Vec<crate::Decoration>) -> Result<bool> {
        if !self.multiline {
            for run in &mut runs {
                run.bold = false;
                run.italic = false;
                if let Some(style) = &mut run.source {
                    style.normal = false;
                    style.weight = None;
                }
            }
        }
        let changed = self
            .document
            .borrow_mut()
            .decorate(text, runs)
            .map_err(super::position)?;
        if changed {
            self.invalidate_layout();
            self.request_repaint()?;
        }
        Ok(changed)
    }

    pub fn typeface(&self) -> Option<Typeface> {
        self.typeface.borrow().clone()
    }

    pub fn set_typeface(&self, face: Option<Typeface>) -> Result<()> {
        if *self.typeface.borrow() != face {
            self.typeface.replace(face);
            self.request_repaint()?;
            self.invalidate_layout();
        }
        Ok(())
    }

    /// Where the painted field is scrolled to. None while a paint is due.
    pub fn top(&self) -> Result<Option<Top>> {
        let Some(view) = self.painted_layout() else {
            return Ok(None);
        };
        view.top().map(Some)
    }

    /// The painted caret x, y and height as fractions of the editor bounds.
    pub fn field_caret(&self) -> Result<Option<[f32; 3]>> {
        let (Some(view), Some((_, at))) = (self.painted_layout(), self.painted_selection()) else {
            return Ok(None);
        };
        let height = (view.bounds.bottom - view.bounds.top) as f32;
        let width = (view.bounds.right - view.bounds.left) as f32;
        Ok(view
            .caret(at)?
            .map(|(x, y, h)| [x / width, y / height, h / height]))
    }

    /// Whether the wheel can move the painted text. True while a paint is due.
    pub fn scrolls(&self, up: bool) -> bool {
        self.painted_layout().is_none_or(|view| view.scrolls(up))
    }

    /// Scroll to a row that `top` gave for the same text, wherever the caret is.
    pub fn scroll_to(&self, top: Top) -> Result<()> {
        let at = {
            let doc = self.document.borrow();
            let at = top.at.min(doc.units());
            doc.text.char_to_utf16_cu(doc.text.utf16_cu_to_char(at))
        };
        self.request_repaint()?;
        self.reveal.set(Reveal::Row(Top { at, ..top }));
        Ok(())
    }

    /// Take the text and its undo history. The store is empty afterwards.
    pub fn park(&self) -> Result<Parked> {
        self.begin_host_action()?;
        self.stop_group();
        let mut document = self.document.borrow_mut();
        let empty = Document::new(document.field, 0, "").map_err(super::position)?;
        let mut history = self.history.take();
        if let Some(history) = &mut history {
            history.saved = [None, None];
        }
        Ok(Parked {
            document: std::mem::replace(&mut *document, empty),
            history,
        })
    }

    pub fn resume(&self, parked: Parked) {
        #[cfg(feature = "markdown")]
        let parked =
            if self.document.borrow().markdown.is_some() && parked.document.markdown.is_none() {
                Parked {
                    document: parked.document.with_markdown(),
                    ..parked
                }
            } else {
                parked
            };
        self.document.replace(parked.document);
        self.history.replace(parked.history);
    }

    /// Show the app's text in place of the person's, with a new undo history.
    /// Drain the edits first. False means that a text service is still writing.
    pub fn rewrite(&self, text: &str, caret_at: usize) -> Result<bool> {
        if self.edit_target().is_none() || self.has_pending_edits() {
            return Ok(false);
        }
        self.finish_appends()?;
        let change = {
            let mut doc: RefMut<'_, Document> = self.document.borrow_mut();
            let units = doc.units();
            let limit = std::mem::replace(&mut doc.limit, i32::MAX as usize);
            let edit = doc.replace(0..units, text);
            doc.limit = limit;
            let edit = edit.map_err(super::position)?;
            doc.select(caret_at..caret_at).map_err(super::position)?;
            edit.map(|_| text_change(&(0..units), doc.units()))
        };
        if let Some(history) = self.history.borrow_mut().as_mut() {
            *history = History::default();
        }
        self.place_caret(caret());
        self.notify(change, true)?;
        self.request_repaint()?;
        Ok(true)
    }
}
