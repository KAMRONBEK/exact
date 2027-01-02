//! Fields and the one editor that serves them, without a window (LLP 1271.002).
#![cfg(feature = "standard")]
use exact_plan::Value;
use exact_windows::forms::{Active, Shown};
use exact_windows::{
    Answer, Calls, Display, EditorCommand, Held, Input, ReplacementSelection, Sources,
};
use exact_windows_editor::draft::{Draft, Sent};
use exact_windows_editor::{AfterReplacement, Document};

#[path = "fields/hearing.rs"]
mod hearing;
#[path = "fields/hints.rs"]
mod hints;
#[path = "fields/locking.rs"]
mod locking;
#[path = "fields/pasting.rs"]
mod pasting;

struct Page;

impl Calls for Page {
    fn call(&mut self, source: &str, args: &[Value], answer: Answer) {
        ().call(source, args, answer);
    }
}

impl Sources for Page {
    const NAMES: &'static [&'static str] = &[];
    const FORMS: bool = true;
    const OUTSIDE: bool = true;
}

/// The window's side: a draft for each field it has edited.
struct Window {
    display: Display<Page>,
    drafts: Vec<Draft>,
}

impl Window {
    fn open(source: &str) -> Self {
        let plan = contract::compile(source).unwrap();
        Self::of(Display::with_calls(plan, Page, (300, 200), 96, || {}).unwrap())
    }

    fn of(display: Display<Page>) -> Self {
        let mut window = Self {
            display,
            drafts: Vec::new(),
        };
        window.send(Input::Expose);
        window
    }

    fn send(&mut self, input: Input) {
        let message = self.display.targets().capture(input);
        self.deliver(message);
    }

    fn deliver(&mut self, message: exact_windows::Message) {
        assert!(self.display.deliver(message, |f, _| Ok(f)).unwrap());
    }

    fn key(&mut self, name: &'static str) {
        self.send(Input::Stroke(name, Held::default(), false));
    }

    fn shown(&self) -> Shown {
        self.display.forms()
    }

    fn active(&self) -> Active {
        self.shown().active.expect("a focused field")
    }

    /// The editor of the focused field, up to date with the page.
    fn draft(&mut self) -> &mut Draft {
        let active = self.active();
        let field = active.face.field;
        if !self.drafts.iter().any(|d| d.field() == field) {
            self.drafts.push(Draft::new(field, &active.published));
        }
        self.drafts.iter_mut().find(|d| d.field() == field).unwrap()
    }

    /// Change the text at its end. The message is sent when the test says so.
    fn append(&mut self, text: &str) -> Sent {
        let draft = self.draft();
        let end = draft.text().encode_utf16().count();
        draft.edit(end..end, text)
    }

    fn give(&mut self, sent: Sent) {
        let message = self.display.targets().draft(sent);
        self.deliver(message);
    }

    fn submit(&mut self, sent: &Sent) {
        let message = self.display.targets().submit(sent.field, 1, sent.revision);
        self.deliver(message);
    }

    /// Take the page's answer, and send what the draft repeats on top of it.
    fn answer(&mut self) {
        let published = self.active().published;
        if let Some(written) = self.draft().receive(&published, 1000) {
            if let Some(sent) = written.sent {
                self.give(sent);
            }
            if written.submit {
                self.enter();
            }
        }
    }

    /// Press Enter in the field.
    fn enter(&mut self) {
        let field = self.active().face.field;
        let at = self.draft().submit();
        let message = self.display.targets().submit(field, 1, at);
        self.deliver(message);
    }

    fn node(&self, name: &str) -> u32 {
        self.display.host.find(name).unwrap()
    }

    fn text(&self, name: &str) -> String {
        self.display.host.field_text(self.node(name)).to_owned()
    }

    fn place(&self, name: &str) -> (i32, i32) {
        let node = self.node(name);
        let shown = self.display.host.presented().unwrap();
        let r = shown.controls.iter().find(|c| c.node == node).unwrap().rect;
        (r.x + 4, r.y + 4)
    }

    fn down(&mut self, name: &str) -> (i32, i32) {
        let (x, y) = self.place(name);
        self.send(Input::Down(x, y));
        (x, y)
    }

    fn click(&mut self, name: &str) {
        let (x, y) = self.down(name);
        self.send(Input::Up(x, y));
    }
}

const THREE: &str = r##"component App:
  state first = "one"
  state sent = ""
  state left = 0
  action type(value: string):
    first = value
  action send:
    sent = first
    first = ""
  action load:
    first = "loaded"
  action leave:
    left = left + 1
  view:
    column width=300:
      input value=first input=type submit=send blur=leave testId="a" aria-label="A" width=200 height=32
      input value="literal" testId="b" aria-label="B" width=200 height=32
      input testId="c" aria-label="C" placeholder="Hint" width=200 height=32
      text sent testId="sent"
      text `${left}` testId="left"
      button press=load testId="load":
        text "Load"
"##;

#[test]
fn seeded_each_field_keeps_its_own_text_while_the_focus_moves() {
    let mut window = Window::open(THREE);
    assert_eq!(window.shown().mounted.len(), 3);
    assert!(window.shown().active.is_none());
    for (name, text) in [("a", "!"), ("b", "?"), ("c", "狐")] {
        window.key("Tab");
        assert_eq!(window.active().face.field.node, window.node(name));
        let sent = window.append(text);
        window.give(sent);
        window.answer();
    }
    // An unrelated change publishes the page again, and the literal with it.
    window.click("load");
    assert_eq!(window.text("a"), "loaded");
    assert_eq!(window.text("b"), "literal?");
    assert_eq!(window.text("c"), "狐");
    assert_eq!(window.display.host.text("left").unwrap(), "1");
}

#[test]
fn seeded_late_answers_leave_the_newest_text() {
    let mut window = Window::open(THREE);
    window.click("a");
    let sent = ["a", "b", "c"].map(|ch| window.append(ch));
    for edit in sent {
        window.give(edit);
    }
    window.answer();
    assert_eq!(window.draft().text(), "oneabc");
    assert_eq!(window.text("a"), "oneabc");
}

