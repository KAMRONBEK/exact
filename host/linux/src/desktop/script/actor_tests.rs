//! The client of `dataActor` in a window whose app has more features (LLP 1192 D1).
use super::*;
use crate::data_actor::tests::{module, TALK, TOOK_V1};
use crate::event_streams::socket::tests::{accept, accept_secure, listen, Peer, AUTHORITY};
use layers::tests::{alone, alone_in, labelled, Hand};
use std::io::{Read, Write};

const GOODBYE: (u8, &[u8]) = (8, b"\x03\xe8");

/// Talk with the client of each of two sessions, until each ends its socket.
fn serve<S: Read + Write>(
    accept: impl Fn() -> Peer<S> + Send + 'static,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        for greeting in ["Ada", "Bea"] {
            let mut peer = accept();
            peer.accept(TOOK_V1);
            peer.send(0x81, greeting.as_bytes());
            assert_eq!(peer.receive(), (1, greeting.into()));
            assert_eq!(peer.receive(), (GOODBYE.0, GOODBYE.1.into()));
            peer.ends();
        }
    })
}

/// The app's client of the server at `origin`, whose `live` says what the server sends.
fn client(origin: &str) -> Vec<u8> {
    let script = TALK.replace("ws://ADDRESS", origin);
    module(&script, &[format!("net.websocket {origin}")], &[])
}

/// Describe the app of `source`, whose app.ts is the client of the server at `origin`.
fn described(id: &str, name: &str, source: &str, origin: &str, dev: bool) -> (api::App, Plan) {
    let root = tempfile::tempdir().unwrap();
    described_in(root.path(), (id, name), None, source, origin, dev)
}

/// As [`described`], with the `store` of `host.linux` in app.json.
fn described_in(
    root: &std::path::Path,
    names: (&str, &str),
    store: Option<serde_json::Value>,
    source: &str,
    origin: &str,
    dev: bool,
) -> (api::App, Plan) {
    let plan = written(root, names, store, source);
    let app = api::script::describe(root, &plan, dev, client(origin));
    (app.map_err(String::from).unwrap(), plan)
}

/// Write the app of `source` to `root`.
fn written(
    root: &std::path::Path,
    (id, name): (&str, &str),
    store: Option<serde_json::Value>,
    source: &str,
) -> Plan {
    let write = |name: &str, text: &str| std::fs::write(root.join(name), text).unwrap();
    let mut manifest = serde_json::json!({
        "app": { "id": id, "name": name },
        "dataActor": { "scope": "session-reset", "sources": ["live", "reply", "more", "hold"] }
    });
    if let Some(store) = store {
        manifest["host"] = serde_json::json!({ "linux": { "store": store } });
    }
    write("app.json", &manifest.to_string());
    write("app.ts", "export {};");
    write("app.contract", source);
    contract::compile_path(&root.join("app.contract")).unwrap()
}

const DRAGS: &str = r##"routes nav:
  home "/"
component App:
  state basket = "empty"
  state phase = "still"
  resource line = live() as shape string else empty()
  mutation told as shape string
  mutation other as shape string
  mutation more as shape string
  mutation held as shape string
  action enter:
    send told = reply()
  action rest:
    send other = plain()
    send more = more()
    send held = hold()
  action leave:
    nav = reset(nav, path("home"))
  action mark(now: string):
    phase = now
  action take(e: DragEvent):
    basket = e.items.map((it) => it.data).join("")
  view:
    column width="100%" gap=12:
      link href="/" draggable=true dataTransfer=DataTransfer(type="x-exact/card", data="milk", effectAllowed="move") dragstart=mark("lifted") width=220 height=70:
        text "Milk"
      view width=280 height=90 background-color="#dfeefe" dropAccept="x-exact/card" dragenter=mark("over") drop=take:
        text `Basket ${basket}`
      button "Sign in" press=enter
      button "Sign out" press=leave
      button "Rest" press=rest
      text phase
      text `Live ${line}.`
"##;

