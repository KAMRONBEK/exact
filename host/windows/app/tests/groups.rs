//! One Tab stop, arrow keys and focus recovery in toolbars and grids (LLP 1271.002 D9).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{paint::Painted, Display, Held, Input};
use exact_windows_app::Standard;
use support::*;

/// `ctrl+` and `shift+` hold those keys.
fn key(display: &mut Display<Standard>, chord: &'static str) {
    let (name, held) = match chord.split_once('+') {
        Some((held, name)) => (name, held),
        None => (chord, ""),
    };
    let held = Held {
        control: held == "ctrl",
        shift: held == "shift",
        ..Held::default()
    };
    send(display, Input::Stroke(name, held, false));
    show(display);
}

/// What the focused control says, or its `testId`.
fn focused(display: &Display<Standard>) -> String {
    let host = &display.host;
    let Some(node) = host.focus() else {
        return "nothing".into();
    };
    let id = host.companion().node(node).and_then(|m| m.test_id.clone());
    id.or_else(|| host.snapshot().name(node))
        .unwrap_or_default()
}

/// Presses each key in turn and checks what has the focus after it.
fn walk(display: &mut Display<Standard>, steps: &[(&'static str, &str)]) {
    for (at, &(chord, name)) in steps.iter().enumerate() {
        key(display, chord);
        assert_eq!(focused(display), name, "step {at}: {chord}");
    }
}

#[test]
fn seeded_keys_move_in_a_toolbar_that_is_one_tab_stop() {
    let mut display = open(
        r#"component App:
  state gone = false
  action drop:
    gone = true
  view:
    column:
      button "Before"
      row role="toolbar" aria-label="Format":
        button "Bold"
        if !gone:
          button "Italic" press=drop
        button "Code"
      button "After"
"#,
    );
    walk(
        &mut display,
        &[
            ("Tab", "Before"),
            ("Tab", "Bold"),
            ("Tab", "After"),
            ("shift+Tab", "Bold"),
            ("End", "Code"),
            ("ArrowRight", "Bold"),
            ("ArrowLeft", "Code"),
            ("Home", "Bold"),
            ("ArrowRight", "Italic"),
            ("Tab", "After"),
            // Tab returns to the control that had the focus last.
            ("shift+Tab", "Italic"),
            ("shift+Tab", "Before"),
            ("Tab", "Italic"),
            // It removes itself, and its neighbour takes the focus.
            ("Enter", "Code"),
            ("ArrowLeft", "Bold"),
        ],
    );
}

/// The page and the keys of the Linux windows.
#[test]
fn keys_move_in_every_kind_of_group() {
    let source = include_str!("../../../linux/tests/desktop/groups.contract");
    let mut display = open(source);
    walk(
        &mut display,
        &[
            ("Tab", "Before"),
            ("Tab", "Bold"),
            // Past the disabled button, the field and the hidden button.
            ("ArrowRight", "Italic"),
            ("ArrowRight", "Code"),
            ("ArrowRight", "Bold"),
            ("ArrowDown", "Bold"),
            ("shift+ArrowRight", "Bold"),
            ("ctrl+End", "Bold"),
            ("End", "Code"),
            // The field is a stop of its own.
            ("Tab", "Upper"),
            ("shift+Tab", "Code"),
            ("shift+Tab", "Find"),
            ("Tab", "Code"),
            ("Tab", "Upper"),
            ("ArrowDown", "Lower"),
            ("ArrowDown", "Upper"),
            ("ArrowRight", "Upper"),
            // Tab enters a grid at its selected cell.
            ("Tab", "Day 4"),
            ("ArrowRight", "Day 6"),
            ("ArrowRight", "Day 6"),
            ("ArrowUp", "Day 3"),
            ("ArrowDown", "Day 6"),
            ("Home", "Day 4"),
            ("ArrowUp", "Day 1"),
            ("ArrowRight", "Day 2"),
            // The next row has no control in this column.
            ("ArrowDown", "Day 8"),
            ("ctrl+End", "Day 9"),
            ("ctrl+Home", "Day 1"),
            // A cell that is a link is a cell.
            ("Tab", "Left page"),
            ("ArrowRight", "Right page"),
            ("Tab", "Medium"),
            ("ArrowLeft", "Thick"),
            ("ArrowDown", "Thin"),
            ("Tab", "Start"),
            ("ArrowRight", "Finish"),
            ("Tab", "Alpha"),
            ("shift+Tab", "Finish"),
            ("shift+Tab", "Inside"),
            ("ArrowLeft", "Within"),
            ("Tab", "Finish"),
            ("Tab", "Alpha"),
            ("ArrowRight", "Beta"),
            ("Tab", "Drop"),
            // It removes Beta, and Tab returns to the button that followed.
            ("Enter", "Drop"),
            ("shift+Tab", "Gamma"),
        ],
    );
}

/// Runs the steps of the Linux windows. Each has keys, or `@` and what gets the focus, then what
/// has the focus after them, and what shows or goes. `check` reads each frame and the node in focus.
fn run_steps(source: &str, steps: &'static str, check: impl Fn(&Painted, u32, &str)) {
    let mut display = open(source);
    let steps: Vec<Vec<&str>> = serde_json::from_str(steps).unwrap();
    walk(&mut display, &[("Tab", "Before")]);
    for step in &steps {
        match step[0].strip_prefix('@') {
            Some(name) => {
                while focused(&display) != name {
                    key(&mut display, "Tab");
                }
            }
            None if step[0] == " " => key(&mut display, " "),
            None => step[0].split(' ').for_each(|name| key(&mut display, name)),
        }
        assert_eq!(focused(&display), step[1], "{step:?}");
        let host = &display.host;
        let scene = host.snapshot();
        let order = scene.reading_order();
        let shows = |text: &&&str| {
            order
                .iter()
                .any(|&n| scene.name(n).as_deref() == Some(**text))
        };
        assert!(
            step.get(2).is_none_or(|t| t.is_empty() || shows(&t)),
            "{step:?}"
        );
        assert!(!step.get(3).is_some_and(|t| shows(&t)), "{step:?}");
        check(host.presented().unwrap(), host.focus().unwrap(), step[1]);
    }
}

#[test]
fn keys_move_in_listboxes_and_trees() {
    run_steps(
        include_str!("../../../linux/tests/desktop/choices.contract"),
        include_str!("../../../linux/tests/desktop/choices.json"),
        |_, _, _| {},
    );
}

/// The keys reach a row by its place or its name before the list mounts it.
#[test]
fn keys_reach_the_rows_that_are_not_mounted() {
    run_steps(
        include_str!("../../../linux/tests/desktop/rows.contract"),
        include_str!("../../../linux/tests/desktop/rows.json"),
        |shown, focus, name| {
            let mut controls = shown.controls.iter().filter(|c| c.node == focus);
            let c = controls.next().unwrap();
            assert_eq!(c.rect.intersect(c.clip), c.rect, "{name} is out of view");
        },
    );
}

/// The keys pass over an item with `aria-disabled` or `visibility: hidden`, and Tab enters a list
/// whose mounted rows are all disabled.
#[test]
fn keys_pass_over_the_items_that_are_off() {
    run_steps(
        include_str!("../../../linux/tests/desktop/items.contract"),
        include_str!("../../../linux/tests/desktop/items.json"),
        |_, _, _| {},
    );
}

#[test]
fn an_app_hears_or_supplies_the_keys_of_a_group() {
    let mut display = open(
        r#"component App:
  state heard = ""
  action hear(key: string):
    heard = `${heard} ${key}`
  action own(key: string):
    heard = `${heard} own-${key}`
  action keep(key: string, e: KeyboardEvent):
    if key == "End":
      preventDefault()
  view:
    column:
      column keydown=hear:
        row role="toolbar" aria-label="Mirrored" direction="rtl":
          button "One"
          input type="checkbox" checked=true aria-label="Check"
          button "Two" tabindex=-1
      row role="toolbar" aria-label="Own" keydown=own:
        button "First"
        button "Second" press=own("press")
      column keydown=keep:
        row role="toolbar" aria-label="Kept":
          button "Third"
          button "Fourth"
      text heard testId="log"
"#,
    );
    walk(
        &mut display,
        &[
            ("Tab", "One"),
            ("ArrowLeft", "Check"),
            ("ArrowLeft", "Two"),
            ("ArrowRight", "Check"),
            ("Tab", "First"),
            // A group with an action of its own keeps a Tab stop on each button.
            ("ArrowRight", "First"),
            ("Tab", "Second"),
            ("Tab", "Third"),
            // `preventDefault()` keeps the focus where it is.
            ("End", "Third"),
            ("ArrowRight", "Fourth"),
        ],
    );
    let log = display.host.text("log").unwrap();
    let around = " ArrowLeft ArrowLeft ArrowRight Tab";
    assert_eq!(log, format!("{around} own-ArrowRight own-Tab own-Tab"));
}

#[test]
fn a_control_that_goes_gives_its_neighbour_the_focus() {
    let mut display = open(
        r#"component App:
  state tools = ["Bold", "Italic", "Code"]
  state rows = [1, 2, 3]
  state locked = false
  state hidden = false
  state moved = false
  action drop(name: string):
    tools = tools.filter(tool => tool != name)
  action lock:
    locked = true
  action hide:
    hidden = true
  action cut(row: number):
    rows = rows.filter(other => other != row)
  action leave:
    moved = true
    focus("chosen")
  action refuse:
    locked = false
    hidden = false
    moved = false
    focus("off")
  view:
    column:
      row role="toolbar" aria-label="Format":
        for tool in tools key=tool:
          button tool press=drop(tool)
        button "Lock" disabled=locked press=lock
        button "Hide" aria-hidden=hidden press=hide
        button "Help"
      row role="toolbar" aria-label="Own" keydown=drop:
        if !moved:
          button "Leave" press=leave
        button "Stay"
        button "Chosen" id="chosen"
        button "Off" id="off" disabled=true
        if moved:
          button "Refuse" press=refuse
      column role="grid" aria-label="Files":
        for row in rows key=row:
          row role="row":
            button `Open ${row}` role="gridcell" width=80
            button `Cut ${row}` role="gridcell" width=80 press=cut(row)
"#,
    );
    walk(
        &mut display,
        &[
            ("Tab", "Bold"),
            ("ArrowRight", "Italic"),
            ("Enter", "Code"),
            ("Enter", "Lock"),
            ("Enter", "Hide"),
            ("Enter", "Help"),
            ("ArrowLeft", "Bold"),
            ("Enter", "Help"),
            // The action chooses another control, also where it supplies the keys.
            ("Tab", "Leave"),
            ("Enter", "Chosen"),
            ("Tab", "Refuse"),
            // The control that the action names is disabled.
            ("Enter", "Chosen"),
            ("Tab", "Open 1"),
            ("ArrowRight", "Cut 1"),
            ("Enter", "Cut 2"),
            ("ArrowDown", "Cut 3"),
            ("Enter", "Cut 2"),
            ("Enter", "nothing"),
        ],
    );
}

#[test]
fn a_toolbar_behind_a_dialog_keeps_its_tab_stop() {
    let mut display = open(
        r#"component App:
  state inside = 0
  action ask:
    showModal("card")
  action count:
    inside = inside + 1
  view:
    column:
      row role="toolbar" aria-label="Format":
        button "Bold"
        button "Italic"
      button "Ask" press=ask
      dialog id="card" aria-label="Card" width=200:
        button `Inside ${inside}` press=count
"#,
    );
    walk(
        &mut display,
        &[
            ("Tab", "Bold"),
            ("ArrowRight", "Italic"),
            ("Tab", "Ask"),
            ("Enter", "Inside 0"),
            ("Tab", "Inside 0"),
            ("Enter", "Inside 1"),
            ("Escape", "Ask"),
            ("shift+Tab", "Italic"),
        ],
    );
}

/// The list asks the engine for its first item, which must not count while a dialog covers it.
#[test]
fn tab_stays_in_a_dialog_over_a_list_whose_mounted_rows_are_off() {
    let mut display = open(
        r#"component App:
  action ask:
    showModal("card")
  view:
    column:
      button "Ask" press=ask
      list role="listbox" virtualized=true height=96 estimated-item-height=24:
        for n in range(200) key=n:
          button `Town ${n}` role="option" height=24 disabled=(n < 60)
      dialog id="card" aria-label="Card" width=200:
        button "First"
        button "Last"
"#,
    );
    walk(
        &mut display,
        &[
            ("Tab", "Ask"),
            ("Enter", "First"),
            ("Tab", "Last"),
            ("Tab", "First"),
            ("shift+Tab", "Last"),
        ],
    );
}

/// The summary takes the focus, although a neighbour outside the section still shows.
#[test]
fn a_section_that_closes_in_a_toolbar_gives_the_focus_to_its_summary() {
    let mut display = open(
        r#"component App:
  state unfolded = true
  action follow(e: ToggleEvent):
    unfolded = e.newState == "open"
  action shut:
    unfolded = false
  view:
    row role="toolbar" aria-label="Format":
      button "Bold"
      details open=unfolded toggle=follow:
        summary "More" testId="More"
        button "Fold" press=shut
      button "Code"
"#,
    );
    walk(
        &mut display,
        &[
            ("Tab", "Bold"),
            ("ArrowRight", "More"),
            ("ArrowRight", "Fold"),
            ("Enter", "More"),
            ("ArrowRight", "Code"),
        ],
    );
}

#[test]
fn a_toolbar_in_an_inert_box_keeps_its_tab_stop() {
    let mut display = open(
        r#"component App:
  state off = false
  action turn:
    off = !off
  view:
    column:
      column inert=off:
        row role="toolbar" aria-label="Format":
          button "Bold"
          button "Italic"
      button "Turn" press=turn
"#,
    );
    walk(
        &mut display,
        &[
            ("Tab", "Bold"),
            ("ArrowRight", "Italic"),
            ("Tab", "Turn"),
            ("Enter", "Turn"),
            ("Tab", "Turn"),
            ("Enter", "Turn"),
            ("Tab", "Italic"),
        ],
    );
}

#[test]
fn a_toolbar_whose_controls_were_all_off_starts_again() {
    let mut display = open(
        r#"component App:
  state busy = false
  action turn:
    busy = !busy
  view:
    column:
      row role="toolbar" aria-label="Format":
        button "Bold" disabled=busy
        button "Italic" disabled=busy
      button "Turn" press=turn
"#,
    );
    walk(
        &mut display,
        &[
            ("Tab", "Bold"),
            ("ArrowRight", "Italic"),
            ("Tab", "Turn"),
            ("Enter", "Turn"),
            ("Enter", "Turn"),
            ("shift+Tab", "Bold"),
        ],
    );
}

#[test]
fn a_toolbar_under_another_page_keeps_its_tab_stop() {
    let mut display = open(
        r#"routes nav:
  home "/" Home:
    edit "/edit" Edit
component App:
  action edit:
    nav = push(nav, "/edit")
  view:
    column width="100%" height="100%":
      button "Edit" press=edit
      outlet
component Home:
  view:
    row role="toolbar" aria-label="Format":
      button "Bold"
      button "Italic"
component Edit:
  view:
    button "Inside"
"#,
    );
    walk(
        &mut display,
        &[
            ("Tab", "Edit"),
            ("Tab", "Bold"),
            ("ArrowRight", "Italic"),
            ("shift+Tab", "Edit"),
            ("Enter", "Edit"),
            ("Tab", "Inside"),
            ("BrowserBack", "nothing"),
            ("Tab", "Edit"),
            ("Tab", "Italic"),
        ],
    );
}

/// The cells stay in their columns when one row scrolls sideways, which starts at its right end.
#[test]
fn a_right_to_left_grid_moves_by_what_shows() {
    let mut display = open(
        r#"component App:
  view:
    column width=200 direction="rtl":
      scroll role="grid" aria-label="Wide" overflow-x="hidden" overflow-y="auto" height=120 align-items="flex-start":
        row role="row" width=300 height=40:
          for name in ["One", "Two"] key=name:
            button name role="gridcell" width=100 height=30
        scroll role="row" display="flex" flex-direction="row" overflow-x="auto" overflow-y="hidden" width=200 height=40:
          for name in ["Three", "Four", "Five"] key=name:
            button name role="gridcell" width=100 height=30 flex-shrink=0
"#,
    );
    walk(
        &mut display,
        &[
            ("Tab", "One"),
            ("ArrowLeft", "Two"),
            ("ArrowRight", "One"),
            ("ArrowDown", "Three"),
            ("ArrowLeft", "Four"),
            ("ArrowUp", "Two"),
        ],
    );
}

#[test]
fn a_grid_scrolls_with_the_keys_and_not_with_a_row_that_scrolls_away() {
    let mut display = open(
        r#"component App:
  view:
    list role="grid" aria-label="Log" virtualized=true height=120 estimated-item-height=24:
      for n in range(300) key=n:
        row role="row" height=24:
          button `Line ${n}` role="gridcell" height=24
"#,
    );
    walk(&mut display, &[("Tab", "Line 0")]);
    for n in 1..12 {
        key(&mut display, "ArrowDown");
        assert_eq!(focused(&display), format!("Line {n}"));
    }
    let offset = |display: &Display<Standard>| {
        let shown = display.host.presented().unwrap();
        shown.scrollers.iter().map(|s| s.offset).fold(0., f32::max)
    };
    assert!(offset(&display) > 0.);
    // The focus goes to a row nearby when its row leaves, and the page stays with the wheel.
    let start = offset(&display);
    for turn in 1..40 {
        send(&mut display, Input::Wheel(50, 50, 40.));
        show(&mut display);
        assert_eq!(offset(&display), start + 40. * turn as f32, "turn {turn}");
        assert!(focused(&display).starts_with("Line "), "turn {turn}");
    }
    assert_ne!(focused(&display), "Line 11");
}

#[test]
fn a_turned_toolbar_takes_the_other_arrows_and_says_so() {
    let mut display = open(
        r#"component App:
  state upright = false
  action turn:
    upright = !upright
  view:
    row role="toolbar" aria-label="Tools" aria-orientation=(upright ? "vertical" : "horizontal"):
      button "Turn" press=turn
      button "Two"
"#,
    );
    let watch = display.targets().watch();
    let upright = |tree: &exact_windows::tree::Tree| {
        let bar = tree.items.iter().find(|e| e.name == "Tools").unwrap();
        bar.state & exact_scene::state::VERTICAL != 0
    };
    walk(&mut display, &[("Tab", "Turn"), ("ArrowDown", "Turn")]);
    assert!(!upright(&watch.tree()));
    walk(&mut display, &[("Enter", "Turn"), ("ArrowDown", "Two")]);
    walk(&mut display, &[("ArrowRight", "Two"), ("ArrowUp", "Turn")]);
    assert!(upright(&watch.tree()));
}

#[test]
fn radio_arrows_press_once_and_tab_enters_at_the_checked_button() {
    let mut display = open(
        r#"component App:
  state tool = "Pen"
  state log = ""
  action choose(name: string):
    tool = name
    log = log + name
  action own(key: string):
    if key == "ArrowRight":
      log = log + "own"
  view:
    column:
      row role="radiogroup" aria-label="Tools":
        button "Move" role="radio" aria-checked=(tool == "Move") press=choose("Move")
        button "Off" role="radio" aria-checked=false disabled=true press=choose("Off")
        button "Pen" background-color="transparent" role="radio" aria-checked=(tool == "Pen") press=choose("Pen")
        button "Line" role="radio" aria-checked=(tool == "Line") press=choose("Line")
      row role="radiogroup" aria-label="Widths" direction="rtl":
        button "Thin" role="radio" aria-checked=false press=choose("Thin")
        button "Mid" role="radio" aria-checked=false press=choose("Mid")
        button "Wide" role="radio" aria-checked=false press=choose("Wide")
      row role="radiogroup" aria-label="Own" keydown=own:
        button "A" role="radio" aria-checked=true
        button "B" role="radio" aria-checked=false press=choose("B")
      text log testId="log"
"#,
    );
    walk(
        &mut display,
        &[
            ("Tab", "Pen"),
            ("Tab", "Thin"),
            ("shift+Tab", "Pen"),
            ("Home", "Pen"),
            ("End", "Pen"),
            ("ArrowLeft", "Move"),
            ("ArrowRight", "Pen"),
            ("ArrowDown", "Line"),
            ("ArrowRight", "Move"),
            ("ArrowUp", "Line"),
            ("Tab", "Thin"),
            ("ArrowLeft", "Mid"),
            ("ArrowRight", "Thin"),
            ("ArrowRight", "Wide"),
            ("Tab", "A"),
            ("ArrowRight", "A"),
            ("Tab", "B"),
            ("shift+Tab", "A"),
            ("shift+Tab", "Thin"),
            ("shift+Tab", "Move"),
        ],
    );
    assert_eq!(
        display.host.text("log").unwrap(),
        "MovePenLineMoveLineMidThinWideown"
    );
}

#[test]
fn seeded_radio_arrows_stop_at_a_box_or_a_text_with_a_press() {
    let radio = r#"role="radio" aria-checked=(size == name) press=pick(name) width=40 height=30 testId=name"#;
    for radio in [
        format!("row {radio}:\n            text name"),
        format!("text name {radio}"),
    ] {
        let page = r#"component App:
  state size = "A"
  action pick(name: string):
    size = name
  view:
    column:
      row role="radiogroup" aria-label="Size":
        for name in ["A", "B", "C"] key=name:
          RADIO
      button "After"
      text size testId="size"
"#;
        let mut display = open(&page.replace("RADIO", &radio));
        walk(
            &mut display,
            &[("Tab", "A"), ("ArrowRight", "B"), ("ArrowRight", "C")],
        );
        assert_eq!(display.host.text("size").unwrap(), "C");
        // The group is one Tab stop.
        walk(&mut display, &[("Tab", "After"), ("shift+Tab", "C")]);
    }
}

#[test]
fn keys_move_between_the_texts_of_a_listbox() {
    let mut display = open(
        r#"component App:
  state fruit = "Apple"
  action pick(name: string):
    fruit = name
  view:
    column:
      column role="listbox" aria-label="Fruit":
        for name in ["Apple", "Pear", "Plum"] key=name:
          text name role="option" aria-selected=(fruit == name) press=pick(name) testId=name
      button "After"
      text fruit testId="fruit"
"#,
    );
    let steps = [("Tab", "Apple"), ("ArrowDown", "Pear"), ("End", "Plum")];
    walk(&mut display, &steps);
    assert_eq!(display.host.text("fruit").unwrap(), "Apple");
    walk(
        &mut display,
        &[("Enter", "Plum"), ("Tab", "After"), ("shift+Tab", "Plum")],
    );
    assert_eq!(display.host.text("fruit").unwrap(), "Plum");
}

#[test]
fn keys_move_in_a_virtual_list() {
    let mut display = open(
        r#"component App:
  state picked = 0
  action pick(i: number):
    picked = i
  view:
    list virtualized=true role="listbox" height=120 estimated-item-height=40:
      for i in range(500) key=i:
        button (i == 400 || i == 401 ? "Zoom" : i.toString()) testId=i.toString() height=40 role="option" disabled=(i == 499 || i == 400) press=pick(i)
"#,
    );
    walk(
        &mut display,
        &[
            ("Tab", "0"),
            ("PageDown", "2"),
            ("PageUp", "0"),
            ("End", "498"),
            ("Home", "0"),
            ("z", "401"),
        ],
    );
}

#[test]
fn keys_move_in_an_ordinary_scroll_with_listitem_wrappers() {
    let mut display = open(
        r#"component App:
  view:
    scroll role="listbox" height=120:
      for name in ["Apple", "Pear", "Plum"] key=name:
        row role="listitem":
          button name role="option"
"#,
    );
    walk(
        &mut display,
        &[
            ("Tab", "Apple"),
            ("End", "Plum"),
            ("Home", "Apple"),
            ("p", "Pear"),
        ],
    );
}

#[test]
fn keys_move_in_a_virtual_list_with_nested_items() {
    let mut display = open(
        r#"component App:
  view:
    list virtualized=true role="tree" height=120 estimated-item-height=40:
      for name in ["Apple", "Pear", "Plum"] key=name:
        column role="group" height=40:
          button name role="treeitem"
"#,
    );
    walk(
        &mut display,
        &[
            ("Tab", "Apple"),
            ("End", "Plum"),
            ("Home", "Apple"),
            ("p", "Pear"),
        ],
    );
}

#[test]
fn keys_move_in_a_virtual_list_after_a_change_of_focus() {
    let mut display = open(
        r#"component App:
  view:
    list virtualized=true role="listbox" height=120 estimated-item-height=40:
      for name in ["Apple", "Pear", "Plum", "Berry"] key=name:
        button name testId=name role="option" height=40
"#,
    );
    walk(
        &mut display,
        &[("Tab", "Apple"), ("p", "Pear"), ("l", "Plum")],
    );
    let apple = display.host.find("Apple").unwrap();
    display.host.focus_by_press(apple);
    walk(&mut display, &[("b", "Berry")]);
}
