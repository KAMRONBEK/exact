use super::*;

/// Rare leaf metadata (live-time reservations, replaced natural sizes, native button chrome)
/// boxed lazily so plain text leaves pay one null pointer instead of 32 bytes inline.
#[derive(Default)]
pub(super) struct LeafExtras {
    #[cfg(all(
        exact_native,
        any(not(exact_core_product), all(exact_hint_size, exact_field_sizing))
    ))]
    pub(super) hint: Option<(u8, exact_core::style_ir::named::FontStart)>,
    pub(super) reservation: Option<Rc<str>>,
    pub(super) natural: Option<(f32, f32)>,
    #[cfg(exact_native_measure)]
    pub(super) native_slot: Option<SlotId>,
    pub(super) native_baseline: Option<LayoutUnit>,
    pub(super) button_chrome: Option<ButtonChrome>,
    pub(super) authored_ratio: Option<f64>,
    #[cfg(exact_host_appkit)]
    pub(super) field_padding: [i32; 2],
    #[cfg(exact_host_appkit)]
    pub(super) control_fit: Option<[i32; 2]>,
    pub(super) subtitle: Option<super::subtitle::Subtitle>,
}

/// The ratio a replaced box falls back to while it has no natural one.
pub(crate) fn auto_ratio(kind: LayoutKind, style: &ComputedStyle) -> Option<[f32; 2]> {
    use LayoutKind::*;
    let (true, ratio) = style.aspect_ratio() else {
        return None;
    };
    ratio.filter(|&ratio| {
        matches!(kind, Image | Svg | WebView | Video | NativeView)
            && exact_core::style_ir::valid_aspect_ratio(ratio)
    })
}

/// The author's padding above and below an AppKit field, in 1/64 px. A length that is only known later
/// counts as none: the field is then taller than it has to be, and never cuts its text.
pub(crate) fn field_padding(kind: LayoutKind, style: &ComputedStyle) -> [i32; 2] {
    if !matches!(kind, LayoutKind::Field | LayoutKind::TextArea) {
        return [0; 2];
    }
    [style.padding[0], style.padding[2]].map(|side| match side {
        exact_core::style_ir::StyleValue::Length(units) => units,
        exact_core::style_ir::StyleValue::Points(bits) => {
            // Rounds up without `ceil`, which only `std` has.
            let units = f32::from_bits(bits) * 64.;
            units as i32 + i32::from(units > units as i32 as f32)
        }
        _ => 0,
    })
}

impl CoreLeaf {
    #[inline(always)]
    pub(super) fn reservation(&self) -> Option<&str> {
        self.extras.as_deref()?.reservation.as_deref()
    }
    #[inline(always)]
    pub(super) fn natural(&self) -> Option<(f32, f32)> {
        self.extras.as_deref()?.natural
    }

    /// The `rows` of a text area, unless they are the two of its sample.
    pub(super) fn rows(&self) -> Option<f32> {
        let (rows, _) = self.natural()?;
        (self.kind == LayoutKind::TextArea
            && rows.is_finite()
            && rows >= 1.0
            && (rows - 2.0).abs() > f32::EPSILON)
            .then_some(rows)
    }

    #[inline(always)]
    pub(super) fn button_chrome(&self) -> Option<ButtonChrome> {
        self.extras.as_deref()?.button_chrome
    }

    /// The natural ratio, else the one `aspect-ratio: auto <ratio>` names (CSS Sizing 4
    /// §5.1): it holds an image's place until the image loads. The height of a document
    /// gives its frame no ratio.
    pub(super) fn ratio(&self) -> Option<f64> {
        self.natural()
            .filter(|&(w, h)| w > 0. && h > 0. && self.kind != LayoutKind::WebView)
            .map(|(w, h)| f64::from(w) / f64::from(h))
            .or(self.extras.as_deref()?.authored_ratio)
    }
    pub(super) fn set_authored_ratio(&mut self, style: &ComputedStyle) {
        if let Some([w, h]) = auto_ratio(self.kind, style) {
            let extras = self.extras.get_or_insert_with(Default::default);
            extras.authored_ratio = Some(f64::from(w) / f64::from(h));
        }
    }

    /// The other titles a native button can show.
    pub(super) fn sizing_titles(&self) -> impl Iterator<Item = &str> {
        titles(self.reservation().unwrap_or(""))
    }

    /// A text of a native button on one line, or in lines that fit in `room`.
    pub(super) fn title_text(
        measurer: &TextSource,
        text: &str,
        font: MeasureFont<'_>,
        room: Option<i32>,
    ) -> Result<(Measurement, Option<[f32; 3]>), CoreFault> {
        match room {
            None => measurer.unwrapped(text, font, i32::MAX),
            Some(room) => measurer.receipt(text, font, exact_scene::text::line_offer(room)),
        }
    }

