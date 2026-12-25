//! High contrast and the window's own state (LLP 1271.004 D2, LLP 1271.005 D4).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{
    paint::{Contrast, Palette},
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
