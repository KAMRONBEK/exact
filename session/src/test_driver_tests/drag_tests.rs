//! Drags of an element with `pan` and of a list row by its grip, without a host.
use super::*;

const PAN: &str = r#"component App:
  state x = 0
  state y = 0
  state rest = ""
  action move(dx: number, dy: number):
    x = x + dx
    y = y + dy
  action lift(vx: number, vy: number):
    rest = `${x} ${y} at ${vx} ${vy}`
  view:
    column:
      text `${x} ${y}` testId="at"
      text rest testId="rest"
      box width=40 height=40 pan=move panrelease=lift touch-action="none" testId="corner"
      scroll height=100 width=100:
        box width=40 height=40 pan=move testId="in-scroll"
        box width=40 height=40 pan=move touch-action="none" testId="held"
        box width=40 height=400 flex-shrink=0
"#;

#[test]
fn a_drag_pans_an_element_and_lifts_at_rest() {
    let suite = r#"test "pans":
  tap "corner" drag 12 -3
  expect text "at" == "12 -3"
  expect text "rest" == "12 -3 at 0 0"
  tap "held" drag 0 19
  expect text "at" == "12 16"
"#;
    let outcome = run_fixture(PAN, suite);
    assert_eq!(outcome.text, "1 tests, 0 failed", "{:?}", outcome.findings);
}

fn needs_host(source: &str, step: &str) {
    let outcome = run_fixture(source, &format!("test \"host\":\n  {step}\n"));
    let unknown = &outcome.result["tests"][0]["unknown"];
    let said = unknown.as_str().unwrap_or_default();
    assert!(
        said.contains("needs a host"),
        "{step}\n{source}\n{:#}\n{:?}",
        outcome.result["tests"][0],
        outcome.findings
    );
}

/// What only a gesture recognizer can tell stays unknown.
#[test]
fn a_pan_that_a_host_must_judge_needs_one() {
    for step in [
        "tap \"in-scroll\" drag 0 19",
        "tap \"corner\" drag 0 0",
        "tap \"corner\" drag 3 0",
        "tap \"corner\" drag 6 8",
        "tap \"corner\" drag 12 0 from 1 1",
        "tap \"corner\" drag 12 0 hold 200",
    ] {
        needs_host(PAN, step);
    }
}

const CLOSED: &str = " touch-action=\"none\"";

/// The app of [`PAN`] with a box that pans, with these attributes and these lines after it.
fn panel(attributes: &str, lines: &str) -> String {
    let (top, _) = PAN.split_once("      box").unwrap();
    format!("{top}      box width=80 height=80 position=\"relative\" pan=move testId=\"panel\"{attributes}{lines}\n")
}

#[test]
fn a_pan_leaves_the_directions_of_touch_action_to_the_page() {
    let suite = |by| {
        format!("test \"pans\":\n  tap \"panel\" drag {by}\n  expect text \"at\" == \"{by}\"\n")
    };
    for (touch, pans, scrolls) in [
        ("pan-y", "19 0", "0 19"),
        ("pan-x", "0 19", "19 0"),
        ("pan-left pan-y", "-19 0", "19 0"),
        ("pan-x", "0 19", "19 19"),
    ] {
        let source = panel(&format!(" touch-action=\"{touch}\""), "");
        let outcome = run_fixture(&source, &suite(pans));
        assert_eq!(outcome.text, "1 tests, 0 failed", "{touch} {pans}");
        needs_host(&source, &format!("tap \"panel\" drag {scrolls}"));
    }
    // A browser takes the drag even where nothing scrolls.
    for touch in [
        "",
        " touch-action=\"auto\"",
        " touch-action=\"manipulation\"",
        " touch-action=(x < 1 ? \"pan-y\" : \"none\")",
    ] {
        needs_host(&panel(touch, ""), "tap \"panel\" drag 0 19");
    }
}

#[test]
fn a_pan_that_stops_its_own_element_needs_a_host() {
    let with = |attribute: &str| {
        PAN.replace(
            "testId=\"corner\"",
            &format!("{attribute} testId=\"corner\""),
        )
    };
    for stop in [
        "disabled=(x > 0)",
        "inert=(x > 0)",
        "display=(x > 0 ? \"none\" : \"flex\")",
    ] {
        needs_host(&with(stop), "tap \"corner\" drag 19 0");
    }
    let unmounts = PAN.replace(
        "      box width=40 height=40 pan=move panrelease=lift",
        "      if x == 0:\n        box width=40 height=40 pan=move panrelease=lift",
    );
    let suite = "test \"gone\":\n  tap \"corner\" drag 19 0\n  expect text \"at\" == \"19 0\"\n  expect text \"rest\" == \"\"\n";
    let outcome = run_fixture(&unmounts, suite);
    assert_eq!(outcome.text, "1 tests, 0 failed", "{:?}", outcome.findings);
}

