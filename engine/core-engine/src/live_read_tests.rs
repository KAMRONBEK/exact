//! `live` sources (LLP 1016.004): when a read is asked again, and what stays on screen.
use super::*;
use crate::failure_tests::test_host;

const ROOM: &str = r#"type Note = { title: string }

source loadRoom(room: string, token: string) -> Note:
  url "https://rooms.example/{room}"
  method "POST"
  header "Authorization" "Bearer {token}"
  body json
  live

source rename(title: string) -> Note:
  url "https://rooms.example/rename"
  method "POST"
  body json

component App:
  state room = "a"
  state token = "t1"
  state here = true
  resource feed = loadRoom(room) with (token) when here as shape Note else empty(title="loading")
  mutation saved as shape Note
  mutation reloaded as shape Note refreshes feed
  action save():
    send saved = rename("mine")
  action saveAndReload():
    send reloaded = rename("mine")
  action move():
    room = "b"
  action renew():
    token = "t2"
  action leave():
    here = !here
  action again():
    refresh feed
  view:
    view:
      text feed.title
      text pending(feed) ? "pending" : "ready"
      text failed(feed) ? "failed" : "fine"
      text current(feed) ? "current" : "stale"
      button "save" press=save testId="save"
      button "saveAndReload" press=saveAndReload testId="saveAndReload"
      button "move" press=move testId="move"
      button "renew" press=renew testId="renew"
      button "leave" press=leave testId="leave"
      button "again" press=again testId="again"
"#;

struct App {
    engine: CoreEngine,
    scene: exact_scene::Snapshot,
}

type Asked = Work<Capability>;

impl App {
    fn open(source: &str) -> (Self, Asked) {
        let plan = contract::compile(source).unwrap();
        let viewport = Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        };
        let mut app = Self {
            engine: CoreEngine::new(&plan, 1, test_host(viewport)).unwrap(),
            scene: Default::default(),
        };
        app.engine.open("/").unwrap();
        app.draw();
        let mut work = app.engine.take_work();
        assert_eq!(work.len(), 1);
        (app, work.remove(0))
    }

    /// Open with the first answer on screen.
    fn shown(source: &str) -> Self {
        let (mut app, first) = Self::open(source);
        app.answer(&first, "one");
        app.sees(["one", "ready", "fine", "current"]);
        app
    }

    /// Take the next revision, if there is one, into the scene.
    fn draw(&mut self) -> bool {
        let Some(revision) = self.engine.take_revision().unwrap() else {
            return false;
        };
        self.scene.apply(&revision).unwrap();
        let header = &revision.header;
        self.engine.acknowledge(Acknowledgement::new(
            header.session,
            header.revision,
            header.generation,
        ));
        true
    }

    #[track_caller]
    fn sees(&mut self, expected: [&str; 4]) {
        self.draw();
        let tables = self.scene.tables();
        let texts = tables.sides.texts.values();
        let texts: Vec<_> = texts.map(|(_, text)| text.as_str()).take(4).collect();
        assert_eq!(texts, expected);
    }

    fn press(&mut self, id: &str) {
        self.draw();
        let found = self.engine.sync(Question::Find { test_id: id.into() });
        let Ok(Answered::Node(Some(node))) = found else {
            panic!("no `{id}`: {found:?}");
        };
        self.engine.post(Event::Press { node });
        assert_eq!(self.engine.run(), Verdict::Accepted);
    }

    /// Let `ms` pass and take what was asked.
    fn wait(&mut self, ms: f64) -> Vec<Asked> {
        self.engine.post(Event::Clock { by_ms: Some(ms) });
        assert_eq!(self.engine.run(), Verdict::Accepted);
        self.engine.take_work()
    }

    /// The one ask made at the end of the next `ms`, and not before.
    #[track_caller]
    fn asks_after(&mut self, ms: f64) -> Asked {
        assert!(self.wait(ms - 1.).is_empty(), "asked before {ms} ms");
        let mut work = self.wait(1.);
        assert_eq!(work.len(), 1, "one ask at {ms} ms");
        work.remove(0)
    }

    fn deliver(&mut self, work: &Asked, reply: Reply) -> Verdict {
        self.engine.deliver(&work.capability, reply)
    }

    fn answer(&mut self, work: &Asked, title: &str) {
        let body = format!(r#"{{"title":"{title}"}}"#);
        assert_eq!(self.deliver(work, response(200, &body)), Verdict::Accepted);
    }

    fn refuse(&mut self, work: &Asked, status: u16) {
        assert_eq!(
            self.deliver(work, response(status, "{}")),
            Verdict::Accepted
        );
    }
}

