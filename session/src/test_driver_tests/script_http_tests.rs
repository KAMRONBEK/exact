//! Requests `app.ts` makes through `exact:http`, answered by the test's own fixtures.
use super::*;
use crate::cli::{AppBuilder, TypeScriptInput};

const HTTP: AppBuilder = AppBuilder {
    typescript: compile,
    rust: |_, _| Ok(None),
};

/// Bind the import as the TypeScript build does. `grants.txt` stands for the app's grants.
fn compile(input: TypeScriptInput) -> Result<Vec<u8>, String> {
    use exact_js_ibex_compile::{compile_bundle, BundleInput};
    let read = |name| std::fs::read_to_string(input.app.join(name)).map_err(|e| e.to_string());
    let (source, grants) = (read("app.ts")?, read("grants.txt")?);
    let range = source.rfind("export {").unwrap()..source.trim_end().len();
    let names: Vec<_> = input
        .sources
        .iter()
        .map(|name| (name.clone(), name.clone()))
        .collect();
    let bundle = BundleInput::admit(&source, range.clone(), &names)
        .map_err(|e| e.to_string())?
        .with_http();
    let lines: Vec<String> = grants.lines().map(str::to_owned).collect();
    let module = compile_bundle("app.ts", &bundle, Some(range)).map_err(|e| e.to_string())?;
    Ok(module.with_fetch_grants(&lines).bytes)
}

const APP: &str = r#"component App:
  state landed = 0
  state open = false
  mutation reply as shape string then land
  action land:
    landed = landed + 1
  action toggle:
    open = !open
  action start(kind: string):
    send reply = load(kind)
  view:
    column:
      button("Text", press=start("text"), testId="text")
      button("Post", press=start("post"), testId="post")
      button("Caught", press=start("caught"), testId="caught")
      button("Two", press=start("two"), testId="two")
      button("Later", press=start("later"), testId="later")
      button("Rethrown", press=start("rethrown"), testId="rethrown")
      button("Wrapped", press=start("wrapped"), testId="wrapped")
      button("Outside", press=start("outside"), testId="outside")
      button("Panel", press=toggle, testId="panel")
      if open:
        Panel(done=land)
      if failed(reply):
        text "Could not load" testId="failed"

component Panel(done: action):
  mutation saved as shape string then finish
  action finish:
    done()
  action save:
    send saved = load("text")
  view:
    button("Save", press=save, testId="save")
"#;

const SCRIPT: &str = r#"import { fetch } from "exact:http";
const url = "https://api.example.test/item";
async function load(kind) {
  if (kind === "text") return await fetch(url);
  if (kind === "caught") { try { return fetch(url); } catch { return "caught"; } }
  if (kind === "two") return fetch(url + "/1") + fetch(url + "/2");
  if (kind === "later") {
    try { fetch(url + "/1"); } catch {}
    fetch(url + "/2");
    throw new Error("a later bug");
  }
  if (kind === "rethrown") { try { fetch(url + "/1"); } catch (e) { fetch(url + "/2"); throw e; } }
  if (kind === "wrapped") { try { fetch(url + "/1"); } catch { throw new Error("offline"); } }
  if (kind === "outside") return fetch("https://other.example.test/item");
  const body = JSON.stringify({ title: "Tea" });
  const reply = fetch(url, { method: "POST", headers: { "X-Trace": "abc" }, body });
  if (reply.status >= 400) throw new Error("status " + reply.status);
  const item = JSON.parse(new TextDecoder().decode(new Uint8Array(reply.body)));
  return reply.status + ":" + reply.headers["x-count"] + ":" + item.id;
}
export { load };
"#;

/// Each test's name, how many replies the fixtures gave, and its failures.
fn reported(
    app: &str,
    script: &str,
    grants: &str,
    tests: &str,
) -> Vec<(String, usize, Vec<String>)> {
    let dir = Dir::fresh().unwrap();
    for (name, text) in [
        ("app.contract", app),
        ("app.ts", script),
        ("grants.txt", grants),
        ("app.test.contract", tests),
    ] {
        std::fs::write(dir.0.join(name), text).unwrap();
    }
    let outcome = crate::cli::test_with_builder(&request(&dir.0, "app.test.contract"), HTTP);
    let rows = failures(&outcome);
    assert!(!rows.is_empty(), "{:?}", outcome.findings);
    rows.into_iter()
        .zip(outcome.result["tests"].as_array().unwrap())
        .map(|((name, failed), row)| (name, row["injected"].as_array().unwrap().len(), failed))
        .collect()
}

