//! Popovers that actions open and close, in a real window with a real pointer and keyboard.
use super::layers::{
    panels_tests::expands,
    tests::{in_window, labelled, Hand},
};
use super::*;
use gtk4::prelude::GtkWindowExt;
use std::time::Duration;

#[cfg(feature = "origin")]
#[path = "popover_commands_tests/collections.rs"]
mod collections;

fn run(name: &str, source: &str, hand: impl std::future::Future<Output = ()> + 'static) {
    let name = format!("popover_commands::tests::{name}");
    in_window(&name, contract::compile(source).unwrap(), hand);
}

/// Where the box around `text` lies in the window.
fn at(hand: &Hand, text: &str) -> Option<[i32; 4]> {
    let label = labelled(hand.0.upcast_ref(), text)?;
    layers::bounds(&label.parent()?, &hand.0)
}

async fn gone(hand: &Hand, text: &str) {
    hand.eventually(|window| labelled(window.upcast_ref(), text).is_none())
        .await;
}

/// Wait until the box around `text` is at this place.
async fn stands(hand: &Hand, text: &str, place: impl Fn([i32; 4]) -> bool) {
    for _ in 0..250 {
        if at(hand, text).is_some_and(&place) {
            return;
        }
        glib::timeout_future(Duration::from_millis(20)).await;
    }
    panic!("{text} is at {:?}", at(hand, text));
}

/// Wait until the app has heard exactly these events.
async fn says(hand: &Hand, events: &str) {
    let said = || {
        let texts = said(hand.0.upcast_ref());
        texts.and_then(|s| s.strip_prefix("Said").map(str::to_owned))
    };
    for _ in 0..250 {
        if said().as_deref() == Some(events) {
            return;
        }
        glib::timeout_future(Duration::from_millis(20)).await;
    }
    panic!("the app heard {:?} and not {events:?}", said());
}

/// The label of the events.
fn said(widget: &Widget) -> Option<String> {
    let label = widget.downcast_ref::<Label>().map(|l| l.text().to_string());
    label.filter(|text| text.starts_with("Said")).or_else(|| {
        let mut inner = std::iter::successors(widget.first_child(), |w| w.next_sibling());
        inner.find_map(|child| said(&child))
    })
}

/// Wait until the window has painted once more.
async fn paints(hand: &Hand) {
    let clock = hand.0.frame_clock().unwrap();
    let painted = Rc::new(Cell::new(false));
    let after = painted.clone();
    let watch = clock.connect_after_paint(move |_| after.set(true));
    hand.0.queue_draw();
    hand.eventually(|_| painted.get()).await;
    clock.disconnect(watch);
}

fn scroller(hand: &Hand, text: &str) -> gtk4::ScrolledWindow {
    let label = labelled(hand.0.upcast_ref(), text).unwrap();
    let port = label.ancestor(gtk4::ScrolledWindow::static_type());
    port.and_downcast().unwrap()
}

/// The source is a row of an inner scroller, below the first screenful of the page.
const DEEP: &str = r#"component App:
  state said = ""
  state other = 0
  action show:
    showPopover("card", source="row-9")
  action move:
    showPopover("card", source="row-8")
  action hide:
    hidePopover("card")
  action flip:
    togglePopover("card", source="row-9")
  action jump:
    scrollIntoView("row-9", block="nearest", behavior="smooth")
    showPopover("card", source="row-9")
  action hidden:
    showPopover("card", source="row-1")
  action press:
    other = other + 1
  action told(e: ToggleEvent):
    said = said + " " + e.oldState + ">" + e.newState
  view:
    column width=600:
      button "Jump" press=jump width=100 height=40
      box height=1000
      scroll height=120 width=200:
        column:
          for n in [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12] key=n:
            row id=`row-${n}` height=30 flex-shrink=0:
              text `Row ${n}`
      box height=130
      row gap=8:
        button "Show" press=show width=80 height=40
        button "Hide" press=hide width=80 height=40
        button "Flip" press=flip width=80 height=40
        button "Hidden" press=hidden width=80 height=40
        button `Other ${other}` press=press width=80 height=40
      text `Said${said}`
      column id="card" popover="auto" toggle=told width=220 height=110:
        input autofocus=true aria-label="Name" value="field" height=30
        text "Card"
        button "Move" press=move width=80 height=30
        button "Done" press=hide width=80 height=30
