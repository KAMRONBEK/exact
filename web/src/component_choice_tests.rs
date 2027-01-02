//! Shared bodies with a choice at their root, against separate copies.
use super::runs_alike;

#[test]
fn a_shared_component_with_an_if_at_its_root_shows_the_arm_of_its_call() {
    let source = r#"component App:
  state on = true
  state items = ["a", "b"]
  state log = ""
  action flip:
    on = !on
  action add:
    items = items.concat(["c"])
  action pick(id: string):
    log = `${log}${id}`
  view:
    column:
      text log
      button "Flip" press=flip
      button "Add" press=add
      Card(title="A", on=on, pick=pick)
      text "between"
      Card(title="B", on=!on, pick=pick)
      Card(title="C", on=!on, pick=pick)
      list:
        for item in items key=item:
          Card(title=item, on=on, pick=pick)
      for item in items key=item:
        Card(title=item, on=!on, pick=pick)

component Card(title: string, on: bool, pick: action(string)):
  state taps = 0
  action tap:
    taps = taps + 1
    pick(title)
  view:
    if on:
      row padding=4:
        button press=tap appearance="none":
          text `${title}${taps}`
        text title aria-label=title
    elif taps > 1:
      text `${title} was pressed ${taps}`
"#;
    let events = "
const press = (...at) => { for (const i of at) { buttons(root)[i].onclick(ev()); show(); } };
press(2, 2, 3, 1, 0, 2, 3, 0, 2, 1, 5);
require('node:assert/strict').match(walk(root)[0], /^AAa/);
";
    runs_alike("Card", source, 4, events);
}

#[test]
fn a_shared_component_with_a_match_at_its_root_shows_the_case_of_its_call() {
    let page = |call: &str, body: &str| {
        let calls: String = ["mode", "\"off\"", "mode", "\"busy\""]
            .iter()
            .enumerate()
            .map(|(i, mode)| {
                call.replace("MODE", mode)
                    .replace("TITLE", &format!("\"{i}\""))
            })
            .map(|call| format!("      {call}\n      text \"between\"\n"))
            .collect();
        let row = call.replace("MODE", "mode").replace("TITLE", "item");
        format!(
            r#"enum Mode = "idle" | "busy" | "off"
component App:
  state mode: Mode = "idle"
  state items = ["a", "b"]
  action next:
    mode = match mode {{ case "idle" => "busy", case "busy" => "off", case "off" => "idle" }}
  action turn:
    items = ["b", "a", "c"]
  view:
    column:
      button "Next" press=next
      button "Turn" press=turn
{calls}      for item in items key=item:
        {row}
{body}"#
        )
    };
    let label = r#"component Label(mode: Mode, title: string):
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    match mode:
      case "idle":
        button press=tap appearance="none":
          text `${title}${taps}`
      case "busy":
        row padding=4:
          text `busy ${title}`
      case "off":
        text `${title} is off after ${taps}`
"#;
    let hint = r#"component Label(note: string?, title: string):
  view:
    match note:
      case some(words):
        text `${title} ${words}`
      case none:
"#;
    let events = "
const press = (...at) => { for (const i of at) { buttons(root)[i].onclick(ev()); show(); } };
press(EVENTS);
";
    let optional = "Label(note=(MODE == \"busy\" ? some(TITLE) : none), title=TITLE)";
    for (call, body, presses) in [
        (
            "Label(mode=MODE, title=TITLE)",
            label,
            "2, 4, 2, 1, 5, 0, 0, 0, 2, 4",
        ),
        (optional, hint, "0, 1, 0, 0"),
    ] {
        runs_alike(
            "Label",
            &page(call, body),
            5,
            &events.replace("EVENTS", presses),
        );
    }
}
