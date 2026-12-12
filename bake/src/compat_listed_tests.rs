use super::Manifest;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

fn fixture_app(name: &str, origin_json: &str) -> crate::TempDir {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "exact-compat-listed-{name}-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("data/src")).unwrap();
    std::fs::write(dir.join("data/src/lib.rs"), "pub struct App;\n").unwrap();
    std::fs::write(
        dir.join("data/Cargo.toml"),
        "[package]\nname = \"app-data\"\n\n[workspace]\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("app.json"),
        r#"{"name":"App","icons":[{"src":"assets/a.png"}],"app":{"id":"com.example.listed","name":"App"},"rust":false,"host":{"web":{},"macos":{},"ios":{"minimumOS":"17.0"}},"deploy":{"store":{"macos":"0","ios":"0","linux":"0","windows":"0","web":"0"}}}"#,
    )
    .unwrap();
    write_pkg(&dir, origin_json);
    std::fs::write(
        dir.join("app.contract"),
        "use peek from \"@scratch/listed\"\ncomponent App\n  resource r = peek() as shape string\n  view\n    text r\n",
    )
    .unwrap();
    crate::TempDir(dir)
}

fn write_pkg(dir: &Path, origin_json: &str) {
    let pkg = dir.join("node_modules/@scratch/listed");
    std::fs::create_dir_all(&pkg).unwrap();
    std::fs::write(
        pkg.join("package.json"),
        r#"{"name":"@scratch/listed","version":"1.0.0","exports":{".":"./exact.json"}}"#,
    )
    .unwrap();
    std::fs::write(
        pkg.join("exact.json"),
        format!(
            r#"{{"kind":"interface","name":"@scratch/listed","names":[{{"source":"peek","answers":"string","origin":{origin_json}}}]}}"#
        ),
    )
    .unwrap();
}

