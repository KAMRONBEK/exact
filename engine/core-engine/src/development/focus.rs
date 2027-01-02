//! Keyboard focus in an authored test (LLP 1172.025.000).
use super::*;
use exact_scene::flag::{DISABLED, FOCUSABLE};
use exact_schema::PropId;

#[derive(Clone, Default)]
pub(super) struct Autofocus {
    epoch: Option<u64>,
    mounted: BTreeSet<Mount>,
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    pub(super) fn focus_mount(&self, id: SlotId) -> Option<Mount> {
        let session = self.session.as_ref()?;
        let (kind, _) = self.view.sites.site(session.core(), id)?;
        self.focusable_mount(id)?;
        let row = session.reader().get(id)?;
        let props = &row.properties;
        let mut flags = kind.flags();
        if props
            .string(StringProperty::Href)
            .is_some_and(|s| !s.with_str(str::is_empty))
        {
            flags |= FOCUSABLE;
        }
        if let Some(columns) = self.admitted.links().columns {
            flags = (columns.flags)(props, flags, [FOCUSABLE, DISABLED]);
        }
        (flags & FOCUSABLE != 0).then(|| mount(&row, &session.style_reader()))
    }

    fn live_focus(&self) -> Option<Mount> {
        let target = self.inspect.dev.as_ref()?.focused?;
        (self.focus_mount(target.0) == Some(target)).then_some(target)
    }

    /// A replacement in the same slot cannot inherit the previous node's focus.
    pub fn authored_focus(&self) -> Option<u32> {
        self.focused_node().map(|(_, node)| node)
    }

    fn focused_node(&self) -> Option<(SlotId, u32)> {
        let (id, _) = self.live_focus()?;
        let node = self
            .view
            .numbers
            .held(id)
            .or_else(|| self.session.as_ref()?.reader().number(id))?;
        Some((id, node))
    }

    pub(crate) fn authored_key(
        &mut self,
        node: u32,
        key: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        if !self.authored_test() || key.is_empty() || key.len() > MAX_NATIVE_KEY_BYTES {
            return Verdict::AppRefused;
        }
        let Some((id, _)) = self.focused_node().filter(|&(_, n)| n == node) else {
            return Verdict::Dropped;
        };
        let (key, record) = crate::carried::keyboard_event(key, None);
        let session = self.session.as_mut().unwrap();
        // The answer to an earlier key says nothing about this one.
        session.drain_named_commands("preventDefault");
        let facts = session.key_facts(Some(id), 0);
        let event = (key.to_owned(), exact_core_plan::with_facts(record, facts));
        let mut route = self.key_route(id).into_iter().peekable();
        if route.peek().is_none() {
            return self.deliver_key(id, EventKind::Key, event, writes);
        }
        let target = self.key_target(id);
        for (slot, kind) in route {
            let verdict = self.deliver_key(slot, kind, event.clone(), writes);
            // As on iOS and macOS, a handler that removes or disables the element ends the route.
            if verdict != Verdict::Accepted
                || self.key_target(id) != target
                || self.session.as_ref().is_some_and(|s| s.stopped_key())
            {
                return verdict;
            }
        }
        Verdict::Accepted
    }

    /// The mount that takes a key, while it is neither disabled nor inert.
    fn key_target(&self, id: SlotId) -> Option<Mount> {
        let session = self.session.as_ref()?;
        let reader = session.reader();
        if self.view.slot_disabled(&reader, id) || self.slot_inert(&reader, id) {
            return None;
        }
        Some(mount(&reader.get(id)?, &session.style_reader()))
    }

    /// The handlers that hear a key: `keycapture` from the outside in, then `keydown` from
    /// the focused element out, up to the open dialog.
    fn key_route(&self, id: SlotId) -> Vec<(SlotId, EventKind)> {
        let session = self.session.as_ref().expect("focused element");
        let reader = session.reader();
        let (mut capture, mut bubble) = (Vec::new(), Vec::new());
        let mut listen = true;
        reader.ancestor(id, |slot| {
            if !self.view.slot_disabled(&reader, slot) {
                if session.handler(slot, EventKind::Keycapture).is_some() {
                    capture.push((slot, EventKind::Keycapture));
                }
                if let Some(action) = session.handler(slot, EventKind::Key).filter(|_| listen) {
                    bubble.push((slot, EventKind::Key));
                    listen = self.view.sites.bubbling_keys().contains(&action);
                }
            }
            self.view.is_active_modal_slot(&reader, slot)
        });
        capture.reverse();
        capture.extend(bubble);
        capture
    }

    pub(super) fn transfer_focus(
        &mut self,
        target: Option<Mount>,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        if self.inspect.dev.as_ref().unwrap().focused == target {
            return Verdict::Accepted;
        }
        let from = self.live_focus().map(|(id, _)| id);
        if let Some(old) = from {
            let next = target.map(|t| t.0);
            let verdict = self.dispatch_focus(old, false, next, writes, Verdict::Accepted);
            if verdict != Verdict::Accepted {
                return verdict;
            }
            // Blur can remove or disable the requested destination.
            if target.is_some_and(|t| self.focus_mount(t.0) != Some(t)) {
                self.inspect.dev.as_mut().unwrap().focused = None;
                return Verdict::Accepted;
            }
        }
        self.inspect.dev.as_mut().unwrap().focused = None;
        if let Some((id, _)) = target {
            let verdict = self.dispatch_focus(id, true, from, writes, Verdict::Accepted);
            if verdict != Verdict::Accepted {
                return verdict;
            }
        }
        self.inspect.dev.as_mut().unwrap().focused = target;
        Verdict::Accepted
    }

