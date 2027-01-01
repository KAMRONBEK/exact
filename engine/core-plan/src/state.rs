//! The graph selects one of two typed value locations per root slot. New
//! payloads travel with the turn until its graph and scene have committed.
use crate::{support, translate};
use alloc::{borrow::ToOwned, boxed::Box, format, string::String, vec, vec::Vec};
use exact_core::demand::bindings::{Binding, Bindings, Candidate, Source};
use exact_core::keyed::instances::{Context, Instances, LocalWrites};
use exact_core::keyed::text::named_except;
use exact_core::keyed::tree::{Siblings, Subscriptions};
use exact_core::scene_names::RegionPosition;

use alloc::collections::{BTreeMap, BTreeSet};
use exact_core::{
    demand::{Expr, RootKind},
    layout_seam::Constraints,
    CoreFault, CoreSession, CoreVerdict, SlotId, Turn,
};
use exact_core_eval::{check_value, Demand, ReadSite, Scope, Step, Trap};
use exact_core_regions::mounted::{Bodies, EventError, Sites};
use exact_plan::{ActionsId, DerivesId, EventKind, Opcode, Plan, SlotsId, StrId, Value};
use support::Field;

mod append;
mod event_facts;
pub use event_facts::{with_facts, CAPS_LOCK, NUM_LOCK, POINTER_SCROLL_LOCK};
mod host_reads;
mod image;
mod list;
use list::forest::Payload;
#[cfg(exact_list_text)]
pub use list::{HeldRows, RowText};
pub use list::{ListName, WindowFeedback};
pub(crate) use list::{WindowReader, Windows};
pub use list::{PLACEMENT_PIXEL, PLACES};
#[cfg(any(not(exact_core_product), exact_swipe_toggles))]
mod held;
#[cfg(exact_localized)]
mod locale;
mod modals;
mod mount;
#[cfg(not(exact_core_product))]
mod owned;
#[cfg(not(exact_core_product))]
pub use owned::{OwnedState, RowKeys};
#[cfg(any(not(exact_core_product), exact_reveal_results))]
mod reveals;
#[cfg(any(not(exact_core_product), exact_swipe_toggles))]
pub use held::OpenSwipe;
mod root_font;
mod selection;
pub use selection::{direct, needs_session, plain_text_root};
mod terminal_reload;
pub use terminal_reload::{is_carryable_root_slot, types_compatible, CarryReport, TerminalCarry};

/// Keep ordinary trims in place. After a burst, stage room for the survivors alone.
fn compact_after_trim(capacity: usize, len: usize) -> bool {
    len == 0 || (capacity > 64 && len * 4 < capacity)
}

