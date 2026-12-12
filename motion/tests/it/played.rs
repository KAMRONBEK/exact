//! A transition a host plays (`Engine::play_transition`): the engine keeps
//! it for a settle, an unrelated change and a removal until it ends, and
//! gives it up when a change, a hold or a new path takes it.
use exact_motion::{
    Animations, Change, Easing, Engine, Keyframes, PathCommand, PathValue, Property,
    TimingFunction, Transition, TransitionProperty, Transitions, Value,
};

const NODE: u64 = (5 << 32) | 9;
const P: Property = Property::Opacity;

fn observe(e: &mut Engine, x: f64) {
    observe_value(e, P, Value::scalar(x));
}

fn observe_value(e: &mut Engine, property: Property, value: Value) {
    e.observe(Change {
        node: NODE,
        property,
        value,
        velocity: None,
    })
    .unwrap();
}

fn linear(e: &mut Engine) {
    e.set_transitions(
        NODE,
        Transitions(vec![Transition::new(
            TransitionProperty::All,
            1.0,
            TimingFunction::Easing(Easing::Linear),
        )]),
    )
    .unwrap();
}

/// A one-second linear fade from 1 to 0, played from the start.
fn fading() -> Engine {
    let mut e = Engine::new();
    linear(&mut e);
    observe(&mut e, 1.0);
    e.frame();
    observe(&mut e, 0.0);
    assert!(e.play_transition(NODE, P).is_some());
    e.frame();
    e
}

#[test]
fn a_played_transition_settles_at_its_end() {
    exact_motion::link_transitions();
    let e = fading();
    assert!(e.quiescent(), "nothing for the display to drive");
    assert_eq!(e.settle_time(), Some(1.0), "an agent's settle waits for it");
}

#[test]
fn an_unchanged_target_keeps_it_played_until_it_ends() {
    exact_motion::link_transitions();
    let mut e = fading();
    e.advance(0.5).unwrap();
    // A commit that changes the node restates its rows
    observe(&mut e, 0.0);
    assert!(e.quiescent());
    assert_eq!(e.settle_time(), Some(1.0), "still played");
    e.advance(1.0).unwrap();
    assert!(!e.is_active(NODE, P), "ended, as played ones end");
    assert_eq!(e.settle_time(), None);
}

#[test]
fn a_removal_forgets_it() {
    exact_motion::link_transitions();
    let mut e = fading();
    e.remove(NODE);
    assert!(e.at_rest(NODE));
    assert_eq!(e.settle_time(), None);
    // Its property alone, retired and taken again settled
    let mut e = fading();
    assert!(e.remove_property(NODE, P));
    assert!(!e.is_played(NODE, P));
    e.set_transitions(NODE, Transitions(vec![])).unwrap();
    observe(&mut e, 1.0);
    assert!(e.at_rest(NODE));
}

#[test]
fn a_hold_takes_it_from_where_it_stands() {
    exact_motion::link_transitions();
    let mut e = fading();
    let held = e.begin_hold(NODE, P, 0.25, None).unwrap().unwrap();
    assert_eq!(
        held.value,
        Value::scalar(0.75),
        "not the target it presented"
    );
    assert!(!e.is_played(NODE, P));
    // A transform hold takes a played translate the same way
    let mut e = Engine::new();
    linear(&mut e);
    observe_value(&mut e, Property::Translate, Value::ZERO);
    observe_value(&mut e, Property::Scale, Value::new(1.0, 1.0));
    e.frame();
    observe_value(&mut e, Property::Translate, Value::new(100.0, 0.0));
    assert!(e.play_transition(NODE, Property::Translate).is_some());
    let held = e.begin_transform_hold(NODE, 0.25, None).unwrap().unwrap();
    assert_eq!(held.translate().value, Value::new(25.0, 0.0));
    assert!(!e.is_played(NODE, Property::Translate));
}

#[test]
fn an_unchanged_colour_target_keeps_a_transition_between_colour_spaces() {
    exact_motion::link_transitions();
    let red = exact_motion::color::parse("#ff0000").unwrap();
    let mut e = Engine::new();
    linear(&mut e);
    observe_value(
        &mut e,
        Property::BackgroundColor,
        Value::oklab(0.5, 0.1, 0.1, 1.0),
    );
    e.frame();
    observe_value(&mut e, Property::BackgroundColor, red);
    e.advance(0.5).unwrap();
    let halfway = e.value(NODE, Property::BackgroundColor);
    // It runs in Oklab; the commit restates the target in sRGB
    observe_value(&mut e, Property::BackgroundColor, red);
    assert_eq!(e.value(NODE, Property::BackgroundColor), halfway);
    assert_eq!(e.settle_time(), Some(1.0), "not started again");
}

