use super::*;
use std::thread;

#[cfg(target_os = "macos")]
mod module_link;
mod previews;

fn probe_simulator() -> HumanSimulator {
    HumanSimulator {
        udid: "probe".into(),
        name: "iPhone".into(),
        runtime: "SimRuntime.iOS-18-0".into(),
        state: "Shutdown".into(),
        device_type: "iPhone".into(),
    }
}

#[test]
fn ios_once_keeps_the_preview_name_in_the_launch_command() {
    let app = tempfile::tempdir().unwrap();
    let args = ["dev", "ios", "--once", "--preview", "Long title"].map(String::from);
    let (_, request) = crate::parse::parse(&crate::grammar(), &args, app.path()).unwrap();
    let outcome = stamp_ios_once(&request, &probe_simulator(), false, |_| Ok(None));
    assert_eq!(
        outcome.next[0].argv,
        ["exact", "dev", "ios", "--preview", "Long title"]
    );
}

#[test]
fn ios_once_reports_the_stamped_target_and_discards_the_bundle() {
    let app = tempfile::tempdir().unwrap();
    let sim = probe_simulator();
    let mut output = None;
    let args = ["dev", "ios", "--once"].map(String::from);
    let (_, request) = crate::parse::parse(&crate::grammar(), &args, app.path()).unwrap();
    let outcome = stamp_ios_once(&request, &sim, true, |dir| {
        output = Some(dir.to_owned());
        fs::create_dir(dir.join("Hello.app"))?;
        assert_eq!(interactive::read_remembered(app.path()), None);
        Ok(None)
    });
    assert!(!output.unwrap().exists());
    assert_eq!(
        interactive::read_remembered(app.path()).as_deref(),
        Some("probe")
    );
    assert_eq!(Verdict::of(&outcome.findings, false).exit_code(), 0);
    assert_eq!(
        outcome.result,
        json!({
            "host": "ios", "url": null, "interactive": false, "rebuilds": 1,
            "simulator": {"name": "iPhone", "runtime": "SimRuntime.iOS-18-0", "udid": "probe"}
        })
    );
    assert!(outcome.text.contains(
        "iOS build passed for iPhone (iOS 18.0, probe). It installed no app: one on the Simulator"
    ));
    assert_eq!(outcome.next[0].argv, ["exact", "dev", "ios"]);
    let id = "org.exact.skeleton.com.exact.example.development.dev-interactive";
    assert_eq!(
        running_ios(id, &sim, Some(7)),
        format!("exact dev (iOS): running {id} on iPhone (iOS 18.0, probe) [pid 7]")
    );
}

#[test]
fn ios_preflight_accepts_the_resident_split_presenter() {
    let temp = tempfile::Builder::new()
        .prefix("Split Preview ")
        .tempdir()
        .unwrap();
    let dir = temp.path();
    let entry = dir.join("app.contract");
    fs::write(
        dir.join("app.json"),
        r#"{"app":{"id":"org.example.inbox","name":"Inbox"}}"#,
    )
    .unwrap();
    let split = SPLIT;
    let mut ios = IosRunner::new(dir.to_owned());
    let mut preview = |source: &str| -> exact_apple_tool::Result<String> {
        fs::write(&entry, source)?;
        let mut warnings = Vec::new();
        ios.preflight(&mut warnings)?;
        Ok(String::from_utf8(warnings).unwrap())
    };
    let plain = split.replace(" split List width=290 minWidth=700 empty=Detail", " List");
    assert!(preview(&plain).unwrap().is_empty());
    assert!(preview(split).unwrap().is_empty());
    let reader = split.replace(
        r#"text "Detail""#,
        r#"text `${splitCollapsed(nav, "home")}`"#,
    );
    assert!(preview(&reader).unwrap().is_empty());
    let preview = Resident::preflight_interactive(DEV_SESSION, dir).unwrap();
    assert!(preview.uses_split);
    assert!(matches!(preview.host, InteractiveHost::Resident));
}

const SPLIT: &str = include_str!("../../../tests/fixtures/split.contract");

#[test]
fn ios_preflight_checks_the_installed_split_presenter() {
    use exact_apple_stamp::{
        host_manifest::{HostPackManifest, HOST_MANIFEST_REL_PATH},
        SdkTarget,
    };
    let Some(root) = std::env::var_os("EXACT_TEST_SPLIT_PACK") else {
        let dir = tempfile::tempdir().unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", thread::current().name().unwrap()])
            .env("EXACT_TOOLCHAIN_ROOT", dir.path())
            .env("EXACT_TEST_SPLIT_PACK", dir.path())
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let root = PathBuf::from(root);
    let app = root.join("app");
    fs::create_dir(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.inbox","name":"Inbox"}}"#,
    )
    .unwrap();
    let path = root.join(HOST_MANIFEST_REL_PATH);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut pack = HostPackManifest::default_for(SdkTarget::Simulator);
    let mut ios = IosRunner::new(app.clone());
    ios.modules.installed = Some((root, None, None));
    let reader = SPLIT.replace(
        r#"text "Detail""#,
        r#"text `${splitCollapsed(nav, "home")}`"#,
    );
    let mut warnings = Vec::new();
    for presenter in [true, false] {
        pack.hosts[0].split_presenter = presenter;
        fs::write(&path, serde_json::to_vec(&pack).unwrap()).unwrap();
        fs::write(app.join("app.contract"), &reader).unwrap();
        let result = ios.preflight(&mut warnings);
        if presenter {
            assert!(matches!(result.unwrap(), InteractiveHost::Modules));
        } else {
            let error = result.unwrap_err().to_string();
            assert!(
                error.contains("splitCollapsed") && error.contains("pack-dev-sim"),
                "{error}"
            );
        }
        assert!(warnings.is_empty());
        fs::write(
            app.join("app.contract"),
            format!("{reader}\npreview \"Split\":\n  Detail()\n"),
        )
        .unwrap();
        ios.preview = Some("Split".into());
        let error = ios.preflight(&mut warnings).unwrap_err().to_string();
        assert!(
            error.contains("split view") && error.contains("--preview"),
            "{error}"
        );
        ios.preview = None;
    }
    fs::write(app.join("app.contract"), SPLIT).unwrap();
    for _ in 0..2 {
        assert!(matches!(
            ios.preflight(&mut warnings).unwrap(),
            InteractiveHost::Modules
        ));
    }
    assert_eq!(
        String::from_utf8(warnings)
            .unwrap()
            .matches("pack-dev-sim ../ios-host-simulator")
            .count(),
        1
    );
}

#[test]
fn interactive_ios_admits_an_http_source_and_app_code_beside_swift() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let app = dir.join("app.contract");
    fs::write(
        dir.join("app.json"),
        r#"{"app":{"id":"org.example.weather","name":"Weather"}}"#,
    )
    .unwrap();
    fs::write(
        &app,
        r#"type Current = {
  temperature: number,
}
source weather() -> Current:
  url "https://example.org/current"
component App:
  resource now = weather() as shape Current
  view:
    text (pending(now) ? "pending" : "ready")
"#,
    )
    .unwrap();

    Resident::preflight(DEV_SESSION, dir).unwrap();
    let host =
        |dir: &Path| Resident::preflight_interactive(DEV_SESSION, dir).map(|preview| preview.host);
    assert!(matches!(host(dir).unwrap(), InteractiveHost::Resident));

    let swift = meter();
    let entry = swift.path().join("app.contract");
    let weather = fs::read_to_string(&app).unwrap();
    let (source, _) = weather.split_once("  view:").unwrap();
    let body = fs::read_to_string(&entry)
        .unwrap()
        .replace("component App:\n", source)
        .replace("\"Read\"", "(pending(now) ? \"Wait\" : \"Read\")");
    fs::write(&entry, &body).unwrap();
    if cfg!(target_os = "macos") {
        assert!(matches!(
            host(swift.path()).unwrap(),
            InteractiveHost::Modules
        ));
    }
    fs::write(&entry, body.replace("weather() as", "shout() as")).unwrap();
    fs::write(
        swift.path().join("app.ts"),
        "export const shout = () => ({ temperature: 20 });\n",
    )
    .unwrap();
    if cfg!(target_os = "macos") {
        assert!(matches!(
            host(swift.path()).unwrap(),
            InteractiveHost::Modules
        ));
    }
}

