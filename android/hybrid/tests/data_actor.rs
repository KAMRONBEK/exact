#[cfg(exact_app_http)]
use exact_android::app_http::HttpClient;
#[cfg(exact_actor_sockets)]
use exact_android::data_actor::ActorSockets;
use exact_android::{BootInputs, FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, Viewport};
use std::sync::{mpsc, Arc};
use std::time::Duration;

mod wire;

#[cfg(exact_actor_sockets)]
#[path = "data_actor/network.rs"]
mod network;

#[test]
fn reset_reopens_the_read_and_discards_the_queued_value() {
    let plan = contract::compile(
        r#"
routes nav:
  home "/"
component App:
  resource line = notes() as shape string else empty()
  action again:
    nav = reset(nav, path("home"))
  view:
    column:
      text line testId="line"
      button("Reset", press=again, testId="reset")
"#,
    )
    .unwrap();
    let source = r#"
let count = 0;
export function notes() {
  return { async next() {
    await new Promise(resolve => startTimeout(resolve, 0));
    return {value: "row" + ++count};
  }};
}
"#;
    let (mut session, mut mirror, rx) = open(&plan, &with_timers(source), &["notes"]);
    let receive = || rx.recv_timeout(Duration::from_secs(10)).unwrap();
    // Reset before the first reply tells the engine this is an iterator.
    receive();
    let reset = mirror.by_test_id("reset").unwrap();
    assert!(session.press(mirror.revision, reset, mirror.nodes[&reset].generation, 1));
    if let Some(delta) = session.take_and_acknowledge_delta() {
        mirror.apply(&delta);
    }
    for now in [2, 5] {
        receive();
        session.wake_window(now);
        receive();
        session.wake_window(now + 1);
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        assert_eq!(mirror.texts_under(mirror.roots[0])[0], "row1");
        receive();
        let button = mirror.by_test_id("reset").unwrap();
        assert!(session.press(
            mirror.revision,
            button,
            mirror.nodes[&button].generation,
            now + 2
        ));
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        assert!(!mirror
            .texts_under(mirror.roots[0])
            .iter()
            .any(|s| s.starts_with("row")));
    }
}

fn open(
    plan: &exact_plan::Plan,
    source: &str,
    sources: &[&str],
) -> (Session, wire::Mirror, mpsc::Receiver<()>) {
    let code = exact_js_ibex_compile::compile_module("app.ts", source).unwrap();
    open_bytes(plan, code.bytes, sources)
}

#[cfg(exact_actor_sockets)]
fn no_sockets() -> ActorSockets {
    ActorSockets {
        resolve: Arc::new(|_| Err("no names here".into())),
        open: Arc::new(|_| Err("no sockets here".into())),
        silence: Duration::from_secs(60),
    }
}

fn open_bytes(
    plan: &exact_plan::Plan,
    code: Vec<u8>,
    sources: &[&str],
) -> (Session, wire::Mirror, mpsc::Receiver<()>) {
    boot(
        plan,
        code,
        sources,
        #[cfg(exact_app_http)]
        Arc::new(|_, _, _| None),
        #[cfg(exact_actor_sockets)]
        no_sockets(),
        || {},
    )
}

