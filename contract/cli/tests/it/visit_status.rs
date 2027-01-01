//! The status of the request that a visit of a route's screen owns (LLP 1212 D2).
use exact_plan::VisitStatus;

const SCREEN: &str = r#"source lookup(term: string) -> string:
  url "https://notes.example/search?q={term}"

routes nav:
  search "/" ?q: string = "" Search

component App:
  view:
    main:
      outlet

component Search:
  props:
    q: string
  resource hits = lookup(q) as shape string
  view:
    column:
      text hits
"#;

fn slots(source: &str) -> Vec<VisitStatus> {
    let plan = contract::compile(source).unwrap_or_else(|e| panic!("{e}\n{source}"));
    plan.visit_status().map(|(.., status)| status).collect()
}

#[test]
fn a_screen_declares_only_the_status_that_it_reads() {
    use VisitStatus::{Current, Failed, Failures, Pending};
    assert_eq!(slots(SCREEN), []);
    for (read, declared) in [
        ("pending(hits) ? \"a\" : \"b\"", &[Pending][..]),
        ("failed(hits) ? \"a\" : \"b\"", &[Failed]),
        ("current(hits) ? \"a\" : \"b\"", &[Current]),
        ("failure(hits)?.code ?? \"\"", &[Failed, Failures]),
    ] {
        let screen = SCREEN.replace("text hits", &format!("text ({read})\n      text ({read})"));
        assert_eq!(slots(&screen), declared, "{read}");
    }
}

#[test]
fn the_status_of_the_rows_of_a_root_resource_covers_all_of_them() {
    let rows = r#"source lookup(term: string) -> string:
  url "https://notes.example/search?q={term}"

component App:
  state terms = ["a", "b"]
  resource hits = lookup(term) for term in terms key=term as shape string
  view:
    column:
      text (pending(hits) ? "a" : "b")
"#;
    assert_eq!(slots(rows), []);
    let keyed = rows.replace("pending(hits)", "pending(hits, \"a\")");
    assert!(contract::compile(&keyed).is_err());
}

#[test]
fn a_screen_cannot_name_another_visit() {
    let screen = SCREEN.replace("text hits", "text (pending(hits, 1) ? \"a\" : \"b\")");
    assert!(contract::compile(&screen).is_err());
}

/// The same screen with a second source for `hits`, whose status is that of the first source.
fn seconded(source: &str) -> String {
    source
        .replace("as shape string\n", "as shape string else standby()\n")
        .replace(
            "routes nav",
            "source standby() -> string:\n  url \"https://notes.example/standby\"\n\nroutes nav",
        )
}

/// [`SCREEN`] with a second request, `next`, that reads the first one.
fn chained(next: &str) -> String {
    SCREEN
        .replace(
            "  view:\n    column:\n      text hits",
            &format!("  {next}\n  view:\n    column:\n      text more"),
        )
        .replace(
            "routes nav",
            "source detail(term: string) -> string:\n  url \"https://notes.example/detail?q={term}\"\n\nroutes nav",
        )
}

#[test]
fn a_request_of_a_screen_reads_the_status_of_an_earlier_one() {
    use VisitStatus::{Current, Failed, Failures, Pending};
    for (next, declared) in [
        ("resource more = detail(hits) when !pending(hits) as shape string", &[Pending][..]),
        ("resource more = detail(failed(hits) ? \"none\" : hits) as shape string", &[Failed]),
        ("resource more = detail(q) as shape string else detail(failed(hits) ? q : hits)", &[Failed]),
        ("resource more = detail(failure(hits)?.code ?? \"\") as shape string", &[Failed, Failures]),
        ("resource more = detail(hits) when current(hits) as shape string", &[Current]),
        ("resource more = detail(hits) when hits is Ok as shape string", &[Pending, Failed]),
        (
            "derive ready = !pending(hits) && !failed(hits)\n  resource more = detail(hits) when ready as shape string",
            &[Pending, Failed],
        ),
    ] {
        assert_eq!(slots(&chained(next)), declared, "{next}");
        assert_eq!(slots(&seconded(&chained(next))), declared, "{next}");
    }
}

#[test]
fn a_request_cannot_wait_for_itself_or_for_a_later_one() {
    for (first, message) in [
        (
            "when !pending(hits)",
            "cannot read its own answer or status",
        ),
        ("when !pending(more)", "declare `more` above `hits`"),
    ] {
        let source = chained("resource more = detail(q) as shape string")
            .replace("lookup(q) as", &format!("lookup(q) {first} as"));
        let refused = contract::compile(&source).unwrap_err().to_string();
        assert!(refused.contains(message), "{refused}");
    }
}

#[test]
fn only_a_screen_asks_for_all_its_visits() {
    let action = |body: &str| {
        SCREEN
            .replace(
                "  view:\n    column:",
                &format!("  action again:\n    {body}\n  view:\n    column:"),
            )
            .replace("text hits", "text hits\n      button \"Again\" press=again")
    };
    for second in [str::to_owned, seconded] {
        assert_eq!(slots(&second(&action("refresh hits"))), [VisitStatus::Asks]);
        assert_eq!(slots(&second(&action("refresh all hits"))), []);
    }
    assert_eq!(
        slots(&action("retry hits")),
        [VisitStatus::Asks, VisitStatus::Failed]
    );
    // A resource may have the name of the word.
    let named = action("refresh all").replace("hits", "all");
    assert_eq!(slots(&named), [VisitStatus::Asks]);

    let root = r#"source lookup(term: string) -> string:
  url "https://notes.example/search?q={term}"

component App:
  resource hits = lookup("a") as shape string
  action again:
    refresh all hits
  view:
    button hits press=again
"#;
    let refused = contract::compile(root).unwrap_err().to_string();
    assert!(refused.contains("Write `refresh hits`"), "{refused}");
    // What is no resource gets the message of `refresh`, as `refresh` of it does not work either.
    for name in ["word", "missing"] {
        let app = root
            .replace("  resource", "  state word = \"\"\n  resource")
            .replace("refresh all hits", &format!("refresh all {name}"));
        let refused = contract::compile(&app).unwrap_err();
        assert_eq!(refused.id, "type-refresh-not-resource", "{refused}");
    }
}

