//! Exit animations and layout transitions in the engine (LLP 1063).

use crate::keyframed;
use exact_motion::{
    engine::TransformTrack, transform::TransformList, AnimationError, Animations, Change, Engine,
    Property, Transitions, Value,
};

const NODE: u64 = 3;
const FADE: &str = "@keyframes fade{from{opacity:1}to{opacity:0}}";

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "expected {expected}, got {actual}"
    );
}

fn at(engine: &mut Engine, node: u64, x: f64, y: f64) {
    sized(engine, node, x, y, 100.0, 20.0);
}

fn sized(engine: &mut Engine, node: u64, x: f64, y: f64, w: f64, h: f64) {
    engine
        .observe(Change {
            node,
            property: Property::Layout,
            value: Value::four(x, y, w, h),
            velocity: None,
        })
        .unwrap();
}

#[test]
fn a_layout_change_is_first_seen_then_moves_under_its_own_row_only() {
    let mut engine = Engine::new();
    engine
        .set_transitions(NODE, Transitions::parse("all 1s linear").unwrap())
        .unwrap();
    at(&mut engine, NODE, 0.0, 100.0);
    // `transition: all` is not a layout transition: the box jumps.
    at(&mut engine, NODE, 0.0, 40.0);
    assert!(engine.quiescent());
    assert_eq!(
        engine.sampled_value(NODE, Property::Layout),
        Some(Value::four(0.0, 40.0, 100.0, 20.0))
    );

    engine
        .set_layout_transition(NODE, &Transitions::parse("1s linear").unwrap())
        .unwrap();
    at(&mut engine, NODE, 0.0, 0.0);
    engine.advance(0.25).unwrap();
    close(
        engine.sampled_value(NODE, Property::Layout).unwrap().y,
        30.0,
    );
    close(engine.settle_time().unwrap(), 1.0);
    // Interrupted, it starts from where it is, not where it was laid out.
    at(&mut engine, NODE, 0.0, 60.0);
    close(
        engine.sampled_value(NODE, Property::Layout).unwrap().y,
        30.0,
    );
    engine.advance(1.25).unwrap();
    close(
        engine.sampled_value(NODE, Property::Layout).unwrap().y,
        60.0,
    );
    assert!(engine.quiescent());
}

#[test]
fn a_declaration_naming_a_property_does_not_cover_layout() {
    let mut engine = Engine::new();
    engine
        .set_layout_transition(NODE, &Transitions::parse("opacity 1s").unwrap())
        .unwrap();
    at(&mut engine, NODE, 0.0, 0.0);
    at(&mut engine, NODE, 10.0, 0.0);
    assert!(engine.quiescent());
    assert!(Property::from_name("layout").is_none(), "never authorable");
}

#[test]
fn a_box_that_grows_grows_under_its_layout_transition() {
    let mut engine = Engine::new();
    engine
        .set_layout_transition(NODE, &Transitions::parse("1s linear").unwrap())
        .unwrap();
    sized(&mut engine, NODE, 0.0, 0.0, 100.0, 40.0);
    // An accordion opens: its size moves as its place does.
    sized(&mut engine, NODE, 0.0, 0.0, 100.0, 240.0);
    engine.advance(0.25).unwrap();
    let shown = engine.sampled_value(NODE, Property::Layout).unwrap();
    close(shown.z, 100.0);
    close(shown.w, 90.0);
    close(engine.settle_time().unwrap(), 1.0);
}

#[test]
fn a_spring_layout_rests_in_points_on_every_axis() {
    let mut engine = Engine::new();
    engine
        .set_layout_transition(
            NODE,
            &Transitions::parse("-exact-spring(300, 30, 1)").unwrap(),
        )
        .unwrap();
    sized(&mut engine, NODE, 0.0, 0.0, 100.0, 40.0);
    sized(&mut engine, NODE, 0.0, 300.0, 100.0, 41.0);
    let config = exact_motion::SpringConfig {
        stiffness: 300.0,
        damping: 30.0,
        mass: 1.0,
    };
    // The longest axis sets the end: 300 points, at the same rest threshold
    // the web lowers each move with.
    close(
        engine.settle_time().unwrap(),
        config.settle_time(-300.0, 0.0),
    );
    assert!(config.settle_time(-300.0, 0.0) > config.settle_time(-1.0, 0.0));
}

