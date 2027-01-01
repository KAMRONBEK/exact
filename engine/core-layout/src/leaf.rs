//! A text, field or native button as the solvers' measured leaf: the host is asked
//! through the session's text source, and each answer is kept until the leaf is replaced.
use super::{flush::ButtonChrome, DriverText};
use alloc::rc::Rc;
use alloc::{boxed::Box, format, string::String};
use core::cell::{Cell, RefCell};
use exact_core::{
    layout_seam::{
        collapses, font_size, form_control_size, native_button_size, FontSize, LayoutDriver,
        LayoutKind, MeasureFont, Measurement, OwnedTextRun, TextSource, BUTTON_SUBTITLES,
        SIZING_TITLES,
    },
    style_ir::{ComputedStyle, TypographyRows},
    CoreFault, SlotId,
};
use exact_layout::*;

#[cfg(exact_button_metrics)]
pub(super) mod button;
#[cfg(any(not(exact_core_product), exact_geometry_observers))]
mod cut;
#[cfg(exact_host_appkit)]
mod field;
#[cfg(exact_text_fit)]
pub(crate) mod fit;
#[cfg(exact_text_fit)]
pub use fit::with_text_fit;
#[cfg(not(exact_text_fit))]
pub use with_typography as with_text_fit;
mod reservation;
#[cfg(exact_button_metrics)]
pub(crate) use reservation::uncaptured;
pub(crate) use reservation::{auto_ratio, field_padding};
#[cfg(exact_select_control)]
mod select;
mod subtitle;
mod width_cache;
use width_cache::TypographicLeaf;

#[cfg(any(test, exact_button_metrics))]
pub(crate) fn has_custom_caption_style(style: &ComputedStyle) -> bool {
    use exact_core::style_ir::StylePropId as P;
    // FONT_VARIANT_CAPS lies outside the 64 properties tracked by written().
    if style.text.face.numeric & 6 != 0 {
        return true;
    }
    // Layout reads these only with UIKit's button metrics; a test asks without them.
    let written = if cfg!(exact_button_metrics) {
        ComputedStyle::authored
    } else {
        ComputedStyle::written
    };
    [
        P::FONT_SIZE,
        P::WEIGHT,
        P::LINE_HEIGHT,
        P::FONT_STYLE,
        P::FONT_VARIANT_NUMERIC,
        P::FONT_FAMILY,
        P::LETTER_SPACING,
        P::WHITE_SPACE,
        P::LINE_CLAMP,
        P::TEXT_ALIGN,
    ]
    .iter()
    .any(|&p| written(style, p))
}

#[test]
fn only_capitals_change_the_stock_caption_metrics() {
    let mut style = ComputedStyle::default();
    for (numeric, custom) in [(32, false), (2, true), (37, true)] {
        style.text.face.numeric = numeric;
        assert_eq!(has_custom_caption_style(&style), custom);
    }
}

/// What the leaves of a driver tell it beside their sizes.
#[derive(Default)]
pub(crate) struct Asked {
    /// The questions put to the host.
    pub host: Cell<u64>,
    /// The size in 1/64 px and the first line of a text that its last measurement shrank.
    /// The size is 0 if it shrank none.
    #[cfg(exact_text_fit)]
    pub shrunk: Cell<[i32; 2]>,
    /// The height of the settled box in 1/64 px, for the next measurement alone.
    #[cfg(exact_text_fit)]
    pub height: Cell<Option<i32>>,
}

pub(crate) struct CoreLeaf {
    kind: LayoutKind,
    text: DriverText,
    extras: Option<Box<reservation::LeafExtras>>,
    font: FontSize,
    measurer: Rc<RefCell<TextSource>>,
    asked: Rc<Asked>,
    at_width: Cell<Option<(i32, Measurement)>>,
    multiple_widths: Cell<bool>,
    // A natural size can be known before the first minimum-width question.
    intrinsic: Cell<Option<(Measurement, Option<i32>)>>,
    /// The first line's baseline from the content top as the host last measured it,
    /// which a control's own baseline (held inside its height) does not state.
    pub(crate) first_line: Cell<i32>,
}

// Round up to the 1/64 px grid so a fit-content width never forces an extra wrap.
#[inline]
fn round_unwrapped_width(width: &mut i32, points: Option<[f32; 3]>) {
    if let Some(p) = points.filter(|p| p[0] >= 0.) {
        if let Ok(unit) = LayoutUnit::from_f64(f64::from(p[0]), Rounding::Ceil) {
            *width = (*width).max(unit.raw());
        }
    }
}

impl CoreLeaf {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn with_natural(
        kind: LayoutKind,
        text: DriverText,
        reservation: Option<Rc<str>>,
        font: FontSize,
        natural: Option<(f32, f32)>,
        button_chrome: Option<ButtonChrome>,
        measurer: Rc<RefCell<TextSource>>,
        asked: Rc<Asked>,
    ) -> Self {
        let extras =
            (reservation.is_some() || natural.is_some() || button_chrome.is_some()).then(|| {
                Box::new(reservation::LeafExtras {
                    reservation,
                    natural,
                    button_chrome,
                    ..Default::default()
                })
            });
        Self {
            kind,
            text,
            extras,
            font,
            measurer,
            asked,
            at_width: Cell::new(None),
            multiple_widths: Cell::new(false),
            intrinsic: Cell::new(None),
            first_line: Cell::default(),
        }
    }

    fn unwrapped(
        &self,
        measurer: &TextSource,
        font: MeasureFont<'_>,
    ) -> Result<Measurement, LeafFailure> {
        match self.intrinsic.get() {
            Some((nat, _)) => Ok(nat),
            None => self.words(measurer, font),
        }
    }

    /// The displayed words on one line, without a reservation for other words.
    fn words(
        &self,
        measurer: &TextSource,
        font: MeasureFont<'_>,
    ) -> Result<Measurement, LeafFailure> {
        self.asked.host.set(self.asked.host.get() + 1);
        let (mut nat, pts) = font
            .runs
            .is_none()
            .then(|| self.text.measure(measurer, font, i32::MAX))
            .flatten()
            .map(|r| r.map(|m| (m, None)))
            .unwrap_or_else(|| measurer.unwrapped(&self.text, font, i32::MAX))
            .map_err(|_| LeafFailure::InvalidReply)?;
        round_unwrapped_width(&mut nat.width, pts);
        Ok(nat)
    }

