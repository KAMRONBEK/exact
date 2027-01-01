//! The lines of a text whose colour or place the app gives, and those of several boxes under one
//! run. DirectWrite says where each one is, and the presenter draws it.
use super::*;
use display::paint::{Around, LineLook, Underline};
use std::{cell::RefCell, ffi::c_void};
use windows_core::{implement, ComObject, IUnknown, Ref, BOOL};

/// A part of a line, in the units of its layout.
#[derive(Clone, Copy, Debug)]
pub(super) struct Rule {
    left: f32,
    right: f32,
    pub top: f32,
    thickness: f32,
    /// As opaque as the letters.
    ink: u32,
    /// Through the letters and not under them.
    pub over: bool,
}

/// Whether the presenter draws the underline of a run and the line through it.
pub(super) fn own(decoration: u8, look: Option<&LineLook>) -> [bool; 2] {
    let coloured =
        |i: usize| decoration >> i & 1 != 0 && look.is_some_and(|look| look.inks[i].is_some());
    let placed = look.is_some_and(|look| !look.underlines.is_empty());
    [placed || coloured(0), coloured(1)]
}

/// The left end, baseline, width, offset and thickness of each line under a range, or through it.
fn find(layout: &IDWriteTextLayout, range: DWRITE_TEXT_RANGE, over: bool) -> Result<Vec<[f32; 5]>> {
    let lines = ComObject::new(Lines {
        over,
        found: RefCell::default(),
    });
    unsafe {
        let mark = |on: bool| match over {
            true => layout.SetStrikethrough(on, range),
            false => layout.SetUnderline(on, range),
        };
        mark(true)?;
        // DirectWrite hands the effect of a range to the callbacks of its lines. Any effect
        // tells them from the lines of the other runs.
        layout.SetDrawingEffect(&lines.to_interface::<IUnknown>(), range)?;
        let drawn = layout.Draw(None, &lines.to_interface::<IDWriteTextRenderer>(), 0., 0.);
        layout.SetDrawingEffect(None, range)?;
        mark(false)?;
        drawn?;
    }
    Ok(lines.found.take())
}

/// The offset and the thickness that the font of a box gives the underline of the box.
fn place(measure: &Measurer, around: &Around) -> Result<Option<[f32; 2]>> {
    let facts = around.face;
    let style = Style {
        face: Face {
            size: if facts.size > 0. { facts.size } else { 16. },
            weight: if facts.weight > 0 { facts.weight } else { 400 },
            italic: false,
            family: facts.family,
            spacing: 0.,
            tabular: false,
            decoration: 0,
        },
        rtl: false,
        space: WhiteSpace::Pre,
        break_words: false,
        clamp: 0,
        balance: false,
        height: None,
    };
    let letter = style.single("x", Language::default());
    let (layout, _) = measure.layout(&letter, &style, (1., 1.))?;
    let range = DWRITE_TEXT_RANGE {
        startPosition: 0,
        length: 1,
    };
    let found = find(&layout, range, false)?;
    Ok(found
        .first()
        .map(|&[.., offset, thickness]| [offset, thickness]))
}

/// Measure the lines of `label` that DirectWrite is not to draw.
pub(super) fn rules(
    measure: &Measurer,
    layout: &IDWriteTextLayout,
    label: Label<'_>,
    runs: &Runs,
) -> Result<Vec<Rule>> {
    let mut out = Vec::new();
    for (run, Span { range, .. }) in runs.of(label) {
        let Some(look) = run.line_look.as_deref() else {
            continue;
        };
        if range.length == 0 {
            continue;
        }
        let [under, through] = own(run.decoration, Some(look));
        let font = |ink| Underline {
            ink,
            offset: None,
            around: None,
        };
        let coloured = [font(look.inks[0])];
        let underlines = match &look.underlines[..] {
            [] if under => &coloured[..],
            underlines => underlines,
        };
        let strike = [font(look.inks[1])];
        let strikes = if through { &strike[..] } else { &[] };
        for (lines, over) in [(underlines, false), (strikes, true)] {
            if lines.is_empty() {
                continue;
            }
            let found = find(layout, *range, over)?;
            for line in lines {
                let letters = line.around.map_or(Some(run.ink), |around| around.letters);
                let letters = letters.unwrap_or(label.ink);
                let ink = line.ink.map_or(letters, |own| own & !255 | letters & 255);
                let font = match &line.around {
                    Some(around) => place(measure, around)?,
                    None => None,
                };
                for &[x, baseline, width, offset, thickness] in &found {
                    let [offset, thickness] = font.unwrap_or([offset, thickness]);
                    out.push(Rule {
                        left: x,
                        right: x + width,
                        top: baseline + line.offset.unwrap_or(offset),
                        thickness,
                        ink,
                        over,
                    });
                }
            }
        }
    }
    Ok(out)
}