fn response(status: u16, body: &str) -> Reply {
    Reply::Response {
        status,
        headers: Vec::new(),
        body: body.as_bytes().to_vec(),
    }
}

fn offline() -> Reply {
    Reply::Failed {
        kind: FailureKind::Network,
        message: "offline".into(),
    }
}

#[test]
fn a_live_read_asks_again_without_showing_it() {
    let mut app = App::shown(ROOM);
    let again = app.asks_after(1000.);
    assert_eq!(again.url, "https://rooms.example/a");
    assert!(again.forced, "no cache may answer a live read");
    assert!(!app.draw(), "asking draws nothing");
    // One ask is out at a time, however long it takes.
    assert!(app.wait(60_000.).is_empty());
    assert!(!app.draw());
}

#[test]
fn an_unchanged_answer_commits_nothing() {
    let mut app = App::shown(ROOM);
    for _ in 0..3 {
        let again = app.asks_after(1000.);
        let session = app.engine.session.as_ref().unwrap();
        let target = session.work_target(again.capability.record).unwrap();
        assert_eq!(
            session.hearing(target, Some(br#"{"title":"one"}"#)),
            Some(exact_core_plan::Hearing::Unchanged),
            "the same bytes are not decoded"
        );
        app.answer(&again, "one");
        assert!(!app.draw(), "the same bytes draw nothing");
    }
    // Other bytes with the same meaning are the same answer.
    let again = app.asks_after(1000.);
    let body = r#"{ "title": "one", "servedAt": 7 }"#;
    app.deliver(&again, response(200, body));
    assert!(!app.draw());
    app.asks_after(1000.);
}

#[test]
fn a_changed_answer_replaces_the_old_one_and_is_followed_sooner() {
    let mut app = App::shown(ROOM);
    let again = app.asks_after(1000.);
    app.answer(&again, "two");
    app.sees(["two", "ready", "fine", "current"]);
    let again = app.asks_after(250.);
    app.answer(&again, "two");
    app.asks_after(1000.);
}

#[test]
fn a_write_drops_the_answer_that_may_predate_it() {
    let mut app = App::shown(ROOM);
    let early = app.asks_after(1000.);
    app.press("save");
    let write = app.engine.take_work().remove(0);
    assert_eq!(write.url, "https://rooms.example/rename");
    app.answer(&early, "asked before the write");
    app.sees(["one", "ready", "fine", "current"]);
    // An upload that takes a while does not stop the others' changes.
    let during = app.asks_after(1000.);
    app.answer(&write, "mine");
    let after = app.wait(0.).remove(0);
    assert_eq!(app.engine.cancelled_work(), [during.capability.ticket()]);
    assert_eq!(
        app.deliver(&during, response(200, r#"{"title":"asked during it"}"#)),
        Verdict::Cancelled
    );
    app.sees(["one", "ready", "fine", "current"]);
    app.answer(&after, "mine");
    app.sees(["mine", "ready", "fine", "current"]);
}

#[test]
fn an_answer_that_races_the_next_ask_is_dropped() {
    let mut app = App::shown(ROOM);
    let during = app.asks_after(1000.);
    app.press("save");
    let write = app.engine.take_work().remove(0);
    app.answer(&write, "mine");
    // The write settled, and the clock has not run yet.
    app.answer(&during, "older");
    app.sees(["one", "ready", "fine", "current"]);
    let after = app.wait(0.).remove(0);
    app.answer(&after, "mine");
    app.sees(["mine", "ready", "fine", "current"]);
}

#[test]
fn a_refresh_replaces_the_outstanding_ask_and_shows_as_pending() {
    for id in ["again", "saveAndReload"] {
        let mut app = App::shown(ROOM);
        let early = app.asks_after(1000.);
        app.press(id);
        let mut work = app.engine.take_work();
        if id == "saveAndReload" {
            let write = work.remove(0);
            app.answer(&write, "mine");
            work = app.engine.take_work();
        }
        app.sees(["one", "pending", "fine", "current"]);
        assert_eq!(work.len(), 1, "{id}: one ask replaces it");
        assert_eq!(
            app.deliver(&early, response(200, r#"{"title":"older"}"#)),
            Verdict::Cancelled
        );
        app.answer(&work[0], "newer");
        app.sees(["newer", "ready", "fine", "current"]);
        app.asks_after(1000.);
    }
}

#[test]
fn a_write_during_the_first_load_keeps_it_pending() {
    let (mut app, first) = App::open(ROOM);
    app.press("save");
    let write = app.engine.take_work().remove(0);
    app.answer(&write, "mine");
    app.answer(&first, "older");
    app.sees(["loading", "pending", "fine", "stale"]);
    let after = app.wait(0.).remove(0);
    app.answer(&after, "mine");
    app.sees(["mine", "ready", "fine", "current"]);
}

#[test]
fn new_arguments_and_a_new_token_drop_the_old_answer() {
    for (id, url, current) in [
        ("move", "https://rooms.example/b", "stale"),
        ("renew", "https://rooms.example/a", "current"),
    ] {
        let mut app = App::shown(ROOM);
        let old = app.asks_after(1000.);
        app.press(id);
        let new = app.engine.take_work();
        assert_eq!(new.len(), 1, "{id}");
        assert_eq!(new[0].url, url);
        app.sees(["one", "pending", "fine", current]);
        assert_eq!(
            app.deliver(&old, response(200, r#"{"title":"old"}"#)),
            Verdict::Cancelled
        );
        // The same bytes under the new arguments are a new answer.
        app.answer(&new[0], "one");
        app.sees(["one", "ready", "fine", "current"]);
        let again = app.asks_after(1000.);
        assert_eq!(again.url, url);
        assert_eq!(again.headers, new[0].headers);
    }
}

#[test]
fn a_closed_read_stops_asking_and_opens_again() {
    let mut app = App::shown(ROOM);
    let old = app.asks_after(1000.);
    app.press("leave");
    assert_eq!(app.engine.cancelled_work(), [old.capability.ticket()]);
    assert!(app.wait(60_000.).is_empty());
    assert_eq!(app.engine.issued_deadline(), None);
    app.press("leave");
    let back = app.engine.take_work().remove(0);
    app.answer(&back, "two");
    app.sees(["two", "ready", "fine", "current"]);
}

#[test]
fn an_unmounted_reader_stops_asking() {
    let source = r#"type Note = { title: string }
source load() -> Note:
  url "https://rooms.example/a"
  live
component App:
  state here = true
  action leave():
    here = false
  view:
    view:
      button "leave" press=leave testId="leave"
      if here:
        Feed()
component Feed:
  resource feed = load() as shape Note else empty(title="loading")
  view:
    text feed.title
"#;
    let (mut app, first) = App::open(source);
    app.answer(&first, "one");
    let old = app.asks_after(1000.);
    app.press("leave");
    assert_eq!(app.engine.cancelled_work(), [old.capability.ticket()]);
    assert!(app.wait(60_000.).is_empty());
    assert_eq!(app.engine.issued_deadline(), None);
}

#[test]
fn failures_back_off_show_at_the_second_and_clear_on_recovery() {
    let mut app = App::shown(ROOM);
    let failures = [
        offline(),
        response(503, "{}"),
        response(429, "{}"),
        response(200, "not JSON"),
        response(408, "{}"),
        response(500, "{}"),
        offline(),
    ];
    let mut wait = 1000.;
    for (i, failure) in failures.into_iter().enumerate() {
        let ask = app.asks_after(wait);
        app.deliver(&ask, failure);
        let failed = if i == 0 { "fine" } else { "failed" };
        app.sees(["one", "ready", failed, "current"]);
        wait = [1000., 2000., 4000., 8000., 16_000., 30_000., 30_000.][i];
    }
    let ask = app.asks_after(wait);
    app.answer(&ask, "one");
    app.sees(["one", "ready", "fine", "current"]);
    // One failure after the recovery is the first in a row again.
    let ask = app.asks_after(1000.);
    app.deliver(&ask, offline());
    app.sees(["one", "ready", "fine", "current"]);
    app.asks_after(1000.);
}

#[test]
fn a_first_load_that_fails_shows_it_and_tries_again() {
    let (mut app, first) = App::open(ROOM);
    app.deliver(&first, offline());
    app.sees(["loading", "ready", "failed", "stale"]);
    let again = app.asks_after(1000.);
    app.answer(&again, "one");
    app.sees(["one", "ready", "fine", "current"]);
}

#[test]
fn a_failed_ask_for_new_arguments_keeps_the_old_answer_and_is_not_current() {
    let mut app = App::shown(ROOM);
    app.press("move");
    let moved = app.engine.take_work().remove(0);
    app.deliver(&moved, offline());
    app.sees(["one", "ready", "failed", "stale"]);
    let again = app.asks_after(1000.);
    app.answer(&again, "two");
    app.sees(["two", "ready", "fine", "current"]);
}

#[test]
fn a_refusal_stops_until_something_asks_again() {
    for id in ["renew", "move", "again"] {
        for status in [400, 401, 403, 404, 410] {
            let mut app = App::shown(ROOM);
            let again = app.asks_after(1000.);
            app.refuse(&again, status);
            app.sees(["one", "ready", "failed", "current"]);
            assert!(app.wait(600_000.).is_empty(), "{status} stops the asks");
            app.press(id);
            let new = app.engine.take_work().remove(0);
            app.answer(&new, "two");
            app.sees(["two", "ready", "fine", "current"]);
            app.asks_after(1000.);
        }
    }
}

#[test]
fn a_hidden_page_stops_asking_and_asks_on_return() {
    let mut app = App::shown(ROOM);
    let out = app.asks_after(1000.);
    assert_eq!(app.engine.set_window_visibility(false, true), Ok(true));
    app.answer(&out, "two");
    assert_eq!(app.engine.issued_deadline(), None);
    assert!(app.wait(600_000.).is_empty());
    assert_eq!(app.engine.set_window_visibility(true, false), Ok(true));
    let back = app.wait(0.);
    assert_eq!(back.len(), 1);
    // An ask that went out before the page was hidden may never be answered.
    for hidden in [true, false] {
        let shown = app.engine.set_window_page(!hidden, hidden, false, 0);
        assert_eq!(shown, Verdict::Accepted);
    }
    assert_eq!(app.wait(0.).len(), 1);
    assert_eq!(app.engine.cancelled_work(), [back[0].capability.ticket()]);
}

#[test]
fn a_return_to_the_page_starts_the_backoff_again() {
    let mut app = App::shown(ROOM);
    for wait in [1000., 1000., 2000., 4000.] {
        let ask = app.asks_after(wait);
        app.deliver(&ask, offline());
    }
    app.engine.set_window_visibility(false, true).unwrap();
    app.engine.set_window_visibility(true, false).unwrap();
    let back = app.wait(0.).remove(0);
    app.deliver(&back, offline());
    app.sees(["one", "ready", "failed", "current"]);
    app.asks_after(1000.);
}

/// A live read beside one that is not, on the same server and on another.
const PAIR: &str = r#"type Note = { title: string }

source loadRoom() -> Note:
  url "https://rooms.example/a"
  live

source near() -> Note:
  url "https://rooms.example/near"

source far() -> Note:
  url "https://far.example/far"

component App:
  state asks = ""
  resource feed = loadRoom() as shape Note else empty(title="loading")
  resource one = near() when asks == "near" as shape Note else empty(title="")
  resource two = far() when asks == "far" as shape Note else empty(title="")
  action near_():
    asks = "near"
  action far_():
    asks = "far"
  view:
    view:
      text feed.title
      text pending(feed) ? "pending" : "ready"
      text failed(feed) ? "failed" : "fine"
      text current(feed) ? "current" : "stale"
      text `${one.title}${two.title}`
      button "near" press=near_ testId="near"
      button "far" press=far_ testId="far"
"#;

impl App {
    /// Fail the asks of the live read until the next wait is 16 s.
    fn lose_the_connection(&mut self) {
        for wait in [1000., 1000., 2000., 4000., 8000.] {
            let ask = self.asks_after(wait);
            self.deliver(&ask, offline());
        }
        self.sees(["one", "ready", "failed", "current"]);
    }
}

#[test]
fn an_answer_from_the_same_server_ends_the_wait_after_a_failure() {
    for (id, status, wakes) in [
        ("near", 200, true),
        ("near", 503, false),
        ("far", 200, false),
    ] {
        let mut app = App::shown(PAIR);
        app.lose_the_connection();
        app.press(id);
        let other = app.engine.take_work().remove(0);
        let reply = response(status, r#"{"title":"other"}"#);
        assert_eq!(app.deliver(&other, reply), Verdict::Accepted);
        if !wakes {
            app.asks_after(16_000.);
            continue;
        }
        let back = app.wait(0.).remove(0);
        app.deliver(&back, offline());
        let again = app.asks_after(1000.);
        app.answer(&again, "two");
        app.sees(["two", "ready", "fine", "current"]);
    }
}

#[test]
fn a_healthy_live_read_leaves_the_backoff_of_its_neighbour_alone() {
    let source = PAIR
        .replace("/near\"\n", "/near\"\n  live\n")
        .replace("asks == \"near\"", "asks != \"far\"");
    let plan = contract::compile(&source).unwrap();
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let mut app = App {
        engine: CoreEngine::new(&plan, 1, test_host(viewport)).unwrap(),
        scene: Default::default(),
    };
    app.engine.open("/").unwrap();
    let mut asked = [0, 0];
    let mut work = app.engine.take_work();
    for _ in 0..31 {
        for ask in work {
            let broken = ask.url.ends_with("/a");
            asked[usize::from(broken)] += 1;
            if broken {
                app.refuse(&ask, 503);
            } else {
                app.answer(&ask, "near");
            }
        }
        work = app.wait(1000.);
    }
    assert_eq!(
        asked,
        [31, 5],
        "one ask a second, and at 0, 1, 3, 7 and 15 s"
    );
}

#[test]
fn a_window_that_gets_the_focus_ends_the_wait_after_a_failure() {
    let mut app = App::shown(ROOM);
    app.lose_the_connection();
    assert_eq!(app.engine.set_window_visibility(false, false), Ok(false));
    assert_eq!(app.engine.set_window_visibility(true, false), Ok(true));
    let back = app.wait(0.).remove(0);
    app.deliver(&back, offline());
    let again = app.asks_after(1000.);
    app.answer(&again, "two");
    app.sees(["two", "ready", "fine", "current"]);
}

#[test]
fn focus_alone_asks_for_nothing_while_the_server_answers() {
    let mut app = App::shown(ROOM);
    assert_eq!(app.engine.set_window_visibility(false, false), Ok(false));
    assert_eq!(app.engine.set_window_visibility(true, false), Ok(false));
    app.asks_after(1000.);
}

/// The app has no timer and reads no clock, so the read itself must supply the deadline.
#[test]
fn a_live_read_alone_gives_the_host_a_deadline() {
    let source = r#"type Note = { title: string }
source load() -> Note:
  url "https://rooms.example/a"
  live
component App:
  resource feed = load() as shape Note else empty(title="loading")
  view:
    text feed.title
"#;
    let (mut app, first) = App::open(source);
    assert_eq!(app.engine.issued_deadline(), None, "the first ask is out");
    app.answer(&first, "one");
    let deadline = app.engine.issued_deadline().expect("the next ask");
    assert_eq!(deadline.at_ms - deadline.now_ms, 1000.);
    app.asks_after(1000.);
    let plain = App::open(&source.replace("  live\n", ""));
    let (mut app, first) = plain;
    app.answer(&first, "one");
    assert_eq!(app.engine.issued_deadline(), None);
}

#[test]
fn an_equal_answer_in_other_bytes_settles_nothing() {
    let source = ROOM
        .replacen("  method \"POST\"\n", "", 1)
        .replacen("  body json\n", "", 1)
        .replace(
            "loadRoom(room) with (token) when here",
            r#"loadRoom("a", "t")"#,
        )
        .replace(
            r#"empty(title="loading")"#,
            r#"empty(title="loading") keep"#,
        );
    let mut app = App::shown(&source);
    app.engine.kept.as_mut().expect("the kept answer").dirty = false;
    for at in [7, 8] {
        let again = app.asks_after(1000.);
        let body = format!(r#"{{"title":"one","servedAt":{at}}}"#);
        app.deliver(&again, response(200, &body));
        assert!(!app.engine.kept.as_ref().unwrap().dirty, "nothing to save");
    }
    // After a failure showed, the same answer clears it.
    for _ in 0..2 {
        let again = app.asks_after(1000.);
        app.refuse(&again, 503);
    }
    app.sees(["one", "ready", "failed", "current"]);
    let again = app.asks_after(2000.);
    app.answer(&again, "one");
    app.sees(["one", "ready", "fine", "current"]);
}

/// Only a write that ended may have changed what the server answers.
#[test]
fn a_write_that_waits_its_turn_or_is_cleared_asks_nothing() {
    let source = ROOM
        .replace(
            "mutation saved as shape Note",
            "mutation saved as shape Note queue",
        )
        .replace(
            "  view:\n    view:",
            "  action clear():\n    saved = none\n  view:\n    view:",
        )
        .replace(
            "      button \"move\"",
            "      button \"clear\" press=clear testId=\"clear\"\n      button \"move\"",
        );
    let mut app = App::shown(&source);
    app.press("clear");
    assert!(app.wait(0.).is_empty(), "nothing was written");
    app.press("save");
    let first = app.engine.take_work().remove(0);
    app.press("save");
    assert!(app.wait(0.).is_empty(), "the second write waits");
    app.answer(&first, "mine");
    let next = app.wait(0.);
    assert_eq!(next[0].url, "https://rooms.example/rename");
}

#[test]
fn focus_does_not_wake_a_hidden_page() {
    let mut app = App::shown(ROOM);
    app.engine.set_window_visibility(false, true).unwrap();
    assert_eq!(app.engine.set_window_focus(false), Verdict::Accepted);
    assert!(app.wait(60_000.).is_empty());
    app.engine.set_window_visibility(true, false).unwrap();
    assert_eq!(app.wait(0.).len(), 1);
}

#[test]
fn a_page_that_opens_hidden_waits_to_be_seen() {
    let plan = contract::compile(ROOM).unwrap();
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let mut app = App {
        engine: CoreEngine::new(&plan, 1, test_host(viewport)).unwrap(),
        scene: Default::default(),
    };
    app.engine.set_window_visibility(false, true).unwrap();
    app.engine.open("/").unwrap();
    app.draw();
    let first = app.engine.take_work().remove(0);
    app.answer(&first, "one");
    assert!(app.wait(60_000.).is_empty());
    app.engine.set_window_visibility(true, false).unwrap();
    assert_eq!(app.wait(0.).len(), 1);
}

#[test]
fn a_visit_reread_leaves_an_unrelated_poll_alone() {
    let src = r#"type Note = { title: string }
source poll() -> Note:
  url "https://rooms.example/poll"
  live
source load(seq: number) -> number:
  url "https://rooms.example/state"
routes nav:
  home "/" Other
  chat "/chat" Chat
component App:
  resource feed = poll() as shape Note else empty()
  action openChat:
    nav = push(nav, "/chat")
  view:
    column:
      text feed.title
      text pending(feed) ? "pending" : "ready"
      text failed(feed) ? "failed" : "fine"
      text current(feed) ? "current" : "stale"
      button "Open" press=openChat testId="open"
      outlet
component Other:
  view:
    text "Away"
component Chat:
  state seq = 0
  resource messages = load() with seq as shape number
  action advance:
    seq = seq + 1
  view:
    column:
      text messages.toString()
      button "Event" press=advance testId="advance"
"#;
    let mut app = App::shown(src);
    app.press("open");
    let [read] = app.engine.take_work().try_into().ok().unwrap();
    let poll = app.asks_after(1000.);
    app.press("advance");
    assert_eq!(app.deliver(&read, response(200, "1")), Verdict::Accepted);
    let [next] = app
        .engine
        .take_work()
        .try_into()
        .ok()
        .expect("one follow-up");
    assert_eq!(next.url, read.url);
    app.answer(&poll, "two");
    app.sees(["two", "ready", "fine", "current"]);
}
