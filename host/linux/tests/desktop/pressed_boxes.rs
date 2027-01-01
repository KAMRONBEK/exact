//! A box with a `press` and a widget role: what it is for the keys, the pointer and a screen reader.
use super::{
    semantics::{self, button_window},
    *,
};

/// The roles, with what each says of its state.
const ROLES: [(&str, &str); 11] = [
    ("button", "aria-expanded=on"),
    ("link", ""),
    ("checkbox", "aria-checked=on"),
    ("switch", "aria-checked=on"),
    ("radio", "aria-checked=on"),
    ("tab", "aria-selected=on"),
    ("option", "aria-selected=on"),
    ("treeitem", "aria-selected=on"),
    ("menuitem", ""),
    ("menuitemcheckbox", "aria-checked=on"),
    ("menuitemradio", "aria-checked=on"),
];

/// One box of each role, all of which count, and a box that holds a button and one that is off.
fn page() -> String {
    let mut page = String::from(
        r#"component App:
  state n = 0
  state on = false
  action press:
    n = n + 1
    on = !on
  action inner:
    n = n + 100
  view:
    column width=240:
"#,
    );
    for (i, (role, state)) in ROLES.into_iter().enumerate() {
        let element = ["row", "column"][i % 2];
        page += &format!("      {element} role=\"{role}\" testId=\"{role}\" {state} height=20 press=press:\n        text \"The {role}\"\n");
    }
    page + r#"      row role="option" testId="holder" aria-label="Holder" height=20 press=press:
        button "Inner" testId="inner" width=60 height=20 press=inner
      row role="button" testId="off" aria-label="Off" height=20 disabled=true press=press:
        text "Off"
      text `${n}` testId="count"
"#
}

fn open() -> Host<(), impl Http> {
    let plan = contract::compile(&page()).unwrap();
    exact_linux_api::describe(tempfile::tempdir().unwrap().path(), &plan, false).unwrap();
    Host::boot(plan, "/", (), (), (240, 400)).unwrap()
}

fn control(frame: &Frame, at: Target) -> &Control {
    let found = frame.controls.iter().find(|c| c.target == at);
    found.unwrap_or_else(|| panic!("no control for {at:?}"))
}

#[test]
fn each_role_reaches_the_page_with_its_name_and_runs_its_press() {
    let host = open();
    let targets = ROLES.map(|(role, _)| target(&host, role));
    let (off, count) = (target(&host, "off"), target(&host, "count"));
    let mut actions = vec![Action::Presented(1), Action::Press(off)];
    for (step, at) in (2..).zip(targets) {
        actions.extend([Action::Press(at), Action::Presented(step)]);
    }
    let frames = replies(host, actions.into_iter().chain([Action::End]));
    // The box that is off sent no frame.
    assert_eq!(frames.len(), ROLES.len() + 1);
    for (n, frame) in frames.iter().enumerate() {
        assert_eq!(control(frame, count).title, n.to_string());
        for ((role, _), at) in ROLES.into_iter().zip(targets) {
            let c = control(frame, at);
            assert_eq!((c.role.name(), c.enabled), (role, true));
            assert_eq!(c.name, format!("The {role}"));
        }
        assert!(!control(frame, off).enabled);
    }
}

