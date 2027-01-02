//! A child that its call gives a `key`.
use super::*;

const KEYED_CARD: &str = r#"component App:
  state selected = 1
  state title = "first"
  action edit:
    title = "second"
  action select(n: number):
    selected = n
  view:
    column:
      Card(key=title) key=selected

component Card(key: string):
  state initial = key
  view:
    column:
      text `${initial} ${key}` testId="card"
      Count()

component Count:
  state n = 0
  action add:
    n = n + 1
  view:
    column:
      button "Add" press=add testId="add"
      text n.toString() testId="count"
"#;

#[test]
fn a_component_key_owns_the_child_and_its_descendants() {
    for key in ["selected", "selected.toString()", "selected == 1"] {
        let src = KEYED_CARD.replace("key=selected", &format!("key={key}"));
        let plan = contract::compile(&src).unwrap();
        assert_eq!(plan.component_def_frames.len(), 2);
        assert!(plan.timers.is_empty());
        let mut host = exact_core_link::dynamic(exact_core_plan::StyleColumn::Web);
        host.property_mask &= !exact_core_plan::TIMERS;
        assert!(host.admit(&plan).unwrap().missing.is_empty());
        let mut r = boot_plan(plan);
        press(&mut r, "add").unwrap();
        r.act("edit", vec![]).unwrap();
        assert_eq!(text(&r, "card"), "first second");
        assert_eq!(text(&r, "count"), "1");
        for next in [2., 1.] {
            r.act("select", vec![Value::Number(next)]).unwrap();
            assert_eq!(text(&r, "card"), "second second");
            assert_eq!(text(&r, "count"), "0");
            press(&mut r, "add").unwrap();
        }
    }
}

#[test]
fn an_unused_keyed_call_keeps_the_only_live_call_inline() {
    let plain = KEYED_CARD.replace(" key=selected", "");
    let unused = format!("{plain}\ncomponent Unused:\n  view:\n    Card(key=\"unused\") key=1\n");
    let plan = contract::compile(&unused).unwrap();
    assert!(plan.component_defs.is_empty());
    assert!(plan.encode() == contract::compile(&plain).unwrap().encode());
}

#[test]
fn a_component_key_checks_the_same_values_as_a_row_key() {
    let bad = KEYED_CARD.replace("key=selected", "key=[selected]");
    assert_eq!(contract::compile(&bad).unwrap_err().id, "type-each-key");
    let mut r = boot(&KEYED_CARD.replace("key=selected", "key=1 / selected"));
    press(&mut r, "add").unwrap();
    let err = r.act("select", vec![Value::Number(0.)]).unwrap_err();
    assert!(err.contains("NonFiniteKey"), "{err}");
    assert_eq!(text(&r, "count"), "1");
}

#[test]
fn a_component_key_needs_a_frame_and_preserves_a_key_prop() {
    let formatted = contract_syntax::fmt::format_canonical(KEYED_CARD).unwrap();
    assert!(
        formatted.contains("Card(key=title) key=selected"),
        "{formatted}"
    );
    let root = KEYED_CARD.replace("    column:\n      Card(", "    Card(");
    let err = contract::compile(&root).unwrap_err();
    assert_eq!(err.id, "lower-root-region");
    assert!(err.message.contains("key="), "{err}");
    let unsupported = KEYED_CARD.replace("column:\n      text `", "scroll:\n      text `");
    for err in [
        contract::compile_inline(KEYED_CARD).unwrap_err(),
        contract::compile(&unsupported).unwrap_err(),
    ] {
        assert_eq!(err.id, "lower-component-key", "{err}");
        assert!(err.message.contains("key="), "{err}");
        assert!(err.message.contains("parent"), "{err}");
        assert!(err.message.contains("for "), "{err}");
    }
}

#[test]
fn a_refused_keyed_child_names_the_call_key() {
    for (parent, id) in [
        ("column a11y-merge=true", "lower-a11y-merge-dynamic-list"),
        (
            r#"button appearance="auto" press=edit"#,
            "lower-button-style-attr",
        ),
    ] {
        let src = KEYED_CARD.replace(
            "    column:\n      Card",
            &format!("    {parent}:\n      Card"),
        );
        let error = contract::compile(&src).unwrap_err();
        assert_eq!(error.id, id, "{error}");
        assert!(error.message.contains("key="), "{error}");
    }
}

