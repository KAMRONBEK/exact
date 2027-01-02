use super::*;

const APP: &str = r#"use { AddressEntry, findContacts } from "local/contacts"
use listFiles from "local/storage"
use gamepadShortcuts from "local/gamepad"
use addReminder from "local/reminders"
use { requestCamera, camera-preview } from "local/camera"
use { startListening, stopListening } from "local/speech"
use speak, cancelSpeech, speechSynthesisState, SpeechUtteranceInfo, SpeechSynthesisState from "local/speech-synthesis"

component App:
  mutation names as shape string[]
  mutation people as shape AddressEntry[]
  mutation reminder as shape string
  mutation allowed as shape bool
  mutation listening as shape bool
  mutation words as shape string
  mutation reading as shape SpeechUtteranceInfo
  resource word = speechSynthesisState() as shape SpeechSynthesisState
  resource shortcuts = gamepadShortcuts() as shape string[] else empty()
  state phase = "starting"
  state message = ""
  action search:
    send names = listFiles(cache=false)
    send people = findContacts(query="Shop")
  action add:
    send reminder = addReminder(title="Read", timeZone="America/Los_Angeles", year=2028, month=2, day=29, hour=16, minute=30)
  action enable:
    send allowed = requestCamera()
  action update(value: string):
    phase = value
  action shoot:
    camera-preview.shutter(target="finder")
  action again:
    camera-preview.retake(target="finder")
  action listen:
    send listening = startListening(locale="en-US")
  action finish:
    send words = stopListening()
  action read:
    send reading = speak(text="🍵を飲む", lang="ja-JP")
  action stop:
    cancelSpeech()
  action unavailable(reason: string):
    message = reason
  view:
    column:
      button "Search" press=search
      button "Remind" press=add
      button "Allow camera" press=enable
      button "Listen" press=listen
      button "Finish" press=finish
      button "Read" press=read
      button "Stop" press=stop
      text word.utterance
      text shortcuts.length.toString()
      camera-preview(id="finder", front=true, phase=update, width="100%", height=160, unavailable=unavailable)
      button "Shoot" press=shoot disabled=(phase != "live")
      button "Retake" press=again disabled=(phase != "review")
      text message
"#;

fn installed(check: impl Fn(&str, &Packages)) {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for name in [
        "contacts",
        "gamepad",
        "reminders",
        "camera",
        "speech",
        "speech-synthesis",
        "storage",
    ] {
        let root = app.join("modules").join(name);
        for (file, content) in local::install::files(name).unwrap() {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
    }
    let manifest = serde_json::json!({
        "app":{"name":"Device","id":"dev.exact.device"},
        "packages":["local/contacts","local/gamepad", "local/reminders", "local/camera", "local/speech","local/speech-synthesis","local/storage"],
        "grants":["contacts.read","reminders.write","media.camera","speech.recognize","media.microphone","storage.files"],
        "apple":{"permissions":{
            "NSContactsUsageDescription":"Find a delivery contact.",
            "NSRemindersFullAccessUsageDescription":"Add shopping reminders.",
            "NSCameraUsageDescription":"Show a camera preview.",
            "NSMicrophoneUsageDescription":"Record a spoken note.",
            "NSSpeechRecognitionUsageDescription":"Transcribe notes."
        }}
    });
    let entry = app.join("app.contract");
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    fs::write(&entry, APP).unwrap();
    for host in ["ios", "macos"] {
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&entry, host).unwrap()
        else {
            panic!()
        };
        let selected = if host == "ios" {
            ios(&plan, app)
        } else {
            macos(&plan, app)
        }
        .unwrap();
        assert_eq!(selected.providers.len(), 7);
        assert_eq!(selected.purposes.len(), 5);
        assert!(selected.calls && selected.views);
        check(host, &selected);
    }

    let (_app, pkg) = dictionary_app();
    check("ios", &pkg);

    let capture = tempfile::tempdir().unwrap();
    let app = capture.path();
    for (file, content) in local::install::files("window-capture").unwrap() {
        let path = app.join("modules/window-capture").join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    let entry = app.join("app.contract");
    fs::copy(
        root().join("modules/schema/src/local/install/window-capture/example.contract"),
        &entry,
    )
    .unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.capture","name":"Capture"},"packages":["local/window-capture"],"grants":["device.window-capture"]}"#,
    )
    .unwrap();
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&entry, "macos").unwrap()
    else {
        panic!()
    };
    let encoder = app.join("modules/window-capture/macos/Encoder.swift");
    let audio = encoder.with_file_name("Audio.swift");
    let selected = macos(&plan, app).unwrap();
    assert!(!selected.providers[0].sources.contains(&encoder));
    assert!(!selected.providers[0].sources.contains(&audio));
    check("macos", &selected);
    fs::rename(encoder.with_extension("swift.in"), &encoder).unwrap();
    let provider = encoder.with_file_name("Provider.swift");
    let mut source = fs::read_to_string(&provider).unwrap();
    let guide = fs::read_to_string(root().join("modules/AUTHORING.md")).unwrap();
    with_window_encoder(&mut source, &guide);
    source.push_str(
        "\nfunc receive(_ sample: WindowEncoder.Sample) {}\nfunc finish(_ error: Error?) {}\n",
    );
    fs::write(&provider, &source).unwrap();
    let selected = macos(&plan, app).unwrap();
    assert!(selected.providers[0].sources.contains(&encoder));
    assert!(!selected.providers[0].sources.contains(&audio));
    check("macos", &selected);

    fs::rename(audio.with_extension("swift.in"), &audio).unwrap();
    let guide = window_audio_guide(&guide);
    let schema = app.join("modules/window-capture/module.contract");
    let mut contract = fs::read_to_string(&schema).unwrap();
    let scope = guide_code(guide, "enum WindowAudioScope =");
    let read = guide_code(guide, "read windowAudioScope(");
    contract.insert_str(0, &format!("{scope}\n"));
    contract.push_str(&format!("\n  {read}\n"));
    fs::write(schema, contract).unwrap();
    let (_, example) = guide.split_once("```contract\n").unwrap();
    fs::write(&entry, example.split_once("```").unwrap().0).unwrap();
    let mut source = with_window_audio(source, guide);
    source.push_str("\nfunc receiveAudio(_ sample: WindowAudio.Sample) {}\n");
    fs::write(provider, source).unwrap();
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&entry, "macos").unwrap()
    else {
        panic!()
    };
    let selected = macos(&plan, app).unwrap();
    assert!(selected.providers[0].sources.contains(&audio));
    check("macos", &selected);
}

