//! Local reminders, with a stand-in for the part of Windows that shows them (LLP 1271.008 D14).
#![cfg(feature = "reminders")]
mod support;
use exact_module_schema::local;
use exact_windows::{modules::SharedPackage, Display, Program, Targets};
use exact_windows_api::{admit, describe, encode, Art};
use exact_windows_app::{
    check_linked,
    modules::{reminders::*, *},
};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};
use support::*;

const APP: &str = r#"use scheduleLocal as post, cancelLocal from "PACKAGE"
routes nav:
  home "/":
    note "/notes/:id"
    inbox "/inbox"
component App:
  action remind:
    post(id="review", title="First", tapUrl="/notes/42")
  action twice:
    post(id="review", title="Second", tapUrl="/notes/42")
    post(id="review", title="Third", body="Due", tapUrl="/notes/43")
  action plain:
    post(id="plain", title="Plain")
  action clear:
    cancelLocal(id="review")
  action back:
    nav = back(nav)
  view:
    column:
      text (top(nav).name == "note" ? `Note ${top(nav).params.id}` : top(nav).name == "inbox" ? "Inbox" : "Start page")
      button "Remind" id="remind" press=remind
      button "Twice" id="twice" press=twice
      button "Plain" id="plain" press=plain
      button "Clear" id="clear" press=clear
      button "Back" id="back" press=back
"#;

#[cfg(not(feature = "toast-activation"))]
type Activation = ();

/// Holds one toast per tag, as Windows does.
#[derive(Clone)]
struct Screen {
    #[cfg(feature = "toast-activation")]
    activation: Option<Activation>,
    toasts: Arc<Mutex<BTreeMap<String, (String, Option<Click>)>>>,
    changed: mpsc::Sender<()>,
}

impl Notifier for Screen {
    #[cfg(feature = "toast-activation")]
    fn activation(&self) -> Option<Activation> {
        self.activation.clone()
    }
    fn show(
        &mut self,
        _: &Context,
        tag: &str,
        xml: &str,
        click: Option<Click>,
    ) -> Result<(), String> {
        let mut toasts = self.toasts.lock().unwrap();
        toasts.insert(tag.into(), (xml.into(), click));
        self.changed.send(()).map_err(|e| e.to_string())
    }

    fn remove(&mut self, tag: &str) -> Result<(), String> {
        self.toasts.lock().unwrap().remove(tag);
        self.changed.send(()).map_err(|e| e.to_string())
    }
}

thread_local! {
    /// The provider of the page that this thread opens next.
    static NEXT: RefCell<Option<(Vec<u8>, Box<dyn Service>)>> = const { RefCell::new(None) };
}

fn open(service: Box<dyn Service>, start: &str, source: &str) -> Page {
    open_with(service, start, source, None, |package| package)
}

fn open_with(
    service: Box<dyn Service>,
    start: &str,
    source: &str,
    activation: Option<(Activation, &str)>,
    wrap: impl FnOnce(Package) -> Package,
) -> Page {
    open_in(None, service, start, source, activation, None, wrap)
}

/// `data` is the folder of the app's own files.
fn open_in(
    data: Option<PathBuf>,
    service: Box<dyn Service>,
    start: &str,
    source: &str,
    activation: Option<(Activation, &str)>,
    all: Option<&std::sync::OnceLock<SharedPackage>>,
    wrap: impl FnOnce(Package) -> Package,
) -> Page {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let package = exact_pkg_notifications::PACKAGE_ID;
    let manifest = format!(
        r#"{{"app":{{"id":"org.exact.notes","name":"Notes"}},"start_url":"{start}","packages":["{package}"],"grants":["notifications.deliver"]}}"#
    );
    fs::write(root.join("app.json"), manifest).unwrap();
    fs::write(
        root.join("app.contract"),
        source.replace("PACKAGE", package),
    )
    .unwrap();
    let compiled = contract::CompileSession::new()
        .compile_path_ported_for_target(&root.join("app.contract"), "windows")
        .unwrap_or_else(|errors| panic!("{}", contract::format_compile_errors(&errors)));
    let contract::PortCompiled::Ordinary(plan, _) = compiled else {
        panic!("the app has no collection")
    };
    let mut app = describe(root, false).unwrap();
    app.providers = Some("this build".into());
    let runner = admit(&plan, &app).unwrap();
    let bytes = encode(&app, &plan, &Art::default()).unwrap();
    let id = local::provider_ids(&plan).next().unwrap();
    let declared = exact_pkg_notifications::schema();
    let mut schema = local::reminder_provider(&plan, id, declared).unwrap();
    local::finish_selection(id, &mut schema).unwrap();
    NEXT.set(Some((serde_json::to_vec(&schema).unwrap(), service)));
    let packages = || {
        let (schema, service) = NEXT.take().expect("one provider for each page");
        Ok(vec![wrap(Package::linked(&schema, || service)?)])
    };
    let linked = check_linked(&bytes, runner, link("this build", packages, |_| data));
    let (app, plan, page) = linked.unwrap();
    if let (Some(all), Some(modules)) = (all, &page.modules) {
        modules.together(all);
    }
    let expected = activation.as_ref().map(|(_, label)| *label);
    #[cfg(feature = "toast-activation")]
    let page = {
        let mut page = page;
        page.activation = activation.map(|(active, _)| active);
        page
    };
    let program = Program::admit_with(plan, &app.start, &page).unwrap();
    Page::open(|wake| {
        let display = Display::start(&program, page, SIZE, 96, Targets::default(), wake).unwrap();
        if let Some(label) = expected {
            assert_eq!(display.host.text("heard").as_deref(), Some(label));
        }
        display
    })
}

