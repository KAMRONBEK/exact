use super::*;
use exact_apple_session::sounds::SoundRecord;

type Seen = Vec<(u32, u64, f64)>;

extern "C" fn collect(context: *mut c_void, record: *const SoundRecord) {
    // SAFETY: the test passes a live `Seen`, and the record outlives the call.
    unsafe { (*context.cast::<Seen>()).push(((*record).kind, (*record).id, (*record).at)) }
}

#[test]
fn sounds_wake_the_player_without_a_scene_and_leave_once() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../semantics/corpus/actions/play-sound.contract"
    );
    let bytes = contract::compile_path(path.as_ref()).unwrap().encode();
    unsafe {
        let session = exact_worker_create_inputs(
            bytes.as_ptr(),
            bytes.len(),
            105,
            390.,
            700.,
            17.,
            Some(measure_fixed),
            ptr::null_mut(),
        );
        assert!(exact_worker_live_clock(session, test_fixed_uptime));
        let wake = attach_wake(session);
        let mut frame = wait_revision(session, &wake);
        let take = || {
            let mut seen = Seen::new();
            commands::exact_worker_take_sounds(session, (&raw mut seen).cast(), Some(collect));
            seen
        };
        let press = |frame: &Revision, button: usize| {
            let button = (frame.nodes.iter())
                .filter(|n| n.flags & exact_scene::flag::PRESSABLE != 0)
                .nth(button)
                .unwrap();
            let target = Target::new(frame.header.revision, button.node, button.generation);
            let seen = *wake.count.lock().unwrap();
            let mut queued = false;
            assert!(exact_worker_press(session, &target, ptr::null(), &mut queued) && queued);
            wake.wait_for_increment(seen, Duration::from_secs(5));
        };
        assert!(take().is_empty());
        press(&frame, 0);
        let plays = take();
        assert_eq!(plays.iter().map(|p| p.1).collect::<Vec<_>>(), [1, 2, 3]);
        // The lent clock holds still, so the second hit is 100 ms after its reading.
        assert!((plays[1].2 - test_fixed_uptime() - 100.).abs() < 1e-3);
        assert!(take().is_empty());
        let changed = wait_revision(session, &wake);
        frame.header = changed.header;
        press(&frame, 1);
        assert!(exact_worker_take(session).is_null());
        let ends: Vec<_> = take().iter().map(|e| (e.0, e.1)).collect();
        assert_eq!(ends, [(2, 2), (2, 1), (2, 3)]);
        exact_worker_free(session);
    }
}
