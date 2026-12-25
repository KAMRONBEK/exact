//! Delivers the action that an input selected, and holds what a host installs and reports beside its events.
use super::*;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    #[cfg(any(exact_native, exact_engine_development))]
    pub(in super::super) fn deliver_key(
        &mut self,
        id: SlotId,
        kind: EventKind,
        (key, record): (String, Value),
        writes: &mut Vec<Write>,
    ) -> Verdict {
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
        if record_arg() {
            self.deliver_action(id, kind, Some(record), writes)
        } else if record_arg() {
            self.deliver_action_args(id, kind, &[Value::str(&key), record], writes)
        } else {
            self.deliver_action(id, kind, Some(Value::str(&key)), writes)
        }
    }

    pub(in super::super) fn deliver_action_args(
        &mut self,
        id: SlotId,
        kind: EventKind,
        extra_args: &[Value],
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let sample = self.prepare_input();
        let session = self.session.as_mut().expect("mounted target");
        let result = session.dispatch_at_args(id, kind, extra_args, sample);
        self.finish_input(id, kind, None, result, writes)
    }

    #[cfg(not(any(exact_core_no_std, target_os = "android", target_os = "ios")))]
    pub(in super::super) fn deliver_mouse(
        &mut self,
        id: SlotId,
        release: exact_engine_api::MouseRelease,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let clock = self.prepare_input();
        let session = self.session.as_mut().expect("mounted target");
        let result = session.dispatch_press_at(id, clock, &|session| {
            let node = self.view.numbers.held(id).expect("shown control");
            Self::mouse_record(&self.view, session, node, release)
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
        let sample = self.prepare_input();
        let session = self.session.as_mut().expect("mounted target");
        let result = session.dispatch_at(id, kind, payload, sample);
        self.finish_input(id, kind, None, result, writes)
    }

    pub(in super::super) fn prepare_input(&mut self) -> Option<f64> {
        #[cfg(not(exact_core_no_std))]
        self.sync_geometry_frames();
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
        let session = self.session.as_mut().expect("mounted target");
        let changed = match result {
            Ok(changed) => changed,
            Err(error) => {
                self.log.refused.push((
                    self.log.next_index(),
                    refusal::Reason::Action(ActionRefusal::new(
                        action.or_else(|| session.handler(id, kind)),
                        error,
                        false,
                    )),
                ));
                return Verdict::CommitRefused;
            }
        };
        let offset_only =
            kind == EventKind::Scroll && changed.is_empty() && session.commands().is_empty();
        self.append_writes(&changed, writes);
        let windows = self.project_changes(&changed, offset_only);
        #[cfg(not(exact_core_no_std))]
        self.collect_host_commands(Some(id));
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
        self.view.key_receiver_installed = true;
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
