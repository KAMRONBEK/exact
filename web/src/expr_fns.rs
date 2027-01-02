//! One JavaScript function for a `fn` that a page prints more than once.
//!
//! The plan holds every call expanded in place. The lowerer's note beside it says where each body
//! begins and ends, so equal bodies are found again here, printed once and called.
//!
//! A long constant list that several `map`s or `filter`s read is printed once too, and named.
use super::printer::list_work;
use super::{entry, lower_ops, Checked, Entry, Helpers, Scope};
use crate::plan::Plan;
use exact_plan::asm::Expansion;
use exact_plan::bytecode::Instruction;
use exact_plan::{Code, Opcode, Stdlib, TypeKind, TypesId};
use std::cell::LazyCell;
use std::collections::{BTreeMap, HashMap, HashSet};

/// A body in the place where a call left it.
#[derive(Clone)]
pub(crate) struct Call {
    pub(super) start: usize,
    pub(super) end: usize,
    /// The local or action parameter that holds each argument.
    args: Vec<(Opcode, u64)>,
    body: usize,
    /// No other call is around this one in the code that holds it.
    outer: bool,
    encodes_segment: bool,
}

/// A body whose parameters are its first locals and whose offsets start at zero.
struct Body {
    ops: Vec<Instruction>,
    params: Vec<TypeKind>,
    result: TypeKind,
    push_work: bool,
    /// The calls inside it, in order of their starts, an outer one before those inside it.
    calls: Vec<Call>,
}

/// Every different body of the plan, the inner ones first, and the calls of each code.
#[derive(Default)]
pub(crate) struct Bodies {
    all: Vec<Body>,
    calls: HashMap<Box<[u8]>, Vec<Call>>,
}

/// What a page has printed: each function and shared list by its name.
pub(crate) type Printed = BTreeMap<String, Function>;

pub(crate) struct Function {
    #[cfg(not(test))]
    pub(super) definition: String,
    #[cfg(test)]
    pub(super) definition: super::shared_fn_tests::Definition,
    effects: Effects,
}

#[derive(Clone, Copy, Default)]
struct Effects {
    helpers: Helpers,
    traps: bool,
    refuses: bool,
}

fn literal(definition: String) -> Function {
    Function {
        definition: definition.into(),
        effects: Effects::default(),
    }
}

/// Keep the definition of `name`, which the page writes if its script calls it.
pub(super) fn declare(plan: &Plan, name: &str, definition: String) {
    let mut printed = plan.facts.printed_fns.borrow_mut();
    printed.insert(name.to_owned(), literal(definition));
}

/// Whether the operand of `op` is a place in the code.
pub(crate) fn target(op: Opcode) -> bool {
    use Opcode::{Filter, Jump, JumpIfFalse, JumpIfNone, Map};
    matches!(op, Jump | JumpIfFalse | JumpIfNone | Map | Filter)
}

/// Whether an operation reads nothing but its operands.
fn closed(i: &Instruction, push: bool) -> bool {
    use Opcode::*;
    match i.op {
        Number | Bool | Str | None | Some | Unit | Field | Record | List | Add | Concat | Sub
        | Mul | Div | Rem | Neg | Eq | Ne | Lt | Le | Gt | Ge | Not | Jump | JumpIfFalse
        | JumpIfNone | Unwrap | Pop | BindLocal | DropLocal | LoadLocal | CallFn | Map | Filter => {
            true
        }
        Call => Stdlib::from_wire(i.args[0] as u8).is_some_and(|f| {
            matches!(f, Stdlib::EncodeRouteSegment | Stdlib::Stack | Stdlib::Top)
                || push && crate::routes::moves_router(f)
                || matches!(super::function(f), super::Disposition::Lowered(_))
        }),
        _ => false,
    }
}

fn calls_stdlib(ops: &[Instruction], f: Stdlib) -> bool {
    ops.iter()
        .any(|i| i.op == Opcode::Call && i.args[0] == f as u64)
}

// Converting a field keeps the segment check unless a jump supplies another operand.
fn converts_input(ops: &[Instruction]) -> bool {
    let joins = LazyCell::new(|| {
        ops.iter()
            .filter(|i| target(i.op))
            .map(|i| i.args[0])
            .collect::<HashSet<_>>()
    });
    ops.iter().enumerate().any(|(at, i)| {
        i.op == Opcode::Call
            && i.args[0] == Stdlib::ToString as u64
            && (at == 0 || ops[at - 1].op != Opcode::Field || joins.contains(&(i.pc as u64)))
    })
}

impl Body {
    /// `ops` as a body of its own. `None` if it reads anything but its parameters.
    fn new(ops: &[Instruction], note: &Expansion, inner: &[Call], push: bool) -> Option<Self> {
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
                closed(&i, push).then_some(i)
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
            push_work: false,
            calls: outer_first(calls),
        })
    }

    fn compare(&self, other: &Self) -> std::cmp::Ordering {
        // Compare the end first. Many functions start by reading the same parameters.
        let key = |i: &Instruction| (i.op as u8, i.args, i.number.to_bits(), i.pc);
        let left = self.ops.iter().rev().map(key);
        let right = other.ops.iter().rev().map(key);
        (self.ops.len(), self.result, &self.params, self.push_work)
            .cmp(&(
                other.ops.len(),
                other.result,
                &other.params,
                other.push_work,
            ))
            .then_with(|| left.cmp(right))
    }

    /// A declared number or bool can come from an unchecked record field. Conversely,
    /// a string may already be the bounded spelling of a checked number or bool.
    fn needs_caller_for_segment(&self, index: usize, arg: Option<&Entry>) -> bool {
        arg.is_some_and(|a| a.number_text || a.bool_text)
            || matches!(self.params[index], TypeKind::Number | TypeKind::Bool)
                && !arg.is_some_and(|a| a.scalar_text)
                && converts_input(&self.ops)
    }
}

