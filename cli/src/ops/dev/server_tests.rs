use super::*;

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
fn dev_server_recovers_a_large_script_after_a_failed_build() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("regions")).unwrap();
    let size = 32 * 1024 * 1024 + 1;
    let digest = exact_static_web::chunk_api::digest(&vec![0; size]);
    let path = format!("regions/{digest}.js");
    fs::File::create(dir.path().join(&path))
        .unwrap()
        .set_len(size as u64)
        .unwrap();
    let state = ActiveState {
        retained: vec![dir.path().into()],
        error_html: Some("Build failed".into()),
        ..ActiveState::default()
    };
    assert!(matches!(
        resolve_request(&state, &format!("/{path}")),
        Resolved::Inline(200, JAVASCRIPT, body) if body.len() == size
    ));

    // SHA-256 of 256 MiB plus one zero byte, so only the size check rejects it.
    let oversized = "regions/2mzodVFRrNBRldtn684-4PtfQBLnHoIcxXUPMwTq9B4.js";
    fs::File::create(dir.path().join(oversized))
        .unwrap()
        .set_len(256 * 1024 * 1024 + 1)
        .unwrap();
    assert!(matches!(
        resolve_request(&state, &format!("/{oversized}")),
        Resolved::Inline(500, HTML, body) if body == b"Build failed"
    ));
}

#[test]
fn dev_binds_loopback_by_default_and_checks_peers_on_the_wildcard_listener() {
    let private = Ipv4Addr::new(172, 31, 0, 1);
    let link_local = Ipv4Addr::new(169, 254, 1, 2);
    let public = Ipv4Addr::new(172, 32, 0, 1);
    for lan in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let server = DevServer::bind(dir.path().into(), Some(0), lan, false).unwrap();
        let bound = server.bound;
        assert_eq!(bound.ip().is_loopback(), !lan);
        if lan {
            assert!(bound.ip().is_unspecified());
            assert!(accepts_peer(bound, Ipv4Addr::LOCALHOST.into()));
            assert!(accepts_peer(bound, private.into()));
            assert!(accepts_peer(bound, link_local.into()));
            assert!(!accepts_peer(bound, public.into()));
            let other = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let port = other.local_addr().unwrap().port();
            assert!(bind_range(Ipv4Addr::UNSPECIFIED, port, port).is_err());
            assert!(DevServer::bind(dir.path().into(), Some(port), true, false)
                .err()
                .is_some_and(|why| why.contains(&format!("cannot bind {}:{port}", bound.ip()))));
        }
    }
}

#[test]
fn lan_dev_accepts_an_implicit_port_only_for_http_port_80() {
    let ip = Ipv4Addr::new(192, 168, 1, 20);
    let mut bound = SocketAddr::from((Ipv4Addr::UNSPECIFIED, 80));
    assert_eq!(dev_host(bound, &ip.to_string()), Some(ip.into()));
    assert_eq!(origin_host(bound, &format!("http://{ip}")), Some(ip.into()));
    assert_eq!(dev_host(bound, &format!("{ip}:80")), Some(ip.into()));
    assert_eq!(dev_host(bound, &format!("{ip}:81")), None);
    bound.set_port(8765);
    assert_eq!(dev_host(bound, &ip.to_string()), None);
}

fn serve_files(dir: &Path) -> DevServer {
    let server = DevServer::bind(dir.into(), Some(0), false, false).unwrap();
    *server.state.active.lock().unwrap() = Arc::new(ActiveState {
        retained: vec![dir.into()],
        ..ActiveState::default()
    });
    server
}

fn request(server: &DevServer, method: &str, path: &str, headers: &str) -> (u16, String, String) {
    let stream = TcpStream::connect(server.bound).unwrap();
    super::super::dev_tests::http_request(stream, method, path, headers)
}

#[test]
fn a_page_waits_while_silent_connections_take_every_place() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("index.html"), "<body>Milk</body>").unwrap();
    let server = serve_files(dir.path());
    let silent: Vec<_> = (0..MAX_CONNECTIONS)
        .map(|_| TcpStream::connect(server.bound).unwrap())
        .collect();
    let (status, _, page) = request(&server, "GET", "/", "");
    assert_eq!(status, 200, "{page}");
    assert!(page.contains("Milk"), "{page}");
    drop(silent);
}

#[test]
fn dev_server_serves_single_byte_ranges() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("film.mp4"), b"0123456789").unwrap();
    fs::write(dir.path().join("empty"), b"").unwrap();
    let server = serve_files(dir.path());
    let get = |range: &str| request(&server, "GET", "/film.mp4", &format!("rAnGe: {range}\r\n"));
    for (range, span, expected) in [
        ("bytes=0-", "0-9", "0123456789"),
        ("bytes=3-5", "3-5", "345"),
        ("bytes=7-", "7-9", "789"),
        ("bytes=-2", "8-9", "89"),
        ("bytes=-12", "0-9", "0123456789"),
        ("bytes=9-18446744073709551616", "9-9", "9"),
    ] {
        let (status, headers, body) = get(range);
        assert_eq!(status, 206, "{range}");
        assert!(headers.contains("Accept-Ranges: bytes"));
        assert!(headers.contains(&format!("Content-Range: bytes {span}/10")));
        assert!(headers.contains(&format!("Content-Length: {}\r\n", expected.len())));
        assert_eq!(body, expected);
    }
    for range in [
        "bytes=10-",
        "bytes=-0",
        "bytes=4-2",
        "bytes=18446744073709551616-",
    ] {
        let (status, headers, body) = get(range);
        assert_eq!(status, 416, "{range}");
        assert!(headers.contains("Content-Range: bytes */10"));
        assert!(headers.contains("Content-Length: 0\r\n"));
        assert!(body.is_empty());
    }
    let (status, headers, _) = request(&server, "GET", "/empty", "Range: bytes=0-\r\n");
    assert_eq!(status, 416);
    assert!(headers.contains("Content-Range: bytes */0"));
    for range in [
        "unknown=0-2",
        "bytes=+1-3",
        "bytes=-",
        "bytes=0-2,4-6",
        "bytes=0-2\r\nRange: bytes=4-6",
        "bytes=0-2\r\nIf-Range: \"old\"",
    ] {
        let (status, headers, body) = get(range);
        assert_eq!(status, 200, "{range}");
        assert!(!headers.contains("Content-Range:"));
        assert_eq!(body, "0123456789");
    }
    let (status, _, page) = request(&server, "GET", "/missing", "Range: bytes=1-2\r\n");
    assert_eq!(status, 404);
    assert!(page.contains("/__exact_dev/version"));
}