#[cfg(target_os = "macos")]
#[test]
fn camera_scene_routing() {
    let app = fs::read_to_string(root().join("apple/swift/App.swift")).unwrap();
    let native =
        fs::read_to_string(root().join("apple/native-views/NativeViewHost.swift")).unwrap();
    let start = app.find("  func application(").unwrap();
    let method = app[start..].split_once("\n}").unwrap().0;
    let hooks = app
        .lines()
        .chain(native.lines())
        .filter(|line| line.contains("func ownsScene("))
        .collect::<Vec<_>>()
        .join("\n");
    let source = format!(
        r#"
class UIApplication {{}}
class UIScene {{ class ConnectionOptions {{}} }}
enum Role {{ case windowApplication, accessory }}
class UISceneConfiguration {{
  var delegateClass: AnyClass?
  init(name: String, sessionRole: Role) {{}}
}}
class UISceneSession {{
  var role = Role.windowApplication
  let configuration = UISceneConfiguration(name: "System", sessionRole: .accessory)
}}
class SceneDelegate {{}}
func appSceneDelegate(_ type: AnyClass) -> AnyClass {{ type }}
@MainActor func prepareRenderer(_: UIApplication) {{}}
{hooks}
@MainActor class AppDelegate {{
{method}
}}
let session = UISceneSession()
@MainActor func connect() -> UISceneConfiguration {{
  AppDelegate().application(UIApplication(), configurationForConnecting: session, options: .init())
}}
precondition(connect().delegateClass === SceneDelegate.self)
session.role = .accessory
precondition(connect() === session.configuration)
precondition(session.configuration.delegateClass == nil)
"#
    );
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("main.swift");
    fs::write(&file, source).unwrap();
    assert!(std::process::Command::new("swift")
        .args(["-swift-version", "6"])
        .arg(file)
        .status()
        .unwrap()
        .success());
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires Xcode 27.1 or later and runs the camera view on an owned simulator"]
fn camera_prompt_guide() -> crate::Result<()> {
    use crate::simulator::Simulator;
    let guide = fs::read_to_string(root().join("modules/AUTHORING.md")).unwrap();
    let section = guide
        .split_once("### Show a sentence on the outer display of iPhone Duo")
        .unwrap()
        .1
        .split_once("\n## ")
        .unwrap()
        .0;
    let mut swift = section
        .split("```swift\n")
        .skip(1)
        .map(|block| block.split_once("```").unwrap().0);
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let camera = app.join("modules/camera");
    for (file, content) in local::install::files("camera").unwrap() {
        let path = camera.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    let manifest = serde_json::json!({
        "app":{"name":"Prompt","id":"dev.exact.prompt"},
        "packages":["local/camera"],
        "grants":["media.camera"],
        "apple":{"permissions":{"NSCameraUsageDescription":"Show the rear camera during practice."}}
    });
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    fs::write(
        app.join("app.contract"),
        section
            .split_once("```contract\n")
            .unwrap()
            .1
            .split_once("```")
            .unwrap()
            .0,
    )
    .unwrap();
    let literal = |prefix: &str| section.split('`').find(|s| s.starts_with(prefix)).unwrap();
    let schema = camera.join("module.contract");
    let mut contract = fs::read_to_string(&schema).unwrap();
    contract.push_str(&format!("\n    {}\n", literal("prop sentence")));
    fs::write(schema, contract).unwrap();
    let provider = camera.join("apple/Provider.swift");
    let mut source = fs::read_to_string(&provider).unwrap();
    source.push_str(swift.next().unwrap());
    for marker in [
        "private final class Surface: ExactNativeView {\n",
        "override func update(_ props: Props) {\n",
    ] {
        let at = source
            .find(marker)
            .unwrap_or_else(|| panic!("missing camera prompt insertion point: {marker}"));
        source.insert_str(at + marker.len(), swift.next().unwrap());
    }
    assert!(swift.next().is_none());
    source.push_str(
        r#"
#if os(iOS)
@_cdecl("pressNext") @MainActor public func pressNext() {
  let feed = Feed(events: ExactNativeEvents(emit: { _, _ in }, onIntrinsicSize: { _ in }))
  for sentence in ["Read this aloud.", "Try the next sentence."] {
    try! feed.setProps(["front": "false", "sentence": sentence])
  }
  print((feed.view.subviews[0] as! Surface).model.sentence)
}
#endif
"#,
    );
    fs::write(&provider, &source).unwrap();
    compile("macos", &packages_for(app, "macos"));

    // The lens stays the same, so an assignment after its guard misses the second sentence.
    let guard = "    guard preview.select(props.front) else { return }\n";
    let (before, after) = source.split_once(guard).unwrap();
    let (start, assignment) = before.split_at(before.rfind("    #if os(iOS)\n").unwrap());
    let late = format!("{start}{guard}{assignment}{after}");
    let mut device = Simulator::named("camera-prompt")?;
    for (source, sentence) in [
        (source.as_str(), "Try the next sentence.\n"),
        (&late, "Read this aloud.\n"),
    ] {
        fs::write(&provider, source).unwrap();
        let out = tempfile::tempdir().unwrap();
        let mut args = build("ios", &packages_for(app, "ios"), out.path());
        let main = out.path().join("main.swift");
        fs::write(
            &main,
            "@_silgen_name(\"pressNext\") func pressNext()\npressNext()\n",
        )
        .unwrap();
        let program = out.path().join("prompt");
        args.extend([&main, Path::new("-o"), &program].map(|arg| arg.display().to_string()));
        crate::run_swift(&args, out.path())?;
        let result = device.run_probe(&program)?;
        assert_eq!(
            String::from_utf8_lossy(&result.stdout),
            sentence,
            "{result:?}"
        );
    }
    device.delete()
}

fn dictionary_app() -> (tempfile::TempDir, Packages) {
    let guide = fs::read_to_string(root().join("modules/AUTHORING.md")).unwrap();
    let (_, example) = guide.split_once("### Read a picked file in place").unwrap();
    let app = tempfile::tempdir().unwrap();
    for (lang, file) in [
        ("contract", "app.contract"),
        ("json", "app.json"),
        ("text", "modules/dictionary/module.contract"),
        ("swift", "modules/dictionary/ios/Dictionary.swift"),
    ] {
        let path = app.path().join(file);
        let (_, source) = example.split_once(&format!("```{lang}\n")).unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source.split_once("```").unwrap().0).unwrap();
    }
    let entry = app.path().join("app.contract");
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&entry, "ios").unwrap()
    else {
        panic!()
    };
    let pkg = ios(&plan, app.path()).unwrap();
    assert!(pkg.picked_files && pkg.calls);
    (app, pkg)
}

