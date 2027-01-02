//! Opt-in Web Storage persistence for root `state ... persist` slots (`LLP 1116` D5) and,
//! in the storage of one tab, `state ... restore` slots (`LLP 1172.009` E8).
//!
//! Emits zero bytes on plans with no `slot.persist` (`P9`), decodes stored values fail-closed
//! against each slot's declared type (falling back to the slot initializer on
//! malformed or type-mismatched storage), and writes only after a turn commits (`P13`).
use crate::resource::quote;
use crate::{census::Census, plan::Plan};
use exact_kernel_style::PropId;
use exact_plan::{bytecode::Instruction, Opcode, StrId, TypeKind, TypesId};
use std::collections::BTreeSet;

#[path = "web_settings.rs"]
mod settings;
pub use settings::TestSettings;
pub(crate) use settings::{key, runtime, window_slots, Settings};

/// The names of the root `state ... restore` slots of an authored plan.
pub(crate) fn restored(plan: &exact_plan::Plan) -> BTreeSet<String> {
    let rows = plan.restoration_state.iter();
    rows.map(|row| plan.str(plan.slot(row.slot).name).to_owned())
        .collect()
}

/// A page starts a `restore` slot as it does a `persist` one, so what holds for the first value
/// of one holds for the other. Only the storage differs, which [`restored`] tells.
pub(crate) fn lower(plan: &mut exact_plan::Plan) {
    for row in std::mem::take(&mut plan.restoration_state).iter() {
        plan.slots[row.slot.0 as usize].persist = true;
    }
}

/// Root persisted slot `(reached_index, plan_slot_id)` pairs eligible for Web Storage.
pub(crate) fn eligible_slots(plan: &Plan, census: &Census, reached: &[u32]) -> Vec<(usize, u32)> {
    if !standalone(plan, census) {
        return Vec::new();
    }
    reached
        .iter()
        .enumerate()
        .filter_map(|(i, &id)| persisted_root(plan, id).then_some((i, id)))
        .collect()
}

fn standalone(plan: &Plan, census: &Census) -> bool {
    census.embed.is_none() && census.fragment.is_none() && plan.facts.cold_region.is_none()
}

/// The assignments that give each `restore` slot its declared value again.
pub(crate) fn declared_values(plan: &Plan, census: &Census) -> String {
    let rows = eligible_slots(plan, census, &crate::resource::slots(plan));
    let mut code = String::new();
    for (row, (index, id)) in rows.into_iter().enumerate() {
        if census
            .restored
            .contains(plan.str(plan.slots[id as usize].name))
        {
            code += &format!("s{index}=PERSIST_SLOTS[{row}].initial;");
        }
    }
    code
}

/// The script that removes every `restore` state from the storage of the tab.
pub(crate) fn drop_restored(census: &Census) -> Option<String> {
    let id = census.app_id.as_deref();
    let keys = census.restored.iter().map(|name| quote(&key(id, name)));
    let drop: String = keys
        .map(|key| format!("sessionStorage.removeItem({key});"))
        .collect();
    (!drop.is_empty()).then(|| format!("try{{{drop}}}catch{{}}\n"))
}

/// `script` with the [`drop_restored`] of its app.
pub(crate) fn with_drop(script: &str, drop: Option<&str>) -> String {
    script.replace("/*app.restored*/\n", drop.unwrap_or_default())
}

/// Whether the page that `census` describes keeps the slot `id`.
pub(crate) fn persisted(plan: &Plan, census: &Census, id: u32) -> bool {
    standalone(plan, census) && persisted_root(plan, id)
}

fn persisted_root(plan: &Plan, id: u32) -> bool {
    let slot = &plan.slots[id as usize];
    slot.persist && slot.owner.is_none()
}

pub(crate) fn persisted_field(plan: &Plan, census: &Census, site: usize) -> bool {
    standalone(plan, census)
        && crate::projection::props::binding(plan, site, PropId::Value).is_some_and(|binding| {
            crate::derive::dependencies(plan, binding.expr)
                .into_iter()
                .any(|id| persisted_root(plan, id))
        })
}

/// Whether `plan` declares any root `state ... persist` slot.
pub(crate) fn has_persisted_slots(plan: &Plan) -> bool {
    plan.slots.iter().any(|s| s.persist && s.owner.is_none())
}