/// Drag the card to what says `to`.
async fn drag(hand: &Hand, to: &str) {
    let over = |text: &'static str, then: &'static [&'static str]| {
        let place = labelled(hand.0.upcast_ref(), text).unwrap();
        async move { hand.over(&place, 0.5, then).await }
    };
    over("Milk", &["mousedown", "1"]).await;
    for text in ["Sign in", "Milk"].into_iter().cycle().take(40) {
        over(text, &[]).await;
        if labelled(hand.0.upcast_ref(), "lifted").is_some() {
            break;
        }
    }
    hand.shows("lifted").await;
    // The target answers before a release can drop. GTK can lose a motion while the drag starts.
    let to = labelled(hand.0.upcast_ref(), to).unwrap();
    for at in [0.4, 0.6].into_iter().cycle().take(40) {
        hand.over(&to, at, &[]).await;
        if labelled(hand.0.upcast_ref(), "over").is_some() {
            break;
        }
    }
    hand.shows("over").await;
    hand.run(&["mouseup", "1"]).await;
}

/// Sign in, drag a card, sign out, and sign in as the next person.
async fn sessions() {
    let hand = Hand::opened("Milk").await;
    hand.click("1", "Sign in").await;
    hand.shows("Live open v1|Ada|.").await;
    drag(&hand, "Basket empty").await;
    hand.shows("Basket milk").await;
    hand.shows("Live open v1|Ada|.").await;
    hand.click("1", "Sign out").await;
    hand.shows("Live .").await;
    // Nothing of the first session reaches the second one.
    hand.click("1", "Sign in").await;
    hand.shows("Live open v1|Bea|.").await;
    hand.0.close();
}

const LOST: &str = "The server missed the end of a socket";

#[test]
#[cfg(feature = "transfers")]
#[ignore = "requires Xvfb with xdotool and no window manager"]
fn a_client_signs_in_and_out_beside_drag_and_drop() {
    let name = "script::actor::tests::a_client_signs_in_and_out_beside_drag_and_drop";
    alone(name, sessions(), |name| {
        let (server, address) = listen();
        let served = serve(move || accept(&server));
        let origin = format!("ws://{address}");
        let (app, plan) = described("org.example.basket", &name, DRAGS, &origin, true);
        let (app, plan) = api::script::decode_actor(&api::encode(&app, &plan)?)?;
        present(app, plan, LaunchUrl::default(), false, Default::default())?;
        served.join().map_err(|_| LOST.into())
    });
}

/// The installed release says "Log in", and the update that the next launch opens "Sign in".
#[test]
#[cfg(all(feature = "signed-updates", feature = "transfers"))]
#[ignore = "requires Xvfb with xdotool and no window manager"]
fn a_client_signs_in_and_out_in_a_signed_update() {
    use updates::tests::{app, renew};
    let name = "script::actor::tests::a_client_signs_in_and_out_in_a_signed_update";
    alone_in(&[("SSL_CERT_FILE", AUTHORITY)], name, sessions(), |_| {
        let (server, address) = listen();
        let served = serve(move || accept_secure(&server));
        let origin = format!("wss://{address}");
        let release = |source: &str| {
            let (app, plan) = described("test.app", "Basket", source, &origin, false);
            api::encode_update(&app, &plan)
        };
        let installed = release(&DRAGS.replace("Sign in", "Log in"))?;
        let (files, install) = app(api::Provider::ScriptActor, installed);
        renew(&files, &install, &release(DRAGS)?);
        install.run()?;
        served.join().map_err(|_| LOST.into())
    });
}

const NOTES: &str = r#"routes nav:
  home "/"
