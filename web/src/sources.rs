//! Source row kinds and their wire forms. Expressions already lower lists and
//! records; decoding adds JSON shape validation and declared-field projection.
use super::{quote, transactional, Checked};
use crate::active::events::replace_once;
use crate::app_data::esm;
use crate::control_emission::{choose, pick};
use crate::diagnostic::reject_if;
use crate::events::Template;
use crate::expr::{request_expr, request_refusal};
use crate::plan::Plan;
use crate::routes::select_template;
use exact_plan::{Code, MutationMode, ResourcesId, TypeKind, TypesId};

#[path = "sources_app.rs"]
mod app_replies;
pub(crate) use app_replies::{app_fields, app_records, app_reply, decode_app, sends_app};
#[path = "sources_failures.rs"]
mod failure_reads;
#[path = "sources_skipped.rs"]
mod skipped;
pub(crate) use failure_reads::{engine_words, failures, has_messages, misfit, Failures};
pub(crate) use skipped::Marks;
#[path = "sources_pages.rs"]
mod pages;
#[path = "sources_reset.rs"]
mod resets;
pub(crate) use resets::{mark_reset, may_reset, resets_rows};
#[path = "sources_platform.rs"]
mod platform_sources;
#[path = "sources_requests.rs"]
mod requests;
pub(crate) use initial_state::{constant, delayed_roots, initial, root_initializers};
use requests::request_helpers;
pub(crate) use requests::{carried, graphql, limit, request, request_helpers_js};
#[path = "sources_state.rs"]
mod initial_state;
#[cfg(test)]
use initial_state::state;
#[path = "viewport_topology.rs"]
mod topology;
#[cfg(test)]
pub(crate) use pages::page_helpers;
pub(crate) use pages::row as paginated_row;
pub(crate) use platform_sources::{
    guard_sources, guards_read, guards_wait, omit_unread_viewport, platform, platforms,
    renumber_routes, resource_steps, steps_in_use, subscription_only, viewport_placeholder,
};
use platform_sources::{viewport_size, VIEWPORT_PLACEHOLDER_REFUSAL};
pub(crate) use topology::paint_guard;
#[path = "viewport_rows.rs"]
mod viewport_rows;
use viewport_rows::platform_wire;
pub(crate) use viewport_rows::{
    order_scroll, platform_row, preserve_viewport_rows, viewport_admit, viewport_field,
};