#[test]
fn dev_server_serves_files_over_32_mib() {
    use std::io::{Seek, SeekFrom};
    let dir = tempfile::tempdir().unwrap();
    let mut film = fs::File::create(dir.path().join("film.mp4")).unwrap();
    let offset = 32 * 1024 * 1024;
    film.seek(SeekFrom::Start(offset)).unwrap();
    film.write_all(b"end").unwrap();
    let server = serve_files(dir.path());
    let size = offset + 3;
    let (status, headers, body) = request(&server, "HEAD", "/film.mp4", "Range: bytes=1-2\r\n");
    assert_eq!(status, 200);
    assert!(headers.contains("Accept-Ranges: bytes"));
    assert!(headers.contains(&format!("Content-Length: {size}\r\n")));
    assert!(!headers.contains("Content-Range:"));
    assert!(body.is_empty());
    let (status, headers, body) = request(&server, "GET", "/film.mp4", "Range: bytes=-3\r\n");
    assert_eq!(status, 206);
    assert!(headers.contains(&format!(
        "Content-Range: bytes {offset}-{}/{size}",
        size - 1
    )));
    assert_eq!(body, "end");
}

#[test]
fn dev_server_streams_html_with_reload() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.html");
    let start = format!("<html><body>{}", "€".repeat(4096));
    let end = "</body></html>";
    fs::write(&path, format!("{start}{end}")).unwrap();
    let server = serve_files(dir.path());
    let (status, headers, body) = request(&server, "GET", "/", "Range: bytes=0-5\r\n");
    assert_eq!(status, 200);
    assert!(body.starts_with(&start));
    assert!(body.contains("/__exact_dev/version"));
    assert!(body.ends_with(&format!("</script>{end}")));
    assert!(headers.contains(&format!("Content-Length: {}\r\n", body.len())));
    let added = body.len() - start.len() - end.len();

    let size = 32 * 1024 * 1024 + 1;
    fs::File::create(path).unwrap().set_len(size).unwrap();
    let (status, headers, body) = request(&server, "HEAD", "/", "");
    assert_eq!(status, 200);
    assert!(headers.contains(&format!("Content-Length: {}\r\n", size + added as u64)));
    assert!(body.is_empty());
}

#[test]
fn a_preview_loads_only_in_a_frame_of_the_same_host() {
    let dir = tempfile::tempdir().unwrap();
    let page = format!("<head>{}</head><body></body>", exact_static_web::DEV_ORIGIN);
    fs::write(dir.path().join("index.html"), page).unwrap();
    fs::write(dir.path().join("exact-preview.x.mjs"), "previewPaths").unwrap();
    let mut server = DevServer::bind(dir.path().into(), Some(0), true, false).unwrap();
    let previews = server.serve_previews(dir.path()).unwrap().unwrap();
    assert!(matches!(previews, PreviewOrigin::Port(_)));
    *server.state.active.lock().unwrap() = Arc::new(ActiveState {
        retained: vec![dir.path().into()],
        previews: Some(previews),
        ..ActiveState::default()
    });
    let port = server.preview_port.unwrap();
    assert_ne!(port, server.port());

    let ask = |port: u16, headers: &str| {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        write!(stream, "GET / HTTP/1.1\r\n{headers}\r\n").unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        reply
    };
    let lan = Ipv4Addr::new(192, 168, 1, 20).to_string();
    for host in ["localhost", "127.0.0.1", &lan] {
        let page = ask(
            server.port(),
            &format!("Host: {host}:{}\r\n", server.port()),
        );
        assert!(
            page.contains(&format!("<head>http://{host}:{port}</head>")),
            "{page}"
        );
    }
    for (at, site, dest, status) in [
        (port, "same-site", "iframe", 200),
        (port, "same-origin", "script", 200),
        (port, "same-site", "script", 403),
        (port, "cross-site", "iframe", 403),
        (server.port(), "same-site", "iframe", 403),
    ] {
        let headers =
            format!("Host: 127.0.0.1:{at}\r\nSec-Fetch-Site: {site}\r\nSec-Fetch-Dest: {dest}\r\n");
        let reply = ask(at, &headers);
        assert!(
            reply.starts_with(&format!("HTTP/1.1 {status} ")),
            "{site} {dest}: {reply}"
        );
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
fn an_image_outlives_a_build_that_changed_nothing() {
    let app = tempfile::tempdir().unwrap();
    let write = |path: &str, text: &str| fs::write(app.path().join(path), text).unwrap();
    let view = |text: &str| {
        format!("component App:\n  view:\n    column:\n      image \"assets/a.svg\" alt=\"A\" width=9 height=9\n      text \"{text}\"\n")
    };
    fs::create_dir(app.path().join("assets")).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"com.example.image","name":"Image"}}"#,
    );
    write(
        "assets/a.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9"/>"#,
    );
    write("app.contract", &view("One"));
    let mut server = DevServer::bind(app.path().into(), Some(0), false, false).unwrap();
    let first = server.refresh();
    assert!(first.passed, "{}", first.summary);
    for _ in 0..2 {
        assert_eq!(server.refresh().revision, first.revision);
    }
    write("app.contract", "component App:\n  view:\n    nothing\n");
    assert!(!server.refresh().passed);
    write("app.contract", &view("Two"));
    let edited = server.refresh();
    assert!(edited.passed, "{}", edited.summary);
    // The first site, for a page that still shows it, and the edited one.
    let sites = fs::read_dir(&server.run_root).unwrap().flatten();
    assert_eq!(sites.filter(|entry| entry.path().is_dir()).count(), 2);
}

#[test]
fn a_web_build_counts_the_warnings_that_check_explains() {
    let app = tempfile::tempdir().unwrap();
    let write = |path: &str, text: &str| fs::write(app.path().join(path), text).unwrap();
    let view = |rows: &str| {
        format!("component App:\n  state n = 1\n  view:\n    column:\n      text \"Hands\"\n{rows}")
    };
    let manifest = r#"{"app":{"id":"com.example.count","name":"Count"}}"#;
    write("app.json", manifest);
    let hands = "      text `${n} cards`\n";
    let moves = "      text `${n} moves`\n";
    let said = |outcome: super::BuildOutcome| {
        assert!(outcome.passed, "{}", outcome.summary);
        outcome.warnings
    };
    write("app.contract", &view(&(hands.to_owned() + moves)));
    let mut server = DevServer::bind(app.path().into(), Some(0), false, false).unwrap();
    let two = "warning: run `exact check web` to read 2 compiler warnings";
    let first = server.refresh();
    assert!(first.summary.contains(two), "{}", first.summary);
    assert_eq!(said(first), [two]);
    write("app.contract", &view(hands));
    let one = "warning: run `exact check web` to read 1 compiler warning";
    assert_eq!(said(server.refresh()), [one]);
    write("app.contract", &view(""));
    assert!(said(server.refresh()).is_empty());
}

