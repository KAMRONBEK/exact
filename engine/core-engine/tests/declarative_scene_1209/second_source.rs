//! `else second()` shows the second source's answer until the first source answers, in the
//! root, in a component and on a route's screen.

use super::visit_inputs::{assert_text, post, present, reply};
use super::*;
use exact_engine_api::Reply;

const SOURCES: &str = r#"
source first(id: string) -> string:
  url "https://notes.example/first/{id}"
source second() -> string:
  url "https://notes.example/second"
"#;

const OWNER: &str = r#"
  resource x = first("a") as shape string else second()
  derive status = failed(x) ? "failed" : pending(x) ? "loading" : "ready"
  action again:
    refresh x
  view:
    column:
      text x testId="value"
      text status testId="status"
      text (failure(x)?.message ?? "") testId="why"
      match x:
        Ok(v):
          text v testId="arm"
        Pending:
          text "Pending" testId="arm"
        Failed(e):
          text "Failed" testId="arm"
      button "Again" press=again testId="again"
"#;

fn root() -> String {
    format!("{SOURCES}\ncomponent App:{OWNER}")
}

/// `use_` draws a component that owns the resource, below the root.
fn child(use_: &str) -> String {
    format!(
        r#"{SOURCES}
component App:
  state on = true
  view:
    column:
{use_}

component Child:{OWNER}"#
    )
}

fn every_place() -> [String; 5] {
    [
        root(),
        child("      Child()"),
        child("      if on:\n        Child()"),
        screen(),
        screen().replace(
            "      text status testId=\"status\"\n      text (failure(x)?.message ?? \"\") testId=\"why\"",
            "      Status(answer=x)",
        ) + r#"
component Status(answer: string):
  derive label = failed(answer) ? "failed" : pending(answer) ? "loading" : "ready"
  view:
    column:
      text label testId="status"
      text (failure(answer)?.message ?? "") testId="why"
"#,
    ]
}

fn screen() -> String {
    format!(
        r#"
routes nav:
  home "/" Home
  other "/other" Other
{SOURCES}
component App:
  view:
    main:
      outlet

component Other:
  view:
    text "Other"

component Home:{OWNER}"#
    )
}

fn work(engine: &mut CoreEngine) -> Vec<(String, exact_core_engine::Capability)> {
    let work = engine.take_work().into_iter();
    let mut work: Vec<_> = work
        .map(|w| (w.url.replace("https://notes.example/", ""), w.capability))
        .collect();
    work.sort_by(|a, b| a.0.cmp(&b.0));
    work
}

#[track_caller]
fn asks(engine: &mut CoreEngine, urls: &[&str]) -> Vec<exact_core_engine::Capability> {
    let asked = work(engine);
    let found: Vec<_> = asked.iter().map(|w| w.0.as_str()).collect();
    assert_eq!(found, urls);
    asked.into_iter().map(|w| w.1).collect()
}

fn refused() -> Reply {
    Reply::Response {
        status: 500,
        headers: vec![],
        body: vec![],
    }
}

fn deliver(engine: &mut CoreEngine, to: &exact_core_engine::Capability, answer: Reply) {
    assert_eq!(engine.deliver(to, answer), Verdict::Accepted);
    present(engine);
}

fn assert_shown(engine: &mut CoreEngine, [value, status, arm]: [&str; 3]) {
    assert_text(engine, "value", value);
    assert_text(engine, "status", status);
    assert_text(engine, "arm", arm);
}

/// Both requests of an app that has just opened.
fn opened(source: &str) -> (CoreEngine, [exact_core_engine::Capability; 2]) {
    let mut engine = visit_engine(source);
    engine.open("/").unwrap();
    present(&mut engine);
    let asked = work(&mut engine);
    let [(first, a), (second, b)] = asked.as_slice() else {
        panic!("{asked:?}")
    };
    assert_eq!([first.as_str(), second], ["first/a", "second"]);
    let requests = [a.clone(), b.clone()];
    assert_shown(&mut engine, ["", "loading", "Pending"]);
    (engine, requests)
}

