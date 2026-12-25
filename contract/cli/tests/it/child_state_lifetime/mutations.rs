//! The arm that shows a child owns the results of its mutations.
use super::*;

const EDITOR: &str = r#"type Reply = { ok: bool }
api store:
  url "https://example.invalid"
  source save(title: string) -> Reply:
    post "/notes"
    body json

component App:
  state editing = true
  action toggle:
    editing = !editing
  view:
    column:
      button "Edit" press=toggle testId="toggle"
      if editing:
        Editor(dismiss=toggle)

component Editor(dismiss: action):
  state title = ""
  mutation saved as shape Reply then done
    on failed(e):
      title = "retry"
  action done:
    if match saved { case some(v) => v.ok, case none => false }:
      dismiss()
  action save:
    send saved = store.save(title)
  view:
    column:
      input bind=title aria-label="Title"
      button "Save" disabled=pending(saved) press=save testId="save"
      text `${title}|${pending(saved)}|${failed(saved)}|${match saved { case some(v) => v.ok, case none => false }}` testId="status"
"#;

#[test]
fn closing_the_editor_detaches_the_save_until_its_own_reply() {
    let reply = |ok| {
        Outcome::Response(Response {
            status: if ok { 200 } else { 500 },
            headers: vec![],
            body: br#"{"ok":true}"#.to_vec(),
        })
    };
    for a_succeeds in [true, false] {
        let mut r = boot(EDITOR);
        let save = |r: &mut Runner<Items>| {
            press(r, "save").unwrap();
            assert_eq!(text(r, "status"), "|true|false|false");
            let requests = r.take_requests();
            assert_eq!(requests.len(), 1);
            requests[0].ticket
        };
        let a = save(&mut r);
        press(&mut r, "toggle").unwrap();
        assert!(texts(&r, "status").is_empty());
        press(&mut r, "toggle").unwrap();
        assert_eq!(text(&r, "status"), "|false|false|false");
        let b = save(&mut r);
        assert!(r.holds(a) && r.holds(b));
        assert_eq!(r.fulfill(a, reply(a_succeeds)).unwrap(), Some(()));
        assert!(r.holds(b));
        assert_eq!(text(&r, "status"), "|true|false|false");
        assert_eq!(r.fulfill(b, reply(!a_succeeds)).unwrap(), Some(()));
        if a_succeeds {
            assert_eq!(text(&r, "status"), "retry|false|true|false");
            press(&mut r, "toggle").unwrap();
        } else {
            assert!(texts(&r, "status").is_empty());
        }
        press(&mut r, "toggle").unwrap();
        assert_eq!(text(&r, "status"), "|false|false|false");
        assert!(r.take_requests().is_empty());
    }
}

#[test]
fn a_lifted_child_timer_cannot_send_an_arm_owned_mutation() {
    let source = EDITOR.replace(
        "  action save:",
        "  task later mount:\n    after(1, save)\n  action save:",
    );
    let err = contract::compile(&source).expect_err("timer has no editor frame");
    assert_eq!(err.id, "syntax-child-request-state", "{err}");
    assert!(err.message.contains("saved"));
}

fn editor_panel(body: &str, plain_uses: usize) -> String {
    let plain = "      Panel(show=true):\n        text(\"other\")\n".repeat(plain_uses);
    format!(
        r#"type P = {{ n: number }}
component App:
  state editing = true
  state open = true
  action flip:
    open = !open
  view:
    column:
      if editing:
        Panel(show=open):
          Editor()
{plain}
component Panel(show: bool):
  slot
  view:
    column:
      {body}
component Editor:
  mutation saved as shape P[]
  action save:
    send saved = wait()
  view:
    column:
      button("Save", press=save, testId="save")
      text(`${{pending(saved)}}`, testId="pending")
"#
    )
}

#[test]
fn a_mutation_only_fill_follows_the_panels_inner_condition() {
    let mut r = boot(&editor_panel("if show:\n        children", 2));
    press(&mut r, "save").unwrap();
    let a = r.take_requests()[0].ticket;
    assert_eq!(text(&r, "pending"), "true");
    r.act("flip", vec![]).unwrap();
    assert!(texts(&r, "pending").is_empty());
    r.act("flip", vec![]).unwrap();
    assert!(r.holds(a));
    assert_eq!(text(&r, "pending"), "false");
    assert_eq!(r.plan().component_uses.len(), 2, "plain panels stay shared");
}

#[test]
fn a_mutation_only_fill_gets_a_slot_per_yield() {
    let mut r = boot(&editor_panel("children\n      children", 2));
    press(&mut r, "save").unwrap();
    assert_eq!(texts(&r, "pending"), ["true", "false"]);
}

#[test]
fn a_mutation_only_fill_has_one_observer_per_row() {
    // Eight uses allow the type checker to keep a shared panel.
    let rows = editor_panel("for n in [1, 2] key=n:\n        children", 7);
    let mut r = boot(&rows);
    press(&mut r, "save").unwrap();
    assert_eq!(texts(&r, "pending"), ["true", "false"]);
}

const VISITS: &str = include_str!("visit-editor.contract");

