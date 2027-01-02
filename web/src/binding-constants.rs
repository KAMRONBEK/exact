//! Evaluate bindings whose inputs are known at build time.
use crate::plan::Plan;
use exact_core_eval::{lower, run, ResourcePart, Scope, Step, Trap};
use exact_plan::{ArgsId, ArmsId, Code, Opcode, SlotsId, Stdlib, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub(crate) fn evaluate(plan: &Plan, code: Code) -> Option<Value> {
    evaluate_with(plan, code, fixed_slot)
}

/// The initial markup can read the initializer even when a press later changes the slot.
pub(crate) fn initial(plan: &Plan, code: Code) -> Option<Value> {
    evaluate_with(plan, code, |plan, id| {
        let slot = &plan.slots[id as usize];
        slot.owner.is_none()
            && !slot.persist
            && ![plan.router, plan.locale, plan.format].contains(&Some(SlotsId(id)))
    })
}

fn evaluate_with(plan: &Plan, code: Code, readable: fn(&Plan, u32) -> bool) -> Option<Value> {
    Constants {
        plan,
        readable,
        known: HashMap::new(),
        evaluating: HashSet::new(),
    }
    .value(code)
}

struct Constants<'a> {
    readable: fn(&Plan, u32) -> bool,
    plan: &'a Plan<'a>,
    known: HashMap<(Opcode, u32), Value>,
    evaluating: HashSet<Code>,
}

/// Each build-time proof supplies only its known inputs. A read outside
/// that set traps, so the caller keeps the live expression.
#[derive(Default)]
pub(crate) struct ConstantScope<'a> {
    /// Only the proof that checks every derive body may execute it at a read.
    pub plan: Option<&'a exact_plan::Plan>,
    /// Values reached by one binding proof, keyed by the load and its operand.
    pub known: Option<&'a HashMap<(Opcode, u32), Value>>,
    pub slots: &'a [Value],
    pub derives: &'a [Option<Value>],
    pub resources: &'a [Option<Value>],
    pub params: &'a [Value],
    pub item: Option<(u16, Value)>,
    /// When set, `LoadDerive` evaluates uncached derives on demand up to depth 64.
    pub lazy_derives: Option<(usize, std::collections::BTreeMap<u32, Value>)>,
}

impl Scope for ConstantScope<'_> {
    fn slot(&mut self, slot: SlotsId, pc: usize) -> Result<Value, Trap> {
        self.slots
            .get(slot.0 as usize)
            .or_else(|| self.known?.get(&(Opcode::LoadSlot, slot.0)))
            .cloned()
            .ok_or(Trap::Malformed { pc })
    }

    fn derive(&mut self, index: u32, pc: usize) -> Result<Value, Trap> {
        if let Some(value) = self
            .derives
            .get(index as usize)
            .and_then(Option::as_ref)
            .or_else(|| self.known?.get(&(Opcode::LoadDerive, index)))
        {
            return Ok(value.clone());
        }
        let (Some(plan), Some((depth, values))) = (self.plan, self.lazy_derives.as_mut()) else {
            return Err(Trap::Malformed { pc });
        };
        if let Some(value) = values.get(&index).cloned() {
            return Ok(value);
        }
        if *depth >= 64 {
            return Err(Trap::CallDepth { pc });
        }
        let body = plan
            .derives
            .get(index as usize)
            .ok_or(Trap::Malformed { pc })?
            .body;
        let steps = lower(plan.code(body)).map_err(|_| Trap::Malformed { pc })?;
        *depth += 1;
        let result = run(&steps, plan, self);
        let (depth, values) = self.lazy_derives.as_mut().unwrap();
        *depth -= 1;
        let value = result?;
        values.insert(index, value.clone());
        Ok(value)
    }

    fn resource(&mut self, index: u32, part: ResourcePart, pc: usize) -> Result<Value, Trap> {
        match part {
            ResourcePart::Value => self
                .resources
                .get(index as usize)
                .and_then(|v| v.clone())
                .ok_or(Trap::Malformed { pc }),
            _ => Err(Trap::Malformed { pc }),
        }
    }

    fn item(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
        match &self.item {
            Some((d, value)) if *d == depth => Ok(value.clone()),
            _ => Err(Trap::BadScope { pc, depth }),
        }
    }

    fn param(&self, index: u16, pc: usize) -> Result<Value, Trap> {
        self.params
            .get(index as usize)
            .cloned()
            .ok_or(Trap::BadParam { pc, index })
    }

    fn executable(&self, id: u32) -> Option<std::rc::Rc<[Step]>> {
        if self.lazy_derives.is_some() {
            return None;
        }
        let plan = self.plan?;
        let body = plan.derives.get(id as usize)?.body;
        Some(lower(plan.code(body)).ok()?.into())
    }

    fn cut(&self, _region: Option<u32>) -> Option<u16> {
        Some(0)
    }
}

