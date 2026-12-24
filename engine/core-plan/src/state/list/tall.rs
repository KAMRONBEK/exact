//! Rows so tall that a UIKit frame has room to mount or retire only one (LLP 1172.002 E8).
use super::*;
use crate::lists::QUIET_MARGIN;

pub(super) const ROWS: bool = !cfg!(any(exact_host_appkit, exact_android_canvas));

/// The share of a viewport by which the ordinary lead exceeds the refill guard.
pub(super) const SHARE: f64 = 1. - QUIET_MARGIN;

pub(super) fn row(index: &SizeIndex, row: usize, height: f64) -> bool {
    index.height(row).is_some_and(|row| row > height * SHARE)
}

impl List {
    /// The tall row behind the reader that this report would release while fewer rows enter.
    /// It stays until a row enters, which can then take its views in the same revision
    /// (LLP 1172.002 E4). A second measurement of the same position keeps it.
    pub(super) fn passed_row(
        &self,
        old: &Self,
        index: &SizeIndex,
        step: f64,
        height: f64,
    ) -> Option<usize> {
        if self.jump_buffer.is_some() || height <= 0. {
            return None;
        }
        let (first, last) = old.contiguous_rows()?;
        let lead = self.lead_mult.map(|lead| lead * height);
        let wanted = index.window_band(self.offset, height, lead).ok()?;
        let entering = first.saturating_sub(wanted.start) + wanted.end.saturating_sub(last + 1);
        // The row next to the window, so that the mounted rows stay contiguous.
        let above = (wanted.start > first + entering).then(|| wanted.start - 1);
        let below = (last + 1 > wanted.end + entering).then_some(wanted.end);
        [(above, step > 0.), (below, step < 0.)]
            .into_iter()
            .filter_map(|(row, behind)| row.filter(|_| behind || row == old.passed))
            .find(|at| (first..=last).contains(at) && row(index, *at, height))
    }
}
