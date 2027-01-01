use super::*;
use Property::{Opacity, Rotate, Scale, Translate};

#[path = "gestures_tests/timings.rs"]
mod timings;

const BOX: (f64, f64) = (220., 96.);

impl HybridGestureSession {
    fn observe_style(&mut self, node: u64, prop: u32, x: f64, y: f64, now: f64) -> bool {
        self.observe_box_style(node, prop, [x, y, 0., 0.], BOX, now)
    }
}

#[test]
fn seeded_double_tap_reads_the_handling_nodes_last_lift() {
    let mut s = HybridGestureSession::new(8.);
    assert_ne!(s.register_dsl(5, "tap(taps=2)"), 0);
    for (time, x) in [(0., 99_f64), (0.1, 100.)] {
        let lift = [7, 0, 0, 5, x.to_bits(), 42.5_f64.to_bits()];
        s.step_pointer(1, 0, -30., 2., time, 40., 40., &[7, 5]);
        s.step_pointer(1, 2, -29., 2., time + 0.03, 40., 40., &lift);
    }
    let commits = s.take_commits();
    assert_eq!(commits.len(), 1);
    assert_eq!(
        (commits[0].node, commits[0].format_payload()),
        (5, "100,42.5".into())
    );
}

#[test]
fn a_held_swipe_uses_the_new_knee_until_its_direction_disappears() {
    let original = "swipe(both, knee=64)";
    let short = "swipe(both, knee=20%)";
    let left = "swipe(left, knee=40)";
    for cancel in [false, true] {
        let mut s = HybridGestureSession::new(8.);
        assert_ne!(s.register_dsl(1, original), 0);
        let mut time = 0.;
        let mut step = |s: &mut HybridGestureSession, phase, x| {
            time += 0.1;
            s.step_pointer(1, phase, x, 0., time, 100., 100., &[1]);
            s.sample_transform(1, time).0[0]
        };
        step(&mut s, 0, 0.);
        step(&mut s, 1, 12.);
        assert_eq!(step(&mut s, 1, 60.), 48.);
        assert!(s.retune(1, original, short, 200.));
        assert_eq!(s.sample_transform(1, 0.3).0[0], 48.);
        if cancel {
            assert_eq!(step(&mut s, 1, 70.), 50.);
            assert!(!s.retune(1, short, left, 200.));
            s.unregister(1, true);
            assert_ne!(s.register_dsl(1, left), 0);
            assert!(s.sample_transform(1, 0.41).1);
            step(&mut s, 1, -90.);
        }
        step(&mut s, 2, 60.);
        assert_eq!(s.take_commits().len(), usize::from(!cancel));
        assert_eq!(s.sample_transform(1, 5.).0[0], 0.);
    }
}

#[test]
fn another_choice_of_cues_reaches_the_drag_that_goes_on() {
    let [none, both] = ["none", "both"].map(|cue| format!("swipe(both, knee=64, haptic={cue})"));
    let mut s = HybridGestureSession::new(8.);
    assert_ne!(s.register_dsl(1, &none), 0);
    let at = |s: &mut HybridGestureSession, phase, x: f64, time| {
        let state = s.step_pointer(1, phase, 12. + x, 0., time, 100., 100., &[1]);
        (state, s.take_haptics())
    };
    s.step_pointer(1, 0, 0., 0., 0., 100., 100., &[1]);
    assert_eq!(at(&mut s, 1, 0., 0.1), (STATE_BEGAN, vec![]));
    assert_eq!(at(&mut s, 1, 90., 0.2), (STATE_CHANGED, vec![]));
    assert!(s.retune(1, &none, &both, 200.));
    assert_eq!(at(&mut s, 1, 95., 0.3), (STATE_CHANGED, vec![]));
    // The wire's 1 is a light cue.
    assert_eq!(at(&mut s, 1, 30., 0.4), (STATE_CHANGED, vec![1]));
    assert_eq!(at(&mut s, 1, 90., 0.5), (STATE_CHANGED, vec![1]));
    assert!(s.retune(1, &both, &none, 200.));
    assert_eq!(at(&mut s, 2, 90., 0.6), (STATE_ENDED, vec![]));
    assert_eq!(s.take_commits().len(), 1);
}

#[test]
fn the_fingers_of_a_frame_report_one_scale_and_a_pinch_that_is_taken_away_ends_at_one() {
    use exact_motion::gesture::{COMMIT_WIRE_PINCH as MOVES, COMMIT_WIRE_PINCH_RELEASE as ENDS};
    let held = || {
        let mut s = HybridGestureSession::new(8.);
        assert_ne!(s.register_dsl(1, "pinch(min-delta=0.05)"), 0);
        s.step_pointer(1, 0, -50., 0., 0., 100., 100., &[1]);
        s.step_pointer(2, 0, 50., 0., 0., 100., 100., &[1]);
        s
    };
    let heard = |s: &mut HybridGestureSession| -> Vec<_> {
        s.take_commits()
            .iter()
            .map(|c| (c.wire_id(), c.format_payload()))
            .collect()
    };
    let frame = |s: &mut HybridGestureSession, by: f64, time| {
        s.step_pointer(1, 1, -50. - by, 0., time, 100., 100., &[]);
        s.step_pointer(2, 1, 50. + by, 0., time, 100., 100., &[]);
        heard(s)
    };
    for (phase, end) in [(2, "2,0,0"), (3, "1,0,0")] {
        let mut s = held();
        assert_eq!(frame(&mut s, 2., 0.1), []);
        assert_eq!(frame(&mut s, 25., 0.2), [(MOVES, "1.5,0,0".into())]);
        assert_eq!(frame(&mut s, 50., 0.3), [(MOVES, "2,0,0".into())]);
        s.step_pointer(2, phase, 100., 0., 0.4, 100., 100., &[]);
        assert_eq!(heard(&mut s), [(ENDS, end.into())]);
    }
    let mut s = held();
    frame(&mut s, 25., 0.1);
    s.detach_node(1);
    assert_eq!(heard(&mut s), [(ENDS, "1,0,0".into())]);
}

#[test]
fn named_height_uses_the_last_position_and_returns_on_no_write() {
    let mut s = HybridGestureSession::new(8.0);
    assert_ne!(s.register_height_handle(9), 0);
    assert!(s.observe_style(9, 4, 140., 0., 0.));
    for (time, phase, y) in [(0., 0, 0.), (0.1, 1, -12.), (0.2, 1, -38.), (0.3, 2, -70.)] {
        s.step_pointer(1, phase, 0., y, time, 100., 100., &[9]);
    }
    let commits = s.take_commits();
    assert_eq!(commits.len(), 1);
    let c = &commits[0];
    assert_eq!((c.node, c.wire_id()), (9, 12));
    assert!(
        c.format_payload()
            .split(',')
            .next()
            .unwrap()
            .parse::<f32>()
            .unwrap()
            > 180.
    );
    let released = s.sample_transform(9, 0.3).0[5];
    assert!(released > 180.);
    assert_eq!(s.sample_transform(9, 0.6).0[5], released);
    assert!(s.observe_style(9, 4, 140., 0., 0.6));
    assert_eq!(s.sample_transform(9, 8.).0[5], 140.);
    for (time, phase, y) in [(9., 0, 0.), (9.1, 1, 12.), (9.2, 1, 38.), (9.3, 3, 40.)] {
        s.step_pointer(1, phase, 0., y, time, 100., 100., &[9]);
    }
    assert!(s.take_commits().is_empty());
    assert_eq!(s.sample_transform(9, 16.).0[5], 140.);
}

