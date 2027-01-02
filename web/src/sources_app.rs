//! The replies of app.ts, which can hold objects of its own.
use super::{decode_reply, engine_words, holds_record, Marks};
use crate::plan::Plan;
use crate::resource::Checked;
use exact_plan::TypesId;

/// Decode a reply that can hold objects of app.ts. `app` is the script's test for one.
pub(crate) fn decode_app(
    plan: &Plan,
    ty: TypesId,
    path: &str,
    app: Option<&str>,
    marks: Marks<'_>,
) -> Checked<String> {
    decode_reply(plan, ty, "v", Some(path), false, app, marks, true)
}

/// `$fields` reads the records of app.ts as a native app does, in the order of their type. Only a
/// field with a default must be the record's own. JSON has no other fields: a name that every
/// object inherits, such as `constructor`, is missing from it.
const APP_FIELDS: &str = "function $fields(value,names,app,reads,kinds,scalar){if(!value||typeof value!=='object'||Array.isArray(value))throw Error('expected an object, got '+(Array.isArray(value)?'an array':value===null?'null':typeof value));return names.map((n,i)=>{const decode=reads[i],kind=kinds[i],v=app&&kind<2||Object.hasOwn(value,n)?value[n]:undefined;if(!app&&v===undefined&&!kind)throw Error('field `'+n+'` is missing');try{return typeof decode==='string'?scalar(v,decode):decode(v)}catch(error){throw Error('field `'+n+'`: '+error.message)}})}";

/// The reader of app.ts's records. A marked list must tell an exception that a getter throws from
/// a value of the wrong type, so its app reads each field with `$own`.
pub(crate) fn app_fields(plan: &Plan) -> String {
    let fields = engine_words(plan, APP_FIELDS.into());
    if !plan.has_skipped_lists() {
        return fields;
    }
    fields.replacen("?value[n]:", "?$own(value,n):", 1)
}

/// The test for a resource that app.ts answers. A package operation answers with JSON.
pub(crate) fn app_reply(plan: &Plan, row: &exact_plan::ResourcesRow) -> Option<&'static str> {
    (crate::app_data::esm::resource(plan, row) && plan.module_named(plan.str(row.source)).is_none())
        .then_some("1")
}

/// Whether a mutation sends to a function of app.ts.
pub(crate) fn sends_app(plan: &Plan, mutation: usize) -> bool {
    let module = &plan.facts.app_module;
    if module.exports.is_empty() {
        return false;
    }
    let mutations = plan.facts.app_mutations.get_or_init(|| {
        let mut found = std::collections::BTreeSet::new();
        for op in exact_plan::bytecode::instructions(&plan.code_bytes()).flatten() {
            if op.op == exact_plan::Opcode::Send && (op.args[0] as usize) < plan.mutations.len() {
                let name = plan.str(exact_plan::StrId(op.args[1] as u32));
                if module.has_source(name) && plan.module_named(name).is_none() {
                    found.insert(op.args[0] as usize);
                    if found.len() == plan.mutations.len() {
                        break;
                    }
                }
            }
        }
        found
    });
    mutations.contains(&mutation)
}

/// Whether app.ts can answer a resource or a mutation with a record.
pub(crate) fn app_records(plan: &Plan) -> bool {
    plan.resources
        .iter()
        .any(|r| app_reply(plan, r).is_some() && holds_record(plan, r.ty))
        || (plan.mutations.iter().enumerate())
            .any(|(i, m)| holds_record(plan, m.ty) && sends_app(plan, i))
}
