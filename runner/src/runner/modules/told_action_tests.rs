//! A background action a bound implementation raises (`exact-action:`,
//! `wakes.rs`), as Android's notification receiver does: raised only while
//! the plan declares the record the post carried, its handler's work owned
//! as a background action's, and its end told to the implementation as a
//! told wake's (`woke`).
use super::response;
use crate::{Answer, DataError, DataSource, Outcome, Reply, Runner, Store};
use exact_kernel::{Kernel, NodeType};
use exact_plan::{asm::Asm, builder::PlanBuilder, TypeKind, Value};
use serde_json::{json, Value as Json};
use std::sync::{Arc, Mutex};

struct Source;

impl DataSource for Source {
    fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
        unreachable!("the fixture answers nothing")
    }
    fn answer(&mut self, _: &mut Store, _: &str, _: &[Value]) -> Result<Answer, DataError> {
        Ok(Answer::Now(Value::str("x")))
    }
    fn parse(
        &mut self,
        _: &mut Store,
        _: &str,
        _: &[Value],
        _: Outcome,
    ) -> Result<Answer, DataError> {
        unreachable!("answers now")
    }
}

/// `notifications` declaring one background action, Snooze, whose
/// `notificationclick` handler posts a notification (a native statement the
/// action owns until its reply).
fn snoozing() -> Runner<Source> {
    let mut b = PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
    let string = b.primitive(TypeKind::String);
    let source = b.source("showNotification", &[], string);
    let declared = json!({"effect": true, "takes": [], "declared": {"actions": [[
        {"action": "snooze", "title": "Snooze", "foreground": false}
    ]]}});
    b.module(
        source,
        ("notifications", "@fixture/notifications"),
        "showNotification",
        true,
        false,
        "never",
        "",
        &declared.to_string(),
    );
    let name = b.str("showNotification");
    let mut body = Asm::new();
    body.command(name, 0);
    let body = b.code(body);
    let clicked = b.action("clicked", &[], &[], body);
    b.module_event(
        ("notifications", "@fixture/notifications"),
        "notificationclick",
        clicked,
        "activation",
        16,
        0,
    );
    b.node(NodeType::View as u8, None, None, 0, &[], &[], None);
    let plan = b.finish().unwrap();
    let r = Runner::boot_stored(
        plan,
        Source,
        Kernel::with_monospace(),
        vec![],
        Default::default(),
        "/",
    )
    .unwrap();
    r
}

/// What the implementation hears: each `woke` body, and the statements'
/// replies, held until the test sends them.
#[derive(Clone, Default)]
struct Heard {
    woke: Arc<Mutex<Vec<Json>>>,
    posts: Arc<Mutex<Vec<Reply>>>,
}

impl Heard {
    fn install(&self, r: &mut Runner<Source>) {
        let heard = self.clone();
        r.native_slot()
            .host(Some(Arc::new(move |body: Vec<u8>, reply: Reply| {
                let body: Json = serde_json::from_slice(&body).unwrap();
                if body.get("woke").is_some() {
                    heard.woke.lock().unwrap().push(body);
                    reply.send(response(&json!({})));
                } else if body["send"] == "showNotification" {
                    heard.posts.lock().unwrap().push(reply);
                }
            })));
        r.bind_extensions(&["notifications"], &[]);
    }

    fn woke(&self) -> Vec<(String, String)> {
        let woke = self.woke.lock().unwrap();
        let word = |v: &Json| v.as_str().unwrap_or_default().to_owned();
        woke.iter()
            .map(|b| (word(&b["woke"]), word(&b["outcome"])))
            .collect()
    }
}

fn raise(r: &mut Runner<Source>, id: &str, action: Json) {
    let body = json!({
        "extension": "notifications",
        "event": "notificationclick",
        "args": ["tag", {"tag": "tag", "action": action["action"], "reply": null}],
        "action": action,
        "id": id,
        "cold": true,
    });
    r.announced.push_native(&format!("exact-action:{body}"));
    r.apply_announced();
    assert!(r.step_invocations().1.is_none());
}

