//! A mutation that an action sends can request over `exact:http`. The owner thread never waits.
#![cfg(all(exact_app_http, exact_local_calls, feature = "ibex-carrier"))]

use exact_android::app_http::Step;
use exact_android::{encode_http_headers, FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, Viewport};
use exact_plan::Value;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;
use wire::Mirror;

mod wire;

#[cfg(exact_app_download)]
#[path = "app_http/download.rs"]
mod download;
#[cfg(exact_app_upload)]
#[path = "app_http/upload.rs"]
mod upload;

const CONTRACT: &str = r#"
component App:
  resource preview = save("https://127.0.0.1:4433/preview") as shape string else empty()
  mutation saved as shape string
  action persist(url: string):
    send saved = save(url)
  view:
    column:
      text `Preview ${preview}`
      text `Saved ${saved ?? "nothing"}`
      button press=persist("https://127.0.0.1:4433/items") testId="save":
        text "Save"
      button press=persist("https://127.0.0.1:4434/items") testId="other":
        text "Other"
"#;

const SOURCE: &str = r#"import { fetch } from "exact:http";
function save(url) {
    try {
        const reply = fetch(url, { method: "PUT", headers: { "x-trace": "abc" }, body: "note" });
        return reply.status + ":" + reply.headers["x-id"] + ":" + new Uint8Array(reply.body).join(",");
    } catch (e) { return "refused:" + (e.reason || e.message); }
}
export { save };"#;

struct App {
    session: Session,
    mirror: Mirror,
    /// The steps of the client with their data.
    steps: mpsc::Receiver<(Step, u64, Vec<u8>)>,
    woken: mpsc::Receiver<()>,
}

/// The answers to every step but `Open` and `Close`.
type Answer = Box<dyn Fn(Step, &[u8]) -> Option<Vec<u8>> + Send + Sync>;

/// The client takes each body and answers `Head` and `Read` through `answer`.
fn open(answer: impl Fn(Step) -> Option<Vec<u8>> + Send + Sync + 'static) -> App {
    let plan = contract::compile(CONTRACT).unwrap();
    let answer = move |step, _: &[u8]| match step {
        Step::Write => Some(Vec::new()),
        _ => answer(step),
    };
    boot(&plan, SOURCE, &["save"], &[], Box::new(answer))
}

/// The app may request from one origin, and `files` adds its `fs` lines.
fn boot(
    plan: &exact_plan::Plan,
    source: &str,
    exports: &[&str],
    files: &[&str],
    answer: Answer,
) -> App {
    let range = source.rfind("export {").unwrap()..source.len();
    let bindings: Vec<_> = (exports.iter())
        .map(|name| (name.to_string(), name.to_string()))
        .collect();
    let grants = [&["net.fetch https://127.0.0.1:4433"], files].concat();
    let grants: Vec<String> = grants.into_iter().map(String::from).collect();
    let input = exact_js_ibex_compile::BundleInput::admit(source, range.clone(), &bindings)
        .unwrap()
        .with_http();
    let module = exact_js_ibex_compile::compile_bundle("app.bundle.mjs", &input, Some(range))
        .unwrap()
        .with_fetch_grants(&grants);
    let mut session = Session::boot_with_kept_and_ibc(
        &plan.encode(),
        1,
        Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        },
        SafeAreaInsets::default(),
        FixedMeasure,
        None,
        Some(module.bytes),
    )
    .unwrap();
    let (seen, steps) = mpsc::channel();
    let (wake, woken) = mpsc::channel();
    let client = move |step: Step, id: u64, data: &[u8]| {
        let _ = seen.send((step, id, data.to_vec()));
        let answered = !matches!(step, Step::Open | Step::Close);
        answered.then(|| answer(step, data)).flatten()
    };
    let wake = Mutex::new(wake);
    session.install_app_http(
        Arc::new(client),
        Arc::new(move || {
            let _ = wake.lock().unwrap().send(());
        }),
    );
    #[cfg(exact_app_library)]
    session.install_no_app_libraries(0);
    let mut mirror = Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    App {
        session,
        mirror,
        steps,
        woken,
    }
}

impl App {
    fn press(&mut self, id: &str) {
        let node = self.mirror.by_test_id(id).unwrap();
        let generation = self.mirror.nodes[&node].generation;
        let revision = self.mirror.revision;
        assert!(self.session.press(revision, node, generation, 1));
    }