/// `exact check web` gives a list one warning for all its places, and none for an `outlet`.
#[test]
fn a_web_build_counts_a_list_once_as_check_web_does() {
    let app = tempfile::tempdir().unwrap();
    let source = r#"api demo:
  url "https://example.com"
  source words() -> string[]:
    get "/words"
routes nav:
  home "/" Home
  more "/more" Home
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      outlet
component Home:
  resource list = demo.words()
  derive long = list.filter(word => word.length > 4)
  state shown = true
  action hide:
    shown = false
  view:
    column:
      if shown:
        button "Hide" press=hide
      for word, i in long key=i:
        text word
"#;
    fs::write(app.path().join("app.contract"), source).unwrap();
    let manifest = r#"{"app":{"id":"com.example.words","name":"Words"}}"#;
    fs::write(app.path().join("app.json"), manifest).unwrap();
    let checked = crate::run(&["check".into(), "web".into()], app.path());
    assert_eq!(checked.findings.len(), 1, "{:?}", checked.findings);
    let mut server = DevServer::bind(app.path().into(), Some(0), false, false).unwrap();
    let built = server.refresh();
    assert!(built.passed, "{}", built.summary);
    let one = "warning: run `exact check web` to read 1 compiler warning";
    assert_eq!(built.warnings, [one]);
}

#[test]
fn a_font_outlives_the_removal_of_every_build() {
    let app = tempfile::tempdir().unwrap();
    let write = |text: &str| {
        let source = format!("font \"Inter\" = \"assets/a.ttf\"\ncomponent App:\n  view:\n    text \"{text}\" font-family=\"Inter\"\n");
        fs::write(app.path().join("app.contract"), source).unwrap();
    };
    let font = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../web/tests/fixtures/InterVariable.ttf"
    );
    fs::create_dir(app.path().join("assets")).unwrap();
    fs::copy(font, app.path().join("assets/a.ttf")).unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"com.example.font","name":"Font"}}"#,
    )
    .unwrap();
    write("One");
    let mut server = DevServer::bind(app.path().into(), Some(0), false, false).unwrap();
    let first = server.refresh();
    assert!(first.passed, "{}", first.summary);
    fs::remove_dir_all(app.path().join(".exact")).unwrap();
    write("Two");
    let edited = server.refresh();
    assert!(edited.passed, "{}", edited.summary);
}

#[test]
fn app_rs_edit_updates_wasm_and_compile_error_keeps_running_app() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"dev.exact.appcode.dev","name":"AppCodeDev"}}"#,
    )
    .unwrap();
    fs::write(
        root.join("app.contract"),
        "component App:\n  resource greeting = greeting() as shape string\n  view:\n    text greeting testId=\"greeting\"\n",
    )
    .unwrap();
    let write_rs = |text: &str| {
        let src = format!(
            r#"use exact_app::Error;
#[derive(Default)]
struct Demo;
exact_app::export!(Demo: greeting);
impl Demo {{
    async fn greeting(&self) -> Result<String, Error> {{
        Ok("{text}".into())
    }}
}}
"#
        );
        fs::write(root.join("app.rs"), src).unwrap();
    };
    let wasm_asset = |server: &DevServer| -> String {
        let dir = server
            .state
            .active
            .lock()
            .unwrap()
            .retained
            .last()
            .unwrap()
            .join("assets");
        fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .find(|n| n.ends_with(".wasm"))
            .expect(".wasm asset")
    };

    let current_rev = |server: &DevServer| server.state.active.lock().unwrap().revision.clone();

    write_rs("v1");
    let mut server = DevServer::bind(root.into(), Some(0), false, false).unwrap();
    let first = server.refresh();
    assert!(first.passed, "{}", first.summary);
    let rev1 = current_rev(&server);
    assert_eq!(first.revision, rev1);
    let wasm1 = wasm_asset(&server);
    let (status, head, _) = request(&server, "HEAD", &format!("/assets/{wasm1}"), "");
    assert_eq!(status, 200);
    assert!(head.contains("application/wasm"), "{head}");

    write_rs("v2");
    let second = server.refresh();
    assert!(second.passed, "{}", second.summary);
    let rev2 = current_rev(&server);
    assert_ne!(rev1, rev2);
    let wasm2 = wasm_asset(&server);
    assert_ne!(wasm1, wasm2);

    // A compile error in app.rs leaves the running app untouched (same revision, HTTP 200).
    fs::write(
        root.join("app.rs"),
        "exact_app::export!(Demo: greeting);\nfn broken() { let x: u32 = \"nope\"; }\n",
    )
    .unwrap();
    let failed = server.refresh();
    assert!(!failed.passed, "expected app.rs compile failure");
    assert_eq!(current_rev(&server), rev2);
    let (status, _, html) = request(&server, "GET", "/", "");
    assert_eq!(
        status, 200,
        "running app must remain served on app.rs error"
    );
    assert!(html.contains("greeting"), "{html}");
    let (wstatus, _, _) = request(&server, "HEAD", &format!("/assets/{wasm2}"), "");
    assert_eq!(wstatus, 200);

    // Fixing app.rs recovers and serves the new .wasm.
    write_rs("v3");
    let third = server.refresh();
    assert!(third.passed, "{}", third.summary);
    let rev3 = current_rev(&server);
    assert_ne!(rev2, rev3);
    let wasm3 = wasm_asset(&server);
    assert_ne!(wasm2, wasm3);

    // So does a wrong name in the export line.
    let source = fs::read_to_string(root.join("app.rs")).unwrap();
    let misspelled = source.replace("Demo: greeting", "Demo: greetng");
    fs::write(root.join("app.rs"), misspelled).unwrap();
    assert!(!server.refresh().passed);
    assert_eq!(current_rev(&server), rev3);

    // Development watches every file that app.rs includes, also after one of them broke the build.
    let other = tempfile::tempdir().unwrap();
    let part = other.path().canonicalize().unwrap().join("part.rs");
    let with_part = format!("{source}\n#[path = {part:?}]\nmod part;\n");
    fs::write(root.join("app.rs"), with_part).unwrap();
    for (text, passes) in [("", true), ("broken", false), ("", true)] {
        fs::write(&part, text).unwrap();
        let built = server.refresh();
        assert_eq!(built.passed, passes, "{}", built.summary);
        assert!(built.source_paths.contains(&part), "{text:?}");
    }
}

