//! Buttons in the notification area, as the page's thread reads them (LLP 1271.005 D7).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{
    status::{Face, Status},
    Display,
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
