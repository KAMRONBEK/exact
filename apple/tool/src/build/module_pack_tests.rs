use super::*;

#[test]
fn compress_standalone_icons_for_both_device_families() {
    let args = icon_args("iphoneos", "17.0", &[1, 2]);
    assert!(args.iter().any(|arg| arg == "--compress-pngs"));
    for device in ["iphone", "ipad"] {
        assert!(args
            .windows(2)
            .any(|pair| pair == ["--target-device", device]));
    }
}

#[test]
fn the_installed_kit_binds_sdk_target_revision_and_each_input() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("apple/modules");
    fs::create_dir_all(&dir).unwrap();
    let host = HostPackManifest::default_for(SdkTarget::Device);
    for file in FILES {
        fs::write(dir.join(file), file).unwrap();
    }
    let verify = |manifest| checked_dir(temp.path(), manifest);
    assert!(verify(&host).is_err());
    let index = Index::read(&dir, &host).unwrap();
    fs::write(dir.join("index.json"), serde_json::to_vec(&index).unwrap()).unwrap();
    assert_eq!(verify(&host).unwrap().0, dir);
    let mut other = host.clone();
    other.commit = "other".into();
    assert!(verify(&other).is_err());
    let simulator = HostPackManifest::default_for(SdkTarget::Simulator);
    assert!(verify(&simulator).is_err());
    for name in FILES {
        fs::write(dir.join(name), "changed").unwrap();
        assert!(verify(&host).is_err());
        fs::write(dir.join(name), name).unwrap();
    }
    fs::write(dir.join("LocalPrevious.swiftmodule"), "stale").unwrap();
    assert!(verify(&host).is_err());
}

#[test]
fn seeded_simulator_reuse_tracks_the_provider_and_leaves_handlers_in_the_plan() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let module = app.join("modules/item-entry");
    fs::create_dir_all(module.join("ios")).unwrap();
    let provider = module.join("ios/ItemEntry.swift");
    fs::write(&provider, "let value = 1").unwrap();
    fs::write(
        module.join("module.contract"),
        "module:\n  view item-entry:\n    prop prompt: string\n    event entered(value: string)\n",
    )
    .unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.test","name":"Test"},"packages":["local/item-entry"]}"#,
    )
    .unwrap();
    let inputs = |handler: &str| {
        let entry = app.join("app.contract");
        fs::write(
            &entry,
            format!(
                r#"use item-entry from "local/item-entry"
component App:
  state status = "Waiting"
  action first(value: string):
    status = "Old"
  action second(value: string):
    status = "New"
  view:
    column:
      item-entry(prompt="Enter", entered={handler}, height=44)
      text status
"#
            ),
        )
        .unwrap();
        let plan = contract::compile_path(&entry).unwrap();
        let mut packages = native_views::local::ios(&plan, app).unwrap();
        let work = tempfile::tempdir().unwrap();
        (
            plan.encode(),
            packages.simulator_inputs(app, work.path()).unwrap(),
        )
    };
    let (before, first) = inputs("first");
    let (after, second) = inputs("second");
    assert_ne!(before, after);
    let cache = SimulatorLink::default();
    cache
        .previous
        .replace(Some((first.unwrap(), b"original".to_vec())));
    let executable = app.join("test");
    let second = second.unwrap();
    assert!(cache.restore(&second, &executable).unwrap());
    assert_eq!(fs::read(&executable).unwrap(), b"original");
    fs::write(&provider, "let value = 2").unwrap();
    let edited = inputs("second").1.unwrap();
    assert!(!cache.restore(&edited, &executable).unwrap());
    let shader = module.join("ios/Wave.metal");
    fs::write(&shader, "").unwrap();
    assert!(inputs("second").1.is_none());
    fs::remove_file(shader).unwrap();
    assert!(inputs("second").1.is_some());
    fs::create_dir(module.join("ios/Frameworks")).unwrap();
    assert!(inputs("second").1.is_none());
}

