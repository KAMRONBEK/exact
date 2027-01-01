//! An element that comes back while its exit plays (LLP 1063 D4).
use super::*;

const PAGE: &str = r##"keyframes leave:
  to opacity=0 translate="100px 50%" scale=0.5 rotate="90deg"

component App:
  state step = 0
  action next:
    step = step + 1
  view:
    column width=400 height=300:
      button "Next" testId="go" press=next width=80 height=40
      if step % 2 == 0:
        button(testId="card", press=next, appearance="none", padding=0, width=100, height=40, background-color="#ff0000", STYLE -exact-exit-animation="leave 1s linear both"):
          text "Card"
"##;

impl Stage {
    /// Follow the only box of this height in the page.
    fn follow(&mut self) -> Widget {
        self.wait();
        let boxes = std::iter::successors(self.state.fixed.first_child(), |w| w.next_sibling());
        let mut boxes = boxes
            .filter(|w| (w.width(), w.height()) == (100, 40))
            .collect::<Vec<_>>();
        assert_eq!(boxes.len(), 1, "one card, not {}", boxes.len());
        self.widget = boxes.pop();
        self.widget()
    }

    /// Show the next frame of the app, and expect the card to look as before.
    #[track_caller]
    fn turn(&mut self) {
        let shown = self.seen();
        self.next();
        self.follow();
        self.alike(shown);
    }