fn boot(
    plan: &exact_plan::Plan,
    code: Vec<u8>,
    sources: &[&str],
    #[cfg(exact_app_http)] http: HttpClient,
    #[cfg(exact_actor_sockets)] sockets: ActorSockets,
    woken: impl Fn() + Send + Sync + 'static,
) -> (Session, wire::Mirror, mpsc::Receiver<()>) {
    let (tx, rx) = mpsc::channel();
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let wake = move || {
        let _ = tx.send(());
        woken();
    };
    // An APK takes the names from its build and the wake from its window.
    let bound = option_env!("EXACT_ANDROID_ACTOR").is_some() && sources == ["notes"];
    let mut session = if bound {
        let app = exact_android::window::AndroidApp::from_bytes(&plan.encode()).unwrap();
        Session::new_in_app_with_kept_and_ibc(
            &app,
            1,
            true,
            false,
            "/",
            None,
            None,
            Some(code),
            viewport,
            SafeAreaInsets::default(),
            FixedMeasure,
            wake,
        )
    } else {
        let sources = sources.iter().map(|s| s.to_string()).collect();
        Session::boot_with_inputs(
            &plan.encode(),
            1,
            viewport,
            SafeAreaInsets::default(),
            FixedMeasure,
            BootInputs {
                ibc: Some(code),
                data_actor: Some((sources, Arc::new(wake))),
                ..Default::default()
            },
        )
    }
    .unwrap();
    // A development host holds every call until it knows the compiled code of the app.
    #[cfg(exact_app_library)]
    session.install_no_app_libraries(0);
    // The page is up before the host has a network.
    let mut mirror = wire::Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    #[cfg(exact_actor_sockets)]
    session.install_actor_sockets(sockets);
    #[cfg(exact_app_http)]
    session.install_app_http(http, Arc::new(|| {}));
    (session, mirror, rx)
}

#[test]
fn listed_exports_share_one_store_until_reset() {
    let plan = contract::compile(
        r#"
routes nav:
  home "/"
component App:
  mutation saved as shape string
  action signIn:
    send saved = signIn()
  action check:
    send saved = who()
  action other:
    send saved = plain()
  action signOut:
    nav = reset(nav, path("home"))
  view:
    column:
      text `User ${saved ?? "none"}`
      button("Sign in", press=signIn, testId="in")
      button("Read", press=check, testId="read")
      button("Other", press=other, testId="other")
      button("Sign out", press=signOut, testId="out")
"#,
    )
    .unwrap();
    let source = r#"
let user = "guest";
export function signIn() { user = "signed"; return "done"; }
export function who() { return user; }
export function plain() { return user; }
"#;
    let (mut session, mut mirror, rx) = open(&plan, source, &["signIn", "who"]);
    for (step, (button, expected)) in [
        ("in", "done"),
        ("read", "signed"),
        ("other", "guest"),
        ("out", ""),
        ("read", "guest"),
    ]
    .into_iter()
    .enumerate()
    {
        let node = mirror.by_test_id(button).unwrap();
        let now = step as u64 + 1;
        assert!(session.press(mirror.revision, node, mirror.nodes[&node].generation, now));
        if matches!(button, "in" | "read") {
            rx.recv_timeout(Duration::from_secs(10)).unwrap();
            session.wake_window(now);
        }
        if let Some(delta) = session.take_and_acknowledge_delta() {
            mirror.apply(&delta);
        }
        if button != "out" {
            assert_eq!(
                mirror.texts_under(mirror.roots[0])[0],
                format!("User {expected}")
            );
        }
    }
}

fn press(session: &mut Session, mirror: &mut wire::Mirror, button: &str, now: u64) {
    let node = mirror.by_test_id(button).unwrap();
    assert!(session.press(mirror.revision, node, mirror.nodes[&node].generation, now));
    if let Some(delta) = session.take_and_acknowledge_delta() {
        mirror.apply(&delta);
    }
}

#[test]
fn reset_retries_a_single_read_but_retires_a_pending_write() {
    let plan = contract::compile(
        r#"
routes nav:
  home "/"
component App:
  state reading = false
  resource line = who() when reading as shape string else empty()
  mutation saved as shape string
  action change:
    reading = true
    send saved = change()
  action again:
    nav = reset(nav, path("home"))
  view:
    column:
      text (match failure(saved) { case some(e) => e.message, case none => "waiting" })
      text line
      button("Change", press=change, testId="change")
      button("Reset", press=again, testId="reset")
"#,
    )
    .unwrap();
    let source = r#"
let writes = 0;
export function who() { return "writes " + writes; }
export function change() {
  ++writes;
  return new Promise(resolve => startTimeout(() => resolve("late"), 60000));
}
"#;
    let (mut session, mut mirror, rx) = open(&plan, &with_timers(source), &["who", "change"]);
    press(&mut session, &mut mirror, "change", 1);
    // Hold the ordinary read's reply across reset.
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    press(&mut session, &mut mirror, "reset", 2);
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    session.wake_window(3);
    if let Some(delta) = session.take_and_acknowledge_delta() {
        mirror.apply(&delta);
    }
    assert_eq!(
        &mirror.texts_under(mirror.roots[0])[..2],
        ["[js:retired]", "writes 0"]
    );
}

