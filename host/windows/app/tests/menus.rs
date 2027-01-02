//! The menu that a button of the page opens, without a window (LLP 1271.005 D13).
#![cfg(feature = "standard")]
mod support;
use exact_scene::state;
use exact_windows::{
    popover::{Edge, Shown},
    tree::{Action, Id, Kind, Watch},
    Display, Held, Input,
};
use exact_windows_app::Standard;
use support::*;

const PAGE: &str = r##"component App:
  state result = "ready"
  state saves = 0
  state asks = 0
  state locked = false
  state low = true
  state field = true
  action save:
    saves = saves + 1
    result = "saved"
  action lock:
    locked = !locked
  action pin:
    result = "pinned"
  action ask:
    if asks == 1:
      preventDefault()
    asks = asks + 1
  action drop:
    field = false
  view:
    column gap=12 padding=20 align-items="start":
      if field:
        row anchor-name="--field" gap=8 width=300 height=60:
          text "Report.pdf"
      button "Actions" testId="open" popovertarget="actions" press=ask width=90 height=30
      column id="actions" popover="auto" role="menu" position-anchor="--field":
        button "Save" press=save popovertarget="actions" popovertargetaction="hide" disabled=locked
        hr
        button "Pin" press=pin aria-checked=low
      button "Lock" press=lock testId="lock"
      button "Drop" press=drop testId="drop"
      text `${result} ${saves}` testId="said"
"##;

fn rows(menu: &Shown) -> Vec<String> {
    let row = |row: &Option<exact_windows::status::Row>| match row {
        None => "-".into(),
        Some(r) => format!(
            "{}{}{}",
            if r.checked { "*" } else { "" },
            r.name,
            if r.enabled { "" } else { " off" }
        ),
    };
    menu.menu.rows.iter().map(row).collect()
}

/// The system closed the menu, and the person picked a row or none.
fn close(display: &mut Display<Standard>, menu: &Shown, row: Option<usize>) {
    let row = row.map(|at| menu.menu.rows[at].as_ref().unwrap());
    let picked = row.map(|row| (row.node, row.generation));
    display.host.close_menu(menu.menu.serial, picked).unwrap();
    show(display);
}

fn press_open(display: &mut Display<Standard>) -> Shown {
    click(display, "open");
    display.popover().expect("an open menu")
}

fn said(display: &Display<Standard>) -> String {
    display.host.text("said").unwrap()
}

#[test]
fn a_shared_header_opens_its_own_menu_with_or_without_show() {
    let source = r#"routes nav:
  tab events "/"
  tab more "/more"

component App:
  action selectTab(name: string):
    nav = select(nav, name)
  view:
    column height="100%":
      row role="tablist":
        for t in nav.tabs key=t.name:
          button t.name role="tab" aria-controls=`panel-${t.name}` aria-selected=(nav.tab == t.name) press=selectTab(t.name) testId=t.name
      column flex=1 position="relative":
        for t in nav.tabs key=t.name:
          column role="tabpanel" id=`panel-${t.name}` position="absolute" inset=0:
            EventDetail(tab=t.name)

component EventDetail(tab: string):
  state result = "ready"
  action pick:
    result = "shared"
  view:
    column:
      header:
        text "Training" role="heading" aria-level=1
        row role="group":
          button popovertarget="actions" aria-label="More" testId=`open-${tab}`:
            text "…"
      column id="actions" popover="auto" role="menu" aria-label="Event actions":
        button role="menuitem" press=pick popovertarget="actions" popovertargetaction="hide":
          text "Share"
      text result testId=`said-${tab}`
"#;
    let show = source.replace(
        "aria-label=\"More\"",
        r#"aria-label="More" popovertargetaction="show""#,
    );
    for page in [source, &show] {
        let mut display = open(page);
        for tab in ["events", "more"] {
            click(&mut display, tab);
            let result = format!("said-{tab}");
            assert_eq!(display.host.text(&result).as_deref(), Some("ready"));
            click(&mut display, &format!("open-{tab}"));
            let menu = display.popover().expect("an open menu");
            assert_eq!(rows(&menu), ["Share"]);
            close(&mut display, &menu, Some(0));
            assert_eq!(display.host.text(&result).as_deref(), Some("shared"));
        }
    }
}

