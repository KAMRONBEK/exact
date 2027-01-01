use super::{lower_checked, Entry, Scope};
use crate::plan::Plan;
use crate::visit_writes::finite_writes;
use exact_plan::{ArmsId, Code, Opcode, RegionKind, RegionsId, Value};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
};

pub(super) fn changes_inputs(op: Opcode, deferred: bool) -> bool {
    use Opcode::*;
    match op {
        StoreSlot => !deferred,
        Refresh | MoreResource | RetryResource | Send | SendKey | Command | CallActionProp => true,
        _ => false,
    }
}

// Root writes already go through the turn journal. Private rows and the router write directly,
// so delay them when a later read (including an inlined let) can see the edit.
pub(super) fn defer_writes(
    plan: &Plan,
    code: Code,
    ops: &[exact_plan::bytecode::Instruction],
    ordered: bool,
    transactional: bool,
) -> bool {
    // The sole write can check its input in place when only the end
    // of the branch or action follows it.
    let Some(first) = ops.iter().position(|i| i.op == Opcode::StoreSlot) else {
        return false;
    };
    if ops[first + 1..]
        .iter()
        .all(|i| matches!(i.op, Opcode::Jump | Opcode::DropLocal | Opcode::Return))
    {
        return false;
    }
    let mut reads = false;
    let mut checked = false;
    for i in ops[first..].iter().rev() {
        match i.op {
            Opcode::LoadSlot | Opcode::LoadDerive | Opcode::LoadLocal => reads = true,
            Opcode::StoreSlot => {
                let slot = &plan.slots[i.args[0] as usize];
                if transactional
                    && reads
                    && (slot.owner.is_some()
                        || plan.router.is_some_and(|r| r.0 == i.args[0] as u32))
                {
                    return true;
                }
                if ordered && !checked {
                    let site = finite_writes::Site::Store(code, i.pc);
                    checked = finite_writes::store_checked(plan, slot.ty, site);
                }
            }
            _ => {}
        }
    }
    checked && ops.iter().any(|i| super::printer::can_refuse(plan, i))
}

pub(crate) fn capture_thunk(plan: &Plan, derive: &exact_plan::DerivesRow) -> bool {
    derive.unsettled
        && crate::active::numeric(plan, derive.ty)
        && plan.str(derive.name).starts_with("@argument:")
}

/// A reply, timer or request can be the only reader of a position. Visit the bodies the
/// plan names, since the pool can still contain discarded reads.
pub(crate) fn indexed(plan: &Plan) -> bool {
    *plan.facts.indexed.get_or_init(|| {
        let mut found = false;
        plan.each_code(&mut |body| {
            found = found
                || exact_plan::bytecode::instructions(&plan.code_at(body))
                    .flatten()
                    .any(|op| op.op == Opcode::LoadIndex);
        });
        found
    })
}

pub(super) struct Navigation<'a> {
    pub(super) carried: u32,
    pub(super) hints: &'a mut BTreeSet<String>,
    pub(super) forwards: Option<bool>,
}

impl Navigation<'_> {
    /// Follows the address into `target`. `plain` is false where the call may not run.
    pub(super) fn call(
        &mut self,
        plan: &Plan,
        target: exact_plan::ActionsId,
        args: &[Entry],
        plain: bool,
    ) {
        let body = plan.action(target).body;
        let router = plan.router.map(|slot| u64::from(slot.0));
        if !plan.any_instruction(vec![body], |op| {
            op.op == Opcode::StoreSlot && Some(op.args[0]) == router
        }) {
            return;
        }
        let carried = args.iter().position(|arg| arg.carried);
        let carried = carried.map_or(u32::MAX, |at| at as u32);
        for arg in args {
            hint_values(arg, self.hints);
        }
        let forwards = navigation_hints(plan, body, carried, self.hints);
        self.forwards = Some(self.forwards.is_none() && plain && forwards);
    }
}

