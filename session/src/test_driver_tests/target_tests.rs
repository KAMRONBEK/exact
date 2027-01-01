//! `exact test --target`: one platform for `use … by platform` and `exactPage().platform`.
use super::*;

const APP: &str = r#"use { ExtLink } from "./links.contract" by platform
type Host = { platform: string }

component App:
  resource host = exactPage() as shape Host
  view:
    column:
      text host.platform testId="page-platform"
      if host.platform == "macos":
        text "arm" testId="macos-arm"
      text formatShortcut("Mod+K") testId="keys"
      ExtLink(url="https://example.com")
"#;
const SHARED: &str = r#"component ExtLink(url: string):
  view:
    text "shared" testId="impl"
"#;
const NATIVE: &str = r#"use { openBrowser, BrowserResult } from "{scope}/in-app-browser"

component ExtLink(url: string):
  mutation reply as shape BrowserResult
  derive closed = match reply { case some(r) => r.dismissed, case none => false }
  action go:
    send reply = openBrowser(url=url)
  view:
    column:
      button "macos-native" press=go testId="impl"
      if closed:
        text "closed" testId="closed"
"#;
const MACOS: &str = r#"test "macos":
  answer call "openBrowser" with {"dismissed":true}
  expect text "page-platform" == "macos"
  expect text "impl" == "macos-native"
  expect tree has "macos-arm"
  expect text "keys" == "⌘K"
  tap "impl"
  expect text "closed" == "closed"
"#;
const WEB: &str = r#"test "web":
  expect text "page-platform" == "web"
  expect text "impl" == "shared"
  expect tree missing "macos-arm"
  expect text "keys" == "Ctrl+K"
"#;

fn app(tests: &str, more: &[(&str, &str)]) -> Dir {
    let dir = Dir::fresh().unwrap();
    let manifest = r#"{"app":{"id":"example.testplat","name":"TestPlat"},"packages":["{scope}/in-app-browser"]}"#;
    let files = [
        ("app.json", manifest),
        ("app.contract", APP),
        ("links.contract", SHARED),
        ("links.macos.contract", NATIVE),
        ("app.test.contract", tests),
    ];
    for (name, text) in files.iter().chain(more) {
        std::fs::write(dir.0.join(name), text.replace("{scope}", "@exact")).unwrap();
    }
    dir
}

fn on(dir: &Dir, host: Option<&'static str>, targets: &[&str]) -> exact_op::Outcome {
    let targets = targets.iter().map(ToString::to_string).collect();
    let mut request = request(&dir.0, "app.test.contract");
    request.host = host;
    request.args = [("target", Some(exact_op::Arg::Strings(targets)))].into();
    crate::cli::authored_test(&request)
}

fn failed(outcome: &exact_op::Outcome) -> Vec<String> {
    assert!(!outcome.result.is_null(), "{:?}", outcome.findings);
    failures(outcome).into_iter().flat_map(|(_, f)| f).collect()
}

#[test]
fn a_target_chooses_the_file_and_the_page_answer_together() {
    let dir = app(MACOS, &[]);
    let passed = on(&dir, None, &["macos"]);
    assert!(passed.findings.is_empty(), "{:?}", passed.findings);
    assert_eq!(passed.text, "macos: 1 tests, 0 failed");
    // Without the package's file, the statement names a call that the program does not have.
    let web = on(&dir, None, &["web"]);
    let why = &web.findings[0].message;
    assert!(why.contains("undeclared app source \"openBrowser\""));
    let remedy = "The app has this call on macos: add `--target macos`, \
                  or indent this step under `on macos` to skip it on other platforms";
    assert!(why.contains(remedy), "{why}");
    let misspelt = on(
        &app(&MACOS.replace("\"openBrowser\"", "\"openBrwser\""), &[]),
        None,
        &["macos"],
    );
    let why = &misspelt.findings[0].message;
    assert!(
        why.contains("openBrwser") && !why.contains("--target"),
        "{why}"
    );

    // A failure looks for the name in the files of its own platform.
    let closed = MACOS.replace("  tap \"impl\"\n", "");
    let failures = failed(&on(&app(&closed, &[]), None, &["macos"]));
    let hint = "\"closed\" (the source has it; it is not on screen at this step)";
    assert!(failures[0].contains(hint), "{failures:?}");

    // Each half can fail alone.
    let shared = APP.replace(" by platform", "");
    let macos = MACOS.lines().filter(|line| !line.contains("openBrowser"));
    let macos = macos.take(5).collect::<Vec<_>>().join("\n") + "\n";
    let faults = [
        (shared, ["\"impl\"", "shared"]),
        (
            APP.replace("text host.platform", "text \"web\""),
            ["\"page-platform\"", "web"],
        ),
    ];
    for (source, names) in faults {
        let failures = failed(&on(
            &app(&macos, &[("app.contract", &source)]),
            None,
            &["macos"],
        ));
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert!(
            names.iter().all(|n| failures[0].contains(n)),
            "{failures:?}"
        );
    }
}

