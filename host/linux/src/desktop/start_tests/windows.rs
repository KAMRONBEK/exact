//! Two windows of an app with a native module and the clipboard.
use super::*;
use crate::providers::{Context, Fields, Json, Package, Sender as Values, Service};
use exact_module_schema::{local, Target as Host};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const FEED: &str = r#"use watch, read from "local/feed"
routes nav:
  home "/"
  note "/notes/:id"
component App:
  resource heard = watch(place=top(nav).name) as shape string else empty()
  mutation asked as shape string then told on failed(e):
    answer = "failed"
  state answer = "nothing"
  action told:
    answer = match asked { case some(v) => v, case none => "nothing" }
  action ask:
    send asked = read(word="tea")
  action crash:
    send asked = read(word="panic")
  action copy:
    copyText(heard)
  action another:
    openWindow(path("note", "1"), reuse=false)
  view:
    column:
      head title=`Feed ${top(nav).name}`
      text `hears ${heard}`
      text `got ${answer}`
      button "Ask" press=ask
      button "Crash" press=crash
      button "Copy" press=copy
      button "Open" press=another
"#;

const MODULE: &str = "module:
  stream watch(place: string): string lossless(8)
  async read(word: string) -> string
";

/// The streams that are open, by the number of their provider.
type Streams = Arc<Mutex<BTreeMap<u32, Values<Json>>>>;

struct Feed(u32, Streams);

impl Service for Feed {
    fn invoke(&mut self, ctx: &Context, operation: &str, args: &Fields) -> Result<Json, String> {
        if operation == "watch" {
            let values = ctx.sender()?;
            values.send(format!("{} at {}", self.0, args["place"].as_str().unwrap()).into())?;
            self.1.lock().unwrap().insert(self.0, values);
            return Ok(Json::Null);
        }
        assert_ne!(args["word"], "panic", "this provider fails");
        Ok(format!("{} {}", self.0, args["word"].as_str().unwrap()).into())
    }
}

/// `source` with a button that opens another window, and the name of the window's route.
fn opening(source: &str) -> String {
    let another = "  action another:\n    openWindow(path(\"note\", \"1\"), reuse=false)\n";
    let shows = "      button \"Open\" press=another\n      text `at ${top(nav).name}`\n";
    source
        .replace("  action copy:", &format!("{another}  action copy:"))
        .replace("      text words", &format!("{shows}      text words"))
}

#[test]
fn an_embedded_app_cannot_open_a_second_window() {
    let root = tempfile::tempdir().unwrap();
    let (bundle, release) = pack(root.path(), &opening(NOTE));
    let release = serde_json::to_vec(&release).unwrap();
    let refused = present_providers(embedded(&bundle, &release, root.path())).unwrap_err();
    assert!(refused.contains("Remove `openWindow`"), "{refused}");
}

/// What `--verify` says of the packaged app.
#[cfg(any(feature = "queries", not(feature = "sends")))]
fn verify(root: &Path, bundle: &[u8], release: &[u8]) -> Result<(), String> {
    let (app, plan) = api::providers::decode(bundle, Sha256::digest(bundle).into())?;
    let linked = || {
        Ok(Linked {
            release,
            packages: vec![],
            factories: &[],
        })
    };
    let launch = Launch {
        flag: Some("--verify".into()),
        folder: Some(root),
        ..Default::default()
    };
    provider_windows(app, plan, linked, launch)
}

#[cfg(not(feature = "sends"))]
#[test]
fn seeded_verify_refuses_an_app_whose_transport_is_not_linked() {
    let root = tempfile::tempdir().unwrap();
    let sends = r#"routes nav:
  home "/"
source reply() -> string:
  url "http://127.0.0.1:1/reply"
  method "POST"
component App:
  mutation sent as shape string
  action copy:
    copyText("Two teas")
    send sent = reply()
  action another:
    openWindow(path("home"), reuse=false)
  view:
    column:
      button "Copy" press=copy
      button "Open" press=another
"#;
    let (bundle, release) = pack(root.path(), sends);
    let release = serde_json::to_vec(&release).unwrap();
    assert_eq!(
        verify(root.path(), &bundle, &release).unwrap_err(),
        "This Linux presenter lacks the required HTTP transport"
    );
}

