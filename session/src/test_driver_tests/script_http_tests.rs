//! Requests `app.ts` makes through `exact:http`, answered by the test's own fixtures.
use super::*;
use crate::cli::{AppBuilder, TypeScriptInput};

pub(super) const HTTP: AppBuilder = AppBuilder {
    typescript: compile,
    web: |_, _, _| false,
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
    let (clock, lines): (Vec<_>, Vec<_>) =
        (grants.lines().map(str::to_owned)).partition(|line| line == "clock");
    let mut module = compile_bundle("app.ts", &bundle, Some(range)).map_err(|e| e.to_string())?;
    if !clock.is_empty() {
        module = module.with_grants(exact_js_api::StatelessGrants::CLOCK);
    }
    Ok(module.with_fetch_grants(&lines).bytes)
}

pub(super) const APP: &str = r#"component App:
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

pub(super) const SCRIPT: &str = r#"import { fetch } from "exact:http";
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
    reported_of(&[
        ("app.contract", app),
        ("app.ts", script),
        ("grants.txt", grants),
        ("app.test.contract", tests),
    ])
}

/// As [`reported`], for an app with these files.
pub(super) fn reported_of(files: &[(&str, &str)]) -> Vec<(String, usize, Vec<String>)> {
    reported_with(HTTP, files)
}

/// As [`reported_of`], with this build of `app.ts`.
pub(super) fn reported_with(
    build: AppBuilder,
    files: &[(&str, &str)],
) -> Vec<(String, usize, Vec<String>)> {
    reported_on(None, build, files)
}

/// As [`reported_with`], for one host.
pub(super) fn reported_on(
    host: Option<&str>,
    build: AppBuilder,
    files: &[(&str, &str)],
) -> Vec<(String, usize, Vec<String>)> {
    let outcome = outcome_on(host, build, files);
    let rows = failures(&outcome);
    let reports = outcome.result["tests"].as_array().unwrap();
    // A test that did not run has no failures either.
    let ran = reports.iter().all(|row| row.get("unknown").is_none());
    assert!(ran && !rows.is_empty(), "{:?}", outcome.findings);
    rows.into_iter()
        .zip(reports)
        .map(|((name, failed), row)| (name, row["injected"].as_array().unwrap().len(), failed))
        .collect()
}

