//! A container hears a press on a control in it, and the control works as before. Chromium gives
//! the same logs for the same mouse.
use super::*;

/// Each control is 40 high.
const CONTROLS: &str = r##"component App:
  state log = ""
  state on = false
  state loud = false
  state size = "s"
  state name = "Written words"
  state level = 50
  action clear:
    log = ""
  action hear(what: string, e: PointerEvent):
    log = `${log}${what} ${e.target} ${round(e.offsetX)},${round(e.offsetY)} ${e.buttons}; `
  action picked(files: Picked[]):
    log = "picked"
  action move:
    log = `${log}move:; `
  action say(what: string):
    log = `${log}${what}; `
  view:
    column width=400 height=600:
      row height=40:
        text "Page" width=60 height=40
        button "Clear" press=clear width=80 height=40
        text `Now ${on} ${loud} ${level > 60} ${size} ${name}` width=230 height=40
      column id="all" pointerdowncapture=hear("around") pointerdown=hear("down") pointerup=hear("up") pointercancel=say("cancel") width=300 height=440:
        input type="checkbox" id="check" aria-label="Check" bind=on width=40 height=40
        input type="checkbox" role="switch" id="loud" aria-label="Loud" bind=loud width=60 height=40
        select id="size" aria-label="Size" bind=size width=100 height=40:
          option "Small" value="s"
          option "Large" value="l"
        input id="name" aria-label="Name" bind=name width=200 height=40
        textarea id="notes" aria-label="Notes" value="Long words" width=200 height=40
        input type="range" id="level" aria-label="Level" bind=level width=200 height=40
        input type="date" id="day" aria-label="Day" value="2027-01-01" width=200 height=40
        input type="file" change=picked id="file" aria-label="File" width=200 height=40
        input type="color" id="hue" aria-label="Hue" value="#336699" width=60 height=40
        input type="time" id="hour" aria-label="Hour" value="10:00" width=200 height=40
        row:
          button "Off" id="off" disabled=true width=100 height=40
          input id="shut" aria-label="Shut" value="" disabled=true width=100 height=40
          button "Go" id="go" press=say("press") width=100 height=40
      text `Log ${log}.` position="absolute" top=0 left=400 width=130
"##;

/// The controls, with the top of each in the page and where it is pressed.
const PLACES: [(&str, f32, f32); 13] = [
    ("check", 40., 20.),
    ("loud", 80., 20.),
    ("size", 120., 20.),
    ("name", 160., 20.),
    ("notes", 200., 20.),
    ("level", 240., 20.),
    ("day", 280., 20.),
    ("file", 320., 20.),
    ("hue", 360., 20.),
    ("hour", 400., 20.),
    ("off", 440., 20.),
    ("shut", 440., 120.),
    ("go", 440., 220.),
];

fn page(listens: &str) -> exact_plan::Plan {
    let capture = r#"pointerdowncapture=hear("around")"#;
    contract::compile(&CONTROLS.replace(capture, listens)).unwrap()
}

/// Whether the texts of the window have one that `holds`.
async fn says(hand: &Hand, holds: impl Fn(&str) -> bool) {
    fn any(widget: &Widget, holds: &dyn Fn(&str) -> bool) -> bool {
        let label = widget.downcast_ref::<Label>();
        let mut children = std::iter::successors(widget.first_child(), WidgetExt::next_sibling);
        label.is_some_and(|l| holds(&l.text())) || children.any(|child| any(&child, holds))
    }
    hand.eventually(|window| any(window.upcast_ref(), &holds))
        .await;
}