#[test]
fn seeded_text_typed_after_a_submit_starts_the_next_message() {
    let mut window = Window::open(THREE);
    window.click("a");
    let hello = window.append(" hello");
    let next = window.append("w");
    window.give(hello.clone());
    window.submit(&hello);
    window.give(next);
    assert_eq!(window.text("a"), "");
    window.answer();
    assert_eq!(window.draft().text(), "w");
    assert_eq!(window.text("a"), "w");
    assert_eq!(window.display.host.text("sent").unwrap(), "one hello");
}

#[test]
fn seeded_a_loaded_value_and_an_unseen_edit_both_stay() {
    let mut window = Window::open(THREE);
    window.click("a");
    let sent = window.append("!");
    let load = window.node("load");
    window.display.host.press(load).unwrap();
    window.give(sent);
    window.answer();
    assert_eq!(window.text("a"), "loaded!");
}

const PLACES: &str = r##"component App:
  state locked = true
  action unlock:
    locked = false
  view:
    column width=300:
      scroll width=300 height=100 testId="port":
        column width=300:
          box width=300 height=80
          input testId="edge" caret-color="transparent" aria-label="Edge" width=200 height=60 padding=10 appearance="none" color="#ff0000" background-color="#00ff00" font-size=20
          box width=300 height=400
          input testId="far" aria-label="Far" width=200 height=32
      input value="secret" type="password" testId="code" aria-label="Code" width=200 height=32
      input value="fixed" readonly=locked testId="fixed" aria-label="Fixed" width=200 height=32
      input value="off" disabled=locked testId="off" aria-label="Off" width=200 height=32
"##;

#[test]
fn seeded_the_editor_covers_the_text_and_nothing_else() {
    let mut window = Window::open(PLACES);
    window.click("edge");
    let active = window.active();
    let (area, clip) = (active.face.area, active.clip);
    assert_eq!((area.x, area.y, area.w, area.h), (10, 90, 200, 60));
    // The scroll view ends at 100, in the middle of the field.
    assert_eq!((clip.y, clip.h), (90, 10));
    assert_eq!(active.face.colors, Some((0x00ff00ff, 0xff0000ff)));
    assert_eq!(active.caret_colour, Some(0));
    assert_eq!(active.style.size, 20.);
    // Scrolled past the top, the field keeps the focus with nothing to show.
    window.send(Input::Wheel(20, 20, 300.));
    assert_eq!(window.active().clip.h, 0);
    // The keyboard moves to a field outside the port, and the port follows.
    window.key("Tab");
    let far = window.active();
    assert_eq!(far.face.field.node, window.node("far"));
    // All of the text shows, inside the focus mark.
    assert_eq!((far.clip.x, far.clip.w), (far.face.area.x, 184));
    assert_eq!(far.clip.h, 26);
}

#[test]
fn a_written_zero_padding_leaves_the_text_no_margin() {
    let mut window = Window::open(
        r#"component App:
  view:
    column width=300:
      input testId="plain" aria-label="Plain" width=200 height=32
      input testId="zero" aria-label="Zero" width=200 height=32 padding=0
      textarea testId="area" aria-label="Area" width=200 height=32 padding=0
"#,
    );
    for (name, expected) in [
        ("plain", [8, 1, 184, 30]),
        ("zero", [0, 32, 200, 32]),
        ("area", [0, 64, 200, 32]),
    ] {
        window.click(name);
        let area = window.active().face.area;
        assert_eq!([area.x, area.y, area.w, area.h], expected, "{name}");
    }
}

#[test]
fn seeded_locked_fields_refuse_what_their_state_refuses() {
    let mut window = Window::open(PLACES);
    window.click("code");
    assert!(window.active().face.secure);
    window.click("fixed");
    assert!(window.active().face.read_only);
    let sent = window.append("!");
    window.give(sent);
    assert_eq!(window.text("fixed"), "fixed");
    window.click("off");
    assert_eq!(
        window.active().face.field.node,
        window.node("fixed"),
        "a disabled field leaves the focus where it is"
    );
}

const COVERED: &str = r##"component App:
  state banner = false
  action cover(value: string):
    banner = true
  view:
    box width=300 height=200 position="relative":
      input testId="under" input=cover aria-label="Under" width=200 height=32
      if banner:
        box position="absolute" top=0 left=20 width=30 height=200 background-color="#0000ff"
      for name in ["x", "y"] key=name:
        input autofocus=(name == "y") testId=name aria-label=name width=200 height=32
"##;

#[test]
fn seeded_a_later_box_covers_the_editor() {
    let mut window = Window::open(COVERED);
    assert_eq!(window.active().face.field.node, window.node("y"));
    window.click("under");
    assert!(window.active().covers.is_empty());
    let sent = window.append("z");
    window.give(sent);
    let covers = window.active().covers;
    let active = window.active().face.area;
    assert_eq!(covers.len(), 1);
    assert_eq!((covers[0].x, covers[0].w), (20, 30));
    assert!(covers[0].h >= active.h);
}

#[test]
fn seeded_an_action_can_leave_the_field() {
    let source = r##"component App:
  state code = ""
  action type(value: string):
    code = value
    if value == "12":
      blur()
  view:
    column width=300:
      input value=code input=type testId="code" aria-label="Code" width=200 height=32
"##;
    let mut window = Window::open(source);
    window.click("code");
    let sent = window.append("1");
    window.give(sent);
    assert_eq!(window.display.host.focus(), Some(window.node("code")));
    let sent = window.append("2");
    window.give(sent);
    assert_eq!(window.display.host.focus(), None);
    assert_eq!(window.text("code"), "12");
}