pub const MAX_CLOCK: f64 = 9_007_199_254_740_991.;
#[derive(Clone, Copy)]
struct Derived {
    slot: SlotsId,
    alias: Option<Alias>,
}
#[derive(Clone, Copy)]
enum Alias {
    Slot,
    Projection,
}
struct StyleTarget(
    SlotId,
    Field,
    Box<dyn crate::BoundStyle>,
    u32,
    exact_plan::BindingsId,
);
enum Destination {
    Resource(usize),
    Property(SlotId, Field, exact_plan::BindingsId),
    Style(Box<StyleTarget>),
    Derive(SlotsId, exact_plan::TypesId, DerivesId),
}
struct MountedRegion {
    render: crate::RegionRender,
    tree: &'static crate::RegionTree,
    descriptions: Option<&'static crate::DescriptionMargins>,
    kept_links: Option<crate::KeptLinks>,
    #[cfg(not(exact_core_product))]
    hostless_lists: bool,
    uikit: bool,
    live: Instances<Value>,
    position: RegionPosition,
    row_names: core::cell::OnceCell<bool>,
    program: Box<dyn core::any::Any>,
    reads: Subscriptions<Value>,
    /// The kept occurrences, behind the link that keeps them: the region's, when it is the
    /// root's only content, or those of the root's lists.
    rows: Option<(crate::KeptLinks, Box<dyn core::any::Any>)>,
    positions: bool,
}
/// A turn's change to the mounted region, installed when the turn commits.
enum RegionChange {
    Unread(LocalWrites<Value>),
    Whole {
        reads: Subscriptions<Value>,
        live: Instances<Value>,
        refreshed: Refreshes,
        rows: Option<(crate::KeptLinks, Box<dyn core::any::Any>)>,
    },
    Rows(Box<dyn core::any::Any>),
    WithWindows(Box<dyn core::any::Any>),
}
#[derive(Default)]
struct State {
    /// The text colours that follow a dial of the design.
    #[cfg(exact_dials)]
    dials: Option<Box<crate::dials::Inks>>,
    #[cfg(exact_localized)]
    locale: Option<Box<locale::Device>>,
    geometry: Option<Box<geometry::Samples>>,
    #[cfg(test)]
    force_whole: bool,
    #[cfg(test)]
    disable_selection: bool,
    #[cfg(test)]
    evaluations: usize,
    /// Bodies of at-read derives that ran.
    #[cfg(test)]
    derive_runs: core::cell::Cell<usize>,
    data: Option<Box<dyn exact_core_data::Book>>,
    baked: BTreeMap<usize, data::Baked>,
    project_fields: bool,
    order_members: bool,
    visit_inputs: Option<visits::Reader>,
    /// The slots that tell the status of each visit's request.
    #[cfg(exact_visit_status)]
    visit_status: Box<[visits::StatusSlot]>,
    schedule: bool,
    mutation_start: usize,
    region: Option<MountedRegion>,
    routes: Option<(MountedRoutes, crate::RouteLinks)>,
    #[cfg(exact_route_results)]
    receivers: BTreeMap<(u64, u64), results::Receiver>,
    /// The evaluator the product linked; boot refuses a stateful plan without one.
    run: Option<crate::RunLink>,
    theme: Option<crate::theme::SessionTheme>,
    /// The carried columns' link, in a product whose plan sets a carried property.
    columns: Option<&'static crate::ColumnLink>,
    /// Whether the product leaves out the grid solver. A store or a reply can still hold `grid`
    /// for a choice of other `display` words.
    no_grid: bool,
    now_ms: f64,
    settled_ms: f64,
    change_key: Option<f64>,
    plan: Option<crate::PlanRef>,
    graph: Bindings<Value, (), Destination>,
    derives: Vec<Option<Derived>>,
    #[cfg(test)]
    alias_cells: Vec<exact_core::demand::CellId>,
    bodies: Bodies,
    patched_bodies: BTreeMap<usize, alloc::rc::Rc<[Step]>>,
    #[cfg(exact_shared_derives)]
    shareable: exact_core_eval::Shareable,
    route_guards: Vec<guards::RouteGuardSpec>,
    settled: guards::Settled,
    /// After a `reset` the guards ask again once no mutation runs. An earlier request could reach
    /// the server before the one that signs out.
    guards_ask: bool,
    modals: modals::Modals,
    commands: Vec<(String, Vec<Value>)>,
    #[cfg(any(not(exact_core_product), exact_reveal_results))]
    reveals: reveals::Waiting,
    #[cfg(any(not(exact_core_product), exact_swipe_toggles))]
    open_swipes: Vec<OpenSwipe>,
    dialog_host: Option<crate::AdmissionHost>,
    /// Whether an id can name a search field, which `close` ends like a dialog.
    names_search: Option<fn(&Plan, &str) -> bool>,
    #[cfg(not(exact_core_product))]
    sent: Option<Box<BTreeMap<u32, (u64, Vec<Value>)>>>,
    last_turn_reset: bool,
    #[cfg(any(
        not(exact_core_product),
        exact_host_appkit,
        exact_key_routes,
        exact_pointer_capture
    ))]
    stopped_key: bool,
    timers: Vec<timers::TimerSlot>,
    /// Each mounted framed instance's own timers (`component_def_timers`).
    instance_timers: timers::Instances,
    split_geometry: Option<exact_core_eval::routes::ViewportGeometry>,
    split_saved_styles: splits::PaneStyleState,
    live_times: Option<Box<crate::live_time::LiveTimes>>,
    /// Kept answers retained across early post-boot turns so account-gated `keep` resources
    /// (e.g. `when account.state == "signed-in"`) hydrate immediately when their gate first opens
    /// (`LLP 1172.009` step 3). `None` when no kept image was supplied at boot (`P9`).
    kept_seed: Option<Box<exact_core_data::kept::KeptImage>>,
    /// The first ticket whose answer may be kept. Earlier requests were sent before a `reset`.
    kept_from: u64,
    /// The first ticket of the turn of the last `reset`. The realm of an earlier call has ended.
    #[cfg(any(exact_data_actor, not(exact_core_product)))]
    reset_at: u64,
    #[cfg(not(exact_core_no_std))]
    action_hook: Option<alloc::rc::Rc<core::cell::RefCell<dyn hooks::ActionHook>>>,
    #[cfg(not(exact_core_no_std))]
    settings: Option<alloc::sync::Arc<dyn hooks::RootSettings>>,
    #[cfg(not(exact_core_no_std))]
    pending_direct_slots: Vec<(SlotsId, Value)>,
    #[cfg(all(
        exact_restoration_state,
        not(exact_core_no_std),
        any(not(exact_core_product), exact_forget)
    ))]
    window_choices: Option<Box<BTreeSet<u32>>>,
    #[cfg(not(exact_core_no_std))]
    /// Held only once an action can measure: a page that measures nothing keeps a word.
    action_geometry: Option<Box<hooks::Geometry>>,
    #[cfg(all(
        not(exact_core_no_std),
        any(exact_selection_events, not(exact_core_product))
    ))]
    selection_revision: u64,
    /// The selection after the edit whose text comes next, where the host sends it first.
    #[cfg(all(
        not(exact_core_no_std),
        any(exact_selection_events, not(exact_core_product))
    ))]
    edit_selection: [usize; 2],
    /// What the plan's actions read from the last layout.
    #[cfg(not(exact_core_no_std))]
    layout_reads: LayoutReads,
    #[cfg(not(exact_core_no_std))]
    layout_actions: Box<[core::cell::OnceCell<bool>]>,
    #[cfg(not(exact_core_no_std))]
    running_action: core::cell::Cell<Option<u32>>,
    #[cfg(not(exact_core_no_std))]
    last_write_pcs: core::cell::RefCell<Vec<(SlotsId, u64)>>,
}
/// The route link installs the table and its destructor together.
type MountedRoutes = Box<dyn core::borrow::BorrowMut<exact_core_eval::routes::Routes>>;

impl State {
    fn guards_read(&self, resource: usize) -> bool {
        self.route_guards
            .iter()
            .any(|g| g.resources.contains(&resource))
    }

    /// After a `reset` no screen starts with a kept answer, and none that is on its way is kept.
    /// The guards ask for their answers again.
    fn end_kept(&mut self) {
        self.guards_ask = true;
        self.kept_seed = None;
        self.kept_from = self.data.as_ref().map_or(0, |data| data.next_ticket());
        #[cfg(any(exact_data_actor, not(exact_core_product)))]
        {
            self.reset_at = self.kept_from;
        }
    }
    fn routes_mut(&mut self) -> Option<&mut exact_core_eval::routes::Routes> {
        Some(self.routes.as_mut()?.0.as_mut().borrow_mut())
    }

