use super::{collect, entry, known, quote, Checked, Entry, Helper};
use crate::events::Template;
use crate::projection::props::{html_attribute, part_rule};
use crate::{active, plan::Plan};
use exact_kernel_style::PropValue;
use exact_plan::bytecode::Instruction;
use exact_plan::{Code, Opcode, Stdlib, Value};
use std::fmt::Write;
use std::ops::Range;

#[path = "dataset-format.rs"]
mod format;

// A binding elsewhere supplies the attribute or style for these compiler markers.
fn marker(word: &str) -> bool {
    word == contract_lower::dataset::HINT_CHOICES_KEY
        || contract_lower::part_colors::property(word).is_some()
}

pub(crate) fn attributes(
    plan: Option<&Plan>,
    value: &PropValue,
    custom: &mut String,
) -> Result<String, String> {
    let invalid = "dataset needs a record of text values";
    let text = value.as_str().ok_or(invalid)?;
    let data: std::collections::BTreeMap<String, String> =
        serde_json::from_str(text).map_err(|_| invalid)?;
    let mut out = String::new();
    for (word, value) in data {
        if marker(&word) {
            continue;
        }
        let name = field_name(&word)?;
        if name.starts_with("--") {
            if !value.is_empty() && contract_lower::dataset::custom_value(&value) {
                write!(custom, "{name}:{value};").unwrap();
            }
            continue;
        }
        if let Some(plan) = plan {
            part_rule(plan, &name, &value)?;
        }
        if value.contains('\0') {
            return Err(format!("{name} needs text without NUL"));
        }
        out.push_str(&html_attribute(&name, &value).replace('\r', "&#13;"));
    }
    Ok(out)
}

pub(crate) fn collect_dataset(
    plan: &Plan,
    code: Code,
    scope: &super::Scope,
) -> (String, Vec<String>) {
    if let Some(folded) = constant_dataset(plan, code) {
        return match folded {
            Ok(value) => (value, vec![]),
            Err(why) => (String::new(), vec![why]),
        };
    }
    let mut scope = scope.clone();
    scope.authored_data = Scope::Live;
    collect(plan, code, &scope)
}

/// Lower `Opcode::NativeProps` for an admitted `NodeType::NativeView` into a JS object literal
/// of strings, including JSON for typed lists and records, as in `exact_core_eval::native_props`.
pub(crate) fn collect_native_props(
    plan: &Plan,
    code: Code,
    scope: &super::Scope,
) -> Checked<String> {
    if let Some(map) = constant_fields(plan, code) {
        let fields = crate::resource::comma(
            map.into_iter()
                .map(|(k, v)| format!("{}:{}", quote(&k), quote(&v))),
        );
        return Ok(format!("({{{fields}}})"));
    }
    let mut scope = scope.clone();
    scope.authored_data = Scope::NativeView;
    let (js, errors) = collect(plan, code, &scope);
    errors.into_iter().next().map_or(Ok(js), Err)
}

// NativeProps keys are sorted, so a custom name comes first.
fn declares_custom(plan: &Plan, b: &exact_plan::BindingsRow) -> bool {
    crate::projection::props::dataset(b)
        && exact_plan::bytecode::instructions(plan.code(b.expr))
            .next()
            .and_then(Result::ok)
            .is_some_and(|i| {
                i.op == Opcode::Str
                    && plan
                        .str(exact_plan::StrId(i.args[0] as u32))
                        .starts_with("--")
            })
}

// The initial stylesheet and its retirement must agree across the whole app.
pub(crate) fn has_custom_properties(plan: &Plan) -> bool {
    *plan
        .facts
        .custom_properties
        .get_or_init(|| plan.bindings.iter().any(|b| declares_custom(plan, &b)))
}

// A sibling can mount a different arm. Lower its published bindings once
// in isolation so a folded property beside live data selects no writer.
// Keep the writer if the expression needs its enclosing row to lower.
pub(crate) fn split_custom_writer(plan: &Plan) -> bool {
    has_custom_properties(plan)
        && *plan.facts.split_custom_writer.get_or_init(|| {
            let draft = Plan::new(plan);
            plan.view_bindings()
                .filter(|b| declares_custom(plan, b))
                .any(|b| {
                    let (_, errors) = collect_dataset(&draft, b.expr, &Default::default());
                    !errors.is_empty() || Helper::Custom.needed(&draft)
                })
        })
}

