//! A component whose root is an `if` keeps one body, and each use shows the arm of its props.

use super::bare_actions::{shares_alike, uses};
use super::{accepted, assert_both_refused, compile_both_source};

const CARDS: &str = r#"component App:
  state on = true
  state wide = 1
  state items = ["a", "b"]
  state log = ""
  action flip:
    on = !on
  action grow:
    wide = wide + 1
    items = items.concat(["c"])
  action pick(id: string):
    log = `${log}${id}`
  view:
    column:
      text log
      button "Flip" press=flip testId="flip"
      button "Grow" press=grow testId="grow"
      Card(title="A", on=on, wide=wide, pick=pick)
      Card(title="B", on=!on, wide=wide, pick=pick)
      row gap=4:
        text "before"
        Card(title="C", on=on, wide=3, pick=pick)
        text "after"
      for item in items key=item:
        Card(title=item, on=on, wide=wide, pick=pick)
      if on:
        Card(title="D", on=wide > 1, wide=wide, pick=pick)
component Card(title: string, on: bool, wide: number, pick: action(string)):
  state taps = 0
  action tap:
    taps = taps + 1
    pick(title)
  view:
    if on:
      column padding=12:
        button press=tap testId=`tap-${title}` appearance="none":
          text `${title}${taps}`
        text title aria-label=title
    elif wide > 2:
      row padding=wide:
        text `${title}${taps}`
"#;

const STEPS: &str = r#"test "each arm":
  tap "tap-A"
  tap "tap-A"
  tap "tap-b"
  tap "flip"
  tap "tap-B"
  tap "grow"
  tap "tap-B"
  tap "grow"
  tap "flip"
  tap "tap-A"
  tap "tap-D"
"#;

#[test]
fn an_if_at_the_root_shares_one_body() {
    shares_alike("cards", &format!("{CARDS}{STEPS}"), &[("Card", 5)]);
    shares_alike("every press", CARDS, &[("Card", 5)]);
}

#[test]
fn an_if_at_the_root_needs_four_calls() {
    let page = |calls: usize, nested: &str, view: &str| {
        let calls = "      Note(on=on)\n".repeat(calls);
        format!(
            "component App:\n  state on = true\n  view:\n    column:\n{calls}{nested}component Note(on: bool):\n  view:\n{view}"
        )
    };
    let plain = "    if on:\n      text \"on\"\n    else:\n      row:\n        text \"off\"\n";
    let styled = format!(
        "    with style(color=\"red\"):\n{}",
        plain.replace("    ", "      ")
    );
    let nested = "      Pair(on=on)\n      Pair(on=!on)\ncomponent Pair(on: bool):\n  view:\n    row:\n      text \"pair\"\n      Note(on=on)\n";
    for (name, view) in [("plain", plain), ("in a `with style`", &styled)] {
        shares_alike(name, &page(4, "", view), &[("Note", 4)]);
        for (calls, nested) in [(3, ""), (2, nested)] {
            let (shared, _) = accepted(&page(calls, nested, view));
            let shared = uses(&shared);
            assert!(
                !shared.iter().any(|(c, _)| *c == "Note"),
                "{name}: {shared:?}"
            );
        }
    }
}

/// A component that can be empty leaves the header after it the first content of the route.
#[test]
fn a_header_after_an_empty_arm_is_the_bar_of_its_route() {
    for arm in ["", "    else:\n      text \"ready\"\n"] {
        let source = format!(
            r#"routes nav:
  home "/":
    edit "/edit" modal
component App:
  state failed = false
  action save:
    nav = back(nav)
  view:
    main navigationKey=`${{top(nav).id}}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}`:
          Note(failed=failed)
          header:
            h1 "Editor"
            button "Save" press=save -exact-return-presses="default"
          Note(failed=failed)
          Note(failed=!failed)
          Note(failed=failed)
component Note(failed: bool):
  view:
    if failed:
      text "failed"
{arm}"#
        );
        if arm.is_empty() {
            shares_alike("an empty arm", &source, &[("Note", 4)]);
        } else {
            assert_both_refused(compile_both_source(&source).unwrap(), "lower-attr-tag");
        }
    }
}

