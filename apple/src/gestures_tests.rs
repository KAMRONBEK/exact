use super::*;

#[path = "../../layout/api/tests/support/allocations.rs"]
mod allocations;

#[cfg(exact_native)]
#[test]
fn a_pan_uses_the_authored_curve_for_edits_and_release() {
    use exact_scene::{Transform, TransitionTiming};
    let mut s = AppleGestureSession::new();
    s.register_dsl(5, "pan(x)").unwrap();
    let timing = TransitionTiming {
        duration: 0.6,
        ..Default::default()
    };
    let mut row = Transform {
        transitions: 1 | 4 | 128,
        translate_timing: timing,
        scale_timing: timing,
        rotate_timing: timing,
        ..Default::default()
    };
    let set = |session: &mut AppleGestureSession, row: &Transform| {
        assert!(unsafe {
            exact_gesture_set_transitions(core::ptr::from_mut(session).cast(), 5, row)
        });
    };
    let place = |x| Value::new(x, 0.);
    set(&mut s, &row);
    for (prop, value) in [
        (Property::Translate, place(120.)),
        (Property::Scale, Value::scalar(3.)),
        (Property::Rotate, Value::scalar(90.)),
    ] {
        assert!(s.observe_authored(5, prop, value, 0.));
    }
    let (pose, active) = s.sample_transform(5, 0.3);
    assert!(active);
    for (sample, expected) in pose.iter().zip([60., 0., 2., 45.]) {
        assert!((sample - expected).abs() < 0.001, "{pose:?}");
    }
    #[cfg(exact_motion_transaction)]
    {
        assert!(s.observe_authored(5, Property::Scale, Value::scalar(4.), 0.3));
        unsafe { exact_gesture_finish_style(core::ptr::from_mut(&mut s).cast(), 5, 1) };
        let (pose, active) = s.sample_transform(5, 0.45);
        assert!(active);
        assert_eq!(pose[2], 4.);
        assert!((pose[0] - 90.).abs() < 0.001);
        assert!(s.observe_authored(5, Property::Scale, Value::scalar(2.), 0.45));
        assert!((s.sample_transform(5, 0.75).0[2] - 3.).abs() < 0.001);
    }
    for (phase, x, time) in [
        (PointerPhase::Down, 0., 1.),
        (PointerPhase::Move, 20., 1.02),
        (PointerPhase::Move, 80., 1.04),
    ] {
        s.step_pointer(PointerSample::new(1, phase, x, 0., time), &[5])
            .unwrap();
    }
    assert!(!s.observe_authored(5, Property::Translate, place(40.), 1.05));
    assert_eq!(s.sample_transform(5, 1.1).0[0], 180.);
    s.step_pointer(PointerSample::new(1, PointerPhase::Up, 80., 0., 1.2), &[])
        .unwrap();
    let x = s.sample_transform(5, 1.5).0[0];
    assert!((x - 110.).abs() < 0.001, "{x}");
    row.scale_timing.curve = u32::MAX;
    set(&mut s, &row);
    assert_eq!(s.sample_transform(5, 1.5).0[0], 40.);
    s.observe_authored(5, Property::Translate, place(80.), 1.5);
    assert_eq!(s.sample_transform(5, 1.5).0[0], 80.);
}

#[test]
fn seeded_a_released_pan_returns_to_a_style_written_during_the_drag() {
    let mut s = AppleGestureSession::new();
    let place = |x| Value::new(x, 0.0);
    assert!(s.observe(5, Property::Translate, place(160.0), 0.0));
    s.register_dsl(5, "pan(x)").unwrap();
    let sample = |phase, x, time| PointerSample::new(1, phase, x, 0.0, time);
    s.step_pointer(sample(PointerPhase::Down, 0.0, 0.0), &[5])
        .unwrap();
    for (x, time) in [(20.0, 0.02), (80.0, 0.04)] {
        s.step_pointer(sample(PointerPhase::Move, x, time), &[])
            .unwrap();
    }
    assert!(!s.observe_authored(5, Property::Translate, place(40.0), 0.05));
    assert_eq!(s.sample_transform(5, 0.06).0[0], 220.0);
    s.step_pointer(sample(PointerPhase::Up, 80.0, 0.2), &[])
        .unwrap();
    let (moving, active) = s.sample_transform(5, 0.25);
    assert!(active && moving[0] > 40.0 && moving[0] < 220.0);
    let (settled, active) = s.sample_transform(5, 5.0);
    assert_eq!((settled[0], active), (40.0, false));
}

#[test]
fn a_photo_can_measure_touches_on_taps_and_holds_but_not_an_independent_drag() {
    for (dsl, photo, press_only) in [
        ("tap()", false, true),
        ("tap(taps=2)", false, true),
        ("long-press(duration=0.4)", false, true),
        ("long-press(); tap()", false, true),
        ("tap(taps=2); photo-transform()", true, false),
        ("long-press(); pan(x)", false, false),
        ("invalid()", false, false),
    ] {
        unsafe {
            let raw = exact_gesture_session_create();
            let result = exact_gesture_register_dsl(raw, 1, dsl.as_ptr(), dsl.len());
            exact_gesture_session_free(raw);
            assert_eq!(result.primary == 0, dsl == "invalid()", "{dsl}");
            assert_eq!(
                (result.photo, result.press_only),
                (photo, press_only),
                "{dsl}"
            );
        }
    }
}

