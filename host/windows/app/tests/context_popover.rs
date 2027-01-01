//! The menu that `contextPopover` names, without a window (LLP 1271.005 D13). Chromium gives the
//! same events for `fixtures/context.contract`, except where a test says otherwise.
#![cfg(feature = "standard")]
mod support;
use exact_windows::{
    popover::{Edge, Shown},
    Display, Held, Input, PointerType,
};
use exact_windows_app::Standard;
use support::*;

const PAGE: &str = include_str!("fixtures/context.contract");

fn right(x: i32, y: i32) -> Input {
    Input::Context(Some((x, y)), Held::default(), PointerType::Mouse)
}

/// The Menu key and Shift+F10.
fn key() -> Input {
    Input::Context(None, Held::default(), PointerType::Mouse)
}

/// Where an element stands, if the last frame shows it at all.
fn shown(d: &mut Display<Standard>, name: &str) -> Option<[i32; 4]> {
    let node = d.host.find(name)?;
    d.host.keep_places(true);
    d.host.present(d.host.stage()).unwrap();
    let places = &d.host.presented()?.places;
    let place = places.iter().find(|c| c.node == node)?;
    let r = place.rect.intersect(place.clip);
    (!r.is_empty()).then_some([r.x, r.y, r.w, r.h])
}

fn ask(d: &mut Display<Standard>, name: &str) -> Option<Shown> {
    let [x, y, w, h] = shown(d, name).unwrap();
    let (x, y) = (x + w / 2, y + h / 2);
    send(d, right(x, y));
    d.popover()
}

fn log(d: &Display<Standard>) -> String {
    d.host.text("log").unwrap_or_default().trim_end().to_owned()
}

/// The system closed the menu, and the person picked the named row or none.
fn close(d: &mut Display<Standard>, menu: &Shown, row: Option<&str>) {
    let inner = menu.menu.children.iter().flat_map(|c| &c.rows);
    let mut rows = menu.menu.rows.iter().chain(inner).flatten();
    let picked = row.map(|name| rows.find(|r| r.name == name).unwrap());
    let picked = picked.map(|r| (r.node, r.generation));
    d.host.close_menu(menu.menu.serial, picked).unwrap();
    show(d);
}

#[test]
fn seeded_a_secondary_click_runs_the_closest_action_and_opens_the_closest_menu() {
    for (name, heard) in [
        ("go", Some("card open")),
        // A disabled button leaves the click to the element around it. A web page opens the
        // menu that the button names.
        ("off", Some("card open")),
        ("bare", Some("open")),
        // The action of an inner element runs with the menu of an outer one.
        ("action", Some("action open")),
        // An empty name keeps the menu around it closed.
        ("empty", None),
        ("kept", None),
        // The action changed the menu, or took the element away.
        ("leaves", None),
        ("clear", None),
    ] {
        let mut d = open(PAGE);
        let menu = ask(&mut d, name);
        // On a web page the action of `kept` does not hold the menu back.
        assert_eq!(menu.is_some(), heard.is_some(), "{name}");
        let said = heard.unwrap_or(match name {
            "kept" => "keep",
            "leaves" => "leave",
            _ => "",
        });
        assert_eq!(log(&d), said, "{name}");
    }
}

/// Chromium opens the menu that the element names after its action.
#[test]
fn seeded_an_action_that_names_another_menu_opens_none() {
    let mut d = open(PAGE);
    assert_eq!(ask(&mut d, "renames"), None);
    assert_eq!(log(&d), "rename");
    // The next click opens that one.
    let menu = ask(&mut d, "renames").unwrap();
    assert_eq!(menu.menu.rows[0].as_ref().unwrap().name, "Other");
}

#[test]
fn seeded_a_menu_stands_at_the_layout_pixel_under_the_pointer() {
    for (dpi, scale) in [(96, 1), (192, 2), (288, 3)] {
        let mut d = open(PAGE);
        let size = (SIZE.0 * scale as u32, SIZE.1 * scale as u32);
        send(&mut d, Input::Resize(size, dpi));
        show(&mut d);
        for pointer in [PointerType::Mouse, PointerType::Pen, PointerType::Touch] {
            let at = (30 * scale, 50 * scale);
            // The last pixel of the window in that layout pixel.
            let last = (at.0 + scale - 1, at.1 + scale - 1);
            send(&mut d, Input::Context(Some(last), Held::default(), pointer));
            let menu = d.popover().unwrap();
            assert_eq!(menu.across, (at.0, Edge::Near));
            assert_eq!(menu.down, (at.1, Edge::Near));
            assert_eq!(menu.beside, None);
            // A press on the element closes the menu and still counts there.
            assert_eq!((menu.opener.w, menu.opener.h), (0, 0));
        }
    }
}

