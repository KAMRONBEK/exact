//! Hit-test the same UTF-16 clusters and lines that DirectWrite painted.
use super::*;
use crate::Input;

struct Paragraph {
    node: (u32, u32),
    area: Rect,
    origin: (f32, f32),
    layout: IDWriteTextLayout,
    text: Vec<u16>,
}

impl Paragraph {
    fn hit(&self, x: i32, y: i32, grid: Grid) -> Result<u32> {
        let (sx, sy) = grid.scale();
        let mut trailing = Default::default();
        let mut inside = Default::default();
        let mut hit = DWRITE_HIT_TEST_METRICS::default();
        unsafe {
            self.layout.HitTestPoint(
                (x as f32 - self.origin.0) / sx,
                (y as f32 - self.origin.1) / sy,
                &mut trailing,
                &mut inside,
                &mut hit,
            )?;
        }
        Ok(hit.textPosition + if trailing.as_bool() { hit.length } else { 0 })
    }
}

#[derive(Default)]
pub(super) struct Selection {
    page: Vec<Paragraph>,
    covers: Vec<(usize, Rect)>,
    pub(super) contrast: Option<display::paint::Contrast>,
    active: Option<((u32, u32), Vec<u16>)>,
    start: u32,
    end: u32,
    dragging: bool,
}

impl Selection {
    pub(super) fn cover(&mut self, seen: Rect) {
        if !self.page.is_empty() && !seen.is_empty() {
            self.covers.push((self.page.len(), seen));
        }
    }

    pub(super) fn begin(&mut self, palette: Palette) {
        self.contrast = palette.contrast();
        self.covers.clear();
        if self.current().is_none() {
            self.active = None;
            self.dragging = false;
        }
        self.page.clear();
    }

    fn current(&self) -> Option<&Paragraph> {
        let (node, text) = self.active.as_ref()?;
        self.page
            .iter()
            .find(|p| p.node == *node && p.text == *text)
    }

    fn range(&self) -> DWRITE_TEXT_RANGE {
        DWRITE_TEXT_RANGE {
            startPosition: self.start.min(self.end),
            length: self.start.abs_diff(self.end),
        }
    }

    fn input<C: crate::Sources>(
        &mut self,
        host: &crate::Host<C>,
        input: Input,
        grid: Grid,
    ) -> Result<bool> {
        match input {
            Input::MouseDown(x, y, _) => {
                let old = self.active.take();
                self.dragging = false;
                let first = self
                    .covers
                    .iter()
                    .rev()
                    .find(|(_, area)| area.contains(x, y))
                    .map_or(0, |&(at, _)| at);
                if let Some(p) = self.page[first..]
                    .iter()
                    .rev()
                    .find(|p| p.area.contains(x, y))
                {
                    self.start = p.hit(x, y, grid)?;
                    self.end = self.start;
                    self.active = Some((p.node, p.text.clone()));
                    self.dragging = true;
                }
                Ok(old.is_some())
            }
            Input::MouseMove(x, y, ..) | Input::MouseUp(x, y, _) if self.dragging => {
                self.dragging = matches!(input, Input::MouseMove(..));
                let Some(p) = self.current() else {
                    return Ok(false);
                };
                let end = p.hit(x, y, grid)?;
                Ok(std::mem::replace(&mut self.end, end) != end)
            }
            Input::Stroke("c", held, false) if held.control && !held.alt && !held.shift => {
                if let Some(p) = self.current() {
                    let r = self.range();
                    if let Some(text) = p
                        .text
                        .get(r.startPosition as usize..(r.startPosition + r.length) as usize)
                        .filter(|t| !t.is_empty())
                    {
                        host.copy_selection(&String::from_utf16_lossy(text));
                    }
                }
                Ok(false)
            }
            // ReleaseCapture sends WM_CAPTURECHANGED after every completed drag.
            Input::Cancel if !self.dragging => Ok(false),
            Input::ClearSelection
            | Input::Cancel
            | Input::Lift(..)
            | Input::Stroke("Escape" | "Tab", ..) => {
                self.dragging = false;
                Ok(self.active.take().is_some())
            }
            _ => Ok(false),
        }
    }
}

impl Labels {
    pub(crate) fn select<C: crate::Sources>(
        &mut self,
        host: &crate::Host<C>,
        input: Input,
    ) -> std::result::Result<bool, String> {
        let Some(s) = &mut self.selection else {
            return Ok(false);
        };
        s.input(host, input, self.shown).map_err(|e| e.to_string())
    }

    pub(super) fn remember(
        &mut self,
        node: (u32, u32),
        area: Rect,
        origin: (f32, f32),
        layout: &IDWriteTextLayout,
        text: Vec<u16>,
    ) -> Option<DWRITE_TEXT_RANGE> {
        let s = self.selection.get_or_insert_with(Default::default);
        let selected = s
            .active
            .as_ref()
            .is_some_and(|(n, t)| *n == node && *t == text);
        s.page.push(Paragraph {
            node,
            area,
            origin,
            layout: layout.clone(),
            text,
        });
        (selected && s.start != s.end).then(|| s.range())
    }
}