    fn wake(&mut self) {
        self.woken.recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(self.session.wake_app_http(2));
    }

    /// What the page shows once the worker has answered.
    fn answered(&mut self) -> Vec<String> {
        self.wake();
        let delta = self.session.take_and_acknowledge_delta().unwrap();
        self.mirror.apply(&delta);
        self.mirror.texts_under(self.mirror.roots[0])
    }

    fn step(&self) -> (Step, u64, Vec<u8>) {
        self.steps.recv_timeout(Duration::from_secs(20)).unwrap()
    }
}

#[test]
fn a_sent_mutation_requests_once_and_a_resource_never() {
    let parts = Mutex::new(vec![vec![], b"\xff".to_vec(), b"\x01\x02".to_vec()]);
    let mut app = open(move |step| match step {
        Step::Head => {
            let headers = [(":status", "201"), ("X-Id", "7")];
            Some(encode_http_headers(&headers.map(|(n, v)| (n.into(), v.into()))).unwrap())
        }
        _ => parts.lock().unwrap().pop(),
    });
    let shown = app.mirror.texts_under(app.mirror.roots[0]);
    assert!(shown[0].starts_with("Preview refused:"), "{shown:?}");
    assert!(!app.session.wake_app_http(2), "the worker posted nothing");
    app.press("save");
    let shown = app.answered();
    assert_eq!(shown[1], "Saved 201:7:1,2,255");
    let (step, id, frame) = app.step();
    assert_eq!((step, id), (Step::Open, 1));
    assert_eq!(frame[..13], [0, 0, 0, 0, 0, 0, 0, 4, 4, 127, 0, 0, 1]);
    for part in ["PUT", "https://127.0.0.1:4433/items", "x-trace", "abc"] {
        assert!(
            frame.windows(part.len()).any(|w| w == part.as_bytes()),
            "{part}"
        );
    }
    assert_eq!(app.step(), (Step::Write, 1, b"note".to_vec()));
    for expected in [Step::Head, Step::Read, Step::Read, Step::Read, Step::Close] {
        assert_eq!((app.step().0, id), (expected, 1));
    }

    app.press("other");
    let shown = app.answered();
    assert!(shown[1].starts_with("Saved refused:"), "{shown:?}");
    assert!(app.steps.try_recv().is_err(), "no grant covers this origin");
}

#[test]
fn a_failed_request_reports_the_clients_message() {
    let error = [(":error".to_owned(), "Connection reset".to_owned())];
    let mut app = open(move |_| Some(encode_http_headers(&error).unwrap()));
    app.press("save");
    let shown = app.answered();
    assert!(shown[1].contains("Connection reset"), "{shown:?}");
    let steps = [(); 4].map(|_| app.step().0);
    assert_eq!(steps, [Step::Open, Step::Write, Step::Head, Step::Close]);
}

#[test]
fn closing_the_session_ends_a_waiting_request() {
    let (closed, wait) = mpsc::channel::<()>();
    let wait = Mutex::new(wait);
    let mut app = open(move |_| {
        // Ends when the test lets go of the other end.
        let _ = wait.lock().unwrap().recv();
        None
    });
    app.press("save");
    let steps = [(); 3].map(|_| app.step().0);
    assert_eq!(steps, [Step::Open, Step::Write, Step::Head]);
    assert!(
        app.woken.try_recv().is_err(),
        "the press returned before the server answered"
    );
    drop(app.session);
    assert_eq!(
        app.steps.recv_timeout(Duration::from_secs(20)).unwrap().0,
        Step::Close
    );
    drop(closed);
}

/// The plan of `CONTRACT` in an app with one module, which `app.ts` calls.
fn probe_plan() -> exact_plan::Plan {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let path = app.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        app.path().join(name)
    };
    write(
        "app.json",
        r#"{"app":{"id":"example.probe","name":"Probe"},"packages":["local/probe"]}"#,
    );
    let module = "module:\n  async read(label: string) -> string\n";
    write("modules/probe/module.contract", module);
    let calls = "import { read } from \"local/probe\";\nexport function save(url: string) { return read({ label: url }); }";
    write("app.ts", calls);
    contract::compile_path(&write("app.contract", CONTRACT)).unwrap()
}

