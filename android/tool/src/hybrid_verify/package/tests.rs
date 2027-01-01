use super::*;
use crate::windows_host as android;
use std::cell::RefCell;
use std::process::Command;

mod features;
mod fields;
mod images;
mod interactive;
mod shell_parity;

fn prepare_stage(sdk: &Sdk, stage: &Path) {
    fs::create_dir_all(stage.join("unstripped")).unwrap();
    let ndk = sdk.strip.parent().unwrap().parent().unwrap();
    fs::copy(
        ndk.join("sysroot/usr/lib/aarch64-linux-android/libc++_shared.so"),
        stage.join("unstripped/libexact_android.so"),
    )
    .unwrap();
    fs::create_dir_all(stage.join("assets")).unwrap();
    let bytes = crate::hybrid_fixture::minimal_plan_bytes();
    fs::write(stage.join(HYBRID_PLAN), bytes).unwrap();
    fs::write(stage.join(HYBRID_ADMISSION), b"{}").unwrap();
    fs::write(
        stage.join("AndroidManifest.xml"),
        r#"<manifest package="com.exact.test"><application/></manifest>"#,
    )
    .unwrap();
    assert!(Command::new(&sdk.aapt2)
        .current_dir(stage)
        .args([
            "link",
            "--manifest",
            "AndroidManifest.xml",
            "-A",
            "assets",
            "-0",
            ".plan",
            "-o",
            "unsigned.apk"
        ])
        .status()
        .unwrap()
        .success());
}

#[test]
#[ignore = "requires ANDROID_HOME, JAVA_HOME and Android build tools"]
fn align_hybrid_stores_only_selected_payloads_and_rejects_dex_gaps() {
    let scratch = tempfile::tempdir().unwrap();
    let stage = scratch.path().join("hybrid stage");
    fs::create_dir_all(stage.join("dex")).unwrap();
    let mut sdk = Sdk::for_verification(None).unwrap();
    if cfg!(unix) {
        sdk.zip = sdk.aapt2.with_file_name("aapt");
    }
    prepare_stage(&sdk, &stage);
    let bytes = crate::hybrid_fixture::minimal_plan_bytes();
    let original = fs::read(stage.join("unsigned.apk")).unwrap();
    let lib = "lib/arm64-v8a/libexact_android.so";
    for name in [
        "dex/classes.dex",
        "dex/classes2.dex",
        "unstripped/private.so",
        "dex/debug.txt",
    ] {
        fs::write(stage.join(name), [42; 4096]).unwrap();
    }
    let dir = tempfile::tempdir_in(&stage).unwrap();
    let config = r#"{"app":{"id":"com.exact.test","name":"Test","version":"2.4","buildNumber":"17"},
        "host":{"android":{"minSdkVersion":30,"targetSdkVersion":37}}}"#;
    fs::write(stage.join("app.json"), config).unwrap();
    let plan = Plan::decode(bytes).unwrap();
    check_resource_plan(Some(&stage), &plan).unwrap();
    let jar = std::mem::replace(&mut sdk.jar, stage.join("missing.jar"));
    let opts = HybridVerifyOptions {
        app_dir: Some(stage.clone()),
        ..Default::default()
    };
    let expected = resolve_expectations(&opts).unwrap();
    let error = link(&sdk, dir.path(), &expected, &opts, &plan).unwrap_err();
    assert!(
        error.starts_with("link Android resources failed"),
        "{error}"
    );
    sdk.jar = jar;
    link(&sdk, dir.path(), &expected, &opts, &plan).unwrap();
    let resources = stage.join("resources");
    let images = ["icons", "_shared", "CVS"].map(|dir| format!("assets/app_assets/{dir}/card.png"));
    for image in &images {
        let path = resources.join(image);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"replacement").unwrap();
    }
    fs::write(resources.join(HYBRID_PLAN), bytes).unwrap();
    assert!(!assemble(
        &sdk,
        Some(&stage),
        dir.path(),
        Some(&resources),
        None,
        expected.min_sdk
    )
    .unwrap());
    let apk = dir.path().join("aligned.apk");
    let badge = run(
        sdk.command(&sdk.aapt2).args(["dump", "badging"]).arg(&apk),
        "inspect SDK levels",
    )
    .unwrap();
    assert!(
        badge.contains("minSdkVersion:'30'") && badge.contains("targetSdkVersion:'37'"),
        "{badge}"
    );
    assert!(
        badge.contains("versionCode='17' versionName='2.4'"),
        "{badge}"
    );
    let list = Command::new(&sdk.zip)
        .args(["list", "-v"])
        .arg(&apk)
        .output()
        .unwrap();
    assert!(list.status.success());
    let entries = String::from_utf8(list.stdout).unwrap();
    for name in ["classes.dex", "classes2.dex", lib, "assets/app.plan"] {
        assert!(
            entries
                .lines()
                .any(|line| line.ends_with(name) && line.contains("Stored")),
            "{entries}"
        );
    }
    for image in images {
        assert!(
            entries.lines().any(|line| line.ends_with(&image)),
            "missing {image} in {entries}"
        );
    }
    assert!(!entries.contains(HYBRID_ADMISSION));
    assert!(!entries.contains("private.so") && !entries.contains("debug.txt"));
    assert!(Command::new(&sdk.zipalign)
        .args(["-c", "-P", "16", "4"])
        .arg(&apk)
        .status()
        .unwrap()
        .success());
    let signed = stage.join("signed.apk");
    fs::write(&signed, b"last good build").unwrap();
    fs::write(stage.join("app.json"), b"{").unwrap();
    let error = package_hybrid_to(Some(&stage), &stage, &signed, None, None).unwrap_err();
    assert!(error.contains("app.json"), "{error}");
    assert_eq!(fs::read(&signed).unwrap(), b"last good build");
    fs::write(stage.join("app.json"), config).unwrap();
    // Updating an archive can retain old code, even if the staged files have changed.
    for entry in ["classes.dex", "classes3.dex", lib] {
        let path = stage.join(entry);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"old code").unwrap();
        assert!(Command::new(&sdk.zip)
            .current_dir(&stage)
            .args(["add", "unsigned.apk", entry])
            .status()
            .unwrap()
            .success());
        let error = package_hybrid_to(Some(&stage), &stage, &signed, None, None).unwrap_err();
        assert!(
            error.contains("unsigned.apk") && error.contains(entry),
            "{error}"
        );
        assert_eq!(fs::read(&signed).unwrap(), b"last good build");
        fs::write(stage.join("unsigned.apk"), &original).unwrap();
    }
    fs::rename(
        stage.join("dex/classes2.dex"),
        stage.join("dex/classes3.dex"),
    )
    .unwrap();
    let error = package_hybrid_to(Some(&stage), &stage, &signed, None, None).unwrap_err();
    assert!(error.contains("contiguous"), "{error}");
    assert_eq!(fs::read(signed).unwrap(), b"last good build");
    assert_eq!(fs::read(stage.join("unsigned.apk")).unwrap(), original);
}

