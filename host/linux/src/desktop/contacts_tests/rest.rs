//! What a press and a hover reach: a child outside its button, the look of an element under a fixed
//! child, a second finger, a frame during a gesture, and a dialog that ignores the pointer.
use super::*;

const OUTSIDE: &str = r##"component App:
  state log = ""
  action hear(id: string):
    log = `${log}${id}; `
  view:
    column width=400 height=460:
      box position="relative" width=400 height=60:
        box position="absolute" left=120 top=0 width=100 height=60 pointerdown=hear("below"):
          text "Below"
        button press=hear("plain") appearance="none" padding=0 position="relative" width=100 height=60:
          text "Plain"
          link aria-label="More" href="https://example.com" position="absolute" left=0 top=50 width=10 height=10:
            box width=4 height=4 background-color="#dddddd"
            box width=4 height=4 background-color="#dddddd"
          box position="absolute" left=250 top=0 width=60 height=60:
            text "Out"
      box position="relative" width=400 height=60:
        box position="absolute" left=120 top=0 width=100 height=60 pointerdown=hear("under"):
          text "Under"
        button press=hear("framed") position="relative" width=100 height=60:
          text "Framed"
          box position="absolute" left=250 top=0 width=60 height=60:
            text "Off"
      box position="relative" width=400 height=60:
        box position="absolute" left=120 top=0 width=100 height=60 pointerdown=hear("between"):
          text "Between"
        button press=hear("boxed") position="relative" width=100 height=60:
          text "Boxed"
          box position="absolute" left=120 top=0 width=100 height=60 visibility="hidden"
          box position="absolute" left=120 top=0 width=100 height=60 pointer-events="none"
          box position="absolute" left=0 top=0 width=40 height=60 background-color="#dddddd":
            box position="absolute" left=250 top=0 width=60 height=60:
              text "Far"
      box position="relative" width=400 height=60:
        box position="absolute" left=120 top=0 width=100 height=60 pointerdown=hear("veiled"):
          text "Veiled"
        box position="absolute" left=250 top=0 width=100 height=60 pointerdown=hear("hinted"):
          text "Hinted"
        button press=hear("ghost") position="relative" width=100 height=60:
          text "Ghost"
          box position="absolute" left=120 top=0 width=100 height=60 background-color="#dddddd80" pointer-events="none"
          text "Hint" position="absolute" left=250 top=0 width=100 height=60 pointer-events="none"
      box position="relative" width=400 height=60:
        box position="absolute" left=120 top=0 width=100 height=60 pointerdown=hear("shaded"):
          text "Shaded"
        button press=hear("shell") position="relative" width=100 height=60:
          text "Shell"
          box position="absolute" left=120 top=0 width=200 height=60 background-color="#dddddd" visibility="hidden":
            box position="absolute" left=130 top=0 width=60 height=60 visibility="visible":
              text "Seen"
      box position="relative" width=400 height=60:
        box position="absolute" left=120 top=0 width=100 height=60 pointerdown=hear("free"):
          text "Free"
        button press=hear("frame") position="relative" width=100 height=60:
          text "Frame"
          box position="absolute" left=120 top=0 width=200 height=60 visibility="hidden":
            box position="absolute" left=130 top=0 width=60 height=60 visibility="visible":
              text "Shown"
      text `Log ${log}.`
"##;