#[test]
fn a_child_with_a_request_starts_again_in_a_keyed_row() {
    let page = r#"type P = { n: number }
component App:
  state selected = 0
  action select(n: number):
    selected = n
  view:
    column:
      if selected != 0:
        Card(id=selected)
component Card(id: number):
  resource rows = wait(id) as shape P[]
  state n = id * 10
  action add:
    n = n + 1
  view:
    column:
      text `${rows.length}` testId="rows"
      text `${n}` press=add testId="draft" role="button"
"#;
    let call = "      if selected != 0:\n        Card(id=selected)\n";
    let row = "      for id in (selected == 0 ? [] : [selected]) key=id:\n        Card(id=id)\n";
    for (source, shown) in [
        (page.to_string(), ["10", "11", "", "30"]),
        (
            page.replace("Card(id=selected)", "Card(id=selected) key=selected"),
            ["10", "20", "", "30"],
        ),
        (page.replace(call, row), ["10", "20", "", "30"]),
    ] {
        let mut r = boot(&source);
        for (id, expected) in [1., 2., 0., 3.].into_iter().zip(shown) {
            r.act("select", vec![Value::Number(id)]).unwrap();
            assert_eq!(texts(&r, "draft").concat(), expected, "{id} in {source}");
            for request in r.take_requests() {
                let reply = Outcome::Response(Response {
                    status: 200,
                    headers: vec![],
                    body: vec![],
                });
                r.fulfill(request.ticket, reply).unwrap();
            }
            if id != 0. {
                assert_eq!(text(&r, "rows"), "3");
                press(&mut r, "draft").unwrap();
            }
        }
    }
}

/// What the element with the test ID `status` shows.
fn status(r: &mut exact_core_engine::CoreEngine) -> String {
    use exact_engine_api::{Answered, Engine, Question};
    let test_id = "status".into();
    let Answered::Node(Some(node)) = r.sync(Question::Find { test_id }).unwrap() else {
        panic!("missing status")
    };
    let Answered::Texts(words) = r.sync(Question::Text { node }).unwrap() else {
        panic!("missing status")
    };
    words.join("")
}

const EDITOR: &str = include_str!("keyed-editor.contract");

#[test]
fn keyed_editor_owns_the_draft_read_and_deadline() {
    use exact_core_engine::CoreEngine;
    use exact_engine_api::{Deadlines, Engine, Reply, Verdict, DEFAULT_VIEWPORT};
    use exact_plan::EventKind;

    let edit = |r: &mut CoreEngine, value: &str| {
        r.dispatch_test_id_event("reply", EventKind::Input, Some(Value::str(value)))
            .unwrap();
    };
    let press = |r: &mut CoreEngine, id: &str| {
        r.dispatch_test_id_event(id, EventKind::Press, None)
            .unwrap()
    };
    let open = |r: &mut CoreEngine, id: &str| {
        press(r, id);
        assert_eq!(status(r), "||-|false");
        let mut requests = r.take_work();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].url.ends_with(&id.to_uppercase()));
        requests.pop().unwrap().capability
    };
    let answer = |status, title| Reply::Response {
        status,
        headers: vec![],
        body: format!(r#"{{"title":"{title}"}}"#).into_bytes(),
    };
    let plan = contract::compile(EDITOR).unwrap();
    let mut r = crate::exact_runner::from_plan_viewport(plan, 1, DEFAULT_VIEWPORT).unwrap();
    r.open("/").unwrap();
    assert!(r.take_work().is_empty());
    let first = open(&mut r, "a");
    edit(&mut r, "draft");
    assert_eq!(r.clock_to(500.), Verdict::Accepted);
    press(&mut r, "a");
    press(&mut r, "rename");
    assert!(r.take_work().is_empty());
    assert_eq!(status(&mut r), "draft||-|false");
    assert_eq!(r.deadline().unwrap().at_ms, 3000.);
    assert_eq!(r.clock_to(1000.), Verdict::Accepted);
    let b = open(&mut r, "b");
    edit(&mut r, "different");
    assert_eq!(r.clock_to(2000.), Verdict::Accepted);
    let second = open(&mut r, "a");
    edit(&mut r, "fresh");
    assert_eq!(r.deliver(&first, answer(200, "old")), Verdict::Cancelled);
    assert_eq!(status(&mut r), "fresh||-|false");
    assert_eq!(r.deliver(&second, answer(200, "new")), Verdict::Accepted);
    assert_eq!(r.deliver(&b, answer(500, "")), Verdict::Cancelled);
    assert_eq!(r.clock_to(4999.), Verdict::Accepted);
    assert_eq!(status(&mut r), "fresh||new|false");
    assert_eq!(r.clock_to(5000.), Verdict::Accepted);
    assert_eq!(status(&mut r), "fresh|second|new|false");

    let removed = open(&mut r, "b");
    assert_eq!(r.clock_to(6000.), Verdict::Accepted);
    press(&mut r, "close");
    assert!(r.deadline().is_none());
    open(&mut r, "b");
    assert_eq!(r.deliver(&removed, answer(200, "gone")), Verdict::Cancelled);
    assert_eq!(r.clock_to(8000.), Verdict::Accepted);
    assert_eq!(status(&mut r), "||-|false");
    assert_eq!(r.clock_to(9000.), Verdict::Accepted);
    assert_eq!(status(&mut r), "|second|-|false");
}