    fn routing(&self) -> Option<(&exact_core_eval::routes::Routes, crate::RouteLinks)> {
        let (routes, link) = self.routes.as_ref()?;
        Some((routes.as_ref().borrow(), *link))
    }

    // A scalar such as `auto` can name a theme token. Let the publisher look it up.
    fn row_literals<const SELECT: u32>(&self) -> Option<exact_core::keyed::tree::StyleOf<Value>> {
        let plan = self.plan.as_ref()?;
        crate::baked::row_literals::<SELECT>(self.no_grid).filter(|_| plan.theme.is_empty())
    }

    /// Only a plan with a carried column has live times, so no other product links their code.
    fn live_times<const SELECT: u32>(&self) -> Option<&crate::live_time::LiveTimes> {
        if SELECT & crate::CARRIED != 0 {
            self.live_times.as_deref()
        } else {
            None
        }
    }

    fn columns<const SELECT: u32>(&self) -> Option<&'static crate::ColumnLink> {
        if SELECT & crate::CARRIED != 0 {
            self.columns
        } else {
            None
        }
    }
}

/// Only the stateful mount installs a state and its destructor. A static session
/// carries no concrete state through its own destruction or through a reader.
#[derive(Default)]
struct MountedState<const SELECT: u32>(Option<Box<dyn core::any::Any>>);

impl<const SELECT: u32> MountedState<SELECT> {
    fn as_ref(&self) -> Option<&State> {
        if SELECT & crate::STATEFUL == 0 {
            return None;
        }
        let state = self.0.as_deref()?;
        if const { SELECT & crate::ROOT_FONT != 0 } {
            Some(&state.downcast_ref::<root_font::WithFont>()?.0)
        } else {
            state.downcast_ref()
        }
    }
    fn as_mut(&mut self) -> Option<&mut State> {
        Some(self.parts_mut()?.0)
    }
}

pub struct Session<const DATA: bool = true, const SELECT: u32 = { u32::MAX }> {
    core: CoreSession,
    styles: Option<Box<dyn crate::baked::Operands>>,
    /// Shared with whoever else holds it: the session borrows nothing from its caller.
    plan: crate::PlanRef,
    state: MountedState<SELECT>,
    mounted: Sites,
    pending_views: Option<Box<geometry::PendingViews>>,
    #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
    kept_mutations: Box<kept_mutations::Local>,
    journal: Vec<String>,
    now_ms: f64,
}

pub type ActionError = exact_core::vm::action::ActionFault<ActionsId, EventError, Trap>;

