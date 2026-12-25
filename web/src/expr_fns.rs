//! One JavaScript function for a `fn` that a page prints more than once.
//!
//! The plan holds every call expanded in place. The lowerer's note beside it says where each body
//! begins and ends, so equal bodies are found again here, printed once and called.
use super::{entry, lower_ops, Checked, Entry, Helpers, Scope};
use crate::plan::Plan;
use exact_plan::asm::Expansion;
use exact_plan::bytecode::Instruction;
use exact_plan::{Code, Opcode, Stdlib, TypeKind};
use std::collections::{BTreeMap, HashMap};

/// A body in the place where a call left it.
#[derive(Clone)]
pub(crate) struct Call {
    start: usize,
    pub(super) end: usize,
    /// The local or action parameter that holds each argument.
    args: Vec<(Opcode, u64)>,
    body: usize,
    /// No other call is around this one in the code that holds it.
    outer: bool,
}

/// A body whose parameters are its first locals and whose offsets start at zero.
struct Body {
    ops: Vec<Instruction>,
    params: Vec<TypeKind>,
    result: TypeKind,
    /// The calls inside it, in order of their starts, an outer one before those inside it.
    calls: Vec<Call>,
}

/// Every different body of the plan, the inner ones first, and the calls of each code.
#[derive(Default)]
pub(crate) struct Bodies {
    all: Vec<Body>,
    calls: HashMap<Box<[u8]>, Vec<Call>>,
}

/// What a page has printed: each function by its name.
pub(crate) type Printed = BTreeMap<String, Function>;

#[derive(Clone)]
pub(crate) struct Function {
    definition: String,
    helpers: Helpers,
    traps: bool,
    refuses: bool,
}

fn target(op: Opcode) -> bool {
    use Opcode::{Filter, Jump, JumpIfFalse, JumpIfNone, Map};
    matches!(op, Jump | JumpIfFalse | JumpIfNone | Map | Filter)
}

/// Whether an operation reads nothing but its operands.
fn closed(i: &Instruction) -> bool {
    use Opcode::*;
    match i.op {
        Number | Bool | Str | None | Some | Unit | Field | Record | List | Add | Concat | Sub
        | Mul | Div | Rem | Neg | Eq | Ne | Lt | Le | Gt | Ge | Not | Jump | JumpIfFalse
        | JumpIfNone | Unwrap | Pop | BindLocal | DropLocal | LoadLocal | CallFn | Map | Filter => {
            true
        }
        Call => Stdlib::from_wire(i.args[0] as u8)
            .is_some_and(|f| matches!(super::function(f), super::Disposition::Lowered(_))),
        _ => false,
    }
}

fn same(a: &Instruction, b: &Instruction) -> bool {
    (a.pc, a.op, a.args) == (b.pc, b.op, b.args) && a.number.to_bits() == b.number.to_bits()
}

impl Body {
    /// `ops` as a body of its own. `None` if it reads anything but its parameters.
    fn new(ops: &[Instruction], note: &Expansion, inner: &[Call]) -> Option<Self> {
        let arity = note.params.len() as u64;
        let param = |op, id| (note.params.iter()).position(|p| (p.0, u64::from(p.1)) == (op, id));
        let base = u64::from(note.locals);
        let start = note.start as usize;
        let read = |op: Opcode, id: u64| match param(op, id) {
            Some(param) => Some((Opcode::LoadLocal, param as u64)),
            None if op == Opcode::LoadLocal && id >= base => Some((op, arity + id - base)),
            None => None,
        };
        let mut body: Vec<_> = ops
            .iter()
            .map(|i| {
                let mut i = *i;
                if matches!(i.op, Opcode::LoadLocal | Opcode::LoadParam) {
                    (i.op, i.args[0]) = read(i.op, i.args[0])?;
                } else if target(i.op) {
                    i.args[0] -= start as u64;
                }
                i.pc -= start;
                closed(&i).then_some(i)
            })
            .collect::<Option<_>>()?;
        body.push(Instruction {
            pc: note.end as usize - start,
            op: Opcode::Return,
            args: [0; 3],
            number: 0.,
        });
        let calls = inner
            .iter()
            .map(|call| {
                let args = call.args.iter().map(|&(op, id)| read(op, id));
                Some(Call {
                    start: call.start - start,
                    end: call.end - start,
                    args: args.collect::<Option<_>>()?,
                    ..*call
                })
            })
            .collect::<Option<_>>()?;
        Some(Self {
            ops: body,
            params: note.params.iter().map(|p| p.2).collect(),
            result: note.result,
            calls: outer_first(calls),
        })
    }

    fn equals(&self, other: &Self) -> bool {
        (&self.params, self.result) == (&other.params, other.result)
            && self.ops.len() == other.ops.len()
            && self.ops.iter().zip(&other.ops).all(|(a, b)| same(a, b))
    }
}

/// Calls found in the order of their ends, put in the order of their starts.
fn outer_first(mut calls: Vec<Call>) -> Vec<Call> {
    calls.reverse();
    calls.sort_by_key(|call| (call.start, std::cmp::Reverse(call.end)));
    calls
}