#[test]
fn keyed_editor_in_a_match_owns_its_extracted_reader() {
    let source = EDITOR
        .replace(
            "component App:",
            "enum Mode = Open | Closed\ncomponent App:",
        )
        .replace(
            "      if selected != \"\":\n        Editor",
            r#"      match (selected == "" ? Mode.Closed : Mode.Open):
        Closed:
          text "Closed"
        Open:
          Editor"#,
        )
        .replace(
            "  resource note = loadNote(id)\n  state reply = \"\"",
            "  state reply = id",
        )
        .replace(
            "      text `",
            r#"      Preview(reply=reply, hint=hint)

component Preview(reply: string, hint: string):
  resource note = loadNote(reply)
  view:
    text `"#,
        );
    let mut r = boot(&source);
    assert!(r.take_requests().is_empty());
    press(&mut r, "a").unwrap();
    let first = r.take_requests()[0].ticket;
    r.advance(500.).unwrap();
    press(&mut r, "rename").unwrap();
    assert!(r.take_requests().is_empty());
    r.advance(3000.).unwrap();
    assert_eq!(text(&r, "status"), "A|second|-|false");
    press(&mut r, "close").unwrap();
    assert!(!r.holds(first));
    press(&mut r, "a").unwrap();
    assert_eq!(r.take_requests().len(), 1);
    assert_eq!(text(&r, "status"), "A||-|false");
}

#[test]
fn keyed_editor_reads_its_own_draft_with_or_without_a_timer() {
    let editor = EDITOR
        .replace("state reply = \"\"", "state reply = id")
        .replace("loadNote(id)", "loadNote(reply)");
    for source in [
        editor.clone(),
        editor.replace("  task later mount:\n    after(3000, reveal)\n", ""),
    ] {
        let mut r = boot(&source);
        let ask = |r: &mut Runner<Items>, value: &str| {
            let requests = r.take_requests();
            assert_eq!(requests.len(), 1);
            assert!(requests[0].request.url.ends_with(value), "{requests:?}");
            requests[0].ticket
        };
        press(&mut r, "a").unwrap();
        let first = ask(&mut r, "/A");
        let key = r.kernel().find_by_test_id("reply")[0];
        let field = r.kernel().node_by_key(key).unwrap().id;
        r.dispatch(field, Event::Input("draft".into())).unwrap();
        let draft = ask(&mut r, "/draft");
        assert!(!r.holds(first));
        press(&mut r, "rename").unwrap();
        assert!(r.holds(draft) && r.take_requests().is_empty());
        press(&mut r, "b").unwrap();
        assert!(!r.holds(draft));
        ask(&mut r, "/B");
        press(&mut r, "a").unwrap();
        ask(&mut r, "/A");
        assert_eq!(text(&r, "status"), "A||-|false");
    }
}

#[test]
fn keyed_request_follows_every_condition_around_the_call() {
    let source = EDITOR
        .replace(
            "  state label",
            "  state wide = true\n  derive shown = selected != \"\"\n  state label",
        )
        .replace(
            "  action rename:",
            "  action widen:\n    wide = !wide\n  action rename:",
        )
        .replace(
            "    column:\n      button \"A\"",
            "    column:\n      button \"Wide\" press=widen testId=\"wide\"\n      button \"A\"",
        )
        .replace(
            "      if selected != \"\":\n        Editor(id=selected, label=label) key=selected",
            "      if wide:\n        if shown:\n          Editor(id=selected, label=label) key=\"one\"",
        )
        .replace("state reply = \"\"", "state reply = label")
        .replace("loadNote(id)", "loadNote(reply)");
    let mut r = boot(&source);
    let ask = |r: &mut Runner<Items>, value: &str| {
        let requests = r.take_requests();
        assert_eq!(requests.len(), 1, "{value}");
        assert!(requests[0].request.url.ends_with(value), "{requests:?}");
        requests[0].ticket
    };
    let edit = |r: &mut Runner<Items>| {
        let key = r.kernel().find_by_test_id("reply")[0];
        let field = r.kernel().node_by_key(key).unwrap().id;
        r.dispatch(field, Event::Input("draft".into())).unwrap();
    };
    press(&mut r, "a").unwrap();
    ask(&mut r, "/first");
    for (hide, show, label) in [
        ("close", "a", "first"),
        ("wide", "wide", "first"),
        ("close", "b", "second"),
        ("wide", "wide", "second"),
    ] {
        edit(&mut r);
        let draft = ask(&mut r, "/draft");
        press(&mut r, hide).unwrap();
        assert!(!r.holds(draft) && r.take_requests().is_empty(), "{hide}");
        if label == "second" {
            press(&mut r, "rename").unwrap();
            assert!(r.take_requests().is_empty(), "{hide}");
        }
        press(&mut r, show).unwrap();
        ask(&mut r, &format!("/{label}"));
        assert!(text(&r, "status").starts_with(&format!("{label}|")));
    }
}

#[test]
fn keyed_request_refusals_name_the_keyed_resource() {
    for (note, message) in [
        (
            "loadNote(more.title)",
            "requests of a call run in the order",
        ),
        (
            "loadNote(note.title)",
            "cannot read its own answer or status",
        ),
        (
            "loadNote(id) when !pending(more)",
            "requests of a call run in the order",
        ),
        (
            "loadNote(id) when own\n  derive own = !pending(note)",
            "cannot read its own answer or status",
        ),
        (
            "loadNote(id) when later\n  derive later = !pending(more)",
            "requests of a call run in the order",
        ),
    ] {
        let source = EDITOR.replace(
            "loadNote(id)\n",
            &format!("{note}\n  resource more = loadNote(id)\n"),
        );
        let error = contract::compile(&source).unwrap_err();
        assert_eq!(error.id, "syntax-child-request-state", "{error}");
        assert!(
            error.message.starts_with("Keyed resource `note`") && error.message.contains(message),
            "{error}"
        );
    }
}

#[test]
fn a_keyed_request_waits_for_the_status_of_an_earlier_one() {
    use exact_engine_api::{Engine, Reply, Verdict, DEFAULT_VIEWPORT};
    use exact_plan::EventKind;
    for gate in ["!pending(note)", "ready\n  derive ready = !pending(note)"] {
        let source = EDITOR.replace(
            "loadNote(id)\n",
            &format!("loadNote(id)\n  resource more = loadNote(\"m\" + id) when {gate}\n"),
        );
        let plan = contract::compile(&source).unwrap();
        let mut r = crate::exact_runner::from_plan_viewport(plan, 1, DEFAULT_VIEWPORT).unwrap();
        r.open("/").unwrap();
        // The second `a` is a new mount and waits again.
        for id in ["a", "b", "a"] {
            r.dispatch_test_id_event(id, EventKind::Press, None)
                .unwrap();
            let note = r.take_work();
            assert_eq!(note.len(), 1, "{gate}");
            assert!(note[0].url.ends_with(&format!("/{}", id.to_uppercase())));
            let reply = Reply::Response {
                status: 200,
                headers: vec![],
                body: br#"{"title":"note"}"#.to_vec(),
            };
            assert_eq!(r.deliver(&note[0].capability, reply), Verdict::Accepted);
            let more = r.take_work();
            assert_eq!(more.len(), 1, "{gate}");
            assert!(more[0].url.ends_with(&format!("/m{}", id.to_uppercase())));
        }
    }
}

#[test]
fn a_keyed_request_asks_with_the_answer_of_an_earlier_one() {
    use exact_engine_api::{Engine, Reply, Verdict, DEFAULT_VIEWPORT};
    use exact_plan::EventKind;

    let feed = include_str!("keyed-feed.contract");
    let replace = |from: &str, to: &str| {
        assert!(feed.contains(from));
        feed.replace(from, to)
    };
    let child = replace("  resource post = feed(user.name) when current(user)\n", "")
        .replace(
            "      text `",
            r#"      Posts(name=user.name, ready=current(user))

component Posts(name: string, ready: bool):
  resource post = feed(name) when ready
  view:
    text `"#,
        )
        .replace("${user.name}", "${name}");
    // A view `let` carries the answer to the child that asks with it.
    let bound = child.replace(
        "      Posts(name=user.name, ready=current(user))",
        "      let who = user.name\n      let known = who != \"\"\n      Posts(name=who, ready=known)",
    );
    assert_ne!(bound, child);
    for source in [
        feed.to_string(),
        replace(
            "feed(user.name) when current(user)",
            "feed(name) when ready\n  derive name = user.name\n  derive ready = current(user)",
        ),
        // The gate reads the answer too, and a status is not needed.
        replace("when current(user)", "when user.name != \"\""),
        replace("-> User:", "-> User?:").replace("user.name", "(user?.name ?? \"\")"),
        child,
        bound,
    ] {
        let plan = contract::compile(&source).unwrap_or_else(|e| panic!("{e}\n{source}"));
        let mut r = crate::exact_runner::from_plan_viewport(plan, 1, DEFAULT_VIEWPORT).unwrap();
        r.open("/").unwrap();
        // Press a button and take the only request that follows.
        let ask = |r: &mut exact_core_engine::CoreEngine, path: &str| {
            let mut work = r.take_work();
            assert_eq!(work.len(), 1, "{path} in {source}");
            assert!(work[0].url.ends_with(path), "{} {path}", work[0].url);
            work.pop().unwrap().capability
        };
        let press = |r: &mut exact_core_engine::CoreEngine, id: &str| {
            r.dispatch_test_id_event(id, EventKind::Press, None)
                .unwrap();
        };
        let reply = |body: &str| Reply::Response {
            status: 200,
            headers: vec![],
            body: body.as_bytes().to_vec(),
        };
        let user = |name: &str| reply(&format!(r#"{{"name":"{name}"}}"#));
        let post = |title: &str| reply(&format!(r#"{{"title":"{title}"}}"#));

        // The key changes while the first read waits.
        press(&mut r, "a");
        let first = ask(&mut r, "/user/a");
        press(&mut r, "b");
        let second = ask(&mut r, "/user/b");
        assert_eq!(r.deliver(&first, user("old")), Verdict::Cancelled);
        assert!(r.take_work().is_empty());

        // The key changes while the second read waits.
        assert_eq!(r.deliver(&second, user("bo")), Verdict::Accepted);
        let waiting = ask(&mut r, "/feed/bo");
        press(&mut r, "a");
        let first = ask(&mut r, "/user/a");
        assert_eq!(r.deliver(&waiting, post("late")), Verdict::Cancelled);
        assert_eq!(status(&mut r), "|-");

        // Both answer. The second asks again only for another answer of the first.
        assert_eq!(r.deliver(&first, user("al")), Verdict::Accepted);
        let second = ask(&mut r, "/feed/al");
        assert_eq!(r.deliver(&second, post("hello")), Verdict::Accepted);
        assert_eq!(status(&mut r), "al|hello");
        press(&mut r, "again");
        let same = ask(&mut r, "/user/a");
        assert_eq!(r.deliver(&same, user("al")), Verdict::Accepted);
        assert!(r.take_work().is_empty());
        press(&mut r, "again");
        let other = ask(&mut r, "/user/a");
        assert_eq!(r.deliver(&other, user("ann")), Verdict::Accepted);
        let third = ask(&mut r, "/feed/ann");
        assert_eq!(r.deliver(&third, post("new")), Verdict::Accepted);
        assert_eq!(status(&mut r), "ann|new");

        // The key changes after both, and closing leaves no request either.
        press(&mut r, "b");
        let first = ask(&mut r, "/user/b");
        assert_eq!(status(&mut r), "|-");
        press(&mut r, "close");
        assert_eq!(r.deliver(&first, user("bo")), Verdict::Cancelled);
        assert!(r.take_work().is_empty());
    }
}

/// A `for` has many rows, so a request cannot select the answer of its own.
#[test]
fn a_row_request_cannot_ask_with_another_answer() {
    let source = include_str!("keyed-feed.contract").replace(
        "      if selected != \"\":\n        Profile(id=selected) key=selected",
        "      for id in [\"a\", \"b\"] key=id:\n        Profile(id=id)",
    );
    let error = contract::compile(&source).unwrap_err();
    assert_eq!(error.id, "syntax-child-request-state");
    assert!(error.message.contains("another row answer"), "{error}");
}

/// Without a `when`, the second read does not wait and asks with the placeholder.
#[test]
fn a_keyed_request_without_a_gate_asks_with_the_placeholder() {
    use exact_engine_api::{Engine, DEFAULT_VIEWPORT};
    use exact_plan::EventKind;

    let source = include_str!("keyed-feed.contract").replace(" when current(user)", "");
    let plan = contract::compile(&source).unwrap();
    let mut r = crate::exact_runner::from_plan_viewport(plan, 1, DEFAULT_VIEWPORT).unwrap();
    r.open("/").unwrap();
    r.dispatch_test_id_event("a", EventKind::Press, None)
        .unwrap();
    let asked: Vec<_> = r.take_work().into_iter().map(|work| work.url).collect();
    assert_eq!(
        asked,
        [
            "https://notes.example/user/a",
            "https://notes.example/feed/"
        ]
    );
}

#[test]
fn a_constant_key_scopes_the_child_timer_to_each_preview() {
    let source = include_str!("preview.contract");
    let unkeyed = source.replace(" key=\"preview\"", "");
    let error = contract::compile(&unkeyed).unwrap_err();
    assert_eq!(error.id, "syntax-child-request-state");
    let call = &error.related[0];
    assert!(unkeyed
        .lines()
        .nth(call.span.line as usize - 1)
        .unwrap()
        .contains("Delay(value=n)"));
    assert!(call.note.contains("key="));

    let mut r = boot(source);
    press(&mut r, "next").unwrap();
    r.advance(500.).unwrap();
    press(&mut r, "next").unwrap();
    r.advance(1000.).unwrap();
    assert_eq!(text(&r, "status"), "Waiting");
    r.advance(1500.).unwrap();
    assert_eq!(text(&r, "status"), "Done");

    press(&mut r, "second").unwrap();
    assert_eq!(text(&r, "status"), "Waiting");
    press(&mut r, "next").unwrap();
    r.advance(2000.).unwrap();
    press(&mut r, "close").unwrap();
    press(&mut r, "second").unwrap();
    r.advance(3500.).unwrap();
    assert_eq!(text(&r, "status"), "Waiting");
    press(&mut r, "next").unwrap();
    r.advance(4500.).unwrap();
    assert_eq!(text(&r, "status"), "Done");
    press(&mut r, "first").unwrap();
    assert_eq!(text(&r, "status"), "Waiting");
}

/// The body of `Card` cannot keep a frame. Its key still resets its state and restarts the
/// task of the call inside it, which has a key of its own.
#[test]
fn an_outer_key_resets_an_expanded_child_around_a_keyed_task() {
    let source = r#"component App:
  state id = 1
  state log = ""
  action next:
    id = id + 1
  action note(s: string):
    log = `${log}${s}`
  view:
    column:
      button "Next" press=next testId="next"
      text log testId="log"
      Card(id=id, note=note) key=id
component Card(id: number, note: action(string)):
  state n = id * 10
  action add:
    n = n + 1
  view:
    scroll max-height=400:
      text `${n}` press=add testId="draft" role="button"
      Timer(id=id, note=note) key="one"
component Timer(id: number, note: action(string)):
  action end:
    note(`t${id}`)
  task later mount:
    after(3000, end)
  view:
    text "timer"
"#;
    let mut r = boot(source);
    press(&mut r, "draft").unwrap();
    assert_eq!(text(&r, "draft"), "11");
    r.advance(1000.).unwrap();
    press(&mut r, "next").unwrap();
    assert_eq!(text(&r, "draft"), "20");
    r.advance(3999.).unwrap();
    assert_eq!(text(&r, "log"), "");
    r.advance(4000.).unwrap();
    assert_eq!(text(&r, "log"), "t2");
}
