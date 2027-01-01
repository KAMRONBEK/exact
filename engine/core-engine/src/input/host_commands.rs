//! The window a link opens, and the commands a host drains.
use super::{windows::Asked, *};

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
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
        use exact_engine_api::WindowPlacement;
        let placement = match link_target {
            "_exact_tab" => WindowPlacement::Tab,
            "_exact_separate" => WindowPlacement::Separate,
            _ => WindowPlacement::Automatic,
        };
        self.push_window_intent(Asked::Open(url.to_owned(), target_id, reuse, placement));
        Some(Verdict::Accepted)
    }

    /// Ask for the window that the `target` of a link names, for a host that follows the links
    /// itself. False for a link that stays in its window.
    #[cfg(not(exact_core_no_std))]
    pub fn open_link_window(&mut self, node: u32, url: &str) -> bool {
        let target = self
            .properties(node)
            .as_ref()
            .and_then(carried::target_prop);
        target.is_some_and(|target| self.open_link_target(url, &target).is_some())
    }

    /// Ask for a new window at `url`, for a press that asks for one itself, such as a middle click.
    #[cfg(not(exact_core_no_std))]
    pub fn open_new_window(&mut self, url: &str) {
        self.open_link_target(url, "_blank");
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

    pub(super) fn push_window_intent(&mut self, asked: Asked) {
        #[cfg(not(exact_core_no_std))]
        let issued_epoch = self.window.seen_auth_epoch;
        #[cfg(exact_core_no_std)]
        let issued_epoch = 0u64;
        let intent = match asked {
            Asked::Open(url, target_id, reuse, placement) => WindowIntent::Open {
                placement,
                url,
                target_id,
                reuse,
                issued_epoch,
            },
            Asked::Close => WindowIntent::Close {
                force: false,
                issued_epoch,
            },
        };
        // A window closes once, however often it asks before the host hears it.
        if matches!(intent, WindowIntent::Open { .. }) || !self.window.intents.contains(&intent) {
            self.window.intents.push(intent);
        }
    }

    /// Current shared app-level scheme preference (`0 = system`, `1 = light`, `2 = dark`).
    #[cfg(not(exact_core_no_std))]
    pub fn app_scheme(&self) -> u8 {
        self.window
            .app
            .as_ref()
            .map_or(self.window.local_app_scheme, |app| app.app_scheme())
    }

    /// The id of a reveal that no element on the screen answered, for a development host to
    /// report once.
    #[cfg(any(test, all(target_vendor = "apple", exact_core_dynamic)))]
    pub fn take_missed_reveal(&mut self) -> Option<String> {
        self.window.missed_reveal.take()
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
        // A turn with no revision cannot join tracks from the previous paint.
        #[cfg(exact_motion_results)]
        for command in &mut self.window.resolved_host_commands {
            if let HostCommand::AwaitMotion(_, node) = command {
                *node = 0;
            }
        }
        let commands = core::mem::take(&mut self.window.resolved_host_commands);
        self.accept_commands(commands)
    }

    /// The AppKit presenter applies an instant reveal with its scene or
    /// discards it on refusal. Keep mixed effects in worker order, and a ticket with
    /// the acknowledged commands: each one gets an answer. A reveal with an offset is
    /// always instant.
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
        self.accept_commands(out)
    }

    #[cfg(not(exact_core_no_std))]
    fn accept_commands(&mut self, commands: Vec<HostCommand>) -> Vec<HostCommand> {
        // A refused scene never reaches this drain. End the session before
        // returning to the presenter, which still holds the engine borrow.
        #[cfg(any(not(exact_core_product), exact_restart_session))]
        if let Some(index) = commands
            .iter()
            .position(|c| matches!(c, HostCommand::RestartSession(_)))
        {
            self.window.pending_host_commands.clear();
            self.window.in_flight_host_commands = None;
            self.window.intents.clear();
            #[cfg(any(not(exact_core_product), exact_text_ranges, exact_share_results))]
            self.window.command_calls.clear();
            #[cfg(exact_motion_results)]
            {
                self.window.motions.clear();
                self.window.motion_exits.clear();
            }
            self.queue.clear();
            self.calls.reset();
            self.kept = None;
            self.reply_epoch = None;
            self.url.clear();
            // The first step drops the session. The closing host can finish
            // releasing a large layout in batches after this borrow ends.
            self.retire_step();
            let mut commands = commands;
            commands.swap(0, index);
            commands.truncate(1);
            return commands;
        }
        commands
    }
}
