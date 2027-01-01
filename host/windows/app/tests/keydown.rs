//! `keydown` without a window (LLP 1271.002 D6).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{Display, Held, Input::*};
use exact_windows_app::Standard;
use support::*;

const NONE: Held = Held::NONE;
const SHIFT: Held = Held {
    shift: true,
    ..NONE
};

const PAGE: &str = r##"component App:
  state log = ""
  state on = true
  action outer(k: string, e: KeyboardEvent):
    log = `${log}${k}${e.shiftKey ? "+shift" : ""}${e.ctrlKey ? "+ctrl" : ""}${e.repeat ? "+repeat" : ""} `
  action field(k: string):
    log = `${log}field:${k} `
    if k == "Escape":
      preventDefault()
  action keep(k: string):
    if k == "Enter":
      log = `${log}kept `
      preventDefault()
  action press:
    log = `${log}press `
  action short:
    log = `${log}shortcut `
  view:
    column keydown=outer:
      button "Plain" testId="plain" press=press
      button "Kept" testId="kept" keydown=keep press=press
      button "Short" aria-keyshortcuts="K" press=short
      input keydown=field testId="name" aria-label="Name"
      text log testId="log"
"##;

fn log(display: &Display<Standard>) -> String {
    let log = display.host.text("log").unwrap_or_default();
    log.trim_end().to_owned()
}

fn focused(id: &str) -> Display<Standard> {
    let mut display = open(PAGE);
    let node = display.host.find(id).unwrap();
    display.host.set_focus(Some(node));
    show(&mut display);
    display
}

#[test]
fn seeded_the_page_hears_each_key_as_the_web_names_it() {
    let mut display = open(PAGE);
    for input in [
        Typed('a', NONE, false),
        Typed('A', SHIFT, false),
        Typed('é', NONE, true),
        Stroke("ArrowDown", NONE, false),
        Stroke(
            "s",
            Held {
                control: true,
                ..NONE
            },
            false,
        ),
    ] {
        send(&mut display, input);
    }
    assert_eq!(log(&display), "a A+shift é+repeat ArrowDown s+ctrl");
}

#[test]
fn seeded_an_action_can_keep_a_key_from_its_button() {
    for (id, expected) in [("plain", "Enter press"), ("kept", "kept Enter")] {
        let mut display = focused(id);
        send(&mut display, Stroke("Enter", NONE, false));
        assert_eq!(log(&display), expected);
    }
}

#[test]
fn seeded_a_shortcut_takes_its_key_before_the_page() {
    let mut display = open(PAGE);
    send(&mut display, Typed('k', NONE, false));
    assert_eq!(log(&display), "shortcut");
}

#[test]
fn seeded_a_page_behind_a_dialog_hears_nothing() {
    let source = r#"component App:
  state log = ""
  action page(k: string):
    log = `${log}page:${k} `
  action inside(k: string):
    log = `${log}dialog:${k} `
  action ask:
    showModal("ask")
  view:
    column keydown=page:
      button "Ask" testId="open" press=ask
      text log testId="log"
      dialog id="ask" aria-label="Ask" keydown=inside:
        button "Yes"
"#;
    let mut display = open(source);
    send(&mut display, Typed('a', NONE, false));
    click(&mut display, "open");
    send(&mut display, Typed('b', NONE, false));
    assert_eq!(log(&display), "page:a dialog:b");
}

#[test]
fn stopping_a_key_keeps_the_default_button_press() {
    let mut display = open(&PAGE.replace("preventDefault()", "stopPropagation()"));
    let kept = display.host.find("kept").unwrap();
    display.host.set_focus(Some(kept));
    show(&mut display);
    send(&mut display, Stroke("Enter", NONE, false));
    assert_eq!(log(&display), "kept press");
}

#[test]
fn key_facts_follow_the_focused_button_through_bubbling() {
    let mut display = open(
        r#"component App:
  state log = ""
  action keep(key: string):
    if key == "Enter":
      preventDefault()
  action hear(key: string, e: KeyboardEvent):
    log = `${log}${e.target}:${e.defaultPrevented} `
  view:
    column keydown=hear:
      button "Save" id="save" testId="save" keydown=keep
      text log testId="log"
"#,
    );
    display.host.set_focus(display.host.find("save"));
    for key in ["Enter", "ArrowDown"] {
        send(&mut display, Stroke(key, NONE, false));
    }
    assert_eq!(log(&display), "save:true save:false");
}