    /// The unwrapped width, height and baseline of text, where they need no further question.
    fn unwrapped_text_with(
        &self,
        typography: Option<&TypographyRows>,
        runs: Option<&[OwnedTextRun]>,
    ) -> Result<Option<[LayoutUnit; 3]>, LeafFailure> {
        let measurer = self.measurer.borrow();
        if self.kind != LayoutKind::Text
            || self.extras.is_some()
            || measurer.uses_custom_measurer()
            || !measurer.point_geometry()
        {
            return Ok(None);
        }
        let font = MeasureFont {
            size: self.font,
            typography,
            runs,
        };
        let m = checked(self.unwrapped(&measurer, font)?)?;
        if self.intrinsic.get().is_none() {
            self.intrinsic.set(Some((m, None)));
        }
        self.first_line.set(m.baseline);
        Ok(Some(
            [m.width, m.height, m.baseline].map(LayoutUnit::from_raw),
        ))
    }

    fn text_offer_with(
        &self,
        width: Option<LayoutUnit>,
        typography: Option<&TypographyRows>,
        runs: Option<&[OwnedTextRun]>,
    ) -> Result<Option<[LayoutUnit; 3]>, LeafFailure> {
        if self.kind != LayoutKind::Text
            || self.multiple_widths.get()
            || self.intrinsic.get().is_some()
            || self.extras.is_some()
            || !self.natural_block_is_final()
        {
            return Ok(None);
        }
        // At a known width only the natural height and unclamped baseline can
        // vary with the label. They determine the answer at every block cap.
        if let Some(w) = width {
            self.measure_with([Some(w), None], typography, runs)?;
        }
        Ok(self
            .at_width
            .get()
            // The box does not tell how far a wider line reaches.
            .filter(|(w, m)| m.width <= w.saturating_add(1))
            .map(|(w, m)| [w, m.height, m.baseline].map(LayoutUnit::from_raw)))
    }

    /// A props edit replaces the leaf. Reuse a fit only for the same offer on this leaf.
    #[cfg(exact_native_measure)]
    fn native_fit(&self, width: Option<LayoutUnit>) -> Option<Measurement> {
        let width = width.filter(|w| w.raw() > 0)?;
        if let Some((_, fit)) = self.at_width.get().filter(|(w, _)| *w == width.raw()) {
            // A declined offer has no positive width. Keep using the reported size.
            return (fit.width > 0).then_some(fit);
        }
        let source = self.measurer.borrow();
        let measure = source.native_measure.as_ref()?;
        let tag = self.reservation()?;
        self.asked.host.set(self.asked.host.get() + 1);
        let points = width.to_f64() as f32;
        let fit = match measure.destination.borrow().as_deref() {
            Some(host) => host.measure(self.extras.as_ref()?.native_slot?, tag, &self.text, points),
            None => (measure.fit)(tag, &self.text, points),
        };
        let Some((height, baseline)) = fit else {
            self.at_width
                .set(Some((width.raw(), Measurement::default())));
            return None;
        };
        let units = |p: f32| {
            LayoutUnit::from_f64(f64::from(p), Rounding::NearestAway)
                .ok()
                .map(LayoutUnit::raw)
        };
        let fit = Measurement {
            width: width.raw(),
            height: units(height)?,
            baseline: baseline
                .and_then(units)
                .unwrap_or(exact_core::layout_seam::BASELINE_NOT_KNOWN),
        };
        self.at_width.set(Some((fit.width, fit)));
        Some(fit)
    }