impl Constants<'_> {
    fn value(&mut self, code: Code) -> Option<Value> {
        if self.evaluating.len() >= 64 || !self.evaluating.insert(code) {
            return None;
        }
        let plan = self.plan;
        for instruction in exact_plan::bytecode::instructions(plan.code(code)) {
            use Opcode::*;
            let instruction = instruction.ok()?;
            let id = instruction.args[0] as u32;
            let input = match instruction.op {
                LoadSlot if (self.readable)(plan, id) => plan.slots[id as usize].init,
                LoadDerive if plan.derives[id as usize].owner.is_none() => {
                    plan.derives[id as usize].body
                }
                op if keeps(op, instruction.args[0]) => continue,
                _ => return Option::None,
            };
            let key = (instruction.op, id);
            if !self.known.contains_key(&key) {
                let value = self.value(input)?;
                self.known.insert(key, value);
            }
        }
        self.evaluating.remove(&code);
        let steps = lower(plan.code(code)).ok()?;
        let mut scope = ConstantScope {
            plan: Some(plan),
            known: Some(&self.known),
            ..Default::default()
        };
        run(&steps, plan, &mut scope).ok()
    }
}

/// Whether `code` keeps its value while the page lives. It may read the rows around `arm` and
/// what a component's callers pass, when those are fixed too.
pub(crate) fn settled(plan: &Plan, code: Code, arm: Option<ArmsId>) -> bool {
    use Opcode::{LoadBound, LoadDerive, LoadIndex, LoadItem, LoadSlot};
    // With `start`, a state counts by the value it begins with, which the document shows.
    let (mut seen, mut pending) = (HashSet::new(), vec![(code, arm, false)]);
    while let Some((code, arm, start)) = pending.pop() {
        if !seen.insert((code, arm, start)) {
            continue;
        }
        for instruction in exact_plan::bytecode::instructions(plan.code(code)) {
            let Ok(instruction) = instruction else {
                return false;
            };
            let id = instruction.args[0] as usize;
            match instruction.op {
                LoadSlot => {
                    let (slot, id) = (&plan.slots[id], SlotsId(id as u32));
                    // The browser and the address choose where these begin.
                    let chosen = [plan.router, plan.locale, plan.format].contains(&Some(id));
                    let written = !start && changing_slots(plan).contains(&id.0);
                    if slot.persist || chosen || written {
                        return false;
                    }
                    // Any other state begins whenever its owner mounts.
                    pending.push((
                        slot.init,
                        slot.owner,
                        start || begins_once(plan, slot.owner),
                    ));
                }
                LoadDerive => match plan.component_prop(id as u32) {
                    Some((def, prop)) => {
                        let uses = plan.component_uses.iter().filter(|site| site.def == def);
                        pending.extend(uses.map(|site| {
                            let arg = plan.arg(ArgsId(site.args.start + prop));
                            (arg.expr, plan.caller_arm(site), start)
                        }));
                    }
                    None => pending.push((plan.derives[id].body, plan.derives[id].owner, start)),
                },
                LoadItem | LoadIndex | LoadBound => {
                    let Some((_, region)) = plan.lexical_arm(arm, id) else {
                        return false;
                    };
                    let region = plan.region(region);
                    pending.push((region.subject, region.arm, start));
                }
                op if keeps(op, instruction.args[0]) => {}
                _ => return false,
            }
        }
    }
    true
}

/// Whether what `arm` owns begins once, with the page. The body of a shared component does when
/// each of its uses does.
fn begins_once(plan: &Plan, arm: Option<ArmsId>) -> bool {
    let Some(arm) = arm else { return true };
    let mut defs = plan.component_defs.iter();
    defs.position(|def| def.arm == arm).is_some_and(|def| {
        let mut uses = plan.component_uses.iter();
        uses.all(|site| site.def.0 as usize != def || begins_once(plan, plan.caller_arm(site)))
    })
}

/// Whether an instruction with this first operand gives the same value for the same operands.
pub(crate) fn keeps(op: Opcode, first: u64) -> bool {
    use Opcode::*;
    match op {
        Number | Bool | Str | None | Some | Unit | Field | Record | List | Add | Concat | Sub
        | Mul | Div | Rem | Neg | Eq | Ne | Lt | Le | Gt | Ge | Not | Jump | JumpIfFalse
        | JumpIfNone | Unwrap | Pop | BindLocal | DropLocal | LoadLocal | Return | Map | Filter
        | CallFn | CountScalars => true,
        Call => Stdlib::from_wire(first as u8).is_some_and(pure),
        _ => false,
    }
}

fn pure(f: Stdlib) -> bool {
    use Stdlib::*;
    // The evaluator traps localized calls outside the default locale.
    exact_core_eval::calls::pure(f) && f != EncodeRouteSegment
}

