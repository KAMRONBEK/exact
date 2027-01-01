use super::*;
use crate::gestures::HybridGestureSession;
use wire::{encode_base64_motion, encode_base64_wire};

const BOX: u64 = 1 << 32 | 3;

fn stop(offset: f32, opacity: f32, scale: [f32; 2]) -> WireStop {
    WireStop {
        offset,
        easing: None,
        opacity: Some(opacity),
        translate: Some([100. * offset, 0., 50. * offset, 0.]),
        scale: Some(scale),
        rotate: Some(360. * offset),
        background: Some([u32::MAX; 2]),
    }
}

fn enter() -> WireAnim {
    WireAnim {
        name: "enter".into(),
        duration_ms: 200.,
        delay_ms: 100.,
        iterations: 1.,
        infinite: false,
        paused: false,
        direction: 0,
        fill_mode: 0,
        easing: WireEasing::Linear,
        transforms: Vec::new(),
        transform_stops: 0,
        stops: vec![stop(0., 0., [0.5, 1.]), stop(1., 1., [1., 1.])],
    }
}

/// A box at rest at 80 % opacity, 10 dp to the right.
fn rested() -> HybridGestureSession {
    let mut session = HybridGestureSession::new(8.);
    for (property, value) in [
        (Property::Scale, [1., 1., 0., 0.]),
        (Property::Opacity, [0.8, 0., 0., 0.]),
        (Property::Translate, [10., 0., 0., 0.]),
        (Property::Rotate, [0.; 4]),
    ] {
        assert!(session.set_style(BOX, property, value, (0., 0.), -1, 0., 0., [0.; 4], 0.));
    }
    session
}

fn play(session: &mut HybridGestureSession, list: &[WireAnim], now: f64, still: bool) {
    let wire = encode_base64_wire(list, &[]).unwrap();
    assert_eq!(session.play_keyframes(BOX, &wire, now, still), Some(false));
}

/// `[tx, tx_pct, scale, scale_y, turn, opacity]` at `now`, and whether the clock must go on.
fn shown(session: &mut HybridGestureSession, now: f64) -> ([f64; 6], bool) {
    let (at, active) = session.sample_transform(BOX, now);
    let values = [at[0], at[6], at[2], at[8], at[3], at[4]];
    (values.map(|v| (v * 1e4).round() / 1e4), active)
}

const REST: [f64; 6] = [10., 0., 1., 1., 0., 0.8];

#[test]
fn a_stepped_turn_holds_before_the_jump_and_repeats() {
    let mut session = rested();
    let spin = WireAnim {
        duration_ms: 900.,
        delay_ms: 0.,
        infinite: true,
        easing: WireEasing::Steps {
            count: 9,
            position: 1,
        },
        ..enter()
    };
    play(&mut session, &[spin], 0., false);
    for (time, angle) in [(0.099, 0.), (0.101, 40.), (0.45, 160.), (0.95, 0.)] {
        assert_eq!(shown(&mut session, time).0[4], angle);
    }
}

#[test]
fn keyframes_wait_play_and_return_to_the_resting_styles() {
    let mut session = rested();
    play(&mut session, &[enter()], 0., false);
    assert_eq!(shown(&mut session, 0.05), (REST, true));
    let half = [50., 25., 0.75, 1., 180., 0.5];
    assert_eq!(shown(&mut session, 0.2), (half, true));
    assert_eq!(shown(&mut session, 0.4), (REST, false));
    // The same list again, as after another change of the box, starts nothing.
    play(&mut session, &[enter()], 0.5, false);
    assert_eq!(shown(&mut session, 0.6), (REST, false));
    // A list without the name forgets it, so it plays when it comes back.
    assert_eq!(session.play_keyframes(BOX, "", 0.7, false), Some(false));
    play(&mut session, &[enter()], 1., false);
    assert_eq!(shown(&mut session, 1.2), (half, true));
}

