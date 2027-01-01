//! Watch entry admission and one watchOS simulator run of the compiled service suite.

use super::*;
use serde_json::json;
use std::fs;
use std::io::BufRead;
use std::path::Path;
use std::process::{Child, Command, Stdio};

fn simctl(args: &[&str]) -> String {
    let mut full = vec!["simctl"];
    full.extend_from_slice(args);
    run("xcrun", &strings(&full)).unwrap()
}

fn write_minimal_watch_app(dir: &Path, id: &str, name: &str, source_fn: &str, rs: &str) {
    fs::write(dir.join("app.json"), json!({ "app": {"id": id, "name": name}, "watch": {"component": "Wrist", "source": "watch.contract"} }).to_string()).unwrap();
    let c = format!(
        "component Wrist:\n  resource g = {source_fn}() as shape string\n  view:\n    text g\n"
    );
    fs::write(dir.join("watch.contract"), &c).unwrap();
    fs::write(dir.join("app.contract"), &c).unwrap();
    fs::write(dir.join("app.rs"), rs).unwrap();
}

#[test]
fn watch_services_p9_zero_bytes_when_unused_and_grant_checks() {
    let plan_of = |id, name, fn_name, rs| {
        let d = tempfile::tempdir().unwrap();
        write_minimal_watch_app(d.path(), id, name, fn_name, rs);
        let m = contract::Manifest::read(d.path()).unwrap();
        plan(d.path(), &m.watch().unwrap().unwrap(), true)
    };
    let p = plan_of("org.example.watchplain", "WatchPlain", "hello", "use exact_app::Error;\nexact_app::export!(App: hello);\n#[derive(Default)] struct App;\nimpl App { async fn hello(&self) -> Result<String, Error> { Ok(\"hi\".into()) } }\n").unwrap();
    assert!(p.app_code && !p.services.any());

    let err = plan_of("org.example.watchbad", "WatchBad", "check", "use exact_app::{secrets, Error};\nexact_app::export!(App: check);\n#[derive(Default)] struct App;\nimpl App { async fn check(&self) -> Result<String, Error> { let _ = secrets::read(\"token\").await?; Ok(\"ok\".into()) } }\n").err().unwrap();
    assert!(err.to_string().contains("secret.keep"), "{err}");

    let tp = plan_of("org.example.watchtimer", "WatchTimer", "wait", "use exact_app::{sleep, Error};\nuse std::time::Duration;\nexact_app::export!(App: wait);\n#[derive(Default)] struct App;\nimpl App { async fn wait(&self) -> Result<String, Error> { sleep(Duration::from_millis(5)).await; Ok(\"ok\".into()) } }\n").unwrap();
    assert!(
        tp.services.timers
            && !tp.services.life
            && !tp.services.secrets
            && !tp.services.files
            && !tp.services.background
    );
}

fn build_watch_bundle_mode(
    app: &Path,
    id: &str,
    name: &str,
    release: bool,
    out: &Path,
) -> (PathBuf, Product) {
    let manifest = contract::Manifest::read(app).unwrap();
    let entry = manifest.watch().unwrap().unwrap();
    let product = plan(app, &entry, !release).unwrap();
    let mut phone = PlistOptions::minimal(id, name);
    phone.executable_name = name.into();
    require_target(true).unwrap();
    let out = std::path::absolute(out).unwrap();
    let watch = Watch {
        entry: &entry,
        product: &product,
        phone: &phone,
        entitlements: None,
        simulator: true,
        release,
        manifest: &manifest,
        app_dir: Some(app),
        artwork: false,
    };
    let bundle = out.join("Watch.app");
    if bundle.exists() {
        fs::remove_dir_all(&bundle).unwrap();
    }
    watch.build(&bundle, &out.join("work"), &out).unwrap();
    (bundle, product)
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "links the release watch app and checks its Mach-O symbols"]
fn watch_release_without_services() {
    let plain_dir = tempfile::tempdir().unwrap();
    write_minimal_watch_app(
        plain_dir.path(),
        "org.example.watchp9",
        "WatchP9",
        "hello",
        "use exact_app::Error;\nexact_app::export!(App: hello);\n#[derive(Default)] struct App;\nimpl App { async fn hello(&self) -> Result<String, Error> { Ok(\"ok\".into()) } }\n",
    );
    let (bundle, prod) = build_watch_bundle_mode(
        plain_dir.path(),
        "org.example.watchp9",
        "WatchP9",
        true,
        &plain_dir.path().join("out"),
    );
    let exe = bundle.join("WatchP9");
    let symbols = run("xcrun", &["nm".into(), exe.display().to_string()]).unwrap();
    assert!(!prod.services.any());
    for feature in [
        "exact_library_services_install",
        "exact_library_sockets_install",
        "exact_library_http_install",
        "LibraryBackgroundTransferManager",
        "ExactDeviceSession",
        "ExactNotificationsSession",
        "ExactMediaSession",
        "ExactAuthSessionSlice",
        "WatchProviders",
    ] {
        assert!(!symbols.contains(feature), "{feature}");
    }
    println!(
        "Plain watch release {} bytes",
        fs::metadata(&exe).unwrap().len()
    );
}

