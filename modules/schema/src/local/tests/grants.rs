//! What an app has to declare and approve before a module reaches a device's data.

use super::*;

#[test]
fn alarm_countdowns_require_the_apps_grant_and_a_user_gesture() {
    let app = App::new();
    let id = "local/alarms";
    app.file("app.json", r#"{"packages":["local/alarms"]}"#);
    for (path, source) in install::files("alarms").unwrap() {
        app.file(&format!("modules/alarms/{path}"), &source);
    }
    let schema = load(&app.0, id, Target::Ios).unwrap();
    let mut builder = exact_plan::builder::PlanBuilder::new(0, 0);
    assert!(!alarm_countdown(&app.0, builder.plan()).unwrap());
    let ty = builder.primitive(exact_plan::TypeKind::String);
    let source = builder.source("alarmReport", &[], ty);
    builder.module(
        source,
        ("alarms", id),
        "alarmReport",
        false,
        true,
        "",
        "",
        "",
    );
    assert_eq!(schema.streams[0].name, "alarmReport");
    assert_eq!(schema.operations.len(), 5);
    for op in &schema.operations {
        let gesture = matches!(
            op.name.as_str(),
            "requestAlarmPermission" | "scheduleAlarm" | "resumeAlarm"
        );
        assert_eq!(op.requires_user_activation, gesture);
        assert_eq!(op.requires_foreground, gesture);
    }
    assert!(load(&app.0, id, Target::Macos).is_err());
    let mut doc = serde_json::json!({"packages":[id],"grants":["device.midi"]});
    let release = |doc: &Value| {
        app.file("app.json", &doc.to_string());
        release_for(&app.0, Target::Ios, "practice", &[id])
    };
    assert!(release(&doc).unwrap_err().contains("device.alarms"));
    doc["grants"] = serde_json::json!(["device.alarms"]);
    let key = "NSAlarmKitUsageDescription";
    for blank in [Value::Null, "  ".into()] {
        doc["apple"]["permissions"][key] = blank;
        assert!(release(&doc).unwrap_err().contains(key));
        assert!(alarm_countdown(&app.0, builder.plan())
            .unwrap_err()
            .contains(key));
    }
    doc["apple"]["permissions"][key] = "Ring when practice ends.".into();
    let first = release(&doc).unwrap();
    assert!(alarm_countdown(&app.0, builder.plan()).unwrap());
    doc["apple"]["permissions"]["NSCameraUsageDescription"] = "Unrelated.".into();
    assert_eq!(release(&doc).unwrap(), first);
    doc["apple"]["permissions"][key] = "Ring after a break.".into();
    assert_ne!(release(&doc).unwrap(), first);
}

const RECORDING: &str = "geolocation.background-updates";
const PURPOSE: &str = "NSLocationWhenInUseUsageDescription";
const BOTH: &str = "geolocation\n  requires geolocation.background-updates";

fn provider_release(app: &App, requires: &str, doc: &Value) -> Result<Release, String> {
    app.file(
        "modules/scanner/module.contract",
        &format!("module:\n  requires {requires}\n  present start() -> bool\n"),
    );
    app.file("app.json", &doc.to_string());
    release_for(&app.0, Target::Ios, "map", &["local/scanner"])
}

fn location_manifest() -> Value {
    serde_json::json!({
        "packages":["local/scanner"], "grants":["geolocation", RECORDING],
        "apple":{"permissions":{(PURPOSE):"Record the route while locked."}}
    })
}

#[test]
fn seeded_ios_location_rejects_unpaired_or_unused_grants() {
    let app = App::new();
    let mut doc = location_manifest();
    for (requires, missing) in [
        (RECORDING, "requires geolocation"),
        ("geolocation", RECORDING),
    ] {
        let error = provider_release(&app, requires, &doc).unwrap_err();
        assert!(error.contains(missing), "{error}");
    }
    for (only, missing) in [(RECORDING, "geolocation"), ("geolocation", RECORDING)] {
        doc["grants"] = serde_json::json!([only]);
        assert!(provider_release(&app, BOTH, &doc)
            .unwrap_err()
            .contains(&format!("Add {missing} ")));
    }
}

#[test]
fn seeded_location_recording_takes_one_grant_on_ios_and_android() {
    let app = App::new();
    provider_release(&app, BOTH, &location_manifest()).unwrap();
    for path in ["macos/Scanner.swift", "android/Scanner.kt", "web/index.js"] {
        app.file(&format!("modules/scanner/{path}"), "");
    }
    let android = || release_for(&app.0, Target::Android, "map", &["local/scanner"]);
    android().unwrap();
    for (only, missing) in [(RECORDING, "geolocation"), ("geolocation", RECORDING)] {
        let mut doc = location_manifest();
        doc["grants"] = serde_json::json!([only]);
        app.file("app.json", &doc.to_string());
        let error = android().unwrap_err();
        assert!(error.contains(&format!("Add {missing} ")), "{error}");
    }
    for target in [Target::Macos, Target::Web] {
        let error = load(&app.0, "local/scanner", target).unwrap_err();
        assert!(
            error.contains(RECORDING) && error.contains("iOS or Android"),
            "{error}"
        );
    }
    app.file(
        "modules/scanner/module.contract",
        &format!("module:\n  requires {RECORDING}\n  present start() -> bool\n"),
    );
    let error = load(&app.0, "local/scanner", Target::Android).unwrap_err();
    assert!(error.contains("requires geolocation "), "{error}");
}

#[test]
fn seeded_launch_needs_the_app_its_provider_and_a_supported_host() {
    const LAUNCH: &str = "app.launch";
    let app = App::new();
    let doc = |grants: &[&str]| serde_json::json!({"packages":["local/scanner"], "grants":grants});
    let plain = provider_release(
        &app,
        "notifications.deliver",
        &doc(&["notifications.deliver"]),
    );
    let linked = provider_release(&app, LAUNCH, &doc(&[LAUNCH])).unwrap();
    assert!(plain.unwrap().check(&linked).is_err());
    let missing = provider_release(&app, LAUNCH, &doc(&[])).unwrap_err();
    assert!(missing.contains(&format!("Add {LAUNCH} ")), "{missing}");
    let grants = ["notifications.deliver", LAUNCH];
    let unused = provider_release(&app, grants[0], &doc(&grants)).unwrap_err();
    assert!(unused.contains(&format!("Remove {LAUNCH} ")), "{unused}");
    provider_release(&app, LAUNCH, &doc(&[LAUNCH])).unwrap();
    let empty = exact_plan::Plan::default();
    assert!(release(&app.0, &empty, Target::Macos).unwrap().is_none());
    let unused = release(&app.0, &empty, Target::Ios).unwrap_err();
    assert!(unused.contains("Remove app.launch"), "{unused}");
    for path in ["macos/Scanner.swift", "android/Scanner.kt", "web/index.js"] {
        app.file(&format!("modules/scanner/{path}"), "");
    }
    let error = load(&app.0, "local/scanner", Target::Web).unwrap_err();
    assert!(
        error.contains("app.launch requires iOS, macOS or Android"),
        "{error}"
    );
    for target in [Target::Macos, Target::Android] {
        let release = || release_for(&app.0, target, "map", &["local/scanner"]);
        app.file("app.json", &doc(&[LAUNCH]).to_string());
        release().unwrap();
        app.file("app.json", &doc(&[]).to_string());
        let missing = release().unwrap_err();
        assert!(missing.contains(&format!("Add {LAUNCH} ")), "{missing}");
    }
}

#[test]
fn seeded_ios_location_refusals_explain_both_safe_configurations() {
    let app = App::new();
    for requires in ["geolocation", BOTH] {
        let mut doc = location_manifest();
        if requires == "geolocation" {
            doc["grants"] = serde_json::json!(["geolocation"]);
        }
        for field in [
            "NSLocationAlwaysUsageDescription",
            "NSLocationAlwaysAndWhenInUseUsageDescription",
            "host.ios.backgroundModes",
        ] {
            let mut other = doc.clone();
            if field == "host.ios.backgroundModes" {
                other["host"]["ios"]["backgroundModes"] = serde_json::json!(["location"]);
            } else {
                other["apple"]["permissions"][field] = "Track visits.".into();
            }
            let error = provider_release(&app, requires, &other).unwrap_err();
            for hint in [
                field,
                "When In Use",
                RECORDING,
                "allowsBackgroundLocationUpdates",
                "terminates",
                PURPOSE,
            ] {
                assert!(error.contains(hint), "{error}");
            }
        }
        for blank in [Value::Null, "   ".into()] {
            doc["apple"]["permissions"][PURPOSE] = blank;
            assert!(provider_release(&app, requires, &doc)
                .unwrap_err()
                .contains(PURPOSE));
        }
    }
    for grant in ["geolocation-background", "geolocation.always"] {
        let mut doc = location_manifest();
        doc["grants"] = serde_json::json!([grant]);
        assert!(provider_release(&app, grant, &doc)
            .unwrap_err()
            .contains("When In Use"));
    }
}

#[test]
fn seeded_ios_location_pins_recording_and_purpose_to_the_binary() {
    let mut doc = location_manifest();
    let app = App::new();
    let reject = |binary: &Release, update: &Release| {
        assert!(binary.check(update).is_err());
        assert!(!update
            .delivery_capabilities()
            .is_subset(&binary.delivery_capabilities()));
    };
    let linked = provider_release(&app, BOTH, &doc).unwrap();
    let mut missing = linked.clone();
    assert!(missing.grants.remove(&GrantSpec::Capability {
        name: RECORDING.into()
    }));
    reject(&missing, &linked);
    doc["apple"]["permissions"][PURPOSE] = "Another purpose.".into();
    let changed = provider_release(&app, BOTH, &doc).unwrap();
    reject(&linked, &changed);
    doc["grants"] = serde_json::json!(["geolocation"]);
    let foreground = provider_release(&app, "geolocation", &doc).unwrap();
    reject(&foreground, &changed);
    doc["apple"]["permissions"][PURPOSE] = "Center the map.".into();
    reject(
        &foreground,
        &provider_release(&app, "geolocation", &doc).unwrap(),
    );
}

#[test]
fn reading_desk_requires_its_declared_access() {
    check_browser_grants("reading-room", "local/reading-desk", 4);
}

#[test]
fn form_check_requires_automation() {
    check_browser_grants("form-check", "local/webview-automation", 1);
}

fn check_browser_grants(folder: &str, id: &str, count: usize) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps")
        .join(folder);
    let schema = load(&source, id, Target::Macos).unwrap();
    let required = &schema.slices[0].grants;
    apple_access(&source, id, Target::Macos, required).unwrap();

    let mut manifest: Value =
        serde_json::from_slice(&fs::read(source.join("app.json")).unwrap()).unwrap();
    let approved = manifest["grants"].as_array().unwrap().clone();
    assert_eq!(approved.len(), count);
    if id == "local/webview-automation" {
        assert_eq!(approved[0], "browser.automation");
    }
    let app = App::new();
    for index in 0..approved.len() {
        let mut grants = approved.clone();
        let denied = grants.remove(index);
        manifest["grants"] = Value::Array(grants);
        app.file("app.json", &manifest.to_string());
        let error = apple_access(&app.0, id, Target::Macos, required)
            .err()
            .expect("missing approval must block access");
        assert!(
            error.message.contains(denied.as_str().unwrap()),
            "{error:?}"
        );
    }
}

