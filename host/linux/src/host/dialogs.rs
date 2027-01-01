//! What a dialog does with the focus and with a press outside it, and where Tab goes on when the
//! focused element cannot keep the focus (LLP 1271.005 D2).
use super::focus::Mount;
use super::*;

#[derive(Default)]
pub(super) struct Dialogs {
    open: Vec<Opening>,
    serial: u64,
    /// The dialog that the current press began outside.
    pub(super) outside: Option<String>,
    /// The dialogs that actions closed since the last frame, by `id`.
    pub(super) closed: Vec<String>,
    /// The box that holds the topmost alert's buttons.
    pub(super) actions: Option<u32>,
    /// While nothing has the focus: where Tab starts.
    start: Option<Spot>,
}

/// An element that has or had the focus, and its place in the page.
#[derive(Clone, Copy)]
pub(super) struct Spot {
    focus: Mount,
    /// The element itself. Once it has gone, the last one left of those before it in reading
    /// order.
    at: u32,
}

struct Opening {
    id: String,
    before: Option<Spot>,
    serial: u64,
}

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    /// An opened dialog takes the focus. A closed one returns it.
    pub(super) fn follow_dialogs(&mut self) {
        let top = self.companion.open_modals.last();
        if top.is_none() && self.dialogs.is_none() {
            return;
        }
        let mut dialogs = self.dialogs.take().unwrap_or_default();
        let row = top.and_then(|id| self.snapshot.item(self.companion.dialog(id)?));
        dialogs.actions = row.and_then(|item| {
            let last = self.snapshot.item(*item.children.last()?)?.node;
            let [_, part] = self.engine.dialog_facts(last.node, last.generation);
            (part.as_deref() == Some("actions")).then_some(last.node)
        });
        let now = &self.companion.open_modals;
        // Surviving openings stay in order. If a covered one closes, the next
        // survivor inherits its return focus without losing its own identity.
        let mut kept = 0;
        let mut restore = None;
        dialogs.open.retain_mut(|opening| {
            if now.get(kept) != Some(&opening.id) {
                restore.get_or_insert(opening.before);
                return false;
            }
            if let Some(before) = restore.take() {
                opening.before = before;
            }
            kept += 1;
            true
        });
        let opened = &now[kept..];
        let returns = restore.is_some();
        let here = || self.focus.and_then(|node| self.spot(node));
        let mut spot = restore.unwrap_or_else(|| here().or(dialogs.start));
        // Returning the focus does not scroll the page (HTML, "close the dialog").
        let entered = !opened.is_empty();
        // A new opening needs a frame even if the focus and stack names stayed the same.
        self.stale |= entered;
        for id in opened {
            dialogs.serial += 1;
            dialogs.open.push(Opening {
                id: id.clone(),
                before: spot,
                serial: dialogs.serial,
            });
            let dialog = self.companion.dialog(id);
            let stop = dialog.and_then(|dialog| self.first_stop(dialog));
            spot = stop.and_then(|stop| self.spot(stop));
        }
        self.dialogs = Some(dialogs);
        if !returns && !entered {
            return;
        }
        let focus = spot.filter(|spot| self.mount(spot.at) == Some(spot.focus));
        let focus = focus.map(|spot| spot.at).filter(|&id| self.focusable(id));
        if focus != self.focus {
            self.set_focus(focus);
            if let Some(node) = self.focus.filter(|_| entered) {
                self.reveal(node);
            }
        }
        if self.focus.is_none() {
            self.start_tab_at(spot);
        }
    }

    fn spot(&self, node: u32) -> Option<Spot> {
        let focus = self.mount(node)?;
        Some(Spot { focus, at: node })
    }

    pub(super) fn start_tab_at(&mut self, spot: Option<Spot>) {
        if spot.is_some() || self.dialogs.is_some() {
            self.dialogs.get_or_insert_default().start = spot;
        }
    }

    /// The element that Tab starts from while nothing has the focus, and whether it is the one
    /// that had the focus.
    pub(super) fn tab_start(&self) -> Option<(u32, bool)> {
        let spot = self.dialogs.as_ref()?.start?;
        Some((spot.at, self.mount(spot.at) == Some(spot.focus)))
    }

    /// Whether the page lets `node` have the focus. The summary of a closed section takes it from
    /// what is inside ([`Host::leave_closed`]).
    fn focusable(&self, node: u32) -> bool {
        self.enabled(node)
            && !self.companion.authored_inert(&self.snapshot, node)
            && (self.displayed(node) || self.opener(node).is_some_and(|b| self.enabled(b)))
    }

    /// Before a revision is applied, move each spot whose element it removes. Returns the spot
    /// of the focus.
    pub(super) fn keep_spots(&mut self) -> Option<Spot> {
        let mut focus = self.focus.and_then(|node| self.spot(node));
        let mut dialogs = self.dialogs.take();
        let stays = |node: u32| {
            let old = self.mount(node);
            old.is_some_and(|(_, old)| self.engine.node_generation(node) == Some(old))
        };
        let mut order = None;
        let held = dialogs.iter_mut().flat_map(|dialogs| {
            let opened = dialogs.open.iter_mut().map(|opening| &mut opening.before);
            opened.chain([&mut dialogs.start])
        });
        for slot in held.chain([&mut focus]) {
            let Some(spot) = slot.as_mut().filter(|spot| !stays(spot.at)) else {
                continue;
            };
            let order = order.get_or_insert_with(|| self.snapshot.all_reading_order());
            let end = order.iter().position(|&node| node == spot.at);
            let mut before = order[..end.unwrap_or(0)].iter().rev();
            match before.find(|&&node| stays(node)) {
                Some(&node) => spot.at = node,
                None => *slot = None,
            }
        }
        self.dialogs = dialogs;
        focus
    }

    /// Take the focus from an element that the page no longer lets have it, and keep its place as
    /// the start for Tab (HTML, "focus fixup step").
    pub(super) fn fix_focus(&mut self, spot: Spot) {
        if self.focus == Some(spot.focus.0)
            && !(self.mount(spot.focus.0) == Some(spot.focus) && self.focusable(spot.focus.0))
        {
            self.set_focus(None);
            self.start_tab_at(Some(spot));
        }
    }

    /// Tab starts at the top of another page. A dialog that stays open can still return the focus
    /// to an element that is there.
    pub(super) fn leave_places(&mut self) {
        let mut dialogs = self.dialogs.take();
        if let Some(dialogs) = &mut dialogs {
            dialogs.start = None;
            for opening in &mut dialogs.open {
                let stands = |spot: &Spot| self.mount(spot.at) == Some(spot.focus);
                opening.before = opening.before.filter(stands);
            }
        }
        self.dialogs = dialogs;
    }

    /// A dialog that `old` opened returns the focus to `next`.
    #[cfg(feature = "focus-groups")]
    pub(super) fn return_to(&mut self, old: Mount, next: Mount) {
        let opened = self.dialogs.iter_mut().flat_map(|d| &mut d.open);
        for before in opened.filter_map(|opening| opening.before.as_mut()) {
            if before.focus == old {
                *before = Spot {
                    focus: next,
                    at: next.0,
                };
            }
        }
    }

    /// An action can open or close a dialog and then move the focus to `node`. The
    /// dialog must first keep the focus that it returns, or return it. Returns whether
    /// `node` can take the focus: not when it is disabled, in a closed dialog, or behind
    /// an open one.
    pub(super) fn enter_dialog(&mut self, node: u32) -> bool {
        if !self.enabled(node) {
            return false;
        }
        self.show_dialogs();
        let open = &self.companion.open_modals;
        let closed = std::iter::successors(Some(node), |&id| self.snapshot.parent(id))
            .any(|id| self.companion.closed_dialog(id));
        if closed {
            return false;
        }
        if let Some(id) = open.last() {
            let dialog = self.companion.dialog(id);
            if dialog.is_none_or(|dialog| node != dialog && !self.inside(node, dialog)) {
                // A dialog that has just opened returns the focus to `node`.
                return self
                    .dialogs
                    .as_ref()
                    .is_none_or(|d| d.open.iter().all(|kept| kept.id != *id));
            }
        }
        self.follow_dialogs();
        true
    }

    pub(super) fn note_closed(&mut self, id: &str) {
        if self.companion.open_modals.iter().any(|open| open == id) {
            self.dialogs
                .get_or_insert_default()
                .closed
                .push(id.to_owned());
        }
    }

    /// A dialog that an action closed and opened again is a new opening: it takes the focus
    /// anew.
    pub(super) fn note_opened(&mut self, id: &str) {
        let Some(dialogs) = &mut self.dialogs else {
            return;
        };
        if !dialogs.closed.iter().any(|closed| closed == id) {
            return;
        }
        if let Some(open) = dialogs.open.iter_mut().find(|open| open.id == id) {
            open.id.clear();
        }
    }

    /// Resolve a dialog by its authored id, ignoring any matching testId.
    pub fn dialog_node(&self, id: &str) -> Option<u32> {
        self.companion.dialog(id)
    }

    /// A dialog can close and reopen without replacing its scene node.
    pub fn dialog_openings(&self) -> impl Iterator<Item = (&str, u64)> {
        self.dialogs
            .iter()
            .flat_map(|d| &d.open)
            .map(|o| (o.id.as_str(), o.serial))
    }

    pub(super) fn dialog_opening(&self, id: &str) -> Option<u64> {
        self.dialog_openings()
            .find_map(|(name, serial)| (name == id).then_some(serial))
    }

    pub fn request_dialog_close(&mut self, node: u32, opening: u64) -> Result<(), String> {
        let Some(top) = self.dialogs.as_ref().and_then(|d| d.open.last()) else {
            return Ok(());
        };
        if top.serial == opening
            && self.dialog_node(&top.id) == Some(node)
            && self.companion.open_modals.last() == Some(&top.id)
        {
            self.back()?;
        }
        Ok(())
    }

    /// The field marked `autofocus`, or the first control, in reading order.
    fn first_stop(&self, dialog: u32) -> Option<u32> {
        let takes = |&node: &u32| {
            #[cfg(feature = "pages")]
            if self.no_room(node) {
                return false;
            }
            let flags = self.snapshot.item(node).map_or(0, |item| item.node.flags);
            let meta = self.companion.node(node);
            flags & flag::DISABLED == 0
                && (flags & (flag::FOCUSABLE | flag::EDITABLE) != 0 || self.text_action(node))
                && self.inside(node, dialog)
                && self.displayed(node)
                && !self.companion.authored_inert(&self.snapshot, node)
                && !meta.is_some_and(|m| m.negative_tab_index())
        };
        let order = self.snapshot.all_reading_order();
        let stops: Vec<u32> = order.iter().copied().filter(takes).collect();
        let wanted = |&&node: &&u32| {
            let field = self.companion.node(node);
            field.is_some_and(|m| m.preferences.as_ref().is_some_and(|p| p.autofocus))
        };
        stops.iter().find(wanted).or(stops.first()).copied()
    }

    /// Whether `closedby` lets a person close the dialog by `way`, which is
    /// `any` for a press outside it and `closerequest` for Escape.
    pub(super) fn dismissible(&self, id: &str, way: &str) -> bool {
        let row = self
            .companion
            .dialog(id)
            .and_then(|node| self.snapshot.item(node));
        let rule = row.and_then(|item| {
            let node = item.node;
            let [rule, _] = self.engine.dialog_facts(node.node, node.generation);
            rule
        });
        match rule.as_deref() {
            Some("none") => false,
            Some("any") => true,
            _ => way == "closerequest",
        }
    }

    pub(super) fn press_outside(&mut self, x: f32, y: f32) {
        let outside = self.outside(x, y);
        if let Some(dialogs) = &mut self.dialogs {
            dialogs.outside = outside;
        }
    }

    /// Close the dialog that the whole press was outside of.
    pub(super) fn release_outside(&mut self, x: f32, y: f32) -> Result<(), String> {
        match self.dialogs.as_mut().and_then(|d| d.outside.take()) {
            Some(id) if self.outside(x, y).as_ref() == Some(&id) => self.close_dialog(&id, true),
            _ => Ok(()),
        }
    }

    fn outside(&self, x: f32, y: f32) -> Option<String> {
        let card = self.presented.as_ref()?.card?;
        let top = self.companion.open_modals.last()?;
        let inside = card.contains(x.floor() as i32, y.floor() as i32);
        (!inside && self.dismissible(top, "any")).then(|| top.clone())
    }
}