    fn measure_with(
        &self,
        known: [Option<LayoutUnit>; 2],
        typography: Option<&TypographyRows>,
        runs: Option<&[OwnedTextRun]>,
    ) -> Result<LeafMetrics, LeafFailure> {
        let size = self.font;
        #[cfg(all(
            exact_native,
            any(not(exact_core_product), all(exact_hint_size, exact_field_sizing))
        ))]
        let size = self
            .extras
            .as_ref()
            .and_then(|e| e.hint)
            .map_or(size, |(points, start)| {
                size.resized(i32::from(points) * 64, start)
            });
        let font = MeasureFont {
            size,
            typography,
            runs,
        };
        let u = LayoutUnit::from_raw;
        // Offers constrain the returned size. Contributions still describe the natural box.
        let constrained = |w, h| {
            let mut m = LeafMetrics::fixed([w, h]);
            m.size = [known[0].unwrap_or(w), known[1].unwrap_or(h)];
            m
        };
        let with_baseline = |w, h, baseline: LayoutUnit| {
            let mut m = constrained(w, h);
            m.baseline = Some(if self.baseline_stays_in_box() {
                baseline.min(m.size[1])
            } else {
                baseline
            });
            m
        };
        let control = |w, h| with_baseline(u(w), u(h), u(h));
        let units = |p: f32| {
            LayoutUnit::saturating_from_f64(f64::from(p), Rounding::NearestAway)
                .map_err(|_| LeafFailure::InvalidReply)
        };
        match self.kind {
            LayoutKind::Button => {
                let [def_w, def_h] = native_button_size();
                // A symbol caption has no independent box. The platform measures
                // the whole face, including spacing between the symbol and title.
                let points = |p: f32| {
                    LayoutUnit::from_f64(f64::from(p), Rounding::Ceil).map_or(0, |u| u.raw())
                };
                let (face_w, face_h) = self
                    .natural()
                    .map(|(w, h)| (points(w), points(h)))
                    .unwrap_or_default();
                let (mut w, mut h) = if face_w > 0 || face_h > 0 {
                    (face_w, face_h)
                } else {
                    (def_w, def_h)
                };
                if let Some(chrome) = self.button_chrome() {
                    let mut label = self.text.trim();
                    if SIZING_TITLES && label.is_empty() {
                        label = self.sizing_titles().next().unwrap_or("");
                    }
                    if !label.is_empty() {
                        let measurer = self.measurer.borrow();
                        // The size of the title and the distances around it.
                        let sized = |room: Option<i32>| {
                            let (measured, pts) =
                                Self::title_text(&measurer, label, font, room).ok()?;
                            let mut text_w = measured.width.max(0);
                            let mut text_h = measured.height.max(0);
                            if let Some([exact_w, exact_h, _]) = pts {
                                text_w = text_w.max(points(exact_w));
                                text_h = text_h.max(points(exact_h));
                            }
                            if SIZING_TITLES {
                                let size = [&mut text_w, &mut text_h];
                                self.fit_sizing_titles(&measurer, font, room, size);
                            }
                            let mut chrome_size = chrome.dimensions(def_h);
                            if BUTTON_SUBTITLES {
                                let size = [&mut text_w, &mut text_h];
                                self.add_subtitle(&measurer, room, size, &mut chrome_size);
                            }
                            Some((text_w, text_h, chrome_size, pts.is_some()))
                        };
                        if let Some((mut text_w, text_h, chrome_size, exact)) = sized(None) {
                            // Native titles round outward. A fractional button can round
                            // inward on the pixel grid and wrap even a single short word.
                            let [chrome_x, chrome_y, floor] = chrome_size;
                            let exact_w = text_w;
                            if chrome.standard && exact {
                                text_w = text_w.saturating_add(63) / 64 * 64;
                            }
                            let sym = chrome.symbol_extent;
                            let gap = if sym > 0 { chrome.gap } else { 0 };
                            let beside_symbol = sym.saturating_add(gap);
                            let with_symbol = |text_h: i32| {
                                if chrome.column {
                                    text_h.saturating_add(beside_symbol)
                                } else {
                                    text_h.max(sym)
                                }
                            };
                            let (content_w, content_h) = if face_w > 0 || face_h > 0 {
                                (text_w, text_h)
                            } else if chrome.column {
                                (text_w.max(sym), with_symbol(text_h))
                            } else {
                                (text_w.saturating_add(beside_symbol), with_symbol(text_h))
                            };
                            let min_h = if face_h > 0 { face_h } else { floor };
                            w = content_w.saturating_add(chrome_x).max(face_w);
                            h = content_h.saturating_add(chrome_y).max(min_h);
                            let beside = if !chrome.column && w == face_w {
                                // The host's face holds the title without the rounding above.
                                w - exact_w
                            } else {
                                let own = if chrome.column { chrome_x } else { w - text_w };
                                // The box has already taken the side that the author padded.
                                own - if chrome.one_side { chrome_x / 2 } else { 0 }
                            };
                            let room = known[0].filter(|offer| chrome.wraps && offer.raw() < w);
                            let room = room.map(|offer| offer.raw() - beside);
                            // UIKit measures one line where nothing is left for the title.
                            if let Some(room) = room.filter(|&room| room > 0) {
                                let lines = sized(Some(room)).map_or(text_h, |size| size.1);
                                if lines > text_h {
                                    // The host's face tells its own distance above and below.
                                    let around = chrome_y.max(face_h - with_symbol(text_h));
                                    h = with_symbol(lines).saturating_add(around).max(min_h);
                                }
                            }
                        }
                    } else if face_w == 0 && face_h == 0 && chrome.symbol_extent > 0 {
                        let [chrome_x, chrome_y, floor] = chrome.dimensions(def_h);
                        let sym = chrome.symbol_extent;
                        w = sym.saturating_add(chrome_x);
                        h = sym.saturating_add(chrome_y).max(floor);
                    }
                }
                let mut m = control(w, h);
                m.contributions[0].min_content = u(w.min(def_w));
                return Ok(m);
            }
            k if k.is_form_control() => {
                let [w, h] = form_control_size(k).unwrap_or([0, 0]);
                // Material 3 gives the switch track 52 by 32 dp and the checkbox 18 dp
                // (m3.material.io/components/switch/specs, m3.material.io/components/checkbox/specs).
                #[cfg(exact_android_toggles)]
                let [w, h] = match k {
                    LayoutKind::Switch => [52 * 64, 32 * 64],
                    LayoutKind::Checkbox => [18 * 64; 2],
                    _ => [w, h],
                };
                // The handle is 44 dp high (m3.material.io/components/sliders/specs), in a touch target of 48.
                #[cfg(exact_android_slider)]
                let h = if k == LayoutKind::Range { 48 * 64 } else { h };
                // The sizes of a regular `NSButton` checkbox, `NSStepper` and `NSColorWell`.
                #[cfg(exact_host_appkit)]
                let [w, h] = match k {
                    LayoutKind::Checkbox => [16 * 64; 2],
                    LayoutKind::Stepper => [20 * 64, 24 * 64],
                    LayoutKind::Color => [48 * 64, 24 * 64],
                    _ => [w, h],
                };
                #[cfg(exact_switch_control)]
                let [w, h] = match self.measurer.borrow().switch_size {
                    size if k == LayoutKind::Switch && size != [0; 2] => size,
                    _ => [w, h],
                };
                #[cfg(not(exact_core_product))]
                let h = match k {
                    LayoutKind::Range => self.measurer.borrow().slider_height().unwrap_or(h),
                    _ => h,
                };
                #[cfg(exact_host_appkit)]
                let [w, h] = match k {
                    LayoutKind::Checkbox | LayoutKind::Switch => self
                        .extras
                        .as_ref()
                        .and_then(|e| e.control_fit)
                        .unwrap_or([w, h]),
                    _ => [w, h],
                };
                #[cfg(exact_select_control)]
                let [w, h] = self.select_size([w, h], font)?;
                let mut m = control(w, h);
                m.compresses =
                    matches!(k, LayoutKind::Range | LayoutKind::Select | LayoutKind::File);
                return Ok(m);
            }
            // The indicator is 20 points square. The bar is 10em wide and 1em tall.
            LayoutKind::Progress => return Ok(control(20 * 64, 20 * 64)),
            LayoutKind::ProgressBar => {
                let h = self.font.units.max(0);
                return Ok(control(h.saturating_mul(10), h));
            }
            LayoutKind::Svg | LayoutKind::Video | LayoutKind::WebView | LayoutKind::NativeView => {
                let native = self.kind == LayoutKind::NativeView;
                #[cfg(exact_native_measure)]
                if native {
                    if let Some(fit) = self.native_fit(known[0]) {
                        let mut m = constrained(u(fit.width), u(fit.height));
                        m.contributions[0].min_content = LayoutUnit::ZERO;
                        m.baseline = (fit.baseline >= 0).then(|| u(fit.baseline).min(m.size[1]));
                        return Ok(m);
                    }
                }
                // An `svg`'s `viewBox` gives it a ratio and no size.
                let natural = self.natural().filter(|_| self.kind != LayoutKind::Svg);
                let (w, h) = natural.unwrap_or(if native { (0., 0.) } else { (300., 150.) });
                let mut m = constrained(units(w)?, units(h)?);
                m.has_natural_size = natural.is_some();
                if native {
                    m.contributions[0].min_content = LayoutUnit::ZERO;
                    let reported = self.extras.as_ref().and_then(|e| e.native_baseline);
                    m.baseline = reported.map(|b| b.min(m.size[1]));
                }
                m.ratio = self.ratio();
                return Ok(m);
            }
            LayoutKind::Image => {
                let (natural, ratio) = (self.natural(), self.ratio());
                if natural.is_none() && ratio.is_none() {
                    let mut m = constrained(LayoutUnit::ZERO, LayoutUnit::ZERO);
                    m.has_natural_size = false;
                    return Ok(m);
                }
                let (w, h) = natural.unwrap_or_default();
                let mut m = LeafMetrics::fixed([units(w)?, units(h)?]);
                m.ratio = ratio;
                return m.measure(known);
            }
            LayoutKind::AbsentText if runs.is_none() => {
                let measurer = self.measurer.borrow();
                if measurer.point_geometry() {
                    let mut m = constrained(LayoutUnit::ZERO, LayoutUnit::ZERO);
                    m.baseline = Some(LayoutUnit::ZERO);
                    return Ok(m);
                }
            }
            LayoutKind::Field | LayoutKind::TextArea => {
                // The platform measures the sample unwrapped at every offer.
                // A grid or custom measurer can wrap it at the offered width.
                let measurer = self.measurer.borrow();
                let width = known[0]
                    .filter(|_| measurer.uses_default_grid() || measurer.uses_custom_measurer());
                let multiline = self.kind == LayoutKind::TextArea;
                let w = width.map_or(i32::MAX, LayoutUnit::raw);
                let kept = match width {
                    None => self.intrinsic.get().map(|(m, _)| m),
                    Some(_) => self
                        .at_width
                        .get()
                        .filter(|(at, _)| *at == w)
                        .map(|(_, m)| m),
                };
                let nat = if let Some(m) = kept {
                    m
                } else {
                    let ask = |multiline, font| {
                        self.asked.host.set(self.asked.host.get() + 1);
                        let (m, ..) = measurer
                            .field_receipt(multiline, font, w)
                            .map_err(|_| LeafFailure::InvalidReply)?;
                        checked(m)
                    };
                    let m = ask(multiline, font)?;
                    #[cfg(exact_host_appkit)]
                    let m = self.field_in_border(m, font, ask)?;
                    match width {
                        None => self.intrinsic.set(Some((m, None))),
                        Some(_) => self.at_width.set(Some((w, m))),
                    }
                    m
                };
                #[cfg(exact_host_appkit)]
                let nat_h = nat.height;
                #[cfg(not(exact_host_appkit))]
                let nat_h = self.rows().map_or(nat.height, |rows| {
                    ((f64::from(nat.height) * f64::from(rows) / 2.0) + 0.5) as i32
                });
                self.first_line.set(nat.baseline);
                let mut m = with_baseline(u(nat.width), u(nat_h), u(nat.baseline));
                m.compresses = true;
                return Ok(m);
            }
            _ => {}
        }

        let text_line = |width| u(if self.text_can_overflow() { width } else { 0 });

        // Plain Text (or hostless AbsentText): fast path when inline width is already known.
        if let Some(w) = known[0] {
            let m = if let Some(cached) = self.cached_at_width(w, typography, runs.is_none()) {
                cached
            } else {
                self.asked.host.set(self.asked.host.get() + 1);
                let measurer = self.measurer.borrow();
                let m = text_at_width(&self.text, &measurer, font, w.raw(), || {
                    self.reservation_bounds(&measurer, font)
                })?;
                if self.at_width.replace(Some((w.raw(), m))).is_some() {
                    self.multiple_widths.set(true);
                }
                m
            };
            self.first_line.set(m.baseline);
            let mut out = with_baseline(w, u(m.height), u(m.baseline));
            out.widest_line = text_line(m.width);
            return Ok(out);
        }

        let (nat, min_w) = if let Some((nat, Some(min))) = self.intrinsic.get() {
            (nat, min)
        } else {
            let measurer = self.measurer.borrow();
            let mut nat = self.unwrapped(&measurer, font)?;
            let mut min = if runs.is_none() && self.never_wraps(&measurer, typography) {
                nat
            } else {
                self.asked.host.set(self.asked.host.get() + 1);
                runs.is_none()
                    .then(|| self.text.measure(&measurer, font, 0))
                    .flatten()
                    .unwrap_or_else(|| measurer.min_content(&self.text, font))
                    .map_err(|_| LeafFailure::InvalidReply)?
            };
            if let Some((res_w, res_h)) = self.reservation_bounds(&measurer, font)? {
                nat.width = nat.width.max(res_w);
                nat.height = nat.height.max(res_h);
                min.width = min.width.max(res_w);
                min.height = min.height.max(res_h);
            }
            checked(nat)?;
            if min.width < 0 || min.height < 0 {
                return Err(LeafFailure::InvalidReply);
            }
            let min_w = min.width.min(nat.width);
            self.intrinsic.set(Some((nat, Some(min_w))));
            (nat, min_w)
        };
        self.first_line.set(nat.baseline);
        let mut out = with_baseline(u(nat.width), u(nat.height), u(nat.baseline));
        out.contributions[0].min_content = u(min_w);
        out.widest_line = text_line(nat.width);
        Ok(out)
    }
}

