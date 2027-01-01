//! `showPopover`, `togglePopover` and `hidePopover` from an action, without a window
//! (LLP 1271.005 D13).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{popover::Edge, Display, Held, Input};
use exact_windows_app::Standard;
use support::*;

const PAGE: &str = r#"component App:
  state said = ""
  state wide = false
  state present = true
  action show:
    showPopover("info", source="far")
  action near:
    showPopover("info", source="near")
  action alone:
    showPopover("info")
  action toggle:
    togglePopover("info", source="near")
  action hide:
    hidePopover("info")
  action grow:
    wide = !wide
  action drop:
    present = false
  action told(e: ToggleEvent):
    said = said + e.oldState + ">" + e.newState + " "
  view:
    column align-items="start":
      scroll height=300 width=380 testId="page":
        if wide:
          box height=30
        button "Show" press=show testId="show" height=30
        row gap=20 align-items="start":
          if present:
            text "Near" id="near" height=20 width=60
          button "Far" id="far" testId="far" height=40 width=60
        box height=600
      row:
        button "Move" press=near testId="move"
        button "Alone" press=alone testId="alone"
        button "Toggle" press=toggle testId="toggle"
        button "Hide" press=hide testId="hide"
        button "Grow" press=grow testId="grow"
        button "Drop" press=drop testId="drop"
      column id="info" popover="manual" toggle=told width=120 height=50 testId="info":
        input aria-label="Name" testId="name"
      text said testId="said"
"#;

fn rect(d: &Display<Standard>, name: &str) -> Option<[i32; 4]> {
    let node = d.host.find(name)?;
    let controls = &d.host.presented()?.controls;
    let r = controls.iter().find(|c| c.node == node)?.rect;
    Some([r.x, r.y, r.w, r.h])
}

/// The left and the top edge of the open panel.
fn corner(d: &Display<Standard>, name: &str) -> Option<(i32, i32)> {
    rect(d, name).map(|[x, y, ..]| (x, y))
}

fn said(d: &Display<Standard>) -> String {
    d.host.text("said").unwrap()
}

fn escape(d: &mut Display<Standard>) {
    send(d, Input::Stroke("Escape", Held::default(), false));
}

#[test]
fn an_action_opens_a_panel_beside_its_source_and_moves_it() {
    let mut d = open(PAGE);
    assert_eq!(rect(&d, "info"), None);
    click(&mut d, "show");
    let far = rect(&d, "far").unwrap();
    assert_eq!(corner(&d, "info"), Some((far[0], far[1] + far[3])));
    assert_eq!(said(&d), "closed>open ");

    // It opens once, and a call without a source leaves it where it is.
    click(&mut d, "show");
    click(&mut d, "alone");
    assert_eq!(corner(&d, "info"), Some((far[0], far[1] + far[3])));

    // Text that nobody can press can be a source too.
    click(&mut d, "move");
    assert_eq!(corner(&d, "info"), Some((0, 50)));
    assert_eq!(said(&d), "closed>open ");

    click(&mut d, "grow");
    assert_eq!(corner(&d, "info"), Some((0, 80)));
    send(&mut d, Input::Wheel(10, 10, 20.));
    show(&mut d);
    assert_eq!(corner(&d, "info"), Some((0, 60)));

    click(&mut d, "hide");
    assert_eq!(rect(&d, "info"), None);
    assert_eq!(said(&d), "closed>open open>closed ");
    click(&mut d, "hide");
    assert_eq!(said(&d), "closed>open open>closed ");
}

#[test]
fn a_toggle_opens_and_closes_a_panel() {
    let mut d = open(PAGE);
    click(&mut d, "toggle");
    assert_eq!(corner(&d, "info"), Some((0, 50)));
    click(&mut d, "toggle");
    assert_eq!(rect(&d, "info"), None);
    assert_eq!(said(&d), "closed>open open>closed ");
}

#[test]
fn a_press_on_the_button_that_opened_a_panel_leaves_it_to_the_action() {
    let source = PAGE.replace("popover=\"manual\"", "popover=\"auto\"");
    for (button, open_after) in [("toggle", false), ("move", true)] {
        let mut d = open(&source);
        click(&mut d, button);
        click(&mut d, button);
        assert_eq!(rect(&d, "info").is_some(), open_after, "{button}");
        let events = if open_after { "" } else { "open>closed " };
        assert_eq!(said(&d), format!("closed>open {events}"), "{button}");
    }
}

#[test]
fn a_press_elsewhere_closes_a_panel_of_an_action() {
    let source = PAGE
        .replace("popover=\"manual\"", "popover=\"auto\"")
        .replace(
            "testId=\"toggle\"",
            "testId=\"toggle\" retainFocus=true aria-keyshortcuts=\"Control+I\"",
        );
    // The source is a button that does nothing with the panel.
    let mut d = open(&source);
    click(&mut d, "show");
    click(&mut d, "far");
    assert_eq!(rect(&d, "info"), None);

    // The button that ran the action keeps the focus where it is.
    click(&mut d, "hide");
    let focus = d.host.focus();
    click(&mut d, "toggle");
    assert_eq!(d.host.focus(), focus);
    assert!(rect(&d, "info").is_some());
    click(&mut d, "toggle");
    assert_eq!(rect(&d, "info"), None);

    // The key of a button opens the panel while another button has the focus.
    let key = || {
        let held = Held {
            control: true,
            ..Held::default()
        };
        Input::Stroke("i", held, false)
    };
    send(&mut d, key());
    assert!(rect(&d, "info").is_some());
    click(&mut d, "hide");
    send(&mut d, key());
    click(&mut d, "toggle");
    assert_eq!(rect(&d, "info"), None);
    send(&mut d, key());
    assert!(rect(&d, "info").is_some());
    let (x, y) = middle(&d, "hide");
    send(&mut d, Input::Down(x, y));
    assert_eq!(rect(&d, "info"), None);
}

