//! The keys that a native host sends to the element that hears them.
use super::*;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// The owner of a held key hears its release also when a sheet covers it or it is disabled.
    pub(crate) fn key_slot(&self, target: Target, up: bool) -> Option<SlotId> {
        if !up {
            return self.live_native_slot(target, true);
        }
        let session = self.session.as_ref()?;
        session.shown_target(&self.view.numbers, target.node, target.generation)
    }

    #[cfg(any(exact_host_appkit, exact_key_routes))]
    pub(crate) fn admits_release(&self, target: Target, value: &str) -> bool {
        let mounted = |scene: &Snapshot, t: &Target| Self::mounted_item(scene, t).is_some();
        crate::carried::released_key(value).is_some()
            && self
                .unshown_end(target)
                .or_else(|| self.displayed(target, mounted))
                .is_some()
    }

    #[cfg(all(exact_key_routes, not(any(exact_host_appkit, exact_android_canvas))))]
    pub fn take_key_decision(&mut self, request: u64) -> Option<NativeDecision> {
        let pending = &mut self.view.key_receiver.as_mut()?.decisions;
        let index = pending.iter().position(|key| key.request == request)?;
        Some(pending.swap_remove(index))
    }

    pub(super) fn dispatch_native_key(
        &mut self,
        target: Target,
        #[cfg_attr(
            not(any(exact_host_appkit, exact_key_routes)),
            allow(unused_variables)
        )]
        request: u64,
        value: &mut String,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        #[cfg(any(exact_host_appkit, exact_key_routes))]
        let released = crate::carried::released_key(value);
        #[cfg(not(any(exact_host_appkit, exact_key_routes)))]
        let released: Option<&str> = None;
        let up = released.is_some();
        let Some(id) = self.key_slot(target, up) else {
            return Verdict::Dropped;
        };
        // Reserve the answer before a listener can change the app.
        #[cfg(all(exact_key_routes, not(any(exact_host_appkit, exact_android_canvas))))]
        if request != 0
            && self
                .view
                .key_receiver
                .as_ref()
                .is_some_and(|receiver| receiver.decisions.len() >= QUEUE_BOUND)
        {
            return Verdict::QueueFull;
        }
        let record = released.unwrap_or(value);
        // The listener can be a page or an ancestor of the focused control.
        let mut focus = Some(target.node);
        let mut record = record;
        if exact_core_plan::EVENT_FACTS {
            if let Some(rest) = record.strip_prefix("\n@") {
                let Some((node, chord)) = rest.split_once('\n') else {
                    return Verdict::AppRefused;
                };
                focus = match node {
                    "" => None,
                    _ => match node.parse::<u32>() {
                        Ok(id) => Some(id),
                        Err(_) => return Verdict::AppRefused,
                    },
                };
                record = chord;
            }
        }
        let (locks, record) = crate::carried::split_locks(record);
        let Some(mut event) = crate::carried::parse_keyboard_event(record) else {
            return Verdict::AppRefused;
        };
        value.clear();
        // A veto belongs to the entire key route, including capture handlers.
        #[cfg(any(exact_host_appkit, exact_key_routes))]
        let prior = self.session.as_mut().unwrap().drain_commands();
        if exact_core_plan::EVENT_FACTS {
            let session = self.session.as_mut().unwrap();
            // The answer to an earlier event says nothing about this key.
            session.drain_named_commands("preventDefault");
            let focused = focus.and_then(|n| self.view.numbers.resolve(&session.reader(), n));
            event.1 = exact_core_plan::with_facts(event.1, session.key_facts(focused, locks));
        }
        let deliver = |engine: &mut Self| {
            #[cfg(any(exact_host_appkit, exact_key_routes))]
            let group = {
                #[cfg(all(exact_android_canvas, exact_focus_groups))]
                {
                    use exact_scene::{flag, Role};
                    let scene = engine.view.scene.snapshot();
                    scene
                        .item(target.node)
                        .is_some_and(|item| item.node.flags & flag::PRESSABLE != 0)
                        && core::iter::successors(scene.parent(target.node), |&id| scene.parent(id))
                            .find_map(|id| match scene.role(id)? {
                                Role::Toolbar
                                | Role::Grid
                                | Role::Tablist
                                | Role::Listbox
                                | Role::Tree => Some(true),
                                Role::Dialog
                                | Role::Alertdialog
                                | Role::Menu
                                | Role::Radiogroup => Some(false),
                                _ => None,
                            })
                            .unwrap_or(false)
                }
                #[cfg(not(all(exact_android_canvas, exact_focus_groups)))]
                false
            };
            #[cfg(any(exact_host_appkit, exact_key_routes))]
            if group
                || engine.view.sites.key_capture
                || engine.view.sites.key_release
                || !engine.view.sites.bubbling_keys.is_empty()
            {
                return engine.dispatch_routed_key(target, id, up, group, event, writes);
            }
            engine.deliver_key(id, EventKind::Key, event, writes)
        };
        let verdict = deliver(self);
        #[cfg(any(exact_host_appkit, exact_key_routes))]
        {
            let session = self.session.as_mut().unwrap();
            let allowed = session.drain_named_commands("preventDefault").is_empty();
            #[cfg(all(exact_key_routes, not(any(exact_host_appkit, exact_android_canvas))))]
            if request != 0 {
                if let Some(receiver) = &mut self.view.key_receiver {
                    receiver.decisions.push(NativeDecision::new(
                        request,
                        target.node,
                        target.generation,
                        u32::from(allowed),
                    ));
                }
            }
            if request == 0 && !cfg!(target_os = "ios") {
                self.view.native_decision = NativeDecision::new(
                    request,
                    target.node,
                    target.generation,
                    u32::from(allowed),
                );
            }
            #[cfg(exact_host_appkit)]
            if request != 0 && !allowed {
                self.window.prevented_key = Some(request);
            }
            session.restore_commands(prior);
        }
        verdict
    }
}
