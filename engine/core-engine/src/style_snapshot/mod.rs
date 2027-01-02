//! Runner-free development style, token, mode, region, and frame-evaluation snapshot
//! over a live [`CoreEngine`] session's committed state (LLP 1230 Wave 4B).
//!
//! Projects the authored plan against `CoreEngine`'s committed root slots, resources,
//! router, and clock using `exact-core-eval` + `exact-kernel` (`NodeArena`) so all 254
//! `StyleId` properties, logical-ancestor inheritance, platform control starts, `-exact-mode`
//! pins, per-row token provenance, active regions, and `SelectionTable::selection_program()`
//! evaluation work with zero `exact-runner` dependency and 0 B in release/product builds.

mod builder;
mod harness;
mod helpers;
mod index;
#[cfg(test)]
mod snapshot_tests;
mod views;
use super::*;
use builder::{Builder, SharedFrames, SharedToken};
use exact_core_eval::{ResourcePart, Scope, Scratch, Step, Trap};
use exact_core_plan::WorkFailure;
use exact_core_route::Routes;
use exact_kernel_style::style_tree::{StyleNodeRef, StyleOp as Op, StyleTree};
use exact_kernel_style::{NodeType, StyleId, StyleProps};
type ViewId = u32;
use exact_plan::{
    ArmsId, BindingKind, Code, ComponentSlotsId, ComponentUsesId, NodesId, Opcode, Plan,
    RegionKind, RegionsId, SlotsId, Value,
};
use exact_plan_kernel_helpers::bridge;
#[cfg(exact_engine_development)]
pub(crate) use helpers::row_keys_for;
use helpers::{parse_core_row_keys, static_resources, with_row_address};
pub use index::{IndexTables, PlanIndex};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

/// One lexical step along a mounted node's enclosing region path (matching `InstanceStep`).
#[derive(Clone, Debug, PartialEq)]
pub enum SsrInstanceStep {
    Row {
        region: RegionsId,
        key: Value,
    },
    Arm {
        region: RegionsId,
        arm: Option<usize>,
    },
}

/// The steps that distinguish occurrences of one authored site in a document.
/// Conditional arms have distinct sites. Equal row keys count from zero in their own list.
pub enum SsrOccurrence<'a> {
    Component(ComponentUsesId),
    Row(RegionsId, &'a Value, usize),
    /// The outlet that shows the children and the path to it, starting with the call.
    Fill(ComponentSlotsId, Vec<SsrOccurrence<'a>>),
}

/// One row of a virtualized `List` node projected for SSR.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SsrCollectionRow {
    pub index: usize,
    pub root: ViewId,
}

/// Virtualized `List` snapshot for SSR cold-window projection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SsrCollection {
    pub count: usize,
    pub rows: Vec<SsrCollectionRow>,
}

/// Result of evaluating an expression with read tracking in [`DevStyleSnapshot::eval_tracking`].
#[derive(Clone, Debug)]
pub struct SsrEvalOutcome {
    pub value: Value,
    pub reads: Vec<(Opcode, u64)>,
}

/// One lexical frame active while evaluating bindings/selections for a mounted node.
#[derive(Debug)]
pub(crate) struct DevFrame {
    pub(super) kind: FrameKind,
    pub(super) slots: Vec<(u32, Value)>,
}

#[derive(Debug)]
pub(super) enum FrameKind {
    When {
        region: u32,
        arm: usize,
    },
    Row {
        region: u32,
        item: Value,
        index: usize,
        key: String,
        ordinal: usize,
        key_value: Value,
    },
    Bound {
        region: u32,
        arm: usize,
        value: Value,
    },
    ComponentUse {
        id: ComponentUsesId,
        carrier_region: u32,
        props: Box<[(u32, Code, Option<Value>)]>,
    },
    /// A call's children run with the caller's frames. `shown` leads from the caller to the
    /// place in the component that shows them.
    Fill {
        slot: ComponentSlotsId,
        shown: SharedFrames,
    },
}

impl DevFrame {
    pub(super) fn new(kind: FrameKind) -> Self {
        Self {
            kind,
            slots: Vec::new(),
        }
    }

    /// The region whose at-read derives this frame owns.
    fn region(&self) -> Option<u32> {
        match self.kind {
            FrameKind::When { region, .. }
            | FrameKind::Row { region, .. }
            | FrameKind::Bound { region, .. } => Some(region),
            FrameKind::ComponentUse { carrier_region, .. } => Some(carrier_region),
            FrameKind::Fill { .. } => None,
        }
    }
}

#[inline]
fn frame_prop(frames: &[Rc<DevFrame>], derive_id: u32) -> Option<(Code, Option<&Value>)> {
    frames.iter().rev().find_map(|f| match &f.kind {
        FrameKind::ComponentUse { props, .. } => props
            .iter()
            .find_map(|(id, code, val)| (*id == derive_id).then_some((*code, val.as_ref()))),
        _ => None,
    })
}

#[inline]
fn frame_slot_val(frames: &[Rc<DevFrame>], slot_id: u32) -> Option<&Value> {
    frames.iter().rev().find_map(|f| {
        f.slots
            .iter()
            .find_map(|(id, val)| (*id == slot_id).then_some(val))
    })
}

#[inline]
fn row_or_bound_frame_at(frames: &[Rc<DevFrame>], depth: u16) -> Option<&FrameKind> {
    frames
        .iter()
        .rev()
        .map(|f| &f.kind)
        .filter(|k| {
            matches!(
                k,
                FrameKind::Row { .. } | FrameKind::Bound { .. } | FrameKind::When { .. }
            )
        })
        .nth(depth as usize)
}

// A branch condition or component argument is evaluated before its nodes
// exist. Attribute its reads to the roots it emits, then check navigation
// selection on the completed tree.
#[derive(Default)]
struct FailureReads {
    pending: RefCell<Vec<usize>>,
    readers: RefCell<BTreeSet<(ViewId, usize)>>,
    scope: Cell<usize>,
    derive_scopes: Vec<Cell<usize>>,
}

impl FailureReads {
    fn begin(&self) -> usize {
        self.scope.set(self.scope.get() + 1);
        self.pending.borrow().len()
    }

    fn finish(&self, start: usize, roots: &[ViewId]) {
        for resource in self.pending.borrow_mut().drain(start..) {
            self.readers
                .borrow_mut()
                .extend(roots.iter().map(|&id| (id, resource)));
        }
        self.scope.set(self.scope.get() + 1);
    }
}

