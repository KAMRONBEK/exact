//! The session actor of `app.ts`: the functions that `dataActor` names share one module.
use super::script_http_tests::{reported_of, reported_with, HTTP};
use super::{request, Dir};

const MANIFEST: &str = r#"{"app":{"id":"dev.exact.notes","name":"Notes"},
  "dataActor":{"scope":"session-reset","sources":["addNote","notes","session","both","trio","half","joined","many"]}}"#;

const APP: &str = r#"routes nav:
  home "/" Home
  notfound Home

component App:
  resource list = notes() as shape string else empty()
  mutation saved as shape number refreshes list
  mutation token as shape string
  mutation other as shape string
  mutation plain as shape string
  mutation guest as shape string then signOut
  action add:
    send saved = addNote("Milk")
  action spill:
    send saved = addNote("Salt")
  action login:
    send token = session("a")
  action join:
    send other = session("b")
  action crash:
    send token = session("crash")
  action follow:
    send other = session("follow")
  action pair:
    send token = both("one", "two")
  action trio:
    send token = trio()
  action second:
    send other = half()
  action shared:
    send other = joined()
  action nine:
    send token = many()
  action leave:
    send guest = session("g")
  action load:
    send plain = plainly()
  action signOut:
    nav = reset(nav, path("home"))
  action change:
    nav = reset(nav, path("home"))
    send token = session("c")
  view:
    column:
      button("Add", press=add, testId="add")
      button("Spill", press=spill, testId="spill")
      button("Login", press=login, testId="login")
      button("Join", press=join, testId="join")
      button("Crash", press=crash, testId="crash")
      button("Follow", press=follow, testId="follow")
      button("Pair", press=pair, testId="pair")
      button("Trio", press=trio, testId="trio")
      button("Second", press=second, testId="second")
      button("Shared", press=shared, testId="shared")
      button("Nine", press=nine, testId="nine")
      button("Load", press=load, testId="load")
      button("Leave", press=leave, testId="leave")
      button("Sign out", press=signOut, testId="signOut")
      button("Change", press=change, testId="change")
      if failed(token):
        text "Signed out" testId="failed"
      if failed(other):
        text "Not joined" testId="notJoined"
      outlet

component Home:
  view:
    text "Home"
"#;

const SCRIPT: &str = r#"import { fetch } from "exact:http";
const url = "https://api.example.test";
const store = [];
let refresh, count = 0;
function addNote(text) {
  if (text === "Salt") Promise.reject(new Error("nobody waits"));
  return store.push(text);
}
function notes() { return store.join(", "); }
async function rotate() {
  const reply = await fetch(url + "/session", { method: "POST" });
  if (reply.status === 401) throw new Error("signed out");
  return reply.status + "/" + ++count;
}
async function session(who) {
  refresh ??= rotate().finally(() => { refresh = undefined; });
  const token = await refresh;
  if (who === "crash") throw new Error("a fault of the app");
  if (who === "follow") {
    const { status } = await fetch(url + "/profile", {});
    if (status !== 200) throw new Error("no profile");
  }
  return who + token;
}
const status = async (path) => (await fetch(url + path, {})).status;
let pair, last;
async function pairs(a, b, ...rest) {
  const all = await Promise.all([status("/" + a), (last = status("/" + b)), ...rest.map(status)]);
  if (all.includes(500)) throw new Error("not both");
  return all.join("/");
}
function both(a, b) { return (pair = pairs(a, b)); }
function trio() { return pairs("one", "two", "/three"); }
function joined() { return pair; }
async function half() {
  await last;
  throw new Error("a fault of the app");
}
async function many() {
  const all = [];
  for (let i = 0; i < 9; i++) all.push(status("/many").catch((e) => e.message));
  return (await Promise.all(all)).join("/");
}
async function plainly() {
  return (await fetch(url + "/plain", {})).status + "/" + store.length;
}
export { addNote, notes, session, both, trio, half, joined, many, plainly };
"#;

fn run(tests: &str) -> Vec<(String, usize, Vec<String>)> {
    reported_of(&[
        ("app.json", MANIFEST),
        ("app.contract", APP),
        ("app.ts", SCRIPT),
        ("grants.txt", "net.fetch https://api.example.test"),
        ("app.test.contract", tests),
    ])
}

fn passes(tests: &str, count: usize) {
    let rows = run(tests);
    assert_eq!(rows.len(), count, "{rows:?}");
    for row in &rows {
        assert!(row.2.is_empty(), "{row:?}");
    }
}

#[test]
fn the_sources_of_an_actor_share_their_module() {
    passes(
        r#"test "between calls":
  answer fetch "https://api.example.test/plain" with 200 "ok"
  expect state list == ""
  tap "add"
  expect state list == "Milk"
  tap "add"
  expect state list == "Milk, Milk"
  tap "load"
  expect state plain == "200/0"
  expect no failures
test "not between tests":
  expect state list == ""
test "not across a reload":
  answer fetch "https://api.example.test/session" with 200 "ok"
  defer fetch "https://api.example.test/session"
  tap "add"
  tap "login"
  expect state list == "Milk"
  reload
  expect state list == ""
  expect state token == none
  tap "join"
  expect state other == "b200/1"
  expect fetch "https://api.example.test/session" times == 2
  expect state token == none
"#,
        3,
    );
}

