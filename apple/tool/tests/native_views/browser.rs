use exact_apple_tool::{
    build::native_views::local, build::Product, run, simulator::Simulator, strings,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

const ID: &str = "dev.exact.reader";

fn plan(app: &Path, host: &str, extra: &str, worlds: bool) -> exact_plan::Plan {
    let reader = super::repo_root().join("modules/packages/in-app-browser/tests/reader");
    let source = fs::read_to_string(reader.join("app.contract")).unwrap();
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(reader.join("app.json")).unwrap()).unwrap();
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    let entry = app.join("app.contract");
    fs::write(&entry, format!("{source}{extra}")).unwrap();
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&entry, host).unwrap()
    else {
        panic!("expected an ordinary app")
    };
    if worlds {
        manifest["worlds"] = serde_json::json!({"world":"exact-game-plant-life"});
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    }
    plan
}

#[test]
fn reader_requires_the_matching_swift_provider() {
    use exact_module_schema::{local::apple_provider, Target};

    let path = "modules/packages/in-app-browser/swift/Browser.swift";
    for target in [Target::Ios, Target::Macos] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let plan = plan(root, target.as_str(), "", false);
        let id = plan.str(plan.modules[0].package);
        let schemas = (
            exact_pkg_media::schema,
            exact_pkg_notifications::schema,
            exact_pkg_in_app_browser::schema,
            exact_pkg_device::schema,
            exact_pkg_location::schema,
        );
        let select = || apple_provider(root, target, &plan, id, root, schemas);
        let refuse = || {
            let error = select()
                .err()
                .expect("accepted a mismatched provider")
                .message;
            assert!(
                error.contains("Browser.swift") && error.contains("Reinstall"),
                "{error}"
            );
        };
        let file = root.join(path);
        refuse();
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "// stale provider").unwrap();
        refuse();
        fs::copy(super::repo_root().join(path), &file).unwrap();
        assert!(select().is_ok());
    }
}

#[test]
fn reader_requires_a_standalone_ios_provider() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for (extra, worlds, origin) in [
        ("", false, true),
        (
            "      canvas surface=world() width=40 height=32\n",
            true,
            false,
        ),
        (
            "      canvas surface=rectangle(20,\"#14954a\") width=40 height=32\n",
            false,
            false,
        ),
    ] {
        let plan = plan(app, "ios", extra, worlds);
        if !worlds && !origin {
            fs::create_dir(app.join("data")).unwrap();
            fs::write(app.join("data/Cargo.toml"), "").unwrap();
        }
        let issues = exact_apple_tool::admit_ios_plan(&plan, app, origin).unwrap_err();
        assert!(
            issues
                .iter()
                .any(|i| i.message.contains("openBrowser") && i.guidance.is_some()),
            "{issues:?}"
        );
    }
}

fn compile(host: &str, sdk_name: &str, triple: &str, out: &Path) -> Product {
    let app = tempfile::tempdir().unwrap();
    let plan = plan(app.path(), host, "", false);
    let packages = if host == "ios" {
        local::ios(&plan, app.path())
    } else {
        local::macos(&plan, app.path())
    }
    .unwrap();
    let sdk = run("xcrun", &strings(&["--sdk", sdk_name, "--show-sdk-path"])).unwrap();
    let bundle = out.join("Reader.app");
    fs::create_dir_all(&bundle).unwrap();
    let ctx = local::Build {
        out,
        cache: out,
        resources: &bundle,
        sdk: sdk.trim(),
        sdk_name,
        triple,
        has_exact_modules: false,
    };
    let links = packages.attach(&ctx, &mut vec![]).unwrap();
    assert_eq!(
        links
            .windows(2)
            .any(|pair| pair == ["-framework", "SafariServices"]),
        host == "ios",
        "{links:?}"
    );
    let executable = bundle.join("Reader");
    let tests = super::repo_root().join("modules/packages/in-app-browser/tests");
    fs::copy(tests.join("Info.plist"), bundle.join("Info.plist")).unwrap();
    let mut args = strings(&[
        "--sdk",
        sdk_name,
        "swiftc",
        "-swift-version",
        "6",
        "-parse-as-library",
        "-target",
        triple,
        "-I",
        out.to_str().unwrap(),
    ]);
    args.extend(links);
    args.push(tests.join("Reader.swift").display().to_string());
    args.extend(["-o".into(), executable.display().to_string()]);
    run("xcrun", &args).unwrap();
    Product {
        bundle,
        executable,
        identifier: ID.into(),
        executable_bytes: 0,
        bundle_bytes: 0,
        ledger: Default::default(),
    }
}

#[test]
#[ignore = "compiles and runs the generated AppKit provider"]
fn macos_browser_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let product = compile("macos", "macosx", "arm64-apple-macos14.0", dir.path());
    run(product.executable.to_str().unwrap(), &[]).unwrap();
}

