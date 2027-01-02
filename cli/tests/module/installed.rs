//! Installed packages: their pins, grants, hosts and starters.

use super::*;

#[test]
fn installed_build_checks_the_pin_before_planning_or_exporting() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.contract"),
        "component App:\n  view:\n    text \"Hello\"\n",
    )
    .unwrap();
    let core = app.join("a".repeat(64));
    fs::create_dir(&core).unwrap();
    let entry =
        exact_toolchain::component_entry(exact_toolchain::Component::Core, exact_toolchain::TARGET);
    let manifest = serde_json::json!({
        "version": 2, "commit": "b".repeat(40), "target": exact_toolchain::TARGET,
        "component": "core", "parts": {},
        "files": { (entry): {"sha256":"d".repeat(64), "bytes":1, "executable":true} }
    });
    fs::write(core.join("manifest.json"), manifest.to_string()).unwrap();
    for (platform, extra) in [
        ("android", vec![]),
        ("macos", vec![]),
        ("macos", vec!["--export-host-pack"]),
    ] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_exact"))
            .current_dir(app)
            .env("EXACT_TOOLCHAIN_ROOT", &core)
            .args(["build", platform, "--release", "--plan", "--json"])
            .args(extra)
            .output()
            .unwrap();
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["result"]["state"], "blocked", "{result}");
        assert!(!result["result"]["blockers"].as_array().unwrap().is_empty());
        assert!(!app.join(".exact/build").exists());
    }
}

#[test]
fn installing_a_device_provider_keeps_grants_with_the_app_author() {
    use exact_module_schema::{local, Target};
    for (name, operation, grants) in [
        ("contacts", "findContacts", &["contacts.read"][..]),
        ("reminders", "addReminder", &["reminders.write"]),
        ("camera", "requestCamera", &["media.camera"]),
        (
            "speech",
            "startListening",
            &["media.microphone", "speech.recognize"],
        ),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path();
        let manifest = app.join("app.json");
        fs::write(
            &manifest,
            r#"{"app":{"id":"dev.exact.read","name":"Read"}}"#,
        )
        .unwrap();
        let install = || exact_cli::run(&["module".into(), "install".into(), name.into()], app);
        let out = install();
        assert_eq!(out.verdict, Verdict::Pass, "{name}: {:?}", out.findings);
        let package = format!("local/{name}");
        let mut doc: serde_json::Value =
            serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
        assert!(doc.get("grants").is_none());
        assert_eq!(doc["packages"][0], package);
        assert_ne!(install().verdict, Verdict::Pass);
        doc["grants"] = serde_json::json!(grants);
        fs::write(&manifest, doc.to_string()).unwrap();
        for target in [Target::Ios, Target::Macos] {
            let schema = local::load(app, &package, target).unwrap();
            assert!(schema
                .operations
                .iter()
                .any(|o| o.name == operation && o.requires_user_activation));
            let refused = local::apple_access(app, &package, target, &schema.slices[0].grants);
            assert!(refused.err().unwrap().missing_purpose.is_some());
        }
        if name == "camera" {
            local::load(app, &package, Target::Web).unwrap();
        }
    }
}

#[test]
fn named_sources_can_use_installed_files_only_after_the_app_grants_access() {
    use exact_module_schema::{local, Target};
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.files","name":"Cache"}}"#,
    )
    .unwrap();
    let out = exact_cli::run(&["module".into(), "install".into(), "storage".into()], app);
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    fs::write(app.join("app.contract"), "component App:\n  resource queued = countFiles() as shape number\n  view:\n    text `Pending ${queued}`\n").unwrap();
    fs::write(
        app.join("app.ts"),
        r#"import { listFiles } from "local/storage";
export async function countFiles(): Promise<number> {
  const names = await listFiles({cache: false});
  return names.length;
}
"#,
    )
    .unwrap();
    for host in ["ios", "macos", "android"] {
        let target = match host {
            "ios" => Target::Ios,
            "macos" => Target::Macos,
            _ => Target::Android,
        };
        local::load(app, "local/storage", target).unwrap();
        let check = || exact_cli::run(&["check".into(), host.into()], app);
        let grant = |approved| {
            let grants = if approved {
                vec!["storage.files"]
            } else {
                Vec::new()
            };
            let doc = serde_json::json!({"app":{"id":"dev.exact.files","name":"Cache"},
                "packages":["local/storage"],"grants":grants});
            fs::write(app.join("app.json"), doc.to_string()).unwrap();
        };
        grant(true);
        let out = check();
        assert_eq!(out.verdict, Verdict::Pass, "{host}: {:?}", out.findings);
        grant(false);
        assert_ne!(check().verdict, Verdict::Pass, "{host}");
    }
}

#[test]
fn installed_files_checks_the_guide_source_on_six_hosts() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.files","name":"Files"},"grants":["storage.files","fs.read app:/tmp"]}"#,
    )
    .unwrap();
    let install = ["module", "install", "files"].map(String::from);
    let out = exact_cli::run(&install, app);
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    let guide = include_str!("../../../modules/AUTHORING.md");
    let (_, section) = guide.split_once("`exact module install files`").unwrap();
    let (_, source) = section.split_once("```ts\n").unwrap();
    fs::write(app.join("app.ts"), source.split_once("```").unwrap().0).unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  resource header = saveClip(\"app:/data/sample\") as shape number\n  view:\n    text header\n",
    )
    .unwrap();
    for host in ["macos", "ios", "android", "web", "linux", "windows"] {
        let out = exact_cli::run(&["check".into(), host.into()], app);
        let why = format!("{:?}", out.findings);
        if host == "macos" {
            assert_eq!(out.verdict, Verdict::Pass, "{why}");
        } else {
            assert_ne!(out.verdict, Verdict::Pass, "{host}");
            assert!(
                why.contains("local/files") && why.contains("macos"),
                "{host}: {why}"
            );
        }
    }
}

#[test]
fn seeded_kv_storage_installs_checks_and_requires_storage_files_grant() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let manifest = app.join("app.json");
    fs::write(&manifest, r#"{"app":{"id":"dev.exact.kv","name":"Kv"}}"#).unwrap();
    let out = exact_cli::run(
        &["module".into(), "install".into(), "kv-storage".into()],
        app,
    );
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../modules/schema/src/local/install/kv-storage");
    for file in ["app.contract", "app.ts"] {
        fs::copy(example.join(file), app.join(file)).unwrap();
    }
    let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    assert_eq!(doc["packages"][0], "local/kv-storage");
    let check = |host: &str| exact_cli::run(&["check".into(), host.into()], app);
    let hosts = ["ios", "macos", "android", "web"];
    for host in hosts {
        let out = check(host);
        assert_ne!(out.verdict, Verdict::Pass, "{host}");
        assert!(
            out.findings
                .iter()
                .any(|d| d.message.contains("storage.files")),
            "{host}: {:?}",
            out.findings
        );
    }
    doc["grants"] = serde_json::json!(["storage.files"]);
    fs::write(&manifest, doc.to_string()).unwrap();
    for host in hosts {
        let out = check(host);
        assert_eq!(out.verdict, Verdict::Pass, "{host}: {:?}", out.findings);
    }
}

