//! Each reader of an actor owns the module streams that it opens, in whichever turn it asks.
use super::*;
use crate::app_modules::Notice;
use exact_engine_api::{Answered, Question, Verdict};
use std::time::{Duration, Instant};

/// Two readers, a call that ends at once, and the operation `wait` and the stream `frames`.
struct Readers {
    session: Session,
    worker: Worker,
    wakes: mpsc::Receiver<bool>,
}

const READS: &str = r#"
const host = __exact_turn_host, asked = new Map(), turns = new Map();
const wait = id => new Promise((ok, no) => asked.set(id, [ok, no]));
const run = id => turns.get(id)();
const sleep = () => new Promise(ok => turns.set(host("@actor.set", 1, false, run), ok));
export function __exactLocalPump() {
  const reply = host("poll", "");
  if (!reply) return false;
  const at = reply.indexOf(":"), [ok, no] = asked.get(reply.slice(0, at));
  const text = reply.slice(at + 2);
  reply[at + 1] === "+" ? ok(JSON.parse(text)) : no(Error(text));
  return true;
}
async function* frames() {
  const stream = host("@stream local/link#frames", "{}");
  try {
    for (let reply = await wait(stream); reply.length; reply = await wait(host("@next", stream)))
      yield reply[0];
  } finally { host("@close", stream); }
}
export function poke() { return 1; }
"#;

impl Readers {
    fn open(reader: &str) -> Self {
        Self::sharing(reader, "notes\npoke")
    }

    fn sharing(reader: &str, sources: &'static str) -> Self {
        let page = r#"
routes nav:
  home "/"
component App:
  state shown = true
  state kept = true
  resource first = notes("first") when shown as shape number else empty()
  resource second = notes("second") when kept as shape number else empty()
  mutation poked as shape number
  action hide:
    shown = false
  action stop:
    kept = false
  action touch:
    send poked = poke()
  view:
    column:
      text `${first} ${second} ${poked ?? 0} ${failed(first) || failed(second)}` testId="reading"
      button "Hide" press=hide testId="hide"
      button "Stop" press=stop testId="stop"
      button "Poke" press=touch testId="poke"
"#;
        let mut plan = PlanBuilder::from_plan(exact_plan::Plan::decode(&probed(page)).unwrap());
        let number = plan.primitive(TypeKind::Number);
        let frames = plan.source("frames", &[], number);
        let link = ("link", "local/link");
        plan.module(frames, link, "frames", false, true, "", "", "");
        let plan = plan.finish().unwrap().encode();
        let code = compile_module("app.ts", &format!("{READS}{reader}")).unwrap();
        let engine =
            crate::core_engine(&plan, 1, Box::new(Fixed), crate::DEFAULT_VIEWPORT).unwrap();
        let mut session = Session::prepared::<true>(engine).unwrap();
        let (wake, wakes) = signal();
        let mut worker = Worker::start(
            BootBytes::from(plan.as_slice()),
            code.bytes,
            String::new(),
            wake,
            actor::Sources::new(sources),
        )
        .unwrap();
        session.modules.get_or_insert_default();
        worker.pump(&mut session, false).unwrap();
        Self {
            session,
            worker,
            wakes,
        }
    }

    fn collect(&mut self) -> Vec<Notice> {
        let engine = &mut self.session.engine.as_mut().unwrap().engine;
        let pending = self.session.modules.as_mut().unwrap();
        let notices = pending.collect(engine, false);
        self.worker.pump(&mut self.session, false).unwrap();
        notices
    }

