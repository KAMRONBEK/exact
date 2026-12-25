use exact_op::Verdict;
use std::fs;

/// The TypeScript build itself admits the import and its grant.
#[cfg(unix)]
#[test]
fn a_fixture_answers_a_request_that_typescript_makes() {
    let tmp = tempfile::tempdir().unwrap();
    let write = |path: &str, text: &str| fs::write(tmp.path().join(path), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.answered","name":"Answered"}}"#,
    );
    write(
        "app.contract",
        r#"component App:
  mutation reply as shape string
  action start:
    send reply = load()
  view:
    column:
      button("Load", press=start, testId="load")
"#,
    );
    write(
        "app.ts",
        r#"import { fetch } from "exact:http"
export const grants = "net.fetch https://api.example.test"
export async function load(): Promise<string> {
  const item = JSON.parse(await fetch("https://api.example.test/item")) as { title: string }
  return item.title
}
"#,
    );
    write(
        "app.test.contract",
        r#"test "answers a request from app.ts":
  answer fetch "https://api.example.test/item" with 200 {"title":"Tea"}
  tap "load"
  clock data
  expect fetch "https://api.example.test/item" times == 1
  expect state reply == "Tea"
  expect no failures
"#,
    );
    let result = exact_cli::run(&["test".into()], tmp.path());
    if exact_js_ts_build::Tools::resolve().is_err() {
        assert!(result.findings[0].message.contains("EXACT_TS_TOOLS_DIR"));
        return;
    }
    assert_eq!(
        result.result["tests"][0]["failures"],
        serde_json::json!([]),
        "{:?}",
        result.findings
    );
}

#[cfg(unix)]
#[test]
fn hostless_answers_resume_typescript_at_each_local_call() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let write = |path: &str, text: &str| fs::write(app.join(path), text).unwrap();
    fs::create_dir_all(app.join("modules/label")).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.label","name":"Label"},"packages":["local/label"]}"#,
    );
    write(
        "modules/label/module.contract",
        "module:\n  async read() -> string\n  async other() -> string\n",
    );
    write(
        "app.contract",
        r#"component App:
  mutation reply as shape string
  action start:
    send reply = load("read")
  action caught:
    send reply = load("caught")
  action race:
    send reply = load("race")
  action floating:
    send reply = load("floating")
  view:
    column:
      button("Read", press=start, testId="start")
      button("Catch", press=caught, testId="caught")
      button("Race", press=race, testId="race")
      button("Float", press=floating, testId="floating")
"#,
    );
    write(
        "app.ts",
        r#"import { read as label, other } from "local/label"
export async function load(mode: string): Promise<string> {
  if (mode === "caught") {
    try {
      await Promise.all([label(), label()])
      return "unexpected"
    } catch (error) {
      return (error as { code?: string }).code ?? "caught"
    }
  }
  if (mode === "race") return await Promise.race([label(), other()])
  const first = await label()
  if (mode === "floating") {
    void Promise.resolve().then(() => other())
    return first
  }
  return first + ":" + (await Promise.all([label(), label()])).join("")
}
"#,
    );
    write(
        "app.test.contract",
        r#"test "read":
  answer call "read" with "A"
  tap "start"
  clock data
  expect state reply == "A:AA"
  answer call "read" with "B"
  tap "start"
  clock data
  expect state reply == "B:BB"
  expect no failures
test "rejection":
  fail call "read" as unavailable times 1
  tap "start"
  clock data
  expect refusal "reply"
test "no answer":
  tap "start"
  clock data
test "caught rejection":
  fail call "read" as unavailable times 1
  tap "caught"
  clock data
  expect state reply == "caught"
  fail call "read" as error "clipboard_busy" times 2
  tap "caught"
  clock data
  expect state reply == "clipboard_busy"
test "race loser":
  answer call "read" with "first"
  tap "race"
  clock data
  expect state reply == "first"
test "floating call":
  answer call "read" with "first"
  tap "floating"
  clock data
  expect state reply == "first"
test "answered floating call":
  answer call "read" with "first"
  fail call "other" as unavailable times 1
  tap "floating"
  clock data
  expect state reply == "first"
  expect no failures
"#,
    );
    let result = exact_cli::run(&["test".into()], app);
    if exact_js_ts_build::Tools::resolve().is_err() {
        assert!(result.findings[0].message.contains("EXACT_TS_TOOLS_DIR"));
        return;
    }
    let tests = &result.result["tests"];
    assert_eq!(tests[0]["failures"], serde_json::json!([]), "{tests}");
    assert_eq!(tests[0]["carrier_asks"], 2);
    assert_eq!(tests[1]["failures"], serde_json::json!([]), "{tests}");
    assert_eq!(tests[6]["failures"], serde_json::json!([]), "{tests}");
    for (index, name) in [(2, "read"), (3, "read"), (4, "other"), (5, "other")] {
        let error = format!("No double for {name:?}. Add an answer call or fail call step.");
        assert_eq!(
            tests[index]["failures"],
            serde_json::json!([error]),
            "{tests}"
        );
    }
}

