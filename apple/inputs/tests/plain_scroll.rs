use super::*;
use exact_apple_session::Session;

// Resolve all four names through the C interface declared in Session.h.
unsafe extern "C" {
    pub(super) fn exact_session_scrolled(
        session: *mut c_void,
        identity: u64,
        generation: u32,
        target: *const Target,
        offset: f64,
        maximum: f64,
        completed: bool,
    ) -> bool;
    fn exact_session_scroll_quiet(
        session: *mut c_void,
        node: u32,
        lo: *mut f64,
        hi: *mut f64,
    ) -> bool;
    fn exact_session_scroll_interactive(session: *mut c_void, active: bool);
    fn exact_session_take_renewed(
        session: *mut c_void,
        context: *mut c_void,
        emit: extern "C" fn(*mut c_void, u32),
    );
}

#[test]
fn plain_scroll_rejects_bad_ranges_before_posting_and_completes_once() {
    let plan = contract::compile(
        r#"component App
  state ends = 0
  action settled
    ends = ends + 1
  view
    scroll height=100 testId="scroller" scrollend=settled
      column height=400 flex-shrink=0
        text `Ends ${ends}`
"#,
    )
    .unwrap()
    .encode();
    let engine =
        exact_apple_session::core_engine(&plan, 3, Box::new(Measured), DEFAULT_VIEWPORT).unwrap();
    let mut session = Session::prepared::<true>(engine).unwrap();
    let (ack, target) = present_scroller(&mut session);
    let before = session.engine().unwrap().next_turn_index();
    let report = |session: &mut Session, offset, maximum, completed| unsafe {
        exact_session_scrolled(
            std::ptr::from_mut(session).cast(),
            ack.session,
            ack.generation,
            &target,
            offset,
            maximum,
            completed,
        )
    };
    for (offset, maximum) in INVALID_SCROLL_REPORTS {
        assert!(!report(&mut session, offset, maximum, true));
        assert!(!session.error_output().is_empty());
        assert_eq!(session.engine().unwrap().next_turn_index(), before);
    }
    let raw = std::ptr::from_mut(&mut session).cast();
    let (mut lo, mut hi) = (0., 0.);
    assert!(unsafe { exact_session_scroll_quiet(raw, target.node, &mut lo, &mut hi) });
    assert_eq!((lo, hi), (f64::NEG_INFINITY, f64::INFINITY));
    unsafe { exact_session_scroll_interactive(raw, true) };
    assert!(report(&mut session, 17., 300., false));
    assert!(session.error_output().is_empty());
    let changed = session.engine().unwrap().turns(0).pop().unwrap();
    assert_eq!(changed.verdict, Verdict::Accepted);
    assert!(changed.writes.is_empty());
    unsafe { exact_session_scroll_interactive(std::ptr::from_mut(&mut session).cast(), false) };
    assert!(report(&mut session, 17., 248., true));
    let engine = session.engine().unwrap();
    assert_eq!(engine.next_turn_index(), before + 2);
    let turn = engine.turns(0).pop().unwrap();
    assert_eq!(turn.verdict, Verdict::Accepted);
    let Cause::Event(Event::Observed { value, .. }) = turn.cause else {
        panic!("missing scroll report")
    };
    assert_eq!(value, b"17/248");
    assert_eq!(turn.writes.len(), 1);
    assert_eq!(turn.writes[0].slot, "ends");
    assert_eq!(turn.writes[0].value, "1");
    extern "C" fn renewed(context: *mut c_void, _: u32) {
        unsafe {
            *context.cast::<bool>() = true;
        }
    }
    let mut emitted = false;
    unsafe {
        exact_session_take_renewed(
            std::ptr::from_mut(&mut session).cast(),
            std::ptr::from_mut(&mut emitted).cast(),
            renewed,
        )
    };
    assert!(!emitted);
}
