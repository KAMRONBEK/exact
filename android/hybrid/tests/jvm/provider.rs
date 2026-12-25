use super::{collect_files, repo_root, run_checked, tools, TempDir};
use std::fs;

/// Runs the test of an installed provider against its framework doubles.
pub fn run(module: &str, provider: &str) {
    let name = provider.to_ascii_lowercase();
    let package = module.replace('-', "_");
    let test = format!("{provider}Test");
    let jdk = tools::Jdk::resolve(&["java"]);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let sdk = tools::android_jar(36, true);
    let root = repo_root();
    let hybrid = root.join("android/hybrid");
    let stage = TempDir(std::env::temp_dir().join(format!("exact-{name}-{}", std::process::id())));
    fs::create_dir(&stage.0).unwrap();
    let mut sources = Vec::new();
    collect_files(
        &hybrid.join("tests/jvm").join(&name),
        "kt",
        None,
        &mut sources,
    );
    if name == "audio" {
        sources.push(hybrid.join("tests/jvm/speech/Context.kt"));
    }
    if name != "speech" {
        sources.push(hybrid.join("tests/jvm/speech/Looper.kt"));
    }
    let jar = stage.0.join("provider.jar");
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(std::env::join_paths([&sdk, &stdlib]).unwrap())
            .arg(hybrid.join("app/src/main/java/exact/android/nativeviews/ExactNativeApi.kt"))
            .arg(root.join(format!(
                "modules/schema/src/local/install/{module}/{provider}.kt"
            )))
            .args(sources)
            .arg("-d")
            .arg(&jar),
        &format!("kotlinc {test}"),
    );
    let output = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(std::env::join_paths([&jar, &stdlib, &sdk]).unwrap())
            .arg(format!("exact.local.{package}.{test}Kt")),
        &format!("java {test}"),
    );
    assert!(output.contains(&format!("{test} passed")), "{output}");
}