#[test]
fn a_field_reports_its_focus_once_as_the_window_leaves_and_returns() {
    let mut window = Window::open(
        r#"component App:
  state log = ""
  state draft = ""
  action note(what: string):
    log = `${log}${what} `
  action type(value: string):
    draft = value
  view:
    column width=300:
      input value=draft input=type focus=note("in") blur=note("out") testId="a" aria-label="A" width=200 height=32
      textarea focus=note("IN") blur=note("OUT") testId="b" aria-label="B" width=200 height=60
      button "Leave" press=note("press") testId="leave"
      text log testId="log"
"#,
    );
    let heard = |window: &mut Window, new: &str| {
        window.send(Input::Expose);
        window.send(Input::Expose);
        let log = window.display.host.text("log").unwrap_or_default();
        window.display.host.press(window.node("leave")).unwrap();
        window.send(Input::Expose);
        let rest = log.rsplit("press ").next().unwrap().trim().to_owned();
        assert_eq!(rest, new, "{log}");
    };
    heard(&mut window, "");
    window.click("a");
    heard(&mut window, "in");
    let sent = window.append("x");
    window.give(sent);
    window.display.follow_keyboard(false);
    heard(&mut window, "out");
    // The page keeps its focus and the text while another window has the keyboard.
    assert_eq!(window.display.host.focus(), Some(window.node("a")));
    assert_eq!(window.active().published.text, "x");
    window.display.follow_keyboard(true);
    heard(&mut window, "in");
    window.click("b");
    heard(&mut window, "out IN");
    // A focus that moves while the window is away is heard on its return.
    window.display.follow_keyboard(false);
    heard(&mut window, "OUT");
    let a = window.node("a");
    window.display.host.set_focus(Some(a));
    heard(&mut window, "");
    window.display.follow_keyboard(true);
    heard(&mut window, "in");
    window.display.host.set_focus(None);
    heard(&mut window, "out");
}

#[test]
fn a_focus_event_names_the_element_on_the_other_side() {
    let mut window = Window::open(
        r#"component App:
  state log = ""
  action left(e: FocusEvent):
    log = `${log}${e.target}>${e.relatedTarget ?? "-"} `
  action entered(e: FocusEvent):
    log = `${log}${e.target}<${e.relatedTarget ?? "-"} `
  action go:
    log = ""
  view:
    column width=300:
      input id="a" testId="a" focus=entered blur=left aria-label="A" width=200 height=32
      input id="b" testId="b" focus=entered blur=left aria-label="B" width=200 height=32
      button "Go" id="go" testId="go" press=go
      text log testId="log"
"#,
    );
    for name in ["a", "b", "go", "a"] {
        let node = window.node(name);
        window.display.host.set_focus(Some(node));
        window.send(Input::Expose);
    }
    for here in [false, true] {
        window.display.follow_keyboard(here);
        window.send(Input::Expose);
    }
    let log = window.display.host.text("log").unwrap();
    assert_eq!(log.trim(), "a<- a>b b<a b>go a<go a>- a<-");
}

#[test]
fn a_blur_that_moves_the_focus_on_passes_the_field_it_was_going_to() {
    for (then, to, heard) in [
        ("focus(\"c\")", Some("c"), "a> c<a"),
        ("blur()", None, "a>"),
    ] {
        let mut window = Window::open(&format!(
            r#"component App:
  state log = ""
  action left(e: FocusEvent):
    log = `${{log}}${{e.target}}> `
  action entered(e: FocusEvent):
    log = `${{log}}${{e.target}}<${{e.relatedTarget ?? "-"}} `
  action on(e: FocusEvent):
    log = `${{e.target}}> `
    {then}
  view:
    column width=300:
      input id="a" testId="a" blur=on aria-label="A" width=200 height=32
      input id="b" testId="b" focus=entered blur=left aria-label="B" width=200 height=32
      input id="c" testId="c" focus=entered blur=left aria-label="C" width=200 height=32
      text log testId="log"
"#
        ));
        window.click("a");
        window.click("b");
        window.send(Input::Expose);
        let log = window.display.host.text("log").unwrap();
        assert_eq!(log.trim(), heard, "{then}");
        let to = to.map(|name| window.node(name));
        assert_eq!(window.display.host.focus(), to, "{then}");
    }
}

#[test]
fn a_decimal_bind_takes_its_number_when_the_field_is_left() {
    let mut window = Window::open(
        r#"component App:
  state speed = 1.25
  view:
    column width=300:
      input bind=speed inputmode="decimal" testId="speed" aria-label="Speed" width=200 height=32
      text `${speed * 2}` testId="twice"
"#,
    );
    window.click("speed");
    let sent = window.append("5");
    window.give(sent);
    window.display.host.set_focus(None);
    window.send(Input::Expose);
    assert_eq!(window.display.host.text("twice").as_deref(), Some("2.51"));
}

#[test]
fn blur_cancels_a_pending_replacement_and_its_focus() {
    let mut window = Window::open(
        r#"component App:
  state draft = "a"
  action leave:
    setRangeText("draft", "x")
    blur()
  action insert:
    blur()
    setRangeText("draft", "y")
  view:
    column:
      input id="draft" bind=draft aria-label="Draft" width=200 height=40
      button "Leave" press=leave testId="leave"
      button "Insert" press=insert testId="insert"
"#,
    );
    window.click("leave");
    assert!(window.shown().active.is_none());
    assert_eq!(window.display.field_commands(), []);
    for focused in [false, true] {
        if focused {
            window.display.host.press(window.node("insert")).unwrap();
            window.send(Input::Expose);
        } else {
            window.click("insert");
        }
        assert_eq!(window.active().face.field.node, window.node("draft"));
        assert!(matches!(
            window.display.field_commands().as_slice(),
            [EditorCommand::Replace(edit)] if edit.text == "y"
        ));
    }
}

#[test]
fn seeded_an_action_can_leave_a_button() {
    let mut window = Window::open(
        r##"component App:
  action leave:
    blur()
  action pass:
    focus("leave")
    blur()
  view:
    column:
      button press=leave id="leave" testId="leave":
        text "Leave"
      button press=pass testId="pass":
        text "Pass"
"##,
    );
    for name in ["leave", "pass"] {
        let button = window.node(name);
        window.display.host.set_focus(Some(button));
        window.display.host.press(button).unwrap();
        assert_eq!(window.display.host.focus(), None, "{name}");
    }
}

