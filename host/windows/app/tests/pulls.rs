//! Pull to refresh and F5 in the window that paints itself (LLP 1271.005 D16).
#![cfg(feature = "pull-refresh")]
mod support;
use exact_windows::{
    pull::{Finger, Report},
    Display, Held, Input, Puller,
};
use exact_windows_app::Standard;
use std::time::{Duration, Instant};
use support::*;

/// A display whose clock for a rest only the test moves.
struct Page {
    display: Display<Standard>,
    now: Instant,
}

impl Page {
    fn open(source: &str) -> Self {
        let mut page = Self {
            display: open(source),
            now: Instant::now(),
        };
        page.display.host.rest_clock(page.now);
        show(&mut page.display);
        page
    }

    fn wait(&mut self, ms: u64) {
        self.now += Duration::from_millis(ms);
        self.display.host.rest_clock(self.now);
        send(&mut self.display, Input::Tick);
    }

    fn send(&mut self, input: Input) {
        send(&mut self.display, input);
    }

    fn click(&mut self, name: &str) {
        click(&mut self.display, name);
    }

    fn pull(&mut self, name: &str, by: f32, puller: Puller) {
        let [x, y, w, h] = bounds(&self.display, name);
        self.send(Input::Pull(x + w / 2, y + h / 2, by, puller));
    }

    /// Drag a finger down by `travel` in turns of 16 pixels and lift it.
    fn finger(&mut self, name: &str, travel: i32) {
        for _ in 0..travel / 16 {
            self.pull(name, -16., Puller::Finger);
        }
        self.pull(name, 0., Puller::Lifted);
    }

    /// Turn a touchpad as Windows reports it: every 16 ms.
    fn touchpad(&mut self, name: &str, turns: usize, by: f32) {
        for _ in 0..turns {
            self.wait(16);
            self.pull(name, by, Puller::Touchpad);
        }
    }

    fn key(&mut self, name: &'static str) {
        self.send(Input::Stroke(name, Held::default(), false));
    }

    fn focus(&mut self, name: &str) {
        let node = self.display.host.find(name);
        self.display.host.set_focus(node);
    }

    fn text(&self, name: &str) -> String {
        let text = self.display.host.text(name).unwrap_or_default();
        text.trim().to_owned()
    }

    /// The refreshes so far, and where the feed is.
    fn state(&self) -> (String, String) {
        (self.text("asked"), self.text("at"))
    }

    /// How many pixels of the feed the sign covers.
    fn sign(&self) -> usize {
        let [x, y, w, h] = bounds(&self.display, "feed");
        let colours = colours(&self.display, [x, y, w, h]);
        let rows = count(&self.display, "feed", ROW);
        colours.iter().map(|(_, n)| n).sum::<usize>() - rows
    }
}

const ROW: u32 = 0x336699;

const FEED: &str = r##"component App:
  state asked = 0
  state at = 0
  state busy = false
  state field = ""
  action reload:
    asked = asked + 1
  action moved(x: number, y: number):
    at = y
  action load:
    busy = true
  action loaded:
    busy = false
  action down:
    scrollBy("feed", 0, 100)
  view:
    column width=400:
      row height=40:
        button "Load" press=load testId="load"
        button "Loaded" press=loaded testId="loaded"
        button "Down" press=down testId="down"
        text `${asked}` testId="asked"
        text `${at}` testId="at"
      scroll id="feed" testId="feed" aria-label="Feed" tabindex=0 height=200 width=240 scrollbar-width="none" scroll=moved HEARS:
        for n in range(10) key=n:
          column height=60 width=240 flex-shrink=0 background-color="#336699"
"##;

fn feed(hears: &str) -> Page {
    Page::open(&FEED.replace("HEARS", hears))
}

fn at(asked: &str, offset: &str) -> (String, String) {
    (asked.into(), offset.into())
}

