use super::{run, Files};

#[test]
fn seeded_linux_service_planning_reads_declarations_without_running_rust() {
    let source = br#"use read from "local/meter"
component App:
  mutation reading as shape string
  action start:
    send reading = read(value="sample")
  view:
    button "Read" press=start
"#;
    let mut files: Vec<(&str, &[u8])> = vec![
        ("app.contract", source),
        (
            "app.json",
            br#"{"app":{"id":"org.exact.meter","name":"Meter"},"packages":["local/meter"]}"#,
        ),
        (
            "modules/meter/module.contract",
            b"module:\n  async read(value: string) -> string\n",
        ),
        (
            "modules/meter/linux/lib.rs",
            br#"compile_error!("only a build compiles Rust");"#,
        ),
    ];
    for command in ["exact check linux", "exact build linux --plan"] {
        if command.contains("build") && !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            continue;
        }
        let (out, dir) = run(command, &files);
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        assert!(!dir.0.join("target").exists());
        if command.contains("build") {
            assert_eq!(out.result["build_mode"], "local-cargo");
        }
    }
    let mixed = std::str::from_utf8(source).unwrap().replace(
        "component App:",
        r#"source upload() -> string:
  url "https://meter.example/sample"
  method "POST"

component App:
  mutation receipt as shape string
  action uploadReading:
    send receipt = upload()"#,
    );
    let refused = mixed.replace("https://", "http://");
    files[0].1 = mixed.as_bytes();
    let (out, _) = run("exact check linux", &files);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    files[0].1 = refused.as_bytes();
    let (out, _) = run("exact check linux", &files);
    assert_ne!(out.exit_code, 0);
    assert!(out.findings[0].message.contains("HTTPS"));
    files[0].1 = source;
    files[2].1 = b"module:\n  present read(value: string) -> string\n";
    let (present, dir) = run("exact check linux", &files);
    assert_eq!(present.exit_code, 0, "{:?}", present.findings);
    assert!(!dir.0.join("target").exists());
    files[2].1 =
        b"module:\n  async read(value: string) -> string\n  stream events: string lossless(4)\n";
    let (stream, _) = run("exact check linux", &files);
    assert_ne!(stream.exit_code, 0);
    assert!(
        stream.findings[0].message.contains("Linux has no streams"),
        "{:?}",
        stream.findings
    );
}

#[test]
fn seeded_linux_widget_planning_checks_the_declared_surface() {
    let schema =
        "module:\n  view meter-view:\n    prop prompt: string\n    event entered(value: string)\n";
    let once = format!("{schema}    command clear() once\n");
    let replay = once.replace("once", "replay-safe");
    for (schema, expected) in [(schema, true), (&once, true), (&replay, false)] {
        let files: Files = &[
            (
                "app.contract",
                br#"use meter-view from "local/meter"
component App:
  state status = ""
  action accept(value: string):
    status = value
  view:
    column:
      meter-view prompt="Search" entered=accept width=200 height=44
      text status
"#,
            ),
            (
                "app.json",
                br#"{"app":{"id":"org.exact.meter","name":"Meter"},"packages":["local/meter"]}"#,
            ),
            ("modules/meter/module.contract", schema.as_bytes()),
            (
                "modules/meter/linux/lib.rs",
                br#"compile_error!("check must not run Rust");"#,
            ),
        ];
        let (out, dir) = run("exact check linux", files);
        assert_eq!(out.exit_code == 0, expected, "{:?}", out.findings);
        assert!(!dir.0.join("target").exists());
        if !expected {
            assert!(
                out.findings[0].message.contains("command"),
                "{:?}",
                out.findings
            );
        }
    }
}

#[test]
fn seeded_linux_calls_need_a_matching_typescript_export() {
    let source = include_bytes!("../../../apps/web-fixture/data/app.contract").as_slice();
    let manifest = include_bytes!("../../../apps/web-fixture/data/app.json").as_slice();
    let implementation = include_bytes!("../../../apps/web-fixture/data/app.ts").as_slice();
    let entry = br#"import type { TypeScriptSources } from "./app.contract";
import { countLetters as count } from "./count";
export const countLetters: TypeScriptSources["countLetters"] = count;"#;
    for sample in ["notes/fixtures/local", "notes/release"] {
        let project = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../apps")
            .join(sample);
        let contract = std::fs::read(project.join("app.contract")).unwrap();
        let config = std::fs::read(project.join("app.json")).unwrap();
        let files: Files = &[
            ("app.contract", &contract),
            ("app.json", &config),
            ("app.ts", implementation),
        ];
        let (answer, _) = run("exact check linux", files);
        assert!(
            answer.findings.iter().any(|d| d.message.contains("app.ts")),
            "{answer:?}"
        );
    }
    let tools = exact_js_ts_build::Tools::resolve().is_ok();
    for (module, valid) in [
        (implementation, true),
        (
            b"export const countLetters = (text: string): number => text;",
            false,
        ),
        (b"export const anotherFunction = () => 1;", false),
    ] {
        let files: Files = &[
            ("app.contract", source),
            ("app.json", manifest),
            ("app.ts", entry),
            ("count.ts", module),
        ];
        let (result, project) = run("exact check linux", files);
        assert_eq!(result.exit_code == 0, valid && tools, "{result:?}");
        assert!(!project.0.join("target/exact-linux").exists());
        if !tools {
            assert!(
                result
                    .findings
                    .iter()
                    .any(|d| d.message.contains("EXACT_TS_TOOLS_DIR")),
                "{result:?}"
            );
        }
    }
}

