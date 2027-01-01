//! The timings that an app writes, and what a finger does to them.
use super::*;

/// A photo with one row for translation, scale and rotation: its curve, seconds and spring.
fn clock(s: &mut HybridGestureSession, [pan, zoom, turn]: [[f64; 5]; 3], now: f64) {
    let row = |[curve, seconds, p1, p2, p3]: [f64; 5]| [curve, seconds, 0., p1, p2, p3, 0.];
    let rows = [row(pan), row(zoom), row(turn)].concat();
    assert!(s.set_clocks(8, Some(&rows.try_into().unwrap()), now));
}

fn photo() -> HybridGestureSession {
    let mut s = HybridGestureSession::new(8.);
    assert_ne!(s.register_dsl(8, "photo-transform()"), 0);
    s
}

const OWN: [f64; 5] = [CLOCK_SPRING as f64, 0., 0., 0., 0.];
const NONE: [f64; 5] = [CLOCK_NONE as f64, 0., 0., 0., 0.];
const LINEAR: [f64; 5] = [0., 0.4, 0., 0., 0.];
const SPRING: [f64; 5] = [5., 0., 654., 41., 1.];

#[test]
fn an_authored_timing_moves_pan_and_zoom_together() {
    let spring = exact_motion::SpringConfig {
        stiffness: 654.,
        damping: 41.,
        mass: 1.,
    };
    let mut s = photo();
    clock(&mut s, [SPRING, SPRING, LINEAR], 0.);
    assert!(s.observe_style(8, 0, 80., -20., 0.));
    assert!(s.observe_style(8, 1, 2., 0., 0.));
    assert!(s.observe_style(8, 2, 90., 0., 0.));
    for t in [0.05, 0.1, 0.2] {
        let ([x, y, zoom, turn, ..], active) = s.sample_transform(8, t);
        let expected = 1. - spring.sample(1., 0., t).displacement;
        assert!(active);
        for progress in [x / 80., y / -20., zoom - 1.] {
            assert!((expected - progress).abs() < 1e-5, "{progress} at {t}");
        }
        assert!((turn - 90. * t / 0.4).abs() < 1e-5, "{turn} at {t}");
    }
    // `none` ends all three at values that the app does not write again.
    clock(&mut s, [NONE; 3], 0.2);
    let ([x, y, zoom, turn, ..], active) = s.sample_transform(8, 0.2);
    assert_eq!((x, y, zoom, turn, active), (80., -20., 2., 90., false));
    assert!(s.observe_style(8, 0, 10., 0., 0.3));
    assert_eq!(s.sample_transform(8, 0.3).0[0], 10.);
}

#[test]
fn a_property_without_a_timing_keeps_the_gestures_spring() {
    let mut plain = photo();
    let mut timed = photo();
    clock(&mut timed, [OWN, LINEAR, OWN], 0.);
    for s in [&mut plain, &mut timed] {
        assert!(s.observe_style(8, 0, 80., 0., 0.));
        assert!(s.observe_style(8, 1, 2., 0., 0.));
    }
    let [(a, _), (b, _)] = [plain, timed].map(|mut s| s.sample_transform(8, 0.1));
    assert_eq!(a[0], b[0]);
    assert!((b[2] - 1.25).abs() < 1e-5 && (a[2] - 1.25).abs() > 0.01);
}

#[test]
fn a_timed_move_from_a_percentage_to_pixels_takes_both_along() {
    let mut s = photo();
    assert!(s.set_clocks(8, None, 0.));
    assert!(s.observe_box_style(8, 0, [0., 3., 50., 0.], BOX, 0.));
    clock(&mut s, [LINEAR, OWN, OWN], 0.);
    assert!(s.observe_box_style(8, 0, [40., 3., 0., 0.], BOX, 0.));
    let ([x, y, .., share, _, _], active) = s.sample_transform(8, 0.2);
    assert!(active && (x - 20.).abs() < 1e-5 && (share - 25.).abs() < 1e-5);
    assert_eq!(y, 3.);
}