#[test]
fn seeded_a_menu_shows_its_rows_and_a_choice_acts_once() {
    let mut display = open(PAGE);
    assert_eq!(display.popover(), None);
    let menu = press_open(&mut display);
    assert_eq!(rows(&menu), ["Save", "-", "*Pin"]);
    // The page keeps its focus and paints no part of the menu.
    let button = display.host.find("open");
    assert_eq!(display.host.focus(), button);
    let shown = display.host.presented().unwrap();
    let save = menu.menu.rows[0].as_ref().unwrap().node;
    assert!(!shown.controls.iter().any(|c| c.node == save));

    close(&mut display, &menu, Some(0));
    assert_eq!(
        (said(&display).as_str(), display.popover()),
        ("saved 1", None)
    );
    assert_eq!(display.host.focus(), button);
    // The answer of a menu that is gone does nothing.
    close(&mut display, &menu, Some(0));
    assert_eq!(said(&display), "saved 1");

    // The second press calls `preventDefault()`.
    click(&mut display, "open");
    assert_eq!(display.popover(), None);

    // Escape. A row without `popovertargetaction` closes the menu too.
    let menu = press_open(&mut display);
    close(&mut display, &menu, None);
    assert_eq!(
        (said(&display).as_str(), display.popover()),
        ("saved 1", None)
    );
    assert_eq!(display.host.focus(), button);
    let menu = press_open(&mut display);
    close(&mut display, &menu, Some(2));
    assert_eq!(
        (said(&display).as_str(), display.popover()),
        ("pinned 1", None)
    );

    // The answer of an earlier menu, and a row whose element is another one now.
    let earlier = menu;
    let menu = press_open(&mut display);
    assert!(!menu.resumes(&earlier, true));
    close(&mut display, &earlier, Some(0));
    assert_eq!(display.popover().as_ref(), Some(&menu));
    let row = menu.menu.rows[0].as_ref().unwrap();
    let replaced = Some((row.node, row.generation + 1));
    display.host.close_menu(menu.menu.serial, replaced).unwrap();
    show(&mut display);
    assert_eq!(
        (said(&display).as_str(), display.popover()),
        ("pinned 1", None)
    );

    // A row that a state disabled after the menu opened.
    let menu = press_open(&mut display);
    display
        .host
        .press(display.host.find("lock").unwrap())
        .unwrap();
    show(&mut display);
    assert_eq!(rows(&display.popover().unwrap())[0], "Save off");
    close(&mut display, &menu, Some(0));
    assert_eq!(said(&display), "pinned 1");
}

#[test]
fn seeded_a_menu_stands_at_its_named_box_and_then_at_its_button() {
    let mut display = open(PAGE);
    let [x, y, w, h] = bounds(&display, "open");
    let menu = press_open(&mut display);
    let first = menu.clone();
    assert!(!menu.resumes(&first, false));
    let field = menu.beside.unwrap();
    assert_eq!((field.w, field.h, field.x), (300, 60, x));
    assert!(field.y + field.h < y);
    assert_eq!(menu.across, (field.x, Edge::Near));
    assert_eq!(menu.down, (field.y + field.h, Edge::Near));
    let buttons: Vec<_> = menu
        .buttons
        .iter()
        .map(|(_, b, _)| [b.x, b.y, b.w, b.h])
        .collect();
    assert_eq!(buttons, [[x, y, w, h]]);
    // The box leaves while the menu is open.
    let field = display.host.find("drop").unwrap();
    display.host.press(field).unwrap();
    show(&mut display);
    let menu = display.popover().unwrap();
    let [x, y, w, h] = bounds(&display, "open");
    assert_ne!(menu, first);
    // Escape can precede delivery of the message about the move.
    assert!(!menu.resumes(&first, false));
    assert!(menu.resumes(&first, true));
    let beside = menu.beside.unwrap();
    assert_eq!([beside.x, beside.y, beside.w, beside.h], [x, y, w, h]);
    assert_eq!(menu.down, (y + h, Edge::Near));

    // The button leaves, and its menu with it.
    let gone = PAGE.replace(
        "button \"Actions\"",
        "button \"Actions\" display=(locked ? \"none\" : \"flex\")",
    );
    let mut display = open(&gone);
    press_open(&mut display);
    let lock = display.host.find("lock").unwrap();
    display.host.press(lock).unwrap();
    show(&mut display);
    assert_eq!(display.popover(), None);
}

#[test]
fn seeded_position_area_says_where_a_menu_stands() {
    use Edge::*;
    let [x, y, w, h] = bounds(&open(PAGE), "open");
    let (right, below) = (x + w, y + h);
    for (area, direction, across, down, sideways) in [
        ("none", "ltr", (x, Near), (below, Near), false),
        ("top", "ltr", (x + w / 2, Middle), (y, Far), false),
        (
            "bottom span-left",
            "ltr",
            (right, Far),
            (below, Near),
            false,
        ),
        ("bottom right", "ltr", (right, Near), (below, Near), false),
        ("right span-top", "ltr", (right, Near), (below, Far), true),
        ("left", "ltr", (x, Far), (y + h / 2, Middle), true),
        (
            "center",
            "ltr",
            (x + w / 2, Middle),
            (y + h / 2, Middle),
            false,
        ),
        (
            "block-end span-inline-end",
            "ltr",
            (x, Near),
            (below, Near),
            false,
        ),
        (
            "block-end span-inline-end",
            "rtl",
            (right, Far),
            (below, Near),
            false,
        ),
        ("none", "rtl", (right, Far), (below, Near), false),
    ] {
        let source = PAGE
            .replace(
                "position-anchor=\"--field\"",
                &format!("position-area=\"{area}\""),
            )
            .replace(" anchor-name=\"--field\"", "")
            // The button keeps its place in both directions.
            .replace(
                "column gap=12",
                &format!("column direction=\"{direction}\" gap=12"),
            )
            .replace(
                "align-items=\"start\"",
                if direction == "rtl" {
                    "align-items=\"end\""
                } else {
                    "align-items=\"start\""
                },
            );
        let mut display = open(&source);
        assert_eq!(bounds(&display, "open"), [x, y, w, h], "{direction}");
        let menu = press_open(&mut display);
        assert_eq!(
            (menu.across, menu.down, menu.sideways),
            (across, down, sideways),
            "{area} {direction}"
        );
        assert_eq!(menu.beside.is_none(), area == "center");
    }
}