type Note = {
  id: number,
  revision: number,
  title: string,
  body: string,
  folder: string,
  tags: string,
  pinned: bool,
  done: bool,
}
type Library = {
  rows: Note[],
  detail: Note,
  total: number,
  page: number,
  lastPage: number,
  counts: number[],
  generation: number,
}
type SavedNote = {
  id: number,
  revision: number,
}
component App:
  resource line = live() as shape string else empty()
  resource library = listNotes("all", "", 0, 0) as shape Library else empty()
  mutation told as shape string
  mutation other as shape string
  mutation more as shape string
  mutation held as shape string
  mutation saved as shape SavedNote then reread
  mutation checkpoint as shape bool
  mutation discarded as shape bool
  mutation observed as shape number
  mutation deleted as shape number
  derive note = Note(id=0, revision=0, title="Weekly", body="Milk", folder="work", tags="", pinned=false, done=false)
  action enter:
    send told = reply()
  action save:
    send saved = saveNote(note)
  action reread:
    refresh library
  action rest:
    send other = plain()
    send more = more()
    send held = hold()
    send checkpoint = checkpointDraft(note)
    send discarded = discardDraft()
    send observed = libraryVersion()
    send deleted = removeNote(1, 1)
  action leave:
    nav = reset(nav, path("home"))
  view:
    column width="100%" gap=12:
      button "Save" press=save
      button "Sign in" press=enter
      button "Sign out" press=leave
      button "Rest" press=rest
      text `Notes ${library.total}`
      text `Live ${line}.`
"#;

/// Sign in beside an open library, save a note, sign out, and sign in as the next person.
#[cfg(feature = "documents")]
async fn library_sessions() {
    let hand = Hand::opened("Notes 0").await;
    hand.click("1", "Sign in").await;
    hand.shows("Live open v1|Ada|.").await;
    hand.click("1", "Save").await;
    hand.shows("Notes 1").await;
    hand.shows("Live open v1|Ada|.").await;
    hand.click("1", "Sign out").await;
    hand.shows("Live .").await;
    // The library belongs to the folder, and the client to the session.
    hand.shows("Notes 1").await;
    hand.click("1", "Sign in").await;
    hand.shows("Live open v1|Bea|.").await;
    hand.0.close();
}

/// Put the document store of Fieldbook in `root`, and return its line of app.json.
#[cfg(feature = "documents")]
fn fieldbook(root: &std::path::Path) -> serde_json::Value {
    let from = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/fieldbook");
    std::fs::copy(from.join("store.rs"), root.join("store.rs")).unwrap();
    let manifest = std::fs::read(from.join("app.json")).unwrap();
    let mut manifest: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
    manifest["host"]["linux"]["store"].take()
}

#[test]
#[cfg(feature = "documents")]
#[ignore = "requires Xvfb with xdotool and no window manager"]
fn a_client_signs_in_and_out_beside_a_document_store() {
    let name = "script::actor::tests::a_client_signs_in_and_out_beside_a_document_store";
    alone(name, library_sessions(), |name| {
        let (server, address) = listen();
        let served = serve(move || accept(&server));
        let root = tempfile::tempdir().unwrap();
        let store = Some(fieldbook(root.path()));
        let (id, origin) = ("org.example.fieldbook", format!("ws://{address}"));
        let (app, plan) = described_in(root.path(), (id, &name), store, NOTES, &origin, true);
        let provider = api::Provider::Documents;
        let bytes = api::encode(&app, &plan)?;
        let (app, plan) = api::script::decode_window::<false>(&bytes, provider)?;
        let library = root.path().join("library");
        documents::present::<false>(app, plan, LaunchUrl::default(), false, library)?;
        served.join().map_err(|_| LOST.into())
    });
}

