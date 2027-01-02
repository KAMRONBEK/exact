use super::*;
use layers::tests::{in_window, labelled, Hand};

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn radio_arrows_respect_prevention_and_press_once_on_gtk() {
    let source = RADIOS.replace(
        "  view:\n    column:",
        r#"  action hear(key: string):
    if key == "ArrowLeft":
      preventDefault()
      log = "Stopped"
  view:
    column keydown=hear:"#,
    );
    let name = "groups::tests::radio_arrows_respect_prevention_and_press_once_on_gtk";
    in_window(name, contract::compile(&source).unwrap(), async {
        let hand = Hand::opened("Before").await;
        hand.click("1", "Before").await;
        hand.focused("Before").await;
        hand.key("Tab").await;
        hand.focused("B").await;
        hand.key("Left").await;
        hand.shows("Stopped").await;
        hand.focused("B").await;
        hand.key("Right").await;
        hand.shows("Stopped A").await;
        hand.focused("A").await;
        hand.key("Tab").await;
        hand.focused("More").await;
        hand.key("shift+Tab").await;
        hand.focused("A").await;
        hand.click("1", "C").await;
        hand.focused("C").await;
        hand.key("Right").await;
        hand.shows("Stopped A D").await;
        hand.focused("D").await;
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn keys_move_in_groups_on_gtk() {
    let name = "groups::tests::keys_move_in_groups_on_gtk";
    in_window(name, contract::compile(EXAMPLE).unwrap(), async {
        let hand = Hand::opened("Before").await;
        hand.click("1", "Before").await;
        hand.focused("Before").await;
        for &(key, name) in KEYS {
            hand.key(key).await;
            if key == "space" {
                while labelled(hand.0.upcast_ref(), "Beta").is_some() {
                    glib::timeout_future(std::time::Duration::from_millis(20)).await;
                }
            }
            hand.focused(name).await;
        }
        // A click still reaches a button that Tab passes over.
        hand.click("1", "Alpha").await;
        hand.focused("Alpha").await;
        hand.click("1", "Finish").await;
        hand.focused("Finish").await;
        hand.key("Tab").await;
        hand.focused("Alpha").await;
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn keys_move_in_listboxes_and_trees_on_gtk() {
    let name = "groups::tests::keys_move_in_listboxes_and_trees_on_gtk";
    in_window(name, contract::compile(choices::PAGE).unwrap(), async {
        let hand = Hand::opened("Before").await;
        hand.click("1", "Before").await;
        hand.focused("Before").await;
        for step in choices::steps() {
            match step[0].strip_prefix('@') {
                Some(name) => hand.click("1", name).await,
                // The letters of a label follow each other without a pause.
                None => hand.run(&[&["key"], &*choices::keys(&step)].concat()).await,
            }
            if let Some(text) = step.get(2).filter(|text| !text.is_empty()) {
                hand.shows(text).await;
            }
            if let Some(text) = step.get(3) {
                let gone = |window: &Window| labelled(window.upcast_ref(), text).is_none();
                hand.eventually(gone).await;
            }
            hand.focused(&step[1]).await;
        }
        hand.0.close();
    });
}

/// Whether the scrollers around the focused widget show all of it.
fn focus_in_view(window: &Window) -> bool {
    let Some(focus) = GtkWindowExt::focus(window) else {
        return false;
    };
    let above = |widget: &Widget| widget.parent();
    let ports = std::iter::successors(focus.parent(), above);
    let mut ports = ports.filter(|widget| widget.is::<gtk4::Viewport>());
    ports.all(|port| {
        let at = focus.compute_bounds(&port).unwrap();
        at.y() >= -0.5 && at.y() + at.height() <= port.height() as f32 + 0.5
    })
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn keys_reach_the_rows_that_are_not_mounted_on_gtk() {
    let name = "groups::tests::keys_reach_the_rows_that_are_not_mounted_on_gtk";
    in_window(name, contract::compile(choices::ROWS).unwrap(), async {
        let hand = Hand::opened("Before").await;
        hand.click("1", "Before").await;
        hand.focused("Before").await;
        for step in choices::row_steps() {
            hand.run(&[&["key"], &*choices::keys(&step)].concat()).await;
            hand.focused(&step[1]).await;
            hand.eventually(focus_in_view).await;
            if let Some(text) = step.get(2) {
                hand.shows(text).await;
            }
        }
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn keys_pass_over_the_items_that_are_off_on_gtk() {
    let name = "groups::tests::keys_pass_over_the_items_that_are_off_on_gtk";
    // The part that animates a page also hides what `visibility` hides.
    let run = |app: api::App, plan| {
        start::show::<true, ()>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
    };
    let hand = async {
        let hand = Hand::opened("Before").await;
        hand.click("1", "Before").await;
        hand.focused("Before").await;
        for step in choices::item_steps() {
            hand.run(&[&["key"], &*choices::keys(&step)].concat()).await;
            if [["Tab", "After"], ["shift+Tab", "Town 60"]].contains(&[&*step[0], &*step[1]]) {
                let scroller = |window: &Window| {
                    GtkWindowExt::focus(window).is_some_and(|w| w.is::<gtk4::ScrolledWindow>())
                };
                // GTK gives the focus to a scroller that holds nothing for it: here to those of
                // the lists around `Shop`, `Road` and `Path`.
                for _ in 0..3 {
                    hand.eventually(scroller).await;
                    hand.key(&step[0]).await;
                }
            }
            hand.focused(&step[1]).await;
            if let Some(text) = step.get(2) {
                hand.shows(text).await;
            }
        }
        hand.0.close();
    };
    layers::tests::in_app(name, contract::compile(choices::ITEMS).unwrap(), hand, run);
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn aria_disabled_does_not_stop_a_press_on_gtk() {
    let name = "groups::tests::aria_disabled_does_not_stop_a_press_on_gtk";
    in_window(name, contract::compile(OFF).unwrap(), async {
        let hand = Hand::opened("Fig").await;
        hand.click("1", "Fig").await;
        hand.focused("Fig").await;
        for name in ["Pear", "Plum"] {
            hand.click("1", name).await;
            hand.shows(&format!("Took {name}")).await;
        }
        // Tab passes a toolbar without a control for it.
        for name in ["Fig", "End"] {
            hand.key("Tab").await;
            hand.focused(name).await;
        }
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn an_action_around_a_group_prevents_its_keys_on_gtk() {
    let source = r#"component App:
  state heard = ""
  action hear(key: string):
    heard = `${heard} ${key}`
    if key != "ArrowDown" && key != "ArrowRight":
      preventDefault()
  view:
    column keydown=hear:
      column role="listbox" aria-label="Fruit":
        for name in ["Apple", "Pear", "Plum"] key=name:
          button name role="option"
      row role="toolbar" aria-label="Format":
        button "Bold"
        button "Code"
      list role="listbox" aria-label="Towns" virtualized=true height=96 estimated-item-height=24:
        for n in range(200) key=n:
          button `Town ${n}` role="option" height=24
      text `Heard${heard}`
"#;
    let name = "groups::tests::an_action_around_a_group_prevents_its_keys_on_gtk";
    in_window(name, contract::compile(source).unwrap(), async {
        let hand = Hand::opened("Apple").await;
        let mut heard = String::from("Heard");
        for (from, steps) in [
            (
                "Apple",
                &[
                    ("Down", "Pear"),
                    ("Up", "Pear"),
                    ("End", "Pear"),
                    ("a", "Pear"),
                ][..],
            ),
            (
                "Bold",
                &[("End", "Bold"), ("Right", "Code"), ("Home", "Code")],
            ),
            ("Town 0", &[("End", "Town 0"), ("Down", "Town 1")]),
        ] {
            hand.click("1", from).await;
            hand.focused(from).await;
            for (key, name) in steps {
                hand.key(key).await;
                let said = match *key {
                    "Down" | "Up" | "Right" => format!("Arrow{key}"),
                    key => key.into(),
                };
                heard = format!("{heard} {said}");
                hand.shows(&heard).await;
                hand.focused(name).await;
            }
        }
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn an_app_hears_the_keys_that_reach_other_rows_on_gtk() {
    let source = r#"component App:
  state heard = ""
  action hear(key: string):
    heard = `${heard} ${key}`
  view:
    column keydown=hear:
      button "Before"
      list role="listbox" aria-label="Towns" virtualized=true height=100 estimated-item-height=24:
        for n in range(300) key=n:
          button (n == 200 ? "Edge" : `Town ${n}`) role="option" height=24
      text `Heard${heard}`
"#;
    let name = "groups::tests::an_app_hears_the_keys_that_reach_other_rows_on_gtk";
    in_window(name, contract::compile(source).unwrap(), async {
        let hand = Hand::opened("Before").await;
        hand.click("1", "Town 0").await;
        hand.focused("Town 0").await;
        let mut heard = String::from("Heard");
        for (key, name) in [("End", "Town 299"), ("e", "Edge"), ("Home", "Town 0")] {
            hand.key(key).await;
            hand.focused(name).await;
            heard = format!("{heard} {key}");
            hand.shows(&heard).await;
        }
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn an_action_that_moves_the_focus_keeps_it_on_gtk() {
    let source = r#"component App:
  action hear(key: string):
    focus("town-3")
  view:
    column keydown=hear:
      list role="listbox" aria-label="Towns" virtualized=true height=144 estimated-item-height=24:
        for n in range(300) key=n:
          button `Town ${n}` id=`town-${n}` role="option" height=24
"#;
    let name = "groups::tests::an_action_that_moves_the_focus_keeps_it_on_gtk";
    in_window(name, contract::compile(source).unwrap(), async {
        let hand = Hand::opened("Town 0").await;
        for (from, key) in [("Town 0", "End"), ("Town 1", "Home"), ("Town 1", "Up")] {
            hand.click("1", from).await;
            hand.focused(from).await;
            hand.key(key).await;
            hand.focused("Town 3").await;
            // A wrong move comes after the action.
            glib::timeout_future(std::time::Duration::from_millis(300)).await;
            hand.focused("Town 3").await;
        }
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn keys_that_follow_a_far_move_start_from_its_item_on_gtk() {
    let source = r#"component App:
  state heard = ""
  action hear(key: string):
    heard = `${heard} ${key}`
  view:
    column keydown=hear:
      list role="listbox" aria-label="Towns" virtualized=true height=144 estimated-item-height=24:
        for n in range(300) key=n:
          button (n == 100 ? "Elm" : n == 200 ? "Edge" : `Town ${n}`) role="option" height=24
      text `Heard${heard}`
"#;
    let name = "groups::tests::keys_that_follow_a_far_move_start_from_its_item_on_gtk";
    in_window(name, contract::compile(source).unwrap(), async {
        let hand = Hand::opened("Town 1").await;
        hand.click("1", "Town 1").await;
        hand.focused("Town 1").await;
        // Each row is one call, so its keys come without a pause.
        for (keys, item) in [
            (&["End", "Up"][..], "Town 298"),
            (&["Home", "Down", "Down"], "Town 2"),
            (&["e", "d"], "Edge"),
            (&["Up"], "Town 199"),
        ] {
            hand.run(&[&["key"], keys].concat()).await;
            hand.focused(item).await;
        }
        hand.shows("Heard End ArrowUp Home ArrowDown ArrowDown e d ArrowUp")
            .await;
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn tab_finds_an_item_that_turns_on_after_it_found_none_on_gtk() {
    let name = "groups::tests::tab_finds_an_item_that_turns_on_after_it_found_none_on_gtk";
    in_window(name, contract::compile(LATER).unwrap(), async {
        let hand = Hand::opened("Pad").await;
        // The list has the focus itself, and Tab comes back to it.
        for _ in 0..3 {
            hand.key("Tab").await;
            glib::timeout_future(std::time::Duration::from_millis(200)).await;
        }
        let pad = labelled(hand.0.upcast_ref(), "Pad").unwrap();
        hand.over(&pad, 0.5, &[]).await;
        hand.shows("Open").await;
        hand.key("Tab").await;
        hand.focused("Town 60").await;
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn keys_move_in_a_virtual_list_on_gtk() {
    let name = "groups::tests::keys_move_in_a_virtual_list_on_gtk";
    in_window(name, contract::compile(choices::FILES).unwrap(), async {
        let hand = Hand::opened("File 0").await;
        hand.click("1", "File 0").await;
        hand.focused("File 0").await;
        for (key, target) in choices::MOVES {
            hand.key(key).await;
            hand.focused(target).await;
            if key == "End" {
                // The action hears the key before the focus moves, as on the web.
                hand.shows("Endfile-0").await;
            }
        }
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_held_arrow_opens_a_branch_once_and_an_action_can_prevent_it_on_gtk() {
    let source = r#"component App:
  state opened = false
  state turns = 0
  state locked = false
  state heard = ""
  action toggle:
    opened = !opened
    turns = turns + 1
  action lock:
    locked = true
  action hear(key: string):
    heard = `${heard} ${key}`
    if locked && key == "ArrowRight":
      preventDefault()
  view:
    column HEAR:
      button "Before"
      column role="tree" aria-label="Files":
        button "Folder" role="treeitem" aria-expanded=false press=toggle
        button "Readme" role="treeitem"
      button "Lock" press=lock
      text `Turns ${turns}`
      text `Heard${heard}`
"#;
    let name =
        "groups::tests::a_held_arrow_opens_a_branch_once_and_an_action_can_prevent_it_on_gtk";
    for hears in [false, true] {
        let source = source.replace(" HEAR", if hears { " keydown=hear" } else { "" });
        in_window(name, contract::compile(&source).unwrap(), async move {
            let hand = Hand::opened("Before").await;
            hand.click("1", "Folder").await;
            hand.focused("Folder").await;
            hand.shows("Turns 1").await;
            hand.run(&["keydown", "Right"]).await;
            // Longer than the delay before the display repeats a key.
            glib::timeout_future(std::time::Duration::from_millis(1200)).await;
            hand.run(&["keyup", "Right"]).await;
            hand.shows("Turns 2").await;
            hand.key("Down").await;
            hand.focused("Readme").await;
            hand.shows("Turns 2").await;
            if hears {
                hand.click("1", "Lock").await;
                hand.click("1", "Folder").await;
                hand.shows("Turns 3").await;
                hand.key("Right").await;
                hand.key("Down").await;
                hand.focused("Readme").await;
                hand.shows("Turns 3").await;
            }
            hand.0.close();
        });
    }
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn an_app_hears_or_supplies_the_keys_of_a_group_on_gtk() {
    let source = r#"component App:
  state heard = ""
  state checked = false
  action hear(key: string):
    heard = `${heard} ${key}`
  action own(key: string):
    heard = `${heard} own-${key}`
  action up(key: string):
    heard = `${heard} up-${key}`
  view:
    column keydown=hear:
      button "Before"
      row role="toolbar" aria-label="Mirrored" direction="rtl":
        button "One"
        input type="checkbox" checked=checked aria-label="Check"
        button "Two"
      row role="toolbar" aria-label="Own" aria-orientation="vertical" keydown=own:
        button "First"
        button "Second"
      row role="toolbar" aria-label="Held":
        box keydown=own:
          button "Third"
        button "Fourth"
      row role="toolbar" aria-label="Released" keyup=up:
        button "Fifth"
        button "Sixth"
      column role="grid" aria-label="Log":
        list virtualized=true height=80 estimated-item-height=24:
          for n in range(300) key=n:
            row role="row" height=24:
              button `Line ${n}` role="gridcell" height=24
      text `Heard${heard}`
"#;
    let name = "groups::tests::an_app_hears_or_supplies_the_keys_of_a_group_on_gtk";
    in_window(name, contract::compile(source).unwrap(), async {
        let hand = Hand::opened("Before").await;
        hand.click("1", "Before").await;
        hand.focused("Before").await;
        hand.key("Tab").await;
        hand.focused("One").await;
        // The action around the toolbar hears a key that moved the focus.
        hand.key("Right").await;
        hand.focused("Two").await;
        hand.shows("Heard Tab ArrowRight").await;
        hand.key("Right").await;
        hand.shows("Heard Tab ArrowRight ArrowRight").await;
        let focus = GtkWindowExt::focus(&hand.0).unwrap();
        assert!(focus.is::<gtk4::CheckButton>(), "{focus:?}");
        hand.key("Left").await;
        hand.focused("Two").await;
        hand.key("Home").await;
        hand.focused("One").await;
        // A group with an action of its own keeps a Tab stop on each button.
        for name in ["First", "Second", "Third", "Fourth", "Fifth", "Sixth"] {
            hand.key("Tab").await;
            hand.focused(name).await;
        }
        hand.key("Tab").await;
        hand.focused("Line 0").await;
        for n in 1..12 {
            // The list adds rows as it scrolls.
            hand.shows(&format!("Line {n}")).await;
            hand.key("Down").await;
            hand.focused(&format!("Line {n}")).await;
        }
        hand.click("1", "First").await;
        hand.focused("First").await;
        hand.key("Home").await;
        let moves = "Tab ArrowRight ArrowRight ArrowLeft Home Tab";
        let own = "own-Tab own-Tab own-Tab Tab Tab up-Tab";
        let down = " ArrowDown".repeat(11);
        hand.shows(&format!("Heard {moves} {own} Tab up-Tab{down} own-Home"))
            .await;
        hand.focused("First").await;
        let toolbar = labelled(hand.0.upcast_ref(), "First").unwrap();
        let toolbar = toolbar.ancestor(gtk4::Button::static_type()).unwrap();
        assert!(upright(&toolbar.parent().unwrap()));
        // A key pressed before the action has heard the last one still moves the focus.
        hand.click("1", "Before").await;
        hand.focused("Before").await;
        hand.run(&["key", "Tab", "Right"]).await;
        hand.focused("Two").await;
        hand.0.close();
    });
}

/// Whether assistive technology reads a vertical orientation.
fn upright(widget: &Widget) -> bool {
    use gtk4::ffi;
    // SAFETY: GTK takes one orientation for this property and returns null when it matches.
    let wrong: Option<glib::GString> = unsafe {
        glib::translate::from_glib_full(ffi::gtk_test_accessible_check_property(
            widget.upcast_ref::<gtk4::Accessible>().as_ptr(),
            ffi::GTK_ACCESSIBLE_PROPERTY_ORIENTATION,
            ffi::GTK_ORIENTATION_VERTICAL,
        ))
    };
    wrong.is_none()
}

/// GTK takes Tab around the window and shows the focus once the key is up.
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn tab_goes_around_a_window_with_a_toolbar_on_gtk() {
    let source = r#"component App:
  view:
    column:
      button "Before"
      row role="toolbar" aria-label="Format":
        button "Bold"
        button "Italic"
"#;
    let name = "groups::tests::tab_goes_around_a_window_with_a_toolbar_on_gtk";
    in_window(name, contract::compile(source).unwrap(), async {
        let hand = Hand::opened("Before").await;
        for (from, key, to) in [
            ("Before", "Tab", "Bold"),
            ("Before", "shift+Tab", "Bold"),
            ("Italic", "Tab", "Before"),
            ("Italic", "shift+Tab", "Before"),
        ] {
            hand.click("1", from).await;
            hand.focused(from).await;
            hand.0.set_focus_visible(false);
            hand.key(key).await;
            hand.focused(to).await;
            hand.eventually(|window| window.gets_focus_visible()).await;
        }
        hand.0.close();
    });
}

/// The cells stay in their columns when one row scrolls sideways, which starts at its right end.
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_right_to_left_grid_moves_by_what_shows_on_gtk() {
    let source = r#"component App:
  view:
    column width=200 direction="rtl":
      scroll role="grid" aria-label="Wide" overflow-x="hidden" overflow-y="auto" height=120 align-items="flex-start":
        row role="row" width=300 height=40:
          for name in ["One", "Two"] key=name:
            button name role="gridcell" width=100 height=30
        scroll role="row" display="flex" flex-direction="row" overflow-x="auto" overflow-y="hidden" width=200 height=40:
          for name in ["Three", "Four", "Five"] key=name:
            button name role="gridcell" width=100 height=30 flex-shrink=0
"#;
    let name = "groups::tests::a_right_to_left_grid_moves_by_what_shows_on_gtk";
    in_window(name, contract::compile(source).unwrap(), async {
        let hand = Hand::opened("One").await;
        // The grid itself has nothing to its left, so its view keeps the left end.
        let view = labelled(hand.0.upcast_ref(), "One").unwrap();
        let view = view.ancestor(gtk4::Viewport::static_type()).unwrap();
        assert_eq!(view.direction(), gtk4::TextDirection::Ltr);
        hand.click("1", "One").await;
        for (key, name) in [
            ("Left", "Two"),
            ("Right", "One"),
            ("Down", "Three"),
            ("Left", "Four"),
            ("Up", "Two"),
        ] {
            hand.key(key).await;
            hand.focused(name).await;
        }
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_toolbar_whose_controls_were_all_off_starts_again_on_gtk() {
    let source = r#"component App:
  state busy = false
  action turn:
    busy = !busy
  view:
    column:
      row role="toolbar" aria-label="Format":
        button "Bold" disabled=busy
        button "Italic" disabled=busy
      button "Turn" press=turn
      text (busy ? "Busy" : "Ready")
"#;
    let name = "groups::tests::a_toolbar_whose_controls_were_all_off_starts_again_on_gtk";
    in_window(name, contract::compile(source).unwrap(), async {
        let hand = Hand::opened("Ready").await;
        hand.click("1", "Italic").await;
        hand.focused("Italic").await;
        hand.key("Tab").await;
        hand.focused("Turn").await;
        hand.key("space").await;
        hand.shows("Busy").await;
        hand.key("space").await;
        hand.shows("Ready").await;
        hand.key("shift+Tab").await;
        hand.focused("Bold").await;
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_toolbar_that_turns_has_the_other_arrows_on_gtk() {
    let name = "groups::tests::a_toolbar_that_turns_has_the_other_arrows_on_gtk";
    in_window(name, contract::compile(TURNS).unwrap(), async {
        let hand = Hand::opened("Pad").await;
        hand.click("1", "One").await;
        hand.focused("One").await;
        let toolbar = |window: &Window| {
            let button = labelled(window.upcast_ref(), "One").unwrap();
            let button = button.ancestor(gtk4::Button::static_type()).unwrap();
            button.parent().unwrap()
        };
        assert!(upright(&toolbar(&hand.0)));
        hand.key("Down").await;
        hand.focused("Two").await;
        let pad = labelled(hand.0.upcast_ref(), "Pad").unwrap();
        hand.over(&pad, 0.5, &[]).await;
        hand.eventually(|window| !upright(&toolbar(window))).await;
        hand.key("Down").await;
        hand.key("Right").await;
        hand.focused("One").await;
        hand.0.close();
    });
}

/// A page with a list to reorder has a Tab order of its own.
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn tab_enters_a_toolbar_beside_a_reorder_list_on_gtk() {
    let source = r#"component App:
  state rows = ["One", "Two"]
  state checked = false
  action move(item: string, before: option<string>):
    rows = rows
  view:
    column:
      button "Before"
      row role="toolbar" aria-label="Format":
        input type="checkbox" checked=checked aria-label="Check"
        button "Bold"
      button "After"
      list id="rows" virtualized=true reorderdrop=move height=100 estimated-item-height=44:
        for name in rows key=name:
          row height=44:
            box reorderFor="rows" width=44 height=44 touch-action="none" aria-label="Move"
            text name
"#;
    let name = "groups::tests::tab_enters_a_toolbar_beside_a_reorder_list_on_gtk";
    let run = |app: api::App, plan| {
        start::show::<true, ()>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
    };
    let hand = async {
        let hand = Hand::opened("Before").await;
        hand.click("1", "Before").await;
        hand.focused("Before").await;
        let checked = |window: &Window| {
            GtkWindowExt::focus(window).is_some_and(|w| w.is::<gtk4::CheckButton>())
        };
        hand.key("Tab").await;
        hand.eventually(checked).await;
        hand.key("Tab").await;
        hand.focused("After").await;
        hand.key("shift+Tab").await;
        hand.eventually(checked).await;
        hand.key("Right").await;
        hand.focused("Bold").await;
        hand.key("shift+Tab").await;
        hand.focused("Before").await;
        hand.key("Tab").await;
        hand.focused("Bold").await;
        hand.0.close();
    };
    layers::tests::in_app(name, contract::compile(source).unwrap(), hand, run);
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_toolbar_behind_a_dialog_keeps_its_tab_stop_on_gtk() {
    let source = r#"component App:
  action ask:
    showModal("card")
  view:
    column:
      button "Before"
      row role="toolbar" aria-label="Format":
        button "Bold"
        button "Italic"
      button "Ask" press=ask
      dialog id="card" aria-label="Card" width=200:
        button "Inside"
"#;
    let name = "groups::tests::a_toolbar_behind_a_dialog_keeps_its_tab_stop_on_gtk";
    in_window(name, contract::compile(source).unwrap(), async {
        let hand = Hand::opened("Before").await;
        hand.click("1", "Before").await;
        hand.focused("Before").await;
        for (key, name) in [
            ("Tab", "Bold"),
            ("Right", "Italic"),
            ("Tab", "Ask"),
            ("space", "Inside"),
            ("Escape", "Ask"),
            ("shift+Tab", "Italic"),
        ] {
            hand.key(key).await;
            hand.focused(name).await;
        }
        hand.0.close();
    });
}

const SOURCE: &str = r#"component App:
  state rows = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
  state pending: number? = none
  derive target = match pending { case some(row) => row, case none => 0 }
  action ask(row: number):
    pending = some(row)
  action finish(choice: string?):
    if choice == some("remove"):
      rows = rows.filter(row => row != target)
  view:
    column:
      list virtualized=true height=400 estimated-item-height=36:
        for row in rows key=row:
          row height=36:
            text `Row ${row}`
            button `Delete ${row}` press=ask(row)
      dialog id="confirm" role="alertdialog" bind=pending close=finish aria-label="Delete the row?":
        button "Remove" value="remove" commandfor="confirm" command="close"
        button "Cancel" commandfor="confirm" command="close"
"#;

/// What holds the rows, or `column`.
const LIST: &str = "list virtualized=true height=400 estimated-item-height=36";

const ROWS: Steps = &[
    ("Delete 2", "shift+Tab", "Delete 1"),
    ("Delete 5", "Tab", "Delete 6"),
    ("Delete 7", "shift+Tab", "Delete 6"),
    ("Delete 10", "Tab", "Delete 1"),
];

/// The row to delete, then a key, and what has the focus after it.
type Steps = &'static [(&'static str, &'static str, &'static str)];

fn delete(name: &str, source: &str, steps: Steps) {
    in_window(name, contract::compile(source).unwrap(), async move {
        let hand = Hand::opened("Delete 1").await;
        for &(row, key, next) in steps {
            hand.click("1", row).await;
            hand.focused("Remove").await;
            hand.key("space").await;
            while labelled(hand.0.upcast_ref(), row).is_some() {
                glib::timeout_future(std::time::Duration::from_millis(20)).await;
            }
            hand.key(key).await;
            hand.focused(next).await;
        }
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_tab_goes_on_from_a_row_that_its_dialog_deleted_on_gtk() {
    let name = "groups::tests::seeded_tab_goes_on_from_a_row_that_its_dialog_deleted_on_gtk";
    delete(name, &SOURCE.replace(LIST, "column"), ROWS);
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn tab_goes_on_from_a_list_row_that_its_dialog_deleted_on_gtk() {
    let name = "groups::tests::tab_goes_on_from_a_list_row_that_its_dialog_deleted_on_gtk";
    delete(name, SOURCE, ROWS);
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_tab_goes_around_to_the_place_of_a_deleted_row_on_gtk() {
    let name = "groups::tests::seeded_tab_goes_around_to_the_place_of_a_deleted_row_on_gtk";
    let source = SOURCE.replace("4, 5, 6, 7, 8, 9, 10]", "4]");
    let steps = &[
        ("Delete 1", "shift+Tab", "Delete 4"),
        ("Delete 3", "Tab", "Delete 4"),
        ("Delete 4", "Tab", "Delete 2"),
    ];
    delete(name, &source, steps);
}

/// The list paints these rows itself, and has no label for them.
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_tab_goes_on_from_a_deleted_row_of_a_painted_list_on_gtk() {
    let source = r##"component App:
  state rows = [1, 2, 3, 4, 5, 6, 7, 8, 9]
  state pending: number? = none
  derive target = match pending { case some(row) => row, case none => 0 }
  action ask(row: number):
    pending = some(row)
  action remove:
    rows = rows.filter(row => row != target)
    close("confirm")
  view:
    column width="100%" height="100%":
      list virtualized=true height=324 estimated-item-height=36:
        for row in rows key=row:
          row height=36 width="100%" padding=0:
            button `Row ${row}` press=ask(row) width="100%" height=36 background-color="#ffffff" border-width=0
      dialog id="confirm" bind=pending aria-label="Delete the row?":
        text `Delete ${target}?`
        button "Remove" press=remove
"##;
    /// The innermost scroller is the list.
    fn list(at: &Widget) -> Option<Widget> {
        let mut children = std::iter::successors(at.first_child(), |w| w.next_sibling());
        let inner = children.find_map(|w| list(&w));
        inner.or_else(|| Some(at.clone()).filter(|w| w.is::<gtk4::ScrolledWindow>()))
    }
    let name = "groups::tests::seeded_tab_goes_on_from_a_deleted_row_of_a_painted_list_on_gtk";
    in_window(name, contract::compile(source).unwrap(), async {
        let rows = |w: &Widget| list(w).is_some_and(|list| list.height() == 324);
        let hand = Hand::shown(rows).await.unwrap();
        // The first press is on a painted row, the next on the button that Tab reaches.
        hand.click_in("1", &list(hand.0.upcast_ref()).unwrap(), 0.5)
            .await;
        for row in 5..8 {
            hand.shows(&format!("Delete {row}?")).await;
            hand.focused("Remove").await;
            hand.key("space").await;
            hand.eventually(|w| labelled(w.upcast_ref(), "Remove").is_none())
                .await;
            hand.key("Tab").await;
            hand.key("space").await;
        }
        hand.shows("Delete 8?").await;
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_control_that_cannot_keep_the_focus_leaves_its_place_to_tab_on_gtk() {
    let source = r#"component App:
  state off = ""
  action turn(name: string):
    off = name
  view:
    column:
      button "First"
      box inert=(off == "inert"):
        button "Inert" press=turn("inert")
      button "Second"
      button "Disabled" press=turn("disabled") disabled=(off == "disabled")
      button "Third"
      if off != "gone":
        button "Gone" press=turn("gone")
      button "Last"
"#;
    let name =
        "groups::tests::seeded_a_control_that_cannot_keep_the_focus_leaves_its_place_to_tab_on_gtk";
    in_window(name, contract::compile(source).unwrap(), async {
        let hand = Hand::opened("First").await;
        for (press, next) in [("Inert", "Second"), ("Disabled", "Third"), ("Gone", "Last")] {
            hand.click("1", press).await;
            glib::timeout_future(std::time::Duration::from_millis(200)).await;
            assert!(GtkWindowExt::focus(&hand.0).is_none(), "{press}");
            hand.key("Tab").await;
            hand.focused(next).await;
        }
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_toolbar_button_that_its_dialog_removes_gives_its_neighbour_the_focus_on_gtk() {
    let source = r#"component App:
  state tools: string[4] = ["Bold", "Italic", "Code"]
  state pending: string? = none
  action ask(tool: string):
    pending = some(tool)
  action remove:
    tools = tools.filter(tool => some(tool) != pending)
    close("confirm")
  view:
    column:
      button "Before"
      row role="toolbar" aria-label="Format":
        for tool in tools key=tool:
          button tool press=ask(tool)
      dialog id="confirm" bind=pending aria-label="Remove?" width=200:
        button "Remove" press=remove
"#;
    let name = "groups::tests::seeded_a_toolbar_button_that_its_dialog_removes_gives_its_neighbour_the_focus_on_gtk";
    in_window(name, contract::compile(source).unwrap(), async {
        let hand = Hand::opened("Before").await;
        hand.click("1", "Italic").await;
        for next in ["Code", "Bold"] {
            hand.focused("Remove").await;
            hand.key("space").await;
            hand.focused(next).await;
            hand.key("space").await;
        }
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_the_first_control_of_a_page_leaves_its_place_to_tab_on_gtk() {
    let source = r#"routes nav:
  home "/" Home:
    note "/note" Note

component App:
  view:
    column:
      outlet

component Home:
  action enter:
    nav = push(nav, "/note")
  view:
    column:
      button "Enter" press=enter

component Note:
  state gone = 0
  action drop:
    gone = gone + 1
  view:
    column:
      if gone < 1:
        button "One" press=drop
      if gone < 2:
        button "Two" press=drop
      button "Three" commandfor="card" command="show-modal"
      button "Four"
      dialog id="card" aria-label="Card":
        if gone < 3:
          button "Five" press=drop
        button "Six"
        button "Seven"
"#;
    let name = "groups::tests::seeded_the_first_control_of_a_page_leaves_its_place_to_tab_on_gtk";
    in_window(name, contract::compile(source).unwrap(), async {
        let hand = Hand::opened("Enter").await;
        hand.click("1", "Enter").await;
        hand.shows("Back").await;
        for (gone, key, next) in [("One", "Tab", "Two"), ("Two", "shift+Tab", "Back")] {
            hand.click("1", gone).await;
            hand.eventually(|w| labelled(w.upcast_ref(), gone).is_none())
                .await;
            glib::timeout_future(std::time::Duration::from_millis(200)).await;
            assert!(GtkWindowExt::focus(&hand.0).is_none(), "{gone}");
            hand.key(key).await;
            hand.focused(next).await;
        }
        hand.click("1", "Three").await;
        hand.focused("Five").await;
        hand.key("space").await;
        hand.eventually(|w| labelled(w.upcast_ref(), "Five").is_none())
            .await;
        glib::timeout_future(std::time::Duration::from_millis(200)).await;
        assert!(GtkWindowExt::focus(&hand.0).is_none(), "Five");
        hand.key("Tab").await;
        hand.focused("Six").await;
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_focus_in_the_action_of_a_dialog_passes_no_neighbour_on_gtk() {
    let source = r#"component App:
  state tools: string[4] = ["Bold", "Italic", "Code"]
  state pending: string? = none
  action ask(tool: string):
    pending = some(tool)
  action remove:
    tools = tools.filter(tool => some(tool) != pending)
    close("confirm")
    focus("other")
  view:
    column:
      row role="toolbar" aria-label="Format":
        for tool in tools key=tool:
          button tool press=ask(tool)
      button "Other" id="other"
      dialog id="confirm" bind=pending aria-label="Remove?" width=200:
        button "Remove" press=remove
"#;
    let name = "groups::tests::seeded_a_focus_in_the_action_of_a_dialog_passes_no_neighbour_on_gtk";
    in_window(name, contract::compile(source).unwrap(), async {
        let hand = Hand::opened("Other").await;
        hand.click("1", "Italic").await;
        hand.focused("Remove").await;
        let button = labelled(hand.0.upcast_ref(), "Code").unwrap().parent();
        let passed = Rc::new(Cell::new(false));
        let code = passed.clone();
        button
            .unwrap()
            .connect_has_focus_notify(move |_| code.set(true));
        hand.key("space").await;
        hand.focused("Other").await;
        assert!(!passed.get(), "the focus went by way of Code");
        hand.0.close();
    });
}