pub(crate) fn guarded_dataset_resources(plan: &Plan) -> bool {
    !plan.resources.is_empty()
        && plan.router.is_none()
        && plan.view_bindings().any(|binding| {
            crate::projection::props::dataset(&binding) && dataset_reads_runtime(plan, binding.expr)
        })
}

fn dataset_reads_runtime(plan: &Plan, code: Code) -> bool {
    plan.any_instruction(vec![code], |i| match i.op {
        Opcode::LoadSlot
        | Opcode::LoadItem
        | Opcode::LoadIndex
        | Opcode::LoadBound
        | Opcode::LoadParam => true,
        Opcode::Call => Stdlib::from_wire(i.args[0] as u8).is_some_and(active::reads_host),
        op => active::reads_request_state(op),
    })
}

fn constant_fields(plan: &Plan, code: Code) -> Option<std::collections::BTreeMap<String, String>> {
    if dataset_reads_runtime(plan, code) {
        return None;
    }
    let value = crate::bindings::constant_value(plan, code)?;
    serde_json::from_str(value.as_str()?).ok()
}

fn constant_dataset(plan: &Plan, code: Code) -> Option<Checked<String>> {
    let fields = constant_fields(plan, code)?;
    let values = fields.into_iter().flat_map(|(word, value)| {
        [
            known(Value::str(&word)).unwrap(),
            known(Value::str(&value)).unwrap(),
        ]
    });
    Some(lower(plan, values.collect()).map(|value| value.js))
}

pub(super) fn definitions() -> String {
    format!(
        "const $dataLimit={};{}",
        exact_plan::bytecode::MAX_STRING,
        Helper::Data.source()
    )
}

fn lower(plan: &Plan, pairs: Vec<Entry>) -> Checked<Entry> {
    let mut fields = Vec::with_capacity(pairs.len() / 2);
    let mut dynamic = false;
    let mut custom = false;
    let mut pairs = pairs.into_iter();
    while let (Some(key), Some(value)) = (pairs.next(), pairs.next()) {
        let name = word(&key)?;
        dynamic |= value.value.is_none();
        if let Some(field) = attribute(plan, &name, value)? {
            custom |= name.starts_with("--");
            fields.push(field);
        }
    }
    let mut result = object(fields, dynamic);
    if custom {
        Helper::Custom.require(plan);
        result.js = format!("$customData({})", result.js);
    }
    Ok(result)
}

fn word(key: &Entry) -> Checked<String> {
    let raw = key
        .value
        .as_ref()
        .and_then(Value::as_str)
        .ok_or_else(|| "dataset needs a declared data word".to_string())?;
    field_name(raw)
}

pub(crate) fn field_name(raw: &str) -> Checked<String> {
    if raw.starts_with("--") {
        contract_lower::dataset::custom_name(raw)?;
        return Ok(raw.to_owned());
    }
    if matches!(
        raw,
        "exact-gesture"
            | contract_lower::dataset::BAR_ACTION_KEY
            | contract_lower::dataset::PAN_KEY
            | contract_lower::dataset::HINT_CHOICES_KEY
    ) {
        return Ok(format!("data-{raw}"));
    }
    crate::projection::props::data_name(raw)
}

// A live hint can switch to a size absent from the first document.
fn hint_rules(plan: &Plan, name: &str, value: &Entry) -> Checked<()> {
    if let Some((_, yes, no)) = value.choice.as_deref() {
        hint_rules(plan, name, yes)?;
        return hint_rules(plan, name, no);
    }
    let text = value
        .value
        .as_ref()
        .and_then(format::text)
        .ok_or("expected a choice between hint sizes")?;
    match text {
        Some(text) => part_rule(plan, name, &text),
        None => Ok(()),
    }
}