/// Ask the host for the lines that fit while keeping the offered width for the box.
pub(super) fn text_at_width(
    text: &DriverText,
    measurer: &TextSource,
    font: MeasureFont<'_>,
    width: i32,
    reservation: impl FnOnce() -> Result<Option<(i32, i32)>, LeafFailure>,
) -> Result<Measurement, LeafFailure> {
    let offer = exact_scene::text::line_offer(width);
    let mut m = if font.runs.is_none() {
        text.measure(measurer, font, offer)
            .unwrap_or_else(|| measurer.receipt(text, font, offer).map(|r| r.0))
    } else {
        measurer.receipt(text, font, offer).map(|r| r.0)
    }
    .map_err(|_| LeafFailure::InvalidReply)?;
    if let Some((_, height)) = reservation()? {
        m.height = m.height.max(height);
    }
    checked(m)
}

/// Refuse a host's reply with a negative side or a baseline outside the text.
fn checked(m: Measurement) -> Result<Measurement, LeafFailure> {
    let valid = m.width >= 0 && m.baseline >= 0 && m.baseline <= m.height;
    valid.then_some(m).ok_or(LeafFailure::InvalidReply)
}

impl MeasureLeaf for CoreLeaf {
    fn unwrapped_text(&self) -> Result<Option<[LayoutUnit; 3]>, LeafFailure> {
        self.unwrapped_text_with(None, None)
    }

