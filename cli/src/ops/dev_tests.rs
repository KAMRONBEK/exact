use super::*;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};

fn temp_dir(tag: &str) -> PathBuf {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("exact3-dev-{tag}-{}-{now}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_mac_build_removes_the_host_that_it_replaces_and_nothing_else() {
    let cache = tempfile::tempdir().unwrap();
    let place = |name: &str, plan: &str| {
        let bundle = cache.path().join(name);
        fs::create_dir_all(bundle.join("Contents/Resources")).unwrap();
        fs::write(bundle.join("Contents/Resources").join(plan), "").unwrap();
        bundle
    };
    let built = place("Notes.app", "plan.bin");
    let kept = [
        built.clone(),
        place("Other.app", "main.nib"),
        place("ExactDevHost.app.gen-3", "plan.bin"),
    ];
    let replaced = [
        place("ExactDevHost.app", "plan.bin"),
        place("Earlier.app", "origin.plan"),
    ];
    remove_older_hosts(cache.path(), &built);
    assert!(kept.iter().all(|bundle| bundle.is_dir()));
    assert!(replaced.iter().all(|bundle| !bundle.exists()));
}

#[test]
fn dev_products_stay_out_of_gate_inputs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let runner = MacosRunner::new(root.join("apps/hello"));
    assert_eq!(
        runner.cache_dir,
        root.join("target/dev-macos/apps/hello/host")
    );
    let nested = root.join("apps/group/hello");
    assert_ne!(runner.cache_dir, dev_cache(&nested, "dev-macos"));
    let external = Path::new("other/apps/hello");
    assert_eq!(
        dev_cache(external, "dev-web"),
        external.join(".exact/dev-web")
    );
}

pub(super) fn replace_preserving_time(staged: &Path, path: &Path) {
    let before = fs::metadata(path).unwrap();
    let time = before.modified().unwrap();
    assert_eq!(before.len(), fs::metadata(staged).unwrap().len());
    fs::File::options()
        .write(true)
        .open(staged)
        .unwrap()
        .set_modified(time)
        .unwrap();
    fs::rename(staged, path).unwrap();
    assert_eq!(fs::metadata(path).unwrap().modified().unwrap(), time);
}

pub(super) fn http_get(port: u16, path: &str) -> (u16, String, String) {
    http_request(
        TcpStream::connect(("127.0.0.1", port)).unwrap(),
        "GET",
        path,
        "",
    )
}

pub(super) fn http_request(
    mut stream: TcpStream,
    method: &str,
    path: &str,
    headers: &str,
) -> (u16, String, String) {
    let port = stream.peer_addr().unwrap().port();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n{headers}\r\n"
    )
    .unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let status: u16 = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (status, head.to_string(), body.to_string())
}

const SAMPLE_MANIFEST: &str =
    r#"{"name":"Example","app":{"id":"com.exact.example","name":"Example"}}"#;

const SAMPLE_APP: &str = r#"component Example
  view
    text "Hello dev" testId="greeting"
"#;

const ROUTED_APP: &str = r#"routes nav:
  home "/" render=build:
    about "/about" render=build
    item "/items/:id"
  notfound render=build
  redirect "/old/:id" -> item
  redirect "/info" -> about
  redirect "/about/index.html" -> home

component Example:
  view:
    main:
      if top(nav).name == "home":
        text "Home screen"
      elif top(nav).name == "about":
        text "About screen"
      elif top(nav).name == "item":
        text "Item detail"
      else:
        text "Not found"
"#;