#[test]
fn seeded_window_capture_requires_its_own_grant_on_macos_and_windows() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let manifest = app.join("app.json");
    let mut doc = serde_json::json!({"app":{"id":"example.capture","name":"Capture"}});
    fs::write(&manifest, doc.to_string()).unwrap();
    let install = ["module", "install", "window-capture"].map(String::from);
    let out = exact_cli::run(&install, app);
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    let page =
        include_str!("../../../modules/schema/src/local/install/window-capture/example.contract");
    assert!(include_str!("../../../modules/AUTHORING.md").contains(page));
    fs::write(app.join("app.contract"), page).unwrap();
    doc["packages"] = serde_json::json!(["local/window-capture"]);
    let check = |host: &str| exact_cli::run(&["check".into(), host.into()], app);
    doc["grants"] = serde_json::json!(["device.screen-capture"]);
    fs::write(&manifest, doc.to_string()).unwrap();
    for host in ["macos", "windows"] {
        let out = check(host);
        assert_ne!(out.verdict, Verdict::Pass, "{host}");
        assert!(
            format!("{:?}", out.findings).contains("device.window-capture"),
            "{host}: {:?}",
            out.findings
        );
    }
    doc["grants"] = serde_json::json!(["device.window-capture"]);
    fs::write(&manifest, doc.to_string()).unwrap();
    for host in ["macos", "windows"] {
        let out = check(host);
        assert_eq!(out.verdict, Verdict::Pass, "{host}: {:?}", out.findings);
    }
    for host in ["linux", "ios", "web", "android"] {
        let out = check(host);
        let why = format!("{:?}", out.findings);
        assert!(why.contains("window-capture"), "{host}: {why}");
        if host != "web" {
            assert!(why.contains("macOS or Windows"), "{host}: {why}");
        }
        assert_ne!(out.verdict, Verdict::Pass, "{host}");
    }
}

#[test]
fn seeded_a_desktop_app_moves_its_window_without_a_press() {
    use exact_module_schema::{local, Target};
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.reader","name":"Reader"}}"#,
    )
    .unwrap();
    let run = |line: &str| {
        let arguments: Vec<String> = line.split(' ').map(String::from).collect();
        let out = exact_cli::run(&arguments, app);
        (out.verdict == Verdict::Pass, format!("{:?}", out.findings))
    };
    let (passed, said) = run("module install desktop-window");
    assert!(passed, "{said}");
    let page =
        include_str!("../../../modules/schema/src/local/install/desktop-window/reader.contract");
    let guide = include_str!("../../../modules/AUTHORING.md");
    assert!(guide.contains(page), "the guide has another page");
    fs::write(app.join("app.contract"), page).unwrap();
    let (passed, said) = run("check macos");
    assert!(passed, "{said}");
    // The page moves the window when a reply arrives and at launch.
    let schema = local::load(app, "local/desktop-window", Target::Macos).unwrap();
    assert!(schema
        .operations
        .iter()
        .all(|op| !op.requires_user_activation));
    let (passed, said) = run("check windows");
    assert!(passed, "{said}");
    let (passed, said) = run("check linux");
    let reason = "Wayland does not let an app place its window.";
    assert!(!passed && said.contains(reason), "{said}");
}

#[test]
fn scan_labels_from_bytes_without_camera_access() {
    use exact_module_schema::{local, Target};
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.labels","name":"Labels"}}"#,
    )
    .unwrap();
    let out = exact_cli::run(&["module".into(), "install".into(), "scanner".into()], app);
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    for target in [Target::Ios, Target::Macos] {
        let schema = local::load(app, "local/scanner", target).unwrap();
        assert!(schema.slices[0].grants.is_empty());
        for name in ["recognizeText", "recognizeLines", "readBarcodes"] {
            assert!(schema
                .operations
                .iter()
                .any(|o| o.name == name && !o.requires_user_activation));
        }
    }
    assert!(local::load(app, "local/scanner", Target::Android).is_err());
}

#[test]
fn install_metro_map_with_a_live_route_only_on_web() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.metro","name":"Metro"}}"#,
    )
    .unwrap();
    let out = exact_cli::run(&["module".into(), "install".into(), "maps".into()], app);
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    let sdk = app.join("modules/maps/node_modules/maplibre-gl");
    fs::create_dir_all(sdk.join("dist")).unwrap();
    fs::write(sdk.join("index.js"), "export default {}").unwrap();
    fs::write(sdk.join("dist/maplibre-gl.css"), "").unwrap();
    let source = include_str!("../../../modules/schema/src/local/install/maps/metro.contract");
    let entry = app.join("app.contract");
    fs::write(&entry, source).unwrap();
    let check = |host: &str| exact_cli::run(&["check".into(), host.into()], app);
    let out = check("web");
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    for host in ["ios", "macos", "android", "linux", "windows"] {
        let out = check(host);
        let remedy = format!("modules/maps/{host}/");
        assert!(
            out.findings
                .iter()
                .any(|d| d.message.contains("contract-module-target-unsupported")
                    && d.message.contains(&remedy)),
            "{host}: {:?}",
            out.findings
        );
    }
    fs::write(&entry, source.replace("styleUrl=\"/style.json\"", "")).unwrap();
    let out = check("web");
    assert!(
        out.findings.iter().any(|d| d.message.contains("styleUrl")),
        "{:?}",
        out.findings
    );
}

#[test]
fn install_fit_actions_on_apple_and_offer_plain_buttons_elsewhere() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.actions","name":"Actions"}}"#,
    )
    .unwrap();
    let install = ["module", "install", "fit-actions"].map(String::from);
    let out = exact_cli::run(&install, app);
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    fs::write(
        app.join("app.contract"),
        include_str!("../../../modules/schema/src/local/install/fit-actions/row.contract"),
    )
    .unwrap();
    for host in ["ios", "macos", "web", "android", "linux", "windows"] {
        let out = exact_cli::run(&["check".into(), host.into()], app);
        if matches!(host, "ios" | "macos") {
            assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
        } else {
            assert_ne!(out.exit_code, 0);
            assert!(
                out.findings
                    .iter()
                    .any(|d| d.message.contains("local/fit-actions")
                        && d.message.contains("ordinary buttons")),
                "{host}: {:?}",
                out.findings
            );
        }
    }
}

