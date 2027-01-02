use super::*;
use serde_json::json;

const APP: &str = r#"routes nav:
  home "/"
component App:
  resource a = count() as shape number else empty()
  view:
    text `${a}`
"#;

fn findings(dir: &Path, args: &[&str]) -> Vec<String> {
    let args = args.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    exact_cli::run(&args, dir)
        .findings
        .into_iter()
        .map(|d| d.message)
        .collect()
}

/// The findings of `check android`, without what this machine lacks for the build.
fn android(dir: &Path, release: bool) -> Vec<String> {
    let args: &[&str] = match release {
        true => &["check", "android", "--release"],
        false => &["check", "android"],
    };
    let mut found = findings(dir, args);
    found.retain(|m| !m.starts_with("An Android build of this app will stop."));
    found
}

fn refused(dir: &Path, host: &str, reason: &str) {
    let check = findings(dir, &["check", host]);
    let build = findings(dir, &["build", host, "--plan"]);
    assert!(
        check
            .iter()
            .any(|s| s.contains(reason) && build.contains(s)),
        "{host} expected {reason:?}, check {check:?}, build {build:?}"
    );
}

#[cfg(windows)]
fn windows_actor() -> TempDir {
    let root = TempDir::new().unwrap();
    let dir = root.path();
    let manifest = json!({
        "app":{"id":"com.example.counter","name":"Counter"},
        "dataActor":{"scope":"session-reset","sources":["count"]}
    });
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    fs::write(dir.join("app.contract"), APP).unwrap();
    root
}

#[cfg(windows)]
#[test]
fn windows_data_actor_refuses_before_compiling_typescript() {
    let root = windows_actor();
    let dir = root.path();
    fs::write(dir.join("app.ts"), "export function invalid(").unwrap();

    for command in [
        "build ios",
        "build ios --profile Direct",
        "build ios --release",
    ] {
        let build = mobile(dir, command, false);
        let finding = &build["findings"][0];
        assert_eq!(build["findings"].as_array().unwrap().len(), 1, "{build}");
        assert_eq!(finding["id"], "build.host-unavailable", "{build}");
        assert!(finding["message"]
            .as_str()
            .unwrap()
            .contains("macOS with Xcode"));
    }

    fs::write(dir.join("app.ts"), "export function count() { return 1 }").unwrap();
    let plan = mobile(dir, "build ios --plan", false);
    let findings = &plan["findings"];
    assert_eq!(findings[0]["id"], "build.host-unavailable", "{plan}");
    let host = findings[0]["message"].as_str().unwrap();
    let tools = findings[1]["message"].as_str().unwrap();
    assert!(host.contains("macOS with Xcode"), "{plan}");
    assert!(tools.contains("[contract-ts-tools-missing]"), "{plan}");
    assert!(tools.contains("EXACT_TS_TOOLS_DIR"), "{plan}");
    assert_eq!(plan["exit_code"], 3, "{plan}");

    for (options, reason) in [
        ("--host-pack pack", "standalone development"),
        ("--export-host-pack", "standalone development"),
        ("--allow-unpinned-host-pack", "standalone development"),
        ("--sdk device", "--unsigned"),
        ("--sdk invalid", "simulator"),
        ("--dmg", "app.json identity"),
    ] {
        for mode in ["--plan", "--profile Direct"] {
            let out = mobile(dir, &format!("build ios {options} {mode}"), false);
            assert_eq!(out["exit_code"], 1, "{options} {mode} {out}");
            let message = out["findings"][0]["message"].as_str().unwrap();
            assert!(message.contains(reason), "{out}");
        }
    }
}

