use std::process::Command;

#[test]
fn private_maps_follow_grouped_modules_without_changing_publication() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let app = root.join("sample");
    std::fs::create_dir(&app).unwrap();
    let write = |path: &str, text: &str| std::fs::write(app.join(path), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"dev.example.maps","name":"Maps"}}"#,
    );
    write(
        "app.ts",
        "import {score} from './café%20'\nexport function rate(s: string) {return score(s)}",
    );
    write(
        "café%20.ts",
        "export function score(s: string): number {return s.length}",
    );
    let contract = "component App:\n  state draft = \"sample\"\n  resource points = rate(draft) as shape number else empty()\n  view:\n    text `${points}`\n";
    write("app.contract", contract);
    let compare = || {
        let output = tempfile::tempdir_in(root).unwrap();
        let root = output.path();
        let run = |dir: &str, maps: bool| {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_exact"));
            cmd.args(["--static-web", "build"])
                .arg(&app)
                .arg("--out")
                .arg(root.join(dir))
                .arg("--json");
            if maps {
                cmd.arg("--map");
            }
            let output = cmd.output().unwrap();
            let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert!(output.status.success(), "{}", report["findings"]);
            report
        };
        let plain = run("plain", false);
        let mapped = run("mapped", true);
        assert!(plain["result"].get("app_source_maps").is_none());
        assert_eq!(
            plain["receipt"]["input"]["inputs_sha256"],
            mapped["receipt"]["input"]["inputs_sha256"]
        );
        assert_eq!(plain["result"]["files"], mapped["result"]["files"]);
        let maps = mapped["result"]["app_source_maps"].as_object().unwrap();
        for file in mapped["result"]["files"].as_array().unwrap() {
            let name = file["file"].as_str().unwrap();
            let published = std::fs::read(root.join("mapped").join(name)).unwrap();
            assert_eq!(
                published,
                std::fs::read(root.join("plain").join(name)).unwrap(),
                "{name}"
            );
            if let Some(record) = maps.get(name) {
                use sha2::{Digest, Sha256};
                assert!(!std::str::from_utf8(&published)
                    .unwrap()
                    .contains("sourceMappingURL"));
                assert!(!root.join("mapped").join(format!("{name}.map")).exists());
                assert_eq!(
                    record["sha256"],
                    format!("{:x}", Sha256::digest(&published))
                );
                assert_eq!(record["map"]["version"], 3);
                assert!(record["map"].get("sourcesContent").is_none());
            }
        }
        for asset in maps.keys() {
            assert!(root.join("mapped").join(asset).is_file(), "{asset}");
        }
        maps.clone()
    };
    let maps = compare();
    assert_eq!(maps.len(), 2);
    for (asset, record) in maps {
        assert!(asset.starts_with("assets/app.") && asset.ends_with(".mjs"));
        let source = if asset.ends_with("/m0.mjs") {
            "app.ts"
        } else {
            "café%20.ts"
        };
        assert_eq!(record["map"]["sources"], serde_json::json!([source]));
    }

    if exact_js_ts_build::Tools::resolve().is_err() {
        eprintln!("skipping the account bundle case without the TypeScript tools");
        return;
    }
    write(
        "app.json",
        include_str!("../../web/tests/auth-cookie/app.json"),
    );
    write("app.contract", &contract.replace("component App:", "type Account = { state: string, subject: string, error: string, }\ncomponent App:\n  resource session = exactAccount() as shape Account"));
    let bundled = compare();
    assert_eq!(bundled.len(), 1);
    let sources = bundled.values().next().unwrap()["map"]["sources"]
        .as_array()
        .unwrap();
    for name in ["app.ts", "café%20.ts"] {
        assert!(sources.iter().any(|source| source == name));
    }
}

#[test]
fn a_private_map_refusal_keeps_the_requested_map_in_the_suggested_command() {
    let temp = tempfile::tempdir().unwrap();
    let out = temp.path().join("site");
    let output = Command::new(env!("CARGO_BIN_EXE_exact"))
        .args(["--static-web", "build", "app", "--map", "--out"])
        .arg(&out)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(!out.exists());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("outside the published directory"));
    assert!(text.contains("exact --static-web build APP --out DIRECTORY --map --json"));
    assert!(text.contains("web/REFERENCE.md#private-typescript-source-maps"));
}

#[test]
fn emit_plan_writes_the_decodable_plan_of_the_published_site() {
    let temp = tempfile::tempdir().unwrap();
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/hello");
    let run = |out: &str, plan: &std::path::Path| {
        let output = Command::new(env!("CARGO_BIN_EXE_exact"))
            .args(["--static-web", "build"])
            .arg(&app)
            .arg("--out")
            .arg(temp.path().join(out))
            .arg("--json")
            .env("EXACT_EMIT_PLAN", plan)
            .output()
            .unwrap();
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        (output.status.code(), report)
    };
    let plain = run("plain", "".as_ref());
    assert_eq!(plain.0, Some(0));
    let plan = temp.path().join("new/app.plan");
    let emitted = run("emitted", &plan);
    assert_eq!(emitted.0, Some(0));
    assert_eq!(plain.1["result"]["files"], emitted.1["result"]["files"]);
    assert_eq!(
        plain.1["receipt"]["input"]["inputs_sha256"],
        emitted.1["receipt"]["input"]["inputs_sha256"]
    );
    let decoded = exact_plan::Plan::decode(&std::fs::read(&plan).unwrap()).unwrap();
    assert!(decoded.strings.iter().any(|text| text == "Hello world"));

    // Neither refusal publishes a site or changes the one that is there.
    let inside = temp.path().join("emitted/app.plan");
    let refused = run("emitted", &inside);
    assert_eq!(refused.0, Some(3));
    assert!(refused.1["findings"][0]["message"]
        .as_str()
        .unwrap()
        .contains("inside the output directory"));
    assert!(!inside.exists());
    let unwritable = run("unpublished", temp.path());
    assert_eq!(unwritable.0, Some(3));
    assert!(!temp.path().join("unpublished").exists());
    assert_eq!(run("emitted", &plan).0, Some(0));
}

