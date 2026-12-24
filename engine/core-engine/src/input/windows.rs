//! The windows that a turn projects, resets and opens, and the messages it sends to them.
use super::*;

/// Clock batches project each turn immediately but issue window intents together.
#[derive(Default)]
pub(crate) struct WindowCommit {
    routed: bool,
    reset: bool,
    opened: Vec<(String, Option<String>, bool)>,
}

impl WindowCommit {
    pub(crate) fn append(&mut self, next: Self) {
        self.routed |= next.routed;
        self.reset |= next.reset;
        self.opened.extend(next.opened);
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    pub(crate) fn project_changes(&mut self, slots: &[SlotsId], offset_only: bool) -> WindowCommit {
        self.project_window(self.router_changed(slots), offset_only)
    }

    pub(crate) fn router_changed(&self, slots: &[SlotsId]) -> bool {
        ROUTES && self.plan.router.is_some_and(|id| slots.contains(&id))
    }

    pub(crate) fn project_window(&mut self, routed: bool, offset_only: bool) -> WindowCommit {
        if routed {
            self.reproject(self.window.split_geometry());
        }
        let session = self.session.as_mut().expect("committed session");
        #[cfg(feature = "display-list-seek")]
        let display = self.window.display_list_seek;
        #[cfg(not(feature = "display-list-seek"))]
        let display = false;
        if const { SELECT & WINDOWS != 0 && !Self::HOST_REVEALS }
            && !display
            && !session.hostless_lists()
        {
            for (_, args) in
                session.drain_command_overloads(|name, n| name == "scrollIntoView" && n == 7)
            {
                if let [id, key, _, _, _, _, _] = args.as_slice() {
                    let Some(list_id) = id.as_str() else { continue };
                    self.view.forget_frames();
                    let _ = session.seek_window_by_id(list_id, key);
                }
            }
        }
        let commands = session.drain_named_commands("openWindow");
        let mut opened = Vec::new();
        for args in commands {
            if let Some(url) = args.first().and_then(Value::as_str) {
                let reuse_override = args.get(1).and_then(Value::as_bool);
                let (target_id, reuse) =
                    Self::window_target(session, &self.window, url, reuse_override)
                        .unwrap_or((None, reuse_override.unwrap_or(false)));
                opened.push((url.to_owned(), target_id, reuse));
            }
        }
        if offset_only {
            self.view.status.scrolled(session.core());
        } else {
            self.view.status.changed(routed);
        }
        WindowCommit {
            routed,
            reset: session.take_did_reset() && self.record_reset(),
            opened,
        }
    }

    fn collect_surface_messages(&mut self) {
        let Some(session) = self
            .session
            .as_mut()
            .filter(|session| !session.commands().is_empty())
        else {
            return;
        };
        for (_, args) in
            session.drain_command_overloads(|name, arity| name == "postMessage" && arity == 2)
        {
            if let (Some(text), Some(target)) = (args[0].as_str(), args[1].as_str()) {
                self.window.surface_messages.push(crate::SurfaceMessage {
                    target: target.to_owned(),
                    text: text.to_owned(),
                });
            }
        }
    }

    pub(crate) fn apply_changes(&mut self, windows: WindowCommit) {
        self.collect_surface_messages();
        if windows.routed {
            self.sync_window_target();
        }
        if windows.reset {
            self.broadcast_auth_fence_if_attached();
        }
        for (url, target_id, reuse) in windows.opened {
            self.push_open_intent(url, target_id, reuse);
        }
        #[cfg(all(exact_native, not(exact_core_no_std)))]
        self.collect_dialog_commands();
    }
}
