use super::*;

const COUNTS: [u32; 2] = [3, 3];

fn report(at_ms: f64, delta: Delta) -> Report {
    Report {
        at_ms,
        position: (4.0, 5.0),
        delta,
        modifiers: KeyModifiers::default(),
        buttons: 0,
        phase: 1,
    }
}

fn lines(x: f32, y: f32) -> Delta {
    Delta::Lines {
        x,
        y,
        counts: COUNTS,
    }
}

fn fine_lines(x: f32, y: f32) -> Delta {
    Delta::FineLines {
        x,
        y,
        counts: COUNTS,
    }
}

#[test]
fn compatible_reports_sum_in_their_units_and_keep_the_latest_position_and_time() {
    for (first, last, sum) in [
        (lines(1., -2.), lines(-1., 1.), lines(0., -1.)),
        (
            fine_lines(0.25, -2.),
            fine_lines(-0.5, 1.),
            fine_lines(-0.25, -1.),
        ),
        (
            Delta::lines(0., -0.5, COUNTS),
            Delta::lines(0., -0.5, COUNTS),
            fine_lines(0., -1.),
        ),
        (
            Delta::Pixels(3.5, -12.25),
            Delta::Pixels(-2.25, 12.25),
            Delta::Pixels(1.25, 0.),
        ),
        (
            Delta::Pixels(0.5, -10.),
            Delta::Pixels(-0.5, -10.),
            Delta::Pixels(0., -20.),
        ),
    ] {
        let mut pending = Pending::default();
        let last = Report {
            position: (40., 50.),
            ..report(12., last)
        };
        for r in [report(10., first), last] {
            pending.accept(
                &mut (),
                r,
                true,
                |_| None,
                |_, _| panic!("a compatible report ran before the frame"),
            );
        }
        assert!(pending.waiting());
        assert_eq!(
            pending.take().map(|run| run.report),
            Some(Report { delta: sum, ..last })
        );
        assert!(!pending.waiting());
    }
}

#[test]
fn modifiers_buttons_units_precision_counts_zero_sum_and_phase_each_end_the_run() {
    let first = report(10., lines(1., 1.));
    let next = report(11., first.delta);
    for last in [
        Report {
            modifiers: KeyModifiers {
                ctrl: true,
                ..next.modifiers
            },
            ..next
        },
        Report { buttons: 1, ..next },
        Report {
            delta: fine_lines(0.5, 0.5),
            ..next
        },
        Report {
            delta: Delta::Pixels(1., 1.),
            ..next
        },
        Report {
            delta: lines(-1., -1.),
            ..next
        },
        Report {
            delta: Delta::Lines {
                x: 1.,
                y: 1.,
                counts: [3, 1],
            },
            ..next
        },
        Report {
            delta: Delta::Lines {
                x: 1.,
                y: 1.,
                counts: [0, 3],
            },
            ..next
        },
        Report {
            delta: lines(0., 0.),
            ..next
        },
        Report {
            at_ms: first.at_ms + exact_painted::presenter::snap::WHEEL_SNAP_QUIET_MS,
            ..next
        },
        Report { phase: 2, ..next },
    ] {
        let mut pending = Pending::default();
        let mut seen = Vec::new();
        for r in [first, last] {
            pending.accept(
                &mut seen,
                r,
                true,
                |_| None,
                |seen, delivery| match delivery {
                    Delivery::Wheel(run) => seen.push(run.report),
                    Delivery::Due(_) => panic!("no timer due"),
                },
            );
        }
        assert_eq!(seen, [first]);
        assert_eq!(pending.take().map(|run| run.report), Some(last));
    }
}

