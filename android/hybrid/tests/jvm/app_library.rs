//! Real JVM JNI test proving `exact_platform` delivers the real `JavaVM *` and a global
//! reference to the app's `ClassLoader` to a compiled library's own native thread (LLP 1279),
//! and that a development app takes the library of the last edit.
use super::*;

#[test]
#[ignore = "loads the selected hybrid JNI library into the desktop JVM"]
fn exact_platform_finds_app_class_from_library_native_thread() {
    let jdk = tools::Jdk::resolve(&["java", "javac"]);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let sdk = tools::android_jar(29, true);
    let lib = std::env::var_os("EXACT_ANDROID_JNI").expect("set EXACT_ANDROID_JNI");
    let root = repo_root();
    let hybrid = root.join("android/hybrid");
    let stage = tempfile::tempdir().unwrap();
    let dir = stage.path();

    // Compile AppOnlySecret into a separate directory NOT on the JVM's system classpath.
    let app_only_src = dir.join("app-only-src/exact/testonly");
    let app_only_classes = dir.join("app-only-classes");
    fs::create_dir_all(&app_only_src).unwrap();
    fs::create_dir_all(&app_only_classes).unwrap();
    fs::write(
        app_only_src.join("AppOnlySecret.java"),
        "package exact.testonly;\npublic class AppOnlySecret { public static String read() { return \"found-via-app-classloader\"; } }\n",
    )
    .unwrap();
    run_checked(
        jdk.command("javac")
            .arg("-d")
            .arg(&app_only_classes)
            .arg(app_only_src.join("AppOnlySecret.java")),
        "javac AppOnlySecret",
    );

    // Compile the C probe library against exact_library.h and the JDK's jni.h.
    let java_home = jdk
        .command("java")
        .get_envs()
        .find_map(|(k, v)| (k == "JAVA_HOME").then_some(v)?.map(PathBuf::from))
        .or_else(|| std::env::var_os("JAVA_HOME").map(PathBuf::from))
        .expect("JAVA_HOME");
    let mut jni_include = java_home.join("include");
    let jni_os_include = jni_include.join(if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    });
    // The Java in Android Studio has no headers. The NDK's jni.h declares the same interface; the
    // other headers beside it would hide the system's.
    if !jni_include.join("jni.h").is_file() {
        let newest = |dir: PathBuf| {
            let folders = fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
            folders.map(|folder| folder.unwrap().path()).max().unwrap()
        };
        let ndk = newest(sdk.ancestors().nth(3).unwrap().join("ndk"));
        let host = newest(ndk.join("toolchains/llvm/prebuilt"));
        jni_include = dir.join("include");
        fs::create_dir(&jni_include).unwrap();
        fs::copy(
            host.join("sysroot/usr/include/jni.h"),
            jni_include.join("jni.h"),
        )
        .unwrap();
    }
    let probe_so = dir.join(if cfg!(target_os = "macos") {
        "libplatform_probe.dylib"
    } else {
        "libplatform_probe.so"
    });
    let mut cc = Command::new("clang");
    if cfg!(target_os = "macos") {
        cc.arg("-dynamiclib");
    } else {
        cc.args(["-shared", "-fPIC"]);
    }
    run_checked(
        cc.arg("-I")
            .arg(root.join("app-library/abi/include"))
            .arg("-I")
            .arg(&jni_include)
            .arg("-I")
            .arg(&jni_os_include)
            .arg(hybrid.join("tests/jvm/app_library/probe.c"))
            .args(["-pthread", "-o"])
            .arg(&probe_so),
        "clang libplatform_probe",
    );

    // Compile AppCodeDev.kt + AppLibraryTest.kt against a minimal Context double with codeCacheDir.
    let context_stub = dir.join("ContextStub.kt");
    fs::write(
        &context_stub,
        r#"package android.content
import java.io.File
open class Context(root: File) {
    val filesDir: File = File(root, "files").apply { mkdirs() }
    val codeCacheDir: File = File(root, "code_cache").apply { mkdirs() }
    val classLoader: ClassLoader get() = javaClass.classLoader
    val applicationContext: Context get() = this
}
"#,
    )
    .unwrap();
    let test_classes = dir.join("classes");
    fs::create_dir_all(&test_classes).unwrap();
    let sources = [
        context_stub,
        hybrid.join("app/src/main/java/exact/android/appcode/AppCodeDev.kt"),
        hybrid.join("app/src/main/java/exact/android/appcode/AppCodeKotlinStub.kt"),
        hybrid.join("app/src/main/java/exact/android/appcode/AppCodeNative.kt"),
        hybrid.join("tests/jvm/url/Native.kt"),
        hybrid.join("tests/jvm/app_library/AppLibraryTest.kt"),
    ];
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(std::env::join_paths([&stdlib, &sdk]).unwrap())
            .args(sources)
            .arg("-d")
            .arg(&test_classes),
        "kotlinc AppLibraryTest",
    );

    let plan_bytes = contract::compile(
        "component App:\n  resource secret = probe() as shape string\n  view:\n    text secret\n",
    )
    .unwrap()
    .encode();
    let plan = dir.join("app.plan");
    fs::write(&plan, plan_bytes).unwrap();

    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(std::env::join_paths([&test_classes, &stdlib]).unwrap())
            .arg("exact.android.AppLibraryTestKt")
            .arg(lib)
            .arg(&probe_so)
            .arg(&plan)
            .arg(&app_only_classes),
        "java AppLibraryTest",
    );
}