/// A fixed view with no handlers or gates asks once and only renders on reply.
pub(crate) fn can_reask(plan: &Plan) -> bool {
    !plan.handlers.is_empty()
        || !plan.regions.is_empty()
        || plan.resources.iter().any(|row| !row.gate.is_empty())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Form {
    Scalar(&'static str),
    Option,
    List,
    Record,
    Refused(&'static str),
}
pub(crate) const fn form(kind: TypeKind) -> Form {
    match kind {
        TypeKind::Number => Form::Scalar("number"),
        TypeKind::Bool => Form::Scalar("boolean"),
        TypeKind::String => Form::Scalar("string"),
        TypeKind::Option => Form::Option,
        TypeKind::List => Form::List,
        TypeKind::Record => Form::Record,
        TypeKind::Unit => {
            Form::Refused("resource unit needs an authored field and expression representation")
        }
    }
}
/// The richer source family links its validator only where reached. Scalar
/// list pages retain their established wire path and delivered closure.
pub(crate) fn extended(plan: &Plan) -> bool {
    fn rich(plan: &Plan, ty: TypesId) -> bool {
        let t = plan.type_(ty);
        match form(t.kind) {
            Form::Option | Form::Scalar("boolean") => true,
            Form::List => t.elem.is_some_and(|e| rich(plan, e)),
            Form::Record => t
                .fields
                .iter()
                .any(|f| rich(plan, plan.fields[f.0 as usize].ty)),
            _ => false,
        }
    }
    !plan.resource_pages.is_empty()
        || request_helpers(plan)
        || plan.resources.iter().any(|r| {
            rich(plan, r.ty)
                || (transactional(plan)
                    && !crate::routes::enabled(plan)
                    && plan.type_(r.ty).kind == TypeKind::Record)
        })
        || plan.mutations.iter().any(|m| rich(plan, m.ty))
        || has_pointers(plan)
        || plan.has_pictures()
        || plan.has_skipped_lists()
}
fn holds_record(plan: &Plan, mut ty: TypesId) -> bool {
    for _ in 0..=64 {
        let row = plan.type_(ty);
        match (form(row.kind), row.elem) {
            (Form::Record, _) => return true,
            (Form::Option | Form::List, Some(elem)) => ty = elem,
            _ => break,
        }
    }
    false
}
pub(crate) fn has_record(plan: &Plan) -> bool {
    plan.resources
        .iter()
        .any(|r| !platform(plan, r) && holds_record(plan, r.ty))
        || plan.mutations.iter().any(|m| holds_record(plan, m.ty))
}
pub(crate) fn decode(plan: &Plan, ty: TypesId, value: &str, path: Option<&str>) -> Checked<String> {
    decode_reply(plan, ty, value, path, false, None, Marks::Strict)
}

/// Decode a declared source's reply.
pub(crate) fn decode_answer(
    plan: &Plan,
    row: &exact_plan::ResourcesRow,
    value: &str,
    path: Option<&str>,
) -> Checked<String> {
    let marks = Marks::of(plan, plan.str(row.source));
    decode_reply(plan, row.ty, value, path, false, None, marks)
}
fn decode_reply(
    plan: &Plan,
    ty: TypesId,
    value: &str,
    path: Option<&str>,
    page: bool,
    app: Option<&str>,
    marks: Marks<'_>,
) -> Checked<String> {
    struct Reply<'a> {
        strict: bool,
        marks: bool,
        page: bool,
        app: Option<&'a str>,
        tables: std::collections::BTreeMap<String, usize>,
        readers: std::collections::BTreeMap<u32, (usize, String)>,
    }
    fn at(
        plan: &Plan,
        ty: TypesId,
        value: &str,
        path: Option<&str>,
        depth: usize,
        repeated: bool,
        mark: Option<String>,
        reply: &mut Reply<'_>,
    ) -> Checked<String> {
        reject_if(depth > 64, "a shape nests deeper than 64")?;
        let Reply {
            strict,
            marks,
            page,
            app,
            ..
        } = *reply;
        let row = plan.type_(ty);
        // Every nested list reader takes v. A list bound can put the field path
        // in its error message, and a deeper use must check the nesting limit.
        let share =
            repeated && app.is_some() && !page && path.is_none() && row.kind == TypeKind::Record;
        if share {
            if let Some((_, reader)) = reply
                .readers
                .get(&ty.0)
                .filter(|(checked, _)| depth <= *checked)
            {
                return Ok(reader.clone());
            }
        }
        let many = repeated || row.kind == TypeKind::List;
        let mut child = |ty, v: &str, path: Option<&str>, mark| {
            at(plan, ty, v, path, depth + 1, many, mark, reply)
        };
        let decoded = match form(row.kind) {
            Form::Scalar("string") if !row.fields.is_empty() => {
                let words = crate::resource::comma(
                    row.fields
                        .iter()
                        .map(|id| quote(plan.str(plan.field(id).name))),
                );
                format!("(v=>{{if(![{words}].includes(v))throw Error('expected an enum member');return v}})({value})")
            }
            Form::Scalar(t) => {
                let scalar = if strict {
                    "$scalar"
                } else {
                    plan.facts.scalar_decoder.set(true);
                    "scalar"
                };
                format!("{scalar}({value},'{t}')")
            }
            Form::Option => {
                let elem = row.elem.ok_or("option element")?;
                if plan.type_(elem).kind == TypeKind::Option {
                    return Err("resource nested option needs a tagged representation".into());
                }
                format!("({value}==null?null:{})", child(elem, value, path, mark)?)
            }
            Form::List => {
                let items = path.map(|path| format!("{path}[]"));
                let item = child(row.elem.ok_or("list element")?, "v", items.as_deref(), None)?;
                if page {
                    let bound = plan
                        .list_maximum(ty)
                        .map(|max| format!(",{max},{}", quote(path.unwrap_or("reply"))))
                        .unwrap_or_default();
                    match mark {
                        None => format!("pageList($array({value}),v=>{item},charge{bound})"),
                        Some(name) => format!(
                            "$skip(pageList($array({value}),v=>v,charge{bound}),v=>{item},{})",
                            quote(&name)
                        ),
                    }
                } else {
                    let array = if strict {
                        "$array"
                    } else {
                        plan.facts.array_decoder.set(true);
                        "array"
                    };
                    let list =
                        crate::list_maximum::limit(plan, ty, &format!("{array}({value})"), path);
                    match mark {
                        None if marks && app.is_some() => format!("$items({list},v=>{item})"),
                        None => format!("{list}.map(v=>{item})"),
                        Some(name) => format!("$skip({list},v=>{item},{})", quote(&name)),
                    }
                }
            }
            Form::Record => {
                let structured =
                    transactional(plan) || plan.facts.development || crate::routes::enabled(plan);
                if app.is_none() && !strict && row.fields.is_empty() {
                    return Ok(if structured {
                        const EMPTY: &str = "(value=>{if(!value||typeof value!=='object'||Array.isArray(value))throw Error('expected an object, got '+(Array.isArray(value)?'an array':value===null?'null':typeof value));return []})";
                        format!("{}({value})", engine_words(plan, EMPTY.into()))
                    } else {
                        format!("record({value},[])")
                    });
                }
                let input = value;
                let has_defaults =
                    app.is_none() && row.fields.iter().any(|id| plan.default_for(id).is_some());
                let value = if has_defaults { "v" } else { input };
                let mut defaults = String::new();
                // Keep app record metadata in columns. A scalar needs just its type name,
                // so a list can read each row without making a closure per scalar field.
                let mut names = Vec::new();
                let mut kinds = Vec::new();
                let mut scalar = "";
                let fields = row
                    .fields
                    .iter()
                    .map(|id| {
                        let f = &plan.fields[id.0 as usize];
                        let field = path.map(|path| format!("{path}.{}", plan.str(f.name)));
                        let name = quote(plan.str(f.name));
                        let mark = (marks && plan.skips_field(id))
                            .then(|| format!("{}.{}", plan.str(row.name), plan.str(f.name)));
                        let decode = child(f.ty, "v", field.as_deref(), mark)?;
                        let default = plan.default_for(id);
                        let param = if let Some(row) = default {
                            let literal = plan.default_value(row).ok_or("invalid field default")?;
                            defaults.push_str(&format!("[{name}]:undefined,"));
                            format!("(v={})", self::value(&literal)?)
                        } else {
                            "v".into()
                        };
                        let ty = plan.type_(f.ty);
                        let plain = !page && ty.fields.is_empty() && default.is_none();
                        Ok(if app.is_some() {
                            let optional = ty.kind == TypeKind::Option;
                            let kind = if default.is_some() { 2 } else { optional as u8 };
                            names.push(name);
                            kinds.push(kind.to_string());
                            match form(ty.kind) {
                                Form::Scalar(t) if plain => {
                                    scalar = if strict { ",$scalar" } else { ",scalar" };
                                    quote(t)
                                }
                                _ => format!("{param}=>{decode}"),
                            }
                        } else if strict {
                            let optional = plan.type_(f.ty).kind == TypeKind::Option;
                            format!("[{name},{param}=>{decode},{}]", optional as u8)
                        } else if structured {
                            match form(ty.kind) {
                                Form::Scalar(t) if plain => {
                                    format!("field({value},{name},scalar,'{t}')")
                                }
                                _ => format!("field({value},{name},{param}=>{decode})"),
                            }
                        } else {
                            format!("[{name},{param}=>{decode}]")
                        })
                    })
                    .collect::<Checked<Vec<_>>>()?
                    .join(",");
                // Share field decoders within an answer to keep the page budget and mutation
                // source in scope. A list limit can put its field path in the decoder, so
                // use the emitted fields as the key.
                let mut table = |fields: String| {
                    if repeated && (app.is_some() || strict) {
                        let next = reply.tables.len();
                        let index = reply.tables.entry(fields).or_insert(next);
                        format!("$f{index}")
                    } else {
                        format!("[{fields}]")
                    }
                };
                let fields = table(fields);
                let record = if let Some(app) = app {
                    let names = table(names.join(","));
                    let kinds = table(kinds.join(","));
                    format!("$fields({value},{names},{app},{fields},{kinds}{scalar})")
                } else if strict {
                    format!("$record({value},{fields})")
                } else if structured {
                    fields
                } else {
                    format!("record({value},{fields})")
                };
                let record = if page {
                    format!("(charge({}),{record})", row.fields.len)
                } else {
                    record
                };
                if !has_defaults {
                    record
                } else {
                    // Forward reads to the reply as each field is decoded. An omitted
                    // field passes undefined to the default parameter above.
                    let names = crate::resource::comma(
                        row.fields
                            .iter()
                            .map(|id| quote(plan.str(plan.field(id).name))),
                    );
                    format!("((o,v)=>{{if(o&&typeof o==='object'&&!Array.isArray(o)){{for(const n of [{names}])if(Object.hasOwn(o,n))Object.defineProperty(v,n,{{get:()=>o[n]}})}}else v=o;return {record}}})({input},{{{defaults}}})")
                }
            }
            Form::Refused(why) => return Err(why.into()),
        };
        if share {
            reply.readers.insert(ty.0, (depth, decoded.clone()));
        }
        Ok(if page && row.kind == TypeKind::String {
            format!("text({decoded})")
        } else {
            decoded
        })
    }
    let mut reply = Reply {
        strict: extended(plan),
        marks: matches!(marks, Marks::Of(_)),
        page,
        app,
        tables: Default::default(),
        readers: Default::default(),
    };
    let path = (!plan.list_maxima.is_empty()).then_some(path).flatten();
    let decoded = at(
        plan,
        ty,
        value,
        path,
        0,
        false,
        marks.answer(plan),
        &mut reply,
    )?;
    let decoded = if reply.tables.is_empty() {
        decoded
    } else {
        let mut tables = vec![String::new(); reply.tables.len()];
        for (fields, index) in reply.tables {
            tables[index] = format!("$f{index}=[{fields}]");
        }
        format!("{{const {};return {decoded}}}", tables.join(","))
    };
    Ok(if decoded.contains("$skip(") {
        format!("$told(()=>{decoded})")
    } else {
        decoded
    })
}
pub(crate) fn selected(plan: &Plan, pointer: exact_plan::StrId, value: &str) -> String {
    let pointer = plan.str(pointer);
    if pointer.is_empty() {
        value.into()
    } else {
        format!("$pointer({value},{})", quote(pointer))
    }
}
const HELPERS: &str = "function $kind(v){return v===null?'null':Array.isArray(v)?'an array':({boolean:'a bool',object:'an object',undefined:'undefined'})[typeof v]||'a '+typeof v}function $scalar(v,t){if(typeof v!==t)throw Error('expected '+({boolean:'a bool',number:'a number',string:'a string'})[t]+', got '+$kind(v));if(t==='number'&&!Number.isFinite(v))throw Error('a number out of range');return v}function $array(v){if(!Array.isArray(v))throw Error('expected an array, got '+$kind(v));return v}";
const RECORD: &str = "function $record(v,fields){if(!v||typeof v!=='object'||Array.isArray(v))throw Error('expected an object, got '+$kind(v));return fields.map(([n,f,o])=>{if(!Object.hasOwn(v,n)){if(o)return null;throw Error('field `'+n+'` is missing')}try{return f(v[n])}catch(e){throw Error('field `'+n+'`: '+e.message)}})}";
const POINTER: &str = "function $pointer(v,p){for(const t of p.slice(1).split('/')){const k=t.replaceAll('~1','/').replaceAll('~0','~');if(v===null||typeof v!=='object'||!Object.hasOwn(v,k)||(Array.isArray(v)&&! /^(0|[1-9][0-9]*)$/.test(k)))throw Error('the reply has nothing at `'+p+'`');v=v[k]}return v}";

pub(crate) fn helpers(plan: &Plan) -> String {
    let pointer = pick(has_pointers(plan) || plan.has_kept_mutations(), POINTER);
    let requests = crate::resource::optional(request_helpers(plan), || request_helpers_js(plan));
    let record = pick(has_record(plan), RECORD);
    let skip = pick(plan.has_skipped_lists(), skipped::HELPER);
    format!("{HELPERS}{record}{skip}{pointer}{requests}")
}

const APPLY_FAILURE: &str = "apply({failure:['error',turn.error.message,'']})();";
const MARK_FAILURE: &str = "function failedTurn(entry,error){const row=entry.mutation===undefined?resources[entry.resource]:mutations[entry.mutation];if(entry.mutation===undefined){row.active=null;row.failed=true}else row.active=row.active.filter(e=>e!==entry);row.pending=!!row.active?.length;row.failure=['error',error.message,''];";

/// Hooks must still name the runtime they extend; a missing hook refuses the build.
fn spent(
    plan: &Plan,
    mut runtime: String,
    recovery_gates: Option<&str>,
    instances: &crate::routes::InstanceSlots<'_>,
    late: bool,
) -> Checked<String> {
    // A refused answer can leave a queued send ready, or end a sign-out that the other windows wait
    // for. The ordinary turn sees both.
    let recovery = retry_turn(plan);
    let reuse = recovery_gates.is_some();
    let clock = pick(
        crate::admission::clock::enabled(plan) && reuse,
        "/*clock.release*/",
    );
    let bare = crate::tx_opt::no_resources(plan, plan.facts.development);
    let scan = if read_only(plan) {
        ""
    } else if crate::tx_opt::newest_only_no_resources(plan, plan.facts.development) {
        "schedule();"
    } else {
        "scan(true);schedule();"
    };
    // Only the turn restores the enclosing turn's jobs. The account fence
    // calls release() without a snapshot.
    let jobs = pick(
        crate::app_data::esm::enabled(plan),
        "$appPending=saved?.jobs??[];",
    );
    // Replaying the failure through the ordinary turn also releases the
    // queued writes and timers it makes ready. A read never needs a scan.
    let retry = recovery && !reuse;
    let (begin, end) = pick(retry, ("if(!retry){", "}"));
    let release = format!("{begin}{scan}{clock}release();{jobs}{end}verdict='Accepted';");
    let clears_refresh = reuse && plan.mutations.iter().any(|m| !m.refreshes.is_empty());
    if retry {
        runtime.patch("function turn(body){", "function turn(body,retry){")?;
    }
    // A spent mutation can owe a refresh across several refused views.
    let restore = if recovery && clears_refresh {
        runtime.patch(
            "forced=new Set();",
            "const owed=forced;forced=new Set(owed);",
        )?;
        "forced=owed;"
    } else {
        pick(!bare, "forced.clear();")
    };
    // A refused recovery changes nothing. Its handler and the next queued send wait for the
    // next accepted turn, which schedules them.
    let rescan = pick(queued(plan), "scan(false);");
    let on_refusal = format!("{restore}{rescan}verdict=");
    let normal_release = format!("{clock}release();scan(true);verdict='Accepted';");
    let family = keyed(plan);
    let (call, mark) = if family {
        (
            "failedTurn(apply,resources[entry.resource])",
            "function failedTurn(apply,row){",
        )
    } else if reuse {
        ("failedTurn(apply)", "function failedTurn(apply){")
    } else if read_only(plan) {
        ("failedTurn(entry,turn.error)", "function failedTurn(entry,error){const row=resources[entry.resource];row.active=null;row.failed=true;row.pending=false;row.failure=['error',error.message,''];")
    } else {
        ("failedTurn(entry,turn.error)", MARK_FAILURE)
    };
    runtime.patch_all(&[
        (normal_release.as_str(), release.as_str()),
        ("forced.clear();scan(false);verdict=", on_refusal.as_str()),
        ("}schedule();return verdict;", "}return verdict;"),
        (
            "turn(apply({failure:['error',turn.error.message,'']}))",
            call,
        ),
    ])?;
    // The failed mark is the starting state for the recovery turn.
    runtime.push_str(mark);
    runtime.push_if(reuse || family, APPLY_FAILURE);
    runtime.push_if(family, "familyRows(resources[row?.family]);");
    let lists = crate::viewport_list::enabled(plan);
    if lists {
        crate::viewport_list::journal(plan, &mut runtime)?;
    }
    let viewport = lists && !recovery && !plan.fetches.is_empty();
    runtime.push_if(viewport, "viewportBegin();try{");
    let sync = pick(reuse && !plan.mutations.is_empty(), "sync();");
    if recovery {
        runtime.push_str(if reuse {
            "return turn(()=>{})"
        } else {
            "turn(()=>{},true);return verdict='CommitRefused'"
        });
    } else if plan.fetches.is_empty() {
        runtime.push_str(sync);
        if let Some(gates) = recovery_gates {
            runtime.push_str(&format!("try{{{gates}prepared=view();commitView();release()}}catch(cause){{console.error(cause)}}return verdict='Accepted'"));
        } else {
            runtime.push_str("try{prepared=view();commitView()}catch(cause){console.error(cause)}return verdict='CommitRefused'");
        }
    } else if reuse || instances.ordinary || instances.keeps() || late {
        // Keyed gates speculatively gather refreshed families after the spent
        // mutation has settled.
        let (before, after) = if family { (sync, "") } else { ("", sync) };
        let (gates, release, verdict) = if let Some(gates) = recovery_gates {
            (gates, ";release()", "saved?'CommitRefused':'Accepted'")
        } else {
            ("", "", "'CommitRefused'")
        };
        let (frame, finish) = pick(
            instances.keeps(),
            (
                ",frame=keptTurn",
                "else if(keptTurn===frame)keptFinish(frame)",
            ),
        );
        let restore = match clears_refresh {
            true => "{putBack(saved);forced.clear()}",
            false if instances.keeps() => "{putBack(saved)}",
            false => "putBack(saved)",
        };
        runtime.push_str(&format!(
            "{before}let saved=snapshot(){frame};{after}try{{{gates}prepared=view();saved=0;commitView(){release}}}catch(e){{console.error(e);if(saved){restore}{finish}}}return verdict={verdict}"
        ));
    } else {
        // This path prepares only the view. Its speculative writes are to the view caches.
        let (before, accepted, refused) = pick(
            plan.facts.binding_graph.get(),
            ("let p=1;", "p=0;", ";if(p)cacheRefuse()"),
        );
        runtime.push_str(&format!(
            "{before}try{{prepared=view();{accepted}commitView()}}catch(e){{console.error(e){refused}}}return verdict='CommitRefused'"
        ));
    }
    runtime.push_if(viewport, "}finally{viewportEnd()}");
    runtime.push('}');
    Ok(runtime)
}

pub(crate) const GATES_END: &str = "/*resource.gates.end*/";

pub(crate) fn bypasses_request(plan: &Plan, row: &exact_plan::ResourcesRow) -> bool {
    platform(plan, row)
        || crate::world::resource(plan, row)
        || crate::app_data::esm::resource(plan, row)
}

pub(crate) fn request_mount(template: &str, plan: &Plan) -> Checked<String> {
    let requests = !plan.mutations.is_empty()
        || plan
            .resources
            .iter()
            .any(|row| !bypasses_request(plan, row));
    let admission = pick(requests, "if(!r.isConnected)return 'OwnerGone';");
    let mut runtime = replace_once(template, "/*resource.mount*/", admission)?;
    if template.contains("/*request.decode*/") {
        runtime.patch(
            "['shape',source+': '+",
            &format!("['shape',source+': {}'+", misfit(plan)),
        )?;
    }
    if plan.fetches.is_empty() || !failures(plan).payload {
        return Ok(runtime);
    }

    let writes = !plan.mutations.is_empty();
    let write = if plan.resources.is_empty() {
        "true"
    } else {
        "entry.mutation!==undefined"
    };
    if writes {
        runtime = runtime.replace(
            "Network:'offline'",
            &format!("Unsent:'offline',Network:{write}?'unknown':'offline'"),
        );
    }
    if !writes && plan.facts.development {
        runtime = runtime.replace("Network:'offline'", "Unsent:'offline',Network:'offline'");
    }
    let fallback = !plan.refusals.is_empty();
    if template.contains("/*request.decode*/") {
        let arg = if fallback { ",source" } else { "" };
        let message = "source+': HTTP '+reply.status+' from '+origin";
        runtime.patch(
            &format!("['error',{message},'']"),
            &format!(
                "httpFailure(reply.body,{message}{arg}{})",
                pick(
                    writes,
                    format!(",{write}&&[502,504].includes(reply.status)?\"unknown\":\"error\"")
                )
            ),
        )?;
    } else {
        let arg = if fallback { ",resource.source" } else { "" };
        runtime.patch(
            "resource.failure=kind?",
            &format!("resource.failure=kind==='Status'&&!reply.kind?httpFailure(reply.body,''{arg}):kind?"),
        )?;
    }
    if fallback {
        use std::fmt::Write;
        runtime.push_str("const refusalFields={__proto__:null");
        for row in &plan.refusals {
            let name = plan.str(plan.sources[row.source.0 as usize].name);
            let name = quote(exact_plan::authored_source(name));
            write!(runtime, ",[{name}]:\"").unwrap();
            // Keep field names distinct from the hooks in the request templates.
            for unit in plan.str(row.field).encode_utf16() {
                write!(runtime, "\\u{unit:04x}").unwrap();
            }
            runtime.push('"');
        }
        runtime.push_str("};\n");
    }
    let paths = (plan.refusals.iter()).any(|row| plan.str(row.field).starts_with('/'));
    // The decoders already carry the reader when a source selects its answer with `pointer`.
    runtime.push_if(
        paths && !has_pointers(plan) && !plan.has_kept_mutations(),
        POINTER,
    );
    let failure = select_template(include_str!("http-failure.js"), "refusal-path", paths);
    let mut failure = select_template(&failure, "refusal", fallback);
    if writes {
        failure = failure
            .replacen("){", ",code){", 1)
            .replace("reason||'error'", "reason||code");
    }
    runtime.push_str(&failure);
    Ok(runtime)
}

fn computed_number(plan: &Plan, row: &exact_plan::ResourcesRow) -> bool {
    row.args
        .iter()
        .chain(row.each.iter())
        .any(|id| super::guarded(plan, Some(plan.arg(id).expr)))
}

pub(crate) fn checks_calls(plan: &Plan) -> bool {
    plan.resources
        .iter()
        .any(|row| esm::resource(plan, row) && computed_number(plan, row))
}

fn replace_section(runtime: &mut String, from: &str, to: &str, body: &str) -> Checked<()> {
    let once = |hook: &str| {
        crate::events::unique_hook(runtime, hook)
            .map(|range| range.start)
            .map_err(|_| format!("source hook must match exactly once: {hook}"))
    };
    let (start, end) = (once(from)?, once(to)?);
    if start >= end {
        return Err(format!("expected {from} before {to}"));
    }
    runtime.replace_range(start..end, body);
    Ok(())
}

fn scalar_gate_rows(plan: &Plan, runtime: impl Into<String>) -> Checked<String> {
    let mut transition = String::new();
    let mut request = String::new();
    if platforms(plan) {
        transition.push_str("if(r.platform){platformGate(r,false);changed=true;continue;}");
        request.push_str("if(r.platform){platformGate(r,forced.has(index));return;}");
    }
    if plan.facts.worlds.reads_records() {
        transition.push_str("if(r.world)continue;");
        request.push_str("if(r.world)return;");
    }
    if crate::app_data::esm::enabled(plan) {
        transition.push_if(
            !crate::mutation::repeat_page_gates(plan),
            "if(r.appEsm)continue;",
        );
        request.push_str("if(r.appEsm)return;");
    }
    let mut runtime = runtime.into();
    if plan.resource_pages.is_empty() && tracks_inputs(plan) {
        runtime.patch(
            "for(const r of resources){const enabled=r.gate();",
            concat!(
                "for(const [index,r]of resources.entries()){",
                "if(r.inputs){if(pageScalarGate(r,index,forced.delete(index)))changed=true;continue;}",
                "const enabled=r.gate();"
            ),
        )?;
        request.push_str("if(r.inputs)return;");
    }
    runtime.patch("/*gates.transition*/", &transition)?;
    runtime.patch("/*gates.request*/", &request)?;
    Ok(runtime)
}

/// Keep the arguments apart from the request when a read can fail before dispatch.
pub(crate) fn tracks_inputs(plan: &Plan) -> bool {
    *plan.facts.input_gates.get_or_init(|| {
        !plan.resource_pages.is_empty()
            || plan.has_http_context()
            || plan.resources.iter().any(|row| {
                computed_number(plan, row)
                    || plan.fetch_named(plan.str(row.source)).is_some_and(|fetch| {
                        plan.fetch_server(fetch).is_some()
                            || plan
                                .fetch_parts(fetch.headers)
                                .any(|(_, value)| value.contains('{'))
                    })
            })
    })
}

pub(crate) fn read_only(plan: &Plan) -> bool {
    plan.mutations.is_empty() && (!plan.resources.is_empty() || !plan.fetches.is_empty())
}

pub(crate) fn queued(plan: &Plan) -> bool {
    plan.mutations.iter().any(|m| m.mode == MutationMode::Queue)
}

fn retry_turn(plan: &Plan) -> bool {
    queued(plan)
        || !plan.mutation_failures.is_empty()
        || !plan.resource_pages.is_empty()
        || crate::routes::fence_calls(plan)
        || (plan.facts.covered_regions.get() && !plan.fetches.is_empty())
}

pub(crate) fn wire(
    plan: &Plan,
    mut runtime: String,
    instances: &crate::routes::InstanceSlots<'_>,
    late: bool,
    development: bool,
) -> Checked<String> {
    let context = plan.has_http_context();
    let inputs = tracks_inputs(plan);
    let check_calls = inputs && checks_calls(plan);
    let bare = crate::tx_opt::no_resources(plan, development);
    // Scalar routes can use the same URL checks on the first turn and in recovery.
    let routed_reads = crate::routes::activated(plan, development)
        && plan.resource_pages.is_empty()
        && (retry_turn(plan) || inputs)
        && !keyed(plan)
        && !crate::app_data::esm::enabled(plan)
        && !plan.facts.worlds.reads_records()
        && !bare;
    if keyed(plan) {
        let head = "function gates(){";
        let mut gates = include_str!("sources-keyed.js").to_owned();
        if crate::visit_status::enabled(plan) {
            gates.before("return rows;", "f.tell?.(rows);\n  ")?;
        }
        // Only another gate can require a second pass over an answer. A scalar
        // platform, world or app read updates its own row outside familyRows.
        let observed = plan.any_instruction(plan.all_resource_inputs().collect(), |op| {
            if !crate::active::uses_resource(op.op) {
                return false;
            }
            let row = &plan.resources[op.args[0] as usize];
            !row.each.is_empty()
                || crate::modules::resource(plan, row)
                || !bypasses_request(plan, row)
        });
        if !observed {
            replace_section(&mut gates, "const state=", "rows=familyRows(f);", "const ")?;
            let answer = "rows[0].value;";
            replace_section(&mut gates, answer, "\n    });", answer)?;
        }
        // Bindings can compare a retained list by identity. Still update status in
        // familyRows on every turn, even when all answers match in order.
        if plan.facts.binding_graph.get() && plan.resources.iter().any(|r| !r.each.is_empty()) {
            gates.before(
                "f.value=f.each?",
                "if(!f.each||rows.length!==f.value.length||rows.some((r,i)=>!Object.is(r.value,f.value[i])))",
            )?;
        }
        let app_families = plan
            .resources
            .iter()
            .any(|r| !r.each.is_empty() && esm::resource(plan, r));
        if app_families {
            // Each tab starts with a visit. Keep the row in order without
            // loading the shared app module until the visit joins the active
            // stack. After that, the normal gate owns its request and reply.
            if plan.facts.app_module.client.is_some()
                && plan
                    .routes
                    .iter()
                    .any(|r| r.render == exact_plan::RenderPolicy::Build)
            {
                gates.after(head, "const visits=new Set(nav.stack.map(v=>v[0]));")?;
                gates.after(
                    "seen.set(key,index);",
                    "if(f.appMember&&f.each&&resources[index].enabled===undefined&&!visits.has(key))return index;",
                )?;
            }
            if plan
                .resources
                .iter()
                .any(|r| !r.each.is_empty() && esm::reuse_inputs(plan, r))
            {
                // A new member has no previous inputs. Restoring a refused turn
                // restores both the inputs and the encoded request signature.
                gates.patch(
                    "args=f.args(item),",
                    concat!(
                        "raw=f.args(item);",
                        "if(f.encodeArgs){const previous=row.previousArgs;",
                        "row.previousArgs=enabled?raw:null;",
                        "if(enabled?row.enabled&&!forced.has(family)&&cacheEqual(raw,previous):row.enabled===false)return index;}",
                        "const args=f.encodeArgs?f.encodeArgs(raw):raw,"
                    ),
                )?;
            }
            let request =
                "row.active=enabled?{resource:index,request:f.request(args),forced:force}:null;";
            let id = esm::request_id(plan);
            let launch = format!(
                "row.seq={id};if(enabled)$appPending.push([index,row.seq,f.source,args,null]);"
            );
            if check_calls {
                gates.patch("signature=JSON.stringify(args)", "signature=pageKey(args)")?;
                if crate::visit_status::keeps_arguments(plan) {
                    gates.after("signature=pageKey(args);", "if(f.tell)row.identity=args;")?;
                }
                gates.after("row.pending=enabled;", "if(enabled&&signature===false){row.pending=false;row.failed=true;row.failure=readFailure(row);row.seq=null;changed=true;return index;}")?;
            }
            let dispatch = if !inputs {
                format!("if(f.appMember){{{launch}}}else{{{request}}}")
            } else {
                launch
            };
            gates.patch(request, &dispatch)?;
        }
        if inputs {
            pages::members(&mut gates, app_families)?;
        } else if plan.resources.iter().any(|row| {
            row.each.is_empty()
                && !crate::app_data::esm::resource(plan, row)
                && (row.args.iter()).any(|arg| changes(plan, plan.arg(arg).expr))
        }) {
            // A changed prop can resolve to the same request. Keep its ticket
            // until delivery unless the owner requested a fresh read.
            let update = "row.enabled=enabled;row.signature=signature;";
            let reuse = concat!(
                "if(enabled&&!force&&!f.each&&row.active&&",
                "JSON.stringify(row.active.request)===JSON.stringify(f.request(args)))",
                "{row.signature=signature;return index;}"
            );
            gates.before(update, reuse)?;
        }
        if (plan.resources.iter()).any(|r| !r.each.is_empty() && r.gate.len == 2) {
            gates = gates.replace("f.gate(item)", "f.gate(item,row)");
        }
        crate::visit_status::gates(plan, &mut gates);
        replace_section(&mut runtime, head, GATES_END, &gates)?;
    } else if !bare {
        runtime = scalar_gate_rows(plan, runtime)?;
    }
    runtime = platform_wire(plan, runtime)?;
    if routed_reads {
        replace_section(&mut runtime, "function gates(){", GATES_END, "")?;
    } else {
        runtime = crate::mutation::guard_gates(plan, runtime, keyed(plan))?;
    }
    runtime.patch(GATES_END, "")?;
    if !plan.resource_pages.is_empty() {
        crate::expr::Helper::Equal.require(plan);
        let app = crate::app_data::esm::page_calls(plan);
        runtime = pages::wire(
            runtime,
            keyed(plan),
            app,
            esm::page_streams(plan),
            crate::admission::auth::declared(plan),
        )?;
        if app {
            runtime.patch("/*misfit*/", misfit(plan))?;
            skipped::page_lists(plan, &mut runtime)?;
        }
    } else if inputs {
        runtime.push_str(pages::SCALAR);
    }
    if inputs {
        runtime = select_template(&runtime, "reread", context);
    }
    if context {
        runtime.after(
            "if(success)row.value=answer.value;",
            "if(row.reread){row.pending=true;row.failed=false;row.failure=null;}",
        )?;
    }
    let operations = graphql(plan).map(quote).collect::<Vec<_>>();
    if !operations.is_empty() {
        // GraphQL can report errors with status 200. The runner uses the first one.
        let decode = "try{return {value:";
        let codes = exact_data_seam::fetch_template::GRAPHQL_REASON_KEYS
            .map(|key| format!("own(ext,{})", quote(key)))
            .join(",");
        let envelope = format!(
            "if([{}].includes(source)&&Array.isArray(parsed?.errors)&&parsed.errors.length){{\
             const own=(o,k)=>o&&typeof o==='object'&&!Array.isArray(o)&&Object.hasOwn(o,k)?o[k]:null;\
             const first=parsed.errors[0],ext=own(first,'extensions'),message=own(first,'message'),\
             reason=[{codes}].find(c=>typeof c==='string'&&c)||'';\
             return {{failure:[reason||'error',source+': '+(typeof message==='string'?message:'the GraphQL operation failed'),reason]}};}}",
            operations.join(",")
        );
        runtime.before(decode, &envelope)?;
    }
    if development {
        runtime = wire_unhandled_failure_log(plan, runtime)?;
    }
    let extended = extended(plan);
    // A recovery turn can close a dependent read. Reconcile its request
    // even when the decoder needs the extended type checks.
    let reuse = context
        || queued(plan)
        || !plan.conditional_mutations().is_empty()
        || !plan.mutation_failures.is_empty()
        || !extended
        || request_helpers(plan)
        || keyed(plan)
        || !plan.resource_pages.is_empty()
        || crate::routes::fence_calls(plan)
        || read_only(plan) && retry_turn(plan);
    let gates = pick(!bare, choose(routed_reads, "routeGates();", "gates();"));
    let gates = reuse.then_some(gates);
    runtime = spent(plan, runtime, gates, instances, late)?;
    // Replaying a failed read through apply also runs the development log.
    let handled = if development && reuse && crate::expr::Helper::InvalidLength.needed(plan) {
        "if(entry.mutation===undefined)turn.error?.handleLength?.();".into()
    } else {
        handle_length(
            plan,
            "resources[entry.resource]?.family??entry.resource",
            true,
        )
    };
    if !handled.is_empty() {
        if !plan.fetches.is_empty() {
            runtime.before(
                "return result==='CommitRefused'?",
                &format!("if(result==='CommitRefused'){handled}"),
            )?;
        }
        if crate::app_data::esm::page_calls(plan) {
            runtime.before(
                "pageAnswer(resources[entry.resource],entry,{failure:",
                &handled,
            )?;
        }
    }
    if routed_reads && !crate::routes::requests::refreshable(plan) {
        runtime = crate::routes::requests::omit_refresh(runtime)?;
    }
    // `asked` names the arguments of the last ask, and `answered` those of the value on screen.
    // An ask has run for each changed argument when its turn ends. Before that, a TypeScript
    // source can answer at once, and `lastKey` tells whether it has asked with these. The
    // schedule of a paginated resource tracks its first page.
    let ordinary = |id: &&usize| plan.pagination(ResourcesId(**id as u32)).is_none();
    let mut asked = String::new();
    for &id in failures(plan).current.iter().filter(ordinary) {
        let row = &plan.resources[id];
        let own = (row.args.iter()).take(row.args.len as usize - row.context as usize);
        let args = own.map(|arg| request_expr(plan, plan.arg(arg).expr));
        let args = args.collect::<Checked<Vec<_>>>()?.join(",");
        asked += &format!("{id}:()=>[{args}],");
    }
    runtime = crate::live_replies::reopen(plan, runtime)?;
    if check_calls || inputs && (!asked.is_empty() || crate::visit_status::reads_current(plan)) {
        // JSON spells a non-finite number as null, which already means none.
        runtime.push_str("function pageKey(args){return pageFinite(args)&&JSON.stringify(args)}");
    }
    if !asked.is_empty() {
        let current = crate::live_replies::current(plan)
            .replace("/*key*/", choose(inputs, "pageKey", "JSON.stringify"))
            .replace("/*valid*/", pick(inputs, "key&&"))
            .replace("/*asked*/", &asked);
        runtime += &crate::events::compact_script(&current);
    }
    if shares_answers(plan) {
        runtime = share_answers(plan, runtime, !asked.is_empty())?;
    }
    runtime = before_scenes(plan, runtime, !asked.is_empty())?;
    runtime = resets::hear_resets(plan, runtime)?;
    if !extended {
        if !has_record(plan) {
            replace_section(&mut runtime, "function field(", "function snapshot(", "")?;
        }
        return Ok(engine_words(plan, runtime));
    }
    replace_section(&mut runtime, "function scalar(", "function snapshot(", "")?;
    if has_pointers(plan) {
        runtime.patch(
            "row.decode(parsed)",
            "row.decode(entry.mutation===undefined||!sourcePointers[entry.source]?parsed:$pointer(parsed,sourcePointers[entry.source]))",
        )?;
    }
    Ok(runtime)
}

/// The resources whose answer resource `index` can start from. An event belongs to the connection
/// that delivered it, so no stream gives or takes one.
fn answer_peers<'a>(plan: &'a Plan, index: usize) -> impl Iterator<Item = usize> + 'a {
    let streams = |id: usize| plan.facts.replies.streams(plan.resources[id].name);
    let peers = plan.answer_peers(index);
    peers.filter(move |&peer| !streams(index) && !streams(peer))
}

