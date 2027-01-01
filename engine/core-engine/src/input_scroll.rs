//! Scroll and observation handling for `CoreEngine` (split from `input.rs` to stay under the
//! 1,500-line source cap).
use super::*;
use exact_core_plan::lists::WindowTarget;
use exact_plan::EventKind::{Reachend, Reachstart, Scroll, Scrollend};

fn finite(field: &str) -> Option<f64> {
    field.parse::<f64>().ok().filter(|n| n.is_finite())
}

#[derive(Clone, Copy)]
struct ScrollOutcome {
    position: ScrollPosition,
    #[cfg(any(not(exact_native), not(exact_core_product)))]
    scrollend: Option<(u32, bool)>,
}

/// The axis of a scroll action. `left` marks content that continues to the left of its start.
#[derive(Clone, Copy)]
enum Along {
    Column,
    Row { left: bool },
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Mount the destination of a key on the root of a virtual list row.
    /// The display reveals and focuses this node after applying the revision.
    pub fn seek_choice(
        &mut self,
        focused: u32,
        key: &str,
        typing: bool,
        starts: fn(&str, &str) -> bool,
    ) -> Option<u32> {
        if const { SELECT & exact_core_plan::WINDOWS == 0 } {
            return None;
        }
        let (session, slot) = self.mounted_node(focused)?;
        let skip_disabled = !cfg!(exact_android_canvas);
        let (list, at) =
            session.choice_position(slot, key, typing, skip_disabled, starts, |node| {
                use exact_scene::{flag, state, Authored};
                let scene = self.view.scene.snapshot();
                let unavailable = state::HIDDEN
                    | if skip_disabled {
                        state::ARIADISABLED
                    } else {
                        0
                    };
                scene.role(node) == scene.role(focused)
                    && !scene.inert(node)
                    && !scene.display_none(node)
                    && scene
                        .item(node)
                        .is_some_and(|item| item.node.flags & flag::DISABLED == 0)
                    && !scene
                        .row::<Authored>(node)
                        .is_some_and(|(a, _)| a.state & unavailable != 0)
                    && (!typing || scene.name(node).is_some_and(|name| starts(&name, key)))
            })?;
        self.view.forget_frames();
        let session = self.session.as_mut()?;
        let row = session.reveal_position(list, at).ok()??;
        self.view.status.changed(false);
        let reader = session.reader();
        let item = reader.child_order(row).get(0)?;
        reader.number(item)
    }

    /// Read the retained host offset without sending another input.
    #[cfg(any(debug_assertions, not(exact_core_product)))]
    #[doc(hidden)]
    pub fn probe_window_position(&self, node: u32) -> Option<ScrollPosition> {
        let (session, id) = self.mounted_node(node)?;
        let (offset, maximum) = session.observed_window_position(id)?;
        Some(ScrollPosition { offset, maximum })
    }

    /// A desktop host with no pending input can move a buffered list in place.
    #[cfg(not(exact_core_no_std))]
    pub fn move_quiet_window(&mut self, node: u32, offset: f64) -> bool {
        if const { SELECT & WINDOWS == 0 } {
            return false;
        }
        let Some((session, id)) = self.mounted_node(node) else {
            return false;
        };
        let Some((_, maximum)) = session.window_position(id) else {
            return false;
        };
        if self.covers(id, node) || !(0.0..=maximum).contains(&offset) {
            return false;
        }
        let offset = if session.strip_leftward(id) {
            maximum - offset
        } else {
            offset
        };
        let moved = self.session.as_mut().unwrap().move_quiet_window(id, offset);
        if moved {
            self.view.forget_frames();
        }
        moved
    }

    /// Whether a list holds only the rows near its port.
    pub fn holds_window(&self, node: u32) -> bool {
        if const { SELECT & WINDOWS == 0 } {
            return false;
        }
        let mounted = self.mounted_node(node);
        mounted.is_some_and(|(session, id)| session.window_position(id).is_some())
    }

    /// Whether a scroller keeps vertical gestures from the scrollers around it
    /// (`overscroll-behavior-y`).
    pub fn contains_scroll(&self, node: u32) -> bool {
        let extended = self
            .mounted_node(node)
            .and_then(|(session, id)| session.core().reader_extended(id));
        extended.is_some_and(|e| e.overscroll_y() != 0)
    }

    /// Safe scroll-offset interval over which active drag/deceleration frames
    /// need not wake the engine.
    pub fn scroll_quiet_interval(&self, node: u32) -> Option<(f64, f64)> {
        let (session, id) = self.mounted_node(node)?;
        let (kind, _) = self.view.sites.site(session.core(), id)?;
        if kind != Kind::Scroll || session.handler(id, EventKind::Scroll).is_some() {
            return None;
        }
        // An action can ask for the position in the middle of a gesture.
        if self.reads_offsets(node) || session.moves_visible_rows(id) {
            return None;
        }
        if const { SELECT & WINDOWS != 0 } && session.window_position(id).is_some() {
            return Self::host_interval(session, id, session.window_quiet_interval(id)?);
        }
        Some((f64::NEG_INFINITY, f64::INFINITY))
    }

    #[cfg(exact_native)]
    pub fn scroll_coast_interval(&self, node: u32) -> Option<(f64, f64)> {
        let (session, id) = self.mounted_node(node)?;
        Self::host_interval(session, id, session.window_coast_interval(id)?)
    }

    fn host_interval(
        session: &Session<DATA, SELECT>,
        id: SlotId,
        (low, high): (f64, f64),
    ) -> Option<(f64, f64)> {
        if session.strip_leftward(id) {
            let (_, end) = session.window_position(id)?;
            return Some((end - high, end - low));
        }
        Some((low, high))
    }

    /// Resolve one freshly mounted button in a keyed list. A recycled
    /// position alone cannot identify the row the user pressed.
    #[cfg(not(exact_core_no_std))]
    pub fn list_press_target(
        &self,
        owner: u32,
        generation: u32,
        index: usize,
        key: &exact_core_plan::lists::program::RowKey,
    ) -> Option<(u32, u32)> {
        let session = self.session.as_ref()?;
        let reader = session.reader();
        let list = reader.resolve(owner)?;
        if self.slot_generation(list)? != generation || self.covers(list, owner) {
            return None;
        }
        let rows = reader.child_order(list);
        for n in 0..rows.len() {
            let row = rows.get(n)?;
            let children = reader.child_order(row);
            if children.len() != 1 {
                continue;
            }
            let button = children.get(0)?;
            let Some((value, i)) = session.repeated_item(button) else {
                continue;
            };
            if i != index {
                continue;
            }
            let node = reader.number(button)?;
            if !key.matches(value)
                || self.slot_inert(&reader, button)
                || self.view.slot_disabled(&reader, button)
                || self.covers(button, node)
                || session
                    .handler(button, exact_plan::EventKind::Press)
                    .is_none()
            {
                return None;
            }
            return Some((node, self.slot_generation(button)?));
        }
        None
    }