/// A refusal of the argument of one call or of an arm reads as it does with the calls expanded.
#[test]
fn an_arm_is_refused_as_in_an_expanded_call() {
    for (id, size, arm) in [
        ("lower-attr-value", -3, "column padding=size"),
        ("lower-animation-name", 3, "column animation=\"missing 1s\""),
    ] {
        let source = format!(
            r#"component App:
  state on = true
  view:
    column:
      Card(on=on, size=1)
      Card(on=!on, size=2)
      Card(on=on, size=4)
      Card(on=on, size={size})
component Card(on: bool, size: number):
  view:
    if on:
      {arm}:
        text `${{size}}`
    else:
      text "off"
"#
        );
        assert_both_refused(compile_both_source(&source).unwrap(), id);
    }
}

#[test]
fn calls_in_both_arms_keep_state_by_arm_and_row() {
    let source = r#"component App:
  state wide = true
  state items = ["a", "b"]
  action flip:
    wide = !wide
    items = ["b", "a"]
  view:
    column:
      button "Flip" press=flip testId="flip"
      Panel(title="A", wide=wide)
      Panel(title="B", wide=!wide)
      Panel(title="C", wide=wide)
      for item in items key=item:
        Panel(title=item, wide=wide)
component Panel(title: string, wide: bool):
  view:
    if wide:
      Counter(title=title)
    else:
      Counter(title=title)
component Counter(title: string):
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    column:
      button press=tap testId=title appearance="none":
        text `${title}${taps}`
test "each counter":
  tap "A"
  tap "b"
  tap "flip"
  tap "a"
  tap "A"
  tap "flip"
  tap "b"
"#;
    shares_alike("two counters", source, &[("Counter", 2), ("Panel", 4)]);
}

#[test]
fn a_call_in_an_elif_inherits_the_popover_placement() {
    let source = r#"component App:
  state mode = 1
  view:
    column:
      button "Menu" popovertarget="menu" appearance="none"
      column id="menu" popover="auto":
        Choice(mode=mode)
        Choice(mode=mode)
        Choice(mode=mode)
        Choice(mode=mode)
component Choice(mode: number):
  view:
    if mode == 0:
      text "Off"
    elif mode == 1:
      Label()
component Label:
  view:
    text "On"
"#;
    shares_alike("popover", source, &[("Label$pop", 4)]);
}

#[test]
fn a_stateful_choice_in_a_fill_keeps_the_wrappers_shared() {
    let mut source = String::from("component App:\n  state wide = true\n  view:\n    column:\n");
    let mut indent = "      ".to_string();
    for _ in 0..6 {
        source += &format!("{indent}Frame(wide=wide):\n");
        indent += "  ";
    }
    source += &format!("{indent}Panel(wide=wide)\n");
    source += r#"component Frame(wide: bool):
  slot
  view:
    column:
      if wide:
        row:
          children
      else:
        column:
          children
component Panel(wide: bool):
  state ready = true
  view:
    if wide && ready:
      Counter()
    else:
      Counter()
component Counter:
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    column:
      button press=tap appearance="none":
        text `${taps}`
"#;
    let (plan, _) = accepted(&source);
    assert_eq!(uses(&plan), [("Counter", 2), ("Frame", 6), ("Panel", 1)]);
    assert_eq!(plan.component_slots.len(), 2);

    let dead = source.replace("if wide:", "if false:");
    let (plan, _) = accepted(&dead);
    assert!(!uses(&plan).iter().any(|&(name, _)| name == "Panel"));
}

