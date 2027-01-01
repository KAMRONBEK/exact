use super::press_read as press;
use super::*;
use exact_engine_api::{Acknowledgement, Answered, Question};

type Window = (Session, Worker, mpsc::Receiver<bool>);
const APP: &str = r#"
routes nav:
  home "/"
  detail "/detail"
component App:
  state step = 0
  mutation saved as shape number
  mutation plain as shape number
  action save:
    let now = step + 1
    step = now
    send saved = countCalls(now)
    send plain = ordinary(now)
  action resetOnly:
    nav = reset(nav, path("home"))
  action open:
    nav = push(nav, "/detail")
  view:
    column:
      text `${pending(saved) ? "saving" : failed(saved) ? "failed" : "idle"} ${match saved { case some(n) => n, case none => 0 }}` testId="actor"
      text `${pending(plain) ? "saving" : "idle"} ${match plain { case some(n) => n, case none => 0 }}` testId="ordinary"
      button "Save" press=save testId="save"
      button "Reset" press=resetOnly testId="reset"
      button "Open" press=open testId="open"
"#;

fn windows(source: &str) -> (Window, Window, std::sync::Arc<exact_core_engine::ExactApp>) {
    let module = compile_module(
        "app.ts",
        r#"
let count = 0;
export function countCalls(step) {
  if (step === 0) return { async next() { return {value: 1}; } };
  return ++count;
}
export function ordinary(step) { return step * 10 + (++count); }
"#,
    )
    .unwrap();
    let start = |id, bytes: &[u8], app: &std::sync::Arc<exact_core_engine::ExactApp>| {
        let mut engine =
            crate::core_engine(bytes, id, Box::new(Fixed), crate::DEFAULT_VIEWPORT).unwrap();
        engine.attach_app(app.clone(), id == 1, || {});
        let (wake, rx) = signal();
        let worker = Worker::start(
            BootBytes::from(bytes),
            module.bytes.clone(),
            String::new(),
            wake,
            actor::Sources::new("countCalls"),
        )
        .unwrap();
        (Session::prepared::<true>(engine).unwrap(), worker, rx)
    };

    let plan = contract::compile(source).unwrap();
    let bytes = plan.encode();
    let app = exact_core_engine::ExactApp::new(plan);
    (start(1, &bytes, &app), start(2, &bytes, &app), app)
}

fn read(s: &mut Session, id: &str) -> String {
    let n = read_node(s, id);
    let Ok(Answered::Texts(text)) = s.engine().unwrap().sync(Question::Text { node: n }) else {
        panic!("missing text")
    };
    text.join("")
}
fn pump(s: &mut Session, w: &mut Worker) {
    w.pump(s, false).unwrap();
    while let Some(r) = s.take() {
        s.acknowledge_revision(Acknowledgement {
            session: r.header.session,
            revision: r.header.revision,
            generation: r.header.generation,
        });
    }
}

fn guarded() -> String {
    APP.replace(
        r#"detail "/detail""#,
        "detail \"/detail\":\n    when signedIn else redirect home",
    )
    .replace("state step", "state signedIn = true\n  state step")
}

fn collect(s: &mut Session) {
    let pending = s.modules.get_or_insert_default();
    assert!(pending
        .collect(&mut s.engine.as_mut().unwrap().engine, false)
        .is_empty());
}

#[test]
fn queued_before_reset() {
    queued_reset(exchange, false, "countCalls");
}

#[test]
fn standalone_queue_before_reset() {
    queued_reset(pump, false, "countCalls");
}

#[test]
fn sibling_revokes_in_flight_and_queue() {
    queued_reset(exchange, true, "countCalls");
}

#[test]
fn sibling_revokes_ordinary_queue() {
    queued_reset(pump, true, "ordinary");
}

#[test]
fn sibling_revokes_actor_behind_ordinary_call() {
    queued_reset(exchange, true, "mixed");
}