/// Snapshot of committed session values used by [`DevScope`] during projection and `eval_at`.
pub(super) struct EvalState {
    pub(super) slots: Vec<Value>,
    resources: Vec<OnceCell<Option<Value>>>,
    pub(super) resource_is_placeholder: Vec<bool>,
    tail: HashMap<usize, [Value; 5]>,
    pub(super) pending_resources: Vec<bool>,
    pub(super) current_resources: Vec<bool>,
    pub(super) failed_resources: Vec<Option<Value>>,
    failure_reads: Option<Box<FailureReads>>,
    pub(super) pending_mutations: Vec<Value>,
    pub(super) mutation_failures: Vec<Value>,
    pub(super) routes: Option<Rc<Routes>>,
    pub(super) now_ms: f64,
    /// The mode of the window, as the tuple that a token's slices count.
    pub(super) mode: u32,
    pub(super) index: Rc<PlanIndex>,
    pub(super) cached_derives: RefCell<Vec<Option<Value>>>,
    scratch: RefCell<Vec<Scratch>>,
}

impl EvalState {
    fn new(index: &Rc<PlanIndex>, routes: Option<Rc<Routes>>, now_ms: f64) -> Self {
        let plan = &index.plan;
        let n = plan.resources.len();
        Self {
            slots: vec![Value::Unit; plan.slots.len()],
            resources: (0..n).map(|_| OnceCell::new()).collect(),
            resource_is_placeholder: vec![false; n],
            pending_resources: vec![false; n],
            current_resources: vec![false; n],
            tail: HashMap::new(),
            failed_resources: vec![None; n],
            failure_reads: None,
            pending_mutations: vec![Value::Bool(false); plan.mutations.len()],
            mutation_failures: vec![Value::NONE; plan.mutations.len()],
            routes,
            now_ms,
            mode: 0,
            index: Rc::clone(index),
            cached_derives: RefCell::new(vec![None; plan.derives.len()]),
            scratch: RefCell::new(Vec::new()),
        }
    }

    fn load_static_resources(&mut self, mark_pending: bool) {
        let plan = &self.index.plan;
        let (values, placeholders) = static_resources(plan);
        self.resources = values.into_iter().map(OnceCell::from).collect();
        self.current_resources = if mark_pending {
            self.pending_resources = placeholders.clone();
            placeholders.iter().map(|p| !*p).collect()
        } else {
            let vp = exact_plan_analysis::viewport::SOURCE;
            plan.resources
                .iter()
                .map(|r| r.initial.len != 0 || plan.str(r.source) == vp)
                .collect()
        };
        self.resource_is_placeholder = placeholders;
    }

    /// The published page shows the clock and the page's facts as pending until its script reads
    /// them. The engine holds the same values, but as answers.
    fn unread_host_facts(&mut self) {
        let plan = &self.index.plan;
        for (i, unread) in static_resources(plan).1.into_iter().enumerate() {
            if unread && exact_plan::runner_owned_source(plan.str(plan.resources[i].source)) {
                self.pending_resources[i] = true;
                self.resource_is_placeholder[i] = true;
                self.current_resources[i] = false;
                self.cached_derives.get_mut().fill(None);
            }
        }
    }

    fn init_slots(&mut self, include: impl Fn(usize, &exact_plan::SlotsRow) -> bool) {
        let plan = &self.index.plan;
        for (i, s) in plan.slots.iter().enumerate() {
            if s.init.len > 0 && include(i, s) {
                if let Ok(val) = self.eval_in(plan, s.init, &[]) {
                    self.slots[i] = val;
                }
            }
        }
    }

    /// The same key and gate select pending requests for a row and for a visit (LLP 1212 D2).
    fn list_pending_visits(&mut self) -> Result<(), String> {
        let plan = &self.index.plan;
        for (slot, resource, status) in plan.visit_status() {
            let waits = self.pending_resources[resource.0 as usize];
            if status != exact_plan::VisitStatus::Pending || !waits {
                continue;
            }
            let row = plan.resource(resource);
            let Some((list, key)) = plan.resource_each(row) else {
                continue;
            };
            let Value::List(items) = self.eval_in(plan, list, &[])? else {
                continue;
            };
            let key = self.index.steps(key)?;
            let gate = row
                .gate
                .iter()
                .next()
                .map(|g| plan.arg(g).expr)
                .filter(|code| index::opens_alike(plan, *code))
                .map(|code| self.index.steps(code))
                .transpose()?;
            let mut ids = Vec::new();
            let mut extra_derives = HashMap::new();
            for item in items.iter() {
                let mut scope = DevScope {
                    plan,
                    state: self,
                    frames: &[],
                    extra_derives: &mut extra_derives,
                    tracked_reads: None,
                    param: Some(item),
                };
                let mut run = |steps: &[Step]| {
                    self.run_steps(steps, plan, &mut scope)
                        .map_err(|e| format!("{e:?}"))
                };
                if let Some(gate) = &gate {
                    if run(gate) == Ok(Value::Bool(false)) {
                        continue;
                    }
                }
                ids.push(run(&key)?);
            }
            self.slots[slot.0 as usize] = Value::List(ids.into());
        }
        Ok(())
    }

    fn resource(&self, i: usize) -> Option<&Value> {
        let plan = &self.index.plan;
        self.resources
            .get(i)?
            .get_or_init(|| Value::from_bytes(plan.bytes(plan.resources[i].initial)).ok())
            .as_ref()
    }

    fn failure(&self, i: usize) -> Option<&Value> {
        let failure = self.failed_resources.get(i)?.as_ref()?;
        if let Some(reads) = &self.failure_reads {
            reads.pending.borrow_mut().push(i);
        }
        Some(failure)
    }

    pub(super) fn eval_in(
        &self,
        plan: &Plan,
        code: Code,
        frames: &[Rc<DevFrame>],
    ) -> Result<Value, String> {
        if let Some(v) = index::eval_literal(plan, code) {
            return Ok(v);
        }
        self.eval_program(plan, code, frames, None)
    }