impl Bodies {
    fn read(notes: &contract_lower::Expansions) -> Self {
        let mut bodies = Self::default();
        for (code, notes) in notes {
            let ops: Result<Vec<_>, _> = exact_plan::bytecode::instructions(code).collect();
            let Ok(ops) = ops else { continue };
            // A body is noted when it ends, so those inside it are the last ones found.
            let mut calls: Vec<Call> = Vec::new();
            for note in notes {
                let (start, end) = (note.start as usize, note.end as usize);
                let before = calls.iter().rposition(|call| call.start < start);
                let inner = before.map_or(0, |at| at + 1);
                let first = ops.partition_point(|i| i.pc < start);
                let last = ops.partition_point(|i| i.pc < end);
                let Some(body) = Body::new(&ops[first..last], note, &calls[inner..]) else {
                    continue;
                };
                calls[inner..]
                    .iter_mut()
                    .for_each(|call| call.outer = false);
                calls.push(Call {
                    outer: true,
                    start,
                    end,
                    args: note.params.iter().map(|p| (p.0, u64::from(p.1))).collect(),
                    body: bodies.intern(body),
                });
            }
            bodies
                .calls
                .insert(code.as_slice().into(), outer_first(calls));
        }
        bodies
    }

    fn intern(&mut self, body: Body) -> usize {
        let known = self.all.iter().position(|known| known.equals(&body));
        known.unwrap_or_else(|| {
            self.all.push(body);
            self.all.len() - 1
        })
    }
}

fn bodies<'a>(plan: &'a Plan) -> Option<&'a Bodies> {
    #[cfg(test)]
    if super::shared_fn_tests::IN_PLACE.get() {
        return None;
    }
    let notes = plan.expansions.filter(|notes| !notes.is_empty())?;
    Some(plan.facts.view.fns.get_or_init(|| Bodies::read(notes)))
}

/// Whether a page prints `code` as script: an expression over constants is only in its markup.
fn live(plan: &Plan, code: Code) -> bool {
    use Opcode::{LoadBound, LoadIndex, LoadItem, LoadParam, LoadSlot};
    plan.any_instruction(vec![code], |i| match i.op {
        LoadSlot => !crate::bindings::fixed_slot(plan, i.args[0] as u32),
        LoadParam | LoadItem | LoadIndex | LoadBound => true,
        op => crate::active::reads_request_state(op),
    })
}

/// The place of each shared body in the page's functions.
///
/// Sharing pays when the copies saved are longer than the function and its calls. An outer body
/// is decided before the ones inside it, because it settles how often those are printed.
fn selected<'a>(plan: &'a Plan) -> &'a [Option<usize>] {
    plan.facts.shared_fns.get_or_init(|| {
        let Some(bodies) = bodies(plan) else {
            return Vec::new();
        };
        let mut prints = vec![0usize; bodies.all.len()];
        for &code in &crate::active::reached(plan).codes {
            let calls = bodies.calls.get(plan.code(code));
            for call in calls
                .into_iter()
                .flatten()
                .filter(|call| call.outer && live(plan, code))
            {
                prints[call.body] += 1;
            }
        }
        // Measure each body with every call inside it printed as a call. The lengths and the
        // helpers that measuring selects stay out of the page.
        let probe = plan.selection();
        let _ = probe
            .facts
            .shared_fns
            .set((0..prints.len()).map(Some).collect());
        let ordered = crate::resource::transactional(plan);
        let mut selected = vec![None; prints.len()];
        let mut count = 0;
        for (id, body) in bodies.all.iter().enumerate().rev() {
            let uses = prints[id];
            if uses > 1 {
                let length = function(&probe, bodies, id, ordered).map_or(0, |(name, _)| {
                    probe.facts.printed_fns.borrow()[&name].definition.len()
                });
                let call = "f00(),".len() + 2 * body.params.len();
                let wrapper = "const f00=()=>;".len() + 2 * body.params.len();
                if (uses - 1) * length.saturating_sub(wrapper) > wrapper + uses * call {
                    selected[id] = Some(count);
                    count += 1;
                }
            }
            let copies = if selected[id].is_some() { 1 } else { uses };
            for call in body.calls.iter().filter(|call| call.outer) {
                prints[call.body] += copies;
            }
        }
        selected
    })
}