#[test]
fn seeded_double_tap_reads_the_handling_nodes_last_lift() {
    let mut s = AppleGestureSession::new();
    s.register_dsl(5, "tap(taps=2)").unwrap();
    for (time, x) in [(0., 99_f64), (0.1, 100.)] {
        let lift = [7, 0, 0, 5, x.to_bits(), 42.5_f64.to_bits()];
        let down = PointerSample::new(1, PointerPhase::Down, -30., 2., time);
        let up = PointerSample::new(1, PointerPhase::Up, -29., 2., time + 0.03);
        s.step_pointer(down, &[7, 5]).unwrap();
        s.step_pointer(up, &lift).unwrap();
    }
    let commits = s.take_commits();
    assert_eq!(commits.len(), 1);
    assert_eq!(
        (commits[0].node, commits[0].format_payload()),
        (5, "100,42.5".into())
    );
}

#[test]
fn recycled_photo_starts_at_identity_and_only_live_releases_are_delivered() {
    let mut session = AppleGestureSession::new();
    let dsl = "photo-transform(min-scale=0.6, max-scale=3.0)";
    for (node, start) in [(41, 0.0), (42, 1.0)] {
        session.register_dsl(node, dsl).unwrap();
        for (id, phase, x, time) in [
            (1, PointerPhase::Down, -40., 0.),
            (2, PointerPhase::Down, 40., 0.005),
            (1, PointerPhase::Move, -70., 0.03),
            (2, PointerPhase::Move, 90., 0.035),
            (1, PointerPhase::Up, -70., 0.05),
            (2, PointerPhase::Up, 90., 0.055),
        ] {
            session
                .step_pointer(PointerSample::new(id, phase, x, 0., start + time), &[node])
                .unwrap();
        }
    }
    assert_eq!(
        session
            .pending_commits
            .iter()
            .map(|event| event.node)
            .collect::<Vec<_>>(),
        [41, 42]
    );
    session.detach_node(41);
    session.register_dsl(41, dsl).unwrap();
    let (replacement, _) = session.sample_transform(41, 2.);
    assert_eq!(&replacement[..3], &[0., 0., 1.]);
    let commits = session.take_commits();
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].node, 42);
    assert!(
        matches!(commits[0].kind, GestureCommitKind::TransformRelease { scale, .. } if scale > 1.)
    );
}

