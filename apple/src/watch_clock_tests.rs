use super::*;
use crate::exact_session_take_haptics;
use crate::tests::{presented, Measured};
use exact_plan::HAPTIC_KINDS;
use exact_scene::flag::PRESSABLE;
use std::{cell::Cell, rc::Rc};

const REST: &str = r#"type Time = {
  epochAtZero: number,
  utcOffset: number,
}

component App:
  state ends = 0
  state now = 0
  state ticks = 0
  resource time = exactTime() as shape Time
  derive clock = time.epochAtZero + now
  action start:
    now = performanceNow()
    ends = time.epochAtZero + performanceNow() + 30000
  action tick:
    now = performanceNow()
    ticks = ticks + 1
    if time.epochAtZero + performanceNow() >= ends:
      ends = 0
      haptic("success")
  task rest when ends > 0:
    every(1000, tick)
  view:
    button press=start
      text ends > clock ? `Rest ${ceil((ends - clock) / 1000)}, ${ticks}` : `Ready, ${ticks}`
"#;

fn opened(source: &str) -> (Session, Rc<Cell<f64>>) {
    let plan = contract::compile(source).unwrap().encode();
    let mut session =
        Session::boot::<false>(&plan, 904, 390., 700., 17., Box::new(Measured)).unwrap();
    let clock = Rc::new(Cell::new(5_000.1));
    let reading = clock.clone();
    assert!(follow(&mut session, move || reading.get()));
    let raw = std::ptr::from_mut(&mut session).cast();
    assert!(unsafe { exact_watch_time(raw, 1_700_000_000_000., 60.) });
    // A test build reads the system's date at the open. The watch's library keeps the given one.
    let engine = &mut session.engine().unwrap().engine;
    engine.set_wall_clock(|facts| Ok((facts.epoch_at_zero, facts.utc_offset)));
    assert!(session.open("/"), "{}", session.error);
    (session, clock)
}

/// The text, the haptics and the wait after the timers that are due.
fn woken(session: &mut Session) -> (String, Vec<&'static str>, f64) {
    extern "C" fn record(cues: *mut c_void, kind: u8) {
        let cues = unsafe { &mut *cues.cast::<Vec<&str>>() };
        cues.push(HAPTIC_KINDS[usize::from(kind)]);
    }
    let raw = std::ptr::from_mut(session);
    let mut cues = Vec::new();
    assert!(unsafe { exact_watch_wake(raw.cast()) }, "{}", session.error);
    unsafe { exact_session_take_haptics(raw, (&raw mut cues).cast(), Some(record)) };
    let wait = unsafe { exact_watch_wait(raw.cast()) };
    (
        String::from_utf8(presented(session).utf8).unwrap(),
        cues,
        wait,
    )
}

#[test]
fn a_rest_ends_once_at_its_unix_time() {
    // WatchApp.swift knows these kinds by index.
    assert_eq!(HAPTIC_KINDS[7..], ["success", "warning", "error"]);
    let (mut session, clock) = opened(REST);
    let raw = std::ptr::from_mut(&mut session).cast();
    let set_time = |unix: f64| assert!(unsafe { exact_watch_time(raw, unix, 60.) });
    let sleep = |ms: f64| clock.set(clock.get() + ms);
    assert_eq!(unsafe { exact_watch_wait(raw) }, f64::INFINITY);
    let shown = presented(&mut session);
    let button = shown.nodes.iter().find(|n| n.flags & PRESSABLE != 0);
    let node = button.unwrap().node;

    sleep(250.);
    assert!(session.post(Event::Press { node }) && session.run());
    assert_eq!(woken(&mut session), ("Rest 30, 0".into(), vec![], 1_000.));
    sleep(400.);
    assert_eq!(unsafe { exact_watch_wait(raw) }, 600.);
    sleep(600.);
    assert_eq!(woken(&mut session).0, "Rest 29, 1");
    // Two hours asleep, and the device's clock went back to three seconds before the end.
    sleep(7_200_000.);
    set_time(1_700_000_027_250.);
    assert_eq!(woken(&mut session), ("Rest 3, 2".into(), vec![], 1_000.));
    sleep(60_000.);
    let ended = ("Ready, 3".into(), vec!["success"], f64::INFINITY);
    assert_eq!(woken(&mut session), ended);
}

#[test]
fn a_clock_that_reads_no_number_is_refused() {
    let (mut session, _) = opened(REST);
    assert!(!follow(&mut session, || f64::NAN));
}

#[test]
fn a_timer_that_a_received_state_starts_counts_from_now() {
    let (mut session, clock) = opened(
        r#"component App:
  state delay = 0 persist
  action done:
    haptic("success")
  task later when delay > 0:
    after(5000, done)
  view:
    text `${delay}`
"#,
    );
    let raw = std::ptr::from_mut(&mut session).cast();
    clock.set(clock.get() + 10_000.);
    let sent = b"delay\x001";
    let received =
        unsafe { crate::watch_state::exact_session_receive_state(raw, sent.as_ptr(), sent.len()) };
    assert!(received, "{}", session.error);
    assert_eq!(woken(&mut session), ("1".into(), vec![], 5_000.));
}
