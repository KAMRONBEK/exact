//! A word with a `press` of its own inside a text: a control for the pointer, the keys and a screen reader.
use super::{
    semantics::{self, button_window},
    *,
};

/// The widgets of the words in `widget`, in the order of the text.
fn words(widget: &Widget) -> Vec<Widget> {
    let mut found = Vec::new();
    let mut next = widget.first_child();
    while let Some(child) = next {
        next = child.next_sibling();
        if native::word(&child).is_some() {
            found.push(child);
        } else {
            found.extend(words(&child));
        }
    }
    found
}

fn says(widget: &Widget, name: &str) -> bool {
    semantics::label_matches(widget, &std::ffi::CString::new(name).unwrap())
}

const PAGE: &str = r#"component App:
  state log = "Log"
  state off = false
  state open = false
  action run(name: string):
    log = `${log} ${name}`
  action turn:
    off = !off
    open = !open
  view:
    column width=240:
      text testId="text" aria-disabled=off:
        text "Read the "
        text "rules" role="link" testId="rules" press=run("rules")
        text " or "
        text role="button" aria-label="Ask us" aria-expanded=open testId="ask" disabled=off press=run("ask"):
          text "ask "
          text "us" font-weight=700
      button testId="held" press=turn:
        text:
          text "In a "
          text "button" role="link" press=run("inner")
      text log testId="log"