    /// Settle an initial or resized virtualized viewport on its engine owner,
    /// before freezing the revision. No additional host input or action fires.
    pub fn prepare_list_viewports(&mut self) -> Result<(), Verdict> {
        if const { SELECT & exact_core_plan::WINDOWS == 0 } {
            return Ok(());
        }
        // A linked AppKit worker prepares the target window once in place_lists.
        #[cfg(all(exact_native, exact_host_appkit))]
        if self.view.places_lists.is_some() {
            return Ok(());
        }
        let Some(session) = self.session.as_ref() else {
            return Ok(());
        };
        if !self.view.status.has_scene(session.core()) {
            return Ok(());
        }
        for id in session.virtualized_list_slots() {
            self.prepare_list_viewport(id, false)?;
        }
        Ok(())
    }

    /// The same for a host that keeps a list's offset when the end moves above it. `saved`
    /// gives that offset. The rows follow it as the end moves down again, which is no
    /// scroll and fires no handler. A list that opens at its end or follows it
    /// is measured there.
    #[cfg(not(exact_core_no_std))]
    pub fn prepare_list_viewports_at(
        &mut self,
        saved: impl Fn(u32) -> Option<f64>,
    ) -> Result<(), Verdict> {
        if const { SELECT & exact_core_plan::WINDOWS == 0 } {
            return Ok(());
        }
        let lists = match &self.session {
            Some(session) if self.view.status.has_scene(session.core()) => {
                session.virtualized_list_slots()
            }
            _ => return Ok(()),
        };
        for id in lists {
            let session = self.session.as_ref().ok_or(Verdict::Ended)?;
            if let Some(end) = session.display_end(id) {
                self.scroll_window(id, WindowTarget::PrepareEnd, end, &mut Vec::new())?;
                let session = self.session.as_mut().ok_or(Verdict::Ended)?;
                session.finish_display_opening(id);
                continue;
            }
            let saved = self.view.numbers.held(id).and_then(&saved);
            // Start at the target. A pass at the shorter offset could rearm the end event.
            if let Some(at) = saved.and_then(|at| session.window_short_of(id, at)) {
                let target = WindowTarget::Prepare(Some(at));
                self.scroll_window(id, target, at, &mut Vec::new())?;
            } else {
                self.prepare_list_viewport(id, false)?;
            }
        }
        Ok(())
    }

    fn prepare_list_viewport(&mut self, id: SlotId, placing: bool) -> Result<(), Verdict> {
        let session = self.session.as_mut().ok_or(Verdict::Ended)?;
        // Read the initial scrollTop before marking it as a reveal that supersedes the end.
        let mut preparation = session.window_preparation(id);
        if placing {
            #[cfg(exact_host_appkit)]
            session.note_list_top(id);
            preparation = session.list_preparation(id).or(preparation);
        }
        if let Some((offset, target)) = preparation {
            self.scroll_window(id, target, offset, &mut Vec::new())?;
        }
        Ok(())
    }

    /// Leave keyed reveals in the committed command stream. The display
    /// applies them after replacing the rows and owns the scroll offset.
    #[cfg(feature = "display-list-seek")]
    pub fn deliver_list_seeks(&mut self) {
        self.window.display_list_seek = true;
    }

    /// Mount and measure the row that a keyed `scrollIntoView` names, before a host that owns
    /// the live offset moves there. Returns whether a laid-out list has the row.
    #[cfg(feature = "display-list-seek")]
    pub fn mount_list_row(&mut self, args: &[Value]) -> bool {
        let covered = self.covered_lists();
        let Some(session) = self.session.as_mut() else {
            return false;
        };
        // A keyed row names its list and the row around it, so the action's own row is not needed.
        let mounted = crate::host_commands::reveal(session, args, &[], &covered).is_some();
        if mounted {
            self.view.forget_frames();
            self.view.status.changed(false);
        }
        mounted
    }

    /// Read the list anchor after an edit of the rows or the measurement of those in the window.
    #[cfg(not(exact_core_no_std))]
    pub fn display_list_offset(&self, node: u32) -> Option<f64> {
        let (session, id) = self.mounted_node(node)?;
        Some(session.window_position(id)?.0)
    }

    /// The row at an offset of a list, for a host that keeps an offset past the end. Rows in
    /// front of it that are measured move it, and [`Self::display_reading_offset`] follows.
    #[cfg(not(exact_core_no_std))]
    pub fn display_reading_row(&self, node: u32, at: f64) -> Option<(alloc::rc::Rc<str>, f64)> {
        let (session, id) = self.mounted_node(node)?;
        session.reading_row(id, at)
    }

    #[cfg(not(exact_core_no_std))]
    pub fn display_reading_offset(
        &self,
        node: u32,
        row: &(alloc::rc::Rc<str>, f64),
    ) -> Option<f64> {
        let (session, id) = self.mounted_node(node)?;
        session.reading_offset(id, row)
    }

    /// A desktop viewport may have moved since its last report. Apply the difference
    /// between the two displayed revisions to its live offset.
    #[cfg(not(exact_core_no_std))]
    pub fn display_list_shift(&self, node: u32) -> Option<f64> {
        let (session, id) = self.mounted_node(node)?;
        session.list_shift(id)
    }

    /// The first and last rows that a list with `keep-mounted` mounts for its port.
    #[cfg(not(exact_core_no_std))]
    pub fn port_rows(&self, node: u32) -> Option<[u32; 2]> {
        let (session, id) = self.mounted_node(node)?;
        let [first, last] = session
            .port_rows(id)?
            .map(|row| self.view.numbers.held(row));
        first.zip(last).map(Into::into)
    }

    /// Whether a display goes to the end of this list, or of this sideways scroll once its content
    /// is wider than its box.
    #[cfg(not(exact_core_no_std))]
    pub fn display_opens_at_end(&self, node: u32) -> bool {
        let Some((session, id)) = self.mounted_node(node) else {
            return false;
        };
        let plain =
            |site| exact_core_plan::lists::plain_start_end(&self.plan, &self.plan.node(site));
        session.opened_at_end(id) || session.node_site(id).is_some_and(plain)
    }

    /// Resolve a keyed row in the current scene, including an enclosing row
    /// when the same list occurs more than once. A list on the open screen comes before one on
    /// a covered screen. Returns the list, the top and bottom of the row, and the offsets that
    /// show the row at the start and at the end.
    pub fn display_row(
        &self,
        list: &str,
        key: &exact_plan::Value,
        outer: Option<&exact_plan::Value>,
    ) -> Option<(u32, [f64; 2], [f64; 2])> {
        let name = exact_core_plan::ListName {
            id: list,
            covered: &self.covered_lists(),
        };
        let (slot, row, edges) = self.session.as_ref()?.row_edges(name, key, outer)?;
        Some((self.view.numbers.held(slot)?, row, edges))
    }