#[test]
fn seeded_a_reader_sees_the_button_expand_and_collapse() {
    let mut display = open(&PAGE.replace(" press=ask", ""));
    let watch = display.targets().watch();
    show(&mut display);
    let button = || {
        let tree = watch.tree();
        let (id, folded) = heard(&watch);
        assert_eq!(tree.at(id).unwrap().kind, Kind::Button);
        assert!(!tree.items.iter().any(|e| e.name == "Save"));
        (id, folded)
    };
    let (id, folded) = button();
    assert_eq!(folded, state::COLLAPSED);
    for expected in [state::EXPANDED, state::COLLAPSED] {
        act(&mut display, id, Action::Press);
        assert_eq!(button().1, expected);
        assert_eq!(display.popover().is_some(), expected == state::EXPANDED);
    }
}

/// The state that a reader hears for the button "Actions".
fn heard(watch: &Watch) -> (Id, u32) {
    let tree = watch.tree();
    let found = tree.items.iter().find(|e| e.name == "Actions").unwrap();
    (found.id, found.state & (state::EXPANDED | state::COLLAPSED))
}

fn act(display: &mut Display<Standard>, id: Id, action: Action) {
    let message = display.targets().act(id, action);
    display.deliver(message, |frame, _| Ok(frame)).unwrap();
}

/// The second press of this button calls `preventDefault()`, so a press would leave the menu open.
#[test]
fn seeded_a_reader_collapses_a_menu_without_a_press() {
    let source = PAGE.replace("${saves}`", "${saves} ${asks}`");
    let mut display = open(&source);
    let watch = display.targets().watch();
    show(&mut display);
    let (id, _) = heard(&watch);
    act(&mut display, id, Action::Press);
    assert_eq!(said(&display), "ready 0 1");
    // A reader can ask twice before the window answers.
    for _ in 0..2 {
        act(&mut display, id, Action::Collapse);
        assert_eq!(display.popover(), None);
        assert_eq!(heard(&watch).1, state::COLLAPSED);
        assert_eq!(said(&display), "ready 0 1");
    }
}

#[test]
fn seeded_a_menu_that_cannot_show_closes_and_a_reader_hears_it() {
    let empty = PAGE.replace(
        "        button \"Save\"",
        "        button \"Save\" display=\"none\"",
    );
    let empty = empty.replace(
        "        button \"Pin\"",
        "        button \"Pin\" display=\"none\"",
    );
    let scrolled = PAGE.replace(" position-anchor=\"--field\"", "").replace(
        "      button \"Actions\" testId=\"open\"",
        "      scroll height=40 width=120:\n        box height=200\n        button \"Actions\" testId=\"open\"",
    );
    for (source, minimized) in [(PAGE, true), (&empty, false), (&scrolled, false)] {
        let mut display = open(source);
        let watch = display.targets().watch();
        show(&mut display);
        let (id, _) = heard(&watch);
        act(&mut display, id, Action::Press);
        assert_eq!(heard(&watch).1, state::EXPANDED);
        assert_eq!(display.settle_popover(minimized).unwrap(), None, "{source}");
        assert_eq!(heard(&watch).1, state::COLLAPSED, "{source}");
        assert_eq!(display.settle_popover(false).unwrap(), None);
    }

    // The named box shows while the button is scrolled away.
    let mut display =
        open(&scrolled.replace("role=\"menu\"", "role=\"menu\" position-anchor=\"--field\""));
    let watch = display.targets().watch();
    show(&mut display);
    act(&mut display, heard(&watch).0, Action::Press);
    assert_eq!(
        display
            .settle_popover(false)
            .unwrap()
            .unwrap()
            .beside
            .unwrap()
            .w,
        300
    );
}

#[test]
fn seeded_a_hidden_part_of_a_menu_is_no_row() {
    let hidden = "        hr display=\"none\"\n        column display=\"none\":\n          button \"Inner\"\n          hr\n";
    let mut display = open(&PAGE.replace("        hr\n", hidden));
    assert_eq!(rows(&press_open(&mut display)), ["Save", "*Pin"]);
}

/// A button with a style of its own is another kind of element.
#[test]
fn seeded_a_styled_button_is_a_row() {
    let source = PAGE.replace(
        "button \"Save\"",
        "button \"Save\" background-color=\"#eeeeee\"",
    );
    let source = source.replace("button \"Pin\"", "button \"Pin\" appearance=\"none\"");
    let mut display = open(&source);
    let menu = press_open(&mut display);
    assert_eq!(rows(&menu), ["Save", "-", "*Pin"]);
    close(&mut display, &menu, Some(0));
    assert_eq!(said(&display), "saved 1");
}