    /// Move the focus to a control before an edit, as a person does. Gives a verdict if the edit
    /// cannot follow. A control that takes no edit keeps its own refusal and gets no focus.
    pub(crate) fn authored_edit_focus(
        &mut self,
        event: &Event,
        writes: &mut Vec<Write>,
        detail: Option<&mut Detail>,
    ) -> Option<Verdict> {
        let (node, paste) = match event {
            Event::Text { node, .. } | Event::Append { node, .. } => (*node, false),
            Event::Paste { node, .. } => (*node, true),
            _ => return None,
        };
        let (session, id) = self.mounted_node(node)?;
        let (kind, _) = self.view.sites.site(session.core(), id)?;
        // A picker on a phone opens without the keyboard focus.
        let phone = || {
            let map = self.source_map();
            map.is_some_and(|map| matches!(map.tested(), Some("ios" | "android")))
        };
        let takes = match kind {
            Kind::Field => true,
            Kind::Date | Kind::Time | Kind::DateTimeLocal | Kind::Range | Kind::Select => {
                !paste && !phone()
            }
            _ => false,
        };
        if !takes || self.locked_field(id) || self.aria_disabled(&session.reader(), id) {
            return None;
        }
        let target = self.focus_mount(id)?;
        let before = self.live_focus();
        if before == Some(target) {
            return None;
        }
        let moved = self.transfer_focus(Some(target), writes);
        // The handler can move the focus on with `focus` or `blur`, or take the control away.
        let verdict = self.present_authored(moved, writes);
        let after = self.live_focus();
        let held = after == Some(target);
        let follows = verdict == Verdict::Accepted && held && !self.locked_field(id);
        if let Some(detail) = detail {
            detail.focus_changed = before != after;
            if !follows {
                detail.skip_action();
            }
        }
        if follows {
            return None;
        }
        if verdict != Verdict::Accepted {
            return Some(verdict);
        }
        let reason = if held {
            "the field is read-only"
        } else {
            "the target did not receive focus"
        };
        self.log
            .refused
            .push((self.recorded(), refusal::Reason::Named(reason)));
        Some(Verdict::CommitRefused)
    }

    fn autofocus_candidates(&mut self) -> Vec<Mount> {
        let mut candidates = Vec::new();
        let Some(seen) = self.inspect.dev.as_mut().unwrap().autofocus.as_mut() else {
            return candidates;
        };
        let session = self.session.as_ref().unwrap();
        if seen.epoch == Some(session.core().scene_base().head) {
            return candidates;
        }
        let reader = session.reader();
        let style = session.style_reader();
        seen.epoch = Some(reader.epoch());
        // A retained field cannot retry when its flag changes or it loses focus.
        let previous = core::mem::take(&mut seen.mounted);
        for (row, _) in reader.preorder(&self.view.sites.roots).flatten() {
            let wants_focus = row.properties.flag(PropId::Autofocus as u16) == Some(true);
            if !wants_focus
                && !matches!(
                    self.view.sites.site(session.core(), row.id),
                    Some((Kind::Field, _))
                )
            {
                continue;
            }
            let target = mount(&row, &style);
            seen.mounted.insert(target);
            if wants_focus && !previous.contains(&target) {
                candidates.push(target);
            }
        }
        candidates
    }

    pub(super) fn settle_focus(&mut self, writes: &mut Vec<Write>) -> Result<bool, Verdict> {
        self.resolve_host_commands();
        let mut requests = Vec::new();
        if !self.window.resolved_host_commands.is_empty() {
            // Bind the whole batch before a handler can replace a later target.
            let session = self.session.as_ref().unwrap();
            let reader = session.reader();
            let style = session.style_reader();
            self.window.resolved_host_commands.retain(|command| {
                match command {
                    // A test has no selection, so only the focus moves.
                    HostCommand::Focus(node) | HostCommand::SelectText(node) => {
                        if let Some(row) = reader.resolve(*node).and_then(|id| reader.get(id)) {
                            requests.push(Some(mount(&row, &style)));
                        }
                    }
                    HostCommand::Blur => requests.push(None),
                    _ => return true,
                }
                false
            });
        }
        let candidates = self.autofocus_candidates();
        // A blur dismisses the old editor without consuming the next page's autofocus.
        let named = requests.iter().any(Option::is_some);
        let work = !requests.is_empty();
        for target in requests {
            if target.is_some_and(|t| self.focus_mount(t.0) != Some(t)) {
                continue;
            }
            let verdict = self.transfer_focus(target, writes);
            if verdict != Verdict::Accepted {
                return Err(verdict);
            }
        }
        // A retained control can become eligible again without a new mount.
        let focused = self.live_focus();
        self.inspect.dev.as_mut().unwrap().focused = focused;
        if !candidates.is_empty() && !named && focused.is_none() {
            if let Some(target) = candidates
                .into_iter()
                .find(|t| self.focus_mount(t.0) == Some(*t))
            {
                return match self.transfer_focus(Some(target), writes) {
                    Verdict::Accepted => Ok(true),
                    other => Err(other),
                };
            }
        }
        Ok(work)
    }
}
