//! A packaged app gives its player each sound that a press asks for (LLP 1096 D13).
#![cfg(feature = "sounds")]
mod support;
use exact_windows::Sources;
use exact_windows_api::{admit, describe, Runner};
use std::{cell::RefCell, rc::Rc};
use support::*;

const PADS: &str = r#"sound "assets/kick.wav"
component App:
  action hit:
    playSound("assets/kick.wav")
    playSound("assets/kick.wav", at=performanceNow() + 100)
  view:
    button "Hit" testId="hit" press=hit
"#;

/// 10 ms of silence as 16-bit mono at 8 kHz.
fn wav() -> Vec<u8> {
    let mut file = b"RIFF\xc4\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    for word in [8_000u32, 16_000, 0x0010_0002] {
        file.extend(word.to_le_bytes());
    }
    file.extend(b"data\xa0\0\0\0");
    file.extend([0; 160]);
    file
}

#[test]
fn seeded_a_press_in_a_packaged_app_reaches_the_player_with_the_files() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("assets")).unwrap();
    std::fs::write(root.path().join("assets/kick.wav"), wav()).unwrap();
    std::fs::write(root.path().join("app.contract"), PADS).unwrap();
    let manifest = r#"{"app":{"id":"org.example.pads","name":"Pads"}}"#;
    std::fs::write(root.path().join("app.json"), manifest).unwrap();
    let plan = contract::compile_path(&root.path().join("app.contract")).unwrap();
    let app = describe(root.path(), false).unwrap();
    assert_eq!(admit(&plan, &app).unwrap(), Runner::Sounds);

    let held = Rc::new(RefCell::new(None));
    let keep = held.clone();
    let prepare = move |page: &mut exact_windows_app::Standard| {
        *keep.borrow_mut() = page.sounds().cloned();
    };
    let mut display = begin(root.path(), app, plan, prepare, || {});
    let files = held.borrow_mut().take().unwrap();
    assert_eq!(files["assets/kick.wav"], wav());

    let turns = Rc::new(RefCell::new(Vec::new()));
    let heard = turns.clone();
    display.host.on_sounds(move |turn, known, _, _| {
        assert_eq!((turn.dropped.len(), known), (0, 0));
        heard.borrow_mut().push(turn.records.len());
    });
    click(&mut display, "hit");
    // Two records of seven words, in one turn.
    assert_eq!(*turns.borrow(), [2 * 7 * 8]);
}