#[test]
fn dev_refuses_missing_app_contract() {
    let dir = temp_dir("no-app");
    let env = crate::run(&["dev".into(), "--once".into()], &dir);
    assert_eq!(env.verdict, Verdict::Usage);
    assert_eq!(env.findings[0].id, "dev.no-app");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dev_once_reports_a_contract_error_as_the_error_it_is() {
    let dir = temp_dir("once-error");
    let source = format!("{SAMPLE_APP}    text missing\n");
    fs::write(dir.join("app.contract"), source).unwrap();
    fs::write(dir.join("app.json"), SAMPLE_MANIFEST).unwrap();
    let out = crate::run(&["dev".into(), "--once".into()], &dir);
    assert_eq!(out.verdict, Verdict::Findings);
    let [finding] = out.findings.as_slice() else {
        panic!("{:?}", out.findings)
    };
    assert_eq!(finding.id, "web.input-invalid");
    assert!(finding.message.contains("`missing`"), "{finding:?}");
    assert_eq!(finding.range.as_ref().unwrap().line, 4);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dev_refuses_pick_with_once_or_web() {
    let dir = temp_dir("pick-refused");
    fs::write(dir.join("app.contract"), SAMPLE_APP).unwrap();
    fs::write(dir.join("app.json"), SAMPLE_MANIFEST).unwrap();

    let env_once = crate::run(&["dev".into(), "--once".into(), "--pick".into()], &dir);
    assert_eq!(env_once.verdict, Verdict::Environment);
    assert_eq!(env_once.findings[0].id, "dev.refused");

    let env_web = crate::run(
        &["dev".into(), "web".into(), "--pick".into(), "--once".into()],
        &dir,
    );
    assert_eq!(env_web.verdict, Verdict::Environment);
    assert_eq!(env_web.findings[0].id, "dev.refused");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dev_once_builds_and_returns_valid_envelope() {
    let dir = temp_dir("once");
    fs::write(dir.join("app.contract"), SAMPLE_APP).unwrap();
    fs::write(dir.join("app.json"), SAMPLE_MANIFEST).unwrap();
    let env = crate::run(&["dev".into(), "--once".into()], &dir);
    assert_eq!(env.verdict, Verdict::Pass, "{:#?}", env.findings);
    assert_eq!(env.result["url"], Value::Null);
    assert_eq!(env.result["rebuilds"], json!(1));
    assert_eq!(env.result["interactive"], json!(false));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dev_server_serves_pages_routes_redirects_404_and_reload_script() {
    let dir = temp_dir("routes");
    fs::write(dir.join("app.contract"), ROUTED_APP).unwrap();
    fs::write(dir.join("app.json"), SAMPLE_MANIFEST).unwrap();
    let mut server = DevServer::bind(dir.clone(), Some(0), false, false).unwrap();
    let built = server.rebuild();
    assert!(built.passed, "{}", built.summary);

    let port = server.port();
    let (status, _, version1) = http_get(port, "/__exact_dev/version");
    assert_eq!(status, 200);
    assert_eq!(version1, built.revision);

    let (status, _, root_html) = http_get(port, "/");
    assert_eq!(status, 200);
    assert!(root_html.contains(&format!("/__exact_dev/version?{version1}")));

    let (status, _, item_html) = http_get(port, "/items/42");
    assert_eq!(status, 200);
    assert!(item_html.contains("/__exact_dev/version"));

    for (from, status, to) in [
        ("/%61%62%6F%75%74", 308, "/about"),
        ("/info", 302, "/about"),
        ("/about/index.html", 302, "/"),
        ("/old/red%20bag?q=2", 302, "/items/red%20bag?q=2"),
    ] {
        let (actual, headers, _) = http_get(port, from);
        assert_eq!(actual, status);
        assert!(headers
            .lines()
            .any(|line| line == format!("Location: {to}")));
    }

    let (status, _, not_found_html) = http_get(port, "/does/not/exist");
    assert_eq!(status, 404);
    assert!(not_found_html.contains("/__exact_dev/version"));

    server.shutdown();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dev_server_finishes_development_scripts_across_a_rebuild() {
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join("app.json"), SAMPLE_MANIFEST).unwrap();
    let entry = app.path().join("app.contract");
    let mut server = DevServer::bind(app.path().into(), Some(0), false, false).unwrap();
    let port = server.port();
    let publish = |server: &mut DevServer, suffix: &str| {
        let rows = format!("      text \"Row{suffix}\"\n").repeat(800);
        fs::write(&entry, format!("{ROUTED_APP}{rows}")).unwrap();
        let built = server.rebuild();
        assert!(built.passed, "{}", built.summary);
        let (status, _, html) = http_get(port, "/about");
        assert_eq!(status, 200);
        let paths: Vec<_> = html
            .split(r#" src="/regions/"#)
            .skip(1)
            .map(|s| format!("/regions/{}", s.split_once('"').unwrap().0))
            .collect();
        assert_eq!(paths.len(), 3);
        paths
    };
    let first = publish(&mut server, "");
    let second = publish(&mut server, "s");
    // The first document reaches its script tags after the new routes take effect.
    let read = |path: &str| {
        let (status, headers, script) = http_get(port, path);
        assert_eq!(status, 200);
        assert!(headers.contains("text/javascript"));
        let digest = exact_static_web::chunk_api::digest(script.as_bytes());
        assert_eq!(path, format!("/regions/{digest}.js"));
        script
    };
    assert!(read(&first[0]).contains("exactInspector="));
    assert!(read(&first[1]).contains("r.sessionHost="));
    assert!(read(&first[2]).contains("location.reload()"));

    fs::write(&entry, "component").unwrap();
    assert!(!server.rebuild().passed);
    assert_eq!(http_get(port, "/about").0, 500);
    for path in first.iter().chain(&second) {
        read(path);
    }

    publish(&mut server, " 3");
    assert_eq!(first[2], second[2]);
    for old in &first[..2] {
        assert_eq!(http_get(port, old).0, 404);
    }
    for current in second {
        read(&current);
    }
}

#[test]
fn dev_server_serves_root_files_before_a_parameter_route() {
    let dir = tempfile::tempdir().unwrap();
    let app = r#"use dismiss from "@exact/keyboard"

routes nav:
  home "/" render=build
  item "/:id"
  notfound render=build

component Example:
  action hide:
    dismiss()
  view:
    main:
      if top(nav).name == "item":
        text "Item detail"
      else:
        text "Home screen"
      button "Dismiss" press=hide
"#;
    fs::write(dir.path().join("app.contract"), app).unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"com.exact.example","name":"Example"},"packages":["@exact/keyboard"]}"#,
    )
    .unwrap();
    let mut server = DevServer::bind(dir.path().to_owned(), Some(0), false, false).unwrap();
    let built = server.rebuild();
    assert!(built.passed, "{}", built.summary);

    let get = |path: &str, mime: &str| {
        let (status, headers, body) = http_get(server.port(), path);
        assert_eq!(status, 200, "{path}");
        assert!(headers.contains(mime), "{path}: {headers}");
        body
    };
    for path in ["/routes.json", "/%72outes.json?v=1"] {
        let body = get(path, "application/json");
        let routes: Vec<Value> = serde_json::from_str(&body).unwrap();
        assert!(routes.iter().any(|row| row["pattern"] == "/:id"), "{path}");
    }
    let page = get("/", "text/html");
    let scripts: Vec<_> = page
        .split("import(\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .filter(|path| path.starts_with("/exact-"))
        .collect();
    assert_eq!(scripts.len(), 2, "{scripts:?}");
    for path in scripts {
        assert!(!get(path, "text/javascript").is_empty(), "{path}");
    }
    for path in [
        "/42",
        "/missing.mjs",
        "/exact-pkg%2Fkeyboard%2Fkeyboard.mjs",
        "/index.html",
        "/INDEX.HTML",
    ] {
        assert!(get(path, "text/html").contains(">Item detail<"), "{path}");
    }
}

#[test]
fn dev_server_decodes_an_asset_path() {
    let dir = temp_dir("encoded-asset");
    fs::create_dir(dir.join("assets")).unwrap();
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>"#;
    fs::write(dir.join("assets/café + tea.svg"), svg).unwrap();
    fs::write(
        dir.join("app.contract"),
        "component Example:\n  view:\n    image \"assets/café + tea.svg?v=1\" alt=\"Drinks\"\n",
    )
    .unwrap();
    fs::write(dir.join("app.json"), SAMPLE_MANIFEST).unwrap();
    let mut server = DevServer::bind(dir.clone(), Some(0), false, false).unwrap();
    let built = server.rebuild();
    assert!(built.passed, "{}", built.summary);

    let port = server.port();
    let (_, _, html) = http_get(port, "/");
    let start = html.find("/assets/").unwrap();
    let (src, _) = html[start..].split_once('"').unwrap();
    let path = exact_location::url::canonical(src);
    let (status, _, body) = http_get(port, &path);
    assert_eq!((status, body.as_str()), (200, svg), "{path}");
    let twice = path.replace("%20", "%2520");
    assert_eq!(http_get(port, &twice).0, 404, "{twice}");

    // Both paths would serve the existing home page if parent segments were allowed.
    for invalid in ["/assets/%2e%2e/index.html", "/assets%2f..%2findex.html"] {
        assert_eq!(http_get(port, invalid).0, 404, "{invalid}");
    }

    server.shutdown();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dev_server_advances_version_on_error_and_recovers_on_fix() {
    let dir = temp_dir("error-recover");
    fs::write(dir.join("app.contract"), SAMPLE_APP).unwrap();
    fs::write(dir.join("app.json"), SAMPLE_MANIFEST).unwrap();
    let mut server = DevServer::bind(dir.clone(), Some(0), false, false).unwrap();
    let ok1 = server.rebuild();
    assert!(ok1.passed, "{}", ok1.summary);

    // Introduce a compile error and verify revision advances and 500 error page serves with reload hook.
    fs::write(
        dir.join("app.contract"),
        "component Broken\n  view\n    unknown_tag\n",
    )
    .unwrap();
    let fail = server.rebuild();
    assert!(!fail.passed);
    assert_ne!(fail.revision, ok1.revision);

    let (status, _, err_body) = http_get(server.port(), "/");
    assert_eq!(status, 500);
    assert!(err_body.contains("Exact dev: build failed"));
    assert!(err_body.contains(&format!("/__exact_dev/version?{}", fail.revision)));

    let previous = format!("/__exact_dev/version?{}", ok1.revision);
    let (_, _, ver_fail) = http_get(server.port(), &previous);
    assert_eq!(ver_fail, fail.revision);

    // Repair the file and verify the server recovers with a third revision.
    fs::write(dir.join("app.contract"), SAMPLE_APP).unwrap();
    let ok2 = server.rebuild();
    assert!(ok2.passed, "{}", ok2.summary);
    assert_ne!(ok2.revision, fail.revision);

    let (status, _, ok_body) = http_get(server.port(), "/");
    assert_eq!(status, 200);
    assert!(ok_body.contains(&format!("/__exact_dev/version?{}", ok2.revision)));

    server.shutdown();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_file_the_site_does_not_use_leaves_open_pages_alone() {
    let dir = temp_dir("unread");
    fs::write(dir.join("app.contract"), SAMPLE_APP).unwrap();
    fs::write(dir.join("app.json"), SAMPLE_MANIFEST).unwrap();
    let mut inputs = InputWatch::new(&dir);
    let mut server = DevServer::bind(dir.clone(), Some(0), false, false).unwrap();
    let first = server.rebuild().revision;
    let mut save = |name: &str, text: &str| {
        fs::write(dir.join(name), text).unwrap();
        let mut last = None;
        inputs.rebuild(false, |_| last = Some(server.refresh()));
        let built = last.expect("the change was not seen");
        let (_, _, shown) = http_get(server.port(), "/__exact_dev/version");
        assert_eq!(shown, built.revision, "{name}");
        (built.revision, built.repeated, built.passed)
    };
    assert_eq!(save("results.txt", "ok"), (first.clone(), true, true));

    let (failed, repeated, passed) = save("app.contract", "component Broken\n");
    assert!(failed != first && !repeated && !passed);
    assert_eq!(save("results.txt", "failed"), (failed.clone(), true, false));

    let (repaired, repeated, passed) = save("app.contract", SAMPLE_APP);
    assert!(repaired != failed && !repeated && passed);
    let renamed = SAMPLE_MANIFEST.replace("Example", "Renamed");
    assert_ne!(save("app.json", &renamed).0, repaired);

    let shown = server.refresh().revision;
    assert_ne!(server.rebuild().revision, shown, "`r` reloads every page");
    drop(server);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn dev_watch_detects_edits_and_new_optional_files() {
    let dir = temp_dir("watch");
    fs::write(dir.join("app.contract"), SAMPLE_APP).unwrap();
    let mut inputs = InputWatch::new(&dir);
    let mut builds = 0;
    inputs.rebuild(true, |_| {
        builds += 1;
        if builds == 1 {
            // Adding an optional input during a manual build needs one follow-up.
            fs::write(dir.join("app.json"), SAMPLE_MANIFEST).unwrap();
        }
    });
    assert_eq!(builds, 2);

    let mut server = DevServer::bind(dir.clone(), Some(0), false, false).unwrap();
    let mut publications = Vec::new();
    fs::create_dir_all(dir.join("components/strings")).unwrap();
    inputs.rebuild(false, |_| panic!("unrelated empty directory rebuilt"));

    let locales = dir.join("strings");
    fs::create_dir(&locales).unwrap();
    inputs.rebuild(false, |_| publications.push(server.rebuild()));
    fs::remove_dir(locales).unwrap();
    inputs.rebuild(false, |_| publications.push(server.rebuild()));
    assert_eq!(publications.len(), 2);
    assert!(!publications[0].passed);
    assert!(publications[0].summary.contains("strings/en.json"));
    assert!(publications[1].passed, "{}", publications[1].summary);
    drop(server);

    fs::create_dir_all(dir.join(".exact/dev-web")).unwrap();
    let staged = dir.join(".exact/dev-web/marker");
    fs::write(&staged, SAMPLE_MANIFEST.replace("Example", "Updated")).unwrap();
    inputs.rebuild(false, |_| panic!("build output triggered a reload"));

    let path = dir.join("app.json");
    replace_preserving_time(&staged, &path);
    inputs.rebuild(false, |_| builds += 1);
    assert_eq!(builds, 3);

    fs::remove_file(dir.join("app.json")).unwrap();
    let before = builds;
    inputs.rebuild(false, |_| builds += 1);
    assert_eq!(builds, before + 1);

    let _ = fs::remove_dir_all(&dir);
}

fn request_status(port: u16, raw: &[u8]) -> u16 {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let _ = stream.write_all(raw);
    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp);
    resp.lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

#[test]
fn dev_server_enforces_host_origin_line_bounds_symlinks_and_concurrency() {
    let dir = temp_dir("hardened");
    fs::write(dir.join("app.contract"), SAMPLE_APP).unwrap();
    fs::write(dir.join("app.json"), SAMPLE_MANIFEST).unwrap();
    let mut server = DevServer::bind(dir.clone(), Some(0), false, false).unwrap();
    let built = server.rebuild();
    assert!(built.passed, "{}", built.summary);
    let port = server.port();

    let send_raw = |raw: &[u8]| request_status(port, raw);

    // 1. DNS-rebinding Host and cross-origin Origin headers are refused with 403.
    assert_eq!(
        send_raw(format!("GET / HTTP/1.1\r\nHost: evil.example:{port}\r\n\r\n").as_bytes()),
        403
    );
    assert_eq!(
        send_raw(
            format!(
                "GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://evil.example\r\n\r\n"
            )
            .as_bytes()
        ),
        403
    );
    assert_eq!(send_raw(b"GET / HTTP/1.1\r\n\r\n"), 400);

    // 2. Oversized header line without newline is bounded and refused with 431.
    let mut huge = b"GET /".to_vec();
    huge.resize(16 * 1024, b'a');
    assert_eq!(send_raw(&huge), 431);

    // 3. Symlink inside gen-N pointing outside is refused (404).
    #[cfg(unix)]
    {
        let outside = dir.join("secret.txt");
        fs::write(&outside, "secret-data").unwrap();
        let gen1 = fs::read_dir(dir.join(".exact/dev-web"))
            .unwrap()
            .flatten()
            .map(|e| e.path().join("gen-1"))
            .find(|p| p.is_dir())
            .unwrap();
        std::os::unix::fs::symlink(&outside, gen1.join("leak.txt")).unwrap();
        let (status, _, body) = http_get(port, "/leak.txt");
        assert_eq!(status, 404);
        assert!(!body.contains("secret-data"));
    }

    // 4. An idle open TCP connection must not block another client for 2 seconds.
    let idle = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let t0 = std::time::Instant::now();
    let (status, _, version) = http_get(port, "/__exact_dev/version");
    assert_eq!(status, 200);
    assert_eq!(version, built.revision);
    assert!(
        t0.elapsed() < Duration::from_secs(1),
        "concurrent request stalled behind idle connection: {:?}",
        t0.elapsed()
    );
    // A browser can open a connection before an edit and send the request afterwards.
    let latest = server.rebuild();
    assert_eq!(
        http_request(idle, "GET", "/__exact_dev/version", "").2,
        latest.revision
    );

    server.shutdown();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn lan_dev_server_admits_only_a_private_ipv4_host() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(app.join("app.contract"), SAMPLE_APP).unwrap();
    fs::write(app.join("app.json"), SAMPLE_MANIFEST).unwrap();
    let private = Ipv4Addr::new(192, 168, 1, 20);
    let status = |port: u16, host: &str, origin: &str| {
        let request = format!("GET / HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\n\r\n");
        request_status(port, request.as_bytes())
    };
    let mut local = DevServer::bind(app.into(), Some(0), false, false).unwrap();
    let port = local.port();
    let host = format!("{private}:{port}");
    let origin = format!("http://{host}");
    assert_eq!(status(port, &host, &origin), 403);
    assert_eq!(status(port, &format!("localhost:{port}"), &origin), 403);
    local.shutdown();

    let mut lan = DevServer::bind(app.into(), Some(0), true, false).unwrap();
    assert!(lan.rebuild().passed);
    let port = lan.port();
    for ip in [
        private,
        Ipv4Addr::new(10, 0, 0, 5),
        Ipv4Addr::new(172, 16, 0, 7),
        Ipv4Addr::new(169, 254, 1, 2),
        Ipv4Addr::LOCALHOST,
    ] {
        let host = format!("{ip}:{port}");
        assert_eq!(
            status(port, &host, &format!("http://{host}")),
            200,
            "{host}"
        );
    }
    let host = format!("{private}:{port}");
    for invalid in [
        format!("phone.example:{port}"),
        format!("192.0.2.1:{port}"),
        format!("{private}:1"),
        private.to_string(),
    ] {
        let request = format!("GET / HTTP/1.1\r\nHost: {invalid}\r\n\r\n");
        assert_eq!(request_status(port, request.as_bytes()), 403, "{invalid}");
        assert_eq!(
            status(port, &host, &format!("http://{invalid}")),
            403,
            "{invalid}"
        );
    }
    assert_eq!(status(port, &host, &format!("https://{host}")), 403);
    let other = Ipv4Addr::new(10, 0, 0, 5);
    assert_eq!(status(port, &host, &format!("http://{other}:{port}")), 403);
}

#[test]
fn linux_dev_refuses_lan_before_launch() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.contract"), SAMPLE_APP).unwrap();
    let args = ["dev", "linux", "--lan", "--once"].map(String::from);
    let env = crate::run(&args, dir.path());
    assert_eq!(env.verdict, Verdict::Environment);
    assert_eq!(env.findings[0].id, "dev.refused");
    assert!(exact_diag::render(&env.findings[0]).contains("--lan"));
}

#[test]
fn macos_publication_explains_the_last_build_without_running_it() {
    let dir = temp_dir("why-mac");
    let why = || crate::run(&["why".into(), "macos/publication".into()], &dir);
    assert_eq!(why().findings[0].id, "session.why-unanswered");
    let cache = dev_cache(&dir, "dev-macos");
    fs::create_dir_all(&cache).unwrap();
    let record = cache.join("host-decision.json");
    for action in ["reused", "dedicated", "rebuilt"] {
        let build = json!({"action":action, "missing":["store"], "reason":"archive"});
        fs::write(&record, build.to_string()).unwrap();
        let out = why();
        assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
        assert_eq!(out.result["why"]["build"], build);
        assert_eq!(fs::read_to_string(&record).unwrap(), build.to_string());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn inexpensive_web_and_native_scans_use_the_terminal_tick() {
    for (web, native, expected) in [
        (true, false, 100),
        (false, true, 100),
        (true, true, 100),
        (false, false, 300),
    ] {
        let tick = poll_interval(web, native, Duration::from_millis(1));
        assert_eq!(tick.as_millis(), expected);
        assert_eq!(
            poll_interval(web, native, Duration::from_millis(2)).as_millis(),
            300
        );
    }
}

#[test]
fn ios_app_code_check_and_build_plans_admit_valid_apps_and_refuse_unsupported_ones() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let write = |name: &str, text: &str| fs::write(root.join(name), text).unwrap();
    let run = |args: &[&str]| {
        let argv: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        crate::run(&argv, root)
    };
    let messages = |env: &exact_op::Envelope| {
        env.findings
            .iter()
            .map(exact_diag::render)
            .collect::<Vec<_>>()
            .join("\n")
    };

    let base_manifest = r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"grants":["net.fetch http://127.0.0.1:9"]}"#;
    let contract = "component App:\n  resource greeting = greeting() as shape string\n  view:\n    text greeting\n";
    let rust = "use exact_app::Error;\n#[derive(Default)]\nstruct Notes;\nexact_app::export!(Notes: greeting);\nimpl Notes {\n  async fn greeting(&self) -> Result<String, Error> { Ok(\"hi\".into()) }\n}\n";
    write("app.json", base_manifest);
    write("app.contract", contract);
    write("app.rs", rust);

    for args in [
        &["check", "ios"][..],
        &["build", "ios", "--sdk", "simulator", "--plan"][..],
        &["build", "ios", "--sdk", "device", "--unsigned", "--plan"][..],
        &[
            "build",
            "ios",
            "--sdk",
            "device",
            "--unsigned",
            "--release",
            "--plan",
        ][..],
        &[
            "build",
            "ios",
            "--profile",
            "app-store",
            "--release",
            "--plan",
        ][..],
        &["build", "ios", "--profile", "app-drop", "--plan"][..],
    ] {
        let env = run(args);
        assert_eq!(env.verdict, Verdict::Pass, "{args:?}: {}", messages(&env));
    }

    // A prebuilt host pack is refused, and a device build without --unsigned / signing is refused.
    let ios_standalone = exact_apple_tool::build::app_code::ios_standalone("app.rs");
    for (args, expected) in [
        (
            &["check", "ios", "--host-pack", "pack"][..],
            "--sign-identity",
        ),
        (
            &["build", "ios", "--host-pack", "pack", "--plan"][..],
            ios_standalone.as_str(),
        ),
        (
            &["build", "ios", "--sdk", "device", "--plan"][..],
            "exact build ios --sdk device --unsigned",
        ),
    ] {
        let env = run(args);
        assert_ne!(env.verdict, Verdict::Pass, "{args:?}");
        assert!(
            messages(&env).contains(expected),
            "{args:?}: {}",
            messages(&env)
        );
    }

    // Combined features: collections pass `check ios` beside app.rs.
    write(
        "app.contract",
        "type Note = { id: string, title: string }\ncollection notes: Note key id origin:\n  order (id)\ncomponent App:\n  resource greeting = greeting() as shape string\n  view:\n    column:\n      text greeting\n      list virtualized=true height=384 estimated-item-height=48:\n        for n in notes:\n          row height=48:\n            text n.title\n",
    );
    let coll_check = run(&["check", "ios"]);
    assert_eq!(
        coll_check.verdict,
        Verdict::Pass,
        "{}",
        messages(&coll_check)
    );
    write("app.contract", contract);

    // Combined features: dataActor (disjoint app.ts source) and background_tasks pass `check ios`
    // beside app.rs, while overlapping dataActor / app.ts sources are refused.
    write(
        "app.contract",
        "component App:\n  resource greeting = greeting() as shape string\n  resource tsNote = tsNote() as shape string\n  view:\n    column:\n      text greeting\n      text tsNote\n",
    );
    write(
        "app.ts",
        "export function tsNote(): string { return 'ts'; }\n",
    );
    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"dataActor":{"scope":"session-reset","sources":["tsNote"]}}"#,
    );
    let actor_ok = run(&["check", "ios"]);
    assert_eq!(actor_ok.verdict, Verdict::Pass, "{}", messages(&actor_ok));
    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"dataActor":{"scope":"session-reset","sources":["greeting"]}}"#,
    );
    let actor_overlap = run(&["check", "ios"]);
    assert_ne!(actor_overlap.verdict, Verdict::Pass);
    assert!(
        messages(&actor_overlap).contains("dataActor")
            && messages(&actor_overlap).contains("greeting"),
        "{}",
        messages(&actor_overlap)
    );
    fs::remove_file(root.join("app.ts")).unwrap();
    write("app.contract", contract);
    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"background_tasks":[{"id":"sync","kind":"refresh","handler":"greeting"}]}"#,
    );
    let bg_ok = run(&["check", "ios"]);
    assert_eq!(bg_ok.verdict, Verdict::Pass, "{}", messages(&bg_ok));
    write("app.json", base_manifest);

    // Refused: missing source not covered by app.rs or app.ts.
    write(
        "app.contract",
        "component App:\n  resource greeting = greeting() as shape string\n  resource other = other() as shape string\n  view:\n    column:\n      text greeting\n      text other\n",
    );
    let missing = run(&["check", "ios"]);
    assert_ne!(missing.verdict, Verdict::Pass);
    assert!(
        messages(&missing).contains("other"),
        "{}",
        messages(&missing)
    );

    // Mixed app.rs + app.ts passes check when TypeScript tools are available.
    if exact_js_ts_build::Tools::resolve().is_ok() {
        write("app.ts", "export function other() { return 'ts'; }\n");
        let mixed = run(&["check", "ios"]);
        assert_eq!(mixed.verdict, Verdict::Pass, "{}", messages(&mixed));
    }
}

