//! Captured Return and shown inputs address the published field and its live mount.
use super::*;
#[cfg(exact_native)]
use exact_plan::{BindingKind, NodesId, StrId};
#[cfg(exact_native)]
use exact_scene::{flag, NativeEvent, Text};

#[cfg(exact_native)]
mod flags;
#[cfg(exact_native)]
pub(super) use flags::*;

pub(super) fn focus_events(entering: bool) -> (EventKind, EventKind) {
    if entering {
        (EventKind::Focus, EventKind::Focusin)
    } else {
        (EventKind::Blur, EventKind::Focusout)
    }
}

/// The other element of a native focus event, as `node generation`.
#[cfg(exact_native)]
pub(super) fn focus_wire(value: &str) -> Option<(u32, u32)> {
    let (node, generation) = value.split_once(' ').filter(|_| FOCUS_PAIRS)?;
    Some((node.parse().ok()?, generation.parse().ok()?))
}

/// Classification of a shown press target against live session state for external `href` dispatch.
#[cfg(exact_native)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExternalHrefOutcome {
    /// Target is live, interactive, and carries an external `href` destination.
    External(String),
    /// Target is stale, auth-fenced, disabled, inert, or `pointer-events="none"`.
    Blocked,
    /// Target is live and eligible and does not carry an external `href`.
    NotExternal,
}

/// The revision of a frame that the host refused or no longer shows. It is ahead of every scene, so
/// an input that names it reaches no control. Only the end of a press, a drag, a composition or
/// another held state takes effect, on the mount that it names (LLP 1172.005 E11).
/// It is not `u64::MAX`, which an input posted without a frame can name and still reach its control.
#[cfg(any(exact_native, all(exact_canvas_draw, feature = "canvas-draw")))]
pub const GONE: u64 = u64::MAX - 1;

/// Whether this event ends something that an earlier event began. If it is lost, a press, a drag, a
/// hover, a key or a composition stays held.
#[cfg(exact_native)]
pub(super) fn ends(kind: NativeEvent, _value: &str) -> bool {
    use NativeEvent as E;
    #[cfg(any(exact_host_appkit, exact_key_routes))]
    if kind == E::Key {
        return crate::carried::released_key(_value).is_some();
    }
    matches!(
        kind,
        E::PointerUp
            | E::PointerCancel
            | E::PanRelease
            | E::PanCancel
            | E::PinchRelease
            | E::DragEnd
            | E::LocalLeave
            | E::HoverLeave
            | E::ScrollDragEnd
            | E::CompositionEnd
    )
}

/// As `ends`, for an input that a companion posts. A previewed drop ends its preview.
#[cfg(exact_native)]
pub fn ends_held_state(input: &Event) -> bool {
    matches!(input, Event::Native { kind, value, .. }
        if *kind == NativeEvent::LocalDropPreviewed || ends(*kind, value))
}

type FocusListener = (exact_core::SlotId, EventKind, Option<Value>);

/// Whether the host names the other element of a focus move. A host that never does links no code for it.
const FOCUS_PAIRS: bool = cfg!(any(not(exact_core_product), exact_focus_pairs));

pub(super) struct Receiver {
    #[cfg(exact_mac_focus)]
    focus_out: Option<(exact_core::SlotId, Vec<FocusListener>)>,
    /// The listeners around the element that VoiceOver reads, from the outermost.
    #[cfg(all(exact_native, exact_access_focus))]
    pub access_focus: Box<[exact_core::SlotId]>,
    #[cfg(exact_geometry_observers)]
    pub readings: input::observations::Readings,
    pub(super) epoch: reply_authority::ReplyEpoch,
    pub captured: bool,
    #[cfg(exact_dispatch_receipt)]
    pub dispatched: Verdict,
    #[cfg(all(exact_native, exact_canvas_pans))]
    pub pan: Option<(Target, exact_core::SlotId)>,
    /// The node and generation of the scroller that a finger drags.
    #[cfg(all(exact_native, exact_scroll_drags))]
    pub scroll_drag: Option<(u32, u32)>,
    #[cfg(exact_native)]
    pub refused: Vec<u64>,
    #[cfg(all(test, debug_assertions, exact_native))]
    pub held_visits: usize,
    #[cfg(exact_native)]
    held_text: bool,
    #[cfg(exact_native)]
    composing: std::collections::BTreeMap<u32, (u32, u32, Option<String>)>,
}
impl Receiver {
    pub fn new(epoch: reply_authority::ReplyEpoch) -> Self {
        Self {
            #[cfg(exact_geometry_observers)]
            readings: Default::default(),
            epoch,
            captured: false,
            #[cfg(exact_mac_focus)]
            focus_out: None,
            #[cfg(all(exact_native, exact_access_focus))]
            access_focus: Box::default(),
            #[cfg(exact_dispatch_receipt)]
            dispatched: Verdict::Idle,
            #[cfg(all(exact_native, exact_canvas_pans))]
            pan: None,
            #[cfg(all(exact_native, exact_scroll_drags))]
            scroll_drag: None,
            #[cfg(exact_native)]
            refused: Vec::new(),
            #[cfg(all(test, debug_assertions, exact_native))]
            held_visits: 0,
            #[cfg(exact_native)]
            held_text: false,
            #[cfg(exact_native)]
            composing: Default::default(),
        }
    }
    /// Whether the host refused this revision or no longer shows it. A later one can show the same
    /// mount again, but an input from the refused one names a control that the person never saw.
    #[cfg(exact_native)]
    pub fn refuses(&self, revision: u64) -> bool {
        revision == GONE || self.refused.binary_search(&revision).is_ok()
    }

