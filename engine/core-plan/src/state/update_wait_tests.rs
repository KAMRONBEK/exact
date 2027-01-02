use super::*;
use crate::{boot_linked, Constraints, Links, PlanRef};

const DYNAMIC: Links = Links {
    property_mask: crate::DYNAMIC.property_mask | crate::COMPONENTS,
    ..crate::DYNAMIC
};

const UPDATE: &str = r#"component App:
  state tick = 0
  state label = "start"
  action observe:
    tick = tick + 1
  action redraw:
    label = "changed"
  task joined mount:
    every(10, observe, wait=update)
  task normal mount:
    after(12, redraw)
  view:
    text `${label} ${tick}`
"#;

/// The same tasks, with the waiting one in a component called with `key=`.
fn keyed() -> String {
    let source = UPDATE
        .replace(
            "  task joined mount:\n    every(10, observe, wait=update)\n",
            "",
        )
        .replace(
            "    text `",
            "    column:\n      Card(seen=observe) key=\"one\"\n      text `",
        );
    source
        + "component Card(seen: action):\n  task joined mount:\n    every(10, seen, wait=update)\n  view:\n    text \"card\"\n"
}

#[test]
fn appkit_admits_only_the_update_wait() {
    for source in [UPDATE, &keyed()] {
        appkit_admits_only_the_update_wait_in(source);
    }
}

fn appkit_admits_only_the_update_wait_in(source: &str) {
    let plan = contract::compile(source).unwrap();
    let report = DYNAMIC.admit_appkit(&plan).unwrap();
    assert!(report.missing.is_empty(), "{:?}", report.missing);
    assert_eq!(report.used.get("timers.wait.2"), Some(&1));
    for option in ["wait=frame", "wait=scrollend", "wait=idle", "tolerance=5"] {
        let other = contract::compile(&source.replace("wait=update", option)).unwrap();
        assert!(
            !DYNAMIC.admit_appkit(&other).unwrap().missing.is_empty(),
            "{option}"
        );
    }
    for host in [
        crate::AdmissionHost::Portable,
        crate::AdmissionHost::UIKit,
        crate::AdmissionHost::AndroidCanvas,
    ] {
        assert_eq!(
            DYNAMIC
                .admit_on(host, &plan, |_, _| {})
                .unwrap()
                .missing
                .get("timers.wait.2"),
            Some(&1)
        );
    }
}

/// The session, and the rows of the waiting timer and the other one.
fn mounted(source: &str) -> (crate::Session<true, { u32::MAX }>, [usize; 2]) {
    let plain = contract::compile(&source.replace(", wait=update", "")).unwrap();
    let mut session = boot_linked::<true, { u32::MAX }>(
        &plain,
        1,
        Constraints::new(320 * 64, 240 * 64),
        "/",
        0.,
        DYNAMIC,
    )
    .unwrap();
    // Isolate the scheduler from the build host's admission rules.
    let timers = &mut PlanRef::make_mut(&mut session.plan).timers;
    let joined = timers.iter().position(|t| t.interval_ms == 10).unwrap();
    timers[joined].wait = 2;
    (session, [joined, 1 - joined])
}

#[test]
fn virtual_advance_observes_every_nominal_beat_even_with_a_frozen_revision() {
    let (mut session, _) = mounted(UPDATE);
    let _frozen = session.take_revision().unwrap();
    assert!(session.visit_due(100., |session, at, _| {
        session.advance(at - session.now()).unwrap();
        session.run_due().unwrap();
        true
    }));
    assert_eq!(session.slot_by_name("tick"), Some(&Value::Number(10.)));
    assert_eq!(session.due(), Some((110., crate::Due::Timer(0))));
}

#[test]
fn update_wait_tracks_pending_and_in_flight_layout_without_holding_other_timers() {
    for source in [UPDATE, &keyed()] {
        update_wait_tracks_layout_in(source);
    }
}

fn update_wait_tracks_layout_in(source: &str) {
    let (mut session, [joined, normal]) = mounted(source);
    assert_eq!(
        session.due_for_clock(true),
        Some((12., crate::Due::Timer(normal)))
    );
    session.advance(15.).unwrap();
    let start = session.take_revision().unwrap();
    assert!(
        session.visit_clock_due(15., true, true, |session, at, due| {
            assert_eq!((at, due), (12., crate::Due::Timer(normal)));
            assert_eq!(
                session.run_due_at(true, 15.).unwrap(),
                [exact_plan::SlotsId(1)]
            );
            true
        })
    );
    assert_eq!(session.due_for_clock(true), None);
    assert!(session.run_due_at(true, 15.).unwrap().is_empty());
    session.acknowledge(start.epoch).unwrap();
    assert!(session.run_due_at(true, 15.).unwrap().is_empty());
    let changed = session.take_revision().unwrap();
    assert!(session.run_due_at(true, 15.).unwrap().is_empty());
    session.acknowledge(changed.epoch).unwrap();
    assert_eq!(
        session.run_due_at(true, 15.).unwrap(),
        [exact_plan::SlotsId(0)]
    );
    assert_eq!(session.due(), Some((20., crate::Due::Timer(joined))));
    let observed = session.take_revision().unwrap();
    session.acknowledge(observed.epoch).unwrap();
    session.advance(5.).unwrap();
    assert_eq!(
        session.run_due_at(true, 20.).unwrap(),
        [exact_plan::SlotsId(0)]
    );
}
