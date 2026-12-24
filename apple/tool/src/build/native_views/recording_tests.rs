use super::*;
use local::media::{LEVEL, PACKAGE_ID, START, START_VIDEO};

#[test]
fn recording_alone_selects_only_foreground_calls() {
    let app = tempfile::tempdir().unwrap();
    let entry = app.path().join("app.contract");
    fs::write(
        &entry,
        format!(
            r#"use {START} from "{PACKAGE_ID}"
component App:
  action record:
    {START}()
  view:
    button "Record" press=record
"#
        ),
    )
    .unwrap();
    let manifest = app.path().join("app.json");
    let mut app_json = serde_json::json!({
        "app":{"name":"Voice","id":"dev.exact.voice"},"packages":[PACKAGE_ID],
        "grants":["media.microphone"],
        "apple":{"permissions":{"NSMicrophoneUsageDescription":"Record a voice note."}}
    });
    fs::write(&manifest, app_json.to_string()).unwrap();
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&entry, "ios").unwrap()
    else {
        panic!("expected an ordinary app")
    };
    let pkg = ios(&plan, app.path()).unwrap();
    assert!(pkg.calls && pkg.temporary_files && !pkg.picked_files);
    assert!(!pkg.providers[0].bindings.contains(LEVEL));
    assert!(!pkg.background_calls);

    app_json["apple"]["permissions"] = serde_json::json!({});
    fs::write(manifest, app_json.to_string()).unwrap();
    let issues = crate::admit_ios_plan(&plan, app.path(), false).unwrap_err();
    assert_eq!(issues.len(), 1);
    assert_eq!(
        issues[0].key.as_deref(),
        Some("apple.permissions.NSMicrophoneUsageDescription")
    );
}

fn recording_providers(check: impl Fn(&Packages)) {
    let app = tempfile::tempdir().unwrap();
    let entry = app.path().join("app.contract");
    let manifest = app.path().join("app.json");
    let mut doc = serde_json::json!({
        "app":{"name":"Movie","id":"dev.exact.movie"},"packages":[PACKAGE_ID],
        "grants":["media.microphone","media.camera"],
        "apple":{"permissions":{"NSMicrophoneUsageDescription":"Sound","NSCameraUsageDescription":"Video"}}
    });
    for calls in [
        &[START][..],
        &[START_VIDEO],
        &[START, START_VIDEO],
        &[START, START_VIDEO, LEVEL],
    ] {
        let video = calls.contains(&START_VIDEO);
        let level = calls.contains(&LEVEL);
        let mut source = format!(
            "use {} from \"{PACKAGE_ID}\"\ncomponent App:\n",
            calls.join(", ")
        );
        if level {
            writeln!(source, "  resource level = {LEVEL}() as shape number").unwrap();
        }
        let actions = calls.iter().filter(|name| **name != LEVEL);
        for name in actions.clone() {
            writeln!(source, "  action do{name}:\n    {name}()").unwrap();
        }
        source.push_str("  view:\n    column:\n");
        if level {
            source.push_str("      text `${level}`\n");
        }
        for name in actions {
            writeln!(source, "      button \"{name}\" press=do{name}").unwrap();
        }
        fs::write(&entry, source).unwrap();
        doc["grants"] = serde_json::json!(["media.microphone", "media.camera"]);
        fs::write(&manifest, doc.to_string()).unwrap();
        let contract::PortCompiled::Ordinary(plan, map) =
            contract::compile_path_ported_for_target(&entry, "ios").unwrap()
        else {
            panic!("expected a standalone recorder")
        };
        let errors = contract::check_plan_target(&plan, "windows", Some(&map), &entry).unwrap_err();
        assert_eq!(errors.len(), 1);
        for call in [START, START_VIDEO] {
            assert_eq!(
                errors[0].message.contains(call),
                calls.contains(&call),
                "{errors:?}"
            );
        }
        let pkg = ios(&plan, app.path()).unwrap();
        let provider = &pkg.providers[0];
        assert_eq!(pkg.purposes.contains_key("NSCameraUsageDescription"), video);
        assert_eq!(
            provider.sources.iter().any(|p| p.ends_with("Movie.swift")),
            video
        );
        assert_eq!(
            provider
                .sources
                .iter()
                .any(|p| p.ends_with("RecordingLevel.swift")),
            level
        );
        assert_eq!(
            provider.bindings.matches("struct RecordingOutput:").count(),
            1
        );
        assert_eq!(provider.bindings.contains(START), calls.contains(&START));
        assert_eq!(provider.bindings.contains(START_VIDEO), video);
        check(&pkg);
        if video {
            let issues = crate::admit_ios_plan(&plan, app.path(), true).unwrap_err();
            assert!(
                issues.iter().any(|issue| {
                    issue.message.contains(START_VIDEO)
                        && issue
                            .guidance
                            .as_deref()
                            .is_some_and(|hint| hint.contains("worlds"))
                }),
                "{issues:?}"
            );
            doc["grants"] = serde_json::json!(["media.microphone"]);
            fs::write(&manifest, doc.to_string()).unwrap();
            assert!(ios(&plan, app.path())
                .err()
                .unwrap()
                .contains("media.camera"));
        }
    }
}

#[test]
fn video_provider_selection() {
    recording_providers(|_| {});
}

#[test]
#[ignore = "requires the iOS Simulator SDK"]
fn compile_video_provider() {
    let sdk = std::process::Command::new("xcrun")
        .args(["--sdk", "iphonesimulator", "--show-sdk-path"])
        .output()
        .unwrap();
    let sdk = String::from_utf8(sdk.stdout).unwrap();
    let cache = tempfile::tempdir().unwrap();
    recording_providers(|pkg| {
        let out = tempfile::tempdir().unwrap();
        let ctx = Build {
            out: out.path(),
            cache: cache.path(),
            resources: out.path(),
            sdk: sdk.trim(),
            sdk_name: "iphonesimulator",
            triple: "arm64-apple-ios16.0-simulator",
            has_exact_modules: false,
        };
        pkg.attach(&ctx, &mut Vec::new()).unwrap();
        let nm = std::process::Command::new("nm")
            .arg(out.path().join("libExactMedia.a"))
            .output()
            .unwrap();
        assert!(nm.status.success());
        let symbols = String::from_utf8(nm.stdout).unwrap();
        let video = pkg.purposes.contains_key("NSCameraUsageDescription");
        for name in ["AVCaptureSession", "MovieWriter"] {
            assert_eq!(symbols.contains(name), video, "{name}");
        }
    });
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "encodes a voice note and retries it in an installed iOS simulator app"]
fn local_provider_retries_a_recording() -> crate::Result<()> {
    use crate::{
        build,
        simulator::{simctl, Simulator},
    };
    let fixture = root().join("modules/packages/media/tests/ios");
    let product = build::build_simulator_app("recording", &fixture.join("app.contract"))?;
    let mut device = Simulator::fresh_named("w-recording-ios")?;
    let result = (|| -> crate::Result<_> {
        device.install(&product)?;
        simctl(&[
            "privacy",
            &device.id,
            "grant",
            "microphone",
            &product.identifier,
        ])?;
        let pid = device.start(&product, &[])?;
        device.tree(&product, "recording.json", pid)
    })();
    device.delete()?;
    let report = result?;
    assert_eq!(report["status"], "Recognized", "{report}");
    eprintln!(
        "Both reads matched all {} bytes of the finalized recording.",
        report["bytes"]
    );
    Ok(())
}
