use super::{
    call_form, entry, known, opcode, Checked, Condition, Disposition, Entry, Helper, Scope,
    StyleType,
};
use crate::plan::Plan;
use crate::resource::{quote, slots};
use crate::visit_writes::finite_writes;
use exact_plan::bytecode::{
    js_binary_operator, js_number_literal, stdlib_list_stepped, stdlib_returns_option, Instruction,
    MAX_LIST_STEPS, MAX_VALUE_BYTES, MAX_VALUE_DEPTH, MAX_VALUE_NODES,
};
use exact_plan::{Code, Opcode, Stdlib, TypeKind, TypesId, Value};

/// `form` with `{0}`, `{1}` and `{2}` replaced by the arguments, in one pass.
pub(crate) fn print(form: &str, args: &[impl AsRef<str>]) -> String {
    let mut out = String::new();
    let mut rest = form;
    while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        match rest[at + 1..]
            .split_once('}')
            .and_then(|(n, after)| Some((args.get(n.parse::<usize>().ok()?)?, after)))
        {
            Some((arg, after)) => {
                out.push_str(arg.as_ref());
                rest = after;
            }
            None => {
                out.push('{');
                rest = &rest[at + 1..];
            }
        }
    }
    out + rest
}

// A shared function already binds its sole argument once.
pub(super) fn bind(plan: &Plan, local: &str, argument: &str, body: &str) -> String {
    if let Some((name, arg)) = body.split_once('(') {
        if arg.strip_suffix(')') == Some(local)
            && plan.facts.printed_fns.borrow().contains_key(name)
        {
            return format!("{name}({argument})");
        }
    }
    format!("(({local})=>{body})({argument})")
}

impl Entry {
    pub(super) fn pure_known(&self) -> bool {
        self.binding.is_none()
            && self.subject.is_none()
            && !self.failure
            && self.value.as_ref().is_some_and(|value| {
                self.const_literal && self.js.starts_with("$ct_")
                    || literal(value).is_some_and(|lit| lit == self.js)
            })
    }

    pub(super) fn simple_read(&self) -> bool {
        !self.js.starts_with('[')
            && self
                .js
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_$.[]".contains(c) || c == super::REPLY_READ)
    }
}

pub(super) struct Subject {
    name: String,
    argument: String,
}

pub(super) fn option_test(top: &mut Entry, depth: usize, scope: &Scope, traps: bool) -> Entry {
    // A known arm can still have a subject whose evaluation may refuse.
    let tag = top.option_tag.filter(|_| scope.string_choices);
    let mut test = Entry {
        condition_taken: tag.filter(|_| traps),
        value: tag.filter(|_| !traps).map(Value::Bool),
        ..Entry::default()
    };
    if test.value.is_none() && top.value.is_none() && !top.simple_read() {
        // JumpIfNone leaves the subject on the stack for Unwrap. The test
        // and its arm share a name until the two paths meet.
        let name = format!("m{depth}");
        let argument = std::mem::replace(&mut top.js, name.clone());
        top.const_literal = false;
        test.condition_key = scope.alternatives.then(|| format!("{name}={argument}"));
        test.subject = Some(std::rc::Rc::new(Subject { name, argument }));
    }
    test.js = format!("({}!==null)", top.js);
    test
}

impl Condition {
    pub(super) fn printed_len(&self) -> usize {
        self.js.len() + self.subject.as_ref().map_or(0, |s| s.argument.len())
    }

    pub(super) fn select(&self, yes: &str, no: &str) -> String {
        if let (None, Some(s)) = (self.taken, &self.subject) {
            if yes == s.name {
                return format!("({}??{no})", s.argument);
            }
        }
        let body = match self.taken {
            Some(taken) => format!("({},{})", self.js, if taken { yes } else { no }),
            None => conditional(&self.js, yes, no),
        };
        match &self.subject {
            Some(s) => format!("({}=>{body})({})", s.name, s.argument),
            None => body,
        }
    }

    pub(super) fn branch(&self, yes: &str, no: &str) -> String {
        let between = if no.is_empty() { "" } else { "}else{" };
        let body = ["if(", &self.js, "){", yes, between, no, "}"].concat();
        match &self.subject {
            Some(s) => ["{const ", &s.name, "=", &s.argument, ";", &body, "}"].concat(),
            None => body,
        }
    }
}

pub(crate) fn conditional(condition: &str, yes: &str, no: &str) -> String {
    let negated = condition
        .strip_prefix("(!")
        .and_then(|test| test.strip_suffix(')'));
    // The short arm supplies a literal. Older plans repeat the left operand.
    if yes == "true" && no == "false" {
        return condition.into();
    }
    if yes == "true" && condition == no || yes == "false" && negated == Some(no) {
        return no.into();
    }
    if no == "false" || condition == no {
        return format!("({condition}&&{yes})");
    }
    if yes == "true" {
        return format!("({condition}||{no})");
    }
    if negated == Some(no) {
        return format!("({no}||{yes})");
    }
    // The test can refuse even when both arms print the same value.
    if yes == no {
        return format!("({condition},{yes})");
    }
    // $num returns a number or null. Its fallback must stay lazy even for zero.
    if yes.starts_with("$num(") && condition == format!("({yes}!==null)") {
        return format!("({yes}??{no})");
    }
    format!("({condition}?{yes}:{no})")
}

pub(crate) use exact_plan_analysis::arguments::primitive_arity;

pub(crate) fn primitive(op: Opcode, args: &[impl AsRef<str>], scalar: bool) -> String {
    let (open, separator, close) = match (op, scalar) {
        (Opcode::Eq, true) => ("(", "===", ")"),
        (Opcode::Ne, true) => ("(", "!==", ")"),
        (Opcode::Eq, false) => ("(equal(", ",", "))"),
        (Opcode::Ne, false) => ("(!equal(", ",", "))"),
        _ if let Some(bin) = js_binary_operator(op) => ("(", bin, ")"),
        _ => {
            let Disposition::Lowered(form) = opcode(op) else {
                unreachable!("primitive opcode {op:?}");
            };
            return print(form, args);
        }
    };
    [open, args[0].as_ref(), separator, args[1].as_ref(), close].concat()
}