#[test]
fn a_request_belongs_to_the_actor_and_not_to_its_caller() {
    passes(
        r#"test "two callers":
  answer fetch "https://api.example.test/session" with 200 "ok"
  defer fetch "https://api.example.test/session"
  tap "login"
  tap "join"
  tap "add"
  expect state list == "Milk"
  expect state token == none
  expect fetch "https://api.example.test/session" times == 1
  release fetch "https://api.example.test/session"
  expect state token == "a200/1"
  expect state other == "b200/1"
  expect no failures
test "a cancelled caller":
  answer fetch "https://api.example.test/session" with 200 "ok"
  defer fetch "https://api.example.test/session"
  tap "login"
  tap "login"
  tap "join"
  answer fetch "https://api.example.test/session" with 500 "later"
  release fetch "https://api.example.test/session"
  expect state token == "a200/1"
  expect state other == "b200/1"
  expect fetch "https://api.example.test/session" times == 1
test "a refused refresh":
  answer fetch "https://api.example.test/session" with 401 "no"
  defer fetch "https://api.example.test/session"
  tap "login"
  tap "join"
  release fetch "https://api.example.test/session"
  expect tree has "failed"
  expect tree has "notJoined"
  expect no failures
test "a lost connection":
  fail fetch "https://api.example.test/session" times 1
  tap "login"
  expect tree has "failed"
  expect fetch "https://api.example.test/session" times == 1
"#,
        4,
    );
}

#[test]
fn a_reset_of_navigation_ends_the_actor() {
    passes(
        r#"test "with a request out":
  answer fetch "https://api.example.test/session" with 200 "ok"
  defer fetch "https://api.example.test/session"
  tap "add"
  tap "login"
  tap "signOut"
  expect tree has "failed"
  release fetch "https://api.example.test/session"
  expect state token == none
  tap "login"
  expect state token == "a200/1"
  expect fetch "https://api.example.test/session" times == 2
  tap "add"
  expect state list == "Milk"
test "an answer that comes with the reset":
  answer fetch "https://api.example.test/session" with 200 "ok"
  defer fetch "https://api.example.test/session"
  tap "leave"
  tap "join"
  release fetch "https://api.example.test/session"
  expect state guest == "g200/1"
  expect tree has "notJoined"
test "a held answer":
  answer fetch "https://api.example.test/session" with 200 "ok"
  defer send token
  tap "login"
  tap "signOut"
  release send token
  expect tree has "failed"
  expect state token == none
test "a held answer without a reset":
  answer fetch "https://api.example.test/session" with 200 "ok"
  defer send token
  tap "login"
  release send token
  expect state token == "a200/1"
test "a call that had not started":
  answer fetch "https://api.example.test/plain" with 200 "ok"
  defer fetch "https://api.example.test/plain"
  tap "load"
  tap "add"
  tap "signOut"
  release fetch "https://api.example.test/plain"
  expect state plain == "200/0"
  expect state saved == none
  tap "add"
  expect state list == "Milk"
test "sent with the reset":
  answer fetch "https://api.example.test/session" with 200 "ok"
  tap "login"
  tap "login"
  expect state token == "a200/2"
  tap "change"
  expect state token == "c200/1"
test "sent with the reset while another function waits":
  answer fetch "https://api.example.test/" with 200 "ok"
  defer fetch "https://api.example.test/plain"
  tap "add"
  tap "load"
  tap "change"
  release fetch "https://api.example.test/plain"
  expect state token == "c200/1"
  tap "add"
  expect state list == "Milk"
"#,
        7,
    );
}

#[test]
fn another_function_keeps_the_actor_waiting() {
    passes(
        r#"test "its reply first":
  answer fetch "https://api.example.test/" with 200 "ok"
  defer fetch "https://api.example.test/"
  tap "login"
  tap "load"
  expect fetch "https://api.example.test/" times == 2
  release fetch "https://api.example.test/" times 1
  expect state token == none
  tap "add"
  expect state list == ""
  release fetch "https://api.example.test/" times 1
  expect state plain == "200/0"
  expect state token == "a200/1"
  expect state list == "Milk"
test "the other reply first":
  answer fetch "https://api.example.test/" with 200 "ok"
  defer fetch "https://api.example.test/session"
  defer fetch "https://api.example.test/plain"
  tap "login"
  tap "load"
  release fetch "https://api.example.test/plain"
  expect state plain == "200/0"
  expect state token == none
  release fetch "https://api.example.test/session"
  expect state token == "a200/1"
"#,
        2,
    );
}