    fn text_offer(
        &self,
        width: Option<LayoutUnit>,
    ) -> Result<Option<[LayoutUnit; 3]>, LeafFailure> {
        self.text_offer_with(width, None, None)
    }

    fn text_can_overflow(&self) -> bool {
        matches!(self.kind, LayoutKind::Text | LayoutKind::AbsentText)
    }

    fn is_one_line_wherever_it_fits(&self) -> bool {
        self.line_holds(None)
    }

    fn first_line(&self) -> i32 {
        self.first_line.get()
    }

    fn natural_block_is_final(&self) -> bool {
        use LayoutKind::{Image, NativeView, Svg, Video, WebView};
        !matches!(self.kind, Image | Svg | WebView | Video | NativeView)
            && !self.measurer.borrow().uses_custom_measurer()
    }

    fn baseline_stays_in_box(&self) -> bool {
        !matches!(self.kind, LayoutKind::Text | LayoutKind::AbsentText)
    }

    fn width_invariant_from(&self) -> Option<LayoutUnit> {
        self.width_invariant_floor(None)
    }

    fn reused_at(&self, w: LayoutUnit) {
        if self.at_width.get().is_some_and(|(at, _)| at != w.raw()) {
            self.multiple_widths.set(true);
        }
    }

    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        self.measure_with(known, None, None)
    }
}

impl super::NodeMeta {
    pub(crate) fn owns_caption(&self) -> bool {
        self.kind == LayoutKind::Button || (cfg!(exact_select_control) && self.kind.is_select())
    }

    pub(super) fn leaf_key(&self) -> Result<Option<NodeKey>, CoreFault> {
        if self.is_caption {
            return Ok(None);
        }
        self.key.map(Some).ok_or(CoreFault::StaleSlot)
    }
}

