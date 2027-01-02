//! A function of `app.ts` that loops over a stream of the app's own module.
use std::fs;
use std::path::Path;

/// The failures of each test, or none without the TypeScript tools.
fn failures(app: &Path, suite: &str, target: Option<&str>) -> Option<Vec<Vec<String>>> {
    fs::write(app.join("app.test.contract"), suite).unwrap();
    let mut args = vec!["test".into()];
    if let Some(host) = target {
        args.extend(["--target".into(), host.into()]);
    }
    let out = exact_cli::run(&args, app);
    if exact_js_ts_build::Tools::resolve().is_err() {
        assert!(out.findings[0].message.contains("EXACT_TS_TOOLS_DIR"));
        return None;
    }
    let tests = out.result["tests"]
        .as_array()
        .unwrap_or_else(|| panic!("{target:?}: {:?}", out.findings));
    let words = |test: &serde_json::Value| {
        assert!(test["unknown"].is_null(), "{:?}", out.findings);
        serde_json::from_value(test["failures"].clone())
    };
    let failed: Vec<_> = tests.iter().map(|test| words(test).unwrap()).collect();
    assert_eq!(
        failed.len(),
        suite.matches("test \"").count(),
        "{:?}",
        out.findings
    );
    Some(failed)
}

fn passes(app: &Path, suite: &str) {
    passes_on(app, suite, None);
}

fn passes_on(app: &Path, suite: &str, target: Option<&str>) {
    if let Some(failed) = failures(app, suite, target) {
        assert!(failed.iter().all(Vec::is_empty), "{target:?}: {failed:#?}");
    }
}

const PAGE: &str = r#"routes nav:
  home "/"
type Total = { bytes: number, last: string }
component App:
  state room = "birds"
  state shown = true
  resource size = received(room) when shown as shape Total else empty()
  resource plain = label() as shape string else empty()
  mutation counted as shape number
  action move:
    room = "trees"
  action hide:
    shown = false
  action signOut:
    nav = reset(nav, path("home"))
  action retry:
    refresh size
  action count:
    send counted = whole(room)
  view:
    column:
      text `${size.bytes} ${size.last}` testId="size"
      text (failed(size) ? "failed" : pending(size) ? "waiting" : "current") testId="status"
      text plain testId="plain"
      text (failed(counted) ? "failed" : pending(counted) ? "counting" : `${counted ?? 0}`) testId="counted"
      button "Trees" press=move testId="move"
      button "Hide" press=hide testId="hide"
      button "Retry" press=retry testId="retry"
      button "Sign out" press=signOut testId="reset"
      button "Count" press=count testId="count"
"#;

const MODULE: &str = "type Packet = { room: string, body: bytes }
module:
  stream packets(room: string): Packet lossless(8)
  async name(id: number) -> string
";

const SCRIPT: &str = r#"import { packets } from "local/link";

export async function* received(room: string) {
  let bytes = 0;
  for await (const packet of packets({ room })) {
    bytes += packet.body.length;
    yield { bytes, last: `${packet.room} ${packet.body.join(",")}` };
  }
}

export async function whole(room: string): Promise<number> {
  let bytes = 0;
  for await (const { body } of packets({ room })) bytes += body.length;
  return bytes;
}

export function label(): string {
  return "plain";
}
"#;

fn app(page: &str, script: &str, module: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("modules/link/apple")).unwrap();
    for (name, text) in [
        (
            "app.json",
            r#"{"app":{"id":"dev.exact.link","name":"Link"},"packages":["local/link"]}"#,
        ),
        ("modules/link/apple/Link.swift", ""),
        ("modules/link/module.contract", module),
        ("app.contract", page),
        ("app.ts", script),
    ] {
        fs::write(dir.path().join(name), text).unwrap();
    }
    dir
}

