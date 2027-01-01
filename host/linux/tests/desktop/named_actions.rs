//! What a screen reader can do on an element with `aria-actions` (LLP 1114.008).
use super::{semantics::button_window, *};

const APP: &str = r#"component App:
  state step = 0
  state boxes = 2
  action advance:
    step = step + 1
  action add:
    boxes = boxes + 1
  action adjust(key: string):
    boxes = boxes + 1
  view:
    column width=240 height=400:
      button "Advance" testId="advance" press=advance height=20
      list role="list" aria-label="Words" height=200:
        for word in ["cat", "dog"] key=word:
          column role="group" a11y-merge=true aria-actions="hear open":
            text word
          button (step == 0 ? "Hear" : "Hear again") id="hear" testId=`hear ${word}` press=add disabled=(step == 1 && word == "dog")
          if step < 2:
            button "Open Dr. Who" id="open" press=advance
      row:
        column role="spinbutton" tabindex=0 keydown=adjust aria-label="Boxes" aria-actions="add twin" testId="boxes":
          text `${boxes}`
        button "+" id="add" press=add aria-label="Add a box"
        button "+" id="twin" press=advance aria-label="Add a box"
      text "Plain" testId="plain"
"#;

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_element_offers_the_presses_of_the_buttons_that_it_names() {
    let plan = contract::compile(APP).unwrap();
    exact_linux_api::describe(tempfile::tempdir().unwrap().path(), &plan, false).unwrap();
    let host = Host::boot(plan, "/", (), (), (240, 400)).unwrap();
    let advance = target(&host, "advance");
    let mut actions = vec![Action::Presented(1)];
    for step in 2..4 {
        actions.extend([Action::Press(advance), Action::Presented(step)]);
    }
    actions.push(Action::End);
    let (tx, pressed) = mpsc::channel();
    let mut state = button_window(tx);
    state.window.present();
    let expected: [[&[&str]; 3]; 3] = [
        [
            &["Hear.", "Open Dr. Who"],
            &["Hear.", "Open Dr. Who"],
            &["Add a box.", "Add a box.."],
        ],
        // A disabled button is not offered.
        [
            &["Hear again.", "Open Dr. Who"],
            &["Open Dr. Who"],
            &["Add a box.", "Add a box.."],
        ],
        [
            &["Hear again."],
            &["Hear again."],
            &["Add a box.", "Add a box.."],
        ],
    ];
    let frames = replies(host, actions);
    assert_eq!(frames.len(), expected.len());
    for (frame, expected) in frames.into_iter().zip(expected) {
        let find = |name: &str| {
            let c = frame.controls.iter().find(|c| c.name == name && c.group);
            c.unwrap_or_else(|| panic!("no {name}")).target
        };
        let owners = ["cat", "dog", "Boxes"].map(find);
        let titled = |title: &str| {
            let found = frame.controls.iter().filter(|c| c.title == title);
            found.map(|c| c.target).collect::<Vec<_>>()
        };
        let (hear, plain) = (
            [titled("Hear"), titled("Hear again")].concat(),
            titled("Plain"),
        );
        state.present(frame).unwrap();
        let widget = |target: Target| native::spoken(&state.widgets[&target].widget);
        for (owner, names) in owners.into_iter().zip(expected) {
            let mut offered = state.actions.names(&widget(owner));
            offered.sort();
            assert_eq!(offered, names);
        }
        assert_eq!(state.actions.names(&widget(plain[0])), [""; 0]);

        // A screen reader runs an action by the name that it read.
        let cat = widget(owners[0]);
        cat.activate_action(expected[0][0], None).unwrap();
        let sent: Vec<_> = pressed.try_iter().collect();
        assert!(matches!(sent[..], [Action::Press(t)] if t == hear[0]));
        // The button can go out of use after the reader has read the name.
        state.widgets[&hear[0]].widget.set_sensitive(false);
        let _ = cat.activate_action(expected[0][0], None);
        assert_eq!(pressed.try_iter().count(), 0);
        assert!(!state.actions.names(&cat).contains(&expected[0][0].into()));
        state.widgets[&hear[0]].widget.set_sensitive(true);
    }
    state.window.destroy();
}

