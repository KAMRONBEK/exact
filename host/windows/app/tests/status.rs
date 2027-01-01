//! Buttons in the notification area, as the page's thread reads them (LLP 1271.005 D7).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{
    status::{Face, Status},
    Display, Input,
};
use exact_windows_app::Standard;
use support::*;

const PAGE: &str = r##"component App:
  state pinned = false
  state muted = false
  state locked = false
  state placed = true
  action pin:
    pinned = !pinned
  action mute:
    muted = !muted
  action lock:
    locked = !locked
  action place:
    placed = !placed
  view:
    column gap=8 align-items="start":
      if placed:
        button -exact-menu="status" press=pin title="Pin it" disabled=locked testId="pin":
          text (pinned ? "Pinned" : "Pin")
      button -exact-menu="status" popovertarget="tools" aria-label="Tools" testId="tools":
        image "symbol:star"
      column id="tools" popover="auto" role="menu":
        button press=mute popovertarget="tools" popovertargetaction="hide" aria-checked=muted:
          text (muted ? "Resume" : "Mute")
        hr
        button press=pin popovertarget="tools" popovertargetaction="hide" disabled=muted:
          text "Pin message"
        button commandfor="about" command="show-modal":
          text "About"
      dialog id="about" aria-label="About":
        text "Version 1"
      button press=lock testId="lock":
        text "Lock"
      button press=place testId="place":
        text "Place"
      text `${pinned} ${muted}` testId="said"
"##;

/// Each row's name, its mark and whether a person can pick it.
fn rows(status: &Status) -> Vec<String> {
    let row = |r: &Option<exact_windows::status::Row>| match r {
        None => "-".into(),
        Some(r) => format!(
            "{}{}{}",
            if r.checked { "*" } else { "" },
            r.name,
            if r.enabled { "" } else { " off" }
        ),
    };
    status.menu.iter().map(row).collect()
}

fn pick(display: &mut Display<Standard>, at: usize, row: Option<usize>) {
    let status = &display.host.statuses()[at];
    let row = row.map_or(&status.button, |row| status.menu[row].as_ref().unwrap());
    let (node, generation) = (row.node, row.generation);
    display.host.press_placed(node, generation).unwrap();
    show(display);
}

#[test]
fn seeded_a_placed_button_leaves_the_page_and_answers_with_its_menu() {
    let mut display = open(PAGE);
    let watch = display.targets().watch();
    let page = |display: &mut Display<Standard>| {
        show(display);
        let items = watch.tree().items.clone();
        items.into_iter().map(|i| i.name).collect::<Vec<_>>()
    };
    assert_eq!(page(&mut display), ["Lock", "Place", "false false"]);
    let [pin, tray] = display.host.statuses() else {
        panic!("two placed buttons");
    };
    assert_eq!(
        (&*pin.button.name, &*pin.tip, pin.acts),
        ("Pin", "Pin it", true)
    );
    assert_eq!((&*tray.tip, tray.acts), ("Tools", false));
    assert_eq!(rows(pin), [""; 0]);
    assert_eq!(rows(tray), ["Mute", "-", "Pin message", "About"]);

    pick(&mut display, 0, None);
    assert_eq!(display.host.statuses()[0].button.name, "Pinned");
    pick(&mut display, 1, Some(0));
    assert_eq!(
        rows(&display.host.statuses()[1]),
        ["*Resume", "-", "Pin message off", "About"]
    );
    // The row was enabled when the menu opened.
    pick(&mut display, 1, Some(2));
    assert_eq!(display.host.text("said").as_deref(), Some("true true"));
    pick(&mut display, 1, Some(3));
    assert!(page(&mut display).contains(&"Version 1".into()));

    // The dialog stops the page behind it, and the icons are not in the page.
    let tray = &display.host.statuses()[1];
    assert_eq!(rows(tray), ["*Resume", "-", "Pin message off", "About"]);
    pick(&mut display, 0, None);
    pick(&mut display, 1, Some(0));
    assert_eq!(display.host.text("said").as_deref(), Some("false false"));
}

#[test]
fn seeded_a_placed_button_takes_no_room_in_the_page() {
    let source = r##"component App:
  view:
    column gap=8:
      text "First"
      button "Item" -exact-menu="status" width=30 height=30
      text "Next" testId="next"
"##;
    let item = source.lines().find(|line| line.contains("Item")).unwrap();
    let next = |source: &str| bounds(&open(source), "next");
    assert_eq!(next(source), next(&source.replace(item, "")));
}

