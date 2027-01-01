//! The client beside a package that both parts of app.ts call.
use super::*;
use crate::providers::{Context, Fields, Json, Package, Service, Services, SessionGrants, Target};
use exact_module_schema::local;

/// It says what it runs. "held" waits for the test.
struct Meter(mpsc::Sender<String>, mpsc::Receiver<()>);

impl Service for Meter {
    fn invoke(&mut self, call: &Context, name: &str, args: &Fields) -> Result<Json, String> {
        let word = args["word"].as_str().unwrap();
        self.0.send(format!("{name} {word}")).unwrap();
        if word == "held" {
            self.1.recv_timeout(WAIT).unwrap();
            self.0.send(format!("over {}", call.cancelled())).unwrap();
        }
        Ok(format!("{word} read").into())
    }
}

const IMPORT: &str = r#"import { read } from "local/meter";
export const live = () => "";
export const reply = () => "";
export const more = () => read({ word: "more" });
export const hold = () => read({ word: "held" });
export const plain = () => read({ word: "plain" });
"#;

/// What the build makes of the calls in `IMPORT`.
const CALLS: &str = r#"
const asked = new Map();
const meter = word => new Promise((resolve, reject) => {
  asked.set(__exact_turn_host("local/meter#read", JSON.stringify({ word })), [resolve, reject]);
});
function __exactLocalPump() {
  const text = __exact_turn_host("poll", "");
  if (!text) return false;
  const [, id, kind, body] = /^(\d+):(.)(.*)$/.exec(text);
  const [resolve, reject] = asked.get(id);
  kind === "+" ? resolve(JSON.parse(body)) : reject(new Error(body));
  return true;
}
it.more = () => meter("more"); it.hold = () => meter("held"); it.plain = () => meter("plain");"#;

/// What a test sees of `Meter`.
struct Metered {
    page: Page<Services>,
    events: mpsc::Receiver<String>,
    release: mpsc::Sender<()>,
}

/// A window of the app in `root`, which gets what it needs for `local/meter`. `pressed` says
/// whether the package answers only a press.
fn metered(
    root: &std::path::Path,
    module: &[u8],
    store: Option<Arc<dyn SecretStore>>,
    pressed: bool,
) -> Metered {
    std::fs::create_dir_all(root.join("modules/meter/linux")).unwrap();
    for (file, text) in [
        ("modules/meter/linux/lib.rs", "// boundary double"),
        (
            "modules/meter/module.contract",
            "module:\n  async read(word: string) -> string\n",
        ),
        (
            "app.json",
            r#"{"app":{"id":"test.meter","name":"Meter"},"packages":["local/meter"]}"#,
        ),
        ("app.contract", APP),
        ("app.ts", IMPORT),
    ] {
        std::fs::write(root.join(file), text).unwrap();
    }
    let plan = contract::compile_path(&root.join("app.contract")).unwrap();
    let (entered, events) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let mut schema = local::load(root, "local/meter", Target::Linux).unwrap();
    schema.operations[0].requires_user_activation = pressed;
    let package = Package {
        schema,
        open: Box::new(move || Box::new(Meter(entered, held))),
        library: None,
    };
    let grants = SessionGrants::default();
    let mut calls = Services::start(&plan, vec![package], grants, None, Target::Linux).unwrap();
    let (files, network) = (Default::default(), Network::new(true));
    let keep = keeping(store);
    let actor = calls.run_client(&plan, module.to_vec(), sources(), files, keep, network);
    calls.keep(actor.unwrap());
    Metered {
        page: Page::with(plan, calls),
        events,
        release,
    }
}