#[test]
#[ignore = "runs the generated Safari provider in a foreground simulator scene"]
fn ios_browser_delegate_replies_and_cancellation() -> exact_apple_tool::Result<()> {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("reader-{}", std::process::id()));
    let product = compile(
        "ios",
        "iphonesimulator",
        "arm64-apple-ios17.0-simulator",
        &out,
    );
    let mut device = Simulator::named("in-app-browser")?;
    device.install(&product)?;
    let (report, _) = device.launch(&product, "reader.json", &[])?;
    device.delete()?;
    assert_eq!(report["result"], "passed", "{report}");
    Ok(())
}

#[test]
#[ignore = "builds the AppKit provider and drives two private WebKit pages"]
fn appkit_browser_panel() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::run_swift;
    use exact_module_schema::{local::webview, Target};
    let package = super::repo_root().join("modules/packages/webview");
    let app = package.join("tests/panel");
    let temp = tempfile::tempdir()?;
    let out = temp.path();
    let (mut host, links) = build_pages(&app, out)?;
    let mut plan = macos_plan(&app);
    let receipt = local::inspect(&app, &plan, Target::Macos)?;
    plan.modules[0].request = plan.views[0].tag;
    assert!(local::macos(&plan, &app).is_err());
    let mounts = out.join("mounts");
    let mut args = strings(&[
        "--sdk",
        "macosx",
        "swiftc",
        "-parse-as-library",
        "-o",
        mounts.to_str().unwrap(),
    ]);
    // The engine's request pump needs a session. The mounts and the command table do not.
    host.retain(|source| !source.ends_with("NativeCalls.swift"));
    host.push(package.join("tests/Mounts.swift"));
    args.extend(host.iter().map(|source| source.display().to_string()));
    args.extend(["-I".into(), out.display().to_string()]);
    args.extend(links);
    run_swift(&args, out)?;
    let bin = out.join("panel");
    let mut args = strings(&[
        "--sdk",
        "macosx",
        "swiftc",
        "-parse-as-library",
        "-swift-version",
        "6",
        "-I",
        out.to_str().unwrap(),
        "-L",
        out.to_str().unwrap(),
        "-lExactAppModules",
        "-lExactModules",
        out.join("ExactWebviewBindings.swift").to_str().unwrap(),
    ]);
    let schema = webview::schema();
    for source in schema
        .slice(webview::BROWSER)
        .unwrap()
        .adapter_sources(Target::Macos)
        .unwrap()
    {
        let key = format!("{}/{source}", webview::PACKAGE_ID);
        assert!(receipt.implementations.contains_key(&key), "{key}");
        args.push(package.join(source).display().to_string());
    }
    args.extend(strings(&[
        package.join("tests/Panel.swift").to_str().unwrap(),
        "-o",
        bin.to_str().unwrap(),
    ]));
    run_swift(&args, out)?;
    drive_pages(&[&bin, &mounts], None)
}

