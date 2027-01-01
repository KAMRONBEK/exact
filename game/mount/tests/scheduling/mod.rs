use super::*;
use std::sync::mpsc;
use std::thread;

row!(
    sleep_uses_the_absolute_deadline_and_rates_follow_pressure,
    seeded_pressure_change_is_lost,
    "governor rate changes",
    |bad| {
        let mut h = Host::new();
        let short = P / 4;
        let (a, _) = h.frame(clock(100, 100, short)).unwrap();
        let Next::Sleep(due) = a.next else {
            panic!("expected absolute sleep")
        };
        assert_eq!(due, HostTime(100 + P));
        for now in [100, 100 + short, due.0 - 1] {
            h.trace.borrow_mut().now = now;
            assert!(matches!(h.mount.turn(BOUND).unwrap(),Turn::Wait(Next::Sleep(t)) if t==due));
        }
        assert_eq!(h.trace.borrow().waits, 1);
        h.frame(clock(due.0, due.0, short)).unwrap();
        h.handle
            .pressure(Level::Fair, if bad { Level::Fair } else { Level::Serious })
            .unwrap();
        h.frame(clock(due.0 + 1, due.0 + 1, P)).unwrap();
        h.handle.pressure(Level::Nominal, Level::Nominal).unwrap();
        h.frame(clock(due.0 + 2, due.0 + 2, P)).unwrap();
        assert_eq!(
            h.trace.borrow().rate,
            [120, 30, 120],
            "governor rate changes"
        );
    }
);

#[cfg(debug_assertions)]
fn rest_work(extra: bool) {
    for n in [8, 64] {
        let mut h = Host::mount(r#"{"start":0}"#, None, Format::Rgba8Unorm).unwrap();
        assert_eq!(h.frame(clock(0, 0, P)).unwrap().0.next, Next::Rest);
        let waits = h.trace.borrow().waits;
        for _ in 0..n {
            if extra {
                h.handle.size(WindowId(1), facts()).unwrap();
            }
            h.mount.turn(BOUND).unwrap();
        }
        assert_eq!(h.trace.borrow().waits, waits, "rest requested an update");
        assert_eq!(h.trace.borrow().clocks.len(), 1);
        h.post(P, "set 5").unwrap();
        h.frame(clock(P, P, P)).unwrap();
        assert_eq!(h.trace.borrow().waits, waits + 1);
    }
}
#[cfg(debug_assertions)]
#[test]
fn eight_and_sixty_four_idle_turns_request_no_update() {
    rest_work(false)
}
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "rest requested an update")]
fn seeded_rest_requests_an_update() {
    rest_work(true)
}

// An upload-only poll, with no picture pending, indexes nothing; a poll with a picture
// pending indexes its batch once.
#[cfg(debug_assertions)]
#[test]
fn upload_only_polls_build_no_receipt_index() {
    for n in [8, 64] {
        let mut h = Host::new();
        h.trace.borrow_mut().commands_only = true;
        for i in 1..=n {
            h.post(i * P, &format!("set {i}")).unwrap();
            let (answer, frame) = h.frame(clock(i * P, i * P, P)).unwrap();
            assert!(answer.picture.is_none() && !frame.commands.is_empty());
        }
        let t = h.trace.borrow();
        let commits = t
            .delivered
            .iter()
            .filter(|r| r.body == ReplyBody::Committed);
        assert_eq!(commits.count() as u64, n);
        drop(t);
        assert_eq!(
            h.mount.receipt_indexes(),
            0,
            "upload-only polls built a receipt index ({n} frames)"
        );
        h.trace.borrow_mut().commands_only = false;
        h.post((n + 1) * P, "set 0").unwrap();
        h.frame(clock((n + 1) * P, (n + 1) * P, P)).unwrap();
        assert_eq!(h.mount.receipt_indexes(), 1, "{n} frames");
    }
}