fn attribute(plan: &Plan, name: &str, value: Entry) -> Checked<Option<String>> {
    if name.strip_prefix("data-").is_some_and(marker) {
        return Ok(None);
    }
    let key = quote(name);
    let text = match value.value {
        Some(value) => match format::text(&value) {
            Some(Some(text)) => {
                crate::projection::props::part_rule(plan, name, &text)?;
                quote(&text)
            }
            Some(None) => return Ok(None),
            // A folded custom value follows the same omission rule as a live one.
            None if name.starts_with("--") => return Ok(None),
            None => {
                return Err(format!(
                    "{name} needs text, a number or a boolean without NUL"
                ));
            }
        },
        None => {
            if name.strip_prefix("data-") == Some(contract_lower::dataset::HINT_SIZE_KEY) {
                hint_rules(plan, name, &value)?;
            }
            Helper::Data.require(plan);
            if name.starts_with("--") {
                format!("$customValue({})", value.js)
            } else {
                format!("$dataValue({key},{})", value.js)
            }
        }
    };
    Ok(Some(format!("{key}:{text}")))
}

fn object(fields: Vec<String>, checked: bool) -> Entry {
    let fields = fields.join(",");
    let js = if checked {
        format!("$dataObject({{{fields}}})")
    } else {
        format!("({{{fields}}})")
    };
    entry(js, false)
}

// NativeProps carries the field order in the key. Generate the projection once
// so the widget sees named records even when a nested list changes.
fn native_json(schema: &serde_json::Value, value: &str) -> Checked<String> {
    if schema == 0 {
        return Ok(value.into());
    }
    if let Some(inner) = schema.get("o") {
        let some = native_json(inner, value)?;
        return Ok(format!("({value}==null?undefined:{some})"));
    }
    if let Some(item) = schema.get("l") {
        let body = native_json(item, "x")?;
        return Ok(format!("{value}.map(x=>({body}))"));
    }
    let fields = schema["r"].as_array().ok_or("invalid native prop schema")?;
    let mut members = Vec::new();
    for (i, field) in fields.iter().enumerate() {
        let name = field[0].as_str().ok_or("missing native prop field")?;
        let member = native_json(&field[1], &format!("{value}[{i}]"))?;
        members.push(format!("[{}]:{member}", quote(name)));
    }
    Ok(format!("{{{}}}", members.join(",")))
}

// If every value is required, a single object literal replaces a spread per
// live field. Keep the original omission rules for the entire object otherwise.
fn required_props(plan: &Plan, scope: &super::Scope, inputs: &[Instruction]) -> bool {
    use exact_plan::TypeKind;
    let declared = |op: &Instruction| {
        let id = op.args[0] as usize;
        match op.op {
            Opcode::LoadDerive => Some(plan.derives[id].ty),
            Opcode::LoadSlot => Some(plan.slots[id].ty),
            _ => None,
        }
    };
    let item = |depth| {
        let region = plan.region(scope.frame_region(depth)?);
        if region.kind != exact_plan::RegionKind::Each {
            return None;
        }
        let subject = crate::plan::direct(plan, region.subject)?;
        let list = plan.type_(declared(&subject)?);
        (list.kind == TypeKind::List).then_some(list.elem)?
    };
    let mut ops = inputs.iter().peekable();
    while let Some(key) = ops.next() {
        let Some(value) = ops.next().filter(|_| key.op == Opcode::Str) else {
            return false;
        };
        let ty = match value.op {
            Opcode::Str | Opcode::Bool | Opcode::Number => continue,
            Opcode::LoadItem => item(value.args[0]),
            _ => declared(value),
        };
        let Some(mut ty) = ty else { return false };
        while let Some(field) = ops.next_if(|i| i.op == Opcode::Field) {
            let Some(next) = plan.field_type(ty, field.args[0] as usize) else {
                return false;
            };
            ty = next;
        }
        if !matches!(
            plan.type_(ty).kind,
            TypeKind::String | TypeKind::Number | TypeKind::Bool
        ) {
            return false;
        }
    }
    true
}