#[test]
fn seeded_enter_survives_an_app_that_rewrites_the_text() {
    let mut window = Window::open(
        r##"component App:
  state code = ""
  state sent = ""
  action type(value: string):
    code = value.toUpperCase()
  action send:
    sent = code
  view:
    column width=300:
      input value=code input=type submit=send testId="a" aria-label="A" width=200 height=32
      text sent testId="sent"
"##,
    );
    window.click("a");
    let (a, b) = (window.append("a"), window.append("b"));
    // Enter comes before the app's first answer, and nothing waits for it.
    let at = window.draft().submit();
    let early = window.display.targets().submit(b.field, 1, at);
    window.give(a);
    window.give(b);
    window.deliver(early);
    window.answer();
    assert_eq!(window.display.host.text("sent").as_deref(), Some("AB"));
    window.answer();
    assert_eq!(window.text("a"), "AB");
}

#[test]
fn seeded_an_input_drops_the_line_breaks_it_is_given() {
    let source = THREE.replace("\"loaded\"", "\"two\\u000d\\nlines\"");
    let mut window = Window::open(&source);
    window.click("load");
    window.click("a");
    assert_eq!(window.active().published.text, "twolines");
    let sent = window.append("!");
    window.give(sent);
    assert_eq!(window.text("a"), "twolines!");
}

#[test]
fn seeded_a_change_beside_a_press_does_not_cancel_it() {
    let source = THREE
        .replace("input=type submit=send", "input=type change=note")
        .replace(
            "  action leave:",
            "  action note(value: string):\n    left = 5\n  action leave:",
        )
        .replace(" blur=leave", "");
    let mut window = Window::open(&source);
    window.click("a");
    let sent = window.append("!");
    window.give(sent);
    let load = window.node("load");
    let shown = window.display.host.presented().unwrap();
    let r = shown.controls.iter().find(|c| c.node == load).unwrap().rect;
    // Both halves of the click are queued before the field reports its change.
    let targets = window.display.targets();
    let (down, up) = (
        targets.capture(Input::Down(r.x + 4, r.y + 4)),
        targets.capture(Input::Up(r.x + 4, r.y + 4)),
    );
    window.deliver(down);
    assert_eq!(window.display.host.text("left").as_deref(), Some("5"));
    window.deliver(up);
    assert_eq!(window.text("a"), "loaded");
}

#[test]
fn seeded_a_press_on_a_control_that_moved_is_canceled() {
    let mut window = Window::open(
        r##"component App:
  state open = false
  state hits = 0
  action grow:
    open = true
  action hit:
    hits = hits + 1
  view:
    column width=300:
      if open:
        box height=40
      button press=hit testId="hit" width=100 height=40:
        text "Hit"
      button press=grow testId="grow" width=100 height=40:
        text "Grow"
      text `${hits}` testId="hits"
"##,
    );
    // The press is aimed at one button, whose place the other takes.
    let node = window.node("grow");
    let shown = window.display.host.presented().unwrap();
    let r = shown.controls.iter().find(|c| c.node == node).unwrap().rect;
    let (x, y) = (r.x + 4, r.y + 4);
    let late = window.display.targets().capture(Input::Down(x, y));
    window.click("grow");
    window.deliver(late);
    window.send(Input::Up(x, y));
    assert_eq!(window.display.host.text("hits").as_deref(), Some("0"));
}

const NOTE: &str = r##"component App:
  state note = "one\u000d\ntwo\u000dthree"
  action write(value: string):
    note = value
  action load:
    note = "new"
  view:
    column width=300:
      textarea value=note input=write testId="note" aria-label="Note" width=120 height=60
      input testId="other" aria-label="Other" width=200 height=32
      button press=load testId="load":
        text "Load"
"##;

