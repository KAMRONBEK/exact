//! The window a link opens, and the commands a host drains.
use super::*;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    /// Emit the link's window intent before committing a local route (LLP 1212.002 D3).
    pub(in super::super) fn open_link_target(
        &mut self,
        url: &str,
        link_target: &str,
    ) -> Option<Verdict> {
        let named = cfg!(exact_host_appkit)
            && exact_core_plan::native_tables::appkit_window_name(link_target)
            && url.starts_with('/')
            && !url.starts_with("//");
        if !named && !exact_core_plan::native_tables::new_window_target(link_target) {
            return None;
        }
        let session = self.session.as_ref()?;
        let (target_id, reuse) = if named {
            (Some(format!("exact:window:{link_target}")), true)
        } else if link_target.starts_with("_exact_") {
            let reuse = match link_target {
                "_exact_reuse" => Some(true),
                "_exact_auto" => None,
                _ => Some(false),
            };
            let Some(target) = Self::window_target(session, &self.window, url, reuse) else {
                return Some(Verdict::AppRefused);
            };
            target
        } else {
            (None, false)
        };
        self.push_open_intent(url.to_owned(), target_id, reuse);
        Some(Verdict::Accepted)
    }

    pub(super) fn window_target(
        session: &Session<DATA, SELECT>,
        window: &WindowState,
        url: &str,
        reuse: Option<bool>,
    ) -> Option<(Option<String>, bool)> {
        let route = if ROUTES { session.route() } else { None };
        let (routes, _) = route?;
        let key = routes
            .entity_key(url, reuse, window.webpage_origin.as_deref())
            .ok()?;
        let reuse = reuse.unwrap_or_else(|| key.is_some());
        Some((key, reuse))
    }

    pub(super) fn push_open_intent(&mut self, url: String, target_id: Option<String>, reuse: bool) {
        #[cfg(not(exact_core_no_std))]
        let issued_epoch = self.window.seen_auth_epoch;
        #[cfg(exact_core_no_std)]
        let issued_epoch = 0u64;
        self.window.intents.push(WindowIntent::Open {
            url,
            target_id,
            reuse,
            issued_epoch,
        });
    }

    /// Current shared app-level scheme preference (`0 = system`, `1 = light`, `2 = dark`).
    #[cfg(not(exact_core_no_std))]
    pub fn app_scheme(&self) -> u8 {
        self.window
            .app
            .as_ref()
            .map_or(self.window.local_app_scheme, |app| app.app_scheme())
    }

    /// Drain resolved host commands on command-only turns (when `take_revision` returned `None`)
    /// or after revision acknowledgement (`LLP 1258.001` D3).
    #[cfg(not(exact_core_no_std))]
    pub fn take_host_commands(&mut self) -> Vec<HostCommand> {
        // A blocked take also returns None. Keep later commands for the next projection.
        if const { SELECT & exact_core_plan::HOST_COMMANDS == 0 } || self.view.status.in_flight() {
            return Vec::new();
        }
        self.resolve_host_commands();
        core::mem::take(&mut self.window.resolved_host_commands)
    }

    /// The AppKit presenter applies an instant reveal with its scene or
    /// discards it on refusal. Keep mixed effects in worker order. A reveal with an
    /// offset is always instant.
    #[cfg(all(exact_native, exact_host_appkit, not(exact_core_no_std)))]
    pub fn take_frame_reveals(&mut self, shown: Acknowledgement) -> Vec<HostCommand> {
        use HostCommand::{Reveal, RevealInsets};
        use RevealPosition::{Align, Offset};
        let dialogs = &self.view.dialogs.in_flight;
        let flight = &mut self.window.in_flight_host_commands;
        if let Some((_, commands)) = flight {
            let instant = |cmd: &HostCommand| {
                matches!(
                    cmd,
                    RevealInsets(..) | Reveal(_, Align { smooth: false, .. } | Offset(_))
                )
            };
            if dialogs.as_ref().is_none_or(|(_, d)| d.is_empty())
                && matches!(commands.last(), Some(Reveal(..)))
                && commands.iter().all(instant)
            {
                return state::take_commands(flight, shown);
            }
        }
        Vec::new()
    }

    /// Drain host commands bound to an acknowledged revision (in exact post-apply order).
    #[cfg(not(exact_core_no_std))]
    pub fn take_acknowledged_host_commands(
        &mut self,
        shown: exact_scene::Acknowledgement,
    ) -> Vec<HostCommand> {
        if const { SELECT & exact_core_plan::HOST_COMMANDS == 0 } {
            return Vec::new();
        }
        let mut out = state::take_commands(&mut self.window.in_flight_host_commands, shown);
        out.append(&mut self.window.resolved_host_commands);
        out
    }
}