fn lower_native(plan: &Plan, pairs: Vec<Entry>, required: bool) -> Checked<Entry> {
    let mut fields = Vec::with_capacity(pairs.len() / 2);
    let mut pairs = pairs.into_iter();
    while let (Some(key), Some(value)) = (pairs.next(), pairs.next()) {
        if let Some(Value::List(pair)) = &key.value {
            let [name, shape] = &pair[..] else {
                return Err("invalid native prop key".into());
            };
            let name = quote(name.as_str().ok_or("missing native prop name")?);
            let schema = serde_json::from_str(shape.as_str().ok_or("missing native prop schema")?)
                .map_err(|e| e.to_string())?;
            let json = native_json(&schema, "v")?;
            fields.push(format!(
                "...(v=>v==null?{{}}:{{[{name}]:JSON.stringify({json})}})({})",
                value.js
            ));
            continue;
        }
        let Some(key_name) = key.value else {
            Helper::Data.require(plan);
            fields.push(format!(
                "...((k,v)=>{{if(v===null)return {{}};if(typeof k!=='string')throw Error('native view prop name needs text');return {{[k]:$dataValue(k,v)}}}})({},{})",
                key.js, value.js
            ));
            continue;
        };
        let raw_key = key_name
            .as_str()
            .ok_or("native view prop name needs text")?;
        let quoted_key = quote(raw_key);
        match value.value {
            Some(v) => match format::text(&v) {
                Some(Some(text)) => fields.push(format!("{quoted_key}:{}", quote(&text))),
                Some(None) => {}
                None => {
                    return Err(format!(
                        "native view prop `{raw_key}` needs text, a number or a boolean without NUL"
                    ));
                }
            },
            None => {
                Helper::Data.require(plan);
                let text = format!("$dataValue({quoted_key},{})", value.js);
                fields.push(if required && raw_key != "__proto__" {
                    format!("{quoted_key}:{text}")
                } else {
                    format!("...((v)=>v===null?{{}}:{{{quoted_key}:v}})({text})")
                });
            }
        }
    }
    Ok(entry(format!("({{{}}})", fields.join(",")), false))
}

pub(super) fn project_record(mut fields: Vec<Entry>, next: Option<&Instruction>) -> Checked<Entry> {
    let index = next
        .filter(|op| op.op == Opcode::Field)
        .map(|op| op.args[0] as usize)
        .filter(|&index| index < fields.len())
        .ok_or("data attributes need a direct field read from a constructed record")?;
    let selected = fields.swap_remove(index);
    if fields.iter().any(|field| field.value.is_none()) {
        return Err("construct only the selected field for a data attribute, or make the other fields constant".into());
    }
    Ok(selected)
}

#[derive(Clone, Default)]
pub(super) enum Scope {
    #[default]
    Off,
    Live,
    NativeView,
}

impl Scope {
    pub(super) fn live(&self) -> bool {
        matches!(self, Self::Live)
    }

    pub(super) fn enabled(&self) -> bool {
        !matches!(self, Self::Off)
    }

    pub(super) fn group(&self, ops: &[Instruction], at: usize) -> bool {
        self.enabled() && at + 2 == ops.len() && ops[at + 1].op == Opcode::Return
    }
}

impl super::Scope {
    pub(super) fn lower_group(
        &self,
        plan: &Plan,
        stack: &mut Vec<Entry>,
        count: u32,
        inputs: &[Instruction],
    ) -> Checked<Entry> {
        let start = stack
            .len()
            .checked_sub(count as usize * 2)
            .ok_or("dataset word and value arguments")?;
        let pairs = stack.split_off(start);
        if matches!(self.authored_data, Scope::NativeView) {
            lower_native(plan, pairs, required_props(plan, self, inputs))
        } else {
            lower(plan, pairs)
        }
    }
}

struct Word {
    name: String,
    range: Range<usize>,
}