#[test]
fn disabled_axis_mask_and_quiet_boundary_control_coalescing() {
    let quiet = exact_painted::presenter::snap::WHEEL_SNAP_QUIET_MS;
    // Just inside the quiet window still coalesces; at or past it splits.
    let first = report(10., fine_lines(0., -1.));
    let inside = report(10. + quiet - 1., fine_lines(0., -1.));
    let mut pending = Pending::default();
    for r in [first, inside] {
        pending.accept(&mut (), r, true, |_| None, |_, _| panic!("must coalesce"));
    }
    assert_eq!(
        pending.take().map(|run| run.report),
        Some(Report {
            delta: fine_lines(0., -2.),
            ..inside
        })
    );

    // An effective zero (disabled-axis or literal zero) after an active run
    // splits so it cannot advance the run's position or quiet-window timestamp.
    let vertical_only = |at_ms, x, y| report(at_ms, Delta::lines(x, y, [0, 3]));
    let mut seen = Vec::new();
    for r in [
        vertical_only(10., 0., 1.),
        vertical_only(11., 1., 0.),
        vertical_only(12., 0., -1.),
    ] {
        pending.accept(
            &mut seen,
            r,
            true,
            |_| None,
            |seen, d| {
                if let Delivery::Wheel(run) = d {
                    seen.push(run.report);
                }
            },
        );
    }
    assert_eq!(seen, [vertical_only(10., 0., 1.)]);
    assert_eq!(
        pending.take().map(|run| run.report),
        Some(vertical_only(12., 1., -1.))
    );

    // With horizontal disabled, (+1, +1) + (+1, -1) cancels on the active axis.
    seen.clear();
    for r in [vertical_only(10., 1., 1.), vertical_only(11., 1., -1.)] {
        pending.accept(
            &mut seen,
            r,
            true,
            |_| None,
            |seen, d| {
                if let Delivery::Wheel(run) = d {
                    seen.push(run.report);
                }
            },
        );
    }
    assert_eq!(seen, [vertical_only(10., 1., 1.)]);
    assert_eq!(
        pending.take().map(|run| run.report),
        Some(vertical_only(11., 1., -1.))
    );

    // A literal zero pixel delta after an active pixel run also splits.
    seen.clear();
    let px = report(10., Delta::Pixels(0., -12.));
    let zero_px = report(90., Delta::Pixels(0., 0.));
    for r in [px, zero_px] {
        pending.accept(
            &mut seen,
            r,
            true,
            |_| None,
            |seen, d| {
                if let Delivery::Wheel(run) = d {
                    seen.push(run.report);
                }
            },
        );
    }
    assert_eq!(seen, [px]);
    assert_eq!(pending.take().map(|run| run.report), Some(zero_px));

    // Pure disabled-axis ticks still coalesce instead of forcing redundant flushes.
    for r in [vertical_only(20., 1., 0.), vertical_only(21., -1., 0.)] {
        pending.accept(
            &mut (),
            r,
            true,
            |_| None,
            |_, _| panic!("disabled-axis no-ops must coalesce"),
        );
    }
    assert_eq!(
        pending.take().map(|run| run.report),
        Some(vertical_only(21., 0., 0.))
    );
}

