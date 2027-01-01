//! High contrast and the window's own state (LLP 1271.004 D2, LLP 1271.005 D4).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{
    paint::{self, Contrast, Palette},
    Display, Held, Input,
};
use exact_windows_app::Standard;
use std::{cell::Cell, rc::Rc};
use support::*;

const PAGE: &str = r##"type Page = { platform: string, hasFocus: bool, visibilityState: string }
component App:
  state on = true
  state name = ""
  action turn(v: bool):
    on = v
  action type(v: string):
    name = v
  resource page = exactPage() as shape Page
  view:
    column gap=8 align-items="start" padding=10 background-color="#ffeedd":
      column testId="card" background-color="#224466" border-color="#ff0000" border-width=2 border-style="solid" padding=6:
        text "Card" color="#00ff00" testId="words"
      column testId="bare" width=40 height=20
      button testId="button":
        text "Go"
      button disabled=true testId="off":
        text "Off"
      input type="checkbox" checked=on change=turn aria-label="On" testId="box"
      input type="text" value=name input=type placeholder="Name" aria-label="Name" testId="field"
      text `${page.platform} ${page.hasFocus} ${page.visibilityState}` testId="page"
"##;

/// Colours that no app or shared palette uses.
const SYSTEM: Contrast = Contrast {
    window: 0x101112ff,
    text: 0xfefd01ff,
    link: 0x01fefdff,
    disabled: 0x31fe32ff,
    button: 0x212223ff,
    button_text: 0xfdfe02ff,
    highlight: 0x8a02fdff,
    highlight_text: 0x020304ff,
};

/// The desktop is behind an overlay, so a frame says how much of each pixel is the page's.
#[test]
fn seeded_an_overlay_is_clear_where_the_page_paints_nothing() {
    const OVER: &str = r##"component App:
  state name = ""
  action type(v: string):
    name = v
  view:
    column padding=10 gap=8 align-items="start":
      column testId="solid" width=40 height=20 background-color="#224466"
      column testId="half" width=40 height=20 background-color="#ff000080"
      text "Words" testId="words" color="#000000"
      input type="text" value=name input=type aria-label="Name" testId="field" appearance="none"
"##;
    let mut display = open(OVER);
    let argb = |display: &Display<Standard>, [x, y]: [i32; 2]| {
        let frame = &display.host.presented().unwrap().frame;
        frame.pixel(x, y).unwrap()
    };
    let middle = |display: &Display<Standard>, name| {
        let [x, y, w, h] = bounds(display, name);
        [x + w / 2, y + h / 2]
    };
    assert_eq!(argb(&display, [390, 390]), 0xffff_ffff);
    display.host.clear_ground();
    for contrast in [None, Some(SYSTEM)] {
        display.host.set_contrast(contrast);
        show(&mut display);
        assert_eq!(argb(&display, [390, 390]), 0, "{contrast:?}");
    }
    display.host.set_contrast(None);
    show(&mut display);
    let solid = middle(&display, "solid");
    assert_eq!(argb(&display, solid), 0xff22_4466);
    let half = middle(&display, "half");
    assert_eq!(argb(&display, half), 0x8080_0000);
    // The edge of a letter is partly the desktop's. Black ink adds nothing but cover.
    let [x, y, w, h] = bounds(&display, "words");
    let area = (y..y + h).flat_map(|y| (x..x + w).map(move |x| [x, y]));
    let ink: Vec<u32> = area.map(|at| argb(&display, at)).collect();
    assert!(
        ink.contains(&0) && ink.iter().any(|&p| p != 0),
        "no letters"
    );
    assert!(ink.iter().all(|p| p & 0xff_ffff == 0), "{ink:x?}");

    // A native editor is opaque. It takes the page's colour, not one of a clear pixel.
    click(&mut display, "field");
    let covers = display.host.presented().unwrap().covers.as_ref();
    assert_eq!(covers.expect("a focused field").paper, None);
}