#[test]
fn ios_revisions_serve_immutable_paired_plan_and_bytecode_and_refuse_unknown_revisions() {
    let state = ActiveState {
        revision: "run-2".into(),
        ios_revisions: vec![
            Arc::new(IosRevision {
                revision: "run-1".into(),
                plan: b"EXPL-plan-1".to_vec(),
                sites: b"XST\x01-sites-1".to_vec(),
                ibc: Some(b"IBC0-code-1".to_vec()),
            }),
            Arc::new(IosRevision {
                revision: "run-2".into(),
                plan: b"EXPL-plan-2".to_vec(),
                sites: b"XST\x01-sites-2".to_vec(),
                ibc: Some(b"IBC0-code-2".to_vec()),
            }),
        ],
        ..ActiveState::default()
    };

    // Older revision remains pinned to its own plan and bytecode even after rev 2 publishes.
    let manifest1 = match resolve_request(&state, "/__exact_dev/ios/run-1/manifest.json") {
        Resolved::Inline(200, _, body) => {
            serde_json::from_slice::<serde_json::Value>(&body).unwrap()
        }
        _ => panic!("expected 200 manifest for run-1"),
    };
    assert_eq!(manifest1["revision"], "run-1");
    assert_eq!(manifest1["plan"], "/__exact_dev/ios/run-1/ios.plan");
    assert_eq!(manifest1["sites"], "/__exact_dev/ios/run-1/ios.sites");
    assert!(matches!(
        resolve_request(&state, "/__exact_dev/ios/run-1/ios.sites"),
        Resolved::Inline(200, _, body) if body == b"XST\x01-sites-1"
    ));
    assert_eq!(manifest1["ibc"], "/__exact_dev/ios/run-1/ios.ibc");

    assert!(matches!(
        resolve_request(&state, "/__exact_dev/ios/run-1/ios.plan"),
        Resolved::Inline(200, _, body) if body == b"EXPL-plan-1"
    ));
    assert!(matches!(
        resolve_request(&state, "/__exact_dev/ios/run-1/ios.ibc"),
        Resolved::Inline(200, _, body) if body == b"IBC0-code-1"
    ));
    assert!(matches!(
        resolve_request(&state, "/__exact_dev/ios/run-2/ios.plan"),
        Resolved::Inline(200, _, body) if body == b"EXPL-plan-2"
    ));
    assert!(matches!(
        resolve_request(&state, "/__exact_dev/ios/run-2/ios.ibc"),
        Resolved::Inline(200, _, body) if body == b"IBC0-code-2"
    ));
    assert!(matches!(
        resolve_request(&state, "/__exact_dev/ios/run-99/manifest.json"),
        Resolved::Inline(404, _, _)
    ));
}

#[test]
fn ios_revision_keeps_native_overflow_and_menu_after_a_label_edit() {
    use exact_schema::{NodeType, PropId};

    let app = tempfile::tempdir().unwrap();
    let mut compiler = contract::CompileSession::new();
    for label in ["Before", "After"] {
        let source = format!(
            r#"component App:
  state on = false
  action turn:
    on = !on
  view:
    main:
      column overflow="auto" height=120 testId="feed":
        text "{label}" height=480
      button "Open" popovertarget="details"
      column overflow="auto" role="menu" id="details" popover="auto" max-height=300 testId="menu":
        button "Turn" press=turn popovertarget="details" popovertargetaction="hide"
"#
        );
        fs::write(app.path().join("app.contract"), source).unwrap();
        let revision = compile_ios_revision(&mut compiler, app.path(), label).unwrap();
        let plan = exact_plan::Plan::decode(&revision.plan).unwrap();
        for (id, expected) in [("feed", NodeType::ScrollView), ("menu", NodeType::View)] {
            let node = plan
                .nodes
                .iter()
                .find(|node| exact_core_plan::literal_text(&plan, node, PropId::TestId) == Some(id))
                .unwrap();
            assert_eq!(node.node_type, expected as u8, "{label} {id}");
        }
    }
}

#[test]
fn ios_revision_refuses_a_manifest_that_requires_a_standalone_host() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.contract"),
        "component App:\n  view:\n    text \"Hello\"\n",
    )
    .unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"org.exact.health","name":"Health"},
            "host":{"ios":{"minimumOS":"18.0"}},"frame_health":{"mode":"core"}}"#,
    )
    .unwrap();
    assert!(
        compile_ios_revision(&mut contract::CompileSession::new(), app.path(), "health").is_none()
    );
}

#[test]
fn ios_revision_matches_the_ordinary_plan_and_sites() {
    for name in ["hello", "apple-text", "apple-list"] {
        let app = exact_apple_tool::root().join("apps").join(name);
        let entry = app.join("app.contract");
        let contract::PortCompiled::Ordinary(mut plan, map) = contract::CompileSession::new()
            .compile_path_ported_for_target(&entry, "ios")
            .unwrap()
        else {
            panic!("{name} needs an ordinary plan");
        };
        exact_apple_tool::build::admit_ordinary(&mut plan, &map).unwrap();
        let bytes = plan.encode();
        let revision =
            compile_ios_revision(&mut contract::CompileSession::new(), &app, name).unwrap();
        assert!(revision.plan == bytes, "{name} plan");
        assert!(
            revision.sites == map.development_table(&bytes, &app).unwrap(),
            "{name} sites"
        );
    }
}

#[test]
fn compile_ios_revision_pairs_plan_and_bytecode_and_refuses_broken_app_ts() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"com.example.ioslive","name":"IosLive"}}"#,
    )
    .unwrap();
    fs::write(
        root.join("app.contract"),
        "component App:\n  resource loud = shout(\"hi\") as shape string\n  view:\n    text loud\n",
    )
    .unwrap();
    fs::write(
        root.join("app.ts"),
        "export const shout = (word: string): string => word.toUpperCase();\n",
    )
    .unwrap();

    let mut server =
        DevServer::bind_with_ios(root.into(), Some(0), false, false, Some("1")).unwrap();
    let first = server.refresh();
    assert!(first.passed, "{}", first.summary);
    let manifest = |server: &DevServer, revision: &str| {
        request(
            server,
            "GET",
            &format!("/__exact_dev/ios/{revision}/manifest.json"),
            "",
        )
        .0
    };
    finish_ios(&mut server);
    assert_eq!(manifest(&server, &first.revision), 200);
    let latest = |server: &DevServer| {
        server
            .state
            .active
            .lock()
            .unwrap()
            .ios_revisions
            .last()
            .unwrap()
            .clone()
    };
    let ok1 = latest(&server);
    assert_eq!(ok1.revision, first.revision);
    assert!(ok1.plan.starts_with(b"EXPL"));
    assert!(ok1.sites.starts_with(b"XST\x01"));
    let ibc1 = ok1.ibc.as_ref().expect("expected compiled ios.ibc");
    assert!(ibc1.starts_with(b"IBC0"));

    // Breaking app.ts must not publish a partial plan without bytecode.
    fs::write(
        root.join("app.ts"),
        "export const shout = (word: string): number => word;\n",
    )
    .unwrap();
    assert!(compile_ios_revision(&mut contract::CompileSession::new(), root, "bad").is_none());
    let broken = server.refresh();
    finish_ios(&mut server);
    assert_eq!(manifest(&server, &broken.revision), 404);
    assert_eq!(latest(&server).revision, first.revision);

    // Fixing app.ts publishes a complete third revision with updated bytecode.
    fs::write(
        root.join("app.ts"),
        "export const shout = (word: string): string => word + \"!\";\n",
    )
    .unwrap();
    let third = server.refresh();
    assert!(third.passed, "{}", third.summary);
    assert_eq!(manifest(&server, &first.revision), 200);
    finish_ios(&mut server);
    let ok3 = latest(&server);
    assert_eq!(ok3.revision, third.revision);
    assert!(ok3.plan.starts_with(b"EXPL"));
    let ibc3 = ok3.ibc.as_ref().expect("expected recovered ios.ibc");
    assert!(ibc3.starts_with(b"IBC0"));
    assert_ne!(ibc1, ibc3);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds the resident host and runs app.rs on an isolated simulator"]