#[test]
fn a_missing_request_names_an_error_that_belongs_to_no_call() {
    let rows = run(r#"test "a rejection":
  tap "spill"
  expect state list == "Salt"
  expect fetch "https://api.example.test/" times == 1
"#);
    let [failure] = rows[0].2.as_slice() else {
        panic!("{rows:?}");
    };
    assert!(failure.contains("nobody waits"), "{failure}");
}

#[test]
fn an_opened_session_refuses_an_actor() {
    let app = Dir::fresh().unwrap();
    for (name, text) in [
        ("app.json", MANIFEST),
        ("app.contract", APP),
        ("app.ts", SCRIPT),
        ("grants.txt", "net.fetch https://api.example.test"),
    ] {
        std::fs::write(app.0.join(name), text).unwrap();
    }
    let session = crate::default_dir(&app.0).unwrap();
    let carriers = crate::AppCarriers::with_builder(crate::built_carrier(), HTTP);
    let started = crate::start_app_verifying(&session, &app.0, Default::default(), carriers, None);
    let why = started.err().expect("the session starts");
    assert!(
        why.contains("dataActor") && why.contains("Run `exact test`"),
        "{why}"
    );
}

#[test]
fn a_refused_request_excuses_only_the_calls_it_settled() {
    let rows = run(r#"test "a fault beside it":
  answer fetch "https://api.example.test/session" with 200 "ok"
  answer fetch "https://api.example.test/profile" with 500 "no"
  defer fetch "https://api.example.test/session"
  tap "crash"
  tap "follow"
  release fetch "https://api.example.test/session"
  expect tree has "failed"
  expect tree has "notJoined"
  expect no failures
"#);
    let [failure] = rows[0].2.as_slice() else {
        panic!("{rows:?}");
    };
    assert!(failure.contains("a fault of the app"), "{failure}");
}

#[test]
fn an_actor_without_imports_gets_the_build_of_a_device() {
    let app = Dir::fresh().unwrap();
    for (name, text) in [
        (
            "app.json",
            r#"{"app":{"id":"dev.exact.count","name":"Count"},
  "dataActor":{"scope":"session-reset","sources":["count"]}}"#,
        ),
        (
            "app.contract",
            "component App:\n  resource a = count() as shape number else empty()\n  view:\n    text \"Hello\"\n",
        ),
        ("app.ts", "let n = 0; export function count() { return ++n; }"),
        ("app.test.contract", "test \"opens\":\n  expect state a == 1\n"),
    ] {
        std::fs::write(app.0.join(name), text).unwrap();
    }
    let build = crate::cli::AppBuilder {
        typescript: |input| Err(format!("built for {:?}", input.actor)),
        ..HTTP
    };
    let outcome = crate::cli::test_with_builder(&request(&app.0, "app.test.contract"), build);
    let found = format!("{:?}", outcome.findings);
    assert!(
        found.contains("built for") && found.contains("count"),
        "{found}"
    );
}

#[test]
fn a_module_answers_the_actor_after_the_calls_sent_with_it() {
    // After its import, what the TypeScript build makes of an awaited call.
    let build = crate::cli::AppBuilder {
        typescript: |input| {
            let source = std::fs::read_to_string(input.app.join("app.ts")).unwrap();
            let (_, body) = source.split_once('\n').unwrap();
            let module = exact_js_ibex_compile::compile_module("app.ts", body);
            module.map(|m| m.bytes).map_err(|e| e.to_string())
        },
        ..HTTP
    };
    let files = [
        (
            "app.json",
            r#"{"app":{"id":"dev.exact.scan","name":"Scan"},"packages":["local/item-code"],
  "dataActor":{"scope":"session-reset","sources":["scan","seen"]}}"#,
        ),
        (
            "modules/item-code/module.contract",
            "module:\n  async normalize() -> string\n",
        ),
        (
            "app.contract",
            r#"component App:
  mutation code as shape string
  mutation before as shape string
  action read:
    send code = scan()
    send before = seen()
  view:
    button("Read", press=read, testId="read")
"#,
        ),
        (
            "app.ts",
            r#"import { normalize } from "local/item-code";
let last = "none";
const pending = new Map();
const wait = () => new Promise((resolve) => {
  pending.set(__exact_turn_host("local/item-code#normalize", "{}"), resolve);
});
export async function scan() {
  last = await wait();
  return last + (await wait());
}
export function seen() { return last; }
export function __exactLocalPump() {
  const text = __exact_turn_host("poll", "");
  if (!text) return false;
  const [id, value] = text.split(":+");
  pending.get(id)(JSON.parse(value));
  return true;
}
"#,
        ),
        (
            "app.test.contract",
            r#"test "in order":
  answer call "normalize" with "A"
  tap "read"
  expect state code == "AA"
  expect state before == "none"
  tap "read"
  expect state before == "A"
  expect no failures
"#,
        ),
    ];
    let rows = reported_with(build, &files);
    assert!(rows[0].2.is_empty(), "{rows:?}");
}

#[test]
fn an_actor_has_several_requests_out() {
    passes(
        r#"test "the second reply first":
  answer fetch "https://api.example.test/session" with 200 "ok"
  answer fetch "https://api.example.test/one" with 201 "1"
  answer fetch "https://api.example.test/two" with 202 "2"
  defer fetch "https://api.example.test/session"
  defer fetch "https://api.example.test/one"
  defer fetch "https://api.example.test/two"
  tap "pair"
  tap "join"
  expect fetch "https://api.example.test/" times == 3
  release fetch "https://api.example.test/session"
  expect state other == "b200/1"
  release fetch "https://api.example.test/two"
  expect state token == none
  release fetch "https://api.example.test/one"
  expect state token == "201/202"
  expect no failures
test "one of two refused":
  answer fetch "https://api.example.test/one" with 500 "no"
  answer fetch "https://api.example.test/two" with 200 "ok"
  tap "pair"
  expect tree has "failed"
  expect no failures
test "one of two refused, for two callers":
  answer fetch "https://api.example.test/one" with 500 "no"
  answer fetch "https://api.example.test/two" with 200 "ok"
  defer fetch "https://api.example.test/two"
  tap "pair"
  tap "shared"
  release fetch "https://api.example.test/two"
  expect tree has "failed"
  expect tree has "notJoined"
  expect no failures
test "a ninth request":
  answer fetch "https://api.example.test/many" with 200 "ok"
  tap "nine"
  expect state token == "200/200/200/200/200/200/200/200/dataActor has 8 requests out. Await one before starting another"
  expect fetch "https://api.example.test/many" times == 8
  tap "nine"
  expect fetch "https://api.example.test/many" times == 16
test "a reset with two out":
  answer fetch "https://api.example.test/" with 200 "ok"
  defer fetch "https://api.example.test/one"
  defer fetch "https://api.example.test/two"
  tap "pair"
  tap "signOut"
  expect tree has "failed"
  release fetch "https://api.example.test/one"
  release fetch "https://api.example.test/two"
  expect state token == none
  tap "login"
  expect state token == "a200/1"
"#,
        5,
    );
}