#[test]
fn ios_device_grants_select_only_the_approved_purpose() {
    let app = App::new();
    for (name, key) in [
        ("device.health-read", "NSHealthShareUsageDescription"),
        ("device.health-write", "NSHealthUpdateUsageDescription"),
        ("device.photos-add", "NSPhotoLibraryAddUsageDescription"),
        ("local-auth", "NSFaceIDUsageDescription"),
    ] {
        let required = [GrantSpec::Capability { name: name.into() }];
        let access = |target| apple_access(&app.0, "local/scanner", target, &required);
        let mut doc = serde_json::json!({
            "grants": [name],
            "apple": {"permissions": {
                (key): "  ",
                "NSPhotoLibraryUsageDescription": "Browse albums."
            }}
        });
        app.file("app.json", &doc.to_string());
        let Err(error) = access(Target::Ios) else {
            panic!("accepted a blank purpose for {name}");
        };
        assert_eq!(error.missing_purpose, Some(key));
        assert!(error.message.contains(name));
        assert!(access(Target::Macos).unwrap().purposes.is_empty());

        doc["apple"]["permissions"][key] = "  Track a workout.  ".into();
        app.file("app.json", &doc.to_string());
        assert_eq!(
            access(Target::Ios).unwrap().purposes,
            BTreeMap::from([(key.into(), "Track a workout.".into())])
        );
    }
}