#[test]
fn a_page_shows_each_value_of_a_loop_at_its_time() {
    let dir = app(PAGE, SCRIPT, MODULE);
    let suite = r#"test "Three packets":
  answer events "packets" with [at 0 {"room":"birds","body":"AAEC"}, at 100 {"room":"birds","body":"Aw=="}, at 200 {"room":"birds","body":""}]
  expect text "size" == "3 birds 0,1,2"
  expect text "status" == "current"
  expect text "plain" == "plain"
  clock +99
  expect text "size" == "3 birds 0,1,2"
  clock +1
  expect text "size" == "4 birds 3"
  clock +100
  expect text "size" == "4 birds "
  expect sent packets times == 1
  expect sent packets.0.room == "birds"
  expect no failures
test "The end keeps the last value":
  answer events "packets" with [at 5 {"room":"birds","body":"AAEC"}] close at 6
  expect text "status" == "waiting"
  clock +6
  expect text "size" == "3 birds 0,1,2"
  expect text "status" == "current"
  expect no failures
test "An error that the test gives":
  answer events "packets" with [at 0 {"room":"birds","body":"AA=="}] error at 10
  clock +10
  expect text "size" == "1 birds 0"
  expect text "status" == "failed"
  expect no failures
  answer events "packets" with [at 1 {"room":"birds","body":"AAEC"}]
  tap "retry"
  clock +1
  expect text "size" == "3 birds 0,1,2"
  expect sent packets times == 2
test "A new argument reads the stream again":
  answer events "packets" with [at 0 {"room":"any","body":"AA=="}, at 50 {"room":"any","body":"AA=="}]
  clock +49
  tap "move"
  expect sent packets.0.room == "trees"
  expect text "size" == "1 any 0"
  clock +49
  expect text "size" == "1 any 0"
  clock +1
  expect text "size" == "2 any 0"
  tap "hide"
  clock +1000
  expect sent packets times == 2
test "A function that answers once":
  answer events "packets" with [at 0 {"room":"birds","body":"AAEC"}, at 100 {"room":"birds","body":"Aw=="}] close at 200
  tap "count"
  clock +199
  expect text "counted" == "counting"
  clock +1
  expect text "counted" == "4"
  expect sent packets times == 2
"#;
    passes(dir.path(), suite);
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.link","name":"Link"},"packages":["local/link"],
            "dataActor":{"scope":"session-reset","sources":["received","whole"]}}"#,
    )
    .unwrap();
    let reset = r#"test "A reset discards the old subscription":
  answer events "packets" with [at 0 {"room":"birds","body":"AA=="}, at 10 {"room":"birds","body":"AQ=="}] close at 11
  clock +5
  tap "reset"
  expect sent packets times == 2
  clock +5
  expect text "size" == "1 birds 0"
  clock +5
  expect text "size" == "2 birds 1"
  expect no failures
"#;
    passes(dir.path(), &format!("{suite}{reset}"));
    fs::write(dir.path().join("app.contract"), with_notes(PAGE)).unwrap();
    passes(dir.path(), reset);
}

fn account_settings() -> serde_json::Value {
    serde_json::from_str(include_str!(
        "../../../contract/tests/fixtures/account/app.json"
    ))
    .unwrap()
}

fn with_account_notes(page: &str) -> String {
    let page = page.replace(
        "component App:",
        "component App:\n  resource account = exactAccount() as shape Account",
    );
    with_notes(&format!(
        "  partition account keep-sealed
type Account = {{ state: string, subject: string, error: string }}
{page}"
    ))
}