#[test]
fn a_forwarded_read_keeps_only_the_requested_visit_status() {
    let screen = SCREEN.replace("text hits", "Forward(answer=hits):\n        Status()");
    let source = format!(
        r#"{screen}
component Forward(answer: string):
  slot:
    latest = answer
  view:
    children

component Status:
  inject:
    latest: string
  view:
    text (current(latest) ? latest : "Waiting")
"#
    );
    for app in [&source, &seconded(&source)] {
        assert_eq!(slots(app), [VisitStatus::Current]);
        assert!(slots(&app.replace("current(latest)", "true")).is_empty());
    }
}

#[test]
fn status_requires_a_resource_at_the_call_site() {
    let source = r#"component App:
  state draft = "a"
  view:
    Status(value=draft)

component Status(value: string):
  view:
    text (pending(value) ? "Waiting" : value)
"#;
    let shadow = SCREEN.replace(
        "text hits",
        "for hits in [q] key=hits:\n        Status(value=hits)",
    );
    let shadow = format!("{shadow}\ncomponent Status(value: string):\n  view:\n    text (failed(value) ? \"Error\" : value)");
    for (app, name, id) in [
        (source, "draft", "type-pending-argument"),
        (shadow.as_str(), "hits", "type-failed-argument"),
    ] {
        let err = contract::compile(app).unwrap_err();
        assert_eq!(err.id, id, "{err}");
        for part in ["`Status`", &format!("`{name}`"), "Pass a resource name"] {
            assert!(err.message.contains(part), "{err}");
        }
    }

    let missing = source.replace("Status(value=draft)", "Status()").replace(
        "Status(value: string):",
        "Status:\n  inject:\n    value: string",
    );
    let err = contract::compile(&missing).unwrap_err();
    assert_eq!(err.id, "syntax-missing-provide", "{err}");
}

#[test]
fn a_parent_page_that_reads_an_injected_status_still_provides() {
    let app = |read: &str| {
        format!(
            r#"source lookup(term: string) -> string:
  url "https://notes.example/search?q={{term}}"

routes nav:
  home "/" Home
  edit "/edit" Editor:
    meaning "/edit/meaning" Meaning

component App:
  resource note = lookup("a") as shape string
  provide:
    latest = note
  view:
    main:
      outlet

component Home:
  view:
    text "Home"

component Editor:
  inject:
    latest: string
  state draft = "a"
  provide:
    draft
  view:
    text {read}

component Meaning:
  inject:
    draft: string
  view:
    text draft
"#
        )
    };
    for read in [
        "latest",
        "`${pending(latest)}`",
        "(failure(latest)?.code ?? \"\")",
    ] {
        contract::compile(&app(read)).unwrap_or_else(|e| panic!("{read}: {e}"));
    }
}

#[test]
fn tools_show_a_status_read_as_a_read_of_the_input() {
    let source = r#"component App:
  view:
    text "a"

component Status(value: string):
  inject:
    latest: string
  view:
    text `${pending(value)}|${failed(latest)}`
"#;
    let file = contract_syntax::parse(source).unwrap();
    let why = |query| contract::why_json(&file, query)["matches"][0].clone();
    assert_eq!(why("Status")["injects"], serde_json::json!(["latest"]));
    for input in ["Status.value", "Status.latest"] {
        assert_eq!(why(input)["readBy"], serde_json::json!(["view"]), "{input}");
    }
    let asserted = source
        .replace("  inject:\n    latest: string\n", "")
        .replace("failed(latest)", "failed(value)")
        + "\nassert Status(value=\"a\"):\n  expect true\n";
    let err = contract::compile(&asserted).unwrap_err();
    assert_eq!(err.id, "assert-component-impure", "{err}");
    assert!(err.message.contains("status read of `value`"), "{err}");
}

#[test]
fn a_row_action_keeps_the_type_of_its_key() {
    use exact_plan::TypeKind;
    let source = r#"source load(id: number) -> string:
  url "https://example.invalid/{id}"

component App:
  view:
    column:
      for id in [1, 2] key=(id == 1):
        Row(id=id)

component Row(id: number):
  resource name = load(id) as shape string
  action again:
    retry name
  view:
    button name press=again
"#;
    for (key, kind) in [
        ("id == 1", TypeKind::Bool),
        ("id", TypeKind::Number),
        ("id.toString()", TypeKind::String),
    ] {
        let plan = contract::compile(&source.replace("id == 1", key)).unwrap();
        let asks = plan
            .visit_status_slot(exact_plan::ResourcesId(0), VisitStatus::Asks)
            .unwrap();
        assert_eq!(plan.type_(plan.slot(asks).ty).kind, kind);
    }
    let all = source.replace("retry name", "refresh all name");
    let error = contract::compile(&all).unwrap_err();
    assert_eq!(error.id, "syntax-refresh-all");
    assert!(
        error.message.contains("`refresh name` for this row"),
        "{error}"
    );
}