#[test]
fn cancelling_a_reader_releases_a_waiting_write() {
    for (opened, button) in [(false, "hide"), (true, "hide"), (true, "later")] {
        check_close(opened, button, false);
    }
}

#[test]
fn actor_reply_closes_reader_before_follow_up() {
    check_close(true, "later", true);
}

#[test]
fn synchronous_reply_closes_reader_before_next_call_in_batch() {
    check_close(true, "together", false);
}

fn check_close(opened: bool, button: &str, retained: bool) {
    let plan = contract::compile(
        r#"
component App:
  state showing = true
  resource line = notes() when showing as shape string else empty()
  mutation saved as shape string
  mutation closed as shape string then afterClose
  action later:
    send closed = closePanel()
  mutation immediate as shape string then conceal
  action together:
    send immediate = closePanel()
    send saved = status()
  action conceal(result: string):
    showing = false
  action afterClose(result: string):
    hide()
  action hide:
    showing = false
    send saved = status()
  view:
    column:
      text (saved ?? "waiting")
      text line
      button("Hide", press=hide, testId="hide")
      button("Together", press=together, testId="together")
      button("Later", press=later, testId="later")
"#,
    )
    .unwrap();
    let source = r#"
let closed = 0;
export function closePanel() { return "closed"; }
export function notes() {
  let first = true;
  return {
    next() {
      if (!first) return new Promise(() => {});
      first = false;
      return { value: "live" };
    },
    return() { ++closed; throw new Error("closed"); }
  };
}
export function status() { return "closed " + closed; }
"#;
    let mut names = vec!["notes", "status"];
    if retained {
        names.push("closePanel");
    }
    let (mut session, mut mirror, rx) = open(&plan, source, &names);
    let receive = || rx.recv_timeout(Duration::from_secs(10)).unwrap();
    receive();
    if opened {
        session.wake_window(1);
        receive();
    }
    press(&mut session, &mut mirror, button, 2);
    receive();
    if retained {
        session.wake_window(3);
        receive();
    }
    session.wake_window(4);
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    assert_eq!(mirror.texts_under(mirror.roots[0])[0], "closed 1");
}

#[test]
fn retained_source_can_stage_a_local_byte_array() {
    let plan = contract::compile(
        r#"
component App:
  resource slot = stage() as shape string else empty()
  view:
    text slot
"#,
    )
    .unwrap();
    let source = r#"
export function stage() {
  __exact_turn_host("@open", "");
  const slot = __exact_turn_host("@give", new Uint8Array([7]));
  __exact_turn_host("@discard", "");
  return slot;
}
"#;
    let (mut session, mut mirror, rx) = open(&plan, source, &["stage"]);
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    session.wake_window(1);
    if let Some(delta) = session.take_and_acknowledge_delta() {
        mirror.apply(&delta);
    }
    assert_eq!(mirror.texts_under(mirror.roots[0]), ["@0"]);
}

fn with_timers(source: &str) -> String {
    let (names, _) = include_str!("../../../js/ts-build/src/exact-actor.mjs")
        .rsplit_once("export {")
        .unwrap();
    format!("{names}{source}")
}

#[cfg(exact_app_http)]
#[test]
fn retained_http_reads_obey_grants_and_reset() {
    retained_http("reset", false);
}