#[cfg(all(
    feature = "queries",
    not(any(feature = "query-secrets", feature = "query-files"))
))]
#[test]
fn seeded_verify_refuses_an_app_whose_queries_need_a_store_that_is_not_linked() {
    for (grants, repair) in [
        ("", None),
        ("secret.keep token", Some(api::live::SECRETS_REPAIR)),
        ("fs.read app:/data", Some(api::live::FILES_REPAIR)),
    ] {
        let root = tempfile::tempdir().unwrap();
        let (bundle, release) = pack_live_from(root.path(), &opening(NOTE), grants);
        let verified = verify(root.path(), &bundle, &release);
        assert_eq!(verified.err().as_deref(), repair, "{grants}");
    }
}

/// Ends the test after a panic, which would leave its windows running.
struct End;

impl Drop for End {
    fn drop(&mut self) {
        if std::thread::panicking() {
            std::process::exit(1);
        }
    }
}

/// Presses "Copy" in the window and waits until the clipboard holds `text`.
async fn copies(window: &Window, text: &str) {
    focus(window).await;
    button(window, "Copy").emit_clicked();
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let copied = window.clipboard().read_text_future().await;
        let copied = copied.ok().flatten();
        if copied.as_deref() == Some(text) {
            return;
        }
        assert!(Instant::now() < end, "{text} was not copied: {copied:?}");
        glib::timeout_future(Duration::from_millis(20)).await;
    }
}

/// Each window names its provider's number, which is that of its place in the order of opening.
async fn use_two_windows(streams: Streams) {
    let send = |number: u32, text: &str| {
        let value = format!("{number} {text}").into();
        streams.lock().unwrap()[&number].send(value).unwrap();
    };
    let closed = |number: u32| streams.lock().unwrap()[&number].closed();
    let has = |window: &Window, text: &str| label(window.upcast_ref(), text).map(|_| ());

    let first = shown("hears 1 at home").await;
    button(&first, "Open").emit_clicked();
    let second = shown("hears 2 at note").await;
    assert_ne!(first, second);

    send(1, "one");
    send(2, "two");
    until("the first value", || has(&first, "hears 1 one")).await;
    until("the second value", || has(&second, "hears 2 two")).await;
    copies(&second, "2 two").await;
    copies(&first, "1 one").await;

    // A provider that fails answers no more calls of its window. The other one goes on.
    button(&first, "Crash").emit_clicked();
    until("the failure", || has(&first, "got failed")).await;
    button(&second, "Ask").emit_clicked();
    until("the answer", || has(&second, "got 2 tea")).await;
    assert!(!closed(2));

    first.close();
    until("the end of the first stream", || closed(1).then_some(())).await;
    until("one window", || {
        (Window::list_toplevels().len() == 1).then_some(())
    })
    .await;
    assert!(!closed(2));
    send(2, "three");
    until("a value after the close", || has(&second, "hears 2 three")).await;
    copies(&second, "2 three").await;
    second.close();
}