#[test]
fn interactive_ios_admits_a_sound_and_a_session_does_not() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::create_dir(dir.join("assets")).unwrap();
    let write = |file: &str, bytes: &[u8]| fs::write(dir.join(file), bytes).unwrap();
    write(
        "app.json",
        br#"{"app":{"id":"org.example.pad","name":"Pad"}}"#,
    );
    write(
        "assets/tick.wav",
        include_bytes!("../../../../semantics/corpus/actions/assets/tick.wav"),
    );
    write(
        "app.contract",
        b"sound \"assets/tick.wav\"\ncomponent App:\n  action hit:\n    playSound(\"assets/tick.wav\")\n  view:\n    button \"Hit\" press=hit\n",
    );
    let preview = Resident::preflight_interactive(DEV_SESSION, dir).unwrap();
    assert!(matches!(preview.host, InteractiveHost::Resident));
    assert!(ios_error(dir).contains("Omit the sounds"));
}

#[cfg(target_os = "macos")]
#[test]
fn a_reminder_that_opens_a_page_runs_in_a_whole_build() {
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../modules/packages/notifications/tests/route");
    let preview = Resident::preflight_interactive(DEV_SESSION, &app).unwrap();
    assert!(matches!(preview.host, InteractiveHost::Standalone(_)));
}

#[test]
fn dev_repeats_the_check_for_a_construct_the_host_lacks() {
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    fs::write(
        dir.join("app.json"),
        r#"{"app":{"id":"org.example.bank","name":"Bank"}}"#,
    )
    .unwrap();
    fs::write(
        dir.join("app.contract"),
        "component App:\n  view:\n    column filter=\"blur(4px)\" padding=12:\n      text \"Bank\"\n\npreview \"Row\":\n  text \"Sample\"\n",
    )
    .unwrap();
    // The Mac development host builds only on a Mac.
    for host in ["ios", "macos"]
        .iter()
        .take(1 + usize::from(cfg!(target_os = "macos")))
    {
        let refused = crate::run(&["dev".into(), host.to_string(), "--once".into()], dir).findings;
        let checked = crate::run(&["check".into(), host.to_string()], dir).findings;
        let [refusal] = &refused[..] else {
            panic!("{host}: {refused:?}");
        };
        assert_eq!(refusal.message, checked[0].message);
        assert_eq!(refusal.range, checked[0].range);
        let range = refusal.range.as_ref().unwrap();
        assert_eq!((range.file.as_str(), range.line), ("app.contract", 3));
        if *host == "ios" {
            // Pressing i from a Mac preview opens the full iOS app.
            let args = ["dev", "macos", "--preview", "Row"].map(String::from);
            let (_, request) = crate::parse::parse(&crate::grammar(), &args, dir).unwrap();
            let failure = IosRunner::new(dir.to_owned())
                .choose(None, false, None)
                .unwrap_err();
            let refused = ios_refusals(&request, failure);
            assert_eq!(refused[0].message, checked[0].message);
            assert_eq!(refused[0].range, checked[0].range);
        }
    }
    assert!(ios_error(dir).starts_with("app.contract:3:"));
}

fn ios_error(dir: &Path) -> String {
    Resident::preflight(DEV_SESSION, dir)
        .unwrap_err()
        .to_string()
}

#[test]
fn a_simulator_is_searched_for_the_identifier_that_the_host_installs() {
    let app = tempfile::tempdir().unwrap();
    let ids = |manifest: Value| {
        fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
        let whole = InteractiveHost::Standalone(String::new());
        [InteractiveHost::Resident, whole].map(|host| ios::bundle_id(app.path(), &host).unwrap())
    };
    let mut manifest = json!({"app": {"id": "org.example.tea", "name": "Tea"}});
    let stamped = "org.exact.skeleton.org.example.tea.development.dev-interactive";
    assert_eq!(ids(manifest.clone()), [stamped, "org.example.tea"]);
    manifest["host"]["ios"]["bundleId"] = json!("org.example.tea.ios");
    assert_eq!(ids(manifest), [stamped, "org.example.tea.ios"]);
}

fn meter() -> tempfile::TempDir {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"org.example.meter","name":"Meter Trial"},"host":{"ios":{"bundleId":"org.example.iosmeter"}}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        r#"use read from "local/meter"
component App:
  mutation answer as shape string
  action start:
    send answer = read()
  view:
    button "Read" press=start
"#,
    )
    .unwrap();
    add_module(app.path(), "meter");
    app
}

fn add_module(dir: &Path, name: &str) {
    let created = crate::run(&["module".into(), "new".into(), name.into()], dir);
    assert_eq!(created.exit_code, 0, "{:?}", created.findings);
}

