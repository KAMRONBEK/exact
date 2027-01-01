use super::*;
use local::vision::PACKAGE_ID;
use std::process::Command;

#[test]
fn mac_provider_writes_do_not_allow_removing_session_files() {
    let (dir, _) = dictionary_app();
    let app = dir.path();
    let module = app.join("modules/dictionary");
    fs::rename(module.join("ios"), module.join("apple")).unwrap();
    let declaration = module.join("module.contract");
    let source = fs::read_to_string(&declaration).unwrap();
    fs::write(
        &declaration,
        source.replace("module:", "module:\n  requires fs.write"),
    )
    .unwrap();
    let manifest = serde_json::json!({
        "app":{"id":"example.reader","name":"Reader"}, "packages":["local/dictionary"],
        "grants":["fs.read app:/tmp", "fs.write", "fs.write app:/tmp"]
    });
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    let mac = packages_for(app, "macos");
    assert!(mac.entitlements.is_empty());
    assert!(mac.picked_files);
    assert_eq!(mac.operations[0].grants, r#""fs.read""#);
    let ios = packages_for(app, "ios");
    assert!(ios.operations[0].grants.contains(r#""fs.write""#));

    fs::write(declaration, source.replace("fs.read", "fs.write")).unwrap();
    let writer = packages_for(app, "macos");
    assert!(!writer.picked_files && !writer.temporary_files);
    assert!(writer.operations[0].grants.is_empty());
}

#[test]
fn provider_reads_only_its_sessions_picks_until_the_operation_ends() {
    let (dir, pkg) = dictionary_app();
    let provider = dir.path().join("modules/dictionary/ios/Dictionary.swift");
    let swift_source = fs::read_to_string(&provider).unwrap() + &pkg.providers[0].bindings;
    fs::write(
        &provider,
        swift_source.replace("import ExactAppModules\n", ""),
    )
    .unwrap();
    let fixture = root().join("apple/tool/tests/PickedFileTest.swift");
    let program = build_picker(dir.path(), &[provider, fixture], &[]);
    assert!(Command::new(program).status().unwrap().success());
}

fn build_picker(dir: &Path, sources: &[std::path::PathBuf], flags: &[&str]) -> std::path::PathBuf {
    let root = root();
    let sdk = root.join("modules/apple-runtime");
    let modules = dir.join("ExactModules.o");
    let program = dir.join("picked");
    let swift = || {
        let mut cmd = Command::new("xcrun");
        cmd.current_dir(dir).args(["swiftc", "-swift-version", "6"]);
        cmd
    };
    assert!(swift()
        .args([
            "-parse-as-library",
            "-emit-module",
            "-emit-object",
            "-module-name",
            "ExactModules"
        ])
        .arg(sdk.join("ExactModules.swift"))
        .arg("-o")
        .arg(&modules)
        .status()
        .unwrap()
        .success());
    assert!(swift()
        .args(["-I", "."])
        .args(flags)
        .arg(modules)
        .args(sources)
        .arg(sdk.join("ExactAppModules.swift"))
        .arg(sdk.join("ExactSDK.swift"))
        .arg(sdk.join("UnsafeInteger.swift"))
        .arg(sdk.join("ExactTemporaryFiles.swift"))
        .arg(sdk.join("ExactFileSnapshot.swift"))
        .arg(sdk.join("ExactPickedFiles.swift"))
        .arg(root.join("apple/image-pipeline/ExactAppFiles.swift"))
        .arg(root.join("apple/scene/PickedFiles.swift"))
        .arg("-o")
        .arg(&program)
        .status()
        .unwrap()
        .success());
    program
}

/// Links the package with `Read.swift`, which reads the pictures beside it.
fn vision_reader(host: &str, out: &Path) -> std::path::PathBuf {
    let fixtures = root().join("modules/packages/vision/tests");
    let mut pkg = packages_for(&fixtures.join("labels"), host);
    pkg.providers[0].sources.push(fixtures.join("Read.swift"));
    let args = build(host, &pkg, out);
    // The app's temporary files live under its bundle identifier on macOS.
    let contents = out.join("Labels.app/Contents");
    let program = contents.join("MacOS/Labels");
    fs::create_dir_all(program.parent().unwrap()).unwrap();
    let id = out.file_name().unwrap().to_str().unwrap();
    fs::write(
        contents.join("Info.plist"),
        format!("<plist><dict><key>CFBundleIdentifier</key><string>dev.exact{id}</string></dict></plist>"),
    ).unwrap();
    assert!(Command::new("xcrun")
        .args(args)
        .arg(out.join("libExactVision.a"))
        .arg("-o")
        .arg(&program)
        .status()
        .unwrap()
        .success());
    program
}

#[test]
fn vision_reads_pictures() {
    let dir = tempfile::tempdir().unwrap();
    let program = vision_reader("macos", dir.path());
    assert!(Command::new(program).status().unwrap().success());
}

#[test]
#[ignore = "reads the pictures on an owned iOS simulator"]
fn vision_reads_pictures_on_ios() -> crate::Result<()> {
    let dir = tempfile::tempdir()?;
    let program = vision_reader("ios", dir.path());
    let mut device = crate::simulator::Simulator::named("vision-pictures")?;
    let output = device.run_probe(&program);
    device.delete()?;
    let output = output?;
    assert!(output.status.success(), "{output:?}");
    Ok(())
}

#[test]
fn vision_guide_builds_the_whole_face_check() {
    let guide = fs::read_to_string(root().join("modules/PACKAGES.md")).unwrap();
    let (_, section) = guide
        .split_once("#### Accept only a photo of a whole face")
        .unwrap();
    let code = section.split_once("```contract\n").unwrap().1;
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(app.join("app.contract"), code.split_once("```").unwrap().0).unwrap();
    let manifest = serde_json::json!({
        "app": {"id": "dev.exact.visitor", "name": "Visitor"},
        "packages": [local::photos::PACKAGE_ID, PACKAGE_ID]
    });
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    for host in ["ios", "macos"] {
        compile(host, &packages_for(app, host));
    }
}

#[test]
fn image_reader_and_shot_registry_link_only_with_their_consumers() {
    let packages = root().join("modules/packages");
    for fixture in [
        "media/tests/still",
        "photos/tests/choose",
        "vision/tests/labels",
    ] {
        let dir = tempfile::tempdir().unwrap();
        build(
            "ios",
            &packages_for(&packages.join(fixture), "ios"),
            dir.path(),
        );
        let archive = dir.path().join("libExactAppModules.a");
        let symbols = crate::run("xcrun", &strings(&["nm", archive.to_str().unwrap()])).unwrap();
        assert!(!symbols.contains("registerShot"), "{fixture}");
        assert_eq!(
            symbols.contains("imageData"),
            fixture == "vision/tests/labels",
            "{fixture}"
        );
    }
}

#[test]
fn vision_pins_only_single_line_read_grants() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::copy(
        root().join("modules/packages/vision/tests/labels/app.contract"),
        app.join("app.contract"),
    )
    .unwrap();
    let data = "fs.read app:/data/labels";
    let cache = "fs.read app:/cache";
    for target in ["ios", "macos"] {
        let build = |grants: &[&str]| {
            let manifest = serde_json::json!({
                "app": {"id":"dev.exact.labels", "name":"Labels"},
                "packages":[PACKAGE_ID], "grants":grants
            });
            fs::write(app.join("app.json"), manifest.to_string()).unwrap();
            let pkg = packages_for(app, target);
            let release: local::Release =
                serde_json::from_slice(pkg.receipt.as_ref().unwrap()).unwrap();
            (release, pkg.operations[0].grants.clone())
        };
        let (linked, names) = build(&[data, cache]);
        let (reordered, other) = build(&[cache, data, "fs.read app:/cache/", "fs.write app:/tmp"]);
        linked.check(&reordered).unwrap();
        assert_eq!(names, format!("{cache:?}, {data:?}"));
        assert_eq!(other, names);
        for changed in [vec![cache], vec![cache, "fs.read app:/data"]] {
            let update = build(&changed).0;
            assert!(linked.check(&update).unwrap_err().contains(PACKAGE_ID));
            assert!(!update
                .delivery_capabilities()
                .is_subset(&linked.delivery_capabilities()));
        }
        let (_, invalid) = build(&[
            "fs.read app:/data\nfs.read app:/cache",
            "fs.read app:/tmp\r",
        ]);
        assert!(invalid.is_empty(), "{target}: {invalid:?}");
    }
}

#[test]
fn vision_selects_only_the_requested_detector() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::copy(
        root().join("modules/packages/vision/tests/labels/app.json"),
        app.join("app.json"),
    )
    .unwrap();
    for name in ["Barcodes", "Faces", "Text"] {
        fs::write(
            app.join("app.contract"),
            format!(
                r#"use detect{name}, Detected{name} from "{PACKAGE_ID}"
component App:
  mutation found as shape Detected{name}
  action scan:
    send found = detect{name}(image="app:/data/label.png")
  view:
    button "Scan" press=scan()
"#
            ),
        )
        .unwrap();
        for host in ["ios", "macos"] {
            let pkg = packages_for(app, host);
            let sources = &pkg.providers[0].sources;
            assert_eq!(sources.len(), 2, "{sources:?}");
            for file in ["Picture.swift".to_string(), format!("{name}.swift")] {
                assert!(
                    sources.iter().any(|path| path.ends_with(&file)),
                    "{sources:?}"
                );
            }
            assert_eq!(
                pkg.providers[0].bindings.contains("DetectedFace"),
                name == "Faces"
            );
        }
    }
}

#[test]
fn kv_storage_isolates_sessions_and_keeps_distinct_keys_on_disk() {
    let store = local::install::files("kv-storage")
        .unwrap()
        .into_iter()
        .find(|(name, _)| name == "apple/Store.swift")
        .unwrap()
        .1;
    let provider =
        provider_source("kv-storage").replace("import struct ExactModules.CallContext", "");
    let fixture = include_str!("../../../tests/KvStorageTest.swift");
    let (dir, program) = build_provider(fixture, &format!("{store}\n{provider}"));
    run_storage_app(dir.path(), Path::new(program.get_program()));
    assert!(dir
        .path()
        .join("Library/Application Support/example.storage.kv")
        .is_dir());
}

#[test]
fn files_bound_ranges_and_replace_only_private_regular_files() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = include_str!("../../../tests/FilesTest.swift");
    let source = dir.path().join("Files.swift");
    fs::write(&source, format!("{fixture}\n{}", provider_source("files"))).unwrap();
    let program = build_picker(
        dir.path(),
        &[source],
        &[
            "-enable-actor-data-race-checks",
            "-enable-upcoming-feature",
            "NonisolatedNonsendingByDefault",
        ],
    );
    run_storage_app(dir.path(), &program);
}

fn run_storage_app(dir: &Path, program: &Path) {
    let contents = dir.join("Storage.app/Contents");
    let executable = contents.join("MacOS/Storage");
    fs::create_dir_all(executable.parent().unwrap()).unwrap();
    fs::rename(program, &executable).unwrap();
    fs::write(
        contents.join("Info.plist"),
        "<plist><dict><key>CFBundleIdentifier</key><string>example.storage</string></dict></plist>",
    )
    .unwrap();
    let result = Command::new(executable)
        .env("CFFIXED_USER_HOME", dir)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
}
