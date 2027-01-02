//! What the page hears around a field: the focus that enters and leaves, and keys before the field.
use super::*;
use exact_linux::keymap::Value::{self as Key, Character, Name};
use exact_windows::field::Offered;
use std::sync::mpsc;

impl Window {
    /// Offer a key of the focused field, as the window does before its editor takes it.
    fn offer(&mut self, key: Key, held: Held) -> Offered {
        let (tell, told) = mpsc::channel();
        let field = self.active().face.field;
        let message =
            (self.display.targets()).field_offer(field, key, held, false, move |offered| {
                tell.send(offered).unwrap();
            });
        self.deliver(message);
        assert!(told.try_recv().is_err(), "the answer waits for the frame");
        self.display.answer_key();
        let offered = told.recv().unwrap();
        assert!(told.try_recv().is_err(), "one key has one answer");
        offered
    }

    /// The key that the editor left after the page heard it.
    fn left(&mut self, name: &'static str, held: Held) {
        let field = self.active().face.field;
        let message = self.display.targets().field_left(field, name, held, false);
        self.deliver(message);
    }

    /// The key that the editor left and no action has heard.
    fn unheard(&mut self, name: &'static str, held: Held) {
        let field = self.active().face.field;
        let message = self.display.targets().field_key(field, name, held, false);
        self.deliver(message);
    }

    fn log(&mut self) -> String {
        self.send(Input::Expose);
        let log = self.display.host.text("log").unwrap_or_default();
        log.trim().to_owned()
    }
}

#[test]
fn a_group_hears_the_focus_enter_move_inside_and_leave() {
    let mut window = Window::open(
        r#"component App:
  state log = ""
  action on(what: string, e: FocusEvent):
    log = `${log}${what}:${e.target}/${e.relatedTarget ?? "-"} `
  view:
    column width=300 focusin=on("page+") focusout=on("page-"):
      column focusin=on("+") focusout=on("-"):
        input id="a" testId="a" focus=on("focus") blur=on("blur") aria-label="A" width=200 height=32
        input id="b" testId="b" aria-label="B" width=200 height=32
      input id="c" testId="c" aria-label="C" width=200 height=32
      text log testId="log"
"#,
    );
    let mut before = String::new();
    let mut heard = |window: &mut Window| {
        let log = window.log();
        let new = log[before.len()..].trim().to_owned();
        before = log;
        new
    };
    window.click("a");
    assert_eq!(heard(&mut window), "focus:a/- +:a/- page+:a/-");
    window.click("b");
    assert_eq!(
        heard(&mut window),
        "blur:a/b -:a/b page-:a/b +:b/a page+:b/a"
    );
    window.click("c");
    assert_eq!(heard(&mut window), "-:b/c page-:b/c page+:c/b");
    // The page keeps its focus while another window has the keyboard, and hears both changes.
    window.display.follow_keyboard(false);
    assert_eq!(heard(&mut window), "page-:c/-");
    window.display.follow_keyboard(true);
    assert_eq!(heard(&mut window), "page+:c/-");
}

/// A group whose `keycapture` keeps some keys from its field.
const CAPTURE: &str = r#"component App:
  state log = ""
  state name = ""
  action capture(k: string, e: KeyboardEvent):
    log = `${log}capture:${k} `
    if k == "x" || k == "Enter":
      preventDefault()
  action down(k: string):
    log = `${log}down:${k} `
  action move(k: string):
    if k == "m":
      focus("other")
  action save:
    log = `${log}saved `
  action type(v: string):
    name = v
  view:
    column width=300:
      column keycapture=capture keydown=down:
        input value=name input=type testId="name" aria-label="Name" width=200 height=32
        input type="password" testId="secret" aria-label="Secret" width=200 height=32
      column keycapture=move:
        input id="mover" testId="mover" aria-label="Mover" width=200 height=32
      input id="other" testId="other" aria-label="Other" width=200 height=32
      button "Save" aria-keyshortcuts="Control+S" press=save
      text log testId="log"
"#;

