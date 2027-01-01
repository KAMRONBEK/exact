use super::*;
use serde_json::json;

#[test]
#[ignore = "builds Swift extensions for both iOS SDKs and a simulator app"]
fn keyboard_product_matches_the_sdk_and_keeps_its_resources() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let source = root.join("app.contract");
    fs::write(&source, "component App:\n  view:\n    text \"Editor\"\n")?;
    let manifest = root.join("app.json");
    let mut app = json!({
        "app":{"name":"Editor","id":"org.example.editor"},
        "host":{"ios":{"extensions":[{"simulator":"sim/Keyboard.appex","device":"ios/Keyboard.appex"}]}}
    });
    fs::write(&manifest, app.to_string())?;
    let swift = root.join("Keyboard.swift");
    fs::write(
        &swift,
        "import UIKit\n@objc(Keyboard) final class Keyboard: UIInputViewController {}",
    )?;
    for (folder, sdk, triple) in [
        ("sim", "iphonesimulator", "arm64-apple-ios17.0-simulator"),
        ("ios", "iphoneos", "arm64-apple-ios17.0"),
    ] {
        let path = root.join(folder).join("Keyboard.appex");
        fs::create_dir_all(&path)?;
        fs::write(path.join("dictionary.txt"), "kana")?;
        let info = json!({
            "CFBundleIdentifier":"org.example.editor.keyboard", "CFBundleExecutable":"Keyboard",
            "CFBundlePackageType":"XPC!", "CFBundleVersion":"1",
            "NSExtension":{"NSExtensionPointIdentifier":"com.apple.keyboard-service",
            "NSExtensionPrincipalClass":"Keyboard",
            "NSExtensionAttributes":{"RequestsOpenAccess":false,"PrimaryLanguage":"en-US"}}
        });
        let plist = path.join("Info.plist");
        fs::write(&plist, info.to_string())?;
        run(
            "plutil",
            &strings(&["-convert", "binary1", plist.to_str().unwrap()]),
        )?;
        run(
            "xcrun",
            &strings(&[
                "--sdk",
                sdk,
                "swiftc",
                "-target",
                triple,
                "-application-extension",
                "-parse-as-library",
                "-Xlinker",
                "-e",
                "-Xlinker",
                "_NSExtensionMain",
                swift.to_str().unwrap(),
                "-o",
                path.join("Keyboard").to_str().unwrap(),
            ]),
        )?;
    }
    let build = || build_path(Options::development(true), "keyboard", &source, true);
    let parsed = contract::Manifest::read(root)?;
    let error = resident::check_manifest(&parsed).unwrap_err().to_string();
    assert!(error.contains("host.ios.extensions"), "{error}");
    extensions::check(root, &parsed, "org.example.editor", false, Some(&[]))?;
    let product = build()?;
    let embedded = product.bundle.join("PlugIns/Keyboard.appex");
    for file in ["Info.plist", "dictionary.txt"] {
        assert_eq!(
            fs::read(embedded.join(file))?,
            fs::read(root.join("sim/Keyboard.appex").join(file))?
        );
    }
    run(
        "codesign",
        &strings(&["--verify", "--deep", product.bundle.to_str().unwrap()]),
    )?;
    // Only a fresh link rewrites the map. Set a known time so no sleep is needed.
    let map = product.bundle.parent().unwrap().join("link.map");
    let marker = std::time::UNIX_EPOCH;
    fs::File::options()
        .write(true)
        .open(&map)?
        .set_modified(marker)?;
    build()?;
    assert_eq!(fs::metadata(&map)?.modified()?, marker);
    fs::write(root.join("sim/Keyboard.appex/dictionary.txt"), "edited")?;
    build()?;
    assert_eq!(
        fs::read_to_string(embedded.join("dictionary.txt"))?,
        "edited"
    );
    assert_eq!(fs::metadata(&map)?.modified()?, marker);
    let products = tempfile::tempdir()?;
    let keyboard = products.path().join("Keyboard.appex");
    fs::rename(root.join("sim/Keyboard.appex"), &keyboard)?;
    let id = "org.example.editor.keyboard";
    let mut named = app.clone();
    named["host"]["ios"]["extensions"][0] = json!({"bundleId":id});
    fs::write(&manifest, named.to_string())?;
    let selected = [format!("{id}={}", keyboard.display())];
    let mut wrong = contract::Manifest::read(root)?;
    wrong.json["host"]["ios"]["extensions"][0]["bundleId"] = json!("org.example.editor.other");
    let other = [format!("org.example.editor.other={}", keyboard.display())];
    let error = extensions::check(root, &wrong, "org.example.editor", true, Some(&other))
        .unwrap_err()
        .to_string();
    assert!(error.contains("Expected CFBundleIdentifier"), "{error}");
    let original = fs::read(keyboard.join("Keyboard"))?;
    let assemble = |out: &Path| -> Result<(PathBuf, String)> {
        let product = build_with_products(
            Options::development(true),
            ("keyboard", &source),
            true,
            false,
            None,
            BuildAction::LinkPath {
                core: true,
                out: Some(out),
            },
            None,
            &selected,
        )?
        .unwrap();
        run(
            "codesign",
            &strings(&["--verify", "--deep", product.bundle.to_str().unwrap()]),
        )?;
        let receipt: serde_json::Value =
            serde_json::from_slice(&fs::read(out.join("product.json"))?)?;
        let row = &receipt["extension_products"]["PlugIns/Keyboard.appex"];
        assert_eq!(row["id"], id);
        assert!(!receipt.to_string().contains(keyboard.to_str().unwrap()));
        let digest = row["sha256"].as_str().unwrap();
        assert_eq!(digest.len(), 64);
        Ok((
            product.bundle.join("PlugIns/Keyboard.appex/dictionary.txt"),
            digest.into(),
        ))
    };
    let out = product.bundle.parent().unwrap();
    let nested = keyboard.join("out");
    let error = assemble(&nested).unwrap_err().to_string();
    assert!(
        error.contains("output directory") && !nested.exists(),
        "{error}"
    );
    let (dictionary, before) = assemble(out)?;
    fs::File::options()
        .write(true)
        .open(&map)?
        .set_modified(marker)?;
    fs::write(keyboard.join("dictionary.txt"), "new")?;
    let (_, after) = assemble(out)?;
    assert_ne!(before, after);
    assert_eq!(fs::metadata(&map)?.modified()?, marker);
    assert_eq!(fs::read_to_string(dictionary)?, "new");
    assert_eq!(fs::read(keyboard.join("Keyboard"))?, original);

    fs::rename(&keyboard, root.join("sim/Keyboard.appex"))?;
    fs::write(&manifest, app.to_string())?;
    let plist = root.join("sim/Keyboard.appex/Info.plist");
    let edit = |args: &[&str]| {
        let mut args = strings(args);
        args.push(plist.display().to_string());
        run("plutil", &args)
    };
    for (key, id, expected) in [
        (
            "widgets",
            "org.example.editor.widgets",
            "unique CFBundleIdentifier",
        ),
        (
            "share_target",
            "org.example.editor.share",
            "unique CFBundleIdentifier",
        ),
        (
            "widgets",
            "org.example.editorial.keyboard",
            "beginning with org.example.editor.",
        ),
    ] {
        edit(&["-replace", "CFBundleIdentifier", "-string", id])?;
        let mut parsed = contract::Manifest::read(root)?;
        parsed.json[key] = json!([{}]);
        let error = extensions::check(root, &parsed, "org.example.editor", true, Some(&[]))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("Keyboard.appex") && error.contains(id) && error.contains(expected),
            "{error}"
        );
    }
    edit(&["-remove", "NSExtension.NSExtensionPointIdentifier"])?;
    let error = extensions::check(root, &parsed, "org.example.editor", true, Some(&[]))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("Keyboard.appex") && error.contains("NSExtensionPointIdentifier"),
        "{error}"
    );
    app["host"]["ios"]["extensions"][0]["simulator"] = json!("ios/Keyboard.appex");
    fs::write(manifest, app.to_string())?;
    let message = build().err().unwrap().to_string();
    assert!(
        message.contains("Keyboard.appex") && message.contains("LC_BUILD_VERSION"),
        "{message}"
    );
    Ok(())
}

