//! Optional origin action hooks, direct slot settlement, and state inspection helpers
//! on [`Session`] (non-`no_std` builds only; zero cost when unused).
#![cfg(not(exact_core_no_std))]

use super::*;
use crate::sites::{node_bindings, BindingKey};
use alloc::rc::Rc;
use core::cell::RefCell;
use exact_core_eval::ResourcePart;

mod failures;
mod geometry;
use failures::FailureTarget;
pub use geometry::{geometry_record, Geometry, RangeReader};

/// A session's host preferences for declared root `state ... persist` values.
/// Return `None` for absent or unreadable settings. Saves follow accepted turns.
pub trait RootSettings: Send + Sync {
    fn load(&self, plan: &Plan, id: SlotsId) -> Option<Value>;
    fn save(&self, plan: &Plan, id: SlotsId, value: &Value);
    /// Remove the saved value. Shared settings pass `initial` to the other open windows.
    #[cfg(any(not(exact_core_product), exact_forget))]
    fn forget(&self, _plan: &Plan, _id: SlotsId, _initial: &Value) {}
}

#[cfg(all(exact_restoration_state, any(not(exact_core_product), exact_forget)))]
impl State {
    pub(super) fn record_window_choices(
        &mut self,
        plan: &Plan,
        assigned: &[SlotsId],
        forgotten: &[(SlotsId, Value)],
    ) {
        if plan.has_restoration_state() {
            for &id in assigned {
                if plan
                    .restoration_state
                    .binary_search_by_key(&id.0, |row| row.slot.0)
                    .is_ok()
                {
                    self.window_choices
                        .get_or_insert_with(Default::default)
                        .insert(id.0);
                }
            }
            if let Some(choices) = &mut self.window_choices {
                for (id, _) in forgotten {
                    choices.remove(&id.0);
                }
            }
        }
    }
}

/// Visit each mounted slot in document order, including rows without a plan site.
fn preorder<'a>(
    reader: &'a exact_core::scene_delta::ReaderProjection,
    roots: &[SlotId],
) -> impl Iterator<Item = (u32, SlotId)> + 'a {
    let mut stack: Vec<_> = roots.iter().rev().map(|&slot| (0, slot)).collect();
    core::iter::from_fn(move || {
        let (depth, slot) = stack.pop()?;
        let order = reader.child_order(slot);
        stack.extend(
            (0..order.len())
                .rev()
                .filter_map(|i| Some((depth + 1, order.get(i)?))),
        );
        Some((depth, slot))
    })
}

impl State {
    fn resource_flag(&self, index: usize, part: ResourcePart) -> bool {
        self.data
            .as_ref()
            .and_then(|data| self.graph.slots.get(data.cell(index, part)))
            .is_some_and(|slot| slot.value == Value::Bool(true))
    }
}

impl<const DATA: bool, const SELECT: u32> Admitted<DATA, SELECT> {
    /// Attach a store before boot. A plan without a store uses its initializers.
    pub fn set_root_settings(&mut self, settings: alloc::sync::Arc<dyn RootSettings>) {
        self.settings = Some(settings);
    }

    /// The attached store, for a host that shares it between sessions.
    pub fn root_settings(&self) -> Option<&alloc::sync::Arc<dyn RootSettings>> {
        self.settings.as_ref()
    }
}

/// Hook registered by an origin collection engine to observe marked action write sites
/// and receive per-commit conclusion notifications.
pub trait ActionHook {
    /// Byte offsets (ascending) of marked write sites in `action`, or `None` for plain eval.
    fn markers(&self, action: ActionsId) -> Option<&[u32]>;

    /// Evaluate a marked action with `exact_core_eval::run_marked`, pushing any staged
    /// collection writes (`window`, `pending`, `result`) into `writes` and log lines into `journal`.
    #[allow(clippy::too_many_arguments)]
    fn eval_marked(
        &mut self,
        plan: &Plan,
        action: ActionsId,
        steps: &[Step],
        scope: &mut dyn Scope,
        slot_values: &[Value],
        writes: &mut Vec<(SlotsId, Value)>,
        journal: &mut Vec<String>,
    ) -> Result<(), Trap>;

    /// Invoked once per `settle` commit boundary (`refused == true` when rolled back).
    fn commit_concluded(&mut self, refused: bool);
}

