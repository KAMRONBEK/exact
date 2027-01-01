//! A container hears a press before what is in it. Chromium gives the same logs for the same mouse,
//! except where a test says so.
use super::*;

/// The page of the iOS and the Android test, whose rows are 30 pixels high here. A scroller of GTK
/// is at least 46 high, and keeps its 50.
fn rows() -> exact_plan::Plan {
    let page = include_str!("../../../../../apple/tool/tests/gestures/down-capture/app.contract");
    let page = page.replace("height=50", "height=30");
    let page = page.replace("scroll height=30", "scroll height=50");
    contract::compile(&page.replace("text log testId=\"log\"", "text `Log ${log}.`")).unwrap()
}

/// Where a row begins.
fn top(row: usize) -> f32 {
    80. + 30. * row as f32 + if row > 5 { 20. } else { 0. }
}

/// What a press of each row logs, from the top.
const ROWS: [&str; 11] = [
    "card M I D P",
    "stop M P",
    "prevent M I D P",
    "off M I D",
    "plain M I",
    "scroll",
    "pass P",
    "blocked",
    "group",
    "move D",
    "inside D",
];

async fn press_rows() {
    // A button that hears the pointer draws its own text.
    let hand = Hand::opened("Pass").await;
    for (row, log) in ROWS.iter().enumerate() {
        at(&hand, top(row), [60., 15.], &["click", "1"]).await;
        logs(&hand, log).await;
    }
    // The other buttons of a mouse are no press.
    at(&hand, top(0), [60., 15.], &["click", "2", "click", "3"]).await;
    // A finger on a disabled button.
    for (row, log) in [(3, ROWS[3]), (7, ROWS[7]), (0, ROWS[0])] {
        let place = [60., top(row) + 15.];
        touch(&hand, gdk::EventType::TouchBegin, FINGER, place).await;
        // A second finger on the plain box is no press of its own.
        let second = [60., top(4) + 15.];
        touch(&hand, gdk::EventType::TouchBegin, FINGER + 1, second).await;
        touch(&hand, gdk::EventType::TouchEnd, FINGER + 1, second).await;
        touch(&hand, gdk::EventType::TouchEnd, FINGER, place).await;
        logs(&hand, log).await;
    }
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_container_hears_a_press_before_its_child_in_a_real_window() {
    let name =
        "contacts::tests::captures::seeded_a_container_hears_a_press_before_its_child_in_a_real_window";
    in_window(name, rows(), press_rows());
}

/// Each row is 40 high, but the scroller is 60. The log takes the ends of a press too.
const PLACES: &str = r#"component App:
  state log = ""
  state lower = false
  action clear:
    log = ""
    lower = false
  action hear(what: string, e: PointerEvent):
    log = `${log}${what} ${e.target} ${round(e.offsetX)},${round(e.offsetY)}; `
  action say(what: string):
    log = `${log}${what}; `
  action lowers(e: PointerEvent):
    lower = true
    log = `${log}lowers ${round(e.offsetY)}; `
  view:
    column width=400 height=400:
      text "Page" width=100 height=40
      column pointerdowncapture=hear("field") width=400 height=40:
        input id="name" aria-label="Name" value="" width=200 height=40
      column pointerdowncapture=hear("range") width=400 height=40:
        input id="level" type="range" value=50 aria-label="Level" pointerdown=hear("level") width=200 height=40
      box width=92 height=32 pointerdowncapture=hear("edge") id="edge" border="4px solid red"
      scroll height=60 width=200 pointerdowncapture=hear("list"):
        box id="tall" width=100 height=60
        box id="second" width=100 height=60 pointerdowncapture=hear("row") pointerdown=hear("down")
      column width=200 height=40 pointerdowncapture=hear("around") pointerup=say("up"):
        button "Fixed" id="fixed" position="fixed" left=300 top=0 width=80 height=30 disabled=true
        text "Around" width=100 height=40
      column width=200 height=30 pointerdowncapture=hear("first") pointerdown=hear("nearest"):
        box id="moves" width=100 height=30 pointerup=say("up")
      row:
        button "Open" commandfor="card" command="show-modal" width=100 height=30
        button "Clear" press=clear width=100 height=30
      column width=200 height=(lower ? 80 : 40) padding-top=(lower ? 40 : 0) pointerdowncapture=lowers:
        box id="low" width=100 height=40 pointerdowncapture=hear("inner") pointerdown=hear("box")
      text `Log ${log}.`
      dialog id="card" aria-label="Card" pointerdowncapture=hear("dialog"):
        text "Inside" width=200 height=40
        button "Close" commandfor="card" command="close"
"#;

fn scrollers(widget: &Widget, found: &mut Vec<ScrolledWindow>) {
    found.extend(widget.downcast_ref::<ScrolledWindow>().cloned());
    let children = std::iter::successors(widget.first_child(), WidgetExt::next_sibling);
    children.for_each(|child| scrollers(&child, found));
}

/// Wait until the window has placed what says `text`, which it shows first.
async fn placed(hand: &Hand, text: &str) {
    hand.shows(text).await;
    let words = labelled(hand.0.upcast_ref(), text).unwrap();
    while words.width() == 0 {
        glib::timeout_future(std::time::Duration::from_millis(20)).await;
    }
}

async fn press_places() {
    let hand = Hand::opened("Page").await;
    for (top, place, log) in [
        // A text field and a slider keep the press, and the container still hears it. The slider of
        // Chromium has a margin of 2 pixels.
        (40., [20., 20.], "field name 20,20; "),
        (80., [20., 20.], "range level 20,20; level level 20,20; "),
        // The offset starts at the padding edge.
        (120., [20., 20.], "edge edge 16,16; "),
        (160., [20., 20.], "list tall 20,20; "),
        // GTK shows the box away from the column that it is written in.
        // In Chromium the disabled button also sends `pointerup`.
        (0., [320., 10.], "around fixed 320,-210; "),
        (220., [20., 20.], "around 20,20; up; "),
        // Each listener keeps its place from before the first action moved it. Chromium measures
        // again for each one.
        // The box holds the press and hears no down, so the nearest listener around it does.
        (
            260.,
            [20., 20.],
            "first moves 20,20; nearest moves 20,20; up; ",
        ),
        (
            320.,
            [20., 20.],
            "lowers 20; inner low 20,20; box low 20,20; ",
        ),
    ] {
        at(&hand, top, place, &["click", "1"]).await;
        logs(&hand, log).await;
        cleared(&hand).await;
    }
    at(&hand, 160., [20., 20.], &["click", "--repeat", "9", "5"]).await;
    hand.eventually(|window| {
        let mut inner = Vec::new();
        scrollers(window.upcast_ref(), &mut inner);
        inner.iter().any(|s| s.vadjustment().value() == 60.)
    })
    .await;
    at(&hand, 160., [20., 20.], &["click", "1"]).await;
    logs(
        &hand,
        "list second 20,20; row second 20,20; down second 20,20; ",
    )
    .await;
    cleared(&hand).await;
    // The backdrop and the card are the dialog. The page behind them hears nothing.
    let open = labelled(hand.0.upcast_ref(), "Open").unwrap();
    assert!(open.parent().unwrap().activate());
    placed(&hand, "Inside").await;
    at(&hand, 40., [5., 5.], &["click", "1"]).await;
    hand.click("1", "Inside").await;
    logs_as(&hand, "dialog card; dialog card; ", |log| {
        let words: Vec<_> = log.split_inclusive(' ').collect();
        let says = |word: &&&str| !word.contains(',');
        let text: String = words.iter().filter(says).copied().collect();
        text.replace("card ", "card; ")
    })
    .await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_container_hears_presses_that_its_controls_keep_in_a_real_window() {
    let name =
        "contacts::tests::captures::seeded_a_container_hears_presses_that_its_controls_keep_in_a_real_window";
    in_window(name, contract::compile(PLACES).unwrap(), press_places());
}

const LAYERS: &str = r#"component App:
  state log = ""
  action clear:
    log = ""
  action hear(what: string, e: PointerEvent):
    log = `${log}${what} ${e.target} ${round(e.offsetX)},${round(e.offsetY)}; `
  action say(what: string):
    log = `${log}${what}; `
  action stop(e: PointerEvent):
    log = `${log}stop ${e.target}; `
    stopPropagation()
  view:
    column width=400 height=400:
      text "Page" width=100 height=40
      column pointerdowncapture=hear("around") pointerdown=hear("down") pointerup=say("up") width=300 height=40:
        button "Fixed" id="fixed" position="fixed" left=320 top=0 width=70 height=30 disabled=true
        box id="moves" pointerup=say("inner") width=200 height=40:
          input id="name" aria-label="Name" value="" width=150 height=40
      column pointerdowncapture=stop width=300 height=40:
        input id="other" aria-label="Other" value="" width=150 height=40
      input id="level" type="range" value=50 aria-label="Level" pointerdown=hear("level") width=200 height=40
      row:
        button "Panel" popovertarget="panel" width=90 height=30
        button "First" commandfor="first" command="show-modal" width=90 height=30
        button "Second" commandfor="second" command="show-modal" width=90 height=30
        button "Clear" press=clear width=90 height=30
      text `Log ${log}.`
      column pointerdowncapture=say("outside") pointerdown=say("outside"):
        column id="panel" popover="manual" width=200 height=80 pointerdowncapture=hear("panel"):
          text "Within" id="within" width=150 height=30
          button "Shut" popovertarget="panel" popovertargetaction="hide"
      dialog id="first" aria-label="First" pointerdowncapture=hear("first"):
        text "Inside" id="words" width=200 height=40
      dialog id="second" aria-label="Second" pointer-events="none":
        text "Beside" width=200 height=40
        box pointer-events="auto" pointerdowncapture=say("done"):
          button "Done" commandfor="second" command="close"
"#;

async fn press_layers() {
    use gdk::EventType::{TouchBegin, TouchEnd};
    let hand = Hand::opened("Page").await;
    // The field keeps the press and its end, also from the listener outside the box around it.
    at(&hand, 40., [20., 20.], &["click", "1"]).await;
    logs(&hand, "around name 20,20; ").await;
    cleared(&hand).await;
    // GTK shows this disabled button outside the column, which hears the down all the same.
    at(&hand, 0., [330., 10.], &["click", "1"]).await;
    logs(&hand, "around fixed 330,-30; down fixed 330,-30; ").await;
    cleared(&hand).await;
    // What stopped the press of one finger does not stop that of another.
    let (field, slider) = ([20., 100.], [20., 140.]);
    touch(&hand, TouchBegin, FINGER, field).await;
    touch(&hand, TouchBegin, FINGER + 1, slider).await;
    touch(&hand, TouchEnd, FINGER + 1, slider).await;
    touch(&hand, TouchEnd, FINGER, field).await;
    logs(&hand, "stop other; level level 20,20; ").await;
    cleared(&hand).await;
    hand.click("1", "Panel").await;
    placed(&hand, "Within").await;
    hand.click("1", "Within").await;
    logs(&hand, "panel within 75,15; ").await;
    hand.click("1", "Shut").await;
    cleared(&hand).await;
    hand.click("1", "First").await;
    placed(&hand, "Inside").await;
    hand.click("1", "Inside").await;
    logs(&hand, "first words 100,20; ").await;
    hand.key("Escape").await;
    cleared(&hand).await;
    // The closed dialog hears nothing in the next one, which itself is not under the pointer.
    hand.click("1", "Second").await;
    placed(&hand, "Beside").await;
    at(&hand, 40., [5., 5.], &["click", "1"]).await;
    hand.click("1", "Beside").await;
    hand.click("1", "Done").await;
    logs(&hand, "done; ").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_press_reaches_only_what_it_is_in_in_a_real_window() {
    let name =
        "contacts::tests::captures::seeded_a_press_reaches_only_what_it_is_in_in_a_real_window";
    in_window(name, contract::compile(LAYERS).unwrap(), press_layers());
}

const CONTROLS: &str = r#"component App:
  state log = ""
  action clear:
    log = ""
  action say(what: string):
    log = `${log}${what}; `
  view:
    column width=400 height=400:
      text "Page" width=100 height=40
      column pointerdowncapture=say("around") pointerdown=say("down") pointerup=say("up") width=300 height=200:
        input type="checkbox" aria-label="Check" width=40 height=40
        input type="checkbox" role="switch" aria-label="Loud" width=60 height=40
        select aria-label="Size" width=100 height=40:
          option "Small" value="s"
          option "Large" value="l"
        input type="checkbox" aria-label="Own" pointerdown=say("own") width=40 height=40
        button "Go" width=100 height=40
      button "Clear" press=clear width=100 height=30
      text `Log ${log}.`
"#;

async fn press_controls() {
    let hand = Hand::opened("Page").await;
    for (row, log) in [
        // GTK gives the press of each of these and its end to the control alone.
        (0, "around; "),
        (1, "around; "),
        (2, "around; "),
        (3, "around; own; "),
        (4, "around; down; up; "),
    ] {
        let top = 40. + 40. * row as f32;
        at(&hand, top, [15., 20.], &["click", "1"]).await;
        logs(&hand, log).await;
        // Closes the list of the `select`.
        hand.key("Escape").await;
        cleared(&hand).await;
    }
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_check_a_switch_and_a_select_keep_their_press_in_a_real_window() {
    let name =
        "contacts::tests::captures::seeded_a_check_a_switch_and_a_select_keep_their_press_in_a_real_window";
    in_window(name, contract::compile(CONTROLS).unwrap(), press_controls());
}