fn write_app(app: &Path, body: &str) {
    write_contract(app, &format!("component Hello:\n  view:\n    {body}\n"));
}

fn write_contract(app: &Path, source: &str) {
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"com.exact.hello","name":"Hello"}}"#,
    )
    .unwrap();
    fs::write(app.join("app.contract"), source).unwrap();
}

#[test]
fn prebuilt_hosts_refuse_the_picture_cache_before_staging() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    write_contract(
        app,
        r#"source thumb(token: string) -> Image
  url "https://photos.example/thumb"
  header "Authorization" "Bearer {token}"

component App
  state account = "one"
  resource picture = thumb(account)
  view
    text account
"#,
    );
    fs::write(app.join("app.json"), r#"{"app":{"id":"org.example.photos","name":"Photos"},"host":{"android":{"pictureCache":{"account":"account","sources":["thumb"]}}}}"#).unwrap();
    let plan = contract::compile(&fs::read_to_string(app.join("app.contract")).unwrap()).unwrap();
    assert_eq!(
        exact_core_link::android_picture_cache(&plan, &app.join("app.json"))
            .unwrap()
            .as_deref(),
        Some("account,thumb")
    );
    let output = app.join("signed.apk");
    for error in [
        android::compile(app, Some(app), false).err(),
        android::compile(app, Some(app), true).err(),
        crate::check_plain_app(app).err(),
        package_hybrid_to(Some(app), app, &output, None, None).err(),
    ] {
        let error = error.expect("prebuilt host accepted pictureCache");
        assert!(
            error.contains("host.android.pictureCache")
                && error.contains("macOS or Linux")
                && error.contains("without --host-pack"),
            "{error}"
        );
    }
    assert!(!output.exists());
}

fn hello_plan(app: &Path, body: &str) -> Plan {
    write_app(app, body);
    android::compile(app, Some(app), false).unwrap()
}