fn says_state(widget: &Widget, state: gtk4::AccessibleState, on: bool) -> bool {
    use glib::translate::IntoGlib;
    // GTK's variadic check takes an int for each of these states and returns an owned mismatch.
    let mismatch: Option<glib::GString> = unsafe {
        glib::translate::from_glib_full(gtk4::ffi::gtk_test_accessible_check_state(
            widget.upcast_ref::<gtk4::Accessible>().as_ptr(),
            state.into_glib(),
            i32::from(on),
        ))
    };
    mismatch.is_none()
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn a_screen_reader_finds_and_presses_a_box_of_each_role() {
    use gtk4::{AccessibleRole as Ar, AccessibleState as As};
    let host = open();
    let targets = ROLES.map(|(role, _)| target(&host, role));
    let [holder, inner, off] = ["holder", "inner", "off"].map(|id| target(&host, id));
    let turn = [Action::Presented(1), Action::Press(targets[0])];
    let frames = replies(
        host,
        turn.into_iter().chain([Action::Presented(2), Action::End]),
    );
    let roles = [
        (Ar::Button, Some(As::Expanded)),
        (Ar::Link, None),
        (Ar::Checkbox, Some(As::Checked)),
        (Ar::Switch, Some(As::Checked)),
        (Ar::Radio, Some(As::Checked)),
        (Ar::Tab, Some(As::Selected)),
        (Ar::Option, Some(As::Selected)),
        (Ar::TreeItem, Some(As::Selected)),
        (Ar::MenuItem, None),
        (Ar::MenuItemCheckbox, Some(As::Checked)),
        (Ar::MenuItemRadio, Some(As::Checked)),
    ];
    let (tx, pressed) = mpsc::channel();
    let mut state = button_window(tx);
    state.window.present();
    let sent = || -> Vec<Target> {
        let presses = pressed.try_iter().filter_map(|action| match action {
            Action::Press(at) => Some(at),
            _ => None,
        });
        presses.collect()
    };
    assert_eq!(frames.len(), 2);
    for (on, frame) in [false, true].into_iter().zip(frames) {
        state.present(frame).unwrap();
        let widget = |at: Target| state.widgets[&at].widget.clone();
        for ((at, (name, _)), (role, says)) in targets.into_iter().zip(ROLES).zip(roles) {
            let w = widget(at);
            assert_eq!(w.accessible_role(), role, "{name}");
            assert!(semantics::label_matches(
                &w,
                &std::ffi::CString::new(format!("The {name}")).unwrap()
            ));
            if let Some(says) = says {
                assert!(gtk4::test_accessible_has_state(&w, says), "{name}");
                assert!(says_state(&w, says, on), "{name} is not {on}");
            }
            // AT-SPI runs the action of this name.
            w.activate_action("click", None).unwrap();
            assert_eq!(sent(), [at], "{name}");
            assert!(w.is_focusable() && w.grab_focus() && w.is_focus(), "{name}");
        }
        // The press of a control inside is its own.
        native::button(&widget(inner)).unwrap().emit_clicked();
        assert_eq!(sent(), [inner]);
        assert!(widget(holder).is_focusable());
        assert!(!widget(off).is_sensitive() && !widget(off).grab_focus());
        let _ = widget(off).activate_action("click", None);
        assert_eq!(sent(), []);
    }
    state.window.destroy();
}

/// The pointer and the keys of a person, on a window of its own.
#[cfg(feature = "context-menus")]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_box_takes_the_pointer_tab_enter_and_space() {
    use layers::tests::{in_window, Hand};
    const APP: &str = r#"component App:
  state n = 0
  action press:
    n = n + 1
  action inner:
    n = n + 100
  view:
    column width=240 gap=8:
      row role="option" height=30 gap=80 press=press:
        text "Song"
        button "Share" press=inner
        row role="group" aria-label="Stars" tabindex=0:
          text "Four"
      row role="link" height=30 press=press:
        text "Album"
      row role="tab" height=30 tabindex=-1 press=press:
        text "Skipped"
      column role="treeitem" height=60 press=press:
        text "Fruit"
        row role="treeitem" height=30 press=inner:
          text "Apple"
      text `${n} presses`
"#;
    let name = "worker::tests::pressed_boxes::a_box_takes_the_pointer_tab_enter_and_space";
    in_window(name, contract::compile(APP).unwrap(), async {
        let hand = Hand::opened("Song").await;
        hand.click("1", "Song").await;
        hand.shows("1 presses").await;
        hand.focused("Song").await;
        for (key, count) in [("Return", "2 presses"), ("space", "3 presses")] {
            hand.key(key).await;
            hand.shows(count).await;
        }
        // The button inside takes its own click and its own keys.
        hand.click("1", "Share").await;
        hand.shows("103 presses").await;
        hand.focused("Share").await;
        hand.key("space").await;
        hand.shows("203 presses").await;
        // Enter on a box inside that does nothing with it does not press this one.
        hand.key("Tab").await;
        hand.focused("Four").await;
        hand.key("Return").await;
        hand.key("Tab").await;
        hand.focused("Album").await;
        // Space does not press a link.
        hand.key("space").await;
        hand.key("Return").await;
        hand.shows("204 presses").await;
        hand.key("Tab").await;
        hand.focused("Fruit").await;
        hand.click("1", "Skipped").await;
        hand.shows("205 presses").await;
        hand.click("1", "Apple").await;
        hand.shows("305 presses").await;
        hand.click("1", "Fruit").await;
        hand.shows("306 presses").await;
        hand.0.close();
    });
}