struct Reminded {
    page: Page,
    screen: Screen,
    changed: mpsc::Receiver<()>,
}

impl Reminded {
    fn open() -> Self {
        Self::with(APP)
    }

    fn with(source: &str) -> Self {
        Self::with_provider(source, |toasts| toasts)
    }

    fn with_provider(
        source: &str,
        wrap: impl FnOnce(Box<dyn Service>) -> Box<dyn Service>,
    ) -> Self {
        let mut app = Self::launch(source, None, wrap);
        app.page.says("Start page");
        app
    }

    fn launch(
        source: &str,
        activation: Option<(Activation, &str)>,
        wrap: impl FnOnce(Box<dyn Service>) -> Box<dyn Service>,
    ) -> Self {
        let (send, changed) = mpsc::channel();
        let screen = Screen {
            #[cfg(feature = "toast-activation")]
            activation: activation.as_ref().map(|(active, _)| active.clone()),
            toasts: Arc::default(),
            changed: send,
        };
        let page = open_with(
            wrap(Box::new(Reminders(screen.clone()))),
            "/",
            source,
            activation,
            |p| p,
        );
        Self {
            page,
            screen,
            changed,
        }
    }

    /// Press a button that posts or cancels one reminder, and read the texts on screen.
    fn press(&mut self, button: &str) -> Vec<String> {
        click(&mut self.page.display, button);
        let limit = Duration::from_secs(20);
        self.changed.recv_timeout(limit).expect("no call");
        // The screen sees Show before the provider commits its ticket.
        while self.page.display.host.unanswered() != 0 {
            self.page.woken.recv_timeout(limit).expect("no answer");
            send(&mut self.page.display, exact_windows::Input::Tick);
        }
        let toasts = self.screen.toasts.lock().unwrap();
        toasts.values().map(|(xml, _)| xml.clone()).collect()
    }

    /// Click a toast on a thread of the system, while the window is hidden.
    fn click(&mut self, tag: &str) {
        self.activate(tag, "", "");
    }

    fn activate(&mut self, tag: &str, argument: &'static str, reply: &'static str) {
        let toast = self.screen.toasts.lock().unwrap().remove(tag);
        let (_, click) = toast.unwrap();
        self.page.display.host.take_window();
        std::thread::spawn(move || click.unwrap()(argument, reply))
            .join()
            .unwrap();
    }
}

#[test]
fn seeded_the_last_post_of_an_id_stays_until_a_cancel() {
    let mut app = Reminded::open();
    let shown = app.press("remind");
    assert!(matches!(&shown[..], [one] if one.contains("<text>First</text>")));
    // Two posts in one action reach the system once.
    let shown = app.press("twice");
    assert!(
        matches!(&shown[..], [one] if one.contains("<text>Third</text><text>Due</text>")),
        "{shown:?}"
    );
    assert!(app.press("clear").is_empty());
    assert!(app.changed.try_recv().is_err());
}

#[test]
fn seeded_a_click_opens_its_page_once_and_shows_the_window() {
    let mut app = Reminded::open();
    app.press("remind");
    app.press("twice");
    app.click("review");
    app.page.says("Note 43");
    assert_eq!(app.page.display.host.take_window(), Some(true));
    click(&mut app.page.display, "back");
    app.page.says("Start page");
    send(&mut app.page.display, exact_windows::Input::Tick);
    app.page.says("Start page");
    assert_eq!(app.page.display.host.take_window(), None);
}

#[test]
fn seeded_a_click_without_a_page_only_shows_the_window() {
    let mut app = Reminded::open();
    app.press("remind");
    app.click("review");
    app.page.says("Note 42");
    click(&mut app.page.display, "back");
    app.page.says("Start page");
    app.press("plain");
    app.click("plain");
    app.page.says("Start page");
    assert_eq!(app.page.display.host.take_window(), Some(true));
}

const BUTTONS: &str = r#"use scheduleLocal, ReminderAction, notificationclick, NotificationEvent from "PACKAGE"
routes nav:
  home "/":
    note "/notes/:id"
component App:
  state heard = "Start page"
  action receive(e: NotificationEvent):
    heard = `${e.id}|${e.title}|${e.body}|${e.action}|${e.reply}|${e.data}`
  action remind:
    scheduleLocal(id="42", title="Note", body="Due", actions=[ReminderAction(action="read&keep", title="Read & \"keep\"", placeholder=none, textInputButtonTitle=none), ReminderAction(action="reply", title="Reply", placeholder=some("Say <hi>"), textInputButtonTitle=some("Send"))])
  action route:
    scheduleLocal(id="42", title="Open", tapUrl="/notes/42")
  action plain:
    scheduleLocal(id="42", title="Plain")
  view:
    column notificationclick=receive:
      text heard id="heard"
      if top(nav).name == "note":
        text `Note ${top(nav).params.id}`
      button "Remind" id="remind" press=remind
      button "Route" id="route" press=route
      button "Plain" id="plain" press=plain
