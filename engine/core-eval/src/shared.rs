//! An at-read derive runs in the frame that owns it. Its value is the same for
//! every reader there while the frame's cells, slots and items stand.
//!
//! Fixed products with no eligible body link [`op::load_derive`] and omit the cache.
use super::*;

/// Only a body with its own call or callback warrants a lookup. Follow its
/// inputs through lazy component arguments, which can refuse navigation.
fn candidate(plan: &Plan, derive: u32) -> bool {
    use exact_plan::bytecode::{input_instructions, instructions};
    use Opcode::*;
    let Option::Some(row) = plan.unsettled_body(derive) else {
        return false;
    };
    let code = plan.code_at(row.body);
    if !instructions(&code).any(|s| s.is_ok_and(|s| matches!(s.op, Call | Map | Filter))) {
        return false;
    }
    let mut steps = input_instructions(plan, &code);
    steps.all(|step| {
        let Ok(step) = step else { return false };
        match step.op {
            Call => Stdlib::from_wire(step.args[0] as u8).is_some_and(repeatable),
            LoadParam | StoreSlot | Command | Send | Refresh | MoreResource | RetryResource
            | CallActionProp => false,
            _ => true,
        }
    })
}

/// A route verb journals each refusal, and a measured box marks its reader for the next
/// render.
fn repeatable(call: Stdlib) -> bool {
    use Stdlib::*;
    calls::pure(call)
        || matches!(
            call,
            T | Top | Stack | Depth | Params | SearchParam | Fragment | PerformanceNow
        )
}

/// A lone load in an ordinary binding cannot reuse its result. A load in
/// a callback, an arm or another derive can run again at the same site.
fn readers(plan: &Plan) -> Vec<Option<bool>> {
    use exact_plan::bytecode::instructions_of;
    let mut loads = alloc::vec![0u8; plan.derives.len()];
    plan.each_step_body(&mut |body| {
        for step in instructions_of(plan.code_at(body)).flatten() {
            if step.op == Opcode::LoadDerive {
                if let Some(n) = loads.get_mut(step.args[0] as usize) {
                    *n = n.saturating_add(1);
                }
            }
        }
    });
    for node in plan.nodes.iter().filter(|n| n.arm.is_none()) {
        for id in node.bindings.iter() {
            let code = plan.code_at(plan.binding(id).expr);
            let mut end = 0;
            for step in instructions_of(code).flatten() {
                if matches!(step.op, Opcode::Map | Opcode::Filter) {
                    end = end.max(step.args[0] as usize);
                } else if step.op == Opcode::LoadDerive && step.pc >= end {
                    if let Some(n @ 1) = loads.get_mut(step.args[0] as usize) {
                        *n = 0;
                    }
                }
            }
        }
    }
    loads
        .into_iter()
        .map(|n| (n == 0).then_some(false))
        .collect()
}

/// Whether a plan has a derive whose value readers can share.
pub fn shares(plan: &Plan) -> bool {
    plan.derives.iter().any(|d| d.unsettled)
        && readers(plan)
            .iter()
            .enumerate()
            .any(|(i, v)| v.is_none() && candidate(plan, i as u32))
}

#[cfg(exact_shared_derives)]
pub(crate) use cache::{read, Input};
#[cfg(exact_shared_derives)]
pub use cache::{Shareable, Shared};

#[cfg(not(exact_shared_derives))]
pub type Shared = ();

#[cfg(exact_shared_derives)]
mod cache {
    use super::*;
    use alloc::{collections::BTreeSet, rc::Rc};
    use core::cell::RefCell;

    /// Eligibility is fixed for the session, even when a guard changes its reads.
    #[derive(Default)]
    pub struct Shareable(RefCell<Vec<Option<bool>>>);

    impl Shareable {
        fn get(&self, plan: &Plan, derive: u32) -> bool {
            let mut found = self.0.borrow_mut();
            if found.is_empty() {
                *found = readers(plan);
            }
            *found[derive as usize].get_or_insert_with(|| candidate(plan, derive))
        }
    }

