//! When an Android build leaves out the app's `delivery.json`, and what it says.
use super::*;

/// `app` builds for Android. `command` runs the CLI in it with that SDK, and `prepared` plans the
/// build from the source checkout.
pub fn left_out(
    app: &std::path::Path,
    command: &dyn Fn(&[&str]) -> Command,
    prepared: &dyn Fn() -> serde_json::Value,
) {
    // A source checkout builds the update library. An installed toolchain has none.
    let delivery = app.join("delivery.json");
    std::fs::write(&delivery, r#"{"target": "ios-arm64"}"#).unwrap();
    let plan = prepared();
    let message = plan["findings"][0]["message"].as_str().unwrap();
    assert!(message.contains("for ios-arm64"), "{message}");
    std::fs::write(&delivery, "{}").unwrap();
    assert_eq!(prepared()["findings"], serde_json::json!([]));
    let toolchain = app.join("toolchain");
    std::fs::create_dir_all(toolchain.join("android/hybrid")).unwrap();
    std::fs::write(toolchain.join("android/hybrid/build.sh"), "").unwrap();
    let exe = format!("bin/exact{}", std::env::consts::EXE_SUFFIX);
    let manifest = serde_json::json!({
        "version": 2, "commit": "a".repeat(40), "target": exact_toolchain::TARGET,
        "component": "core", "parts": {},
        "files": { exe: {"sha256": "a".repeat(64), "bytes": 1, "executable": true} }
    });
    std::fs::write(toolchain.join("manifest.json"), manifest.to_string()).unwrap();
    let installed = |args: &[&str]| {
        let output = command(args)
            .arg("--json")
            .env("EXACT_TOOLCHAIN_ROOT", &toolchain)
            .output()
            .unwrap();
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    let plan = installed(&["build", "android", "--plan"]);
    let [warning] = plan["findings"].as_array().unwrap().as_slice() else {
        panic!("expected one warning: {plan}");
    };
    assert_eq!(warning["id"], "check.warning", "{plan}");
    assert_eq!(warning["actual"], "delivery.json");
    let message = warning["message"].as_str().unwrap();
    assert!(message.contains("Android update library") && message.contains("app.md"));

    let refused = installed(&["build", "android", "--strict"]);
    assert_eq!(refused["findings"], plan["findings"], "{refused}");
    assert_eq!(refused["artifacts"], serde_json::json!([]));
    assert!(!app.join(".exact").exists());
    assert!(!app.join("jdk/invoked").exists());
    #[cfg(unix)]
    {
        // The steps show while the builder runs, and its log stays out of both streams.
        let script = "echo '[1/6] Compiling'; echo 'error: no plan' >&2; exit 1";
        std::fs::write(toolchain.join("android/hybrid/build.sh"), script).unwrap();
        std::os::unix::fs::symlink("/bin/sh", app.join("bin/sh")).unwrap();
        let build = command(&["build", "android", "--json"])
            .env("EXACT_TOOLCHAIN_ROOT", &toolchain)
            .output()
            .unwrap();
        let steps = String::from_utf8_lossy(&build.stderr);
        assert_eq!(steps, "[1/6] Compiling\n", "{build:?}");
        let result: serde_json::Value = serde_json::from_slice(&build.stdout).unwrap();
        let message = result["findings"][0]["message"].as_str().unwrap();
        assert!(message.contains("error: no plan"), "{result}");
        std::fs::remove_dir_all(app.join(".exact")).unwrap();
        let direct = direct_build_warnings(app);
        let [warning] = direct.as_slice() else {
            panic!("expected one warning: {direct:?}");
        };
        assert!(warning.contains("signed updates") && warning.contains("--core"));
    }
}
