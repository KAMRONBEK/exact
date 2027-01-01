use super::*;

fn compile(
    app: &Path,
    entry: &contract::WatchEntry,
) -> std::result::Result<Product, Vec<contract::CompileError>> {
    super::compile(app, entry, true)
}

fn plan(app: &Path, entry: &contract::WatchEntry) -> Result<Product> {
    super::plan(app, entry, true)
}

#[test]
fn the_watch_app_names_its_iphone_app() {
    let mut phone = PlistOptions::minimal("dev.exact.workout", "Workout");
    phone.short_version = "2.1".into();
    phone.build_version = "7".into();
    phone.languages = vec!["ja".into(), "en".into()];
    for (simulator, supported) in [(true, "WatchSimulator"), (false, "WatchOS")] {
        let info = info(&phone, &platform(simulator), true, &Default::default());
        for (key, value) in [
            ("CFBundleIdentifier", "dev.exact.workout.watchkitapp"),
            ("WKCompanionAppBundleIdentifier", "dev.exact.workout"),
            ("CFBundleShortVersionString", "2.1"),
            ("CFBundleVersion", "7"),
            ("CFBundleDevelopmentRegion", "ja"),
        ] {
            assert_eq!(info[key], value, "{key}");
        }
        assert_eq!(info["CFBundleSupportedPlatforms"], json!([supported]));
        assert_eq!(info["CFBundleLocalizations"], json!(phone.languages));
    }
    let bundle = Path::new("out/Workout.app");
    assert_eq!(path(bundle), Path::new("Watch/Workout.app"));
}

#[test]
fn watch_app_propagates_code_swift_watchos_info_plist_and_entitlements() {
    let manifest = contract::Manifest {
        json: serde_json::json!({
            "app": { "id": "dev.exact.watchswift", "name": "WatchSwift" },
            "code": {
                "swift": {
                    "infoPlist": { "SharedKey": "from-common" },
                    "watchos": {
                        "infoPlist": {
                            "NSHealthShareUsageDescription": "Read heart rate",
                            "WKBackgroundModes": ["workout-processing"]
                        },
                        "entitlements": {
                            "com.apple.developer.healthkit": true
                        }
                    }
                }
            }
        }),
        ..contract::Manifest::default()
    };
    let phone = PlistOptions::minimal("dev.exact.watchswift", "WatchSwift");
    let watch_info = info(&phone, &platform(true), true, &manifest);
    assert_eq!(
        watch_info["SharedKey"],
        json!("from-common"),
        "{watch_info}"
    );
    assert_eq!(
        watch_info["NSHealthShareUsageDescription"],
        json!("Read heart rate"),
        "{watch_info}"
    );
    assert_eq!(
        watch_info["WKBackgroundModes"],
        json!(["workout-processing"]),
        "{watch_info}"
    );
    let missing = json!({
        "app": { "id": "dev.exact.watchswift", "name": "WatchSwift" },
        "code": {
            "swift": {
                "watchos": {
                    "infoPlist": { "ApiKey": { "env": "EXACT_TEST_UNSET_WATCH_ENV_999" } }
                }
            }
        }
    });
    let err = exact_apple_stamp::plist::swift_code_dict(&missing, "watchos", "infoPlist")
        .expect_err("unset watchos env var must fail");
    assert!(
        err.contains("EXACT_TEST_UNSET_WATCH_ENV_999"),
        "expected env var name in error: {err}"
    );
}

#[test]
#[ignore = "links the watch simulator product with Xcode"]
fn caltrain_watch_product() {
    let app = root().join("apps/caltrain");
    let manifest = contract::Manifest::read(&app).unwrap();
    let entry = manifest.watch().unwrap().unwrap();
    let phone = PlistOptions::minimal("com.exact.caltrain", "Caltrain");
    let product = plan(&app, &entry).unwrap();
    let plain = tempfile::tempdir().unwrap();
    fs::copy(app.join("app.json"), plain.path().join("app.json")).unwrap();
    fs::write(plain.path().join(&entry.source), STATIONS_TITLE).unwrap();
    let control = plan(plain.path(), &entry).unwrap();
    for (dir, app_dir, selected, linked) in [
        ("target/caltrain-watch", Some(plain.path()), control, false),
        (
            "target/caltrain-query-watch",
            Some(app.as_path()),
            product,
            true,
        ),
    ] {
        let out = &Path::new("../..").join(dir);
        let bundle = for_host(app_dir, &manifest, &entry, &selected, &phone, out).unwrap();
        let bytes = fs::read(bundle.join(&phone.executable_name)).unwrap();
        let stop = b"Mountain View";
        assert_eq!(bytes.windows(stop.len()).any(|s| s == stop), linked);
    }
}

const STATIONS_TITLE: &str =
    "component CaltrainWatch:\n  view:\n    column gap=8:\n      text \"Stations\"\n";

#[test]
fn only_an_app_query_selects_compiled_app_code() {
    let app = root().join("apps/caltrain");
    let entry = contract::Manifest::read(&app)
        .unwrap()
        .watch()
        .unwrap()
        .unwrap();
    let product = plan(&app, &entry).unwrap();
    let mut args = Vec::new();
    product.features(&mut args);
    assert!(args.iter().any(|arg| arg.contains("exact_app_library")));
    assert!(product.app_code);

    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path();
    fs::copy(app.join("app.json"), dir.join("app.json")).unwrap();
    let source = dir.join(&entry.source);
    fs::copy(app.join(&entry.source), &source).unwrap();
    let errors = compile(dir, &entry).err().unwrap();
    assert!(errors.iter().any(|e| e.id == "watch-unanswered"
        && e.message.contains("`station`")
        && e.message.contains("watch.sync")));

    fs::write(source, STATIONS_TITLE).unwrap();
    let plain = plan(dir, &entry).unwrap();
    assert!(!plain.app_code);
}