/// A mount at rest after its first frame, and the wake any thread may hold.
fn at_rest() -> (Host, NoticeWake) {
    let mut h = Host::mount(r#"{"start":0}"#, None, Format::Rgba8Unorm).unwrap();
    assert_eq!(h.frame(clock(0, 0, P)).unwrap().0.next, Next::Rest);
    let wake = h.trace.borrow().wake.clone().unwrap();
    (h, wake)
}
/// Offers `updates` display updates, and answers how many frames the world drew.
fn drawn(h: &mut Host, updates: u64) -> usize {
    let before = h.trace.borrow().clocks.len();
    for n in 1..=updates {
        h.trace.borrow_mut().update = Some(clock(n * P, n * P, P));
        h.mount.turn(BOUND).unwrap();
    }
    h.trace.borrow_mut().update = None;
    let after = h.trace.borrow().clocks.len();
    after - before
}

#[test]
fn a_draw_request_at_rest_draws_once_however_often_it_is_made() {
    for requests in [1, 100] {
        let (mut h, wake) = at_rest();
        wake.signal();
        assert_eq!(drawn(&mut h, 3), 0, "a bare signal is no request");
        for _ in 0..requests {
            wake.request_draw();
        }
        assert_eq!(drawn(&mut h, 3), 1, "{requests} requests");
    }
}

#[test]
fn a_draw_request_made_during_a_frame_draws_once_more() {
    let (mut h, wake) = at_rest();
    let during = wake.clone();
    h.trace.borrow_mut().on_frame = Some(Box::new(move || during.request_draw()));
    wake.request_draw();
    assert_eq!(drawn(&mut h, 4), 2);
}

#[test]
fn the_frames_that_show_a_world_serve_a_request_made_while_hidden() {
    let shown = [false, true].map(|request| {
        let (mut h, wake) = at_rest();
        h.handle.visible(false, WallTime(1)).unwrap();
        if request {
            wake.request_draw();
        }
        let waits = h.trace.borrow().waits;
        assert_eq!(drawn(&mut h, 3), 0);
        assert_eq!(h.trace.borrow().waits, waits, "hidden asked for an update");
        h.handle.visible(true, WallTime(2)).unwrap();
        drawn(&mut h, 4)
    });
    assert!(shown[0] > 0 && shown[0] == shown[1], "{shown:?}");
}

#[test]
fn a_draw_request_on_a_silent_display_asks_for_updates_once() {
    let (mut h, wake) = at_rest();
    for _ in 0..2 {
        let waits = h.trace.borrow().waits;
        wake.request_draw();
        for _ in 0..4 {
            h.mount.turn(BOUND).unwrap();
        }
        assert_eq!(h.trace.borrow().waits, waits + 1);
    }
    wake.request_draw();
    assert_eq!(drawn(&mut h, 3), 1);
}

#[test]
fn a_worker_can_retry_a_draw_after_a_silent_display() {
    let (mut h, wake) = at_rest();
    wake.request_draw();
    h.mount
        .turn_with_draw_cancellation(BOUND, || wake.request_draw())
        .unwrap();
    assert_eq!(drawn(&mut h, 3), 1);
}

#[test]
fn no_update_inside_the_bound_rests_and_a_size_wakes_it() {
    let (mut h, wake) = at_rest();
    let waits = h.trace.borrow().waits;
    wake.request_draw();
    assert!(matches!(
        h.mount.turn(Duration::ZERO).unwrap(),
        Turn::Wait(Next::Rest | Next::Sleep(_))
    ));
    for _ in 0..8 {
        assert!(matches!(
            h.mount.turn(BOUND).unwrap(),
            Turn::Wait(Next::Rest | Next::Sleep(_))
        ));
    }
    assert_eq!(h.trace.borrow().waits, waits + 1);
    let mut f = facts();
    f.scale = 3.;
    h.handle.size(WindowId(1), f).unwrap();
    f.scale = 4.;
    h.handle.size(WindowId(1), f).unwrap();
    h.frame(clock(1, 1, P)).unwrap();
    assert_eq!(h.trace.borrow().sizes, [[128, 80], [256, 160]]);
}

row!(
    missed_extent_submits_commands_and_retries_a_resting_picture,
    seeded_drawable_reports_the_requested_extent,
    "raced extent skips",
    |bad| {
        let mut h = Host::mount(r#"{"start":0}"#, None, Format::Rgba8Unorm).unwrap();
        h.trace.borrow_mut().mismatch = !bad;
        let (a, f) = h.frame(clock(0, 0, P)).unwrap();
        assert_eq!(a.next, Next::Rest);
        assert!(f.picture().is_none(), "raced extent skips");
        assert!(!f.commands.is_empty());
        assert_eq!(h.mount.counts().skipped, 0);
        h.trace.borrow_mut().mismatch = false;
        let (_, f) = h.frame(clock(P, P, P)).unwrap();
        assert!(f.picture().is_some());
        assert_eq!(h.trace.borrow().frames.len(), 2);
    }
);

#[test]
fn both_command_only_uploads_are_submitted_and_polled() {
    let mut h = Host::mount(r#"{"uploads":2}"#, None, Format::Rgba8Unorm).unwrap();
    for i in 0..3 {
        let (a, f) = h.frame(clock(i * P, i * P, P)).unwrap();
        assert_eq!(a.picture.is_some(), i == 2);
        assert_eq!(f.picture().is_some(), i == 2);
    }
    assert_eq!(h.trace.borrow().frames.len(), 3);
    assert_eq!(
        h.trace
            .borrow()
            .delivered
            .iter()
            .filter(|r| r.body == ReplyBody::Committed)
            .count(),
        3
    );
    assert_eq!(h.mount.counts(), Outcomes::default());
}

#[test]
fn a_terminal_frame_drops_its_stamps_and_the_world_on_the_frame_thread() {
    let mut h = Host::new();
    h.frame(clock(0, 0, P)).unwrap();
    h.post(P, "refuse-tick").unwrap();
    let failure = h.frame(clock(P, P, P)).unwrap_err();
    assert!(failure.why.0.contains("retire"));
    assert!(h.post(2 * P, "set 1").is_err());
    assert_eq!(h.mount.retained_stamps(), 0);
    assert!(matches!(h.mount.turn(BOUND).unwrap(), Turn::Ended));
    assert_eq!(h.trace.borrow().frames.len(), 1);
    assert!(h.trace.borrow().log.contains(&"world dropped"));
}

#[test]
fn late_timing_after_a_rest_wakes_only_for_a_skip() {
    let mut h = Host::mount(r#"{"start":0}"#, None, Format::Rgba8Unorm).unwrap();
    h.frame(clock(0, 0, P)).unwrap();
    let d = h.drawable.unwrap();
    h.replies(&[Reply {
        submission: d.submission,
        generation: 7,
        body: ReplyBody::Presentation(Presentation::PresentSkipped),
    }]);
    h.frame(clock(P, P, P)).unwrap();
    h.presented(h.drawable.unwrap(), HostTime(P + 2));
    assert!(matches!(
        h.mount.turn(BOUND).unwrap(),
        Turn::Wait(Next::Rest)
    ));
    assert_eq!(h.trace.borrow().waits, 2);
}

row!(
    a_lost_generation_rebuilds_and_only_the_new_picture_pairs_the_stamp,
    seeded_dead_reply_is_marked_live,
    "dead generation filtered",
    |bad| {
        let mut h = Host::new();
        h.frame(clock(0, 0, P)).unwrap();
        h.post(P, "set 2").unwrap();
        h.frame(clock(P, P, P)).unwrap();
        let dead = h.drawable.unwrap();
        h.replies(&[Reply {
            submission: SubmissionId(0),
            generation: 7,
            body: ReplyBody::DeviceLost { generation: 7 },
        }]);
        h.frame(clock(2 * P, 2 * P, P)).unwrap();
        let delivered = h.trace.borrow().delivered.len();
        h.presented(dead, HostTime(P + 1));
        h.replies(&[Reply {
            submission: dead.submission,
            generation: if bad { 8 } else { 7 },
            body: ReplyBody::Committed,
        }]);
        assert_eq!(
            h.trace.borrow().delivered.len(),
            delivered,
            "dead generation filtered"
        );
        h.presented(h.drawable.unwrap(), HostTime(2 * P + 1));
        assert_eq!(h.measurements, [(HostTime(P), HostTime(2 * P + 1))]);
        assert_eq!(h.trace.borrow().registers, [7, 8]);
        assert_eq!(h.trace.borrow().events, [Event::Lose, Event::Recover]);
    }
);

#[test]
fn window_end_during_a_lost_generation_drops_before_the_wait_completes() {
    let mut h = Host::new();
    h.frame(clock(0, 0, P)).unwrap();
    h.trace.borrow_mut().replies.push(Reply {
        submission: SubmissionId(0),
        generation: 7,
        body: ReplyBody::DeviceLost { generation: 7 },
    });
    let Host {
        mut mount,
        mut handle,
        trace,
        ..
    } = h;
    let end = handle.end_window(WindowId(1), WallTime(71)).unwrap();
    mount.turn(Duration::ZERO).unwrap();
    assert_eq!(end.wait(Duration::ZERO), WindowEnd::Completed);
    assert!(trace.borrow().log.contains(&"device dropped"));
    assert!(!trace.borrow().log.contains(&"recover live window"));
    handle
        .window(
            WindowId(2),
            script::Window::default(),
            facts(),
            WallTime(87),
        )
        .unwrap();
    trace.borrow_mut().update = Some(clock(P, P, P));
    assert!(matches!(mount.turn(BOUND).unwrap(), Turn::Frame(_)));
    assert!(trace.borrow().log.contains(&"open after end"));
    assert_eq!(trace.borrow().registers, [7, 8]);
}

#[test]
fn a_window_end_racing_a_taken_frame_submits_before_it_completes() {
    let (mut mount, handle, t) = script::open("{}", None, Format::Rgba8Unorm).unwrap();
    let handle = std::rc::Rc::new(handle);
    let sender = handle.clone();
    let completion = std::rc::Rc::new(std::cell::RefCell::new(None));
    let posted = completion.clone();
    t.borrow_mut().on_frame = Some(Box::new(move || {
        let end = sender.end_window(WindowId(1), WallTime(55)).unwrap();
        assert_eq!(
            end.wait(Duration::ZERO),
            WindowEnd::TimedOut { first: true }
        );
        *posted.borrow_mut() = Some(end);
    }));
    t.borrow_mut().update = Some(clock(0, 0, P));
    assert!(matches!(mount.turn(BOUND).unwrap(), Turn::Frame(_)));
    assert!(matches!(
        mount.turn(BOUND).unwrap(),
        Turn::Wait(Next::Sleep(HostTime(2_000_000_000)))
    ));
    assert_eq!(
        completion.borrow().as_ref().unwrap().wait(Duration::ZERO),
        WindowEnd::Completed
    );
    assert_eq!(
        t.borrow()
            .log
            .iter()
            .filter(|s| matches!(**s, "submit" | "detach"))
            .copied()
            .collect::<Vec<_>>(),
        ["submit", "detach"]
    );
}

/// The display can stay silent past the bound while a cold start is slow. Resting then would leave
/// the window empty until an input, and a host takes none before the first picture.
#[test]
fn a_silent_display_rests_no_window_before_its_first_picture() {
    let (mut mount, mut handle, t) = script::open("{}", None, Format::Rgba8Unorm).unwrap();
    for window in 1..=2 {
        assert!(matches!(
            mount.turn(BOUND).unwrap(),
            Turn::Wait(Next::Frame)
        ));
        // An upload can precede the picture, and the window is still empty after it.
        for update in 10 * window.. {
            t.borrow_mut().update = Some(clock(update, update, P));
            match mount.turn(BOUND).unwrap() {
                Turn::Frame(answer) if answer.picture.is_some() => break,
                Turn::Ended => panic!("the mount ended before a picture"),
                _ => assert!(update < 10 * window + 9, "no picture in nine updates"),
            }
        }
        // Once it has its picture, silence rests it until the picture's receipt expires.
        handle.size(WindowId(window), facts()).unwrap();
        assert!(matches!(
            mount.turn(BOUND).unwrap(),
            Turn::Wait(Next::Rest | Next::Sleep(_))
        ));
        handle
            .window(
                WindowId(window + 1),
                script::Window::default(),
                facts(),
                WallTime(window),
            )
            .unwrap();
    }
}

#[test]
fn an_end_timeout_keeps_the_owner_until_the_frame_thread_runs() {
    let (mut mount, mut handle, t) = script::open("{}", None, Format::Rgba8Unorm).unwrap();
    let result = handle
        .end_window(WindowId(1), WallTime(3))
        .unwrap()
        .wait(Duration::ZERO);
    assert_eq!(result, WindowEnd::TimedOut { first: true });
    assert!(!t.borrow().log.contains(&"detach"));
    assert!(matches!(mount.turn(BOUND).unwrap(), Turn::Wait(Next::Rest)));
    assert!(t.borrow().frames.is_empty());
    handle
        .window(WindowId(2), script::Window::default(), facts(), WallTime(9))
        .unwrap();
    t.borrow_mut().update = Some(clock(1, 1, P));
    assert!(matches!(mount.turn(BOUND).unwrap(), Turn::Frame(_)));
    assert_eq!(
        t.borrow().states,
        [(Event::Hide, WallTime(3)), (Event::Show, WallTime(9))]
    );
}

#[test]
fn stop_and_start_carry_callback_wall_time_and_restore_the_saved_reservation() {
    let mut h = Host::new();
    h.frame(clock(0, 0, P)).unwrap();
    for _ in 0..MAX_INPUTS {
        h.post(0, "set 3").unwrap();
    }
    let saved = h.checkpoint(WallTime(17));
    h.handle.start(WallTime(18)).unwrap();
    h.frame(clock(P, P, P)).unwrap();
    assert_eq!(
        h.trace.borrow().states,
        [
            (Event::Interrupt, WallTime(17)),
            (Event::Restore, WallTime(17))
        ]
    );
    let mut h = Host::mount("{}", Some(&saved), Format::Rgba8Unorm).unwrap();
    assert!(h.post(0, "set 1").is_err());
    h.frame(clock(0, 0, P)).unwrap();
    let (a, _) = h.frame(clock(P, P, P)).unwrap();
    assert_eq!(a.inputs.admitted, 0);
    h.post(P, "set 1").unwrap();
    h.handle.stop(WallTime(1000 * P)).unwrap();
    assert!(matches!(
        h.mount.turn(BOUND).unwrap(),
        Turn::Wait(Next::Sleep(HostTime(2_000_000_000)))
    ));
    h.handle.start(WallTime(1007 * P)).unwrap();
    h.frame(clock(2 * P, 2 * P, P)).unwrap();
    assert_eq!(
        h.trace.borrow().states,
        [
            (Event::Interrupt, WallTime(1000 * P)),
            (Event::Restore, WallTime(1007 * P))
        ]
    );
}

#[test]
fn stamps_before_at_and_after_began_keep_their_times() {
    let mut h = Host::new();
    h.frame(clock(0, 0, P)).unwrap();
    for s in [P - 1, P, P + 1] {
        h.post(s, "set 4").unwrap();
    }
    let (a, _) = h.frame(clock(P, 2 * P, P)).unwrap();
    assert_eq!(a.inputs.admitted, 3);
    h.presented(h.drawable.unwrap(), HostTime(2 * P + 2));
    assert_eq!(
        h.measurements,
        [P - 1, P, P + 1].map(|s| (HostTime(s), HostTime(2 * P + 2)))
    );
}

row!(
    a_size_posted_inside_frame_is_applied_only_after_its_submit,
    seeded_resize_reposts_the_old_extent,
    "new extent after submit",
    |bad| {
        let (mut mount, handle, t) = script::open("{}", None, Format::Rgba8Unorm).unwrap();
        let handle = std::rc::Rc::new(std::cell::RefCell::new(handle));
        let sender = handle.clone();
        t.borrow_mut().on_frame = Some(Box::new(move || {
            let mut f = facts();
            f.scale = if bad { 2. } else { 3. };
            sender.borrow_mut().size(WindowId(1), f).unwrap();
        }));
        for i in 0..2 {
            t.borrow_mut().update = Some(clock(i * P, i * P, P));
            assert!(matches!(mount.turn(BOUND).unwrap(), Turn::Frame(_)));
            let t = t.borrow();
            assert_eq!(t.frames.len(), i as usize + 1);
            assert_eq!(t.sizes.len(), i as usize + 1);
            let f = &t.frames.last().unwrap().2;
            let widths: Vec<_> = f
                .commands
                .iter()
                .filter_map(|cmd| match cmd {
                    Command::CreateTexture(_, desc) => Some(desc.size.width),
                    _ => None,
                })
                .collect();
            assert!(
                widths.contains(&(if i == 0 { 128 } else { 192 })),
                "new extent after submit"
            );
        }
    }
);

#[test]
fn an_end_wakes_the_parked_run_loop_and_unmount_ends_it() {
    let (mut mount, mut handle, t) =
        script::open(r#"{"start":0}"#, None, Format::Rgba8Unorm).unwrap();
    t.borrow_mut().update = Some(clock(0, 0, P));
    assert!(matches!(mount.turn(BOUND).unwrap(),Turn::Frame(a) if a.next==Next::Rest));
    let end = handle.end_window(WindowId(1), WallTime(4)).unwrap();
    handle.unmount(WallTime(5), true).unwrap();
    mount.run(BOUND).unwrap();
    assert_eq!(end.wait(Duration::ZERO), WindowEnd::Completed);
    let t = t.borrow();
    assert_eq!(t.waits, 1);
    assert_eq!(t.events, [Event::Hide, Event::Detach]);
    assert!(t.saved.is_some());
}

#[test]
fn ten_unanswered_pictures_wait_for_the_executor() {
    let mut h = Host::new();
    for i in 0..MAX_PICTURES as u64 {
        h.frame(clock(i * P, i * P, P)).unwrap();
    }
    assert!(matches!(
        h.mount.turn(BOUND).unwrap(),
        Turn::Wait(Next::Sleep(HostTime(2_000_000_000)))
    ));
    assert_eq!(h.mount.counts(), Outcomes::default());
    h.presented(h.drawable.unwrap(), HostTime(123));
    h.frame(clock(10 * P, 10 * P, P)).unwrap();
    h.handle.unmount(WallTime(1), false).unwrap();
    assert!(matches!(h.mount.turn(BOUND).unwrap(), Turn::Ended));
    assert_eq!(h.mount.counts().not_reported, 0);
}

#[test]
fn an_event_refused_by_the_world_returns_its_reservation_once() {
    let mut h = Host::new();
    for _ in 0..MAX_INPUTS {
        h.admit(Input::Device {
            at: HostTime(1),
            event: E::PadButton { pad: 7, button: 1 },
        })
        .unwrap();
    }
    let refused = h
        .handle
        .input(Posted::Device {
            at: HostTime(9),
            event: E::Join(9),
        })
        .unwrap_err();
    assert!(refused.why.0.contains("input queue full"));
    assert!(matches!(
        refused.value,
        Posted::Device {
            event: E::Join(9),
            ..
        }
    ));
    h.frame(clock(0, 0, P)).unwrap();
    assert_eq!(h.trace.borrow().errors.len(), MAX_INPUTS);
    assert_eq!(h.mount.retained_stamps(), 0);
    h.handle.input(refused.value).unwrap();
}

row!(
    the_unread_record_is_replaced_and_its_wake_coalesces,
    seeded_reader_keeps_the_first_record,
    "newest record",
    |bad| {
        let mut h = Host::new();
        h.frame(clock(0, 0, P)).unwrap();
        let old = if bad { h.handle.take_record() } else { None };
        h.post(P, "set 11").unwrap();
        h.frame(clock(P, P, P)).unwrap();
        let latest = old.or_else(|| h.handle.take_record()).unwrap();
        assert_eq!(latest.text, value(11), "newest record");
        assert_eq!(
            h.trace
                .borrow()
                .log
                .iter()
                .filter(|v| **v == "record ready")
                .count(),
            1
        );
        assert!(h.handle.take_record().is_none());
        h.post(2 * P, "set 12").unwrap();
        h.frame(clock(2 * P, 2 * P, P)).unwrap();
        assert_eq!(
            h.handle.take_record().unwrap().sequence,
            latest.sequence + 1
        );
    }
);

row!(
    mounted_ticks_replay_with_one_wall_clock_absence,
    seeded_absence_uses_frame_time,
    "wall absence",
    |bad| {
        let (mut mount, mut handle, t) =
            script::open_fixture("{}", None, Format::Rgba8Unorm, true).unwrap();
        let mut frame = |n| {
            t.borrow_mut().now = n;
            t.borrow_mut().update = Some(clock(n, n, P));
            assert!(matches!(mount.turn(BOUND).unwrap(), Turn::Frame(_)));
        };
        frame(0);
        handle
            .input(Posted::Device {
                at: HostTime(P),
                event: E::Key {
                    code: 32,
                    down: true,
                },
            })
            .unwrap();
        frame(P);
        handle
            .input(Posted::Post {
                at: HostTime(2 * P),
                text: "set 8".into(),
            })
            .unwrap();
        handle.visible(false, WallTime(200 * P)).unwrap();
        handle.stop(WallTime(202 * P)).unwrap();
        handle.visible(true, WallTime(204 * P)).unwrap();
        handle
            .start(WallTime(if bad { 5 * P } else { 211 * P }))
            .unwrap();
        frame(2 * P);
        frame(4 * P);
        let t = t.borrow();
        assert_eq!(
            t.tape
                .iter()
                .filter_map(|tick| tick.away)
                .collect::<Vec<_>>(),
            [11 * P],
            "wall absence"
        );
        let mut replay = interim::Play {
            focused: true,
            ..Default::default()
        };
        for tick in &t.tape {
            tick.replay(&mut replay);
        }
        assert_eq!(t.play, replay);
        assert_eq!(t.play.value, Some(8));
    }
);

row!(
    each_mounted_stamp_reaches_its_tick_once,
    seeded_input_is_stamped_at_delivery,
    "placed stamps",
    |bad| {
        for k in [0, 1, 2, 3, 4] {
            let (mut mount, mut handle, t) =
                script::open_fixture("{}", None, Format::Rgba8Unorm, true).unwrap();
            let began = 6 * P;
            t.borrow_mut().update = Some(clock(began, began, P));
            mount.turn(BOUND).unwrap();
            let mut expected = vec![Vec::new(); k.max(1) as usize];
            for (id, s) in (0..=61).rev().chain([30, 30]).enumerate() {
                let at = s * P / 10;
                let offset = place(
                    HostTime(began),
                    100.try_into().unwrap(),
                    k.max(1),
                    HostTime(at),
                )
                .unwrap()
                .offset;
                expected[offset as usize - 1].push((at, id));
                handle
                    .input(Posted::Post {
                        at: HostTime(if bad { began } else { at }),
                        text: format!("set {id}").into(),
                    })
                    .unwrap();
            }
            t.borrow_mut().update = Some(clock(began, began + u64::from(k) * P, P));
            mount.turn(BOUND).unwrap();
            if k == 0 {
                assert!(t.borrow().tape.is_empty());
                t.borrow_mut().update = Some(clock(began, began + P, P));
                mount.turn(BOUND).unwrap();
            }
            for row in &mut expected {
                row.sort_by_key(|p| p.0);
            }
            let expected: Vec<Vec<_>> = expected
                .iter()
                .map(|r| r.iter().map(|p| p.1).collect())
                .collect();
            let actual: Vec<Vec<_>> = t
                .borrow()
                .tape
                .iter()
                .map(|tick| {
                    tick.inputs
                        .iter()
                        .map(|m| {
                            let Message::Post(text) = m else {
                                panic!("expected post")
                            };
                            text[4..].parse::<usize>().unwrap()
                        })
                        .collect()
                })
                .collect();
            assert_eq!(actual, expected, "placed stamps");
        }
    }
);

#[test]
fn a_commands_only_frame_keeps_its_inputs_for_the_next_shown_picture() {
    let mut h = Host::new();
    h.frame(clock(0, 0, P)).unwrap();
    h.trace.borrow_mut().commands_only = true;
    h.post(P, "set 1").unwrap();
    let (a, f) = h.frame(clock(P, P, P)).unwrap();
    assert_eq!(a.inputs.admitted, 1);
    assert!(f.picture().is_none());
    h.trace.borrow_mut().commands_only = false;
    h.frame(clock(2 * P, 2 * P, P)).unwrap();
    h.presented(h.drawable.unwrap(), HostTime(2 * P + 5));
    assert_eq!(h.measurements, [(HostTime(P), HostTime(2 * P + 5))]);
}

mod generated;

#[test]
fn cancellation_before_or_inside_the_constructor_is_silent() {
    for before in [true, false] {
        let (mut handle, notices) = channel::<E, ()>();
        if before {
            handle.unmount(WallTime(1), false).unwrap();
        }
        let make = |_: &str, _: Option<&[u8]>, _: WallTime| {
            assert!(!before, "a cancelled launch ran its constructor");
            handle.unmount(WallTime(2), false).unwrap();
            Err(Refusal("constructor refused".into()))
        };
        let opened = Mount::open(
            Forecast::new(1.try_into().unwrap()).unwrap(),
            Recorder::new(7, Capabilities(0)),
            notices,
            Launch {
                make,
                args: "{}",
                kept: None,
                at: WallTime(1),
                window: (),
                facts: facts(),
            },
        )
        .unwrap();
        assert!(opened.is_none());
    }
}

#[test]
fn a_loss_first_reported_by_detach_recovers_on_the_next_window() {
    let mut h = Host::new();
    h.frame(clock(0, 0, P)).unwrap();
    h.trace.borrow_mut().lose_at_end = true;
    assert_eq!(
        h.handle
            .end_window(WindowId(1), WallTime(1))
            .unwrap()
            .wait(Duration::ZERO),
        WindowEnd::TimedOut { first: true }
    );
    assert!(matches!(
        h.mount.turn(BOUND).unwrap(),
        Turn::Wait(Next::Rest)
    ));
    assert_eq!(h.trace.borrow().events, [Event::Hide, Event::Lose]);
    assert!(h.trace.borrow().log.contains(&"device dropped"));
    h.handle
        .window(WindowId(2), script::Window::default(), facts(), WallTime(2))
        .unwrap();
    h.frame(clock(P, P, P)).unwrap();
    assert_eq!(
        h.trace.borrow().events,
        [Event::Hide, Event::Lose, Event::Recover, Event::Show]
    );
}

#[test]
fn a_full_notice_queue_has_reserved_room_for_window_end_and_unmount() {
    let mut h = Host::new();
    let mut n = 0;
    while h.handle.pressure(Level::Nominal, Level::Fair).is_ok() {
        n += 1;
        assert!(n < 1024);
    }
    assert_eq!(
        h.handle
            .end_window(WindowId(1), WallTime(1))
            .unwrap()
            .wait(Duration::ZERO),
        WindowEnd::TimedOut { first: true }
    );
    h.handle.unmount(WallTime(2), false).unwrap();
    assert!(matches!(h.mount.turn(BOUND).unwrap(), Turn::Ended));
    assert!(h.trace.borrow().frames.is_empty());
}

#[test]
fn window_end_signals_an_executor_owned_wait() {
    let (signal, wait) = mpsc::sync_channel(1);
    let (handle, notices) = channel_with_wake(move || {
        let _ = signal.try_send(());
    });
    let (start, go) = mpsc::sync_channel(1);
    let trace = TraceRef::default();
    trace.borrow_mut().on_update = Some(Box::new(move |_| {
        start.send(()).unwrap();
        wait.recv_timeout(Duration::from_secs(60))
            .expect("end must signal the pacing wait");
    }));
    let mut mount = Mount::open(
        script::Script {
            format: Format::Rgba8Unorm,
            trace: trace.clone(),
            retained: None,
        },
        script::Observed::new(7, trace.clone()),
        notices,
        Launch {
            make: interim::ROW.make,
            args: "{}",
            at: WallTime(0),
            kept: None,
            window: script::Window::default(),
            facts: facts(),
        },
    )
    .unwrap()
    .unwrap();
    let worker = thread::spawn(move || {
        go.recv_timeout(Duration::from_secs(60)).unwrap();
        let result = handle
            .end_window(WindowId(1), WallTime(1))
            .unwrap()
            .wait(Duration::from_secs(60));
        (result, handle)
    });
    assert!(matches!(mount.turn(BOUND).unwrap(), Turn::Wait(Next::Rest)));
    let (result, _handle) = worker.join().unwrap();
    assert_eq!(result, WindowEnd::Completed);
    assert!(trace.borrow().frames.is_empty());
}

mod confirmation;
mod review;

// Stop at the next wait, after the update binding has been released.
fn continuous_update(h: Host, clock: FrameClock, elapsed: u64, resize: bool) -> TraceRef {
    let Host {
        mut mount,
        mut handle,
        trace,
        ..
    } = h;
    let during = trace.clone();
    trace.borrow_mut().update = Some(clock);
    trace.borrow_mut().on_frame = Some(Box::new(move || {
        if resize {
            let mut sized = facts();
            sized.points[0] = 96.;
            handle.size(WindowId(1), sized).unwrap();
        }
        let mut t = during.borrow_mut();
        t.now += elapsed;
        t.on_update = Some(Box::new(move |_| {
            handle.unmount(WallTime(1), false).unwrap()
        }));
    }));
    mount.run(BOUND).unwrap();
    trace
}

#[test]
fn continuous_startup_reuses_an_update_only_after_a_committed_upload() {
    for (hold, elapsed, repeats, expected) in
        [(true, 0, 0, 1), (false, P, 0, 1), (false, 0, 40, 32)]
    {
        let h = Host::mount(r#"{"uploads":2}"#, None, Format::Rgba8Unorm).unwrap();
        h.trace.borrow_mut().hold_commits = hold;
        h.trace.borrow_mut().repeat_writes = repeats;
        let trace = continuous_update(h, clock(0, 0, P), elapsed, false);
        let t = trace.borrow();
        assert_eq!(t.frames.len(), expected);
        assert_eq!(t.bindings_released, 1);
        if hold {
            assert_eq!(t.releases_at_rate, [1]);
        }
        assert_eq!(
            t.delivered
                .iter()
                .filter(|r| r.body == ReplyBody::Committed)
                .count(),
            if hold { 0 } else { expected }
        );
    }
}

#[test]
fn startup_yields_to_input_resize_and_an_early_display_target() {
    for (input, resize, elapsed) in [(true, false, 0), (false, true, 0), (false, false, P / 2)] {
        let mut h = Host::mount(r#"{"uploads":2}"#, None, Format::Rgba8Unorm).unwrap();
        if input {
            h.post(0, "inc").unwrap();
        }
        let trace = continuous_update(h, clock(0, P / 2, P), elapsed, resize);
        let t = trace.borrow();
        assert_eq!(t.frames.len(), 1);
        assert_eq!(t.bindings_released, 1);
        if resize {
            assert_eq!(t.sizes.last(), Some(&[192, 80]));
        }
    }
}

#[test]
fn continuous_uploads_after_a_picture_take_separate_updates() {
    let mut h = Host::new();
    assert!(h.frame(clock(0, 0, P)).unwrap().0.picture.is_some());
    h.trace.borrow_mut().repeat_writes = 2;
    let trace = continuous_update(h, clock(P, P, P), 0, false);
    let t = trace.borrow();
    assert_eq!(t.frames.len(), 2);
    assert_eq!(t.repeat_writes, 1);
    assert_eq!(t.bindings_released, 2);
}

fn assert_each_submission_committed(t: &script::Trace) {
    let commits = t
        .delivered
        .iter()
        .filter(|r| r.body == ReplyBody::Committed)
        .map(|r| (r.submission, r.generation));
    assert!(commits.eq(t
        .frames
        .iter()
        .map(|(id, generation, _)| (*id, *generation))));
}

#[test]
fn continuous_startup_presents_on_the_second_update() {
    let Host {
        mut mount,
        mut handle,
        trace,
        ..
    } = Host::mount(r#"{"uploads":2}"#, None, Format::Rgba8Unorm).unwrap();
    let next = trace.clone();
    trace.borrow_mut().update = Some(clock(0, 0, P));
    trace.borrow_mut().on_frame = Some(Box::new(move || {
        let after = next.clone();
        next.borrow_mut().on_update = Some(Box::new(move |_| {
            let mut t = after.borrow_mut();
            assert_eq!(t.bindings_released, 1);
            assert_eq!(t.frames.len(), 2);
            assert_each_submission_committed(&t);
            assert!(t.frames.iter().all(|(_, _, f)| f.picture().is_none()));
            t.update = Some(clock(P, P, P));
            t.on_update = Some(Box::new(move |_| {
                handle.unmount(WallTime(1), false).unwrap()
            }));
        }));
    }));
    mount.run(BOUND).unwrap();
    let t = trace.borrow();
    assert_eq!(t.bindings_released, 2);
    assert_eq!(t.frames.len(), 3);
    assert!(t.frames[2].2.picture().is_some());
    assert_each_submission_committed(&t);
}

#[test]
fn startup_forecast_uses_only_the_remaining_interval() {
    for (target, elapsed, expected) in [(P / 2, P / 2 - 1, 2), (P / 2, P / 2, 1), (3 * P, P, 1)] {
        let h = Host::mount(r#"{"uploads":2}"#, None, Format::Rgba8Unorm).unwrap();
        h.trace.borrow_mut().forecast = true;
        let trace = continuous_update(h, clock(P, target, P), elapsed, false);
        assert_eq!(trace.borrow().frames.len(), expected);
    }
}