/// `app` with a file for the web beside the shared one.
fn web_file(tests: &str) -> Dir {
    let own = SHARED.replace("shared", "web-own");
    app(tests, &[("links.web.contract", &own)])
}

#[test]
fn without_a_target_every_machine_loads_the_shared_file_and_answers_as_the_web() {
    let dir = web_file(WEB);
    let outcome = exact_test(&dir.0, "app.test.contract");
    assert!(outcome.findings.is_empty(), "{:?}", outcome.findings);
    let dir = web_file(&WEB.replace("shared", "web-own"));
    let outcome = on(&dir, None, &["web"]);
    assert!(outcome.findings.is_empty(), "{:?}", outcome.findings);
}

#[test]
fn seeded_a_windows_reload_counts_the_binary_setting_and_its_record_shape() {
    let source = r#"type Label = { name: string }
component App:
  state title = "" persist
  state label: Label = Label(name="") persist
  derive count = title.length
  derive size = label.name.length
  action edit(value: string):
    title = value
    label = Label(name=value)
  view:
    input value=title input=edit aria-label="Name" testId="name"
"#;
    let dir = app("", &[("app.contract", source)]);
    // A string costs five bytes plus its UTF-8. A Label adds five for the
    // record and ten for "{name:s,}\n". JSON doubles every quote.
    let over_record = "ø".repeat(131_063);
    let over_string = "ø".repeat(131_070);
    let quotes = "\\\"".repeat(131_072);
    for (platform, record, title, last, last_record) in [
        ("windows", 3, 131_063, 131_072, 131_072),
        ("linux", 131_063, 131_070, 131_070, 131_063),
    ] {
        let tests = format!(
            r#"test "Last value that fits":
  stored label ["old"]
  stored title "{over_string}"
  expect state count == 131070
  type "name" "{over_record}"
  reload
  expect state size == {record}
  expect state count == 131063
  type "name" "{over_string}"
  expect state count == 131070
  reload
  expect state count == {title}
  type "name" "{quotes}"
  reload
  expect state count == {last}
  expect state size == {last_record}
"#
        );
        std::fs::write(dir.0.join("app.test.contract"), tests).unwrap();
        let out = on(&dir, None, &[platform]);
        assert_eq!(failed(&out), [""; 0]);
        assert_eq!(out.text, format!("{platform}: 1 tests, 0 failed"));
    }
}

#[test]
fn a_session_without_a_host_answers_as_the_web() {
    let dir = web_file(WEB);
    for mode in [CompileMode::Development, CompileMode::Verification] {
        let tests = parse(&dir.0, WEB, mode).unwrap();
        let ran = run(
            &dir.0,
            crate::built_carrier(),
            &tests[0],
            mode,
            |_, result| Ok(messages(result.assertions)),
        );
        assert_eq!(ran.unwrap().0, [""; 0]);
    }
}