#[cfg(windows)]
#[test]
fn windows_data_actor_keeps_source_errors_without_tools() {
    let root = windows_actor();
    let dir = root.path();
    let check = |command, reason: &str| {
        let out = mobile(dir, command, false);
        assert_eq!(out["exit_code"], 1, "{out}");
        let finding = &out["findings"][0];
        assert_eq!(finding["id"], "check.finding", "{out}");
        let message = finding["message"].as_str().unwrap();
        assert!(message.contains(reason), "{out}");
        out
    };
    check("build ios", "app.ts");
    check("build ios --plan", "app.ts");
    let entry = dir.join("app.ts");
    let grant = r#"export const grants = "sqlite.open app:/data/probe.db";
export function count() { return 1 }"#;
    fs::write(&entry, grant).unwrap();
    for command in [
        "build ios --dmg",
        "build ios --plan --dmg",
        "build ios --plan",
    ] {
        let out = check(command, "sqlite.open");
        assert_eq!(out["findings"].as_array().unwrap().len(), 1, "{out}");
    }
    fs::write(entry, "export function count() { return 1 }").unwrap();

    let path = dir.join("app.json");
    let manifest = fs::read_to_string(&path).unwrap();
    fs::write(&path, manifest.replace("session-reset", "session")).unwrap();
    check("build ios", "/dataActor/scope");
    let mut valid: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    valid["env"] = json!(["EXACT_TEST_ACTOR_START"]);
    fs::write(path, valid.to_string()).unwrap();

    fs::write(dir.join("app.contract"), "component").unwrap();
    check("build ios --plan", "[syntax-expected-name]");
    check("build ios --plan --dmg", "[syntax-expected-name]");
    fs::write(dir.join("app.contract"), APP).unwrap();

    fs::write(dir.join(".env"), [0xff]).unwrap();
    check("build ios --plan", ".env");
}

