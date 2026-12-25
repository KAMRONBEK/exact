use super::*;
use crate::tests::{presented, Measured};

type Seen = Vec<(u32, u64, String, [f64; 5])>;

extern "C" fn collect(context: *mut c_void, record: *const SoundRecord) {
    // SAFETY: `take` passes a live `Seen`, and the record outlives the call.
    unsafe {
        let r = &*record;
        let text = core::slice::from_raw_parts(r.text, r.text_len);
        let text = String::from_utf8(text.to_vec()).unwrap();
        (*context.cast::<Seen>()).push((r.kind, r.id, text, [r.at, r.gain, r.rate, r.pan, r.ramp]));
    }
}

fn take(session: &mut Session) -> Seen {
    let mut seen = Seen::new();
    unsafe { exact_session_take_sounds(session, (&raw mut seen).cast(), Some(collect)) };
    seen
}

#[test]
fn the_player_takes_each_committed_operation_once_in_device_uptime() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../semantics/corpus/actions/play-sound.contract"
    );
    let plan = contract::compile_path(path.as_ref()).unwrap().encode();
    let mut s = Session::boot::<true>(&plan, 31, 390., 700., 17., Box::new(Measured)).unwrap();
    s.commit_uptime_anchor(5000.);
    let frame = presented(&mut s);
    let buttons: Vec<_> = (frame.nodes.iter())
        .filter(|n| n.flags & exact_scene::flag::PRESSABLE != 0)
        .map(|n| n.node)
        .collect();
    let mut press = |s: &mut Session, button: usize| {
        assert!(s.post(crate::Event::Press {
            node: buttons[button]
        }));
        s.run();
        take(s)
    };
    assert!(take(&mut s).is_empty());
    let tick = "assets/tick.wav";
    let plays = press(&mut s, 0);
    assert_eq!(
        plays,
        [
            (0, 1, tick.into(), [5000., 1., 1., 0., 0.]),
            (0, 2, tick.into(), [5100., 0.5, 1., 0., 0.]),
            (0, 3, tick.into(), [5000., 1., 2., -0.5, 0.]),
        ]
    );
    assert!(take(&mut s).is_empty());
    let ends: Vec<_> = (press(&mut s, 1).into_iter())
        .map(|(kind, id, _, values)| (kind, id, values[0]))
        .collect();
    assert_eq!(ends, [(2, 2, 5000.), (2, 1, 5000.), (2, 3, 5000.)]);
    // An action that fails commits nothing.
    assert!(press(&mut s, 2).is_empty());
}

#[test]
fn a_change_marks_the_values_it_leaves_alone() {
    let change = Op::Set {
        id: 4,
        gain: None,
        rate: Some(2.),
        pan: None,
        ramp: 40.,
    };
    let r = SoundRecord::new(&change, 5000.);
    assert_eq!((r.kind, r.id, r.rate, r.ramp), (1, 4, 2., 40.));
    assert!(r.gain.is_nan() && r.pan.is_nan());
}
