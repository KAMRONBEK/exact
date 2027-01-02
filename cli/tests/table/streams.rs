use super::run;

/// Every native host has one sample for each stream, and refuses such a plan at launch.
#[test]
fn a_module_stream_read_for_each_screen_or_row_is_refused_where_it_is_declared() {
    const HOME: &str = "component Home:
  resource last = steps() as shape Steps
  view:
    text last.status
";
    let check = |host: &str, root: &str| {
        let app = format!("use {{ steps, Steps }} from \"local/meter\"\n{root}");
        let provider = b"compile_error!(\"only a build compiles Rust\");".as_slice();
        let (out, _) = run(
            &format!("exact check {host}"),
            &[
                ("app.contract", app.as_bytes()),
                (
                    "app.json",
                    br#"{"app":{"id":"org.exact.meter","name":"Meter"},"packages":["local/meter"]}"#,
                ),
                (
                    "modules/meter/module.contract",
                    b"type Steps = { status: string }\nmodule:\n  stream steps: Steps latest-value\n",
                ),
                ("modules/meter/apple/Provider.swift", b""),
                ("modules/meter/android/Provider.kt", b""),
                ("modules/meter/linux/lib.rs", provider),
                ("modules/meter/windows/lib.rs", provider),
                ("modules/meter/web/index.mjs", b"export async function* steps() {}\n"),
            ],
        );
        let found = out
            .findings
            .into_iter()
            .find(|f| f.message.contains("resources.repeated-stream"));
        found.map(|f| (f.range.unwrap().line, f.message))
    };
    let routed = format!(
        "routes nav:\n  home \"/\" Home\n  notfound render=build\ncomponent App:\n  view:\n    column:\n      outlet\n{HOME}"
    );
    let rows = format!(
        "component App:\n  state ids = [1, 2]\n  view:\n    column:\n      for id in ids key=id:\n        Home()\n{HOME}"
    );
    let root = HOME.replace("Home", "App");
    for host in ["ios", "macos", "android", "linux", "windows"] {
        for (app, line) in [(&routed, 10), (&rows, 9)] {
            let (at, message) = check(host, app).unwrap_or_else(|| panic!("{host}: {app}"));
            assert_eq!(at, line, "{host}: {message}");
            assert!(message.contains("in the root component"), "{message}");
        }
        assert_eq!(check(host, &root), None, "{host}");
    }
    assert_eq!(check("web", &routed), None);
}

#[test]
fn seeded_stream_prompt_with_history_fails_without_disclosing_either_value() {
    let manifest =
        br#"{"app":{"id":"test.chat","name":"Chat"},"packages":["@exact/language-model"]}"#;
    let app = br#"use promptStreaming, LanguageModelResponse from "@exact/language-model"
component Chat:
  state question = ""
  resource answer = promptStreaming(instructions="Stay concise.", prompt=question) when question != "" as shape LanguageModelResponse else empty()
  action ask(text: string):
    question = text
  view:
    column:
      button "Ask" press=ask("Only this sentence.") testId="ask"
      button "Repeat" press=ask("Earlier messages. Only this sentence.") testId="repeat"
      text answer.text testId="reply"
"#;
    let suite = br#"answer events "answer" with [at 0 {"state":"complete","text":"OK"}]
test "Isolated":
  tap "ask"
  clock settle
  expect text "reply" == "OK"
  expect sent promptStreaming times == 1
  expect sent promptStreaming.0.prompt == "Only this sentence."
  expect sent promptStreaming.0.instructions == "Stay concise."
test "With history":
  tap "repeat"
  clock settle
  expect text "reply" == "OK"
  expect sent promptStreaming times == 1
  expect sent promptStreaming.0.prompt == "Only this sentence."
  expect sent promptStreaming.0.typo == "missing"
  expect sent promptStreaming.0 == "missing"
  reload
  expect sent promptStreaming times == 0
  expect sent promptStreaming.0.prompt == "Only this sentence."
"#;
    let (out, _) = run(
        "exact test --target ios --target android app.test.contract",
        &[
            ("app.json", manifest),
            ("app.contract", app),
            ("app.test.contract", suite),
        ],
    );
    let rows = out.result["tests"].as_array().unwrap();
    assert_eq!(rows.len(), 4, "{:?}", out.findings);
    for (pair, target) in rows.chunks_exact(2).zip(["ios", "android"]) {
        assert_eq!(pair[0]["platform"], target);
        assert_eq!(pair[0]["failures"], serde_json::json!([]), "{pair:?}");
        let errors = pair[1]["failures"].as_array().unwrap();
        assert_eq!(errors.len(), 4, "{errors:?}");
        let error = |i: usize| errors[i].as_str().unwrap();
        assert!(error(0).contains("promptStreaming.0.prompt") && error(0).contains("redacted"));
        assert!(error(1).contains("unknown field"));
        assert!(error(2).contains("select a field"));
        assert!(error(3).contains("no subscription"));
    }
    let report = serde_json::to_string(&out).unwrap();
    for private in ["Earlier messages", "Only this sentence", "Stay concise"] {
        assert!(!report.contains(private));
    }
}