/// Calls found in the order of their ends, put in the order of their starts.
fn outer_first(mut calls: Vec<Call>) -> Vec<Call> {
    calls.reverse();
    calls.sort_by_key(|call| (call.start, std::cmp::Reverse(call.end)));
    calls
}

impl Bodies {
    fn read(plan: &Plan, notes: &contract_lower::Expansions) -> Self {
        let mut bodies = Self::default();
        let actions = LazyCell::new(|| {
            plan.actions
                .iter()
                .map(|a| plan.code(a.body))
                .collect::<HashSet<_>>()
        });
        // Compare by body but assign numbers in discovery order. A caller needs the
        // numbers of its callees before the page decides which functions to share.
        let mut index = Vec::new();
        for (code, notes) in notes {
            let ops: Result<Vec<_>, _> = exact_plan::bytecode::instructions(code).collect();
            let Ok(ops) = ops else { continue };
            let action = LazyCell::new(|| actions.contains(code.as_slice()));
            let counted = LazyCell::new(|| ops.iter().any(super::printer::joins_lists));
            // A body is noted when it ends, so those inside it are the last ones found.
            let mut calls: Vec<Call> = Vec::new();
            for note in notes {
                let (start, end) = (note.start as usize, note.end as usize);
                let before = calls.iter().rposition(|call| call.start < start);
                let inner = before.map_or(0, |at| at + 1);
                let first = ops.partition_point(|i| i.pc < start);
                let last = ops.partition_point(|i| i.pc < end);
                let slice = &ops[first..last];
                let encodes_segment = calls_stdlib(slice, Stdlib::EncodeRouteSegment);
                // Only count pushes in actions. A view can preview the same
                // move but must print it inline outside the action's checks.
                let push = encodes_segment
                    && note.result == TypeKind::Record
                    && calls_stdlib(slice, Stdlib::Push)
                    && *action;
                // A function can compare a path and return an unchecked field.
                // Sharing it would let typed() certify the field from its declared type.
                if encodes_segment && note.result != TypeKind::String && !push {
                    continue;
                }
                let Some(mut body) = Body::new(slice, note, &calls[inner..], push) else {
                    continue;
                };
                // A push that spends list steps takes the action's counter.
                // Count calls with and without that parameter separately.
                if push && *counted {
                    body.push_work = list_work(slice);
                }
                calls[inner..]
                    .iter_mut()
                    .for_each(|call| call.outer = false);
                calls.push(Call {
                    outer: true,
                    encodes_segment,
                    start,
                    end,
                    args: note.params.iter().map(|p| (p.0, u64::from(p.1))).collect(),
                    body: bodies.intern(body, &mut index),
                });
            }
            bodies
                .calls
                .insert(code.as_slice().into(), outer_first(calls));
        }
        bodies
    }

    fn intern(&mut self, body: Body, index: &mut Vec<usize>) -> usize {
        match index.binary_search_by(|&id| self.all[id].compare(&body)) {
            Ok(at) => index[at],
            Err(at) => {
                let id = self.all.len();
                index.insert(at, id);
                self.all.push(body);
                id
            }
        }
    }
}

fn bodies<'a>(plan: &'a Plan) -> Option<&'a Bodies> {
    #[cfg(test)]
    if super::shared_fn_tests::IN_PLACE.get() {
        return None;
    }
    let notes = plan.expansions.filter(|notes| !notes.is_empty())?;
    let fns = &plan.facts.view.fns;
    Some(fns.get_or_init(|| Bodies::read(plan, notes)))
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