#[test]
fn seeded_ios_swift_provider_ignores_other_targets() {
    let app = meter();
    let dir = app.path();
    let entry = dir.join("app.contract");
    let error = ios_error(dir);
    assert!(
        error.contains("modules/meter/ios/Meter.swift") && !error.contains("macos"),
        "{error}"
    );
    let module = dir.join("modules/meter");
    fs::rename(module.join("ios"), module.join("apple")).unwrap();
    let shared = ios_error(dir);
    assert!(
        shared.contains("modules/meter/apple/Meter.swift"),
        "{shared}"
    );
    fs::remove_dir_all(module.join("apple")).unwrap();
    let missing = ios_error(dir);
    assert!(missing.contains("modules/meter/ios/"), "{missing}");
    fs::write(entry, "component App:\n  view:\n    text \"Ready\"").unwrap();
    Resident::preflight_interactive(DEV_SESSION, dir).unwrap();
    fs::remove_dir_all(module.join("macos")).unwrap();
    Resident::preflight_interactive(DEV_SESSION, dir).unwrap();
}

#[test]
fn seeded_ios_swift_provider_order() {
    let app = meter();
    let dir = app.path();
    add_module(dir, "alpha");
    let entry = dir.join("app.contract");
    assert!(ios_error(dir).contains("modules/meter/ios/Meter.swift"));
    fs::write(
        entry,
        r#"use read from "local/meter"
use read as second from "local/alpha"
component App:
  mutation answer as shape string
  mutation other as shape string
  action start:
    send answer = read()
    send other = second()
  view:
    button "Read" press=start
"#,
    )
    .unwrap();
    let error = ios_error(dir);
    assert!(error.contains("modules/alpha/ios/Alpha.swift"), "{error}");
}

fn swift_refusal(dir: &Path) -> exact_op::Envelope {
    let args = [
        "dev",
        "ios",
        "--port",
        "0",
        "--json",
        "--sim",
        "no-such-device",
    ];
    let refusal = crate::run(&args.map(String::from), dir);
    assert_eq!(refusal.exit_code, 3);
    let finding = &refusal.findings[0];
    assert_eq!(finding.id, "dev.refused");
    assert_eq!(
        finding.actual.as_deref(),
        Some("modules/meter/ios/Meter.swift")
    );
    refusal
}

#[cfg(not(target_os = "macos"))]
#[test]
fn seeded_ios_swift_commands_reach_the_simulator_link_plan() {
    let app = meter();
    let dir = app.path();
    let refusal = swift_refusal(dir);
    let [build, install, launch] = refusal.next.as_slice() else {
        panic!("{:?}", refusal.next);
    };
    let text = crate::render::envelope(&refusal);
    for command in &refusal.next {
        assert!(
            text.contains(&exact_diag::render_argv(&command.argv)),
            "{text}"
        );
    }
    assert_eq!(build.argv[0], "exact");
    let mut args = build.argv[1..].to_vec();
    let (_, request) = crate::parse::parse(&crate::grammar(), &args, dir).unwrap();
    assert!(!request.flag("plan"));
    args.push("--plan".into());
    let plan = crate::run(&args, dir);
    assert_eq!(plan.exit_code, 0, "{:?}", plan.findings);
    assert_eq!(plan.result["sdk"], "simulator");
    assert_eq!(plan.result["profile"], "direct");
    assert_eq!(plan.result["module_link"], true);
    assert_eq!(
        exact_diag::render_argv(&install.argv),
        "xcrun simctl install booted .exact/build/ios/simulator/MeterTrial.app"
    );
    assert_eq!(
        exact_diag::render_argv(&launch.argv),
        "xcrun simctl launch booted org.example.iosmeter"
    );
}

#[test]
fn seeded_ios_swift_links_beside_each_template_reader() {
    let app = meter();
    let entry = app.path().join("app.contract");
    let source = fs::read_to_string(&entry).unwrap();
    for view in [
        r#"image "assets/icon.png" alt="icon""#,
        r#"view gesture="swipe(both, knee=28, commit=56)" swiperight=start"#,
        r#"view backgroundMaterial="glass""#,
        r#"text "Brand" font-family="DejaVu Sans""#,
    ] {
        let views = format!("    column:\n      {view}\n      button");
        fs::write(&entry, source.replace("    button", &views)).unwrap();
        for sdk in ["simulator", "device"] {
            let args = ["build", "ios", "--sdk", sdk, "--plan"].map(String::from);
            let plan = crate::run(&args, app.path());
            assert_eq!(plan.exit_code, 0, "{view}: {:?}", plan.findings);
            assert_eq!(plan.result["module_link"], true, "{view}: {}", plan.result);
        }
    }
}

#[test]
fn seeded_ios_swift_blocked_link_offers_only_the_plan() {
    let app = meter();
    let dir = app.path();
    let entry = dir.join("app.contract");
    let source = fs::read_to_string(&entry).unwrap();
    let unsupported = "    button touch-action=\"pan-left pinch-zoom\"";
    fs::write(entry, source.replace("    button", unsupported)).unwrap();
    let refusal = swift_refusal(dir);
    assert!(refusal.findings[0].message.contains("touch-action"));
    let [inspect] = refusal.next.as_slice() else {
        panic!("{:?}", refusal.next);
    };
    assert!(inspect.argv.iter().any(|arg| arg == "--plan"));
    let plan = crate::run(&inspect.argv[1..], dir);
    assert_eq!(plan.exit_code, 0, "{:?}", plan.findings);
    assert_eq!(plan.result["module_link"], false);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires an installed simulator part and a disposable EXACT_SIM"]
fn seeded_ios_module_reloads() {
    use std::os::unix::fs::PermissionsExt;

    let Some(tools) = std::env::var_os("EXACT_TEST_SIM_TOOLS") else {
        let dir = tempfile::tempdir().unwrap();
        let probe = dir.path().join("xcrun");
        fs::write(
            &probe,
            r#"#!/bin/sh
if [ "$3" = --show-sdk-build-version ] && [ -f "$EXACT_TEST_SIM_TOOLS/updated" ]; then
  echo updated
else
  exec /usr/bin/xcrun "$@"
fi
"#,
        )
        .unwrap();
        fs::set_permissions(probe, fs::Permissions::from_mode(0o755)).unwrap();
        std::os::unix::fs::symlink("/usr/bin/codesign", dir.path().join("codesign")).unwrap();
        let test = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--nocapture",
                "--exact",
                thread::current().name().unwrap(),
            ])
            .env("EXACT_TEST_SIM_TOOLS", dir.path())
            .env("EXACT_APPLE_TOOLS", dir.path())
            .env("EXACT_SHOW_SIMULATOR", "0")
            .output()
            .unwrap();
        let log = String::from_utf8(test.stderr).unwrap();
        assert!(test.status.success(), "{log}");
        assert_eq!(
            log.matches("reusing the linked simulator executable")
                .count(),
            1,
            "{log}"
        );
        for input in [
            "modules/meter/ios/Meter.swift",
            "iOS deployment target",
            "simulator entitlements",
            "SDK build",
        ] {
            assert!(
                log.contains(&format!("relinking because {input} changed")),
                "{log}"
            );
        }
        assert!(!log.contains("build.step"), "{log}");
        return;
    };
    let sim = std::env::var("EXACT_SIM").unwrap();
    let app = meter();
    let root = app.path();
    let mut runner = IosRunner::new(root.to_owned());
    let host = runner.choose(Some(&sim), false, None).unwrap();
    runner.stamp_and_launch(host).unwrap();
    let entry = root.join("app.contract");
    fs::write(
        &entry,
        fs::read_to_string(&entry)
            .unwrap()
            .replace("Read", "Read again"),
    )
    .unwrap();
    runner.reload(None).unwrap();
    let pid = runner.launched_pid.unwrap();
    let bundle = runner.current_dir.clone().unwrap();
    let swift = root.join("modules/meter/ios/Meter.swift");
    let source = fs::read_to_string(&swift).unwrap();
    fs::write(&swift, "let invalid =").unwrap();
    let error = runner.reload(None).unwrap_err().to_string();
    assert!(error.contains(&format!("{}:", swift.display())), "{error}");
    assert_eq!(runner.launched_pid, Some(pid));
    assert!(pid_alive(pid) && bundle.join("exact-cohort.json").is_file());
    fs::write(&swift, source.replace("\"ready\"", "\"changed\"")).unwrap();
    runner.reload(None).unwrap();
    let manifest = root.join("app.json");
    let mut value: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    value["host"]["ios"]["minimumOS"] = json!("18.0");
    fs::write(&manifest, value.to_string()).unwrap();
    runner.reload(None).unwrap();
    value["app"]["id"] = json!("org.example.other");
    fs::write(&manifest, value.to_string()).unwrap();
    runner.reload(None).unwrap();
    fs::write(Path::new(&tools).join("updated"), "").unwrap();
    runner.reload(None).unwrap();
    let resources = swift.parent().unwrap().join("Resources");
    fs::create_dir_all(resources.join("Example.bundle")).unwrap();
    runner.reload(None).unwrap();
    fs::remove_dir_all(resources).unwrap();
    runner.reload(None).unwrap();
}