    fn run_steps(
        &self,
        steps: &[Step],
        plan: &Plan,
        scope: &mut DevScope<'_>,
    ) -> Result<Value, Trap> {
        let mut vm = self.scratch.borrow_mut().pop().unwrap_or_default();
        let res = vm.run(steps, plan, scope);
        if self.scratch.borrow().len() < 8 {
            self.scratch.borrow_mut().push(vm);
        }
        res
    }

    fn eval_program(
        &self,
        plan: &Plan,
        code: Code,
        frames: &[Rc<DevFrame>],
        tracked_reads: Option<&mut Vec<(Opcode, u64)>>,
    ) -> Result<Value, String> {
        let mut extra_derives = HashMap::new();
        let mut scope = DevScope {
            plan,
            state: self,
            frames,
            extra_derives: &mut extra_derives,
            tracked_reads,
            param: None,
        };
        if scope.tracked_reads.is_none() {
            if let Some(value) = scope.direct(code).or_else(|| scope.lookup(code)) {
                return Ok(value);
            }
        }
        let steps: Rc<[Step]> = if std::ptr::eq(plan, self.index.plan.as_ref()) {
            self.index.steps(code)?
        } else {
            exact_core_eval::lower(&plan.code_at(code))?.into()
        };
        self.run_steps(&steps, plan, &mut scope)
            .map_err(|e| format!("{e:?}"))
    }
}

struct DevScope<'a> {
    param: Option<&'a Value>,
    plan: &'a Plan,
    state: &'a EvalState,
    frames: &'a [Rc<DevFrame>],
    extra_derives: &'a mut HashMap<u32, Rc<[Step]>>,
    tracked_reads: Option<&'a mut Vec<(Opcode, u64)>>,
}

impl DevScope<'_> {
    fn direct(&mut self, code: Code) -> Option<Value> {
        let raw = matches!(code.len, 4 | 6).then(|| self.plan.code_at(code))?;
        let mut ops = exact_plan::bytecode::instructions(&raw);
        let load = ops.next()?.ok()?;
        if ops.next()?.ok()?.op != Opcode::Return || ops.next().is_some() {
            return None;
        }
        let id = load.args[0] as u32;
        match load.op {
            Opcode::LoadItem => self.item(id as u16, 0),
            Opcode::LoadIndex => self.index(id as u16, 0),
            Opcode::LoadBound => self.bound(id as u16, 0),
            Opcode::LoadSlot if (id as usize) < self.plan.slots.len() => self.slot(SlotsId(id), 0),
            Opcode::LoadDerive => exact_core_eval::op::direct_derive(self.plan, self, id, 0),
            _ => return None,
        }
        .ok()
    }

    fn lookup(&mut self, code: Code) -> Option<Value> {
        let index = &self.state.index;
        if index.lookups.is_empty() || !std::ptr::eq(self.plan, index.plan.as_ref()) {
            return None;
        }
        let query = index.lookups.get(&(code.offset, code.len))?;
        if frame_prop(self.frames, query.list_derive_id).is_some_and(|(_, v)| v.is_some()) {
            return None;
        }
        let key = self
            .state
            .run_steps(&query.key_steps, self.plan, self)
            .ok()?;
        let list = self.derive(query.list_derive_id, 0).ok()?;
        index.lookup(query, &list, key.as_str()?)
    }

    fn frame_at(&self, depth: u16, pc: usize) -> Result<&FrameKind, Trap> {
        row_or_bound_frame_at(self.frames, depth).ok_or(Trap::BadScope { pc, depth })
    }
}