#[test]
fn watch_refuses_legacy_rust_data_crate_without_app_code() {
    let scratch = tempfile::tempdir().unwrap();
    let app = scratch.path().join("app");
    let write = |path: &str, text: &str| {
        let path = app.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(
        "app.json",
        r#"{"app":{"id":"org.example.pulse","name":"Pulse"},"watch":{"component":"Pulse","source":"watch.contract"},"rust":{"module":{"package":"pulse-logic"}}}"#,
    );
    write(
        "watch.contract",
        "component Pulse:\n  resource rate = rate() as shape string\n  view:\n    text rate\n",
    );
    let entry = contract::Manifest::read(&app)
        .unwrap()
        .watch()
        .unwrap()
        .unwrap();
    let errors = compile(&app, &entry).err().unwrap();
    assert!(
        errors
            .iter()
            .any(|e| e.message.contains("compiled app code")),
        "{errors:?}"
    );
}

#[test]
fn a_companion_can_require_the_iphone_app() {
    let scratch = tempfile::tempdir().unwrap();
    let app = scratch.path();
    let phone = PlistOptions::minimal("org.example.pulse", "Pulse");
    let mut manifest: Value =
        serde_json::from_str(include_str!("../../tests/fixtures/watch-pulse/app.json")).unwrap();
    fs::write(
        app.join(manifest["watch"]["source"].as_str().unwrap()),
        "component Workout:\n  view:\n    text \"Connect on iPhone\"\n",
    )
    .unwrap();
    let watch = |manifest: &Value| {
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        let source = contract::Manifest::read(app).unwrap();
        let entry = source.watch().unwrap().unwrap();
        let product = plan(app, &entry).unwrap();
        let simulator = product.simulator_info(&phone, &source);
        let device = product.properties(&phone, &platform(false), &source, Some(&entry));
        assert_eq!(
            simulator["CFBundleIdentifier"],
            device["CFBundleIdentifier"]
        );
        let key = "WKRunsIndependentlyOfCompanionApp";
        assert_eq!(simulator[key], device[key]);
        simulator
    };
    let key = "WKRunsIndependentlyOfCompanionApp";
    assert_eq!(watch(&manifest)[key], true);
    manifest["watch"]["bundleIdSuffix"] = json!("watch");
    for independent in [false, true] {
        manifest["watch"]["independent"] = json!(independent);
        let info = watch(&manifest);
        assert_eq!(info[key], independent);
        assert_eq!(info["CFBundleIdentifier"], "org.example.pulse.watch");
        assert_eq!(info["WKCompanionAppBundleIdentifier"], phone.bundle_id);
    }
}

#[test]
fn watch_provider_is_opt_in() {
    let scratch = tempfile::tempdir().unwrap();
    let app = scratch.path();
    let module = app.join("modules/pulse");
    fs::create_dir_all(module.join("ios")).unwrap();
    fs::write(module.join("ios/Pulse.swift"), "").unwrap();
    fs::write(
        module.join("module.contract"),
        "module:\n  requires device.health-read\n  read sampleBpm() -> number\n",
    )
    .unwrap();
    let mut manifest: Value =
        serde_json::from_str(include_str!("../../tests/fixtures/watch-pulse/app.json")).unwrap();
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    let source = contract::Manifest::read(app).unwrap();
    let entry = source.watch().unwrap().unwrap();
    let file = app.join(&entry.source);
    fs::write(&file, "component Workout:\n  view:\n    text \"Ready\"\n").unwrap();
    let phone = PlistOptions::minimal("org.example.pulse", "Pulse");
    let plain = plan(app, &entry).unwrap().simulator_info(&phone, &source);
    assert!(plain.get("WKBackgroundModes").is_none());
    assert!(plain.get("NSHealthShareUsageDescription").is_none());
    fs::write(
        &file,
        r#"use sampleBpm from "local/pulse"
component Workout:
  resource bpm = sampleBpm() as shape number
  view:
    text(`${bpm}`)
"#,
    )
    .unwrap();
    let errors = compile(app, &entry).err().unwrap();
    assert!(
        errors
            .iter()
            .any(|e| e.id == "watch-unanswered" && e.message.contains("modules/pulse/watchos")),
        "{errors:?}"
    );
    fs::create_dir(module.join("watchos")).unwrap();
    fs::write(
        module.join("watchos/Pulse.swift"),
        "final class PulseModule: ExactModule {}",
    )
    .unwrap();
    let linked = plan(app, &entry).unwrap().simulator_info(&phone, &source);
    assert!(linked.get("WKBackgroundModes").is_none(), "{linked}");
    assert_eq!(
        linked["NSHealthShareUsageDescription"],
        "Show your heart rate."
    );
    let set = |requirements: &str, settings: &Value| {
        fs::write(
            module.join("module.contract"),
            format!("module:\n{requirements}  read sampleBpm() -> number\n"),
        )
        .unwrap();
        fs::write(app.join("app.json"), settings.to_string()).unwrap();
        compile(app, &entry)
            .map(|product| product.simulator_info(&phone, &source))
            .map_err(|errors| errors[0].message.clone())
    };
    let mut write = manifest.clone();
    write["grants"] = json!(["device.health-write"]);
    write["apple"]["permissions"] = json!({"NSHealthUpdateUsageDescription":"Save workouts."});
    let info = set("  requires device.health-write\n", &write).unwrap();
    assert_eq!(info["NSHealthUpdateUsageDescription"], "Save workouts.");
    assert!(info.get("NSHealthShareUsageDescription").is_none());
    assert!(info.get("WKBackgroundModes").is_none());

    let workout = "  requires device.workout-processing\n";
    assert!(set(workout, &manifest)
        .unwrap_err()
        .contains("device.workout-processing"));
    manifest["grants"] = json!(["device.health-read", "device.workout-processing"]);
    assert!(set(workout, &manifest)
        .unwrap_err()
        .contains("device.health-read"));
    let read = "  requires device.health-read\n";
    let info = set(&format!("{read}{workout}"), &manifest).unwrap();
    assert_eq!(info["WKBackgroundModes"], json!(["workout-processing"]));

    manifest["grants"] = json!([]);
    assert!(set(read, &manifest)
        .unwrap_err()
        .contains("device.health-read"));
    manifest["grants"] = json!(["device.health-read"]);
    manifest["apple"]["permissions"] = json!({});
    assert!(set(read, &manifest)
        .unwrap_err()
        .contains("NSHealthShareUsageDescription"));
}

#[test]
#[ignore = "links and signs the watch simulator product with Xcode"]
fn watch_swift_product() {
    let app = root().join("apple/tool/tests/fixtures/watch-pulse");
    let manifest = contract::Manifest::read(&app).unwrap();
    let entry = manifest.watch().unwrap().unwrap();
    let product = plan(&app, &entry).unwrap();
    let phone = PlistOptions::minimal("org.example.pulse", "Pulse");
    let out = root().join("target/watch-pulse");
    let bundle = for_host(None, &manifest, &entry, &product, &phone, &out).unwrap();
    for file in ["Keychain.entitlements", "Keychain.entitlements.der"] {
        assert!(!out.join("work").join(file).exists(), "{file}");
    }
    let props = bundle_info(&bundle).unwrap();
    assert_eq!(
        props["NSHealthShareUsageDescription"],
        "Show your heart rate."
    );
    assert_eq!(props["WKBackgroundModes"], json!(["workout-processing"]));
    let health = "com.apple.developer.healthkit";
    let binary = fs::read(bundle.join(&phone.executable_name)).unwrap();
    assert!(binary.windows(health.len()).any(|s| s == health.as_bytes()));
    let mut device = exact_apple_stamp::plist::Entitlements::new(
        &manifest,
        &phone.bundle_id,
        exact_apple_stamp::SdkTarget::Device,
        false,
        false,
        false,
    )
    .watch_app(&manifest);
    assert!(!device.devices.contains_key(health));
    sign_modules(&bundle, &mut device).unwrap();
    assert_eq!(device.devices[health], json!(true));
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "executes generated watch providers on the Mac"]
fn watch_replies_and_retirement() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    fs::write(app.join("app.json"), r#"{"packages":["local/probe"]}"#).unwrap();
    probe_module(app);
    let mut modules = modules::Modules::default();
    let plan = contract::compile("component Test:\n  view:\n    text \"Test\"\n").unwrap();
    modules.select(app, &plan, "local/probe").unwrap();
    let sdk = sdk_tool("xcrun", &strings(&["--sdk", "macosx", "--show-sdk-path"])).unwrap();
    let triple = "arm64-apple-macos26";
    let mut args = swift_link::optimized_module("Replies", "5", &sdk, triple);
    modules.link(app, app, &sdk, triple, &mut args).unwrap();
    args.extend(strings(&[
        "-I",
        app.to_str().unwrap(),
        "-o",
        app.join("exercise").to_str().unwrap(),
    ]));
    let tests = root().join("apple/tool/tests/watch");
    args.push(tests.join("Replies.swift").display().to_string());
    run_swift(&args, app).unwrap();
    assert_eq!(
        crate::run_in(app, "./exercise", &[]).unwrap(),
        "destroy\nclosed"
    );
}

/// A native watch package beside `watchos.ts`.
fn probe_module(app: &Path) {
    let dir = app.join("modules/probe");
    fs::create_dir_all(dir.join("watchos")).unwrap();
    fs::write(
        dir.join("module.contract"),
        "type Reading = { id: int }
module:
  read readID() -> int
  async save() -> Reading
  stream readings: Reading latest-value
  stream numbers: int lossless(2)
  stream silent: int lossless(2)
",
    )
    .unwrap();
    let source = root().join("apple/tool/tests/watch/Probe.swift");
    fs::copy(source, dir.join("watchos/Probe.swift")).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "links the watch driver, a native package and watchos.ts for the Mac"]
fn a_call_that_follows_a_typescript_reply_runs_beside_a_native_package() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    probe_module(app);
    fs::write(
        app.join("watch.contract"),
        r#"use readID from "local/probe"
component Wrist:
  resource first = next(0) as shape number
  resource second = next(first) as shape number
  resource third = next(second) as shape number
  resource id = readID() as shape number
  view:
    text `last ${third}`
"#,
    )
    .unwrap();
    fs::write(
        app.join("watchos.ts"),
        "export function next(n: number): number { return n + 1; }",
    )
    .unwrap();
    let sdk = sdk_tool("xcrun", &strings(&["--sdk", "macosx", "--show-sdk-path"])).unwrap();
    let triple = "arm64-apple-macos26";
    let mac = Platform {
        target: "aarch64-apple-darwin",
        ..platform(true)
    };
    let (header, scene) = scene_headers(false, false, false, false, false, false);
    fs::write(app.join("Scene.h"), header).unwrap();
    fs::write(app.join("Scene.swift"), scene).unwrap();
    for placement in ["main", "worker"] {
        let manifest = json!({
            "app": {"id": "org.example.follow", "name": "Follow"},
            "packages": ["local/probe"],
            "typescript": {"platforms": {"watchos": {"placement": placement}}},
            "watch": {"source": "watch.contract", "component": "Wrist"},
        });
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        let entry = contract::Manifest::read(app).unwrap().watch().unwrap();
        let product = plan(app, &entry.unwrap()).unwrap();
        fs::write(app.join("watch.plan"), product.plan.encode()).unwrap();
        fs::write(
            app.join("watch.ibc"),
            &product.script.as_ref().unwrap().bytes,
        )
        .unwrap();
        let mut args = swift_link::optimized_module("FollowUps", "5", &sdk, triple);
        product
            .modules
            .link(app, app, &sdk, triple, &mut args)
            .unwrap();
        fs::write(
            app.join("Watch.h"),
            product.declarations(&mut args).unwrap(),
        )
        .unwrap();
        for path in [
            app.join("Scene.swift"),
            root().join("apple/watch/WatchDriver.swift"),
            root().join("apple/tool/tests/watch/FollowUps.swift"),
            std::path::absolute(session(&mac, &product).unwrap()).unwrap(),
        ] {
            args.push(path.display().to_string());
        }
        let program = app.join("follow");
        args.extend(strings(&[
            "-I",
            app.to_str().unwrap(),
            "-import-objc-header",
            app.join("Watch.h").to_str().unwrap(),
            "-o",
            program.to_str().unwrap(),
        ]));
        run_swift(&args, app).unwrap();
        let shown = crate::run_in(app, "./follow", &[]).unwrap();
        assert_eq!(shown, "last 3", "{placement}");
        fs::write(app.join("watch.ibc"), b"invalid bytecode").unwrap();
        let shown = crate::run_in(app, "./follow", &[]).unwrap();
        assert!(shown.starts_with("refused: "), "{placement}: {shown}");
    }
}