#[test]
fn seeded_the_keyboard_opens_a_menu() {
    let mut display = open(PAGE);
    for key in ["Tab", "Enter"] {
        send(&mut display, Input::Stroke(key, Held::default(), false));
    }
    assert_eq!(rows(&display.popover().unwrap()), ["Save", "-", "*Pin"]);
}

const PANEL: &str = r#"component App:
  state date = ""
  view:
    column gap=12 padding=20 align-items="start":
      row anchor-name="--field" gap=8 height=50 width=300 testId="field":
        text "Start date"
        button "Choose" popovertarget="calendar" testId="pick"
      column id="calendar" popover="auto" position-anchor="--field" width=240 gap=8 padding=12 testId="panel":
        input bind=date aria-label="Date" testId="date"
        link "Help" href="https://example.org" testId="help"
        button "Done" popovertarget="calendar" popovertargetaction="hide" testId="done"
      text date testId="value"
"#;

fn visible(display: &Display<Standard>, name: &str) -> bool {
    let node = display.host.find(name).unwrap();
    display
        .host
        .presented()
        .unwrap()
        .controls
        .iter()
        .any(|c| c.node == node)
}

#[test]
fn a_panel_edits_and_returns_focus_when_dismissed() {
    use exact_windows_editor::draft::Draft;
    for auto in [true, false] {
        let source = PANEL.replace("auto", if auto { "auto" } else { "manual" });
        let mut d = open(&source);
        assert!(!visible(&d, "date"));
        for escape in [true, false] {
            click(&mut d, "pick");
            assert!(visible(&d, "date"));
            assert!(d.popover().is_none());
            click(&mut d, "date");
            let active = d.forms().active.unwrap();
            let field = active.face.field;
            assert_eq!(Some(field.node), d.host.find("date"));
            if escape {
                let mut draft = Draft::new(field, &active.published);
                let sent = draft.edit(0..0, "Friday");
                let edit = d.targets().draft(sent);
                d.deliver(edit, |f, _| Ok(f)).unwrap();
                assert_eq!(d.host.text("value").as_deref(), Some("Friday"));
                let key = d
                    .targets()
                    .field_key(field, "Escape", Held::default(), false);
                d.deliver(key, |f, _| Ok(f)).unwrap();
            } else {
                press(&mut d, 380, 380);
            }
            assert_eq!(visible(&d, "date"), !auto);
            if !auto {
                click(&mut d, "done");
            }
            assert!(!visible(&d, "date"));
            assert_eq!(d.host.focus(), d.host.find("pick"));
            assert!(d.forms().active.is_none());
        }
    }
}

#[test]
fn a_panel_follows_its_anchor_and_scrolls_its_own_contents() {
    let source = r#"component App:
  state date = ""
  view:
    column padding=20:
      scroll height=380 width=340:
        box height=280
        row anchor-name="--field" height=50 width=300:
          text "Start date"
          button "Choose" popovertarget="calendar" testId="pick"
        box height=500
      column id="calendar" popover="auto" position-anchor="--field" width=240 padding=12 testId="panel":
        scroll height=80 testId="list":
          image "assets/sample.png" width=80 height=40 aria-label="Photo"
          box height=180
        input bind=date aria-label="Date" testId="date"
"#;
    let mut d = open(source);
    click(&mut d, "pick");
    let panel = |d: &Display<Standard>| {
        let id = d.host.find("panel");
        d.host
            .presented()
            .unwrap()
            .controls
            .iter()
            .find(|c| Some(c.node) == id)
            .unwrap()
            .rect
    };
    let first = panel(&d);
    assert_eq!((first.x, first.y + first.h), (20, 300));
    assert_eq!(pixel(&d, first.x + 18, first.y + 22), 0x0000ff);
    let (x, _) = middle(&d, "date");
    send(&mut d, Input::Wheel(30, 60, 200.));
    let (after_x, after_y) = middle(&d, "date");
    assert_eq!(x, after_x);
    assert_eq!(panel(&d).y, 150);
    send(&mut d, Input::Wheel(30, 60, 30.));
    assert_eq!(middle(&d, "date"), (x, after_y - 30));
    send(&mut d, Input::Wheel(50, 150, 30.));
    assert_eq!(pixel(&d, 38, 142), 0xffffff);
    assert_eq!(
        d.host
            .presented()
            .unwrap()
            .scrollers
            .iter()
            .find(|s| Some(s.node) == d.host.find("list"))
            .unwrap()
            .offset,
        30.
    );
    assert_eq!(middle(&d, "date"), (x, after_y - 30));
    send(&mut d, Input::Wheel(30, 60, 160.));
    assert!(!visible(&d, "date"));
    send(&mut d, Input::Wheel(30, 60, -160.));
    assert!(!visible(&d, "date"));
}

#[test]
fn a_panel_link_opens_once() {
    use std::{cell::RefCell, rc::Rc};
    let mut d = open(PANEL);
    let opened = Rc::new(RefCell::new(Vec::new()));
    let browser = opened.clone();
    d.host
        .on_browse(move |url| browser.borrow_mut().push(url.to_owned()));
    click(&mut d, "pick");
    click(&mut d, "help");
    assert_eq!(opened.take(), ["https://example.org"]);
}