#[cfg(windows)]
#[test]
fn windows_data_actor_keeps_warnings_without_tools() {
    let root = windows_actor();
    let dir = root.path();
    let path = dir.join("app.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["apple"] = json!({"permissions":{"NSCameraUsageDescription":"Take a picture."}});
    fs::write(path, manifest.to_string()).unwrap();
    let entry = r#"export const grants = "net.fetch https://api.example.test";
export function count() { return 1 }"#;
    fs::write(dir.join("app.ts"), entry).unwrap();

    let strict = mobile(dir, "build ios --plan --strict", false);
    assert_eq!(strict["exit_code"], 1, "{strict}");
    let warnings = strict["findings"].as_array().unwrap();
    assert_eq!(warnings.len(), 2, "{strict}");
    assert!(
        warnings.iter().all(|d| d["id"] == "check.warning"),
        "{strict}"
    );
    for (command, code, first) in [
        ("build ios", 3, "build.host-unavailable"),
        ("build ios --plan", 3, "build.host-unavailable"),
        ("build ios --dmg", 1, "check.finding"),
        ("build ios --plan --dmg", 1, "check.finding"),
    ] {
        let out = mobile(dir, command, false);
        assert_eq!(out["exit_code"], code, "{out}");
        assert_eq!(out["findings"][0]["id"], first, "{out}");
        let all = out["findings"].as_array().unwrap();
        assert!(all.ends_with(warnings), "{out}");
    }
}

#[test]
fn ios_check_without_typescript_tools_warns_unless_the_app_needs_an_actor() {
    let root = TempDir::new().unwrap();
    let dir = root.path();
    fs::write(dir.join("app.contract"), APP).unwrap();
    fs::write(dir.join("app.ts"), "export function count() { return 1 }").unwrap();
    let check = |command, code| {
        let out = mobile(dir, command, false);
        assert_eq!(out["exit_code"], code, "{out}");
        let [finding] = out["findings"].as_array().unwrap().as_slice() else {
            panic!("{out}");
        };
        let message = finding["message"].as_str().unwrap();
        assert!(message.contains("EXACT_TS_TOOLS_DIR"), "{message}");
        finding.clone()
    };
    for warning in [check("check ios", 0), check("check ios --strict", 1)] {
        assert_eq!(warning["id"], "check.warning");
        assert_eq!(warning["actual"], "contract-ts-tools-missing");
    }

    let manifest = json!({
        "app":{"id":"com.example.counter","name":"Counter"},
        "dataActor":{"scope":"session-reset","sources":["count"]}
    });
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    assert_eq!(check("check ios", 1)["id"], "check.finding");
}

#[test]
fn seeded_data_actor_admission() {
    let root = TempDir::new().unwrap();
    let dir = root.path();
    let write = |path: &str, text: &str| fs::write(dir.join(path), text).unwrap();
    let manifest = |actor: serde_json::Value| {
        write(
            "app.json",
            &json!({
                "name": "Counter", "app":{"id":"com.example.counter","name":"Counter"},
                "dataActor": actor
            })
            .to_string(),
        )
    };
    write("app.contract", APP);
    write("app.ts", "export function count() { return 1 }");
    let actor = json!({"scope":"session-reset","sources":["count"]});
    for bad in [
        json!({"scope":"session","sources":["count"]}),
        json!({"scope":"session-login","sources":["count"]}),
        json!({"scope":"session-reset","sources":"count"}),
        json!({"scope":"session-reset","sources":["count"],"extra":true}),
        json!({"sources":["count"]}),
        json!({"scope":"session-reset","sources":[]}),
        json!({"scope":"session-reset","sources":["count","other"]}),
        json!({"scope":"session-reset","sources":["missing"]}),
    ] {
        manifest(bad);
        refused(dir, "ios", "dataActor");
    }
    manifest(json!({"scope":"session-reset","sources":["count","count"]}));
    refused(dir, "ios", "duplicate");
    manifest(actor.clone());
    write(
        "app.ts",
        r#"import { fetch } from "exact:http";
export const grants = "net.fetch https://api.example.test";
export async function count() {
  return (await fetch("https://api.example.test/", { method: "GET" })).status;
}"#,
    );
    if cfg!(windows) {
        refused(dir, "android", "source checkout");
    } else {
        assert_eq!(android(dir, false), [""; 0]);
        write(
            "app.ts",
            r#"import { fetch } from "exact:fetch";
export const grants = "net.fetch https://api.example.test";
export async function count() {
  const reply = await fetch("https://api.example.test/");
  await reply.body.cancel();
  return reply.status;
}"#,
        );
        assert_eq!(android(dir, false), [""; 0]);
    }
    // A release APK gives the actor secrets and secure WebSockets.
    for (grant, script) in [
        (
            "secret.keep",
            r#"export const grants = "secret.keep token"
export function count() { return 1 }"#,
        ),
        (
            "net.websocket",
            r#"export const grants = "net.websocket wss://api.example.test";
export function count() { return 1 }"#,
        ),
        (
            "secret.keep",
            r#"import { read } from "exact:secrets";
export const grants = "secret.keep token";
export async function count() { return ((await read("token")) ?? "").length }"#,
        ),
        (
            "net.websocket",
            r#"export const grants = "net.websocket wss://api.example.test";
export function count() { return new WebSocket("wss://api.example.test").readyState }"#,
        ),
    ] {
        write("app.ts", script);
        if cfg!(windows) {
            continue;
        }
        assert_eq!(android(dir, false), [""; 0], "{grant}");
        assert_eq!(android(dir, true), [""; 0], "{grant} in a release");
    }
    write(
        "app.ts",
        r#"export const grants = "net.websocket ws://127.0.0.1";
export function count() { return 1 }"#,
    );
    if cfg!(not(windows)) {
        assert_eq!(android(dir, false), [""; 0]);
        for verb in ["check", "build"] {
            let release = findings(dir, &[verb, "android", "--release"]);
            let secure = |why: &String| why.contains("needs secure WebSockets");
            assert!(release.iter().any(secure), "{verb}: {release:?}");
        }
    }
    write("app.ts", "export function count() { return 1 }");
    assert_eq!(findings(dir, &["check", "linux"]), [""; 0]);
    // Another system refuses a release build before it reads the app.
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        assert_eq!(findings(dir, &["check", "linux", "--release"]), [""; 0]);
    }
    let web = findings(dir, &["check", "web"]);
    assert!(!web.iter().any(|s| s.contains("dataActor")), "{web:?}");
    write(
        "app.contract",
        &APP.replace("home \"/\"", "home \"/\" render=build"),
    );
    refused(dir, "ios", "render=build");
    write(
        "app.contract",
        &APP.replace(
            "component App:",
            "source count() -> number:\n  url \"https://example.org/\"\ncomponent App:",
        ),
    );
    refused(dir, "ios", "app source");
    fs::create_dir_all(dir.join("modules/localdata")).unwrap();
    write(
        "modules/localdata/module.contract",
        "module:\n  stream count: number latest-value\n",
    );
    write(
        "app.json",
        &json!({
            "name":"Counter", "app":{"id":"com.example.counter","name":"Counter"},
            "packages":["local/localdata"],"dataActor":actor
        })
        .to_string(),
    );
    write(
        "app.contract",
        &format!("use count from \"local/localdata\"\n{APP}"),
    );
    refused(dir, "ios", "app source");
    write(
        "modules/localdata/module.contract",
        "module:\n  async read() -> number\n",
    );
    write("app.contract", APP);
    write("app.ts", "import {read} from 'local/localdata'; export async function count() { return await read() }");
    fs::create_dir_all(dir.join("modules/localdata/android")).unwrap();
    write(
        "modules/localdata/android/Localdata.kt",
        "package exact.local.localdata\n\nsuspend fun read(): Double = 1.0\n",
    );
    // `exact check` also warns on a machine without the compiler of Android builds.
    let mut android = findings(dir, &["check", "android"]);
    android.retain(|s| !s.contains("exact-ts-build"));
    assert_eq!(android, [""; 0]);
    manifest(actor.clone());
    fs::remove_file(dir.join("app.ts")).unwrap();
    write("app.ibc", "stale");
    refused(dir, "ios", "app.ts");
    write("app.ts", "export function count() { return 1 }");
    manifest(json!({"scope":"session-reset","sources":["count","other"]}));
    write(
        "app.contract",
        &APP.replace(
            "  view:",
            "  resource b = other() as shape number else empty()\n  view:",
        ),
    );
    refused(dir, "ios", "other");
    write(
        "app.ts",
        "let n = 0; export function count() { return ++n } export function other() { return ++n }",
    );
    for host in ["ios", "macos"] {
        assert_eq!(findings(dir, &["check", host]), Vec::<String>::new());
        assert_eq!(
            findings(dir, &["build", host, "--plan"]),
            Vec::<String>::new()
        );
    }
    manifest(actor.clone());
    write("app.contract", APP);
    write("app.ts", "export function count() { return 1 }");
    let resident =
        exact_apple_tool::build::resident::Resident::preflight("actor", dir).unwrap_err();
    assert!(resident.outcome().findings[0]
        .message
        .contains("standalone"));
    write(
        "app.ts",
        "export function count() { return 'ready' } export function other() { return 'ready' }",
    );
    let strings = APP.replace("shape number", "shape string");
    let both = strings.replace(
        "  view:",
        "  resource b = other() as shape string else empty()\n  view:",
    );
    for (sources, app) in [
        (json!(["count"]), &strings),
        (json!(["other", "count"]), &both),
    ] {
        write(
            "app.json",
            &json!({
                "name":"Counter", "app":{"id":"com.example.counter","name":"Counter"},
                "dataActor":{"scope":"session-reset","sources":sources},
                "background_tasks":[{"id":"counter","kind":"refresh","handler":"count"}]
            })
            .to_string(),
        );
        write("app.contract", app);
        for host in ["ios", "macos"] {
            refused(dir, host, "separate background handler");
        }
    }
    write("app.ts", "export function count() { return 1 }");
    let account = include_str!("../../../contract/tests/fixtures/account/app.contract");
    let mut config: serde_json::Value = serde_json::from_str(include_str!(
        "../../../contract/tests/fixtures/account/app.json"
    ))
    .unwrap();
    config["dataActor"] = actor.clone();
    write("app.json", &config.to_string());
    write(
        "app.contract",
        &account.replace(
            "  resource account",
            "  resource a = count() as shape number else empty()\n  resource account",
        ),
    );
    refused(dir, "macos", "bundled `app.ibc`");
    fs::remove_file(dir.join("app.ibc")).unwrap();
    assert_eq!(findings(dir, &["check"]), Vec::<String>::new());
    for host in ["ios", "macos"] {
        assert_eq!(findings(dir, &["check", host]), Vec::<String>::new());
        let errors = findings(dir, &["check", host, "--release"]);
        assert!(errors.is_empty(), "{host}: {errors:?}");
    }
    exact_js_ts_build::Tools::resolve().expect("install the TypeScript build tools");
    manifest(actor.clone());
    write("app.contract", APP);
    for host in ["ios", "macos"] {
        assert_eq!(findings(dir, &["check", host]), Vec::<String>::new());
        assert!(findings(dir, &["build", host, "--plan"]).is_empty());
        for mode in [
            &["--release"][..],
            &["--host-pack", "pack"],
            &["--release", "--profile", "app-store"],
            &["--profile", "app-drop"],
        ] {
            let check = findings(dir, &[&["check", host][..], mode].concat());
            let build = findings(dir, &[&["build", host, "--plan"][..], mode].concat());
            if mode[0] == "--release" || host == "ios" && mode == ["--profile", "app-drop"] {
                assert!(check.is_empty() && build.is_empty(), "{check:?} {build:?}");
                continue;
            }
            assert!(
                check
                    .iter()
                    .any(|s| s.contains("exact build ios --sdk device --unsigned")
                        && s.contains("exact build ios --sdk simulator")
                        && build.contains(s)),
                "{check:?} {build:?}"
            );
        }
    }
    let default = exact_cli::run(&["build", "ios", "--plan"].map(String::from), dir);
    assert_eq!(default.result["sdk"], "simulator");
    #[cfg(windows)]
    assert_eq!(default.result["state"], "blocked");
    for mode in [
        &["--sdk", "device"][..],
        &["--sdk", "simulator", "--unsigned"],
    ] {
        let check = findings(dir, &[&["check", "ios"][..], mode].concat());
        let build = findings(dir, &[&["build", "ios", "--plan"][..], mode].concat());
        assert!(
            check
                .iter()
                .any(|s| s.contains("--unsigned") && build.contains(s)),
            "{check:?} {build:?}"
        );
    }
    for mode in [
        &["--sdk", "simulator", "--profile", "Direct"][..],
        &["--sdk", "device", "--unsigned"],
    ] {
        assert!(findings(dir, &[&["check", "ios"][..], mode].concat()).is_empty());
        let args = [&["build", "ios", "--plan"][..], mode]
            .concat()
            .into_iter()
            .map(String::from)
            .collect::<Vec<_>>();
        let out = exact_cli::run(&args, dir);
        assert_eq!(
            out.result["build_mode"], "local-xcode",
            "{:?}",
            out.findings
        );
        assert_eq!(out.result["sdk"], mode[1]);
        assert_eq!(out.result["stampable"], false);
    }
    let mut configured: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("app.json")).unwrap()).unwrap();
    configured["env"] = json!(["EXACT_TEST_ACTOR_START"]);
    write("app.json", &configured.to_string());
    write(".env", "EXACT_TEST_ACTOR_START=0");
    write("app.ts", "let n = Number(import.meta.env.EXACT_TEST_ACTOR_START); export function count() { return ++n }");
    for host in ["ios", "macos"] {
        assert!(findings(dir, &["check", host]).is_empty());
        assert!(findings(dir, &["build", host, "--plan"]).is_empty());
    }
    manifest(actor);
    write("app.ts", "export function other() { return 1 }");
    refused(dir, "ios", "count");
    assert!(findings(dir, &["check"])
        .iter()
        .any(|s| s.contains("count")));
    for expr in [
        "fetch('/')",
        "new EventSource('/')",
        "new WebSocket('wss://a.example.test')",
        "setTimeout(()=>1,0)",
        "setInterval(()=>1,0)",
        "clearTimeout(0)",
        "clearInterval(0)",
    ] {
        write(
            "app.ts",
            &format!("export function count() {{ {expr}; return 1 }}"),
        );
        let name = expr.trim_start_matches("new ").split('(').next().unwrap();
        if ["fetch", "EventSource"].contains(&name) {
            refused(dir, "ios", name);
        } else {
            assert_eq!(findings(dir, &["check", "ios"]), [""; 0], "{expr}");
        }
    }
}

