//! `timeout` on a source (LLP 1162.002). `web/tests/timeouts-browser.test.mjs` runs the same
//! cases on the published app.
use super::*;
use crate::failure_tests::test_host;
use std::{cell::Cell, rc::Rc};

const APP: &str = include_str!("../tests/timeouts/app.contract");
/// The app of the cases about `with`, whose resource belongs to a visit of a page.
const ROUTED: &str = include_str!("../tests/timeouts/routed.contract");
const CASES: &str = include_str!("../tests/timeouts/cases.json");

struct App {
    engine: CoreEngine,
    scene: exact_scene::Snapshot,
    clock: Rc<Cell<f64>>,
    asked: Vec<Work<Capability>>,
}

impl App {
    fn open(source: &str) -> Self {
        let plan = contract::compile(source).unwrap();
        let viewport = Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        };
        let mut app = Self {
            engine: CoreEngine::new(&plan, 1, test_host(viewport)).unwrap(),
            scene: Default::default(),
            clock: Default::default(),
            asked: Vec::new(),
        };
        app.engine.open("/").unwrap();
        let clock = app.clock.clone();
        app.engine.live_clock(Box::new(move || clock.get()));
        app.turn();
        app
    }

    /// Send what left and draw what changed, if anything did.
    fn turn(&mut self) -> bool {
        let mut drew = false;
        while let Some(revision) = self.engine.take_revision().unwrap() {
            drew = true;
            self.scene.apply(&revision).unwrap();
            let header = &revision.header;
            self.engine.acknowledge(Acknowledgement::new(
                header.session,
                header.revision,
                header.generation,
            ));
        }
        self.asked.extend(self.engine.take_work());
        drew
    }

    /// Run the host's wake, if it is due.
    fn fire(&mut self) -> bool {
        let now = self.clock.get();
        let Some(arm) = (self.engine.armed_deadline()).filter(|arm| arm.time.at_ms <= now) else {
            return false;
        };
        self.engine.post_deadline(arm, now);
        assert_eq!(self.engine.run(), Verdict::Accepted);
        self.turn();
        true
    }

    fn wait(&mut self, ms: f64) {
        let end = self.clock.get() + ms;
        while let Some(due) = self.engine.issued_deadline().filter(|d| d.at_ms <= end) {
            self.clock.set(due.at_ms.max(self.clock.get()));
            assert!(self.fire());
        }
        self.clock.set(end);
    }

    /// Every timer meets the clock where it stands after the stop.
    fn wake(&mut self, ms: f64) {
        self.clock.set(self.clock.get() + ms);
        while self.fire() {}
    }

    fn node(&mut self, id: &str) -> exact_engine_api::Node {
        let found = self.engine.sync(Question::Find { test_id: id.into() });
        let Ok(Answered::Node(Some(node))) = found else {
            panic!("no `{id}`: {found:?}");
        };
        node
    }

    fn press(&mut self, id: &str) {
        let node = self.node(id);
        self.engine.post(Event::Press { node });
        assert_eq!(self.engine.run(), Verdict::Accepted);
        self.turn();
    }

    fn reply(&mut self, index: usize, body: &serde_json::Value) -> (Verdict, bool) {
        let reply = Reply::Response {
            status: 200,
            headers: Vec::new(),
            body: body.to_string().into_bytes(),
        };
        self.deliver(index, reply)
    }

    fn deliver(&mut self, index: usize, reply: Reply) -> (Verdict, bool) {
        let verdict = self.engine.deliver(&self.asked[index].capability, reply);
        (verdict, self.turn())
    }

    fn text(&mut self, id: &str) -> String {
        let node = self.node(id);
        let texts = &self.scene.tables().sides.texts;
        let found = texts.values().find(|(text, _)| text.node == node);
        found.map(|(_, text)| text.to_string()).unwrap_or_default()
    }
}

#[test]
fn the_engine_keeps_every_shared_case() {
    run_cases(APP, "");
}

#[test]
fn a_page_of_a_route_keeps_the_cases_about_with() {
    let plan = contract::compile(ROUTED).unwrap();
    assert!(!plan.resources[0].each.is_empty());
    run_cases(ROUTED, "`with`");
}