#[cfg(target_os = "macos")]
#[test]
fn picker_registers_selections_with_the_dictionary_provider() {
    use crate::build::{compile_app_from, product_directory, Options};
    let (app, _) = dictionary_app();
    let entry = app.path().join("app.contract");
    for name in ["dictionary", "dictionary-image"] {
        if name == "dictionary-image" {
            let mut source = fs::read_to_string(&entry).unwrap();
            source
                .push_str("      image \"app:/tmp/photo.png\" width=20 height=20 alt=\"Cover\"\n");
            fs::write(&entry, source).unwrap();
        }
        let options = Options {
            simulator: true,
            development: false,
            reference: false,
        };
        compile_app_from(options, name, &entry).unwrap();
        let obj = product_directory("compile-only")
            .join(format!("simulator-{name}-core-release/ExactHello.o"));
        let symbols = crate::run("xcrun", &strings(&["nm", "-u", obj.to_str().unwrap()])).unwrap();
        assert!(symbols.contains("registerPickedFiles"), "{name}");
    }
}

#[test]
fn selects_each_device_provider_and_purpose() {
    installed(|_, _| {});
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "hourly: compiles the installed Swift device providers"]
fn builds_device_providers_for_both_apple_hosts() {
    installed(compile);
}

/// The provider reaches the coordinator that the app links, which an installed host lacks.
#[test]
fn an_app_with_background_calls_is_linked_whole() {
    let app = root().join("modules/packages/background/tests/feeds");
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&app.join("app.contract"), "ios").unwrap()
    else {
        panic!()
    };
    let packages = ios(&plan, &app).unwrap();
    assert!(packages.has_module("ExactBackground"));
    assert!(!packages.can_reuse_host());
}

#[cfg(target_os = "macos")]
#[path = "sign_in_tests.rs"]
mod sign_in;

#[cfg(target_os = "macos")]
#[test]
fn app_icon_links_both_calls_on_ios() {
    let app = root().join("modules/packages/app-icon/tests/settings");
    let pkg = packages_for(&app, "ios");
    let provider = &pkg.providers[0];
    assert_eq!(provider.module, "ExactAppIcon");
    assert!(provider.bindings.contains("setAppIcon"));
    assert!(provider.bindings.contains("appIcon"));
    compile("ios", &pkg);

    let path = &provider.sources[0];
    assert!(path.ends_with("swift/AppIcon.swift"));
    let source = fs::read_to_string(path)
        .unwrap()
        .replace("import ExactAppModules", "")
        .replace("import ExactModules", "")
        .replace("import UIKit", "");
    run_provider(include_str!("../../../tests/AppIconTest.swift"), &source);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "hourly: compiles the Swift passkey provider"]
fn builds_the_passkey_provider_for_both_apple_hosts() {
    compile_example("passkeys/tests/account");
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "hourly: compiles the Swift search for services on the local network"]
fn builds_the_search_for_nearby_services_for_both_apple_hosts() {
    compile_example("local-network/tests/speakers");
}

#[path = "audio_provider_tests.rs"]
mod audio;

#[cfg(target_os = "macos")]
#[path = "secret_tests.rs"]
mod secrets;

#[cfg(target_os = "macos")]
mod global_pointer_tests;

#[cfg(target_os = "macos")]
mod login_item_tests;

#[cfg(target_os = "macos")]
fn compile_example(app: &str) {
    let app = root().join("modules/packages").join(app);
    compile_app(&app);
}

#[cfg(target_os = "macos")]
fn compile_app(app: &Path) {
    for host in ["ios", "macos"] {
        compile(host, &packages_for(app, host));
    }
}

#[cfg(target_os = "macos")]
fn packages_for(app: &Path, host: &str) -> Packages {
    let entry = app.join("app.contract");
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&entry, host).unwrap()
    else {
        panic!()
    };
    let resolve = if host == "ios" { ios } else { macos };
    resolve(&plan, app).unwrap()
}

#[cfg(target_os = "macos")]
fn compile(host: &str, pkg: &Packages) {
    build(host, pkg, tempfile::tempdir().unwrap().path());
}

/// Compiles the providers into `out` and returns the `swiftc` arguments that link them.
#[cfg(target_os = "macos")]
fn build(host: &str, pkg: &Packages, out: &Path) -> Vec<String> {
    let (sdk_name, triple) = if host == "ios" {
        ("iphonesimulator", "arm64-apple-ios16.0-simulator")
    } else {
        ("macosx", "arm64-apple-macos14.0")
    };
    let sdk = crate::run("xcrun", &strings(&["--sdk", sdk_name, "--show-sdk-path"])).unwrap();
    let sdk = sdk.trim();
    let ctx = Build {
        out,
        cache: out,
        resources: out,
        sdk,
        sdk_name,
        triple,
        has_exact_modules: false,
    };
    let mut args = strings(&["swiftc", "-sdk", sdk, "-target", triple]);
    args.extend(pkg.attach(&ctx, &mut Vec::new()).unwrap());
    args
}

