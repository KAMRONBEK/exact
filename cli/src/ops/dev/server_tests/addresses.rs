//! The public addresses of a development server and its previews.
use super::*;

#[test]
fn dev_shows_the_preview_refusal_when_it_replaces_a_syntax_error() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"org.example.gallery","name":"Gallery"},"web_previews":{"paths":"dev"}}"#,
    )
    .unwrap();
    let entry = dir.path().join("app.contract");
    fs::write(&entry, "component Broken\n").unwrap();
    let mut server = DevServer::bind(dir.path().into(), Some(0), false, false).unwrap();
    server.preview_origin = Some("https://bad_host.example".into());
    let syntax = server.refresh();
    assert!(!syntax.passed);
    fs::write(
        &entry,
        r#"component App:
  view:
    iframe src="/story" title="Story" sandbox="allow-scripts allow-same-origin"
"#,
    )
    .unwrap();
    let refused = server.refresh();
    assert!(
        !refused.passed && refused.summary.contains("EXACT_DEV_PREVIEW_URL"),
        "{}",
        refused.summary
    );
    let (status, _, body) = request(&server, "GET", "/", "");
    assert_eq!(status, 500);
    assert!(body.contains("bad_host.example"), "{body}");
    assert_ne!(refused.revision, syntax.revision);
    assert!(server.refresh().repeated);
}

#[test]
fn dev_server_reads_public_url_from_environment() {
    const EXPECTED: &str = "EXACT_TEST_EXPECTED_PUBLIC_URL";
    if let Ok(expected) = std::env::var(EXPECTED) {
        let dir = tempfile::tempdir().unwrap();
        let result = DevServer::bind(dir.path().into(), Some(0), false, false);
        if expected.is_empty() {
            assert!(result
                .err()
                .is_some_and(|e| e.contains("EXACT_DEV_PUBLIC_URL")));
        } else {
            assert_eq!(result.unwrap().url(), expected);
        }
        return;
    }

    let check = |value: &std::ffi::OsStr, expected: &str| {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("dev_server_reads_public_url_from_environment")
            .env("EXACT_DEV_PUBLIC_URL", value)
            .env(EXPECTED, expected)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{value:?}: {stdout}"
        );
    };
    check(
        "  https://localhost:8888/  ".as_ref(),
        "https://localhost:8888/",
    );
    check("file:///tmp/index.html".as_ref(), "");
    check("http://my_app.example/".as_ref(), "http://my_app.example/");
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        check(std::ffi::OsStr::from_bytes(b"\xff"), "");
    }
}

#[test]
fn dev_public_url_override_trims_and_falls_back_to_loopback() {
    assert_eq!(
        public_url_for(8444, None).unwrap(),
        "http://127.0.0.1:8444/"
    );
    assert_eq!(
        public_url_for(8444, Some("   ")).unwrap(),
        "http://127.0.0.1:8444/"
    );
    assert_eq!(
        public_url_for(8444, Some("  https://localhost:8888/a b  ")).unwrap(),
        "https://localhost:8888/a%20b"
    );
}

#[test]
fn dev_public_url_refuses_non_web_targets() {
    for value in [
        "--help",
        "file:///tmp/index.html",
        "https://",
        "http://localhost/\npath",
    ] {
        assert!(public_url_for(8444, Some(value))
            .unwrap_err()
            .contains("EXACT_DEV_PUBLIC_URL"));
    }
}

#[test]
fn a_public_preview_origin_differs_from_the_page() {
    let page = "https://gallery.example/";
    assert_eq!(preview_origin_for(page, Some(" ")), Ok(None));
    let origin = preview_origin_for(page, Some(" https://stories.example/ ")).unwrap();
    assert_eq!(origin.as_deref(), Some("https://stories.example"));
    for value in [
        page,
        "https://stories.example/v1",
        "https://stories.example/?theme=dark",
        "https://stories.example/#story",
        "https://name:secret@stories.example/",
        "https://stories.exam\nple/",
        "file:///stories",
        "stories",
    ] {
        let why = preview_origin_for(page, Some(value)).unwrap_err();
        assert!(why.contains("EXACT_DEV_PREVIEW_URL"), "{value}: {why}");
    }
}

#[test]
fn a_gallery_refuses_an_address_that_its_frame_policy_cannot_name() {
    for (host, names) in [
        ("my_app.example", "`_`"),
        ("[::1]", "IPv6"),
        ("[2001:db8::2]", "IPv6"),
    ] {
        let url = format!("http://{host}:8080/");
        for (public, preview, name) in [
            (Some(url.as_str()), None, "EXACT_DEV_PUBLIC_URL"),
            (None, Some(url.as_str()), "EXACT_DEV_PREVIEW_URL"),
        ] {
            let why = origins::check_policy_hosts(public, preview).unwrap_err();
            for part in [host, name, names] {
                assert!(why.contains(part), "{why}");
            }
        }
    }
    let taken = ["http://127.0.0.1:8081/", "https://a-b.example.com/"];
    origins::check_policy_hosts(Some(taken[0]), Some(taken[1])).unwrap();
}
