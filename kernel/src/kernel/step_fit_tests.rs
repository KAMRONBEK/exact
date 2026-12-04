//! Incremental fitted-transaction (`step_owner_fit`, LLP 1123 D7) tests.
use super::*;

#[test]
fn step_owner_fit_uses_single_measurement_fast_path_when_sample_unchanged() {
    let mut ops = create(3..=4);
    ops.push(style(4, vec![], &[(StyleId::Height, "200")]));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let limits = FitLimits {
        seed: 800.0,
        most: 800.0,
        pixel: 1.0,
        invariant: false,
    };
    let candidate = FitCandidate {
        block: block(BlockAxis::Is(390.0), BlockAxis::AtMost(834.0)),
        update: OwnerUpdate {
            band: Some([0.0, 0.0, 34.0, 0.0]),
            ..OwnerUpdate::default()
        },
        covers: Vec::new(),
        below: 34.0,
    };
    let mut state = FitState::default();
    let step1 = k
        .step_owner_fit(3, 800.0, limits, true, candidate.clone(), &mut state)
        .unwrap();
    assert!(!step1.done && !step1.fast_hit && step1.value == 200.0 && step1.rounds == 1);
    let step2 = k
        .step_owner_fit(3, step1.value, limits, true, candidate, &mut state)
        .unwrap();
    assert!(
        step2.done
            && step2.settled
            && step2.fast_hit
            && step2.value == 200.0
            && step2.natural == 200.0
            && step2.rounds == 1,
        "{step2:?}"
    );
}

#[test]
fn step_owner_fit_remeasures_when_fast_path_sample_changes_band() {
    let mut ops = create(3..=4);
    ops.push(style(4, vec![], &[(StyleId::Height, "200")]));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let limits = FitLimits {
        seed: 800.0,
        most: 800.0,
        pixel: 1.0,
        invariant: false,
    };
    let with_bar = FitCandidate {
        block: block(BlockAxis::Is(390.0), BlockAxis::AtMost(834.0)),
        update: OwnerUpdate {
            band: Some([47.0, 0.0, 34.0, 0.0]),
            ..OwnerUpdate::default()
        },
        covers: Vec::new(),
        below: 34.0,
    };
    let without_bar = FitCandidate {
        update: OwnerUpdate {
            band: Some([0.0, 0.0, 34.0, 0.0]),
            ..OwnerUpdate::default()
        },
        ..with_bar.clone()
    };
    let mut state = FitState::default();
    let s1 = k
        .step_owner_fit(3, 800.0, limits, true, with_bar, &mut state)
        .unwrap();
    assert!(!s1.done && s1.value == 247.0);
    // UIKit's next sample dropped the top bar: fast path must miss and remeasure cleanly until settled at 200.
    let s2 = k
        .step_owner_fit(3, s1.value, limits, true, without_bar.clone(), &mut state)
        .unwrap();
    assert!(
        !s2.done && !s2.fast_hit && s2.natural == 200.0,
        "fast path must miss when band changed: {s2:?}"
    );
    let mut x = s2.value;
    let mut final_step = None;
    for _ in 0..8 {
        let s = k
            .step_owner_fit(3, x, limits, true, without_bar.clone(), &mut state)
            .unwrap();
        if s.done {
            final_step = Some(s);
            break;
        }
        x = s.value;
    }
    let settled = final_step.expect("converges after band change");
    assert!(settled.settled && settled.value == 200.0, "{settled:?}");
}

#[test]
fn step_owner_fit_decides_non_shown_fitted_stop_in_one_measurement() {
    let mut ops = create(3..=4);
    // Root `3` ignores container top so child `4` sits in the 47pt top band and reads it directly.
    ops.push(style(
        3,
        vec![],
        &[(StyleId::SafeAreaIgnore, "container top")],
    ));
    ops.push(style(
        4,
        vec![(
            StyleId::Height,
            Node::Sum(vec![px(180.0), observed(Edge::Top, None)]),
        )],
        &[],
    ));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let limits = FitLimits {
        seed: 800.0,
        most: 800.0,
        pixel: 1.0,
        invariant: false,
    };
    let candidate = FitCandidate {
        block: block(BlockAxis::Is(390.0), BlockAxis::AtMost(834.0)),
        update: OwnerUpdate {
            band: Some([47.0, 0.0, 34.0, 0.0]),
            ..OwnerUpdate::default()
        },
        covers: Vec::new(),
        below: 34.0,
    };
    let mut state = FitState::default();
    // `!shown_fitted`: one trial under the shown sheet's sample decides the fitted stop.
    // Root clears 0 top + 34 bottom; `4` overlaps the 47pt top band so height = 180 + 47 = 227;
    // need = 0 + 227 + 34 = 261; detent = 261 - below 34 = 227.
    let step = k
        .step_owner_fit(3, 800.0, limits, false, candidate, &mut state)
        .unwrap();
    assert!(
        step.done && step.settled && !step.fast_hit && step.value == 227.0 && step.natural == 227.0,
        "{step:?}"
    );
}

