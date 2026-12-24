//! Localized texts on the web (LLP 1060). The locale slot changes only once
//! the selected table is available.
use crate::{events::Template, plan::Plan, resource::quote};
use exact_plan::LocalesRow;
use std::collections::BTreeMap;

const DIR: &str = "exact-texts";

// The compiler bakes only keys used by runtime calls. A clock alone can
// select locale names without contributing any messages.
pub(crate) fn enabled(plan: &Plan) -> bool {
    !plan.texts.is_empty()
}

/// Whether the page can need the table of a language other than its base.
pub(crate) fn loads(plan: &Plan) -> bool {
    plan.locales.len() > 1 && slot(plan).is_some()
}

fn slot(plan: &Plan) -> Option<usize> {
    let locale = plan.locale.filter(|_| enabled(plan))?;
    crate::resource::slots(plan)
        .iter()
        .position(|&id| id == locale.0)
}

pub(crate) fn clock_slot(plan: &Plan) -> Option<usize> {
    slot(plan).filter(|_| crate::wall_time::reads(plan).contains("resolvedLocale"))
}

/// The longest matching subtag prefix, as in Plan::resolve_locale.
pub(crate) fn lookup(plan: &Plan) -> String {
    let language = crate::control_emission::choose(
        crate::commands::selected(plan).locale,
        "($textsChoice||navigator.language)",
        "navigator.language",
    );
    let tags = crate::resource::comma(plan.locales.iter().map(|row| quote(plan.str(row.name))));
    format!("const tags=[{tags}];let requested={language}.toLowerCase(),resolved;while(requested){{resolved=tags.find(tag=>tag.toLowerCase()===requested);if(resolved)break;const end=requested.lastIndexOf('-');if(end<0)break;requested=requested.slice(0,end);}}")
}

fn table(plan: &Plan, row: &LocalesRow) -> String {
    let texts = &plan.texts[row.texts.start as usize..][..row.texts.len as usize];
    let table: BTreeMap<_, _> = texts
        .iter()
        .map(|t| (plan.str(t.key), plan.str(t.text)))
        .collect();
    serde_json::to_string(&table).unwrap()
}

pub(crate) fn assets(plan: &Plan, assets: &mut BTreeMap<String, Vec<u8>>) {
    if !enabled(plan) {
        return;
    }
    for row in plan.locales.iter().skip(1) {
        let name = format!("{DIR}/{}.json", plan.str(row.name));
        assets.insert(name, table(plan, row).into_bytes());
    }
}

fn messages(plan: &Plan, js: &mut String) {
    let base = &plan.locales[0];
    // JSON.parse preserves every catalog key, including "__proto__".
    js.push_str(&format!(
        "const $baseTexts=JSON.parse({}),$texts={{[{}]:$baseTexts}};",
        quote(&table(plan, base)),
        quote(plan.str(base.name)),
    ));
    js.push_str("function $t(l,k,a){const t=$texts[l],s=Object.hasOwn(t,k)?t[k]:$baseTexts[k];");
    if plan.texts.iter().any(|row| {
        exact_plan::strings::placeholders(plan.str(row.text))
            .next()
            .is_some()
    }) {
        crate::expr::Helper::CheckedJoin.require(plan);
        // Validation leaves only escaped literals and named variables. Bound
        // repeated substitutions before allocating the expanded message.
        js.push_str(concat!(
            r"if(a.length){const parts=s.split(/(\\.|{[^}]+})/g),args=Object.create(null);",
            "for(let i=0;i<a.length;i+=2)args[a[i]]=a[i+1];",
            r"for(let i=1;i<parts.length;i+=2){const p=parts[i];parts[i]=p[0]==='\\'?p[1]:args[p.match(/[\w-]+/)[0]]??p;}",
        ));
        js.push_str(&format!(
            "return $checkedJoin(parts,'',{});}}",
            exact_plan::strings::MAX_STRING
        ));
    }
    js.push_str(r"return s.replace(/\\(.)/g,'$1');}");
}

// A clock behind a closed gate keeps its previous answer. Wait until at
// least one clock can publish the selected language.
fn clock_gate(plan: &Plan) -> String {
    let mut enabled = Vec::new();
    for (i, row) in plan.resources.iter().enumerate() {
        if plan.str(row.source) != crate::wall_time::SOURCE {
            continue;
        }
        if row.gate.is_empty() {
            return String::new();
        }
        enabled.push(format!("resources[{i}].enabled"));
    }
    format!("if({})", enabled.join("||"))
}

