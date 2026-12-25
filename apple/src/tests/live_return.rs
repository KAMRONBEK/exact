//! The app returns to the front while a `live` read waits after failures (LLP 1016.004 D5).
use super::*;
use std::{cell::Cell, rc::Rc};

#[test]
fn a_return_to_the_app_asks_at_once_for_a_live_read_that_failed() {
    let plan = contract::compile(
        r#"source title() -> string:
  url "https://rooms.example/title"
  live
component App:
  resource room = title()
  view:
    text room
"#,
    )
    .unwrap();
    let mut session =
        Session::boot::<false>(&plan.encode(), 1, 390., 700., 17., Box::new(Measured)).unwrap();
    let now = Rc::new(Cell::new(50_000.));
    let clock = now.clone();
    let loaded = session.engine().unwrap();
    let live = loaded.engine.live_clock(Box::new(move || clock.get()));
    assert_eq!(live, Verdict::Accepted);
    loaded.open("/").unwrap();
    presented(&mut session);
    let ask = |session: &mut Session, wait: f64| {
        now.set(now.get() + wait);
        let engine = &mut session.engine().unwrap().engine;
        let mut work = engine.take_work();
        if work.is_empty() {
            let arm = engine.armed_deadline().unwrap();
            assert_eq!(engine.post_deadline(arm, now.get()), Verdict::Queued);
            assert!(session.run(), "{}", session.error);
            work = session.engine().unwrap().engine.take_work();
        }
        work.pop()
    };
    for wait in [0., 1000., 2000., 4000., 8000.] {
        let lost = ask(&mut session, wait).expect("one ask");
        let reply = Reply::Failed {
            kind: exact_engine_api::FailureKind::Network,
            message: "offline".into(),
        };
        let engine = &mut session.engine().unwrap().engine;
        assert_eq!(engine.deliver(&lost.capability, reply), Verdict::Accepted);
    }
    let raw = (&mut session as *mut Session).cast();
    assert!(unsafe { core_product::exact_session_refresh_wall_clock(raw) });
    assert!(ask(&mut session, 0.).is_some(), "no 16 s wait");
}