#[derive(Default)]
struct SavedLabels {
    refresh: LocalWrites<Value>,
    pending: Option<RegionChange>,
    // Erase the drop code too when this product omits windows.
    windows: Option<Box<dyn core::any::Any>>,
    refusal: Option<String>,
}

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    /// Open a modal dialog by `id` (for declarative `command="show-modal"` invoker buttons).
    pub fn open_modal(&mut self, id: &str) {
        if let Some(state) = self.state.as_mut() {
            state.modals.show(id);
        }
    }

    /// Install an optional marked-action hook (used by `exact-engine-origin`).
    pub fn set_action_hook(&mut self, hook: Option<Rc<RefCell<dyn ActionHook>>>) {
        if let Some(state) = self.state.as_mut() {
            state.action_hook = hook;
        }
    }

    /// What this turn can read from the last layout. A hook can evaluate write arguments
    /// outside the admitted plan, so it can read all of it.
    pub fn layout_reads(&self) -> LayoutReads {
        let Some(state) = self.state.as_ref() else {
            return LayoutReads::default();
        };
        let hooked = state.action_hook.is_some();
        LayoutReads {
            any: state.layout_reads.any || hooked,
            langs: state.layout_reads.langs || hooked,
            #[cfg(any(exact_scroll_metrics, not(exact_core_product)))]
            scrollers: state.layout_reads.scrollers || hooked,
            #[cfg(any(exact_point_reads, not(exact_core_product)))]
            points: state.layout_reads.points || hooked,
        }
    }

    /// Install the boxes that an action can find under a point.
    #[cfg(any(exact_point_reads, not(exact_core_product)))]
    pub fn set_action_points(&mut self, points: exact_scene::points::Points) {
        if let Some(state) = self.state.as_mut() {
            state.action_geometry.get_or_insert_default().points = Some(points);
        }
    }

    /// Install what actions can measure in one publication.
    pub fn set_action_geometry(&mut self, geometry: Geometry) {
        if let Some(state) = self.state.as_mut() {
            state.action_geometry = Some(Box::new(geometry));
        }
    }

    /// Accept each selection of an editor once, in the host's order.
    #[cfg(any(exact_selection_events, not(exact_core_product)))]
    pub fn observe_selection(&mut self, revision: u64) -> bool {
        self.state.as_mut().is_some_and(|state| {
            let newer = revision > state.selection_revision;
            state.selection_revision = state.selection_revision.max(revision);
            newer
        })
    }

    /// Give the next edit the selection that it left in its editor.
    #[cfg(any(exact_selection_events, not(exact_core_product)))]
    pub fn select_edit(&mut self, offsets: [usize; 2]) {
        if let Some(state) = self.state.as_mut() {
            state.edit_selection = offsets;
        }
    }

    /// Enable account mode (`exactAccount` caching and sealed header handles) on this session.
    pub fn enable_accounts(&mut self) -> Option<String> {
        if !DATA {
            return None;
        }
        self.state
            .as_mut()?
            .data
            .as_mut()
            .map(|d| d.enable_accounts(false).to_owned())
    }

    /// Return the 32-hex-digit account header seal when account mode is active.
    pub fn account_seal(&self) -> Option<&str> {
        if !DATA {
            return None;
        }
        self.state.as_ref()?.data.as_ref()?.account_seal()
    }

    /// Replace the window's choices after a successful reset or snapshot restore.
    #[cfg(all(exact_restoration_state, any(not(exact_core_product), exact_forget)))]
    pub fn replace_window_choices(&mut self, slots: &[SlotsId]) {
        if let Some(state) = self.state.as_mut() {
            state.window_choices = None;
            state.record_window_choices(&self.plan, slots, &[]);
        }
    }

    /// Settle explicit root-slot writes and journal lines as one transactional turn.
    pub fn write_slots(
        &mut self,
        #[cfg_attr(not(exact_locale_choice), allow(unused_mut))] mut writes: Vec<(SlotsId, Value)>,
        journal: Vec<String>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        // The language slot holds a table's name. A write of it is a choice.
        #[cfg(exact_locale_choice)]
        let locale_choice = {
            let slot = self.plan.locale;
            let at = writes.iter().position(|(id, _)| slot == Some(*id));
            let device = self.state.as_ref().and_then(|s| s.locale.as_ref());
            match at.zip(device) {
                Some((at, device)) => {
                    let (_, tag) = writes.remove(at);
                    let choice = device.command(&self.plan, &[tag], 0, &mut writes);
                    Some(choice.map_err(ActionError::Trap)?)
                }
                None => None,
            }
        };
        self.settle_intents(ActionIntents {
            #[cfg(exact_locale_choice)]
            locale_choice,
            writes,
            journal,
            ..Default::default()
        })
    }

    /// Write port facts that stand through a refused publication rollback: immediate reads
    /// observe the new values and the next settled turn propagates them through the graph.
    pub fn set_slots_direct(&mut self, writes: &[(SlotsId, Value)]) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        for (slot, value) in writes {
            if let Some(existing) = state
                .pending_direct_slots
                .iter_mut()
                .find(|(id, _)| id == slot)
            {
                existing.1 = value.clone();
            } else {
                state.pending_direct_slots.push((*slot, value.clone()));
            }
        }
    }

    /// All journal lines recorded so far on this session.
    pub fn journal_lines(&self) -> &[String] {
        &self.journal
    }

    /// Innermost repeat input and its current position in the collection.
    pub fn repeated_item(&self, target: SlotId) -> Option<(&Value, usize)> {
        self.occurrence(target)?.1.item(0)
    }

    /// Plan declaration node for a mounted `SlotId`, whether static or inside a repeated region.
    pub fn site_of(&self, target: SlotId) -> Option<exact_plan::NodesId> {
        self.occurrence(target)
            .map(|(id, _)| exact_plan::NodesId(*id))
            .or_else(|| self.mounted.node(target))
    }

    /// Measurement candidates installed by the last committed presentation turn.
    pub fn text_reservation(&self, id: SlotId) -> Option<&str> {
        self.state.as_ref()?.live_times.as_ref()?.reservation(id)
    }

    /// The next due component task and its mounted owners, including earlier fires.
    pub fn pending_component_timer(&self) -> Option<(&str, &str, usize)> {
        let (_, crate::Due::Timer(i)) = self.task_due(false)? else {
            return None;
        };
        let rows = &self.plan.component_def_timers;
        // A popover can have a separate definition for the same authored task.
        let task = |index: usize| {
            let at = rows.partition_point(|r| r.timers.start as usize <= index);
            let row = rows.get(at.checked_sub(1)?)?;
            Some((
                self.plan.component_name(row.def),
                self.plan.str(self.plan.timers[index].name),
            ))
        };
        let name = task(i)?;
        let instances = self
            .state
            .as_ref()?
            .instance_timers
            .keys()
            .filter(|(id, _)| task(*id) == Some(name))
            .count();
        Some((name.0, name.1, instances))
    }

    /// Armed timers and their next firing timestamp in milliseconds.
    pub fn armed_timers(&self) -> Vec<(usize, f64)> {
        let Some(state) = self.state.as_ref() else {
            return Vec::new();
        };
        state
            .timers
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.armed && slot.next_ms.is_finite())
            .map(|(i, slot)| (i, slot.next_ms))
            .chain((state.instance_timers.iter()).filter_map(|((i, _), t)| {
                (t.slot.armed && t.slot.next_ms.is_finite()).then_some((*i, t.slot.next_ms))
            }))
            .collect()
    }

    /// Whether `id` is currently a live mounted `SlotId` in the scene.
    pub fn is_live_slot(&self, id: SlotId) -> bool {
        self.mounted.node(id).is_some() || self.occurrence(id).is_some()
    }

    /// Read a root slot's committed value by its declared Contract name.
    pub fn slot_by_name(&self, name: &str) -> Option<&Value> {
        let index = self
            .plan
            .slots
            .iter()
            .position(|row| row.owner.is_none() && self.plan.str(row.name) == name)?;
        self.slot(SlotsId(index as u32))
    }

    /// Read a root derive's committed value by its declared Contract name.
    pub fn derive_by_name(&self, name: &str) -> Option<&Value> {
        let index = self
            .plan
            .derives
            .iter()
            .position(|row| row.owner.is_none() && self.plan.str(row.name) == name)?;
        self.derive(exact_plan::DerivesId(index as u32))
    }

    fn resource_index(&self, name: &str) -> Option<usize> {
        if !DATA {
            return None;
        }
        self.plan
            .resources
            .iter()
            .position(|row| self.plan.str(row.name) == name)
    }

    /// Read the canonical asked arguments held for root resource `name`, if any.
    pub fn resource_asked_by_name(&self, name: &str) -> Option<&[Value]> {
        let index = self.resource_index(name)?;
        self.state.as_ref()?.data.as_ref()?.resource_asked(index)
    }

    /// Read a scalar resource's settled value by its declared Contract name.
    pub fn resource_by_name(&self, name: &str) -> Option<&Value> {
        self.resource_value(self.resource_index(name)?)
    }

    /// Committed tail cells for a paginated resource in the development snapshot.
    pub fn resource_tail(&self, name: &str) -> Option<[Value; exact_core_data::PAGE_CELLS]> {
        let state = self.state.as_ref()?;
        let row = self
            .plan
            .resource_pages
            .iter()
            .find(|row| self.plan.str(self.plan.resource(row.resource).name) == name)?;
        let start = state.data.as_ref()?.cell(
            row.resource.0 as usize,
            exact_core_eval::ResourcePart::HasMore,
        );
        Some(core::array::from_fn(|offset| {
            state.graph.slots[start + offset].value.clone()
        }))
    }

    /// Return `(pending, failed, current, value, failure_message)` for resource `name` from the
    /// committed state graph.
    pub fn resource_snapshot(
        &self,
        name: &str,
    ) -> Option<(bool, bool, bool, Value, Option<String>)> {
        let i = self.resource_index(name)?;
        let (pending, _, current, value, failure) = self.resource_snapshot_at(i)?;
        let value = value.or_else(|| self.resource_value(i).cloned())?;
        Some((pending, failure.is_some(), current, value, failure))
    }

    /// The committed option record for a view that reads `failure(resource)`.
    pub fn resource_failure(&self, index: usize) -> Value {
        self.state
            .as_ref()
            .and_then(|s| {
                s.failure_cell(index)
                    .map(|cell| s.graph.slots[cell].value.clone())
            })
            .unwrap_or(Value::NONE)
    }

    /// The projection reads (pending, placeholder, current, value, failure).
    /// A released value stays in the plan until the projection reads it.
    pub fn resource_snapshot_at(
        &self,
        i: usize,
    ) -> Option<(bool, bool, bool, Option<Value>, Option<String>)> {
        use exact_core_eval::ResourcePart::{Current, Failed, Pending};
        let state = self.state.as_ref()?;
        let data = state.data.as_ref()?;
        self.plan.resources.get(i)?;
        let flag = |part| state.resource_flag(i, part);
        let failure = match self.failed_resource(i) {
            Some((FailureTarget::Head(_), message)) => Some(message.to_owned()),
            _ => None,
        };
        let pending = flag(Pending);
        let released = state.released_baked(i).is_some_and(|b| !b.kept.get());
        let value = if released && !pending {
            None
        } else {
            self.resource_value(i).cloned()
        };
        let placeholder = failure.is_none()
            && (flag(Failed) || (pending && value.as_ref() == Some(data.stand_in(i))));
        Some((pending, placeholder, flag(Current), value, failure))
    }

    #[cfg(not(exact_core_product))]
    pub fn sent(&self, source: StrId) -> Option<(u64, &[Value])> {
        let (count, args) = self.state.as_ref()?.sent.as_ref()?.get(&source.0)?;
        Some((*count, args))
    }

    /// Return `(pending, failure_value)` for mutation `name` from the committed state graph.
    /// The first is a flag, or the outstanding keys of a keyed mutation.
    pub fn mutation_snapshot(&self, name: &str) -> Option<(Value, Value)> {
        if !DATA {
            return None;
        }
        let state = self.state.as_ref()?;
        let i = self
            .plan
            .mutations
            .iter()
            .position(|r| self.plan.str(r.name) == name)?;
        let value = |failure| {
            state
                .graph
                .slots
                .get(data::mutation_cell(state.mutation_start, i, failure))
                .map(|s| &s.value)
        };
        let pending = value(false).cloned().unwrap_or(Value::Bool(false));
        let failure = value(true).cloned().unwrap_or(Value::NONE);
        Some((pending, failure))
    }

    /// Return the encoded `(action_id << 32) | pc` of the last `StoreSlot` that wrote `slot`
    /// during the most recent action invocation.
    pub fn last_write_pc(&self, slot: SlotsId) -> Option<u64> {
        self.state
            .as_ref()?
            .last_write_pcs
            .borrow()
            .iter()
            .rev()
            .find(|(s, _)| *s == slot)
            .map(|(_, pc)| *pc)
    }

    /// Clear recorded action write PCs so non-action turns do not inherit them.
    pub fn clear_last_write_pcs(&self) {
        if let Some(state) = self.state.as_ref() {
            state.last_write_pcs.borrow_mut().clear();
        }
    }

    fn mounted_context(
        &self,
        slot: SlotId,
    ) -> Option<(exact_plan::NodesId, Option<&Context<Value>>)> {
        let (id, ctx) = if let Some((id, ctx)) = self.occurrence(slot) {
            (exact_plan::NodesId(*id), Some(ctx))
        } else {
            let id = self
                .mounted
                .node(slot)
                .or_else(|| self.core.declaration(slot).map(exact_plan::NodesId))?;
            (id, None)
        };
        (id.0 != crate::lists::VIEW).then_some((id, ctx))
    }

    /// The first sequence's tracks, tempo, first beat, count-in, clock input and clock output, or
    /// `None` while its gate is closed.
    #[cfg(not(any(exact_core_no_std, exact_core_product)))]
    pub fn sequence_inputs(&self) -> Result<Option<[Value; 6]>, &'static str> {
        let Some(row) = self.plan.sequences.first() else {
            return Ok(None);
        };
        let read = |expr| {
            self.evaluate_mounted(None, expr)
                .ok_or("Sequence evaluation failed")
        };
        if !read(row.gate)?.as_bool().ok_or("Invalid sequence gate")? {
            return Ok(None);
        }
        Ok(Some([
            read(row.tracks)?,
            read(row.bpm)?,
            read(row.from)?,
            read(row.count_in)?,
            read(row.clock)?,
            read(row.clock_out)?,
        ]))
    }

    fn evaluate_mounted(
        &self,
        ctx: Option<&Context<Value>>,
        expr: exact_plan::Code,
    ) -> Option<Value> {
        let p = &*self.plan;
        let Some(state) = self.state.as_ref() else {
            return crate::computed::scalar_value(p, expr);
        };
        let steps = exact_core_eval::lower(&p.code_at(expr)).ok()?;
        let changes = BTreeMap::new();
        let mut image = Image::<DATA>::new(state, &changes);
        if let Some(ctx) = ctx {
            image.context = ctx.clone();
        }
        exact_core_eval::run(&steps, p, &mut image).ok()
    }

    /// The value now of the declaration that wins `style` on a mounted node.
    pub fn mounted_style(&self, slot: SlotId, style: crate::vocab::StyleId) -> Option<Value> {
        self.mounted_binding(slot, |b| b.is_style(style))
    }

    /// Whether a mounted node is the page's own scroller now, as `scroll document` declares.
    #[cfg(any(exact_page_scroll, not(exact_core_product)))]
    pub fn scrolls_document(&self, slot: SlotId) -> bool {
        self.mounted_binding(slot, |b| b.is_prop(crate::vocab::PropId::ScrollDocument))
            == Some(Value::Bool(true))
    }

    fn mounted_binding(
        &self,
        slot: SlotId,
        wins: impl Fn(&exact_plan::BindingsRow) -> bool,
    ) -> Option<Value> {
        let (id, ctx) = self.mounted_context(slot)?;
        let bindings = node_bindings(&self.plan, &self.plan.node(id));
        self.evaluate_mounted(ctx, bindings.filter(wins).last()?.expr)
    }

    /// Evaluate all currently mounted `Canvas` nodes whose declared surface is in `drawers`,
    /// returning `(slot_id, surface_name, arg_names, arg_values)` in document preorder.
    pub fn evaluate_canvas_surfaces(
        &self,
        roots: &[SlotId],
        drawers: &alloc::collections::BTreeSet<String>,
    ) -> Vec<(SlotId, String, Vec<String>, Vec<Value>)> {
        let p = &*self.plan;
        if p.surfaces.is_empty() || drawers.is_empty() {
            return Vec::new();
        }
        let reader = self.core.reader();
        preorder(&reader, roots)
            .filter_map(|(_, slot)| {
                let (id, ctx) = self.mounted_context(slot)?;
                let row = p.node(id);
                if row.node_type != crate::vocab::NodeType::Canvas as u8 {
                    return None;
                }
                let surface = p.surface(row.surface?);
                let name = p.str(surface.name);
                if !drawers.contains(name) {
                    return None;
                }
                let mut names = Vec::with_capacity(surface.args.len as usize);
                let mut values = Vec::with_capacity(surface.args.len as usize);
                for arg_id in surface.args.iter() {
                    let arg = p.surface_arg(arg_id);
                    names.push(p.str(arg.name).to_owned());
                    values.push(self.evaluate_mounted(ctx, arg.expr)?);
                }
                Some((slot, name.to_owned(), names, values))
            })
            .collect()
    }

    /// Apply a design edit in place, preserving state, pending work and mounted node identities.
    pub fn replace_design_plan(
        &mut self,
        plan: crate::PlanRef,
        links: crate::Links,
        roots: &[SlotId],
    ) -> Result<(), String> {
        let plan = match self.plan.with_design(&plan) {
            Some(alloc::borrow::Cow::Borrowed(_)) => plan,
            Some(alloc::borrow::Cow::Owned(live)) => crate::PlanRef::new(live),
            None => return Err("the app structure changed; reload before editing a token".into()),
        };
        #[cfg(exact_date_metrics)]
        crate::check_date_limits(&self.plan, &plan)?;
        self.republish::<false>(plan, links, roots, None)
    }

    /// Commit a checked literal edit on current mounts, including rows
    /// created after the release was prepared.
    pub fn apply_presentation(
        &mut self,
        edit: crate::presentation::literals::Edit,
        links: crate::Links,
        roots: &[SlotId],
    ) -> Result<(), String> {
        if !crate::PlanRef::ptr_eq(&edit.before, &self.plan) {
            return Err("Prepare this edit against the current release.".into());
        }
        self.republish::<false>(edit.after, links, roots, Some(&edit.sites))
    }

    /// Check a development save against the mounted plan. Only this path can
    /// change the result strings of an otherwise unchanged text expression.
    pub fn save_presentation(
        &mut self,
        plan: crate::PlanRef,
        links: crate::Links,
        roots: &[SlotId],
    ) -> Result<(), String> {
        let edit = crate::presentation::literals::Edit::prepare_save::<SELECT>(
            self.plan.clone(),
            plan,
            links,
        )?;
        self.republish::<true>(edit.after, links, roots, Some(&edit.sites))
    }

    /// A label in a read-only row can lose its evaluation scope after mount.
    /// Use normal placement so the row receipt and byte charge follow the edit.
    fn replay_labels(
        state: &State,
        p: &Plan,
        publish: &crate::Repeated<'_>,
        turn: &mut Turn<'_>,
        saved: &mut SavedLabels,
    ) -> Result<Option<RegionChange>, rows::Failure> {
        let region = state.region.as_ref().ok_or(CoreFault::InvalidPlan)?;
        let source = region.program::<SELECT>();
        let base = region.kept_links.map(|links| {
            rows::Program::new::<SELECT>(state, links, source, region.positions, publish)
        });
        let changes = BTreeMap::new();
        let mut image = Image::<DATA>::new(state, &changes);
        image.project_fields = state.project_fields;
        let writes = LocalWrites::new();
        let changed = BTreeSet::new();
        let mut outer = true;
        let reader = if const { SELECT & crate::WINDOWS != 0 } {
            WindowReader::new(Some(state))
        } else {
            None
        };
        let sites = match reader {
            Some(WindowReader::Single(_, list, _)) => {
                let change =
                    list.replay_single(&base.expect("window link"), p, &mut image, turn, region)?;
                return Ok(Some(change));
            }
            Some(WindowReader::Forest(windows)) => {
                use exact_core_regions::template::Sole;
                let kept = region.rows.as_ref().map(|(_, rows)| rows.as_ref());
                let mut pending =
                    windows.sites(base.expect("window link"), &changed, &saved.refresh, kept);
                // Let the outer walk visit edited windows in order and collect
                // the selection reads that will open a waiting tab on a later turn.
                outer = !pending.prepare_turn(turn.table_work()).is_empty();
                if outer {
                    pending.begin();
                }
                Some(RefCell::new(pending))
            }
            None => None,
        };
        let mut change = None;
        if outer {
            image.siblings = region.has_sites().then(Box::default);
            let program = base.map(|program| rows::Program {
                hook: list::forest::row_hook::<SELECT>(sites.as_ref()),
                ..program
            });
            let (next, _) = region.render_whole::<DATA, SELECT>(
                p,
                program.as_ref(),
                &mut image,
                &writes,
                turn,
                sites.as_ref(),
                publish,
            )?;
            change = Some(next);
        }
        if let (true, Some(sites)) = (SELECT & crate::WINDOWS != 0, sites) {
            let (next, _) = region.finish_windows::<DATA, SELECT>(
                p,
                base.expect("window link"),
                &mut image,
                &writes,
                turn,
                sites,
                &mut change,
                outer,
            )?;
            saved.windows = Some(Box::new(next));
        }
        Ok(change)
    }

    fn republish<const SAVE: bool>(
        &mut self,
        plan: crate::PlanRef,
        links: crate::Links,
        roots: &[SlotId],
        changed: Option<&std::collections::BTreeSet<u32>>,
    ) -> Result<(), String> {
        use exact_core::style_ir::StylePropId as P;
        let stateful = self.state.as_ref().is_some();
        let next_styles = (SELECT & crate::MOUNTED_STYLE != 0)
            .then(|| crate::baked::mount_operands(&plan, links, stateful));
        let styles = next_styles.as_ref().and_then(Option::as_deref);
        let next_paint = styles.and_then(|s| s.paint());
        #[cfg(not(exact_core_product))]
        if let (Some(next), Some(previous)) =
            (next_paint, self.styles.as_ref().and_then(|s| s.paint()))
        {
            next.inherit_filters(&plan, previous);
        }
        // Stateless boots do not keep a Sites table. Their static slot numbers
        // follow the same order as the declaration lookup used by paint.
        let paint_link = next_paint.and_then(|p| p.link_body.map(|link| (p, link)));
        let order = if !stateful || paint_link.is_some() || plan.has_dials() {
            translate::mount_order(&plan, links.regions)
        } else {
            Vec::new()
        };
        #[cfg(exact_dials)]
        let dial_paint = crate::dials::readers(&plan, &links, next_paint, &order);
        let mut mounted_slots = Vec::new();
        let p = &*plan;
        let lower = links.body.lower;
        let run = links.run;
        let changes = BTreeMap::new();
        let mut updates = Vec::new();
        let mut dynamic = Vec::new();
        let mut prepared = BTreeMap::new();
        let mut rows = Vec::new();
        let theme = crate::theme::SessionTheme::of(&links, p);
        let datasets = core::cell::OnceCell::new();
        let mut labels = Vec::new();
        // Keep the window changes and their drop code out of release edits.
        let mut saved;
        let mut save = if SAVE {
            saved = SavedLabels::default();
            Some(&mut saved)
        } else {
            None
        };
        #[cfg(exact_positions)]
        let moving = self.state.as_ref().and_then(|s| s.moving_region());
        // Limit the reader to the walk so the turn can reclaim the old projection.
        for (_, slot) in preorder(&self.core.reader(), roots) {
            // Replay moving leaves together so their expressions have an item scope.
            #[cfg(exact_positions)]
            if moving.is_some_and(|(_, _, _, base)| {
                (slot.slot.wrapping_sub(base.first) as usize) < base.values.len()
            }) {
                continue;
            }
            let (node_id, ctx) = match self.mounted_context(slot) {
                Some(site) => site,
                None if !stateful && slot.generation == 0 => {
                    let Some(&id) = order.get(slot.slot as usize) else {
                        continue;
                    };
                    (id, None)
                }
                None => continue,
            };
            if next_styles.is_some() {
                mounted_slots.push((slot, node_id));
            }
            let node = p.node(node_id);
            for b_id in node.bindings.iter() {
                let b = p.binding(b_id);
                if let Some(sites) = changed {
                    if !sites.contains(&b_id.0) {
                        continue;
                    }
                } else if b.kind != exact_plan::BindingKind::Style {
                    continue;
                }
                let Some(rule) =
                    crate::rule_of(&b, links.selected_columns::<SELECT>()).or_else(|| {
                        (p.surface == "terminal")
                            .then(|| crate::terminal::lookup(&crate::binding_name(&b)))
                            .flatten()
                    })
                else {
                    continue;
                };
                if let Ok(lit) = crate::code::Scan::default().literal(&p.code_at(b.expr)) {
                    if let Some(translated) = translate::binding::<SELECT>(p, &b, rule, lit, links)
                    {
                        match translated {
                            translate::Binding::Text(text) => labels.push((slot, text)),
                            translate::Binding::Style(id, v)
                            | translate::Binding::Linked(id, v) => {
                                updates.push((
                                    slot,
                                    id,
                                    Some(exact_core::style_ir::StyleOperand::Value(v)),
                                ));
                            }
                            translate::Binding::Clear(id) => {
                                updates.push((slot, id, None));
                            }
                            _ => {}
                        }
                    }
                } else if rule
                    .style()
                    .is_some_and(|p| p == P::DISPLAY || p.grid_template())
                    || crate::presentation::rotates(&b)
                    || b.is_style(crate::vocab::StyleId::Filter)
                {
                    #[cfg(not(exact_core_product))]
                    if b.is_style(crate::vocab::StyleId::Filter)
                        && self
                            .core
                            .reader()
                            .get(slot)
                            .and_then(|row| row.properties.style_choice(b.id))
                            .is_some_and(|i| {
                                next_paint.is_some_and(|paint| {
                                    paint.invalid_mounted_filter(p, node_id.0, i)
                                })
                            })
                    {
                        return Err("The mounted filter no longer resolves. Restore its colour or change the filter.".into());
                    }
                    // Design edits preserve the mounted choices and their operands.
                    // Replaying a guard here would lose its caller or item scope.
                    continue;
                } else if let (Some(field), Some(eval), Some(state)) =
                    (rule.field(b.written), run, self.state.as_ref())
                {
                    if let (true, Some(save), Field::Text, None) =
                        (SAVE, save.as_deref_mut(), field, ctx)
                    {
                        let key = self.core.repeated_row(slot).and_then(|row| row.key(0));
                        if let Some(exact_core::keyed::Scalar::Utf8(path)) = key {
                            // An empty write revisits this occurrence without changing its state.
                            save.refresh.entry(path.clone()).or_default();
                            continue;
                        }
                    }
                    let cached = crate::regions::computed_field(b.id, field);
                    if let Some((_, value)) =
                        self.row_fields(slot).iter().rfind(|(f, _)| *f == cached)
                    {
                        if field == Field::Text {
                            return Err(format!(
                                "Text binding {} needs its row to remount.",
                                b_id.0
                            ));
                        }
                        rows.push((slot, cached, value.clone()));
                        continue;
                    }
                    let body = lower(&p.code_at(b.expr))?;
                    let mut image = Image::<DATA>::new(state, &changes);
                    if let Some(ctx) = ctx {
                        image.context = ctx.clone();
                    }
                    let value = match eval(&body, p, &mut image) {
                        Err(e)
                            if e.refused()
                                && (field.unsets_on_refusal() || settlement::mode_pin(field)) =>
                        {
                            #[cfg(all(
                                not(exact_core_no_std),
                                any(not(exact_core_product), exact_core_dynamic)
                            ))]
                            e.report_unset_href(p, field, node_id.0);
                            None
                        }
                        v => Some(v.map_err(|e| format!("binding {}: {e:?}", b_id.0))?),
                    };
                    let style = if SELECT & crate::BOUND_STYLE != 0
                        && b.kind == exact_plan::BindingKind::Style
                        && matches!(field, Field::Style(..) | Field::HostStyle(_))
                        && self.core.declaration(slot).is_none()
                    {
                        let paint = matches!(field, Field::HostStyle(_));
                        let at = crate::Mounted {
                            node: &node,
                            datasets: &datasets,
                        };
                        let forms = mount::prepare_style(&links, p, &b, paint, at)?;
                        let target = StyleTarget(slot, field, forms, slot.slot + 1, b_id);
                        Some((target, !image.reads.is_empty()))
                    } else {
                        None
                    };
                    let value = match &theme {
                        Some(t) if style.is_none() => value.map(|v| t.themed(p, field, v)),
                        _ => value,
                    };
                    dynamic.push((slot, field, value, style));
                } else if changed.is_some() {
                    return Err(format!("Binding {} needs a new mount.", b_id.0));
                }
            }
        }
        let baked = styles.and_then(|s| s.values());
        let columns = links.selected_columns::<SELECT>();
        let refused = crate::field::RefusedStyle::default();
        let publish_row = crate::field::repeated::<SELECT>(
            p,
            columns,
            styles,
            theme.as_ref(),
            self.state
                .as_ref()
                .and_then(|s| s.region.as_ref()?.descriptions),
            links.product.is_some_and(|product| !product.grid),
            &refused,
        );
        #[cfg(exact_theme_modes)]
        let modes = {
            let window = self.core.modes().window;
            let parse = links.styles.map(|unit| unit.parse);
            crate::theme::in_batch(&links, p, || crate::modes::open(p, parse, window))
        };
        #[cfg(exact_dials)]
        let (modes, inks) = crate::dials::carried(p, &links, modes, self.core.modes());
        let mounted = &mut self.mounted;
        let mut journal = Vec::new();
        #[cfg(exact_positions)]
        let mut replacement = None;
        self.core
            .turn(|turn| {
                turn.with_baked_styles(baked, |turn| {
                    #[cfg(exact_theme_modes)]
                    turn.set_modes(modes)?;
                    for (slot, id) in mounted_slots {
                        #[cfg(exact_dials)]
                        turn.set_dial_paint(
                            slot,
                            dial_paint
                                .as_ref()
                                .and_then(|reads| reads(slot.slot, Some(id.0)))
                                .map_or(0, |(_, dials)| dials),
                        )?;
                        turn.set_body_paint(
                            slot,
                            next_paint.is_some_and(|paint| paint.reads_body(p, id.0)),
                        )?;
                    }
                    for (slot, text) in labels {
                        turn.set_text(slot, p.str(text))?;
                    }
                    for (slot, prop, val) in updates {
                        turn.set_style_value(slot, prop, val)?;
                    }
                    for (slot, field, value) in rows {
                        publish_row(field, turn, slot, value.as_ref())?;
                    }
                    for (slot, field, val, style) in dynamic {
                        match style {
                            Some((target, subscribed)) => {
                                target.publish(
                                    p,
                                    next_paint,
                                    turn,
                                    val.as_ref(),
                                    &mut journal,
                                    &refused,
                                )?;
                                if subscribed {
                                    prepared.insert((slot, target.4), target.2);
                                }
                            }
                            None => crate::field::publish::<SELECT>(
                                p,
                                columns,
                                field,
                                turn,
                                &mut mounted.names,
                                slot,
                                val.as_ref(),
                                None,
                            )?,
                        }
                    }
                    if let (true, Some(labels)) =
                        (SAVE, save.as_deref_mut().filter(|s| !s.refresh.is_empty()))
                    {
                        let state = self.state.as_ref().ok_or(CoreFault::InvalidPlan)?;
                        labels.pending = Self::replay_labels(state, p, &publish_row, turn, labels)
                            .map_err(|e| match e {
                                rows::Failure::Fault(f) => f,
                                rows::Failure::Trap(e) => {
                                    labels.refusal = Some(e.message(p));
                                    CoreFault::InvalidPlan
                                }
                            })?;
                        return Ok(());
                    }
                    #[cfg(exact_positions)]
                    if let Some((state, region, kept, _)) = moving {
                        let program = rows::Program::new::<SELECT>(
                            state,
                            kept,
                            region.program::<SELECT>(),
                            region.positions,
                            &publish_row,
                        );
                        let mut image = Image::<DATA>::new(state, &changes);
                        image.project_fields = state.project_fields;
                        let (change, _) = region
                            .render_whole::<DATA, SELECT>(
                                p,
                                Some(&program),
                                &mut image,
                                &LocalWrites::new(),
                                turn,
                                None,
                                &publish_row,
                            )
                            .map_err(|e| match e {
                                rows::Failure::Fault(f) => f,
                                rows::Failure::Trap(_) => CoreFault::InvalidPlan,
                            })?;
                        replacement = Some(change);
                    }
                    Ok(())
                })
            })
            .map_err(|verdict| {
                refused.get().map_or_else(
                    || {
                        if let (true, Some(labels)) = (SAVE, save.as_deref_mut()) {
                            if let Some(reason) = labels.refusal.take() {
                                return reason;
                            }
                        }
                        format!("replace_design_plan refused: {verdict:?}")
                    },
                    |id| crate::style_refusal(p, id.0),
                )
            })?;
        refused.report(&mut journal);
        self.journal.append(&mut journal);
        if let Some((paint, link)) = paint_link {
            link(paint, p, &mut self.core, &order);
        } else if next_styles.is_some() {
            self.core.clear_body_paint();
        }
        #[cfg(exact_dials)]
        if next_styles.is_some() {
            self.core.link_dial_paint(dial_paint);
        }
        self.plan = plan;
        if let Some(styles) = next_styles {
            self.styles = styles;
        }
        #[cfg(exact_dials)]
        crate::dials::refill(&mut self.styles, &self.core);
        if let Some(state) = self.state.as_mut() {
            // Install inactive alternatives too, but only after every write has committed.
            if !prepared.is_empty() {
                for binding in &mut state.graph.bindings {
                    if let Destination::Style(style) = &mut binding.target {
                        if let Some(forms) = prepared.remove(&(style.0, style.4)) {
                            style.2 = forms;
                        }
                    }
                }
            }
            state.theme = theme;
            #[cfg(exact_dials)]
            {
                state.dials = inks;
            }
            if let Some(region) = &mut state.region {
                if let (true, Some(labels)) = (SAVE, save) {
                    if const { SELECT & crate::WINDOWS != 0 } {
                        if let Some(change) = labels.windows.take() {
                            let payload = region
                                .program
                                .downcast_mut::<Payload>()
                                .expect("window registry");
                            change
                                .downcast::<list::forest::Changes>()
                                .expect("window changes")
                                .install(&mut payload.windows);
                        }
                    }
                    if let Some(change) = labels.pending.take() {
                        region.install_region(change);
                    }
                }
                #[cfg(exact_positions)]
                if let Some(change) = replacement {
                    region.install_region(change);
                }
                region.reads.invalidate();
            }
        }
        Ok(())
    }

    /// Enclosing `component_uses` chain (outermost to innermost) encoded in `slot`'s occurrence
    /// address (`:len:u<use_idx>` segments), respecting `slot` caller-context pops (`s<slot_idx>`).
    pub fn component_use_chain(&self, slot: SlotId) -> Vec<u32> {
        let key = self.core.repeated_row(slot).and_then(|row| row.key(0));
        let Some(exact_core::keyed::Scalar::Utf8(address)) = key else {
            return Vec::new();
        };
        let mut chain = Vec::new();
        for ident in exact_core_regions::template::occurrences(address) {
            let index = |prefix: char| {
                let digits = ident.strip_prefix(prefix)?;
                if !digits.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                digits.parse::<u32>().ok()
            };
            if let Some(id) = index('u') {
                chain.push(id);
            } else if let Some(sl) =
                index('s').and_then(|i| self.plan.component_slots.get(i as usize))
            {
                while let Some(top) = chain.pop() {
                    let caller = self.plan.component_use(exact_plan::ComponentUsesId(top));
                    if caller.def == sl.def {
                        break;
                    }
                }
            }
        }
        chain
    }

    /// Encode this session's canonical future-relevant state for exact-state deduplication.
    /// Returns `(visit_map, ticket_map)` normalizing raw visit IDs and tickets to dense indices.
    pub fn canonical_encode(
        &self,
        roots: &[SlotId],
        options: CanonicalPlanOptions,
        out: &mut Vec<u8>,
        opaque: &mut Vec<&'static str>,
        _boundary_violations: &mut Vec<&'static str>,
        work_items: &mut usize,
    ) -> (BTreeMap<u64, u64>, BTreeMap<u64, u64>) {
        fn blob(out: &mut Vec<u8>, bytes: &[u8]) {
            out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
            out.extend_from_slice(bytes);
        }
        fn timer(out: &mut Vec<u8>, slot: &timers::TimerSlot) {
            out.push(u8::from(slot.armed));
            if slot.armed {
                out.extend_from_slice(&slot.next_ms.to_bits().to_le_bytes());
            }
        }
        if options.force_opaque_seed {
            opaque.push("Core.seed_opaque");
        }
        out.extend_from_slice(b"EXC1");
        out.extend_from_slice(&self.now_ms.to_bits().to_le_bytes());
        let mut visit_map = BTreeMap::new();
        let mut ticket_map = BTreeMap::new();
        match self.state.as_ref() {
            None => out.push(0),
            Some(state) => {
                out.push(1);
                out.extend_from_slice(&state.settled_ms.to_bits().to_le_bytes());
                let p = &*self.plan;
                let slot_count = p.slots.len();
                out.extend_from_slice(&(slot_count as u64).to_le_bytes());
                if options.quadratic_rescan_seed {
                    for _ in 0..slot_count.max(1) {
                        for _ in 0..slot_count.max(1) {
                            *work_items += 1;
                        }
                    }
                }
                let router_slot = p.router.map(|s| s.0 as usize);
                for i in 0..slot_count {
                    *work_items += 1;
                    if options.omit_first_slot_seed && i == 0 {
                        continue;
                    }
                    if Some(i) == router_slot {
                        continue;
                    }
                    out.extend_from_slice(&(i as u32).to_le_bytes());
                    blob(out, &state.graph.slots[i].value.to_bytes());
                }
                let router = state
                    .routing()
                    .zip(router_slot)
                    .and_then(|((routes, _), slot)| routes.router(&state.graph.slots[slot].value));
                if let Some(router) = router {
                    out.push(1);
                    blob(out, router.tab.as_bytes());
                    if options.include_raw_epoch_seed {
                        out.extend_from_slice(&router.next.to_le_bytes());
                    }
                    out.extend_from_slice(&(router.tabs.len() as u64).to_le_bytes());
                    for tab in &router.tabs {
                        blob(out, tab.name.as_bytes());
                        out.extend_from_slice(&(tab.stack.len() as u64).to_le_bytes());
                        for entry in &tab.stack {
                            let next = visit_map.len() as u64;
                            let mapped = *visit_map.entry(entry.id).or_insert(next);
                            out.extend_from_slice(&mapped.to_le_bytes());
                            blob(out, entry.url.as_bytes());
                            blob(out, entry.fragment.as_bytes());
                        }
                    }
                } else {
                    out.push(0);
                }
                if let Some(data) = state.data.as_ref().filter(|_| DATA) {
                    out.push(1);
                    let res_count = p.resources.len();
                    out.extend_from_slice(&(res_count as u64).to_le_bytes());
                    for i in 0..res_count {
                        *work_items += 1;
                        // The page book encodes its committed prefix, which
                        // already determines the counts in its graph cell.
                        if !options.omit_cached_resources_seed
                            && p.pagination(exact_plan::ResourcesId(i as u32)).is_none()
                        {
                            blob(out, &state.resource_cell(i).to_bytes());
                        }
                        for part in [
                            ResourcePart::Pending,
                            ResourcePart::Failed,
                            ResourcePart::Current,
                        ] {
                            let cell = data.cell(i, part);
                            out.push(u8::from(state.graph.slots[cell].value == Value::Bool(true)));
                        }
                    }
                    let mut_count = p.mutations.len();
                    out.extend_from_slice(&(mut_count as u64).to_le_bytes());
                    for i in 0..mut_count {
                        *work_items += 1;
                        let base = state.mutation_start + i * 2;
                        out.push(u8::from(state.graph.slots[base].value == Value::Bool(true)));
                        out.push(u8::from(matches!(
                            state.graph.slots[base + 1].value,
                            Value::Option(Some(_))
                        )));
                    }
                    ticket_map = data.canonical_encode(options.omit_cached_resources_seed, out);
                } else {
                    out.push(0);
                }
                out.extend_from_slice(&(state.modals.open().len() as u64).to_le_bytes());
                for id in state.modals.open() {
                    blob(out, id.as_bytes());
                }
                out.extend_from_slice(&(state.timers.len() as u64).to_le_bytes());
                for t in &state.timers {
                    timer(out, t);
                }
                if !state.instance_timers.is_empty() {
                    out.extend_from_slice(&(state.instance_timers.len() as u64).to_le_bytes());
                    for ((i, address), t) in &state.instance_timers {
                        out.extend_from_slice(&(*i as u64).to_le_bytes());
                        blob(out, address.as_bytes());
                        out.extend_from_slice(&t.order.to_le_bytes());
                        timer(out, &t.slot);
                    }
                }
            }
        }
        let reader = self.core.reader();
        for (depth, slot) in preorder(&reader, roots) {
            *work_items += 1;
            out.extend_from_slice(&depth.to_le_bytes());
            let site = self.node_site(slot).map_or(u32::MAX, |id| id.0);
            out.extend_from_slice(&site.to_le_bytes());
            let text = reader
                .get(slot)
                .and_then(|row| row.text.try_string().ok())
                .filter(|s| !s.is_empty());
            out.push(u8::from(text.is_some()));
            if let Some(text) = text {
                blob(out, text.as_bytes());
            }
        }
        (visit_map, ticket_map)
    }
}

/// Seed options passed through [`Session::canonical_encode`].
#[derive(Clone, Copy, Debug, Default)]
pub struct CanonicalPlanOptions {
    pub include_raw_epoch_seed: bool,
    pub omit_first_slot_seed: bool,
    pub omit_cached_resources_seed: bool,
    pub force_opaque_seed: bool,
    pub quadratic_rescan_seed: bool,
}