#[cfg(exact_app_http)]
#[test]
fn retained_fetch_reads_a_chunk_and_cancels() {
    retained_http("reset", true);
}

#[cfg(exact_app_http)]
#[test]
fn actor_timeout_closes_outstanding_reads() {
    retained_http("timeout", false);
}

#[cfg(exact_app_http)]
fn retained_http(end: &str, stream: bool) {
    use exact_android::{app_http::Step, encode_http_headers};
    use exact_js_ibex_compile::{compile_bundle, BundleInput};
    let plan = contract::compile(
        r#"
routes nav:
  home "/"
component App:
  mutation result as shape string
  action hang:
    send result = notes("spin")
  resource first = notes("https://127.0.0.1/a") as shape string else empty()
  resource second = notes("https://127.0.0.1/b") as shape string else empty()
  resource denied = notes("https://127.0.0.1:444/c") as shape string else empty()
  action again:
    nav = reset(nav, path("home"))
  view:
    column:
      text first
      text second
      text denied
      button("Hang", press=hang, testId="timeout")
      button("Reset", press=again, testId="reset")
"#,
    )
    .unwrap();
    let fetch = if stream {
        include_str!("../../../js/ts-build/src/exact-fetch.mjs").replace("export async", "async")
    } else {
        r#"import {fetch} from "exact:http";"#.to_owned()
    };
    let source = fetch
        + r#"
let count = 0;
async function notes(url) {
  if (url === "spin") { while (true) {} }
  try {
    const reply = await fetch(url, {method:"GET"});
    if (reply.body && reply.body.getReader) {
      const reader = reply.body.getReader();
      const part = await reader.read();
      await reader.cancel();
      if (part.done || part.value[0] !== 42) return "missing chunk";
    }
    return reply.status + ":" + ++count;
  } catch (e) { return "denied"; }
}
export {notes};"#;
    let range = source.rfind("export").unwrap()..source.len();
    let bindings = [("notes".into(), "notes".into())];
    let input = BundleInput::admit(&source, range.clone(), &bindings)
        .unwrap()
        .with_http();
    let code = compile_bundle("app.bundle.mjs", &input, Some(range))
        .unwrap()
        .with_fetch_grants(&["net.fetch https://127.0.0.1".into()])
        .confined_actor();
    let (send, started) = mpsc::channel();
    let (close, closed) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let wait = std::sync::Mutex::new(wait);
    let client: HttpClient = Arc::new(move |step, id, _| {
        if matches!((step, stream), (Step::Head, false) | (Step::Read, true)) {
            send.send(id).unwrap();
            if id <= 2 {
                wait.lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(10))
                    .unwrap();
            }
        }
        match step {
            Step::Head => {
                let status = if id <= 2 { "201" } else { "200" };
                Some(encode_http_headers(&[(":status".into(), status.into())]).unwrap())
            }
            Step::Read if stream => Some(vec![42]),
            Step::Read => Some(vec![]),
            Step::Close => {
                let _ = close.send(id);
                None
            }
            _ => None,
        }
    });
    let (mut session, mut mirror, rx) = boot(
        &plan,
        code.bytes,
        &["notes"],
        client,
        #[cfg(exact_actor_sockets)]
        no_sockets(),
        || {},
    );
    for _ in 0..2 {
        started
            .recv_timeout(Duration::from_secs(10))
            .expect("actor must dispatch both reads");
    }
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(session.wake_window(1));
    if let Some(delta) = session.take_and_acknowledge_delta() {
        mirror.apply(&delta);
    }
    if end == "reset" {
        assert!(!session.wake_window(1));
    }
    press(&mut session, &mut mirror, end, 2);
    if end == "timeout" {
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
    }
    // After a reset the new actor can already have read and closed its own requests.
    let (mut cancelled, finished): (Vec<_>, Vec<_>) = closed.try_iter().partition(|id| *id <= 2);
    cancelled.sort_unstable();
    assert_eq!(cancelled, [1, 2]);
    release.send(()).unwrap();
    release.send(()).unwrap();
    if end == "timeout" {
        return;
    }
    for now in 3..13 {
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        session.wake_window(now);
        if let Some(delta) = session.take_and_acknowledge_delta() {
            mirror.apply(&delta);
        }
        let labels = mirror.texts_under(mirror.roots[0]);
        assert!(!labels.iter().any(|s| s.starts_with("201")), "{labels:?}");
        if ["200:1", "200:2", "denied"]
            .iter()
            .all(|s| labels.iter().any(|v| v == *s))
        {
            assert_eq!(started.try_iter().count(), 2);
            if stream {
                let mut ids = finished;
                while ids.len() < 2 {
                    ids.push(closed.recv_timeout(Duration::from_secs(10)).unwrap());
                }
                ids.sort_unstable();
                assert_eq!(ids, [3, 4]);
            }
            return;
        }
    }
    panic!("missing actor replies");
}