#[test]
fn typescript_can_leave_out_an_option_of_a_standard_package() {
    let tmp = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| fs::write(tmp.path().join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"example.tea","name":"Tea"},"packages":["@exact/notifications"],"grants":["notifications.deliver"]}"#,
    );
    write(
        "app.ts",
        r#"import { scheduleLocal } from "@exact/notifications"
export async function remind(): Promise<string> {
  await scheduleLocal({ id: "a", title: "Tea" })
  return "set"
}
"#,
    );
    write(
        "app.contract",
        r#"component App:
  mutation reminder as shape string
  action note:
    send reminder = remind()
  view:
    column:
      button "Remind me" press=note testId="note"
      text (match reminder { case some(r) => r, case none => "none" }) testId="reminder"
"#,
    );
    write(
        "app.test.contract",
        r#"test "reminded":
  answer call "scheduleLocal" with null
  tap "note"
  expect text "reminder" == "set"
"#,
    );
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let result = exact_cli::run(&["test".into()], tmp.path());
    assert_eq!(result.verdict, Verdict::Pass, "{:?}", result.findings);
}

#[test]
fn typescript_calls_a_standard_package_with_a_test_answer() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let write = |name: &str, text: &str| fs::write(app.join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"example.near","name":"Near"},"packages":["@exact/location"],"grants":["geolocation"],
"apple":{"permissions":{"NSLocationWhenInUseUsageDescription":"Shows what is near you."}},
"permissions":{"android.permission.ACCESS_COARSE_LOCATION":"Shows what is near you."}}"#,
    );
    write(
        "app.ts",
        r#"import { getCurrentPosition, type GeolocationResult } from "@exact/location"
export async function near(label: string): Promise<{ text: string }> {
  const place: GeolocationResult = await getCurrentPosition()
  return { text: place.coords !== undefined ? `${label} ${place.coords.latitude}` : place.status }
}
"#,
    );
    write(
        "app.contract",
        r#"type Found = { text: string }
component App:
  mutation place as shape Found
  action find:
    send place = near("Near")
  view:
    column:
      button "Find me" press=find testId="find"
      text (match place { case some(p) => p.text, case none => "waiting" }) testId="place"
"#,
    );
    write(
        "app.test.contract",
        r#"test "located":
  answer call "getCurrentPosition" with {"status":"located","coords":{"latitude":37.5,"longitude":-122.25,"accuracy":80}}
  tap "find"
  expect text "place" == "Near 37.5"
test "refused":
  answer call "getCurrentPosition" with {"status":"denied","coords":null}
  tap "find"
  expect text "place" == "denied"
test "unanswered":
  tap "find"
"#,
    );
    let result = exact_cli::run(&["test".into()], app);
    if exact_js_ts_build::Tools::resolve().is_err() {
        assert!(result.findings[0].message.contains("EXACT_TS_TOOLS_DIR"));
        return;
    }
    let tests = &result.result["tests"];
    for index in [0, 1] {
        assert_eq!(tests[index]["failures"], serde_json::json!([]), "{tests}");
    }
    assert_eq!(
        tests[2]["failures"],
        serde_json::json!([
            "No double for \"getCurrentPosition\". Add an answer call or fail call step."
        ]),
        "{tests}"
    );
    for host in ["web", "ios", "android"] {
        let args = ["check".into(), host.into(), "app.contract".into()];
        let checked = exact_cli::run(&args, app);
        assert_eq!(
            checked.verdict,
            Verdict::Pass,
            "{host}: {:?}",
            checked.findings
        );
    }
}