#[test]
fn only_a_live_submenu_choice_acts() {
    let source = r#"component App:
  state saved = 0
  state locked = false
  action lock:
    locked = true
  action save:
    saved = saved + 1
  view:
    column:
      button "Actions" testId="open" popovertarget="actions"
      column id="actions" popover="auto" role="menu":
        button "More" popovertarget="more" aria-haspopup="menu" disabled=locked
        column id="more" popover="auto" role="menu":
          button "Save" press=save popovertarget="actions" popovertargetaction="hide"
          button "Locked" press=save disabled=true
        button "Pin"
      text `Count ${saved}` testId="said"
      button "Lock" press=lock testId="lock"
"#;
    let mut d = open(source);
    for (choice, expected) in [
        ("locked", "Count 0"),
        ("stale", "Count 0"),
        ("save", "Count 1"),
        ("disabled branch", "Count 1"),
    ] {
        let shown = press_open(&mut d);
        assert_eq!(rows(&shown), ["More", "Pin"]);
        let more = shown.menu.rows[0].as_ref().unwrap();
        let child = shown.menu.child(more.node).unwrap();
        assert_eq!(child.rows.len(), 2);
        assert!(!child.rows[1].as_ref().unwrap().enabled);
        let row = child.rows[usize::from(choice == "locked")]
            .as_ref()
            .unwrap();
        let picked = Some((row.node, row.generation + u32::from(choice == "stale")));
        if choice == "disabled branch" {
            d.host.press(d.host.find("lock").unwrap()).unwrap();
            show(&mut d);
            let updated = d.popover().unwrap();
            assert!(updated.resumes(&shown, true));
            assert_eq!(rows(&updated), ["More off", "Pin"]);
        }
        for _ in 0..2 {
            d.host.close_menu(shown.menu.serial, picked).unwrap();
            show(&mut d);
            assert_eq!(said(&d), expected, "{choice}");
            assert_eq!(d.host.focus(), d.host.find("open"));
        }
    }
}

#[test]
fn a_panel_moves_with_layout_and_closes_when_its_named_box_leaves() {
    let source = r##"component App:
  state shifted = false
  state present = true
  action move:
    shifted = true
  action drop:
    present = false
  view:
    column background-color="#a10000" height=400:
      button "Choose" popovertarget="calendar" testId="pick" height=40
      if shifted:
        box height=52
      if present:
        box anchor-name="--field" height=40 width=200
      column id="calendar" popover="auto" position-anchor="--field" padding=12 width=220 testId="panel":
        button "Move" press=move testId="move"
        button "Remove field" press=drop testId="drop"
"##;
    let mut d = open(source);
    let watch = d.targets().watch();
    let reads_move = || watch.tree().items.iter().any(|e| e.name == "Move");
    show(&mut d);
    assert!(!reads_move());
    for key in ["Tab", "Enter", "Tab"] {
        send(&mut d, Input::Stroke(key, Held::default(), false));
    }
    assert_eq!(d.host.focus(), d.host.find("move"));
    assert!(reads_move());
    assert_eq!(pixel(&d, 20, 85), 0xffffff);
    let (x, y) = middle(&d, "move");
    click(&mut d, "move");
    assert_eq!(middle(&d, "move"), (x, y + 52));
    assert_eq!(pixel(&d, 20, 85), 0xa10000);
    click(&mut d, "drop");
    assert!(!visible(&d, "move"));
    assert!(!reads_move());
    assert_eq!(d.host.focus(), d.host.find("pick"));
}

#[test]
fn opening_a_system_menu_leaves_a_manual_panel_in_place() {
    let source = r#"component App:
  view:
    column align-items="start":
      button "Filter" popovertarget="filter" testId="pick"
      column id="filter" popover="manual" width=160 padding=12:
        button "Order" popovertarget="order" testId="order"
      button "Tools" popovertarget="order" testId="tools" margin-top=200
      column id="order" popover="auto" role="menu":
        button "Newest" testId="new"
"#;
    let mut d = open(source);
    click(&mut d, "pick");
    for name in ["order", "tools"] {
        click(&mut d, name);
        let menu = d.popover().unwrap();
        assert_eq!(rows(&menu), ["Newest"]);
        assert!(visible(&d, "order"));
        assert!(!visible(&d, "new"));
        close(&mut d, &menu, None);
        assert!(visible(&d, "order"));
        assert_eq!(d.host.focus(), d.host.find(name));
    }
}

fn overlap(content: &str) -> String {
    format!(
        r#"component App:
  view:
    column align-items="start":
      button "Open" popovertarget="details" testId="open"
      {content} width=200 height=40 testId="behind"
      column popover="manual" id="details" width=180 height=60:
        box height=10
"#
    )
}