#[test]
fn a_pan_whose_middle_something_else_takes_needs_a_host() {
    let cover = "box position=\"absolute\" top=0 left=0 width=80 height=80";
    for child in [
        "pan=move",
        "-exact-pan-start=\"none\"",
        "touch-action=\"none\"",
    ] {
        let source = panel(CLOSED, &format!(":\n        {cover} {child}"));
        needs_host(&source, "tap \"panel\" drag 19 0");
    }
    let (top, _) = PAN.split_once("      box").unwrap();
    for view in [
        format!("box width=80 height=80 position=\"relative\":\n        box width=80 height=80 pan=move{CLOSED} testId=\"panel\"\n        {cover}"),
        format!("box pan=move:\n        box width=80 height=80 pan=move{CLOSED} testId=\"panel\""),
        format!("box width=80 height=20 overflow=\"hidden\":\n        box width=80 height=80 flex-shrink=0 pan=move{CLOSED} testId=\"panel\""),
    ] {
        needs_host(&format!("{top}      {view}\n"), "tap \"panel\" drag 19 0");
    }
    // A plain child and one that the finger passes through leave the drag to the element.
    for child in ["", " pointer-events=\"none\" touch-action=\"none\""] {
        let source = panel(CLOSED, &format!(":\n        {cover}{child}"));
        let suite = "test \"pans\":\n  tap \"panel\" drag 19 0\n  expect text \"at\" == \"19 0\"\n";
        assert_eq!(run_fixture(&source, suite).text, "1 tests, 0 failed");
    }
}

/// A list of `style` whose action notes what it was given.
fn list(style: &str, rows: &str) -> String {
    format!(
        r#"component App:
  state rows = ["a", "b", "c", "d"]
  state moved = ""
  action move(item: string, before: string?):
    let next = match before {{ case some(b) => b, case none => "end" }}
    let rest = rows.filter(r => r != item)
    let at = match before {{ case some(b) => rest.indexOf(b), case none => rest.length }}
    moved = `${{item}} before ${{next}}`
    rows = rest.slice(0, at).concat([item]).concat(rest.slice(at, rest.length))
  view:
    column:
      text moved testId="moved"
      text rows.join("") testId="order"
      list id="rows" {style} reorderdrop=move:
{rows}"#
    )
}

const PLAIN: &str = r#"        for r in rows key=r:
          row height=44:
            box reorderFor="rows" testId=`grip-${r}` width=44 height=44 touch-action="none" aria-label="Move" aria-disabled=(r == "d")
            text r testId=`row-${r}`
"#;

const MOVES: &str = r#"test "up":
  tap "grip-c" drag to "row-a"
  expect text "moved" == "c before a"
  expect text "order" == "cabd"
test "down":
  tap "grip-a" drag to "row-b"
  expect text "moved" == "a before c"
  tap "grip-b" drag to "row-d"
  expect text "moved" == "b before end"
  expect text "order" == "acdb"
"#;

#[test]
fn a_grip_takes_its_row_to_the_place_of_another() {
    let section: String = std::iter::once("        section:\n".to_owned())
        .chain(PLAIN.lines().map(|line| format!("  {line}\n")))
        .collect();
    let tiles = PLAIN.replace("row height=44", "column width=100 height=100");
    for app in [
        list(
            "virtualized=true height=300 estimated-item-height=44",
            PLAIN,
        ),
        list("height=360 listStyle=\"inset-grouped\"", &section),
        list(
            "width=316 display=\"flex\" flex-wrap=\"wrap\" gap=8",
            &tiles,
        ),
    ] {
        let outcome = run_fixture(&app, MOVES);
        assert_eq!(
            outcome.text, "2 tests, 0 failed",
            "{app}\n{:?}",
            outcome.findings
        );
    }
}

#[test]
fn a_drop_that_moves_no_row_fails_the_step() {
    let app = list(
        "virtualized=true height=300 estimated-item-height=44",
        PLAIN,
    );
    for (step, why) in [
        (
            "tap \"grip-d\" drag to \"row-a\"",
            "must be an enabled handle",
        ),
        ("tap \"grip-b\" drag to \"row-b\"", "moved no row"),
        ("tap \"grip-b\" drag to \"order\"", "moved no row"),
        ("tap \"grip-b\" drag to \"row-z\"", "no place \"row-z\""),
    ] {
        let outcome = run_fixture(&app, &format!("test \"wrong\":\n  {step}\n"));
        let found = failures(&outcome);
        assert!(
            found[0].1.first().is_some_and(|f| f.contains(why)),
            "{step}: {found:?}"
        );
    }
}