#[test]
fn local_module_starter_preserves_the_manifest_and_refuses_overwrites() {
    for packages in [
        r#"["@exact/clipboard"]"#,
        r#"{"@exact/clipboard":{}}"#,
        "null",
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path();
        let manifest = app.join("app.json");
        fs::write(
            &manifest,
            format!(r#"{{"name":"Shop","packages":{packages}}}"#),
        )
        .unwrap();
        let run = |slug: &str| exact_cli::run(&["module".into(), "new".into(), slug.into()], app);
        assert_ne!(run("../outside").verdict, Verdict::Pass);
        let result = run("barcode");
        assert_eq!(result.verdict, Verdict::Pass, "{:?}", result.findings);
        let saved = fs::read_to_string(&manifest).unwrap();
        assert!(saved.contains("local/barcode") && saved.contains("Shop"));
        assert!(packages == "null" || saved.contains("@exact/clipboard"));
        for expected in [
            "module.contract",
            "web/index.mjs",
            "ios/Barcode.swift",
            "macos/Barcode.swift",
            "android/Barcode.kt",
        ] {
            assert!(app.join("modules/barcode").join(expected).is_file());
        }
        let file = app.join("modules/barcode/module.contract");
        fs::write(&file, "authored").unwrap();
        assert_ne!(run("barcode").verdict, Verdict::Pass);
        assert_eq!(fs::read_to_string(&file).unwrap(), "authored");
        assert_eq!(fs::read_to_string(&manifest).unwrap(), saved);
    }
}

/// Each module made while others are being made is in the manifest, and a refused
/// one leaves nothing behind.
#[test]
fn modules_created_at_once_are_listed_or_rolled_back() {
    for _ in 0..8 {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path();
        fs::write(app.join("app.json"), r#"{"name":"Shop"}"#).unwrap();
        let slugs = ["barcode", "ledger", "meter", "probe"];
        let made = std::thread::scope(|scope| {
            let run = |slug: &'static str| {
                scope.spawn(move || {
                    exact_cli::run(&["module".into(), "new".into(), slug.into()], app).verdict
                })
            };
            slugs.map(run).map(|thread| thread.join().unwrap())
        });
        assert!(made.contains(&Verdict::Pass));
        let saved = fs::read_to_string(app.join("app.json")).unwrap();
        for (slug, verdict) in slugs.into_iter().zip(made) {
            let made = verdict == Verdict::Pass;
            assert_eq!(saved.contains(&format!("local/{slug}")), made, "{saved}");
            assert_eq!(app.join("modules").join(slug).exists(), made, "{slug}");
        }
    }
}

#[test]
fn seeded_local_push_requirement_is_refused_at_its_declaration() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let file = "modules/probe/module.contract";
    let write = |path: &str, text: &str| fs::write(app.join(path), text).unwrap();
    for source in ["ios/Probe.swift", "macos/Probe.swift", "android/Probe.kt"] {
        let path = app.join("modules/probe").join(source);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    }
    let view = "  view probe-view:\n    prop title: string = \"APNs\"\n";
    let requirement = "requires notifications.push";
    let declaration = format!("module:\n  // Registration\n  {requirement}\n{view}");
    let run = |args: &[&str]| {
        exact_cli::run(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>(), app)
    };
    let local = r#"use probe-view from "local/probe"
component App:
  view:
    probe-view(width=350, height=140)
"#;
    let mixed = r#"use probe-view from "local/probe"
use PushSubscription, subscribePush from "@exact/notifications"
component App:
  mutation token as shape PushSubscription
  action enable:
    send token = subscribePush()
  view:
    column:
      probe-view(width=350, height=140)
      button "Enable" press=enable
"#;
    let both = ["local/probe", "@exact/notifications"];
    for (source, packages, hosts) in [
        (local, &both[..1], &["ios", "macos", "android"][..]),
        (mixed, &both[..], &["ios"]),
    ] {
        write("app.contract", source);
        let manifest = serde_json::json!({
            "name":"Probe", "app":{"name":"Probe","id":"com.example.probe"},
            "packages":packages, "grants":["notifications.push"]
        });
        write("app.json", &manifest.to_string());
        for host in hosts {
            write(file, &declaration);
            let errors = contract::preflight(app, Some(host)).unwrap_err();
            assert_eq!(errors.len(), 1);
            assert!(errors[0].file.ends_with(file));
            let expected = errors[0].to_json();
            assert_eq!(expected["line"], 3);
            assert_eq!(expected["col"], 3);
            let commands: &[&[&str]] = &[
                &["check", host],
                &["check", host, "--strict"],
                &["module", "inspect", host],
                &["build", host, "--plan"],
            ];
            for args in commands {
                let result = run(args);
                assert_eq!(result.exit_code, 1, "{args:?}: {:?}", result.findings);
                let [finding] = result.findings.as_slice() else {
                    panic!("{args:?}: {:?}", result.findings);
                };
                assert_eq!(finding.id, "check.finding");
                assert_eq!(finding.actual, Some(format!("[{}]", errors[0].code)));
                assert!(finding.message.contains(&errors[0].remedy));
                assert!(finding
                    .message
                    .contains("app-owned modules are deferred to 1.0"));
                assert!(finding.message.contains("@exact/notifications"));
                assert!(finding.message.contains("subscribePush()"));
                let range = finding.range.as_ref().unwrap();
                assert_eq!(range.file, file);
                assert_eq!((range.line, range.column), (3, 3));
                assert_eq!(&declaration[range.start..range.end], requirement);
            }
            write(file, &format!("module:\n{view}"));
            contract::preflight(app, Some(host)).unwrap();
            for args in commands {
                let result = run(args);
                assert_eq!(
                    result.verdict,
                    Verdict::Pass,
                    "{args:?}: {:?}",
                    result.findings
                );
            }
        }
    }
    // Listing a provider without selecting it leaves standard registration available.
    write(file, &declaration);
    write(
        "app.contract",
        &mixed
            .lines()
            .filter(|line| !line.contains("probe-view"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    assert_eq!(run(&["check", "ios"]).verdict, Verdict::Pass);

    // An approved Android manifest entry for local reminders is independent of push.
    write("app.contract", local);
    write(file, &format!("module:\n{view}"));
    write(
        "modules/probe/android/AndroidManifest.xml",
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android">
            <uses-permission android:name="android.permission.POST_NOTIFICATIONS"/>
        </manifest>"#,
    );
    write(
        "app.json",
        r#"{"app":{"name":"Probe","id":"com.example.probe"},"packages":["local/probe"],
            "android":{"permissions":["android.permission.POST_NOTIFICATIONS"]}}"#,
    );
    for host in ["ios", "macos", "android"] {
        contract::preflight(app, Some(host)).unwrap();
        assert_eq!(run(&["check", host, "--strict"]).verdict, Verdict::Pass);
        assert_eq!(run(&["module", "inspect", host]).verdict, Verdict::Pass);
    }
}

#[test]
fn inspect_shows_background_audio_only_when_requested() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let run = |args: &[&str]| {
        exact_cli::run(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>(), app)
    };
    let manifest = app.join("app.json");
    fs::write(
        &manifest,
        r#"{"app":{"id":"org.example.alarm","name":"Alarm"},"link":["local/alarm"]}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  view:\n    text \"Alarm\"\n",
    )
    .unwrap();
    assert_eq!(run(&["module", "new", "alarm"]).verdict, Verdict::Pass);
    let inspect = || run(&["module", "inspect", "ios"]);
    let plain = inspect();
    assert_eq!(plain.verdict, Verdict::Pass, "{:?}", plain.findings);
    assert!(!plain.text.contains("UIBackgroundModes"));
    let mut config: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    config["host"] = serde_json::json!({"ios":{"backgroundModes":["audio"]}});
    fs::write(manifest, config.to_string()).unwrap();
    let audio = inspect();
    assert_eq!(audio.result["surface"]["background_audio"], true);
    assert!(audio.text.contains("UIBackgroundModes includes audio"));
}

#[test]
fn push_checks_signed_package_siblings_and_refuses_changed_provider_code() {
    use exact_module_schema::{local, Target};
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"app.shop","name":"Shop"}}"#,
    )
    .unwrap();
    let run = |args: &[&str]| {
        exact_cli::run(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>(), app)
    };
    assert_eq!(run(&["module", "new", "barcode"]).verdict, Verdict::Pass);
    fs::write(
        app.join("modules/barcode/module.contract"),
        "module:\n  async read() -> string\n  async sibling() -> string\n",
    )
    .unwrap();
    let save = |op: &str, name: &str| {
        fs::write(app.join("app.contract"),format!("use {op} from \"local/barcode\"\ncomponent App:\n  mutation answer as shape string\n  action start:\n    send answer = {op}()\n  view:\n    button \"Start\" press=start\n")).unwrap();
        let plan = contract::compile_path(&app.join("app.contract")).unwrap();
        let receipt = local::release(app, &plan, Target::Ios).unwrap().unwrap();
        fs::write(app.join(name), receipt).unwrap();
    };
    let command = [
        "push",
        "--check",
        "--recovery",
        "linked.json",
        "--candidate",
        "candidate.json",
    ];
    save("read", "linked.json");
    let inspect = ["module", "inspect", "ios", "--receipt", "candidate.json"];
    // An ambiguous web provider must not poison the selected native target.
    fs::write(
        app.join("modules/barcode/web/index.ts"),
        "export function read() {}",
    )
    .unwrap();
    assert_ne!(run(&["module", "inspect", "web"]).verdict, Verdict::Pass);
    let linked = run(&inspect);
    assert_eq!(linked.verdict, Verdict::Pass, "{:?}", linked.findings);
    assert_eq!(
        fs::read(app.join("candidate.json")).unwrap(),
        fs::read(app.join("linked.json")).unwrap()
    );
    assert_ne!(run(&inspect).verdict, Verdict::Pass);
    assert_ne!(
        run(&["module", "inspect", "windows"]).verdict,
        Verdict::Pass
    );
    save("sibling", "candidate.json");
    assert_eq!(run(&command).verdict, Verdict::Pass);
    fs::write(app.join("modules/barcode/ios/Barcode.swift"), "// changed").unwrap();
    save("sibling", "candidate.json");
    assert_ne!(run(&command).verdict, Verdict::Pass);
    fs::write(
        app.join("app.contract"),
        "component App:\n  view:\n    text \"Dropped\"\n",
    )
    .unwrap();
    fs::remove_file(app.join("candidate.json")).unwrap();
    assert_eq!(run(&inspect).verdict, Verdict::Pass);
    assert_eq!(run(&command).verdict, Verdict::Pass);
    assert_ne!(
        run(&["push", "--candidate", "candidate.json"]).verdict,
        Verdict::Pass
    );
}