#[test]
fn its_end_shows_the_animation_it_covered() {
    exact_motion::link_transitions();
    exact_motion::link_animations();
    let fade = Keyframes::parse("from{opacity:0}to{opacity:1}").unwrap();
    let mut row = Animations::parse("fade 2s linear -1s paused").unwrap();
    row.resolve(|name| (name == "fade").then_some(&fade));
    let mut e = fading();
    e.set_animations(NODE, &row).unwrap();
    e.frame();
    e.advance(1.0).unwrap();
    let shown = e
        .frame()
        .into_iter()
        .find(|p| p.node == NODE && p.property == P)
        .map(|p| p.value.x);
    assert_eq!(shown, Some(0.5), "the paused animation, a second in");
}

#[test]
fn a_new_path_takes_its_curve_back() {
    exact_motion::link_transitions();
    let path = |y: f64| {
        PathValue(vec![
            PathCommand {
                verb: b'M',
                args: [6.0, y, 0.0, 0.0, 0.0, 0.0, 0.0],
            },
            PathCommand {
                verb: b'L',
                args: [18.0, 24.0 - y, 0.0, 0.0, 0.0, 0.0, 0.0],
            },
        ])
    };
    let line = PathValue(vec![PathCommand {
        verb: b'M',
        args: [0.0; 7],
    }]);
    for next in [path(9.0), line] {
        let mut e = Engine::new();
        e.set_transitions(NODE, Transitions::parse("d 400ms linear").unwrap())
            .unwrap();
        e.observe_path(NODE, Some(path(9.0)));
        e.observe_path(NODE, Some(path(15.0)));
        assert!(e.play_transition(NODE, Property::D).is_some());
        assert!(e.played_path(NODE).is_some());
        // Turned back (the engine samples it), or a path it cannot move to
        e.observe_path(NODE, Some(next));
        assert!(e.played_path(NODE).is_none());
        assert!(!e.is_played(NODE, Property::D));
    }
}

/// A host that can no longer play its transition gives it back: the
/// engine samples it again from where its curve is, and drives the clock.
#[test]
fn a_reclaimed_transition_is_sampled_from_where_its_curve_is() {
    exact_motion::link_transitions();
    let mut e = fading();
    e.advance(0.25).unwrap();
    assert!(e.played_transitions().any(|k| k == (NODE, P)));
    assert!(e.reclaim_transition(NODE, P));
    assert!(!e.is_played(NODE, P));
    assert!(!e.quiescent(), "the display drives it again");
    let shown = e.frame();
    assert_eq!(shown.len(), 1);
    assert!((shown[0].value.x - 0.75).abs() < 1e-9, "{shown:?}");
    e.advance(0.5).unwrap();
    assert!(
        (e.value(NODE, P).unwrap().x - 0.5).abs() < 1e-9,
        "sampled at 0.5 s"
    );
    assert!(!e.reclaim_transition(NODE, P), "it is no longer the host's");
}

#[test]
fn updating_a_played_scalar_transition_under_a_lowered_animation_updates_resting_target() {
    exact_motion::link_transitions();
    exact_motion::link_animations();
    let mut e = Engine::new();
    e.set_lowered(true);
    e.set_transitions(
        NODE,
        Transitions(vec![Transition::new(
            TransitionProperty::Property(P),
            2.0,
            TimingFunction::Easing(Easing::Linear),
        )]),
    )
    .unwrap();
    observe(&mut e, 1.0);
    e.frame();
    observe(&mut e, 0.0);
    assert!(e.play_transition(NODE, P).is_some());
    e.frame();

    e.advance(0.25).unwrap();
    let fade = Keyframes::parse("from{opacity:0.2}to{opacity:0.6}").unwrap();
    let mut row = Animations::parse("fade 0.5s linear").unwrap();
    row.resolve(|name| (name == "fade").then_some(&fade));
    e.set_animations(NODE, &row).unwrap();
    e.frame();

    e.advance(0.5).unwrap();
    observe(&mut e, 0.8);
    assert!(e.is_played(NODE, P), "the curve still runs to its old end");
    assert_eq!(
        e.value(NODE, P),
        Some(Value::scalar(0.8)),
        "host resting target must move to the new row"
    );
    let dirty: Vec<_> = e.frame();
    assert!(
        dirty
            .iter()
            .any(|p| p.node == NODE && p.property == P && p.value == Value::scalar(0.8)),
        "host must be notified to paint the updated resting target: {dirty:?}"
    );
}

