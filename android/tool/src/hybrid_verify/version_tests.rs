use super::*;

#[test]
fn seeded_direct_apk_versions_follow_manifest_and_ci_precedence() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let mut config = serde_json::json!({"app":{"id":"org.exact.probe","name":"Probe"}});
    let read = |value: &serde_json::Value, version: Option<&str>, build: Option<&str>| {
        std::fs::write(app.join("app.json"), value.to_string()).unwrap();
        HybridVerifyOptions {
            version_override: version.map(str::to_owned),
            build_number_override: build.map(str::to_owned),
            ..Default::default()
        }
        .apk_version(&Manifest::read(app)?)
        .map(|v| (v.code.map(str::to_owned), v.name.map(str::to_owned)))
    };
    assert_eq!(read(&config, None, None).unwrap(), (None, None));
    config["app"]["buildNumber"] = "5".into();
    assert_eq!(read(&config, None, None).unwrap(), (Some("5".into()), None));
    config["app"]["version"] = "1.2".into();
    config["host"]["android"]["buildNumber"] = "23".into();
    assert_eq!(
        read(&config, Some("2"), None).unwrap(),
        (Some("23".into()), Some("2".into()))
    );
    assert_eq!(
        read(&config, None, Some("2100000000")).unwrap(),
        (Some("2100000000".into()), Some("1.2".into()))
    );
    for bad in ["", "1a", "1..2", "1.2.3.4"] {
        assert!(read(&config, Some(bad), None).is_err());
    }
    for bad in ["", "0", "-3", "+1", "07", "1.2", "2100000001", "4294967297"] {
        assert!(read(&config, None, Some(bad)).is_err());
    }
    for bad in ["", "0", "07", "1.2", "abc", "2100000001"] {
        config["host"]["android"]["buildNumber"] = bad.into();
        let error = read(&config, None, Some("17")).unwrap_err();
        assert!(error.contains("/host/android/buildNumber"), "{error}");
    }
    config["host"]["android"]["buildNumber"] = 12.into();
    assert!(read(&config, None, None).is_err());
}

#[test]
fn an_app_icon_is_staged_from_app_json() {
    let dir = tempfile::tempdir().unwrap();
    let (app, res) = (dir.path(), dir.path().join("res"));
    let png = include_bytes!("../../../../apps/apple-images/assets/sample.png");
    std::fs::write(app.join("icon.png"), png).unwrap();
    let mut config = serde_json::json!({"app":{"id":"org.exact.probe","name":"Probe"}});
    let stage = |config: &serde_json::Value| {
        std::fs::write(app.join("app.json"), config.to_string()).unwrap();
        stage_icon(app, &res).unwrap()
    };
    assert!(!stage(&config) && !res.exists());
    config["icons"] = serde_json::json!([{"src": "icon.png"}]);
    assert!(stage(&config));
    let picture = std::fs::read(res.join("drawable-nodpi/exact_app_icon.png")).unwrap();
    assert_eq!(picture, png);
    assert!(res.join("mipmap-anydpi-v26/exact_app_icon.xml").is_file());
}
