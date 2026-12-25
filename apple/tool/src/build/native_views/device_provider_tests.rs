use super::*;

const APP: &str = r#"use { AddressEntry, findContacts } from "local/contacts"
use listFiles from "local/storage"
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
  state message = ""
  action search:
    send names = listFiles(cache=false)
    send people = findContacts(query="Shop")
  action add:
    send reminder = addReminder(title="Read", timeZone="America/Los_Angeles", year=2028, month=2, day=29, hour=16, minute=30)
  action enable:
    send allowed = requestCamera()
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
      camera-preview(width="100%", height=160, unavailable=unavailable)
      text message
"#;

fn installed(check: impl Fn(&str, &Packages)) {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for name in [
        "contacts",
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
        "packages":["local/contacts", "local/reminders", "local/camera", "local/speech","local/speech-synthesis","local/storage"],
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
        assert_eq!(selected.providers.len(), 6);
        assert_eq!(selected.purposes.len(), 5);
        assert!(selected.calls && selected.views);
        check(host, &selected);
    }

    let (_app, pkg) = dictionary_app();
    check("ios", &pkg);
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
    installed(|host, pkg| {
        let (sdk_name, triple) = if host == "ios" {
            ("iphonesimulator", "arm64-apple-ios16.0-simulator")
        } else {
            ("macosx", "arm64-apple-macos14.0")
        };
        let sdk = crate::run("xcrun", &strings(&["--sdk", sdk_name, "--show-sdk-path"])).unwrap();
        let out = tempfile::tempdir().unwrap();
        let ctx = Build {
            out: out.path(),
            cache: out.path(),
            resources: out.path(),
            sdk: sdk.trim(),
            sdk_name,
            triple,
            has_exact_modules: false,
        };
        pkg.attach(&ctx, &mut Vec::new()).unwrap();
    });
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

#[test]
fn seeded_ios_call_modes_follow_the_selected_transport() {
    use exact_apple_stamp::classify::{classify, ClassifyRequest, Target};
    use exact_apple_stamp::plist::{render_info_plist, PlistOptions};
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let provider = app.join("modules/transport");
    fs::create_dir_all(provider.join("ios")).unwrap();
    fs::write(provider.join("ios/Transport.swift"), "").unwrap();
    let mut doc = serde_json::json!({
        "app":{"id":"org.example.calls","name":"Calls"},
        "packages":["local/transport"],
        "grants":["media.microphone"],
        "apple":{"permissions":{"NSMicrophoneUsageDescription":"Talk during calls."}}
    });
    let contract = r#"use start from "local/transport"
component App:
  mutation reply as shape bool
  action connect:
    send reply = start()
  view:
    column:
      button "Call" press=connect
"#;
    let entry = app.join("app.contract");
    let classify_app = || {
        classify(&ClassifyRequest {
            app_dir: app,
            overrides: Default::default(),
            sdk: exact_apple_stamp::SdkTarget::Simulator,
            host_target: Target::MacArm64,
            host_env: Default::default(),
            development_host: None,
        })
    };
    fs::write(&entry, contract).unwrap();
    for calls in [false, true] {
        let extra = if calls {
            doc["grants"] = serde_json::json!(["media.microphone", "device.calls"]);
            "  requires device.calls\n"
        } else {
            ""
        };
        fs::write(
            provider.join("module.contract"),
            format!("module:\n  requires media.microphone\n{extra}  present start() -> bool\n"),
        )
        .unwrap();
        fs::write(app.join("app.json"), doc.to_string()).unwrap();
        let plan = contract::compile_path(&entry).unwrap();
        crate::admit_ios_plan(&plan, app, false).unwrap();
        classify_app().unwrap();
        let pkg = ios(&plan, app).unwrap();
        let mut opts = PlistOptions::minimal("org.example.calls", "Calls");
        pkg.apply_plist(&mut opts);
        let xml = render_info_plist(&opts);
        assert_eq!(xml.contains("UIBackgroundModes"), calls);
        assert!(!xml.contains("BGTaskSchedulerPermittedIdentifiers"));
        assert!(!pkg.push_notifications());
        if calls {
            assert!(xml.contains("<key>UIBackgroundModes</key><array><string>audio</string><string>voip</string></array>"));
            opts.add_background_modes(["fetch".into(), "audio".into()]);
            assert_eq!(opts.background_modes, ["audio", "fetch", "voip"]);
        }
    }
    fs::create_dir(app.join("assets")).unwrap();
    fs::write(app.join("assets/call.mp4"), []).unwrap();
    fs::write(
        &entry,
        format!("{contract}      video \"assets/call.mp4\"\n"),
    )
    .unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    let error = ios(&plan, app).err().unwrap();
    assert!(
        error.contains("AVAudioSession") && error.contains("device.calls"),
        "{error}"
    );
    fs::write(&entry, "component App:\n  view:\n    text \"Idle\"\n").unwrap();
    let error = classify_app().unwrap_err();
    assert_eq!(error.code, "stamp.manifest-invalid");
    assert!(error.message.contains("device.calls"), "{error:?}");

    // A platform package that leaves the audio session alone stays beside the transport.
    let translation = local::translation::PACKAGE_ID;
    doc["packages"]
        .as_array_mut()
        .unwrap()
        .push(translation.into());
    fs::write(app.join("app.json"), doc.to_string()).unwrap();
    let status = contract.replace(
        "  view:",
        "  mutation pair as shape string\n  action check:\n    send pair = translationStatus(source=\"ja\", target=\"en\")\n  view:",
    );
    fs::write(&entry, format!("use translationStatus from \"{translation}\"\n{status}      button \"Check\" press=check\n")).unwrap();
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&entry, "ios").unwrap()
    else {
        panic!("expected an ordinary app")
    };
    classify_app().unwrap();
    ios(&plan, app).unwrap();

    let media = local::media::PACKAGE_ID;
    doc["packages"][1] = media.into();
    for grant in ["fs.read app:/tmp", "fs.write app:/tmp"] {
        doc["grants"].as_array_mut().unwrap().push(grant.into());
    }
    fs::write(app.join("app.json"), doc.to_string()).unwrap();
    let record = contract.replace(
        "  view:",
        "  action record:\n    startAudioRecording()\n  view:",
    );
    fs::write(&entry, format!("use startAudioRecording from \"{media}\"\n{record}      button \"Record\" press=record\n")).unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    for error in [
        ios(&plan, app).err().unwrap(),
        classify_app().unwrap_err().message,
    ] {
        assert!(
            error.contains(media) && error.contains("device.calls"),
            "{error}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn speech_reader_retires_voice_lookups_and_rejects_stale_ranges() {
    let source = local::install::files("speech-synthesis")
        .unwrap()
        .into_iter()
        .find(|(name, _)| name == "apple/Provider.swift")
        .unwrap()
        .1;
    // Compile the reader with a controllable voice service in place of AVFoundation.
    let reader = &source[source.find("@MainActor").unwrap()..];
    run_provider(
        include_str!("../../../tests/SpeechReaderTest.swift"),
        reader,
    );
}

#[cfg(target_os = "macos")]
#[test]
fn audio_mixes_before_replacement_and_retires_pending_starts() {
    run_installed("audio", include_str!("../../../tests/AudioTest.swift"));
}

#[cfg(target_os = "macos")]
#[test]
fn speech_stop_waits_for_the_last_words() {
    run_installed("speech", include_str!("../../../tests/SpeechTest.swift"));
}

#[cfg(target_os = "macos")]
#[test]
fn midi_notes_keep_the_time_of_their_virtual_source() {
    run_installed("midi", include_str!("../../../tests/MidiTest.swift"));
}

#[cfg(target_os = "macos")]
fn run_installed(module: &str, fixture: &str) {
    let source = local::install::files(module)
        .unwrap()
        .into_iter()
        .find(|(name, _)| name.ends_with("/Provider.swift"))
        .unwrap()
        .1;
    let provider = source
        .replace("import ExactAppModules", "")
        .replace("import ExactModules", "")
        .replace(".seconds(5)", "context.limit");
    run_provider(fixture, &provider);
}

fn run_provider(fixture: &str, provider: &str) {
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
    for mut command in [compile, std::process::Command::new(&program)] {
        let result = command.output().unwrap();
        assert!(result.status.success(), "{result:?}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn provider_reads_only_its_sessions_picks_until_the_operation_ends() {
    use std::process::Command;
    let (dir, pkg) = dictionary_app();
    let root = root();
    let provider = dir.path().join("modules/dictionary/ios/Dictionary.swift");
    let swift_source = fs::read_to_string(&provider).unwrap() + &pkg.providers[0].bindings;
    fs::write(
        &provider,
        swift_source.replace("import ExactAppModules\n", ""),
    )
    .unwrap();
    let sdk = root.join("modules/apple-runtime");
    let modules = dir.path().join("ExactModules.o");
    let program = dir.path().join("picked");
    let swift = || {
        let mut cmd = Command::new("xcrun");
        cmd.current_dir(dir.path())
            .args(["swiftc", "-swift-version", "6"]);
        cmd
    };
    assert!(swift()
        .args([
            "-parse-as-library",
            "-emit-module",
            "-emit-object",
            "-module-name",
            "ExactModules"
        ])
        .arg(sdk.join("ExactModules.swift"))
        .arg("-o")
        .arg(&modules)
        .status()
        .unwrap()
        .success());
    assert!(swift()
        .args(["-I", "."])
        .arg(modules)
        .arg(provider)
        .arg(sdk.join("ExactAppModules.swift"))
        .arg(sdk.join("ExactSDK.swift"))
        .arg(sdk.join("ExactTemporaryFiles.swift"))
        .arg(sdk.join("ExactPickedFiles.swift"))
        .arg(root.join("apple/image-pipeline/ExactAppFiles.swift"))
        .arg(root.join("apple/scene/PickedFiles.swift"))
        .arg(root.join("apple/tool/tests/PickedFileTest.swift"))
        .arg("-o")
        .arg(&program)
        .status()
        .unwrap()
        .success());
    assert!(Command::new(program).status().unwrap().success());
}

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
    use std::process::Command;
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
    let provider = &selected.providers[0];
    fs::write(app.join("Bindings.swift"), &provider.bindings).unwrap();
    let swift = || {
        let mut cmd = Command::new("xcrun");
        cmd.current_dir(app).args([
            "swiftc",
            "-swift-version",
            "6",
            "-parse-as-library",
            "-I",
            ".",
        ]);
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
        }
        assert!(build.status().unwrap().success());
    }
    let program = app.join("viewer");
    assert!(swift()
        .args(["Bindings.swift", "ExactModules.o", "ExactAppModules.o"])
        .args(&provider.sources)
        .arg(root().join("apple/tool/tests/LiveVideo.swift"))
        .arg("-o")
        .arg(&program)
        .status()
        .unwrap()
        .success());
    assert!(Command::new(program).status().unwrap().success());
}
