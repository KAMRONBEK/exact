use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn seeded_persist_requires_the_plain_presenter_to_verify_the_package() {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = dir.path();
    let cli = root.join("exact");
    fs::hard_link(env!("CARGO_BIN_EXE_exact"), &cli).unwrap();
    let plain = exact_linux_api::Provider::Plain;
    let presenter = root.join(plain.runner());
    let script = format!(
        r#"#!/bin/sh
case "$1" in
    --protocol) echo '{}' ;;
    --verify) echo 'unsupported settings' >&2; exit 1 ;;
    *) exit 2 ;;
esac
"#,
        plain.protocol()
    );
    fs::write(&presenter, script).unwrap();
    fs::set_permissions(&presenter, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"org.example.counter","name":"Counter"}}"#,
    )
    .unwrap();
    let build = |suffix: &str| {
        let source = format!("component App:\n  state n = 0{suffix}\n  view:\n    text `${{n}}`\n");
        fs::write(root.join("app.contract"), source).unwrap();
        Command::new(&cli)
            .current_dir(root)
            .args(["build", "linux", "--json"])
            .output()
            .unwrap()
    };
    assert!(build("").status.success());
    let refused = build(" persist");
    assert!(!refused.status.success());
    let reply: serde_json::Value = serde_json::from_slice(&refused.stdout).unwrap();
    assert!(
        reply["findings"][0]["message"]
            .as_str()
            .unwrap()
            .contains("unsupported settings"),
        "{reply}"
    );
}