/// The whole report of an app with these files, for one host.
pub(super) fn outcome_on(
    host: Option<&str>,
    build: AppBuilder,
    files: &[(&str, &str)],
) -> exact_op::Outcome {
    let dir = Dir::fresh().unwrap();
    for (name, text) in files {
        let path = dir.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let mut request = request(&dir.0, "app.test.contract");
    if let Some(host) = host {
        request.args = [("target", Some(exact_op::Arg::Strings(vec![host.into()])))].into();
    }
    crate::cli::test_with_builder(&request, build)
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

/// The panel's send and the app's send call one function. Native hosts run one at a time.
#[test]
fn a_deferral_holds_the_reply_to_a_request_from_a_script() {
    let rows = run(r#"test "the reply its request matched":
  answer fetch "https://api.example.test/" with 200 "first"
  defer fetch "https://api.example.test/item" method GET
  tap "text"
  answer fetch "https://api.example.test/" with 200 "later"
  clock data
  clock +60000
  expect state reply == none
  expect request GET "https://api.example.test/item"
  release fetch "https://api.example.test/item" method GET
  expect state reply == "first"
  expect state landed == 1
  expect no requests
  expect fetch "https://api.example.test/" times == 1
  expect no failures
test "each request of one function":
  answer fetch "https://api.example.test/item/1" with 200 "a"
  answer fetch "https://api.example.test/item/2" with 200 "b"
  defer fetch "https://api.example.test/item"
  tap "two"
  expect fetch "https://api.example.test/item" times == 1
  release fetch "https://api.example.test/item" times 1
  expect fetch "https://api.example.test/item" times == 2
  expect state reply == none
  release fetch "https://api.example.test/item"
  expect state reply == "ab"
test "a call waits for the function before it":
  answer fetch "https://api.example.test/" with 200 "one"
  defer fetch "https://api.example.test/"
  tap "text"
  answer fetch "https://api.example.test/" with 200 "two"
  tap "panel"
  tap "save"
  expect fetch "https://api.example.test/" times == 1
  release fetch "https://api.example.test/" times 1
  expect state reply == "one"
  expect state landed == 1
  expect fetch "https://api.example.test/" times == 2
  release fetch "https://api.example.test/"
  expect state landed == 2
test "a newer send cancels the request":
  answer fetch "https://api.example.test/" with 200 "one"
  defer fetch "https://api.example.test/"
  tap "text"
  answer fetch "https://api.example.test/" with 200 "two"
  tap "text"
  expect fetch "https://api.example.test/" times == 2
  release fetch "https://api.example.test/" times 1
  expect state reply == "two"
  expect state landed == 1
test "a held failure":
  fail fetch "https://api.example.test/" times 1
  defer fetch "https://api.example.test/"
  tap "text"
  expect tree missing "failed"
  release fetch "https://api.example.test/"
  expect tree has "failed"
  expect no failures
test "both deferrals":
  answer fetch "https://api.example.test/" with 200 "one"
  defer send reply
  defer fetch "https://api.example.test/"
  tap "text"
  release fetch "https://api.example.test/"
  expect state reply == none
  release send reply
  expect state reply == "one"
test "a reload":
  answer fetch "https://api.example.test/" with 200 "one"
  defer fetch "https://api.example.test/"
  tap "text"
  reload
  tap "text"
  expect state reply == "one"
test "held at the end":
  answer fetch "https://api.example.test/" with 200 "one"
  defer fetch "https://api.example.test/"
  tap "text"
test "held nothing":
  answer fetch "https://api.example.test/" with 200 "one"
  defer fetch "https://api.example.test/" method POST
  tap "text"
test "held only a cancelled request":
  answer fetch "https://api.example.test/item" with 200 "one"
  defer fetch "https://api.example.test/item/1"
  burst:
    tap "two"
    tap "text"
  expect state reply == "one"
test "too few":
  answer fetch "https://api.example.test/" with 200 "one"
  defer fetch "https://api.example.test/"
  tap "text"
  tap "text"
  release fetch "https://api.example.test/" times 2
"#);
    assert_eq!(rows.len(), 11, "{rows:?}");
    let refusals = [
        ("held nothing", "held no reply"),
        ("held only a cancelled request", "held no reply"),
        ("too few", "found 1 pending"),
    ];
    for (name, _, failed) in &rows {
        match refusals.iter().find(|(refused, _)| refused == name) {
            None => assert!(failed.is_empty(), "{name}: {failed:?}"),
            Some((_, why)) => {
                assert!(
                    failed.len() == 1 && failed[0].contains(why),
                    "{name}: {failed:?}"
                );
            }
        }
    }
}

#[test]
fn a_deferral_takes_a_reply_that_before_data_held() {
    let rows = run(r#"test "a response":
  before data
  answer fetch "https://api.example.test/item/1" with 200 "a"
  answer fetch "https://api.example.test/item/2" with 200 "b"
  expect state reply == none
  defer fetch "https://api.example.test/item/1"
  tap "two"
  expect fetch "https://api.example.test/" times == 1
  expect state reply == none
  release fetch "https://api.example.test/item/1"
  expect state reply == "ab"
test "a failure":
  before data
  fail fetch "https://api.example.test/item/1" times 1
  expect tree missing "failed"
  defer fetch "https://api.example.test/item/1"
  tap "two"
  expect tree missing "failed"
  release fetch "https://api.example.test/item/1"
  expect tree has "failed"
  expect no failures
"#);
    assert_eq!(rows.len(), 2, "{rows:?}");
    for row in &rows {
        assert!(row.2.is_empty(), "{row:?}");
    }
}

/// `before data` holds the first reply until the last step waits. The second send leaves
/// during that wait.
#[test]
fn a_deferral_counts_the_reply_that_the_last_step_holds() {
    let app = APP
        .replacen(
            "  action land:",
            "  mutation next as shape string\n  action land:",
            1,
        )
        .replacen("landed + 1", "landed + 1\n    send next = load(\"two\")", 1);
    let tests = r#"test "last":
  before data
  answer fetch "https://api.example.test/" with 200 "one"
  defer fetch "https://api.example.test/item/1"
  tap "text"
"#;
    let rows = reported(&app, SCRIPT, "net.fetch https://api.example.test", tests);
    assert!(rows.len() == 1 && rows[0].2.is_empty(), "{rows:?}");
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
    for host in ["127.0.0.1", "localhost", "speaker.local"] {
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
fn a_file_upload_says_where_it_can_be_tested() {
    let upload =
        r#"return "" + fetch(url, { method: "PUT", exactBodyFrom: "app:/tmp/a" }).status;"#;
    let script = SCRIPT.replace("return await fetch(url);", upload);
    let grants = "net.fetch https://api.example.test\nfs.read app:/tmp";
    let test = r#"test "upload":
  answer fetch "https://api.example.test/" with 200 "ok"
  tap "text"
  expect no requests
  expect no failures
"#;
    let rows = reported(APP, &script, grants, test);
    let failed = rows[0].2.join("\n");
    assert!(
        failed.contains("only a file that a `pick` step chose"),
        "{failed}"
    );
    assert!(!failed.contains("expect no requests"), "{failed}");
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
