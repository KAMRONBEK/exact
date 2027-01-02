use super::super::layers::tests::{
    cancel_around_a_claim, in_app, in_window, labelled, until, Hand,
};
use super::*;

#[path = "contacts_tests/areas.rs"]
mod areas;
#[path = "contacts_tests/captures.rs"]
mod captures;
#[path = "contacts_tests/controls.rs"]
mod controls;
#[path = "contacts_tests/menus.rs"]
mod menus;
#[path = "contacts_tests/rest.rs"]
mod rest;

const PAGE: &str = r#"component App:
  state log = ""
  state overs = 0
  state way = 0
  state off = false
  state gone = false
  state presses = 0
  action down(id: string, e: PointerEvent):
    way = 0
    log = `${log}${id}:down ${e.button} ${e.buttons} ${e.pointerType} ${e.isPrimary} ${round(e.offsetX)},${round(e.offsetY)} ${e.pressure} ${e.shiftKey}; `
  action move(id: string, e: PointerEvent):
    if e.buttons == 0:
      overs = overs + 1
    else:
      way = round(way + e.movementX)
      log = `${log}${id}:move ${e.button} ${round(e.offsetX)}; `
  action up(id: string, e: PointerEvent):
    log = `${log}${id}:up ${e.button} ${e.buttons} ${round(e.offsetX)}; `
  action lost(id: string, e: PointerEvent):
    log = `${log}${id}:cancel ${e.buttons}; `
  action ask(e: PointerEvent):
    log = `${log}ask:down; `
    showModal("card")
  action further(e: PointerEvent):
    log = `${log}further:down; `
    showModal("next")
  action lock(e: PointerEvent):
    log = `${log}lock:down; `
    off = true
  action drop(e: PointerEvent):
    log = `${log}drop:down; `
    gone = true
  action word:
    log = `${log}word:down; `
  action press:
    presses = presses + 1
  action clear:
    log = ""
    overs = 0
  view:
    column width=400 height=800:
      box width=200 height=40 pointerdown=down("grip") pointermove=move("grip") pointerup=up("grip") pointercancel=lost("grip"):
        text "Grip"
      column width=300 height=140 pointerdown=down("area") pointerup=up("area"):
        button "Inner" press=press width=100 height=30
        input value="Field" aria-label="Field" width=100 height=40
        box width=100 height=30 pointerdown=down("inside"):
          text "Inside"
      button "Talk" press=press pointerdown=down("talk") pointermove=move("talk") pointerup=up("talk") width=100 height=30
      button "Hold" press=press pointerdown=down("hold") pointerup=up("hold") width=100 height=30
      box width=100 height=30 pointerdown=ask pointerup=up("ask") pointercancel=lost("ask"):
        text "Ask"
      button "Lock" disabled=off pointerdown=lock pointerup=up("lock") pointercancel=lost("lock") width=100 height=30
      input type="range" value=50 pointerdown=down("level") pointermove=move("level") pointerup=up("level") aria-label="Level" width=100 height=30
      if !gone:
        box width=100 height=30 pointerdown=drop pointerup=up("drop") pointercancel=lost("drop"):
          text "Drop"
      button "Clear" press=clear width=100 height=30
      text "Word" pointerdown=word
      text `Log ${log}.`
      text `Overs ${overs}`
      text `Way ${way}, presses ${presses}`
      dialog id="card" aria-label="Card":
        button "Close" commandfor="card" command="close"
        box width=100 height=30 pointerdown=further pointerup=up("further") pointercancel=lost("further"):
          text "Further"
      dialog id="next" aria-label="Next":
        button "Back" commandfor="next" command="close"
"#;

const GRIP: f32 = 0.;
const INNER: f32 = 40.;
const INSIDE: f32 = 110.;
const TALK: f32 = 180.;
const HOLD: f32 = 210.;
const ASK: f32 = 240.;
const LOCK: f32 = 270.;
const LEVEL: f32 = 300.;
const DROP: f32 = 330.;

fn on_surface(hand: &Hand, [x, y]: [f32; 2]) -> [f64; 2] {
    let page = native::aim::viewport(&hand.0).unwrap();
    let place = page.compute_point(&hand.0, &gtk4::graphene::Point::new(x, y));
    let (place, (dx, dy)) = (place.unwrap(), hand.0.surface_transform());
    [f64::from(place.x()) + dx, f64::from(place.y()) + dy]
}

/// Move the pointer to a place in the element whose top is at `top` in the page, and then do the
/// rest.
async fn at(hand: &Hand, top: f32, [x, y]: [f32; 2], then: &[&str]) {
    let [x, y] = on_surface(hand, [x, top + y]).map(|v| (v.round() as i32).to_string());
    hand.run(&[&["mousemove", "--window", "%1", &x, &y], then].concat())
        .await;
}

/// Wait until the window has placed what says `text`. GTK shows a dialog or a panel before it lays
/// it out, and until then all that is in it has its place in the corner of the page.
async fn placed(hand: &Hand, text: &str) -> Widget {
    hand.shows(text).await;
    let words = labelled(hand.0.upcast_ref(), text).unwrap();
    hand.eventually(|_| words.width() > 0).await;
    words
}

/// Let the presses of a double click be a minute apart. A test that waits for the window between
/// them can take longer than the half a second that a person has.
fn slow_clicks() {
    let settings = gtk4::Settings::default().unwrap();
    settings.set_gtk_double_click_time(60_000);
}

async fn cleared(hand: &Hand) {
    hand.click("1", "Clear").await;
    logs(hand, "").await;
}

