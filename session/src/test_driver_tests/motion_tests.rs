//! `motion("id", then=action)` on the clock of a hostless test (LLP 1172.012 E13).
use super::*;
use crate::api::TestValue;

const TARGETS: [&str; 6] = ["web", "ios", "macos", "android", "linux", "windows"];
const NATIVE: [&str; 5] = ["ios", "macos", "android", "linux", "windows"];

/// Run the tests on each target, or without one for "".
fn passes_on(targets: &[&str], app: &str, tests: &str) {
    let dir = Dir::fresh().unwrap();
    std::fs::write(dir.0.join("app.contract"), app).unwrap();
    std::fs::write(dir.0.join("app.test.contract"), tests).unwrap();
    for target in targets {
        let mut request = request(&dir.0, "app.test.contract");
        if !target.is_empty() {
            let names = exact_op::Arg::Strings(vec![target.to_string()]);
            request.args = [("target", Some(names))].into();
        }
        let out = crate::cli::authored_test(&request);
        // An unknown case has not failed, but it has a finding.
        let passed = out.findings.is_empty() && out.text.contains(", 0 failed");
        assert!(passed, "{target:?}: {}\n{:?}", out.text, out.findings);
    }
}

fn passes(app: &str, tests: &str) {
    passes_on(&[""], app, tests);
    passes_on(&TARGETS, app, tests);
}

/// A panel that mounts with a fade, and whose button is inert until the fade ends.
const PANEL: &str = r#"component App:
  state open = false
  state entering = false
  state order = ""
  action show:
    open = true
    entering = true
    order = `${order}show `
    motion("panel", then=ready)
  action ready:
    entering = false
    order = `${order}ready `
  action close:
    open = false
  action beat:
    order = `${order}beat `
  task beats when open:
    after(220, beat)
  view:
    column:
      if open:
        column id="panel" animation="fade 220ms ease-in-out" inert=entering:
          button "Continue" testId="continue" press=close
      else:
        button "Show" testId="show" press=show
keyframes fade:
  from opacity=0
  to opacity=1
"#;

#[test]
fn a_mounted_element_is_ready_when_its_animation_has_ended() {
    passes(
        PANEL,
        r#"test "in one step":
  tap "show"
  clock +221
  tap "continue"
  expect tree has "show"
test "at the end and not before":
  tap "show"
  clock +219
  expect state entering == true
  clock +1
  expect state entering == false
  expect state order == "show beat ready "
test "again":
  tap "show"
  clock +100
  clock +5000
  tap "continue"
  tap "show"
  clock +219
  expect state entering == true
  clock +1
  expect state entering == false
"#,
    );
}

/// `go` starts what `count` selects on the card, and `ends` counts the answers.
const CARD: &str = r##"component App:
  state moved = false
  state faded = false
  state tall = false
  state spun = false
  state tint = false
  state gone = false
  state ends = 0
  state last = ""
  action done(name: string):
    ends = ends + 1
    last = name
  action both:
    moved = true
    faded = true
    motion("card", then=done("both"))
  action fade:
    faded = !faded
    motion("card", then=done("fade"))
  action paint:
    tint = !tint
    motion("card", then=done("paint"))
  action grow:
    tall = true
    motion("card", then=done("grow"))
  action spin:
    spun = true
    motion("card", then=done("spin"))
  action still:
    motion("card", then=done("still"))
  action nobody:
    faded = !faded
    motion("nobody", then=done("nobody"))
  action skip:
    faded = !faded
    motion(transition="none")
    motion("card", then=done("skip"))
  action leave:
    gone = true
    motion("card", then=done("leave"))
  action remove:
    gone = true
  action back:
    gone = false
  view:
    column:
      if !gone:
        box id="card" width=100 height=(tall ? 80 : 40)
          background-color=(tint ? "#ff0000" : "#0000ff")
          translate=(moved ? "40px 0px" : "0px 0px") opacity=(faded ? 0.5 : 1)
          animation=(spun ? "pulse 1s infinite" : "none")
          transition="opacity 200ms linear, translate 300ms ease 50ms, background-color 120ms, height 90ms"
          -exact-exit-animation="out 150ms"
      button "Both" testId="both" press=both
      button "Fade" testId="fade" press=fade
      button "Paint" testId="paint" press=paint
      button "Grow" testId="grow" press=grow
      button "Spin" testId="spin" press=spin
      button "Still" testId="still" press=still
      button "Nobody" testId="nobody" press=nobody
      button "Skip" testId="skip" press=skip
      button "Leave" testId="leave" press=leave
      button "Remove" testId="remove" press=remove
      button "Back" testId="back" press=back
