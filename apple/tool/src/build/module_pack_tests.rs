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

/// The compiler gives one of two results, about as often, so eight builds nearly always differ.
#[cfg(target_os = "macos")]
#[test]
fn a_launch_colour_that_did_not_change_compiles_to_the_same_bytes() {
    let temp = tempfile::tempdir().unwrap();
    let mut builds = 0;
    let mut compile = |colour: &str| {
        builds += 1;
        let bundle = temp.path().join(format!("{builds}/App.app"));
        fs::create_dir_all(&bundle).unwrap();
        let mut manifest = contract::Manifest::default();
        manifest.json = serde_json::json!({
            "background_color": colour,
            "color_scheme_dark": {"background_color": "#001a33"},
        });
        let mut plist = exact_apple_stamp::plist::PlistOptions::minimal("org.example.app", "App");
        let sdk = "iphonesimulator";
        compile_host_icons(&manifest, temp.path(), sdk, &bundle, &mut plist).unwrap();
        assert!(plist.launch_colour);
        fs::read(bundle.join("Assets.car")).unwrap()
    };
    let first = compile("#ffe6cc");
    for _ in 0..7 {
        assert!(compile("#ffe6cc") == first);
    }
    assert!(compile("#ccffe6") != first);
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
    fs::remove_file(dir.join("LocalPrevious.swiftmodule")).unwrap();

    // A kept pack also needs the executable that its manifest names.
    let mut kept = host.clone();
    kept.hosts[0].executable_sha256 = sha256_hex(b"linked");
    let app = temp.path().join(&kept.hosts[0].bundle_dir);
    fs::create_dir_all(&app).unwrap();
    let path = temp.path().join("apple/manifest.json");
    fs::write(path, serde_json::to_vec(&kept).unwrap()).unwrap();
    for (executable, usable) in [("linked", true), ("changed", false)] {
        fs::write(app.join(&kept.hosts[0].executable_name), executable).unwrap();
        assert_eq!(super::verify(temp.path()).is_ok(), usable);
    }
}

/// The link itself fails here: the module SDK holds no code.
#[cfg(target_os = "macos")]
#[test]
fn an_app_with_a_module_keeps_the_minimum_of_its_host_pack() {
    use exact_apple_stamp::{plist::Entitlements, stamp::StampRequest};
    use exact_toolchain_api::{HostEnvironment, Target};
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let dir = temp.path().join("pack/apple/modules");
    let bundle = temp.path().join("out/App.app");
    for folder in [&app, &dir, &bundle] {
        fs::create_dir_all(folder).unwrap();
    }
    let host = HostPackManifest::default_for(SdkTarget::Device);
    for file in FILES {
        fs::write(dir.join(file), file).unwrap();
    }
    let index = Index::read(&dir, &host).unwrap();
    fs::write(dir.join("index.json"), serde_json::to_vec(&index).unwrap()).unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  view:\n    text \"A\"\n",
    )
    .unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.app","name":"App"}}"#,
    )
    .unwrap();
    let (plan, map) = contract::compile_path_mapped(&app.join("app.contract")).unwrap();
    let manifest = contract::Manifest::read(&app).unwrap();
    let mut plist = exact_apple_stamp::plist::PlistOptions::minimal("org.example.app", "App");
    plist.minimum_os = host.sdk.minimum_os_version.clone();
    let error = link(LinkInput {
        request: &StampRequest {
            app_dir: &app,
            host_pack_dir: &temp.path().join("pack"),
            out_dir: &temp.path().join("out"),
            sdk: SdkTarget::Device,
            host_target: Target::MacArm64,
            host_env: HostEnvironment::default(),
            expected_commit: None,
            allow_unpinned_host_pack: true,
            bundle_id_override: None,
            version_override: None,
            build_number_override: None,
            part_pin: None,
        },
        host: &host,
        plan: &plan,
        map: &map,
        manifest: &manifest,
        bundle: &bundle,
        plist: &mut plist,
        entitlements: &Entitlements::new(
            &manifest,
            "org.example.app",
            SdkTarget::Device,
            true,
            true,
            false,
        ),
    })
    .unwrap_err();
    assert!(
        error.message.contains("-target arm64-apple-ios17.0 "),
        "{error}"
    );
    assert_eq!(plist.minimum_os, "17.0");
}