#[test]
fn seeded_high_contrast_replaces_every_colour_and_ends() {
    let mut display = open(PAGE);
    let everything = [0, 0, SIZE.0 as i32, SIZE.1 as i32];
    let before = colours(&display, everything);
    assert!(count(&display, "card", 0x224466) > 100);

    display.host.set_contrast(Some(SYSTEM));
    show(&mut display);
    let known = [
        SYSTEM.window,
        SYSTEM.text,
        SYSTEM.disabled,
        SYSTEM.highlight,
        SYSTEM.highlight_text,
    ];
    let known = known.map(|rgba| rgba >> 8);
    for (colour, _) in colours(&display, bounds(&display, "card")) {
        assert!(known.contains(&colour), "{colour:06x} on the card");
    }
    // The edge stays, in the text's colour.
    let [x, y, _, h] = bounds(&display, "card");
    assert_eq!(pixel(&display, x, y + h / 2), SYSTEM.text >> 8);
    assert!(count(&display, "words", SYSTEM.text >> 8) > 10);
    assert!(count(&display, "button", SYSTEM.button >> 8) > 100);
    assert!(count(&display, "button", SYSTEM.button_text >> 8) > 10);
    assert!(count(&display, "off", SYSTEM.disabled >> 8) > 10);
    assert!(count(&display, "box", SYSTEM.highlight >> 8) > 100);
    assert!(count(&display, "field", SYSTEM.disabled >> 8) > 10, "hint");
    // A box without a ground does not gain one.
    let bare = colours(&display, bounds(&display, "bare"));
    assert_eq!(bare, [(SYSTEM.window >> 8, 800)]);

    display.host.set_contrast(None);
    show(&mut display);
    assert_eq!(colours(&display, everything), before);
}

#[test]
fn seeded_high_contrast_keeps_the_default_dimming_behind_a_dialog() {
    let mut display = open(
        r#"component App:
  view:
    column:
      view width=200 height=80 box-sizing="border-box" border-width=16 border-style="solid" border-color="black"
      button "Plain" commandfor="plain" command="show-modal" testId="plain"
      button "Edit" commandfor="edit" command="show-modal" testId="edit"
      dialog id="plain" aria-label="Plain":
        text "Plain"
      dialog id="edit" aria-label="Edit" color-scheme="dark":
        ::backdrop:
          background-color="light-dark(red, blue)"
          backdrop-filter="blur(4px)"
        text "Edit"
"#,
    );
    click(&mut display, "edit");
    assert_eq!(pixel(&display, 390, 390), 0x0000ff);
    display.host.set_contrast(Some(SYSTEM));
    show(&mut display);
    let dimmed = pixel(&display, 390, 390);
    // Windows maps the border to the text colour and the page to the window colour.
    let edge = |d: &Display<Standard>| [199, 200].map(|x| pixel(d, x, 40));
    let edit_edge = edge(&display);
    assert_ne!(edit_edge[0], edit_edge[1]);
    display
        .dispatch(Input::EffectsChanged, |_, _| {
            panic!("high contrast skips blur")
        })
        .unwrap();
    send(
        &mut display,
        Input::Stroke("Escape", Held::default(), false),
    );
    show(&mut display);
    assert_ne!(pixel(&display, 390, 390), dimmed);
    click(&mut display, "plain");
    assert_eq!(pixel(&display, 390, 390), dimmed);
    assert_eq!(edge(&display), edit_edge);
}

