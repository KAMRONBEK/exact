//! W1 seeded tests for `LLP 1215.003` D2 (`GestureCommit` single-source projection).

use exact_motion::gesture::{
    GestureCommit, GestureCommitKind, GestureProgramEvent, GestureRuntime, PointerPhase,
    PointerSample, COMMIT_WIRE_DETENT_RELEASE, COMMIT_WIRE_HEIGHT_RELEASE, COMMIT_WIRE_SWIPE_LEFT,
    COMMIT_WIRE_SWIPE_RIGHT, COMMIT_WIRE_TRANSFORM_RELEASE,
};
use exact_motion::{Change, Engine, Property, Value};

fn seed_all(engine: &mut Engine, node: u64, height: Option<f64>) {
    for (p, v) in [
        (Property::Translate, Value::new(0.0, 0.0)),
        (Property::Scale, Value::new(1.0, 0.0)),
        (Property::Rotate, Value::new(0.0, 0.0)),
        (Property::Opacity, Value::new(1.0, 0.0)),
    ] {
        engine
            .observe(Change {
                node,
                property: p,
                value: v,
                velocity: None,
            })
            .unwrap();
    }
    if let Some(h) = height {
        engine
            .observe(Change {
                node,
                property: Property::Height,
                value: Value::scalar(h),
                velocity: None,
            })
            .unwrap();
    }
    engine.frame();
}