#[test]
fn seeded_a_button_that_changed_or_left_takes_no_press() {
    let mut display = open(PAGE);
    let old = display.host.statuses()[0].button.clone();
    click(&mut display, "lock");
    assert!(!display.host.statuses()[0].button.enabled);
    pick(&mut display, 0, None);
    click(&mut display, "lock");
    click(&mut display, "place");
    assert_eq!(display.host.statuses().len(), 1);
    display.host.press_placed(old.node, old.generation).unwrap();
    click(&mut display, "place");
    let new = display.host.statuses()[0].button.clone();
    assert_ne!((new.node, new.generation), (old.node, old.generation));
    display.host.press_placed(old.node, old.generation).unwrap();
    show(&mut display);
    assert_eq!(display.host.text("said").as_deref(), Some("false false"));
}

#[test]
fn seeded_an_icon_shows_the_buttons_own_picture() {
    let source = |child: &str| {
        format!("component App:\n  view:\n    column color=\"#112233\":\n      button -exact-menu=\"status\" aria-label=\"A\":\n        {child}\n")
    };
    let face = |child: &str, ink| {
        let display = open(&source(child));
        let status = display.host.statuses()[0].clone();
        display.host.status_face(&status, 16, ink, true)
    };
    let colours = |face| {
        let Some(Face::Drawn(picture)) = face else {
            panic!("a drawing");
        };
        assert_eq!((picture.width, picture.height), (16, 16));
        let mut solid: Vec<_> = picture
            .pixels
            .iter()
            .filter(|p| **p & 255 == 255)
            .copied()
            .collect();
        solid.sort_unstable();
        solid.dedup();
        solid
    };
    // The page's own colour would be lost on a dark taskbar.
    assert_eq!(
        colours(face("image \"symbol:star\"", 0xffffffff)),
        [0xffffffff]
    );
    assert_eq!(
        colours(face("image \"symbol:star\"", 0x000000ff)),
        [0x000000ff]
    );
    let svg = "svg viewBox=\"0 0 16 16\":\n          path d=\"M2 2H14V10H2Z\" fill=\"#ff0000\"";
    assert_eq!(colours(face(svg, 0xffffffff)), [0xff0000ff]);
    let picture = Face::Given("assets/sample.png".into());
    assert_eq!(
        face("image \"assets/sample.png\"", 0xffffffff),
        Some(picture)
    );
    assert_eq!(face("text \"A\"", 0xffffffff), None);
}

#[test]
fn seeded_a_button_is_placed_unless_the_app_hides_it() {
    let count = |box_style: &str| {
        let display = open(&format!(
            "component App:\n  view:\n    column{box_style}:\n      button -exact-menu=\"status\" aria-label=\"A\":\n        svg viewBox=\"0 0 16 16\":\n          path d=\"M2 2H14V10H2Z\"\n"
        ));
        display.host.statuses().len()
    };
    // The drawing has no size, and so the button has none.
    assert_eq!(count(""), 1);
    assert_eq!(count(" display=\"none\""), 0);
}

#[test]
fn a_choice_in_the_notification_area_brings_the_window_to_its_picker() {
    let mut display = open(
        r#"component App:
  state quiet = false
  action choose:
    showPicker("docs")
  action hush:
    quiet = true
  view:
    column:
      button "Import" -exact-menu="file" press=choose testId="import"
      button -exact-menu="status" popovertarget="tools" aria-label="Tools":
        image "symbol:star"
      column id="tools" popover="auto" role="menu":
        button "Add a file" press=choose popovertarget="tools" popovertargetaction="hide"
        button "Quiet" press=hush disabled=quiet popovertarget="tools" popovertargetaction="hide"
      input id="docs" type="file" display="none" aria-label="Document"
"#,
    );
    show(&mut display);
    display.host.take_window();
    pick(&mut display, 0, Some(1));
    assert_eq!(display.host.take_window(), None);
    pick(&mut display, 0, Some(0));
    assert_eq!(display.host.take_window(), Some(true));
    assert!(display.host.take_file().is_some());
    // The window is in front for a choice in its own menu bar.
    let import = display.host.find("import").unwrap();
    display.host.press(import).unwrap();
    show(&mut display);
    assert_eq!(display.host.take_window(), None);
    assert!(display.host.take_file().is_some());
}

const HIDDEN: &str = r##"component App:
  state open = false
  action unseen:
    showPicker("tint")
  action list:
    open = true
    showPicker("kind")
  view:
    column:
      button -exact-menu="status" popovertarget="tools" aria-label="Tools":
        image "symbol:star"
      column id="tools" popover="auto" role="menu":
        button "Color" press=unseen popovertarget="tools" popovertargetaction="hide"
        button "Kind" press=list popovertarget="tools" popovertargetaction="hide"
      column display=(open ? "flex" : "none"):
        input id="tint" type="color" value="#336699" aria-label="Tint"
      if open:
        select id="kind" value="tea" aria-label="Kind" testId="kind":
          option "Tea" value="tea"
"##;