const SERVICES: &[&str] = &[
    "platform",
    "refresh",
    "streams",
    "packages",
    "timers",
    "life",
    "secrets",
    "files",
    "background",
    "http_stream",
    "http_upload",
    "http_transfer",
    "websocket",
    "tcp_udp",
];

// The shared rows cover foreground state and private files. Keep the Watch-only
// delegate transitions, asset lookup, file notification and picker refusal.
fn row_path(row: &str) -> PathBuf {
    if matches!(row, "supplement" | "shared" | "modules" | "providers") {
        root().join("app-library/watch-check").join(row)
    } else {
        root().join("app-library/suite").join(row)
    }
}

fn rows(lang: &str) -> impl Iterator<Item = &'static str> {
    SERVICES
        .iter()
        .copied()
        .chain((lang == "rs").then_some("supplement"))
        .chain((lang == "rs").then_some("shared"))
        .chain((lang == "rs").then_some("providers"))
        .chain(matches!(lang, "swift" | "kt").then_some("modules"))
        .chain(
            (lang == "kt")
                .then_some([
                    "resource",
                    "action",
                    "concurrent",
                    "http",
                    "tables",
                    "keep_table",
                    "large_table",
                ])
                .into_iter()
                .flatten(),
        )
}

fn suite_app(dir: &Path, row: &str, ext: &str, port: u16) -> contract::Manifest {
    let suite = row_path(row);
    let read = |name: &str| {
        fs::read_to_string(suite.join(name))
            .unwrap()
            .replace(
                "https://api.example.test",
                &format!("http://127.0.0.1:{port}"),
            )
            .replace("wss://chat.example.test", &format!("ws://127.0.0.1:{port}"))
    };
    fs::create_dir_all(dir).unwrap();
    let mut json: Value = serde_json::from_str(&read("app.json")).unwrap();
    let ordinary = matches!(row, "resource" | "action" | "concurrent" | "http");
    if ordinary {
        json.as_object_mut().unwrap().remove("auth");
    }
    json["watch"] = json!({"component":"App","source":"watch.contract"});
    let code = format!("app.{ext}");
    fs::write(dir.join("app.json"), json.to_string()).unwrap();
    fs::write(dir.join(&code), read(&code)).unwrap();
    if row == "tcp_udp" {
        fs::copy(suite.join("tcp_udp_worker.c"), dir.join("tcp_udp_worker.c")).unwrap();
    }
    if row == "tcp_udp" && ext == "kt" {
        fs::copy(
            root().join("app-library/kotlin/fixture/src/SocketsApple.kt"),
            dir.join("SocketsApple.kt"),
        )
        .unwrap();
    }
    if row == "modules" {
        copy_dir_all(&suite.join("modules"), &dir.join("modules")).unwrap();
    }
    let mut contract = read("app.contract").replace("testId=", "aria-label=");
    if ordinary {
        // These suite screens include phone account controls. Watch exercises
        // the same calls and failure states without an account session.
        contract = contract
            .lines()
            .filter(|line| {
                ![
                    "resource account",
                    "resource member",
                    "text account.",
                    "text member ",
                    "action sign",
                    "send entered",
                    "send left",
                    "press=sign",
                    "mutation entered",
                    "mutation left",
                ]
                .iter()
                .any(|s| line.contains(s))
            })
            .collect::<Vec<_>>()
            .join("\n");
    } else if read("app.test.contract").contains("expect no failures") {
        // Surface each resource or mutation failure in the same frame as its value.
        let mut checks = String::new();
        for line in contract.lines() {
            let mut words = line.split_whitespace();
            if matches!(words.next(), Some("resource" | "mutation")) {
                let name = words.next().unwrap();
                checks.push_str(&format!(
                    "\n      if failed({name}):\n        text \"{name}\" aria-label=\"suite-failure\""
                ));
            }
        }
        assert!(!checks.is_empty() && contract.contains("    column:"));
        contract = contract.replacen("    column:", &format!("    column:{checks}"), 1);
    }
    for file in ["app.contract", "watch.contract"] {
        fs::write(dir.join(file), &contract).unwrap();
    }
    contract::Manifest::read(dir).unwrap()
}