#[test]
fn a_build_without_bun_reports_its_brotli_counts() {
    let temp = tempfile::tempdir().unwrap();
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/hello");
    let output = Command::new(env!("CARGO_BIN_EXE_exact"))
        .arg("--static-web")
        .env("PATH", temp.path())
        .arg("build")
        .arg(app)
        .arg("--out")
        .arg(temp.path().join("site"))
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(result["findings"].as_array().unwrap().is_empty());
    let files = result["result"]["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    for file in files {
        assert!(file["brotli"].as_u64().unwrap() > 0);
        assert!(temp
            .path()
            .join("site")
            .join(file["file"].as_str().unwrap())
            .is_file());
    }
}

#[test]
fn binary_returns_one_envelope_with_the_matching_exit_code() {
    let temp = tempfile::tempdir().unwrap();
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/hello");
    let out = temp.path().join("site");
    // A build replaces the site that the last build wrote, and nothing else.
    for expected in [0, 0, 3] {
        if expected == 3 {
            std::fs::write(out.join("notes.txt"), "mine").unwrap();
        }
        let output = Command::new(env!("CARGO_BIN_EXE_exact"))
            .arg("--static-web")
            .args([
                "build",
                app.to_str().unwrap(),
                "--out",
                out.to_str().unwrap(),
                "--json",
            ])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(expected));
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["envelope"], 1);
        assert_eq!(result["exit_code"], expected);
        assert_eq!(result["receipt"]["argv"][0], "build");
    }
    assert_eq!(
        std::fs::read_to_string(out.join("notes.txt")).unwrap(),
        "mine"
    );
    let output = Command::new(env!("CARGO_BIN_EXE_exact"))
        .arg("--static-web")
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["verdict"], "usage");
    assert_eq!(result["findings"][0]["id"], "web.usage");
}