/// Press each control. The log is the one of Chromium, and the control still does its work.
async fn press(captures: bool) {
    let hand = Hand::opened("Page").await;
    for (id, top, x) in PLACES {
        at(&hand, top, [x, 20.], &["click", "1"]).await;
        let y = top - 20.;
        let around = captures.then(|| format!("around {id} {x},{y} 1; "));
        let press = if id == "go" { "press; " } else { "" };
        let log = format!("down {id} {x},{y} 1; up {id} {x},{y} 0; {press}");
        logs(&hand, &(around.unwrap_or_default() + &log)).await;
        match id {
            "check" => hand.shows("Now true false false s Written words").await,
            "loud" => hand.shows("Now true true false s Written words").await,
            "size" => {
                hand.key("Down").await;
                hand.key("Return").await;
                hand.shows("Now true true false l Written words").await;
            }
            // Each of these opens a window.
            "day" | "file" | "hue" | "hour" => {
                let other = || {
                    let all = Window::list_toplevels().into_iter();
                    let all = all.filter_map(|w| w.downcast::<Window>().ok());
                    all.into_iter().find(|w| *w != hand.0 && w.is_visible())
                };
                hand.eventually(|_| other().is_some()).await;
                other().unwrap().close();
                hand.eventually(|_| other().is_none()).await;
            }
            _ => {}
        }
        cleared(&hand).await;
    }
    hand.0.close();
}

/// Hold the button at the start of a control, move past its end and let go there.
async fn drag(hand: &Hand, top: f32, to: f32) {
    at(hand, top, [20., 20.], &["mousedown", "1"]).await;
    says(hand, |text| text.contains("down ")).await;
    for x in [60., to] {
        at(hand, top, [x, 20.], &[]).await;
    }
    at(hand, top, [to, 20.], &["mouseup", "1"]).await;
}