#[test]
fn toolchain_providers_take_the_full_link_without_copying_into_the_app() {
    let app = root().join("modules/packages/maps/tests/places");
    let plan = contract::compile_path(&app.join("app.contract")).unwrap();
    let mut packages = native_views::local::ios(&plan, &app).unwrap();
    assert!(packages.can_reuse_host());
    let work = tempfile::tempdir().unwrap();
    assert!(packages
        .simulator_inputs(&app, work.path())
        .unwrap()
        .is_none());
    assert!(!work.path().join("inputs").exists());
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds a local Swift package with the iOS simulator SDK"]
fn seeded_simulator_reuse_tracks_the_swift_package_beyond_the_provider() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let module = app.join("modules/meter");
    let package = module.join("ios/SDK/MeterKit");
    let manifest = package.join("Package.swift");
    let source = package.join("Sources/MeterKit/Reading.swift");
    let lock = app.join("modules/Package.resolved");
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.meter","name":"Meter"},"packages":["local/meter"]}"#,
    )
    .unwrap();
    fs::write(
        module.join("module.contract"),
        "module:\n  async read() -> string\n",
    )
    .unwrap();
    fs::write(module.join("ios/Meter.swift"), "import MeterKit").unwrap();
    let library = r#"// swift-tools-version: 6.0
import PackageDescription
let package = Package(name: "MeterKit",
  products: [.library(name: "MeterKit", targets: ["MeterKit"])],
  targets: [.target(name: "MeterKit")])
