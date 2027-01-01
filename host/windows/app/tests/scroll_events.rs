//! `scroll`, `scrollend` and `scrollsnapchange` in the window that paints itself (LLP 1271.005).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{Display, Held, Input};
use exact_windows_app::Standard;
use std::time::{Duration, Instant};
use support::*;

/// A display whose clock for the end of a movement only the test moves.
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

    fn wheel(&mut self, name: &str, by: f32) {
        let [x, y, w, h] = bounds(&self.display, name);
        self.send(Input::Wheel(x + w / 2, y + h / 2, by));
    }

    fn log(&self) -> String {
        let log = self.display.host.text("log").unwrap_or_default();
        log.trim().to_owned()
    }

    /// What the app heard since the last call, at once and after the scroller rested.
    fn heard(&mut self) -> (String, String) {
        let before = self.log();
        self.wait(119);
        assert_eq!(self.log(), before, "nothing ends within 120 ms");
        self.wait(1);
        let after = self.log();
        let (_, end) = after.split_at(before.len());
        let end = end.trim().to_owned();
        self.wait(1000);
        assert_eq!(self.log(), after, "a rest is told once");
        assert_eq!(self.display.host.rest_due(), None);
        self.click("clear");
        (before, end)
    }
}

fn pair(moves: &str, end: &str) -> (String, String) {
    (moves.into(), end.into())
}

const FEED: &str = r#"component App:
  state log = ""
  state rows = 10
  action moved(x: number, y: number):
    log = `${log}${x},${y} `
  action ended:
    log = `${log}end `
  action by(y: number):
    scrollBy("feed", 0, y)
  action twice:
    scrollBy("feed", 0, 30)
    scrollBy("feed", 0, 30)
  action clear:
    log = ""
  action fewer:
    rows = 5
  view:
    column width=400:
      row height=40:
        button "Clear" press=clear testId="clear"
        button "By" press=by(70) testId="by"
        button "Up" press=by(-90000) testId="up"
        button "Twice" press=twice testId="twice"
        button "Fewer" press=fewer testId="fewer"
      scroll id="feed" testId="feed" aria-label="Feed" tabindex=0 height=200 width=200 HEARS:
        for n in range(rows) key=n:
          column height=60 width=200 flex-shrink=0
      text log testId="log"
"#;

fn feed(hears: &str) -> Page {
    Page::open(&FEED.replace("HEARS", hears))
}

/// The bar of the feed is 12 wide. Its thumb is 200 * 200 / 600 long and leaves 133 to travel.
#[test]
fn every_way_to_scroll_tells_the_offsets_and_one_end() {
    let mut page = feed("scroll=moved scrollend=ended");
    assert_eq!(page.heard(), pair("", ""));
    // Two turns of the wheel, 100 ms apart, are one movement.
    page.wheel("feed", 48.);
    page.wait(100);
    page.wheel("feed", 48.);
    assert_eq!(page.heard(), pair("0,48 0,96", "end"));
    page.click("by");
    assert_eq!(page.heard(), pair("0,166", "end"));
    page.click("twice");
    let (moves, end) = page.heard();
    assert!(moves.ends_with("0,226"), "{moves}");
    assert_eq!(end, "end");
    page.click("up");
    assert_eq!(page.heard(), pair("0,0", "end"));
    // Keys.
    let feed = page.display.host.find("feed");
    page.display.host.set_focus(feed);
    page.send(Input::Stroke("End", Held::default(), false));
    assert_eq!(page.heard(), pair("0,400", "end"));
    // Nothing moves past the end.
    page.send(Input::Stroke("End", Held::default(), false));
    page.wheel("feed", 48.);
    page.click("by");
    assert_eq!(page.heard(), pair("", ""));
    page.click("up");
    page.heard();
    // The bar moves the feed for as long as it is held.
    let [x, y, w, _] = bounds(&page.display, "feed");
    page.send(Input::MouseDown(x + w - 6, y + 10, Held::default()));
    let to = |down| {
        Input::MouseMove(
            x + w - 6,
            y + 10 + down,
            Held::default(),
            exact_windows::Button::Down,
        )
    };
    page.send(to(133));
    page.wait(1000);
    assert_eq!(page.log(), "0,400");
    page.send(to(0));
    page.wait(1000);
    assert_eq!(page.log(), "0,400 0,0");
    page.send(to(133));
    page.send(Input::MouseUp(x + w - 6, y + 143, Held::default()));
    assert_eq!(page.heard(), pair("0,400 0,0 0,400", "end"));
}

