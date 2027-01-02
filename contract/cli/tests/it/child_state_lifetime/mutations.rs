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
    assert!(err.message.contains("Move `saved`"), "{err}");
}

/// The task keeps the state of the editor at the root, where a resource can read it. The mutation
/// stays with the arm.
#[test]
fn a_resource_beside_a_task_reads_the_state_but_not_the_mutation() {
    let source = EDITOR
        .replace("component App:", "  source look(on: bool) -> Reply:\n    get \"/look\"\n\ncomponent App:")
        .replace(
            "  action done:",
            "  resource seen = store.look(title == \"\") as shape Reply\n  state ticks = 0\n  action tick:\n    ticks = ticks + 1\n  task clock mount:\n    every(1000, tick)\n  action done:",
        )
        .replace("text `${title}|", "text `${seen.ok}${title}|");
    contract::compile(&source).unwrap();
    let err = contract::compile(&source.replace("title == \"\"", "pending(saved)")).unwrap_err();
    assert_eq!(err.id, "syntax-child-request-state", "{err}");
    assert!(err.message.contains("reads `saved`"), "{err}");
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
const STACK: &str = include_str!("stack-editor.contract");
const TABS: &str = include_str!("tab-editor.contract");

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
    for source in [VISITS, STACK, TABS] {
        visit_saves(source);
    }
}

