use super::*;
use crate::tests::{presented, Measured};
use exact_engine_api::Engine;

/// Send `message` and count the turns that it takes.
fn receive(session: &mut Session, message: &str) -> u64 {
    let last = |session: &mut Session| {
        let turns = session.engine().unwrap().turns(0);
        turns.last().unwrap().index
    };
    let before = last(session);
    let raw = (&mut *session as *mut Session).cast::<c_void>();
    assert!(unsafe { exact_session_receive_state(raw, message.as_ptr(), message.len()) });
    last(session) - before
}

fn shown(session: &mut Session) -> String {
    String::from_utf8(presented(session).utf8).unwrap()
}

#[test]
fn the_watch_takes_what_fits_and_keeps_what_it_writes() {
    let plan = contract::compile(
        "component App:\n  state routine: number[2] = [8] persist\n  state goal = 1 persist\n  state step = 0 persist\n  action next:\n    step = step + 1\n  view:\n    button press=next\n      text `${routine.length} ${goal} ${step}`\n",
    )
    .unwrap();
    let mut session =
        Session::boot::<true>(&plan.encode(), 903, 390., 700., 17., Box::new(Measured)).unwrap();
    assert_eq!(shown(&mut session), "1 1 0");
    assert_eq!(receive(&mut session, "routine\0[8,12]\0goal\x005"), 1);
    assert_eq!(shown(&mut session), "2 5 0");
    // This plan does not know `later`, and it writes `step` itself. The rest is not new.
    let nothing = "later\x001\0step\x009\0routine\0[8,12]\0goal\x005";
    assert_eq!(receive(&mut session, nothing), 0);
    assert_eq!(receive(&mut session, ""), 0);
    // `routine` has another type, then too many items.
    for (goal, routine) in [(6, "\"8\""), (7, "[1,2,3]")] {
        let message = format!("goal\0{goal}\0routine\0{routine}");
        assert_eq!(receive(&mut session, &message), 1);
        assert_eq!(shown(&mut session), format!("2 {goal} 0"));
    }
}