#[test]
fn an_exit_restarts_even_under_the_entry_keyframes_and_reports_its_end() {
    let mut engine = Engine::new();
    engine
        .observe(Change {
            node: NODE,
            property: Property::Opacity,
            value: Value::scalar(1.0),
            velocity: None,
        })
        .unwrap();
    let entry = keyframed(&format!("fade 1s linear {FADE}")).unwrap();
    engine.set_animations(NODE, &entry).unwrap();
    engine.advance(0.5).unwrap();
    close(
        engine.sampled_value(NODE, Property::Opacity).unwrap().x,
        0.5,
    );
    // The same keyframes as the exit: set_animations alone would continue.
    let end = engine.play_exit(NODE, &entry).unwrap();
    close(end, 1.5);
    close(
        engine.sampled_value(NODE, Property::Opacity).unwrap().x,
        1.0,
    );
    close(engine.settle_time().unwrap(), 1.5);
    // The frame at the end still samples it; the next finds it done.
    engine.advance(1.5).unwrap();
    engine.advance(1.6).unwrap();
    assert!(engine.quiescent());
}

#[test]
fn an_exit_composites_over_the_animations_the_node_already_plays() {
    const SPIN: &str = "@keyframes spin{from{rotate:0deg}to{rotate:360deg}}";
    let mut engine = Engine::new();
    for (property, value) in [(Property::Rotate, 0.0), (Property::Opacity, 1.0)] {
        engine
            .observe(Change {
                node: NODE,
                property,
                value: Value::scalar(value),
                velocity: None,
            })
            .unwrap();
    }
    let spin = keyframed(&format!("spin 1s linear infinite {SPIN}")).unwrap();
    engine.set_animations(NODE, &spin).unwrap();
    engine.advance(0.25).unwrap();
    let exit = keyframed(&format!("fade 1s linear {FADE}")).unwrap();
    let end = engine.play_exit(NODE, &exit).unwrap();
    close(end, 1.25);
    engine.advance(0.75).unwrap();
    // The spinner keeps spinning while it fades: neither replaces the other.
    close(
        engine.sampled_value(NODE, Property::Rotate).unwrap().x,
        270.0,
    );
    close(
        engine.sampled_value(NODE, Property::Opacity).unwrap().x,
        0.5,
    );
    // Only the exit is waited for: the endless spin is not.
    close(engine.settle_time().unwrap(), 1.25);
    let endless = keyframed(&format!("fade 1s infinite {FADE}")).unwrap();
    assert!(engine.play_exit(NODE, &endless).is_err());
}

#[test]
fn an_exit_must_end() {
    for endless in ["fade 1s infinite", "fade 1s paused"] {
        let a = keyframed(&format!("{endless} {FADE}")).unwrap();
        assert_eq!(a.validate(), Ok(()));
        assert_eq!(
            a.validate_ending(),
            Err(AnimationError::Endless),
            "{endless}"
        );
    }
    let a = keyframed(&format!("fade 200ms 100ms 2 {FADE}")).unwrap();
    assert_eq!(a.validate_ending(), Ok(()));
    close(a.end_time(), 0.5);
}

/// Under `still` (a scrub's frame, LLP 1121 D13) a layout change jumps, and
/// one moving stops at the new box; outside it the next moves again.
#[test]
fn a_still_layout_change_jumps_and_stops_one_moving() {
    let mut engine = Engine::new();
    engine
        .set_layout_transition(NODE, &Transitions::parse("1s linear").unwrap())
        .unwrap();
    at(&mut engine, NODE, 0.0, 100.0);
    at(&mut engine, NODE, 0.0, 0.0);
    engine.advance(0.25).unwrap();
    close(
        engine.sampled_value(NODE, Property::Layout).unwrap().y,
        75.0,
    );
    {
        engine.set_still(true);
        at(&mut engine, NODE, 0.0, 40.0);
        close(
            engine.sampled_value(NODE, Property::Layout).unwrap().y,
            40.0,
        );
        assert!(engine.quiescent(), "stopped");
        engine.set_still(false);
    }
    at(&mut engine, NODE, 0.0, 80.0);
    engine.advance(0.5).unwrap();
    close(
        engine.sampled_value(NODE, Property::Layout).unwrap().y,
        50.0,
    );
}

const BACK: u64 = 4;