mod actions;
#[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
pub mod kept_mutations;
#[cfg(exact_route_results)]
mod results;
pub use actions::mouse_record;
use actions::resolve_action_prop;
#[cfg(exact_host_appkit)]
pub use actions::HistoryStep;
mod columns;
mod data;
pub(crate) mod geometry;
mod guards;
#[cfg(not(exact_core_no_std))]
pub mod hooks;
pub(crate) mod visits;
pub use guards::{RouteOps, TabGuardVerdict};
#[cfg(exact_live_reads)]
mod feeds;
#[cfg(feature = "app-modules")]
mod iterators;
pub(crate) mod rows;
pub(crate) mod scheduled;
mod settlement;
mod splits;
#[cfg(all(
    feature = "app-modules",
    any(not(exact_core_product), exact_event_streams)
))]
mod streams;
pub use geometry::{
    geometry_auxiliary, geometry_bar, geometry_bar_guide, geometry_chrome, geometry_hierarchy,
    geometry_insets, geometry_keyboard, geometry_keyboard_guide, geometry_keyboard_tracking,
    geometry_scroll_phase, geometry_size_classes, geometry_tab_accessory,
    geometry_tab_presentation, geometry_view, reads_resource, GeometryInsets, NativeBand,
    NativeReport, NativeSnapshot, ReservedRegion, ViewSample,
};
pub use splits::OwnerBlock;
mod timers;
mod turns;
#[cfg(exact_visit_visible)]
mod visible;

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    fn position(&self) -> Option<RegionPosition> {
        Some(self.state.as_ref()?.region.as_ref()?.position)
    }
    pub fn target(&self, name: &str) -> Option<SlotId> {
        self.mounted.names.target(&self.core, self.position(), name)
    }
    pub fn for_each_test_identifier(&self, mut f: impl FnMut(SlotId, &str)) {
        for (id, name, _) in self.mounted.names.iter() {
            f(id, name);
        }
        if let Some(region) = self.position() {
            let skip = self.unnamed_windows();
            let omit = |id| {
                SELECT & crate::WINDOWS != 0 && skip.is_some_and(|w| w.total_count(id).is_some())
            };
            for (id, name, _) in named_except(&self.core, region.parent, omit) {
                f(id, name);
            }
        }
    }
    pub fn handler(&self, target: SlotId, kind: EventKind) -> Option<ActionsId> {
        self.handler_row(target, kind).map(|h| h.action)
    }

    pub fn handler_row(&self, target: SlotId, kind: EventKind) -> Option<exact_plan::HandlersRow> {
        // The row carries its declaration. Only invocation needs the enclosing context.
        let site = self.core.declaration(target).map(exact_plan::NodesId);
        self.mounted.handler(&self.plan, target, site, kind).ok()
    }
    /// Return the authored plan node ID mounted at `slot`, whether static or inside a region.
    pub fn node_site(&self, slot: SlotId) -> Option<exact_plan::NodesId> {
        self.mounted
            .node(slot)
            .or_else(|| self.core.declaration(slot).map(exact_plan::NodesId))
    }

    fn occurrence(&self, id: SlotId) -> Option<&(u32, Context<Value>)> {
        let r = self.state.as_ref()?.region.as_ref()?;
        let key = self.core.repeated_row(id)?.key(0)?;
        let exact_core::keyed::Scalar::Utf8(key) = key else {
            return None;
        };
        self.instances(r, id).site(key)
    }
    fn instances<'a>(&'a self, region: &'a MountedRegion, id: SlotId) -> &'a Instances<Value> {
        self.windows()
            .and_then(|windows| windows.instances(&self.core, id))
            .unwrap_or(&region.live)
    }
    pub fn dispatch(
        &mut self,
        target: SlotId,
        kind: EventKind,
        payload: Option<Value>,
    ) -> Result<(), ActionError> {
        self.dispatch_at(target, kind, payload, None)
            .map(drop)
            .map_err(|e| match e {
                ActionError::Event(EventError::Argument(trap)) => ActionError::Trap(trap),
                other => other,
            })
    }
    /// Sample live time for this delivery and return the root slots its commit changed.
    pub fn dispatch_at(
        &mut self,
        target: SlotId,
        kind: EventKind,
        payload: Option<Value>,
        now: Option<f64>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        self.dispatch_input(target, kind, payload, now, None, false)
    }

    /// A value captured while the editor still had marked text.
    pub fn dispatch_marked(
        &mut self,
        target: SlotId,
        value: Value,
        now: Option<f64>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        self.dispatch_input(target, EventKind::Input, Some(value), now, None, true)
    }

    fn dispatch_input(
        &mut self,
        target: SlotId,
        kind: EventKind,
        payload: Option<Value>,
        now: Option<f64>,
        mouse: Option<&dyn Fn(&Self) -> Value>,
        composing: bool,
    ) -> Result<Vec<SlotsId>, ActionError> {
        let missing = ActionError::Event(EventError::UnknownTarget(target));
        self.sampled(now, missing, |s| {
            #[allow(unused_mut)]
            let mut selection = [0, 0];
            #[cfg(all(
                not(exact_core_no_std),
                any(exact_selection_events, not(exact_core_product))
            ))]
            if let Some(state) = s.state.as_mut() {
                selection = core::mem::take(&mut state.edit_selection);
            }
            // Only the resolved action determines whether it takes a trailing record.
            let input = payload.is_some() && matches!(kind, EventKind::Input | EventKind::Change);
            let (action, mut args, context) = if kind == EventKind::Press {
                #[cfg(exact_list_selection)]
                if const { SELECT & crate::WINDOWS != 0 } {
                    if let Some(result) = s.press_row::<{ cfg!(target_os = "ios") }>(target, |s| {
                        payload.clone().or_else(|| mouse.map(|read| read(s)))
                    }) {
                        return result;
                    }
                }
                s.press_invocation(target, || payload.or_else(|| mouse.map(|read| read(s))))?
            } else {
                s.invocation(target, kind, payload)?
            };
            if input && args.len() + 1 == s.plan.action(action).params.len as usize {
                if let Some(value) = args.last().filter(|v| v.is_str()) {
                    // A full value alone supplies neither a caret nor an insertion.
                    args.push(crate::input_record(
                        value, false, selection, "none", "", None, composing,
                    ));
                }
            }
            s.invoke_event(action, &args, context, kind)
        })
    }

    /// Run one turn at the sampled live time; a refused turn keeps the earlier time.
    fn sampled<T>(
        &mut self,
        now: Option<f64>,
        missing: ActionError,
        turn: impl FnOnce(&mut Self) -> Result<T, ActionError>,
    ) -> Result<T, ActionError> {
        let old = self.now_ms;
        let sampled = now.filter(|t| (old..=MAX_CLOCK).contains(t)).unwrap_or(old);
        self.state.as_mut().ok_or(missing)?.now_ms = sampled;
        let result = turn(self);
        if result.is_ok() {
            self.now_ms = sampled;
        } else {
            self.state.as_mut().unwrap().now_ms = old;
        }
        result
    }
    fn invocation(
        &self,
        target: SlotId,
        kind: EventKind,
        payload: Option<Value>,
    ) -> Result<(ActionsId, Vec<Value>, Context<Value>), ActionError> {
        let state = self
            .state
            .as_ref()
            .ok_or(ActionError::Event(EventError::UnknownTarget(target)))?;
        let changes = BTreeMap::new();
        let mut snapshot = Image::<DATA>::new(state, &changes);
        let site = self
            .occurrence(target)
            .map(|(id, f)| {
                snapshot.context = f.clone();
                exact_plan::NodesId(*id)
            })
            .or_else(|| self.core.declaration(target).map(exact_plan::NodesId));
        let (action, args) = self
            .mounted
            .invocation(
                &self.plan,
                target,
                site,
                kind,
                payload,
                &mut snapshot,
                state.run,
            )
            .map_err(ActionError::Event)?;
        let (action, args) = resolve_action_prop(&self.plan, &mut snapshot, action, args)?;
        #[cfg(exact_list_selection)]
        let args = if const { SELECT & crate::WINDOWS != 0 } {
            let stale = || ActionError::Event(EventError::UnknownTarget(target));
            let mut args = args;
            let row = self.plan.action(action);
            if kind == EventKind::Contextmenu && self.plan.str(row.name).starts_with("@listMenu/") {
                args = vec![self.menu_snapshot(target).ok_or_else(stale)?];
            } else if let [_, Value::Number(n)] = args.as_slice() {
                if kind == EventKind::Press
                    && *n < 0.
                    && row
                        .params
                        .iter()
                        .last()
                        .is_some_and(|id| self.plan.str(self.plan.param(id).name) == "@list")
                {
                    let held = snapshot
                        .slot(SlotsId((-1. - n) as u32), 0)
                        .map_err(|_| stale())?;
                    let (event, arm) = self.menu_press(&held).ok_or_else(stale)?;
                    args[0] = event;
                    args[1] = arm;
                }
            }
            args
        } else {
            args
        };
        Ok((action, args, snapshot.context))
    }

    /// The session clock, in milliseconds.
    pub fn now(&self) -> f64 {
        self.now_ms
    }
    /// Set the explicit arrival key inherited by any `change(...)` timer opened during the
    /// current turn.
    pub fn set_change_key(&mut self, key: Option<f64>) {
        if let Some(state) = self.state.as_mut() {
            state.change_key = key;
        }
    }
    /// Reschedule a repeating live timer or polled source after a live completion sample.
    /// A frame timer beats again after `frame_ms`, or at 60 Hz when it is zero.
    pub fn reschedule_live_due(
        &mut self,
        due: crate::Due,
        nominal: f64,
        done: f64,
        cutoff: f64,
        frame_ms: f64,
    ) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        match due {
            crate::Due::Poll(index) if DATA => {
                if let Some(data) = state.data.as_mut() {
                    data.reschedule_poll(index, nominal, done, cutoff);
                }
            }
            crate::Due::Timer(index) => {
                let row = &self.plan.timers[index];
                if index >= state.timers.len() {
                    // Every instance of the row that fired live at `nominal` takes this sample.
                    for (_, t) in (state.instance_timers.iter_mut())
                        .filter(|((i, _), t)| *i == index && t.fired == Some(nominal))
                    {
                        t.fired = None;
                        timers::reschedule_live(row, &mut t.slot, nominal, done, cutoff, frame_ms);
                    }
                } else if let Some(slot) = state.timers.get_mut(index) {
                    timers::reschedule_live(row, slot, nominal, done, cutoff, frame_ms);
                }
            }
            _ => {}
        }
    }
    /// The display presents a frame at `at`: a frame timer that beats within `reach` is due.
    pub fn meet_frame(&mut self, at: f64, reach: f64) {
        if const { SELECT & crate::TIMERS != 0 } {
            if let Some(state) = self.state.as_mut() {
                timers::meet_frame(state, &self.plan, at, reach);
            }
        }
    }
    /// Advance the session clock. Schedulers run current-time work through the data book.
    pub fn advance(&mut self, delta: f64) -> Result<(), ActionError> {
        if !delta.is_finite() {
            return Err(ActionError::NonFiniteClock);
        }
        let now = self.now_ms + delta.max(0.);
        if now > MAX_CLOCK {
            return Err(ActionError::ClockOutOfRange);
        }
        self.now_ms = now;
        if let Some(state) = self.state.as_mut() {
            state.now_ms = now;
        }
        Ok(())
    }

    /// Apply a host's next router value to the already mounted document, at the live time
    /// sampled when the turn began.
    pub fn set_route(&mut self, value: Value, now: Option<f64>) -> Result<(), ActionError> {
        let slot = self.plan.router.ok_or(ActionError::MissingRouter)?;
        self.write_slot(slot, value, now, ActionIntents::default())
    }

    /// Host and sibling resets retire the same reads as a reset written in Contract. A `fenced`
    /// one is another window's, and [`Self::end_kept`] follows.
    pub fn reset_route(
        &mut self,
        value: Value,
        now: Option<f64>,
        fenced: bool,
    ) -> Result<(), ActionError> {
        let slot = self.plan.router.ok_or(ActionError::MissingRouter)?;
        self.write_slot(
            slot,
            value,
            now,
            ActionIntents {
                did_reset: true,
                fenced,
                ..ActionIntents::default()
            },
        )
    }

    /// Only user navigation consults the editor.
    #[cfg(exact_confirm_leave)]
    pub fn move_route(&mut self, value: Value, now: Option<f64>) -> Result<(), ActionError> {
        let slot = self.plan.router.ok_or(ActionError::MissingRouter)?;
        self.write_slot(
            slot,
            value,
            now,
            ActionIntents {
                user_move: true,
                ..ActionIntents::default()
            },
        )
    }

    /// One turn that writes a slot for the host.
    fn write_slot(
        &mut self,
        slot: SlotsId,
        value: Value,
        now: Option<f64>,
        mut intents: ActionIntents,
    ) -> Result<(), ActionError> {
        intents.writes = vec![(slot, value)];
        self.sampled(now, ActionError::MissingRouter, |s| {
            s.settle_intents(intents).map(drop)
        })
    }
}