#[test]
fn install_readings_and_name_the_plain_text_on_unsupported_hosts() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.reading","name":"Reading"}}"#,
    )
    .unwrap();
    let install = ["module", "install", "reading-text"].map(String::from);
    let out = exact_cli::run(&install, app);
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    fs::write(
        app.join("app.contract"),
        include_str!("../../../modules/schema/src/local/install/reading-text/sentence.contract"),
    )
    .unwrap();
    for host in ["web", "ios", "macos", "android", "linux", "windows"] {
        let out = exact_cli::run(&["check".into(), host.into()], app);
        if matches!(host, "web" | "ios" | "macos") {
            assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
            continue;
        }
        assert!(
            out.findings.iter().any(|d| {
                d.message.contains("contract-module-target-unsupported")
                    && d.message.contains("local/reading-text")
                    && d.message.contains("show the sentence in a `text`")
            }),
            "{host}: {:?}",
            out.findings
        );
    }

    // Only hosts without an installable provider need a plain sentence.
    let advised = |host: &str| {
        let out = exact_cli::run(&["check".into(), host.into()], app);
        let missing = format!("needs a {host} implementation");
        let mut said = out.findings.iter().map(|d| &d.message);
        let said = said.find(|m| m.contains(&missing));
        said.unwrap_or_else(|| panic!("{host}: {:?}", out.findings))
            .contains("module install")
    };
    assert!(advised("android"));
    let modules = app.join("modules");
    for folder in ["apple", "ios", "macos", "web"] {
        fs::rename(modules.join("reading-text").join(folder), app.join(folder)).unwrap();
    }
    for host in ["web", "ios", "macos"] {
        assert!(!advised(host), "{host}");
    }
    fs::rename(modules.join("reading-text"), modules.join("story")).unwrap();
    for file in ["app.json", "app.contract"] {
        let source = fs::read_to_string(app.join(file)).unwrap();
        fs::write(
            app.join(file),
            source.replace("local/reading-text", "local/story"),
        )
        .unwrap();
    }
    assert!(!advised("android"));
}

#[test]
fn apple_only_packages_run_their_readers_and_refuse_other_hosts() {
    let packages = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../modules/packages");
    for (name, calls, instead) in [
        ("translation", 3, "show the original text"),
        ("dictionary", 2, "link to a dictionary page"),
    ] {
        let package = format!("@exact/{name}");
        let app = tempfile::tempdir().unwrap();
        for file in ["app.contract", "app.json", "app.test.contract"] {
            let reader = packages.join(name).join("tests/reader");
            fs::copy(reader.join(file), app.path().join(file)).unwrap();
        }
        for host in ["ios", "macos", "web", "android", "linux", "windows"] {
            let result = exact_cli::run(&["check".into(), host.into()], app.path());
            if matches!(host, "ios" | "macos") {
                assert_eq!(result.exit_code, 0, "{host}: {:?}", result.findings);
                let inspect = exact_cli::run(
                    &["module".into(), "inspect".into(), host.into()],
                    app.path(),
                );
                let receipt: exact_module_schema::local::Release =
                    serde_json::from_value(inspect.result["surface"].clone()).unwrap();
                let entries = &receipt.surface.entries;
                assert_eq!(entries.len(), calls);
                assert!(entries.iter().all(|e| e.package_id == package));
                assert!(!receipt.delivery_capabilities().is_empty());
            } else {
                assert_ne!(result.exit_code, 0);
                assert!(
                    result
                        .findings
                        .iter()
                        .any(|f| f.message.contains(&package) && f.message.contains(instead)),
                    "{host}: {:?}",
                    result.findings
                );
            }
        }
        let result = exact_cli::run(&["test".into()], app.path());
        assert_eq!(
            result.exit_code, 0,
            "{:?} {}",
            result.findings, result.result
        );
    }
}

#[test]
fn translation_needs_a_standalone_apple_provider() {
    let reader = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../modules/packages/translation/tests/reader");
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let manifest = app.join("app.json");
    let entry = app.join("app.contract");
    let source = fs::read_to_string(reader.join("app.contract")).unwrap();
    let mut config: serde_json::Value =
        serde_json::from_slice(&fs::read(reader.join("app.json")).unwrap()).unwrap();
    let refused = |host: &str| {
        let result = exact_cli::run(&["check".into(), host.into()], app);
        assert_ne!(result.exit_code, 0, "{host} accepted a missing provider");
        assert!(
            result.findings.iter().any(|f| {
                f.message.contains("@exact/translation") && f.message.contains("standalone")
            }),
            "{host}: {:?}",
            result.findings
        );
    };
    fs::write(&manifest, config.to_string()).unwrap();
    let collection = "type Note = { id: string }
collection notes: Note key id origin:
  order (id)
component App:";
    let list = "      list virtualized=true height=384 estimated-item-height=48:
        for note in notes:
          row height=48:
            text note.id
";
    fs::write(&entry, source.replace("component App:", collection) + list).unwrap();
    refused("macos");
    refused("ios");

    config["worlds"] = serde_json::json!({"world":"exact-game-plant-life"});
    fs::write(manifest, config.to_string()).unwrap();
    fs::write(
        entry,
        format!("{source}      canvas surface=world() width=40 height=32\n"),
    )
    .unwrap();
    let beside_world = exact_cli::run(&["check".into(), "ios".into()], app);
    assert_eq!(beside_world.exit_code, 0, "{:?}", beside_world.findings);
}