#[test]
fn a_captured_key_does_not_reach_the_field() {
    let mut window = Window::open(CAPTURE);
    window.click("name");
    assert!(window.active().captures);
    let bare = Held::default();
    // The page hears each key once, outside in and then outward, and keeps the ones it prevents.
    assert_eq!(window.offer(Character('a'), bare), Offered::Heard);
    assert_eq!(window.offer(Character('x'), bare), Offered::Taken);
    assert_eq!(window.offer(Name("Enter"), bare), Offered::Taken);
    assert_eq!(
        window.log(),
        "capture:a down:a capture:x down:x capture:Enter down:Enter"
    );
}

/// The page hears a key come up when it heard the key go down, here before the field and there
/// after the field left it.
#[test]
fn a_field_sends_the_release_of_each_key_that_the_page_heard() {
    const A: u16 = 0x41;
    const ESCAPE: u16 = 0x1b;
    let mut window = Window::open(
        r#"component App:
  state log = ""
  action hear(at: string, k: string, e: KeyboardEvent):
    log = `${log}${at}:${k}@${e.target} `
  view:
    column width=300 keydown=hear("down") keyup=hear("up"):
      column keycapture=hear("capture"):
        input id="first" testId="first" aria-label="First" width=200 height=32
      input id="second" testId="second" aria-label="Second" width=200 height=32
      text log testId="log"
"#,
    );
    let bare = Held::default();
    window.click("first");
    let field = window.active().face.field;
    let offer = (window.display.targets()).field_offer(field, Character('a'), bare, false, |_| {});
    window.deliver(offer.with_key(A));
    window.send(Input::Release(A, Some(Character('a')), bare));
    assert_eq!(window.log(), "capture:a@first down:a@first up:a@first");

    window.click("second");
    let field = window.active().face.field;
    let left = (window.display.targets()).field_key(field, "Escape", bare, false);
    window.deliver(left.with_key(ESCAPE));
    window.send(Input::Release(ESCAPE, Some(Name("Escape")), bare));
    // The field kept this letter, so the page hears nothing of it.
    window.send(Input::Release(A, Some(Character('a')), bare));
    let second = "down:Escape@second up:Escape@second";
    assert!(window.log().ends_with(&format!("up:a@first {second}")));

    // A modifier alone goes to the field and to the page around it.
    window.click("first");
    let field = window.active().face.field;
    let shift = Held {
        shift: true,
        ..bare
    };
    let alone = (window.display.targets()).field_key(field, "Shift", shift, false);
    window.deliver(alone.with_key(0x2a));
    window.send(Input::Release(0x2a, None, bare));
    let shift = "capture:Shift@first down:Shift@first up:Shift@first";
    assert!(window.log().ends_with(shift));
}

/// Each field that a held Tab leaves hears the key come up before the next one hears it go down.
#[test]
fn a_held_tab_comes_up_in_each_field_that_it_leaves() {
    const TAB: u16 = 0x09;
    let mut window = Window::open(
        r#"component App:
  state log = ""
  action hear(at: string, k: string, e: KeyboardEvent):
    log = `${log}${at}:${k}${e.repeat ? "+repeat" : ""}@${e.target} `
  view:
    column width=300 keydown=hear("down") keyup=hear("up"):
      input id="first" testId="first" aria-label="First" width=200 height=32
      input id="second" testId="second" aria-label="Second" width=200 height=32
      input id="third" testId="third" aria-label="Third" width=200 height=32
      text log testId="log"
"#,
    );
    window.click("first");
    for repeat in [false, true] {
        let field = window.active().face.field;
        let tab = (window.display.targets()).field_key(field, "Tab", Held::default(), repeat);
        window.deliver(tab.with_key(TAB));
    }
    let third = window.node("third");
    assert_eq!(window.display.host.focus(), Some(third));
    window.send(Input::Release(TAB, Some(Name("Tab")), Held::default()));
    assert_eq!(
        window.log(),
        "down:Tab@first up:Tab@first down:Tab+repeat@second up:Tab@second"
    );
}

