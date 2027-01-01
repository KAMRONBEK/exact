use super::*;

const CHAT: &str = r#"source load(id: number, seq: number, other: number) -> string:
  url "https://chat.example/state"
component App:
  state seq = 0
  state id = 0
  state shown = true
  resource view = load(id) with seq, 0 when shown as shape string
  action advance:
    seq = seq + 1
  action change:
    id = id + 1
  action close:
    shown = false
  view:
    column:
      text(view, testId="value")
      text(`${pending(view)}`, testId="pending")
      text(`${failed(view)}`, testId="failed")
      button("Event", press=advance, testId="advance")
      button("Change", press=change, testId="change")
      button("Close", press=close, testId="close")
"#;

#[test]
fn an_equal_request_owes_one_read_only_for_changed_context() {
    let ids = ["value", "pending", "failed"];
    let pages = [false, true].map(|dev| mounted_html(CHAT, MOUNTED_APP, dev));
    let check = |steps: Value, requests, cancelled, value: &str, pending: bool, failed: bool| {
        let result = journey(CHAT, &steps, &ids);
        let last = result["frames"].as_array().unwrap().last().unwrap();
        assert_eq!(
            result["requests"],
            json!(vec!["https://chat.example/state"; requests])
        );
        assert_eq!(result["cancellations"], cancelled);
        assert_eq!(last["value"], value);
        assert_eq!(last["pending"], pending.to_string());
        assert_eq!(last["failed"], failed.to_string());
        for html in &pages {
            let page = json!({"html":html,"steps":steps,"ids":ids});
            assert_eq!(hostless(&page).unwrap(), result);
        }
    };
    let event = json!({"press":"advance"});
    let change = json!({"press":"change"});
    let close = json!({"press":"close"});
    let first = json!({"reply":0,"body":"running"});
    let late = json!({"reply":0,"late":true});
    let end = json!({"reply":1,"body":"done"});
    let error = |i| json!({"reply":i,"status":500});
    check(json!([event, first]), 2, 0, "running", true, false);
    check(json!([event, first, end]), 2, 0, "done", false, false);
    let burst = json!([event, event, event, change, first, end]);
    check(burst, 2, 0, "done", false, false);
    check(json!([event, error(0), end]), 2, 0, "done", false, false);
    check(
        json!([event, first, error(1)]),
        2,
        0,
        "running",
        false,
        true,
    );
    check(json!([change, first]), 1, 0, "running", false, false);
    check(json!([event, close, late]), 1, 1, "", false, false);
}

#[test]
fn a_reply_that_advances_live_seq_asks_again_at_the_same_address() {
    let source = r#"type Event = { seq: number }
source events() -> Event:
  url "https://chat.example/events"
source load(seq: number) -> string:
  url "https://chat.example/state"
component App:
  resource live = events() as shape Event else empty()
  resource view = load() with live.seq as shape string
  view:
    column:
      text(view, testId="value")
      text(`${pending(view)}`, testId="pending")
"#;
    let steps = json!([
        {"reply":0,"body":{"seq":1}},
        {"reply":1,"body":"running"},
        {"reply":2,"body":"done"}
    ]);
    let ids = ["value", "pending"];
    let result = journey(source, &steps, &ids);
    assert_eq!(result["frames"][2]["pending"], "true");
    assert_eq!(result["frames"][3]["value"], "done");
    for development in [false, true] {
        let html = mounted_html(source, MOUNTED_APP, development);
        let page = json!({"html":html,"steps":steps,"ids":ids});
        assert_eq!(hostless(&page).unwrap(), result);
    }
}

#[test]
fn development_logs_only_the_failure_that_settles_a_read() {
    let source = CHAT.replace("failed(view)", "false");
    let html = mounted_html(&source, MOUNTED_APP, true);
    let steps = json!([
        {"press":"advance"},
        {"reply":0,"status":500,"body":""},
        {"reply":1,"status":404,"body":""}
    ]);
    let (page, log) =
        hostless_with_log(&json!({"html":html,"steps":steps,"ids":["pending"]})).unwrap();
    assert_eq!(page["frames"][2]["pending"], "true");
    assert_eq!(page["frames"][3]["pending"], "false");
    assert_eq!(
        log.matches("unhandled resource failure").count(),
        1,
        "{log}"
    );
    assert!(log.contains("404"), "{log}");
}

#[test]
fn a_nonfinite_context_cancels_the_request_and_commits_the_press() {
    let source = CHAT
        .replace("with seq, 0", "with (1 / (1 - seq)), 0")
        .replace("text(view,", "text(seq.toString(),");
    let ids = ["value", "pending", "failed"];
    let steps = json!([{"press":"advance"}, {"reply":0,"late":true}, {"press":"advance"}]);
    let result = journey(&source, &steps, &ids);
    assert_eq!(
        result["frames"][1],
        json!({"value":"1","pending":"false","failed":"true"})
    );
    assert_eq!(result["frames"][2], result["frames"][1]);
    assert_eq!(
        result["frames"][3],
        json!({"value":"2","pending":"true","failed":"false"})
    );
    assert_eq!(result["requests"].as_array().unwrap().len(), 2);
    assert_eq!(result["cancellations"], 1);
    for dev in [false, true] {
        let html = mounted_html(&source, MOUNTED_APP, dev);
        let input = json!({"html":html,"steps":steps,"ids":ids});
        assert_eq!(hostless(&input).unwrap(), result);
    }
}

#[test]
fn a_gate_change_before_release_does_not_owe_a_second_read() {
    let source = CHAT
        .replace(
            "component App:",
            "source fetchOther() -> string:\n  url \"https://chat.example/other\"\ncomponent App:",
        )
        .replace("with seq, 0", "with (pending(other) ? 1 : 0), 0")
        .replace(
            "  action advance:",
            "  resource other = fetchOther() as shape string\n  action advance:",
        );
    let steps = json!([{"reply":0,"status":500}]);
    let ids = ["pending", "failed"];
    let result = journey(&source, &steps, &ids);
    assert_eq!(result["frames"][1]["failed"], "true");
    assert_eq!(result["requests"].as_array().unwrap().len(), 2);
    for dev in [false, true] {
        let html = mounted_html(&source, MOUNTED_APP, dev);
        let page = json!({"html":html,"steps":steps,"ids":ids});
        assert_eq!(hostless(&page).unwrap(), result);
    }
}

#[test]
fn a_nonfinite_number_is_not_current_for_none() {
    let source = r#"source load(id: number?) -> string:
  url "https://chat.example/state"
  method "POST"
  body json
component App:
  state bad = false
  resource answer = load(bad ? some(0 / 0) : none)
  action change:
    bad = !bad
  view:
    column:
      text answer testId="value"
      text `${current(answer)}` testId="current"
      text `${failed(answer)}` testId="failed"
      button "Change" press=change testId="change"
"#;
    let ids = ["value", "current", "failed"];
    let steps = json!([{"reply":0,"body":"old"},{"press":"change"}]);
    let result = journey(source, &steps, &ids);
    assert_eq!(result["frames"][1]["current"], "true");
    assert_eq!(
        result["frames"][2],
        json!({"value":"old","current":"false","failed":"true"})
    );
    let html = mounted_html(source, MOUNTED_APP, false);
    assert_eq!(
        hostless(&json!({"html":html,"steps":steps,"ids":ids})).unwrap(),
        result
    );
}