pub(super) fn merge_entries(
    no: &mut [Entry],
    yes: Vec<Entry>,
    start: usize,
    test: &Condition,
    mut arms: Option<(&mut String, &mut String, String)>,
    scope: &super::Scope,
) -> Checked<()> {
    if no.len() != start + yes.len() {
        return Err("resource conditional arms need equal stack and local shapes".into());
    }
    fn source(value: &Entry) -> &str {
        value.binding.as_ref().map_or(&value.js, |(js, _)| js)
    }
    for (index, (no, yes)) in no[start..].iter_mut().zip(yes).enumerate() {
        no.needs_resource_projection |= yes.needs_resource_projection;
        let (yes_js, no_js) = (source(&yes), source(no));
        if yes_js != no_js {
            scope.spend(test.printed_len() + yes_js.len() + no_js.len())?;
            let js = if let Some((yes, no, prefix)) = arms.as_mut() {
                let name = format!("{prefix}{}", index + start);
                yes.push_str(&format!("var {name}={yes_js};"));
                no.push_str(&format!("var {name}={no_js};"));
                name
            } else {
                test.select(yes_js, no_js)
            };
            *no = Entry {
                style_type: yes.join_type(no),
                option: yes.option || no.option,
                needs_resource_projection: no.needs_resource_projection,
                ..entry(js, yes.scalar && no.scalar)
            };
        }
    }
    Ok(())
}

pub(super) fn unprojected_payload(js: String) -> Entry {
    Entry {
        needs_resource_projection: true,
        ..entry(js, false)
    }
}

pub(super) fn resource_failure(js: String) -> Entry {
    Entry {
        failure: true,
        option: true,
        ..unprojected_payload(js)
    }
}

pub(super) fn resource_value(plan: &Plan, id: u32) -> Entry {
    use crate::resource::sources::{form, Form};
    let js = format!("resources[{id}].value");
    let kind = plan.type_(plan.resources[id as usize].ty).kind;
    match form(kind) {
        Form::Scalar(_) => entry(js, true),
        _ => unprojected_payload(js),
    }
}

/// A constant as script, where it has one.
pub(super) fn literal(v: &Value) -> Option<String> {
    match v {
        Value::Number(n) => js_number_literal(*n),
        Value::Bool(b) => Some(b.to_string()),
        Value::Option(None) => Some("null".into()),
        Value::Option(Some(v)) if !matches!(**v, Value::Option(_)) => literal(v),
        v => v.as_str().map(quote),
    }
}

/// Whether `f` answers an option.
pub(super) fn optional_result(f: Stdlib) -> bool {
    stdlib_returns_option(f)
}

/// Apply the evaluator's standard function to arguments the build knows.
pub(crate) fn fold_function(plan: &Plan, f: Stdlib, args: &[Value]) -> Option<Value> {
    if f.arity() == 0 || f == Stdlib::PerformanceNow {
        return None;
    }
    exact_core_eval::calls::handler(f)?;
    fold_values(plan, args, |asm| {
        asm.call(f);
    })
}

pub(crate) fn fold_values(
    plan: &Plan,
    args: &[Value],
    emit: impl FnOnce(&mut exact_plan::asm::Asm),
) -> Option<Value> {
    let mut asm = exact_plan::asm::Asm::new();
    for i in 0..args.len() {
        asm.load_param(i as u16);
    }
    emit(&mut asm);
    let bytes = asm.finish();
    let steps = exact_core_eval::lower(&bytes).ok()?;
    let mut scope = crate::bindings::ConstantScope {
        params: args,
        ..Default::default()
    };
    exact_core_eval::run(&steps, plan, &mut scope).ok()
}

pub(crate) fn event_arguments(
    plan: &Plan,
    census: &mut crate::census::Census,
    scope: &super::Scope,
    handler: &exact_plan::HandlersRow,
    site: &str,
    body: String,
) -> String {
    let action = plan.action(handler.action);
    let (args, body) = if let Some((_, bound)) = plan.view_event(handler) {
        let payload = (bound.len..action.params.len)
            .enumerate()
            .map(|(i, param)| format!("const p{param}=e.args[{i}];"))
            .collect::<String>();
        (bound, payload + &body)
    } else {
        (handler.args, body)
    };
    if args.len == 0 {
        return body;
    }
    let mut scope = scope.clone();
    scope.ordered = true;
    let (bindings, checks, end) = action_arguments(plan, handler.action, args, |_, code| {
        census.expression(plan, code, &scope, site)
    });
    bindings + &checks + &body + &end
}

// Return the bindings, checks and closing code separately. A callback can
// stop propagation between evaluating all its arguments and checking them.
pub(crate) fn action_arguments(
    plan: &Plan,
    action: exact_plan::ActionsId,
    args: exact_plan::ArgsRange,
    mut expression: impl FnMut(usize, Code) -> String,
) -> (String, String, String) {
    use std::fmt::Write;
    let params = plan.action(action).params;
    let mut bindings = String::new();
    let mut checks = String::new();
    for (index, (arg, param)) in args.iter().zip(params.iter()).enumerate() {
        let code = plan.arg(arg).expr;
        let mut value = expression(index, code);
        let place = finite_writes::Site::Argument(code);
        if let Some(check) = finite_writes::argument_check(plan, action, param, place) {
            let name = quote(plan.str(plan.param(param).name));
            if args.len == 1 {
                value = format!("{check}({value},{name})");
            } else {
                checks.push_str(&format!("{check}(p{index},{name});"));
            }
        }
        // Keep the compact single call. The extra declaration costs more
        // after compression on pages with a pair of navigation buttons.
        if args.len == 1 {
            return ("((p0)=>{".into(), checks, format!("}})({value});"));
        }
        bindings.push_str(if index == 0 { "const " } else { "," });
        write!(bindings, "p{index}={value}").unwrap();
    }
    if !bindings.is_empty() {
        bindings.push(';');
    }
    (bindings, checks, String::new())
}

// Keep pageValue's size check when a page wraps a state or derive read in some().
pub(super) fn scalar_read(scope: &Scope, kind: TypeKind) -> bool {
    !scope.page && matches!(kind, TypeKind::Bool | TypeKind::Number | TypeKind::String)
}

pub(super) fn load_slot(
    plan: &Plan,
    scope: &Scope,
    code: Code,
    id: u32,
    format_numbers: bool,
) -> Checked<Entry> {
    let slot = plan.slots.get(id as usize).ok_or("unreached state")?;
    let kind = plan.type_(slot.ty).kind;
    let fold = scope.string_choices || format_numbers && kind == TypeKind::Number;
    if fold && crate::bindings::fixed_slot(plan, id) {
        if let Some(value) = super::constant(plan, slot.init, &Scope::default()).and_then(known) {
            return Ok(value);
        }
    }
    let option = kind == TypeKind::Option;
    let bool_val = kind == TypeKind::Bool;
    let scalar_text = bool_val || kind == TypeKind::Number;
    // Constant and ID proofs discard the script. The plan slot already
    // distinguishes reads without walking the page to number its live slots.
    let index = if scope.proof_kind.is_some() {
        id as usize
    } else {
        slots(plan)
            .binary_search(&id)
            .map_err(|_| crate::bindings::missing::why(plan, id, code))?
    };
    let mut value = scope.slot(plan, id, index);
    if scope.gesture
        && crate::control::gesture_values::slots(plan)
            .values()
            .any(|slot| *slot == id)
    {
        value = format!("(e._fields?.get({id})??{value})");
    }
    Ok(Entry {
        option,
        scalar_text,
        bool_val,
        slot: (option || scope.swatch.is_some() || scope.validate_only).then_some(id),
        ..entry(value, scalar_read(scope, kind))
    })
}