fn snooze() -> Json {
    json!({"action": "snooze", "title": "Snooze", "foreground": false})
}

#[test]
fn a_told_action_runs_as_the_persons_act_and_is_told_its_end_once_its_work_ends() {
    let mut r = snoozing();
    let heard = Heard::default();
    heard.install(&mut r);
    raise(&mut r, "a1", snooze());
    assert_eq!(heard.posts.lock().unwrap().len(), 1, "the handler ran");
    assert!(heard.woke().is_empty(), "the post's reply has not arrived");
    let state = r.wake_state().unwrap();
    assert_eq!(state["origin"], "action", "{state}");
    assert_eq!(state["cold"], true, "{state}");
    let post = heard.posts.lock().unwrap().pop().unwrap();
    post.send(response(&json!(null)));
    r.apply_announced();
    assert!(r.step_invocations().1.is_none());
    assert_eq!(heard.woke(), [("a1".into(), "completed".into())]);
    assert!(
        r.take_ended_actions().as_array().unwrap().is_empty(),
        "the implementation, not the host, holds a told action"
    );
    assert_eq!(
        r.ended_actions(),
        json!([{"id": "a1", "outcome": "completed"}])
    );
}

#[test]
fn a_record_the_plan_does_not_declare_raises_nothing_and_is_refused() {
    let mut r = snoozing();
    let heard = Heard::default();
    heard.install(&mut r);
    // A post from before an update that renamed the button, or made it foreground.
    for (id, action) in [
        (
            "renamed",
            json!({"action": "snooze", "title": "Later", "foreground": false}),
        ),
        ("foreground", json!({"action": "snooze", "title": "Snooze"})),
        ("unnamed", json!({"title": "Snooze", "foreground": false})),
    ] {
        raise(&mut r, id, action);
    }
    assert!(heard.posts.lock().unwrap().is_empty(), "no handler ran");
    assert_eq!(
        heard.woke(),
        [
            ("renamed".into(), "refused".into()),
            ("foreground".into(), "refused".into()),
            ("unnamed".into(), "refused".into())
        ]
    );
    assert!(r.wake_state().is_none());
}

#[test]
fn the_platforms_expiry_ends_a_running_or_waiting_told_action() {
    let mut r = snoozing();
    let heard = Heard::default();
    heard.install(&mut r);
    raise(&mut r, "running", snooze());
    raise(&mut r, "waiting", snooze());
    assert_eq!(
        heard.posts.lock().unwrap().len(),
        1,
        "one action runs at a time"
    );
    let expire = |r: &mut Runner<Source>, id: &str| {
        let body = json!({"extension": "notifications", "id": id});
        r.announced
            .push_native(&format!("exact-wake-expired:{body}"));
        r.apply_announced();
        assert!(r.step_invocations().1.is_none());
    };
    expire(&mut r, "waiting");
    assert_eq!(heard.woke(), [("waiting".into(), "expired".into())]);
    expire(&mut r, "running");
    // The expired post's late reply ends nothing twice.
    heard
        .posts
        .lock()
        .unwrap()
        .pop()
        .unwrap()
        .send(response(&json!(null)));
    r.apply_announced();
    assert!(r.step_invocations().1.is_none());
    assert_eq!(
        heard.woke(),
        [
            ("waiting".into(), "expired".into()),
            ("running".into(), "expired".into())
        ]
    );
    assert_eq!(
        r.ended_actions(),
        json!([{"id": "waiting", "outcome": "expired"}, {"id": "running", "outcome": "expired"}])
    );
    assert_eq!(
        heard.posts.lock().unwrap().len(),
        0,
        "the waiting action never ran"
    );
}

#[test]
fn a_told_action_the_substitute_answers_is_not_raised() {
    let mut r = snoozing();
    raise(&mut r, "unbound", snooze());
    assert!(r.wake_state().is_none());
    let logs = crate::agent::logs(&r, 0).to_string();
    assert!(
        logs.contains("a background action raised, but the substitute answers"),
        "{logs}"
    );
}