/// The store, app.rs and app.ts each answer their own sources.
#[test]
#[cfg(all(feature = "documents", feature = "desktop-script-app-code"))]
#[ignore = "requires Xvfb with xdotool and no window manager"]
fn a_client_signs_in_and_out_beside_a_document_store_and_app_rs() {
    let name = "script::actor::tests::a_client_signs_in_and_out_beside_a_document_store_and_app_rs";
    let hand = async {
        let hand = Hand::opened("Notes 0").await;
        hand.shows("Hello from app.rs").await;
        library_sessions().await;
    };
    alone(name, hand, |name| {
        let (server, address) = listen();
        let served = serve(move || accept(&server));
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let store = Some(fieldbook(root));
        let notes = NOTES
            .replace(
                "  mutation told",
                "  resource hello = greeting() as shape string else empty()\n  mutation told",
            )
            .replace("gap=12:\n", "gap=12:\n      text hello\n");
        let (id, origin) = ("org.example.fieldbook", format!("ws://{address}"));
        std::fs::write(root.join("app.rs"), app_code::tests::GREETER).unwrap();
        let plan = written(root, (id, &name), store, &notes);
        let (code, library) = app_code::tests::built(root, &plan)?;
        let store = api::documents::read(root, &plan)?.unwrap();
        let module = client(&origin);
        let app = api::app_code::describe_documents(root, &plan, true, code, store, module)?;
        let provider = api::Provider::Documents;
        let bytes = api::encode(&app, &plan)?;
        let (app, plan) = api::app_code::decode_documents_window::<false>(&bytes, provider, false)?;
        let (folder, entry) = (root.join("library"), LaunchUrl::default());
        let show = documents::present_app_code::<false, false>;
        show(app, plan, entry, false, folder, library)?;
        served.join().map_err(|_| LOST.into())
    });
}

/// The folder of an installed app, in the process that launches it again.
#[cfg(all(feature = "signed-updates", feature = "tray"))]
const AGAIN: &str = "EXACT_TEST_INSTALLED";

/// Launch the app that is installed in `folder` from a process of its own, which runs the test
/// `name`.
#[cfg(all(feature = "signed-updates", feature = "tray"))]
fn again(name: &str, folder: &std::path::Path) -> std::process::Command {
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "--include-ignored", "--nocapture"])
        .arg(format!("desktop::{name}"))
        .env(AGAIN, folder);
    command
}

/// Install the release of `installed`, and the update of `next` for the next launch. The folder is
/// there as long as the first value.
#[cfg(all(feature = "signed-updates", feature = "tray"))]
fn updated(
    installed: &str,
    next: &str,
) -> Result<(impl Sized, PathBuf, updates::Installation), String> {
    use updates::tests::{app, keep, renew};
    let (files, install) = app(api::Provider::ScriptActor, released(installed)?);
    renew(&files, &install, &released(next)?);
    let folder = keep(&files);
    Ok((files, folder, install))
}

/// A release for updates, whose client has no server.
#[cfg(all(feature = "signed-updates", feature = "tray"))]
pub(in crate::desktop) fn released(source: &str) -> Result<Vec<u8>, String> {
    let (app, plan) = described("test.app", "Basket", source, "wss://127.0.0.1:9", false);
    api::encode_update(&app, &plan)
}

/// `source` as the installed release, which says "Log in".
#[cfg(all(feature = "signed-updates", feature = "tray"))]
fn older(source: &str) -> String {
    source.replace("Sign in", "Log in")
}

/// `DRAGS` with a status item.
#[cfg(all(feature = "signed-updates", feature = "tray"))]
pub(in crate::desktop) fn with_status_item() -> String {
    DRAGS.replace("press=rest", "press=rest -exact-menu=\"status\"")
}

/// Launch the app again while this process starts it. This process answers, but opens no window
/// before the second launch has ended.
#[cfg(all(feature = "signed-updates", feature = "tray"))]
fn gives_way_to_a_start(name: &str, folder: &std::path::Path) {
    let context = glib::MainContext::default();
    let start = std::time::Instant::now();
    let mut second = again(name, folder).spawn().unwrap();
    let mut ended = None;
    while ended.is_none() && start.elapsed().as_secs() < 20 {
        context.iteration(false);
        std::thread::sleep(std::time::Duration::from_millis(5));
        ended = second.try_wait().unwrap();
    }
    let _ = second.kill();
    assert!(Window::list_toplevels().is_empty());
    let ended = ended.expect("the second launch goes on while the first one starts");
    assert!(ended.success());
}