#[test]
fn the_first_pose_of_a_gesture_takes_no_time() {
    let mut s = photo();
    assert!(s.set_clocks(8, None, 0.));
    assert!(s.observe_style(8, 0, 160., 0., 0.));
    clock(&mut s, [OWN; 3], 0.);
    let (pose, active) = s.sample_transform(8, 0.02);
    assert_eq!((pose[0], active), (160., false));
    assert!(s.observe_style(8, 0, 40., 0., 0.02));
    assert!(s.sample_transform(8, 0.05).1);
}

#[test]
fn none_during_a_hold_leaves_the_finger_and_releases_at_once() {
    for row in [NONE, SPRING] {
        let mut s = photo();
        clock(&mut s, [SPRING; 3], 0.);
        for (phase, x, now) in [(0, 20., 0.), (1, 40., 0.02), (1, 70., 0.04)] {
            s.step_pointer(7, phase, x, 55., now, 100., 100., &[8]);
        }
        let held = s.sample_transform(8, 0.04).0[0];
        assert!(held > 0.);
        clock(&mut s, [row; 3], 0.04);
        assert_eq!(s.sample_transform(8, 0.04).0[0], held);
        s.step_pointer(7, 2, 70., 55., 0.05, 100., 100., &[8]);
        assert_eq!(s.take_commits().len(), 1);
        let (pose, active) = s.sample_transform(8, 0.06);
        assert_eq!((pose[0] == held, active), (row == NONE, row == SPRING));
    }
}

#[test]
fn a_running_release_ends_for_none_and_for_disabled_system_animations() {
    let end: [fn(&mut HybridGestureSession); 2] =
        [|s| clock(s, [NONE; 3], 0.1), |s| s.set_still(true)];
    for end in end {
        let mut s = photo();
        clock(&mut s, [LINEAR; 3], 0.);
        for (phase, x, now) in [(0, 20., 0.), (1, 40., 0.02), (1, 70., 0.04), (3, 70., 0.05)] {
            s.step_pointer(7, phase, x, 55., now, 100., 100., &[8]);
        }
        let (pose, active) = s.sample_transform(8, 0.1);
        assert!(active && pose[0] > 0., "{pose:?}");
        end(&mut s);
        let (pose, active) = s.sample_transform(8, 0.1);
        assert_eq!((pose[0], active), (0., false));
        // The next value of the app starts from there.
        clock(&mut s, [LINEAR; 3], 0.2);
        s.set_still(false);
        assert!(s.observe_style(8, 0, 80., 0., 0.2));
        assert!((s.sample_transform(8, 0.3).0[0] - 20.).abs() < 1e-5);
    }
}

#[test]
fn keyframes_that_follow_a_drag_leave_the_timing_of_its_source() {
    let mut s = photo();
    clock(&mut s, [LINEAR; 3], 0.);
    let follow = crate::keyframes::Follow {
        knee: false,
        source: Some(8),
        horizontal: true,
        range: [0., 100.],
    };
    s.follow(9, Some(follow));
    s.sample_transform(9, 0.);
    assert!(s.observe_style(8, 0, 80., 0., 0.));
    assert!((s.sample_transform(8, 0.1).0[0] - 20.).abs() < 1e-5);
}