fn drive_pages(bins: &[&Path], form: Option<String>) -> exact_apple_tool::Result<()> {
    use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
    use std::net::TcpListener;
    let server = TcpListener::bind("127.0.0.1:0")?;
    let address = server.local_addr()?;
    let far = TcpListener::bind("127.0.0.1:0")?;
    let serve = std::thread::spawn(move || {
        let mut held = vec![];
        let mut followed_redirect = false;
        let mut fetched_download = false;
        let mut left = false;
        'connections: for connection in server.incoming() {
            let mut stream = connection.unwrap();
            // Closing a loading tab can cancel the socket before the first read
            // or partway through the request headers.
            if stream
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .is_err()
            {
                continue;
            }
            let mut lines = BufReader::new(&stream).lines();
            let Some(Ok(request)) = lines.next() else {
                continue;
            };
            if request == "quit" {
                break;
            }
            loop {
                match lines.next() {
                    Some(Ok(line)) if line.is_empty() => break,
                    Some(Ok(_)) => (),
                    _ => continue 'connections,
                }
            }
            let Some(path) = request.split_whitespace().nth(1) else {
                continue;
            };
            if path == "/disconnect" {
                continue;
            }
            left |= path == "/foreign";
            if path == "/leave" {
                let port = address.port();
                let _ = write!(stream, "HTTP/1.1 302 Found\r\nLocation: http://localhost:{port}/foreign\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                continue;
            }
            if path == "/pending" {
                held.push(stream);
                continue;
            }
            if path == "/partial" {
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\n\
                     Content-Length: 131072\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
                stream.write_all(&[0; 65_536]).unwrap();
                let end = stream.read(&mut [0]);
                assert!(
                    matches!(end, Ok(0))
                        || matches!(&end, Err(e) if e.kind() == ErrorKind::ConnectionReset),
                    "closing the tab left the download open: {end:?}"
                );
                continue;
            }
            followed_redirect |= path == "/redirect-target";
            fetched_download |= path == "/ordinary-download";
            if path == "/redirect" {
                let _ = stream.write_all(b"HTTP/1.1 302 Found\r\nLocation: /redirect-target\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                continue;
            }
            if matches!(path, "/receipt" | "/quoted") {
                let disposition = if path == "/receipt" {
                    "  \t AtTaChMeNt "
                } else {
                    r#""attachment""#
                };
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Disposition: {disposition}; filename=receipt.txt\r\nContent-Length: 7\r\nConnection: close\r\n\r\nreceipt");
                continue;
            }
            let icon = if path == "/next" {
                "https://example.org/foreign"
            } else {
                "/icon"
            };
            let mut page = format!(
                r#"<!doctype html><title>{path}</title><link rel="icon" href="{icon}"><p>Find this</p><a href="/new" target="_blank">Open</a>"#
            );
            if path == "/" {
                if let Some(form) = &form {
                    page.clone_from(form);
                }
            }
            if path == "/stall" {
                page.push_str(r#"<img src="/pending">"#);
            }
            let length = page.len();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{page}"
            );
        }
        assert!(!fetched_download, "a refused download reached the server");
        assert!(!followed_redirect, "the download followed a redirect");
        assert!(!left, "a page left its origins");
    });
    let origins = [
        format!("http://{address}"),
        format!("http://{}", far.local_addr()?),
    ];
    let result = bins
        .iter()
        .try_for_each(|bin| run(bin.to_str().unwrap(), &origins).map(drop));
    std::net::TcpStream::connect(address)?.write_all(b"quit\n")?;
    serve.join().unwrap();
    result
}

#[test]
#[ignore = "links a desktop reading app to the AppKit browser provider"]
fn reading_desk_composes_the_browser() -> exact_apple_tool::Result<()> {
    run_app_probe(
        "reading-room",
        "ReadingDesk",
        &[
            "modules/reading-desk/macos/ArticleFiles.swift",
            "tests/ReadingDesk.swift",
        ],
        None,
    )
}

#[test]
#[ignore = "runs the granted automation provider against a private loopback form"]
fn form_check_acts_only_on_its_own_page() -> exact_apple_tool::Result<()> {
    let form = fs::read_to_string(super::repo_root().join("apps/form-check/pages/index.html"))?;
    run_app_probe(
        "form-check",
        "WebviewAutomation",
        &["tests/FormCheck.swift"],
        Some(form),
    )
}

fn run_app_probe(
    app: &str,
    module: &str,
    sources: &[&str],
    form: Option<String>,
) -> exact_apple_tool::Result<()> {
    let app = super::repo_root().join("apps").join(app);
    let temp = tempfile::tempdir()?;
    let out = temp.path();
    if app.ends_with("reading-room") {
        let copy = out.join("app");
        copy_reading_app(&app, &copy)?;
        // Give the test access to accepted transfers without presenting a save sheet.
        let files = copy.join("modules/reading-desk/macos/ArticleFiles.swift");
        let extension = fs::read_to_string(app.join("tests/PendingTransfer.swift"))?;
        fs::write(&files, fs::read_to_string(&files)? + "\n" + &extension)?;
        build_pages(&copy, out)?;
    } else {
        build_pages(&app, out)?;
    }
    let bin = out.join("probe");
    let mut args = strings(&[
        "--sdk",
        "macosx",
        "swiftc",
        "-parse-as-library",
        "-swift-version",
        "6",
        "-I",
        out.to_str().unwrap(),
        "-L",
        out.to_str().unwrap(),
        &format!("-lLocal{module}"),
        "-lExactWebview",
        "-lExactAppModules",
        "-lExactModules",
        "-o",
        bin.to_str().unwrap(),
    ]);
    args.extend(
        sources
            .iter()
            .map(|source| app.join(source).display().to_string()),
    );
    exact_apple_tool::run_swift(&args, out)?;
    drive_pages(&[&bin], form)
}

fn macos_plan(app: &Path) -> exact_plan::Plan {
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&app.join("app.contract"), "macos").unwrap()
    else {
        panic!("expected an ordinary app")
    };
    plan
}

/// Builds the Swift packages of `app`. Returns the host sources and the link arguments.
fn build_pages(app: &Path, out: &Path) -> exact_apple_tool::Result<(Vec<PathBuf>, Vec<String>)> {
    let plan = macos_plan(app);
    let sdk = run("xcrun", &strings(&["--sdk", "macosx", "--show-sdk-path"]))?;
    let ctx = local::Build {
        out,
        cache: out,
        resources: out,
        sdk: &sdk,
        sdk_name: "macosx",
        triple: "arm64-apple-macos14",
        has_exact_modules: false,
    };
    let packages = local::macos(&plan, app)?;
    assert!(packages.views && packages.selected());
    let mut host = vec![];
    let links = packages.attach(&ctx, &mut host)?;
    Ok((host, links))
}

fn copy_reading_app(source: &Path, app: &Path) -> std::io::Result<()> {
    let swift = "modules/reading-desk/macos";
    fs::create_dir_all(app.join(swift))?;
    for path in [
        "app.contract",
        "app.json",
        "modules/reading-desk/module.contract",
    ] {
        fs::copy(source.join(path), app.join(path))?;
    }
    for entry in fs::read_dir(source.join(swift))? {
        let file = entry?;
        fs::copy(file.path(), app.join(swift).join(file.file_name()))?;
    }
    Ok(())
}