#[test]
fn a_released_drag_returns_to_the_style_of_that_moment() {
    // The scene reports each revision, also while a finger holds the box.
    let drags = ["pan(x)", "swipe(both, resistance=1)"];
    for (dsl, still) in drags
        .into_iter()
        .flat_map(|dsl| [(dsl, false), (dsl, true)])
    {
        for edit in [None, Some(40.), Some(300.)] {
            let mut s = HybridGestureSession::new(8.);
            assert_ne!(s.register_dsl(9, dsl), 0);
            assert!(s.observe_style(9, 0, 160., 0., 0.));
            assert_eq!(s.sample_transform(9, 5.).0[0], 160.);
            s.set_still(still);
            let finger = |s: &mut HybridGestureSession, time, phase, x: f64| {
                s.step_pointer(1, phase, x, 0., time, 100., 100., &[9]);
                s.sample_transform(9, time).0[0]
            };
            finger(&mut s, 5., 0, 0.);
            assert_eq!(finger(&mut s, 5.02, 1, 20.), 160.);
            assert_eq!(finger(&mut s, 5.04, 1, 70.), 210.);
            if let Some(x) = edit {
                assert!(!s.observe_style(9, 0, x, 0., 5.06), "the finger holds it");
                assert_eq!(s.sample_transform(9, 5.07).0[0], 210.);
            }
            assert_eq!(finger(&mut s, 5.1, 1, 80.), 220.);
            s.step_pointer(1, 2, 80., 0., 5.3, 100., 100., &[]);
            let place: f64 = edit.unwrap_or(160.);
            if !still {
                let shown = [5.3, 5.35, 5.4].map(|now| s.sample_transform(9, now));
                let left = shown.map(|(pose, active)| (active, (pose[0] - place).abs()));
                assert!(
                    left.is_sorted_by(|a, b| a.0 && a.1 > b.1) && left[0].1 <= (220. - place).abs(),
                    "{dsl}: {left:?}"
                );
            }
            let (settled, active) = s.sample_transform(9, if still { 5.31 } else { 12. });
            assert_eq!((settled[0], active), (place, false), "{dsl}, {still}");
        }
    }
}

#[test]
fn a_swipe_drags_from_the_authored_place_and_returns_to_it() {
    let cases = [40., -40., 0.].into_iter();
    for (origin, distance) in cases.flat_map(|origin| [(origin, 100.), (origin, 40.)]) {
        let mut s = HybridGestureSession::new(8.);
        assert_ne!(
            s.register_dsl(9, "swipe(both, knee=64, resistance=1, follow=both)"),
            0
        );
        s.observe_box_style(9, 0, [origin, 6., 25., 0.], BOX, 0.);
        s.sample_transform(9, 5.);
        for (time, phase, x) in [(5., 0, 0.), (5.02, 1, 12.)] {
            s.step_pointer(1, phase, x, 0., time, 100., 100., &[9]);
        }
        s.step_pointer(1, 1, 12. + distance, 120., 5.04, 100., 100., &[9]);
        let place = |s: &mut HybridGestureSession, now| {
            let pose = s.sample_transform(9, now).0;
            [0, 1, 6].map(|i| pose[i])
        };
        assert_eq!(place(&mut s, 5.05), [origin + distance, 126., 25.]);
        s.step_pointer(1, 2, 12. + distance, 120., 5.3, 100., 100., &[]);
        assert_eq!(s.take_commits().len(), usize::from(distance > 64.));
        assert_eq!(place(&mut s, 12.), [origin, 6., 25.]);
    }
}

#[test]
fn a_replacement_swipe_keeps_the_open_card_and_its_authored_place() {
    let mut s = HybridGestureSession::new(8.);
    let drag = |s: &mut HybridGestureSession, start: f64, dx| {
        for (time, phase, x) in [
            (0., 0, 0.),
            (0.1, 1, 12.),
            (0.2, 1, 12. + dx),
            (0.4, 2, 12. + dx),
        ] {
            s.step_pointer(1, phase, x, 0., start + time, 100., 100., &[9]);
        }
        s.sample_transform(9, start + 4.).0[0]
    };
    s.register_dsl(9, "swipe(both, commit=110)");
    s.observe_style(9, 0, 40., 0., 0.);
    s.sample_transform(9, 4.);
    assert_eq!(drag(&mut s, 4., 100.), 150.);
    s.unregister(9, true);
    s.register_dsl(9, "swipe(both, commit=120)");
    s.observe_style(9, 0, 40., 0., 8.);
    assert_eq!(s.sample_transform(9, 12.).0[0], 150.);
    assert_eq!(drag(&mut s, 12., -90.), 40.);
    assert_eq!(drag(&mut s, 16., 100.), 160.);
}

#[test]
fn android_style_codes_select_transform_channels() {
    let mut s = HybridGestureSession::new(8.);
    for (code, x) in [12., 1.5, 30., 0.5].into_iter().enumerate() {
        assert!(s.observe_style(9, code as u32, x, 0., 0.));
    }
    assert_eq!(s.sample_transform(9, 0.).0[..5], [12., 0., 1.5, 30., 0.5]);
    assert!(!s.observe_style(9, 5, 1., 0., 0.));
}

#[test]
fn ordinary_scale_interrupts_without_a_recognizer() {
    let mut s = HybridGestureSession::new(8.0);
    let set = |s: &mut HybridGestureSession, [x, y]: [f64; 2], curve, now| {
        assert!(s.set_style(4, Scale, [x, y, 0., 0.], BOX, curve, 0.15, 0., [0.; 4], now))
    };
    let factors = |s: &mut HybridGestureSession, now| {
        let (sample, active) = s.sample_transform(4, now);
        ([sample[2], sample[8]], active)
    };
    set(&mut s, [1., 1.], 1, 0.);
    set(&mut s, [1.25, 0.5], 1, 0.01);
    let (mid, active) = factors(&mut s, 0.08);
    assert!(active && mid[0] > 1. && mid[0] < 1.25 && mid[1] > 0.5 && mid[1] < 1.);
    set(&mut s, [1., 1.], 1, 0.08);
    let (turned, _) = factors(&mut s, 0.08);
    assert!((turned[0] - mid[0]).abs() < 1e-5 && (turned[1] - mid[1]).abs() < 1e-5);
    assert_eq!(factors(&mut s, 1.), ([1., 1.], false));
    assert!(s.set_style(
        4,
        Scale,
        [2., 1., 0., 0.],
        BOX,
        6,
        1.,
        0.,
        [0.25, 0., 0.75, 0.],
        1.
    ));
    let (cubic, active) = factors(&mut s, 1.5);
    assert!(active && (cubic[0] - 1.125).abs() < 1e-5 && cubic[1] == 1.);
    set(&mut s, [1.25, 1.], -1, 1.5);
    assert_eq!(factors(&mut s, 1.5).0, [1.25, 1.]);
    s.detach_node(4);
    assert_eq!(factors(&mut s, 1.).0, [1., 1.]);
}

