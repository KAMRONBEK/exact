//! Animations that follow a drag instead of the clock.

use super::*;
use crate::desktop::motion::Play;

const DRAG: &str = r##"keyframes show:
  from opacity=0
  to opacity=1

component App:
  state n = 0
  action act:
    n = n + 1
  view:
    column width=400 height=300:
      column timeline-scope="--grade":
        column testId="mark" width=40 height=40 background-color="#ff0000" animation="show 1s linear both" animation-timeline="--grade" animation-range="0px 64px"
        column testId="card" width=240 height=60 gesture="swipe(both, knee=64)" swipeleft=act swiperight=act -exact-drag-timeline="--grade x":
          text `Swipe ${n}`
      button "Go" testId="go" press=act
"##;

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_animation_goes_where_the_drag_it_names_is() {
    let settings = gtk4::Settings::default().unwrap();
    let left = DRAG.replace("0px 64px", "0px -64px");
    // The finger moves it, so it follows with animations off too.
    for (source, side, animations) in [(DRAG, 1., true), (&left, -1., true), (DRAG, 1., false)] {
        settings.set_gtk_enable_animations(animations);
        let mut stage = Stage::open(source, "mark", 1, true);
        let gestured = |n: &&Target| stage.state.widgets[n].rest.is_some();
        let card = *stage.state.widgets.keys().find(gestured).unwrap();
        for (x, opacity) in [
            (0., 0.),
            (32., 0.5),
            (64., 1.),
            (90., 1.),
            (32., 0.5),
            (-9., 0.),
        ] {
            stage.player.drag(card, [x * side, 5.]);
            assert!(
                (stage.widget().opacity() - opacity).abs() < 0.01,
                "{x} {side}"
            );
        }
        assert!(stage.player.idle(), "a drag needs no clock");
        stage.player.drag(card, [32. * side, 0.]);
        // The setting can change while the finger is down.
        settings.set_gtk_enable_animations(!animations);
        assert!((stage.widget().opacity() - 0.5).abs() < 0.01);
        // A new frame ends the drag.
        stage.next();
        assert_eq!(stage.widget().opacity(), 0.);
    }
    settings.set_gtk_enable_animations(true);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_transform_list_follows_a_drag() {
    let source = DRAG
        .replace("from opacity=0", "from transform=\"translateX(0px)\"")
        .replace("to opacity=1", "to transform=\"translateX(40px)\"");
    let stage = Stage::open(&source, "mark", 0, true);
    let gestured = |n: &&Target| stage.state.widgets[n].rest.is_some();
    let card = *stage.state.widgets.keys().find(gestured).unwrap();
    let rest = stage.seen().1[0];
    for (x, moved) in [(32., 20.), (64., 40.), (0., 0.)] {
        stage.player.drag(card, [x, 0.]);
        stage.wait();
        assert_eq!(stage.seen().1[0] - rest, moved, "{x}");
    }
    assert!(stage.player.idle(), "a drag needs no clock");
}

#[test]
fn seeded_name_without_one_drag_in_its_scope_follows_nothing() {
    let scope = " timeline-scope=\"--grade\"";
    let card = "          text `Swipe ${n}`\n";
    let second = "        column width=240 height=60 gesture=\"swipe(left)\" swipeleft=act -exact-drag-timeline=\"--grade x\"\n";
    let bound = |source: &str| {
        let host = boot(source);
        let mark = target(&host, "mark");
        let frames = replies_with::<true>(host, [Action::End], Options::default());
        let c = frames[0].controls.iter().find(|c| c.target == mark);
        c.unwrap().motion.as_ref().unwrap().timeline().unwrap()
    };
    use exact_motion::NamedTimeline::{Inactive, Missing, Source};
    assert!(matches!(bound(DRAG), Source(_)));
    let knee = DRAG.replace("0px 64px", "knee 0% knee -20%");
    assert!(matches!(bound(&knee), exact_motion::NamedTimeline::Knee(_)));
    assert_eq!(bound(&DRAG.replace(scope, "")), Missing);
    assert_eq!(
        bound(&DRAG.replace(card, &format!("{card}{second}"))),
        Inactive
    );
}

#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_mark_appears_under_the_finger_and_goes_with_it() {
    follow_the_pointer(DRAG, "Swipe", false, 0);
    let curve = DRAG.replace("knee=64", "knee=64, commit=110, follow=both");
    follow_the_pointer(&curve, "Curve", false, 120);
    let photo =
        "gesture=\"photo-transform; tap(taps=2); simultaneous(0, 1)\" transformrelease=place";
    let photo = DRAG
        .replace("gesture=\"swipe(both, knee=64)\" swipeleft=act swiperight=act", photo)
        .replace("  view:\n", "  action place(x: number, y: number, s: number, vx: number, vy: number, vs: number):\n    n = n + 1\n  view:\n");
    // A photo stays where the finger leaves it until the app answers.
    follow_the_pointer(&photo, "Photo", true, 0);
}