/// Give a box an opacity of 1, no offset and this `animation` row.
fn mount(engine: &mut Engine, node: u64, row: &str) {
    engine.set_animations(node, &rows(row)).unwrap();
    for (property, value) in [(Property::Opacity, 1.), (Property::Translate, 0.)] {
        let value = Value::scalar(value);
        let change = Change {
            node,
            property,
            value,
            velocity: None,
        };
        engine.observe(change).unwrap();
    }
}

fn rows(row: &str) -> Animations {
    const RULES: &str = "@keyframes leave{to{opacity:0;translate:100px}}\
        @keyframes fade{to{opacity:0}}@keyframes slide{to{translate:100px}}\
        @keyframes held{from{opacity:0.8}to{opacity:0}}\
        @keyframes appear{from{opacity:0}}@keyframes late{50%{opacity:0.2}}\
        @keyframes enter{from{opacity:0;translate:100px}}";
    match row {
        "" => Animations::NONE,
        row => keyframed(&format!("{row} {RULES}")).unwrap(),
    }
}

/// The element `gone` leaves with `exit`, and `node` takes its place `after` seconds.
fn turn(engine: &mut Engine, [gone, node]: [u64; 2], exit: &str, after: f64, row: &str) {
    let exit = rows(exit);
    engine.play_exit(gone, &exit).unwrap();
    engine.advance(engine.now() + after).unwrap();
    mount(engine, node, row);
    engine.turn_exit(gone, exit.0.len(), node, None);
    engine.remove(gone);
}

fn look(engine: &Engine, node: u64) -> [f64; 2] {
    let value = |property| engine.sampled_value(node, property).unwrap().x;
    [value(Property::Opacity), value(Property::Translate)]
}

/// What the element shows at each of these times after now.
#[track_caller]
fn course<const N: usize>(engine: &mut Engine, node: u64, course: [(f64, [f64; 2]); N]) {
    let start = engine.now();
    for (after, expected) in course {
        engine.advance(start + after).unwrap();
        let seen = look(engine, node);
        let near = |i: usize| (seen[i] - expected[i]).abs() < 1e-6;
        assert!(
            near(0) && near(1),
            "{seen:?} after {after}, not {expected:?}"
        );
    }
}

#[test]
fn an_element_that_returns_goes_back_from_what_its_exit_showed() {
    let mut engine = Engine::new();
    mount(&mut engine, NODE, "");
    turn(&mut engine, [NODE, BACK], "leave 1s linear both", 0.4, "");
    // It takes as long as the exit has played, also when the app states its row again.
    course(&mut engine, BACK, [(0., [0.6, 40.]), (0.2, [0.8, 20.])]);
    engine.set_animations(BACK, &Animations::NONE).unwrap();
    course(&mut engine, BACK, [(0.1, [0.9, 10.]), (0.2, [1., 0.])]);
    engine.advance(2.).unwrap();
    assert!(engine.quiescent() && engine.next_change().is_none());
    engine.set_animations(BACK, &Animations::NONE).unwrap();
    assert!(engine.animation_plays(BACK).is_empty());
}

#[test]
fn a_second_exit_starts_on_the_way_back_and_adds_what_was_left_of_it() {
    let mut engine = Engine::new();
    mount(&mut engine, NODE, "");
    turn(&mut engine, [NODE, BACK], "leave 1s linear both", 0.4, "");
    engine.advance(0.6).unwrap();
    // 0.2 s are left. The new exit starts at 0.8 and 20 pixels.
    engine
        .play_exit(BACK, &rows("leave 1s linear both"))
        .unwrap();
    course(&mut engine, BACK, [(0., [0.8, 20.]), (0.5, [0.4, 60.])]);
    mount(&mut engine, NODE, "");
    engine.turn_exit(BACK, 1, NODE, None);
    engine.remove(BACK);
    course(
        &mut engine,
        NODE,
        [(0., [0.4, 60.]), (0.35, [0.7, 30.]), (0.7, [1., 0.])],
    );

    // At once, before a frame: it goes on as if nothing had happened.
    let mut engine = Engine::new();
    mount(&mut engine, NODE, "");
    turn(&mut engine, [NODE, BACK], "leave 1s linear both", 0.4, "");
    engine.advance(0.6).unwrap();
    mount(&mut engine, NODE, "");
    engine.stay(BACK, NODE);
    engine.remove(BACK);
    course(
        &mut engine,
        NODE,
        [(0., [0.8, 20.]), (0.1, [0.9, 10.]), (0.2, [1., 0.])],
    );
}