#[test]
fn a_refused_request_excuses_no_call_that_waited_for_another() {
    // With `trio` the call that sent both requests still waits for a third.
    let third = |step: &str| format!("  {step} fetch \"https://api.example.test/three\"\n");
    for (sender, held, last) in [
        ("pair", String::new(), String::new()),
        ("trio", third("defer"), third("release")),
    ] {
        let rows = run(&format!(
            r#"test "a fault after the second reply":
  answer fetch "https://api.example.test/one" with 500 "no"
  answer fetch "https://api.example.test/two" with 200 "ok"
  answer fetch "https://api.example.test/three" with 200 "ok"
  defer fetch "https://api.example.test/two"
{held}  tap "{sender}"
  tap "second"
  release fetch "https://api.example.test/two"
  expect tree has "notJoined"
{last}  expect tree has "failed"
  expect no failures
"#
        ));
        let [failure] = rows[0].2.as_slice() else {
            panic!("{sender}: {rows:?}");
        };
        assert!(failure.contains("a fault of the app"), "{failure}");
    }
}

#[test]
fn an_answer_that_waits_for_an_iterator_keeps_its_own_cause() {
    let app = r#"component App:
  state channel = ""
  resource feed = watch(channel) when channel != "" as shape string else empty()
  mutation saved as shape string
  mutation other as shape string
  action refuse:
    send saved = save("/save")
    channel = "a"
  action fault:
    send saved = save("/save")
    send other = broken()
    channel = "a"
  view:
    column:
      text feed testId="feed"
      button("Refuse", press=refuse, testId="refuse")
      button("Fault", press=fault, testId="fault")
      if failed(saved):
        text "Not saved" testId="failed"
      if failed(other):
        text "Broken" testId="broken"
"#;
    let source = r#"import { fetch } from "exact:http";
function watch(channel) {
  let n = 0;
  return { next: () => ++n > 3 ? new Promise(() => {}) : { value: channel + n } };
}
async function save(path) {
  const { status } = await fetch("https://api.example.test" + path, {});
  if (status !== 200) throw new Error("not saved");
  return "saved";
}
async function broken() { throw new Error("a fault of the app"); }
export { watch, save, broken };
"#;
    let rows = reported_of(&[
        (
            "app.json",
            r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"dataActor":{"scope":"session-reset","sources":["watch","save","broken"]}}"#,
        ),
        ("app.contract", app),
        ("app.ts", source),
        ("grants.txt", "net.fetch https://api.example.test"),
        (
            "app.test.contract",
            r#"test "a refusal":
  answer fetch "https://api.example.test/save" with 500 "no"
  tap "refuse"
  expect state feed == "a3"
  expect tree has "failed"
  expect no failures
test "a fault beside a refusal":
  answer fetch "https://api.example.test/save" with 500 "no"
  tap "fault"
  expect tree has "failed"
  expect tree has "broken"
  expect no failures
"#,
        ),
    ]);
    assert!(rows[0].2.is_empty(), "{rows:?}");
    let [failure] = rows[1].2.as_slice() else {
        panic!("{rows:?}");
    };
    assert!(failure.contains("a fault of the app"), "{failure}");
}

#[test]
fn local_dates_follow_each_tests_zone_in_functions_and_actors() {
    let build = crate::cli::AppBuilder {
        typescript: |input| {
            let source = std::fs::read_to_string(input.app.join("app.ts")).unwrap();
            exact_js_ibex_compile::compile_module("app.ts", &source)
                .map(|module| {
                    module
                        .with_grants(exact_js_api::StatelessGrants::CLOCK)
                        .bytes
                })
                .map_err(|e| e.to_string())
        },
        ..HTTP
    };
    let rows = reported_with(
        build,
        &[
            (
                "app.json",
                r#"{"app":{"id":"dev.exact.date","name":"Date"},
  "dataActor":{"scope":"session-reset","sources":["actor"]}}"#,
            ),
            (
                "app.ts",
                r#"const winter = new Date(2025, 0, 1).getUTCHours();
export function probe() {
  const summer = new Date(1754762011000);
  return [winter, summer.getHours(), summer.getTimezoneOffset()].join(",");
}
export function actor() { return probe(); }"#,
            ),
            (
                "app.contract",
                r#"component App:
  resource a = probe() as shape string
  resource b = actor() as shape string
  view:
    text `${a} ${b}` testId="dates"
"#,
            ),
            (
                "app.test.contract",
                r#"test "default":
  expect text "dates" == "0,17,0 0,17,0"
test "Pacific":
  time-zone "America/Los_Angeles"
  expect text "dates" == "8,10,420 8,10,420"
  reload
  expect text "dates" == "8,10,420 8,10,420"
"#,
            ),
        ],
    );
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row.2.is_empty()), "{rows:?}");
}

