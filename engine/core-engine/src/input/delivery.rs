//! Delivers the action that an input selected, and holds what a host installs and reports beside its events.
use super::*;

/// Whether a key down lets an action open a picker, as the repeats of a held key do
/// (https://html.spec.whatwg.org/multipage/interaction.html#activation-triggering-input-event).
#[cfg(any(exact_native, exact_engine_development, not(exact_core_no_std)))]
pub(in super::super) fn key_is_press(key: &str) -> bool {
    key != "Escape"
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    #[cfg(any(exact_native, exact_engine_development))]
    pub(in super::super) fn deliver_key(
        &mut self,
        id: SlotId,
        kind: EventKind,
        (key, mut record): (String, Value),
        writes: &mut Vec<Write>,
    ) -> Verdict {
        if exact_core_plan::EVENT_FACTS {
            if let Some(session) = &self.session {
                record = session.mark_prevented(record);
            }
        }
        let Some(handler) = self.session.as_ref().and_then(|s| s.handler_row(id, kind)) else {
            return Verdict::Dropped;
        };
        let mut params = self
            .plan
            .action(handler.action)
            .params
            .iter()
            .skip(handler.args.len as usize);
        let mut record_arg = || {
            params.next().is_some_and(|p| {
                self.plan.type_(self.plan.param(p).ty).kind == exact_plan::TypeKind::Record
            })
        };
        let press = if key_is_press(&key) {
            kind
        } else {
            EventKind::Keyup
        };
        if record_arg() {
            self.deliver_action_as(id, kind, press, Some(record), writes)
        } else if record_arg() {
            let args = [Value::str(&key), record];
            let sample = self.prepare_handler(id, kind);
            let session = self.session.as_mut().expect("mounted target");
            let result = session.dispatch_at_args(id, kind, &args, sample);
            self.finish_input_as(id, kind, press, None, result, writes)
        } else {
            self.deliver_action_as(id, kind, press, Some(Value::str(&key)), writes)
        }
    }

    /// Whether the action of a handler ends with a `TextRange` that the event supplies.
    #[cfg(all(
        exact_native,
        not(exact_core_no_std),
        any(not(exact_core_product), exact_text_ranges)
    ))]
    pub(in super::super) fn takes_text_range(&self, id: SlotId, kind: EventKind) -> bool {
        let row = self.session.as_ref().and_then(|s| s.handler_row(id, kind));
        row.is_some_and(|row| {
            let params = self.plan.action(row.action).params;
            params.len > row.args.len
                && (params.iter().last())
                    .is_some_and(|p| self.plan.is_text_range(self.plan.param(p).ty))
        })
    }

    pub(in super::super) fn deliver_action_args(
        &mut self,
        id: SlotId,
        kind: EventKind,
        extra_args: &[Value],
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let sample = self.prepare_handler(id, kind);
        let session = self.session.as_mut().expect("mounted target");
        let result = session.dispatch_at_args(id, kind, extra_args, sample);
        self.finish_input(id, kind, None, result, writes)
    }

    /// A Windows press follows the original chain of buttons up to the open dialog.
    #[cfg(all(
        exact_dynamic_host,
        not(any(exact_core_no_std, target_os = "android", target_os = "ios"))
    ))]
    pub(super) fn display_press(
        &mut self,
        id: SlotId,
        event: &Event,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let session = self.session.as_ref().expect("mounted target");
        let reader = session.reader();
        let modals = session.open_modals().map(<[String]>::to_vec);
        let modal = modals
            .as_ref()
            .and_then(|ids| self.named_dialog(ids.last()?));
        let first = session.handler(id, EventKind::Press).map(|_| id);
        let mut parents = Vec::new();
        reader.ancestor(id, |slot| {
            if slot != id
                && session.handler(slot, EventKind::Press).is_some()
                && self.takes_event(&reader, slot)
            {
                parents.push(slot);
            }
            Some(slot) == modal
        });
        self.session
            .as_mut()
            .unwrap()
            .drain_named_commands("preventDefault");
        let release = match *event {
            Event::MousePress { release, .. } => Some(release),
            _ => None,
        };
        for (at, slot) in first.into_iter().chain(parents).enumerate() {
            if at > 0 && !self.event_goes_on(Some(id), slot, modals.as_deref()) {
                break;
            }
            let verdict = self.deliver_press(slot, id, release, writes);
            if verdict != Verdict::Accepted {
                return verdict;
            }
        }
        // A display runs its own defaults after draining the press commands.
        if first.is_none()
            && !self.admitted.links().windows_display()
            && self
                .session
                .as_ref()
                .is_some_and(|s| !s.default_prevented())
        {
            return self.press_default(id, writes).unwrap_or_else(|| {
                if self.leads_nowhere(id) {
                    Verdict::Dropped
                } else {
                    Verdict::Accepted
                }
            });
        }
        Verdict::Accepted
    }

    /// Whether the control is a link whose `href` is empty or unset. Its press is dropped, unless the
    /// control also runs something else.
    pub(super) fn leads_nowhere(&self, id: SlotId) -> bool {
        self.session.as_ref().is_some_and(|session| {
            session.reader().get(id).is_some_and(|row| {
                match row.properties.string(StringProperty::Href) {
                    Some(href) => href.with_str(str::is_empty),
                    None => session.node_site(id).is_some_and(|site| {
                        super::super::publication::binds_href(&self.plan, site.0)
                    }),
                }
            })
        })
    }

    /// The engine follows a link or runs a dialog command on a button without its own action.
    pub(super) fn press_default(&mut self, id: SlotId, writes: &mut Vec<Write>) -> Option<Verdict> {
        let session = self.session.as_ref()?;
        let props = session.reader().get(id)?.properties;
        let href = props.owned(StringProperty::Href).ok().flatten();
        if let Some(href) = href.filter(|href| !href.is_empty()) {
            let link_target = carried::target_prop(&props).unwrap_or_default();
            if let Some(verdict) = self.open_link_target(&href, &link_target) {
                return Some(verdict);
            }
            // A target that opens no window here navigates in place.
            if href.starts_with('/') && !href.starts_with("//") {
                return Some(self.navigate_link(id, &href, None, writes));
            }
        }
        #[cfg(all(exact_native, exact_invokers, not(exact_core_no_std)))]
        if !self.authored_test() && self.idle_invoker(id).is_some() {
            return Some(Verdict::Accepted);
        }
        #[cfg(not(exact_core_no_std))]
        if SELECT & exact_core_plan::CARRIED != 0 {
            let session = self.session.as_mut().expect("mounted target");
            if let Some((cmd, id)) = carried::dialog_command_of(session, id) {
                return Some(carried::run_dialog_command_button(session, &cmd, &id));
            }
        }
        None
    }

    #[cfg(not(any(exact_core_no_std, target_os = "android", target_os = "ios")))]
    pub(in super::super) fn deliver_press(
        &mut self,
        id: SlotId,
        target: SlotId,
        release: Option<exact_engine_api::MouseRelease>,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let clock = self.prepare_handler(id, EventKind::Press);
        let session = self.session.as_mut().expect("mounted target");
        let result = session.dispatch_press_at(id, clock, &|session| {
            let Some(release) = release else {
                return session.keyboard_press(target);
            };
            let node = self.view.numbers.held(target).expect("shown control");
            let current = self.view.numbers.held(id).expect("shown handler");
            Self::mouse_record(&self.view, session, node, current, release)
        });
        self.finish_input(id, EventKind::Press, None, result, writes)
    }

    pub(in super::super) fn deliver_action(
        &mut self,
        id: SlotId,
        kind: EventKind,
        payload: Option<Value>,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        self.deliver_action_as(id, kind, kind, payload, writes)
    }

    fn deliver_action_as(
        &mut self,
        id: SlotId,
        kind: EventKind,
        press: EventKind,
        payload: Option<Value>,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let sample = self.prepare_handler(id, kind);
        let session = self.session.as_mut().expect("mounted target");
        let result = session.dispatch_at(id, kind, payload, sample);
        self.finish_input_as(id, kind, press, None, result, writes)
    }

    fn prepare_handler(&mut self, id: SlotId, _kind: EventKind) -> Option<f64> {
        #[cfg(not(exact_core_no_std))]
        if self
            .session
            .as_ref()
            .is_some_and(|s| !s.handler_reads_layout(id, _kind))
        {
            return self.sample_turn_clock();
        }
        self.prepare_input(Some(id))
    }

    pub(in super::super) fn prepare_input(&mut self, _origin: Option<SlotId>) -> Option<f64> {
        #[cfg(not(exact_core_no_std))]
        self.sync_input_frames(_origin);
        self.sample_turn_clock()
    }

    pub(in super::super) fn finish_input(
        &mut self,
        id: SlotId,
        kind: EventKind,
        action: Option<exact_plan::ActionsId>,
        result: Result<Vec<SlotsId>, exact_core_plan::ActionError>,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        self.finish_input_as(id, kind, kind, action, result, writes)
    }

    /// `_press` is `kind`, or a kind that lets no action open a picker.
    fn finish_input_as(
        &mut self,
        id: SlotId,
        kind: EventKind,
        _press: EventKind,
        action: Option<exact_plan::ActionsId>,
        result: Result<Vec<SlotsId>, exact_core_plan::ActionError>,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let hostless = self.hostless_input();
        let session = self.session.as_mut().expect("mounted target");
        let changed = match result {
            Ok(changed) => changed,
            // A module's view can send an event that this mount does not listen to.
            #[cfg(all(feature = "app-modules", not(exact_core_no_std)))]
            Err(exact_core_plan::ActionError::Event(
                exact_core_plan::EventError::MissingHandler(EventKind::Message),
            )) => return Verdict::Accepted,
            Err(error) => {
                // As on the web, an event that nobody listens to does nothing in an app. A session
                // without a host refuses it, so that a test names the missing handler.
                use exact_core_plan::{ActionError, EventError};
                let unheard = matches!(error, ActionError::Event(EventError::MissingHandler(_)));
                self.log.refused.push((
                    self.log.next_index(),
                    refusal::Reason::Action(ActionRefusal::new(
                        action.or_else(|| session.handler(id, kind)),
                        error,
                        false,
                    )),
                ));
                return match unheard && !hostless {
                    true => Verdict::Dropped,
                    false => Verdict::CommitRefused,
                };
            }
        };
        #[cfg(exact_confirm_leave)]
        if session.move_withheld() {
            return Verdict::Accepted;
        }
        let offset_only =
            kind == EventKind::Scroll && changed.is_empty() && session.commands().is_empty();
        self.append_writes(&changed, writes);
        let windows = self.project_changes(&changed, offset_only);
        #[cfg(not(exact_core_no_std))]
        self.collect_host_commands(Some((id, _press)));
        self.apply_changes(windows);
        #[cfg(all(exact_native, exact_invokers, not(exact_core_no_std)))]
        if kind == EventKind::Press && self.view.dialogs.selected && !changed.is_empty() {
            if let Some(button) = self.idle_invoker(id) {
                self.view.dialogs.openers.push(button);
            }
        }
        Verdict::Accepted
    }

    /// Live views renewed in place by row rebinding since the previous read.
    /// The incremental core retires and creates row slots rather than rebinding in place.
    pub fn take_renewed_views(&mut self) -> Vec<u32> {
        Vec::new()
    }

    #[cfg(exact_native)]
    pub fn install_field_policy(&mut self) {
        self.view.sites.field_policy = true;
    }

    #[cfg(exact_native)]
    pub fn install_field_submit(&mut self) {
        self.view.sites.submit = true;
    }

    #[cfg(exact_native)]
    pub fn install_key_receiver(&mut self) {
        self.view.key_receiver.get_or_insert_default();
    }

    #[cfg(exact_native)]
    pub fn install_hover_receiver(&mut self) {
        self.view.sites.hover = true;
    }

    #[cfg(exact_native)]
    pub fn install_gesture_receiver(&mut self) {}

    #[cfg(exact_native)]
    pub fn key_payload_bound(
        &self,
    ) -> Option<fn(exact_scene::NativeEvent, usize) -> Result<(), &'static str>> {
        Some(check_key_bytes)
    }

    /// The ordered key whose handlers cancelled its native action.
    #[cfg(all(exact_native, exact_host_appkit))]
    pub fn take_prevented_key(&mut self) -> Option<u64> {
        self.window.prevented_key.take()
    }

    #[cfg(exact_native)]
    pub fn native_decision(&self) -> NativeDecision {
        self.view.native_decision
    }

    #[cfg(exact_native)]
    pub fn live_alert_target(&self, target: Target) -> bool {
        self.view
            .scene
            .snapshot()
            .item(target.node)
            .is_some_and(|item| item.node.generation == target.generation)
    }

    /// Update or clear a replaced image node's host-reported natural size in points.
    pub fn set_image_intrinsic(&mut self, node: u32, size: Option<(f32, f32)>) -> Verdict {
        let Some(session) = &mut self.session else {
            return Verdict::Ended;
        };
        let Some(id) = self.view.numbers.resolve(&session.reader(), node) else {
            return Verdict::Dropped;
        };
        let is_image = self
            .view
            .sites
            .site(session.core(), id)
            .is_some_and(|(_, site)| {
                site.node_type == exact_core_plan::vocab::NodeType::Image as u8
            });
        if !is_image {
            return Verdict::AppRefused;
        }
        if let Some((w, h)) = size {
            if !(w.is_finite() && h.is_finite() && w > 0. && h > 0.) {
                return Verdict::AppRefused;
            }
        }
        if session.set_intrinsic_size(id, size).is_err() {
            return Verdict::AppRefused;
        }
        #[cfg(not(exact_core_no_std))]
        if let Some(dim) = size {
            self.host
                .image_intrinsics
                .insert(node, (id.generation, dim));
        } else {
            self.host.image_intrinsics.remove(&node);
        }
        self.view.status.changed(false);
        Verdict::Accepted
    }
}