fn layout_words(plan: &Plan, code: Code) -> Checked<Vec<Word>> {
    let ops = crate::plan::decode(plan, code).map_err(|e| format!("{e:?}"))?;
    let [.., group, last] = ops.as_slice() else {
        return Err("dataset needs a group".into());
    };
    if group.op != Opcode::NativeProps || last.op != Opcode::Return {
        return Err("dataset needs a group".into());
    }
    // The group reads keys from even slots. Keep only the last writer
    // to each slot. It must be a literal that no forward jump can skip.
    // The branch walk skips callback bodies and carries only the depth.
    let mut keys = Vec::new();
    let mut furthest = 0;
    let mut reached = false;
    let complete = exact_plan_analysis::arguments::forward(
        ops.iter().copied().map(Some),
        |depth: &mut usize, incoming| (*depth == incoming).then_some(()),
        |depth, op| {
            let (count, pushes) = plan.stack_effect(op)?;
            if op.pc == group.pc {
                reached = *depth == count;
                keys.truncate(count / 2);
                return Some(());
            }
            *depth = depth.checked_sub(count)?;
            if matches!(
                op.op,
                Opcode::Jump | Opcode::JumpIfFalse | Opcode::JumpIfNone
            ) {
                furthest = furthest.max(op.args[0] as usize);
            }
            if pushes {
                if *depth % 2 == 0 {
                    keys.resize(*depth / 2, None);
                    keys.push((op.op == Opcode::Str && op.pc >= furthest).then_some(op.pc));
                }
                *depth += 1;
            }
            Some(())
        },
    );
    if !reached || complete != Some(true) || keys.len() != group.args[0] as usize {
        return Err("dataset word and value arguments".into());
    }
    let mut end = group.pc;
    let mut words = Vec::with_capacity(keys.len());
    let mut ranges = ops.windows(2).rev();
    for key in keys.into_iter().rev() {
        let pair = key
            .and_then(|pc| ranges.find(|pair| pair[0].pc == pc))
            .ok_or("dataset needs a literal bytecode key")?;
        let start = pair[1].pc;
        if start >= end {
            return Err("dataset needs a complete value for every key".into());
        }
        words.push(Word {
            name: field_name(plan.str(exact_plan::StrId(pair[0].args[0] as u32)))?,
            range: start..end,
        });
        end = pair[0].pc;
    }
    words.reverse();
    Ok(words)
}

pub(crate) fn block_handles(plan: &Plan, site: usize) -> Checked<bool> {
    has_key(plan, site, contract_lower::dataset::BLOCK_HANDLES_KEY)
}

pub(crate) fn has_key(plan: &Plan, site: usize, key: &str) -> Checked<bool> {
    let Some(binding) =
        crate::projection::props::binding(plan, site, exact_kernel_style::PropId::Dataset)
    else {
        return Ok(false);
    };
    let code = binding.expr;
    if !plan.any_instruction(vec![code], |op| {
        op.op == Opcode::Str && plan.str(exact_plan::StrId(op.args[0] as u32)) == key
    }) {
        return Ok(false);
    }
    Ok(layout_words(plan, code)?
        .iter()
        .any(|word| word.name.strip_prefix("data-") == Some(key)))
}

/// Reserved CSS declarations stay literal beside live data words.
pub(crate) fn surface_parts<'a>(
    plan: &'a Plan,
    code: Code,
) -> Checked<Vec<(&'static str, &'a str)>> {
    use contract_lower::dataset::{FRAME_SIZING, FRAME_SIZING_KEY};
    use exact_plan::{Opcode, StrId};
    let property = |key: &str| match key {
        FRAME_SIZING_KEY => Some(FRAME_SIZING),
        _ => contract_lower::part_colors::property(key),
    };
    let bytes = plan.code(code);
    let string = |i: Instruction| (i.op == Opcode::Str).then(|| plan.str(StrId(i.args[0] as u32)));
    if !exact_plan::bytecode::instructions(bytes)
        .flatten()
        .filter_map(&string)
        .any(|s| property(s).is_some())
    {
        return Ok(Vec::new());
    }
    let mut parts = Vec::new();
    for Word { name, range } in layout_words(plan, code)? {
        if let Some(prop) = name.strip_prefix("data-").and_then(property) {
            let mut ops = exact_plan::bytecode::instructions(&bytes[range]);
            let text = ops
                .next()
                .and_then(Result::ok)
                .and_then(&string)
                .filter(|_| ops.next().is_none())
                .ok_or_else(|| format!("{prop} needs a literal value"))?;
            parts.push((prop, text));
        }
    }
    Ok(parts)
}

pub(crate) fn snapshot_words(plan: &Plan, code: Code) -> Checked<Vec<String>> {
    if !dataset_reads_runtime(plan, code) {
        return Ok(Vec::new());
    }
    let words = layout_words(plan, code)?;
    Ok(words
        .into_iter()
        .filter_map(|Word { name, range }| {
            let value = Code {
                offset: code.offset + range.start as u32,
                len: range.len() as u32,
            };
            dataset_reads_runtime(plan, value).then_some(name)
        })
        .collect())
}

