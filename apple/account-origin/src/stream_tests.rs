use super::*;
use crate::view::{exact_account_view_calls_pump_frame, exact_account_view_has_pending_latest};
use exact_app::__private::{Answer, Answering, App as Library, RawTable, Value};
use exact_app::{abi, Bytes, Stream, Table, TableBuilder};
use exact_auth_door::CompiledRead;

struct Clock(f64);

// SAFETY: Clock has one required numeric field, epochAtZero, at byte zero.
unsafe impl exact_app::Row for Clock {
    const NAME: &'static str = "Clock";
    const SCHEMA_ID: u64 = 0xb504_1b19_57a1_2068;
    const ROW_STRIDE: usize = 8;
    const HAS_NULL_MASK: bool = false;
    type Ref<'a> = f64;

    unsafe fn row<'a>(bytes: &'a [u8], _: &'a [u8]) -> f64 {
        exact_app::slab::read_f64(bytes, 0)
    }

    fn to_owned(time: f64) -> Self {
        Self(time)
    }

    fn str_bytes(&self) -> usize {
        0
    }

    fn write_row<S: exact_app::slab::RowSink>(&self, sink: &mut S) -> Result<(), &'static str> {
        sink.write_f64(0, self.0)
    }
}

#[derive(Default)]
struct Rooms {
    feeds: std::cell::RefCell<Vec<Stream<String>>>,
}
impl Library for Rooms {
    fn call(
        self: std::rc::Rc<Self>,
        source: &str,
        mut args: Vec<Value>,
        _: Vec<RawTable>,
    ) -> Answering {
        let transcript = source == "transcript";
        let clocks = source == "clocks";
        Box::pin(async move {
            if clocks {
                let mut rows = TableBuilder::<Clock>::new();
                rows.push(Clock(42.))?;
                Stream::<Table<Clock>>::open_for_current_call().push(rows.finish())?;
                return Ok(Answer::StreamDone);
            }
            let Value::Text(text) = args.pop().unwrap() else {
                unreachable!()
            };
            if transcript {
                if text == "ordered" {
                    let out = exact_app::EveryStream::<String>::open_for_current_call();
                    out.send("one".into()).await?;
                    out.send("two".into()).await?;
                    out.close();
                } else if text == "bytes" {
                    Stream::<Bytes>::open_for_current_call().push(Bytes::from_vec(vec![0, 255]))?;
                } else if text == "failed" {
                    let _stream = Stream::<String>::open_for_current_call();
                    return Err(exact_app::Error::code("E_FEED", "room unavailable"));
                } else if text == "wrong" {
                    Stream::<f64>::open_for_current_call().push(3.)?;
                } else {
                    let out = Stream::<String>::open_for_current_call();
                    out.push("first".into())?;
                    out.push(text)?;
                    self.feeds.borrow_mut().push(out);
                }
                return Ok(Answer::StreamDone);
            }
            let feeds = self.feeds.borrow();
            let live: Vec<_> = feeds.iter().filter(|s| !s.is_closed()).collect();
            for out in &live {
                if text == "end" {
                    out.close();
                } else {
                    out.push(text.clone())?;
                }
            }
            Ok(Answer::Value(Value::Text(live.len().to_string())))
        })
    }
}
extern "C" fn rooms(_: *const abi::Platform) -> *const abi::Library {
    Box::leak(Box::new(exact_app::__private::library::<Rooms>(
        exact_app::__private::exports(&["transcript", "advance", "clocks"]),
        &[],
    )))
}