#[test]
fn a_stateless_function_reads_each_tick_of_one_clock_step() {
    let rows = reported_of(&[
        ("grants.txt", "clock"),
        (
            "app.ts",
            r#"function stamp() {
  const ms = Date.now();
  if (Date() !== new Date(ms).toString()) throw Error("Date and Date.now disagree");
  return ms + "," + new Date().getHours();
}
export { stamp };"#,
        ),
        (
            "app.contract",
            r#"component App:
  state log = ""
  mutation sample as shape string then record
  task pulse mount:
    every(1000, tick)
  action tick:
    send sample = stamp()
  action record(value: string):
    log = log + value + ";"
  view:
    text log
"#,
        ),
        (
            "app.test.contract",
            r#"test "the local hour skips two":
  epoch "2026-03-08T06:59:58Z"
  time-zone "America/New_York"
  clock +3000
  expect state log == "1772953199000,1;1772953200000,3;1772953201000,3;"
"#,
        ),
    ]);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(rows[0].2.is_empty(), "{rows:?}");
}

/// A timer, a reply that the test held and a reload each read the date that the clock has reached.
#[test]
fn the_date_in_app_ts_follows_the_clock_of_the_test() {
    const APP: &str = r#"component App:
  mutation plain as shape string
  mutation shared as shape string
  mutation later as shape string
  mutation loaded as shape string
  action look:
    send plain = plainly()
  action share:
    send shared = sharing()
  action pause:
    send later = pausing()
  action load:
    send loaded = loading()
  view:
    column:
      button("Look", press=look, testId="look")
      button("Share", press=share, testId="share")
      button("Pause", press=pause, testId="pause")
      button("Load", press=load, testId="load")
"#;
    const SCRIPT: &str = r#"
const opened = Date.now();
const look = () => Date.now() + "," + new Date().getHours();
function plainly() { return look(); }
function sharing() { return opened + "," + look(); }
async function pausing() {
  await new Promise((resolve) => setTimeout(resolve, 5000));
  return look();
}
async function loading() {
  await fetch("https://api.example.test/item", {});
  return look();
}
export { plainly, sharing, pausing, loading };
"#;
    const TESTS: &str = r#"test "the date of the test":
  epoch "2026-01-01T00:00:00Z"
  time-zone "America/New_York"
  answer fetch "https://api.example.test/item" with 200 "ok"
  clock +60000
  tap "look"
  expect state plain == "1767225660000,19"
  tap "share"
  expect state shared == "1767225660000,1767225660000,19"
  clock +1000
  tap "share"
  expect state shared == "1767225660000,1767225661000,19"
  tap "pause"
  clock +10000
  expect state later == "1767225666000,19"
  defer fetch "https://api.example.test/item"
  tap "load"
  clock +500
  release fetch "https://api.example.test/item"
  expect state loaded == "1767225671500,19"
  reload
  tap "share"
  expect state shared == "1767225671500,1767225671500,19"
test "a test without a date":
  clock +3600000
  tap "look"
  expect state plain == "3600000,1"
"#;
    let manifest = r#"{"app":{"id":"dev.exact.date","name":"Date"},
  "dataActor":{"scope":"session-reset","sources":["sharing","pausing"]}}"#;
    let rows = reported_of(&[
        ("app.json", manifest),
        ("app.contract", APP),
        ("app.ts", &with_globals(SCRIPT)),
        ("grants.txt", "clock\nnet.fetch https://api.example.test"),
        ("app.test.contract", TESTS),
    ]);
    assert_eq!(rows.len(), 2, "{rows:?}");
    for row in &rows {
        assert!(row.2.is_empty(), "{row:?}");
    }
}

/// `script` after the names that the build binds in an actor's bundle.
pub(super) fn with_globals(script: &str) -> String {
    const NAMES: &str = include_str!("../../../js/ts-build/src/exact-actor.mjs");
    let (names, _) = NAMES.rsplit_once("export {").unwrap();
    format!(
        "import {{ fetch }} from \"exact:http\";\n{names}
const setTimeout = startTimeout, setInterval = startInterval, clearInterval = stop, WebSocket = Socket;
{script}"
    )
}