#[test]
fn seeded_a_key_opens_the_menu_at_the_part_of_the_focused_control_that_shows() {
    let mut d = open(PAGE);
    // Without a focus there is nothing to ask.
    send(&mut d, key());
    assert_eq!(d.popover(), None);
    let deep = d.host.find("deep").unwrap();
    d.host.set_focus(Some(deep));
    show(&mut d);
    let [x, y, w, h] = bounds(&d, "deep");
    send(&mut d, key());
    let menu = d.popover().unwrap();
    assert_eq!(menu.across, (x, Edge::Near));
    assert_eq!(menu.down, (y + h, Edge::Near));
    let beside = menu.beside.unwrap();
    assert_eq!([beside.x, beside.y, beside.w, beside.h], [x, y, w, h]);
    assert_eq!(log(&d), "open");
    close(&mut d, &menu, None);
    assert_eq!(d.host.focus(), Some(deep));

    // Ten of its pixels are scrolled away.
    send(&mut d, Input::Wheel(x + 5, y + 5, 10.));
    send(&mut d, key());
    let beside = d.popover().unwrap().beside.unwrap();
    assert_eq!([beside.x, beside.y, beside.w, beside.h], [x, y, w, h - 10]);

    // The menu that is open closes, and a control out of view opens none.
    send(&mut d, Input::Wheel(x + 5, y + 5, 60.));
    send(&mut d, key());
    let menu = d.popover().unwrap();
    close(&mut d, &menu, None);
    send(&mut d, key());
    assert_eq!(d.popover(), None);
}

#[test]
fn seeded_a_choice_acts_once_and_keeps_the_focus() {
    let mut d = open(PAGE);
    let clear = d.host.find("clear").unwrap();
    d.host.set_focus(Some(clear));
    let menu = ask(&mut d, "go").unwrap();
    close(&mut d, &menu, Some("Save"));
    close(&mut d, &menu, Some("Save"));
    assert_eq!(log(&d), "card open save closed");
    assert_eq!((d.popover(), d.host.focus()), (None, Some(clear)));

    let menu = ask(&mut d, "bare").unwrap();
    close(&mut d, &menu, Some("Copy"));
    assert_eq!(
        log(&d),
        "card open save closed open copy closed",
        "a submenu"
    );

    // Escape, and a second click at another place.
    let first = ask(&mut d, "go").unwrap();
    let second = ask(&mut d, "bare").unwrap();
    assert_ne!(first.menu.serial, second.menu.serial);
    assert_ne!(first.across, second.across);
    close(&mut d, &first, Some("Save"));
    assert_eq!(d.popover().as_ref(), Some(&second), "an earlier answer");
    close(&mut d, &second, None);
    assert_eq!(d.popover(), None);
    assert!(log(&d).ends_with("closed"));
}

#[test]
fn seeded_a_click_in_a_panel_asks_it_and_the_elements_around_it() {
    for (name, heard) in [("inside", "card open"), ("within", "card open")] {
        let mut d = open(PAGE);
        click(&mut d, "opener");
        assert!(shown(&mut d, name).is_some());
        let menu = ask(&mut d, name).unwrap();
        assert_eq!(log(&d), heard, "{name}");
        // The menu of an element in the panel belongs to it. Another one closes the panel.
        assert_eq!(shown(&mut d, name).is_some(), name == "within");
        close(&mut d, &menu, None);
        assert_eq!(shown(&mut d, name).is_some(), name == "within");
    }
}

#[test]
fn seeded_an_open_menu_follows_the_page() {
    let mut d = open(PAGE);
    ask(&mut d, "leaves");
    let source = PAGE.replace("contextmenu=leave ", "").replace(
        "button \"Clear\" testId=\"clear\" width=100 height=20 press=clear",
        "button \"Clear\" testId=\"clear\" width=100 height=20 press=leave",
    );
    let mut d = open(&source);
    assert!(ask(&mut d, "leaves").is_some());
    // The element leaves while the menu is open.
    let clear = d.host.find("clear").unwrap();
    d.host.press(clear).unwrap();
    show(&mut d);
    assert_eq!(d.popover(), None);
    assert_eq!(log(&d), "open leave closed");

    // A minimized window shows no menu.
    let mut d = open(PAGE);
    ask(&mut d, "go").unwrap();
    assert_eq!(d.settle_popover(true).unwrap(), None);
    assert_eq!(d.popover(), None);
}

/// Chromium opens the page's menu also over the field.
#[test]
fn seeded_a_field_keeps_its_own_menu() {
    let source = PAGE.replace(
        "button \"Go\" testId=\"go\" width=100 height=40 press=note(\"press\")",
        "input value=name aria-label=\"Name\" testId=\"go\" width=100 height=40",
    );
    let mut d = open(&source);
    assert_eq!(ask(&mut d, "go"), None);
    let field = d.host.find("go").unwrap();
    d.host.set_focus(Some(field));
    show(&mut d);
    send(&mut d, key());
    assert_eq!((d.popover(), log(&d).as_str()), (None, ""));
}

/// In Chromium the click goes on from the dialog to the elements around it, and the menu opens.
#[test]
fn seeded_a_page_behind_a_dialog_opens_no_menu() {
    let source = r#"component App:
  action sheet:
    showModal("sheet")
  view:
    column width=400 height=400 contextPopover="page" testId="page":
      button "Open" press=sheet testId="open"
      column id="page" popover="auto" role="menu":
        button "Page"
      dialog id="sheet" aria-label="Sheet" width=200 height=100:
        box testId="inner" width=100 height=40 contextPopover="own"
        column id="own" popover="auto" role="menu":
          button "Own"
"#;
    let mut d = open(source);
    click(&mut d, "open");
    send(&mut d, right(5, 395));
    assert_eq!(d.popover(), None);
    let menu = ask(&mut d, "inner").unwrap();
    assert_eq!(menu.menu.rows[0].as_ref().unwrap().name, "Own");
}
