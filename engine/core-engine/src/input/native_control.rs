//! The edits and context menus of native controls.
use super::*;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    pub(super) fn dispatch_native_control(
        &mut self,
        target: Target,
        kind: exact_scene::NativeEvent,
        event_kind: EventKind,
        value: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        use exact_scene::NativeEvent;
        let Some(id) = self.live_native_slot(target, true) else {
            return Verdict::Dropped;
        };
        #[cfg(exact_choice_keys)]
        if const { SELECT & exact_core_plan::WINDOWS != 0 } {
            if kind == NativeEvent::ControlChange {
                if let Some(key) = value.strip_prefix("choice ") {
                    use exact_scene::Role;
                    let role = self.view.scene.snapshot().role(target.node);
                    if matches!(role, Some(Role::Treeitem | Role::Option)) {
                        return self.move_choice(target.node, key);
                    }
                }
            }
        }
        if kind != NativeEvent::Contextmenu && self.locked_control(id) {
            return Verdict::Dropped;
        }
        #[cfg(all(exact_list_selection, not(exact_core_no_std)))]
        if let (true, NativeEvent::ControlChange, Ok(key)) =
            (cfg!(exact_host_appkit), kind, value.parse())
        {
            if let Some(verdict) = self.move_list_selection(id, key, writes) {
                return verdict;
            }
        }
        let session = self.session.as_ref().expect("mounted target");
        if session.handler(id, event_kind).is_none() {
            #[cfg(exact_list_selection)]
            if let (NativeEvent::ControlChange, Ok(selected)) = (kind, value.parse()) {
                let sample = self.prepare_input(Some(id));
                let session = self.session.as_mut().expect("mounted target");
                if let Some(result) = session.set_row_selected(id, selected, sample) {
                    return self.finish_input(id, event_kind, None, result, writes);
                }
            }
            return Verdict::Accepted;
        }
        if kind == NativeEvent::Contextmenu {
            #[cfg(any(exact_host_appkit, exact_context_events))]
            return match self.gesture_args(target, kind, value, [0.; 2]) {
                Some(args) => self.deliver_action_args(id, event_kind, &args, writes),
                None => Verdict::AppRefused,
            };
            #[cfg(not(any(exact_host_appkit, exact_context_events)))]
            return self.deliver_action(id, event_kind, None, writes);
        }
        let (payload, input_record) = match self.control_value(id, value) {
            Ok(args) => args,
            Err(verdict) => return verdict,
        };
        self.deliver_action_args(id, event_kind, &[payload, input_record], writes)
    }

    #[cfg(exact_choice_keys)]
    fn move_choice(&mut self, focused: u32, key: &str) -> Verdict {
        use crate::host_commands::{RevealPosition, RevealTarget};
        let text = key.strip_prefix("type ");
        let Some(node) = self.seek_choice(
            focused,
            text.unwrap_or(key),
            text.is_some(),
            exact_scene::choices::starts,
        ) else {
            return Verdict::Accepted;
        };
        let Some((_, slot)) = self.mounted_node(node) else {
            return Verdict::Dropped;
        };
        let nearest = RevealPosition::Align {
            block: 3,
            inline: 3,
            smooth: false,
        };
        self.window
            .pending_host_commands
            .push(HostCommand::Reveal(RevealTarget::Choice(slot), nearest));
        Verdict::Accepted
    }
}