/// The panel opens again out of view each time that it closes. The window still has to hear
/// its next input.
#[test]
fn a_panel_that_opens_again_when_it_closes_does_not_hold_the_window() {
    let source = PAGE.replace(
        "e.newState + \" \"\n",
        "e.newState + \" \"\n    if e.newState == \"closed\":\n      showPopover(\"info\", source=\"near\")\n",
    );
    let mut d = open(&source);
    click(&mut d, "move");
    send(&mut d, Input::Wheel(10, 10, 200.));
    assert_eq!(rect(&d, "info"), None);
    send(&mut d, Input::Wheel(10, 10, -200.));
    click(&mut d, "move");
    assert_eq!(corner(&d, "info"), Some((0, 50)));
}

#[test]
fn a_panel_without_a_source_stands_in_the_middle_of_the_window() {
    let mut d = open(PAGE);
    click(&mut d, "alone");
    let middle = |w: u32, h: u32| Some(((w as i32 - 120) / 2, (h as i32 - 50) / 2));
    assert_eq!(corner(&d, "info"), middle(SIZE.0, SIZE.1));
    send(&mut d, Input::Resize((500, 460), 96));
    show(&mut d);
    assert_eq!(corner(&d, "info"), middle(500, 460));
    // A later call gives it a place.
    click(&mut d, "move");
    assert_eq!(corner(&d, "info"), Some((0, 50)));
}

#[test]
fn a_panel_closes_when_its_source_leaves() {
    for leave in ["drop", "wheel"] {
        let mut d = open(PAGE);
        click(&mut d, "move");
        assert!(rect(&d, "info").is_some());
        if leave == "drop" {
            click(&mut d, "drop");
        } else {
            // Without another input.
            send(&mut d, Input::Wheel(10, 10, 200.));
        }
        assert_eq!(rect(&d, "info"), None, "{leave}");
        assert_eq!(said(&d), "closed>open open>closed ", "{leave}");
    }
}

#[test]
fn a_dismissed_panel_returns_the_focus_and_tells_the_app() {
    let source = PAGE.replace("popover=\"manual\"", "popover=\"auto\"");
    for how in ["escape", "outside"] {
        let mut d = open(&source);
        click(&mut d, "show");
        click(&mut d, "name");
        assert_eq!(d.host.focus(), d.host.find("name"));
        match how {
            "escape" => {
                let field = d.forms().active.unwrap().face.field;
                let key = d
                    .targets()
                    .field_key(field, "Escape", Held::default(), false);
                d.deliver(key, |f, _| Ok(f)).unwrap();
            }
            _ => press(&mut d, 390, 390),
        }
        assert_eq!(rect(&d, "info"), None, "{how}");
        // The button that ran the action, not the source of the panel.
        assert_eq!(d.host.focus(), d.host.find("show"), "{how}");
        assert_eq!(said(&d), "closed>open open>closed ", "{how}");
    }
}

#[test]
fn hiding_a_panel_that_moved_returns_the_focus_to_where_it_was() {
    let inside = "        button \"Close\" press=hide testId=\"close\"\n        button \"Here\" press=near testId=\"here\"\n";
    let source = PAGE
        .replace("height=50 testId=\"info\"", "testId=\"info\"")
        .replace("      text said", &format!("{inside}      text said"));
    let mut d = open(&source);
    click(&mut d, "show");
    click(&mut d, "here");
    assert_eq!(corner(&d, "info"), Some((0, 50)));
    assert_eq!(d.host.focus(), d.host.find("here"));
    click(&mut d, "close");
    assert_eq!(rect(&d, "info"), None);
    assert_eq!(d.host.focus(), d.host.find("show"));
}

#[test]
fn a_panel_in_a_dialog_stays_above_it() {
    let source = r##"component App:
  action both:
    showModal("sheet")
    showPopover("info", source="field")
  action info:
    showPopover("info", source="field")
  action outer:
    showPopover("page", source="open")
  view:
    column:
      button "Open" id="open" press=both testId="open"
      dialog id="sheet" aria-label="Sheet" testId="sheet" width=300 height=200 background-color="#ffffff":
        text "Name" id="field" height=20
        button "Info" press=info testId="again"
        button "Page" press=outer testId="outer"
        column id="info" popover="auto" width=100 height=60 background-color="#a10000" testId="info":
          button "Done" testId="done"
      column id="page" popover="auto" testId="page":
        text "Page"
"##;
    let mut d = open(source);
    click(&mut d, "open");
    let [x, y, w, h] = rect(&d, "info").unwrap();
    assert_eq!(pixel(&d, x + w - 5, y + h - 5), 0xa10000);
    // Escape closes the panel first, and then the dialog. The focus stays in the dialog.
    click(&mut d, "done");
    escape(&mut d);
    assert_eq!(rect(&d, "info"), None);
    assert_eq!(d.host.focus(), d.host.find("again"));
    assert!(rect(&d, "again").is_some());
    click(&mut d, "again");
    assert_eq!(rect(&d, "info"), Some([x, y, w, h]));
    escape(&mut d);
    // A panel of the page cannot open over the dialog.
    click(&mut d, "outer");
    assert_eq!(rect(&d, "page"), None);
    escape(&mut d);
    assert_eq!(rect(&d, "again"), None);
}

#[test]
fn an_action_in_a_panel_can_open_another_beside_it() {
    let source = r#"component App:
  action first:
    showPopover("one", source="open")
  action second:
    showPopover("two", source="inside")
  action third:
    showPopover("three", source="open")
  action deep:
    showPopover("one", source="leaf")
  view:
    column align-items="start":
      button "Open" id="open" press=first testId="open"
      column id="one" popover="auto" width=120 testId="one":
        button "Two" id="inside" press=second testId="second"
        button "Three" press=third testId="third"
      column id="two" popover="auto" width=120 testId="two":
        button "Leaf" id="leaf" press=deep testId="leaf"
      column id="three" popover="auto" width=120 testId="three":
        text "Three"
"#;
    let mut d = open(source);
    let shown = |d: &Display<Standard>| ["one", "two", "three"].map(|id| rect(d, id).is_some());
    click(&mut d, "open");
    click(&mut d, "second");
    assert_eq!(shown(&d), [true, true, false]);
    // A panel cannot stand beside a part of itself or of a panel that it opened.
    click(&mut d, "leaf");
    assert_eq!(shown(&d), [true, true, false]);
    escape(&mut d);
    assert_eq!(shown(&d), [true, false, false]);
    // An automatic panel beside the page closes the one that it does not belong to.
    click(&mut d, "third");
    assert_eq!(shown(&d), [false, false, true]);
    assert_eq!(d.host.focus(), d.host.find("open"));
}

