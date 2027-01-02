//! Sources copied into the app by the module installer.
/// The authored Windows provider implements the installed screen capture interface.
pub fn check_display_fixture(schema: &crate::ModuleSchema) -> Result<(), String> {
    let (installed, _) = super::parse::read(
        include_str!("install/screen-capture/module.contract"),
        "local/screen-capture",
    )?;
    let expected = installed.schema;
    if schema.operations != expected.operations
        || schema.shapes != expected.shapes
        || !schema.enums.is_empty()
        || !schema.streams.is_empty()
        || !schema.views.is_empty()
        || !schema.published_values.is_empty()
    {
        return Err("Windows tests need the installed captureScreens and releaseScreens interface. Restore modules/screen-capture/module.contract from `exact module install screen-capture`.".into());
    }
    Ok(())
}

pub fn files(name: &str) -> Result<Vec<(String, String)>, String> {
    macro_rules! apple {
        ($name:literal) => {
            apple!($name, "apple")
        };
        ($name:literal, $host:literal) => {
            vec![
                (
                    "module.contract".into(),
                    include_str!(concat!("install/", $name, "/module.contract")).into(),
                ),
                (
                    concat!($host, "/Provider.swift").into(),
                    include_str!(concat!("install/", $name, "/Provider.swift")).into(),
                ),
            ]
        };
    }
    macro_rules! windows {
        ($name:literal) => {
            vec![
                (
                    "module.contract".into(),
                    include_str!(concat!("install/", $name, "/module.contract")).into(),
                ),
                (
                    "windows/app.rs".into(),
                    include_str!(concat!("install/", $name, "/app.rs")).into(),
                ),
                (
                    "windows/Cargo.toml".into(),
                    include_str!("install/win32.toml").into(),
                ),
            ]
        };
    }
    let pulse = include_str!("install/watch-pulse/Pulse.swift");
    let mut files: Vec<(String, String)> = match name {
        "alarms" => {
            let mut files = apple!("alarms", "ios");
            files.push(("ios/AlarmAttributes.swift".into(), include_str!("install/alarms/AlarmAttributes.swift").into()));
            files
        }
        "audio" => vec![
            ("module.contract".into(), include_str!("install/audio/module.contract").into()),
            ("apple/Provider.swift".into(), include_str!("install/audio/Provider.swift").into()),
            ("android/Audio.kt".into(), include_str!("install/audio/Audio.kt").into()),
            ("web/index.mjs".into(), include_str!("install/audio/index.mjs").into()),
        ],
        "face-tracking" => {
            let mut files: Vec<(String, String)> = apple!("face-tracking", "ios");
            files.push(("macos/Provider.swift".into(), include_str!("install/face-tracking/Mac.swift").into()));
            for (path, source) in &mut files {
                if !path.ends_with(".swift") {
                    continue;
                }
                source.push('\n');
                source.push_str(include_str!("install/face-tracking/Start.swift"));
            }
            macro_rules! adapter {
                ($path:literal) => {
                    (concat!("android/", $path).into(), include_str!(concat!("../../../examples/face-tracking/", $path)).into())
                };
            }
            files.extend([
                ("android/Provider.kt".into(), include_str!("install/face-tracking/Provider.kt").into()),
                ("android/AndroidManifest.xml".into(), include_str!("install/camera/AndroidManifest.xml").into()),
                adapter!("AvatarFrames.kt"),
                adapter!("AvatarVideo.kt"),
                adapter!("SDK/build.gradle"),
                adapter!("SDK/settings.gradle"),
                adapter!("SDK/gradle.lockfile"),
                adapter!("SDK/gradle/verification-metadata.xml"),
                adapter!("SDK/src/main/resources/META-INF/proguard/face.pro"),
            ]);
            files
        }
        "fit-actions" => apple!("fit-actions"),
        "gallery" => vec![
            ("module.contract".into(), include_str!("install/gallery/module.contract").into()),
            ("ios/Provider.swift".into(), include_str!("install/gallery/Provider.swift").into()),
            ("android/Gallery.kt".into(), include_str!("install/gallery/Gallery.kt").into()),
        ],
        "image-cache" => vec![
            ("module.contract".into(), include_str!("install/image-cache/module.contract").into()),
            ("ios/Provider.swift".into(), include_str!("install/image-cache/Provider.swift").into()),
            ("android/ImageCache.kt".into(), include_str!("install/image-cache/ImageCache.kt").into()),
        ],
        "scenes" => vec![
            ("module.contract".into(), include_str!("install/scenes/module.contract").into()),
            ("ios/Provider.swift".into(), include_str!("install/scenes/Provider.swift").into()),
        ],
        "gamepad" => vec![
            ("module.contract".into(), include_str!("install/gamepad/module.contract").into()),
            ("apple/Provider.swift".into(), concat!(
                include_str!("../../../../apple/keyboard/PadInputs.swift"),
                include_str!("install/gamepad/Provider.swift")
            ).into()),
            ("web/index.mjs".into(), concat!(
                include_str!("../../../../web/src/pad-names.js"),
                include_str!("install/gamepad/index.mjs")
            ).into()),
        ],
        "files" => {
            let mut files = apple!("files", "macos");
            files.push((
                "macos/ExactAppFiles.swift".into(),
                include_str!("../../../../apple/image-pipeline/ExactAppFiles.swift").into(),
            ));
            files
        }
        "live-text" => {
            let mut files = apple!("live-text");
            files.push((
                "apple/ExactAppFiles.swift".into(),
                include_str!("../../../../apple/image-pipeline/ExactAppFiles.swift").into(),
            ));
            files
        }
        "midi" => vec![
            ("module.contract".into(), include_str!("install/midi/module.contract").into()),
            ("apple/Provider.swift".into(), include_str!("install/midi/Provider.swift").into()),
            ("android/Midi.kt".into(), include_str!("install/midi/Midi.kt").into()),
            ("web/index.mjs".into(), include_str!("install/midi/index.mjs").into()),
        ],
        "microphone" => vec![
            ("module.contract".into(), include_str!("install/microphone/module.contract").into()),
            (
                "android/AndroidManifest.xml".into(),
                include_str!("install/microphone/AndroidManifest.xml").into(),
            ),
            ("apple/Provider.swift".into(), include_str!("install/microphone/Provider.swift").into()),
            ("android/Microphone.kt".into(), include_str!("install/microphone/Microphone.kt").into()),
            ("web/index.mjs".into(), include_str!("install/microphone/index.mjs").into()),
        ],
        "kv-storage" => vec![
            ("module.contract".into(), include_str!("install/kv-storage/module.contract").into()),
            ("apple/Provider.swift".into(), include_str!("install/kv-storage/Provider.swift").into()),
            ("apple/Store.swift".into(), include_str!("install/kv-storage/Store.swift").into()),
            ("android/KvStorage.kt".into(), include_str!("install/kv-storage/KvStorage.kt").into()),
            ("web/index.mjs".into(), include_str!("install/kv-storage/index.mjs").into()),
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
        "watch-pulse" => {
            let mut files = apple!("watch-pulse", "ios");
            files.push(("ios/Pulse.swift".into(), pulse.into()));
            files.push(("ios/Subscription.swift".into(), include_str!("install/watch-pulse/Subscription.swift").into()));
            files
        }
        "watch-workout" => {
            let mut files = apple!("watch-workout", "watchos");
            files.push(("watchos/Pulse.swift".into(), pulse.into()));
            files.push(("watchos/Feed.swift".into(), include_str!("install/watch-workout/Feed.swift").into()));
            files.push(("watchos/Workout.swift".into(), include_str!("install/watch-workout/Workout.swift").into()));
            files
        }
        "window-resize" => apple!("window-resize"),
        "contacts" => apple!("contacts"),
        "desktop-accessibility" => apple!("desktop-accessibility", "macos"),
        "desktop-window" => vec![
            (
                "module.contract".into(),
                include_str!("install/desktop-window/module.contract").into(),
            ),
            (
                "macos/Provider.swift".into(),
                include_str!("install/desktop-window/Provider.swift").into(),
            ),
            ("windows/app.rs".into(), include_str!("install/desktop-window/app.rs").into()),
            ("windows/placement.rs".into(), include_str!("install/desktop-window/placement.rs").into()),
            ("windows/shape.rs".into(), include_str!("../../../../host/windows/src/shape.rs").into()),
            ("windows/ratio.rs".into(), include_str!("install/desktop-window/ratio.rs").into()),
            ("windows/Cargo.toml".into(), include_str!("install/win32.toml").into()),
        ],
        "documents" => vec![
            (
                "module.contract".into(),
                include_str!("install/documents/module.contract").into(),
            ),
            (
                APPLE_DOCUMENTS[0].0.into(),
                include_str!("install/documents/AppleDocuments.swift").into(),
            ),
            (
                "android/Documents.kt".into(),
                include_str!("install/documents/Documents.kt").into(),
            ),
        ],
        "global-pointer" => {
            let mut files = apple!("global-pointer", "macos");
            files.push(("windows/app.rs".into(), include_str!("install/global-pointer/app.rs").into()));
            files.push(("windows/hook.rs".into(), include_str!("install/global-pointer/hook.rs").into()));
            files.push(("windows/Cargo.toml".into(), include_str!("install/win32.toml").into()));
            files
        }
        "global-shortcuts" => windows!("global-shortcuts"),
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
        "process" => vec![
            (
                "module.contract".into(),
                include_str!("install/process/module.contract").into(),
            ),
            (
                "app.rs".into(),
                include_str!("install/process/app.rs").into(),
            ),
            ("command.rs".into(), include_str!("install/process/command.rs").into()),
            ("windows.rs".into(), include_str!("install/process/windows.rs").into()),
        ],
        "reading-editor" => vec![
            (
                "apple/ReadingFont.swift".into(),
                include_str!("install/ReadingFont.swift").into(),
            ),
            (
                "module.contract".into(),
                include_str!("install/reading-editor/module.contract").into(),
            ),
            (
                "apple/ReadingDocument.swift".into(),
                include_str!("install/reading-editor/ReadingDocument.swift").into(),
            ),
            (
                "apple/ReadingEditor.swift".into(),
                include_str!("install/reading-editor/ReadingEditor.swift").into(),
            ),
            (
                "ios/ReadingView.swift".into(),
                include_str!("install/reading-editor/ios/ReadingView.swift").into(),
            ),
            (
                "macos/ReadingView.swift".into(),
                include_str!("install/reading-editor/macos/ReadingView.swift").into(),
            ),
        ],
        "reading-text" => vec![
            (
                "apple/ReadingFont.swift".into(),
                include_str!("install/ReadingFont.swift").into(),
            ),
            (
                "apple/Reading.swift".into(),
                include_str!("install/reading-text/Reading.swift").into(),
            ),
            (
                "ios/ReadingView.swift".into(),
                include_str!("install/reading-text/ios/ReadingView.swift").into(),
            ),
            (
                "macos/ReadingView.swift".into(),
                include_str!("install/reading-text/macos/ReadingView.swift").into(),
            ),
            (
                "module.contract".into(),
                include_str!("install/reading-text/module.contract").into(),
            ),
            (
                "web/index.mjs".into(),
                include_str!("install/reading-text/index.mjs").into(),
            ),
        ],
        "reminders" => apple!("reminders"),
        "scanner" => apple!("scanner"),
        "screen-capture" => {
            let mut files = windows!("screen-capture");
            files.push(("windows/capture.rs".into(), include_str!("install/screen-capture/capture.rs").into()));
            files
        }
        "screenshots" => windows!("screenshots"),
        "shortcut-holds" => apple!("shortcut-holds", "macos"),
        "process-speech" => {
            let contract = include_str!("install/system-audio/module.contract");
            let provider = include_str!("install/system-audio/Provider.swift");
            vec![
                ("module.contract".into(), format!(
                    "type ProcessTranscript = {{ source: string, pid: number, text: string, state: string }}\n{contract}  \
                    requires speech.recognize\n  \
                    present startProcessListening(pid: number, locale: string) -> boolean\n  \
                    async stopProcessListening() -> ProcessTranscript\n  \
                    stream processTranscript: ProcessTranscript latest-value\n"
                )),
                ("macos/Provider.swift".into(), provider.replace("LocalSystemAudio_", "LocalProcessSpeech_")
                    + include_str!("install/speech/Process.swift")),
            ]
        }
        "system-audio" => apple!("system-audio", "macos"),
        "speech" => {
            let mut files = apple!("speech");
            files.extend([
                ("android/Recognition.kt".into(), include_str!("install/speech/Recognition.kt").into()),
                ("android/AndroidManifest.xml".into(), include_str!("install/speech/AndroidManifest.xml").into()),
                ("web/index.mjs".into(), include_str!("install/speech/index.mjs").into()),
            ]);
            files
        }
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
            files.extend([
                ("apple/Preview.swift".into(), include_str!("install/camera/Preview.swift").into()),
                ("apple/Capture.swift".into(), include_str!("install/camera/Capture.swift").into()),
                ("android/Camera.kt".into(), include_str!("install/camera/Camera.kt").into()),
                ("android/Preview.kt".into(), include_str!("install/camera/Preview.kt").into()),
                ("android/Capture.kt".into(), include_str!("install/camera/Capture.kt").into()),
                ("android/AndroidManifest.xml".into(), include_str!("install/camera/AndroidManifest.xml").into()),
                ("web/index.mjs".into(), include_str!("install/camera/index.mjs").into()),
            ]);
            files
        }
        "window-capture" => vec![
            ("module.contract".into(), include_str!("install/window-capture/module.contract").into()),
            ("macos/Provider.swift".into(), include_str!("install/window-capture/Provider.swift").into()),
            ("macos/Frame.swift".into(), include_str!("install/window-capture/Frame.swift").into()),
            ("macos/Audio.swift.in".into(), include_str!("install/window-capture/Audio.swift").into()),
            ("macos/Encoder.swift.in".into(), include_str!("install/window-capture/Encoder.swift").into()),
            ("windows/Cargo.toml".into(), include_str!("install/window-capture/Cargo.toml.in").into()),
            ("windows/app.rs".into(), include_str!("install/window-capture/app.rs").into()),
            ("windows/session.rs".into(), include_str!("install/window-capture/session.rs").into()),
            ("windows/picker.rs".into(), include_str!("install/window-capture/picker.rs").into()),
            ("windows/frame.rs".into(), include_str!("install/window-capture/frame.rs").into()),
            ("windows/audio.rs".into(), include_str!("install/window-capture/audio.rs").into()),
            ("windows/packet.rs".into(), include_str!("install/window-capture/packet.rs").into()),
            ("windows/encoder.rs".into(), include_str!("install/window-capture/encoder.rs").into()),
            ("windows/encoding.rs".into(), include_str!("install/window-capture/encoding.rs").into()),
            ("windows/nv12.rs".into(), include_str!("install/window-capture/nv12.rs").into()),
            ("windows/queue.rs".into(), include_str!("install/window-capture/queue.rs").into()),
            ("windows/source.rs".into(), include_str!("install/window-capture/source.rs").into()),
        ],
        _ => {
            return Err(
                "Choose alarms, audio, camera, contacts, desktop-accessibility, desktop-window, documents, face-tracking, files, fit-actions, gallery, gamepad, global-pointer, global-shortcuts, group-storage, image-cache, kv-storage, live-text, login-item, maps, microphone, midi, process, process-speech, reading-editor, reading-text, reminders, scanner, scenes, screen-capture, screenshots, shortcut-holds, speech, speech-synthesis, storage, system-audio, watch-pulse, watch-workout, window-capture or window-resize."
                    .into(),
            )
        }
    };
    if files.iter().any(|(file, _)| file == "windows/Cargo.toml") {
        let lock = if name == "window-capture" {
            include_str!("install/window-capture/Cargo.lock")
        } else {
            include_str!("install/win32.lock")
        };
        files.push(("windows/Cargo.lock".into(), lock.into()));
    }
    Ok(files)
}