impl super::CoreLayoutDriver {
    #[cfg(any(
        exact_text_fit,
        not(exact_core_product),
        exact_geometry_observers,
        exact_view_that_fits
    ))]
    pub(crate) fn content_room(&self, key: NodeKey) -> Option<[LayoutUnit; 2]> {
        let fragment = self.job.accepted_fragment(key)?;
        Some(self.job.arena().with(fragment, |f| {
            let (p, b) = (&f.padding, &f.border);
            [
                f.size.width - p.left - p.right - b.left - b.right,
                f.size.height - p.top - p.bottom - b.top - b.bottom,
            ]
            .map(|side| side.max(LayoutUnit::ZERO))
        }))
    }

    #[cfg(any(not(exact_core_product), exact_geometry_observers))]
    pub(crate) fn first_line_in_box(&self, id: SlotId) -> Option<i32> {
        use exact_core::layout_seam::BASELINE_NOT_KNOWN;
        let meta = self.nodes.find(&super::slot_key(id))?;
        let key = meta.key.filter(|_| meta.participates)?;
        let ask = |leaf: &dyn MeasureLeaf| {
            let width = self.content_room(key)?[0];
            leaf.measure([Some(width), None]).ok()?;
            Some(leaf.first_line())
        };
        let leaf = self.job.tree().measured_leaf(key)?;
        let line = if meta.leaf_stale {
            // The solver keeps the leaf of other words, whose box is the same.
            ask(&*self.make_leaf(id, meta.kind, &meta.style, &meta.text, meta.markdown))?
        } else if meta.first_baseline == BASELINE_NOT_KNOWN {
            ask(&**leaf)?
        } else {
            meta.first_baseline
        };
        let fragment = self.job.accepted_fragment(key)?;
        let top = |f: &Fragment| f.padding.top + f.border.top;
        Some(line + self.job.arena().with(fragment, top).raw())
    }

    pub(crate) fn keeps_line_lengths(&self, kind: LayoutKind, style: &ComputedStyle) -> bool {
        !self.is_tier2_text(kind, style)
            && matches!(kind, LayoutKind::Text | LayoutKind::AbsentText)
            && self.measurer.borrow().uses_default_grid()
    }

    pub(crate) fn is_measured_leaf(kind: LayoutKind) -> bool {
        use LayoutKind::{Button, Image, NativeView, Progress, ProgressBar, Svg, Video, WebView};
        kind.is_text()
            || kind.is_form_control()
            || matches!(
                kind,
                Button | Progress | ProgressBar | Image | Svg | WebView | Video | NativeView
            )
    }

    /// The runs of a paragraph that a host measures.
    fn measured_runs(&self, id: SlotId) -> Option<Rc<[OwnedTextRun]>> {
        let runs = self.text_runs.get(&id)?;
        if !runs.iter().any(|run| run.textless) {
            return Some(runs.clone());
        }
        let kept: Rc<[_]> = runs.iter().filter(|run| !run.textless).cloned().collect();
        (!kept.is_empty()).then_some(kept)
    }

    /// What measures a box, if it has anything to measure. A text without words is an empty box:
    /// it has no line, and margins collapse through it (CSS 2.2 §8.3.1).
    pub(crate) fn leaf_of(
        &self,
        id: SlotId,
        kind: LayoutKind,
        style: &ComputedStyle,
        text: &DriverText,
        markdown: bool,
    ) -> Option<Rc<dyn MeasureLeaf>> {
        let empty = matches!(kind, LayoutKind::Text | LayoutKind::AbsentText)
            && match self.measured_runs(id) {
                // Padding or a border beside a run keeps its line (CSS 2.2 §9.4.2).
                Some(runs) => {
                    (runs.iter()).all(|r| r.room == [0.; 2] && collapses(&r.text, r.whitespace))
                }
                None => {
                    text.trim_ascii().is_empty() && collapses(text, style.typography().whitespace)
                }
            };
        (!empty).then(|| self.make_leaf(id, kind, style, text, markdown))
    }

    pub(crate) fn make_leaf(
        &self,
        id: SlotId,
        kind: LayoutKind,
        style: &ComputedStyle,
        text: &DriverText,
        markdown: bool,
    ) -> Rc<dyn MeasureLeaf> {
        // Keep the source measurement for a later auto axis, but give a fully
        // sized image the same flex minimum it had before the decode.
        let natural = self.intrinsic.get(&id).copied().filter(|_| {
            !exact_core::style_ir::ANDROID_IMAGE_SIZES
                || kind != LayoutKind::Image
                || style.needs_image_size()
        });
        #[cfg(exact_native_slots)]
        let natural = natural.or_else(|| {
            let height = self.observations.as_ref()?.slot_heights.get(&id)?;
            Some((0., height.raw() as f32 / 64.))
        });
        #[cfg(exact_date_metrics)]
        if kind == LayoutKind::Date {
            if let Some(metrics) = self.measurer.borrow().buttons() {
                // Button styles start at one. Style zero carries a language prefix and the ISO day.
                let bytes = style.typography().language.bytes();
                let tag = core::str::from_utf8(&bytes)
                    .unwrap_or_default()
                    .trim_end_matches('\0');
                return Rc::new(button::ButtonLeaf::new(
                    [0, tag.len() as u32 | (u32::from(style.text_limit()) << 8)],
                    metrics.clone(),
                    format!("{tag}{}", &**text),
                    None,
                    None,
                ));
            }
        }
        let reserved = self.reservations.get(&id);
        let reservation = reserved.map(|r| r.text.clone());
        #[cfg(all(
            exact_native,
            any(not(exact_core_product), all(exact_hint_size, exact_field_sizing))
        ))]
        let mut hint_size = None;
        #[cfg(exact_select_control)]
        let reservation = self.option_labels(id, kind).or(reservation);
        #[cfg(all(exact_button_metrics, exact_select_control))]
        let popup = kind == LayoutKind::Select && !style.text.font();
        let kind = kind.control_kind();
        #[cfg(all(exact_button_metrics, exact_checkbox_control))]
        if kind == LayoutKind::Checkbox {
            use exact_core::layout_seam::{measured_button_size, CHECKBOX_FACE};
            if let Some(metrics) = self.measurer.borrow().buttons() {
                if let Ok(leaf) = button::ButtonLeaf::try_new(
                    [
                        0,
                        measured_button_size(CHECKBOX_FACE, style.text_limit() as u8),
                    ],
                    metrics.clone(),
                    String::new(),
                    None,
                    None,
                ) {
                    return Rc::new(leaf);
                }
            }
        }
        let label = matches!(kind, LayoutKind::Text | LayoutKind::AbsentText);
        let transform = style.text_transform();
        // The Markdown reader transforms the words it shows, never the source.
        let text = if label && transform != 0 && !markdown {
            DriverText::from_owned(
                exact_core::style_ir::apply_text_transform(text, transform).into_owned(),
            )
        } else {
            text.clone()
        };
        let mut font = font_size(kind, style);
        if markdown {
            font = font.with_markdown(transform);
        }
        // Android reports no size for a symbol, whose natural size is one em square.
        let natural = natural.or_else(|| {
            let em = font.units as f32 / 64.0;
            (exact_core::style_ir::ANDROID_IMAGE_SIZES
                && kind == LayoutKind::Image
                && style.needs_image_size()
                && text.starts_with("symbol:"))
            .then_some((em, em))
        });
        let (measured_kind, text, reservation) =
            if matches!(kind, LayoutKind::Field | LayoutKind::TextArea)
                && style.content_sized_field()
            {
                // HTML drops the line breaks of an `input`'s value.
                let breaks = |c| matches!(c, '\n' | '\r');
                let text = if kind == LayoutKind::Field && text.contains(breaks) {
                    DriverText::from_owned(text.replace(breaks, ""))
                } else {
                    text
                };
                let value = if text.is_empty() {
                    reservation.as_deref().unwrap_or("")
                } else {
                    &text
                };
                #[cfg(all(
                    exact_native,
                    any(not(exact_core_product), all(exact_hint_size, exact_field_sizing))
                ))]
                if let Some(size) = reserved.and_then(|r| r.hint_size) {
                    // A vertical input wraps both its hint and its value in a multiline editor.
                    if kind == LayoutKind::Field {
                        font = font_size(LayoutKind::TextArea, style);
                    }
                    if text.is_empty() && !value.is_empty() {
                        hint_size = Some(size);
                    }
                }
                // Keep a caret line in an empty editor and after a final hard break.
                let measured = if value.is_empty() || value.ends_with('\n') {
                    DriverText::from_owned(format!("{value}\u{200b}"))
                } else if text.is_empty() {
                    DriverText::from_owned(value.into())
                } else {
                    text
                };
                (LayoutKind::Text, measured, None)
            } else {
                (kind, text, reservation)
            };
        let measurer = &self.measurer;
        #[cfg(exact_text_fit)]
        let measurer = style
            .text_fit()
            // The platform draws the text of a field.
            .filter(|_| label)
            .and(self.inline.as_ref())
            .and_then(|inline| inline.fits_by.as_ref())
            .unwrap_or(measurer);
        let mut leaf = CoreLeaf::with_natural(
            measured_kind,
            text,
            reservation,
            font,
            natural,
            None,
            measurer.clone(),
            self.asked.clone(),
        );
        #[cfg(all(exact_button_metrics, exact_select_control))]
        if popup {
            leaf.fit_popup(style);
        }
        #[cfg(all(
            exact_native,
            any(not(exact_core_product), all(exact_hint_size, exact_field_sizing))
        ))]
        if let Some(points) = hint_size {
            leaf.extras.get_or_insert_with(Default::default).hint =
                Some((points, style.text.start));
        }
        leaf.set_authored_ratio(style);
        #[cfg(exact_host_appkit)]
        leaf.set_control_metrics(style);
        if cfg!(any(not(exact_core_product), exact_native)) && kind == LayoutKind::NativeView {
            if let Some(extras) = &mut leaf.extras {
                let meta = self.nodes.find(&super::slot_key(id));
                #[cfg(exact_native_measure)]
                {
                    extras.native_slot = Some(id);
                }
                extras.native_baseline = meta.and_then(|meta| meta.native_baseline);
            }
        }
        if let Some(runs) = self.measured_runs(id).filter(|_| label) {
            let typography = self.typography.and_then(|_| style.measurement_typography());
            #[cfg(exact_text_fit)]
            let leaf = match fit::shrinking(leaf, typography, Some(runs.clone()), style) {
                Ok(shrinking) => return shrinking,
                Err(leaf) => leaf,
            };
            Rc::new(TypographicLeaf {
                base: leaf,
                typography,
                runs: Some(runs.clone()),
            })
        } else {
            match self.typography {
                Some(attach) => attach(leaf, style),
                None => Rc::new(leaf),
            }
        }
    }

    pub(crate) fn refresh_text_leaves<const ALL: bool>(&mut self) {
        let leaves: alloc::vec::Vec<_> = self
            .nodes
            .iter()
            .filter_map(|(_, meta)| {
                let key = meta.key?;
                let kind = meta.kind;
                let native = cfg!(exact_native_measure) && kind == LayoutKind::NativeView;
                // Replacing the button metrics does not invalidate a native view's offer.
                if !ALL
                    && kind != LayoutKind::Button
                    && !(cfg!(exact_date_metrics) && kind == LayoutKind::Date)
                    && !(cfg!(exact_checkbox_control) && kind == LayoutKind::Checkbox)
                    && !(cfg!(exact_select_control) && kind.is_select())
                {
                    return None;
                }
                if meta.is_caption
                    || !self.uses_measured_leaf(kind, &meta.style)
                    || !(native
                        || kind.is_text()
                        || kind.is_form_control()
                        || kind == LayoutKind::Button)
                {
                    return None;
                }
                Some((*self.key_to_slot.find(&key)?, key, kind))
            })
            .collect();
        for (id, key, kind) in leaves {
            if kind == LayoutKind::Button && self.native_button_sizing {
                self.mark_button_dirty(id);
            } else {
                self.refresh_leaf(id, key);
            }
        }
    }

    pub(crate) fn refresh_leaf(&mut self, id: SlotId, key: NodeKey) {
        self.save_meta(id);
        let meta = self.nodes.find(&super::slot_key(id)).unwrap();
        let leaf = self.leaf_of(id, meta.kind, &meta.style, &meta.text, meta.markdown);
        self.job.txn_set_leaf(key, leaf);
        let meta = self.nodes.find_mut(&super::slot_key(id)).unwrap();
        meta.leaf_stale = false;
        self.releafed.push(id);
    }

    pub(crate) fn clear_text_runs(&mut self, id: SlotId) {
        if let Some(old) = self.text_runs.remove(&id) {
            if self.txn_active {
                self.undo.push(super::DriverUndo::TextRuns(id, Some(old)));
            }
        }
    }

    pub(crate) fn set_slot_text_runs(
        &mut self,
        id: SlotId,
        runs: Option<alloc::boxed::Box<[OwnedTextRun]>>,
    ) -> Result<(), CoreFault> {
        let Some(meta) = self.nodes.find(&super::slot_key(id)) else {
            return Ok(());
        };
        let kind = meta.kind;
        if !matches!(kind, LayoutKind::Text | LayoutKind::AbsentText) {
            return Err(CoreFault::TypeMismatch);
        }
        let mut next = runs
            .filter(|b| !b.is_empty())
            .map(|boxed| {
                let valid = |r: &OwnedTextRun| {
                    r.size.is_finite()
                        && r.size >= 0.
                        && r.leading.is_none_or(f32::is_finite)
                        && r.letter_spacing.is_finite()
                };
                boxed
                    .iter()
                    .all(valid)
                    .then_some(boxed)
                    .ok_or(CoreFault::MalformedStyle)
            })
            .transpose()?;
        let old = self.text_runs.get(&id).map(|r| r.as_ref());
        if old == next.as_deref() {
            return Ok(());
        }
        let coloured = old.zip(next.as_deref_mut()).is_some_and(same_but_colours);
        let next: Option<Rc<[OwnedTextRun]>> = next.map(Rc::from);
        let key = meta.leaf_key()?;
        let old = match next {
            Some(runs) => self.text_runs.insert(id, runs),
            None => self.text_runs.remove(&id),
        };
        // One that has left the text has no box on its lines any more.
        #[cfg(exact_run_room)]
        for run in old.iter().flat_map(|runs| runs.iter()) {
            self.releafed.extend(run.image.map(|(image, _)| image));
        }
        if self.txn_active {
            self.undo.push(super::DriverUndo::TextRuns(id, old));
        }
        if let Some(key) = key {
            if self.is_tier2_text(kind, &meta.style) {
                self.sync_inline_text_runs(id, key, kind, &meta.style.clone(), &meta.text.clone());
            } else if !coloured {
                self.refresh_leaf(id, key);
            }
        }
        Ok(())
    }

    pub(crate) fn set_image_intrinsic(
        &mut self,
        id: SlotId,
        size: Option<(f32, f32)>,
    ) -> Result<(), CoreFault> {
        use LayoutKind::{Field, Image, NativeView, Svg, TextArea, WebView};
        let Some(meta) = self.nodes.find(&super::slot_key(id)) else {
            return Ok(());
        };
        let kind = meta.kind;
        if !matches!(kind, Image | Svg | WebView | Field | TextArea | NativeView) {
            return Err(CoreFault::TypeMismatch);
        }
        let missing = cfg!(all(
            exact_host_appkit,
            any(not(exact_core_product), exact_canvas_images)
        )) && self.native_button_sizing
            && kind == Image
            && meta.is_caption
            && size == Some((0., 0.))
            && meta.text.starts_with("symbol:");
        if !missing
            && size.is_some_and(|(w, h)| !(w.is_finite() && h.is_finite() && w > 0. && h > 0.))
        {
            return Err(CoreFault::MalformedStyle);
        }
        if self.intrinsic.get(&id).copied() == size {
            return Ok(());
        }
        let key = meta.leaf_key()?;
        let old = match size {
            Some(pair) => self.intrinsic.insert(id, pair),
            None => {
                self.set_face_room(id, None);
                self.intrinsic.remove(&id)
            }
        };
        if self.txn_active {
            self.undo.push(super::DriverUndo::Intrinsic(id, old));
        }
        if let Some(key) = key {
            self.refresh_leaf(id, key);
            self.restyle_slot(id)?;
        } else if kind == Image {
            self.mark_button_dirty(id);
        }
        Ok(())
    }
}