#[test]
#[cfg(target_os = "macos")]
fn the_watch_catalog_and_bundle_name_the_same_primary_icon() {
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("Watch/Workout.app");
    let mut properties = info(
        &PlistOptions::minimal("dev.exact.workout", "Workout"),
        &platform(true),
        true,
        &Default::default(),
    );
    let app = root().join("modules/packages/app-icon/tests/settings");
    let mut manifest = contract::Manifest::default();
    compile_icon(&app, &manifest, &platform(true), &bundle, &mut properties).unwrap();
    let car = bundle.join("Assets.car");
    assert!(!car.exists() && properties.get("CFBundleIcons").is_none());
    manifest.json = json!({"icons":[{"src":"assets/icon.png","sizes":"1024x1024"}]});
    compile_icon(&app, &manifest, &platform(true), &bundle, &mut properties).unwrap();
    publication::prepare_extension(&bundle, &properties).unwrap();
    let plist = bundle_info(&bundle).unwrap();
    let name = &plist["CFBundleIcons"]["CFBundlePrimaryIcon"]["CFBundleIconName"];
    assert_eq!(name, "AppIcon");
    let output = run(
        "xcrun",
        &strings(&["assetutil", "--info", &car.display().to_string()]),
    )
    .unwrap();
    let renditions: Vec<Value> = serde_json::from_str(&output).unwrap();
    assert!(renditions.iter().any(|r| r["Idiom"] == "watch"
        && r["AssetType"] == "Icon Image"
        && r["Name"] == *name
        && r["PixelWidth"] == 1024));
}