pub(crate) fn shares_answers(plan: &Plan) -> bool {
    (0..plan.resources.len()).any(|index| answer_peers(plan, index).next().is_some())
}

/// Whether a sign-out must keep the answers before it from other resources. A login change, a
/// reset of the router and a sign-out in another window can each be one.
pub(crate) fn drops_answers(plan: &Plan) -> bool {
    shares_answers(plan)
        && (crate::admission::auth::declared(plan)
            || !plan.route_guards.is_empty()
            || plan.router.is_some() && crate::routes::operations(plan).reset)
}

/// The call that asks what the turn needs.
pub(crate) fn gate_call(runtime: &str) -> &'static str {
    choose(
        runtime.contains("routeGates();"),
        "routeGates();",
        "gates();",
    )
}

/// Before a scene, share the answers that the gates of its turn asked for and settle `current`.
/// A repaint after a refused turn restores its rows and has no answer to share.
fn before_scenes(plan: &Plan, runtime: String, current: bool) -> Checked<String> {
    let settle = pick(current, "$settled();");
    let share = pick(shares_answers(plan), "$shareAnswers();");
    if settle.is_empty() && share.is_empty() {
        return Ok(runtime);
    }
    let gates = gate_call(&runtime);
    let others = |text: &str| {
        text.replace(
            &format!("{gates}prepared=view()"),
            &format!("{gates}{share}prepared=view()"),
        )
        .replace("prepared=view()", &format!("{settle}prepared=view()"))
    };
    let turn = "function turn(body";
    let scene = crate::leaf_updates::scene(plan);
    let (before, body) = runtime.split_once(turn).ok_or("The page has no turn")?;
    let (gated, after) = (body.split_once(scene)).ok_or("The turn prepares no scene")?;
    Ok(format!(
        "{}{turn}{}{share}{settle}{scene}{}",
        others(before),
        others(gated),
        others(after)
    ))
}

