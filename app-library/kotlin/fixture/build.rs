use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    println!("cargo::rustc-check-cfg=cfg(exact_kotlin_jvm)");
    println!("cargo::rustc-check-cfg=cfg(exact_kotlin_android)");
    println!("cargo::rerun-if-env-changed=EXACT_JAVA_HOME");
    println!("cargo::rerun-if-env-changed=EXACT_KOTLIN_HOME");
    println!("cargo::rerun-if-env-changed=ANDROID_HOME");

    if cfg!(target_os = "windows") {
        // Windows runs `app.kt` natively through Kotlin/Native (`kotlin_native_net_rules`), not
        // the POSIX `dlopen(libjvm)` JNI fixture.
        return;
    }

    let (Some(java_home), Some(kotlin_home)) =
        (env_path("EXACT_JAVA_HOME"), env_path("EXACT_KOTLIN_HOME"))
    else {
        println!(
            "cargo::warning=exact-library-kotlin-fixture: EXACT_JAVA_HOME and EXACT_KOTLIN_HOME are not both set; building empty crate with no tests"
        );
        return;
    };

    let kotlinc = kotlin_home.join("bin/kotlinc");
    let stdlib_jar = kotlin_home.join("lib/kotlin-stdlib.jar");
    let jni_include = java_home.join("include");
    let jni_platform = if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    };
    let jni_md_include = jni_include.join(jni_platform);
    let jvm_lib_dir = java_home.join("lib/server");

    assert!(
        kotlinc.is_file() && stdlib_jar.is_file(),
        "EXACT_KOTLIN_HOME ({}) is missing bin/kotlinc or lib/kotlin-stdlib.jar",
        kotlin_home.display()
    );
    assert!(
        jni_include.join("jni.h").is_file() && jni_md_include.join("jni_md.h").is_file(),
        "EXACT_JAVA_HOME ({}) is missing JNI headers",
        java_home.display()
    );

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let kotlin_root = manifest_dir.parent().unwrap();
    let abi_include = kotlin_root.parent().unwrap().join("abi/include");
    let common_dir = kotlin_root.join("src/common");
    let jvm_dir = kotlin_root.join("src/jvm");
    let shim_dir = kotlin_root.join("shim");
    let fixture_src = manifest_dir.join("src");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    println!(
        "cargo::rerun-if-changed={}",
        abi_include.join("exact_library.h").display()
    );
    println!(
        "cargo::rerun-if-changed={}",
        shim_dir.join("exact_kotlin_jni.h").display()
    );
    println!(
        "cargo::rerun-if-changed={}",
        shim_dir.join("exact_kotlin_app.c").display()
    );
    println!(
        "cargo::rerun-if-changed={}",
        shim_dir.join("exact_kotlin_jni.c").display()
    );

    let mut sdk_sources = collect_kt(&common_dir);
    sdk_sources.extend(collect_kt(&jvm_dir));
    for src in &sdk_sources {
        println!("cargo::rerun-if-changed={}", src.display());
    }

    let notes_sources = [
        fixture_src.join("Notes.kt"),
        fixture_src.join("NotesJvm.kt"),
    ];
    let test_sources = [
        fixture_src.join("NotesUnsafeBench.kt"),
        fixture_src.join("Careless.kt"),
        fixture_src.join("CarelessJvm.kt"),
        fixture_src.join("Rules.kt"),
    ];
    for src in notes_sources.iter().chain(test_sources.iter()) {
        println!("cargo::rerun-if-changed={}", src.display());
    }

    // 0. Compile tiny compile-only Android handle stubs for `exact.app.PlatformHandles`.
    let stubs_jar = out_dir.join("android-stubs.jar");
    let stubs_src = out_dir.join("android-stubs-src/android/app");
    let stubs_cls = out_dir.join("android-stubs-cls");
    fs::create_dir_all(&stubs_src).unwrap();
    fs::create_dir_all(&stubs_cls).unwrap();
    let app_java = stubs_src.join("Application.java");
    let act_java = stubs_src.join("Activity.java");
    fs::write(
        &app_java,
        "package android.app;\npublic class Application {}\n",
    )
    .unwrap();
    fs::write(
        &act_java,
        "package android.app;\npublic class Activity {}\n",
    )
    .unwrap();
    let mut javac = Command::new(java_home.join("bin/javac"));
    javac
        .args(["--release", "17", "-d"])
        .arg(&stubs_cls)
        .arg(&app_java)
        .arg(&act_java);
    run(javac, "compile Android handle stubs");
    let mut jar = Command::new(java_home.join("bin/jar"));
    jar.args(["cf"])
        .arg(&stubs_jar)
        .arg("-C")
        .arg(&stubs_cls)
        .arg(".");
    run(jar, "archive Android handle stubs");

    // 1. Compile the `exact.app` JVM library.
    let sdk_jar = out_dir.join("exact-app.jar");
    let mut cmd = kotlinc_cmd(&kotlinc, &java_home);
    cmd.args(["-Werror", "-cp"])
        .arg(&stubs_jar)
        .arg("-d")
        .arg(&sdk_jar)
        .args(&sdk_sources);
    run(cmd, "compile exact.app (JVM)");

    // 2. Compile the Notes fixture against `exact-app.jar`.
    let notes_jar = out_dir.join("exact-notes.jar");
    let notes_cp = join_classpath(&[&sdk_jar, &stubs_jar]);
    let mut cmd = kotlinc_cmd(&kotlinc, &java_home);
    cmd.args(["-Werror", "-cp"])
        .arg(&notes_cp)
        .arg("-d")
        .arg(&notes_jar)
        .args(&notes_sources);
    run(cmd, "compile Notes fixture (JVM)");

    // 3. Compile test-only apps (`Careless`, `Waiting`, `TestProbes`, `NotesUnsafeBest`).
    let test_jar = out_dir.join("exact-test-apps.jar");
    let test_cp = join_classpath(&[&sdk_jar, &notes_jar, &stubs_jar]);
    let mut cmd = kotlinc_cmd(&kotlinc, &java_home);
    cmd.args(["-Werror", "-cp"])
        .arg(&test_cp)
        .arg("-d")
        .arg(&test_jar)
        .args(&test_sources);
    run(cmd, "compile Careless & test probes (JVM)");

    // 4. Compile the C11 JNI shim into a static library.
    cc::Build::new()
        .file(shim_dir.join("exact_kotlin_jni.c"))
        .include(&abi_include)
        .include(&shim_dir)
        .include(&jni_include)
        .include(&jni_md_include)
        .std("c11")
        .warnings(true)
        .extra_warnings(true)
        .warnings_into_errors(true)
        .opt_level(2)
        .compile("exact_kotlin_jni");

    println!("cargo::rustc-link-search=native={}", jvm_lib_dir.display());
    println!("cargo::rustc-link-lib=dylib=jvm");
    println!("cargo::rustc-link-arg=-Wl,-rpath,{}", jvm_lib_dir.display());

    let full_cp = join_classpath(&[&sdk_jar, &notes_jar, &test_jar, &stubs_jar, &stdlib_jar]);
    println!("cargo::rustc-env=EXACT_KOTLIN_CLASSPATH={full_cp}");
    println!(
        "cargo::rustc-env=EXACT_KOTLIN_SDK_JAR={}",
        sdk_jar.display()
    );
    println!(
        "cargo::rustc-env=EXACT_KOTLIN_NOTES_JAR={}",
        notes_jar.display()
    );
    println!("cargo::rustc-cfg=exact_kotlin_jvm");

    if env_path("ANDROID_HOME").is_some_and(|sdk| {
        sdk.join("platforms/android-37.0/android.jar").is_file()
            && sdk.join("build-tools/37.0.0/d8").is_file()
            && sdk.join("ndk").is_dir()
    }) {
        println!("cargo::rustc-cfg=exact_kotlin_android");
    }
}

fn env_path(name: &str) -> Option<PathBuf> {
    let val = env::var_os(name)?;
    if val.is_empty() {
        return None;
    }
    Some(PathBuf::from(val))
}

fn collect_kt(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
        .map(|entry| entry.expect("dir entry").path())
        .filter(|path| path.extension().and_then(|s| s.to_str()) == Some("kt"))
        .collect();
    files.sort();
    files
}

fn kotlinc_cmd(kotlinc: &Path, java_home: &Path) -> Command {
    let mut cmd = Command::new(kotlinc);
    cmd.env("JAVA_HOME", java_home);
    cmd
}

fn join_classpath(paths: &[&Path]) -> String {
    let sep = if cfg!(windows) { ";" } else { ":" };
    paths
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(sep)
}

fn run(mut cmd: Command, what: &str) {
    let output = cmd.output().unwrap_or_else(|e| panic!("{what}: {e}"));
    assert!(
        output.status.success(),
        "{what} failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}