#[test]
fn a_played_list_transition_presents_none_refuses_diverged_handover_and_reclaims_on_divergence() {
    exact_motion::link_transitions();
    exact_motion::link_animations();
    let clip = |d: &str| exact_motion::ClipValue::parse(d).unwrap();
    let path_a = clip("path('M0 0H10V10H0Z')");
    let path_b = clip("path('M0 0H20V20H0Z')");
    let path_c = clip("path('M0 0H30V30H0Z')");
    let hold_kf = Keyframes::parse("from{clip-path:inset(40px)}to{clip-path:inset(40px)}").unwrap();
    let mut hold = Animations::parse("hold 1s linear").unwrap();
    hold.resolve(|_| Some(&hold_kf));

    // 1. Handed-over clip-path transition presents None (the row), not `end`.
    let mut e = Engine::new();
    e.set_transitions(NODE, Transitions::parse("clip-path 2s linear").unwrap())
        .unwrap();
    e.observe_clip(NODE, Some(path_a.clone()), true);
    e.observe_clip(NODE, Some(path_b.clone()), false);
    assert!(e.play_transition(NODE, Property::ClipPath).is_some());
    assert_eq!(
        e.presented_clip(NODE),
        None,
        "a host-played clip transition must present None so the host writes the model row"
    );
    assert!(e.played_clip(NODE).is_some());

    // Same for `d`: a host-played path transition presents None.
    let d_a = PathValue(vec![PathCommand {
        verb: b'M',
        args: [0.0; 7],
    }]);
    let d_b = PathValue(vec![PathCommand {
        verb: b'M',
        args: [10.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    }]);
    e.set_transitions(
        NODE,
        Transitions::parse("clip-path 2s linear, d 2s linear").unwrap(),
    )
    .unwrap();
    e.observe_path(NODE, Some(d_a));
    e.observe_path(NODE, Some(d_b));
    assert!(e.play_transition(NODE, Property::D).is_some());
    assert_eq!(e.presented_path(NODE), None);

    // 2. If `target` diverged from `end` under an animation, `play_transition`
    // must refuse handover once the animation stops.
    let mut e = Engine::new();
    e.set_transitions(NODE, Transitions::parse("clip-path 2s linear").unwrap())
        .unwrap();
    e.observe_clip(NODE, Some(path_a.clone()), true);
    e.observe_clip(NODE, Some(path_b.clone()), false);
    e.advance(0.25).unwrap();
    e.set_animations(NODE, &hold).unwrap();
    e.advance(0.5).unwrap();
    e.observe_clip(NODE, Some(path_c.clone()), false);
    e.advance(0.75).unwrap();
    e.set_animations(NODE, &Animations::NONE).unwrap();
    assert!(
        e.play_transition(NODE, Property::ClipPath).is_none(),
        "must not hand over a list transition whose target diverged from its curve end"
    );
    assert!(!e.quiescent(), "stays sampled until the curve finishes");

    // 3. If a clip transition is already played and its row diverges under an
    // animation, `observe_clip` reclaims it back to `running`.
    let mut e = Engine::new();
    e.set_lowered(true);
    e.set_transitions(NODE, Transitions::parse("clip-path 2s linear").unwrap())
        .unwrap();
    e.observe_clip(NODE, Some(path_a), true);
    e.observe_clip(NODE, Some(path_b), false);
    assert!(e.play_transition(NODE, Property::ClipPath).is_some());
    e.frame();
    e.advance(0.25).unwrap();
    e.set_animations(NODE, &hold).unwrap();
    e.advance(0.5).unwrap();
    e.observe_clip(NODE, Some(path_c), false);
    assert!(
        !e.is_played(NODE, Property::ClipPath),
        "diverged row must reclaim the already-played list transition"
    );
    assert!(!e.quiescent(), "reclaimed transition is sampled again");
    assert!(e.presented_clip(NODE).is_some());
}
