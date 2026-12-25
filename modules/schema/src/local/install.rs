//! Sources copied into the app by the module installer.
pub fn files(name: &str) -> Result<Vec<(String, String)>, String> {
    macro_rules! apple {
        ($name:literal) => {
            vec![
                (
                    "module.contract".into(),
                    include_str!(concat!("install/", $name, "/module.contract")).into(),
                ),
                (
                    "apple/Provider.swift".into(),
                    include_str!(concat!("install/", $name, "/Provider.swift")).into(),
                ),
            ]
        };
    }
    Ok(match name {
        "audio" => vec![
            ("module.contract".into(), include_str!("install/audio/module.contract").into()),
            ("ios/Provider.swift".into(), include_str!("install/audio/Provider.swift").into()),
            ("android/Audio.kt".into(), include_str!("install/audio/Audio.kt").into()),
            ("web/index.mjs".into(), include_str!("install/audio/index.mjs").into()),
        ],
        "midi" => vec![
            ("module.contract".into(), include_str!("install/midi/module.contract").into()),
            ("ios/Provider.swift".into(), include_str!("install/midi/Provider.swift").into()),
            ("android/Midi.kt".into(), include_str!("install/midi/Midi.kt").into()),
            ("web/index.mjs".into(), include_str!("install/midi/index.mjs").into()),
        ],
        "storage" => {
            let mut files = apple!("storage");
            files.push((
                "apple/Files.swift".into(),
                include_str!("install/storage/Files.swift").into(),
            ));
            files.push((
                "android/Storage.kt".into(),
                include_str!("install/storage/Storage.kt").into(),
            ));
            files
        }
        "contacts" => apple!("contacts"),
        "global-shortcuts" => vec![
            (
                "module.contract".into(),
                include_str!("install/global-shortcuts/module.contract").into(),
            ),
            (
                "windows/lib.rs".into(),
                include_str!("install/global-shortcuts/lib.rs").into(),
            ),
        ],
        "maps" => vec![
            (
                "module.contract".into(),
                include_str!("install/maps/module.contract").into(),
            ),
            (
                "package.json".into(),
                include_str!("install/maps/package.json").into(),
            ),
            (
                "web/index.mjs".into(),
                include_str!("install/maps/index.mjs").into(),
            ),
        ],
        "reminders" => apple!("reminders"),
        "scanner" => apple!("scanner"),
        "speech" => apple!("speech"),
        "speech-synthesis" => {
            let mut files = apple!("speech-synthesis");
            files.extend([
                (
                    "android/Speech.kt".into(),
                    include_str!("install/speech-synthesis/Speech.kt").into(),
                ),
                (
                    "android/AndroidManifest.xml".into(),
                    include_str!("install/speech-synthesis/AndroidManifest.xml").into(),
                ),
                (
                    "web/index.mjs".into(),
                    include_str!("install/speech-synthesis/index.mjs").into(),
                ),
            ]);
            files
        }
        "camera" => {
            let mut files = apple!("camera");
            files.push((
                "web/index.mjs".into(),
                include_str!("install/camera/index.mjs").into(),
            ));
            files
        }
        _ => {
            return Err(
                "Choose audio, camera, contacts, global-shortcuts, maps, midi, reminders, scanner, speech, speech-synthesis or storage."
                    .into(),
            )
        }
    })
}

/// A new package has one working call on each target.
pub fn starter(name: &str) -> Vec<(String, String)> {
    let class = crate::codegen::pascal_slug(name);
    let swift = format!(
        r#"import ExactAppModules
import struct ExactModules.CallContext

final class {class}Module: ExactModule {{
    func read(context: CallContext, args: Local{class}_ReadArgs) async throws -> String {{
        "ready"
    }}
}}
"#
    );
    let kotlin = format!(
        r#"package {}

import exact.android.ExactModule
import exact.android.ExactModuleContext

fun exactModule(context: ExactModuleContext): ExactModule = object : ExactModule(context) {{}}

suspend fun read(context: ExactModuleContext): String = "ready"
"#,
        super::kotlin_package(name)
    );
    vec![
        (
            "module.contract".to_string(),
            "module:\n  async read() -> string\n".into(),
        ),
        (
            "web/index.mjs".to_string(),
            "export async function read() { return \"ready\" }\n".into(),
        ),
        (format!("ios/{class}.swift"), swift.clone()),
        (format!("macos/{class}.swift"), swift),
        (format!("android/{class}.kt"), kotlin),
    ]
}