#[test]
fn fill_pause_and_an_endless_list_follow_css() {
    let end = [100., 50., 1., 1., 360., 1.];
    let mut session = rested();
    let both = WireAnim {
        fill_mode: 3,
        ..enter()
    };
    play(&mut session, std::slice::from_ref(&both), 0., false);
    assert_eq!(shown(&mut session, 0.).0, [0., 0., 0.5, 1., 0., 0.]);
    assert_eq!(shown(&mut session, 5.), (end, false));

    let mut session = rested();
    let endless = WireAnim {
        infinite: true,
        ..enter()
    };
    play(&mut session, std::slice::from_ref(&endless), 0., false);
    let quarter = shown(&mut session, 100.15);
    assert!(
        quarter.1 && (quarter.0[5] - 0.25).abs() < 1e-3,
        "{quarter:?}"
    );
    let paused = WireAnim {
        paused: true,
        ..endless.clone()
    };
    play(&mut session, &[paused], 100.15, false);
    assert_eq!(shown(&mut session, 200.), (quarter.0, false));

    // With system animations off, the ending list shows its last frame and the endless one nothing.
    let mut session = rested();
    play(&mut session, std::slice::from_ref(&both), 0., true);
    assert_eq!(shown(&mut session, 0.), (end, false));
    // Back on, the one that ended does not play again.
    play(&mut session, &[both], 5., false);
    assert_eq!(shown(&mut session, 5.), (end, false));
    play(&mut session, std::slice::from_ref(&endless), 5., true);
    assert_eq!(shown(&mut session, 5.), (REST, false));
    play(&mut session, &[endless], 9., false);
    assert_eq!(shown(&mut session, 9.2).0[5], 0.5);
}

#[test]
fn a_fill_is_interpolated_over_the_resting_one_and_returns_to_it() {
    const GREY: u32 = 0xFF80_8080;
    let mut flash = enter();
    for (stop, rgba) in flash.stops.iter_mut().zip([0xFF00_00FF, 0x0000_FFFF]) {
        stop.background = Some([rgba; 2]);
    }
    let mut session = rested();
    assert_eq!(session.sample_fill(BOX, GREY), GREY);
    play(&mut session, std::slice::from_ref(&flash), 0., false);
    for (now, fill) in [
        (0.05, GREY),
        (0.1, 0xFFFF_0000),
        (0.2, 0xFF80_0080),
        (0.25, 0xFF40_00BF),
        (0.4, GREY),
    ] {
        shown(&mut session, now);
        assert_eq!(session.sample_fill(BOX, GREY), fill, "at {now}");
    }
    // A list that stops halfway leaves the resting fill, a translucent one with all its bits.
    const FAINT: u32 = 0x0180_4020;
    let mut session = rested();
    play(&mut session, &[flash], 0., false);
    shown(&mut session, 0.2);
    assert_eq!(session.sample_fill(BOX, FAINT), 0xFF80_0080);
    assert_eq!(session.play_keyframes(BOX, "", 0.2, false), Some(false));
    assert_eq!(session.sample_fill(BOX, FAINT), FAINT);
}

#[test]
fn a_missing_end_takes_both_resting_factors() {
    let grow = || {
        let mut wire = enter();
        wire.delay_ms = 0.;
        wire.stops.remove(0);
        wire
    };
    let mut session = rested();
    let rest = [0.4, 0., 0., 0.];
    assert!(session.set_style(
        BOX,
        Property::Scale,
        rest,
        (0., 0.),
        -1,
        0.,
        0.,
        [0.; 4],
        0.
    ));
    play(&mut session, &[grow()], 0., false);
    assert_eq!(shown(&mut session, 0.).0[2..4], [0.4, 0.]);
    assert_eq!(shown(&mut session, 0.1).0[2..4], [0.7, 0.5]);
    // A box that never had a scale is at its natural size on both axes.
    let mut session = HybridGestureSession::new(8.);
    play(&mut session, &[grow()], 0., false);
    assert_eq!(shown(&mut session, 0.1).0[2..4], [1., 1.]);
}

#[test]
fn a_running_transition_shows_over_the_keyframes() {
    let mut session = rested();
    play(
        &mut session,
        &[WireAnim {
            infinite: true,
            delay_ms: 0.,
            ..enter()
        }],
        0.,
        false,
    );
    let fade = [0., 0., 0., 0.];
    assert!(session.set_style(
        BOX,
        Property::Opacity,
        fade,
        (0., 0.),
        0,
        0.1,
        0.,
        [0.; 4],
        0.
    ));
    assert_eq!(shown(&mut session, 0.05).0[5], 0.4);
    assert_eq!(shown(&mut session, 0.15).0[5], 0.75);
}

#[test]
fn a_broken_row_is_refused() {
    assert_eq!(rested().play_keyframes(BOX, "AAAA", 0., false), None);
}