/// The app needs a text style that no prebuilt host draws.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "links an app for a Simulator from the checkout and needs a disposable EXACT_SIM"]
fn an_app_linked_whole_keeps_its_executable_until_an_input_changes() {
    const INSIDE: &str = "EXACT_TEST_STANDALONE";
    if std::env::var_os(INSIDE).is_none() {
        let test = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--nocapture", "--exact"])
            .arg(thread::current().name().unwrap())
            .env(INSIDE, "1")
            .env("EXACT_SHOW_SIMULATOR", "0")
            .output()
            .unwrap();
        let log = String::from_utf8(test.stderr).unwrap();
        assert!(test.status.success(), "{log}");
        let builds: Vec<_> = log
            .lines()
            .filter_map(|line| line.strip_prefix("exact (iOS): "))
            .collect();
        let linked = |why: &str| format!("linking the app: {why}");
        let kept = "the app keeps its linked executable".to_owned();
        assert_eq!(
            builds,
            [
                linked("no earlier link to keep"),
                kept.clone(),
                kept.clone(),
                kept.clone(),
                kept,
                linked("modules/meter/ios/Meter.swift changed"),
                linked("modules/meter/ios/Meter.swift changed"),
                linked("what the app uses changed"),
                linked("assets/icon.png changed"),
            ],
            "{log}"
        );
        return;
    }
    let app = meter();
    let dir = app.path();
    let edit = |file: &str, from: &str, to: &str| {
        let text = fs::read_to_string(dir.join(file)).unwrap();
        assert!(text.contains(from), "{file}: {from}");
        fs::write(dir.join(file), text.replace(from, to)).unwrap();
    };
    edit(
        "app.contract",
        "component App:\n",
        "routes nav:\n  home \"/\"\n  detail \"/detail\"\ncomponent App:\n  resource word = words() as shape string\n",
    );
    edit(
        "app.contract",
        "    button \"Read\"",
        "    column:\n      text `${word}: read` text-wrap-style=\"balance\"\n      button \"Read\"",
    );
    let manifest = dir.join("app.json");
    let mut config: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    config["start_url"] = json!("/detail");
    fs::write(&manifest, config.to_string()).unwrap();
    let words = "export const words = (): string => \"first\";\n";
    fs::write(dir.join("app.ts"), words).unwrap();
    let mut runner = IosRunner::new(dir.to_owned());
    let host = runner
        .choose(Some(&std::env::var("EXACT_SIM").unwrap()), false, None)
        .unwrap();
    assert!(matches!(host, Some(InteractiveHost::Standalone(_))));
    runner.stamp_and_launch(host).unwrap();
    let bundle = dev_cache(dir, "dev-ios").join("standalone/Meter Trial.app");
    // Signing changes the executable's bytes but not its identity.
    let uuid = || {
        let file = bundle.join("Meter Trial").display().to_string();
        exact_apple_tool::run("xcrun", &["dwarfdump", "--uuid", &file].map(String::from)).unwrap()
    };
    let holds = |file: &str, text: &str| {
        let bytes = fs::read(bundle.join(file)).unwrap();
        bytes
            .windows(text.len())
            .any(|part| part == text.as_bytes())
    };
    let first = uuid();
    let original = runner.launched_pid.unwrap();

    edit("app.contract", ": read`", ": read now`");
    runner.reload(None).unwrap();
    assert!(holds("hello.plan", "read now"));
    assert_eq!(runner.launched_pid, Some(original));
    assert!(pid_alive(original));
    let check_detail = |runner: &IosRunner| {
        let path = runner.listener.as_ref().unwrap().path();
        let start = Instant::now();
        loop {
            if let Some(url) = ios::current_url(path) {
                assert_eq!(url, "exact3:///detail");
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(15),
                "waiting for edit socket"
            );
            thread::sleep(Duration::from_millis(20));
        }
    };
    check_detail(&runner);

    // A new request must release an earlier reader stalled on its header.
    use std::{io::Read, os::unix::net::UnixStream};
    let socket = runner.listener.as_ref().unwrap().path().join("edit");
    let mut stalled = UnixStream::connect(socket).unwrap();
    stalled
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    check_detail(&runner);
    assert_eq!(stalled.read(&mut [0]).unwrap(), 0);

    edit("app.ts", "first", "second");
    runner.reload(None).unwrap();
    assert!(holds("app.ibc", "second"));
    assert_ne!(runner.launched_pid, Some(original));
    assert_eq!(uuid(), first);
    check_detail(&runner);
    // The app is not built from every file in its folder.
    let shown = runner.launched_pid.unwrap();
    fs::write(dir.join("bench.swift"), "// not part of the app").unwrap();
    runner.reload(None).unwrap();
    assert!(runner.launched_pid == Some(shown) && pid_alive(shown));
    // A test on the Simulator starts the app itself, under another process.
    let sim = std::env::var("EXACT_SIM").unwrap();
    let id = ios::bundle_id(dir, &InteractiveHost::Standalone(String::new())).unwrap();
    let again = ["launch", "--terminate-running-process", &sim, &id];
    let started = exact_apple_tool::simulator::simctl(&again).unwrap();
    let started: u32 = started.rsplit(' ').next().unwrap().trim().parse().unwrap();
    fs::create_dir(dir.join("scripts")).unwrap();
    fs::write(dir.join("scripts/measure.mjs"), "// not part of the app").unwrap();
    runner.reload(None).unwrap();
    assert!(pid_alive(started) && !pid_alive(shown));

    let swift = "modules/meter/ios/Meter.swift";
    edit(swift, "\"ready\"", "nothing");
    let error = runner.reload(None).unwrap_err().to_string();
    assert!(error.contains(&format!("{swift}:")), "{error}");
    // A fresh launch would now open the root. A restart must keep the running URL.
    config["start_url"] = json!("/");
    fs::write(&manifest, config.to_string()).unwrap();
    edit(swift, "nothing", "\"changed\"");
    runner.reload(None).unwrap();
    assert_ne!(uuid(), first);
    check_detail(&runner);

    edit(
        "app.contract",
        "      button",
        "      text \"Low\" color=\"#a00\"\n      button",
    );
    runner.reload(None).unwrap();

    let icon = include_bytes!("../../../../game/3d/tests/material_maps/base.png");
    fs::create_dir(dir.join("assets")).unwrap();
    fs::write(dir.join("assets/icon.png"), icon).unwrap();
    let image = "      image \"assets/icon.png\" alt=\"\"\n      button";
    edit("app.contract", "      button", image);
    runner.reload(None).unwrap();
    assert!(bundle.join("assets/icon.png").is_file());
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "opens an app in the shared macOS development host"]
fn a_mac_app_keeps_running_until_an_edit_changes_it() {
    let app = tempfile::tempdir().unwrap();
    let write = |file: &str, text: &str| fs::write(app.path().join(file), text).unwrap();
    let view = |text: &str| format!("component App:\n  view:\n    text \"{text}\"\n");
    write(
        "app.json",
        r#"{"app":{"id":"org.example.kept","name":"Kept"}}"#,
    );
    write("app.contract", &view("First"));
    let mut inputs = InputWatch::new(app.path());
    let mut runner = MacosRunner::new(app.path().to_owned());
    runner.launch(&mut inputs).unwrap();
    let pid = |runner: &MacosRunner| runner.child.as_ref().unwrap().id();
    let first = pid(&runner);
    write("bench.swift", "// not part of the app");
    runner.reload(&mut inputs).unwrap();
    assert_eq!(pid(&runner), first);
    let bundles = || fs::read_dir(&runner.cache_dir).unwrap().flatten();
    let kept = bundles().filter(|entry| entry.file_name().to_string_lossy().contains(".gen-"));
    assert_eq!(kept.count(), 1);
    write(
        "app.contract",
        "use { Caption } from \"./label.contract\" by platform\ncomponent App:\n  view:\n    Caption()\n",
    );
    let caption = |text| view(text).replace("component App:", "component Caption:");
    write("label.contract", &caption("Base caption"));
    runner.reload(&mut inputs).unwrap();
    assert_ne!(pid(&runner), first);
    let mut expect = |label: &str| {
        inputs.rebuild(false, |inputs| runner.reload(inputs).unwrap());
        let path = runner
            .current_bundle
            .as_ref()
            .unwrap()
            .join("Contents/Resources/plan.bin");
        let plan = fs::read(path).unwrap();
        assert!(
            plan.windows(label.len())
                .any(|part| part == label.as_bytes()),
            "{label}"
        );
    };
    expect("Base caption");
    write("label.macos.contract", &caption("Native caption"));
    expect("Native caption");
    fs::remove_file(app.path().join("label.macos.contract")).unwrap();
    expect("Base caption");
}