#[test]
fn a_key_that_the_field_leaves_is_not_heard_again() {
    let mut window = Window::open(CAPTURE);
    window.click("name");
    let bare = Held::default();
    assert_eq!(window.offer(Name("Tab"), bare), Offered::Heard);
    window.left("Tab", bare);
    assert_eq!(window.log(), "capture:Tab down:Tab");
    // It still does what it does by itself.
    let secret = window.node("secret");
    assert_eq!(window.display.host.focus(), Some(secret));
}

/// A dialog whose field is inside a `keycapture`, beside a button with a hint.
const HINT: &str = r#"component App:
  state log = ""
  action capture(k: string):
    log = `${log}${k} `
  action act:
    log = ""
  view:
    column width=300:
      button "Ask" testId="ask" commandfor="box" command="show-modal" height=32
      text log testId="log"
      dialog id="box" aria-label="Box" keycapture=capture:
        input testId="note" aria-label="Note" width=200 height=32
        button "Inside" testId="inside" height=32 press=act interestfor="tip"
        text "About" id="tip" popover="hint"
"#;

impl Window {
    /// The page of [`HINT`] with the focus in its dialog's field.
    fn in_dialog() -> Self {
        let mut window = Self::open(HINT);
        window.click("ask");
        window.click("note");
        window
    }

    fn in_open_dialog(&self) -> bool {
        self.display.host.focused_field().is_some()
    }

    fn hint(&mut self, seconds: u64) -> bool {
        let now = std::time::Duration::from_secs(seconds);
        self.display.hint(now, true, true).is_some()
    }

    fn open_hint(&mut self) {
        let (x, y) = self.place("inside");
        self.send(Input::Move(x, y));
        assert!(!self.hint(1));
        assert!(self.hint(2));
    }
}

#[test]
fn an_escape_that_closes_an_open_hint_is_heard_by_no_action() {
    let mut window = Window::in_dialog();
    window.open_hint();
    let bare = Held::default();
    let (tell, told) = mpsc::channel();
    let field = window.active().face.field;
    let message = (window.display.targets()).field_offer(
        field,
        Name("Escape"),
        bare,
        false,
        move |offered| {
            let _ = tell.send(offered);
        },
    );
    window.deliver(message);
    assert_eq!(told.try_recv(), Ok(Offered::Unheard));
    window.unheard("Escape", bare);
    assert!(!window.hint(3));
    assert!(window.in_open_dialog());
    assert_eq!(window.log(), "");
}

/// The hint opens while the window waits for the page.
#[test]
fn an_escape_that_the_page_heard_closes_a_hint_before_the_dialog() {
    let mut window = Window::in_dialog();
    let bare = Held::default();
    assert_eq!(window.offer(Name("Escape"), bare), Offered::Heard);
    window.open_hint();
    window.left("Escape", bare);
    assert!(!window.hint(3));
    assert!(window.in_open_dialog());
    // The next one closes the dialog.
    assert_eq!(window.offer(Name("Escape"), bare), Offered::Heard);
    window.left("Escape", bare);
    assert!(!window.in_open_dialog());
    assert_eq!(window.log(), "Escape Escape");
}

#[test]
fn a_shortcut_keeps_its_key_from_a_capture() {
    let mut window = Window::open(CAPTURE);
    window.click("name");
    let held = Held {
        control: true,
        ..Held::default()
    };
    assert_eq!(window.offer(Character('s'), held), Offered::Unheard);
    window.unheard("s", held);
    assert_eq!(window.log(), "saved");
}

/// F5 types nothing, so a button can have it as its shortcut while a field has the focus.
#[cfg(feature = "pull-refresh")]
#[test]
fn a_shortcut_keeps_f5_from_a_capture() {
    let mut window = Window::open(&CAPTURE.replace("Control+S", "F5"));
    window.click("name");
    let bare = Held::default();
    assert_eq!(window.offer(Name("F5"), bare), Offered::Unheard);
    window.unheard("F5", bare);
    assert_eq!(window.log(), "saved");
}

#[test]
fn a_key_whose_action_moves_the_focus_goes_to_no_field() {
    let mut window = Window::open(CAPTURE);
    window.click("mover");
    assert_eq!(
        window.offer(Character('m'), Held::default()),
        Offered::Taken
    );
    let other = window.node("other");
    assert_eq!(window.display.host.focus(), Some(other));
}

