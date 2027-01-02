//! A request uses its mount's committed slots overlaid with this turn's edits.
//! A new mount has no rendered arm yet. Its inputs use the same initializers
//! and enclosing entry as the arm, in declaration order.
use super::*;
use exact_core_eval::routes::visit_id;
use exact_plan::VisitInputsRow;

#[derive(Clone, Copy)]
pub(crate) struct Edits<'a> {
    pub(super) state: &'a State,
    pub writes: &'a LocalWrites<Value>,
    pub only: Option<&'a Context<Value>>,
    /// The places of the lists whose keys this turn put in order. A visit that opens in this
    /// turn has no mounted states yet.
    #[cfg(exact_list_selection)]
    pub opened: &'a [Context<Value>],
}

pub(crate) type Reader = for<'a> fn(
    &'a Plan,
    &'a [VisitInputsRow],
    &'a mut dyn Scope,
    Option<Edits<'a>>,
    &'a Bodies,
    crate::RunLink,
) -> Box<dyn Scope + 'a>;

#[cfg(exact_visit_status)]
pub(super) type StatusSlot = (SlotsId, exact_plan::ResourcesId, exact_plan::VisitStatus);

#[cfg(exact_visit_status)]
impl State {
    /// Whether an action stores in `slot` the visit that asks for `resource` again.
    pub(super) fn asks_for_visit(&self, slot: SlotsId, resource: usize) -> bool {
        let asks = (
            slot,
            exact_plan::ResourcesId(resource as u32),
            exact_plan::VisitStatus::Asks,
        );
        self.visit_status.contains(&asks)
    }

    /// The slots that tell the status of each visit's request, as `question` leaves them.
    pub(super) fn visit_status(
        &self,
        resource: usize,
        question: &exact_core_data::Question,
    ) -> Vec<(SlotsId, Value)> {
        let Some(data) = &self.data else {
            return Vec::new();
        };
        let rows = data.resources();
        (self.visit_status.iter())
            .filter(|(_, of, _)| of.0 as usize == resource)
            .filter_map(|&(slot, _, status)| {
                Some((slot, rows.visit_status(resource, question, status)?))
            })
            .collect()
    }
}

pub(crate) fn frame<'a>(
    plan: &'a Plan,
    inputs: &'a [VisitInputsRow],
    root: &'a mut dyn Scope,
    edits: Option<Edits<'a>>,
    bodies: &'a Bodies,
    run: crate::RunLink,
) -> Box<dyn Scope + 'a> {
    if let Some(edit) = edits {
        watch_outlet(plan, inputs[0].slot, edit.state, root);
    }
    // A field edit already carries its visit. Avoid scanning the mounted
    // scene on each keystroke.
    #[cfg(exact_list_selection)]
    let opened = (edits.iter().flat_map(|e| e.opened)).cloned();
    #[cfg(not(exact_list_selection))]
    let opened = core::iter::empty();
    let mut mounted = edits
        .filter(|e| e.only.is_none())
        .and_then(|e| e.state.region.as_ref())
        .into_iter()
        .flat_map(|r| r.live.owners(inputs[0].slot.0))
        .chain(opened);
    let owners = if plan.keyed_input_region(plan.slot(inputs[0].slot)).is_some() {
        Owners::Call(mounted.next())
    } else {
        Owners::Visits(
            mounted
                .filter_map(|c| Some((visit_id(entry_around(plan, inputs, &c)?)?, c)))
                .collect(),
        )
    };
    Box::new(Frame {
        plan,
        inputs,
        root,
        owners,
        edits,
        bodies,
        run,
        entry: Value::Unit,
        values: BTreeMap::new(),
    })
}

// Hiding an outlet drops the mounted drafts. Watch the conditions outside
// the visit walk so showing it again asks with the fresh initializers.
// Do not evaluate a hidden branch or make visibility a request gate.
fn watch_outlet(plan: &Plan, slot: SlotsId, state: &State, root: &mut dyn Scope) {
    let Some(reads) = root.reads() else { return };
    let parent = |arm| plan.region(plan.arm(arm).region).arm;
    let mut outer = plan.slot(slot).owner.and_then(parent).and_then(parent);
    while let Some(arm) = outer {
        let region = plan.region(plan.arm(arm).region);
        outer = region.arm;
        if region.kind == exact_plan::RegionKind::Each {
            continue;
        }
        for step in crate::code::Scan::instructions(&plan.code_at(region.subject)) {
            let id = step.args[0] as usize;
            let cell = match step.op {
                Opcode::LoadSlot => Some(id),
                Opcode::LoadDerive => state.derives[id].map(|d| d.slot.0 as usize),
                op if op.reads_mutation() => Some(data::mutation_cell(
                    state.mutation_start,
                    id,
                    matches!(step.op, Opcode::FailedMutation | Opcode::FailureMutation),
                )),
                Opcode::FailureResource => state.failure_cell(id),
                Opcode::Call if id == exact_plan::Stdlib::PerformanceNow as usize => {
                    Some(state.graph.clock_source())
                }
                op => exact_core_eval::ResourcePart::from_opcode(op)
                    .map(|part| exact_core_data::cell(plan, id, part)),
            };
            reads.extend(cell);
        }
    }
}