fn run(tests: &str) -> Vec<(String, usize, Vec<String>)> {
    reported(APP, SCRIPT, "net.fetch https://api.example.test", tests)
}

#[test]
fn a_fixture_answers_a_request_from_a_script() {
    let rows = run(r#"test "text":
  answer fetch "https://api.example.test/" with 200 "ok"
  tap "text"
  expect request GET "https://api.example.test/item"
  expect no requests
  expect fetch "https://api.example.test/" times == 1
  expect state reply == "ok"
  expect no failures
test "status, headers and JSON":
  answer fetch "https://api.example.test/" method POST with 201 header "X-Count" "3" {"id":"7"}
  tap "post"
  expect request POST "https://api.example.test/item" {"title":"Tea"}
  expect fetch "https://api.example.test/" method GET times == 0
  expect fetch "https://api.example.test/" method POST has header "x-trace"
  expect state reply == "201:3:7"
test "an error status":
  answer fetch "https://api.example.test/" with 500 {"id":"7"}
  tap "post"
  expect tree has "failed"
  expect no failures
test "a lost connection on the second request":
  answer fetch "https://api.example.test/item/1" with 200 "a"
  fail fetch "https://api.example.test/item/2" times 1
  tap "two"
  expect tree has "failed"
  expect fetch "https://api.example.test/item" times == 2
  expect no failures
"#);
    assert_eq!(rows.len(), 4, "{rows:?}");
    for (row, replies) in rows.iter().zip([1, 1, 1, 2]) {
        assert!(row.2.is_empty() && row.1 == replies, "{row:?}");
    }
}

#[test]
fn a_caught_request_does_not_excuse_a_later_failure() {
    let rows = run(r#"test "later":
  fail fetch "https://api.example.test/item/1" times 1
  answer fetch "https://api.example.test/item/2" with 200 "ok"
  tap "later"
  expect no failures
test "after an error status":
  answer fetch "https://api.example.test/item/1" with 500 "no"
  answer fetch "https://api.example.test/item/2" with 200 "ok"
  tap "later"
  expect no failures
test "rethrown after another request":
  fail fetch "https://api.example.test/item/1" times 1
  answer fetch "https://api.example.test/item/2" with 200 "ok"
  tap "rethrown"
  expect tree has "failed"
  expect no failures
test "wrapped":
  fail fetch "https://api.example.test/item/1" times 1
  tap "wrapped"
  expect tree has "failed"
  expect no failures
"#);
    for row in &rows[..2] {
        let [failure] = row.2.as_slice() else {
            panic!("{row:?}");
        };
        assert!(
            failure.contains("send reply failed") && failure.contains("a later bug"),
            "{failure}"
        );
        assert_eq!(row.1, 2);
    }
    for row in &rows[2..] {
        assert!(row.2.is_empty(), "{row:?}");
    }
}

#[test]
fn a_missing_request_names_only_a_failure_that_still_stands() {
    let rows = run(r#"test "stands":
  tap "outside"
  expect fetch "https://api.example.test/" times == 1
test "before a reload":
  tap "outside"
  reload
  expect fetch "https://api.example.test/" times == 1
test "made good":
  answer fetch "https://api.example.test/" with 200 "ok"
  tap "outside"
  tap "text"
  expect fetch "https://api.example.test/" times == 2
test "another send succeeds":
  answer fetch "https://api.example.test/" with 200 "ok"
  tap "outside"
  tap "panel"
  tap "save"
  expect fetch "https://api.example.test/" times == 2
"#);
    assert_eq!(rows.len(), 4, "{rows:?}");
    for (row, named) in rows.iter().zip([true, false, false, true]) {
        let [failure] = row.2.as_slice() else {
            panic!("{row:?}");
        };
        assert_eq!(
            failure.contains("The last failed app call"),
            named,
            "{row:?}"
        );
    }
}

#[test]
fn a_held_reply_lands_once_unless_its_call_is_cancelled() {
    let rows = run(r#"test "released":
  answer fetch "https://api.example.test/" with 200 "first"
  defer send reply
  tap "text"
  answer fetch "https://api.example.test/" with 200 "later"
  clock settle
  expect state reply == none
  release send reply
  clock settle
  expect state reply == "first"
  expect state landed == 1
  expect fetch "https://api.example.test/" times == 1
test "superseded":
  answer fetch "https://api.example.test/" with 200 "first"
  defer send reply
  tap "text"
  answer fetch "https://api.example.test/" with 200 "second"
  tap "text"
  release send reply
  expect state reply == "second"
  expect state landed == 1
  expect fetch "https://api.example.test/" times == 2
test "its panel stays open":
  answer fetch "https://api.example.test/" with 200 "saved"
  tap "panel"
  tap "save"
  expect state landed == 1
test "its panel closes":
  answer fetch "https://api.example.test/" with 200 "saved"
  tap "panel"
  burst:
    tap "save"
    tap "panel"
  expect state landed == 0
  expect fetch "https://api.example.test/" times == 1
test "reload":
  answer fetch "https://api.example.test/" with 200 "first"
  defer send reply
  tap "text"
  reload
  expect state reply == none
  expect fetch "https://api.example.test/" times == 1
"#);
    for row in &rows {
        assert!(row.2.is_empty(), "{row:?}");
    }
}

#[test]
fn a_request_without_a_reply_or_a_grant_fails_the_test() {
    let rows = run(r#"test "caught":
  tap "caught"
  expect state reply == "caught"
test "no grant":
  answer fetch "https://" with 200 "x"
  tap "outside"
  expect fetch "https://other.example.test/" times == 1
test "a failure only a Contract source has":
  fail fetch "https://api.example.test/" as decode times 1
  tap "text"
"#);
    assert_eq!(
        rows[0].2,
        ["No reply for GET https://api.example.test/item. Add `answer fetch` or `fail fetch`."]
    );
    let [refused] = rows[1].2.as_slice() else {
        panic!("{rows:?}");
    };
    assert!(
        refused.contains("got 0") && refused.contains("capability denied"),
        "{refused}"
    );
    assert_eq!(rows[1].1, 0);
    assert!(rows[2].2[0].contains("`as decode`"), "{rows:?}");
}

/// The grants admit the listener, so only the transport keeps the requests in the process.
#[test]
fn no_request_reaches_a_granted_listener() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    for host in ["127.0.0.1", "localhost"] {
        let url = format!("http://{host}:{port}/");
        let grants = format!(
            "net.fetch http://{host}:{port}\nnet.fetch local-network development\n\
             net.fetch http://127.0.0.1:{port}\nnet.fetch http://[::1]:{port}"
        );
        let script = SCRIPT.replace("https://api.example.test/", &url);
        let tests = format!(
            "test \"answered\":\n  answer fetch \"{url}\" with 200 \"ok\"\n  tap \"text\"\n  \
             expect state reply == \"ok\"\ntest \"unmatched\":\n  tap \"text\"\n"
        );
        let rows = reported(APP, &script, &grants, &tests);
        assert!(rows[0].2.is_empty(), "{rows:?}");
        assert_eq!(
            rows[1].2,
            [format!(
                "No reply for GET {url}item. Add `answer fetch` or `fail fetch`."
            )]
        );
    }
    let reached = listener.accept().map(drop).map_err(|e| e.kind());
    assert_eq!(reached, Err(std::io::ErrorKind::WouldBlock));
}

#[test]
fn the_absent_global_names_the_import() {
    let dir = Dir::fresh().unwrap();
    let write = |name, text: &str| std::fs::write(dir.0.join(name), text).unwrap();
    write("app.contract", APP);
    write(
        "app.ts",
        r#"export async function load(kind: string): Promise<string> {
  return (await fetch("https://api.example.test/item")).text();
}
"#,
    );
    write(
        "app.test.contract",
        r#"test "global":
  answer fetch "https://api.example.test/" with 200 "ok"
  tap "text"
  expect fetch "https://api.example.test/" times == 1
  expect request GET "https://api.example.test/item"
  expect no failures
"#,
    );
    let rows = failures(&exact_test(&dir.0, "app.test.contract"));
    assert_eq!(rows[0].1.len(), 3, "{rows:?}");
    for failure in &rows[0].1 {
        assert!(
            failure.contains("fetch is not defined")
                && failure.contains(r#"import { fetch } from "exact:http""#),
            "{failure}"
        );
    }
}