#[test]
fn several_targets_run_the_suite_once_each_and_name_every_line() {
    let dir = app(MACOS, &[]);
    let source = MACOS.lines().filter(|line| !line.contains("openBrowser"));
    let source = source.take(3).collect::<Vec<_>>().join("\n") + "\n";
    std::fs::write(dir.0.join("app.test.contract"), &source).unwrap();
    std::fs::write(dir.0.join("more.test.contract"), &source).unwrap();
    let mut request = request(&dir.0, "app.test.contract");
    request.more = vec!["more.test.contract".into(), "absent.test.contract".into()];
    let targets = ["macos", "ios", "macos"].map(String::from).to_vec();
    request.args = [("target", Some(exact_op::Arg::Strings(targets)))].into();
    let out = crate::cli::authored_test(&request);
    let lines: Vec<_> = out.text.lines().collect();
    assert_eq!(lines.len(), 8, "{lines:?}");
    let named = |text: &str, at: usize, of: usize| {
        text.starts_with(if at < of / 2 { "macos: " } else { "ios: " })
    };
    assert!(lines
        .iter()
        .enumerate()
        .all(|(at, line)| named(line, at, 8)));
    assert_eq!(
        lines[3],
        "macos: 2 tests, 0 failed, 1 of 3 files did not run"
    );
    assert_eq!(lines[7], "ios: 2 tests, 2 failed, 1 of 3 files did not run");
    let known = |f: &exact_diag::Diagnostic| {
        f.message.starts_with("macos: ") || f.message.starts_with("ios: ")
    };
    assert!(out.findings.iter().all(known), "{:?}", out.findings);
    let rows = out.result["tests"].as_array().unwrap();
    let platforms: Vec<_> = rows.iter().map(|row| row["platform"].clone()).collect();
    assert_eq!(platforms, ["macos", "macos", "ios", "ios"]);
}

#[test]
fn every_platform_of_by_platform_is_a_target() {
    for &platform in contract::MODULE_TARGETS {
        let own = SHARED.replace("shared", "own");
        let file = format!("links.{platform}.contract");
        let tests = format!(
            "test \"own\":\n  expect text \"page-platform\" == \"{platform}\"\n  expect text \"impl\" == \"own\"\n"
        );
        let out = on(&app(&tests, &[(&file, &own)]), None, &[platform]);
        assert!(out.findings.is_empty(), "{platform}: {:?}", out.findings);
    }
}

#[test]
fn a_target_that_cannot_run_is_refused() {
    let dir = app(WEB, &[]);
    let refused = |host, targets: &[&str]| {
        let out = on(&dir, host, targets);
        assert!(out.result.is_null());
        assert_eq!(out.findings[0].id, "cli.argument-malformed");
        out.findings[0].message.clone()
    };
    assert_eq!(
        refused(None, &["ios", "mac"]),
        "`--target` takes one of ios, macos, tvos, android, web, linux, windows, not `mac`"
    );
    assert!(refused(Some("web"), &["web"]).contains("leave out `--target`"));
}

#[test]
fn every_target_takes_the_options_that_only_the_web_publisher_reads() {
    let json = r#"{"app":{"id":"example.testplat","name":"TestPlat"},"packages":["{scope}/in-app-browser"],
        "web_routes":{"transition":"slide"},"event_streams":{"message":{"on_event":"received"}}}"#;
    let source = r#"type Message = { text: string }
source chat() -> Message:
  url "https://chat.example/messages"
component App:
  state history = ""
  resource message = chat() as shape Message else empty()
  action received:
    history = history + message.text
  view:
    text history testId="history"
"#;
    let tests = r#"answer events "message" with [at 1 {"text":"Hi"}] close at 2
test "stream":
  clock +2
  expect text "history" == "Hi"
"#;
    let dir = app(tests, &[("app.json", json), ("app.contract", source)]);
    for targets in [&["web"][..], &["macos"], &[]] {
        let out = on(&dir, None, targets);
        assert!(out.findings.is_empty(), "{:?}", out.findings);
    }
}

#[test]
fn a_target_refuses_an_attribute_that_its_host_does_not_support() {
    let source = r#"component App:
  view:
    textarea value="x" aria-label="Note" keyboardDismissMode="on-drag" testId="note"
"#;
    let tests = "test \"note\":\n  expect tree has \"note\"\n";
    let dir = app(tests, &[("app.contract", source)]);
    let ios = on(&dir, None, &["ios"]);
    assert!(ios.findings.is_empty(), "{:?}", ios.findings);
    let macos = on(&dir, None, &["macos"]);
    let why = &macos.findings[0].message;
    assert!(why.contains("`macos` cannot dismiss the keyboard"), "{why}");
    let row = &macos.result["tests"][0];
    assert_eq!(row["unknown"], "The app did not compile.", "{row}");
}