/// An interpolated segment can keep a call inline. Count only the calls that
/// survive in the probe, where each function's number is its body index.
fn count_calls(plan: &Plan, probe: &Plan, code: Code, calls: &[Call], prints: &mut [usize]) {
    let mut uses = HashMap::new();
    let mut interpolates = false;
    let mut depth = 0;
    let last = calls.iter().rfind(|c| c.outer && c.encodes_segment);
    if let Some(last) = last {
        // Text made after the last route builder cannot reach it. Visit each derive in full.
        let mut end = Some(last.end);
        crate::active::visit(plan, vec![code], |ops, _| {
            let prefix = end
                .take()
                .map_or(ops, |end| &ops[..ops.partition_point(|i| i.pc < end)]);
            interpolates |= calls_stdlib(prefix, Stdlib::ToString);
            for i in ops {
                if matches!(
                    i.op,
                    Opcode::LoadItem | Opcode::LoadIndex | Opcode::LoadBound
                ) {
                    depth = depth.max(i.args[0] as usize + 1);
                }
            }
        });
    }
    if interpolates {
        // The probe needs names for row and match bindings, but prints none of them.
        let scope = Scope {
            shares_fns: true,
            frames: vec![(Some("v".into()), Some("i".into()), false, None); depth],
            ..Scope::default()
        };
        if let Ok(js) = super::lower(probe, code, &scope) {
            for id in shared_calls(&js).filter_map(|name| name[1..].parse::<usize>().ok()) {
                *uses.entry(id).or_insert(0usize) += 1;
            }
        }
    }
    // An inline wrapper can expose a nested address builder.
    for call in calls {
        if interpolates && call.encodes_segment {
            let Some(n) = uses.get_mut(&call.body).filter(|n| **n > 0) else {
                continue;
            };
            *n -= 1;
        } else if !call.outer {
            continue;
        }
        prints[call.body] += 1;
    }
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
        // Measure each body with every call inside it printed as a call. The lengths and the
        // helpers that measuring selects stay out of the page.
        // Counting calls lowers entire actions, including commands that need grants.
        let probe = plan.route_selection(false);
        let all = (0..prints.len()).map(Some).collect();
        let _ = probe.facts.shared_fns.set(all);
        let _ = probe.facts.shared_lists.set(Vec::new());
        let ordered = crate::resource::transactional(plan);
        let _ = probe.facts.transactional.set(ordered);
        probe.facts.derive_cache.set(plan.facts.derive_cache.get());
        for &code in &crate::active::reached(plan).codes {
            let Some(calls) = bodies.calls.get(plan.code(code)) else {
                continue;
            };
            if !calls.is_empty() && live(plan, code) {
                count_calls(plan, &probe, code, calls, &mut prints);
            }
        }
        let mut selected = vec![None; prints.len()];
        let mut count = 0;
        for (id, body) in bodies.all.iter().enumerate().rev() {
            let uses = prints[id];
            // A call without arguments is always printed in place.
            if uses > 1 && !body.params.is_empty() {
                let length = function(&probe, bodies, id, ordered, body.push_work)
                    .map_or(0, |(_, bytes, _)| bytes);
                let args = 2 * body.params.len() + counter(body.push_work).len();
                let call = "f00(),".len() + args;
                let wrapper = "const f00=()=>;".len() + args;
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

fn counter(counted: bool) -> &'static str {
    if counted {
        "$step,"
    } else {
        ""
    }
}

/// Keep the definition in the page. Calls need only its name, length and effects.
fn function(
    plan: &Plan,
    bodies: &Bodies,
    id: usize,
    ordered: bool,
    counted: bool,
) -> Option<(String, usize, Effects)> {
    let place = selected(plan).get(id).copied().flatten()?;
    let body = &bodies.all[id];
    let refuses = counted
        || ordered
            && body
                .ops
                .iter()
                .any(|i| super::printer::ordered_instruction(plan, i));
    // A counted action supplies its own counter. Reserve a leading zero for that signature.
    let name = match (counted, refuses) {
        (true, _) => format!("f0{place}"),
        (_, true) => format!("f{place}"),
        _ => format!("g{place}"),
    };
    if let Some(known) = plan.facts.printed_fns.borrow().get(&name) {
        return Some((name, known.definition.len(), known.effects));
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
        inherits_steps: counted,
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
    let counters = counter(counted);
    let definition = format!("const {name}=({counters}{params})=>{js};");
    let bytes = definition.len();
    let effects = Effects {
        helpers: used,
        traps,
        refuses,
    };
    let function = Function {
        definition: definition.into(),
        effects,
    };
    let mut printed = plan.facts.printed_fns.borrow_mut();
    printed.insert(name.clone(), function);
    Some((name, bytes, effects))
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

/// Whether `scope` is running an analysis/probe pass rather than emitting page script.
pub(super) fn is_analysis(scope: &Scope) -> bool {
    scope.page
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
        || scope.authored_data.enabled()
}

/// Whether `scope` prints script that can read the page's shared functions and lists.
pub(super) fn shares(scope: &Scope) -> bool {
    scope.shares_fns && !is_analysis(scope)
}

/// The calls that `code` holds, where `scope` prints them as calls.
pub(super) fn calls<'a>(plan: &'a Plan, code: Code, scope: &Scope) -> &'a [Call] {
    if !shares(scope) {
        return &[];
    }
    let calls = bodies(plan).and_then(|bodies| bodies.calls.get(plan.code(code)));
    calls.map_or(&[], Vec::as_slice)
}

impl Call {
    /// The outermost call that starts at `pc` and that the page prints as a call.
    pub(super) fn at<'a>(plan: &Plan, calls: &mut &'a [Self], pc: usize) -> Option<&'a Self> {
        while let Some((call, rest)) = calls.split_first() {
            if call.start > pc {
                break;
            }
            *calls = rest;
            if call.start == pc && selected(plan)[call.body].is_some() {
                return Some(call);
            }
        }
        None
    }

    /// The call as script, or `None` to print its body here: every argument is known, so the
    /// body folds, or one of them can only be read through its projection.
    pub(super) fn print(
        &self,
        plan: &Plan,
        locals: &[Entry],
        ordered: bool,
        counted: bool,
        traps: &mut bool,
    ) -> Checked<Option<(Entry, bool)>> {
        use std::fmt::Write;
        let bodies = bodies(plan).expect("a noted call");
        let body = &bodies.all[self.body];
        // A router move must stay in the order of the caller's checks.
        if self.encodes_segment && body.result == TypeKind::Record && !ordered {
            return Ok(None);
        }
        let mut args = String::new();
        let mut known = true;
        let mut projected = false;
        for (index, &(op, id)) in self.args.iter().enumerate() {
            if index != 0 {
                args.push(',');
            }
            let arg = if op == Opcode::LoadLocal {
                let local = locals.get(id as usize).ok_or("function argument")?;
                known &= local.value.is_some();
                projected |= local.failure || local.needs_resource_projection;
                args.push_str(&local.js);
                Some(local)
            } else {
                known = false;
                write!(args, "p{id}").unwrap();
                None
            };
            if self.encodes_segment && body.needs_caller_for_segment(index, arg) {
                return Ok(None);
            }
        }
        if known || projected {
            return Ok(None);
        }
        // The expanded body includes nested calls and all their list operations.
        let counted = counted && list_work(&body.ops);
        let Some((name, _, effects)) = function(plan, bodies, self.body, ordered, counted) else {
            return Ok(None);
        };
        *traps |= effects.traps;
        let helpers = &plan.facts.expr_helpers;
        helpers.set(helpers.get().union(effects.helpers));
        Ok(Some((
            typed(format!("{name}({}{args})", counter(counted)), body.result),
            effects.refuses,
        )))
    }
}