keyframes pulse:
  from scale=1
  to scale=1.1
keyframes out:
  to opacity=0
"##;

#[test]
fn an_action_awaits_the_longest_motion_that_its_update_starts() {
    passes(
        CARD,
        r#"test "the longest of two, with its delay":
  tap "both"
  clock +349
  expect state ends == 0
  clock +1
  expect state last == "both"
test "a color":
  tap "paint"
  clock +119
  expect state ends == 0
  clock +1
  expect state ends == 1
test "a height":
  tap "grow"
  clock +89
  expect state ends == 0
  clock +1
  expect state ends == 1
test "not a motion from before":
  tap "both"
  clock +300
  tap "paint"
  clock +119
  expect state ends == 1
  expect state last == "both"
  clock +1
  expect state last == "paint"
test "each of two actions":
  tap "paint"
  clock +10
  tap "fade"
  clock +110
  expect state last == "paint"
  clock +90
  expect state last == "fade"
  expect state ends == 2
"#,
    );
}

#[test]
fn an_action_without_a_motion_to_await_runs_at_once() {
    passes(
        CARD,
        r#"test "nothing changes":
  tap "still"
  expect state last == "still"
test "no such element":
  tap "nobody"
  expect state last == "nobody"
test "no transition":
  tap "skip"
  expect state last == "skip"
test "an animation without an end":
  tap "spin"
  expect state last == "spin"
"#,
    );
}

#[test]
fn a_motion_that_a_later_action_takes_over_has_no_answer() {
    passes(
        CARD,
        r#"test "turned around":
  tap "fade"
  clock +150
  tap "fade"
  clock +149
  expect state ends == 0
  clock +1
  expect state ends == 1
  clock +1000
  expect state ends == 1
test "removed":
  tap "fade"
  clock +100
  tap "remove"
  clock +1000
  expect state ends == 0
"#,
    );
}

#[test]
fn an_action_awaits_the_exit_of_the_element_it_removes() {
    passes(
        CARD,
        r#"test "leaves":
  tap "leave"
  clock +149
  expect state ends == 0
  clock +1
  expect state last == "leave"
test "comes back first":
  tap "leave"
  clock +100
  tap "back"
  clock +1000
  expect state ends == 0
"#,
    );
}

#[test]
fn reduced_motion_ends_a_motion_at_once_except_in_a_browser() {
    let at_once = r#"prefer prefers-reduced-motion reduce
test "a transition":
  tap "fade"
  clock settle
  expect state last == "fade"
test "an exit":
  tap "leave"
  clock settle
  expect state last == "leave"
"#;
    passes_on(&NATIVE, CARD, at_once);
    let midway = r#"test "a transition":
  tap "fade"
  clock +50
  prefer prefers-reduced-motion reduce
  clock settle
  expect state last == "fade"
  clock +1000
  expect state ends == 1
test "an exit":
  tap "leave"
  clock +50
  prefer prefers-reduced-motion reduce
  clock settle
  expect state last == "leave"
"#;
    passes_on(&NATIVE, CARD, midway);
    let in_time = r#"prefer prefers-reduced-motion reduce
test "a transition":
  tap "fade"
  clock +199
  expect state ends == 0
  clock +1
  expect state last == "fade"
"#;
    passes_on(&["", "web"], CARD, in_time);
}

