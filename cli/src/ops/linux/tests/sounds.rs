//! An app is copied from a presenter, or links one, with the sound player only if it has a sound.
use super::super::{api, app_code::app_code_host, check, compile, debian_dependencies, presenter};
use std::{fs, path::Path};

const PLAYER: (&str, &str) = (api::sounds::PART, api::sounds::REPAIR);
const HELLO: &str = "component App:\n  view:\n    column:\n      text \"Hello\"\n";
const KICK: &str = "sound \"assets/kick.wav\"\ncomponent App:\n  action hit:\n    playSound(\"assets/kick.wav\", at=performanceNow() + 100)\n  view:\n    column:\n      button \"Hit\" press=hit\n";

fn write(root: &Path, source: &str, linux: &str) {
    // One silent frame.
    let mut wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    for word in [48_000u32, 96_000, 0x0010_0002] {
        wav.extend(word.to_le_bytes());
    }
    wav.extend(b"data\x02\0\0\0\0\0");
    fs::create_dir_all(root.join("assets")).unwrap();
    fs::write(root.join("assets/kick.wav"), wav).unwrap();
    fs::write(root.join("app.contract"), source).unwrap();
    let app = format!(
        r#"{{"app":{{"id":"dev.example.pads","name":"Pads"}},"host":{{"linux":{linux}}}}}"#
    );
    fs::write(root.join("app.json"), app).unwrap();
}

#[test]
fn seeded_an_app_asks_for_the_sound_player_only_for_a_sound() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for (source, sounds) in [(HELLO, false), (KICK, true)] {
        write(root, source, "{}");
        let (app, plan, _) = compile(root, false, None).unwrap();
        let (_, _, needs) = presenter(&app, &plan, false);
        assert_eq!(needs.contains(&PLAYER), sounds);
        let packages = debian_dependencies(&app, &plan, false);
        for package in [
            "libgstreamer-plugins-base1.0-0",
            "gstreamer1.0-plugins-good",
        ] {
            assert_eq!(packages.contains(package), sounds, "{packages}");
        }
        assert!(!packages.contains("gstreamer1.0-libav"), "{packages}");
        let files: Vec<_> = api::sounds::files(&plan).collect();
        assert_eq!(files == ["assets/kick.wav"], sounds);
    }
}

#[test]
fn seeded_app_code_links_the_sound_player_only_for_a_sound() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let code = "#include \"exact_types.h\"\ntypedef struct { int unused; } App;\nstatic void greeting(App *a, exact_call *c) { exact_answer_greeting(c, exact_str_lit(\"C\")); }\nEXACT_EXPORT(App, greeting);\n";
    fs::write(root.join("app.c"), code).unwrap();
    let read =
        "  resource words = greeting() as shape string\n  view:\n    column:\n      text words\n";
    for (source, sounds) in [(HELLO, false), (KICK, true)] {
        let source = source.replace("  view:\n    column:\n", read);
        write(root, &source, "{}");
        let (app, plan, _) = compile(root, false, None).unwrap();
        let (features, _) = app_code_host(&app, &plan, false).unwrap();
        assert_eq!(features.contains(&"sounds"), sounds, "{features:?}");
    }
}

#[test]
fn seeded_a_sound_without_its_file_or_beside_signed_updates_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, KICK, r#"{"updates":{"mode":"nextLaunch"}}"#);
    let path = root.join("app.contract");
    let compiled = contract::compile_path_ported_for_target(&path, "linux").unwrap();
    let contract::PortCompiled::Ordinary(plan, map) = compiled else {
        panic!("an app without a collection");
    };
    let why = check(&map, &plan).err().map(String::from).unwrap();
    assert_eq!(why, api::sounds::UPDATES);
    fs::remove_file(root.join("assets/kick.wav")).unwrap();
    let why = compile(root, false, None).err().map(String::from).unwrap();
    assert!(why.contains("assets/kick.wav"), "{why}");
}