impl Scope for DevScope<'_> {
    fn param(&self, index: u16, pc: usize) -> Result<Value, Trap> {
        self.param
            .filter(|_| index == 0)
            .cloned()
            .ok_or(Trap::BadParam { pc, index })
    }

    fn component_prop(
        &mut self,
        _plan: &Plan,
        derive: u32,
        _pc: usize,
        _depth: usize,
    ) -> Result<Option<Value>, Trap> {
        Ok(match frame_prop(self.frames, derive) {
            Some((_, value)) => value.cloned(),
            None => self.owned_lookup(derive),
        })
    }

    fn indexes_derives(&self) -> bool {
        !self.state.index.lookups.is_empty()
    }

    fn routes(&self) -> Option<&Routes> {
        self.state.routes.as_deref()
    }

    fn clock(&mut self) -> Option<f64> {
        Some(self.state.now_ms)
    }

    fn slot(&mut self, slot: SlotsId, pc: usize) -> Result<Value, Trap> {
        if let Some(reads) = &mut self.tracked_reads {
            reads.push((Opcode::LoadSlot, u64::from(slot.0)));
        }
        frame_slot_val(self.frames, slot.0)
            .or_else(|| self.state.slots.get(slot.0 as usize))
            .cloned()
            .ok_or(Trap::Malformed { pc })
    }

    fn derive(&mut self, index: u32, pc: usize) -> Result<Value, Trap> {
        if let Some(reads) = &mut self.tracked_reads {
            reads.push((Opcode::LoadDerive, u64::from(index)));
        }
        if let Some((_, Some(v))) = frame_prop(self.frames, index) {
            return Ok(v.clone());
        }
        let idx = index as usize;
        let d_row = self.plan.derives.get(idx).ok_or(Trap::Malformed { pc })?;
        let same_plan = std::ptr::eq(self.plan, self.state.index.plan.as_ref());
        let cache = if same_plan && self.state.index.is_const_derive.get(idx) == Some(&true) {
            Some(&self.state.index.const_derives)
        } else if same_plan && d_row.owner.is_none() {
            // A covered view can cache a derive before its visible reader.
            if let Some(reads) = &self.state.failure_reads {
                let scope = reads.scope.get();
                if reads.derive_scopes[idx].replace(scope) != scope {
                    self.state.cached_derives.borrow_mut()[idx] = None;
                }
            }
            Some(&self.state.cached_derives)
        } else {
            None
        };
        if let Some(Some(v)) = cache.and_then(|c| c.borrow().get(idx).cloned()) {
            return Ok(v);
        }
        // Track the derive as a single dependency of the caller.
        let mut inner = DevScope {
            tracked_reads: None,
            extra_derives: self.extra_derives,
            ..*self
        };
        let value = if let Some(found) = inner.lookup(d_row.body) {
            found
        } else {
            let steps = if let Some(s) = same_plan
                .then(|| self.state.index.derive_steps(idx))
                .flatten()
            {
                s
            } else if let Some(s) = inner.extra_derives.get(&index) {
                s.clone()
            } else {
                let s: Rc<[Step]> = exact_core_eval::lower(&self.plan.code_at(d_row.body))
                    .map_err(|_| Trap::Malformed { pc })?
                    .into();
                inner.extra_derives.insert(index, s.clone());
                s
            };
            self.state.run_steps(&steps, self.plan, &mut inner)?
        };
        if let Some(c) = cache {
            if let Some(slot) = c.borrow_mut().get_mut(idx) {
                *slot = Some(value.clone());
            }
        }
        Ok(value)
    }

    fn resource(&mut self, index: u32, part: ResourcePart, _pc: usize) -> Result<Value, Trap> {
        if let Some(reads) = &mut self.tracked_reads {
            reads.push((part.opcode(), u64::from(index)));
        }
        let i = index as usize;
        let flag = |v: &[bool]| Ok(Value::Bool(v.get(i).copied().unwrap_or(false)));
        match part {
            ResourcePart::Value => Ok(self.state.resource(i).cloned().unwrap_or(Value::Unit)),
            ResourcePart::Current => flag(&self.state.current_resources),
            ResourcePart::Pending => flag(&self.state.pending_resources),
            ResourcePart::Failed => Ok(Value::Bool(self.state.failure(i).is_some())),
            _ => {
                let cell = part as usize - ResourcePart::HasMore as usize;
                let default = matches!(part, ResourcePart::FailureMore)
                    .then_some(Value::NONE)
                    .unwrap_or(Value::Bool(false));
                Ok(self.state.tail.get(&i).map_or(default, |f| f[cell].clone()))
            }
        }
    }

    fn resource_failure(&mut self, index: usize, _pc: usize) -> Result<Value, Trap> {
        Ok(self.state.failure(index).cloned().unwrap_or(Value::NONE))
    }

    fn mutation(&mut self, index: usize, failed: bool, _pc: usize) -> Result<Value, Trap> {
        if !failed {
            let pending = self.state.pending_mutations.get(index);
            return Ok(pending.cloned().unwrap_or(Value::Bool(false)));
        }
        let failure = self.state.mutation_failures.get(index);
        Ok(Value::Bool(
            failure.is_some_and(|v| !matches!(v, Value::Option(None))),
        ))
    }

    fn mutation_failure(&mut self, index: usize, _pc: usize) -> Result<Value, Trap> {
        Ok(self
            .state
            .mutation_failures
            .get(index)
            .cloned()
            .unwrap_or(Value::NONE))
    }

    fn executable(&self, id: u32) -> Option<Rc<[Step]>> {
        let index = &self.state.index;
        if let Some((code, _)) = frame_prop(self.frames, id) {
            return index.steps(code).ok();
        }
        if std::ptr::eq(self.plan, index.plan.as_ref()) {
            return match id & exact_core_eval::FUNCTION {
                0 => index.derive_steps(id as usize),
                _ => index
                    .steps(exact_core_eval::executable_code(self.plan, id)?)
                    .ok(),
            };
        }
        // A selection program can extend the mounted plan's bytecode pool.
        let body = exact_core_eval::executable_code(self.plan, id)?;
        exact_core_eval::lower(&self.plan.code_at(body))
            .ok()
            .map(Into::into)
    }

    fn cut(&self, region: Option<u32>) -> Option<u16> {
        let mut depth = 0u16;
        for f in self.frames.iter().rev() {
            if region.is_some() && region == f.region() {
                return Some(depth);
            }
            if !matches!(
                f.kind,
                FrameKind::ComponentUse { .. } | FrameKind::Fill { .. }
            ) {
                depth = depth.checked_add(1)?;
            }
        }
        region.is_none().then_some(depth)
    }

    fn item(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
        match self.frame_at(depth, pc)? {
            FrameKind::Row { item, .. } => Ok(item.clone()),
            _ => Err(Trap::BadScope { pc, depth }),
        }
    }

    fn index(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
        match self.frame_at(depth, pc)? {
            FrameKind::Row { index, .. } => Ok(Value::Number(*index as f64)),
            _ => Err(Trap::BadScope { pc, depth }),
        }
    }

    fn bound(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
        match self.frame_at(depth, pc)? {
            FrameKind::Bound { value, .. } => Ok(value.clone()),
            _ => Err(Trap::BadScope { pc, depth }),
        }
    }
}

/// Snapshot node id (matches the wire view id within [`DevStyleSnapshot`]).
pub type SsrViewId = ViewId;

/// Borrowed read-only node handle inside a [`DevStyleSnapshot`].
pub type SsrNode<'a> = StyleNodeRef<'a>;

enum NodeMapping {
    Identity(u32),
    Mapped(HashMap<Node, ViewId>, Vec<Option<Node>>),
}

impl NodeMapping {
    fn to_view(&self, node: Node) -> Option<ViewId> {
        match self {
            Self::Identity(max) => (1..=*max).contains(&node).then_some(node),
            Self::Mapped(c2k, _) => c2k.get(&node).copied(),
        }
    }

    fn to_core(&self, view: ViewId) -> Option<Node> {
        match self {
            Self::Identity(max) => (1..=*max).contains(&view).then_some(view),
            Self::Mapped(_, k2c) => k2c.get(view.checked_sub(1)? as usize).copied().flatten(),
        }
    }
}

/// Read-only development & SSR inspection snapshot over a live [`CoreEngine`] session or static [`Plan`].
pub struct DevStyleSnapshot {
    plan: Arc<Plan>,
    tree: StyleTree,
    mapping: NodeMapping,
    /// Dense table indexed by `(view - 1) as usize`.
    sites: Vec<(NodesId, SharedFrames)>,
    tokens: HashMap<(ViewId, StyleId), SharedToken>,
    /// Safe-area padding in layout units by mounted view, separate from waiver bits.
    pub safe_padding: HashMap<ViewId, [u16; 4]>,
    /// Signed adjustments in layout units. The ordinary style byte carries the waiver.
    pub additional: HashMap<ViewId, [i16; 4]>,
    /// Sparse non-zero mode tuples (`view_tuple_at` defaults to 0).
    tuples: HashMap<ViewId, u32>,
    collections: HashMap<ViewId, SsrCollection>,
    active_regions: BTreeSet<(RegionsId, usize, Option<ComponentUsesId>)>,
    viewport_dark: bool,
    journal: Vec<String>,
    eval: EvalState,
}