#[test]
fn an_exit_during_the_first_entrance_starts_from_what_it_shows() {
    let mut engine = Engine::new();
    mount(&mut engine, NODE, "appear 1s linear");
    engine.advance(0.5).unwrap();
    engine.play_exit(NODE, &rows("fade 1s linear")).unwrap();
    course(&mut engine, NODE, [(0., [0.5, 0.]), (0.5, [0.25, 0.])]);
}

#[test]
fn an_exit_leaves_the_rest_of_an_entrance_moving() {
    let mut engine = Engine::new();
    mount(&mut engine, NODE, "enter 1s linear");
    engine.advance(0.5).unwrap();
    engine.play_exit(NODE, &rows("fade 1s linear")).unwrap();
    course(
        &mut engine,
        NODE,
        [(0., [0.5, 50.]), (0.25, [0.375, 25.]), (0.5, [0.25, 0.])],
    );
}

#[test]
fn an_endless_animation_gives_an_exit_no_start_beside_an_entrance() {
    let mut engine = Engine::new();
    mount(
        &mut engine,
        NODE,
        "appear 2s linear, slide 1s linear infinite",
    );
    engine.advance(0.5).unwrap();
    engine.play_exit(NODE, &rows("leave 1s linear")).unwrap();
    let shown = [(0., [0.25, 0.]), (0.25, [0.1875, 25.]), (0.5, [0.125, 50.])];
    course(&mut engine, NODE, shown);
}

#[test]
fn a_value_stops_waiting_for_an_entrance_that_the_app_takes_away() {
    for row in ["", "late 1s linear"] {
        let mut engine = Engine::new();
        mount(&mut engine, NODE, "");
        let (exit, entrance) = ("leave 1s linear both", "appear 1s linear 200ms");
        turn(&mut engine, [NODE, BACK], exit, 0.4, entrance);
        engine.set_animations(BACK, &rows(entrance)).unwrap();
        course(&mut engine, BACK, [(0.1, [0.6, 30.])]);
        engine.frame();
        engine.set_animations(BACK, &rows(row)).unwrap();
        let mut changed = engine.frame().into_iter();
        assert!(changed.any(|v| v.property == Property::Opacity && v.value.x == 1.));
        course(
            &mut engine,
            BACK,
            [
                (0., [1., 30.]),
                (0.1, [if row.is_empty() { 1. } else { 0.84 }, 20.]),
            ],
        );
    }
}

#[test]
fn an_animation_that_starts_during_a_return_shows_over_it() {
    let mut engine = Engine::new();
    mount(&mut engine, NODE, "");
    turn(&mut engine, [NODE, BACK], "leave 1s linear both", 0.4, "");
    engine.advance(0.6).unwrap();
    engine
        .set_animations(BACK, &rows("held 1s linear"))
        .unwrap();
    course(&mut engine, BACK, [(0., [0.8, 20.]), (0.1, [0.72, 10.])]);
}

#[test]
fn an_animation_over_a_turned_entrance_starts_at_the_value_of_the_element() {
    let mut engine = Engine::new();
    mount(&mut engine, NODE, "");
    let row = "appear 1s linear, late 1s linear 500ms infinite";
    turn(&mut engine, [NODE, BACK], "leave 1s linear both", 0.4, row);
    course(&mut engine, BACK, [(0.25, [0.7, 15.]), (0.75, [0.6, 0.])]);
}

#[test]
fn the_wait_for_an_entrance_adds_nothing_to_the_next_return() {
    let exit = "leave 1s linear both";
    let mut engine = Engine::new();
    mount(&mut engine, NODE, "");
    let row = "appear 1s linear 200ms";
    turn(&mut engine, [NODE, BACK], exit, 0.4, row);
    engine.advance(0.5).unwrap();
    turn(&mut engine, [BACK, NODE], exit, 0.3, "");
    course(
        &mut engine,
        NODE,
        [(0., [0.42, 51.]), (0.15, [0.71, 38.25]), (0.3, [1., 25.5])],
    );
}

