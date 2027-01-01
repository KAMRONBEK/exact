//! The session's turns on its core: its layout turns, the host's publication, and the
//! core's records of its transactions.
include!("../../../core/src/forward.rs");

use super::{ActionIntents, Demand, Session, State};
use crate::host_facts::HostFacts;
use crate::live_time::TimeContext;
use alloc::{borrow::ToOwned, string::String, vec::Vec};
use exact_core::layout_seam::{Constraints, RefreshFonts, RootMargins};
use exact_core::{
    style_ir::BodyFont, CoreFault, CoreSession, CoreVerdict, HostPublication, RefusalCause, SlotId,
    Turn,
};
use exact_core_data::viewport::Sample;
use exact_core_eval::routes::ViewportGeometry;
use exact_plan::{Plan, SlotsId, Value};

impl State {
    /// Resolve the table once for both `t` and `exactTime().resolvedLocale`.
    /// Only a host resource needs the full sample and its rollback value.
    pub(super) fn stage_host_facts<'p, const DATA: bool>(
        &mut self,
        plan: &'p Plan,
        mut facts: Option<HostFacts>,
        #[cfg(exact_localized)] pending: Option<&super::locale::Device>,
    ) -> (Option<(SlotsId, &'p str)>, Option<HostFacts>) {
        #[cfg(exact_localized)]
        let locale = plan.locale.and_then(|slot| {
            let device = pending.or(self.locale.as_deref())?;
            Some((slot, plan.str(device.table())))
        });
        #[cfg(not(exact_localized))]
        let locale: Option<(SlotsId, &str)> = {
            debug_assert!(plan.locale.is_none());
            None
        };
        let previous = self.data.as_mut().filter(|_| DATA).and_then(|data| {
            if let Some((_, table)) = locale {
                data.host_facts()?;
                table.clone_into(&mut facts.get_or_insert_with(HostFacts::default).resolved_locale);
            }
            data.replace_host_facts(facts?)
        });
        (locale, previous)
    }
}