impl Rule {
    /// How far it reaches beyond the top, the right, the bottom and the left of a layout.
    pub fn reach(&self, width: f32, height: f32) -> [f32; 4] {
        // A line is at least a device pixel thick.
        let bottom = self.top + self.thickness.max(1.);
        [-self.top, self.right - width, bottom - height, -self.left]
    }

    /// Fill it in whole pixels of a target whose transform is the identity.
    pub fn draw(&self, target: &ID2D1RenderTarget, brush: &ID2D1SolidColorBrush, to: &Matrix3x2) {
        let across = |x: f32| (to.M31 + x * to.M11).round();
        let top = (to.M32 + self.top * to.M22).round();
        let rect = D2D_RECT_F {
            left: across(self.left),
            top,
            right: across(self.right),
            bottom: top + (self.thickness * to.M22).round().max(1.),
        };
        unsafe {
            brush.SetColor(&color(self.ink));
            target.FillRectangle(&rect, brush);
        }
    }
}

/// Collects the lines of one kind that have a drawing effect.
#[implement(IDWriteTextRenderer)]
struct Lines {
    /// The lines through the letters and not those under them.
    over: bool,
    /// The left end, baseline, width, offset and thickness of each.
    found: RefCell<Vec<[f32; 5]>>,
}

impl IDWritePixelSnapping_Impl for Lines_Impl {
    // The rules are snapped when they are drawn.
    fn IsPixelSnappingDisabled(&self, _: *const c_void) -> Result<BOOL> {
        Ok(true.into())
    }

    fn GetCurrentTransform(&self, _: *const c_void, matrix: *mut DWRITE_MATRIX) -> Result<()> {
        let identity = DWRITE_MATRIX {
            m11: 1.,
            m22: 1.,
            ..Default::default()
        };
        unsafe { matrix.write(identity) };
        Ok(())
    }

    fn GetPixelsPerDip(&self, _: *const c_void) -> Result<f32> {
        Ok(1.)
    }
}

impl IDWriteTextRenderer_Impl for Lines_Impl {
    fn DrawGlyphRun(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: DWRITE_MEASURING_MODE,
        _: *const DWRITE_GLYPH_RUN,
        _: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Ok(())
    }

    // DirectWrite supplies the left edge even for right-to-left text.
    fn DrawUnderline(
        &self,
        _: *const c_void,
        x: f32,
        y: f32,
        line: *const DWRITE_UNDERLINE,
        effect: Ref<IUnknown>,
    ) -> Result<()> {
        if let Some(l) = unsafe { line.as_ref() }.filter(|_| !self.over && effect.is_some()) {
            let found = [x, y, l.width, l.offset, l.thickness];
            self.found.borrow_mut().push(found);
        }
        Ok(())
    }

    fn DrawStrikethrough(
        &self,
        _: *const c_void,
        x: f32,
        y: f32,
        line: *const DWRITE_STRIKETHROUGH,
        effect: Ref<IUnknown>,
    ) -> Result<()> {
        if let Some(l) = unsafe { line.as_ref() }.filter(|_| self.over && effect.is_some()) {
            let found = [x, y, l.width, l.offset, l.thickness];
            self.found.borrow_mut().push(found);
        }
        Ok(())
    }

    fn DrawInlineObject(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: Ref<IDWriteInlineObject>,
        _: BOOL,
        _: BOOL,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Ok(())
    }
}
