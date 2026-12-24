use exact_windows::{Answer, Calls, Display, Sources};

const GRANTED: usize = 0;
const NO_GRANT: usize = 1;
const NO_COMMANDS: usize = 2;
const WRONG_CHORD: usize = 3;
const SCROLLED: usize = 4;
const PLAIN: usize = 5;
#[cfg(feature = "fields")]
const TWO_INPUTS: usize = 6;

struct App<const CASE: usize>;

impl<const CASE: usize> Calls for App<CASE> {
    fn call(&mut self, _: &str, _: &[exact_plan::Value], _: Answer) {
        unreachable!()
    }
}

impl<const CASE: usize> Sources for App<CASE> {
    const NAMES: &'static [&'static str] = &[];
    const COMMAND_BUTTONS: bool = CASE != NO_COMMANDS;
    const SCROLL_BUTTONS: bool = CASE == SCROLLED;
    #[cfg(feature = "slider")]
    const RANGE_CONTROLS: bool = true;
    #[cfg(feature = "fields")]
    const INPUTS: usize = if CASE == TWO_INPUTS { 2 } else { 0 };
    const MANIFEST: Option<&'static str> = match CASE {
        NO_GRANT => Some(r#"{"grants":["net.fetch"]}"#),
        _ => Some(r#"{"grants":["device.global-shortcuts"]}"#),
    };
    const GLOBAL_SHORTCUT: Option<&'static str> = match CASE {
        PLAIN => None,
        WRONG_CHORD => Some("Control+PrintScreen"),
        _ => Some("PrintScreen"),
    };
}

fn plan(view: &str) -> exact_plan::Plan {
    let source = format!(
        r#"component App:
  state count = 0
  state keys = ""
  action add:
    keys = `F${{count}}`
    count = count + 1
  view:
    column:
      text "Press PrintScreen"
{view}
"#
    );
    contract::compile(&source).unwrap()
}

fn open<const CASE: usize>(view: &str) -> Result<Display<App<CASE>>, String> {
    Display::with_calls(plan(view), App, (320, 240), 96, || {})
}

fn boot<const CASE: usize>(shortcuts: &str) -> Result<Display<App<CASE>>, String> {
    open(&format!(
        r#"      button "Add" press=add aria-keyshortcuts={shortcuts}"#
    ))
}

fn refusal<const CASE: usize>(shortcuts: &str) -> String {
    boot::<CASE>(shortcuts).err().unwrap()
}

#[track_caller]
fn command(view: &str, expected: bool) {
    let plan = plan(view);
    let mut app = Display::with_calls(plan.clone(), App::<PLAIN>, (320, 240), 96, || {}).unwrap();
    let watch = app.targets().watch_buttons();
    app.dispatch(exact_windows::Input::Expose, |frame, _| Ok(frame))
        .unwrap();
    assert_eq!(
        watch.shortcut("PrintScreen").is_some(),
        expected,
        "display: {view}"
    );
    match Display::with_calls(plan, App::<GRANTED>, (320, 240), 96, || {}) {
        Ok(_) => assert!(expected, "reserved an unreachable shortcut: {view}"),
        Err(error) => assert!(
            !expected && error.contains("aria-keyshortcuts"),
            "{view}: {error}"
        ),
    }
}

#[test]
fn seeded_a_shortcut_needs_one_mount_outside_scrolling_content() {
    let shared = r#"      scroll height=60:
        column:
          Add(increment=add)
          Add(increment=add)
component Add:
  props:
    increment: action()
  view:
    button appearance="none" press=increment aria-keyshortcuts="PrintScreen":
      text "Add""#;
    assert_eq!(plan(shared).component_uses.len(), 2);
    command(shared, false);
    open::<SCROLLED>(shared).unwrap();
    command(
        &shared.replace("component Add:", "      Add(increment=add)\ncomponent Add:"),
        true,
    );
}

