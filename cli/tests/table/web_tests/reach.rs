//! A step scrolls to its control where a person can, and says why where a person cannot.
use super::{gestures::check, only_the_wrong_lines_fail, wrong_lines_fail, MANIFEST};

#[test]
#[ignore = "launches a browser"]
fn seeded_a_step_scrolls_only_where_a_person_can() {
    let app = r#"component App:
  state seen = ""
  state scrolls = 0
  state draft = ""
  action press(name: string):
    seen = name
  action edit(value: string):
    draft = value
  action moved(left: number, top: number):
    scrolls = scrolls + 1
  view:
    column width=400:
      text seen testId="seen"
      scroll testId="port" height=100 scroll=moved:
        column:
          box height=900
          button "Deep" testId="deep" press=press("deep")
      scroll testId="side" width=200 height=60 overflow-x="auto" overflow-y="hidden":
        row width=900:
          box width=700 height=20
          button "Aside" testId="aside" press=press("aside")
      column testId="shut" height=60 overflow="hidden":
        box height=300 flex-shrink=0
        button "Lost" testId="lost" press=press("lost") flex-shrink=0
      column testId="gone" display="none":
        button "None" testId="none" press=press("none")
      box height=2000
      box position="relative" width=100 height=30:
        button "Under" testId="under" press=press("under") width=100 height=30
        box testId="cover" position="absolute" inset=0
      input value=draft maxlength=12 input=edit aria-label="Far" testId="far"
      button "Last" testId="last" press=press("last")
      box height=200
      box testId="bar" position="fixed" left=0 bottom=0 width=400 height=80
"#;
    let suite = r#"test "a box below the fold":
  size 400x700
  tap "deep"
  expect text "seen" == "deep"
  expect state scrolls == 0 // wrong: got 1
test "a box to the side":
  size 400x700
  tap "aside"
  expect text "seen" == "aside"
test "the page":
  size 400x700
  type "far" "Tea"
  expect state draft == "Tea"
  tap "side" hover
  tap "far" dblclick
  type "far" "Thirteen char" // wrong: takes at most 12 characters
test "from under a bar":
  size 400x700
  tap "last"
  expect text "seen" == "last"
test "a box that a person cannot scroll":
  size 400x700
  tap "lost" // wrong: "shut" hides it, and a person cannot scroll there
test "a scroll step":
  size 400x700
  scroll "lost" // wrong: "shut" hides it, and a person cannot scroll there
test "a hidden control":
  tap "none" // wrong: reveal the control
test "a covered control":
  size 400x700
  tap "under" // wrong: another element covered the control center
test "a point stays where the test left it":
  size 400x700
  tap "last" at 5 5 // wrong: Bring it into view with `scroll`
"#;
    check(
        &[
            ("app.json", MANIFEST.as_bytes()),
            ("app.contract", app.as_bytes()),
        ],
        suite,
    );
}

#[test]
#[ignore = "launches a browser"]
fn seeded_a_picker_offers_what_a_hostless_test_accepts() {
    let app = r#"component App:
  state day = "2026-07-01"
  state hour = "09:00"
  state level = 5
  state log = ""
  action pick(value: string):
    day = value
    log = log + "input;"
  action picked(value: string):
    log = log + "change;"
  action wake(value: string):
    hour = value
  action turn(value: number):
    level = value
  view:
    column:
      input type="date" value=day min="2026-01-01" input=pick change=picked aria-label="Day" testId="day"
      input type="time" value=hour change=wake aria-label="Hour" testId="hour"
      input type="range" value=level min=0 max=10 input=turn aria-label="Level" testId="level"
"#;
    let suite = r#"test "a day, an hour and a level":
  type "day" "2026-06-30"
  type "day" "2026-06-30"
  expect state day == "2026-06-30"
  expect text "day" == "2026-06-30"
  expect state log == "input;change;"
  type "hour" "21:15"
  expect state hour == "21:15"
  type "level" "8"
  expect state level == 8
test "no day":
  type "day" ""
  expect state day == ""
test "a day that does not exist":
  type "day" "2026-02-30" // wrong
test "a day before the first":
  type "day" "2025-12-31" // wrong
"#;
    only_the_wrong_lines_fail(MANIFEST, app, "", suite);
}

