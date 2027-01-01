//! Several windows of one packaged app, on the display that stands in for the desktop
//! (LLP 1271.005 D17).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{
    app_windows::{run, AppWindows, Reach, Seat},
    Display, Held, Input, Program, Targets,
};
use exact_windows_api::{admit, encode, App, Art, Runner};
use exact_windows_app::{check, Standard};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::Duration,
};

const WAIT: Duration = Duration::from_secs(20);

const NOTES: &str = r#"routes nav:
  home "/" Home
  note "/note/:id" ?filter: string = "" Note
  tool "/tool/:name" Tool window=single
component App:
  view:
    column:
      outlet
component Home:
  state count = 0
  action add:
    count = count + 1
  action another:
    openWindow(path("note", "1"), reuse=false)
  action done:
    close()
  action filter:
    openWindow("/note/2?filter=new", reuse=true)
  action leave:
    openWindow(path("note", "9"))
    close()
  action again:
    openWindow(path("home"), reuse=true)
    close()
  view:
    column:
      button "Add" press=add testId="add"
      button "New window" press=another testId="another"
      button "Done" press=done testId="done"
      button "Filter" press=filter testId="filter"
      button "Open and close" press=leave testId="leave"
      button "Start again" press=again testId="again"
      link "Open" href=path("note", "2") target="_blank" testId="blank"
      link "New" href=path("note", "3") window="new" testId="new"
      link "Reuse" href=path("note", "2") window="reuse" testId="reuse"
      link "Plain" href=path("note", "4") testId="plain"
      link "Both" href=path("note", "5") press=add testId="both"
      text `${count}` testId="count"
      link "Pen" href=path("tool", "pen") window="auto" testId="pen"
      link "Brush" href=path("tool", "brush") window="auto" testId="brush"
      link "Auto" href=path("note", "6") window="auto" testId="auto"
component Note(id: string, filter: string):
  state count = 0
  action add:
    count = count + 1
  action home:
    openWindow(path("home"), reuse=true)
  action done:
    close()
  view:
    column:
      button "Add" press=add testId="add"
      button "Home" press=home testId="home"
      button "Done" press=done testId="done"
      text `${count}` testId="count"
component Tool(name: string):
  view:
    text "0" testId="count"
"#;

/// The windows after the sign-in belong to the person who signed in.
const MAIL: &str = r#"routes nav:
  inbox "/" Inbox:
    when signedIn else redirect login
  login "/login" Login
component App:
  state signedIn = true persist
  action leave:
    signedIn = false
    nav = reset(nav, "/login")
  view:
    column:
      button "Sign out" press=leave testId="leave"
      outlet
component Login:
  view:
    text "0" testId="count"
component Inbox:
  action another:
    openWindow(path("inbox"), reuse=false)
  view:
    column:
      button "New window" press=another testId="another"
      text "1" testId="count"
"#;

/// What `exact build windows` packs, and the program that the first page admits.
struct Packed(Vec<u8>, Runner, Program);

impl Packed {
    fn new(source: &str) -> Self {
        let plan = contract::compile(source).unwrap();
        let app = App {
            id: "org.exact.notes".into(),
            ..Default::default()
        };
        let runner = admit(&plan, &app).unwrap();
        let bytes = encode(&app, &plan, &Art::default()).unwrap();
        let (_, plan, page) = check(&bytes, runner).unwrap();
        let program = Program::admit_with(plan, "/", &page).unwrap();
        Self(bytes, runner, program)
    }

    fn page(&self) -> Standard {
        check(&self.0, self.1).unwrap().2
    }
}

/// What a window of the stand-in desktop shows and hears.
#[derive(Debug, PartialEq)]
enum Shown {
    Opened(u64, usize, String),
    Page(u64, String, Option<String>),
    Front(u64),
    Closed(u64),
}