    #[track_caller]
    fn alike(&self, (opacity, center, edge, fill): (f64, [f32; 2], f32, u32)) {
        self.expect((opacity, center, edge, fill));
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_element_that_returns_goes_on_from_what_its_exit_shows() {
    let source = PAGE.replace("STYLE", "").replace(
        "  to opacity=0",
        "  to background-color=\"#0000ff\" opacity=0",
    );
    let mut stage = Stage::open(&source, "card", 4, true);
    let (gone, rest) = (stage.widget(), stage.seen());
    stage.next();
    stage.at(10.);
    stage.at(10.2);
    let fifth = stage.seen();
    stage.at(10.4);
    stage.expect((0.6, [90., 68.], 80., 0x990066ff));
    let turned = |w: &Widget| {
        let corner = w.compute_point(w.parent().as_ref()?, &Point::new(100., 0.))?;
        let origin = w.compute_point(w.parent().as_ref()?, &Point::new(0., 0.))?;
        Some(
            (corner.y() - origin.y())
                .atan2(corner.x() - origin.x())
                .to_degrees(),
        )
    };
    assert!((turned(&gone).unwrap() - 36.).abs() < 0.5);
    stage.turn();
    let back = stage.widget();
    assert!(gone.root().is_none() && back != gone);
    assert!((turned(&back).unwrap() - 36.).abs() < 0.5);
    assert!(!hidden_from_assistive_technology(&back));
    assert!(stage.hits(90., 68.) && back.grab_focus());
    // The way back starts with the next frame and takes as long as the exit has played.
    stage.at(11.);
    stage.at(11.2);
    stage.alike(fifth);
    // It leaves again, and returns before a frame shows that.
    stage.next();
    stage.turn();
    stage.at(12.);
    stage.at(12.2);
    stage.alike(rest);
    assert_eq!(stage.player.step(13.), None);
}

/// The box before the card has a session start time, so placing it moves the clock past the end.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_element_that_returns_after_its_exit_enters_afresh() {
    let clock = r#"      box width=9 height=9 animation=(step == 2 ? "beat 3s" : "beat 2s") -exact-animation-start-time=0
      if step"#;
    let source = PAGE
        .replace("STYLE", "")
        .replace(
            "component App",
            "keyframes beat:\n  to opacity=0.5\n\ncomponent App",
        )
        .replace("      if step", clock);
    let mut stage = Stage::open(&source, "card", 2, true);
    let rest = stage.seen();
    stage.next();
    for seconds in [60., 60.9] {
        stage.at(stage.player.hold_clock(seconds));
    }
    stage.player.hold_clock(61.1);
    stage.next();
    stage.follow();
    stage.alike(rest);
    stage.at(stage.player.hold_clock(61.2));
    stage.alike(rest);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_quick_double_toggle_never_shows_two() {
    let mut stage = Stage::open(&PAGE.replace("STYLE", ""), "card", 2, true);
    let rest = stage.seen();
    stage.at(10.);
    // The window can also leave out the frame between two presses.
    for skipped in [false, true] {
        if skipped {
            stage = Stage::open(&PAGE.replace("STYLE", ""), "card", 2, true);
            stage.frames.next();
        } else {
            stage.next();
        }
        stage.next();
        stage.follow();
        for now in [10., 10.1, 10.2] {
            stage.at(now);
            stage.alike(rest);
        }
        assert_eq!(stage.player.step(11.), None);
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_quick_double_toggle_goes_on_with_the_entrance() {
    let source = PAGE
        .replace("  to opacity=0 ", "  from opacity=0.8\n  to opacity=0 ")
        .replace(
            "component App",
            "keyframes appear:\n  from opacity=0\n\ncomponent App",
        )
        .replace("leave 1s linear", "leave 1s linear -200ms")
        .replace("STYLE", r#"animation="appear 1s linear both","#);
    let mut stage = Stage::open(&source, "card", 2, true);
    stage.at(10.);
    stage.at(10.5);
    // The window leaves out the frame between two presses.
    stage.frames.next();
    stage.turn();
    for (now, opacity) in [(10.75, 0.75), (11., 1.)] {
        stage.at(now);
        assert!((stage.seen().0 - opacity).abs() < 0.01);
    }
    assert_eq!(stage.player.step(12.), None);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_transform_list_returns_to_an_element_with_another_exit() {
    let source = PAGE
        .replace(
            r#"translate="100px 50%" scale=0.5 rotate="90deg""#,
            r#"transform="translateX(100px) skewX(20deg)""#,
        )
        .replace(
            "component App",
            "keyframes fade:\n  to opacity=0\n\ncomponent App",
        )
        .replace("STYLE", "")
        .replace(
            r#""leave 1s linear both""#,
            r#"(step < 2 ? "leave 1s linear both" : "fade 1s linear both")"#,
        );
    let mut stage = Stage::open(&source, "card", 2, true);
    stage.next();
    stage.at(10.);
    stage.at(10.4);
    stage.expect((0.6, [90., 60.], 100., 0xff0000ff));
    stage.turn();
    stage.at(11.);
    stage.at(11.2);
    stage.expect((0.8, [70., 60.], 100., 0xff0000ff));
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_entrance_starts_at_the_look_of_the_exit() {
    let source = PAGE
        .replace(
            "component App",
            "keyframes appear:\n  from opacity=0\n\ncomponent App",
        )
        .replace("STYLE", r#"animation="appear 500ms linear both","#);
    let mut stage = Stage::open(&source, "card", 2, true);
    stage.at(5.);
    stage.at(6.);
    stage.next();
    stage.at(10.);
    stage.at(10.4);
    stage.turn();
    stage.at(11.);
    for (now, opacity) in [(11.25, 0.8), (11.5, 1.)] {
        stage.at(now);
        assert!((stage.seen().0 - opacity).abs() < 0.01);
    }
    assert_eq!(stage.player.step(12.), None);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_returning_row_finds_its_own_exit() {
    // The second row can take the number of the first.
    let source = r##"keyframes leave:
  to opacity=0

component App:
  state step = 0
  action next:
    step = step + 1
  view:
    column width=400 height=300:
      button "Next" testId="go" press=next width=80 height=40
      LIST
        for name in (step == 0 ? ["a", "c"] : step == 1 ? ["b", "c"] : ["b", "c", "a"]) key=name:
          box testId=name width=(name == "a" ? 100 : name == "b" ? 110 : 120) height=30 background-color="#ff0000" -exact-exit-animation="leave 1s linear both"
"##;
    for list in ["column width=300:", "list width=300 height=200:"] {
        let mut stage = Stage::open(&source.replace("LIST", list), "a", 2, true);
        let looks = |stage: &Stage| {
            let mut seen = [const { Vec::new() }; 3];
            let mut rest: Vec<_> = stage.state.fixed.first_child().into_iter().collect();
            while let Some(w) = rest.pop() {
                rest.extend(w.next_sibling().into_iter().chain(w.first_child()));
                if w.height() == 30 {
                    if let Some(at) = [100, 110, 120].iter().position(|n| *n == w.width()) {
                        let around = std::iter::successors(Some(w), |w| w.parent());
                        let opacity: f64 = around.map(|w| w.opacity()).product();
                        seen[at].push((opacity * 100.).round());
                    }
                }
            }
            seen
        };
        stage.next();
        stage.at(10.);
        stage.at(10.4);
        assert_eq!(looks(&stage), [[60.], [100.], [100.]], "{list}");
        stage.next();
        stage.wait();
        assert_eq!(looks(&stage), [[60.], [100.], [100.]], "{list}");
        stage.at(11.);
        stage.at(11.2);
        assert_eq!(looks(&stage), [[80.], [100.], [100.]], "{list}");
        assert_eq!(stage.player.step(12.), None);
        assert_eq!(looks(&stage), [[100.]; 3], "{list}");
    }
}