"#;

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn a_screen_reader_finds_and_presses_a_word() {
    use gtk4::{AccessibleRole as Ar, AccessibleState as As};
    let plan = contract::compile(PAGE).unwrap();
    exact_linux_api::describe(tempfile::tempdir().unwrap().path(), &plan, false).unwrap();
    let host: Host<(), _> = Host::boot(plan, "/", (), (), (240, 400)).unwrap();
    let [text, rules, ask, held, log] =
        ["text", "rules", "ask", "held", "log"].map(|id| target(&host, id));
    let actions = [
        Action::Presented(1),
        Action::Press(rules),
        Action::Presented(2),
        Action::Press(held),
        Action::Presented(3),
        // A word that is off takes no press.
        Action::Press(ask),
        Action::End,
    ];
    let frames = replies(host, actions);
    assert_eq!(frames.len(), 3);
    let (tx, sent) = mpsc::channel();
    let mut state = button_window(tx);
    state.window.present();
    let mut first = None;
    for (step, frame) in frames.into_iter().enumerate() {
        let logged = frame.controls.iter().find(|c| c.target == log).unwrap();
        assert_eq!(logged.title, ["Log", "Log rules", "Log rules"][step]);
        state.present(frame).unwrap();
        let [link, button] = &words(&state.widgets[&text].widget)[..] else {
            panic!("the text has two words");
        };
        assert_eq!(link.accessible_role(), Ar::Link);
        assert_eq!(button.accessible_role(), Ar::Button);
        assert!(says(link, "rules") && says(button, "Ask us"));
        assert!(gtk4::test_accessible_has_state(button, As::Expanded));
        assert!(!gtk4::test_accessible_has_state(link, As::Expanded));
        assert_eq!(button.is_sensitive(), step < 2);
        // The link is unavailable, and it still takes the focus and the press below.
        assert!(semantics::says_off(link, step == 2));
        // A word keeps its widget, and with it the focus.
        let kept = first.get_or_insert_with(|| link.clone());
        assert!(kept == link && link.grab_focus() && link.is_focus());
        for (word, at, presses) in [(link, rules, true), (button, ask, step < 2)] {
            let _ = word.activate_action("click", None);
            let presses = presses.then_some(at);
            let heard = sent.try_iter().filter_map(|action| match action {
                Action::Press(at) => Some(at),
                _ => None,
            });
            assert!(heard.eq(presses));
        }
        // As with the text of any button, a press on it is the button's.
        assert!(words(&state.widgets[&held].widget).is_empty());
    }
    state.window.destroy();
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn a_word_hides_with_what_is_around_it_and_is_named_as_it_shows() {
    let plan = contract::compile(
        r#"component App:
  state hidden = true
  action run:
    hidden = !hidden
  view:
    column width=240:
      button "Turn" testId="turn" press=run
      column aria-hidden=hidden:
        text testId="box":
          text "In a box, "
          text "one" role="link" press=run
      text aria-hidden=hidden testId="whole":
        text "In a text, "
        text "two" role="link" press=run
      text testId="part":
        text aria-hidden=hidden:
          text "In a part, "
          text "three" role="link" press=run
      text testId="names":
        text role="link" press=run:
          text "ask "
          text "us" font-weight=700
        text " or "
        text role="link" press=run:
          text "re"
          text "ad" font-weight=700
"#,
    )
    .unwrap();
    let host: Host<(), _> = Host::boot(plan, "/", (), (), (240, 400)).unwrap();
    let [turn, r#box, whole, part, names] =
        ["turn", "box", "whole", "part", "names"].map(|id| target(&host, id));
    let actions = [
        Action::Presented(1),
        Action::Press(turn),
        Action::Presented(2),
        Action::End,
    ];
    let frames = replies(host, actions);
    assert_eq!(frames.len(), 2);
    let mut state = button_window(mpsc::channel().0);
    state.window.present();
    let mut found = Vec::new();
    for (frame, hidden) in frames.into_iter().zip([true, false]) {
        state.present(frame).unwrap();
        for (text, name) in [(r#box, "one"), (whole, "two"), (part, "three")] {
            let word = words(&state.widgets[&text].widget).remove(0);
            let unread = motion::hidden_from_assistive_technology(&word);
            if (word.is_focusable(), unread) != (!hidden, hidden) {
                found.push(format!("{name} with hidden={hidden}: {unread}"));
            }
        }
        let words = words(&state.widgets[&names].widget);
        for (word, name) in words.iter().zip(["ask us", "read"]) {
            if !says(word, name) {
                found.push(format!("no {name:?}"));
            }
        }
    }
    assert!(found.is_empty(), "{found:?}");
    state.window.destroy();
}

#[cfg(feature = "context-menus")]
mod hand {
    use super::*;
    use layers::tests::{in_window, labelled, Hand};

    /// The word that a screen reader calls `name`.
    async fn find(hand: &Hand, name: &str) -> Widget {
        let named = |w: &Window| words(w.upcast_ref()).into_iter().find(|w| says(w, name));
        hand.eventually(|window| named(window).is_some()).await;
        named(&hand.0).unwrap()
    }

    async fn focused(hand: &Hand, name: &str) {
        find(hand, name).await;
        let holds =
            |w: &Window| gtk4::prelude::GtkWindowExt::focus(w).is_some_and(|w| says(&w, name));
        hand.eventually(holds).await;
    }

    /// Click at a place in a widget.
    async fn click(hand: &Hand, widget: &Widget, (x, y): (i32, i32)) {
        hand.drawn().await;
        let at = graphene::Point::new(x as f32, y as f32);
        let at = widget.compute_point(&hand.0, &at).unwrap();
        let (dx, dy) = hand.0.surface_transform();
        let (x, y) = (at.x() as i32 + dx as i32, at.y() as i32 + dy as i32);
        // GTK gives a press that comes before a frame to the widget at the old place.
        for x in [x - 1, x] {
            let (x, y) = (x.to_string(), y.to_string());
            hand.run(&["mousemove", "--window", "%1", &x, &y]).await;
            hand.drawn().await;
        }
        hand.run(&["click", "1"]).await;
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_word_takes_the_pointer_tab_and_enter_also_over_a_line_break() {
        const APP: &str = r#"component App:
  state log = "Log"
  action run(name: string):
    log = `${log} ${name}`
  action aim:
    focus("rules")
  view:
    column width=200 gap=8:
      button "Aim" press=aim
      text:
        text "Before you enter, please read "
        text "the long house rules" id="rules" role="link" press=run("rules")
        text " and then "
        text "ask" role="button" press=run("ask")
      button "Last" press=run("last")
      text log
"#;
        let name = "worker::tests::pressed_words::hand::a_word_takes_the_pointer_tab_and_enter_also_over_a_line_break";
        in_window(name, contract::compile(APP).unwrap(), async {
            let hand = Hand::opened("Aim").await;
            let rules = find(&hand, "the long house rules").await;
            let places = native::word(&rules).unwrap();
            let [first, .., last] = &places[..] else {
                panic!("the word wraps: {places:?}");
            };
            let middle = |r: &Rect| (r.x + r.w / 2, r.y + r.h / 2);
            click(&hand, &rules, middle(first)).await;
            hand.shows("Log rules").await;
            focused(&hand, "the long house rules").await;
            click(&hand, &rules, middle(last)).await;
            hand.shows("Log rules rules").await;
            // The words before it share its first line, and are not in it.
            assert!(first.x > 8, "{places:?}");
            click(&hand, &rules, (first.x - 6, middle(first).1)).await;
            hand.key("Return").await;
            hand.shows("Log rules rules rules").await;
            // Space does not press a link.
            hand.key("space").await;
            hand.key("Tab").await;
            focused(&hand, "ask").await;
            hand.key("space").await;
            hand.shows("Log rules rules rules ask").await;
            hand.key("Tab").await;
            hand.focused("Last").await;
            hand.key("shift+Tab").await;
            focused(&hand, "ask").await;
            hand.key("shift+Tab").await;
            focused(&hand, "the long house rules").await;
            hand.key("shift+Tab").await;
            hand.focused("Aim").await;
            hand.key("Return").await;
            focused(&hand, "the long house rules").await;
            hand.0.close();
        });
    }

    /// As with a box that has a press, `aria-hidden` leaves a word to the pointer.
    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn tab_passes_over_a_word_that_screen_readers_skip() {
        const APP: &str = r#"component App:
  state log = "Log"
  state hidden = true
  action run(name: string):
    log = `${log} ${name}`
  action turn:
    hidden = !hidden
  view:
    column width=300 gap=8:
      button "Turn" press=turn
      text:
        text "Read or "
        text "skip" role="button" aria-hidden=hidden press=run("skip")
        text " or "
        text "ask" role="button" press=run("ask")
      text log
"#;
        let name =
            "worker::tests::pressed_words::hand::tab_passes_over_a_word_that_screen_readers_skip";
        in_window(name, contract::compile(APP).unwrap(), async {
            let hand = Hand::opened("Turn").await;
            let skip = find(&hand, "skip").await;
            hand.drawn().await;
            assert!(motion::hidden_from_assistive_technology(&skip));
            click(&hand, &skip, (skip.width() / 2, skip.height() / 2)).await;
            hand.shows("Log skip").await;
            hand.click("1", "Turn").await;
            hand.eventually(|_| skip.is_focusable()).await;
            hand.key("Tab").await;
            focused(&hand, "skip").await;
            hand.click("1", "Turn").await;
            hand.eventually(|_| !skip.is_focusable()).await;
            hand.key("Tab").await;
            focused(&hand, "ask").await;
            hand.key("shift+Tab").await;
            hand.focused("Turn").await;
            // GTK takes the state away when it shows a window again.
            hand.0.set_visible(false);
            hand.0.set_visible(true);
            hand.eventually(|_| skip.is_mapped()).await;
            hand.drawn().await;
            assert!(motion::hidden_from_assistive_technology(&skip));
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_focus_on_a_word_passes_no_neighbour_of_what_has_gone() {
        const APP: &str = r#"component App:
  state tools: string[4] = ["Bold", "Italic", "Code"]
  action remove(tool: string):
    tools = tools.filter(t => t != tool)
    focus("rules")
  view:
    column width=300:
      row role="toolbar" aria-label="Format":
        for tool in tools key=tool:
          button tool press=remove(tool)
      text:
        text "Read the "
        text "rules" id="rules" role="link" press=remove("")
"#;
        let name = "worker::tests::pressed_words::hand::a_focus_on_a_word_passes_no_neighbour_of_what_has_gone";
        in_window(name, contract::compile(APP).unwrap(), async {
            let hand = Hand::opened("Italic").await;
            let passed = Rc::new(Cell::new(false));
            for tool in ["Bold", "Code"] {
                let label = labelled(hand.0.upcast_ref(), tool).unwrap();
                let passed = passed.clone();
                let button = label.parent().unwrap();
                button.connect_has_focus_notify(move |_| passed.set(true));
            }
            hand.click("1", "Italic").await;
            focused(&hand, "rules").await;
            assert!(!passed.get(), "the focus went by way of a neighbour");
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_word_moves_only_with_its_text() {
        const APP: &str = r#"component App:
  state log = "Log"
  state right = false
  state lead = "iiii"
  action tick:
    log = `${log} tick`
  action turn:
    right = !right
  action widen:
    lead = "WWWW"
  view:
    column width=300 gap=8:
      button "Tick" press=tick
      button "Turn" press=turn
      button "Widen" press=widen
      text text-align=(right ? "right" : "left"):
        text lead
        text "rules" role="link" press=tick
      text log
"#;
        let name = "worker::tests::pressed_words::hand::a_word_moves_only_with_its_text";
        in_window(name, contract::compile(APP).unwrap(), async {
            let hand = Hand::opened("Tick").await;
            let rules = find(&hand, "rules").await;
            hand.drawn().await;
            let x = |w: &Widget| w.compute_bounds(&w.parent().unwrap()).unwrap().x();
            let left = x(&rules);
            hand.click("1", "Turn").await;
            hand.eventually(|_| x(&rules) > left + 50.).await;
            // A word without boxes gets them again when its text places it.
            native::place_word(&rules, Vec::new());
            hand.click("1", "Tick").await;
            hand.shows("Log tick").await;
            hand.drawn().await;
            assert_eq!(native::word(&rules), Some(Vec::new()), "placed again");
            hand.click("1", "Turn").await;
            hand.eventually(|_| native::word(&rules).is_some_and(|p| p.len() == 1))
                .await;
            assert_eq!(x(&rules), left);
            // The word is at the same bytes of the new text.
            hand.click("1", "Widen").await;
            hand.eventually(|_| x(&rules) > left + 5.).await;
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_dialog_gives_the_focus_to_a_word() {
        const APP: &str = r#"component App:
  state log = "Log"
  action run(name: string):
    log = `${log} ${name}`
  view:
    column width=300 gap=8:
      button "Ask" commandfor="ask" command="show-modal"
      text log
      dialog id="ask" aria-label="Terms" width=280 height=160:
        text:
          text "Read "
          text "nothing" role="link" disabled=true press=run("nothing")
          text " or "
          text "the terms" role="link" press=run("terms")
        button "Done" commandfor="ask" command="close"
"#;
        let name = "worker::tests::pressed_words::hand::a_dialog_gives_the_focus_to_a_word";
        in_window(name, contract::compile(APP).unwrap(), async {
            let hand = Hand::opened("Ask").await;
            hand.click("1", "Ask").await;
            focused(&hand, "the terms").await;
            hand.key("Return").await;
            hand.shows("Log terms").await;
            hand.0.close();
        });
    }

    /// The log that every host gives. The tests of the web and of Windows press the same page.
    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_control_in_a_pressed_box_acts_alone() {
        let name = "worker::tests::pressed_words::hand::a_control_in_a_pressed_box_acts_alone";
        let page =
            include_str!("../../../../engine/core-engine/tests/contract/nested_press.contract");
        in_window(name, contract::compile(page).unwrap(), async {
            let hand = Hand::opened("Log").await;
            hand.click("1", "Share").await;
            hand.shows("Log share").await;
            let terms = find(&hand, "terms").await;
            let place = native::word(&terms).unwrap()[0];
            click(
                &hand,
                &terms,
                (place.x + place.w / 2, place.y + place.h / 2),
            )
            .await;
            hand.shows("Log share terms").await;
            hand.click("1", "Song").await;
            hand.shows("Log share terms card").await;
            // The letters beside the word belong to the box.
            click(&hand, &terms.parent().unwrap(), (4, place.y + place.h / 2)).await;
            hand.shows("Log share terms card card").await;
            hand.0.close();
        });
    }
}