#[test]
fn seeded_static_web_agent_manifest_flag_is_opt_in() {
    let temp = tempfile::tempdir().unwrap();
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/hello");
    let default_out = temp.path().join("default-site");
    let manifest_out = temp.path().join("manifest-site");
    let prev_out = temp.path().join("manifest-dev-site");

    // 1. Default build omits .well-known/exact-agent.json.
    let def = Command::new(env!("CARGO_BIN_EXE_exact"))
        .arg("--static-web")
        .args([
            "build",
            app.to_str().unwrap(),
            "--out",
            default_out.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(def.status.code(), Some(0));
    assert!(!default_out.join(".well-known/exact-agent.json").exists());

    // 2. Opt-in --agent-manifest emits .well-known/exact-agent.json with 0 B delta on route files.
    let with_manifest = Command::new(env!("CARGO_BIN_EXE_exact"))
        .arg("--static-web")
        .args([
            "build",
            app.to_str().unwrap(),
            "--out",
            manifest_out.to_str().unwrap(),
            "--agent-manifest",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(with_manifest.status.code(), Some(0));
    let sidecar_path = manifest_out.join(".well-known/exact-agent.json");
    assert!(sidecar_path.is_file());
    let sidecar: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&sidecar_path).unwrap()).unwrap();
    assert_eq!(sidecar["schema_version"], 1);
    assert!(sidecar["manifest_digest"].as_str().unwrap().len() == 64);

    // Every default file matches byte-for-byte (0 B route HTML/CSS/JS growth).
    let def_json: serde_json::Value = serde_json::from_slice(&def.stdout).unwrap();
    for entry in def_json["result"]["files"].as_array().unwrap() {
        let rel = entry["file"].as_str().unwrap();
        assert_eq!(
            std::fs::read(default_out.join(rel)).unwrap(),
            std::fs::read(manifest_out.join(rel)).unwrap(),
            "default file `{rel}` changed when --agent-manifest was enabled"
        );
    }

    // 3. Compatible with --dev and --previous.
    let dev_prev = Command::new(env!("CARGO_BIN_EXE_exact"))
        .arg("--static-web")
        .args([
            "build",
            app.to_str().unwrap(),
            "--out",
            prev_out.to_str().unwrap(),
            "--dev",
            "--previous",
            manifest_out.to_str().unwrap(),
            "--agent-manifest",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(dev_prev.status.code(), Some(0));
    assert!(prev_out.join(".well-known/exact-agent.json").is_file());

    // 4. Repeated --agent-manifest and --fragment + --agent-manifest fail closed (exit 2).
    for bad_args in [
        vec![
            "build",
            app.to_str().unwrap(),
            "--out",
            temp.path().join("bad1").to_str().unwrap(),
            "--agent-manifest",
            "--agent-manifest",
            "--json",
        ],
        vec![
            "build",
            app.to_str().unwrap(),
            "--out",
            temp.path().join("bad2").to_str().unwrap(),
            "--fragment",
            "mount",
            "--agent-manifest",
            "--json",
        ],
    ] {
        let bad = Command::new(env!("CARGO_BIN_EXE_exact"))
            .arg("--static-web")
            .args(&bad_args)
            .output()
            .unwrap();
        assert_eq!(bad.status.code(), Some(2));
        let parsed: serde_json::Value = serde_json::from_slice(&bad.stdout).unwrap();
        assert_eq!(parsed["verdict"], "usage");
    }
}

#[test]
fn exact_build_web_writes_site_and_artifacts_and_refuses_missing_app() {
    let temp = tempfile::tempdir().unwrap();
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/hello");

    // `exact build web --out DIR` actually builds the static site and reports real artifacts.
    let out = temp.path().join("site");
    let built = Command::new(env!("CARGO_BIN_EXE_exact"))
        .current_dir(&app)
        .args(["build", "web", "--out", out.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert_eq!(
        built.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr)
    );
    let parsed: serde_json::Value = serde_json::from_slice(&built.stdout).unwrap();
    assert_eq!(parsed["verdict"], "pass");
    assert!(
        !parsed["artifacts"].as_array().unwrap().is_empty(),
        "exact build web must report written artifacts: {parsed}"
    );
    assert!(
        out.join("index.html").is_file(),
        "index.html must be written"
    );

    // A release build reports how each route loads.
    let app = temp.path().join("routed");
    std::fs::create_dir(&app).unwrap();
    let manifest = r#"{"app":{"id":"dev.example.routed","name":"Routed"}}"#;
    std::fs::write(app.join("app.json"), manifest).unwrap();
    let source = "routes nav:\n  home \"/\" render=build:\n    admin \"/admin\" render=build\ncomponent App:\n  view:\n    column:\n      if top(nav).name == \"home\":\n        text \"Home\"\n      if top(nav).name == \"admin\":\n        text \"Admin\"\n";
    std::fs::write(app.join("app.contract"), source).unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_exact"))
        .current_dir(&app)
        .args(["build", "web", "--release", "--out", "site", "--json"])
        .output()
        .unwrap();
    let parsed: serde_json::Value = serde_json::from_slice(&built.stdout).unwrap();
    assert_eq!(
        parsed["result"]["route_loading"],
        serde_json::json!({"separate": ["admin"], "not_separate": {"home": {"kind": "always_open"}}}),
        "{parsed}"
    );

    // `exact build web --plan` accepts the app without writing files.
    let plan_out = temp.path().join("plan-out");
    let planned = Command::new(env!("CARGO_BIN_EXE_exact"))
        .current_dir(&app)
        .args(["build", "web", "--plan", "--out"])
        .arg(&plan_out)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(planned.status.code(), Some(0));
    assert!(!plan_out.exists(), "--plan must not write output files");

    // `exact build web` in a directory without an app must fail loudly rather than passing silently.
    let empty = temp.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    let refused = Command::new(env!("CARGO_BIN_EXE_exact"))
        .current_dir(&empty)
        .args(["build", "web", "--out"])
        .arg(temp.path().join("empty-out"))
        .arg("--json")
        .output()
        .unwrap();
    assert_ne!(refused.status.code(), Some(0), "missing app must refuse");
}

#[test]
fn a_web_build_plan_refuses_the_source_that_the_build_refuses() {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_exact"))
            .current_dir(app.path())
            .args(["build", "web", "--json"])
            .args(args)
            .output()
            .unwrap();
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        (output.status.code(), report["findings"].clone())
    };
    let source = |text: &str| format!("component App:\n  view:\n    column:\n      text {text}\n");
    write(
        "app.json",
        r#"{"app":{"id":"dev.example.planned","name":"Planned"}}"#,
    );
    write("app.contract", &source("missing"));
    for flavor in [&[][..], &["--release"]] {
        let (code, findings) = run(&[flavor, &["--plan"]].concat());
        assert_eq!(code, Some(1), "{findings}");
        assert_eq!(findings[0]["range"]["file"], "app.contract", "{findings}");
        assert_eq!(findings[0]["range"]["line"], 4, "{findings}");
        assert_eq!((code, findings), run(flavor));
    }
    write("app.contract", &source("\"Hi\""));
    assert_eq!(run(&["--plan"]), (Some(0), serde_json::json!([])));
    write("app.json", "{");
    let (code, findings) = run(&["--plan"]);
    assert_eq!(code, Some(1), "{findings}");
    assert_eq!((code, findings), run(&[]));
}

#[test]
fn seeded_typescript_tools_that_cannot_install_or_start_are_no_fault_of_the_app() {
    use exact_toolchain::{component_entry, Component, AIRGAPPED_ORIGIN, TARGET};
    use std::{fs, path::Path};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let write = |name: &str, bytes: &[u8]| {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    };
    let copy = |from: &str, to: &str, names: &[&str]| {
        let from = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../apps")
            .join(from);
        for name in names {
            write(&format!("{to}/{name}"), &fs::read(from.join(name)).unwrap());
        }
    };
    let trusted = |app: &str| {
        let path = root.join(app).join("app.json");
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        manifest["modules"] = serde_json::json!(["app-sources"]);
        fs::write(path, manifest.to_string()).unwrap();
    };
    let data = ["app.contract", "app.json", "app.ts"];
    // app.ts is checked, bundled as a browser module, or linked to a local module.
    copy("web-fixture/data", "checked", &data);
    copy("web-fixture/data", "bundled", &data);
    trusted("bundled");
    copy("process-identity", "local", &data);
    let module = [
        "modules/diagnostics/module.contract",
        "modules/diagnostics/web/index.mjs",
    ];
    copy("process-identity", "local", &module);
    // Without app.ts, only the module itself needs the bundler.
    write(
        "provider/modules/item-code/module.contract",
        include_bytes!("fixtures/item-code/module.contract"),
    );
    write(
        "provider/modules/item-code/web/index.mjs",
        include_bytes!("fixtures/item-code/index.mjs"),
    );
    write(
        "provider/app.contract",
        b"use normalize from \"local/item-code\"\ncomponent App:\n  state code = \"a\"\n  mutation answer as shape string then finish\n  action look:\n    send answer = normalize(value=code)\n  action finish:\n    code = \"b\"\n  view:\n    button \"Look\" press=look\n",
    );
    write(
        "provider/app.json",
        br#"{"name": "Provider", "app": {"name": "Provider", "id": "com.example.provider"}, "packages": ["local/item-code"]}"#,
    );
    // A page account bundles app.ts, or its own web entry.
    let contract = "type Account = { state: string, subject: string, error: string, }\ncomponent App:\n  state draft = \"sample\"\n  resource session = exactAccount() as shape Account\n  resource points = rate(draft) as shape number else empty()\n  view:\n    text `${points}`\n";
    for app in ["account", "entry"] {
        write(&format!("{app}/app.contract"), contract.as_bytes());
        write(
            &format!("{app}/app.json"),
            include_bytes!("../../web/tests/auth-cookie/app.json"),
        );
        write(
            &format!("{app}/app.ts"),
            b"export function rate(s: string): number { return s.length }",
        );
    }
    trusted("entry");
    write(
        "entry/modules/web/index.mjs",
        b"export function implementation() { return { rate: () => 1 }; }",
    );

    fs::create_dir(root.join("origin")).unwrap();
    let core = |parts: serde_json::Value| {
        let entry = component_entry(Component::Core, TARGET);
        let manifest = serde_json::json!({
            "version": 2, "commit": "a".repeat(40), "component": "core", "target": TARGET,
            "files": {(entry): {"sha256": "b".repeat(64), "bytes": 1, "executable": true}},
            "parts": parts
        });
        write("cache/core/manifest.json", manifest.to_string().as_bytes());
    };
    let run = |app: &str, tools: &str, args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_exact"))
            .current_dir(root.join(app))
            .args(args)
            .arg("--json")
            .env_remove("EXACT_TOOLCHAIN_APP")
            .env("EXACT_TS_TOOLS_DIR", root.join(tools))
            .env_remove("EXACT_TS_CHECKER")
            // An unpinned build needs a valid selection to reach the broken executable.
            // A pinned build and a check without bundling ignore the selection.
            .env(
                "EXACT_TS_BUNDLER",
                if tools == "broken" { "" } else { "invalid" },
            )
            .env("EXACT_TOOLCHAIN_ROOT", root.join("cache/core"))
            .env("EXACT_TOOLCHAIN_ORIGIN", root.join("origin"))
            .env(AIRGAPPED_ORIGIN, root.join("origin"))
            .output()
            .unwrap();
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        (output.status.code(), report["findings"][0]["id"].clone())
    };
    let refused = |tools: &str, id: &str| {
        let expected = (Some(3), serde_json::json!(id));
        for app in [
            "checked", "bundled", "local", "provider", "account", "entry",
        ] {
            let publish = ["--static-web", "build", ".", "--out", "../site"];
            assert_eq!(run(app, tools, &publish), expected, "{app}");
            assert!(!root.join("site").exists(), "{app}");
        }
        assert_eq!(run("checked", tools, &["check", "web"]), expected);
    };

    core(serde_json::json!({}));
    let skipped = (Some(0), serde_json::json!("web.ts-check-skipped"));
    assert_eq!(run("checked", "absent", &["check", "web"]), skipped);
    for name in ["broken/bin/esbuild", "broken/lib/tsc"] {
        write(
            &format!("{name}{}", std::env::consts::EXE_SUFFIX),
            b"no program",
        );
    }
    write(
        &format!("checker/lib/tsc{}", std::env::consts::EXE_SUFFIX),
        b"no program",
    );
    assert_eq!(
        run("checked", "checker", &["check", "web"]),
        (Some(3), serde_json::json!("toolchain.execute"))
    );
    refused("broken", "toolchain.execute");
    // The origin holds no archive for the tools that this core pins.
    core(serde_json::json!({
        "typescript": {"sha256": "c".repeat(64), "archive_bytes": 1}
    }));
    refused("absent", "toolchain.archive-unavailable");
}

#[test]
fn dev_reports_publication_after_lowering_only_on_request() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"test.gallery","name":"Gallery"},"web_routes":{"client_shell":true}}"#,
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        r#"routes nav:
  home "/" Home
  story "/story" Story
component App:
  view:
    main:
      outlet
component Home:
  view:
    link "Gallery" href="/story"
component Story:
  state n = 0
  action add:
    n = n + 1
  view:
    button n.toString() press=add
"#,
    )
    .unwrap();
    let build = |setting| {
        let output = Command::new(env!("CARGO_BIN_EXE_exact"))
            .current_dir(app.path())
            .args(["dev", "web", "--once", "--no-interactive"])
            .env("EXACT_FRAMING_CENSUS", setting)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stderr).unwrap()
    };
    assert!(!build("1").contains("EXACT_FRAMING_PROGRESS"));
    let log = build("progress");
    let mut events = vec![];
    for line in log.lines() {
        let Some(json) = line.strip_prefix("EXACT_FRAMING_PROGRESS ") else {
            continue;
        };
        let row: serde_json::Value = serde_json::from_str(json).unwrap();
        let end = row["ended"].is_string();
        let name = row[if end { "ended" } else { "phase" }]
            .as_str()
            .unwrap_or("");
        if !name.starts_with("web_") {
            continue;
        }
        assert_eq!(row["provisional"], true);
        if cfg!(any(target_os = "macos", target_os = "linux")) {
            let rss = row["rss_mib"].as_u64().unwrap();
            assert!(
                rss > 0 && row["peak_rss_mib"].as_u64().unwrap() >= rss,
                "{row}"
            );
        }
        if end {
            assert!(row["ms"].is_u64());
            let key = match name {
                "web_prepare" => "routes",
                "web_views" => "views",
                "web_regions" => "files",
                "web_documents" => "documents",
                "web_assets" => "bytes",
                _ => panic!("{row}"),
            };
            assert!(row[key].as_u64() > Some(0), "{row}");
        }
        events.push((name.to_owned(), end));
    }
    let expected = [
        "web_prepare",
        "web_views",
        "web_regions",
        "web_documents",
        "web_assets",
    ];
    assert_eq!(
        events,
        expected
            .into_iter()
            .flat_map(|name| [(name.to_owned(), false), (name.to_owned(), true)])
            .collect::<Vec<_>>(),
        "{log}"
    );
}

