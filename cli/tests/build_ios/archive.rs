use super::*;

#[test]
fn seeded_an_approved_ios_archive_is_checked_offline() {
    let dir = TempDir::new().unwrap();
    let app = dir.path().join("shop");
    fs::create_dir(&app).unwrap();
    fs::write(
        app.join("app.contract"),
        "component Shop\n  view\n    text \"Hi\"\n",
    )
    .unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.shop","name":"Shop"}}"#,
    )
    .unwrap();
    let worker = Command::new("python3")
        .args([
            "-I",
            "-B",
            "-c",
            r#"
import sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
from mobile_products import Products, release
fixture = Products()
fixture.root = Path(sys.argv[2])
fixture.source = release.source_id(fixture.root / "shop")
root, meta, _, _ = fixture.unsigned_archive()
meta["rehearsal"] = False
print(release.seal(root, meta))
"#,
        ])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../toolchain/tests"))
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(worker.status.success(), "{worker:?}");
    let digest = String::from_utf8(worker.stdout).unwrap();
    // The source inventory covers this directory, so the publisher must leave no file in it.
    let scratch = app.join("tmp");
    fs::create_dir(&scratch).unwrap();
    let run = |args: &[&str]| {
        // Keep the temporary EAS modules out of the source digest.
        let tmp = if args.contains(&"--eas") {
            dir.path()
        } else {
            &scratch
        };
        let output = Command::new(exact_bin())
            .current_dir(&app)
            .env("HOME", dir.path())
            .env_remove("EXACT_APPLE_TEAM")
            .env_remove("EXACT_APPLE_PROFILE")
            .env_remove("EXACT_STORE_CERT_SHA256")
            .env_remove("EXACT_TOOLCHAIN_ROOT")
            .env_remove("EXACT_WORKER_PUBLIC_KEY")
            .env_remove("EXACT_WORKER_SIGNATURE")
            .env("EXACT_REMOTE_IOS_HOST", "unprobed.invalid")
            .envs(["TMPDIR", "TEMP", "TMP"].map(|name| (name, tmp)))
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["artifacts"], serde_json::json!([]));
        report
    };
    let build = &["build", "ios", "--release", "--profile", "app-store"][..];
    let plan = |approval: &str| {
        run(&[
            build,
            &["--plan", "--store-input", "../ios", "--expect", approval],
        ]
        .concat())
    };
    let approved = plan(digest.trim());
    assert_eq!(approved["result"]["state"], "prepared", "{approved}");
    assert_eq!(approved["result"]["signed"], false);
    assert_eq!(approved["result"]["store"]["store_qualified"], false);
    let rejected = |report: serde_json::Value, reason: &str| {
        assert_eq!(
            report["findings"][0]["id"], "build.producer-unavailable",
            "{report}"
        );
        let why = report["findings"][0]["message"].as_str().unwrap();
        assert!(why.contains(reason), "{report}");
    };
    rejected(plan(&"0".repeat(64)), "worker approval mismatch");
    if cfg!(windows) {
        // An app that no longer compiles shows that the refusal comes first.
        let source = fs::read(app.join("app.contract")).unwrap();
        let input = &["--store-input", "../ios", "--expect", digest.trim()][..];
        let release = &["release", "ios"][..];
        let replay = |command: &[&str], constraints: &[&str], out: &str| {
            fs::write(app.join("app.contract"), "component").unwrap();
            let result = run(&[command, constraints, &["--out", out, "--strict"], input].concat());
            fs::write(app.join("app.contract"), &source).unwrap();
            let finding = &result["findings"][0];
            let reason = finding["message"].as_str().unwrap();
            assert!(reason.contains("macOS with Xcode"), "{result}");
            let next = &finding["fixes"][0]["action"]["argv"];
            let args: Vec<_> = next
                .as_array()
                .unwrap()
                .iter()
                .map(|arg| arg.as_str().unwrap())
                .collect();
            assert_eq!(args[0], "exact");
            assert!(
                args.contains(&"--strict") && args.ends_with(input),
                "{next}"
            );
            let checked = run(&args[1..]);
            if constraints.contains(&"--eas") {
                assert!(!args.contains(&"--out"), "{next}");
                let options = &checked["receipt"]["input"]["args"];
                assert_eq!(options["version"], "1.0");
                assert_eq!(options["build-number"], "1");
            } else {
                assert!(args.contains(&"--plan"), "{next}");
            }
            checked
        };
        // A different version or build alone rules out this approved archive.
        for (command, version, number) in [(build, "2.0", "1"), (release, "1.0", "2")] {
            let constraints = ["--version", version, "--build-number", number];
            rejected(
                replay(command, &constraints, "../export"),
                "version or build number differs",
            );
        }
        fs::create_dir(dir.path().join("existing")).unwrap();
        rejected(
            replay(release, &[], "../existing"),
            "choose a new output directory",
        );
        rejected(
            replay(build, &[], "nested"),
            "outside the app and worker input",
        );

        let policy = [
            "--eas",
            "../policy.json",
            "--version",
            "1.0",
            "--build-number",
            "1",
        ];
        let inspect = |id| {
            fs::write(
                dir.path().join("policy.json"),
                ios_destination(id).to_string(),
            )
            .unwrap();
            replay(release, &policy, "../export")
        };
        rejected(
            inspect("dev.exact.other"),
            "destination does not match the app",
        );
        let report = inspect("dev.exact.shop");
        assert_eq!(report["result"]["state"], "inspection", "{report}");
        assert_eq!(
            report["result"]["store"]["destination"],
            ios_destination("dev.exact.shop")
        );
        assert_eq!(report["result"]["store"]["ready"], false);
        assert!(!dir.path().join("export").exists());
    }
    fs::write(
        app.join("app.contract"),
        "component Shop\n  view\n    text \"Changed\"\n",
    )
    .unwrap();
    rejected(plan(digest.trim()), "source mismatch");
    fs::write(dir.path().join("ios/App.xcarchive/Info.plist"), b"changed").unwrap();
    rejected(plan(digest.trim()), "worker contents changed");
}
