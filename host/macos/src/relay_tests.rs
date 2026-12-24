use std::{fs, os::unix::fs::symlink};

#[test]
fn seeded_mac_mcp_relay_requires_a_store_and_an_explicit_boolean() {
    use serde_json::json;
    for id in [".", ".."] {
        let manifest = json!({"app":{"id":id},"host":{"macos":{"store":true,"mcpRelay":true}}});
        let error =
            super::super::MacosAppConfig::parse_json(&manifest.to_string(), "Notes").unwrap_err();
        assert!(
            error.contains("app.id") && error.contains("mcpRelay"),
            "{error}"
        );
    }
    for macos in [
        json!({"mcpRelay":true}),
        json!({"store":true,"mcpRelay":"yes"}),
    ] {
        let manifest = json!({"host":{"macos":macos}});
        let error =
            super::super::MacosAppConfig::parse_json(&manifest.to_string(), "Notes").unwrap_err();
        assert!(error.contains("host.macos.mcpRelay"), "{error}");
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "compiles and signs the MCP relay, then runs it against a socket"]
fn seeded_mcp_relay_waits_for_access_and_drains_the_last_reply() {
    use std::io::{Read, Write};
    use std::os::fd::OwnedFd;
    use std::os::unix::fs::DirBuilderExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    // Leave room for Application Support in sockaddr_un.
    let root = tempfile::tempdir_in("/tmp").unwrap();
    let home = root.path();
    let contents = home.join("Notes.app/Contents");
    fs::create_dir_all(&contents).unwrap();
    let stage = |config: &super::super::MacosAppConfig| {
        super::super::stage_mcp_relay(config, &["swiftc".into()], &contents, home, false).unwrap()
    };
    assert!(stage(&super::super::MacosAppConfig::defaults_for("Notes")).is_none());
    assert!(!contents.join("Helpers").exists());
    let config = super::super::MacosAppConfig::parse_json(
        r#"{"app":{"id":"test.mcp"},"host":{"macos":{"store":true,"mcpRelay":true}}}"#,
        "Notes",
    )
    .unwrap();
    fs::write(
        contents.join("Info.plist"),
        crate::plist::render_info_plist(&config).unwrap(),
    )
    .unwrap();
    let helper = stage(&config).unwrap();
    let executable = contents.join("MacOS/Notes");
    fs::create_dir(contents.join("MacOS")).unwrap();
    fs::copy("/usr/bin/true", executable).unwrap();
    let bundle = home.join("Notes.app");
    crate::package::sign_app(&bundle, &config.bundle_id, None, Some("-"), None).unwrap();
    let signature = Command::new("/usr/bin/codesign")
        .arg("-dvv")
        .arg(&helper)
        .output()
        .unwrap();
    let detail = String::from_utf8_lossy(&signature.stderr);
    assert!(
        signature.status.success() && detail.contains("runtime"),
        "{detail}"
    );
    let link = home.join("notes-mcp");
    symlink(&helper, &link).unwrap();
    let mut command = Command::new(link);
    command.env("CFFIXED_USER_HOME", home).env("PATH", "");
    let missing = command.output().unwrap();
    assert!(!missing.status.success() && missing.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&missing.stderr).contains("Open the app"),
        "{missing:?}"
    );
    let dir = home.join("Library/Application Support/test.mcp/mcp");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .unwrap();
    let listener = UnixListener::bind(dir.join("stdio")).unwrap();
    listener.set_nonblocking(true).unwrap();
    for (grant, read_error) in [(false, false), (true, false), (true, true)] {
        let request = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n";
        let (input, mut client) = UnixStream::pair().unwrap();
        client.write_all(request).unwrap();
        if read_error {
            // The second stdin read will return EAGAIN while the app owes a reply.
            input.set_nonblocking(true).unwrap();
        } else {
            client.shutdown(std::net::Shutdown::Write).unwrap();
        }
        let mut relay = command
            .stdin(OwnedFd::from(input))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut peer = loop {
            match listener.accept() {
                Ok((peer, _)) => break peer,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                {
                    assert!(relay.try_wait().unwrap().is_none());
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(e) => panic!("accept relay: {e}"),
            }
        };
        peer.set_nonblocking(false).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let reply = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\n";
        if grant {
            peer.write_all(b"\n").unwrap();
            let mut received = Vec::new();
            peer.read_to_end(&mut received).unwrap();
            assert_eq!(received, request);
            peer.write_all(reply).unwrap();
        }
        drop(peer);
        let output = relay.wait_with_output().unwrap();
        assert_eq!(output.status.success(), grant, "{output:?}");
        assert_eq!(output.stdout, if grant { reply.as_slice() } else { &[] });
    }
}

#[test]
fn seeded_mcp_relay_is_independent_of_the_dev_host_template() {
    let source = tempfile::tempdir().unwrap();
    let key = || super::super::dev_host_cache_key("14.0", source.path()).unwrap();
    let plain = key();
    fs::write(
        source.path().join("McpRelay.swift"),
        "// separate executable",
    )
    .unwrap();
    assert_eq!(key(), plain);
}