#[test]
fn an_action_opens_a_menu_of_the_system() {
    let source = r#"component App:
  state said = ""
  action show:
    showPopover("menu", source="label")
  action alone:
    showPopover("menu")
  action told(e: ToggleEvent):
    said = said + e.newState + " "
  action save:
    said = said + "saved "
  view:
    column align-items="start":
      button "Show" press=show testId="show" height=30
      text "Report" id="label" height=20 width=60
      button "Alone" press=alone testId="alone"
      column id="menu" popover="auto" role="menu" toggle=told:
        button "Save" press=save
      text said testId="said"
"#;
    let mut d = open(source);
    click(&mut d, "show");
    let menu = d.popover().unwrap();
    assert_eq!(
        (menu.across, menu.down),
        ((0, Edge::Near), (50, Edge::Near))
    );
    let row = menu.menu.rows[0].as_ref().unwrap();
    let picked = Some((row.node, row.generation));
    d.host.close_menu(menu.menu.serial, picked).unwrap();
    show(&mut d);
    assert_eq!(said(&d), "open saved closed ");
    assert_eq!(d.popover(), None);

    click(&mut d, "alone");
    let menu = d.popover().unwrap();
    let middle = ((200, Edge::Middle), (200, Edge::Middle));
    assert_eq!((menu.across, menu.down), middle);
    assert_eq!(menu.beside, None);

    // A minimized window shows no menu.
    assert_eq!(d.settle_popover(true).unwrap(), None);
    assert_eq!(said(&d), "open saved closed open closed ");

    // Without a source it stands at the box that it names itself.
    let source = source
        .replace("id=\"label\"", "id=\"label\" anchor-name=\"--label\"")
        .replace("role=\"menu\"", "role=\"menu\" position-anchor=\"--label\"");
    let mut d = open(&source);
    click(&mut d, "alone");
    let menu = d.popover().unwrap();
    assert_eq!(
        (menu.across, menu.down),
        ((0, Edge::Near), (50, Edge::Near))
    );
}

#[test]
fn a_command_names_an_element_by_its_id_alone() {
    let source = PAGE
        .replace("testId=\"show\"", "testId=\"info\"")
        .replace(
            "id=\"info\" popover=\"manual\"",
            "id=\"info\" popover=\"auto\"",
        )
        .replace(
            "width=120 height=50 testId=\"info\"",
            "width=120 height=50 testId=\"panel\"",
        )
        .replace("testId=\"page\"", "testId=\"near\"");
    let mut d = open(&source);
    click(&mut d, "move");
    assert_eq!(corner(&d, "panel"), Some((0, 50)));
    click(&mut d, "hide");
    assert_eq!(rect(&d, "panel"), None);
}

/// A page under the open one and a page under a dialog stay mounted with popovers of the same id.
#[test]
fn a_command_opens_the_popover_of_the_screen_in_front() {
    let dialog = r##"component App:
  action sheet:
    showModal("sheet")
  action show:
    showPopover("info", source="here")
  view:
    column:
      button "Open" id="here" press=sheet testId="open"
      column id="info" popover="auto" testId="behind":
        text "Behind"
      dialog id="sheet" aria-label="Sheet" width=300 height=200:
        button "Info" id="here" press=show testId="show"
        column id="info" popover="auto" testId="front":
          text "Front"
"##;
    let route = r##"routes nav:
  home "/" Home:
    edit "/edit" Edit
component App:
  view:
    column width="100%" height="100%":
      outlet
component Home:
  action edit:
    nav = push(nav, "/edit")
  view:
    column width="100%" height="100%":
      button "Edit" id="here" press=edit testId="open"
      column id="info" popover="auto" testId="behind":
        text "Behind"
component Edit:
  action show:
    showPopover("info", source="here")
  view:
    column width="100%" height="100%":
      button "Info" id="here" press=show testId="show"
      column id="info" popover="auto" testId="front":
        text "Front"
"##;
    // The order in which the display finds its elements differs from run to run.
    for source in [dialog, route].repeat(6) {
        let mut d = open(source);
        click(&mut d, "open");
        click(&mut d, "show");
        assert!(rect(&d, "front").is_some(), "{source}");
        assert!(rect(&d, "behind").is_none());
    }
}

#[test]
fn escape_closes_a_panel_and_tells_the_app_in_one_frame() {
    let mut d = open(&PAGE.replace("popover=\"manual\"", "popover=\"auto\""));
    click(&mut d, "show");
    let key = d
        .targets()
        .capture(Input::Stroke("Escape", Held::default(), false));
    let mut frames = 0;
    let shown = d.deliver(key, |frame, _| {
        frames += 1;
        Ok(frame)
    });
    assert!(shown.unwrap());
    assert_eq!(said(&d), "closed>open open>closed ");
    assert_eq!(frames, 1);
}

#[test]
fn a_menu_whose_own_box_is_gone_does_not_open() {
    let source = r#"component App:
  state present = true
  action show:
    showPopover("menu")
  action drop:
    present = false
  view:
    column align-items="start":
      button "Show" press=show testId="show"
      button "Drop" press=drop testId="drop"
      if present:
        text "Report" anchor-name="--label" height=20 width=60
      column id="menu" popover="auto" role="menu" position-anchor="--label":
        button "Save" press=drop
"#;
    let mut d = open(source);
    click(&mut d, "show");
    assert!(d.popover().is_some());
    click(&mut d, "drop");
    assert_eq!(d.settle_popover(false).unwrap(), None);
    click(&mut d, "show");
    assert_eq!(d.settle_popover(false).unwrap(), None);
}