#[test]
fn watch_links_the_services_each_program_uses() {
    for &row in SERVICES.iter().chain(["providers"].iter()) {
        let tmp = tempfile::tempdir().unwrap();
        let m = suite_app(tmp.path(), row, "rs", 8080);
        let product = plan(tmp.path(), &m.watch().unwrap().unwrap(), false)
            .unwrap_or_else(|e| panic!("{row}: {e}"));
        let mut args = Vec::new();
        product.features(&mut args);
        let flags = args.join(" ");
        for cfg in product.services.cfgs() {
            assert!(flags.contains(cfg), "{row}: missing {cfg} in {flags}");
        }
        if row == "providers" {
            let mut info = json!({});
            product.modules.properties(&mut info);
            assert_eq!(info["NSBonjourServices"], json!(["_speaker._tcp"]));
            assert!(info.get("NSFaceIDUsageDescription").is_none());
            assert_eq!(info["ExactWatchAPNs"], "production");
            assert_eq!(info["ExactWatchAppleSignIn"], true);
            for package in m.json["packages"].as_array().unwrap() {
                let id = package.as_str().unwrap();
                assert!(
                    product.plan.modules.iter().any(|row| {
                        exact_module_schema::local::provider_interface(
                            product.plan.str(row.package),
                        ) == id
                    }),
                    "missing Watch provider for {id}"
                );
            }
        }
        if row == "packages" {
            assert!(flags.contains("app-modules"), "{flags}");
            assert!(product
                .plan
                .modules
                .iter()
                .all(|m| product.plan.str(m.package).ends_with("/device")));
        }
    }
}

#[test]
#[ignore = "links a shared entry and all Watch packages in release apps"]
fn watch_names_a_package_it_cannot_link() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let fixture = root().join("app-library/watch-check/shared");
    for name in ["app.json", "app.rs", "app.contract", "watch.contract"] {
        fs::copy(fixture.join(name), app.join(name)).unwrap();
    }
    let m = contract::Manifest::read(app).unwrap();
    let entry = m.watch().unwrap().unwrap();
    let product = plan(app, &entry, false).unwrap();
    assert!(
        product.plan.modules.is_empty(),
        "phone-only clipboard in the Watch plan"
    );
    assert!(product.provider_inputs().next().is_none());
    let (bundle, _) = build_watch_bundle_mode(
        app,
        "dev.exact.suite.shared",
        "Shared",
        true,
        &app.join("out"),
    );
    assert!(bundle.join("Shared").is_file());
    fs::copy(fixture.join("refused.contract"), app.join("watch.contract")).unwrap();
    let error = plan(app, &entry, false)
        .err()
        .expect("explicit Watch clipboard use");
    let why = error.to_string();
    assert!(
        why.contains("clipboard.readText") && why.contains("watchOS"),
        "{why}"
    );
    let tmp = tempfile::tempdir().unwrap();
    suite_app(tmp.path(), "providers", "rs", 8080);
    let (bundle, _) = build_watch_bundle_mode(
        tmp.path(),
        "dev.exact.providers",
        "Providers",
        true,
        &tmp.path().join("out"),
    );
    assert!(bundle.join("Providers").is_file());
}