#[test]
fn seeded_data_actor_keeps_its_module_in_a_test() {
    let root = TempDir::new().unwrap();
    let dir = root.path();
    fs::write(
        dir.join("app.contract"),
        r#"routes nav:
  home "/"
component App:
  state step = 0
  resource a = count(step) as shape number else empty()
  action next:
    step = step + 1
  view:
    column:
      text `Count ${a}` testId="answer"
      button "Next" press=next testId="next"
"#,
    )
    .unwrap();
    fs::write(
        dir.join("app.ts"),
        "let n = 0; export function count(step: number) { return ++n }",
    )
    .unwrap();
    fs::write(
        dir.join("app.test.contract"),
        r#"test "second call":
  clock settle
  expect text "answer" == "Count 1"
  tap "next"
  clock settle
  expect text "answer" == "Count 1"
"#,
    )
    .unwrap();
    assert!(findings(dir, &["test"]).is_empty());
    let manifest = json!({
        "name":"Counter", "app":{"id":"com.example.counter","name":"Counter"},
        "dataActor":{"scope":"session-reset","sources":["count"]}
    });
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    let again = "clock settle\n  expect text \"answer\" == \"Count 1\"\n";
    let test = fs::read_to_string(dir.join("app.test.contract")).unwrap();
    let (first, _) = test.rsplit_once(again).unwrap();
    let kept = format!("{first}{}", again.replace("Count 1", "Count 2"));
    fs::write(dir.join("app.test.contract"), kept).unwrap();
    assert!(findings(dir, &["test"]).is_empty());
    let run = |args: &[&str]| {
        let mut command = Command::new(exact_bin());
        command.args(args).current_dir(dir).output().unwrap()
    };
    let verify = run(&["verify", ".", "--json"]);
    // The session that `verify` starts outlives the command and its refusal.
    assert!(run(&["close"]).status.success());
    let said = String::from_utf8_lossy(&verify.stdout);
    let refusal =
        "app.json/dataActor cannot run in `exact open` or `exact verify`. Run `exact test`";
    assert!(
        said.contains(refusal) && said.contains("exact build android"),
        "{said}"
    );
}