/// A box whose role the host does not pass on, a label, on which GTK has actions of its own, and an
/// element that a dialog covers.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn a_plain_box_a_label_and_a_dialog_offer_what_they_name() {
    const APP: &str = r#"component App:
  state runs = 0
  action run:
    runs = runs + 1
  action ask:
    showModal("note")
  action leave:
    close("note")
  view:
    column width=240 height=400:
      view role="slider" aria-label="Speed" aria-actions="env":
        text "1"
      view role="slider" aria-label="Bare":
        text "2"
      text "Words" aria-actions="env clip link"
      button ".env" id="env" press=run
      button "clipboard" id="clip" press=run
      button "link. Copy" id="link" press=run
      button "Ask" testId="ask" press=ask
      dialog id="note" aria-label="Note":
        text "Inside" aria-actions="leave"
        button "Leave" id="leave" press=leave
"#;
    let plan = contract::compile(APP).unwrap();
    let host = Host::boot(plan, "/", (), (), (240, 400)).unwrap();
    let ask = target(&host, "ask");
    // The dialog has a visit of its own.
    let leave = Target {
        visit: 2,
        ..target(&host, "leave")
    };
    let presses = [ask, leave].into_iter();
    let actions = (1..)
        .zip(presses)
        .flat_map(|(step, press)| [Action::Presented(step), Action::Press(press)]);
    let frames = replies(host, actions.chain([Action::Presented(3), Action::End]));
    let (tx, pressed) = mpsc::channel();
    let mut state = button_window(tx);
    state.window.present();
    let page: [(&str, &[&str]); 3] = [
        ("Speed", &[".env"]),
        ("Words", &[".env", "clipboard.", "link. Copy"]),
        ("Inside", &[]),
    ];
    // The dialog covers the page.
    let dialog: [(&str, &[&str]); 3] = [("Speed", &[]), ("Words", &[]), ("Inside", &["Leave."])];
    let expected = [page, dialog, page];
    assert_eq!(frames.len(), expected.len());
    for (frame, expected) in frames.into_iter().zip(expected) {
        let find = |name: &str| {
            let mut controls = frame.controls.iter();
            controls.find(|c| c.name == name).map(|c| c.target)
        };
        // A box without actions stays out of the tree.
        assert!(find("Bare").is_none());
        let owners = expected.map(|(name, _)| find(name));
        state.present(frame).unwrap();
        for (owner, (name, actions)) in owners.into_iter().zip(expected) {
            let Some(owner) = owner else {
                assert_eq!(actions, [""; 0], "{name} has no widget");
                continue;
            };
            let widget = native::spoken(&state.widgets[&owner].widget);
            let mut offered = state.actions.names(&widget);
            offered.sort();
            assert_eq!(offered, actions, "{name}");
            for action in actions {
                widget.activate_action(action, None).unwrap();
                assert_eq!(pressed.try_iter().count(), 1, "{name}: {action}");
            }
            // The names share the first part of GTK's own actions, which still work.
            if let Some(label) = widget.downcast_ref::<Label>() {
                label.set_selectable(true);
                label.select_region(0, 0);
                widget
                    .activate_action("selection.select-all", None)
                    .unwrap();
                assert!(label.selection_bounds().is_some(), "{name}");
                widget.activate_action("clipboard.copy", None).unwrap();
                let copied = widget
                    .clipboard()
                    .content()
                    .and_then(|c| c.value(glib::Type::STRING).ok());
                assert_eq!(copied.unwrap().get::<String>().unwrap(), label.text());
                widget.clipboard().set_text("");
            }
        }
    }
    state.window.destroy();
}

/// GTK tells AT-SPI only of the click of a `GtkButton`, so such an element has another widget, with the
/// button in it.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn a_button_and_a_link_offer_their_click_and_what_they_name() {
    const APP: &str = r#"component App:
  state step = 0
  state open = false
  action advance:
    step = step + 1
  action turn:
    open = !open
  view:
    column width=240 height=400:
      button "Plain" testId="plain" press=advance
      button "Play" testId="play" press=advance aria-actions="share"
      button "Raised" testId="raised" press=advance appearance="auto" aria-actions="share"
      link "Album" testId="album" href="https://example.com/" aria-actions="share"
      button testId="card" aria-label="Card" press=advance aria-actions="share":
        text "Sleeve"
        text "Notes"
      view role="listbox" aria-label="Songs":
        button "Song" testId="song" role="option" aria-selected=true press=advance aria-actions="share"
      details open=open toggle=turn:
        summary "More" testId="more" aria-actions="share"
        text "Words"
      if step != 1:
        button "Share" id="share" testId="share" press=advance
