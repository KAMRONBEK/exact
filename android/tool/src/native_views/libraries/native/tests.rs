use crate::hybrid_fixture::{elf, zip};
use crate::native_views::{
    sdk_tests::{class_file, resource_app, run},
    stage_android_native_views,
};
use sha2::Digest;
use std::fs;
use std::path::Path;

const ENTRY: &str = "jni/arm64-v8a/librender.so";
const OWNER: &str = "android/map.aar";

fn archive(module: &Path, name: &str, natives: &[(&str, &[u8])]) {
    let jar = zip(&[("sdk/Map.class", &class_file("sdk/Map"), 0)], false, None);
    let mut entries = vec![("AndroidManifest.xml", b"<manifest/>".as_slice(), 0)];
    if name == "map.aar" {
        entries.push(("classes.jar", &jar, 0));
    }
    entries.extend(natives.iter().map(|&(name, data)| (name, data, 0)));
    fs::write(module.join(name), zip(&entries, false, None)).unwrap();
}

fn approve(app: &Path, contributions: serde_json::Value) {
    let file = app.join("app.json");
    let mut config: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    config["android"]["contributions"] = contributions;
    fs::write(file, config.to_string()).unwrap();
}

#[test]
fn seeded_only_approved_native_libraries_reach_the_app() {
    let (tmp, plan) = resource_app();
    let app = tmp.path().join("app");
    let [one, two] = ["one", "two"].map(|m| app.join("modules").join(m).join("android"));
    let library = elf(16384);
    let refused = |want: &[&str]| {
        for error in [
            crate::check_manifests(&plan, &app, 29).unwrap_err(),
            stage_android_native_views(&plan, &app, &tmp.path().join("refused")).unwrap_err(),
        ] {
            assert!(want.iter().all(|text| error.contains(text)), "{error}");
        }
    };
    archive(
        &one,
        "map.aar",
        &[
            (ENTRY, &library),
            ("jni/x86_64/librender.so", b"other"),
            ("jni/x86_64/libdebug.so", b"other"),
            ("prefab/modules/render/include/map.hpp", b"header"),
            (
                "prefab/modules/render/libs/android.arm64-v8a/librender.so",
                b"build",
            ),
        ],
    );
    refused(&[
        "local/one -> map.aar!/jni/arm64-v8a/librender.so: missing approval",
        OWNER,
    ]);

    approve(&app, serde_json::json!({OWNER: [ENTRY]}));
    crate::check_manifests(&plan, &app, 29).unwrap();
    let out = tmp.path().join("stage");
    stage_android_native_views(&plan, &app, &out).unwrap();
    assert_eq!(fs::read(out.join("jni/librender.so")).unwrap(), library);
    assert_eq!(fs::read_dir(out.join("jni")).unwrap().count(), 1);
    let receipt = crate::native_views::receipt(&fs::read(out.join("ExactKeep.json")).unwrap());
    let digest = format!("{:x}", sha2::Sha256::digest(&library));
    assert_eq!(
        receipt.unwrap().3,
        [("librender.so".to_owned(), digest)].into()
    );

    // An approval names one archive and one entry.
    approve(
        &app,
        serde_json::json!({OWNER: [ENTRY, "jni/arm64-v8a/libold.so"]}),
    );
    refused(&["android.contributions: no selected library", "libold.so"]);
    approve(&app, serde_json::json!({"android/other.aar": [ENTRY]}));
    refused(&[
        "missing approval",
        "no selected library \"android/other.aar\"",
    ]);

    // Two archives can hold the same file, but not two files of one name.
    let both = serde_json::json!({OWNER: [ENTRY], "android/copy.aar": [ENTRY]});
    approve(&app, both);
    archive(&two, "copy.aar", &[(ENTRY, &library)]);
    crate::check_manifests(&plan, &app, 29).unwrap();
    archive(&two, "copy.aar", &[(ENTRY, b"another version")]);
    refused(&[
        "local/two -> copy.aar!/",
        "differs from local/one -> map.aar!/",
    ]);
    fs::remove_file(two.join("copy.aar")).unwrap();

    approve(&app, serde_json::json!({}));
    archive(
        &one,
        "map.aar",
        &[
            ("jni/x86_64/librender.so", b"other"),
            ("jni/arm64-v8a/librender.so", b""),
        ],
    );
    refused(&["map.aar: no native library for arm64-v8a, only x86_64"]);
    for name in [
        "libexact_android.so",
        "libExact_android.so",
        "render.so",
        "librender.so/x",
    ] {
        archive(
            &one,
            "map.aar",
            &[(&format!("jni/arm64-v8a/{name}"), &library)],
        );
        refused(&[name, "unsupported native library name"]);
    }
}