#[test]
fn a_root_choice_cannot_copy_an_svg_into_an_arm() {
    let source = r#"component App:
  state on = true
  view:
    column:
      Panel(on=on)
      Panel(on=on)
      Panel(on=on)
      Panel(on=on)
component Panel(on: bool):
  view:
    if on:
      Icon(filled=true)
    else:
      text "off"
component Icon(filled: bool):
  view:
    svg viewBox="0 0 9 9" width=9 height=9:
      if filled:
        circle r=3
      else:
        circle r=2
"#;
    shares_alike("copied drawing", source, &[]);

    let dir = super::Folder::new();
    dir.write("app.contract", source);
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_contract"))
        .current_dir(&*dir)
        .args([
            "build",
            "app.contract",
            "--target",
            "web",
            "--costs",
            "costs.jsonl",
            "-o",
            "app.plan",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let costs = std::fs::read_to_string(dir.join("costs.jsonl")).unwrap();
    let panel = costs
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .find(|row| row["kind"] == "component" && row["name"] == "Panel")
        .unwrap();
    assert_eq!(panel["blocker"]["name"], "Icon");
    assert_eq!(panel["blocker"]["line"], 12);
}

#[test]
fn dead_calls_do_not_count_as_places_of_a_live_call() {
    let source = r#"component App:
  state on = true
  view:
    column:
      Panel(on=on)
      if false:
        Panel(on=on)
        Panel(on=on)
        Panel(on=on)
component Panel(on: bool):
  state ready = true
  view:
    if on && ready:
      text "on"
    else:
      text "off"
"#;
    shares_alike("dead", source, &[]);
}

const LABELS: &str = r#"enum Mode = "idle" | "busy" | "off"
enum Mark = Count(n: number) | Word(words: string) | Blank
component App:
  state mode: Mode = "idle"
  state mark = Mark.Count(1)
  state note: string? = none
  state items = ["a", "b"]
  action next:
    mode = match mode { case "idle" => "busy", case "busy" => "off", case "off" => "idle" }
    mark = match mark { case Count(n) => Mark.Word(`w${n}`), case Word(words) => Mark.Blank, case Blank => Mark.Count(7) }
    note = note == none ? some("new") : none
    items = ["b", "a"]
  view:
    column:
      button "Next" press=next testId="next"
      for item in items key=item:
        row:
          Label(mode=mode, title=item)
          Badge(mark=mark)
          Hint(note=note, title=item)
      Label(mode=mode, title="c")
      Label(mode="off", title="d")
      Label(mode="busy", title="e")
      Badge(mark=mark)
      Badge(mark=Mark.Word("fixed"))
      Badge(mark=Mark.Blank)
      Hint(note=note, title="h")
      Hint(note=some("fixed"), title="i")
      Hint(note=none, title="j")
component Label(mode: Mode, title: string):
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    match mode:
      case "idle":
        button press=tap testId=title appearance="none":
          text `${title}${taps}`
      case "busy":
        Dots(title=title)
      case "off":
        text `${title} is off after ${taps}`
component Dots(title: string):
  view:
    row:
      text "..."
      text title
component Badge(mark: Mark):
  view:
    match mark:
      case Count(n):
        row:
          text `${n + 1}`
      case Word(words):
        text words
      case Blank:
        column padding=2:
          text "blank"
component Hint(note: string?, title: string):
  view:
    match note:
      case some(words):
        text `${title}: ${words}`
      case none:
"#;

#[test]
fn a_match_at_the_root_shares_one_body() {
    let steps = r#"test "each case":
  tap "a"
  tap "b"
  tap "next"
  tap "next"
  tap "next"
  tap "c"
  tap "next"
"#;
    let shared = [("Badge", 4), ("Dots", 1), ("Hint", 4), ("Label", 4)];
    shares_alike("labels", &format!("{LABELS}{steps}"), &shared);
    shares_alike("every press", LABELS, &shared);
}

/// A `match` of several cases is a chain of regions. Each later case is in the arm of the one
/// before it, and the body around the `match` keeps its own state.
#[test]
fn a_match_inside_an_element_shares_two_calls() {
    let source = r#"enum Mode = "idle" | "busy" | "off"
component App:
  state mode: Mode = "idle"
  action next:
    mode = match mode { case "idle" => "busy", case "busy" => "off", case "off" => "idle" }
  view:
    column:
      button "Next" press=next testId="next"
      Chip(mode=mode)
      Chip(mode="off")
component Chip(mode: Mode):
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    button press=tap appearance="none":
      match mode:
        case "idle":
          text `idle ${taps}`
        case "busy":
          text "busy"
        case "off":
          row:
            text `off ${taps}`
"#;
    shares_alike("chips", source, &[("Chip", 2)]);
}
