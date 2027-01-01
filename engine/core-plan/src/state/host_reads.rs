//! What a host reads from a mounted session, and the commands and sizes it exchanges with it.
use super::*;
use exact_core::{layout_seam::LayoutRefusalKey, scene_names::Names};

/// Why layout refused the last refused turn: the box, and the solver's words or the repair.
pub(super) fn layout_refusal(core: &CoreSession, names: &Names, key: LayoutRefusalKey) -> String {
    let refused = core.refused_box.as_deref().map(|[kept]| kept);
    let refused = refused.filter(|(r, _)| r.1 == CoreFault::LayoutRefused(key));
    let role = refused.and_then(|(r, row)| names.role(r.0).or_else(|| row.as_ref()?.text_role()));
    let target = role.and_then(|(_, name)| Some(format!(" on testId {:?}", name?)));
    let target = target.unwrap_or_default();
    let why = refused.map(|(r, _)| r.2).filter(|why| !why.is_empty());
    let why = why.unwrap_or(key.fix());
    format!("{}{target}: {why}", key.key())
}

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    /// Whether an accepted turn left a choice for this window to restore.
    #[cfg(all(
        exact_restoration_state,
        not(exact_core_no_std),
        any(not(exact_core_product), exact_forget)
    ))]
    pub fn window_choice(&self, id: SlotsId) -> bool {
        self.state
            .as_ref()
            .and_then(|state| state.window_choices.as_ref())
            .is_some_and(|slots| slots.contains(&id.0))
    }

    /// What the session retains beyond its slots, as text two sessions of the same state
    /// agree on: each binding's reads and its readers, the mounted region's reads and its
    /// kept occurrences with their items, reads and bytes. Development builds only.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn retained(&self) -> String {
        use core::fmt::Write;
        let mut out = String::new();
        let Some(state) = self.state.as_ref() else {
            return out;
        };
        for (i, b) in state.graph.bindings.iter().enumerate() {
            writeln!(out, "binding {i} reads {:?}", b.reads).unwrap();
        }
        for (i, r) in state.graph.readers.iter().enumerate() {
            writeln!(out, "source {i} readers {:?}", r.iter().collect::<Vec<_>>()).unwrap();
        }
        if let Some(region) = &state.region {
            if let Some((k, rows)) = &region.rows {
                (k.fns.describe)(rows.as_ref(), &mut out);
            }
            if region.has_sites() {
                writeln!(out, "region reads {:?}", region.reads).unwrap();
            }
            if let Some(windows) = self.windows() {
                windows.describe(&mut out);
            }
        }
        out
    }
    pub fn style_reader(&self) -> crate::paint::Reader<'_> {
        crate::paint::Reader {
            windows: self.window_reader(),
            geometry: self
                .state
                .as_ref()
                .and_then(|state| state.geometry.as_deref()),
            core: &self.core,
            plan: &self.plan,
            paint: self.styles.as_ref().and_then(|s| s.paint()),
        }
    }
    /// Read the admitted router through Contract's settled router slot.
    pub fn route(&self) -> Option<(&exact_core_eval::routes::Routes, &Value)> {
        Some((
            self.state.as_ref()?.routing()?.0,
            self.slot(self.plan.router?)?,
        ))
    }
    /// Whether the mounted region's rows are kept one occurrence at a time, and not
    /// rendered whole; `None` without a region.
    #[doc(hidden)]
    pub fn keeps_rows(&self) -> Option<bool> {
        let region = self.state.as_ref()?.region.as_ref()?;
        Some(
            region.rows.as_ref().is_some_and(|(k, rows)| {
                !k.fns.around || super::rows::beside::keeps(rows.as_ref())
            }),
        )
    }
    /// The fields the mounted region caches for a row, as its last render evaluated them.
    #[doc(hidden)]
    pub fn row_fields(&self, id: SlotId) -> &[(Field, Option<Value>)] {
        let region = self.state.as_ref().and_then(|s| s.region.as_ref());
        region.map_or(&[], |r| self.instances(r, id).fields(id))
    }
    pub fn slot(&self, id: SlotsId) -> Option<&Value> {
        if self.plan.slots.get(id.0 as usize)?.owner.is_some() {
            return None;
        }
        let state = self.state.as_ref()?;
        #[cfg(not(exact_core_no_std))]
        if let Some((_, value)) = state
            .pending_direct_slots
            .iter()
            .find(|(slot, _)| *slot == id)
        {
            return Some(value);
        }
        Some(&state.graph.slots.get(id.0 as usize)?.value)
    }
    pub fn derive(&self, id: DerivesId) -> Option<&Value> {
        let state = self.state.as_ref()?;
        if SELECT & crate::PAGINATED != 0 {
            if let Some(value) = append::committed(&self.plan, state, id) {
                return Some(value);
            }
        }
        Some(&state.graph.slots[state.derives.get(id.0 as usize)?.as_ref()?.slot.0 as usize].value)
    }
    pub fn layout_refusal(&self, key: LayoutRefusalKey) -> String {
        layout_refusal(&self.core, &self.mounted.names, key)
    }
    /// Read a repeated declaration and the test name from the same keyed row.
    pub fn display_site(&self, id: SlotId) -> (Option<u32>, Option<&str>) {
        let row = self.core.repeated_row(id);
        let role = self.mounted.names.role(id).or_else(|| row?.text_role());
        let name = role.and_then(|(_, name)| name);
        (row.and_then(|r| r.declaration()), name)
    }
    pub fn role(&self, id: SlotId) -> Option<(bool, Option<&str>)> {
        let role = self
            .mounted
            .names
            .role(id)
            .or_else(|| self.core.repeated_row(id)?.text_role());
        let has_live_time = self
            .state
            .as_ref()
            .and_then(|s| s.live_times.as_deref())
            .is_some_and(|lt| lt.has_text(id));
        match role {
            Some((shown, name)) => Some((shown || has_live_time, name)),
            None if has_live_time => Some((true, None)),
            None => None,
        }
    }
    /// The instant of a `time`, in Unix milliseconds, and its format.
    pub fn live_time(&self, id: SlotId) -> Option<(f64, &'static str)> {
        let live = self.state.as_ref()?.live_times.as_deref()?;
        live.shown(id)
    }
    /// The valid interval of a progress control in Unix milliseconds and whether it counts down.
    pub fn live_progress(&self, id: SlotId) -> Option<(f64, f64, bool)> {
        self.state.as_ref()?.live_times.as_deref()?.interval(id)
    }
    pub fn journal(&self) -> &[String] {
        &self.journal
    }
    /// Dialog IDs currently opened via `showModal(...)` commands.
    pub fn open_modals(&self) -> Option<&[String]> {
        Some(self.state.as_ref()?.modals.open())
    }
    /// Belongs to the last committed action, never to the host command queue.
    #[cfg(any(
        not(exact_core_product),
        exact_host_appkit,
        exact_key_routes,
        exact_pointer_capture
    ))]
    pub fn stopped_key(&self) -> bool {
        self.state.as_ref().is_some_and(|state| state.stopped_key)
    }
    /// Commands executed by committed actions (`(name, args)`).
    pub fn commands(&self) -> &[(String, Vec<Value>)] {
        self.state.as_ref().map_or(&[], |s| s.commands.as_slice())
    }
    /// Drain pending host commands executed by committed actions.
    pub fn drain_commands(&mut self) -> Vec<(String, Vec<Value>)> {
        self.state
            .as_mut()
            .map_or_else(Vec::new, |s| core::mem::take(&mut s.commands))
    }
    /// Drain commands whose names match `pred` in one single ordered pass, leaving all
    /// other queued commands untouched (`LLP 1258.001` D3).
    pub fn drain_matching_commands(
        &mut self,
        mut pred: impl FnMut(&str) -> bool,
    ) -> Vec<(String, Vec<Value>)> {
        self.drain_command_overloads(|name, _| pred(name))
    }
    /// An element reveal and a virtual list seek share a command name, but
    /// belong to different consumers. Keep the order of both subsequences.
    pub fn drain_command_overloads(
        &mut self,
        mut pred: impl FnMut(&str, usize) -> bool,
    ) -> Vec<(String, Vec<Value>)> {
        let Some(state) = self.state.as_mut() else {
            return Vec::new();
        };
        state
            .commands
            .extract_if(.., |(name, args)| pred(name, args.len()))
            .collect()
    }

    /// Re-prepend previously drained host commands ahead of any commands enqueued later.
    pub fn restore_commands(&mut self, mut prior: Vec<(String, Vec<Value>)>) {
        if let Some(state) = self.state.as_mut() {
            prior.append(&mut state.commands);
            state.commands = prior;
        }
    }
    /// Drain only pending host commands matching `target`, preserving all other commands
    /// (such as `close`) for the host to consume.
    pub fn drain_named_commands(&mut self, target: &str) -> Vec<Vec<Value>> {
        self.drain_matching_commands(|name| name == target)
            .into_iter()
            .map(|(_, args)| args)
            .collect()
    }
    /// Drop uncollected launches before the next continuation can add its own.
    pub fn discard_launches(&mut self) {
        use crate::{host_facts::NATIVE_SHARE, ANDROID_URL_BRIDGE, HOST_COMMANDS};
        if const { SELECT & HOST_COMMANDS != 0 && (ANDROID_URL_BRIDGE || NATIVE_SHARE) } {
            if let Some(state) = self.state.as_mut() {
                state.commands.retain(|(name, args)| {
                    !(name == "openURL" && args.len() == 1
                        || NATIVE_SHARE && name == "share"
                        || cfg!(exact_show_file) && name == "showFile")
                });
            }
        }
    }
    /// Refuse `showModal` / `close` commands whose target is absent or not a dialog/popover.
    /// `close` can also name a search field.
    pub fn select_dialog_commands(&mut self, links: &crate::Links) {
        if let Some(state) = self.state.as_mut() {
            state.dialog_host = Some(links.admission_host());
            #[cfg(not(exact_core_no_std))] // A text root has no field.
            {
                state.names_search = Some(crate::queries::names_search);
            }
        }
    }
    /// Whether the last turn or its mutation continuations reset the router (LLP 1212.000 D4).
    pub fn take_did_reset(&mut self) -> bool {
        self.state
            .as_mut()
            .is_some_and(|s| core::mem::take(&mut s.last_turn_reset))
    }
    /// Evaluate `route_guards` against `router` across ALL visits on ALL retained tabs
    /// (`LLP 1212.000` D4, `LLP 1212.001` D1/D2).
    pub fn check_guards_all_tabs(
        &mut self,
        router: &exact_core_eval::routes::Router,
    ) -> TabGuardVerdict {
        let Some(state) = self.state.as_mut() else {
            return TabGuardVerdict::Allow;
        };
        let (empty, settled) = (BTreeMap::new(), &state.settled.resources);
        let visits = router.tabs.iter().flat_map(|tab| &tab.stack);
        let verdict = guards::check_visits::<DATA>(&self.plan, state, &empty, settled, visits);
        // A place that waits for an answer can hold what the last person opened.
        if verdict == TabGuardVerdict::Hold {
            state.settled.clean = Some(BTreeSet::new());
        }
        verdict
    }
    /// Update or clear a replaced image box's host-reported natural size in points.
    pub fn set_intrinsic_size(
        &mut self,
        id: SlotId,
        size: Option<(f32, f32)>,
    ) -> Result<(), exact_core::CoreVerdict> {
        self.set_intrinsic_sizes([(id, size)])
    }

    /// Replace the natural size and the first baseline that a native view reported.
    #[cfg(any(not(exact_core_product), exact_native))]
    pub fn set_native_measurement(
        &mut self,
        id: SlotId,
        size: Option<(f32, f32)>,
        baseline: Option<f32>,
    ) -> Result<(), exact_core::CoreVerdict> {
        self.core
            .turn(|turn| turn.set_native_measurement(id, size, baseline))
    }

    /// Apply the host's measurements together so layout sees one complete batch.
    pub fn set_intrinsic_sizes(
        &mut self,
        sizes: impl IntoIterator<Item = (SlotId, Option<(f32, f32)>)>,
    ) -> Result<(), exact_core::CoreVerdict> {
        self.core.turn(|turn| {
            for (slot, size) in sizes {
                turn.set_intrinsic_size(slot, size)?;
            }
            Ok(())
        })
    }
    /// Cover or uncover native route headers in layout without mutating authored styles.
    pub fn set_covered_headers(
        &mut self,
        leaving: &[SlotId],
        entering: &[SlotId],
    ) -> Result<(), exact_core::CoreVerdict> {
        self.set_navigation_coverage(leaving, entering, core::iter::empty())
            .map(|_| ())
    }
    /// Close an open modal dialog by `id` (for host-driven Escape / backdrop dismiss).
    pub fn close_modal(&mut self, id: &str) -> bool {
        let state = self.state.as_mut();
        state.is_some_and(|state| state.modals.close(id))
    }
    /// The open dialogs that actions closed since the last call, in order. None on a host that
    /// takes dialog commands.
    #[cfg(not(exact_core_product))]
    pub fn take_closed_dialogs(&mut self) -> Vec<super::modals::ClosedDialog> {
        let state = self.state.as_mut();
        state.map_or_else(Vec::new, |state| state.modals.take_closed())
    }
}
