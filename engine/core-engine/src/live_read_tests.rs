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
            session.hearing(target, Some((br#"{"title":"one"}"#, None)), false),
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
fn a_read_asks_once_more_when_a_write_settles_during_its_ask() {
    let mut app = App::shown(ROOM);
    let early = app.asks_after(1000.);
    app.press("save");
    let write = app.engine.take_work().remove(0);
    assert_eq!(write.url, "https://rooms.example/rename");
    // Until the write settles, an answer is as new as what the person knows.
    app.answer(&early, "two");
    app.sees(["two", "ready", "fine", "current"]);
    let during = app.asks_after(250.);
    app.answer(&write, "mine");
    for _ in 0..3 {
        app.press("save");
        let mut work = app.engine.take_work();
        assert_eq!(work.len(), 1, "only the write");
        app.answer(&work.remove(0), "mine");
        assert!(app.wait(120.).is_empty(), "one ask is out at a time");
    }
    assert!(app.engine.cancelled_work().is_empty());
    app.answer(&during, "asked before it settled");
    app.sees(["two", "ready", "fine", "current"]);
    let after = app.wait(0.);
    assert_eq!(after.len(), 1);
    app.answer(&after[0], "mine");
    app.sees(["mine", "ready", "fine", "current"]);
    app.asks_after(250.);
}

#[test]
fn a_write_asks_at_once_when_no_ask_is_out() {
    let mut app = App::shown(ROOM);
    app.wait(990.);
    app.press("save");
    let write = app.engine.take_work().remove(0);
    assert!(app.wait(900.).is_empty(), "an ask would delay the next one");
    app.answer(&write, "mine");
    let after = app.wait(0.).remove(0);
    app.answer(&after, "mine");
    app.sees(["mine", "ready", "fine", "current"]);
}

/// `measure` has no declaration, so the host answers it, as it does a local module.
fn beside_a_call(refreshes: &str) -> String {
    ROOM.replace(
        "  action save():",
        &format!(
            "  mutation level as shape number{refreshes}\n  action measure_():\n    send level = measure()\n  action save():"
        ),
    )
    .replace(
        "      button \"move\"",
        "      button \"measure\" press=measure_ testId=\"measure\"\n      button \"move\"",
    )
}

impl App {
    /// Call the host and answer it.
    fn measure(&mut self) {
        self.press("measure");
        let call = self.engine.take_calls().remove(0);
        let level = Reply::Called(Ok(exact_plan::Value::Number(1.).to_bytes()));
        let verdict = self.engine.deliver(&call.capability, level);
        assert_eq!(verdict, Verdict::Accepted);
    }
}

#[test]
fn a_call_to_the_host_asks_no_read_again() {
    let mut app = App::shown(&beside_a_call(""));
    // The host is called every 120 ms, and the server needs 480 ms.
    for _ in 0..5 {
        let mut out = None;
        for _ in 0..9 {
            app.measure();
            out = out.or(app.wait(120.).pop());
        }
        let out = out.expect("an ask within 1080 ms");
        for _ in 0..4 {
            app.measure();
            assert!(app.wait(120.).is_empty(), "one ask is out at a time");
        }
        app.answer(&out, "one");
    }
    assert!(app.engine.cancelled_work().is_empty(), "no answer is lost");
}

#[test]
fn a_call_to_the_host_refreshes_the_read_it_names() {
    let mut app = App::shown(&beside_a_call(" refreshes feed"));
    app.measure();
    let again = app.engine.take_work().remove(0);
    app.sees(["one", "pending", "fine", "current"]);
    app.answer(&again, "two");
    app.sees(["two", "ready", "fine", "current"]);
}

#[test]
fn a_write_leaves_the_backoff_alone() {
    let mut app = App::shown(ROOM);
    app.lose_the_connection();
    for _ in 0..10 {
        app.press("save");
        let write = app.engine.take_work().remove(0);
        app.answer(&write, "mine");
        assert!(app.wait(1000.).is_empty(), "the server refuses the read");
    }
    let ask = app.asks_after(6000.);
    // A failure counts whenever it was asked for, and an old refusal does not.
    app.press("save");
    let write = app.engine.take_work().remove(0);
    app.answer(&write, "mine");
    app.refuse(&ask, 503);
    let ask = app.asks_after(30_000.);
    app.press("save");
    let write = app.engine.take_work().remove(0);
    app.answer(&write, "mine");
    app.refuse(&ask, 403);
    let ask = app.wait(0.).remove(0);
    app.answer(&ask, "mine");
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

/// A live read of the server `state server` and a press for a read of each other kind.
const SERVERS: &str = r#"source watch(server: string) -> string:
  url "{server}/watch"
  live
source once(server: string) -> string:
  url "{server}/once"
source fixed() -> string:
  url "https://one.example/fixed"
component App:
  state server = "https://one.example/a"
  state asks = ""
  resource feed = watch(server) else empty()
  resource same = once("https://One.example:443/b") when asks == "same" else empty()
  resource other = once("https://two.example/a") when asks == "other" else empty()
  resource written = fixed() when asks == "fixed" else empty()
  action ask(which: string):
    asks = which
  action clear:
    server = ""
  action again:
    server = "https://One.example:443/b"
  action move:
    server = "https://two.example"
  view:
    column:
      text `${feed}${same}${other}${written}`
      button "same" press=ask("same") testId="same"
      button "other" press=ask("other") testId="other"
      button "fixed" press=ask("fixed") testId="fixed"
      button "clear" press=clear testId="clear"
      button "again" press=again testId="again"
      button "move" press=move testId="move"
"#;

#[test]
fn a_server_that_an_argument_names_has_waits_and_holds_of_its_own() {
    for (id, address, wakes) in [
        ("same", "https://One.example:443", true),
        ("same", "https://one.example:0443", true),
        ("same", "https://one.example:8443", false),
        ("fixed", "https://one.example", true),
        ("other", "https://two.example", false),
    ] {
        let source = SERVERS.replace("https://One.example:443", address);
        let (mut app, first) = App::open(&source);
        answer_over(&mut app, &first, None);
        for wait in [1000., 1000., 2000., 4000., 8000.] {
            let ask = app.asks_after(wait);
            app.deliver(&ask, offline());
        }
        app.press(id);
        let read = app.engine.take_work().remove(0);
        answer_over(&mut app, &read, None);
        assert_eq!(app.wait(0.).len(), usize::from(wakes), "{id}");
    }
}

#[test]
fn a_hold_refusal_follows_the_origin_across_spellings() {
    let (mut app, first) = App::open(SERVERS);
    answer_over(&mut app, &first, None);
    let held = app.asks_after(1000.);
    assert_eq!(hold(&held).len(), 2);
    app.refuse(&held, 400);
    let plain = app.wait(0.).remove(0);
    answer_over(&mut app, &plain, None);
    assert!(hold(&app.asks_after(1000.)).is_empty());
    app.press("clear");
    assert!(app.engine.take_work().is_empty());
    app.press("again");
    let again = app.engine.take_work().remove(0);
    answer_over(&mut app, &again, None);
    assert!(hold(&app.asks_after(1000.)).is_empty());
    app.press("move");
    let moved = app.engine.take_work().remove(0);
    assert_eq!(moved.url, "https://two.example/watch");
    answer_over(&mut app, &moved, None);
    assert_eq!(hold(&app.asks_after(1000.)).len(), 2);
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
    assert_eq!(next.len(), 1, "the read waits for the second write");
    assert_eq!(next[0].url, "https://rooms.example/rename");
    app.answer(&next[0], "mine");
    assert_eq!(app.wait(0.)[0].url, "https://rooms.example/a");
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
    let plan = contract::compile(PAIR).unwrap();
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
    assert!(app.engine.take_work().is_empty());
    app.press("near");
    let work = app.engine.take_work();
    assert_eq!(work.len(), 1);
    assert!(work[0].url.ends_with("/near"));
    assert!(app.wait(60_000.).is_empty());
    app.engine.set_window_visibility(true, false).unwrap();
    let back = app.wait(0.);
    assert_eq!(back.len(), 1);
    app.answer(&back[0], "one");
    app.asks_after(1000.);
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

const HELD: [(&str, &str); 2] = [("If-None-Match", "\"1\""), ("Prefer", "wait=7")];

impl App {
    /// Open with an answer that has a tag, and take the ask that the server may hold.
    fn holding(source: &str) -> (Self, Asked) {
        let (mut app, first) = Self::open(source);
        app.tagged(&first, "one", "\"1\"");
        let held = app.asks_after(1000.);
        (app, held)
    }

    fn tagged(&mut self, work: &Asked, title: &str, tag: &str) {
        let reply = Reply::Response {
            status: 200,
            headers: vec![("etag".into(), tag.into())],
            body: format!(r#"{{"title":"{title}"}}"#).into(),
        };
        assert_eq!(self.deliver(work, reply), Verdict::Accepted);
    }
}

/// The headers that let the server hold `work`.
fn hold(work: &Asked) -> Vec<(&str, &str)> {
    let headers = work.headers.iter().map(|(k, v)| (k.as_str(), v.as_str()));
    let ours = |(name, _): &(&str, &str)| ["If-None-Match", "Prefer"].contains(name);
    headers.filter(ours).collect()
}

#[test]
fn a_server_may_hold_the_ask_that_follows_a_tagged_answer() {
    let (mut app, held) = App::holding(ROOM);
    assert_eq!(hold(&held), HELD);
    app.sees(["one", "ready", "fine", "current"]);
    assert!(app.wait(7000.).is_empty());
    assert!(!app.draw(), "waiting draws nothing");
    // RFC 9110 13.1.2 gives a POST 412 where a GET gets 304.
    app.refuse(&held, 412);
    assert!(!app.draw(), "the same answer draws nothing");
    let held = app.wait(0.).remove(0);
    assert_eq!(hold(&held), HELD);
    assert!(app.wait(3000.).is_empty());
    app.tagged(&held, "two", "\"2\"");
    app.sees(["two", "ready", "fine", "current"]);
    let next = app.wait(0.);
    assert_eq!(hold(&next[0])[0], ("If-None-Match", "\"2\""));
}

#[test]
fn an_answer_with_the_tag_asked_with_changes_nothing() {
    let (mut app, mut held) = App::holding(ROOM);
    app.sees(["one", "ready", "fine", "current"]);
    for tag in ["\"1\"", "W/\"1\""] {
        assert!(app.wait(7000.).is_empty());
        let reply = Reply::Response {
            status: 200,
            headers: vec![("etag".into(), tag.into())],
            body: br#"{"kind":"Unchanged"}"#.to_vec(),
        };
        assert_eq!(app.deliver(&held, reply), Verdict::Accepted);
        assert!(!app.draw(), "the body is not read");
        held = app.wait(0.).remove(0);
        assert_eq!(hold(&held), HELD);
    }
    // The bytes kept are still those of the first answer.
    app.wait(100.);
    app.tagged(&held, "one", "\"2\"");
    assert!(!app.draw());
    app.asks_after(1000.);
}

#[test]
fn a_polled_answer_with_the_tag_on_screen_changes_nothing() {
    let source = ROOM.replacen("  live\n", "  timeout 9000\n  live\n", 1);
    let (mut app, ask) = App::holding(&source);
    app.sees(["one", "ready", "fine", "current"]);
    app.tagged(&ask, "a new cursor", "\"1\"");
    assert!(!app.draw());
    app.asks_after(1000.);
}

#[test]
fn a_server_that_holds_nothing_is_polled_as_before() {
    let (mut app, mut ask) = App::holding(ROOM);
    for status in [304, 412] {
        app.wait(100.);
        app.refuse(&ask, status);
        ask = app.asks_after(1000.);
    }
    app.wait(100.);
    app.tagged(&ask, "two", "\"2\"");
    ask = app.asks_after(250.);
    app.wait(100.);
    // The bytes on screen under a new tag.
    app.tagged(&ask, "two", "\"3\"");
    ask = app.asks_after(1000.);
    assert_eq!(hold(&ask)[0], ("If-None-Match", "\"3\""));
    app.deliver(&ask, offline());
    ask = app.asks_after(1000.);
    assert!(
        hold(&ask).is_empty(),
        "a failure is followed by a plain ask"
    );
    app.answer(&ask, "two");
    ask = app.asks_after(1000.);
    assert!(hold(&ask).is_empty(), "the answer had no tag");
    // It asked for no condition, so 304 is a refusal like any other.
    app.refuse(&ask, 304);
    app.sees(["two", "ready", "failed", "current"]);
}

#[test]
fn a_write_that_settles_ends_a_hold_within_a_second() {
    for (out, more) in [(3000., 0.), (400., 600.)] {
        let (mut app, held) = App::holding(ROOM);
        app.press("save");
        let write = app.engine.take_work().remove(0);
        assert!(app.wait(out).is_empty());
        app.answer(&write, "mine");
        if more > 0. {
            assert!(app.wait(more - 1.).is_empty());
        }
        let fresh = app.wait(more.min(1.));
        assert_eq!(fresh.len(), 1, "out for {out} ms");
        assert_eq!(app.engine.cancelled_work(), [held.capability.ticket()]);
        app.tagged(&fresh[0], "mine", "\"2\"");
        app.sees(["mine", "ready", "fine", "current"]);
    }
}

#[test]
fn an_answer_that_a_write_brings_about_shows_before_the_write_settles() {
    let (mut app, held) = App::holding(ROOM);
    app.press("save");
    let write = app.engine.take_work().remove(0);
    app.wait(300.);
    app.tagged(&held, "mine", "\"2\"");
    app.sees(["mine", "ready", "fine", "current"]);
    let next = app.wait(0.).remove(0);
    app.answer(&write, "mine");
    // The server answers at once what it was asked before the write settled.
    app.tagged(&next, "later", "\"3\"");
    app.sees(["mine", "ready", "fine", "current"]);
    assert_eq!(app.wait(0.).len(), 1);
}

#[test]
fn a_page_out_of_sight_holds_nothing() {
    let (mut app, held) = App::holding(ROOM);
    assert_eq!(app.engine.set_window_visibility(false, true), Ok(true));
    assert_eq!(app.engine.cancelled_work(), [held.capability.ticket()]);
    assert!(app.wait(60_000.).is_empty());
    app.engine.set_window_visibility(true, false).unwrap();
    assert_eq!(hold(&app.wait(0.)[0]), HELD);
}

/// An app with one live read for each `(host, name)`, and their first asks.
fn reading(reads: &[(&str, String)]) -> (App, Vec<Asked>) {
    let mut source = String::new();
    for (host, name) in reads {
        source += &format!(
            "source {name}() -> string:\n  url \"https://{host}.example/{name}\"\n  live\n"
        );
    }
    source += "component App:\n";
    for (_, name) in reads {
        source += &format!("  resource {name}_ = {name}() else empty()\n");
    }
    source += "  view:\n    column:\n";
    for (_, name) in reads {
        source += &format!("      text {name}_\n");
    }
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
    app.draw();
    let asks = app.engine.take_work();
    assert_eq!(asks.len(), reads.len());
    (app, asks)
}

/// The same answer to `work`, over `protocol` if the host names one.
fn answer_over(app: &mut App, work: &Asked, protocol: Option<&str>) {
    let mut headers = vec![("ETag".into(), "\"1\"".into())];
    headers.extend(protocol.map(|name| (":protocol".into(), name.into())));
    let reply = Reply::Response {
        status: 200,
        headers,
        body: b"\"x\"".to_vec(),
    };
    assert_eq!(app.deliver(work, reply), Verdict::Accepted);
}

#[test]
fn a_server_holds_two_reads_and_is_polled_for_the_others() {
    let hosts = [("rooms", "a"), ("rooms", "b"), ("rooms", "c"), ("far", "d")];
    let (mut app, mut asks) = reading(&hosts.map(|(host, name)| (host, name.into())));
    for work in &asks {
        answer_over(&mut app, work, None);
    }
    asks = app.wait(1000.);
    let held: Vec<_> = asks.iter().map(|ask| hold(ask).len()).collect();
    assert_eq!(
        held,
        [2, 2, 0, 2],
        "one host's reads do not count for another"
    );
    answer_over(&mut app, &asks[2], None);
    assert!(hold(&app.asks_after(1000.)).is_empty());
}

#[test]
fn a_server_that_shares_a_connection_holds_up_to_fifty_reads() {
    let reads: Vec<_> = (0..52).map(|i| ("rooms", format!("r{i}"))).collect();
    for (protocol, most) in [("http/1.1", 2), ("h2", 50), ("h3", 50)] {
        let (mut app, asks) = reading(&reads);
        for work in &asks {
            answer_over(&mut app, work, Some(protocol));
        }
        let asks = app.wait(1000.);
        let held = asks.iter().filter(|ask| !hold(ask).is_empty()).count();
        assert_eq!((asks.len(), held), (52, most), "{protocol}");
    }
}

#[test]
fn each_reply_says_how_many_reads_its_server_holds() {
    let reads: Vec<_> = (0..5).map(|i| ("rooms", format!("r{i}"))).collect();
    let (mut app, mut asks) = reading(&reads);
    for work in &asks {
        answer_over(&mut app, work, Some("h2"));
    }
    asks = app.wait(1000.);
    // The network changes, and later changes back.
    for (protocol, held) in [
        ("h2", [true; 5]),
        ("http/1.1", [false, false, false, true, true]),
        ("h2", [true; 5]),
    ] {
        app.wait(7000.);
        let next = asks.iter().map(|work| {
            answer_over(&mut app, work, Some(protocol));
            let mut next = app.wait(0.);
            next.extend(app.wait(if next.is_empty() { 1000. } else { 0. }));
            assert_eq!(next.len(), 1);
            next.remove(0)
        });
        asks = next.collect();
        assert_eq!(
            asks.iter()
                .map(|ask| !hold(ask).is_empty())
                .collect::<Vec<_>>(),
            held,
            "{protocol}"
        );
    }
}

#[test]
fn a_source_that_allows_less_than_the_wait_is_not_held() {
    for (limit, headers) in [("9000", 0), ("20000", 2)] {
        let source = ROOM.replacen("  live\n", &format!("  timeout {limit}\n  live\n"), 1);
        let (_, ask) = App::holding(&source);
        assert_eq!(hold(&ask).len(), headers, "timeout {limit}");
    }
}

#[test]
fn a_server_that_refuses_a_held_ask_is_polled_from_then_on() {
    for held_again in [false, true] {
        let (mut app, mut ask) = App::holding(ROOM);
        if held_again {
            app.refuse(&ask, 304);
            ask = app.asks_after(1000.);
        }
        app.refuse(&ask, 400);
        app.sees(["one", "ready", "fine", "current"]);
        ask = app.wait(0.).remove(0);
        assert!(
            hold(&ask).is_empty(),
            "the same question without the headers"
        );
        app.tagged(&ask, "one", "\"1\"");
        ask = app.asks_after(1000.);
        assert_eq!(!hold(&ask).is_empty(), held_again);
    }
    // A plain ask that is refused too says that the refusal is about the question.
    let (mut app, ask) = App::holding(ROOM);
    app.refuse(&ask, 403);
    let ask = app.wait(0.).remove(0);
    app.refuse(&ask, 403);
    app.sees(["one", "ready", "failed", "current"]);
    assert!(app.wait(60_000.).is_empty());
}

#[test]
fn a_lost_connection_does_not_end_the_holds() {
    let (mut app, ask) = App::holding(ROOM);
    app.deliver(&ask, offline());
    let ask = app.asks_after(1000.);
    app.deliver(&ask, offline());
    let ask = app.asks_after(2000.);
    app.tagged(&ask, "one", "\"1\"");
    assert_eq!(hold(&app.asks_after(1000.)), HELD);
}

fn kept_room() -> String {
    ROOM.replacen("  live\n", "  live\n  readonly\n", 1)
        .replace("state room = \"a\"", "state room = \"a\" persist")
        .replace("state token = \"t1\"", "state token = \"t1\" persist")
        .replace("state here = true", "state here = true persist")
        .replace("empty(title=\"loading\")", "empty(title=\"loading\") keep")
}

#[test]
fn a_held_answer_says_whether_the_stored_one_may_stay() {
    for (cache, tag, body, image) in [
        ("no-cache", "\"1\"", r#"{"kind":"Unchanged"}"#, None),
        // The rows are on screen already, and may not be stored any more.
        ("no-store", "\"2\"", r#"{"title":"one"}"#, Some(vec![])),
    ] {
        let (mut app, held) = App::holding(&kept_room());
        assert!(!app.engine.take_kept().unwrap().is_empty());
        let reply = Reply::Response {
            status: 200,
            headers: vec![
                ("ETag".into(), tag.into()),
                ("Cache-Control".into(), cache.into()),
            ],
            body: body.into(),
        };
        app.deliver(&held, reply);
        assert_eq!(app.engine.take_kept(), image, "{cache}");
    }
}

/// The answer to a held ask can also say with its status that the rows are the same.
#[test]
fn a_held_status_without_a_body_can_delete_the_stored_answer() {
    for status in [304, 412] {
        for (cache, image) in [("no-cache", None), ("no-store", Some(vec![]))] {
            let (mut app, held) = App::holding(&kept_room());
            app.engine.take_kept().unwrap();
            let reply = Reply::Response {
                status,
                headers: vec![("Cache-Control".into(), cache.into())],
                body: vec![],
            };
            app.deliver(&held, reply);
            assert_eq!(app.engine.take_kept(), image, "{status} {cache}");
        }
    }
}

/// A server can refuse a held ask, and the plain one that follows may never reach it.
#[test]
fn a_refused_hold_deletes_the_stored_answer() {
    let source = kept_room();
    for status in [401, 403] {
        let (mut app, held) = App::holding(&source);
        assert_eq!(hold(&held), HELD);
        assert!(!app.engine.take_kept().unwrap().is_empty());
        app.refuse(&held, status);
        assert_eq!(app.engine.take_kept(), Some(vec![]), "{status}");
    }
}