pub(super) fn refresh_rows(rows: &[usize]) -> ActionIntents {
    ActionIntents {
        demands: exact_core::small_map(rows.iter().map(|&i| (i, Demand::Refresh))),
        ..Default::default()
    }
}

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    forward_methods! { Session;
        /// Take the layout release queue at shutdown, leaving the session ready to drop.
        pub fn take_layout_retirement(&mut self) -> Option<exact_core::layout_seam::LayoutRetirement>;
        /// The reservation bounds for this session's turns.
        pub fn limits(&mut self) -> &mut exact_core::journal::Limits;
        /// Opt-in native button caption sizing policy (`LLP 1258.003` D1).
        pub fn set_native_button_sizing(&mut self, enabled: bool);
        /// Bump the layout driver's environment revision (Dynamic Type, Bold Text,
        /// locale, or registered fonts changed) so cached text runs re-shape.
        pub fn set_layout_env_revision(&mut self, rev: u64);
        #[cfg(exact_button_metrics)]
        pub fn replace_button_metrics(
            &mut self,
            next: alloc::rc::Rc<exact_core::layout_seam::ButtonMetrics>,
        ) -> Result<(), CoreVerdict>;
        /// Record the layout that the host shows, before its texts answer otherwise.
        #[cfg(exact_host_appkit)]
        pub fn settle_layout(&mut self);
        #[cfg(exact_host_appkit)]
        pub fn remeasure_text(&mut self) -> Result<(), CoreVerdict>;
        pub fn refresh_fonts(&mut self, refresh: RefreshFonts) -> Result<(), CoreVerdict>;
        /// Constrain every root to a new viewport in one layout turn.
        pub fn resize_roots(
            &mut self,
            roots: &[SlotId],
            space: Constraints,
        ) -> Result<(), CoreVerdict>;
        pub fn reader(&self) -> exact_core::scene_delta::ReaderProjection;
        pub fn take_revision(&mut self) -> Option<exact_core::scene_delta::PublishedRevision>;
        pub fn acknowledge(&mut self, epoch: u64) -> Result<(), CoreFault>;
        /// Give back what a bulk revision grew the pending delta's records to, once it is
        /// taken.
        pub fn release_records(&mut self);
    }

    pub fn core(&self) -> &CoreSession {
        &self.core
    }

    /// The mode of the window, as the tuple that a token's slices count.
    pub fn mode(&self) -> u32 {
        #[cfg(exact_theme_modes)]
        {
            crate::modes::tuple(&self.plan, self.core.modes().window)
        }
        #[cfg(not(exact_theme_modes))]
        {
            0
        }
    }

    /// The mounted ancestor a height handle can resize, checked again
    /// when a queued gesture arrives.
    pub fn height_owner(&self, handle: SlotId) -> Option<SlotId> {
        use exact_core::scene_delta::columns::Value;
        let reader = self.reader();
        let row = reader.get(handle)?;
        let columns = row.properties.carried()?;
        let Value::Str(name) = columns.get(exact_schema::PropId::HeightDragFor as u16)? else {
            return None;
        };
        use exact_core::scene_delta::StringProperty;
        use exact_core::style_ir::{Display, StyleValue};

        if name.with_str(str::is_empty) {
            return None;
        }
        let mut row = row;
        let mut owner = None;
        loop {
            let layout = row.layout?;
            if layout.display == Display::None
                || row.properties.flag(exact_schema::PropId::Disabled as u16) == Some(true)
            {
                return None;
            }
            if row.id != handle && row.properties.string(StringProperty::Id).as_ref() == Some(name)
            {
                if owner.is_some() {
                    return None;
                }
                owner = Some(row.id);
            }
            let Some(parent) = layout.parent else { break };
            row = reader.get(parent)?;
        }
        let owner = owner?;
        let style = self.core.computed_style(owner)?;
        let points = match style.height {
            StyleValue::Length(units) => units as f32 / 64.,
            StyleValue::Points(bits) => f32::from_bits(bits),
            _ => return None,
        };
        (style.border_box && points.is_finite() && points >= 0.).then_some(owner)
    }

    #[cfg(target_os = "macos")]
    pub fn scroll_gutters(&self, id: SlotId) -> [u8; 2] {
        self.core
            .layout_driver()
            .map_or([0; 2], |d| d.scroll_gutters(id))
    }

    #[cfg(target_os = "macos")]
    pub fn set_scroll_gutters(&mut self, id: SlotId, gutters: [u8; 2]) -> Result<(), CoreVerdict> {
        self.core.turn(|turn| turn.set_scroll_gutters(id, gutters))
    }

    pub fn present_height(&mut self, id: SlotId, height: Option<f32>) -> Result<(), CoreVerdict> {
        self.core.turn(|turn| turn.present_height(id, height))
    }

    /// Commit a drag and both pane allocations together.
    pub fn set_split_width(&mut self, index: usize, width: u32) -> Result<bool, CoreVerdict> {
        let Some(state) = self.state.as_mut() else {
            return Ok(false);
        };
        let Some(routes) = state.routes_mut() else {
            return Ok(false);
        };
        let Some(split) = routes.splits().get(index) else {
            return Ok(false);
        };
        let old = split.width;
        if width == old {
            return Ok(false);
        }
        routes.choose_width(index, width);
        let snapshot = state.split_saved_styles.clone();
        let geom = state.split_geometry.unwrap_or_default();
        if let Err(error) = self
            .core
            .turn(|turn| super::splits::apply_column_styles(&self.plan, state, None, turn, geom))
        {
            state.split_saved_styles = snapshot;
            state.routes_mut().unwrap().choose_width(index, old);
            return Err(error);
        }
        Ok(true)
    }

    /// Set or clear host-reported container bounds (in points) for a presented modal group
    /// (`modal_group != 0`), re-applying modal pane layout constraints in one turn (`P1`).
    /// Passing `None` clears the override and restores authored pane styles.
    /// Returns `Err(CoreVerdict::Refused(InvalidPlan))` when `bounds` are not representable as
    /// positive layout constraints (`P13`), and rolls back pane bookkeeping on turn refusal.
    pub fn set_modal_container_bounds(
        &mut self,
        modal_group: u32,
        bounds: Option<(f32, f32)>,
    ) -> Result<bool, CoreVerdict> {
        if modal_group == 0 || self.plan.router.is_none() {
            return Ok(false);
        }
        let next = match bounds {
            Some((w, h)) => {
                let Some(c) =
                    Constraints::from_points(w, h).filter(|c| c.width > 0 && c.height > 0)
                else {
                    return Err(CoreVerdict::Refused(RefusalCause::Fault(
                        CoreFault::InvalidPlan,
                    )));
                };
                Some((c.width, c.height))
            }
            None => None,
        };
        let Some(state) = self.state.as_mut() else {
            return Ok(false);
        };
        let prev_entry = state
            .split_saved_styles
            .modal_bounds
            .get(&modal_group)
            .copied();
        if prev_entry == next {
            return Ok(false);
        }
        let snapshot = state.split_saved_styles.clone();
        match next {
            Some(pair) => {
                state
                    .split_saved_styles
                    .modal_bounds
                    .insert(modal_group, pair);
            }
            None => {
                state.split_saved_styles.modal_bounds.remove(&modal_group);
            }
        }
        let geom = state.split_geometry.unwrap_or_default();
        let plan = &self.plan;
        let result = self
            .core
            .turn(|turn| super::splits::apply_column_styles(plan, state, None, turn, geom));
        if result.is_err() {
            state.split_saved_styles = snapshot;
            return result.map(|()| false);
        }
        Ok(true)
    }
    /// Constrain every root to a new viewport at a new body font in one layout turn.
    pub fn resize_session(
        &mut self,
        roots: &[SlotId],
        space: Constraints,
        body: BodyFont,
    ) -> Result<(), CoreVerdict> {
        self.resize_sample(
            roots,
            space,
            body,
            [space.width as f32 / 64., space.height as f32 / 64.],
        )
        .map_err(|error| match error {
            super::ActionError::Core(verdict) => verdict,
            _ => CoreVerdict::Refused(RefusalCause::Fault(CoreFault::InvalidPlan)),
        })
    }
    /// Lay the mounted boxes out in another viewport and read the largest size of a root in 1/64
    /// px. A `fit` takes the width from the content: the least if `true`, else the widest. The
    /// session keeps its layout, and the plan does not see the other viewport.
    pub fn measure_roots(
        &mut self,
        roots: &[SlotId],
        space: Constraints,
        points: [f32; 2],
        env: Option<exact_core::layout_seam::LayoutEnv>,
        fit: Option<bool>,
        margins: RootMargins,
    ) -> Result<[i32; 2], CoreFault> {
        self.core.trial(|turn| {
            if let Some(env) = env {
                turn.set_layout_env(env)?;
            }
            turn.set_font_viewport(points)?;
            let mut size = [0; 2];
            for &root in roots {
                turn.constrain_root(root, space)?;
                if let Some(least) = fit {
                    turn.fit_width(root, least)?;
                }
            }
            for &root in roots {
                let [width, height] = turn.outer_size(root, space.width, margins)?;
                size = [size[0].max(width), size[1].max(height)];
            }
            Ok(size)
        })
    }
    pub fn resize_sample(
        &mut self,
        roots: &[SlotId],
        space: Constraints,
        body: BodyFont,
        points: [f32; 2],
    ) -> Result<(), super::ActionError> {
        self.resize_sample_using(roots, space, body, points, |_| Ok(()))
    }

    pub fn resize_sample_using(
        &mut self,
        roots: &[SlotId],
        space: Constraints,
        host: BodyFont,
        points: [f32; 2],
        change: impl FnOnce(&mut Turn<'_>) -> Result<(), CoreFault>,
    ) -> Result<(), super::ActionError> {
        let width = (space.width / 64).max(0) as u32;
        let split = self
            .state
            .as_ref()
            .and_then(|s| s.split_geometry)
            .map(|prev| {
                let mut next = match prev.hinge {
                    Some(h) => ViewportGeometry::with_separating_hinge(
                        width,
                        prev.dual_screen,
                        true,
                        h.x_px,
                        h.width_px,
                    ),
                    None => ViewportGeometry::new(width, prev.dual_screen),
                };
                next.compact_split = prev.compact_split;
                next
            });
        self.resize_with(
            roots,
            space,
            host,
            split,
            |sample| Sample { points, ..sample },
            |turn| {
                change(turn)?;
                turn.set_font_viewport(points)
            },
        )
    }

    /// Atomically apply a complete viewport, `LayoutEnv`, `exactViewport()` sample, and
    /// split geometry in one staged turn (`LLP 1245.000` S1), rolling back all copies
    /// on refusal.
    pub fn resize_env_sample(
        &mut self,
        roots: &[SlotId],
        space: Constraints,
        host: BodyFont,
        viewport_sample: Sample,
        env: Option<exact_core::layout_seam::LayoutEnv>,
        split_geom: Option<ViewportGeometry>,
    ) -> Result<(), super::ActionError> {
        #[cfg(all(exact_visibility_motion, not(exact_core_no_std)))]
        let previous = self
            .state
            .as_mut()
            .and_then(|s| s.live_times.as_mut())
            .map(|t| t.preferences(viewport_sample.preferences));
        let result = self.resize_with(
            roots,
            space,
            host,
            split_geom,
            |_| viewport_sample,
            |turn| {
                if let Some(env) = env {
                    turn.set_layout_env(env)
                } else {
                    turn.set_font_viewport(viewport_sample.points)
                }
            },
        );
        #[cfg(all(exact_visibility_motion, not(exact_core_no_std)))]
        if result.is_err() {
            if let Some((times, bits)) = self
                .state
                .as_mut()
                .and_then(|s| s.live_times.as_mut())
                .zip(previous)
            {
                times.preferences(bits);
            }
        }
        result
    }

    fn resize_with(
        &mut self,
        roots: &[SlotId],
        space: Constraints,
        host: BodyFont,
        split_geom: Option<ViewportGeometry>,
        next_sample: impl FnOnce(Sample) -> Sample,
        change: impl FnOnce(&mut Turn<'_>) -> Result<(), CoreFault>,
    ) -> Result<(), super::ActionError> {
        let body = self.state.effective(host)?;
        // Before every other edit: a page that no edit has reached since its first layout then takes
        // its new size without the work that its first edit asks for (LLP 1186.006).
        let size = |turn: &mut Turn<'_>| {
            roots
                .iter()
                .try_for_each(|&id| turn.constrain_root(id, space))
        };
        let edit = move |turn: &mut Turn<'_>| {
            change(turn)?;
            turn.set_body_font(roots, body)
        };
        let prev_split_geom = if self.plan.router.is_some() {
            split_geom.and_then(|next_geom| {
                let state = self.state.as_mut()?;
                let prev = state.split_geometry.replace(next_geom);
                Some((prev, next_geom))
            })
        } else {
            None
        };
        let previous = if DATA {
            self.state
                .as_mut()
                .and_then(|s| s.data.as_mut())
                .and_then(|d| d.viewport_sample_mut())
                .and_then(|sample| sample.resize(next_sample(*sample), host.points()))
        } else {
            None
        };
        let Some(previous) = previous else {
            let plan = &self.plan;
            let mut state_ref = self.state.as_mut();
            let pane_before = prev_split_geom
                .as_ref()
                .and_then(|_| state_ref.as_deref().map(|s| s.split_saved_styles.clone()));
            #[cfg(all(exact_visibility_motion, not(exact_core_no_std)))]
            let mut finished = None;
            let result = self
                .core
                .turn(|turn| {
                    size(turn)?;
                    edit(turn)?;
                    if let (Some(state), Some((_, geom))) =
                        (state_ref.as_deref_mut(), prev_split_geom)
                    {
                        super::splits::apply_column_styles(plan, state, None, turn, geom)?;
                    }
                    #[cfg(all(exact_visibility_motion, not(exact_core_no_std)))]
                    if let Some(state) = state_ref.as_deref() {
                        if let Some(times) = state.live_times::<SELECT>() {
                            finished = times.finish_reduced(turn, state.now_ms)?;
                        }
                    }
                    Ok(())
                })
                .map_err(super::ActionError::Core);
            #[cfg(all(exact_visibility_motion, not(exact_core_no_std)))]
            if result.is_ok() {
                if let Some((times, next)) =
                    state_ref.and_then(|s| s.live_times.as_mut()).zip(finished)
                {
                    **times = next;
                }
            }
            if result.is_err() {
                if let (Some(state), Some((prev, _))) = (self.state.as_mut(), prev_split_geom) {
                    state.split_geometry = prev;
                    if let Some(saved) = pane_before {
                        state.split_saved_styles = saved;
                    }
                }
            }
            self.state.resized(host, result)?;
            #[cfg(exact_visit_visible)]
            self.cover_visits();
            return Ok(());
        };
        let result = self.settle(
            &Default::default(),
            |_, state, turn| {
                let refused = |fault| CoreVerdict::Refused(RefusalCause::Fault(fault));
                size(turn).map_err(|fault| super::ActionError::Core(refused(fault)))?;
                let data = state.data.as_ref().expect("viewport source");
                Ok(refresh_rows(data.sampled_rows()))
            },
            |turn, _| edit(turn),
        );
        if result.is_err() {
            let state = self.state.as_mut().expect("sampled viewport");
            if let Some((prev, _)) = prev_split_geom {
                state.split_geometry = prev;
            }
            *state
                .data
                .as_mut()
                .and_then(|d| d.viewport_sample_mut())
                .expect("viewport source") = previous;
        }
        self.state.resized(host, result.map(drop))?;
        #[cfg(exact_visit_visible)]
        self.cover_visits();
        Ok(())
    }

    /// Update the synchronous `exactSurface("terminal")` sample without triggering a layout
    /// resize (LLP 1211 D6).
    pub fn update_terminal_surface(
        &mut self,
        next: exact_core_data::terminal_surface::Sample,
    ) -> Result<bool, super::ActionError> {
        let Some(data) = self.data_mut() else {
            return Ok(false);
        };
        let Some(previous) = data.replace_terminal_surface(next) else {
            return Ok(false);
        };
        let intents = refresh_rows(data.surface_rows());
        let result = self.settle_intents(intents);
        if result.is_err() {
            self.data_mut()
                .expect("terminal surface source")
                .replace_terminal_surface(previous);
        }
        result.map(|_| true)
    }

    pub(super) fn settle_intents(
        &mut self,
        intents: ActionIntents,
    ) -> Result<Vec<SlotsId>, super::ActionError> {
        self.settle(&Default::default(), |_, _, _| Ok(intents), |_, _| Ok(()))
    }

    /// Requests what the guards wait for after a `reset`, when no mutation runs any more. The turn
    /// before has `asked` for some of it.
    pub(super) fn ask_guards(&mut self, reset: bool, asked: &[usize]) {
        let sending = self.data().is_some_and(|data| data.sending());
        if reset && sending {
            // The server may not know of the sign-out yet, so these answers can be the last
            // person's.
            let next = self.next_ticket();
            if let Some(state) = self.state.as_mut() {
                state.kept_from = next;
            }
        }
        let Some(state) = self.state.as_mut().filter(|s| s.guards_ask && !sending) else {
            return;
        };
        state.guards_ask = false;
        let mut intents = ActionIntents::default();
        let needed = state.route_guards.iter().flat_map(|g| &g.resources);
        let known = |r: &usize| asked.contains(r) || state.settled.resources.contains(r);
        for &resource in needed.filter(|r| !known(r)) {
            intents.demands.insert(resource, Demand::Refresh);
        }
        if !intents.demands.is_empty() {
            // The turn that called `reset` has committed, so it does not fail with this one.
            let _ = self.settle_intents(intents);
            self.state.as_mut().unwrap().last_turn_reset = reset;
        }
    }

    /// Force-refresh all mounted resources backed by `sources` (or all non-runner-owned
    /// resources when `sources` is empty) without requiring a dummy `terminal.seq` argument
    /// (`ibex3` LLP 0016.001 §3.3).
    pub fn refresh_terminal_sources(
        &mut self,
        sources: &[&str],
    ) -> Result<bool, super::ActionError> {
        if !DATA {
            return Ok(false);
        }
        let mut intents = ActionIntents::default();
        for (i, row) in self.plan.resources.iter().enumerate() {
            let name = self.plan.str(row.source);
            if !exact_plan::runner_owned_source(name)
                && (sources.is_empty() || sources.contains(&name))
            {
                intents.demands.insert(i, Demand::Refresh);
            }
        }
        if intents.demands.is_empty() {
            return Ok(false);
        }
        self.settle_intents(intents).map(|_| true)
    }

    /// Current host-owned facts held by the session's data book, when linked.
    pub fn host_facts(&self) -> Option<&HostFacts> {
        self.data()?.host_facts()
    }

    /// A pane change refreshes just the subscribed surfaces. Roll back on refusal.
    #[cfg(exact_visible_visits)]
    pub fn set_presented_visits(
        &mut self,
        next: alloc::vec::Vec<crate::host_facts::RouteAllocation>,
    ) -> Result<bool, super::ActionError> {
        use crate::host_facts::{is_surface, NAVIGATION_SURFACE};
        let Some(facts) = self.host_facts() else {
            return Ok(false);
        };
        if facts.navigation.as_deref() == Some(&next[..]) {
            return Ok(false);
        }
        self.update_host_value(
            ActionIntents::default(),
            false,
            Some(next.into()),
            |plan, row| is_surface(plan, row, NAVIGATION_SURFACE),
            |facts, next| core::mem::replace(&mut facts.navigation, next),
        )
    }

    /// Change only the subscribed page rows. Large surface answers stay in place.
    pub fn set_window_page(
        &mut self,
        page: exact_plan::page::Page,
    ) -> Result<bool, super::ActionError> {
        let current = self
            .host_facts()
            .and_then(|f| f.window_page)
            .unwrap_or_default();
        if current == page {
            return Ok(false);
        }
        let mut intents = ActionIntents::default();
        let counting = current.hidden != page.hidden
            && self
                .host_facts()
                .is_some_and(HostFacts::samples_frames_on_visibility);
        if counting {
            self.sample_frames(&mut intents);
        }
        // An unchanged sample on departure must still allow the next one on return.
        self.update_host_value(
            intents,
            counting,
            Some(page),
            |plan, row| crate::host_facts::reads_window(plan, row, Some((current, page))),
            |facts, next| core::mem::replace(&mut facts.window_page, next),
        )
    }

    /// The engine has checked the record against all the readers of this name.
    pub fn set_surface_record(
        &mut self,
        name: &str,
        json: Option<&str>,
    ) -> Result<bool, super::ActionError> {
        if self
            .host_facts()
            .and_then(|f| f.surfaces.get(name))
            .map(String::as_str)
            == json
        {
            return Ok(false);
        }
        self.update_host_value(
            ActionIntents::default(),
            false,
            json.map(String::from),
            |plan, row| crate::host_facts::is_surface(plan, row, name),
            |facts, next| facts.replace_surface(name, next),
        )
    }

    /// `keep` stores the value also when no resource has to refresh.
    fn update_host_value<T>(
        &mut self,
        mut intents: ActionIntents,
        keep: bool,
        next: T,
        reads: impl Fn(&Plan, &exact_plan::ResourcesRow) -> bool,
        replace: impl Fn(&mut HostFacts, T) -> T,
    ) -> Result<bool, super::ActionError> {
        let Some(data) = self.state.as_mut().and_then(|s| s.data.as_mut()) else {
            return Ok(false);
        };
        for &i in data.host_fact_rows() {
            if reads(&self.plan, &self.plan.resources[i]) {
                intents.demands.insert(i, Demand::Refresh);
            }
        }
        if intents.demands.is_empty() {
            if let Some(facts) = data.host_facts_mut().filter(|_| keep) {
                replace(facts, next);
            }
            return Ok(false);
        }
        let Some(facts) = data.host_facts_mut() else {
            return Ok(false);
        };
        let previous = replace(facts, next);
        let result = self.settle_intents(intents);
        if result.is_err() {
            if let Some(facts) = self.data_mut().and_then(|data| data.host_facts_mut()) {
                replace(facts, previous);
            }
        }
        result.map(|_| true)
    }

    fn sample_frames(&self, intents: &mut ActionIntents) {
        let Some(facts) = self.host_facts() else {
            return;
        };
        for (i, row) in self.plan.resources.iter().enumerate() {
            if self.plan.str(row.source) == exact_plan::FRAMES
                && crate::host_facts::project(&self.plan, row, facts).as_ref()
                    != self.resource_value(i)
            {
                intents.demands.insert(i, Demand::Refresh);
            }
        }
    }

    /// Read the host's current counts into the mounted `exactFrames()` resources.
    pub fn refresh_frame_counts(&mut self) -> Result<bool, super::ActionError> {
        let mut intents = ActionIntents::default();
        self.sample_frames(&mut intents);
        if intents.demands.is_empty() {
            return Ok(false);
        }
        self.settle_intents(intents).map(|_| true)
    }

    /// Settle the locale, host resources and live time elements in one turn.
    pub fn update_host_facts(&mut self, next: HostFacts) -> Result<bool, super::ActionError> {
        let Some(state) = self.state.as_mut() else {
            return Ok(false);
        };
        let next_ctx = state
            .live_times
            .as_ref()
            .map(|_| TimeContext::from_host_facts(&next));
        #[cfg(exact_localized)]
        let device =
            super::locale::Device::sample(&self.plan, Some(&next), state.locale.as_deref());
        let (locale, previous) = state.stage_host_facts::<DATA>(
            &self.plan,
            Some(next),
            #[cfg(exact_localized)]
            device.as_deref(),
        );
        let mut intents = match &state.data {
            Some(data) if previous.is_some() => refresh_rows(data.host_fact_rows()),
            _ => ActionIntents::default(),
        };
        if let Some((slot, table)) = locale {
            #[cfg(exact_localized)]
            if let Some((id, value)) = device.as_ref().and_then(|d| d.format(&self.plan, table)) {
                if self.slot(id) != Some(&value) {
                    intents.writes.push((id, value));
                }
            }
            if self.slot(slot).and_then(Value::as_str) != Some(table) {
                intents.writes.push((slot, Value::str(table)));
            }
        }
        let changed = if previous.is_none() && intents.writes.is_empty() {
            next_ctx.map_or(Ok(false), |ctx| self.set_time_context(ctx))?
        } else {
            let prev_ctx = self
                .state
                .as_mut()
                .and_then(|s| s.live_times.as_mut())
                .zip(next_ctx)
                .map(|(lt, ctx)| {
                    lt.context_changed = *lt.context != ctx;
                    core::mem::replace(&mut lt.context, ctx.into())
                });
            let result = self.settle_intents(intents);
            if result.is_err() {
                if let Some(state) = self.state.as_mut() {
                    if let (Some(data), Some(previous)) = (state.data.as_mut(), previous) {
                        data.replace_host_facts(previous);
                    }
                    if let (Some(lt), Some(prev_ctx)) = (state.live_times.as_mut(), prev_ctx) {
                        lt.context = prev_ctx;
                        lt.context_changed = false;
                    }
                }
            }
            result?;
            true
        };
        #[cfg(exact_localized)]
        if let Some(device) = device {
            self.state.as_mut().unwrap().locale = Some(device);
        }
        Ok(changed)
    }

    /// Update `<time datetime=...>` wall-clock and locale context in a presentation turn.
    pub fn set_time_context(&mut self, next_ctx: TimeContext) -> Result<bool, super::ActionError> {
        self.stage_live_times(Some(&next_ctx))
    }

    /// Presentation-only tick for due `<time datetime=...>` nodes.
    pub(super) fn tick_live_times(&mut self) -> Result<Vec<SlotsId>, super::ActionError> {
        self.stage_live_times(None)?;
        Ok(Vec::new())
    }

    fn stage_live_times(&mut self, next: Option<&TimeContext>) -> Result<bool, super::ActionError> {
        if const { SELECT & crate::CARRIED == 0 } {
            return Ok(false);
        }
        let Some(times) = self.state.as_mut().and_then(|s| s.live_times.as_mut()) else {
            return Ok(false);
        };
        if next == Some(&times.context) {
            return Ok(false);
        }
        let context = next.unwrap_or(&times.context);
        let mut names = self.mounted.names.clone();
        let now_ms = self.now_ms;
        let (next_lt, mutated) = self
            .core
            .turn(|turn| times.stage(turn, &mut names, now_ms, context))
            .map_err(super::ActionError::Core)?;
        self.mounted.names = names;
        **times = next_lt;
        Ok(mutated)
    }
    /// Freeze the reader for a host revision just taken.
    pub fn taken(
        &mut self,
        host: &mut HostPublication,
        revision: Option<u64>,
    ) -> Result<(), CoreFault> {
        host.taken(&mut self.core, revision)
    }
    /// Settle the host's receipt for the revision in flight: present it, or recover.
    pub fn settle_receipt(
        &mut self,
        host: &mut HostPublication,
        revision: u64,
        present: bool,
    ) -> Result<(), CoreFault> {
        host.settle(&mut self.core, revision, present)
    }
    /// Append a line to the session's journal buffer.
    pub fn push_log(&mut self, line: String) {
        self.journal.push(line);
    }

    /// Forget the core's record of every settled transaction but the last refusal's, which
    /// the core reports as its status: what a host that forgets the turns it has read leaves.
    pub fn forget_outcomes(&mut self) {
        self.core.forget_settled_outcomes();
    }
}