    /// Run the worker until `done` has seen enough of what the provider hears.
    fn until(&mut self, mut done: impl FnMut(&mut Self, &[Notice]) -> bool) -> Vec<Notice> {
        let mut seen = Vec::new();
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            seen.extend(self.collect());
            if done(self, &seen) {
                return seen;
            }
            // A reader that asks again and again wakes the host each time.
            let left = end.saturating_duration_since(Instant::now());
            let woken = self.wakes.recv_timeout(left);
            assert_eq!(woken, Ok(false), "page {}", self.reading());
            self.worker.pump(&mut self.session, false).unwrap();
        }
    }

    /// The tickets of the readers of the next `n` subscriptions, and the subscriptions.
    fn started(&mut self, n: usize) -> Vec<(u64, u64)> {
        starts(&self.until(|_, seen| starts(seen).len() == n))
    }

    fn publish(&mut self, id: u64, n: i32) -> Verdict {
        let engine = &mut self.session.engine.as_mut().unwrap().engine;
        let pending = self.session.modules.as_mut().unwrap();
        pending.publish(engine, id, n.to_string().as_bytes())
    }

    fn reply(&mut self, id: u64, result: Result<&str, CallFailure>) {
        let engine = &mut self.session.engine.as_mut().unwrap().engine;
        let pending = self.session.modules.as_mut().unwrap();
        pending.complete(engine, id, result);
    }

    fn press(&mut self, button: &str) {
        press_read(&mut self.session, button);
        self.worker.pump(&mut self.session, false).unwrap();
    }

    fn reading(&mut self) -> String {
        let node = read_node(&mut self.session, "reading");
        match self.session.engine().unwrap().sync(Question::Text { node }) {
            Ok(Answered::Texts(text)) => text.join(""),
            _ => panic!("no text"),
        }
    }

    fn shows(&mut self, text: &str) {
        self.until(|readers, _| readers.reading() == text);
    }

    fn pulled(&mut self, id: u64) {
        self.until(|_, seen| {
            seen.iter()
                .any(|n| matches!(n, Notice::Pull(p) if *p == id))
        });
    }
}

/// The ticket of the reader of each subscription, and its number.
fn starts(seen: &[Notice]) -> Vec<(u64, u64)> {
    let starts = seen.iter().filter_map(|notice| match notice {
        Notice::Start {
            id,
            stamp,
            stream: true,
            ..
        } => Some((stamp.ticket, *id)),
        _ => None,
    });
    starts.collect()
}

fn cancelled(seen: &[Notice]) -> Vec<u64> {
    let ids = seen.iter().filter_map(|notice| match notice {
        Notice::Cancel(id) => Some(*id),
        _ => None,
    });
    ids.collect()
}

#[test]
fn one_actor_reader_unsubscribes_while_another_reads_on() {
    let mut readers = Readers::open("export function notes() { return frames(); }");
    let started = readers.started(2);
    let (first, second) = (started[0].1, started[1].1);
    assert_ne!(started[0].0, started[1].0);
    for id in [first, second] {
        assert_eq!(readers.publish(id, 1), Verdict::Accepted);
        readers.pulled(id);
    }
    readers.shows("1 1 0 false");
    readers.press("hide");
    let seen = readers.until(|_, seen| !cancelled(seen).is_empty());
    assert_eq!(cancelled(&seen), [first]);
    assert_eq!(readers.publish(first, 2), Verdict::Dropped);
    assert_eq!(readers.publish(second, 2), Verdict::Accepted);
    readers.shows("0 2 0 false");
}

#[test]
fn a_function_that_returns_ends_its_stream_at_once() {
    let reader =
        "export async function* notes() { for await (const n of frames()) { yield n; return; } }";
    for sources in ["poke", "notes\npoke"] {
        let mut readers = Readers::sharing(reader, sources);
        let started = readers.started(2);
        assert_eq!(readers.publish(started[0].1, 1), Verdict::Accepted);
        let seen = readers.until(|_, seen| !cancelled(seen).is_empty());
        assert_eq!(cancelled(&seen), [started[0].1], "{sources}");
        assert_eq!(readers.publish(started[1].1, 2), Verdict::Accepted);
    }
}

#[test]
fn an_actor_reader_pulls_in_the_turn_of_a_timer() {
    // The call that ran last has ended when the timer lets the reader go on.
    let mut readers = Readers::open(
        "export async function* notes() { for await (const n of frames()) { yield n; await sleep(); } }",
    );
    let started = readers.started(2);
    readers.press("poke");
    readers.shows("0 0 1 false");
    for n in 1..=3 {
        for &(_, id) in &started {
            assert_eq!(readers.publish(id, n), Verdict::Accepted);
            readers.pulled(id);
        }
        readers.shows(&format!("{n} {n} 1 false"));
    }
}