#[test]
fn a_key_keeps_the_order_of_its_commands_beside_a_picker() {
    let mut display = open(
        r#"component App:
  action pick:
    showPicker("docs")
  action hear(k: string):
    focus()
    hideWindow()
  view:
    column keydown=hear:
      button -exact-menu="status" aria-label="Import" press=pick:
        image "symbol:star"
      button "Import" testId="import" press=pick
      input id="docs" type="file" display="none" aria-label="Document"
"#,
    );
    for pressed in [false, true] {
        if pressed {
            click(&mut display, "import");
            assert!(display.host.take_file().is_some());
        }
        display.host.take_window();
        send(&mut display, Typed('h', NONE, false));
        assert_eq!(display.host.take_window(), Some(false), "{pressed}");
    }
}

/// `keyup` (LLP 1271.002 D6). The window names the physical key of each press and release.
mod releases {
    use super::*;
    use exact_linux::keymap::Value::{Character, Name};
    use exact_windows::key_code;

    const A: u16 = 0x41;
    const B: u16 = 0x42;
    const ENTER: u16 = 0x0d;

    const PAGE: &str = r##"component App:
  state log = ""
  action hear(at: string, k: string, e: KeyboardEvent):
    log = `${log}${at}:${k}${e.shiftKey ? "+shift" : ""}${e.ctrlKey ? "+ctrl" : ""}${e.repeat ? "+repeat" : ""}@${e.target} `
  action ask:
    showModal("ask")
  action close:
    log = `${log}closed `
  view:
    column keydown=hear("page") keyup=hear("PAGE"):
      button "One" id="one" testId="one" keydown=hear("one") keyup=hear("ONE")
      button "Two" id="two" testId="two" keydown=hear("two") keyup=hear("TWO")
      button "Ask" id="ask-me" testId="ask-me" press=ask
      button "Short" aria-keyshortcuts="K" press=close
      text log testId="log"
      dialog id="ask" aria-label="Ask" keydown=hear("dialog") keyup=hear("DIALOG"):
        text "Sure?"
"##;

    fn down(display: &mut Display<Standard>, input: exact_windows::Input, code: u16) {
        let message = display.targets().capture(input).with_key(code);
        assert!(display.deliver(message, |frame, _| Ok(frame)).unwrap());
    }

    fn focus(display: &mut Display<Standard>, id: &str) {
        let node = display.host.find(id).unwrap();
        display.host.set_focus(Some(node));
        show(display);
    }

    /// What the page heard since the last call.
    fn heard(display: &Display<Standard>, before: &mut String) -> String {
        let all = log(display);
        let new = all[before.len()..].trim().to_owned();
        *before = all;
        new
    }

    #[test]
    fn a_release_follows_its_press_with_the_record_of_that_moment() {
        let mut display = open(PAGE);
        down(&mut display, Typed('A', SHIFT, false), A);
        down(&mut display, Typed('A', SHIFT, true), A);
        send(&mut display, Release(A, Some(Character('a')), NONE));
        assert_eq!(log(&display), "page:A+shift@ page:A+shift+repeat@ PAGE:a@");
        // A second release, and one of a key that no action heard, say nothing.
        send(&mut display, Release(A, Some(Character('a')), NONE));
        send(&mut display, Release(B, Some(Character('b')), NONE));
        assert_eq!(log(&display), "page:A+shift@ page:A+shift+repeat@ PAGE:a@");
    }

    /// A chord with Alt has no name as the key comes up.
    #[test]
    fn a_release_without_a_name_has_that_of_its_press() {
        let mut display = open(PAGE);
        down(&mut display, Stroke("Enter", NONE, false), ENTER);
        send(&mut display, Release(ENTER, None, SHIFT));
        assert_eq!(log(&display), "page:Enter@ PAGE:Enter+shift@");
    }