#[test]
fn watch_features_follow_the_plan() {
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path();
    fs::write(
        dir.join("app.json"),
        include_str!("../../tests/fixtures/watch-pulse/app.json"),
    )
    .unwrap();
    let entry = contract::Manifest::read(dir)
        .unwrap()
        .watch()
        .unwrap()
        .unwrap();
    for image in [false, true] {
        let symbol = if image {
            "      image \"symbol:heart.fill\" alt=\"Heart\" width=20 height=20\n"
        } else {
            ""
        };
        let source = format!(
            "component Workout:
  state done = 1 persist
  view:
    column:
      progress value=done max=4
{symbol}"
        );
        fs::write(dir.join(&entry.source), source).unwrap();
        let product = plan(dir, &entry).unwrap();
        let mut args = Vec::new();
        product.features(&mut args);
        let flags: Vec<_> = args
            .iter()
            .filter(|arg| arg.starts_with("build.rustflags="))
            .collect();
        assert_eq!(flags.len(), 1, "{args:?}");
        assert!(flags[0].contains("exact_root_settings"));
        assert_eq!(flags[0].contains("exact_canvas_images"), image);
        assert_eq!(flags[0].contains("exact_typography"), image);
    }
}

#[test]
fn watch_accepts_compiled_app_code_with_http_grants_and_refuses_conflicts() {
    let scratch = tempfile::tempdir().unwrap();
    let app = scratch.path();
    fs::write(
        app.join("app.json"),
        json!({
            "app": {"id": "org.example.watchcode", "name": "WatchCode"},
            "grants": ["net.fetch http://127.0.0.1:4801"],
            "watch": {"component": "WatchApp", "source": "watch.contract"}
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        app.join("watch.contract"),
        "component WatchApp:\n  resource greeting = greeting() as shape string\n  view:\n    text greeting\n",
    )
    .unwrap();
    fs::write(
        app.join("app.rs"),
        "exact_app::export!(App: greeting);\n#[derive(Default)]\nstruct App;\n",
    )
    .unwrap();

    let entry = contract::Manifest::read(app)
        .unwrap()
        .watch()
        .unwrap()
        .unwrap();
    let product = plan(app, &entry).unwrap();
    assert!(product.app_code);
    assert!(product.app_http);
    let mut args = Vec::new();
    product.features(&mut args);
    assert!(args.iter().any(|a| a.contains("exact_app_library")));
    assert!(args.iter().any(|a| a.contains("exact_app_http")));

    // A watch entry with no app sources keeps app_code off (+0 B, P9).
    fs::write(
        app.join("watch.contract"),
        "component WatchApp:\n  view:\n    text \"Plain\"\n",
    )
    .unwrap();
    let plain = plan(app, &entry).unwrap();
    assert!(!plain.app_code && !plain.app_http);

    // A phone app with rust.module.package or dataActor can still run app.rs on Apple Watch.
    fs::write(
        app.join("watch.contract"),
        "component WatchApp:\n  resource greeting = greeting() as shape string\n  view:\n    text greeting\n",
    )
    .unwrap();
    fs::write(
        app.join("app.json"),
        json!({
            "app": {"id": "org.example.watchcode", "name": "WatchCode"},
            "watch": {"component": "WatchApp", "source": "watch.contract"},
            "rust": {"module": {"package": "legacy"}}
        })
        .to_string(),
    )
    .unwrap();
    let with_pkg = plan(app, &entry).unwrap();
    assert!(with_pkg.app_code);

    // app.kt is refused on watchOS.
    fs::remove_file(app.join("app.rs")).unwrap();
    fs::write(
        app.join("app.kt"),
        "val exactApp = exactExport(::App, \"greeting\")\n",
    )
    .unwrap();
    fs::write(
        app.join("app.json"),
        json!({
            "app": {"id": "org.example.watchcode", "name": "WatchCode"},
            "watch": {"component": "WatchApp", "source": "watch.contract"}
        })
        .to_string(),
    )
    .unwrap();
    let errors = compile(app, &entry).err().unwrap();
    assert!(
        errors
            .iter()
            .any(|e| e.message.contains("watchOS cannot build app.kt")),
        "{errors:?}"
    );
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds and runs watch app and watch widget probes with compiled app.rs and HTTP on a watchOS simulator"]
fn watch_app_and_watch_widget_run_compiled_app_code_with_http() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        for _ in 0..2 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut req = Vec::new();
            let mut buf = [0u8; 512];
            while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                req.extend_from_slice(&buf[..n]);
            }
            let req = String::from_utf8_lossy(&req);
            let body = if req.starts_with("GET /watch ") {
                "WatchLiveOK"
            } else {
                "WidgetLiveOK"
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let scratch = tempfile::tempdir().unwrap();
    let app = scratch.path();
    fs::write(
        app.join("app.json"),
        json!({
            "app": {"id": "org.example.watchtrains", "name": "WatchTrains"},
            "grants": [format!("net.fetch http://127.0.0.1:{port}")],
            "watch": {"component": "WatchTrains", "source": "watch.contract"},
            "widgets": [{
                "kind": "next-trains",
                "title": "Next Trains",
                "families": ["systemSmall"],
                "watchFamilies": ["accessoryRectangular", "accessoryCircular", "accessoryInline", "accessoryCorner"],
                "configuration": {
                    "title": "Departures",
                    "parameters": [{
                        "name": "rows", "type": "enum", "title": "Departures", "default": "two",
                        "values": [{"value": "one", "title": "1"}, {"value": "two", "title": "2"}]
                    }]
                },
                "component": "NextTrains",
                "props": "NextTrainsProps",
                "refresh": "nextTrains",
                "preview": {"station": "Preview", "departures": []}
            }]
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r#"type Location = { lat: number, lon: number }
type Station = { id: string, name: string }
type WidgetDeparture = { id: string, headsign: string, at: number }
type NextTrainsProps = { station: string, departures: WidgetDeparture[] }
type NextTrainsEntry = { date: number, props: NextTrainsProps }
type WidgetConfiguration = { rows: enum<"one", "two"> }

component App:
  resource loc = defaultLocation() as shape Location
  resource st = station("mv", loc) as shape Station
  resource note = liveNote() as shape string
  resource nextTrains = nextTrains(1000) as shape NextTrainsEntry[]
  view:
    column:
      text st.name
      text note

component NextTrains:
  inject:
    snapshot_configuration: WidgetConfiguration
  props:
    station: string
    departures: WidgetDeparture[]
  view:
    column:
      text station
      for d in departures.slice(0, snapshot_configuration.rows == "one" ? 1 : 2) key=d.id:
        text d.headsign
"#,
    )
    .unwrap();
    fs::write(
        app.join("watch.contract"),
        r#"type Location = { lat: number, lon: number }
type Station = { id: string, name: string }

component WatchTrains:
  resource loc = defaultLocation() as shape Location
  resource st = station("mv", loc) as shape Station
  resource note = liveNote() as shape string
  mutation saved as shape string
  action keep:
    send saved = keepTrain("t1")
  view:
    column gap=4:
      text st.name
      text note
      button "Keep" press=keep
      text saved ?? "Not kept"
"#,
    )
    .unwrap();
    fs::write(
        app.join("app.rs"),
        format!(
            r#"use exact_app::{{http, Error}};
use exact_types::{{Location, NextTrainsEntry, NextTrainsProps, Station, WidgetDeparture}};

exact_app::export!(App: defaultLocation, station, liveNote, keepTrain, nextTrains);

#[derive(Default)]
struct App;

impl App {{
    async fn default_location(&self) -> Result<Location, Error> {{
        Ok(Location {{ lat: 37.3947, lon: -122.0763 }})
    }}

    async fn station(&self, id: String, loc: Location) -> Result<Station, Error> {{
        let name = if id == "mv" && loc.lat > 37.0 {{
            "Mountain View"
        }} else {{
            "Other"
        }};
        Ok(Station {{ id, name: name.into() }})
    }}

    async fn live_note(&self) -> Result<String, Error> {{
        let reply = http::get("http://127.0.0.1:{port}/watch").send().await?;
        Ok(String::from_utf8_lossy(&reply.body).into_owned())
    }}

    async fn keep_train(&self, id: String) -> Result<String, Error> {{
        Ok(format!("Kept {{id}}"))
    }}

    async fn next_trains(&self, now: f64) -> Result<Vec<NextTrainsEntry>, Error> {{
        let reply = http::get("http://127.0.0.1:{port}/widget").send().await?;
        let note = String::from_utf8_lossy(&reply.body).into_owned();
        Ok(vec![NextTrainsEntry {{
            date: now,
            props: NextTrainsProps {{
                station: format!("Mountain View ({{note}})"),
                departures: vec![WidgetDeparture {{
                    id: "t1".into(),
                    headsign: "San Francisco".into(),
                    at: now + 300_000.0,
                }}],
            }},
        }}])
    }}
}}
"#
        ),
    )
    .unwrap();

    let manifest = contract::Manifest::read(app).unwrap();
    let entry = manifest.watch().unwrap().unwrap();
    let product = plan(app, &entry).unwrap();
    assert!(product.app_code && product.app_http);
    let phone = PlistOptions::minimal("org.example.watchtrains", "WatchTrains");
    let out = scratch.path().join("out");
    let bundle = for_host(Some(app), &manifest, &entry, &product, &phone, &out).unwrap();

    // 1. Verify Watch.app and embedded Watch.app/PlugIns/ExactWidgets.appex structure and symbols.
    let watch_exe = bundle.join(&phone.executable_name);
    let widget_bundle = bundle.join(widgets::EXTENSION);
    let widget_exe = widget_bundle.join("ExactWidgets");
    assert!(watch_exe.is_file());
    assert!(widget_exe.is_file());
    assert!(widget_bundle.join("next-trains.plan").is_file());
    assert!(widget_bundle.join("next-trains.refresh").is_file());
    assert!(widget_bundle
        .join("Metadata.appintents/extract.actionsdata")
        .is_file());
    let widget_plist = bundle_info(&widget_bundle).unwrap();
    assert_eq!(
        widget_plist["CFBundleIdentifier"],
        "org.example.watchtrains.watchkitapp.widgets"
    );
    assert_eq!(
        widget_plist["CFBundleSupportedPlatforms"],
        json!(["WatchSimulator"])
    );
    run(
        "/usr/bin/codesign",
        &strings(&["--verify", "--deep", "--strict", bundle.to_str().unwrap()]),
    )
    .unwrap();

    let sim = boot_watch("f3-watch-typescript-app-code");
    let udid = sim.0.clone();

    // 2a. WatchDriver probe on watchOS Simulator (dependent sources + HTTP).
    let plat = platform(true);
    let sdk = sdk_tool("xcrun", &strings(&["--sdk", plat.sdk, "--show-sdk-path"])).unwrap();
    let triple = format!("arm64-apple-watchos{MINIMUM_OS}{}", plat.suffix);
    let watch_work = out.join("work");
    let app_code_objects = [
        watch_work.join("app-code/entry.o"),
        watch_work.join("app-code/AppCode.o"),
    ];
    let watch_archive = session(&plat, &product).unwrap();
    let watch_probe_src = watch_work.join("WatchProbe.swift");
    fs::write(
        &watch_probe_src,
        format!(
            r#"import Foundation
@main struct WatchProbe {{
  static func main() async throws {{
    let driver = WatchDriver(
      plan: URL(fileURLWithPath: {:?}), measure: measureText,
      size: WatchSize(width: 198, height: 242, font: 17))
    var frame = driver.initial!
    let stream = AsyncStream<Void> {{ cont in
      driver.onWake {{ cont.yield(()) }}
    }}
    if let next = try await driver.send(.shown(frame.ack)) {{ frame = next }}
    var iter = stream.makeAsyncIterator()
    var pressed = false
    for _ in 0..<20 {{
      let texts = frame.items.map(\.title)
      if texts.contains("Mountain View") && texts.contains("WatchLiveOK") {{
        if texts.contains("Kept t1") {{
          print("WATCH_OK:" + texts.joined(separator: "|"))
          return
        }}
        if !pressed, let target = frame.items.first(where: {{ $0.title == "Keep" }})?.target {{
          pressed = true
          if let next = try await driver.send(.press(target)) {{ frame = next }}
          if let next = try await driver.send(.shown(frame.ack)) {{ frame = next }}
          continue
        }}
      }}
      _ = await iter.next()
      if let next = try await driver.send(.library) {{
        frame = next
        if let acked = try await driver.send(.shown(frame.ack)) {{ frame = acked }}
      }}
    }}
    fputs("WATCH_TIMEOUT:\(frame.items.map(\.title))\n", stderr)
    exit(1)
  }}
}}
"#,
            bundle.join("watch.plan").display().to_string()
        ),
    )
    .unwrap();
    let watch_probe = watch_work.join("WatchProbe");
    let mut probe_args = strings(&["--sdk", plat.sdk]);
    probe_args.extend(swift_link::optimized_module(
        "WatchProbe",
        "5",
        &sdk,
        &triple,
    ));
    probe_args.extend(strings(&[
        "-D",
        "WATCH_APP_CODE",
        "-D",
        "WATCH_APP_HTTP",
        "-I",
        watch_work.to_str().unwrap(),
        "-import-objc-header",
        watch_work.join("Watch.h").to_str().unwrap(),
        watch_work.join("Scene.swift").to_str().unwrap(),
        root()
            .join("apple/watch/WatchDriver.swift")
            .to_str()
            .unwrap(),
        root()
            .join("apple/native-views/LibraryHttp.swift")
            .to_str()
            .unwrap(),
        root()
            .join("apple/transport/RequestProof.swift")
            .to_str()
            .unwrap(),
        root()
            .join("apple/native-views/LibraryHttpTransfers.swift")
            .to_str()
            .unwrap(),
        watch_probe_src.to_str().unwrap(),
        watch_archive.to_str().unwrap(),
        app_code_objects[0].to_str().unwrap(),
        app_code_objects[1].to_str().unwrap(),
        "-Xlinker",
        "-dead_strip",
        "-o",
        watch_probe.to_str().unwrap(),
    ]));
    run_swift(&probe_args, &out).unwrap();
    let watch_syms = run("xcrun", &["nm".into(), watch_probe.display().to_string()]).unwrap();
    assert!(watch_syms.contains("exact_app_libraries_install"));
    assert!(watch_syms.contains("exact_library_http_install"));
    assert!(!watch_syms.contains("exact_ibex_carrier"));
    let watch_out = run(
        "xcrun",
        &strings(&["simctl", "spawn", &udid, watch_probe.to_str().unwrap()]),
    )
    .unwrap();
    assert!(
        watch_out.contains("WATCH_OK:Mountain View|WatchLiveOK|Keep|Kept t1"),
        "{watch_out}"
    );

    // 2b. Watch widget extension probe on watchOS Simulator (refreshWidget + widgetFrame).
    let widget_work = watch_work.join("watch-widgets");
    let widget_probe_src = widget_work.join("WidgetProbe.swift");
    let declared_swift = widget_work.join("Declared.swift");
    let declared_probe = widget_work.join("DeclaredProbe.swift");
    fs::write(
        &declared_probe,
        fs::read_to_string(&declared_swift)
            .unwrap()
            .replace("@main ", ""),
    )
    .unwrap();
    fs::write(
        &widget_probe_src,
        format!(
            r#"import Foundation
@main struct WidgetProbe {{
  static func main() throws {{
    let refresh = try Data(contentsOf: URL(fileURLWithPath: {:?}))
    let plan = try Data(contentsOf: URL(fileURLWithPath: {:?}))
    var output: String?
    let ok = refresh.withUnsafeBytes {{ buf in
      let base = buf.bindMemory(to: UInt8.self).baseAddress
      let write: @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, Int) -> Void = {{
        ctx, ptr, len in
        guard let ctx else {{ return }}
        let text = if let ptr, len > 0 {{
          String(decoding: UnsafeBufferPointer(start: ptr, count: len), as: UTF8.self)
        }} else {{ "" }}
        ctx.assumingMemoryBound(to: String?.self).pointee = text
      }}
      return withUnsafeMutablePointer(to: &output) {{ out in
        exact_widget_library_refresh_http(
          base, buf.count, exact_app_libraries(), 1_787_915_400_000,
          openLibraryHTTP, startLibraryHTTP, readNextLibraryHTTP, pushBodyLibraryHTTP,
          cancelLibraryHTTP, closeLibraryHTTP, out, write)
      }}
    }}
    precondition(ok)
    let line = output!.split(separator: "\n").first!
    let props = String(line.split(separator: " ", maxSplits: 1)[1])
    let items = try widgetFrame(
      plan: plan, props: props, size: CGSize(width: 170, height: 72), body: 16, date: Date())
    let texts = items.compactMap {{ $0.paragraph?.text }}
    print("WATCH_WIDGET_OK:" + texts.joined(separator: "|"))
  }}
}}
"#,
            widget_bundle
                .join("next-trains.refresh")
                .display()
                .to_string(),
            widget_bundle.join("next-trains.plan").display().to_string()
        ),
    )
    .unwrap();
    let widget_probe = widget_work.join("WidgetProbe");
    let widget_archive = super::widgets::declared::watch_session(true, true, true).unwrap();
    let mut wp_args = strings(&["--sdk", plat.sdk]);
    wp_args.extend(swift_link::optimized_module(
        "WatchWidgetProbe",
        "6",
        &sdk,
        &triple,
    ));
    wp_args.extend(strings(&[
        "-D",
        "EXACT_WIDGET_LIBRARY_HTTP",
        "-I",
        widget_work.to_str().unwrap(),
        "-import-objc-header",
        widget_work.join("Widget.h").to_str().unwrap(),
        root()
            .join("apple/widget/WidgetDriver.swift")
            .to_str()
            .unwrap(),
        root()
            .join("apple/widget/WidgetProvider.swift")
            .to_str()
            .unwrap(),
        root()
            .join("apple/widget/WidgetText.swift")
            .to_str()
            .unwrap(),
        root()
            .join("apple/widget/WidgetView.swift")
            .to_str()
            .unwrap(),
        root()
            .join("apple/widget/WidgetChoices.swift")
            .to_str()
            .unwrap(),
        root()
            .join("apple/widget/WidgetLibraryRefresh.swift")
            .to_str()
            .unwrap(),
        root()
            .join("apple/native-views/LibraryHttp.swift")
            .to_str()
            .unwrap(),
        root()
            .join("apple/transport/RequestProof.swift")
            .to_str()
            .unwrap(),
        widget_work.join("Scene.swift").to_str().unwrap(),
        declared_probe.to_str().unwrap(),
        widget_probe_src.to_str().unwrap(),
        widget_archive.to_str().unwrap(),
        app_code_objects[0].to_str().unwrap(),
        app_code_objects[1].to_str().unwrap(),
        "-emit-executable",
        "-Xlinker",
        "-dead_strip",
        "-o",
        widget_probe.to_str().unwrap(),
    ]));
    run_swift(&wp_args, &out).unwrap();
    let widget_syms = run("xcrun", &["nm".into(), widget_probe.display().to_string()]).unwrap();
    assert!(widget_syms.contains("exact_widget_library_refresh_http"));
    assert!(!widget_syms.contains("exact_ibex_carrier"));
    let widget_out = run(
        "xcrun",
        &strings(&["simctl", "spawn", &udid, widget_probe.to_str().unwrap()]),
    )
    .unwrap();
    assert!(
        widget_out.contains("WATCH_WIDGET_OK:Mountain View (WidgetLiveOK)|San Francisco"),
        "{widget_out}"
    );
    server.join().unwrap();
}

pub(super) struct WatchSim(pub(super) String);
impl Drop for WatchSim {
    fn drop(&mut self) {
        let _ = run("xcrun", &strings(&["simctl", "shutdown", &self.0]));
        let _ = run("xcrun", &strings(&["simctl", "delete", &self.0]));
    }
}
pub(super) fn boot_watch(name: &str) -> WatchSim {
    let runtimes: Value = serde_json::from_str(
        &run("xcrun", &strings(&["simctl", "list", "runtimes", "-j"])).unwrap(),
    )
    .unwrap();
    let runtime = runtimes["runtimes"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|r| {
            r["isAvailable"] == true
                && r["identifier"]
                    .as_str()
                    .is_some_and(|id| id.contains("watchOS"))
        })
        .expect("installed watchOS simulator runtime")["identifier"]
        .as_str()
        .unwrap()
        .to_owned();
    let devices: Value = serde_json::from_str(
        &run("xcrun", &strings(&["simctl", "list", "devicetypes", "-j"])).unwrap(),
    )
    .unwrap();
    let devicetype = devices["devicetypes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| {
            d["identifier"].as_str().is_some_and(|id| {
                id.contains("Apple-Watch-Series-10")
                    || id.contains("Apple-Watch-Ultra-2")
                    || id.contains("Apple-Watch-Series-9")
                    || id.contains("Apple-Watch-Series-7")
            })
        })
        .expect("Apple Watch simulator device type")["identifier"]
        .as_str()
        .unwrap()
        .to_owned();
    let udid = run(
        "xcrun",
        &strings(&["simctl", "create", name, &devicetype, &runtime]),
    )
    .unwrap()
    .trim()
    .to_owned();
    let sim = WatchSim(udid.clone());
    run("xcrun", &strings(&["simctl", "boot", &udid])).unwrap();
    run("xcrun", &strings(&["simctl", "bootstatus", &udid])).unwrap();

    sim
}

fn expect_watch(udid: &str, labels: &[&str]) {
    use std::time::{Duration, Instant};
    let start = Instant::now();
    loop {
        let tree = run("axe", &strings(&["describe-ui", "--udid", udid]));
        if tree
            .as_ref()
            .is_ok_and(|text| labels.iter().all(|label| text.contains(label)))
        {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(45),
            "expected {labels:?}, got {tree:?}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
#[ignore = "runs the workout with Xcode, a watch simulator, AXe and the TypeScript tools"]
fn watch_typescript_workout() {
    let fixture = root().join("host/trials/watchos/workout");
    let scratch = tempfile::tempdir().unwrap();
    let app = scratch.path();
    for file in ["app.json", "app.contract", "app.ts", "routine.json"] {
        fs::copy(fixture.join(file), app.join(file)).unwrap();
    }
    let manifest = contract::Manifest::read(app).unwrap();
    let entry = manifest.watch().unwrap().unwrap();
    let phone = PlistOptions::minimal("dev.exact.workout", "Workout");
    let source = fs::read_to_string(fixture.join(&entry.source)).unwrap();
    let watch = app.join(&entry.source);
    fs::write(&watch, &source).unwrap();
    let plain = plan(app, &entry).unwrap();
    let mut flags = Vec::new();
    plain.features(&mut flags);
    assert!(!flags.iter().any(|flag| flag.contains("ibex")));
    let progress = source
        .replace(
            "  derive clock",
            "  resource fraction = completed(step, current.length) as shape number\n  derive clock",
        )
        .replace("column gap=18", "list gap=16")
        .replace(
            "text title",
            "text title\n      progress value=fraction max=1 height=10",
        );
    fs::write(&watch, &progress).unwrap();
    let errors = compile(app, &entry).err().unwrap();
    assert!(errors[0].message.contains("completed"));
    let ts = app.join("watchos.ts");
    fs::write(&ts, "export function wrong() { return 0; }").unwrap();
    let errors = compile(app, &entry).err().unwrap();
    assert!(errors[0].message.contains("watchos.ts"));
    let completed = "export function completed(step: number, sets: number): number {
  return sets > 0 ? step / sets : 0;
}";
    let sim = boot_watch("f3-watch-typescript");
    let udid = sim.0.as_str();
    let id = "dev.exact.workout.watchkitapp";
    let run_app = |bundle: &Path| {
        run(
            "xcrun",
            &strings(&["simctl", "install", udid, bundle.to_str().unwrap()]),
        )
        .unwrap();
        run("xcrun", &strings(&["simctl", "launch", udid, id])).unwrap();
    };
    fs::write(&ts, completed).unwrap();
    for placement in ["main", "worker"] {
        let mut json = manifest.json.clone();
        json["typescript"] = json!({"platforms":{"watchos":{"placement":placement}}});
        fs::write(app.join("app.json"), json.to_string()).unwrap();
        if placement == "worker" {
            let mutation = progress.replace("  action advance:", "  mutation checked as shape number then applyStep\n  action advance:\n    send checked = countSet(step)\n  action applyStep:");
            fs::write(&watch, mutation).unwrap();
            fs::write(&ts, format!("{completed}\nexport function countSet(step: number): number {{ return step + 1; }}")).unwrap();
        }
        let product = plan(app, &entry).unwrap();
        let script = product.script.as_ref().unwrap();
        assert_eq!(script.worker, placement == "worker");
        let manifest = contract::Manifest::read(app).unwrap();
        let out = scratch.path().join(placement);
        let bundle = for_host(Some(app), &manifest, &entry, &product, &phone, &out).unwrap();
        assert_eq!(fs::read(bundle.join("watch.ibc")).unwrap(), script.bytes);
        run_app(&bundle);
        expect_watch(udid, &["Set 1", "Done", "\"0%\""]);
        run("axe", &strings(&["tap", "--label", "Done", "--udid", udid])).unwrap();
        expect_watch(udid, &["Skip rest", "50%"]);
        run("xcrun", &strings(&["simctl", "uninstall", udid, id])).unwrap();
        if script.worker {
            fs::write(bundle.join("watch.ibc"), b"invalid bytecode").unwrap();
            run(
                "/usr/bin/codesign",
                &strings(&["--force", "--sign", "-", bundle.to_str().unwrap()]),
            )
            .unwrap();
            run_app(&bundle);
            expect_watch(udid, &["Cannot load watch.ibc"]);
        }
    }
}

#[test]
fn watch_typescript_reads_settings_and_the_build_mode_and_refuses_what_it_cannot_run() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    let app = scratch.path();
    fs::write(app.join("app.json"), r#"{"app":{"id":"org.example.workout","name":"Workout"},"env":["WORKOUT_LABEL"],"watch":{"source":"watch.contract","component":"Wrist"}}"#).unwrap();
    fs::write(app.join(".env"), "WORKOUT_LABEL=Reps").unwrap();
    for (file, root, value) in [
        ("app", "Phone", "'Routine'"),
        ("watch", "Wrist", "import.meta.env.WORKOUT_LABEL ?? 'Set'"),
    ] {
        fs::write(app.join(format!("{file}.contract")), format!("component {root}:\n  resource label = title() as shape string\n  view:\n    text label\n")).unwrap();
        let script = if file == "watch" {
            "watchos.ts"
        } else {
            "app.ts"
        };
        fs::write(
            app.join(script),
            format!("export function title(): string {{ return {value}; }}"),
        )
        .unwrap();
    }
    let entry = contract::Manifest::read(app)
        .unwrap()
        .watch()
        .unwrap()
        .unwrap();
    let initial = plan(app, &entry).unwrap().script.unwrap();
    let (phone, map) = contract::compile_path_mapped(&app.join("app.contract")).unwrap();
    assert!(app_bytecode::resolve(app, &phone, &map, false, false)
        .unwrap()
        .is_some());
    fs::write(app.join(".env"), "WORKOUT_LABEL=Sets").unwrap();
    assert_ne!(
        initial.bytes,
        plan(app, &entry).unwrap().script.unwrap().bytes
    );

    let ts = app.join("watchos.ts");
    fs::write(
        &ts,
        "declare const process: { env: { NODE_ENV?: string } };\nexport function title() { return process.env.NODE_ENV ?? ''; }",
    )
    .unwrap();
    // The watch entry compiles while the phone's does not, so each reports its own errors.
    fs::write(app.join("app.contract"), "component").unwrap();
    for (development, mode) in [(true, "development"), (false, "production")] {
        let product = super::plan(app, &entry, development).unwrap();
        let bytes = product.script.unwrap().bytes;
        assert!(
            bytes.windows(mode.len()).any(|s| s == mode.as_bytes()),
            "{mode}"
        );
    }

    let refusal = || compile(app, &entry).err().unwrap()[0].message.clone();
    fs::write(
        app.join("app.rs"),
        "exact_app::export!(App: title);\n#[derive(Default)]\nstruct App;\n",
    )
    .unwrap();
    fs::write(&ts, "export function other() { return ''; }").unwrap();
    let message = refusal();
    assert!(message.contains("none from app.rs"), "{message}");
    fs::write(
        &ts,
        "import { read } from 'exact:secrets';\nexport function title() { void read('token'); return ''; }",
    )
    .unwrap();
    let message = refusal();
    assert!(message.contains("local calls and exact:http"), "{message}");
}

#[test]
#[ignore = "runs exact:http on a watch simulator with Xcode, AXe and the TypeScript tools"]
fn watch_typescript_fetch() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let scratch = tempfile::tempdir().unwrap();
    let app = scratch.path();
    fs::write(app.join("app.json"), r#"{"app":{"id":"dev.exact.workout","name":"Workout"},"watch":{"source":"watch.contract","component":"Workout"}}"#).unwrap();
    fs::write(
        app.join("watch.contract"),
        r#"component Workout:
  mutation note as shape string
  action load:
    send note = checkSet()
  view:
    column:
      text note ?? "Ready"
      button "Check" press=load
"#,
    )
    .unwrap();
    let manifest = contract::Manifest::read(app).unwrap();
    let entry = manifest.watch().unwrap().unwrap();
    let ts = app.join("watchos.ts");
    let code = r#"import { fetch } from "exact:http";
export function checkSet(): string {
  try {
    return "Status " + fetch("ORIGIN/set", { method: "GET" }).status;
  } catch {
    return "Unavailable";
  }
}"#
    .replace("ORIGIN", &origin);
    fs::write(&ts, &code).unwrap();
    let refusal = compile(app, &entry).err().unwrap();
    assert!(refusal[0].message.contains("net.fetch"), "{refusal:?}");
    fs::write(
        &ts,
        format!("export const grants = \"net.fetch {origin}\";\n{code}"),
    )
    .unwrap();
    let product = plan(app, &entry).unwrap();
    assert!(product.app_http && product.script.as_ref().unwrap().worker);
    let phone = PlistOptions::minimal("dev.exact.workout", "Workout");
    let bundle = for_host(Some(app), &manifest, &entry, &product, &phone, app).unwrap();
    let sim = boot_watch("f3-watch-ts-network");
    let udid = sim.0.as_str();
    let id = "dev.exact.workout.watchkitapp";
    run(
        "xcrun",
        &strings(&["simctl", "install", udid, bundle.to_str().unwrap()]),
    )
    .unwrap();
    let launch = || {
        run("xcrun", &strings(&["simctl", "launch", udid, id])).unwrap();
        expect_watch(udid, &["Ready", "Check"]);
    };
    let tap = || {
        run(
            "axe",
            &strings(&["tap", "--label", "Check", "--udid", udid]),
        )
        .unwrap();
    };
    launch();
    listener.set_nonblocking(true).unwrap();
    let request = || {
        tap();
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false).unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(5)))
                        .unwrap();
                    let mut lines = BufReader::new(&stream).lines();
                    assert!(lines.next().unwrap().unwrap().starts_with("GET /set "));
                    while !lines.next().unwrap().unwrap().is_empty() {}
                    return stream;
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(20))
                }
                Err(e) => panic!("watch request: {e}"),
            }
        }
    };
    for status in ["200 OK", "503 Unavailable"] {
        write!(
            request(),
            "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        expect_watch(udid, &[&format!("Status {}", &status[..3])]);
    }
    let mut pending = request();
    run("axe", &strings(&["button", "home", "--udid", udid])).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    loop {
        let tree = run("axe", &strings(&["describe-ui", "--udid", udid])).unwrap();
        if !tree.contains("Status 503") && !tree.contains("\"Check\"") {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{tree}");
        std::thread::sleep(Duration::from_millis(100));
    }
    write!(
        pending,
        "HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    drop(pending);
    run("xcrun", &strings(&["simctl", "launch", udid, id])).unwrap();
    expect_watch(udid, &["Status 204"]);
    let late = request();
    run("xcrun", &strings(&["simctl", "terminate", udid, id])).unwrap();
    drop(late);
    drop(listener);
    launch();
    tap();
    expect_watch(udid, &["Unavailable"]);
}
