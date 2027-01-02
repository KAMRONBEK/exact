//! What a GTK window draws for a press and for the keyboard's focus.
use super::hover::Page;
use super::*;
use gtk4::StateFlags;
use keydown::Answer;

const PAGE: &str = r##"component App:
  state more = false
  action turn:
    more = true
  view:
    column width=400 height=300 background-color="#ffffff":
      button testId="first" aria-label="First" press=turn appearance="none" padding=0 width=100 height=40 background-color="#0000ff":
        :hover:
          background-color="#ffff00"
        :focus-visible:
          background-color="#00ffff"
          #icon:
            background-color="#00ff00"
        :active:
          background-color="#ff0000"
          #icon:
            background-color="#ff00ff"
        view#icon testId="icon" width=20 height=20 background-color="#000000"
      button testId="second" press=turn appearance="none" padding=0 width=100 height=40 background-color="#0000ff":
        :focus-visible:
          background-color="#00ffff"
        text "Second"
      if more:
        button testId="late" press=turn appearance="none" padding=0 width=100 height=40 background-color="#0000ff":
          :active:
            background-color="#ff0000"
          text "Late"
      else:
        button testId="early" press=turn appearance="none" padding=0 width=100 height=40 background-color="#0000ff":
          :active:
            background-color="#ff0000"
          text "Early"
      column tabindex=0 width=100 height=40:
        :focus-visible:
          color="#ff0000"
        input testId="field" aria-label="Field" width=100 height=40 border="none" background-color="#0000ff":
          :focus-visible:
            background-color="#00ffff"
      view testId="bare" width=100 height=40 background-color="#eeeeee":
        :hover:
          background-color="#dddddd"
"##;

const BLACK: u32 = 0xff000000;
const BLUE: u32 = 0xff0000ff;
const RED: u32 = 0xffff0000;
const YELLOW: u32 = 0xffffff00;
const CYAN: u32 = 0xff00ffff;
const GREEN: u32 = 0xff00ff00;
const MAGENTA: u32 = 0xffff00ff;

/// The fill of the first button and of its icon, and the fill of the second button.
fn shown(page: &Page) -> [u32; 3] {
    page.settle();
    let at = |id, x, y| page.pixel(id, x, y);
    [
        at("first", 80., 5.),
        at("icon", 10., 10.),
        at("second", 5., 5.),
    ]
}

#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_press_shows_on_the_button_and_on_the_child_it_names() {
    let page = Page::pressing(PAGE, &["first", "icon", "second", "bare"], None);
    page.focus();
    let rest = [BLUE, BLACK, BLUE];
    page.point("bare", &[]);
    assert_eq!(shown(&page), rest);
    let hovered = [YELLOW, BLACK, BLUE];
    page.point("first", &[]);
    assert_eq!(shown(&page), hovered);
    page.point("first", &["mousedown", "1"]);
    assert_eq!(shown(&page), [RED, MAGENTA, BLUE]);
    page.point("first", &["mouseup", "1"]);
    assert_eq!(shown(&page), hovered);
    // A release outside the button cancels the press.
    page.point("first", &["mousedown", "1"]);
    page.point("bare", &["mouseup", "1"]);
    assert_eq!(shown(&page), rest);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn a_new_button_starts_unpressed() {
    let mut page = Page::pressing(PAGE, &["early"], Some("early"));
    let press = |page: &Page, id| {
        page.widget(id).set_state_flags(StateFlags::ACTIVE, false);
        page.settle();
        assert_eq!(page.pixel(id, 5., 5.), RED);
    };
    press(&page, "early");
    page.turn_to("late", "Late");
    assert_eq!(page.pixel("late", 5., 5.), BLUE);
    press(&page, "late");
}