/// The panel closes after a frame that kept no place of the text.
#[test]
fn a_menu_opens_beside_a_text_after_the_page_scrolled() {
    let source = PAGE
        .replace(
            "e.newState + \" \"\n",
            "e.newState + \" \"\n    if e.newState == \"closed\":\n      showPopover(\"menu\", source=\"label\")\n",
        )
        .replace(
            "      text said",
            "      column id=\"menu\" popover=\"auto\" role=\"menu\":\n        button \"Save\" press=hide\n      text \"Label\" id=\"label\"\n      text said",
        );
    let mut d = open(&source);
    click(&mut d, "move");
    send(&mut d, Input::Wheel(10, 10, 200.));
    assert!(d.settle_popover(false).unwrap().is_some());
}

/// A `dialog` with `popover` sends `toggle` whichever command opens it. Chromium gives each of
/// these orders, with `close` before or after `toggle` as its two tasks fall.
#[test]
fn a_dialog_with_popover_tells_the_app_when_it_opens_and_closes() {
    let source = r##"component App:
  state said = ""
  action told(e: ToggleEvent):
    said = said + "one:" + e.newState + " "
  action told2(e: ToggleEvent):
    said = said + "two:" + e.newState + " "
  action closed:
    said = said + "close "
  action modal:
    showModal("one")
    showModal("one")
  action panel:
    showPopover("one")
  action shut:
    close("one")
  action hide:
    hidePopover("one")
  action flash:
    showModal("one")
    close("one")
  action both:
    showModal("two")
    showModal("one")
  action swap:
    close("one")
    showModal("two")
  action neither:
    close("two")
    close("one")
  view:
    column:
      button "Modal" press=modal testId="modal"
      button "Panel" press=panel testId="panel"
      button "Flash" press=flash testId="flash"
      button "Both" press=both testId="both"
      text said testId="said"
      dialog id="two" popover="auto" aria-label="Two" toggle=told2 testId="two":
        button "None" press=neither testId="none2"
      dialog id="one" popover="auto" aria-label="One" toggle=told close=closed testId="one":
        button "Shut" press=shut testId="shut"
        button "Hide" press=hide testId="hide"
        button "Swap" press=swap testId="swap"
        button "None" press=neither testId="none"
"##;
    for (presses, expected) in [
        (&["modal", "shut"][..], "one:open close one:closed "),
        (&["modal", "Escape"], "one:open close one:closed "),
        (&["panel", "hide"], "one:open one:closed "),
        (&["panel", "Escape"], "one:open one:closed "),
        // It opens and closes before the app hears of it.
        (&["flash"], "close "),
        // The order of the commands.
        (&["both"], "two:open one:open "),
        (
            &["both", "none"],
            "two:open one:open close two:closed one:closed ",
        ),
        (&["modal", "swap"], "one:open close one:closed two:open "),
    ] {
        let mut d = open(source);
        for &name in presses {
            match name {
                "Escape" => escape(&mut d),
                _ => click(&mut d, name),
            }
        }
        assert_eq!(said(&d), expected, "{presses:?}");
    }
}

/// `PAGE` with a source of 60 by 20 at (0, 30), and a rectangle in it that the app computes.
fn part_page() -> String {
    PAGE.replace(
        "  action show:",
        "  state x = 10\n  state w = 8\n  action aim(nx: number, nw: number):\n    x = nx\n    w = nw\n  action part:\n    showPopover(\"info\", source=\"near\", sourceRect=DOMRect(x=x, y=5, width=w, height=6))\n  action flip:\n    togglePopover(\"info\", source=\"near\", sourceRect=DOMRect(x=x, y=5, width=w, height=6))\n  action show:",
    )
    .replace(
        "      row:\n        button \"Move\"",
        "      row:\n        button \"Part\" press=part testId=\"part\"\n        button \"Flip\" press=flip testId=\"flip\"\n        button \"Right\" press=aim(30, 8) testId=\"right\"\n      row:\n        button \"Wide\" press=aim(50, 90) testId=\"wide\"\n        button \"Out\" press=aim(61, 8) testId=\"out\"\n        button \"Flat\" press=aim(10, 0) testId=\"flat\"\n      row:\n        button \"Move\"",
    )
}

#[test]
fn a_panel_stands_at_a_rectangle_in_its_source() {
    let mut d = open(&part_page());
    click(&mut d, "part");
    assert_eq!(corner(&d, "info"), Some((10, 41)));
    // The rectangle counts from the source, so it moves with it.
    click(&mut d, "grow");
    assert_eq!(corner(&d, "info"), Some((10, 71)));
    send(&mut d, Input::Wheel(10, 10, 30.));
    show(&mut d);
    assert_eq!(corner(&d, "info"), Some((10, 41)));

    // Another rectangle moves the panel and tells the app nothing.
    click(&mut d, "right");
    click(&mut d, "part");
    assert_eq!(corner(&d, "info"), Some((30, 41)));
    // One that is outside the source or empty leaves it where it is.
    for bad in ["out", "flat"] {
        click(&mut d, bad);
        click(&mut d, "part");
        assert_eq!(corner(&d, "info"), Some((30, 41)), "{bad}");
    }
    // The whole source again.
    click(&mut d, "move");
    assert_eq!(corner(&d, "info"), Some((0, 50)));
    assert_eq!(said(&d), "closed>open ");
}

#[test]
fn a_toggle_takes_a_rectangle_and_a_wrong_one_opens_nothing() {
    let mut d = open(&part_page());
    for bad in ["out", "flat"] {
        click(&mut d, bad);
        click(&mut d, "flip");
        click(&mut d, "part");
        assert_eq!(rect(&d, "info"), None, "{bad}");
    }
    click(&mut d, "right");
    click(&mut d, "flip");
    assert_eq!(corner(&d, "info"), Some((30, 41)));
    // A rectangle does not matter to what closes.
    click(&mut d, "out");
    click(&mut d, "flip");
    assert_eq!(rect(&d, "info"), None);
    assert_eq!(said(&d), "closed>open open>closed ");
}