#[test]
fn signing_in_again_starts_a_fresh_reader_beside_an_account_collection() {
    let page = with_account_notes(
        r#"type AuthOutcome = { ok: bool, code: string, message: string, retryable: bool }
component App:
  resource size = received("birds") when account.state == "signed-in" as shape number else empty()
  mutation saved as shape number
  mutation started as shape AuthOutcome
  mutation ended as shape AuthOutcome
  action save:
    send saved = snapshot()
  action signIn:
    send started = exactSignIn()
  action signOut:
    send ended = exactSignOut()
  view:
    column:
      text `${account.state} ${size}` testId="size"
      text (failed(saved) ? "failed" : pending(saved) ? "pending" : `${saved ?? 0}`) testId="saved"
      button "Save" press=save testId="save"
      button "Sign in" press=signIn testId="login"
      button "Sign out" press=signOut testId="logout"
"#,
    );
    let received = r#"import { packets } from "local/link";

let bytes = 0;
export function snapshot() { return bytes; }

export async function* received(room: string) {
  for await (const packet of packets({ room })) {
    bytes += packet.body.length;
    yield bytes;
  }
}
"#;
    let dir = app(&page, received, MODULE);
    let mut settings = account_settings();
    settings["packages"] = serde_json::json!(["local/link"]);
    settings["dataActor"] =
        serde_json::json!({"scope":"session-reset","sources":["received","snapshot"]});
    fs::write(dir.path().join("app.json"), settings.to_string()).unwrap();
    passes(
        dir.path(),
        r#"test "A new login gets a new subscription":
  answer events "packets" with [at 0 {"room":"birds","body":"AA=="}, at 10 {"room":"birds","body":"AQ=="}]
  answer call "exactSignIn" with {"ok":true,"code":"signed_in","message":"","retryable":false}
  tap "login"
  expect text "size" == "signed-in 1"
  clock +5
  tap "logout"
  expect text "size" == "signed-out 0"
  tap "login"
  expect sent packets times == 2
  clock +5
  expect text "size" == "signed-in 1"
  clock +5
  expect text "size" == "signed-in 2"
  expect no failures
test "A held byte count cannot reach the next login":
  answer events "packets" with [at 0 {"room":"birds","body":"AAEC"}]
  answer call "exactSignIn" with {"ok":true,"code":"signed_in","message":"","retryable":false}
  tap "login"
  expect text "size" == "signed-in 3"
  defer send saved
  tap "save"
  expect text "saved" == "pending"
  tap "logout"
  answer events "packets" with [at 0 {"room":"birds","body":"AA=="}]
  tap "login"
  release send saved
  expect text "saved" == "failed"
  expect state saved == none
  tap "save"
  expect text "saved" == "1"
test "Reading the account again keeps the byte count until the subject changes":
  answer events "packets" with [at 0 {"room":"birds","body":"AA=="}, at 10 {"room":"birds","body":"AQ=="}]
  answer call "exactSignIn" with {"ok":false,"code":"cancelled","message":"","retryable":false}
  answer call "exactAccount" with {"state":"signed-in","subject":"a","error":""}
  expect text "size" == "signed-in 1"
  clock +5
  tap "login"
  expect sent packets times == 1
  clock +5
  expect text "size" == "signed-in 2"
  answer call "exactAccount" with {"state":"signed-in","subject":"b","error":""}
  tap "login"
  expect sent packets times == 2
  expect text "size" == "signed-in 1"
  expect no failures
"#,
    );

    let keyed = page.replace(r#"received("birds")"#, "received(account.subject)");
    fs::write(dir.path().join("app.contract"), keyed).unwrap();
    passes(
        dir.path(),
        r#"test "Wait for the new subject before subscribing again":
  answer events "packets" with [at 0 {"room":"any","body":"AA=="}]
  answer call "exactAccount" with {"state":"signed-in","subject":"a","error":""}
  answer call "exactSignIn" with {"ok":true,"code":"signed_in","message":"","retryable":false}
  expect sent packets.0.room == "a"
  answer call "exactAccount" with {"state":"signed-in","subject":"b","error":""}
  defer call "exactAccount"
  tap "login"
  expect sent packets times == 1
  release call "exactAccount"
  expect sent packets times == 2
  expect sent packets.0.room == "b"
  expect text "size" == "signed-in 1"
  expect no failures
"#,
    );
}

/// A reader of the shared session goes on in a turn that another call or a timer began.
#[test]
fn readers_of_a_shared_session_keep_their_streams_across_turns() {
    let page = r#"component App:
  state shown = true
  resource notes = received("notes") when shown as shape number else empty()
  resource tasks = received("tasks") as shape number else empty()
  mutation poked as shape number
  action poke:
    send poked = touch()
  action hide:
    shown = false
  view:
    column:
      text `${notes} ${tasks} ${failed(notes) || failed(tasks)}` testId="read"
      text `${poked ?? 0}` testId="poked"
      button "Poke" press=poke testId="poke"
      button "Hide" press=hide testId="hide"
"#;
    let script = r#"import { packets } from "local/link";

const sleep = () => new Promise<void>((resolve) => setTimeout(resolve, 10));
let ready: Promise<void> | undefined;

export async function* received(room: string) {
  await (ready ??= sleep());
  for (;;) {
    try {
      for await (const { body } of packets({ room })) {
        yield body[0];
        await sleep();
      }
      return;
    } catch {
      await sleep();
    }
  }
}

export function touch(): number {
  return 1;
}
"#;
    let dir = app(page, script, MODULE);
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.link","name":"Link"},"packages":["local/link"],
            "dataActor":{"scope":"session-reset","sources":["received","touch"]}}"#,
    )
    .unwrap();
    let suite = r#"test "each reader goes on after a timer":
  answer events "packets" with [at 0 {"room":"any","body":"AQ=="}, at 20 {"room":"any","body":"Ag=="}, at 40 {"room":"any","body":"Aw=="}]
  tap "poke"
  expect text "poked" == "1"
  clock +10
  expect text "read" == "1 1 false"
  expect sent packets times == 2
  clock +20
  expect text "read" == "2 2 false"
  tap "hide"
  clock +20
  expect text "read" == "0 3 false"
  expect sent packets times == 2
  expect no failures