/// The lists that a render refreshed in place.
type Refreshes = Box<[exact_core::keyed::tree::Refreshed<Value>]>;

/// Take the lists that `parts` refreshed, and count their work.
fn refreshes(turn: &Turn<'_>, parts: Option<&mut Siblings<Value>>) -> Refreshes {
    let refreshed = parts.map_or_else(Default::default, |parts| parts.take_refreshed());
    turn.table_work().count(|count| {
        for list in &refreshed {
            count.rows_visited += list.len() as u64;
            count.bindings_run += list.bindings() as u64;
        }
    });
    refreshed
}

/// Whether to render every part after a refusal. A refreshed list can charge the budget more
/// than its text takes, so only a render of every part tells whether the budget is spent.
fn restarts(scope: &mut dyn Scope) -> bool {
    exact_core::keyed::tree::REFRESHES
        && (scope.siblings()).is_some_and(|(parts, reads)| parts.restart(reads))
}

#[cfg(all(test, debug_assertions))]
impl Session {
    pub(crate) fn region_program(&self) -> &dyn core::any::Any {
        let region = self.state.as_ref().unwrap().region.as_ref().unwrap();
        crate::lists::cells::authored(region.program::<{ u32::MAX }>())
    }
}

impl MountedRegion {
    fn windows(&self) -> Option<&Windows> {
        self.program.downcast_ref::<Payload>().map(|p| &p.windows)
    }

