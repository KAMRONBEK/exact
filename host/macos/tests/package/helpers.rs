//! Executables inside `Contents/Helpers`, signed with their app.
use super::*;

#[test]
#[ignore = "builds a direct release with a nested arm64 executable on macOS"]
fn seeded_macos_release_seals_the_declared_helper() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    fs::write(
        app.join("app.contract"),
        "component App:\n  view:\n    text \"Hello\"\n",
    )
    .unwrap();
    fs::write(
        app.join("app.json"),
        r#"{
        "app":{"id":"org.example.client","name":"Client"},
        "host":{"macos":{"resources":[{"from":"tool","to":"Helpers/speech"}]}}
    }"#,
    )
    .unwrap();
    fs::write(app.join("tool.c"), "int main(void) { return 42; }").unwrap();
    assert!(Command::new("xcrun")
        .current_dir(app)
        .args([
            "clang",
            "-target",
            "arm64-apple-macos14.0",
            "tool.c",
            "-o",
            "tool"
        ])
        .status()
        .unwrap()
        .success());
    let options = release_in(app.join("out"));
    let product = build_app(app, &options).unwrap();
    let helper = product.bundle.join("Contents/Helpers/speech");
    let verify = |file: &Path| {
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(file)
            .output()
            .unwrap()
            .status
            .success()
    };
    assert!(verify(&helper) && verify(&product.bundle));
    assert_eq!(Command::new(&helper).status().unwrap().code(), Some(42));
    fs::write(app.join("tool"), "broken").unwrap();
    assert!(build_app(app, &options).is_err());
    assert!(verify(&product.bundle));
    fs::remove_file(helper).unwrap();
    assert!(!verify(&product.bundle));
}

#[test]
#[ignore = "builds a release app and re-signs its unsigned copy for a disk image"]
fn mcp_relay_is_signed_inside_the_release_and_disk_image() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    for name in ["app.contract", "store.rs"] {
        fs::copy(
            workspace_root().join("host/macos/tests/mail").join(name),
            app.join(name),
        )
        .unwrap();
    }
    fs::write(app.join("app.json"),
        r#"{"app":{"name":"Mail","id":"test.mail"},"host":{"macos":{"store":true,"mcpRelay":true}}}"#,
    ).unwrap();
    let mut options = release_in(workspace_root().join("target/macos-mcp"));
    options.signing_identity = Some("-".into());
    let mut product = build_app(app, &options).unwrap();
    let helper = product.bundle.join("Contents/Helpers/exact-mcp");
    assert!(product.hardened_runtime && helper.is_file());
    let symbols = Command::new("/usr/bin/unzip")
        .arg("-Z1")
        .arg(product.dsym_archive.as_ref().unwrap())
        .output()
        .unwrap();
    let files = String::from_utf8_lossy(&symbols.stdout);
    assert!(
        symbols.status.success() && files.contains("DWARF/exact-mcp"),
        "{files}"
    );
    let unsigned = app.join("Mail.app");
    assert!(Command::new("/usr/bin/ditto")
        .arg(&product.bundle)
        .arg(&unsigned)
        .status()
        .unwrap()
        .success());
    product.bundle = unsigned;
    let helper = product.bundle.join("Contents/Helpers/exact-mcp");
    for path in [&product.bundle, &helper] {
        assert!(Command::new("/usr/bin/codesign")
            .arg("--remove-signature")
            .arg(path)
            .status()
            .unwrap()
            .success());
    }
    product.signed = false;
    product.hardened_runtime = false;
    exact_macos::package::package_dmg(&product, app, Some("-")).unwrap();
}
