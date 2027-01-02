//! A drag of a range. Its preview is local, and only the release edits the form. A program
//! that reports the pointer also offers each new value on the way (LLP 1271.005 D12).
use super::*;
use crate::{
    frame::Rect,
    keys::Held,
    paint::{slider_track, Control},
};
use exact_core_engine::forms::{ControlEdit, FormState};
use exact_scene::Kind;

/// Committed form state and the increments used by the keyboard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderValue {
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub small_change: f64,
    pub large_change: f64,
}

impl SliderValue {
    /// Core snaps accepted values to the step.
    pub fn accepts(self, value: f64) -> bool {
        value.is_finite() && (self.min..=self.max).contains(&value)
    }
}

#[derive(Clone, Copy)]
pub(in crate::host) struct Slider {
    node: u32,
    #[cfg(not(feature = "pointer-events"))]
    revision: u64,
    #[cfg(feature = "pointer-events")]
    offers: Offers,
    bounds: Rect,
    fraction: f32,
}

/// What the page has heard of a drag. It can change the page and the slider's place.
#[cfg(feature = "pointer-events")]
#[derive(Clone, Copy)]
struct Offers {
    generation: u32,
    from: f64,
    last: f64,
}

impl Slider {
    fn at(self, x: f32, rtl: bool) -> f32 {
        let track = slider_track(self.bounds);
        let part = ((x - track.x as f32) / track.w.max(1) as f32).clamp(0., 1.);
        if rtl {
            1. - part
        } else {
            part
        }
    }
}