#[test]
#[should_panic(expected = "a late reply never reaches a newer send, step 9")]
fn seeded_limit_one_millisecond_longer_fails_the_cases() {
    run_cases(&APP.replace("timeout 20000", "timeout 20001"), "");
}

/// Run the cases whose name has `part`.
fn run_cases(source: &str, part: &str) {
    let file: serde_json::Value = serde_json::from_str(CASES).unwrap();
    let cases = file["cases"].as_object().unwrap().iter();
    for (name, steps) in cases.filter(|(name, _)| name.contains(part)) {
        let mut app = App::open(source);
        let mut heard = 0;
        for (at, step) in steps.as_array().unwrap().iter().enumerate() {
            let place = format!("{name}, step {at}: {step}");
            let ms = || step[1].as_f64().unwrap();
            let index = || step[1].as_u64().unwrap() as usize;
            match step[0].as_str().unwrap() {
                "press" => app.press(step[1].as_str().unwrap()),
                "wait" => app.wait(ms()),
                "wake" => app.wake(ms()),
                "asks" => {
                    let urls: Vec<_> = (app.asked[heard..].iter())
                        .map(|work| work.url.replace("https://items.example", ""))
                        .collect();
                    let expected: Vec<_> = (step.as_array().unwrap()[1..].iter())
                        .map(|url| url.as_str().unwrap())
                        .collect();
                    assert_eq!(urls, expected, "{place}");
                    heard = app.asked.len();
                }
                "answer" => {
                    let (verdict, _) = app.reply(index(), &step[2]);
                    assert_eq!(verdict, Verdict::Accepted, "{place}");
                }
                "offline" => {
                    let lost = Reply::Failed {
                        kind: FailureKind::Network,
                        message: "no connection".into(),
                    };
                    assert_eq!(app.deliver(index(), lost).0, Verdict::Accepted, "{place}");
                }
                "late" => {
                    let (verdict, drew) = app.reply(index(), &step[2]);
                    assert_ne!(verdict, Verdict::Accepted, "{place}");
                    assert!(!drew, "{place}");
                }
                "sees" => {
                    for (id, text) in step[1].as_object().unwrap() {
                        let seen = app.text(id);
                        assert_eq!(seen, text.as_str().unwrap(), "{place}: {id}");
                    }
                }
                other => panic!("no step `{other}`"),
            }
        }
    }
}

/// The host stops the transfer of a request that ended.
#[test]
fn a_request_at_its_limit_is_the_hosts_to_cancel() {
    let mut app = App::open(APP);
    app.press("read");
    app.wait(19_999.);
    assert!(app.engine.cancelled_work().is_empty());
    app.wait(1.);
    assert_eq!(
        app.engine.cancelled_work(),
        [app.asked[0].capability.ticket()]
    );
}

/// After a stop the reply can reach the engine before the wake does.
#[test]
fn a_reply_read_before_the_wake_stands() {
    let mut app = App::open(APP);
    app.press("read");
    app.clock.set(60_000.);
    let body = serde_json::json!({"title": "one"});
    assert_eq!(app.reply(0, &body).0, Verdict::Accepted);
    app.wait(60_000.);
    assert_eq!(app.text("item"), "one");
    assert_eq!(app.text("item-state"), "still");
}

/// The app has no timer and reads no clock, so the limit itself must supply the deadline.
#[test]
fn a_limit_alone_gives_the_host_a_deadline() {
    let source = "source get() -> string:\n  url \"https://items.example/read\"\n  timeout 500\ncomponent App:\n  resource item = get()\n  view:\n    text item\n";
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    for (source, expected) in [
        (source.to_owned(), Some(500.)),
        (source.replace("  timeout 500\n", ""), None),
    ] {
        let plan = contract::compile(&source).unwrap();
        let mut engine: CoreEngine = CoreEngine::new(&plan, 1, test_host(viewport)).unwrap();
        engine.open("/").unwrap();
        assert_eq!(engine.issued_deadline().map(|due| due.at_ms), expected);
    }
}