fn follow_the_pointer(source: &str, name: &str, stays: bool, travel: i32) {
    let stage = Stage::open(source, "mark", 0, true);
    let title = format!("{name}-{}", std::process::id());
    stage.state.window.set_title(Some(&title));
    stage.wait();
    let (&target, native) = stage
        .state
        .widgets
        .iter()
        .find(|(_, n)| n.rest.is_some())
        .unwrap();
    let card = native.widget.clone();
    let bounds = stage
        .state
        .fixed
        .compute_bounds(&stage.state.window)
        .unwrap();
    let (dx, dy) = stage.state.window.surface_transform();
    let y = dy as i32 + bounds.y() as i32 + 80;
    let top = || card.compute_bounds(&stage.state.fixed).unwrap().y();
    let home = top();
    let left = || card.compute_bounds(&stage.state.fixed).unwrap().x();
    let farthest = Cell::new(0_f32);
    let step = || {
        stage.wait();
        farthest.set(farthest.get().max(left()));
    };
    let run = |act: &[&str]| {
        let mut run = std::process::Command::new("xdotool");
        run.args(["search", "--onlyvisible", "--name", &title]);
        let mut child = run.args(act).spawn().unwrap();
        while child.try_wait().unwrap().is_none() {
            step();
        }
        for _ in 0..5 {
            step();
        }
    };
    let to = |x: i32| {
        let x = (dx as i32 + bounds.x() as i32 + 100 + x).to_string();
        run(&["mousemove", "--window", "%1", &x, &y.to_string()]);
        (left(), stage.widget().opacity() as f32)
    };
    let follows = |(x, opacity): (f32, f32)| (opacity - (x / 64.).clamp(0., 1.)).abs() < 0.01;
    let settle = || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while top() != home || left() != 0. {
            assert!(std::time::Instant::now() < deadline);
            step();
        }
    };
    for cancel in [true, false] {
        assert_eq!(to(0), (0., 0.));
        run(&["mousedown", "1"]);
        let [_, half, full, back] = [12, 40, 90, 40].map(|x| {
            let seen = to(x);
            assert!(follows(seen), "{x}: {seen:?}");
            seen
        });
        assert!(half.1 > 0.2 && half.1 < 0.8, "{half:?}");
        assert_eq!((full.1, back), (1., half));
        if travel != 0 {
            let past = if cancel { 40 } else { 90 };
            let x = (dx as i32 + bounds.x() as i32 + 100 + past).to_string();
            run(&["mousemove", "--window", "%1", &x, &(y + travel).to_string()]);
            assert_eq!(top(), home + travel as f32);
            assert_eq!(left(), if cancel { half.0 } else { full.0 });
        }
        let controllers = card.observe_controllers();
        let mut drags = controllers.iter::<glib::Object>().flatten();
        let drag = drags.find_map(|c| c.downcast::<gtk4::GestureDrag>().ok());
        let Some(drag) = drag.filter(|_| cancel) else {
            if travel != 0 {
                // A finger that rests gives the spring no speed of its own.
                let still = std::time::Instant::now();
                while still.elapsed() < std::time::Duration::from_millis(200) {
                    step();
                }
                farthest.set(0.);
            }
            run(&["mouseup", "1"]);
            if travel != 0 {
                settle();
                // No reply comes, and `commit` leaves no row open here.
                assert!(farthest.get() <= full.0, "{} outwards", farthest.get());
            }
            let seen = (left(), stage.widget().opacity() as f32);
            assert!(follows(seen), "released: {seen:?}");
            assert_eq!(seen.0, if stays { half.0 } else { 0. }, "released");
            break;
        };
        drag.reset();
        if travel != 0 && card.settings().is_gtk_enable_animations() {
            assert_ne!(top(), home);
            // Interrupt before the first tick, while the mark is still at half travel.
            assert!(stage.widget().opacity() > 0.);
            let parent = card.parent().and_downcast::<Fixed>().unwrap();
            native.rest.as_ref().unwrap().catch(
                &parent,
                &card,
                target,
                Some(&stage.player.dragged()),
            );
            assert_eq!(stage.widget().opacity(), 0.);
        }
        stage.wait();
        assert_eq!((left(), stage.widget().opacity()), (0., 0.), "cancelled");
        run(&["mouseup", "1"]);
    }
}

/// Where a card of this width begins a contact.
fn origin(width: u32) -> gesture::Origin {
    let source = DRAG.replace("width=240", &format!("width={width}"));
    let host = boot(&source);
    let card = target(&host, "card");
    let frames = replies_with::<true>(host, [Action::End], Options::default());
    let mut controls = frames[0].controls.iter();
    let control = controls.find(|c| c.target == card).unwrap();
    let pose = crate::desktop::photo::Pose::from_control(control).unwrap();
    assert_eq!(pose.width(), f64::from(width));
    gesture::Origin {
        pose,
        deliveries: 0,
    }
}