#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn the_focus_shows_after_a_key_and_not_after_a_click() {
    let page = Page::pressing(PAGE, &["first", "icon", "second", "field", "bare"], None);
    page.focus();
    let rest = [BLUE, BLACK, BLUE];
    page.point("first", &["click", "1"]);
    page.point("bare", &[]);
    assert!(page.widget("first").has_focus(), "a click gives the focus");
    assert_eq!(shown(&page), rest);

    page.key("Tab");
    assert!(page.widget("second").has_focus());
    assert_eq!(shown(&page), [BLUE, BLACK, CYAN]);
    page.key("shift+Tab");
    assert_eq!(shown(&page), [CYAN, GREEN, BLUE]);
    // A pointer that comes and goes leaves the focus as it was.
    page.point("first", &[]);
    page.point("bare", &[]);
    assert_eq!(shown(&page), [CYAN, GREEN, BLUE]);

    // Clicking the same button leaves GTK's focus in place.
    page.point("first", &["click", "1"]);
    page.point("bare", &[]);
    assert!(page.widget("first").has_focus());
    assert_eq!(shown(&page), rest);

    page.point("second", &["click", "1"]);
    page.point("bare", &[]);
    assert!(page.widget("second").has_focus());
    assert_eq!(shown(&page), rest);

    // A click focuses the field's editor. The surrounding column keeps its resting ink.
    let ink = page.ink("field");
    assert_ne!(ink, [1., 0., 0.]);
    assert_eq!(page.pixel("field", 50., 5.), BLUE);
    page.point("field", &["click", "1"]);
    page.point("bare", &[]);
    assert_eq!(page.pixel("field", 50., 5.), CYAN);
    assert_eq!(page.ink("field"), ink);
}

#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_press_and_keyboard_focus_replace_the_resting_paint() {
    let source = r##"component App:
  state n = 0
  action go:
    n = n + 1
  view:
    column width=400 height=300 padding=60:
      button "Dim" testId="dim" press=go appearance="none" width=100 height=40 opacity=0.5 -exact-press-opacity=0.5 background-color="#0000ff"
      button testId="draw" press=go appearance="none" width=100 height=40 box-sizing="border-box" padding=0 border="4px solid #0000ff" background-color="#0000ff" scale="2 1":
        :focus-visible:
          color="#ff0000"
          border-color="#00ff00"
          opacity=0.5
          scale=1.5
        :active:
          opacity=0.75
          scale="1 0.5"
        text "Draw"
"##;
    let page = Page::pressing(source, &["dim", "draw"], None);
    page.focus();
    let draw = page.widget("draw");
    let size = || {
        let rect = draw.compute_bounds(&draw.parent().unwrap()).unwrap();
        [rect.width().round() as i32, rect.height().round() as i32]
    };
    let alpha = |id| page.pixel(id, 10., 10.) >> 24;
    assert_eq!(size(), [200, 40]);
    page.point("dim", &["mousedown", "1"]);
    assert!(alpha("dim").abs_diff(64) < 2);
    page.point("dim", &["mouseup", "1"]);
    assert!(alpha("dim").abs_diff(128) < 2);
    page.key("Tab");
    assert!(draw.has_focus());
    assert_eq!(page.ink("draw"), [1., 0., 0.]);
    assert_eq!(size(), [150, 60]);
    assert!(alpha("draw").abs_diff(128) < 2);
    let [a, r, g, b] = page.pixel("draw", 2., 20.).to_be_bytes();
    assert!(a.abs_diff(128) < 2);
    assert_eq!([r, g, b], [0, a, 0], "green at half opacity");
    draw.set_state_flags(StateFlags::ACTIVE, false);
    page.settle();
    assert!(alpha("draw").abs_diff(191) < 2);
    assert_eq!(size(), [100, 20]);
    draw.unset_state_flags(StateFlags::ACTIVE);
    page.settle();
    assert_eq!(size(), [150, 60]);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn a_press_draws_a_system_colour_as_a_pointer_does() {
    let source = r##"component App:
  state n = 0
  action go:
    n = n + 1
  view:
    column width=400 height=300 accent-color="#7a1fa2":
      button testId="accent" press=go appearance="none" padding=0 width=100 height=40 background-color="#0000ff":
        :hover:
          background-color="AccentColor"
        :active:
          background-color="AccentColor"
          #icon:
            background-color="AccentColor"
        view#icon testId="icon" width=20 height=20 background-color="#000000"
        text "Accent"
      button testId="gray" press=go appearance="none" padding=0 width=100 height=40 background-color="#0000ff":
        :hover:
          background-color="GrayText"
        :active:
          background-color="GrayText"
        text "Gray"
"##;
    let page = Page::pressing(source, &["accent", "icon", "gray"], None);
    let fills = |id| {
        page.enter(Some(id));
        let hovered = page.pixel(id, 90., 5.);
        page.enter(None);
        page.widget(id).set_state_flags(StateFlags::ACTIVE, false);
        page.settle();
        [hovered, page.pixel(id, 90., 5.)]
    };
    assert_eq!(fills("accent"), [0xff7a1fa2; 2]);
    assert_eq!(page.pixel("icon", 5., 5.), 0xff7a1fa2);
    let [hovered, pressed] = fills("gray");
    assert_eq!(hovered, pressed);
}