#[test]
fn a_choice_for_a_picker_that_cannot_open_leaves_the_window_away() {
    let mut display = open(HIDDEN);
    display.host.take_window();
    pick(&mut display, 0, Some(0));
    assert_eq!(display.host.take_window(), None);
    assert_eq!(display.host.take_opened(), None);
}

/// The menu no longer has the row once its action has run.
#[test]
fn a_choice_that_removes_its_own_row_brings_the_window_to_its_picker() {
    let mut display = open(
        r#"component App:
  state asked = false
  action choose:
    asked = true
    showPicker("docs")
  view:
    column:
      button -exact-menu="status" popovertarget="tools" aria-label="Tools":
        image "symbol:star"
      column id="tools" popover="auto" role="menu":
        if !asked:
          button "Add a file" press=choose popovertarget="tools" popovertargetaction="hide"
        button "Add another" press=choose popovertarget="tools" popovertargetaction="hide"
      input id="docs" type="file" display="none" aria-label="Document"
"#,
    );
    for rows in [2, 1] {
        assert_eq!(display.host.statuses()[0].menu.len(), rows);
        display.host.take_window();
        pick(&mut display, 0, Some(0));
        assert_eq!(display.host.take_window(), Some(true), "{rows} rows");
        assert!(display.host.take_file().is_some(), "{rows} rows");
    }
}

/// The list opens at the box that the returned window has painted.
#[test]
fn a_choice_opens_a_list_that_it_mounts_in_a_minimized_window() {
    let mut display = open(HIDDEN);
    display.host.take_window();
    send(&mut display, Input::Size(0, 0));
    pick(&mut display, 0, Some(1));
    assert_eq!(display.host.take_window(), Some(true));
    send(&mut display, Input::Size(320, 200));
    let kind = display.host.find("kind").unwrap();
    let painted = display.host.presented().unwrap();
    let mut controls = painted.controls.iter();
    let place = controls.find(|c| c.node == kind).expect("a painted list");
    assert!(!place.rect.intersect(place.clip).is_empty());
    assert_eq!(display.host.take_opened(), Some(kind));
}

/// The window comes back for a picker that opens, and for no other.
#[test]
fn a_choice_raises_the_window_exactly_for_a_picker_that_opens() {
    const OPTION: &str = ":\n          option \"A\" value=\"a\"";
    let cases = [
        ("", "", true),
        ("", "disabled=true", false),
        ("inert=true", "", false),
        ("visibility=\"hidden\"", "", false),
    ];
    for (field, option) in [
        (r##"input type="file""##, ""),
        (r##"input type="color" value="#336699""##, ""),
        (r##"select value="a""##, OPTION),
    ] {
        for (around, own, opens) in cases {
            for asks in [false, true] {
                let source = format!(
                    r#"component App:
  action choose:
    showPicker("it")
  action ask:
    showModal("ask")
  view:
    column:
      button "Ask" press=ask testId="ask"
      button -exact-menu="status" popovertarget="tools" aria-label="Tools":
        image "symbol:star"
      column id="tools" popover="auto" role="menu":
        button "Choose" press=choose popovertarget="tools" popovertargetaction="hide"
      dialog id="ask" aria-label="Ask":
        text "Sure?"
      column {around}:
        {field} id="it" aria-label="It" {own}{option}
"#
                );
                let mut display = open(&source);
                show(&mut display);
                if asks {
                    let ask = display.host.find("ask").unwrap();
                    display.host.press(ask).unwrap();
                    show(&mut display);
                }
                display.host.take_window();
                pick(&mut display, 0, Some(0));
                // A file dialog needs no control in the page.
                let unseen = around.starts_with("visibility") && field.contains("file");
                // A list behind a dialog has no place in the window.
                let opens = (opens || unseen) && !(asks && !option.is_empty());
                let case = format!("{field} {around} {own}, behind a dialog: {asks}");
                let raised = display.host.take_window();
                assert_eq!(raised, opens.then_some(true), "{case}");
                let file = display.host.take_file().is_some();
                let colour = display.host.take_colour().is_some();
                let list = display.host.take_opened().is_some();
                assert_eq!(file || colour || list, opens, "{case}");
            }
        }
    }
}

#[test]
fn a_tray_row_uses_the_symbol_as_its_menu_mask() {
    let page = PAGE.replace(
        r#"text (muted ? "Resume" : "Mute")"#,
        r#"svg width=24 height=24 viewBox="0 0 24 24" fill="red":
            rect x=0 y=0 width=24 height=24
          image "symbol:add" alt="" aria-hidden=true
          text (muted ? "Resume" : "Mute")"#,
    );
    let display = open(&page);
    let status = &display.host.statuses()[1];
    let row = status.menu[0].as_ref().unwrap();
    let Some(Face::Drawn(mask)) = display.host.row_symbol(row, 32) else {
        panic!("missing symbol")
    };
    assert!(mask.pixels.contains(&0xffffffff));
}
