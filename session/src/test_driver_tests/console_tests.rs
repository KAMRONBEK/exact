//! What `app.ts` writes to its console is in the report of a test that fails.
use super::script_http_tests::{outcome_on, HTTP};

const APP: &str = r#"component App:
  resource first = show("first") as shape string
  mutation reply as shape string
  mutation kept as shape number
  action start(kind: string):
    send reply = show(kind)
  action count:
    send kept = tally()
  view:
    column:
      text first testId="first"
      button("Throw", press=start("throw"), testId="throw")
      button("Wait", press=start("wait"), testId="wait")
      button("Count", press=count, testId="count")
"#;

const SCRIPT: &str = r#"let calls = 0;
function show(kind) {
  console.log("show", kind, { lines: ["a\nb"] });
  if (kind === "throw") { console.warn("one\ntwo"); throw new Error("no"); }
  if (kind === "wait") { console.error("still here"); return new Promise(() => {}); }
  return kind;
}
function tally() {
  console.info("tally", ++calls);
  return calls;
}
export { show, tally };
"#;

#[test]
fn a_failed_test_reports_the_console_of_its_functions_in_order() {
    let manifest = r#"{"app":{"id":"dev.exact.log","name":"Log"},
      "dataActor":{"scope":"session-reset","sources":["tally"]}}"#;
    let tests = r#"test "answers":
  expect text "first" == "second"
test "throws after a reload":
  reload
  tap "throw"
  expect no failures
test "never answers":
  tap "wait"
  expect no failures
test "keeps a module":
  tap "count"
  tap "count"
  expect state kept == 0
test "passes":
  expect text "first" == "first"
"#;
    let outcome = outcome_on(
        None,
        HTTP,
        &[
            ("app.json", manifest),
            ("app.contract", APP),
            ("app.ts", SCRIPT),
            ("grants.txt", ""),
            ("app.test.contract", tests),
        ],
    );
    let first = r#"[log] show first {"lines":["a\nb"]}"#;
    let threw = r#"[log] show throw {"lines":["a\nb"]}"#;
    let waits = r#"[log] show wait {"lines":["a\nb"]}"#;
    let expected = [
        serde_json::json!([first]),
        serde_json::json!([first, first, threw, "[warn] one\ntwo"]),
        serde_json::json!([first, waits, "[error] still here"]),
        serde_json::json!([first, "[info] tally 1", "[info] tally 2"]),
        serde_json::Value::Null,
    ];
    let rows = outcome.result["tests"].as_array().unwrap();
    let said: Vec<_> = rows.iter().map(|row| row["console"].clone()).collect();
    assert_eq!(said, expected, "{:?}", outcome.findings);
    let text = format!(
        "Console of \"throws after a reload\" in app.test.contract:\n  {first}\n  {first}\n  {threw}\n  [warn] one\n    two\nConsole of"
    );
    assert!(outcome.text.contains(&text), "{}", outcome.text);
    assert!(!outcome.text.contains("\"passes\""), "{}", outcome.text);
}
