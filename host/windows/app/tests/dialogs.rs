//! Dialogs in the painted window (LLP 1271.005 D2).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{Display, Held, Input};
use exact_windows_app::Standard;
use support::*;

const ALERT: &str = r##"component App:
  state chosen = "none"
  state cancels = 0
  action keep:
    chosen = "keep"
  action closed:
    chosen = `${chosen}, closed`
  action block:
    cancels = cancels + 1
    preventDefault()
  view:
    column align-items="start":
      button commandfor="confirm" command="show-modal" testId="open":
        text "Open"
      button commandfor="guarded" command="show-modal" testId="open-guarded":
        text "Guarded"
      text chosen testId="told"
      text `${cancels}` testId="cancels"
      dialog id="confirm" role="alertdialog" aria-label="Remove item?" close=closed:
        text "This cannot be undone." testId="message"
        button commandfor="confirm" command="close" testId="cancel":
          text "Cancel"
        button commandfor="confirm" command="close" press=keep testId="keep":
          text "Keep"
      dialog id="guarded" aria-label="Guard" cancel=block:
        text "Closing is prevented."
        button commandfor="guarded" command="close" testId="done":
          text "Done"
"##;

fn key(display: &mut Display<Standard>, name: &'static str) {
    send(display, Input::Stroke(name, Held::default(), false));
    show(display);
}

#[test]
fn seeded_an_alert_is_a_titled_card_with_its_buttons_on_the_right() {
    let mut display = open(ALERT);
    click(&mut display, "open");
    let shown = display.host.presented().unwrap();
    let card = shown.card.unwrap();
    // The card is centred, and the page behind it is dimmed.
    assert_eq!((card.x * 2 + card.w, card.y * 2 + card.h), (400, 400));
    assert_eq!(pixel(&display, card.x + 12, card.y + 12), 0xffffff);
    assert_ne!(pixel(&display, card.x - 4, card.y + 12), 0xffffff);
    let at = |name| {
        let id = display.host.find(name).unwrap();
        shown.controls.iter().find(|c| c.node == id).unwrap().rect
    };
    let (cancel, keep) = (at("cancel"), at("keep"));
    assert_eq!(keep.x + keep.w, card.x + card.w - 24);
    assert_eq!(keep.x - cancel.x - cancel.w, 8);
    assert_eq!(cancel.y + cancel.h, card.y + card.h - 24);
    // Nothing behind the card takes input.
    assert_eq!(shown.controls.len(), 2);
    let title = colours(&display, [card.x + 24, card.y + 24, 200, 18]);
    let ink: usize = title.iter().filter(|c| c.0 != 0xffffff).map(|c| c.1).sum();
    assert!(ink > 60, "the title is missing");
}

#[test]
fn seeded_a_dialog_takes_the_focus_and_gives_it_back() {
    let mut display = open(ALERT);
    let id = |display: &Display<Standard>, name| display.host.find(name);
    click(&mut display, "open");
    assert_eq!(display.host.focus(), id(&display, "cancel"));
    key(&mut display, "Tab");
    assert_eq!(display.host.focus(), id(&display, "keep"));
    // The focus stays inside.
    key(&mut display, "Tab");
    assert_eq!(display.host.focus(), id(&display, "cancel"));
    key(&mut display, "Escape");
    assert_eq!(display.host.focus(), id(&display, "open"));
    assert_eq!(display.host.text("told").as_deref(), Some("none, closed"));
    assert!(display.host.presented().unwrap().card.is_none());
    click(&mut display, "open");
    click(&mut display, "keep");
    assert_eq!(display.host.text("told").as_deref(), Some("keep, closed"));
}

#[test]
fn seeded_cancel_can_keep_a_dialog_open_and_closedby_rules_the_rest() {
    let mut display = open(ALERT);
    let card = |display: &Display<Standard>| display.host.presented().unwrap().card;
    click(&mut display, "open-guarded");
    key(&mut display, "Escape");
    assert!(card(&display).is_some());
    assert_eq!(display.host.text("cancels").as_deref(), Some("1"));
    // A press outside does nothing unless the author asks for it.
    press(&mut display, 2, 2);
    assert!(card(&display).is_some());
    click(&mut display, "done");
    assert!(card(&display).is_none());

    let source = |rule: &str| ALERT.replace("aria-label=\"Guard\" cancel=block", rule);
    let mut display = open(&source("aria-label=\"Guard\" closedby=\"any\""));
    click(&mut display, "open-guarded");
    let (x, y) = middle(&display, "done");
    // A press that starts inside does not close it.
    send(&mut display, Input::Down(x, y + 30));
    send(&mut display, Input::Up(2, 2));
    show(&mut display);
    assert!(card(&display).is_some());
    press(&mut display, 2, 2);
    assert!(card(&display).is_none());

    let mut display = open(&source("aria-label=\"Guard\" closedby=\"none\""));
    click(&mut display, "open-guarded");
    key(&mut display, "Escape");
    assert!(card(&display).is_some());
    click(&mut display, "done");
    assert!(card(&display).is_none());
}

#[test]
fn seeded_an_action_opens_and_closes_a_dialog() {
    let source = r##"component App:
  state name = ""
  action edit:
    showModal("sheet")
  action done:
    close("sheet")
  view:
    column align-items="start":
      button press=edit testId="edit":
        text "Edit"
      dialog id="sheet" aria-label="Edit item" background-color="#00ff00" width=200 height=120:
        input value=name aria-label="Name" testId="name" autofocus=true
        button press=done testId="done":
          text "Done"
"##;
    let mut display = open(source);
    click(&mut display, "edit");
    let host = &display.host;
    let card = host.presented().unwrap().card.unwrap();
    // The author drew this one, so it is as wide as it says.
    assert_eq!([card.x, card.y, card.w, card.h], [100, 140, 200, 120]);
    assert_eq!(pixel(&display, 290, 250), 0x00ff00);
    assert_eq!(host.focus(), host.find("name"));
    click(&mut display, "done");
    assert!(display.host.presented().unwrap().card.is_none());
}