/// What Apple's documentation asks of each host, written out so that a lost row or column fails.
#[test]
fn seeded_device_grants_reach_both_apple_hosts() {
    const BLUETOOTH: &str = "NSBluetoothAlwaysUsageDescription";
    const CALENDAR: &str = "NSCalendarsFullAccessUsageDescription";
    const REMINDERS: &str = "NSRemindersFullAccessUsageDescription";
    const PHOTOS: &str = "NSPhotoLibraryUsageDescription";
    const LAN: &str = "NSLocalNetworkUsageDescription";
    const PERSONAL: &str = "com.apple.security.personal-information";
    let app = App::new();
    for (names, ios, macos, flag, mode, entitlement) in [
        (
            vec!["device.bluetooth"],
            Some(BLUETOOTH),
            Some(BLUETOOTH),
            None,
            None,
            Some("com.apple.security.device.bluetooth".to_owned()),
        ),
        (
            vec!["device.bluetooth", "device.bluetooth-background"],
            Some(BLUETOOTH),
            Some(BLUETOOTH),
            None,
            Some("bluetooth-central"),
            Some("com.apple.security.device.bluetooth".to_owned()),
        ),
        (
            vec!["device.calendar"],
            Some(CALENDAR),
            Some(CALENDAR),
            None,
            None,
            Some(format!("{PERSONAL}.calendars")),
        ),
        // Apple keeps reminders and calendars behind one entitlement.
        (
            vec!["reminders.write"],
            Some(REMINDERS),
            Some(REMINDERS),
            None,
            None,
            Some(format!("{PERSONAL}.calendars")),
        ),
        (
            vec!["device.photos"],
            Some(PHOTOS),
            Some(PHOTOS),
            Some("PHPhotoLibraryPreventAutomaticLimitedAccessAlert"),
            None,
            Some(format!("{PERSONAL}.photos-library")),
        ),
        // The older name keeps the alert that iOS shows by itself.
        (
            vec!["photos.library"],
            Some(PHOTOS),
            Some(PHOTOS),
            None,
            None,
            Some(format!("{PERSONAL}.photos-library")),
        ),
        (
            vec!["device.local-network"],
            Some(LAN),
            Some(LAN),
            None,
            None,
            None,
        ),
        (
            vec!["device.tracking"],
            Some("NSUserTrackingUsageDescription"),
            None,
            None,
            None,
            None,
        ),
        (vec!["device.motion"], None, None, None, None, None),
        // Scheduled work has its own setting, and an app may name a device of its own.
        (vec!["device.background-sync"], None, None, None, None, None),
        (vec!["device.meter"], None, None, None, None, None),
    ] {
        let required: Vec<_> = names
            .iter()
            .map(|name| GrantSpec::Capability {
                name: (*name).into(),
            })
            .collect();
        for (target, key) in [(Target::Ios, ios), (Target::Macos, macos)] {
            let mut doc = serde_json::json!({ "grants": names });
            let access = |doc: &Value| {
                app.file("app.json", &doc.to_string());
                apple_access(&app.0, "local/scanner", target, &required)
            };
            if let Some(key) = key {
                let error = access(&doc).err().expect("a purpose is missing");
                assert_eq!(error.missing_purpose, Some(key), "{names:?}");
                doc["apple"]["permissions"][key] = " Talk to the strap. ".into();
            }
            let access = access(&doc).unwrap();
            let phone = target == Target::Ios;
            assert_eq!(
                access.purposes,
                key.map(|key| (key.into(), "Talk to the strap.".into()))
                    .into_iter()
                    .collect(),
                "{names:?}"
            );
            assert!(access.flags.iter().eq(flag.iter().filter(|_| phone)));
            assert!(access
                .background_modes
                .iter()
                .eq(mode.iter().filter(|_| phone)));
            assert!(access
                .entitlements
                .iter()
                .eq(entitlement.iter().filter(|_| !phone)));
        }
    }
}

#[test]
fn background_bluetooth_needs_the_foreground_grant_in_the_module_and_the_app() {
    let app = App::new();
    let mut doc = serde_json::json!({
        "packages": ["local/scanner"],
        "grants": ["device.bluetooth", "device.bluetooth-background"],
        "apple": {"permissions": {"NSBluetoothAlwaysUsageDescription": "Read your heart rate."}}
    });
    let alone = provider_release(&app, "device.bluetooth-background", &doc).unwrap_err();
    assert!(alone.contains("requires device.bluetooth "), "{alone}");
    let both = "device.bluetooth\n  requires device.bluetooth-background";
    let linked = provider_release(&app, both, &doc).unwrap();
    // Only iOS has the mode. The same module still serves the other hosts.
    app.file("modules/scanner/macos/Scanner.swift", "");
    app.file("modules/scanner/android/Scanner.kt", "");
    for target in [Target::Macos, Target::Android] {
        load(&app.0, "local/scanner", target).unwrap();
    }
    let plain = provider_release(&app, "device.bluetooth", &doc).unwrap();
    assert!(plain.check(&linked).is_err());
    doc["grants"] = serde_json::json!(["device.bluetooth"]);
    let error = provider_release(&app, both, &doc).unwrap_err();
    assert!(error.contains("Add device.bluetooth-background"), "{error}");
}