#[test]
fn seeded_a_textarea_keeps_its_reading_direction() {
    let mut w = Window::open(&NOTE.replace("height=60", r#"height=60 direction="rtl""#));
    w.click("note");
    assert!(w.active().style.rtl);
    let mut input = Window::open(&NOTE.replace("textarea", r#"input direction="rtl""#));
    input.click("note");
    assert!(!input.active().style.rtl);
}

#[test]
fn seeded_a_textarea_uses_rows_for_its_height() {
    let height = |rows| {
        let mut w = Window::open(&NOTE.replace("height=60", &format!("rows={rows}")));
        w.click("note");
        w.active().face.area.h
    };
    assert!(height(4) > height(2));
}

#[test]
fn seeded_typing_in_a_tall_textarea_keeps_the_same_row_visible() {
    let mut w = Window::open(
        &NOTE
            .replace("column width=300:", "scroll width=300 height=200:")
            .replace("height=60", "height=600 flex-shrink=0")
            .replace("width=120", "width=600")
            .replace("height=200:", r#"height=200 overflow="scroll":"#),
    );
    w.click("note");
    let mut positions = Vec::new();
    for _ in 0..3 {
        let sent = w.append("x");
        w.give(sent);
        positions.push(w.active().face.area.y);
    }
    assert_eq!(positions, [positions[0]; 3]);
    for (x, y) in [(0., 0.), (0.9, 0.9), (0., 0.)] {
        let active = w.active();
        let message = w.display.targets().field_scroll(
            active.face.field,
            active.published.serial,
            Default::default(),
            Some([x, y, 0.05]),
        );
        w.deliver(message);
        let area = w.active().face.area;
        let left = area.x as f32 + x * area.w as f32;
        assert!((-1. ..=300.).contains(&left), "{area:?}");
        let top = area.y as f32 + y * area.h as f32;
        assert!(top >= -1. && top + 0.05 * area.h as f32 <= 201., "{area:?}");
    }
}

#[test]
fn seeded_ctrl_enter_in_a_textarea_presses_the_button_that_names_it() {
    let named = r#"press=load aria-keyshortcuts="Control+Enter""#;
    let mut window = Window::open(&NOTE.replace("press=load", named));
    window.click("note");
    let field = window.active().face.field;
    let held = Held {
        control: true,
        ..Default::default()
    };
    let targets = window.display.targets();
    window.deliver(targets.field_key(field, "Enter", held, false));
    assert_eq!(window.text("note"), "new");
}

#[test]
fn seeded_a_textarea_keeps_its_lines() {
    let mut window = Window::open(NOTE);
    window.click("note");
    let active = window.active();
    assert!(active.face.multiline);
    assert_eq!(active.published.text, "one\ntwo\nthree");
    assert_eq!(active.style.wrap, Some(active.face.area.w as f32));
    let sent = window.append("\nfour");
    window.give(sent);
    assert_eq!(window.text("note"), "one\ntwo\nthree\nfour");
    // The editor makes every break a line feed.
    let sent = window.append("\r");
    let message = window.display.targets().draft(sent);
    assert!(window.display.deliver(message, |f, _| Ok(f)).is_err());
    window.click("other");
    assert_eq!(window.active().style.wrap, None);
}

/// Text painted by DirectWrite, without a window.
#[cfg(windows)]
mod painted {
    use super::*;
    use exact_windows::{Program, Targets};
    use exact_windows_editor::Top;

    fn open(source: &str) -> Window {
        let plan = contract::compile(source).unwrap();
        let program = Program::admit_with(plan, "/", &Page).unwrap();
        let program = program.with_directwrite();
        let targets = Targets::default();
        Window::of(Display::start(&program, Page, (300, 200), 96, targets, || {}).unwrap())
    }

    fn note(text: &str) -> Window {
        open(&NOTE.replace(r"one\u000d\ntwo\u000dthree", &text.replace('\n', "\\n")))
    }

    fn pixels(window: &Window) -> Vec<u32> {
        window
            .display
            .host
            .presented()
            .unwrap()
            .frame
            .pixels
            .clone()
    }

    fn report(window: &mut Window, serial: u64, at: usize, hidden: f32) {
        let field = window.active().face.field;
        let top = Top { at, hidden };
        let message = window
            .display
            .targets()
            .field_scroll(field, serial, top, None);
        window.deliver(message);
    }

    fn scroll(window: &mut Window, at: usize, hidden: f32) {
        window.click("note");
        let serial = window.active().published.serial;
        report(window, serial, at, hidden);
        window.key("Tab");
    }

    fn lines(range: std::ops::Range<usize>) -> String {
        range
            .map(|n| format!("row {n}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn seeded_a_textarea_with_zero_leading_can_take_focus() {
        let mut w = open(&NOTE.replace("height=60", "height=60 line-height=0"));
        w.click("note");
        assert!(w.active().style.line_height.is_none_or(|n| n > 0.));
    }

    #[test]
    fn seeded_a_textarea_wraps_and_starts_at_its_top() {
        let wrapped = pixels(&note("mmmmm mmmmm mmmmm"));
        assert!(wrapped != pixels(&note("mmmmm")));
        assert!(wrapped == pixels(&note("mmmmm \nmmmmm \nmmmmm")));
        // A word that is wider than the field breaks, too.
        assert!(pixels(&note(&"m".repeat(40))) != pixels(&note(&"m".repeat(5))));
    }

    #[test]
    fn unfocused_textarea_refreshes_its_face_on_unchanged_text() {
        let mut w = open(TOGGLE);
        w.click("note");
        w.click("toggle");
        let styled = pixels(&w);
        w.click("toggle");
        assert!(pixels(&w) != styled);
        w.click("toggle");
        assert!(pixels(&w) == styled);
    }

    #[test]
    fn decoration_background_is_independent_of_text_alpha() {
        for ink in ["#00000000", "#00000080"] {
            let source = SOURCE
                .replace(
                    "color=\"#15803d\"",
                    "color=\"#15803d\" background-color=\"#ffcc00\"",
                )
                .replace("textarea ", &format!("textarea color=\"{ink}\" "));
            assert!(pixels(&open(&source)).contains(&0xffffcc00), "{ink}");
        }
    }

    #[test]
    fn decorations_keep_their_colour_across_focus_and_scroll() {
        let prefix = "row\\n".repeat(40);
        let source = SOURCE
            .replace("let x = 1;\\n", &prefix)
            .replace("start=11", "start=160")
            .replace("start=13, end=15", "start=162, end=164")
            .replace(
                "color=\"#15803d\"",
                "color=\"#15803d\" background-color=\"#ffcc00\"",
            )
            .replace(
                "    textarea",
                "    column:\n      input id=\"other\" aria-label=\"Other\"\n      textarea",
            );
        let mut window = open(&source);
        let yellow = |w: &Window| pixels(w).into_iter().filter(|&p| p == 0xffffcc00).count();
        assert_eq!(yellow(&window), 0);
        window.click("note");
        let serial = window.active().published.serial;
        report(&mut window, serial, 160, 0.);
        let focused = yellow(&window);
        assert!(focused > 10);
        window.click("other");
        assert_eq!(yellow(&window), focused);
    }

    #[test]
    fn seeded_a_textarea_is_painted_where_its_editor_was_scrolled_to() {
        let at = lines(0..30).len() + 1;
        let mut long = note(&lines(0..90));
        scroll(&mut long, at, 0.);
        let mut short = note(&lines(30..90));
        scroll(&mut short, 0, 0.);
        assert!(pixels(&long) == pixels(&short), "row 30 is at the top");
        scroll(&mut long, at, 7.);
        assert!(pixels(&long) != pixels(&short), "part of row 30 is hidden");
        scroll(&mut short, 0, 7.);
        assert!(pixels(&long) == pixels(&short));
        // The end of the text stops at the bottom edge.
        scroll(&mut long, lines(0..89).len() + 1, 0.);
        let end = pixels(&long);
        scroll(&mut long, usize::MAX, 0.);
        assert!(pixels(&long) == end);
        scroll(&mut short, lines(30..89).len() + 1, 0.);
        assert!(pixels(&short) == end);
    }

    #[test]
    fn seeded_text_that_the_app_writes_is_shown_from_its_start() {
        let new = lines(20..60);
        let page = |text: &str| {
            let new = format!("note = \"{}\"", new.replace('\n', "\\n"));
            let page = NOTE.replace("note = \"new\"", &new);
            open(&page.replace(r"one\u000d\ntwo\u000dthree", &text.replace('\n', "\\n")))
        };
        let mut fresh = page("");
        fresh.click("load");
        let mut window = page(&lines(0..9));
        scroll(&mut window, lines(0..5).len() + 1, 5.);
        window.click("load");
        assert!(pixels(&window) == pixels(&fresh));
        // A turn of the wheel that the write overtook belongs to the old text.
        let mut window = page(&lines(0..9));
        window.click("note");
        let old = window.active().published.serial;
        let load = window.node("load");
        window.display.host.press(load).unwrap();
        window.send(Input::Expose);
        report(&mut window, old, lines(0..5).len() + 1, 5.);
        window.click("load");
        assert!(pixels(&window) == pixels(&fresh));
    }
}

#[test]
fn only_the_named_focused_field_takes_a_range() {
    for tag in ["input", "textarea", r#"input type="password""#] {
        let mut window = Window::open(&format!(
            r#"component App:
  state draft = "😀猫B"
  action choose:
    focus("draft")
    setSelectionRange("draft", 2, 3, "backward")
    setSelectionRange("other", 0, 1)
  view:
    column:
      {tag} id="draft" bind=draft aria-label="Draft" width=200 height=40
      input id="other" value="neighbour" aria-label="Other"
      button "Choose" press=choose testId="choose"
"#
        ));
        for _ in 0..2 {
            window.click("choose");
            let active = window.active();
            assert_eq!(active.face.field.node, window.node("draft"));
            let range = EditorCommand::Range {
                offsets: [2, 3],
                backward: true,
                ticket: 0,
            };
            assert_eq!(window.display.field_commands(), [range]);
            assert_eq!(window.display.field_commands(), []);
        }
    }
}

/// Do in a document what the window's editor does with the app's commands.
fn obey(window: &mut Window, document: &mut Document) {
    for command in window.display.field_commands() {
        match command {
            EditorCommand::Range { offsets, .. } => {
                document.select(document.command_range(offsets)).unwrap()
            }
            EditorCommand::Replace(edit) => {
                let after = match edit.selection {
                    ReplacementSelection::Preserve => AfterReplacement::Preserve,
                    ReplacementSelection::Select => AfterReplacement::Select,
                    ReplacementSelection::Start => AfterReplacement::Start,
                    ReplacementSelection::End => AfterReplacement::End,
                };
                let replacement = document.replacement(edit.range, &edit.text, after);
                let (range, next) = replacement.unwrap();
                if let Some(edit) = document.replace(range, &edit.text).unwrap() {
                    let sent = window.draft().record(edit);
                    window.give(sent);
                    window.answer();
                }
                document.select(next).unwrap();
            }
            _ => panic!("no other command"),
        }
    }
}

#[test]
fn an_action_edits_the_field_it_names_in_order() {
    let mut window = Window::open(
        r#"component App:
  state draft = "a🦊b"
  state inputs = 0
  action edit(value: string):
    draft = value
    inputs = inputs + 1
  action emoji:
    setRangeText("draft", "XY", 3, 3, "end")
  action over:
    focus("draft")
    setSelectionRange("draft", 1, 3)
    setRangeText("draft", "Z")
  action same:
    setRangeText("draft", "a", 0, 1, "select")
  action last:
    setRangeText("draft", "!", 99, 99, "end")
  view:
    column width=300:
      textarea id="draft" value=draft input=edit testId="draft" aria-label="Draft" width=200 height=40
      input testId="other" aria-label="Other" width=200 height=32
      button "Emoji" press=emoji testId="emoji"
      button "Over" press=over testId="over"
      button "Last" press=last testId="last"
      button "Same" press=same testId="same"
      text `${inputs}` testId="inputs"
"#,
    );
    // The command brings the focus, and the field's own caret stays where it was.
    window.click("other");
    window.click("emoji");
    let field = window.active().face.field;
    assert_eq!(field.node, window.node("draft"));
    let mut document = Document::new(field, 1, "a🦊b").unwrap();
    obey(&mut window, &mut document);
    assert_eq!(window.text("draft"), "a🦊XYb");
    assert_eq!(document.selection(), 5..5);
    // A selection made in the same action is the one that is replaced.
    window.click("over");
    obey(&mut window, &mut document);
    assert_eq!(window.text("draft"), "aZXYb");
    assert_eq!(document.selection(), 1..2);
    window.click("last");
    obey(&mut window, &mut document);
    assert_eq!(window.text("draft"), "aZXYb!");
    assert_eq!(document.selection(), 6..6);
    // Replacing like with like can change the selection without another input.
    window.click("same");
    obey(&mut window, &mut document);
    assert_eq!(document.selection(), 0..1);
    assert_eq!(window.display.host.text("inputs").unwrap(), "3");
    assert_eq!(window.active().published.serial, 0);
}

#[test]
fn a_replacement_goes_only_to_a_field_that_can_take_it() {
    let page = |field: &str| {
        Window::open(&format!(
            r#"component App:
  state draft = "a"
  action fill:
    setRangeText("draft", "x\ny")
  view:
    column width=300:
      {field} aria-label="Draft" width=200 height=40
      button "Fill" press=fill testId="fill"
"#
        ))
    };
    for (field, text) in [
        (r#"input id="draft" bind=draft"#, "xy"),
        (r#"input type="password" id="draft" bind=draft"#, "xy"),
        (r#"textarea id="draft" bind=draft"#, "x\ny"),
    ] {
        let mut window = page(field);
        window.click("fill");
        let commands = window.display.field_commands();
        let [EditorCommand::Replace(edit)] = &commands[..] else {
            panic!("{field}: {commands:?}");
        };
        assert_eq!((&*edit.text, edit.range), (text, None), "{field}");
    }
    for field in [
        r#"input id="draft" value=draft disabled=true"#,
        r#"input id="draft" value=draft readonly=true"#,
        r#"input type="password" id="draft" value=draft readonly=true"#,
        r#"textarea id="draft" value=draft readonly=true"#,
        r#"input id="other" value=draft"#,
        r#"button "Not a field" id="draft""#,
        "input id=\"draft\" value=draft aria-label=\"One\"\n      input id=\"draft\" value=draft",
    ] {
        let mut window = page(field);
        window.click("fill");
        assert_eq!(window.display.field_commands(), [], "{field}");
        assert_eq!(window.display.host.focus(), Some(window.node("fill")));
    }
}

#[test]
fn each_composition_starts_before_its_marked_input_on_the_same_field() {
    for tag in ["input", "textarea"] {
        let mut window = Window::open(&format!(
            r#"component App:
  state draft = "a"
  state heard = ""
  state helped = true
  action begin(value: string, e: CompositionEvent):
    heard = heard + "S" + value + e.data
    helped = !helped
  action edit(value: string, e: InputEvent):
    draft = value
    heard = heard + (e.isComposing ? "M" : "I") + value
  view:
    column:
      {tag} value=draft input=edit compositionstart=begin writingsuggestions=helped autofocus=true aria-label="Draft" width=200 height=40
      text heard testId="heard"
"#
        ));
        let field = window.active().face.field;
        assert!(window.active().writing_suggestions);
        let serial = window.draft().serial();
        window.deliver(window.display.targets().composition_start(field, serial));
        assert!(!window.active().writing_suggestions);
        for text in ["k", "ka", "か"] {
            let end = window.draft().text().encode_utf16().count();
            let sent = window.draft().edit(1..end, text);
            window.deliver(window.display.targets().field_input(sent, true));
            window.answer();
        }
        let serial = window.draft().serial();
        window.deliver(window.display.targets().composition_start(field, serial));
        assert_eq!(window.active().face.field, field);
        assert!(window.active().writing_suggestions);
        assert_eq!(
            window.display.host.text("heard").as_deref(),
            Some("SaMakMakaMaかSaか")
        );
    }
}

#[test]
fn a_composition_on_a_superseded_draft_does_not_start() {
    let mut window = Window::open(
        r#"component App:
  state draft = "a"
  state starts = 0
  action begin(value: string):
    starts = starts + 1
  action load:
    draft = "loaded"
  view:
    column:
      input bind=draft compositionstart=begin autofocus=true testId="a" aria-label="A" width=200 height=32
      button "Load" press=load testId="load"
      text `${starts}` testId="starts"
"#,
    );
    let sent = window.append("か");
    let start = window
        .display
        .targets()
        .composition_start(sent.field, sent.serial);
    window.display.host.press(window.node("load")).unwrap();
    window.deliver(start);
    window.deliver(window.display.targets().field_input(sent, true));
    assert_eq!(window.text("a"), "loaded");
    assert_eq!(window.display.host.text("starts").unwrap(), "0");
}

#[test]
fn a_modal_field_opens_over_inert_content_without_a_page_change() {
    let mut window = Window::open(
        r#"component App:
  state value = ""
  action type(v: string):
    value = v
  view:
    column:
      button "Open" commandfor="ask" command="show-modal" testId="open"
      column inert=true:
        dialog id="ask" aria-label="Ask":
          input value=value input=type aria-label="Name" testId="name"
          button "Done" commandfor="ask" command="close" testId="done"
      text value testId="result"
"#,
    );
    let before = window.display.host.snapshot().header.revision;
    window.click("open");
    assert_eq!(window.display.host.snapshot().header.revision, before);
    window.click("name");
    let sent = window.append("Ada");
    window.give(sent);
    assert_eq!(window.display.host.text("result").unwrap(), "Ada");
    let before = window.display.host.snapshot().header.revision;
    window.click("done");
    assert_eq!(window.display.host.snapshot().header.revision, before);
    assert!(window.shown().active.is_none());
}

const SOURCE: &str = r##"decoration comment color="#15803d" font-style="italic"
decoration error color="#dc2626" text-decoration-line="underline"
component Example:
  state draft = "let x = 1;\n// note"
  derive marks = TextDecorations(value=draft, spans=[TextDecorationSpan(name="comment", start=11, end=999), TextDecorationSpan(name="error", start=13, end=15), TextDecorationSpan(name="missing", start=0, end=18), TextDecorationSpan(name="error", start=16, end=16)])
  action edit(value: string)
    draft = value
  view:
    textarea id="note" width=250 height=60 value=draft input=edit decorations=marks font-family="monospace" aria-label="Source"
"##;

#[test]
fn decorations_follow_the_published_text() {
    let mut w = Window::open(SOURCE);
    w.click("note");
    let current = w.active();
    assert_eq!(current.published.text, "let x = 1;\n// note");
    let runs = current.decorations.as_deref().unwrap();
    assert_eq!(runs.len(), 3);
    assert_eq!(runs[0].range, 11..13);
    assert_eq!(runs[1].range, 13..15);
    assert_eq!(runs[2].range, 15..18);
    assert!(runs.iter().all(|r| r.italic));
    assert_eq!(runs[0].rgba, 0x15803dff);
    assert_eq!(runs[1].rgba, 0xdc2626ff);
    assert!(runs[1].source.as_ref().unwrap().underline);
    let edit = w.append("!");
    w.give(edit);
    assert_eq!(w.active().decorations.unwrap()[2].range, 15..19);
}

#[test]
fn decoration_offsets_follow_normalized_line_endings() {
    for (kind, start) in [("textarea", 5), ("input", 3)] {
        let source = SOURCE
            .replace("textarea", kind)
            .replace(r#" font-style="italic""#, "")
            .replace(r"let x = 1;\n", r"a\u000d\nb\u000dc")
            .replace("start=11", "start=6");
        let mut w = Window::open(&source);
        w.click("note");
        let runs = w.active().decorations.unwrap();
        assert_eq!(runs[0].range, start..start + 7);
    }
}

#[test]
fn decoration_offsets_follow_an_unacknowledged_draft() {
    let source = SOURCE
        .replace("draft = value", "other = value")
        .replace("  derive marks", "  state other = \"\"\n  derive marks");
    let mut w = Window::open(&source);
    w.click("note");
    let sent = w.draft().edit(0..0, "😀");
    w.give(sent);
    let current = w.active();
    assert!(current.published.text.starts_with('😀'));
    assert_eq!(current.decorations.unwrap()[0].range, 13..15);
}

const TOGGLE: &str = r#"decoration regular font-style="normal"
decoration emphasis font-style="italic" font-weight=700
component App:
  state heavy = false
  state draft = "Sample"
  derive marks = TextDecorations(value=draft, spans=heavy ? [TextDecorationSpan(name="emphasis", start=0, end=6)] : [TextDecorationSpan(name="regular", start=0, end=6)])
  action toggle:
    heavy = !heavy
  action edit(value: string)
    draft = value
  view:
    column:
      textarea id="note" value=draft input=edit decorations=marks aria-label="Source" width=250 height=40
      button "Toggle" press=toggle testId="toggle"
"#;

#[test]
fn a_textarea_changes_its_face_without_an_edit() {
    let mut w = Window::open(TOGGLE);
    for heavy in [false, true, false] {
        w.click("note");
        let current = w.active();
        assert_eq!(current.published.text, "Sample");
        let runs = current.decorations.unwrap();
        assert_eq!(runs[0].italic, heavy);
        assert_eq!(
            runs[0].source.as_ref().unwrap().weight,
            heavy.then_some(700)
        );
        w.click("toggle");
    }
}

#[test]
fn markdown_toolbar_keeps_the_draft() {
    let mut window = Window::open(
        r#"component App:
  state body = "Hello **world**"
  action bold:
    format("editor", "bold")
  view:
    column:
      button "Bold" press=bold retainFocus=true testId="bold"
      textarea id="editor" aria-label="Message" bind=body markup="markdown" testId="editor" width=200 height=60
"#,
    );
    window.click("editor");
    let active = window.active();
    assert!(active.face.markdown);
    let (x, y) = window.down("bold");
    assert_eq!(window.active().face.field, active.face.field);
    window.send(Input::Up(x, y));
    assert_eq!(window.active().face.field, active.face.field);
    assert_eq!(
        window.display.field_commands(),
        [EditorCommand::Format(Box::new([
            "bold".into(),
            String::new()
        ]))]
    );
}

#[path = "../../../../markdown/tests/commands/cases.rs"]
mod cases;

#[test]
fn markdown_commands_use_the_same_source_ranges_as_linux() {
    fn read(marked: &str) -> (String, std::ops::Range<usize>) {
        let (prefix, rest) = marked.split_once('|').unwrap();
        let start = prefix.encode_utf16().count();
        let end = start
            + rest
                .split_once('|')
                .map_or(0, |(s, _)| s.encode_utf16().count());
        (marked.replace('|', ""), start..end)
    }
    let field = exact_windows_editor::Field {
        session: 1,
        generation: 1,
        node: 1,
    };
    for &[before, name, value, after] in cases::CASES {
        let (source, selection) = read(before);
        let mut doc = Document::new(field, 1, &source).unwrap().with_markdown();
        #[cfg(windows)]
        {
            use exact_windows_editor::tsf::Store;
            let store = Store::multiline(
                Default::default(),
                Document::new(field, 1, &source).unwrap().with_markdown(),
            );
            store.enable_history();
            store.select_span(selection.clone()).unwrap();
            let state = || (store.value().unwrap(), store.selection());
            let changed = before != after;
            assert_eq!(store.toolbar(name, value).unwrap(), changed);
            assert_eq!(state(), read(after));
            assert_eq!(store.undo().unwrap(), changed);
            assert_eq!(state(), read(before));
            assert!(!store.undo().unwrap());
            assert_eq!(store.redo().unwrap(), changed);
            assert_eq!(state(), read(after));
        }
        doc.select(selection).unwrap();
        if let Some(edit) = doc.toolbar(name, value) {
            doc.replace(edit.at, &edit.text).unwrap().unwrap();
            doc.select(edit.selection).unwrap();
        }
        let mut units = vec![0; doc.units()];
        doc.read(0..doc.units(), &mut units).unwrap();
        assert_eq!(
            (String::from_utf16(&units).unwrap(), doc.selection()),
            read(after),
            "{name} on {before}"
        );
    }
}

/// The window repeats a press in the editor that it opens for it, and no other press.
#[test]
fn a_field_knows_the_press_that_was_on_it() {
    let mut window = Window::open(
        r#"component App:
  state low = false
  action ask:
    focus("name")
  action drop(key: string):
    low = !low
  action back(key: string):
    focus("name")
  view:
    column width=300:
      box height=(low ? 32 : 0)
      input id="name" testId="name" keydown=drop aria-label="Name" width=200 height=32
      button "Ask" testId="ask" press=ask height=32
      input testId="other" keydown=back aria-label="Other" width=200 height=32
"#,
    );
    let at = window.place("name");
    window.click("name");
    assert_eq!(window.active().pressed, Some(at));
    // The button gives the field the focus, and the field then moves to where the button was.
    let at = window.place("ask");
    window.click("ask");
    assert_eq!(window.active().pressed, None);
    window.key("ArrowDown");
    window.send(Input::Expose);
    assert!(window.active().outer.contains(at.0, at.1));
    assert_eq!(window.active().pressed, None);
    // The editor has a press of its own there already, which it must not repeat.
    window.send(Input::FieldDown(at.0, at.1, Held::default()));
    assert_eq!(window.active().pressed, None);
    // The other field had the press. Its key gives this one the focus.
    window.click("other");
    assert!(window.active().pressed.is_some());
    window.key("ArrowDown");
    assert_eq!(window.active().face.field.node, window.node("name"));
    assert_eq!(window.active().pressed, None);
}
