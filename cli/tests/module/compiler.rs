//! Report a bad method call at its source through the native build and the CLI.
use exact_apple_tool::simulator::{dispose, pin, simctl};
use std::{fs, process::Command};

struct Device(String);

impl Drop for Device {
    fn drop(&mut self) {
        let _ = dispose(&self.0);
    }
}

fn missing_method(host: &str, source: &str, text: &str) {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let file = format!("modules/reader/{source}");
    fs::create_dir_all(root.join(&file).parent().unwrap()).unwrap();
    fs::write(root.join(&file), text).unwrap();
    let fixture = exact_diag::catalog::find("build.module-error").unwrap();
    for input in fixture
        .input
        .iter()
        .filter(|f| f.path.ends_with(".contract"))
    {
        fs::write(root.join(input.path), input.bytes).unwrap();
    }

    for verb in ["build", "dev"] {
        if (host, verb) == ("android", "dev") {
            continue;
        }
        let mut manifest: serde_json::Value = serde_json::from_str(include_str!(
            "../../../diag/fixtures/build.module-error/input/app.json"
        ))
        .unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_exact"));
        command.current_dir(root).args([verb, host, "--json"]);
        let device;
        if verb == "dev" {
            command.arg("--once");
            if host == "ios" {
                let sim = std::env::var("EXACT_SIM").unwrap_or_default();
                if !sim.trim().is_empty() {
                    command.arg("--sim").arg(sim);
                } else {
                    // The interactive picker excludes exact3-* harness devices.
                    let model = pin();
                    device = Device(
                        simctl(&[
                            "create",
                            "Module compiler",
                            model.device_type,
                            model.runtime,
                        ])
                        .unwrap(),
                    );
                    command.arg("--sim").arg(&device.0);
                }
            }
        } else if host == "ios" {
            // Select the standalone link in a checkout without a host pack.
            manifest["frame_health"] = serde_json::json!({"mode":"core"});
            manifest["host"] = serde_json::json!({"ios":{"minimumOS":"18.0"}});
            command.args(["--sdk", "simulator"]);
        }
        fs::write(root.join("app.json"), manifest.to_string()).unwrap();
        let output = command.output().unwrap();
        let envelope: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let finding = &envelope["findings"][0];
        assert_eq!(output.status.code(), Some(1), "{verb} {host}: {envelope}");
        assert_eq!(finding["id"], "build.module-error", "{envelope}");
        assert_eq!(
            finding["fixes"][0]["action"]["argv"],
            envelope["receipt"]["argv"]
        );
        if host == "android" {
            let related = finding["related"].as_array().unwrap();
            assert!(
                related
                    .iter()
                    .any(|r| r["note"].as_str().unwrap().contains("otherMissing")),
                "{finding}"
            );
        }
        if source == "app.rs" {
            assert!(String::from_utf8_lossy(&output.stderr).contains("error[E0599]"));
        }
        let at = text.find("missingMethod").unwrap();
        let range = exact_diag::Range::in_text(&file, text, at, at);
        assert_eq!(finding["range"], serde_json::json!(range));
        assert!(finding["message"]
            .as_str()
            .unwrap()
            .contains("missingMethod"));
    }
}

#[cfg(target_os = "macos")]
const SWIFT: &str = include_str!(
    "../../../diag/fixtures/build.module-error/input/modules/reader/apple/Reader.swift"
);

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires Xcode and an iOS simulator"]
fn ios() {
    missing_method("ios", "ios/Reader.swift", SWIFT);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires Xcode"]
fn macos() {
    missing_method("macos", "macos/Reader.swift", SWIFT);
}

#[cfg(unix)]
#[test]
#[ignore = "requires the Android SDK, NDK, JDK and Kotlin"]
fn android() {
    missing_method(
        "android",
        "android/Reader.kt",
        r#"package exact.local.reader

import exact.android.ExactModuleContext

suspend fun normalize(context: ExactModuleContext, value: String): String =
    value.missingMethod() + value.otherMissing()
"#,
    );
}

#[test]
#[ignore = "requires the native host build tools"]
fn rust_provider() {
    missing_method(
        std::env::consts::OS,
        "app.rs",
        r#"use exact_app::Error;
use exact_types::NormalizeOptions;

#[derive(Default)]
struct Reader;
exact_app::export!(Reader: normalize);

impl Reader {
    async fn normalize(&self, args: NormalizeOptions) -> Result<String, Error> {
        Ok(args.value.missingMethod())
    }
}
"#,
    );
}

#[test]
fn only_authored_positions_are_module_findings() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    let text = "let name = \"𝄞\"\n\"𝄞\".missingMethod()\n";
    let at = text.find("missingMethod").unwrap();
    for (source, reported, column) in [
        ("ios/Reader.swift", "modules/reader/ios/Reader.swift", 8),
        (
            "android/Reader.kt",
            ".exact-nv-stage.123/src/provider_reader/Reader.kt",
            6,
        ),
        ("app.rs", "modules/reader/app.rs", 5),
    ] {
        let file = format!("modules/reader/{source}");
        let path = app.join(&file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        let diagnose = |place: &str| {
            let log = format!("{place}:2:{column}: error: missing method");
            exact_cli::module_error(&app, &log, ["exact", "build"])
        };
        let d = diagnose(reported).unwrap();
        assert_eq!(
            d.range,
            Some(exact_diag::Range::in_text(file, text, at, at))
        );
        let outside = dir.path().join("generated").join(source);
        fs::create_dir_all(outside.parent().unwrap()).unwrap();
        fs::copy(&path, &outside).unwrap();
        assert!(diagnose(outside.to_str().unwrap()).is_none());
    }
}

#[cfg(unix)]
#[test]
fn linked_module_keeps_its_app_path_after_a_generated_error() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(app.join("modules")).unwrap();
    fs::create_dir_all(dir.path().join("shared/ios")).unwrap();
    fs::write(dir.path().join("shared/ios/Reader.swift"), "x.bad()").unwrap();
    std::os::unix::fs::symlink("../../shared", app.join("modules/reader")).unwrap();
    let file = "modules/reader/ios/Reader.swift";
    let log =
        format!("stamp.module-link: Bindings.swift:1:1: error: generated\n{file}:1:3: error: bad");
    let d = exact_cli::module_error(&app, &log, ["exact", "dev", "ios"]).unwrap();
    assert_eq!(d.range.unwrap().file, file);
}

#[test]
fn linux_output_prefix_does_not_hide_a_rust_error() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for file in ["modules/reader/app.rs", "crates/helper/src/lib.rs"] {
        fs::create_dir_all(app.join(file).parent().unwrap()).unwrap();
        fs::write(app.join(file), "x.bad()").unwrap();
        let log = format!("build/output: {file}:1:3: error: bad");
        let d = exact_cli::module_error(app, &log, ["exact", "build", "linux"]).unwrap();
        assert_eq!(d.range.unwrap().file, file);
    }
}