    fn program<const SELECT: u32>(&self) -> &dyn core::any::Any {
        if const { SELECT & crate::WINDOWS != 0 } {
            if let Some(payload) = self.program.downcast_ref::<Payload>() {
                return payload.program.as_ref();
            }
        }
        self.program.as_ref()
    }

    /// Mount and replay must choose the same renderer for a keyed region.
    #[allow(clippy::too_many_arguments)]
    fn whole<const DATA: bool>(
        p: &Plan,
        render: crate::RegionRender,
        source: &dyn core::any::Any,
        program: Option<&rows::Program<'_>>,
        keyed: Option<u32>,
        image: &mut Image<'_, DATA>,
        previous: &Instances<Value>,
        locals: &LocalWrites<Value>,
    ) -> Result<
        (
            Vec<exact_core::keyed::tree::Node<Value>>,
            Instances<Value>,
            Option<(crate::KeptLinks, Box<dyn core::any::Any>)>,
        ),
        Trap,
    > {
        if let Some((program, region)) = program.zip(keyed) {
            let mut live = Instances::default();
            let (nodes, rows) =
                (program.links.fns.whole)(program, p, region, image, previous, locals, &mut live)?;
            return Ok((nodes, live, Some((program.links, rows))));
        }
        let mut borrowed = program.and_then(|p| p.hook).map(rows::WindowHook::borrow);
        let mut hook = borrowed
            .as_mut()
            .map(|s| &mut **s as &mut dyn exact_core_regions::template::Sole);
        let mut rendered = render(source, p, image, previous, locals, &mut hook);
        if rendered.is_err() && hook.is_none() && restarts(image) {
            rendered = render(source, p, image, previous, locals, &mut hook);
        }
        let (nodes, live) = rendered?;
        Ok((nodes, live, None))
    }