#[test]
fn seeded_an_approved_library_must_load_on_a_16_kb_device() {
    let (tmp, plan) = resource_app();
    let app = tmp.path().join("app");
    archive(
        &app.join("modules/one/android"),
        "map.aar",
        &[(ENTRY, &elf(4096))],
    );
    approve(&app, serde_json::json!({OWNER: [ENTRY]}));
    let error = stage_android_native_views(&plan, &app, &tmp.path().join("out")).unwrap_err();
    assert!(
        error.contains("local/one -> map.aar!/jni/arm64-v8a/librender.so: PT_LOAD")
            && error.contains("16 KiB alignment"),
        "{error}"
    );
}

/// Native code finds methods and classes by name, in any archive of the app.
#[test]
#[ignore = "requires the Android SDK, aapt2, javac and R8_JAR"]
fn seeded_r8_keeps_what_native_code_finds_by_name() {
    let (tmp, plan) = resource_app();
    let app = tmp.path().join("app");
    let module = app.join("modules/one/android");
    for (path, source) in [
        ("Keep", "package androidx.annotation; public @interface Keep {}"),
        ("Api", "package sdk; public class Api { public static int start() { return new Render().draw(); } }"),
        ("Render", "package sdk; class Render { native int draw(); int unused() { return 1; } }"),
        ("Size", "package sdk; @androidx.annotation.Keep class Size { int width; }"),
        ("Event", "package sdk; class Event { @androidx.annotation.Keep void fire() {} void unused() {} }"),
        ("Idle", "package sdk; class Idle {}"),
    ] {
        fs::write(app.join(format!("{path}.java")), source).unwrap();
    }
    run(
        &app,
        "javac",
        &[
            "--release",
            "8",
            "-d",
            ".",
            "Keep.java",
            "Api.java",
            "Render.java",
            "Size.java",
            "Event.java",
            "Idle.java",
        ],
    );
    let names = [
        "androidx/annotation/Keep",
        "sdk/Api",
        "sdk/Render",
        "sdk/Size",
        "sdk/Event",
        "sdk/Idle",
    ]
    .map(|name| format!("{name}.class"));
    let classes = names
        .each_ref()
        .map(|name| fs::read(app.join(name)).unwrap());
    let mut entries = names
        .iter()
        .zip(&classes)
        .map(|(name, data)| (name.as_str(), data.as_slice(), 0))
        .collect::<Vec<_>>();
    entries.push((
        "META-INF/proguard/api.pro",
        b"-keep class sdk.Api { public static int start(); }",
        0,
    ));
    fs::write(module.join("api.jar"), zip(&entries, false, None)).unwrap();
    archive(&module, "map.aar", &[(ENTRY, &elf(16384))]);
    // The archive with the library has no classes of its own here.
    let aar = zip(
        &[
            ("AndroidManifest.xml", b"<manifest/>", 0),
            (ENTRY, &elf(16384), 0),
        ],
        false,
        None,
    );
    fs::write(module.join("map.aar"), aar).unwrap();
    approve(&app, serde_json::json!({OWNER: [ENTRY]}));
    let out = tmp.path().join("stage");
    stage_android_native_views(&plan, &app, &out).unwrap();
    let android = std::env::var("EXACT_ANDROID_JAR").unwrap();
    let render = include_str!("../../../../../hybrid/consumer_rules.py");
    // The app has no provider Kotlin.
    fs::write(
        tmp.path().join("none.jar"),
        zip(&[("none", b"", 0)], false, None),
    )
    .unwrap();
    let none = "../none.jar";
    run(&out, "python3", &["-I", "-c", render, ".", none, none]);
    let jar = fs::read_dir(&out)
        .unwrap()
        .flatten()
        .map(|f| f.file_name().into_string().unwrap())
        .find(|name| name.ends_with(".jar"))
        .unwrap();
    let r8 = std::env::var("R8_JAR").unwrap();
    run(
        &out,
        "java",
        &[
            "-cp",
            &r8,
            "com.android.tools.r8.R8",
            "--classfile",
            "--release",
            "--lib",
            &android,
            "--pg-conf",
            "consumer.pro",
            "--output",
            "out.jar",
            &jar,
        ],
    );
    let result = fs::read(out.join("out.jar")).unwrap();
    let entries = crate::verify::library_entries(&result).unwrap();
    for (class, method) in [("Render", "draw"), ("Size", "width"), ("Event", "fire")] {
        let mut data = Vec::new();
        entries
            .get(format!("sdk/{class}.class").as_str())
            .unwrap_or_else(|| panic!("{class}"))
            .extract(&mut data)
            .unwrap();
        let has = |name: &str| data.windows(name.len()).any(|w| w == name.as_bytes());
        assert!(has(method) && !has("unused"), "{class}.{method}");
    }
    assert!(!entries.contains_key("sdk/Idle.class"));
}