#[test]
#[ignore = "launches a browser"]
fn seeded_a_choice_comes_after_the_focus_handler() {
    let app = r#"component App:
  state day = "2026-01-02"
  state hour = "09:00"
  state at = "2026-01-02T09:00"
  state level = 5
  state shape = "line"
  state shapes = ["line"]
  state first = "2026-01-01"
  state closed = false
  state log = ""
  action note:
    log = log + "focus;"
  action pick(value: string):
    day = value
    log = log + value + ";"
  action wake(value: string):
    hour = value
    log = log + value + ";"
  action meet(value: string):
    at = value
    log = log + value + ";"
  action turn(value: number):
    level = value
    log = `${log}${value};`
  action draw(value: string):
    shape = value
    log = log + value + ";"
  action today:
    day = "2026-03-03"
  action later:
    first = "2026-12-01"
  action load:
    shapes = ["box", "ring", "line"]
  action close:
    closed = true
  view:
    column:
      input type="date" value=day change=pick focus=note aria-label="Day" testId="day"
      input type="time" value=hour change=wake focus=note aria-label="Hour" testId="hour"
      input type="datetime-local" value=at change=meet focus=note aria-label="At" testId="at"
      input type="range" value=level min=0 max=10 input=turn focus=note aria-label="Level" testId="level"
      input type="date" value=day change=pick focus=today aria-label="Today" testId="today"
      input type="date" value=day min=first change=pick focus=later aria-label="Later" testId="later"
      select value=shape change=draw focus=load aria-label="Shape" testId="shape":
        for name in shapes key=name:
          option name value=name
      if !closed:
        input type="date" value=day change=pick focus=close aria-label="Gone" testId="gone"
      input type="date" value=day change=pick focus=close disabled=closed aria-label="Off" testId="off"
      input type="date" value=day change=pick focus=close display=(closed ? "none" : "block") aria-label="Hidden" testId="hidden"
      input type="date" value=day change=pick focus=close readonly=closed aria-label="Fixed" testId="fixed"
"#;
    let suite = r#"test "the handler changes another state":
  type "day" "2026-10-10"
  type "hour" "21:15"
  type "at" "2026-10-10T10:10"
  type "level" "8"
  expect state log == "focus;2026-10-10;focus;21:15;focus;2026-10-10T10:10;focus;8;"
test "the handler sets another value":
  type "today" "2026-10-10"
  expect state log == "2026-10-10;"
test "the handler sets the chosen value":
  type "today" "2026-03-03"
  expect state log == ""
  expect state day == "2026-03-03"
test "the handler replaces the value shown before":
  type "today" "2026-01-02"
  expect state log == "2026-01-02;"
test "the handler moves the first day":
  type "later" "2026-10-10" // wrong: takes a value that it offers
test "the handler loads the options":
  type "shape" "ring"
  expect state log == "ring;"
test "the handler removes the field":
  type "gone" "2026-10-10" // wrong: the target did not receive focus
test "the handler disables the field":
  type "off" "2026-10-10" // wrong: the target did not receive focus
test "the handler hides the field":
  type "hidden" "2026-10-10" // wrong: the target did not receive focus
test "the handler makes the field read-only":
  type "fixed" "2026-10-10" // wrong: the field is read-only
"#;
    wrong_lines_fail(&["exact test"], MANIFEST, app, "", suite);
    check(
        &[
            ("app.json", MANIFEST.as_bytes()),
            ("app.contract", app.as_bytes()),
        ],
        suite,
    );
}

/// Each step that waited for the stream to end would take ten seconds and then fail.
#[test]
#[ignore = "launches a browser"]
fn seeded_a_stream_of_a_package_stays_open_between_steps() {
    let app = r#"use { networkChanges, NetworkState } from "@exact/device"
component App:
  state presses = 0
  resource net = networkChanges() as shape NetworkState
  action press:
    presses = presses + 1
  view:
    column:
      text (pending(net) ? "waiting" : "ready") testId="net"
      button "Press" press=press testId="press"
"#;
    let manifest = MANIFEST.replacen('{', r#"{"packages":["@exact/device"],"#, 1);
    let suite = r#"test "the first value, then steps" on web:
  expect text "net" == "ready"
  tap "press"
  tap "press"
  expect state presses == 2
  expect text "net" == "waiting" // wrong
"#;
    check(
        &[
            ("app.json", manifest.as_bytes()),
            ("app.contract", app.as_bytes()),
        ],
        suite,
    );
}

#[test]
#[ignore = "launches a browser"]
fn seeded_a_repeated_id_names_the_page_in_front() {
    let app = r#"routes nav:
  tab home "/":
    detail "/detail/:id"
component App:
  state seen = ""
  action open(id: string):
    nav = push(nav, path("detail", id))
  action press(name: string):
    seen = name
  view:
    main navigationKey=`${top(nav).id}` position="absolute" inset=0:
      for tab in nav.tabs key=tab.name:
        for page in tab.stack key=page.id:
          column navigationKey=`${page.id}` position="absolute" inset=0:
            text page.name testId="title"
            button "Go" press=open("a") testId="go"
            button "Card" press=press(page.name) testId="card"
            if page.name == "home":
              text "Only here" testId="home-only"
"#;
    let clock = r#"component App:
  resource time = exactTime()
  view:
    text `${time.seed}` testId="seed"
"#;
    let suite = r#"test "the page in front":
  tap "card"
  expect state seen == "home"
  tap "go"
  expect text "title" == "detail"
  tap "card"
  expect state seen == "detail"
  expect text "home-only" == "Only here"
  back
  expect text "title" == "home"
  expect text "title" == "detail" // wrong
"#;
    only_the_wrong_lines_fail(MANIFEST, app, "", suite);
    let suite = "test \"the seed\":\n  expect text \"seed\" == \"0\"\n";
    only_the_wrong_lines_fail(MANIFEST, clock, "", suite);
}
