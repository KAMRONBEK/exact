use super::*;
use crate::CoreLayoutDriver;

impl CoreLayoutDriver {
    pub(crate) fn refresh_select(&mut self, id: SlotId, key: NodeKey) {
        self.refresh_leaf(id, key);
        // A column can reuse the previous cross size when the control's height is unchanged.
        if let Some(parent) = self.job.tree().parent(key) {
            self.job.mark_dirty(parent);
        }
    }

    /// Each option can become the title without changing the pop-up's size. The line under a title
    /// shows in the menu only.
    pub(super) fn option_labels(&self, id: SlotId, kind: LayoutKind) -> Option<Rc<str>> {
        if !kind.is_select() || !self.native_button_sizing {
            return None;
        }
        let select = self.nodes.find(&crate::slot_key(id))?;
        let mut labels = String::new();
        self.collect_options(select, &mut labels);
        Some(Rc::from(labels))
    }

    fn collect_options(&self, holder: &crate::NodeMeta, labels: &mut String) {
        for child in holder.captions.iter().flat_map(|ids| ids.iter()) {
            let Some(option) = self.nodes.find(&crate::slot_key(*child)) else {
                continue;
            };
            if option.kind == LayoutKind::Container {
                self.collect_options(option, labels);
                continue;
            }
            let label = match &*option.text {
                // An empty title falls back to the option value, which keeps its case.
                "" => self
                    .reservations
                    .get(child)
                    .map_or("", |s| s.text.as_ref())
                    .into(),
                text => option.cased(text.split("\t\n").next().unwrap_or_default()),
            };
            if !label.is_empty() {
                labels.push_str(&label);
                labels.push('\n');
            }
        }
    }
}

impl CoreLeaf {
    /// Reserve the largest native face of the mounted options. An option supplied
    /// at runtime may be absent from the snapshot and then uses text measurement.
    #[cfg(exact_button_metrics)]
    pub(super) fn fit_popup(&self, style: &ComputedStyle) {
        use exact_core::layout_seam::{
            measured_button_size, ButtonRequest, SELECT_FACE, SELECT_RTL_FACE,
        };
        let source = self.measurer.borrow();
        let Some(metrics) = source.buttons() else {
            return;
        };
        let size = measured_button_size(
            style.button_configuration()[1] as u8,
            style.text_limit() as u8,
        );
        let popup = if style.direction == exact_core::style_ir::Direction::Rtl {
            SELECT_RTL_FACE
        } else {
            SELECT_FACE
        };
        let mut largest = Measurement::default();
        for title in self.reservation().unwrap_or_default().lines() {
            let Ok(face) = metrics.button_receipt(ButtonRequest {
                configuration: [0, u32::from(popup) | size],
                title,
                symbol: [0; 2],
                width: None,
            }) else {
                return;
            };
            largest.width = largest.width.max(face.width);
            largest.height = largest.height.max(face.height);
        }
        if largest.height > 0 {
            self.intrinsic.set(Some((largest, None)));
        }
    }

    pub(super) fn select_size(
        &self,
        default: [i32; 2],
        font: MeasureFont<'_>,
    ) -> Result<[i32; 2], LeafFailure> {
        if self.kind != LayoutKind::Select {
            return Ok(default);
        }
        if let Some((m, _)) = self.intrinsic.get() {
            return Ok([m.width, m.height]);
        }
        #[cfg(exact_host_appkit)]
        let fit = self.extras.as_ref().and_then(|e| e.control_fit);
        #[cfg(not(exact_host_appkit))]
        let fit: Option<[i32; 2]> = None;
        let font = if fit.is_some() {
            font
        } else {
            self.popup_font(font)?
        };
        let Some((w, h)) = self.reservation_bounds(&self.measurer.borrow(), font)? else {
            return Ok(default);
        };
        // Measured on a regular, text-only NSPopUpButton. Small and mini add
        // 40 and 32 pt respectively. A leading image needs additional space.
        // UIKit can add title insets for some scripts even with zero configured insets.
        let chrome = if cfg!(exact_host_appkit) { 48 } else { 40 };
        let (width, height) = match fit {
            Some([x, y]) => (w.saturating_add(x), h.max(y)),
            None => (
                default[0].max(w.saturating_add(chrome * 64)),
                default[1].max(h),
            ),
        };
        let m = Measurement {
            width,
            height,
            ..Measurement::default()
        };
        self.intrinsic.set(Some((m, None)));
        Ok([m.width, m.height])
    }

    fn popup_font<'a>(&self, font: MeasureFont<'a>) -> Result<MeasureFont<'a>, LeafFailure> {
        // SceneSelectView keeps the system font sampled when the window opens.
        #[cfg(exact_host_appkit)]
        let font = {
            let mut style = ComputedStyle::default();
            style.font_size =
                exact_core::layout_seam::point_units(self.measurer.borrow().popup_font.points())
                    .map_err(|_| LeafFailure::InvalidReply)?;
            MeasureFont {
                size: font_size(LayoutKind::Select, &style),
                typography: None,
                ..font
            }
        };
        Ok(font)
    }
}
