//! Geometry and colour shared by the window and its CPU presenter (LLP 1197 D1).
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Default)]
pub(crate) struct Caption {
    inset: AtomicU64,
    margins: AtomicU64,
    appearance: AtomicU64,
}

#[derive(Clone, Copy)]
pub(crate) enum Change {
    Page(u32),
    Contrast(bool),
    Dark(bool),
}

const CONTRAST: u64 = 1 << 32;
const DARK: u64 = 1 << 33;
const INITIALIZED: u64 = 1 << 34;

fn colors(state: u64) -> (Option<u32>, bool) {
    let page = state as u32;
    if page == 0 || state & CONTRAST != 0 {
        return (None, state & DARK != 0);
    }
    let [_, r, g, b] = page.to_be_bytes();
    let dark = 5 * u32::from(g) + 2 * u32::from(r) + u32::from(b) <= 8 * 128;
    (Some(u32::from_le_bytes([r, g, b, 0])), dark)
}

impl Caption {
    pub fn reserve(&self, width: i32, height: i32) {
        let packed = (width.max(0) as u64) << 32 | height.max(0) as u64;
        self.inset.store(packed, Ordering::Release);
    }

    pub fn bounds(&self, right: i32) -> (i32, i32) {
        let packed = self.inset.load(Ordering::Acquire);
        let width = (packed >> 32) as i32;
        (right.saturating_sub(width).max(0), packed as i32)
    }

    // Reuse the requested margins on activation, even after a full-screen interval.
    pub fn extend(
        &self,
        request: Option<(i32, i32)>,
        caption: Option<i32>,
        apply: impl FnOnce((i32, i32)) -> bool,
    ) -> bool {
        let (left, top) = request.unwrap_or_else(|| {
            let packed = self.margins.load(Ordering::Acquire);
            ((packed >> 32) as i32, packed as i32)
        });
        let margins = caption.map_or((0, 0), |height| (left.max(0), top.max(height)));
        if !apply(margins) {
            return false;
        }
        if request.is_some() {
            let packed = (left.max(0) as u64) << 32 | top.max(0) as u64;
            self.margins.store(packed, Ordering::Release);
        }
        true
    }

    // The window can change contrast while the presenter sets the page colour.
    // Keep both decisions in one word and finish with the latest pair of attributes.
    pub fn update(&self, change: Change, mut apply: impl FnMut(Option<u32>, bool)) {
        let (mask, bits) = match change {
            Change::Page(page) => (u64::from(u32::MAX), u64::from(page)),
            Change::Contrast(on) => (CONTRAST, u64::from(on) * CONTRAST),
            Change::Dark(on) => (DARK, u64::from(on) * DARK),
        };
        // The preview may already have set a dark frame, even for a light page.
        let next = |old| (old & !mask) | bits | INITIALIZED;
        let old = self
            .appearance
            .update(Ordering::AcqRel, Ordering::Acquire, next);
        if old == next(old) {
            return;
        }
        let mut shown = (old & INITIALIZED != 0).then(|| colors(old));
        let mut desired = colors(next(old));
        while shown != Some(desired) {
            apply(desired.0, desired.1);
            shown = Some(desired);
            desired = colors(self.appearance.load(Ordering::Acquire));
        }
    }

    // Zero hands the caption back to the system. An opaque page keeps its ARGB.
    pub fn tint(&self, frame: &display::Frame, width: u32) -> u32 {
        let (left, height) = self.bounds(width as i32);
        if left == 0 || height == 0 {
            return 0;
        }
        let panel = self.margins.load(Ordering::Acquire) >> 32 != 0;
        if panel && frame.pixel(0, 0).is_some_and(|p| p >> 24 != 255) {
            return 0;
        }
        let beside = (left - 1) as u32;
        let x = u64::from(beside) * u64::from(frame.width) / u64::from(width);
        frame
            .pixel(x as i32, 0)
            .filter(|p| p >> 24 == 255)
            .unwrap_or(0)
    }
}

#[cfg(test)]
#[path = "../tests/window/caption.rs"]
mod tests;