#[test]
fn dev_writes_contract_costs_beside_the_app() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"dev.example.costs","name":"Costs"}}"#,
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        "component App:\n  view:\n    text \"ok\"\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_exact"))
        .current_dir(app.path())
        .args(["dev", "web", "--once", "--json", "--costs", "costs.jsonl"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["result"]["rebuilds"], 1);
    let text = std::fs::read_to_string(app.path().join("costs.jsonl")).unwrap();
    let total: serde_json::Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    assert_eq!(total["kind"], "total");
    assert_eq!(total["nodes"], 1);
}

/// A native host stores the repeated bodies of a large plan once. The costs are those of what it
/// stores.
#[test]
fn contract_costs_measure_the_plan_that_a_native_host_stores() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"dev.example.costs","name":"Costs"}}"#,
    )
    .unwrap();
    let mut source = String::from("component App:\n  state kind = \"k1\"\n  view:\n    column:\n");
    for i in 0..40 {
        let arms: Vec<_> = (0..40)
            .map(|arm| {
                format!(
                    "(kind.toLowerCase() == \"k{arm}\" && kind != \"card-{i}\" ? {i} * 7 : {arm})"
                )
            })
            .collect();
        source += &format!("      Meter(level=({}))\n", arms.join(" + "));
    }
    source += "component Meter(level: number):\n  view:\n    text `${level}`\n";
    let entry = app.path().join("app.contract");
    std::fs::write(&entry, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_exact"))
        .current_dir(app.path())
        .args(["check", "ios", "--json"])
        .env("EXACT_COMPONENT_COSTS", app.path().join("costs.jsonl"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let compiled = contract::compile_path_ported_for_target(&entry, "ios").unwrap();
    let contract::PortCompiled::Ordinary(plan, _) = compiled else {
        panic!("no collection was declared");
    };
    assert!(plan.shares_code_shapes());
    let text = std::fs::read_to_string(app.path().join("costs.jsonl")).unwrap();
    let total: serde_json::Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    assert_eq!(total["bytes"], plan.encode().len());
}

#[cfg(any(target_os = "macos", all(target_os = "linux", target_env = "gnu")))]
#[test]
fn publication_holds_only_the_selected_plan_and_its_sources() {
    #[cfg(target_os = "linux")]
    if exact_op::memory::usage().is_none() {
        eprintln!("The host lacks mallinfo2 or process memory totals");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    std::fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"test.publish","name":"Publish"}}"#,
    )
    .unwrap();
    let measure = |calls| {
        let source = format!(
            r#"component App:
  state count = 0
  action add:
    count = count + 1
  view:
    column:
      text count.toString()
{}component Control(loading: bool, pressIt: action):
  provide:
    busy = loading
  view:
    button press=pressIt:
      if loading:
        column:
{}      else:
        text "Open"
"#,
            "      Control(loading=false, pressIt=add)\n".repeat(calls),
            "          text \"Loading\"\n".repeat(32),
        );
        std::fs::write(app.join("app.contract"), &source).unwrap();
        let plan = app.join("output.plan");
        let output = Command::new(env!("CARGO_BIN_EXE_exact"))
            .current_dir(app)
            .args(["dev", "web", "--once", "--no-interactive"])
            .env("EXACT_FRAMING_CENSUS", "progress")
            .env("EXACT_EMIT_PLAN", &plan)
            .output()
            .unwrap();
        let log = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success(), "{log}");
        let rows: Vec<serde_json::Value> = log
            .lines()
            .filter_map(|line| line.strip_prefix("EXACT_FRAMING_PROGRESS "))
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let boundaries: Vec<_> = rows
            .iter()
            .filter(|r| r["boundary"] == "web_publish")
            .collect();
        assert_eq!(boundaries.len(), 1, "{log}");
        let row = boundaries[0];
        let kept = row["kept"].as_u64().unwrap();
        assert!(kept >= calls as u64 && kept <= 16_384, "{row}");
        let nodes = row["nodes"].as_u64().unwrap();
        assert!(nodes <= 3 * calls as u64 + 2, "{row}");
        assert!(rows
            .iter()
            .any(|r| r["ended"] == "lower" && r["nodes"].as_u64().unwrap() > 10 * nodes));
        assert!(row["footprint_bytes"].as_u64().unwrap() > 0);
        let bytes = plan.metadata().unwrap().len()
            + source.len() as u64
            + nodes * std::mem::size_of::<contract_lower::NodeSite>() as u64;
        (row["live_bytes"].as_u64().unwrap(), bytes)
    };
    // Allow for the decoded plan, instance records and cached parses above
    // the fixed process cost. The omitted arm alone has ten times as
    // many nodes as the final plan.
    let (base, _) = measure(2);
    for calls in [64, 128] {
        let (live, bytes) = measure(calls);
        assert!(
            live > base && live <= base + 6 * bytes,
            "{calls} calls, {live} live, {base} fixed, {bytes} plan and source records"
        );
    }
}