async fn use_page() {
    let hand = Hand::opened("Grip").await;
    // A box follows its press outside its bounds, and other elements hear nothing of it.
    at(
        &hand,
        GRIP,
        [20., 10.],
        &["keydown", "shift", "mousedown", "1", "keyup", "shift"],
    )
    .await;
    let down = "grip:down 0 1 mouse true 20,10 0.5 true; ";
    logs(&hand, down).await;
    at(&hand, GRIP, [30., 100.], &[]).await;
    logs(&hand, &format!("{down}grip:move -1 30; ")).await;
    at(&hand, GRIP, [250., 100.], &[]).await;
    let moved = format!("{down}grip:move -1 30; grip:move -1 250; ");
    logs(&hand, &moved).await;
    at(&hand, GRIP, [250., 100.], &["mouseup", "1"]).await;
    logs(&hand, &format!("{moved}grip:up 0 0 250; ")).await;
    // The way is the sum of `movementX`.
    let status = |way: i32, presses: i32| format!("Way {way}, presses {presses}");
    cleared(&hand).await;
    hand.shows(&status(230, 0)).await;
    // With no button down, `pointermove` tells of the pointer over the box.
    at(&hand, GRIP, [40., 10.], &[]).await;
    hand.shows("Overs 1").await;
    at(&hand, GRIP, [50., 10.], &[]).await;
    hand.shows("Overs 2").await;
    // A held pointer keeps its last point while it is outside the element and the window.
    let beyond = (hand.0.width() + 200) as f32;
    at(&hand, GRIP, [20., 10.], &["mousedown", "1"]).await;
    at(&hand, GRIP, [30., 100.], &[]).await;
    at(&hand, GRIP, [beyond, 100.], &[]).await;
    at(&hand, GRIP, [45., 10.], &[]).await;
    hand.shows(&status(25, 0)).await;
    hand.run(&["mouseup", "1"]).await;
    cleared(&hand).await;
    // The other buttons send nothing, and neither does an element that hears it inside.
    at(&hand, GRIP, [40., 10.], &["click", "3"]).await;
    cleared(&hand).await;
    hand.click("1", "Field").await;
    hand.focused("Field").await;
    let field = "area:down 0 1 mouse true 50,50 0.5 false; area:up 0 0 50; ";
    logs(&hand, field).await;
    cleared(&hand).await;
    at(&hand, INSIDE, [5., 5.], &["click", "1"]).await;
    logs(&hand, "inside:down 0 1 mouse true 5,5 0.5 false; ").await;
    cleared(&hand).await;
    // A button keeps its press, and the box around it hears the pointer.
    at(&hand, INNER, [50., 15.], &["click", "1"]).await;
    hand.shows(&status(0, 1)).await;
    logs(
        &hand,
        "area:down 0 1 mouse true 50,15 0.5 false; area:up 0 0 50; ",
    )
    .await;
    cleared(&hand).await;
    // The release comes before the press of the button, and a drag ends without one.
    at(&hand, TALK, [20., 10.], &["click", "1"]).await;
    hand.shows(&status(0, 2)).await;
    logs(
        &hand,
        "talk:down 0 1 mouse true 20,10 0.5 false; talk:up 0 0 20; ",
    )
    .await;
    at(&hand, TALK, [20., 10.], &["mousedown", "1"]).await;
    at(&hand, TALK, [40., 10.], &["mouseup", "1"]).await;
    let click = "talk:down 0 1 mouse true 20,10 0.5 false; talk:up 0 0 20; ";
    let drag = "talk:down 0 1 mouse true 20,10 0.5 false; talk:move -1 40; talk:up 0 0 40; ";
    logs(&hand, &format!("{click}{drag}")).await;
    // Without `pointermove` a long way still presses.
    at(&hand, HOLD, [20., 10.], &["mousedown", "1"]).await;
    at(&hand, HOLD, [40., 10.], &["mouseup", "1"]).await;
    let hold = "hold:down 0 1 mouse true 20,10 0.5 false; hold:up 0 0 40; ";
    logs(&hand, &format!("{click}{drag}{hold}")).await;
    hand.shows(&status(0, 3)).await;
    cleared(&hand).await;
    // A slider follows its own press.
    at(&hand, LEVEL, [20., 15.], &["mousedown", "1"]).await;
    at(&hand, LEVEL, [40., 15.], &["mouseup", "1"]).await;
    let level = "level:down 0 1 mouse true 20,15 0.5 false; level:move -1 40; level:up 0 0 40; ";
    logs(&hand, level).await;
    hand.shows(&status(20, 3)).await;
    cleared(&hand).await;
    hand.click("1", "Word").await;
    logs(&hand, "word:down; ").await;
    cleared(&hand).await;
    // A disabled element hears one end, and a removed one nothing more.
    at(&hand, LOCK, [20., 10.], &["mousedown", "1"]).await;
    logs(&hand, "lock:down; lock:cancel 0; ").await;
    hand.run(&["mouseup", "1"]).await;
    at(&hand, DROP, [20., 10.], &["mousedown", "1"]).await;
    logs(&hand, "lock:down; lock:cancel 0; drop:down; ").await;
    hand.run(&["mouseup", "1"]).await;
    // A dialog takes the pointer.
    at(&hand, ASK, [20., 10.], &["mousedown", "1"]).await;
    let ends = "lock:down; lock:cancel 0; drop:down; ask:down; ask:cancel 0; ";
    logs(&hand, ends).await;
    hand.run(&["mouseup", "1"]).await;
    // So does a dialog that opens from another one.
    let further = placed(&hand, "Further").await;
    let place = further.compute_point(&hand.0, &gtk4::graphene::Point::new(5., 5.));
    let (place, (dx, dy)) = (place.unwrap(), hand.0.surface_transform());
    let place = [f64::from(place.x()) + dx, f64::from(place.y()) + dy];
    let [x, y] = place.map(|v| (v.round() as i32).to_string());
    hand.run(&["mousemove", "--window", "%1", &x, &y, "mousedown", "1"])
        .await;
    let ends = format!("{ends}further:down; further:cancel 0; ");
    logs(&hand, &ends).await;
    hand.run(&["mouseup", "1"]).await;
    hand.shows("Back").await;
    hand.click("1", "Back").await;
    hand.click("1", "Close").await;
    hand.eventually(|w| labelled(w.upcast_ref(), "Close").is_none())
        .await;
    at(&hand, HOLD, [20., 10.], &["click", "1"]).await;
    logs(
        &hand,
        &format!("{ends}hold:down 0 1 mouse true 20,10 0.5 false; hold:up 0 0 20; "),
    )
    .await;
    hand.0.close();
}