/// Let a changed resource start from the answer of another that calls the same function.
fn share_answers(plan: &Plan, mut runtime: String, current: bool) -> Checked<String> {
    let gates = gate_call(&runtime);
    let mut peers = String::new();
    let mut fixed = String::new();
    // Every other page asks again when arguments change, so its rows keep them.
    let unkept = !keyed(plan) && plan.resource_pages.is_empty() && !crate::routes::enabled(plan);
    for (index, row) in plan.resources.iter().enumerate() {
        let of = answer_peers(plan, index).map(|peer| peer.to_string());
        let of = of.collect::<Vec<_>>().join(",");
        if of.is_empty() {
            continue;
        }
        peers += &format!("{index}:[{of}],");
        if unkept && !crate::app_data::esm::resource(plan, row) {
            fixed += &format!("{index}:()=>[{}],", arguments(plan, row)?);
        }
    }
    runtime.patch("resources:resources.map(", "resources:$held=$hold().map(")?;
    let source = include_str!("shared-answers.js");
    let source = select_template(source, "current", current);
    let source = select_template(&source, "esm", crate::app_data::esm::enabled(plan));
    let source = select_template(&source, "fixed", !fixed.is_empty());
    let source = select_template(&source, "keyed", keyed(plan));
    let source = select_template(&source, "stream", crate::live_replies::reads_current(plan));
    let source = select_template(
        &source,
        "client",
        plan.facts.app_module.client.is_some() || esm::script_streams(plan),
    );
    let source = select_template(&source, "drops", drops_answers(plan));
    let source = source
        .replace("/*peers*/", &peers)
        .replace("/*fixed-args*/", &fixed)
        .replace("/*gates*/", gates);
    runtime += &crate::events::compact_script(&source);
    Ok(runtime)
}

