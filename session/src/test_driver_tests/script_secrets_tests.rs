//! Kept secrets `app.ts` reads and changes through `exact:secrets`, in a store each test
//! starts empty and a reload keeps (LLP 1172.009.000 D6).
use super::*;
use crate::cli::{AppBuilder, TypeScriptInput};

const SECRETS: AppBuilder = AppBuilder {
    typescript: compile,
    web: |_, _, _| false,
};

/// Bind the import as the TypeScript build does, with the grant lines of these apps.
fn compile(input: TypeScriptInput) -> Result<Vec<u8>, String> {
    use exact_js_ibex_compile::{compile_bundle, BundleInput};
    let source = std::fs::read_to_string(input.app.join("app.ts")).map_err(|e| e.to_string())?;
    let range = source.rfind("export {").unwrap()..source.trim_end().len();
    let names: Vec<_> = input
        .sources
        .iter()
        .map(|name| (name.clone(), name.clone()))
        .collect();
    let bundle = BundleInput::admit(&source, range.clone(), &names)
        .map_err(|e| e.to_string())?
        .with_secrets();
    let module = compile_bundle("app.ts", &bundle, Some(range)).map_err(|e| e.to_string())?;
    Ok(module
        .with_secret_grants(&[
            "secret.keep totp.entries".into(),
            "secret.keep vault.key user-presence".into(),
        ])
        .bytes)
}

const APP: &str = r#"component App:
  state landed = 0
  mutation reply as shape string then land
  action land:
    landed = landed + 1
  action start(kind: string):
    send reply = keep(kind)
  view:
    column:
      button("Add", press=start("add"), testId="add")
      button("Count", press=start("count"), testId="count")
      button("Clear", press=start("clear"), testId="clear")
      button("Leak", press=start("leak"), testId="leak")
      button("Fresh", press=start("fresh"), testId="fresh")
      if failed(reply):
        text "Could not keep" testId="failed"
"#;

const SCRIPT: &str = r#"import { read, write, remove } from "exact:secrets";
export const grants = "secret.keep totp.entries";
async function keep(kind) {
  if (kind === "clear") { await remove("totp.entries"); return "0"; }
  if (kind === "fresh") {
    const token = ["fresh", "token", "value"].join("-");
    await write("totp.entries", JSON.stringify([token]));
    return "stored " + token;
  }
  if (kind === "leak") return "kept " + (await read("totp.entries"));
  const kept = await read("totp.entries");
  const list = kept === null ? [] : JSON.parse(kept);
  if (kind === "add") {
    list.push(list.length);
    await write("totp.entries", JSON.stringify(list));
  }
  return String(list.length);
}
export { keep };
"#;

/// Each test's name and its failures.
fn run(tests: &str) -> Vec<(String, Vec<String>)> {
    let dir = Dir::fresh().unwrap();
    for (name, text) in [
        ("app.contract", APP),
        ("app.ts", SCRIPT),
        ("app.test.contract", tests),
    ] {
        std::fs::write(dir.0.join(name), text).unwrap();
    }
    let outcome = crate::cli::test_with_builder(&request(&dir.0, "app.test.contract"), SECRETS);
    let rows = failures(&outcome);
    assert!(!rows.is_empty(), "{:?}", outcome.findings);
    rows
}

