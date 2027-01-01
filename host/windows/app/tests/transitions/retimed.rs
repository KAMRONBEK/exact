//! New timing for an animation that an action awaits (LLP 1172.012 E13).
use super::*;

/// A card whose `animation` each button sets, and how often the awaiting action has run.
fn page(rows: &[(&str, &str, bool)]) -> String {
    let actions = rows.iter().map(|(name, animation, awaits)| {
        let then = if *awaits {
            "\n    motion(\"card\", then=done)"
        } else {
            ""
        };
        format!("  action {name}:\n    playing = \"{animation}\"{then}\n")
    });
    let buttons = rows.iter().enumerate().map(|(at, (name, ..))| {
        format!(
            "      button press={name} testId=\"{name}\" position=\"absolute\" top=300 left={} width=40 height=20:\n        text \"x\"\n",
            at * 50
        )
    });
    format!(
        r##"keyframes show:
  from opacity=0
  to opacity=1
component App:
  state playing = "none"
  state ended = 0
  action done:
    ended = ended + 1
{}  view:
    column width=400 height=400 background-color="white":
      column id="card" width=40 height=40 background-color="#ff0000" animation=playing
{}      text `${{ended}}` testId="ended" position="absolute" top=360
"##,
        actions.collect::<String>(),
        buttons.collect::<String>()
    )
}

/// Press each button at its time, and read at each of these times how often the action has run.
#[track_caller]
fn runs(rows: &[(&str, &str, bool)], presses: &[(f64, &str)], expected: &[(f64, &str)]) {
    let mut window = Window::open(&page(rows));
    let mut at = 0.;
    let mut steps: Vec<_> = presses.iter().map(|(ms, name)| (*ms, Ok(*name))).collect();
    steps.extend(expected.iter().map(|(ms, ended)| (*ms, Err(*ended))));
    steps.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (ms, step) in steps {
        if ms > at {
            window.wait(ms - at);
            at = ms;
        }
        match step {
            Ok(name) => window.click(name),
            Err(ended) => assert_eq!(window.text("ended"), ended, "{presses:?} at {ms} ms"),
        }
    }
}

#[test]
fn new_timing_moves_the_end_of_an_awaited_animation() {
    let rows = [
        ("play", "show 1s linear", true),
        ("hurry", "show 200ms linear", false),
        ("slow", "show 2s linear", false),
        ("stop", "none", false),
    ];
    // Its new end has passed.
    let hurry = [(0., "play"), (300., "hurry")];
    runs(&rows, &hurry, &[(290., "0"), (310., "1"), (2000., "1")]);
    let slow = [(0., "play"), (300., "slow")];
    runs(&rows, &slow, &[(1990., "0"), (2010., "1"), (3000., "1")]);
    let stop = [(0., "play"), (300., "stop")];
    runs(&rows, &stop, &[(310., "0"), (3000., "0")]);
}

#[test]
fn each_animation_of_one_name_has_its_own_end() {
    let rows = [
        ("pulse", "show 1s linear", false),
        ("again", "show 200ms linear, show 1s linear", true),
        ("both", "show 1s linear, show 200ms linear", true),
        ("first", "show 1s linear", true),
        ("more", "show 2s linear, show 1s linear", false),
        ("less", "show 200ms linear", false),
    ];
    // The last entry goes on, and the first one is new.
    let again = [(0., "pulse"), (300., "again")];
    runs(&rows, &again, &[(490., "0"), (510., "1"), (2000., "1")]);
    runs(&rows, &[(0., "both")], &[(990., "0"), (1010., "1")]);
    // Another entry of the name does not hold the action back.
    let more = [(0., "first"), (300., "more")];
    runs(&rows, &more, &[(990., "0"), (1010., "1"), (3000., "1")]);
    // The entry that is left takes over the last one, and the first is gone.
    let less = [(0., "both"), (100., "less")];
    runs(&rows, &less, &[(300., "0"), (3000., "0")]);
}

/// A card that `show` mounts and awaits, and that two buttons remove, one of them to await its
/// exit.
const ENTERS: &str = r##"keyframes fade:
  from opacity=0
  to opacity=1
component App:
  state open = false
  state ended = 0
  action done:
    ended = ended + 1
  action show:
    open = true
    motion("card", then=done)
  action remove:
    open = false
  action leave:
    open = false
    motion("card", then=done)
  view:
    column width=400 height=400 background-color="white":
      if open:
        column id="card" width=40 height=40 background-color="#ff0000" animation="fade 1s linear" STYLE
      button press=show testId="show" position="absolute" top=300 left=0 width=40 height=20:
        text "x"
      button press=remove testId="remove" position="absolute" top=300 left=50 width=40 height=20:
        text "x"
      button press=leave testId="leave" position="absolute" top=300 left=100 width=40 height=20:
        text "x"
      text `${ended}` testId="ended" position="absolute" top=360
"##;

#[test]
fn an_element_that_leaves_first_cancels_what_awaits_its_entrance() {
    // The exit has the name of the entrance, and its own end.
    for style in ["", r#"-exact-exit-animation="fade 400ms linear""#] {
        let source = ENTERS.replace("STYLE", style);
        let mut window = Window::open(&source);
        window.click("show");
        window.wait(300.);
        window.click("remove");
        for ms in [390., 20., 1000.] {
            window.wait(ms);
            assert_eq!(window.text("ended"), "0", "{style}");
        }
        window.click("show");
        window.wait(300.);
        window.click("leave");
        window.wait(390.);
        let (before, after) = if style.is_empty() {
            ("1", "1")
        } else {
            ("0", "1")
        };
        assert_eq!(window.text("ended"), before, "{style}");
        window.wait(20.);
        assert_eq!(window.text("ended"), after, "{style}");
        window.wait(2000.);
        assert_eq!(window.text("ended"), after, "{style}");
        // The entrance ends between the press and the release that removes the element.
        window.click("show");
        window.wait(990.);
        let (x, y) = support::middle(&window.display, "remove");
        send(&mut window.display, MouseDown(x, y, NONE));
        window.now.set(window.now.get() + 20.);
        send(&mut window.display, MouseUp(x, y, NONE));
        window.wait(FRAME);
        assert_eq!(window.text("ended"), "2", "{style}");
    }
}