fn live_ios_server_keeps_the_installed_rust_library() {
    use super::super::{HumanSimulator, IosRunner};
    use exact_apple_tool::simulator::{pin, Simulator};
    use std::process::Command;

    // Only this launch sees the server address. The parent publishes the edit after the
    // installed app has answered the first call.
    const PHONE: &str = "EXACT_TEST_LIVE_PHONE";
    if let Ok(udid) = std::env::var(PHONE) {
        let mut runner = IosRunner::new(std::env::current_dir().unwrap());
        runner.active_sim = Some(HumanSimulator {
            udid,
            state: "Booted".into(),
            name: "Live reload".into(),
            device_type: pin().device_type.into(),
            runtime: pin().runtime.into(),
        });
        let host = runner.preflight(io::stderr()).unwrap();
        runner.stamp_and_launch(Some(host)).unwrap();
        assert!(runner.listener.is_none());
        assert!(runner.installed.is_some());
        runner.reload(None).unwrap();
        assert_eq!(
            runner.generation, 1,
            "automatic save stamped a second bundle"
        );
        return;
    }

    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let answers = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = answers.local_addr().unwrap();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"org.example.rustlive","name":"Rust Live"}}"#,
    )
    .unwrap();
    let library = r#"use exact_app::Error;
#[derive(Default)]
struct Demo;
exact_app::export!(Demo: echo);
impl Demo {
    async fn echo(&self, word: String) -> Result<String, Error> {
        PROBE
        Ok(word)
    }
}
"#;
    let probe = r#"use std::io::Write;
        std::net::TcpStream::connect("ADDRESS").unwrap().write_all(word.as_bytes()).unwrap();"#;
    let source = root.join("app.rs");
    let installed = library
        .replace("PROBE", probe)
        .replace("ADDRESS", &address.to_string());
    fs::write(&source, installed).unwrap();
    let edit = |word: &str| {
        let page = format!(
            "component App:\n  resource answer = echo(\"{word}\") as shape string\n  view:\n    text answer\n"
        );
        fs::write(root.join("app.contract"), page).unwrap();
    };
    edit("bundled");
    let mut server = DevServer::bind(root.into(), Some(0), false, false).unwrap();
    assert!(
        server
            .state
            .ios_requested
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed)),
        "run with EXACT_DEV_EMIT_IOS=1"
    );
    let name =
        std::env::var("EXACT_TEST_SIMULATOR_NAME").unwrap_or_else(|_| "live-ios-rust".into());
    let device = Simulator::fresh_named(&name).unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--nocapture",
            "--exact",
            thread::current().name().unwrap(),
        ])
        .current_dir(root)
        .env(PHONE, &device.id)
        .env("EXACT_SHOW_SIMULATOR", "0")
        .env("EXACT_IOS_LIVE_SERVER", server.url())
        .status()
        .unwrap();
    assert!(status.success());
    let expect = |word: &str| {
        let mut fds = [PollFd::new(&answers, PollFlags::IN)];
        let wait = rustix::event::Timespec {
            tv_sec: 30,
            tv_nsec: 0,
        };
        let ready = rustix::io::retry_on_intr(|| poll(&mut fds, Some(&wait))).unwrap();
        assert_eq!(ready, 1, "no app.rs call for {word}");
        let (mut stream, _) = answers.accept().unwrap();
        stream.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
        let mut received = String::new();
        stream.read_to_string(&mut received).unwrap();
        assert_eq!(received, word);
    };
    expect("bundled");
    // Web refuses raw sockets. Only the installed library can report the edited word.
    fs::write(source, library.replace("PROBE", "")).unwrap();
    edit("edited");
    let built = server.refresh();
    assert!(built.passed, "{}", built.summary);
    finish_ios(&mut server);
    let path = format!("/__exact_dev/ios/{}/manifest.json", built.revision);
    let (status, _, body) = request(&server, "GET", &path, "");
    assert_eq!(status, 200);
    let manifest: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(manifest.get("ibc"), Some(&serde_json::Value::Null));
    expect("edited");
}

fn finish_ios(server: &mut DevServer) {
    server.advance_ios(true);
    server.wait_ios(&mut InputWatch::new(&server.app));
    server.advance_ios(true);
}

#[test]
fn ios_coalesces_web_saves_and_discards_late_results() {
    let app = tempfile::tempdir().unwrap();
    let mut server =
        DevServer::bind_with_ios(app.path().into(), Some(0), false, false, Some("1")).unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"org.example.edits","name":"Edits"}}"#,
    )
    .unwrap();
    let now = Instant::now();
    let edit = |server: &mut DevServer, label| {
        fs::write(
            app.path().join("app.contract"),
            format!("component App:\n  view:\n    text \"{label}\"\n"),
        )
        .unwrap();
        let built = server.refresh();
        assert!(built.passed, "{}", built.summary);
        server.advance_ios_at(now);
        built.revision
    };
    let mut watch = InputWatch::new(app.path());
    edit(&mut server, "one");
    edit(&mut server, "two");
    edit(&mut server, "three");
    assert_eq!(server.ios.as_ref().unwrap().generation, 1);
    server.wait_ios(&mut watch);
    server.advance_ios_at(now);
    assert_eq!(server.ios.as_ref().unwrap().generation, 3);
    server.wait_ios(&mut watch);
    // The next scan finds a fourth save after collecting the third result.
    let last = edit(&mut server, "four");
    assert_eq!(request(&server, "GET", "/__exact_dev/version", "").2, last);
    assert!(server.state.active.lock().unwrap().ios_revisions.is_empty());
    finish_ios(&mut server);
    let active = server.state.active.lock().unwrap();
    assert_eq!(active.ios_revisions.len(), 1);
    assert_eq!(active.version(true), last);
}