    /// The same for the row that holds an item which [`Self::seek_choice`] found.
    pub fn display_choice(&self, item: u32) -> Option<(u32, [f64; 2], [f64; 2])> {
        let (session, slot) = self.mounted_node(item)?;
        let (slot, row, edges) = session.choice_edges(slot)?;
        Some((self.view.numbers.held(slot)?, row, edges))
    }

    /// The furthest offset and the content width of a strip that starts at the right.
    pub fn leftward_strip(&self, node: u32) -> Option<[f64; 2]> {
        let (session, id) = self.mounted_node(node)?;
        if !session.strip_leftward(id) {
            return None;
        }
        let (_, most) = session.window_position(id)?;
        Some([
            most,
            most + f64::from(session.core().scroll_port(id)?.width),
        ])
    }

    /// The lists on the screens under the open one.
    pub(crate) fn covered_lists(&self) -> Vec<SlotId> {
        let lists = self.session.as_ref().map(Session::virtualized_list_slots);
        let held = |&slot: &SlotId| self.view.numbers.held(slot);
        let covered = |slot: &SlotId| held(slot).is_some_and(|node| self.covers(*slot, node));
        lists.into_iter().flatten().filter(covered).collect()
    }

    /// A list's logical row count and end tolerance, for a host's native inset rules.
    /// Its placement reaches the host as scene requests (LLP 1172.002.001).
    pub fn list_rows(&self, node: u32) -> Option<exact_core_plan::ListRows> {
        if const { SELECT & exact_core_plan::WINDOWS == 0 } {
            return None;
        }
        let (session, id) = self.mounted_node(node)?;
        session.list_rows(id)
    }