#[test]
fn data_dir_refuses_a_file_and_a_launch_that_cannot_use_it() {
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join("app.contract"), "broken").unwrap();
    let refused = |args: &[&str], expected: &str| {
        let argv = args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
        let out = crate::run(&argv, app.path());
        assert_eq!(out.findings[0].id, "dev.refused");
        let why = &out.findings[0].message;
        assert!(
            why.contains("--data-dir") && why.contains(expected),
            "{why}"
        );
    };
    for path in ["app.contract", "missing", ""] {
        refused(
            &["dev", "macos", "--data-dir", path],
            if path.is_empty() { "folder" } else { path },
        );
    }
    refused(&["dev", "macos", "--once", "--data-dir", "."], "--once");
    for host in ["web", "linux", "windows"] {
        refused(&["dev", host, "--data-dir", "."], "macos");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let folder = app.path().join("read only");
        fs::create_dir(&folder).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
        // A privileged process can still write to this directory.
        if tempfile::tempfile_in(&folder).is_err() {
            refused(&["dev", "macos", "--data-dir", "read only"], "read only");
        }
    }
}

#[test]
fn data_dir_writes_do_not_rebuild_the_app() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let folder = root.join("data copy");
    fs::create_dir(&folder).unwrap();
    let folder = checked_directory(&folder).unwrap();
    let db = folder.join("words.sqlite");
    fs::write(&db, "original").unwrap();
    let mut inputs = InputWatch::excluding(root, Some(&folder));
    checked_directory(&folder).unwrap();
    inputs.rebuild(false, |_| panic!("directory probe triggered a build"));
    fs::write(&db, "migrated copy").unwrap();
    fs::write(folder.join("words.sqlite-wal"), "row").unwrap();
    inputs.rebuild(false, |watch| panic!("data change {:?}", watch.changed()));
    fs::write(root.join("app.contract"), SAMPLE_APP).unwrap();
    let mut builds = 0;
    inputs.rebuild(false, |_| builds += 1);
    assert_eq!(builds, 1);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds and opens two generations of a Mac app with its own provider"]