#[test]
fn seeded_every_way_to_close_a_dialog_tells_the_app_once() {
    let source = r##"component App:
  state closes = 0
  action done:
    close("sheet")
  action closed:
    closes = closes + 1
  view:
    column align-items="start":
      button commandfor="sheet" command="show-modal" testId="edit":
        text "Edit"
      text `${closes}` testId="told"
      dialog id="sheet" aria-label="Edit item" close=closed:
        button press=done testId="action":
          text "Action"
        button commandfor="sheet" command="close" testId="command":
          text "Command"
"##;
    let mut display = open(source);
    for (count, way) in ["action", "command", "Escape"].into_iter().enumerate() {
        click(&mut display, "edit");
        match way {
            "Escape" => key(&mut display, way),
            name => click(&mut display, name),
        }
        let told = display.host.text("told");
        assert_eq!(told, Some((count + 1).to_string()), "{way}");
    }
}

const ENTERED: &str = r##"component App:
  action ask:
    showModal("ask")
    focus("second")
  action after:
    focus("other")
    showModal("ask")
  action leave:
    close("ask")
    focus("other")
  action inside:
    close("ask")
    focus("second")
  action behind:
    focus("other")
  action idle:
    showModal("ask")
    focus("idle")
  view:
    column align-items="start":
      button press=ask testId="open":
        text "Ask"
      button press=after testId="after":
        text "After"
      button id="other" testId="other":
        text "Other"
      button press=idle testId="none":
        text "None"
      dialog id="ask" aria-label="Ask":
        button commandfor="ask" command="close" testId="first":
          text "First"
        button commandfor="ask" command="close" id="second" testId="second":
          text "Second"
        button press=leave testId="leave":
          text "Leave"
        button press=inside testId="inside":
          text "Inside"
        button press=behind testId="behind":
          text "Behind"
        button id="idle" disabled=true:
          text "Idle"
"##;

#[test]
fn seeded_an_action_chooses_the_focus_in_the_dialog_it_opens() {
    let mut display = open(ENTERED);
    for (press, focused, back) in [
        ("open", "second", "open"),
        ("after", "first", "other"),
        ("none", "first", "none"),
    ] {
        click(&mut display, press);
        assert_eq!(display.host.focus(), display.host.find(focused), "{press}");
        key(&mut display, "Escape");
        assert_eq!(display.host.focus(), display.host.find(back), "{press}");
    }
    // An action can also close the dialog and choose the focus on the page.
    click(&mut display, "open");
    click(&mut display, "leave");
    assert_eq!(display.host.focus(), display.host.find("other"));
    // What is behind an open dialog, or in a closed one, cannot take the focus.
    click(&mut display, "open");
    click(&mut display, "behind");
    assert_eq!(display.host.focus(), display.host.find("behind"));
    click(&mut display, "inside");
    assert_eq!(display.host.focus(), display.host.find("open"));
}

#[test]
fn seeded_a_dialog_leaves_the_page_behind_it_where_it_was() {
    let mut display = open(
        r##"component App:
  action ask:
    showModal("ask")
    focus("ask")
  view:
    column align-items="start":
      button commandfor="ask" command="show-modal" testId="open" height=30:
        text "Open"
      button press=ask testId="again" height=30:
        text "Ask"
      scroll height=100 width=200:
        column:
          dialog id="ask" aria-label="Ask":
            button testId="first":
              text "First"
            button testId="second":
              text "Second"
          box height=290 flex-shrink=0
          button commandfor="ask" command="show-modal" testId="partly" height=30 flex-shrink=0:
            text "Partly shown"
          box height=600 flex-shrink=0
"##,
    );
    let offset =
        |display: &Display<Standard>| display.host.presented().unwrap().scrollers[0].offset;
    send(&mut display, Input::Wheel(100, 110, 300.));
    assert_eq!(offset(&display), 300.);
    click(&mut display, "open");
    assert_eq!(display.host.focus(), display.host.find("first"));
    key(&mut display, "Tab");
    assert_eq!(display.host.focus(), display.host.find("second"));
    key(&mut display, "Escape");
    click(&mut display, "again");
    key(&mut display, "Escape");
    assert_eq!(offset(&display), 300.);
    click(&mut display, "partly");
    assert_eq!(display.host.focus(), display.host.find("first"));
    key(&mut display, "Escape");
    assert_eq!(display.host.focus(), display.host.find("partly"));
    assert_eq!(offset(&display), 300.);
}

#[test]
fn seeded_a_dialog_shows_the_field_it_focuses() {
    let mut display = open(
        r##"component App:
  view:
    column align-items="start":
      button commandfor="form" command="show-modal" testId="open":
        text "Open"
      dialog id="form" aria-label="Form":
        scroll height=60 width=200:
          column:
            box height=300 flex-shrink=0
            input autofocus testId="name" aria-label="Name" width=100 height=30
"##,
    );
    click(&mut display, "open");
    assert_eq!(display.host.focus(), display.host.find("name"));
    let shown = display.host.presented().unwrap();
    assert_eq!(shown.scrollers[0].offset, 270.);
}