#[test]
fn android_build_does_not_claim_a_release_without_an_apk() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.demo","name":"Demo"}}"#,
    )
    .unwrap();
    let run = |flags: &[&str]| {
        let mut args = vec!["build".into(), "android".into(), "--release".into()];
        args.extend(flags.iter().map(|s| s.to_string()));
        exact_cli::run(&args, app)
    };
    let plan = run(&["--plan"]);
    assert!(plan.artifacts.is_empty());
    assert!(!app.join(".exact/build/android").exists());
    // A plan can describe this host. No source exists for a real build.
    assert_ne!(run(&[]).verdict, Verdict::Pass);
    fs::write(
        app.join("app.contract"),
        "component App:\n  view:\n    text \"Hello\"\n",
    )
    .unwrap();
    assert_ne!(run(&["--unsigned"]).verdict, Verdict::Pass);
    assert_ne!(run(&["--profile", "play"]).verdict, Verdict::Pass);
}

#[test]
fn installed_starter_points_to_the_packaged_guide() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let guide = app.join("core").join("examples/modules/AUTHORING.md");
    fs::create_dir_all(guide.parent().unwrap()).unwrap();
    fs::write(&guide, "Guide").unwrap();
    fs::write(app.join("app.json"), r#"{"name":"Demo"}"#).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_exact"))
        .current_dir(app)
        .env("EXACT_TOOLCHAIN_ROOT", app.join("core"))
        .args(["module", "new", "badge"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains(guide.to_str().unwrap()));
}

#[cfg(unix)]
#[test]
fn hostless_walk_checks_the_rest_of_an_app_with_local_calls() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"name":"Meter","app":{"id":"example.meter","name":"Meter"}}"#,
    )
    .unwrap();
    let created = exact_cli::run(&["module".into(), "new".into(), "meter".into()], app);
    assert_eq!(created.verdict, Verdict::Pass);
    fs::write(
        app.join("app.contract"),
        r#"use read from "local/meter"
component App:
  mutation answer as shape string
  action readValue:
    send answer = read()
  view:
    button "Read" press=readValue
"#,
    )
    .unwrap();
    let request = exact_session::api::VerifyRequest {
        depth: Some(2),
        states: Some(30),
        ..Default::default()
    };
    let verdict = exact_session_verify::served(app, request, Default::default());
    let claim = |list: &str, fact: &str| {
        let claims = verdict.result[list]
            .as_array()
            .unwrap_or_else(|| panic!("no receipt: {:?}", verdict.findings));
        claims.iter().find(|c| c["fact"] == fact).unwrap().clone()
    };
    let calls = claim("properties", "native-calls");
    assert_eq!(calls["verdict"], "unknown", "{calls}");
    assert!(
        calls["obligation"].as_str().unwrap().contains("runs read"),
        "{calls}"
    );
    for fact in ["no-runtime-error", "termination", "urls", "controls"] {
        let checked = claim("claims", fact);
        assert_eq!(checked["verdict"], "held", "{checked}");
    }
}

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
        for name in ["recognizeText", "readBarcodes"] {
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
    let source = include_str!("../../modules/schema/src/local/install/maps/metro.contract");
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
fn inline_translation_preserves_the_sentence_and_refuses_other_hosts() {
    let reader = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../modules/packages/translation/tests/reader");
    let app = tempfile::tempdir().unwrap();
    for file in ["app.contract", "app.json", "app.test.contract"] {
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
            assert_eq!(receipt.surface.entries.len(), 3);
            assert!(receipt
                .surface
                .entries
                .iter()
                .all(|e| e.package_id == "@exact/translation"));
            assert!(!receipt.delivery_capabilities().is_empty());
        } else {
            assert_ne!(result.exit_code, 0);
            assert!(
                result
                    .findings
                    .iter()
                    .any(|f| f.message.contains("@exact/translation")
                        && f.message.contains("show the original text")),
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
    refused("ios");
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
    let page = include_str!("../../host/windows/app/tests/fixtures/shortcuts.contract");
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
        !passed && said.contains("cannot take stream arguments on macos"),
        "{said}"
    );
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
            if matches!(host, "ios" | "android" | "web") {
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
        include_str!("../../modules/schema/src/local/install/audio/practice.contract"),
    );
    check("audio");
    install(
        "midi",
        include_str!("../../modules/schema/src/local/install/midi/play-along.contract"),
    );
    for host in ["ios", "android", "web"] {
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
  answer call "transportTime" with {"take": 1, "timeMs": 0, "startClockMs": null}
  answer call "readMidi" with {"inputs": [{"id": "p", "name": "Piano", "connected": true}], "notes": [{"input": "p", "channel": 1, "note": 60, "velocity": 64, "down": true, "clockMs": 9812.25}], "missed": 0}
  tap "Play"
  tap "Open MIDI"
  clock +50
  answer call "readMidi" with {"inputs": [{"id": "p", "name": "Piano", "connected": false}], "notes": [], "missed": 0}
  expect tree missing "note-0"
  answer call "transportTime" with {"take": 1, "timeMs": 60, "startClockMs": 9300}
  clock +50
  expect text "note-0" == "Note 60 at 512 ms"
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