fn frames_to_occurrences(
    frames: &[Rc<DevFrame>],
) -> impl DoubleEndedIterator<Item = SsrOccurrence<'_>> {
    frames.iter().filter_map(|frame| match &frame.kind {
        FrameKind::Row {
            region,
            key_value,
            ordinal,
            ..
        } => Some(SsrOccurrence::Row(RegionsId(*region), key_value, *ordinal)),
        FrameKind::ComponentUse { id, .. } => Some(SsrOccurrence::Component(*id)),
        FrameKind::Fill { slot, shown } => Some(SsrOccurrence::Fill(
            *slot,
            frames_to_occurrences(shown).collect(),
        )),
        _ => None,
    })
}

/// The key of each row around a node, outer to inner. A fill is also in the rows around its slot.
fn frames_to_row_keys(frames: &[Rc<DevFrame>], keys: &mut Vec<String>) {
    for frame in frames {
        match &frame.kind {
            FrameKind::Row { key, .. } => keys.push(key.clone()),
            FrameKind::Fill { shown, .. } => frames_to_row_keys(shown, keys),
            _ => {}
        }
    }
}

fn frames_to_steps(frames: &[Rc<DevFrame>]) -> Vec<SsrInstanceStep> {
    frames
        .iter()
        .filter_map(|f| match &f.kind {
            FrameKind::When { region, arm } | FrameKind::Bound { region, arm, .. } => {
                Some(SsrInstanceStep::Arm {
                    region: RegionsId(*region),
                    arm: Some(*arm),
                })
            }
            FrameKind::Row {
                region, key_value, ..
            } => Some(SsrInstanceStep::Row {
                region: RegionsId(*region),
                key: key_value.clone(),
            }),
            FrameKind::ComponentUse { .. } | FrameKind::Fill { .. } => None,
        })
        .collect()
}

impl DevStyleSnapshot {
    /// Committed session entries followed by traps from evaluating snapshot bindings.
    pub fn journal(&self) -> impl Iterator<Item = &str> {
        self.journal.iter().map(String::as_str)
    }

    /// Root slot value by authored name.
    pub fn slot(&self, name: &str) -> Option<&Value> {
        let idx = self
            .plan
            .slots
            .iter()
            .position(|s| s.owner.is_none() && self.plan.str(s.name) == name)?;
        self.eval.slots.get(idx)
    }

    /// Root derive value by authored name.
    pub fn derive(&self, name: &str) -> Option<Value> {
        let idx = self
            .plan
            .derives
            .iter()
            .position(|d| d.owner.is_none() && self.plan.str(d.name) == name)?;
        if let Some(Some(v)) = self.eval.cached_derives.borrow().get(idx) {
            return Some(v.clone());
        }
        let body = self.plan.derives[idx].body;
        self.eval.eval_in(&self.plan, body, &[]).ok()
    }

    fn resource_idx(&self, name: &str) -> Option<usize> {
        self.plan
            .resources
            .iter()
            .position(|r| self.plan.str(r.name) == name)
    }

    /// Resource value by authored name.
    pub fn resource(&self, name: &str) -> Option<&Value> {
        self.eval.resource(self.resource_idx(name)?)
    }

    /// Whether a named resource currently holds a placeholder rather than a settled answer.
    pub fn resource_is_placeholder(&self, name: &str) -> bool {
        self.resource_idx(name)
            .and_then(|idx| self.eval.resource_is_placeholder.get(idx).copied())
            .unwrap_or(false)
    }

    fn route(&self) -> Option<(&Routes, exact_route::Router)> {
        let routes = self.eval.routes.as_deref()?;
        let value = self.eval.slots.get(self.plan.router?.0 as usize)?;
        Some((routes, routes.router(value)?))
    }

    /// The positional `Entry` value from this snapshot's router top.
    pub fn route_top_value(&self) -> Option<Value> {
        let (routes, router) = self.route()?;
        Some(routes.entry_value(exact_route::top(&router)?))
    }

    /// Whether `location` matches a declared non-notfound route pattern.
    pub fn route_matches(&self, location: &str) -> bool {
        self.eval
            .routes
            .as_deref()
            .is_some_and(|r| r.table.matches_pattern(location).is_some())
    }

    /// Canonical location of a retained visit by id (without fragment).
    pub fn visit_location(&self, id: u64) -> Option<String> {
        let (_, router) = self.route()?;
        router
            .tabs
            .iter()
            .flat_map(|tab| &tab.stack)
            .find(|entry| entry.id == id)
            .map(|entry| entry.url.clone())
    }

    /// Location of the visit beneath visit `id` on the stack that holds it.
    pub fn location_beneath(&self, id: u64) -> Option<String> {
        let (_, router) = self.route()?;
        router.tabs.iter().find_map(|tab| {
            let at = tab.stack.iter().position(|e| e.id == id)?;
            at.checked_sub(1).map(|below| tab.stack[below].url.clone())
        })
    }

    /// Evaluate `code` at the root of this snapshot.
    pub fn eval_root(&self, code: Code) -> Result<Value, String> {
        self.eval.eval_in(&self.plan, code, &[])
    }

    /// Evaluate `code` at the root and return both its value and tracked reads.
    pub fn eval_root_tracking(&self, code: Code) -> Result<SsrEvalOutcome, String> {
        let mut reads = Vec::new();
        let value = self
            .eval
            .eval_program(&self.plan, code, &[], Some(&mut reads))?;
        Ok(SsrEvalOutcome { value, reads })
    }

    /// Evaluate `program.code(code)` in `node`'s committed lexical frame using `exact-core-eval`.
    pub fn eval_at(&self, node: Node, program: &Plan, code: Code) -> Result<Value, String> {
        let view = self
            .mapping
            .to_view(node)
            .ok_or_else(|| format!("no node {node} is mounted"))?;
        self.eval
            .eval_in(program, code, self.site_entry(view).map_or(&[], |(_, f)| f))
    }

    /// Evaluate code in the view's committed lexical frame.
    pub fn eval_at_view(&self, view: ViewId, code: Code) -> Result<Value, String> {
        self.eval.eval_in(
            &self.plan,
            code,
            self.site_entry(view).map_or(&[], |(_, f)| f),
        )
    }