/// Hide the window, and launch the app that is installed in `folder` again.
#[cfg(all(feature = "signed-updates", feature = "tray"))]
async fn shows_again(hand: &Hand, name: &str, folder: &std::path::Path) {
    hand.0.set_visible(false);
    let mut next = again(name, folder).spawn().unwrap();
    let mut ended = None;
    for _ in 0..500 {
        ended = next.try_wait().unwrap();
        if ended.is_some() {
            break;
        }
        glib::timeout_future(std::time::Duration::from_millis(20)).await;
    }
    let _ = next.kill();
    assert!(ended.expect("the next launch goes on").success());
    hand.eventually(|window| window.is_visible()).await;
}

/// Launch the update of `next` again. If the installed release has a status item, its copy has the
/// name from the start, and another launch comes before the first has a window.
#[cfg(all(feature = "signed-updates", feature = "tray"))]
fn launched_again(name: &'static str, installed: &str, next: &str) {
    if let Some(folder) = std::env::var_os(AGAIN) {
        return updates::tests::reopened(folder.as_ref()).run().unwrap();
    }
    let folder = Rc::new(RefCell::new(PathBuf::new()));
    let path = folder.clone();
    let hand = async move {
        let hand = Hand::opened("Sign in").await;
        let path = path.borrow().clone();
        shows_again(&hand, name, &path).await;
        hand.0.close();
    };
    alone(name, hand, |_| {
        let (_files, path, install) = updated(installed, next)?;
        folder.replace(path.clone());
        if installed.contains("-exact-menu") {
            glib::idle_add_local_full(glib::Priority::HIGH, move || {
                gives_way_to_a_start(name, &path);
                glib::ControlFlow::Break
            });
        }
        install.run()
    });
}

#[test]
#[cfg(all(feature = "signed-updates", feature = "tray"))]
#[ignore = "requires Xvfb with xdotool, no window manager and a session bus"]
fn a_second_launch_shows_the_window_of_an_update() {
    let name = "script::actor::tests::a_second_launch_shows_the_window_of_an_update";
    launched_again(name, &older(&with_status_item()), &with_status_item());
}

#[test]
#[cfg(all(feature = "signed-updates", feature = "tray"))]
#[ignore = "requires Xvfb with xdotool, no window manager and a session bus"]
fn a_second_launch_shows_the_window_of_an_update_that_adds_the_status_item() {
    let name = "script::actor::tests::a_second_launch_shows_the_window_of_an_update_that_adds_the_status_item";
    launched_again(name, &older(DRAGS), &with_status_item());
}

/// Start the app, whose update or else installed release has a status item. While that copy runs,
/// select an update without one, and launch the app again.
#[cfg(all(feature = "signed-updates", feature = "tray"))]
fn launched_after_a_change(name: &'static str, installed: String, update: Option<String>) {
    use updates::tests::{app, keep, reopened, select};
    if let Some(folder) = std::env::var_os(AGAIN) {
        return reopened(folder.as_ref()).run().unwrap();
    }
    let files = Rc::new(RefCell::new(None::<Rc<_>>));
    let kept = files.clone();
    let opened = if update.is_some() {
        "Sign in"
    } else {
        "Log in"
    };
    let hand = async move {
        let hand = Hand::opened(opened).await;
        let files = kept.take().unwrap();
        let folder = keep(&files);
        select(&files, &reopened(&folder), 2, &released(DRAGS).unwrap());
        shows_again(&hand, name, &folder).await;
        hand.0.close();
    };
    alone(name, hand, |_| {
        let (folder, install) = app(api::Provider::ScriptActor, released(&older(&installed))?);
        if let Some(update) = update {
            select(&folder, &install, 1, &released(&update)?);
        }
        // The copy writes to its store until it ends.
        let folder = Rc::new(folder);
        files.replace(Some(folder.clone()));
        install.run()
    });
}

#[test]
#[cfg(all(feature = "signed-updates", feature = "tray"))]
#[ignore = "requires Xvfb with xdotool, no window manager and a session bus"]
fn a_second_launch_shows_the_installed_release_whose_update_has_no_status_item() {
    let name = "script::actor::tests::a_second_launch_shows_the_installed_release_whose_update_has_no_status_item";
    launched_after_a_change(name, with_status_item(), None);
}