/// Styles that the player times in ways of their own.
const STYLES: &str = r#"component App:
  state on = false
  state wide = false
  state sprung = false
  state turned = false
  state hidden = false
  state ends = 0
  action done:
    ends = ends + 1
  action widen:
    wide = true
    motion("next", then=done)
  action spring:
    sprung = true
    motion("card", then=done)
  action turn:
    turned = true
    motion("card", then=done)
  action hide:
    hidden = !hidden
    motion("card", then=done)
  view:
    column:
      row:
        box width=(wide ? 100 : 40) height=20
        box id="next" width=20 height=20 -exact-layout-transition="180ms linear"
      box id="card" width=100 height=40 visibility=(hidden ? "hidden" : "visible")
        translate=(sprung ? "40px 0px" : "0px 0px")
        transform=(turned ? "translateX(20px)" : "translateX(0px)")
        transition="translate -exact-spring(200, 20, 1), transform 140ms, visibility 70ms"
      button "Widen" testId="widen" press=widen
      button "Spring" testId="spring" press=spring
      button "Turn" testId="turn" press=turn
      button "Hide" testId="hide" press=hide
"#;

#[test]
fn an_action_awaits_layout_springs_transform_lists_and_visibility() {
    passes(
        STYLES,
        r#"test "a new place":
  tap "widen"
  clock +179
  expect state ends == 0
  clock +1
  expect state ends == 1
test "a spring at rest":
  tap "spring"
  clock +300
  expect state ends == 0
  clock +2000
  expect state ends == 1
test "a transform list":
  tap "turn"
  clock +139
  expect state ends == 0
  clock +1
  expect state ends == 1
test "visibility, both ways":
  tap "hide"
  clock +69
  expect state ends == 0
  clock +1
  expect state ends == 1
  tap "hide"
  clock +69
  expect state ends == 1
  clock +1
  expect state ends == 2
test "a new place after the screen has turned":
  prefer safe-area "20 0 0 0"
  rotate landscapeLeft
  tap "widen"
  clock +179
  expect state ends == 0
  clock +1
  expect state ends == 1
"#,
    );
}

/// Each action awaits the motion that the other one starts.
const PULSE: &str = r#"component App:
  state big = false
  state beats = 0
  action grow:
    big = true
    beats = beats + 1
    motion("dot", then=shrink)
  action shrink:
    big = false
    beats = beats + 1
    motion("dot", then=grow)
  view:
    column:
      box id="dot" width=40 height=40 scale=(big ? 1.2 : 1) transition="scale 100ms linear"
      button "Start" testId="start" press=grow
"#;

#[test]
fn a_long_step_runs_each_motion_that_an_answer_starts() {
    passes(
        PULSE,
        r#"test "in one step":
  tap "start"
  clock +1050
  expect state beats == 11
test "after a reload":
  tap "start"
  clock +50
  reload
  clock +1000
  expect state beats == 0
  tap "start"
  clock +100
  expect state beats == 2
"#,
    );
}

#[test]
fn answers_without_a_motion_leave_the_clock_moving() {
    passes_on(
        &NATIVE,
        PULSE,
        r#"prefer prefers-reduced-motion reduce
test "each other":
  tap "start"
  clock settle
  expect state beats == 17
  clock +100
  expect state beats == 113
"#,
    );
}

/// A timer starts a fade, and a later one reads whether its answer has arrived.
const TIMED: &str = r#"component App:
  state faded = false
  state ready = false
  state seen = "unread"
  action fade:
    faded = true
    motion("card", then=done)
  action done:
    ready = true
  action read:
    seen = ready ? "ready" : "early"
  task start mount:
    after(100, fade)
  task check mount:
    after(400, read)
  view:
    box id="card" width=40 height=40 opacity=(faded ? 0.5 : 1) transition="opacity 200ms linear"
"#;

#[test]
fn a_motion_that_a_timer_starts_ends_before_a_later_timer() {
    passes(
        TIMED,
        r#"test "in one step":
  clock +500
  expect state seen == "ready"
"#,
    );
}