pub(crate) type Typography = fn(CoreLeaf, &ComputedStyle) -> Rc<dyn MeasureLeaf>;

fn typographic(base: CoreLeaf, style: &ComputedStyle) -> Rc<dyn MeasureLeaf> {
    match style.measurement_typography() {
        Some(t) => Rc::new(TypographicLeaf {
            base,
            typography: Some(t),
            runs: None,
        }),
        None => Rc::new(base),
    }
}

pub(crate) fn enable_typography(driver: &mut super::CoreLayoutDriver) {
    driver.typography = Some(typographic);
}

impl super::CoreLayoutDriver {
    fn is_fixed_text(&self, meta: &super::NodeMeta, changed: &DriverText, had_runs: bool) -> bool {
        use exact_core::style_ir::{Align, StyleValue};
        let definite = |v| matches!(v, StyleValue::Length(_) | StyleValue::Points(_));
        !had_runs
            && meta.kind == LayoutKind::Text
            && meta.key.is_some()
            && definite(meta.style.width)
            && definite(meta.style.height)
            && !meta.style.has_intrinsic_bounds()
            && meta.style.text_fit().is_none()
            && meta.style.shrink() == 0.0
            && meta.style.flex_basis == StyleValue::Auto
            && meta.style.align_self == 0
            // Text that shows past its box extends the scroller around it.
            && !meta.style.overflow.contains(&0)
            // A baseline-aligned parent can read a different baseline at the same size.
            && !meta.parent.and_then(|p| self.nodes.find(&super::slot_key(p)))
                .is_some_and(|pm| pm.style.align == Align::Baseline)
            && !meta.text.is_empty()
            && !changed.is_empty()
            && !meta.text.contains('\n')
            && !changed.contains('\n')
    }