fn has_pointers(plan: &Plan) -> bool {
    plan.fetches.iter().any(|f| !plan.str(f.pointer).is_empty())
}

pub(crate) fn attach_pointers(plan: &Plan, runtime: &mut String) {
    if has_pointers(plan) {
        let pointers =
            crate::resource::comma(plan.fetches.iter().map(|f| quote(plan.str(f.pointer))));
        runtime.insert_str(0, &format!("const sourcePointers=[{pointers}];"));
    }
}

// A routed reply keeps its refusal verdict even when a failure arm recovers.
// Acknowledge the error itself before the guard's microtask runs.
pub(crate) fn handle_length(plan: &Plan, index: &str, paged: bool) -> String {
    if !crate::expr::Helper::InvalidLength.needed(plan) {
        return String::new();
    }
    let head = crate::resource::comma(&failures(plan).head);
    let readers = if paged && !plan.resource_pages.is_empty() {
        let tail = crate::resource::comma(&failures(plan).tail);
        format!("(entry.page?[{tail}]:[{head}])")
    } else if head.is_empty() {
        return String::new();
    } else {
        format!("[{head}]")
    };
    format!("if({readers}.includes({index}))turn.error?.handleLength?.();")
}

/// In development builds, log unhandled resource failures (decode/shape/HTTP/network) to
/// `console.error` so `else empty()` never hides schema mismatches silently (`P9`: 0 B in release).
fn wire_unhandled_failure_log(plan: &Plan, mut runtime: String) -> Checked<String> {
    let observed = failures(plan);
    let mut silent = Vec::new();
    let mut heads = Vec::new();
    let mut tails = Vec::new();
    for (i, row) in plan.resources.iter().enumerate() {
        if platform(plan, row) || crate::world::resource(plan, row) {
            continue;
        }
        if plan.pagination(exact_plan::ResourcesId(i as u32)).is_some() {
            if !observed.head.contains(&i) {
                heads.push(i);
            }
            if !observed.tail.contains(&i) {
                tails.push(i);
            }
        } else if !observed.head.contains(&i) && !crate::app_data::esm::resource(plan, row) {
            silent.push(i);
        }
    }
    if !heads.is_empty() || !tails.is_empty() {
        let anchor = "if(tail){\n    row.failedMore=true;";
        let logging = format!(
                "if(!entry.request?.refusal&&(tail?{tails:?}:{heads:?}).includes(entry.resource))console.error('exact: unhandled resource failure ['+failure[0]+'] '+failure[1]);{anchor}"
            );
        runtime.patch(anchor, &logging)?;
    }
    if silent.is_empty() {
        return Ok(runtime);
    }
    let anchor = "row.failed=!success;row.failure=answer.failure||null;";
    if runtime.matches(anchor).count() != 1 {
        return Ok(runtime);
    }
    let indices = crate::resource::comma(silent.iter());
    let id_expr = choose(keyed(plan), "row.family??entry.resource", "entry.resource");
    let visible = pick(plan.has_http_context(), "&&!row.reread");
    let log = format!(
        "{anchor}if(!success{visible}&&[{indices}].includes({id_expr}))console.error('exact: unhandled resource failure ['+answer.failure[0]+'] '+answer.failure[1]);"
    );
    Ok(runtime.replacen(anchor, &log, 1))
}