fn respond(r: &mut Runner<Items>, ticket: exact_engine_api::Ticket, status: u16, value: &str) {
    let reply = Outcome::Response(Response {
        status,
        headers: vec![],
        body: format!("\"{value}\"").into_bytes(),
    });
    assert_eq!(r.fulfill(ticket, reply).unwrap(), Some(()));
}

#[test]
fn each_editor_visit_owns_its_save() {
    let mut r = boot(VISITS);
    let open = |r: &mut Runner<Items>, id: &str| {
        r.act("open", vec![Value::str(id)]).unwrap();
    };
    open(&mut r, "one");
    press(&mut r, "one").unwrap();
    open(&mut r, "two");
    assert_eq!(text(&r, "status-two"), "false|false||");
    press(&mut r, "two").unwrap();
    let work = r.take_requests();
    assert_eq!(work.len(), 2);
    r.act("close", vec![]).unwrap();
    open(&mut r, "two");
    respond(&mut r, work[1].ticket, 200, "stale");
    assert_eq!(text(&r, "status-two"), "false|false||");
    press(&mut r, "two").unwrap();
    respond(&mut r, work[0].ticket, 200, "first");
    assert_eq!(text(&r, "status-two"), "true|false||");
    let ticket = r.take_requests()[0].ticket;
    respond(&mut r, ticket, 500, "");
    assert_eq!(text(&r, "status-two"), "false|true||retry");
    r.act("close", vec![]).unwrap();
    assert_eq!(text(&r, "status-one"), "false|false|first|one");
}

#[test]
fn closing_a_panel_keeps_queued_writes_and_refreshes() {
    let source = r#"source read() -> string:
  url "https://save.example/list"
source write(id: string) -> string:
  url "https://save.example/{id}"
  method "POST"
component App:
  state visible = true
  action toggle:
    visible = !visible
  view:
    column:
      if visible:
        Editor()
component Editor:
  resource latest = read() as shape string
  mutation saved as shape string queue refreshes latest then done
  state note = ""
  action done:
    note = "done"
  action save:
    send saved = write("first")
    send saved = write("second")
  view:
    column:
      button "Save" testId="save" press=save
      text `${latest}|${pending(saved)}|${note}` testId="status"
"#;
    let mut r = boot(source);
    r.take_requests();
    press(&mut r, "save").unwrap();
    let first = r.take_requests();
    assert_eq!(first.len(), 1);
    r.act("toggle", vec![]).unwrap();
    r.act("toggle", vec![]).unwrap();
    assert_eq!(text(&r, "status"), "|false|");
    assert_eq!(r.take_requests().len(), 1);
    respond(&mut r, first[0].ticket, 200, "old");
    let requests = r.take_requests();
    assert_eq!(requests.len(), 2);
    let read = requests
        .iter()
        .find(|r| r.request.url.ends_with("/list"))
        .unwrap();
    let second = requests
        .iter()
        .find(|r| r.request.url.ends_with("/second"))
        .unwrap();
    respond(&mut r, read.ticket, 200, "fresh");
    respond(&mut r, second.ticket, 200, "old");
    assert_eq!(text(&r, "status"), "fresh|false|");
    assert_eq!(r.take_requests().len(), 1);
}

const ROWS: &str = include_str!("row-editor.contract");

#[test]
fn keyed_editors_do_not_share_saves() {
    for source in [
        ROWS.to_owned(),
        ROWS.replace("Editor(id=id)", "Editor(id=id) key=id"),
    ] {
        let mut r = boot(&source);
        press(&mut r, "one").unwrap();
        assert_eq!(text(&r, "status-two"), "false|false||");
        press(&mut r, "two").unwrap();
        let work = r.take_requests();
        assert_eq!(work.len(), 2);
        respond(&mut r, work[1].ticket, 200, "B");
        assert_eq!(text(&r, "status-one"), "true|false||");
        respond(&mut r, work[0].ticket, 200, "A");
        assert_eq!(text(&r, "status-one"), "false|false|A|one");
        assert_eq!(text(&r, "status-two"), "false|false|B|two");
        press(&mut r, "two").unwrap();
        let old = r.take_requests()[0].ticket;
        r.act("toggle", vec![]).unwrap();
        r.act("toggle", vec![]).unwrap();
        respond(&mut r, old, 500, "");
        assert_eq!(text(&r, "status-two"), "false|false||");
    }
}

#[test]
fn detached_writes_still_use_the_declarations_budget() {
    let mut r = boot(ROWS);
    let mut tickets = Vec::new();
    for _ in 0..64 {
        press(&mut r, "two").unwrap();
        tickets.push(r.take_requests()[0].ticket);
        r.act("toggle", vec![]).unwrap();
        r.act("toggle", vec![]).unwrap();
    }
    assert!(press(&mut r, "one").is_err());
    assert!(r.take_requests().is_empty());
    assert_eq!(text(&r, "status-one"), "false|false||");
    respond(&mut r, tickets[0], 200, "stale");
    press(&mut r, "one").unwrap();
    assert_eq!(r.take_requests().len(), 1);
}