fn rooms_app() -> (World, App) {
    let world = World::new().with(false, &[
        ("  action typeDraft", r#"  resource feed = transcript(draftText) when draftText != "" && draftText != "table" as shape string else empty()
  resource times = clocks() when draftText == "table" as shape Clock[] else empty()
  state trace = ""
  task record when draftText == "ordered" && current(feed) key=feed:
    change(remember)
  action remember:
    trace = trace + feed
  state command = ""
  action send(v: string):
    command = v
  resource count = advance(command) when command != "" as shape string else empty()
"#),
        ("        button \"Sign out\"", "        text feed\n        text \"${times.length}\"\n        input value=command input=send aria-label=\"Command\" testId=\"command\"\n        text count\n"),
    ]);
    let mut app = App::launch(&world);
    let libraries = crate::app_code::AppLibraries::linked(&[rooms], "");
    unsafe { app.origin.libraries.install(&libraries).unwrap() };
    app.carrier.hold.store(true, SeqCst);
    app.carrier.pick("acct-a");
    app.press(A, "sign-in");

    (world, app)
}

#[test]
fn compiled_streams_follow_their_window_and_login() {
    let (world, mut app) = rooms_app();
    let read = |app: &mut App, id| {
        app.engine(id)
            .resource("feed")
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned()
    };
    let advance = |app: &mut App, command, expected| {
        post(app.engine(B), "command", Some(command));
        wait_for_library(app, |app| {
            app.engine(B).engine().resource_is_current("count")
                && (command == "end" || app.origin.libraries.pending(B))
        });
        assert_eq!(
            app.engine(B).resource("count").unwrap().as_str(),
            Some(expected)
        );
    };
    for id in [A, B] {
        post(app.engine(id), "draft", Some(&id.to_string()));
    }
    wait_for_library(&mut app, |app| {
        [A, B].iter().all(|id| app.origin.libraries.pending(*id))
    });
    frame(&mut app, B);
    assert_eq!(read(&mut app, B), B.to_string());
    assert!(!app.engine(A).engine().resource_is_current("feed"));
    frame(&mut app, A);
    assert_eq!(read(&mut app, A), A.to_string());

    world.provider().expire_access();
    app.carrier.release();
    app.settle();
    assert_eq!(world.provider().refreshes(), 1);
    app.close(A);
    advance(&mut app, "second", "1");
    frame(&mut app, B);
    assert_eq!(read(&mut app, B), "second");
    let old = app.origin.libraries.active_stream();
    let sample = |n| CompiledRead::Value(n, exact_plan::Value::str("out of order").to_bytes());
    assert_eq!(
        app.origin
            .door
            .as_mut()
            .unwrap()
            .compiled_read(&old, sample(4)),
        Verdict::Dropped
    );
    assert_eq!(read(&mut app, B), "second");
    advance(&mut app, "third", "1");
    let backend = world.backend();
    let lease = backend.lease().unwrap();
    unsafe {
        let view = app.view(B);
        assert!(!exact_account_view_calls_pump_frame(view));
        exact_account_view_free(view);
    }
    assert_eq!(read(&mut app, B), "second");
    drop(lease);
    app.settle();
    assert_eq!(read(&mut app, B), "third");

    advance(&mut app, "late", "1");
    let stale = app.origin.stale();
    app.press(B, "sign-out");
    assert_eq!(app.origin.stale(), stale + 1);
    assert_eq!(app.origin.libraries.active(), 0);
    app.carrier.pick("acct-b");
    app.press(B, "sign-in");
    post(app.engine(B), "draft", Some("fresh"));
    wait_for_library(&mut app, |app| app.origin.libraries.pending(B));
    assert_eq!(
        app.origin
            .door
            .as_mut()
            .unwrap()
            .compiled_read(&old, sample(4)),
        Verdict::StaleGeneration
    );
    assert_eq!(app.origin.stale(), stale + 2);
    let lease = backend.lease().unwrap();
    assert_eq!(
        app.origin
            .door
            .as_mut()
            .unwrap()
            .compiled_read(&old, sample(4)),
        Verdict::Queued
    );
    drop(lease);
    app.settle();
    assert_eq!(app.origin.stale(), stale + 3);
    frame(&mut app, B);
    assert_eq!(read(&mut app, B), "fresh");
    advance(&mut app, "end", "1");
    wait_for_library(&mut app, |app| app.origin.libraries.active() == 0);
    assert_eq!(read(&mut app, B), "fresh");

    post(app.engine(B), "draft", Some("ordered"));
    wait_for_library(&mut app, |app| app.origin.libraries.active() == 0);
    assert_eq!(read(&mut app, B), "two");
    assert_eq!(
        app.engine(B)
            .engine()
            .slot_by_name("trace")
            .unwrap()
            .as_str(),
        Some("onetwo")
    );

    let stale = app.origin.stale();
    post(app.engine(B), "draft", Some("wrong"));
    wait_for_library(&mut app, |app| app.origin.libraries.pending(B));
    frame(&mut app, B);
    app.turn();
    assert!(app
        .engine(B)
        .failed_resources()
        .iter()
        .any(|(name, _)| name == "feed"));
    assert_eq!(app.origin.stale(), stale);
}

fn frame(app: &mut App, id: u64) {
    unsafe {
        let view = app.view(id);
        assert!(exact_account_view_has_pending_latest(view));
        assert!(exact_account_view_calls_pump_frame(view));
        assert!(!exact_account_view_has_pending_latest(view));
        exact_account_view_free(view);
    }
}

fn waiting_caption() -> (World, App) {
    let (world, mut app) = rooms_app();
    post(app.engine(A), "draft", Some("waiting"));
    wait_for_library(&mut app, |app| app.origin.libraries.pending(A));
    app.turn();
    (world, app)
}

#[test]
fn compiled_ordered_samples_survive_a_lease_released_during_dispatch() {
    let (world, mut app) = rooms_app();
    post(app.engine(A), "draft", Some("ordered"));
    app.turn();
    let deadline = Instant::now() + BOUND;
    // The open wakes the host before the library has necessarily sent both values.
    while app.origin.libraries.busy() {
        let seen = app.signal.count();
        assert!(Instant::now() < deadline);
        app.signal
            .after(seen, Instant::now() + Duration::from_millis(5));
    }
    assert!(app.origin.libraries.buffered());
    assert_eq!(app.origin.libraries.active(), 1);
    let backend = world.backend();
    let lease = backend.lease().unwrap();
    app.origin.receive();
    assert!(app.origin.door.as_ref().unwrap().contended());
    drop(lease);
    let seen = app.signal.count();
    app.origin.dispatch();
    if app.signal.count() != seen || app.origin.wait_ns(Instant::now()) != u64::MAX {
        app.turn();
    }
    assert_eq!(
        app.engine(A)
            .engine()
            .slot_by_name("trace")
            .unwrap()
            .as_str(),
        Some("onetwo")
    );
}

#[test]
fn compiled_login_change_during_dispatch_counts_the_waiting_sample() {
    let (world, mut app) = waiting_caption();
    let backend = world.backend();
    let lease = backend.lease().unwrap();
    app.origin.receive();
    assert!(app.origin.door.as_ref().unwrap().contended());
    drop(lease);
    world.sign_out_elsewhere();
    let stale = app.origin.stale();
    app.origin.dispatch();
    assert!(app.origin.leaving());
    assert_eq!(app.origin.libraries.active(), 0);
    assert_eq!(app.origin.stale(), stale + 1);
}

#[test]
fn compiled_frames_rest_until_the_lease_retry() {
    let (world, mut app) = waiting_caption();
    let backend = world.backend();
    let lease = backend.lease().unwrap();
    app.turn();
    assert!(app.origin.door.as_ref().unwrap().contended());
    assert_ne!(app.origin.wait_ns(Instant::now()), u64::MAX);
    let seen = app.signal.count();
    unsafe {
        let view = app.view(A);
        let flushed = exact_account_view_calls_pump_frame(view);
        let scheduled = exact_account_view_has_pending_latest(view);
        exact_account_view_free(view);
        assert_eq!(
            (flushed, scheduled, app.signal.count() - seen),
            (false, false, 0)
        );
    }
    assert!(app.origin.libraries.pending(A));
    drop(lease);
    app.turn();
    frame(&mut app, A);
    assert_eq!(
        app.engine(A).resource("feed").unwrap().as_str(),
        Some("waiting")
    );
}

#[test]
fn compiled_streams_deliver_tables_and_bytes() {
    use exact_plan::Value as PlanValue;
    let (_world, mut app) = rooms_app();
    post(app.engine(A), "draft", Some("table"));
    post(app.engine(B), "draft", Some("bytes"));
    wait_for_library(&mut app, |app| {
        app.origin.libraries.pending(A) && app.origin.libraries.pending(B)
    });
    frame(&mut app, B);
    assert_eq!(
        app.engine(B).resource("feed").unwrap().as_str(),
        Some("AP8=")
    );
    assert!(!app.engine(A).engine().resource_is_current("times"));
    frame(&mut app, A);
    assert_eq!(
        app.engine(A).resource("times"),
        Some(&PlanValue::list(vec![PlanValue::record(vec![
            PlanValue::Number(42.)
        ])]))
    );
    assert_eq!(app.origin.stale(), 0);
}

#[test]
fn compiled_stream_failure_and_refused_open_fail_only_the_live_resource() {
    let (_world, mut app) = waiting_caption();
    let stale = app.origin.stale();
    // The resource can take a stream once. A second open on that ticket must fail.
    let opened = app.origin.libraries.active_stream();
    let door = app.origin.door.as_mut().unwrap();
    assert_eq!(
        door.compiled_read(&opened, CompiledRead::Open { lossless: false }),
        Verdict::Accepted
    );
    assert_eq!(
        app.engine(A).failed_resources(),
        [(
            "feed".into(),
            "This call cannot receive a stream. Return one value.".into()
        )]
    );
    post(app.engine(B), "draft", Some("failed"));
    wait_for_library(&mut app, |app| app.origin.libraries.active() == 0);
    let failures = app.engine(B).failed_resources();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].0, "feed");
    assert!(failures[0].1.contains("room unavailable"), "{failures:?}");
    assert_eq!(app.origin.stale(), stale);
}