#[cfg(test)]
#[path = "sources_tests.rs"]
mod tests;

#[cfg(test)]
mod request_tests {
    include!("../tests/sources-carriers/mod.rs");
}

pub(crate) fn gates(plan: &Plan, row: &exact_plan::ResourcesRow) -> Checked<Vec<String>> {
    row.gate
        .iter()
        .map(|a| request_expr(plan, plan.arg(a).expr))
        .collect()
}

/// Why the web cannot read this resource.
pub(crate) fn refusal(plan: &Plan, row: &exact_plan::ResourcesRow) -> Option<String> {
    let admitted = resource(plan, row).and_then(|_| identified(plan, row));
    admitted.err().or_else(|| {
        row.args
            .iter()
            .find_map(|a| request_refusal(plan, plan.arg(a).expr))
    })
}

/// Outside a route's existing input mechanism, changing request arguments
/// still needs an input identity; immutable state is a constant argument here.
fn identified(plan: &Plan, row: &exact_plan::ResourcesRow) -> Checked<()> {
    if plan.resource_pages.is_empty() && !crate::routes::enabled(plan) && !keyed(plan) {
        let written = crate::active::writable(plan);
        for arg in row.args.iter() {
            if crate::active::access(plan, plan.arg(arg).expr, exact_plan::Opcode::LoadSlot)
                .iter()
                .any(|s| written.contains(s))
            {
                return Err("resource changing arguments need request input identity; use a constant argument or a routed resource".into());
            }
        }
    }
    Ok(())
}