pub(crate) fn prepare(plan: &Plan, runtime: &mut String) -> Result<(), String> {
    let Some(i) = clock_slot(plan) else {
        return Ok(());
    };
    // Route guards can read t(). Only a gated clock needs to wait for
    // the resource sweep to know whether it has opened in this turn.
    let gate = clock_gate(plan);
    let at = if gate.is_empty() {
        "/*guard.enforce*/"
    } else {
        "/*clock.prepare*/"
    };
    runtime.before(at, &format!("{gate}s{i}=$textsReady;"))
}

// A routed turn can wait for a view module and run again. Publish the
// document language only on the turn that accepts the corresponding view.
pub(crate) fn publish(plan: &Plan, turn: &mut String) -> Result<(), String> {
    let clock = crate::wall_time::reads(plan).contains("resolvedLocale");
    if !clock && !loads(plan) {
        return Ok(());
    }
    let mut accept = if clock && slot(plan).is_none() {
        clock_gate(plan)
    } else {
        String::new()
    };
    let shown = slot(plan).map_or_else(|| "$textsReady".into(), |i| format!("s{i}"));
    accept.push_str(&format!(
        "if(document.documentElement.lang!=={shown})document.documentElement.lang={shown};"
    ));
    if !clock {
        // Retry a refused table after the next successful action. Keep that
        // action independent so a bad translation cannot block other input.
        accept.push_str(&format!("if({shown}!==$wanted&&$texts[$wanted]&&!commands.some(([f])=>f===$textsKeep))$textsSelect();"));
    }
    turn.after("if(result==='Accepted'){", &accept)
}

pub(crate) fn runtime(plan: &Plan, app_id: Option<&str>) -> Result<String, String> {
    let slot = slot(plan);
    let picker = crate::commands::selected(plan).locale;
    if slot.is_none() && !picker {
        return Ok(String::new());
    }
    let mut js = String::new();
    if picker {
        let id = app_id
            .filter(|s| !s.is_empty())
            .ok_or("setLocale needs app.id in app.json")?;
        let key = quote(&format!("exact:locale:{id}"));
        js.push_str(&format!("const $textsKey={key};"));
        js.push_str(include_str!("locale.js"));
    }
    if slot.is_some() {
        messages(plan, &mut js);
    }
    let clock = crate::wall_time::reads(plan).contains("resolvedLocale");
    if clock {
        let base = quote(plan.str(plan.locales[0].name));
        js.push_str(&format!("let $textsReady={base};"));
    }
    if plan.locales.len() == 1 && !picker {
        return Ok(js);
    }
    let lookup = lookup(plan);
    if let Some(slot) = slot.filter(|_| plan.locales.len() > 1) {
        let (current, apply) = if clock {
            (
                "$textsReady".to_owned(),
                "$textsReady=l;platformSample(true);".to_owned(),
            )
        } else if picker {
            (
                format!("s{slot}"),
                format!("turn(()=>{{if($wanted===l)write({slot},l);}});"),
            )
        } else {
            (format!("s{slot}"), format!("turn(()=>write({slot},l));"))
        };
        js.push_str(&format!(
            concat!(
                "const $loading=new Set();let $wanted;",
                "async function $textsSelect(){{if(hidden||!r.isConnected)return;",
                "{lookup}const l=$wanted=resolved??tags[0];",
                "if(!$texts[l]){{if($loading.has(l))return;$loading.add(l);",
                "try{{const response=await fetch('/{dir}/'+l+'.json');",
                "if(!response.ok)throw Error('HTTP '+response.status);$texts[l]=await response.json();}}",
                "catch(e){{console.error('Exact texts for '+l+' did not load',e);return;}}",
                "finally{{$loading.delete(l);}}}}",
                "if($wanted===l&&!hidden&&r.isConnected&&{current}!==l){{{apply}}}"
            ),
            lookup = lookup, dir = DIR, current = current, apply = apply
        ));
    } else {
        js.push_str(&format!("function $textsSelect(){{if(hidden||!r.isConnected)return;{lookup}const l=resolved??tags[0];"));
        if clock {
            js.push_str("if($textsReady!==l){$textsReady=l;platformSample(true);}");
        } else {
            js.push_str("if(document.documentElement.lang!==l)document.documentElement.lang=l;");
        }
    }
    js.push_str(concat!(
        "}queueMicrotask($textsSelect);addEventListener('languagechange',$textsSelect);",
        "r.addEventListener('exact-retire',()=>removeEventListener('languagechange',$textsSelect),{once:true});"
    ));
    Ok(js)
}

#[cfg(test)]
#[path = "texts_tests.rs"]
mod tests;