#[cfg(all(exact_native, exact_android_canvas, exact_android_keyframes))]
#[test]
fn the_canvas_gets_the_keyframes_with_the_resting_styles_and_then_without() {
    use exact_engine_api::{SafeAreaInsets, Viewport};
    let plan = contract::compile(
        r#"keyframes enter:
  from opacity=0 translate="0px 24px"
  to opacity=1 translate="0px 0px"
component App:
  state on = true
  action stop:
    on = false
  view:
    column:
      button "Stop" press=stop
      column opacity=0.5 translate="4px 0px" animation=(on ? "enter 300ms ease-out both" : "none") width=80 height=40
      column animation="enter 1s" -exact-animation-start-time=1000 width=80 height=40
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
    let start = session.deadline.clock.origin_ms().wrapping_add(1000) as i32;
    let rows = |bytes: &[u8]| {
        let mut at = bytes.windows(4).position(|w| w == b"MOTN").unwrap() + 4;
        let mut take = |n: usize| {
            at += n;
            &bytes[at - n..at]
        };
        let word = |bytes: &[u8]| u32::from_le_bytes(bytes.try_into().unwrap());
        let count = word(take(4));
        let rows = (0..count).map(|_| {
            take(16);
            let tx = f32::from_bits(word(take(4)));
            take(12);
            let flags = word(take(4));
            // The slot of the scale timing, the percentages and the angle.
            take(24 + 8 + 4);
            assert_eq!(flags & !128, 16 | 32 | 256);
            let wire = (flags & 128 != 0).then(|| {
                let len = word(take(4)) as usize;
                let row = std::str::from_utf8(take(len)).unwrap();
                let list = if tx == 0. {
                    let list = row.strip_prefix(&format!("@{start}:")).expect(row);
                    // The canvas adds the age before asking the player which tracks to await.
                    let timed = format!("@{start}:0:{list}");
                    assert_eq!(rested().tracks(BOX + 1, 0., Some(&timed)), "@enter\n");
                    list
                } else {
                    row
                };
                let motion = wire::decode_base64_wire(list).unwrap();
                (motion.enter[0].duration_ms, motion.enter[0].stops.len())
            });
            (tx, wire)
        });
        rows.collect::<Vec<_>>()
    };
    let first = rows(&session.take_and_acknowledge_delta().unwrap());
    assert_eq!(first, [(4., Some((300., 2))), (0., Some((1000., 2)))]);

    let snap = session.snapshot();
    let button = (snap.all_reading_order().into_iter())
        .map(|key| snap.item(key).unwrap().node)
        .find(|node| node.flags & exact_scene::flag::PRESSABLE != 0)
        .unwrap();
    assert!(session.press(snap.header.revision, button.node, button.generation, 100));
    let bytes = session.take_and_acknowledge_delta().unwrap();
    let start = bytes.windows(4).position(|w| w == b"MOTN").unwrap();
    let word = |i| u32::from_le_bytes(bytes[start + i..start + i + 4].try_into().unwrap());
    // One row, with the static translation and no keyframes.
    assert_eq!((word(4), f32::from_bits(word(24)), word(40)), (1, 4., 0));
}

const CARD: u64 = 7;

/// A linear fade from nothing over the first 64 dp that the card moves to the right.
fn follow(session: &mut HybridGestureSession, source: u32, still: bool) {
    follow_range(session, source, still, 0, 64.);
}

fn follow_range(
    session: &mut HybridGestureSession,
    source: u32,
    still: bool,
    percent_mask: u8,
    end: f32,
) {
    let fade = WireAnim {
        delay_ms: 0.,
        fill_mode: 3,
        stops: vec![stop(0., 0., [1., 1.]), stop(1., 1., [1., 1.])],
        ..enter()
    };
    let timeline = wire::WireTimeline {
        view: None,
        source,
        consumer: 1,
        horizontal: true,
        drag: true,
        percent_mask,
        range: [0., end],
        scope: Vec::new(),
    };
    let wire = encode_base64_motion(&[fade], &[], Some(&timeline)).unwrap();
    let played = session.play_keyframes(BOX, &wire, 0., still);
    assert_eq!(played, Some(true));
}

#[test]
fn knee_range_keeps_the_width_until_the_next_swipe() {
    let mut s = rested();
    s.set_still(true);
    assert_ne!(
        s.register_dsl(CARD, "swipe(both, knee=25%, haptic=both)"),
        0
    );
    follow_range(&mut s, CARD as u32, true, wire::KNEE_MASK, 100.);
    let sample = |s: &mut HybridGestureSession, phase, x, t| {
        s.step_pointer(1, phase, x, 0., t, 400., 100., &[CARD]);
        shown(s, t).0[5]
    };
    s.measure(CARD, 400.);
    sample(&mut s, 0, 0., 0.);
    sample(&mut s, 1, 12., 0.01);
    for (x, opacity, t) in [(50., 0.5, 0.1), (100., 1., 0.2), (80., 0.8, 0.3)] {
        assert_eq!(sample(&mut s, 1, 12. + x, t), opacity);
    }
    s.measure(CARD, 300.);
    assert_eq!(shown(&mut s, 0.31).0[5], 0.8);
    assert_eq!(s.take_haptics().len(), 2);
    assert_eq!(sample(&mut s, 2, 92., 0.4), 0.);
    assert!(s.take_commits().is_empty());
    s.measure(CARD, 300.);
    sample(&mut s, 0, 0., 0.5);
    sample(&mut s, 1, 12., 0.51);
    assert_eq!(sample(&mut s, 1, 87., 0.6), 1.);
    sample(&mut s, 2, 87., 0.7);
    assert_eq!(s.take_commits().len(), 1);
}

#[test]
fn keyframes_on_a_drag_move_with_the_finger_back_with_it_and_with_the_release() {
    for still in [false, true] {
        let mut session = rested();
        assert_ne!(session.register_dsl(CARD, "swipe(right, knee=64)"), 0);
        follow(&mut session, CARD as u32, still);
        assert_eq!(shown(&mut session, 0.).0[5], 0.);
        session.step_pointer(1, 0, 0., 0., 0., 100., 100., &[CARD]);
        session.step_pointer(1, 1, 12., 0., 0.01, 100., 100., &[CARD]);
        for (x, t) in [(44., 0.1), (60., 0.2), (28., 0.3)] {
            session.step_pointer(1, 1, x, 0., t, 100., 100., &[CARD]);
            let moved = session.sample_transform(CARD, t).0[0];
            assert!(moved > 8. && moved < 64., "{moved}");
            // The engine already stands at the time of the event, and the box asks for no frame.
            let (at, active) = shown(&mut session, t);
            assert_eq!((at[5], active), ((moved / 64. * 1e4).round() / 1e4, false));
        }
        session.step_pointer(1, 2, 28., 0., 0.4, 100., 100., &[CARD]);
        let mut settling = 0;
        for frame in 1..200 {
            let now = 0.4 + f64::from(frame) / 60.;
            let moved = session.sample_transform(CARD, now).0[0];
            settling += usize::from(moved > 1. && moved < 27.);
            let progress = (moved / 64.).clamp(0., 1.);
            assert!((shown(&mut session, now).0[5] - progress).abs() < 1e-3);
        }
        assert!(settling > 1, "the spring took no frame");
        assert_eq!(shown(&mut session, 4.).0[5], 0.);
    }
}

/// With the system's animations off, the fade follows the finger and a short drag is back at once.
#[test]
fn keyframes_on_a_drag_follow_the_finger_with_animations_off() {
    let mut session = rested();
    session.set_still(true);
    assert_ne!(session.register_dsl(CARD, "swipe(right, knee=64)"), 0);
    follow(&mut session, CARD as u32, true);
    session.step_pointer(1, 0, 0., 0., 0., 100., 100., &[CARD]);
    session.step_pointer(1, 1, 12., 0., 0.01, 100., 100., &[CARD]);
    for (moved, opacity, t) in [
        (16., 0.25, 0.1),
        (32., 0.5, 0.2),
        (64., 1., 0.3),
        (32., 0.5, 0.4),
    ] {
        session.step_pointer(1, 1, 12. + moved, 0., t, 100., 100., &[CARD]);
        assert_eq!(session.sample_transform(CARD, t).0[0], moved);
        let (at, active) = shown(&mut session, t);
        assert_eq!((at[5], active), (opacity, false));
    }
    session.step_pointer(1, 2, 44., 0., 0.6, 100., 100., &[CARD]);
    assert!(session.take_commits().is_empty());
    let (card, active) = session.sample_transform(CARD, 0.61);
    assert_eq!((card[0], active), (0., false));
    assert_eq!(shown(&mut session, 0.61).0[5], 0.);
}

#[test]
fn keyframes_on_a_drag_find_their_source_again_and_rest_without_one() {
    let mut session = rested();
    assert_ne!(session.register_dsl(CARD, "swipe(right, knee=64)"), 0);
    follow(&mut session, CARD as u32, false);
    assert_eq!(shown(&mut session, 0.).0[5], 0.);
    // The canvas registers a gesture anew when its text changes.
    session.detach_node(CARD);
    assert_eq!(shown(&mut session, 0.).0[5], 0.);
    assert_ne!(session.register_dsl(CARD, "swipe(both, knee=64)"), 0);
    session.step_pointer(1, 0, 0., 0., 0., 100., 100., &[CARD]);
    session.step_pointer(1, 1, 40., 0., 0.01, 100., 100., &[CARD]);
    session.step_pointer(1, 1, 50., 0., 0.02, 100., 100., &[CARD]);
    assert!(shown(&mut session, 0.02).0[5] > 0.1);
    // No drag has the name, so the box shows its own styles.
    follow(&mut session, 0, false);
    assert_eq!(shown(&mut session, 0.02), (REST, false));
    // Back on the clock.
    play(&mut session, &[enter()], 0.02, false);
    assert!(shown(&mut session, 0.1).1);
}

#[cfg(all(exact_native, exact_android_canvas, exact_android_keyframes))]
#[test]
fn a_box_follows_the_one_drag_that_its_scope_exports() {
    use exact_engine_api::{SafeAreaInsets, Viewport};
    let boot = |body: &str| {
        let plan = contract::compile(&format!(
            r#"keyframes show:
  from opacity=0
  to opacity=1
component App:
  state on = true
  action drop:
    on = false
  view:
    column timeline-scope="--grade":
      button "Drop" press=drop
{body}      column aria-label="Mark" width=8 height=8 animation="show 1s linear both" animation-timeline="--grade" animation-range="0px -64px"
"#
        ))
        .unwrap()
        .encode();
        let viewport = Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        };
        crate::Session::boot(
            &plan,
            1,
            viewport,
            SafeAreaInsets::default(),
            crate::FixedMeasure,
        )
        .unwrap()
    };
    let motions = |bytes: &[u8]| {
        let texts = (0..bytes.len().saturating_sub(4)).filter_map(|at| {
            let len = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
            let text = std::str::from_utf8(bytes.get(at + 4..(at + 4).checked_add(len)?)?).ok()?;
            text.starts_with("RVhLQ")
                .then(|| wire::decode_base64_wire(text).ok())?
        });
        texts.collect::<Vec<_>>()
    };
    // The last row that brings keyframes with a timeline, and the drag's node that it names.
    let source = |bytes: &[u8]| {
        let timeline = motions(bytes)
            .pop()
            .expect("no keyframes")
            .timeline
            .unwrap();
        assert_eq!((timeline.range, timeline.scope.len()), ([0., -64.], 0));
        (timeline.source, timeline.horizontal)
    };
    const CARD: &str = r#"      column gesture="swipe(both, knee=64)" -exact-drag-timeline="--grade x" width=80 height=40
"#;
    let node = |session: &crate::Session| {
        let snap = session.snapshot();
        let mut cards = (snap.all_reading_order().into_iter())
            .map(|key| snap.item(key).unwrap().node.node)
            .filter(|&id| snap.row::<exact_scene::Gesture>(id).is_some());
        cards.next().unwrap()
    };

    let press = |session: &mut crate::Session| {
        let snap = session.snapshot();
        let button = (snap.all_reading_order().into_iter())
            .map(|key| snap.item(key).unwrap().node)
            .find(|node| node.flags & exact_scene::flag::PRESSABLE != 0)
            .unwrap();
        assert!(session.press(snap.header.revision, button.node, button.generation, 100));
        session.take_and_acknowledge_delta().unwrap()
    };

    let mut one = boot(CARD);
    let bytes = one.take_and_acknowledge_delta().unwrap();
    assert_eq!(source(&bytes), (node(&one), true));

    #[cfg(exact_exit_motion)]
    {
        let mut fading = boot(&format!(
            r#"{CARD}      text "Static" opacity=(on ? 1 : 0.5) -exact-exit-animation="show 2s linear reverse"
      if !on:
        text "Tooltip" -exact-exit-animation="show 2s linear reverse"
        text "Saved" animation="show 1s both" animation-timeline="--grade" animation-range="0px 64px" -exact-exit-animation="show 2s linear reverse"
"#
        ));
        let initial = motions(&fading.take_and_acknowledge_delta().unwrap());
        assert_eq!(initial.len(), 1, "a full frame cannot resume an exit");
        let patch = press(&mut fading);
        let rows = motions(&patch);
        assert_eq!(rows.len(), 2);
        let saved = rows.iter().find(|r| !r.exit.is_empty()).unwrap();
        assert_eq!(saved.timeline.as_ref().unwrap().source, node(&fading));
        // The exit-only row has just the scale slot between the flags and the address.
        let start = patch.windows(4).position(|w| w == b"MOTN").unwrap();
        let mut bare = patch[start..]
            .windows(60)
            .enumerate()
            .filter(|(_, w)| w[32..36] == 2048_u32.to_le_bytes() && w[36..] == [0; 24]);
        let (at, header) = bare.next().expect("the new tip needs an address");
        assert!(bare.next().is_none(), "repainting a mounted box needs none");
        let id = u32::from_le_bytes(header[..4].try_into().unwrap());
        let (_, wire) = fading
            .snapshot()
            .row::<exact_scene::KeyframeAnim>(id)
            .unwrap();
        let tip = wire::decode_base64_wire(wire)
            .unwrap()
            .exit_address
            .unwrap();
        assert_ne!(saved.exit_address.as_ref().unwrap(), &tip);
        let bytes = &patch[start + at + header.len()..];
        assert_eq!(bytes[..4], (tip.len() as u32).to_le_bytes());
        assert_eq!(bytes[4..4 + tip.len()], tip);
    }

    // Two drags of one name, or none, leave the name without a drag.
    for body in [&*CARD.repeat(2), ""] {
        let bytes = boot(body).take_and_acknowledge_delta().unwrap();
        assert_eq!(source(&bytes).0, 0, "{body}");
    }
    // A scope inside keeps its own drag from the one outside.
    let scope = r#"column timeline-scope="--grade":"#;
    let inner = format!("      {scope}\n  {CARD}");
    let bytes = boot(&inner).take_and_acknowledge_delta().unwrap();
    assert_eq!(source(&bytes).0, 0);

    // The box hears of a drag that goes, though its own styles stay as they are.
    let mut going = boot(&format!("      if on:\n  {CARD}"));
    let bytes = going.take_and_acknowledge_delta().unwrap();
    assert_ne!(source(&bytes).0, 0);
    assert_eq!(source(&press(&mut going)).0, 0);

    // A change that moves no box in the tree sends only the row that it changes, still bound.
    let rows = |bytes: &[u8]| bytes.windows(5).filter(|at| at == b"RVhLQ").count();
    let inside = r#"        column width=8 height=8 translate=(on ? "0px 0px" : "9px 0px") animation="show 1s linear both" animation-timeline="--grade" animation-range="0px -64px"
"#;
    let mut turning = boot(&format!("{CARD}{inside}"));
    assert_eq!(rows(&turning.take_and_acknowledge_delta().unwrap()), 2);
    let bytes = press(&mut turning);
    assert_eq!((rows(&bytes), source(&bytes).0), (1, node(&turning)));
    let mut painting = boot(&format!(
        "{CARD}      column width=9 height=9 background-color=(on ? \"red\" : \"blue\")\n"
    ));
    assert_eq!(rows(&painting.take_and_acknowledge_delta().unwrap()), 1);
    assert_eq!(rows(&press(&mut painting)), 0);
}

