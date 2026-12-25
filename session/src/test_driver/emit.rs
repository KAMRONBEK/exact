//! Events that a test sends as a mounted native view.
use super::*;
use contract::resolved_use::UseViews;
use exact_engine_api::ViewEvent;
use exact_js_value::{from_json_text, Shape};
use exact_kernel_style::PropId;
use exact_plan::{BindingKind, HandlersRow};
use std::collections::BTreeSet;

/// Refuse an event or payload that no view with this test ID could send to the app. A view with
/// a computed test ID could be the target, so any of them can admit the event.
pub(super) fn admit(
    plan: &Plan,
    target: &str,
    event: &str,
    payload: Option<&str>,
) -> Result<(), String> {
    let views = UseViews::new(plan);
    let mut heard = BTreeSet::new();
    let mut found = false;
    let mut mismatch = None;
    for node in views.nodes() {
        let native = |b: exact_plan::BindingsRow| {
            b.kind == BindingKind::Prop && b.id == PropId::NativeViewModuleName as u16
        };
        let Some(id) = node.id_binding().filter(|_| node.bindings().any(native)) else {
            continue;
        };
        if let Some(id) = node.literal_value(id.expr) {
            if id.as_str() != Some(target) {
                continue;
            }
        }
        found = true;
        for handler in plan.node(node.node).handlers.iter() {
            let handler = plan.handler(handler);
            let Some(name) = plan.view_event_name(handler) else {
                continue;
            };
            heard.insert(format!("`{name}`"));
            if name == event {
                match fits(plan, handler, payload) {
                    Ok(()) => return Ok(()),
                    Err(why) => mismatch = Some(why),
                }
            }
        }
    }
    let heard = heard.into_iter().collect::<Vec<_>>().join(", ");
    Err(match mismatch {
        Some(why) => format!("`{event}` on {target:?} {why}"),
        None if !found => format!("no native view in the app has test ID {target:?}"),
        None if heard.is_empty() => {
            format!("the app binds none of the events of {target:?}. Bind `{event}` to an action.")
        }
        None => format!("the app binds no event `{event}` on {target:?}. It binds {heard}."),
    })
}

/// The compiler has held these parameters to the event's declaration.
fn fits(plan: &Plan, handler: &HandlersRow, payload: Option<&str>) -> Result<(), String> {
    let bound = plan.view_event(handler).map_or(0, |(_, args)| args.len);
    let mut params = plan.action(handler.action).params.iter();
    let sent = params.nth(bound as usize);
    match (sent, payload) {
        _ if params.next().is_some() => Err("takes several values, and a test sends one".into()),
        (None, None) => Ok(()),
        (None, Some(_)) => Err("takes no payload. Remove `with`.".into()),
        (Some(_), None) => Err("needs its payload. Add `with` and a JSON value.".into()),
        (Some(id), Some(json)) => {
            let shape = Shape::from_plan(plan, plan.param(id).ty)?;
            from_json_text(json, &shape)
                .map(drop)
                .map_err(|why| format!("cannot take {json}: {why}"))
        }
    }
}

/// The events kept by `defer emit`. None is an event whose mount ended with a reload.
#[derive(Default)]
pub(super) struct Held(BTreeMap<String, Option<ViewEvent>>);

impl Held {
    /// A new session can number its mounts as the last one did.
    pub(super) fn reload(&mut self) {
        self.0.values_mut().for_each(|event| *event = None);
    }

    /// Run one step. `Some` is why the test fails.
    pub(super) fn run(
        &mut self,
        client: &Client,
        step: &Step,
        known_ids: &[String],
    ) -> Result<Option<String>, String> {
        let (sent, refused) = match step {
            Step::Emit {
                target,
                event,
                payload,
                held,
                refused,
                ..
            } => {
                let Some(node) = find(client, target)? else {
                    let hint = missing_hint(target, known_ids);
                    return Ok(Some(format!(
                        "the Contract test found no view {target:?}{hint}"
                    )));
                };
                let op = Op::TestViewMount {
                    node,
                    event: event.clone(),
                };
                let Answer::TestViewMount(mount) = call(client, op)? else {
                    return Err(format!("could not read the mount of {target:?}"));
                };
                let generation = match mount {
                    Ok(generation) => generation,
                    Err(why) => return Ok(Some(why)),
                };
                let sent = ViewEvent {
                    node,
                    generation,
                    event: event.clone(),
                    payload: payload.clone(),
                };
                if let Some(name) = held {
                    let earlier = self.0.insert(name.clone(), Some(sent));
                    return Ok(earlier
                        .map(|_| format!("`{name}` already holds an event. Release it first.")));
                }
                (Some(sent), *refused)
            }
            Step::ReleaseEmit { name, refused, .. } => {
                let Some(sent) = self.0.remove(name) else {
                    return Ok(Some(format!(
                        "`{name}` holds no event. Add `defer emit … as {name}` before this step."
                    )));
                };
                (sent, *refused)
            }
            _ => unreachable!(),
        };
        let verdict = match sent {
            Some(event) => match call(client, Op::Input(Event::View(event)))? {
                Answer::Verdict(verdict) => verdict,
                _ => return Err("the session did not answer the view event".into()),
            },
            None => Verdict::Dropped,
        };
        let why = match verdict {
            Verdict::Accepted if refused => "expected the view event to be refused or dropped, but the app took it".into(),
            Verdict::Accepted => {
                settle(client)?;
                return Ok(None);
            }
            Verdict::Dropped | Verdict::CommitRefused if refused => {
                settle(client)?;
                return Ok(None);
            }
            Verdict::Dropped => "the view event was dropped, because its mount is gone, disabled or inert. Add `expect refusal` if the test expects that.".into(),
            Verdict::CommitRefused => match input::refusal_cause(client)? {
                Some(cause) => format!("the view event was refused ({cause})"),
                None => "the view event was refused".into(),
            },
            other => return Err(format!("could not deliver the view event: {other:?}")),
        };
        Ok(Some(why))
    }
}