/// Only the running release has a status item.
#[test]
#[cfg(all(feature = "signed-updates", feature = "tray"))]
#[ignore = "requires Xvfb with xdotool, no window manager and a session bus"]
fn a_second_launch_shows_an_update_whose_successor_removes_its_status_item() {
    let name = "script::actor::tests::a_second_launch_shows_an_update_whose_successor_removes_its_status_item";
    launched_after_a_change(name, DRAGS.into(), Some(with_status_item()));
}

/// The package that the installation has checked is read once more, for the window.
#[test]
#[cfg(all(feature = "signed-updates", feature = "tray"))]
#[ignore = "requires Xvfb with xdotool, no window manager and a session bus"]
fn a_first_launch_opens_the_package_once() {
    use rustix::fs::inotify::{self, CreateFlags, ReadFlags, Reader, WatchFlags};
    let name = "script::actor::tests::a_first_launch_opens_the_package_once";
    let hand = async { Hand::opened("Sign in").await.0.close() };
    alone(name, hand, |_| {
        let release = released(DRAGS)?;
        let (files, install) = updates::tests::app(api::Provider::ScriptActor, release);
        let watch = inotify::init(CreateFlags::NONBLOCK).unwrap();
        let package = files.embedded.directory.join("app.exact");
        // Linux merges equal events in a row, so the end of each opening stands between them.
        let events = WatchFlags::OPEN | WatchFlags::CLOSE_NOWRITE;
        inotify::add_watch(&watch, package, events).unwrap();
        install.run()?;
        let mut room = [std::mem::MaybeUninit::uninit(); 1024];
        let mut events = Reader::new(&watch, &mut room);
        let events = std::iter::from_fn(|| events.next().ok().map(|event| event.events()));
        let opened = events.filter(|event| event.contains(ReadFlags::OPEN));
        assert_eq!(opened.count(), 1);
        Ok(())
    });
}

/// The installed app took the name, because its own release has a status item.
#[test]
#[cfg(all(feature = "signed-updates", feature = "tray"))]
#[ignore = "requires Xvfb with xdotool, no window manager and a session bus"]
fn an_update_without_a_status_item_gives_the_name_back() {
    let name = "script::actor::tests::an_update_without_a_status_item_gives_the_name_back";
    let hand = async {
        let hand = Hand::opened("Sign in").await;
        let next = tray::Launches::first(&LaunchUrl::default()).unwrap();
        assert!(next.unwrap().is_some());
        hand.0.close();
    };
    alone(name, hand, |_| {
        let (_files, _, install) = updated(&older(&with_status_item()), DRAGS)?;
        install.run()
    });
}