#[test]
fn disabled_system_animations_end_an_authored_transition() {
    let mut s = photo();
    clock(&mut s, [LINEAR; 3], 0.);
    assert!(s.observe_style(8, 0, 80., 0., 0.));
    assert!((s.sample_transform(8, 0.1).0[0] - 20.).abs() < 1e-5);
    s.set_still(true);
    let (pose, active) = s.sample_transform(8, 0.12);
    assert_eq!((pose[0], active), (80., false));
    assert!(s.observe_style(8, 0, 0., 0., 0.2));
    assert_eq!(s.sample_transform(8, 0.2).0[0], 0.);
    s.set_still(false);
    assert!(s.observe_style(8, 0, 80., 0., 0.2));
    assert!((s.sample_transform(8, 0.3).0[0] - 20.).abs() < 1e-5);
    // A finger keeps its hold.
    for (phase, x, now) in [(0, 20., 0.4), (1, 40., 0.42), (1, 70., 0.44)] {
        s.step_pointer(7, phase, x, 55., now, 100., 100., &[8]);
    }
    let held = s.sample_transform(8, 0.44).0[0];
    s.set_still(true);
    let (pose, active) = s.sample_transform(8, 0.46);
    assert_eq!((pose[0], active), (held, true));
}

#[cfg(all(exact_native, exact_android_canvas, exact_transforms))]
#[test]
fn a_gesture_box_sends_its_timings_and_its_values_once() {
    use crate::{FixedMeasure, SafeAreaInsets, Session, Viewport};
    let source = r#"keyframes fade:
  from opacity=0.5
  to opacity=1

component App:
  state still = STILL
  action flip:
    still = !still
  view:
    column:
      button "Flip" press=flip
      view gesture="pan" animation="fade 1s" translate="9px 0px" transition=(still ? "none" : "translate 1s linear")
      view gesture="pan" translate="9px 0px" scale=2 rotate="90deg" transition="translate 1s linear, scale 2s linear, rotate 3s linear"
      view gesture="pan" translate="9px 0px"
"#;
    let keyframes = cfg!(exact_android_keyframes);
    for (still, first) in [("false", 8), ("true", 32 | 512)] {
        let plan = contract::compile(&source.replace("STILL", still)).unwrap();
        assert!(plan.component_defs.is_empty());
        let viewport = Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        };
        let insets = SafeAreaInsets::default();
        let mut session = Session::boot(&plan.encode(), 1, viewport, insets, FixedMeasure).unwrap();
        let bytes = session.take_and_acknowledge_delta().unwrap();
        let start = bytes.windows(4).position(|w| w == b"MOTN");
        let start = start.expect("a motion section");
        let word = |i| u32::from_le_bytes(bytes[start + i..start + i + 4].try_into().unwrap());
        // The box without a transition has no row.
        assert_eq!(word(4), 2);
        let untimed = if keyframes { 16 | 128 | 256 } else { 0 };
        assert_eq!(word(40), first | untimed, "still: {still}");
        // The gesture section has the translation. It must not move the box a second time.
        assert_eq!([24, 28].map(word), [0, 0]);
        assert!(!bytes.windows(4).any(|w| w == b"FTXE"));
        let snapshot = session.snapshot();
        let rows = snapshot.rows::<exact_scene::Transform>();
        let (timed, _) = rows.values().last().unwrap();
        assert_eq!(timed.transitions, 1 | 4 | 128);
        let seconds = [
            timed.translate_timing,
            timed.scale_timing,
            timed.rotate_timing,
        ];
        assert_eq!(seconds.map(|t| t.duration), [1., 2., 3.]);
        let gestures = snapshot.rows::<exact_scene::Gesture>();
        assert!(gestures.values().all(|(gesture, _)| gesture.tx == 9.));
    }
}