/// Drag a card at rest right by 90 and down by 120, and release it there.
fn released(spec: &str, animations: bool) -> (gesture::Rest, gesture::Held, bool) {
    use exact_motion::{
        gesture::{PointerPhase::*, PointerSample},
        Change, Engine, Property, Value,
    };
    let rest = gesture::Rest::new(origin(240), api::Gesture::Swipe);
    let mut runtime = gesture::register(1, spec).unwrap();
    let mut engine = Engine::new();
    engine
        .observe(Change {
            node: 1,
            property: Property::Translate,
            value: Value::ZERO,
            velocity: None,
        })
        .unwrap();
    let sample = |phase, x, y, t| PointerSample::new(1, phase, x, y, t);
    runtime
        .step_down(sample(Down, 0., 0., 0.), &[1], &mut engine)
        .unwrap();
    for (x, y, t) in [(20., 0., 0.01), (110., 120., 0.02)] {
        runtime.step(sample(Move, x, y, t), &mut engine).unwrap();
    }
    let mut held = rest.origin().pose.held();
    let at = engine.value(1, Property::Translate).unwrap();
    held.offset = [at.x as f32, at.y as f32];
    held.swipe = Some(100.);
    rest.hold(Some(held));
    runtime
        .step(sample(Up, 110., 120., 0.3), &mut engine)
        .unwrap();
    let returns = rest.release(1, engine, runtime, animations);
    (rest, held, returns)
}

const COMMITS: &str = "swipe(both, knee=64, commit=110, follow=both)";

#[test]
fn a_released_row_returns_on_both_axes_whatever_it_commits() {
    let (rest, start, returns) = released(COMMITS, true);
    assert!(returns);
    let (mut frames, mut last) = (0, start.offset);
    while rest.returning() {
        frames += 1;
        assert!(frames < 600, "never rests");
        let held = rest.frame(f64::from(frames) / 60., true);
        for axis in 0..2 {
            // The spring can pass the place of rest, but never the place of the release.
            assert!(held.offset[axis] <= start.offset[axis], "{:?}", held.offset);
        }
        last = held.offset;
    }
    assert!(frames > 3);
    assert_eq!(last, [0.; 2]);
    assert!(rest.held().is_none());
}

#[test]
fn a_press_a_reply_or_animations_off_end_a_return() {
    // Without animations nothing returns by frames, and neither does a horizontal swipe.
    for (spec, animations) in [(COMMITS, false), ("swipe(both, knee=64)", true)] {
        let (rest, _, returns) = released(spec, animations);
        assert!(!returns && !rest.returning() && rest.held().is_none());
        assert!(rest.interrupt().is_none());
    }
    let midway = || {
        let (rest, ..) = released(COMMITS, true);
        let [x, y] = rest.frame(0.05, true).offset;
        assert!(x > 0. && y > 0. && rest.held().is_some());
        rest
    };
    let ended = |rest: &gesture::Rest| !rest.returning() && rest.held().is_none();

    let rest = midway();
    let home = rest.interrupt().unwrap();
    assert_eq!((home.offset, home.swipe), ([0.; 2], None));
    assert!(ended(&rest) && rest.interrupt().is_none());

    let rest = midway();
    let mut place = rest.origin();
    rest.settle(place);
    assert!(rest.returning(), "a frame that only draws the row again");
    place.deliveries += 1;
    rest.settle(place);
    assert!(ended(&rest));

    let rest = midway();
    assert_eq!(rest.frame(0.06, false).offset, [0.; 2]);
    assert!(ended(&rest));
}

#[test]
fn only_a_swipe_keeps_its_position_when_the_card_narrows() {
    let began = origin(400);
    let narrow = origin(300);
    for (program, swipe) in [
        ("swipe(both, knee=25%)", Some(80.)),
        ("detents(translate, 0, 100, scroll=handoff)", None),
    ] {
        let dataset = format!(r#"{{"exact-gesture":"{program}"}}"#);
        let (kind, _) = api::gesture_spec(&dataset).unwrap();
        let rest = gesture::Rest::new(began, kind);
        rest.settle(narrow);
        assert_eq!(
            rest.keeps(&began),
            swipe.is_some(),
            "before motion: {program}"
        );
        rest.settle(began);
        let mut held = began.pose.held();
        held.swipe = swipe;
        held.offset[0] = 80.;
        rest.hold(Some(held));
        rest.settle(narrow);
        assert_eq!(
            rest.keeps(&began),
            swipe.is_some(),
            "during motion: {program}"
        );
        assert_eq!(rest.held().and_then(|h| h.swipe), swipe);
        rest.settle(gesture::Origin {
            deliveries: 1,
            ..narrow
        });
        assert!(!rest.keeps(&began) && rest.held().is_none());
    }
}
