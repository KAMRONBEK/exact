//! The source build needs executable permissions, the Android Rust target and rust-src.

use std::process::{Command, Output};
#[cfg(unix)]
use std::{fs, os::unix::fs::PermissionsExt, path::Path};

#[cfg(unix)]
fn fake_executable(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        path,
        "#!/bin/sh\nprintf 'preflight launched a command\\n'\nexit 82\n",
    )
    .unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn preflight_checks_workspace_pin_and_every_executable_through_metadata() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let sdk = root.join("sdk");
    let platform = sdk.join("platforms/android-36/android.jar");
    fs::create_dir_all(platform.parent().unwrap()).unwrap();
    fs::write(platform, "").unwrap();
    let tools = sdk.join("build-tools/37.0.0");
    let ndk_host = if cfg!(target_os = "macos") {
        "darwin-x86_64"
    } else {
        "linux-x86_64"
    };
    let ndk = sdk.join(format!(
        "ndk/27.1.12297006/toolchains/llvm/prebuilt/{ndk_host}/bin"
    ));
    let java = root.join("jdk");
    let bin = root.join("bin");
    let rustup = root.join("rustup");
    let workspace_pin: toml::Value =
        toml::from_str(include_str!("../../../rust-toolchain.toml")).unwrap();
    let channel = workspace_pin["toolchain"]["channel"].as_str().unwrap();
    let host = if cfg!(target_os = "macos") {
        "apple-darwin"
    } else {
        "unknown-linux-gnu"
    };
    let toolchain = rustup.join(format!(
        "toolchains/{channel}-{}-{host}",
        std::env::consts::ARCH
    ));
    let libstd = toolchain.join("lib/rustlib/aarch64-linux-android/lib/libstd-fixture.rlib");
    fs::create_dir_all(libstd.parent().unwrap()).unwrap();
    fs::write(&libstd, "").unwrap();
    let rust_src = toolchain.join("lib/rustlib/src/rust");
    fs::create_dir_all(&rust_src).unwrap();
    fs::write(
        root.join("rust-toolchain.toml"),
        "[toolchain]\nchannel = 'missing'\n",
    )
    .unwrap();
    let executables = [
        ("aapt2", tools.join("aapt2"), "sdkmanager"),
        ("d8", tools.join("d8"), "sdkmanager"),
        ("zipalign", tools.join("zipalign"), "sdkmanager"),
        ("apksigner", tools.join("apksigner"), "sdkmanager"),
        (
            "clang",
            ndk.join("aarch64-linux-android31-clang"),
            "sdkmanager",
        ),
        ("llvm-strip", ndk.join("llvm-strip"), "sdkmanager"),
        ("llvm-nm", ndk.join("llvm-nm"), "sdkmanager"),
        ("llvm-readelf", ndk.join("llvm-readelf"), "sdkmanager"),
        ("llvm-ar", ndk.join("llvm-ar"), "sdkmanager"),
        ("java", java.join("bin/java"), "JAVA_HOME"),
        ("javac", java.join("bin/javac"), "JAVA_HOME"),
        ("keytool", java.join("bin/keytool"), "JAVA_HOME"),
        ("zip", bin.join("zip"), "PATH"),
        ("cargo", bin.join("cargo"), "PATH"),
        (
            "cargo",
            toolchain.join("bin/cargo"),
            "rustup toolchain install",
        ),
        (
            "rustc",
            toolchain.join("bin/rustc"),
            "rustup toolchain install",
        ),
    ];
    for (_, path, _) in &executables {
        fake_executable(path);
    }
    fake_executable(&bin.join("rustc"));
    fs::write(java.join("release"), "JAVA_VERSION=\"17.0.1\"\n").unwrap();
    let command = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_exact-android-tool"));
        command
            .current_dir(root)
            .env("ANDROID_HOME", &sdk)
            .env("JAVA_HOME", &java)
            .env("RUSTUP_HOME", &rustup)
            .env("RUSTUP_TOOLCHAIN", "missing")
            .env("PATH", &bin);
        command
    };
    let preflight = || command().arg("preflight").output().unwrap();
    let refusal = |result: Output, name: &str, fix: &str| {
        assert!(!result.status.success(), "{name} passed");
        let error = String::from_utf8(result.stderr).unwrap();
        assert!(error.contains(name) && error.contains(fix), "{error}");
    };
    let fix = format!("rustup component add rust-src --toolchain {channel}");
    refusal(preflight(), "rust-src is missing", &fix);
    let library = rust_src.join("library");
    fs::create_dir_all(library.join("std")).unwrap();
    let lock = library.join("Cargo.lock");
    let manifest = library.join("std/Cargo.toml");
    fs::write(&lock, "").unwrap();
    refusal(preflight(), "rust-src is missing", &fix);
    fs::remove_file(&lock).unwrap();
    fs::write(manifest, "").unwrap();
    refusal(preflight(), "rust-src is missing", &fix);
    fs::write(lock, "").unwrap();
    let good = preflight();
    assert!(
        good.status.success(),
        "{}",
        String::from_utf8_lossy(&good.stderr)
    );
    for (name, path, fix) in &executables {
        fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap();
        refusal(preflight(), name, fix);
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::remove_file(&libstd).unwrap();
    refusal(preflight(), "aarch64-linux-android", "rustup target add");
    fs::write(libstd, "").unwrap();
    fs::remove_file(sdk.join("platforms/android-36/android.jar")).unwrap();
    refusal(
        preflight(),
        "Android SDK platform 36 is missing",
        "sdkmanager 'platforms;android-36'",
    );
    fs::write(sdk.join("platforms/android-36/android.jar"), "").unwrap();
    fs::remove_dir_all(&rust_src).unwrap();
    refusal(preflight(), "rust-src is missing", &fix);
    let output = root.join("hello-output");
    refusal(
        command()
            .args(["build", "hello"])
            .arg(&output)
            .output()
            .unwrap(),
        "rust-src is missing",
        &fix,
    );
    assert!(!output.exists());
    fs::create_dir(&rust_src).unwrap();
    fs::write(java.join("release"), "JAVA_VERSION=\"11.0.1\"\n").unwrap();
    refusal(preflight(), "Java JDK 17", "JAVA_HOME");
}