#[test]
fn a_reveal_and_a_sideways_turn_tell_a_move_and_an_end() {
    let page = |attributes: &str, rows: &str, reveal: &str| {
        Page::open(&format!(
            r#"component App:
  state log = ""
  action moved(x: number, y: number):
    log = `${{log}}${{x}},${{y}} `
  action snapped(e: SnapEvent):
    log = `${{log}}${{e.snapTargetInline?.id ?? "-"}} `
  action ended:
    log = `${{log}}end `
  action seek:
    scrollIntoView({reveal})
  action clear:
    log = ""
  view:
    column width=400:
      row height=40:
        button "Clear" press=clear testId="clear"
        button "Seek" press=seek testId="seek"
      {attributes} testId="box" width=200 height=200 scroll=moved scrollend=ended:
        for n in range(1000) key=n:
          {rows}
      text log testId="log"
"#
        ))
    };
    let mut plain = page(
        r#"scroll id="box""#,
        "column id=`row-${n}` height=20 flex-shrink=0",
        r#""row-50", block="start""#,
    );
    let mut keyed = page(
        r#"list id="box" virtualized=true listStyle="none" estimated-item-height=20"#,
        "column height=20",
        r#""box", 50, block="start""#,
    );
    for page in [&mut plain, &mut keyed] {
        page.click("seek");
        assert_eq!(page.heard(), pair("0,1000", "end"));
        // The row is there already.
        page.click("seek");
        assert_eq!(page.heard(), pair("", ""));
    }
    let mut cards = page(
        r#"scroll id="box" display="flex" flex-direction="row" overflow-x="scroll" overflow-y="hidden" scroll-snap-type="x mandatory" scrollsnapchange=snapped"#,
        r#"column id=`card-${n}` width=200 height=200 flex-shrink=0 scroll-snap-align="start""#,
        r#""card-3", inline="start""#,
    );
    cards.click("seek");
    assert_eq!(cards.heard(), pair("600,0", "card-3 end"));
    let [x, y, ..] = bounds(&cards.display, "box");
    cards.send(Input::Pan(x + 9, y + 9, 120.));
    assert_eq!(cards.heard(), pair("800,0", "card-4 end"));
}

#[test]
fn an_end_needs_no_scroll_action_and_a_scroll_action_no_end() {
    let mut page = feed("scrollend=ended");
    page.wheel("feed", 48.);
    page.wheel("feed", 48.);
    assert_eq!(page.heard(), pair("", "end"));
    let mut page = feed("scroll=moved");
    page.wheel("feed", 48.);
    assert_eq!(page.display.host.rest_due(), None);
    assert_eq!(page.heard(), pair("0,48", ""));
}

#[test]
fn a_shorter_page_tells_the_offset_that_it_leaves() {
    let mut page = feed("scroll=moved scrollend=ended");
    page.click("by");
    page.click("by");
    page.click("by");
    assert_eq!(page.heard(), pair("0,70 0,140 0,210", "end"));
    // Layout moved it, which is no movement with an end.
    page.click("fewer");
    assert_eq!(page.heard(), pair("0,100", ""));
}