#[test]
fn an_actor_reader_subscribes_again_in_the_turn_of_a_timer() {
    let mut readers = Readers::open(
        r#"export async function* notes(name) {
  if (name === "second") return yield* frames();
  for (;;) try { yield* frames(); } catch { await sleep(); }
}"#,
    );
    let started = readers.started(2);
    readers.press("poke");
    readers.shows("0 0 1 false");
    let lost = CallFailure::new(CallFailureKind::Unavailable, "lost");
    readers.reply(started[0].1, Err(lost));
    let again = readers.started(1);
    assert_eq!(again[0].0, started[0].0, "the same reader subscribes again");
    assert_eq!(readers.publish(again[0].1, 7), Verdict::Accepted);
    readers.pulled(again[0].1);
    readers.shows("7 0 1 false");
    readers.press("hide");
    // Either call can own it, so the generator ends it at the next value.
    assert_eq!(readers.publish(again[0].1, 8), Verdict::Accepted);
    let seen = readers.until(|_, seen| !cancelled(seen).is_empty());
    assert_eq!(cancelled(&seen), [again[0].1]);
}

#[test]
fn readers_that_shared_a_promise_do_not_end_each_others_streams() {
    // One reply opens both streams, so either call can own either of them.
    let mut readers = Readers::open(
        r#"let ready;
export async function* notes() {
  ready ??= wait(host("local/probe#wait", "{}"));
  await ready;
  yield* frames();
}"#,
    );
    let mut asked = None;
    readers.until(|_, seen| {
        asked = seen.iter().find_map(|notice| match notice {
            Notice::Start { id, .. } => Some(*id),
            _ => None,
        });
        asked.is_some()
    });
    // Both calls wait for the reply.
    readers.press("poke");
    readers.shows("0 0 1 false");
    readers.reply(asked.unwrap(), Ok("1"));
    let started = readers.started(2);
    readers.press("hide");
    for &(_, id) in &started {
        assert_eq!(readers.publish(id, 5), Verdict::Accepted, "neither was cut");
    }
    let seen = readers
        .until(|readers, seen| !cancelled(seen).is_empty() && readers.reading() == "0 5 1 false");
    assert_eq!(cancelled(&seen).len(), 1, "the closed reader left");
}

#[test]
fn a_reader_of_one_stream_opens_another_in_the_turn_of_a_timer() {
    // The other call waits for its own stream, or for an operation.
    for other in [
        "yield* frames()",
        r#"await wait(host("local/probe#wait", "{}"))"#,
    ] {
        let mut readers = Readers::open(&format!(
            r#"export async function* notes(name) {{
  if (name === "first") return {other};
  const own = frames().next(), timed = sleep().then(() => frames().next());
  yield (await timed).value;
  yield (await own).value;
}}"#
        ));
        let mut seen = Vec::new();
        readers.until(|_, all| {
            seen = starts(all);
            seen.len() == 2 + usize::from(other.contains("frames"))
        });
        let (own, timed) = (seen[seen.len() - 2].1, seen[seen.len() - 1].1);
        readers.press("hide");
        assert_eq!(readers.publish(timed, 5), Verdict::Accepted, "{other}");
        readers.shows("0 5 0 false");
        assert_eq!(readers.publish(own, 6), Verdict::Accepted, "{other}");
        readers.shows("0 6 0 false");
    }
}

#[test]
fn a_call_without_an_iterator_owns_the_stream_of_its_own_turn() {
    let mut readers = Readers::open(
        r#"async function total() { for await (const n of frames()) return n; }
export function notes(name) {
  return name === "first" ? wait(host("local/probe#wait", "{}")) : total();
}"#,
    );
    let started = readers.started(1);
    readers.press("stop");
    let seen = readers.until(|_, seen| !cancelled(seen).is_empty());
    assert_eq!(cancelled(&seen), [started[0].1]);
}

#[test]
fn a_timer_opens_a_stream_before_the_page_takes_a_value() {
    let mut readers = Readers::open(
        r#"export async function* notes(name) {
  if (name === "first") return yield* frames();
  const timed = sleep().then(() => frames().next());
  yield 1;
  yield (await timed).value;
}"#,
    );
    readers.collect();
    // The worker opens both iterators, then it runs them. The second time the timer is due
    // before the host looks for the value.
    for _ in 0..2 {
        readers.wakes.recv_timeout(Duration::from_secs(10)).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        readers.worker.pump(&mut readers.session, false).unwrap();
    }
    let started = readers.started(2);
    assert_eq!(readers.publish(started[1].1, 5), Verdict::Accepted);
    readers.shows("0 5 0 false");
}