test "each reader subscribes again after an error":
  answer events "packets" with [at 0 {"room":"any","body":"AQ=="}] error at 15
  tap "poke"
  clock +10
  expect text "read" == "1 1 false"
  answer events "packets" with [at 0 {"room":"any","body":"Bw=="}]
  clock +30
  expect text "read" == "7 7 false"
  expect sent packets times == 4
  expect no failures
"#;
    passes(dir.path(), suite);
    // Now each reader opens its stream in its own turn, and the other one began last.
    let script = script.replace("  await (ready ??= sleep());\n", "");
    fs::write(dir.path().join("app.ts"), script).unwrap();
    let suite = r#"test "a timer lets both readers go on":
  answer events "packets" with [at 0 {"room":"any","body":"AQ=="}, at 20 {"room":"any","body":"Ag=="}]
  expect text "read" == "1 1 false"
  clock +20
  expect text "read" == "2 2 false"
  expect no failures
"#;
    passes(dir.path(), suite);
}

/// One call reads two streams at once, and a function outside `dataActor` shows each value too.
#[test]
fn a_shared_session_reads_two_streams_beside_an_ordinary_reader() {
    let page = r#"component App:
  resource both = pair() as shape number else empty()
  resource alone = single() as shape number else empty()
  view:
    column:
      text `${both} ${alone} ${failed(both) || failed(alone)}` testId="read"
"#;
    let script = r#"import { packets } from "local/link";

async function total(room: string): Promise<number> {
  let bytes = 0;
  for await (const { body } of packets({ room })) bytes += body.length;
  return bytes;
}

export async function* pair() {
  const notes = total("notes");
  const tasks = new Promise<number>((resolve, reject) => {
    setTimeout(() => total("tasks").then(resolve, reject), 10);
  });
  yield (await notes) + (await tasks);
}

export async function* single() {
  for await (const { body } of packets({ room: "alone" })) yield body.length;
}
"#;
    let dir = app(page, script, MODULE);
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.link","name":"Link"},"packages":["local/link"],
            "dataActor":{"scope":"session-reset","sources":["pair"]}}"#,
    )
    .unwrap();
    let suite = r#"test "a timer opens the second stream":
  answer events "packets" with [at 0 {"room":"any","body":"AAEC"}] close at 20
  expect text "read" == "0 3 false"
  clock +30
  expect text "read" == "6 3 false"
  expect sent packets times == 3
  expect no failures
"#;
    for target in [None, Some("ios"), Some("macos")] {
        passes_on(dir.path(), suite, target);
    }
    fs::write(dir.path().join("app.contract"), with_notes(page)).unwrap();
    passes(dir.path(), suite);
    passes_on(dir.path(), suite, Some("macos"));
}

fn with_notes(page: &str) -> String {
    format!(
        r#"type Note = {{ id: string, title: string }}
collection notes: Note key id origin:
  order (id)
{page}      list virtualized=true height=96 estimated-item-height=48:
        for n in notes:
          row height=48:
            text n.title
"#
    )
}