#[test]
fn seeded_a_shortcut_in_a_hidden_fill_cannot_use_another_call() {
    let slot = r#"      column aria-hidden=true:
        Panel():
          button "Add" press=add aria-keyshortcuts="PrintScreen"
      Panel():
        text "No command"
component Panel:
  slot
  view:
    column:
      children"#;
    assert_eq!(plan(slot).component_uses.len(), 2);
    command(slot, false);
    command(&slot.replace("aria-hidden=true", "aria-hidden=false"), true);
}

#[test]
fn seeded_a_button_that_nobody_can_reach_reserves_no_shortcut() {
    let button = r#"      button "Add" press=add aria-keyshortcuts="PrintScreen""#;
    for hides in ["aria-hidden=true", "inert=true", r#"display="none""#] {
        command(&format!("{button} {hides}"), false);
    }
    command(&format!("{button} inert=false"), true);
    // A modal route is not inert with its container, and a wide split view shows its
    // placeholder.
    for hides in ["inert=true", r#"display="none""#] {
        open::<GRANTED>(&format!("      column {hides}:\n  {button}")).unwrap();
    }
    // An action can still show these.
    for hides in [
        "aria-hidden=(count == 0)",
        "inert=(count == 0 ? true : false)",
        "display=(count == 0 ? \"none\" : \"flex\")",
    ] {
        open::<GRANTED>(&format!("{button} {hides}")).unwrap();
    }
}

#[test]
fn seeded_a_shortcut_uses_the_first_recognized_role() {
    let row = r#"      row height=32 role="link button" tabindex=0 press=add aria-label="Add" aria-keyshortcuts="PrintScreen""#;
    command(row, false);
    command(&row.replace("link button", "unknown Button link"), true);
    command(
        r#"      button "Add" role=(count == 0 ? "link button" : "radio") press=add aria-keyshortcuts="PrintScreen""#,
        false,
    );
}

#[test]
fn seeded_an_empty_role_keeps_the_button_shortcut() {
    command(
        r#"      button "Add" role="" press=add aria-keyshortcuts="PrintScreen""#,
        true,
    );
}

#[cfg(feature = "web-pictures")]
#[test]
fn seeded_a_focusable_image_can_answer_a_button_shortcut() {
    let image = r#"      image "" width=32 height=32 role="button" tabindex=0 press=add aria-label="Add" aria-keyshortcuts="PrintScreen""#;
    command(&image.replace(" tabindex=0", ""), false);
    command(image, true);
}

#[test]
fn seeded_autofocus_alone_cannot_make_a_shortcut_target() {
    let row = r#"      row height=32 role="button" autofocus=true press=add aria-label="Add" aria-keyshortcuts="PrintScreen""#;
    command(row, false);
    command(&row.replace("autofocus=true", "tabindex=-1"), true);
}