/// Starting a program that macOS has not checked takes half a second longer.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "opens an app in the shared macOS development host"]
fn an_edit_of_app_rs_starts_the_same_program_with_the_new_library() {
    let app = tempfile::tempdir().unwrap();
    let write = |file: &str, text: &str| fs::write(app.path().join(file), text).unwrap();
    let code = |text: &str| {
        format!(
            "use exact_app::Error;\n\n#[derive(Default)]\nstruct Kept;\n\n\
             exact_app::export!(Kept: greeting);\n\nimpl Kept {{\n    async fn greeting(&self) -> Result<String, Error> {{\n        Ok({text}.into())\n    }}\n}}\n"
        )
    };
    let view = "component App:\n  resource greeting = greeting() as shape string\n  view:\n    text greeting\n";
    write(
        "app.json",
        r#"{"app":{"id":"org.example.kept","name":"Kept"}}"#,
    );
    write("app.contract", view);
    write("app.rs", &code("\"first\""));
    let mut inputs = InputWatch::new(app.path());
    let mut runner = MacosRunner::new(app.path().to_owned());
    runner.launch(&mut inputs).unwrap();
    let running = |runner: &MacosRunner| {
        let bundle = runner.current_bundle.clone().unwrap();
        let library = fs::read(bundle.join(app_code::BUNDLED)).unwrap();
        (runner.child.as_ref().unwrap().id(), bundle, library)
    };
    let holds =
        |library: &[u8], text: &str| library.windows(text.len()).any(|w| w == text.as_bytes());
    let first = running(&runner);
    assert!(holds(&first.2, "first"));

    write("app.rs", &code("missing"));
    let error = runner.reload(&mut inputs).unwrap_err().to_string();
    assert!(error.contains("app.rs:10:"), "{error}");
    assert_eq!(running(&runner).0, first.0);

    write("app.rs", &code("\"second\""));
    runner.reload(&mut inputs).unwrap();
    let second = running(&runner);
    assert_ne!(second.0, first.0);
    assert_eq!(second.1, first.1);
    assert!(holds(&second.2, "second"));

    write(
        "app.contract",
        &view.replace("text greeting", "text \"Now\""),
    );
    runner.reload(&mut inputs).unwrap();
    assert_ne!(running(&runner).1, first.1);

    // Changing a Contract type rebuilds app.rs and surfaces the rustc type mismatch.
    write(
        "app.contract",
        &view
            .replace("as shape string", "as shape number")
            .replace("text greeting", "text \"Num\""),
    );
    let type_err = runner.reload(&mut inputs).unwrap_err().to_string();
    assert!(
        type_err.contains("app.rs") && type_err.contains("f64"),
        "expected type mismatch naming app.rs and f64: {type_err}"
    );

    let still = view.replace("  resource greeting = greeting() as shape string\n", "");
    let still = still.replace("text greeting", "text \"Still\"");
    write("app.contract", &still);
    runner.reload(&mut inputs).unwrap();
    let library = |runner: &MacosRunner| {
        let bundle = runner.current_bundle.as_ref().unwrap();
        bundle.join(app_code::BUNDLED).exists()
    };
    fs::remove_file(app.path().join("app.rs")).unwrap();
    runner.reload(&mut inputs).unwrap();
    assert!(!library(&runner));
    write("app.rs", &code("\"third\""));
    runner.reload(&mut inputs).unwrap();
    assert!(library(&runner));
}