fn block(text: &str, language: &str) -> String {
    let (_, rest) = text
        .split_once(&format!("```{language}\n"))
        .unwrap_or_else(|| panic!("Missing {language} block in the example"));
    rest.split_once("```").unwrap().0.to_owned()
}

#[test]
fn the_workspace_example_runs_with_test_events_and_no_native_provider() {
    let guide = include_str!("../../../docs/site/pages/typescript.md");
    let section = guide.split_once("## Wait for a promise\n").unwrap().1;
    let section = section.split("\n## ").next().unwrap();
    // The example starts at its `app.json`, below a shorter one about presses.
    let example = &section[section.find("```json\n").unwrap()..];
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::create_dir_all(app.join("modules/workspace")).unwrap();
    let page = block(example, "contract");
    let suite = block(example, "contract-test");
    let manifest = block(example, "json");
    fs::write(app.join("app.json"), &manifest).unwrap();
    fs::write(
        app.join("modules/workspace/module.contract"),
        block(example, "text"),
    )
    .unwrap();
    fs::write(app.join("app.ts"), block(example, "ts")).unwrap();
    fs::write(app.join("app.contract"), &page).unwrap();
    for target in ["ios", "macos"] {
        passes_on(app, &suite, Some(target));
    }
    fs::write(app.join("app.contract"), with_notes(&page)).unwrap();
    passes(app, &suite);

    let mut settings: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    settings["auth"] = account_settings()["auth"].take();
    fs::write(app.join("app.json"), settings.to_string()).unwrap();
    // Inspect the latest subscription for each reader without assuming which starts first.
    let page = page.replace(
        "  view:",
        "  action reread:
    refresh latest
  action previewAgain:
    refresh first
  view:",
    );
    let page = with_account_notes(&format!(
        r#"{page}      button "Reread" press=reread testId="notes"
      button "Preview" press=previewAgain testId="preview"
"#
    ));
    fs::write(app.join("app.contract"), page).unwrap();
    let suite = format!(
        r#"answer call "exactAccount" with {{"state":"signed-in","subject":"notes","error":""}}
{suite}  tap "notes"
  expect sent frames.0.workspace == "notes"
  tap "preview"
  expect sent frames.0.workspace == "preview"
"#
    );
    passes(app, &suite);
}

#[test]
fn the_guides_examples_pass() {
    let guide = include_str!("../../../modules/AUTHORING.md");
    let section = |heading: &str| guide.split_once(&format!("### {heading}\n")).unwrap().1;
    let example = section("Show each value while the loop runs");
    let page = block(example, "contract");
    let script = block(example, "ts");
    let module = block(section("Read a stream in `app.ts`"), "text");
    let dir = app(&page, &script, &module);
    let suite = block(example, "contract-test");
    passes(dir.path(), &suite);
    fs::write(dir.path().join("app.json"), block(example, "json")).unwrap();
    passes(dir.path(), &suite);
    let collection = with_notes(&page);
    let collected = app(&collection, &script, &module);
    passes(collected.path(), &suite);
    for target in ["ios", "macos"] {
        passes_on(collected.path(), &suite, Some(target));
    }

    let rows = section("Follow a stream in each row");
    let keyed = app(&block(rows, "contract"), &script, &module);
    passes(keyed.path(), &block(rows, "contract-test"));

    let pages = rows.split_once("**Keep each page live.**").unwrap().1;
    let snapshot = pages
        .split_once("**Save a snapshot in a device collection.**")
        .unwrap()
        .1;
    let script = block(pages, "ts");
    for example in [pages, snapshot] {
        let paged = app(&block(example, "contract"), &script, &module);
        passes(paged.path(), &block(example, "contract-test"));
    }
}