// A field read cannot refuse or spend list steps. Only fuse a direct
// projection and a single key read in the same arm and callback.
pub(super) fn column_index(
    ops: &[Instruction],
    item: usize,
    boundary: usize,
) -> Option<(usize, u64)> {
    use Opcode::*;
    let [map, read, field, key, tail @ ..] = ops else {
        return Option::None;
    };
    if map.op != Map
        || read.op != LoadLocal
        || read.args[0] != item as u64
        || field.op != Field
        || key.pc != map.args[0] as usize
        || !matches!(
            key.op,
            LoadSlot | LoadDerive | LoadLocal | LoadItem | LoadParam | LoadBound
        )
    {
        return Option::None;
    }
    let call = tail.iter().find(|i| i.op != Field)?;
    (call.pc < boundary && call.op == Call && call.args[0] == Stdlib::IndexOf as u64)
        .then_some((call.pc, field.args[0]))
}

pub(super) fn search_field(rows: &str, field: u64, key: &str) -> Entry {
    let js = format!("((a,b)=>a.findIndex(r=>r[{field}]===b))({rows},{key})");
    Entry {
        style_type: Some(StyleType::Number),
        ..entry(js, true)
    }
}

#[derive(Clone, Copy)]
pub(super) enum ListQuery {
    First,
    Empty,
    Present,
    Index,
    Pick(i64),
}

impl ListQuery {
    pub(super) fn result(self, value: Entry) -> Entry {
        match self {
            Self::First | Self::Pick(_) => Entry {
                option: true,
                style_type: value.selected_type(),
                ..entry(format!("({}??null)", value.js), false)
            },
            Self::Empty => entry(format!("(!{})", value.js), true),
            Self::Present => entry(value.js, true),
            Self::Index => Entry {
                style_type: Some(StyleType::Number),
                ..entry(value.js, true)
            },
        }
    }
}

pub(super) fn list_callback(
    plan: &Plan,
    prior: &[Instruction],
    list: &str,
    filter: bool,
    page: bool,
    counted: bool,
    query: Option<ListQuery>,
) -> String {
    // A materialized range must keep its original evaluation point.
    if page {
        format!("$each({list},{filter},")
    } else if let Some(ListQuery::Pick(field)) = query {
        Helper::CountedLookup.require(plan);
        format!("$pick($step,{list},{field},")
    } else if counted && filter && query.is_some() {
        Helper::ActionFind.require(plan);
        format!("$af($step,{list},")
    } else if counted {
        Helper::ListMap.require(plan);
        let filter = u8::from(filter);
        format!("$map($step,{list},{filter},")
    } else if plan.facts.development {
        Helper::ListSteps.require(plan);
        format!("$each({list},{filter},")
    } else if filter || query.is_some() {
        match query {
            Some(ListQuery::Index) => format!("{list}.findIndex("),
            Some(ListQuery::First) => format!("{list}.find("),
            Some(_) => format!("{list}.some("),
            None => format!("{list}.filter("),
        }
    } else if let Some(count) = prior
        .last()
        .filter(|op| op.op == Opcode::Call && op.args[0] == Stdlib::Range as u64)
        .and_then(|_| list.strip_prefix("$range(")?.strip_suffix(')'))
    {
        let helpers = &plan.facts.expr_helpers;
        helpers.set(helpers.get().with_mapped_range());
        format!("$range({count},")
    } else {
        format!("{list}.map(")
    }
}

// Only skip rows when the predicate cannot refuse or run another callback.
// Another arm can supply a different list or length at the next join.
pub(super) fn filter_query(
    plan: &Plan,
    ops: &[Instruction],
    end: usize,
    boundary: usize,
    counted: bool,
    item: usize,
) -> Option<(usize, ListQuery)> {
    if counted {
        if let Some((pc, field)) = filtered_lookup(ops, end, item).filter(|&(pc, _)| pc < boundary)
        {
            return Option::Some((pc, ListQuery::Pick(field)));
        }
    }
    let at = ops.partition_point(|op| op.pc < end);
    let kind = if counted {
        Predicate::Counted
    } else {
        Predicate::Filter
    };
    if !safe_predicate(plan, &ops[..at], kind) {
        return None;
    }
    let mut ops = ops[at..].iter().take_while(|op| op.pc < boundary);
    let op = ops.next().filter(|op| op.pc == end)?;
    let at_zero = op.op == Opcode::Number && op.number == 0.0;
    let call = if at_zero { ops.next()? } else { op };
    if call.op != Opcode::Call {
        return Option::None;
    }
    let query = match Stdlib::from_wire(call.args[0] as u8)? {
        Stdlib::At if at_zero => ListQuery::First,
        _ if at_zero => return Option::None,
        Stdlib::First => ListQuery::First,
        _ if counted => return Option::None,
        Stdlib::IsEmpty => ListQuery::Empty,
        Stdlib::Length => {
            let zero = ops.next()?;
            if zero.op != Opcode::Number || zero.number != 0.0 {
                return Option::None;
            }
            let test = ops.next()?;
            let answer = match test.op {
                Opcode::Eq => ListQuery::Empty,
                Opcode::Ne | Opcode::Gt => ListQuery::Present,
                _ => return Option::None,
            };
            return Option::Some((test.pc, answer));
        }
        _ => return Option::None,
    };
    Option::Some((call.pc, query))
}

// The typed needle makes every arm of the map a Boolean. Keep both
// operations inside their branch and callback, even when the map ends at a join.
pub(super) fn boolean_search(
    plan: &Plan,
    ops: &[Instruction],
    end: usize,
    boundary: usize,
) -> Option<(usize, ListQuery)> {
    let (body, tail) = ops.split_at(ops.partition_point(|i| i.pc < end));
    let [needle, call, ..] = tail else {
        return None;
    };
    if needle.pc != end
        || needle.op != Opcode::Bool
        || needle.args[0] != 1
        || call.op != Opcode::Call
        || call.pc >= boundary
    {
        return None;
    }
    let query = match Stdlib::from_wire(call.args[0] as u8)? {
        Stdlib::Includes => ListQuery::Present,
        Stdlib::IndexOf => ListQuery::Index,
        _ => return None,
    };
    safe_predicate(plan, body, Predicate::Search).then_some((call.pc, query))
}

#[derive(Clone, Copy, PartialEq)]
enum Predicate {
    Filter,
    Counted,
    Search,
}