/// Updates that skip a layout transition, move a path, and time a running animation again.
const CHANGES: &str = r#"component App:
  state wide = false
  state far = false
  state round = false
  state playing = ""
  state ends = 0
  action done:
    ends = ends + 1
  action widen:
    wide = !wide
    motion("next", then=done)
  action jump:
    wide = !wide
    motion(transition="none")
    motion("next", then=done)
  action draw:
    far = !far
    motion("line", then=done)
  action swell:
    round = true
    motion("dot", then=done)
  action play:
    playing = "show 1s"
    motion("card", then=done)
  action hurry:
    playing = "show 200ms"
  action slow:
    playing = "show 2s"
  action stop:
    playing = ""
  action pulse:
    playing = "show 1s"
  action again:
    playing = "show 200ms, show 1s"
    motion("card", then=done)
  view:
    column:
      row:
        box width=(wide ? 100 : 40) height=20
        box id="next" width=20 height=20 -exact-layout-transition="180ms linear"
      svg width=10 height=10:
        circle id="dot" r=(round ? 4 : 2) transition="r 150ms linear"
        path id="line" d=(far ? "M0 0 L9 9" : "M0 0 L5 5") stroke="black" transition="d 400ms linear"
      box id="card" width=40 height=40 animation=(playing == "" ? "none" : playing)
      button "Widen" testId="widen" press=widen
      button "Jump" testId="jump" press=jump
      button "Draw" testId="draw" press=draw
      button "Swell" testId="swell" press=swell
      button "Play" testId="play" press=play
      button "Hurry" testId="hurry" press=hurry
      button "Slow" testId="slow" press=slow
      button "Stop" testId="stop" press=stop
      button "Pulse" testId="pulse" press=pulse
      button "Again" testId="again" press=again
keyframes show:
  from opacity=0
  to opacity=1
"#;

#[test]
fn an_update_that_skips_transitions_moves_a_box_at_once() {
    passes(
        CHANGES,
        r#"test "a new place":
  tap "jump"
  clock settle
  expect state ends == 1
test "the next update plays":
  tap "jump"
  clock settle
  tap "widen"
  clock +179
  expect state ends == 1
  clock +1
  expect state ends == 2
"#,
    );
}

#[test]
fn an_action_awaits_the_shapes_of_a_drawing() {
    passes(
        CHANGES,
        r#"test "a radius":
  tap "swell"
  clock +149
  expect state ends == 0
  clock +1
  expect state ends == 1
test "a new path":
  tap "draw"
  clock +399
  expect state ends == 0
  clock +1
  expect state ends == 1
test "turned around":
  tap "draw"
  clock +200
  tap "draw"
  clock +199
  expect state ends == 0
  clock +1
  expect state ends == 1
  clock +1000
  expect state ends == 1
"#,
    );
}

#[test]
fn new_timing_moves_the_end_of_an_awaited_animation() {
    passes(
        CHANGES,
        r#"test "to an instant that has passed":
  tap "play"
  clock +300
  tap "hurry"
  clock settle
  expect state ends == 1
  clock +2000
  expect state ends == 1
test "to a later one":
  tap "play"
  clock +300
  tap "slow"
  clock +1699
  expect state ends == 0
  clock +1
  expect state ends == 1
test "but not once it has left":
  tap "play"
  clock +300
  tap "stop"
  clock +2000
  expect state ends == 0
"#,
    );
}

#[test]
fn a_second_animation_of_one_name_has_its_own_end() {
    passes(
        CHANGES,
        r#"test "beside the first":
  tap "pulse"
  clock +300
  tap "again"
  clock +199
  expect state ends == 0
  clock +1
  expect state ends == 1
"#,
    );
}

/// Paint that the player times by the places of its values, on a shape and on a box.
const PAINT: &str = r##"component App:
  state tone = 0
  state soft = false
  state ends = 0
  action done:
    ends = ends + 1
  action paint(to: number):
    tone = to
    motion("dot", then=done)
  action still:
    motion("dot", then=done)
  action blur:
    soft = !soft
    motion("dot", then=done)
  action blurBox:
    soft = !soft
    motion("box", then=done)
  view:
    column:
      svg width=10 height=10:
        circle id="dot" r=4 fill=(tone == 0 ? "#ff0000" : tone == 1 ? "#00ff00" : "#0000ff")
          filter=(soft ? "blur(2px)" : "none") transition="fill 250ms linear, filter 100ms"
      box id="box" width=40 height=40 filter=(soft ? "blur(2px)" : "none")
        transition="filter 100ms, box-shadow 300ms"
      button "Red" testId="red" press=paint(0)
      button "Green" testId="green" press=paint(1)
      button "Blue" testId="blue" press=paint(2)
      button "Still" testId="still" press=still
      button "Blur" testId="blur" press=blur
      button "Blur box" testId="blur-box" press=blurBox