#[test]
fn a_loop_names_what_the_test_or_the_function_got_wrong() {
    let dir = app(
        PAGE,
        &SCRIPT.replace("let bytes = 0;\n  for await (const packet", "let bytes = 0;\n  while (room === \"trees\") yield { bytes, last: \"\" };\n  for await (const packet"),
        MODULE,
    );
    let suite = r#"test "a value of another type":
  answer events "packets" with [at 0 {"room":7,"body":"AA=="}]
  expect text "plain" == "plain"
test "a name of no stream":
  answer events "size" with []
  expect text "plain" == "plain"
test "a generator without a wait":
  tap "move"
  expect text "plain" == "plain"
"#;
    let Some(failed) = failures(dir.path(), suite, None) else {
        return;
    };
    for (failed, expected) in failed.iter().zip([
        "`answer events \"packets\"` gives",
        "the name of the stream that app.ts reads",
        "goes on without end while the clock stands still",
    ]) {
        assert!(
            failed.iter().any(|why| why.contains(expected)),
            "{failed:?}"
        );
    }
}

/// Yields the packets of its own room from a stream that carries those of every room.
const ROOM: &str = r#"import { packets } from "local/link";

export async function* heard(room: string) {
  let count = 0;
  for await (const packet of packets({ room })) {
    if (packet.room === room) yield `${room}${packet.body[0]}/${++count}`;
  }
}
"#;

#[test]
fn each_key_follows_its_own_iterator() {
    let page = r#"routes nav:
  home "/"
component App:
  state rooms = ["a", "b", "c"]
  resource last = heard(room) for room in rooms key=room as shape string
  action drop:
    rooms = ["c", "a"]
  action back:
    rooms = ["c", "a", "b"]
  action again:
    refresh last
  action restart:
    nav = reset(nav, path("home"))
  view:
    column:
      text `${last.join(" ")} ${pending(last)} ${failed(last)} ${current(last)}` testId="last"
      button "Drop" press=drop testId="drop"
      button "Back" press=back testId="back"
      button "Again" press=again testId="again"
      button "Restart" press=restart testId="restart"
"#;
    let dir = app(page, ROOM, MODULE);
    passes(
        dir.path(),
        r#"answer events "packets" with [at 10 {"room":"c","body":"AQ=="}, at 20 {"room":"a","body":"AQ=="}, at 30 {"room":"b","body":"AQ=="}, at 40 {"room":"b","body":"Ag=="}, at 50 {"room":"c","body":"Ag=="}, at 60 {"room":"a","body":"Ag=="}]
test "a value replaces that of its key alone":
  expect text "last" == "   true false false"
  clock +10
  expect text "last" == "  c1/1 true false false"
  clock +20
  expect text "last" == "a1/1 b1/1 c1/1 false false true"
  clock +10
  expect text "last" == "a1/1 b2/2 c1/1 false false true"
  clock +20
  expect text "last" == "a2/2 b2/2 c2/2 false false true"
  expect sent packets times == 3
  expect no failures
test "a key that leaves the list ends its iterator":
  clock +30
  tap "drop"
  expect text "last" == "c1/1 a1/1 false false true"
  clock +30
  expect text "last" == "c2/2 a2/2 false false true"
  tap "back"
  expect text "last" == "c2/2 a2/2  true false false"
  clock +40
  expect text "last" == "c2/2 a2/2 b2/2 false false true"
  expect sent packets times == 4
  expect no failures
test "a failed stream leaves the other keys alone":
  clock +30
  tap "drop"
  answer events "packets" with [at 5 {"room":"b","body":"Bw=="}] error at 6
  tap "back"
  clock +5
  expect text "last" == "c1/1 a1/1 b7/1 false false true"
  clock +1
  expect text "last" == "c1/1 a1/1 b7/1 false true false"
  clock +24
  expect text "last" == "c2/2 a2/2 b7/1 false true false"
  expect no failures
test "a refresh starts every iterator again":
  clock +45
  expect text "last" == "a1/1 b2/2 c1/1 false false true"
  tap "again"
  expect sent packets times == 6
  clock +40
  expect text "last" == "a1/1 b2/2 c1/1 false false true"
  clock +20
  expect text "last" == "a2/2 b2/2 c2/2 false false true"
test "a reset forgets every value and starts again":
  clock +45
  tap "restart"
  expect text "last" == "   true false false"
  clock +30
  expect text "last" == "a1/1 b1/1 c1/1 false false true"
  expect sent packets times == 6
  expect no failures
"#,
    );
}

