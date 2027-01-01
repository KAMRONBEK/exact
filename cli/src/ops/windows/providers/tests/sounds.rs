//! The programs of apps with declared sounds (LLP 1096 D13).
use super::super::super::{compile, compile_with, Package};
use super::super::{api, needs_clang, program_for};
use api::Runner;
use std::{fs, path::Path};

const PADS: &str = r#"SOUND
component App:
  MORE
  action hit:
    HIT
  view:
    column:
      button "Hit" press=hit
      SHOWN
"#;
const TS: &str = "export function name(): string { return \"Pads\"; }\n";
const RS: &str = "#[derive(Default)]\nstruct App;\nexact_app::export!(App: name);\nimpl App {\n    async fn name(&self) -> Result<String, exact_app::Error> { Ok(\"Pads\".into()) }\n}\n";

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

fn write(root: &Path, source: &str, app: &str, file: Option<(&str, &str)>) {
    fs::write(root.join("app.contract"), source).unwrap();
    fs::write(root.join("app.json"), app).unwrap();
    fs::create_dir_all(root.join("assets")).unwrap();
    fs::write(root.join("assets/kick.wav"), wav()).unwrap();
    let clip = include_bytes!("../../../../../../web/tests/fixtures/video-part/assets/numbers.mp4");
    fs::write(root.join("assets/clip.mp4"), clip).unwrap();
    if let Some((name, text)) = file {
        fs::write(root.join(name), text).unwrap();
    }
}

/// The sounds that the build puts in the package.
fn packed(package: &Package) -> Vec<Vec<u8>> {
    let sounds = match &package.app_code_encode {
        Some(later) => later.1.sounds.clone(),
        None => {
            api::decode(&package.bytes, package.runner)
                .unwrap()
                .2
                .sounds
        }
    };
    sounds.into_values().collect()
}

fn manifest(package: &Package, portable: bool) -> Option<String> {
    let (stage, _) = package.modules.as_ref()?;
    let code = package.app.app_code.as_ref();
    let code = code.map(|c| (c.http, c.services.as_slice()));
    let what = (
        stage,
        package.app.uniform,
        portable,
        package.app.script,
        code,
    );
    let source = contract::root::checkout();
    let (_, manifest) = program_for(what, &source, package.runner, "pads", &[], None).unwrap();
    Some(manifest)
}

#[test]
fn seeded_an_app_links_the_player_only_when_it_declares_a_sound() {
    let label = "resource label = name() as shape string";
    let frame =
        r#"iframe src="https://example.com/map" sandbox="" aria-label="Map" width=100 height=40"#;
    let clip = r#"video "assets/clip.mp4" width=100 height=40"#;
    let uniform = r#","renderer":"uniform""#;
    for (more, shown, extra, file, with, without, compiled) in [
        ("", "", "", None, Runner::Sounds, Runner::Plain, false),
        (
            label,
            "text label",
            "",
            Some(("app.ts", TS)),
            Runner::Script,
            Runner::Script,
            true,
        ),
        (
            label,
            "text label",
            "",
            Some(("app.rs", RS)),
            Runner::AppCode,
            Runner::AppCode,
            true,
        ),
        ("", frame, "", None, Runner::Web, Runner::Web, true),
        ("", clip, "", None, Runner::Video, Runner::Video, true),
        (
            "",
            "",
            uniform,
            None,
            Runner::Sounds,
            Runner::Standard,
            true,
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let app = format!(r#"{{"app":{{"id":"org.example.pads","name":"Pads"}}{extra}}}"#);
        let source = |sound: &str, hit: &str| {
            let page = PADS.replace("SOUND", sound).replace("HIT", hit);
            page.replace("MORE", more).replace("SHOWN", shown)
        };
        let loud = source(
            "sound \"assets/kick.wav\"",
            "playSound(\"assets/kick.wav\")",
        );
        write(root, &loud, &app, file);
        let package = compile(root, false).unwrap();
        assert_eq!(package.runner, with);
        assert_eq!(package.is_cargo_built(), compiled, "{with:?}");
        assert_eq!(packed(&package), [wav()]);
        if let Some(manifest) = manifest(&package, false) {
            assert_eq!(manifest.matches("\"sounds\"").count(), 1, "{manifest}");
            // The tools that the build asks for are those its features compile with.
            let engine = ["script", "web", "streams", "sockets", "video"]
                .iter()
                .any(|feature| manifest.contains(&format!("{feature:?}")));
            assert_eq!(engine, needs_clang(with, package.app.script), "{manifest}");
        }

        write(root, &source("", "focus(\"hit\")"), &app, file);
        let package = compile(root, false).unwrap();
        assert_eq!(package.runner, without);
        assert!(packed(&package).is_empty());
        if let Some(manifest) = manifest(&package, false) {
            assert!(!manifest.contains("\"sounds\""), "{manifest}");
        }
    }
}

/// One executable holds the package, so Cargo builds it even when an installed program would do.
#[test]
fn seeded_a_single_executable_has_the_player_and_the_files() {
    let dir = tempfile::tempdir().unwrap();
    let source = PADS
        .replace("SOUND", "sound \"assets/kick.wav\"")
        .replace("  MORE\n", "")
        .replace("      SHOWN\n", "")
        .replace("HIT", "playSound(\"assets/kick.wav\")");
    let app = r#"{"app":{"id":"org.example.pads","name":"Pads"}}"#;
    write(dir.path(), &source, app, None);
    let package = compile_with(dir.path(), false, false, true).unwrap();
    assert_eq!(package.runner, Runner::Sounds);
    assert_eq!(packed(&package), [wav()]);
    let manifest = manifest(&package, true).unwrap();
    assert!(manifest.contains("\"portable\""), "{manifest}");
    assert_eq!(manifest.matches("\"sounds\"").count(), 1, "{manifest}");
}