    /// First mounted node with the given test ID.
    pub fn find_by_test_id(&self, test_id: &str) -> Option<Node> {
        self.tree
            .find_by_test_id(test_id)
            .into_iter()
            .find_map(|id| self.mapping.to_core(id))
    }

    /// Events handled at the view's declaration.
    pub fn handlers_of_view(&self, view: ViewId) -> Vec<exact_plan::EventKind> {
        self.site_entry(view).map_or_else(Vec::new, |(site, _)| {
            self.plan
                .node(*site)
                .handlers
                .iter()
                .map(|h| self.plan.handler(h).event)
                .collect()
        })
    }
}

fn decode_tuple_modes(plan: &Plan, mut tuple: u32) -> Vec<(String, String)> {
    let mut out: Vec<_> = plan
        .axes
        .iter()
        .rev()
        .map(|axis| {
            let raw = plan.str(axis.values);
            let count = (raw.bytes().filter(|&b| b == b'|').count() as u32) + 1;
            let idx = (tuple % count) as usize;
            tuple /= count;
            (
                plan.str(axis.name).to_owned(),
                raw.split('|').nth(idx).unwrap_or_default().to_owned(),
            )
        })
        .collect();
    out.reverse();
    out
}

fn build_snapshot(
    plan: Arc<Plan>,
    index: &PlanIndex,
    eval: EvalState,
    owned: Option<exact_core_plan::OwnedState<'_>>,
    journal: &[String],
    root_font: Option<f32>,
    auto_padding: f32,
    row_ordinals: bool,
) -> Result<DevStyleSnapshot, String> {
    let mut builder = Builder::new(&plan, index, &eval, owned);
    builder.auto_padding = auto_padding;
    builder.row_ordinals = row_ordinals;
    builder.journal.extend_from_slice(journal);
    builder.build_roots();
    let mut tree = StyleTree::new();
    if let Some(pt) = root_font {
        tree.set_root_font_size(pt)?;
    }
    if !builder.ops.is_empty() {
        tree.apply(&builder.ops)
            .map_err(|e| format!("style snapshot apply failed: {e}"))?;
    }
    let Builder {
        sites,
        tokens,
        safe_padding,
        additional,
        tuples,
        collections,
        active_regions,
        journal,
        ..
    } = builder;
    let max_view = sites.len() as u32;
    Ok(DevStyleSnapshot {
        plan,
        tree,
        mapping: NodeMapping::Identity(max_view),
        sites,
        tokens,
        safe_padding,
        additional,
        tuples,
        collections,
        active_regions,
        viewport_dark: false,
        journal,
        eval,
    })
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    fn project_session(
        &self,
        index: Rc<PlanIndex>,
        request: Option<&BTreeSet<String>>,
    ) -> Result<DevStyleSnapshot, String> {
        let session = self
            .session
            .as_ref()
            .ok_or("open a URL before reading development facts")?;
        let authored_arc = Arc::clone(&index.plan);
        let authored: &Plan = &authored_arc;

        let routes = authored
            .router
            .is_some()
            .then(|| Routes::for_window(authored, self.window.rooted).map(Rc::new))
            .transpose()?;
        let mut eval = EvalState::new(&index, routes, session.now());
        eval.mode = session.mode();
        for (i, slot) in eval.slots.iter_mut().enumerate() {
            *slot = session.slot(SlotsId(i as u32)).cloned().unwrap_or_default();
        }
        for i in 0..authored.resources.len() {
            let Some((pending, placeholder, current, value, failure)) =
                session.resource_snapshot_at(i)
            else {
                eval.load_static_resources(false);
                break;
            };
            eval.resources[i] = value.map(|v| OnceCell::from(Some(v))).unwrap_or_default();
            eval.resource_is_placeholder[i] = placeholder;
            eval.pending_resources[i] = pending;
            eval.current_resources[i] = current;
            eval.failed_resources[i] = failure.map(|message| match session.resource_failure(i) {
                // A plan without a failure reader keeps only the message.
                Value::Option(None) => {
                    WorkFailure::option(Some(&WorkFailure::new("error", &message, "")))
                }
                record => record,
            });
        }
        for (i, m) in authored.mutations.iter().enumerate() {
            if let Some((pending, failure)) = session.mutation_snapshot(authored.str(m.name)) {
                eval.pending_mutations[i] = pending;
                eval.mutation_failures[i] = failure;
            }
        }
        for row in &authored.resource_pages {
            let name = authored.str(authored.resource(row.resource).name);
            if let Some(t) = session.resource_tail(name) {
                eval.tail.insert(row.resource.0 as usize, t);
            }
        }
        // Give owned (scoped/arm) slots their plan initializers. The builder reads those of a
        // mounted instance from its frame.
        eval.init_slots(|_, s| s.owner.is_some());

        if let Some(unanswered) = request {
            let sending = eval.pending_mutations.iter().any(|pending| match pending {
                Value::List(keys) => !keys.is_empty(),
                flag => *flag == Value::Bool(true),
            });
            let waits = authored.resources.iter().enumerate().any(|(i, row)| {
                eval.pending_resources[i] && !unanswered.contains(authored.str(row.name))
            });
            if sending || waits {
                return Err("The request still has pending work".into());
            }
            eval.unread_host_facts();
            if eval.failed_resources.iter().any(Option::is_some) {
                eval.cached_derives.get_mut().fill(None);
                eval.failure_reads = Some(Box::new(FailureReads {
                    derive_scopes: vec![Cell::new(0); authored.derives.len()],
                    ..FailureReads::default()
                }));
            }
        }
        build_snapshot(
            authored_arc,
            &index,
            eval,
            session.owned_state(),
            session.journal(),
            Some(session.core().body_font().points()),
            self.admitted
                .links()
                .style_column
                .map_or(0., exact_core_plan::vocab::safe_area_padding),
            // The markup of a request names a row by its key and ordinal.
            request.is_some(),
        )
    }

    /// Build a runner-free [`DevStyleSnapshot`] synced to this engine's committed state.
    pub fn style_snapshot(&self) -> Result<DevStyleSnapshot, String> {
        let index = Rc::new(PlanIndex::new(Arc::clone(&self.plan)));
        let mut snap = self.project_session(index, None)?;
        let session = self.session.as_ref().unwrap();

        let view_count = snap.sites.len();

        let empty_keys: Rc<[String]> = Rc::from([]);
        let to_rc = |v: Vec<String>| {
            (!v.is_empty())
                .then(|| Rc::from(v))
                .unwrap_or_else(|| Rc::clone(&empty_keys))
        };
        // `(cursor, first, overflow)`: zero heap allocs for unique `(site, keys)` entries.
        let mut snap_entries: HashMap<(u32, Rc<[String]>), (usize, ViewId, Vec<ViewId>)> =
            HashMap::with_capacity(view_count);
        let mut last_frames: Option<(usize, Rc<[String]>)> = None;
        for (idx, (site, frames)) in snap.sites.iter().enumerate() {
            let view = (idx + 1) as ViewId;
            let ptr = Rc::as_ptr(frames) as *const () as usize;
            let keys = if frames.is_empty() {
                Rc::clone(&empty_keys)
            } else if let Some((_, k)) = last_frames.as_ref().filter(|(p, _)| *p == ptr) {
                Rc::clone(k)
            } else {
                let mut keys = Vec::new();
                frames_to_row_keys(frames, &mut keys);
                let rc = to_rc(keys);
                last_frames = Some((ptr, Rc::clone(&rc)));
                rc
            };
            snap_entries
                .entry((site.0, keys))
                .and_modify(|(_, _, rest)| rest.push(view))
                .or_insert((0, view, Vec::new()));
        }

        let (core, reader) = (session.core(), session.reader());
        let mut core_to_kernel = HashMap::with_capacity(view_count);
        let mut kernel_to_core = vec![None; view_count];
        let mut live_overrides = Vec::new();
        let mut last_addr_buf = String::new();
        let mut last_addr_keys: Option<Rc<[String]>> = None;
        for slot_id in self.mounted_slots(&reader) {
            let pair = self
                .view
                .sites
                .site(core, slot_id)
                .filter(|(_, s)| s.declaration != exact_core_plan::lists::VIEW)
                .and_then(|(_, s)| {
                    let c = self
                        .view
                        .numbers
                        .held(slot_id)
                        .or_else(|| reader.number(slot_id))?;
                    Some((s.declaration, c))
                });
            if let Some((decl, c)) = pair {
                let keys = with_row_address(core, slot_id, |addr| {
                    if let Some(k) = last_addr_keys.as_ref().filter(|_| last_addr_buf == addr) {
                        return Rc::clone(k);
                    }
                    let rc = to_rc(parse_core_row_keys(addr).unwrap_or_default());
                    last_addr_buf.clear();
                    last_addr_buf.push_str(addr);
                    last_addr_keys = Some(Rc::clone(&rc));
                    rc
                })
                .unwrap_or_else(|| Rc::clone(&empty_keys));
                let popped = snap_entries
                    .get_mut(&(decl, keys))
                    .and_then(|(cur, first, rest)| {
                        let out = if *cur == 0 {
                            *first
                        } else {
                            *rest.get(*cur - 1)?
                        };
                        *cur += 1;
                        Some(out)
                    });
                if let Some(r) = popped {
                    core_to_kernel.insert(c, r);
                    if let Some(slot) = kernel_to_core.get_mut(r.wrapping_sub(1) as usize) {
                        *slot = Some(c);
                    }
                    if let Some(row) = reader.get(slot_id) {
                        use exact_core::scene_delta::{columns::Value as Column, StringProperty};
                        use exact_kernel_style::{PropId, PropValue};
                        let props = snap.tree.node(r).unwrap().props;
                        let mut set = |prop, value: Option<PropValue>| {
                            if props.get(prop) != value.as_ref() {
                                live_overrides.push(match value {
                                    Some(value) => Op::SetProp { id: r, prop, value },
                                    None => Op::ClearProp { id: r, prop },
                                });
                            }
                        };
                        if let Some(v) = row.properties.string(StringProperty::Value) {
                            v.with_str(|t| set(PropId::Value, Some(t.into())));
                        }
                        if props.contains(PropId::Start) || props.contains(PropId::End) {
                            let cols = row.properties.carried();
                            for prop in [PropId::Start, PropId::End, PropId::Max] {
                                let val = match cols.as_ref().and_then(|c| c.get(prop as u16)) {
                                    Some(Column::Float(b)) => Some(f64::from_bits(*b).into()),
                                    Some(Column::Str(t)) => Some(t.with_str(|s| s.into())),
                                    _ => None,
                                };
                                set(prop, val);
                            }
                        }
                        if let Some(res) = session.text_reservation(slot_id) {
                            set(PropId::TextReservation, Some(res.into()));
                        }
                        row.text.with_str(|text| {
                            if !text.is_empty() && props.str(PropId::Text) != Some(text) {
                                set(PropId::Text, Some(text.into()));
                            }
                        });
                    }
                }
            }
        }
        if !live_overrides.is_empty() {
            snap.tree.apply(&live_overrides)?;
        }
        snap.mapping = NodeMapping::Mapped(core_to_kernel, kernel_to_core);
        Ok(snap)
    }
}