#[test]
fn each_row_component_follows_its_own_iterator() {
    let page = r#"component App:
  state rooms = ["a", "b"]
  action drop:
    rooms = ["b"]
  view:
    column:
      button "Drop" press=drop testId="drop"
      for room in rooms key=room:
        Room(room)
component Room:
  props:
    room: string
  resource last = heard(room) as shape string else empty()
  view:
    text last testId=`room-${room}`
"#;
    passes(
        app(page, ROOM, MODULE).path(),
        r#"test "rows":
  answer events "packets" with [at 10 {"room":"b","body":"AQ=="}, at 20 {"room":"a","body":"AQ=="}, at 30 {"room":"b","body":"Ag=="}]
  clock +10
  expect text "room-a" == ""
  expect text "room-b" == "b1/1"
  clock +10
  expect text "room-a" == "a1/1"
  tap "drop"
  clock +10
  expect text "room-b" == "b2/2"
  expect sent packets times == 2
  expect no failures
"#,
    );
}

#[test]
fn each_screen_follows_its_own_iterator() {
    let page = r#"routes nav:
  home "/" Home
  room "/room/:name" Room
  notfound Home
component App:
  action open(name: string):
    nav = push(nav, path("room", name))
  action leave:
    nav = back(nav)
  view:
    column:
      button "A" press=open("a") testId="a"
      button "B" press=open("b") testId="b"
      button "Back" press=leave testId="back"
      outlet
component Home:
  view:
    text "Home"
component Room:
  props:
    name: string
  resource last = heard(name) as shape string else empty()
  view:
    text `${last} ${pending(last)}` testId="room"
"#;
    passes(
        app(page, ROOM, MODULE).path(),
        r#"answer events "packets" with [at 10 {"room":"a","body":"AQ=="}, at 20 {"room":"b","body":"AQ=="}, at 30 {"room":"a","body":"Ag=="}]
test "a covered screen goes on":
  tap "a"
  expect text "room" == " true"
  clock +10
  expect text "room" == "a1/1 false"
  tap "b"
  expect text "room" == " true"
  clock +20
  expect text "room" == "b1/1 false"
  tap "back"
  expect text "room" == "a2/2 false"
  expect sent packets times == 2
  expect no failures
test "a screen that is left before its first value":
  tap "b"
  tap "back"
  clock +100
  tap "b"
  expect text "room" == " true"
  clock +20
  expect text "room" == "b1/1 false"
  expect sent packets times == 2
  expect no failures
"#,
    );
}