#[test]
fn a_rectangle_ends_at_its_source() {
    let source = part_page().replace("id=\"info\"", "id=\"info\" position-area=\"bottom\"");
    let mut d = open(&source);
    click(&mut d, "wide");
    click(&mut d, "part");
    // Centred under the last 10 units of the source, and kept in the window.
    assert_eq!(corner(&d, "info"), Some((0, 41)));
    let source = source.replace("width=120 height=50", "width=4 height=50");
    let mut d = open(&source);
    click(&mut d, "wide");
    click(&mut d, "part");
    assert_eq!(corner(&d, "info"), Some((53, 41)));
}

/// The rectangle scrolls away while the rest of a tall source still shows.
#[test]
fn a_panel_stays_while_a_part_of_its_source_shows() {
    let source = part_page().replace("id=\"near\" height=20", "id=\"near\" height=200");
    let mut d = open(&source);
    click(&mut d, "part");
    assert_eq!(corner(&d, "info"), Some((10, 41)));
    send(&mut d, Input::Wheel(10, 10, 30.));
    show(&mut d);
    assert_eq!(corner(&d, "info"), Some((10, 11)));
    send(&mut d, Input::Wheel(10, 10, 50.));
    show(&mut d);
    assert_eq!(corner(&d, "info"), Some((10, 11)));
    // It opens only at a rectangle that shows.
    click(&mut d, "hide");
    click(&mut d, "part");
    assert_eq!(rect(&d, "info"), None);
    send(&mut d, Input::Wheel(10, 10, -50.));
    click(&mut d, "part");
    assert_eq!(corner(&d, "info"), Some((10, 11)));
    send(&mut d, Input::Wheel(10, 10, 250.));
    show(&mut d);
    assert_eq!(rect(&d, "info"), None);
}

#[test]
fn a_system_menu_stands_at_a_rectangle_in_its_source() {
    let source = part_page()
        .replace("popover=\"manual\"", "popover=\"auto\" role=\"menu\"")
        .replace(
            "        input aria-label=\"Name\" testId=\"name\"",
            "        button \"Copy\"",
        );
    let mut d = open(&source);
    click(&mut d, "part");
    let shown = d.popover().unwrap();
    assert_eq!(
        (shown.across, shown.down),
        ((10, Edge::Near), (41, Edge::Near))
    );
}

/// The action names the button that already opened the panel.
#[test]
fn a_rectangle_in_the_button_that_opened_a_panel_moves_it() {
    let source = part_page().replace(
        "text \"Near\" id=\"near\"",
        "button \"Near\" popovertarget=\"info\" testId=\"near\" id=\"near\"",
    );
    let mut d = open(&source);
    click(&mut d, "near");
    assert_eq!(corner(&d, "info"), Some((0, 50)));
    click(&mut d, "part");
    assert_eq!(corner(&d, "info"), Some((10, 41)));
    // The page changes around the open panel.
    click(&mut d, "grow");
    assert_eq!(corner(&d, "info"), Some((10, 71)));
    click(&mut d, "near");
    assert_eq!(rect(&d, "info"), None);
    assert_eq!(said(&d), "closed>open open>closed ");
}

/// A source 200 tall whose upper end, with the rectangle in it, is scrolled away.
fn scrolled(source: &str) -> Display<Standard> {
    let source = source.replace("id=\"near\" height=20", "id=\"near\" height=200");
    let mut d = open(&source);
    send(&mut d, Input::Wheel(10, 10, 80.));
    show(&mut d);
    d
}

fn menu_page() -> String {
    part_page()
        .replace("popover=\"manual\"", "popover=\"auto\" role=\"menu\"")
        .replace(
            "        input aria-label=\"Name\" testId=\"name\"",
            "        button \"Copy\"",
        )
}

#[test]
fn a_rectangle_that_is_scrolled_away_opens_nothing() {
    for source in [part_page(), menu_page()] {
        let mut d = scrolled(&source);
        for command in ["part", "flip"] {
            click(&mut d, command);
            assert_eq!(d.settle_popover(false).unwrap(), None);
            assert_eq!(rect(&d, "info"), None, "{command}");
            assert_eq!(d.host.text("said"), None, "{command}");
        }
        send(&mut d, Input::Wheel(10, 10, -50.));
        click(&mut d, "part");
        assert_eq!(said(&d), "closed>open ");
    }
}

/// A sticky box shows at the top of its port while its own place in the page is scrolled away.
#[test]
fn a_rectangle_in_a_sticky_source_shows() {
    let source = part_page().replace(
        "        row gap=20 align-items=\"start\":",
        "        row gap=20 align-items=\"start\" position=\"sticky\" top=0:",
    );
    let mut d = open(&source);
    send(&mut d, Input::Wheel(10, 10, 80.));
    show(&mut d);
    click(&mut d, "part");
    assert_eq!(corner(&d, "info"), Some((10, 11)));
    assert_eq!(said(&d), "closed>open ");
}

#[test]
fn an_open_panel_stays_when_its_next_rectangle_is_scrolled_away() {
    let source = part_page()
        .replace(
            "  action show:",
            "  action low:\n    showPopover(\"info\", source=\"near\", sourceRect=DOMRect(x=20, y=100, width=8, height=6))\n  action other:\n    showPopover(\"info\", source=\"far\", sourceRect=DOMRect(x=5, y=5, width=8, height=6))\n  action show:",
        )
        .replace("id=\"far\" testId=\"far\" height=40", "id=\"far\" testId=\"far\" height=200")
        .replace(
            "        button \"Move\"",
            "        button \"Low\" press=low testId=\"low\"\n        button \"Other\" press=other testId=\"other\"\n        button \"Move\"",
        );
    let mut d = scrolled(&source);
    click(&mut d, "low");
    assert_eq!(corner(&d, "info"), Some((20, 56)));
    for hidden in ["part", "other"] {
        click(&mut d, hidden);
        assert_eq!(corner(&d, "info"), Some((20, 56)), "{hidden}");
        // It still follows the rectangle that it stands at.
        send(&mut d, Input::Wheel(10, 10, -80.));
        show(&mut d);
        assert_eq!(corner(&d, "info"), Some((20, 136)), "{hidden}");
        send(&mut d, Input::Wheel(10, 10, 80.));
        show(&mut d);
    }
    assert_eq!(said(&d), "closed>open ");
}