#[test]
fn private_cloud_compute_needs_ios_and_approval() {
    let app = App::new();
    let grant = "device.private-cloud-compute";
    let mut doc = serde_json::json!({"packages": ["local/scanner"], "grants": [grant]});
    let other = serde_json::json!({"packages": ["local/scanner"], "grants": ["device.login-item"]});
    let plain = provider_release(&app, "device.login-item", &other).unwrap();
    let linked = provider_release(&app, grant, &doc).unwrap();
    assert!(plain.check(&linked).is_err());
    for target in Target::ALL.into_iter().filter(|t| *t != Target::Ios) {
        let error = load(&app.0, "local/scanner", target).unwrap_err();
        assert!(
            error.contains(grant) && error.contains(target.as_str()),
            "{error}"
        );
    }
    doc["grants"] = serde_json::json!([]);
    let error = provider_release(&app, grant, &doc).unwrap_err();
    assert!(
        error.contains("Add device.private-cloud-compute"),
        "{error}"
    );
}

#[test]
fn background_health_needs_the_read_grant_and_is_for_ios() {
    let app = App::new();
    let mut doc = serde_json::json!({
        "packages": ["local/scanner"],
        "grants": ["device.health-read", "device.health-background"],
        "apple": {"permissions": {"NSHealthShareUsageDescription": "Read your sleep."}}
    });
    let alone = provider_release(&app, "device.health-background", &doc).unwrap_err();
    assert!(alone.contains("requires device.health-read "), "{alone}");
    let both = "device.health-read\n  requires device.health-background";
    let linked = provider_release(&app, both, &doc).unwrap();
    for target in Target::ALL.into_iter().filter(|t| *t != Target::Ios) {
        let error = load(&app.0, "local/scanner", target).unwrap_err();
        let says = format!(
            "device.health-background is iOS only. On {}",
            target.as_str()
        );
        assert!(error.contains(&says), "{error}");
    }
    let plain = provider_release(&app, "device.health-read", &doc).unwrap();
    assert!(plain.check(&linked).is_err());
    doc["grants"] = serde_json::json!(["device.health-read"]);
    let error = provider_release(&app, both, &doc).unwrap_err();
    assert!(error.contains("Add device.health-background"), "{error}");
}

#[test]
fn seeded_each_icloud_grant_pins_its_container() {
    for (grant, supported, instead) in [
        (
            "device.cloudkit",
            &[Target::Ios, Target::Macos][..],
            "CloudKit Web Services",
        ),
        (
            "device.icloud-documents",
            &[Target::Ios, Target::Macos],
            "a file that the person picks",
        ),
    ] {
        let app = App::new();
        app.file("modules/scanner/macos/Scanner.swift", "");
        app.file(
            "modules/scanner/module.contract",
            &format!("module:\n  requires {grant}\n  present start() -> bool\n"),
        );
        for target in Target::ALL {
            if !supported.contains(&target) {
                let error = load(&app.0, "local/scanner", target).unwrap_err();
                assert!(
                    error.contains(grant)
                        && error.contains(target.as_str())
                        && error.contains(instead),
                    "{error}"
                );
                continue;
            }
            let release = |line: &str| {
                let doc = serde_json::json!({"packages": ["local/scanner"], "grants": [line]});
                app.file("app.json", &doc.to_string());
                release_for(&app.0, target, "map", &["local/scanner"])
            };
            let own = release(grant).unwrap();
            let shared = release(&format!("{grant} iCloud.org.example.shared")).unwrap();
            assert!(own.check(&own).is_ok());
            assert!(own.check(&shared).unwrap_err().contains("new binary"));
            let error = release("device.calendar").unwrap_err();
            assert!(
                error.contains(&format!("Add {grant} to app.json")),
                "{error}"
            );
        }
    }
}

#[test]
fn apple_photo_reader_needs_a_declared_purpose_and_tracks_changes() {
    let app = App::new();
    app.file(
        "modules/scanner/module.contract",
        "module:\n  requires photos.library\n  present scan() -> string\n",
    );
    let record = |purpose: &str| {
        let doc = serde_json::json!({
            "packages":["local/scanner"],"grants":["photos.library"],
            "apple":{"permissions":{"NSPhotoLibraryUsageDescription":purpose}}
        });
        app.file("app.json", &doc.to_string());
        release_for(&app.0, Target::Ios, "shop", &["local/scanner"])
    };
    let reader = record("Read test album").unwrap();
    assert!(reader
        .check(&record("Read a different album").unwrap())
        .is_err());
    assert!(record("  ")
        .unwrap_err()
        .contains("NSPhotoLibraryUsageDescription"));
}

#[test]
fn seeded_ios_call_transport_needs_its_own_microphone_and_both_approvals() {
    let app = App::new();
    let mic = "media.microphone";
    let calls = "device.calls";
    let purpose = "NSMicrophoneUsageDescription";
    let mut doc = serde_json::json!({
        "packages":["local/scanner"], "grants":[mic, calls],
        "apple":{"permissions":{(purpose):"  Talk during calls.  "}}
    });
    let both = "media.microphone\n  requires device.calls";
    let linked = provider_release(&app, both, &doc).unwrap();
    for target in [Target::Web, Target::Macos, Target::Android, Target::Linux] {
        let error = load(&app.0, "local/scanner", target).unwrap_err();
        assert!(
            error.contains(calls) && error.contains("iOS only"),
            "{error}"
        );
    }
    let module = load(&app.0, "local/scanner", Target::Ios).unwrap();
    let access = apple_access(
        &app.0,
        "local/scanner",
        Target::Ios,
        &module.slices[0].grants,
    )
    .unwrap();
    assert_eq!(
        access.background_modes,
        BTreeSet::from(["audio".into(), "voip".into()])
    );
    assert_eq!(access.purposes[purpose], "Talk during calls.");
    let partial = provider_release(&app, calls, &doc).unwrap_err();
    assert!(partial.contains(mic), "{partial}");
    for (only, missing) in [(calls, mic), (mic, calls)] {
        doc["grants"] = serde_json::json!([only]);
        let error = provider_release(&app, both, &doc).unwrap_err();
        assert!(error.contains(missing), "{error}");
    }
    let plain = provider_release(&app, mic, &doc).unwrap();
    assert!(plain.check(&linked).is_err());
    assert!(!linked
        .delivery_capabilities()
        .is_subset(&plain.delivery_capabilities()));
    doc["grants"] = serde_json::json!([mic, calls]);
    doc["apple"]["permissions"][purpose] = "   ".into();
    assert!(provider_release(&app, both, &doc)
        .unwrap_err()
        .contains(purpose));
}