"#;

#[test]
fn seeded_buttons_and_replies_reach_the_root_but_a_path_skips_it() {
    let mut app = Reminded::with(BUTTONS);
    let shown = app.press("remind");
    let xml = &shown[0];
    assert!(
        xml.contains(r#"<action content="Read &amp; &quot;keep&quot;" arguments="0""#),
        "{xml}"
    );
    assert!(
        xml.contains(
            r#"<input id="reply-1" type="text" title="Reply" placeHolderContent="Say &lt;hi&gt;""#
        ),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<action content="Send" arguments="reply-1" hint-inputId="reply-1""#),
        "{xml}"
    );
    app.activate("42", "0", "unrelated");
    app.page.says("42|Note|Due|read&keep||{}");
    app.press("remind");
    app.activate("42", "reply-1", "Café");
    app.page.says("42|Note|Due|reply|Café|{}");
    app.press("remind");
    app.activate("42", "reply", "forged");
    send(&mut app.page.display, exact_windows::Input::Tick);
    app.page.says("42|Note|Due|reply|Café|{}");
    assert_eq!(app.page.display.host.take_window(), None);
    app.press("remind");
    app.click("42");
    app.page.says("42|Note|Due|||{}");
    assert_eq!(app.page.display.host.take_window(), Some(true));
    app.press("plain");
    app.click("42");
    app.page.says("42|Plain||||{}");
    app.press("route");
    app.click("42");
    app.page.says("Note 42");
    app.page.says("42|Plain||||{}");
}

/// Answers a post with the click of a toast that an earlier version of the app posted.
struct Earlier;

impl Service for Earlier {
    fn invoke(&mut self, context: &Context, name: &str, _: &Fields) -> Result<Json, String> {
        let page = match name {
            "cancelLocal" => "/archive/1",
            _ => "/notes/42",
        };
        context.opener()?.open(Some(page.into()));
        Ok(Json::Null)
    }
}

#[test]
fn seeded_a_click_for_a_removed_page_opens_the_apps_start_url() {
    let mut page = open(Box::new(Earlier), "/inbox", APP);
    page.says("Inbox");
    click(&mut page.display, "remind");
    page.says("Note 42");
    page.display.host.take_window();
    click(&mut page.display, "clear");
    page.says("Inbox");
    assert_eq!(page.display.host.take_window(), Some(true));
}

#[test]
fn badge_calls_reach_the_provider() {
    let source = r#"use setAppBadge, clearAppBadge from "PACKAGE"
component App:
  action unread:
    setAppBadge(count=12)
  action read:
    clearAppBadge()
  action reset:
    setAppBadge(count=0)
  view:
    column:
      text "Inbox"
      button "Unread" id="unread" press=unread
      button "Read" id="read" press=read
      button "Reset" id="reset" press=reset
"#;
    let (send, calls) = mpsc::channel();
    let service = badge::Badges(
        move |count| send.send(count).map_err(|e| e.to_string()),
        None,
    );
    let mut page = open(Box::new(service), "/", source);
    page.says("Inbox");
    for (button, expected) in [("unread", 12), ("read", 0), ("unread", 12), ("reset", 0)] {
        click(&mut page.display, button);
        assert_eq!(
            calls.recv_timeout(Duration::from_secs(20)).unwrap(),
            expected
        );
    }
}

#[test]
fn badges_forward_posts_and_cancellations_to_the_toast_provider() {
    let source = APP
        .replace(
            "use scheduleLocal",
            "use setAppBadge, clearAppBadge, scheduleLocal",
        )
        .replace("action remind:", "action remind:\n    setAppBadge(count=1)")
        .replace("action clear:", "action clear:\n    clearAppBadge()");
    let (send, counts) = mpsc::channel();
    let mut app = Reminded::with_provider(&source, |toasts| {
        Box::new(badge::Badges(
            move |count| send.send(count).map_err(|e| e.to_string()),
            Some(toasts),
        ))
    });
    assert_eq!(app.press("remind").len(), 1);
    assert_eq!(counts.recv_timeout(Duration::from_secs(20)).unwrap(), 1);
    assert!(app.press("clear").is_empty());
    assert_eq!(counts.recv_timeout(Duration::from_secs(20)).unwrap(), 0);
}

const ASKING: &str = r#"use notificationStatus, NotificationStatus, setAppBadge from "PACKAGE"
type Page = { hasFocus: bool }
component App:
  resource page = exactPage() as shape Page
  resource permission = notificationStatus() as shape NotificationStatus
  action count:
    setAppBadge(count=3)
    refresh permission
  action checkAgain:
    refresh permission
  task returned when page.hasFocus key=page.hasFocus:
    change(checkAgain)
  view:
    column:
      text `Reminders ${permission.state}`
      text (permission.available ? "Service" : "No service")
      button "Count" id="count" press=count
"#;

#[test]
fn seeded_an_app_reads_the_choice_again_when_its_window_is_in_front() {
    let choice = Arc::new(Mutex::new(Some(true)));
    let read = choice.clone();
    let (put, counts) = mpsc::channel();
    let badges = badge::Badges(
        move |count| put.send(count).map_err(|e| e.to_string()),
        None,
    );
    let mut page = open_with(Box::new(badges), "/", ASKING, None, |package| {
        package.with_permission(move |_| *read.lock().unwrap())
    });
    page.says("Reminders granted");
    page.says("Service");
    // The window's loop runs the tasks that are due.
    let clock = std::rc::Rc::new(std::cell::Cell::new(0.));
    let time = clock.clone();
    let lent = Box::new(move || time.get());
    page.display.host.lend_clock(lent).unwrap();
    for (now, state, service) in [
        (Some(false), "denied", "Service"),
        (None, "denied", "No service"),
        (Some(true), "granted", "Service"),
    ] {
        page.display.host.follow_kept(false, false, 0).unwrap();
        *choice.lock().unwrap() = now;
        page.display.host.follow_kept(true, false, 0).unwrap();
        clock.set(clock.get() + 1000.);
        page.display.host.wake(clock.get()).unwrap();
        page.says(&format!("Reminders {state}"));
        page.says(service);
    }
    *choice.lock().unwrap() = Some(false);
    click(&mut page.display, "count");
    page.says("Reminders denied");
    // The question leaves the other call of its turn in place.
    assert_eq!(counts.recv_timeout(Duration::from_secs(20)).unwrap(), 3);
}

/// The program of an app that only asks has no toasts (`cli/src/ops/windows/providers.rs`).
#[test]
fn an_app_that_only_asks_gets_its_answers_without_a_toast_provider() {
    let source = r#"use notificationStatus, NotificationStatus from "PACKAGE"
component App:
  resource permission = notificationStatus() as shape NotificationStatus
  view:
    text `Reminders ${permission.state}`
"#;
    let unused = badge::Badges(|_: u32| Ok(()), None);
    let mut page = open_with(Box::new(unused), "/", source, None, |package| {
        package.with_permission(|_| Some(false))
    });
    page.says("Reminders denied");
}

#[cfg(feature = "toast-activation")]
fn listening(dir: &std::path::Path) -> Activation {
    let active = Activation::default();
    active.start(dir);
    active
}

#[cfg(feature = "toast-activation")]
fn launch(xml: &str) -> &str {
    xml.split_once("launch=\"")
        .expect("a click must survive exit")
        .1
        .split('"')
        .next()
        .unwrap()
}

#[cfg(feature = "toast-activation")]
#[test]
fn seeded_a_reply_after_exit_reaches_the_first_frame_once() {
    let dir = tempfile::tempdir().unwrap();
    let activator = || listening(dir.path());
    let app = |active, label| Reminded::launch(BUTTONS, Some((active, label)), |s| s);
    let mut first = app(activator(), "Start page");
    let old = first.press("plain").pop().unwrap();
    let xml = first.press("remind").pop().unwrap();
    drop(first);
    let key = launch(&xml);
    let argument = format!("{key}:reply-1");
    assert!(xml.contains(&format!("arguments=\"{argument}\"")));
    let active = activator();
    assert!(!active.press(launch(&old), "").unwrap());
    assert!(!active.press(&format!("{key}:reply-0"), "wrong").unwrap());
    assert!(!active.wait(Duration::ZERO));
    assert!(active.press(&argument, "Café").unwrap());
    assert!(active.wait(Duration::ZERO));
    let mut second = app(active.clone(), "42|Note|Due|reply|Café|{}");
    let tree = second.page.display.targets().watch().tree();
    assert!(
        tree.items
            .iter()
            .any(|e| e.name == "42|Note|Due|reply|Café|{}"),
        "{:?}",
        tree.items
    );
    assert!(!active.press(&argument, "again").unwrap());
    let route = second.press("route").pop().unwrap();
    assert!(active.press(launch(&route), "").unwrap());
    second.page.says("Note 42");
    drop(second);
    assert!(!activator().press(&argument, "again").unwrap());
}

/// Windows cannot start a development session again, so its toasts carry their own clicks.
#[test]
fn a_click_on_a_reminder_of_a_closed_window_goes_to_the_oldest_open_one() {
    let all = std::sync::OnceLock::new();
    let (send, changed) = mpsc::channel();
    let screen = Screen {
        #[cfg(feature = "toast-activation")]
        activation: None,
        toasts: Arc::default(),
        changed: send,
    };
    let open = || {
        let service = Box::new(Reminders(screen.clone()));
        let wrap = |p: Package| p.for_window(&all);
        open_in(None, service, "/", APP, None, Some(&all), wrap)
    };
    let mut windows = [(); 3].map(|()| open());
    let press = |page: &mut Page| {
        click(&mut page.display, "remind");
        changed.recv_timeout(Duration::from_secs(20)).unwrap();
        while page.display.host.unanswered() != 0 {
            page.woken.recv_timeout(Duration::from_secs(20)).unwrap();
            support::send(&mut page.display, exact_windows::Input::Tick);
        }
        let (_, click) = screen.toasts.lock().unwrap().pop_first().unwrap().1;
        click.unwrap()
    };
    windows.iter_mut().for_each(|page| page.says("Start page"));
    // While its window is open, a click goes there.
    press(&mut windows[1])("", "");
    windows[1].says("Note 42");
    let click = press(&mut windows[0]);
    let [first, second, mut third] = windows;
    drop((first, second));
    click("", "");
    third.says("Note 42");
    // No window is left.
    let click = press(&mut third);
    drop(third);
    click("", "");
}

/// One provider serves both windows, so the second window's own never opens. A reminder outlives
/// the window that posted it.
#[cfg(feature = "toast-activation")]
#[test]
fn two_windows_share_the_reminders_of_their_app() {
    let dir = tempfile::tempdir().unwrap();
    let active = listening(dir.path());
    let all = std::sync::OnceLock::new();
    let (send, changed) = mpsc::channel();
    let open = |toasts: &Arc<Mutex<_>>| {
        let screen = Screen {
            activation: Some(active.clone()),
            toasts: toasts.clone(),
            changed: send.clone(),
        };
        let service = Box::new(Reminders(screen));
        let clicks = Some((active.clone(), "Start page"));
        open_with(service, "/", BUTTONS, clicks, |p| p.for_window(&all))
    };
    let [first, second] = [(); 2].map(|()| Arc::<Mutex<BTreeMap<_, _>>>::default());
    let mut windows = [open(&first), open(&second)];
    for (page, button) in windows.iter_mut().zip(["plain", "route"]) {
        page.says("Start page");
        click(&mut page.display, button);
        changed.recv_timeout(Duration::from_secs(20)).unwrap();
        while page.display.host.unanswered() != 0 {
            page.woken.recv_timeout(Duration::from_secs(20)).unwrap();
            support::send(&mut page.display, exact_windows::Input::Tick);
        }
    }
    assert!(second.lock().unwrap().is_empty());
    let shown = first.lock().unwrap()["42"].0.clone();
    assert!(shown.contains("<text>Open</text>"), "{shown}");
    let [first, mut second] = windows;
    assert_eq!(active.connected_windows(), 2);
    drop(first);
    assert_eq!(active.connected_windows(), 1);
    assert!(active.press(launch(&shown), "").unwrap());
    second.says("Note 42");
    drop(second);
    assert_eq!(active.connected_windows(), 0);
}

#[cfg(feature = "toast-activation")]
#[test]
fn seeded_two_clicks_share_one_launch_and_a_cancel_retires_the_ticket() {
    let dir = tempfile::tempdir().unwrap();
    let source = APP
        .replace(
            "use scheduleLocal",
            "use notificationclick, NotificationEvent, scheduleLocal",
        )
        .replace(
            "  action remind:",
            r#"  state heard = "-"
  action receive(e: NotificationEvent):
    heard = `${heard}${e.id}`
  action remind:"#,
        )
        .replace(
            "    column:",
            "    column notificationclick=receive:\n      text heard id=\"heard\"",
        );
    let app = |active, label| Reminded::launch(&source, Some((active, label)), |s| s);
    let mut first = app(listening(dir.path()), "-");
    let cancelled = first.press("remind").pop().unwrap();
    first.press("clear");
    let route = first.press("remind").pop().unwrap();
    let plain = first
        .press("plain")
        .into_iter()
        .find(|x| x.contains("<text>Plain"))
        .unwrap();
    drop(first);
    let claim = || exact_windows_app::saved::Folder::open(dir.path().join("state")).unwrap();
    let _owner = claim().unwrap();
    let active = listening(dir.path());
    assert!(!active.press(launch(&cancelled), "").unwrap());
    assert!(active.press(launch(&route), "").unwrap());
    assert!(claim().is_none());
    assert!(active.press(launch(&plain), "").unwrap());
    let second = app(active, "-plain");
    let tree = second.page.display.targets().watch().tree();
    for label in ["Note 42", "-plain"] {
        assert!(
            tree.items.iter().any(|e| e.name == label),
            "{:?}",
            tree.items
        );
    }
}

const TIMED: &str = r#"use scheduleLocal, cancelLocal, notificationclick, NotificationEvent from "PACKAGE"
component App:
  state due = DUE
  state heard = "Start page"
  action receive(e: NotificationEvent):
    heard = `Heard ${e.id}`
  action once:
    scheduleLocal(id="tea", title="Tea", at=due)
  action each:
    scheduleLocal(id="walk", title="Walk", body="Go", daily="09:00")
  action clear:
    cancelLocal(id="tea")
    cancelLocal(id="walk")
  view:
    column notificationclick=receive:
      text heard
      button "Once" id="once" press=once
      button "Each" id="each" press=each
      button "Clear" id="clear" press=clear
"#;

const SECOND: i64 = 1000;
const HOUR: i64 = 3600 * SECOND;
const DAY: i64 = 24 * HOUR;
/// 07:00 UTC on 28 March 2026. Clocks in this test are an hour ahead, and two from 29 March.
const NOW: i64 = 1_774_681_200_000;
const SUMMER: i64 = NOW - 7 * HOUR + DAY + HOUR;

/// Windows with a clock of the test's own: the toasts on screen, and those that wait.
#[derive(Clone)]
struct Pc(Arc<Mutex<State>>);

struct State {
    #[cfg(feature = "toast-activation")]
    active: Option<Activation>,
    now: i64,
    signed_in: i64,
    waiting: BTreeMap<(String, i64), String>,
    shown: BTreeMap<String, String>,
    clicks: BTreeMap<String, Click>,
    /// Each toast that appeared, with the time.
    log: Vec<(String, i64)>,
    /// Whether Windows refuses to show, and to schedule.
    refuses: (bool, bool),
    refused: usize,
}

impl State {
    fn answer(&mut self, refuses: bool) -> Result<(), String> {
        if refuses {
            self.refused += 1;
            return Err("Unavailable: refused".into());
        }
        Ok(())
    }
}

impl Pc {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(State {
            #[cfg(feature = "toast-activation")]
            active: None,
            now: NOW,
            signed_in: 0,
            waiting: BTreeMap::new(),
            shown: BTreeMap::new(),
            clicks: BTreeMap::new(),
            log: Vec::new(),
            refuses: (false, false),
            refused: 0,
        })))
    }

    fn get<T>(&self, read: impl FnOnce(&mut State) -> T) -> T {
        read(&mut self.0.lock().unwrap())
    }

    /// Time passes with nobody at the app. Windows shows what it holds.
    fn wait_until(&self, now: i64) {
        self.get(|pc| {
            pc.now = now;
            let later = pc.waiting.split_off(&(String::new(), i64::MIN));
            for ((tag, at), xml) in later {
                if at > now {
                    pc.waiting.insert((tag, at), xml);
                } else {
                    pc.shown.insert(tag.clone(), xml);
                    pc.log.push((tag, at));
                }
            }
        });
    }

    /// The computer is off until `now`, and Windows drops what was due.
    fn off_until(&self, now: i64) {
        self.get(|pc| {
            (pc.now, pc.signed_in) = (now, now);
            pc.waiting.retain(|(_, at), _| *at > now);
            pc.shown.clear();
        });
    }

    /// The computer sleeps until `now` while the app is open. Windows then shows what it holds,
    /// except what it drops, and the person removes that before the app looks.
    fn sleep_until(&self, now: i64) {
        self.get(|pc| {
            pc.now = now;
            for (tag, at) in std::mem::take(&mut pc.waiting).into_keys() {
                if now - at <= 5 * 60 * SECOND {
                    pc.log.push((tag, at));
                }
            }
        });
    }

    #[track_caller]
    fn until(&self, what: &str, done: impl Fn(&State) -> bool) {
        let start = Instant::now();
        while !self.get(|pc| done(pc)) {
            assert!(start.elapsed() < Duration::from_secs(20), "no {what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Close the app, and wait until its threads have let go of this computer.
    #[track_caller]
    fn close(&self, page: Page) {
        drop(page);
        let start = Instant::now();
        while Arc::strong_count(&self.0) > 1 {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "the app still runs"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Time for the app to do something that it must not do.
    fn rest(&self) {
        std::thread::sleep(Duration::from_millis(100));
    }

    fn open(&self, data: &Path) -> Page {
        let pc = self.clone();
        let source = TIMED.replace("DUE", &(NOW + HOUR).to_string());
        let toasts = Box::new(Reminders(self.clone()));
        let mut page = open_in(
            Some(data.into()),
            toasts,
            "/",
            &source,
            None,
            None,
            |package| package.with_times(Ahead(pc.clone()), pc),
        );
        page.says("Start page");
        page
    }
}

impl Notifier for Pc {
    fn show(
        &mut self,
        _: &Context,
        tag: &str,
        xml: &str,
        click: Option<Click>,
    ) -> Result<(), String> {
        self.get(|pc| {
            pc.answer(pc.refuses.0)?;
            pc.shown.insert(tag.into(), xml.into());
            if let Some(click) = click {
                pc.clicks.insert(tag.into(), click);
            }
            pc.log.push((tag.into(), pc.now));
            Ok(())
        })
    }

    fn remove(&mut self, tag: &str) -> Result<(), String> {
        self.get(|pc| pc.shown.remove(tag));
        Ok(())
    }
}

impl Scheduler for Pc {
    #[cfg(feature = "toast-activation")]
    fn scheduled_activation(&self) -> Option<Activation> {
        self.get(|pc| pc.active.clone())
    }

    fn add(&mut self, _: &Context, tag: &str, at: i64, xml: &str) -> Result<(), String> {
        self.get(|pc| {
            assert!(at > pc.now, "Windows refuses a time that has passed");
            assert!(pc.waiting.len() < 4096);
            pc.answer(pc.refuses.1)?;
            pc.waiting.insert((tag.into(), at), xml.into());
            Ok(())
        })
    }

    fn clear(&mut self, tag: &str) -> Result<Vec<i64>, String> {
        Ok(self.get(|pc| {
            let times = pc.waiting.keys().filter(|key| key.0 == tag);
            let times: Vec<_> = times.map(|key| key.1).collect();
            pc.waiting.retain(|key, _| key.0 != tag);
            times
        }))
    }

    fn showing(&mut self, tag: &str) -> Option<String> {
        self.get(|pc| pc.shown.get(tag).cloned())
    }

    fn signed_in(&self) -> i64 {
        self.get(|pc| pc.signed_in)
    }
}

impl exact_windows::modules::schedule::Clock for Pc {
    fn now(&self) -> i64 {
        self.get(|pc| pc.now)
    }

    fn offset(&self, at: i64) -> i64 {
        HOUR * if at < SUMMER { 1 } else { 2 }
    }

    fn rest(&self) -> Duration {
        Duration::from_millis(5)
    }
}

fn named(tag: &str, at: i64) -> (String, i64) {
    (tag.into(), at)
}

#[test]
fn a_running_app_shows_each_reminder_once_at_its_time_and_hears_its_click() {
    let data = tempfile::tempdir().unwrap();
    let pc = Pc::new();
    let mut page = pc.open(data.path());
    click(&mut page.display, "once");
    click(&mut page.display, "each");
    pc.until("schedule", |pc| pc.waiting.len() == 31);
    // 09:00 is an hour earlier in UTC from the second day.
    let mornings = [NOW + HOUR, NOW + DAY, NOW + 2 * DAY];
    for at in mornings {
        // Windows would show its copy a little later.
        let copy = named("walk", at + 5 * SECOND);
        assert!(pc.get(|pc| pc.waiting.contains_key(&copy)), "{at}");
    }
    assert!(pc.get(|pc| pc.log.is_empty()));
    pc.wait_until(mornings[0]);
    pc.until("reminders", |pc| pc.log.len() == 2);
    let expected = [named("tea", mornings[0]), named("walk", mornings[0])];
    pc.until("the next month", |pc| pc.waiting.len() == 30);
    pc.wait_until(mornings[0] + 10 * SECOND);
    pc.rest();
    assert_eq!(pc.get(|pc| pc.log.clone()), expected);
    let clicked = pc.get(|pc| pc.clicks.remove("tea")).unwrap();
    std::thread::spawn(move || clicked("", "")).join().unwrap();
    page.says("Heard tea");
    pc.wait_until(mornings[1]);
    pc.until("the next day", |pc| pc.log.len() == 3);
    assert_eq!(pc.get(|pc| pc.log[2].clone()), named("walk", mornings[1]));
    click(&mut page.display, "clear");
    pc.until("cancel", |pc| pc.waiting.is_empty() && pc.shown.is_empty());
    pc.wait_until(mornings[2] + DAY);
    pc.rest();
    assert_eq!(pc.get(|pc| pc.log.len()), 3);
}

#[test]
fn windows_shows_reminders_of_a_closed_app_and_the_next_start_repeats_none() {
    let data = tempfile::tempdir().unwrap();
    let pc = Pc::new();
    let mut page = pc.open(data.path());
    click(&mut page.display, "once");
    click(&mut page.display, "each");
    pc.until("schedule", |pc| pc.waiting.len() == 31);
    pc.close(page);
    pc.wait_until(NOW + 2 * HOUR);
    let copies = [
        named("tea", NOW + HOUR + 5 * SECOND),
        named("walk", NOW + HOUR + 5 * SECOND),
    ];
    assert_eq!(pc.get(|pc| pc.log.clone()), copies);
    // One toast is still there, and the person has removed the other.
    pc.get(|pc| pc.shown.remove("walk"));
    let page = pc.open(data.path());
    pc.until("the next month", |pc| pc.waiting.len() == 30);
    pc.rest();
    assert_eq!(pc.get(|pc| pc.log.len()), 2);
    pc.close(page);
    // The computer is off for three mornings.
    let evening = NOW + 4 * DAY + 10 * HOUR;
    pc.off_until(evening);
    let mut page = pc.open(data.path());
    pc.until("overdue reminder", |pc| pc.log.len() == 3);
    assert_eq!(pc.get(|pc| pc.log[2].clone()), named("walk", evening));
    pc.until("the next month", |pc| pc.waiting.len() == 30);
    // This run cancels what an earlier one set.
    click(&mut page.display, "clear");
    pc.until("cancel", |pc| pc.waiting.is_empty() && pc.shown.is_empty());
    pc.close(page);
    let page = pc.open(data.path());
    pc.rest();
    assert_eq!(pc.get(|pc| (pc.log.len(), pc.waiting.len())), (3, 0));
    drop(page);
}

#[test]
fn an_app_that_slept_shows_only_what_windows_dropped() {
    for (late, shows) in [(30 * SECOND, false), (HOUR, true)] {
        let data = tempfile::tempdir().unwrap();
        let pc = Pc::new();
        let mut page = pc.open(data.path());
        click(&mut page.display, "once");
        pc.until("schedule", |pc| pc.waiting.len() == 1);
        let due = NOW + HOUR;
        pc.sleep_until(due + late);
        let expected = if shows {
            pc.until("dropped reminder", |pc| !pc.log.is_empty());
            due + late
        } else {
            due + 5 * SECOND
        };
        pc.rest();
        assert_eq!(pc.get(|pc| pc.log.clone()), [named("tea", expected)]);
    }
}

#[test]
fn windows_keeps_the_next_days_while_a_toast_cannot_show() {
    let data = tempfile::tempdir().unwrap();
    let pc = Pc::new();
    let mut page = pc.open(data.path());
    click(&mut page.display, "each");
    pc.until("schedule", |pc| pc.waiting.len() == 30);
    pc.get(|pc| pc.refuses.0 = true);
    pc.wait_until(NOW + HOUR);
    pc.until("three tries", |pc| pc.refused >= 3);
    let next = named("walk", NOW + DAY + 5 * SECOND);
    pc.until("the next days", |pc| pc.waiting.contains_key(&next));
    pc.get(|pc| pc.refuses.0 = false);
    pc.until("the late reminder", |pc| pc.log.len() == 1);
    // The next one comes once too.
    pc.wait_until(NOW + DAY);
    pc.until("the next day", |pc| pc.log.len() == 2);
    pc.wait_until(NOW + DAY + 10 * SECOND);
    pc.rest();
    let expected = [named("walk", NOW + HOUR), named("walk", NOW + DAY)];
    assert_eq!(pc.get(|pc| pc.log.clone()), expected);
    // The app closes while a toast cannot show, and Windows shows that of the day after.
    pc.get(|pc| (pc.refuses.0, pc.refused) = (true, 0));
    pc.wait_until(NOW + 2 * DAY);
    pc.until("a try", |pc| pc.refused >= 2);
    pc.close(page);
    pc.wait_until(NOW + 3 * DAY + HOUR);
    pc.get(|pc| pc.refuses.0 = false);
    let _page = pc.open(data.path());
    pc.until("the next month", |pc| pc.waiting.len() == 30);
    pc.rest();
    let copy = named("walk", NOW + 3 * DAY + 5 * SECOND);
    assert_eq!(pc.get(|pc| pc.log.split_off(2)), [copy]);
}

#[test]
fn a_reminder_that_windows_or_the_disk_refuses_leaves_the_kept_one() {
    let data = tempfile::tempdir().unwrap();
    let pc = Pc::new();
    let mut page = pc.open(data.path());
    pc.get(|pc| pc.refuses.1 = true);
    click(&mut page.display, "once");
    pc.until("three tries", |pc| pc.refused >= 3);
    pc.get(|pc| pc.refuses.1 = false);
    let copy = named("tea", NOW + HOUR + 5 * SECOND);
    pc.until("a later try", |pc| pc.waiting.contains_key(&copy));
    // A folder in the place of the new file makes each save fail.
    let new = data.path().join("modules/notifications/reminders.new");
    // The app can still be saving.
    pc.until("the last save", |_| fs::create_dir(&new).is_ok());
    click(&mut page.display, "once");
    pc.rest();
    assert!(pc.get(|pc| pc.waiting.contains_key(&copy)));
    pc.wait_until(NOW + HOUR);
    pc.rest();
    assert!(pc.get(|pc| pc.log.is_empty()));
    fs::remove_dir(&new).unwrap();
    pc.until("the reminder", |pc| pc.log.len() == 1);
}

#[cfg(feature = "toast-activation")]
#[test]
fn the_toasts_windows_shows_after_exit_have_independent_clicks() {
    let data = tempfile::tempdir().unwrap();
    let pc = Pc::new();
    let open = |active: Activation, heard| {
        pc.get(|pc| pc.active = Some(active.clone()));
        let source = TIMED
            .replace("DUE", &(NOW + HOUR).to_string())
            .replace("text heard", "text heard id=\"heard\"");
        let toasts = Box::new(Reminders(pc.clone()));
        open_in(
            Some(data.path().into()),
            toasts,
            "/",
            &source,
            Some((active, heard)),
            None,
            |package| package.with_times(Ahead(pc.clone()), pc.clone()),
        )
    };
    let mut page = open(listening(data.path()), "Start page");
    click(&mut page.display, "once");
    click(&mut page.display, "each");
    pc.until("schedule", |pc| pc.waiting.len() == 31);
    drop(page);
    pc.until("the first worker to exit", |_| {
        Arc::strong_count(&pc.0) == 1
    });
    pc.wait_until(NOW + 2 * HOUR);
    let active = listening(data.path());
    let key = |tag: &str| pc.get(|pc| launch(&pc.shown[tag]).to_string());
    let tea = key("tea");
    let walk = key("walk");
    assert!(active.press(&tea, "").unwrap());
    let mut page = open(active.clone(), "Heard tea");
    pc.until("the next month", |pc| pc.waiting.len() == 30);
    assert!(!active.press(&tea, "").unwrap());
    assert!(active.press(&walk, "").unwrap());
    page.says("Heard walk");
    assert!(!active.press(&walk, "").unwrap());
    let next = pc.get(|pc| launch(&pc.waiting.values().next().unwrap()).to_owned());
    click(&mut page.display, "clear");
    pc.until("cancel", |pc| pc.waiting.is_empty() && pc.shown.is_empty());
    assert!(!active.press(&next, "").unwrap());
}