#[test]
fn seeded_the_capture_module_checks_for_windows_and_names_its_grant() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let run = |arguments: &str| {
        let arguments: Vec<_> = arguments.split(' ').map(String::from).collect();
        let out = exact_cli::run(&arguments, app);
        (out.verdict == Verdict::Pass, format!("{:?}", out.findings))
    };
    let manifest = r#"{
        "app": {"id": "example.capture", "name": "Capture"},
        "grants": ["device.global-shortcuts"],
        "host": {"windows": {"window": {"kind": "overlay", "keepRunning": true}}}
    }"#;
    fs::write(app.join("app.json"), manifest).unwrap();
    for module in ["global-shortcuts", "screen-capture"] {
        let (passed, said) = run(&format!("module install {module}"));
        assert!(passed, "{said}");
    }
    let page = include_str!("../../../host/windows/app/tests/fixtures/capture.contract");
    let guide = include_str!("../../../docs/site/pages/platforms/windows.md");
    assert!(guide.contains(page), "the guide has another page");
    assert!(
        page.contains(
            "mutation released as shape bool then dismiss on failed(e):\n    hideWindow()"
        ),
        "Done and Escape must also hide the overlay if release fails"
    );
    fs::write(app.join("app.contract"), page).unwrap();
    let (passed, said) = run("check windows");
    assert!(!passed && said.contains("device.screen-capture"), "{said}");
    let manifest = fs::read_to_string(app.join("app.json")).unwrap();
    let shortcuts = r#""device.global-shortcuts""#;
    let both = format!(r#"{shortcuts}, "device.screen-capture""#);
    fs::write(app.join("app.json"), manifest.replace(shortcuts, &both)).unwrap();
    let (passed, said) = run("check windows");
    assert!(passed, "{said}");

    // The guide says how its region goes over the stills.
    let layer = include_str!("../../../host/windows/app/tests/fixtures/region.contract");
    assert!(guide.contains(layer), "the guide has another region");
    let region = layer.split_once("component Region").unwrap().1;
    let still = " press=pick(d.left, d.top, size):";
    let after = "            text `Pointer ";
    assert_eq!(
        (page.matches(still).count(), page.matches(after).count()),
        (1, 1)
    );
    let page = page
        .replace(
            "              button position",
            "              box position",
        )
        .replace(still, ":")
        .replace(after, &format!("            Region(size=size)\n{after}"));
    let page = format!("{page}\ncomponent Region{region}");
    fs::write(app.join("app.contract"), page).unwrap();
    let (passed, said) = run("check windows");
    assert!(passed, "{said}");
}

#[test]
fn seeded_the_shortcut_module_checks_for_windows_and_names_its_grant() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let write = |grants: &str| {
        let manifest = format!(
            r#"{{"app":{{"id":"example.show","name":"Show"}},"packages":["local/global-shortcuts"],"grants":[{grants}]}}"#
        );
        fs::write(app.join("app.json"), manifest).unwrap();
    };
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.show","name":"Show"}}"#,
    )
    .unwrap();
    let install = ["module", "install", "global-shortcuts"].map(String::from);
    let out = exact_cli::run(&install, app);
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    let page = include_str!("../../../host/windows/app/tests/fixtures/shortcuts.contract");
    fs::write(app.join("app.contract"), page).unwrap();
    let check = |host: &str| {
        let out = exact_cli::run(&["check".into(), host.into()], app);
        (out.verdict == Verdict::Pass, format!("{:?}", out.findings))
    };
    let (passed, said) = check("windows");
    assert!(
        !passed && said.contains("device.global-shortcuts"),
        "{said}"
    );
    write(r#""device.global-shortcuts""#);
    let (passed, said) = check("windows");
    assert!(passed, "{said}");
    let (passed, said) = check("macos");
    assert!(
        !passed && said.contains("macos") && !said.contains("stream arguments"),
        "{said}"
    );
}

/// The article of the guide goes on after a finished sentence. It stays where it is after another
/// end, and after the end of a sentence that a press on Listen replaced.
#[test]
fn the_article_of_the_guide_advances_only_on_completion() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.article","name":"Article"}}"#,
    )
    .unwrap();
    let run = |arguments: &[&str]| {
        let arguments: Vec<_> = arguments.iter().map(|word| word.to_string()).collect();
        let out = exact_cli::run(&arguments, app);
        (
            out.verdict == Verdict::Pass,
            format!("{:?} {}", out.findings, out.result),
        )
    };
    let (passed, said) = run(&["module", "install", "speech-synthesis"]);
    assert!(passed, "{said}");
    let guide = include_str!("../../../modules/AUTHORING.md");
    let (_, reader) = guide.split_once("Save the `voiceURI`").unwrap();
    let (_, reader) = reader.split_once("```contract\n").unwrap();
    fs::write(
        app.join("app.contract"),
        reader.split_once("```").unwrap().0,
    )
    .unwrap();
    for host in ["ios", "macos", "android", "web"] {
        let (passed, said) = run(&["check", host]);
        assert!(passed, "{host}: {said}");
    }
    let (_, section) = guide
        .split_once("### Read an article sentence by sentence")
        .unwrap();
    let (_, page) = section.split_once("```contract\n").unwrap();
    let (page, _) = page.split_once("```").unwrap();
    let read = |page: &str| {
        fs::write(app.join("app.contract"), page).unwrap();
        run(&["test"])
    };
    let case = |name: &str, error: &str, then: &str| {
        format!(
            r#"test "{name}":
  answer call "speak" with {{"id": "a"}}
  answer call "speechSynthesisEnd" with {{"utterance": "a", "error": {error}}}
  defer call "speechSynthesisEnd"
  tap "Listen slowly"
  clock settle
  expect sent speak times == 1
  expect state line == 0
  release call "speechSynthesisEnd" times 1
  clock settle
{then}  expect no failures
"#
        )
    };
    let advances = "  expect sent speak times == 2
  expect state line == 1
  expect state pace == 0.6
  release call \"speechSynthesisEnd\" times 1
  clock settle
  expect sent speak times == 2
  expect state line == 0
";
    let stays = "  expect sent speak times == 1\n  expect state line == 0\n";
    // The end of "a" is successful but late: it arrives after the second press started "b".
    let restarted = |name: &str, press: &str, then: &str| {
        format!(
            r#"test "{name}":
  answer call "speak" with {{"id": "a"}}
  answer call "speechSynthesisEnd" with {{"utterance": "a", "error": null}}
  defer call "speechSynthesisEnd"
  tap "Listen"
  clock settle
  answer call "speak" with {{"id": "b"}}
  answer call "speechSynthesisEnd" with {{"utterance": "b", "error": null}}
{press}  tap "Listen slowly"
  clock settle
  release call "speechSynthesisEnd" times 1
  clock settle
  expect sent speak times == 2
  expect state line == 0
{then}"#
        )
    };
    let restarts = "  release call \"speechSynthesisEnd\" times 1
  clock settle
  expect sent speak times == 3
  expect state line == 1
  expect state pace == 0.6
  expect no failures