/// The operations of a constant list, without their places in the code.
pub(crate) type ConstantList = Vec<(Opcode, [u64; 3], u64)>;

/// A shorter list stays where it is read, because naming it saves too little.
const SHARED_LIST_BYTES: usize = 128;

/// The list that the operation at `at` completes, if a `map` or `filter` reads it next and
/// nothing in it depends on the page.
fn constant_list(
    plan: &Plan,
    ops: &[Instruction],
    at: usize,
    checks: bool,
) -> Option<ConstantList> {
    use Opcode::{Bool, Filter, List, Map, Number, Record, Some as Present, Str};
    if ops[at].op != List || !matches!(ops.get(at + 1)?.op, Map | Filter) {
        return None;
    }
    let mut start = at + 1;
    let mut missing = 1;
    while missing > 0 {
        start = start.checked_sub(1)?;
        let i = &ops[start];
        missing += match i.op {
            Number | Bool | Str | Opcode::None => 0,
            Present => 1,
            Record => plan.type_(TypesId(i.args[0] as u32)).fields.len as usize,
            // A checked inner list can become a local variable in the reader.
            List if start == at || !checks || !super::printer::can_refuse(plan, i) => {
                i.args[0] as usize
            }
            _ => return None,
        };
        missing -= 1;
    }
    // A branch or a callback that ends inside supplies one of the items.
    let inside = ops[start].pc + 1..=ops[at].pc;
    let joins = |i: &Instruction| target(i.op) && inside.contains(&(i.args[0] as usize));
    if ops[..start].iter().any(joins) {
        return None;
    }
    let list = ops[start..=at].iter();
    Some(list.map(|i| (i.op, i.args, i.number.to_bits())).collect())
}

/// The lists that the page's script reads in more than one place. It is settled before any of
/// them is printed, because a page records places in its script while it prints it.
fn shared_lists<'a>(plan: &'a Plan) -> &'a [ConstantList] {
    plan.facts.shared_lists.get_or_init(|| {
        let mut found: Vec<(ConstantList, usize)> = Vec::new();
        let mut count = |ops: &[Instruction], mut calls: &[Call]| {
            let mut called = 0;
            for (at, i) in ops.iter().enumerate() {
                if i.pc < called {
                    continue;
                }
                if let Some(call) = Call::at(plan, &mut calls, i.pc) {
                    called = call.end;
                } else if let Some(list) = constant_list(plan, ops, at, false) {
                    match found.iter_mut().find(|(known, _)| *known == list) {
                        Some((_, uses)) => *uses += 1,
                        None => found.push((list, 1)),
                    }
                }
            }
        };
        let bodies = bodies(plan);
        for &code in &crate::active::reached(plan).codes {
            if live(plan, code) {
                let ops = exact_plan::bytecode::instructions(plan.code(code));
                let ops: Vec<_> = ops.map(Result::unwrap).collect();
                let calls = bodies.and_then(|bodies| bodies.calls.get(plan.code(code)));
                count(&ops, calls.map_or(&[], Vec::as_slice));
            }
        }
        let selected = selected(plan).iter().enumerate();
        for (id, _) in selected.filter(|(_, place)| place.is_some()) {
            let body = &bodies.expect("a shared body").all[id];
            count(&body.ops, &body.calls);
        }
        let shared = found.into_iter().filter(|(_, uses)| *uses > 1);
        shared.map(|(list, _)| list).collect()
    })
}

/// `js`, the list or record that the operation at `at` builds, or the name of the shared list
/// that it is.
pub(super) fn shared_list(
    plan: &Plan,
    scope: &Scope,
    ops: &[Instruction],
    at: usize,
    js: String,
) -> String {
    if js.len() < SHARED_LIST_BYTES || !shares(scope) {
        return js;
    }
    // Readers of the same table can disagree on whether to check its items.
    // On a page without turns, every reader prints the literal.
    let checks =
        scope.turns || scope.inherits_steps || plan.facts.transactional.get() != Some(&false);
    let place = constant_list(plan, ops, at, checks)
        .and_then(|list| shared_lists(plan).iter().position(|known| *known == list));
    let Some(place) = place else {
        return js;
    };
    let name = format!("$list{place}");
    let mut printed = plan.facts.printed_fns.borrow_mut();
    printed
        .entry(name.clone())
        .or_insert_with(|| literal(format!("const {name}={js};")));
    name
}

/// Each `$listN` in `script`.
fn list_names(script: &str) -> impl Iterator<Item = &str> {
    script.match_indices("$list").filter_map(|(at, prefix)| {
        let name = &script[at..];
        let digits = name[prefix.len()..].bytes().take_while(u8::is_ascii_digit);
        let digits = digits.count();
        (digits > 0).then(|| &name[..prefix.len() + digits])
    })
}

/// A shared call is `fN(` or `gN(` with a decimal index. Skip property names
/// and suffixes of longer identifiers.
fn shared_calls(script: &str) -> impl Iterator<Item = &str> {
    script.match_indices('(').filter_map(|(end, _)| {
        let left = &script[..end];
        let head = left.trim_end_matches(|c: char| c.is_ascii_digit());
        let before = head.strip_suffix(['f', 'g'])?;
        let joined =
            before.ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '.'));
        (!joined && head.len() < end).then_some(&left[before.len()..])
    })
}

/// Return `true` iff `ident` is a valid interned const-table binding (`$ct_<hex>` or
/// `$ct_<hex>_<digits>`).
fn is_const_table_ident(ident: &str) -> bool {
    let Some(rest) = ident.strip_prefix("$ct_") else {
        return false;
    };
    let mut parts = rest.split('_');
    let Some(hex) = parts.next() else {
        return false;
    };
    if hex.len() != 12 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    match (parts.next(), parts.next()) {
        (None, _) => true,
        (Some(suffix), None) => !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()),
        _ => false,
    }
}

