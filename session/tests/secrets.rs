//! Compiled queries use the secret store of the current authored test.
mod support;

use exact_session::test_driver::{parse, run, CompileMode, TestResult};

const RUST: &str = r#"use exact_app::{secrets, Error};

exact_app::export!(Account: token);

#[derive(Default)]
struct Account;

impl Account {
    async fn token(&self, next: String) -> Result<String, Error> {
        let previous = secrets::read_string("token").await?;
        if !next.is_empty() {
            secrets::write("token", next.as_bytes()).await?;
        }
        Ok(previous.unwrap_or_else(|| "none".into()))
    }
}
"#;

const APP: &str = r#"component App:
  state next = ""
  action keep:
    next = "second"
  action again:
    next = ""
  resource token = token(next) as shape string
  view:
    column:
      button "Keep" press=keep testId="keep"
      button "Again" press=again testId="again"
      match token:
        Ok(value):
          text value testId="token"
        Failed(error):
          text error.message testId="token"
        Pending:
          text "loading" testId="token"
"#;

fn tested(name: &str, grant: &str, steps: &str) -> TestResult {
    let scratch = support::Scratch::new(name);
    let app = &scratch.0;
    std::fs::write(app.join("app.contract"), APP).unwrap();
    std::fs::write(app.join("app.rs"), RUST).unwrap();
    let manifest = serde_json::json!({
        "app": {"id":"com.example.keeps","name":"Keeps"},
        "grants": [grant],
    });
    std::fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    let source = format!("test \"the token\":\n{steps}");
    let tests = parse(app, &source, CompileMode::Authored).unwrap();
    let ran = run(
        app,
        exact_session::built_carrier(),
        &tests[0],
        CompileMode::Authored,
        |_, result| Ok(result),
    );
    ran.unwrap().0
}

fn passes(name: &str, grant: &str, steps: &str) {
    let result = tested(name, grant, steps);
    assert_eq!(
        (result.unknown, result.assertions, result.failures),
        (None, vec![], vec![])
    );
}

#[test]
fn a_query_reads_and_keeps_the_secret_of_its_test() {
    passes(
        "kept",
        "secret.keep token",
        r#"  stored secret "token" "first"
  clock settle
  expect text "token" == "first"
  tap "keep"
  clock settle
  expect text "token" == "first"
  tap "again"
  clock settle
  expect text "token" == "second"
"#,
    );
    // Each test starts with its own store.
    passes(
        "empty",
        "secret.keep token",
        "  clock settle\n  expect text \"token\" == \"none\"\n",
    );
}

#[test]
fn a_failed_store_or_a_missing_grant_fails_the_query_by_name() {
    passes(
        "failing",
        "secret.keep token",
        r#"  fail secret "token" as unavailable
  clock settle
  expect text "token" == "`fail secret \"token\"` failed this operation"
"#,
    );
    passes(
        "ungranted",
        "secret.keep other",
        "  clock settle\n  expect text \"token\" == \"`token` has no `secret.keep token` grant in app.json\"\n",
    );
}