#[test]
fn listed_input_moves_native_compat_id_and_requires_and_refuses_web() {
    let dir = fixture_app("cohort", r#""input""#);
    let manifest = Manifest::read(&dir).unwrap();
    let compat_for = |platform: &str, target: &str| {
        super::compatibility_id(&dir, platform, target, &manifest, Some(""), false)
    };

    // Scalar `"origin": "input"` works on native and web with no `listedInput` input.
    let scalar_mac = compat_for("macos", "aarch64-apple-darwin").unwrap();
    assert!(scalar_mac.inputs.get("listedInput").is_none());
    assert_eq!(
        scalar_mac.id,
        super::compatibility_digest(&scalar_mac.inputs)
    );
    let scalar_web = compat_for("web", "wasm32-unknown-unknown").unwrap();
    assert!(scalar_web.inputs.get("listedInput").is_none());
    let scalar_plan = contract::compile_path(&dir.join("app.contract"))
        .unwrap()
        .encode();
    let scalar_graph = crate::plan_graph(
        &scalar_plan,
        &scalar_mac.inputs,
        "aarch64-apple-darwin",
        &dir,
    )
    .unwrap();
    assert!(scalar_graph["artifacts"][0]["requires"]
        .get("listedInput")
        .is_none());

    // Listed `"origin": {"input": ["window"]}` gets its own native cohort and is refused on web.
    write_pkg(&dir, r#"{"input":["window"]}"#);
    let listed_mac = compat_for("macos", "aarch64-apple-darwin").unwrap();
    assert_eq!(
        listed_mac.inputs["listedInput"],
        serde_json::json!(exact_runner::runner::LISTED_INPUT_REVISION)
    );
    assert_ne!(listed_mac.id, scalar_mac.id);
    let mut stripped = listed_mac.inputs.clone();
    stripped.as_object_mut().unwrap().remove("listedInput");
    assert_eq!(stripped, scalar_mac.inputs);
    assert_eq!(super::compatibility_digest(&stripped), scalar_mac.id);

    // Every other native platform admits the listed plan with `listedInput`.
    for (platform, target) in [
        ("ios", "aarch64-apple-ios"),
        ("linux", "x86_64-unknown-linux-gnu"),
        ("android", "aarch64-linux-android"),
        ("windows", "x86_64-pc-windows-msvc"),
    ] {
        let c = compat_for(platform, target).unwrap_or_else(|e| panic!("{platform}: {e}"));
        assert_eq!(
            c.inputs["listedInput"],
            serde_json::json!(exact_runner::runner::LISTED_INPUT_REVISION),
            "{platform}"
        );
    }

    // Artifact graph requires `listedInput` on native and refuses web.
    let listed_plan = contract::compile_path(&dir.join("app.contract"))
        .unwrap()
        .encode();
    let listed_graph = crate::plan_graph(
        &listed_plan,
        &listed_mac.inputs,
        "aarch64-apple-darwin",
        &dir,
    )
    .unwrap();
    assert_eq!(
        listed_graph["artifacts"][0]["requires"]["listedInput"],
        serde_json::json!(exact_runner::runner::LISTED_INPUT_REVISION)
    );
    let web_graph_err = crate::plan_graph(
        &listed_plan,
        &scalar_web.inputs,
        "wasm32-unknown-unknown",
        &dir,
    )
    .expect_err("web plan_graph must refuse listed plan");
    assert!(
        web_graph_err.starts_with("app.plan: [web-listed-input]")
            && web_graph_err.contains("@scratch/listed.peek"),
        "{web_graph_err}"
    );

    // Web compatibility check refuses listed input by `web-listed-input`.
    let web_err = compat_for("web", "wasm32-unknown-unknown")
        .expect_err("web compat must refuse listed input");
    assert!(
        web_err.starts_with("app.contract: [web-listed-input]")
            && web_err.contains("@scratch/listed.peek"),
        "{web_err}"
    );

    // An entry plan carrying a listed row also moves native compat and refuses web, even when
    // the main app plan has no listed row.
    let watch_dir = fixture_app("watch-entry", r#"{"input":["window"]}"#);
    std::fs::write(
        watch_dir.join("app.contract"),
        "component App\n  view\n    text \"plain\"\n",
    )
    .unwrap();
    std::fs::write(
        watch_dir.join("my-watch.contract"),
        "use peek from \"@scratch/listed\"\ncomponent AppWatch\n  resource r = peek() as shape string\n  view\n    text r\n",
    )
    .unwrap();
    std::fs::write(
        watch_dir.join("app.json"),
        r#"{"name":"App","icons":[{"src":"assets/a.png"}],"app":{"id":"com.example.listed","name":"App"},"rust":false,"watch":{"source":"my-watch.contract","component":"AppWatch"},"deploy":{"store":{"ios":"0","web":"0"}}}"#,
    )
    .unwrap();
    let watch_manifest = Manifest::read(&watch_dir).unwrap();
    let watch_ios = super::compatibility_id(
        &watch_dir,
        "ios",
        "aarch64-apple-ios",
        &watch_manifest,
        Some(""),
        false,
    )
    .unwrap();
    assert_eq!(
        watch_ios.inputs["listedInput"],
        serde_json::json!(exact_runner::runner::LISTED_INPUT_REVISION)
    );
    let watch_web_err = super::compatibility_id(
        &watch_dir,
        "web",
        "wasm32-unknown-unknown",
        &watch_manifest,
        Some(""),
        false,
    )
    .expect_err("web compat must refuse entry plan carrying listed input");
    // The refusal names the watch's own source file.
    assert!(
        watch_web_err.starts_with("my-watch.contract: [web-listed-input]")
            && watch_web_err.contains("@scratch/listed.peek"),
        "{watch_web_err}"
    );
}

#[test]
fn web_host_bake_refuses_listed_input_and_allows_scalar_input() {
    const MODE: &str = "EXACT_TEST_HOST_WEB_LISTED";
    if std::env::var_os(MODE).is_some() {
        crate::host::bake(
            "web",
            "",
            &crate::host::Shape::APP,
            (),
            false,
            "()",
            "()",
            |_| Some(String::new()),
        );
        return;
    }
    let dir = fixture_app("host-web", r#"{"input":["window"]}"#);
    let out = crate::TempDir(
        std::env::temp_dir().join(format!("exact-host-web-listed-out-{}", std::process::id())),
    );
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    let run = || {
        std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "compat::listed_tests::web_host_bake_refuses_listed_input_and_allows_scalar_input",
                "--nocapture",
            ])
            .env(MODE, "1")
            .env("CARGO_MANIFEST_DIR", &dir.0)
            .env("OUT_DIR", &out.0)
            .env("TARGET", "wasm32-unknown-unknown")
            .env_remove("EXACT_UPDATE_TRUST")
            .env_remove("EXACT_FORMA_SWIFT")
            .output()
            .unwrap()
    };

    let refused = run();
    assert!(!refused.status.success(), "web bake must refuse listed row");
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(
        stderr.contains("app.contract: [web-listed-input]")
            && stderr.contains("@scratch/listed.peek"),
        "expected web-listed-input in stderr:\n{stderr}"
    );

    // Snapshot bake (`EXACT_BAKE_SNAPSHOT=1`, used by `host/web/build.mjs --bake` for native
    // delivery and `publisher.mjs` `bakeApp`) produces the target-neutral plan without refusing.
    let snapshot = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "compat::listed_tests::web_host_bake_refuses_listed_input_and_allows_scalar_input",
            "--nocapture",
        ])
        .env(MODE, "1")
        .env("EXACT_BAKE_SNAPSHOT", "1")
        .env("CARGO_MANIFEST_DIR", &dir.0)
        .env("OUT_DIR", &out.0)
        .env("TARGET", "wasm32-unknown-unknown")
        .env_remove("EXACT_UPDATE_TRUST")
        .env_remove("EXACT_FORMA_SWIFT")
        .output()
        .unwrap();
    assert!(
        snapshot.status.success(),
        "snapshot bake must allow listed row for native delivery:\n{}\n{}",
        String::from_utf8_lossy(&snapshot.stdout),
        String::from_utf8_lossy(&snapshot.stderr)
    );

    // Scalar `"origin": "input"` still bakes cleanly for web.
    write_pkg(&dir, r#""input""#);
    let ok = run();
    assert!(
        ok.status.success(),
        "scalar input origin must succeed on web:\n{}\n{}",
        String::from_utf8_lossy(&ok.stdout),
        String::from_utf8_lossy(&ok.stderr)
    );
}

#[test]
fn resident_web_artifacts_refuse_listed_input_and_leave_prior_receipt_intact() {
    const MODE: &str = "EXACT_TEST_DEV_ARTIFACTS_LISTED";
    let dir = fixture_app("dev-artifacts", r#""input""#);
    let receipt_path = dir.join("bake.json");
    if std::env::var_os(MODE).is_some() {
        let plan_path = std::env::var("EXACT_TEST_PLAN_PATH").unwrap();
        let plan = exact_plan::Plan::decode(&std::fs::read(plan_path).unwrap()).unwrap();
        let err = crate::write_development_artifacts(&plan)
            .expect_err("resident web receipt must refuse listed plan");
        assert!(
            err.starts_with("app.plan: [web-listed-input]") && err.contains("@scratch/listed.peek"),
            "unexpected error: {err}"
        );
        return;
    }
    let initial = serde_json::json!({
        "trust": "development",
        "compat": { "inputs": { "app": "com.example.listed", "platform": "web" } },
        "graph": { "artifacts": [{ "name": "app.plan", "requires": {} }] }
    })
    .to_string();
    std::fs::write(&receipt_path, &initial).unwrap();

    write_pkg(&dir, r#"{"input":["window"]}"#);
    let mut listed_plan = contract::compile_path(&dir.join("app.contract")).unwrap();
    listed_plan.app_id = "com.example.listed".into();
    let plan_path = dir.join("listed.plan");
    std::fs::write(&plan_path, listed_plan.encode()).unwrap();

    let res = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "compat::listed_tests::resident_web_artifacts_refuse_listed_input_and_leave_prior_receipt_intact",
            "--nocapture",
        ])
        .env(MODE, "1")
        .env("EXACT_DEV_BAKE", &receipt_path)
        .env("EXACT_TEST_PLAN_PATH", &plan_path)
        .env_remove("EXACT_BAKE_SNAPSHOT")
        .output()
        .unwrap();
    assert!(
        res.status.success(),
        "subprocess check failed:\n{}\n{}",
        String::from_utf8_lossy(&res.stdout),
        String::from_utf8_lossy(&res.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(&receipt_path).unwrap(),
        initial,
        "refused resident update must not modify bake.json"
    );
}