async fn use_outside() {
    let hand = Hand::opened("Plain").await;
    let mut log = String::new();
    for (words, heard) in [
        ("Plain", "plain; "),
        ("Out", "plain; "),
        ("Below", "below; "),
        ("Framed", "framed; "),
        ("Off", "framed; "),
        ("Under", "under; "),
        ("Boxed", "boxed; "),
        ("Far", "boxed; "),
        ("Between", "between; "),
        // What the app takes from the pointer adds nothing to the button.
        ("Ghost", "ghost; "),
        ("Veiled", "veiled; "),
        ("Hinted", "hinted; "),
        // A hidden box takes no press, and what shows in it does.
        ("Seen", "shell; "),
        ("Shaded", "shaded; "),
        ("Shown", "frame; "),
        ("Free", "free; "),
    ] {
        hand.click("1", words).await;
        log += heard;
        logs(&hand, &log).await;
    }
    // A box without paint takes the press in all of its area, here beside its words.
    at(&hand, 0., [300., 55.], &["click", "1"]).await;
    logs(&hand, &(log + "plain; ")).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_button_leaves_the_way_to_its_child_free_in_a_real_window() {
    let name =
        "contacts::tests::rest::seeded_a_button_leaves_the_way_to_its_child_free_in_a_real_window";
    let plan = contract::compile(OUTSIDE).unwrap();
    in_app(name, plan, use_outside(), |app, plan| {
        start::show::<true, ()>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
    });
}

const LOOKS: &str = r##"component App:
  state n = 0
  action count:
    n = n + 1
  view:
    column width=400 height=400:
      view width=200 height=60 color="#0000ff":
        :hover:
          color="#ff0000"
        text "Outer"
        view width=100 height=30 color="#0000ff":
          :hover:
            color="#00ff00"
          :active:
            background-color="#000000"
          text "Inner"
          box position="fixed" left=250 top=200 width=60 height=40 pointerdown=count:
            text "Away" color="#112233"
      text `Count ${n}`
"##;

/// Wait until the texts have these colours.
async fn inks<const N: usize>(hand: &Hand, step: &str, words: [&str; N], want: [&str; N]) {
    let ink = |words| {
        let ink = labelled(hand.0.upcast_ref(), words).unwrap().color();
        let part = |v: f32| (v * 255.).round() as u8;
        format!(
            "#{:02x}{:02x}{:02x}",
            part(ink.red()),
            part(ink.green()),
            part(ink.blue())
        )
    };
    for _ in 0..100 {
        if words.map(ink) == want {
            return;
        }
        glib::timeout_future(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(words.map(ink), want, "{step}");
}

const RED: &str = "#ff0000";
const GREEN: &str = "#00ff00";
const BLUE: &str = "#0000ff";

async fn use_looks() {
    let hand = Hand::opened("Inner").await;
    for (step, place, want) in [
        ("nowhere", [350., 350.], [BLUE, BLUE]),
        ("the child", [270., 210.], [RED, GREEN]),
        ("the outer", [150., 50.], [RED, BLUE]),
        ("the child again", [270., 210.], [RED, GREEN]),
        ("the inner", [80., 35.], [RED, GREEN]),
        ("the child from the inner", [270., 210.], [RED, GREEN]),
        ("away", [350., 350.], [BLUE, BLUE]),
    ] {
        at(&hand, 0., place, &[]).await;
        inks(&hand, step, ["Outer", "Inner"], want).await;
    }
    at(&hand, 0., [270., 210.], &["mousedown", "1"]).await;
    hand.shows("Count 1").await;
    // GTK draws the `:active` look from this state.
    let held = |words| {
        let element = labelled(hand.0.upcast_ref(), words).unwrap().parent();
        element
            .unwrap()
            .state_flags()
            .contains(gtk4::StateFlags::ACTIVE)
    };
    assert_eq!(["Outer", "Inner"].map(held), [true; 2]);
    hand.run(&["mouseup", "1"]).await;
    hand.eventually(|_| ["Outer", "Inner"].map(held) == [false; 2])
        .await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_an_element_looks_hovered_over_its_fixed_child_in_a_real_window() {
    let name = "contacts::tests::rest::seeded_an_element_looks_hovered_over_its_fixed_child_in_a_real_window";
    in_window(name, contract::compile(LOOKS).unwrap(), use_looks());
}

const LATER: &str = r##"component App:
  state late = false
  action turn:
    late = !late
  view:
    column width=400 height=400:
      button press=turn aria-actions="more" width=200 height=40 color="#0000ff":
        :hover:
          color="#ff0000"
        text "Acts"
        box position="fixed" left=300 top=0 width=60 height=40
      button "More" id="more" press=turn width=100 height=30
      view width=200 height=40 color="#0000ff":
        :hover:
          color="#ff0000"
        if late:
          text "Late"
        box position="fixed" left=300 top=100 width=60 height=40 pointerdown=turn color="#112233"
      text "Page"
"##;

async fn use_later() {
    let hand = Hand::opened("Acts").await;
    let (acts, late, page) = ([330., 20.], [330., 120.], [350., 350.]);
    at(&hand, 0., acts, &[]).await;
    inks(&hand, "a button with actions", ["Acts"], [RED]).await;
    // A text that comes later is the first thing that the look of its box changes.
    at(&hand, 0., late, &["click", "1"]).await;
    hand.shows("Late").await;
    inks(&hand, "late", ["Acts", "Late"], [BLUE, RED]).await;
    at(&hand, 0., page, &[]).await;
    inks(&hand, "away", ["Late"], [BLUE]).await;
    // The box keeps no look from a time when it had nothing to change.
    at(&hand, 0., late, &["click", "1"]).await;
    hand.eventually(|w| labelled(w.upcast_ref(), "Late").is_none())
        .await;
    hand.click("1", "More").await;
    hand.shows("Late").await;
    inks(&hand, "back", ["Late"], [BLUE]).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_button_with_actions_and_a_late_text_look_hovered_over_a_fixed_box_in_a_real_window() {
    let name = "contacts::tests::rest::seeded_a_button_with_actions_and_a_late_text_look_hovered_over_a_fixed_box_in_a_real_window";
    in_window(name, contract::compile(LATER).unwrap(), use_later());
}

const FINGERS: &str = r#"component App:
  state log = ""
  action hear(what: string):
    log = `${log}${what}; `
  view:
    column width=400 height=400:
      box width=200 height=60 pointerdown=hear("down") pointerup=hear("up") pointercancel=hear("cancel"):
        text "Words"
      box width=200 height=60 pointerdown=hear("down") pointerup=hear("up") pointercancel=hear("cancel")
      text `Log ${log}.`
"#;

async fn use_fingers() {
    use gdk::EventType::{TouchBegin, TouchCancel, TouchEnd, TouchUpdate};
    let hand = Hand::opened("Words").await;
    let mut log = String::new();
    for place in [[10., 10.], [10., 80.]] {
        let beside = [place[0] + 100., place[1]];
        touch(&hand, TouchBegin, FINGER, place).await;
        touch(&hand, TouchBegin, FINGER + 1, beside).await;
        touch(&hand, TouchUpdate, FINGER + 1, beside).await;
        touch(&hand, TouchCancel, FINGER + 1, beside).await;
        touch(&hand, TouchBegin, FINGER + 2, beside).await;
        touch(&hand, TouchEnd, FINGER + 2, beside).await;
        log += "down; ";
        logs(&hand, &log).await;
        touch(&hand, TouchEnd, FINGER, place).await;
        log += "up; ";
        logs(&hand, &log).await;
        // The first finger itself can be taken away.
        touch(&hand, TouchBegin, FINGER, place).await;
        touch(&hand, TouchCancel, FINGER, place).await;
        log += "down; cancel; ";
        logs(&hand, &log).await;
    }
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_lost_second_finger_ends_no_press_in_a_real_window() {
    let name = "contacts::tests::rest::seeded_a_lost_second_finger_ends_no_press_in_a_real_window";
    in_window(name, contract::compile(FINGERS).unwrap(), use_fingers());
}

const REPAINTED: &str = r##"component App:
  state log = ""
  state held = false
  state turns = 0
  action grip:
    held = true
    turns = turns + 1
  action free:
    held = false
  action act(what: string):
    log = `${log}${what}; `
  action place(x: number, y: number, scale: number, vx: number, vy: number, vscale: number):
    log = `${log}photo; `
  view:
    column width=400 height=400:
      column width=(held ? 240 : 300) height=40 background-color=(held ? "#ff0000" : "#0000ff") gesture="swipe(both, knee=40, commit=110)" swipeleft=act("left") swiperight=act("right") pointerdown=grip pointerup=free pointercancel=free
      column width=300 height=40 gesture="swipe(both, knee=40, commit=110)" swipeleft=act("left") swiperight=act("right"):
        box width=300 height=40 background-color=(held ? "#ff0000" : "#0000ff") pointerdown=grip pointerup=free pointercancel=free
      column width=300 height=40 pointerdown=grip pointerup=free pointercancel=free:
        column width=300 height=40 background-color=(held ? "#ff0000" : "#0000ff") gesture="photo-transform; tap(taps=2); simultaneous(0, 1)" transformrelease=place dblclick=act("twice")
      box width=300 height=(held ? 20 : 10)
      column width=300 height=40 gesture="swipe(both, knee=40, commit=110)" swipeleft=act("left") swiperight=act("right") pointerdown=grip pointerup=free pointercancel=free
      text `Turns ${turns}`
      text `Log ${log}.`
"##;

async fn use_repainted() {
    let hand = Hand::opened("Turns 0").await;
    let mut log = String::new();
    for (turn, (top, heard)) in [
        (0., "right; "),
        (40., "right; "),
        (80., "photo; "),
        (130., "right; "),
    ]
    .into_iter()
    .enumerate()
    {
        at(&hand, top, [100., 20.], &["mousedown", "1"]).await;
        hand.shows(&format!("Turns {}", turn + 1)).await;
        for x in [106., 112., 130., 160., 190.] {
            at(&hand, top, [x, 20.], &[]).await;
        }
        hand.run(&["mouseup", "1"]).await;
        log += heard;
        logs(&hand, &log).await;
    }
    // A frame between two taps keeps the pair.
    at(&hand, 80., [100., 20.], &["click", "1"]).await;
    hand.shows("Turns 5").await;
    hand.run(&["click", "1"]).await;
    logs(&hand, &format!("{log}twice; ")).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_gesture_outlives_a_frame_of_its_press_in_a_real_window() {
    let name =
        "contacts::tests::rest::seeded_a_gesture_outlives_a_frame_of_its_press_in_a_real_window";
    let plan = contract::compile(REPAINTED).unwrap();
    in_app(name, plan, use_repainted(), |app, plan| {
        start::show::<true, ()>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
    });
}

const EMPTY: &str = r##"component App:
  state log = ""
  action hear(what: string):
    log = `${log}${what}; `
  view:
    column width=400 height=400:
      text "Page"
      button "Open" commandfor="card" command="show-modal" width=100 height=30
      text `Log ${log}.`
      dialog id="card" aria-label="Card" pointer-events="none" pointerdown=hear("down") pointerup=hear("up"):
        box width=200 height=60 background-color="#dddddd"
        box width=200 height=60
        button "Close" pointer-events="auto" commandfor="card" command="close" width=100 height=40
"##;

async fn use_empty() {
    let hand = Hand::opened("Page").await;
    let open = labelled(hand.0.upcast_ref(), "Open").unwrap();
    assert!(open.parent().unwrap().activate());
    hand.shows("Close").await;
    let close = labelled(hand.0.upcast_ref(), "Close").unwrap();
    let close = close.ancestor(Button::static_type()).unwrap();
    while close.width() == 0 {
        glib::timeout_future(std::time::Duration::from_millis(20)).await;
    }
    let corner = native::aim::bounds(&close).unwrap();
    // The boxes above the button, and the empty place beside it.
    for [x, y] in [[20., -90.], [20., -30.], [150., 20.]] {
        at(&hand, 0., [corner.x() + x, corner.y() + y], &["click", "1"]).await;
    }
    hand.click("1", "Close").await;
    logs(&hand, "down; up; ").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_dialog_that_ignores_the_pointer_hears_nothing_of_its_empty_content_in_a_real_window() {
    let name = "contacts::tests::rest::seeded_a_dialog_that_ignores_the_pointer_hears_nothing_of_its_empty_content_in_a_real_window";
    in_window(name, contract::compile(EMPTY).unwrap(), use_empty());
}

const TEXTS: &str = r#"component App:
  state log = ""
  state held = false
  action grip:
    held = true
  action free:
    held = false
  action act(what: string):
    log = `${log}${what}; `
  view:
    column width=400 height=400:
      column width=300 height=40 gesture="swipe(both, knee=40, commit=110)" swipeleft=act("left") swiperight=act("right"):
        text "Words in a row"
      scroll width=300 height=60:
        column width=300 height=600:
          text "Words in a scroller"
      box width=300 height=(held ? 20 : 8)
      column width=300 height=60 gesture="swipe(both, knee=40, commit=110)" swipeleft=act("left") swiperight=act("right") pointerdown=grip pointerup=free pointercancel=free:
        text "Shifted words" font-size=32
      text `Log ${log}.`
"#;

async fn use_texts() {
    use gdk::EventType::{TouchBegin, TouchEnd, TouchUpdate};
    let hand = Hand::opened("Words in a row").await;
    let row = labelled(hand.0.upcast_ref(), "Words in a row").unwrap();
    let corner = native::aim::bounds(&row).unwrap();
    let row = row.downcast::<Label>().unwrap();
    let [x, y] = [corner.x() + 5., corner.y() + 8.];
    at(&hand, 0., [x, y], &["mousedown", "1"]).await;
    for way in [2., 4., 8., 14., 30., 60., 90.] {
        at(&hand, 0., [x + way, y], &[]).await;
    }
    hand.run(&["mouseup", "1"]).await;
    logs(&hand, "right; ").await;
    assert_eq!(row.selection_bounds(), None);
    // The next press finds the text once the row is back.
    hand.eventually(|_| native::aim::bounds(row.upcast_ref()) == Some(corner))
        .await;
    // A click still reaches the text.
    // GTK loses a click without a length when it lays out the window during it.
    let click = ["mousedown", "1", "sleep", "0.05", "mouseup", "1"];
    let twice = [&click[..], &["sleep", "0.05"], &click].concat();
    at(&hand, 0., [x, y], &twice).await;
    hand.eventually(|_| row.selection_bounds() == Some((0, 5)))
        .await;
    at(&hand, 0., [x + 60., y], &click).await;
    hand.eventually(|_| row.selection_bounds().is_none()).await;

    // Words that the press itself moves are still under the pointer.
    let shifted = labelled(hand.0.upcast_ref(), "Shifted words").unwrap();
    let corner = native::aim::bounds(&shifted).unwrap();
    let shifted = shifted.downcast::<Label>().unwrap();
    let settings = gtk4::Settings::default().unwrap();
    settings.set_gtk_double_click_time(5000);
    at(&hand, 0., [corner.x() + 5., corner.y() + 16.], &[]).await;
    for _ in 0..2 {
        for (edge, moved) in [("mousedown", true), ("mouseup", false)] {
            hand.run(&[edge, "1"]).await;
            let place = || native::aim::bounds(shifted.upcast_ref());
            hand.eventually(|_| (place() != Some(corner)) == moved)
                .await;
        }
    }
    hand.eventually(|_| shifted.selection_bounds() == Some((0, 7)))
        .await;

    let inner = labelled(hand.0.upcast_ref(), "Words in a scroller").unwrap();
    let scroller = inner.ancestor(gtk4::ScrolledWindow::static_type()).unwrap();
    let scroller = scroller.downcast::<gtk4::ScrolledWindow>().unwrap();
    let corner = native::aim::bounds(&inner).unwrap();
    let [x, y] = [corner.x() + 5., corner.y() + 8.];
    touch(&hand, TouchBegin, FINGER, [x, y]).await;
    for way in [2., 5., 12., 20., 45.] {
        touch(&hand, TouchUpdate, FINGER, [x + 4., y - way]).await;
    }
    touch(&hand, TouchEnd, FINGER, [x + 4., y - 45.]).await;
    hand.eventually(|_| scroller.vadjustment().value() > 0.)
        .await;
    logs(&hand, "right; ").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_gesture_and_a_scroller_take_a_drag_that_begins_on_text_in_a_real_window() {
    let name = "contacts::tests::rest::seeded_a_gesture_and_a_scroller_take_a_drag_that_begins_on_text_in_a_real_window";
    let plan = contract::compile(TEXTS).unwrap();
    in_app(name, plan, use_texts(), |app, plan| {
        start::show::<true, ()>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
    });
}

const HELD: &str = r##"component App:
  state n = 0
  action count:
    n = n + 1
  view:
    column width=400 height=400:
      view width=200 height=60:
        :active:
          background-color="#000000"
        text "Owner"
        box position="fixed" left=250 top=100 width=60 height=40 pointerdown=count
        box position="fixed" left=250 top=200 width=60 height=40 pointerdown=count
        row height=30:
          box width=60 height=30 pointerdown=count
          box width=60 height=30 pointerdown=count
      text `Count ${n}`
"##;

async fn use_held() {
    use gdk::EventType::{TouchBegin, TouchEnd};
    let hand = Hand::opened("Owner").await;
    let words = labelled(hand.0.upcast_ref(), "Owner").unwrap();
    let below = native::aim::bounds(&words).unwrap();
    let below = below.y() + below.height() + 15.;
    let owner = words.parent().unwrap();
    let held = || owner.state_flags().contains(gtk4::StateFlags::ACTIVE);
    let fixed = [[270., 110.], [270., 210.]];
    let flowing = [[30., below], [90., below]];
    for (places, [first, last]) in [(fixed, [0, 1]), (fixed, [1, 0]), (flowing, [0, 1])] {
        let turn = format!("{places:?}, finger {first} leaves first");
        for finger in [0, 1] {
            touch(&hand, TouchBegin, FINGER + finger, places[finger]).await;
            assert!(held(), "{turn}: finger {finger} is down");
        }
        touch(&hand, TouchEnd, FINGER + first, places[first]).await;
        assert!(held(), "{turn}: finger {last} is still down");
        touch(&hand, TouchEnd, FINGER + last, places[last]).await;
        assert!(!held(), "{turn}: no finger is down");
    }
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_an_element_looks_pressed_until_the_last_finger_leaves_its_fixed_children_in_a_real_window(
) {
    let name = "contacts::tests::rest::seeded_an_element_looks_pressed_until_the_last_finger_leaves_its_fixed_children_in_a_real_window";
    in_window(name, contract::compile(HELD).unwrap(), use_held());
}

const PASSED: &str = r##"component App:
  state log = ""
  action over(id: string, inside: bool):
    log = `${log}${id} ${inside}; `
  view:
    column width=400 height=400:
      text "Page"
      box width=200 height=60 pointer-events="none" hover=over("box"):
        box width=100 height=30 pointer-events="auto"
      button "Open" commandfor="card" command="show-modal" width=100 height=30
      text `Log ${log}.`
      dialog id="card" aria-label="Card" pointer-events="none" hover=over("dialog"):
        box width=200 height=60 background-color="#dddddd"
        button "Close" pointer-events="auto" commandfor="card" command="close" width=100 height=40
"##;

async fn use_passed() {
    let hand = Hand::opened("Page").await;
    let top = native::aim::bounds(&labelled(hand.0.upcast_ref(), "Page").unwrap()).unwrap();
    let top = top.y() + top.height();
    // The box itself lets the pointer through, and its child, which has no paint, does not.
    at(&hand, top, [150., 45.], &[]).await;
    at(&hand, top, [50., 15.], &[]).await;
    logs(&hand, "box true; ").await;
    at(&hand, top, [150., 45.], &[]).await;
    let log = "box true; box false; ";
    logs(&hand, log).await;
    let open = labelled(hand.0.upcast_ref(), "Open").unwrap();
    assert!(open.parent().unwrap().activate());
    hand.shows("Close").await;
    let close = labelled(hand.0.upcast_ref(), "Close").unwrap();
    let close = close.ancestor(Button::static_type()).unwrap();
    while close.width() == 0 {
        glib::timeout_future(std::time::Duration::from_millis(20)).await;
    }
    let corner = native::aim::bounds(&close).unwrap();
    let over = |y| [corner.x() + 20., corner.y() + y];
    at(&hand, 0., over(-30.), &[]).await;
    at(&hand, 0., over(20.), &[]).await;
    logs(&hand, &format!("{log}dialog true; ")).await;
    at(&hand, 0., over(-30.), &[]).await;
    logs(&hand, &format!("{log}dialog true; dialog false; ")).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_an_element_that_ignores_the_pointer_hears_it_over_its_child_in_a_real_window() {
    let name = "contacts::tests::rest::seeded_an_element_that_ignores_the_pointer_hears_it_over_its_child_in_a_real_window";
    in_window(name, contract::compile(PASSED).unwrap(), use_passed());
}

const RUN: &str = r##"component App:
  state log = ""
  action over(id: string, inside: bool):
    log = `${log}${id} ${inside}; `
  view:
    column width=400 height=400:
      text height=40 font-size=20:
        text "Page "
        text pointer-events="none" hover=over("run"):
          text "ignores "
          text "takes" pointer-events="auto"
          text " ignores "
          text "hears" pointer-events="auto" hover=over("word")
      text `Log ${log}.`
"##;

async fn use_run() {
    let hand = Hand::opened("Page ignores takes ignores hears").await;
    let words = labelled(hand.0.upcast_ref(), "Page ignores takes ignores hears").unwrap();
    let corner = native::aim::bounds(&words).unwrap();
    let label = inline::label(&words).unwrap();
    let layout = label.layout();
    let mut log = String::new();
    for (word, heard) in [
        ("Page", ""),
        ("takes", "run true; "),
        ("ignores hears", "run false; "),
        ("hears", "run true; word true; "),
        ("Page", "word false; run false; "),
    ] {
        let index = label.text().find(word).unwrap() as i32 + 1;
        let place = layout.index_to_pos(index);
        let [x, y] = [
            place.x() + place.width() / 2,
            place.y() + place.height() / 2,
        ];
        let [x, y] = [x, y].map(|v| v as f32 / pango::SCALE as f32);
        at(&hand, 0., [corner.x() + x, corner.y() + y], &[]).await;
        log += heard;
        logs(&hand, &log).await;
    }
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_run_that_ignores_the_pointer_hears_it_over_a_run_in_it_in_a_real_window() {
    let name = "contacts::tests::rest::seeded_a_run_that_ignores_the_pointer_hears_it_over_a_run_in_it_in_a_real_window";
    in_window(name, contract::compile(RUN).unwrap(), use_run());
}

const MOVED: &str = r##"component App:
  state log = ""
  state room = 8
  action push:
    room = room + 8
  action tap(e: MouseEvent):
    log = `${log}${e.detail}; `
  view:
    column width=400 height=400:
      box width=300 height=room
      box width=300 height=60 pointerdown=push:
        text "Plain words" font-size=32
      button "Tap" press=tap pointerdown=push width=200 height=100
      text `Log ${log}.`
"##;

async fn use_moved() {
    let hand = Hand::opened("Plain words").await;
    let settings = gtk4::Settings::default().unwrap();
    settings.set_gtk_double_click_time(5000);
    // Each press at the same place moves what is under it, by more than the distance of a double click.
    assert!(settings.gtk_double_click_distance() < 8);
    let click = async |widget: &Widget| {
        let before = native::aim::bounds(widget).unwrap();
        hand.run(&["mousedown", "1"]).await;
        hand.eventually(|_| native::aim::bounds(widget).unwrap().y() == before.y() + 8.)
            .await;
        hand.run(&["mouseup", "1"]).await;
    };
    let words = labelled(hand.0.upcast_ref(), "Plain words").unwrap();
    let corner = native::aim::bounds(&words).unwrap();
    let label = words.clone().downcast::<Label>().unwrap();
    at(&hand, 0., [corner.x() + 5., corner.y() + 35.], &[]).await;
    click(&words).await;
    click(&words).await;
    hand.eventually(|_| label.selection_bounds() == Some((0, 5)))
        .await;
    click(&words).await;
    hand.eventually(|_| label.selection_bounds() == Some((0, 11)))
        .await;
    fn button(widget: &Widget) -> Option<Widget> {
        let mut children = std::iter::successors(widget.first_child(), |w| w.next_sibling());
        let own = widget.is::<Button>().then(|| widget.clone());
        own.or_else(|| children.find_map(|child| button(&child)))
    }
    let tap = button(&native::aim::viewport(&hand.0).unwrap()).unwrap();
    let corner = native::aim::bounds(&tap).unwrap();
    let place = [corner.x() + 20., corner.y() + 80.];
    at(&hand, 0., place, &[]).await;
    click(&tap).await;
    click(&tap).await;
    logs(&hand, "1; 2; ").await;
    // Another place counts from one.
    at(&hand, 0., [place[0] + 40., place[1]], &[]).await;
    click(&tap).await;
    logs(&hand, "1; 2; 1; ").await;
    hand.0.close();
}

const DRAGGED: &str = r##"component App:
  state log = ""
  action tap(e: MouseEvent):
    log = `${log}${e.detail}; `
  action turn:
    log = `${log}turn; `
  action put(vx: number, vy: number):
    log = `${log}put; `
  view:
    column width=400 height=400:
      text "Plain words" font-size=32
      column width=300 height=50 gesture="swipe(both, knee=40, commit=110)" swipeleft=turn swiperight=turn:
        text "Swiped words" font-size=32
      column width=200 height=40 gesture="long-press(duration=0.35); pan; sequence(0, 1)" longpress=turn panrelease=put:
        button "Hold" press=tap width=200 height=40
      button "Tap" press=tap width=200 height=60
      view role="option" aria-selected=false press=tap width=200 height=60:
        text "Box"
      label width=240:
        text "Agree" width=130
        input type="checkbox" press=tap width=30 height=30
      text `Log ${log}.`
"##;

async fn use_dragged() {
    let hand = Hand::opened("Plain words").await;
    let settings = gtk4::Settings::default().unwrap();
    settings.set_gtk_double_click_time(5000);
    // GTK joins the motions of one frame, so wait for each.
    let seen = Rc::new(Cell::new([0.; 2]));
    let motion = gtk4::EventControllerMotion::new();
    motion.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let sees = seen.clone();
    motion.connect_motion(move |_, x, y| sees.set([x as f32, y as f32]));
    let page = native::aim::viewport(&hand.0).unwrap();
    page.add_controller(motion);
    let moves = async |to: [f32; 2]| {
        at(&hand, 0., to, &[]).await;
        let near = |i: usize| (seen.get()[i] - to[i]).abs() < 2.;
        hand.eventually(|_| near(0) && near(1)).await;
    };
    let mut log = String::new();
    // A drag on the words of the label selects them.
    for (name, x) in [("Tap", 5.), ("Box", 5.), ("Agree", 170.)] {
        let words = labelled(hand.0.upcast_ref(), name).unwrap();
        let corner = native::aim::bounds(&words).unwrap();
        let place = [corner.x() + x, corner.y() + 5.];
        moves(place).await;
        hand.run(&["mousedown", "1"]).await;
        moves([place[0] + 30., place[1]]).await;
        moves(place).await;
        hand.run(&["mouseup", "1"]).await;
        log += "1; ";
        logs(&hand, &log).await;
        for count in ["1; ", "2; "] {
            hand.run(&["click", "1"]).await;
            log += count;
            logs(&hand, &log).await;
        }
    }
    for (name, out) in [("Plain words", 60.), ("Swiped words", 20.)] {
        let words = labelled(hand.0.upcast_ref(), name).unwrap();
        let corner = native::aim::bounds(&words).unwrap();
        let label = words.downcast::<Label>().unwrap();
        let place = [corner.x() + 5., corner.y() + 15.];
        moves(place).await;
        hand.run(&["mousedown", "1"]).await;
        moves([place[0] + out, place[1]]).await;
        if name == "Plain words" {
            hand.eventually(|_| label.selection_bounds().is_some())
                .await;
        }
        moves(place).await;
        hand.run(&["mouseup", "1"]).await;
        hand.run(&["click", "1"]).await;
        glib::timeout_future(std::time::Duration::from_millis(200)).await;
        assert_eq!(
            label.selection_bounds(),
            None,
            "{name}: a click after a drag"
        );
        hand.run(&["click", "1"]).await;
        let word = name.find(' ').unwrap() as i32;
        hand.eventually(|_| label.selection_bounds() == Some((0, word)))
            .await;
    }
    // A hold that ends where it began is no click.
    let words = labelled(hand.0.upcast_ref(), "Hold").unwrap();
    let corner = native::aim::bounds(&words).unwrap();
    moves([corner.x() + 5., corner.y() + 5.]).await;
    hand.run(&["mousedown", "1"]).await;
    log += "turn; ";
    logs(&hand, &log).await;
    hand.run(&["mouseup", "1"]).await;
    for count in ["1; ", "2; "] {
        hand.run(&["click", "1"]).await;
        log += count;
        logs(&hand, &log).await;
    }
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_drag_out_and_back_starts_the_count_of_clicks_again_in_a_real_window() {
    let name = "contacts::tests::rest::seeded_a_drag_out_and_back_starts_the_count_of_clicks_again_in_a_real_window";
    let plan = contract::compile(DRAGGED).unwrap();
    in_app(name, plan, use_dragged(), |app, plan| {
        start::show::<true, ()>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_press_that_moves_its_target_counts_toward_a_double_click_in_a_real_window() {
    let name = "contacts::tests::rest::seeded_a_press_that_moves_its_target_counts_toward_a_double_click_in_a_real_window";
    in_window(name, contract::compile(MOVED).unwrap(), use_moved());
}