fn changing_slots<'a>(plan: &'a Plan<'_>) -> &'a BTreeSet<u32> {
    plan.facts.changing_slots.get_or_init(|| {
        // Resource values have their own table. Mutation replies also write a slot.
        let delivered = plan.mutations.iter().map(|mutation| mutation.slot);
        let host = [plan.router, plan.locale, plan.format, plan.covered_slot()];
        let status = plan.visit_status().map(|(slot, ..)| slot);
        let others = (delivered.chain(host.into_iter().flatten())).chain(status);
        crate::active::writable(plan)
            .iter()
            .copied()
            .chain(others.map(|slot| slot.0))
            .chain(plan.kept_mutations.iter().map(|row| row.operation.0))
            .collect()
    })
}

/// Whether one value stands for a slot on the whole page. Each use of a component starts its own
/// state, so there the start value has to be a literal.
pub(crate) fn fixed_slot(plan: &Plan, id: u32) -> bool {
    let slot = &plan.slots[id as usize];
    let shared = || crate::plan::scalar_literal(plan, slot.init).is_some();
    (slot.owner.is_none() || shared()) && only_starts(plan, id)
}

/// Whether a slot keeps the value it starts with for as long as it lives.
pub(crate) fn only_starts(plan: &Plan, id: u32) -> bool {
    !plan.slots[id as usize].persist && !changing_slots(plan).contains(&id)
}

/// The value of a condition that never changes. It may read a derived value, which the plan makes of
/// an enum argument.
pub(crate) fn constant_condition(plan: &Plan, region: &exact_plan::RegionsRow) -> Option<bool> {
    let when = region.kind == exact_plan::RegionKind::When;
    Some(when.then(|| constant_arm(plan, region))?? == 0)
}

/// The arm that an `if` or a `match` always takes, when its subject never changes.
pub(crate) fn constant_arm(plan: &Plan, region: &exact_plan::RegionsRow) -> Option<usize> {
    use exact_plan::{RegionKind, Value};
    // A shared input belongs to the component's arm. The evaluator already
    // rejects owned derives, including those reached through another derive.
    if region.kind == RegionKind::Each {
        return None;
    }
    match (region.kind, evaluate(plan, region.subject)?) {
        (RegionKind::When, Value::Bool(yes)) => Some(usize::from(!yes)),
        (RegionKind::Match, Value::Option(value)) => Some(usize::from(value.is_none())),
        _ => None,
    }
}

/// Give what the arms of a constant condition declare to the arm around the condition, or to the
/// page, as the emitted plan has it. Only a check reads the result, and a state that cannot start
/// does not end that check, so an arm that never shows is treated alike. Returns whether the plan
/// changed.
pub(crate) fn lift_constant_arms(compiled: &mut exact_plan::Plan) -> bool {
    let plan = Plan::new(compiled);
    let mut around = BTreeMap::new();
    for region in plan.regions.iter() {
        if constant_condition(&plan, region).is_some() {
            around.extend(region.arms.iter().map(|arm| (arm, region.arm)));
        }
    }
    let mut changed = false;
    let slots = compiled.slots.iter_mut().map(|s| &mut s.owner);
    for owner in slots.chain(compiled.derives.iter_mut().map(|d| &mut d.owner)) {
        while let Some(outer) = owner.and_then(|arm| around.get(&arm)) {
            *owner = *outer;
            changed = true;
        }
    }
    changed
}

pub(crate) fn fixed_style(plan: &Plan, binding: &exact_plan::BindingsRow) -> bool {
    use crate::projection::styles::{disposition, Disposition};
    binding.kind == exact_plan::BindingKind::Style
        && exact_kernel_style::StyleId::from_bit(binding.id.into())
            .is_some_and(|id| matches!(disposition(id), Disposition::Print(_)))
        && fixed_value(plan, binding.expr).is_some()
}

pub(crate) fn fixed_value(plan: &Plan, code: Code) -> Option<exact_plan::Value> {
    let key = (code.offset, code.len);
    if let Some(value) = plan.facts.fixed_values.borrow().get(&key) {
        return value.clone();
    }
    let slots = crate::active::access(plan, code, Opcode::LoadSlot);
    let value = (!slots.is_empty() && slots.iter().all(|&id| fixed_slot(plan, id)))
        .then(|| evaluate(plan, code))
        .flatten();
    plan.facts
        .fixed_values
        .borrow_mut()
        .insert(key, value.clone());
    value
}

#[test]
fn a_slot_and_a_derive_with_the_same_index_keep_their_own_values() {
    let raw = contract::compile(
        r#"component App:
  state price = 3
  state units = 1
  derive tax = price + 1
  derive cost = price + tax + tax
  derive bill = cost * units
  action more:
    units = units + 1
  view:
    column:
      text `Total ${bill}`
      button "More" press=more
"#,
    )
    .unwrap();
    let plan = Plan::new(&raw);
    assert_eq!(
        evaluate(&plan, raw.derives[1].body),
        Some(Value::Number(11.))
    );
    let bill = raw.derives[2].body;
    assert_eq!(evaluate(&plan, bill), None);
    assert_eq!(initial(&plan, bill), Some(Value::Number(11.)));
}