#[test]
fn seeded_data_actor_product_admission() {
    use exact_apple_stamp::{
        classify::{classify, ClassifyRequest},
        plist::BundleOverrides,
    };
    use exact_apple_tool::build::{build_path, Options};
    let root = TempDir::new().unwrap();
    let dir = root.path();
    let path = dir.join("app.contract");
    let mut manifest = json!({
        "app":{"id":"com.example.counter", "name":"Counter"},
        "dataActor":{"scope":"session-reset","sources":["count"]}
    });
    let write = |m: &serde_json::Value| fs::write(dir.join("app.json"), m.to_string()).unwrap();
    write(&manifest);
    fs::write(&path, APP).unwrap();
    fs::write(dir.join("app.ts"), "export function count() { return 1 }").unwrap();
    let stamp = classify(&ClassifyRequest {
        app_dir: dir,
        overrides: BundleOverrides::default(),
        sdk: SdkTarget::Simulator,
        host_target: Target::parse(TARGET).unwrap(),
        host_env: Default::default(),
        development_host: None,
        keeps_secrets: false,
    })
    .unwrap_err();
    assert!(stamp.message.contains("dataActor"), "{stamp:?}");
    let tool_refuses = |development, reason: &str| {
        let options = Options {
            simulator: true,
            development,
            reference: false,
        };
        let error = build_path(options, "counter", &path, true)
            .unwrap_err()
            .outcome();
        assert!(
            error.findings.iter().any(|d| d.message.contains(reason)),
            "{:?}",
            error.findings
        );
    };
    // Stop before linking if a release path skips admission.
    fs::write(dir.join("app.ts"), "export function invalid(").unwrap();
    tool_refuses(false, "app.ts");
    #[cfg(target_os = "macos")]
    {
        let options = exact_macos::MacosBuildOptions {
            release: true,
            ..Default::default()
        };
        let why = exact_macos::build_app(dir, &options).unwrap_err();
        assert!(why.contains("app.ts"), "{why}");
    }
    fs::write(dir.join("app.ts"), "export function count() { return 1 }").unwrap();
    manifest["worlds"] = json!({"world":"exact-game-vector-swarm"});
    write(&manifest);
    refused(dir, "ios", "standalone");
    fs::write(dir.join("app.ts"), "export function invalid(").unwrap();
    tool_refuses(true, "dataActor");
    fs::write(dir.join("app.ts"), "export function count() { return 1 }").unwrap();
    manifest.as_object_mut().unwrap().remove("worlds");
    write(&manifest);
    fs::create_dir(dir.join("data")).unwrap();
    fs::write(dir.join("data/Cargo.toml"), "").unwrap();
    fs::write(
        &path,
        APP.replace(
            "    text `${a}`",
            "    column:\n      text `${a}`\n      canvas surface=world() width=100 height=100",
        ),
    )
    .unwrap();
    refused(dir, "ios", "standalone");
    fs::remove_file(dir.join("data/Cargo.toml")).unwrap();
    manifest["host"] = json!({"macos":{"store":true,"storeSources":["count"]}});
    write(&manifest);
    fs::write(dir.join("store.rs"), "").unwrap();
    fs::write(
        &path,
        APP.replace(
            "  view:",
            "  resource b = other() as shape number else empty()\n  view:",
        )
        .replace("`${a}`", "`${a} ${b}`"),
    )
    .unwrap();
    fs::write(dir.join("app.ts"), "export function other() { return 1 }").unwrap();
    refused(dir, "macos", "native provider");
}