#[test]
fn step_owner_fit_matches_solve_owner_fit_over_horizontal_fold() {
    let mut ops = create(3..=4);
    let height = "calc(660px + var(--exact-viewport-segment-height-0-0, 0px) * 0.5)";
    ops.push(style(4, vec![], &[(StyleId::Height, height)]));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let limits = FitLimits {
        seed: 900.0,
        most: 900.0,
        pixel: 1.0,
        invariant: false,
    };
    let solved = k
        .solve_owner_fit(3, limits, &mut |v| Some(at_the_foot(v)))
        .unwrap();
    let mut state = FitState::default();
    let mut x = limits.seed;
    let mut last = None;
    for _ in 0..32 {
        let step = k
            .step_owner_fit(3, x, limits, true, at_the_foot(x), &mut state)
            .unwrap();
        if step.done {
            last = Some(step);
            break;
        }
        x = step.value;
    }
    let stepped = last.expect("step_owner_fit finishes");
    assert_eq!(stepped.settled, solved.settled);
    assert_eq!(stepped.value, solved.value);
    assert!((stepped.natural - solved.natural).abs() < 1e-3);
    assert_eq!(stepped.rounds, solved.rounds);
    assert_eq!(stepped.value, 720.0);
}

#[test]
fn step_owner_fit_marks_cycle_unsettled_with_natural_equal_to_accepted() {
    let mut ops = create(3..=4);
    ops.push(style(
        3,
        vec![],
        &[(StyleId::SafeAreaIgnore, "container top")],
    ));
    ops.push(style(
        4,
        vec![(StyleId::Height, observed(Edge::Top, None))],
        &[],
    ));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let limits = FitLimits {
        seed: 900.0,
        most: 900.0,
        pixel: 1.0,
        invariant: false,
    };
    let make_candidate = |v: f32| {
        // Flip top band between 200 (when v > 500) and 650 (when v <= 500) so no fixed point exists.
        let top = if v > 500.0 { 200.0 } else { 650.0 };
        FitCandidate {
            block: block(BlockAxis::Is(390.0), BlockAxis::AtMost(900.0)),
            update: OwnerUpdate {
                band: Some([top, 0.0, 0.0, 0.0]),
                ..OwnerUpdate::default()
            },
            covers: Vec::new(),
            below: 0.0,
        }
    };
    let mut state = FitState::default();
    let mut x = limits.seed;
    let mut ended = None;
    for _ in 0..32 {
        let step = k
            .step_owner_fit(3, x, limits, true, make_candidate(x), &mut state)
            .unwrap();
        if step.done {
            ended = Some(step);
            break;
        }
        x = step.value;
    }
    let ended = ended.expect("oscillating fit stops cleanly");
    assert!(!ended.settled, "{ended:?}");
    assert_eq!(
        ended.natural, ended.value,
        "unsettled natural equals accepted value"
    );
}