#[test]
fn only_a_field_inside_a_capture_waits_for_the_page() {
    let mut window = Window::open(CAPTURE);
    for (field, captures) in [("name", true), ("secret", false), ("other", false)] {
        window.click(field);
        assert_eq!(window.active().captures, captures, "{field}");
    }
}

#[test]
fn a_key_that_never_arrives_goes_back_to_the_field() {
    let mut window = Window::open(CAPTURE);
    window.click("name");
    let (tell, told) = mpsc::channel();
    let field = window.active().face.field;
    drop(window.display.targets().field_offer(
        field,
        Character('a'),
        Held::default(),
        false,
        move |offered| tell.send(offered).unwrap(),
    ));
    assert_eq!(told.recv().unwrap(), Offered::Unheard);
}

#[test]
fn a_size_that_its_own_listener_changes_comes_to_rest() {
    let mut window = Window::open(
        r#"component App:
  state log = ""
  state wide = false
  state grown = 40
  action sized(w: number, h: number):
    log = `${log}${w}x${h} `
  action grow(w: number, h: number):
    grown = 60
  action widen:
    wide = true
  view:
    column width=300:
      view width=(wide ? 200 : 100) height=20 padding=5 box-sizing="border-box" resize=sized
      view width=grown height=20 resize=grow testId="grown"
      button "Widen" press=widen testId="widen"
      text log testId="log"
      text `${grown}` testId="size"
"#,
    );
    // The content box is told when it first shows and then once for each new size.
    assert_eq!(window.log(), "90x10");
    assert_eq!(window.display.host.text("size").unwrap(), "60");
    assert!(!window.display.host.stale());
    let widen = window.node("widen");
    window.display.host.press(widen).unwrap();
    assert_eq!(window.log(), "90x10 190x10");
    assert_eq!(window.log(), "90x10 190x10");
}

/// More elements than the eight reports that one input can cause.
#[test]
fn every_element_hears_its_first_size_from_one_input() {
    let mut window = Window::open(
        r#"component App:
  state log = ""
  action sized(name: number, w: number, h: number):
    log = `${log}${name}:${w} `
  view:
    column width=300:
      for i in range(12) key=i:
        view width=(10 + i) height=5 resize=sized(i)
      text log testId="log"
"#,
    );
    // No other input follows the first one.
    let log = window.display.host.text("log").unwrap();
    let all: Vec<_> = (0..12).map(|i| format!("{i}:{}", 10 + i)).collect();
    assert_eq!(log.trim(), all.join(" "));
    assert_eq!(window.log(), log.trim());
}

/// Each size that one element hears gives the next one its size.
#[test]
fn a_chain_of_sizes_settles_within_one_input() {
    let mut window = Window::open(
        r#"component App:
  state a = 10
  state b = 10
  state c = 10
  state d = 10
  action first(w: number, h: number):
    b = w + 10
  action second(w: number, h: number):
    c = w + 10
  action third(w: number, h: number):
    d = w + 10
  action widen:
    a = 50
  view:
    column width=300:
      view width=d height=5
      view width=c height=5 resize=third
      view width=b height=5 resize=second
      view width=a height=5 resize=first
      button "Widen" press=widen testId="widen" width=100 height=32
      text `${b} ${c} ${d}` testId="log"
"#,
    );
    let sizes = |window: &Window| window.display.host.text("log").unwrap();
    assert_eq!(sizes(&window), "20 30 40");
    window.click("widen");
    assert_eq!(sizes(&window), "60 70 80");
}

#[test]
fn a_capture_outside_a_field_keeps_a_key_from_a_button() {
    let mut window = Window::open(
        r#"component App:
  state log = ""
  action capture(k: string, e: KeyboardEvent):
    log = `${log}${k} `
    if k == "Enter":
      preventDefault()
  action save:
    log = `${log}saved `
  view:
    column keycapture=capture:
      button "Save" testId="save" press=save
      text log testId="log"
"#,
    );
    window.key("Escape");
    let save = window.node("save");
    window.display.host.set_focus(Some(save));
    window.key("Enter");
    window.key(" ");
    assert_eq!(window.log(), "Escape Enter   saved");
}