#[test]
fn android_actor_requires_a_source_apk() {
    let root = actor_socket_app("wss://a.example.test", false);
    let dir = root.path();
    fs::write(dir.join("app.ts"), "export function count() { return 1 }").unwrap();
    for args in [
        &["check", "android", "--profile", "play"][..],
        &["check", "android", "--host-pack", "pack"],
        &[
            "build",
            "android",
            "--profile",
            "play",
            "--release",
            "--plan",
        ],
    ] {
        let issues = findings(dir, args);
        assert!(
            issues
                .iter()
                .any(|s| s.contains("Android dataActor") && s.contains("standalone APK")),
            "{args:?} {issues:?}"
        );
    }
    let installed = Command::new(exact_bin())
        .current_dir(dir)
        .env("EXACT_TOOLCHAIN_ROOT", dir)
        .args(["check", "android", "--json"])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&installed.stdout);
    assert!(said.contains("source checkout"), "{said}");
}

#[test]
fn seeded_data_actor_delivery() {
    let root = actor_socket_app("wss://a.example.test", true);
    fs::write(root.path().join("delivery.json"), "{}").unwrap();
    for host in ["ios", "macos", "android"] {
        refused(root.path(), host, "delivery.json or dataActor");
    }
}

fn actor_socket_app(grant: &str, active: bool) -> TempDir {
    let root = TempDir::new().unwrap();
    let dir = root.path();
    fs::write(dir.join("app.contract"), APP).unwrap();
    fs::write(
        dir.join("app.json"),
        json!({
            "app":{"id":"com.example.counter","name":"Counter"},
            "dataActor":{"scope":"session-reset","sources":["count"]}
        })
        .to_string(),
    )
    .unwrap();
    let value = match (active, grant) {
        (false, _) => "1",
        (_, "wss://a.example.test") => r#"new WebSocket("wss://a.example.test").readyState"#,
        _ => r#"new WebSocket("ws://a.example.test").readyState"#,
    };
    fs::write(
        dir.join("app.ts"),
        format!(
            r#"export const grants = "net.websocket {grant}"
export function count() {{ return {value} }}"#
        ),
    )
    .unwrap();
    root
}