#[cfg(feature = "context-menus")]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn the_arrow_keys_of_a_menu_stop_at_a_box() {
    use layers::tests::{in_window, Hand};
    const APP: &str = r#"component App:
  state n = 0
  action press:
    n = n + 1
  view:
    column width=240:
      button "Open" popovertarget="menu"
      text `${n} presses`
      column id="menu" popover="auto" role="menu" position="absolute" width=120:
        button "Copy" role="menuitem"
        row role="menuitem" height=30 press=press:
          text "Paste"
        button "Delete" role="menuitem"
"#;
    let name = "worker::tests::pressed_boxes::the_arrow_keys_of_a_menu_stop_at_a_box";
    in_window(name, contract::compile(APP).unwrap(), async {
        let hand = Hand::opened("Open").await;
        hand.click("1", "Open").await;
        hand.focused("Copy").await;
        for name in ["Paste", "Delete"] {
            hand.key("Down").await;
            hand.focused(name).await;
        }
        hand.key("Up").await;
        hand.focused("Paste").await;
        hand.key("Right").await;
        hand.shows("1 presses").await;
        hand.0.close();
    });
}

#[cfg(feature = "context-menus")]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_the_arrow_keys_of_each_group_stop_at_a_box() {
    use layers::tests::{in_window, Hand};
    const APP: &str = r#"component App:
  state log = "Picked"
  action pick(name: string):
    log = `${log} ${name}`
  view:
    column width=300:
      row role="radiogroup" aria-label="Size":
        row role="radio" aria-checked=true height=30 press=pick("A"):
          text "A"
        button "B" role="radio" aria-checked=false press=pick("B")
        row role="radio" aria-checked=false height=30 press=pick("C"):
          text "C"
      row role="toolbar" aria-label="Format":
        button "Bold" press=pick("Bold")
        row role="button" height=30 press=pick("Italic"):
          text "Italic"
      row role="tablist":
        row role="tab" aria-selected=true height=30 press=pick("One"):
          text "One"
        row role="tab" aria-selected=false height=30 press=pick("Two"):
          text "Two"
      text log
"#;
    let name = "worker::tests::pressed_boxes::seeded_the_arrow_keys_of_each_group_stop_at_a_box";
    in_window(name, contract::compile(APP).unwrap(), async {
        let hand = Hand::opened("A").await;
        hand.click("1", "A").await;
        hand.shows("Picked A").await;
        hand.focused("A").await;
        // An arrow picks the next radio button and the next tab.
        for (key, focus, log) in [
            ("Right", "B", "Picked A B"),
            ("Right", "C", "Picked A B C"),
            ("Right", "A", "Picked A B C A"),
            ("Tab", "Bold", "Picked A B C A"),
            ("Right", "Italic", "Picked A B C A"),
            ("Right", "Bold", "Picked A B C A"),
            ("Tab", "One", "Picked A B C A"),
            ("Right", "Two", "Picked A B C A Two"),
        ] {
            hand.key(key).await;
            hand.focused(focus).await;
            hand.shows(log).await;
        }
        hand.0.close();
    });
}