    #[allow(clippy::too_many_arguments)]
    fn render_whole<const DATA: bool, const SELECT: u32>(
        &self,
        plan: &Plan,
        program: Option<&rows::Program<'_>>,
        image: &mut Image<'_, DATA>,
        writes: &LocalWrites<Value>,
        turn: &mut Turn<'_>,
        sites: Option<&core::cell::RefCell<list::forest::Sites<'_>>>,
        publish: &crate::Repeated<'_>,
    ) -> Result<(RegionChange, usize), rows::Failure> {
        #[cfg(exact_positions)]
        turn.retire_positions();
        let keyed = program
            .filter(|_| self.rows.is_some())
            .and_then(|p| (p.links.rows)(p.program));
        let (nodes, mut live, kept) = Self::whole(
            plan,
            self.render,
            self.program::<SELECT>(),
            program,
            keyed,
            image,
            &self.live,
            writes,
        )?;
        turn.table_work().count(|count| {
            count.rows_rendered += nodes.len() as u64;
            count.bindings_run += rendered_fields(&nodes);
        });
        #[cfg(test)]
        let rendered = work_tests::subtree_size(&nodes);
        #[cfg(not(test))]
        let rendered = 0;
        if let Some(sites) = sites.filter(|_| SELECT & crate::WINDOWS != 0) {
            sites.borrow_mut().place(
                turn,
                self.position.parent,
                nodes,
                &self.live,
                &mut live,
                image.siblings.as_deref(),
            )?;
        } else {
            (self.tree.reconcile)(
                turn,
                self.position.parent,
                nodes,
                &self.live,
                &mut live,
                image.siblings.as_deref(),
                publish,
                image.state.row_literals::<SELECT>(),
            )?;
        }
        let rows = kept.map(|(links, mut rows)| {
            (links.fns.placed)(rows.as_mut(), turn, self.position.parent);
            (links, rows)
        });
        let mut siblings = image.siblings.take();
        let refreshed = refreshes(turn, siblings.as_deref_mut());
        Ok((
            RegionChange::Whole {
                reads: Subscriptions::new(core::mem::take(&mut image.reads), siblings),
                live,
                refreshed,
                rows,
            },
            rendered,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_windows<const DATA: bool, const SELECT: u32>(
        &self,
        plan: &Plan,
        base: rows::Program<'_>,
        image: &mut Image<'_, DATA>,
        writes: &LocalWrites<Value>,
        turn: &mut Turn<'_>,
        sites: core::cell::RefCell<list::forest::Sites<'_>>,
        change: &mut Option<RegionChange>,
        mut whole: bool,
    ) -> Result<(list::forest::Changes, usize), rows::Failure> {
        let mut asked = writes.clone();
        let mut rendered = 0;
        loop {
            let mut ready = sites
                .borrow_mut()
                .ready(whole, plan, turn, image, change.as_ref())?;
            ready.openings.retain(|site, _| !asked.contains_key(site));
            if ready.openings.is_empty() {
                return Ok((sites.into_inner().stage_ready(ready, turn)?, rendered));
            }
            asked.append(&mut ready.openings);
            sites.borrow_mut().preserve(ready);
            let program = rows::Program {
                hook: Some(&sites),
                ..base
            };
            let (outer, count) = self.render_whole::<DATA, SELECT>(
                plan,
                Some(&program),
                image,
                &asked,
                turn,
                Some(&sites),
                program.publish,
            )?;
            *change = Some(outer);
            rendered += count;
            whole = true;
        }
    }

    fn install_region(&mut self, change: RegionChange) {
        match change {
            RegionChange::Unread(writes) => self.live.install_unread(writes),
            RegionChange::Whole {
                reads,
                live,
                refreshed,
                rows,
            } => {
                self.reads = reads;
                self.live = live;
                self.live.install_refreshed(refreshed);
                self.rows = rows;
            }
            RegionChange::Rows(patch) => {
                let (kept, rows) = self.rows.as_mut().expect("kept region");
                (kept.fns.install)(rows.as_mut(), patch, &mut self.live, &mut self.reads);
            }
            RegionChange::WithWindows(_) => unreachable!("outer region change"),
        }
    }
}

struct PreparedEffects {
    commands: Vec<(String, Vec<Value>)>,
    /// For each command that names an action for its result.
    #[cfg(any(not(exact_core_product), exact_reveal_results))]
    around: Vec<reveals::Around>,
    timer_updates: Vec<timers::TimerUpdate>,
    instance_timers: Option<timers::Instances>,
    live_times: Option<Box<crate::live_time::LiveTimes>>,
}
struct Prepared {
    candidate: Candidate<Value>,
    region_reads: Option<RegionChange>,
    names: exact_core::scene_names::Names,
    #[cfg_attr(not(test), allow(dead_code))]
    runs: usize,
    lines: Vec<String>,
    work: Option<Box<dyn core::any::Any>>,
    effects: Option<Box<PreparedEffects>>,
}

#[derive(Default)]
struct ActionIntents {
    #[cfg(exact_confirm_leave)]
    user_move: bool,
    #[cfg(exact_route_results)]
    result: Option<results::Intent>,
    #[cfg(exact_list_selection)]
    boot_questions: BTreeMap<usize, exact_core_data::Question>,
    /// The first order of the keys that a visit or another component instance owns.
    #[cfg(exact_list_selection)]
    locals: LocalWrites<Value>,
    #[cfg(exact_list_selection)]
    opened: Vec<Context<Value>>,
    #[cfg(exact_locale_choice)]
    locale_choice: Option<locale::Choice>,
    #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
    kept_flags: Vec<(usize, bool)>,
    #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
    kept_order: Vec<kept_mutations::Intent>,
    writes: Vec<(SlotsId, Value)>,
    /// The kept values that `forget` removes, with the initial value it stored for each.
    #[cfg(all(not(exact_core_no_std), any(not(exact_core_product), exact_forget)))]
    forgotten: Vec<(SlotsId, Value)>,
    journal: Vec<String>,
    demands: BTreeMap<usize, Demand>,
    sends: Vec<exact_core_data::Send>,
    /// The key of the send that the next instruction makes.
    #[cfg(exact_send_keys)]
    send_key: Option<Value>,
    commands: Vec<(String, Vec<Value>)>,
    /// How many of `sends` a clipboard text already carries.
    #[cfg(feature = "clipboard-order")]
    carried: usize,
    #[cfg(any(not(exact_core_product), exact_reveal_results))]
    around: Vec<reveals::Around>,
    head: Option<usize>,
    did_reset: bool,
    fenced: bool,
}
fn install<const DATA: bool, const SELECT: u32>(
    state: &mut State,
    sites: &mut Sites,
    journal: &mut Vec<String>,
    prepared: Prepared,
) {
    state.settled_ms = state.now_ms;
    #[cfg(test)]
    {
        state.evaluations += prepared.runs;
    }
    sites.names = prepared.names;
    journal.extend(prepared.lines);
    #[cfg(any(not(exact_core_product), exact_reveal_results))]
    let mut around = Vec::new();
    let (commands, timer_updates, instance_timers, live_times) = match prepared.effects {
        Some(effects) => {
            #[cfg(any(not(exact_core_product), exact_reveal_results))]
            {
                around = effects.around;
            }
            (
                effects.commands,
                effects.timer_updates,
                effects.instance_timers,
                effects.live_times,
            )
        }
        None => (Vec::new(), Vec::new(), None, None),
    };
    #[cfg(any(
        not(exact_core_product),
        exact_host_appkit,
        exact_key_routes,
        exact_pointer_capture
    ))]
    {
        state.stopped_key = false;
    }
    #[cfg(any(not(exact_core_product), exact_reveal_results))]
    let mut around = around.into_iter();
    for (name, args) in commands {
        #[cfg(any(not(exact_core_product), exact_reveal_results))]
        if exact_plan::command_result(&name).is_some() {
            let around = around.next().unwrap_or_default();
            #[cfg(exact_motion_results)]
            let (id, args) = reveals::moved(&name, args);
            let ticket = state.reveals.wait(&name, args, around);
            #[cfg_attr(not(exact_motion_results), allow(unused_mut))]
            let mut sent = vec![Value::Number(ticket.into())];
            #[cfg(exact_motion_results)]
            sent.extend(id);
            state.commands.push((name, sent));
            continue;
        }
        #[cfg(any(
            not(exact_core_product),
            exact_host_appkit,
            exact_key_routes,
            exact_pointer_capture
        ))]
        if name == "stopPropagation" {
            state.stopped_key = true;
            continue;
        }
        if matches!(name.as_str(), "showModal" | "close") {
            if let Some(id) = args.first().and_then(Value::as_str) {
                if name == "showModal" {
                    state.modals.show(id);
                } else {
                    // A host that takes dialog commands reports the close itself.
                    let keep = state.dialog_host.is_none();
                    state.modals.close_from_action(id, keep);
                }
            }
        }
        state.commands.push((name, args));
    }
    if DATA && !state.baked.is_empty() {
        let changes = &prepared.candidate.changes;
        state.baked.retain(|_, b| !changes.contains_key(&b.cell));
    }
    prepared.candidate.install(&mut state.graph);
    if const { SELECT & crate::TIMERS != 0 } && !timer_updates.is_empty() {
        timers::apply(&mut state.timers, timer_updates);
    }
    if let Some(instance_timers) = instance_timers {
        state.instance_timers = instance_timers;
    }
    if let (true, Some(work)) = (DATA, prepared.work) {
        state
            .data
            .as_mut()
            .expect("prepared resource work")
            .install(work, state.now_ms);
    }
    if let (true, Some(data)) = (DATA, &mut state.data) {
        data.settled_failures();
    }
    let mut region_reads = prepared.region_reads;
    if const { SELECT & crate::WINDOWS != 0 } {
        if let Some(RegionChange::WithWindows(change)) = region_reads {
            let (outer, change) = *change
                .downcast::<(Option<RegionChange>, list::forest::Changes)>()
                .expect("window changes");
            let payload = state
                .region
                .as_mut()
                .unwrap()
                .program
                .downcast_mut::<Payload>()
                .expect("mounted windows");
            change.install(&mut payload.windows);
            region_reads = outer;
        }
    }
    if let Some(change) = region_reads {
        state
            .region
            .as_mut()
            .expect("mounted region")
            .install_region(change);
    }
    if let Some(live_times) = live_times {
        state.live_times = Some(live_times);
    }
}