#[cfg(all(exact_native, exact_android_canvas, exact_android_keyframes))]
#[test]
fn keyframes_that_start_as_a_box_moves_reach_the_canvas() {
    use exact_engine_api::{SafeAreaInsets, Viewport};
    let plan = contract::compile(
        r#"keyframes enter:
  from opacity=0
  to opacity=1
component App:
  state step = 0
  action next:
    step = step + 1
  view:
    column width=390 height=800 position="relative":
      button "Next" press=next width=80 height=40
      column position="absolute" left=(step * 10) top=80 width=80 height=40 background-color="red" animation=(step > 2 ? "enter 1s" : "none")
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
    session.take_and_acknowledge_delta().unwrap();
    let mut tags = Vec::new();
    let mut last = Vec::new();
    for at in [100, 200, 300] {
        let snap = session.snapshot();
        let button = (snap.all_reading_order().into_iter())
            .map(|key| snap.item(key).unwrap().node)
            .find(|node| node.flags & exact_scene::flag::PRESSABLE != 0)
            .unwrap();
        assert!(session.press(snap.header.revision, button.node, button.generation, at));
        last = session.take_and_acknowledge_delta().unwrap();
        tags.push(last[12]);
    }
    // The second move is a packed frame of positions, which has no room for a motion row.
    assert_eq!(tags, [0, 2, 0]);
    assert!(last.windows(4).any(|w| w == b"MOTN"));
}

#[test]
fn awning_uses_the_players_clock_and_the_planners_samples() {
    let plan = contract::compile(
        r#"keyframes sway:
  0% transform="skewX(-3deg) scaleY(1.06)"
  35% transform="skewX(2deg) scaleY(1)"
  65% transform="skewX(-1deg) scaleY(1)"
  100% transform="skewX(0deg) scaleY(1)"
component App:
  view:
    box animation="sway 1s linear both"
"#,
    )
    .unwrap();
    let text = "sway 1s linear both";
    let Some(exact_core_plan::Declaration::KeyframeAnims(entries)) =
        exact_core_plan::parse_keyframe_animation(&plan, false, &exact_plan::Value::str(text))
    else {
        panic!()
    };
    let entry = &entries.entries()[0];
    let mut session = rested();
    let sway = WireAnim {
        name: "sway".into(),
        duration_ms: 1000.,
        delay_ms: 0.,
        fill_mode: 3,
        transform_stops: entry.transform_stops,
        transforms: entry
            .samples(None)
            .iter()
            .map(|s| s.map(f32::from_bits))
            .collect(),
        stops: [0., 0.35, 0.65, 1.].map(|t| stop(t, 1., [1., 1.])).into(),
        ..enter()
    };
    let first = WireAnim {
        infinite: true,
        paused: true,
        ..enter()
    };
    let wire = encode_base64_wire(&[first, sway], &[]).unwrap();
    assert_eq!(session.play_keyframes(BOX, &wire, 0., false), Some(false));
    for (time, angle, height) in [
        (0., -3_f64, 1.06),
        (0.175, -0.5, 1.03),
        (0.35, 2., 1.),
        (0.65, -1., 1.),
        (1., 0., 1.),
    ] {
        assert_eq!(shown(&mut session, time).1, time < 1.);
        let [_, _, c, d, _, _] = session.sample_list(BOX).unwrap();
        assert!((c - angle.to_radians().tan() * height).abs() < 1e-6 && (d - height).abs() < 1e-6);
    }
    session.detach_node(BOX);
    assert!(session.sample_list(BOX).is_none());
    let mut session = rested();
    assert_eq!(session.play_keyframes(BOX, &wire, 0., true), Some(false));
    assert!(!shown(&mut session, 0.).1);
    assert_eq!(session.sample_list(BOX), Some([1., 0., 0., 1., 0., 0.]));
    assert_eq!(session.play_keyframes(BOX, "", 0., true), Some(false));
    assert!(!session.lists.contains_key(&BOX));
    let mut animation = entry.animation();
    animation.easing = Easing::Steps {
        count: 2,
        position: exact_motion::StepPosition::JumpEnd,
    };
    let clock = ListTrack {
        index: 0,
        stops: 0b1111,
        samples: vec![[0.; 7], [1.; 7]],
    };
    for (time, expected) in [(0.17, 0.), (0.18, 0.175), (0.4, 0.35), (0.55, 0.5)] {
        assert!((clock.sample(&animation, time).unwrap()[0] - expected).abs() < 1e-6);
    }
}

#[cfg(all(
    exact_native,
    exact_android_canvas,
    exact_android_keyframes,
    exact_transforms,
    exact_box_transforms
))]
mod list_wire {
    use super::*;