#[test]
fn unsigned_compiled_extensions_get_only_their_own_groups() {
    use exact_apple_stamp::{plist::Entitlements, SdkTarget};
    let temp = tempfile::tempdir().unwrap();
    let bundle = temp.path().join("Editor.app");
    let name = "PlugIns/Keyboard.appex";
    let id = "org.example.editor.keyboard";
    let group = "group.example.editor";
    let manifest = contract::Manifest {
        json: json!({"host":{"ios":{
            "extensions":[{"device":"ios/Keyboard.appex","simulator":"sim/Keys.appex"}],
            "appGroups":["group.other",{"id":group,"module":"local/preferences","extensions":[id]}],
            "keychainGroups":["org.example.signin"]
        }}}),
        ..Default::default()
    };
    let staged = extensions::Staged::from([(
        name.into(),
        extensions::Receipt {
            id: id.into(),
            sha256: String::new(),
        },
    )]);
    for development in [true, false] {
        let app = Entitlements::new(
            &manifest,
            "org.example.editor",
            SdkTarget::Device,
            development,
            true,
            false,
        );
        let inputs = publication::signing_inputs(&bundle, &app, &manifest, false, &staged).unwrap();
        let mut expected = Entitlements::new(
            &Default::default(),
            id,
            SdkTarget::Device,
            development,
            false,
            false,
        );
        expected.application_groups.push(group.into());
        assert_eq!(inputs.get(Path::new(name)), Some(&expected));
    }
}

