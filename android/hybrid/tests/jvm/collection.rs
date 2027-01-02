use super::*;

#[test]
#[ignore = "loads the selected hybrid JNI library into the desktop JVM"]
fn opening_records_wakes_each_window() {
    let jdk = tools::Jdk::resolve(&["java"]);
    let android = tools::android_jar(36, false);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let lib = std::env::var_os("EXACT_ANDROID_JNI").expect("set EXACT_ANDROID_JNI");
    let root = repo_root().join("android/hybrid");
    let stage = tempfile::tempdir().unwrap();
    let dir = stage.path();
    let mut sources = vec![
        root.join("app/src/main/java/exact/android/collection/Collection.kt"),
        root.join("app/src/main/java/exact/android/DeliveryStub.kt"),
        root.join("tests/jvm/url/Native.kt"),
    ];
    collect_files(&root.join("tests/jvm/collection"), "kt", None, &mut sources);
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(std::env::join_paths([&android, &stdlib]).unwrap())
            .args(sources)
            .arg("-d")
            .arg(dir),
        "kotlinc CollectionTest",
    );
    fs::write(
        dir.join("app.json"),
        r#"{"app":{"id":"com.example.notes","name":"Notes"}}"#,
    )
    .unwrap();
    let path = dir.join("app.contract");
    fs::copy(
        repo_root().join("contract/corpus/origin-collection.contract"),
        &path,
    )
    .unwrap();
    let app = contract::compile_path_collection_mapped(&path).unwrap();
    fs::write(dir.join("app.plan"), app.plan.plan().encode()).unwrap();
    fs::write(dir.join("app.collection"), app.envelope).unwrap();
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(std::env::join_paths([dir, &android, &stdlib]).unwrap())
            .arg("exact.android.CollectionTestKt")
            .arg(lib)
            .arg(dir),
        "java CollectionTest",
    );
}