#[test]
fn a_scale_moves_only_the_factor_that_changes() {
    let mut s = HybridGestureSession::new(8.0);
    for x in [0., 1.] {
        assert!(s.set_style(4, Scale, [x, 1., 0., 0.], BOX, 0, 0.2, 0., [0.; 4], 0.));
    }
    let factors = |s: &mut HybridGestureSession, now| {
        let pose = s.sample_transform(4, now).0;
        [pose[2], pose[8]]
    };
    assert_eq!(factors(&mut s, 0.), [0., 1.]);
    let half = factors(&mut s, 0.1);
    assert!((half[0] - 0.5).abs() < 1e-5 && half[1] == 1., "{half:?}");
    assert_eq!(factors(&mut s, 0.2), [1., 1.]);
}

#[test]
fn opacity_and_translate_run_and_interrupt_independently() {
    let mut s = HybridGestureSession::new(8.0);
    let set = |s: &mut HybridGestureSession, prop, value, duration, now| {
        assert!(s.set_style(4, prop, value, BOX, 0, duration, 0., [0.; 4], now))
    };
    set(&mut s, Opacity, [1., 0., 0., 0.], 0.6, 0.);
    set(&mut s, Translate, [0.; 4], 1.2, 0.);
    set(&mut s, Opacity, [0., 0., 0., 0.], 0.6, 0.);
    set(&mut s, Translate, [120., -60., 50., 0.], 1.2, 0.);
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-5, "{a} != {b}");
    let (mid, active) = s.sample_transform(4, 0.3);
    assert!(active);
    near(mid[4], 0.5);
    near(mid[0], 30.);
    near(mid[1], -15.);
    near(mid[6], 12.5);
    set(&mut s, Opacity, [1., 0., 0., 0.], 0.6, 0.3);
    let turned = s.sample_transform(4, 0.3).0;
    near(turned[4], 0.5);
    near(turned[0], 30.);
    let (end, active) = s.sample_transform(4, 1.3);
    assert!(!active);
    assert_eq!((end[4], end[0], end[1], end[6]), (1., 120., -60., 50.));
    // The host sends a negative curve when system animations are off.
    assert!(s.set_style(4, Opacity, [0.; 4], BOX, -1, 0.6, 0., [0.; 4], 1.3));
    assert_eq!(s.sample_transform(4, 1.3).0[4], 0.);
}

#[test]
fn translation_springs_settle_at_the_resolved_distance() {
    let frames = |target| {
        let mut s = HybridGestureSession::new(8.);
        for value in [[0.; 4], target] {
            assert!(s.set_style(4, Translate, value, BOX, 5, 0., 0., [100., 12., 1., 0.], 0.));
        }
        (1..600)
            .find(|frame| !s.sample_transform(4, *frame as f64 / 60.).1)
            .expect("spring must settle")
    };
    let points = frames([110., 0., 0., 0.]);
    assert!(points > 1);
    assert_eq!(frames([0., 0., 50., 0.]), points);
    assert_eq!(frames([0., 14., 0., 100.]), points);
}

#[test]
fn a_gesture_box_springs_from_its_percentage_by_its_present_size() {
    let frames = |from, size| {
        let mut s = HybridGestureSession::new(8.);
        assert_ne!(s.register_dsl(9, "pan"), 0);
        // The box had another size when it took its first place.
        assert!(s.observe_box_style(9, 0, from, (20., 20.), 0.));
        assert!(s.observe_box_style(9, 0, [0.; 4], size, 1.));
        let (pose, active) = s.sample_transform(9, 1.05);
        assert!(active && pose[0] + pose[6] > 0., "{pose:?}");
        (1..900)
            .find(|frame| !s.sample_transform(9, 1. + *frame as f64 / 60.).1)
            .expect("spring must settle")
    };
    let points = frames([1000., 0., 0., 0.], (2000., 80.));
    assert_eq!(frames([0., 0., 50., 0.], (2000., 80.)), points);
}

#[test]
fn disabling_animation_ends_an_unchanged_target_on_the_next_frame() {
    let mut s = HybridGestureSession::new(8.);
    for node in [7, 8] {
        for (prop, target) in [(Opacity, 0.5), (Translate, 80.)] {
            for x in [0., target] {
                assert!(s.set_style(node, prop, [x, 0., 0., 0.], BOX, 0, 1., 0.1, [0.; 4], 0.));
            }
        }
    }
    assert_eq!(s.sample_transform(7, 0.05).0[0], 0.);
    assert_eq!(s.reorder_sibling_offsets(0.05), [0.]);
    for node in [7, 8] {
        let (sample, active) = s.sample_transform(node, 0.6);
        assert!(active);
        assert_eq!((sample[0], sample[4]), (40., 0.25));
        for (prop, target) in [(Opacity, 0.5), (Translate, 80.)] {
            assert!(s.set_style(
                node,
                prop,
                [target, 0., 0., 0.],
                BOX,
                -1,
                0.,
                0.,
                [0.; 4],
                0.6
            ));
        }
        let (sample, active) = s.sample_transform(node, 0.6);
        assert!(!active);
        assert_eq!((sample[0], sample[4]), (80., 0.5));
    }
}

#[cfg(all(exact_native, exact_android_canvas, exact_transforms))]
#[test]
fn opacity_translate_and_rotate_timings_reach_the_canvas() {
    use exact_engine_api::{SafeAreaInsets, Viewport};
    let plan = contract::compile(
        r#"component App:
  view:
    column opacity=0.5 translate="4px 25%" rotate="-450deg" transition="opacity 300ms linear, translate 600ms ease-out, rotate 200ms ease" width=80 height=40
"#,
    )
    .unwrap()
    .encode();
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let insets = SafeAreaInsets::default();
    let mut session =
        crate::Session::boot(&plan, 1, viewport, insets, crate::FixedMeasure).unwrap();
    let bytes = session.take_delta().unwrap();
    let start = bytes.windows(4).position(|w| w == b"MOTN").unwrap();
    let word =
        |at: usize| u32::from_le_bytes(bytes[start + at..start + at + 4].try_into().unwrap());
    let float = |at| f32::from_bits(word(at));
    assert_eq!((word(4), word(40)), (1, 4 | 8 | 64));
    // The untimed scale keeps its 24-byte slot. Each timing that follows has its own.
    assert_eq!((word(68), float(72)), (0, 0.3));
    assert_eq!((word(92), float(96)), (3, 0.6));
    assert_eq!((float(24), float(116), float(120)), (4., 0., 25.));
    // More than one turn stays as it is written.
    assert_eq!((word(124), float(128), float(148)), (1, 0.2, -450.));
}

#[cfg(all(exact_native, exact_android_canvas, exact_transforms))]
#[test]
fn a_row_and_the_button_in_it_each_keep_their_own_angle() {
    use crate::{FixedMeasure, SafeAreaInsets, Session, Viewport};
    let plan = contract::compile(
        r#"component App:
  view:
    column:
      row rotate="90deg":
        text "Details"
        button "Turn" rotate="-30deg"
"#,
    )
    .unwrap()
    .encode();
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let mut session =
        Session::boot(&plan, 1, viewport, SafeAreaInsets::default(), FixedMeasure).unwrap();
    let bytes = session.take_delta().unwrap();
    let start = bytes.windows(4).position(|w| w == b"FTXE").unwrap();
    let word =
        |at: usize| u32::from_le_bytes(bytes[start + at..start + at + 4].try_into().unwrap());
    let angles: Vec<_> = (0..word(9))
        .map(|i| f32::from_bits(word(13 + i as usize * 28 + 24)))
        .collect();
    assert_eq!(angles, [90., -30.]);
}