pub(crate) fn guard_resource_turn(
    plan: &Plan,
    js: &mut String,
    mut runtime: String,
    finite: bool,
) -> Checked<String> {
    let values =
        crate::resource::comma((0..crate::resource::slots(plan).len()).map(|i| format!("s{i}")));
    js.push_str(&format!(
        "const read=()=>[{values}],restore=v=>{{[{values}]=v}};"
    ));
    js.push_if(finite, include_str!("finite.js"));
    // A refresh asks nothing of a resource whose gate is closed, so it marks nothing pending.
    let turn = include_str!("resource-turn.js");
    if plan.resources.iter().any(|r| !r.gate.is_empty()) {
        js.push_str(&crate::active::events::replace_once(
            turn,
            "resource.pending=true;resource.failed=false;",
            "if(!resource.gate())return;resource.pending=true;resource.failed=false;",
        )?);
    } else {
        js.push_str(turn);
    }
    let handled =
        crate::resource::sources::handle_length(plan, "resources.indexOf(resource)", false);
    let mark_failed = format!("{handled}resource.pending=false;resource.failed=true;resource.failure=['error',turn.error.message,'']");
    let fail = format!("const fail=()=>{{{mark_failed}}};turn(fail)==='CommitRefused'&&fail()");
    let recover = if plan.resources.is_empty() {
        format!("{{{fail}}}return verdict;")
    } else if infallible_status_recovery(plan) {
        format!("{{turn(()=>{{{mark_failed};}});}}return verdict=result;")
    } else {
        format!("{{{fail};}}return verdict=result;")
    };
    let settle = format!("if(!kind)resource.value=value;}});if(result==='CommitRefused'){recover}");
    runtime.patch_all(&[
        (
            "entry.status='Consumed';resource.pending=false;",
            "entry.status='Consumed';const result=turn(()=>{resource.pending=false;",
        ),
        (
            "if(!kind)resource.value=value;gates();render();return 'Accepted';",
            settle.as_str(),
        ),
        (
            "if(resource.enabled)ask(index,before===false);else cancel(resource);",
            "effects.push(()=>{if(resource.enabled)ask(index,before===false);else cancel(resource);});",
        ),
        ("gates();render();", "turn(()=>{});"),
    ])?;
    Ok(runtime)
}

fn infallible_status_recovery(plan: &Plan) -> bool {
    // Recovery restores the last accepted inputs and changes only status.
    // An ungated source has no gate evaluation that could refuse that change.
    if plan.resources.len() != 1 || !plan.resources[0].gate.is_empty() {
        return false;
    }
    let inputs = plan
        .view_bindings()
        .filter(|b| {
            b.kind != exact_plan::BindingKind::Prop
                || b.id != exact_kernel_style::PropId::Text as u16
                || !status_text(plan, b.expr)
        })
        .map(|b| b.expr)
        .chain(plan.regions.iter().flat_map(|r| [r.subject, r.key]))
        .chain(plan.derives.iter().map(|d| d.body))
        .chain(
            plan.view_handlers()
                .flat_map(|h| crate::active::handler_codes(plan, &h)),
        )
        .collect();
    !plan.any_instruction(inputs, |i| {
        i.op != Opcode::LoadResource && crate::active::reads_resource(i.op)
    })
}

fn status_text(plan: &Plan, code: Code) -> bool {
    use Opcode::{
        BindLocal, Call, DropLocal, FailedResource, FailureResource, Field, Jump, JumpIfNone,
        LoadLocal, PendingResource, Pop, Return, Str, Unwrap,
    };
    let mut instructions = exact_plan::bytecode::instructions(plan.code(code)).map(Result::unwrap);
    let Some(status) = instructions.next() else {
        return false;
    };
    match status.op {
        PendingResource | FailedResource => {
            instructions
                .next()
                .is_some_and(|i| i.op == Call && i.args[0] == Stdlib::ToString as u64)
                && instructions.map(|i| i.op).eq([Return])
        }
        // An option match that reads the failure code or prints a literal.
        FailureResource => {
            let tail: Vec<_> = instructions.collect();
            tail.iter().map(|i| i.op).eq([
                JumpIfNone, Unwrap, BindLocal, LoadLocal, Field, DropLocal, Jump, Pop, Str, Return,
            ]) && tail[0].args[0] == tail[7].pc as u64
                && tail[3].args[0] == 0
                && tail[4].args[0] == 0
                && tail[6].args[0] == tail[9].pc as u64
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "dataset_tests.rs"]
mod tests;