/// The walk over the visits around the page that owns these inputs. A guarded page stands in a
/// condition of its own inside its route's arm.
fn walk(plan: &Plan, inputs: &[VisitInputsRow]) -> Option<u32> {
    let mut arm = plan.slot(inputs[0].slot).owner;
    loop {
        let id = plan.arm(arm?).region;
        let region = plan.region(id);
        if region.kind == exact_plan::RegionKind::Each {
            return Some(id.0);
        }
        arm = region.arm;
    }
}

fn entry_around<'a>(
    plan: &Plan,
    inputs: &[VisitInputsRow],
    place: &'a Context<Value>,
) -> Option<&'a Value> {
    Some(place.item(place.cut(Some(walk(plan, inputs)?))?)?.0)
}

// A keyed call has at most one mounted frame. Its item is the actual
// string, number or Boolean key, so a replacement cannot read the old draft.
enum Owners {
    Call(Option<Context<Value>>),
    Visits(BTreeMap<u64, Context<Value>>),
}

struct Frame<'a> {
    plan: &'a Plan,
    inputs: &'a [VisitInputsRow],
    root: &'a mut dyn Scope,
    owners: Owners,
    edits: Option<Edits<'a>>,
    bodies: &'a Bodies,
    run: crate::RunLink,
    entry: Value,
    values: BTreeMap<u32, Value>,
}

impl Scope for Frame<'_> {
    fn enter_visit(&mut self, entry: &Value) -> Result<bool, Trap> {
        let missing = Trap::Malformed { pc: 0 };
        let only = self.edits.and_then(|e| e.only);
        let owner = match &self.owners {
            Owners::Call(call) => only.or(call.as_ref()).filter(|c| {
                entry_around(self.plan, self.inputs, c)
                    .is_some_and(|key| exact_core_eval::equivalent(key, entry))
            }),
            Owners::Visits(visits) => {
                let id = visit_id(entry).ok_or_else(|| missing.clone())?;
                if let Some(context) = only {
                    let edited = entry_around(self.plan, self.inputs, context)
                        .and_then(visit_id)
                        .ok_or_else(|| missing.clone())?;
                    if edited != id {
                        return Ok(false);
                    }
                    Some(context)
                } else {
                    visits.get(&id)
                }
            }
        };
        self.entry = entry.clone();
        self.values.clear();
        if let Some(owner) = owner {
            for input in self.inputs.iter().filter(|v| !v.initial_only) {
                let slot = input.slot.0;
                let (address, value) = owner.owner_slot(slot).ok_or_else(|| missing.clone())?;
                let edit = self.edits.and_then(|e| e.writes.get(address)?.get(&slot));
                self.values.insert(slot, edit.unwrap_or(&value).clone());
            }
            return Ok(true);
        }
        // Until the outlet mounts, changes to an initializer's root inputs
        // can still change the draft the visit will display.
        for input in self.inputs {
            let slot = self.plan.slot(input.slot);
            let steps = self
                .bodies
                .resolve(self.plan, slot.init)
                .map_err(|_| missing.clone())?;
            let value = (self.run)(&steps, self.plan, self)?;
            if !value.conforms(self.plan, slot.ty) {
                return Err(Trap::SlotValue {
                    slot: input.slot.0 as usize,
                    typed: value.typed(self.plan, slot.ty),
                });
            }
            self.values.insert(input.slot.0, value);
        }
        Ok(true)
    }

    fn cut(&self, region: Option<u32>) -> Option<u16> {
        let mut arm = self.plan.slot(self.inputs[0].slot).owner;
        let mut depth = 0u16;
        while arm.map(|a| self.plan.arm(a).region.0) != region {
            arm = self.plan.region(self.plan.arm(arm?).region).arm;
            depth = depth.checked_add(1)?;
        }
        Some(depth)
    }

    fn item(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
        if self.cut(walk(self.plan, self.inputs)) == Some(depth) {
            Ok(self.entry.clone())
        } else {
            Err(Trap::BadScope { pc, depth })
        }
    }

    fn slot(&mut self, id: SlotsId, pc: usize) -> Result<Value, Trap> {
        match self.values.get(&id.0) {
            Some(value) => Ok(value.clone()),
            None => self.root.slot(id, pc),
        }
    }

    exact_core_eval::forward_scope!(root;
        derive, resource, mutation, resource_failure, mutation_failure,
        executable, clock, routes, reads,
    );
}