#[test]
fn the_clock_of_the_test_runs_the_timers_of_the_actor() {
    const APP: &str = r#"routes nav:
  home "/" Home
  notfound Home

component App:
  mutation started as shape string
  mutation seen as shape string
  mutation later as shape string
  mutation plain as shape string
  action start:
    send started = start()
  action look:
    send seen = seen()
  action wait:
    send later = later()
  action load:
    send plain = plainly()
  action signOut:
    nav = reset(nav, path("home"))
  view:
    column:
      button("Start", press=start, testId="start")
      button("Look", press=look, testId="look")
      button("Wait", press=wait, testId="wait")
      button("Load", press=load, testId="load")
      button("Sign out", press=signOut, testId="signOut")
      outlet

component Home:
  view:
    text "Home"
"#;
    const SCRIPT: &str = r#"
let log = "", ticks = 0;
function start() {
  const id = setInterval(() => {
    log += "t";
    if (++ticks === 3) clearInterval(id);
  }, 1000);
  setTimeout(async () => {
    const { status } = await fetch("https://api.example.test/retry", {});
    log += status;
  }, 2500);
  return "started";
}
function seen() { return log; }
async function later() {
  await new Promise((resolve) => setTimeout(resolve, 5000));
  return "later";
}
async function plainly() {
  return "" + (await fetch("https://api.example.test/plain", {})).status;
}
export { start, seen, later, plainly };
"#;
    const TESTS: &str = r#"test "turns in order":
  answer fetch "https://api.example.test/retry" with 200 "ok"
  tap "start"
  clock +999
  tap "look"
  expect state seen == ""
  clock +1
  tap "look"
  expect state seen == "t"
  expect fetch "https://api.example.test/retry" times == 0
  clock +1500
  expect fetch "https://api.example.test/retry" times == 1
  clock +10000
  tap "look"
  expect state seen == "tt200t"
test "a call waits":
  tap "wait"
  clock +4999
  expect state later == none
  clock +1
  expect state later == "later"
test "a reset ends them":
  tap "start"
  tap "signOut"
  clock +10000
  tap "look"
  expect state seen == ""
test "a function that waits keeps them waiting":
  answer fetch "https://api.example.test/" with 200 "ok"
  defer fetch "https://api.example.test/plain"
  tap "start"
  tap "load"
  clock +10000
  expect fetch "https://api.example.test/retry" times == 0
  release fetch "https://api.example.test/plain"
  expect state plain == "200"
  expect fetch "https://api.example.test/retry" times == 1
"#;
    let manifest = r#"{"app":{"id":"dev.exact.notes","name":"Notes"},
  "dataActor":{"scope":"session-reset","sources":["start","seen","later"]}}"#;
    let script = with_globals(SCRIPT);
    let rows = reported_of(&[
        ("app.json", manifest),
        ("app.contract", APP),
        ("app.ts", &script),
        ("grants.txt", "net.fetch https://api.example.test"),
        ("app.test.contract", TESTS),
    ]);
    assert_eq!(rows.len(), 4, "{rows:?}");
    for row in &rows {
        assert!(row.2.is_empty(), "{row:?}");
    }
}

const SOCKET_APP: &str = r#"routes nav:
  home "/" Home
  notfound Home

component App:
  mutation joined as shape string
  mutation said as shape string
  mutation heard as shape string
  mutation left as shape string
  action join:
    send joined = join()
  action say:
    send said = say("hi")
  action look:
    send heard = heard()
  action leave:
    send left = leave()
  action signOut:
    nav = reset(nav, path("home"))
  view:
    column:
      button("Join", press=join, testId="join")
      button("Say", press=say, testId="say")
      button("Look", press=look, testId="look")
      button("Leave", press=leave, testId="leave")
      button("Sign out", press=signOut, testId="signOut")
      outlet

component Home:
  view:
    text "Home"
"#;

const SOCKET_SCRIPT: &str = r#"
let log = "", socket, tries = 0;
function join() {
  socket = new WebSocket("wss://chat.example.test/live?room=1", "chat.v1");
  socket.onopen = () => { log += "open " + socket.protocol + ";"; socket.send(JSON.stringify({ type: "hello", n: 1 })); };
  socket.onmessage = ({ data }) => { log += data + ";"; };
  socket.onclose = ({ code }) => {
    log += code + ";";
    if (code === 4000) {
      if (tries++ < 1000) join();
    } else if (code !== 1000) setTimeout(join, 1000 * 2 ** tries++);
  };
  return "joined";
}
function say(text) { socket.send(text); return "said"; }
function heard() { return log; }
function leave() { socket.close(); return "left"; }
export { join, say, heard, leave };
"#;

fn socket_run(tests: &str) -> Vec<(String, usize, Vec<String>)> {
    let manifest = r#"{"app":{"id":"dev.exact.notes","name":"Notes"},
  "dataActor":{"scope":"session-reset","sources":["join","say","heard","leave"]}}"#;
    reported_of(&[
        ("app.json", manifest),
        ("app.contract", SOCKET_APP),
        ("app.ts", &with_globals(SOCKET_SCRIPT)),
        (
            "grants.txt",
            "net.fetch https://chat.example.test\nnet.websocket wss://chat.example.test",
        ),
        ("app.test.contract", tests),
    ])
}

#[test]
fn a_test_plays_the_server_of_a_socket() {
    let rows = socket_run(
        r#"test "messages both ways":
  answer socket "wss://chat.example.test/" with [at 0 "welcome", at 100 {"type": "tick"}]
  tap "join"
  expect sent "wss://chat.example.test/" == {"n": 1, "type": "hello"}
  tap "look"
  expect state heard == "open chat.v1;welcome;"
  clock +100
  tap "say"
  expect sent "wss://chat.example.test/live" == "hi"
  expect sent "wss://chat.example.test/live" times == 2
  answer socket "wss://chat.example.test/" with [at 0 {"type": "echo"}]
  tap "look"
  expect state heard == "open chat.v1;welcome;{\"type\":\"tick\"};{\"type\":\"echo\"};"
  tap "leave"
  tap "look"
  expect state heard == "open chat.v1;welcome;{\"type\":\"tick\"};{\"type\":\"echo\"};1000;"
test "a growing delay":
  answer socket "wss://chat.example.test/" with [] error at 10
  tap "join"
  clock +10
  expect sent "wss://chat.example.test/" times == 1
  clock +1000
  expect sent "wss://chat.example.test/" times == 2
  clock +1010
  expect sent "wss://chat.example.test/" times == 2
  answer socket "wss://chat.example.test/" with [] close 4001 at 500
  clock +1000
  expect sent "wss://chat.example.test/" times == 3
  tap "look"
  expect state heard == "open chat.v1;1006;open chat.v1;1006;open chat.v1;"
  clock +500
  tap "look"
  expect state heard == "open chat.v1;1006;open chat.v1;1006;open chat.v1;4001;"
test "a reset while a message waits":
  answer socket "wss://chat.example.test/" with [at 100 "late"]
  tap "join"
  tap "signOut"
  clock +5000
  tap "look"
  expect state heard == ""
  expect sent "wss://chat.example.test/" times == 1
"#,
    );
    assert_eq!(rows.len(), 3, "{rows:?}");
    for row in &rows {
        assert!(row.2.is_empty(), "{row:?}");
    }
}