/// Visit every non-string, non-comment JS code span `(start, end)` in `script`, skipping
/// single/double-quoted strings, regex literals, line/block comments, and template literal text
/// while descending into `${...}` interpolations with balanced brace tracking.
pub(crate) fn scan_js_code(script: &str, mut on_span: impl FnMut(usize, usize)) {
    let bytes = script.as_bytes();
    let mut i = 0usize;
    let mut span_start = 0usize;
    let mut tmpl_braces: Vec<usize> = Vec::new();
    let flush = |start: usize, end: usize, cb: &mut dyn FnMut(usize, usize)| {
        if end > start {
            cb(start, end);
        }
    };
    let skip_template_text = |i: &mut usize, tmpl_braces: &mut Vec<usize>| {
        while *i < bytes.len() {
            if bytes[*i] == b'\\' {
                *i = (*i + 2).min(bytes.len());
            } else if bytes[*i] == b'`' {
                *i += 1;
                break;
            } else if bytes[*i] == b'$' && *i + 1 < bytes.len() && bytes[*i + 1] == b'{' {
                tmpl_braces.push(0);
                *i += 2;
                break;
            } else {
                *i += 1;
            }
        }
    };
    while i < bytes.len() {
        match bytes[i] {
            b'"' | b'\'' => {
                flush(span_start, i, &mut on_span);
                let quote = bytes[i];
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i = (i + 2).min(bytes.len());
                    } else if bytes[i] == quote {
                        i += 1;
                        break;
                    } else {
                        i += 1;
                    }
                }
                span_start = i;
                continue;
            }
            b'`' => {
                flush(span_start, i, &mut on_span);
                i += 1;
                skip_template_text(&mut i, &mut tmpl_braces);
                span_start = i;
                continue;
            }
            b'{' if !tmpl_braces.is_empty() => {
                *tmpl_braces.last_mut().unwrap() += 1;
                i += 1;
                continue;
            }
            b'}' if !tmpl_braces.is_empty() => {
                let depth = tmpl_braces.last_mut().unwrap();
                if *depth > 0 {
                    *depth -= 1;
                    i += 1;
                    continue;
                }
                flush(span_start, i, &mut on_span);
                tmpl_braces.pop();
                i += 1;
                skip_template_text(&mut i, &mut tmpl_braces);
                span_start = i;
                continue;
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => {
                flush(span_start, i, &mut on_span);
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                span_start = i;
                continue;
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                flush(span_start, i, &mut on_span);
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
                span_start = i;
                continue;
            }
            b'/' => {
                // Skip JS regex literals (e.g. `/[!'()*]/g`) so quotes inside regex classes
                // never desync string-literal scanning across the rest of the script.
                let mut p = i;
                while p > 0 && bytes[p - 1].is_ascii_whitespace() {
                    p -= 1;
                }
                let regex_prev = p == 0 || {
                    let prev = bytes[p - 1];
                    if matches!(
                        prev,
                        b'(' | b','
                            | b'='
                            | b':'
                            | b'['
                            | b'!'
                            | b'&'
                            | b'|'
                            | b'?'
                            | b'{'
                            | b'}'
                            | b';'
                            | b'~'
                            | b'^'
                            | b'+'
                            | b'-'
                            | b'*'
                            | b'%'
                            | b'<'
                            | b'>'
                    ) {
                        true
                    } else if prev.is_ascii_alphabetic() {
                        let mut w = p;
                        while w > 0
                            && (bytes[w - 1].is_ascii_alphanumeric()
                                || matches!(bytes[w - 1], b'_' | b'$'))
                        {
                            w -= 1;
                        }
                        matches!(
                            &script[w..p],
                            "return"
                                | "case"
                                | "throw"
                                | "in"
                                | "of"
                                | "typeof"
                                | "void"
                                | "delete"
                                | "new"
                                | "else"
                                | "do"
                        )
                    } else {
                        false
                    }
                };
                if regex_prev {
                    let mut j = i + 1;
                    let mut in_class = false;
                    let mut closed = false;
                    while j < bytes.len() && bytes[j] != b'\n' {
                        match bytes[j] {
                            b'\\' => j = (j + 2).min(bytes.len()),
                            b'[' => {
                                in_class = true;
                                j += 1;
                            }
                            b']' => {
                                in_class = false;
                                j += 1;
                            }
                            b'/' if !in_class => {
                                j += 1;
                                closed = true;
                                break;
                            }
                            _ => j += 1,
                        }
                    }
                    if closed {
                        flush(span_start, i, &mut on_span);
                        while j < bytes.len() && bytes[j].is_ascii_alphabetic() {
                            j += 1;
                        }
                        i = j;
                        span_start = i;
                        continue;
                    }
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    flush(span_start, bytes.len(), &mut on_span);
}

/// Verify that `raw_js` is a closed JS literal whose only identifiers outside string literals
/// are `null`, `true`, `false`, or `$ct_<hex>`. Prevents hoisted top-level `const $ct_*`
/// declarations from ever capturing a function-local variable (e.g. `l0`, `l10`, `$v1`).
pub(super) fn is_closed_const_literal(raw_js: &str) -> bool {
    if raw_js.is_empty() {
        return false;
    }
    let bytes = raw_js.as_bytes();
    let mut ok = true;
    scan_js_code(raw_js, |start, end| {
        if !ok {
            return;
        }
        let mut i = start;
        while i < end {
            let b = bytes[i];
            if b.is_ascii_digit() {
                i += 1;
                while i < end && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                    i += 1;
                }
                if i < end && matches!(bytes[i], b'e' | b'E') {
                    let mut j = i + 1;
                    if j < end && matches!(bytes[j], b'+' | b'-') {
                        j += 1;
                    }
                    if j < end && bytes[j].is_ascii_digit() {
                        i = j + 1;
                        while i < end && bytes[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                }
                continue;
            }
            if b.is_ascii_alphabetic() || matches!(b, b'_' | b'$') || !b.is_ascii() {
                let mut j = i;
                while j < end {
                    let ch = raw_js[j..end].chars().next().unwrap();
                    if ch.is_alphanumeric() || matches!(ch, '_' | '$') {
                        j += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                let ident = &raw_js[i..j];
                if !matches!(ident, "null" | "true" | "false") && !is_const_table_ident(ident) {
                    ok = false;
                    return;
                }
                i = j;
                continue;
            }
            i += 1;
        }
    });
    ok
}

/// Intern a closed JS string/list/record literal under a deterministic `$ct_<12hex>` binding
/// stored in `plan.facts.printed_fns`, probing `_1`, `_2`, ... on hash collision.
pub(super) fn intern_const_table(plan: &Plan, literal_js: &str) -> String {
    #[cfg(test)]
    if super::shared_fn_tests::IN_PLACE.get() {
        return literal_js.to_owned();
    }
    if !is_closed_const_literal(literal_js) {
        return literal_js.to_owned();
    }
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(literal_js.as_bytes());
    let base = format!(
        "$ct_{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3], digest[4], digest[5]
    );
    let mut printed = plan.facts.printed_fns.borrow_mut();
    for suffix in 0usize.. {
        let name = if suffix == 0 {
            base.clone()
        } else {
            format!("{base}_{suffix}")
        };
        let def = format!("const {name}={literal_js};");
        match printed.get(&name) {
            Some(existing) if existing.definition.as_str() == def => {
                return name;
            }
            Some(_) => continue,
            None => {
                printed.insert(name.clone(), literal(def));
                return name;
            }
        }
    }
    unreachable!()
}

pub(crate) fn shared_string(plan: &Plan, name: &str) -> Option<String> {
    if !name.starts_with("$ct_") {
        return None;
    }
    let printed = plan.facts.printed_fns.borrow();
    let (_, rhs) = printed.get(name)?.definition.split_once('=')?;
    let literal = rhs.strip_suffix(';')?;
    literal.starts_with('"').then(|| literal.to_owned())
}

/// `script` with every shared literal written in its place.
pub(crate) fn unshared(plan: &Plan, script: &str) -> String {
    fn written(printed: &BTreeMap<String, Function>, script: &str) -> String {
        let mut literals = HashMap::new();
        for_each_const_table_ident(script, |_, name| {
            let Some((name, function)) = printed.get_key_value(name) else {
                return;
            };
            let (_, value) = function.definition.split_once('=').unwrap();
            literals.insert(name.as_str(), written(printed, value.trim_end_matches(';')));
        });
        expand(script, &literals, |_, _| {})
    }
    written(&plan.facts.printed_fns.borrow(), script)
}

/// The size of `script` where its literals are written in place. A name hides the size of its
/// literal, so a choice to write code more than once cannot go by the names.
pub(crate) fn written_len(plan: &Plan, script: &str) -> usize {
    unshared(plan, script).len()
}

/// Visit every `$ct_...` identifier token outside JS strings/comments/regexes in `script`.
fn for_each_const_table_ident<'a>(script: &'a str, mut on_hit: impl FnMut(usize, &'a str)) {
    if !script.contains("$ct_") {
        return;
    }
    let bytes = script.as_bytes();
    scan_js_code(script, |start, end| {
        let mut i = start;
        while i + 4 <= end {
            if &bytes[i..i + 4] == b"$ct_" {
                let before_ok = i == 0
                    || !script[..i]
                        .chars()
                        .next_back()
                        .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '.'));
                if before_ok {
                    let mut j = i + 4;
                    while j < end && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                        j += 1;
                    }
                    if is_const_table_ident(&script[i..j])
                        && !script[j..]
                            .starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '$'))
                    {
                        on_hit(i, &script[i..j]);
                        i = j;
                        continue;
                    }
                }
            }
            i += 1;
        }
    });
}

/// Rewrite in one pass so a page with many uses only copies its text once.
fn expand(
    script: &str,
    literals: &HashMap<&str, String>,
    mut record: impl FnMut(usize, usize),
) -> String {
    if literals.is_empty() || !script.contains("$ct_") {
        return script.to_owned();
    }
    let mut out = String::with_capacity(script.len());
    let mut start = 0;
    for_each_const_table_ident(script, |at, name| {
        if let Some(value) = literals.get(name) {
            out.push_str(&script[start..at]);
            out.push_str(value);
            start = at + name.len();
            record(start, out.len());
        }
    });
    out.push_str(&script[start..]);
    out
}

/// Positions point between tokens. Only substitutions ending before a
/// position contribute to the change in its byte offset.
pub(crate) struct LiteralExpansion<'a> {
    ends: Vec<(usize, usize)>,
    literals: HashMap<&'a str, String>,
}