#[test]
fn a_second_source_stands_in_until_the_first_answers() {
    for source in every_place() {
        let (mut engine, [first, second]) = opened(&source);
        deliver(&mut engine, &second, reply("Cached"));
        assert_shown(&mut engine, ["Cached", "loading", "Pending"]);
        deliver(&mut engine, &first, refused());
        assert_shown(&mut engine, ["Cached", "failed", "Failed"]);
        // The message names the source as it is declared.
        assert_text(
            &mut engine,
            "why",
            "first: HTTP 500 from https://notes.example",
        );

        // `refresh x` asks the first source only, and its answer stays while it is asked again.
        for (shown, answer) in [("Cached", "Fresh"), ("Fresh", "Newer")] {
            post(&mut engine, "again", None);
            let asked = work(&mut engine);
            assert_eq!(asked.len(), 1, "{asked:?}");
            assert_eq!(asked[0].0, "first/a");
            assert_text(&mut engine, "value", shown);
            deliver(&mut engine, &asked[0].1, reply(answer));
            assert_shown(&mut engine, [answer, "ready", answer]);
        }

        post(&mut engine, "again", None);
        let asked = work(&mut engine);
        let number = Reply::Response {
            status: 200,
            headers: vec![],
            body: b"7".to_vec(),
        };
        deliver(&mut engine, &asked[0].1, number);
        assert_shown(&mut engine, ["Newer", "failed", "Failed"]);
        assert_text(
            &mut engine,
            "why",
            "first: the answer does not fit its type: expected a string, got a number",
        );
    }
}

#[test]
fn a_late_second_source_does_not_replace_the_first_answer() {
    for source in every_place() {
        let (mut engine, [first, second]) = opened(&source);
        deliver(&mut engine, &first, reply("Fresh"));
        deliver(&mut engine, &second, reply("Cached"));
        assert_shown(&mut engine, ["Fresh", "ready", "Fresh"]);
    }
}

/// Each of two open visits waits for its own first source, and asks only that one again.
#[test]
fn a_request_of_a_screen_waits_for_the_first_source_of_its_visit() {
    let source = format!(
        r#"
routes nav:
  page "/" ?q: string = "a" Page
{SOURCES}
component App:
  view:
    main:
      outlet

component Page:
  props:
    q: string
    visitId: string
  resource x = first(q) as shape string else second()
  resource y = first(`more-${{x}}`) when !pending(x) as shape string
  action again:
    refresh x
  action everywhere:
    refresh all x
  action another:
    nav = push(nav, path("page", q="b"))
  view:
    column:
      text x testId=`x-${{visitId}}`
      text y testId=`y-${{visitId}}`
      button "Again" press=again testId=`again-${{visitId}}`
      button "All" press=everywhere testId=`all-${{visitId}}`
      button "Push" press=another testId=`push-${{visitId}}`
"#
    );
    let mut engine = visit_engine(&source);
    engine.open("/").unwrap();
    present(&mut engine);
    let a = asks(&mut engine, &["first/a", "second"]);
    post(&mut engine, "push-0", None);
    let b = asks(&mut engine, &["first/b", "second"]);

    // The second source's answer shows, and ends no wait.
    deliver(&mut engine, &b[1], reply("Cached"));
    assert_text(&mut engine, "x-1", "Cached");
    asks(&mut engine, &[]);
    deliver(&mut engine, &b[0], reply("B"));
    let more = asks(&mut engine, &["first/more-B"]);
    deliver(&mut engine, &more[0], reply("More"));
    assert_text(&mut engine, "y-1", "More");
    deliver(&mut engine, &a[0], reply("A"));
    asks(&mut engine, &["first/more-A"]);

    post(&mut engine, "again-1", None);
    asks(&mut engine, &["first/b"]);
    post(&mut engine, "all-1", None);
    asks(&mut engine, &["first/a", "first/b"]);
}

/// A screen can also declare an optional answer. Its zero is `none`.
#[test]
fn a_screen_reads_an_optional_answer() {
    let source = screen()
        .replace(
            ") -> string:\n  url \"https://notes.example/first",
            ") -> string?:\n  url \"https://notes.example/first",
        )
        .replace("as shape string else second()", "as shape string?")
        .replace("text x testId", "text (x ?? \"none\") testId")
        .replace("text v testId", "text (v ?? \"none\") testId");
    let mut engine = visit_engine(&source);
    engine.open("/").unwrap();
    present(&mut engine);
    assert_text(&mut engine, "value", "none");
    let asked = work(&mut engine);
    assert_eq!(asked.len(), 1, "{asked:?}");
    deliver(&mut engine, &asked[0].1, reply("Fresh"));
    assert_shown(&mut engine, ["Fresh", "ready", "Fresh"]);
}