/// A mutation needs one answer even when the same script can stream to a resource.
#[test]
fn only_a_resource_takes_the_values_of_a_function() {
    let paged = "type Page = { rows: number[], next: string? }
component App:
  resource size = received(cursor)
    pages cursor: string
    next page => page.next
    limit 3
    as shape Page
  view:
    text `${size.length}`
";
    let pages = "export async function* received(cursor: string | null) {
  yield { rows: [1], next: null };
}
export async function size(): Promise<number> {
  for await (const { body } of packets({ room: \"birds\" })) return body.length;
  return 0;
}
";
    let row = "component App:
  state rooms = [\"birds\", \"trees\"]
  view:
    column:
      for room in rooms key=room:
        Room(room)
component Room:
  props:
    room: string
  resource size = received(room) as shape number else empty()
  view:
    text `${size}`
";
    let sent = "component App:
  mutation size as shape number
  action count:
    send size = received(\"birds\")
  view:
    button \"Count\" press=count testId=\"count\"
";
    let once = "component App:
  resource size = received(\"birds\") as shape number else empty()
  view:
    text `${size}`
";
    let reads = r#"import { packets } from "local/link";
export async function* received(room: string) {
  for await (const { body } of packets({ room })) yield body.length;
}
"#;
    let alone = "export async function* received(room: string) { yield room.length; }\n";
    for (page, script, accepted) in [
        (once, reads, true),
        (once, alone, false),
        (row, reads, true),
        (sent, reads, false),
        (
            paged,
            &format!("import {{ packets }} from \"local/link\";\n{pages}"),
            true,
        ),
    ] {
        let dir = app(page, script, MODULE);
        fs::create_dir_all(dir.path().join("modules/link/linux")).unwrap();
        fs::write(dir.path().join("modules/link/linux/app.rs"), r#"#[derive(Default)]
struct Link;
exact_app::export!(Link: packets, name);
impl Link {
    async fn packets(&self, _: exact_types::PacketsOptions, out: exact_app::EveryStream<exact_types::Packet>) -> Result<(), exact_app::Error> {
        out.close();
        Ok(())
    }
    async fn name(&self, _: exact_types::NameOptions) -> Result<String, exact_app::Error> {
        Ok(String::new())
    }
}
"#).unwrap();
        let out = exact_cli::run(&["check".into(), "linux".into()], dir.path());
        if exact_js_ts_build::Tools::resolve().is_err() {
            return;
        }
        let refused = "an app.ts that reads a module's stream";
        let found = out.findings.iter().any(|f| f.message.contains(refused));
        assert_eq!(found, !accepted, "{page}{script}{:?}", out.findings);
    }
    // A cast hides the iterator from TypeScript.
    let cast = reads.replace("export async function* received", "async function* loop")
        + "export const received = (room: string) => loop(room) as unknown as Promise<number>;\n";
    let suite = "test \"one answer\":
  answer events \"packets\" with [at 0 {\"room\":\"birds\",\"body\":\"AA==\"}]
  tap \"count\"
  expect no failures
";
    let failed = failures(app(sent, &cast, MODULE).path(), suite, None).unwrap();
    assert!(
        failed[0][0].contains("Only a resource can show each value"),
        "{failed:?}"
    );
}

#[test]
fn every_function_beside_a_stream_reads_the_date_of_the_test() {
    let page = r#"component App:
  resource seen = dated() as shape string else empty()
  mutation plain as shape string
  action look:
    send plain = stamp()
  view:
    column:
      text seen testId="seen"
      text (plain ?? "") testId="plain"
      button "Look" press=look testId="look"
"#;
    let script = r#"import { packets } from "local/link";

export const grants = `clock`;

export function stamp(): string {
  return `${Date.now()} ${new Date().getHours()}`;
}

export async function* dated() {
  for await (const _ of packets({ room: "birds" })) yield stamp();
}
"#;
    let dir = app(page, script, MODULE);
    let suite = r#"test "The date at each packet":
  epoch "2026-03-08T06:59:59Z"
  time-zone "America/New_York"
  answer events "packets" with [at 0 {"room":"birds","body":"AA=="}, at 1000 {"room":"birds","body":"AQ=="}]
  tap "look"
  expect text "plain" == "1772953199000 1"
  expect text "seen" == "1772953199000 1"
  clock +1500
  expect text "seen" == "1772953200000 3"
  tap "look"
  expect text "plain" == "1772953200500 3"
"#;
    passes(dir.path(), suite);
}

/// Each call of an app with a stream of its own has an engine of its own.
#[test]
fn a_failed_test_reports_the_console_of_a_loop() {
    let script = r#"import { packets } from "local/link";
export async function* received(room: string) {
  console.log("open", room);
  for await (const packet of packets({ room })) {
    console.log("got", packet.body.length);
    yield { bytes: packet.body.length, last: packet.room };
  }
}
export async function whole(room: string): Promise<number> {
  console.warn("whole", room);
  throw new Error("no");
}
export function label(): string {
  return "plain";
}
"#;
    let dir = app(PAGE, script, MODULE);
    let suite = r#"test "Two packets":
  answer events "packets" with [at 0 {"room":"birds","body":"AAEC"}, at 100 {"room":"birds","body":"Aw=="}]
  clock +100
  tap "count"
  expect text "counted" == "3"
"#;
    if failures(dir.path(), suite, None).is_none() {
        return;
    }
    let out = exact_cli::run(&["test".into()], dir.path());
    assert_eq!(
        out.result["tests"][0]["console"],
        serde_json::json!([
            "[log] open birds",
            "[log] got 3",
            "[log] got 1",
            "[warn] whole birds"
        ])
    );
}