fn all_services(app: &Path, entry: &contract::WatchEntry) -> Product {
    let mut product = plan(app, entry, false).unwrap();
    product.services = exact_library_build::ServicesNeed {
        timers: true,
        life: true,
        secrets: true,
        files: true,
        background: true,
        packages: true,
        platform: true,
        streams: true,
        refresh: true,
        sockets: true,
        transfers: true,
    };
    product.app_http = true;
    product
}
struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn build_row(work: &Path, bundle: &Path, row: &str, lang: &str, port: u16) {
    let label = format!("{lang}-{row}");
    let library = bundle.join("Frameworks").join(format!("{label}.dylib"));
    let dir = work.join(&label);
    let m = suite_app(&dir, row, lang, port);
    let product =
        plan(&dir, &m.watch().unwrap().unwrap(), false).unwrap_or_else(|e| panic!("{label}: {e}"));
    fs::write(bundle.join(format!("{label}.plan")), product.plan.encode()).unwrap();
    let selected = product.services;
    let linked = match row {
        "resource" | "action" | "tables" | "keep_table" | "large_table" => product.app_code,
        "shared" => !selected.packages && product.plan.modules.is_empty(),
        "modules" => {
            product.app_code
                && product
                    .provider_inputs()
                    .any(|p| p.ends_with("pulse/watchos/Pulse.swift"))
        }
        "supplement" => selected.background && selected.life && selected.files,
        "timers" => selected.timers,
        "life" => selected.life,
        "secrets" => selected.secrets,
        "files" => selected.files,
        "background" => selected.background,
        "http" | "concurrent" | "http_stream" | "http_upload" => product.app_http,
        "http_transfer" => product.app_http && selected.transfers,
        "websocket" => selected.sockets,
        "tcp_udp" => selected.life,
        "packages" | "providers" => selected.packages && product.provider_inputs().next().is_some(),
        "platform" => selected.platform,
        "streams" => selected.streams,
        "refresh" => selected.refresh,
        _ => unreachable!(),
    };
    assert!(linked, "{label} did not select its service: {selected:?}");
    let built = app_code::Build {
        app: &dir,
        manifest: &m.json,
        work: work.join(lang),
        target: platform(true).target,
        minimum: MINIMUM_OS,
        plan: Some(&product.plan),
    }
    .compile_bundle()
    .unwrap_or_else(|e| panic!("{label}: {e}"));
    fs::copy(built.library, &library).unwrap();
}

const LANGS: &[&str] = &["rs", "c", "cpp", "swift", "zig", "lsr", "blood", "kt"];

#[test]
#[ignore = "runs all compiled service programs in one watchOS Simulator"]
fn watch_suite() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path();
    let bundle = work.join("Suite.app");
    fs::create_dir_all(bundle.join("Frameworks")).unwrap();
    let mut server = Server(
        Command::new("bun")
            .arg(root().join("apple/tool/src/build/watch_server.mjs"))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let port: u16 = std::io::BufReader::new(server.0.stdout.take().unwrap())
        .lines()
        .next()
        .unwrap()
        .unwrap()
        .parse()
        .unwrap();
    // Source names repeat across rows. Each image exports one table, loaded with RTLD_LOCAL.
    // A language reuses its own compiler output directory across the rows.
    std::thread::scope(|scope| {
        for langs in LANGS.chunks(2) {
            let bundle = &bundle;
            scope.spawn(move || {
                for &lang in langs {
                    for row in rows(lang) {
                        build_row(work, bundle, row, lang, port);
                    }
                }
            });
        }
    });
    run_programs(work, &bundle, port);
}

