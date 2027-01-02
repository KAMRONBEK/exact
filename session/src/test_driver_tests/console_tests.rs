//! What `app.ts` writes to its console is in the report of a test that fails.
use super::script_http_tests::{outcome_on, HTTP};

const APP: &str = r#"component App:
  resource first = watch() as shape string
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
      button("Spin", press=start("spin"), testId="spin")
      button("Count", press=count, testId="count")
"#;

const SCRIPT: &str = r#"let calls = 0;
function show(kind) {
  console.log("show", kind, { lines: ["a\nb"] });
  if (kind === "throw") { console.warn("one\ntwo\u001b[2J"); throw new Error("no"); }
  if (kind === "wait") { console.error("still here"); return new Promise(() => {}); }
  if (kind === "spin") for (;;) {}
  return kind;
}
function tally() {
  console.info("tally", ++calls);
  return calls;
}
function watch() {
  let opened = false;
  return {
    async next() {
      if (opened) return new Promise(() => {});
      opened = true;
      return { value: show("first"), done: false };
    },
    async return() { console.log("closing"); return { done: true }; }
  };
}
export { show, tally, watch };
"#;

fn outcome(host: Option<&str>, tests: &str) -> exact_op::Outcome {
    let manifest = r#"{"app":{"id":"dev.exact.log","name":"Log"},
      "dataActor":{"scope":"session-reset","sources":["tally","watch"]}}"#;
    outcome_on(
        host,
        HTTP,
        &[
            ("app.json", manifest),
            ("app.contract", APP),
            ("app.ts", SCRIPT),
            ("grants.txt", ""),
            ("app.test.contract", tests),
        ],
    )
}

#[test]
fn a_failed_test_reports_the_console_of_its_functions_in_order() {
    let tests = r#"test "answers":
  expect text "first" == "second"
test "throws after a reload":
  reload
  tap "throw"
  expect no failures
test "never answers":
  tap "wait"
  expect no failures
test "runs too long":
  tap "spin"
  expect no failures
test "keeps a module":
  tap "count"
  tap "count"
  expect state kept == 0
test "passes":
  expect text "first" == "first"
"#;
    let outcome = outcome(None, tests);
    let first = r#"[log] show first {"lines":["a\nb"]}"#;
    let threw = r#"[log] show throw {"lines":["a\nb"]}"#;
    let waits = r#"[log] show wait {"lines":["a\nb"]}"#;
    let spins = r#"[log] show spin {"lines":["a\nb"]}"#;
    let expected = [
        serde_json::json!([first]),
        serde_json::json!([first, first, threw, "[warn] one\ntwo\u{1b}[2J"]),
        serde_json::json!([first, waits, "[error] still here"]),
        serde_json::json!([first, spins]),
        serde_json::json!([first, "[info] tally 1", "[info] tally 2"]),
        serde_json::Value::Null,
    ];
    let rows = outcome.result["tests"].as_array().unwrap();
    let said: Vec<_> = rows.iter().map(|row| row["console"].clone()).collect();
    assert_eq!(said, expected, "{:?}", outcome.findings);
    let text = format!(
        "Console of \"throws after a reload\" in app.test.contract:\n  {first}\n  {first}\n  {threw}\n  [warn] one\n    two\\u{{1b}}[2J\nConsole of"
    );
    assert!(outcome.text.contains(&text), "{}", outcome.text);
    assert!(!outcome.text.contains("\"passes\""), "{}", outcome.text);
}

#[test]
fn a_report_names_its_platform_once_before_a_console() {
    let tests = "test \"answers\":\n  expect text \"first\" == \"second\"\n";
    let text = outcome(Some("ios"), tests).text;
    let first = r#"[log] show first {"lines":["a\nb"]}"#;
    let expected = format!("\nios: Console of \"answers\" in app.test.contract:\n  {first}");
    assert!(text.ends_with(&expected), "{text}");
}