#[test]
fn step_owner_fit_matches_solve_owner_fit_with_readers_takers_and_bar_slots() {
    // Pending route `3` holds a safe-area reader (`4`), a whole-edge taker (`5`), and a bar (`6`)
    // under a candidate-dependent top band. `step_owner_fit` must carry solved observation inputs,
    // takings, and bar slots across candidates just like `solve_owner_fit`, matching `rounds`,
    // `settled`, `value`, `natural`, and `carry` identically (LLP 1123 D7).
    let mut ops = create(3..=6);
    ops.push(style(
        3,
        vec![],
        &[(StyleId::SafeAreaIgnore, "container top")],
    ));
    ops.push(style(
        4,
        vec![(
            StyleId::Height,
            Node::Sum(vec![px(120.0), observed(Edge::Top, None)]),
        )],
        &[],
    ));
    ops.push(style(
        5,
        vec![],
        &[
            (StyleId::SafeAreaIgnore, "container top"),
            (StyleId::PaddingTop, "25"),
            (StyleId::Height, "40"),
        ],
    ));
    ops.push(style(
        6,
        vec![],
        &[(StyleId::SafeAreaBar, "bottom"), (StyleId::Height, "36")],
    ));
    ops.extend([
        children(1, &[2]),
        children(2, &[3]),
        children(3, &[4, 5, 6]),
    ]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let limits = FitLimits {
        seed: 800.0,
        most: 800.0,
        pixel: 1.0,
        invariant: false,
    };
    let make_candidate = |v: f32| {
        let top = if v > 350.0 { 60.0 } else { 40.0 };
        FitCandidate {
            block: block(BlockAxis::Is(390.0), BlockAxis::AtMost(834.0)),
            update: OwnerUpdate {
                band: Some([top, 0.0, 34.0, 0.0]),
                ..OwnerUpdate::default()
            },
            covers: Vec::new(),
            below: 34.0,
        }
    };
    let solved = k
        .solve_owner_fit(3, limits, &mut |v| Some(make_candidate(v)))
        .unwrap();
    let mut state = FitState::default();
    let mut x = limits.seed;
    let mut last = None;
    for _ in 0..32 {
        let step = k
            .step_owner_fit(3, x, limits, true, make_candidate(x), &mut state)
            .unwrap();
        if step.done {
            last = Some(step);
            break;
        }
        x = step.value;
    }
    let stepped = last.expect("step_owner_fit converges");
    assert!(
        solved.settled && stepped.settled,
        "{solved:?} vs {stepped:?}"
    );
    assert_eq!(stepped.value, solved.value);
    assert!((stepped.natural - solved.natural).abs() < 1e-3);
    assert_eq!(stepped.rounds, solved.rounds);
    assert_eq!(stepped.carry, solved.carry);
    assert!(!stepped.carry.is_empty());
}

#[test]
fn step_owner_fit_folds_observed_max_against_committed_band_not_prior_candidates() {
    let mut ops = create(3..=4);
    ops.push(style(
        3,
        vec![],
        &[(StyleId::SafeAreaIgnore, "container top")],
    ));
    ops.push(style(
        4,
        vec![(
            StyleId::Height,
            Node::Sum(vec![px(150.0), observed(Edge::Top, None)]),
        )],
        &[(StyleId::SafeAreaTrack, "observed-max")],
    ));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    let committed_block = block(BlockAxis::Is(390.0), BlockAxis::AtMost(800.0));
    k.set_host_block(3, Some(committed_block)).unwrap();
    k.update_owner(
        3,
        OwnerUpdate {
            band: Some([20.0, 0.0, 0.0, 0.0]),
            configuration: Some(1),
            ..OwnerUpdate::default()
        },
    )
    .unwrap();
    lay_out(&mut k);
    let limits = FitLimits {
        seed: 800.0,
        most: 800.0,
        pixel: 1.0,
        invariant: false,
    };
    let make_candidate = |v: f32| {
        // Candidate 1 (x = 800) carries a 90pt band; candidate 2 (x = 240) carries 30pt.
        // `observed-max` must fold candidate 2 against committed 20pt (max = 30 -> height 180),
        // never retaining candidate 1's 90pt band.
        let top = if v > 500.0 { 90.0 } else { 30.0 };
        FitCandidate {
            block: committed_block,
            update: OwnerUpdate {
                band: Some([top, 0.0, 0.0, 0.0]),
                configuration: Some(1),
                ..OwnerUpdate::default()
            },
            covers: Vec::new(),
            below: 0.0,
        }
    };
    let mut state = FitState::default();
    let mut x = limits.seed;
    let mut settled = None;
    for _ in 0..16 {
        let step = k
            .step_owner_fit(3, x, limits, true, make_candidate(x), &mut state)
            .unwrap();
        if step.done {
            settled = Some(step);
            break;
        }
        x = step.value;
    }
    let settled = settled.expect("converges with observed-max");
    assert!(settled.settled && settled.value == 180.0, "{settled:?}");
}

#[test]
fn step_owner_fit_settles_at_fractional_maximum_from_nearby_seed() {
    let mut ops = create(3..=4);
    ops.push(style(
        4,
        vec![],
        &[(
            StyleId::Height,
            "calc(800px + var(--exact-viewport-segment-height-0-0, 0px))",
        )],
    ));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let most = 742.0 + 1.0 / 3.0;
    let limits = FitLimits {
        seed: 742.0,
        most,
        pixel: 1.0,
        invariant: false,
    };
    let mut state = FitState::default();
    let s1 = k
        .step_owner_fit(3, 742.0, limits, true, at_the_foot(742.0), &mut state)
        .unwrap();
    assert!(!s1.done && (s1.value - most).abs() < 1e-4, "{s1:?}");
    let s2 = k
        .step_owner_fit(3, s1.value, limits, true, at_the_foot(s1.value), &mut state)
        .unwrap();
    assert!(
        s2.done && s2.settled && (s2.value - most).abs() < 1e-4,
        "{s2:?}"
    );
}

#[test]
fn step_owner_fit_stops_unsettled_when_max_rounds_exhausted() {
    // A wrapping row pulled into the top band whose reader has no fixed point spends all of D9's
    // 24-round budget inside `step_owner_fit`, ending cleanly with `done = true`, `settled = false`,
    // `rounds >= MAX_ROUNDS`, and `natural == value`.
    let width = Node::Sum(vec![
        px(30.0),
        Node::Product(vec![number(2.0), observed(Edge::Top, None)]),
    ]);
    let mut ops = create(3..=6);
    ops.push(style(
        4,
        vec![],
        &[
            (StyleId::Display, "flex"),
            (StyleId::FlexWrap, "wrap"),
            (StyleId::Width, "100"),
            (StyleId::MarginTop, "-20"),
        ],
    ));
    ops.push(style(
        5,
        vec![],
        &[
            (StyleId::Width, "60"),
            (StyleId::Height, "50"),
            (StyleId::FlexShrink, "0"),
        ],
    ));
    ops.push(style(
        6,
        vec![(StyleId::Width, width)],
        &[(StyleId::Height, "50"), (StyleId::FlexShrink, "0")],
    ));
    ops.extend([
        children(1, &[2]),
        children(2, &[3]),
        children(3, &[4]),
        children(4, &[5, 6]),
    ]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let limits = FitLimits {
        seed: 800.0,
        most: 800.0,
        pixel: 1.0,
        invariant: false,
    };
    let candidate = FitCandidate {
        block: block(BlockAxis::Is(390.0), BlockAxis::AtMost(800.0)),
        update: OwnerUpdate {
            band: Some([20.0, 0.0, 0.0, 0.0]),
            ..OwnerUpdate::default()
        },
        covers: Vec::new(),
        below: 0.0,
    };
    let mut state = FitState::default();
    let mut x = limits.seed;
    let mut ended = None;
    for _ in 0..32 {
        let step = k
            .step_owner_fit(3, x, limits, true, candidate.clone(), &mut state)
            .unwrap();
        if step.done {
            ended = Some(step);
            break;
        }
        x = step.value;
    }
    let ended = ended.expect("stops at MAX_ROUNDS");
    assert!(
        !ended.settled
            && ended.rounds >= crate::kernel::observe::MAX_ROUNDS
            && ended.natural == ended.value,
        "{ended:?}"
    );
}

#[test]
fn step_owner_fit_fast_cache_invalidates_on_limits_bounds_paired_and_keyboard_policy() {
    let mut ops = create(3..=4);
    ops.push(style(4, vec![], &[(StyleId::Height, "600")]));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let base_limits = FitLimits {
        seed: 500.0,
        most: 500.0,
        pixel: 1.0,
        invariant: false,
    };
    let base_candidate = FitCandidate {
        block: block(BlockAxis::Is(390.0), BlockAxis::AtMost(500.0)),
        update: OwnerUpdate {
            band: Some([0.0, 0.0, 0.0, 0.0]),
            bounds: Some((390.0, 500.0)),
            ..OwnerUpdate::default()
        },
        covers: Vec::new(),
        below: 0.0,
    };
    // 1) Larger `most`: step 1 capped 600 at 500; step 2 with `most = 700` must miss FitFast.
    let mut s_most = FitState::default();
    let r1 = k
        .step_owner_fit(
            3,
            450.0,
            base_limits,
            true,
            base_candidate.clone(),
            &mut s_most,
        )
        .unwrap();
    assert!(!r1.done && r1.value == 500.0);
    let r2 = k
        .step_owner_fit(
            3,
            r1.value,
            FitLimits {
                most: 700.0,
                ..base_limits
            },
            true,
            base_candidate.clone(),
            &mut s_most,
        )
        .unwrap();
    assert!(
        !r2.fast_hit && r2.natural == 600.0,
        "most change must miss FitFast: {r2:?}"
    );

    // 2) Different `pixel` must miss FitFast.
    let mut s_pixel = FitState::default();
    let r1 = k
        .step_owner_fit(
            3,
            450.0,
            base_limits,
            true,
            base_candidate.clone(),
            &mut s_pixel,
        )
        .unwrap();
    let r2 = k
        .step_owner_fit(
            3,
            r1.value,
            FitLimits {
                pixel: 0.5,
                ..base_limits
            },
            true,
            base_candidate.clone(),
            &mut s_pixel,
        )
        .unwrap();
    assert!(!r2.fast_hit, "pixel change must miss FitFast: {r2:?}");

    // 3) Different `update.bounds` must miss FitFast.
    let mut s_bounds = FitState::default();
    let r1 = k
        .step_owner_fit(
            3,
            450.0,
            base_limits,
            true,
            base_candidate.clone(),
            &mut s_bounds,
        )
        .unwrap();
    let mut diff_bounds = base_candidate.clone();
    diff_bounds.update.bounds = Some((390.0, 420.0));
    let r2 = k
        .step_owner_fit(3, r1.value, base_limits, true, diff_bounds, &mut s_bounds)
        .unwrap();
    assert!(!r2.fast_hit, "bounds change must miss FitFast: {r2:?}");

    // 4) Different `update.paired` must miss FitFast.
    let mut s_paired = FitState::default();
    let r1 = k
        .step_owner_fit(
            3,
            450.0,
            base_limits,
            true,
            base_candidate.clone(),
            &mut s_paired,
        )
        .unwrap();
    let mut diff_paired = base_candidate.clone();
    diff_paired.update.paired = Some(crate::PairedSearch { field: None });
    let r2 = k
        .step_owner_fit(3, r1.value, base_limits, true, diff_paired, &mut s_paired)
        .unwrap();
    assert!(!r2.fast_hit, "paired change must miss FitFast: {r2:?}");

    // 5) Changed session `keyboard_policy` (without relayout) must miss FitFast.
    let mut s_policy = FitState::default();
    let r1 = k
        .step_owner_fit(
            3,
            450.0,
            base_limits,
            true,
            base_candidate.clone(),
            &mut s_policy,
        )
        .unwrap();
    k.set_keyboard_policy(Some(crate::KeyboardPolicy::OverlaysContent));
    let r2 = k
        .step_owner_fit(
            3,
            r1.value,
            base_limits,
            true,
            base_candidate,
            &mut s_policy,
        )
        .unwrap();
    assert!(
        !r2.fast_hit,
        "keyboard_policy change must miss FitFast: {r2:?}"
    );
}

#[test]
fn step_owner_fit_refuses_unknown_view_invalid_floats_and_dirty_layout() {
    let mut ops = create(3..=4);
    ops.push(style(4, vec![], &[(StyleId::Height, "120")]));
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &[4])]);
    let mut k = owner(390.0, 900.0, ops);
    assert!(k.set_pending(3, true).unwrap());
    lay_out(&mut k);
    let limits = FitLimits {
        seed: 800.0,
        most: 800.0,
        pixel: 1.0,
        invariant: false,
    };
    let good = FitCandidate {
        block: block(BlockAxis::Is(390.0), BlockAxis::AtMost(800.0)),
        update: OwnerUpdate::default(),
        covers: Vec::new(),
        below: 0.0,
    };
    let mut state = FitState::default();
    assert!(matches!(
        k.step_owner_fit(999, 800.0, limits, true, good.clone(), &mut state),
        Err(crate::KernelError::Layout(crate::LayoutError::UnknownView(
            999
        )))
    ));
    for (x, lim, below) in [
        (f32::NAN, limits, 0.0),
        (-1.0, limits, 0.0),
        (
            100.0,
            FitLimits {
                most: -1.0,
                ..limits
            },
            0.0,
        ),
        (
            100.0,
            FitLimits {
                pixel: 0.0,
                ..limits
            },
            0.0,
        ),
        (100.0, limits, f32::NAN),
        (100.0, limits, -5.0),
    ] {
        let mut c = good.clone();
        c.below = below;
        assert!(
            k.step_owner_fit(3, x, lim, true, c, &mut state).is_err(),
            "expected error for x={x}, lim={lim:?}, below={below}"
        );
    }
    // Mutating style without laying out leaves the kernel dirty: `step_owner_fit` refuses cleanly.
    k.apply(0, 2, &[style(4, vec![], &[(StyleId::Height, "240")])])
        .unwrap();
    assert!(
        k.step_owner_fit(3, 800.0, limits, true, good, &mut state)
            .is_err(),
        "dirty layout must be refused"
    );
}