fn data_dir_reopens_the_copy_after_relaunch() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let write = |name: &str, text: &str| fs::write(root.join(name), text).unwrap();
    fs::create_dir_all(root.join("modules/meter/macos")).unwrap();
    write(
        "app.json",
        r#"{"app":{"name":"Meter","id":"org.example.meter"},"packages":["local/meter"]}"#,
    );
    write(
        "app.contract",
        r#"use read from "local/meter"
component App:
  resource value = read() as shape string
  view:
    text value
"#,
    );
    write(
        "modules/meter/module.contract",
        "module:\n  read read() -> string\n",
    );
    write(
        "modules/meter/macos/Meter.swift",
        r#"import ExactAppModules
import struct ExactModules.CallContext
import Foundation

final class MeterModule: ExactModule {
  func read(context: CallContext, args: LocalMeter_ReadArgs) async throws -> String {
    let folder = self.context.developmentDataDirectory ?? URL(fileURLWithPath: "INSTALLED")
    let file = folder.appendingPathComponent("version")
    let previous = try String(contentsOf: file, encoding: .utf8)
    try (previous + "+").write(to: file, atomically: true, encoding: .utf8)
    return previous
  }
}
"#
        .replace("INSTALLED", root.to_str().unwrap())
        .as_str(),
    );
    write("version", "1");
    fs::create_dir(root.join("data copy")).unwrap();
    write("data copy/version", "1");
    let folder = checked_directory(&root.join("data copy")).unwrap();
    let mut inputs = InputWatch::excluding(root, Some(&folder));
    for expected in ["1+", "1++"] {
        let mut mac = MacosRunner::new(root.to_owned());
        mac.data_dir = Some(folder.clone());
        mac.launch(&mut inputs).unwrap();
        let start = Instant::now();
        while fs::read_to_string(root.join("data copy/version")).unwrap() != expected {
            assert_eq!(fs::read_to_string(root.join("version")).unwrap(), "1");
            assert!(mac.child.as_mut().unwrap().try_wait().unwrap().is_none());
            assert!(start.elapsed() < Duration::from_secs(30), "{expected}");
            std::thread::sleep(Duration::from_millis(50));
        }
        if expected == "1++" {
            fs::rename(&folder, root.join("moved")).unwrap();
            let source = fs::read_to_string(root.join("app.contract")).unwrap();
            write(
                "app.contract",
                &source.replace("text value", "text \"Updated\""),
            );
            let err = mac.reload(&mut inputs).unwrap_err();
            assert!(err.to_string().contains("--data-dir"), "{err}");
            assert!(mac.is_running());
            assert!(!mac.cache_dir.join("app-gen-2").exists());
            assert!(!mac.cache_dir.join("ExactDevHost.app.gen-2").exists());
        }
    }
    assert_eq!(fs::read_to_string(root.join("version")).unwrap(), "1");
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "opens two AppKit previews and builds the standalone app"]
fn swift_preview_stores_survive_edits_and_reset_independently() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let write = |name: &str, text: &str| fs::write(root.join(name), text).unwrap();
    fs::create_dir_all(root.join("modules/words/macos")).unwrap();
    fs::create_dir(root.join("modules/words/previews")).unwrap();
    write(
        "app.json",
        r#"{"app":{"name":"Words","id":"org.example.words"},"packages":["local/words"]}"#,
    );
    let source = r#"use read from "local/words"