"#;

const OPENED: &str = " closed>open";
const CLOSED: &str = " open>closed";

async fn act_on_a_deep_row() {
    let hand = Hand::opened("Jump").await;
    let says = async |events: &[&str]| says(&hand, &events.concat()).await;
    // The action scrolls the row into view and opens the panel beside it.
    hand.click("1", "Jump").await;
    let beside = |row: &str| {
        let [x, y, _, h] = at(&hand, row).unwrap();
        move |[px, py, ..]: [i32; 4]| (px, py) == (x, y + h)
    };
    hand.shows("Card").await;
    says(&[OPENED]).await;
    hand.focused("field").await;
    let list = scroller(&hand, "Row 8").vadjustment();
    hand.eventually(|_| list.value() == 150.).await;
    let page = scroller(&hand, "Jump").vadjustment();
    page.set_value(page.upper());
    paints(&hand).await;
    stands(&hand, "Card", beside("Row 9")).await;
    says(&[OPENED]).await;

    // It opens once. Another source moves it, and the focus stays in it.
    hand.click("1", "Move").await;
    stands(&hand, "Card", beside("Row 8")).await;
    says(&[OPENED]).await;
    hand.focused("Move").await;
    list.set_value(130.);
    paints(&hand).await;
    stands(&hand, "Card", beside("Row 8")).await;

    // This press is outside the panel and closes it, so the action finds nothing open.
    hand.click("1", "Hide").await;
    gone(&hand, "Card").await;
    says(&[OPENED, CLOSED]).await;
    hand.focused("Hide").await;
    // Nothing is open, so nothing happens.
    hand.click("1", "Hide").await;

    // The button of the action opens and closes it, and the focus comes back.
    for _ in 0..2 {
        hand.click("1", "Flip").await;
        hand.focused("field").await;
        hand.click("1", "Flip").await;
        gone(&hand, "Card").await;
        hand.focused("Flip").await;
    }
    let mut told = vec![OPENED, CLOSED, OPENED, CLOSED, OPENED, CLOSED];
    says(&told).await;

    // Only the action of a button in the panel can close it here.
    hand.click("1", "Show").await;
    hand.focused("field").await;
    hand.click("1", "Done").await;
    gone(&hand, "Card").await;
    hand.focused("Show").await;
    told.extend([OPENED, CLOSED]);
    says(&told).await;

    // Escape closes it, and what had the focus gets it back.
    hand.click("1", "Show").await;
    hand.focused("field").await;
    hand.key("Escape").await;
    gone(&hand, "Card").await;
    hand.focused("Show").await;
    told.extend([OPENED, CLOSED]);
    says(&told).await;

    // So does a press outside, which reaches its own target. The source is outside too.
    hand.key("space").await;
    hand.focused("field").await;
    hand.click("1", "Other 0").await;
    hand.shows("Other 1").await;
    gone(&hand, "Card").await;
    hand.focused("Other 1").await;
    hand.click("1", "Show").await;
    hand.shows("Card").await;
    hand.click("1", "Row 9").await;
    gone(&hand, "Card").await;
    told.extend([OPENED, CLOSED, OPENED, CLOSED]);
    says(&told).await;

    // A panel closes as its source leaves the view, and one whose source is not in view closes.
    hand.click("1", "Show").await;
    hand.shows("Card").await;
    list.set_value(0.);
    gone(&hand, "Card").await;
    told.extend([OPENED, CLOSED]);
    says(&told).await;
    list.set_value(list.upper());
    paints(&hand).await;
    hand.click("1", "Hidden").await;
    told.extend([OPENED, CLOSED]);
    says(&told).await;
    assert!(at(&hand, "Card").is_none());
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn actions_open_move_and_close_a_panel_beside_a_deep_row() {
    let name = "actions_open_move_and_close_a_panel_beside_a_deep_row";
    run(name, DEEP, act_on_a_deep_row());
}

/// Popovers of actions among those of buttons.
const MIXED: &str = r#"component App:
  state said = ""
  action alone:
    showPopover("middle")
  action open:
    showPopover("menu", source="words")
  action inner:
    showPopover("inner", source="more")
  action told(name: string, e: ToggleEvent):
    said = said + ", " + name + " " + e.newState
  view:
    column width=600 height=440 gap=8 align-items="flex-start":
      row gap=8:
        button "Alone" press=alone
        button "Open" press=open
        button "Only" popovertarget="outer" popovertargetaction="show"
        button "Same" popovertarget="outer" popovertargetaction="show"
        button "Toggle" popovertarget="outer" popovertargetaction="toggle"
        button "Menus" popovertarget="menu" popovertargetaction="toggle"
        button "Plain" popovertarget="menu"
      text "Words" id="words" height=30
      text `Said${said}`
      column id="middle" popover="auto" toggle=told("middle") width=200 height=100:
        text "In the middle"
      column id="menu" popover="auto" role="menu" toggle=told("menu") width=120:
        button "First" role="menuitem"
        button "Second" role="menuitem"
      column id="outer" popover="auto" toggle=told("outer") width=300 height=150:
        text "Outer"
        button "More" id="more" press=inner
        column id="inner" popover="auto" toggle=told("inner") width=100 height=40:
          text "Inner"
"#;

async fn mix_actions_and_buttons() {
    let hand = Hand::opened("Alone").await;
    let mut told = String::new();
    let mut says = async |events: &str| {
        told.push_str(events);
        self::says(&hand, &told).await;
    };
    // Without a source, the panel stands in the middle of the window's content.
    hand.click("1", "Alone").await;
    let content = hand.0.child().unwrap();
    let [x, y, w, h] = layers::bounds(&content, &hand.0).unwrap();
    stands(&hand, "In the middle", |[px, py, pw, ph]| {
        let near = |a: i32, b: i32| (a - b).abs() <= 1;
        near(px, x + (w - pw) / 2) && near(py, y + (h - ph) / 2)
    })
    .await;
    // No field in it asks for the focus, so the button keeps it.
    hand.focused("Alone").await;
    hand.click("1", "In the middle").await;
    says(", middle open").await;

    // A menu takes the keys, and the button of the action gets the focus back.
    hand.click("1", "Open").await;
    hand.focused("First").await;
    gone(&hand, "In the middle").await;
    says(", middle closed, menu open").await;
    let ([x, y, _, h], [px, py, ..]) = (
        at(&hand, "Words").unwrap(),
        layers::bounds(&labelled(hand.0.upcast_ref(), "First").unwrap(), &hand.0).unwrap(),
    );
    assert!(px >= x && py >= y + 30, "{px},{py} below {x},{y} {h}");
    hand.key("Down").await;
    hand.focused("Second").await;
    hand.key("Escape").await;
    hand.focused("Open").await;
    says(", menu closed").await;

    // `show` opens a popover and leaves an open one alone, from any button that names it.
    for button in ["Only", "Only", "Same"] {
        hand.click("1", button).await;
        hand.shows("Outer").await;
    }
    says(", outer open").await;

    // An action in a panel opens another beside it. The inner one closes first, and the outer
    // one stays.
    hand.click("1", "More").await;
    hand.shows("Inner").await;
    says(", inner open").await;
    hand.key("Escape").await;
    gone(&hand, "Inner").await;
    says(", inner closed").await;
    assert!(labelled(hand.0.upcast_ref(), "Outer").is_some());
    hand.click("1", "More").await;
    hand.shows("Inner").await;
    says(", inner open").await;
    hand.click("1", "Words").await;
    gone(&hand, "Outer").await;
    gone(&hand, "Inner").await;
    says(", inner closed, outer closed").await;

    hand.click("1", "Toggle").await;
    hand.shows("Outer").await;
    hand.click("1", "Toggle").await;
    gone(&hand, "Outer").await;
    says(", outer open, outer closed").await;

    // `toggle` closes what another button or an action opened, with one press.
    hand.click("1", "Only").await;
    hand.shows("Outer").await;
    hand.click("1", "Toggle").await;
    gone(&hand, "Outer").await;
    says(", outer open, outer closed").await;
    for button in ["Menus", "Plain"] {
        hand.click("1", "Open").await;
        hand.focused("First").await;
        hand.click("1", button).await;
        gone(&hand, "First").await;
        says(", menu open, menu closed").await;
    }
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn popovers_of_actions_and_of_buttons_share_one_stack() {
    let name = "popovers_of_actions_and_of_buttons_share_one_stack";
    run(name, MIXED, mix_actions_and_buttons());
}

/// The cases that Chromium and the Windows host run too, for one kind of popover.
const BUTTONS: &str = include_str!("../../tests/popover-buttons/app.contract");

fn buttons(kind: &str) -> String {
    match kind {
        "menu" => BUTTONS.replace("popover=\"auto\"", "popover=\"auto\" role=\"menu\""),
        kind => BUTTONS.replace("\"auto\"", &format!("\"{kind}\"")),
    }
}

/// Click a button, and wait until the app has answered the click. A press of `Mark` follows it to
/// the app without the pointer, which would close what it is outside of.
async fn click_and_mark(hand: &Hand, name: &str) {
    let button = |name| {
        let label = labelled(hand.0.upcast_ref(), name).unwrap();
        label.ancestor(Button::static_type()).unwrap()
    };
    let pressed = button(name).downcast::<Button>().unwrap();
    let heard = Rc::new(Cell::new(false));
    let hears = heard.clone();
    let watch = pressed.connect_clicked(move |_| hears.set(true));
    hand.click("1", name).await;
    hand.eventually(|_| heard.get()).await;
    pressed.disconnect(watch);
    native::press(&button("Mark"));
}

async fn press_the_buttons(kind: &'static str) {
    let hand = Hand::opened("First").await;
    let mut told = String::new();
    let cases = include_str!("../../tests/popover-buttons/cases.tsv").lines();
    for case in cases.filter(|line| !line.starts_with('#')) {
        let [kinds, presses, heard] = case.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{case}");
        };
        if !kinds.split(' ').any(|k| k == kind) {
            continue;
        }
        println!("{kind}: {presses}");
        let mut open = false;
        for (name, event) in presses.split(' ').zip(heard.split(' ')) {
            if event == "-" {
                click_and_mark(&hand, name).await;
                told.push_str(" mark");
            } else {
                hand.click("1", name).await;
                told = format!("{told} {event}");
                open = event == "open";
            }
            says(&hand, &told).await;
            let shown = labelled(hand.0.upcast_ref(), "Inner").is_some();
            assert_eq!(shown, open, "{presses}, {name}");
            // Each button that can open it says whether it is open.
            for button in ["First", "Second", "Show", "Toggle"] {
                let says = labelled(hand.0.upcast_ref(), button).unwrap();
                let button = says.ancestor(Button::static_type()).unwrap();
                let state = gtk4::AccessibleState::Expanded;
                assert!(gtk4::test_accessible_has_state(&button, state));
                let expanded = expands(button.upcast_ref());
                assert_eq!(expanded, open, "{presses}, {name}: {button:?}");
            }
            // The button that closed it keeps the focus. Only a closing from inside moves it.
            if event == "closed" && name != "Inner" {
                hand.focused(name).await;
            }
        }
        if open {
            hand.click("1", "Hide").await;
            told.push_str(" closed");
            says(&hand, &told).await;
        }
    }
    assert!(!told.is_empty());
    hand.0.close();
}

/// A manual panel stays open beside the menu that its button closes.
const INSIDE: &str = r#"component App:
  state said = ""
  action told(e: ToggleEvent):
    said = said + " " + e.newState
  view:
    column width=600 height=400 align-items="flex-start":
      row gap=8:
        button "Tools" popovertarget="tools"
        button "Menu" popovertarget="menu"
      text "There" anchor-name="--there"
      text `Said${said}`
      column id="tools" popover="manual" position-anchor="--there" position-area="right span-bottom" padding=8:
        button "Inside" popovertarget="menu"
      column id="menu" popover="auto" role="menu" toggle=told width=120 position-area="right span-bottom":
        button "Item" role="menuitem"
"#;

async fn close_a_menu_from_a_panel() {
    let hand = Hand::opened("Tools").await;
    hand.click("1", "Tools").await;
    hand.shows("Inside").await;
    hand.click("1", "Menu").await;
    hand.focused("Item").await;
    says(&hand, " open").await;
    hand.click("1", "Inside").await;
    says(&hand, " open closed").await;
    gone(&hand, "Item").await;
    hand.focused("Inside").await;
    // With the focus in the menu, Escape gives it back to the button that opened the menu.
    hand.click("1", "Menu").await;
    hand.focused("Item").await;
    hand.key("Escape").await;
    gone(&hand, "Item").await;
    hand.focused("Menu").await;
    hand.0.close();
}

const DOWN: &str = r#"component App:
  state said = ""
  action show:
    showPopover("card", source="here")
  action told(e: ToggleEvent):
    said = said + " " + e.newState
  view:
    column width=600 height=400 align-items="flex-start":
      box id="here" pointerdown=show width=200 height=60:
        text "Down"
      box contextmenu=show width=200 height=60:
        text "Ask"
      text `Said${said}`
      column id="card" popover="auto" toggle=told position-area="right" width=120 height=60:
        text "Card"
"#;

/// The release of the press that opened a panel is outside it. Chromium closes the panel then, and
/// keeps one that a secondary press opened.
async fn open_by_a_press() {
    let hand = Hand::opened("Down").await;
    let widget = |text: &str| labelled(hand.0.upcast_ref(), text).unwrap();
    hand.over(&widget("Down"), 0.5, &["mousedown", "1"]).await;
    says(&hand, " open").await;
    hand.shows("Card").await;
    hand.run(&["mouseup", "1"]).await;
    says(&hand, " open closed").await;
    gone(&hand, "Card").await;
    hand.over(&widget("Ask"), 0.5, &["mousedown", "3"]).await;
    hand.shows("Card").await;
    hand.run(&["mouseup", "3"]).await;
    hand.click("1", "Card").await;
    paints(&hand).await;
    says(&hand, " open closed open").await;
    hand.click("1", "Ask").await;
    says(&hand, " open closed open closed").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_panel_that_a_press_opened_closes_as_the_press_ends() {
    let name = "a_panel_that_a_press_opened_closes_as_the_press_ends";
    run(name, DOWN, open_by_a_press());
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_button_in_a_panel_that_closes_a_menu_keeps_the_focus() {
    let name = "a_button_in_a_panel_that_closes_a_menu_keeps_the_focus";
    run(name, INSIDE, close_a_menu_from_a_panel());
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_button_toggles_an_automatic_panel_that_another_opened() {
    let name = "a_button_toggles_an_automatic_panel_that_another_opened";
    run(name, &buttons("auto"), press_the_buttons("auto"));
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_button_toggles_a_manual_panel_that_another_opened() {
    let name = "a_button_toggles_a_manual_panel_that_another_opened";
    run(name, &buttons("manual"), press_the_buttons("manual"));
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_button_toggles_a_menu_that_another_opened() {
    let name = "a_button_toggles_a_menu_that_another_opened";
    run(name, &buttons("menu"), press_the_buttons("menu"));
}

/// The page that the window shows next already has what `toggle` changed, whatever opened or
/// closed the popover.
#[test]
fn toggle_is_heard_before_the_next_frame() {
    let source = r#"component App:
  state now = "closed"
  action told(e: ToggleEvent):
    now = e.newState
  view:
    column width=300 height=300:
      button "Open" popovertarget="menu" testId="open"
      row contextPopover="menu" testId="row":
        text "Words"
      text now testId="now"
      column id="menu" popover="auto" role="menu" toggle=told:
        button "Act" role="menuitem"
"#;
    let plan = contract::compile(source).unwrap();
    let mut host: crate::Host =
        crate::Host::boot_product(plan, "/", (), (), (360, 400), api::desktop_links()).unwrap();
    host.frame().unwrap();
    let [open, row] = ["open", "row"].map(|id| host.find(id).unwrap());
    let now = |host: &crate::Host| host.text("now").unwrap();
    host.press(open).unwrap();
    assert_eq!(now(&host), "open");
    host.frame().unwrap();
    backend::Backend::input(&mut host, Action::Dismiss(0, 0, 0)).unwrap();
    assert_eq!(now(&host), "closed");
    host.frame().unwrap();
    // The Back button of the window and Alt with the left arrow close it too.
    host.press(open).unwrap();
    host.frame().unwrap();
    backend::Backend::input(&mut host, Action::Back(0)).unwrap();
    assert_eq!(now(&host), "closed");
    host.frame().unwrap();
    let ask = crate::host::shortcut::Ask::at([40, 50, 0, 0]);
    host.ask_context(row, &ask).unwrap();
    assert_eq!(now(&host), "open");
}

fn boot(source: &str) -> crate::Host {
    let plan = contract::compile(source).unwrap();
    crate::Host::boot_product(plan, "/", (), (), (360, 400), api::desktop_links()).unwrap()
}

/// As in a browser, a button that toggles an open popover closes it, whatever opened it.
#[test]
fn a_toggle_closes_what_another_opened() {
    let source = r#"component App:
  state said = ""
  action show:
    showPopover("card", source="row")
  action told(e: ToggleEvent):
    said = said + " " + e.newState
  view:
    column width=300 height=300:
      row id="row":
        button "Show" press=show testId="action"
        button "Only" popovertarget="card" popovertargetaction="show" testId="only"
      button "Toggle" popovertarget="card" popovertargetaction="toggle" testId="toggle"
      button "Plain" popovertarget="card" testId="plain"
      text said testId="said"
      column id="card" popover="KIND" toggle=told:
        text "Card"
"#;
    for kind in ["manual", "auto"] {
        for (opens, closes) in [
            ("action", "toggle"),
            ("action", "plain"),
            ("only", "toggle"),
        ] {
            let mut host = boot(&source.replace("KIND", kind));
            for button in [opens, closes] {
                host.frame().unwrap();
                host.press(host.find(button).unwrap()).unwrap();
            }
            host.frame().unwrap();
            let said = host.text("said").unwrap();
            assert_eq!(said, " open closed", "{kind}: {opens}, {closes}");
        }
    }
}

/// The build cannot read a computed name, so the window refuses what the build refuses by name.
#[test]
fn a_computed_name_opens_no_hint_and_no_dialog() {
    let source = r#"component App:
  action show(name: string):
    showPopover(name)
  view:
    column width=300 height=300:
      button "Help" interestfor="tip"
      for name in ["panel", "menu", "tip", "box"] key=name:
        button name press=show(name) testId=`ask-${name}`
      column id="panel" popover="auto":
        text "Panel"
      column id="menu" popover="auto" role="menu":
        button "Act" role="menuitem"
      column id="tip" ATTRIBUTES:
        text "Tip"
      dialog id="box" popover="auto" aria-label="Box":
        text "Box"
"#;
    for hint in [r#"popover="hint""#, r#"popover="hint" role="tooltip""#] {
        let mut host = boot(&source.replace("ATTRIBUTES", hint));
        let mut open = |name: &str| {
            host.frame().unwrap();
            let ask = host.find(&format!("ask-{name}")).unwrap();
            host.press(ask).unwrap();
            host.frame().unwrap();
            !host.menus.stack.is_empty()
        };
        for (name, opens) in [
            ("tip", false),
            ("box", false),
            ("panel", true),
            ("menu", true),
        ] {
            assert_eq!(open(name), opens, "{hint}: {name}");
        }
    }
}