#[test]
fn seeded_apple_hybrid_scroll_arbitration_and_haptics() {
    // 1. Session-scoped isolation + DSL registration + UIKit scroll delegate bitmask.
    let mut s = AppleGestureSession::new();
    assert!(s.observe(10, Property::Translate, Value::new(0.0, 0.0), 0.0));
    let pids = s
        .register_dsl(
            10,
            "detents(translate, 0, 300, 600, resistance=0.2, scroll=yield)",
        )
        .expect("register detent DSL");
    assert_eq!(pids.len(), 1);
    // GestureId(1) is a vertical pan with ScrollPolicy::YieldToScroll:
    // overlapping vertical UIScrollView -> require_scroll_failure; orthogonal horizontal -> 0.
    assert_eq!(
        s.scroll_arbitration(GestureId(1), ScrollAxes::Vertical),
        SCROLL_REQUIRE_FAILURE
    );
    assert_eq!(
        s.scroll_arbitration(GestureId(1), ScrollAxes::Horizontal),
        0
    );

    // 2. Drive through Began -> Changed crossing detent 300 -> Ended with detent commit + haptic!
    let st_down = s
        .step_pointer(
            PointerSample::new(1, PointerPhase::Down, 50.0, 0.0, 0.0),
            &[10],
        )
        .unwrap();
    assert_eq!(st_down, BRIDGE_STATE_POSSIBLE);
    let st_began = s
        .step_pointer(
            PointerSample::new(1, PointerPhase::Move, 50.0, 10.0, 0.01),
            &[],
        )
        .unwrap();
    assert_eq!(st_began, BRIDGE_STATE_BEGAN);
    let st_ch = s
        .step_pointer(
            PointerSample::new(1, PointerPhase::Move, 50.0, 320.0, 0.05),
            &[],
        )
        .unwrap();
    assert_eq!(st_ch, BRIDGE_STATE_CHANGED);
    let haptics = s.take_haptics();
    assert_eq!(haptics.len(), 1);
    assert_eq!(haptics[0].kind, HapticKind::Selection);
    assert!(s.take_haptics().is_empty(), "take_haptics drains once");
    let st_end = s
        .step_pointer(
            PointerSample::new(1, PointerPhase::Up, 50.0, 320.0, 0.08),
            &[],
        )
        .unwrap();
    assert_eq!(st_end, BRIDGE_STATE_ENDED);
    // Spring animates after release (active == true) and settles cleanly at detent 600.0!
    let (mid, mid_active) = s.sample_transform(10, 0.12);
    assert!(
        mid_active,
        "spring should still be active right after release"
    );
    assert!(mid[1] > 300.0 && mid[1] <= 650.0, "mid ty = {}", mid[1]);
    let (settled, still_active) = s.sample_transform(10, 2.0);
    assert!(!still_active, "spring should settle cleanly by 2.0s");
    assert!(
        (settled[1] - 600.0).abs() < 1e-3,
        "settled ty = {}",
        settled[1]
    );
    // Commit action queued once on release (DetentRelease -> 600.0) and drained once.
    let commits = s.take_commits();
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].node, 10);
    assert!(matches!(
        commits[0].kind,
        GestureCommitKind::DetentRelease { target, .. } if (target - 600.0).abs() < 1e-6
    ));
    assert!(s.take_commits().is_empty());
    // Two-way sync: writing back the same detent (600) is an idempotent no-op;
    // resetting via "Close" (0.0) wakes the spring smoothly back to 0!
    assert!(!s.observe_authored(10, Property::Translate, Value::new(0.0, 600.0), 2.0));
    assert!(s.observe_authored(10, Property::Translate, Value::new(0.0, 0.0), 2.0));
    let (closing, active) = s.sample_transform(10, 2.05);
    assert!(active && closing[1] < 590.0 && closing[1] > 10.0);
    let (closed, still) = s.sample_transform(10, 4.0);
    assert!(!still && closed[1].abs() < 1e-2);

    // 3. C-ABI round-trip smoke test (create -> register_dsl -> sample_transform -> free).
    unsafe {
        let raw = exact_gesture_session_create();
        assert!(!raw.is_null());
        let dsl = b"swipe(right, knee=64, scroll=block)";
        let swipe = exact_gesture_register_dsl(raw, 20, dsl.as_ptr(), dsl.len());
        let pid = swipe.primary;
        assert!(!swipe.handoff && !swipe.photo && !swipe.press_only);
        assert!(pid > 0);
        let mut out = [0.0f64; 6];
        assert!(!exact_gesture_sample_transform(
            raw,
            20,
            0.0,
            out.as_mut_ptr()
        ));
        assert_eq!(&out[..5], &[0.0, 0.0, 1.0, 0.0, 1.0]);
        assert!(
            out[5].is_nan(),
            "non-height gesture must leave height slot NaN"
        );
        for (code, x, y) in [(0, 12., -3.), (1, 1.5, 0.), (2, 7., 0.), (3, 0.4, 0.)] {
            assert!(exact_gesture_observe_style(raw, 24, code, x, y, 0.));
        }
        assert!(!exact_gesture_observe_style(raw, 24, 5, 1., 0., 0.));
        exact_gesture_sample_transform(raw, 24, 0., out.as_mut_ptr());
        assert_eq!(&out[..5], &[12., -3., 1.5, 7., 0.4]);
        assert!(out[5].is_nan());
        // Height-drag program observes Property::Height and springs out[5].
        let drawer = b"height-drag(min=0, max=160, detents=0 64 160)";
        let drawer_gid = exact_gesture_register_dsl(raw, 23, drawer.as_ptr(), drawer.len()).primary;
        assert!(drawer_gid > 0);
        assert!(exact_gesture_observe_style(raw, 23, 4, 64.0, 0.0, 0.0));
        assert!(exact_gesture_observe_style(raw, 23, 4, 160.0, 0.0, 0.0));
        assert!(exact_gesture_sample_transform(
            raw,
            23,
            0.06,
            out.as_mut_ptr()
        ));
        assert!(
            out[5] > 64.0 && out[5] < 160.0,
            "expected mid-spring height, got {}",
            out[5]
        );
        assert!(!exact_gesture_sample_transform(
            raw,
            23,
            2.0,
            out.as_mut_ptr()
        ));
        assert!(
            (out[5] - 160.0).abs() < 0.5,
            "expected settled height 160, got {}",
            out[5]
        );
        assert!(exact_gesture_observe_style(raw, 23, 4, 0.0, 0.0, 2.0));
        assert!(!exact_gesture_sample_transform(
            raw,
            23,
            4.0,
            out.as_mut_ptr()
        ));
        assert_eq!(out[5], 0.0);
        exact_gesture_detach_node(raw, 23);
        assert_eq!(
            exact_gesture_scroll_arbitration(raw, pid, 2),
            SCROLL_BLOCK_INTERCEPT
        );
        // Multi-node shared session: photo-transform (3 GestureIds) + scroll=handoff detent sheet.
        let photo = b"photo-transform(min-scale=0.6, max-scale=3.0)";
        let photo = exact_gesture_register_dsl(raw, 21, photo.as_ptr(), photo.len());
        assert!(photo.photo && !photo.press_only);
        let photo_gid = photo.primary;
        assert!(photo_gid > pid);
        let sheet = b"detents(translate, -240, -120, 0, resistance=0.2, scroll=handoff)";
        let sheet = exact_gesture_register_dsl(raw, 22, sheet.as_ptr(), sheet.len());
        let sheet_gid = sheet.primary;
        assert!(
            sheet_gid >= photo_gid + 3,
            "shared session returns real primary GestureId, not ProgramId"
        );
        assert_eq!(
            exact_gesture_scroll_arbitration(raw, sheet_gid, 2),
            SCROLL_ALLOW_SIMULTANEOUS
        );
        assert!(sheet.handoff);
        assert_eq!(sheet.minimum, -240.0);
        assert_eq!(exact_gesture_next_deadline(raw), -1.0);
        exact_gesture_detach_node(raw, 20);
        exact_gesture_detach_node(raw, 21);
        exact_gesture_detach_node(raw, 22);
        exact_gesture_session_free(raw);
    }
}

#[test]
fn reorder_axis_ignores_strip_flags_in_a_vertical_product() {
    let slot = |logical_index, y| ReorderSlot {
        logical_index,
        y,
        height: 60.,
        key: String::new(),
        row_node: 0,
        selected: false,
    };
    let rows = [slot(0, 0.), slot(4, 320.), slot(5, 388.)];
    assert_eq!(
        reorder_axis::<false>(24, &rows),
        (ReorderAxis::Vertical, 0.)
    );
    assert_eq!(
        reorder_axis::<true>(24, &rows),
        (ReorderAxis::HorizontalRtl, 8.)
    );
    assert_eq!(
        reorder_axis::<true>(8, &rows[..2]),
        (ReorderAxis::Horizontal, 0.)
    );
}