#[test]
fn seeded_data_actor_socket() {
    for (grant, active) in [
        ("ws://a.example.test", true),
        ("ws://*.example.test", true),
        ("ws:", true),
        ("local-network", true),
        ("wss://a.example.test", true),
        ("ws://a.example.test", false),
    ] {
        let secure = grant.starts_with("wss:");
        let root = actor_socket_app(grant, active);
        let dir = root.path();
        let origin = active && grant.ends_with("://a.example.test");
        if origin {
            assert!(findings(dir, &["check", "macos"]).is_empty(), "{grant}");
        }
        let commands = [
            &["check", "ios", "--release"][..],
            &["check", "macos", "--release"],
            &["build", "ios", "--release", "--plan"],
            &[
                "build",
                "ios",
                "--release",
                "--plan",
                "--profile",
                "app-store",
            ],
            &[
                "build",
                "ios",
                "--release",
                "--plan",
                "--profile",
                "app-drop",
            ],
            &["build", "macos", "--release", "--plan"],
            &[
                "build",
                "macos",
                "--release",
                "--plan",
                "--profile",
                "app-store",
            ],
        ];
        for args in &commands[..if origin { commands.len() } else { 2 }] {
            let out = exact_cli::run(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>(), dir);
            if !secure {
                assert!(
                    out.findings.iter().any(
                        |d| d.message.contains("net.websocket") && d.message.contains("wss://")
                    ),
                    "{args:?} {grant} active={active}: {:?}",
                    out.findings
                );
            } else {
                assert!(out.findings.is_empty(), "{:?}", out.findings);
                if args.contains(&"macos") && args.contains(&"app-store") {
                    let plan = &out.result;
                    assert!(
                        plan["entitlements"]
                            .as_str()
                            .unwrap()
                            .contains("com.apple.security.network.client"),
                        "{plan}"
                    );
                    let blockers = plan["blockers"].to_string();
                    assert!(
                        blockers.contains("categories")
                            && blockers.contains("--installer-identity"),
                        "{blockers}"
                    );
                }
            }
        }
    }
}

#[cfg(not(windows))]
#[test]
fn android_actor_refuses_direct_imports() {
    let root = TempDir::new().unwrap();
    let dir = root.path();
    let write = |name: &str, text: &str| fs::write(dir.join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"name":"Counter","id":"dev.exact.counter"},"dataActor":{"scope":"session-reset","sources":["count"]}}"#,
    );
    write(
        "app.contract",
        &APP.replace(
            "component App:",
            "component App:\n  resource b = banner() as shape string else empty()",
        ),
    );
    write(
        "app.rs",
        r#"#[derive(Default)]
struct Mixed;
exact_app::export!(Mixed: banner; scale);
impl Mixed {
    async fn banner(&self) -> Result<String, exact_app::Error> { Ok("hello".into()) }
}
fn scale(x: f64) -> f64 { x * 10.0 }
"#,
    );
    for (module, name, value) in [
        ("exact:app", "scale", "scale(1)"),
        ("exact:table", "table", "table ? 1 : 0"),
    ] {
        write(
            "app.ts",
            &format!(
                r#"import {{ {name} }} from "{module}";
export function count() {{ return {value} }}"#
            ),
        );
        refused(
            dir,
            "android",
            &format!("Android dataActor cannot import {module}"),
        );
    }
}