/// The picture itself stays as it is, and each tint shows as text of its colour does.
#[test]
fn seeded_high_contrast_replaces_the_tint_of_a_picture() {
    let mut display = open(
        r##"component App:
  view:
    column align-items="start":
      image "assets/sample.png" width=30 height=30 testId="plain"
      image "assets/sample.png" width=30 height=30 -exact-tint-color="#ff0000" testId="literal"
      image "assets/sample.png" width=30 height=30 color="AccentColor" -exact-tint-color="currentColor" testId="accent"
      image "assets/sample.png" width=30 height=30 color="LinkText" -exact-tint-color="currentColor" testId="link"
      image "assets/sample.png" width=30 height=30 -exact-tint-color="transparent" testId="clear"
      column accent-color="#00000000":
        image "assets/sample.png" width=30 height=30 color="AccentColor" -exact-tint-color="currentColor" testId="scoped"
"##,
    );
    let plain = colours(&display, bounds(&display, "plain"));
    let filled = count(&display, "literal", 0xff0000);
    assert!(filled > 100);
    let empty = [("clear", 1), ("scoped", 1)];
    for (name, colours_shown) in empty {
        let shown = colours(&display, bounds(&display, name));
        assert_eq!(shown.len(), colours_shown, "{name}");
    }
    display.host.set_contrast(Some(SYSTEM));
    show(&mut display);
    for (name, colours_shown) in empty {
        let shown = colours(&display, bounds(&display, name));
        assert_eq!(shown.len(), colours_shown, "{name} in high contrast");
    }
    for (name, ink) in [
        ("literal", SYSTEM.text),
        ("accent", SYSTEM.text),
        ("link", SYSTEM.link),
    ] {
        assert_eq!(count(&display, name, ink >> 8), filled, "{name}");
    }
    assert_eq!(colours(&display, bounds(&display, "plain")), plain);
}

#[test]
fn seeded_a_disabled_box_fades_or_takes_the_disabled_colour() {
    let mut display = open(
        r##"component App:
  view:
    column align-items="start":
      button disabled=true background-color="#0000ff" color="#ffffff" padding=10 testId="off":
        text "Off"
      button background-color="#0000ff" color="#ffffff" padding=10 testId="on":
        text "On"
"##,
    );
    assert!(count(&display, "on", 0x0000ff) > 100);
    assert_eq!(count(&display, "off", 0x0000ff), 0);
    assert!(count(&display, "off", 0x8c8cff) > 100);
    display.host.set_contrast(Some(SYSTEM));
    show(&mut display);
    assert!(count(&display, "off", SYSTEM.disabled >> 8) > 10);
    assert_eq!(count(&display, "off", SYSTEM.text >> 8), 0);
    assert!(count(&display, "on", SYSTEM.text >> 8) > 10);
}

#[test]
fn seeded_a_button_takes_the_dark_theme() {
    let mut display = open(PAGE);
    assert!(count(&display, "button", 0xfdfdfd) > 100);
    display.host.set_dark(true);
    show(&mut display);
    assert!(count(&display, "button", 0x2d2d2d) > 100);
    assert!(count(&display, "button", 0xffffff) > 10);
    assert_eq!(count(&display, "button", 0x000000), 0);
}

#[test]
fn a_palette_without_contrast_is_the_apps() {
    assert_eq!(Palette::default().contrast(), None);
}

#[test]
fn seeded_an_app_reads_its_platform_and_its_window() {
    let mut display = open(PAGE);
    let watch = display.targets().watch();
    let mut said = |focused: bool, hidden: bool| {
        display.host.follow_window(focused, hidden).unwrap();
        send(&mut display, Input::Stroke("Shift", Held::default(), false));
        show(&mut display);
        let tree = watch.tree();
        tree.items.last().unwrap().name.clone()
    };
    let os = std::env::consts::OS;
    assert_eq!(said(true, false), format!("{os} true visible"));
    assert_eq!(said(false, false), format!("{os} false visible"));
    assert_eq!(said(true, true), format!("{os} false hidden"));
    assert_eq!(said(true, false), format!("{os} true visible"));
}