fn visit_saves(source: &str) {
    let mut r = boot(source);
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
fn a_hidden_tab_panel_receives_its_own_save() {
    let mut r = boot(TABS);
    let show = |r: &mut Runner<Items>, tab: &str| {
        r.act("show", vec![Value::str(tab)]).unwrap();
    };
    show(&mut r, "draft");
    press(&mut r, "draft").unwrap();
    assert_eq!(text(&r, "status-draft"), "true|false||");
    show(&mut r, "home");
    r.act("open", vec![Value::str("one")]).unwrap();
    assert_eq!(text(&r, "status-one"), "false|false||");
    let ticket = r.take_requests()[0].ticket;
    respond(&mut r, ticket, 200, "kept");
    assert_eq!(text(&r, "status-one"), "false|false||");
    show(&mut r, "draft");
    assert_eq!(text(&r, "status-draft"), "false|false|kept|draft");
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
fn a_keyed_editor_keeps_its_timer_and_detaches_its_save() {
    let source = ROWS
        .replace("      for id in (both ? [\"one\", \"two\"] : [\"one\"]) key=id:\n        Editor(id=id)", "      Editor(id=\"one\") key=both")
        .replace("component App:", "source load(id: string) -> string:\n  url \"https://notes.example/{id}\"\ncomponent App:")
        .replace("  state note", "  resource preview = load(id)\n  task bell mount:\n    after(100, done)\n  state note");
    let mut r = boot(&source);
    let preview = r.take_requests()[0].ticket;
    press(&mut r, "one").unwrap();
    let save = r.take_requests()[0].ticket;
    r.advance(50.).unwrap();
    r.act("toggle", vec![]).unwrap();
    assert!(!r.holds(preview));
    assert_eq!(r.take_requests().len(), 1);
    assert!(r.holds(save));
    respond(&mut r, save, 500, "");
    r.advance(100.).unwrap();
    assert_eq!(text(&r, "status-one"), "false|false||");
    r.advance(150.).unwrap();
    assert_eq!(text(&r, "status-one"), "false|false||one");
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

fn collecting(source: &str) -> String {
    source
        .replace(
            "component App:",
            r#"component App:
  collect:
    saving: bool = any
  state blocked = false
  action before:
    blocked = saving
    if saving:
      preventDefault()"#,
        )
        .replace("    main", "    main beforeunload=before")
        .replace(
            "  state note",
            "  report:\n    saving = pending(saved)\n  state note",
        )
}

fn blocked(r: &mut Runner<Items>) -> bool {
    let event = exact_plan::EventKind::Beforeunload;
    let target = *r
        .handlers()
        .iter()
        .find(|(_, events)| events.contains(&event))
        .unwrap()
        .0;
    r.dispatch(target, Event::Custom(event, vec![])).unwrap();
    r.slot("blocked") == Some(&Value::Bool(true))
}

#[test]
fn mounted_reports() {
    let source = collecting(VISITS)
        .replace(
            "saving = pending(saved)",
            "saving = id == \"same\" && pending(saved)",
        )
        .replace(
            "component App:",
            r#"  cover "/cover" modal Cover
component App:
  action middle:
    nav = push(nav, path("home"))
  action cover:
    nav = push(nav, path("cover"))"#,
        );
    let source = source + "component Cover:\n  view:\n    text \"Cover\"\n";
    let mut r = boot(&source);
    assert!(!blocked(&mut r));
    let save = |r: &mut Runner<Items>| {
        r.act("open", vec![Value::str("same")]).unwrap();
        let key = *r.kernel().find_by_test_id("same").last().unwrap();
        let view = r.kernel().node_by_key(key).unwrap().id;
        r.dispatch(view, Event::Press).unwrap();
        r.take_requests()[0].ticket
    };
    let first = save(&mut r);
    r.act("middle", vec![]).unwrap();
    assert!(blocked(&mut r));
    let second = save(&mut r);
    respond(&mut r, first, 200, "one");
    assert!(blocked(&mut r));
    r.act("cover", vec![]).unwrap();
    assert!(blocked(&mut r));
    assert!(!blocked(&mut boot(&source)));
    r.act("close", vec![]).unwrap();
    r.act("close", vec![]).unwrap();
    assert!(!blocked(&mut r));
    let third = save(&mut r);
    respond(&mut r, second, 200, "old");
    assert!(blocked(&mut r));
    r.act("close", vec![]).unwrap();
    let fourth = save(&mut r);
    respond(&mut r, third, 500, "");
    assert!(blocked(&mut r));
    respond(&mut r, fourth, 200, "done");
    assert!(!blocked(&mut r));
}

#[test]
fn mounted_reports_include_an_unselected_tab() {
    let mut r = boot(&collecting(TABS));
    r.act("open", vec![Value::str("one")]).unwrap();
    press(&mut r, "one").unwrap();
    let ticket = r.take_requests()[0].ticket;
    r.act("show", vec![Value::str("draft")]).unwrap();
    assert!(blocked(&mut r));
    respond(&mut r, ticket, 200, "done");
    assert!(!blocked(&mut r));
}

const PANELS: &str = r#"component App:
  collect:
    saving: bool = any
  state blocked = false
  state open = true
  action before:
    blocked = saving
  action report:
    open = !open
  view:
    column beforeunload=before:
      Editor(report=false)
      if open:
        Editor(report=true)
component Editor(report: bool):
  state dirty = true
  report:
    saving = dirty && report
  view:
    text "Editor"
"#;

#[test]
fn mounted_reports_follow_conditions_and_props() {
    let mut r = boot(PANELS);
    assert!(blocked(&mut r));
    r.act("report", vec![]).unwrap();
    assert!(!blocked(&mut r));
    r.act("report", vec![]).unwrap();
    assert!(blocked(&mut r));
}

#[test]
fn mounted_reports_refuse_missing_collectors_types_and_cycles() {
    for (from, to) in [
        ("saving: bool", "saving: string"),
        ("saving: bool", "other: bool"),
        ("dirty && report", "42"),
        ("dirty && report", "saving"),
        ("if open:", "if saving:"),
        ("report=true", "report=saving"),
        ("Editor(report=true)", "Editor(report=true) key=saving"),
        ("  state open = true", "  derive open = saving"),
    ] {
        assert!(
            contract::compile(&PANELS.replace(from, to)).is_err(),
            "{to}"
        );
    }
    let rows = PANELS.replace("if open:", "for item in [1,2] key=item:");
    let error = contract::compile(&rows).unwrap_err();
    assert!(
        error.message.contains("saving") && error.message.contains("items.some"),
        "{error}"
    );
}

#[test]
fn mounted_reports_skip_unrelated_writes_and_a_send_that_pops_its_owner() {
    let source = collecting(VISITS)
        .replace(
            "  action open",
            r#"  mutation unrelated as shape string
  action other:
    send unrelated = save("other")
  provide:
    dismiss = close
  action open"#,
        )
        .replace(
            "  state note",
            "  inject:\n    dismiss: action\n  state note",
        )
        .replace(
            "send saved = save(id)",
            "send saved = save(id)\n    dismiss()",
        );
    let mut r = boot(&source);
    r.act("open", vec![Value::str("one")]).unwrap();
    r.act("other", vec![]).unwrap();
    assert_eq!(r.take_requests().len(), 1);
    assert!(!blocked(&mut r));
    press(&mut r, "one").unwrap();
    assert_eq!(r.take_requests().len(), 1);
    assert!(texts(&r, "status-one").is_empty());
    assert!(!blocked(&mut r));
}

#[test]
fn mounted_reports_repeated() {
    for (count, child) in [(8, "Editor(report=true)"), (2, "Card()")] {
        let mut source = PANELS.replace(
            "      Editor(report=false)\n      if open:\n        Editor(report=true)\n",
            &("      Label()\n".repeat(8) + &format!("      {child}\n").repeat(count)),
        );
        source.push_str("component Label:\n  view:\n    text \"Label\"\n");
        if child == "Card()" {
            source.push_str("component Card:\n  view:\n    column:\n      Editor(report=true)\n");
        }
        let mut r = boot(&source);
        // The eight labels still share one body beside the reporting editors.
        assert_eq!(r.plan().component_uses.len(), 8);
        assert_eq!(
            r.plan()
                .actions
                .iter()
                .filter(|a| r.plan().str(a.name).starts_with("@read:"))
                .count(),
            count
        );
        assert!(blocked(&mut r));
    }
}

#[test]
fn mounted_reports_listener_bindings() {
    assert!(blocked(&mut boot(
        &PANELS.replace("=before:", "=before():")
    )));
    let twice = PANELS.replace(
        "      Editor(report=false)",
        "      column beforeunload=before:\n        Editor(report=false)",
    );
    let plan = contract::compile(&twice).unwrap();
    assert_eq!(plan.handlers.len(), 2);
}

#[test]
fn mounted_reports_members() {
    let dir = crate::folder::Folder::new();
    std::fs::write(
        dir.join("before.contract"),
        "members App\n  action before:\n    blocked = saving\n",
    )
    .unwrap();
    let src = PANELS.replace(
        "  action before:\n    blocked = saving",
        "  members \"./before.contract\"",
    );
    let path = dir.join("app.contract");
    std::fs::write(&path, src).unwrap();
    assert!(blocked(&mut boot_plan(
        contract::compile_path(&path).unwrap()
    )));
}

#[test]
fn mounted_reports_only_on_close() {
    let mut r = boot(&PANELS.replace(
        "      Editor(report=false)",
        r#"      button "Try" press=before testId="try""#,
    ));
    press(&mut r, "try").unwrap();
    assert_eq!(r.slot("blocked"), Some(&Value::Bool(false)));
    r.act("before", vec![]).unwrap();
    assert_eq!(r.slot("blocked"), Some(&Value::Bool(false)));
    assert!(blocked(&mut r));
}

#[test]
fn mounted_reports_are_pure_in_fixed_and_conditional_children() {
    let arm = PANELS.replace("      Editor(report=false)\n", "");
    let fixed = arm.replace("      if open:\n  ", "");
    for source in [arm, fixed] {
        let source = source.replace("column before", "column id=\"box\" before");
        for read in [
            "frame(\"box\").width > 0",
            "measure(\"box\").height > 0",
            "langOf(\"box\") == \"fr\"",
            "match scrollMetrics(\"box\") { case some(m) => m.scrollTop > 0, case none => false }",
        ] {
            let error = contract::compile(&source.replace("dirty && report", read)).unwrap_err();
            assert_eq!(error.id, "type-geometry-outside-action", "{error}");
        }
    }
}

#[test]
fn mounted_reports_reject_data_rows_in_panels() {
    for row in [
        "list role=\"tabpanel\" id=\"panel\" virtualized=true height=144 estimated-item-height=48:\n        for item in range(2) key=item:",
        "for item in range(2) key=item:\n        column role=\"tabpanel\" id=`panel-${item}`:",
    ] {
        let source = PANELS.replace("column before", "column navigationKey=\"none\" navigationBack=\"back\" before")
            .replace("if open:\n  ", &format!("{row}\n    "));
        let error = contract::compile(&source).unwrap_err();
        assert!(error.message.contains("items.some"), "{error}");
    }
}

#[test]
fn mounted_reports_keep_tabs_under_a_condition() {
    let source = collecting(TABS).replace("  collect:", "  state shown = true\n  collect:");
    let (head, rest) = source.split_once("      for t in").unwrap();
    let (tabs, tail) = rest.split_once("component Editor").unwrap();
    let source = format!(
        "{head}      if shown:\n        for t in{}component Editor{tail}",
        tabs.replace("\n        ", "\n          ")
    );
    let mut r = boot(&source);
    r.act("open", vec![Value::str("one")]).unwrap();
    press(&mut r, "one").unwrap();
    assert!(blocked(&mut r));
}

#[test]
fn mounted_reports_hide_internal_names() {
    let dir = crate::folder::Folder::new();
    let path = dir.join("app.contract");
    std::fs::write(&path, PANELS).unwrap();
    let symbols = contract::symbols_json(&path, None).unwrap();
    assert!(
        !symbols.contains("@collect:") && !symbols.contains("@report:"),
        "{symbols}"
    );
    for name in ["App", "Editor", "before", "dirty"] {
        let why = contract::why_path_json(&path, name, None).to_string();
        for prefix in ["@collect:", "@report:", "@read:"] {
            assert!(!why.contains(prefix), "{why}");
        }
    }
}

#[test]
fn mounted_reports_name_conflicts() {
    for source in [
        PANELS.replace("state open", "state saving = false\n  state open"),
        PANELS
            .replace("action before:", "action before(saving: bool):")
            .replace("=before:", "=before(true):"),
    ] {
        let error = contract::compile(&source).unwrap_err();
        assert_eq!(error.id, "type-duplicate-name", "{error}");
        assert!(error.message.contains("saving"), "{error}");
    }
}

#[test]
fn mounted_reports_shadow_unimported_data_in_either_file() {
    let dir = crate::folder::Folder::new();
    std::fs::write(dir.join("flag.json"), "false").unwrap();
    std::fs::write(
        dir.join("lib.contract"),
        "data saving: bool from \"./flag.json\"\nfn one() -> number = 1\n",
    )
    .unwrap();
    let path = dir.join("app.contract");
    for member in ["action before:\n    blocked = saving", "state open = true"] {
        std::fs::write(
            dir.join("part.contract"),
            format!("members App\n  {member}\n"),
        )
        .unwrap();
        let src = PANELS
            .replace(member, "members \"./part.contract\"")
            .replace(
                "component App:",
                "use one from \"./lib.contract\"\ncomponent App:\n  state num = one()",
            );
        std::fs::write(&path, src).unwrap();
        assert!(blocked(&mut boot_plan(
            contract::compile_path(&path).unwrap()
        )));
    }
}

#[test]
fn mounted_reports_follow_the_arm_even_when_a_task_keeps_state() {
    let source = PANELS.replace("      Editor(report=false)\n", "").replace(
        "  state dirty",
        "  action ring:\n    dirty = false\n  task bell mount:\n    after(100, ring)\n  state dirty",
    );
    for source in [
        source.clone(),
        source.replace("if open:\n        Editor(report=true)", "match (open ? \"open\" : \"closed\"):\n        case \"open\":\n          Editor(report=true)\n        case _:\n          text \"Closed\""),
    ] {
        let mut r = boot(&source);
        assert!(blocked(&mut r));
        r.act("report", vec![]).unwrap();
        assert!(!blocked(&mut r));
    }
}

const PARENT: &str = include_str!("parent-editor.contract");

#[test]
fn each_screen_save_refreshes_the_injected_list_once() {
    let slot = PARENT
        .replace("component App:", "component App:\n  view:\n    main:\n      Collection():\n        outlet\ncomponent Collection:")
        .replace("  provide:", "  slot:")
        .replace("    main:\n      text", "    column:\n      text")
        .replace("      outlet\ncomponent Editor:", "      children\ncomponent Editor:");
    let dir = crate::folder::Folder::new();
    let app = dir.join("app.contract");
    let provide = "  provide:\n    entries = notes";
    std::fs::write(
        dir.join("notes.contract"),
        format!("members App:\n{provide}\n"),
    )
    .unwrap();
    let split = PARENT.replace(provide, "  members \"./notes.contract\"")
        .replace("      text notes.slice(0, 100).join(\", \") testId=\"list\"\n", "")
        .replace("    button \"Save\"", "    column:\n      text entries.slice(0, 100).join(\", \") testId=\"list\"\n      button \"Save\"");
    std::fs::write(&app, split).unwrap();
    let split = boot_plan(contract::compile_path(&app).unwrap());
    for mut r in [boot(PARENT), boot(&slot), split] {
        for n in 0..=2 {
            let reads = r.take_requests();
            assert_eq!(reads.len(), 1);
            assert!(reads[0].request.url.ends_with("/notes"));
            let value = format!("note {n}");
            let answer = Outcome::Response(Response {
                status: 200,
                headers: vec![],
                body: format!(r#"["{value}"]"#).into_bytes(),
            });
            r.fulfill(reads[0].ticket, answer).unwrap();
            assert_eq!(text(&r, "list"), value);
            assert!(r.take_requests().is_empty());
            if n < 2 {
                press(&mut r, "save").unwrap();
                let writes = r.take_requests();
                assert_eq!(writes.len(), 1);
                assert!(writes[0].request.url.ends_with("/save"));
                respond(&mut r, writes[0].ticket, 200, "ok");
            }
        }
    }
}

#[test]
fn a_refresh_follows_a_forwarded_resource_but_refuses_a_copy_or_two_aliases() {
    let source = PARENT
        .replace(
            "  mutation saved",
            "  view:\n    Save(items=entries)\ncomponent Save(items: string[]):\n  mutation saved",
        )
        .replace("refreshes entries", "refreshes items");
    contract::compile(&source).unwrap();
    let copy = source.replace("entries = notes", "entries = notes.slice(0)");
    let error = contract::compile(&copy).unwrap_err();
    assert_eq!(error.id, "type-refreshes-not-resource");
    assert!(error.message.contains("Pass a resource name"), "{error}");
    let aliases = source
        .replace("items=entries", "items=entries, other=entries")
        .replace("items: string[]", "items: string[], other: string[]")
        .replace("refreshes items", "refreshes items, other");
    assert_eq!(
        contract::compile(&aliases).unwrap_err().id,
        "type-refreshes-duplicate"
    );
}

#[test]
fn a_child_cannot_refresh_other_rows_through_an_input() {
    for binding in [
        "  view:\n    Save(id=id, latest=latest)\ncomponent Save(id: string, latest: string):",
        "  provide:\n    latest = latest\n  view:\n    Save(id=id)\ncomponent Save(id: string):\n  inject:\n    latest: string",
    ] {
        let source = QUEUED.replace("  mutation saved", &format!("{binding}\n  mutation saved"));
        let error = contract::compile(&source).unwrap_err();
        assert_eq!(error.id, "syntax-child-request-place", "{error}");
        assert!(error.message.contains("list resource in the root"), "{error}");
        let (app, rows) = source.split_once("      for id in").unwrap();
        let (_, visits) = rows.split_once("      outlet").unwrap();
        contract::compile(&format!("{app}      outlet{visits}")).unwrap();
    }
}