/// Where the point `[x, y]` of a `BOX` shows, from the centre of the box at rest.
#[cfg(all(exact_native, exact_android_canvas, exact_transforms))]
fn painted([x, y]: [f64; 2], pose: [f64; 9]) -> [f64; 2] {
    let [tx, ty, scale_x, _, _, _, tx_pct, ty_pct, scale_y] = pose;
    [
        (x - BOX.0 / 2.) * scale_x + tx + tx_pct * BOX.0 / 100.,
        (y - BOX.1 / 2.) * scale_y + ty + ty_pct * BOX.1 / 100.,
    ]
}

#[cfg(all(exact_native, exact_android_canvas, exact_transforms))]
#[test]
fn a_two_axis_scale_keeps_the_chosen_corner_still() {
    use crate::{FixedMeasure, SafeAreaInsets, Session, Viewport};
    let still = |s: &mut HybridGestureSession, corner: [f64; 2], factors: [f64; 2], now| {
        let (pose, _) = s.sample_transform(4, now);
        let (shown, rest) = (
            painted(corner, pose),
            [corner[0] - BOX.0 / 2., corner[1] - BOX.1 / 2.],
        );
        let [x, y] = [0, 1].map(|i| (shown[i] - rest[i]).abs());
        assert!(x < 1e-3 && y < 1e-3, "{shown:?} for {rest:?} at {now}");
        for (shown, wanted) in [pose[2], pose[8]].into_iter().zip(factors) {
            assert!((shown - wanted).abs() < 1e-3, "{pose:?} at {now}");
        }
    };
    for (origin, corner) in [
        ("top left", [0., 0.]),
        ("right bottom", [BOX.0, BOX.1]),
        ("12px 25%", [12., BOX.1 / 4.]),
    ] {
        let boot = |styles: &str| {
            let source = format!(
                r#"keyframes open:
  from scale="0.5 0.2"
  to scale="1 0.6"
component App:
  state small = false
  action toggle:
    small = !small
  view:
    column:
      button "Toggle" press=toggle
      column width=220 height=96 transform-origin="{origin}" {styles}
"#
            );
            let viewport = Viewport {
                width: 390.,
                height: 844.,
                font: 16.,
            };
            let plan = contract::compile(&source).unwrap().encode();
            Session::boot(&plan, 1, viewport, SafeAreaInsets::default(), FixedMeasure).unwrap()
        };
        let row = |session: &mut Session| {
            let bytes = session.take_and_acknowledge_delta().unwrap();
            let start = bytes.windows(4).position(|w| w == b"MOTN").unwrap();
            bytes[start..].to_vec()
        };
        let word = |row: &[u8], at: usize| u32::from_le_bytes(row[at..at + 4].try_into().unwrap());
        let float = |row: &[u8], at| f64::from(f32::from_bits(word(row, at)));

        let mut session =
            boot(r#"scale=(small ? "0.5 0.2" : "1 0.6") transition="scale 200ms linear""#);
        let mut s = HybridGestureSession::new(8.);
        let mut play = |row: &[u8], now| {
            assert_eq!((word(row, 4), word(row, 40)), (1, 1 | 8));
            let percent = [92, 96].map(|at| float(row, at));
            for (property, timing, value) in [
                (Scale, 44, [float(row, 32), float(row, 36), 0., 0.]),
                (
                    Translate,
                    68,
                    [float(row, 24), float(row, 28), percent[0], percent[1]],
                ),
            ] {
                let (curve, seconds) = (word(row, timing) as i32, float(row, timing + 4));
                assert!(s.set_style(4, property, value, BOX, curve, seconds, 0., [0.; 4], now));
            }
        };
        play(&row(&mut session), 0.);
        let snap = session.snapshot();
        let button = (snap.all_reading_order().into_iter())
            .map(|key| snap.item(key).unwrap().node)
            .find(|node| node.flags & exact_scene::flag::PRESSABLE != 0)
            .unwrap();
        assert!(session.press(snap.header.revision, button.node, button.generation, 100));
        play(&row(&mut session), 1.);
        for (now, factors) in [(1., [1., 0.6]), (1.1, [0.75, 0.4]), (1.2, [0.5, 0.2])] {
            still(&mut s, corner, factors, now);
        }

        #[cfg(exact_android_keyframes)]
        {
            let row = row(&mut boot(r#"scale="1 0.6" animation="open 200ms linear""#));
            // The untimed slots of the resting values come before the text.
            let text = row.windows(5).position(|at| at == b"RVhLQ").unwrap();
            let wire = std::str::from_utf8(&row[text..][..word(&row, text - 4) as usize]).unwrap();
            let mut s = HybridGestureSession::new(8.);
            s.play_keyframes(4, wire, 0., false).unwrap();
            for (now, factors) in [(0., [0.5, 0.2]), (0.1, [0.75, 0.4]), (0.19, [0.975, 0.58])] {
                still(&mut s, corner, factors, now);
            }
        }
    }
}

#[test]
fn a_turn_plays_every_degree_and_reverses_from_the_angle_on_screen() {
    let mut s = HybridGestureSession::new(8.0);
    let set = |s: &mut HybridGestureSession, angle, now| {
        assert!(s.set_style(
            4,
            Rotate,
            [angle, 0., 0., 0.],
            BOX,
            0,
            0.2,
            0.,
            [0.; 4],
            now
        ))
    };
    let shows = |s: &mut HybridGestureSession, now, angle: f64| {
        let shown = s.sample_transform(4, now).0[3];
        assert!((shown - angle).abs() < 1e-4, "{shown} at {now}");
    };
    set(&mut s, 0., 0.);
    set(&mut s, 360., 0.);
    for (now, angle) in [(0., 0.), (0.05, 90.), (0.1, 180.), (0.2, 360.)] {
        shows(&mut s, now, angle);
    }
    assert!(!s.sample_transform(4, 0.2).1);
    set(&mut s, 0., 1.);
    shows(&mut s, 1.1, 180.);
    set(&mut s, 360., 1.1);
    shows(&mut s, 1.1, 180.);
    shows(&mut s, 1.2, 360.);
}

#[cfg(all(exact_native, exact_android_canvas, exact_transforms))]
#[test]
fn none_disables_every_canvas_timing_until_the_next_choice() {
    use crate::{FixedMeasure, SafeAreaInsets, Session, Viewport};
    let plan = contract::compile(
        r#"component App:
  state still = false
  action toggle:
    still = !still
  view:
    column:
      button "Toggle" press=toggle
      Badge(label="First")
      Badge(label="Second")
      column opacity=(still ? 0 : 1) translate=(still ? "40px 25%" : "0px 0px") scale=(still ? "0.5 0.25" : "1 1") rotate=(still ? "90deg" : "0deg") transition=(still ? "none" : "opacity 200ms ease, scale 300ms, translate 400ms, rotate 500ms")
component Badge(label: string):
  view:
    text label
"#,
    )
    .unwrap();
    assert_eq!(plan.component_defs.len(), 1);
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let mut session = Session::boot(
        &plan.encode(),
        1,
        viewport,
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let immediate = 16 | 32 | 256 | 512;
    let check = |session: &mut Session, flags| {
        let bytes = session.take_and_acknowledge_delta().unwrap();
        let start = bytes.windows(4).position(|w| w == b"MOTN").unwrap();
        let word = |i| u32::from_le_bytes(bytes[start + i..start + i + 4].try_into().unwrap());
        assert_eq!((word(4), word(40)), (1, flags), "scale curve {}", word(44));
        if flags == immediate {
            assert_eq!(
                [24, 32, 36].map(|at| f32::from_bits(word(at))),
                [40., 0.5, 0.25]
            );
            assert_eq!(word(44), 0, "the unused scale slot must still decode");
            assert_eq!(
                (f32::from_bits(word(68)), f32::from_bits(word(72))),
                (0., 25.)
            );
            assert_eq!(f32::from_bits(word(76)), 90.);
        }
    };
    let timed = 1 | 4 | 8 | 64;
    check(&mut session, timed);
    let snap = session.snapshot();
    let button = snap
        .all_reading_order()
        .into_iter()
        .map(|key| snap.item(key).unwrap().node)
        .find(|node| node.flags & exact_scene::flag::PRESSABLE != 0)
        .unwrap();
    for (time, flags) in [(100, immediate), (200, timed)] {
        let revision = session.snapshot().header.revision;
        assert!(session.press(revision, button.node, button.generation, time));
        check(&mut session, flags);
    }
}

#[test]
fn hybrid_gesture_session_drives_swipe_transform_and_handoff_sheet() {
    let mut s = HybridGestureSession::new(8.0);
    let swipe_gid = s.register_dsl(1, "swipe(both, knee=64, commit=110, resistance=0.2)");
    let photo_gid = s.register_dsl(2, "photo-transform(min-scale=0.6, max-scale=3.0)");
    let sheet_gid = s.register_dsl(
        3,
        "detents(translate, -240, -120, 0, resistance=0.2, scroll=handoff)",
    );
    assert!(swipe_gid > 0 && photo_gid > swipe_gid && sheet_gid >= photo_gid + 3);
    assert_eq!(s.handoff_bounds(3), Some((-240.0, 0.0)));
    assert_eq!(
        s.scroll_arbitration(sheet_gid, 2),
        SCROLL_ALLOW_SIMULTANEOUS
    );

    // Drag swipe card left past knee and release -> commits to -110 with haptic + spring!
    assert_eq!(
        s.step_pointer(1, 0, 0.0, 0.0, 0.0, 200.0, 200.0, &[1]),
        STATE_POSSIBLE
    );
    assert_eq!(
        s.step_pointer(1, 1, -12.0, 0.0, 0.01, 188.0, 212.0, &[]),
        STATE_BEGAN
    );
    assert_eq!(
        s.step_pointer(1, 1, -90.0, 0.0, 0.04, 110.0, 290.0, &[]),
        STATE_CHANGED
    );
    assert!(!s.take_haptics().is_empty());
    assert_eq!(
        s.step_pointer(1, 2, -90.0, 0.0, 0.05, 110.0, 290.0, &[]),
        STATE_ENDED
    );
    let (mid, active) = s.sample_transform(1, 0.10);
    assert!(active && mid[0] < -60.0, "mid tx={}", mid[0]);
    let (done, still_active) = s.sample_transform(1, 2.0);
    assert!(
        !still_active && (done[0] + 110.0).abs() < 1e-2,
        "settled tx={}",
        done[0]
    );
    let commits = s.take_commits();
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].node, 1);
    assert_eq!(
        commits[0].wire_id(),
        exact_motion::gesture::COMMIT_WIRE_SWIPE_LEFT
    );
    assert!(s.take_commits().is_empty());
    // Programmatic two-way state reset springs card cleanly back to 0.
    assert!(!s.observe_style(1, 0, -110.0, 0.0, 2.0));
    assert!(s.observe_style(1, 0, 0.0, 0.0, 2.0));
    let (reset, still) = s.sample_transform(1, 4.0);
    assert!(!still && reset[0].abs() < 1e-2, "reset tx={}", reset[0]);

    // Standalone recognizer sequence: long-press(0.35) -> pan -> LongPress + PanRelease commits.
    let mut seq = HybridGestureSession::new(8.0);
    let lp_gid = seq.register_dsl(4, "long-press(duration=0.35); pan; sequence(0, 1)");
    assert!(lp_gid > 0);
    assert_eq!(
        seq.step_pointer(1, 0, 0.0, 0.0, 0.0, 200.0, 200.0, &[4]),
        STATE_POSSIBLE
    );
    assert!((seq.next_deadline() - 0.35).abs() < 1e-6);
    assert_eq!(seq.advance(0.36), STATE_BEGAN);
    assert!(!seq.take_haptics().is_empty());
    let hold_commits = seq.take_commits();
    assert_eq!(hold_commits.len(), 1);
    assert_eq!(
        hold_commits[0].wire_id(),
        exact_motion::gesture::COMMIT_WIRE_LONG_PRESS
    );
    assert_eq!(
        seq.step_pointer(1, 1, 90.0, 0.0, 0.42, 200.0, 200.0, &[]),
        STATE_BEGAN
    );
    assert_eq!(
        seq.step_pointer(1, 2, 120.0, 0.0, 0.50, 200.0, 200.0, &[]),
        STATE_ENDED
    );
    let drop_commits = seq.take_commits();
    assert_eq!(drop_commits.len(), 1);
    assert_eq!(
        drop_commits[0].wire_id(),
        exact_motion::gesture::COMMIT_WIRE_PAN_RELEASE
    );
}

#[cfg(exact_native)]
#[test]
fn session_native_event_delivers_gesture_commits_and_projects_authored_translate() {
    use crate::{AndroidMeasure, Session};
    use exact_engine_api::{Metrics, SafeAreaInsets, Viewport};
    use exact_motion::gesture::{COMMIT_WIRE_DETENT_RELEASE, COMMIT_WIRE_SWIPE_RIGHT};

    struct StubMeasure;
    impl AndroidMeasure for StubMeasure {
        fn measure(&self, text: &str, fs: f32, _: u16, lh: f32, _: bool, _: f32) -> Metrics {
            Metrics {
                width: text.len() as f32 * fs * 0.5,
                height: if lh > 0.0 { lh } else { fs * 1.25 },
                baseline: fs,
            }
        }
    }

    let src = r##"
component App
  state swipes = 0
  state detent = 0
  action onRight
    swipes = swipes + 1
  action onSnap(target, velocity)
    detent = target
  action resetSheet
    detent = 0
  view
    column width="100%" height="100%"
      column width=200 height=80 gesture="swipe(both, knee=64, commit=110)" swiperight=onRight
        text `Swipes: ${swipes}`
      column width=200 height=80 gesture="detents(translate, -220, -110, 0)" detentrelease=onSnap translate=`0px ${detent}px`
        text `Detent: ${detent}`
      button press=resetSheet
        text "Close"
"##;
    let plan = contract::compile(src).unwrap().encode();
    let vp = Viewport {
        width: 390.0,
        height: 844.0,
        font: 16.0,
    };
    let mut session = Session::boot(&plan, 1, vp, SafeAreaInsets::default(), StubMeasure).unwrap();
    let _ = session.take_and_acknowledge_delta().expect("initial delta");

    let rev = session.snapshot().header.revision;
    let mut swipe_node = None;
    let mut sheet_node = None;
    let mut btn_node = None;
    let mut stack: Vec<u32> = session.roots().to_vec();
    while let Some(id) = stack.pop() {
        let Some(item) = session.snapshot().item(id) else {
            continue;
        };
        let g = item.node.generation;
        for &cid in &item.children {
            stack.push(cid);
            if let Some((_, txt)) = session.snapshot().row::<exact_scene::Text>(cid) {
                if txt.starts_with("Swipes:") {
                    swipe_node = Some((id, g));
                } else if txt.starts_with("Detent:") {
                    sheet_node = Some((id, g));
                } else if txt == "Close" {
                    btn_node = Some((id, g));
                }
            }
        }
    }
    let (sid, sgen) = swipe_node.expect("swipe card");
    let (did, dgen) = sheet_node.expect("detent sheet");
    let (bid, bgen) = btn_node.expect("reset button");

    // 1. Swipe-right commit increments state.
    assert!(session.native_event(rev, sid, sgen, COMMIT_WIRE_SWIPE_RIGHT, String::new(), 10));
    let d1 = session
        .take_and_acknowledge_delta()
        .expect("swipe delta")
        .to_vec();
    assert!(
        d1.windows(b"Swipes: 1".len()).any(|w| w == b"Swipes: 1"),
        "expected swipe commit to increment counter"
    );

    // 2. Detent-release commit updates detent state and projects authored translate.
    let rev2 = session.snapshot().header.revision;
    assert!(session.native_event(
        rev2,
        did,
        dgen,
        COMMIT_WIRE_DETENT_RELEASE,
        "-220,0".into(),
        20
    ));
    let d2 = session
        .take_and_acknowledge_delta()
        .expect("detent delta")
        .to_vec();
    assert!(
        d2.windows(b"Detent: -220".len())
            .any(|w| w == b"Detent: -220"),
        "expected detent commit to update state"
    );
    // Trailing gesture_styles section should encode (-220f32).to_le_bytes().
    let y_bytes = (-220.0f32).to_le_bytes();
    assert!(
        d2.windows(4).any(|w| w == y_bytes),
        "expected authored translate -220px in trailing gesture_styles delta"
    );

    // 3. Button press resets detent back to 0 and emits updated authored translate 0px!
    let rev3 = session.snapshot().header.revision;
    assert!(session.press(rev3, bid, bgen, 30));
    let d3 = session
        .take_and_acknowledge_delta()
        .expect("reset delta")
        .to_vec();
    assert!(
        d3.windows(b"Detent: 0".len()).any(|w| w == b"Detent: 0"),
        "expected button press to reset detent to 0"
    );
}

#[test]
fn hybrid_reorder_delta_and_gesture_session_round_trip() {
    let src = r#"component App
  state rows = ["a", "b", "c"]
  state log = ""
  action onDrop(item: string, before: option<string>, ev: ReorderEvent)
    let b = match before { case some(v) => v, case none => "end" }
    log = `${item}->${b}:${ev.from}->${ev.to}`
  view
    column
      list id="tasks" testId="tasks" virtualized=true reorderdrop=onDrop estimated-item-height=50 height=200
        for r in rows key=r
          column height=50
            box reorderFor="tasks" width=24 height=24
            text r
      text log testId="log"
"#;
    struct StubMeasure;
    impl crate::AndroidMeasure for StubMeasure {
        fn measure(
            &self,
            text: &str,
            size_dp: f32,
            _: u16,
            _: f32,
            _: bool,
            _: f32,
        ) -> exact_engine_api::Metrics {
            exact_engine_api::Metrics {
                width: text.len() as f32 * size_dp * 0.5,
                height: size_dp * 1.2,
                baseline: size_dp,
            }
        }
    }
    let plan = contract::compile(src).expect("compile").encode();
    let vp = exact_engine_api::Viewport {
        width: 390.0,
        height: 600.0,
        font: 16.0,
    };
    let mut session =
        crate::Session::boot(&plan, 1, vp, crate::SafeAreaInsets::default(), StubMeasure)
            .expect("session");
    let delta = session.take_and_acknowledge_delta().expect("initial delta");
    assert!(delta.windows(5).any(|w| w == b"tasks"));

    let mut g = HybridGestureSession::new(8.0);
    let mut buf = Vec::new();
    let push_u32 = |b: &mut Vec<u8>, v: u32| b.extend_from_slice(&v.to_le_bytes());
    let push_f32 = |b: &mut Vec<u8>, v: f32| b.extend_from_slice(&v.to_le_bytes());
    let push_str = |b: &mut Vec<u8>, s: &str| {
        push_u32(b, s.len() as u32);
        b.extend_from_slice(s.as_bytes());
    };
    push_u32(&mut buf, 1);
    push_u32(&mut buf, 100);
    push_u32(&mut buf, 3);
    for v in [0.0f32, 100.0, 320.0, 200.0, 0.0, 0.0, 150.0] {
        push_f32(&mut buf, v);
    }
    push_str(&mut buf, "tasks");
    push_str(&mut buf, "");
    push_u32(&mut buf, 3);
    for (idx, (row, y, key)) in [(101u32, 0.0f32, "a"), (102, 50.0, "b"), (103, 100.0, "c")]
        .into_iter()
        .enumerate()
    {
        push_u32(&mut buf, row);
        push_u32(&mut buf, idx as u32);
        push_f32(&mut buf, y);
        push_f32(&mut buf, 50.0);
        push_str(&mut buf, key);
    }
    push_u32(&mut buf, 3);
    for row in [101u32, 102, 103] {
        push_u32(&mut buf, row + 100);
        push_u32(&mut buf, row);
        push_u32(&mut buf, 100);
        buf.push(0);
    }
    assert!(!g.sync_reorder_bytes(&buf, 0.0));
    let down = g.reorder_step_pointer(1, 0, 20.0, 125.0, 0.0, &[201]);
    assert_eq!(down, 0b010);
    let drag = g.reorder_step_pointer(1, 1, 20.0, 190.0, 0.05, &[]);
    assert_eq!(drag, 0b111);
    let (nodes, vals) = g.reorder_lifted(0.05).expect("lifted");
    assert_eq!(nodes[0], 101);
    assert!((vals[5] - 65.0).abs() < 1e-3);
    let offsets = g.reorder_sibling_offsets(0.15);
    assert_eq!(*offsets.last().unwrap(), 1.0);
    let _ = g.reorder_step_pointer(1, 2, 20.0, 190.0, 0.2, &[]);
    let commits = g.take_commits();
    assert_eq!(commits.len(), 1);
    assert_eq!(
        commits[0].wire_id(),
        exact_motion::gesture::COMMIT_WIRE_REORDER_DROP
    );
    assert_eq!(commits[0].format_payload(), r#"["a","c","tasks","tasks"]"#);
}

#[test]
fn a_grid_is_read_with_its_sides_and_answers_in_both_directions() {
    let mut buf = Vec::new();
    let words = |buf: &mut Vec<u8>, words: &[u32]| {
        buf.extend(words.iter().flat_map(|w| w.to_le_bytes()));
    };
    let dp = f32::to_bits;
    // One list of five tiles in a page of 400 by 300 that is scrolled by 50.
    words(&mut buf, &[1, 2, 5]);
    words(&mut buf, &[0., 0., 400., 300., 50., 400., 700.].map(dp));
    words(&mut buf, &[1]);
    buf.push(b'g');
    // No group, and the count of a grid.
    words(&mut buf, &[0, 5 | 1 << 31]);
    for i in 0..5 {
        let [column, row] = [i % 3, i / 3].map(|n| n as f32 * 108.);
        let [top, height, left, width] = [60. + row, 100., 20. + column, 100.].map(dp);
        words(&mut buf, &[10 + i, i, top, height, left, width, 1]);
        buf.push(b'a' + i as u8);
    }
    words(&mut buf, &[1, 21, 11, 2]);
    buf.push(0);

    let mut g = HybridGestureSession::new(8.0);
    g.sync_reorder_bytes(&buf, 0.0);
    assert_eq!(g.reorder_sibling_offsets(0.0), [2.], "a grid at rest");
    // `b` stands at (128, 10) in the window. Take it to the first place of the second row.
    g.reorder_step_pointer(1, 0, 178., 60., 0.0, &[21]);
    g.reorder_step_pointer(1, 1, 70., 168., 0.05, &[]);
    let (_, lifted) = g.reorder_lifted(0.05).expect("lifted");
    assert_eq!(lifted[..6], [128., 10., 100., 100., -108., 108.]);
    let offsets = g.reorder_sibling_offsets(1.5);
    assert_eq!(offsets, [12., -108., 0., 13., 216., -108., 3.]);
    g.reorder_step_pointer(1, 2, 70., 168., 1.6, &[]);
    let commits = g.take_commits();
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].format_payload(), r#"["b","e","g","g"]"#);
}

#[cfg(all(exact_native, exact_android_canvas))]
#[test]
fn layout_pan_final_movement_and_release_share_the_shown_revision_until_acknowledgement() {
    use crate::{FixedMeasure, SafeAreaInsets, Session, Viewport};
    let plan = contract::compile(
        r#"component App:
  state distance = 0
  state speed = 0
  action drag(dx: number, dy: number):
    distance = distance + dx - dy
  action settle(vx: number, vy: number):
    speed = vx - vy
  action restore:
    distance = 0
  view:
    column pan=drag panrelease=settle pancancel=restore touch-action="pan-y" height=80:
      text `Pan ${distance} at ${speed}`
"#,
    )
    .unwrap();
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let mut session = Session::boot(
        &plan.encode(),
        1,
        viewport,
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let delta = session.take_and_acknowledge_delta().unwrap();
    let start = delta.windows(4).position(|w| w == b"MOTN").unwrap();
    let word = |i| u32::from_le_bytes(delta[start + i..start + i + 4].try_into().unwrap());
    assert_eq!(word(4), 1);
    let node = word(8);
    assert_eq!(word(20), 3 | 4 | 8 | 16);
    let revision = session.snapshot().header.revision;
    let generation = session.snapshot().item(node).unwrap().node.generation;
    assert!(!session.native_event(revision, node, generation + 1, 29, "100,0".into(), 0));
    assert!(session.take_delta().is_none());

    let expect = |delta: &[u8], text: &str| {
        assert!(
            delta.windows(text.len()).any(|s| s == text.as_bytes()),
            "missing {text}"
        );
    };
    assert!(session.native_event(revision, node, generation, 29, "23,2".into(), 1));
    expect(
        &session.take_and_acknowledge_delta().unwrap(),
        "Pan 21 at 0",
    );

    let revision = session.snapshot().header.revision;
    assert!(session.native_event(revision, node, generation, 29, "-1.5,3".into(), 2));
    expect(session.take_delta().unwrap(), "Pan 16.5 at 0");
    assert!(session.native_event(revision, node, generation, 16, "470,-30".into(), 2));
    assert!(session.acknowledge_in_flight());
    expect(
        &session.take_and_acknowledge_delta().unwrap(),
        "Pan 16.5 at 500",
    );

    let revision = session.snapshot().header.revision;
    assert!(session.native_event(revision, node, generation, 29, "5,0".into(), 3));
    assert!(session.native_event(revision, node, generation, 37, String::new(), 4));
    expect(
        &session.take_and_acknowledge_delta().unwrap(),
        "Pan 0 at 500",
    );
}

#[test]
fn reduced_motion_preserves_swipe_decisions_and_ends_only_this_sessions_return() {
    for (distance, explicit, phase, commits, target) in [
        (40., false, 2, vec![], 0.),
        (90., false, 2, vec![9], 0.),
        (-90., true, 2, vec![10], -110.),
        (90., true, 3, vec![], 0.),
    ] {
        let dsl = if explicit {
            "swipe(both, knee=64, commit=110)"
        } else {
            "swipe(both, knee=64)"
        };
        let mut reduced = HybridGestureSession::new(8.);
        let mut normal = HybridGestureSession::new(8.);
        for (session, reduce) in [(&mut reduced, true), (&mut normal, false)] {
            assert!(session.register_dsl(1, dsl) > 0);
            let slop = f64::signum(distance) * 12.;
            let x = distance + slop;
            session.step_pointer(1, 0, 0., 0., 0., 100., 100., &[1]);
            session.step_pointer(1, 1, slop, 0., 0.01, 100., 100., &[]);
            session.step_pointer(1, 1, slop * 2., 0., 0.02, 100., 100., &[]);
            session.set_still(reduce);
            session.step_pointer(1, 1, x, 0., 0.03, 100., 100., &[]);
            let held = session.sample_transform(1, 0.03).0[0];
            if distance == 40. {
                assert_eq!(held, 40.);
            } else {
                assert!(held.abs() > 64. && held.abs() < 90.);
            }
            session.step_pointer(1, phase, x, 0., 0.031, 100., 100., &[]);
            let actions: Vec<_> = session.take_commits().iter().map(|c| c.wire_id()).collect();
            assert_eq!(actions, commits);
        }
        assert!(normal.sample_transform(1, 0.04).1);
        normal.set_still(true);
        for session in [&mut reduced, &mut normal] {
            let (pose, active) = session.sample_transform(1, 0.04);
            assert_eq!((pose[0], active), (target, false));
            session.set_still(false);
            assert!(!session.sample_transform(1, 0.05).1);
            assert!(session.take_commits().is_empty());
        }
    }
}

/// The host observes a gesture's authored value, then lands it with this curve.
#[cfg(exact_motion_transaction)]
#[test]
fn a_still_update_lands_one_value_and_keeps_its_transition() {
    let mut s = HybridGestureSession::new(8.0);
    let set = |s: &mut HybridGestureSession, node, x, curve, now| {
        assert!(s.set_style(
            node,
            Opacity,
            [x, 0., 0., 0.],
            BOX,
            curve,
            1.,
            0.,
            [0.; 4],
            now
        ));
    };
    for node in [4, 5] {
        set(&mut s, node, 0., 0, 0.);
        set(&mut s, node, 1., 0, 0.);
    }
    let shown = |s: &mut HybridGestureSession, now| [4, 5].map(|n| s.sample_transform(n, now).0[4]);
    assert_eq!(shown(&mut s, 0.25), [0.25, 0.25]);
    assert!(s.observe_style(4, 3, 0.5, 0., 0.25));
    assert_eq!(shown(&mut s, 0.25), [0.25, 0.25], "it would play");
    set(&mut s, 4, 0.5, -2, 0.25);
    assert_eq!(shown(&mut s, 0.25), [0.5, 0.25], "one node has landed");
    assert_eq!(shown(&mut s, 0.5), [0.5, 0.5], "the other moves on");
    assert!(s.observe_style(4, 3, 0., 0., 0.5));
    assert_eq!(shown(&mut s, 1.), [0.25, 1.], "the next change plays");
}

/// The calls that `StillUpdateTest` expects of the host, one property after the other.
#[cfg(exact_motion_transaction)]
#[test]
fn a_still_update_leaves_the_other_properties_of_its_element_moving() {
    let mut s = HybridGestureSession::new(8.0);
    let set = |s: &mut HybridGestureSession, node, prop, x, curve, now| {
        // A spring for the translation, a line for the others.
        let (curve, row) = match (prop, curve) {
            (Translate, 0) => (5, [100., 12., 1., 0.]),
            _ => (curve, [0.; 4]),
        };
        let value = [x, if prop == Scale { x } else { 0. }, 0., 0.];
        assert!(s.set_style(node, prop, value, BOX, curve, 1., 0., row, now));
    };
    let pass = |s: &mut HybridGestureSession, node, scale, others: [f64; 3], now| {
        set(s, node, Scale, scale, 0, now);
        for (prop, x) in [Opacity, Translate, Rotate].into_iter().zip(others) {
            set(s, node, prop, x, 0, now);
        }
    };
    // The same three transitions run in both elements. The still update scales the first one.
    for node in [4, 5] {
        pass(&mut s, node, 1., [0., 0., 0.], 0.);
        pass(&mut s, node, 1., [1., 80., 90.], 0.);
    }
    s.sample_transform(4, 0.25);
    set(&mut s, 4, Scale, 2., -1, 0.25);
    pass(&mut s, 4, 2., [1., 80., 90.], 0.25);
    for now in [0.25, 0.3, 0.5, 0.75] {
        let [(still, _), (beside, active)] = [4, 5].map(|node| s.sample_transform(node, now));
        assert_eq!([still[2], still[8]], [2., 2.], "the scale has landed");
        assert_eq!(
            [0, 3, 4].map(|i| still[i]),
            [0, 3, 4].map(|i| beside[i]),
            "at {now}"
        );
        assert!(active && still[4] < 1.);
    }
    // The next update plays the scale, also from the element's first transition.
    for (prop, x) in [(Scale, 1.), (Scale, 2.), (Opacity, 0.5), (Rotate, 90.)] {
        set(&mut s, 6, prop, x, -1, 0.75);
    }
    pass(&mut s, 6, 2., [0.5, 0., 90.], 0.75);
    let (first, active) = s.sample_transform(6, 0.75);
    assert_eq!([first[2], first[3], first[4]], [2., 90., 0.5]);
    assert!(
        !active,
        "the first transition of an element has nothing to play"
    );
    for node in [4, 6] {
        set(&mut s, node, Scale, 1., 0, 0.75);
        assert_eq!(s.sample_transform(node, 0.75).0[2], 2.);
    }
    s.sample_transform(4, 1.25);
    for node in [4, 6] {
        assert_eq!(
            s.sample_transform(node, 1.25).0[2],
            1.5,
            "the next one plays"
        );
    }
}

#[test]
fn a_press_waits_for_the_knee_and_ends_there_for_good() {
    const WAITS: u32 = PRESS_WAITS;
    const KNEE: &str = "swipe(both, knee=40, cancel-press=knee)";
    // Each drag counts from its first sample past the slop, here at 10. The last sample lifts.
    let run = |dsl: &str, xs: &[f64]| {
        let mut s = HybridGestureSession::new(8.);
        assert_ne!(s.register_dsl(1, dsl), 0);
        s.step_pointer(1, 0, 0., 0., 0., 100., 100., &[1]);
        let step = |(i, x): (usize, &f64)| {
            let phase = if i == xs.len() - 1 { 2 } else { 1 };
            s.step_pointer(1, phase, *x, 0., i as f64 + 1., 100., 100., &[1])
        };
        let states: Vec<_> = xs.iter().enumerate().map(step).collect();
        (states, s.take_commits().len())
    };
    let (began, moved, ended) = (STATE_BEGAN, STATE_CHANGED, STATE_ENDED);
    assert_eq!(
        run(KNEE, &[4., 10., 49., 49.]),
        (vec![0, began | WAITS, moved | WAITS, ended | WAITS], 0)
    );
    assert_eq!(
        run(KNEE, &[-10., -50., -20., -20.]),
        (vec![began | WAITS, moved, moved, ended], 0)
    );
    assert_eq!(
        run(KNEE, &[10., 60., 60.]),
        (vec![began | WAITS, moved, ended], 1)
    );
    for dsl in ["swipe(both, knee=40)", "pan"] {
        let (states, _) = run(dsl, &[10., 20., 20.]);
        assert_eq!(states, [began, moved, ended], "{dsl}");
    }
    // The canvas ends the press at the same distance from the start unless the swipe has begun.
    let mut s = HybridGestureSession::new(8.);
    s.register_dsl(1, KNEE);
    s.step_pointer(1, 0, 0., 0., 0., 100., 100., &[1]);
    let slanted = s.step_pointer(1, 1, 6., 5.5, 1., 100., 100., &[1]);
    assert_eq!(slanted, began | WAITS);
    // A hold during the drag takes the press at its deadline, without a sample.
    let mut s = HybridGestureSession::new(8.);
    s.register_dsl(1, &format!("{KNEE}; long-press; simultaneous(0, 1)"));
    s.step_pointer(1, 0, 0., 0., 0., 100., 100., &[1]);
    s.step_pointer(1, 1, 9., 0., 0.01, 100., 100., &[1]);
    assert_eq!(s.advance(0.1) & WAITS, WAITS);
    assert_eq!(s.advance(1.) & WAITS, 0);
}

/// The canvas test holds the policies and what each one lets a finger do.
#[cfg(all(exact_native, exact_android_canvas))]
#[test]
fn each_touch_action_sends_the_policy_that_the_canvas_test_reads() {
    use crate::{FixedMeasure, SafeAreaInsets, Session, Viewport};
    let table = include_str!("../tests/jvm/TouchActionTest.kt");
    let rows: Vec<_> = table
        .lines()
        .filter_map(|line| line.trim().strip_prefix("Triple(\""))
        .map(|row| {
            let (action, rest) = row.split_once("\", ").unwrap();
            (action, rest.split_once(',').unwrap().0.parse().unwrap())
        })
        .collect();
    let mut source = String::from("component App:\n  view:\n    column:\n");
    for (action, _) in &rows {
        source += &format!("      view touch-action=\"{action}\" height=10\n");
    }
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let mut session = Session::boot(
        &contract::compile(&source).unwrap().encode(),
        1,
        viewport,
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    session.take_and_acknowledge_delta().unwrap();
    let snapshot = session.snapshot();
    let column = (0..snapshot.node_count())
        .filter_map(|place| snapshot.item_at(place))
        .find(|item| item.children.len() == rows.len())
        .unwrap();
    let sent: Vec<u32> = column
        .children
        .iter()
        .map(|&node| {
            let row = snapshot.row::<exact_scene::Transform>(node);
            row.map_or(0, |(row, _)| row.touch_action)
        })
        .collect();
    let names: Vec<_> = rows.iter().map(|(action, _)| *action).collect();
    assert_eq!(
        names,
        exact_schema::TouchAction::ALL.map(|action| action.name())
    );
    assert_eq!(
        sent,
        rows.iter().map(|(_, policy)| *policy).collect::<Vec<u32>>()
    );
}