impl LiteralExpansion<'_> {
    pub fn position(&self, at: usize) -> usize {
        let count = self.ends.partition_point(|&(end, _)| end <= at);
        match self.ends[..count].last() {
            Some(&(before, after)) => after + (at - before),
            None => at,
        }
    }

    pub fn rewrite(&self, script: &mut String) {
        if script.contains("$ct_") {
            *script = expand(script, &self.literals, |_, _| {});
        }
    }
}

/// The bytes that a shared constant has to save. Compression removes most of a repeated literal
/// but not a declaration, so a smaller saving can make the compressed page larger.
const GAIN: usize = 64;

pub(crate) fn definitions(
    plan: &Plan,
    script: &mut String,
    adjust: impl FnOnce(&LiteralExpansion),
) -> String {
    let printed = plan.facts.printed_fns.borrow();
    if printed.is_empty() {
        return String::new();
    }
    let mut pending = vec![script.as_str()];
    let mut definitions = BTreeMap::new();
    let mut counts = HashMap::new();
    while let Some(script) = pending.pop() {
        let mut visit = |name: &str| {
            let Some((key, function)) = printed.get_key_value(name) else {
                return;
            };
            let def = function.definition.as_str();
            if def.is_empty() {
                return;
            }
            let name = key.as_str();
            if definitions.insert(name, def).is_none() {
                // Count references in the initializer, excluding the declaration.
                pending.push(if name.starts_with("$ct_") {
                    def.split_once('=').unwrap().1
                } else {
                    def
                });
            }
        };
        for name in shared_calls(script).chain(list_names(script)) {
            visit(name);
        }
        for_each_const_table_ident(script, |_, name| {
            *counts.entry(name).or_insert(0usize) += 1;
            visit(name);
        });
    }

    // A table can only refer to earlier interned literals. Visit dependencies
    // first so each cost includes any children folded into its initializer.
    fn order<'a>(
        name: &'a str,
        defs: &BTreeMap<&'a str, &'a str>,
        seen: &mut HashSet<&'a str>,
        tables: &mut Vec<(&'a str, &'a str)>,
    ) {
        let Some(def) = defs.get(name) else { return };
        if !seen.insert(name) {
            return;
        }
        let literal = def.split_once('=').unwrap().1.strip_suffix(';').unwrap();
        for_each_const_table_ident(literal, |_, child| order(child, defs, seen, tables));
        tables.push((name, literal));
    }
    let mut seen = HashSet::new();
    let mut tables = Vec::new();
    for &name in definitions.keys().filter(|k| k.starts_with("$ct_")) {
        order(name, &definitions, &mut seen, &mut tables);
    }
    let mut out = String::new();
    let mut literals = HashMap::new();
    // Each script declares its own constants, so a number is enough.
    let mut shared = 0;
    for (name, literal) in tables {
        let value = expand(literal, &literals, |_, _| {});
        let uses = counts[name];
        let short = format!("$k{shared}");
        if uses * value.len() <= GAIN + 8 + value.len() + (uses + 1) * short.len() {
            literals.insert(name, value);
        } else {
            use std::fmt::Write;
            write!(out, "const {short}={value};").unwrap();
            literals.insert(name, short);
            shared += 1;
        }
    }
    for (name, def) in definitions {
        if !name.starts_with("$ct_") {
            out.push_str(&expand(def, &literals, |_, _| {}));
        }
    }
    if !literals.is_empty() {
        let mut ends = Vec::new();
        *script = expand(script, &literals, |before, after| {
            ends.push((before, after))
        });
        adjust(&LiteralExpansion { ends, literals });
    }
    out
}

