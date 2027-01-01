//! Which program plays the declared sounds of an app, and how their files reach it (LLP 1096 D13).
#![cfg(feature = "sounds")]
use exact_plan::Plan;
use exact_windows_api::{admit, decode, encode, protocol, App, Art, Runner};
use std::path::Path;

/// 10 ms of 16-bit mono at 8 kHz.
fn wav(level: i16) -> Vec<u8> {
    let data: Vec<u8> = (0..80).flat_map(|_| level.to_le_bytes()).collect();
    let mut file = b"RIFF\xc4\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    for word in [8_000u32, 16_000, 0x0010_0002] {
        file.extend(word.to_le_bytes());
    }
    file.extend(b"data");
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(data);
    file
}

fn compiled(root: &Path, source: &str) -> Plan {
    std::fs::create_dir_all(root.join("assets")).unwrap();
    for (name, level) in [("kick", 1_000), ("snare", 2_000)] {
        std::fs::write(root.join(format!("assets/{name}.wav")), wav(level)).unwrap();
    }
    let app = root.join("app.contract");
    std::fs::write(&app, source).unwrap();
    contract::compile_path(&app).unwrap_or_else(|e| panic!("{e}\n{source}"))
}

fn pads(command: &str, more: &str) -> String {
    format!("sound \"assets/kick.wav\"\nsound \"assets/snare.wav\"\ncomponent App:\n  action hit:\n    {command}\n  view:\n    column:\n      button \"Hit\" press=hit\n{more}")
}

#[test]
fn seeded_every_sound_command_needs_the_program_with_the_player() {
    let root = tempfile::tempdir().unwrap();
    for command in [
        "playSound(\"assets/kick.wav\")",
        "playSound(\"assets/kick.wav\", at=performanceNow() + 100, gain=0.5, group=\"drums\", playbackRate=2, pan=-1, loop=true)",
        "setSounds(group=\"drums\", gain=0.5)",
        "stopSounds()",
        "stopSounds(group=\"drums\")",
    ] {
        let plan = compiled(root.path(), &pads(command, ""));
        assert_eq!(admit(&plan, &App::default()).unwrap(), Runner::Sounds, "{command}");
    }
    let silent = compiled(root.path(), "component App:\n  view:\n    text \"Quiet\"\n");
    assert_eq!(admit(&silent, &App::default()).unwrap(), Runner::Plain);
    assert_ne!(protocol(Runner::Sounds), protocol(Runner::Standard));
}

#[test]
fn seeded_the_files_of_the_declared_sounds_travel_with_the_plan() {
    let root = tempfile::tempdir().unwrap();
    let plan = compiled(root.path(), &pads("playSound(\"assets/kick.wav\")", ""));
    let app = App::default();
    let art = Art::collect(root.path(), &plan).unwrap();
    assert!(art
        .sounds
        .keys()
        .eq(["assets/kick.wav", "assets/snare.wav"]));
    let package = encode(&app, &plan, &art).unwrap();
    let (_, _, read) = decode(&package, Runner::Sounds).unwrap();
    assert_eq!(read, art);
    assert_eq!(read.sounds["assets/snare.wav"], wav(2_000));

    let mut short = art.clone();
    short.sounds.remove("assets/snare.wav");
    let why = encode(&app, &plan, &short).unwrap_err();
    assert!(why.contains("sounds do not match"), "{why}");

    std::fs::remove_file(root.path().join("assets/snare.wav")).unwrap();
    let missing = Art::collect(root.path(), &plan).unwrap_err();
    assert_eq!(missing.len(), 1, "{missing:?}");
    assert!(missing[0].message.starts_with("`assets/snare.wav`"));
}

#[test]
fn seeded_a_package_without_a_sound_is_as_before() {
    let root = tempfile::tempdir().unwrap();
    let plan = compiled(root.path(), "component App:\n  view:\n    text \"Quiet\"\n");
    let art = Art::collect(root.path(), &plan).unwrap();
    let package = encode(&App::default(), &plan, &art).unwrap();
    let header = package[32..].split(|&b| b == b'\n').next().unwrap();
    let header: serde_json::Value = serde_json::from_slice(header).unwrap();
    assert!(header["art"].get("sounds").is_none(), "{header}");
}

#[test]
fn seeded_a_package_holds_a_bounded_total_of_sounds() {
    let root = tempfile::tempdir().unwrap();
    let plan = compiled(root.path(), &pads("playSound(\"assets/kick.wav\")", ""));
    // A sparse file has a length and no contents.
    for (name, size) in [("kick", 40 << 20), ("snare", 30 << 20)] {
        let file = std::fs::File::create(root.path().join(format!("assets/{name}.wav")));
        file.unwrap().set_len(size).unwrap();
    }
    let errors = Art::collect(root.path(), &plan).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].message.contains("64 MiB"), "{errors:?}");
}

#[cfg(unix)]
#[test]
fn seeded_a_sound_link_replaced_after_compilation_cannot_leave_the_app() {
    let root = tempfile::tempdir().unwrap();
    let plan = compiled(root.path(), &pads("playSound(\"assets/kick.wav\")", ""));
    let outside = tempfile::tempdir().unwrap();
    let (path, moved) = (
        root.path().join("assets/kick.wav"),
        outside.path().join("kick.wav"),
    );
    std::fs::rename(&path, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &path).unwrap();
    let errors = Art::collect(root.path(), &plan).unwrap_err();
    assert!(
        errors[0].message.contains("assets/ directory"),
        "{errors:?}"
    );
}

/// A page with a part that another program draws keeps that program, which Cargo then builds with
/// the player.
#[test]
fn seeded_a_sound_beside_a_web_page_keeps_the_program_for_web_pages() {
    let root = tempfile::tempdir().unwrap();
    let frame = "      iframe src=\"https://example.com/map\" sandbox=\"\" aria-label=\"Map\" width=100 height=40\n";
    let plan = compiled(root.path(), &pads("stopSounds()", frame));
    let app = App {
        id: "org.example.pads".into(),
        ..App::default()
    };
    assert_eq!(admit(&plan, &app).unwrap(), Runner::Web);
    let art = Art::collect(root.path(), &plan).unwrap();
    let package = encode(&app, &plan, &art).unwrap();
    assert_eq!(decode(&package, Runner::Web).unwrap().2.sounds.len(), 2);
}