/// The worker stays in the turn of the press until the request ends.
#[test]
fn a_press_ends_with_the_first_request() {
    let mut kept = Vec::new();
    for (request, answers) in [
        (r#"await fetch(url, "GET");"#, true),
        ("fetch(url, {});", true),
        ("try { await fetch(url, {}); } catch {}", false),
        (r#"try { await fetch(url, "GET"); } catch {}"#, false),
    ] {
        // What `exact-ts-build` makes of an import of `read`.
        let source = r#"import { fetch } from "exact:http";
function read(label) {
    __exact_turn_host("local/probe#read", JSON.stringify({ label }));
}
async function save(url) {
    if (url.endsWith("preview")) return "preview";
    read("before");
    REQUEST
    read("after");
    return new Promise(() => {});
}
function __exactLocalPump() { return false; }
export { save, __exactLocalPump };"#;
        let bodies = Mutex::new(vec![vec![], b"done".to_vec()]);
        let head = encode_http_headers(&[(":status".into(), "200".into())]).unwrap();
        let answer = move |step, _: &[u8]| match step {
            Step::Head => answers.then(|| head.clone()),
            _ => bodies.lock().unwrap().pop(),
        };
        let mut app = boot(
            &probe_plan(),
            &source.replace("REQUEST", request),
            &["save", "__exactLocalPump"],
            &[],
            Box::new(answer),
        );
        app.press("save");
        app.wake();
        let frames = app.session.take_local_calls();
        let size = 4 + u32::from_le_bytes(frames[..4].try_into().unwrap()) as usize;
        let press = |frame, label| {
            let options = Value::record(vec![Value::from(label)]);
            wire::local_call(frame, "local/probe", "read", Value::list(vec![options])).1
        };
        assert_ne!(press(&frames[..size], "before"), 0, "{request}");
        if press(&frames[size..], "after") != 0 {
            kept.push(request);
        }
    }
    assert!(kept.is_empty(), "these keep the press: {kept:?}");
}

#[test]
fn a_call_can_ask_a_module_between_two_requests() {
    // What `exact-ts-build` makes of the import above.
    let source = r#"import { fetch } from "exact:http";
let finish, address;
function save(url) {
    let text;
    try { text = fetch(url, "GET"); } catch (e) { return "refused"; }
    address = url;
    __exact_turn_host("local/probe#read", JSON.stringify({ label: text }));
    return new Promise((resolve) => { finish = resolve; });
}
function __exactLocalPump() {
    const reply = __exact_turn_host("poll", "");
    if (!reply) return false;
    finish(JSON.parse(reply.slice(3)) + " " + fetch(address, "GET"));
    return true;
}
export { save, __exactLocalPump };"#;
    let bodies = Mutex::new(vec![vec![], b"second".to_vec(), vec![], b"first".to_vec()]);
    let answer = move |step, _: &[u8]| match step {
        Step::Head => Some(encode_http_headers(&[(":status".into(), "200".into())]).unwrap()),
        _ => bodies.lock().unwrap().pop(),
    };
    let mut app = boot(
        &probe_plan(),
        source,
        &["save", "__exactLocalPump"],
        &[],
        Box::new(answer),
    );
    app.press("save");
    app.wake();
    let (ticket, _) = wire::local_call(
        &app.session.take_local_calls(),
        "local/probe",
        "read",
        Value::list(vec![Value::record(vec![Value::from("first")])]),
    );
    let answer = Value::from("asked").to_bytes();
    assert!(app.session.complete_local_call(ticket, Some(answer), 3));
    assert_eq!(app.answered()[1], "Saved asked second");
}

/// TypeScript reads the code of a module's failure in a resource and in a mutation.
#[cfg(exact_android_open_url)]
#[test]
fn a_module_failure_keeps_its_code() {
    use std::ffi::c_void;
    use std::ptr::null;
    extern "C" {
        fn Java_exact_android_LocalCalls_complete(
            env: *const c_void,
            class: *const c_void,
            session: i64,
            id: i64,
            reply: *const c_void,
            failure: i32,
            now: i64,
        ) -> u8;
    }
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let path = app.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    };
    let config = r#"{"app":{"id":"example.probe","name":"Probe"},"packages":["local/probe"]}"#;
    write("app.json", config);
    let module = "module:\n  async read(label: string) -> string\n";
    write("modules/probe/module.contract", module);
    let calls = "import { read } from \"local/probe\";\nexport async function save(url: string) { try { return await read({ label: url }); } catch (e) { return `code ${(e as { code?: string }).code}`; } }";
    write("app.ts", calls);
    let plan = contract::compile_path(&write("app.contract", CONTRACT)).unwrap();
    // What `exact-ts-build` makes of the import above.
    let source = r#"let finish;
function save(url) {
    __exact_turn_host("@open", "");
    __exact_turn_host("local/probe#read", JSON.stringify({ label: url }));
    return new Promise((resolve) => { finish = resolve; });
}
function __exactLocalPump() {
    const reply = __exact_turn_host("poll", "");
    if (!reply) return false;
    const coded = reply.charAt(2) === "!";
    finish("code " + (coded ? reply.slice(3, reply.indexOf(" ")) : undefined));
    return true;
}
export { save, __exactLocalPump };"#;
    let exports = ["save", "__exactLocalPump"];
    for (failure, code) in [(2, "TooLarge"), (3, "PermissionDenied"), (0, "undefined")] {
        let mut app = boot(&plan, source, &exports, &[], Box::new(|_, _| None));
        let fail = |app: &mut App, label: &str| {
            let (ticket, _) = wire::local_call(
                &app.session.take_local_calls(),
                "local/probe",
                "read",
                Value::list(vec![Value::record(vec![Value::from(label)])]),
            );
            let (none, session) = (null(), &raw mut app.session as i64);
            // SAFETY: the handle is a live session, and a null reply reads nothing from the environment.
            let accepted = unsafe {
                Java_exact_android_LocalCalls_complete(
                    none,
                    none,
                    session,
                    ticket as i64,
                    none,
                    failure,
                    3,
                )
            };
            assert_eq!(accepted, 1);
        };
        fail(&mut app, "https://127.0.0.1:4433/preview");
        let delta = app.session.take_and_acknowledge_delta().unwrap();
        app.mirror.apply(&delta);
        app.press("save");
        app.wake();
        fail(&mut app, "https://127.0.0.1:4433/items");
        let shown = app.answered();
        assert_eq!(
            shown[..2],
            [format!("Preview code {code}"), format!("Saved code {code}")]
        );
    }
}

#[cfg(feature = "app-modules")]
#[test]
fn worker_reads_the_same_stream_until_an_empty_end() {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let path = app.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    };
    write(
        "app.json",
        r#"{"app":{"id":"example.probe","name":"Probe"},"packages":["local/probe"]}"#,
    );
    write(
        "modules/probe/module.contract",
        "module:\n  stream samples: string lossless(2)\n",
    );
    write(
        "app.ts",
        r#"import { samples } from "local/probe";
export async function save(url: string) {
    let text = "";
    for await (const value of samples()) text += value;
    return text;
}"#,
    );
    let plan = contract::compile_path(&write("app.contract", CONTRACT)).unwrap();
    let source = r#"import { fetch } from "exact:http";
let finish;
async function save(url) {
    if (url.endsWith("preview")) return "preview";
    const stream = __exact_turn_host("@stream local/probe#samples", "{}");
    let text = "";
    for (;;) {
        const values = await new Promise(resolve => { finish = resolve });
        if (!values.length) return text || "empty";
        text += values[0];
        __exact_turn_host("@next", stream);
    }
}
function __exactLocalPump() {
    const reply = __exact_turn_host("poll", "");
    if (!reply) return false;
    finish(JSON.parse(reply.slice(3)));
    return true;
}
export { save, __exactLocalPump };"#;
    let mut app = boot(
        &plan,
        source,
        &["save", "__exactLocalPump"],
        &[],
        Box::new(|_, _| None),
    );
    for value in [None, Some("seen")] {
        app.press("save");
        app.wake();
        let (id, activation) = wire::local_call(
            &app.session.take_local_calls(),
            "local/probe",
            "samples",
            Value::list(vec![]),
        );
        assert_eq!(activation, u64::MAX);
        if let Some(text) = value {
            let sample = Value::from(text).to_bytes();
            assert_eq!(
                app.session.publish_local_sample(id, 1, &sample, 3),
                Some(exact_engine_api::Verdict::Accepted)
            );
            app.wake();
            let next = app.session.take_local_calls();
            assert_eq!(&next[4..12], &(-(id as i64)).to_le_bytes());
            assert_eq!(&next[12..], &2u64.to_le_bytes());
        }
        assert!(app.session.complete_local_call(id, Some(vec![]), 4));
        assert_eq!(
            app.answered()[1],
            format!("Saved {}", value.unwrap_or("empty"))
        );
    }
}