#[test]
fn a_rectangle_smaller_than_a_pixel_has_a_place() {
    let mut d = open(&part_page().replace("aim(30, 8)", "aim(30.1, 0.2)"));
    click(&mut d, "right");
    click(&mut d, "part");
    assert_eq!(corner(&d, "info"), Some((30, 41)));
    assert_eq!(said(&d), "closed>open ");
}

#[test]
fn a_system_menu_follows_its_rectangle_and_closes_without_it() {
    let source = menu_page().replace("id=\"near\" height=20", "id=\"near\" height=200");
    let mut d = open(&source);
    click(&mut d, "part");
    let first = d.settle_popover(false).unwrap().unwrap();
    assert_eq!((first.across.0, first.down.0), (10, 41));
    // The same opening moves, so the window puts its menu up again.
    send(&mut d, Input::Wheel(10, 10, 20.));
    show(&mut d);
    let moved = d.settle_popover(false).unwrap().unwrap();
    assert_eq!((moved.across.0, moved.down.0), (10, 21));
    assert!(moved.resumes(&first, true));
    send(&mut d, Input::Wheel(10, 10, 60.));
    show(&mut d);
    assert_eq!(d.settle_popover(false).unwrap(), None);
    assert_eq!(said(&d), "closed>open open>closed ");
}

#[test]
fn another_rectangle_moves_an_open_system_menu() {
    let call = "sourceRect=DOMRect(x=x, y=5, width=w, height=6))\n";
    let source = menu_page().replacen(call, &format!("{call}    x = 30\n"), 1);
    let mut d = open(&source);
    click(&mut d, "part");
    let first = d.settle_popover(false).unwrap().unwrap();
    click(&mut d, "part");
    let moved = d.settle_popover(false).unwrap().unwrap();
    assert_eq!((first.across.0, moved.across.0), (10, 30));
    assert!(moved.resumes(&first, true));
    assert_eq!(said(&d), "closed>open ");
}

/// A button's `command` opens and closes the dialog, with a menu's role too.
#[test]
fn a_dialog_tells_the_app_when_its_buttons_open_and_close_it() {
    let source = r##"component App:
  state said = ""
  action told(e: ToggleEvent):
    said = said + e.oldState + ">" + e.newState + " "
  action closed:
    said = said + "close "
  view:
    column:
      button "Ask" commandfor="one" command="show-modal" testId="ask"
      text said testId="said"
      dialog id="one" popover="auto" aria-label="One" closedby="any" toggle=told close=closed testId="one":
        button "Close" commandfor="one" command="close" testId="close"
        button "Request" commandfor="one" command="request-close" testId="request"
"##;
    for source in [
        source.to_owned(),
        source.replace("popover=\"auto\"", "popover=\"auto\" role=\"menu\""),
    ] {
        for way in ["close", "request", "outside", "Escape"] {
            let mut d = open(&source);
            click(&mut d, "ask");
            assert_eq!(said(&d), "closed>open ", "{way}");
            match way {
                "Escape" => escape(&mut d),
                "outside" => press(&mut d, 399, 399),
                _ => click(&mut d, way),
            }
            assert_eq!(said(&d), "closed>open close open>closed ", "{way}");
        }
    }
}

/// A command that changes nothing does not count.
#[test]
fn toggles_follow_the_commands_that_did_something() {
    let source = r##"component App:
  state said = ""
  action tell(name: string, e: ToggleEvent):
    said = said + name + ":" + e.newState + " "
  action repeat:
    showModal("two")
    showModal("one")
    showModal("two")
  action again:
    showModal("two")
    close("two")
    showModal("one")
    showModal("two")
  action shut:
    close("one")
    close("two")
    close("one")
  view:
    column:
      button "Repeat" press=repeat testId="repeat"
      button "Again" press=again testId="again"
      text said testId="said"
      dialog id="one" popover="auto" aria-label="One" toggle=tell("one") testId="one":
        text "One"
      dialog id="two" popover="auto" aria-label="Two" toggle=tell("two") testId="two":
        button "Shut" press=shut testId="shut"
"##;
    for (first, opened) in [
        ("repeat", "two:open one:open "),
        ("again", "one:open two:open "),
    ] {
        let mut d = open(source);
        click(&mut d, first);
        assert_eq!(said(&d), opened, "{first}");
        click(&mut d, "shut");
        assert_eq!(
            said(&d),
            format!("{opened}one:closed two:closed "),
            "{first}"
        );
    }
}

/// The `press` of a button runs before its `command`, and each dialog hears of its own change.
#[test]
fn a_button_with_an_action_and_a_command_reports_both_in_order() {
    let mut d = open(
        r##"component App:
  state said = ""
  action tell(name: string, e: ToggleEvent):
    said = said + name + ":" + e.newState + " "
  action both:
    showModal("two")
    showModal("one")
  action shut:
    close("two")
  view:
    column:
      button "Both" press=both testId="both"
      text said testId="said"
      dialog id="two" popover="auto" aria-label="Two" toggle=tell("two"):
        text "Two"
      dialog id="one" popover="auto" aria-label="One" toggle=tell("one"):
        button "Shut" press=shut commandfor="one" command="close" testId="shut"
"##,
    );
    click(&mut d, "both");
    click(&mut d, "shut");
    assert_eq!(said(&d), "two:open one:open two:closed one:closed ");
}