#[test]
fn actor_streams_belong_to_the_reader_until_reset_or_close() {
    let mut plan = PlanBuilder::from_plan(
        contract::compile(
            r#"
routes nav:
  home "/"
component App:
  resource line = notes() as shape number else empty()
  resource other = count() as shape number else empty()
  action signOut:
    nav = reset(nav, path("home"))
  view:
    column:
      text `${line} ${other}` testId="reading"
      button "Sign out" press=signOut testId="reset"
"#,
        )
        .unwrap(),
    );
    let number = plan.primitive(TypeKind::Number);
    let frames = plan.source("frames", &[], number);
    plan.module(
        frames,
        ("link", "local/link"),
        "frames",
        false,
        true,
        "",
        "",
        "",
    );
    let plan = plan.finish().unwrap().encode();
    let code = compile_module(
        "app.ts",
        r#"
        let done;
        export function __exactLocalPump() {
            const reply = __exact_turn_host("poll", "");
            if (!reply) return false;
            done(JSON.parse(reply.slice(reply.indexOf(":") + 2))[0]);
            return true;
        }
        export async function* notes() {
            const id = __exact_turn_host("@stream local/link#frames", "{}");
            for (;;) {
                yield await new Promise(ok => { done = ok; });
                __exact_turn_host("@next", id);
            }
        }
        export function count() { return 1; }
    "#,
    )
    .unwrap()
    .bytes;
    for reset in [true, false] {
        let engine =
            crate::core_engine(&plan, 1, Box::new(Fixed), crate::DEFAULT_VIEWPORT).unwrap();
        let mut session = Session::prepared::<true>(engine).unwrap();
        let (wake, rx) = signal();
        let mut worker = Worker::start(
            BootBytes::from(plan.as_slice()),
            code.clone(),
            String::new(),
            wake,
            actor::Sources::new("notes\ncount"),
        )
        .unwrap();
        let collect = |s: &mut Session| {
            let engine = &mut s.engine.as_mut().unwrap().engine;
            s.modules.get_or_insert_default().collect(engine, false)
        };
        let pump = |s: &mut Session, w: &mut Worker| loop {
            assert_eq!(
                rx.recv_timeout(std::time::Duration::from_secs(10)),
                Ok(false)
            );
            w.pump(s, false).unwrap();
            let changes = collect(s);
            if !changes.is_empty() {
                break changes;
            }
        };
        assert!(collect(&mut session).is_empty());
        let calls = &mut session.modules.as_mut().unwrap().ordinary;
        calls.sort_by_key(|c| c.source != "notes");
        let ticket = calls[0].capability.ticket();
        worker.pump(&mut session, false).unwrap();
        let notices = pump(&mut session, &mut worker);
        let [Notice::Start { id, stamp, .. }, Notice::Pull(pull)] = notices.as_slice() else {
            panic!("reader did not open")
        };
        assert_eq!(stamp.ticket, ticket);
        assert_eq!(pull, id);
        let publish = |s: &mut Session, n: i32| {
            let engine = &mut s.engine.as_mut().unwrap().engine;
            s.modules
                .as_mut()
                .unwrap()
                .publish(engine, *id, n.to_string().as_bytes())
        };
        for n in 1..=2 {
            assert_eq!(publish(&mut session, n), Verdict::Accepted);
            let notices = pump(&mut session, &mut worker);
            assert!(matches!(&notices[..], [Notice::Pull(next)] if next == id));
            let node = read_node(&mut session, "reading");
            let Ok(Answered::Texts(text)) = session.engine().unwrap().sync(Question::Text { node })
            else {
                panic!()
            };
            assert_eq!(text.join(""), format!("{n} 1"));
        }
        if reset {
            press_read(&mut session, "reset");
            worker.pump(&mut session, false).unwrap();
        } else {
            drop(worker);
        }
        assert!(matches!(&collect(&mut session)[..], [Notice::Cancel(old)] if old == id));
        assert_eq!(publish(&mut session, 3), Verdict::Dropped);
        assert!(collect(&mut session).is_empty());
    }
}