#[test]
fn a_target_that_the_app_leaves_out_of_host_is_named() {
    let host = r#"{"app":{"id":"example.testplat","name":"TestPlat"},"packages":["{scope}/in-app-browser"],"host":{"ios":{}}}"#;
    let dir = app(MACOS, &[("app.json", host)]);
    let out = on(&dir, None, &["macos"]);
    assert_eq!(failed(&out), [""; 0]);
    let [finding] = &out.findings[..] else {
        panic!("{:?}", out.findings)
    };
    assert_eq!(finding.severity, exact_diag::Severity::Warning);
    assert!(finding
        .message
        .starts_with("macos: `host` in app.json names ios, not macos."));
    // The tests ran, so nothing is lost.
    assert_eq!(finding.lost, None);
    // The run without a target tests the shared files of an app for any platform.
    std::fs::write(dir.0.join("app.test.contract"), WEB).unwrap();
    assert!(exact_test(&dir.0, "app.test.contract").findings.is_empty());
}

/// The whole program is compiled first, for no host, to check the arms that the target leaves out.
#[test]
fn a_page_that_names_only_its_targets_runs_as_each_of_them() {
    let source = r#"enum Mobile = "ios" | "android"
type Page = { platform: Mobile }
component App:
  resource page = exactPage() as shape Page
  view:
    column:
      if page.platform == "ios":
        text "iPhone" testId="ios-arm"
      text page.platform testId="platform"
"#;
    let tests =
        "test \"arms\":\n  expect text \"platform\" == \"ios\"\n  expect tree has \"ios-arm\"\n";
    let dir = app(tests, &[("app.contract", source)]);
    let ios = on(&dir, None, &["ios"]);
    assert!(ios.findings.is_empty(), "{:?}", ios.findings);
    let android = failed(&on(&dir, None, &["android"]));
    assert!(android[0].contains("\"android\""), "{android:?}");
    let web = on(&dir, None, &["web"]);
    let why = &web.findings[0].message;
    assert!(why.contains("Include it in the enum"), "{why}");
    let neither = on(&dir, None, &["web", "macos"]);
    assert_eq!(neither.findings.len(), 2, "{:?}", neither.findings);
    for finding in &neither.findings {
        assert_eq!(finding.lost.as_deref(), Some("Nothing ran."), "{finding:?}");
    }
}

#[test]
fn a_target_that_refuses_the_only_file_says_that_it_did_not_run() {
    let out = on(&app(MACOS, &[]), None, &["ios", "macos"]);
    assert_eq!(out.text, "ios: did not run\nmacos: 1 tests, 0 failed");
    let [refusal] = &out.findings[..] else {
        panic!("{:?}", out.findings)
    };
    assert!(refusal.message.starts_with("ios: "), "{refusal:?}");
    assert_eq!(refusal.lost.as_deref(), Some("Its tests did not run."));
}

#[test]
fn a_component_in_a_folder_reads_host_from_the_manifest_of_its_app() {
    let host = r#"{"app":{"id":"example.testplat","name":"TestPlat"},"host":{"ios":{}}}"#;
    let card = r#"component Card:
  view:
    text "Hi" testId="hi"

test "hi":
  expect text "hi" == "Hi"
"#;
    let dir = app(WEB, &[("app.json", host)]);
    std::fs::create_dir(dir.0.join("screens")).unwrap();
    std::fs::write(dir.0.join("screens/Card.contract"), card).unwrap();
    let mut request = request(&dir.0, "screens/Card.contract");
    request.args = [("target", Some(exact_op::Arg::Strings(vec!["macos".into()])))].into();
    let out = crate::cli::authored_test(&request);
    assert_eq!(failed(&out), [""; 0]);
    let [finding] = &out.findings[..] else {
        panic!("{:?}", out.findings)
    };
    let start = "macos: `host` in app.json names ios, not macos.";
    assert!(finding.message.starts_with(start), "{finding:?}");
}

/// The origin-notes app, with `view` first in its column.
fn collection(head: &str, view: &str) -> String {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/origin-notes");
    let source = std::fs::read_to_string(fixture.join("app.contract")).unwrap();
    let column = "    column:\n      input";
    assert!(source.contains(column));
    let source = source.replacen(column, &format!("    column:\n{view}      input"), 1);
    format!("{head}{source}")
}

const LINK: &str = "use { ExtLink } from \"./links.contract\" by platform\n";