pub(crate) fn arguments(plan: &Plan, row: &exact_plan::ResourcesRow) -> Checked<String> {
    identified(plan, row)?;
    row.args
        .iter()
        .map(|a| request_expr(plan, plan.arg(a).expr))
        .collect::<Checked<Vec<_>>>()
        .map(|v| v.join(","))
}

/// Admission is independent for each resource feature; the row type and a
/// constant placeholder already have the source table's representation.
pub(crate) fn resource(plan: &Plan, row: &exact_plan::ResourcesRow) -> Checked<String> {
    for (unsupported, why) in [
        (
            row.placeholder.is_some(),
            "resource placeholder source needs synchronous placeholder delivery; use a constant else empty value",
        ),
        (
            row.reader,
            "resource reader needs streaming delivery; use a one-shot source",
        ),
        // A declared source's `keep` is a native host's kept image (LLP 1162.000 D2): a
        // page's boot neither seeds nor forgets it, so the web lowers it as nothing.
        (
            row.keep && plan.fetch_named(plan.str(row.source)).is_none(),
            "resource keep needs a session kept-answer store; remove keep",
        ),
        (
            row.initial.len != 0,
            "resource initial needs baked-answer argument identity; use a constant else empty value",
        ),
    ] {
        if unsupported {
            return Err(crate::list_maximum::without_carrier(
                plan, row.ty, plan.str(row.name), why,
            ));
        }
    }
    value(
        &exact_plan_analysis::resource_placeholder(plan, row, &[], false)
            .ok_or("resource placeholder has no source value representation")?,
    )
}
pub(crate) fn value(v: &exact_plan::Value) -> Checked<String> {
    super::js_value::script_value::<true>(v)
}