#[test]
fn seeded_linux_account_requires_matching_authority_before_output() {
    let source = include_str!("../../../apps/notes/release/app.contract");
    let manifest = include_str!("../../../apps/notes/release/app.json");
    let cases = [
        (manifest.to_string(), true),
        (manifest.replace(":/oauth", ":/other"), false),
        (manifest.replace("auth.access_token", "wrong.key"), false),
        (manifest.replace("127.0.0.1:8787", "127.0.0.1:8788"), false),
        (manifest.replace("\"auth\":", "\"ignored\":"), false),
    ];
    for (json, valid) in cases {
        let files: Files = &[
            ("app.contract", source.as_bytes()),
            ("app.json", json.as_bytes()),
        ];
        for verb in [
            "check linux",
            "build linux --plan --release",
            "dev linux --once",
        ] {
            if !verb.starts_with("check")
                && (!cfg!(all(target_os = "linux", target_arch = "x86_64"))
                    || valid && verb.starts_with("dev"))
            {
                continue;
            }
            let (answer, dir) = run(&format!("exact {verb}"), files);
            assert_eq!(
                answer.verdict == exact_op::Verdict::Pass,
                valid,
                "{verb} {:?}",
                answer.findings
            );
            if valid && verb.starts_with("build") {
                assert_eq!(answer.result["host"]["runner"], "exact-linux-account");
                assert!(answer.result["host"]["debian_depends"]
                    .as_str()
                    .unwrap()
                    .contains("libsecret-1-0"));
            }
            assert!(!dir.0.join("target/exact-linux").exists());
        }
    }
}