#[test]
fn ios_names_the_other_booted_simulators() {
    let sim = |name: &str, state: &str| HumanSimulator {
        udid: format!("{name}-id"),
        name: name.into(),
        runtime: "SimRuntime.iOS-18-0".into(),
        state: state.into(),
        device_type: "iPhone".into(),
    };
    let all = [sim("A", "Booted"), sim("B", "Booted"), sim("C", "Shutdown")];
    assert_eq!(
        simulators::also_booted(&all[0], &all).unwrap(),
        "exact dev (iOS): chose A (iOS 18.0, A-id). To use another booted Simulator, pass `--sim <udid|name>`.\n  - B (iOS 18.0, B-id)"
    );
    assert_eq!(
        simulators::also_booted(&all[0], &[sim("A", "Booted"), sim("C", "Shutdown")]),
        None
    );
}

/// The prebuilt host has no sound at all, and an app of its own plays one without controls.
#[cfg(target_os = "macos")]
#[test]
fn ios_refuses_audio_controls_as_the_check_does() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| fs::write(dir.path().join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"org.example.radio","name":"Radio"}}"#,
    );
    write(
        "app.contract",
        "component App:\n  view:\n    audio \"assets/a.mp3\" controls=true\n",
    );
    fs::create_dir(dir.path().join("assets")).unwrap();
    write("assets/a.mp3", "sound");
    let findings = |line: &str| {
        let argv: Vec<_> = line.split(' ').map(String::from).collect();
        let (op, request) = crate::parse::parse(&crate::grammar(), &argv, dir.path()).unwrap();
        let messages = (op.handler)(&request)
            .findings
            .into_iter()
            .map(|f| f.message);
        messages.collect::<Vec<_>>()
    };
    let refused = findings("dev ios --once");
    assert!(
        refused.iter().any(|m| m.contains("without controls")),
        "{refused:?}"
    );
    assert_eq!(refused, findings("check ios"));
}

#[test]
fn ios_follows_the_drawers_current_path_dependencies() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let data = app.join("data");
    let sibling = temp.path().join("palette");
    for dir in [&data, &sibling] {
        fs::create_dir_all(dir.join("src")).unwrap();
    }
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.colors","name":"Colors"}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  view:\n    canvas surface=rectangle(2) width=12 height=12\n",
    )
    .unwrap();
    fs::write(
        sibling.join("Cargo.toml"),
        "[package]\nname='palette'\nversion='0.1.0'\n",
    )
    .unwrap();
    let color = sibling.join("src/lib.rs");
    fs::write(&color, "pub const COLOR:u32=1;").unwrap();
    let manifest = "[package]\nname='drawing'\nversion='0.1.0'\n[workspace]\n[package.metadata.exact]\ndata-source='Drawing'\n";
    fs::write(
        data.join("Cargo.toml"),
        format!("{manifest}[dependencies]\npalette={{path='../../palette'}}\n"),
    )
    .unwrap();
    fs::write(data.join("src/lib.rs"), "pub use palette::COLOR;").unwrap();
    let mut watch = InputWatch::new(&app);
    let mut ios = IosRunner::new(app.clone());
    watch.opens(Some("ios"));
    watch.rebuild(true, |inputs| ios::observe(inputs, &mut ios));
    let mut poll = || {
        let mut builds = 0;
        watch.rebuild(false, |inputs| {
            builds += 1;
            ios::observe(inputs, &mut ios);
        });
        builds
    };
    assert_eq!(poll(), 0);
    fs::write(&color, "pub const COLOR:u32=2;").unwrap();
    assert_eq!(poll(), 1);
    fs::write(data.join("Cargo.toml"), manifest).unwrap();
    fs::write(data.join("src/lib.rs"), "pub const COLOR:u32=3;").unwrap();
    assert_eq!(poll(), 1);
    fs::write(color, "pub const COLOR:u32=4;").unwrap();
    assert_eq!(poll(), 0);
}