#[test]
fn a_socket_step_names_what_is_missing() {
    let rows = socket_run(
        r#"test "no server":
  tap "join"
test "another message":
  answer socket "wss://chat.example.test/" with []
  tap "join"
  expect sent "wss://chat.example.test/" == {"type": "bye"}
  expect sent "wss://chat.example.test/" times == 3
test "a client that never waits":
  answer socket "wss://chat.example.test/" with [] close 4000 at 0
  tap "join"
"#,
    );
    let failures: Vec<_> = rows.iter().map(|row| row.2.join("|")).collect();
    assert!(
        failures[0]
            .contains("No server for wss://chat.example.test/live?room=1. Add `answer socket`."),
        "{failures:?}"
    );
    let last = r#"but the last one was {"type":"hello","n":1}"#;
    assert!(failures[1].contains(last), "{failures:?}");
    assert!(failures[1].contains("expected 3 messages"), "{failures:?}");
    assert!(
        failures[2].contains("opened more than 1000 WebSockets without the clock moving"),
        "{failures:?}"
    );
}

#[test]
fn an_actor_resource_follows_one_iterator_per_question() {
    let app = r#"routes nav:
  home "/" Home
  away "/away" Home
  notfound Home

component App:
  state channel = "a"
  resource feed = notes(channel) when top(nav).name == "home" as shape string else empty()
  mutation count as shape number
  action next:
    channel = "b"
  action leave:
    nav = push(nav, "/away")
  action check:
    send count = addNote()
  action resetAll:
    nav = reset(nav, path("home"))
  view:
    column:
      text feed testId="feed"
      button("Next", press=next, testId="next")
      button("Leave", press=leave, testId="leave")
      button("Check", press=check, testId="check")
      button("Reset", press=resetAll, testId="reset")
      outlet
component Home:
  view:
    text "Home"
"#;
    let source = with_globals(
        r#"
let closed = 0, starts = 0;
function notes(channel) {
  const id = ++starts;
  let reads = 0;
  return {
    async next() {
      const n = ++reads;
      if (n > 1) await new Promise(resolve => setTimeout(resolve, 10));
      return { value: channel + id + "/" + n, done: false };
    },
    async return() { closed++; return { done: true }; }
  };
}
function addNote() { return closed; }
export { notes, addNote };
"#,
    );
    let rows = reported_of(&[
        (
            "app.json",
            r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"dataActor":{"scope":"session-reset","sources":["notes","addNote"]}}"#,
        ),
        ("app.contract", app),
        ("app.ts", &source),
        ("grants.txt", "net.fetch https://api.example.test"),
        (
            "app.test.contract",
            r#"test "pending reads":
  expect state feed == "a1/1"
  clock +10
  expect state feed == "a1/2"
  clock +5
  tap "next"
  tap "check"
  expect state count == 1
  clock +5
  expect state feed == "b2/1"
  clock +5
  expect state feed == "b2/2"
  tap "reset"
  expect state feed == "b1/1"
  tap "leave"
  tap "check"
  expect state count == 1
  clock +10
  tap "check"
  expect state count == 1
  expect no failures
"#,
        ),
    ]);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].2.is_empty(), "{rows:?}");
}

#[test]
fn an_actor_iterator_keeps_its_last_value_and_checks_every_result() {
    let app = r#"
component App:
  resource last = notes("ok") as shape string else empty()
  resource emptyRead = notes("empty") as shape string else empty()
  resource refused = notes("error") as shape string else empty()
  resource bad = notes("shape") as shape string else empty()
  view:
    text `${last} ${pending(last)} ${failed(emptyRead)} ${failed(refused)} ${failed(bad)}` testId="result"
"#;
    let script = with_globals(
        r#"
function notes(mode) {
  let first = true;
  return {
    async next() {
      if (mode === "empty") return { done: true };
      if (first) { first = false; return { value: "last" }; }
      if (mode === "error") throw Error("read failed");
      if (mode === "shape") return { value: 5 };
      return { done: true };
    }
  };
}
export { notes };
"#,
    );
    let rows = reported_of(&[
        (
            "app.json",
            r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"dataActor":{"scope":"session-reset","sources":["notes"]}}"#,
        ),
        ("app.contract", app),
        ("app.ts", &script),
        ("grants.txt", "net.fetch https://api.example.test"),
        (
            "app.test.contract",
            r#"test "last":
  expect text "result" == "last false true true true"
"#,
        ),
    ]);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].2.is_empty(), "{rows:?}");
}