/// The error names the app's own file, and needs no packed module SDK.
#[cfg(target_os = "macos")]
#[test]
fn a_mistake_in_a_provider_is_found_from_the_sources_alone() {
    let dir = tempfile::tempdir().unwrap();
    let copy = strings(&[
        "-R",
        &root().join("apps/stocktake").display().to_string(),
        &dir.path().display().to_string(),
    ]);
    crate::run("cp", &copy).unwrap();
    let app = dir.path().join("stocktake");
    check_sources(&app).unwrap();
    let provider = app.join("modules/labels/apple/Labels.swift");
    let source = fs::read_to_string(&provider).unwrap();
    fs::write(&provider, format!("{source}\nlet wrong: Int = \"one\"\n")).unwrap();
    let line = source.lines().count() + 2;
    let refused = check_sources(&app).unwrap_err().to_string();
    assert!(
        refused.contains(&format!("modules/labels/apple/Labels.swift:{line}:")),
        "{refused}"
    );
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
        // The build of a whole app keeps its link for the same app folders.
        assert!(!packages.reads_only(&[work.path()]));
        let shaded = module.join("ios/Wave.metal").exists();
        assert_ne!(packages.reads_only(&[app]), shaded);
        (
            plan.encode(),
            packages
                .link_inputs(app, work.path(), "iphonesimulator")
                .unwrap(),
        )
    };
    let (before, first) = inputs("first");
    let (after, second) = inputs("second");
    assert_ne!(before, after);
    let cache = SimulatorLink::default();
    cache.previous.replace(Some(Linked {
        inputs: first.unwrap(),
        executable: b"original".to_vec(),
        resources: BTreeMap::new(),
    }));
    let second = second.unwrap();
    assert!(cache.restore(&second, app, "test").unwrap());
    assert_eq!(fs::read(app.join("test")).unwrap(), b"original");
    fs::write(&provider, "let value = 2").unwrap();
    let edited = inputs("second").1.unwrap();
    assert!(!cache.restore(&edited, app, "test").unwrap());
    let shader = module.join("ios/Wave.metal");
    fs::write(&shader, "").unwrap();
    let why = |named: &str| assert_eq!(inputs("second").1.unwrap_err(), named);
    why("modules/item-entry/ios/Wave.metal is a Metal shader");
    fs::remove_file(shader).unwrap();
    assert!(inputs("second").1.is_ok());
    let notes = module.join("ios/Resources/Words.bundle/notes.md");
    fs::create_dir_all(notes.parent().unwrap()).unwrap();
    fs::write(&notes, "first").unwrap();
    let named = inputs("second").1;
    let plan = contract::compile_path(&app.join("app.contract")).unwrap();
    // Each build copies the files of the providers' bundles into an app.
    let copy = || {
        let packages = native_views::local::ios(&plan, app).unwrap();
        let bundle = tempfile::tempdir().unwrap();
        packages.copy_bundles(bundle.path()).unwrap();
        let text = fs::read_to_string(bundle.path().join("Words.bundle/notes.md"));
        let kept = package_resources(bundle.path(), &packages.bundle_names()).unwrap();
        assert!(kept.is_empty(), "{kept:?}");
        (text.unwrap(), packages.receipt.unwrap())
    };
    let (old, first) = copy();
    fs::write(&notes, "second").unwrap();
    let (new, second) = copy();
    assert_eq!((old.as_str(), new.as_str()), ("first", "second"));
    assert_ne!(first, second);
    assert_eq!(receipt_key(&first).unwrap(), receipt_key(&second).unwrap());
    assert_eq!(named, inputs("second").1);
    fs::remove_dir_all(notes.parent().unwrap()).unwrap();
    let removed = inputs("second").1.unwrap();
    assert_eq!(
        changed_input(&named.unwrap(), &removed),
        Some("resource bundles")
    );
    let framework = module.join("ios/Frameworks/iphonesimulator/Meter.framework");
    let binary = framework.join("Meter");
    fs::create_dir_all(&framework).unwrap();
    fs::write(&binary, "first").unwrap();
    let original = inputs("first").1.unwrap();
    assert_eq!(original, inputs("second").1.unwrap());
    fs::write(framework.join(".DS_Store"), "Finder").unwrap();
    assert_eq!(original, inputs("first").1.unwrap());
    fs::write(&binary, "next").unwrap();
    let changed = inputs("second").1.unwrap();
    assert_eq!(
        changed_input(&original, &changed),
        Some("modules/item-entry/ios/Frameworks/iphonesimulator/Meter.framework/Meter")
    );
    fs::write(framework.join("Info.plist"), "new").unwrap();
    assert_ne!(changed, inputs("second").1.unwrap());

    // A build for a phone links the frameworks of its own SDK.
    let slice = "ios/Frameworks/iphoneos/Meter.framework/Meter";
    fs::create_dir_all(module.join(slice).parent().unwrap()).unwrap();
    fs::write(module.join(slice), "phone").unwrap();
    let plan = contract::compile_path(&app.join("app.contract")).unwrap();
    let mut packages = native_views::local::ios(&plan, app).unwrap();
    let work = tempfile::tempdir().unwrap();
    let phone = packages.link_inputs(app, work.path(), "iphoneos").unwrap();
    let phone = phone.unwrap();
    let frameworks = phone.iter().filter(|(name, _)| name.contains("Frameworks"));
    let names: Vec<_> = frameworks.map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, [format!("modules/item-entry/{slice}")]);
}