#[test]
fn web_build_and_dev_report_the_compiler_budget() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"dev.example.limit","name":"Limit"}}"#,
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        "component App:\n  view:\n    column:\n      text \"ok\"\n",
    )
    .unwrap();
    for args in [
        &["check"][..],
        &["dev", "web", "--once", "--max-memory", "64GiB"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_exact"))
            .current_dir(app.path())
            .args(args)
            .arg("--json")
            .env("EXACT_COMPILER_MAX_SITES", "1")
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
    }
    for (verb, host, options, unit) in [
        #[cfg(not(windows))]
        ("build", "ios", &["--plan", "--max-sites", "1"][..], "sites"),
        (
            "build",
            "tvos",
            &["--sdk", "simulator", "--max-sites", "1"][..],
            "sites",
        ),
        (
            "build",
            "web",
            &["--out", "site", "--max-sites", "1"][..],
            "sites",
        ),
        (
            "dev",
            "web",
            &["--once", "--max-memory", "1KiB"][..],
            "bytes",
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_exact"))
            .current_dir(app.path())
            .args([verb, host, "--json"])
            .args(options)
            .output()
            .unwrap();
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.code(), Some(1), "{report}");
        let error = &report["findings"][0];
        assert_eq!(error["id"], "compile-budget", "{report}");
        assert_eq!(error["budget"]["unit"], unit);
        assert!(error["message"].as_str().unwrap().contains("--max-"));
        assert!(!app.path().join("site/index.html").exists());
    }
}

