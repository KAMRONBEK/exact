use super::super::layers::tests::{alone, in_app, in_window, labelled, Hand};
use super::*;
use std::time::Duration;

const SEEK: &str = r#"component App:
  state page = 2
  state saved = 2
  state inputs = 0
  state changes = 0
  state trail = ""
  state left = 0
  action preview(n: number):
    page = n
    inputs = inputs + 1
  action commit(n: number):
    saved = n
    changes = changes + 1
    trail = trail + "saved "
  action begin(e: PointerEvent):
    trail = trail + (e.buttons == 1 && e.pointerType == "mouse" ? "begin " : "? ")
    left = e.clientX - e.offsetX
  action finish(e: PointerEvent):
    trail = trail + (e.buttons == 0 ? "finish " : "? ")
  action cancel:
    trail = trail + "cancel "
    page = saved
  action back:
    page = 1
  view:
    column width=300 height=200:
      input type="range" min=1 max=5 value=page pointerdown=begin pointerup=finish pointercancel=cancel input=preview change=commit disabled=(page == 5) aria-label="Page" margin-left=20 width=260 height=40
      button press=back "Back"
      text `Page ${page}, saved ${saved}`
      text `${inputs} inputs, ${changes} changes`
      text `Heard ${trail}from ${left}`
"#;

fn first<W: IsA<Widget>>(root: &Widget) -> Option<W> {
    let children = std::iter::successors(root.first_child(), |w| w.next_sibling());
    root.downcast_ref()
        .cloned()
        .or_else(|| children.into_iter().find_map(|child| first(&child)))
}

const CHECKBOX: &str = r#"component App:
  state point = ""
  state bound = false
  state hidden = false
  state checked = false
  state shifted = false
  state selected = false
  state locked = false
  state stopped = false
  state row = "First"
  state log = ""
  action mark(e: MouseEvent):
    checked = !checked
    shifted = e.shiftKey
    point = `${round(e.clientX - e.offsetX)} ${round(e.clientY - e.offsetY)} ${e.detail}`
  action hide(value: bool):
    hidden = value
  action cover(value: bool):
    showModal("confirm")
  action reset:
    bound = false
  action preview(value: bool):
    selected = value
    log = log + " input"
  action save(value: bool):
    locked = !value
    log = log + " change"
  action count:
    log = log + " press"
  action stop(value: bool):
    stopped = value
  action replace(value: bool):
    row = "Next"
  view:
    column:
      label width=240:
        text "Mark row" width=130
        input type="checkbox" aria-label="Mark" checked=checked press=mark margin-left=48 width=30 height=30
      text (shifted ? "Shift-click" : "Ordinary click")
      input type="checkbox" aria-label="Select" checked=selected disabled=locked input=preview change=save press=count
      text `${checked} ${selected}${log}`
      label width=240:
        text (stopped ? "Stopped" : "Stop") width=130
        input type="checkbox" checked=stopped disabled=stopped input=stop press=count width=30 height=30
      for id in [row] key=id:
        label width=240:
          text id width=130
          input type="checkbox" change=replace press=count width=30 height=30
      text point
      label width=240:
        text "Bound" width=130
        input type="checkbox" bind=bound press=count width=30 height=30
      button "Reset" press=reset
      text (bound ? "On" : "Off")
      label width=240:
        text (hidden ? "Hidden" : "Hide") width=130
        input type="checkbox" display=(hidden ? "none" : "flex") input=hide press=count width=30 height=30
      label width=240:
        text "Cover" width=130
        input type="checkbox" change=cover press=count width=30 height=30
      dialog id="confirm" aria-label="Confirm":
        text `Dialog${log}`
"#;