#[test]
fn actor_reads_follow_resets_before_and_after_the_first_pull() {
    let app = r#"routes nav:
  tab home "/"
  tab account "/account"
    when allowed else redirect login
  login "/login"
component App:
  state allowed = true
  state show = false
  resource single = once() when show as shape string else empty()
  resource feed = notes() when show as shape string else empty()
  mutation plain as shape number
  action load:
    send plain = plainly()
  action start:
    show = true
  action refuse:
    allowed = false
  action again:
    nav = reset(nav, path("home"))
  action stop:
    show = false
    nav = reset(nav, path("home"))
  view:
    column:
      button("Load", press=load, testId="load")
      button("Start", press=start, testId="start")
      button("Reset", press=again, testId="reset")
      button("Refuse", press=refuse, testId="refuse")
      button("Hide", press=stop, testId="stop")
      text `${feed}/${pending(feed)}/${failed(feed)}` testId="status"
"#;
    let script = with_globals(
        r#"
async function once() {
  await new Promise(resolve => setTimeout(resolve, 10));
  return "answer";
}
async function plainly() {
  return (await fetch("https://api.example.test/plain", {})).status;
}
function notes() {
  let n = 0;
  return { async next() {
    await new Promise(resolve => setTimeout(resolve, 10));
    return { value: "row" + ++n };
  }};
}
export { once, plainly, notes };
"#,
    );
    let rows = reported_of(&[
        (
            "app.json",
            r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"dataActor":{"scope":"session-reset","sources":["notes","once"]}}"#,
        ),
        ("app.contract", app),
        ("app.ts", &script),
        ("grants.txt", "net.fetch https://api.example.test"),
        (
            "app.test.contract",
            r#"test "queued behind a function":
  answer fetch "https://api.example.test/plain" with 200 "ok"
  defer fetch "https://api.example.test/plain"
  tap "load"
  tap "start"
  tap "reset"
  release fetch "https://api.example.test/plain"
  clock +10
  expect text "status" == "row1/false/false"
test "waiting for a single answer":
  tap "start"
  clock +5
  tap "reset"
  clock +10
  expect state single == "answer"
test "waiting for a first value":
  tap "start"
  clock +5
  tap "reset"
  clock +5
  expect text "status" == "/true/false"
  clock +5
  expect text "status" == "row1/false/false"
test "a tab guard resets navigation":
  tap "start"
  clock +20
  expect state feed == "row2"
  tap "refuse"
  expect text "status" == "/true/false"
  clock +10
  expect text "status" == "row1/false/false"
test "closing the gate on reset":
  tap "start"
  clock +10
  expect state feed == "row1"
  tap "stop"
  expect text "status" == "/false/false"
"#,
        ),
    ]);
    assert_eq!(rows.len(), 5);
    assert!(rows.iter().all(|row| row.2.is_empty()), "{rows:?}");
}

#[test]
fn an_iterator_value_can_reset_navigation_before_the_next_read() {
    let script = with_globals(
        r#"
function notes() {
  let n = 0;
  return { async next() {
    await new Promise(resolve => setTimeout(resolve, 10));
    return {value: "row" + ++n};
  }};
}
export { notes };
"#,
    );
    let rows = reported_of(&[
        (
            "app.json",
            r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"dataActor":{"scope":"session-reset","sources":["notes"]}}"#,
        ),
        (
            "app.contract",
            r#"routes nav:
  tab home "/"
  tab account "/account"
    when feed != "row2" else redirect login
  login "/login"
component App:
  resource feed = notes() as shape string else empty()
  view:
    text `${feed}/${pending(feed)}/${failed(feed)}/${top(nav).name}` testId="status"
"#,
        ),
        ("app.ts", &script),
        ("grants.txt", "net.fetch https://api.example.test"),
        (
            "app.test.contract",
            r#"test "the second value refuses a tab":
  clock +10
  expect text "status" == "row1/false/false/home"
  clock +10
  expect text "status" == "/true/false/login"
  clock +10
  expect text "status" == "row1/false/false/login"
"#,
        ),
    ]);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].2.is_empty(), "{rows:?}");
}

#[test]
fn a_reset_asks_for_actor_pages_and_members_again() {
    let script = with_globals(
        r#"
async function batch(cursor) {
  await new Promise(resolve => setTimeout(resolve, 10));
  return {token: null};
}
async function item(key) {
  await new Promise(resolve => setTimeout(resolve, 10));
  return key;
}
export { batch, item };
"#,
    );
    let rows = reported_of(&[
        (
            "app.json",
            r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"dataActor":{"scope":"session-reset","sources":["batch","item"]}}"#,
        ),
        (
            "app.contract",
            r#"type Page = { token: string? }
routes nav:
  home "/"
component App:
  resource feed = batch(cursor)
    pages cursor: string
    next page => page.token
    limit 3
    as shape Page
  resource parts = item(part) for part in ["a", "b"] key=part as shape string
  action again:
    nav = reset(nav, path("home"))
  view:
    column:
      text `${feed.length}/${pending(feed)}/${failed(feed)}` testId="page"
      text `${parts.join(",")}/${pending(parts)}/${failed(parts)}` testId="parts"
      button "Reset" press=again testId="reset"
"#,
        ),
        ("app.ts", &script),
        ("grants.txt", "net.fetch https://api.example.test"),
        (
            "app.test.contract",
            r#"test "waiting for a page and for members":
  clock +5
  expect text "page" == "0/true/false"
  expect text "parts" == ",/true/false"
  tap "reset"
  clock +10
  expect text "page" == "1/false/false"
  expect text "parts" == "a,b/false/false"
"#,
        ),
    ]);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].2.is_empty(), "{rows:?}");
}