#[test]
fn seeded_apple_reorder_c_abi_drag_commit_and_a11y() {
    extern "C" fn collect_commit(
        ctx: *mut c_void,
        node: u64,
        wire_kind: u32,
        ptr: *const u8,
        len: usize,
    ) {
        let out = unsafe { &mut *ctx.cast::<Vec<(u64, u32, String)>>() };
        let s = if len == 0 {
            String::new()
        } else {
            String::from_utf8_lossy(unsafe { core::slice::from_raw_parts(ptr, len) }).into_owned()
        };
        out.push((node, wire_kind, s));
    }
    extern "C" fn collect_offset(ctx: *mut c_void, row: u64, _dx: f64, dy: f64) {
        let out = unsafe { &mut *ctx.cast::<Vec<(u64, f64)>>() };
        out.push((row, dy));
    }
    unsafe {
        let raw = exact_gesture_session_create();
        {
            let s = &mut *raw.cast::<AppleGestureSession>();
            let lists = vec![ReorderListDesc {
                list_node: 100,
                list_id: "tasks".into(),
                group: None,
                document_x: 0.,
                top_clip: 0.,
                first_y: 0.,
                viewport_origin: [0.0, 100.0],
                viewport_size: [320.0, 200.0],
                scroll_y: 0.0,
                max_scroll_y: 600.0,
                content_extent: 800.0,
                total_count: 16,
                slots: ('a'..='p')
                    .enumerate()
                    .map(|(i, key)| ReorderSlot {
                        row_node: 101 + i as u64,
                        logical_index: i,
                        key: key.to_string(),
                        y: i as f64 * 50.0,
                        height: 50.0,
                        selected: false,
                    })
                    .collect(),
                several: false,
                ..Default::default()
            }];
            let handles = (101..=116)
                .map(|row_node| ReorderHandleDesc {
                    handle_node: row_node + 100,
                    row_node,
                    list_node: 100,
                    disabled: false,
                })
                .collect();
            let evs = s
                .runtime
                .reorder_mut()
                .sync_lists(lists, handles, &mut s.engine, 0.0);
            s.record_events(evs);
            assert!(!s.runtime.reorder().is_active());
        }

        let step = |pointer, phase, y, time| {
            exact_gesture_reorder_step_pointer(
                raw,
                pointer,
                phase,
                20.,
                y,
                time,
                &201,
                usize::from(phase == 0),
                core::ptr::null_mut(),
                None,
            )
        };
        assert_eq!(step(1, 0, 125., 0.), 2);
        assert_eq!(step(1, 6, 132., 0.01), 2, "small drift stays armed");
        assert_eq!(step(1, 6, 133., 0.02), 0, "a swipe leaves the row in place");

        // Drag row 101 ("a", y=0..50 in list at y=100 -> root y=125) past row 102 ("b").
        assert_eq!(step(2, 0, 125., 0.03), 2);
        assert_eq!(
            step(1, 7, 125., 0.04),
            2,
            "the previous hold cannot lift this grip"
        );
        assert_eq!(step(2, 7, 125., 0.04), 7, "a stationary hold lifts");
        assert_eq!(step(2, 1, 190., 0.05), 7, "the held row follows the drag");

        let mut nodes = [0u64; 4];
        let mut vals = [0.0f64; 9];
        assert!(exact_gesture_reorder_lifted(
            raw,
            0.05,
            nodes.as_mut_ptr(),
            vals.as_mut_ptr()
        ));
        assert_eq!(nodes[0], 101);
        assert_eq!(nodes[2], 101);
        assert!((vals[5] - 65.0).abs() < 1e-3);

        let refresh = |height: f64, offset: f64, maximum: f64, now: f64| {
            extern "C" fn query(ctx: *mut c_void, id: u32, out: *mut f64) -> bool {
                unsafe { core::ptr::copy_nonoverlapping(ctx.cast::<f64>(), out, 9) };
                id == 100
            }
            let mut geometry = [0., 100., 320., height, offset, maximum, 800., 0., 0.];
            exact_gesture_reorder_refresh(
                raw,
                now,
                u64::MAX,
                geometry.as_mut_ptr().cast(),
                Some(query),
            )
        };
        let hint = || {
            (*raw.cast::<AppleGestureSession>())
                .runtime
                .reorder()
                .autoscroll_hint()
        };
        assert!(hint().is_none());
        assert!(refresh(105., 0., 600., 0.06));
        assert!(
            hint().is_some(),
            "the adjusted lower edge reached the finger"
        );
        assert!(refresh(105., 12., 12., 0.07));
        assert!(hint().is_none(), "the new maximum stops autoscroll");

        assert!(refresh(200., 12., 500., 0.08));
        assert!((*raw.cast::<AppleGestureSession>()).engine.now() < 1.0);

        let mut offsets: Vec<(u64, f64)> = Vec::new();
        assert!(exact_gesture_reorder_sibling_offsets(
            raw,
            0.15,
            (&raw mut offsets).cast(),
            Some(collect_offset),
        ));
        assert!(offsets.iter().any(|&(r, dy)| r == 102 && dy < -1.0));

        (*raw.cast::<AppleGestureSession>())
            .pending_haptics
            .reserve(64);
        let mut cues = [0; 8];
        let take = |buf: &mut [u32]| exact_gesture_take_haptics(raw, buf.as_mut_ptr(), buf.len());
        assert_eq!(take(&mut cues), 2);
        assert_eq!(&cues[..2], &[2, 0]);
        assert!(
            (*raw.cast::<AppleGestureSession>())
                .pending_haptics
                .capacity()
                <= 16
        );
        // Cross ten gaps without another pointer event, then release the row.
        for step in 1..=10 {
            let n = f64::from(step);
            assert!(refresh(200., n * 50., 600., 0.15 + n * 0.01));
        }
        step(2, 2, 190., 0.26);
        assert_eq!(take(&mut []), 0);
        assert_eq!(take(&mut cues), 8);
        assert_eq!(cues, [0; 8]);
        assert_eq!(take(&mut cues), 3);
        assert_eq!(&cues[..3], &[0, 0, 3]);
        assert_eq!(take(&mut cues), 0);
        let mut commits: Vec<(u64, u32, String)> = Vec::new();
        let count =
            exact_gesture_take_commits(raw, (&raw mut commits).cast(), Some(collect_commit));
        assert_eq!(count, 1);
        assert_eq!(commits[0].0, 100);
        assert_eq!(commits[0].1, 17);
        assert_eq!(commits[0].2, r#"["a","m","tasks","tasks"]"#);

        // Reject hold settles cleanly to idle when lifted() advances past spring duration.
        exact_gesture_reorder_reject_hold(raw, 0.30);
        assert!(
            !exact_gesture_reorder_lifted(raw, 2.0, nodes.as_mut_ptr(), vals.as_mut_ptr()),
            "settling overlay must retire to idle once spring settles"
        );
        let avail = exact_gesture_reorder_available_actions(raw, 202, core::ptr::null_mut(), None);
        assert_eq!(avail, 0b11, "middle row can move both up and down");
        assert!(exact_gesture_reorder_step_action(raw, 202, 0, 0, 2.1));
        commits.clear();
        assert_eq!(
            exact_gesture_take_commits(raw, (&raw mut commits).cast(), Some(collect_commit)),
            1
        );
        assert_eq!(commits[0].2, r#"["b","a","tasks","tasks"]"#);

        exact_gesture_session_free(raw);
    }
}

#[test]
fn numeric_releases_match_the_wire_format_and_never_emit_a_partial_tuple() {
    use GestureCommitKind::*;
    for kind in [
        PanRelease {
            vx: -0.5,
            vy: 2.,
            dx: 40.,
            dy: -146.25,
            clause: 1,
        },
        HeightRelease {
            height: 64.,
            velocity: -7.,
        },
        DetentRelease {
            target: -120.,
            velocity: 0.,
        },
        TransformRelease {
            x: 1.,
            y: 2.,
            scale: 3.,
            vx: -4.,
            vy: 5.,
            vscale: -0.125,
        },
        PanRelease {
            vx: f64::MAX,
            vy: 0.,
            dx: 0.,
            dy: 0.,
            clause: 0,
        },
    ] {
        let expected = kind.format_payload();
        let mut received = None;
        let sent = with_commit_payload(&kind, |bytes| received = Some(bytes.to_vec()));
        assert_eq!(sent, expected.len() <= 256);
        assert_eq!(received.as_deref(), sent.then_some(expected.as_bytes()));
    }
}

#[test]
fn reorder_releases_lend_one_complete_payload_without_allocating() {
    use exact_motion::gesture::{ReorderDropCommit, REORDER_DROP_MAX_PAYLOAD_BYTES};
    let escaped = r#"["é\"\\\b\f\n\r\t\u0001",null,"L","L"]"#;
    for extra in [0, 1] {
        let pad = "a".repeat(REORDER_DROP_MAX_PAYLOAD_BYTES - escaped.len() + extra);
        let kind = GestureCommitKind::ReorderDrop(Box::new(ReorderDropCommit {
            copy: false,
            item_key: format!("{pad}é\"\\\u{08}\u{0c}\n\r\t\u{01}"),
            before_key: None,
            from_list_id: "L".into(),
            to_list_id: "L".into(),
        }));
        let expected = escaped.replace('é', &format!("{pad}é"));
        let mut received = false;
        let (sent, count, bytes, _) = allocations::measure(|| {
            with_commit_payload(&kind, |payload| {
                assert_eq!(payload, expected.as_bytes());
                received = true;
            })
        });
        assert_eq!((sent, received), (extra == 0, extra == 0));
        assert_eq!(count, 0, "allocated {bytes} bytes");
    }
}

#[test]
fn reduced_motion_keeps_swipe_tracking_and_commits_but_finishes_the_return() {
    use PointerPhase::*;
    for (distance, explicit, end, commits, target) in [
        (40., false, Up, vec![], 0.),
        (90., false, Up, vec![9], 0.),
        (-90., true, Up, vec![10], -110.),
        (90., true, Cancel, vec![], 0.),
    ] {
        let dsl = if explicit {
            "swipe(both, knee=64, follow=both, commit=110)"
        } else {
            "swipe(both, knee=64, follow=both)"
        };
        let mut normal = AppleGestureSession::new();
        let mut reduced = AppleGestureSession::new();
        let still = |s: &mut AppleGestureSession, value| unsafe {
            exact_gesture_set_still(std::ptr::from_mut(s).cast(), value)
        };
        for (session, reduce) in [(&mut reduced, true), (&mut normal, false)] {
            session.register_dsl(1, dsl).unwrap();
            let step = |s: &mut AppleGestureSession, phase, dx, dy, t| {
                s.step_pointer(PointerSample::new(1, phase, dx, dy, t), &[1])
                    .unwrap();
            };
            let slop = f64::signum(distance) * 12.;
            step(session, Down, 0., 0., 0.);
            step(session, Move, slop, 0., 0.01);
            step(session, Move, slop * 2., 0., 0.02);
            if reduce {
                still(session, true);
            }
            let x = distance + slop;
            step(session, Move, x, -120., 0.03);
            let pose = session.sample_transform(1, 0.03).0;
            assert_eq!(pose[1], -120.);
            let held = pose[0];
            if distance == 40. {
                assert_eq!(held, 40.);
            } else {
                assert!(held.abs() > 64. && held.abs() < 90.);
            }
            step(session, end, x, -120., 0.031);
            assert_eq!(
                session
                    .take_commits()
                    .iter()
                    .map(GestureCommit::wire_id)
                    .collect::<Vec<_>>(),
                commits
            );
        }
        assert!(normal.sample_transform(1, 0.04).1);
        still(&mut normal, true);
        for session in [&mut reduced, &mut normal] {
            let (pose, active) = session.sample_transform(1, 0.04);
            assert_eq!((pose[0], pose[1], active), (target, 0., false));
            still(session, false);
            assert!(!session.sample_transform(1, 0.05).1);
            assert!(session.take_commits().is_empty());
        }
    }
}

#[test]
fn the_bridge_reports_that_a_drag_takes_the_press() {
    let mut session = AppleGestureSession::new();
    session
        .register_dsl(1, "detents(translate, 0, 120)")
        .unwrap();
    let raw = std::ptr::from_mut(&mut session).cast();
    let inf = f64::INFINITY;
    let step = |phase, y, t| unsafe {
        exact_gesture_step_pointer(raw, 1, phase, 0., y, t, inf, inf, &1, 1)
    };
    assert_eq!(step(0, 0., 0.), BRIDGE_STATE_POSSIBLE);
    assert_eq!(step(1, 6., 1.), BRIDGE_STATE_BEGAN);
    assert_eq!(step(1, 10., 2.), BRIDGE_STATE_CHANGED | BRIDGE_TAKES_PRESS);
    // A step that fails still ends its contact, so the next one starts from its own point.
    step(2, f64::NAN, 3.);
    assert_eq!(step(3, 10., 4.) & BRIDGE_TAKES_PRESS, 0);
    step(0, 100., 5.);
    assert_eq!(step(1, 106., 6.) & BRIDGE_TAKES_PRESS, 0);
}

#[test]
fn a_scroll_view_stops_waiting_when_the_press_in_a_photo_fails() {
    let mut session = AppleGestureSession::new();
    let photo = "photo-transform(min-scale=0.5, max-scale=3, scroll=yield)";
    session.register_dsl(1, photo).unwrap();
    session
        .register_dsl(2, "long-press(duration=0.4); tap()")
        .unwrap();
    let raw = std::ptr::from_mut(&mut session).cast();
    let failed = |node| unsafe { exact_gesture_node_failed(raw, node) };
    let step = |id, phase, x, at| unsafe {
        let hit = if phase == 0 { &[2, 1][..] } else { &[] };
        let edge = f64::INFINITY;
        exact_gesture_step_pointer(
            raw,
            id,
            phase,
            x,
            0.0,
            at,
            edge,
            edge,
            hit.as_ptr(),
            hit.len(),
        );
    };
    step(1, 0, 0.0, 0.0);
    step(1, 1, 2.0, 0.1);
    assert!(!failed(2), "the press can still begin");
    step(1, 1, 40.0, 0.2);
    assert!(failed(2) && !failed(1));
    step(1, 2, 40.0, 0.3);
    // A hold that has begun keeps the scroll view still.
    step(2, 0, 0.0, 1.0);
    unsafe { exact_gesture_advance(raw, 1.5) };
    step(2, 1, 40.0, 1.6);
    assert!(!failed(2));
}

#[test]
fn swipe_cues_cross_the_apple_bridge_in_both_directions() {
    for sign in [-1., 1.] {
        for (option, back, expected) in [
            (
                "",
                true,
                if SWIPE_DEFAULT == SwipeHaptic::None {
                    &[][..]
                } else {
                    &[3][..]
                },
            ),
            (", haptic=outward", true, &[3]),
            (", haptic=both", true, &[1, 1]),
            (", haptic=none", false, &[]),
        ] {
            let mut s = AppleGestureSession::new();
            s.register_dsl(5, &format!("swipe(both, knee=64{option})"))
                .unwrap();
            let mut time = 0.;
            let mut step = |phase, x| {
                time += 0.1;
                s.step_pointer(PointerSample::new(1, phase, sign * x, 0., time), &[5])
                    .unwrap();
            };
            step(PointerPhase::Down, 0.);
            // The first five points clear recognition slop.
            step(PointerPhase::Move, 5.);
            if back {
                for x in [64., 63., 65., 62., 90., 30.] {
                    step(PointerPhase::Move, x + 5.);
                }
                step(PointerPhase::Up, 35.);
            } else {
                step(PointerPhase::Move, 95.);
                step(PointerPhase::Up, 95.);
            }
            let mut cues = [0; 8];
            let n = unsafe {
                exact_gesture_take_haptics((&raw mut s).cast(), cues.as_mut_ptr(), cues.len())
            };
            assert_eq!(&cues[..n], expected, "{sign} {option}");
            assert_eq!(s.take_commits().len(), usize::from(!back));
        }
    }
}

#[test]
fn retuning_a_held_swipe_keeps_its_pose_crossings_and_release() {
    let both = "swipe(both, knee=64, haptic=both)";
    let none = "swipe(both, knee=64, haptic=none)";
    let mut s = AppleGestureSession::new();
    s.register_dsl(7, both).unwrap();
    let retune = |s: &mut AppleGestureSession, from: &str, to: &str| unsafe {
        exact_gesture_retune(
            (s as *mut AppleGestureSession).cast(),
            7,
            from.as_ptr(),
            from.len(),
            to.as_ptr(),
            to.len(),
        )
    };
    let mut t = 0.;
    let mut step = |s: &mut AppleGestureSession, phase, x| {
        t += 0.1;
        s.step_pointer(PointerSample::new(1, phase, x, 0., t), &[7])
            .unwrap();
        s.take_haptics()
            .into_iter()
            .map(|c| c.kind)
            .collect::<Vec<_>>()
    };
    use PointerPhase::{Down, Move, Up};
    step(&mut s, Down, 0.);
    step(&mut s, Move, 5.);
    step(&mut s, Move, 35.);
    assert!(retune(&mut s, both, none));
    assert!(step(&mut s, Move, 95.).is_empty());
    let held = s.sample_transform(7, 0.4).0[0];
    assert!(held > 64.);
    assert!(retune(&mut s, none, both));
    assert_eq!(s.sample_transform(7, 0.4).0[0], held);
    assert!(step(&mut s, Move, 95.).is_empty());
    assert_eq!(step(&mut s, Move, 35.), [HapticKind::ImpactLight]);
    assert_eq!(step(&mut s, Move, 95.), [HapticKind::ImpactLight]);
    let far = "swipe(both, knee=100)";
    assert!(retune(&mut s, both, far));
    assert_eq!(s.sample_transform(7, 0.7).0[0], held);
    assert!(step(&mut s, Move, 100.).is_empty());
    assert_eq!(s.sample_transform(7, 0.8).0[0], held + 5.);
    assert!(!retune(&mut s, far, "swipe(left)"));
    assert!(retune(&mut s, far, none));
    assert!(step(&mut s, Up, 100.).is_empty());
    let commits = s.take_commits();
    assert_eq!(commits.len(), 1);
    assert!(matches!(commits[0].kind, GestureCommitKind::SwipeRight));
}

#[test]
fn omitted_swipe_cues_use_the_host_default_on_registration_and_retune() {
    let omitted = "swipe(both, knee=64)";
    let both = "swipe(both, knee=64, haptic=both)";
    for default in [SwipeHaptic::None, SwipeHaptic::Outward] {
        for initial in [omitted, both] {
            let mut s = AppleGestureSession::new();
            s.runtime
                .register_host_with_default(&mut s.engine, 5, initial, default)
                .unwrap();
            if initial != omitted {
                assert!(s.runtime.retune_with_default(5, initial, omitted, default));
            }
            use PointerPhase::{Down, Move, Up};
            for (i, (phase, x)) in [(Down, 0.), (Move, 5.), (Move, 95.), (Move, 35.), (Up, 35.)]
                .into_iter()
                .enumerate()
            {
                s.step_pointer(PointerSample::new(1, phase, x, 0., i as f64 * 0.1), &[5])
                    .unwrap();
            }
            let mut cues = [0; 3];
            let n = unsafe {
                exact_gesture_take_haptics((&raw mut s).cast(), cues.as_mut_ptr(), cues.len())
            };
            let expected: &[u32] = if default == SwipeHaptic::Outward {
                &[3]
            } else {
                &[]
            };
            assert_eq!(&cues[..n], expected, "{initial} {default:?}");
        }
    }
}

#[cfg(exact_motion_results)]
#[test]
fn a_spring_reports_rest_while_another_channel_is_still_moving() {
    let mut session = AppleGestureSession::new();
    session.register_dsl(5, "pan(x)").unwrap();
    let raw = core::ptr::from_mut(&mut session).cast();
    let moving = |channel| unsafe { exact_gesture_style_active(raw, 5, channel) };
    assert!(session.observe_authored(5, Property::Translate, Value::new(2., 0.), 0.));
    assert!(moving(0));
    assert!(!moving(1));
    let mut now = 0.1;
    session.sample_transform(5, now);
    assert!(moving(0));
    assert!(session.observe_authored(5, Property::Scale, Value::scalar(3.), now));
    while moving(0) && now < 5. {
        now += 1. / 120.;
        session.sample_transform(5, now);
    }
    assert!(now < 5.);
    assert!(!moving(0));
    assert!(moving(1));
}

#[test]
fn a_grid_measures_scrolled_boxes_and_moves_a_sibling_across_the_break() {
    use crate::{ExactReorderRow, ExactReorderRowEmit};
    unsafe extern "C" fn visit(
        _: *const c_void,
        ctx: *mut c_void,
        emit: Option<ExactReorderRowEmit>,
    ) {
        let emit = emit.unwrap();
        let list = ExactReorderRow {
            node: 10,
            flags: 4,
            index: 6,
            id_len: 5,
            ..Default::default()
        };
        emit(ctx, &list, b"tiles".as_ptr(), 5);
        for index in 0..6 {
            let node = 100 + index;
            let row = ExactReorderRow {
                node,
                role: 1,
                parent_list: 10,
                row_node: node,
                index,
                row_height: 100.,
                ..Default::default()
            };
            emit(ctx, &row, b"abcdef"[index as usize..].as_ptr(), 1);
            let grip = ExactReorderRow {
                node: 200 + index,
                role: 2,
                ..row
            };
            emit(ctx, &grip, core::ptr::null(), 0);
        }
    }
    extern "C" fn measure(_: *mut c_void, id: u32, out: *mut f64) -> bool {
        let rect = if id == 10 {
            [20., 40., 340., 300., 150., 400., 700., 20., -170.]
        } else {
            let i = id - 100;
            [
                30. + 108. * f64::from(i % 3),
                60. + 108. * f64::from(i / 3),
                100.,
                100.,
                0.,
                0.,
                0.,
                0.,
                0.,
            ]
        };
        unsafe { out.copy_from_nonoverlapping(rect.as_ptr(), 9) };
        true
    }
    extern "C" fn shift(ctx: *mut c_void, row: u64, x: f64, y: f64) {
        if row == 103 {
            unsafe { *ctx.cast::<[f64; 2]>() = [x, y] };
        }
    }
    unsafe {
        let raw = exact_gesture_session_create();
        let null = core::ptr::null_mut();
        exact_gesture_set_still(raw, true);
        exact_gesture_reorder_sync_snapshot(raw, raw, Some(visit), 0., null, Some(measure), None);
        let step = |phase, x, y, t| {
            exact_gesture_reorder_step_pointer(raw, 1, phase, x, y, t, &201, 1, null, None)
        };
        step(0, 188., 110., 0.);
        assert_eq!(step(1, 80., 218., 0.1) & 4, 4);
        let mut delta = [0f64; 2];
        exact_gesture_reorder_sibling_offsets(raw, 0.11, (&raw mut delta).cast(), Some(shift));
        assert_eq!(delta, [216., -108.]);
        step(3, 80., 218., 0.2);
        assert_eq!(exact_gesture_take_commits(raw, null, None), 0);
        exact_gesture_session_free(raw);
    }
}

#[test]
fn pinch_reports_the_midpoint_and_resets_on_cancel() {
    use PointerPhase::*;
    let mut s = AppleGestureSession::new();
    s.register_dsl(5, "pinch(min-delta=0.05)").unwrap();
    for (i, (id, phase, x)) in [
        (1, Down, 50.),
        (2, Down, 150.),
        (2, Move, 154.),
        (2, Move, 156.),
        (1, Cancel, 50.),
        (2, Up, 156.),
    ]
    .into_iter()
    .enumerate()
    {
        s.step_pointer(
            PointerSample::new(id, phase, x, 120., i as f64 * 0.01),
            &[5],
        )
        .unwrap();
        if i == 2 {
            assert!(s.take_commits().is_empty());
        }
    }
    let reports: Vec<_> = s
        .take_commits()
        .into_iter()
        .map(|c| {
            let GestureCommitKind::Pinch(p) = c.kind else {
                panic!()
            };
            p.parts()
        })
        .collect();
    assert_eq!(reports.last(), Some(&([1., 103., 120.], true)));
    assert_eq!(reports[0], ([1.06, 103., 120.], false));
    assert_eq!(reports.iter().filter(|r| r.1).count(), 1);
}

#[test]
fn clearing_a_pinch_keeps_its_release_and_another_nodes_commit() {
    use PointerPhase::*;
    for replacing in [true, false] {
        for cancelled in [false, true] {
            let mut s = AppleGestureSession::new();
            s.register_dsl(5, "pinch").unwrap();
            s.register_dsl(6, "long-press()").unwrap();
            for (i, (id, phase, x)) in [(1, Down, 0.), (2, Down, 100.), (2, Move, 150.)]
                .into_iter()
                .enumerate()
            {
                s.step_pointer(PointerSample::new(id, phase, x, 0., i as f64 * 0.01), &[5])
                    .unwrap();
            }
            assert!(!s.take_commits().is_empty());
            s.pending_commits.push(GestureCommit {
                node: 6,
                kind: GestureCommitKind::LongPress,
            });
            if cancelled {
                s.step_pointer(PointerSample::new(1, Cancel, 0., 0., 0.03), &[])
                    .unwrap();
            }
            s.unregister(5, replacing);
            let commits = s.take_commits();
            assert_eq!(commits.len(), 2, "{replacing} {cancelled} {commits:?}");
            assert_eq!(commits[0].node, 6);
            let GestureCommitKind::Pinch(p) = commits[1].kind else {
                panic!()
            };
            assert_eq!(p.parts(), ([1., 75., 0.], true));
        }
    }
}

#[test]
fn a_pinch_leaves_one_finger_arbitration_to_the_pan_in_either_order() {
    for dsl in ["pan(x, scroll=yield); pinch", "pinch; pan(x, scroll=yield)"] {
        unsafe {
            let raw = exact_gesture_session_create();
            let result = exact_gesture_register_dsl(raw, 1, dsl.as_ptr(), dsl.len());
            let mask = exact_gesture_scroll_arbitration(raw, result.primary, 1);
            exact_gesture_session_free(raw);
            assert_eq!(mask, SCROLL_REQUIRE_FAILURE, "{dsl}");
        }
    }
}