fn commits(evs: &[GestureProgramEvent]) -> Vec<GestureCommit> {
    evs.iter()
        .filter_map(|e| match e {
            GestureProgramEvent::Commit(c) => Some(c.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_drawer_release_uses_the_last_contact_position() {
    fn drag(moves: &[(f64, f64)], phase: PointerPhase) -> Vec<GestureCommit> {
        let mut engine = Engine::new();
        let mut runtime = GestureRuntime::new();
        seed_all(&mut engine, 3, Some(100.0));
        runtime
            .register_dsl(3, "height-drag(min=60, max=340, detents=100 280)")
            .unwrap();
        let sample = |phase, y, time| PointerSample::new(7, phase, 50.0, y, time);
        runtime
            .step_down(sample(PointerPhase::Down, 230.0, 0.0), &[3], &mut engine)
            .unwrap();
        for &(y, time) in moves {
            runtime
                .step(sample(PointerPhase::Move, y, time), &mut engine)
                .unwrap();
        }
        commits(
            &runtime
                .step(sample(phase, 55.0, 0.16), &mut engine)
                .unwrap(),
        )
    }

    let moves = [(220.0, 0.01), (220.0, 0.12), (55.0, 0.16)];
    let reference = drag(&moves, PointerPhase::Up);
    assert!(matches!(reference.as_slice(), [GestureCommit {
        node: 3, kind: GestureCommitKind::HeightRelease { height, velocity }
    }] if *height == 280.0 && *velocity > 0.0));
    assert_eq!(drag(&moves[..2], PointerPhase::Up), reference);
    assert!(drag(&[], PointerPhase::Up).is_empty());
    for phase in [PointerPhase::Cancel, PointerPhase::LostCapture] {
        assert!(drag(&moves[..2], phase).is_empty());
    }
}

#[test]
fn seeded_gesture_commit_projection_and_cancel_refusal() {
    // 1. Commit-less swipe(both, knee=64) with zero release velocity resolves exact direction from projection!
    let mut engine = Engine::new();
    let mut rt = GestureRuntime::new();
    seed_all(&mut engine, 1, None);
    rt.register_dsl(1, "swipe(both, knee=64)").unwrap();

    // Drag left past knee (-80), dwell 120ms so velocity ~= 0, then release -> SwipeLeft!
    rt.step_down(
        PointerSample::new(1, PointerPhase::Down, 200.0, 50.0, 0.0),
        &[1],
        &mut engine,
    )
    .unwrap();
    rt.step(
        PointerSample::new(1, PointerPhase::Move, 180.0, 50.0, 0.01),
        &mut engine,
    )
    .unwrap();
    rt.step(
        PointerSample::new(1, PointerPhase::Move, 110.0, 50.0, 0.04),
        &mut engine,
    )
    .unwrap();
    let evs = rt
        .step(
            PointerSample::new(1, PointerPhase::Up, 110.0, 50.0, 0.20),
            &mut engine,
        )
        .unwrap();
    let cs = commits(&evs);
    assert_eq!(cs.len(), 1);
    assert_eq!(cs[0].node, 1);
    assert_eq!(cs[0].kind, GestureCommitKind::SwipeLeft);
    assert_eq!(cs[0].wire_id(), COMMIT_WIRE_SWIPE_LEFT);
    assert_eq!(cs[0].format_payload(), "");

    // Sub-knee release -> ZERO commits!
    rt.step_down(
        PointerSample::new(2, PointerPhase::Down, 200.0, 50.0, 0.50),
        &[1],
        &mut engine,
    )
    .unwrap();
    rt.step(
        PointerSample::new(2, PointerPhase::Move, 210.0, 50.0, 0.51),
        &mut engine,
    )
    .unwrap();
    rt.step(
        PointerSample::new(2, PointerPhase::Move, 235.0, 50.0, 0.52),
        &mut engine,
    )
    .unwrap();
    let sub = rt
        .step(
            PointerSample::new(2, PointerPhase::Up, 235.0, 50.0, 0.54),
            &mut engine,
        )
        .unwrap();
    assert!(commits(&sub).is_empty(), "sub-knee swipe must never commit");

    // Cancel past knee -> ZERO commits!
    rt.step_down(
        PointerSample::new(3, PointerPhase::Down, 200.0, 50.0, 1.00),
        &[1],
        &mut engine,
    )
    .unwrap();
    rt.step(
        PointerSample::new(3, PointerPhase::Move, 212.0, 50.0, 1.01),
        &mut engine,
    )
    .unwrap();
    rt.step(
        PointerSample::new(3, PointerPhase::Move, 320.0, 50.0, 1.03),
        &mut engine,
    )
    .unwrap();
    let cancelled = rt
        .step(
            PointerSample::new(3, PointerPhase::Cancel, 320.0, 50.0, 1.05),
            &mut engine,
        )
        .unwrap();
    assert!(
        commits(&cancelled).is_empty(),
        "Cancel must never emit GestureCommit"
    );

    // Swipe right past knee -> SwipeRight!
    rt.step_down(
        PointerSample::new(4, PointerPhase::Down, 200.0, 50.0, 1.50),
        &[1],
        &mut engine,
    )
    .unwrap();
    rt.step(
        PointerSample::new(4, PointerPhase::Move, 212.0, 50.0, 1.51),
        &mut engine,
    )
    .unwrap();
    rt.step(
        PointerSample::new(4, PointerPhase::Move, 290.0, 50.0, 1.53),
        &mut engine,
    )
    .unwrap();
    let right = rt
        .step(
            PointerSample::new(4, PointerPhase::Up, 290.0, 50.0, 1.55),
            &mut engine,
        )
        .unwrap();
    let cs_r = commits(&right);
    assert_eq!(cs_r.len(), 1);
    assert_eq!(cs_r[0].kind, GestureCommitKind::SwipeRight);
    assert_eq!(cs_r[0].wire_id(), COMMIT_WIRE_SWIPE_RIGHT);

    // 2. Detent sheet (translate) -> DetentRelease(target, velocity); LostCapture -> ZERO commits!
    seed_all(&mut engine, 2, None);
    rt.register_dsl(2, "detents(translate, -240, -120, 0, resistance=0.2)")
        .unwrap();
    rt.step_down(
        PointerSample::new(5, PointerPhase::Down, 100.0, 300.0, 2.00),
        &[2],
        &mut engine,
    )
    .unwrap();
    rt.step(
        PointerSample::new(5, PointerPhase::Move, 100.0, 150.0, 2.04),
        &mut engine,
    )
    .unwrap();
    let lost = rt
        .step(
            PointerSample::new(5, PointerPhase::LostCapture, 100.0, 150.0, 2.05),
            &mut engine,
        )
        .unwrap();
    assert!(commits(&lost).is_empty(), "LostCapture must never commit");

    rt.step_down(
        PointerSample::new(6, PointerPhase::Down, 100.0, 300.0, 2.50),
        &[2],
        &mut engine,
    )
    .unwrap();
    rt.step(
        PointerSample::new(6, PointerPhase::Move, 100.0, 280.0, 2.51),
        &mut engine,
    )
    .unwrap();
    rt.step(
        PointerSample::new(6, PointerPhase::Move, 100.0, 150.0, 2.54),
        &mut engine,
    )
    .unwrap();
    let detent_end = rt
        .step(
            PointerSample::new(6, PointerPhase::Up, 100.0, 150.0, 2.56),
            &mut engine,
        )
        .unwrap();
    let dc = commits(&detent_end);
    assert_eq!(dc.len(), 1);
    assert_eq!(dc[0].wire_id(), COMMIT_WIRE_DETENT_RELEASE);
    match &dc[0].kind {
        GestureCommitKind::DetentRelease { target, velocity } => {
            assert!((*target - (-240.0)).abs() < 1e-6, "target={target}");
            assert!(velocity.is_finite());
        }
        other => panic!("expected DetentRelease, got {other:?}"),
    }

    // 3. Height detents -> HeightRelease(height, velocity) with wire ID 12.
    seed_all(&mut engine, 3, Some(100.0));
    rt.register_dsl(3, "detents(height, 100, 300, 500, resistance=0.2)")
        .unwrap();
    rt.step_down(
        PointerSample::new(7, PointerPhase::Down, 100.0, 100.0, 3.00),
        &[3],
        &mut engine,
    )
    .unwrap();
    rt.step(
        PointerSample::new(7, PointerPhase::Move, 100.0, 120.0, 3.01),
        &mut engine,
    )
    .unwrap();
    rt.step(
        PointerSample::new(7, PointerPhase::Move, 100.0, 320.0, 3.04),
        &mut engine,
    )
    .unwrap();
    let h_end = rt
        .step(
            PointerSample::new(7, PointerPhase::Up, 100.0, 320.0, 3.06),
            &mut engine,
        )
        .unwrap();
    let hc = commits(&h_end);
    assert_eq!(hc.len(), 1);
    assert_eq!(hc[0].wire_id(), COMMIT_WIRE_HEIGHT_RELEASE);
    assert!(matches!(
        hc[0].kind,
        GestureCommitKind::HeightRelease { height, velocity } if height >= 300.0 && velocity.is_finite()
    ));

    // 4. photo-transform coalesces Translate + Scale into ONE TransformRelease(x, y, scale, vx, vy, vscale)!
    seed_all(&mut engine, 4, None);
    rt.register_dsl(4, "photo-transform(min-scale=0.6, max-scale=3.0)")
        .unwrap();
    rt.step_down(
        PointerSample::new(10, PointerPhase::Down, -40.0, 0.0, 4.00),
        &[4],
        &mut engine,
    )
    .unwrap();
    rt.step_down(
        PointerSample::new(11, PointerPhase::Down, 40.0, 0.0, 4.005),
        &[4],
        &mut engine,
    )
    .unwrap();
    rt.step(
        PointerSample::new(10, PointerPhase::Move, -70.0, 10.0, 4.03),
        &mut engine,
    )
    .unwrap();
    rt.step(
        PointerSample::new(11, PointerPhase::Move, 90.0, 10.0, 4.035),
        &mut engine,
    )
    .unwrap();
    let mut tc = Vec::new();
    tc.extend(commits(
        &rt.step(
            PointerSample::new(10, PointerPhase::Up, -70.0, 10.0, 4.05),
            &mut engine,
        )
        .unwrap(),
    ));
    tc.extend(commits(
        &rt.step(
            PointerSample::new(11, PointerPhase::Up, 90.0, 10.0, 4.06),
            &mut engine,
        )
        .unwrap(),
    ));
    assert_eq!(
        tc.len(),
        1,
        "photo-transform must coalesce Translate+Scale into exactly ONE commit"
    );
    assert_eq!(tc[0].wire_id(), COMMIT_WIRE_TRANSFORM_RELEASE);
    match &tc[0].kind {
        GestureCommitKind::TransformRelease {
            x,
            y,
            scale,
            vx,
            vy,
            vscale,
        } => {
            assert!(x.is_finite() && y.is_finite());
            assert!(*scale > 1.2 && *scale <= 3.0, "scale={scale}");
            assert!(vx.is_finite() && vy.is_finite() && vscale.is_finite());
            let parts: Vec<f64> = tc[0]
                .format_payload()
                .split(',')
                .map(|p| p.parse().unwrap())
                .collect();
            assert_eq!(parts, vec![*x, *y, *scale, *vx, *vy, *vscale]);
        }
        other => panic!("expected TransformRelease, got {other:?}"),
    }

    // 5. Seeded invalid domain check: scale <= 0 or NaN is refused by is_valid().
    let bad = GestureCommit {
        node: 4,
        kind: GestureCommitKind::TransformRelease {
            x: 0.0,
            y: 0.0,
            scale: 0.0,
            vx: 0.0,
            vy: 0.0,
            vscale: 0.0,
        },
    };
    assert!(!bad.is_valid(), "W1 seed: scale=0 must be refused");
}

#[test]
fn a_pan_moves_the_node_from_where_it_catches_it() {
    fn presented(events: &[GestureProgramEvent]) -> Option<Value> {
        events.iter().rev().find_map(|e| match e {
            GestureProgramEvent::Present { value, .. } => Some(*value),
            _ => None,
        })
    }

    let mut engine = Engine::new();
    let mut rt = GestureRuntime::new();
    seed_all(&mut engine, 8, None);
    let authored = Value::four(40.0, -12.0, 10.0, -5.0);
    engine
        .observe(Change {
            node: 8,
            property: Property::Translate,
            value: authored,
            velocity: None,
        })
        .unwrap();
    engine.frame();
    rt.register_dsl(8, "pan(any)").unwrap();

    let sample = |phase, x, y, time| PointerSample::new(1, phase, x, y, time);
    rt.step_down(
        sample(PointerPhase::Down, 10.0, 10.0, 0.0),
        &[8],
        &mut engine,
    )
    .unwrap();
    let began = rt
        .step(sample(PointerPhase::Move, 30.0, 10.0, 0.016), &mut engine)
        .unwrap();
    assert_eq!(presented(&began), Some(authored));
    let moved = rt
        .step(sample(PointerPhase::Move, 45.0, 15.0, 0.032), &mut engine)
        .unwrap();
    let held = Value::four(55.0, -7.0, 10.0, -5.0);
    assert_eq!(presented(&moved), Some(held));
    assert_eq!(engine.value(8, Property::Translate), Some(held));
    rt.step(sample(PointerPhase::Up, 45.0, 15.0, 0.048), &mut engine)
        .unwrap();

    // Catch the released node in flight.
    rt.step_down(
        sample(PointerPhase::Down, 100.0, 100.0, 0.08),
        &[8],
        &mut engine,
    )
    .unwrap();
    engine.advance(0.1).unwrap();
    let caught = engine.value(8, Property::Translate).unwrap();
    assert!(caught.x > 1.0, "already at rest: {caught:?}");
    let began = rt
        .step(sample(PointerPhase::Move, 120.0, 100.0, 0.1), &mut engine)
        .unwrap();
    assert_eq!(presented(&began), Some(caught));
}

#[test]
fn a_released_pan_settles_where_the_style_puts_the_node() {
    let start = Value::four(160.0, -20.0, 10.0, -5.0);
    let other = Value::four(40.0, 12.0, 0.0, 25.0);
    // The style can change while the finger holds the node.
    for (still, edit) in [(false, None), (false, Some(other)), (true, Some(other))] {
        for phase in [PointerPhase::Up, PointerPhase::Cancel] {
            let mut engine = Engine::new();
            let mut rt = GestureRuntime::new();
            engine.set_still(still);
            let place = |engine: &mut Engine, value| {
                let change = Change {
                    node: 8,
                    property: Property::Translate,
                    value,
                    velocity: None,
                };
                engine.observe(change).unwrap();
                engine.frame();
            };
            place(&mut engine, start);
            rt.register_dsl(8, "pan(any)").unwrap();
            let sample = |phase, x, time| PointerSample::new(1, phase, x, 10.0, time);
            rt.step_down(sample(PointerPhase::Down, 10.0, 0.0), &[8], &mut engine)
                .unwrap();
            for (x, time) in [(30.0, 0.016), (90.0, 0.032)] {
                rt.step(sample(PointerPhase::Move, x, time), &mut engine)
                    .unwrap();
            }
            let held = engine.value(8, Property::Translate).unwrap();
            assert_eq!(held.x, start.x + 60.0);
            if let Some(value) = edit {
                place(&mut engine, value);
                assert_eq!(engine.value(8, Property::Translate), Some(held));
            }
            let events = rt.step(sample(phase, 90.0, 0.2), &mut engine).unwrap();
            let target = events.iter().find_map(|e| match e {
                GestureProgramEvent::Lifecycle {
                    committed_target, ..
                } => Some(*committed_target),
                _ => None,
            });
            let authored = edit.unwrap_or(start);
            let up = phase == PointerPhase::Up;
            assert_eq!(target, Some(up.then_some(authored)));
            assert_eq!(
                engine.is_active(8, Property::Translate),
                up && !still,
                "a release springs"
            );
            engine.advance(5.0).unwrap();
            assert_eq!(engine.value(8, Property::Translate), Some(authored));
        }
    }
}

#[test]
fn seeded_compound_recognizer_commits_doubletap_longpress_and_sequence_pan() {
    let mut engine = Engine::new();
    let mut rt = GestureRuntime::new();

    // 1. simultaneous(photo-transform, tap(taps=2)) -> DoubleTap on 2 taps, 0 on 1 tap.
    seed_all(&mut engine, 5, None);
    rt.register_dsl(
        5,
        "photo-transform(min-scale=0.6, max-scale=3.0); tap(taps=2); simultaneous(0, 1)",
    )
    .unwrap();
    rt.step_down(
        PointerSample::new(1, PointerPhase::Down, 50.0, 50.0, 1.00),
        &[5],
        &mut engine,
    )
    .unwrap();
    let one_tap = commits(
        &rt.step(
            PointerSample::new(1, PointerPhase::Up, 50.0, 50.0, 1.04),
            &mut engine,
        )
        .unwrap(),
    );
    assert!(one_tap.is_empty(), "single tap must not commit DoubleTap");
    rt.step_down(
        PointerSample::new(2, PointerPhase::Down, 51.0, 50.0, 1.12),
        &[5],
        &mut engine,
    )
    .unwrap();
    let two_tap = commits(
        &rt.step(
            PointerSample::new(2, PointerPhase::Up, 52.5, 49.0, 1.16),
            &mut engine,
        )
        .unwrap(),
    );
    assert_eq!(two_tap.len(), 1);
    assert_eq!(two_tap[0].node, 5);
    assert_eq!(two_tap[0].format_payload(), "52.5,49");

    // 2. sequence(long-press(duration=0.35), pan) -> early release emits 0 commits;
    //    holding 0.36s emits LongPress + Medium haptic; dragging + Up emits PanRelease(vx, vy).
    seed_all(&mut engine, 6, None);
    rt.register_dsl(6, "long-press(duration=0.35); pan; sequence(0, 1)")
        .unwrap();
    rt.step_down(
        PointerSample::new(3, PointerPhase::Down, 20.0, 20.0, 2.00),
        &[6],
        &mut engine,
    )
    .unwrap();
    assert!(rt.next_deadline().is_some());
    let early = commits(
        &rt.step(
            PointerSample::new(3, PointerPhase::Up, 20.0, 20.0, 2.15),
            &mut engine,
        )
        .unwrap(),
    );
    assert!(early.is_empty(), "early release must not fire LongPress");

    rt.step_down(
        PointerSample::new(4, PointerPhase::Down, 20.0, 20.0, 3.00),
        &[6],
        &mut engine,
    )
    .unwrap();
    let hold_evs = rt.advance(3.36, &mut engine).unwrap();
    assert!(
        hold_evs
            .iter()
            .any(|e| matches!(e, GestureProgramEvent::Haptic(_))),
        "long-press must emit haptic cue"
    );
    let lp = commits(&hold_evs);
    assert_eq!(lp.len(), 1);
    assert_eq!(lp[0].kind, GestureCommitKind::LongPress);

    // Drag after long-press -> translates live, then Up emits PanRelease!
    let drag_evs = rt
        .step(
            PointerSample::new(4, PointerPhase::Move, 80.0, 110.0, 3.42),
            &mut engine,
        )
        .unwrap();
    assert!(
        drag_evs
            .iter()
            .any(|e| matches!(e, GestureProgramEvent::Present { .. })),
        "sequenced pan must stream live Present translation"
    );
    let rel = commits(
        &rt.step(
            PointerSample::new(4, PointerPhase::Up, 120.0, 140.0, 3.46),
            &mut engine,
        )
        .unwrap(),
    );
    assert_eq!(rel.len(), 1);
    // The contact's last 40 ms: (80, 110) to (120, 140).
    assert!(
        matches!(
            rel[0].kind,
            GestureCommitKind::PanRelease { vx, vy, dx: 40.0, dy: 30.0, clause: 1 }
                if (vx - 1000.0).abs() < 1.0 && (vy - 750.0).abs() < 1.0
        ),
        "{:?}",
        rel[0].kind
    );
}

#[test]
fn photo_paging_only_commits_a_one_finger_pan() {
    use exact_motion::gesture::PlatformFeel;
    use GestureCommitKind::{PanRelease, TransformRelease};
    use PointerPhase::{Cancel, Down, LostCapture, Move, Up};
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Touch {
        Drag,
        Brief,
        Coincident,
        Pinch,
        FirstUp,
        Replace(PointerPhase),
        Interrupt(PointerPhase),
        OffAxis(PointerPhase),
    }
    use Touch::*;
    for feel in [
        PlatformFeel::ios(),
        PlatformFeel::android(),
        PlatformFeel::web(),
    ] {
        for pan in ["pan(x)", "pan(x,pointers=1..2)"] {
            let mut engine = Engine::new();
            let mut rt = GestureRuntime::new();
            rt.set_platform_feel(feel);
            let ids = rt
                .register_dsl(
                    1,
                    &format!(
                        "{pan}; photo-transform(cx=100,cy=50); pinch(min-delta=0);
                 simultaneous(0,1); simultaneous(1,2); exclusive(2,0)"
                    ),
                )
                .unwrap();
            // A clean drag after every case checks that the same runtime rearms.
            for (index, touch) in [
                Brief,
                Coincident,
                Pinch,
                FirstUp,
                Interrupt(Cancel),
                Interrupt(LostCapture),
                OffAxis(Cancel),
                OffAxis(LostCapture),
                Replace(Up),
                Replace(Cancel),
                Replace(LostCapture),
            ]
            .into_iter()
            .flat_map(|touch| [touch, Drag])
            .enumerate()
            {
                seed_all(&mut engine, 1, None);
                engine
                    .observe(Change {
                        node: 1,
                        property: Property::Translate,
                        value: Value::new(25., 0.),
                        velocity: None,
                    })
                    .unwrap();
                engine.frame();
                let mut releases = Vec::new();
                let mut step = |id, phase, x, t: f64| {
                    // An initial vertical move fails the horizontal pan before the pinch begins.
                    let y = if matches!(touch, OffAxis(_)) && t == 0. {
                        14.
                    } else {
                        50.
                    };
                    let sample = PointerSample::new(id, phase, x, y, t + index as f64 * 2.);
                    let events = if phase == Down {
                        rt.step_down(sample, &[1], &mut engine)
                    } else {
                        rt.step(sample, &mut engine)
                    }
                    .unwrap();
                    // A competing write can be invisible in the final release value.
                    for event in &events {
                        if let GestureProgramEvent::Present {
                            program_id,
                            property: Property::Translate,
                            ..
                        } = event
                        {
                            assert_eq!(*program_id, ids[1]);
                        }
                    }
                    let kinds = commits(&events).into_iter().map(|c| c.kind);
                    // The guard reports its own pinch, which the page does not hear.
                    let guard =
                        |kind: &GestureCommitKind| matches!(kind, GestureCommitKind::Pinch(_));
                    releases.extend(kinds.filter(|kind| !guard(kind)));
                    engine.value(1, Property::Scale).unwrap().x
                };
                step(1, Down, 156., 0.);
                if touch == Brief {
                    step(2, Down, 236., 0.002);
                    step(2, Up, 236., 0.004);
                }
                // Cross every platform's threshold, then drag another 96 points.
                step(1, Move, 144., 0.01);
                step(1, Move, 48., 0.1);
                if !matches!(touch, Drag | Brief) {
                    let start = if touch == Coincident { 48. } else { 128. };
                    step(2, Down, start, 0.2);
                    if touch != Coincident {
                        assert!(step(2, Move, 224., 0.3) > 2.);
                        step(2, Move, 128., 0.4);
                    }
                    if let Replace(end) | Interrupt(end) | OffAxis(end) = touch {
                        step(1, end, 48., 0.5);
                        step(3, Down, 224., 0.6);
                        step(3, Move, 120., 0.7);
                        if matches!(touch, Interrupt(_) | OffAxis(_)) {
                            step(3, Up, 120., 0.8);
                            step(2, Up, start, 0.9);
                            assert!(releases.is_empty(), "{pan} {touch:?} {releases:?}");
                            continue;
                        }
                        // Both originals leave while their replacements overlap.
                        step(2, Up, start, 0.8);
                        step(4, Down, 224., 0.9);
                        step(4, Move, 210., 1.);
                        step(4, Move, 120., 1.1);
                        step(4, Up, 120., 1.2);
                        step(3, Up, 120., 1.3);
                        assert!(
                            matches!(releases.as_slice(), [TransformRelease { .. }]),
                            "{pan} {touch:?} {releases:?}"
                        );
                        continue;
                    }
                    if touch == FirstUp {
                        step(1, Up, 48., 0.5);
                    } else {
                        step(2, Up, start, 0.5);
                    }
                }
                if touch == FirstUp {
                    step(2, Up, 128., 0.7);
                } else {
                    step(1, Up, 48., 0.7);
                }
                let Some(TransformRelease { x, scale, .. }) = releases.pop() else {
                    panic!("{pan} {touch:?} expected transform release")
                };
                assert!(
                    (x + 71.).abs() < 1e-6 && (scale - 1.).abs() < 1e-6,
                    "{pan} {touch:?} {x} {scale}"
                );
                if touch == Drag {
                    assert!(
                        matches!(releases.as_slice(), [PanRelease { .. }]),
                        "{pan} {releases:?}"
                    );
                } else {
                    assert!(releases.is_empty(), "{pan} {touch:?} {releases:?}");
                }
            }
        }
    }
}

/// Drives one-finger travel from (100, 100), one move every 40 ms, then a pause and a lift.
/// `split` reports each move as that many samples. Returns the pan releases' `(dx, dy, clause)`.
fn photo_pans(
    feel: exact_motion::gesture::PlatformFeel,
    [x, y]: [&str; 2],
    path: &[[f64; 2]],
    split: u32,
) -> Vec<(f64, f64, u32)> {
    let mut engine = Engine::new();
    seed_all(&mut engine, 1, None);
    let mut rt = GestureRuntime::new();
    rt.set_platform_feel(feel);
    rt.register_dsl(
        1,
        &format!(
            "{x}; {y}; photo-transform(); pinch(min-delta=0); simultaneous(0,2);
             simultaneous(1,2); simultaneous(2,3); exclusive(3,0); exclusive(3,1)"
        ),
    )
    .unwrap();
    let mut time = 1.;
    let mut sample = |phase, [dx, dy]: [f64; 2], after: f64| {
        time += after;
        PointerSample::new(1, phase, 100. + dx, 100. + dy, time)
    };
    rt.step_down(sample(PointerPhase::Down, [0.; 2], 0.), &[1], &mut engine)
        .unwrap();
    let mut from = [0.; 2];
    for &to in path {
        for i in 1..=split {
            let t = f64::from(i) / f64::from(split);
            let at = [0, 1].map(|a| from[a] + (to[a] - from[a]) * t);
            let moved = sample(PointerPhase::Move, at, 0.04 / f64::from(split));
            rt.step(moved, &mut engine).unwrap();
        }
        from = to;
    }
    rt.step(sample(PointerPhase::Move, from, 0.24), &mut engine)
        .unwrap();
    let lifted = commits(
        &rt.step(sample(PointerPhase::Up, from, 0.01), &mut engine)
            .unwrap(),
    );
    assert!(matches!(
        lifted.last().unwrap().kind,
        GestureCommitKind::TransformRelease { .. }
    ));
    let pans = lifted.iter().filter_map(|c| match c.kind {
        GestureCommitKind::PanRelease {
            vx,
            vy,
            dx,
            dy,
            clause,
        } => {
            assert_eq!(c.format_payload(), format!("{vx},{vy},{dx},{dy},{clause}"));
            Some((dx, dy, clause))
        }
        _ => None,
    });
    pans.collect()
}

#[test]
fn seeded_pan_release_carries_its_clause_and_travel() {
    use exact_motion::gesture::PlatformFeel;
    let cone = [
        "pan(x,slop=12,pointers=1..2)",
        "pan(y,slop=30,pointers=1..2)",
    ];
    let band = [
        "pan(x,slop=12,cross-slop=30,pointers=1..2)",
        "pan(y,slop=30,cross-slop=12,pointers=1..2)",
    ];
    let rest = [[40., 120.], [40., 190.]];
    let side = [[0., 10.], [44., 10.], rest[0], rest[1]];
    let down = [[0., 10.], [0., 44.], rest[0], rest[1]];
    // Travel passes 12 across the vertical axis before 30 along it.
    let slanted = [[0., 10.], [13., 20.], [40., 120.], [40., 245.]];
    for feel in [
        PlatformFeel::ios(),
        PlatformFeel::android(),
        PlatformFeel::web(),
    ] {
        for pans in [cone, band] {
            // A later change of course keeps the pan that began.
            assert_eq!(photo_pans(feel, pans, &side, 1), [(-4., 180., 0)]);
            assert_eq!(photo_pans(feel, pans, &down, 1), [(40., 146., 1)]);
        }
        assert_eq!(photo_pans(feel, cone, &slanted, 1), [(0., 125., 1)]);
        assert_eq!(photo_pans(feel, band, &slanted, 1), [(27., 225., 0)]);
        assert!(photo_pans(feel, ["pan(x,slop=12)", band[1]], &slanted, 1).is_empty());
    }
}

/// One move can pass both limits. The one that its line passes first decides, as it does when
/// the host reports the same travel in small steps.
#[test]
fn seeded_cross_slop_does_not_depend_on_the_sampling_rate() {
    let feel = exact_motion::gesture::PlatformFeel::web();
    let pans = [
        "pan(x,slop=12,cross-slop=30)",
        "pan(y,slop=30,cross-slop=12)",
    ];
    for (to, clause) in [
        ([14., 45.], 1),
        ([-14., -45.], 1),
        ([25., 50.], 0),
        ([-25., 50.], 0),
        ([60., 3.], 0),
    ] {
        for split in [1, 3, 200] {
            let released = photo_pans(feel, pans, &[to], split);
            let clauses: Vec<_> = released.iter().map(|r| r.2).collect();
            assert_eq!(clauses, [clause], "{to:?} in {split}");
        }
    }
}

/// Drives one finger through `path`, given as (time, dx, dy) after touch-down, and lifts at its
/// last point. Returns the pan releases' `(dx, dy, clause)`.
fn pans_of(
    feel: Option<exact_motion::gesture::PlatformFeel>,
    dsl: &str,
    path: &[(f64, f64, f64)],
) -> Vec<(f64, f64, u32)> {
    let mut engine = Engine::new();
    seed_all(&mut engine, 1, None);
    let mut rt = GestureRuntime::new();
    if let Some(feel) = feel {
        rt.set_platform_feel(feel);
    }
    rt.register_dsl(1, dsl).unwrap();
    let at = |phase, (time, dx, dy)| PointerSample::new(1, phase, 100. + dx, 100. + dy, 1. + time);
    rt.step_down(at(PointerPhase::Down, (0., 0., 0.)), &[1], &mut engine)
        .unwrap();
    for &to in path {
        rt.step(at(PointerPhase::Move, to), &mut engine).unwrap();
    }
    let (time, dx, dy) = *path.last().unwrap();
    let up = at(PointerPhase::Up, (time + 0.01, dx, dy));
    let released = commits(&rt.step(up, &mut engine).unwrap());
    let pans = released.iter().filter_map(|c| match c.kind {
        GestureCommitKind::PanRelease { dx, dy, clause, .. } => Some((dx, dy, clause)),
        _ => None,
    });
    pans.collect()
}

#[test]
fn seeded_a_pan_without_slop_begins_on_its_first_move() {
    let pan = "pan(x, slop=0, cross-slop=12)";
    for first in [(0.02, 0., 20.), (0.02, 0., 5.), (0.02, 0., 0.)] {
        let ended = pans_of(None, pan, &[first, (0.04, 40., first.2)]);
        assert_eq!(ended, [(40., 0., 0)], "{first:?}");
    }
}

/// Travel before the long press does not count, so a finger that rests past the slop starts nothing
/// and the next slop of travel starts the pan.
#[test]
fn seeded_a_pan_held_by_its_sequence_measures_from_where_it_is_let_go() {
    for cross in ["", ", cross-slop=30"] {
        let dsl =
            format!("long-press(duration=0.35, slop=50); pan(x, slop=12{cross}); sequence(0, 1)");
        for side in [1., -1.] {
            let x = 20. * side;
            let rest = [(0.05, x, 0.), (0.4, x, 0.), (0.45, x, 0.)];
            assert!(pans_of(None, &dsl, &rest).is_empty(), "{dsl} {x}");
            let mut path = rest.to_vec();
            path.extend([(0.5, 2. * x, 0.), (0.55, 3. * x, 40.)]);
            assert_eq!(pans_of(None, &dsl, &path), [(x, 40., 1)], "{dsl} {x}");
        }
    }
}

#[test]
fn seeded_a_held_pan_fails_off_its_axis_with_or_without_cross_slop() {
    for cross in ["", ", cross-slop=30"] {
        let dsl =
            format!("long-press(duration=0.35, slop=50); pan(x, slop=12{cross}); sequence(0, 1)");
        let turn = [(0.05, 0., 35.), (0.4, 0., 35.), (0.45, 90., 35.)];
        assert!(pans_of(None, &dsl, &turn).is_empty(), "{dsl}");
    }
}

/// Neither limit of a pan goes below the platform's touch slop, so a pair with the limits
/// exchanged still leaves no drag without a pan.
#[test]
fn seeded_the_platform_slop_raises_both_limits_of_a_pan() {
    let mut feel = exact_motion::gesture::PlatformFeel::android();
    feel.slop = 12.;
    let pair = "pan(x, slop=6, cross-slop=30); pan(y, slop=30, cross-slop=6)";
    let path = [(0.02, 8., 25.), (0.04, 8., 40.), (0.06, 8., 90.)];
    assert_eq!(pans_of(Some(feel), pair, &path), [(0., 50., 1)]);
}

#[test]
fn seeded_photo_tap_keeps_the_final_local_point_until_recognition() {
    use PointerPhase::{Cancel, Down, LostCapture, Up};
    let paging = "pan(x); photo-transform(cx=100,cy=50); pinch(min-delta=0); tap(taps=2);
        simultaneous(0,1); simultaneous(1,2); exclusive(2,0); simultaneous(1,3)";
    let delayed = "tap(taps=2); tap(taps=3); require-failure(0,1)";
    for (dsl, x) in [(paging, 100_f64), (delayed, 300.)] {
        for (phase, replace) in [
            (Cancel, false),
            (LostCapture, false),
            (Up, true),
            (Up, false),
        ] {
            let mut engine = Engine::new();
            let mut rt = GestureRuntime::new();
            seed_all(&mut engine, 5, None);
            rt.register_dsl(5, dsl).unwrap();
            let mut got = Vec::new();
            for (id, end, time, local) in [(1, Up, 0., x - 1.), (2, phase, 0.1, x)] {
                if id == 2 && replace {
                    rt.detach_node(5, &mut engine);
                    rt.register_dsl(5, dsl).unwrap();
                }
                let down = PointerSample::new(id, Down, -30., 2., time);
                let up = PointerSample::new(id, end, -29., 2., time + 0.03);
                let positions = [7, 0, 0, 5, local.to_bits(), 42.5_f64.to_bits()];
                got.extend(commits(&rt.step_down(down, &[7, 5], &mut engine).unwrap()));
                got.extend(commits(&rt.step_host(up, &positions, &mut engine).unwrap()));
                if id == 1 || dsl == delayed {
                    assert!(got.is_empty());
                }
            }
            got.extend(commits(&rt.advance(1., &mut engine).unwrap()));
            if phase == Up && !replace {
                assert_eq!(
                    got,
                    [GestureCommit {
                        node: 5,
                        kind: GestureCommitKind::DoubleTap { x, y: 42.5 }
                    }]
                );
            } else {
                assert!(got.is_empty(), "{phase:?} replace={replace}");
            }
        }
    }
}

#[test]
fn pending_double_tap_ignores_a_third_lift_while_waiting_for_four() {
    use PointerPhase::{Down, Up};
    let mut engine = Engine::new();
    let mut rt = GestureRuntime::new();
    rt.register_dsl(5, "tap(taps=2); tap(taps=4); require-failure(0,1)")
        .unwrap();
    for i in 0..3 {
        let x = 100. + i as f64;
        let time = i as f64 * 0.1;
        let down = PointerSample::new(1, Down, x, 20., time);
        let up = PointerSample::new(1, Up, x, 20., time + 0.03);
        assert!(commits(&rt.step_down(down, &[5], &mut engine).unwrap()).is_empty());
        assert!(commits(&rt.step(up, &mut engine).unwrap()).is_empty());
    }
    assert_eq!(
        commits(&rt.advance(1., &mut engine).unwrap()),
        [GestureCommit {
            node: 5,
            kind: GestureCommitKind::DoubleTap { x: 101., y: 20. }
        }]
    );
}

#[test]
fn mobile_double_tap_still_recognizes_without_lift_rows() {
    use PointerPhase::{Down, Up};
    let mut engine = Engine::new();
    let mut rt = GestureRuntime::new();
    rt.register_dsl(5, "tap(taps=2)").unwrap();
    for (time, count) in [(0., 0), (0.1, 1)] {
        rt.step_down(
            PointerSample::new(1, Down, 10., 20., time),
            &[5],
            &mut engine,
        )
        .unwrap();
        let up = PointerSample::new(1, Up, 10., 20., time + 0.03);
        assert_eq!(
            commits(&rt.step_host(up, &[], &mut engine).unwrap()).len(),
            count
        );
    }
}

/// `parse_gesture_dsl` refuses the pairs whose second swipe never runs.
#[test]
fn two_swipes_both_run_only_together() {
    use GestureCommitKind::{SwipeLeft, SwipeRight};
    for (dsl, runs) in [
        ("swipe(left); swipe(right)", [true, false]),
        ("swipe(right); swipe(left)", [false, true]),
        ("swipe(left); swipe(right); exclusive(0, 1)", [true, false]),
        ("swipe(left); swipe(right); simultaneous(0, 1)", [true; 2]),
        ("swipe(both)", [true; 2]),
    ] {
        for (to, kind, run) in [(80.0, SwipeLeft, runs[0]), (320.0, SwipeRight, runs[1])] {
            let mut engine = Engine::new();
            let mut rt = GestureRuntime::new();
            seed_all(&mut engine, 1, None);
            rt.register_dsl(1, dsl).unwrap();
            let at = |phase, x, t| PointerSample::new(1, phase, x, 50.0, t);
            rt.step_down(at(PointerPhase::Down, 200.0, 0.0), &[1], &mut engine)
                .unwrap();
            for i in 1..=6 {
                let x = 200.0 + (to - 200.0) * i as f64 / 6.0;
                rt.step(at(PointerPhase::Move, x, 0.02 * i as f64), &mut engine)
                    .unwrap();
            }
            let events = rt.step(at(PointerPhase::Up, to, 0.4), &mut engine).unwrap();
            let kinds: Vec<_> = commits(&events).into_iter().map(|c| c.kind).collect();
            assert_eq!(kinds, vec![kind; usize::from(run)], "{dsl} to {to}");
        }
        assert_eq!(
            exact_motion::gesture::parse_gesture_dsl(dsl).is_ok(),
            runs == [true; 2],
            "{dsl}"
        );
    }
}

#[test]
fn curved_swipe_keeps_horizontal_ownership_and_decisions() {
    use PointerPhase::*;
    for (option, first, x, end, action) in [
        ("", (20., 0.), 60., Up, None),
        ("", (20., 0.), 60., Cancel, None),
        (", follow=both", (0., 20.), 95., Up, None),
        (", follow=both", (20., 0.), 60., Up, None),
        (
            ", follow=both",
            (20., 0.),
            95.,
            Up,
            Some(GestureCommitKind::SwipeRight),
        ),
        (
            ", follow=both",
            (20., 0.),
            -95.,
            Up,
            Some(GestureCommitKind::SwipeLeft),
        ),
        (", follow=both", (20., 0.), 95., Cancel, None),
    ] {
        let mut engine = Engine::new();
        seed_all(&mut engine, 1, None);
        let mut rt = GestureRuntime::new();
        rt.register_dsl(1, &format!("swipe(both, knee=90{option})"))
            .unwrap();
        assert_eq!(rt.touch_action_for_node(1).as_css(), "pan-y pinch-zoom");
        let sample = |phase, dx, dy, t| PointerSample::new(1, phase, 200. + dx, 100. + dy, t);
        rt.step_down(sample(Down, 0., 0., 0.), &[1], &mut engine)
            .unwrap();
        rt.step(sample(Move, first.0, first.1, 0.01), &mut engine)
            .unwrap();
        let mut cues = 0;
        for (dx, dy, time) in [(30., 20., 0.02), (0., 0., 0.03), (x, 120., 0.04)] {
            let events = rt
                .step(sample(Move, first.0 + dx, first.1 + dy, time), &mut engine)
                .unwrap();
            cues += events
                .iter()
                .filter(|e| matches!(e, GestureProgramEvent::Haptic(_)))
                .count();
        }
        let held = engine.value(1, Property::Translate).unwrap();
        let expected = if first.0 == 0. {
            Value::new(0., 0.)
        } else {
            Value::new(
                if x == 60. { x } else { x.signum() * 91. },
                if option.is_empty() { 0. } else { 120. },
            )
        };
        assert_eq!(held, expected);
        assert_eq!(cues, usize::from(expected.x.abs() >= 90.));
        let events = rt
            .step(sample(end, first.0 + x, first.1 + 120., 0.2), &mut engine)
            .unwrap();
        assert_eq!(
            commits(&events)
                .into_iter()
                .map(|c| c.kind)
                .collect::<Vec<_>>(),
            action.into_iter().collect::<Vec<_>>()
        );
        if option.is_empty() && end == Cancel {
            assert_eq!(engine.value(1, Property::Translate), Some(Value::ZERO));
        }
        if expected.y != 0. {
            engine.advance(0.22).unwrap();
            let returning = engine.value(1, Property::Translate).unwrap();
            assert!(returning.y > 0. && returning.y < held.y);
            assert!(returning.x.abs() > 0. && returning.x.abs() < held.x.abs());
        }
        engine.advance(5.).unwrap();
        assert_eq!(
            engine.value(1, Property::Translate),
            Some(Value::new(0., 0.))
        );
    }
}

#[test]
fn curved_swipe_keeps_the_first_contact_and_retunes_only_x() {
    use PointerPhase::*;
    let mut engine = Engine::new();
    seed_all(&mut engine, 1, None);
    engine.set_still(true);
    let mut rt = GestureRuntime::new();
    let swipe = "swipe(both, follow=both, knee=90)";
    rt.register_dsl(1, swipe).unwrap();
    let point = PointerSample::new;
    rt.step_down(point(1, Down, 100., 100., 0.), &[1], &mut engine)
        .unwrap();
    rt.step(point(1, Move, 120., 100., 0.01), &mut engine)
        .unwrap();
    rt.step(point(1, Move, 180., 220., 0.02), &mut engine)
        .unwrap();
    rt.step_down(point(2, Down, 200., 220., 0.03), &[1], &mut engine)
        .unwrap();
    rt.step(point(2, Move, 400., 120., 0.04), &mut engine)
        .unwrap();
    assert!(commits(
        &rt.step(point(2, Up, 400., 120., 0.05), &mut engine)
            .unwrap()
    )
    .is_empty());
    assert_eq!(
        engine.value(1, Property::Translate),
        Some(Value::new(60., 120.))
    );
    assert!(rt.retune(1, swipe, "swipe(both, follow=both, knee=100)"));
    rt.step(point(1, Move, 190., 210., 0.06), &mut engine)
        .unwrap();
    assert_eq!(
        engine.value(1, Property::Translate),
        Some(Value::new(70., 110.))
    );
    rt.step(point(1, Cancel, 190., 210., 0.07), &mut engine)
        .unwrap();
    assert_eq!(engine.value(1, Property::Translate), Some(Value::ZERO));
}

#[test]
fn curved_swipe_refuses_to_switch_axes_during_a_hold() {
    use PointerPhase::*;
    let x = "swipe(both, follow=x)";
    let both = "swipe(both, follow=both)";
    for (from, to, y) in [(both, x, 130.), (x, both, 0.)] {
        let mut engine = Engine::new();
        seed_all(&mut engine, 1, None);
        let mut rt = GestureRuntime::new();
        rt.register_dsl(1, from).unwrap();
        let sample = |phase, x, y, t| PointerSample::new(1, phase, x, y, t);
        rt.step_down(sample(Down, 0., 0., 0.), &[1], &mut engine)
            .unwrap();
        rt.step(sample(Move, 20., 0., 0.01), &mut engine).unwrap();
        rt.step(sample(Move, 60., 120., 0.02), &mut engine).unwrap();
        let changed = rt.retune(1, from, to);
        rt.step(sample(Move, 65., 130., 0.03), &mut engine).unwrap();
        assert_eq!(engine.value(1, Property::Translate).unwrap().y, y, "{from}");
        assert!(!changed);
    }
}

/// AppKit measures a swipe from the press. Other hosts measure it from where the swipe won.
#[test]
fn curved_swipe_measures_both_axes_from_the_same_point() {
    use PointerPhase::*;
    let mut engine = Engine::new();
    seed_all(&mut engine, 1, None);
    let mut rt = GestureRuntime::new();
    rt.register_dsl(1, "swipe(both, knee=90, follow=both)")
        .unwrap();
    let sample = |phase, x, y, t| PointerSample::new(1, phase, x, y, t);
    rt.step_down(sample(Down, 0., 0., 0.), &[1], &mut engine)
        .unwrap();
    for (x, y, t) in [(20., 8., 0.01), (60., 120., 0.02)] {
        rt.step(sample(Move, x, y, t), &mut engine).unwrap();
        let [from_x, from_y] = if cfg!(exact_mac_swipes) {
            [0., 0.]
        } else {
            [20., 8.]
        };
        assert_eq!(
            engine.value(1, Property::Translate),
            Some(Value::new(x - from_x, y - from_y))
        );
    }
}

#[test]
fn a_host_that_returns_every_swipe_ignores_the_committed_offset() {
    use PointerPhase::*;
    for returns in [false, true] {
        let mut engine = Engine::new();
        seed_all(&mut engine, 1, None);
        let mut rt = GestureRuntime::new();
        rt.register_dsl(1, "swipe(both, knee=64, commit=110)")
            .unwrap();
        if returns {
            rt.return_swipes(1);
        }
        let sample = |phase, x, t| PointerSample::new(1, phase, x, 0., t);
        rt.step_down(sample(Down, 0., 0.), &[1], &mut engine)
            .unwrap();
        rt.step(sample(Move, 20., 0.01), &mut engine).unwrap();
        rt.step(sample(Move, 110., 0.02), &mut engine).unwrap();
        let events = rt.step(sample(Up, 110., 0.3), &mut engine).unwrap();
        assert_eq!(commits(&events)[0].kind, GestureCommitKind::SwipeRight);
        engine.advance(5.).unwrap();
        let rest = if returns { 0. } else { 110. };
        assert_eq!(
            engine.value(1, Property::Translate),
            Some(Value::new(rest, 0.))
        );
    }
}