#[cfg(all(exact_native, exact_android_canvas, exact_transforms))]
#[test]
fn a_fixed_none_shows_a_write_at_once_and_an_omitted_timing_springs() {
    use crate::{FixedMeasure, SafeAreaInsets, Session, Viewport};
    let plan = contract::compile(
        r#"component App:
  state x = 0
  state zoom = 1
  action place(nx: number, ny: number, scale: number, vx: number, vy: number, vs: number):
    x = nx
    zoom = scale
  action fit(cw: number, ch: number, w: number, h: number):
    zoom = zoom
  action move:
    x = 80
    zoom = 2
  view:
    column:
      button "Move" press=move
      view gesture="pan" translate=`${x}px 0px` transition="none"
      view gesture="pan" translate=`${x}px 0px`
      view gesture="pan" translate=`${x}px 0px` transition="opacity 1s"
      view:
        view id="photo" translate=`${x}px 0px` scale=zoom transition="none":
          view transformDragFor="photo" transformrelease=place transformgeometry=fit
"#,
    )
    .unwrap();
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let insets = SafeAreaInsets::default();
    let mut session = Session::boot(&plan.encode(), 1, viewport, insets, FixedMeasure).unwrap();
    session.take_and_acknowledge_delta().unwrap();
    let snapshot = session.snapshot();
    let rows = snapshot.rows::<exact_scene::Transform>();
    // `CanvasMotion.clocks` reads the one flag that these curves give the box.
    let off = |node: u32| {
        (snapshot.row::<exact_scene::Transform>(node))
            .is_some_and(|(t, _)| t.transitions & 7 != 0 && t.scale_timing.curve == u32::MAX)
    };
    let boxes: Vec<_> = (snapshot.rows::<exact_scene::Gesture>().values())
        .filter(|(gesture, _)| gesture.target_depth == 0)
        .map(|(gesture, _)| off(gesture.node))
        .collect();
    assert_eq!(boxes, [true, false, false]);
    let still = rows.values().filter(|(t, _)| off(t.node)).count();
    assert_eq!(still, 2, "the first box and the photo");

    let [fixed, omitted] = [NONE, OWN].map(|row| {
        let mut s = photo();
        clock(&mut s, [row; 3], 0.);
        assert!(s.observe_style(8, 0, 80., 0., 0.));
        s.sample_transform(8, 0.)
    });
    assert_eq!((fixed.0[0], fixed.1), (80., false));
    assert_eq!((omitted.0[0], omitted.1), (0., true));
}

#[test]
fn drawer_slide_and_hide_end_on_the_same_frame() {
    use Property::Visibility;
    for css in [
        "translate 600ms linear, visibility 0s linear 600ms",
        "translate 600ms linear, visibility 600ms linear",
        "all 600ms linear",
    ] {
        let list = Transitions::parse(css).unwrap();
        for reverse in [false, true] {
            let mut session = HybridGestureSession::new(8.);
            let set = |s: &mut HybridGestureSession, open: bool, now| {
                let x = if open { 0. } else { 100. };
                for (property, value) in [(Translate, x), (Visibility, f64::from(open))] {
                    let timing = list.matching(property).unwrap().native().unwrap();
                    assert!(s.set_style(
                        4,
                        property,
                        [value, 0., 0., 0.],
                        BOX,
                        timing.curve as i32,
                        timing.duration.into(),
                        timing.delay.into(),
                        [0.; 4],
                        now,
                    ));
                }
            };
            set(&mut session, true, 0.);
            set(&mut session, false, 0.);
            let middle = session.sample_transform(4, 0.3).0[0];
            assert!((middle - 50.).abs() < 1e-5);
            if reverse {
                set(&mut session, true, 0.3);
                assert_eq!(session.sample_transform(4, 0.3).0[0], middle);
            }
            for time in [0.599, 0.6] {
                let (pose, active) = session.sample_transform(4, time);
                let visible = session.engine.value(4, Visibility).unwrap().x > 0.;
                assert_eq!(visible, reverse || time < 0.6, "{css} at {time}");
                if time == 0.6 {
                    assert_eq!(pose[0], if reverse { 0. } else { 100. });
                    assert!(!active);
                }
            }
        }
    }
}

#[test]
fn canvas_timings_keep_fractional_milliseconds_and_negative_delays() {
    let duration = f64::from(0.60025_f32);
    let row = android_transition(
        TransitionProperty::All,
        0,
        duration,
        f64::from(-0.1_f32),
        [0.; 4],
    )
    .unwrap();
    assert_eq!((row.duration, row.delay), (duration, -0.1));
}