    #[cfg(exact_native)]
    /// Compare tables while text is held and once more to release the last overlay.
    pub fn needs_text_comparison(&self) -> bool {
        self.held_text || !self.composing.is_empty()
    }
    /// Prepare the displayed strings and identify retired mounts. Retire them only
    /// after the publisher accepts these tables.
    #[cfg(exact_native)]
    pub fn hold_text<const DATA: bool, const SELECT: u32>(
        &mut self,
        tables: &mut alloc::borrow::Cow<'_, exact_scene::Tables>,
        numbers: &exact_core::scene_names::NodeNumbers,
        session: &Session<DATA, SELECT>,
    ) -> Vec<u32> {
        let mut retired = Vec::new();
        for (&node, (generation, _, text)) in &self.composing {
            #[cfg(all(test, debug_assertions))]
            {
                self.held_visits += 1;
            }
            if session.shown_target(numbers, node, *generation).is_none() {
                retired.push(node);
            } else if let Some(text) = text {
                publication::insert(&mut tables.to_mut().sides, Text::new(node), text.clone());
            } else {
                tables.to_mut().sides.texts.remove(&u64::from(node));
            }
        }
        retired
    }
    #[cfg(exact_native)]
    pub fn retire(&mut self, retired: Vec<u32>) {
        for node in retired {
            self.composing.remove(&node);
        }
        self.held_text = !self.composing.is_empty();
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32> ShownInputs
    for CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    fn shown_identity(&mut self) -> ShownIdentity {
        self.receiver.captured = true;
        ShownIdentity {
            construction: self.receiver.epoch.construction(self.view.scene.session()),
        }
    }
    fn post_shown(
        &mut self,
        identity: ShownIdentity,
        revision: u64,
        generation: u32,
        input: impl Into<ShownInput>,
    ) -> Verdict {
        self.queue_shown(identity, revision, generation, input.into(), None)
    }
}
impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    // A disabled or covered native view still contributes to layout. Its
    // measurement belongs to this mount, independently of input eligibility.
    #[cfg(exact_native)]
    pub(super) fn dispatch_native_size(
        &mut self,
        target: Target,
        request: u64,
        value: &str,
    ) -> Verdict {
        if request != 0 || value.len() > 64 {
            return Verdict::AppRefused;
        }
        let mut numbers = value.split(',').map(|part| part.parse::<f32>().ok());
        let (Some(Some(width)), Some(Some(height)), baseline @ (None | Some(Some(_))), None) = (
            numbers.next(),
            numbers.next(),
            numbers.next(),
            numbers.next(),
        ) else {
            return Verdict::AppRefused;
        };
        let size = if width == 0. && height == 0. {
            None
        } else if width.is_finite() && height.is_finite() && width > 0. && height > 0. {
            Some((width, height))
        } else {
            return Verdict::AppRefused;
        };
        self.apply_native_size(target, size, baseline.flatten())
    }

    #[cfg(exact_native)]
    pub(super) fn apply_native_size(
        &mut self,
        target: Target,
        size: Option<(f32, f32)>,
        baseline: Option<f32>,
    ) -> Verdict {
        let Some(id) = self.displayed(target, |scene, t| {
            t.revision != 0
                && t.revision == scene.header.revision
                && !self.receiver.refuses(target.revision)
                && scene.item(t.node).is_some_and(|item| {
                    item.node.generation == t.generation
                        && item.node.kind == Kind::NativeView as u32
                })
        }) else {
            return Verdict::Dropped;
        };
        if size.is_some_and(|(w, h)| !(w.is_finite() && h.is_finite() && w > 0. && h > 0.)) {
            return Verdict::AppRefused;
        }
        // A baseline belongs to the size it was reported with.
        if baseline.is_some_and(|b| !size.is_some_and(|(_, h)| (0. ..=h).contains(&b))) {
            return Verdict::AppRefused;
        }
        let Some(session) = self.session.as_mut() else {
            return Verdict::Ended;
        };
        if session.set_native_measurement(id, size, baseline).is_err() {
            return Verdict::AppRefused;
        }
        self.view.status.changed(false);
        Verdict::Accepted
    }