#[test]
fn seeded_a_global_shortcut_needs_a_grant_and_a_command_before_a_window() {
    let named = r#""F5 PrintScreen""#;
    boot::<GRANTED>(named).unwrap();
    open::<GRANTED>(
        r#"      button "Add" press=add appearance="none" aria-keyshortcuts="PrintScreen""#,
    )
    .unwrap();
    boot::<GRANTED>(r#"(count == 0 ? "PrintScreen" : "F5")"#).unwrap();
    // An action can still supply this name.
    boot::<GRANTED>("keys").unwrap();
    for other in [r#""F5""#, r#""Control+Shift+PrintScreen""#] {
        let unused = refusal::<GRANTED>(other);
        assert!(unused.contains("aria-keyshortcuts"), "{unused}");
    }
    let grant = refusal::<NO_GRANT>(named);
    assert!(grant.contains("device.global-shortcuts"), "{grant}");
    let commands = refusal::<NO_COMMANDS>(named);
    assert!(commands.contains("COMMAND_BUTTONS"), "{commands}");
    let chord = refusal::<WRONG_CHORD>(r#""Control+PrintScreen""#);
    assert!(chord.contains("GLOBAL_SHORTCUT"), "{chord}");
    let scrolled = r#"      scroll height=40:
        button "Add" press=add aria-keyshortcuts="PrintScreen""#;
    let nested = r#"      scroll height=40:
        if count == 0:
          button "Add" press=add aria-keyshortcuts="PrintScreen""#;
    let listed = r#"      list height=40:
        for n in [1, 2] key=n:
          button "Add" press=add aria-keyshortcuts="PrintScreen""#;
    for view in [scrolled, nested, listed] {
        let hidden = open::<GRANTED>(view).err().unwrap();
        assert!(hidden.contains("aria-keyshortcuts"), "{hidden}");
        open::<SCROLLED>(view).unwrap();
    }
    let inert = r#"      button "Add" aria-keyshortcuts="PrintScreen""#;
    let radio = r#"      button "Add" press=add role="radio" aria-keyshortcuts="PrintScreen""#;
    let link = r#"      link "Add" press=add aria-keyshortcuts="PrintScreen""#;
    let unfocused =
        r#"      row role="button" press=add aria-label="Add" aria-keyshortcuts="PrintScreen""#;
    for view in [inert, radio, link, unfocused] {
        let other = open::<GRANTED>(view).err().unwrap();
        assert!(other.contains("aria-keyshortcuts"), "{other}");
    }
    for role in ["button", "Button", "button link"] {
        open::<GRANTED>(&format!(
            r#"      row role="{role}" tabindex=0 press=add aria-label="Add" aria-keyshortcuts="PrintScreen""#
        ))
        .unwrap();
    }
    #[cfg(feature = "fields")]
    {
        let inputs = refusal::<TWO_INPUTS>(named);
        assert!(inputs.contains("at most one input"), "{inputs}");
    }
}

#[test]
fn seeded_a_global_shortcut_runs_the_one_enabled_button_that_names_it() {
    let source = r#"component App:
  state count = 0
  action first:
    count = count + 1
  action second:
    count = count + 10
  view:
    column:
      text `${count}` testId="count"
      button "First" press=first aria-keyshortcuts=(count == 0 ? "F7 PrintScreen" : "F7")
      button "Second" press=second aria-keyshortcuts=(count == 0 ? "Control+PrintScreen" : "PrintScreen") disabled=(count == 21)
      if count == 11:
        button "Third" press=second aria-keyshortcuts="PrintScreen"
"#;
    // A slider runs no command, so its name cannot compete with a button's.
    let slider = r#"      input type="range" min=0 max=9 value=1 aria-label="Level" aria-keyshortcuts="PrintScreen""#;
    let slider = if cfg!(feature = "slider") { slider } else { "" };
    let plan = contract::compile(&format!("{source}{slider}\n")).unwrap();
    let mut app = Display::with_calls(plan, App::<GRANTED>, (320, 240), 96, || {}).unwrap();
    let show = |frame, _| Ok(frame);
    let watch = app.targets().watch_buttons();
    app.dispatch(exact_windows::Input::Expose, show).unwrap();
    let key = || watch.shortcut("PrintScreen");
    assert!(watch.shortcut("Shift").is_none());
    let count = |app: &Display<App<GRANTED>>| app.host.text("count").unwrap();
    let (press, late) = (key().unwrap(), key().unwrap());
    app.deliver(press, show).unwrap();
    assert_eq!(count(&app), "1");
    // The name has moved to the second button. A press of the earlier picture
    // runs neither.
    app.deliver(late, show).unwrap();
    assert_eq!(count(&app), "1");
    app.deliver(key().unwrap(), show).unwrap();
    assert_eq!(count(&app), "11");
    assert!(key().is_none(), "two buttons name the key");
    app.deliver(watch.invoke(watch.current()[1].id).unwrap(), show)
        .unwrap();
    assert_eq!(count(&app), "21");
    assert!(key().is_none(), "the button is disabled");
}