";
    let tests = case("finished", "null", advances)
        + &case("stopped", r#""interrupted""#, stays)
        + &restarted("late, after the new ID", "", restarts)
        + &restarted(
            "late, before the new ID",
            "  defer call \"speak\"\n",
            &format!("  release call \"speak\"\n  clock settle\n{restarts}"),
        )
        + &restarted(
            "late, and the new voice fails",
            "  fail call \"speak\" as unavailable times 1\n",
            "",
        );
    fs::write(app.join("app.test.contract"), tests).unwrap();
    for host in ["ios", "macos", "android", "web"] {
        fs::write(app.join("app.contract"), page).unwrap();
        let (passed, said) = run(&["check", host]);
        assert!(passed, "{host}: {said}");
    }
    let (passed, said) = read(page);
    assert!(passed, "{said}");
    for (from, to) in [
        (" && end.error == none:", ":"),
        ("reading is Ok && ", ""),
        ("reading is Ok && ", "!pending(reading) && "),
        (" && reading?.id == some(end.utterance)", ""),
        ("read(line + 1, pace)", "read(line, pace)"),
    ] {
        assert_eq!(page.matches(from).count(), 1, "{from}");
        assert!(!read(&page.replace(from, to)).0, "{to} went unnoticed");
    }
}

#[test]
fn installed_gamepad_lists_shortcuts_only_on_hosts_with_a_reader() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.cards","name":"Cards"},"web_shortcuts":{}}"#,
    )
    .unwrap();
    let out = exact_cli::run(&["module", "install", "gamepad"].map(String::from), app);
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    let card = include_str!("../../../modules/schema/src/local/install/gamepad/card.contract");
    // Test the module refusal independently of the shortcut attribute.
    let keyboard = card.replace("3 GamepadA", "3").replace("4 GamepadB", "4");
    for host in ["ios", "macos", "web", "android", "linux", "windows"] {
        let supported = matches!(host, "ios" | "macos" | "web");
        fs::write(
            app.join("app.contract"),
            if supported { card } else { &keyboard },
        )
        .unwrap();
        let out = exact_cli::run(&["check".into(), host.into()], app);
        if supported {
            assert_eq!(out.verdict, Verdict::Pass, "{host}: {:?}", out.findings);
        } else {
            assert!(
                out.findings
                    .iter()
                    .any(|d| d.message.contains("local/gamepad")
                        && d.message.contains("gamepadShortcuts")
                        && d.message.contains("without hints")),
                "{host}: {:?}",
                out.findings
            );
        }
    }
}

#[test]
fn installed_audio_and_midi_check_on_each_playback_host() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let manifest = app.join("app.json");
    fs::write(
        &manifest,
        r#"{"app":{"id":"example.practice","name":"Practice"}}"#,
    )
    .unwrap();
    fs::write(app.join("samples.json"), r#"["AAA="]"#).unwrap();
    let install = |module: &str, source: &str| {
        let out = exact_cli::run(&["module".into(), "install".into(), module.into()], app);
        assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
        fs::write(app.join("app.contract"), source).unwrap();
    };
    let check = |module: &str| {
        for host in ["ios", "android", "web", "macos", "windows", "linux"] {
            let out = exact_cli::run(&["check".into(), host.into()], app);
            if matches!(host, "ios" | "android" | "web" | "macos") {
                assert_eq!(out.verdict, Verdict::Pass, "{host}: {:?}", out.findings);
            } else {
                assert!(
                    out.findings
                        .iter()
                        .any(|d| d.message.contains("contract-module-target-unsupported")
                            && d.message.contains(&format!("modules/{module}/{host}/"))),
                    "{host}: {:?}",
                    out.findings
                );
            }
        }
    };
    install(
        "audio",
        include_str!("../../../modules/schema/src/local/install/audio/practice.contract"),
    );
    check("audio");
    fs::create_dir(app.join("assets")).unwrap();
    fs::write(
        app.join("assets/tick.wav"),
        include_bytes!("../../../semantics/corpus/actions/assets/tick.wav"),
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        include_str!("../../../modules/schema/src/local/install/audio/drill.contract"),
    )
    .unwrap();
    for host in ["ios", "android", "web", "macos"] {
        let out = exact_cli::run(&["check".into(), host.into()], app);
        assert_eq!(out.verdict, Verdict::Pass, "{host}: {:?}", out.findings);
    }
    fs::write(
        app.join("app.test.contract"),
        r#"test "the declared note falls one second into the next bar":
  answer call "loopSounds" with 1
  tap "Start"
  clock +250
  answer call "transportTime" with {"take": 1, "timeMs": 220, "startClockMs": 9300, "clockMs": 9500}
  defer call "transportTime"
  tap "Add note"
  clock +9
  release call "transportTime"
  expect sound missing "assets/tick.wav"
  answer call "transportTime" with {"take": 1, "timeMs": 235, "startClockMs": 9300, "clockMs": 9513}
  defer call "transportTime"
  tap "Add note"
  clock +8
  release call "transportTime"
  expect sound has "assets/tick.wav" at 3050
  expect no failures
"#,
    )
    .unwrap();
    let out = exact_cli::run(&["test".into()], app);
    assert_eq!(
        out.verdict,
        Verdict::Pass,
        "{:?} {}",
        out.findings,
        out.result
    );

    install(
        "midi",
        include_str!("../../../modules/schema/src/local/install/midi/play-along.contract"),
    );
    for host in ["ios", "android", "web", "macos"] {
        let out = exact_cli::run(&["check".into(), host.into()], app);
        assert_ne!(out.verdict, Verdict::Pass, "{host}: no grant");
        assert!(
            out.findings
                .iter()
                .any(|d| d.message.contains("device.midi")),
            "{host}: {:?}",
            out.findings
        );
    }
    let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    doc["grants"] = serde_json::json!(["device.midi"]);
    fs::write(&manifest, doc.to_string()).unwrap();
    check("midi");

    // The example keeps a note that comes before the first reading of the clock.
    fs::write(
        app.join("app.test.contract"),
        r#"test "an early note gets its place in the take":
  answer call "openMidi" with "granted"
  answer call "scheduleSounds" with 1
  answer call "transportTime" with {"take": 1, "timeMs": 0, "startClockMs": null, "clockMs": 9300}
  answer call "readMidi" with {"inputs": [{"id": "p", "name": "Piano", "connected": true}], "notes": [{"input": "p", "channel": 1, "note": 60, "velocity": 64, "down": true, "clockMs": 9812.25}], "controls": [{"input": "p", "channel": 1, "controller": 64, "value": 127, "clockMs": 9812.25, "notesBefore": 0}], "missed": 0}
  tap "Play"
  tap "Open MIDI"
  clock +50
  answer call "readMidi" with {"inputs": [{"id": "p", "name": "Piano", "connected": false}], "notes": [], "controls": [], "missed": 0}
  expect tree missing "note-0"
  answer call "transportTime" with {"take": 1, "timeMs": 60, "startClockMs": 9300, "clockMs": 9360}
  clock +50
  expect text "note-0" == "Note 60 at 512 ms"
  expect text "pedal-0" == "Sustain down at 512 ms"
  expect tree missing "note-1"
  answer call "connectInput" with false
  tap "Connect Piano"
  clock settle
  expect state status == "Could not connect"
  expect no failures
"#,
    )
    .unwrap();
    let out = exact_cli::run(&["test".into()], app);
    assert_eq!(
        out.verdict,
        Verdict::Pass,
        "{:?} {}",
        out.findings,
        out.result
    );
}