#[test]
fn the_client_ends_once_while_a_package_is_still_at_work() {
    let dir = tempfile::tempdir().unwrap();
    let (server, address) = listen();
    let grants = [format!("net.websocket ws://{address}")];
    let module = module(&(TALK.replace("ADDRESS", &address) + CALLS), &grants, &[]);
    let talk = |page: &mut Page<_>| {
        page.asks("ask", "asked");
        let mut peer = accept(&server);
        peer.accept(TOOK_V1);
        // Only an open connection sends a close frame.
        peer.send(0x81, b"hi");
        assert_eq!(peer.receive(), (1, b"hi".into()));
        peer
    };
    let Metered {
        mut page,
        events,
        release,
    } = metered(dir.path(), &module, None, true);
    let next = || events.recv_timeout(WAIT).unwrap();
    page.asks("again", "more read");
    page.press("plain");
    page.until("other", "plain read");
    assert_eq!([next(), next()], ["read more", "read plain"]);

    let mut old = talk(&mut page);
    page.press("hold");
    assert_eq!(next(), "read held");
    page.press("reset");
    assert_eq!(page.host.text("held").unwrap(), RETIRED);
    assert_eq!(old.receive(), (8, b"\x03\xe8".into()));
    old.ends();
    release.send(()).unwrap();
    assert_eq!(next(), "over true");

    // The new client has the package too.
    page.asks("again", "more read");
    assert_eq!(next(), "read more");
    let mut new = talk(&mut page);
    page.press("hold");
    assert_eq!(next(), "read held");
    drop(page);
    assert_eq!(new.receive(), (8, b"\x03\xe8".into()));
    new.ends();
    release.send(()).unwrap();
    assert_eq!(next(), "over true");
}

#[test]
fn a_press_ends_at_the_first_await_of_the_client() {
    let dir = tempfile::tempdir().unwrap();
    let late = r#"it.hold = async () => { await null; return meter("late"); };"#;
    let module = module(&format!("{CALLS}\n{late}"), &[], &[]);
    let metered = metered(dir.path(), &module, None, true);
    let (mut page, events) = (metered.page, metered.events);
    page.asks("again", "more read");
    page.press("hold");
    let refused = r#"[js:runtime] hold: Error: UserActivationRequired { operation: "read" }"#;
    page.until("held", refused);
    drop(page);
    assert_eq!(events.iter().collect::<Vec<_>>(), ["read more"]);
}

#[test]
fn an_answer_for_a_client_that_ran_too_long_does_not_reach_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let module = module(
        &format!("{CALLS}\nit.reply = () => {{ for (;;); }};"),
        &[],
        &[],
    );
    let Metered {
        mut page,
        events,
        release,
    } = metered(dir.path(), &module, None, false);
    let next = || events.recv_timeout(WAIT).unwrap();
    page.press("hold");
    assert_eq!(next(), "read held");
    page.press("ask");
    let deadline = Instant::now() + WAIT;
    while page.host.text("why").as_deref() == Some("none") {
        assert!(Instant::now() < deadline, "the client still runs");
        let _ = page.woken.recv_timeout(Duration::from_millis(50));
        page.host.settle().unwrap();
        page.host.frame().unwrap();
    }

    // The first request of the next client has the number that the held one had.
    page.press("again");
    std::thread::sleep(Duration::from_millis(100));
    release.send(()).unwrap();
    page.until("told", "more read");
    assert_eq!([next(), next()], ["over true", "read more"]);
}

#[test]
fn the_other_sources_send_requests_and_keep_secrets_beside_a_package() {
    let (server, address) = listen();
    let sends = r#"
it.plain = async () => {
  await write("session.refresh", "token-1");
  const { body } = await fetch("http://ADDRESS/note", { method: "POST" });
  const word = await meter(new TextDecoder().decode(body));
  return `${word}, kept ${(await read("session.refresh")).length}`;
};"#;
    let imports =
        "import { fetch } from \"exact:http\";\nimport { read, write } from \"exact:secrets\";---";
    let script = format!("{imports}{CALLS}{}", sends.replace("ADDRESS", &address));
    let grants = [format!("net.fetch http://{address}")];
    let module = module(&script, &grants, &["session.refresh"]);
    let store: Arc<dyn SecretStore> = Arc::new(Kept::new(|| Ok(OAuthMemoryStore::new())));
    let dir = tempfile::tempdir().unwrap();
    let Metered {
        mut page,
        events: _events,
        ..
    } = metered(dir.path(), &module, Some(store), false);
    page.press("plain");
    let (mut stream, line) = request(&server);
    assert_eq!(line, "POST /note HTTP/1.1");
    answer(&mut stream, "note").unwrap();
    page.until("other", "note read, kept 7");

    page.press("plain");
    let (mut last, _) = request(&server);
    drop(page);
    ends(&mut last);
}