#[test]
fn a_test_answers_package_calls_in_an_app_with_an_origin_collection() {
    let source = collection(LINK, "      ExtLink(url=\"https://example.com\")\n");
    // A condition on the platform compiles the program of the target after the whole one.
    let paged = source
        .replacen(
            "component Notes:\n",
            "component Notes:\n  resource host = exactPage() as shape Host\n",
            1,
        )
        .replacen(
            "      ExtLink",
            "      if host.platform == \"macos\":\n        text \"arm\" testId=\"macos-arm\"\n      ExtLink",
            1,
        )
        .replacen(LINK, &format!("{LINK}type Host = {{ platform: string }}\n"), 1);
    assert_eq!(paged.matches("host").count(), 2, "{paged}");
    let tests = r#"test "link":
  answer call "openBrowser" with {"dismissed":true}
  expect text "impl" == "macos-native"
  tap "impl"
  expect text "closed" == "closed"
"#;
    let mut unanswered = Vec::new();
    for (name, source) in [
        ("plain", &*source),
        ("paged", &paged),
        ("no collection", APP),
    ] {
        let files = [("app.contract", source), ("links.contract", NATIVE)];
        let dir = app(tests, &files);
        for targets in [&[][..], &["web"]] {
            let out = on(&dir, None, targets);
            if !out.findings.is_empty() || !out.text.ends_with("1 tests, 0 failed") {
                unanswered.push((name, targets, out.text, out.findings));
            }
        }
        if name != "no collection" {
            let macos = on(&dir, None, &["macos"]);
            let why = &macos.findings[0].message;
            assert!(why.contains("without collections"), "{why}");
        }
    }
    assert!(unanswered.is_empty(), "{unanswered:#?}");
}

#[test]
fn a_target_refuses_every_package_call_beside_a_collection() {
    let tests = "test \"none\":\n  expect tree missing \"none\"\n";
    let refused = |package: &str, call: &str, shape: &str, target: &'static str| {
        let head = format!("use {{ {call}, {shape} }} from \"{{scope}}/{package}\"\n");
        let read = match call {
            "networkChanges" => format!("  resource answer = {call}() as shape {shape}\n"),
            _ => format!(
                "  mutation answer as shape {shape}\n  action ask:\n    send answer = {call}()\n"
            ),
        };
        let root = "component Notes:\n";
        let source = collection(&head, "").replacen(root, &format!("{root}{read}"), 1);
        let json = format!(
            r#"{{"app":{{"id":"example.testplat","name":"TestPlat"}},"packages":["{{scope}}/{package}"]}}"#
        );
        let dir = app(tests, &[("app.json", &json), ("app.contract", &source)]);
        let out = on(&dir, None, &[target]);
        let messages: Vec<_> = out.findings.iter().map(|f| f.message.as_str()).collect();
        messages.join("\n")
    };
    for target in ["ios", "macos", "android"] {
        for (call, shape) in [
            ("getInfo", "DeviceInfo"),
            ("networkChanges", "NetworkState"),
        ] {
            let why = refused("device", call, shape, target);
            let words = format!("/device on {target} in a standalone app without collections.");
            assert!(why.contains(&format!("Use {call} from ")), "{why}");
            assert!(why.contains(&words), "{why}");
        }
    }
    // These hosts have no provider for the call in any app.
    for (package, call, shape, target) in [
        ("device", "getInfo", "DeviceInfo", "tvos"),
        ("device", "getInfo", "DeviceInfo", "windows"),
        ("oauth", "refresh", "TokenBundle", "ios"),
        ("oauth", "refresh", "TokenBundle", "tvos"),
        ("oauth", "refresh", "TokenBundle", "windows"),
    ] {
        let why = refused(package, call, shape, target);
        assert!(why.contains("choose a supported target"), "{target}: {why}");
        assert_eq!(why.lines().count(), 1, "{why}");
    }
    assert_eq!(refused("device", "getInfo", "DeviceInfo", "web"), "");
}

#[test]
fn fold_drives_the_hinge_stream_while_the_page_is_mounted() {
    let dir = app(
        include_str!("../../../modules/packages/sensors/tests/page/app.test.contract"),
        &[
            (
                "app.json",
                include_str!("../../../modules/packages/sensors/tests/page/app.json"),
            ),
            (
                "app.contract",
                include_str!("../../../modules/packages/sensors/tests/page/app.contract"),
            ),
        ],
    );
    for target in ["ios", "android"] {
        let out = on(&dir, None, &[target]);
        assert_eq!(
            out.text,
            format!("{target}: 2 tests, 0 failed"),
            "{:?}",
            out.findings
        );
    }
    for target in ["web", "macos", "linux", "windows", "tvos"] {
        let errors = contract::preflight(&dir.0, Some(target)).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| e.code == "contract-module-target-unsupported"
                    && e.remedy.contains("hingeChanges")
                    && e.remedy.contains("iOS or Android")),
            "{target}: {errors:?}"
        );
    }
}