#[test]
fn a_web_refresh_keeps_the_missing_ios_override_under_observation() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().canonicalize().unwrap();
    fs::create_dir(app.join(".parts")).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.caption","name":"Caption"}}"#,
    )
    .unwrap();
    fs::write(app.join("app.contract"),"use { Caption } from \"./.parts/label.contract\" by platform\ncomponent App:\n  view:\n    Caption()\n").unwrap();
    let caption = "component Caption:\n  view:\n    text \"Base\"\n";
    fs::write(app.join(".parts/label.contract"), caption).unwrap();
    let mut inputs = InputWatch::new(&app);
    let mut ios = IosRunner::new(app.clone());
    let mut refresh = |inputs: &mut InputWatch| {
        ios::observe(inputs, &mut ios);
        inputs.observe(SourceTarget::Web, vec![], true);
    };
    inputs.rebuild(true, &mut refresh);
    let path = app.join(".parts/label.ios.contract");
    for add in [true, false] {
        if add {
            fs::write(&path, caption.replace("Base", "Native")).unwrap();
        } else {
            fs::remove_file(&path).unwrap();
        }
        let mut rebuilt = false;
        inputs.rebuild(false, |inputs| {
            rebuilt = true;
            refresh(inputs);
        });
        assert!(rebuilt, "adding override = {add}");
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "links a standalone app with the Simulator SDK"]
fn a_standalone_link_compares_swift_settings_across_label_edits() {
    const INSIDE: &str = "EXACT_TEST_SWIFT_SETTINGS";
    if std::env::var_os(INSIDE).is_none() {
        let test = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--nocapture", "--exact"])
            .arg(thread::current().name().unwrap())
            .env(INSIDE, "1")
            .output()
            .unwrap();
        let log = String::from_utf8(test.stderr).unwrap();
        assert!(test.status.success(), "{log}");
        let builds = log
            .lines()
            .filter_map(|line| line.strip_prefix("exact (iOS): "))
            .collect::<Vec<_>>();
        assert_eq!(
            builds,
            [
                "linking the app: no earlier link to keep",
                "the app keeps its linked executable",
                "linking the app: Swift package manifest changed",
                "linking the app: @exact/clipboard uses C headers outside the Swift snapshot",
            ],
            "{log}"
        );
        return;
    }
    let app = meter();
    let dir = app.path();
    let provider = dir.join("modules/meter/ios/Meter.swift");
    let kit = provider.parent().unwrap().join("SDK/MeterKit");
    fs::create_dir_all(kit.join("Sources/MeterKit")).unwrap();
    let setting = |flag| {
        fs::write(
            kit.join("Package.swift"),
            format!(
                r#"// swift-tools-version: 6.0
import PackageDescription
let package = Package(name: "MeterKit",
  products: [.library(name: "MeterKit", targets: ["MeterKit"])],
  targets: [.target(name: "MeterKit", swiftSettings: [.define("{flag}")])])
"#
            ),
        )
        .unwrap();
    };
    setting("FIRST");
    fs::write(
        kit.join("Sources/MeterKit/Reading.swift"),
        "#if FIRST\npublic let reading = 1\n#else\npublic let reading = 2\n#endif\n",
    )
    .unwrap();
    let swift = fs::read_to_string(&provider)
        .unwrap()
        .replace("\"ready\"", "String(reading)");
    fs::write(&provider, format!("import MeterKit\n{swift}")).unwrap();
    let out = tempfile::tempdir().unwrap();
    let snapshot = out.path().join("swift-snapshot");
    fs::create_dir(&snapshot).unwrap();
    fs::write(snapshot.join("Old.swift"), "invalid").unwrap();
    let database = dir.join(".exact/build/ios/work/ExactEditor/compile_commands.json");
    let authored = provider.canonicalize().unwrap();
    let link = || {
        let product = exact_apple_tool::build::actor::link_interactive(dir, out.path()).unwrap();
        assert!(ios::edit_key(&product.bundle, false).is_some());
        assert!(!snapshot.exists());
        let commands = fs::read_to_string(&database).unwrap();
        assert!(!commands.contains("swift-snapshot"), "{commands}");
        let entries: Vec<Value> = serde_json::from_str(&commands).unwrap();
        assert!(
            entries.iter().any(|e| e["file"] == json!(authored)),
            "{commands}"
        );
    };
    link();
    let entry = dir.join("app.contract");
    let source = fs::read_to_string(&entry).unwrap();
    fs::write(&entry, source.replace("\"Read\"", "\"Read again\"")).unwrap();
    link();
    setting("SECOND");
    link();

    let manifest = dir.join("app.json");
    let mut app: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    app["packages"] = json!(["local/meter", "@exact/clipboard"]);
    app["grants"] = json!(["clipboard.write"]);
    fs::write(manifest, app.to_string()).unwrap();
    let copy = source
        .replace(
            "  action start:",
            "  mutation copied as shape string\n  action start:",
        )
        .replace(
            "    send answer",
            "    send copied = writeHtml(html=\"<b>Read</b>\")\n    send answer",
        );
    fs::write(
        entry,
        format!("use writeHtml from \"@exact/clipboard\"\n{copy}"),
    )
    .unwrap();
    link();
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "installs Hello on the Simulator named by EXACT_SIM"]
fn ios_literal_save_keeps_the_process_and_a_new_tree_needs_a_key_or_a_new_launch() {
    let sim = std::env::var("EXACT_SIM").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"org.example.livesave","name":"Live Save"}}"#,
    )
    .unwrap();
    let hello = include_str!("../../../../apps/hello/app.contract");
    fs::write(&entry, hello).unwrap();
    let mut ios = IosRunner::new(dir.path().to_owned());
    let host = ios.choose(Some(&sim), false, None).unwrap();
    ios.stamp_and_launch(host).unwrap();
    let pid = ios.launched_pid.unwrap();
    let original = ios.running.clone().unwrap();
    let changed = hello.replace("Hello world", "Hello again");
    fs::write(&entry, &changed).unwrap();
    ios.reload(None).unwrap();
    assert_eq!(ios.launched_pid, Some(pid));
    let saved = ios.running.clone().unwrap();
    assert_ne!(original, saved);
    let tree = changed.replace("    text", "    column:\n      text");
    fs::write(&entry, &tree).unwrap();
    ios.keys = true;
    assert!(ios
        .reload(None)
        .unwrap_err()
        .to_string()
        .contains("rebuild"));
    assert_eq!(ios.running.as_ref(), Some(&saved));
    fs::write(&entry, hello).unwrap();
    ios.reload(None).unwrap();
    assert_eq!(ios.running.as_ref(), Some(&original));
    assert_eq!(ios.launched_pid, Some(pid));
    assert!(pid_alive(pid));

    // Without a terminal nobody can press a key, so the save opens the app again.
    ios.keys = false;
    fs::write(&entry, tree).unwrap();
    ios.reload(None).unwrap();
    assert!(ios
        .launched_pid
        .is_some_and(|new| new != pid && pid_alive(new)));
    assert_ne!(ios.running.as_ref(), Some(&original));
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires a disposable EXACT_SIM, EXACT_DEV_EMIT_IOS=on-demand and a free loopback EXACT_IOS_LIVE_SERVER origin"]
fn linked_simulator_follows_http_revisions() {
    let origin = std::env::var("EXACT_IOS_LIVE_SERVER").unwrap();
    assert_eq!(Resident::live_server(true, false), None);
    assert_eq!(Resident::live_server(false, true), None);
    let port = url::Url::parse(&origin).unwrap().port().unwrap();
    let sim = std::env::var("EXACT_SIM").unwrap();
    for standalone in [true, false] {
        let app = tempfile::tempdir().unwrap();
        let dir = app.path();
        let module = dir.join("modules/meter");
        fs::create_dir_all(module.join("ios")).unwrap();
        fs::write(
            dir.join("app.json"),
            r#"{"app":{"id":"org.example.live","name":"Live"},"packages":["local/meter"]}"#,
        )
        .unwrap();
        fs::write(
            module.join("module.contract"),
            "module:\n  view meter-label:\n    prop caption: string\n",
        )
        .unwrap();
        let provider = module.join("ios/Meter.swift");
        let output = tempfile::tempdir().unwrap();
        let shown = output.path().join("label");
        let swift = r#"import ExactAppModules
import UIKit
final class MeterModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Label.tag: Label.factory { _, events in Label(events: events) }]
  }
}
private final class VisibleLabel: UILabel {
  override func didMoveToWindow() {
    super.didMoveToWindow()
    record()
  }
  func record() {
    if window != nil, let text {
      try! text.write(toFile: "OUTPUT", atomically: true, encoding: .utf8)
    }
  }
}
private final class Label: LocalMeter_MeterLabel {
  let label = VisibleLabel()
  override var view: UIView { label }
  override func update(_ props: Props) {
    label.text = props.caption
    label.record()
  }
}
"#
        .replace("OUTPUT", shown.to_str().unwrap());
        fs::write(&provider, &swift).unwrap();
        let entry = dir.join("app.contract");
        let source = r#"use Display from "./display.contract" by platform