#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_key_can_focus_the_first_control_with_a_focus_style() {
    let source = r##"component App:
  state more = false
  action show:
    more = true
  view:
    column width=400 height=300:
      button "Start" testId="start" press=show
      button "Open" testId="open" press=show
      if more:
        button testId="late" press=show appearance="none" width=100 height=40 background-color="#0000ff":
          :focus-visible:
            background-color="#00ffff"
          text "Late"
"##;
    let mut page = Page::pressing(source, &["start", "open"], Some("open"));
    page.focus();
    page.point("start", &["click", "1"]);
    page.key("Tab");
    assert!(page.widget("open").has_focus());
    page.turn_to("late", "Late");
    assert!(page.widget("late").grab_focus());
    page.settle();
    assert_eq!(page.pixel("late", 5., 5.), CYAN);
}

fn stroke(name: &str) -> keydown::Stroke {
    keydown::Stroke {
        code: if name == "j" { 44 } else { 117 },
        name: name.into(),
        held: Default::default(),
        locks: 0,
        repeat: false,
    }
}

#[test]
fn losing_focus_releases_every_key_without_another_paint() {
    let source = r#"component App:
  state log = ""
  action press(k: string):
    if k == "PageDown":
      log = "down"
  action release(k: string):
    if k == "j":
      log = "up"
    if k == "PageDown" && log == "up":
      close()
  view:
    column keydown=press keyup=release:
      text log
"#;
    let press = |name| Action::Key(1, None, stroke(name), futures_channel::oneshot::channel().0);
    // Either the last press or the first release leaves a frame waiting for paint.
    let closed = ["keydown=press", ""].map(|listener| {
        let host = motion::boot(&source.replace("keydown=press", listener));
        let frames = replies(
            host,
            [
                Action::Presented(1),
                press("j"),
                press("PageDown"),
                Action::KeysLeft(0),
                Action::End,
            ],
        );
        frames.iter().any(|f| f.closes)
    });
    assert_eq!(closed, [true, true]);
}

#[test]
fn a_key_queued_while_a_field_becomes_secure_stays_private() {
    let source = r#"component App:
  state secret = false
  action hide:
    secret = true
  action block(k: string):
    preventDefault()
  action hear(k: string):
    close()
  view:
    column keycapture=block keydown=block keyup=hear:
      input type=(secret ? "password" : "text") testId="draft" aria-label="Draft"
      button "Hide" press=hide testId="hide"
"#;
    for release in [Action::KeyUp(stroke("j")), Action::KeysLeft(0)] {
        let host = motion::boot(source);
        let field = target(&host, "draft");
        let hide = target(&host, "hide");
        let (reply, mut answer) = futures_channel::oneshot::channel();
        let press = Action::Key(1, Some((field.node, field.generation)), stroke("j"), reply);
        let frames = replies(
            host,
            [
                Action::Presented(1),
                Action::Press(hide),
                press,
                Action::Presented(2),
                release,
                Action::End,
            ],
        );
        let secure = |frame: &Frame| {
            frame
                .controls
                .iter()
                .find(|c| c.target == field)
                .unwrap()
                .meta
                .secure
        };
        assert!(!secure(&frames[0]) && secure(&frames[1]));
        assert_eq!(
            answer.try_recv(),
            Ok(Some(Answer::Goes)),
            "GTK keeps the edit"
        );
        assert!(!frames.iter().any(|f| f.closes), "keyup heard the password");
    }
}

