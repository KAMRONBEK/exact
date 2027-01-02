//! Real JVM verification of `LibraryHttp.kt`, `LibraryHttpEngine.kt`, `LibraryTransferService.kt`,
//! and `LibrarySockets.kt` compilation and runtime invariants (200 concurrent requests, connection
//! reuse, no redirect following, write at-most-once on closed keep-alive connections, Idle vs
//! LimitMs vs None timeouts, >16 MiB body, streaming replies + slow-reader backpressure, streaming
//! request bodies, direct file upload & download, >300 response headers, background transfer
//! persistence across relaunch, and NIO WebSockets with 100 concurrent sockets & backpressure).
use super::*;

#[test]
#[ignore = "compiles LibraryHttp.kt, LibraryHttpEngine.kt, LibraryTransferService.kt, LibrarySockets.kt with kotlinc and runs LibraryHttpTest on the JVM"]
fn library_http_pool_verifies_reuse_redirects_writes_and_timeouts() {
    let jdk = tools::Jdk::resolve(&["java"]);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let android_jar = tools::android_jar(36, true);
    let root = repo_root().join("android/hybrid");
    let host = root.join("app/src/main/java/exact/android");
    let nanos = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
    let stage = TempDir(
        std::env::temp_dir().join(format!("exact-library-http-{}-{nanos}", std::process::id())),
    );
    fs::create_dir_all(&stage.0).unwrap();
    let classes = stage.0.join("classes");
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect"])
            .arg("-cp")
            .arg(std::env::join_paths([&stdlib, &android_jar]).unwrap())
            .arg(host.join("appcode/LibraryHttp.kt"))
            .arg(host.join("appcode/LibraryHttpUrlPool.kt"))
            .arg(host.join("appcode/LibraryHttpEngine.kt"))
            .arg(host.join("appcode/LibraryTransferService.kt"))
            .arg(host.join("DataActorStub.kt"))
            .arg(host.join("appcode/LibrarySockets.kt"))
            .arg(host.join("appcode/LibrarySocketsCodec.kt"))
            .arg(root.join("tests/jvm/LibraryHttpTest.kt"))
            .arg("-d")
            .arg(&classes),
        "kotlinc LibraryHttp + LibrarySockets",
    );
    names_no_settings_stub(&classes, "LibraryHttpTest");
    let stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(std::env::join_paths([&classes, &stdlib, &android_jar]).unwrap())
            .arg("exact.android.LibraryHttpTest"),
        "java LibraryHttpTest",
    );
    println!("{stdout}");
    assert!(
        stdout.lines().any(|line| line == "LibraryHttpTest passed"),
        "{stdout}"
    );
}

#[test]
#[ignore = "compiles Android Kotlin HTTP/transfer/socket code with kotlinc and runs failing-first repair tests on the JVM"]
fn library_http_repair_tests_verify_step5b_repairs() {
    let jdk = tools::Jdk::resolve(&["java"]);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let android_jar = tools::android_jar(36, true);
    let root = repo_root().join("android/hybrid");
    let host = root.join("app/src/main/java/exact/android");
    let nanos = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
    let stage = TempDir(std::env::temp_dir().join(format!(
        "exact-library-http-repair-{}-{nanos}",
        std::process::id()
    )));
    fs::create_dir_all(&stage.0).unwrap();
    let jar = stage.0.join("library-http-repair.jar");
    // Substitute the JNI peer only. Both factories and the shared client run as in the APK.
    let actor = stage.0.join("DataActor.kt");
    let source = fs::read_to_string(host.join("ibex/DataActor.kt")).unwrap();
    fs::write(
        &actor,
        source
            .replace("DataActorNative.", "LibraryHttpRepairTest.ActorPeer.")
            .replace(
                "LibrarySocketsNative::",
                "LibraryHttpRepairTest.ActorPeer::",
            ),
    )
    .unwrap();
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect"])
            .arg("-cp")
            .arg(std::env::join_paths([&stdlib, &android_jar]).unwrap())
            .arg(host.join("appcode/LibraryHttp.kt"))
            .arg(host.join("appcode/LibraryHttpUrlPool.kt"))
            .arg(host.join("appcode/LibraryHttpEngine.kt"))
            .arg(host.join("appcode/LibraryTransferService.kt"))
            .arg(actor)
            .arg(host.join("appcode/LibrarySockets.kt"))
            .arg(host.join("appcode/LibrarySocketsCodec.kt"))
            .arg(root.join("tests/jvm/LibraryHttpTest.kt"))
            .arg(root.join("tests/jvm/LibraryHttpRepairTest.kt"))
            .arg("-d")
            .arg(&jar),
        "kotlinc LibraryHttpRepairTest",
    );
    let stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(std::env::join_paths([&jar, &stdlib, &android_jar]).unwrap())
            .arg("exact.android.LibraryHttpRepairTest"),
        "java LibraryHttpRepairTest",
    );
    println!("{stdout}");
    assert!(
        stdout
            .lines()
            .any(|line| line == "LibraryHttpRepairTest passed"),
        "{stdout}"
    );
}

#[test]
#[ignore = "compiles the Android dataActor transport with kotlinc and runs DataActorTest on the JVM"]
fn data_actor_uses_the_admitted_addresses_and_holds_the_pool_during_lookup() {
    let jdk = tools::Jdk::resolve(&["java"]);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let android_jar = tools::android_jar(36, true);
    let root = repo_root().join("android/hybrid");
    let host = root.join("app/src/main/java/exact/android");
    let stage = tempfile::tempdir().unwrap();
    let classes = stage.path().join("classes");
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect"])
            .arg("-cp")
            .arg(std::env::join_paths([&stdlib, &android_jar]).unwrap())
            .arg(host.join("HttpTransport.kt"))
            .arg(host.join("PlatformHttpEngineBackend.kt"))
            .arg(host.join("ibex/AppHttp.kt"))
            .arg(host.join("ibex/AppUploadStub.kt"))
            .arg(host.join("ibex/AppDownloadStub.kt"))
            .arg(host.join("ibex/DataActor.kt"))
            .arg(host.join("appcode/LibraryHttpUnused.kt"))
            .arg(host.join("appcode/LibrarySockets.kt"))
            .arg(host.join("appcode/LibrarySocketsCodec.kt"))
            .arg(root.join("tests/jvm/DataActorTest.kt"))
            .arg("-d")
            .arg(&classes),
        "kotlinc DataActor",
    );
    names_no_settings_stub(&classes, "DataActorTest");
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(std::env::join_paths([&classes, &stdlib, &android_jar]).unwrap())
            .arg("exact.android.DataActorTest"),
        "java DataActorTest",
    );
}
