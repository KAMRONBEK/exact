//! Localized texts on the web (LLP 1060). The locale slot changes only once
//! the selected table is available, and the document's language follows it.
use crate::control_emission::{choose, pick};
use crate::regions::Edit;
use crate::resource::{comma, quote};
use crate::view_texts::{form, Form};
use crate::{census::Census, events::Template, plan::Plan};
use exact_core_engine::DevStyleSnapshot;
use exact_plan::{Code, LocalesRow, Opcode};
use serde_json::Value;
use std::collections::BTreeMap;

pub(crate) const DIR: &str = "exact-texts";

// A language change updates formats and translations together.
// A single format locale never needs a language change.
pub(crate) fn writes(plan: &Plan) -> impl Iterator<Item = u32> {
    let read = !plan.texts.is_empty() || crate::commands::selected(plan).lang;
    let locale = plan.locale.filter(|_| read);
    let format = plan
        .format
        .filter(|_| plan.locales.len() > 1 && !crate::formats::used(plan).is_empty());
    locale.into_iter().chain(format).map(|id| id.0)
}

pub(crate) fn enabled(plan: &Plan) -> bool {
    writes(plan).next().is_some()
}

pub(crate) fn document<'a>(plan: &'a Plan, declared: Option<&'a str>) -> (&'a str, bool) {
    let base = plan.locales.first();
    let tag = declared.unwrap_or_else(|| base.map_or("en", |row| plan.str(row.name)));
    (tag, base.is_some_and(|row| row.rtl))
}

/// Whether another language than the base has a file with its texts, its format record or both.
pub(crate) fn files(plan: &Plan) -> bool {
    plan.locales.len() > 1 && (!plan.texts.is_empty() || !crate::formats::used(plan).is_empty())
}

/// Whether the page can change to a language other than its base.
pub(crate) fn loads(plan: &Plan) -> bool {
    plan.locales.len() > 1 && slot(plan).is_some()
}

fn slots<'a>(plan: &'a Plan) -> impl Iterator<Item = usize> + 'a {
    writes(plan).filter_map(|id| crate::resource::slots(plan).iter().position(|&s| s == id))
}

/// Whether one of these expressions shows a text or a date in the reader's language, also as an
/// argument of a component.
pub(crate) fn translated(plan: &Plan, shown: impl Iterator<Item = Code>) -> bool {
    let mut found = false;
    if loads(plan) {
        crate::active::view_inputs(plan, shown.collect(), false, |op, id| {
            found |= op == Opcode::LoadSlot && writes(plan).any(|slot| slot == id);
        });
    }
    found
}

/// Whether the page at `url` draws something else for a reader of another language than `page`,
/// which has the base language. A component or a loop can draw a text that its caller translated.
pub(crate) fn redraws(plan: &Plan, url: &str, page: &DevStyleSnapshot) -> bool {
    let drawn = |page: &DevStyleSnapshot| -> Vec<_> {
        let views = crate::routes::split::visible_views(plan, page);
        let nodes = views.into_iter().filter_map(|id| page.view_node(id));
        nodes.map(|n| (n.node_type, n.props.clone())).collect()
    };
    let base = drawn(page);
    plan.locales.iter().skip(1).any(|row| {
        plan.boot_in(url, row, false)
            .map_or(true, |page| drawn(&page) != base)
    })
}

fn slot(plan: &Plan) -> Option<usize> {
    slots(plan).next()
}

fn reads_locale(plan: &Plan) -> bool {
    crate::wall_time::reads(plan).contains("resolvedLocale") || turns(plan)
}

/// Whether `exactTime().direction` can change while the page is open. A page whose tables all
/// read the same way has one answer.
pub(crate) fn turns(plan: &Plan) -> bool {
    let base = document(plan, None).1;
    crate::wall_time::reads(plan).contains("direction")
        && plan.locales.iter().any(|row| row.rtl != base)
}

/// The direction of `locale`, a JavaScript expression that names the table in use.
pub(crate) fn direction(plan: &Plan, locale: &str) -> String {
    if turns(plan) {
        format!("([{}].includes({locale})?'rtl':'ltr')", right_to_left(plan))
    } else {
        choose(document(plan, None).1, "'rtl'", "'ltr'").into()
    }
}