#[test]
fn an_installed_microphone_checks_on_apple_android_and_web() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let write = |name: &str, text: &str| fs::write(app.join(name), text).unwrap();
    let run = |arguments: &str| {
        let arguments: Vec<_> = arguments.split(' ').map(String::from).collect();
        let out = exact_cli::run(&arguments, app);
        let said = format!("{:?} {}", out.findings, out.result);
        (out.verdict == Verdict::Pass, said)
    };
    write(
        "app.json",
        r#"{"app":{"id":"example.clap","name":"Clap"},"android":{"permissions":["android.permission.RECORD_AUDIO"]}}"#,
    );
    write("samples.json", r#"["AAA="]"#);
    for module in ["audio", "microphone"] {
        let (passed, said) = run(&format!("module install {module}"));
        assert!(passed, "{said}");
    }
    write(
        "app.contract",
        include_str!("../../../modules/schema/src/local/install/microphone/clap-along.contract"),
    );
    write(
        "app.ts",
        include_str!("../../../modules/schema/src/local/install/microphone/clap-along.ts"),
    );
    for host in ["ios", "macos", "android", "web"] {
        let (passed, said) = run(&format!("check {host}"));
        assert!(!passed && said.contains("media.microphone"), "{said}");
    }
    let manifest = fs::read_to_string(app.join("app.json")).unwrap();
    let mut manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    manifest["grants"] = serde_json::json!(["media.microphone"]);
    write("app.json", &manifest.to_string());
    for host in ["ios", "macos"] {
        let (passed, said) = run(&format!("check {host}"));
        assert!(
            !passed && said.contains("NSMicrophoneUsageDescription"),
            "{host}: {said}"
        );
    }
    manifest["apple"] =
        serde_json::json!({"permissions":{"NSMicrophoneUsageDescription":"Score claps."}});
    write("app.json", &manifest.to_string());
    for host in ["ios", "macos", "android", "web"] {
        let (passed, said) = run(&format!("check {host}"));
        assert!(passed, "{host}: {said}");
    }
    for (host, works) in [
        ("windows", "This host has no microphone input."),
        ("linux", "This host has no microphone input."),
    ] {
        let (passed, said) = run(&format!("check {host}"));
        assert!(
            !passed && said.contains("Remove `local/microphone`"),
            "{host}: {said}"
        );
        assert!(
            said.contains("has one for iOS, macOS, Android and the web"),
            "{host}: {said}"
        );
        assert!(said.contains(works), "{host}: {said}");
    }

    // At 8000 samples in a second, the only loud one of these three comes 0.125 ms after the first.
    write(
        "app.test.contract",
        r#"test "a clap gets its place in the take":
  answer call "openMicrophone" with "granted"
  answer call "scheduleSounds" with 1
  answer call "transportTime" with {"take": 1, "timeMs": 0, "startClockMs": null, "clockMs": 9300}
  answer call "readMicrophone" with {"samples": "AAAAAM3MTD8AAAAA", "sampleRate": 8000, "clockMs": 9812.25, "repeated": 0, "missed": 0, "state": "listening"}
  tap "Play"
  tap "Listen"
  clock +50
  expect text "status" == "listening"
  expect tree missing "clap-0"
  answer call "transportTime" with {"take": 1, "timeMs": 60, "startClockMs": 9300, "clockMs": 9360}
  answer call "readMicrophone" with {"samples": "", "sampleRate": 8000, "clockMs": null, "repeated": 0, "missed": 5, "state": "paused"}
  clock +50
  expect text "clap-0" == "Clap at 512 ms"
  expect tree missing "clap-1"
  expect text "status" == "Samples missed: 5"
  expect no failures
"#,
    );
    let (passed, said) = run("test");
    assert!(passed, "{said}");
}

#[test]
fn installed_documents_edit_text_on_apple_and_android_and_folders_on_android() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let write = |name: &str, text: &str| fs::write(app.join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"example.editor","name":"Editor"}}"#,
    );
    let run = |words: &[&str]| {
        let words: Vec<_> = words.iter().map(|w| w.to_string()).collect();
        let out = exact_cli::run(&words, app);
        let said = format!("{:?} {}", out.findings, out.result);
        (out.verdict == Verdict::Pass, said)
    };
    let (passed, said) = run(&["module", "install", "documents"]);
    assert!(passed, "{said}");
    let text = include_str!("../../../modules/schema/src/local/install/documents/text.contract");
    write("app.contract", text);
    for host in ["android", "ios", "macos"] {
        let (passed, said) = run(&["check", host]);
        assert!(
            !passed && said.contains("storage.documents"),
            "{host}: {said}"
        );
    }
    write(
        "app.json",
        r#"{"app":{"id":"example.editor","name":"Editor"},"packages":["local/documents"],"grants":["storage.documents"]}"#,
    );
    for host in ["android", "ios", "macos"] {
        let (passed, said) = run(&["check", host]);
        assert!(passed, "{host}: {said}");
    }
    write(
        "app.contract",
        r#"use ChosenDocument, createDocument, exportDocument from "local/documents"

component App:
  mutation chosen as shape ChosenDocument[] then fill
  mutation saved as shape bool
  action export:
    send chosen = createDocument(name="words", mime="text/csv")
  action fill:
    match (chosen ?? []).at(0):
      some(document):
        send saved = exportDocument(id=document.id, path="app:/data/words.csv")
      none:
  view:
    button "Export" press=export
"#,
    );
    let apple = app.join("modules/documents/apple");
    let (whole, earlier) = ("AppleDocuments.swift", "TextDocuments.swift");
    for (from, to) in [(whole, earlier), (earlier, whole)] {
        for host in ["android", "ios", "macos"] {
            let (passed, said) = run(&["check", host]);
            let has_both = host == "android" || from == whole;
            assert_eq!(passed, has_both, "{host} with {from}: {said}");
            assert!(has_both || said.contains("Use openDocuments, readText, writeText."));
        }
        fs::rename(apple.join(from), apple.join(to)).unwrap();
    }
    write(
        "app.contract",
        include_str!("../../../modules/schema/src/local/install/documents/editor.contract"),
    );
    let (passed, said) = run(&["check", "android"]);
    assert!(passed, "{said}");
    for host in ["ios", "macos", "web", "linux", "windows"] {
        let (passed, said) = run(&["check", host]);
        let named = said.contains("contract-module-target-unsupported")
            && said.contains("local/documents")
            && said.contains(&format!("`{host}`"));
        if matches!(host, "ios" | "macos") {
            assert!(
                said.contains("addDocument") && said.contains("openDocuments"),
                "{said}"
            );
        }
        assert!(!passed && named, "{host}: {said}");
    }

    let document = |id: &str, folder: bool, access: &str| serde_json::json!({"id": id, "name": id, "mime": "", "folder": folder, "access": access, "size": null, "modifiedMs": null});
    let note = document("note.md", false, "readwrite");
    let gone = document("old.md", false, "none");
    let notes = document("Notes", true, "readwrite");
    write(
        "app.test.contract",
        &format!(
            r#"test "a file is saved in place and a cancelled picker changes nothing":
  answer call "keptDocuments" with [{gone}]
  answer call "openDocuments" with [{note}]
  answer call "readText" with "old"
  clock +5
  expect text "recent-0" == "Kept: old.md (none)"
  tap "Open"
  expect text "file" == "note.md (readwrite)"
  expect state draft == "old"
  answer call "writeText" with true
  tap "Save"
  expect text "status" == "Saved"
  answer call "openDocuments" with []
  tap "Open"
  expect text "file" == "note.md (readwrite)"
  expect no failures

test "a folder is listed and kept":
  answer call "keptDocuments" with []
  answer call "openFolder" with [{notes}]
  answer call "listFolder" with {{"documents": [{note}], "loading": false}}
  answer call "keepDocument" with "full"
  tap "Folder"
  expect text "document-0" == "note.md"
  tap "Keep folder"
  expect text "kept" == "full"
  expect no failures
"#
        ),
    );
    let (passed, said) = run(&["test"]);
    assert!(passed, "{said}");
}