fn run_two_windows(root: &Path, source: &str, linked: api::providers::Linked) {
    let write = |file: &str, text: &str| {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("modules/feed/linux/lib.rs", "// The test links its own.");
    write("modules/feed/module.contract", MODULE);
    write(
        "app.json",
        r#"{"app":{"id":"org.example.feed","name":"Feed"},"packages":["local/feed"],"grants":["clipboard.write"]}"#,
    );
    write("app.contract", source);
    let plan = contract::compile_path(&root.join("app.contract")).unwrap();
    let (bundle, release) = describe(root, &plan, linked);
    let release = serde_json::to_vec(&release).unwrap();
    let identity = Sha256::digest(&bundle).into();
    let (app, plan) = api::providers::decode(&bundle, identity).unwrap();
    let schema = local::load(root, "local/feed", Host::Linux).unwrap();
    let schema = serde_json::to_vec(&schema).unwrap();

    let streams = Streams::default();
    let hand = use_two_windows(streams.clone());
    let done = Rc::new(Cell::new(false));
    let end = done.clone();
    gtk4::init().unwrap();
    glib::MainContext::default().spawn_local(async move {
        let _end = End;
        hand.await;
        end.set(true);
    });
    let opened = Cell::new(0);
    let linked = || {
        let (number, streams) = (opened.get() + 1, streams.clone());
        opened.set(number);
        let open = move || Box::new(Feed(number, streams)) as Box<dyn Service>;
        Ok(Linked {
            release: &release,
            packages: vec![Package::linked(&schema, open)?],
            factories: &[],
        })
    };
    provider_windows(app, plan, linked, Launch::default()).unwrap();
    assert!(done.get());
    assert_eq!(opened.get(), 2);
}

#[test]
#[ignore = "requires a GTK display with xdotool"]
fn seeded_each_window_of_an_app_has_its_own_module_and_clipboard() {
    let name = "windows::seeded_each_window_of_an_app_has_its_own_module_and_clipboard";
    if !alone_at(name, |_| ()) {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    run_two_windows(root.path(), FEED, Default::default());
}

/// What the build makes of an app.ts whose `label` reads from the module.
#[cfg(feature = "script")]
const BUNDLE: &str = r#"
let pending;
export function label(word) {
    return new Promise((resolve, reject) => {
        pending = [resolve, reject];
        __exact_turn_host("local/feed#read", JSON.stringify({ word }));
    });
}
export function __exactLocalPump() {
    const text = __exact_turn_host("poll", "");
    if (!text) return false;
    const [, kind, body] = /^\d+:(.)(.*)$/.exec(text);
    kind === "+" ? pending[0](JSON.parse(body)) : pending[1](new Error(body));
    return true;
}
"#;

#[cfg(feature = "script")]
#[test]
#[ignore = "requires a GTK display with xdotool"]
fn seeded_each_window_runs_an_app_ts_that_calls_its_own_module() {
    let name = "windows::seeded_each_window_runs_an_app_ts_that_calls_its_own_module";
    if !alone_at(name, |_| ()) {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let source = FEED
        .replace("use watch, read from", "use watch from")
        .replace("read(word=\"tea\")", "label(\"tea\")")
        .replace("read(word=\"panic\")", "label(\"panic\")");
    let text = r#"import { read } from "local/feed";
export async function label(word: string): Promise<string> { return await read({ word }); }
"#;
    std::fs::write(root.path().join("app.ts"), text).unwrap();
    let module = exact_js_ibex_compile::compile_module("app.ts", BUNDLE).unwrap();
    let linked = api::providers::Linked {
        module: Some(module.bytes),
        ..Default::default()
    };
    run_two_windows(root.path(), &source, linked);
}

#[cfg(all(feature = "queries", feature = "web-links"))]
#[test]
#[ignore = "requires a GTK display with xdotool"]
fn seeded_each_window_beside_the_clipboard_has_a_query_worker() {
    let name = "windows::seeded_each_window_beside_the_clipboard_has_a_query_worker";
    if !alone_at(name, |_| ()) {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let (bundle, release) = pack_live_from(root.path(), &opening(NOTE), "");
    let identity = Sha256::digest(&bundle).into();
    let (app, plan) = api::providers::decode(&bundle, identity).unwrap();
    let done = Rc::new(Cell::new(false));
    let end = done.clone();
    gtk4::init().unwrap();
    let plain = fonts::width("Square");
    glib::MainContext::default().spawn_local(async move {
        let _end = End;
        let first = shown("Two teas").await;
        assert_ne!(fonts::width("Square"), plain, "the fonts of the folder");
        button(&first, "Open").emit_clicked();
        let second = shown("at note").await;
        let answer = || label(second.upcast_ref(), "Two teas");
        until("the second answer", answer).await;
        first.close();
        second.close();
        end.set(true);
    });
    let linked = || {
        Ok(Linked {
            release: &release,
            packages: vec![],
            factories: &[],
        })
    };
    let launch = Launch {
        folder: Some(root.path()),
        ..Default::default()
    };
    provider_windows(app, plan, linked, launch).unwrap();
    assert!(done.get());
}

#[cfg(feature = "app-code")]
#[test]
#[ignore = "requires a GTK display with xdotool"]
fn seeded_only_the_first_window_returns_to_the_place_of_a_development_run() {
    let name = "windows::seeded_only_the_first_window_returns_to_the_place_of_a_development_run";
    return_to_a_place(name, true);
}

#[cfg(feature = "desktop-app-code")]
#[test]
#[ignore = "requires a GTK display with xdotool"]
fn seeded_only_the_first_window_of_an_app_without_packages_returns_to_its_place() {
    let name =
        "windows::seeded_only_the_first_window_of_an_app_without_packages_returns_to_its_place";
    return_to_a_place(name, false);
}

#[cfg(feature = "app-code")]
fn return_to_a_place(name: &str, packages: bool) {
    // A development run ends with its input.
    let (input, _open) = std::io::pipe().unwrap();
    if !alone_at(name, |child| {
        child.stdin(input);
    }) {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let source = opening(NOTE).replace(
        "derive words = \"Two teas\"",
        "resource words = tea() as shape string",
    );
    let source = match packages {
        true => source,
        false => source
            .replace(
                "  action copy:\n    copyText(`${top(nav).name}: ${words}`)\n",
                "",
            )
            .replace("      button \"Copy\" press=copy\n", ""),
    };
    write(root, &source);
    let code = r#"#include "exact_types.h"
typedef struct { int calls; } App;
static void tea(App *app, exact_call *call) {
    exact_answer_tea(call, app->calls++ ? exact_str_lit("more") : exact_str_lit("Two teas"));
}
EXACT_EXPORT(App, tea);
"#;
    std::fs::write(root.join("app.c"), code).unwrap();
    let plan = contract::compile_path(&root.join("app.contract")).unwrap();
    let host = exact_library_build::Host::Linux;
    let plans = contract::app_code_plans(root, Some(&plan), Some(host.id())).unwrap();
    let manifest = std::fs::read(root.join("app.json")).unwrap();
    let library = root.join(api::app_code::FILE);
    exact_library_build::build_shared(
        root,
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")),
        &root.join("build"),
        host,
        exact_toolchain_api::TARGET,
        &serde_json::from_slice(&manifest).unwrap(),
        Some(&plans),
        false,
        &library,
    )
    .unwrap();
    let mut code = api::app_code::AppCode::new(false, vec!["tea".into()]);
    code.seal(&library).unwrap();
    let (release, _) = linux_providers(root, &plan, b"", |_| None).unwrap();
    let release = serde_json::to_vec(&release).unwrap();
    let app = api::providers::Linked::default()
        .describe_with_app_code(root, &plan, true, Some(code))
        .unwrap();
    let bundle = api::encode(&app, &plan).unwrap();
    let (app, plan) = api::providers::decode(&bundle, Sha256::digest(&bundle).into()).unwrap();

    let place = data_dir(&app).unwrap();
    let done = Rc::new(Cell::new(false));
    let end = done.clone();
    gtk4::init().unwrap();
    glib::MainContext::default().spawn_local(async move {
        let _end = End;
        let saved = || crate::app_code::read_dev_nav(&place);
        let first = shown("at home").await;
        // Each window has an app of its own, which counts from nothing.
        let answer = || label(first.upcast_ref(), "Two teas");
        until("the first answer", answer).await;
        let home = until("the saved place", saved).await;
        button(&first, "Open").emit_clicked();
        let second = shown("at note").await;
        let answer = || label(second.upcast_ref(), "Two teas");
        until("the second answer", answer).await;
        assert_eq!(saved(), Some(home));
        first.close();
        second.close();
        end.set(true);
    });
    #[cfg(feature = "desktop-app-code")]
    if !packages {
        let identity = crate::app_code::AppIdentity::new(&app.id, true);
        let nav = data_dir(&app).ok();
        let open = move |plan: &exact_plan::Plan| {
            let code =
                crate::app_code::AppCode::open_file(&library, None, plan, false, identity.clone())?;
            Ok(code.with_dev_nav(nav.clone()))
        };
        let entry = LaunchUrl::default();
        crate::desktop::windows::run::<true, _>(app, plan, entry, true, open).unwrap();
        assert!(done.get());
        return;
    }
    let linked = || {
        Ok(Linked {
            release: &release,
            packages: vec![],
            factories: &[],
        })
    };
    let launch = Launch {
        dev: true,
        folder: Some(root),
        ..Default::default()
    };
    provider_windows(app, plan, linked, launch).unwrap();
    assert!(done.get());
}

#[cfg(feature = "script-actor")]
const TALK: &str = r#"routes nav:
  home "/"
  note "/notes/:id"
component App:
  resource line = live() as shape string else empty()
  mutation told as shape string
  action ask:
    send told = reply()
  action copy:
    copyText(line)
  action another:
    openWindow(path("note", "1"), reuse=false)
  view:
    column:
      head title=`Page ${top(nav).name}`
      text `at ${top(nav).name}`
      text `line ${line}.`
      button "Ask" press=ask
      button "Copy" press=copy
      button "Open" press=another
"#;

#[cfg(feature = "script-actor")]
#[test]
#[ignore = "requires a GTK display with xdotool"]
fn seeded_each_window_has_a_client_of_its_own() {
    use crate::data_actor::tests::{module, TALK as SCRIPT, TOOK_V1};
    use crate::event_streams::socket::tests::{accept, listen};

    let name = "windows::seeded_each_window_has_a_client_of_its_own";
    // A development run ends with its input.
    let (input, _open) = std::io::pipe().unwrap();
    if !alone_at(name, |child| {
        child.stdin(input);
    }) {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    write(root, TALK);
    let manifest = r#"{"app":{"id":"org.example.talk","name":"Talk"},"grants":["clipboard.write"],"dataActor":{"scope":"session-reset","sources":["live","reply"]}}"#;
    std::fs::write(root.join("app.json"), manifest).unwrap();
    std::fs::write(root.join("app.ts"), "export {};").unwrap();
    let (server, address) = listen();
    let grants = [format!("net.websocket ws://{address}")];
    let plan = contract::compile_path(&root.join("app.contract")).unwrap();
    let linked = api::providers::Linked {
        module: Some(module(&SCRIPT.replace("ADDRESS", &address), &grants, &[])),
        ..Default::default()
    };
    let (release, _) = linux_providers(root, &plan, b"", |_| None).unwrap();
    let release = serde_json::to_vec(&release).unwrap();
    // A socket without TLS opens only in development.
    let app = linked.describe(root, &plan, true).unwrap();
    let bundle = api::encode(&app, &plan).unwrap();
    let (app, plan) = api::providers::decode(&bundle, Sha256::digest(&bundle).into()).unwrap();

    let done = Rc::new(Cell::new(false));
    let end = done.clone();
    gtk4::init().unwrap();
    glib::MainContext::default().spawn_local(async move {
        let _end = End;
        let has = |window: &Window, text: &str| label(window.upcast_ref(), text).map(|_| ());
        // The thread of the windows cannot wait for a socket.
        let (send, sockets) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for _ in 0..2 {
                let mut socket = accept(&server);
                socket.accept(TOOK_V1);
                send.send(socket).unwrap();
            }
        });
        let socket = || sockets.try_recv().ok();
        let first = shown("at home").await;
        button(&first, "Ask").emit_clicked();
        let mut one = until("a connection", socket).await;
        until("the first socket", || has(&first, "line open v1|.")).await;
        button(&first, "Open").emit_clicked();
        let second = shown("at note").await;
        until("no news from the first", || has(&second, "line .")).await;
        button(&second, "Ask").emit_clicked();
        let mut two = until("another connection", socket).await;
        until("the second socket", || has(&second, "line open v1|.")).await;

        one.send(0x81, b"one");
        two.send(0x81, b"two");
        until("the first news", || has(&first, "line open v1|one|.")).await;
        until("the second news", || has(&second, "line open v1|two|.")).await;
        assert_eq!(one.receive(), (1, b"one".into()));
        assert_eq!(two.receive(), (1, b"two".into()));
        copies(&second, "open v1|two|").await;

        first.close();
        until("the end of the first window", || {
            (Window::list_toplevels().len() == 1).then_some(())
        })
        .await;
        assert_eq!(one.receive().0, 8, "its socket closes with the window");
        one.ends();
        two.send(0x81, b"more");
        until("later news", || has(&second, "line open v1|two|more|.")).await;
        assert_eq!(two.receive(), (1, b"more".into()));
        second.close();
        end.set(true);
    });
    let linked = || {
        Ok(Linked {
            release: &release,
            packages: vec![],
            factories: &[],
        })
    };
    let launch = Launch {
        dev: true,
        folder: Some(root),
        ..Default::default()
    };
    provider_windows(app, plan, linked, launch).unwrap();
    assert!(done.get());
}

const DRAFT: &str = r##"decoration comment color="#15803d" font-style="italic"
routes nav:
  home "/"
  note "/notes/:id"
component App:
  state draft = "let x = 1; // note"
  derive start = draft.indexOf("//")
  derive marks = TextDecorations(value=draft, spans=start < 0 ? [] : [TextDecorationSpan(name="comment", start=start, end=draft.length)])
  action edit(value: string):
    draft = value
  action copy:
    copyText(draft)
  action another:
    openWindow(path("note", "1"), reuse=false)
  view:
    column gap=12:
      head title=`Page ${top(nav).name}`
      text `at ${top(nav).name}`
      textarea value=draft input=edit decorations=marks font-family="monospace" height=120 aria-label="Source"
      button "Copy" press=copy
      button "Open" press=another
"##;

/// The editor of a window.
fn editor(widget: &gtk4::Widget) -> Option<gtk4::TextView> {
    let children = std::iter::successors(widget.first_child(), |w| w.next_sibling());
    let here = widget.clone().downcast().ok();
    here.or_else(|| children.into_iter().find_map(|w| editor(&w)))
}

/// The characters that the editor shows green and in italics.
fn comment(view: &gtk4::TextView) -> String {
    let green = gtk4::gdk::RGBA::parse("#15803d").unwrap();
    let buffer = view.buffer();
    let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
    let marked = |at: usize| {
        let tags = buffer.iter_at_offset(at as i32).tags();
        let mut tags = tags.iter();
        tags.any(|tag| {
            tag.foreground_rgba() == Some(green) && tag.style() == gtk4::pango::Style::Italic
        })
    };
    let chars = text.chars().enumerate();
    chars
        .filter(|(at, _)| marked(*at))
        .map(|(_, c)| c)
        .collect()
}

#[test]
#[ignore = "requires a GTK display with xdotool"]
fn seeded_each_window_draws_the_ranges_of_its_own_draft() {
    let name = "windows::seeded_each_window_draws_the_ranges_of_its_own_draft";
    if !alone_at(name, |_| ()) {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let (bundle, release) = pack(root.path(), DRAFT);
    let release = serde_json::to_vec(&release).unwrap();
    let (app, plan) = api::providers::decode(&bundle, Sha256::digest(&bundle).into()).unwrap();
    let done = Rc::new(Cell::new(false));
    let end = done.clone();
    gtk4::init().unwrap();
    glib::MainContext::default().spawn_local(async move {
        let _end = End;
        let drawn = |window: &Window, text: &str| {
            let view = editor(window.upcast_ref())?;
            (comment(&view) == text).then_some(view)
        };
        let first = shown("at home").await;
        until("the first range", || drawn(&first, "// note")).await;
        button(&first, "Open").emit_clicked();
        let second = shown("at note").await;
        let view = until("the second range", || drawn(&second, "// note")).await;

        // The range follows its words in the window that the person types in.
        let buffer = view.buffer();
        let types = |at: gtk4::TextIter, text: &str| {
            view.grab_focus();
            buffer.place_cursor(&at);
            let input = crate::desktop::scroll::input_context(view.upcast_ref()).unwrap();
            input.emit_by_name::<()>("commit", &[&text]);
        };
        focus(&second).await;
        types(buffer.start_iter(), "pub ");
        copies(&second, "pub let x = 1; // note").await;
        types(buffer.end_iter(), " 2");
        until("the longer range", || drawn(&second, "// note 2")).await;
        copies(&second, "pub let x = 1; // note 2").await;
        copies(&first, "let x = 1; // note").await;
        assert!(drawn(&first, "// note").is_some());

        first.close();
        focus(&second).await;
        types(buffer.end_iter(), " 3");
        until("a range after the close", || drawn(&second, "// note 2 3")).await;
        second.close();
        end.set(true);
    });
    let linked = || {
        Ok(Linked {
            release: &release,
            packages: vec![],
            factories: &[],
        })
    };
    let launch = Launch {
        folder: Some(root.path()),
        ..Default::default()
    };
    provider_windows(app, plan, linked, launch).unwrap();
    assert!(done.get());
}