#[test]
fn capture_uses_the_hosts_component_and_page_on_each_build() {
    use exact_engine_api::{Answered, Engine, Question};
    let dir = app("", &[]);
    let mac = crate::core_engine_for_capture(&dir.0, &dir.0, "macos");
    let check = |mut engine: exact_core_engine::CoreEngine, platform: &str, label: &str| {
        engine.open("/").unwrap();
        for (id, expected) in [("impl", label), ("page-platform", platform)] {
            let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find { test_id: id.into() })
            else {
                panic!("missing {id}")
            };
            let Ok(Answered::Texts(parts)) = engine.sync(Question::Text { node }) else {
                panic!("missing text {id}")
            };
            assert_eq!(parts.concat(), expected);
        }
    };
    let file = dir.0.join("links.macos.contract");
    std::fs::remove_file(&file).unwrap();
    check(mac().unwrap(), "macos", "shared");
    for label in ["native", "edited"] {
        std::fs::write(&file, SHARED.replace("shared", label)).unwrap();
        check(mac().unwrap(), "macos", label);
    }
    std::fs::remove_file(file).unwrap();
    check(mac().unwrap(), "macos", "shared");
    check(
        crate::core_engine_for_capture_session(&dir.0, 1, "ios")().unwrap(),
        "ios",
        "shared",
    );
}

/// The web's own way to the same result, without the package call.
const LOCAL: &str = r#"component ExtLink(url: string):
  state closed = false
  action go:
    closed = true
  view:
    column:
      button "shared" press=go testId="impl"
      if closed:
        text "closed" testId="closed"
"#;
const SCOPED: &str = r#"on macos
  answer call "openBrowser" with {"dismissed":true}

test "either":
  on web
    size 700x500
  tap "impl"
  expect text "closed" == "closed"
  on macos:
    expect tree has "macos-arm"
"#;

/// One test covers a Mac app and a web app that lacks its package call.
#[test]
fn a_step_can_belong_to_one_platform() {
    let dir = app(SCOPED, &[("links.contract", LOCAL)]);
    let both = on(&dir, None, &["macos", "web"]);
    assert!(both.findings.is_empty(), "{:?}", both.findings);
    assert_eq!(
        both.text,
        "macos: 1 tests, 0 failed\nweb: 1 tests, 0 failed"
    );
    let macos = serde_json::json!(["macos"]);
    let rows = &both.result["tests"];
    assert_eq!(
        rows[0]["skipped"],
        serde_json::json!([{"line": 6, "on": ["web"]}])
    );
    let left_out = [2, 10].map(|line| serde_json::json!({"line": line, "on": macos}));
    assert_eq!(rows[1]["skipped"], serde_json::json!(left_out));
    // Without a target the app runs as the web.
    let plain = on(&dir, None, &[]);
    assert!(plain.findings.is_empty(), "{:?}", plain.findings);
    assert_eq!(plain.result["tests"][0]["skipped"], rows[1]["skipped"]);

    // A misspelt call fails on the platform that the block names, and only there.
    let misspelt = SCOPED.replace("\"openBrowser\"", "\"openBrwser\"");
    let out = on(
        &app(&misspelt, &[("links.contract", LOCAL)]),
        None,
        &["macos", "web"],
    );
    assert_eq!(out.text, "macos: did not run\nweb: 1 tests, 0 failed");
    let [finding] = &out.findings[..] else {
        panic!("{:?}", out.findings)
    };
    assert!(finding.message.starts_with("macos: ") && finding.message.contains("openBrwser"));
}