#[test]
fn a_keyed_editor_cannot_silently_drop_a_frame_timer() {
    let source = ROWS
        .replace("      for id in (both ? [\"one\", \"two\"] : [\"one\"]) key=id:\n        Editor(id=id)", "      Editor(id=\"one\") key=both")
        .replace("  state note", "  task bell mount:\n    after(100, done)\n  state note");
    let err = contract::compile(&source).unwrap_err();
    assert_eq!(err.id, "syntax-child-request-place", "{err}");
    assert!(err.message.contains("bell"));
}

const QUEUED: &str = include_str!("queued-editor.contract");

#[test]
fn retired_rows_and_visits_drain_the_queue_and_refresh_live_reads() {
    for (id, close, reopen) in [("row", "toggle", "toggle"), ("visit", "close", "open")] {
        let mut r = boot(QUEUED);
        if id == "visit" {
            r.act("open", vec![]).unwrap();
        }
        for request in r.take_requests() {
            respond(&mut r, request.ticket, 200, "start");
        }
        let status = format!("status-{id}");
        assert_eq!(text(&r, &status), "start|false|");
        press(&mut r, id).unwrap();
        let first = r.take_requests();
        assert_eq!(first.len(), 1);
        assert!(first[0].request.url.ends_with(id));
        r.act(close, vec![]).unwrap();
        assert!(texts(&r, &status).is_empty());
        r.act(reopen, vec![]).unwrap();
        let initial = r.take_requests();
        assert_eq!(initial.len(), 1);
        respond(&mut r, initial[0].ticket, 200, "again");
        assert_eq!(text(&r, &status), "again|false|");
        respond(&mut r, first[0].ticket, 200, "old");
        let batch = r.take_requests();
        assert_eq!(batch.len(), if id == "row" { 3 } else { 2 }, "{batch:?}");
        let read = format!("/list/{id}");
        let refresh = batch
            .iter()
            .find(|q| q.request.url.ends_with(&read))
            .unwrap();
        let second = batch
            .iter()
            .find(|q| q.request.url.ends_with("/second"))
            .unwrap();
        if id == "row" {
            let other = batch
                .iter()
                .find(|q| q.request.url.ends_with("/list/other"))
                .unwrap();
            respond(&mut r, other.ticket, 200, "fresh");
            assert_eq!(text(&r, "status-other"), "fresh|false|");
        }
        respond(&mut r, refresh.ticket, 200, "fresh");
        assert_eq!(text(&r, &status), "fresh|false|");
        respond(&mut r, second.ticket, 200, "old");
        let last = r.take_requests();
        assert_eq!(last.len(), if id == "row" { 2 } else { 1 });
        for request in last {
            respond(&mut r, request.ticket, 200, "final");
        }
        if id == "row" {
            assert_eq!(text(&r, "status-other"), "final|false|");
        }
        assert_eq!(text(&r, &status), "final|false|");
    }
}

#[test]
fn option_arm_owns_its_save() {
    let source = ROWS.replace("string then done", "string queue then done").replace(
        "for id in (both ? [\"one\", \"two\"] : [\"one\"]) key=id:\n        Editor(id=id)",
        "match (both ? some(\"one\") : none):\n        case some(id):\n          Editor(id=id)\n        case none:\n          text \"closed\"",
    );
    let mut r = boot(&source);
    press(&mut r, "one").unwrap();
    let old = r.take_requests()[0].ticket;
    r.act("toggle", vec![]).unwrap();
    assert!(texts(&r, "status-one").is_empty());
    r.act("toggle", vec![]).unwrap();
    press(&mut r, "one").unwrap();
    let current = r.take_requests();
    assert_eq!(current.len(), 1);
    respond(&mut r, old, 200, "old");
    assert_eq!(text(&r, "status-one"), "true|false||");
    respond(&mut r, current[0].ticket, 200, "new");
    assert_eq!(text(&r, "status-one"), "false|false|new|one");
}

#[test]
fn refreshing_a_resource_outside_the_editor_names_the_remedy() {
    let source = QUEUED
        .replace(
            "component App:",
            "component App:\n  resource outside = read(\"all\") as shape string",
        )
        .replace("refreshes latest", "refreshes outside");
    let err = contract::compile(&source).unwrap_err();
    assert_eq!(err.id, "type-refreshes-not-resource");
    assert!(err.message.contains("pass the save action"), "{err}");
}

#[test]
fn a_screen_can_own_its_save_or_inject_the_roots_action() {
    let app = |root: &str, screen: &str| {
        contract::compile(&format!(
            "type Saved = {{ ok: bool }}\nroutes nav:\n  home \"/\" Home\ncomponent App:\n{root}  view:\n    main:\n      outlet\ncomponent Home:\n{screen}  view:\n    button \"Save\" press=save\n"
        ))
    };
    let send = "  mutation saved as shape Saved\n  action save:\n    send saved = write()\n";
    app("", send).unwrap();
    app(
        &format!("{send}  provide:\n    save\n"),
        "  inject:\n    save: action\n",
    )
    .unwrap();
}
