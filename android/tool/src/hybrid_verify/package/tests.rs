use super::*;
use std::process::Command;

#[test]
#[ignore = "requires ANDROID_HOME, JAVA_HOME and Android build tools"]
fn align_hybrid_stores_only_selected_payloads_and_rejects_dex_gaps() {
    let scratch = tempfile::tempdir().unwrap();
    let stage = scratch.path().join("hybrid stage");
    fs::create_dir_all(stage.join("dex")).unwrap();
    fs::create_dir_all(stage.join("unstripped")).unwrap();
    let mut sdk = Sdk::for_verification(None).unwrap();
    if cfg!(unix) {
        sdk.zip = sdk.aapt2.with_file_name("aapt");
    }
    let ndk = sdk.strip.parent().unwrap().parent().unwrap();
    fs::copy(
        ndk.join("sysroot/usr/lib/aarch64-linux-android/libc++_shared.so"),
        stage.join("unstripped/libexact_android.so"),
    )
    .unwrap();
    fs::create_dir_all(stage.join("assets")).unwrap();
    fs::write(stage.join("assets/app.plan"), b"original").unwrap();
    fs::write(
        stage.join("AndroidManifest.xml"),
        r#"<manifest package="com.exact.test"><application/></manifest>"#,
    )
    .unwrap();
    assert!(Command::new(&sdk.aapt2)
        .current_dir(&stage)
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
    assemble(&sdk, &stage, dir.path()).unwrap();
    let apk = dir.path().join("aligned.apk");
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
    let error = package(&sdk, &stage, &stage).unwrap_err();
    assert!(error.contains("app.json"), "{error}");
    assert_eq!(fs::read(&signed).unwrap(), b"last good build");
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
        let error = package(&sdk, &stage, &stage).unwrap_err();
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
    let error = package(&sdk, &stage, &stage).unwrap_err();
    assert!(error.contains("contiguous"), "{error}");
    assert_eq!(fs::read(signed).unwrap(), b"last good build");
    assert_eq!(fs::read(stage.join("unsigned.apk")).unwrap(), original);
}