/// The function of a selected body, printed on its first use.
fn function(plan: &Plan, bodies: &Bodies, id: usize, ordered: bool) -> Option<(String, Function)> {
    let place = selected(plan).get(id).copied().flatten()?;
    let body = &bodies.all[id];
    let refuses = ordered
        && body
            .ops
            .iter()
            .any(|i| super::printer::ordered_instruction(plan, i));
    // A read that settles a refusal in place needs the checked body. Another read keeps its own.
    let name = format!("{}{place}", if refuses { "f" } else { "g" });
    if let Some(known) = plan.facts.printed_fns.borrow().get(&name) {
        return Some((name, known.clone()));
    }
    let params: Vec<_> = (b'a'..=b'z')
        .take(body.params.len())
        .map(char::from)
        .collect();
    if params.len() != body.params.len() {
        return None;
    }
    let locals = params.iter().zip(&body.params);
    let locals = locals
        .map(|(name, kind)| typed(name.to_string(), *kind))
        .collect();
    let scope = Scope {
        turns: ordered,
        ordered,
        shares_fns: true,
        ..Scope::default()
    };
    let helpers = plan.facts.expr_helpers.take();
    let mut traps = false;
    let code = Code { offset: 0, len: 0 };
    let printed = lower_ops(
        plan,
        code,
        &body.ops,
        &body.calls,
        locals,
        &scope,
        None,
        &mut traps,
        None,
    );
    let used = plan.facts.expr_helpers.get();
    plan.facts.expr_helpers.set(helpers.union(used));
    let js = printed.ok()?.js;
    let params: String = params
        .iter()
        .map(char::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let statements = js
        .strip_prefix("(()=>")
        .and_then(|js| js.strip_suffix(")()"));
    let js = statements.filter(|_| refuses).unwrap_or(&js);
    let function = Function {
        definition: format!("const {name}=({params})=>{js};"),
        helpers: used,
        traps,
        refuses,
    };
    let mut printed = plan.facts.printed_fns.borrow_mut();
    printed.insert(name.clone(), function.clone());
    Some((name, function))
}

fn typed(js: String, kind: TypeKind) -> Entry {
    use TypeKind::{Bool, Number, Option, String};
    Entry {
        option: kind == Option,
        scalar_text: matches!(kind, Bool | Number),
        bool_val: kind == Bool,
        ..entry(js, matches!(kind, Bool | Number | String))
    }
}

/// The calls that `code` holds, where `scope` prints them as calls.
pub(super) fn calls<'a>(plan: &'a Plan, code: Code, scope: &Scope) -> &'a [Call] {
    let analysis = scope.page
        || scope.alternatives
        || scope.string_choices
        || scope.finite_items
        || scope.optional_style
        || scope.root_background
        || scope.proof_kind.is_some()
        || scope.numeric_style.is_some()
        || scope.svg_length.is_some()
        || scope.swatch.is_some()
        || scope.credential_alternatives.is_some()
        || scope.budget.is_some()
        || scope.authored_data.enabled();
    if !scope.shares_fns || analysis {
        return &[];
    }
    let calls = bodies(plan).and_then(|bodies| bodies.calls.get(plan.code(code)));
    calls.map_or(&[], Vec::as_slice)
}

impl Call {
    /// The outermost call that starts at `pc` and that the page prints as a call.
    pub(super) fn at<'a>(plan: &Plan, calls: &'a [Self], pc: usize) -> Option<&'a Self> {
        let first = calls.partition_point(|call| call.start < pc);
        let mut here = calls[first..].iter().take_while(|call| call.start == pc);
        here.find(|call| selected(plan)[call.body].is_some())
    }

    /// The call as script, or `None` to print its body here: every argument is known, so the
    /// body folds, or one of them can only be read through its projection.
    pub(super) fn print(
        &self,
        plan: &Plan,
        locals: &[Entry],
        ordered: bool,
        traps: &mut bool,
    ) -> Checked<Option<(Entry, bool)>> {
        let mut args = Vec::with_capacity(self.args.len());
        for &(op, id) in &self.args {
            args.push(match op {
                Opcode::LoadLocal => locals.get(id as usize).ok_or("function argument")?.clone(),
                _ => entry(format!("p{id}"), false),
            });
        }
        if args.iter().all(|arg| arg.value.is_some())
            || args
                .iter()
                .any(|arg| arg.failure || arg.needs_resource_projection)
        {
            return Ok(None);
        }
        let bodies = bodies(plan).expect("a noted call");
        let Some((name, function)) = function(plan, bodies, self.body, ordered) else {
            return Ok(None);
        };
        *traps |= function.traps;
        let helpers = &plan.facts.expr_helpers;
        helpers.set(helpers.get().union(function.helpers));
        let args = crate::resource::comma(args.iter().map(|arg| arg.js.as_str()));
        let result = bodies.all[self.body].result;
        Ok(Some((
            typed(format!("{name}({args})"), result),
            function.refuses,
        )))
    }
}

/// The functions that `scripts` call, and those that they call in turn.
pub(crate) fn definitions(plan: &Plan, scripts: &[&str]) -> String {
    let printed = plan.facts.printed_fns.borrow();
    let mut definitions = BTreeMap::new();
    let mut pending: Vec<&str> = scripts.to_vec();
    while let Some(script) = pending.pop() {
        for (name, function) in printed.iter() {
            let called = |(at, _): (usize, _)| {
                let before = script[..at].chars().next_back();
                !before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '.'))
            };
            if !definitions.contains_key(name)
                && script.match_indices(&format!("{name}(")).any(called)
            {
                definitions.insert(name, function.definition.as_str());
                pending.push(&function.definition);
            }
        }
    }
    definitions.into_values().collect()
}
