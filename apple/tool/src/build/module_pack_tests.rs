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
