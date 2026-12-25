//! Opt-in Web Storage persistence for root `state ... persist` slots (`LLP 1116` D5).
//!
//! Emits zero bytes on plans with no `slot.persist` (`P9`), decodes stored values fail-closed
//! against each slot's declared type (falling back to the slot initializer on
//! malformed or type-mismatched storage), and writes only after a turn commits (`P13`).
use crate::resource::quote;
use crate::{census::Census, plan::Plan};
use exact_kernel_style::PropId;
use exact_plan::{TypeKind, TypesId};

#[path = "web_settings.rs"]
mod settings;
pub use settings::TestSettings;
pub(crate) use settings::{runtime, Settings};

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
            let holds = holds(plan, ty, "v[1]")?;
            format!("(v=>v?.[0]==={}&&{holds}?v[1]:undefined)", quote(shape))
        }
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

/// Save persisted slots at the outer commit marker. A nested blur can still roll back
/// if the browser refuses the enclosing history write.
pub(crate) fn wire_commit(has_persisted: bool, template: &str) -> Result<String, String> {
    let save = if has_persisted { "persistSave();" } else { "" };
    crate::active::events::replace_once(template, "/*persist.commit*/", save)
}