const CARD: &str = r##"column display="flex" padding=8:
      text "Card" color="#123456"
      image "assets/sample.png" width=96 height=48 alt="""##;

const TITLE: &str = r#"text "Title" font="-exact-title1""#;
const ROLE: &str = r#"text "Role" color="CanvasText""#;

const PARAGRAPH: &str = r##"column padding=24 background-color="#ffffff":
      text background-color="#ffff00":
        text "Red " color="#d02020" font-size=24 font-weight=700
        text "Blue" color="#2040d0" font-size=36 font-style="italic""##;

const VISUALS: &str = r##"column padding=24 background-color="#ffffff" gap=16 status-bar-style="dark-content" box-shadow="0 2px 4px #000000":
      view height=96 background-image="linear-gradient(to right, #ff0000, #0000ff)"
      text "A balanced heading for a narrow screen" width=240 font-size=24 text-wrap="balance"
      text "These words should reach both edges of the first line and wrap onto the next." width=240 font-size=18 text-align="justify"
      text "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789" width=180 font-size=18 overflow-wrap="anywhere""##;

#[test]
#[ignore = "requires Android SDK, JDK, Kotlin, pinned Android Rust target and offline Cargo dependencies"]
fn source_build_packages_visuals_from_checkout() {
    build_source_fixture(VISUALS, "EXACT_ANDROID_VISUALS_APK");
}

const THEME: &str = r##"column background-color="Canvas" padding=16:
      text "System" font="-exact-title1" color="CanvasText"
      view background-color="AccentColor" height=64
      column accent-color="light-dark(#a92d21, #ff9b90)":
        view background-color="AccentColor" height=64
      text "123456" font-family="monospace" font-size=24 font-weight=700 font-style="italic" letter-spacing=2 color="CanvasText""##;

#[test]
fn seeded_source_build_admits_static_views_and_refuses_optional_features() {
    let dir = tempfile::tempdir().unwrap();
    let check = |body: &str| check_resource_plan(None, &hello_plan(dir.path(), body));
    check(r#"text "Edited""#).unwrap();
    check(r#"text "Edited" width=80"#).unwrap();
    check(CARD).unwrap();
    check(&CARD.replace(r#"alt="""#, r#"alt="A harbour""#)).unwrap();
    check(THEME).unwrap();
    check(PARAGRAPH).unwrap();
    for run in [
        r##"text "Highlighted" background-color="#ffff00""##,
        r#"text "Padded" padding=18"#,
        r#"text "Wide" width=120"#,
        r#"text "Tall" line-height="80px""#,
        r#"image "assets/sample.png" width=20 height=20 alt="""#,
    ] {
        let body = format!("text:\n      text \"Normal \"\n      {run}");
        assert!(
            check(&body).unwrap_err().contains("inline text run"),
            "{run}"
        );
    }
    check(r#"text "Label" color="CanvasText" color-scheme="dark""#).unwrap();
    check(
        r##"column status-bar-style="light-content" box-shadow="0 2px 4px #000000":
      text "Card""##,
    )
    .unwrap();
    // No native host draws a shadow that a state sets.
    let error = check(
        r##"column width=80:
      :hover:
        box-shadow="0 2px 4px #000000"
      text "Card""##,
    )
    .unwrap_err();
    assert!(error.contains("box-shadow in a state block"), "{error}");
    check(r#"text "Body" line-height=24 font-size=16 font-weight=500"#).unwrap();
    for body in [
        r#"column:
      if true:
        text "Conditional""#,
        r#"image "https://example.com/card.png" width=96 height=48 alt="""#,
        r#"text line-height=80:
      text "One "
      text "Two""#,
        r#"text "$129.00" text-decoration-line="line-through""#,
    ] {
        assert!(check(body).unwrap_err().contains("host-pack"), "{body}");
    }
}

#[cfg(unix)]
#[test]
#[ignore = "requires Android SDK, JDK, Kotlin, pinned Android Rust target and offline Cargo dependencies"]
fn source_build_packages_hello_from_checkout() {
    build_source_fixture(r#"text "Hello from source""#, "EXACT_ANDROID_TEST_APK");
}

#[cfg(unix)]
#[test]
#[ignore = "requires Android SDK, JDK, Kotlin, pinned Android Rust target and offline Cargo dependencies"]
fn source_build_packages_card_from_checkout() {
    build_source_fixture(CARD, "EXACT_ANDROID_CARD_APK");
}

#[test]
#[ignore = "requires Android SDK, JDK, Kotlin, pinned Android Rust target and offline Cargo dependencies"]
fn source_build_packages_theme_from_checkout() {
    build_source_fixture(THEME, "EXACT_ANDROID_THEME_APK");
}

#[test]
#[ignore = "requires Android SDK, JDK, Kotlin, pinned Android Rust target and offline Cargo dependencies"]
fn source_build_packages_paragraph_from_checkout() {
    build_source_fixture(PARAGRAPH, "EXACT_ANDROID_PARAGRAPH_APK");
}

fn build_source_fixture(body: &str, export: &str) {
    let dir = checkout_build_dir();
    write_app(dir.path(), body);
    let manifest =
        r#"{"app":{"id":"com.exact.hello","name":"Hello"},"icons":[{"src":"assets/sample.png"}]}"#;
    fs::write(dir.path().join("app.json"), manifest).unwrap();
    let apk = package_source(dir.path());
    let bytes = fs::read(&apk).unwrap();
    let icon = b"res/mipmap-anydpi-v26/exact_app_icon.xml";
    assert!(bytes.windows(icon.len()).any(|w| w == icon));
    let zip = verify::zip_directory(Cursor::new(&bytes)).unwrap();
    let lib = zip
        .entries(&bytes, None, INVALID_ZIP)
        .map(|entry| entry.unwrap())
        .find(|entry| entry.name == HYBRID_LIB)
        .unwrap();
    let signature = b"(Ljava/lang/String;FIIZFFZFI[F[B)V\0";
    for marker in [
        b"Lexact/android/ExactGradients$Entry;".as_slice(),
        b"Lexact/android/Tier2Shaper;",
        b"Lexact/android/StatusProjection;",
        b"Lexact/android/ShadowHost$Shadow;",
        b"Java_exact_android_Native_invalidateTier2Env",
    ] {
        assert_eq!(
            bytes.windows(marker.len()).any(|w| w == marker),
            body == VISUALS
        );
    }
    assert_eq!(
        lib.data.windows(signature.len()).any(|w| w == signature),
        body == PARAGRAPH
    );
    let span = b"Lexact/android/InlineStyle;";
    assert_eq!(
        bytes.windows(span.len()).any(|w| w == span),
        body == PARAGRAPH
    );
    for key in [
        b"assets/app_assets/sample.png".as_slice(),
        b"Lexact/android/images/ImageDiskCache;",
    ] {
        assert_eq!(bytes.windows(key.len()).any(|w| w == key), body == CARD);
    }
    export_apk(&apk, export);
}

/// A build from the checkout runs Cargo under the app's folder, and an hourly row lets Cargo
/// write only under the row's own target directory.
fn checkout_build_dir() -> tempfile::TempDir {
    option_env!("CARGO_TARGET_TMPDIR")
        .map_or_else(tempfile::tempdir, tempfile::tempdir_in)
        .unwrap()
}

fn package_source(app: &Path) -> PathBuf {
    let (sdk, root) = crate::hybrid_sdk(true).unwrap();
    crate::windows_host::check_source(&root.unwrap(), &sdk, Some(app)).unwrap();
    fs::create_dir_all(app.join("assets")).unwrap();
    fs::write(
        app.join("assets/sample.png"),
        include_bytes!("../../../../../apps/apple-images/assets/sample.png"),
    )
    .unwrap();
    let (plan, _, drawings) = android::compile_for(app, None, true, false).unwrap();
    let assets = android::stage(app, app, &plan, &drawings).unwrap();
    let apk = app.join("app.apk");
    let local = tempfile::tempdir().unwrap();
    let sizes = package_in(
        None,
        app,
        &apk,
        Some(&plan),
        Some(&assets),
        false,
        local.path(),
    )
    .unwrap();
    // The rows of its streams count with the plan.
    let rows = fs::metadata(assets.join("assets/event-streams")).map_or(0, |file| file.len());
    assert_eq!(sizes.plan, plan.encode().len() as u64 + rows);
    apk
}

fn export_apk(apk: &Path, export: &str) {
    if let Some(output) = std::env::var_os(export) {
        let mut file = fs::File::create_new(output).unwrap();
        std::io::copy(&mut fs::File::open(apk).unwrap(), &mut file).unwrap();
    }
}

#[test]
fn seeded_installed_recipe_checks_the_app_before_fetching_the_host() {
    let dir = tempfile::tempdir().unwrap();
    let core = dir.path();
    let example = core.join("examples/hello");
    let recipe = core.join("android");
    let app = core.join("my-app");
    for path in [&example, &recipe, &app] {
        fs::create_dir_all(path).unwrap();
    }
    let plan = hello_plan(&example, r#"text "Hello world""#).encode();
    let archive = crate::hybrid_fixture::build_zip(&[(HYBRID_PLAN, &plan, 0)], false);
    fs::write(recipe.join("unsigned.apk"), archive).unwrap();
    android::check_installed(core, None).unwrap();

    write_app(&app, r#"text "Installed""#);
    let config = app.join("app.json");
    let mut manifest = serde_json::json!({"app":{"id":"com.example.myapp","name":"My app"}});
    fs::write(&config, manifest.to_string()).unwrap();
    let check = || android::check_installed(core, Some(&app));
    check().unwrap();
    assert!(android::compile(&app, Some(&recipe), true)
        .err()
        .unwrap()
        .contains("Restage"));
    manifest["host"]["android"]["minSdkVersion"] = 31.into();
    fs::write(&config, manifest.to_string()).unwrap();
    assert!(check().unwrap_err().contains("requires API 29"));
    write_app(&app, r#"text "Installed" font-size=24"#);
    assert!(check().unwrap_err().contains("Restage"));
}

#[test]
fn seeded_relink_keeps_program_and_rejects_stale_payloads() {
    use crate::hybrid_fixture::{build_zip, compile_android_plan_bytes};
    let app = |text: &str| {
        compile_android_plan_bytes(&format!("component App:\n  view:\n    text \"{text}\"\n"))
    };
    let grid = r#"component App:
  view:
    view display="grid" width=101 height=18:
      view width=80 height=5
      view width=70 height=5
"#;
    let flex = compile_android_plan_bytes(&grid.replace("grid", "flex"));
    let stage = build_zip(&[(HYBRID_PLAN, &flex, 0)], false);
    let changed = Plan::decode(&compile_android_plan_bytes(grid)).unwrap();
    assert!(check_plan(&stage, &changed, false)
        .unwrap_err()
        .contains("Restage"));
    let bytes = app("Before");
    let before = (HYBRID_PLAN, bytes.as_slice(), 0);
    let after = Plan::decode(&app("After")).unwrap();
    // Both ZIP counts must cover the full directory, including the last entry.
    let mut undercounted = build_zip(&[before, ("classes.dex", b"old", 0)], false);
    let counts = undercounted.len() - 14;
    undercounted[counts..counts + 4].copy_from_slice(&[1, 0, 1, 0]);
    assert_eq!(
        check_plan(&undercounted, &after, false).unwrap_err(),
        INVALID_ZIP
    );
    let clean = build_zip(&[before, (HYBRID_ADMISSION, b"{}", 0)], false);
    check_plan(&clean, &after, false).unwrap();
    assert!(check_plan(&stage, &changed, true).is_err());
    for extra in [
        "classes.dex",
        "lib/arm64-v8a/other.so",
        "assets/app.ibc",
        HYBRID_PLAN,
    ] {
        assert!(check_plan(
            &build_zip(&[before, (extra, b"old", 0)], false),
            &after,
            false
        )
        .is_err());
    }
    let other =
        compile_android_plan_bytes("component App:\n  view:\n    column:\n      text \"After\"\n");
    assert!(check_plan(&clean, &Plan::decode(&other).unwrap(), false).is_err());
}

#[test]
fn seeded_host_pack_selects_complete_dex_or_windows_jars() {
    let tmp = tempfile::tempdir().unwrap();
    let stage = tmp.path();
    assert_eq!(
        crate::check_stage(stage).unwrap_err(),
        "Missing unsigned.apk in the Android host pack."
    );
    fs::create_dir(stage.join("unstripped")).unwrap();
    for name in ["unsigned.apk", crate::STAGED_HOST] {
        fs::write(stage.join(name), b"fixture").unwrap();
    }
    fs::create_dir(stage.join("kotlin")).unwrap();
    if cfg!(windows) {
        assert!(crate::check_stage(stage)
            .unwrap_err()
            .contains("ExactActivity.kt"));
    }
    fs::write(stage.join("kotlin/ExactActivity.kt"), b"fixture").unwrap();
    if !cfg!(windows) {
        assert!(crate::check_stage(stage)
            .unwrap_err()
            .contains("dex/classes.dex"));
    }
    let app = stage.join("app-classes.jar");
    let runtime = stage.join("kotlin-stdlib.jar");
    fs::write(&app, b"classes").unwrap();
    if cfg!(windows) {
        assert!(crate::check_stage(stage)
            .unwrap_err()
            .contains("kotlin-stdlib.jar"));
    }
    fs::write(&runtime, b"runtime").unwrap();
    fs::remove_file(&app).unwrap();
    if cfg!(windows) {
        assert!(crate::check_stage(stage)
            .unwrap_err()
            .contains("app-classes.jar"));
    }
    fs::write(&app, b"classes").unwrap();
    assert_eq!(crate::check_stage(stage).is_ok(), cfg!(windows));
    fs::create_dir(stage.join("dex")).unwrap();
    fs::remove_file(stage.join(crate::STAGED_HOST)).unwrap();
    assert_eq!(
        crate::check_stage(stage).unwrap_err(),
        "Missing dex/classes.dex in the Android host pack."
    );
    fs::write(stage.join(crate::STAGED_HOST), b"fixture").unwrap();
    assert!(crate::check_stage(stage).is_err());
    fs::write(stage.join("dex/classes.dex"), b"prebuilt").unwrap();
    crate::check_stage(stage).unwrap();
    assert!(matches!(
        crate::host_code(stage).unwrap(),
        crate::HostCode::Dex
    ));
    fs::remove_file(&app).unwrap();
    fs::remove_file(&runtime).unwrap();
    crate::check_stage(stage).unwrap();
}

#[cfg(windows)]
#[test]
#[ignore = "requires ANDROID_HOME, JAVA_HOME and Android build tools"]
fn windows_prepares_dex_from_host_jars_in_private_storage() {
    let tmp = tempfile::tempdir().unwrap();
    // The Windows Java launcher can replace characters outside the system code page.
    let home = tmp.path().join("Zoë 東京");
    let stage = home.join("host pack");
    let sdk = Sdk::for_verification(None).unwrap();
    prepare_stage(&sdk, &stage);
    for (jar, class) in [
        ("app-classes.jar", "Activity"),
        ("kotlin-stdlib.jar", "Runtime"),
    ] {
        fs::write(
            stage.join(format!("{class}.java")),
            format!("class {class} {{}}"),
        )
        .unwrap();
        run(
            sdk.command(&sdk.javac)
                .current_dir(&stage)
                .args(["--release", "8"])
                .arg(format!("{class}.java")),
            "javac",
        )
        .unwrap();
        run(
            Command::new(sdk.javac.with_file_name("jar.exe"))
                .current_dir(&stage)
                .args(["cf", jar])
                .arg(format!("{class}.class")),
            "jar",
        )
        .unwrap();
    }
    let assemble_stage = |dir: &Path| {
        fs::copy(stage.join("unsigned.apk"), dir.join("unsigned.apk")).unwrap();
        assemble(&sdk, Some(&stage), &tool_path(dir)?, None, None, 30)
    };
    let scratch = tempfile::tempdir_in(&home).unwrap();
    assert!(assemble_stage(scratch.path()).unwrap());
    let bytes = fs::read(scratch.path().join("payload/classes.dex")).unwrap();
    assert!(bytes.starts_with(b"dex\n"));
    // DEX 039 alone does not distinguish API 29 from higher minimums.
    let marker = bytes
        .split(|&b| b == 0)
        .find_map(|s| {
            let start = s.windows(4).position(|w| w == b"~~D8")?;
            serde_json::from_slice::<serde_json::Value>(&s[start + 4..]).ok()
        })
        .expect("D8 compiler marker");
    assert_eq!(marker["min-api"], 30);
    for name in [b"LActivity;".as_slice(), b"LRuntime;"] {
        assert!(bytes.windows(name.len()).any(|w| w == name));
    }
    let output = home.join("app.apk");
    fs::write(&output, b"last good build").unwrap();
    fs::write(stage.join("app.json"), b"{").unwrap();
    let error = package_hybrid_to(Some(&stage), &stage, &output, None, None).unwrap_err();
    assert!(error.contains("app.json"), "{error}");
    assert_eq!(fs::read(output).unwrap(), b"last good build");
    assert!(!stage.join("dex").exists());
    fs::create_dir(stage.join("dex")).unwrap();
    let incomplete = tempfile::tempdir().unwrap();
    let error = assemble_stage(incomplete.path()).unwrap_err();
    assert!(error.contains("contiguous"), "{error}");
    fs::remove_dir(stage.join("dex")).unwrap();
    // A dangling junction must not select the JARs either.
    let target = stage.join("gone");
    fs::create_dir(&target).unwrap();
    let link = stage.join("dex");
    assert!(Command::new("cmd.exe")
        .current_dir(&stage)
        .args(["/d", "/c", "mklink", "/J", "dex", "gone"])
        .status()
        .unwrap()
        .success());
    fs::remove_dir(target).unwrap();
    assert!(matches!(
        crate::host_code(&stage).unwrap(),
        crate::HostCode::Dex
    ));
    assert!(crate::check_stage(&stage).is_err());
    fs::remove_dir(link).unwrap();
    fs::write(stage.join("app-classes.jar"), b"not a jar").unwrap();
    let other = tempfile::tempdir().unwrap();
    let error = assemble_stage(other.path()).unwrap_err();
    assert!(error.contains("compile Android host DEX"), "{error}");
}

#[test]
fn seeded_kotlin_omissions_match_the_plain_hybrid_builder() {
    let common = include_str!("../../../../hybrid/compile/compile-only.txt");
    let mut previous = "";
    for path in common.lines() {
        assert!(path > previous, "duplicate or out of order: {path}");
        previous = path;
        let stem = path.strip_suffix(".class").unwrap();
        for part in stem.split('/') {
            assert!(
                !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'),
                "{path}"
            );
        }
    }
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path();
    let field = src.join("FieldCommandsStub.kt");
    let list = src.join("ListRevealsStub.kt");
    let placement = src.join("PlacementStub.kt");
    let frame = src.join("ExactFrameHostStub.kt");
    for file in [&field, &list, &placement, &frame] {
        fs::write(file, []).unwrap();
    }
    let staged = Features::default().kotlin_sources(src, src).unwrap();
    assert!(staged.iter().all(|path| path.is_file()));
    let omitted = || compile_only_classes(src).collect::<HashSet<_>>();
    // Read the shell's literal paths even on hosts without a shell. An
    // additional removal must be noticed even if no fixture emits that class.
    let build = concat!(
        include_str!("../../../../hybrid/build.sh"),
        include_str!("../../../../hybrid/host-sources.sh")
    );
    let products = include_str!("../../../../hybrid/host-products.sh");
    let commands = [build, products]
        .join("\n")
        .replace('\r', "")
        .replace("\\\n", " ");
    let conditional: HashSet<_> = commands
        .lines()
        .map(str::trim_start)
        .filter(|line| line.starts_with("rm -f ") || line.starts_with("set -- "))
        .flat_map(str::split_whitespace)
        .filter_map(|arg| {
            let path = arg.trim_matches('"');
            path.strip_prefix("$stage/classes/exact/android/")
                .unwrap_or(path)
                .strip_suffix(".class")
        })
        .collect();
    let expected: HashSet<_> = common
        .lines()
        .map(|path| path.strip_suffix(".class").unwrap())
        .chain(conditional.iter().copied())
        .collect();
    assert_eq!(omitted(), expected);
    #[cfg(unix)]
    for enabled in [false, true] {
        let stage = tempfile::tempdir().unwrap();
        let classes = stage.path().join("classes/exact/android");
        let keep = ["ExactActivity", "TextLanguageKt", "images/ImageSizes"];
        for name in expected.iter().copied().chain(keep) {
            let path = classes.join(format!("{name}.class"));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, []).unwrap();
        }
        let start = build
            .find(r#". "$root/android/hybrid/host-products.sh""#)
            .unwrap();
        let (host, _) = build[start..].split_once("\nif host_dex load;").unwrap();
        let bit = u8::from(enabled);
        let probe = format!(
            r#"root=$1 stage=$2 nv_stage=$2/modules
drawn="" android_jar="" kotlin_stdlib=""
has_frame_tabs=0 has_local_calls=0
has_image_sizes={bit} has_frames={bit} has_placement={bit}
has_field_commands={bit} has_list_reveals={bit} has_native_views={bit}
{host}
compile_kotlin() {{ :; }}
compile_host
unzip -q "$stage/app-classes.jar" -d "$stage/archive"
"#
        );
        let result = Command::new("/bin/sh")
            .args(["-eu", "-c", &probe, "sh"])
            .arg(crate::workspace().unwrap())
            .arg(stage.path())
            .status()
            .unwrap();
        assert!(result.success());
        let classes = stage.path().join("archive/exact/android");
        for name in &expected {
            assert_eq!(
                classes.join(format!("{name}.class")).try_exists().unwrap(),
                enabled && conditional.contains(name),
                "{name}, features enabled = {enabled}"
            );
        }
        for name in keep {
            assert!(classes.join(format!("{name}.class")).is_file(), "{name}");
        }
    }

    fs::remove_file(frame).unwrap();
    assert!(!omitted().contains("ExactFrameHost"));
    fs::remove_file(placement).unwrap();
    let plain = omitted();
    assert!(plain.contains("StatusBarStubKt"));
    assert!(plain.contains("BorderPatternStubKt"));
    assert!(plain.contains("BoxShadowStubKt"));
    assert!(plain.contains("ImageBlurStubKt"));
    assert!(plain.contains("ImageFadeStubKt"));
    assert!(plain.contains("HitSlopStubKt"));
    assert!(plain.contains("PressFeedbackStubKt"));
    assert!(plain.contains("KeyframesStubKt"));
    assert!(plain.contains("HoverLookStubKt"));
    assert!(plain.contains("ContextPressStubKt"));
    assert!(plain.contains("ElementActionsStubKt"));
    assert!(plain.contains("AccessSetsStubKt"));
    assert!(plain.contains("ButtonValueStubKt"));
    assert!(plain.contains("DescriptionStubKt"));
    assert!(!plain.contains("PlacementNative"));
    assert!(!plain.contains("PlacementStub"));
    for file in [field, list] {
        fs::remove_file(&file).unwrap();
        assert!(!omitted().contains("SceneCommandsKt"));
        fs::write(file, []).unwrap();
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires ANDROID_HOME, JAVA_HOME and KOTLIN_HOME"]
fn windows_compiles_selected_kotlin_in_private_storage() {
    let sdk = Sdk::for_verification(None).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let stage = tmp.path().join("source pack");
    prepare_stage(&sdk, &stage);
    let src = stage.join("kotlin");
    fs::create_dir(&src).unwrap();
    let activity = src.join("ExactActivity.kt");
    fs::write(
        &activity,
        "package exact.android\nclass ExactActivity : android.app.Activity()",
    )
    .unwrap();
    fs::write(
        src.join("ImageEventsStub.kt"),
        "package exact.android\nconst val unused = 0",
    )
    .unwrap();
    fs::copy(
        crate::workspace()
            .unwrap()
            .join(android::KOTLIN)
            .join("PressDetailStub.kt"),
        src.join("PressDetailStub.kt"),
    )
    .unwrap();
    fs::write(src.join("Tier2HostStub.kt"), "package exact.android").unwrap();
    fs::write(src.join("Tier2Shaper.kt"), "must not compile").unwrap();
    fs::create_dir(src.join("optional")).unwrap();
    fs::write(src.join("optional/Unused.kt"), "must not compile").unwrap();
    crate::check_stage(&stage).unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let compile = |dir: &Path| {
        fs::copy(stage.join("unsigned.apk"), dir.join("unsigned.apk")).unwrap();
        assemble(&sdk, Some(&stage), &tool_path(dir)?, None, None, 30)
    };
    assert!(compile(scratch.path()).unwrap());
    let dex = scratch.path().join("payload");
    let bytes = fs::read(dex.join("classes.dex")).unwrap();
    let contains = |name: &[u8]| bytes.windows(name.len()).any(|w| w == name);
    assert!(contains(b"Lexact/android/ExactActivity;"));
    assert!(contains(b"Lkotlin/Unit;"));
    assert!(!contains(b"ImageEventsStubKt"));
    assert!(!contains(b"PressDetail"));
    for path in ["classes", "app-classes.jar", "dex"] {
        assert!(!stage.join(path).exists());
    }
    fs::write(stage.join("app-classes.jar"), b"partial").unwrap();
    assert!(crate::check_stage(&stage).is_err());
    fs::remove_file(stage.join("app-classes.jar")).unwrap();
    fs::write(activity, "class {").unwrap();
    let other = tempfile::tempdir().unwrap();
    let error = compile(other.path()).unwrap_err();
    assert!(error.contains("compile Android host Kotlin"), "{error}");
}

#[test]
fn android_relink_refuses_media_and_generated_activity() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let check = |manifest: &str, node: &str, reason: &str| {
        std::fs::write(app.join("app.json"), manifest).unwrap();
        std::fs::write(
            app.join("app.contract"),
            format!("component App:\n  view:\n    {node}\n"),
        )
        .unwrap();
        let err = android::compile(app, Some(app), true).err().unwrap();
        assert!(err.contains(reason), "{err}");
    };
    let hello = r#"{"app":{"id":"com.exact.hello","name":"Hello"}}"#;
    for media in ["video", "audio"] {
        let node = format!("{media} src=\"https://example.com/clip.mp4\"");
        check(hello, &node, "text or images");
    }
    check(
        &hello.replacen('{', r#"{"orientation":"portrait","#, 1),
        r#"text "Hi""#,
        "generated host providers",
    );
}

#[cfg(windows)]
#[test]
fn android_images_keep_nested_paths_and_skip_private_files() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("assets");
    for name in [
        "icons/test.PNG",
        "icons/private.txt",
        ".cache/debug.png",
        ".hidden.jpg",
        "hidden.png",
        "private/photo.jpg",
    ] {
        let path = src.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"current").unwrap();
    }
    for name in ["hidden.png", "private"] {
        assert!(std::process::Command::new("attrib.exe")
            .arg("+H")
            .arg(src.join(name))
            .status()
            .unwrap()
            .success());
    }
    let outside = tmp.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("private.png"), b"secret").unwrap();
    assert!(std::process::Command::new("cmd.exe")
        .current_dir(tmp.path())
        .args(["/d", "/c", "mklink", "/J", r"assets\linked", "outside"])
        .status()
        .unwrap()
        .success());
    if let Err(e) =
        std::os::windows::fs::symlink_file(outside.join("private.png"), src.join("link.png"))
    {
        assert_eq!(e.raw_os_error(), Some(1314), "{e}");
    }
    assert!(src.join("linked/private.png").is_file());
    let mut found = Vec::new();
    for dir in [&src, &src.join("private"), &src.join("linked")] {
        android::visit_images(dir, &mut |file| {
            found.push(file.to_owned());
            Ok(())
        })
        .unwrap();
    }
    assert_eq!(found, [src.join("icons/test.PNG")]);
}

#[test]
fn seeded_source_and_relink_require_exact_nonempty_paths_at_staging() {
    use crate::hybrid_fixture::build_zip;
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    let input = app.join("assets/icons");
    fs::create_dir_all(&input).unwrap();
    let image = input.join("card.png");
    fs::write(&image, b"card").unwrap();
    fs::write(input.join("unused.png"), []).unwrap();
    fs::write(input.join("other.png"), b"unused").unwrap();
    fs::write(input.join(".hidden.png"), b"hidden").unwrap();
    let compile = |name: &str| {
        let body = format!(r#"image "assets/icons/{name}" width=96 height=48 alt="""#);
        let plan = hello_plan(app, &body);
        let pack = build_zip(&[(HYBRID_PLAN, &plan.encode(), 0)], false);
        fs::write(app.join("unsigned.apk"), pack).unwrap();
        plan
    };
    let plan = compile("card.png");
    for pack in [None, Some(app)] {
        android::compile(app, pack, true).unwrap();
    }
    let stage = android::stage(app, app, &plan, &[]).unwrap();
    let output = stage.join("assets/app_assets/icons");
    assert_eq!(fs::read(output.join("card.png")).unwrap(), b"card");
    assert_eq!(fs::read_dir(output).unwrap().count(), 1);
    fs::remove_file(&image).unwrap();
    let next = tempfile::tempdir().unwrap();
    let error = android::stage(app, next.path(), &plan, &[]).unwrap_err();
    assert!(error.contains("assets/icons/card.png"), "{error}");
    fs::write(&image, b"card").unwrap();
    for name in ["unused.png", "missing.png", "CARD.png", ".hidden.png"] {
        compile(name);
        assert!(android::compile(app, Some(app), false).is_ok());
        for pack in [None, Some(app)] {
            let reason = android::compile(app, pack, true).err().unwrap();
            assert!(reason.contains(&format!("assets/icons/{name}")), "{reason}");
        }
    }
}

thread_local! {
    static SIGNING: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn development_key(sdk: &Sdk, key: &Path, days: &str, alias: &str) -> Result<()> {
    SIGNING.with_borrow_mut(|calls| calls.push("keytool"));
    crate::build::development_key(sdk, key, days, alias)
}

pub(super) fn sign_aligned(
    sdk: &Sdk,
    dir: &Path,
    key: &Path,
    alias: Option<&str>,
) -> Result<PathBuf> {
    SIGNING.with_borrow_mut(|calls| calls.push("apksigner"));
    crate::build::sign_aligned(sdk, dir, key, alias)
}

/// Build a development host pack for the app from this checkout.
fn source_pack(app: &Path, pack: &Path) {
    let (mut sdk, _) = crate::hybrid_sdk(true).unwrap();
    if cfg!(unix) {
        sdk.zip = sdk.aapt2.with_file_name("aapt");
    }
    fs::create_dir(pack).unwrap();
    let pack = &tool_path(pack).unwrap();
    let (plan, _, drawings) = android::compile_for(app, None, true, false).unwrap();
    let assets = android::stage(app, pack, &plan, &drawings).unwrap();
    let opts = HybridVerifyOptions {
        app_dir: Some(app.into()),
        host_dev: true,
        ..HybridVerifyOptions::for_host_pack(Some(&plan))
    };
    let expected = resolve_expectations(&opts).unwrap();
    link(&sdk, pack, &expected, &opts, &plan).unwrap();
    run(
        sdk.command(&sdk.zip)
            .current_dir(pack)
            .args(["package", "-u", "-0", "plan", "-0", "exls"])
            .args(["-F", "unsigned.apk"])
            .arg(&assets),
        "store the pack's assets",
    )
    .unwrap();
    let min_sdk = expected.min_sdk;
    let features = Features::for_app(&plan, app).unwrap();
    let jars = prepare_host(&sdk, None, pack, Some(&assets), Some(&features), min_sdk).unwrap();
    fs::create_dir(pack.join("dex")).unwrap();
    run(
        sdk.dex(pack, min_sdk, "dex").args(jars.unwrap()),
        "compile the pack's DEX",
    )
    .unwrap();
    fs::create_dir(pack.join("unstripped")).unwrap();
    fs::rename(pack.join("host.so"), pack.join(crate::STAGED_HOST)).unwrap();
}

#[test]
#[ignore = "requires Android SDK, JDK, Kotlin, pinned Android Rust target and offline Cargo dependencies"]
fn a_stale_host_pack_version_cannot_replace_the_last_signed_apk() {
    let dir = checkout_build_dir();
    let app = dir.path();
    write_app(app, r#"text "Hello world""#);
    let pack = app.join("pack");
    source_pack(app, &pack);
    let output = app.join("signed.apk");
    let local = tempfile::tempdir().unwrap();
    let build = || package_in(Some(&pack), app, &output, None, None, false, local.path());
    build().unwrap();
    let original = fs::read(&output).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"com.exact.hello","name":"Hello","version":"2"}}"#,
    )
    .unwrap();
    let error = build().unwrap_err();
    assert!(error.contains("versionCode"), "{error}");
    assert_eq!(fs::read(output).unwrap(), original);
}

#[test]
#[ignore = "requires Android SDK, JDK, Kotlin, pinned Android Rust target and offline Cargo dependencies"]
fn relinking_hello_requires_restage_when_the_minimum_changes() {
    let tmp = checkout_build_dir();
    let local = tmp.path().join("Local AppData");
    let sdk = Sdk::for_verification(None).unwrap();
    let mut signers = Vec::new();
    let mut stale_calls = Vec::new();
    SIGNING.take();
    for api in [29, 30] {
        let app = tmp.path().join(format!("Hello app {api}"));
        fs::create_dir(&app).unwrap();
        write_app(&app, r#"text "Hello world""#);
        let config = app.join("app.json");
        let default: serde_json::Value =
            serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
        let output = app.join("signed.apk");
        let select = |api: u32| {
            let mut manifest = default.clone();
            if api != 29 {
                manifest["host"]["android"]["minSdkVersion"] = api.into();
            }
            fs::write(&config, manifest.to_string()).unwrap();
        };
        select(api);
        let pack = tmp.path().join(format!("pack {api}"));
        source_pack(&app, &pack);
        crate::check_stage(&pack).unwrap();
        let build = |selected: u32| {
            select(selected);
            let (plan, _, drawings) = android::compile_for(&app, Some(&pack), true, false).unwrap();
            let dir = tempfile::tempdir_in(&app).unwrap();
            let assets = android::stage(&app, dir.path(), &plan, &drawings).unwrap();
            package_in(
                Some(&pack),
                &app,
                &output,
                Some(&plan),
                Some(&assets),
                false,
                &local,
            )
        };
        build(api).unwrap();
        signers.push(test_signer(&sdk, &output).unwrap());
        let expected: &[_] = if api == 29 {
            &["keytool", "apksigner"]
        } else {
            &["apksigner"]
        };
        assert_eq!(SIGNING.take(), expected);
        let original = fs::read(&output).unwrap();
        let changed = if api == 29 { 30 } else { 29 };
        let error = build(changed).unwrap_err();
        stale_calls.extend(SIGNING.take().into_iter().map(|tool| (api, changed, tool)));
        assert!(
            error.contains("Restage") && error.contains(&format!("API {changed}")),
            "{error}"
        );
        assert_eq!(fs::read(&output).unwrap(), original);
    }
    assert_eq!(signers[0], signers[1]);
    assert!(local.join("exact/android/debug.keystore").is_file());
    assert!(stale_calls.is_empty(), "{stale_calls:?}");
}

fn arabic_app(app: &Path) -> Plan {
    fs::create_dir(app.join("strings")).unwrap();
    for lang in ["en", "ar"] {
        fs::write(app.join(format!("strings/{lang}.json")), r#"{"hi":"Hi"}"#).unwrap();
    }
    hello_plan(app, r#"text "Hi""#)
}

#[test]
fn relink_accepts_an_arabic_table_without_providers() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    let plan = arabic_app(app);
    assert!(rtl_locale(&plan));
    let pack = crate::hybrid_fixture::build_zip(&[(HYBRID_PLAN, &plan.encode(), 0)], false);
    fs::write(app.join("unsigned.apk"), pack).unwrap();
    for pack in [None, Some(app)] {
        android::compile(app, pack, true).unwrap();
    }
    let config = app.join("app.json");
    let json = fs::read_to_string(&config).unwrap();
    fs::write(
        config,
        json.replacen('{', r#"{"orientation":"portrait","#, 1),
    )
    .unwrap();
    let reason = android::compile(app, None, true).err().unwrap();
    assert!(reason.contains("generated host providers"), "{reason}");
}

#[test]
#[ignore = "requires the Android SDK and aapt2"]
fn relink_writes_the_arabic_layout_flag() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    let plan = arabic_app(app);
    let opts = HybridVerifyOptions {
        app_dir: Some(app.into()),
        ..HybridVerifyOptions::for_host_pack(Some(&plan))
    };
    let sdk = Sdk::for_verification(None).unwrap();
    link(
        &sdk,
        app,
        &resolve_expectations(&opts).unwrap(),
        &opts,
        &plan,
    )
    .unwrap();
    let tree = run(
        sdk.command(&sdk.aapt2)
            .args(["dump", "xmltree", "--file", "AndroidManifest.xml"])
            .arg(app.join("unsigned.apk")),
        "read linked manifest",
    )
    .unwrap();
    rtl_tree(&tree).unwrap();
    let tools = ApkTools {
        sdk: &sdk,
        workspace: None,
        apk: &app.join("unsigned.apk"),
        scratch: tempfile::tempdir().unwrap(),
    };
    manifest::check_languages(&plan, &tree, true, &tools).unwrap();
}

fn test_signer(sdk: &Sdk, apk: &Path) -> Result<String> {
    let certs = run(
        sdk.command(&sdk.apksigner)
            .args(["verify", "--print-certs"])
            .arg(apk),
        "verify test APK",
    )?;
    game::signer(&certs)
}

#[test]
#[ignore = "requires ANDROID_HOME, JAVA_HOME and Android build tools"]
fn align_hybrid_keeps_one_private_test_key_across_build_folders() {
    let sdk = Sdk::for_verification(None).unwrap();
    let root = tempfile::tempdir().unwrap();
    let mut local = root.path().join("本地 AppData");
    fs::create_dir(&local).unwrap();
    // Volumes without ASCII short names still exercise signing and reuse.
    if tool_path(&local).is_err() {
        local = root.path().join("Local AppData");
    }
    let key = local.join("exact").join("android").join("debug.keystore");
    let build = |name: &str| {
        let dir = root.path().join(name);
        fs::create_dir(&dir).unwrap();
        let plan = hello_plan(&dir, r#"text "Hello""#);
        let opts = HybridVerifyOptions {
            app_dir: Some(dir.clone()),
            ..Default::default()
        };
        link(
            &sdk,
            &dir,
            &resolve_expectations(&opts).unwrap(),
            &opts,
            &plan,
        )
        .unwrap();
        align(&sdk, &dir).unwrap();
        let apk = sign_test_apk(&sdk, &dir, &local)?;
        test_signer(&sdk, &apk)
    };
    let first = build("first checkout").unwrap();
    assert_eq!(first, build("second checkout").unwrap());
    let original = fs::read(&key).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(fs::metadata(&key).unwrap().mode() & 0o777, 0o600);
    }
    let foreign = root.path().join("foreign.p12");
    crate::build::development_key(&sdk, &foreign, "365", "foreign").unwrap();
    for (name, bytes) in [
        ("damaged", vec![0; 16]),
        ("foreign", fs::read(foreign).unwrap()),
    ] {
        fs::write(&key, &bytes).unwrap();
        let error = build(name).unwrap_err();
        assert!(error.contains(&key.display().to_string()), "{error}");
        assert_eq!(fs::read(&key).unwrap(), bytes);
    }

    // Refuse a readable but shared key before starting either signing tool.
    fs::write(&key, &original).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).unwrap();
    }
    #[cfg(windows)]
    assert!(Command::new("icacls.exe")
        .arg(&key)
        .args(["/grant", "*S-1-1-0:R"])
        .status()
        .unwrap()
        .success());
    SIGNING.take();
    let error = build("shared").unwrap_err();
    assert!(error.contains(&key.display().to_string()), "{error}");
    assert!(SIGNING.take().is_empty());
    assert_eq!(fs::read(&key).unwrap(), original);
}

#[test]
fn test_key_keeps_the_first_complete_key_when_builds_overlap() {
    let root = tempfile::tempdir().unwrap();
    let local = root.path();
    let key = local.join("exact/android/debug.keystore");
    let sign = |path: &Path| {
        assert_eq!(fs::read(path).unwrap(), b"first");
        Ok(path.to_owned())
    };
    let kept = with_test_key(
        local,
        |later| {
            fs::write(later, b"later").unwrap();
            assert!(!key.exists());
            with_test_key(
                local,
                |first| {
                    fs::write(first, b"first").unwrap();
                    Ok(())
                },
                sign,
            )?;
            Ok(())
        },
        sign,
    )
    .unwrap();
    assert_eq!(kept, tool_path(&key).unwrap());
    assert_eq!(fs::read_dir(key.parent().unwrap()).unwrap().count(), 1);
}

fn refused_key(local: &Path) -> String {
    with_test_key(
        local,
        |_| panic!("created a key"),
        |_| panic!("signed an APK"),
    )
    .unwrap_err()
}

#[test]
fn test_key_refuses_invalid_paths_before_signing() {
    for local in ["", "relative"] {
        let error = refused_key(Path::new(local));
        assert!(
            error.contains("Set LOCALAPPDATA") && error.contains("absolute"),
            "{error}"
        );
    }
    let root = tempfile::tempdir().unwrap();
    let cache = root.path().join("exact/android");
    let key = cache.join("debug.keystore");
    fs::create_dir_all(&key).unwrap();
    let error = refused_key(root.path());
    assert!(
        error.contains("debug.keystore") && error.contains("regular file"),
        "{error}"
    );
    assert!(key.is_dir());

    let blocked = root.path().join("blocked");
    let cache = blocked.join("exact/android");
    fs::create_dir_all(cache.parent().unwrap()).unwrap();
    fs::write(&cache, b"file").unwrap();
    assert!(refused_key(&blocked).contains("debug.keystore"));
    assert_eq!(fs::read(cache).unwrap(), b"file");
}

#[test]
fn test_key_refuses_links_before_writing_to_their_targets() {
    for component in ["exact", "exact/android", "exact/android/debug.keystore"] {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("elsewhere");
        let link = root.path().join(component);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        fs::create_dir(&target).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &link).unwrap();
        #[cfg(windows)]
        assert!(Command::new("cmd.exe")
            .current_dir(root.path())
            .args(["/d", "/c", "mklink", "/J"])
            .arg(component.replace('/', "\\"))
            .arg("elsewhere")
            .status()
            .unwrap()
            .success());
        let original = fs::read_link(&link).unwrap();
        assert!(refused_key(root.path()).contains("debug.keystore"));
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
        fs::remove_dir(&target).unwrap();
        assert!(refused_key(root.path()).contains("debug.keystore"));
        assert_eq!(fs::read_link(&link).unwrap(), original);
        assert!(!target.exists());
    }
}

#[test]
#[cfg(windows)]
fn test_key_staging_does_not_inherit_the_cache_permissions() {
    let root = tempfile::tempdir().unwrap();
    assert!(Command::new("icacls.exe")
        .arg(root.path())
        .args(["/deny", "*S-1-1-0:(OI)(CI)(WO,WDAC)"])
        .status()
        .unwrap()
        .success());
    with_test_key(
        root.path(),
        |key| {
            let nested = key.parent().unwrap().join("nested");
            fs::create_dir(&nested).unwrap();
            fs::write(nested.join("file"), b"private").unwrap();
            fs::write(key, b"key").unwrap();
            // The single user grant is still inherited until publication.
            assert!(crate::build::key_access::open(key).is_err());
            Ok(())
        },
        |key| {
            assert_eq!(fs::read(key).unwrap(), b"key");
            Ok(key.to_owned())
        },
    )
    .unwrap();
}