component App:
  view:
    Words()

component Words:
  state filter = ""
  resource value = read() as shape string
  view:
    column:
      input aria-label="Filter" height=44 bind=filter
      text value

preview "Three words"(setup="words/threeWords", width=320):
  Words()

preview "Empty"(setup="words/empty"):
  Words()
"#;
    write("app.contract", source);
    write(
        "modules/words/module.contract",
        "module:\n  read read() -> string\n",
    );
    let provider = r#"import ExactAppModules
import struct ExactModules.CallContext
import Foundation

import AppKit

@MainActor func editFilter(_ folder: URL) async throws {
  func field(_ view: NSView) -> NSTextField? {
    if let input = view as? NSTextField, input.isEditable { return input }
    return view.subviews.lazy.compactMap(field).first
  }
  while true {
    for window in NSApp.windows {
      guard let frame = window.contentView, let page = frame.subviews.first,
        page.bounds.width == 320, let input = field(page),
        window.makeFirstResponder(input), let editor = input.currentEditor() as? NSTextView
      else { continue }
      editor.insertText("two", replacementRange: NSRange(location: 0, length: 0))
      editor.setSelectedRange(NSRange(location: 1, length: 0))
      try "ready".write(to: folder.appendingPathComponent("typed"), atomically: true, encoding: .utf8)
      while page.bounds.width != 1200 { try await Task.sleep(nanoseconds: 50_000_000) }
      window.layoutIfNeeded()
      precondition(input.window === window && window.firstResponder === editor)
      precondition(editor.string == "two" && editor.selectedRange() == NSRange(location: 1, length: 0))
      try "kept".write(to: folder.appendingPathComponent("edited"), atomically: true, encoding: .utf8)
      return
    }
    try await Task.sleep(nanoseconds: 50_000_000)
  }
}

