//! Which element hears the pointer where boxes overlap or lie apart. Chromium gives the same logs
//! for the same mouse.
use super::*;

const AROUND: &str = r#"component App:
  state log = ""
  action hear(what: string, e: PointerEvent):
    log = `${log}${what} ${e.target} ${e.offsetX < 0 ? "before" : "in"}; `
  action ask:
    preventDefault()
    log = `${log}menu; `
  action over(on: bool):
    log = `${log}${on ? "over" : "out"}; `
  view:
    column id="page" width=400 height=400 pointerdown=hear("press"):
      text "Page"
      text `Log ${log}.`
      button "Open" commandfor="card" command="show-modal" width=100 height=30
      dialog id="card" aria-label="Card" pointerdown=hear("down") pointerup=hear("up") contextmenu=ask hover=over:
        text "Inside" width=200 height=40
        button "Close" commandfor="card" command="close"
"#;

async fn use_around() {
    let hand = Hand::opened("Page").await;
    let open = labelled(hand.0.upcast_ref(), "Open").unwrap();
    assert!(open.parent().unwrap().activate());
    // The backdrop, the edge of the card and its content are one element.
    hand.shows("Inside").await;
    let words = labelled(hand.0.upcast_ref(), "Inside").unwrap();
    // GTK shows the dialog before it lays it out.
    while words.width() == 0 {
        glib::timeout_future(std::time::Duration::from_millis(20)).await;
    }
    let inside = native::aim::bounds(&words).unwrap();
    let [x, y] = [inside.x(), inside.y() + 5.];
    at(&hand, 0., [5., 5.], &["click", "1"]).await;
    at(&hand, 0., [x - 6., y], &["click", "1"]).await;
    at(&hand, 0., [x + 5., y], &["click", "1"]).await;
    at(&hand, 0., [5., 5.], &["click", "3"]).await;
    let edges = "down card before; up card before; ".repeat(2);
    let mut log = format!("over; {edges}down card in; up card in; menu; ");
    logs(&hand, &log).await;
    // A button in the dialog keeps its press.
    hand.click("1", "Close").await;
    log += "down card in; up card in; out; ";
    logs(&hand, &log).await;
    // The page has its pointer back.
    hand.click("1", "Page").await;
    logs(&hand, &format!("{log}press page in; ")).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_dialog_hears_its_backdrop_and_its_edge_in_a_real_window() {
    let name =
        "contacts::tests::areas::seeded_a_dialog_hears_its_backdrop_and_its_edge_in_a_real_window";
    in_window(name, contract::compile(AROUND).unwrap(), use_around());
}

const APART: &str = r#"component App:
  state log = ""
  action over(id: string, on: bool):
    log = `${log}${id}:${on ? "in" : "out"}; `
  action move(e: PointerEvent):
    log = `${log}${round(e.movementX)},${round(e.movementY)}; `
  action clear:
    log = ""
  view:
    column width=400 height=400:
      box width=200 height=60 hover=over("around"):
        box width=200 height=60 hover=over("box"):
          text "Box"
          box position="fixed" left=200 top=0 width=60 height=60 hover=over("near"):
            text "Near"
          box position="fixed" left=200 top=200 width=60 height=60:
            text "Far"
      box width=200 height=60 pointermove=move:
        text "Trail"
        box position="fixed" left=200 top=60 width=60 height=60
      button "Clear" press=clear width=100 height=30
      text `Log ${log}.`
"#;

async fn use_hovers() {
    let hand = Hand::opened("Box").await;
    let mut log = String::new();
    for (place, crossed) in [
        ([180., 20.], "around:in; box:in; "),
        ([210., 25.], "near:in; "),
        ([190., 20.], "near:out; "),
        ([350., 300.], "box:out; around:out; "),
        ([230., 230.], "around:in; box:in; "),
        ([210., 25.], "near:in; "),
        ([350., 300.], "near:out; box:out; around:out; "),
        ([210., 25.], "around:in; box:in; near:in; "),
    ] {
        at(&hand, 0., place, &[]).await;
        log += crossed;
        logs(&hand, &log).await;
    }
    queued_moves(&hand, [190., 20.], [350., 300.]);
    log += "near:out; box:out; around:out; ";
    logs(&hand, &log).await;
    at(&hand, 0., [230., 230.], &[]).await;
    logs(&hand, &format!("{log}around:in; box:in; ")).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_box_counts_the_pointer_over_its_fixed_children_in_a_real_window() {
    let name =
        "contacts::tests::areas::seeded_a_box_counts_the_pointer_over_its_fixed_children_in_a_real_window";
    in_window(name, contract::compile(APART).unwrap(), use_hovers());
}

async fn use_trail() {
    const TRAIL: f32 = 60.;
    let hand = Hand::opened("Box").await;
    at(&hand, TRAIL, [180., 20.], &[]).await;
    logs(&hand, "0,0; ").await;
    cleared(&hand).await;
    at(&hand, TRAIL, [180., 20.], &[]).await;
    let mut log = "0,0; ".to_owned();
    logs(&hand, &log).await;
    for (place, moved) in [
        ([210., 25.], "30,5; "),
        ([215., 25.], "5,0; "),
        ([150., 20.], "-65,-5; "),
    ] {
        at(&hand, TRAIL, place, &[]).await;
        log += moved;
        logs(&hand, &log).await;
    }
    for to in [[220., 80.], [150., 80.]] {
        queued_moves(&hand, [350., 300.], to);
        log += "0,0; ";
        logs(&hand, &log).await;
    }
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_move_to_a_fixed_child_has_its_length_in_a_real_window() {
    let name =
        "contacts::tests::areas::seeded_a_move_to_a_fixed_child_has_its_length_in_a_real_window";
    in_window(name, contract::compile(APART).unwrap(), use_trail());
}

/// Keep GTK busy until the pointer has moved twice. The key keeps the moves separate.
fn queued_moves(hand: &Hand, first: [f32; 2], second: [f32; 2]) {
    let title = hand.0.title().unwrap();
    let place = |at| on_surface(hand, at).map(|v| (v.round() as i32).to_string());
    let ([x, y], [to_x, to_y]) = (place(first), place(second));
    let window = ["search", "--onlyvisible", "--name", &title];
    let step = ["mousemove", "--window", "%1", &x, &y, "key", "shift"];
    let finish = ["mousemove", "--window", "%1", &to_x, &to_y];
    let mut moves = std::process::Command::new("xdotool");
    let moves = moves.args(window).args(step).args(finish).status();
    assert!(moves.unwrap().success());
}

const NESTED: &str = r#"component App:
  state log = ""
  action over(on: bool):
    log = `${log}outer:${on ? "in" : "out"}; `
  action point(on: bool, e: PointerEvent):
    log = `${log}inner:${on ? "in" : "out"} ${round(e.clientX)}; `
  action move(e: PointerEvent):
    if e.clientX == 150:
      log = `${log}move; `
  view:
    column width=400 height=400:
      box width=200 height=60 hover=over pointermove=move:
        box width=100 height=60 hover=point:
          text "Inside"
          box position="fixed" left=250 top=0 width=60 height=60
      text `Log ${log}.`
"#;

async fn use_nested() {
    let hand = Hand::opened("Inside").await;
    at(&hand, 0., [270., 20.], &[]).await;
    logs(&hand, "outer:in; inner:in 270; ").await;
    queued_moves(&hand, [150., 20.], [350., 300.]);
    logs(
        &hand,
        "outer:in; inner:in 270; inner:out 150; move; outer:out; ",
    )
    .await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_fixed_child_leaves_before_its_ancestor_hears_the_move() {
    let name =
        "contacts::tests::areas::seeded_a_fixed_child_leaves_before_its_ancestor_hears_the_move";
    in_window(name, contract::compile(NESTED).unwrap(), use_nested());
}

const EMPTY: &str = r#"component App:
  state log = ""
  action over(on: bool):
    log = `${log}${on ? "in" : "out"}; `
  view:
    column width=400 height=400:
      text "Page"
      box width=0 height=0 overflow="hidden" hover=over:
        box position="fixed" left=200 top=0 width=60 height=60:
          text "Out"
      text `Log ${log}.`
"#;

async fn use_empty() {
    let hand = Hand::opened("Page").await;
    for (place, log) in [([230., 30.], "in; "), ([350., 300.], "in; out; ")] {
        at(&hand, 0., place, &[]).await;
        logs(&hand, log).await;
    }
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_an_empty_box_counts_the_pointer_over_its_fixed_child_in_a_real_window() {
    let name =
        "contacts::tests::areas::seeded_an_empty_box_counts_the_pointer_over_its_fixed_child_in_a_real_window";
    in_window(name, contract::compile(EMPTY).unwrap(), use_empty());
}

const BETWEEN: &str = r#"component App:
  state log = ""
  action down(id: string):
    log = `${log}${id}; `
  view:
    column width=400 height=300:
      box position="relative" width=400 height=60:
        box position="absolute" left=100 top=0 width=100 height=60 pointerdown=down("below"):
          text "Below"
        box position="relative" width=80 height=60 transform="translateX(10px)" pointerdown=down("moved"):
          text "Moved"
          box position="absolute" left=250 top=0 width=50 height=60:
            text "Out"
      text `Log ${log}.`
"#;

async fn use_between() {
    let hand = Hand::opened("Moved").await;
    for word in ["Moved", "Out", "Below"] {
        hand.click("1", word).await;
    }
    logs(&hand, "moved; moved; below; ").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_moved_box_leaves_the_way_to_its_child_free_in_a_real_window() {
    let name =
        "contacts::tests::areas::seeded_a_moved_box_leaves_the_way_to_its_child_free_in_a_real_window";
    in_window(name, contract::compile(BETWEEN).unwrap(), use_between());
}

const WORDS: &str = r#"component App:
  state log = ""
  action hear(what: string):
    log = `${log}${what}; `
  action move(e: PointerEvent):
    if e.buttons == 1:
      log = `${log}move; `
  view:
    column width=400 height=300:
      text "Alone in its element" pointerdown=hear("down") pointerup=hear("up") pointercancel=hear("cancel")
      box pointerdown=hear("down") pointerup=hear("up") pointercancel=hear("cancel"):
        text "Within a box"
      box pointerdown=hear("down") pointermove=move pointerup=hear("up") pointercancel=hear("cancel"):
        text "Dragged with it"
      text `Log ${log}.`
"#;

async fn use_words() {
    let hand = Hand::opened("Within a box").await;
    let mut log = String::new();
    for (words, heard, selects) in [
        ("Alone in its element", "down; up; ", true),
        ("Within a box", "down; up; ", true),
        ("Dragged with it", "down; move; up; ", false),
    ] {
        let label = labelled(hand.0.upcast_ref(), words).unwrap();
        let corner = native::aim::bounds(&label).unwrap();
        let place = |across| [corner.x() + across, corner.y() + 8.];
        at(&hand, 0., place(5.), &["mousedown", "1"]).await;
        at(&hand, 0., place(60.), &["mouseup", "1"]).await;
        log += heard;
        logs(&hand, &log).await;
        // An element that hears a drag takes it from the text.
        let label = label.downcast::<Label>().unwrap();
        assert_eq!(label.selection_bounds().is_some(), selects, "{words}");
    }
    // A drag from a selected word stays with the element too.
    hand.click("1", "Dragged with it").await;
    log += "down; up; ";
    let label = labelled(hand.0.upcast_ref(), "Dragged with it").unwrap();
    label.downcast_ref::<Label>().unwrap().select_region(0, -1);
    let corner = native::aim::bounds(&label).unwrap();
    let [x, y] = [corner.x(), corner.y() + 8.];
    at(&hand, 0., [x + 5., y], &["mousedown", "1"]).await;
    for (across, heard) in [(40., "down; move; "), (60., "move; ")] {
        at(&hand, 0., [x + across, y], &[]).await;
        log += heard;
        logs(&hand, &log).await;
    }
    hand.run(&["mouseup", "1"]).await;
    log += "up; ";
    logs(&hand, &log).await;
    // So does a finger on the text.
    let words = labelled(hand.0.upcast_ref(), "Within a box").unwrap();
    let corner = native::aim::bounds(&words).unwrap();
    swipes(&hand, [corner.x() + 5., corner.y() + 8.]).await;
    logs(&hand, &format!("{log}down; up; ")).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_text_that_is_selected_ends_no_press_in_a_real_window() {
    let name =
        "contacts::tests::areas::seeded_text_that_is_selected_ends_no_press_in_a_real_window";
    in_window(name, contract::compile(WORDS).unwrap(), use_words());
}

const TAKEN: &str = r#"component App:
  state log = ""
  action hear(what: string):
    log = `${log}${what}; `
  action act:
    log = `${log}swiped; `
  view:
    column width=400 height=400:
      scroll width=300 height=60:
        column width=300 height=600:
          text "illillillillill" pointerup=hear("up") pointercancel=hear("cancel")
      scroll width=300 height=60:
        column width=300 height=600:
          box pointerup=hear("up") pointercancel=hear("cancel"):
            text "lilillilillili"
      column width=300 height=40 gesture="swipe(both, knee=40, commit=110)" swipeleft=act swiperight=act:
        text "liilliilliilliill" pointerup=hear("up") pointercancel=hear("cancel")
      column width=300 height=40 gesture="swipe(both, knee=40, commit=110)" swipeleft=act swiperight=act:
        box pointerup=hear("up") pointercancel=hear("cancel"):
          text "iilliilliilliilli"
      text `Log ${log}.`
"#;

/// The letters are so narrow that text on its own selects one before the scroller or the swipe takes
/// the drag.
async fn use_taken() {
    let hand = Hand::opened("illillillillill").await;
    let mut log = String::new();
    for (words, scrolls) in [
        ("illillillillill", true),
        ("lilillilillili", true),
        ("liilliilliilliill", false),
        ("iilliilliilliilli", false),
    ] {
        let label = labelled(hand.0.upcast_ref(), words).unwrap();
        let corner = native::aim::bounds(&label).unwrap();
        let label = label.downcast::<Label>().unwrap();
        let [x, y] = [corner.x() + 5., corner.y() + 8.];
        if scrolls {
            let ways = [[4., -6.], [4., -12.], [4., -20.], [4., -45.]];
            drags(&hand, [x, y], &ways).await;
        } else {
            at(&hand, 0., [x, y], &["mousedown", "1"]).await;
            // The swipe takes a longer step at once.
            for way in [1., 2., 3., 4.] {
                at(&hand, 0., [x + way, y], &[]).await;
                glib::timeout_future(std::time::Duration::from_millis(50)).await;
            }
            at(&hand, 0., [x + 60., y], &[]).await;
            at(&hand, 0., [x + 130., y], &["mouseup", "1"]).await;
        }
        assert_eq!(label.selection_bounds(), None, "{words}");
        assert!(!scrolls || scrolled(&hand, [x, y]) > 0., "{words}");
        log += if scrolls {
            "cancel; "
        } else {
            "cancel; swiped; "
        };
        logs(&hand, &log).await;
    }
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_text_ends_the_press_that_another_takes_in_a_real_window() {
    let name =
        "contacts::tests::areas::seeded_text_ends_the_press_that_another_takes_in_a_real_window";
    let plan = contract::compile(TAKEN).unwrap();
    // A `gesture` needs a presenter with motion.
    in_app(name, plan, use_taken(), |app, plan| {
        start::show::<true, ()>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
    });
}

const NEXT: &str = r#"component App:
  state log = ""
  action over(id: string, on: bool):
    log = `${log}${id}:${on ? "in" : "out"}; `
  action point(on: bool, e: PointerEvent):
    log = `${log}${on ? "in" : "out"} ${round(e.offsetX)},${round(e.offsetY)} ${round(e.clientX)},${round(e.clientY)}; `
  view:
    column width=400 height=400:
      box width=200 height=40 hover=over("first"):
        text "First"
      box width=200 height=40 hover=over("second"):
        box position="fixed" left=250 top=0 width=60 height=40:
          text "Away"
      box width=200 height=40 hover=over("third")
      box width=200 height=40 hover=point:
        box position="fixed" left=250 top=200 width=60 height=40
      text `Log ${log}.`
"#;

/// An app can keep the hovered element in one state, so an element is left before the next one is
/// entered.
async fn use_next() {
    let hand = Hand::opened("First").await;
    let mut log = String::new();
    for (place, crossed) in [
        ([50., 20.], "first:in; "),
        ([50., 60.], "first:out; second:in; "),
        ([50., 100.], "second:out; third:in; "),
        ([270., 20.], "third:out; second:in; "),
        ([50., 20.], "second:out; first:in; "),
        // The pointer has its place from the corner of the element, also over the fixed box.
        ([60., 125.], "first:out; in 60,5 60,125; "),
        ([270., 210.], ""),
        ([350., 300.], "out 350,180 350,300; "),
        ([270., 210.], "in 270,90 270,210; "),
    ] {
        at(&hand, 0., place, &[]).await;
        log += crossed;
        logs(&hand, &log).await;
    }
    // A mouse outside the window has its last place.
    hand.run(&["mousemove", "999", "799"]).await;
    logs(&hand, &format!("{log}out 270,90 270,210; ")).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_the_pointer_leaves_an_element_before_it_enters_the_next_in_a_real_window() {
    let name =
        "contacts::tests::areas::seeded_the_pointer_leaves_an_element_before_it_enters_the_next_in_a_real_window";
    in_window(name, contract::compile(NEXT).unwrap(), use_next());
}

const REPLACED: &str = r#"component App:
  state log = ""
  action hear(what: string):
    log = `${log}${what}; `
  action further:
    showModal("next")
  view:
    column width=400 height=400:
      text "Page"
      button "Open" commandfor="card" command="show-modal" width=100 height=30
      text `Log ${log}.`
      dialog id="card" aria-label="Card" pointerdown=hear("down") pointerup=hear("up") pointercancel=hear("cancel"):
        text "Select these words" width=200 height=40
        button "Further" press=further
      dialog id="next" aria-label="Next":
        text "Beside" width=200 height=40
"#;

async fn use_replaced() {
    let hand = Hand::opened("Page").await;
    let press = |words| {
        let button = labelled(hand.0.upcast_ref(), words).unwrap();
        assert!(button.parent().unwrap().activate());
    };
    press("Open");
    hand.shows("Select these words").await;
    let words = labelled(hand.0.upcast_ref(), "Select these words").unwrap();
    while words.width() == 0 {
        glib::timeout_future(std::time::Duration::from_millis(20)).await;
    }
    let corner = native::aim::bounds(&words).unwrap();
    let place = |across| [corner.x() + across, corner.y() + 8.];
    at(&hand, 0., place(5.), &["mousedown", "1"]).await;
    at(&hand, 0., place(60.), &[]).await;
    let selected = || words.downcast_ref::<Label>().unwrap().selection_bounds();
    while selected().is_none() {
        glib::timeout_future(std::time::Duration::from_millis(20)).await;
    }
    logs(&hand, "down; ").await;
    press("Further");
    hand.shows("Beside").await;
    logs(&hand, "down; cancel; ").await;
    hand.run(&["mouseup", "1"]).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_dialog_ends_a_press_on_its_text_when_another_opens_in_a_real_window() {
    let name =
        "contacts::tests::areas::seeded_a_dialog_ends_a_press_on_its_text_when_another_opens_in_a_real_window";
    in_window(name, contract::compile(REPLACED).unwrap(), use_replaced());
}

const CLICKED: &str = r#"component App:
  state log = ""
  state open = false
  action hear(what: string):
    log = `${log}${what}; `
  action move(e: PointerEvent):
    if e.buttons == 1:
      log = `${log}move; `
  action unfold(e: ToggleEvent):
    open = e.newState == "open"
    log = `${log}toggle; `
  view:
    column width=400 height=300:
      box width=300 height=40 pointerup=hear("up") pointercancel=hear("cancel"):
        button press=hear("row") width=300 height=40:
          column width=300 height=40 gesture="swipe(both, knee=40, commit=110)" swipeleft=hear("swiped") swiperight=hear("swiped"):
            text "Row"
      box width=300 height=40 pointerdown=hear("down") pointermove=move pointerup=hear("up") pointercancel=hear("cancel"):
        details open=open toggle=unfold width=300:
          summary width=300 height=40:
            text "Notes"
            input type="checkbox" aria-label="Agree"
      text `Log ${log}.`
"#;

/// The click of a button with a gesture or a control in it acts in the bubble phase, as the
/// selection of text does.
async fn use_clicked() {
    let hand = Hand::opened("Row").await;
    let mut log = String::new();
    for (words, heard) in [("Row", "up; row; "), ("Notes", "down; up; toggle; ")] {
        hand.click("1", words).await;
        log += heard;
        logs(&hand, &log).await;
    }
    // The box takes a drag from the button.
    at(&hand, 40., [150., 20.], &["mousedown", "1"]).await;
    at(&hand, 40., [170., 20.], &["mouseup", "1"]).await;
    logs(&hand, &format!("{log}down; move; up; ")).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_box_hears_the_whole_press_of_a_button_with_a_gesture_in_a_real_window() {
    let name =
        "contacts::tests::areas::seeded_a_box_hears_the_whole_press_of_a_button_with_a_gesture_in_a_real_window";
    let plan = contract::compile(CLICKED).unwrap();
    in_app(name, plan, use_clicked(), |app, plan| {
        start::show::<true, ()>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
    });
}

const IGNORED: &str = r#"component App:
  state log = ""
  action hear(what: string):
    log = `${log}${what}; `
  view:
    column width=400 height=400:
      text "Page"
      button "Open" commandfor="card" command="show-modal" width=100 height=30
      text `Log ${log}.`
      dialog id="card" aria-label="Card" pointer-events="none" pointerdown=hear("down") pointerup=hear("up"):
        button "Close" pointer-events="auto" commandfor="card" command="close" width=200 height=40
"#;

async fn use_ignored() {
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
    // Neither the backdrop nor the edge of the card tells the dialog, and its button does.
    at(&hand, 0., [5., 5.], &["click", "1"]).await;
    at(
        &hand,
        0.,
        [corner.x() - 6., corner.y() + 5.],
        &["click", "1"],
    )
    .await;
    hand.click("1", "Close").await;
    logs(&hand, "down; up; ").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_dialog_that_ignores_the_pointer_hears_only_its_button_in_a_real_window() {
    let name =
        "contacts::tests::areas::seeded_a_dialog_that_ignores_the_pointer_hears_only_its_button_in_a_real_window";
    in_window(name, contract::compile(IGNORED).unwrap(), use_ignored());
}
