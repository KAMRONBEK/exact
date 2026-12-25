use super::*;

#[test]
fn mobile_refuses_missing_producers_and_empty_pushes() {
    let dir = TempDir::new().unwrap();
    make_app(dir.path());
    for args in [
        "build android",
        "build android --release",
        "push",
        "push --profile app-store",
        "push --stage",
        "push --candidate app.json",
        "push --check --candidate app.json",
        "push --check --recovery app.json",
    ] {
        let env = mobile(dir.path(), args, true);
        assert_ne!(env["verdict"], "pass", "{args}: {env}");
        assert_ne!(env["exit_code"], 4);
        assert!(env["result"].is_null());
    }
}

#[test]
fn store_input_needs_an_independent_approval_and_matching_profile() {
    let dir = TempDir::new().unwrap();
    make_app(dir.path());
    for args in [
        "android --release --profile play --store-input prepared",
        "android --release --profile play --expect abc",
        "ios --release --profile app-store --store-input prepared --expect abc --unsigned",
        "web --store-input prepared --expect abc",
        "android --release --profile direct --store-input prepared --expect abc",
    ] {
        let env = mobile(dir.path(), &format!("build {args} --plan"), false);
        assert_ne!(env["verdict"], "pass", "{args}: {env}");
        assert_ne!(env["exit_code"], 4);
        assert!(
            env["findings"][0]["message"]
                .as_str()
                .unwrap()
                .contains("--store-input"),
            "{env}"
        );
    }
}

#[test]
fn release_is_read_only_until_approval_and_a_fresh_destination() {
    let dir = TempDir::new().unwrap();
    make_app(dir.path());
    for platform in ["android", "ios"] {
        let command = format!("release {platform}");
        let report = mobile(dir.path(), &command, false);
        assert_eq!(report["verdict"], "pass", "{report}");
        assert_eq!(report["result"]["target"], platform);
        assert_eq!(report["result"]["state"], "inspection");
        assert_eq!(report["result"]["signed"], false);
        assert!(report["result"]["store"]["blockers"].is_array());
        for flags in ["--out result", "--store-input source", "--expect abc"] {
            let refused = mobile(dir.path(), &format!("{command} {flags}"), false);
            assert_ne!(refused["verdict"], "pass", "{refused}");
            assert_ne!(refused["exit_code"], 4, "{refused}");
        }
        assert!(!dir.path().join("result").exists());
    }
}

#[test]
fn release_stages_an_approved_export_without_signing_or_uploading() {
    let dir = TempDir::new().unwrap();
    let app = dir.path().join("app");
    let export = dir.path().join("export");
    fs::create_dir(&app).unwrap();
    fs::create_dir(&export).unwrap();
    make_app(&app);
    let blob = b"approved package";
    let mut files = serde_json::Map::new();
    for name in ["app.ipa", "symbols.zip"] {
        fs::write(export.join(name), blob).unwrap();
        files.insert(
            name.into(),
            serde_json::json!({"bytes":blob.len(),"sha256":sha256_hex(blob)}),
        );
    }
    let receipt = serde_json::to_vec(&serde_json::json!({
        "platform":"ios", "product":"ios-archive", "schema":1, "rehearsal":false,
        "id":"com.exact.hello", "version":"1.0", "build":"2", "team":"ABCDEFGHIJ",
        "certificate":"a".repeat(64), "files":files,
    }))
    .unwrap();
    fs::write(export.join("receipt.json"), &receipt).unwrap();
    let destination = ios_destination("com.exact.hello");
    fs::write(dir.path().join("destination.json"), destination.to_string()).unwrap();
    let run = |flags: &str| -> serde_json::Value {
        let output = Command::new(exact_bin())
            .current_dir(&app)
            .args([
                "release",
                "ios",
                "--json",
                "--expect",
                &sha256_hex(&receipt),
            ])
            .args(flags.split_whitespace())
            .output()
            .unwrap();
        serde_json::from_slice(&output.stdout).unwrap()
    };
    let flags = "--eas ../destination.json --from-export ../export";
    for bad in [
        "--from-export ../export",
        "--eas ../destination.json",
        &format!("{flags} --store-input ../export"),
        &format!("{flags} --build-number 3"),
    ] {
        let refused = run(&format!("{bad} --out ../submit"));
        assert_ne!(refused["verdict"], "pass", "{refused}");
    }
    let check = run(flags);
    assert_eq!(check["result"]["state"], "inspection", "{check}");
    assert_eq!(check["result"]["store"]["ready"], true);
    assert!(!dir.path().join("submit").exists());
    let stage = format!("{flags} --out ../submit");
    let result = run(&stage);
    assert_eq!(result["result"]["state"], "handoff", "{result}");
    assert_eq!(result["result"]["signed"], false);
    assert_eq!(result["artifacts"].as_array().unwrap().len(), 4);
    assert_eq!(
        result["result"]["store"]["argv"][6],
        "--no-auto-testflight-setup"
    );
    assert_eq!(fs::read(dir.path().join("submit/app.ipa")).unwrap(), blob);
    assert_ne!(run(&stage)["verdict"], "pass");
}
