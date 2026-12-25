//! Where a reveal puts a windowed list. A host can move the clip before it reports, so the rows
//! it will show are mounted first.
use super::*;
use crate::native_tables::scroll_edges;

/// The clip offset that shows a span of content, as the hosts align it: scroll padding keeps as
/// much clearance as leaves the span visible.
fn align(
    block: &str,
    from: f64,
    port: f64,
    [top, bottom]: [f64; 2],
    [above, below]: [f64; 2],
) -> f64 {
    // Negative margins can leave nothing of the target.
    let bottom = bottom.max(top);
    let spare = (port - (bottom - top)).max(0.);
    let scale = if above + below > spare {
        spare / (above + below)
    } else {
        1.
    };
    let (start, end) = (top - above * scale, bottom + below * scale - port);
    match block {
        "center" => (start + end) / 2.,
        "end" => end,
        // A target that is in view or spans the port leaves the clip alone.
        "nearest" => from.clamp(start.min(end), start.max(end)),
        _ => start,
    }
}

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    /// A scroller's scroll padding, or a target's scroll margin, above and below.
    pub(super) fn clearance(&self, id: SlotId, margin: bool) -> [f64; 2] {
        let [above, _, below, _] = scroll_edges(&self.core, id, margin);
        [above, below].map(|edge| f64::from(edge) / 64.)
    }

    /// Where a list's clip stands. AppKit can move between reports. Use the prepared row
    /// position there, excluding the pending anchor movement that a reveal cancels.
    pub(super) fn clip_start(&self, list: &List) -> Option<f64> {
        (cfg!(exact_host_appkit) && !self.hostless_lists())
            .then(|| list.offset - list.placement.unapplied())
    }

    /// The offset at which a list shows a target of its content with that target's margins.
    pub(super) fn landing(
        &self,
        id: SlotId,
        block: &str,
        start: Option<f64>,
        [top, bottom]: [f64; 2],
        margins: [f64; 2],
    ) -> Option<f64> {
        let list = self.list(id)?;
        let index = list.index.borrow();
        let port = self.core.scroll_port(id)?;
        let from = match start {
            Some(at) => at + index.leading(),
            None if cfg!(exact_android_canvas) || self.hostless_lists() => list.observed_offset,
            None => list.offset + index.leading(),
        };
        let height = f64::from(port.height);
        // The host needs the target in the window that a longer margin would take it out of.
        let [above, below] = margins.map(|edge| edge.min(height).max(top - bottom));
        let span = [top - above, bottom + below];
        self.reach(
            id,
            align(block, from, height, span, self.clearance(id, false)),
        )
    }

    /// An offset within a list's range.
    pub(super) fn reach(&self, id: SlotId, at: f64) -> Option<f64> {
        let port = self.core.scroll_port(id)?;
        let max = physical_max(&self.list(id)?.index.borrow(), &port);
        (at.is_finite() && max.is_finite()).then(|| at.clamp(0., max))
    }

    /// The mounted row at an offset of the clip, and that offset from the row's top. The list's
    /// own padding belongs to the row beside it.
    pub(super) fn row_at(&self, id: SlotId, at: f64) -> Option<(SlotId, Option<f64>)> {
        let list = self.list(id)?;
        let index = list.index.borrow();
        let at = at - index.leading();
        let tops = list.mounted.iter().filter_map(|m| match m.child {
            Child::Row(row) => Some((m.slot?, at - index.prefix(row)?)),
            Child::Space(..) => None,
        });
        let above = tops.clone().take_while(|(_, from)| *from >= 0.).last();
        let (slot, from) = above.or_else(|| tops.clone().next())?;
        Some((slot, Some(from)))
    }

    /// Mount the rows that the windowed list around an element will show when a host reveals it.
    pub fn prepare_reveal(
        &mut self,
        target: SlotId,
        block: &str,
        smooth: bool,
    ) -> Result<(), ActionError> {
        let Some([.., height]) = self.core.reader_frame(target) else {
            return Ok(());
        };
        let mut margins = self.clearance(target, true);
        let (mut inner, mut height) = (target, f64::from(height));
        let (id, list, child, within) = loop {
            let Some((id, child, within)) = self.scroller_around(inner) else {
                return Ok(());
            };
            if let Some(list) = self.list(id) {
                break (id, list, child, within);
            }
            // The offset of a plain scroller is unknown here. It shows the target in its box.
            let box_height = self.core.reader_frame(id).map_or(0., |frame| frame[3]);
            (inner, height, margins) = (id, f64::from(box_height), [0.; 2]);
        };
        // The answer to a request in flight moves AppKit's clip and mounts the rows there. During
        // a gesture AppKit puts off following the end, and the reveal's frame has to cancel that.
        let holds_end = list.options.follow_end && list.placement.planner.gesture_epoch().is_some();
        if cfg!(exact_host_appkit) && (holds_end || self.list_request(id).is_some()) {
            return Ok(());
        }
        let start = self.clip_start(list);
        let laid_out = |session: &Self| {
            let port = session.core.scroll_port(id)?;
            Some(f64::from(session.core.reader_frame(child)?[1] - port.top))
        };
        let place = |session: &Self, top: f64| {
            let top = top + within;
            session.landing(id, block, start, [top, top + height], margins)
        };
        // The host measures the way in the layout. A new list's index holds estimates.
        let glides = smooth
            && laid_out(self)
                .and_then(|top| place(self, top))
                .zip(self.core.scroll_port(id))
                .is_none_or(|(at, port)| list.glides_to(start, at, port.height));
        if glides {
            return Ok(());
        }
        // The heights of the rows above can change while the window settles.
        let row = list.mounted.iter().find(|m| m.slot == Some(child));
        let row = row.and_then(|m| match m.child {
            Child::Row(row) => Some(row),
            Child::Space(..) => None,
        });
        let landing = |session: &Self| {
            let Some(row) = row else {
                return place(session, laid_out(session)?);
            };
            let index = session.list(id)?.index.borrow();
            let top = f64::from(session.core.scroll_port(id)?.padding[0]) + index.prefix(row)?;
            if index.range_measured(row..row + 1) {
                return place(session, top);
            }
            // The target can stand below the height that is estimated for its row.
            session.reach(id, top)
        };
        // The host's next report would count the heights of unmeasured rows above it again.
        let first = list.mounted_row_indices().next();
        let settled = !list.remeasure
            && self.window_preparation(id).is_none()
            && first
                .zip(row)
                .is_none_or(|(first, row)| list.index.borrow().range_measured(first..row + 1));
        let stands = |at| settled && list.fills_port_at(&list.index.borrow(), at);
        if landing(self).is_none_or(stands) {
            return Ok(());
        }
        let (list, _) = self.window_mut(id).expect("mounted list");
        list.placement.reveal(block == "nearest");
        self.settle_window(id, landing)
    }

    /// The scroller that contains a node, its child around the node, and the node's top in that
    /// child.
    fn scroller_around(&self, mut id: SlotId) -> Option<(SlotId, SlotId, f64)> {
        let mut top = 0.;
        loop {
            let parent = self.core.layout_output(id)?.parent?;
            if self.core.is_scroller(parent) {
                return Some((parent, id, top));
            }
            top += f64::from(self.core.reader_frame(id)?[1]);
            id = parent;
        }
    }
}

impl List {
    /// Whether a smooth reveal reports on its way. AppKit jumps a viewport or more at once.
    pub(super) fn glides_to(&self, start: Option<f64>, offset: f64, port: f32) -> bool {
        let from = start.unwrap_or(self.offset) + self.index.borrow().leading();
        !cfg!(exact_host_appkit) || (offset - from).abs() < f64::from(port)
    }
}