fn safe_predicate(plan: &Plan, ops: &[Instruction], kind: Predicate) -> bool {
    let mut unconditional = true;
    for op in ops {
        use Opcode::*;
        match op.op {
            LoadLocal | LoadParam | LoadSlot | LoadItem | LoadIndex | LoadBound | Field
            | Number | Bool | Str | Eq | Ne | Lt | Le | Gt | Ge | Not | BindLocal | DropLocal => (),
            JumpIfFalse | Jump => unconditional = false,
            Record if plan.type_(TypesId(op.args[0] as u32)).fields.len == 1 => (),
            Call if kind != Predicate::Filter && op.args[0] == Stdlib::Length as u64 => (),
            LoadDerive if kind != Predicate::Counted => {
                // A root read before the first branch has the same answer or
                // refusal on the first row. A skipped arm may first run later.
                let id = op.args[0] as u32;
                if !(kind == Predicate::Search
                    && unconditional
                    && plan.derives[id as usize].owner.is_none())
                    && crate::derive::read_may_refuse(plan, id)
                {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

/// Stop at the first match beyond a literal limit. The scan owns its counter
/// and the names in `reads`.
pub(super) fn filtered_count(
    plan: &Plan,
    ops: &[Instruction],
    predicate: std::ops::Range<usize>,
    call: &str,
    item: usize,
    body: &str,
    reads: Option<&str>,
) -> Option<Entry> {
    let list = call.strip_suffix(".filter(")?;
    let [length, limit, test, ..] = &ops[predicate.end..] else {
        return None;
    };
    if length.op != Opcode::Call
        || length.args[0] != Stdlib::Length as u64
        || limit.op != Opcode::Number
        || !(limit.number > 0.0 && limit.number.is_finite())
        || test.op != Opcode::Gt
        || !safe_predicate(plan, &ops[predicate], Predicate::Filter)
    {
        return None;
    }
    let limit = exact_plan::bytecode::js_number_expr(limit.number);
    let owned = reads.map_or("$hits".into(), |reads| format!("($hits,{reads})"));
    let js = format!(
        "{list}.some(({owned}=>(a{item},a{})=>({body})&&++$hits>{limit})(0))",
        item + 1
    );
    Some(Entry {
        bool_val: true,
        scalar_text: true,
        ..entry(js, true)
    })
}

// Only consume the lookup if its list comes entirely from this filter.
fn filtered_lookup(ops: &[Instruction], end: usize, item: usize) -> Option<(usize, i64)> {
    use Opcode::{Call, Field, LoadLocal, Map, Neg, Number};
    let tail = &ops[ops.partition_point(|i| i.pc < end)..];
    let (call, field) = match tail {
        // Publication can fold the negation into the literal.
        [last, call, ..] if last.op == Number && last.number == -1. => (call, -1),
        [one, neg, call, ..] if one.op == Number && one.number == 1. && neg.op == Neg => (call, -1),
        [map, read, field, zero, call, ..]
            if map.op == Map
                && map.args[0] as usize == zero.pc
                && read.op == LoadLocal
                && read.args[0] as usize == item
                && field.op == Field
                && zero.op == Number
                && zero.number == 0. =>
        {
            (call, field.args[0] as i64)
        }
        _ => return None,
    };
    (call.op == Call && call.args[0] == Stdlib::At as u64).then_some((call.pc, field))
}

// A nested find or some starts with the same list on every outer row.
// Scan up to the first hit, keeping the first occurrence of each text key.
pub(super) fn indexed_search(
    plan: &Plan,
    ops: &[Instruction],
    at: usize,
    item: usize,
    source: &Entry,
    counted: bool,
    reads: &mut std::collections::BTreeSet<String>,
) -> Option<(usize, Entry)> {
    use Opcode::{Bool, Call, Eq, Field, Filter, LoadDerive, LoadLocal, LoadSlot, Map};
    let load = ops[..at].iter().rposition(|i| i.op != Field)?;
    let outer = ops.get(load.checked_sub(1)?)?;
    if !matches!(outer.op, Map | Filter) {
        return None;
    }
    let id = ops[load].args[0] as usize;
    let mut ty = match ops[load].op {
        LoadDerive => plan.derives[id].ty,
        LoadSlot => plan.slots[id].ty,
        _ => return None,
    };
    for i in &ops[load + 1..at] {
        ty = plan.field_type(ty, i.args[0] as usize)?;
    }
    let mut ty = plan.type_(ty).elem?;
    let mut body = ops[at + 1..].iter().peekable();
    let local = |i: &Instruction, n: usize| i.op == LoadLocal && i.args[0] as usize == n;
    if !local(body.next()?, item) {
        return None;
    }
    let mut key = String::from("r");
    while let Some(i) = body.next_if(|i| i.op == Field) {
        ty = plan.field_type(ty, i.args[0] as usize)?;
        key.push_str(&format!("[{}]", i.args[0]));
    }
    let parent = item.checked_sub(2)?;
    if plan.type_(ty).kind != TypeKind::String || !local(body.next()?, parent) {
        return None;
    }
    let mut wanted = format!("a{parent}");
    if let Some(i) = body.next_if(|i| i.op == Field) {
        wanted.push_str(&format!("[{}]", i.args[0]));
    }
    if body.next()?.op != Eq || body.peek()?.pc != ops[at].args[0] as usize {
        return None;
    }
    let find = ops[at].op == Filter;
    let (operation, answer) = if find {
        (Stdlib::First, "m.get(k)??null")
    } else {
        // some maps to booleans and tests for true. A metered includes
        // charges for its own scan, so leave it on the ordinary path.
        let truth = body.next()?;
        if counted || truth.op != Bool || truth.args[0] != 1 {
            return None;
        }
        (Stdlib::Includes, "m.has(k)")
    };
    let call = body.next()?;
    if call.pc >= outer.args[0] as usize || call.op != Call || call.args[0] != operation as u64 {
        return None;
    }
    let name = format!("$find{at}");
    reads.insert(name.clone());
    // The original filter charges every row, even on a hit.
    let charge = if counted { "$step(rows.length);" } else { "" };
    let js = format!(
        "({name}??=(rows=>{{let i=0,m=new Map;return k=>{{{charge}\
        while(!m.has(k)&&i<rows.length){{const r=rows[i++],v={key};if(!m.has(v))m.set(v,r)}}\
        return {answer}}}}})({}))({wanted})",
        source.js
    );
    Some((
        call.pc,
        Entry {
            option: find,
            style_type: if find { source.selected_type() } else { None },
            ..entry(js, !find)
        },
    ))
}
pub(super) fn selection_slot(
    plan: &Plan,
    code: Code,
    ops: &[Instruction],
    item: usize,
    callback_end: Option<usize>,
) -> Option<u32> {
    let end = ops[0].args[0] as usize;
    if ops[0].op != Opcode::Filter || callback_end == Some(end) {
        return None;
    }
    let mut body = exact_plan::bytes::Reader::new(plan.code(code));
    body.bytes(ops.get(1)?.pc).ok()?;
    let (slot, local) = exact_plan::bytecode::membership_count(body, end)?;
    (usize::from(local) == item && plan.type_(plan.slot(slot).ty).kind == TypeKind::List)
        .then_some(slot.0)
}

pub(super) fn membership_count(visible: &str, selected: &str, budget: Option<bool>) -> Entry {
    let body = if let Some(page) = budget {
        let measure = crate::control_emission::when(page);
        let size = measure(",size");
        let add = measure("size=pageSize(x,size);");
        format!(
            "const s=new Set;let i=0,n=0{size};\
            for(const x of a){{$step(1);while(!s.has(x)&&i<b.length){{$step(1);s.add(b[i++])}}\
            if(s.has(x)){{{add}n++}}}}return n"
        )
    } else {
        "const s=new Set(b);return a.reduce((n,x)=>n+s.has(x),0)".into()
    };
    Entry {
        style_type: Some(StyleType::Number),
        ..entry(
            format!("(a=>{{if(!a.length)return 0;const b={selected};{body}}})({visible})"),
            true,
        )
    }
}

/// The next operation reads the search key, possibly through record fields.
/// The search itself, including its step counter, stays with the caller.
fn searches(ops: &[Instruction]) -> bool {
    use Opcode::{LoadBound, LoadDerive, LoadItem, LoadLocal, LoadParam, LoadSlot};
    let Some((item, rest)) = ops.split_first() else {
        return false;
    };
    matches!(
        item.op,
        LoadBound | LoadDerive | LoadItem | LoadLocal | LoadParam | LoadSlot
    ) && rest
        .iter()
        .find(|i| i.op != Opcode::Field)
        .is_some_and(|i| {
            i.op == Opcode::Call
                && matches!(
                    Stdlib::from_wire(i.args[0] as u8),
                    Some(Stdlib::Includes | Stdlib::IndexOf)
                )
        })
}

pub(super) fn collection(
    plan: &Plan,
    scope: &Scope,
    ops: &[Instruction],
    at: usize,
    values: &[Entry],
) -> (Entry, bool) {
    use super::fns;
    let n = values.len();
    let items: Vec<_> = values.iter().map(|v| v.js.as_str()).collect();
    let raw_js = format!("[{}]", items.join(","));
    let is_const = !scope.page
        && values.iter().all(|v| v.const_literal)
        && fns::is_closed_const_literal(&raw_js);
    let const_bounded = is_const && bounded_const_literal(&raw_js);
    let mut js = fns::shared_list(plan, scope, ops, at, raw_js);
    // Only name smaller lists when the search reads its key.
    let candidate =
        js.len() >= 48 || js.len() >= 32 && ops[at].op == Opcode::List && searches(&ops[at + 1..]);
    if is_const && candidate && fns::shares(scope) {
        js = fns::intern_const_table(plan, &js);
    } else if ops[at].op == Opcode::Record && n >= 6 && !is_const && !fns::is_analysis(scope) {
        if let Some(update) = record_update(plan, values, js.len()) {
            js = update;
        }
    }
    let mut list = entry(js, false);
    list.const_literal = is_const && !list.js.starts_with("$list");
    list.style_type = if ops[at].op == Opcode::List {
        Entry::list_type(plan, values)
    } else {
        Entry::common_type(values)
    };
    list.empty = ops[at].op == Opcode::List && n == 0;
    list.picture = values.iter().find_map(|v| {
        let text = v.value.as_ref()?.as_str()?;
        text.starts_with('#').then(|| text.to_owned())
    });
    (list, const_bounded)
}

/// A constructor can take its first fields from a wider record. Copy only
/// the output width, even when every output field is a direct projection.
pub(super) fn record_update(plan: &Plan, values: &[Entry], inline_bytes: usize) -> Option<String> {
    use std::fmt::Write;
    fn projected((index, field): (usize, &Entry)) -> Option<&str> {
        let (base, id) = field.projection.as_ref()?;
        (*id as usize == index && field.js == format!("{base}[{index}]")).then_some(base.as_str())
    }
    let mut counts = std::collections::HashMap::new();
    let mut best = None;
    let mut kept = 0;
    for base in values.iter().enumerate().filter_map(projected) {
        if base.is_empty()
            || !base
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$'))
        {
            continue;
        }
        let count = counts.entry(base).or_insert(0);
        *count += 1;
        if *count > kept {
            kept = *count;
            best = Some(base);
        }
    }
    let base = best?;
    if kept < 5 {
        return None;
    }
    let width = values.len();
    if kept == width {
        return Some(format!("{base}.slice(0,{width})"));
    }
    let mut call = format!("$ru({base},{width}");
    for (index, field) in values.iter().enumerate() {
        if projected((index, field)) != Some(base) {
            write!(call, ",{index},{}", field.js).unwrap();
        }
    }
    call.push(')');
    let helper = Helper::RecordUpdate;
    let overhead = if !crate::component_factories::may_split_view(plan) && helper.needed(plan) {
        0
    } else {
        helper.source().len()
    };
    if call.len() + overhead >= inline_bytes {
        return None;
    }
    helper.require(plan);
    Some(call)
}

// Each node costs at least one source byte and escaping never shrinks
// UTF-8. A reference hides the size of its target, so keep the runtime check.
pub(super) fn bounded_const_literal(js: &str) -> bool {
    if js.len() as u64 >= MAX_VALUE_BYTES.min(MAX_VALUE_NODES) {
        return false;
    }
    let mut depth = 0u32;
    let mut bounded = true;
    super::fns::scan_js_code(js, |start, end| {
        for b in js[start..end].bytes() {
            match b {
                b'[' => {
                    depth += 1;
                    bounded &= depth <= MAX_VALUE_DEPTH;
                }
                b']' => depth = depth.saturating_sub(1),
                b'$' => bounded = false,
                _ => {}
            }
        }
    });
    bounded
}

// A flat list has one root and one node per item. Only text consumes bytes.
pub(super) fn bounded_list(values: &[Entry]) -> bool {
    MAX_VALUE_DEPTH > 0
        && values.len() < MAX_VALUE_NODES as usize
        && values
            .iter()
            .try_fold(MAX_VALUE_BYTES, |left, item| {
                let bytes = match item.value.as_ref()? {
                    Value::Bool(_) | Value::Number(_) => 0,
                    s => s.as_str()?.len(),
                };
                left.checked_sub(bytes as u64)
            })
            .is_some()
}

pub(super) fn check_list(plan: &Plan, value: &mut Entry) {
    Helper::CheckedList.require(plan);
    value.js = format!(
        "$checkedList({},{MAX_VALUE_BYTES},{MAX_VALUE_NODES},{MAX_VALUE_DEPTH})",
        value.js
    );
    value.const_literal = false;
}

// Only one print of one expression shares these entries. Its lexical frame
// stays fixed as the owner moves out. Refusal and list accounting can
// change during that walk, so each is part of the key.
pub(super) type Inline =
    std::cell::RefCell<std::collections::HashMap<(u32, u32, bool, bool), (Entry, bool)>>;

/// The value of a derive, printed in the scope of its owner.
pub(super) fn derive_body(
    plan: &Plan,
    id: u32,
    scope: &Scope,
    errors: Option<&mut Vec<super::CollectedError>>,
    traps: &mut bool,
) -> Checked<Entry> {
    let d = &plan.derives[id as usize];
    #[cfg(test)]
    tests::PRINTS.set(tests::PRINTS.get() + 1);
    let mut value = super::lower_checked(plan, d.body, scope, errors, traps, None)
        .map_err(|why| super::finite_eval::name_derives(plan, [id], why))?;
    if scope.string_choices && value.condition_key.is_none() {
        value.condition_key = Some(value.js.clone());
    }
    let bytes = value.js.len();
    *traps |= finite_writes::finish_derive(plan, id, &mut value.js);
    // A check or a count around a literal runs before the writes, as a read does.
    value.const_literal &= value.js.len() == bytes;
    value.option = plan.type_(d.ty).kind == exact_plan::TypeKind::Option;
    // A settled derive is an evaluation of its own.
    if !d.unsettled && crate::derive::list_steps(plan, d.body) {
        value.js = format!("$derive(false,()=>{})", value.js);
        value.const_literal = false;
    }
    Ok(value)
}

pub(super) fn inline_derive(
    plan: &Plan,
    id: u32,
    scope: &Scope,
    errors: Option<&mut Vec<super::CollectedError>>,
    traps: &mut bool,
) -> Checked<Entry> {
    let d = &plan.derives[id as usize];
    let option = plan.type_(d.ty).kind == exact_plan::TypeKind::Option;
    if let Some(kind) = scope.proof_kind {
        return super::analysis::proof_read(plan, scope, kind, id, option);
    }
    if super::fns::shares(scope) {
        if let Some(call) = super::component_derives::call(plan, id, scope, traps)? {
            return Ok(call);
        }
    }
    let mut owner = scope.owner(plan, d.owner)?;
    let key = (id, owner.shift(), *traps, Helper::ListSteps.needed(plan));
    if let Some(inline) = &scope.inline {
        if let Some((value, may_trap)) = inline.borrow().get(&key) {
            *traps = *may_trap;
            return Ok(value.clone());
        }
    } else if errors.is_none()
        && scope.budget.is_none()
        && !scope.alternatives
        && !plan.facts.derive_cache.get()
        && scope.derive_callees.is_none()
        && scope.pending_derives.is_none()
    {
        owner.inline = Some(Default::default());
    }
    let mut value = derive_body(plan, id, &owner, errors, traps)?;
    scope.shorten(&mut value);
    if let Some(inline) = &scope.inline {
        // Bound the extra copies even when just one branch grows very large.
        let bytes = value.js.len();
        if bytes <= super::scope::NAMED || bytes <= 64 * 1024 && inline.borrow().len() < 64 {
            inline.borrow_mut().insert(key, (value.clone(), *traps));
        }
    }
    Ok(value)
}

pub(super) fn ordered_instruction(plan: &Plan, instruction: &Instruction) -> bool {
    matches!(instruction.op, Opcode::CallFn | Opcode::Div | Opcode::Rem)
        || can_refuse(plan, instruction)
}

pub(crate) fn can_refuse(plan: &Plan, instruction: &Instruction) -> bool {
    let id = instruction.args[0] as usize;
    match instruction.op {
        Opcode::Concat | Opcode::Unwrap => true,
        Opcode::List => id > 1,
        Opcode::Call => Stdlib::from_wire(id as u8).is_some_and(super::call_can_refuse),
        Opcode::LoadDerive => crate::derive::read_may_refuse(plan, id as u32),
        _ => false,
    }
}

pub(crate) fn page_read(plan: &Plan, op: Opcode, id: u32) -> Option<String> {
    if op == Opcode::CurrentResource
        && crate::resource::sources::platform(plan, plan.resource(exact_plan::ResourcesId(id)))
    {
        return Some(format!(
            "(resources[{id}].enabled&&resources[{id}].platform.sequence>0)"
        ));
    }
    let field = match op {
        Opcode::CurrentResource if plan.pagination(exact_plan::ResourcesId(id)).is_none() => {
            return Some(format!("$current({id})"));
        }
        Opcode::CurrentResource => "current",
        Opcode::HasMoreResource => "hasMore",
        Opcode::CappedResource => "capped",
        Opcode::PendingMoreResource => "pendingMore",
        Opcode::FailedMoreResource => "failedMore",
        Opcode::FailureMoreResource => "failureMore",
        _ => return None,
    };
    Some(format!("resources[{id}].{field}"))
}

fn request_scope(plan: &Plan) -> Scope {
    let page = !plan.resource_pages.is_empty();
    Scope {
        shares_fns: true,
        page,
        turns: page,
        visit: (!plan.visit_inputs.is_empty()).then_some("p0"),
        ..Default::default()
    }
}

pub(crate) fn request_expr(plan: &Plan, code: exact_plan::Code) -> Checked<String> {
    super::lower(plan, code, &request_scope(plan))
}

/// Why [`request_expr`] refuses `code`, for a caller that does not need the script. A chain of
/// derives can double in print at each link, so the search stops at the limit of a probe.
pub(crate) fn request_refusal(plan: &Plan, code: exact_plan::Code) -> Option<String> {
    let scope = Scope {
        budget: Some(Default::default()),
        ..request_scope(plan)
    };
    super::lower(plan, code, &scope).err()
}

/// Whether an action with this call can lengthen a stored list, so that each turn starts from
/// a longer one.
pub(super) fn joins_lists(i: &Instruction) -> bool {
    i.op == Opcode::Call && i.args[0] == Stdlib::Concat as u64
}

/// Whether two different actions that the page can run join lists and count their steps. They then share the code of
/// the counter.
pub(super) fn shares_list_budget(plan: &Plan) -> bool {
    *plan.facts.shares_list_budget.get_or_init(|| {
        (plan.actions.iter())
            .filter(|action| {
                exact_plan::bytecode::instructions(plan.code(action.body))
                    .flatten()
                    .any(|op| joins_lists(&op))
            })
            .filter(|action| crate::active::reached(plan).codes.contains(&action.body))
            .map(|action| action.body.offset)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            > 1
    })
}

pub(super) fn list_work(ops: &[Instruction]) -> bool {
    ops.iter().any(|i| {
        matches!(i.op, Opcode::Map | Opcode::Filter)
            || i.op == Opcode::Call
                && Stdlib::from_wire(i.args[0] as u8).is_some_and(stdlib_list_stepped)
    })
}

// A resource page measures each retained value. Keeping the counter and loop
// together avoids exporting both helpers across a split page.
pub(super) fn page_budget(ops: &[Instruction]) -> String {
    let mut out = String::from(
        "let $left=pageSteps;const $step=n=>{if(($left-=n)<0)throw Error('IterationLimit');};",
    );
    if ops
        .iter()
        .any(|i| matches!(i.op, Opcode::Map | Opcode::Filter))
    {
        out.push_str(concat!(
            "const $each=(items,filter,fn)=>{let size;const kept=[];",
            "for(let i=0;i<items.length;i++){$step(1);const v=fn(items[i],i);",
            "if(filter&&!v)continue;const item=filter?items[i]:v;",
            "size=pageSize(item,size);kept.push(item)}return kept};"
        ));
    }
    out
}

fn counted_list_call(plan: &Plan, f: Stdlib, args: &[Entry], page: bool) -> Checked<Entry> {
    use Stdlib::*;
    let (helper, js) = match f {
        Range => (Helper::CountedRange, format!("$cr($step,{})", args[0].js)),
        Join => (
            Helper::CountedJoin,
            format!(
                "$cj($step,{},{},{})",
                args[0].js,
                args[1].js,
                exact_plan::strings::MAX_STRING
            ),
        ),
        Sum => (Helper::CountedSum, format!("$cm($step,{})", args[0].js)),
        Concat => (
            Helper::CountedConcat,
            format!("$cc($step,{},{})", args[0].js, args[1].js),
        ),
        Flat => (Helper::CountedFlat, format!("$cf($step,{})", args[0].js)),
        Split => (
            Helper::CountedSplit,
            // One part over the whole limit is refused, whatever the turn has left. A shared
            // function receives `$step` and cannot read what is left.
            format!(
                "$cp($step,{},{},{})",
                args[0].js,
                args[1].js,
                MAX_LIST_STEPS + 1
            ),
        ),
        Graphemes => (
            Helper::CountedGraphemes,
            format!("$cg($step,{})", args[0].js),
        ),
        Slice => (
            Helper::CountedSlice,
            format!("$cs($step,{},{},{})", args[0].js, args[1].js, args[2].js),
        ),
        Includes => (
            Helper::CountedIncludes,
            format!("$ci($step,{},{})", args[0].js, args[1].js),
        ),
        IndexOf => (
            Helper::CountedIndexOf,
            format!("$cx($step,{},{})", args[0].js, args[1].js),
        ),
        _ => return Err(format!("unhandled stepped list function {f:?}")),
    };
    helper.require(plan);
    let mut value = entry(js, matches!(f, Sum | Join | Includes | IndexOf));
    if page && matches!(f, Concat | Flat | Split | Graphemes) {
        value.js = format!("pageValue({})", value.js);
    }
    Ok(value)
}

// Only a complete literal can be erased. A checked list or a word produced by
// a call must still run, even when the value of that call is known.
fn literal_membership(plan: &Plan, args: &[Entry]) -> Option<(bool, usize)> {
    let word = args[1].value.as_ref()?.as_str()?;
    let name = &args[0].js;
    let tables = plan.facts.printed_fns.borrow();
    let list = tables
        .get(name)
        .and_then(|table| table.definition.split_once('=')?.1.strip_suffix(';'))
        .unwrap_or(name);
    if !list.starts_with("[\"") || args[1].js != quote(word) {
        return None;
    }
    let words: Vec<String> = serde_json::from_str(list).ok()?;
    let hit = words.iter().position(|v| v == word);
    Some((hit.is_some(), hit.map_or(words.len(), |i| i + 1)))
}

// As in the engine, an unknown route leaves the router unchanged and lets
// the action commit its other writes. A trap still stops the whole action.
fn router_move(plan: &Plan, f: Stdlib, args: &[Entry]) -> String {
    let step = if crate::routes::declared(plan).capture_on_write {
        "routeNext"
    } else {
        "routeMove"
    };
    let router = &args[0].js;
    let op = f.name();
    let raw = match f {
        Stdlib::Back => return format!("{step}('back',{router},'')"),
        Stdlib::Select => return format!("{step}('select',{router},{})", args[1].js),
        Stdlib::ReplaceCovered => format!("[{},{}]", args[1].js, args[2].js),
        _ => args[1].js.clone(),
    };
    let address = args.last().and_then(|arg| arg.value.as_ref()?.as_str());
    // The session checks the entire covered address before it looks up the visit.
    if f == Stdlib::ReplaceCovered
        || plan.routes.iter().any(|row| row.notfound)
        || address.is_some_and(|url| plan.route_pattern(url).is_some())
    {
        format!(r#"{step}("{op}", {router}, {raw})"#)
    } else {
        Helper::RouteCall.require(plan);
        // Check the path before the move captures a departure. The transactional
        // split accepts only forwarding links and checks them in its navigation module.
        let check_root = f == Stdlib::Replace && crate::routes::checks_root(plan);
        let decode =
            crate::control_emission::pick(!plan.facts.tx_split && !check_root, ",routeURL");
        format!(r#"$routeCall({step},"{op}",{router},{raw}{decode})"#)
    }
}

/// A standard call, folded where its arguments are constant, else printed by its disposition.
/// A budget counts list steps. Its flag selects resource page size checks.
pub(super) fn call(
    plan: &Plan,
    stack: &mut Vec<Entry>,
    f: Stdlib,
    traps: &mut bool,
    ordered: bool,
    budget: Option<bool>,
    analysed: Option<&Entry>,
) -> Checked<Entry> {
    let args = stack.split_off(stack.len().checked_sub(f.arity()).ok_or("call arguments")?);
    if f == Stdlib::Includes && !plan.facts.development {
        if let Some((found, steps)) = literal_membership(plan, &args) {
            if budget.is_some() {
                *traps = true;
                return Ok(entry(format!("($step({steps}),{found})"), true));
            }
            return Ok(known(Value::Bool(found)).unwrap());
        }
    }
    if let Some(page) = budget.filter(|_| stdlib_list_stepped(f)) {
        *traps = true;
        return counted_list_call(plan, f, &args, page);
    }
    let folded = match analysed {
        Some(value) => value.value.clone(),
        None => {
            let constant: Option<Vec<Value>> = args.iter().map(|arg| arg.value.clone()).collect();
            constant.and_then(|args| fold_function(plan, f, &args))
        }
    };
    if let Some(folded) = folded.and_then(known) {
        return Ok(folded);
    }
    // The spelling of `range` selects how rows are drawn, so its own steps stay uncounted.
    let counted = plan.facts.development && stdlib_list_stepped(f) && f != Stdlib::Range;
    let mut steps = None;
    if counted {
        Helper::ListSteps.require(plan);
        steps = Some(counted_list_call(plan, f, &args, false)?.js);
    }
    if ordered && f == Stdlib::Join && !counted {
        Helper::CheckedJoin.require(plan);
        *traps = true;
        return Ok(entry(
            format!(
                "$checkedJoin({},{},{})",
                args[0].js,
                args[1].js,
                exact_plan::strings::MAX_STRING
            ),
            true,
        ));
    }
    if ordered && f == Stdlib::Range {
        Helper::RangeLimit.require(plan);
    }
    if f == Stdlib::ParseNumber {
        if let Some((row, index)) = &args[0].projection {
            Helper::Parsed.require(plan);
            return Ok(Entry {
                option: true,
                style_type: Some(StyleType::Number),
                ..entry(format!("$parsed({row},{index})"), false)
            });
        }
    }
    let text = |i: usize| args.get(i)?.value.as_ref()?.as_str();
    use Stdlib::{
        At, Concat, ElementsFromPoint, First, Flat, Graphemes, Range, Slice, SortBy, Split,
    };
    let (disposition, helper) = call_form(f, |i| args[i].value.clone());
    let list = matches!(
        f,
        Concat | Flat | Slice | Split | Graphemes | Range | SortBy | ElementsFromPoint
    );
    let (style_type, empty) = match f {
        First | At => (args[0].selected_type(), false),
        Flat | SortBy => (args[0].style_type, args[0].empty),
        Slice => {
            let bound = |i: usize| args[i].value.as_ref()?.as_number().map(f64::trunc);
            let empty = match (bound(1), bound(2)) {
                (_, Some(0.0)) => true,
                (Some(a), Some(b)) => a >= b && (a < 0.0) == (b < 0.0),
                _ => args[1].simple_read() && args[1].js == args[2].js,
            };
            (args[0].style_type, args[0].empty || empty)
        }
        Concat => (args[0].join_type(&args[1]), args[0].empty && args[1].empty),
        _ => (
            match f.returns() {
                "string" | "list<string>" | "option<string>" => Some(StyleType::Text),
                "number" | "list<number>" | "option<number>" => Some(StyleType::Number),
                _ => None,
            },
            false,
        ),
    };
    let mut value = match disposition {
        Disposition::Lowered(_) if f == Stdlib::ToString && args[0].needs_resource_projection => {
            Err("resource text needs a scalar projection".into())
        }
        Disposition::Lowered(form) => {
            if let Some(helper) = helper {
                *traps |= matches!(helper, Helper::Range);
                helper.require(plan);
            }
            let option = optional_result(f);
            let scalar_text = f == Stdlib::ToString && args[0].scalar_text;
            let bool_text = f == Stdlib::ToString && args[0].bool_val;
            Ok(Entry {
                option,
                text_bound: scalar_text.then_some(32),
                number_text: scalar_text && !bool_text,
                bool_text,
                ..entry(
                    match (f, text(0)) {
                        (Stdlib::FormatShortcut, Some(chord)) => {
                            crate::shortcuts::labels(chord, &args[1].js)
                        }
                        _ => print(form, &args),
                    },
                    !option && !list,
                )
            })
        }
        Disposition::Elsewhere(_) if f == Stdlib::QuerySelectorAll => {
            Helper::SelectIds.require(plan);
            let mut ids = print("$selectIds(r,{0})", &args);
            if let Some(authored) = crate::projection::props::idref::field::authored(plan) {
                ids = format!("{ids}.map(id=>id{authored})");
            }
            Ok(entry(ids, false))
        }
        Disposition::Elsewhere(_) if f == Stdlib::ElementFromPoint => Ok(Entry {
            option: true,
            ..entry(print("elementFromPoint({0},{1})", &args), false)
        }),
        Disposition::Elsewhere(_) if f == ElementsFromPoint => {
            Ok(entry(print("elementsFromPoint({0},{1})", &args), false))
        }
        Disposition::Elsewhere(_) if f == Stdlib::Params => {
            let names = crate::routes::codec::CodecSpec::from_plan(plan).param_names();
            let index = text(1).and_then(|name| names.iter().position(|n| n == name));
            let index = index.ok_or("params() needs the literal name of a path parameter")?;
            let list = format!("{}.stack.flatMap(e=>e[4][{index}]||[])", args[0].js);
            Ok(entry(list, false))
        }
        Disposition::Elsewhere(_) if plan.router.is_some() && crate::routes::moves_router(f) => {
            Ok(entry(router_move(plan, f, &args), false))
        }
        Disposition::Elsewhere(_) if plan.router.is_some() && f != Stdlib::PerformanceNow => {
            if f == Stdlib::EncodeRouteSegment && (args[0].number_text || args[0].bool_text) {
                let mut e = args.into_iter().next().unwrap();
                if e.number_text {
                    e.js = format!("{}.replace('+','%2B')", e.js);
                    e.const_literal = false;
                    // Only `+` in scientific notation (`1e+21`) escapes to `%2B` (+2 bytes).
                    e.text_bound = e.text_bound.map(|b| b + 2);
                }
                e.number_text = false;
                e.bool_text = false;
                e.scalar = true;
                Ok(e)
            } else {
                let mut route = entry(crate::routes::call(plan, f, &args)?, false);
                if f == Stdlib::EncodeRouteSegment {
                    // Even a short segment can contain a forbidden separator.
                    *traps |= ordered;
                    // Each UTF-8 byte needs at most one percent triplet.
                    route.text_bound = args[0].text_bound.and_then(|n| n.checked_mul(3));
                }
                Ok(route)
            }
        }
        _ => Err(format!("resource standard function:{f:?}")),
    }?;
    if let Some(steps) = steps {
        value.js = steps;
        value.const_literal = false;
    }
    value.style_type = style_type;
    value.empty = empty;
    // The escape helper checks expansion before allocating its output on every path.
    if ordered && f == Stdlib::EscapeHtml {
        *traps = true;
    } else if ordered
        && super::calls::check(f) == super::calls::CallCheck::StringExtent
        && value
            .text_bound
            .is_none_or(|b| b > exact_plan::strings::MAX_STRING)
    {
        Helper::CheckedText.require(plan);
        *traps = true;
        value.js = format!("$checkedText({})", value.js);
        value.const_literal = false;
    }
    Ok(value)
}

#[cfg(test)]
#[path = "expr_print_tests.rs"]
mod tests;

#[test]
fn literal_bounds_ignore_quoted_brackets_and_keep_hidden_values_checked() {
    let limit = MAX_VALUE_DEPTH as usize;
    let nested = |n| format!("{}\"[$ct_\"{}", "[".repeat(n), "]".repeat(n));
    assert!(bounded_const_literal(&nested(limit)));
    assert!(!bounded_const_literal(&nested(limit + 1)));
    assert!(!bounded_const_literal("[$ct_0123456789ab]"));
}
