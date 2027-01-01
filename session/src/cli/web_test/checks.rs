//! What a check of `exact test` reads from the presented page. The page supplies readings, and
//! the hostless driver's rules judge them.
use super::{Browser, Problem, Requests};
use crate::api::{TestComparison, TestFailure};
use crate::state::CALL;
use crate::test_driver::{expect, layout::Layouts};
use crate::test_faults::{refused, source_named, Hit, Table};
use crate::test_value::{self, Committed};
use contract_syntax::Step;
use exact_plan::{Plan, StrId, TypeKind, TypesId, Value};
use serde::de::DeserializeOwned;
use serde_json::{json, Value as Json};
use std::collections::BTreeMap;
use Problem::{Failed, Incomplete};

pub(super) fn check(
    browser: &mut dyn Browser,
    requests: &mut Requests,
    layouts: &mut Layouts<Problem>,
    step: &Step,
) -> Result<(), Problem> {
    let found = match step {
        Step::ExpectState { .. } | Step::ExpectSent { .. } => return committed(browser, step),
        Step::ExpectRefusal { target, .. } => {
            observe(browser, requests)?;
            requests.watch.refusal(target)
        }
        Step::ExpectNoFailures { .. } => {
            observe(browser, requests)?;
            let mut found = Vec::new();
            requests.watch.report(|why| found.push(why));
            (!found.is_empty()).then(|| found.join("\n"))
        }
        Step::RememberLayout { .. } | Step::ExpectLayout { .. } => {
            layouts.run(step, |measures| read(browser, json!({"layout": measures})))?
        }
        Step::ExpectName { target, .. } => {
            expect::name(step, read(browser, json!({ "name": target }))?)
        }
        Step::ExpectFocused { target, .. } => {
            expect::focused(target, read(browser, json!({ "focused": target }))?)
        }
        Step::ExpectDisabled { target, .. } => {
            expect::disabled(step, read(browser, json!({ "disabled": target }))?)
        }
        _ => unreachable!("preflight admits no other check"),
    };
    found.map_or(Ok(()), |why| Err(Failed(why)))
}

fn read<T: DeserializeOwned>(browser: &mut dyn Browser, question: Json) -> Result<T, Problem> {
    let failed = |why| Problem::browser("check", why);
    let mut found = browser.ask(&json!({ "check": question })).map_err(failed)?;
    if let Some(why) = found["unavailable"].as_str() {
        return Err(Incomplete(why.into()));
    }
    serde_json::from_value(found["found"].take()).map_err(|why| failed(why.to_string()))
}

/// Take the failures and the refused turns since the last such check.
pub(super) fn observe(browser: &mut dyn Browser, requests: &mut Requests) -> Result<(), Problem> {
    let (mut failures, refusals): (Vec<TestFailure>, Vec<String>) =
        read(browser, json!("failures"))?;
    failures.retain(|f| f.send || !requests.streams.broke(&f.target, &f.message));
    let mut table = requests.faults.lock();
    let Table { hits, settled, .. } = &mut *table;
    let hits = &hits[requests.watch.first_hit..];
    // The app has no record of which function made a request, so the last reply to any function
    // explains the error of a call without a reply of its own.
    let bare = |hit: &&Hit| hit.work.method != CALL && hit.work.target.is_empty();
    let explained = (hits.iter().rev().find(bare)).is_some_and(|hit| refused(&hit.reply));
    for TestFailure { ticket, .. } in &failures {
        if (hits.iter()).all(|hit| hit.work.capability.ticket != *ticket) {
            settled.insert(*ticket, explained);
        }
    }
    drop(table);
    requests.watch.failed(failures, &requests.faults);
    for why in refusals {
        requests.watch.turn(why);
    }
    Ok(())
}

/// The values that one check needs from the page.
struct Page<'a> {
    plan: &'a Plan,
    roots: BTreeMap<String, Value>,
    sent: (u64, Vec<Value>),
}