final class WordsModule: ExactModule {
  func read(context: CallContext, args: LocalWords_ReadArgs) async throws -> String {
    guard let folder = self.context.developmentDataDirectory else { throw CocoaError(.fileNoSuchFile) }
    let file = folder.appendingPathComponent("words")
    var words = try String(contentsOf: file, encoding: .utf8).split(separator: ",")
    let archive = URL(fileURLWithPath: "ARCHIVE")
    if words.count == 3 && FileManager.default.fileExists(atPath: archive.path) {
      try FileManager.default.removeItem(at: archive)
      words.removeFirst()
      Task { try await editFilter(folder) }
      try words.joined(separator: ",").write(to: file, atomically: true, encoding: .utf8)
    }
    let result = "\(words.count) " + words.joined(separator: ",")
    try result.write(to: folder.appendingPathComponent("seen"), atomically: true, encoding: .utf8)
    return result
  }
}
"#;
    write(
        "modules/words/macos/Words.swift",
        &provider.replace("ARCHIVE", root.join("archive").to_str().unwrap()),
    );
    write("archive", "");
    let fixture = r#"import Foundation
func threeWords(_ folder: URL) throws {
  try "one,two,three".write(to: folder.appendingPathComponent("words"), atomically: true, encoding: .utf8)
}
"#;
    write("modules/words/previews/threeWords.swift", fixture);
    write(
        "modules/words/previews/empty.swift",
        &fixture
            .replace("threeWords", "empty")
            .replace("one,two,three", ""),
    );
    let mut inputs = InputWatch::new(root);
    let mut open = |name: &str| {
        let mut runner = MacosRunner::new(root.to_owned());
        runner.preview = Some(name.into());
        runner.launch(&mut inputs).unwrap();
        runner
    };
    let mut empty = open("Empty");
    let mut three = open("Three words");
    let seen = |runner: &mut MacosRunner, expected: &str| {
        let folder = runner.store.as_ref().unwrap().folder.path().to_owned();
        let start = Instant::now();
        while !folder.join("seen").exists() {
            assert!(runner.is_running() && start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(fs::read_to_string(folder.join("seen")).unwrap(), expected);
        folder
    };
    let zero = seen(&mut empty, "0 ");
    let original = seen(&mut three, "2 two,three");
    let wait = |runner: &mut MacosRunner, file: &str| {
        let start = Instant::now();
        while !original.join(file).exists() {
            assert!(
                runner.is_running() && start.elapsed() < Duration::from_secs(30),
                "{file}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    wait(&mut three, "typed");
    let pid = three.child.as_ref().unwrap().id();
    let mut inputs = InputWatch::new(root);
    // A relink can happen to produce identical bytes and keep the same process.
    let decision = three.cache_dir.join("host-decision.json");
    fs::remove_file(&decision).unwrap();
    for display in [
        "width=1200",
        "width=1200, height=400",
        "scheme=\"dark\"",
        "text-scale=1.5",
        "reduced-motion=true",
        "width=320",
    ] {
        write("app.contract", &source.replace("width=320", display));
        inputs.rebuild(false, |inputs| three.reload(inputs).unwrap());
        assert_eq!(three.child.as_ref().unwrap().id(), pid);
        assert!(!decision.exists(), "rebuilt for {display}");
        if display == "width=1200" {
            wait(&mut three, "edited");
        }
        assert_eq!(
            fs::read_to_string(original.join("words")).unwrap(),
            "two,three"
        );
    }
    fs::remove_file(original.join("seen")).unwrap();
    write(
        "app.contract",
        &source.replace("text value", "text value\n      text \"Updated\""),
    );
    inputs.rebuild(false, |inputs| three.reload(inputs).unwrap());
    assert!(decision.is_file());
    assert_eq!(seen(&mut three, "2 two,three"), original);
    write(
        "modules/words/previews/threeWords.swift",
        r#"import Foundation
func threeWords(_ folder: URL) throws {
  throw NSError(domain: "seed failed", code: 1)
}
"#,
    );
    let pid = three.child.as_ref().unwrap().id();
    let error = three.rebuild(&mut inputs, true).unwrap_err().to_string();
    assert!(error.contains("seed failed"), "{error}");
    assert_eq!(three.generation, 2);
    assert!(three.is_running());
    write("modules/words/previews/threeWords.swift", fixture);
    three.reload(&mut inputs).unwrap();
    assert_eq!(three.child.as_ref().unwrap().id(), pid);
    three.rebuild(&mut inputs, true).unwrap();
    assert_ne!(seen(&mut three, "3 one,two,three"), original);
    assert_eq!(seen(&mut empty, "0 "), zero);
    assert!(empty.is_running());
    write(
        "modules/words/previews/threeWords.swift",
        "#error(\"fixture entered standalone app\")",
    );
    build::build_app(
        root,
        &exact_macos::MacosBuildOptions {
            out_dir: Some(root.join("out")),
            release: true,
            unsigned: true,
            ..Default::default()
        },
    )
    .unwrap();
}

#[test]
fn dev_watch_pauses_rebuilds_then_stops_the_server() {
    let root = tempfile::tempdir().unwrap();
    let app = root.path().join("app");
    let away = root.path().join("away");
    fs::create_dir(&app).unwrap();
    fs::write(app.join("app.json"), SAMPLE_MANIFEST).unwrap();
    let source = app.join("app.contract");
    fs::write(&source, "component Hello:\n  view:\n    text \"Hello\"\n").unwrap();
    let args = ["dev", "--port", "0", "--no-interactive"].map(String::from);
    let (_, request) = crate::parse::parse(&crate::grammar(), &args, &app).unwrap();
    let start = Instant::now();
    let mut times = [0, 59, 60, 119, 120].into_iter();
    let outcome = run_with(&request, |_, _| {
        let second = times.next().expect("the preview should have ended");
        match second {
            0 | 60 => fs::rename(&app, &away).unwrap(),
            59 => {
                assert!(!app.exists());
                fs::rename(&away, &app).unwrap();
                fs::write(
                    &source,
                    "component Hello:\n  view:\n    text \"Returned\"\n",
                )
                .unwrap();
            }
            _ => assert!(!app.exists()),
        }
        (Input::Saved, start + Duration::from_secs(second))
    });
    assert_eq!(times.next(), None);
    assert_eq!(outcome.result["rebuilds"], 2, "{:?}", outcome.findings);
    assert!(!app.exists());
}

#[test]
fn a_compile_budget_refusal_keeps_the_page_until_a_smaller_edit() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"dev.example.limit","name":"Limit"},"compiler":{"maxSites":1}}"#,
    )
    .unwrap();
    let entry = dir.path().join("app.contract");
    let edit =
        |view: &str| fs::write(&entry, format!("component App:\n  view:\n    {view}\n")).unwrap();
    edit("text \"First\"");
    let mut server = DevServer::bind(dir.path().into(), Some(0), false, false).unwrap();
    let first = server.refresh();
    assert!(first.passed, "{}", first.summary);
    let page = http_get(server.port(), "/");
    assert_eq!(page.0, 200);
    assert!(page.2.contains("First"));

    edit("column:\n      text \"Too big\"");
    let refused = server.refresh();
    assert!(
        !refused.passed && refused.summary.contains("--max-sites"),
        "{}",
        refused.summary
    );
    assert_eq!(refused.revision, first.revision);
    assert_eq!(http_get(server.port(), "/").2, page.2);

    edit("text \"First\"");
    let undone = server.refresh();
    assert!(undone.passed && !undone.repeated);
    assert_eq!(undone.revision, first.revision);
    assert!(server.refresh().repeated);

    edit("text \"Recovered\"");
    let recovered = server.refresh();
    assert!(recovered.passed, "{}", recovered.summary);
    assert_ne!(recovered.revision, first.revision);
    assert!(http_get(server.port(), "/").2.contains("Recovered"));
    server.shutdown();
}