/// Wait for the log to be `text`.
async fn logs(hand: &Hand, text: &str) {
    logs_as(hand, text, str::to_owned).await;
}

/// Wait for the log of a finger. The worker joins the moves that wait together, so any number of
/// moves over one element counts as one.
async fn swiped(hand: &Hand, text: &str) {
    logs_as(hand, text, |log| {
        let mut steps: Vec<_> = log.split_inclusive("; ").collect();
        steps.dedup_by(|step, last| step == last && step.starts_with("move:"));
        steps.concat()
    })
    .await;
}

async fn logs_as(hand: &Hand, text: &str, read: impl Fn(&str) -> String) {
    fn log(widget: &Widget) -> Option<String> {
        let label = widget.downcast_ref::<Label>().map(|l| l.text());
        let children = std::iter::successors(widget.first_child(), WidgetExt::next_sibling);
        let said = label.and_then(|l| Some(l.strip_prefix("Log ")?.strip_suffix('.')?.to_owned()));
        said.or_else(|| children.into_iter().find_map(|child| log(&child)))
    }
    let seen = || log(hand.0.upcast_ref()).map(|log| read(&log));
    until(|| seen().as_deref() == Some(text)).await;
    assert_eq!(seen().as_deref(), Some(text));
}

#[test]
fn seeded_an_element_gets_only_the_edges_that_it_hears() {
    use ContactEdge::{Cancel, Down, Move, Over, Up};
    let target = Target {
        visit: 1,
        node: 2,
        generation: 3,
    };
    let moves = PointerHandlers {
        moves: true,
        ..Default::default()
    };
    let up = PointerHandlers {
        up: true,
        ..Default::default()
    };
    let told = |hears| {
        let (trail, (tx, rx)) = (Trail::default(), std::sync::mpsc::channel());
        for (edge, x) in [
            (Over, 1.),
            (Down, 5.),
            (Move, 7.),
            (Cancel, 8.),
            (Down, 10.),
            (Move, 13.),
            (Up, 14.),
            (Over, 20.),
        ] {
            let at = exact_engine_api::MouseRelease {
                client: [x, 0.],
                border: None,
                modifiers: 0,
                detail: 1,
            };
            let contact = Contact {
                edge,
                at,
                pointer: PointerType::Mouse,
                pressure: 0.5,
                moved: [0.; 2],
                aim: None,
            };
            // The pointer comes back over the element before each event.
            if edge != Over {
                trail.enter();
            }
            trail.tell(hears, target, &tx, contact);
        }
        drop(tx);
        let sent = rx.into_iter().map(|action| match action {
            Action::Contact(_, contact) => (contact.edge, contact.moved[0], contact.pressure),
            _ => unreachable!(),
        });
        sent.collect::<Vec<_>>()
    };
    assert_eq!(
        told(moves),
        [
            (Over, 0., 0.),
            (Move, 2., 0.5),
            (Move, 3., 0.5),
            (Over, 6., 0.)
        ]
    );
    assert_eq!(told(up), [(Cancel, 1., 0.), (Up, 1., 0.)]);
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_elements_hear_one_end_of_each_press_in_a_real_window() {
    let name = "contacts::tests::seeded_elements_hear_one_end_of_each_press_in_a_real_window";
    in_window(name, contract::compile(PAGE).unwrap(), use_page());
}

const PANES: &str = r#"component App:
  state log = ""
  state way = 0
  action down(id: string, e: PointerEvent):
    log = `${log}${id}:down ${e.pointerType}; `
  action move(e: PointerEvent):
    way = round(e.movementX)
  action up(id: string):
    log = `${log}${id}:up; `
  action lost(id: string):
    log = `${log}${id}:cancel; `
  action over(id: string):
    log = `${log}${id}:over; `
  view:
    column width=400 height=400:
      box width=200 height=60 pointerdown=down("pane") pointermove=move pointerup=up("pane") pointercancel=lost("pane"):
        scroll width=200 height=60:
          column width=200 height=600:
            text "Pane"
      scroll width=200 height=60 touch-action="none" pointerdown=down("still") pointerup=up("still") pointercancel=lost("still"):
        column width=200 height=600:
          text "Still"
      input type="range" value=50 pointermove=move pointerup=up("level") aria-label="Level" width=200 height=30
      row width=200 height=40 pointerdown=down("form"):
        input type="checkbox" checked=false aria-label="Check" width=30 height=30
        input type="date" value="2028-02-01" aria-label="Date" width=150 height=40
      box width=200 height=60 touch-action="none" pointerdown=down("kept") pointermove=move pointerup=up("kept") pointercancel=lost("kept"):
        scroll width=200 height=60:
          column width=200 height=600:
            text "Kept"
      box width=200 height=40 pointermove=over("outer"):
        box width=100 height=40 pointermove=over("inner"):
          text "Inner"
      text `Log ${log}.`
      text `Way ${way}`
"#;

const STILL: f32 = 60.;
const RANGE: f32 = 120.;
const FORM: f32 = 150.;
const KEPT: f32 = 190.;
const OVER: f32 = 250.;

/// Send an event of the finger `sequence` at a place in the page. No X11 tool sends a touch, so this
/// fills in the event of GDK's backends (`_GdkTouchEvent` in GTK's gdkeventsprivate.h) and hands it
/// to the surface. The first finger also acts as the pointer.
async fn touch(hand: &Hand, kind: gdk::EventType, sequence: usize, place: [f32; 2]) {
    use glib::{gobject_ffi, translate::*};
    #[repr(C)]
    struct Touch {
        class: *const (),
        count: i32,
        kind: i32,
        surface: *mut gdk::ffi::GdkSurface,
        device: *mut gdk::ffi::GdkDevice,
        time: u32,
        flags: u16,
        state: u32,
        at: [f64; 2],
        axes: *const f64,
        sequence: usize,
        touch_emulating: i32,
        pointer_emulated: i32,
    }
    let surface = hand.0.surface().unwrap();
    let device = surface.display().default_seat().unwrap().pointer();
    let device = device.unwrap();
    // SAFETY: GObject fills in the class of a zeroed instance, whose size is checked. The shared
    // count (`grefcount`, below zero) never ends, so nothing frees what the event points to.
    unsafe {
        let class = gdk::ffi::gdk_touch_event_get_type();
        let mut query = std::mem::zeroed();
        gobject_ffi::g_type_query(class, &mut query);
        assert_eq!(query.instance_size as usize, size_of::<Touch>());
        let event = gobject_ffi::g_type_create_instance(class).cast::<Touch>();
        (*event).count = -1000;
        (*event).kind = kind.into_glib();
        (*event).surface = surface.to_glib_none().0;
        (*event).device = device.to_glib_none().0;
        (*event).time = (glib::monotonic_time() / 1000) as u32;
        (*event).at = on_surface(hand, place);
        (*event).sequence = sequence;
        (*event).touch_emulating = (sequence == FINGER).into();
        let mut handled = 0;
        let from = (*event).surface.cast();
        let handled: *mut i32 = &mut handled;
        gobject_ffi::g_signal_emit_by_name(from, c"event".as_ptr(), event, handled);
    }
    glib::timeout_future(std::time::Duration::from_millis(20)).await;
}

/// The sequence of the first finger.
const FINGER: usize = 7;

/// Drag a finger from a place in the page along `ways` from it, and lift it.
async fn drags(hand: &Hand, [x, y]: [f32; 2], ways: &[[f32; 2]]) {
    use gdk::EventType::{TouchBegin, TouchEnd, TouchUpdate};
    let place = |[across, down]: [f32; 2]| [x + across, y + down];
    touch(hand, TouchBegin, FINGER, [x, y]).await;
    for way in ways {
        touch(hand, TouchUpdate, FINGER, place(*way)).await;
    }
    touch(hand, TouchEnd, FINGER, place(*ways.last().unwrap())).await;
}

/// Drag a finger up from a place in the page.
async fn swipes(hand: &Hand, from: [f32; 2]) {
    let ways = [3., 6., 9., 15., 30., 45.].map(|way| [0., -way]);
    drags(hand, from, &ways).await;
}

/// How far the scroller at a place in the page has scrolled.
fn scrolled(hand: &Hand, [x, y]: [f32; 2]) -> f64 {
    let page = native::aim::viewport(&hand.0).unwrap();
    let hit = page.pick(x.into(), y.into(), gtk4::PickFlags::DEFAULT);
    let scroller = hit.and_then(|w| w.ancestor(ScrolledWindow::static_type()));
    let axis = scroller.and_downcast::<ScrolledWindow>().unwrap();
    axis.vadjustment().value()
}

async fn use_panes() {
    let hand = Hand::opened("Pane").await;
    // Only the innermost element tells of a move, and the window hears it too.
    let window = gtk4::EventControllerMotion::new();
    let heard = Rc::new(Cell::new(false));
    let hears = heard.clone();
    window.connect_motion(move |_, _, _| hears.set(true));
    hand.0.add_controller(window);
    at(&hand, OVER, [30., 30.], &[]).await;
    logs(&hand, "inner:over; ").await;
    assert!(heard.replace(false), "the move goes on to the window");
    at(&hand, OVER, [150., 30.], &[]).await;
    let over = "inner:over; outer:over; ";
    logs(&hand, over).await;
    // The row hears the press of its checkbox and its date, and the box none of its scroll bar. A
    // release beside the date opens nothing.
    at(&hand, FORM, [15., 15.], &["click", "1"]).await;
    at(&hand, FORM, [100., 20.], &["mousedown", "1"]).await;
    at(&hand, 0., [300., 20.], &["mouseup", "1"]).await;
    at(&hand, 0., [197., 20.], &["mousedown", "1"]).await;
    at(&hand, 0., [197., 40.], &["mouseup", "1"]).await;
    let over = format!("{over}form:down mouse; form:down mouse; ");
    logs(&hand, &over).await;
    let moves = until(|| scrolled(&hand, [50., 30.]) > 0.).await;
    assert!(moves, "the bar scrolls");
    // A finger scrolls what is under it, unless that has `touch-action="none"`.
    swipes(&hand, [50., STILL + 50.]).await;
    logs(&hand, &format!("{over}still:down touch; still:up; ")).await;
    assert_eq!(scrolled(&hand, [50., STILL + 30.]), 0.);
    at(&hand, 0., [197., 40.], &["mousedown", "1"]).await;
    at(&hand, 0., [197., 0.], &["mouseup", "1"]).await;
    until(|| scrolled(&hand, [50., 30.]) == 0.).await;
    // This move follows the release of the bar, which holds the pointer until then.
    at(&hand, OVER, [30., 30.], &[]).await;
    let log = format!("{over}still:down touch; still:up; inner:over; ");
    logs(&hand, &log).await;
    swipes(&hand, [50., 50.]).await;
    let log = format!("{log}pane:down touch; pane:cancel; ");
    logs(&hand, &log).await;
    assert!(scrolled(&hand, [50., 30.]) > 0.);
    // `touch-action` around a scroller does not hold it.
    swipes(&hand, [50., KEPT + 50.]).await;
    let log = format!("{log}kept:down touch; kept:cancel; ");
    logs(&hand, &log).await;
    assert!(scrolled(&hand, [50., KEPT + 30.]) > 0.);
    // The first move after a press on a slider measures from the release.
    at(&hand, RANGE, [20., 15.], &["mousedown", "1"]).await;
    at(&hand, RANGE, [80., 15.], &["mouseup", "1"]).await;
    logs(&hand, &format!("{log}level:up; ")).await;
    at(&hand, RANGE, [90., 15.], &[]).await;
    hand.shows("Way 10").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_scrollers_keep_their_press_from_a_box_in_a_real_window() {
    let name = "contacts::tests::seeded_scrollers_keep_their_press_from_a_box_in_a_real_window";
    in_window(name, contract::compile(PANES).unwrap(), use_panes());
}

/// A browser gives the same log for the same mouse.
const TARGETS: &str = r#"component App:
  state log = ""
  action hear(name: string, e: PointerEvent):
    log = `${log}${name}:${e.target} ${e.width}x${e.height}; `
  action clear:
    log = ""
  view:
    column id="page" width=400 height=600:
      box id="outer" width=200 height=100 touch-action="none" pointerdown=hear("down") pointerup=hear("up"):
        box id="inner" width=100 height=60:
          text "Word"
        box width=100 height=40
      box id="after" width=200 height=40:
        text "After"
      box id="rail" width=200 height=40 pointerdown=hear("down") pointermove=hear("move") pointerup=hear("up"):
        box id="thumb" width=60 height=40
      scroll id="list" width=200 height=60:
        box id="row" width=180 height=200 pointerdown=hear("down") pointerup=hear("up")
      input id="level" type="range" value=50 pointerdown=hear("down") pointerup=hear("up") aria-label="Level" width=200 height=30
      button "Clear" press=clear width=100 height=30
      text `Log ${log}.`
      button "Ask" commandfor="card" command="show-modal" width=100 height=30
      dialog id="card" aria-label="Card":
        box id="grip" width=100 height=40 pointerdown=hear("down") pointerup=hear("up"):
          text "Grip"
"#;

async fn use_targets() {
    const OUTER: f32 = 0.;
    const AFTER: f32 = 100.;
    const RAIL: f32 = 140.;
    const LIST: f32 = 180.;
    const LEVEL: f32 = 240.;
    let hand = Hand::opened("Word").await;
    let press = ["mousedown", "1"].as_slice();
    let lift = ["mouseup", "1"].as_slice();
    // Text without an `id` gives the box around it, and so does a box without one.
    at(&hand, OUTER, [10., 10.], press).await;
    at(&hand, OUTER, [20., 80.], lift).await;
    logs(&hand, "down:inner 1x1; up:outer 1x1; ").await;
    cleared(&hand).await;
    // The release belongs to the box that heard the press, and names what is under it.
    at(&hand, OUTER, [150., 30.], press).await;
    at(&hand, AFTER, [150., 20.], lift).await;
    logs(&hand, "down:outer 1x1; up:after 1x1; ").await;
    cleared(&hand).await;
    // The move that starts a drag still names what is under it. Then the box holds the pointer.
    at(&hand, RAIL, [20., 20.], press).await;
    at(&hand, RAIL, [40., 20.], &[]).await;
    let drag = "move:thumb 1x1; down:thumb 1x1; move:thumb 1x1; ";
    logs(&hand, drag).await;
    at(&hand, RAIL, [45., 20.], &[]).await;
    let drag = format!("{drag}move:rail 1x1; ");
    logs(&hand, &drag).await;
    at(&hand, OUTER, [50., 20.], &[]).await;
    let drag = format!("{drag}move:rail 1x1; ");
    logs(&hand, &drag).await;
    hand.run(lift).await;
    logs(&hand, &format!("{drag}up:rail 1x1; ")).await;
    cleared(&hand).await;
    // The scroller hides the part of the row under the slider, which holds its own pointer.
    at(&hand, LIST, [20., 20.], press).await;
    at(&hand, LEVEL, [20., 15.], lift).await;
    logs(&hand, "down:row 1x1; up:level 1x1; ").await;
    cleared(&hand).await;
    at(&hand, LEVEL, [100., 15.], press).await;
    at(&hand, AFTER, [100., 20.], lift).await;
    logs(&hand, "down:level 1x1; up:level 1x1; ").await;
    cleared(&hand).await;
    // A finger keeps the target of its press.
    swipes(&hand, [20., OUTER + 80.]).await;
    logs(&hand, "down:outer 1x1; up:outer 1x1; ").await;
    // Outside a dialog is its backdrop.
    hand.click("1", "Ask").await;
    let grip = placed(&hand, "Grip").await;
    let [x, y] = native::aim::bounds(&grip).map(|b| [b.x(), b.y()]).unwrap();
    at(&hand, y, [x + 5., 5.], press).await;
    at(&hand, OUTER, [5., 5.], lift).await;
    let ends = "down:outer 1x1; up:outer 1x1; down:grip 1x1; up:card 1x1; ";
    logs(&hand, ends).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_pointer_names_its_target_in_a_real_window() {
    let name = "contacts::tests::seeded_a_pointer_names_its_target_in_a_real_window";
    in_window(name, contract::compile(TARGETS).unwrap(), use_targets());
}

/// The page is scrolled by the height of its first box. A browser gives the same log.
const PLACES: &str = r#"component App:
  state log = ""
  action hear(name: string, e: PointerEvent):
    log = `${log}${name}:${e.target}; `
  action clear:
    log = ""
  view:
    column id="page" width=400 height=2000:
      box id="top" width=200 height=40:
        box id="pin" position="fixed" left=300 top=10 width=80 height=40
      box id="card" width=200 height=60 pointerdown=hear("down") pointerup=hear("up"):
        text "Card"
      box id="below" width=200 height=40
      box id="clip" width=200 height=40 overflow="hidden":
        box id="tall" width=180 height=100 flex-shrink=0 pointerdown=hear("down") pointerup=hear("up")
      box id="floor" width=200 height=60
      box id="rail" width=200 height=60 touch-action="none" pointerdown=hear("down") pointermove=hear("move") pointerup=hear("up"):
        box id="thumb" width=60 height=60
      button "Clear" press=clear width=100 height=30
      text `Log ${log}.`
      button "Ask" commandfor="sheet" command="show-modal" width=100 height=30
      dialog id="sheet" aria-label="Sheet":
        box id="grip" width=100 height=40 pointerdown=hear("down") pointerup=hear("up"):
          text "Grip"
        box id="side" width=100 height=40:
          text "Side"
"#;

async fn use_places() {
    const CARD: f32 = 0.;
    const BELOW: f32 = 60.;
    const CLIP: f32 = 100.;
    const FLOOR: f32 = 140.;
    const RAIL: f32 = 200.;
    let hand = Hand::opened("Card").await;
    let press = ["mousedown", "1"].as_slice();
    let lift = ["mouseup", "1"].as_slice();
    let card = labelled(hand.0.upcast_ref(), "Card").unwrap();
    let page = card.ancestor(ScrolledWindow::static_type());
    let axis = page.and_downcast::<ScrolledWindow>().unwrap().vadjustment();
    // GTK moves the page only once it has laid it out.
    while native::aim::bounds(&card).unwrap().y() != 0. {
        axis.set_value(40.);
        glib::timeout_future(std::time::Duration::from_millis(20)).await;
    }
    for (from, [x, y], to) in [
        (CARD, [150., BELOW + 20.], "down:card; up:below; "),
        // A fixed box stays while the page scrolls.
        (CARD, [340., 30.], "down:card; up:pin; "),
        // The box around it hides the part of the row over the floor.
        (CLIP, [150., FLOOR + 20.], "down:tall; up:floor; "),
    ] {
        at(&hand, from, [150., 20.], press).await;
        at(&hand, 0., [x, y], lift).await;
        logs(&hand, to).await;
        cleared(&hand).await;
    }
    // A finger keeps the target of its press until the rail takes the drag.
    swipes(&hand, [20., RAIL + 50.]).await;
    swiped(&hand, "down:thumb; move:thumb; move:rail; up:rail; ").await;
    cleared(&hand).await;
    hand.click("1", "Ask").await;
    placed(&hand, "Grip").await;
    let place = |text| {
        let widget = labelled(hand.0.upcast_ref(), text).unwrap();
        native::aim::bounds(&widget).map(|b| [b.x() + 5., b.y() + 5.])
    };
    let (grip, side) = (place("Grip").unwrap(), place("Side").unwrap());
    at(&hand, 0., grip, press).await;
    at(&hand, 0., side, lift).await;
    logs(&hand, "down:grip; up:side; ").await;
    at(&hand, 0., grip, press).await;
    at(&hand, 0., [5., 5.], lift).await;
    logs(&hand, "down:grip; up:side; down:grip; up:sheet; ").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_pointer_names_what_it_is_over_in_a_real_window() {
    let name = "contacts::tests::seeded_a_pointer_names_what_it_is_over_in_a_real_window";
    in_window(name, contract::compile(PLACES).unwrap(), use_places());
}

/// Which presses an element captures, and what a finger keeps. A browser gives the same log.
const HOLDS: &str = r#"component App:
  state log = ""
  state gone = false
  action hear(name: string, e: PointerEvent):
    log = `${log}${name}:${e.target}; `
  action take(e: PointerEvent):
    log = `${log}take:${e.target}; `
    gone = true
  action clear:
    log = ""
  view:
    column id="page" width=400 height=400:
      row height=30:
        button "Clear" press=clear width=100 height=30
        button "More" popovertarget="tools" width=100 height=30
      box id="card" width=200 height=40 touch-action="none" pointerdown=hear("down") pointerup=hear("up"):
        box id="side" width=40 height=20:
          box id="wide" width=150 height=20 flex-shrink=0
      box id="rail" width=200 height=60 touch-action="none" pointerdown=hear("down") pointermove=hear("move"):
        box id="thumb" width=60 height=60
      scroll id="list" width=200 height=60:
        box id="row" width=180 height=600 pointerdown=hear("down") pointermove=hear("move") pointerup=hear("up") pointercancel=hear("cancel"):
          box id="cell" width=60 height=600
      box id="nest" width=200 height=60 touch-action="none" pointerdown=take pointerup=hear("up"):
        if !gone:
          box id="egg" width=60 height=60
      text `Log ${log}.`
      column id="tools" popover="auto" role="menu" position="absolute" width=200 height=120:
        box id="slider" width=200 height=60 pointerdown=hear("down") pointermove=hear("move") pointerup=hear("up"):
          box id="knob" width=60 height=60:
            text "Knob"
"#;

async fn use_holds() {
    let hand = Hand::opened("Clear").await;
    let press = ["mousedown", "1"].as_slice();
    let lift = ["mouseup", "1"].as_slice();
    at(&hand, 0., [300., 10.], &[]).await;
    for (from, log) in [
        // The child is outside the box around it.
        ([100., 40.], "down:wide; up:wide; "),
        // Without an end the rail captures nothing.
        ([20., 120.], "down:thumb; move:thumb; "),
        // The row captures the finger before the scroller takes it.
        ([20., 180.], "down:cell; move:cell; cancel:row; "),
        ([20., 240.], "take:egg; up:nest; "),
    ] {
        swipes(&hand, from).await;
        swiped(&hand, log).await;
        cleared(&hand).await;
    }
    hand.click("1", "More").await;
    let knob = placed(&hand, "Knob").await;
    let [x, y] = native::aim::bounds(&knob)
        .map(|b| [b.x() + 5., b.y() + 5.])
        .unwrap();
    at(&hand, 0., [x, y], press).await;
    logs(&hand, "move:knob; down:knob; ").await;
    at(&hand, 0., [x + 20., y], &[]).await;
    // GTK joins the moves of one frame.
    logs(&hand, "move:knob; down:knob; move:knob; ").await;
    at(&hand, 0., [x + 25., y], &[]).await;
    at(&hand, 0., [x + 25., y], lift).await;
    logs(
        &hand,
        "move:knob; down:knob; move:knob; move:slider; up:slider; ",
    )
    .await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_pointer_names_what_holds_it_in_a_real_window() {
    let name = "contacts::tests::seeded_a_pointer_names_what_holds_it_in_a_real_window";
    in_window(name, contract::compile(HOLDS).unwrap(), use_holds());
}

const LIFTED: &str = r#"component App:
  state log = ""
  action down(id: string, e: PointerEvent):
    log = `${log}${id}:down ${round(e.offsetX)},${round(e.offsetY)} ${e.target}; `
  action move(id: string, e: PointerEvent):
    if e.buttons == 1:
      log = `${log}${id}:move ${round(e.offsetX)}; `
  action up(id: string):
    log = `${log}${id}:up; `
  action lost(id: string):
    log = `${log}${id}:cancel; `
  action ask(id: string):
    preventDefault()
    log = `${log}${id}:menu; `
  action over(on: bool):
    log = `${log}${on ? "in" : "out"}; `
  action further(e: PointerEvent):
    showModal("card")
  view:
    column width=400 height=400:
      box id="outer" width=200 height=60 margin-top=20 pointerdown=down("outer") pointermove=move("outer") pointerup=up("outer") pointercancel=lost("outer") contextmenu=ask("outer"):
        text "Outer"
        box id="badge" position="fixed" left=250 top=200 width=60 height=30:
          text "Badge"
        box position="fixed" left=250 top=240 width=60 height=30 pointerdown=down("own"):
          text "Own"
      button "Open" commandfor="card" command="show-modal" width=100 height=30
      button "Second" commandfor="next" command="show-modal" width=100 height=30
      text `Log ${log}.`
      dialog id="card" aria-label="Card" pointerdown=down("card") pointerup=up("card") contextmenu=ask("card") hover=over:
        text "Inside" id="words" width=200 height=40
        button "Close" commandfor="card" command="close"
      dialog id="next" aria-label="Next" pointerdown=further pointercancel=lost("next"):
        text "Beside" width=200 height=40
        button "Back" commandfor="next" command="close"
"#;

const BADGE: f32 = 200.;
const OWN: f32 = 240.;

async fn use_lifted() {
    let hand = Hand::opened("Badge").await;
    // The fixed box is written in the outer one, and drawn away from it.
    at(&hand, BADGE, [255., 5.], &["mousedown", "1"]).await;
    let mut log = "outer:down 255,185 badge; ".to_owned();
    logs(&hand, &log).await;
    at(&hand, BADGE, [275., 5.], &[]).await;
    log += "outer:move 275; ";
    logs(&hand, &log).await;
    hand.run(&["mouseup", "1"]).await;
    log += "outer:up; ";
    logs(&hand, &log).await;
    at(&hand, BADGE, [255., 5.], &["click", "3"]).await;
    log += "outer:menu; ";
    logs(&hand, &log).await;
    // A fixed box that hears the press keeps it.
    at(&hand, OWN, [255., 5.], &["click", "1"]).await;
    log += "own:down 5,5 outer; ";
    logs(&hand, &log).await;
    // A dialog hears what is pressed in it, each time that it opens.
    for _ in 0..2 {
        hand.click("1", "Open").await;
        hand.shows("Inside").await;
        hand.click("1", "Inside").await;
        log += "in; card:down 100,20 words; card:up; ";
        logs(&hand, &log).await;
        hand.click("3", "Inside").await;
        log += "card:menu; ";
        logs(&hand, &log).await;
        hand.key("Escape").await;
        log += "out; ";
        logs(&hand, &log).await;
    }
    // One dialog that replaces another ends the press.
    hand.click("1", "Second").await;
    hand.shows("Beside").await;
    let words = labelled(hand.0.upcast_ref(), "Beside").unwrap();
    hand.over(&words, 0.5, &["mousedown", "1"]).await;
    hand.shows("Inside").await;
    log += "next:cancel; in; ";
    logs(&hand, &log).await;
    hand.run(&["mouseup", "1"]).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_dialog_and_a_fixed_child_tell_of_a_press_in_a_real_window() {
    let name =
        "contacts::tests::seeded_a_dialog_and_a_fixed_child_tell_of_a_press_in_a_real_window";
    in_window(name, contract::compile(LIFTED).unwrap(), use_lifted());
}

const CROSSED: &str = r#"component App:
  state log = ""
  action over(id: string, inside: bool, e: PointerEvent):
    log = `${log}${id}:${inside ? "in" : "out"} ${e.target} ${round(e.offsetX)},${round(e.offsetY)} ${round(e.clientX)},${round(e.clientY)} ${e.button} ${e.buttons} ${e.pressure} ${e.shiftKey} ${e.movementX},${e.movementY}; `
  action pointer(inside: bool, e: PointerEvent):
    log = `${log}${inside ? "in" : "out"} pointer ${e.width}; `
  action measure(inside: bool, e: HoverEvent):
    log = `${log}${inside ? "in" : "out"} box ${e.width}; `
  action flag(inside: bool):
    log = `${log}${inside ? "in" : "out"}; `
  action down(e: PointerEvent):
    log = `${log}down ${round(e.offsetX)},${round(e.offsetY)}; `
  action word(inside: bool, e: PointerEvent):
    log = `${log}${inside ? "in" : "out"} ${e.target} ${round(e.clientX)}; `
  view:
    column width=400 height=400:
      box id="pad" width=200 height=60 box-sizing="border-box" border-width=4 border-style="solid" border-color="black" hover=over("pad") pointerdown=down:
        box width=100 height=20 hover=over("child"):
          text "Pad"
      Pad(hear=pointer)
      Pad(hear=measure)
      Pad(hear=flag)
      text height=30:
        text "Read "
        text "carefully" id="word" hover=word
      text `Log ${log}.`

component Pad(hear: action):
  state size = 120
  view:
    box width=size height=30 hover=hear
"#;

async fn use_crossed() {
    let hand = Hand::opened("Pad").await;
    let mut log = String::new();
    at(&hand, 0., [300., 50.], &["keydown", "shift"]).await;
    // The box without an ID names the one around it. The offsets start inside the border.
    at(&hand, 0., [50., 15.], &[]).await;
    log += "pad:in pad 46,11 50,15 -1 0 0 true 0,0; child:in pad 46,11 50,15 -1 0 0 true 0,0; ";
    logs(&hand, &log).await;
    hand.run(&["keyup", "shift"]).await;
    at(&hand, 0., [150., 50.], &[]).await;
    log += "child:out pad 146,46 150,50 -1 0 0 false 0,0; ";
    logs(&hand, &log).await;
    at(&hand, 0., [150., 50.], &["mousedown", "1"]).await;
    log += "down 146,46; ";
    logs(&hand, &log).await;
    // GTK tells of a crossing only once the button is up.
    at(&hand, 0., [300., 50.], &["mouseup", "1"]).await;
    log += "pad:out pad 296,46 300,50 -1 0 0 false 0,0; ";
    logs(&hand, &log).await;
    // Each action of one component gets the record that it takes.
    for (top, inside, outside) in [
        (60., "in pointer 1; ", "out pointer 1; "),
        (90., "in box 120; ", "out box 0; "),
        (120., "in; ", "out; "),
    ] {
        at(&hand, top, [50., 15.], &[]).await;
        log += inside;
        logs(&hand, &log).await;
        at(&hand, top, [300., 15.], &[]).await;
        log += outside;
        logs(&hand, &log).await;
    }
    // A part of a paragraph.
    at(&hand, 150., [60., 15.], &[]).await;
    log += "in word 60; ";
    logs(&hand, &log).await;
    at(&hand, 150., [300., 15.], &[]).await;
    log += "out word 300; ";
    logs(&hand, &log).await;
    // A mouse outside the window has no place there, so it has its last one in the box.
    at(&hand, 0., [10., 50.], &[]).await;
    log += "pad:in pad 6,46 10,50 -1 0 0 false 0,0; ";
    logs(&hand, &log).await;
    hand.run(&["mousemove", "999", "799"]).await;
    log += "pad:out pad 6,46 10,50 -1 0 0 false 0,0; ";
    logs(&hand, &log).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_hover_action_reads_the_pointer_in_a_real_window() {
    let name = "contacts::tests::seeded_a_hover_action_reads_the_pointer_in_a_real_window";
    in_window(name, contract::compile(CROSSED).unwrap(), use_crossed());
}

const DATE: f32 = 240.;

const CONTROLS: &str = r#"component App:
  state log = ""
  action say(what: string):
    log = `${log}${what}; `
  view:
    column width=400 height=440:
      box width=200 height=60 pointerdown=say("down") contextmenu=say("menu"):
        text "Outer"
        input type="checkbox" aria-label="Check" position="fixed" left=250 top=200 width=40 height=30
        input type="range" value=50 aria-label="Level" position="fixed" left=250 top=240 width=100 height=30
        select aria-label="Size" position="fixed" left=250 top=280 width=100 height=30:
          option "Small" value="s"
          option "Large" value="l"
        input value="Field" aria-label="Field" position="fixed" left=250 top=320 width=100 height=30
        textarea value="Area" aria-label="Area" position="fixed" left=250 top=360 width=100 height=60
        input type="checkbox" role="switch" aria-label="Loud" position="fixed" left=20 top=200 width=60 height=30
        input type="date" value="2028-02-01" aria-label="Date" position="fixed" left=20 top=240 width=150 height=40
        box position="fixed" left=20 top=300 width=100 height=30 pointer-events="none":
          text "Ignored"
      text `Log ${log}.`
"#;

fn first<T: IsA<Widget>>(widget: &Widget) -> Option<Widget> {
    if widget.is::<T>() && widget.is_mapped() {
        return Some(widget.clone());
    }
    std::iter::successors(widget.first_child(), WidgetExt::next_sibling)
        .find_map(|child| first::<T>(&child))
}

async fn use_fixed_controls() {
    let hand = Hand::opened("Outer").await;
    let root: &Widget = hand.0.upcast_ref();
    let field = labelled(root, "Field");
    let area = first::<gtk4::TextView>(root);
    let presses = [
        (first::<gtk4::CheckButton>(root), "1"),
        (first::<gtk4::Switch>(root), "1"),
        (first::<gtk4::Scale>(root), "1"),
        (first::<gtk4::DropDown>(root), "1"),
        (field.clone(), "1"),
        (area.clone(), "1"),
        // A field keeps its edit menu too.
        (field, "3"),
        (area, "3"),
    ];
    for (control, button) in presses {
        hand.click_in(button, &control.unwrap(), 0.5).await;
        hand.key("Escape").await;
    }
    // The frame around the text of a `textarea` is a part of the field.
    let frame = first::<gtk4::TextView>(root).and_then(|w| w.parent());
    hand.click_in("1", &frame.unwrap(), 0.).await;
    // A date opens its calendar only for a release over it.
    at(&hand, DATE, [60., 20.], &["mousedown", "1"]).await;
    at(&hand, 0., [300., 20.], &["mouseup", "1"]).await;
    // Nor does the box hear a press that its fixed child ignores.
    hand.click("1", "Ignored").await;
    hand.click("3", "Ignored").await;
    // Each press of the primary button on a control, and this one.
    hand.click("1", "Outer").await;
    logs(&hand, &"down; ".repeat(9)).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_box_hears_a_press_on_its_fixed_controls_in_a_real_window() {
    let name = "contacts::tests::seeded_a_box_hears_a_press_on_its_fixed_controls_in_a_real_window";
    in_window(
        name,
        contract::compile(CONTROLS).unwrap(),
        use_fixed_controls(),
    );
}