#[test]
fn a_standard_package_keeps_the_link_while_its_files_stay_the_same() {
    let app = root().join("modules/packages/maps/tests/places");
    let plan = contract::compile_path(&app.join("app.contract")).unwrap();
    let mut packages = native_views::local::ios(&plan, &app).unwrap();
    assert!(packages.can_reuse_host());
    let work = tempfile::tempdir().unwrap();
    let inputs = packages
        .link_inputs(&app, work.path(), "iphonesimulator")
        .unwrap();
    let inputs = inputs.unwrap();
    let provider = "maps/swift/MapProvider.swift";
    let source = fs::read(root().join("modules/packages").join(provider)).unwrap();
    let named = format!("@exact/{provider}");
    // An edit of the package's own file is what ends the reuse, by a name that says so.
    let mut edited = inputs.clone();
    let input = edited.iter_mut().find(|(name, _)| *name == named).unwrap();
    assert_eq!(input.1, sha256_hex(&source));
    input.1 = sha256_hex(b"edited");
    assert_eq!(changed_input(&inputs, &edited), Some(named.as_str()));
    // The link compiles the bytes that were compared.
    let copy = work.path().join("inputs").join(&named);
    assert_eq!(fs::read(copy).unwrap(), source);
}

#[test]
fn a_reused_link_brings_back_the_resources_of_the_swift_packages() {
    let app = tempfile::tempdir().unwrap();
    let span = Path::new("Frameworks/libswiftCompatibilitySpan.dylib");
    let binary = Path::new("Frameworks/Records.framework/Records");
    let intents = Path::new("Metadata.appintents/extract.actionsdata");
    let widget = Path::new(widgets::EXTENSION).join("ExactWidgets");
    let widget = widget.as_path();
    let privacy = Path::new("Records_Records.bundle/PrivacyInfo.xcprivacy");
    let nested = Path::new("Words_Words.bundle/en.lproj/Localizable.strings");
    for (path, text) in [
        (binary, "code"),
        (span, "runtime"),
        (intents, "shortcuts"),
        (widget, "countdown"),
        (privacy, "privacy"),
        (nested, "words"),
        (Path::new("Assets/Info.plist"), "the app's own"),
    ] {
        let path = app.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let own = app.path().join("Ink.bundle");
    fs::create_dir(&own).unwrap();
    fs::write(own.join("version.txt"), "1").unwrap();
    let own = BTreeSet::from([OsStr::new("Ink.bundle")]);
    let resources = package_resources(app.path(), &own).unwrap();
    assert_eq!(
        resources.keys().collect::<Vec<_>>(),
        [binary, span, intents, widget, privacy, nested]
    );

    let key = |lock: &str| vec![("modules/Package.resolved".to_owned(), lock.to_owned())];
    let link = SimulatorLink::default();
    let next = tempfile::tempdir().unwrap();
    assert!(!link.restore(&key("a1"), next.path(), "Meter").unwrap());
    link.previous.replace(Some(Linked {
        inputs: key("a1"),
        executable: b"linked".to_vec(),
        resources,
    }));
    assert!(!link.restore(&key("b2"), next.path(), "Meter").unwrap());
    assert_eq!(fs::read_dir(next.path()).unwrap().count(), 0);
    assert!(link.restore(&key("a1"), next.path(), "Meter").unwrap());
    #[cfg(unix)]
    for binary in [binary, span, widget] {
        use std::os::unix::fs::PermissionsExt;
        assert_ne!(
            fs::metadata(next.path().join(binary))
                .unwrap()
                .permissions()
                .mode()
                & 0o111,
            0
        );
    }
    for (path, text) in [
        (Path::new("Meter"), "linked"),
        (binary, "code"),
        (span, "runtime"),
        (intents, "shortcuts"),
        (widget, "countdown"),
        (privacy, "privacy"),
        (nested, "words"),
    ] {
        assert_eq!(fs::read_to_string(next.path().join(path)).unwrap(), text);
    }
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
        assert!(!packages.reads_only(&[app]));
        let work = tempfile::tempdir().unwrap();
        let build = work.path().join("build");
        fs::create_dir(&build).unwrap();
        std::os::unix::fs::symlink(&build, work.path().join("link")).unwrap();
        let out = work.path().join("link/swift");
        let key = packages.link_inputs(app, &out, "iphonesimulator").unwrap();
        (key, work, packages)
    };
    let (initial, work, packages) = inputs("Read");
    let first = initial.expect("a self-contained Swift library can reuse the executable");
    let again = || inputs("Read again").0.ok();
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
    let place = "modules/meter/ios/SDK/MeterKit/Sources/MeterKit/Reading.swift:1:8";
    assert!(error.starts_with(place), "{error}");
    assert!(error.contains("staged reading"), "{error}");
    assert_eq!(error.lines().count(), 1, "{error}");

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

    // The lock names each source of a pinned dependency. A package at a path can change.
    let depends = |on: &str| {
        let on = format!("  dependencies: [.package({on})], targets:");
        fs::write(&manifest, library.replace("  targets:", &on)).unwrap();
    };
    let pin = |state: &str| {
        let pin = format!(r#"{{"identity":"records","state":{{{state}}}}}"#);
        fs::write(&lock, format!(r#"{{"pins":[{pin}],"version":2}}"#)).unwrap();
    };
    depends(r#"url: "https://example.org/records", from: "1.0.0""#);
    pin(r#""revision":"a1","version":"1.0.0""#);
    let pinned = again().expect("the lock names every source of the dependency");
    assert_eq!(pinned, inputs("Read").0.unwrap());
    pin(r#""revision":"b2","version":"1.0.0""#);
    assert_eq!(
        changed_input(&pinned, &again().unwrap()),
        Some("modules/Package.resolved")
    );
    fs::write(&source, "public let reading = 3").unwrap();
    pin(r#""revision":"a1","version":"1.0.0""#);
    assert_eq!(changed_input(&pinned, &again().unwrap()), Some(name));
    let refused = |why: &str| {
        let (key, work, _) = inputs("Read again");
        assert_eq!(key.unwrap_err(), format!("modules/meter/ios/{why}"));
        assert!(!work.path().join("build/swift/inputs").exists(), "{why}");
    };
    let unpinned =
        "SDK/MeterKit/Package.swift: modules/Package.resolved does not pin every package";
    pin(r#""version":"1.0.0""#);
    refused(unpinned);
    fs::remove_file(&lock).unwrap();
    refused(unpinned);
    pin(r#""revision":"a1","version":"1.0.0""#);
    depends(r#"path: "/usr/lib""#);
    refused("SDK/MeterKit/Package.swift: the package /usr/lib is not in the app");

    let lexicon = module.join("ios/Packages/Lexicon");
    let words = lexicon.join("Sources/Lexicon/Words.swift");
    fs::create_dir_all(words.parent().unwrap()).unwrap();
    let other = library.replace("MeterKit", "Lexicon").replacen(
        "name: \"Lexicon\", targets",
        "name: \"Words\", targets",
        1,
    );
    fs::write(lexicon.join("Package.swift"), &other).unwrap();
    fs::write(&words, "public let word = 1").unwrap();
    fs::remove_file(&lock).unwrap();
    depends(r#"path: "../../Packages/Lexicon""#);
    let (local, work, _) = inputs("Read");
    let local = local.expect("a package in the app can move with the library");
    let copy = "build/swift/inputs/modules/meter/ios/Packages/Lexicon/Sources/Lexicon";
    assert!(work.path().join(copy).join("Words.swift").exists());
    assert_eq!(local, again().unwrap());
    fs::write(&words, "public let word = 2").unwrap();
    assert_eq!(
        changed_input(&local, &again().unwrap()),
        Some("modules/meter/ios/Packages/Lexicon/Sources/Lexicon/Words.swift")
    );
    fs::write(&words, "public let word = 1").unwrap();
    assert_eq!(local, again().unwrap());
    let dynamic = other.replace(
        "targets: [\"Lexicon\"])]",
        "type: .dynamic, targets: [\"Lexicon\"])]",
    );
    assert_ne!(dynamic, other);
    fs::write(lexicon.join("Package.swift"), dynamic).unwrap();
    let manifest_of = "Packages/Lexicon/Package.swift: product";
    refused(&format!(
        "{manifest_of} \"Words\" is not a plain static library"
    ));
    fs::write(lexicon.join("Package.swift"), &other).unwrap();
    fs::write(&words, "public let path = #filePath").unwrap();
    refused("Packages/Lexicon/Sources/Lexicon/Words.swift uses its own location");

    let mixed = library.replace(
        "[.target(name: \"MeterKit\")]",
        r#"[.target(name: "MeterKit", dependencies: ["CScore"]), .target(name: "CScore")]"#,
    );
    fs::write(&manifest, mixed).unwrap();
    let score = package.join("Sources/CScore/Score.cpp");
    let header = package.join("Sources/CScore/include/Score.h");
    fs::create_dir_all(header.parent().unwrap()).unwrap();
    fs::write(&header, "#define SCALE 2\n").unwrap();
    fs::write(&score, "#include \"Score.h\"\nint score = SCALE;\n").unwrap();
    let mut last = inputs("Read").0.unwrap();
    assert_eq!(last, again().unwrap());
    for (path, text, name) in [
        (&header, "#define SCALE 3\n", "include/Score.h"),
        (
            &score,
            "#include \"Score.h\"\nint score = SCALE + 1;\n",
            "Score.cpp",
        ),
    ] {
        fs::write(path, text).unwrap();
        let next = again().unwrap();
        let name = format!("modules/meter/ios/SDK/MeterKit/Sources/CScore/{name}");
        assert_eq!(changed_input(&last, &next), Some(name.as_str()));
        last = next;
    }
    fs::write(&score, "#include \"../../../../Other.h\"\n").unwrap();
    refused("SDK/MeterKit/Sources/CScore/Score.cpp includes ../../../../Other.h from outside the package");
    fs::write(&score, "").unwrap();
    let relocated = library.replacen(
        r#"Package(name: "MeterKit""#,
        r##"Package(name: #filePath.contains("/inputs/") ? "Other" : "MeterKit""##,
        1,
    );
    fs::write(&manifest, relocated).unwrap();
    refused("SDK/MeterKit/Package.swift depends on its location");
    fs::write(&manifest, library).unwrap();
    fs::write(&source, "public let path = #filePath").unwrap();
    refused("SDK/MeterKit/Sources/MeterKit/Reading.swift uses its own location");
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
            BuildAction::ModuleHost(&app, false),
            Options::release(true),
            None,
        ),
        (
            "device SDK",
            BuildAction::ModuleHost(&app, false),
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
        hooks.select_fixtures(name, options, live, &mut Vec::new());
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
            (
                "clipboard pictures",
                sharing::select(&plan, false, false, every)
                    .unwrap()
                    .copy_image,
            ),
            ("images", images && hits && events.load && events.error),
            (
                "image sources",
                hooks.image_data
                    && hooks.image_cache_only
                    && hooks.image_edges
                    && hooks.symbol_paint,
            ),
            ("video", hooks.video == live),
            ("native tabs", hooks.native_tab_bar),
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
                "right-to-left scrolling",
                links.contains("scroll.contentOffset.x = x"),
            ),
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

#[test]
fn simulator_kits_verify_each_host_object_they_carry() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("apple/modules");
    fs::create_dir_all(&dir).unwrap();
    let host = HostPackManifest::default_for(SdkTarget::Simulator);
    for file in FILES {
        fs::write(dir.join(file), file).unwrap();
    }
    let preview = dir.join(PREVIEW_HOST);
    fs::write(&preview, "preview").unwrap();
    for published in [true, false] {
        if !published {
            fs::remove_file(dir.join("ExactHost.o")).unwrap();
        }
        let index = Index::read(&dir, &host).unwrap();
        assert_eq!(index.files.contains_key("ExactHost.o"), published);
        assert_eq!(index.host_object(true).unwrap(), PREVIEW_HOST);
        if published {
            assert_eq!(index.host_object(false).unwrap(), "ExactHost.o");
        } else {
            let error = index.host_object(false).unwrap_err().to_string();
            assert!(
                error.contains("ExactHost.o") && error.contains("install"),
                "{error}"
            );
        }
        fs::write(dir.join("index.json"), serde_json::to_vec(&index).unwrap()).unwrap();
        checked_dir(temp.path(), &host).unwrap();
        fs::write(&preview, "changed").unwrap();
        assert!(checked_dir(temp.path(), &host).is_err());
        fs::write(&preview, "preview").unwrap();
    }
}