#[test]
fn seeded_a_hidden_app_keeps_time_and_counts_each_return() {
    let plan = contract::compile(
        r#"type Page = { visibilityState: string, persisted: bool, restores: number }
component App:
  state ticks = 0
  resource page = exactPage() as shape Page
  task tick mount:
    every(1000, step)
  action step:
    ticks = ticks + 1
  action away:
    hideWindow()
  action back:
    focus()
  action round:
    hideWindow()
    focus()
  view:
    column:
      button press=round testId="round":
        text "Round"
      button press=away testId="away":
        text "Away"
      button press=back testId="back":
        text "Back"
      text `${page.visibilityState} ${page.persisted} ${page.restores} ${ticks}` testId="page"
"#,
    );
    let folder = tempfile::tempdir().unwrap();
    let mut app = exact_windows_api::describe(folder.path(), false).unwrap();
    app.id = "test.exact.hidden".into();
    app.window.keep_running = true;
    let mut display = launch(folder.path(), app, plan.unwrap(), None, || {});
    let watch = display.targets().watch();
    let now = Rc::new(Cell::new(0.));
    let clock = now.clone();
    let lent = Box::new(move || clock.get());
    display.host.lend_clock(lent).unwrap();
    let said = |display: &mut Display<Standard>, kept: bool, restores: u16| {
        display.host.follow_kept(true, kept, restores).unwrap();
        now.set(now.get() + 1000.);
        display.host.wake(now.get()).unwrap();
        show(display);
        watch.tree().items.last().unwrap().name.clone()
    };
    assert_eq!(said(&mut display, false, 0), "visible false 0 1");
    click(&mut display, "away");
    assert_eq!(display.host.take_window(), Some(false));
    assert_eq!(said(&mut display, true, 0), "hidden true 0 2");
    assert_eq!(said(&mut display, true, 0), "hidden true 0 3");
    click(&mut display, "back");
    assert_eq!(display.host.take_window(), Some(true));
    assert_eq!(display.host.take_window(), None);
    // The last command of an action decides.
    click(&mut display, "round");
    assert_eq!(display.host.take_window(), Some(true));
    assert_eq!(said(&mut display, false, 1), "visible false 1 4");
}

#[test]
fn a_new_system_accent_repaints_controls_and_links() {
    let mut display = open(
        r#"component App:
  view:
    column gap=8 align-items="start":
      input type="checkbox" checked=true aria-label="Done" testId="box"
      input type="checkbox" switch checked=true aria-label="Sound" testId="switch"
      input type="radio" checked=true name="size" aria-label="Small" testId="radio"
      input type="range" value=50 aria-label="Level" width=100 height=20 testId="slider"
      progress value=0.5 aria-label="Load" width=100 height=20 testId="bar"
      link "Help" href="https://example.org" testId="link"
"#,
    );
    for accent in [0x0055ccff, 0xffcc00ff] {
        display
            .host
            .set_desktop(paint::Desktop::Accent(Some(accent)));
        show(&mut display);
        for name in ["box", "switch", "radio", "slider", "bar", "link"] {
            assert!(count(&display, name, accent >> 8) > 0, "{name}");
        }
    }
    display.host.set_contrast(Some(SYSTEM));
    show(&mut display);
    assert!(count(&display, "link", SYSTEM.link >> 8) > 0);
    assert!(count(&display, "switch", SYSTEM.highlight >> 8) > 0);
    display.host.set_contrast(None);
    show(&mut display);
    assert!(count(&display, "link", 0xffcc00) > 0);
}

#[cfg(windows)]
#[test]
fn selectable_label_copies_the_dragged_clusters_only() {
    let mut display = painted(
        r#"component App:
  view:
    column:
      text "A🦊B" testId="yes" width=200 height=32 user-select="text"
      text "Private" testId="no" width=200 height=32 user-select="none"
"#,
        144,
    );
    display.host.set_contrast(Some(SYSTEM));
    show(&mut display);
    let writes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let output = writes.clone();
    display
        .host
        .on_copy(move |s| output.borrow_mut().push(s.to_owned()));
    let keys = Held::default();
    for y in [12, 60] {
        send(&mut display, Input::MouseDown(1, y, keys));
        send(&mut display, Input::MouseUp(190, y, keys));
        if y == 12 {
            assert!(count(&display, "yes", SYSTEM.highlight >> 8) > 0);
        }
        send(&mut display, Input::Cancel);
        send(
            &mut display,
            Input::Stroke(
                "c",
                Held {
                    control: true,
                    ..keys
                },
                false,
            ),
        );
    }
    assert_eq!(*writes.borrow(), ["A🦊B"]);
}