/// Only what a command did counts: a rectangle outside the source opens nothing, and a popover
/// that closes because another popover or a dialog opens does so then. Chromium gives these orders.
#[test]
fn toggles_follow_what_each_popover_command_did() {
    let source = r##"component App:
  state said = ""
  action tell(name: string, e: ToggleEvent):
    said = said + name + ":" + e.newState + " "
  action late:
    showPopover("one", source="near", sourceRect=DOMRect(x=90, y=0, width=5, height=5))
    showPopover("two")
    showPopover("one", source="near", sourceRect=DOMRect(x=1, y=1, width=5, height=5))
  action first:
    showPopover("a")
  action replace:
    showPopover("two")
    showPopover("b")
  action ask:
    showModal("c")
  action flip:
    togglePopover("two")
    togglePopover("one")
    togglePopover("two")
    togglePopover("two")
  view:
    column align-items="start":
      text "Near" id="near" height=20 width=60
      button "Late" press=late testId="late"
      button "First" press=first testId="first"
      button "Flip" press=flip testId="flip"
      text said testId="said"
      column id="one" popover="manual" toggle=tell("one"):
        text "One"
      column id="two" popover="manual" toggle=tell("two"):
        text "Two"
      column id="a" popover="auto" toggle=tell("a"):
        button "Replace" press=replace testId="replace"
        button "Ask" press=ask testId="ask"
        button "Command" commandfor="c" command="show-modal" testId="command"
      column id="b" popover="auto" toggle=tell("b"):
        text "B"
      dialog id="c" popover="auto" aria-label="C" toggle=tell("c"):
        text "C"
"##;
    for (presses, expected) in [
        (&["late"][..], "two:open one:open "),
        (&["first", "replace"], "a:open two:open a:closed b:open "),
        (&["first", "ask"], "a:open c:open a:closed "),
        (&["first", "command"], "a:open c:open a:closed "),
        (&["flip"], "one:open two:open "),
    ] {
        let mut d = open(source);
        for name in presses {
            let node = d.host.find(name).unwrap();
            d.host.press(node).unwrap();
            show(&mut d);
        }
        assert_eq!(said(&d), expected, "{presses:?}");
    }
}

/// The commands of a `toggle` action wait for the frame that shows the popover.
#[test]
fn toggles_follow_the_commands_of_a_toggle_action() {
    let source = r##"component App:
  state said = ""
  action tell(name: string, e: ToggleEvent):
    said = said + name + ":" + e.newState + " "
  action show:
    said = "show "
    showPopover("one")
  action more(e: ToggleEvent):
    said = said + "one:" + e.newState + " "
    if e.newState == "open":
      showModal("ask")
      showPopover("two")
  view:
    column:
      button "Show" press=show testId="show"
      text said testId="said"
      column id="one" popover="manual" toggle=more:
        text "One"
      dialog id="ask" popover="auto" aria-label="Ask" toggle=tell("ask"):
        text "Ask"
        column id="two" popover="manual" toggle=tell("two"):
          text "Two"
"##;
    let mut d = open(source);
    click(&mut d, "show");
    assert_eq!(said(&d), "show one:open ask:open one:closed two:open ");
}

/// A `close` action that opens a popover runs after its dialog closed.
#[test]
fn a_popover_of_a_close_action_reports_after_the_dialog() {
    let source = r##"component App:
  state said = ""
  action tell(name: string, e: ToggleEvent):
    said = said + name + ":" + e.newState + " "
  action next:
    showPopover("two")
  view:
    column:
      button "Ask" commandfor="one" command="show-modal" testId="ask"
      text said testId="said"
      column id="two" popover="manual" toggle=tell("two"):
        text "Two"
      dialog id="one" popover="auto" aria-label="One" toggle=tell("one") close=next:
        button "Close" commandfor="one" command="close" testId="close"
"##;
    let mut d = open(source);
    click(&mut d, "ask");
    click(&mut d, "close");
    assert_eq!(said(&d), "one:open one:closed two:open ");
}

/// A box that can move, but stands where the layout puts it, is clipped like any other.
#[test]
fn a_rectangle_that_is_scrolled_away_in_a_box_with_a_transition_opens_nothing() {
    for (from, to) in [
        (
            "height=20 width=60",
            "height=20 width=60 transition=\"translate 1s\"",
        ),
        (
            "row gap=20 align-items=\"start\"",
            "row gap=20 align-items=\"start\" transition=\"opacity 1s\"",
        ),
    ] {
        let source = part_page().replacen(from, to, 1);
        assert_ne!(source, part_page());
        let mut d = scrolled(&source);
        click(&mut d, "part");
        assert_eq!(rect(&d, "info"), None, "{to}");
        assert_eq!(d.host.text("said"), None, "{to}");
    }
}

/// The place in the layout is scrolled away, and the box is drawn 60 lower.
#[test]
fn a_rectangle_in_a_translated_source_shows() {
    let row = "row gap=20 align-items=\"start\"";
    let source = part_page().replace(
        row,
        &format!("{row} translate=\"0px 60px\" transition=\"translate 1s\""),
    );
    let mut d = open(&source);
    send(&mut d, Input::Wheel(10, 10, 60.));
    show(&mut d);
    click(&mut d, "part");
    assert_eq!(corner(&d, "info"), Some((10, 41)));
    assert_eq!(said(&d), "closed>open ");
}

/// A sticky box leaves with the box around it.
#[test]
fn a_rectangle_in_a_sticky_source_that_left_opens_nothing() {
    let row = "        row gap=20 align-items=\"start\":\n          if present:\n            text \"Near\" id=\"near\" height=20 width=60\n          button \"Far\" id=\"far\" testId=\"far\" height=40 width=60\n";
    let inner = row
        .replace("\n  ", "\n    ")
        .replacen(
            "        row",
            "        column height=100:\n          row",
            1,
        )
        .replace("\"start\":", "\"start\" position=\"sticky\" top=0:");
    let source = part_page().replace(row, &inner);
    for (by, open_at) in [(60., Some((10, 11))), (200., None)] {
        let mut d = open(&source);
        send(&mut d, Input::Wheel(10, 10, by));
        show(&mut d);
        click(&mut d, "part");
        assert_eq!(corner(&d, "info"), open_at, "{by}");
        assert_eq!(d.host.text("said").is_some(), open_at.is_some(), "{by}");
    }
}

/// The page scrolls after the command and before the next frame.
#[test]
fn a_panel_keeps_only_its_last_place() {
    let source = part_page().replace("id=\"near\" height=20", "id=\"near\" height=200");
    for whole in [false, true] {
        let mut d = open(&source);
        click(&mut d, "part");
        assert_eq!(corner(&d, "info"), Some((10, 41)));
        if whole {
            click(&mut d, "move");
            assert_eq!(corner(&d, "info"), Some((0, 230)));
        }
        click(&mut d, "right");
        let part = d.host.find("part").unwrap();
        d.host.press(part).unwrap();
        send(&mut d, Input::Wheel(10, 10, 80.));
        show(&mut d);
        let place = corner(&d, "info");
        assert_eq!(place, (!whole).then_some((10, 41)), "{whole}");
    }
}

