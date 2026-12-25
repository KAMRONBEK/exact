use super::*;

#[test]
fn seeded_alternate_icons_keep_their_names_in_the_catalog_and_plist() {
    use serde_json::json;
    let app = TempDir::new().unwrap();
    let pack = TempDir::new().unwrap();
    make_app(app.path());
    make_host_pack(pack.path(), SdkTarget::Device);
    let path = app.path().join("app.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let icon = |name: &str, size: u32, color| {
        let src = format!("{name}.png");
        let file = fs::File::create(app.path().join(&src)).unwrap();
        let mut encoder = png::Encoder::new(file, size, size);
        encoder.set_compression(png::Compression::Fastest);
        encoder.set_color(png::ColorType::Rgb);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&vec![color; 3 * (size as usize).pow(2)])
            .unwrap();
        json!({"src":src})
    };
    manifest["icons"] = json!([icon("small", 32, 64), icon("primary", 1024, 0)]);
    manifest["alternate_icons"] = json!([{"name":"Alt","icons":[icon("alt", 1024, 255)]}]);
    fs::write(&path, manifest.to_string()).unwrap();
    let run = |args: &[&str]| {
        Command::new(exact_bin())
            .current_dir(app.path())
            .args(args)
            .arg("--json")
            .output()
            .unwrap()
    };
    let checked = run(&["check", "ios"]);
    assert!(checked.status.success(), "{checked:?}");
    let other = run(&["check", "android"]);
    assert_eq!(other.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&other.stdout)
        .contains("Remove alternate_icons for android or build for iOS"));
    let built = run(&[
        "build",
        "ios",
        "--unsigned",
        "--host-pack",
        pack.path().to_str().unwrap(),
    ]);
    assert!(built.status.success(), "{built:?}");
    let result: serde_json::Value = serde_json::from_slice(&built.stdout).unwrap();
    let bundle = Path::new(result["result"]["bundle"].as_str().unwrap());
    let plist = fs::read_to_string(bundle.join("Info.plist")).unwrap();
    assert!(
        plist.contains("CFBundleAlternateIcons") && plist.contains("<key>Alt</key>"),
        "{plist}"
    );
    let car = Command::new("xcrun")
        .args(["assetutil", "--info"])
        .arg(bundle.join("Assets.car"))
        .output()
        .unwrap();
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&car.stdout).unwrap();
    for name in ["AppIcon", "Alt"] {
        assert!(rows.iter().any(|row| row["Name"] == name));
    }
    let alt = manifest["alternate_icons"][0].clone();
    manifest["alternate_icons"][0]["icons"][0]["purpose"] = "any monochrome".into();
    fs::write(&path, manifest.to_string()).unwrap();
    let monochrome = run(&["check", "ios"]);
    assert_eq!(monochrome.status.code(), Some(1), "{monochrome:?}");
    assert!(String::from_utf8_lossy(&monochrome.stdout).contains("Alt"));
    for name in ["../Escape", "appIcon", "alt"] {
        manifest["alternate_icons"] = json!([alt, {"name":name,"icons":manifest["icons"]}]);
        fs::write(&path, manifest.to_string()).unwrap();
        let bad = run(&["check", "ios"]);
        assert_eq!(bad.status.code(), Some(1), "{bad:?}");
        assert!(String::from_utf8_lossy(&bad.stdout).contains("alternate_icons"));
    }
}

#[test]
fn a_launch_colour_reaches_the_bundle_of_a_stamped_app() {
    use serde_json::json;
    let app = TempDir::new().unwrap();
    let pack = TempDir::new().unwrap();
    make_app(app.path());
    make_host_pack(pack.path(), SdkTarget::Device);
    let path = app.path().join("app.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    // A prebuilt host shows this icon as it is, although the asset compiler refuses its size.
    let png = fs::File::create(app.path().join("small.png")).unwrap();
    let mut small = png::Encoder::new(png, 32, 32);
    small.set_color(png::ColorType::Rgb);
    let mut small = small.write_header().unwrap();
    small.write_image_data(&[64; 3 * 32 * 32]).unwrap();
    small.finish().unwrap();
    manifest["icons"] = json!([{"src":"small.png","sizes":"1024x1024"}]);
    manifest["background_color"] = "#1a1040".into();
    manifest["color_scheme_dark"] = json!({"background_color":"#104020"});
    fs::write(&path, manifest.to_string()).unwrap();
    let built = Command::new(exact_bin())
        .current_dir(app.path())
        .args(["build", "ios", "--unsigned", "--json", "--host-pack"])
        .arg(pack.path())
        .output()
        .unwrap();
    assert!(built.status.success(), "{built:?}");
    let result: serde_json::Value = serde_json::from_slice(&built.stdout).unwrap();
    let bundle = Path::new(result["result"]["bundle"].as_str().unwrap());
    let plist = fs::read_to_string(bundle.join("Info.plist")).unwrap();
    assert!(plist.contains("<key>UIColorName</key><string>LaunchBackground</string>"));
    assert!(!plist.contains("CFBundleIconName"), "{plist}");
    let car = Command::new("xcrun")
        .args(["assetutil", "--info"])
        .arg(bundle.join("Assets.car"))
        .output()
        .unwrap();
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&car.stdout).unwrap();
    let mut greens: Vec<_> = rows
        .iter()
        .filter(|row| row["Name"] == "LaunchBackground")
        .map(|row| (row["Color components"][1].as_f64().unwrap() * 255.0).round() as u8)
        .collect();
    greens.sort_unstable();
    assert_eq!(greens, [0x10, 0x40], "{rows:?}");
}