struct Image<'a, const DATA: bool, const SELECT: u32 = 0> {
    turn: ActionIntents,
    context: Context<Value>,
    state: &'a State,
    siblings: Option<Box<Siblings<Value>>>,
    deriving: u32,
    project_fields: bool,
    selecting: bool,
    questions: Option<&'a BTreeMap<usize, exact_core_data::Question>>,
    changes: &'a BTreeMap<usize, Value>,
    reads: BTreeSet<usize>,
    params: &'a [Value],
    allowed: Option<(&'a Plan, exact_plan::WritesRange)>,
    /// Number of nested calls through component bindings.
    call_depth: u8,
    shared: exact_core_eval::Shared,
}
impl<'a, const DATA: bool, const SELECT: u32> Image<'a, DATA, SELECT> {
    fn new(state: &'a State, changes: &'a BTreeMap<usize, Value>) -> Self {
        Self {
            state,
            context: Default::default(),
            siblings: None,
            deriving: u32::MAX,
            project_fields: false,
            selecting: false,
            questions: None,
            turn: Default::default(),
            changes,
            reads: BTreeSet::new(),
            params: &[],
            allowed: None,
            call_depth: 0,
            shared: Default::default(),
        }
    }
    fn read_cell(&mut self, cell: usize, pc: usize) -> Result<Value, Trap> {
        self.state
            .graph
            .read(cell, self.changes, &mut self.reads)
            .cloned()
            .ok_or_else(|| Trap::Malformed { pc })
    }
}
/// Evaluate through the product's linked evaluator, which boot required.
fn eval(
    run: Option<crate::RunLink>,
    steps: &[Step],
    plan: &Plan,
    scope: &mut dyn Scope,
) -> Result<Value, Trap> {
    run.ok_or(Trap::Malformed { pc: 0 })?(steps, plan, scope)
}

mod boot;
use boot::launchable;
#[cfg(not(exact_core_product))]
pub use boot::DevelopmentLaunch;
#[cfg(not(exact_core_no_std))]
pub use boot::LayoutReads;
pub use boot::{boot_linked, boot_product, boot_selected, Admitted};

/// Each distinct refusal is journaled once per commit.
/// The field bodies a render evaluated, over every node it produced.
#[cfg(debug_assertions)]
fn rendered_fields(rows: &[exact_core::keyed::tree::Node<Value>]) -> u64 {
    rows.iter()
        .map(|n| n.fields.len() as u64 + 2 + rendered_fields(&n.children))
        .sum()
}
#[cfg(not(debug_assertions))]
fn rendered_fields(_: &[exact_core::keyed::tree::Node<Value>]) -> u64 {
    0
}
fn once(mut lines: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    lines.retain(|line| seen.insert(line.clone()));
    lines
}

#[cfg(test)]
#[path = "state_work_tests.rs"]
pub(crate) mod work_tests;

#[cfg(all(test, debug_assertions))]
#[path = "state/data_work_tests.rs"]
mod data_work_tests;

#[cfg(test)]
#[path = "state/door_tests.rs"]
mod door_tests;
#[cfg(all(test, exact_send_keys))]
mod keyed_tests;

pub(crate) mod delivered;
pub use delivered::{
    delivered_interval, delivered_regions, delivered_rows, delivered_tabs, delivering, delivers,
    rows_beside, DeliveredRegion, DELIVERED,
};
#[cfg(test)]
mod budget_tests;
#[cfg(test)]
mod component_work_tests;
#[cfg(test)]
mod landed_tests;
#[cfg(test)]
mod local_write_tests;
#[cfg(test)]
mod omitted_record_tests;
#[cfg(test)]
mod remount_tests;
#[cfg(test)]
mod shared_answer_tests;
#[cfg(test)]
mod shared_tests;
#[cfg(test)]
mod sibling_tests;

#[cfg(all(test, not(exact_core_no_std)))]
mod settings_tests;
#[cfg(test)]
mod update_wait_tests;
