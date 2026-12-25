use super::*;

#[test]
fn a_provider_that_starts_live_activities_needs_the_grant_and_gets_the_key() {
    use exact_apple_stamp::plist::{render_info_plist, PlistOptions};
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let dir = root.join("modules/reading");
    fs::create_dir_all(dir.join("ios")).unwrap();
    fs::write(dir.join("ios/Provider.swift"), "").unwrap();
    let entry = root.join("app.contract");
    fs::write(
        &entry,
        r#"use start from "local/reading"
component App:
  mutation answer as shape string
  action read:
    send answer = start()
  view:
    button "Read" press=read
"#,
    )
    .unwrap();
    let grant = "device.live-activities";
    for (requires, grants, key) in [
        ("", vec![], Some(false)),
        ("  requires device.live-activities\n", vec![], None),
        (
            "  requires device.live-activities\n",
            vec![grant],
            Some(true),
        ),
    ] {
        fs::write(
            dir.join("module.contract"),
            format!("module:\n{requires}  async start() -> string\n"),
        )
        .unwrap();
        let manifest = serde_json::json!({
            "app": {"name": "Reading", "id": "test.reading"},
            "packages": ["local/reading"],
            "grants": grants,
        });
        fs::write(root.join("app.json"), manifest.to_string()).unwrap();
        let plan = contract::compile_path(&entry).unwrap();
        let built = resolve(&plan, root, Target::Ios);
        let Some(key) = key else {
            assert!(built.err().unwrap().contains(grant));
            continue;
        };
        let mut opts = PlistOptions::minimal("test.reading", "Reading");
        built.unwrap().apply_plist(&mut opts);
        let xml = render_info_plist(&opts);
        assert_eq!(
            xml.contains("<key>NSSupportsLiveActivities</key><true/>"),
            key
        );
    }
}

#[test]
fn permission_requires_an_app_declared_purpose_for_the_selected_grant() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let dir = root.join("modules/camera");
    fs::create_dir_all(dir.join("ios")).unwrap();
    fs::write(dir.join("ios/Provider.swift"), "").unwrap();
    let entry = root.join("app.contract");
    fs::write(
        &entry,
        r#"use scan from "local/camera"
routes nav:
  home "/"
  scanLink "/p" ?source: string = ""
component App:
  mutation answer as shape string
  action capture:
    send answer = scan()
  view:
    button "Scan" press=capture
"#,
    )
    .unwrap();
    let mut manifest =
        serde_json::json!({"app":{"name":"Scan","id":"test.scan"},"packages":["local/camera"]});
    for (grant, key, capture) in [
        ("media.camera", "NSCameraUsageDescription", true),
        ("media.microphone", "NSMicrophoneUsageDescription", true),
        ("geolocation", "NSLocationWhenInUseUsageDescription", false),
        ("local-auth", "NSFaceIDUsageDescription", false),
        ("device.health-read", "NSHealthShareUsageDescription", false),
        (
            "device.health-write",
            "NSHealthUpdateUsageDescription",
            false,
        ),
        (
            "device.photos-add",
            "NSPhotoLibraryAddUsageDescription",
            false,
        ),
    ] {
        fs::write(
            dir.join("module.contract"),
            format!("module:\n  requires {grant}\n  present scan() -> string\n"),
        )
        .unwrap();
        manifest["grants"] = serde_json::json!([grant]);
        fs::write(root.join("app.json"), manifest.to_string()).unwrap();
        let plan = contract::compile_path(&entry).unwrap();
        let errors = crate::admit::admit_ios_plan(&plan, root, false).unwrap_err();
        let [refused] = errors.as_slice() else {
            panic!("expected a missing purpose for {grant}, got {errors:?}");
        };
        let field = format!("apple.permissions.{key}");
        assert_eq!(refused.key.as_deref(), Some(field.as_str()));
        assert!(refused.message.contains(grant), "{refused:?}");
        let hint = refused.guidance.as_deref().unwrap();
        assert!(hint.contains("app.json") && hint.contains(&field), "{hint}");
        manifest["apple"]["permissions"][key] = "Find an item.".into();
        fs::write(root.join("app.json"), manifest.to_string()).unwrap();
        let package = ios(&plan, root).unwrap();
        assert_eq!(package.purposes.len(), 1);
        assert_eq!(package.purposes[key], "Find an item.");
        assert_eq!(package.needs_capture_permission(), capture);
        let app = package.ios_entitlements(
            &Default::default(),
            "test.scan",
            SdkTarget::Device,
            false,
            false,
        );
        assert_eq!(app.healthkit, grant.starts_with("device.health-"));
        assert!(!app.share_extension(&Default::default()).healthkit);
    }
    fs::write(
        dir.join("module.contract"),
        "module:\n  requires auth.redirect\n  present scan() -> string\n",
    )
    .unwrap();
    manifest["grants"] = serde_json::json!(["auth.redirect"]);
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    let refused = resolve(&plan, root, Target::Ios).err().unwrap();
    assert!(refused.contains("urlSchemes"), "{refused}");
    manifest["host"] = serde_json::json!({"ios":{"urlSchemes":["appauth"]}});
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    let package = resolve(&plan, root, Target::Ios).unwrap();
    assert!(package.callbacks.contains("appauth") && package.purposes.is_empty());
    manifest["protocol_handlers"] = serde_json::json!([
        {"protocol":"sample","url":"/p?source=%s"},
        {"protocol":"appauth","url":"/unexpected/%s"}
    ]);
    fs::create_dir_all(dir.join("macos")).unwrap();
    fs::write(dir.join("macos/Provider.swift"), "").unwrap();
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    let ios = resolve(&plan, root, Target::Ios).unwrap();
    assert_eq!(ios.url_schemes(), ["sample", "appauth"]);
    assert!(!ios.routes.contains_key("appauth"));
    let sdk = SdkTarget::Simulator;
    use exact_apple_stamp::{
        classify::{classify, ClassifyRequest, DevelopmentHost},
        host_manifest::HostPackManifest,
    };
    classify(&ClassifyRequest {
        app_dir: root,
        sdk,
        overrides: Default::default(),
        host_target: exact_apple_stamp::classify::Target::MacArm64,
        host_env: Default::default(),
        development_host: Some(DevelopmentHost {
            manifest: &HostPackManifest::default_for(sdk),
            part_pin: None,
        }),
    })
    .unwrap();
    let fallback = resolve(&plan, root, Target::Macos).unwrap();
    assert_eq!(fallback.callbacks.len(), 2);
    assert!(fallback.routes.is_empty());
    manifest["host"]["macos"] = serde_json::json!({"urlSchemes":["appauth"]});
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    let mac = resolve(&plan, root, Target::Macos).unwrap();
    assert_eq!(mac.url_schemes(), ios.url_schemes());
    assert_eq!(mac.routes, ios.routes);
}