#[test]
fn a_finger_that_pulls_far_enough_refreshes_once_when_it_lifts() {
    let mut page = feed("refresh=reload refreshing=busy");
    assert_eq!(page.sign(), 0);
    // The sign follows at half the travel and is due at 64 pixels.
    page.finger("feed", 112);
    assert_eq!(page.state(), at("0", "0"));
    for _ in 0..8 {
        page.pull("feed", -16., Puller::Finger);
        assert_eq!(
            page.state(),
            at("0", "0"),
            "nothing is asked before the release"
        );
    }
    assert!(page.sign() > 600, "{}", page.sign());
    page.wait(1000);
    assert_eq!(
        page.state(),
        at("0", "0"),
        "a finger that holds still has not lifted"
    );
    page.pull("feed", 0., Puller::Lifted);
    assert_eq!((page.state(), page.sign()), (at("1", "0"), 0));
    page.pull("feed", 0., Puller::Lifted);
    page.wait(1000);
    assert_eq!(page.state(), at("1", "0"), "one pull is one event");

    // A finger that goes back scrolls the page and asks nothing.
    for by in [-160., 80., 100., 50.] {
        page.pull("feed", by, Puller::Finger);
    }
    page.pull("feed", 20., Puller::Lifted);
    assert_eq!((page.state(), page.sign()), (at("1", "70"), 0));
    // From the middle only the travel past the top pulls.
    page.finger("feed", 160);
    assert_eq!(page.state(), at("1", "0"));
    // A window that loses the finger forgets it.
    page.pull("feed", -160., Puller::Finger);
    page.send(Input::Cancel);
    page.pull("feed", 0., Puller::Lifted);
    assert_eq!((page.state(), page.sign()), (at("1", "0"), 0));
}

/// The reports of Windows for one finger at 192 DPI, as heights in the window.
fn recorded(page: &mut Page, held: &[i32], rolled: &[i32]) {
    let [x, y, ..] = bounds(&page.display, "feed");
    let mut finger = None;
    let all: Vec<_> = held.iter().chain(rolled).collect();
    for (i, down) in all.iter().enumerate() {
        let report = Report {
            at: (x + 40, y + 10 + **down),
            begins: i == 0,
            lifted: i >= held.len(),
            ends: i + 1 == all.len(),
        };
        page.send(Finger::pan(&mut finger, report, 192));
    }
    assert!(finger.is_none());
}

#[test]
fn the_reports_of_a_pan_pull_scroll_and_roll_the_page() {
    let mut page = feed("refresh=reload");
    // 128 layout pixels are 256 of this window.
    recorded(&mut page, &[0, 60, 120, 180, 256], &[256]);
    assert_eq!(page.state(), at("1", "0"));
    recorded(&mut page, &[0, 60, 120, 180, 254], &[254]);
    assert_eq!(page.state(), at("1", "0"));
    // The momentum scrolls on, also far above and below the page.
    recorded(&mut page, &[0, -40, -80], &[-200, -280, -320, -320]);
    assert_eq!(page.state(), at("1", "160"));
    recorded(&mut page, &[0, 100, 200], &[600, 900, 1200]);
    assert_eq!((page.state(), page.sign()), (at("1", "0"), 0));
}

#[test]
fn a_touchpad_refreshes_when_a_new_swipe_from_the_top_rests() {
    let mut page = feed("refresh=reload");
    page.touchpad("feed", 8, -16.);
    page.wait(119);
    assert_eq!(page.state(), at("0", "0"));
    page.wait(1);
    assert_eq!((page.state(), page.sign()), (at("1", "0"), 0));
    page.wait(1000);
    page.touchpad("feed", 7, -16.);
    page.wait(1000);
    assert_eq!(page.state(), at("1", "0"), "a short swipe asks nothing");

    // The momentum of a swipe that scrolled to the top is not a pull.
    page.touchpad("feed", 10, 16.);
    page.wait(1000);
    assert_eq!(page.state(), at("1", "160"));
    page.touchpad("feed", 40, -16.);
    assert_eq!(page.sign(), 0);
    page.wait(1000);
    assert_eq!(page.state(), at("1", "0"));
    // Nor is a wheel that turns at the top, however far.
    let [x, y, ..] = bounds(&page.display, "feed");
    for _ in 0..40 {
        page.wait(16);
        page.send(Input::Wheel(x + 20, y + 20, -48.));
    }
    assert_eq!(page.sign(), 0);
    page.wait(1000);
    assert_eq!(page.state(), at("1", "0"));
    assert_eq!(page.display.host.rest_due(), None);
}

