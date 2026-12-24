use crate::{Display, Input::*, Program};
use windows::core::Interface;

const MARKS: &str = r##"component App:
  state first = true
  action move:
    first = !first
  view:
    column width=300:
      button "Next" width=80 height=36 press=move
      text:
        text "Ticket" background-color=(first ? "#00ff00" : "transparent")
        text " to Ticket"
      text:
        text "Red" color="#ff0000"
        text " and black"
"##;

/// The layouts held for one text, by identity.
fn held(display: &Display, text: &str) -> Vec<*mut std::ffi::c_void> {
    let labels = display.view.labels.as_ref().unwrap();
    let held = labels.layouts.values().filter(|l| l.text.as_ref() == text);
    held.map(|l| l.layout.as_raw()).collect()
}

#[test]
fn seeded_a_moving_mark_reuses_its_layout_and_mixed_ink_stays_out() {
    let plan = contract::compile(MARKS).unwrap();
    let program = Program::decode(&plan.encode(), "/").unwrap();
    let program = program.with_directwrite();
    let mut display = Display::open(&program, (300, 120), 96, || {}).unwrap();
    let marks = |d: &Display| {
        let pixels = &d.host.presented().unwrap().frame.pixels;
        pixels.contains(&0xff00ff00)
    };
    display.dispatch(Expose, |f, _| Ok(f)).unwrap();
    let before = held(&display, "Ticket to Ticket");
    assert!(before.len() == 1 && marks(&display));
    for input in [Down(30, 18), Up(30, 18), Expose] {
        display.dispatch(input, |f, _| Ok(f)).unwrap();
    }
    assert!(!marks(&display));
    assert_eq!(held(&display, "Ticket to Ticket"), before);
    // Its brushes belong to one render target.
    assert!(held(&display, "Red and black").is_empty());
}