#[test]
fn seeded_ios_calls_reject_unowned_modes_and_push_wake() {
    let app = App::new();
    app.file(
        "modules/scanner/module.contract",
        "module:\n  requires device.calls-push\n  present start() -> bool\n",
    );
    for error in [
        load(&app.0, "local/scanner", Target::Ios).unwrap_err(),
        declaration(&app.0, "local/scanner").unwrap_err(),
    ] {
        assert!(error.contains("Remove device.calls-push"), "{error}");
    }
    for (mode, grants) in [
        ("audio", &["device.calls"][..]),
        ("voip", &[]),
        ("bluetooth-central", &[]),
        ("fetch", &[]),
        ("external-accessory", &[]),
    ] {
        let doc = serde_json::json!({"host":{"ios":{"backgroundModes":[mode]}},"grants":grants});
        let error = check_ios_background(&doc, &BTreeSet::new()).unwrap_err();
        assert!(
            error.contains(mode) && error.contains("host.ios.backgroundModes"),
            "{error}"
        );
    }
    let doc = serde_json::json!({"host":{"ios":{"backgroundModes":["audio","bluetooth-central"]}}});
    let error = ios_background_audio(&doc, ["local/scanner"], false).unwrap_err();
    assert!(error.contains("device.bluetooth-background"), "{error}");
    for grant in [
        "device.calls",
        "device.calls purpose.calls",
        "device.calls-push",
    ] {
        let doc = serde_json::json!({"grants":[grant]});
        let error = check_ios_background(&doc, &BTreeSet::new()).unwrap_err();
        assert!(error.contains("device.calls"), "{error}");
    }
    let doc = serde_json::json!({
        "packages":["local/scanner","local/barcode"],
        "grants":["media.microphone","device.calls"],
        "apple":{"permissions":{"NSMicrophoneUsageDescription":"Talk during calls."}}
    });
    for provider in ["barcode", "scanner"] {
        app.file(&format!("modules/{provider}/ios/Transport.swift"), "");
        app.file(&format!("modules/{provider}/module.contract"),
            "module:\n  requires media.microphone\n  requires device.calls\n  present connect() -> bool\n");
    }
    app.file("app.json", &doc.to_string());
    let error = release_for(
        &app.0,
        Target::Ios,
        "calls",
        &["local/scanner", "local/barcode"],
    )
    .unwrap_err();
    for name in ["local/scanner", "local/barcode", "device.calls"] {
        assert!(error.contains(name), "{error}");
    }
}

#[test]
fn seeded_ios_speech_capture_cannot_take_over_call_audio() {
    let app = App::new();
    let mut doc = serde_json::json!({
        "packages":["local/scanner","local/speech"],
        "grants":["media.microphone","device.calls","speech.recognize"],
        "apple":{"permissions":{"NSMicrophoneUsageDescription":"Talk during calls.",
                               "NSSpeechRecognitionUsageDescription":"Dictate replies."}}
    });
    for (path, source) in install::files("speech").unwrap() {
        app.file(&format!("modules/speech/{path}"), &source);
    }
    provider_release(&app, "media.microphone\n  requires device.calls", &doc).unwrap();
    let error = release_for(
        &app.0,
        Target::Ios,
        "calls",
        &["local/speech", "local/scanner"],
    )
    .unwrap_err();
    assert!(
        error.contains("speech.recognize") && error.contains("device.calls"),
        "{error}"
    );
    doc["grants"] = serde_json::json!(["media.microphone", "speech.recognize"]);
    app.file("app.json", &doc.to_string());
    release_for(&app.0, Target::Ios, "calls", &["local/speech"]).unwrap();
}

#[test]
fn apple_picked_files_require_a_temporary_read_grant() {
    let app = App::new();
    for target in [Target::Ios, Target::Macos] {
        for (scope, allowed) in [("app:/tmp", true), ("doc:/", false), ("app:/data", false)] {
            let grant = format!("fs.read {scope}");
            app.file(
                "app.json",
                &serde_json::json!({"grants":[grant]}).to_string(),
            );
            let required = [GrantSpec::Capability {
                name: "fs.read".into(),
            }];
            let result = apple_access(&app.0, "local/scanner", target, &required);
            assert_eq!(result.is_ok(), allowed, "{} {grant}", target.as_str());
        }
    }
}

#[test]
fn mac_provider_writes_need_a_bare_grant_and_ios_needs_the_temporary_folder() {
    let app = App::new();
    app.file("modules/scanner/macos/Scanner.swift", "");
    app.file(
        "modules/scanner/module.contract",
        "module:\n  requires fs.write\n  async save() -> string\n",
    );
    let release = |target, grants: &[&str]| {
        let id = "local/scanner";
        app.file(
            "app.json",
            &serde_json::json!({"packages":[id], "grants":grants}).to_string(),
        );
        release_for(&app.0, target, "notes", &[id])
    };
    let linked = release(Target::Macos, &["fs.write"]).unwrap();
    assert!(linked.grants.contains(&GrantSpec::Capability {
        name: "fs.write".into(),
    }));
    for grants in [
        &[][..],
        &["fs.read app:/tmp"],
        &["fs.write app:/tmp"],
        &["fs.write app:/"],
        &["fs.write doc:/"],
        &["fs.write app:/data\nfs.write"],
    ] {
        let error = release(Target::Macos, grants).unwrap_err();
        for word in [
            "`fs.write`",
            "without a path",
            "fs.read app:/tmp",
            "releasePickedFile",
        ] {
            assert!(error.contains(word), "{error}");
        }
    }
    let error = release(Target::Ios, &["fs.write"]).unwrap_err();
    assert!(error.contains("fs.write app:/tmp"), "{error}");
    release(Target::Ios, &["fs.write app:/tmp"]).unwrap();
}

