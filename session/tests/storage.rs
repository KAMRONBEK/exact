//! App-private files belong to one test. The process carrier also enforces path grants.
mod support;

use exact_data_seam::{storage, Answer, DataError, DataSource, Outcome, Store, Value};
use exact_session::test_driver::{parse, run, CompileMode};
use std::sync::Arc;

const NOTE: &str = "app:/data/note.txt";

const RUST: &str = r#"use exact_app::{files::private, Error};

exact_app::export!(Notes: note);

#[derive(Default)]
struct Notes;

impl Notes {
    async fn note(&self, next: String) -> Result<String, Error> {
        let previous = private::read_string("note.txt").await?;
        if !next.is_empty() {
            private::write("note.txt", next.as_bytes()).await?;
        }
        Ok(previous.unwrap_or_else(|| "none".into()))
    }
}
"#;

// Only the process carrier checks fs.read on app:/data paths.
struct Notes;

impl DataSource for Notes {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }

    fn answer(&mut self, _: &mut Store, _: &str, _: &[Value]) -> Result<Answer, DataError> {
        Ok(Answer::Later(storage::request(
            "fs.readFile",
            &[("path", NOTE)],
        )))
    }

    fn parse(
        &mut self,
        _: &mut Store,
        _: &str,
        _: &[Value],
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        storage::file(outcome)?;
        Ok(Value::str("read").into())
    }
}

#[test]
fn carrier() {
    if std::env::var_os("EXACT_TEST_FILES").is_some() {
        exact_engine_carrier::serve(Notes);
        std::process::exit(0);
    }
}

const APP: &str = r#"component App:
  state next = ""
  action keep:
    next = "first"
  action again:
    next = ""
  resource note = note(next) as shape string
  view:
    column:
      button "Keep" press=keep testId="keep"
      button "Again" press=again testId="again"
      match note:
        Ok(value):
          text value testId="note"
        Failed(error):
          text error.message testId="note"
        Pending:
          text "loading" testId="note"
"#;

fn passes(name: &str, grants: Option<&str>, steps: &str) {
    let scratch = support::Scratch::new(name);
    let app = &scratch.0;
    let write = |name: &str, text: &str| {
        let file = app.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    write("app.contract", APP);
    write(
        "app.json",
        r#"{"name":"Notes","app":{"id":"com.example.notes","name":"Notes"}}"#,
    );
    let carrying: exact_session::Carrying = if let Some(grants) = grants {
        write("data/Cargo.toml", "[package]\nname = \"notes\"\n");
        let source = format!(
            r#"impl DataSource for Notes {{
    fn grants(&self) -> &str {{
        "{grants}"
    }}
}}
"#
        );
        write("data/src/lib.rs", &source);
        Arc::new(|_| {
            Ok(Box::new(|| {
                let mut command = std::process::Command::new(std::env::current_exe().unwrap());
                command.args(["carrier", "--exact", "--test-threads=1"]);
                command.env("EXACT_TEST_FILES", "1");
                command
            }))
        })
    } else {
        write("app.rs", RUST);
        exact_session::built_carrier()
    };
    let source = format!("test \"the note\":\n{steps}");
    let tests = parse(app, &source, CompileMode::Authored).unwrap();
    let mode = CompileMode::Authored;
    let ran = run(app, carrying, &tests[0], mode, |_, result| Ok(result));
    let result = ran.unwrap().0;
    assert_eq!(
        (result.unknown, result.assertions, result.failures),
        (None, vec![], vec![])
    );
}

#[test]
fn a_query_answers_after_the_file_it_reads_and_writes() {
    passes(
        "files",
        None,
        r#"  clock settle
  expect text "note" == "none"
  tap "keep"
  clock settle
  expect text "note" == "none"
  tap "again"
  clock settle
  expect text "note" == "first"
"#,
    );
    // Each test starts with folders of its own.
    passes(
        "no-files",
        None,
        "  clock settle\n  expect text \"note\" == \"none\"\n",
    );
}

#[test]
fn a_file_outside_the_grants_fails_the_query_by_name() {
    passes(
        "ungranted-file",
        Some("fs.write app:/data"),
        "  clock settle\n  expect text \"note\" == \"note: fs.read app:/data/note.txt is not granted\"\n",
    );
}