/// The page of the guide. `exact-linux` runs it too.
#[test]
fn the_process_module_checks_each_program_on_desktop_hosts() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let write_for = |hosts: &str, grants: &str| {
        let manifest = format!(
            r#"{{"app":{{"id":"example.site","name":"Site"}},"host":{{{hosts}}},"packages":["local/process"],"grants":[{grants}]}}"#
        );
        fs::write(app.join("app.json"), manifest).unwrap();
    };
    let write = |grants: &str| write_for("", grants);
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.site","name":"Site"}}"#,
    )
    .unwrap();
    let install = ["module", "install", "process"].map(String::from);
    let out = exact_cli::run(&install, app);
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    let guide = include_str!("../../../modules/AUTHORING.md");
    let (_, section) = guide.split_once("## Run a command-line tool\n").unwrap();
    let (_, page) = section.split_once("```contract\n").unwrap();
    let (page, rest) = page.split_once("```").unwrap();
    let ran = include_str!("../../../modules/schema/src/local/install/process/build.contract");
    assert_eq!(page, ran);
    let (_, sums) = rest.split_once("```contract\n").unwrap();
    let (sums, _) = sums.split_once("```").unwrap();
    let ran = include_str!("../../../modules/schema/src/local/install/process/sums.contract");
    assert_eq!(sums, ran);
    let check = |page: &str, host: &str| {
        fs::write(app.join("app.contract"), page).unwrap();
        let words = format!("check {host}");
        let words: Vec<_> = words.split_whitespace().map(String::from).collect();
        let out = exact_cli::run(&words, app);
        (out.verdict == Verdict::Pass, format!("{:?}", out.findings))
    };
    for (grants, remedy) in [
        ("", "as in `process.run git node`"),
        (r#""process.run""#, "as in `process.run git node`"),
        (r#""process.run git""#, "Add `node` to `process.run git`"),
        (r#""process.run node""#, "Add `git` to `process.run node`"),
        (
            r#""process.run node","process.run /usr/bin/git""#,
            "Add `git` to",
        ),
    ] {
        write(grants);
        for host in ["linux", "macos", "windows"] {
            let (passed, said) = check(page, host);
            assert!(!passed && said.contains(remedy), "{host} {grants}: {said}");
        }
    }
    write(r#""process.run git","process.run node""#);
    let (passed, said) = check(page, "linux");
    assert!(passed, "{said}");
    // A write names the program too.
    let other = sums.replacen(r#"command="bc""#, r#"command="git""#, 1);
    let (passed, said) = check(&other, "linux");
    assert!(!passed && said.contains("Add `bc` to"), "{said}");
    write(r#""process.run bc""#);
    let (passed, said) = check(sums, "linux");
    assert!(passed, "{said}");
    write(r#""process.run git","process.run node""#);
    let computed = page.replace(r#"command="git""#, r#"command=folder + "/git""#);
    assert_ne!(computed, page);
    let (passed, said) = check(&computed, "linux");
    assert!(passed, "{said}");
    for source in [page, &computed] {
        let (passed, said) = check(source, "windows");
        assert!(passed, "{said}");
        let (passed, said) = check(source, "macos");
        assert!(passed, "{said}");
    }
    let (passed, said) = check(page, "macos --profile direct");
    assert!(passed, "{said}");
    let (passed, said) = check(page, "macos --profile app-store");
    assert!(
        !passed && said.contains("process.run") && said.contains("--profile direct"),
        "{said}"
    );
    for host in ["ios", "android", "web"] {
        let (passed, said) = check(page, host);
        assert!(
            !passed
                && said.contains("runs programs on macOS, Linux and Windows")
                && said.contains("on a server"),
            "{host}: {said}"
        );
        // A host that never runs the module needs no grant for it.
        for grants in ["", r#""process.run git""#] {
            write(grants);
            let (passed, said) = check(page, host);
            assert!(
                !passed && said.contains("runs programs on macOS, Linux and Windows"),
                "{said}"
            );
            assert!(!said.contains("manifest-grant-missing"), "{host}: {said}");
        }
        write(r#""process.run git","process.run node""#);
    }
    // Without a host in the command, those of app.json count.
    let widens = "Add `node` to `process.run git`";
    write_for(r#""macos":{}"#, r#""process.run git""#);
    let (passed, said) = check(page, "");
    assert!(!passed && said.contains(widens), "{said}");
    write_for(r#""linux":{},"macos":{}"#, r#""process.run git""#);
    let (passed, said) = check(page, "");
    assert!(!passed && said.contains(widens), "{said}");

    write(r#""process.run git node""#);
    let folder = app.join("modules/process/macos");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("Provider.swift"), "").unwrap();
    let (passed, said) = check(page, "macos");
    assert!(
        !passed && said.contains("Provider.swift") && said.contains("app.rs"),
        "{said}"
    );
}

#[test]
fn fit_caption_checks_the_dashboard_providers() {
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../contract/reference/docs/patterns/dashboard/chart");
    for host in ["ios", "macos", "android", "web", "linux", "windows"] {
        let out = exact_cli::run(&["check".into(), host.into()], &app);
        if matches!(host, "linux" | "windows") {
            assert!(
                out.findings.iter().any(|d| {
                    d.message.contains("local/fit-caption")
                        && d.message.contains(r#"text "24" aria-hidden=true"#)
                }),
                "{host}: {:?}",
                out.findings
            );
        } else {
            assert_eq!(out.verdict, Verdict::Pass, "{host}: {:?}", out.findings);
        }
    }
}

#[test]
fn installed_scenes_require_ios() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.cards","name":"Cards"}}"#,
    )
    .unwrap();
    let out = exact_cli::run(&["module", "install", "scenes"].map(String::from), app);
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    fs::write(
        app.join("app.contract"),
        include_str!("../../../modules/schema/src/local/install/scenes/cards.contract"),
    )
    .unwrap();
    for host in ["ios", "macos", "web", "android", "linux", "windows"] {
        let out = exact_cli::run(&["check".into(), host.into()], app);
        if host == "ios" {
            assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
        } else {
            assert!(
                out.findings
                    .iter()
                    .any(|d| d.message.contains("local/scenes")
                        && d.message.contains("requestScene")
                        && d.message.contains("openWindow")),
                "{host}: {:?}",
                out.findings
            );
        }
    }
}

#[test]
fn window_resize_finishes_without_another_size() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let manifest = app.join("app.json");
    fs::write(
        &manifest,
        r#"{"app":{"id":"example.reader","name":"Reader"}}"#,
    )
    .unwrap();
    let run = |args: &[&str]| {
        let args: Vec<_> = args.iter().map(|s| s.to_string()).collect();
        exact_cli::run(&args, app)
    };
    let install = run(&["module", "install", "window-resize"]);
    assert_eq!(install.verdict, Verdict::Pass, "{:?}", install.findings);
    let page =
        include_str!("../../../modules/schema/src/local/install/window-resize/reader.contract");
    assert!(include_str!("../../../docs/site/pages/windows.md").contains(page));
    fs::write(app.join("app.contract"), page).unwrap();
    for host in ["ios", "web", "android", "linux", "windows"] {
        let out = run(&["check", host]);
        let remedy = if host == "ios" {
            "host.ios.minimumOS"
        } else {
            "exactViewport"
        };
        assert!(
            out.verdict != Verdict::Pass
                && out
                    .findings
                    .iter()
                    .any(|d| { d.message.contains("windowResize") && d.message.contains(remedy) }),
            "{host}: {:?}",
            out.findings
        );
    }
    let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    for (minimum, verdict) in [("25.9", Verdict::Findings), ("26.0", Verdict::Pass)] {
        doc["host"] = serde_json::json!({"ios":{"minimumOS":minimum},"macos":{}});
        fs::write(&manifest, doc.to_string()).unwrap();
        let out = run(&["check", "ios"]);
        assert_eq!(out.verdict, verdict, "{minimum}: {:?}", out.findings);
        assert_eq!(
            verdict == Verdict::Pass,
            !out.findings
                .iter()
                .any(|d| d.message.contains("windowResize needs iOS 26 or later")),
            "{minimum}: {:?}",
            out.findings
        );
    }
    let out = run(&["check", "macos"]);
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    fs::write(app.join("app.test.contract"), r#"test "release after a pause":
  answer events "drag" with [at 0 {"active":false,"completed":0}, at 1 {"active":true,"completed":0}, at 3002 {"active":false,"completed":1}]
  size 800x600
  clock +1
  resize 640x600
  clock +3000
  expect text "status" == "Resizing"
  expect state thumbnails == 0
  clock +1
  expect text "status" == "Ready"
  clock settle
  expect state thumbnails == 1
  resize 800x600
  expect state thumbnails == 1
  expect no failures
"#).unwrap();
    let out = run(&["test", "--target", "ios", "--target", "macos"]);
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
}

#[path = "devices.rs"]
mod devices;

#[test]
fn capture_fixture_answers_with_desktop_pixels_without_a_window() {
    capture_fixture("test --target windows --strict");
}

#[cfg(windows)]
#[test]
#[ignore = "builds and drives the Windows test program on a private desktop"]
fn capture_fixture_answers_in_a_window() {
    capture_fixture("test windows --strict");
}

fn capture_fixture(command: &str) {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let run = |args: &str| {
        let args: Vec<_> = args.split_whitespace().map(str::to_owned).collect();
        let out = exact_cli::run(&args, app);
        assert_eq!(out.exit_code, 0, "{:?} {:?}", out.findings, out.result);
    };
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.capture","name":"Capture"},"grants":["device.screen-capture"]}"#,
    )
    .unwrap();
    run("module install screen-capture");
    fs::write(
        app.join("app.contract"),
        r#"use Snapshot, captureScreens as snap from "local/screen-capture"

component App:
  mutation taken as shape Snapshot
  action take:
    send taken = snap()
  view:
    column:
      button "Take" testId="take" press=take
      match taken:
        some(all):
          text `${all.left} ${all.width} ${all.pointerX} ${all.pointerY}` testId="bounds"
          for d in all.displays key=d.image:
            text `${d.left} ${d.scale}` testId=(d.primary ? "main" : "left")
        none:
          text "Ready"
"#,
    )
    .unwrap();
    for (name, gray) in [("primary.png", 94), ("left.png", 17)] {
        let file = fs::File::create(app.join(name)).unwrap();
        png::Encoder::new(file, 720, 900)
            .write_header()
            .unwrap()
            .write_image_data(&vec![gray; 720 * 900])
            .unwrap();
    }
    let export = r#"test "two screens":
  answer call "captureScreens" with {"displays":[{"image":"left.png","left":-720,"top":0,"scale":1.5,"primary":false},{"image":"primary.png","left":0,"top":0,"scale":1,"primary":true}],"pointerX":-600,"pointerY":40}
  tap "take"
  expect text "bounds" == "-720 1440 -600 40"
  expect text "main" == "0 1"
  expect text "left" == "-720 1.5"
"#;
    let alias = export
        .replace("two screens", "by alias")
        .replace("captureScreens", "snap");
    fs::write(app.join("app.test.contract"), format!("{export}{alias}")).unwrap();
    run(command);
}