impl<C: Calls, H: Http, const D: bool, const E: bool, const R: bool, const S: u32>
    Host<C, H, D, E, R, S>
{
    /// Read the applied form, including disabled controls. A drag preview stays local.
    pub fn slider_value(&self, node: u32) -> Option<SliderValue> {
        let item = self.snapshot.item(node)?;
        if self.live_generation(node)? != item.node.generation
            || Kind::of(item.node.kind) != Some(Kind::Range)
        {
            return None;
        }
        let FormState::Range {
            value,
            min,
            max,
            step,
        } = self.engine.form_state(node)?
        else {
            return None;
        };
        let small_change = step.unwrap_or((max - min) / 100.);
        Some(SliderValue {
            value,
            min,
            max,
            small_change,
            large_change: small_change.max((max - min) / 10.),
        })
    }

    /// Offer one absolute adjustment to a visible slider without moving focus.
    /// Return whether the engine delivered an input or change handler.
    pub fn set_slider_value(&mut self, node: u32, value: f64) -> Result<bool, String> {
        if !self.slider_ready(node) || !self.slider_value(node).is_some_and(|v| v.accepts(value)) {
            return Ok(false);
        }
        self.adjust(node, value)
    }

    /// Use keyboard focus and its visible indicator for an accessible slider.
    pub fn focus_slider(&mut self, node: u32) {
        if self.slider_ready(node) {
            self.focus_by_key(node);
        }
    }

    fn slider_ready(&self, node: u32) -> bool {
        !self.stale()
            && !self.awaiting_display
            && self.unshown.is_none()
            && !self.pointer_pressed()
            && self
                .range_control(node)
                .is_some_and(|c| !c.rect.intersect(c.clip).is_empty())
    }

    fn range_control(&self, node: u32) -> Option<&Control> {
        let item = self.snapshot.item(node)?;
        if Kind::of(item.node.kind) != Some(Kind::Range) || !self.enabled(node) || self.inert(node)
        {
            return None;
        }
        self.presented()?.controls.iter().find(|c| c.node == node)
    }

    /// The slider that a press on `node` moves. A press on a label of one moves none.
    pub(in crate::host) fn slider_at(&self, node: u32, x: f32, y: f32) -> Option<&Control> {
        let slider = self.range_control(node)?;
        (slider.covers(x.floor() as i32, y.floor() as i32)).then_some(slider)
    }

    pub(super) fn begin_slider(&mut self, x: f32, y: f32) {
        let Some(node) = self.pressed else { return };
        let Some(bounds) = self.slider_at(node, x, y).map(|c| c.rect) else {
            return;
        };
        #[cfg(feature = "pointer-events")]
        let Some(offers) = self.slider_value(node).and_then(|shown| {
            Some(Offers {
                generation: self.snapshot.item(node)?.node.generation,
                from: shown.value,
                last: shown.value,
            })
        }) else {
            return;
        };
        self.slider = Some(Slider {
            node,
            #[cfg(not(feature = "pointer-events"))]
            revision: self.snapshot.header.revision,
            #[cfg(feature = "pointer-events")]
            offers,
            bounds,
            fraction: 0.,
        });
        self.drag_slider(x);
    }

    pub(in crate::host) fn slider_position(&self) -> Option<(u32, f32)> {
        let drag = self.slider?;
        let shown = self.range_control(drag.node)?;
        #[cfg(not(feature = "pointer-events"))]
        let same = self.snapshot.header.revision == drag.revision && shown.rect == drag.bounds;
        #[cfg(feature = "pointer-events")]
        let same = self.live_generation(shown.node) == Some(drag.offers.generation)
            && self.displayed(shown.node)
            && !self.behind_dialog(shown.node);
        (same && Some(drag.node) == self.pressed).then_some((drag.node, drag.fraction))
    }

    /// Preview the pointer in layout coordinates, including outside the captured track.
    pub fn drag_slider(&mut self, x: f32) {
        if let Some(mut drag) = self.slider {
            #[cfg(feature = "pointer-events")]
            if let Some(shown) = self.range_control(drag.node) {
                drag.bounds = shown.rect;
            }
            drag.fraction = drag.at(x, self.reads_leftward(drag.node));
            self.slider = Some(drag);
            self.stale = true;
        }
    }

    #[cfg(not(feature = "pointer-events"))]
    pub(super) fn release_slider(&mut self, x: f32) -> Result<(), String> {
        self.drag_slider(x);
        let position = self.slider_position();
        self.pointer_leave();
        if let Some((node, fraction)) = position {
            if let Some(FormState::Range { min, max, .. }) = self.engine.form_state(node) {
                self.adjust(node, min + f64::from(fraction) * (max - min))?;
            }
        }
        Ok(())
    }

    /// Send `input` if the pointer is at another value than the page heard last.
    #[cfg(feature = "pointer-events")]
    pub(in crate::host) fn offer_slider(&mut self) -> Result<(), String> {
        let Some((node, fraction)) = self.slider_position() else {
            return Ok(());
        };
        let (Some(state), Some(drag)) = (self.engine.form_state(node), &mut self.slider) else {
            return Ok(());
        };
        let FormState::Range { min, max, .. } = state else {
            return Ok(());
        };
        let value = state.stop(min + f64::from(fraction) * (max - min));
        if std::mem::replace(&mut drag.offers.last, value) == value {
            return Ok(());
        }
        let commit = false;
        (self.engine).edit_control(node, ControlEdit::Adjust { value, commit })?;
        self.settle()
    }

    /// Whether an open dialog keeps the pointer from `node`, also before the dialog is painted.
    #[cfg(feature = "pointer-events")]
    pub(in crate::host) fn behind_dialog(&self, node: u32) -> bool {
        let top = self.companion.open_modals.last();
        top.and_then(|id| self.companion.dialog(id))
            .is_some_and(|dialog| !self.inside(node, dialog))
    }

    /// Send `change` if the drag ends at another value than it began with.
    #[cfg(feature = "pointer-events")]
    pub(in crate::host) fn end_slider(&mut self) -> Result<(), String> {
        let drag = self.slider.filter(|_| self.slider_position().is_some());
        self.pointer_leave();
        if let Some(Slider { node, offers, .. }) = drag.filter(|d| d.offers.last != d.offers.from) {
            (self.engine).edit_control(node, ControlEdit::Commit(offers.last))?;
        }
        self.settle()
    }

    /// A focused range owns unmodified adjustments before window shortcuts.
    pub(in crate::host) fn slider_key(
        &mut self,
        key: &str,
        held: Held,
        repeat: bool,
    ) -> Result<bool, String> {
        if held != Held::default() {
            return Ok(false);
        }
        if key == "Escape" && self.slider.is_some() {
            #[cfg(feature = "pointer-events")]
            self.pointer_cancel()?;
            #[cfg(not(feature = "pointer-events"))]
            self.pointer_leave();
            return Ok(true);
        }
        let Some(node) = self
            .live_focus()
            .filter(|&n| self.range_control(n).is_some())
        else {
            return Ok(false);
        };
        let Some(SliderValue {
            value,
            min,
            max,
            small_change: small,
            large_change: large,
        }) = self.slider_value(node)
        else {
            return Ok(false);
        };
        let target = match key {
            "ArrowDown" => value - small,
            "ArrowUp" => value + small,
            "ArrowLeft" | "ArrowRight" => {
                let rises = (key == "ArrowLeft") == self.reads_leftward(node);
                value + if rises { small } else { -small }
            }
            "Home" => min,
            "End" => max,
            "PageDown" => value - large,
            "PageUp" => value + large,
            _ => return Ok(false),
        };
        if !repeat && self.slider.is_none() {
            self.ring = true;
            self.stale = true;
            self.adjust(node, target)?;
        }
        Ok(true)
    }

    fn adjust(&mut self, node: u32, value: f64) -> Result<bool, String> {
        let delivered = self.engine.edit_control(
            node,
            ControlEdit::Adjust {
                value,
                commit: true,
            },
        )?;
        self.settle()?;
        Ok(delivered)
    }
}