#[test]
fn a_default_panel_covers_the_native_editor() {
    let mut d = open(&overlap(r#"input aria-label="Note""#));
    click(&mut d, "behind");
    assert!(d.forms().active.unwrap().covers.is_empty());
    d.host.press(d.host.find("open").unwrap()).unwrap();
    show(&mut d);
    let (x, y) = middle(&d, "behind");
    let covers = d.forms().active.unwrap().covers;
    assert!(covers.iter().any(|r| r.contains(x, y)), "{covers:?}");
}

#[cfg(feature = "web")]
#[test]
fn a_default_panel_covers_a_web_view() {
    let mut d = open(&overlap(
        r#"iframe "data:text/html,<p>Mail" sandbox="" aria-label="Mail""#,
    ));
    assert!(d.frames()[0].covers.is_empty());
    click(&mut d, "open");
    let frames = d.frames();
    let frame = &frames[0];
    assert!(
        frame
            .covers
            .iter()
            .any(|r| r.contains(frame.area.x + 20, frame.area.y + 20)),
        "{frame:?}"
    );
}

#[cfg(feature = "video")]
#[test]
fn a_default_panel_covers_a_video() {
    let source = overlap(r#"video "assets/numbers.mp4" muted=true"#);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../web/tests/fixtures/video-part");
    let mut d = launch(
        &root,
        Default::default(),
        contract::compile(&source).unwrap(),
        None,
        || {},
    );
    assert!(!d.host.presented().unwrap().video.unwrap().covered);
    click(&mut d, "open");
    assert!(d.host.presented().unwrap().video.unwrap().covered);
}

#[test]
fn an_outside_press_returns_focus_unless_another_control_takes_it() {
    for disabled in [true, false] {
        let source = format!(
            "{PANEL}      button \"Outside\" testId=\"outside\" margin-top=200 disabled={disabled}\n"
        );
        let mut d = open(&source);
        click(&mut d, "pick");
        click(&mut d, "date");
        assert_eq!(d.host.focus(), d.host.find("date"));
        click(&mut d, "outside");
        assert!(!visible(&d, "date"));
        let target = if disabled { "pick" } else { "outside" };
        assert_eq!(d.host.focus(), d.host.find(target));
    }
}

/// [HTML](https://html.spec.whatwg.org/multipage/popover.html#popover-light-dismiss) compares where
/// a press began with where it ended.
#[test]
fn a_press_that_crosses_the_edge_of_a_panel_leaves_it_open() {
    let source = r#"component App:
  view:
    column width=400 height=400 align-items="start":
      button "Open" popovertarget="card" testId="open"
      button "Page" testId="page" margin-top=240
      column id="card" popover="auto" width=160 padding=8 testId="card":
        button "More" popovertarget="inner" testId="more"
        column id="inner" popover="auto" position-area="right" width=100:
          button "Deep" testId="deep"
"#;
    let mut d = open(source);
    click(&mut d, "open");
    click(&mut d, "more");
    let press = |d: &mut Display<Standard>, from: (i32, i32), to: (i32, i32)| {
        send(d, Input::Down(from.0, from.1));
        show(d);
        assert!(visible(d, "more") && visible(d, "deep"));
        send(d, Input::Up(to.0, to.1));
        show(d);
    };
    let places = ["open", "page", "more", "deep"].map(|name| (name, middle(&d, name)));
    for (from, begins) in places {
        for (to, ends) in places.into_iter().filter(|(to, _)| *to != from) {
            press(&mut d, begins, ends);
            let open = visible(&d, "more") && visible(&d, "deep");
            assert!(open, "{from} to {to}");
        }
    }
    // A press in the outer panel closes the inner one alone, and one on the page closes both.
    let [x, y, _, h] = bounds(&d, "card");
    let outer = (x + 4, y + h - 4);
    press(&mut d, outer, outer);
    assert!(visible(&d, "more") && !visible(&d, "deep"));
    click(&mut d, "more");
    let page = middle(&d, "page");
    press(&mut d, page, page);
    assert!(!visible(&d, "more") && !visible(&d, "deep"));
}

#[test]
fn toggling_a_panel_by_shortcut_returns_focus_from_its_field() {
    let source = PANEL.replace(
        "testId=\"pick\"",
        "testId=\"pick\" aria-keyshortcuts=\"Control+Enter\"",
    );
    let mut d = open(&source);
    click(&mut d, "pick");
    click(&mut d, "date");
    shortcut(&mut d);
    assert!(!visible(&d, "date"));
    assert_eq!(d.host.focus(), d.host.find("pick"));
}

const PANELS: &str = r#"component App:
  view:
    column:
      row gap=40:
        scroll height=60 width=140:
          button "First" popovertarget="panel1" testId="first"
          box height=300
        button "Second" popovertarget="panel2" testId="second" aria-keyshortcuts="F6"
      column id="panel1" popover="manual" width=130 padding=8:
        button "One" testId="one"
      column id="panel2" popover="manual" width=130 padding=8:
        button "Two" testId="two"
      input aria-label="Outside" testId="outside" margin-top=180
"#;

#[test]
fn losing_a_panel_anchor_preserves_focus_on_the_page() {
    let mut d = open(PANELS);
    click(&mut d, "first");
    click(&mut d, "outside");
    assert!(visible(&d, "one"));
    assert_eq!(d.host.focus(), d.host.find("outside"));
    send(&mut d, Input::Wheel(10, 10, 160.));
    assert!(!visible(&d, "one"));
    assert_eq!(d.host.focus(), d.host.find("outside"));
}

#[test]
fn losing_one_anchor_leaves_an_independent_panel_visible() {
    for mode in ["auto", "manual"] {
        let mut d = open(&PANELS.replace(
            "id=\"panel2\" popover=\"manual\"",
            &format!("id=\"panel2\" popover=\"{mode}\""),
        ));
        click(&mut d, "first");
        click(&mut d, "second");
        assert!(visible(&d, "one") && visible(&d, "two"));
        click(&mut d, "two");
        send(&mut d, Input::Wheel(10, 10, 160.));
        assert!(!visible(&d, "one"));
        assert!(visible(&d, "two"), "{mode}");
        assert_eq!(d.host.focus(), d.host.find("two"));
        send(&mut d, Input::Wheel(10, 10, -160.));
        assert!(!visible(&d, "one") && visible(&d, "two"));
    }
}

#[test]
fn a_manual_panel_leaves_dismissal_to_the_automatic_panel_below_it() {
    let source = PANELS.replacen("manual", "auto", 1);
    let plain = Held::default();
    for key in ["Escape", "BrowserBack", "ArrowLeft", "outside"] {
        let mut d = open(&source);
        click(&mut d, "first");
        send(&mut d, Input::Stroke("F6", plain, false));
        assert!(visible(&d, "one") && visible(&d, "two"));
        if key == "outside" {
            click(&mut d, key);
            assert_eq!(d.host.focus(), d.host.find("outside"));
        } else {
            let held = Held {
                alt: key == "ArrowLeft",
                ..plain
            };
            send(&mut d, Input::Stroke(key, held, false));
        }
        assert!(!visible(&d, "one") && visible(&d, "two"), "{key}");
    }
}

#[test]
fn escape_reaches_the_auto_panel_that_opened_a_manual_panel() {
    let source = PANELS
        .replacen("manual", "auto", 1)
        .replace("button \"One\"", "button \"One\" popovertarget=\"panel2\"");
    let mut d = open(&source);
    click(&mut d, "first");
    click(&mut d, "one");
    click(&mut d, "two");
    assert!(visible(&d, "one") && visible(&d, "two"));
    send(&mut d, Input::Stroke("Escape", Held::default(), false));
    assert!(!visible(&d, "one"));
    assert!(!visible(&d, "two"));
    assert_eq!(d.host.focus(), d.host.find("first"));
}

#[test]
fn removing_an_opener_leaves_an_independent_panel_visible() {
    let source = PANELS
        .replace(
            "  view:",
            "  state present = true\n  action drop:\n    present = false\n  view:",
        )
        .replace(
            "button \"First\"",
            "if present:\n            button \"First\"",
        )
        .replace("button \"Two\"", "button \"Two\" press=drop");
    let mut d = open(&source);
    click(&mut d, "first");
    click(&mut d, "second");
    click(&mut d, "two");
    assert!(!visible(&d, "one") && visible(&d, "two"));
    assert_eq!(d.host.focus(), d.host.find("two"));
}

#[test]
fn a_default_panel_surface_is_below_the_composited_content() {
    struct Sheets(Option<u32>);
    impl exact_windows::paint::Native for Sheets {
        fn composes(&self) -> bool {
            true
        }

        fn lift(&mut self, frame: &mut exact_windows::Frame, boxes: &[(u32, (f32, f32))]) {
            if let [(_, (x, y))] = boxes {
                self.0 = frame.pixel(*x as i32 + 20, *y as i32 + 8);
            }
            frame.materialize();
            frame.pixels.fill(0);
        }
    }

    let mut d = open(PANEL);
    click(&mut d, "pick");
    let mut sheets = Sheets(None);
    d.host
        .stage_native(Vec::new(), &mut sheets, |_| Default::default());
    assert_eq!(sheets.0, Some(0xffffffff));
}

fn shortcut(d: &mut Display<Standard>) {
    let field = d.forms().active.unwrap().face.field;
    let held = Held {
        control: true,
        ..Held::default()
    };
    let key = d.targets().field_key(field, "Enter", held, false);
    d.deliver(key, |f, _| Ok(f)).unwrap();
}

#[test]
fn a_background_press_does_not_send_page_focus_to_the_opener() {
    let source = PANEL.replace(
        "testId=\"pick\"",
        "testId=\"pick\" aria-keyshortcuts=\"Control+Enter\"",
    );
    let mut d = open(&format!(
        "{source}      input aria-label=\"Outside\" testId=\"outside\" margin-top=200\n"
    ));
    click(&mut d, "outside");
    shortcut(&mut d);
    assert!(visible(&d, "date"));
    assert_eq!(d.host.focus(), d.host.find("outside"));
    press(&mut d, 380, 380);
    assert!(!visible(&d, "date"));
    assert_eq!(d.host.focus(), None);
}

#[test]
fn a_shortcut_replacing_a_panel_releases_its_field() {
    for role in ["", "role=\"menu\""] {
        let mut d = open(&format!(
            r#"{PANEL}      button "More" popovertarget="more" aria-keyshortcuts="Control+Enter"
      column id="more" popover="auto" {role}:
        button "Next" testId="next"
"#
        ));
        click(&mut d, "pick");
        click(&mut d, "date");
        shortcut(&mut d);
        assert!(!visible(&d, "date"));
        assert!(visible(&d, "next") || d.popover().is_some());
        assert_eq!(d.host.focus(), d.host.find("pick"), "{role}");
        assert!(d.forms().active.is_none());
    }
}

#[test]
fn a_panel_hidden_by_display_returns_while_its_anchor_remains() {
    let source = PANELS
        .replace(
            "  view:",
            "  state hidden = false\n  action toggle:\n    hidden = !hidden\n  view:",
        )
        .replace(
            "id=\"panel1\"",
            "id=\"panel1\" display=(hidden ? \"none\" : \"flex\")",
        )
        .replace("button \"Two\"", "button \"Two\" press=toggle");
    let mut d = open(&source);
    click(&mut d, "first");
    click(&mut d, "second");
    click(&mut d, "two");
    assert!(!visible(&d, "one"));
    click(&mut d, "two");
    assert!(visible(&d, "one"));
}

#[test]
fn a_submenu_choice_can_close_the_panel_that_opened_the_menu() {
    let mut d = open(
        r#"component App:
  state saves = 0
  action save:
    saves = saves + 1
  view:
    column:
      button "Filter" popovertarget="filter" testId="pick"
      column id="filter" popover="manual" width=160 padding=12:
        button "Order" popovertarget="order" testId="order"
      column id="order" popover="auto" role="menu":
        button "More" popovertarget="more"
        column id="more" popover="auto" role="menu":
          button "Save" press=save popovertarget="filter" popovertargetaction="hide"
      text `Count ${saves}` testId="said"
"#,
    );
    click(&mut d, "pick");
    click(&mut d, "order");
    let menu = d.popover().unwrap().menu;
    let row = menu.children[0].rows[0].as_ref().unwrap();
    d.host
        .close_menu(menu.serial, Some((row.node, row.generation)))
        .unwrap();
    show(&mut d);
    assert_eq!(said(&d), "Count 1");
    assert!(!visible(&d, "order"));
    assert_eq!(d.host.focus(), d.host.find("pick"));
}

#[test]
fn a_menu_joins_a_caption_column_beside_its_symbol() {
    let page = PAGE.replace(
        r#"button "Pin" press=pin aria-checked=low"#,
        r#"button press=pin display="flex":
          column:
            text "Archive Folder"
            text "Excludes this folder from updates."
          image "symbol:archive" aria-hidden=true"#,
    );
    let mut display = open(&page);
    let menu = press_open(&mut display);
    assert_eq!(
        rows(&menu),
        [
            "Save",
            "-",
            "Archive Folder Excludes this folder from updates."
        ]
    );
    let row = menu.menu.rows[2].as_ref().unwrap();
    assert!(menu.icons.contains_key(&row.node));
}

#[test]
fn checked_command_keeps_its_symbol_and_name() {
    let page = PAGE.replace(
        r#"button "Pin" press=pin aria-checked=low"#,
        r#"button press=pin aria-checked=low:
          row:
            image (locked ? "symbol:star" : "symbol:add") alt="" aria-hidden=true
          text "Pin""#,
    );
    #[cfg(windows)]
    let mut display = painted(&page, 192);
    #[cfg(not(windows))]
    let mut display = open(&page);
    let activate = |d: &mut Display<Standard>, name| {
        d.host.press(d.host.find(name).unwrap()).unwrap();
        show(d);
    };
    activate(&mut display, "open");
    let menu = display.popover().unwrap();
    assert_eq!(rows(&menu), ["Save", "-", "*Pin"]);
    let row = menu.menu.rows[2].as_ref().unwrap();
    #[cfg(windows)]
    assert_eq!(menu.icons[&row.node].width, 32);
    assert!(menu.icons[&row.node].pixels.iter().any(|&p| p as u8 != 0));
    close(&mut display, &menu, None);
    activate(&mut display, "lock");
    activate(&mut display, "open");
    activate(&mut display, "open");
    let next = display.popover().unwrap();
    assert_ne!(menu.icons[&row.node], next.icons[&row.node]);
}

#[cfg(windows)]
#[test]
fn a_default_panel_blocks_selection() {
    let mut d = painted(&overlap(r#"text "Private" user-select="text""#), 96);
    click(&mut d, "open");
    d.host.on_copy(|_| panic!("copied through panel"));
    let [x, y, _, _] = bounds(&d, "behind");
    send(&mut d, Input::MouseDown(x + 1, y + 12, Held::default()));
    send(&mut d, Input::MouseUp(x + 160, y + 12, Held::default()));
    send(
        &mut d,
        Input::Stroke(
            "c",
            Held {
                control: true,
                ..Default::default()
            },
            false,
        ),
    );
}