#[test]
fn ios_poll_skips_a_web_build_with_a_broken_ios_import() {
    let app = tempfile::tempdir().unwrap();
    let write = |file: &str, text: &str| fs::write(app.path().join(file), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"org.example.iosimport","name":"Import"}}"#,
    );
    write(
        "app.contract",
        "use Card from \"./card.contract\" by platform\ncomponent App:\n  view:\n    Card()\n",
    );
    let card = "component Card:\n  view:\n    text \"First\"\n";
    write("card.contract", card);
    write("card.ios.contract", card);
    let mut server =
        DevServer::bind_with_ios(app.path().into(), Some(0), false, false, Some("on-demand"))
            .unwrap();
    let version = "/__exact_dev/ios/version";
    let first = server.rebuild();
    assert!(first.passed, "{}", first.summary);
    assert_eq!(request(&server, "HEAD", version, "").0, 200);
    assert_eq!(
        request(&server, "GET", version, "Sec-Fetch-Site: cross-site\r\n").0,
        403
    );
    server.advance_ios(true);
    assert!(server.ios.is_none());
    assert_eq!(
        request(&server, "GET", version, "").2,
        "",
        "web publication waited for iOS"
    );
    finish_ios(&mut server);
    assert_eq!(request(&server, "GET", version, "").2, first.revision);
    write(
        "card.ios.contract",
        "component Card:\n  view:\n    text (\n",
    );
    let second = server.rebuild();
    assert!(second.passed, "{}", second.summary);
    assert_ne!(second.revision, first.revision);
    assert_eq!(
        request(&server, "GET", "/__exact_dev/version", "").2,
        second.revision
    );
    finish_ios(&mut server);
    let manifest = format!("/__exact_dev/ios/{}/manifest.json", second.revision);
    assert_eq!(request(&server, "GET", &manifest, "").0, 404);
    let poll = format!("{version}?{}", first.revision);
    assert_eq!(request(&server, "GET", &poll, "").2, first.revision);
    write("card.ios.contract", &card.replace("First", "Third"));
    let third = server.refresh();
    assert!(third.passed, "{}", third.summary);
    finish_ios(&mut server);
    let repaired = request(&server, "GET", &poll, "").2;
    assert_ne!(repaired, first.revision);
    let manifest = format!("/__exact_dev/ios/{repaired}/manifest.json");
    assert_eq!(request(&server, "GET", &manifest, "").0, 200);
    assert_eq!(third.revision, second.revision);
}