enum Event {
    Press(&'static str),
    /// A click of the left button with Control held or without.
    Click(&'static str, bool),
    /// The middle button goes down on the first and comes up on the second.
    Middle(&'static str, &'static str),
    Input(Input),
}

struct Wire(u64, mpsc::Sender<Event>, mpsc::Sender<Shown>);

impl Reach for Wire {
    fn turn(&self) {
        let _ = self.1.send(Event::Input(Input::Tick));
    }
    fn present(&self) {
        let _ = self.2.send(Shown::Front(self.0));
    }
    fn close(&self) {
        let _ = self.1.send(Event::Input(Input::Close));
    }
}

type Inputs = Arc<Mutex<BTreeMap<u64, mpsc::Sender<Event>>>>;

/// One window without Win32: the calls of its engine thread in their order.
fn window(
    packed: &Packed,
    id: u64,
    seat: Seat,
    inputs: &Inputs,
    shown: mpsc::Sender<Shown>,
) -> Result<(), String> {
    let (tx, rx) = mpsc::channel();
    inputs.lock().unwrap().insert(id, tx.clone());
    shown
        .send(Shown::Opened(id, seat.place(), seat.url().into()))
        .unwrap();
    seat.join(Arc::new(Wire(id, tx.clone(), shown.clone())));
    let tx = Mutex::new(tx);
    let wake = move || {
        let _ = tx.lock().unwrap().send(Event::Input(Input::Tick));
    };
    let program = packed.2.window(&seat);
    let mut display = Display::start(
        &program,
        packed.page(),
        (400, 300),
        96,
        Targets::default(),
        wake,
    )?;
    let mut input = Input::Tick;
    let mut before = None;
    loop {
        seat.follow(&mut display.host);
        let running = display.dispatch(input, |frame, _| Ok(frame))?;
        let stays = seat.report(&mut display.host);
        let page = (display.host.url(), display.host.text("count"));
        if before.as_ref() != Some(&page) {
            shown
                .send(Shown::Page(id, page.0.clone(), page.1.clone()))
                .unwrap();
            before = Some(page);
        }
        if !running || !stays {
            break;
        }
        let middle = |name| support::middle(&display, name);
        input = match rx.recv().unwrap() {
            Event::Input(input) => input,
            Event::Middle(down, up) => Input::Middle(middle(down), middle(up)),
            Event::Click(id, control) => {
                let (x, y) = middle(id);
                let held = Held {
                    control,
                    ..Held::NONE
                };
                display.dispatch(Input::MouseDown(x, y, held), |frame, _| Ok(frame))?;
                Input::MouseUp(x, y, held)
            }
            Event::Press(id) => {
                let node = display.host.find(id).expect(id);
                display.host.press(node)?;
                Input::Tick
            }
        };
    }
    drop(seat);
    shown.send(Shown::Closed(id)).unwrap();
    Ok(())
}

struct Desktop {
    windows: Arc<Mutex<Option<AppWindows>>>,
    inputs: Inputs,
    shown: mpsc::Receiver<Shown>,
    /// Why a later window ended early.
    told: mpsc::Receiver<String>,
    done: mpsc::Receiver<Result<(), String>>,
}

impl Desktop {
    /// The desktop has room for `limit` windows in all.
    fn open(source: &str, limit: u64) -> Self {
        let packed = Packed::new(source);
        let inputs = Inputs::default();
        let (tx, shown) = mpsc::channel();
        let (end, done) = mpsc::channel();
        let (tell, told) = mpsc::channel();
        let (held, tx) = (inputs.clone(), Mutex::new(tx));
        let windows = Arc::<Mutex<_>>::default();
        let all = windows.clone();
        thread::spawn(move || {
            let opened = AtomicU64::new(0);
            let show = |seat: Seat| {
                *all.lock().unwrap() = Some(seat.windows().clone());
                let id = opened.fetch_add(1, Ordering::Relaxed) + 1;
                if id > limit {
                    return Err(format!("no room for {}", seat.url()));
                }
                let tx = tx.lock().unwrap().clone();
                window(&packed, id, seat, &held, tx)
            };
            let tell = Mutex::new(tell);
            let failed = |why| tell.lock().unwrap().send(why).unwrap();
            let result = run(packed.2.app(), "/", show, failed);
            let _ = end.send(result);
        });
        Self {
            windows,
            inputs,
            shown,
            told,
            done,
        }
    }
    fn send(&self, window: u64, event: Event) {
        let inputs = self.inputs.lock().unwrap();
        inputs[&window].send(event).unwrap();
    }
    fn press(&self, window: u64, id: &'static str) {
        self.send(window, Event::Press(id));
    }
    #[track_caller]
    fn see(&self, want: Shown) {
        assert_eq!(self.shown.recv_timeout(WAIT).expect("a window"), want);
    }
    #[track_caller]
    fn page(&self, window: u64, url: &str, count: u32) {
        self.see(Shown::Page(window, url.into(), Some(count.to_string())));
    }
    /// The launch of the app and its first page.
    fn launched(limit: u64) -> Self {
        let desktop = Self::open(NOTES, limit);
        desktop.see(Shown::Opened(1, 0, "/".into()));
        desktop.page(1, "/", 0);
        desktop
    }
    fn ends(self) {
        assert_eq!(self.done.recv_timeout(WAIT).expect("the end"), Ok(()));
        assert!(self.shown.try_recv().is_err() && self.told.try_recv().is_err());
    }
}

#[test]
fn two_windows_have_their_own_pages_and_the_last_one_ends_the_app() {
    let desktop = Desktop::launched(3);
    desktop.press(1, "add");
    desktop.page(1, "/", 1);
    desktop.press(1, "another");
    desktop.see(Shown::Opened(2, 1, "/note/1".into()));
    desktop.page(2, "/note/1", 0);
    for count in 1..=2 {
        desktop.press(2, "add");
        desktop.page(2, "/note/1", count);
    }
    desktop.press(1, "add");
    desktop.page(1, "/", 2);
    desktop.press(2, "done");
    desktop.see(Shown::Closed(2));
    assert!(desktop.done.try_recv().is_err());
    // The next window takes the place that is free again.
    desktop.press(1, "leave");
    let mut rest = [(); 2].map(|()| desktop.shown.recv_timeout(WAIT).unwrap());
    rest.sort_by_key(|shown| matches!(shown, Shown::Closed(_)));
    assert_eq!(
        rest,
        [Shown::Opened(3, 1, "/note/9".into()), Shown::Closed(1)]
    );
    desktop.page(3, "/note/9", 0);
    desktop.press(3, "done");
    desktop.see(Shown::Closed(3));
    desktop.ends();
}

#[test]
fn a_blank_link_opens_a_window_and_a_reused_page_comes_to_the_front() {
    let desktop = Desktop::launched(3);
    desktop.press(1, "blank");
    desktop.see(Shown::Opened(2, 1, "/note/2".into()));
    desktop.page(2, "/note/2", 0);
    desktop.press(1, "add");
    desktop.page(1, "/", 1);
    desktop.press(2, "home");
    desktop.see(Shown::Front(1));
    // It already shows that page, so the page keeps its state.
    desktop.press(1, "add");
    desktop.page(1, "/", 2);
    // The window of a note also shows that note at another address.
    desktop.press(1, "filter");
    desktop.see(Shown::Front(2));
    desktop.page(2, "/note/2?filter=new", 0);
    desktop.windows.lock().unwrap().take().unwrap().close();
    let mut closed = [(); 2].map(|()| match desktop.shown.recv_timeout(WAIT) {
        Ok(Shown::Closed(window)) => window,
        other => panic!("{other:?}"),
    });
    closed.sort();
    assert_eq!(closed, [1, 2]);
    desktop.ends();
}

#[test]
fn a_link_opens_the_window_that_it_or_the_person_names() {
    let desktop = Desktop::launched(6);
    desktop.press(1, "new");
    desktop.see(Shown::Opened(2, 1, "/note/3".into()));
    desktop.page(2, "/note/3", 0);
    desktop.press(1, "blank");
    desktop.see(Shown::Opened(3, 2, "/note/2".into()));
    desktop.page(3, "/note/2", 0);
    desktop.press(1, "reuse");
    desktop.see(Shown::Front(3));
    desktop.send(1, Event::Click("plain", true));
    desktop.see(Shown::Opened(4, 3, "/note/4".into()));
    desktop.page(4, "/note/4", 0);
    desktop.send(1, Event::Middle("plain", "plain"));
    desktop.see(Shown::Opened(5, 4, "/note/4".into()));
    desktop.page(5, "/note/4", 0);
    // A middle click opens the page of a link and runs no action. One between two links does nothing.
    desktop.send(1, Event::Middle("plain", "both"));
    desktop.send(1, Event::Middle("both", "both"));
    desktop.see(Shown::Opened(6, 5, "/note/5".into()));
    desktop.page(6, "/note/5", 0);
    desktop.send(1, Event::Click("both", true));
    desktop.page(1, "/", 1);
    desktop.send(1, Event::Click("plain", false));
    // The page below it keeps its count, which is found first.
    desktop.page(1, "/note/4", 1);
}

#[test]
fn the_line_of_a_route_decides_for_an_automatic_link() {
    let desktop = Desktop::launched(3);
    desktop.press(1, "pen");
    desktop.see(Shown::Opened(2, 1, "/tool/pen".into()));
    desktop.page(2, "/tool/pen", 0);
    desktop.press(1, "brush");
    desktop.see(Shown::Front(2));
    desktop.page(2, "/tool/brush", 0);
    desktop.press(1, "auto");
    desktop.see(Shown::Opened(3, 2, "/note/6".into()));
}

#[test]
fn a_page_asked_of_a_closing_window_opens_again() {
    let desktop = Desktop::launched(2);
    desktop.press(1, "again");
    desktop.see(Shown::Front(1));
    let mut rest = [(); 2].map(|()| desktop.shown.recv_timeout(WAIT).unwrap());
    rest.sort_by_key(|shown| matches!(shown, Shown::Closed(_)));
    assert_eq!(rest, [Shown::Opened(2, 0, "/".into()), Shown::Closed(1)]);
    desktop.page(2, "/", 0);
    desktop.press(2, "done");
    desktop.see(Shown::Closed(2));
    desktop.ends();
}

#[test]
fn a_window_without_others_says_that_its_page_asked_for_one() {
    let packed = Packed::new(NOTES);
    let size = (400, 300);
    let targets = Targets::default();
    let mut display = Display::start(&packed.2, packed.page(), size, 96, targets, || {}).unwrap();
    for (id, opens) in [("add", false), ("another", true), ("blank", true)] {
        let node = display.host.find(id).expect(id);
        display.host.press(node).unwrap();
        assert_eq!(display.host.opens_window(), opens, "{id}");
    }
}

#[test]
fn a_window_that_cannot_open_leaves_the_others() {
    let desktop = Desktop::launched(1);
    desktop.press(1, "another");
    let why = desktop.told.recv_timeout(WAIT).unwrap();
    assert_eq!(why, "no room for /note/1");
    desktop.press(1, "add");
    desktop.page(1, "/", 1);
    desktop.press(1, "done");
    desktop.see(Shown::Closed(1));
    desktop.ends();
}

#[test]
fn a_sign_out_closes_the_other_windows() {
    let desktop = Desktop::open(MAIL, 2);
    desktop.see(Shown::Opened(1, 0, "/".into()));
    desktop.page(1, "/", 1);
    desktop.press(1, "another");
    desktop.see(Shown::Opened(2, 1, "/".into()));
    desktop.page(2, "/", 1);
    desktop.press(1, "leave");
    // The shared setting can show the second window its sign-in page before it closes.
    let login = |id| Shown::Page(id, "/login".into(), Some("0".into()));
    let (mut signed_out, mut closed) = (false, false);
    while !(signed_out && closed) {
        match desktop.shown.recv_timeout(WAIT).unwrap() {
            shown if shown == login(1) => signed_out = true,
            shown if shown == login(2) => assert!(!closed),
            shown => {
                assert_eq!(shown, Shown::Closed(2));
                closed = true;
            }
        }
    }
    desktop.windows.lock().unwrap().take().unwrap().close();
    desktop.see(Shown::Closed(1));
    desktop.ends();
}