    /// The node around each mounted row of the lists that select their rows, and its place.
    #[cfg(exact_list_text)]
    pub fn row_places(&self) -> impl Iterator<Item = (u32, usize)> + '_ {
        self.session.iter().flat_map(|session| {
            let reader = session.reader();
            session
                .row_places()
                .into_iter()
                .filter_map(move |(slot, at)| Some((reader.number(slot)?, at)))
        })
    }

    /// The paragraphs of some rows, mounted or not (LLP 1252.000 D4).
    #[cfg(exact_list_text)]
    pub fn row_words(
        &self,
        list: u32,
        rows: core::ops::Range<usize>,
        found: &mut dyn FnMut(usize, Vec<exact_core_plan::RowText>),
    ) -> bool {
        self.mounted_node(list)
            .and_then(|(session, list)| session.row_words(list, rows, found))
            .is_some()
    }

    /// Starts to watch the rows of a list for a selection, or with None ends that.
    #[cfg(exact_list_text)]
    pub fn hold_rows(&mut self, list: Option<u32>) {
        self.held_rows = list
            .and_then(|node| self.mounted_node(node))
            .and_then(|(session, list)| session.hold_rows(list));
    }

    /// Whether the held rows still have their items, or None without any.
    #[cfg(exact_list_text)]
    pub fn holds_rows(&mut self) -> Option<bool> {
        let held = self.held_rows.as_mut()?;
        Some(self.session.as_ref().is_some_and(|s| s.holds_rows(held)))
    }

    /// Mark whether subsequent scroll reports come from active user interaction.
    pub fn set_scroll_interactive(&mut self, _active: bool) {
        #[cfg(exact_native)]
        {
            self.view.scroll_live = _active;
        }
    }

    /// Measure each viewport at its intended position before running the planner
    /// (LLP 1172.002.001). A changed request needs a full projection.
    #[cfg(exact_native)]
    pub(crate) fn place_lists(&mut self, offer_end: bool) -> Result<bool, Verdict> {
        if const { !exact_core_plan::PLACES || SELECT & exact_core_plan::WINDOWS == 0 } {
            return Ok(false);
        }
        let (Some(session), Some(pixel)) = (self.session.as_ref(), self.view.places_lists) else {
            // UIKit can leave the offset at zero even when no placement consumer is linked.
            #[cfg(target_os = "ios")]
            self.prepare_list_viewports()?;
            return Ok(false);
        };
        // A later list can refuse measurement. Issue no sequence until
        // every list in this projection has completed preparation.
        let lists = session.virtualized_list_slots();
        for &id in &lists {
            self.prepare_list_viewport(id, true)?;
        }
        let session = self.session.as_mut().ok_or(Verdict::Ended)?;
        let mut moved = false;
        for id in lists {
            moved |= session.publish_list(id, pixel, offer_end);
        }
        Ok(moved)
    }

    /// Apply placement requests to the session's windowed lists: the host consumes
    /// them (LLP 1172.002.001), and `pixel` is its points per physical pixel, or
    /// zero when unknown. A host that does not leaves every list as it reports.
    #[cfg(exact_native)]
    pub fn set_list_placement(&mut self, on: bool, pixel: f64) {
        let pixel = if pixel.is_finite() && pixel > 0. {
            pixel
        } else {
            exact_core_plan::PLACEMENT_PIXEL
        };
        self.view.places_lists = on.then_some(pixel);
    }

    /// A host's answer to a list's placement request, as
    /// `sequence epoch run applied offset cancelled` (LLP 1172.002.001 D2).
    #[cfg(exact_native)]
    fn placed(&mut self, record: Observation, text: &str) -> Verdict {
        if const { !exact_core_plan::PLACES || SELECT & exact_core_plan::WINDOWS == 0 }
            || self.view.places_lists.is_none()
        {
            return Verdict::Dropped;
        }
        let mut fields = text.split(' ');
        let mut next = || finite(fields.next()?);
        let (Some(sequence), Some(epoch), Some(run), Some(applied), Some(offset), Some(cancelled)) =
            (next(), next(), next(), next(), next(), next())
        else {
            return Verdict::Dropped;
        };
        let whole = |n: f64| (0. ..=f64::from(u32::MAX)).contains(&n) && f64::from(n as u32) == n;
        if !whole(sequence) || !whole(epoch) || !whole(run) || !matches!(cancelled, 0. | 1.) {
            return Verdict::Dropped;
        }
        let ack = exact_core_plan::PlacementAck {
            sequence: sequence as u32,
            epoch: epoch as u32,
            run: run as u32,
            applied,
            offset,
            cancelled: cancelled == 1.,
        };
        let Some(session) = self.session.as_mut() else {
            return Verdict::Ended;
        };
        let Some(id) =
            session.shown_target(&self.view.numbers, record.node, record.node_generation)
        else {
            return Verdict::Dropped;
        };
        let mut ack = ack;
        if session.strip_leftward(id) {
            let Some((_, end)) = session.window_position(id) else {
                return Verdict::Dropped;
            };
            ack.offset = end - ack.offset;
            ack.applied = -ack.applied;
        }
        let ack = ack.restore_scene_total(session.list_request(id));
        let (changed, resume) = session.acknowledge_list(id, ack);
        if changed || resume.is_some() {
            self.view.status.changed(false);
        }
        if let Some(offset) = resume {
            if let Err(verdict) =
                self.scroll_window(id, WindowTarget::Prepare(None), offset, &mut Vec::new())
            {
                return verdict;
            }
        }
        Verdict::Accepted
    }

    /// How far a scroller's content has travelled across and down.
    pub(crate) fn travel(
        session: &Session<DATA, SELECT>,
        numbers: &exact_core::scene_names::NodeNumbers,
        id: exact_core::SlotId,
    ) -> [f64; 2] {
        if let Some((at, end)) = session.observed_window_position(id) {
            if !session.lists_across(id) {
                return [0., at];
            }
            if !session.strip_leftward(id) {
                return [at, 0.];
            }
            // Before the first report the index holds estimates, and the frames are laid out.
            let laid_out = session.core().scroll_port(id);
            return [
                laid_out.map_or(end, |port| port.horizontal_maximum) - at,
                0.,
            ];
        }
        let offset = numbers.scroll_offset(id);
        let core = session.core();
        let Some((style, port)) = core.computed_style(id).zip(core.scroll_port(id)) else {
            return [0., offset];
        };
        let horizontal = style.report_across((port.horizontal_maximum, port.maximum));
        #[cfg(not(exact_core_product))]
        let cross = numbers.crossed(id);
        #[cfg(exact_core_product)]
        let cross = 0.;
        if !horizontal {
            [cross, offset]
        } else if style.scrolls_left() {
            [port.horizontal_maximum - offset, cross]
        } else {
            [offset, cross]
        }
    }

    /// The axis of a scalar host observation (LLP 1172.002 E7). A windowed list
    /// reports along its own axis even when a row overflows the other way.
    pub fn reports_scroll_x(&self, node: u32) -> bool {
        let Some((session, id)) = self.mounted_node(node) else {
            return false;
        };
        Self::scroll_axis_x(session, id, || {
            // Quiet scrollers need no axis in the host's feedback table.
            let listens = SELECT & exact_core_plan::SCROLL_ACTIONS != 0
                && (session.handler(id, Scroll).is_some()
                    || session.handler(id, Scrollend).is_some()
                    || session.handler(id, EventKind::Scrollsnapchange).is_some()
                    || Self::swipe_toggle(session, id).is_some());
            listens || self.reads_offsets(node) || session.moves_visible_rows(id)
        })
    }

    pub(crate) fn scroll_axis_x(
        session: &Session<DATA, SELECT>,
        id: SlotId,
        needed: impl FnOnce() -> bool,
    ) -> bool {
        if SELECT & exact_core_plan::WINDOWS != 0 && session.list_total_count(id).is_some() {
            return session.lists_across(id);
        }
        if !needed() {
            return false;
        }
        let core = session.core();
        core.computed_style(id)
            .is_some_and(|style| style.report_across(core.scroll_travel(id).unwrap_or_default()))
    }

    /// Whether `node` is the scroll that shows a row and hides its Delete.
    pub fn hides_delete(&self, node: u32) -> bool {
        let site = |(session, id): (&Session<DATA, SELECT>, SlotId)| session.node_site(id);
        let site = self.mounted_node(node).and_then(site);
        site.is_some_and(|site| {
            exact_core_plan::swipes::is_delete_row(&self.plan, &self.plan.node(site))
        })
    }

    /// The action that hears a row's swipe actions open and close.
    fn swipe_toggle(session: &Session<DATA, SELECT>, id: SlotId) -> Option<exact_plan::ActionsId> {
        let kind = exact_plan::EventKind::Toggle;
        (exact_core_plan::SWIPE_TOGGLES)
            .then(|| session.handler(id, kind))
            .flatten()
    }

    // A scroll or edge action can retire the original row. Hostless input
    // also checks that the target is still interactive before delivery.
    pub(crate) fn rested_target(
        &self,
        node: u32,
        generation: u32,
        hostless: bool,
    ) -> Option<SlotId> {
        let session = self.session.as_ref()?;
        let id = session.shown_target(&self.view.numbers, node, generation)?;
        let blocked = hostless && (self.slot_inert(&session.reader(), id) || self.covers(id, node));
        (!blocked).then_some(id)
    }

    fn scrollend_target(&self, node: u32, generation: u32, hostless: bool) -> Option<SlotId> {
        let id = self.rested_target(node, generation, hostless)?;
        self.session.as_ref()?.handler(id, Scrollend).map(|_| id)
    }

    pub(crate) fn scroll_event(
        &mut self,
        node: u32,
        motion: ScrollMotion,
        command: bool,
        writes: &mut Vec<Write>,
    ) -> Result<Option<ScrollPosition>, Verdict> {
        #[cfg(any(not(exact_native), not(exact_core_product)))]
        let writes_before = writes.len();
        let Some(outcome) = self.scroll(node, motion, None, command, writes)? else {
            return Ok(None);
        };
        #[cfg(any(not(exact_native), not(exact_core_product)))]
        if const { SELECT & exact_core_plan::SCROLL_ACTIONS != 0 } {
            if let Some((generation, mut committed)) = outcome.scrollend {
                let refused_before = self.log.refused.len();
                // Reopening a checkpoint must retain an earlier commit of this scroll.
                let mut settle = |engine: &mut Self, verdict, writes: &[Write]| {
                    if verdict == Verdict::Accepted {
                        committed = true;
                    } else if committed || writes.len() > writes_before {
                        engine.log.refused.truncate(refused_before);
                    } else {
                        return Err(verdict);
                    }
                    Ok(())
                };
                // A host with `scroll-rests` sends `scrollend` itself, once its movement rests.
                let rests = cfg!(feature = "scroll-rests") && !command && !self.authored_test();
                let target = self.scrollend_target(node, generation, true);
                if let Some(id) = target.filter(|_| !rests) {
                    let verdict = self.deliver_action(id, Scrollend, None, writes);
                    settle(self, verdict, writes)?;
                }
                #[cfg(any(not(exact_core_product), exact_swipe_toggles))]
                {
                    let offset = outcome.position.offset;
                    let verdict = self.swipe_rested(node, generation, offset, true, writes);
                    settle(self, verdict, writes)?;
                }
            }
        }
        Ok(Some(outcome.position))
    }

    #[cfg(all(exact_host_appkit, exact_native, not(exact_core_no_std)))]
    fn pending_row_reveal(&self, list: SlotId) -> bool {
        use crate::host_commands::RevealTarget;
        Self::HOST_REVEALS
            && self.window.pending_host_commands.iter().any(|command| {
                let row = match command {
                    HostCommand::Reveal(RevealTarget::Row(row), _) => row,
                    #[cfg(all(exact_native, exact_choice_keys))]
                    HostCommand::Reveal(RevealTarget::Choice(row), _) => row,
                    _ => return false,
                };
                let session = self.session.as_ref().unwrap();
                // A section can stand between the row and its list.
                let parent = |id| session.core().layout_output(id)?.parent;
                core::iter::successors(parent(*row), |&id| parent(id))
                    .find(|&id| session.list_total_count(id).is_some())
                    == Some(list)
            })
    }

    fn scroll(
        &mut self,
        node: u32,
        motion: ScrollMotion,
        native_range: Option<(f64, bool, u64)>,
        command: bool,
        writes: &mut Vec<Write>,
    ) -> Result<Option<ScrollOutcome>, Verdict> {
        let session = self.session.as_ref().ok_or(Verdict::Ended)?;
        let native_maximum = native_range.map(|(maximum, ..)| maximum);
        let reader = session.reader();
        let id = self
            .view
            .numbers
            .resolve(&reader, node)
            .ok_or(Verdict::AppRefused)?;
        let scrolls = matches!(
            self.view.sites.site(session.core(), id),
            Some((Kind::Scroll, _))
        );
        #[cfg(exact_engine_development)]
        let scrolls = scrolls || self.test_scrolls(node);
        if cfg!(exact_text_root) || !scrolls {
            return Err(Verdict::AppRefused);
        }
        if self.covers(id, node) {
            return Err(Verdict::Dropped);
        }
        #[cfg(exact_native)]
        if !self.view.covered_headers.is_empty() {
            let parents =
                core::iter::successors(Some(id), |&slot| reader.get(slot)?.layout?.parent);
            let leaving: Vec<_> = parents
                .filter(|slot| self.view.covered_headers.remove(slot))
                .collect();
            if !leaving.is_empty() {
                let session = self.session.as_mut().ok_or(Verdict::Ended)?;
                let _ = session.set_covered_headers(&leaving, &[]);
            }
        }
        let session = self.session.as_ref().ok_or(Verdict::Ended)?;
        // Handlers are site-static per mounted generation, so skip reader lookups without scrollend.
        #[cfg(any(not(exact_native), not(exact_core_product)))]
        let scrollend_generation = if const { SELECT & exact_core_plan::SCROLL_ACTIONS != 0 }
            && self.hostless_input()
            && (session.handler(id, Scrollend).is_some()
                || Self::swipe_toggle(session, id).is_some())
        {
            Some(self.slot_generation(id).ok_or(Verdict::AppRefused)?)
        } else {
            None
        };
        let outcome = |_engine: &mut Self, position, _moved: bool, _prior_action| {
            #[cfg(exact_visible_visits)]
            if _moved && _engine.scrolls_pane(node) {
                _engine.publish_route_allocations();
            }
            ScrollOutcome {
                position,
                #[cfg(any(not(exact_native), not(exact_core_product)))]
                scrollend: scrollend_generation
                    .filter(|_| _moved)
                    .map(|g| (g, _prior_action)),
            }
        };
        #[cfg(test)]
        if self.tests.seed == Seed::ChildWalk {
            let _ = self.texts(node);
        }
        let apply = |old, max| {
            let at: f64 = match motion {
                ScrollMotion::Start => 0.,
                ScrollMotion::End => max,
                ScrollMotion::By(by) => old + by,
                ScrollMotion::Offset(at) => at,
            };
            at.is_finite().then_some(at).ok_or(Verdict::AppRefused)
        };
        if const { SELECT & exact_core_plan::WINDOWS != 0 } {
            let remeasures = session.window_remeasures(id);
            if let Some((offset, maximum)) = session.observed_window_position(id) {
                let across = session.lists_across(id);
                let left = across && session.strip_leftward(id);
                // Hosts count from the left edge. A window counts from its first key.
                let travel = |offset: f64, maximum: f64| match motion {
                    ScrollMotion::Offset(_) if left => {
                        Ok(native_maximum.unwrap_or(maximum) - apply(offset, maximum)?)
                    }
                    ScrollMotion::By(_) if left => Ok(2. * offset - apply(offset, maximum)?),
                    _ => apply(offset, maximum),
                };
                let mut at = travel(offset, maximum)?;
                let axis = match across {
                    true => Along::Row { left },
                    false => Along::Column,
                };
                #[cfg(exact_native)]
                let reported = at;
                // A window that nobody reads may be reporting a prefetch hint.
                let native = native_range
                    .filter(|_| {
                        (const { SELECT & exact_core_plan::SCROLL_ACTIONS != 0 })
                            && (session.handler(id, Scroll).is_some()
                                || session.handler(id, Scrollend).is_some())
                            || self.reads_offsets(node)
                    })
                    .map(|(limit, _, revision)| {
                        let maximum = if across {
                            limit
                        } else {
                            session.list_report_maximum(id, revision, limit)
                        };
                        ScrollPosition {
                            offset: at.clamp(0., maximum),
                            maximum,
                        }
                    });
                // A report of the previous clip can reach the worker after a keyed
                // reveal mounted its row. The listener still sees the movement, but
                // refilling here would unmount the target before AppKit receives it.
                #[cfg(all(exact_host_appkit, exact_native, not(exact_core_no_std)))]
                if native_maximum.is_some() && self.pending_row_reveal(id) {
                    let Some(shown) = native else { return Ok(None) };
                    self.session
                        .as_mut()
                        .unwrap()
                        .observe_native_offset(id, shown.offset);
                    self.view.forget_frames();
                    let dispatched = self.scroll_action(id, offset, shown, 0., axis, writes)?;
                    let moved = shown.offset != offset;
                    return Ok(Some(outcome(self, shown, moved, dispatched)));
                }
                if let Some(position) = native {
                    at = position.offset;
                }
                #[cfg(exact_native)]
                let places = self.view.places_lists.is_some();
                #[cfg(not(exact_native))]
                let places = false;
                // An absolute command has no host range. Preserve its full
                // request in case measuring the destination grows the list.
                // A host without a range that reports its own scrolling keeps
                // the row under the reader instead.
                let clip = at.clamp(0., native_maximum.unwrap_or(f64::MAX));
                let jump = (command || native_range.is_some())
                    && !remeasures
                    && !across
                    && matches!(motion, ScrollMotion::Offset(_))
                    && session.jumps_past_rows(id, clip.min(maximum) - offset.min(maximum));
                let target = match native_range {
                    Some((limit, completed, _))
                        if cfg!(exact_host_appkit)
                            && limit > 0.
                            && at == limit
                            && session.handler(id, Reachend).is_none()
                            && session.handler(id, Reachstart).is_none() =>
                    {
                        WindowTarget::NativeEnd { completed }
                    }
                    _ if jump => WindowTarget::NativeJump(clip),
                    Some(_) if cfg!(exact_host_appkit) && !places => WindowTarget::NativeClip,
                    _ if matches!(motion, ScrollMotion::End) => WindowTarget::End,
                    _ => WindowTarget::Anchor,
                };
                let shift = native
                    .filter(|_| !jump)
                    .and_then(|_| session.list_shift(id));
                #[cfg_attr(not(exact_native), allow(unused_mut))]
                let mut drawn = 0.;
                let session = self.session.as_mut().ok_or(Verdict::Ended)?;
                // The listener sees the host clip. Only row selection includes
                // the displacement the host has yet to apply.
                #[cfg(exact_native)]
                if let (Some(limit), Some(pixel)) = (native_maximum, self.view.places_lists) {
                    let clip = at;
                    // A drag into added rows is above the gesture's own start.
                    let from = if cfg!(exact_android_canvas) {
                        reported
                    } else {
                        at
                    };
                    at = session.report_list(id, from, limit, self.view.scroll_live, pixel);
                    drawn = at - clip;
                }
                let mut maximum = maximum;
                if remeasures && at > maximum && !matches!(motion, ScrollMotion::End) {
                    // Measure the current rows before clamping a jump to a stale extent.
                    let (window, _) = session.window_position(id).ok_or(Verdict::AppRefused)?;
                    self.scroll_window(id, WindowTarget::Anchor, window, writes)?;
                    let session = self.session.as_ref().ok_or(Verdict::Ended)?;
                    let (offset, measured) = session
                        .observed_window_position(id)
                        .ok_or(Verdict::AppRefused)?;
                    maximum = measured;
                    if native_maximum.is_none() {
                        at = travel(offset, maximum)?;
                    } else if !at.is_finite() {
                        return Err(Verdict::AppRefused);
                    }
                }
                let Some(position) =
                    self.scroll_window(id, target, at.clamp(0., maximum), writes)?
                else {
                    return Ok(None);
                };
                let mut shown = native.unwrap_or(position);
                let session = self.session.as_mut().ok_or(Verdict::Ended)?;
                // A reach action can move the reading row before delivery.
                let moved = shift.and_then(|before| session.list_shift(id).map(|now| now - before));
                if let Some(by) = moved.filter(|&by| by != 0.) {
                    shown.maximum = (shown.maximum + position.maximum - maximum).max(0.);
                    shown.offset = (shown.offset + by).clamp(0., shown.maximum);
                } else if let (Some(_), Some((limit, _, revision))) = (native, native_range) {
                    if jump && position.maximum < maximum.min(shown.maximum) {
                        // Only the part beyond the old estimate belongs to the host.
                        let extra = (shown.maximum - maximum).max(0.);
                        shown.maximum = position.maximum + extra;
                        shown.offset = shown.offset.min(shown.maximum);
                        session.remember_list_jump(id, revision, limit, shown.maximum);
                    }
                }
                if shown.offset != position.offset {
                    session.observe_native_offset(id, shown.offset);
                    self.view.forget_frames();
                }
                let dispatched = self.scroll_action(id, offset, shown, drawn, axis, writes)?;
                let moved = shown.offset != offset;
                return Ok(Some(outcome(self, position, moved, dispatched)));
            }
        }
        let core = session.core();
        let style = core.computed_style(id).ok_or(Verdict::AppRefused)?;
        let travel = core.scroll_travel(id);
        let horizontal = style.report_across(travel.unwrap_or_default());
        // A host reports its adjusted range. For a command or an offset alone,
        // use the reachable overflow and end padding in the published document.
        let maximum = if let Some(maximum) = native_maximum {
            maximum
        } else if let Some((across, down)) = travel {
            if horizontal {
                across
            } else {
                down
            }
        } else {
            let port = core.scroll_port(id).ok_or(Verdict::AppRefused)?;
            let (client, side) = if horizontal {
                (port.width, 1)
            } else {
                (port.height, 2)
            };
            let padding = match style.padding[side] {
                exact_core::style_ir::StyleValue::Length(units) => f64::from(units) / 64.,
                _ => 0.,
            };
            let extent = Self::children_end(session, id, &port, horizontal);
            (extent + padding - f64::from(client)).max(0.)
        };
        #[cfg(exact_engine_development)]
        let bottom = self.authored_test().then(|| {
            let down = if horizontal {
                travel.unwrap_or_default().1
            } else {
                maximum
            };
            Self::authored_bottom(session, id, down)
        });
        #[cfg(exact_engine_development)]
        let maximum = match bottom {
            Some((_, end)) if native_maximum.is_none() && !horizontal => end,
            _ => maximum,
        };
        // Hosts count from the left edge of the content. The engine keeps the distance from the
        // start, which is the right edge where the content continues to the left.
        let left = horizontal && style.scrolls_left();
        drop(style);
        let flip = |at: f64| if left { maximum - at } else { at };
        let (previous, last_reported) = self.view.numbers.scroll_offsets(id);
        let next = apply(flip(previous), maximum)?;
        let ends = matches!(motion, ScrollMotion::Start | ScrollMotion::End);
        let next = if ends { flip(next) } else { next };
        let shown = next.clamp(0.0, maximum);
        let offset = flip(shown);
        // A host can rest on the whole pixel after a fractional end.
        let elastic = next < 0. || next >= maximum + 1.;
        let reported = if const { SELECT & exact_core_plan::SCROLL_ACTIONS != 0 }
            && native_maximum.is_some()
            && !horizontal
            && elastic
            && session.handler(id, Scroll).is_some()
        {
            next
        } else {
            offset
        };
        #[cfg(exact_engine_development)]
        if let (Some(dev), Some((document, end))) = (self.inspect.dev.as_mut(), bottom) {
            // The action can resize the content before the next layout.
            let down = if horizontal {
                self.view.numbers.crossed(id)
            } else {
                offset
            };
            dev.drag_axes.insert(
                id,
                crate::development::authored_scroll::Drag::new(horizontal, document, down, end),
            );
        }
        self.view.numbers.remember_offsets(id, offset, reported);
        if previous != offset {
            self.view.forget_frames();
            if session.moves_visible_rows(id) {
                self.view.status.scrolled(session.core());
            }
        }
        let observed = ScrollPosition {
            offset: reported,
            maximum,
        };
        let axis = if horizontal {
            Along::Row { left }
        } else {
            Along::Column
        };
        let prior_action = self.scroll_action(id, last_reported, observed, 0., axis, writes)?;
        let position = ScrollPosition {
            offset: shown,
            maximum,
        };
        // A drag along the other axis alone leaves the last report unset.
        let crossed = cfg!(not(exact_core_product)) && last_reported.is_nan();
        let moved = previous != offset || crossed;
        Ok(Some(outcome(self, position, moved, prior_action)))
    }

    /// Where the children of a scroller end, from the start of its port.
    pub(crate) fn children_end(
        session: &exact_core_plan::Session<DATA, SELECT>,
        id: SlotId,
        port: &exact_core::layout_seam::ScrollPort,
        horizontal: bool,
    ) -> f64 {
        let core = session.core();
        let origin = if horizontal { port.left } else { port.top };
        let order = session.reader().child_order(id);
        let mut extent = 0.0_f64;
        for child in (0..order.len()).filter_map(|i| core.layout_output(order.get(i)?)) {
            let r = child.rect;
            let edge = if horizontal {
                r.x + r.width
            } else {
                r.y + r.height
            };
            extent = extent.max(f64::from(edge) / 64. - f64::from(origin));
        }
        extent
    }

    fn scroll_action(
        &mut self,
        id: SlotId,
        previous: f64,
        position: ScrollPosition,
        // The displacement a translating host draws beyond its offset.
        drawn: f64,
        axis: Along,
        writes: &mut Vec<Write>,
    ) -> Result<bool, Verdict> {
        if const { SELECT & exact_core_plan::SCROLL_ACTIONS == 0 } || previous == position.offset {
            return Ok(false);
        }
        let session = self.session.as_ref().ok_or(Verdict::Ended)?;
        let Some(handler) = session.handler_row(id, Scroll) else {
            return Ok(false);
        };
        let horizontal = !matches!(axis, Along::Column);
        #[allow(unused_mut)]
        let (mut left, mut top) = match axis {
            // CSSOM View counts down from 0 where the content continues to the left.
            Along::Row { left: true } => (0. - position.offset, 0.),
            Along::Row { left: false } => (position.offset, 0.),
            Along::Column => (0., position.offset),
        };
        #[cfg(not(exact_core_product))]
        match horizontal {
            true => top += self.view.numbers.crossed(id),
            false => left += self.view.numbers.crossed(id),
        }
        let (x, y) = (Value::Number(left), Value::Number(top));
        // Contract accepts the two offsets and an optional trailing ScrollEvent.
        let params = self.plan.action(handler.action).params.len;
        let record = if params.checked_sub(handler.args.len) == Some(3) {
            let port = session.core().scroll_port(id).ok_or(Verdict::Dropped)?;
            let (w, h) = (f64::from(port.width), f64::from(port.height));
            // The index measures from the first key, even when scrollLeft is negative.
            let page = if horizontal { w } else { h };
            let shown = if cfg!(exact_native) {
                (position.offset + drawn).max(0.)
            } else {
                position.offset
            };
            let (key, within) = session
                .first_visible_row(id, shown, page)
                .unwrap_or((Value::NONE, 0.));
            Some(Value::record(alloc::vec![
                Value::Number(left),
                Value::Number(top),
                Value::Number(if horizontal { w + position.maximum } else { w }),
                Value::Number(if horizontal { h } else { h + position.maximum }),
                Value::Number(w),
                Value::Number(h),
                key,
                Value::Number(within),
            ]))
        } else {
            None
        };
        let verdict = match record {
            Some(record) => self.deliver_action_args(id, Scroll, &[x, y, record], writes),
            None => self.deliver_action_args(id, Scroll, &[x, y], writes),
        };
        match verdict {
            Verdict::Accepted => Ok(true),
            other => Err(other),
        }
    }

    #[inline(never)]
    fn scroll_window(
        &mut self,
        id: SlotId,
        mut target: WindowTarget,
        mut offset: f64,
        writes: &mut Vec<Write>,
    ) -> Result<Option<ScrollPosition>, Verdict> {
        let first_write = writes.len();
        let mut initial = None;
        let sample = if const { SELECT & exact_core_plan::TIMERS != 0 }
            && !self.plan.component_def_timers.is_empty()
        {
            self.sample_turn_clock()
        } else {
            None
        };
        for _ in 0..10_000 {
            let session = self.session.as_mut().unwrap();
            let frame = session
                .measure_window_at(id, offset, target, sample)
                .map_err(|error| {
                    use exact_core::{CoreFault, CoreVerdict, RefusalCause};
                    use exact_core_plan::ActionError;
                    let reason = match error {
                        ActionError::Core(CoreVerdict::Refused(RefusalCause::Fault(f))) => {
                            refusal::Reason::Named(match f {
                                CoreFault::IntegerOverflow => "list.extent-range",
                                CoreFault::LayoutRefused(k) => k.key(),
                                _ => "list.window-layout",
                            })
                        }
                        ActionError::Core(_) => refusal::Reason::Named("list.window-layout"),
                        _ => refusal::Reason::delivery(None, error).0,
                    };
                    self.log.refused.push((self.recorded(), reason));
                    Verdict::CommitRefused
                })?;
            // A window can move within the mounted rows without a scene edit.
            self.view.forget_frames();
            let session = self.session.as_ref().unwrap();
            session.forget_quiet_rows(id);
            self.view.status.scrolled(session.core());
            if let Some(kind) = frame.edge {
                if matches!(target, WindowTarget::NativeClip) {
                    target = WindowTarget::Anchor;
                }
                let repeated = initial.is_some();
                let before = initial.get_or_insert_with(|| {
                    let action = session.handler(id, kind).expect("edge receiver");
                    self.plan
                        .action(action)
                        .writes
                        .iter()
                        .filter_map(|row| {
                            let slot = self.plan.write(row).slot;
                            Some((slot, session.slot(slot)?.clone()))
                        })
                        .collect::<alloc::collections::BTreeMap<_, _>>()
                });
                let verdict = self.deliver_action(id, kind, None, writes);
                if repeated {
                    writes.truncate(first_write);
                    let session = self.session.as_ref().unwrap();
                    for (&slot, old) in before.iter() {
                        let current = session.slot(slot).expect("live root slot");
                        if old != current {
                            let after = journal::write(&self.plan, slot, current);
                            if after.value != journal::write(&self.plan, slot, old).value {
                                writes.push(after);
                            }
                        }
                    }
                }
                if verdict != Verdict::Accepted {
                    self.session.as_mut().unwrap().rearm_window(id, kind);
                    return Err(verdict);
                }
            }
            let session = self.session.as_ref().unwrap();
            let Some((corrected, maximum)) = session.window_position(id) else {
                return Ok(None);
            };
            let next = match target {
                WindowTarget::End
                | WindowTarget::PrepareEnd
                | WindowTarget::NativeEnd { completed: true } => maximum,
                // Once measured, accept the anchor's subpixel end adjustment.
                WindowTarget::NativeClip | WindowTarget::NativeEnd { .. } if !frame.measured => {
                    offset.min(maximum)
                }
                // Re-clamp the absolute request until the measured end covers it
                // within the list's own follow tolerance.
                WindowTarget::Prepare(Some(top)) => {
                    let requested = top.clamp(0., maximum);
                    let slack = session.list_rows(id).map_or(0., |p| p.end_slack);
                    if frame.measured && corrected == maximum && maximum - requested < slack {
                        maximum
                    } else {
                        requested
                    }
                }
                _ => corrected.clamp(0., maximum),
            };
            if frame.edge.is_none()
                && frame.measured
                && next == frame.offset
                && maximum == frame.maximum
            {
                return Ok(Some(ScrollPosition {
                    offset: next,
                    maximum,
                }));
            }
            offset = next;
        }
        self.log.refused.push((
            self.recorded(),
            refusal::Reason::Named("list.window-settlement"),
        ));
        Err(Verdict::AppRefused)
    }

    // Both the image companion and the normal scene validate the displayed target
    // before arriving here. The final scroll action can itself retire that target.
    pub(crate) fn report_scroll(
        &mut self,
        record: Observation,
        text: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let (offset, maximum) = match text.split_once('/') {
            Some((value, range)) => {
                let Some(maximum) = finite(range).filter(|m| *m >= 0.) else {
                    return Verdict::Dropped;
                };
                (value, Some(maximum))
            }
            None => (text, None),
        };
        let Some(offset) = finite(offset) else {
            return Verdict::Dropped;
        };
        let completed = record.phase == exact_scene::Phase::Completed as u32;
        let range = maximum.map(|limit| (limit, completed, record.revision));
        let motion = ScrollMotion::Offset(offset);
        match self.scroll(record.node, motion, range, false, writes) {
            Ok(Some(_)) => {}
            Ok(None) => return Verdict::Accepted,
            Err(Verdict::CommitRefused) => return Verdict::CommitRefused,
            Err(_) => return Verdict::Dropped,
        }
        if const { SELECT & exact_core_plan::SCROLL_ACTIONS != 0 } && completed {
            let (node, generation) = (record.node, record.node_generation);
            if let Some(id) = self.scrollend_target(node, generation, false) {
                let verdict = self.deliver_action(id, Scrollend, None, writes);
                if verdict != Verdict::Accepted {
                    return verdict;
                }
            }
            #[cfg(any(not(exact_core_product), exact_swipe_toggles))]
            return self.swipe_rested(node, generation, offset, false, writes);
        }
        Verdict::Accepted
    }

    pub(super) fn observed(
        &mut self,
        record: Observation,
        value: &[u8],
        writes: &mut Vec<Write>,
    ) -> Verdict {
        use exact_scene::{Observed, Phase};
        let is_scroll = Observed::of(record.kind) == Some(Observed::Scroll);
        // A placement answer can follow the publication the host still shows.
        #[cfg(exact_native)]
        let is_scroll = is_scroll
            || (SELECT & exact_core_plan::WINDOWS != 0
                && Observed::of(record.kind) == Some(Observed::Placement));
        let shown = {
            let scene = self.view.scene.snapshot();
            // While the worker prepares a new publication the host can still
            // scroll the acknowledged one. Earlier revisions have been retired.
            let rev_ok = record.revision == scene.header.revision
                || (is_scroll
                    && record.revision != 0
                    && record.revision == self.view.status.acknowledged_revision());
            rev_ok
                && scene
                    .item(record.node)
                    .is_some_and(|item| item.node.generation == record.node_generation)
        };
        if !shown || self.view.status.recovering() {
            return Verdict::Dropped;
        }
        let Ok(text) = exact_engine_api::observation_text(record, value) else {
            return Verdict::Dropped;
        };
        match (Observed::of(record.kind), Phase::of(record.phase)) {
            #[cfg(exact_native)]
            (Some(Observed::Composition | Observed::Value), Some(phase))
                if self.receiver.captured || self.view.sites.field_policy =>
            {
                self.field_observation(record, phase, text, value, writes)
            }
            (Some(Observed::Composition | Observed::Value), Some(phase)) => {
                if !self
                    .view
                    .scene
                    .snapshot()
                    .item(record.node)
                    .is_some_and(|item| item.node.flags & exact_scene::flag::EDITABLE != 0)
                {
                    return Verdict::Dropped;
                }
                if (Observed::of(record.kind) == Some(Observed::Composition)
                    && matches!(phase, Phase::Began | Phase::Changed))
                    || phase == Phase::Cancelled
                {
                    Verdict::Accepted
                } else {
                    self.dispatch(
                        &mut Event::Text {
                            node: record.node,
                            text: text.into(),
                        },
                        writes,
                    )
                }
            }
            (Some(Observed::Focus), Some(_))
            | (Some(Observed::Navigation | Observed::Scroll), Some(Phase::Cancelled)) => {
                Verdict::Accepted
            }
            (Some(Observed::Navigation), Some(Phase::Completed)) if self.plan.router.is_some() => {
                self.back(writes)
            }
            (Some(Observed::Navigation), Some(_)) => Verdict::Accepted,
            (Some(Observed::Scroll), Some(_)) => self.report_scroll(record, text, writes),
            #[cfg(exact_native)]
            (Some(Observed::Placement), Some(_)) if SELECT & exact_core_plan::WINDOWS != 0 => {
                self.placed(record, text)
            }
            _ => Verdict::Dropped,
        }
    }
}