#[test]
fn ios_publication_watches_platform_imports_and_skips_web_only_edits() {
    use super::super::{report_build, InputWatch};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let app = root.join("app");
    fs::create_dir_all(app.join("node_modules/details")).unwrap();
    fs::create_dir_all(root.join("node_modules/suffix")).unwrap();
    let write = |file: &str, text: &str| fs::write(app.join(file), text).unwrap();
    write("../package.json", r#"{"workspaces":["app"]}"#);
    write(
        "app.json",
        r#"{"app":{"id":"org.example.ioswatch","name":"Watch"}}"#,
    );
    write(
        "app.contract",
        "use Card from \"./card.contract\" by platform\ncomponent App:\n  view:\n    Card()\n",
    );
    let card = "component Card:\n  view:\n    text \"First\"\n";
    write("card.contract", card);
    write(
        "card.ios.contract",
        r#"use Detail from "details"
component Card:
  resource word = shout("hi") as shape string
  view:
    column:
      Detail()
      text word
"#,
    );
    write(
        "node_modules/details/package.json",
        r#"{"name":"details","version":"1.0.0","exports":"./detail.contract"}"#,
    );
    let detail = "node_modules/details/detail.contract";
    write(detail, "component Detail:\n  view:\n    text \"First\"\n");
    write("app.ts", "import { suffix } from 'suffix';\nexport const shout = (word: string): string => word + suffix;\n");
    write(
        "../node_modules/suffix/package.json",
        r#"{"name":"suffix","version":"1.0.0","main":"index.ts"}"#,
    );
    let suffix = "../node_modules/suffix/index.ts";
    write(suffix, "export const suffix = '!';\n");

    let mut inputs = InputWatch::new(&app);
    inputs.opens(Some("web"));
    let mut server =
        DevServer::bind_with_ios(app.clone(), Some(0), false, false, Some("1")).unwrap();
    let scan = |manual, inputs: &mut InputWatch, server: &mut DevServer| {
        let admitted = inputs.rebuild(manual, |watch| {
            let outcome = server.refresh();
            assert!(outcome.passed, "{}", outcome.summary);
            report_build(watch, outcome);
        });
        server.advance_ios(admitted);
    };
    scan(true, &mut inputs, &mut server);
    // Save after the compiler has read the new package, before its paths reach the watcher.
    server.wait_ios_after(&mut inputs, |inputs| {
        write(
            detail,
            "component Detail:\n  view:\n    text \"During compilation\"\n",
        );
        inputs.scan_after_timestamp_margin();
    });
    scan(false, &mut inputs, &mut server);
    assert!(server.state.active.lock().unwrap().ios_revisions.is_empty());
    let mut publish = |manual| {
        scan(manual, &mut inputs, &mut server);
        server.wait_ios(&mut inputs);
        scan(false, &mut inputs, &mut server);
        let active = server.state.active.lock().unwrap();
        (active.revision.clone(), active.version(true).to_owned())
    };
    let (web, first) = publish(false);
    assert!(!first.is_empty());
    write("card.contract", &card.replace("First", "Browser"));
    let (edited, second) = publish(false);
    assert_ne!(web, edited);
    assert_eq!(second, first, "web-only edit reloaded iOS");
    write(detail, "component Detail:\n  view:\n    text \"Edited\"\n");
    let (current, third) = publish(false);
    assert_ne!(third, second, "missed iOS-only Contract package");
    assert_eq!(current, edited, "iOS-only edit reloaded the browser");
    write(suffix, "export const suffix = '!!!!';\n");
    assert_ne!(publish(false).1, third, "missed hoisted TypeScript package");
}

/// The release preview splits the routes that the published site does. Seeds: the development
/// build of the same app carries the view, and a view in an `else` is refused with the reason.
#[test]
fn a_release_preview_loads_a_listed_route_apart() {
    let app = tempfile::tempdir().unwrap();
    let write = |path: &str, text: &str| fs::write(app.path().join(path), text).unwrap();
    let rows = |name: &str| -> String {
        (0..14)
            .map(|i| format!("        text \"{name} paragraph {i}\"\n"))
            .collect()
    };
    let view = |admin: &str| {
        format!(
            "routes nav:\n  home \"/\" render=build:\n    admin \"/admin\" render=build\n\
             component App:\n  state n = 0\n  action inc:\n    n = n + 1\n  view:\n    column:\n      \
             link href=path(\"admin\"):\n        text \"Admin\"\n      button press=inc:\n        \
             text `count ${{n}}`\n      if top(nav).name == \"home\":\n{}      {admin}:\n{}",
            rows("HOME-VIEW"),
            rows("ADMIN-VIEW")
        )
    };
    let manifest = |rest: &str| {
        format!(
            r#"{{"app":{{"id":"com.example.listed","name":"Listed"}},"web_routes":{{"separate":["admin"]}}{rest}}}"#
        )
    };
    write("app.json", &manifest(r#","host":{"web":{"offline":true}}"#));
    write("app.contract", &view("if top(nav).name == \"admin\""));
    let mut server = DevServer::bind(app.path().into(), Some(0), false, false).unwrap();
    let get = |server: &DevServer, path: &str| {
        let active = Arc::clone(&server.state.active.lock().unwrap());
        match resolve_request(&active, path) {
            Resolved::Inline(status, _, body) => (status, String::from_utf8(body).unwrap()),
            Resolved::File(status, _, mut file, _, _) => {
                let mut body = String::new();
                file.read_to_string(&mut body).unwrap();
                (status, body)
            }
            Resolved::Redirect { .. } => panic!("{path} redirects"),
        }
    };
    let built = server.refresh();
    assert!(built.passed, "{}", built.summary);
    assert!(get(&server, "/").1.contains("ADMIN-VIEW"));

    server.release = true;
    let built = server.refresh();
    assert!(built.passed, "{}", built.summary);
    let (status, home) = get(&server, "/");
    assert!(status == 200 && home.contains("HOME-VIEW") && !home.contains("ADMIN-VIEW"));
    let regions = server
        .state
        .active
        .lock()
        .unwrap()
        .retained
        .last()
        .unwrap()
        .join("regions");
    let modules: Vec<_> = fs::read_dir(regions)
        .unwrap()
        .map(|file| {
            format!(
                "/regions/{}",
                file.unwrap().file_name().into_string().unwrap()
            )
        })
        .map(|path| get(&server, &path))
        .collect();
    assert!(modules
        .iter()
        .any(|(status, js)| *status == 200 && js.contains("ADMIN-VIEW")));
    // A worker would keep the site at this address after the server stops.
    assert_eq!(get(&server, "/exact-offline.js").0, 404);

    write("app.contract", &view("else"));
    assert!(!server.refresh().passed);
    let (status, page) = get(&server, "/");
    assert!(
        status == 500 && page.contains("does not load separately"),
        "{page}"
    );
}

#[test]
fn only_the_web_takes_a_release_preview() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.contract"),
        "component App:\n  view:\n    text \"Hi\"\n",
    )
    .unwrap();
    for host in ["ios", "macos", "android", "linux", "windows"] {
        let args = ["dev", host, "--release", "--once"].map(String::from);
        let env = crate::run(&args, dir.path());
        assert_eq!(env.findings[0].id, "dev.refused", "{host}");
        assert!(
            exact_diag::render(&env.findings[0]).contains("exact dev web"),
            "{host}"
        );
    }
}

#[test]
fn only_a_word_edit_can_update_the_open_page() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path().canonicalize().unwrap();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"com.example.words","name":"Words"}}"#,
    )
    .unwrap();
    fs::write(
        root.join("app.contract"),
        include_str!("../../../../apps/web-fixture/texts/app.contract"),
    )
    .unwrap();
    let strings = root.join("strings");
    fs::create_dir(&strings).unwrap();
    let en = r#"{"count":"{n} items","add":"Add"}"#;
    let de = r#"{"count":"{n} Dinge","add":"Mehr"}"#;
    fs::write(strings.join("en.json"), en).unwrap();
    fs::write(strings.join("de.json"), de).unwrap();
    let mut server = DevServer::bind(root, Some(0), false, false).unwrap();
    let first = server.refresh();
    assert!(first.passed, "{}", first.summary);
    let mut save = |tag: &str, text: &str| {
        let path = strings.join(format!("{tag}.json"));
        if text.is_empty() {
            fs::remove_file(&path).unwrap();
        } else {
            fs::write(&path, text).unwrap();
        }
        let old = server.state.active.lock().unwrap().revision.clone();
        let outcome = server.publish(false, Some(&path), || false);
        let version = request(
            &server,
            "GET",
            &format!("/__exact_dev/version?{old}&texts"),
            "",
        )
        .2;
        (outcome, version)
    };
    let (updated, version) = save("de", &de.replace("Mehr", "Weiter"));
    assert_eq!(version, format!("{} de", updated.revision));
    for (tag, text, pass) in [
        ("fr", de, true),
        ("fr", "", true),
        ("en", &en.replace("Add", "More"), true),
        ("de", r#"{"count":"{n} Dinge"}"#, true),
        ("de", r#"{"count":"{wrong} Dinge"}"#, false),
        ("de", "{", false),
        ("de", de, true),
    ] {
        let (result, version) = save(tag, text);
        assert_eq!(result.passed, pass, "{}", result.summary);
        assert_eq!(version, result.revision);
    }
}

/// A page keeps its state through a save of a view that it has not loaded (LLP 1243.001 D6).
#[test]
fn a_saved_view_reaches_the_open_pages_without_a_reload() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"test.views","name":"Views"},"web_routes":{"client_shell":true}}"#,
    )
    .unwrap();
    let (mut routes, mut views) = (String::new(), String::new());
    for page in 1..8 {
        routes += &format!("  page{page} \"/page{page}\" render=client\n");
        views += &format!("      if top(nav).name == \"page{page}\":\n        column:\n");
        for row in 0..12 {
            views += &format!("          text `Page {page} row {row} ${{n + {row}}}`\n");
        }
    }
    let source = format!(
        "routes nav:\n  home \"/\" render=client\n{routes}\ncomponent App:\n  state n = 0\n  action visit(url: string):\n    nav = push(nav, url)\n  view:\n    main navigationKey=top(nav).id.toString() navigate=visit:\n      text `Total ${{n}}`\n{views}"
    );
    let save = |text: &str| fs::write(app.join("app.contract"), text).unwrap();
    save(&source);
    let mut server = DevServer::bind(app.clone(), Some(0), false, false).unwrap();
    let ask = |server: &DevServer, revision: &str| {
        let (status, _, body) =
            request(server, "GET", &format!("/__exact_dev/views?{revision}"), "");
        (status == 200).then(|| serde_json::from_str::<serde_json::Value>(&body).unwrap())
    };
    let first = server.rebuild();
    assert!(first.passed, "{}", first.summary);
    let shown = ask(&server, &first.revision).unwrap();

    // Text, and an element that renumbers every later view.
    let edited = source.replace("Page 3 row 1 ", "Page 3 edited ");
    let added = edited.replace(
        "          text `Page 3 row 2 ",
        "          text \"Added\"\n          text `Page 3 row 2 ",
    );
    for text in [&edited, &added] {
        save(text);
        let next = server.refresh();
        let answer = ask(&server, &first.revision).expect("the page takes the view");
        assert_eq!(answer["revision"], next.revision.as_str());
        assert_ne!(answer["paths"]["page3"], shown["paths"]["page3"]);
        assert_eq!(answer["paths"]["page2"], shown["paths"]["page2"]);
    }

    // A start serves the last run's site before it has built, and learns the views from the build.
    let mut active = ActiveState::default();
    {
        let shown = server.state.active.lock().unwrap();
        active.revision.clone_from(&shown.revision);
        active.retained.clone_from(&shown.retained);
    }
    let started = active.revision.clone();
    *server.state.active.lock().unwrap() = Arc::new(active);
    assert_eq!(server.refresh().revision, started);
    save(&edited);
    server.refresh();
    assert!(ask(&server, &started).is_some());

    save(&added.replace("Total ", "Sum "));
    let shared = server.refresh();
    assert_eq!(ask(&server, &first.revision), None);
    let forced = server.rebuild();
    assert_eq!(ask(&server, &shared.revision), None);

    save("component App:");
    assert!(!server.refresh().passed);
    assert_eq!(ask(&server, &forced.revision), None);
    save(&source);
    assert!(server.refresh().passed);
    assert_eq!(ask(&server, &forced.revision), None);
}