/// The JavaScript condition that the parsed value `v` is one of type `ty`.
fn holds(plan: &Plan, ty: TypesId, v: &str) -> Option<String> {
    let row = plan.type_(ty);
    Some(match row.kind {
        TypeKind::Bool => format!("typeof {v}==='boolean'"),
        TypeKind::Number => format!("Number.isFinite({v})"),
        TypeKind::String if row.fields.is_empty() => format!("typeof {v}==='string'"),
        TypeKind::String => {
            let variants: Vec<_> = row
                .fields
                .iter()
                .map(|id| quote(plan.str(plan.field(id).name)))
                .collect();
            format!("[{}].includes({v})", variants.join(","))
        }
        TypeKind::Option => format!("({v}===null||{})", holds(plan, row.elem?, v)?),
        TypeKind::List => {
            let bound = plan
                .list_maximum(ty)
                .map(|n| format!("{v}.length<={n}&&"))
                .unwrap_or_default();
            let item = holds(plan, row.elem?, "v")?;
            format!("Array.isArray({v})&&{bound}{v}.every(v=>{item})")
        }
        TypeKind::Record => {
            let mut all = format!("Array.isArray({v})&&{v}.length==={}", row.fields.len);
            for (i, id) in row.fields.iter().enumerate() {
                all.push_str("&&");
                all.push_str(&holds(plan, plan.field(id).ty, &format!("{v}[{i}]"))?);
            }
            all
        }
        TypeKind::Unit => return None,
    })
}

/// Read a parsed value of type `ty`, or `undefined` when it does not fit. One that holds a
/// record is kept beside its shape (`exact_plan_observe::record_shape`).
fn slot_decoder(plan: &Plan, ty: TypesId, shape: Option<&str>) -> Option<String> {
    Some(match shape {
        None => format!("(v=>{}?v:undefined)", holds(plan, ty, "v")?),
        Some(shape) => {
            let valid = holds(plan, ty, "v[1]")?;
            let target = record_reader(plan, ty)?;
            let mapped = holds(plan, ty, "r")?;
            format!("(v=>{{if(!Array.isArray(v)||v.length!==2)return undefined;if(v[0]==={shape})return {valid}?v[1]:undefined;const r=persistRecord(v?.[0],{target},v?.[1]);return {mapped}?r:undefined;}})", shape=quote(shape))
        }
    })
}

pub(crate) fn record_reader(plan: &Plan, ty: TypesId) -> Option<String> {
    let row = plan.type_(ty);
    Some(match row.kind {
        TypeKind::Record => {
            let fields = row
                .fields
                .iter()
                .map(|id| {
                    let field = plan.field(id);
                    let fallback = plan
                        .default_for(id)
                        .and_then(|row| plan.default_value(row))
                        .or_else(|| match plan.type_(field.ty).kind {
                            TypeKind::Option => Some(exact_plan::Value::Option(None)),
                            TypeKind::List => Some(exact_plan::Value::list(Vec::new())),
                            _ => None,
                        });
                    let default = fallback
                        .map(|v| {
                            let mut text = String::new();
                            exact_plan_observe::encode(&v, &mut text);
                            format!(",{}", crate::sanitize::escape_inline_script(&text))
                        })
                        .unwrap_or_default();
                    Some(format!(
                        "[{},{}{default}]",
                        quote(plan.str(field.name)),
                        record_reader(plan, field.ty)?
                    ))
                })
                .collect::<Option<Vec<_>>>()?;
            format!("['{{',[{}]]", fields.join(","))
        }
        TypeKind::List => format!("['*',{}]", record_reader(plan, row.elem?)?),
        TypeKind::Option => format!("['?',{}]", record_reader(plan, row.elem?)?),
        TypeKind::Number => "['n']".into(),
        TypeKind::Bool => "['b']".into(),
        TypeKind::String => "['s']".into(),
        TypeKind::Unit => return None,
    })
}

/// Wrap a slot initializer expression with `persistHydrate(...)` when `reached_i` is persisted.
pub(crate) fn wrap_init(persisted: &[(usize, u32)], reached_i: usize, init: String) -> String {
    if persisted.iter().any(|&(ri, _)| ri == reached_i) {
        format!("persistHydrate({reached_i},{init})")
    } else {
        init
    }
}

/// The value that a `forget` stores, which also takes the slot's key away. `after` are the
/// instructions behind the store.
pub(crate) fn forget(plan: &Plan, after: &[Instruction], slot: usize, value: String) -> String {
    match after {
        [name, command, ..] if name.op == Opcode::Str && forgets(plan, command) => {
            format!("persistForget({slot},{value})")
        }
        _ => value,
    }
}

pub(crate) fn forgets(plan: &Plan, op: &Instruction) -> bool {
    op.op == Opcode::Command && plan.str(StrId(op.args[0] as u32)) == exact_plan::FORGET
}

/// Whether a `reset` of this tab stores the persisted values before the other tabs hear of it.
pub(crate) fn fences(plan: &Plan) -> bool {
    let shared = |id: &u32| persisted_root(plan, *id) && !plan.facts.window_slots.contains(id);
    plan.facts.route_options.fresh.is_some()
        && plan.facts.cold_region.is_none()
        && crate::resource::slots(plan).iter().any(shared)
}

/// Save persisted slots at the outer commit marker. A nested blur can still roll back
/// if the browser refuses the enclosing history write.
pub(crate) fn wire_commit(has_persisted: bool, template: &str) -> Result<String, String> {
    let save = if has_persisted { "persistSave();" } else { "" };
    crate::active::events::replace_once(template, "/*persist.commit*/", save)
}

#[cfg(test)]
#[path = "web_persist_tests.rs"]
mod tests;