/// A request needs the root graph for settlement and the authored view for HTML.
/// Both share the validated plan. Only the HTML projection instantiates the view.
pub struct RequestPlan {
    graph: Admitted<true, { u32::MAX }>,
    view: Arc<IndexTables>,
}

impl RequestPlan {
    /// The publisher must validate the view before handing it to the request engine.
    pub fn new(
        view: Arc<IndexTables>,
        column: exact_core_plan::StyleColumn,
    ) -> Result<Self, String> {
        let mut links = exact_core_link::development(&view.plan, column, false);
        links.data = Some(&const { helpers::DOCUMENT_SOURCES });
        routing::link::<true>(&mut links);
        Ok(Self {
            graph: Admitted::document_graph(&view.plan, links)?,
            view,
        })
    }

    /// The validated plan shared by requests before they start an engine.
    pub fn plan(&self) -> &Plan {
        &self.view.plan
    }

    pub fn engine(&self, host: HostInputs) -> Result<CoreEngine, String> {
        let mut engine = CoreEngine::with_admission(|| Ok(self.graph.clone()), 1, host)?;
        engine.document = Some(Box::default());
        Ok(engine)
    }

    /// An unhandled upstream failure yields no document. The caller names the resources whose
    /// replies it did not deliver. Any other pending work is refused.
    pub fn project(
        &self,
        engine: &CoreEngine,
        unanswered: &BTreeSet<String>,
    ) -> Result<Option<DevStyleSnapshot>, String> {
        self.project_with_failure(engine, unanswered, |_| {})
    }