async fn check_box() {
    let hand = Hand::opened("Ordinary click").await;
    let button = first::<gtk4::CheckButton>(hand.0.upcast_ref()).unwrap();
    hand.run(&["keydown", "Shift_L"]).await;
    hand.click_in("1", button.upcast_ref(), 0.5).await;
    hand.run(&["keyup", "Shift_L"]).await;
    hand.shows("Shift-click").await;
    assert!(button.is_active());
    hand.key("space").await;
    hand.shows("Ordinary click").await;
    assert!(!button.is_active());
    hand.key("Tab").await;
    let states = Rc::new(RefCell::new(Vec::new()));
    let seen = states.clone();
    labelled(hand.0.upcast_ref(), "false false")
        .and_downcast::<Label>()
        .unwrap()
        .connect_label_notify(move |l| seen.borrow_mut().push(l.text().to_string()));
    hand.key("space").await;
    hand.shows("false true input change press").await;
    assert_eq!(&*states.borrow(), &["false true input change press"]);
    hand.key("space").await;
    hand.shows("false false input change press input change")
        .await;
    let row = |title| {
        labelled(hand.0.upcast_ref(), title)
            .unwrap()
            .parent()
            .unwrap()
    };
    let check = |title| first::<gtk4::CheckButton>(&row(title)).unwrap();
    let stop = check("Stop");
    hand.click_in("1", stop.upcast_ref(), 0.5).await;
    hand.shows("Stopped").await;
    assert!(!stop.is_sensitive());
    let old = check("First");
    hand.click_in("1", old.upcast_ref(), 0.5).await;
    hand.shows("Next").await;
    assert!(!old.is_mapped());
    // A later click must see no press from a disabled or replaced checkbox.
    hand.click_in("1", button.upcast_ref(), 0.5).await;
    hand.shows("true false input change press input change")
        .await;
    hand.shows("Ordinary click").await;
    hand.run(&["keydown", "Shift_L"]).await;
    // The gap in the label activates the checkbox through the label's gesture.
    hand.click_in("1", &row("Mark row"), 0.85).await;
    hand.run(&["keyup", "Shift_L"]).await;
    hand.shows("Shift-click").await;
    assert!(!button.is_active());
    // Even outside the checkbox, offsets start at the handler's padding edge.
    let at = native::aim::bounds(button.upcast_ref()).unwrap();
    hand.shows(&format!("{} {} 1", at.x().round(), at.y().round()))
        .await;
    hand.key("space").await;
    hand.shows("Ordinary click").await;
    assert!(button.is_active());
    hand.shows("0 0 0").await;

    // A release signal with a button-down event cannot supply a pointer.
    let label = row("Mark row");
    let click = native::aim::click(&label).unwrap();
    click.connect_pressed(|click, n, x, y| {
        click.emit_by_name::<()>("released", &[&n, &x, &y]);
    });
    hand.click_in("1", &label, 0.85).await;
    hand.shows("false false input change press input change")
        .await;
    hand.shows("0 0 0").await;

    let bound = check("Bound");
    assert!(label_press(bound.upcast_ref()).is_none());
    hand.click_in("1", &row("Bound"), 0.85).await;
    hand.shows("On").await;
    hand.click("1", "Reset").await;
    hand.shows("Off").await;
    assert!(!bound.is_active());

    let hide = check("Hide");
    hand.click_in("1", hide.upcast_ref(), 0.5).await;
    hand.shows("Hidden").await;
    assert!(!hide.is_mapped());
    hand.click_in("1", check("Cover").upcast_ref(), 0.5).await;
    // Only the click on Bound added a press. Reset, Hide and Cover added none.
    hand.shows("Dialog input change press input change press")
        .await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_checkbox_hears_shift_only_on_the_click_in_a_real_window() {
    let name = "forms::tests::a_checkbox_hears_shift_only_on_the_click_in_a_real_window";
    in_window(name, contract::compile(CHECKBOX).unwrap(), check_box());
}

#[cfg(feature = "origin")]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_checkbox_hears_shift_only_on_the_click_beside_a_collection() {
    let name = "forms::tests::a_checkbox_hears_shift_only_on_the_click_beside_a_collection";
    beside_a_collection(name, CHECKBOX, check_box());
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_checkbox_press_stops_when_change_covers_its_page() {
    let name = "forms::tests::seeded_checkbox_press_stops_when_change_covers_its_page";
    let source = r#"routes nav:
  home "/":
    other "/other"
component App:
  state pressed = false
  action leave(value: bool):
    nav = push(nav, "/other")
  action mark:
    pressed = true
  view:
    main navigationBack="back" width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` position="absolute" inset=0 navigationBar="none":
          if e.name == "home":
            text "Here"
            input type="checkbox" aria-label="Leave" change=leave press=mark
          else:
            text (pressed ? "Pressed" : "Skipped")
"#;
    in_window(name, contract::compile(source).unwrap(), async {
        let hand = Hand::opened("Here").await;
        let button = first::<gtk4::CheckButton>(hand.0.upcast_ref()).unwrap();
        hand.click_in("1", button.upcast_ref(), 0.5).await;
        hand.shows("Skipped").await;
        hand.0.close();
    });
}

fn slider(root: &Widget) -> Option<gtk4::Scale> {
    first(root)
}

/// Move the pointer over a page of the slider, and press or release the button there.
async fn point(hand: &Hand, page: f64, then: &[&str]) {
    let slider = slider(hand.0.upcast_ref()).unwrap();
    let (trough, (start, end)) = (slider.range_rect(), slider.slider_range());
    let thumb = f64::from(end - start);
    let x =
        f64::from(trough.x()) + thumb / 2. + (page - 1.) / 4. * (f64::from(trough.width()) - thumb);
    let y = f64::from(trough.y() + trough.height() / 2);
    let at = gtk4::graphene::Point::new(x as f32, y as f32);
    let at = slider.compute_point(&hand.0, &at).unwrap();
    let (dx, dy) = hand.0.surface_transform();
    let [x, y] = [at.x() + dx as f32, at.y() + dy as f32].map(|v| (v.round() as i32).to_string());
    hand.run(&[&["mousemove", "--window", "%1", &x, &y], then].concat())
        .await;
}

async fn use_slider() {
    let hand = Hand::opened("Page 2, saved 2").await;
    // A drag that comes back to its value ends without a change.
    point(&hand, 2., &["mousedown", "1"]).await;
    hand.shows("Heard begin from 20").await;
    point(&hand, 4., &[]).await;
    hand.shows("Page 4, saved 2").await;
    point(&hand, 2., &["mouseup", "1"]).await;
    hand.shows("Heard begin finish from 20").await;
    hand.shows("Page 2, saved 2").await;
    hand.shows("2 inputs, 0 changes").await;
    // Any other drag commits once, without another input. A step within one stop is no input.
    point(&hand, 2., &["mousedown", "1"]).await;
    point(&hand, 2.2, &[]).await;
    point(&hand, 4.2, &["mouseup", "1"]).await;
    hand.shows("Page 4, saved 4").await;
    hand.shows("3 inputs, 1 changes").await;
    hand.shows("Heard begin finish begin finish saved from 20")
        .await;
    // A key moves and commits at once, and is no press.
    hand.key("Left").await;
    hand.shows("Page 3, saved 3").await;
    hand.shows("4 inputs, 2 changes").await;
    // Page 5 disables the slider under the pointer, which cancels the drag.
    point(&hand, 3., &["mousedown", "1"]).await;
    point(&hand, 5., &[]).await;
    let ends = "Heard begin finish begin finish saved saved begin cancel from 20";
    hand.shows(ends).await;
    hand.shows("Page 3, saved 3").await;
    point(&hand, 5., &["mouseup", "1"]).await;
    hand.click("1", "Back").await;
    hand.shows("Page 1, saved 3").await;
    hand.shows(ends).await;
    hand.shows("5 inputs, 2 changes").await;
    assert_eq!(slider(hand.0.upcast_ref()).unwrap().value(), 1.);
    // GTK also drags with the other buttons. The app hears the value and no pointer.
    for (button, to, counts) in [("2", 2., "6 inputs, 3"), ("3", 3., "7 inputs, 4")] {
        point(&hand, to - 1., &["mousedown", button]).await;
        point(&hand, to, &["mouseup", button]).await;
        hand.shows(&format!("Page {to}, saved {to}")).await;
        hand.shows(&format!("{counts} changes")).await;
    }
    point(&hand, 3., &["mousedown", "1"]).await;
    point(&hand, 4., &["mouseup", "1"]).await;
    hand.shows("8 inputs, 5 changes").await;
    let ends = ends.replace("cancel", "cancel saved saved begin finish saved");
    hand.shows(&ends).await;
    hand.0.close();
}

async fn hide_slider() {
    let hand = Hand::opened("Page 2, saved 2").await;
    point(&hand, 2., &["mousedown", "1"]).await;
    point(&hand, 5., &[]).await;
    hand.shows("Heard begin cancel from 20").await;
    hand.shows("Page 2, saved 2").await;
    // The tests after this one share the display, and its buttons.
    hand.run(&["mouseup", "1"]).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_slider_tells_a_drag_and_commits_another_value_in_a_real_window() {
    let name = "forms::tests::a_slider_tells_a_drag_and_commits_another_value_in_a_real_window";
    in_window(name, contract::compile(SEEK).unwrap(), use_slider());
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_slider_that_the_app_hides_cancels_its_drag_in_a_real_window() {
    let name = "forms::tests::a_slider_that_the_app_hides_cancels_its_drag_in_a_real_window";
    let hides = r#"display=(page == 5 ? "none" : "flex")"#;
    let plan = contract::compile(&SEEK.replace("disabled=(page == 5)", hides)).unwrap();
    in_window(name, plan, hide_slider());
}

const PAGE: &str = r#"component App:
  state rtl = true
  state level = 25
  state loud = true
  state size = "s"
  state french = false
  action turn:
    rtl = !rtl
  action rename:
    french = !french
  action swap:
    size = (size == "s" ? "l" : "s")
  action slide(v: number):
    level = v
  action hear(v: bool):
    loud = v
  action pick(v: string):
    size = v
  view:
    column width=400 padding=20 gap=20:
      row gap=8:
        button "Turn" press=turn width=100
        button "Rename" press=rename width=100
        button "Swap" press=swap width=100
      column width=300 gap=20 align-items="center" direction=(rtl ? "rtl" : "ltr"):
        input type="range" min=0 max=100 step=25 value=level input=slide aria-label="Level" width=300 height=30
        progress value=0.25 aria-label="Load" width=300 height=20
        input type="checkbox" role="switch" checked=loud change=hear aria-label="Loud"
        select value=size change=pick aria-label="Size" width=120:
          option (french ? "Petit" : "Small") value="s"
          option "A size wider than its button" value="l"
      text `Level ${level} ${loud} ${size}`
"#;

/// The first part of `widget` with this name in GTK's style sheets.
fn part(widget: &Widget, name: &str) -> Option<Widget> {
    if widget.css_name() == name {
        return Some(widget.clone());
    }
    std::iter::successors(widget.first_child(), |w| w.next_sibling()).find_map(|w| part(&w, name))
}

/// The room to the left and to the right of `inner` in `outer`.
fn room(inner: &Widget, outer: &Widget) -> [f32; 2] {
    let b = inner.compute_bounds(outer).unwrap();
    [b.x(), outer.width() as f32 - b.x() - b.width()]
}

/// The left and right edge of `widget` in the window, also from the surface of a list.
fn edges(widget: &Widget) -> [f32; 2] {
    let native = widget.native().unwrap();
    let surface = native.surface().unwrap();
    let popup = surface.downcast_ref::<gdk::Popup>();
    let from = popup.map_or(0, |p| p.position_x()) as f32 + native.surface_transform().0 as f32;
    let b = widget.compute_bounds(&native).unwrap();
    [from + b.x(), from + b.x() + b.width()]
}

async fn until(what: &str, ready: impl Fn() -> bool) {
    for _ in 0..250 {
        if ready() {
            return;
        }
        glib::timeout_future(Duration::from_millis(20)).await;
    }
    panic!("{what}");
}

async fn use_turned_controls() {
    let hand = Hand::opened("Level 25 true s").await;
    let root: &Widget = hand.0.upcast_ref();
    let find = |name: &str| part(root, name).unwrap_or_else(|| panic!("no {name}"));
    let (scale, bar, switch, select) = (
        find("scale"),
        find("progressbar"),
        find("switch"),
        find("dropdown"),
    );
    let list = part(&select, "popover").unwrap();
    // Whether a part lies in the right half of its control.
    let right = |name: &str, control: &Widget| {
        let [before, after] = room(&part(control, name).unwrap(), control);
        before > after
    };
    let words = |text| {
        let caption = labelled(&part(&select, "button").unwrap(), text);
        caption.map(|label| label.direction() == gtk4::TextDirection::Rtl)
    };
    let name = "A size wider than its button";
    for rtl in [true, false, true] {
        until("the controls turn", || {
            right("slider", &scale) == rtl
                && right("progress", &bar) == rtl
                && right("slider", &switch) != rtl
                && right("arrow", &select) != rtl
        })
        .await;
        assert_eq!(words("Small"), Some(rtl), "the shown option");
        // Another title and another choice change the caption that GTK keeps in the button.
        for (press, text) in [
            ("Rename", "Petit"),
            ("Swap", name),
            ("Rename", name),
            ("Swap", "Small"),
        ] {
            hand.click("1", press).await;
            until(press, || words(text).is_some()).await;
            assert_eq!(words(text), Some(rtl), "{press}");
        }

        // The far end of the track from where the scale starts.
        let far = |part: f32| if rtl { 1. - part } else { part };
        hand.click_in("1", &scale, far(0.75)).await;
        hand.shows("Level 75 true s").await;
        hand.key(if rtl { "Left" } else { "Right" }).await;
        hand.shows("Level 100 true s").await;
        hand.click_in("1", &scale, far(0.25)).await;
        hand.shows("Level 25 true s").await;

        hand.click_in("1", &switch, 0.5).await;
        hand.shows("Level 25 false s").await;
        until("the knob moves", || right("slider", &switch) == rtl).await;
        hand.click_in("1", &switch, 0.5).await;
        hand.shows("Level 25 true s").await;

        hand.click_in("1", &select, 0.5).await;
        until("the list opens", || list.is_mapped()).await;
        let content = part(&list, "contents").unwrap();
        let row = labelled(&list, name).unwrap();
        assert_eq!(row.direction() == gtk4::TextDirection::Rtl, rtl);
        assert!(content.width() > select.width());
        let [open, shown] = [edges(&content), edges(&select)];
        let near = |a: f32, b: f32| (a - b).abs() <= 2.;
        assert_eq!(near(open[0], shown[0]), !rtl, "{open:?} {shown:?}");
        assert_eq!(near(open[1], shown[1]), rtl, "{open:?} {shown:?}");
        hand.key("Escape").await;
        until("the list closes", || !list.is_mapped()).await;
        hand.click("1", "Turn").await;
    }
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn controls_turn_with_the_page_in_a_real_window() {
    in_window(
        "forms::tests::controls_turn_with_the_page_in_a_real_window",
        contract::compile(PAGE).unwrap(),
        use_turned_controls(),
    );
}

const TYPES: &str = r#"component App:
  state kind = "basic"
  view:
    column width=300 height=300 direction="rtl":
      select bind=kind aria-label="Type" width=200:
        optgroup label="Installed":
          option "Basic" value="basic"
          option "Cloze" value="cloze"
        optgroup label="Suggested":
          option value="listening":
            text "Listening"
            text "Audio on front"
          option value="reading":
            text "Reading"
            text "Text on front"
        option "None" value="none"
      text `Bound ${kind}`
"#;

async fn use_groups() {
    let hand = Hand::opened("Bound basic").await;
    let list = first::<DropDown>(hand.0.upcast_ref()).unwrap();
    let popover = first::<gtk4::Popover>(list.upcast_ref()).unwrap();
    let popover: &Widget = popover.upcast_ref();
    let opened = async || {
        hand.click_in("1", list.upcast_ref(), 0.5).await;
        until("the menu opens", || {
            let focus = gtk4::prelude::GtkWindowExt::focus(&hand.0);
            focus.is_some_and(|row| row.is_ancestor(popover))
        })
        .await;
    };
    // The rows of the menu stand in a surface of their own.
    let press = async |text: &str| {
        let row = labelled(popover, text).unwrap();
        let native = row.native().unwrap();
        let place = row.compute_bounds(&native).unwrap();
        let (dx, dy) = native.surface_transform();
        let surface = native.surface().and_downcast::<gdk::Popup>().unwrap();
        let (px, py) = (surface.position_x(), surface.position_y());
        let x = px + (place.x() + place.width() / 2.) as i32 + dx as i32;
        let y = py + (place.y() + place.height() / 2.) as i32 + dy as i32;
        let [x, y] = [x, y].map(|v| v.to_string());
        hand.run(&["mousemove", "--window", "%1", &x, &y, "click", "1"])
            .await;
    };
    opened().await;
    let shown = [
        "Installed",
        "Suggested",
        "Basic",
        "Listening",
        "Audio on front",
        "None",
    ];
    for text in shown {
        let label = labelled(popover, text).unwrap_or_else(|| panic!("no {text}"));
        assert_eq!(label.direction(), gtk4::TextDirection::Rtl, "{text}");
    }
    press("Suggested").await;
    glib::timeout_future(Duration::from_millis(300)).await;
    assert!(popover.is_mapped(), "a heading was chosen");
    hand.shows("Bound basic").await;
    press("Listening").await;
    hand.shows("Bound listening").await;
    let closed = || !popover.is_mapped() && labelled(list.upcast_ref(), "Listening").is_some();
    until("the closed control has the title", closed).await;
    assert!(labelled(list.upcast_ref(), "Audio on front").is_none());

    // The keys go from the last option of one group to the first of the next.
    hand.run(&["mousemove", "--window", "%1", "1", "1"]).await;
    opened().await;
    let mut stops = Vec::new();
    while stops.last().is_none_or(|stop| stop != "Reading") {
        assert!(stops.len() < 6, "{stops:?}");
        hand.key("Down").await;
        glib::timeout_future(Duration::from_millis(100)).await;
        let row = gtk4::prelude::GtkWindowExt::focus(&hand.0).unwrap();
        stops.push(first::<Label>(&row).unwrap().text());
    }
    // GTK can mark the first row before a key moves on from it.
    stops.dedup();
    assert!(
        stops.ends_with(&["Cloze", "Listening", "Reading"].map(Into::into)),
        "{stops:?}"
    );
    hand.key("Return").await;
    hand.shows("Bound reading").await;
    hand.0.close();
}

const GOALS: &str = r#"component App:
  state goal = 15
  state wide = 300
  action widen:
    wide = wide == 300 ? 600 : 300
  view:
    column width=600 height=260:
      input type="range" min=5 max=25 step=5 list="goals" bind=goal aria-label="Minutes" width=300 height=40
      datalist id="goals":
        for n in ["25", "5", "10", "15", "15", "20"] key=n:
          option `${n} minutes` value=n
      input type="range" min=2 max=9 step=2 value=4 list="odd" aria-label="Odd" width=300 height=40
      datalist id="odd":
        option "2"
        option "4" disabled=true
        option "5"
        option value="6"
        option "8.0"
        option "9"
        option "30"
        option "many"
      input type="range" min=0 max=100 value=50 list="dense" aria-label="Dense" width=wide height=40
      datalist id="dense":
        for n in range(51) key=n:
          option `${n * 2}`
      button "Widen" press=widen
      text `Goal ${goal}, ${wide} wide`
"#;

/// The middle of each part with this CSS name, across each slider.
fn parts(root: &Widget, name: &str) -> Vec<Vec<f32>> {
    fn walk(w: &Widget, name: &str, sliders: &mut Vec<Vec<f32>>) {
        if w.is::<gtk4::Scale>() {
            sliders.push(Vec::new());
        }
        if w.css_name() == name {
            let slider = w.ancestor(gtk4::Scale::static_type()).unwrap();
            let at = w.compute_bounds(&slider).unwrap();
            sliders.last_mut().unwrap().push(at.center().x());
        }
        for child in std::iter::successors(w.first_child(), |w| w.next_sibling()) {
            walk(&child, name, sliders);
        }
    }
    let mut sliders = Vec::new();
    walk(root, name, &mut sliders);
    sliders
}

async fn use_marks() {
    let hand = Hand::opened("Goal 15, 300 wide").await;
    let goal = slider(hand.0.upcast_ref()).unwrap();
    let shown = parts(hand.0.upcast_ref(), "indicator");
    let [five, odd, dense] = &shown[..] else {
        panic!("{shown:?}")
    };
    assert_eq!(five.len(), 5);
    let gaps: Vec<_> = five.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert!(
        gaps.iter().all(|gap| (gap - gaps[0]).abs() <= 1.),
        "{five:?}"
    );
    // The thumb stands over the mark of its value.
    let thumb = parts(goal.upcast_ref(), "slider")[0][0];
    assert!((thumb - five[2]).abs() <= 1., "{thumb} {five:?}");
    // The slider holds 2, 4, 6 and 8, and its app offers no 4.
    assert_eq!(odd.len(), 3);
    assert!(
        ((odd[2] - odd[1]) * 2. - (odd[1] - odd[0])).abs() <= 2.,
        "{odd:?}"
    );
    assert!(dense.is_empty());
    // The marks stay in the height that layout gives the slider.
    let (height, ..) = goal.measure(gtk4::Orientation::Vertical, 300);
    assert!(height <= 40, "{height}");
    // Enough room shows the crowded marks, and less hides them again.
    for (width, count) in [(600, 51), (300, 0)] {
        hand.click("1", "Widen").await;
        hand.shows(&format!("Goal 15, {width} wide")).await;
        assert_eq!(parts(hand.0.upcast_ref(), "indicator")[2].len(), count);
    }
    // A key moves by one step and reaches each value.
    goal.grab_focus();
    for (key, values) in [("Right", [20, 25].as_slice()), ("Left", &[20, 15, 10, 5])] {
        for value in values {
            hand.key(key).await;
            hand.shows(&format!("Goal {value}, 300 wide")).await;
        }
    }
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_menu_with_groups_chooses_options_and_no_heading_in_a_real_window() {
    let name = "forms::tests::a_menu_with_groups_chooses_options_and_no_heading_in_a_real_window";
    in_window(name, contract::compile(TYPES).unwrap(), use_groups());
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_slider_marks_its_suggestions_in_a_real_window() {
    let name = "forms::tests::a_slider_marks_its_suggestions_in_a_real_window";
    in_window(name, contract::compile(GOALS).unwrap(), use_marks());
}

const LEVELS: &str = r#"component App:
  state level = 0
  action most:
    level = 100
  view:
    column width=300 align-items="stretch":
      input type="range" bind=level aria-label="Plain"
      input type="range" bind=level list="levels" aria-label="Marked"
      input type="range" bind=level aria-label="Low" height=20
      datalist id="levels":
        option "0"
        option "50"
        option "100"
      button "Most" press=most
      text `Level ${level}`
"#;

async fn fit_thumbs() {
    fn all<W: IsA<Widget>>(root: &Widget, found: &mut Vec<W>) {
        found.extend(root.downcast_ref().cloned());
        for child in std::iter::successors(root.first_child(), |w| w.next_sibling()) {
            all(&child, found);
        }
    }
    let hand = Hand::opened("Level 0").await;
    let mut sliders = Vec::<gtk4::Scale>::new();
    all(hand.0.upcast_ref(), &mut sliders);
    // The box with its padding, which `height` leaves out.
    let room = |slider: &gtk4::Scale| slider.compute_bounds(slider).unwrap();
    let need = |slider: &gtk4::Scale| slider.measure(gtk4::Orientation::Vertical, 300).0;
    // GTK draws a slider past a lower box, so the next element tells the height of the box.
    let top = |w: &Widget| w.compute_bounds(&hand.0).unwrap().y();
    let below: Button = first(hand.0.upcast_ref()).unwrap();
    let tops = [
        top(sliders[0].upcast_ref()),
        top(sliders[1].upcast_ref()),
        top(sliders[2].upcast_ref()),
        top(below.upcast_ref()),
    ];
    let boxes: Vec<_> = tops.windows(2).map(|pair| pair[1] - pair[0]).collect();
    let needs: Vec<_> = sliders.iter().map(|slider| need(slider) as f32).collect();
    assert!(
        boxes[0] >= needs[0] && boxes[1] >= needs[1],
        "{boxes:?} {needs:?}"
    );
    assert_eq!(boxes[2], 20.);
    let ticks = parts(hand.0.upcast_ref(), "indicator");
    assert_eq!(ticks[1].len(), 3);
    for level in [0, 100] {
        if level == 100 {
            below.emit_clicked();
            hand.shows("Level 100").await;
        }
        for slider in &sliders[..2] {
            let room = room(slider);
            let mut parts = Vec::<Widget>::new();
            all(slider.upcast_ref(), &mut parts);
            parts.retain(|w| matches!(w.css_name().as_str(), "slider" | "indicator"));
            // The theme shrinks the thumb of a slider that gets marks over a few frames.
            until("each thumb and mark fits its slider", || {
                let mut places = parts.iter().map(|part| part.compute_bounds(slider));
                places.all(|at| room.contains_rect(&at.unwrap()))
            })
            .await;
        }
    }
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_slider_without_a_height_fits_its_thumb_in_a_real_window() {
    let name = "forms::tests::a_slider_without_a_height_fits_its_thumb_in_a_real_window";
    let plan = contract::compile(LEVELS).unwrap();
    // An installed app with a slider starts here.
    in_app(name, plan, fit_thumbs(), |app, plan| {
        windows::run::<false, _>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
    });
}

#[cfg(feature = "origin")]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_slider_without_a_height_fits_its_thumb_beside_a_collection() {
    let name = "forms::tests::a_slider_without_a_height_fits_its_thumb_beside_a_collection";
    beside_a_collection(name, LEVELS, fit_thumbs());
}

/// Run `source` in a window that also lists a collection.
#[cfg(feature = "origin")]
pub(in crate::desktop) fn beside_a_collection(
    name: &str,
    source: &str,
    hand: impl std::future::Future<Output = ()> + 'static,
) {
    let notes =
        "type Note = {\n  id: string,\n}\ncollection notes: Note key id origin:\n  order (id)\n";
    let list = "      list virtualized=true height=48 estimated-item-height=48:\n        for n in notes:\n          text n.id\n";
    in_collection(name, &format!("{notes}{source}{list}"), hand);
}

/// Run `source`, which has a collection, in a window.
#[cfg(feature = "origin")]
pub(in crate::desktop) fn in_collection(
    name: &str,
    source: &str,
    hand: impl std::future::Future<Output = ()> + 'static,
) {
    alone(name, hand, |name| {
        let root = tempfile::tempdir().unwrap();
        let (app, envelope) = origin::tests::compiled(root.path(), source);
        let options = Options::collection(&app.id, true, envelope.plan(), false);
        let store = root.path().join("data");
        window(name, options, move |font, channels| {
            origin::run::<false>(
                store,
                app,
                envelope,
                Default::default(),
                font,
                channels,
                false,
                #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
                None,
            )
        })
    });
}

const TINT: &str = r##"component App:
  state tint = "#336699"
  state log = ""
  action preview(v: string):
    tint = v
    log = log + " input " + v
  action save(v: string):
    log = log + " change " + v
  action reset:
    tint = "#00ff00"
  view:
    column width=400 height=200 align-items="flex-start":
      input type="color" value=tint input=preview change=save aria-label="Highlight"
      button "Reset" press=reset
      text `Tint ${tint}`
      text `Heard${log}`
"##;

#[allow(deprecated)]
async fn use_color() {
    use gtk4::prelude::{ColorChooserExt, DialogExt};
    let hand = Hand::opened("Tint #336699").await;
    let button: &Button = &first(hand.0.upcast_ref()).unwrap();
    let face = button.child().unwrap();
    assert_eq!((button.width(), button.height()), (36, 36));
    let shown = || {
        let paintable = gtk4::WidgetPaintable::new(Some(&face));
        let frame = gtk4::Snapshot::new();
        paintable.snapshot(&frame, 8., 8.);
        let picture = hand.0.renderer().unwrap().render_texture(
            frame.to_node()?,
            Some(&gtk4::graphene::Rect::new(0., 0., 8., 8.)),
        );
        let mut pixels = vec![0; 8 * 8 * 4];
        picture.download(&mut pixels, 8 * 4);
        // Blue, green, red, alpha.
        let at = &pixels[4 * (8 * 4 + 4)..][..3];
        Some(format!("#{:02x}{:02x}{:02x}", at[2], at[1], at[0]))
    };
    let swatch = async |expected: &str| {
        until(expected, || shown().as_deref() == Some(expected)).await;
    };
    let chooser = &|| {
        let all = Window::list_toplevels().into_iter();
        let open = all.filter_map(|w| w.downcast::<gtk4::ColorChooserDialog>().ok());
        open.filter(|w| w.is_visible()).collect::<Vec<_>>()
    };
    let choose = |from: &'static str, to: &'static str, answer| async move {
        // The second click finds the dialog open.
        button.emit_clicked();
        button.emit_clicked();
        let open = chooser();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].rgba(), gdk::RGBA::parse(from).unwrap());
        assert!(!open[0].uses_alpha());
        open[0].set_rgba(&gdk::RGBA::parse(to).unwrap());
        open[0].response(answer);
        until("the colour dialog closes", || chooser().is_empty()).await;
    };
    swatch("#336699").await;
    choose("#336699", "#cc3366", gtk4::ResponseType::Cancel).await;
    choose("#336699", "#cc3366", gtk4::ResponseType::Ok).await;
    // A cancelled dialog sent nothing before the one choice.
    hand.shows("Heard input #cc3366 change #cc3366").await;
    swatch("#cc3366").await;
    let reset = labelled(hand.0.upcast_ref(), "Reset").unwrap();
    reset
        .ancestor(Button::static_type())
        .and_downcast::<Button>()
        .unwrap()
        .emit_clicked();
    hand.shows("Tint #00ff00").await;
    swatch("#00ff00").await;
    hand.shows("Heard input #cc3366 change #cc3366").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_color_button_opens_the_system_dialog_in_a_real_window() {
    let name = "forms::tests::a_color_button_opens_the_system_dialog_in_a_real_window";
    in_window(name, contract::compile(TINT).unwrap(), use_color());
}

const GROUP: &str = r#"component App
  state log = ""
  action left(e: FocusEvent)
    log = log + " -" + e.target + ">" + (e.relatedTarget ?? "none") + (e.within ? "+" : "")
  action entered(e: FocusEvent)
    log = log + " +" + e.target + "<" + (e.relatedTarget ?? "none") + (e.within ? "+" : "")
  view
    column width=300 height=300
      column focusin=entered focusout=left
        input id="a" value="First" aria-label="First"
        input id="b" value="Second" aria-label="Second"
        button id="in" "Inside"
      input id="c" value="Third" aria-label="Third"
      text `Log${log}`
"#;

async fn move_through_a_group() {
    let hand = Hand::opened("Log").await;
    hand.click("1", "First").await;
    let mut log = "Log +a<none".to_string();
    hand.shows(&log).await;
    for (key, heard) in [
        ("Tab", " -a>b+ +b<a+"),
        ("Tab", " -b>in+"),
        ("shift+Tab", " +b<in+"),
        ("Tab", " -b>in+"),
        ("Tab", ""),
        ("shift+Tab", ""),
        ("shift+Tab", " +b<in+"),
    ] {
        hand.key(key).await;
        log.push_str(heard);
        hand.shows(&log).await;
    }
    hand.click("1", "Third").await;
    log.push_str(" -b>c");
    hand.shows(&log).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_group_hears_whether_the_focus_stays_inside_it_in_a_real_window() {
    let name = "forms::tests::a_group_hears_whether_the_focus_stays_inside_it_in_a_real_window";
    in_window(
        name,
        contract::compile(GROUP).unwrap(),
        move_through_a_group(),
    );
}

const PRESSES: &str = r#"component App
  state log = ""
  action pressed(e: MouseEvent)
    log = log + " " + e.target + "[" + e.pointerType + "]" + (e.getModifierState("CapsLock") ? "caps" : "")
  view
    column width=300 height=300
      button id="save" press=pressed
        column
          text "Draft" id="label"
          text "Save"
      text `Log${log}`
"#;

async fn press_in_turn() {
    let hand = Hand::opened("Log").await;
    let mut log = "Log".to_string();
    for (key, part, heard) in [
        (None, Some("Draft"), " label[mouse]"),
        (None, Some("Save"), " save[mouse]"),
        (Some("space"), None, " save[]"),
        (Some("Caps_Lock"), Some("Save"), " save[mouse]caps"),
        (Some("Caps_Lock"), Some("Draft"), " label[mouse]"),
    ] {
        if let Some(key) = key {
            hand.key(key).await;
        }
        if let Some(part) = part {
            hand.click("1", part).await;
        }
        log.push_str(heard);
        hand.shows(&log).await;
    }
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_press_names_its_element_its_pointer_and_caps_lock_in_a_real_window() {
    let name = "forms::tests::a_press_names_its_element_its_pointer_and_caps_lock_in_a_real_window";
    in_window(name, contract::compile(PRESSES).unwrap(), press_in_turn());
}

const IMPORT: &str = r#"component App:
  state log = ""
  state there = true
  state marks = 0
  state waits = false
  state tag = ""
  state late = false
  state asked = 0
  state reveals = false
  task later when waits:
    after(20, choose)
  action choose:
    showPicker("docs")
  action receive(files: Picked[]):
    log = log + " " + files.map(f => f.name).join("+")
  action stopped:
    log = log + " cancel"
  action remove:
    there = false
  action restore:
    there = true
    showPicker("docs")
  action open(id: string):
    asked = asked + 1
    showPicker(id)
  action renew:
    tag = "new"
    showPicker("docs")
  action order:
    late = true
    showPicker("late")
    showPicker("docs")
  action skip:
    late = false
    showPicker("other")
    showPicker("docs")
  action cover:
    showModal("card")
  action leave:
    close("card")
    showPicker("docs")
  action reveal:
    reveals = !reveals
  action wait:
    waits = true
  action mark:
    marks = marks + 1
  view:
    column width=400 height=600 align-items="flex-start":
      button "Import" press=choose
      button "More" popovertarget="tools"
      column id="tools" popover="auto" role="menu" position="absolute":
        button "From menu" role="menuitem" press=choose popovertarget="tools" popovertargetaction="hide"
      button "Reveal" press=reveal
      button "Remove" press=remove
      button "Restore" press=restore
      button "Attach" press=open("shown")
      button "Kinds" press=open("kind")
      button "Day" press=open("day")
      button "Hour" press=open("hour")
      button "Tint" press=open("tint")
      button "Renew" press=renew
      button "Order" press=order
      button "Skip" press=skip
      button "Cover" press=cover
      button "Mark" press=mark
      button "Later" press=wait
      if there:
        input id="docs" type="file" value=tag accept=".txt" multiple change=receive cancel=stopped display=(reveals ? "flex" : "none") aria-label="Import document"
      if late:
        input id="late" type="file" display="none" aria-label="Late document"
      input id="other" type="file" disabled=!late display="none" aria-label="Other document"
      input id="day" type="date" aria-label="Day"
      input id="hour" type="time" aria-label="Hour"
      input id="tint" type="color" aria-label="Tint"
      input id="shown" type="file" cancel=stopped aria-label="Shown document"
      select id="kind" value="tea" aria-label="Kind":
        option "Tea" value="tea"
        option "Rice" value="rice"
      text `Heard${log}`
      text `Marks ${marks}`
      dialog id="card" aria-label="Card":
        button "Kinds behind" press=open("kind")
        button "Sizes" press=open("size")
        select id="size" value="s" aria-label="Size":
          option "Small" value="s"
          option "Large" value="l"
        button "Docs behind" press=choose
        button "Within" press=open("within")
        input id="within" type="file" display="none" aria-label="Document within"
        button "Leave" press=leave
"#;

#[allow(deprecated)]
async fn use_hidden_file_input() {
    use gtk4::prelude::{DialogExt, FileChooserExt};
    use gtk4::{gio, ResponseType};
    let hand = Hand::opened("Heard").await;
    hand.0.settings().set_gtk_recent_files_enabled(false);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("one.txt");
    std::fs::write(&file, "1").unwrap();
    let dialogs = &|| {
        let all = Window::list_toplevels().into_iter();
        let open = all.filter_map(|w| w.downcast::<gtk4::FileChooserDialog>().ok());
        open.filter(|w| w.is_visible()).collect::<Vec<_>>()
    };
    let opened = async |title: &str| {
        until("the file dialog opens", || !dialogs().is_empty()).await;
        let [dialog] = &dialogs()[..] else {
            panic!("more than one dialog")
        };
        assert_eq!(dialog.title().unwrap(), title);
        // GTK reports an error in a window of its own when a dialog closes while it reads its
        // folder. The dialog has a busy cursor until then.
        until("the dialog lists its folder", || {
            dialog.current_folder().is_some() && dialog.cursor().is_none()
        })
        .await;
        dialog.clone()
    };
    let closed = async || {
        until("the file dialog closes", || dialogs().is_empty()).await;
    };
    let press = |text: &str| {
        let label = labelled(hand.0.upcast_ref(), text).unwrap();
        let button = label.ancestor(Button::static_type());
        button.and_downcast::<Button>().unwrap().emit_clicked();
    };
    let marks = Cell::new(0);
    // The window has done what the earlier presses asked once it shows two later ones.
    let done = async || {
        for _ in 0..2 {
            press("Mark");
            marks.set(marks.get() + 1);
            hand.shows(&format!("Marks {}", marks.get())).await;
        }
    };

    hand.click("1", "Import").await;
    let dialog = opened("Import document").await;
    assert!(labelled(hand.0.upcast_ref(), "Import document").is_none());
    assert!(dialog.selects_multiple());
    assert_eq!(dialog.filter().unwrap().name().unwrap(), ".txt");
    // Another command finds the dialog open.
    press("Import");
    done().await;
    assert_eq!(dialogs(), [dialog.clone()]);
    dialog.set_file(&gio::File::for_path(&file)).unwrap();
    until("the dialog selects the file", || {
        dialog.files().n_items() == 1
    })
    .await;
    dialog.response(ResponseType::Accept);
    hand.shows("Heard one.txt").await;
    closed().await;
    hand.focused("Import").await;

    // Without a window manager, X gives the keyboard to no window after a dialog.
    hand.run(&["windowfocus", "--sync", "%1"]).await;
    hand.key("Return").await;
    opened("Import document")
        .await
        .response(ResponseType::Cancel);
    hand.shows("Heard one.txt cancel").await;
    closed().await;
    hand.focused("Import").await;

    // The focus returns to the button that presented a menu.
    hand.run(&["windowfocus", "--sync", "%1"]).await;
    hand.click("1", "More").await;
    hand.focused("From menu").await;
    hand.key("Return").await;
    opened("Import document")
        .await
        .response(ResponseType::Cancel);
    hand.shows("Heard one.txt cancel cancel").await;
    closed().await;
    hand.focused("More").await;

    // The input leaves while its dialog is open, and comes back with the command.
    press("Import");
    opened("Import document").await;
    press("Remove");
    closed().await;
    press("Import");
    done().await;
    assert!(dialogs().is_empty());
    press("Restore");
    let again = opened("Import document").await;
    hand.shows("Heard one.txt cancel cancel").await;
    again.response(ResponseType::Cancel);
    hand.shows("Heard one.txt cancel cancel cancel").await;
    closed().await;

    // A shown input opens its own dialog, and a second command does not cancel it.
    press("Attach");
    let own = opened("Shown document").await;
    hand.shows("Cancel selection").await;
    press("Attach");
    done().await;
    assert_eq!(dialogs(), [own.clone()]);
    own.response(ResponseType::Cancel);
    hand.shows("Heard one.txt cancel cancel cancel cancel")
        .await;
    closed().await;

    press("Kinds");
    hand.shows("Rice").await;
    hand.key("Escape").await;

    // A timer opens the dialog for the press that started it.
    press("Later");
    opened("Import document")
        .await
        .response(ResponseType::Cancel);
    hand.shows("Heard one.txt cancel cancel cancel cancel cancel")
        .await;
    closed().await;

    for (name, title) in [
        ("Day", Some("Choose date")),
        ("Hour", Some("Choose time")),
        ("Tint", None),
    ] {
        let others = || {
            let all = Window::list_toplevels().into_iter();
            let all = all.filter_map(|w| w.downcast::<Window>().ok());
            // GTK reports a folder that it was still reading when a file dialog closed.
            all.filter(|w| *w != hand.0 && w.is_visible() && !w.is::<gtk4::MessageDialog>())
                .collect::<Vec<_>>()
        };
        press(name);
        until("the picker opens", || others().len() == 1).await;
        let picker = others().remove(0);
        assert!(title.is_none_or(|title| picker.title().unwrap() == title));
        picker.close();
        until("the picker closes", || others().is_empty()).await;
    }

    // The input takes another value while its dialog is open, so a new dialog replaces the old one.
    press("Import");
    let old = opened("Import document").await;
    press("Renew");
    until("the old dialog closes", || !old.is_visible()).await;
    opened("Import document")
        .await
        .response(ResponseType::Cancel);
    hand.shows("Heard one.txt cancel cancel cancel cancel cancel cancel")
        .await;
    closed().await;

    // The first command opens the input that its own action mounts.
    press("Order");
    opened("Late document").await.response(ResponseType::Cancel);
    closed().await;
    // An input that the action disables leaves the press to the next command.
    press("Skip");
    opened("Import document")
        .await
        .response(ResponseType::Cancel);
    closed().await;

    // An input that comes into view has a dialog of its own, so the one without a button closes.
    press("Import");
    let old = opened("Import document").await;
    press("Reveal");
    press("Import");
    until("the old dialog closes", || !old.is_visible()).await;
    let own = opened("Import document").await;
    hand.shows("Cancel selection").await;
    own.set_file(&gio::File::for_path(&file)).unwrap();
    until("the dialog selects the file", || own.files().n_items() == 1).await;
    own.response(ResponseType::Accept);
    let cancels = " cancel".repeat(7);
    hand.shows(&format!("Heard one.txt{cancels} one.txt")).await;
    closed().await;
    press("Reveal");

    // A command cannot open the list of a select behind a dialog.
    let select = first::<gtk4::DropDown>(hand.0.upcast_ref()).unwrap();
    let list = part(select.upcast_ref(), "popover").unwrap();
    let list = list.downcast::<gtk4::Popover>().unwrap();
    list.popdown();
    press("Cover");
    hand.shows("Kinds behind").await;
    let opens = Rc::new(Cell::new(false));
    let seen = opens.clone();
    list.connect_map(move |_| seen.set(true));
    press("Kinds behind");
    // GTK shows a list some time after the command. This one comes later and shows.
    press("Sizes");
    let size = labelled(hand.0.upcast_ref(), "Small").unwrap();
    let size = size.ancestor(gtk4::DropDown::static_type()).unwrap();
    let sizes = part(&size, "popover").unwrap();
    until("the list in the dialog opens", || sizes.is_mapped()).await;
    assert!(!opens.get());
    // Nor the dialog of a hidden input there. One in the dialog opens.
    press("Docs behind");
    press("Within");
    opened("Document within")
        .await
        .response(ResponseType::Cancel);
    closed().await;
    press("Leave");
    opened("Import document")
        .await
        .response(ResponseType::Cancel);
    closed().await;
    until("the card closes", || {
        labelled(hand.0.upcast_ref(), "Leave").is_none()
    })
    .await;

    // The window closes with the dialog open.
    press("Import");
    opened("Import document").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_button_opens_the_dialog_of_a_hidden_file_input_in_a_real_window() {
    let name = "forms::tests::a_button_opens_the_dialog_of_a_hidden_file_input_in_a_real_window";
    in_window(
        name,
        contract::compile(IMPORT).unwrap(),
        use_hidden_file_input(),
    );
}

#[cfg(feature = "origin")]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_button_opens_the_dialog_of_a_hidden_file_input_beside_a_collection() {
    let name = "forms::tests::a_button_opens_the_dialog_of_a_hidden_file_input_beside_a_collection";
    beside_a_collection(name, IMPORT, use_hidden_file_input());
}

const KEYS: &str = r##"component App:
  state heard = ""
  action hear(k: string):
    heard = heard + k
    if k == "o" || k == "Escape":
      showPicker("docs")
    if k == "d":
      showPicker("day")
    if k == "c":
      showPicker("tint")
    if k == "k":
      showPicker("kind")
  view:
    column width=400 height=300 keydown=hear:
      button "Go"
      text `Heard${heard}`
      input id="docs" type="file" display="none" aria-label="Import document"
      input id="day" type="date" aria-label="Day"
      input id="tint" type="color" value="#336699" aria-label="Tint"
      select id="kind" value="tea" aria-label="Kind":
        option "Tea" value="tea"
        option "Rice" value="rice"
"##;

async fn open_with_keys() {
    let hand = Hand::opened("Heard").await;
    let others = || {
        let all = Window::list_toplevels().into_iter();
        let all = all.filter_map(|w| w.downcast::<Window>().ok());
        all.filter(|w| *w != hand.0 && w.is_visible())
            .collect::<Vec<_>>()
    };
    // The window has just opened, so no control has the focus.
    hand.key("Escape").await;
    hand.shows("HeardEscape").await;
    // The page has done what Escape asked once it shows the next key.
    hand.key("x").await;
    hand.shows("HeardEscapex").await;
    assert!(others().is_empty(), "Escape opens nothing");
    for (key, title) in [
        ("o", "Import document"),
        ("d", "Choose date"),
        ("c", "Pick a Color"),
    ] {
        hand.key(key).await;
        until("the picker opens", || others().len() == 1).await;
        let picker = others().remove(0);
        assert_eq!(picker.title().unwrap(), title);
        // GTK reads the folder of a file dialog and reports an error in a window of its own.
        until("the picker is ready", || picker.cursor().is_none()).await;
        picker.close();
        until("the picker closes", || others().is_empty()).await;
        // Without a window manager, X gives the keyboard to no window after a dialog.
        hand.run(&["windowfocus", "--sync", "%1"]).await;
    }
    hand.shows("HeardEscapexodc").await;
    hand.key("k").await;
    hand.shows("Rice").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_key_opens_a_picker_in_a_real_window() {
    let name = "forms::tests::a_key_opens_a_picker_in_a_real_window";
    in_window(name, contract::compile(KEYS).unwrap(), open_with_keys());
}