    /// A window observes the frame inputs actually read, including through another
    /// derive. Payload depths are relative to the reader during evaluation.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Input {
        Slot(SlotsId),
        Prop(u32),
        Item(u16),
        Index(u16),
        Bound(u16),
    }

    impl Fuel {
        pub(crate) fn record(&mut self, input: Input) {
            if let Some(reads) = &mut self.inputs {
                if !reads.contains(&input) {
                    reads.push(input);
                }
            }
        }
    }

    /// A derive's value with what its evaluation read and spent.
    struct Kept {
        value: Value,
        cells: BTreeSet<usize>,
        inputs: Vec<Input>,
        cut: u16,
        lists: usize,
        calls: usize,
        levels: usize,
    }

    /// The values one frame holds, in the order of their derives.
    #[derive(Default)]
    pub struct Shared(Vec<(u32, Rc<Kept>)>);

    impl Shared {
        fn find(&self, derive: u32) -> Result<usize, usize> {
            self.0.binary_search_by_key(&derive, |(id, _)| *id)
        }
    }

    /// Run `body`, or answer with the value an earlier reader of the same frame left. The
    /// reader subscribes to the same cells and spends the same steps either way.
    pub(crate) fn read(
        f: &mut Frame<'_>,
        derive: u32,
        region: Option<u32>,
        cut: u16,
        body: impl FnOnce(&mut Frame<'_>) -> Result<Value, Trap>,
    ) -> Result<Value, Trap> {
        if !f.scope.shareable().is_some_and(|s| s.get(f.plan, derive)) {
            return body(f);
        }
        if let Some(value) = kept(f, derive, region, cut) {
            return Ok(value);
        }
        let outer = f.fuel.inputs.replace(Vec::new());
        let (lists, calls) = (f.fuel.lists, f.fuel.calls);
        let deepest = core::mem::replace(&mut f.fuel.deepest, f.depth);
        let earlier = f.scope.reads().map(core::mem::take);
        let result = body(f);
        let mut cells = match (f.scope.reads(), earlier) {
            (Some(reads), Some(earlier)) => {
                let cells = core::mem::replace(reads, earlier);
                reads.extend(&cells);
                cells
            }
            _ => BTreeSet::new(),
        };
        let inputs = core::mem::replace(&mut f.fuel.inputs, outer).unwrap();
        let value = result?;
        for &input in &inputs {
            // Only a window subscribes to an owned slot. Replay it through the
            // next reader's scope instead of copying the window's subscription.
            if let Input::Slot(id) = input {
                cells.remove(&(id.0 as usize));
            }
            f.fuel.record(input);
        }
        let frame = region.filter(|_| !inputs.is_empty());
        let levels = f.fuel.deepest - f.depth;
        f.fuel.deepest = f.fuel.deepest.max(deepest);
        if region.is_none() && !inputs.is_empty() {
            return Ok(value);
        }
        let kept = Kept {
            value: value.clone(),
            cells,
            inputs,
            cut,
            lists: f.fuel.lists - lists,
            calls: f.fuel.calls - calls,
            levels,
        };
        if let Some(values) = f.scope.values(frame) {
            if let Err(at) = values.find(derive) {
                values.0.insert(at, (derive, Rc::new(kept)));
            }
        }
        Ok(value)
    }

    fn kept(f: &mut Frame<'_>, derive: u32, region: Option<u32>, cut: u16) -> Option<Value> {
        let mut find = |frame| {
            let values = f.scope.values(frame)?;
            Some(values.0[values.find(derive).ok()?].1.clone())
        };
        let kept = find(None).or_else(|| find(Some(region?)))?;
        // Past a limit the body runs, so the trap names the instruction that passed it.
        if f.depth + kept.levels > MAX_CALL_DEPTH
            || f.fuel.calls + kept.calls > MAX_CALLS
            || f.fuel.lists + kept.lists > MAX_LISTS
        {
            return None;
        }
        // Replay the same local reads through this reader's window and key observers.
        // The derive may have been filled by a reader at a different lexical depth.
        let depth = |d: u16| d.checked_sub(kept.cut)?.checked_add(cut);
        for &input in &kept.inputs {
            use Input::*;
            let input = match input {
                Slot(id) => {
                    f.scope.slot(id, 0).ok()?;
                    input
                }
                Prop(id) => {
                    f.scope.component_prop(f.plan, id, 0, f.depth).ok()??;
                    input
                }
                Item(d) => {
                    let d = depth(d)?;
                    f.scope.item(d, 0).ok()?;
                    Item(d)
                }
                Index(d) => {
                    let d = depth(d)?;
                    f.scope.index(d, 0).ok()?;
                    Index(d)
                }
                Bound(d) => {
                    let d = depth(d)?;
                    f.scope.bound(d, 0).ok()?;
                    Bound(d)
                }
            };
            f.fuel.record(input);
        }
        f.fuel.lists += kept.lists;
        f.fuel.calls += kept.calls;
        f.fuel.deepest = f.fuel.deepest.max(f.depth + kept.levels);
        if let Some(reads) = f.scope.reads() {
            reads.extend(&kept.cells);
        }
        Some(kept.value.clone())
    }
}