#[test]
fn packaging_rechecks_metadata_and_hashes_resources() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let keyboard = root.join("Keyboard.appex");
    fs::create_dir(&keyboard)?;
    let id = "org.example.editor.keyboard";
    let app = json!({
        "app":{"name":"Editor","id":"org.example.editor"},
        "host":{"ios":{"extensions":[{"bundleId":id}]}}
    });
    fs::write(root.join("app.json"), app.to_string())?;
    let plist = keyboard.join("Info.plist");
    let info = r#"<plist version="1.0"><dict>
        <key>CFBundleIdentifier</key><string>org.example.editor.keyboard</string>
        <key>CFBundleExecutable</key><string>Keyboard</string>
        <key>NSExtension</key><dict>
        <key>NSExtensionPointIdentifier</key><string>com.apple.keyboard-service</string>
        </dict></dict></plist>"#;
    fs::write(&plist, info)?;
    // arm64 MH_EXECUTE with one LC_BUILD_VERSION for iOS.
    let header = [0xfeedfacfu32, 0x0100000c, 0, 2, 1, 24, 0, 0];
    let platform = [0x32, 24, 2, 0, 0, 0];
    let bytes: Vec<_> = header
        .into_iter()
        .chain(platform)
        .flat_map(u32::to_le_bytes)
        .collect();
    exact_apple_stamp::fs_confined::write_file_mode(&keyboard.join("Keyboard"), &bytes, true)
        .map_err(|e| e.to_string())?;
    let selected = [format!("{id}={}", keyboard.display())];
    let manifest = contract::Manifest::read(root)?;
    let products = extensions::check(
        root,
        &manifest,
        "org.example.editor",
        false,
        Some(&selected),
    )?;
    let stage = |name: &str| -> Result<String> {
        let staged = extensions::package(&root.join(name), &products, false)?;
        let receipt = &staged[Path::new("PlugIns/Keyboard.appex")];
        assert_eq!(receipt.id, id);
        assert_eq!(receipt.sha256.len(), 64);
        Ok(receipt.sha256.clone())
    };
    let dictionary = keyboard.join("dictionary");
    fs::write(&dictionary, "one")?;
    let before = stage("first")?;
    fs::write(&dictionary, "two")?;
    assert_ne!(before, stage("second")?);
    let mut replacement = bytes.clone();
    replacement[44] = 1;
    fs::write(keyboard.join("Keyboard"), replacement)?;
    let error = stage("replaced").unwrap_err().to_string();
    assert!(error.contains("changed during the build"), "{error}");
    assert!(stage("Keyboard.appex/out").is_err());
    assert!(!keyboard.join("out").exists());
    fs::write(keyboard.join("Keyboard"), bytes)?;
    fs::write(plist, info.replace("keyboard-service", "other-service"))?;
    let error = stage("changed").unwrap_err().to_string();
    assert!(error.contains("changed during the build"), "{error}");
    Ok(())
}

#[test]
fn builder_rejects_a_product_after_its_declaration_is_removed() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("app.contract");
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"name":"Editor","id":"org.example.editor"}}"#,
    )?;
    let error = build_with_products(
        Options::development(true),
        ("keyboard", &source),
        true,
        false,
        None,
        BuildAction::LinkPath {
            core: true,
            out: Some(dir.path()),
        },
        None,
        &["org.example.editor.keyboard=/abs/Keyboard.appex".into()],
    )
    .err()
    .unwrap()
    .to_string();
    assert!(error.contains("--extension-product"), "{error}");
    Ok(())
}
