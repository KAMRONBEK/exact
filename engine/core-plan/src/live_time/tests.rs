use super::*;

#[test]
fn english_time_wraps_tiny_negative_wall_to_midnight_not_noon() {
    let req = TimeRequest {
        datetime: 0.0,
        now: 0.0,
        format: "time-short",
        utc_offset: -1e-15,
    };
    assert_eq!(english(&req).as_deref(), Some("12:00 AM"));
    let med = TimeRequest {
        format: "time-medium",
        ..req
    };
    assert_eq!(english(&med).as_deref(), Some("12:00:00 AM"));
}

#[test]
fn idle_turns_share_both_maps_and_removal_only_copies_the_affected_map() {
    let mut core = exact_core::CoreSession::new(1);
    let (clock, bar) = core
        .turn(|t| Ok((t.create_text("")?, t.create_text("")?)))
        .unwrap();
    let mut live = LiveTimes::new(&crate::COLUMNS, None);
    live.nodes.insert(
        clock,
        LiveNode {
            is_time: true,
            due: Some(1000.),
            ..Default::default()
        },
    );
    Rc::make_mut(&mut live.intervals).insert(
        bar,
        Interval {
            due: Some(1500.),
            ..Default::default()
        },
    );
    live.next_due = Some(1000.);
    let mut names = exact_core::scene_names::Names::default();
    let idle = core
        .turn(|t| {
            let mut staged = None;
            let allocations = crate::state::work_tests::allocations(|| {
                staged = Some(live.stage(t, &mut names, 10., &live.context));
            });
            assert_eq!(allocations, 0);
            let (idle, changed) = staged.unwrap()?;
            assert!(!changed);
            Ok(idle)
        })
        .unwrap();
    assert!(Rc::ptr_eq(&idle.context, &live.context));
    assert!(idle.nodes.ptr_eq(&live.nodes));
    assert!(Rc::ptr_eq(&idle.intervals, &live.intervals));
    let (next, _) = core
        .turn(|t| {
            t.remove(clock)?;
            idle.stage(t, &mut names, 20., &idle.context)
        })
        .unwrap();
    assert!(next.nodes.is_empty());
    assert!(live.nodes.contains_key(&clock));
    assert!(Rc::ptr_eq(&next.intervals, &live.intervals));
    assert_eq!(live.due(), Some(1000.));
    assert_eq!(next.due(), Some(1500.));
}

#[test]
fn one_due_timer_copies_only_its_search_path() {
    let mut core = exact_core::CoreSession::new(1);
    let mut live = LiveTimes::new(&crate::COLUMNS, None);
    let mut names = exact_core::scene_names::Names::default();
    let clocks = core
        .turn(|t| {
            (0..127)
                .map(|_| t.create_text("00:00"))
                .collect::<Result<Vec<_>, _>>()
        })
        .unwrap();
    for &id in &clocks {
        live.nodes.insert(
            id,
            LiveNode {
                is_time: true,
                datetime: Some(if id == clocks[0] { 0. } else { 500. }),
                format: Some(format_index("timer")),
                due: Some(if id == clocks[0] { 1000. } else { 1500. }),
                text: Some("00:00".into()),
                ..Default::default()
            },
        );
    }
    live.next_due = Some(1000.);
    let (next, changed) = core
        .turn(|t| live.stage(t, &mut names, 1000., &live.context))
        .unwrap();
    assert!(changed);
    assert_eq!(core.reader().get(clocks[0]).unwrap().text, "00:01");
    assert_eq!(live.due(), Some(1000.));
    assert_eq!(next.due(), Some(1500.));
    // A 127-node AVL tree has at most ten levels.
    let copied = next.nodes.copied_from(&live.nodes);
    assert!(copied <= 10, "copied {copied} of {} timers", clocks.len());
}

#[test]
fn static_relative_reservation_matches_reference_samples() {
    let mut values = vec!["in 59 min, 59 sec".into(), "59 min, 59 sec ago".into()];
    for minutes in [
        59.0,
        23.0 * 60.0,
        29.0 * 1440.0,
        11.0 * 43_200.0,
        9998.0 * 525_600.0,
    ] {
        for sign in [-1.0, 1.0] {
            let q = TimeRequest {
                datetime: 0.0,
                now: sign * minutes * 60_000.0,
                format: "relative",
                utc_offset: 0.0,
            };
            if let Some(v) = english(&q) {
                values.push(v);
            }
        }
    }
    assert_eq!(RELATIVE_RESERVATION, values.join("\n"));
}