/// The offsets of a right-to-left shelf count down from 0 at its right edge.
#[test]
fn a_right_to_left_shelf_tells_a_new_width_only_if_its_offset_changes() {
    let mut page = Page::open(
        r#"component App:
  state log = ""
  state cards = 3
  action moved(x: number, y: number):
    log = `${log}${x} `
  action by(d: number):
    scrollBy("shelf", d, 0)
  action hold(n: number):
    cards = n
  action clear:
    log = ""
  view:
    column width=400:
      row height=40:
        button "Clear" press=clear testId="clear"
        button "On" press=by(-200) testId="on"
        button "Two" press=hold(2) testId="two"
        button "Four" press=hold(4) testId="four"
        button "Five" press=hold(5) testId="five"
      scroll id="shelf" direction="rtl" display="flex" flex-direction="row" width=200 height=100 overflow-x="scroll" overflow-y="hidden" scroll=moved:
        for n in range(cards) key=n:
          column width=200 height=100 flex-shrink=0
      text log testId="log"
"#,
    );
    page.click("on");
    page.click("on");
    assert_eq!(page.heard(), pair("-200 -400", ""));
    // It stays at the left end, which is nearer to the start now.
    page.click("two");
    assert_eq!(page.heard(), pair("-200", ""));
    // It returns to where it was read, and then more cards arrive beyond the left edge.
    page.click("four");
    assert_eq!(page.heard(), pair("-400", ""));
    page.click("five");
    assert_eq!(page.heard(), pair("", ""));
}

/// The button comes up over an older frame than the one that the drag just showed.
#[test]
fn a_scroll_bar_released_while_a_frame_is_shown_ends_the_movement() {
    let mut page = feed("scroll=moved scrollend=ended");
    let [x, y, w, _] = bounds(&page.display, "feed");
    let keys = Held::default();
    page.send(Input::MouseDown(x + w - 6, y + 10, keys));
    let up = Input::MouseUp(x + w - 6, y + 143, keys);
    let up = page.display.targets().capture(up);
    let held = exact_windows::Button::Down;
    page.send(Input::MouseMove(x + w - 6, y + 143, keys, held));
    page.display.deliver(up, |frame, _| Ok(frame)).unwrap();
    assert_eq!(page.heard(), pair("0,400", "end"));
}

/// The frames that a turn of the wheel and the time after it draw.
fn frames(hears: &str) -> usize {
    let mut page = feed(hears);
    let mut shown = 0;
    let [x, y, ..] = bounds(&page.display, "feed");
    for (input, wait) in [(Input::Wheel(x + 9, y + 9, 48.), 0), (Input::Tick, 500)] {
        page.now += Duration::from_millis(wait);
        page.display.host.rest_clock(page.now);
        let message = page.display.targets().capture(input);
        let show = |frame, _| {
            shown += 1;
            Ok(frame)
        };
        page.display.deliver(message, show).unwrap();
    }
    if hears.is_empty() {
        assert_eq!(page.display.host.rest_due(), None);
    }
    shown
}

#[test]
fn an_app_that_hears_nothing_draws_and_wakes_no_more() {
    assert_eq!(frames(""), 1);
    assert!(frames("scroll=moved scrollend=ended") > 1);
}

