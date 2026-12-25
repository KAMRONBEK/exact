//! Buttons that the menu bar repeats, as the page's thread reads them (LLP 1271.005 D8).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{Display, Held, Input};
use exact_windows_app::Standard;
use support::*;

const PAGE: &str = r##"component App:
  state said = ""
  state clean = true
  state wide = false
  action say(what: string):
    said = what
    clean = false
  action widen:
    wide = !wide
  view:
    column gap=8 align-items="start":
      button "New" -exact-menu="file" aria-keyshortcuts="Control+N" press=say("new")
      button "Save" -exact-menu="file separator" aria-keyshortcuts="Meta+S Control+S" disabled=clean press=say("save")
      button "Options" -exact-menu="app" press=say("options")
      button "Zoom in" -exact-menu="view" aria-keyshortcuts="Control+=" press=say("zoom")
      button "Wide" -exact-menu="view" aria-keyshortcuts="F6" aria-pressed=wide press=widen
      button "Repeat" -exact-menu="dock menu(Tool box) separator" aria-keyshortcuts="Control+N K" press=say("repeat")
      if wide:
        button "Minimize" -exact-menu="window" press=say("small")
      button "Hidden" -exact-menu="go" display="none" press=say("hidden")
      button "Quiet" -exact-menu="none" aria-keyshortcuts="Control+Shift+Q" press=say("quiet")
      button "Dock" -exact-menu="dock" press=say("dock")
      button "About" -exact-menu="about" commandfor="about" command="show-modal"
      dialog id="about" aria-label="About":
        text "Version 1"
        button "Copy version" -exact-menu="edit" press=say("version")
      text said testId="said"
"##;

/// Each command as `Menu: name (keys)`, with a line before a section.
fn bar(display: &Display<Standard>) -> Vec<String> {
    let commands = display.host.bar().into_iter();
    let row = |c: exact_windows::bar::Command| {
        format!(
            "{}{}: {}{}{}{}",
            if c.section { "-" } else { "" },
            c.menu,
            if c.row.checked { "*" } else { "" },
            c.row.name,
            c.keys
                .first()
                .map_or(String::new(), |keys| format!(" ({keys})")),
            if c.row.enabled { "" } else { " off" }
        )
    };
    commands.map(row).collect()
}

fn pick(display: &mut Display<Standard>, name: &str) {
    let all = display.host.bar();
    let row = &all.iter().find(|c| c.row.name == name).unwrap().row;
    display.host.press_placed(row.node, row.generation).unwrap();
    show(display);
}

fn said(display: &Display<Standard>) -> String {
    display.host.text("said").unwrap_or_default()
}

#[test]
fn seeded_the_bar_repeats_the_pages_buttons_in_their_menus() {
    let mut display = open(PAGE);
    let page = [
        "File: New (Ctrl+N)",
        "-File: Save (Ctrl+S) off",
        "File: Options",
        "View: Zoom in (Ctrl+=)",
        "View: Wide (F6)",
        "-Tool box: Repeat (K)",
        "Help: About",
    ];
    assert_eq!(bar(&display), page);
    // The page keeps its button.
    middle_of(&display, "New");
    pick(&mut display, "Save");
    assert_eq!(said(&display), "");
    pick(&mut display, "Options");
    assert_eq!(said(&display), "options");
    pick(&mut display, "Wide");
    let wide = bar(&display);
    assert_eq!(wide[1], "-File: Save (Ctrl+S)");
    assert_eq!(wide[4], "View: *Wide (F6)");
    assert!(wide.contains(&"Window: Minimize".into()), "{wide:?}");
}

#[test]
fn seeded_an_open_dialog_takes_the_menu_bar_from_the_page_behind_it() {
    let mut display = open(PAGE);
    let old = display.host.bar();
    pick(&mut display, "About");
    let open = bar(&display);
    let (behind, inside): (Vec<_>, Vec<_>) = open.iter().partition(|row| row.ends_with(" off"));
    assert_eq!(inside, ["Edit: Copy version"]);
    // The keys of the page behind it do nothing now.
    assert!(behind.contains(&&"File: New off".into()), "{behind:?}");
    assert_eq!(behind.len(), old.len());
    let options = &old.iter().find(|c| c.row.name == "Options").unwrap().row;
    let (node, generation) = (options.node, options.generation);
    display.host.press_placed(node, generation).unwrap();
    show(&mut display);
    assert_eq!(said(&display), "");
    pick(&mut display, "Copy version");
    assert_eq!(said(&display), "version");
}

#[test]
fn seeded_the_keys_that_a_menu_names_press_its_button() {
    let mut display = open(PAGE);
    let control = Held {
        control: true,
        ..Held::default()
    };
    let shifted = Held {
        shift: true,
        ..control
    };
    for (key, held, answer) in [
        ("n", control, "new"),
        ("s", control, "save"),
        ("=", control, "zoom"),
        ("k", Held::default(), "repeat"),
        ("q", shifted, "quiet"),
    ] {
        send(&mut display, Input::Stroke(key, held, false));
        show(&mut display);
        assert_eq!(said(&display), answer);
    }
}

#[test]
fn seeded_a_system_word_loses_its_keys_and_its_mark() {
    let plain = exact_windows::bar::plain;
    assert_eq!(plain("Schl&ie\u{df}en\tAlt+F4"), "Schlie\u{df}en");
    assert_eq!(
        plain("\u{9589}\u{3058}\u{308b}(&C)\tAlt+F4"),
        "\u{9589}\u{3058}\u{308b}"
    );
}

fn middle_of(display: &Display<Standard>, name: &str) {
    let shown = &display.host.presented().unwrap().controls;
    let named = |node| display.host.view().snapshot.name(node);
    assert!(shown.iter().any(|c| named(c.node).as_deref() == Some(name)));
}