/// A new package has one working call on each target.
pub fn starter(name: &str) -> Vec<(String, String)> {
    let class = crate::codegen::pascal_slug(name);
    let swift = format!(
        r#"import ExactAppModules
import struct ExactModules.CallContext
import enum ExactModules.ModuleCallError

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

pub(super) fn group_id(grant: &str) -> Option<&str> {
    let id = grant.strip_prefix("group:")?.strip_suffix('/')?;
    let (prefix, suffix) = id.split_once('.')?;
    if prefix != "group"
        && !(prefix.len() == 10
            && prefix
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()))
    {
        return None;
    }
    let mut parts = suffix.split('.');
    parts
        .all(|part| {
            !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        .then_some(id)
}

pub fn group_files(manifest: &serde_json::Value) -> Result<Vec<(String, String)>, String> {
    let mut grants = super::grant_lines(manifest).filter(|s| s.starts_with("group:"));
    let Some(id) = grants
        .next()
        .and_then(group_id)
        .filter(|_| grants.next().is_none())
    else {
        return Err("Add one App Group root to app.json grants, for example \"group:group.org.example.shared/\".".into());
    };
    Ok([
        (
            "macos/Provider.swift",
            include_str!("install/group-storage/Provider.swift"),
        ),
        (
            "macos/Files.swift",
            include_str!("install/group-storage/Files.swift"),
        ),
        (
            "module.contract",
            include_str!("install/group-storage/module.contract"),
        ),
        (
            "ios/Provider.swift",
            include_str!("install/group-storage/Provider.swift"),
        ),
        (
            "ios/Files.swift",
            include_str!("install/group-storage/Files.swift"),
        ),
    ]
    .into_iter()
    .map(|(path, source)| (path.into(), source.replace("GROUP_ID", id)))
    .collect())
}

fn speech_stream(package: &str) -> Option<(&'static str, crate::Target, &'static str)> {
    match package {
        "local/speech-synthesis" => Some((
            "speechSynthesisAudioStatus",
            crate::Target::Ios,
            "Offer manual playback instead.",
        )),
        "local/speech" => Some((
            "microphoneTranscript",
            crate::Target::Macos,
            "Replace microphoneTranscript() with stopListening() to get the final words.",
        )),
        _ => None,
    }
}

/// The calls that an installed Apple adapter implements, by its file. The second is an
/// earlier one, which an app can still have.
const APPLE_DOCUMENTS: [(&str, &[&str]); 2] = [
    (
        "apple/AppleDocuments.swift",
        &[
            "openDocuments",
            "createDocument",
            "readText",
            "writeText",
            "exportDocument",
        ],
    ),
    (
        "apple/TextDocuments.swift",
        &["openDocuments", "readText", "writeText"],
    ),
];

/// Keeping an installed file selects its calls, even after local edits.
fn apple_calls(
    schema: &crate::ModuleSchema,
    target: crate::Target,
) -> Option<&'static [&'static str]> {
    let files = (schema.package_id == "local/documents")
        .then(|| schema.slices[0].adapter_sources(target))??;
    let mut kept = APPLE_DOCUMENTS.iter();
    let (_, calls) = kept.find(|(file, _)| files.iter().any(|path| path == file))?;
    Some(calls)
}

/// The adapter and the release record must agree on which calls the provider implements.
pub(super) fn select_provider(schema: &mut crate::ModuleSchema, target: crate::Target) {
    if let Some((name, host, _)) = speech_stream(&schema.package_id) {
        if target != host {
            schema.streams.retain(|s| s.name != name);
        }
    }
    if let Some(calls) = apple_calls(schema, target) {
        schema
            .operations
            .retain(|op| calls.contains(&op.name.as_str()));
        schema.streams.clear();
    }
}

fn restrict_to_core(row: &mut crate::TargetSupport, reason: String) {
    row.predicates.push(crate::SupportPredicate {
        field: crate::SLICE_PREDICATE.into(),
        allowed_values: vec!["core".into()],
    });
    row.refusal_reason = Some(reason);
}

fn add_slice(schema: &mut crate::ModuleSchema, name: &str) {
    let mut extra = schema.slices[0].clone();
    extra.name = name.into();
    extra.link_unit.push_str(&format!("_{name}"));
    extra.contributions.clear();
    schema.slices.push(extra);
}

/// Keep the full interface for Contract and refuse only the unsupported slice.
pub(super) fn restrict_declaration(schema: &mut crate::ModuleSchema) {
    use crate::Target;
    if let Some((name, host, remedy)) = speech_stream(&schema.package_id) {
        let Some(status) = schema.streams.iter_mut().find(|s| s.name == name) else {
            return;
        };
        status.slice = host.as_str().into();
        add_slice(schema, host.as_str());
        for row in &mut schema.providers[0].targets {
            if row.target != host && row.supported {
                restrict_to_core(row, remedy.into());
            }
        }
        return;
    }
    if schema.package_id != "local/documents" {
        return;
    }
    let mut installed = None;
    for host in [Target::Ios, Target::Macos] {
        let Some(calls) = apple_calls(schema, host) else {
            continue;
        };
        let row = schema.providers[0]
            .targets
            .iter_mut()
            .find(|t| t.target == host)
            .unwrap();
        restrict_to_core(
            row,
            format!(
                "Use {}. The other document calls require Android.",
                calls.join(", ")
            ),
        );
        installed = Some(calls);
    }
    if let Some(calls) = installed {
        add_slice(schema, "android");
        for op in &mut schema.operations {
            if !calls.contains(&op.name.as_str()) {
                op.slice = "android".into();
            }
        }
        for stream in &mut schema.streams {
            stream.slice = "android".into();
        }
    }
}