#[test]
fn shared_calls_are_separate_names() {
    let script = "f0(g12(x)) + x.f1(x) + _g2(x) + $f0(x) + λg0(x) + f4g2(x) + g(x) + g3 (x)";
    assert_eq!(shared_calls(script).collect::<Vec<_>>(), ["f0", "g12"]);
}

#[test]
fn definitions_emits_topological_const_tables() {
    let compiled =
        contract::compile("component App:\n  state x = 0\n  view:\n    text `${x}`\n").unwrap();
    let plan = Plan::new(&compiled);
    let inner = intern_const_table(
        &plan,
        r#""a long repeated constant string literal for testing""#,
    );
    let outer = intern_const_table(&plan, &format!("[{}]", [inner.as_str(); 20].join(",")));
    plan.facts.printed_fns.borrow_mut().insert(
        "f7".into(),
        literal(format!("function f7(l0){{return {outer}[l0]}}")),
    );
    let mut script = format!("const r = [f7(0), f7(1), {outer}, {outer}];");
    let defs = definitions(&plan, &mut script, |_| {});
    let pos_inner = defs.find("const $k0=\"a long").expect("inner emitted");
    let pos_outer = defs.find("const $k1=[$k0,").expect("outer emitted");
    let pos_fn = defs.find("function f7(").expect("f7 emitted");
    assert!(
        pos_inner < pos_outer,
        "inner const table must precede outer: {defs}"
    );
    assert!(pos_outer < pos_fn, "const tables must precede fns: {defs}");
}