    /// Grow a native button's title to the largest one it can show.
    pub(super) fn fit_sizing_titles(
        &self,
        measurer: &TextSource,
        font: MeasureFont<'_>,
        room: Option<i32>,
        [width, height]: [&mut i32; 2],
    ) {
        let points =
            |p: f32| LayoutUnit::from_f64(f64::from(p), Rounding::Ceil).map_or(0, |u| u.raw());
        for title in self.sizing_titles() {
            if let Ok((measured, exact)) = Self::title_text(measurer, title, font, room) {
                let [w, h] = exact.map_or([0; 2], |[w, h, _]| [w, h].map(points));
                *width = measured.width.max(w).max(*width);
                *height = measured.height.max(h).max(*height);
            }
        }
    }

    pub(super) fn reservation_bounds(
        &self,
        measurer: &TextSource,
        font: MeasureFont<'_>,
    ) -> Result<Option<(i32, i32)>, LeafFailure> {
        #[cfg(all(
            exact_native,
            any(not(exact_core_product), all(exact_hint_size, exact_field_sizing))
        ))]
        if self.extras.as_ref().is_some_and(|e| e.hint.is_some()) {
            self.asked.host.set(self.asked.host.get() + 1);
            // A definite offer selects the editor's line metrics. The caret has zero width.
            let (line, _) = measurer
                .receipt(
                    "\u{200b}",
                    MeasureFont {
                        size: self.font,
                        ..font
                    },
                    i32::MAX,
                )
                .map_err(|_| LeafFailure::InvalidReply)?;
            return Ok(Some((0, checked(line)?.height)));
        }
        let Some(res) = self.reservation() else {
            return Ok(None);
        };
        let mut max_w = 0i32;
        let mut max_h = 0i32;
        for line in res.lines() {
            let (mut cand, pts) = measurer
                .unwrapped(line, font, i32::MAX)
                .map_err(|_| LeafFailure::InvalidReply)?;
            round_unwrapped_width(&mut cand.width, pts);
            if cand.width < 0 || cand.height < 0 {
                return Err(LeafFailure::InvalidReply);
            }
            max_w = max_w.max(cand.width);
            max_h = max_h.max(cand.height);
        }
        Ok(Some((max_w, max_h)))
    }
}

/// Whether captured metrics may miss a state of the button. The compiler then puts a blank title
/// first.
#[cfg(exact_button_metrics)]
pub(crate) fn uncaptured(reservation: &str) -> bool {
    reservation.starts_with('\n')
}

/// The titles in a native button's reservation, without the empty ones.
pub(super) fn titles(reservation: &str) -> impl Iterator<Item = &str> {
    let titles = reservation.lines().map(str::trim);
    titles.filter(|title| !title.is_empty())
}

impl crate::CoreLayoutDriver {
    #[cfg(any(not(exact_core_product), exact_native))]
    pub(crate) fn set_leaf_baseline(
        &mut self,
        id: SlotId,
        baseline: Option<f32>,
    ) -> Result<(), CoreFault> {
        let Some(meta) = self.nodes.find(&crate::slot_key(id)) else {
            return Ok(());
        };
        if meta.kind != LayoutKind::NativeView {
            return Err(CoreFault::TypeMismatch);
        }
        let units = |b: f32| {
            (b >= 0.)
                .then(|| LayoutUnit::from_f64(f64::from(b), Rounding::NearestAway).ok())
                .flatten()
                .ok_or(CoreFault::MalformedStyle)
        };
        let baseline = baseline.map(units).transpose()?;
        if meta.native_baseline == baseline {
            return Ok(());
        }
        let key = meta.key.ok_or(CoreFault::StaleSlot)?;
        self.save_meta(id);
        let meta = self.nodes.find_mut(&crate::slot_key(id)).unwrap();
        meta.native_baseline = baseline;
        self.refresh_leaf(id, key);
        Ok(())
    }

    /// Other reservations, such as a placeholder's, are no reason to search for a button's.
    #[inline(always)]
    pub(crate) fn looks_for_titles(&self) -> bool {
        SIZING_TITLES && self.names_titles
    }

    /// Keep the last face that a button's host reported and how much of it is not the title.
    pub(crate) fn set_face_room(&mut self, symbol: SlotId, room: Option<(f32, i32)>) {
        let Some(rooms) = self.face_rooms.first_mut() else {
            return;
        };
        let old = match room {
            Some(room) => rooms.insert(symbol, room),
            None => rooms.remove(&symbol),
        };
        if self.txn_active && old != room {
            self.undo.push(crate::DriverUndo::FaceRoom(symbol, old));
        }
    }