/// Seeds: without the check just before publication, `held` sees a new revision. With the
/// translation of an unpublished build, the page keeps the word that was removed.
#[test]
fn seeded_a_newer_save_keeps_the_published_site() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path().canonicalize().unwrap();
    let write = |path: &str, text: &str| fs::write(root.join(path), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"com.example.words","name":"Words"}}"#,
    );
    let source = include_str!("../../../../apps/web-fixture/texts/app.contract");
    let titled = |title: &str| format!("{source}      text \"{title}\"\n");
    write("app.contract", &titled("Zero"));
    fs::create_dir(root.join("strings")).unwrap();
    write("strings/en.json", r#"{"count":"{n} items","add":"Add"}"#);
    write("strings/de.json", r#"{"count":"{n} Dinge","add":"Mehr"}"#);
    let mut inputs = InputWatch::new(&root);
    let mut server = DevServer::bind(root.clone(), Some(0), false, false).unwrap();
    assert!(server.refresh().passed);

    // Save `first`, and `then` while its build runs. Returns the page and what an open page hears.
    let mut save = |first: (&str, &str), then: Option<(&str, &str)>| {
        let old = request(&server, "GET", "/__exact_dev/version?", "").2;
        write(first.0, first.1);
        let mut then = then;
        let mut published = Vec::new();
        inputs.rebuild(false, |inputs| {
            let changed = inputs.changed().unwrap().clone();
            let only = changed.first().filter(|_| changed.len() == 1).cloned();
            let newer = then.take();
            let held = newer.is_some();
            let built = server.publish(false, only.as_deref(), || {
                if let Some((path, text)) = newer {
                    write(path, text);
                }
                inputs.superseded()
            });
            assert_eq!(built.superseded, held, "{}", built.summary);
            let now = request(&server, "GET", "/__exact_dev/version?", "").2;
            assert_eq!(now == old, held);
            if !held {
                published.push(built.passed);
            }
            super::super::report_build(inputs, built);
        });
        assert_eq!(published.len(), 1);
        let heard = request(
            &server,
            "GET",
            &format!("/__exact_dev/version?{old}&texts"),
            "",
        );
        let (status, _, page) = request(&server, "GET", "/", "");
        assert_eq!(status == 200, published[0]);
        (page, heard.2.contains(" de"))
    };

    let (page, _) = save(
        ("app.contract", &titled("First")),
        Some(("app.contract", &titled("Second"))),
    );
    assert!(page.contains("Second") && !page.contains("First"));
    // Good, then broken: the error is shown. Broken, then good: it is not.
    let (page, _) = save(
        ("app.contract", &titled("Third")),
        Some(("app.contract", "component App:\n  view:\n    nonsense\n")),
    );
    assert!(page.contains("nonsense"), "{page}");
    let (page, _) = save(("app.contract", &titled("Fourth")), None);
    assert!(page.contains("Fourth"));
    let (page, _) = save(
        ("app.contract", "component App:\n  view:\n    nonsense\n"),
        Some(("app.contract", &titled("Fifth"))),
    );
    assert!(page.contains("Fifth"));

    let word = |server: &DevServer| request(server, "GET", "/exact-texts/de.json", "").2;
    // The first edit takes a whole build, because a word is gone. The second changes one word of
    // that build, which no page has.
    let (_, in_place) = save(
        ("strings/de.json", r#"{"count":"{n} Dinge"}"#),
        Some(("strings/de.json", r#"{"count":"{n} Sachen"}"#)),
    );
    assert!(!in_place);
    // From the published site, one word is an update in place again.
    let (page, in_place) = save(("strings/de.json", r#"{"count":"{n} Stück"}"#), None);
    assert!(in_place && page.contains("Fifth"));
    let words = word(&server);
    assert!(
        words.contains("Stück") && !words.contains("Mehr"),
        "{words}"
    );
}

/// Seed: if the build after a requested one counts as requested too, its site is published.
#[test]
fn seeded_a_save_during_a_requested_build_is_a_save() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path().canonicalize().unwrap();
    let write = |path: &str, text: &str| fs::write(root.join(path), text).unwrap();
    write("app.json", r#"{"app":{"id":"com.example.r","name":"R"}}"#);
    let save = |title: &str| {
        let text = format!("component App:\n  view:\n    text \"{title}\"\n");
        write("app.contract", &text);
    };
    save("Zero");
    let mut inputs = InputWatch::new(&root);
    let mut server = DevServer::bind(root.clone(), Some(0), false, false).unwrap();
    let first = server.refresh();
    assert!(first.passed, "{}", first.summary);
    let mut revisions = vec![first.revision];
    let mut superseded = Vec::new();
    inputs.rebuild(true, |inputs| {
        if superseded.len() == 1 {
            save("Second");
        }
        let built = server.refresh_inputs(inputs);
        if superseded.is_empty() {
            save("First");
        }
        superseded.push(built.superseded);
        revisions.push(built.revision.clone());
        super::super::report_build(inputs, built);
    });
    assert_eq!(superseded, [false, true, false]);
    assert_ne!(revisions[0], revisions[1], "`r` reloads every page");
    assert_eq!(revisions[1], revisions[2]);
    assert_ne!(revisions[2], revisions[3]);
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