#[test]
fn an_incompatible_flush_that_arms_an_overdue_deadline_services_it_before_the_next_run() {
    let mut pending = Pending::default();
    let mut p = Recorder {
        calls: Vec::new(),
        deadline_ms: f64::INFINITY,
        tolerance_ms: 0.,
    };
    let pixel = report(10., Delta::Pixels(0., -1.));
    let first_line = report(150., lines(0., -1.));
    let second_line = report(160., lines(0., -1.));
    let accept = |pending: &mut Pending, p: &mut Recorder, wheel: Report| {
        pending.accept(
            p,
            wheel,
            true,
            |p| Some(p.deadline_ms),
            |p, delivery| match delivery {
                Delivery::Due(at_ms) => p.advance(at_ms),
                Delivery::Wheel(run) => {
                    p.wheel(run);
                    if matches!(run.report.delta, Delta::Pixels(..)) {
                        p.deadline_ms = run.report.at_ms + 100.;
                    }
                }
            },
        );
    };
    accept(&mut pending, &mut p, pixel);
    assert!(p.calls.is_empty());
    accept(&mut pending, &mut p, first_line);
    assert_eq!(p.calls, [Call::Wheel(pixel), Call::Timer(110.)]);
    accept(&mut pending, &mut p, second_line);
    // The 150 ms and 160 ms line reports stayed in one coalesced run.
    assert_eq!(p.calls, [Call::Wheel(pixel), Call::Timer(110.)]);
    assert_eq!(
        pending.take().map(|run| run.report),
        Some(Report {
            delta: lines(0., -2.),
            ..second_line
        })
    );
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Boundary {
    Frame,
    Resize,
    Wake,
    Command,
    Pointer,
    FingerDown,
    FingerUp,
    Hidden,
    Shown,
}

#[derive(Clone, Copy)]
enum Event {
    Wheel(Report),
    Other(f64, Boundary),
    Idle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Call {
    Wheel(Report),
    Other(Boundary),
    Timer(f64),
}

struct Recorder {
    calls: Vec<Call>,
    deadline_ms: f64,
    tolerance_ms: f64,
}

impl Recorder {
    fn advance(&mut self, at_ms: f64) {
        if self.deadline_ms <= at_ms {
            self.calls.push(Call::Timer(self.deadline_ms));
            self.deadline_ms = f64::INFINITY;
        }
    }

    fn wheel(&mut self, run: Run) {
        if !run.advanced {
            self.advance(run.report.at_ms);
        }
        self.calls.push(Call::Wheel(run.report));
    }

    fn accept(&mut self, pending: &mut Pending, wheel: Report, can_draw: bool) {
        pending.accept(
            self,
            wheel,
            can_draw,
            |p| Some(p.deadline_ms),
            |p, delivery| match delivery {
                Delivery::Due(at_ms) => p.advance(at_ms),
                Delivery::Wheel(wheel) => p.wheel(wheel),
            },
        );
    }
}

fn run(events: &[Event], coalesce: bool, deadline_ms: f64) -> Vec<Call> {
    let mut pending = Pending::default();
    let mut p = Recorder {
        calls: Vec::new(),
        deadline_ms,
        tolerance_ms: 20.,
    };
    let mut can_draw = true;
    for event in events {
        match *event {
            Event::Wheel(wheel) if coalesce => p.accept(&mut pending, wheel, can_draw),
            Event::Wheel(report) => p.wheel(Run {
                report,
                advanced: false,
            }),
            Event::Other(at_ms, kind) => {
                if let Some(wheel) = pending.take() {
                    p.wheel(wheel);
                }
                if kind != Boundary::Wake || p.deadline_ms + p.tolerance_ms <= at_ms {
                    p.advance(at_ms);
                }
                p.calls.push(Call::Other(kind));
                match kind {
                    Boundary::Hidden => can_draw = false,
                    Boundary::Shown => can_draw = true,
                    _ => {}
                }
            }
            Event::Idle => {}
        }
    }
    assert!(!pending.waiting(), "each sequence must end at a frame");
    p.calls
}

#[test]
fn a_nominal_timer_breaks_a_run_even_before_its_tolerant_wake() {
    let first = report(10., lines(0., -1.));
    let last = report(23., first.delta);
    let mut pending = Pending::default();
    let mut p = Recorder {
        calls: Vec::new(),
        deadline_ms: 20.,
        tolerance_ms: 20.,
    };
    p.accept(&mut pending, first, true);
    assert!(p.calls.is_empty());
    p.accept(&mut pending, last, true);
    assert_eq!(p.calls, [Call::Wheel(first), Call::Timer(20.)]);
    assert_eq!(
        pending.take(),
        Some(Run {
            report: last,
            advanced: true
        })
    );
}

#[test]
fn a_wake_runs_first_and_a_stationary_finger_leaves_wheel_reports_compatible() {
    let first = report(10., lines(0., -1.));
    let last = report(12., first.delta);
    let events = [
        Event::Other(1., Boundary::FingerDown),
        Event::Other(9., Boundary::Wake),
        Event::Wheel(first),
        Event::Idle,
        Event::Wheel(last),
        Event::Other(16., Boundary::Frame),
        Event::Other(20., Boundary::FingerUp),
    ];
    assert_eq!(
        run(&events, true, 100.),
        [
            Call::Other(Boundary::FingerDown),
            Call::Other(Boundary::Wake),
            Call::Wheel(Report {
                delta: lines(0., -2.),
                ..last
            }),
            Call::Other(Boundary::Frame),
            Call::Other(Boundary::FingerUp),
        ]
    );
}

#[test]
fn a_window_without_frames_delivers_each_report_on_arrival() {
    let first = report(10., lines(0., -1.));
    let last = report(12., first.delta);
    let events = [
        Event::Other(5., Boundary::Hidden),
        Event::Wheel(first),
        Event::Wheel(last),
        Event::Other(16., Boundary::Shown),
        Event::Other(20., Boundary::Frame),
    ];
    assert_eq!(run(&events, true, 100.), run(&events, false, 100.));
}

// Compare the wheel total before every non-wheel call along with the total at exit.
fn checkpoint(calls: &[Call]) -> (Vec<(Call, [f64; 4])>, [f64; 4]) {
    let mut sums = [0.; 4];
    let checkpoints = calls
        .iter()
        .filter_map(|&call| match call {
            Call::Wheel(wheel) => {
                let (axis, x, y) = match wheel.delta {
                    Delta::Lines { x, y, .. } | Delta::FineLines { x, y, .. } => {
                        (0, f64::from(x), f64::from(y))
                    }
                    Delta::Pixels(x, y) => (2, x, y),
                };
                sums[axis] += x;
                sums[axis + 1] += y;
                None
            }
            _ => Some((call, sums)),
        })
        .collect();
    (checkpoints, sums)
}

#[test]
fn seeded_loop_order_matches_uncoalesced_delivery() {
    for seed in 1_u32..=32 {
        let mut state = seed;
        let mut events = Vec::new();
        let mut separated = Vec::new();
        for time in 1..=192 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = f64::from(time);
            let delta = f32::from(((state >> 16) & 7) as u8) - 4.;
            let event = match state >> 28 {
                0 => Event::Other(at, Boundary::Frame),
                1 => Event::Other(at, Boundary::Wake),
                2 => Event::Other(at, Boundary::Resize),
                3 => Event::Other(at, Boundary::Pointer),
                4 => Event::Other(at, Boundary::Command),
                5 => Event::Idle,
                6 | 7 => Event::Wheel(report(at, Delta::Pixels(0., f64::from(delta) / 4.))),
                _ => Event::Wheel(report(at, Delta::lines(0., delta / 4., COUNTS))),
            };
            events.push(event);
            separated.push(event);
            if matches!(event, Event::Wheel(_)) {
                separated.push(Event::Other(at, Boundary::Frame));
            }
        }
        for sequence in [&mut events, &mut separated] {
            sequence.push(Event::Other(193., Boundary::Frame));
        }
        let due = f64::from(seed) + 60.;
        let raw = run(&events, false, due);
        let combined = run(&events, true, due);
        assert_eq!(checkpoint(&raw), checkpoint(&combined), "seed {seed}");
        let mut expected = 0usize;
        let mut active: Option<Report> = None;
        for &call in &raw {
            match call {
                Call::Wheel(r) => {
                    if let Some(prev) = active {
                        if let Some(delta) = prev.sum(r) {
                            active = Some(Report { delta, ..r });
                        } else {
                            expected += 1;
                            active = Some(r);
                        }
                    } else {
                        active = Some(r);
                    }
                }
                _ => {
                    if active.take().is_some() {
                        expected += 1;
                    }
                    expected += 1;
                }
            }
        }
        if active.is_some() {
            expected += 1;
        }
        assert_eq!(combined.len(), expected, "seed {seed}");
        assert_eq!(
            run(&separated, true, due),
            run(&separated, false, due),
            "seed {seed}"
        );
    }
}