"#;
    fs::write(&manifest, library).unwrap();
    fs::write(&source, r#"#error("staged reading")"#).unwrap();
    fs::write(&lock, r#"{"pins":[],"version":2}"#).unwrap();
    let inputs = |label: &str| {
        let entry = app.join("app.contract");
        fs::write(
            &entry,
            format!(
                r#"use read from "local/meter"
component App:
  mutation answer as shape string
  action start:
    send answer = read()
  view:
    button "{label}" press=start
"#
            ),
        )
        .unwrap();
        let plan = contract::compile_path(&entry).unwrap();
        let mut packages = native_views::local::ios(&plan, app).unwrap();
        let work = tempfile::tempdir().unwrap();
        let build = work.path().join("build");
        fs::create_dir(&build).unwrap();
        std::os::unix::fs::symlink(&build, work.path().join("link")).unwrap();
        let out = work.path().join("link/swift");
        let key = packages.simulator_inputs(app, &out).unwrap();
        (key, work, packages)
    };
    let (initial, work, packages) = inputs("Read");
    let first = initial.expect("a self-contained Swift library can reuse the executable");
    let again = || inputs("Read again").0;
    assert_eq!(first, again().unwrap());
    fs::write(&source, "public let reading = 2").unwrap();

    // A save after staging cannot repair the pending build. SwiftPM resolves
    // symlinks, but the diagnostic must still point to the editable source.
    let out = work.path().join("link/swift");
    let sdk_name = "iphonesimulator";
    let ctx = native_views::local::Build {
        out: &out,
        cache: &out,
        resources: &out,
        sdk: &run_in(
            app,
            "xcrun",
            &strings(&["--sdk", sdk_name, "--show-sdk-path"]),
        )
        .unwrap(),
        sdk_name,
        triple: "arm64-apple-ios16.0-simulator",
        has_exact_modules: false,
    };
    let error = packages.attach_installed(&ctx, work.path()).unwrap_err();
    let error = source_paths(error, &out, app);
    assert!(error.contains("staged reading"), "{error}");
    assert!(
        error.contains(&format!("{}:1:", source.display())),
        "{error}"
    );

    let changed = again().unwrap();
    let name = "modules/meter/ios/SDK/MeterKit/Sources/MeterKit/Reading.swift";
    assert_eq!(changed_input(&first, &changed), Some(name));
    // A manifest can derive settings from the edited source.
    let mut derived = first.clone();
    let manifest_key = derived
        .iter_mut()
        .find(|(name, _)| name == "Swift package manifest")
        .unwrap();
    manifest_key.1.clear();
    assert_eq!(changed_input(&derived, &changed), Some(name));
    fs::write(&lock, r#"{"pins":[], "version":2}"#).unwrap();
    assert_eq!(
        changed_input(&changed, &again().unwrap()),
        Some("modules/Package.resolved")
    );
    fs::write(
        &manifest,
        library.replace(
            "  targets:",
            r#"  dependencies: [.package(path: "../Other")], targets:"#,
        ),
    )
    .unwrap();
    let (key, work, _) = inputs("Read again");
    assert!(key.is_none());
    assert!(!work.path().join("build/swift").exists());
    let relocated = library.replacen(
        r#"Package(name: "MeterKit""#,
        r##"Package(name: #filePath.contains("/inputs/") ? "Other" : "MeterKit""##,
        1,
    );
    fs::write(&manifest, relocated).unwrap();
    let (key, work, _) = inputs("Read again");
    assert!(key.is_none());
    assert!(!work.path().join("build/swift/inputs").exists());
    fs::write(&manifest, library).unwrap();
    fs::write(&source, "public let path = #filePath").unwrap();
    assert!(again().is_none());
}

#[test]
fn prebuilt_hosts_link_the_live_hosts_readers_without_simulator_checks() {
    use core_product::{Own, Selected};
    let app = root().join("apple/development");
    let plan = contract::compile(include_str!("../../../development/app.contract")).unwrap();
    let mut missing = Vec::new();
    for (name, action, options, resident) in [
        (
            "dev-sim",
            BuildAction::Compile,
            Options::development(true),
            Some(prebuilt::Recipe::LIVE),
        ),
        (
            "dev-device",
            BuildAction::LinkOwn(Own::DynamicCore),
            Options::development(false),
            None,
        ),
        (
            "simulator SDK",
            BuildAction::ModuleHost(&app),
            Options::release(true),
            None,
        ),
        (
            "device SDK",
            BuildAction::ModuleHost(&app),
            Options::release(false),
            None,
        ),
    ] {
        let own = Selected::of(&action);
        let live = resident.is_some();
        let dynamic = own.is_dynamic_core();
        let mut hooks = swift_link::select_opt_in_hosts(
            &plan,
            &app,
            false,
            live,
            dynamic,
            &mut Vec::new(),
            &own,
        )
        .unwrap();
        let (images, hits, events) = own.image_readers(&plan, live, None);
        hooks.images = images;
        hooks.development = options.development;
        hooks.select_plan_readers(&plan, &own, own.simulator_checks(options));
        hooks.select_image_readers(&plan, live || dynamic);
        hooks.select_fixtures(name, options, live);
        hooks.select_gestures(&plan, &own, resident.as_ref());
        hooks.owner = swift_hooks::owner_policy(&plan);
        hooks.viewport = hooks.owner.select_geometry(&plan, live, dynamic, false);
        hooks.row_recycle = true;
        hooks.native_hints = true;
        hooks.scroll = true;
        hooks.configure_window_hosts(&plan, true, false, true, options.development, dynamic);
        let mut links = String::new();
        hooks.emit(&mut links);
        let every = own.links_every_reader(live);
        let dialogs = captured_inputs::DialogEntries::for_plan(&plan, false, every, false);
        for (reader, present) in [
            ("images", images && hits && events.load && events.error),
            (
                "image sources",
                hooks.image_data
                    && hooks.image_cache_only
                    && hooks.image_edges
                    && hooks.symbol_paint,
            ),
            ("video", hooks.video == live),
            ("native tabs", hooks.native_tab_bar == live),
            ("motion", hooks.motion && hooks.scroll_timelines),
            (
                "controls",
                hooks.button
                    && hooks.refresh
                    && hooks.select_control
                    && hooks.slider
                    && hooks.switch_control
                    && hooks.file_picker,
            ),
            (
                "navigation",
                hooks.live_routes() && hooks.modal_sheets && hooks.back_history,
            ),
            (
                "accessibility",
                hooks.accessibility && hooks.test_identifiers,
            ),
            (
                "gestures",
                hooks.gestures && hooks.gesture_commits && hooks.layout_pan.is_some(),
            ),
            ("fonts", hooks.custom_fonts && hooks.font_lines),
            ("materials", hooks.material && hooks.progressive_blur),
            ("scroll policy", links.contains("ExactSceneScrollPolicy =")),
            ("view margins", links.contains("class MarginState")),
            (
                "controller margins",
                links.contains("class RouteAdjustment"),
            ),
            ("scrollend", links.contains("= CompletionScroll")),
            (
                "links",
                hooks.hrefs && hooks.spring_links && hooks.drag_links && hooks.local_drops,
            ),
            (
                "appearance",
                hooks.visual_effects && hooks.colour_scopes && hooks.group_opacity,
            ),
            ("snap", hooks.snap),
            ("head", hooks.document_head),
            ("alerts", hooks.alerts),
            (
                "dialog commands and back guards",
                dialogs.is_some_and(|d| d.commands && d.guards),
            ),
            ("keyboard", hooks.field_keys && hooks.keyboard_geometry),
            ("hover", hooks.hover),
            ("context clicks", hooks.context_events),
            ("acceptance", hooks.has_acceptance() == live),
            (
                "turn retention",
                !own.module_host || !links.contains("exact_session_keep_turns("),
            ),
        ] {
            if !present {
                missing.push((name, reader));
            }
        }
    }
    assert!(missing.is_empty(), "{missing:?}");
}