"##;

#[test]
fn an_action_awaits_a_fill_and_a_filter_apart() {
    passes_on(
        &["", "web"],
        PAINT,
        r#"test "neither changes":
  tap "still"
  expect state ends == 1
test "the fill":
  tap "green"
  clock +249
  expect state ends == 0
  clock +1
  expect state ends == 1
test "the filter":
  tap "blur"
  clock +99
  expect state ends == 0
  clock +1
  expect state ends == 1
test "the filter of a box":
  tap "blur-box"
  clock +99
  expect state ends == 0
  clock +1
  expect state ends == 1
test "a color seen before, halfway between two others":
  tap "green"
  clock +250
  tap "blue"
  clock +250
  tap "red"
  clock +125
  tap "green"
  clock settle
  expect state ends == 2
  clock +250
  expect state ends == 3
"#,
    );
}

/// Exits that take no time, and one that state can make endless.
const EXITS: &str = r#"component App:
  state second = false
  state beats = 0
  state kind = "1"
  state gone = false
  state ends = 0
  action swap:
    let was = second
    second = !was
    beats = beats + 1
    motion(was ? "b" : "a", then=swap)
  action endless(how: string):
    kind = how
  action leave:
    gone = true
    motion("card", then=done)
  action done:
    ends = ends + 1
  view:
    column:
      if second:
        box id="b" width=10 height=10 -exact-exit-animation="out 0ms"
      else:
        box id="a" width=10 height=10 -exact-exit-animation="out 0ms"
      if !gone:
        box id="card" width=10 height=10 -exact-exit-animation=`out 1s ${kind}`
      button "Swap" testId="swap" press=swap
      button "Infinite" testId="infinite" press=endless("infinite")
      button "Paused" testId="paused" press=endless("paused")
      button "Leave" testId="leave" press=leave
keyframes out:
  to opacity=0
"#;

#[test]
fn an_exit_without_a_length_or_an_end_leaves_the_clock_moving() {
    passes(
        EXITS,
        r#"test "no length":
  tap "swap"
  clock settle
  expect state beats == 17
  clock +100
  expect state beats == 113
test "an end":
  tap "leave"
  clock +999
  expect state ends == 0
  clock +1
  expect state ends == 1
test "infinite":
  tap "infinite"
  tap "leave"
  expect state ends == 1
test "paused":
  tap "paused"
  tap "leave"
  expect state ends == 1
"#,
    );
}

fn entering(client: &Client) -> bool {
    match call(client, Op::TestValue("entering".into())).unwrap() {
        Answer::TestValue(Ok(TestValue::Bool(value))) => value,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_reopened_session_still_awaits_the_motion() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(dir.0.join("app.contract"), PANEL).unwrap();
    let steps = "test \"halfway\":\n  tap \"show\"\n  clock +100\n";
    let test = parse(&dir.0, steps, CompileMode::Authored);
    let test = test.unwrap().remove(0);
    let finish = |client: &Client| {
        advance(client, TestClock::Advance(119.))?;
        assert!(entering(client));
        advance(client, TestClock::Advance(1.))?;
        assert!(!entering(client));
        Ok(())
    };
    let carrier = crate::built_carrier();
    run(
        &dir.0,
        carrier,
        &test,
        CompileMode::Authored,
        |client, _| {
            let halfway = client.checkpoint();
            finish(client)?;
            let reopened = call(client, Op::Reopen(halfway))?;
            assert!(matches!(reopened, Answer::Url(_)));
            finish(client)
        },
    )
    .unwrap();
}