#[cfg(unix)]
#[test]
fn a_path_that_is_not_utf8_is_refused_by_name() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let temp = tempfile::tempdir().unwrap();
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/hello");
    let output = Command::new(env!("CARGO_BIN_EXE_exact"))
        .args(["--static-web", "build"])
        .arg(app)
        .arg("--out")
        .arg(temp.path().join(OsStr::from_bytes(b"site-\xff")))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let text = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
    assert!(text.contains("site-\u{fffd}"), "{text}");
    assert_eq!(temp.path().read_dir().unwrap().count(), 0);
}

/// A site of 60 routes with `shell` on each page and `last` on the last one. The state of `Dot`
/// stands in a constant condition, so the check of the whole plan refuses a `Mark`. The second
/// check, which gives the state to the page, accepts it.
fn constant_arm_site(shell: &str, last: &str) -> String {
    let mut routes = String::from("routes nav:\n  p0 \"/\" render=build\n");
    let mut view = String::from("      if top(nav).name == \"p0\":\n        text \"Page 0\"\n");
    for i in 1..60 {
        routes += &format!("  p{i} \"/p{i}\" render=build\n");
        view += &format!("      elif top(nav).name == \"p{i}\":\n        text \"Page {i}\"\n");
    }
    format!(
        r#"{routes}component App:
  view:
    main:
{shell}{view}{last}component Mark:
  view:
    svg viewBox="0 0 24 24":
      if true:
        Dot()
component Dot:
  state inks = ["red", "blue"]
  view:
    circle r=3 fill=(first(inks) ?? "red")
"#
    )
}

/// The result of `exact check web`, and the findings and steps of the web build in the order of
/// its progress records.
fn check_progress(source: &str, jobs: &str) -> (serde_json::Value, Vec<serde_json::Value>) {
    web_progress(source, &["check", "web", "--jobs", jobs, "--json"])
}