#[test]
fn each_test_starts_empty_and_a_reload_keeps_the_store() {
    let rows = run(r#"test "empty":
  tap "count"
  expect state reply == "0"
test "seeded, then kept across a reload":
  stored secret "totp.entries" "[0,1]"
  tap "add"
  expect state reply == "3"
  reload
  tap "count"
  expect state reply == "3"
test "the next test starts empty again":
  tap "add"
  expect state reply == "1"
test "removed":
  stored secret "totp.entries" "[0]"
  tap "clear"
  expect stored secret "totp.entries" none
  expect no failures
"#);
    assert_eq!(rows.len(), 4, "{rows:?}");
    for row in &rows {
        assert!(row.1.is_empty(), "{row:?}");
    }
}

#[test]
fn a_failed_operation_keeps_the_value_and_an_unmatched_one_is_reported() {
    let rows = run(r#"test "unavailable once":
  stored secret "totp.entries" "[0]"
  fail secret "totp.entries" as unavailable
  tap "add"
  expect tree has "failed"
  tap "count"
  expect state reply == "1"
test "unmatched":
  fail secret "totp.entries" as unavailable
  tap "clear"
  fail secret "totp.entries" as unavailable
"#);
    assert!(rows[0].1.is_empty(), "{:?}", rows[0]);
    let [failure] = rows[1].1.as_slice() else {
        panic!("{:?}", rows[1]);
    };
    assert!(
        failure.contains("line 11") && failure.contains("matched no operation"),
        "{failure}"
    );
}

#[test]
fn an_answer_holding_a_read_or_written_string_is_refused() {
    let rows = run(r#"test "read":
  stored secret "totp.entries" "[\"JBSWY3DPEHPK3PXP\"]"
  tap "leak"
  expect tree has "failed"
  expect no failures
test "written":
  tap "fresh"
  expect tree has "failed"
  tap "count"
  expect state reply == "1"
"#);
    let [failure] = rows[0].1.as_slice() else {
        panic!("{:?}", rows[0]);
    };
    assert!(
        failure.contains("kept secret `totp.entries`") && !failure.contains("JBSWY3DP"),
        "{failure}"
    );
    assert!(rows[1].1.is_empty(), "{:?}", rows[1]);
}

const SESSION: &str = r#"component App:
  resource account = resume() as shape string else empty()
  mutation entered as shape string refreshes account
  mutation left as shape string refreshes account
  mutation shown as shape string
  action enter:
    send entered = signIn()
  action show:
    send shown = leak()
  action exit:
    send left = signOut()
  view:
    column:
      button("Sign in", press=enter, testId="enter")
      button("Show", press=show, testId="show")
      button("Sign out", press=exit, testId="exit")
      if failed(shown):
        text "Hidden" testId="hidden"
"#;

const SESSION_SCRIPT: &str = r#"import { read, write, remove } from "exact:secrets";
export const grants = "secret.keep totp.entries";
let token;
async function resume() {
  token ??= await read("totp.entries");
  return token === null ? "none" : "signed in";
}
async function signIn() { token = "refresh-token-1"; await write("totp.entries", token); return "ok"; }
async function leak() { return token; }
async function signOut() { await remove("totp.entries"); token = null; return "ok"; }
export { resume, signIn, leak, signOut };
"#;

#[test]
fn a_session_actor_keeps_its_sign_in_across_a_reload() {
    let tests = r#"test "kept, hidden and removed":
  expect state account == "none"
  tap "enter"
  expect state account == "signed in"
  reload
  expect state account == "signed in"
  tap "show"
  expect tree has "hidden"
  expect no failures
  tap "exit"
  expect stored secret "totp.entries" none
  expect state account == "none"
  reload
  expect state account == "none"
test "seeded":
  stored secret "totp.entries" "refresh-token-2"
  expect state account == "signed in"
"#;
    let manifest = r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"dataActor":
      {"scope":"session-reset","sources":["resume","signIn","leak","signOut"]}}"#;
    let files = [
        ("app.json", manifest),
        ("app.contract", SESSION),
        ("app.ts", SESSION_SCRIPT),
        ("app.test.contract", tests),
    ];
    let rows = super::script_http_tests::reported_with(SECRETS, &files);
    assert_eq!(rows.len(), 2, "{rows:?}");
    let [failure] = rows[0].2.as_slice() else {
        panic!("{rows:?}")
    };
    let named = failure.contains("`totp.entries`") && !failure.contains("refresh-token");
    assert!(named, "{failure}");
    assert!(rows[1].2.is_empty(), "{rows:?}");
}

const TALKATIVE: &str = r#"component App:
  mutation reply as shape string
  action start(kind: string):
    send reply = talk(kind)
  view:
    column:
      button("Read", press=start("read"), testId="read")
      button("Write", press=start("write"), testId="write")
      button("Throw", press=start("throw"), testId="throw")
      button("Renew", press=start("renew"), testId="renew")
      button("Large", press=start("large"), testId="large")
      button("Locked", press=start("locked"), testId="locked")
      text "Here" testId="here"
"#;

const TALKATIVE_SCRIPT: &str = r#"import { read, write } from "exact:secrets";
export const grants = "secret.keep totp.entries";
async function talk(kind) {
  console.log("start", kind);
  if (kind === "read") console.log("read", JSON.parse(await read("totp.entries")));
  const rounds = kind === "read" ? 0 : kind === "renew" ? 9 : 1;
  for (let i = 0; i < rounds; i++) {
    const token = ["private", kind, i].join("-");
    console.log("before", token);
    const pad = kind === "large" ? " ".repeat(65536) : "";
    await write(kind === "locked" ? "vault.key" : "totp.entries", JSON.stringify({ token }) + pad);
  }
  if (kind === "throw") throw new Error("after the write");
  return "done";
}
export { talk };
"#;

/// A line can come before the write that makes its text a secret, and the write can fail or
/// be refused before it reaches the store.
#[test]
fn a_report_shows_no_console_line_that_holds_a_secret() {
    let steps = r#"  stored secret "totp.entries" "[\"private-seed\"]"
"#;
    let tests = ["read", "write", "throw", "renew", "large", "locked"]
        .map(|kind| {
            format!("test \"{kind}\":\n{steps}  tap \"{kind}\"\n  expect text \"here\" == \"\"\n")
        })
        .concat();
    let tests = format!(
        "{tests}test \"refused\":\n  fail secret \"totp.entries\" as unavailable\n  tap \"write\"\n  expect text \"here\" == \"\"\n"
    );
    let actor = r#","dataActor":{"scope":"session-reset","sources":["talk"]}"#;
    for actor in ["", actor] {
        let manifest = format!(r#"{{"app":{{"id":"dev.exact.notes","name":"Notes"}}{actor}}}"#);
        let files = [
            ("app.json", manifest.as_str()),
            ("app.contract", TALKATIVE),
            ("app.ts", TALKATIVE_SCRIPT),
            ("app.test.contract", tests.as_str()),
        ];
        let outcome = super::script_http_tests::outcome_on(None, SECRETS, &files);
        let rows = outcome.result["tests"].as_array().unwrap();
        for (row, (kind, lines)) in rows.iter().zip([
            ("read", 1),
            ("write", 1),
            ("throw", 1),
            ("renew", 9),
            ("large", 1),
            ("locked", 1),
            ("write", 1),
        ]) {
            let name = if kind == "locked" {
                "vault.key"
            } else {
                "totp.entries"
            };
            let withheld =
                format!("[left out: a console line that holds part of the kept secret `{name}`]");
            let mut expected = vec![format!("[log] start {kind}")];
            expected.extend(std::iter::repeat_n(withheld, lines));
            assert_eq!(
                row["console"],
                serde_json::json!(expected),
                "{actor}: {row}"
            );
        }
        assert_eq!(rows.len(), 7, "{:?}", outcome.findings);
        for shown in [
            outcome.text.clone(),
            outcome.result.to_string(),
            format!("{:?}", outcome.findings),
        ] {
            assert!(!shown.contains("private-"), "{actor}: {shown}");
        }
    }
}
