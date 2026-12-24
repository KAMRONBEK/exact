//! Localized texts on the web (LLP 1060). The locale slot changes only once
//! the selected table is available, and the document's language follows it.
use crate::control_emission::{choose, pick};
use crate::resource::{comma, quote};
use crate::{census::Census, events::Template, plan::Plan};
use exact_plan::LocalesRow;
use std::collections::BTreeMap;

const DIR: &str = "exact-texts";

// The compiler bakes only keys used by runtime calls. A clock alone can
// select locale names without contributing any messages.
pub(crate) fn enabled(plan: &Plan) -> bool {
    !plan.texts.is_empty()
}

pub(crate) fn document<'a>(plan: &'a Plan, declared: Option<&'a str>) -> (&'a str, bool) {
    let base = plan.locales.first();
    let tag = declared.unwrap_or_else(|| base.map_or("en", |row| plan.str(row.name)));
    (tag, base.is_some_and(|row| row.rtl))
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

fn reads_locale(plan: &Plan) -> bool {
    crate::wall_time::reads(plan).contains("resolvedLocale")
}

pub(crate) fn clock_slot(plan: &Plan) -> Option<usize> {
    slot(plan).filter(|_| reads_locale(plan))
}

/// The enclosing history write can still refuse a departing field's turn.
pub(crate) fn commit(plan: &Plan, runtime: &mut String) -> Result<(), String> {
    if plan.locales.len() < 2 {
        return Ok(());
    }
    let (previous, current) = if let Some(i) = slot(plan) {
        let slots = pick(plan.facts.cold_region.is_none(), ".slots");
        (format!("saved{slots}[{i}]"), format!("s{i}"))
    } else if reads_locale(plan) {
        (
            "$textsLocale(saved.resources)".into(),
            "$textsLocale(resources)".into(),
        )
    } else {
        return Ok(());
    };
    let outer = pick(plan.facts.route_blur.get(), "!routeBlur.field&&");
    runtime.before(
        "/*events.commit*/",
        &format!("if(saved&&{outer}{previous}!=={current})$textsShown({current});"),
    )
}

/// Match the longest whole subtag prefix as in Plan::resolve_locale.
/// Sorting at publication lets the browser scan the list once.
pub(crate) fn lookup(plan: &Plan) -> String {
    let mut tags: Vec<_> = plan.locales.iter().map(|row| plan.str(row.name)).collect();
    let base = quote(tags[0]);
    tags.sort_by_key(|tag| std::cmp::Reverse(tag.len()));
    let tags = comma(tags.into_iter().map(quote));
    format!("const requested=navigator.language.toLowerCase()+'-',resolved=[{tags}].find(t=>requested.startsWith(t.toLowerCase()+'-'))??{base};")
}

fn shown(plan: &Plan, census: &Census) -> String {
    let base = plan.str(plan.locales[0].name);
    let tag = match census.lang.as_deref().filter(|lang| *lang != base) {
        Some(lang) => format!("l==={}?{}:l", quote(base), quote(lang)),
        None => "l".into(),
    };
    let inside = census.fragment.is_some() || census.embed.is_some();
    let mount = "r instanceof ShadowRoot?r.host:r";
    let node = choose(inside, mount, "document.documentElement");
    let mut js = format!("function $textsShown(l){{const n={node};n.lang={tag};");
    let rtl = plan.locales.iter().filter(|row| row.rtl);
    let tags = comma(rtl.map(|row| quote(plan.str(row.name))));
    if !tags.is_empty() {
        js.push_str(&format!("n.dir=[{tags}].includes(l)?'rtl':'ltr';"));
    } else if inside {
        js.push_str("n.dir='ltr';");
    }
    js.push('}');
    if inside {
        js.push_str(&format!("$textsShown({});", quote(base)));
    }
    js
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

pub(crate) fn runtime(plan: &Plan, census: &Census) -> String {
    let Some(slot) = slot(plan) else {
        if plan.locales.len() < 2 || !reads_locale(plan) {
            return String::new();
        }
        // All enabled clocks share a sample. With none, keep the base language.
        let mut js = shown(plan, census);
        js.push_str("const $textsLocale=rows=>");
        for (i, row) in plan.resources.iter().enumerate() {
            if plan.str(row.source) == crate::wall_time::SOURCE {
                if let Some(field) = plan.field_index(row.ty, "resolvedLocale") {
                    js.push_str(&format!("rows[{i}].enabled&&rows[{i}].value[{field}]||"));
                }
            }
        }
        js.push_str(&quote(plan.str(plan.locales[0].name)));
        js.push(';');
        return js;
    };
    let base = &plan.locales[0];
    // JSON.parse preserves every catalog key, including "__proto__".
    let mut js = format!(
        "const $baseTexts=JSON.parse({}),$texts={{[{}]:$baseTexts}};",
        quote(&table(plan, base)),
        quote(plan.str(base.name)),
    );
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
    let clock = clock_slot(plan).is_some();
    if clock {
        js.push_str(&format!("let $textsReady={};", quote(plan.str(base.name))));
    }
    if plan.locales.len() == 1 {
        return js;
    }
    js.push_str(&shown(plan, census));
    let (current, apply) = if clock {
        (
            "$textsReady".to_owned(),
            "$textsReady=l;platformSample(true);".to_owned(),
        )
    } else {
        (format!("s{slot}"), format!("turn(()=>write({slot},l));"))
    };
    js.push_str(&format!(
        concat!(
            "const $loading=new Set();let $wanted;",
            "async function $textsSelect(){{if(hidden||!r.isConnected)return;",
            "{lookup}const l=$wanted=resolved;",
            "if(!$texts[l]){{if($loading.has(l))return;$loading.add(l);",
            "try{{const response=await fetch('/{dir}/'+l+'.json');",
            "if(!response.ok)throw Error('HTTP '+response.status);$texts[l]=await response.json();}}",
            "catch(e){{console.error('Exact texts for '+l+' did not load',e);return;}}",
            "finally{{$loading.delete(l);}}}}",
            "if($wanted===l&&!hidden&&r.isConnected&&{current}!==l){{{apply}}}}}",
        ),
        lookup=lookup(plan), dir=DIR, current=current, apply=apply
    ));
    js.push_if(plan.facts.development, "if(!globalThis.exactSessionCold){");
    js.push_str(concat!(
        "queueMicrotask($textsSelect);addEventListener('languagechange',$textsSelect);",
        "r.addEventListener('exact-retire',()=>removeEventListener('languagechange',$textsSelect),{once:true});"
    ));
    js.push_if(plan.facts.development, "}");
    js
}

#[cfg(test)]
#[path = "texts_tests.rs"]
mod tests;