#[test]
fn seeded_a_grant_writes_an_optional_text_only_if_the_app_gives_one() {
    let app = App::new();
    let access = |target, grant: &str, permissions: Value| {
        let doc = serde_json::json!({"grants":[grant],"apple":{"permissions":permissions}});
        app.file("app.json", &doc.to_string());
        let required = [GrantSpec::Capability { name: grant.into() }];
        apple_access(&app.0, "local/scanner", target, &required).unwrap()
    };
    let photos = "com.apple.security.personal-information.photos-library";
    let location = "com.apple.security.personal-information.location";
    for (target, grant, key, entitlement) in [
        (
            Target::Ios,
            "device.motion",
            "NSMotionUsageDescription",
            None,
        ),
        (
            Target::Macos,
            "device.motion",
            "NSMotionUsageDescription",
            None,
        ),
        (
            Target::Macos,
            "device.health-read",
            "NSHealthShareUsageDescription",
            None,
        ),
        (
            Target::Macos,
            "device.photos-add",
            "NSPhotoLibraryAddUsageDescription",
            Some(photos),
        ),
        (
            Target::Macos,
            "geolocation",
            "NSLocationUsageDescription",
            Some(location),
        ),
    ] {
        let without = access(target, grant, serde_json::json!({}));
        assert!(without.optional_purposes.is_empty() && without.entitlements.is_empty());
        let with = access(target, grant, serde_json::json!({(key):" Why. "}));
        assert_eq!(with.optional_purposes[key], "Why.", "{grant}");
        assert_eq!(with.entitlements.first().copied(), entitlement, "{grant}");
        // An app that shipped before the build wrote the text keeps its updates.
        let record = |access| serde_json::to_string::<AppleAccess>(access).unwrap();
        assert_eq!(record(&with), record(&without));
    }
}

#[test]
fn gallery_requires_a_press_and_only_add_access() {
    let app = App::new();
    for (path, source) in install::files("gallery").unwrap() {
        app.file(&format!("modules/gallery/{path}"), &source);
    }
    let mut doc = serde_json::json!({
        "packages":["local/gallery"], "grants":["device.photos-add"],
        "apple":{"permissions":{"NSPhotoLibraryAddUsageDescription":"Save an edited copy."}}
    });
    app.file("app.json", &doc.to_string());
    for target in [Target::Ios, Target::Android] {
        let schema = load(&app.0, "local/gallery", target).unwrap();
        let [save] = schema.operations.as_slice() else {
            panic!("expected only saveImage")
        };
        assert_eq!(save.name, "saveImage");
        // A press runs in Contract, where the app can pass a path but not raw bytes.
        assert_eq!(save.args.len(), 1);
        assert_eq!(save.args[0].name, "path");
        assert!(matches!(save.args[0].ty, TypeRef::String { .. }));
        assert!(matches!(save.result, TypeRef::String { .. }));
        assert!(save.requires_user_activation && save.requires_foreground);
        release_for(&app.0, target, "camera", &["local/gallery"]).unwrap();
    }
    assert!(load(&app.0, "local/gallery", Target::Web).is_err());
    doc["apple"]["permissions"] = serde_json::json!({});
    app.file("app.json", &doc.to_string());
    let error = release_for(&app.0, Target::Ios, "camera", &["local/gallery"]).unwrap_err();
    assert!(
        error.contains("NSPhotoLibraryAddUsageDescription"),
        "{error}"
    );
}

#[test]
fn system_audio_needs_only_its_mac_purpose() {
    let app = App::new();
    let name = "device.system-audio-recording";
    let key = "NSAudioCaptureUsageDescription";
    let required = [GrantSpec::Capability { name: name.into() }];
    let access = || apple_access(&app.0, "local/system-audio", Target::Macos, &required);
    let mut doc = serde_json::json!({
        "packages":["local/system-audio"], "grants":[name],
        "apple":{"permissions":{(key):" "}}
    });
    app.file("app.json", &doc.to_string());
    assert_eq!(access().err().unwrap().missing_purpose, Some(key));
    doc["apple"]["permissions"][key] = "Record the meeting.".into();
    app.file("app.json", &doc.to_string());
    let approved = access().unwrap();
    assert_eq!(approved.purposes.len(), 1);
    assert_eq!(approved.purposes[key], "Record the meeting.");
    assert!(approved.entitlements.is_empty());
    for (path, source) in install::files("system-audio").unwrap() {
        app.file(&format!("modules/system-audio/{path}"), &source);
    }
    let release = || release_for(&app.0, Target::Macos, "meeting", &["local/system-audio"]);
    release().unwrap();
    for target in Target::ALL.into_iter().filter(|t| *t != Target::Macos) {
        let error = load(&app.0, "local/system-audio", target).unwrap_err();
        assert!(error.contains(name) && error.contains("macOS"), "{error}");
    }
    doc["grants"] = serde_json::json!(["media.microphone"]);
    app.file("app.json", &doc.to_string());
    assert!(release().unwrap_err().contains(name));
}