fn queued_reset(run: fn(&mut Session, &mut Worker), sibling_reset: bool, source: &str) {
    let plan = guarded()
        .replace("mutation saved as shape number", "state failures = 0\n  state reasons = \"\"\n  mutation saved as shape number queue\n    on failed(e):\n      failures = failures + 1\n      reasons = reasons + e.message")
        .replace("    send plain = ordinary(now)", "")
        .replace("      button \"Save\"", "      text reasons testId=\"reasons\"\n      text failures.toString() testId=\"failures\"\n      button \"Save\"");
    let plan = if source == "mixed" {
        plan.replace("    send saved = countCalls(now)", "    if now == 1:\n      send saved = ordinary(now)\n    else:\n      send saved = countCalls(now)")
    } else {
        plan.replace("countCalls(now)", &format!("{source}(now)"))
    };
    let ((mut s, mut w, rx), (mut other, mut sibling, _), _) = windows(&plan);
    pump(&mut s, &mut w);
    pump(&mut other, &mut sibling);
    press(&mut s, "save");
    press(&mut s, "save");
    run(&mut s, &mut w);
    assert_eq!(w.waiting, 1);
    rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    press(if sibling_reset { &mut other } else { &mut s }, "reset");
    run(&mut s, &mut w);
    assert_eq!(w.waiting, 0, "old queue head reached the new actor");
    assert_eq!(read(&mut s, "actor"), "failed 0");
    assert_eq!(read(&mut s, "failures"), "2");
    if source == "mixed" {
        assert_eq!(read(&mut s, "reasons"), "Login changedLogin changed");
    }
    press(&mut s, "save");
    run(&mut s, &mut w);
    while w.waiting != 0 {
        rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        run(&mut s, &mut w);
    }
    let expected = if source == "ordinary" {
        "idle 31"
    } else {
        "idle 1"
    };
    assert_eq!(read(&mut s, "actor"), expected);
    assert_eq!(read(&mut s, "failures"), "2");
}

#[test]
fn an_iterator_cannot_leave_a_mutation_pending() {
    let plan = APP
        .replace("countCalls(now)", "countCalls(0)")
        .replace("    send plain = ordinary(now)", "");
    let ((mut s, mut w, rx), _, _) = windows(&plan);
    pump(&mut s, &mut w);
    press(&mut s, "save");
    exchange(&mut s, &mut w);
    rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    exchange(&mut s, &mut w);
    assert_eq!(read(&mut s, "actor"), "failed 0");
}

#[test]
fn sibling_keeps_held_send() {
    let plan = APP.replace("    send plain = ordinary(now)", "");
    let ((mut s, mut w, rx), (mut other, mut sibling, _), _) = windows(&plan);
    pump(&mut s, &mut w);
    pump(&mut other, &mut sibling);
    press(&mut s, "save");
    collect(&mut s);
    press(&mut other, "reset");
    exchange(&mut s, &mut w);
    assert_eq!(w.waiting, 1);
    rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    exchange(&mut s, &mut w);
    assert_eq!(read(&mut s, "actor"), "idle 1");
}

#[test]
fn seeded_data_actor_pump_settles_both_writes_across_reset() {
    let source = APP;
    let guarded = guarded();
    let save_with = |s: &mut Session,
                     w: &mut Worker,
                     rx: &mpsc::Receiver<bool>,
                     reset: bool,
                     turn: &dyn Fn(&mut Session, &mut Worker)| {
        press(s, "save");
        turn(s, w);
        assert_eq!(w.waiting, 2);
        // Force a successful batch into the channel before retirement, without delivering it.
        assert!(!rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap());
        if reset {
            press(s, "reset");
        }
        turn(s, w);
        // A reset can wake the host before the batch completes.
        while w.waiting != 0 {
            assert!(!rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap());
            turn(s, w);
        }
        (read(s, "actor"), read(s, "ordinary"))
    };
    let save = |s: &mut Session, w: &mut Worker, rx: &mpsc::Receiver<bool>, reset| {
        save_with(s, w, rx, reset, &pump)
    };
    let ((mut s, mut w, rx), (mut other, mut sibling, other_rx), app) = windows(source);
    pump(&mut s, &mut w);
    pump(&mut other, &mut sibling);
    assert_eq!(
        save(&mut s, &mut w, &rx, false),
        ("idle 1".into(), "idle 11".into())
    );
    press(&mut other, "open");
    assert_eq!(save(&mut other, &mut sibling, &other_rx, false).0, "idle 1");
    assert_eq!(save(&mut s, &mut w, &rx, false).0, "idle 2");
    assert_eq!(save(&mut s, &mut w, &rx, false).0, "idle 3");
    let (actor, ordinary) = save(&mut s, &mut w, &rx, true);
    assert!(actor.starts_with("failed "), "{actor} / {ordinary}");
    assert_eq!(ordinary, "idle 41");
    assert_eq!(app.auth_epoch(), 0);
    assert_eq!(w.scope.epoch, 1);
    assert_eq!(save(&mut other, &mut sibling, &other_rx, false).0, "idle 2");
    assert_eq!(
        save(&mut s, &mut w, &rx, false),
        ("idle 1".into(), "idle 51".into())
    );

    // Queue the same answers at the collection boundary, then reset before delivery.
    let (actor, ordinary) = save_with(&mut s, &mut w, &rx, true, &exchange);
    assert!(actor.starts_with("failed "), "{actor} / {ordinary}");
    assert_eq!(ordinary, "idle 61");
    assert_eq!(w.scope.epoch, 2);
    assert_eq!(save_with(&mut s, &mut w, &rx, false, &exchange).0, "idle 1");

    for turn in [&pump as &dyn Fn(&mut Session, &mut Worker), &exchange] {
        for sibling in [true, false] {
            let (mut primary, (mut s, mut w, rx), _) = windows(&guarded);
            pump(&mut primary.0, &mut primary.1);
            pump(&mut s, &mut w);
            press(&mut s, "open");
            press(&mut s, "save");
            collect(&mut s);
            assert_eq!(s.modules.as_ref().unwrap().ordinary.len(), 2);
            press(if sibling { &mut primary.0 } else { &mut s }, "reset");
            turn(&mut s, &mut w);
            // A local reset preserves ordinary calls. A sibling fence revokes
            // both tickets even when the module collector already holds them.
            assert_eq!(w.waiting, usize::from(!sibling));
            assert_eq!(read(&mut s, "actor"), "failed 0");
            while w.waiting != 0 {
                rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
                turn(&mut s, &mut w);
            }
            let with_modules = |s: &mut Session, w: &mut Worker| {
                collect(s);
                turn(s, w);
            };
            assert_eq!(
                save_with(&mut s, &mut w, &rx, false, &with_modules).0,
                "idle 1"
            );
        }
    }
    let (mut primary, mut other, app) = windows(&guarded);
    for (s, w, rx) in [&mut primary, &mut other] {
        pump(s, w);
        press(s, "open");
        assert_eq!(save(s, w, rx, false).0, "idle 1");
        assert_eq!(save(s, w, rx, false).0, "idle 2");
    }
    press(&mut primary.0, "reset");
    exchange(&mut other.0, &mut other.1);
    assert!(!other.0.engine().unwrap().engine.sync_auth_fence());
    assert_eq!(app.auth_epoch(), 1);
    for (s, w, rx) in [&mut primary, &mut other] {
        pump(s, w);
        assert_eq!(save(s, w, rx, false).0, "idle 1");
    }
}