fn web_progress(source: &str, args: &[&str]) -> (serde_json::Value, Vec<serde_json::Value>) {
    let app = tempfile::tempdir().unwrap();
    let manifest = r#"{"app":{"id":"test.progress","name":"Progress"}}"#;
    std::fs::write(app.path().join("app.json"), manifest).unwrap();
    std::fs::write(app.path().join("app.contract"), source).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_exact"));
    if args.contains(&"--progress") {
        command.env_remove("EXACT_FRAMING_CENSUS");
    } else {
        command.env("EXACT_FRAMING_CENSUS", "progress");
    }
    let output = command.current_dir(app.path()).args(args).output().unwrap();
    let rows = String::from_utf8(output.stderr).unwrap();
    let rows = (rows.lines())
        .filter_map(|line| line.strip_prefix("EXACT_FRAMING_PROGRESS "))
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .filter(|row| {
            let web = |step: &str| row[step].as_str().is_some_and(|s| s.starts_with("web_"));
            row["finding"].is_string() || web("phase") || web("ended")
        })
        .collect();
    (serde_json::from_slice(&output.stdout).unwrap(), rows)
}

/// Whether a finding comes before the second check.
fn tells_first(rows: &[serde_json::Value]) -> bool {
    let finding = rows.iter().position(|row| row["finding"].is_string());
    let again = rows.iter().position(|row| row["phase"] == "web_recheck");
    finding.is_some_and(|finding| again.is_some_and(|again| finding < again))
}

fn documents(rows: &[serde_json::Value]) -> u64 {
    (rows.iter().filter(|row| row["ended"] == "web_views"))
        .map(|row| row["views"].as_u64().expect("a count of documents"))
        .sum()
}

#[test]
fn check_tells_findings_before_it_checks_again() {
    const MARK: &str = "      Mark()\n";
    let label = format!("{MARK}      text \"x\" aria-labelledby=\"missing\"\n");
    let typed = format!("{MARK}      Typed()\n");
    const TYPED: &str = r#"component Typed:
  state effect = ""
  action choose(value: string):
    effect = value
  view:
    column:
      input aria-label="Effect" value=effect change=choose
      view -exact-exit-animation=effect:
        text "Box"
"#;
    // The first refused document on each thread answers for the site. An exit animation must be
    // one of a few words, and the build asks for them before it comes to a document.
    for (shell, what, jobs, again) in [
        (&label, "missing", "1", 1..=1),
        (&label, "missing", "4", 1..=4),
        (&typed, "exit-animation=", "1", 0..=0),
        (&typed, "exit-animation=", "4", 0..=0),
    ] {
        let source = constant_arm_site(shell, "") + TYPED;
        let line = source.lines().position(|line| line.contains(what)).unwrap() + 1;
        let (result, mut rows) = check_progress(&source, jobs);
        assert_eq!(result["verdict"], "findings", "{result:#}");
        assert!(tells_first(&rows), "{rows:#?}");
        let told = rows.iter().find(|row| row["line"] == line);
        let told = told.unwrap_or_else(|| panic!("{rows:#?}"));
        assert_eq!(told["provisional"], true);
        assert_eq!(told["page"].is_string(), what == "missing", "{told}");
        let documents = documents(&rows);
        assert!(again.contains(&(documents - 60)), "{documents}: {rows:#?}");

        // Seeded: a check that says nothing until its end.
        rows.sort_by_key(|row| row["finding"].is_string());
        assert!(!tells_first(&rows));
    }

    let step = |rows: &[serde_json::Value], step: &str| {
        let row = rows.iter().find(|row| row[step] == "web_recheck");
        row.expect("a second check").clone()
    };
    // Only the last page has the mistake, so no other page is checked again.
    let last = "        text \"x\" aria-labelledby=\"missing\"\n";
    let (result, rows) = check_progress(&constant_arm_site(MARK, last), "1");
    assert_eq!(result["verdict"], "findings", "{result:#}");
    assert_eq!(step(&rows, "phase")["documents"], 1);
    assert_eq!(documents(&rows), 61);

    // The second check clears the only finding, which each page has.
    let (result, rows) = check_progress(&constant_arm_site(MARK, ""), "1");
    assert_eq!(result["verdict"], "pass", "{result:#}");
    assert!(tells_first(&rows), "{rows:#?}");
    assert_eq!(step(&rows, "phase")["documents"], 60);
    assert_eq!(step(&rows, "ended")["cleared"], 1);
}

const TWO_PAGES: &str = r#"routes nav:
  home "/" render=build
  shop "/shop" render=build
component App:
  view:
    main:
      svg viewBox="0 0 24 24":
        if true:
          Dot()
      text top(nav).name
component Dot:
  state inks = ["red", "blue"]
  view:
    circle r=3 fill=(first(inks) ?? "red")
"#;