    /// Report the first unhandled resource in declaration order when there is no document.
    pub fn project_with_failure(
        &self,
        engine: &CoreEngine,
        unanswered: &BTreeSet<String>,
        unhandled_resource: impl FnOnce(&str),
    ) -> Result<Option<DevStyleSnapshot>, String> {
        if !std::ptr::eq(self.graph.plan(), engine.plan()) {
            return Err("Project the engine opened for this request plan".into());
        }
        let index = Rc::new(PlanIndex::sharing(self.view.clone()));
        let mut snapshot = engine.project_session(index, Some(unanswered))?;
        if let Some(reads) = snapshot.eval.failure_reads.take() {
            let mut unhandled: BTreeSet<_> = snapshot
                .eval
                .failed_resources
                .iter()
                .enumerate()
                .filter_map(|(i, failure)| failure.as_ref().map(|_| i))
                .collect();
            for (view, resource) in reads.readers.into_inner() {
                if unhandled.contains(&resource) && !snapshot.inactive(view) {
                    unhandled.remove(&resource);
                }
            }
            if let Some(&index) = unhandled.first() {
                let plan = engine.plan();
                unhandled_resource(plan.str(plan.resources[index].name));
                return Ok(None);
            }
        }
        Ok(Some(snapshot))
    }
}

/// Project a static [`Plan`] at `url` (reusing a cached [`Routes`] when supplied) with optional
/// root slot overrides into a [`DevStyleSnapshot`] without booting `CoreEngine`.
pub fn project_static_snapshot_at(
    plan: &Plan,
    url: &str,
    cached_routes: Option<Rc<Routes>>,
    slot_overrides: &[(&str, Value)],
) -> Result<DevStyleSnapshot, String> {
    let index = Rc::new(PlanIndex::new(Arc::new(plan.clone())));
    project_static_snapshot_indexed(&index, url, cached_routes, slot_overrides)
}

/// Project a static [`Plan`] at `url` reusing a shared [`PlanIndex`] across route boots
/// (zero repeated plan clones, zero O(N^2) child scans, shared step/lookup cache) (`LLP 1243.001` D3).
pub fn project_static_snapshot_indexed(
    index: &Rc<PlanIndex>,
    url: &str,
    cached_routes: Option<Rc<Routes>>,
    slot_overrides: &[(&str, Value)],
) -> Result<DevStyleSnapshot, String> {
    project_document(index, url, cached_routes, slot_overrides, false)
}

/// Request row ordinals for documents that compare published and opening occurrences.
pub fn project_document(
    index: &Rc<PlanIndex>,
    url: &str,
    cached_routes: Option<Rc<Routes>>,
    slot_overrides: &[(&str, Value)],
    row_ordinals: bool,
) -> Result<DevStyleSnapshot, String> {
    let plan = &index.plan;
    let routes = cached_routes
        .map(Ok)
        .or_else(|| plan.router.map(|_| Routes::new(plan).map(Rc::new)))
        .transpose()?;
    let mut eval = EvalState::new(index, routes, 0.0);
    if !plan.resources.is_empty() {
        eval.load_static_resources(true);
    }
    if let (Some(router_slot), Some(r)) = (plan.router, eval.routes.as_deref()) {
        let initial = r.launch(url).or_else(|_| r.launch("/"))?;
        eval.slots[router_slot.0 as usize] = initial;
    }
    let viewport_gate = |row: &exact_plan::ResourcesRow| {
        row.gate
            .iter()
            .next()
            .filter(|_| plan.str(row.source) == exact_plan_analysis::viewport::SOURCE)
    };
    let settle = plan.resources.iter().any(|r| r.gate.len != 0);
    let overrides =
        |s: &exact_plan::SlotsRow, name: &str| s.owner.is_none() && plan.str(s.name) == name;
    eval.init_slots(|i, row| Some(SlotsId(i as u32)) != plan.router && !(settle && row.late));
    for &(name, ref val) in slot_overrides {
        for (i, s) in plan.slots.iter().enumerate() {
            if overrides(s, name) {
                eval.slots[i] = val.clone();
            }
        }
    }
    if plan.resources.iter().any(|r| viewport_gate(r).is_some()) {
        // As at mount, gates see the opening slots and earlier answers.
        for i in resource_evaluation_order(plan)? {
            let row = &plan.resources[i];
            let Some(gate) = viewport_gate(row) else {
                continue;
            };
            if eval.eval_in(plan, plan.arg(gate).expr, &[])? != Value::Bool(true) {
                eval.resources[i] = OnceCell::from(exact_plan_analysis::type_zero(plan, row.ty));
                eval.resource_is_placeholder[i] = true;
                eval.current_resources[i] = false;
            }
        }
    }
    if settle {
        // The overrides and the closed viewports can outdate a derive.
        eval.cached_derives.get_mut().fill(None);
        for (i, row) in plan.resources.iter().enumerate() {
            // A gate that opening state holds closed asks for nothing. The app settles the others,
            // and the web restores the flags of the platform's own answers.
            let gate = row.gate.iter().next().map(|gate| plan.arg(gate).expr);
            let closed = !exact_plan::runner_owned_source(plan.str(row.source))
                && gate.is_some_and(|gate| {
                    index::opens_alike(plan, gate)
                        && eval.eval_in(plan, gate, &[]) == Ok(Value::Bool(false))
                });
            eval.pending_resources[i] &= !closed;
        }
        // Late slots see settled rows.
        eval.cached_derives.get_mut().fill(None);
        eval.init_slots(|_, row| {
            row.late && !slot_overrides.iter().any(|(name, _)| overrides(row, name))
        });
    }
    eval.list_pending_visits()?;
    build_snapshot(
        Arc::clone(plan),
        index,
        eval,
        None,
        &[],
        None,
        0.,
        row_ordinals,
    )
}

/// Project a static [`Plan`] (at its initial state, or with explicit root slot overrides) into a
/// [`DevStyleSnapshot`] without booting `CoreEngine`.
pub fn project_static_snapshot(
    plan: &Plan,
    slot_overrides: &[(&str, Value)],
) -> Result<DevStyleSnapshot, String> {
    project_static_snapshot_at(plan, "/", None, slot_overrides)
}