    pub(crate) fn apply_text_leaf(
        &mut self,
        id: SlotId,
        changed: DriverText,
        had_runs: bool,
    ) -> Result<(), CoreFault> {
        let meta = self.nodes.find(&super::slot_key(id)).unwrap();
        let measured = !meta.is_caption && self.uses_measured_leaf(meta.kind, &meta.style);
        let fixed_text = measured && self.is_fixed_text(meta, &changed, had_runs);
        let leaf = if measured && !fixed_text {
            let key = meta.key.ok_or(CoreFault::StaleSlot)?;
            Some((
                key,
                self.leaf_of(id, meta.kind, &meta.style, &changed, meta.markdown),
            ))
        } else {
            None
        };
        if meta.is_caption {
            self.mark_button_dirty(id);
        }
        let slot = super::slot_key(id);
        let meta = self.nodes.find_mut(&slot).unwrap();
        // A later box edit gets its own record. Rollback restores that box
        // before restoring its original label.
        if self.txn_active && !self.meta_saved.contains(&slot) && self.text_saved.insert(slot) {
            self.undo.push(super::DriverUndo::Text {
                slot: id,
                text: core::mem::take(&mut meta.text),
                stale: meta.leaf_stale,
            });
        }
        meta.text = changed;
        if let Some((key, leaf)) = leaf {
            self.job.txn_set_leaf(key, leaf);
            meta.leaf_stale = false;
            self.releafed.push(id);
        } else if fixed_text {
            meta.leaf_stale = true;
        } else {
            self.sync_slot_inline_text(id)?;
        }
        Ok(())
    }

    pub(crate) fn releaf_stale_children(&mut self, parent_key: NodeKey) {
        let count = self.job.tree().children(parent_key).len();
        for idx in 0..count {
            let child = self.job.tree().children(parent_key)[idx];
            let Some(&slot) = self.key_to_slot.find(&child) else {
                continue;
            };
            let Some(meta) = self.nodes.find(&super::slot_key(slot)) else {
                continue;
            };
            if !meta.leaf_stale
                || meta.is_caption
                || !self.uses_measured_leaf(meta.kind, &meta.style)
            {
                continue;
            }
            self.refresh_leaf(slot, child);
        }
    }
}

/// Whether the runs differ from the `old` ones in colours alone, which no measurement reads.
fn same_but_colours((old, new): (&[OwnedTextRun], &mut [OwnedTextRun])) -> bool {
    old.len() == new.len()
        && old.iter().zip(new).all(|(old, new)| {
            let colour = core::mem::replace(&mut new.color_rgba, old.color_rgba);
            let same = old == new;
            new.color_rgba = colour;
            same
        })
}

/// Select the extended measurement payload for a product with typography declarations.
pub fn with_typography(driver: Box<dyn LayoutDriver>) -> Result<Box<dyn LayoutDriver>, String> {
    with(driver, typographic)
}

fn with(
    driver: Box<dyn LayoutDriver>,
    attach: Typography,
) -> Result<Box<dyn LayoutDriver>, String> {
    let mut driver = (driver as Box<dyn core::any::Any>)
        .downcast::<super::CoreLayoutDriver>()
        .map_err(|_| "typography requires the core layout driver")?;
    driver.typography = Some(attach);
    Ok(driver)
}

#[cfg(test)]
mod one_line_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use tests::styled;
#[cfg(test)]
mod wrap_tests;