#[test]
fn the_sign_shows_what_is_pending_and_a_second_pull_does_nothing() {
    let mut page = feed("refresh=reload refreshing=busy");
    page.click("load");
    assert!(page.sign() > 600, "{}", page.sign());
    page.finger("feed", 320);
    page.touchpad("feed", 20, -16.);
    page.wait(1000);
    page.key("F5");
    assert_eq!(page.state(), at("0", "0"));
    assert!(page.sign() > 600);
    page.click("loaded");
    assert_eq!(page.sign(), 0);
    page.finger("feed", 128);
    page.focus("feed");
    page.key("F5");
    assert_eq!(page.state(), at("2", "0"));
    // A pull that the app overtakes asks nothing more.
    page.pull("feed", -160., Puller::Finger);
    page.click("load");
    page.pull("feed", 0., Puller::Lifted);
    assert_eq!(page.state(), at("2", "0"));
}

const KEYS: &str = r##"component App:
  state asked = ""
  state off = false
  state field = ""
  action first:
    asked = `${asked}first `
  action second:
    asked = `${asked}second `
  action inner:
    asked = `${asked}inner `
  action show:
    showModal("above")
  action turn:
    off = !off
  action type(value: string):
    field = value
  view:
    column width=400:
      button "Away" press=show testId="away"
      button "Off" press=turn testId="off"
      dialog id="above" aria-label="Above":
        text "Above"
      text asked testId="asked"
      scroll testId="first" height=60 width=240 refresh=first disabled=off:
        text "First"
      scroll testId="second" height=160 width=240 refresh=second:
        button "In" testId="in"
        input type="text" value=field input=type aria-label="Field" testId="field"
        scroll testId="plain" height=40 width=200:
          column height=90 width=200 flex-shrink=0
        scroll testId="inner" height=40 width=200 refresh=inner:
          text "Inner"
"##;

#[test]
fn f5_refreshes_what_has_the_focus_or_the_first_scroller() {
    let mut page = Page::open(KEYS);
    page.key("F5");
    for (focus, heard) in [
        ("in", "first second"),
        ("field", "first second second"),
        ("away", "first second second"),
    ] {
        page.focus(focus);
        page.key("F5");
        assert_eq!(page.text("asked"), heard, "{focus}");
    }
    // A key that is held, or has others with it, is not a press of F5.
    page.focus("in");
    page.send(Input::Stroke("F5", Held::default(), true));
    let shift = Held {
        shift: true,
        ..Held::default()
    };
    page.send(Input::Stroke("F5", shift, false));
    assert_eq!(page.text("asked"), "first second second");
}

#[test]
fn what_is_disabled_or_behind_a_dialog_does_not_refresh() {
    let mut page = Page::open(KEYS);
    page.click("off");
    page.display.host.set_focus(None);
    page.finger("first", 128);
    assert_eq!(page.text("asked"), "");
    page.key("F5");
    assert_eq!(page.text("asked"), "second", "the first that can refresh");
    page.click("away");
    page.finger("second", 128);
    page.key("F5");
    page.display.host.set_focus(None);
    page.key("F5");
    assert_eq!(page.text("asked"), "second");
}

#[test]
fn a_finger_pans_only_what_refreshes_and_keeps_no_press() {
    let pages = [
        ("refresh=reload refreshing=busy", "", true),
        ("", "", false),
        ("refresh=reload", " pan=drag", false),
        ("refresh=reload", " pointerdown=press", false),
        ("refresh=reload", " cursor=\"pointer\"", true),
    ];
    for (hears, row, pans) in pages {
        let actions = "  action drag(dx: number, dy: number):\n    at = dy\n  action press:\n    at = 1\n  view:";
        let source = FEED.replace("HEARS", hears).replace("  view:", actions);
        let source = source.replace("flex-shrink=0", &format!("flex-shrink=0{row}"));
        let mut page = Page::open(&source);
        let [x, y, ..] = bounds(&page.display, "feed");
        let targets = page.display.targets();
        assert_eq!(targets.pans(x + 9, y + 9), pans, "{hears}{row}");
        assert!(!targets.pans(x + 9, y - 9), "above the scroller");
        page.click("load");
        assert_eq!(targets.pans(x + 9, y + 9), pans, "{hears}{row}, pending");
    }
}