    fn hinge() -> String {
        use exact_engine_api::Viewport;
        let plan = contract::compile(r#"keyframes fade:
  from opacity=1
  to opacity=0
keyframes hinge:
  from transform="skewX(0deg)" scale=1 rotate="0deg" translate="0px 0px"
  to transform="skewX(45deg)" scale=2 rotate="30deg" translate="8px 4px"
component App:
  view:
    box width=200 height=80 transform-origin="50% 0" animation="fade 4s linear infinite, hinge 1s linear both"
"#).unwrap().encode();
        let viewport = Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        };
        let mut host =
            crate::Session::boot(&plan, 1, viewport, Default::default(), crate::FixedMeasure)
                .unwrap();
        host.take_and_acknowledge_delta().unwrap();
        let snap = host.snapshot();
        let (_, wire) = snap
            .all_reading_order()
            .into_iter()
            .find_map(|id| snap.row::<exact_scene::KeyframeAnim>(id))
            .unwrap();
        wire.clone()
    }

    #[test]
    fn holds_the_pivot_and_uses_the_surviving_clock() {
        let wire = hinge();
        for still in [false, true] {
            let mut session = rested();
            assert_eq!(session.play_keyframes(BOX, &wire, 0., still), Some(false));
            let (pose, active) = shown(&mut session, 0.5);
            let t = if still { 1. } else { 0.5 };
            assert_eq!(active, !still);
            assert_eq!(&pose[..5], &[8. * t, 0., 1. + t, 1. + t, 30. * t]);
            let matrix = session.sample_list(BOX).unwrap();
            assert!((matrix[2] - (45. * t).to_radians().tan()).abs() < 1e-5);
            assert_eq!(session.play_keyframes(BOX, "", 0.5, still), Some(false));
            assert!(!session.lists.contains_key(&BOX));
            assert!(session.sample_list(BOX).is_none());
        }
    }