#[test]
fn sibling_reset_during_collection_settles_without_a_send() {
    let ((mut s, mut w, _), (mut other, mut sibling, _), _) = windows(&guarded());
    pump(&mut s, &mut w);
    pump(&mut other, &mut sibling);
    press(&mut s, "open");
    pump(&mut s, &mut w);
    let settled = std::cell::RefCell::new(Vec::new());
    let before = s.engine().unwrap().engine.next_turn_index();
    let mut reset = Some(&mut other);
    unsafe {
        exchange_origin_calls(
            std::ptr::from_mut(&mut w).cast(),
            &mut s,
            false,
            |s| &mut s.engine().unwrap().engine,
            |s, turn| {
                settled.borrow_mut().push(turn);
                s.settler()(s.engine().unwrap());
            },
            |s| {
                let calls = s.ordinary_calls()?;
                if let Some(other) = reset.take() {
                    press(other, "reset");
                }
                Ok(calls)
            },
        )
        .unwrap();
    }
    assert!(s.engine().unwrap().engine.next_turn_index() > before);
    assert_eq!(settled.into_inner(), [before]);
}

#[test]
fn collection_dispatches_failure_handler_in_reset_pump() {
    dispatch_after_reset(exchange);
}

#[test]
fn standalone_dispatches_failure_handler_in_reset_pump() {
    dispatch_after_reset(pump);
}

fn dispatch_after_reset(run: fn(&mut Session, &mut Worker)) {
    let plan = guarded()
        .replace("    send plain = ordinary(now)", "")
        .replace(
        "mutation saved as shape number",
        "mutation saved as shape number queue\n    on failed(e):\n      send plain = countCalls(1)",
    );
    for (modules, hold) in [(false, true), (true, true), (true, false)] {
        let ((mut s, mut w, rx), (mut other, mut sibling, _), _) = windows(&plan);
        pump(&mut s, &mut w);
        pump(&mut other, &mut sibling);
        press(&mut s, "save");
        press(&mut s, "save");
        if modules {
            collect(&mut s);
        }
        run(&mut s, &mut w);
        assert_eq!(w.waiting, 1);
        rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        // Keep the old reply in flight until the reset pump has dispatched new work.
        let (_hold, empty) = mpsc::channel();
        let replies = hold.then(|| std::mem::replace(&mut w.replies, empty));
        press(&mut other, "reset");
        if modules {
            collect(&mut s);
        }
        run(&mut s, &mut w);
        assert_eq!(
            w.waiting,
            1 + usize::from(hold),
            "modules={modules}, hold={hold}"
        );
        if let Some(replies) = replies {
            w.replies = replies;
        }
        while w.waiting != 0 {
            rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
            run(&mut s, &mut w);
        }
        assert_eq!(read(&mut s, "ordinary"), "idle 1");
    }
}