#[test]
fn a_finger_on_a_slider_a_field_or_a_scroll_bar_keeps_its_drag() {
    let page = Page::open(
        r#"component App:
  state level = 5
  state name = ""
  state asked = 0
  action reload:
    asked = asked + 1
  action set(next: string):
    name = next
  action slide(next: number):
    level = next
  view:
    column width=400:
      scroll testId="feed" height=200 width=240 refresh=reload:
        input type="range" min="0" max="10" value=level input=slide testId="slider" aria-label="Level" height=40
        input type="range" min="0" max="10" value=level input=slide disabled=true testId="off" aria-label="Fixed" height=40
        input value=name input=set testId="field" aria-label="Name" height=40
        button "Press" press=reload testId="button" height=40
        column height=900 flex-shrink=0
"#,
    );
    let targets = page.display.targets();
    let pans = |name: &str| {
        let [x, y, w, h] = bounds(&page.display, name);
        targets.pans(x + w / 2, y + h / 2)
    };
    assert!(!pans("slider"));
    assert!(!pans("field"));
    assert!(pans("off") && pans("button"));
    let [x, y, w, h] = bounds(&page.display, "feed");
    assert!(!targets.pans(x + w - 4, y + h / 2), "the scroll bar");
}

#[test]
fn a_pull_goes_to_the_innermost_scroller_whose_content_is_at_the_top() {
    let mut page = Page::open(KEYS);
    page.finger("inner", 128);
    assert_eq!(page.text("asked"), "inner");
    page.finger("plain", 128);
    assert_eq!(page.text("asked"), "inner second");
    let [x, y, ..] = bounds(&page.display, "plain");
    page.send(Input::Wheel(x + 9, y + 9, 50.));
    page.pull("plain", -25., Puller::Finger);
    page.pull("plain", 0., Puller::Lifted);
    assert_eq!(page.text("asked"), "inner second");
}

#[test]
fn a_virtual_list_refreshes_by_pull_and_by_key() {
    let source = FEED.replace("HEARS", "refresh=reload").replace(
        "scroll id",
        r#"list virtualized=true estimated-item-height=60 listStyle="none" id"#,
    );
    let mut page = Page::open(&source);
    page.finger("feed", 128);
    assert_eq!(page.state(), at("1", "0"));
    page.key("F5");
    assert_eq!(page.state(), at("2", "0"));
}

#[test]
fn a_key_that_the_app_hears_is_not_taken() {
    let app = |chord: &str, more: &str| {
        Page::open(
            &FEED
                .replace("HEARS", "refresh=reload")
                .replace(
                    "press=down",
                    &format!("press=down aria-keyshortcuts=\"{chord}\""),
                )
                .replace("column width=400:", &format!("column width=400{more}:")),
        )
    };
    let mut page = app("F5", "");
    page.key("F5");
    assert_eq!(page.state(), at("0", "100"));
    let mut editing =
        Page::open(&KEYS.replace("press=show", r#"press=inner aria-keyshortcuts="F5""#));
    editing.click("field");
    let field = editing.display.forms().active.unwrap().face.field;
    let key = editing
        .display
        .targets()
        .field_key(field, "F5", Held::default(), false);
    editing.display.deliver(key, |frame, _| Ok(frame)).unwrap();
    assert_eq!(
        editing.text("asked"),
        "inner",
        "the shortcut wins while editing"
    );
    let mut page = app("F6", "");
    page.key("F5");
    assert_eq!(page.state(), at("1", "0"));
}

#[test]
fn an_app_without_refresh_has_no_pull() {
    let mut page = feed("");
    page.finger("feed", 320);
    page.touchpad("feed", 20, -16.);
    page.key("F5");
    assert_eq!((page.state(), page.sign()), (at("0", "0"), 0));
    page.pull("feed", 48., Puller::Touchpad);
    page.pull("feed", 48., Puller::Finger);
    assert_eq!(page.state(), at("0", "96"));
}