    #[test]
    #[ignore = "loads the canvas JNI library into a desktop JVM"]
    fn samples_all_fifteen_slots() {
        let java =
            std::path::PathBuf::from(std::env::var_os("JAVA_HOME").unwrap()).join("bin/java");
        let library = std::env::var_os("EXACT_ANDROID_JNI").unwrap();
        let result = std::process::Command::new(java)
            .arg("tests/jvm/ListSample.java")
            .arg(library)
            .arg(hinge())
            .status()
            .unwrap();
        assert!(result.success());
    }
}

#[test]
fn a_note_keeps_the_take_time() {
    let mut session = rested();
    let mut note = enter();
    note.duration_ms = 1000.;
    note.delay_ms = 0.;
    let mut sample = |now: f64, elapsed: i32, paused: bool, fill: u8, start: u32| {
        note.paused = paused;
        note.fill_mode = fill;
        let wire = encode_base64_wire(&[note.clone()], &[]).unwrap();
        let wire = format!("@{start}:{elapsed}:{wire}");
        assert_eq!(session.play_keyframes(BOX, &wire, now, false), Some(false));
        shown(&mut session, now)
    };
    assert_eq!(sample(0., 300, false, 0, 1000).0[0], 30.);
    let held = sample(0.1, 400, true, 0, 1000);
    assert_eq!((held.0[0], held.1), (40., false));
    assert_eq!(sample(0.2, 650, true, 0, 1000), held);
    assert_eq!(sample(0.3, 750, false, 0, 1000).0[0], 75.);
    assert_eq!(sample(0.4, -150, false, 0, 2000), (REST, true));
    assert_eq!(sample(0.4, -150, false, 3, 2000).0[0], 0.);
    assert_eq!(shown(&mut session, 0.85).0[0], 30.);
}

#[test]
fn a_second_paused_note_joins_the_take_at_its_own_mount() {
    let mut session = rested();
    let mut note = enter();
    note.duration_ms = 1000.;
    note.delay_ms = 0.;
    note.paused = true;
    let mut fade = note.clone();
    fade.name = "fade".into();
    for stop in &mut fade.stops {
        stop.translate = None;
    }
    for (age, list) in [(300, vec![note.clone()]), (600, vec![note, fade])] {
        let wire = encode_base64_wire(&list, &[]).unwrap();
        let row = format!("@1000:{age}:{wire}");
        assert_eq!(
            session.play_keyframes(BOX, &row, f64::from(age) / 1000., false),
            Some(false)
        );
    }
    let (pose, active) = shown(&mut session, 1.);
    assert_eq!((pose[0], pose[5], active), (30., 0.6, false));
}