fn right_to_left(plan: &Plan) -> String {
    let rows = plan.locales.iter().filter(|row| row.rtl);
    comma(rows.map(|row| quote(plan.str(row.name))))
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

/// Try the longest catalog names first. A trailing hyphen on both tags
/// lets one prefix check cover exact matches and whole subtags.
pub(crate) fn lookup(plan: &Plan) -> String {
    let picker = crate::commands::selected(plan).locale;
    let choice = choose(picker, "$textsChoice?[$textsChoice]:", "");
    let mut tags: Vec<_> = plan.locales.iter().map(|row| plan.str(row.name)).collect();
    let base = quote(tags[0]);
    tags.sort_by_key(|tag| std::cmp::Reverse(tag.len()));
    format!(
        concat!(
            "const p=navigator.languages;let resolved={base};",
            "for(let t of {choice}p?.length?p:[navigator.language])",
            "if(typeof t=='string'&&t.length<=64&&/^[a-z0-9]+(-[a-z0-9]+)*$/i.test(t)){{",
            "t=t.toLowerCase()+'-';",
            "const k=[{tags}].find(k=>t.startsWith(k.toLowerCase()+'-'));",
            "if(k){{resolved=k;break}}}}"
        ),
        choice = choice,
        base = base,
        tags = comma(tags.into_iter().map(quote)),
    )
}

/// The element that carries the app's `lang` and `dir`, and whether it is inside another page.
fn root(census: &Census) -> (&'static str, bool) {
    let inside = census.fragment.is_some() || census.embed.is_some();
    let mount = "r instanceof ShadowRoot?r.host:r";
    (choose(inside, mount, "document.documentElement"), inside)
}

fn shown(plan: &Plan, census: &Census, picker: bool) -> String {
    let base = plan.str(plan.locales[0].name);
    let (lang, _) = document(plan, census.lang.as_deref().filter(|_| !picker));
    let tag = if lang == base {
        "l".into()
    } else {
        format!("l==={}?{}:l", quote(base), quote(lang))
    };
    let (node, inside) = root(census);
    let mut js = format!("function $textsShown(l){{const n={node};n.lang={tag};");
    let tags = right_to_left(plan);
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

/// The messages of one language by key.
pub(crate) fn table<'a>(plan: &'a Plan, row: &LocalesRow) -> BTreeMap<&'a str, &'a str> {
    let texts = &plan.texts[row.texts.start as usize..][..row.texts.len as usize];
    let rows = texts.iter();
    rows.map(|t| (plan.str(t.key), plan.str(t.text))).collect()
}

/// A request document and its activation must read the same edition of the messages.
pub(crate) fn requested(plan: &Plan) -> bool {
    !plan.facts.development
        && plan
            .routes
            .iter()
            .any(|r| r.render == exact_plan::RenderPolicy::Request)
        && crate::request_answers::has_data(plan)
}

/// Cold inspection and embedded scripts need their base texts inline.
pub(crate) fn separate(plan: &Plan, census: &Census) -> bool {
    census.fragment.is_none()
        && census.embed.is_none()
        && !census.split_regions
        && !plan.texts.is_empty()
        && loads(plan)
        && !plan.places.is_some_and(|(map, _)| map.language_documents())
        && if census.development {
            census.dev_previews
        } else {
            crate::view_texts::heavy(plan) && (!census.tx_split || requested(plan))
        }
}

pub(crate) const HIDE: &str =
    "<style data-exact-texts>@media(scripting:enabled){body>*{visibility:hidden}}</style>";
pub(crate) const COLD_PREVIEW: &str = "if(globalThis.exactSessionCold){document.querySelector('style[data-exact-texts]').disabled=true;return;}";

/// A page with an explicit request language takes it over even when the browser would choose
/// differently. An ordinary visit uses the same saved choice as later changes.
pub(crate) fn opening_choice(plan: &Plan, census: &Census) -> Result<String, String> {
    let mut choice = "of()".to_owned();
    if crate::commands::selected(plan).locale {
        let key = quote(&choice_key(census)?);
        choice = format!("of((()=>{{try{{return sessionStorage.getItem({key})??localStorage.getItem({key})}}catch{{}}}})())");
    }
    if requested(plan) {
        // A path-only answer has base markup. Show it during the fetch only
        // when the browser also chose the base table.
        let base = quote(plan.str(plan.locales[0].name));
        let digest = crate::web_keep::plan_digest12(plan);
        choice = format!(
            r#"(()=>{{const a=document.querySelector('script[data-exact-answers][data-exact-plan="{digest}"]'),l=a?.dataset.exactLanguage??{choice};if(a&&l==={base})document.querySelector('style[data-exact-texts]')?.remove();return l}})()"#
        );
    }
    Ok(choice)
}

pub(crate) fn fetch_opening(plan: &Plan, census: &Census) -> Result<String, String> {
    let choice = opening_choice(plan, census)?;
    let lookup = lookup(plan);
    let read = reader(plan);
    Ok(format!("(()=>{{const of=$textsChoice=>{{{lookup}return resolved;}},l={choice},read={read};return read(l).then(table=>r.exactTexts={{l,tables:{{[l]:table}},read,of}})}})()"))
}

fn reader(plan: &Plan) -> String {
    let check = if requested(plan) {
        format!(
            r#"if(table['\x1fplan']!=="{}")throw Object.assign(Error("The page and its translations are from different builds"),{{gone:true}});"#,
            crate::web_keep::plan_digest12(plan)
        )
    } else {
        String::new()
    };
    format!("async l=>{{const res=await {}+l+'.json');if(!res.ok)throw Object.assign(Error(res.status),{{gone:res.status===404||res.status===410}});const table=await res.json();{check}return table}}",ask_whole("/"))
}

/// Wait before claiming the opening requests. The retry script looks at its preceding element.
/// Keep the style there so it cannot mistake an earlier request script for a failed load.
pub(crate) fn open(plan: &Plan, census: &Census) -> Result<String, String> {
    let read = if plan.facts.tx_split {
        "$T.open([])".into()
    } else {
        fetch_opening(plan, census)?
    };
    Ok(format!(
        concat!(
            "document.currentScript.replaceWith(document.querySelector('style[data-exact-texts]')??'');",
            "{cold}{page}for(let wait=250;;wait=Math.min(5000,wait*2)){{",
            "try{{await {read};break}}",
            "catch(error){{console.error('Exact texts did not load',error);",
            "if(error.gone||error.name==='SyntaxError'){{document.querySelector('style[data-exact-texts]')?.remove();return}}",
            "await new Promise(resolve=>setTimeout(resolve,wait));if(!r.isConnected)return;}}}}"
        ),
        cold = pick(census.development,COLD_PREVIEW),
        page = pick(plan.facts.tx_split,"const $T=$openingTexts(),$texts=$T.tables;"),
        read = read
    ))
}

pub(crate) fn assets(plan: &Plan, census: &Census, assets: &mut BTreeMap<String, Vec<u8>>) {
    if !files(plan) || plan.places.is_some_and(|(map, _)| map.language_documents()) {
        return;
    }
    let formats = (!crate::formats::used(plan).is_empty()).then(|| crate::formats::key(plan));
    let complete = separate(plan, census);
    let start = usize::from(!complete);
    let fallback = complete
        .then(|| table(plan, &plan.locales[0]))
        .unwrap_or_default();
    let edition = (complete && requested(plan)).then(|| crate::web_keep::plan_digest12(plan));
    for (i, row) in plan.locales.iter().enumerate().skip(start) {
        let name = format!("{DIR}/{}.json", plan.str(row.name));
        let rows = table(plan, row).into_iter();
        let mut table: BTreeMap<_, Value> = rows.map(|(key, text)| (key, text.into())).collect();
        for (&key, &text) in &fallback {
            table.entry(key).or_insert_with(|| text.into());
        }
        if let Some(digest) = &edition {
            table.insert("\u{1f}plan", digest.as_str().into());
        }
        if let Some(key) = formats.as_ref().filter(|_| i != 0) {
            table.insert(key, crate::formats::record(plan, row).into());
        }
        assets.insert(name, serde_json::to_vec(&table).unwrap());
    }
}

/// How a script starts to ask for the one file of a language, below the address `root`.
pub(crate) fn ask_whole(root: &str) -> String {
    format!("fetch('{root}{DIR}/'")
}

fn messages(plan: &Plan, census: &Census, form: Form, js: &mut String) {
    let base = &plan.locales[0];
    let escapes = plan
        .texts
        .iter()
        .any(|row| plan.str(row.text).contains('\\'));
    // JSON.parse preserves every catalog key, including "__proto__".
    let rows = || quote(&serde_json::to_string(&table(plan, base)).unwrap());
    let name = quote(plan.str(base.name));
    // The files of the views lack no key.
    let lookup = match form {
        Form::Page => "function $t(l,k,a){const s=$texts[l][k];".into(),
        Form::Whole if !separate(plan, census) => format!("const $baseTexts=JSON.parse({}),$texts={{[{name}]:$baseTexts}};function $t(l,k,a){{const t=$texts[l],s=Object.hasOwn(t,k)?t[k]:$baseTexts[k];",rows()),
        Form::Whole | Form::Boot => concat!(
            "const $T=r.exactTexts,$texts=$T.tables;",
            "function $t(l,k,a){const s=$texts[l][k];"
        ).into(),
    };
    js.push_str(&lookup);
    if plan.texts.iter().any(|row| {
        exact_plan::strings::placeholders(plan.str(row.text))
            .next()
            .is_some()
    }) {
        crate::expr::Helper::CheckedJoin.require(plan);
        // Validation leaves only escaped literals and named variables. Bound
        // repeated substitutions before allocating the expanded message.
        js.push_str("if(a.length){const parts=s.split(/(");
        js.push_if(escapes, r"\\.|");
        js.push_str(concat!(
            "{[^}]+})/g),args=Object.create(null);",
            "for(let i=0;i<a.length;i+=2)args[a[i]]=a[i+1];",
            "for(let i=1;i<parts.length;i+=2){const p=parts[i];parts[i]=",
        ));
        js.push_if(escapes, r"p[0]==='\\'?p[1]:");
        js.push_str(r"args[p.match(/[\w-]+/)[0]]??p;}");
        js.push_str(&format!(
            "return $checkedJoin(parts,'',{});}}",
            exact_plan::strings::MAX_STRING
        ));
    }
    js.push_str(choose(
        escapes,
        r"return s.replace(/\\(.)/g,'$1');}",
        "return s;}",
    ));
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
    if clock_slot(plan).is_none() {
        return Ok(());
    }
    // Route guards can read t(). Only a gated clock needs to wait for
    // the resource sweep to know whether it has opened in this turn.
    let gate = clock_gate(plan);
    let at = if gate.is_empty() {
        "/*guard.enforce*/"
    } else {
        "/*clock.prepare*/"
    };
    let assign: String = slots(plan).map(|i| format!("s{i}=")).collect();
    runtime.before(at, &format!("{gate}{assign}$textsReady;"))
}

// A routed turn can wait for a view module and run again. Publish the
// document language only on the turn that accepts the corresponding view.
pub(crate) fn publish(plan: &Plan, boots: bool, turn: &mut String) -> Result<(), String> {
    let clock = reads_locale(plan);
    if !clock && !loads(plan) {
        return Ok(());
    }
    let mut accept = if clock && slot(plan).is_none() {
        clock_gate(plan)
    } else {
        String::new()
    };
    let shown = slot(plan).map_or_else(|| "$textsReady".into(), |i| format!("s{i}"));
    let outer = pick(plan.facts.route_blur.get(), "!routeBlur.field&&");
    accept.push_str(&format!(
        "if({outer}document.documentElement.lang!=={shown})$textsShown({shown});"
    ));
    if !clock {
        // Retry a refused table after the next successful action. Keep that
        // action independent so a bad translation cannot block other input.
        let loaded = "!$T.late($wanted).length";
        let ready = match form(plan, boots) {
            Form::Whole => choose(files(plan), "$texts[$wanted]", "$wanted").into(),
            Form::Boot => {
                format!("(/*split-texts{{*/{loaded}||/*}}split-texts*//*whole-texts{{*/$texts[$wanted]||/*}}whole-texts*/false)")
            }
            Form::Page => loaded.to_owned(),
        };
        accept.push_str(&format!(
            "if({shown}!==$wanted&&{ready}&&!commands.some(([f])=>f===$textsKeep))$textsSelect();"
        ));
    }
    turn.after("if(result==='Accepted'){", &accept)
}

pub(crate) fn runtime(plan: &Plan, census: &Census) -> Result<String, String> {
    let slot = slot(plan);
    let picker = crate::commands::selected(plan).locale;
    if slot.is_none() && !picker {
        if plan.locales.len() < 2 || !reads_locale(plan) {
            return Ok(String::new());
        }
        // All enabled clocks share a sample. With none, keep the base language.
        let named = crate::wall_time::reads(plan).contains("resolvedLocale");
        let (mut js, name, base) = if named {
            let base = quote(plan.str(plan.locales[0].name));
            (shown(plan, census, picker), "resolvedLocale", base)
        } else {
            // No text comes from a table, so only the layout turns and `lang` stays.
            let base = choose(document(plan, None).1, "'rtl'", "'ltr'");
            let (node, inside) = root(census);
            let mut js = format!("function $textsShown(d){{const n={node};n.dir=d;}}");
            js.push_if(inside, &format!("$textsShown({base});"));
            (js, "direction", base.into())
        };
        js.push_str("const $textsLocale=rows=>");
        for (i, row) in plan.resources.iter().enumerate() {
            if plan.str(row.source) == crate::wall_time::SOURCE {
                if let Some(field) = plan.field_index(row.ty, name) {
                    js.push_str(&format!("rows[{i}].enabled&&rows[{i}].value[{field}]||"));
                }
            }
        }
        js.push_str(&base);
        js.push(';');
        return Ok(js);
    }
    let mut js = String::new();
    let form = form(plan, census.data_regions);
    let opened = form == Form::Boot || separate(plan, census);
    if picker {
        let key = quote(&choice_key(census)?);
        js.push_str(&format!("const $textsKey={key};"));
        js.push_str(include_str!("locale.js"));
    }
    if slot.is_some() && !plan.texts.is_empty() {
        messages(plan, census, form, &mut js);
    } else if slot.is_some() && files(plan) {
        let base = quote(plan.str(plan.locales[0].name));
        js.push_str(&format!("const $texts={{[{base}]:{{}}}};"));
    }
    let clock = reads_locale(plan);
    if clock {
        let base = quote(plan.str(plan.locales[0].name));
        let first = first(plan, census, base);
        js.push_str(&format!("let $textsReady={first};"));
    }
    if plan.locales.len() == 1 && !picker {
        return Ok(js);
    }
    js.push_str(&shown(plan, census, picker));
    if opened {
        js.push_str(
            "$textsShown($T.l);document.querySelector('style[data-exact-texts]')?.remove();",
        );
        js.push_if(form == Form::Whole, "delete r.exactTexts;");
    }
    let lookup = lookup(plan);
    if loads(plan) {
        let mut write = comma(slots(plan).map(|i| format!("write({i},l)")));
        if slots(plan).count() > 1 {
            write = format!("({write})");
        }
        // A continuation can start with only the text slot in the reader's language.
        let mut stale = slots(plan)
            .map(|i| format!("s{i}!==l"))
            .collect::<Vec<_>>()
            .join("||");
        if slots(plan).count() > 1 {
            stale = format!("({stale})");
        }
        // A browser test installs the language before the opening turn.
        let staged = if plan.facts.test_hooks {
            let set: String = slots(plan).map(|i| format!("s{i}=l;")).collect();
            format!("if(globalThis.__exactTest?.staging){{{set}}}else ")
        } else {
            String::new()
        };
        let (stale, apply) = if clock {
            (
                "$textsReady!==l".to_owned(),
                "$textsReady=l;platformSample(true);".to_owned(),
            )
        } else if picker {
            (
                stale,
                format!("{staged}turn(()=>{{if($wanted===l){write};}});"),
            )
        } else {
            (stale, format!("{staged}turn(()=>{write});"))
        };
        // An entry is a promise until its file arrives. A continuation takes over a pending
        // one (`continued`). Of several calls that wait for a promise, the first replaces it
        // and goes on. A failure leaves the entry undefined, so the tag can be tried again.
        let now = format!("[s{}{}]", slot.unwrap(), pick(clock, ",$textsReady"));
        js.push_str(&match form {
            Form::Whole => String::new(),
            Form::Boot => split_part(form, &format!("$T.now=()=>{now};")),
            // The loader declares `$T` further down the script.
            Form::Page => format!("function $textsNow(){{return {now};}}"),
        });
        js.push_str("let $wanted;async function $textsSelect(){if(hidden||!r.isConnected)return;");
        let fill = FILL.replace("/*choice*/", pick(picker, "$textsChoice"));
        js.push_str(pick(form != Form::Whole, "let l;"));
        js.push_str(&split_part(form, &fill));
        let declare = pick(form == Form::Whole, "const ");
        let mut whole = if opened {
            format!(
                "{declare}l=$wanted=$T.of({});",
                pick(picker, "$textsChoice")
            )
        } else {
            format!("{lookup}{declare}l=$wanted=resolved;")
        };
        if files(plan) {
            let read = if opened {
                "$T.read(l)".to_owned()
            } else {
                format!("{}+l+'.json').then(res=>{{if(!res.ok)throw Error(res.status);return res.json();}})",ask_whole(crate::embed_build::root(plan)))
            };
            whole.push_str(&format!(
                concat!(
                    "if(!$texts[l]||$texts[l] instanceof Promise){{",
                    "const p=$texts[l]??={read}",
                    ".catch(error=>console.error('Exact texts did not load',l,error));",
                    "const table=await p;if($texts[l]!==p||!($texts[l]=table))return;}}"
                ),
                read = read
            ));
        }
        js.push_str(&match form {
            Form::Whole => whole,
            Form::Boot => format!("/*whole-texts{{*/{{{whole}}}/*}}whole-texts*/"),
            Form::Page => String::new(),
        });
        js.push_str(&format!(
            "if($wanted===l&&!hidden&&r.isConnected&&{stale}){{{apply}}}"
        ));
    } else {
        js.push_str(&format!(
            "function $textsSelect(){{if(hidden||!r.isConnected)return;{lookup}const l=resolved;"
        ));
        if clock {
            js.push_str("if($textsReady!==l){$textsReady=l;platformSample(true);}");
        } else {
            js.push_str("if(document.documentElement.lang!==l)$textsShown(l);");
        }
    }
    js.push('}');
    js.push_if(plan.facts.development, "if(!globalThis.exactSessionCold){");
    if plan.facts.development
        && files(plan)
        && loads(plan)
        && !crate::viewport_list::enabled(plan)
        && !crate::leaf_updates::enabled(plan)
        && !plan.facts.covered_regions.get()
        && !plan.facts.route_blur.get()
    {
        // A closed clock can publish the ready table before its replacement arrives.
        let mut active = slots(plan).map(|i| format!("s{i}===l")).collect::<Vec<_>>();
        if clock {
            active.push("$textsReady===l".into());
        }
        let active = active.join("||");
        js.push_str(&format!(r#"
const refreshing=new Map();
function refreshTexts(event){{
  event.preventDefault();
  for(const l of event.detail.split(','))if(Object.hasOwn($texts,l))refreshTable(l);
}}
async function refreshTable(l){{
  refreshing.delete(l);
  if(!({active})){{
    delete $texts[l];
    if(l===$wanted)await $textsSelect();
    return;
  }}
  const request={ask}+l+'.json',{{cache:'no-cache'}});
  refreshing.set(l,request);
  try{{
    const response=await request;
    if(!response.ok)throw Error(response.status);
    const table=await response.json();
    if(refreshing.get(l)!==request||hidden||!r.isConnected)return;
    $texts[l]=table;
    if({active}){{
      if(typeof cacheRefuse!=='undefined')cacheRefuse();
      turn(()=>{{}});
    }}
  }}catch(error){{
    if(refreshing.get(l)!==request||hidden||!r.isConnected)return;
    console.error('Exact texts did not load',l,error);
    location.reload();
  }}
  finally{{if(refreshing.get(l)===request)refreshing.delete(l)}}
}}
addEventListener('exact-texts',refreshTexts);
r.addEventListener('exact-retire',()=>removeEventListener('exact-texts',refreshTexts),{{once:true}});
"#, ask = ask_whole(crate::embed_build::root(plan))));
    }
    if !opened || form == Form::Boot && !requested(plan) {
        js.push_str(FIRST_SELECT);
    }
    js.push_str(concat!(
        "addEventListener('languagechange',$textsSelect);",
        "r.addEventListener('exact-retire',()=>removeEventListener('languagechange',$textsSelect),{once:true});"
    ));
    js.push_if(plan.facts.development, "}");
    Ok(js)
}

/// Marks code that belongs only to a page with the texts of its views in files of their own.
fn split_part(form: Form, js: &str) -> String {
    match form {
        Form::Whole => String::new(),
        Form::Boot => format!("/*split-texts{{*/{js}/*}}split-texts*/"),
        Form::Page => js.to_owned(),
    }
}

/// Loads the texts of every view that the page has. Of several calls, only the last goes on. A
/// missing file belongs to a later publication, so the page opens again in the language chosen,
/// unless it has just tried that language as it opened.
const FILL: &str = concat!(
    "l=$wanted=$T.of(/*choice*/);const q=++$T.run;",
    "try{await $T.fill(l);}catch(error){console.error('Exact texts did not load',l,error);",
    "if(error.gone&&q===$T.run&&$T.failed!==l)location.reload();return;}",
    "if(q!==$T.run)return;"
);

/// Where the browser keeps the language that a person chose.
pub(crate) fn choice_key(census: &Census) -> Result<String, String> {
    let id = census.app_id.as_deref().filter(|id| !id.is_empty());
    let id = id.ok_or("setLocale needs app.id in app.json")?;
    Ok(format!("exact:locale:{id}"))
}

/// The language of the first turn. A boot that loads the texts has already found the reader's.
pub(crate) fn first(plan: &Plan, census: &Census, base: String) -> String {
    if form(plan, census.data_regions) == Form::Boot || separate(plan, census) {
        "$T.l".into()
    } else {
        base
    }
}

/// The condition, before an alternative, that the page opens in another language than its markup.
pub(crate) fn redrawn(plan: &Plan, census: &Census) -> String {
    match form(plan, census.data_regions) {
        Form::Boot => {
            let base = quote(plan.str(plan.locales[0].name));
            format!("$T.l!=={base}||")
        }
        _ if separate(plan, census) => "true||".into(),
        _ => String::new(),
    }
}

const FIRST_SELECT: &str = "queueMicrotask($textsSelect);";

/// The edits of a continuation to this `runtime`, which starts at `start` in the script. Its first
/// view reads the language that the document has loaded, and it waits for a file that the document
/// has requested. It selects only once it runs, since a continuation can be replaced before.
pub(crate) fn continued(plan: &Plan, runtime: &str, start: usize) -> impl Iterator<Item = Edit> {
    let select = runtime.find(FIRST_SELECT).map(|at| {
        let later = format!(
            "regionSetup.push(()=>{});",
            FIRST_SELECT.trim_end_matches(';')
        );
        Edit::at(start + at, FIRST_SELECT, later)
    });
    let loaded = "Object.assign($texts,regionState.texts);";
    let end = start + runtime.len();
    let texts = files(plan).then(|| Edit::at(end, "", loaded.into()));
    select.into_iter().chain(texts)
}

#[cfg(test)]
#[path = "texts_tests.rs"]
mod tests;