/// Each row of a `for` reads its own optional answer, in whatever order they arrive.
#[test]
fn a_row_reads_an_optional_answer() {
    let mut engine = visit_engine(
        r#"
source one(id: string) -> string?:
  url "https://notes.example/{id}"

component App:
  view:
    column:
      for id in ["a", "b"] key=id:
        Row(id=id)

component Row:
  props:
    id: string
  resource x = one(id) as shape string?
  view:
    text (x ?? "none") testId=`value-${id}`
"#,
    );
    engine.open("/").unwrap();
    present(&mut engine);
    let asked = work(&mut engine);
    let [(a, to_a), (b, to_b)] = asked.as_slice() else {
        panic!("{asked:?}")
    };
    assert_eq!([a.as_str(), b], ["a", "b"]);
    assert_text(&mut engine, "value-a", "none");
    deliver(&mut engine, to_b, reply("B"));
    assert_text(&mut engine, "value-a", "none");
    assert_text(&mut engine, "value-b", "B");
    deliver(&mut engine, to_a, reply("A"));
    assert_text(&mut engine, "value-a", "A");
    assert_text(&mut engine, "value-b", "B");
}

#[test]
fn resource_status_follows_the_input_and_row_key() {
    let mut engine = visit_engine(include_str!("resource-status.contract"));
    engine.open("/").unwrap();
    present(&mut engine);
    let asked = work(&mut engine);
    let ids = ["a", "b", "docs", "order"];
    assert_eq!(asked.iter().map(|w| w.0.as_str()).collect::<Vec<_>>(), ids);
    let mut shown = std::array::from_fn(|_| "true|false||false|".to_owned());
    let check = |engine: &mut CoreEngine, shown: &[String; 4]| {
        for (id, status) in ids.into_iter().zip(shown) {
            assert_text(engine, id, status);
        }
    };
    check(&mut engine, &shown);
    post(&mut engine, "idle-c", None);
    assert!(work(&mut engine).is_empty());
    for i in [1, 3, 2, 0] {
        let id = ids[i];
        if i == 3 {
            post(&mut engine, "swap", None);
            check(&mut engine, &shown);
            assert!(work(&mut engine).is_empty());
        }
        deliver(
            &mut engine,
            &asked[i].1,
            Reply::Response {
                status: 500,
                headers: vec![],
                body: format!(r#"{{"reason":"{id}"}}"#).into_bytes(),
            },
        );
        shown[i] = format!("false|true|{id}|false|");
        check(&mut engine, &shown);
    }

    post(&mut engine, "retry", None);
    let retry = work(&mut engine);
    assert_eq!(retry.len(), 1);
    assert_eq!(retry[0].0, "order");
    deliver(&mut engine, &retry[0].1, reply("Ready"));
    shown[3] = "false|false||true|Ready".into();
    check(&mut engine, &shown);

    assert_text(&mut engine, "again-b", "b");
    post(&mut engine, "again-b", None);
    let retry = work(&mut engine);
    assert_eq!(retry.len(), 1);
    assert_eq!(retry[0].0, "b");
    assert_text(&mut engine, "waiting-b", "Waiting");
    deliver(&mut engine, &retry[0].1, reply("Second"));
    shown[1] = "false|false||true|Second".into();
    check(&mut engine, &shown);
    assert_text(&mut engine, "answer-b", "Second");
    assert_text(&mut engine, "again-a", "a");
}

#[test]
fn only_the_failed_row_asks_the_second_source() {
    let mut engine = visit_engine(include_str!(
        "../../../core-difftest/tests/fixtures/row-second-source.contract"
    ));
    engine.open("/").unwrap();
    present(&mut engine);
    let first = asks(&mut engine, &["first/a", "first/b", "first/c"]);
    deliver(&mut engine, &first[0], reply("A"));
    deliver(&mut engine, &first[1], refused());
    let second = asks(&mut engine, &["second/b"]);
    assert_text(&mut engine, "b", "false|true|");
    assert_text(&mut engine, "c", "true|false|");
    post(&mut engine, "replace", None);
    let new = asks(&mut engine, &["first/d"]);
    assert_eq!(engine.deliver(&first[2], refused()), Verdict::Cancelled);
    deliver(&mut engine, &second[0], reply("Cached"));
    assert_text(&mut engine, "b", "false|true|Cached");
    assert_text(&mut engine, "d", "true|false|");
    post(&mut engine, "again-b", None);
    let retry = asks(&mut engine, &["first/b"]);
    assert_text(&mut engine, "b", "true|false|Cached");
    deliver(&mut engine, &retry[0], reply("B"));
    deliver(&mut engine, &new[0], reply("D"));
    for id in ["a", "b", "d"] {
        assert_text(
            &mut engine,
            id,
            &format!("false|false|{}", id.to_uppercase()),
        );
    }
    asks(&mut engine, &[]);
}