#[cfg(feature = "context-menus")]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_key_released_elsewhere_presses_the_box_again() {
    use layers::tests::{in_window, Hand};
    const APP: &str = r#"component App:
  state n = 0
  action open:
    n = n + 1
    showModal("card")
  action done:
    close("card")
  view:
    column width=300:
      row role="button" height=30 press=open:
        text "Open"
      text `${n} opened`
      dialog id="card" aria-label="Card":
        button "Done" press=done
"#;
    let name =
        "worker::tests::pressed_boxes::seeded_a_key_released_elsewhere_presses_the_box_again";
    in_window(name, contract::compile(APP).unwrap(), async {
        let hand = Hand::opened("Open").await;
        hand.0.child_focus(gtk4::DirectionType::TabForward);
        hand.focused("Open").await;
        for count in ["1 opened", "2 opened"] {
            hand.run(&["keydown", "Return"]).await;
            hand.shows(count).await;
            hand.focused("Done").await;
            hand.run(&["keyup", "Return"]).await;
            hand.click("1", "Done").await;
            hand.focused("Open").await;
        }
        hand.0.close();
    });
}

#[cfg(feature = "context-menus")]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_box_follows_a_tabindex_that_changes() {
    use layers::tests::{in_window, Hand};
    const APP: &str = r#"component App:
  state n = 0
  action press:
    n = n + 1
  view:
    column width=300:
      button "First" press=press
      row role="option" height=30 tabindex=(n % 2 == 0 ? -1 : 0) press=press:
        text "Turning"
      button "Last" press=press
      text `${n} presses`
"#;
    let name = "worker::tests::pressed_boxes::a_box_follows_a_tabindex_that_changes";
    in_window(name, contract::compile(APP).unwrap(), async {
        let hand = Hand::opened("First").await;
        hand.click("1", "First").await;
        hand.shows("1 presses").await;
        hand.focused("First").await;
        hand.key("Tab").await;
        hand.focused("Turning").await;
        // The box takes the focus of a click, also when its tabindex has changed.
        hand.click("1", "Turning").await;
        hand.shows("2 presses").await;
        hand.focused("Turning").await;
        hand.click("1", "First").await;
        hand.shows("3 presses").await;
        hand.click("1", "Last").await;
        hand.shows("4 presses").await;
        hand.key("shift+Tab").await;
        hand.focused("First").await;
        hand.0.close();
    });
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_a_button_says_whether_it_is_on() {
    use gtk4::{AccessibleRole as Ar, AccessibleState as As};
    const APP: &str = r#"component App:
  state on = false
  action turn:
    on = !on
  view:
    column width=240:
      button "Wi-Fi" role="switch" testId="switch" aria-checked=on press=turn
      button "Terms" role="checkbox" testId="checkbox" aria-checked=on press=turn
"#;
    let plan = contract::compile(APP).unwrap();
    let host: Host<(), _> = Host::boot(plan, "/", (), (), (240, 400)).unwrap();
    let targets = ["switch", "checkbox"].map(|id| target(&host, id));
    let turn = [Action::Presented(1), Action::Press(targets[0])];
    let frames = replies(
        host,
        turn.into_iter().chain([Action::Presented(2), Action::End]),
    );
    assert_eq!(frames.len(), 2);
    let mut state = button_window(mpsc::channel().0);
    for (on, frame) in [false, true].into_iter().zip(frames) {
        state.present(frame).unwrap();
        for (at, role) in targets.into_iter().zip([Ar::Switch, Ar::Checkbox]) {
            let w = &state.widgets[&at].widget;
            assert_eq!(w.accessible_role(), role);
            assert!(says_state(w, As::Checked, on), "{role:?} is not {on}");
        }
    }
    state.window.destroy();
}