#[cfg(not(exact_no_actor_modules))]
mod modules {
    use super::*;

    /// Two resources share one promise of `local/counter`, as callers of one TypeScript client do.
    /// `spin` uses up the time of its turn, which ends the realm. `link` puts `read` in the plan.
    fn open_module_calls() -> (Session, wire::Mirror, mpsc::Receiver<()>) {
        open_module_calls_with(&["theme", "spin", "ask"])
    }

    fn open_module_calls_with(actor: &[&str]) -> (Session, wire::Mirror, mpsc::Receiver<()>) {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/native-calls-demo/app.contract");
        let plan = contract::compile_path_source(
            &path,
            r#"
use read from "local/counter"
routes nav:
  home "/"
component App:
  state showing = true
  mutation saved as shape string
  resource first = theme("first") when showing as shape string else empty()
  resource second = theme("second") as shape string else empty()
  action hide:
    showing = false
  action spin:
    send saved = spin()
  action ask:
    send saved = ask()
  action link:
    send saved = read(label="linked")
  action again:
    nav = reset(nav, path("home"))
  view:
    column:
      text first
      text second
      button("Hide", press=hide, testId="hide")
      button("Spin", press=spin, testId="spin")
      button("Ask", press=ask, testId="ask")
      button("Reset", press=again, testId="reset")
"#,
        )
        .unwrap();
        let source = r#"
let asked, done, fail, count = 0;
function read(label) {
  __exact_turn_host("local/counter#read", JSON.stringify({ label }));
  return new Promise((resolve, reject) => { done = resolve; fail = reject; });
}
export function __exactLocalPump() {
  const reply = __exact_turn_host("poll", "");
  if (!reply) return false;
  const at = reply.indexOf(":") + 1;
  if (reply[at] === "+") done(JSON.parse(reply.slice(at + 1)));
  else fail(Error(reply.slice(at + 1)));
  return true;
}
export async function theme(name) {
  asked ??= read("theme");
  try { return name + " " + await asked + " " + ++count; }
  catch (e) { return name + " failed " + e.message; }
}
export function spin() { read("before timeout"); while (true) {} }
export async function ask() {
  read("before");
  await Promise.resolve();
  return read("after");
}
"#;
        open(&plan, source, actor)
    }

    /// The ticket, press and operation of each call for Kotlin. A ticket below zero cancels its call.
    type ModuleCall = (i64, u64, String);

    fn module_calls(session: &mut Session) -> Vec<ModuleCall> {
        decode_calls(&session.take_local_calls())
            .into_iter()
            .map(|(call, _)| call)
            .collect()
    }