/// A list's outstanding placement request as its scene row (LLP 1172.002.001).
#[cfg(exact_native)]
pub(crate) fn placement_row<const SELECT: u32>(
    sides: &mut exact_scene::Sides,
    node: u32,
    kind: Kind,
    core: &exact_core_plan::paint::Reader<'_>,
    id: SlotId,
) {
    use exact_core_plan::PlacementPayload;
    use exact_scene::ScrollPlacement;
    if const { !exact_core_plan::PLACES || SELECT & exact_core_plan::WINDOWS == 0 }
        || kind != Kind::Scroll
    {
        return;
    }
    let Some(row) = core.list_request(id) else {
        return;
    };
    let (kind, run, total) = match row.payload {
        PlacementPayload::End => (0, 0, 0.),
        PlacementPayload::Follow { run, total } => (0, run, total as f32),
        PlacementPayload::Delta { run, total } => {
            (1 + u32::from(core.list_counts(id)), run, total as f32)
        }
    };
    let total = if core.list_across(id) && core.computed_style(id).is_some_and(|s| s.scrolls_left())
    {
        -total
    } else {
        total
    };
    let placement = ScrollPlacement::new(node, row.sequence, row.input_epoch, kind, run, total);
    crate::publication::side(sides, placement);
}

#[cfg(all(test, exact_native))]
#[path = "scroll_input_tests.rs"]
mod tests;