pub(crate) fn navigation_hints(
    plan: &Plan,
    code: Code,
    carried: u32,
    hints: &mut BTreeSet<String>,
) -> bool {
    let mut navigation = Navigation {
        carried,
        hints,
        forwards: None,
    };
    let mut errors = Vec::new();
    let result = lower_checked(
        plan,
        code,
        &Scope::default().probe().unprinted(),
        Some(&mut errors),
        &mut false,
        Some(&mut navigation),
    );
    result.is_ok() && errors.is_empty() && navigation.forwards == Some(true)
}

pub(super) fn hint_values(entry: &Entry, hints: &mut BTreeSet<String>) {
    if let Some((_, yes, no)) = entry.choice.as_deref() {
        hint_values(yes, hints);
        hint_values(no, hints);
    } else if let Some(address) = entry.value.as_ref().and_then(Value::as_str) {
        hints.insert(address.into());
    }
}

// Function arguments and lexical values are strict, kept values. A use inside
// a callback is repeated even when it occurs only once in the bytecode.
pub(super) fn reused(ops: &[exact_plan::bytecode::Instruction], id: usize) -> bool {
    let (mut depth, mut reads) = (0, 0);
    let mut callbacks = Vec::new();
    let mut branches = Vec::new();
    for i in ops {
        callbacks.retain(|end| *end > i.pc);
        match i.op {
            // Both arms of a short circuit drop the same temporary. Start the
            // second arm at the depth before the first, or its drop can hide later reads.
            Opcode::JumpIfFalse | Opcode::JumpIfNone => branches.push(depth),
            Opcode::Jump => depth = branches.pop().unwrap_or(depth),
            Opcode::BindLocal => depth += 1,
            Opcode::DropLocal if depth == 0 => break,
            Opcode::DropLocal => depth -= 1,
            Opcode::Map | Opcode::Filter => callbacks.push(i.args[0] as usize),
            Opcode::LoadLocal if i.args[0] as usize == id => {
                reads += 1;
                if reads > 1 || !callbacks.is_empty() {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

// Only constants fold fixed rows and select known arms. ID proofs keep both arms.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ProofKind {
    Constant,
    IdText,
    Gate,
}

// Each derive and each list has a lexical owner. Share only the answers
// within a scan. The script and choice tree belong to the calling scope.
type Proof = (Option<Value>, Option<Box<super::IdText>>);
#[derive(Default)]
pub(super) struct ProofCache {
    derives: RefCell<BTreeMap<(u32, ProofKind), Proof>>,
    subjects: RefCell<BTreeMap<RegionsId, Option<Value>>>,
    // The number of known answers and the work spent on entry to an exhausted derive.
    exhausted: Option<RefCell<BTreeMap<u32, (usize, usize)>>>,
}

pub(super) fn proof_read(
    plan: &Plan,
    scope: &Scope,
    kind: ProofKind,
    id: u32,
    option: bool,
) -> super::Checked<Entry> {
    let d = &plan.derives[id as usize];
    let owner = scope.owner(plan, d.owner)?;
    let scan = scope.proofs.as_ref().expect("proof scope");
    let cache = &scan.derives;
    let key = (id, kind);
    if !cache.borrow().contains_key(&key) {
        let lower = || lower_checked(plan, d.body, &owner, None, &mut false, None);
        let entry = if let (Some(limits), Some(spent)) = (&scan.exhausted, &scope.budget) {
            // A fresh guard may have more work left or know more derives or rows.
            // Both tables only grow. Retry if either changed during or since the attempt.
            let known = || cache.borrow().len() + scan.subjects.borrow().len();
            let before = known();
            let start = spent.get();
            if limits
                .borrow()
                .get(&id)
                .is_some_and(|&(n, used)| n == before && start >= used)
            {
                // The caller can treat an unknown row as dynamic. Charge it for
                // exhausting this guard even when it ignores the failed proof.
                scope.spend(usize::MAX)?;
            }
            lower().inspect_err(|_| {
                if spent.get() > super::alternatives::BUDGET && before == known() {
                    limits.borrow_mut().insert(id, (before, start));
                }
            })?
        } else {
            lower()?
        };
        cache.borrow_mut().insert(key, (entry.value, entry.id_text));
    }
    let proofs = cache.borrow();
    let (value, id_text) = &proofs[&key];
    // The short derive name hides the cost of copying its expanded ID.
    if kind == ProofKind::IdText {
        scope.spend(match id_text.as_deref() {
            Some(super::IdText::Constant(text)) => text.len(),
            Some(super::IdText::Edges { prefix, suffix }) => prefix.len() + suffix.len(),
            None => value.as_ref().and_then(Value::as_str).map_or(0, str::len),
        })?;
    }
    Ok(Entry {
        value: value.clone(),
        id_text: id_text.clone(),
        option,
        ..super::entry(format!("d{id}"), false)
    })
}

fn proof(plan: &Plan, code: Code, mut scope: Scope, kind: ProofKind) -> Option<Entry> {
    scope.proof_kind = Some(kind);
    scope.finite_items = kind == ProofKind::Constant;
    if kind == ProofKind::IdText {
        scope.string_choices = false;
    }
    lower_checked(plan, code, &scope.probe(), None, &mut false, None).ok()
}

pub(super) fn region_subject(plan: &Plan, scope: &Scope, depth: u64) -> Option<Value> {
    let id = scope.frame_region(depth)?;
    let cache = &scope.proofs.as_ref()?.subjects;
    if let Some(value) = cache.borrow().get(&id) {
        return value.clone();
    }
    #[cfg(test)]
    crate::census::record_visit(&plan.facts.publication_work.row_subject_proofs);
    let mut outer = scope.clone();
    outer.shift += depth as u32 + 1;
    // Cache dynamic subjects too, but let a later guard retry an exhausted probe.
    let value = proof(plan, plan.region(id).subject, outer, ProofKind::Constant)?.value;
    cache.borrow_mut().insert(id, value.clone());
    value
}

pub(crate) fn constant(plan: &Plan, code: Code, scope: &Scope) -> Option<Value> {
    proof(plan, code, scope.clone(), ProofKind::Constant)?.value
}

pub(crate) fn id_text(plan: &Plan, code: Code, scope: &Scope) -> Option<super::IdText> {
    proof(plan, code, scope.clone(), ProofKind::IdText)?.id_text()
}

/// Only the unselected plan can prove a guard for every document.
/// Keep lowering effects on the temporary plan and share just the answers.
pub(crate) fn constant_guards<'a>(plan: &'a Plan) -> &'a [(u32, usize)] {
    plan.facts.view.constant_guards.get_or_init(|| {
        #[cfg(all(test, debug_assertions))]
        if let Some(work) = &plan.facts.publication_work.routing {
            work.guard_scans
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        let plan = &plan.unselected();
        let guards = Scope::guard_scan();
        plan.regions
            .iter()
            .enumerate()
            .filter(|(_, region)| region.kind == RegionKind::When)
            .filter_map(|(id, region)| {
                let scope = guards.clone().in_arms(plan, region.arm);
                let Some(Value::Bool(yes)) = constant(plan, region.subject, &scope) else {
                    return None;
                };
                Some((id as u32, usize::from(!yes)))
            })
            .collect()
    })
}

impl Scope {
    // Geometry admission needs the refusals of a gate, never its expanded script.
    pub(crate) fn gate_check() -> Self {
        Self {
            proof_kind: Some(ProofKind::Gate),
            ..Self::proof_scan()
        }
    }

    pub(super) fn guard_scan() -> Self {
        Self::scan(ProofCache {
            exhausted: Some(Default::default()),
            ..Default::default()
        })
    }

    pub(crate) fn proof_scan() -> Self {
        Self::scan(ProofCache::default())
    }

    fn scan(proofs: ProofCache) -> Self {
        Self {
            // The proof discards the script. Naming rows locally avoids
            // deciding whether the page joins routes just to name a row.
            named_frames: true,
            proofs: Some(proofs.into()),
            ..Self::default()
        }
    }

    pub(crate) fn in_arm(mut self, plan: &Plan, arm: ArmsId) -> Self {
        debug_assert_eq!(self.shift, 0);
        let id = plan.arm(arm).region;
        let region = plan.region(id);
        let value = || self.next(self.uses_route_frames(plan));
        let (value, index, failure) = match region.kind {
            RegionKind::Each => {
                let v = value();
                let index = indexed(plan).then(|| format!("x{}", v.trim_start_matches('v')));
                (Some(v), index, false)
            }
            RegionKind::Match if region.arms.iter().next() == Some(arm) => {
                let failure = crate::plan::direct_source(plan, region.subject, region.arm)
                    .is_some_and(|read| {
                        matches!(read.op, Opcode::FailureResource | Opcode::FailureMutation)
                    });
                (Some(value()), None, failure)
            }
            _ => (None, None, false),
        };
        self.root_text = false;
        self.frames.push((value, index, failure, Some(id.0)));
        self
    }

    pub fn at_arm(plan: &Plan, arm: impl Into<Option<ArmsId>>) -> Self {
        Self::default().in_arms(plan, arm.into())
    }

    pub(crate) fn in_arms(self, plan: &Plan, arm: Option<ArmsId>) -> Self {
        self.with_arms(plan, plan.lexical_arms(arm))
    }

    // Only component carriers can lead back to unconditional calls. A loop or
    // branch on any path leaves the declaration to the ordinary row checks.
    pub(crate) fn id_calls<'a>(plan: &'a Plan) -> impl Fn(ArmsId) -> Option<Vec<Self>> + 'a {
        fn calls(plan: &Plan, arm: Option<ArmsId>, root: &Scope) -> Option<Vec<Scope>> {
            let Some(arm) = arm else {
                return Some(vec![root.clone()]);
            };
            root.spend(plan.component_uses.len()).ok()?;
            let mut scopes = Vec::new();
            for call in &plan.component_uses {
                let def = plan.component_def(call.def);
                if def.arm != arm {
                    continue;
                }
                for caller in calls(plan, plan.caller_arm(call), root)? {
                    root.spend(
                        std::mem::size_of::<Scope>()
                            + def.props.len as usize * std::mem::size_of::<Proof>(),
                    )
                    .ok()?;
                    let mut body = Scope::at_arm(plan, arm);
                    body.budget.clone_from(&root.budget);
                    let mut proofs = ProofCache::default();
                    // Prop text can complete an ID template without making the
                    // prop a general constant for string operations.
                    for (prop, arg) in def.props.iter().zip(call.args.iter()) {
                        let text = id_text(plan, plan.arg(arg).expr, &caller);
                        proofs
                            .derives
                            .get_mut()
                            .insert((prop.0, ProofKind::IdText), (None, text.map(Box::new)));
                    }
                    body.proofs = Some(proofs.into());
                    scopes.push(body);
                }
            }
            (!scopes.is_empty()).then_some(scopes)
        }
        let root = Self::proof_scan().probe();
        move |arm| calls(plan, Some(arm), &root)
    }

    pub(crate) fn at_use(plan: &Plan, caller: &exact_plan::ComponentUsesRow) -> Self {
        Self::in_body(plan, plan.caller_arm(caller))
    }

    /// The scope of an arm that can lie in the body of a component.
    pub(crate) fn in_body(plan: &Plan, arm: Option<ArmsId>) -> Self {
        let arms = plan.lexical_arms(arm);
        let mut scope = Self::default();
        if let Some(&(arm, id)) = arms.last() {
            if let Some((i, d)) =
                (plan.component_defs.iter().enumerate()).find(|(_, d)| d.arm == arm)
            {
                scope.component_def = Some((i as u32, d.props.start, d.props.len, id.0));
            }
        }
        scope.with_arms(plan, arms)
    }

    fn with_arms(
        mut self,
        plan: &Plan,
        arms: Vec<(exact_plan::ArmsId, exact_plan::RegionsId)>,
    ) -> Self {
        for (arm, _) in arms.into_iter().rev() {
            self = self.in_arm(plan, arm);
        }
        self
    }
    pub(crate) fn frame_region(&self, depth: u64) -> Option<exact_plan::RegionsId> {
        self.frame(depth)?.3.map(exact_plan::RegionsId)
    }
    pub(crate) fn only_item_frame(&self, region: exact_plan::RegionsId) -> bool {
        self.shift == 0
            && self
                .frames
                .iter()
                .filter(|frame| frame.0.is_some())
                .map(|frame| frame.3)
                .eq([Some(region.0)])
    }
    pub(crate) fn in_region_scope(&self, region: exact_plan::RegionsId) -> bool {
        self.visible_frames()
            .iter()
            .any(|frame| frame.3 == Some(region.0))
    }
    // A computed label can combine fields named in several enclosing arms.
    // Charge all callees to the same budget, including shared subexpressions.
    fn inherited_fields(&self, plan: &Plan, body: Code, remaining: &mut usize) -> Option<()> {
        use Opcode::{
            Add, Bool, Concat, Div, Field, LoadDerive, LoadItem, Mul, Neg, Number, Rem, Return,
            Str, Sub,
        };
        let mut ops = exact_plan::bytecode::instructions(plan.code(body)).map(Result::unwrap);
        while let Some(op) = ops.next() {
            *remaining = remaining.checked_sub(1)?;
            match op.op {
                LoadItem => {
                    let field = ops.next().filter(|i| i.op == Field)?;
                    *remaining = remaining.checked_sub(1)?;
                    self.record_outer_item_read(plan, op.args[0], Some(field.args[0]));
                }
                LoadDerive => {
                    let d = &plan.derives[op.args[0] as usize];
                    self.owner(plan, d.owner)
                        .ok()?
                        .inherited_fields(plan, d.body, remaining)?;
                }
                Number | Str | Bool | Add | Sub | Mul | Div | Rem | Neg | Concat | Return => {}
                _ => return None,
            }
        }
        Some(())
    }

    pub(crate) fn record_inherited_rows(&self, plan: &Plan, body: Code) {
        if self.inherited_fields(plan, body, &mut 64).is_some() {
            return;
        }
        let (outer, inner) = self.frames.split_at(self.visible_frames().len());
        let rows = |frame: &super::Frame| {
            let id = RegionsId(frame.3?);
            (plan.region(id).kind == RegionKind::Each).then_some(id)
        };
        let mut reads = plan.facts.outer_item_reads.borrow_mut();
        for child in inner.iter().filter_map(rows) {
            for parent in outer.iter().filter_map(rows) {
                reads.entry((parent, child)).or_default().insert(None);
            }
        }
    }

    pub(crate) fn record_outer_item_read(&self, plan: &Plan, depth: u64, field: Option<u64>) {
        if !plan.facts.flat_view.get() {
            return;
        }
        let Some(frame) = self.frame_region(depth) else {
            return;
        };
        let mut reads = plan.facts.outer_item_reads.borrow_mut();
        for child in self
            .frames
            .iter()
            .rev()
            .take(depth as usize + self.shift as usize)
            .filter_map(|child| child.3)
        {
            reads
                .entry((frame, RegionsId(child)))
                .or_default()
                .insert(field);
        }
    }
    pub(crate) fn row_item(&self, plan: &Plan, depth: u64) -> Option<String> {
        self.record_outer_item_read(plan, depth, None);
        self.item(plan, depth)
    }
    /// The items of every row around this code, from the innermost.
    pub(crate) fn row_items(&self, plan: &Plan) -> Vec<String> {
        (0..self.visible_frames().len() as u64)
            .filter_map(|depth| self.row_item(plan, depth))
            .collect()
    }
    pub(crate) fn item(&self, plan: &Plan, depth: u64) -> Option<String> {
        if self.uses_route_frames(plan) && !self.fixed_fields {
            self.frame(depth)?.0.as_ref()?;
            Some(format!("items[{}]", self.frame_offset(plan, depth)))
        } else {
            self.frame(depth)?.0.clone()
        }
    }
}