#[test]
fn a_virtualized_list_tells_where_it_opens_and_each_move() {
    let list = |options: &str| {
        Page::open(&format!(
            r#"component App:
  state log = ""
  state last = 1000
  action moved(x: number, y: number, e: ScrollEvent):
    log = `${{log}}${{y}}:${{e.firstVisibleKey ?? "-"}} `
  action ended:
    log = `${{log}}end `
  action add:
    last = last + 1
  action clear:
    log = ""
  view:
    column width=400:
      row height=40:
        button "Clear" press=clear testId="clear"
        button "Add" press=add testId="add"
      list id="rows" testId="rows" virtualized=true listStyle="none" estimated-item-height=20 height=200 width=200 scroll=moved scrollend=ended {options}:
        for n in range(last) key=n:
          column height=20
      text log testId="log"
"#
        ))
    };
    let mut page = list("");
    assert_eq!(page.heard(), pair("", ""));
    page.wheel("rows", 48.);
    page.wheel("rows", 4800.);
    assert_eq!(page.heard(), pair("48:2 4848:242", "end"));
    let mut page = list(r#"scroll-start="end" scrollFollowEnd=true"#);
    assert_eq!(page.heard(), pair("19800:990", ""));
    page.click("add");
    assert_eq!(page.heard(), pair("19820:991", ""));
}

fn shelf(axis: &str, direction: &str) -> Page {
    let (row, x, y) = match axis {
        "x" => ("row", "scroll", "hidden"),
        _ => ("column", "hidden", "scroll"),
    };
    Page::open(&format!(
        r#"component App:
  state log = ""
  state books = ["Dune", "Emma", "Ulysses", "Walden"]
  action settled(e: SnapEvent):
    log = `${{log}}${{e.snapTargetBlock?.id ?? "-"}}/${{e.snapTargetInline?.id ?? "-"}}:${{e.snapTargetInline?.key ?? "-"}} `
  action ended:
    log = `${{log}}end `
  action by(d: number):
    scrollBy("shelf", d, d)
  action front:
    books = ["Aeneid"].concat(books)
  action drop:
    books = books.filter((b) => b != "Dune")
  action clear:
    log = ""
  view:
    column width=400:
      row height=40:
        button "Clear" press=clear testId="clear"
        button "On" press=by(100) testId="on"
        button "Back" press=by(-100) testId="back"
        button "Front" press=front testId="front"
        button "Drop" press=drop testId="drop"
      scroll id="shelf" testId="shelf" direction="{direction}" display="flex" flex-direction="{row}" width=200 height=200 overflow-x="{x}" overflow-y="{y}" scroll-snap-type="{axis} mandatory" scrollsnapchange=settled scrollend=ended:
        for name in books key=name:
          column id=name width=200 height=200 flex-shrink=0 scroll-snap-align="start"
      text log testId="log"
"#
    ))
}

#[test]
fn a_shelf_names_the_card_that_it_rests_on_before_the_end() {
    let mut page = shelf("x", "ltr");
    assert_eq!(page.heard(), pair("", ""));
    page.click("on");
    assert_eq!(page.heard(), pair("", "-/Emma:Emma end"));
    // Back where it was, it rests on the same card.
    page.click("on");
    page.click("back");
    assert_eq!(page.heard(), pair("", "end"));
    // Of a movement over several cards only the last is told.
    page.click("on");
    page.click("on");
    assert_eq!(page.heard(), pair("", "-/Walden:Walden end"));

    let mut page = shelf("y", "ltr");
    page.wheel("shelf", 48.);
    assert_eq!(page.heard(), pair("", "Emma/-:- end"));
    page.wheel("shelf", -48.);
    assert_eq!(page.heard(), pair("", "Dune/-:- end"));

    // The first card is at the right.
    let mut page = shelf("x", "rtl");
    page.click("back");
    assert_eq!(page.heard(), pair("", "-/Emma:Emma end"));
}

#[test]
fn a_change_of_the_cards_alone_is_told_when_the_next_scroll_ends() {
    let mut page = shelf("x", "ltr");
    page.click("drop");
    assert_eq!(page.heard(), pair("", ""));
    page.click("on");
    page.click("back");
    assert_eq!(page.heard(), pair("", "-/Emma:Emma end"));
    // A card in front of the one shown takes its place, and the scroll goes back to that one.
    page.click("front");
    assert_eq!(page.heard(), pair("", ""));
    page.click("on");
    assert_eq!(page.heard(), pair("", "end"));
}

#[test]
fn a_scroller_that_leaves_before_it_rests_tells_nothing() {
    for (heard, log) in [
        ("scrollend=gone", ""),
        ("scrollsnapchange=gone scrollend=ended", "gone"),
    ] {
        let mut page = Page::open(&format!(
            r#"component App:
  state log = ""
  state on = true
  action gone:
    log = `${{log}}gone `
    on = false
  action ended:
    log = `${{log}}end `
  action hide:
    on = false
  view:
    column width=400:
      button "Hide" press=hide testId="hide"
      if on:
        scroll testId="shelf" height=100 width=200 scroll-snap-type="y mandatory" {heard}:
          for n in range(5) key=n:
            column width=200 height=100 flex-shrink=0 scroll-snap-align="start"
      text log testId="log"
"#
        ));
        page.wheel("shelf", 48.);
        if log.is_empty() {
            page.click("hide");
        }
        page.wait(120);
        page.wait(1000);
        assert_eq!(page.log(), log, "{heard}");
        assert_eq!(page.display.host.rest_due(), None);
    }
}

/// The outer card starts first and holds the inner one. At the end of the range both rest there.
#[test]
fn of_two_cards_at_the_end_the_first_along_the_axis_is_named() {
    for (direction, side) in [("ltr", "left"), ("rtl", "right")] {
        let mut page = Page::open(&format!(
            r#"component App:
  state log = ""
  action settled(e: SnapEvent):
    log = `${{log}}${{e.snapTargetInline?.id ?? "-"}} `
  action on:
    scrollBy("shelf", {by}, 0)
  action clear:
    log = ""
  view:
    column width=400:
      row height=40:
        button "Clear" press=clear testId="clear"
        button "On" press=on testId="on"
      scroll id="shelf" direction="{direction}" display="flex" flex-direction="row" width=200 height=200 overflow-x="scroll" overflow-y="hidden" scroll-snap-type="x mandatory" scrollsnapchange=settled:
        column id="first" width=200 height=200 flex-shrink=0 scroll-snap-align="start"
        column width=100 height=200 flex-shrink=0
        column id="outer" position="relative" width=100 height=200 flex-shrink=0 scroll-snap-align="start":
          column id="inner" position="absolute" top=0 {side}=20 width=40 height=40 scroll-snap-align="start"
      text log testId="log"
"#,
            by = if direction == "ltr" { 200 } else { -200 },
        ));
        page.click("on");
        assert_eq!(page.heard(), pair("", "outer"), "{direction}");
    }
}

#[test]
fn the_first_cards_are_no_change_when_they_arrive_during_a_scroll() {
    let mut page = Page::open(
        r#"component App:
  state log = ""
  state cards = 0
  action settled(e: SnapEvent):
    log = `${log}${e.snapTargetBlock?.id ?? "-"} `
  action ended:
    log = `${log}end `
  action arrive:
    cards = 5
  action clear:
    log = ""
  view:
    column width=400:
      row height=40:
        button "Clear" press=clear testId="clear"
        button "Arrive" press=arrive testId="arrive"
      scroll testId="shelf" width=200 height=200 scroll-snap-type="y mandatory" scrollsnapchange=settled scrollend=ended:
        for n in range(cards) key=n:
          column id=`card-${n}` height=200 flex-shrink=0 scroll-snap-align="start"
        column height=600 flex-shrink=0
      text log testId="log"
"#,
    );
    page.wheel("shelf", 48.);
    page.click("arrive");
    assert_eq!(page.heard(), pair("", "end"));
    page.wheel("shelf", 48.);
    assert_eq!(page.heard(), pair("", "card-1 end"));
}

#[test]
fn a_card_reached_from_no_card_is_a_change_also_if_the_page_changes_meanwhile() {
    let mut page = Page::open(
        r#"component App:
  state log = ""
  state more = false
  action settled(e: SnapEvent):
    log = `${log}${e.snapTargetBlock?.id ?? "-"} `
  action add:
    more = true
  action clear:
    log = ""
  view:
    column width=400:
      row height=40:
        button "Clear" press=clear testId="clear"
        button "Add" press=add testId="add"
      scroll testId="shelf" width=200 height=200 scroll-snap-type="y proximity" scrollsnapchange=settled:
        column height=500 flex-shrink=0
        column id="card" height=200 flex-shrink=0 scroll-snap-align="start"
        if more:
          column height=200 flex-shrink=0
      text log testId="log"
"#,
    );
    page.wheel("shelf", 500.);
    page.click("add");
    assert_eq!(page.heard(), pair("", "card"));
}

/// A feed that a dialog, another page or `inert` covers.
const COVERED: &str = r#"routes nav:
  home "/":
    item "/item"

component App:
  state log = ""
  state rows = 10
  state locked = false
  action moved(x: number, y: number):
    log = `${log}${y} `
  action settled(e: SnapEvent):
    log = `${log}${e.snapTargetBlock?.id ?? "-"} `
  action ended:
    log = `${log}end `
  action dialog:
    showModal("ask")
  action page:
    nav = push(nav, "/item")
  action lock:
    locked = true
  action free:
    close("ask")
    locked = false
    nav = back(nav)
  action fewer:
    rows = 3
  view:
    column width="100%" height="100%":
      row height=40:
        button "Dialog" press=dialog testId="dialog"
        button "Page" press=page testId="page"
        button "Lock" press=lock testId="lock"
        button "Fewer" press=fewer testId="fewer"
        button "Free" press=free testId="free"
      text log testId="log"
      column height=300 width="100%" position="relative":
        for e in stack(nav) key=e.id:
          column navigationKey=`${e.id}` position="absolute" inset=0:
            if e.name == "home":
              column inert=locked:
                scroll testId="feed" height=100 width=200 scroll-snap-type="y mandatory" scroll=moved scrollsnapchange=settled scrollend=ended:
                  for n in range(rows) key=n:
                    column id=`row-${n}` height=100 flex-shrink=0 scroll-snap-align="start"
      dialog id="ask" aria-label="Ask":
        button "Fewer" press=fewer testId="ask-fewer"
        button "Free" press=free testId="ask-free"
"#;

#[test]
fn a_movement_ends_when_something_covers_the_scroller_meanwhile() {
    for cover in ["dialog", "page", "lock"] {
        let mut page = Page::open(COVERED);
        page.wheel("feed", 48.);
        page.click(cover);
        assert_eq!(page.log(), "100", "{cover}");
        page.wait(120);
        page.wait(1000);
        assert_eq!(page.log(), "100 row-1 end", "{cover}");
    }
}

#[test]
fn a_covered_scroller_that_the_layout_moves_tells_it_once_uncovered() {
    for cover in ["dialog", "page", "lock"] {
        let mut page = Page::open(COVERED);
        page.wheel("feed", 500.);
        page.wait(120);
        assert_eq!(page.log(), "500 row-5 end");
        page.click(cover);
        for name in ["fewer", "free"] {
            match cover {
                "dialog" => page.click(&format!("ask-{name}")),
                _ => page.click(name),
            }
        }
        page.wait(1000);
        assert_eq!(page.log(), "500 row-5 end 200", "{cover}");
    }
}

#[test]
fn a_new_list_returns_to_the_saved_row_when_it_hears_its_size() {
    let mut page = Page::open(
        r#"component App:
  state keys: string[100] = range(24).map(i => `entry-${i + 1}`)
  state detail = ""
  state anchor = ""
  state within = 0
  state restoring = false
  state top = 0
  action remember(x: number, y: number, e: ScrollEvent):
    top = y
    if !restoring:
      anchor = e.firstVisibleKey ?? ""
      within = e.firstVisibleOffset
  action openEntry(key: string):
    detail = key
  action back:
    keys = ["new"].concat(keys)
    detail = ""
    restoring = true
  action restore(width: number, height: number):
    if restoring && height > 0:
      if keys.includes(anchor):
        scrollIntoView("entries", anchor, block="start", offset=within, behavior="instant")
      restoring = false
  view:
    column:
      if detail == "":
        list id="entries" testId="entries" virtualized=true listStyle="none" height=240 estimated-item-height=40 scroll=remember resize=restore:
          for key in keys key=key:
            button key testId=key height=40 press=openEntry(key)
      else:
        button "Back" testId="back" press=back
      text `${top}` testId="top"
"#,
    );
    page.wheel("entries", 410.);
    page.wait(1000);
    let top = |page: &Page| -> f64 {
        let text = page.display.host.text("top").unwrap();
        text.parse().unwrap()
    };
    let before = top(&page);
    assert!(before > 400., "{before}");
    page.click("entry-12");
    page.click("back");
    page.wait(1000);
    // The same row is at the top, below one more row.
    assert_eq!(top(&page), before + 40.);
}