fn run_programs(work: &Path, bundle: &Path, port: u16) {
    let app = work.join("rs-providers");
    let manifest = contract::Manifest::read(&app).unwrap();
    let entry = manifest.watch().unwrap().unwrap();
    let mut product = all_services(&app, &entry);
    let local = work.join("swift-modules");
    let local_plan =
        exact_plan::Plan::decode(&fs::read(bundle.join("swift-modules.plan")).unwrap()).unwrap();
    for id in exact_module_schema::local::provider_ids(&local_plan) {
        product.modules.select(&local, &local_plan, id).unwrap();
    }
    let plat = platform(true);
    let phone = PlistOptions::minimal("dev.exact.suite", "Suite");
    let watch = Watch {
        entry: &entry,
        product: &product,
        phone: &phone,
        entitlements: None,
        simulator: true,
        release: true,
        manifest: &manifest,
        app_dir: Some(&app),
        artwork: false,
    };
    let mut properties = product.properties(&phone, &plat, &manifest, Some(&entry));
    properties["CFBundleExecutable"] = json!("Suite");
    properties["NSAppTransportSecurity"] = json!({"NSAllowsLocalNetworking":true});
    let id = properties["CFBundleIdentifier"].as_str().unwrap();
    publication::prepare_extension(bundle, &properties).unwrap();
    fs::copy(bundle.join("rs-background.plan"), bundle.join("watch.plan")).unwrap();
    fs::create_dir_all(bundle.join("assets")).unwrap();
    fs::write(bundle.join("assets/probe.txt"), "asset").unwrap();
    let mut programs = vec![];
    for &lang in LANGS {
        for row in rows(lang) {
            let label = format!("{lang}-{row}");
            let script = fs::read_to_string(row_path(row).join("app.test.contract")).unwrap();
            let script = match row {
                "resource" | "action" => script.split_once("test \"cancels").unwrap().0,
                "concurrent" => {
                    r#"expect text "fast" == "fast:0"
tap "fan-out"
server fan-pending
tap "bump"
expect text "fast" == "fast:1"
expect text "fan" == "none"
server fan-release
expect text "fan" == "50:p0:p1:p2"
tap "refuse-slow"
expect tree has "slow-failed"
expect text "err-code" == "E_REFUSED""#
                }
                "http" => {
                    r#"tap "toggle"
expect text "profile" == "ada"
tap "save-ok"
expect text "saved" == "201:v1:stored"
tap "save-denied"
expect tree has "save-failed"
tap "toggle"
expect text "profile" == ""
tap "toggle"
server profile-pending
tap "toggle"
server profile-cancelled
expect text "profile" == """#
                }
                _ => &script,
            };
            programs.push(json!({"label":label,"script":script,"port":port}));
        }
    }
    fs::write(
        bundle.join("programs.json"),
        serde_json::to_vec(&programs).unwrap(),
    )
    .unwrap();
    let (mut args, _, _) = watch.driver_sources(work, work, &plat).unwrap();
    let model = fs::read_to_string(root().join("apple/watch/WatchApp.swift")).unwrap();
    let swift = work.join("Suite.swift");
    let model = model
        .split_once("@main")
        .unwrap()
        .0
        .replace(
            "private let modules = WatchModules()",
            "let modules = SuiteModules()",
        )
        .replace("\"watch.plan\"", "Program.plan.get()");
    let suite = fs::read_to_string(root().join("apple/tool/src/build/watch_suite.swift")).unwrap();
    fs::write(&swift, format!("{model}\n{suite}")).unwrap();
    args.push(swift.display().to_string());
    args.push(session(&plat, &product).unwrap().display().to_string());
    args.extend(strings(&[
        "-Xlinker",
        "-dead_strip",
        "-o",
        bundle.join("Suite").to_str().unwrap(),
    ]));
    let mut ent = exact_apple_stamp::plist::Entitlements::new(
        &manifest,
        &phone.bundle_id,
        exact_apple_stamp::SdkTarget::Simulator,
        false,
        false,
        false,
    )
    .watch_app(&manifest);
    ent.keychain_access_groups
        .push(ent.application_identifier.clone());
    let sections = swift_link::entitle_simulator(&mut args, bundle, true, &ent).unwrap();
    run_swift(&args, work).unwrap();
    sections.remove().unwrap();
    publication::sign_simulator(bundle).unwrap();
    let sim = tests::boot_watch("watch-services");
    simctl(&["install", &sim.0, bundle.to_str().unwrap()]);
    let dir = simctl(&["get_app_container", &sim.0, id, "data"]);
    let file = Path::new(dir.trim()).join("tmp/progress");
    simctl(&["launch", &sim.0, id]);
    let mut start = std::time::Instant::now();
    let mut last = String::new();
    loop {
        let message = fs::read_to_string(&file).unwrap_or_default();
        if message != last {
            eprintln!("{message}");
            if message.starts_with("OK ") {
                assert_eq!(message, format!("OK {}", programs.len()));
                break;
            }
            assert!(!message.starts_with("ERROR "), "{last}: {message}");
            start = std::time::Instant::now();
            last = message;
        }
        assert!(start.elapsed().as_secs() < 40, "No progress after {last}.");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}