    #[test]
    fn the_element_that_heard_the_press_hears_the_release() {
        let mut display = open(PAGE);
        let mut before = String::new();
        focus(&mut display, "one");
        down(&mut display, Typed('a', NONE, false), A);
        assert_eq!(heard(&display, &mut before), "one:a@one page:a@one");
        focus(&mut display, "two");
        send(&mut display, Release(A, Some(Character('a')), NONE));
        assert_eq!(heard(&display, &mut before), "ONE:a@one PAGE:a@one");
        // A repeat that reaches another element first ends the press at the earlier one.
        down(&mut display, Typed('a', NONE, false), A);
        focus(&mut display, "one");
        heard(&display, &mut before);
        down(&mut display, Typed('a', NONE, true), A);
        assert_eq!(
            heard(&display, &mut before),
            "TWO:a@two PAGE:a@two one:a+repeat@one page:a+repeat@one"
        );
        send(&mut display, Release(A, Some(Character('a')), NONE));
        assert_eq!(heard(&display, &mut before), "ONE:a@one PAGE:a@one");
    }

    #[test]
    fn keys_that_are_down_together_come_up_each_for_itself() {
        let mut display = open(PAGE);
        down(&mut display, Typed('a', NONE, false), A);
        down(&mut display, Typed('b', NONE, false), B);
        send(&mut display, Release(A, Some(Character('a')), NONE));
        send(&mut display, Release(B, Some(Character('b')), NONE));
        assert_eq!(log(&display), "page:a@ page:b@ PAGE:a@ PAGE:b@");
    }

    /// Num Lock or Shift turns the 7 of the keypad into Home while it is down.
    #[test]
    fn a_keypad_key_that_changes_its_name_comes_up() {
        // The keypad's 7 has the scan code of Home without the bit of an extended key.
        const SEVEN: isize = 1 | 0x47 << 16;
        const UP: isize = 3 << 30;
        const EXTENDED: isize = 1 << 24;
        let (numpad7, home) = (0x67, 0x24);
        let mut display = open(PAGE);
        down(
            &mut display,
            Typed('7', NONE, false),
            key_code(numpad7, SEVEN),
        );
        let other = key_code(home, SEVEN | EXTENDED | UP);
        send(&mut display, Release(other, Some(Name("Home")), NONE));
        assert_eq!(log(&display), "page:7@");
        let same = key_code(home, SEVEN | UP);
        send(&mut display, Release(same, Some(Name("Home")), NONE));
        assert_eq!(log(&display), "page:7@ PAGE:Home@");
    }

    /// A program that sends keys can leave out the scan code.
    #[test]
    fn keys_without_a_scan_code_come_up_each_for_itself() {
        let mut display = open(PAGE);
        down(&mut display, Typed('a', NONE, false), key_code(0x41, 1));
        down(&mut display, Typed('b', NONE, false), key_code(0x42, 1));
        let up = |key| key_code(key, 0xc000_0001);
        send(&mut display, Release(up(0x41), Some(Character('a')), NONE));
        send(&mut display, Release(up(0x42), Some(Character('b')), NONE));
        assert_eq!(log(&display), "page:a@ page:b@ PAGE:a@ PAGE:b@");
    }

    /// A release that a repeat sends can open a dialog or close the window.
    #[test]
    fn a_repeat_goes_where_the_release_before_it_leads() {
        let source = r#"component App:
  state log = ""
  action hear(at: string, k: string, e: KeyboardEvent):
    log = `${log}${at}:${k}@${e.target} `
  action ask(k: string):
    showModal("ask")
  action leave(k: string):
    close()
  view:
    column keydown=hear("page"):
      button "Ask" testId="ask-me" keyup=ask
      button "Leave" testId="leave" keyup=leave
      button "Two" id="two" testId="two" keyup=hear("TWO")
      text log testId="log"
      dialog id="ask" aria-label="Ask" keydown=hear("dialog") keyup=hear("DIALOG"):
        text "Sure?"
"#;
        let mut display = open(source);
        focus(&mut display, "ask-me");
        down(&mut display, Typed('a', NONE, false), A);
        focus(&mut display, "two");
        let mut before = log(&display);
        down(&mut display, Typed('a', NONE, true), A);
        send(&mut display, Release(A, Some(Character('a')), NONE));
        assert_eq!(heard(&display, &mut before), "dialog:a@ DIALOG:a@");

        let mut display = open(source);
        focus(&mut display, "leave");
        down(&mut display, Typed('a', NONE, false), A);
        focus(&mut display, "two");
        let before = log(&display);
        let repeat = Typed('a', NONE, true);
        let message = display.targets().capture(repeat).with_key(A);
        assert!(!display.deliver(message, |frame, _| Ok(frame)).unwrap());
        assert_eq!(log(&display), before);
    }

