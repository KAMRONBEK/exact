use super::*;

#[test]
fn only_an_accepted_submission_with_an_id_can_be_stapled() {
    accepted(br#"{"status":"Accepted","id":"ticket"}"#).unwrap();
    for reply in [
        r#"{"status":"Invalid","id":"ticket"}"#,
        r#"{"status":"In Progress","id":"ticket"}"#,
        r#"{"status":"Accepted","id":""}"#,
        r#"{"status":"Accepted"}"#,
        "invalid JSON",
    ] {
        assert!(accepted(reply.as_bytes()).is_err(), "{reply}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn stalled_image_process_is_reaped() {
    let dir = tempfile::tempdir().unwrap();
    let result = run_disk_image(
        Command::new("/bin/sleep").arg("60"),
        dir.path(),
        Duration::ZERO,
    );
    assert!(result.unwrap_err().contains("timed out"));
}

#[test]
fn seeded_mac_relay_and_declared_helper_are_signed_before_their_app() {
    let dir = tempfile::tempdir().unwrap();
    let helpers = dir.path().join("Contents/Helpers");
    fs::create_dir_all(&helpers).unwrap();
    fs::write(helpers.join("exact-mcp"), "").unwrap();
    let mut signed = Vec::new();
    let speech = helpers.join("speech");
    sign_bundle(dir.path(), "test", Some(&speech), None, None, |cmd, _| {
        let args: Vec<_> = cmd.get_args().map(Path::new).collect();
        if args[0] == Path::new("--force") {
            signed.push(args.last().unwrap().to_path_buf());
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(
        signed,
        [helpers.join("exact-mcp"), speech, dir.path().into()]
    );
}

#[test]
fn seeded_macos_helper_signing_checks_both_signatures_before_publication() {
    let bundle = Path::new("Client.app");
    let helper = bundle.join("Contents/Helpers/speech");
    let mut calls = Vec::new();
    let mut record = |cmd: &mut Command, _: &str| {
        assert_eq!(cmd.get_program(), "/usr/bin/codesign");
        calls.push(
            cmd.get_args()
                .map(|arg| arg.to_str().unwrap().to_owned())
                .collect::<Vec<_>>(),
        );
        Ok(())
    };
    sign_bundle(
        bundle,
        "org.example.client",
        Some(&helper),
        Some("Identity"),
        Some(Path::new("capture.plist")),
        &mut record,
    )
    .unwrap();
    sign_bundle(bundle, "org.example.client", None, None, None, record).unwrap();
    let child = helper.to_str().unwrap();
    let app = bundle.to_str().unwrap();
    for call in &calls[..2] {
        assert_eq!(
            call[..5],
            ["--force", "--sign", "Identity", "--options", "runtime"]
        );
        assert_eq!(call[5], "--timestamp");
    }
    assert_eq!(
        calls[0][6..],
        ["--identifier", "org.example.client.helper", child]
    );
    assert_eq!(calls[1][6..], ["--entitlements", "capture.plist", app]);
    assert_eq!(calls[2], ["--verify", "--deep", "--strict", child]);
    assert_eq!(calls[3], ["--verify", "--deep", "--strict", app]);
    assert_eq!(calls[4], ["--force", "--sign", "-", app]);
    assert_eq!(calls[5], calls[3]);
    assert_eq!(calls.len(), 6);

    for fail in 1..=4 {
        let mut count = 0;
        let result = sign_bundle(
            bundle,
            "org.example.client",
            Some(&helper),
            None,
            None,
            |_, _| {
                count += 1;
                if count == fail {
                    Err("refused".into())
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!(result, Err("refused".into()));
        assert_eq!(count, fail);
    }
}