routes nav:
  home "/" Home:
    sheet "/detail" modal Sheet
component App:
  view:
    main width="100%" height="100%":
      outlet
component Home(visitId: string):
  view:
    Display(value="Home")
component Sheet(visitId: string):
  resource word = words() as shape string
  view:
    Display(value=`${word}: label`)
"#;
        fs::write(&entry, source).unwrap();
        fs::write(
            dir.join("display.contract"),
            "component Display(value: string):\n  view:\n    text value\n",
        )
        .unwrap();
        let style = if standalone {
            " text-wrap-style=\"balance\""
        } else {
            ""
        };
        fs::write(
            dir.join("display.ios.contract"),
            format!(
                r##"use meter-label from "local/meter"
component Display(value: string):
  view:
    column background-color="#eeeeee":
      text value{style}
      meter-label(caption=value, height=48)
"##
            ),
        )
        .unwrap();
        let script = dir.join("app.ts");
        fs::write(&script, "export const words = (): string => \"first\";").unwrap();
        let mut server = DevServer::bind(dir.into(), Some(port), false, false).unwrap();
        let mut runner = IosRunner::new(dir.into());
        let host = runner.choose(Some(&sim), false, None).unwrap();
        assert_eq!(
            matches!(host, Some(InteractiveHost::Standalone(_))),
            standalone
        );
        runner.stamp_and_launch(host).unwrap();
        // Open a non-default URL without the confirmation alert from simctl openurl.
        let id = ios::bundle_id(dir, &runner.preflight(io::sink()).unwrap()).unwrap();
        let approval = runner.listener.as_ref().unwrap().path().join("live.json");
        runner.launched_pid = interactive::relaunch_with_edits(
            runner.active_sim.as_ref().unwrap(),
            &id,
            "exact3:///detail",
            Some(&approval),
        )
        .unwrap();
        let pid = runner.launched_pid.unwrap();
        let mut inputs = InputWatch::new(dir);
        let mut save = |runner: &mut IosRunner, expected: &str, refused: Option<&str>| {
            let pid = runner.launched_pid.unwrap();
            let build = server.rebuild();
            assert!(build.passed, "{}", build.summary);
            runner.reload(None).unwrap();
            assert_eq!(runner.launched_pid, Some(pid));
            let start = Instant::now();
            let mut reported = false;
            while !reported || fs::read_to_string(&shown).ok().as_deref() != Some(expected) {
                if let Some(report) = runner.report_live() {
                    assert_eq!(report.refused.as_ref(), refused.map(|_| &build.revision));
                    assert_eq!(
                        report.applied.as_deref(),
                        Some(refused.unwrap_or(&build.revision))
                    );
                    reported = true;
                }
                assert!(
                    pid_alive(pid) && start.elapsed() < Duration::from_secs(60),
                    "waiting for {expected}, saw {:?}",
                    fs::read_to_string(&shown)
                );
                server.collect_ios(&mut inputs);
                server.advance_ios(true);
                thread::sleep(Duration::from_millis(50));
            }
            build.revision
        };
        save(&mut runner, "first: label", None);
        let wait_detail = |expected| {
            let start = Instant::now();
            loop {
                let label = fs::read_to_string(&shown).unwrap_or_default();
                if label == expected {
                    break;
                }
                assert!(
                    start.elapsed() < Duration::from_secs(20),
                    "expected {expected} at /detail, saw {label}"
                );
                thread::sleep(Duration::from_millis(50));
            }
        };
        fs::write(&entry, source.replace(": label", ": changed")).unwrap();
        save(&mut runner, "first: changed", None);
        let changed = "export const words = (): string => JSON.stringify(2).normalize();";
        fs::write(&script, changed).unwrap();
        let current = save(&mut runner, "2: changed", None);
        // The candidate compiles, but it cannot open the page on screen.
        fs::write(&entry, source.replace("/detail", "/other")).unwrap();
        save(&mut runner, "2: changed", Some(&current));
        fs::write(&entry, source.replace(": label", ": changed")).unwrap();
        save(&mut runner, "2: changed", None);
        fs::write(&script, "export const words = (").unwrap();
        assert!(runner.reload(None).is_err());
        assert!(pid_alive(pid));
        assert_eq!(fs::read_to_string(&shown).unwrap(), "2: changed");
        fs::write(&script, changed).unwrap();
        fs::write(
            provider,
            swift.replace("= props.caption", "= props.caption.uppercased()"),
        )
        .unwrap();
        runner.reload(None).unwrap();
        assert_ne!(runner.launched_pid, Some(pid));
        wait_detail("2: CHANGED");
        assert_eq!(
            ios::saved_url(runner.listener.as_ref().unwrap().path()).as_deref(),
            Some("exact3:///detail")
        );
        fs::write(&shown, "").unwrap();
        let installed = runner.launched_pid;
        let relaunched = exact_apple_tool::simulator::simctl(&[
            "launch",
            "--terminate-running-process",
            &sim,
            &id,
        ])
        .unwrap();
        wait_detail("2: CHANGED");
        let start = Instant::now();
        while runner.launched_pid == installed {
            runner.report_live();
            assert!(
                start.elapsed() < Duration::from_secs(25),
                "external launch did not reconnect"
            );
            thread::sleep(Duration::from_millis(50));
        }
        assert!(relaunched
            .trim()
            .ends_with(&runner.launched_pid.unwrap().to_string()));
        if !standalone {
            let compile_framework = module_link::with_countdown(dir, &module);
            compile_framework(1);
            assert!(matches!(
                runner.preflight(io::sink()).unwrap(),
                InteractiveHost::Modules
            ));
            let old = runner.launched_pid;
            runner.reload(None).unwrap();
            let linked = runner.launched_pid;
            assert_ne!(linked, old);
            assert!(runner.edit_key.is_some());
            fs::write(&entry, source).unwrap();
            save(&mut runner, "2: LABEL", None);
            compile_framework(2);
            runner.reload(None).unwrap();
            assert_ne!(runner.launched_pid, linked);
        }
        exact_apple_tool::simulator::simctl(&["uninstall", &sim, &id]).unwrap();
    }
}
