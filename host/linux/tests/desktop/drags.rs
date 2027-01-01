//! Animations that follow a drag instead of the clock.

use super::*;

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
    follow_the_pointer(DRAG, "Swipe", false);
    let photo =
        "gesture=\"photo-transform; tap(taps=2); simultaneous(0, 1)\" transformrelease=place";
    let photo = DRAG
        .replace("gesture=\"swipe(both, knee=64)\" swipeleft=act swiperight=act", photo)
        .replace("  view:\n", "  action place(x: number, y: number, s: number, vx: number, vy: number, vs: number):\n    n = n + 1\n  view:\n");
    // A photo stays where the finger leaves it until the app answers.
    follow_the_pointer(&photo, "Photo", true);
}

fn follow_the_pointer(source: &str, name: &str, stays: bool) {
    let stage = Stage::open(source, "mark", 0, true);
    let title = format!("{name}-{}", std::process::id());
    stage.state.window.set_title(Some(&title));
    stage.wait();
    let gestured = |n: &&Native| n.rest.is_some();
    let card = stage.state.widgets.values().find(gestured).unwrap();
    let card = card.widget.clone();
    let bounds = stage
        .state
        .fixed
        .compute_bounds(&stage.state.window)
        .unwrap();
    let (dx, dy) = stage.state.window.surface_transform();
    let y = (dy as i32 + bounds.y() as i32 + 80).to_string();
    let left = || card.compute_bounds(&stage.state.fixed).unwrap().x();
    let run = |act: &[&str]| {
        let mut run = std::process::Command::new("xdotool");
        run.args(["search", "--onlyvisible", "--name", &title]);
        let mut child = run.args(act).spawn().unwrap();
        while child.try_wait().unwrap().is_none() {
            stage.wait();
        }
        for _ in 0..5 {
            stage.wait();
        }
    };
    let to = |x: i32| {
        let x = (dx as i32 + bounds.x() as i32 + 100 + x).to_string();
        run(&["mousemove", "--window", "%1", &x, &y]);
        (left(), stage.widget().opacity() as f32)
    };
    let follows = |(x, opacity): (f32, f32)| (opacity - (x / 64.).clamp(0., 1.)).abs() < 0.01;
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
        let controllers = card.observe_controllers();
        let mut drags = controllers.iter::<glib::Object>().flatten();
        let drag = drags.find_map(|c| c.downcast::<gtk4::GestureDrag>().ok());
        let Some(drag) = drag.filter(|_| cancel) else {
            run(&["mouseup", "1"]);
            let seen = (left(), stage.widget().opacity() as f32);
            assert!(follows(seen), "released: {seen:?}");
            assert_eq!(seen.0, if stays { half.0 } else { 0. }, "released");
            break;
        };
        drag.reset();
        stage.wait();
        assert_eq!((left(), stage.widget().opacity()), (0., 0.), "cancelled");
        run(&["mouseup", "1"]);
    }
}

#[test]
fn only_a_swipe_keeps_its_position_when_the_card_narrows() {
    use crate::desktop::{
        gesture::{Origin, Rest},
        photo::Pose,
    };
    let origin = |width| {
        let source = DRAG.replace("width=240", &format!("width={width}"));
        let host = boot(&source);
        let card = target(&host, "card");
        let frames = replies_with::<true>(host, [Action::End], Options::default());
        let control = frames[0]
            .controls
            .iter()
            .find(|c| c.target == card)
            .unwrap();
        let pose = Pose::from_control(control).unwrap();
        assert_eq!(pose.width(), f64::from(width));
        Origin {
            pose,
            deliveries: 0,
        }
    };
    let began = origin(400);
    let narrow = origin(300);
    for (program, swipe) in [
        ("swipe(both, knee=25%)", Some(80.)),
        ("detents(translate, 0, 100, scroll=handoff)", None),
    ] {
        let dataset = format!(r#"{{"exact-gesture":"{program}"}}"#);
        let (kind, _) = api::gesture_spec(&dataset).unwrap();
        let rest = Rest::new(began, kind);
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
        rest.settle(Origin {
            deliveries: 1,
            ..narrow
        });
        assert!(!rest.keeps(&began) && rest.held().is_none());
    }
}