#[test]
fn ios_calls_push_requires_a_selected_transport_and_receiver() {
    let doc = serde_json::json!({"grants":["media.microphone","device.calls","device.calls-push"]});
    let mut selected = BTreeSet::new();
    for name in ["media.microphone", "device.calls", "device.calls-push"] {
        assert!(check_ios_background(&doc, &selected).is_err());
        selected.insert(GrantSpec::Capability { name: name.into() });
    }
    check_ios_background(&doc, &selected).unwrap();
    let missing = serde_json::json!({"grants":["device.calls-push"]});
    let error = check_ios_background(&missing, &selected).unwrap_err();
    assert!(
        error.contains("app.json") && error.contains("device.calls "),
        "{error}"
    );
}

#[test]
fn spotlight_needs_an_apple_host_and_the_apps_approval() {
    let app = App::new();
    let doc = |grants: &[&str]| serde_json::json!({"packages":["local/scanner"], "grants":grants});
    let grant = "app.spotlight";
    let error = provider_release(&app, grant, &doc(&[])).unwrap_err();
    assert!(error.contains("Add app.spotlight"), "{error}");
    provider_release(&app, grant, &doc(&[grant])).unwrap();
    app.file("modules/scanner/macos/Scanner.swift", "");
    release_for(&app.0, Target::Macos, "map", &["local/scanner"]).unwrap();
    for target in [Target::Ios, Target::Macos] {
        let error = release(&app.0, &exact_plan::Plan::default(), target).unwrap_err();
        assert!(error.contains("Remove app.spotlight"), "{error}");
    }
    for target in Target::ALL {
        if !matches!(target, Target::Ios | Target::Macos) {
            let error = load(&app.0, "local/scanner", target).unwrap_err();
            assert!(
                error.contains("app.spotlight requires iOS or macOS"),
                "{error}"
            );
        }
    }
}

#[test]
fn remote_notification_is_fixed_in_the_signed_app() {
    let app = App::new();
    let mut doc =
        serde_json::json!({"app":{"id":"org.example.sync"},"grants":["notifications.push"]});
    let record = |doc: &Value| {
        app.file("app.json", &doc.to_string());
        inspect(&app.0, &exact_plan::Plan::default(), Target::Ios).unwrap()
    };
    let plain = record(&doc);
    doc["host"]["ios"]["backgroundModes"] = serde_json::json!(["remote-notification"]);
    let sync = record(&doc);
    assert!(plain
        .check(&sync)
        .unwrap_err()
        .contains("remote-notification"));
    assert_ne!(plain.delivery_capabilities(), sync.delivery_capabilities());
    sync.check(&plain).unwrap();
    let mut builder = exact_plan::builder::PlanBuilder::from_plan(exact_plan::Plan::default());
    let body = builder.code(exact_plan::asm::Asm::new());
    let action = builder.action("receive", &[], &[], body);
    builder.module_event(("", NOTIFICATIONS), PUSH_MESSAGE, action, "wake", 1, 25_000);
    let wake = inspect(&app.0, builder.plan(), Target::Ios).unwrap();
    assert!(sync.check(&wake).unwrap_err().contains(PUSH_MESSAGE));
    assert_ne!(sync.delivery_capabilities(), wake.delivery_capabilities());
    wake.check(&sync).unwrap();

    // The original delegate sent only data. A plan requiring action cannot run there.
    let mut old = serde_json::to_value(&sync).unwrap();
    old["push_wakes"] = serde_json::json!(true);
    let old: Release = serde_json::from_value(old).unwrap();
    assert!(!wake
        .delivery_capabilities()
        .is_subset(&old.delivery_capabilities()));
    assert!(old.check(&wake).unwrap_err().contains(PUSH_MESSAGE));
}

#[test]
fn push_registration_needs_an_ios_swift_provider_and_a_new_binary() {
    let app = App::new();
    let doc = serde_json::json!({"packages":["local/scanner"],"grants":[PUSH_REGISTRATION]});
    let declaration = "module:\n  async start() -> bool\n";
    app.file("app.json", &doc.to_string());
    app.file("modules/scanner/module.contract", declaration);
    let release = |host| release_for(&app.0, host, "map", &["local/scanner"]);
    let plain = release(Target::Ios).unwrap();
    app.file(
        "modules/scanner/module.contract",
        &declaration.replace("module:", &format!("module:\n  {PUSH_REQUIREMENT}")),
    );
    let requested = release(Target::Ios).unwrap();
    assert!(plain.check(&requested).is_err());
    for host in Target::ALL.into_iter().filter(|h| *h != Target::Ios) {
        let error = release(host).unwrap_err();
        assert!(error.contains(PUSH_REQUIREMENT), "{host:?}: {error}");
    }
    fs::rename(app.0.join("modules/scanner/ios"), app.0.join("unused")).unwrap();
    app.file("modules/scanner/rust/lib.rs", "");
    let error = release(Target::Ios).unwrap_err();
    assert!(error.contains("Swift provider"), "{error}");
}

#[test]
fn live_watch_pulse_needs_its_own_companion_even_without_grants() {
    let app = App::new();
    for (name, contents) in install::files("watch-pulse").unwrap() {
        app.file(&format!("modules/watch-pulse/{name}"), &contents);
    }
    let record = |watch: Value| {
        let doc = serde_json::json!({"packages":["local/watch-pulse"], "watch":watch});
        app.file("app.json", &doc.to_string());
        release_for(&app.0, Target::Ios, "camera", &["local/watch-pulse"])
    };
    let mut watch = serde_json::json!({"source":"watch.contract","component":"Workout"});
    record(watch.clone()).unwrap();
    watch["sync"] = serde_json::json!({"state":["saved"]});
    assert!(record(watch).unwrap_err().contains("watch.sync"));
    assert!(record(Value::Null).unwrap_err().contains("watch.source"));
}