#[test]
fn changing_the_clock_origin_replaces_the_display_and_deadline_together() {
    let plan = contract::compile(
        r#"component App:
  view:
    time datetime=-119000 format="relative" testId="age"
"#,
    )
    .unwrap();
    let mut session = crate::boot(&plan, 1, crate::Constraints::new(320 * 64, 240 * 64)).unwrap();
    let age = session.target("age").unwrap();
    assert_eq!(session.reader().get(age).unwrap().text, "1 min. ago");
    assert_eq!(session.due().unwrap().0, 1000.);
    let context = TimeContext {
        epoch_at_zero: 2000.,
        ..Default::default()
    };
    assert!(session.set_time_context(context.clone()).unwrap());
    assert_eq!(session.reader().get(age).unwrap().text, "2 min. ago");
    assert_eq!(session.due().unwrap().0, 59000.);
    assert!(!session.set_time_context(context).unwrap());
}

#[test]
fn only_apple_countdowns_omit_the_leading_minute_zero() {
    use crate::AdmissionHost::{AndroidCanvas, AppKit, Portable, UIKit};

    for (seconds, short, padded) in [
        (120, "2:00", "02:00"),
        (75, "1:15", "01:15"),
        (0, "0:00", "00:00"),
        (3600, "1:00:00", "1:00:00"),
    ] {
        let show = |host, format| {
            let request = TimeRequest {
                datetime: f64::from(seconds) * 1000.,
                now: 0.,
                format,
                utc_offset: 0.,
            };
            duration(&request, host)
        };
        for host in [UIKit, AppKit] {
            assert_eq!(show(host, "countdown"), short);
            assert_eq!(show(host, "timer"), padded);
        }
        for host in [Portable, AndroidCanvas] {
            assert_eq!(show(host, "countdown"), padded);
        }
    }
}

#[cfg(all(not(exact_live_time), not(exact_transitions)))]
#[test]
fn fixed_reader_guards() {
    let live = LiveTimes::new(&crate::COLUMNS, None);
    let mut core = exact_core::CoreSession::new(1);
    let result = core.turn(|t| live.stage(t, &mut Default::default(), 0., &live.context));
    assert!(matches!(
        result,
        Err(exact_core::CoreVerdict::Refused(
            exact_core::RefusalCause::Fault(CoreFault::InvalidPlan)
        ))
    ));
    assert!(crate::presentation::transitions("opacity 200ms linear").is_none());
}

#[cfg(exact_preview_clock)]
#[test]
fn preview_countdown_holds_across_turns_without_scheduling_a_wake() {
    let plan = contract::compile(
        r#"component App:
  view:
    time datetime=5000 format="countdown" testId="remaining"
"#,
    )
    .unwrap();
    let admitted =
        crate::Admitted::<true, { u32::MAX }>::new(&plan, crate::tests::DYNAMIC).unwrap();
    let mut facts = exact_core_data::host_facts::HostFacts::default();
    facts.epoch_at_zero = 2000.;
    facts.preview_now = Some(2000.);
    let mut session = admitted
        .boot_with_facts(1, Default::default(), "/", 0., Some(facts))
        .unwrap();
    let clock = session.target("remaining").unwrap();
    assert_eq!(session.reader().get(clock).unwrap().text, "00:03");
    assert!(session.due().is_none());
    session.advance(6000.).unwrap();
    session
        .set_time_context(TimeContext {
            epoch_at_zero: 1000.,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(session.reader().get(clock).unwrap().text, "00:03");
    assert!(session.due().is_none());
}

#[test]
fn fixed_preview_holds_countdown_and_progress_without_a_wake() {
    let mut core = exact_core::CoreSession::new(1);
    let (clock, bar) = core
        .turn(|t| Ok((t.create_text("")?, t.create_text("")?)))
        .unwrap();
    let mut live = LiveTimes::new(&crate::COLUMNS, None);
    live.preview_now = Some(2000.);
    live.nodes.insert(
        clock,
        LiveNode {
            is_time: true,
            datetime: Some(5000.),
            format: Some(format_index("countdown")),
            ..Default::default()
        },
    );
    Rc::make_mut(&mut live.intervals).insert(
        bar,
        Interval {
            start: Some(0.),
            end: Some(5000.),
            ..Default::default()
        },
    );
    let mut names = exact_core::scene_names::Names::default();
    let expected = match AdmissionHost::CURRENT {
        AdmissionHost::UIKit | AdmissionHost::AppKit => "0:03",
        _ => "00:03",
    };
    for (elapsed, epoch_at_zero) in [(0., 2000.), (6000., 1000.)] {
        let context = TimeContext {
            epoch_at_zero,
            ..Default::default()
        };
        (live, _) = core
            .turn(|t| live.stage(t, &mut names, elapsed, &context))
            .unwrap();
        assert_eq!(core.reader().get(clock).unwrap().text, expected);
        assert_eq!(live.intervals[&bar].value, Some(0.4));
        assert_eq!(live.due(), None);
    }
}