#[cfg(windows)]
#[test]
fn desktop_styles_draw_distinct_button_faces() {
    let mut display = painted(
        r##"component App:
  view:
    column accent-color="#0000ff" background-color="#ff0000":
      button "Go" testId="fill" width=120 height=40 buttonStyle="filled"
      button "Go" testId="edge" width=120 height=40 buttonStyle="bordered"
      button "Go" testId="plain" width=120 height=40 buttonStyle="plain"
"##,
        96,
    );
    let sample = |name| {
        let [x, y, _, _] = bounds(&display, name);
        pixel(&display, x + 8, y + 20)
    };
    assert_eq!(sample("fill"), 0x0000ff);
    assert_eq!(sample("plain"), 0xff0000);
    assert!(![0x0000ff, 0xff0000].contains(&sample("edge")));
    display.host.set_contrast(Some(SYSTEM));
    show(&mut display);
    for name in ["plain", "fill"] {
        assert!(count(&display, name, SYSTEM.button >> 8) > 0, "{name}");
        assert!(count(&display, name, SYSTEM.button_text >> 8) > 0, "{name}");
    }
    assert!(count(&display, "edge", SYSTEM.button >> 8) > 0);
}

#[cfg(windows)]
#[test]
fn covered_labels_do_not_copy() {
    for overlay in [
        r#"svg viewBox="0 0 24 24" position="absolute" top=0 left=0 width=200 height=32:
        rect x=0 y=0 width=24 height=24"#,
        r#"button "Cover" appearance="none" position="absolute" top=0 left=0 width=200 height=32"#,
        r#"image "symbol:add" alt="Cover" position="absolute" top=0 left=0 width=200 height=32"#,
        r#"button "Cover" position="absolute" top=0 left=0 width=200 height=32"#,
        r#"column background-color="red" position="absolute" top=0 left=0 width=200 height=32"#,
        r#"button "Open" commandfor="info" command="show-modal" testId="open"
      dialog id="info" aria-label="Info":
        text "Info""#,
    ] {
        let mut display = painted(
            &format!(
                r#"component App:
  view:
    column:
      text "Hidden" width=200 height=32 user-select="text"
      {overlay}
"#
            ),
            96,
        );
        if display.host.find("open").is_some() {
            click(&mut display, "open");
        }
        display
            .host
            .on_copy(move |_| panic!("copied through {overlay}"));
        let keys = Held::default();
        send(&mut display, Input::MouseDown(1, 12, keys));
        send(&mut display, Input::MouseUp(190, 12, keys));
        send(
            &mut display,
            Input::Stroke(
                "c",
                Held {
                    control: true,
                    ..keys
                },
                false,
            ),
        );
    }
}

#[cfg(windows)]
#[test]
fn a_dialog_or_lost_focus_ends_selection() {
    for modal in [true, false] {
        let mut display = painted(
            r#"component App:
  view:
    column:
      text "Private" testId="label" width=200 height=32 user-select="text"
      button "Open" commandfor="info" command="show-modal" testId="open"
      dialog id="info" aria-label="Info":
        text "Info"
"#,
            96,
        );
        display
            .host
            .on_copy(move |_| panic!("copied inactive selection, modal = {modal}"));
        let keys = Held::default();
        send(&mut display, Input::MouseDown(1, 12, keys));
        send(&mut display, Input::MouseUp(190, 12, keys));
        if modal {
            click(&mut display, "open");
        } else {
            send(&mut display, Input::ClearSelection);
        }
        send(
            &mut display,
            Input::Stroke(
                "c",
                Held {
                    control: true,
                    ..keys
                },
                false,
            ),
        );
    }
}