#[test]
fn a_phone_refuses_a_system_screen_that_a_reply_opens() {
    let dir = Dir::fresh().unwrap();
    std::fs::create_dir_all(dir.0.join("modules/places")).unwrap();
    for (name, text) in [
        (
            "app.json",
            r#"{"app":{"id":"example.places","name":"Places"},"packages":["local/places"]}"#,
        ),
        (
            "modules/places/module.contract",
            "module:\n  async prepare() -> string\n  present choose() -> string\n",
        ),
        (
            "app.contract",
            r#"use prepare, choose from "local/places"
component App:
  mutation ready as shape string then open
  mutation place as shape string
  action open(_: string):
    send place = choose()
  action press:
    send place = choose()
  action start:
    send ready = prepare()
  view:
    column:
      button "Choose" press=press testId="choose"
      button "Prepare" press=start testId="prepare"
      text (match failure(place) { case some(f) => f.message, case none => place ?? "none" }) testId="place"
"#,
        ),
        (
            "app.test.contract",
            r#"test "press":
  answer call "choose" with "Home"
  tap "choose"
  expect text "place" == "Home"
  expect no failures

test "reply":
  answer call "prepare" with "ok"
  answer call "choose" with "Home"
  tap "prepare"
  expect text "place" == "Home"
"#,
        ),
    ] {
        std::fs::write(dir.0.join(name), text).unwrap();
    }
    for target in ["ios", "macos", "android"] {
        let failed = failures(&on(&dir, None, &[target]));
        assert_eq!(failed[0], ("press".into(), vec![]), "{target}");
        let why = &failed[1].1[0];
        assert!(
            why.contains("Presentation needs a foreground user action"),
            "{target}: {why}"
        );
    }
    // A browser lets a page open one for a moment after the press.
    assert_eq!(failed(&on(&dir, None, &["web"])), Vec::<String>::new());
}

#[test]
fn a_tool_is_checked_only_on_a_target_that_runs_the_case() {
    let tests = r#"test "mac" on macos:
  call tool "macOnly" with {}
test "shared":
  expect text "impl" == "shared"
"#;
    let dir = app(tests, &[]);
    for targets in [&[][..], &["web"]] {
        let out = on(&dir, None, targets);
        assert!(
            out.text.ends_with("2 tests, 0 failed, 1 unknown"),
            "{:?}",
            out.findings
        );
        let rows = &out.result["tests"];
        assert!(rows[0]["unknown"].as_str().unwrap().contains("macos"));
        assert!(!rows[1]["inputs"].as_array().unwrap().is_empty());
    }
    let out = on(&dir, None, &["macos"]);
    assert!(out.findings[0]
        .message
        .contains("no declared tool \"macOnly\""));
}

#[test]
fn a_module_alias_must_name_one_call_across_the_app() {
    let dir = Dir::fresh().unwrap();
    let write = |path, text: &str| std::fs::write(dir.0.join(path), text).unwrap();
    std::fs::create_dir_all(dir.0.join("modules/desk")).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"example.desk","name":"Desk"},"packages":["local/desk"]}"#,
    );
    write(
        "modules/desk/module.contract",
        "module:\n  async captureScreens() -> bool\n  async releaseScreens() -> bool\n",
    );
    write(
        "app.contract",
        r#"use captureScreens as snap from "local/desk"
use Clear from "./Clear.contract" by platform
component App:
  mutation taken as shape bool
  action take:
    send taken = snap()
  view:
    column:
      button "Take" press=take testId="take"
      Clear()
"#,
    );
    let clear = r#"use releaseScreens as snap from "local/desk"
component Clear:
  mutation released as shape bool
  action clear:
    send released = snap()
  view:
    button "Clear" press=clear
"#;
    let case = r#"test "by alias":
  answer call "snap" with true
  tap "take"
  expect sent snap times == 1
"#;
    write("Clear.windows.contract", clear);
    write(
        "Clear.contract",
        &clear.replace("releaseScreens", "captureScreens"),
    );
    let windows = |steps: &str| {
        write("app.test.contract", steps);
        on(&dir, None, &["windows"])
    };
    let outcome = windows(case);
    let why = &outcome.findings[0].message;
    for word in [
        "2:3",
        "ambiguous",
        "snap",
        "captureScreens",
        "releaseScreens",
    ] {
        assert!(why.contains(word), "{why}");
    }
    let sent = windows(&case.replacen("snap", "captureScreens", 1));
    let why = &sent.findings[0].message;
    assert!(why.contains("4:3") && why.contains("ambiguous"), "{why}");
    let export = windows(&case.replace("snap", "captureScreens"));
    assert_eq!(
        export.text, "windows: 1 tests, 0 failed",
        "{:?}",
        export.findings
    );

    write("app.test.contract", case);
    let shared = on(&dir, None, &[]);
    assert_eq!(shared.text, "1 tests, 0 failed", "{:?}", shared.findings);
}