/// Without a display, a launch ends before it opens a window.
#[test]
#[cfg(all(feature = "signed-updates", feature = "tray"))]
fn a_launch_connects_to_the_session_bus_once() {
    use updates::tests::reopened;
    if let Some(folder) = std::env::var_os(AGAIN) {
        reopened(folder.as_ref()).run().unwrap_err();
        return;
    }
    let name = "script::actor::tests::a_launch_connects_to_the_session_bus_once";
    let connections = |installed: &str, next: &str| {
        let (_files, folder, _) = updated(&older(installed), next).unwrap();
        let socket = folder.join("bus");
        let bus = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        bus.set_nonblocking(true).unwrap();
        let address = format!("unix:path={}", socket.display());
        let mut launch = again(name, &folder);
        launch
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .env("DBUS_SESSION_BUS_ADDRESS", address);
        let mut launch = launch.spawn().unwrap();
        let mut count = 0;
        loop {
            // Ended at once, so the app goes on without a bus.
            while bus.accept().is_ok() {
                count += 1;
            }
            if let Some(status) = launch.try_wait().unwrap() {
                assert!(status.success());
                return count;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let item = with_status_item();
    assert_eq!(connections(DRAGS, DRAGS), 1);
    assert_eq!(connections(&item, &item), 1);
    assert_eq!(connections(DRAGS, &item), 1);
}

const WATCHER: &str = r#"use exact_app::{life, sleep, Error};
use std::time::Duration;
#[derive(Default)]
struct App;
exact_app::export!(App: greeting);
impl App {
    async fn greeting(&self, state: String) -> Result<String, Error> {
        while format!("{:?}", life::state()) != state {
            sleep(Duration::from_millis(10)).await;
        }
        Ok(format!("{state} now"))
    }
}
"#;

const WATCHED: &str = r#"routes nav:
  home "/"
component App:
  resource line = live() as shape string else empty()
  mutation told as shape string
  mutation more as shape string
  mutation held as shape string
  mutation seen as shape string
  action rest:
    send told = reply()
    send more = more()
    send held = hold()
  action leave:
    send seen = greeting("Background")
  action come:
    send seen = greeting("Foreground")
  view:
    column width="100%" gap=12:
      button "Leave" press=leave
      button "Come" press=come
      button "Rest" press=rest
      text (seen ?? "Waiting")
      text `Live ${line}.`
"#;

/// app.rs waits for the window to lose the focus and to get it back.
#[test]
#[cfg(all(
    feature = "desktop-script-app-code",
    feature = "app-code-life",
    feature = "app-code-timers"
))]
#[ignore = "requires Xvfb with xdotool and no window manager"]
fn app_rs_beside_a_client_knows_whether_its_window_is_active() {
    let name = "script::actor::tests::app_rs_beside_a_client_knows_whether_its_window_is_active";
    let hand = async {
        let hand = Hand::opened("Waiting").await;
        hand.click("1", "Leave").await;
        let other = Window::builder().title("Other window").build();
        let place = gtk4::Label::new(Some("Elsewhere"));
        other.set_child(Some(&place));
        other.present();
        let other = Hand::opened("Elsewhere").await;
        hand.shows("Background now").await;
        other.0.close();
        hand.run(&["windowfocus", "--sync", "%1"]).await;
        hand.click("1", "Come").await;
        hand.shows("Foreground now").await;
        hand.0.close();
    };
    alone(name, hand, |name| {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        std::fs::write(root.join("app.rs"), WATCHER).unwrap();
        let plan = written(root, ("org.example.watched", &name), None, WATCHED);
        let (code, library) = app_code::tests::built(root, &plan)?;
        let module = client("ws://127.0.0.1:9");
        let app = api::app_code::describe_script(root, &plan, true, code, module)?;
        let (app, plan) = api::script::decode_actor(&api::encode(&app, &plan)?)?;
        let entry = LaunchUrl::default();
        present_beside(app, plan, entry, false, library, Default::default())
    });
}

/// The installed release and its library open in the window that keeps the client.
#[test]
#[cfg(all(
    feature = "signed-updates",
    feature = "desktop-script-app-code",
    feature = "app-code-life",
    feature = "app-code-timers"
))]
#[ignore = "requires Xvfb with xdotool and no window manager"]
fn app_rs_beside_a_client_answers_in_a_signed_release() {
    let name = "script::actor::tests::app_rs_beside_a_client_answers_in_a_signed_release";
    let hand = async {
        let hand = Hand::opened("Waiting").await;
        hand.click("1", "Come").await;
        hand.shows("Foreground now").await;
        hand.0.close();
    };
    alone(name, hand, |_| {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        std::fs::write(root.join("app.rs"), WATCHER).unwrap();
        let plan = written(root, ("test.app", "Watched"), None, WATCHED);
        let (code, (_, library)) = app_code::tests::built(root, &plan)?;
        let module = client("wss://127.0.0.1:9");
        let app = api::app_code::describe_script(root, &plan, false, code, module)?;
        let release = api::encode_update(&app, &plan)?;
        let presenter = api::Provider::ScriptActor;
        let (_files, install) = updates::tests::opened(presenter, release, Some(&library));
        install?.run()
    });
}