/// Another drag, such as one of a link with `draggable`, can end on an element as well.
#[test]
fn a_drag_to_an_element_from_no_grip_needs_a_host() {
    let source = r#"component App:
  state taken = false
  action take(e: DragEvent):
    taken = true
  view:
    column:
      link href="/a" draggable=true dataTransfer=DataTransfer(text="A") testId="card":
        text "Card"
      box width=40 height=40 drop=take dropAccept="text/plain" testId="bin"
"#;
    needs_host(source, "tap \"card\" drag to \"bin\"");
    // A host could mount the place while it drags.
    needs_host(source, "tap \"card\" drag to \"later\" press 100");
}

#[test]
fn a_row_dropped_on_the_last_mounted_row_lands_before_the_one_after_it() {
    let app = list("virtualized=true height=88 estimated-item-height=44", PLAIN);
    let rows: Vec<_> = (0..60).map(|row| format!("\"r{row}\"")).collect();
    let app = app.replace(r#"["a", "b", "c", "d"]"#, &format!("[{}]", rows.join(", ")));
    let there = |row| format!("test \"{row}\":\n  expect tree has \"row-r{row}\"\n");
    let suite: String = (0..60).map(there).collect();
    let tests = run_fixture(&app, &suite).result["tests"].clone();
    let shown = |test: &&serde_json::Value| test["failures"].as_array().is_some_and(Vec::is_empty);
    let last = tests.as_array().unwrap().iter().take_while(shown).count() - 1;
    assert!(last < 59);
    let suite = format!(
        "test \"down\":\n  tap \"grip-r0\" drag to \"row-r{last}\"\n  expect text \"moved\" == \"r0 before r{}\"\n",
        last + 1
    );
    let outcome = run_fixture(&app, &suite);
    assert_eq!(outcome.text, "1 tests, 0 failed", "{:?}", outcome.findings);
}

#[test]
fn the_times_of_a_drag_to_a_row_pass() {
    let app = list("virtualized=true height=300 estimated-item-height=44", PLAIN)
        .replace("  view:\n", "  state ticks = 0\n  action tick:\n    ticks = ticks + 1\n  task ticking mount:\n    every(100ms, tick)\n  view:\n");
    let suite = "test \"held\":\n  tap \"grip-c\" drag to \"row-a\" press 100 over 200 hold 100\n  expect state ticks == 4\n  expect text \"order\" == \"cabd\"\n";
    let outcome = run_fixture(&app, suite);
    assert_eq!(outcome.text, "1 tests, 0 failed", "{:?}", outcome.findings);
}

#[test]
fn a_grip_that_leaves_before_the_drop_fails_the_step() {
    let app = list("virtualized=true height=300 estimated-item-height=44", PLAIN)
        .replace("  view:\n", "  action tick:\n    rows = [\"a\", \"b\"]\n  task ticking mount:\n    every(100ms, tick)\n  view:\n");
    let outcome = run_fixture(
        &app,
        "test \"gone\":\n  tap \"grip-c\" drag to \"row-a\" press 150\n",
    );
    let found = failures(&outcome);
    assert!(
        found[0]
            .1
            .first()
            .is_some_and(|f| f.contains("moved no row")),
        "{found:?}"
    );
}

#[test]
fn a_drag_whose_action_is_refused_says_why() {
    let rows = list(
        "virtualized=true height=300 estimated-item-height=44",
        PLAIN,
    );
    // `range` takes a whole number.
    let refuse = "range(part).join(\"\")\n";
    let app = |source: &str, line: &str, name: &str| {
        let refused = format!("{line}    {name} = {refuse}");
        source
            .replace("component App:\n", "component App:\n  state part = 0.5\n")
            .replace(line, &refused)
    };
    for (source, step) in [
        (
            app(PAN, "    x = x + dx\n", "rest"),
            "tap \"corner\" drag 19 0",
        ),
        (
            app(
                &rows,
                "  action move(item: string, before: string?):\n",
                "moved",
            ),
            "tap \"grip-c\" drag to \"row-a\"",
        ),
    ] {
        let outcome = run_fixture(&source, &format!("test \"refused\":\n  {step}\n"));
        let said = format!("{:?}", outcome.findings);
        assert!(
            said.contains("was refused (") && said.contains("range"),
            "{said}"
        );
    }
}