#[test]
fn step_owner_fit_rechecks_fixed_frame_reader_and_taker_when_band_returns_to_committed() {
    // Committed owner `3` holds band B0 = [20, 0, 0, 0].
    // Candidate 1 (x > 500) switches to B1 = [60, 0, 0, 0]; candidate 2 (x <= 500) returns to B0.
    // Child `4` is a fixed-frame `-exact-safe-area-ignore` taker (100x100 at y=0, padding-top=10),
    // child `5` is a fixed-frame reader (absolute 100x100 at y=0 reading top safe-area into padding-left),
    // and child `6` drives the candidate height. Even when candidate 2 matches committed B0 and neither
    // `4` nor `5` moves its frame, both must re-measure against B0 instead of keeping B1's carried state.
    let mut ops = create(3..=6);
    ops.push(style(
        3,
        vec![],
        &[(StyleId::SafeAreaIgnore, "container top")],
    ));
    ops.push(style(
        4,
        vec![],
        &[
            (StyleId::SafeAreaIgnore, "container top"),
            (StyleId::Width, "100"),
            (StyleId::Height, "100"),
            (StyleId::PaddingTop, "10"),
        ],
    ));
    ops.push(style(
        5,
        vec![(StyleId::PaddingLeft, observed(Edge::Top, None))],
        &[
            (StyleId::PositionType, "absolute"),
            (StyleId::Top, "0"),
            (StyleId::Left, "0"),
            (StyleId::Width, "100"),
            (StyleId::Height, "100"),
        ],
    ));
    ops.push(style(
        6,
        vec![(
            StyleId::Height,
            Node::Sum(vec![px(180.0), observed(Edge::Top, None)]),
        )],
        &[(StyleId::MarginTop, "-100")],
    ));
    ops.extend([
        children(1, &[2]),
        children(2, &[3]),
        children(3, &[4, 5, 6]),
    ]);
    let mut k = owner(390.0, 900.0, ops);
    let committed_block = block(BlockAxis::Is(390.0), BlockAxis::AtMost(800.0));
    k.set_host_block(3, Some(committed_block)).unwrap();
    k.update_owner(
        3,
        OwnerUpdate {
            band: Some([20.0, 0.0, 0.0, 0.0]),
            ..OwnerUpdate::default()
        },
    )
    .unwrap();
    lay_out(&mut k);
    let limits = FitLimits {
        seed: 800.0,
        most: 800.0,
        pixel: 1.0,
        invariant: false,
    };
    let make_candidate = |v: f32| {
        let top = if v > 500.0 { 60.0 } else { 20.0 };
        FitCandidate {
            block: committed_block,
            update: OwnerUpdate {
                band: Some([top, 0.0, 0.0, 0.0]),
                ..OwnerUpdate::default()
            },
            covers: Vec::new(),
            below: 0.0,
        }
    };
    let solved = k
        .solve_owner_fit(3, limits, &mut |v| Some(make_candidate(v)))
        .unwrap();
    let mut state = FitState::default();
    let mut x = limits.seed;
    let mut last = None;
    for _ in 0..16 {
        let step = k
            .step_owner_fit(3, x, limits, true, make_candidate(x), &mut state)
            .unwrap();
        if step.done {
            last = Some(step);
            break;
        }
        x = step.value;
    }
    let stepped = last.expect("converges after B0 -> B1 -> B0");
    assert!(
        solved.settled && stepped.settled,
        "{solved:?} vs {stepped:?}"
    );
    assert_eq!(stepped.value, solved.value);
    assert!((stepped.natural - solved.natural).abs() < 1e-3);
    assert_eq!(stepped.rounds, solved.rounds);
    assert_eq!(
        stepped.carry, solved.carry,
        "carried reader/taker must match B0, not stale B1"
    );
    assert_eq!(stepped.value, 200.0);
}