    fn decode_calls(mut rest: &[u8]) -> Vec<(ModuleCall, &[u8])> {
        let mut calls = Vec::new();
        while let Some((length, tail)) = rest.split_first_chunk() {
            let (frame, tail) = tail.split_at(u32::from_le_bytes(*length) as usize);
            let mut texts = frame.get(16..).unwrap_or_default();
            let mut name = Vec::new();
            for _ in 0..2 {
                if let Some((length, tail)) = texts.split_first_chunk() {
                    let (text, tail) = tail.split_at(u32::from_le_bytes(*length) as usize);
                    name.push(std::str::from_utf8(text).unwrap());
                    texts = tail;
                }
            }
            let ticket = i64::from_le_bytes(frame[..8].try_into().unwrap());
            let press = frame
                .get(8..16)
                .map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap()));
            calls.push(((ticket, press, name.join("#")), texts));
            rest = tail;
        }
        calls
    }

    /// Wake the session until Kotlin has something to do.
    fn next_module_calls(session: &mut Session, rx: &mpsc::Receiver<()>) -> Vec<ModuleCall> {
        loop {
            let calls = module_calls(session);
            if !calls.is_empty() {
                return calls;
            }
            rx.recv_timeout(Duration::from_secs(10)).unwrap();
            // The host takes the module calls only after a wake that returns true.
            assert!(session.wake_window(1));
        }
    }

    fn wait_for_texts(
        session: &mut Session,
        mirror: &mut wire::Mirror,
        rx: &mpsc::Receiver<()>,
        expected: &[&str],
    ) {
        loop {
            if let Some(delta) = session.take_and_acknowledge_delta() {
                mirror.apply(&delta);
            }
            let texts = mirror.texts_under(mirror.roots[0]);
            if expected.iter().all(|e| texts.iter().any(|t| t == e)) {
                return;
            }
            rx.recv_timeout(Duration::from_secs(10))
                .unwrap_or_else(|_| panic!("{texts:?}"));
            session.wake_window(1);
        }
    }

    fn text(value: &str) -> Vec<u8> {
        exact_plan::Value::from(value).to_bytes()
    }

    #[test]
    fn actor_sources_share_one_module_call() {
        let (mut session, mut mirror, rx) = open_module_calls();
        let calls = next_module_calls(&mut session, &rx);
        let [(ticket, 0, name)] = &calls[..] else {
            panic!("{calls:?}")
        };
        assert_eq!(name, "local/counter#read");
        // The call outlives the resource that asked first.
        press(&mut session, &mut mirror, "hide", 2);
        assert_eq!(module_calls(&mut session), []);
        assert!(session.complete_local_call(*ticket as u64, Some(text("dark")), 3));
        wait_for_texts(&mut session, &mut mirror, &rx, &["second dark 2"]);
        assert!(!session.complete_local_call(*ticket as u64, Some(text("late")), 4));
    }

    #[test]
    fn a_failed_module_call_rejects_in_the_actor() {
        let (mut session, mut mirror, rx) = open_module_calls();
        let ticket = next_module_calls(&mut session, &rx)[0].0 as u64;
        assert!(session.answer_local_call(ticket, Err(Some("Locked no key")), 2));
        wait_for_texts(
            &mut session,
            &mut mirror,
            &rx,
            &["first failed Locked no key", "second failed Locked no key"],
        );
    }

    #[test]
    fn an_empty_module_reply_rejects_the_shared_promise_once() {
        let (mut session, mut mirror, rx) = open_module_calls();
        let ticket = next_module_calls(&mut session, &rx)[0].0 as u64;
        assert!(session.complete_local_call(ticket, Some(vec![]), 2));
        assert!(!session.complete_local_call(ticket, Some(text("late")), 3));
        wait_for_texts(
            &mut session,
            &mut mirror,
            &rx,
            &[
                "first failed targetGone the screen that asked has gone",
                "second failed targetGone the screen that asked has gone",
            ],
        );
    }

    #[test]
    fn reset_cancels_the_module_call_of_the_old_actor() {
        let (mut session, mut mirror, rx) = open_module_calls();
        let old = next_module_calls(&mut session, &rx)[0].0;
        press(&mut session, &mut mirror, "reset", 2);
        assert_eq!(module_calls(&mut session), [(-old, 0, String::new())]);
        assert!(!session.complete_local_call(old as u64, Some(text("previous user")), 3));
        let calls = next_module_calls(&mut session, &rx);
        let [(new, ..)] = calls[..] else {
            panic!("{calls:?}")
        };
        assert!(session.complete_local_call(new as u64, Some(text("dark")), 4));
        wait_for_texts(
            &mut session,
            &mut mirror,
            &rx,
            &["first dark 1", "second dark 2"],
        );
    }

    #[test]
    fn a_fault_cancels_the_module_call_of_the_actor() {
        let (mut session, mut mirror, rx) = open_module_calls();
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        session.wake_data_actor(1);
        let ticket = module_calls(&mut session)[0].0;
        press(&mut session, &mut mirror, "spin", 2);
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        // The worker has retired the realm. Its notification is still in the queue.
        assert!(!session.complete_local_call(ticket as u64, Some(text("late")), 3));
        assert!(session.wake_window(4));
        assert_eq!(module_calls(&mut session), [(-ticket, 0, String::new())]);
        assert_eq!(module_calls(&mut session), []);
    }

    #[test]
    fn only_calls_before_the_first_await_carry_the_press() {
        for actor in [&["theme", "spin", "ask"][..], &["theme", "spin"]] {
            let (mut session, mut mirror, rx) = open_module_calls_with(actor);
            next_module_calls(&mut session, &rx);
            press(&mut session, &mut mirror, "ask", 2);
            let calls = next_module_calls(&mut session, &rx);
            assert!(matches!(calls[..], [(_, 1.., _), (_, 0, _)]), "{calls:?}");
        }
    }

    #[test]
    fn a_wake_reports_the_module_call_that_another_pump_took() {
        let (mut session, _mirror, rx) = open_module_calls();
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        session.wake_data_actor(1);
        assert!(session.wake_window(1));
        assert_eq!(module_calls(&mut session).len(), 1);
        assert!(!session.wake_window(1));
    }

    #[test]
    fn a_fault_before_dispatch_sends_nothing_to_kotlin() {
        let (mut session, mut mirror, rx) = open_module_calls();
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        session.wake_data_actor(1);
        press(&mut session, &mut mirror, "spin", 2);
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(module_calls(&mut session), []);
        session.wake_data_actor(3);
        assert_eq!(module_calls(&mut session), []);
    }

    fn generated_app(
        manifest: &str,
        view: &str,
        script: &str,
    ) -> (Session, wire::Mirror, mpsc::Receiver<()>) {
        use std::fs;
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name);
        if manifest.contains("local/counter") {
            let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/native-calls-demo");
            fs::create_dir_all(path("modules/counter/android")).unwrap();
            for file in [
                "modules/counter/module.contract",
                "modules/counter/android/CounterBoxModule.kt",
            ] {
                fs::copy(fixture.join(file), path(file)).unwrap();
            }
        }
        fs::write(path("app.json"), manifest).unwrap();
        fs::write(path("app.contract"), view).unwrap();
        fs::write(path("app.ts"), script).unwrap();
        let output = path("app.plan");
        assert_eq!(
            contract::build_command::run(&[
                path("app.contract").display().to_string(),
                "-o".into(),
                output.display().to_string(),
                "--target".into(),
                "android".into()
            ]),
            std::process::ExitCode::SUCCESS
        );
        let plan = exact_plan::Plan::decode(&fs::read(output).unwrap()).unwrap();
        open_bytes(&plan, fs::read(path("app.ibc")).unwrap(), &["notes"])
    }

    #[test]
    #[ignore = "requires exact-ts-build and its TypeScript tools"]
    fn the_first_press_skips_the_initializers_location_request() {
        let (mut session, mut mirror, rx) = generated_app(
            r#"{
      "app":{"id":"example.actor.position","name":"Position"},
      "modules":["app-sources"], "packages":["@exact/location"], "grants":["geolocation"],
      "permissions":{"android.permission.ACCESS_COARSE_LOCATION":"Shows nearby places."},
      "dataActor":{"scope":"session-reset","sources":["notes"]}
    }"#,
            r#"
component App:
  mutation place as shape string
  action locate:
    send place = notes()
  view:
    button "Find me" press=locate testId="locate"
"#,
            r#"
import { getCurrentPosition } from "@exact/location"
const first = Promise.resolve().then(() => getCurrentPosition())
export async function notes(): Promise<string> {
  const second = getCurrentPosition()
  return (await first).status + (await second).status
}
"#,
        );
        press(&mut session, &mut mirror, "locate", 1);
        let calls = next_module_calls(&mut session, &rx);
        assert!(matches!(calls[..], [(_, 0, _), (_, 1.., _)]), "{calls:?}");
    }

    #[test]
    #[ignore = "requires exact-ts-build and its TypeScript tools"]
    fn generated_package_call_passes_bytes_to_kotlin() {
        let (mut session, mut mirror, rx) = generated_app(
            r#"{
      "app":{"id":"example.actor.bridge","name":"Bridge"},
      "modules":["app-sources"], "packages":["@exact/clipboard"], "grants":["clipboard.write"],
      "dataActor":{"scope":"session-reset","sources":["notes"]}
    }"#,
            r#"
component App:
  resource line = notes() as shape string else empty()
  view:
    text line
"#,
            r#"
import { writePng } from "@exact/clipboard"
export async function notes(): Promise<string> {
  await writePng({png: new Uint8Array([7, 0, 255])})
  return "done"
}
"#,
        );
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(session.wake_window(1));
        let bytes = session.take_local_calls();
        let calls = decode_calls(&bytes);
        let [((ticket, 0, name), payload)] = calls.as_slice() else {
            panic!("{calls:?}");
        };
        assert_eq!(name, "local/@exact/clipboard#writePng");
        let (arrays, _) = exact_js_ibex::carrier::arrays::split(payload).unwrap();
        assert_eq!(arrays, [&[7, 0, 255][..]]);
        assert!(session.complete_local_call(
            *ticket as u64,
            Some(exact_plan::Value::Unit.to_bytes()),
            2
        ));
        wait_for_texts(&mut session, &mut mirror, &rx, &["done"]);
    }

    #[test]
    #[ignore = "requires exact-ts-build and its TypeScript tools"]
    fn hiding_the_second_actor_resource_ends_only_its_loop() {
        let (mut session, mut mirror, rx) = generated_app(
            r#"{
      "app":{"id":"example.actor.stream","name":"Stream"},
      "modules":["app-sources"], "packages":["local/counter"],
      "dataActor":{"scope":"session-reset","sources":["notes"]}
    }"#,
            r#"
component App:
  state live = true
  resource first = notes("a") as shape string else empty()
  resource second = notes("b") when live as shape string else empty()
  action hide:
    live = false
  view:
    column:
      text first
      text second
      button "Hide" press=hide testId="hide"
"#,
            r#"
import { samples } from "local/counter"
let closed = ""
export async function notes(key:string): Promise<string> {
  try {
    for await (const value of samples()) return key + value + closed
  } finally {
    closed += key
  }
  return ""
}
"#,
        );
        let mut calls = next_module_calls(&mut session, &rx);
        if calls.len() == 1 {
            calls.extend(next_module_calls(&mut session, &rx));
        }
        let [(first, ..), (second, ..)] = calls[..] else {
            panic!("{calls:?}")
        };
        press(&mut session, &mut mirror, "hide", 2);
        assert_eq!(module_calls(&mut session), [(-second, 0, String::new())]);
        assert_eq!(
            session.publish_local_sample(first as u64, 1, &text("1"), 3),
            Some(exact_engine_api::Verdict::Accepted)
        );
        wait_for_texts(&mut session, &mut mirror, &rx, &["a1b"]);
    }
}