#[test]
fn face_tracking_requires_camera_access() {
    let app = App::new();
    let id = "local/face-tracking";
    for (path, source) in install::files("face-tracking").unwrap() {
        app.file(&format!("modules/face-tracking/{path}"), &source);
    }
    let mut doc = serde_json::json!({"packages":[id],"grants":[]});
    app.file("app.json", &doc.to_string());
    let record = |target| release_for(&app.0, target, "avatar", &[id]);
    let apple = [Target::Ios, Target::Macos];
    for target in apple {
        let error = record(target).unwrap_err();
        assert!(error.contains("Add media.camera to app.json"), "{error}");
    }
    for target in [Target::Ios, Target::Macos, Target::Android] {
        let schema = load(&app.0, id, target).unwrap();
        let start = &schema.operations[0];
        assert!(start.requires_user_activation && start.requires_foreground);
    }
    doc["grants"] = serde_json::json!(["media.camera"]);
    doc["android"] = serde_json::json!({"permissions":["android.permission.CAMERA"]});
    app.file("app.json", &doc.to_string());
    let android = record(Target::Android).unwrap();
    assert!(android.grants.contains(&GrantSpec::Capability {
        name: "media.camera".into()
    }));
    for target in apple {
        assert!(record(target)
            .unwrap_err()
            .contains("NSCameraUsageDescription"));
    }
    doc["apple"] =
        serde_json::json!({"permissions":{"NSCameraUsageDescription":"Animate your avatar."}});
    app.file("app.json", &doc.to_string());
    for target in apple {
        record(target).unwrap();
    }
    for target in [Target::Web, Target::Linux, Target::Windows, Target::Tvos] {
        let error = load(&app.0, id, target).unwrap_err();
        assert!(error.contains("startFaceTracking"), "{target:?}: {error}");
    }
}

#[test]
fn sharing_a_group_keeps_the_app_receipt_and_the_other_grants_private() {
    let app = App::new();
    let id = "org.example.editor";
    let provider = "local/scanner";
    let widget = "org.example.editor.widgets";
    let group = "group:group.example.editor/";
    app.file(
        "modules/scanner/module.contract",
        &format!("module:\n  requires {group}\n  requires device.midi\n  async save() -> bool\n"),
    );
    let mut builder = exact_plan::builder::PlanBuilder::new(0, 0);
    let ty = builder.primitive(exact_plan::TypeKind::Bool);
    let source = builder.source("save", &[], ty);
    builder.module(
        source,
        ("scanner", provider),
        "save",
        true,
        false,
        "",
        "",
        "",
    );
    let mut bundles = IosBundles {
        app_id: id.into(),
        extensions: BTreeSet::from([widget.into()]),
        requirements: vec![],
    };
    let mut prior = None;
    for extensions in [vec![], vec![widget]] {
        let doc = serde_json::json!({
            "app":{"id":id}, "packages":[provider], "grants":[group, "device.midi"],
            "host":{"ios":{"appGroups":[{
                "id":"group.example.editor","module":provider,"extensions":extensions
            }]}}
        });
        app.file("app.json", &doc.to_string());
        let receipt = release_with_bundles(
            &app.0,
            builder.plan(),
            Target::Ios,
            vec![],
            Some(&mut bundles),
        )
        .unwrap()
        .unwrap();
        assert_eq!(receipt.surface.artifact_id, id);
        assert_eq!(receipt.grants.len(), 2);
        assert_eq!(
            receipt,
            release_for(&app.0, Target::Ios, id, &[provider]).unwrap()
        );
        assert_eq!(&receipt, prior.get_or_insert_with(|| receipt.clone()));
        let row = bundles
            .requirements
            .iter()
            .find(|r| r.artifact_id == widget)
            .unwrap();
        let only_group = extensions
            .iter()
            .map(|_| GrantSpec::Capability { name: group.into() })
            .collect::<BTreeSet<_>>();
        assert_eq!(row.grants, only_group);
    }
}

#[test]
fn process_speech_needs_playback_and_speech_only_on_mac() {
    let app = App::new();
    for (path, source) in install::files("process-speech").unwrap() {
        app.file(&format!("modules/process-speech/{path}"), &source);
    }
    let capture = "device.system-audio-recording";
    let speech = "speech.recognize";
    let mut doc = serde_json::json!({
        "packages":["local/process-speech"],
        "apple":{"permissions":{"NSAudioCaptureUsageDescription":"Hear the call.",
        "NSSpeechRecognitionUsageDescription":"Caption the call."}}
    });
    let release = || release_for(&app.0, Target::Macos, "meeting", &["local/process-speech"]);
    for (allowed, missing) in [(capture, speech), (speech, capture)] {
        doc["grants"] = serde_json::json!([allowed]);
        app.file("app.json", &doc.to_string());
        assert!(release().unwrap_err().contains(missing));
    }
    doc["grants"] = serde_json::json!([speech, capture]);
    app.file("app.json", &doc.to_string());
    release().unwrap();
    for target in Target::ALL.into_iter().filter(|t| *t != Target::Macos) {
        let error = load(&app.0, "local/process-speech", target).unwrap_err();
        assert!(
            error.contains(capture) && error.contains("macOS"),
            "{error}"
        );
    }
}

#[test]
fn background_url_session_needs_an_approved_ios_launch_provider() {
    let app = App::new();
    let grant = "app.background-url-session";
    let both = format!("{grant}\n  requires app.launch");
    let mut doc = serde_json::json!({"packages":["local/scanner"], "grants":[grant,"app.launch"]});
    let error = provider_release(&app, grant, &doc).unwrap_err();
    assert!(error.contains("requires app.launch"), "{error}");
    provider_release(&app, &both, &doc).unwrap();
    for target in Target::ALL {
        if target != Target::Ios {
            let error = load(&app.0, "local/scanner", target).unwrap_err();
            assert!(
                error.contains("app.background-url-session requires iOS"),
                "{error}"
            );
        }
    }
    let error = provider_release(&app, "app.launch", &doc).unwrap_err();
    assert!(
        error.contains("Remove app.background-url-session"),
        "{error}"
    );
    doc["grants"] = serde_json::json!(["app.launch"]);
    let error = provider_release(&app, &both, &doc).unwrap_err();
    assert!(error.contains("Add app.background-url-session"), "{error}");
}