#[test]
fn an_entrance_starts_at_what_the_exit_showed() {
    let exit = "leave 1s linear both";
    let mut engine = Engine::new();
    mount(&mut engine, NODE, "");
    turn(
        &mut engine,
        [NODE, BACK],
        exit,
        0.4,
        "appear 2s linear both",
    );
    // The offset that the entrance leaves alone returns in its own time.
    course(&mut engine, BACK, [(0., [0.6, 40.]), (0.2, [0.64, 20.])]);
    engine
        .set_animations(BACK, &rows("appear 2s linear both"))
        .unwrap();
    course(&mut engine, BACK, [(0.8, [0.8, 0.]), (1.8, [1., 0.])]);

    // It holds the value while the entrance waits without a fill.
    let mut engine = Engine::new();
    mount(&mut engine, NODE, "");
    turn(
        &mut engine,
        [NODE, BACK],
        exit,
        0.4,
        "appear 1s linear 200ms",
    );
    course(
        &mut engine,
        BACK,
        [(0., [0.6, 40.]), (0.1, [0.6, 30.]), (0.7, [0.8, 0.])],
    );

    // One that repeats keeps its own keyframes.
    let mut engine = Engine::new();
    mount(&mut engine, NODE, "");
    turn(
        &mut engine,
        [NODE, BACK],
        exit,
        0.4,
        "appear 1s linear infinite",
    );
    course(&mut engine, BACK, [(0., [0., 40.]), (0.5, [0.5, 0.])]);
}

#[test]
fn each_property_returns_with_the_time_and_easing_of_its_own_exit() {
    let mut engine = Engine::new();
    mount(&mut engine, NODE, "");
    let exit = "fade 1s linear 100ms, slide 320ms steps(4) both";
    turn(&mut engine, [NODE, BACK], exit, 0.3, "");
    course(
        &mut engine,
        BACK,
        [(0., [0.8, 75.]), (0.1, [0.9, 56.25]), (0.2, [1., 37.5])],
    );

    // A delay counts while the exit holds a first keyframe, and never more than one iteration.
    for (exit, after, shown, half) in [
        ("held 1s linear 1s both", 0.4, 0.8, 0.2),
        ("held 1s linear 1s", 0.4, 1., 0.2),
        ("held 1s linear 1s both", 1.5, 0.4, 0.5),
    ] {
        let mut engine = Engine::new();
        mount(&mut engine, NODE, "");
        turn(&mut engine, [NODE, BACK], exit, after, "");
        let middle = (shown + 1.) / 2.;
        course(&mut engine, BACK, [(0., [shown, 0.]), (half, [middle, 0.])]);
    }
}

#[test]
fn a_turned_transform_list_returns_beside_the_other_properties() {
    let mut engine = Engine::new();
    engine
        .observe(Change {
            node: NODE,
            property: Property::Opacity,
            value: Value::scalar(1.),
            velocity: None,
        })
        .unwrap();
    let exit =
        keyframed("bend 1s linear @keyframes bend{to{transform:translateX(100px)}}").unwrap();
    engine.play_exit(NODE, &exit).unwrap();
    engine.advance(0.4).unwrap();
    let none = TransformTrack::new(TransformList::default());
    let shown = none.sample(&engine, NODE);
    let mut track = none.clone();
    track.observe(&mut engine, BACK, TransformList::default());
    engine.turn_exit(NODE, 1, BACK, Some(&shown));
    for (now, x) in [(0.4, 40.), (0.6, 20.), (0.8, 0.)] {
        engine.advance(now).unwrap();
        close(track.sample(&engine, BACK).matrix()[4].into(), x);
    }
}

#[test]
fn a_return_waits_for_the_frame_and_ends_with_animations_off() {
    let mut engine = Engine::new();
    engine.set_start_on_frame(true, 0.).unwrap();
    mount(&mut engine, NODE, "");
    engine.present_frame(1.).unwrap();
    let exit = rows("leave 1s linear both");
    engine.play_exit(NODE, &exit).unwrap();
    for frame in [2., 2.4] {
        engine.present_frame(frame).unwrap();
    }
    mount(&mut engine, BACK, "");
    engine.turn_exit(NODE, 1, BACK, None);
    for (frame, opacity) in [(5., 0.6), (5.2, 0.8)] {
        engine.present_frame(frame).unwrap();
        assert!((look(&engine, BACK)[0] - opacity).abs() < 1e-6);
    }
    engine.set_still(true);
    engine.set_animations(BACK, &Animations::NONE).unwrap();
    assert_eq!(look(&engine, BACK), [1., 0.]);
}