#[test]
fn check_tells_asset_errors_before_retry_even_outside_projection() {
    for (source, views) in [
        // The second check comes to this image before the documents.
        (r#""assets/photo.png""#, 2),
        (r#"`assets/${top(nav).name}.png`"#, 4),
    ] {
        let image = format!(r#"image({source}, alt="Photo")"#);
        let site = TWO_PAGES.replace("text top(nav).name", &image);
        let (result, rows) = check_progress(&site, "1");
        assert_eq!(result["verdict"], "findings", "{result:#}");
        assert!(tells_first(&rows), "{rows:#?}");
        assert_eq!(documents(&rows), views);
        let told = rows.iter().filter(|r| r["finding"] == "web.input-invalid");
        assert_eq!(told.count(), result["findings"].as_array().unwrap().len());
    }
}

/// A site of 20 pages that answer a request each, where `marks` adds lines to some of them.
fn pages_with(marks: &[(usize, &str)]) -> String {
    let mut site = String::from(
        "source count() -> number:\n  url \"https://api.example.com/count\"\nroutes nav:\n",
    );
    let mut view = String::new();
    let mut pages = String::new();
    for i in 0..20 {
        let path = if i == 0 {
            String::new()
        } else {
            format!("p{i}")
        };
        let word = if i == 0 { "if" } else { "elif" };
        site += &format!("  p{i} \"/{path}\" render=build\n");
        view += &format!("      {word} top(nav).name == \"p{i}\":\n        P{i}()\n");
        pages += &format!(
            r#"component P{i}:
  state n = 0
  resource total = count() as shape number else empty()
  action note:
    n = n + 1
  view:
    column:
      text `Page {i} ${{n}} ${{total}}`
      button "Note" press=note
"#
        );
        for (_, mark) in marks.iter().filter(|(page, _)| *page == i) {
            pages += &format!("      {mark}\n");
        }
    }
    format!("{site}component App:\n  view:\n    main:\n{view}{pages}")
}

#[test]
fn check_names_the_mistakes_of_every_page() {
    const LABEL: &str = r#"text "x" aria-labelledby="alpha""#;
    const INK: &str = "text \"omega\" color=`x${n}`";
    const ALPHA: &str = r#"image("assets/alpha.png", alt="x")"#;
    const OMEGA: &str = r#"image("assets/omega.png", alt="x")"#;
    const LINK: &str = "a href=`javascript:${n}alpha`:\n        text \"x\"";
    const CUT: &str = "column cut=note:\n        text \"omega\"";
    let mut runs = Vec::new();
    for (first, last) in [(LABEL, INK), (LINK, CUT), (CUT, LABEL), (ALPHA, OMEGA)] {
        // Two pages of one worker, and two that four workers do not share.
        for at in [(16, 17), (5, 18)] {
            for jobs in ["1", "4"] {
                runs.push((first, last, at, jobs));
            }
        }
    }
    let check = |(first, last, at, jobs): &(&str, &str, (usize, usize), &str)| {
        let source = pages_with(&[(at.0, first), (at.1, last)]);
        let args = ["check", "web", "--release", "--jobs", jobs, "--json"];
        let (result, _) = web_progress(&source, &args);
        assert_eq!(result["verdict"], "findings", "{result:#}");
        let findings = result["findings"].as_array().unwrap();
        // A finding names its mistake in the message or by its line.
        let lines: Vec<_> = source.lines().collect();
        let names = |name: &str| {
            let named = findings.iter().filter(|finding| {
                let line = finding["range"]["line"].as_u64().unwrap_or(0) as usize;
                let mut own = lines[line.saturating_sub(1)..].iter().take(2);
                finding.to_string().contains(name) || own.any(|line| line.contains(name))
            });
            named.count()
        };
        let both = (names("alpha"), names("omega"));
        assert_eq!(both, (1, 1), "{first} {last} {at:?} {jobs}: {findings:#?}");
    };
    std::thread::scope(|scope| {
        for runs in runs.chunks(4) {
            scope.spawn(move || runs.iter().for_each(check));
        }
    });
}

#[test]
fn check_progress_flag_reports_the_retry_on_standard_error() {
    let (result, rows) = web_progress(TWO_PAGES, &["check", "web", "--progress", "--json"]);
    assert_eq!(result["verdict"], "pass", "{result:#}");
    assert!(tells_first(&rows), "{rows:#?}");
}

#[test]
fn dev_tells_findings_and_stops_the_retry_on_the_first_refused_page() {
    let args = ["dev", "web", "--once", "--no-interactive", "--json"];
    let site = TWO_PAGES.replace(
        "text top(nav).name",
        r#"text "x" aria-labelledby="missing""#,
    );
    let (result, rows) = web_progress(&site, &args);
    assert_eq!(result["verdict"], "findings", "{result:#}");
    assert!(tells_first(&rows), "{rows:#?}");
    assert_eq!(documents(&rows), 3);
    assert!(rows.iter().any(|row| row["cleared"] == 0));
}

#[test]
fn dev_still_checks_images_after_the_style_passes() {
    let site = TWO_PAGES.replace(
        "text top(nav).name",
        r#"image(`assets/${top(nav).name}.png`, alt="Photo")"#,
    );
    let (result, rows) = web_progress(
        &site,
        &["dev", "web", "--once", "--no-interactive", "--json"],
    );
    assert_eq!(result["verdict"], "findings", "{result:#}");
    assert_eq!(documents(&rows), 4, "{rows:#?}");
    let first = rows.iter().take_while(|r| r["phase"] != "web_recheck");
    assert_eq!(first.filter(|r| r["finding"].is_string()).count(), 3);
    assert!(rows.iter().any(|row| row["cleared"] == 0));
}