#[cfg(target_os = "macos")]
#[test]
fn storage_appends_without_losing_a_record_and_rejects_paths_and_links() {
    let dir = tempfile::tempdir().unwrap();
    let source = local::install::files("storage")
        .unwrap()
        .into_iter()
        .find(|(name, _)| name == "apple/Files.swift")
        .unwrap()
        .1;
    let cases = r#"let root = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
let files = AppFiles(root: root)
let data = Data(repeating: 201, count: 120000)
try files.locked { try $0.write("photo.jpg", data, append: false) }
let saved = try files.locked {try $0.read("photo.jpg")}
precondition(saved == data)
DispatchQueue.concurrentPerform(iterations: 32) { i in
  try! files.locked { try $0.write("queue", Data([UInt8(i)]), append: true) }
}
let log = try files.locked { try $0.read("queue") }
precondition(log.sorted() == Array<UInt8>(0..<32))
try FileManager.default.createSymbolicLink(at: root.appendingPathComponent("escape"), withDestinationURL: root.appendingPathComponent("queue"))
for name in ["escape", "../bad", ".hidden", "bad\\x", "/tmp/test", "", "a\n"] {
    let accepted = try? files.locked { try $0.write(name, data, append: false); return true }
    precondition(accepted == nil)
}
let names = try files.locked {try $0.list()}
precondition(names == ["photo.jpg", "queue"])
let migrated = AppFiles(root: root.deletingLastPathComponent().appendingPathComponent("new"))
let missing = try? migrated.importIfAbsent(from: root, keys: ["queue", "missing"])
precondition(missing == nil && !FileManager.default.fileExists(atPath: migrated.root.path))
let link = try? migrated.importIfAbsent(from: root, keys: ["escape"])
precondition(link == nil)
let first = try migrated.importIfAbsent(from: root, keys: ["queue", "photo.jpg"])
precondition(first)
try migrated.locked {
    let copy = try $0.read("photo.jpg")
    precondition(copy == data)
    try $0.write("queue", data, append: false)
}
let repeated = try migrated.importIfAbsent(from: root, keys: ["queue", "photo.jpg"])
precondition(!repeated)
let kept = try migrated.read("queue")
let original = try files.read("queue")
precondition(kept == data && original == log)
let removed = try files.locked { try $0.remove("photo.jpg") }
precondition(removed)
let again = try files.locked { try $0.remove("photo.jpg") }
precondition(!again)

"#;
    // One Swift module holds this source and the host's own reader of saved files.
    // The app may give its file any name, such as that of the type.
    let module = dir.path().join("AppFiles.swift");
    fs::write(&module, source).unwrap();
    let main = dir.path().join("main.swift");
    fs::write(&main, format!("import Foundation\n{cases}")).unwrap();
    let host = crate::root().join("apple/image-pipeline/ExactAppFiles.swift");
    let program = dir.path().join("files-test");
    let mut compile = std::process::Command::new("xcrun");
    compile.args(["swiftc", "-o"]).arg(&program);
    compile.args([main, module, host]);
    let mut run = std::process::Command::new(&program);
    run.arg(dir.path().join("files"));
    for command in [&mut compile, &mut run] {
        let result = command.output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn speech_reader_retires_voice_lookups_and_rejects_stale_ranges() {
    // Exercise the macOS entry point and the reader's iOS holds with the same voice double.
    run_provider(
        include_str!("../../../tests/SpeechReaderTest.swift"),
        &provider_source("speech-synthesis").replace("#if os(iOS)", "#if true"),
    );
}

#[cfg(target_os = "macos")]
#[test]
fn audio_mixes_before_replacement_and_retires_pending_starts() {
    let fixture = include_str!("../../../tests/AudioTest.swift");
    let provider = provider_source("audio") + "\n" + &provider_source("microphone");
    run_provider(fixture, &provider);
    run_provider(
        &fixture.replace("#if os(iOS)", "#if true"),
        &provider
            .replace("#if os(iOS)", "#if true")
            .replace("import UIKit", ""),
    );
}

#[cfg(target_os = "macos")]
#[test]
fn a_cancelled_dictionary_check_does_not_search() {
    let source = include_str!("../../../../../modules/packages/dictionary/swift/Dictionary.swift");
    // The test's own `DCSCopyTextDefinition` takes the place of the system's.
    let (_, macos) = source.split_once("#if os(macOS)").unwrap();
    let (queue, _) = macos.split_once("#else").unwrap();
    run_provider(include_str!("../../../tests/DictionaryTest.swift"), queue);
}

#[cfg(target_os = "macos")]
#[test]
fn gamepad_shortcuts_follow_the_connected_profiles() {
    let provider = provider_source("gamepad").replace("GCController.controllers()", "[initial]");
    run_provider(include_str!("../../../tests/GamepadTest.swift"), &provider);
}

#[cfg(target_os = "macos")]
#[test]
fn midi_notes_keep_the_time_of_their_virtual_source() {
    run_installed("midi", include_str!("../../../tests/MidiTest.swift"));
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_shortcut_holds_release_once_and_limit_escape_to_the_hold() {
    run_installed(
        "shortcut-holds",
        include_str!("../../../tests/ShortcutHoldsTest.swift"),
    );
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_focused_text_checks_the_caret_before_and_after_the_read() {
    run_installed(
        "desktop-accessibility",
        include_str!("../../../tests/FocusedTextTest.swift"),
    );
}

fn guide_code<'a>(section: &'a str, prefix: &str) -> &'a str {
    section.split('`').find(|s| s.starts_with(prefix)).unwrap()
}

fn with_window_encoder(source: &mut String, guide: &str) {
    let (_, section) = guide.split_once("### Encode the window on macOS").unwrap();
    let (_, example) = section.split_once("```swift\n").unwrap();
    let start = source.find("let frames =").unwrap();
    let end = source.find("capture.choose()").unwrap();
    source.replace_range(start..end, example.split_once("```").unwrap().0);
    let color = guide_code(section, "options.colorSpaceName =");
    let at = source.find("options.pixelFormat").unwrap();
    source.insert_str(at, &format!("{color}\n"));
}

fn window_audio_guide(guide: &str) -> &str {
    let (_, section) = guide.split_once("### Include app audio on macOS").unwrap();
    section.split("\n### ").next().unwrap()
}

fn with_window_audio(mut provider: String, section: &str) -> String {
    let mut swift = section
        .split("```swift\n")
        .skip(1)
        .map(|block| block.split_once("```").unwrap().0);
    let enabled = guide_code(section, "options.capturesAudio =");
    provider = provider.replace("options.capturesAudio = false", enabled);
    for before in [
        "  private let frames: WindowFrames",
        "      try await stream.startCapture()",
        "    return code ==",
    ] {
        let at = provider
            .find(before)
            .unwrap_or_else(|| panic!("missing insertion point for window audio: {before}"));
        provider.insert_str(at, swift.next().unwrap());
    }
    assert!(swift.next().is_none());
    if let Some(at) = provider.find("worker = frames.output") {
        let audio = guide_code(section, "audio = ");
        provider.insert_str(at, &format!("{audio}, "));
        for call in ["finish(nil)", "finish(error)"] {
            let queued = guide_code(section, &format!("audio.async {{ {call}"));
            provider = provider.replace(call, queued);
        }
    }
    provider
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_a_moved_window_stays_in_reach_and_never_takes_the_focus() {
    run_installed(
        "desktop-window",
        include_str!("../../../tests/DesktopWindowTest.swift"),
    );
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_faults_of_a_moved_window_are_noticed() {
    let fixture = include_str!("../../../tests/DesktopWindowTest.swift");
    let provider = provider_source("desktop-window");
    let moved = "window.setFrame(frame, display: true)";
    let raised = format!("{moved}; window.makeKeyAndOrderFront(nil)");
    let seeds = [
        ("y: all[0].frame.maxY - rect.maxY", "y: rect.minY"),
        ("if reachable { return frame }", "return frame"),
        (moved, &raised),
        ("window.frame == last, ", ""),
        (
            "await Task { await glide(move, window, to: frame) }.value",
            "await glide(move, window, to: frame)",
        ),
        (" || window.inLiveResize", ""),
        (
            "let frame = goal ?? window.frame",
            "let frame = window.frame",
        ),
        (
            "window.contentAspectRatio = CGSize(width: args.ratio, height: 1)",
            "",
        ),
    ];
    std::thread::scope(|scope| {
        for (from, to) in seeds {
            assert_eq!(provider.matches(from).count(), 1, "{from}");
            let provider = provider.replace(from, to);
            scope.spawn(move || {
                let (_dir, mut program) = build_provider(fixture, &provider);
                let result = program.output().unwrap();
                assert!(!result.status.success(), "{to} went unnoticed");
            });
        }
    });
}

#[cfg(target_os = "macos")]
fn run_installed(module: &str, fixture: &str) {
    run_provider(fixture, &provider_source(module));
}

#[cfg(target_os = "macos")]
fn provider_source(module: &str) -> String {
    let source = local::install::files(module)
        .unwrap()
        .into_iter()
        .find(|(name, _)| name.ends_with("/Provider.swift"))
        .unwrap()
        .1;
    source
        .replace("import ExactAppModules", "")
        .replace("import ExactModules", "")
        .replace(".seconds(5)", "context.limit")
}

fn run_provider(fixture: &str, provider: &str) {
    let (_dir, mut program) = build_provider(fixture, provider);
    let result = program.output().unwrap();
    assert!(result.status.success(), "{result:?}");
}

fn build_provider(fixture: &str, provider: &str) -> (tempfile::TempDir, std::process::Command) {
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("Provider.swift");
    fs::write(&main, format!("{fixture}\n{provider}")).unwrap();
    let program = dir.path().join("provider");
    let mut compile = std::process::Command::new("xcrun");
    compile
        .args(["swiftc", "-swift-version", "6", "-parse-as-library"])
        // Apple's frameworks call back on queues of their own. Trap as an installed app does.
        .arg("-enable-actor-data-race-checks")
        .arg(main)
        .arg("-o")
        .arg(&program);
    let result = compile.output().unwrap();
    assert!(result.status.success(), "{result:?}");
    (dir, std::process::Command::new(program))
}

#[cfg(target_os = "macos")]
#[path = "file_provider_tests.rs"]
mod files;

#[test]
fn live_video_reads_fragmented_jpegs() {
    let viewer = root().join("apps/live-video");
    let load = |target| local::load(&viewer, "local/live-video", target);
    for target in Target::ALL.into_iter().filter(|t| *t != Target::Macos) {
        let reason = load(target).unwrap_err();
        let path = format!("modules/live-video/{}/", target.as_str());
        assert!(reason.contains(&path), "{reason}");
    }
    let module = load(Target::Macos).unwrap();
    let sources = module.slices[0].adapter_sources(Target::Macos).unwrap();
    let frames = "macos/Frames.swift";
    assert!(sources.iter().any(|s| s == frames), "{sources:?}");
    let reader = fs::read_to_string(viewer.join("modules/live-video").join(frames)).unwrap();
    // The reader imports ImageIO and VideoToolbox, so only a Mac can run it.
    if cfg!(target_os = "macos") {
        run_provider(
            include_str!("../../../tests/LiveVideoReader.swift"),
            &reader,
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn live_video_plays_generated_frames() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let viewer = root().join("apps/live-video");
    let entry = viewer.join("app.contract");
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&entry, "macos").unwrap()
    else {
        panic!()
    };
    let selected = macos(&plan, &viewer).unwrap();
    assert!(selected.views && !selected.calls && selected.purposes.is_empty());
    let mut program = build_view(app, &selected, Some("LiveVideo.swift"));
    assert!(program.status().unwrap().success());
}

#[cfg(target_os = "macos")]
fn build_view(app: &Path, selected: &Packages, fixture: Option<&str>) -> std::process::Command {
    build_view_for(app, selected, fixture, None)
}

#[cfg(target_os = "macos")]
fn build_view_for(
    app: &Path,
    selected: &Packages,
    fixture: Option<&str>,
    simulator: Option<&str>,
) -> std::process::Command {
    use std::process::Command;
    let provider = &selected.providers[0];
    fs::write(app.join("Bindings.swift"), &provider.bindings).unwrap();
    let swift = || {
        let mut cmd = Command::new("xcrun");
        if simulator.is_some() {
            cmd.args(["--sdk", "iphonesimulator"]);
        }
        cmd.current_dir(app).args([
            "swiftc",
            "-swift-version",
            "6",
            "-parse-as-library",
            "-I",
            ".",
        ]);
        if let Some(target) = simulator {
            cmd.args(["-target", target]);
        }
        cmd
    };
    for name in ["ExactModules", "ExactAppModules"] {
        let mut build = swift();
        build
            .args([
                "-emit-module",
                "-emit-object",
                "-whole-module-optimization",
                "-module-name",
                name,
            ])
            .arg(root().join(format!("modules/apple-runtime/{name}.swift")));
        if name == "ExactAppModules" {
            build.arg(root().join("modules/apple-runtime/ExactSDK.swift"));
            build.arg(root().join("modules/apple-runtime/UnsafeInteger.swift"));
        }
        assert!(build.status().unwrap().success());
    }
    let program = app.join("viewer");
    assert!(swift()
        .args(["Bindings.swift", "ExactModules.o", "ExactAppModules.o"])
        .args(&provider.sources)
        .args(fixture.map(|file| root().join("apple/tool/tests").join(file)))
        .arg("-o")
        .arg(&program)
        .status()
        .unwrap()
        .success());
    Command::new(program)
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires both Apple SDKs"]
fn fit_caption_keeps_whole_lines() {
    let app = root().join("contract/reference/docs/patterns/dashboard/chart");
    compile_app(&app);
    let provider = app.join("modules/fit-caption");
    let source = fs::read_to_string(provider.join("apple/Caption.swift")).unwrap();
    let (_, fit) = source.split_once("extension CaptionLabel").unwrap();
    run_provider(
        r#"
extension CaptionLabel {
  var shown: [String] { lines }
}

@main struct Test {
  @MainActor static func main() {
    let label = CaptionLabel()
    label.choices = [["24", "Week"], ["24"]]
    var reports: [CGSize] = []
    label.report = { reports.append($0) }
    let wide = ("Week" as NSString).size(withAttributes: [.font: label.bodyFont]).width
    for width in [wide, wide - 1, 8] {
      label.setFrameSize(CGSize(width: width, height: 60))
      label.fit()
      precondition(label.shown == label.choices[width == wide ? 0 : 1])
      precondition(reports.last == CGSize(width: width, height: 2 * label.lineHeight))
    }
    label.reported = .zero
    NSWorkspace.shared.notificationCenter.post(
      name: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil)
    precondition(reports.count == 4)
    label.report = nil
    label.setFrameSize(CGSize(width: 80, height: 60))
    label.fit()
    precondition(reports.count == 4)
  }
}
"#,
        &format!(
            "{}\nextension CaptionLabel{fit}",
            fs::read_to_string(provider.join("macos/FitCaption.swift")).unwrap()
        ),
    );
}

#[cfg(target_os = "macos")]
#[path = "camera_tests.rs"]
mod camera;

#[cfg(target_os = "macos")]
#[test]
fn gallery_saves_only_a_readable_image_after_authorization() {
    run_installed("gallery", include_str!("../../../tests/GalleryTest.swift"));
}

#[cfg(target_os = "macos")]
#[test]
fn image_cache_removes_only_the_kept_pictures() {
    run_installed(
        "image-cache",
        include_str!("../../../tests/ImageCacheTest.swift"),
    );
}

#[test]
fn gallery_requires_add_access_on_both_mobile_hosts() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for (name, content) in local::install::files("gallery").unwrap() {
        let path = app.join("modules/gallery").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    let entry = app.join("app.contract");
    fs::write(
        &entry,
        r#"use saveImage from "local/gallery"
component App:
  mutation result as shape string
  action keep:
    send result = saveImage(path="app:/data/edit.png")
  view:
    button "Save" press=keep
"#,
    )
    .unwrap();
    for approved in [false, true] {
        let manifest = serde_json::json!({
            "app":{"name":"Gallery","id":"dev.exact.gallery"},
            "packages":["local/gallery"],
            "grants":if approved {vec!["device.photos-add"]} else {vec![]},
            "apple":{"permissions":{"NSPhotoLibraryAddUsageDescription":"Save an edited copy."}}
        });
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        for host in ["ios", "android"] {
            let result = contract::compile_path_ported_for_target(&entry, host);
            if approved {
                result.unwrap();
            } else {
                let error = result.err().unwrap();
                assert!(
                    error.iter().any(|e| e.id == "manifest-grant-missing"
                        && e.message == "Add `device.photos-add` to grants in app.json."),
                    "{error:?}"
                );
            }
        }
    }
    fs::write(
        app.join("app.ts"),
        r#"import { fetch } from "exact:http";
import { saveImage } from "local/gallery";

export const grants = `net.fetch https://media.example.com
fs.write app:/data/photos`;

export async function downloadAndSave(): Promise<string> {
  const reply = await fetch("https://media.example.com/edit.png", {
    exactBodyTo: "app:/data/photos/edit.png"
  });
  if (!reply.exactBodyTo) return "failed";
  return await saveImage({ path: reply.exactBodyTo.path });
}
"#,
    )
    .unwrap();
    fs::write(
        &entry,
        r#"component App:
  mutation result as shape string
  action keep:
    send result = downloadAndSave()
  view:
    button "Save" press=keep
"#,
    )
    .unwrap();
    for host in ["ios", "android"] {
        contract::compile_path_ported_for_target(&entry, host).unwrap();
    }
}

#[path = "window_scene_tests.rs"]
mod window_scene;

#[cfg(target_os = "macos")]
#[path = "guide_signature_tests.rs"]
mod guide_signature;
#[path = "process_audio_tests.rs"]
mod process_audio;

#[cfg(target_os = "macos")]
#[test]
fn reading_text_preserves_the_selected_base() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for (name, content) in local::install::files("reading-text").unwrap() {
        let file = app.join("modules/reading-text").join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.reading","name":"Reading"},"packages":["local/reading-text"]}"#,
    )
    .unwrap();
    fs::copy(
        root().join("modules/schema/src/local/install/reading-text/sentence.contract"),
        app.join("app.contract"),
    )
    .unwrap();
    let mut program = build_view(
        app,
        &packages_for(app, "macos"),
        Some("ReadingSentence.swift"),
    );
    assert!(program.status().unwrap().success());
}

#[cfg(target_os = "macos")]
#[test]
fn mac_reading_editor_preserves_annotations() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for (name, content) in local::install::files("reading-editor").unwrap() {
        let file = app.join("modules/reading-editor").join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.reading","name":"Reading"},"packages":["local/reading-editor"]}"#,
    )
    .unwrap();
    let guide = fs::read_to_string(root().join("modules/AUTHORING.md")).unwrap();
    let example = guide_code(&guide, "contract\nuse reading-editor");
    fs::write(
        app.join("app.contract"),
        example.strip_prefix("contract\n").unwrap(),
    )
    .unwrap();
    let mut program = build_view(
        app,
        &packages_for(app, "macos"),
        Some("MacReadingEdits.swift"),
    );
    assert!(program.status().unwrap().success());
}

#[test]
fn live_text_tracks_the_displayed_page() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for (file, content) in local::install::files("live-text").unwrap() {
        let path = app.join("modules/live-text").join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.reader","name":"Reader"},"packages":["local/live-text"]}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r#"use live-text from "local/live-text"

component App:
  view:
    live-text(src="app:/data/page.jpg", width="100%", height=360)
"#,
    )
    .unwrap();
    for target in Target::ALL {
        let loaded = local::load(app, "local/live-text", target);
        if matches!(target, Target::Ios | Target::Macos) {
            loaded.unwrap();
        } else {
            let reason = loaded.unwrap_err();
            assert!(reason.contains("modules/live-text/"), "{reason}");
        }
    }
    #[cfg(target_os = "macos")]
    {
        compile("ios", &packages_for(app, "ios"));
        let apple = app.join("modules/live-text/apple");
        let swift = fs::read_to_string(apple.join("Provider.swift")).unwrap();
        // Switch pages between the analyzer returning and the view receiving its result.
        let source = swift
            .replace(
                "guard !Task.isCancelled,",
                "dispatchPrecondition(condition: .notOnQueue(.main))\n  guard !Task.isCancelled,",
            )
            .replace("NSHomeDirectory()", "CommandLine.arguments[1]")
            .replace(r#"Bundle.main.bundleIdentifier ?? """#, r#""test.reader""#)
            .replace(
                "let selection = Selection()",
                "var beforeDelivery: (() -> Void)?\n  let selection = Selection()",
            )
            .replace(
                "guard let result,",
                "self?.beforeDelivery?()\n      guard let result,",
            )
            .replace(
                "guard let result, self?.generation == generation",
                r#"guard let result, CommandLine.arguments.contains("--stale") || self?.generation == generation"#,
            );
        let fixture = include_str!("../../../tests/LiveText.swift");
        fs::write(apple.join("Provider.swift"), format!("{source}\n{fixture}")).unwrap();
        let mut program = build_view(app, &packages_for(app, "macos"), None);
        // The same check must catch a delivery with the generation guard disabled.
        match program.arg(app).status().unwrap().code() {
            Some(77) => eprintln!("VisionKit analysis unavailable on this Mac"),
            Some(0) => assert_eq!(program.arg("--stale").status().unwrap().code(), Some(42)),
            other => panic!("Live Text check failed: {other:?}"),
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn ink_pad_compiles_for_ios() {
    let app = root().join("apps/apple-gestures/ink");
    compile("ios", &packages_for(&app, "ios"));
}

#[cfg(target_os = "macos")]
#[test]
fn study_chart_replaces_the_ordered_series() {
    let app = root().join("apps/apple-vectors/activity");
    compile_app(&app);
    run_provider(
        include_str!("../../../tests/StudyChartCheck.swift"),
        &fs::read_to_string(app.join("modules/activity/apple/StudyChart.swift")).unwrap(),
    );
}

#[cfg(target_os = "macos")]
#[test]
fn accessibility_examples_stay_in_their_apps() {
    let uses_example = |app: &str| {
        let packages = packages_for(&root().join(app), "ios");
        packages.hatches.iter().any(|h| h == "playback")
            || packages
                .providers
                .iter()
                .any(|p| matches!(p.package.as_str(), "local/ink" | "local/activity"))
    };
    for app in ["apps/hello", "apps/shop"] {
        assert!(!uses_example(app), "{app}");
    }
    for app in [
        "apple/tool/tests/hatches/playback",
        "apps/apple-gestures/ink",
        "apps/apple-vectors/activity",
    ] {
        assert!(uses_example(app), "{app}");
    }
}

#[cfg(target_os = "macos")]
#[path = "window_capture_tests.rs"]
mod window_capture;

#[path = "scanner_tests.rs"]
mod scanner;

#[cfg(target_os = "macos")]
#[path = "outline_tests.rs"]
mod outline;

#[cfg(target_os = "macos")]
#[test]
fn documents_open_text_in_place_on_both_apple_hosts() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for (file, content) in local::install::files("documents").unwrap() {
        let path = app.join("modules/documents").join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    fs::write(app.join("app.json"),r#"{"app":{"id":"example.editor","name":"Editor"},"packages":["local/documents"],"grants":["storage.documents"]}"#).unwrap();
    fs::write(
        app.join("app.contract"),
        include_str!("../../../../../modules/schema/src/local/install/documents/text.contract"),
    )
    .unwrap();
    compile_app(app);
    let source = include_str!(
        "../../../../../modules/schema/src/local/install/documents/AppleDocuments.swift"
    );
    let provider = source
        .replace("import ExactAppModules", "")
        .replace("import ExactModules", "");
    run_provider(
        include_str!("../../../tests/AppleDocumentsTest.swift"),
        &provider,
    );
}

#[cfg(target_os = "macos")]
#[test]
fn app_icon_reports_a_fixed_icon_on_macos() {
    let app = root().join("modules/packages/app-icon/tests/settings");
    let pkg = packages_for(&app, "macos");
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path();
    let mut args = build("macos", &pkg, out);
    let test = r#"
import Foundation
import ExactModules
import ExactAppModules
import ExactAppIcon

@main struct Test {
  @MainActor static func main() async throws {
    let module = ExactAppIconProvider().init(context: ExactModuleContext())
    func invoke(_ name: String, pressed: Bool) async throws -> Data {
      let context = CallContext(
        sessionId: 1, generation: 1, owner: 1, requestId: 1, origin: pressed ? .userGesture : .app,
        userActivation: pressed, foreground: true)
      return try await ExactAppIconInvoke(module, name, context, Data("{}".utf8))
    }
    let bytes = try await invoke("appIcon", pressed: false)
    let state = try JSONSerialization.jsonObject(with: bytes) as! [String: Any]
    precondition(state["available"] as? Bool == false && state["icons"] as? [String] == [])
    precondition(state["icon"] == nil || state["icon"] is NSNull)
    for pressed in [false, true] {
      do {
        _ = try await invoke("setAppIcon", pressed: pressed)
        fatalError("Changed a fixed icon")
      } catch ModuleCallError.declaredRefusal(let reason) {
        precondition(reason == (pressed ? "Alternate icons are unavailable on macOS."
          : "Presentation needs a foreground user action"))
      }
    }
  }
}
"#;
    fs::write(out.join("Test.swift"), test).unwrap();
    args.extend(strings(&[
        "-parse-as-library",
        "-I",
        ".",
        "Test.swift",
        "-o",
        "test",
    ]));
    crate::run_swift_in(out, &args, out).unwrap();
    crate::run(out.join("test").to_str().unwrap(), &[]).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn fit_actions_builds_for_both_apple_hosts() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for (name, content) in local::install::files("fit-actions").unwrap() {
        let file = app.join("modules/fit-actions").join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.actions","name":"Actions"},"packages":["local/fit-actions"]}"#,
    )
    .unwrap();
    fs::copy(
        root().join("modules/schema/src/local/install/fit-actions/row.contract"),
        app.join("app.contract"),
    )
    .unwrap();
    compile_app(app);
}

#[cfg(target_os = "macos")]
fn with_avatar_renderer(source: &str) -> String {
    source.replace(
        "latest = values.map { (time, $0) }",
        r#"latest = values.map { (time, $0) }
    guard let values else { return renderer.reset() }
    renderer.update(values, at: time)"#,
    )
}

#[cfg(target_os = "macos")]
#[test]
fn face_tracking_delivers_native_frames() {
    let fixture = include_str!("../../../tests/FaceTracking.swift");
    let provider =
        with_avatar_renderer(&provider_source("face-tracking").replace("import ARKit", ""));
    run_provider(fixture, &provider);
    for (from, to) in [
        (
            "write(face.leftEyeTransform, at: 56)\n      write(face.rightEyeTransform, at: 60)",
            "write(face.rightEyeTransform, at: 56)\n      write(face.leftEyeTransform, at: 60)",
        ),
        ("try Task.checkCancellation()", ""),
    ] {
        assert_eq!(provider.matches(from).count(), 1);
        let (_dir, mut program) = build_provider(fixture, &provider.replace(from, to));
        assert!(!program.output().unwrap().status.success(), "{from}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn face_tracking_replays_mac_landmarks() {
    let (context, _) = include_str!("../../../tests/FaceTracking.swift")
        .split_once("final class ARFaceTrackingConfiguration")
        .unwrap();
    let replay = include_str!("../../../tests/MacFaceTracking.swift");
    let (_, source) = local::install::files("face-tracking")
        .unwrap()
        .into_iter()
        .find(|(path, _)| path == "macos/Provider.swift")
        .unwrap();
    let provider = source
        .replace("import ExactAppModules", "")
        .replace("import ExactModules", "");
    let fixture = format!("{context}\n{replay}");
    let provider = with_avatar_renderer(&provider)
        .replace("NotificationCenter.default.removeObserver", "session.removeObserver")
        .replace("await capture.start()", "await openCamera(capture)")
        .replace(
            "private var closed",
            "fileprivate var openCamera: (FaceReader) async -> Bool = { _ in preconditionFailure() }\n  private var closed",
        );
    let faces = root().join("modules/packages/vision/tests/faces.jpg");
    let (_dir, mut program) = build_provider(&fixture, &provider);
    let result = program.arg(&faces).output().unwrap();
    assert!(result.status.success(), "{result:?}");
    let seeds = [
        ("try Task.checkCancellation()", "", 2),
        ("limit(down), limit(right)", "-limit(down), limit(right)", 1),
        ("(step, channel) = (1, 0)", "return nil", 1),
        ("peak - mean >= 12", "peak > mean", 1),
    ];
    std::thread::scope(|scope| {
        for (from, to, count) in seeds {
            assert_eq!(provider.matches(from).count(), count, "{from}");
            let changed = provider.replace(from, to);
            let (fixture, faces) = (&fixture, &faces);
            scope.spawn(move || {
                let (_dir, mut program) = build_provider(fixture, &changed);
                assert!(
                    !program.arg(faces).output().unwrap().status.success(),
                    "{from}"
                );
            });
        }
    });
}

#[cfg(target_os = "macos")]
#[test]
fn face_tracking_builds_for_apple() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for (name, content) in local::install::files("face-tracking").unwrap() {
        let path = app.join("modules/face-tracking").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    fs::write(
        app.join("app.contract"),
        r#"use { startFaceTracking, stopFaceTracking } from "local/face-tracking"
component App:
  mutation started as shape bool
  action start:
    send started = startFaceTracking()
  action stop:
    stopFaceTracking()
  view:
    column:
      button "Start" press=start
      button "Stop" press=stop
"#,
    )
    .unwrap();
    let manifest = serde_json::json!({
        "app":{"name":"Avatar","id":"dev.exact.avatar"},
        "packages":["local/face-tracking"],
        "grants":["media.camera"],
        "apple":{"permissions":{"NSCameraUsageDescription":"Animate your avatar with your facial expressions."}}
    });
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    let selected = packages_for(app, "ios");
    let key = "NSCameraUsageDescription";
    assert_eq!(
        selected.purposes[key],
        manifest["apple"]["permissions"][key]
    );
    compile("ios", &selected);
    let mac = packages_for(app, "macos");
    assert_eq!(mac.purposes[key], selected.purposes[key]);
    compile("macos", &mac);
    let grant = manifest["grants"][0].as_str().unwrap();
    let privacy = exact_apple_stamp::plist::render_privacy_manifest(&[grant], &[]);
    let compact = privacy.split_whitespace().collect::<String>();
    assert!(compact.contains("<key>NSPrivacyTracking</key><false/>"));
    assert!(compact.contains("<key>NSPrivacyCollectedDataTypes</key><array/>"));
}