#[test]
fn standalone_verification_ignores_the_build_environment() {
    #[cfg(unix)]
    let invalid = <std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(vec![0xff]);
    #[cfg(windows)]
    let invalid = <std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(&[0xd800]);
    let mut verify = Command::new(env!("CARGO_BIN_EXE_exact-android-tool"));
    verify.env("EXACT_VERSION", invalid).args([
        "verify-hybrid",
        "missing.apk",
        "--package",
        "invalid",
    ]);
    let error = |run: Output| {
        assert!(!run.status.success());
        String::from_utf8(run.stderr).unwrap()
    };
    assert!(error(verify.output().unwrap()).contains("invalid Android package"));
    let result = verify.args(["--app-dir", "."]).output().unwrap();
    assert!(error(result).contains("EXACT_VERSION"));
}

#[cfg(unix)]
#[test]
fn direct_apk_link_uses_manifest_and_ci_versions_but_play_ignores_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.exact.probe","name":"Probe: A & B","version":"2","buildNumber":"2.3"},
            "host":{"android":{"applicationId":"org.exact.play","buildNumber":"23"}}}"#,
    )
    .unwrap();
    std::os::unix::fs::symlink("/bin/echo", app.join("aapt2")).unwrap();
    let script = include_str!("../../hybrid/build.sh");
    let settings =
        &script[script.find("format=apk").unwrap()..script.find("android_recipe()").unwrap()];
    let link = &script[script.rfind("\nset --\n").unwrap()..];
    let link = link.split_once("\n(\n").unwrap().0;
    let probe = format!(
        r#"set -eu
host_tool() {{ shift; "$tool" "$@"; }}
pkg= app_name= app_dir=. stage=. nv_stage=. build_tools=. android_jar=android.jar
{settings}
printf '%s:%s\n' "$pkg" "$app_name"
{link}"#
    );
    let mut command = Command::new("/bin/sh");
    command
        .current_dir(app)
        .args(["-c", &probe])
        .env("tool", env!("CARGO_BIN_EXE_exact-android-tool"))
        .env("play_input", "")
        .env_remove("EXACT_VERSION")
        .env_remove("EXACT_BUILD_NUMBER");
    let flags = |cmd: &mut Command| {
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(
            text.starts_with("org.exact.play:Probe: A & B\nlink "),
            "{text}"
        );
        text
    };
    assert!(flags(&mut command).contains("--version-code 23 --version-name 2"));
    command
        .env("EXACT_VERSION", "3.1")
        .env("EXACT_BUILD_NUMBER", "42");
    assert!(flags(&mut command).contains("--version-code 42 --version-name 3.1"));
    command
        .env("EXACT_VERSION", "bad")
        .env("EXACT_BUILD_NUMBER", "0");
    assert!(!command.output().unwrap().status.success());
    assert!(!flags(command.env("play_input", "play")).contains("--version-"));
}

#[cfg(unix)]
#[test]
fn invalid_apk_destination_stops_before_cargo() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("cargo");
    fake_executable(&file);
    let result = Command::new("sh")
        .arg("../hybrid/build.sh")
        .arg(dir.path())
        .args(["--pkg", "com.exact.test", "--name", "Test", "--out"])
        .arg(file.join("probe.apk"))
        .env(
            "PATH",
            std::env::join_paths([dir.path(), Path::new("/usr/bin"), Path::new("/bin")]).unwrap(),
        )
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert_ne!(result.status.code(), Some(82), "{result:?}");
    assert!(String::from_utf8_lossy(&result.stderr).contains(file.to_str().unwrap()));
}