    /// Live node slot for native callback dispatch after target validation (or in legacy mode).
    #[cfg(any(
        exact_native,
        exact_image_events,
        exact_engine_development,
        feature = "typed-drag",
        feature = "form-controls"
    ))]
    pub(super) fn live_native_slot(
        &self,
        target: Target,
        check_disabled: bool,
    ) -> Option<exact_core::SlotId> {
        let session = self.session.as_ref()?;
        let id = session.shown_target(&self.view.numbers, target.node, target.generation)?;
        let reader = session.reader();
        if check_disabled && self.view.slot_disabled(&reader, id) {
            return None;
        }
        if self.slot_inert(&reader, id) {
            return None;
        }
        Some(id)
    }

    /// The node of an input that follows a person's press, key or choice, as the web counts user
    /// activation (https://html.spec.whatwg.org/multipage/interaction.html#tracking-user-activation).
    #[cfg(all(feature = "app-modules", not(exact_core_no_std)))]
    pub fn person_behind(&self, input: &Event) -> Option<exact_engine_api::ContentOwnerId> {
        let (node, generation) = match *input {
            Event::Press { node } | Event::Text { node, .. } => (node, self.node_generation(node)?),
            #[cfg(exact_native)]
            Event::Submit { target } => (target.node, target.generation),
            #[cfg(exact_native)]
            Event::Native { target, kind, .. } if self.follows_a_person(target, kind) => {
                (target.node, target.generation)
            }
            _ => return None,
        };
        Some(exact_engine_api::ContentOwnerId { node, generation })
    }

    /// A range sends input all along a drag, and change when the person lets go.
    #[cfg(all(exact_native, feature = "app-modules", not(exact_core_no_std)))]
    fn follows_a_person(&self, target: Target, kind: NativeEvent) -> bool {
        use NativeEvent::*;
        match kind {
            Activate | Submit | ControlChange | DoubleTap | SwipeLeft | SwipeRight => true,
            #[cfg(exact_atom_press)]
            AtomPress => true,
            ControlInput => self.live_native_slot(target, true).is_some_and(|id| {
                let core = self.session.as_ref().expect("live target").core();
                !matches!(self.view.sites.site(core, id), Some((Kind::Range, _)))
            }),
            _ => false,
        }
    }

    /// The name of the action that a native event runs.
    #[cfg(all(exact_native, feature = "app-modules", exact_names_issuers))]
    pub(super) fn issuing_action(&self, input: &Event) -> Option<StrId> {
        let Event::Native { target, kind, .. } = input else {
            return None;
        };
        let id = self.live_native_slot(*target, true)?;
        let session = self.session.as_ref()?;
        let action = session.handler(id, crate::input::native_kind(*kind)?)?;
        Some(self.plan.action(action).name)
    }

    // A native responder can report an unobserved transition. A shown
    // field action must reach a listener to count as an accepted edit.
    pub(super) fn dispatch_focus(
        &mut self,
        id: exact_core::SlotId,
        entering: bool,
        related: Option<exact_core::SlotId>,
        writes: &mut Vec<Write>,
        verdict: Verdict,
    ) -> Verdict {
        let route = match self.focus_route(id, entering, related) {
            Ok(route) => route,
            Err(verdict) => return verdict,
        };
        self.deliver_focus_route(route, writes, verdict)
    }

    fn deliver_focus_route(
        &mut self,
        route: impl IntoIterator<Item = FocusListener>,
        writes: &mut Vec<Write>,
        mut verdict: Verdict,
    ) -> Verdict {
        for (slot, kind, payload) in route {
            if !self.focus_listener_live(slot) {
                continue;
            }
            verdict = self.deliver_action(slot, kind, payload, writes);
            if verdict != Verdict::Accepted {
                return verdict;
            }
            // `focus` and `blur` do not bubble, so only their bubbling pair can stop here.
            #[cfg(not(exact_core_product))]
            if matches!(kind, EventKind::Focusin | EventKind::Focusout)
                && self.authored_test()
                && self.session.as_ref().is_some_and(|s| s.stopped_key())
            {
                return verdict;
            }
        }
        verdict
    }

    // A disabled or inert mount may finish only its own responder visit.
    #[cfg(exact_mac_focus)]
    pub(super) fn recorded_blur(&self, target: Target, kind: NativeEvent) -> Option<SlotId> {
        if kind != NativeEvent::Blur {
            return None;
        }
        let (owner, _) = self.receiver.focus_out.as_ref()?;
        let (_, id) = self.shown_node(target.node, target.generation)?;
        (id == *owner).then_some(id)
    }

    // AppKit resigns a removed view after the scene has lost its target.
    // Retain the exit path for this mount so surviving groups still hear the loss.
    #[cfg(exact_mac_focus)]
    pub(super) fn observe_focus(
        &mut self,
        id: exact_core::SlotId,
        entering: bool,
    ) -> Result<(), Verdict> {
        if entering {
            let route = self.focus_route(id, false, None)?.collect();
            self.receiver.focus_out = Some((id, route));
        } else if self
            .receiver
            .focus_out
            .as_ref()
            .is_some_and(|(owner, _)| *owner == id)
        {
            self.receiver.focus_out = None;
        }
        Ok(())
    }

    #[cfg(exact_mac_focus)]
    pub(super) fn flush_removed_focus(
        &mut self,
        verdict: Verdict,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        if verdict == Verdict::Accepted
            && self
                .receiver
                .focus_out
                .as_ref()
                .is_some_and(|(id, _)| !self.focus_listener_live(*id))
        {
            let (_, route) = self.receiver.focus_out.take().unwrap();
            return self.deliver_focus_route(route, writes, verdict);
        }
        verdict
    }

    /// The other element of a focus move, or none if it is gone. A loss names no element that
    /// is now disabled or inert, because its gain would be dropped.
    pub(super) fn focus_other(&self, other: Option<(u32, u32)>, entering: bool) -> Option<SlotId> {
        let (node, generation) = other.filter(|_| FOCUS_PAIRS)?;
        let (session, id) = self.shown_node(node, generation)?;
        let reader = session.reader();
        let takes =
            entering || !(self.view.slot_disabled(&reader, id) || self.slot_inert(&reader, id));
        takes.then_some(id)
    }

    pub(super) fn focus_listener_live(&self, slot: exact_core::SlotId) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.reader().get(slot).is_some())
    }

    pub(super) fn focus_route(
        &self,
        id: exact_core::SlotId,
        entering: bool,
        related: Option<exact_core::SlotId>,
    ) -> Result<impl Iterator<Item = FocusListener>, Verdict> {
        // The action of a loss can remove either element before the gain.
        let related =
            related.filter(|&other| FOCUS_PAIRS && other != id && self.focus_listener_live(other));
        let (direct, bubble) = focus_events(entering);
        let session = self.session.as_ref().expect("mounted focus target");
        let listener = |slot, kind| {
            let handler = session.handler_row(slot, kind)?;
            let wants = handler.args.len < self.plan.action(handler.action).params.len;
            Some((slot, kind, wants))
        };
        let first = listener(id, direct);
        let mut route = Vec::new();
        // Capture the original path and id before a direct handler can edit the tree.
        if self.view.sites.focus_bubbles {
            session.reader().ancestor(id, |slot| {
                route.extend(listener(slot, bubble));
                false
            });
        }
        let mut names = None;
        let mut around = Vec::new();
        if first.iter().chain(&route).any(|(_, _, wants)| *wants) {
            let name = |slot| {
                session
                    .reader()
                    .get(slot)
                    .ok_or(Verdict::Dropped)?
                    .properties
                    .owned(StringProperty::Id)
                    .map_err(|_| Verdict::AppRefused)
            };
            let target = Value::str(name(id)?.as_deref().unwrap_or(""));
            let other = related
                .map(name)
                .transpose()?
                .flatten()
                .filter(|id| !id.is_empty())
                .map_or(Value::NONE, |id| Value::some(Value::str(&id)));
            names = Some((target, other));
            if let Some(other) = related {
                session.reader().ancestor(other, |slot| {
                    around.push(slot);
                    false
                });
            }
        }
        Ok(first
            .into_iter()
            .chain(route)
            .map(move |(slot, kind, wants)| {
                let payload = names.clone().filter(|_| wants).map(|(target, other)| {
                    Value::record(vec![target, other, Value::Bool(around.contains(&slot))])
                });
                (slot, kind, payload)
            }))
    }

    // A single shown event keeps password masking and worker completion tied to
    // the focused field, even when only its parent listens.
    #[cfg(all(exact_native, any(exact_host_appkit, exact_key_routes)))]
    pub(super) fn dispatch_routed_key(
        &mut self,
        target: Target,
        id: exact_core::SlotId,
        up: bool,
        group: bool,
        event: (String, Value),
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let session = self.session.as_ref().expect("mounted key target");
        let reader = session.reader();
        let heard = if up { EventKind::Keyup } else { EventKind::Key };
        let mut capture = Vec::new();
        let mut bubble = Vec::new();
        let mut listen = true;
        reader.ancestor(id, |slot| {
            if self.view.sites.key_capture
                && !up
                && session.handler(slot, EventKind::Keycapture).is_some()
                && !self.view.slot_disabled(&reader, slot)
            {
                capture.push((slot, EventKind::Keycapture));
            }
            if listen {
                if let Some(action) = session.handler(slot, heard) {
                    if up || !self.view.slot_disabled(&reader, slot) {
                        bubble.push((slot, heard));
                        listen = self.view.sites.bubbling_keys.contains(&action);
                        if !listen && !self.view.sites.key_capture {
                            return true;
                        }
                    }
                }
            }
            #[cfg(not(exact_core_no_std))]
            if self
                .view
                .numbers
                .held(slot)
                .is_some_and(|n| self.view.dialogs.presented.contains(&n))
            {
                return true;
            }
            self.view.is_active_modal_slot(&reader, slot)
        });
        let own = bubble.first().map(|entry| entry.0) == Some(id);
        // After Android moves focus in a group, the destination can have no
        // listener of its own. The surrounding listener still hears the press.
        let passes = up || group || session.handler(id, EventKind::Keyup).is_some();
        if capture.is_empty() && !own && (!passes || bubble.is_empty()) {
            return Verdict::Dropped;
        }
        let mut route = capture.into_iter().rev().chain(bubble).peekable();
        while let Some((slot, kind)) = route.next() {
            if route.peek().is_none() {
                return self.deliver_key(slot, kind, event, writes);
            }
            let verdict = self.deliver_key(slot, kind, event.clone(), writes);
            if verdict != Verdict::Accepted {
                return verdict;
            }
            // Closing a palette can retire or disable the original field.
            if self.key_slot(target, up) != Some(id)
                || self.session.as_ref().is_some_and(|s| s.stopped_key())
            {
                return Verdict::Accepted;
            }
        }
        Verdict::Accepted
    }

    /// Sync any pending auth fence, validate `target` against live session state (including
    /// unpublished dirty mutations on routed and unrouted plans), and return the authoritative
    /// external `href` destination if present.
    #[cfg(exact_native)]
    pub fn live_external_href(&mut self, target: Target) -> ExternalHrefOutcome {
        if self.sync_auth_fence() {
            return ExternalHrefOutcome::Blocked;
        }
        let Some(id) = self.displayed(target, exact_scene::Snapshot::accepts_target) else {
            return ExternalHrefOutcome::Blocked;
        };
        let Some(session) = self.session.as_ref() else {
            return ExternalHrefOutcome::Blocked;
        };
        let reader = session.reader();
        if self.view.slot_disabled(&reader, id)
            || self.slot_inert(&reader, id)
            || reader
                .extended(id)
                .is_some_and(|ext| ext.interactive == Some(false))
        {
            return ExternalHrefOutcome::Blocked;
        }
        let Some(row) = reader.get(id) else {
            return ExternalHrefOutcome::Blocked;
        };
        if let Some(dest) = row
            .properties
            .owned(exact_core::scene_delta::StringProperty::Href)
            .ok()
            .flatten()
            .filter(|s| !s.is_empty())
        {
            if !dest.starts_with('/') || dest.starts_with("//") {
                return ExternalHrefOutcome::External(dest);
            }
        }
        ExternalHrefOutcome::NotExternal
    }

    #[cfg(exact_native)]
    pub(super) fn native_receiver(&self, kind: NativeEvent) -> bool {
        match kind {
            NativeEvent::Key => self.view.key_receiver.is_some(),
            NativeEvent::HoverEnter | NativeEvent::HoverLeave => self.view.sites.hover,
            _ => true,
        }
    }

    #[cfg(exact_native)]
    pub(super) fn native_payload(
        &self,
        kind: NativeEvent,
        request: u64,
        value: &str,
        target: Option<Target>,
    ) -> Option<Verdict> {
        #[cfg(any(not(exact_core_product), exact_composition))]
        if kind == NativeEvent::MarkedInput && request > 1 {
            return Some(Verdict::AppRefused);
        }
        if kind == NativeEvent::AccessibilityFocus
            && (!cfg!(exact_access_focus) || request != 0 || !matches!(value, "" | "none"))
        {
            return Some(Verdict::AppRefused);
        }
        if kind == NativeEvent::Key && value.len() > MAX_NATIVE_KEY_BYTES {
            return Some(Verdict::AppRefused);
        }
        if !matches!(kind, NativeEvent::Refresh | NativeEvent::ScrollDragStart) {
            return None;
        }
        if request != 0 || !value.is_empty() {
            return Some(Verdict::AppRefused);
        }
        if let Some(target) = target {
            let held = self.view.scene.snapshot().header.revision;
            if target.revision == 0 || (held != 0 && target.revision > held) {
                return Some(Verdict::Dropped);
            }
        }
        None
    }

    #[cfg(exact_native)]
    pub(super) fn dispatch_scroll_action(
        &mut self,
        target: Target,
        event: EventKind,
        request: u64,
        value: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        if let Some(verdict) =
            self.native_payload(NativeEvent::Refresh, request, value, Some(target))
        {
            return verdict;
        }
        let Some(id) = self.live_native_slot(target, true) else {
            return Verdict::Dropped;
        };
        let accepts = self.session.as_ref().is_some_and(|s| {
            self.view
                .sites
                .site(s.core(), id)
                .is_some_and(|(k, _)| k == Kind::Scroll)
                && (s.handler(id, event).is_some()
                    || cfg!(exact_scroll_drags)
                        && event == EventKind::Scrolldragstart
                        && s.handler(id, EventKind::Scrolldragend).is_some())
        });
        if !accepts {
            return Verdict::Dropped;
        }
        // The app can have become busy after the revision that was pulled.
        if event == EventKind::Refresh
            && self.session.as_ref().is_some_and(|s| {
                let row = s.reader().get(id);
                row.is_some_and(|r| r.properties.flag(PropId::Refreshing as u16) == Some(true))
            })
        {
            return Verdict::Dropped;
        }
        #[cfg(exact_scroll_drags)]
        if event == EventKind::Scrolldragstart {
            self.receiver.scroll_drag = Some((target.node, target.generation));
            if self.session.as_ref().unwrap().handler(id, event).is_none() {
                return Verdict::Accepted;
            }
        }
        self.deliver_action(id, event, None, writes)
    }

    fn check_shown(&self, identity: ShownIdentity) -> Result<(), Verdict> {
        self.receiver.epoch.check_construction(
            self.session_id(),
            &identity.construction,
            |_| true,
        )?;
        self.receiver
            .captured
            .then_some(())
            .ok_or(Verdict::StaleGeneration)
    }

    /// The companion checks its published target. For presses and text edits,
    /// the engine also checks the live mount and any unpublished route change.
    pub fn dispatch_published_shown(
        &mut self,
        identity: ShownIdentity,
        target: exact_scene::Target,
        event: Event,
        accepts: impl Fn(&Self, exact_scene::Target) -> bool,
    ) -> Verdict {
        if let Err(v) = self.check_shown(identity) {
            return v;
        }
        if !self.queue.is_empty() {
            return Verdict::OutOfOrder;
        }
        let posted = self.enqueue(event, false, true);
        if posted != Verdict::Queued {
            return posted;
        }
        let input = self.park_input().expect("posted above");
        self.run_published_shown(identity, target, input, accepts)
    }

    /// As `dispatch_published_shown`, for an input that the companion parked. The due work before
    /// the input can cover its target, so the target is judged after that work.
    pub fn run_published_shown(
        &mut self,
        identity: ShownIdentity,
        target: exact_scene::Target,
        mut input: ParkedInput,
        accepts: impl Fn(&Self, exact_scene::Target) -> bool,
    ) -> Verdict {
        if let Err(v) = self.check_shown(identity) {
            return v;
        }
        match input.event() {
            Event::Shown { .. } => return Verdict::Dropped,
            Event::Press { node } | Event::Text { node, .. } if *node != target.node => {
                return Verdict::Dropped
            }
            #[cfg(exact_native)]
            Event::Submit { .. } if !self.view.sites.submit => return Verdict::AppRefused,
            #[cfg(exact_native)]
            Event::Submit { target: submit } if *submit != target => return Verdict::Dropped,
            #[cfg(exact_native)]
            Event::Native {
                target: native_target,
                kind,
                request,
                value,
            } => {
                if !self.native_receiver(*kind) {
                    return Verdict::AppRefused;
                }
                if let Some(v) = self.native_payload(*kind, *request, value, Some(target)) {
                    return v;
                }
                if *native_target != target {
                    return Verdict::Dropped;
                }
            }
            _ => {}
        }
        let mounted = matches!(input.event(), Event::Press { .. } | Event::Text { .. });
        input.item.captured = true;
        self.run_parked_if(
            input,
            Some(&|engine| {
                if !mounted {
                    return accepts(engine, target);
                }
                let published = |engine: &Self, target| accepts(engine, target);
                engine
                    .displayed_by(target, published, exact_scene::Snapshot::accepts_target)
                    .is_some()
            }),
        )
    }

    pub(super) fn queue_shown(
        &mut self,
        identity: ShownIdentity,
        revision: u64,
        generation: u32,
        input: ShownInput,
        arrival: Option<Arrival>,
    ) -> Verdict {
        if let Err(v) = self.check_shown(identity) {
            return v;
        }
        let (input, secure) = input.into_parts();
        let event = match input {
            Event::MousePress { .. } if self.refused_at_posting(&input).is_some() => {
                return Verdict::AppRefused;
            }
            #[cfg(exact_native)]
            Event::Submit { .. } if !self.view.sites.submit => return Verdict::AppRefused,
            #[cfg(exact_native)]
            Event::Native {
                kind,
                request,
                ref value,
                ..
            } if self.native_payload(kind, request, value, None).is_some() => {
                return Verdict::AppRefused;
            }
            Event::Observed { record, .. } => {
                if record.kind != exact_scene::Observed::Composition as u32 {
                    return Verdict::AppRefused;
                }
                if record.revision != revision || record.node_generation != generation {
                    return Verdict::Dropped;
                }
                input
            }
            event => Event::Shown {
                revision,
                generation,
                input: Box::new(event),
            },
        };
        self.push_input(
            event,
            secure,
            true,
            arrival,
            clock_arm::PostedOrder::Arrival,
        )
    }

    /// Whether the event reports that a person left or closed a control that takes input now.
    /// The app hears it even if earlier work then disables or covers the control.
    #[cfg(exact_native)]
    pub(super) fn finishes_live_control(&self, event: &Event) -> bool {
        let Event::Shown {
            revision,
            generation,
            input,
        } = event
        else {
            return false;
        };
        let Event::Native { target, kind, .. } = **input else {
            return false;
        };
        let field = |scene: &exact_scene::Snapshot| {
            let item = scene.item(target.node);
            item.is_some_and(|item| item.node.kind == Kind::Field as u32)
        };
        (*revision, *generation) == (target.revision, target.generation)
            && (matches!(kind, NativeEvent::Blur | NativeEvent::Close)
                || kind == NativeEvent::RequestClose && field(&self.view.scene.snapshot()))
            && self
                .displayed(target, |scene, t| self.reachable(scene, t, kind))
                .is_some()
    }

    /// Whether an event that `finishes_live_control` accepted still names a shown control.
    #[cfg(exact_native)]
    pub(super) fn finishes_use(&self, input: &Event) -> bool {
        matches!(*input, Event::Native { target, kind, .. }
            if self.admitted(target, kind, true).is_some())
    }

    /// Whether an input goes on although the host refused the frame that it names. The end of
    /// something that has begun does: it ends the state and does nothing else. It then names `GONE`,
    /// so that a replay of the turn treats it the same way. The answer to a request of the app names
    /// the request and not a control, so the request judges it.
    #[cfg(exact_native)]
    pub(super) fn outlives_refusal(&mut self, event: &mut Event) -> bool {
        use NativeEvent as E;
        let revision = match event {
            Event::Shown { revision, .. } => *revision,
            Event::Submit { target } | Event::Native { target, .. } => target.revision,
            Event::Observed { record, .. } => {
                let record = *record;
                return self.release_composition(&record);
            }
            _ => return true,
        };
        if !self.receiver.refuses(revision) {
            return true;
        }
        let (shown, input) = match event {
            Event::Shown {
                revision: shown,
                input,
                ..
            } => (Some(shown), &mut **input),
            event => (None, event),
        };
        let Event::Native {
            target,
            kind,
            value,
            ..
        } = input
        else {
            return false;
        };
        if target.revision != revision {
            return false;
        }
        if matches!(
            kind,
            E::RevealEnd | E::RangeCommit | E::ShareEnd | E::Capture
        ) {
            return true;
        }
        if *kind == E::LocalDropPreviewed {
            *kind = E::LocalLeave;
        }
        target.revision = GONE;
        if let Some(shown) = shown {
            *shown = GONE;
        }
        ends(*kind, value)
    }

    /// Whether an observation goes on. The end of a composition releases the field's held text also
    /// from a refused frame, or while the frame after one is still to come. Its text is not an edit.
    #[cfg(exact_native)]
    fn release_composition(&mut self, record: &Observation) -> bool {
        use exact_scene::{Observed, Phase};
        let here = record.session == self.view.scene.session()
            && record.generation == self.view.generation;
        let refused = self.receiver.refuses(record.revision);
        if !here || !refused && !self.view.status.recovering() {
            return true;
        }
        let ended = matches!(
            Phase::of(record.phase),
            Some(Phase::Completed | Phase::Cancelled)
        );
        if ended && Observed::of(record.kind) == Some(Observed::Composition) {
            let held = self.receiver.composing.get(&record.node);
            if held
                .is_some_and(|(g, i, _)| (*g, *i) == (record.node_generation, record.interaction))
            {
                self.receiver.composing.remove(&record.node);
                self.view.status.changed(true);
            }
        }
        !refused
    }

    /// The mount that an ending event names, if no scene can judge it: the host refused its frame,
    /// or refused a later one whose replacement is still to come.
    #[cfg(exact_native)]
    pub(super) fn unshown_end(&self, target: Target) -> Option<SlotId> {
        let known = 1..=self.view.scene.snapshot().header.revision;
        if target.revision != GONE
            && !(self.view.status.recovering() && known.contains(&target.revision))
        {
            return None;
        }
        self.shown_node(target.node, target.generation)
            .map(|(_, id)| id)
    }

    pub(super) fn admit_shown_input(
        &mut self,
        event: Event,
        captured: bool,
    ) -> Result<Event, Verdict> {
        if matches!(event, Event::Field { .. }) {
            return Err(Verdict::AppRefused);
        }
        let is_shown = matches!(event, Event::Shown { .. });
        #[cfg(any(exact_native, exact_image_events))]
        let is_shown = is_shown || matches!(event, Event::Native { .. });
        if !captured && self.receiver.captured && is_shown {
            return Err(Verdict::WrongSession);
        }
        #[cfg(exact_native)]
        if !captured {
            match &event {
                Event::Submit { .. } => return Err(Verdict::AppRefused),
                Event::Native {
                    target,
                    kind: kind @ (NativeEvent::Refresh | NativeEvent::ScrollDragStart),
                    ..
                } => {
                    self.navigable(*target, *kind).ok_or(Verdict::Dropped)?;
                }
                _ => {}
            }
        }
        let Event::Shown {
            revision,
            generation,
            input,
        } = event
        else {
            return Ok(event);
        };
        #[cfg(exact_native)]
        let mut input = input;
        match *input {
            #[cfg(exact_native)]
            Event::Submit { target } if captured => {
                if !self.view.sites.submit {
                    return Err(Verdict::AppRefused);
                }
                if revision != target.revision || generation != target.generation {
                    return Err(Verdict::Dropped);
                }
                self.displayed(target, |scene, t| {
                    scene.accepts_target(t) && scene.field_accepts_submit(t.node)
                })
                .ok_or(Verdict::Dropped)?;
                Ok(*input)
            }
            // Origin posts directly. Both paths still validate the live site in observe.
            #[cfg(all(exact_native, exact_geometry_observers))]
            Event::Native {
                target,
                kind: NativeEvent::Resize | NativeEvent::Intersect | NativeEvent::Truncation,
                ..
            } => (revision == target.revision && generation == target.generation)
                .then_some(*input)
                .ok_or(Verdict::Dropped),
            #[cfg(exact_native)]
            Event::Native {
                target,
                ref mut kind,
                value: ref _value,
                request: _request,
                ..
            } if captured => {
                if !self.native_receiver(*kind) {
                    return Err(Verdict::AppRefused);
                }
                if revision != target.revision || generation != target.generation {
                    return Err(Verdict::Dropped);
                }
                // Only handler events require an interactive target. Intrinsic size
                // validates the displayed native view at delivery. A ticket names
                // the command that ended. VoiceOver also reads a
                // disabled control.
                if matches!(
                    *kind,
                    NativeEvent::IntrinsicSize
                        | NativeEvent::RevealEnd
                        | NativeEvent::RangeCommit
                        | NativeEvent::ShareEnd
                ) || (cfg!(exact_access_focus) && *kind == NativeEvent::AccessibilityFocus)
                {
                    return Ok(*input);
                }
                #[cfg(any(exact_host_appkit, exact_key_routes))]
                if *kind == NativeEvent::Key && self.admits_release(target, _value) {
                    return Ok(*input);
                }
                if self.navigable(target, *kind).is_some() {
                    return Ok(*input);
                }
                // A reader reports process loss like a load, even behind a sheet. Links start at one.
                #[cfg(exact_reader_lost)]
                if *kind == NativeEvent::Navigate
                    && _request == 0
                    && self
                        .view
                        .scene
                        .snapshot()
                        .row::<exact_scene::WebViewSource>(target.node)
                        .is_some()
                    && self.navigable(target, NativeEvent::Load).is_some()
                {
                    return Ok(*input);
                }
                #[cfg(exact_canvas_pans)]
                if _request == 0 && self.finishing_pan(target, *kind).is_some() {
                    return Ok(*input);
                }
                // A worker may have disabled a previewed target since release.
                // Admit only its cleanup, even if it becomes enabled again.
                let leave = NativeEvent::LocalLeave;
                if *kind == NativeEvent::LocalDropPreviewed
                    && self.navigable(target, leave).is_some()
                {
                    *kind = leave;
                    return Ok(*input);
                }
                Err(Verdict::Dropped)
            }
            #[cfg(exact_image_events)]
            Event::Native { target, .. } if captured => {
                if revision != target.revision || generation != target.generation {
                    return Err(Verdict::Dropped);
                }
                self.displayed(target, |scene, t| {
                    Self::mounted_item(scene, t).is_some_and(|item| {
                        item.node.kind == Kind::Image as u32
                            && item.node.flags & exact_scene::flag::DISABLED == 0
                            && !scene.inert(t.node)
                    })
                })
                .ok_or(Verdict::Dropped)?;
                Ok(*input)
            }
            Event::Field { .. } if !captured => Err(Verdict::Dropped),
            _ => Ok(Event::Shown {
                revision,
                generation,
                input,
            }),
        }
    }
    #[cfg(all(exact_native, any(not(exact_core_product), exact_composition)))]
    pub(super) fn composition(
        &mut self,
        id: SlotId,
        kind: EventKind,
        request: u64,
        value: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        // The low bit marks secure text. The rest counts the UTF-8 bytes before the whole value.
        let Some((data, whole)) = usize::try_from(request >> 1)
            .ok()
            .and_then(|n| value.split_at_checked(n))
        else {
            return Verdict::AppRefused;
        };
        self.deliver_action_args(
            id,
            kind,
            &[Value::str(whole), Value::record(vec![Value::str(data)])],
            writes,
        )
    }

    #[cfg(exact_native)]
    pub(super) fn field_observation(
        &mut self,
        record: Observation,
        phase: exact_scene::Phase,
        text: &str,
        value: &[u8],
        writes: &mut Vec<Write>,
    ) -> Verdict {
        use exact_scene::{Observed, Phase};
        let target = Target::new(record.revision, record.node, record.node_generation);
        let composition = record.kind == Observed::Composition as u32;
        let terminal = matches!(phase, Phase::Completed | Phase::Cancelled);
        let same = self
            .receiver
            .composing
            .get(&record.node)
            .map(|(g, i, _)| (*g, *i) == (target.generation, record.interaction));
        let Some(id) = self.displayed(target, exact_scene::Snapshot::accepts_target) else {
            if composition
                && terminal
                && same == Some(true)
                && self.view.scene.snapshot().inert(record.node)
            {
                self.receiver.composing.remove(&record.node);
                self.view.status.changed(true);
            }
            return Verdict::Dropped;
        };
        if same == Some(false) {
            return Verdict::Dropped;
        }
        if composition && !terminal {
            self.receiver
                .composing
                .entry(record.node)
                .or_insert_with(|| {
                    let row = self.view.scene.snapshot().row::<Text>(record.node);
                    let held = row.map(|(_, value)| value.clone());
                    (target.generation, record.interaction, held)
                });
            return Verdict::Accepted;
        }
        if composition && self.receiver.composing.remove(&record.node).is_some() {
            self.view.status.changed(true);
        }
        if phase == Phase::Cancelled {
            return Verdict::Accepted;
        }
        // LLP 1172.015, completed values. The editor sends the original
        // bytes followed by the settled text. A completion is not another edit.
        if !composition
            && phase == Phase::Completed
            && self
                .view
                .scene
                .snapshot()
                .item(record.node)
                .is_some_and(|item| {
                    item.node.kind == exact_scene::Kind::Field as u32
                        && item.node.flags & flag::FIELDCHANGE != 0
                })
        {
            // observation_text has already checked the offset and settled UTF-8.
            let (start, settled) = value.split_at(record.value_offset as usize);
            if settled.len() != text.len() || core::str::from_utf8(start).is_err() {
                return Verdict::Dropped;
            }
            if start == settled {
                return Verdict::Accepted;
            }
            if self.locked_field(id) {
                return Verdict::Dropped;
            }
            return self.deliver_action(id, EventKind::Change, Some(Value::str(text)), writes);
        }
        self.dispatch(
            &mut Event::Text {
                node: record.node,
                text: text.into(),
            },
            writes,
        )
    }
    #[cfg(exact_native)]
    pub(super) fn submit_field(&mut self, target: Target, writes: &mut Vec<Write>) -> Verdict {
        let Some(id) = self.live_native_slot(target, true) else {
            return Verdict::Dropped;
        };
        if self
            .session
            .as_ref()
            .and_then(|s| s.handler(id, EventKind::Submit))
            .is_none()
        {
            return Verdict::Dropped;
        }
        self.deliver_action(id, EventKind::Submit, None, writes)
    }
}

#[cfg(all(test, any(exact_native, not(exact_core_product))))]
mod focus_tests;