/// A standalone read with a state-dependent argument has one stable member.
/// Its argument signature retires an outstanding reply when the input changes.
pub(crate) fn keyed(plan: &Plan) -> bool {
    *plan.facts.keyed_resources.get_or_init(|| {
        plan.resources.iter().any(|row| {
            if !row.each.is_empty() {
                return true;
            }
            if !plan.resource_pages.is_empty() || row.args.is_empty() {
                return false;
            }
            let package = plan.module_named(plan.str(row.source)).is_some();
            // A routed session already compares each request. A page that emits no
            // session leaves a read to its own argument signature.
            let session = crate::routes::enabled(plan) || !package && plan.facts.development;
            if plan.router.is_some() && session {
                return false;
            }
            if package {
                return row
                    .args
                    .iter()
                    .any(|arg| !crate::bindings::settled(plan, plan.arg(arg).expr, None));
            }
            // A stream also follows what other resources and mutations answer.
            if plan.facts.replies.streams(row.name)
                && !(row.args.iter())
                    .all(|arg| crate::bindings::settled(plan, plan.arg(arg).expr, None))
            {
                return true;
            }
            let Some(fetch) = plan.fetch_named(plan.str(row.source)) else {
                return false;
            };
            // The compact URL emitter substitutes literals at publication. Carried
            // requests already format immutable arguments at the time of the request.
            let literal_url = !carried(plan, fetch) && plan.str(fetch.body).is_empty();
            row.args.iter().any(|arg| {
                let code = plan.arg(arg).expr;
                changes(plan, code)
                    || literal_url
                        && !crate::active::access(plan, code, exact_plan::Opcode::LoadSlot)
                            .is_empty()
            })
        })
    })
}

/// Whether an argument can change with a state or with what another resource answers.
fn changes(plan: &Plan, code: exact_plan::Code) -> bool {
    crate::active::depends(plan, code)
        || plan.any_instruction(vec![code], |i| crate::active::reads_request_state(i.op))
}

pub(crate) fn family_member(
    plan: &Plan,
    row: &exact_plan::ResourcesRow,
) -> Checked<exact_plan::ResourcesRow> {
    let mut member = row.clone();
    if !row.each.is_empty() {
        member.ty = plan
            .type_(row.ty)
            .elem
            .ok_or("resource each needs a list type")?;
        member.each = Default::default();
    }
    Ok(member)
}

/// `admission` refuses such a resource at its line, as `plan:resource`.
pub(crate) const UNDECLARED: &str = "resource needs a declared source";

pub(crate) fn fetch_index(plan: &Plan, name: &str) -> Option<usize> {
    plan.fetches
        .iter()
        .position(|f| plan.str(plan.sources[f.source.0 as usize].name) == name)
}

fn request_context(row: &exact_plan::ResourcesRow) -> String {
    crate::control_emission::optional(row.context != 0, || format!("context:{},", row.context))
}

/// What a reply holds. A stream can start as `none`, which its events never are.
fn event_type(plan: &Plan, row: &exact_plan::ResourcesRow, source: usize) -> exact_plan::TypesId {
    if plan.facts.replies.streams(row.name) {
        plan.source(plan.fetches[source].source).ty
    } else {
        row.ty
    }
}

pub(crate) fn scalar_row(
    plan: &Plan,
    row: &exact_plan::ResourcesRow,
    direct: bool,
) -> Checked<String> {
    let initial = resource(plan, row)?;
    let source = fetch_index(plan, plan.str(row.source)).ok_or(UNDECLARED)?;
    let args = arguments(plan, row)?;
    let request = if tracks_inputs(plan) {
        let call = if direct {
            format!("sources[{source}](args)")
        } else {
            format!("requestFor({source},args)")
        };
        format!("inputs:()=>[{args}],request:args=>{call}")
    } else if direct {
        format!("request:()=>sources[{source}]([{args}])")
    } else {
        format!("request:()=>requestFor({source},[{args}])")
    };
    let gates = gates(plan, row)?;
    let context = request_context(row);
    Ok(format!(
        "{{value:{},pending:false,failed:false,failure:null,active:null,gate:{},{context}{request},decode:v=>{},source:{},origin:{}}}",
        initial,
        crate::mutation::resource_gate(&gates, &initial),
        decode_reply(
            plan,
            event_type(plan, row, source),
            &selected(plan, plan.fetches[source].pointer, "v"),
            Some(plan.str(row.name)),
            false,
            None,
            Marks::of(plan, plan.str(row.source)),
        )?,
        quote(exact_plan::authored_source(plan.str(row.source))),
        quote(plan.fetch_place(&plan.fetches[source]))
    ))
}

pub(crate) fn keyed_row(plan: &Plan, row: &exact_plan::ResourcesRow) -> Checked<String> {
    let member = family_member(plan, row)?;
    let entries = if let Some((list, key)) = plan.resource_each(row) {
        format!(
            "{}.map(p0=>[{},p0])",
            request_expr(plan, list)?,
            request_expr(plan, key)?
        )
    } else {
        "[[\"\",undefined]]".into()
    };
    let initial = resource(plan, &member)?;
    let mut ty = member.ty;
    let (args, carrier, input, origin) = if crate::modules::resource(plan, row) {
        (
            arguments(plan, row)?,
            format!(
                "request:args=>{}",
                crate::modules::local::request(plan, row, true)?
            ),
            "v".to_owned(),
            ",origin:'module'".to_owned(),
        )
    } else if esm::resource(plan, row) {
        let (args, carrier) = if esm::reuse_inputs(plan, row) {
            let (raw, encoded) = esm::split_arguments(plan, row)?;
            (raw, format!("appMember:true,encodeArgs:args=>[{encoded}]"))
        } else {
            (esm::arguments(plan, row)?, "appMember:true".to_owned())
        };
        (args, carrier, "v".to_owned(), String::new())
    } else {
        let source = fetch_index(plan, plan.str(row.source)).ok_or(UNDECLARED)?;
        if plan.fetches[source].params.len != row.args.len {
            return Err("resource source argument count".into());
        }
        let args = arguments(plan, row)?;
        let context = request_context(row);
        if row.each.is_empty() {
            ty = event_type(plan, row, source);
        }
        (
            args,
            format!("{context}request:args=>requestFor({source},args)"),
            selected(plan, plan.fetches[source].pointer, "v"),
            format!(",origin:{}", quote(plan.fetch_place(&plan.fetches[source]))),
        )
    };
    let gate = crate::mutation::keyed_gate(&gates(plan, row)?, !row.each.is_empty());
    let status = crate::visit_status::member(plan, row);
    Ok(format!(
        "{{each:{},entries:()=>{entries},members:[],initial:()=>{initial},value:{},pending:false,failed:false,failure:null,gate:{gate},args:p0=>[{args}],{carrier},{status}decode:v=>{},source:{}{origin}}}",
        !row.each.is_empty(),
        choose(row.each.is_empty(), initial.as_str(), "[]"),
        decode_reply(
            plan,
            ty,
            &input,
            Some(plan.str(row.name)),
            false,
            app_reply(plan, row),
            Marks::of(plan, plan.str(row.source)),
        )?,
        quote(exact_plan::authored_source(plan.str(row.source)))
    ))
}

#[cfg(test)]
#[path = "sources_viewport_tests.rs"]
mod viewport_tests;