    /// The width that a button needs for the largest title it can show beside its symbol, and how
    /// much of that is not the title.
    ///
    /// The host measures the shown title and the symbol as one face and rounds that to pixels.
    /// What the last face had besides its title stays as it was while a new one agrees within a
    /// point, so a change of the title moves nothing beside the button.
    pub(crate) fn fit_face(
        &self,
        face: f32,
        old: Option<(f32, i32)>,
        [shown, named]: [&str; 2],
        size: FontSize,
        style: &ComputedStyle,
    ) -> Option<(f32, i32)> {
        // In a column, the title and the symbol each have the whole width.
        let ButtonChrome { column, gap, .. } = ButtonChrome::for_title(style, 0, 0);
        if face <= 0. || column {
            return None;
        }
        let units =
            |p: f32| LayoutUnit::from_f64(f64::from(p), Rounding::Ceil).map_or(0, |u| u.raw());
        let measurer = self.measurer.borrow();
        let typography = self.typography.and_then(|_| style.measurement_typography());
        let font = MeasureFont {
            size,
            typography: typography.as_ref(),
            runs: None,
        };
        let width = |title: &str| {
            let measured = measurer.unwrapped(title, font, i32::MAX);
            measured.map_or(0, |(m, exact)| {
                m.width.max(exact.map_or(0, |[w, ..]| units(w)))
            })
        };
        let title = width(shown);
        let largest = titles(named).map(width).fold(title, i32::max);
        let blank = shown.is_empty();
        let reported = units(face) - title + if blank { gap } else { 0 };
        let room = match old {
            // The button shows another title than the one its host measured.
            Some((last, room)) if last == face => room,
            // A symbol alone does not tell the platform's own distance from a title.
            Some((_, room)) if blank && reported < room || (room - reported).abs() < 64 => room,
            _ => reported,
        };
        let needed = LayoutUnit::from_raw(room.saturating_add(largest));
        Some((needed.to_f64() as f32, room))
    }

    pub(crate) fn set_leaf_reservation(
        &mut self,
        id: SlotId,
        reservation: Option<&str>,
        #[cfg(all(
            exact_native,
            any(not(exact_core_product), all(exact_hint_size, exact_field_sizing))
        ))]
        hint_size: Option<u8>,
    ) -> Result<(), CoreFault> {
        let Some(meta) = self.nodes.find(&crate::slot_key(id)) else {
            return Ok(());
        };
        let kind = meta.kind;
        let editor = matches!(kind, LayoutKind::TextArea | LayoutKind::Field)
            && meta.style.content_sized_field();
        let native = cfg!(exact_native_measure) && kind == LayoutKind::NativeView;
        if !native && !editor && !matches!(kind, LayoutKind::Text | LayoutKind::AbsentText) {
            return Ok(());
        }
        #[cfg(all(
            exact_native,
            any(not(exact_core_product), all(exact_hint_size, exact_field_sizing))
        ))]
        let reservation = if hint_size.is_some() {
            if !editor {
                return Ok(());
            }
            Some(reservation.unwrap_or_default())
        } else {
            reservation.filter(|text| !editor || !text.is_empty())
        };
        let current = self.reservations.get(&id);
        let same = current.map(|s| s.text.as_ref()) == reservation;
        #[cfg(all(
            exact_native,
            any(not(exact_core_product), all(exact_hint_size, exact_field_sizing))
        ))]
        let same = same && current.and_then(|r| r.hint_size) == hint_size;
        if same {
            return Ok(());
        }
        let key = meta.leaf_key()?;
        let old = match reservation {
            Some(text) => self.reservations.insert(
                id,
                crate::Reservation {
                    text: Rc::from(text),
                    #[cfg(all(
                        exact_native,
                        any(not(exact_core_product), all(exact_hint_size, exact_field_sizing))
                    ))]
                    hint_size,
                },
            ),
            None => self.reservations.remove(&id),
        };
        if self.txn_active {
            self.undo.push(crate::DriverUndo::Reservation(id, old));
        }
        if (SIZING_TITLES || cfg!(exact_select_control)) && meta.is_caption {
            self.names_titles |= SIZING_TITLES;
            self.mark_button_dirty(id);
        } else if let Some(key) = key {
            if !self.is_tier2_text(kind, &meta.style) {
                self.refresh_leaf(id, key);
            }
        }
        Ok(())
    }
}