impl Committed for Page<'_> {
    fn plan(&self) -> &Plan {
        self.plan
    }

    fn root(&self, name: &str) -> Option<&Value> {
        self.roots.get(name)
    }

    fn sent(&self, _: StrId) -> (u64, &[Value]) {
        (self.sent.0, &self.sent.1)
    }
}

fn committed(browser: &mut dyn Browser, step: &Step) -> Result<(), Problem> {
    let (label, path, comparison) = test_value::assertion(step).map_err(Failed)?;
    let root = |path: &str| path.split('.').next().unwrap_or_default().to_owned();
    let sent = matches!(comparison, TestComparison::Sent(_));
    let (mut names, source) = match sent {
        true => (Vec::new(), Some(root(&path))),
        false => (vec![root(&path)], None),
    };
    let source = match (source, browser.plan()) {
        (Some(name), Ok(plan)) => Some(source_named(plan, &name).to_owned()),
        (source, _) => source,
    };
    if let TestComparison::SameAs(other) | TestComparison::DifferentFrom(other) = &comparison {
        names.push(root(other));
    }
    let question = json!({"committed":{"names":names,"source":source}});
    let (texts, sent): (Vec<Option<String>>, Option<(u64, Vec<String>)>) = read(browser, question)?;
    let plan = browser.plan().map_err(Incomplete)?;
    let unread = |name: &str| Incomplete(format!("the page does not keep `{name}`"));
    let mut page = Page {
        plan,
        roots: BTreeMap::new(),
        sent: (0, Vec::new()),
    };
    for (name, text) in names.into_iter().zip(texts) {
        // The comparison names a root that the app does not declare.
        if let Some(ty) = test_value::root_type(plan, &name) {
            let value = text.and_then(|text| decode(plan, ty, &text));
            let value = value.ok_or_else(|| unread(&name))?;
            page.roots.insert(name, value);
        }
    }
    let source = source.and_then(|name| {
        let row = plan.sources.iter().find(|s| plan.str(s.name) == name)?;
        Some((name, row))
    });
    if let Some((name, row)) = source {
        if plan.module_named(&name).is_some_and(|m| m.live && !m.send) {
            return Err(Incomplete(format!(
                "the page cannot count the subscriptions to the module stream `{name}`"
            )));
        }
        // The page keeps no count for a source that no action sends to.
        let (count, args) = sent.unwrap_or_default();
        let args = (row.params.iter().zip(&args))
            .map(|(id, text)| decode(plan, plan.source_params[id.0 as usize].ty, text))
            .collect::<Option<_>>();
        page.sent = (count, args.ok_or_else(|| unread(&name))?);
    }
    test_value::compare(&page, &path, &comparison).map_err(|why| Failed(format!("{label}: {why}")))
}

/// The page writes a record as an object where it names the fields, and as an array elsewhere.
fn decode(plan: &Plan, ty: TypesId, text: &str) -> Option<Value> {
    fn positional(plan: &Plan, ty: TypesId, value: Json) -> Option<Json> {
        let row = plan.type_(ty);
        Some(match (row.kind, value) {
            (TypeKind::Record, Json::Object(mut fields)) => (row.fields.iter())
                .map(|id| {
                    let field = plan.field(id);
                    let value = fields.remove(plan.str(field.name)).unwrap_or_default();
                    positional(plan, field.ty, value)
                })
                .collect::<Option<_>>()?,
            (TypeKind::Record, Json::Array(items)) => (row.fields.iter().zip(items))
                .map(|(id, item)| positional(plan, plan.field(id).ty, item))
                .collect::<Option<_>>()?,
            (TypeKind::List, Json::Array(items)) => (items.into_iter())
                .map(|item| positional(plan, row.elem?, item))
                .collect::<Option<_>>()?,
            (TypeKind::Option, value) if !value.is_null() => positional(plan, row.elem?, value)?,
            (_, value) => value,
        })
    }
    let value = positional(plan, ty, serde_json::from_str(text).ok()?)?;
    exact_plan_observe::decode_observed(plan, ty, &value.to_string(), |_| {})
}