#[test]
fn inline_singleton_const_tables_keeps_repeated_and_inlines_singleton_outside_strings() {
    let compiled =
        contract::compile("component App:\n  state x = 0\n  view:\n    text `${x}`\n").unwrap();
    let plan = Plan::new(&compiled);
    let single = intern_const_table(
        &plan,
        r#"["only","used","once","in","code","long","enough"]"#,
    );
    let multi = intern_const_table(
        &plan,
        r#"["repeated","constant","array","used","multiple","times","in","this","script"]"#,
    );
    let protected = format!(r#"const pattern=/['"]{single}/;/* {single} */const t=`{single}`;"#);
    let mut script = format!(
        r#"{protected}const msg = "{single}"; const a = {single}; const b = [{multi}, {multi}, {multi}];"#
    );
    definitions(&plan, &mut script, |_| {});
    assert!(script.starts_with(&protected));
    assert!(
        script.contains(&format!(r#"const msg = "{single}";"#)),
        "quoted string untouched: {script}"
    );
    assert!(
        script.contains(r#"const a = ["only","used","once","in","code","long","enough"];"#),
        "singleton inlined: {script}"
    );
    assert_eq!(
        script.matches("$k0").count(),
        3,
        "repeated table kept interned: {script}"
    );
}

#[test]
fn small_update_stays_inline_and_repeated_const_records_are_shared() {
    let compiled = contract::compile(
        r#"type Wide = {
  f0: string,
  f1: string,
  f2: string,
  f3: string,
  f4: string,
  f5: string,
  f6: string,
  f7: string,
}
component App:
  state w = Wide(f0="alpha-long-val", f1="beta-long-val", f2="gamma-long-val", f3="delta-long-val", f4="epsilon", f5="zeta", f6="eta", f7="theta")
  derive a = w with { f2: "changed" }
  derive b = [
    Wide(f0="alpha-long-val", f1="beta-long-val", f2="gamma-long-val", f3="delta-long-val", f4="epsilon", f5="zeta", f6="eta", f7="theta"),
    Wide(f0="alpha-long-val", f1="beta-long-val", f2="gamma-long-val", f3="delta-long-val", f4="epsilon", f5="zeta", f6="eta", f7="theta"),
  ]
  view:
    text `${a.f2} ${b.length}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let scope = Scope {
        shares_fns: true,
        ..Scope::default()
    };
    let js_a = super::lower(&plan, plan.derives[0].body, &scope).unwrap();
    assert!(
        !js_a.contains("$ru("),
        "a single small update must not pay for the helper: {js_a}"
    );
    assert!(!super::Helper::RecordUpdate.needed(&plan));

    let js_b = super::lower(&plan, plan.derives[1].body, &scope).unwrap();
    assert!(
        js_b.contains("$ct_"),
        "expected interned $ct_ for repeated const records: {js_b}"
    );
}

#[test]
fn is_closed_const_literal_accepts_closed_and_rejects_free_vars() {
    assert!(is_closed_const_literal(
        r#"["a",true,false,null,1,(-1),1e+21,1.5e-3,$ct_0123456789ab,$ct_0123456789ab_1]"#
    ));
    assert!(is_closed_const_literal(r#"["l10","m48","$v1","items"]"#));
    assert!(is_closed_const_literal(
        r#""string with l10 and \"escaped\" quotes and m48""#
    ));
    assert!(is_closed_const_literal(r#"['single quoted l10 and m48']"#));

    for bad in [
        "",
        r#"["a",l10,0]"#,
        r#"["a",l0,0]"#,
        r#"["a",$v1,0]"#,
        r#"["a",s1,0]"#,
        r#"["a",items,0]"#,
        r#"["a",k,0]"#,
        r#"["a",$list0,0]"#,
        r#"["a",$ct_nothex,0]"#,
        r#"["a",undefined,0]"#,
    ] {
        assert!(!is_closed_const_literal(bad), "expected reject: {bad}");
    }

    let compiled =
        contract::compile("component App:\n  state x = 0\n  view:\n    text `${x}`\n").unwrap();
    let plan = Plan::new(&compiled);
    let unclosed = r#"["","","Autocomplete","subcategory",l10,0,0,1,(-1)]"#;
    assert_eq!(intern_const_table(&plan, unclosed), unclosed);
    assert!(
        plan.facts.printed_fns.borrow().is_empty(),
        "unclosed literal must not be inserted into printed_fns"
    );
}

#[test]
fn materialized_const_local_is_not_hoisted_into_const_table() {
    let compiled = contract::compile(
        r#"component App:
  state a: string[][] = []
  state b: string[][] = []
  action run():
    let x = ["short-one", "short-two"]
    let y = [["prefix-padding-item-one", "prefix-padding-item-two"], x, x]
    a = y
    b = y
  view:
    text `${a.length} ${b.length}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let scope = Scope {
        shares_fns: true,
        turns: true,
        ordered: true,
        ..Scope::default()
    };
    let body = plan.actions[0].body;
    let mut js = super::lower(&plan, body, &scope).unwrap();
    let defs = definitions(&plan, &mut js, |_| {});
    assert!(
        js.contains("var l0="),
        "expected materialized local l0 in lowered action: {js}"
    );
    assert!(
        !defs.contains("l0"),
        "top-level const tables must never reference local l0: {defs}"
    );
    for (name, func) in plan.facts.printed_fns.borrow().iter() {
        if name.starts_with("$ct_") && !func.definition.is_empty() {
            let rhs = func
                .definition
                .strip_prefix(&format!("const {name}="))
                .and_then(|s| s.strip_suffix(';'))
                .expect("const table syntax");
            assert!(
                is_closed_const_literal(rhs),
                "const table {name} captured non-closed expression: {}",
                func.definition.as_str()
            );
        }
    }
    let harness = format!(
        "{defs}\nconst $checkedList=(v)=>v;\nconst written={{}};\nconst write=(slot,v)=>{{written[slot]=v;}};\nfunction run(){{{js}}}\nrun();\nif(written[0].length!==3||written[1][2][1]!==\"short-two\")throw new Error(\"bad result\");\n"
    );
    crate::tests::run_js(&harness);
}

#[test]
fn nested_singletons_leave_no_declarations() {
    let compiled = contract::compile("component App:\n  view:\n    text \"x\"\n").unwrap();
    let plan = Plan::new(&compiled);
    let mut script = intern_const_table(
        &plan,
        r#""a long repeated constant string literal for testing""#,
    );
    for _ in 0..6 {
        script = intern_const_table(
            &plan,
            &format!("[{script},0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15]"),
        );
    }
    definitions(&plan, &mut script, |_| {});
    assert!(!script.contains("$ct_"), "{script}");
}