/// The page starts beside the sidebar, which hides as much at its other end.
#[cfg(feature = "custom-sidebar")]
#[test]
fn a_rectangle_beyond_a_page_with_a_sidebar_opens_nothing() {
    let source = r##"component App:
  state said = ""
  action told(e: ToggleEvent):
    said = said + e.newState + " "
  action inside:
    showPopover("info", source="aside", sourceRect=DOMRect(x=1, y=1, width=5, height=5))
  action beyond:
    showPopover("info", source="far", sourceRect=DOMRect(x=1, y=1, width=5, height=5))
  view:
    row:
      aside toolbarPlacement="sidebar" aria-label="Sidebar" width=180:
        text "Aside" id="aside" height=20 width=60 margin-left=150
      column width="100%":
        button "Inside" press=inside testId="inside"
        button "Beyond" press=beyond testId="beyond"
        text said testId="said"
        row width=340:
          box width=270 height=20 flex-shrink=0
          text "Far" id="far" width=60 height=20 flex-shrink=0
        column id="info" popover="manual" toggle=told width=40:
          text "Info"
"##;
    for (name, expected) in [("beyond", None), ("inside", Some("open "))] {
        let mut d = open(source);
        let pane = exact_linux::paint::SidebarHost {
            width: 300,
            ..Default::default()
        };
        d.host.set_custom_sidebar(Some(pane)).unwrap();
        show(&mut d);
        click(&mut d, name);
        assert_eq!(d.host.text("said").as_deref(), expected, "{name}");
    }
}

/// The cases that a GTK window and Chromium run too. Windows takes `show` for a menu alone, and no
/// `toggle`.
#[test]
fn a_button_toggles_a_popover_that_another_opened() {
    let source = include_str!("../../../linux/tests/popover-buttons/app.contract");
    let cases = include_str!("../../../linux/tests/popover-buttons/cases.tsv");
    let mut ran = 0;
    for case in cases.lines().filter(|line| !line.starts_with('#')) {
        let [kinds, presses, heard] = case.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{case}");
        };
        for kind in kinds.split(' ') {
            let other: &[_] = match kind {
                "menu" => &["Toggle"],
                _ => &["Show", "Toggle"],
            };
            if presses.split(' ').any(|name| other.contains(&name)) {
                continue;
            }
            let lines = source.lines().filter(|line| {
                let named = |name| line.contains(&format!("button \"{name}\""));
                !other.iter().any(named)
            });
            let source = lines.collect::<Vec<_>>().join("\n");
            let source = match kind {
                "menu" => source
                    .replace("popover=\"auto\"", "popover=\"auto\" role=\"menu\"")
                    .replace("\"Inner\" popovertarget=\"card\"", "\"Inner\""),
                kind => source.replace("\"auto\"", &format!("\"{kind}\"")),
            };
            let mut d = open(&source);
            let mut told = String::new();
            for (name, event) in presses.split(' ').zip(heard.split(' ')) {
                press_past_menu(&mut d, name);
                match (event, name) {
                    // The menu of the system closed before the button opened it again.
                    ("-", "Show") => told.push_str(" closed open"),
                    ("-", _) => {}
                    _ => told = format!("{told} {event}"),
                }
                let said = said(&d);
                assert_eq!(said, format!("Said{told}"), "{kind}: {presses}, {name}");
                // The button keeps the focus. Only a closing from inside moves it.
                if name != "Inner" {
                    let button = d.host.find(name);
                    assert_eq!(d.host.focus(), button, "{kind}: {presses}, {name}");
                }
                // Each button that can open it says whether it is open.
                let open = told.ends_with("open");
                for button in ["First", "Second", "Show"] {
                    if other.contains(&button) {
                        continue;
                    }
                    let button = d.host.find(button).unwrap();
                    assert_eq!(
                        d.host.unfolds(button),
                        Some(open),
                        "{kind}: {presses}, {name}"
                    );
                }
            }
            ran += 1;
        }
    }
    assert!(ran > 20, "{ran}");
}

/// Press a button of the page. A press outside an open system menu closes the menu. Where
/// `reopens` says so, the window drops that press and only gives the button the focus.
fn press_past_menu(d: &mut Display<Standard>, name: &str) {
    let (x, y) = middle(d, name);
    let menu = d.popover();
    let button = menu.as_ref().and_then(|menu| menu.reopens(x, y));
    if let Some(button) = button {
        d.host.focus_by_press(button);
    }
    if let Some(menu) = menu {
        d.host.close_menu(menu.menu.serial, None).unwrap();
        show(d);
    }
    if button.is_none() {
        press(d, x, y);
    }
}

/// The build cannot read a computed name, so the window refuses what the build refuses by name.
#[test]
fn a_computed_name_opens_no_hint() {
    let source = r#"component App:
  action show(name: string):
    showPopover(name)
  view:
    column align-items="start":
      button "Help" interestfor="tip"
      for name in ["panel", "menu", "tip"] key=name:
        button name press=show(name) testId=`ask-${name}`
      column id="panel" popover="auto":
        text "Panel"
      column id="menu" popover="auto" role="menu":
        button "Act"
      text "Tip" id="tip" ATTRIBUTES
"#;
    for hint in [
        r#"popover="hint""#,
        r#"popover="hint" role="tooltip""#,
        r#"popover="manual" role="tooltip""#,
    ] {
        for (name, opens) in [("panel", true), ("menu", true), ("tip", false)] {
            let mut d = open(&source.replace("ATTRIBUTES", hint));
            click(&mut d, &format!("ask-{name}"));
            let shown = d.host.view().menus.is_some_and(|m| !m.stack.is_empty());
            assert_eq!(shown, opens, "{hint}: {name}");
        }
    }
}