/// A container that follows the pointer takes no drag from a control that has one.
async fn drag_controls() {
    let hand = Hand::opened("Page").await;
    let moved = |id: &str, y: f32| format!("move:; down {id} 20,{y} 1; move:; up all 190,{y} 0; ");
    drag(&hand, 160., 190.).await;
    swiped(&hand, &moved("name", 140.)).await;
    // The drag selected the words after its start.
    hand.key("Z").await;
    says(&hand, |text| {
        let name = text.strip_prefix("Now false false false s ");
        name.is_some_and(|name| name.ends_with('Z') && !name.contains("words"))
    })
    .await;
    cleared(&hand).await;
    drag(&hand, 240., 190.).await;
    swiped(&hand, &moved("level", 220.)).await;
    says(&hand, |text| text.starts_with("Now false false true s ")).await;
    cleared(&hand).await;
    // The press of a selected word can drag it. The next press is heard all the same.
    at(&hand, 200., [20., 20.], &["click", "--repeat", "2", "1"]).await;
    at(&hand, 200., [20., 20.], &["mousedown", "1"]).await;
    for x in [40., 80., 120.] {
        at(&hand, 200., [x, 20.], &[]).await;
    }
    at(&hand, 200., [120., 20.], &["mouseup", "1"]).await;
    cleared(&hand).await;
    at(&hand, 40., [20., 20.], &["click", "1"]).await;
    swiped(&hand, "move:; down check 20,20 1; up check 20,20 0; ").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_container_hears_a_press_on_each_control_in_a_real_window() {
    let name =
        "contacts::tests::controls::seeded_a_container_hears_a_press_on_each_control_in_a_real_window";
    in_window(name, page(""), press(false));
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_capturing_container_hears_the_end_of_each_press_in_a_real_window() {
    let name =
        "contacts::tests::controls::seeded_a_capturing_container_hears_the_end_of_each_press_in_a_real_window";
    let captures = r#"pointerdowncapture=hear("around")"#;
    in_window(name, page(captures), press(true));
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_control_keeps_its_drag_from_its_container_in_a_real_window() {
    let name =
        "contacts::tests::controls::seeded_a_control_keeps_its_drag_from_its_container_in_a_real_window";
    in_window(name, page("pointermove=move"), drag_controls());
}

const DISABLED: &str = r#"component App:
  state log = ""
  action clear:
    log = ""
  action say(what: string, e: PointerEvent):
    log = `${log}${what} ${round(e.offsetX)} ${e.buttons}; `
  view:
    column width=400 height=300:
      text "Page" width=100 height=40
      column pointerdowncapture=say("around") pointerdown=say("down") pointerup=say("up") padding-left=10 width=300 height=40:
        button "Off" disabled=true pointerdown=say("own down") pointerup=say("own up") width=100 height=40
      button "Clear" press=clear width=100 height=40
      text `Log ${log}.`
"#;

/// GTK gives the press to the column. Chromium tells the column the down and the end too.
async fn press_disabled() {
    let hand = Hand::opened("Page").await;
    for _ in 0..2 {
        at(&hand, 40., [30., 20.], &["mousedown", "1"]).await;
        logs(&hand, "around 30 1; own down 20 1; ").await;
        // Outside the button and the column.
        at(&hand, 0., [350., 20.], &["mouseup", "1"]).await;
        logs(&hand, "around 30 1; own down 20 1; own up 340 0; ").await;
        cleared(&hand).await;
        // Beside the button, the column hears both.
        at(&hand, 40., [200., 20.], &["click", "1"]).await;
        logs(&hand, "around 200 1; down 200 1; up 200 0; ").await;
        cleared(&hand).await;
    }
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_disabled_button_hears_the_end_of_its_press_in_a_real_window() {
    let name =
        "contacts::tests::controls::seeded_a_disabled_button_hears_the_end_of_its_press_in_a_real_window";
    in_window(name, contract::compile(DISABLED).unwrap(), press_disabled());
}

const REMOVED: &str = r#"component App:
  state log = ""
  state here = true
  action grip:
    log = `${log}down; `
    here = false
  action say(what: string, e: PointerEvent):
    log = `${log}${what} ${e.buttons}; `
  action back:
    here = true
  view:
    column width=400 height=300:
      text "Page" width=100 height=40
      column pointerdowncapture=grip pointerup=say("up") width=300 height=40:
        if here:
          button "Off" disabled=true position="fixed" left=150 top=200 width=100 height=40
      button "Back" press=back width=100 height=40
      text `Log ${log}.`
"#;

/// The press removes the button, and the pointer lifts over another element or outside the window.
async fn press_removed() {
    let hand = Hand::opened("Off").await;
    at(&hand, 0., [200., 220.], &["mousedown", "1"]).await;
    logs(&hand, "down; ").await;
    at(&hand, 0., [350., 20.], &["mouseup", "1"]).await;
    logs(&hand, "down; up 0; ").await;
    hand.click("1", "Back").await;
    hand.shows("Off").await;
    at(&hand, 0., [200., 220.], &["mousedown", "1"]).await;
    logs(&hand, "down; up 0; down; ").await;
    // The window is smaller than the display.
    hand.run(&["mousemove", "1270", "1010"]).await;
    hand.run(&["mouseup", "1"]).await;
    logs(&hand, "down; up 0; down; up 0; ").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_press_on_a_button_that_it_removes_has_an_end_in_a_real_window() {
    let name =
        "contacts::tests::controls::seeded_a_press_on_a_button_that_it_removes_has_an_end_in_a_real_window";
    in_window(name, contract::compile(REMOVED).unwrap(), press_removed());
}

const ENDS: &str = r#"component App:
  state log = ""
  action clear:
    log = ""
  action say(what: string):
    log = `${log}${what}; `
  action stop:
    log = `${log}stop; `
    stopPropagation()
  view:
    column width=400 height=400:
      text "Page" width=100 height=40
      column pointerdowncapture=say("around") width=300 height=40:
        button "Off" disabled=true pointerdown=say("down") pointerup=say("up") pointercancel=say("cancel") width=100 height=40
      column pointerdowncapture=stop pointerdown=say("down") pointerup=say("up") width=300 height=40:
        button "Still" disabled=true pointerdown=say("own down") pointerup=say("own up") width=100 height=40
      column pointerdowncapture=say("around") pointerdown=say("down") pointerup=say("up") width=200 height=60:
        scroll width=200 height=60:
          box width=180 height=300
      select aria-label="Size" value="s" width=100 height=40:
        option "Small" value="s"
        option "Large" value="l"
      button "Clear" press=clear width=100 height=40
      text `Log ${log}.`
"#;

/// The ends of a press that no widget of GTK hears.
async fn press_ends() {
    let hand = Hand::opened("Page").await;
    // A list that opens takes the pointer, and GTK tells the window nothing of the release.
    cleared(&hand).await;
    hand.key("shift+Tab").await;
    at(&hand, 40., [20., 20.], &["mousedown", "1"]).await;
    logs(&hand, "around; down; ").await;
    hand.key("space").await;
    logs(&hand, "around; down; cancel; ").await;
    hand.run(&["mouseup", "1"]).await;
    hand.key("Escape").await;
    cleared(&hand).await;
    // As in Chromium, a listener that stops the down stops no up.
    at(&hand, 80., [20., 20.], &["click", "1"]).await;
    logs(&hand, "stop; own up; ").await;
    cleared(&hand).await;
    // The capture listener and what it goes with hear a press on a scroll bar too.
    at(&hand, 120., [197., 20.], &["click", "1"]).await;
    at(&hand, 120., [20., 20.], &["click", "1"]).await;
    logs(&hand, "around; down; up; around; down; up; ").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_press_that_gtk_keeps_from_its_element_has_one_end_in_a_real_window() {
    let name =
        "contacts::tests::controls::seeded_a_press_that_gtk_keeps_from_its_element_has_one_end_in_a_real_window";
    in_window(name, contract::compile(ENDS).unwrap(), press_ends());
}

const TAKEN: &str = r#"component App:
  state log = ""
  state moves = 0
  action say(what: string):
    log = `${log}${what}; `
  action follow:
    moves = moves + 1
  view:
    column width=400 height=300:
      text "Page" width=100 height=40
      column pointerdowncapture=say("around") pointermove=follow pointerup=say("box up") width=300 height=40:
        button "Off" disabled=true pointerdown=say("down") pointerup=say("up") pointercancel=say("cancel") width=200 height=40
      text `Log ${log}.`
"#;

/// A claim in the capture phase cancels the gestures around it from GTK 4.22 on. Do the same on an
/// older one.
fn cancel_around_a_claim(window: &Window) {
    fn each(widget: &Widget, window: &Window) {
        for gesture in gestures(widget) {
            if gesture.name().as_deref() == Some(PRESSES) {
                let window = window.downgrade();
                gesture.connect_sequence_state_changed(move |_, _, state| {
                    let window = window.upgrade().filter(|_| state == Claimed);
                    for around in window.iter().flat_map(|w| gestures(w.upcast_ref())) {
                        around.reset();
                    }
                });
            }
        }
        let children = std::iter::successors(widget.first_child(), WidgetExt::next_sibling);
        children.for_each(|child| each(&child, window));
    }
    each(window.upcast_ref(), window);
}

/// The container takes the drag of a press on a disabled button.
async fn press_taken() {
    let hand = Hand::opened("Page").await;
    cancel_around_a_claim(&hand.0);
    at(&hand, 40., [20., 20.], &["mousedown", "1"]).await;
    logs(&hand, "around; down; ").await;
    for x in [40., 60., 80.] {
        at(&hand, 40., [x, 20.], &[]).await;
    }
    glib::timeout_future(std::time::Duration::from_millis(200)).await;
    logs(&hand, "around; down; ").await;
    hand.run(&["mouseup", "1"]).await;
    logs(&hand, "around; down; up; ").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_press_whose_drag_an_element_takes_has_one_end_in_a_real_window() {
    let name =
        "contacts::tests::controls::seeded_a_press_whose_drag_an_element_takes_has_one_end_in_a_real_window";
    in_window(name, contract::compile(TAKEN).unwrap(), press_taken());
}