    /// As in a browser, no action hears the release of a key that came up elsewhere.
    #[test]
    fn a_window_that_loses_the_keyboard_sends_no_release() {
        let mut display = open(PAGE);
        down(&mut display, Typed('a', NONE, false), A);
        send(&mut display, KeysLeft);
        send(&mut display, Release(A, Some(Character('a')), NONE));
        assert_eq!(log(&display), "page:a@");
        down(&mut display, Typed('b', NONE, false), B);
        send(&mut display, Release(B, Some(Character('b')), NONE));
        assert_eq!(log(&display), "page:a@ page:b@ PAGE:b@");
    }

    /// A menu of the system takes the release of the key that opened it.
    #[test]
    fn a_press_after_a_lost_release_is_a_press_of_its_own() {
        let mut display = open(PAGE);
        focus(&mut display, "one");
        down(&mut display, Typed('a', NONE, false), A);
        focus(&mut display, "two");
        let mut before = log(&display);
        down(&mut display, Typed('a', NONE, false), A);
        send(&mut display, Release(A, Some(Character('a')), NONE));
        assert_eq!(
            heard(&display, &mut before),
            "two:a@two page:a@two TWO:a@two PAGE:a@two"
        );
    }

    #[test]
    fn the_button_that_opens_a_dialog_hears_its_key_come_up() {
        let mut display = open(PAGE);
        let mut before = String::new();
        focus(&mut display, "ask-me");
        down(&mut display, Stroke("Enter", NONE, false), ENTER);
        send(&mut display, Release(ENTER, Some(Name("Enter")), NONE));
        let log = heard(&display, &mut before);
        assert_eq!(log, "page:Enter@ask-me PAGE:Enter@ask-me");
        // The dialog has the keys now, and the page behind it does not hear them.
        down(&mut display, Typed('a', NONE, false), A);
        send(&mut display, Release(A, Some(Character('a')), NONE));
        assert_eq!(heard(&display, &mut before), "dialog:a@ DIALOG:a@");
    }

    #[test]
    fn a_shortcut_keeps_both_halves_of_its_key() {
        let mut display = open(PAGE);
        down(&mut display, Typed('k', NONE, false), 0x4b);
        send(&mut display, Release(0x4b, Some(Character('k')), NONE));
        assert_eq!(log(&display), "closed");
    }

    #[test]
    fn a_page_does_not_hear_the_keys_of_the_page_before() {
        let source = r#"routes nav:
  home "/":
    next "/next"
component App:
  state log = ""
  action press(k: string):
    if k == "a":
      nav = push(nav, "/next")
  action release(k: string):
    log = `${log}${k} `
  view:
    main navigationBack="back" keydown=press keyup=release width="100%" height="100%":
      for entry in stack(nav) key=entry.id:
        column navigationKey=`${entry.id}` navigationBar="none" position="absolute" inset=0:
          text entry.name testId=entry.name
          text log testId=`log-${entry.name}`
"#;
        let mut display = open(source);
        down(&mut display, Typed('a', NONE, false), A);
        assert!(display.host.find("next").is_some());
        send(&mut display, Release(A, Some(Character('a')), NONE));
        down(&mut display, Typed('b', NONE, false), B);
        send(&mut display, Release(B, Some(Character('b')), NONE));
        assert_eq!(display.host.text("log-next").as_deref(), Some("b "));
    }

    /// A screen reader sets the value, and the window sends the arrow keys for it.
    #[test]
    fn a_key_that_assistive_technology_asks_for_comes_up_too() {
        let source = r#"component App:
  state boxes = 2
  state log = ""
  action adjust(k: string):
    boxes = boxes + (k == "ArrowUp" ? 1 : -1)
  action up(k: string):
    log = `${log}${k}:${boxes} `
  view:
    column:
      column role="spinbutton" testId="boxes" tabindex=0 keydown=adjust keyup=up aria-label="Boxes" aria-valuenow=boxes:
        text `${boxes}`
      text log testId="log"
"#;
        let mut display = open(source);
        let boxes = display.host.find("boxes").unwrap();
        display.host.spin(boxes, 4.).unwrap();
        show(&mut display);
        assert_eq!(log(&display), "ArrowUp:3 ArrowUp:4");
    }
}