"#;
    let plan = contract::compile(APP).unwrap();
    exact_linux_api::describe(tempfile::tempdir().unwrap().path(), &plan, false).unwrap();
    let host = Host::boot(plan, "/", (), (), (240, 400)).unwrap();
    let ids = ["play", "raised", "album", "card", "song", "more"];
    let owners = ids.map(|id| target(&host, id));
    let plain = target(&host, "plain");
    let advance = |step| [Action::Presented(step), Action::Press(plain)];
    let actions = [advance(1), advance(2)].into_iter().flatten();
    let frames = replies(host, actions.chain([Action::Presented(3), Action::End]));
    assert_eq!(frames.len(), 3);
    let (tx, pressed) = mpsc::channel();
    let mut state = button_window(tx);
    state.window.present();
    let context = glib::MainContext::default();
    let mut first = None;
    for (step, frame) in frames.into_iter().enumerate() {
        // The button that comes back is another element.
        let share = frame.controls.iter().find(|c| c.title == "Share");
        let share = share.map(|c| c.target);
        state.present(frame).unwrap();
        let button = &state.widgets[&plain].widget;
        assert!(button.is::<Button>(), "an element without actions");
        let widgets = owners.map(|owner| state.widgets[&owner].widget.clone());
        // The element keeps its widget, and so the focus, while the button that it names is away.
        let kept = first.get_or_insert_with(|| widgets.clone());
        assert_eq!(*kept, widgets);
        for ((id, owner), widget) in ids.into_iter().zip(owners).zip(&widgets) {
            assert_eq!(native::spoken(widget), *widget, "{id}");
            assert!(!widget.is::<Button>(), "{id}");
            let offered = state.actions.names(widget);
            let named: &[&str] = if share.is_some() { &["Share."] } else { &[] };
            assert_eq!(offered, named, "{id}");
            if share.is_none() {
                assert_eq!(step, 1);
                continue;
            }
            // GTK shows the button pressed for a moment before it clicks it.
            widget.activate_action("click", None).unwrap();
            let click = loop {
                match pressed.try_recv() {
                    Ok(action) => break action,
                    Err(_) => context.iteration(true),
                };
            };
            assert!(matches!(click, Action::Press(t) if t == owner), "{id}");
            widget.activate_action("Share.", None).unwrap();
            let sent: Vec<_> = pressed.try_iter().collect();
            assert!(
                matches!(sent[..], [Action::Press(t)] if Some(t) == share),
                "{id}"
            );

            assert!(widget.grab_focus(), "{id}");
            let focus = gtk4::prelude::GtkWindowExt::focus(&state.window).unwrap();
            assert_eq!(focus.parent().as_ref(), Some(widget), "{id}");
            let focused = gtk4::AccessiblePlatformState::Focused;
            assert!(widget.platform_state(focused), "{id}");
        }
        use gtk4::AccessibleRole as Ar;
        let roles = widgets.each_ref().map(|widget| widget.accessible_role());
        let [link, option] = [Ar::Link, Ar::Option];
        assert_eq!(
            roles,
            [Ar::Button, Ar::Button, link, Ar::Button, option, Ar::Button]
        );
        let has = |at: usize, state| gtk4::test_accessible_has_state(&widgets[at], state);
        assert!(has(4, gtk4::AccessibleState::Selected));
        assert!(has(5, gtk4::AccessibleState::Expanded));
        // What a button holds stays in the tree of a screen reader.
        assert!(widgets[3].first_accessible_child().is_some());
    }
    state.window.destroy();
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_a_box_with_a_press_offers_its_click_and_what_it_names() {
    const APP: &str = r#"component App:
  state n = 0
  action press:
    n = n + 1
  view:
    column width=240 height=200:
      row role="option" testId="song" press=press aria-actions="share":
        text "Song"
      button "Share" id="share" testId="share" press=press
"#;
    let plan = contract::compile(APP).unwrap();
    exact_linux_api::describe(tempfile::tempdir().unwrap().path(), &plan, false).unwrap();
    let host = Host::boot(plan, "/", (), (), (240, 200)).unwrap();
    let [song, share] = ["song", "share"].map(|id| target(&host, id));
    let mut frames = replies(host, [Action::Presented(1), Action::End].into_iter());
    let (tx, pressed) = mpsc::channel();
    let mut state = button_window(tx);
    state.window.present();
    state.present(frames.remove(0)).unwrap();
    let widget = state.widgets[&song].widget.clone();
    assert_eq!(state.actions.names(&widget), ["Share."]);
    for (action, at) in [("click", song), ("Share.", share)] {
        widget.activate_action(action, None).unwrap();
        let sent: Vec<_> = pressed.try_iter().collect();
        assert!(
            matches!(sent[..], [Action::Press(t)] if t == at),
            "{action}"
        );
    }
    state.window.destroy();
}