#[test]
fn seeded_linux_admission_precedes_output() {
    let files: Files = &[(
        "app.contract",
        b"component App:\n  view:\n    text \"Ready\"\n",
    )];
    let (checked, _) = run("exact check linux", files);
    assert_eq!(
        checked.verdict,
        exact_op::Verdict::Pass,
        "{:?}",
        checked.findings
    );
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        let (preview, dir) = run("exact build linux --plan", files);
        assert_eq!(
            preview.verdict,
            exact_op::Verdict::Pass,
            "{:?}",
            preview.findings
        );
        assert_eq!(preview.result["target"], "linux");
        assert!(!dir.0.join("target/exact-linux").exists());
    }
    let remote: Files = &[(
        "app.contract",
        b"component App:\n  view:\n    image \"https://image.example/logo.png\"\n",
    )];
    assert_eq!(
        run("exact check linux", remote).0.verdict,
        exact_op::Verdict::Pass
    );
    let unsupported: Files = &[(
        "app.contract",
        b"component App:\n  view:\n    image \"http://image.example/logo.png\"\n",
    )];
    for verb in ["check linux", "build linux --plan", "dev linux --once"] {
        let (answer, dir) = run(&format!("exact {verb}"), unsupported);
        assert_ne!(answer.verdict, exact_op::Verdict::Pass);
        if verb.starts_with("build") {
            assert!(answer
                .findings
                .iter()
                .all(|d| d.id != "build.stamp-refused"));
        }
        assert!(!dir.0.join("target/exact-linux").exists());
        if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            assert!(
                answer.findings.iter().any(|d| d.message.contains("Image")),
                "{verb}: {:?}",
                answer.findings
            );
        }
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn seeded_linux_theme_icons_require_the_svg_loader() {
    for (element, themed) in [
        ("text \"Ready\"", false),
        ("image \"https://image.example/logo.png\"", false),
        ("image \"symbol:sf/star.fill\"", true),
    ] {
        let source = format!("component App:\n  view:\n    {element}\n");
        let files: Files = &[("app.contract", source.as_bytes())];
        let (preview, _) = run("exact build linux --plan", files);
        assert_eq!(
            preview.verdict,
            exact_op::Verdict::Pass,
            "{:?}",
            preview.findings
        );
        let deps = preview.result["host"]["debian_depends"].as_str().unwrap();
        assert_eq!(deps.contains("librsvg2-common"), themed, "{element}");
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn seeded_linux_only_links_capture_for_a_selected_camera_provider() {
    let app = br#"use { enable, lens-finder } from "local/lens"
component App:
  mutation access as shape bool
  action ask:
    send access = enable()
  view:
    column:
      button("Enable", press=ask)
      lens-finder(active=true, width=144, height=144)
"#;
    for camera in [false, true] {
        let grant = if camera {
            "  requires media.camera\n"
        } else {
            ""
        };
        let module = format!("module:\n{grant}  present enable() -> bool\n  view lens-finder:\n    prop active: boolean\n");
        let files: Files = &[
            ("app.contract", app),
            ("app.json",br#"{"app":{"id":"test.lens","name":"Lens"},"packages":["local/lens"],"grants":["media.camera"]}"#),
            ("modules/lens/module.contract",module.as_bytes()),
            ("modules/lens/linux/lib.rs", b""),
        ];
        let (preview, dir) = run("exact build linux --plan", files);
        assert_eq!(
            preview.verdict,
            exact_op::Verdict::Pass,
            "{:?}",
            preview.findings
        );
        let deps = preview.result["host"]["debian_depends"].as_str().unwrap();
        for package in [
            "xdg-desktop-portal",
            "gstreamer1.0-pipewire",
            "gstreamer1.0-plugins-bad",
        ] {
            assert_eq!(deps.contains(package), camera, "{deps}");
        }
        assert!(!dir.0.join("target/exact-linux").exists());
    }
}

#[test]
fn seeded_linux_regions_report_the_private_provider_and_artifact_limit() {
    let files: Files = &[
        (
            "app.json",
            include_bytes!("../../../apps/sdui-demo/app.json"),
        ),
        (
            "app.contract",
            include_bytes!("../../../apps/sdui-demo/app.contract"),
        ),
    ];
    for command in ["exact check linux", "exact build linux --plan"] {
        if command.contains("build") && !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            continue;
        }
        let (out, dir) = run(command, files);
        assert_eq!(out.verdict, exact_op::Verdict::Pass, "{:?}", out.findings);
        let regions = &out.result["regions"];
        assert_eq!(regions["transport"], "private-sample");
        assert_eq!(regions["artifacts"], "native-preview");
        assert_eq!(regions["connected"], false);
        assert_eq!(regions["arbitrary_widgets"], false);
        assert!(!dir.0.join("target/exact-linux").exists());
    }
}

#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn seeded_linux_document_builds_require_a_linked_store() {
    let manifest = serde_json::json!({
        "app": {"id": "com.exact.fieldbook", "name": "Fieldbook"},
        "host": {"linux": {"store": {
            "adapter": "fieldbook", "version": 1,
            "sources": ["listNotes", "saveNote", "removeNote", "libraryVersion", "checkpointDraft", "discardDraft"]
        }}}
    }).to_string();
    let files: Files = &[
        (
            "app.contract",
            include_bytes!("../../../apps/fieldbook/app.contract"),
        ),
        ("app.json", manifest.as_bytes()),
        ("app.ts", include_bytes!("../../../apps/fieldbook/app.ts")),
        (
            "writing.ts",
            include_bytes!("../../../apps/fieldbook/writing.ts"),
        ),
        (
            "store.rs",
            br#"compile_error!("must never be compiled by the CLI");"#,
        ),
    ];
    for command in [
        "exact check linux",
        "exact build linux --plan",
        "exact dev linux --once",
    ] {
        let (answer, dir) = run(command, files);
        assert_ne!(answer.exit_code, 0);
        assert!(
            answer
                .findings
                .iter()
                .any(|d| d.message.contains("store.rs") && d.message.contains("toolchain")),
            "{command} {:?}",
            answer.findings
        );
        assert!(!dir.0.join("target/exact-linux").exists());
    }
}

#[test]
fn seeded_linux_rust_answers_require_the_current_inputs() {
    let contract = include_str!("../../../apps/web-fixture/data/app.contract");
    let manifest = include_bytes!("../../../apps/web-fixture/data/app.rust.json");
    let entry = include_bytes!("../../../apps/web-fixture/data/rust/src/lib.rs");
    let cargo = include_bytes!("../../../apps/web-fixture/data/rust/Cargo.toml");
    let mut files: Vec<(&str, &[u8])> = vec![
        ("app.contract", contract.as_bytes()),
        ("app.json", manifest),
        ("rust/Cargo.toml", cargo),
        ("rust/src/lib.rs", entry),
    ];
    let refuse = |files: Files| {
        for verb in ["check linux", "build linux --plan", "dev linux --once"] {
            if !cfg!(all(target_os = "linux", target_arch = "x86_64")) && !verb.starts_with("check")
            {
                continue;
            }
            let (answer, dir) = run(&format!("exact {verb}"), files);
            assert_ne!(answer.exit_code, 0);
            assert!(
                answer
                    .findings
                    .iter()
                    .any(|f| f.message.contains("snapshot")),
                "{verb} {:?}",
                answer.findings
            );
            assert!(!dir.0.join("target/exact-linux").exists());
        }
    };
    refuse(&files);
    let raw = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../apps/web-fixture/data/rust/answers.json"),
    )
    .unwrap();
    files.push(("rust/answers.json", &raw));
    let (answer, dir) = run("exact check linux", &files);
    assert_eq!(answer.exit_code, 0, "{:?}", answer.findings);
    assert!(!dir.0.join("target").exists());
    files.push(("app.ts", b""));
    refuse(&files);
    files.pop();
    let changed = contract.replace("aaaaaabc", "new");
    files[0].1 = changed.as_bytes();
    refuse(&files);
    files[0].1 = contract.as_bytes();
    files[3].1 = br#"compile_error!("must not compile");"#;
    refuse(&files);
}