#[test]
fn a_key_belongs_to_the_mounted_visit_and_generation() {
    let source = include_str!("keys.contract");
    let host = motion::boot(&source.replace("keydown=key", "keydown=key keyup=key"));
    let field = target(&host, "draft");
    let press = |target: Target, stroke| {
        let (reply, answer) = futures_channel::oneshot::channel();
        (
            Action::Key(
                target.visit,
                Some((target.node, target.generation)),
                stroke,
                reply,
            ),
            answer,
        )
    };
    let (old, mut visit) = press(Target { visit: 0, ..field }, stroke("j"));
    let (gone, mut generation) = press(
        Target {
            generation: field.generation + 1,
            ..field
        },
        keydown::Stroke {
            repeat: true,
            ..stroke("j")
        },
    );
    let (letter, mut cancel) = press(field, stroke("j"));
    let (page, mut allow) = press(field, stroke("PageDown"));
    let frames = replies(
        host,
        [
            old,
            letter,
            Action::Presented(1),
            // A repeat for a retired target must not release j before PageDown.
            gone,
            page,
            Action::Presented(2),
            Action::KeyUp(stroke("j")),
            Action::Presented(3),
            Action::End,
        ],
    );
    assert!(visit.try_recv().is_err());
    assert!(generation.try_recv().is_err());
    assert_eq!(cancel.try_recv(), Ok(Some(Answer::Prevented)));
    assert_eq!(allow.try_recv(), Ok(Some(Answer::Goes)));
    assert!(frames
        .last()
        .unwrap()
        .controls
        .iter()
        .any(|c| c.title == "Keys jPj"));

    let hidden =
        motion::boot(&source.replace("column tabindex", r#"column display="none" tabindex"#));
    let field = target(&hidden, "draft");
    assert!(!hidden.displayed(field.node));
    assert!(!hidden.snapshot().display_none(field.node));
    let (letter, mut answer) = press(field, stroke("j"));
    replies(hidden, [Action::Presented(1), letter, Action::End]);
    assert!(answer.try_recv().is_err(), "an ancestor hides this field");
}

#[cfg(feature = "context-menus")]
async fn key_answer(
    rx: &mpsc::Receiver<Action>,
    visit: u64,
    name: &str,
) -> futures_channel::oneshot::Sender<Answer> {
    for _ in 0..250 {
        for action in rx.try_iter() {
            if let Action::Key(at, _, key, answer) = action {
                assert_eq!((at, key.name.as_str()), (visit, name));
                return answer;
            }
        }
        glib::timeout_future(Duration::from_millis(20)).await;
    }
    panic!("the listener missed {name}");
}

#[cfg(feature = "context-menus")]
#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_replacement_retires_delayed_defaults_and_the_key_listener() {
    use layers::tests::Hand;
    let (tx, rx) = mpsc::channel();
    let mut state = semantics::button_window(tx);
    state.name = "Keyboard".into();
    state.window.set_default_size(400, 300);
    let source = include_str!("keys.contract");
    let plain = source
        .replace(" keydown=key", "")
        .replace(" keydown=field", "");
    let events = Rc::new(RefCell::new(Vec::new()));
    let observed = events.clone();
    let capture = gtk4::EventControllerLegacy::new();
    capture.set_propagation_phase(gtk4::PropagationPhase::Capture);
    capture.connect_event(move |_, event| {
        if let Some(key) = event.downcast_ref::<gdk::KeyEvent>() {
            observed
                .borrow_mut()
                .push((key.keyval(), event.event_type()));
        }
        glib::Propagation::Proceed
    });
    state.window.add_controller(capture);
    let mut listener = None;
    let escape = Rc::default();
    let mut mount = |page: &str, visit| {
        let mut frame = replies(motion::boot(page), [Action::End]).remove(0);
        frame.visits = [visit; 2];
        for c in &mut frame.controls {
            c.target.visit = visit;
            if let Some(parent) = &mut c.parent {
                parent.visit = visit;
            }
        }
        frame.receipt.id = visit;
        let keys = keydown::Mount::read(&frame);
        state.present(frame).unwrap();
        keys.apply(&state, &mut listener, &escape);
        state.window.present();
    };
    glib::MainContext::default().block_on(async {
        mount(&plain, 1);
        let hand = Hand::opened("Before").await;
        hand.click("1", "seed").await;
        hand.focused("seed").await;
        hand.key("x").await;
        assert!(rx.try_iter().all(|a| !matches!(a, Action::Key(..))));
        mount(source, 2);
        hand.click("1", "Before").await;
        hand.focused("Before").await;
        events.borrow_mut().clear();
        hand.key("Tab").await;
        key_answer(&rx, 2, "Tab").await.send(Answer::Goes).unwrap();
        hand.focused("Mailbox").await;
        hand.key("j").await;
        key_answer(&rx, 2, "j")
            .await
            .send(Answer::Prevented)
            .unwrap();
        hand.key("y").await;
        let reply = key_answer(&rx, 2, "y").await;
        use gdk::{EventType::*, Key};
        assert_eq!(
            *events.borrow(),
            [(Key::Tab, KeyPress), (Key::Tab, KeyRelease)]
        );
        mount(&plain, 3);
        hand.click("1", "seed").await;
        hand.focused("seed").await;
        let _ = reply.send(Answer::Goes);
        hand.key("End").await;
        hand.key("a").await;
        assert!(
            rx.try_iter().all(|a| !matches!(a, Action::Key(..))),
            "the removed listener captured a key"
        );
        hand.shows("seeda").await;

        mount(source, 4);
        hand.click("1", "Before").await;
        hand.focused("Before").await;
        hand.run(&["keydown", "y"]).await;
        let _pending = key_answer(&rx, 4, "y").await;
        // The worker may be waiting for a paint that hiding the window cancels.
        hand.0.set_visible(false);
        assert!(!hand.0.is_mapped());
        assert!(rx.try_iter().any(|a| matches!(a, Action::KeysLeft(_))));
        layers::tests::xdotool(&["keyup", "y"]).await;
        hand.0.destroy();
    });
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn secure_editors_keep_their_keys() {
    for tag in ["input", "textarea"] {
        let source = format!("component App:\n  view:\n    {tag} type=\"password\" aria-label=\"Secret\" width=160 height=40\n");
        let frames = replies(motion::boot(&source), [Action::End]);
        let field = frames[0]
            .controls
            .iter()
            .find(|c| c.kind == Kind::Field)
            .unwrap();
        let widget = semantics::mount(field).widget;
        let editor = native::editor(&widget)
            .map(|view| view.upcast::<Widget>())
            .or_else(|| widget.first_child())
            .unwrap();
        assert!(keydown::secure(&editor), "{tag} {editor:?}");
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn closing_retires_the_key_watch_before_the_window_is_destroyed() {
    let mut state = semantics::button_window(mpsc::channel().0);
    let mut watch = None;
    let page = motion::boot(include_str!("keys.contract"));
    let frame = replies(page, [Action::End]).remove(0);
    let keys = keydown::Mount::read(&frame);
    state.present(frame).unwrap();
    let controllers = state.window.observe_controllers();
    let before = controllers.n_items();
    keys.apply(&state, &mut watch, &Rc::default());
    assert_eq!(controllers.n_items(), before + 1);
    drop(watch);
    assert_eq!(controllers.n_items(), before);
    state.window.destroy();
}

#[cfg(all(feature = "context-menus", feature = "reader"))]
#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn tab_reaches_the_app_before_an_early_or_late_reader() {
    use layers::tests::Hand;
    glib::MainContext::default().block_on(async {
        for early in [true, false] {
            let (tx, rx) = mpsc::channel();
            let mut state = semantics::button_window(tx.clone());
            state.name = "Reader".into();
            state.window.set_default_size(400, 300);
            let host = motion::boot(
                r#"component App:
  state last = ""
  action hear(k: string):
    last = k
  view:
    column:
      button "Before" keydown=hear width=120 height=32
      button "After" width=120 height=32
"#,
            );
            let frame = replies(host, [Action::End]).remove(0);
            let keys = keydown::Mount::read(&frame);
            state.present(frame).unwrap();
            state.window.present();
            let hand = Hand::opened("Before").await;
            // It listens to the keys of the window. The page does not know it, so Tab passes it.
            let reader = reader::Mount::new(tx, Rc::default()).widget();
            let button = layers::tests::labelled(hand.0.upcast_ref(), "Before")
                .unwrap()
                .parent()
                .unwrap();
            let fixed = button.parent().and_downcast::<Fixed>().unwrap();
            let add = || fixed.put(&reader, 0., 200.);
            if early {
                add();
            }
            let mut watch = None;
            keys.apply(&state, &mut watch, &Rc::default());
            if !early {
                add();
            }
            assert!(button.grab_focus());
            hand.focused("Before").await;
            hand.key("Tab").await;
            key_answer(&rx, 1, "Tab")
                .await
                .send(Answer::Prevented)
                .unwrap();
            hand.key("Tab").await;
            let next = key_answer(&rx, 1, "Tab").await;
            hand.focused("Before").await;
            next.send(Answer::Goes).unwrap();
            hand.focused("After").await;
            hand.0.destroy();
        }
    });
}