#[test]
fn native_reload_reports_the_compiler_budget_before_the_watcher_returns() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.example.limit","name":"Limit"},"compiler":{"maxSites":1}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  view:\n    column:\n      text \"Two\"\n\npreview \"Row\":\n  App()\n",
    )
    .unwrap();
    let check = |findings: Vec<Diagnostic>| {
        let refusal = &findings[0];
        let text = exact_diag::render(refusal);
        assert_eq!(refusal.id, "compile-budget", "{text}");
        assert_eq!(refusal.budget.as_ref().unwrap().observed, 2);
        assert!(text.contains("exact explain compile-budget"), "{text}");
    };
    let args = ["dev", "ios", "--preview", "Row"].map(String::from);
    let (_, request) = crate::parse::parse(&crate::grammar(), &args, app).unwrap();
    let error = Resident::preflight_selection(DEV_SESSION, app, Some("Row"))
        .err()
        .expect("two sites exceed one");
    check(ios_refusals(&request, error));
    if cfg!(target_os = "macos") {
        let args = ["dev", "macos"].map(String::from);
        let (_, request) = crate::parse::parse(&crate::grammar(), &args, app).unwrap();
        let error = build::build_dev_selection(app, &app.join("cache"), Some(2), None, None)
            .err()
            .expect("two sites exceed one");
        check(macos_refusals(&request, error));
    }
}
