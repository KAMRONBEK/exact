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
