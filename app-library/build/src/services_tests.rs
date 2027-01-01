use super::*;
use crate::code_text::strip_comments_and_strings;
use std::fs;

#[test]
fn services_need_is_empty_when_compiled_code_uses_no_service() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("Cargo.toml"),
        "[dependencies]\nitoa = \"1\"\n",
    )
    .unwrap();
    fs::create_dir_all(app.path().join("assets")).unwrap();
    fs::write(app.path().join("assets/logo.txt"), "hello").unwrap();
    fs::write(
        app.path().join("app.ts"),
        "export function tsRefresh() { return 'ok'; }\n",
    )
    .unwrap();
    // Comments and string literals mentioning services must not pull any host service in.
    fs::write(
        app.path().join("app.rs"),
        r##"use exact_app::Error;

// secrets::read("tok") files::dirs() sleep(1) background::register("x") life::state()
/* exact_app::life() EXACT_SECRET_READ */
exact_app::export!(PureApp: greet);

#[derive(Default)]
struct PureApp;

impl PureApp {
    async fn greet(&self) -> Result<String, Error> {
        let _note = "secrets::read files::dirs sleep(1) background::register life::state";
        let _raw = r#"exact_app::secrets exact_app::background"#;
        Ok("plain".into())
    }
}
"##,
    )
    .unwrap();
    let manifest = serde_json::json!({
        "app": { "id": "dev.exact.pure", "name": "Pure" },
        "grants": ["secret.keep ts_token", "background.sync"],
        "background_tasks": [{ "id": "sync", "kind": "refresh", "handler": "tsRefresh" }]
    });
    assert_eq!(
        services_need(app.path(), &manifest),
        ServicesNeed::default()
    );
    check_service_grants(app.path(), &serde_json::Value::Null, Some(Host::Ios)).unwrap();
    check_service_grants(app.path(), &serde_json::Value::Null, Some(Host::Android)).unwrap();
    check_service_grants(app.path(), &serde_json::Value::Null, Some(Host::Web)).unwrap();
}

#[test]
fn services_need_detects_each_service_precisely_across_languages() {
    let manifest = serde_json::json!({});

    // Rust helper module under src/ activates only the service it calls.
    let rs = tempfile::tempdir().unwrap();
    fs::write(
        rs.path().join("app.rs"),
        "mod helper;\nexact_app::export!(A: ping);\n#[derive(Default)] struct A;\n",
    )
    .unwrap();
    fs::create_dir_all(rs.path().join("src")).unwrap();
    fs::write(
        rs.path().join("src/helper.rs"),
        "pub async fn go() { let _ = exact_app::files::dirs().await; }\n",
    )
    .unwrap();
    assert_eq!(
        services_need(rs.path(), &manifest),
        ServicesNeed {
            files: true,
            ..Default::default()
        }
    );

    // Exported background_tasks handler activates background even without calling background::*.
    let bg_manifest = serde_json::json!({
        "background_tasks": [{ "id": "sync", "kind": "refresh", "handler": "ping" }]
    });
    assert!(services_need(rs.path(), &bg_manifest).background);

    // C, Swift, and Kotlin each activate only the service they use.
    let c = tempfile::tempdir().unwrap();
    fs::write(
        c.path().join("app.c"),
        "/* EXACT_SECRET_READ */\nEXACT_EXPORT(A, t);\nint f() { return EXACT_TIMER_SET; }\n",
    )
    .unwrap();
    assert_eq!(
        services_need(c.path(), &manifest),
        ServicesNeed {
            timers: true,
            ..Default::default()
        }
    );

    // Multi-language app unions services and grant checks across all compiled files.
    let mixed = tempfile::tempdir().unwrap();
    fs::write(
        mixed.path().join("app.rs"),
        "exact_app::export!(R: r);\nasync fn f() { let _ = exact_app::files::private::read(\"a\").await; }\n",
    )
    .unwrap();
    fs::write(
        mixed.path().join("app.c"),
        "EXACT_EXPORT(C, c);\nvoid g() { exact_secret_send(0, EXACT_SECRET_READ, \"tok\", 0, 0, 0, 0, 0, 0, 0); }\n",
    )
    .unwrap();
    assert_eq!(
        services_need(mixed.path(), &manifest),
        ServicesNeed {
            secrets: true,
            files: true,
            ..Default::default()
        }
    );
    let err = check_service_grants(mixed.path(), &manifest, Some(Host::Ios)).unwrap_err();
    assert!(err.contains("secret.keep"), "{err}");

    let swift = tempfile::tempdir().unwrap();
    fs::write(
        swift.path().join("app.swift"),
        "let exactApp = exactExport(A.self, \"s\")\nfunc f() async throws { _ = try await helperSecret() }\n",
    )
    .unwrap();
    // Sibling .swift file activates secrets and biometric unlock check.
    fs::write(
        swift.path().join("Helper.swift"),
        "func helperSecret() async throws -> [UInt8]? {\n  let o = Secrets.Options(unlock: .userPresence, accessGroup: \"TEAM.shared\")\n  return try await Secrets.read(\"k\", options: o)\n}\n",
    )
    .unwrap();
    assert_eq!(
        services_need(swift.path(), &manifest),
        ServicesNeed {
            secrets: true,
            ..Default::default()
        }
    );
    let with_secret = serde_json::json!({ "grants": ["secret.keep k"] });
    let err = check_service_grants(swift.path(), &with_secret, Some(Host::Ios)).unwrap_err();
    assert!(
        err.contains("apple.permissions.NSFaceIDUsageDescription"),
        "{err}"
    );
    let with_face = serde_json::json!({
        "grants": ["secret.keep k"],
        "apple": { "permissions": { "NSFaceIDUsageDescription": "Unlock" } }
    });
    let err = check_service_grants(swift.path(), &with_face, Some(Host::Ios)).unwrap_err();
    assert!(err.contains("host.ios.keychainGroups"), "{err}");

    let kt = tempfile::tempdir().unwrap();
    fs::write(
        kt.path().join("app.kt"),
        "val exactApp = exactExport(::A, \"l\")\nsuspend fun f() { helperLife() }\n",
    )
    .unwrap();
    // Sibling .kt file activates life and timers.
    fs::write(
        kt.path().join("Helper.kt"),
        "suspend fun helperLife() { Life.state(); withTimeoutMs(50L) { sleepMs(10L) } }\n",
    )
    .unwrap();
    assert_eq!(
        services_need(kt.path(), &manifest),
        ServicesNeed {
            timers: true,
            life: true,
            ..Default::default()
        }
    );

    // Zero-service Swift and Kotlin apps link zero host services (P9).
    let swift_pure = tempfile::tempdir().unwrap();
    fs::write(
        swift_pure.path().join("app.swift"),
        "// Secrets.read(\"k\") Files.dirs() Time.sleep(milliseconds: 1)\nlet exactApp = exactExport(P.self, \"p\")\nfinal class P { func p() -> String { \"Secrets.read\" } }\n",
    )
    .unwrap();
    assert_eq!(
        services_need(swift_pure.path(), &manifest),
        ServicesNeed::default()
    );

    let kt_pure = tempfile::tempdir().unwrap();
    fs::write(
        kt_pure.path().join("app.kt"),
        "// Secrets.read(\"k\") Files.dirs() sleepMs(1)\nval exactApp = exactExport(::P, \"p\")\nclass P { fun p(): String = \"Secrets.read\" }\n",
    )
    .unwrap();
    assert_eq!(
        services_need(kt_pure.path(), &manifest),
        ServicesNeed::default()
    );
}

#[test]
fn check_service_grants_names_every_missing_grant_and_setting() {
    let dir = tempfile::tempdir().unwrap();
    let write_rs = |body: &str| {
        fs::write(
            dir.path().join("app.rs"),
            format!("exact_app::export!(A: run);\n{body}\n"),
        )
        .unwrap();
    };
    let empty = serde_json::json!({});

    // Missing net.fetch
    write_rs("async fn f() { let _ = exact_app::http::get(\"https://a.test\").send().await; }");
    let err = check_service_grants(dir.path(), &empty, None).unwrap_err();
    assert!(err.contains("net.fetch"), "{err}");
    let with_fetch = serde_json::json!({ "grants": ["net.fetch https://a.test"] });
    check_service_grants(dir.path(), &with_fetch, Some(Host::Ios)).unwrap();

    // Missing secret.keep + Web refusal
    write_rs("async fn f() { let _ = exact_app::secrets::read(\"tok\").await; }");
    let err = check_service_grants(dir.path(), &empty, Some(Host::Android)).unwrap_err();
    assert!(err.contains("secret.keep"), "{err}");
    let web_err = check_service_grants(dir.path(), &empty, Some(Host::Web)).unwrap_err();
    assert!(web_err.to_lowercase().contains("web"), "{web_err}");
    let with_secret = serde_json::json!({ "grants": ["secret.keep tok"] });
    check_service_grants(dir.path(), &with_secret, Some(Host::Ios)).unwrap();

    // Missing NSFaceIDUsageDescription on iOS for biometric unlock
    write_rs(
        "async fn f() { let o = exact_app::secrets::Options::new().unlock(exact_app::secrets::UnlockPolicy::UserPresence); let _ = exact_app::secrets::read_with(\"tok\", &o).await; }",
    );
    let err = check_service_grants(dir.path(), &with_secret, Some(Host::Ios)).unwrap_err();
    assert!(
        err.contains("apple.permissions.NSFaceIDUsageDescription"),
        "{err}"
    );
    check_service_grants(dir.path(), &with_secret, Some(Host::Android)).unwrap();
    let with_face = serde_json::json!({
        "grants": ["secret.keep tok"],
        "apple": { "permissions": { "NSFaceIDUsageDescription": "Unlock secret" } }
    });
    check_service_grants(dir.path(), &with_face, Some(Host::Ios)).unwrap();

    // Missing host.ios.keychainGroups for shared access group
    write_rs(
        "async fn f() { let o = exact_app::secrets::Options::new().access_group(\"TEAM.shared\"); let _ = exact_app::secrets::read_with(\"tok\", &o).await; }",
    );
    let err = check_service_grants(dir.path(), &with_secret, Some(Host::Ios)).unwrap_err();
    assert!(err.contains("host.ios.keychainGroups"), "{err}");
    let with_kc = serde_json::json!({
        "grants": ["secret.keep tok"],
        "host": { "ios": { "keychainGroups": ["org.example.shared"] } }
    });
    check_service_grants(dir.path(), &with_kc, Some(Host::Ios)).unwrap();

    // Missing host.ios.appGroups / host.macos.appGroups when reading dirs.shared
    write_rs("async fn f() { let d = exact_app::files::dirs().await.unwrap(); let _ = d.shared; }");
    let ios_err = check_service_grants(dir.path(), &empty, Some(Host::Ios)).unwrap_err();
    assert!(ios_err.contains("host.ios.appGroups"), "{ios_err}");
    let mac_err = check_service_grants(dir.path(), &empty, Some(Host::Macos)).unwrap_err();
    assert!(mac_err.contains("host.macos.appGroups"), "{mac_err}");
    let with_groups = serde_json::json!({
        "host": {
            "ios": { "appGroups": ["group.org.example.shared"] },
            "macos": { "appGroups": ["TEAM.group.org.example.shared"] }
        }
    });
    check_service_grants(dir.path(), &with_groups, Some(Host::Ios)).unwrap();
    check_service_grants(dir.path(), &with_groups, Some(Host::Macos)).unwrap();

    // Missing background.sync, missing background_tasks on iOS/Android, and Web refusal
    write_rs(
        "async fn f() { let _ = exact_app::background::register(\"sync\", &exact_app::background::TaskSpec::refresh(\"tick\")).await; }",
    );
    let err = check_service_grants(dir.path(), &empty, None).unwrap_err();
    assert!(err.contains("background.sync"), "{err}");
    let web_err = check_service_grants(dir.path(), &empty, Some(Host::Web)).unwrap_err();
    assert!(web_err.to_lowercase().contains("web"), "{web_err}");
    let bg_grant_only = serde_json::json!({ "grants": ["background.sync"] });
    check_service_grants(dir.path(), &bg_grant_only, None).unwrap();
    for host in [Host::Ios, Host::Android] {
        let err = check_service_grants(dir.path(), &bg_grant_only, Some(host)).unwrap_err();
        assert!(err.contains("background_tasks"), "{host:?}: {err}");
    }
    let bg_full = serde_json::json!({
        "grants": ["background.sync"],
        "background_tasks": [{ "id": "sync", "kind": "refresh", "handler": "tick" }]
    });
    check_service_grants(dir.path(), &bg_full, Some(Host::Ios)).unwrap();
    check_service_grants(dir.path(), &bg_full, Some(Host::Android)).unwrap();
}

#[test]
fn services_need_detects_transfers_ignores_non_src_dirs_and_handles_c_comments() {
    let dir = tempfile::tempdir().unwrap();
    let empty = serde_json::json!({});

    // Unrelated directory outside `src/` must not trigger service detection.
    fs::create_dir_all(dir.path().join("other")).unwrap();
    fs::write(
        dir.path().join("other/unused.rs"),
        "fn f() { let _ = exact_app::http::background_download(\"u\", \"p\"); }",
    )
    .unwrap();
    fs::write(dir.path().join("app.rs"), "exact_app::export!(A: ping);\n").unwrap();
    let need = services_need(dir.path(), &empty);
    assert!(!need.transfers);

    // Inside `src/`, background transfer calls set `need.transfers`.
    fs::create_dir_all(dir.path().join("src")).unwrap();
    fs::write(
        dir.path().join("src/dl.rs"),
        "async fn f() { let _ = exact_app::http::forget_background_transfer(\"id\").await; }",
    )
    .unwrap();
    let need = services_need(dir.path(), &empty);
    assert!(need.transfers);

    // C non-nested block comment: `/* /* */` ends at the first `*/`, so real code after it is seen.
    let c_dir = tempfile::tempdir().unwrap();
    fs::write(
        c_dir.path().join("app.c"),
        "/* /* */ void f(void) { exact_http_get(\"https://a.test\"); }\n",
    )
    .unwrap();
    let err = check_service_grants(c_dir.path(), &empty, None).unwrap_err();
    assert!(err.contains("net.fetch"), "{err}");

    // Triple-quoted strings and Rust `cr#"..."#` strings are stripped.
    assert!(
        !strip_comments_and_strings("let s = cr#\"http::get(\"x\")\"#;", Language::Rust)
            .contains("http::get")
    );
    assert!(
        !strip_comments_and_strings("let s = \"\"\"http::get(\"x\")\"\"\";", Language::Rust)
            .contains("http::get")
    );
}

#[test]
fn services_need_detects_cpp_zig_laser_and_blood_including_sibling_files() {
    let empty = serde_json::json!({});

    // C++20: detects timers, secrets, transfers, sockets, packages without false positives.
    let cpp = tempfile::tempdir().unwrap();
    fs::write(
        cpp.path().join("app.cpp"),
        "// exact::secrets::read(\"x\")\nexact::Task<void> go() { co_await exact::sleep(1); auto s = co_await exact::socket::connect(\"wss://a.test\"); auto d = co_await exact::packages::device::get_info(); }\n",
    )
    .unwrap();
    assert_eq!(
        services_need(cpp.path(), &empty),
        ServicesNeed {
            timers: true,
            sockets: true,
            packages: true,
            ..Default::default()
        }
    );

    // Zig: detects sibling .zig file, secrets, files, background transfers.
    let zig = tempfile::tempdir().unwrap();
    fs::write(zig.path().join("app.zig"), "pub const App = struct {};\n").unwrap();
    fs::write(
        zig.path().join("helper.zig"),
        "// exact.timers.sleep\nfn f() void { exact.secrets.read(call, \"k\", null, cb, null); exact.transfers.list(call, null, cb, null); }\n",
    )
    .unwrap();
    assert_eq!(
        services_need(zig.path(), &empty),
        ServicesNeed {
            secrets: true,
            transfers: true,
            ..Default::default()
        }
    );
    let err_net = check_service_grants(zig.path(), &empty, Some(Host::Ios)).unwrap_err();
    assert!(err_net.contains("net.fetch"), "{err_net}");
    let with_net = serde_json::json!({ "grants": ["net.fetch https://a.test"] });
    let err_sec = check_service_grants(zig.path(), &with_net, Some(Host::Ios)).unwrap_err();
    assert!(err_sec.contains("secret.keep"), "{err_sec}");

    // Laser S: detects files, background, ws, and packages in sibling .lsr files.
    let lsr = tempfile::tempdir().unwrap();
    fs::write(lsr.path().join("app.lsr"), "use exact_app\n").unwrap();
    fs::write(
        lsr.path().join("worker.lsr"),
        "fn go(call: u64):\n\tfile_private_read(call, \"a\", 1, 0)\n\tbg_register(call, \"sync\", 0, \"tick\", 0, false, false, 1, 0)\n\tws_connect(call, \"wss://a.test\", 1, 0)\n\tpkg_device_get_info(call, 1, 0)\n",
    )
    .unwrap();
    assert_eq!(
        services_need(lsr.path(), &empty),
        ServicesNeed {
            files: true,
            background: true,
            sockets: true,
            packages: true,
            ..Default::default()
        }
    );

    // Blood: detects timers, life, http, and packages.
    let bld = tempfile::tempdir().unwrap();
    fs::write(
        bld.path().join("app.blood"),
        "fn go(call: exact.Call) { exact.timer_set(call, 1, 1, 0); exact.life_state(call); exact.http_open_stream(call, \"GET\", \"https://a.test\", 1, 0); exact_packages.device_get_info(call, 1, 0); }\n",
    )
    .unwrap();
    assert_eq!(
        services_need(bld.path(), &empty),
        ServicesNeed {
            timers: true,
            life: true,
            packages: true,
            ..Default::default()
        }
    );
    let err = check_service_grants(bld.path(), &empty, Some(Host::Ios)).unwrap_err();
    assert!(err.contains("net.fetch"), "{err}");
}

#[test]
fn services_need_detects_5bc_for_swift_and_kotlin() {
    let empty = serde_json::json!({});

    // Swift 5b + 5c APIs
    let sw = tempfile::tempdir().unwrap();
    fs::write(
        sw.path().join("app.swift"),
        r#"import ExactApp
import ExactPackages
let exactApp = exactExport(App.self, "run")
final class App {
  func run(_ out: EveryStream<Double>) async throws {
    _ = try await HTTP.backgroundDownload("https://a.test/f", to: "f").start()
    _ = try await Socket.connect("wss://a.test/ws").open()
    _ = try await Device.getInfo()
    _ = try await Platform.mainThread { _ in 1 }
    try refreshAll()
    try await out.send(1.0)
  }
}
"#,
    )
    .unwrap();
    assert_eq!(
        services_need(sw.path(), &empty),
        ServicesNeed {
            sockets: true,
            transfers: true,
            packages: true,
            platform: true,
            streams: true,
            refresh: true,
            ..Default::default()
        }
    );
    let err = check_service_grants(sw.path(), &empty, Some(Host::Ios)).unwrap_err();
    assert!(
        err.contains("net.fetch"),
        "expected net.fetch refusal: {err}"
    );
    let with_fetch = serde_json::json!({ "grants": ["net.fetch https://a.test"] });
    let err_ws = check_service_grants(sw.path(), &with_fetch, Some(Host::Ios)).unwrap_err();
    assert!(
        err_ws.contains("net.websocket"),
        "expected net.websocket refusal: {err_ws}"
    );

    // Kotlin 5b + 5c APIs (including Web refusals for transfers, TCP/UDP, platform)
    let kt = tempfile::tempdir().unwrap();
    fs::write(
        kt.path().join("app.kt"),
        r#"import exact.app.*
import exact.packages.Device
val exactApp = exactExport(::App, "run")
class App {
  suspend fun run(out: Stream<Double>) {
    Http.backgroundDownload("https://a.test/f", "f").start()
    Socket.connect("wss://a.test/ws").open()
    Device.getInfo()
    Platform.mainThread { 1 }
    refreshAll()
    out.send(1.0)
  }
}
"#,
    )
    .unwrap();
    assert_eq!(
        services_need(kt.path(), &empty),
        ServicesNeed {
            sockets: true,
            transfers: true,
            packages: true,
            platform: true,
            streams: true,
            refresh: true,
            ..Default::default()
        }
    );
    let with_all = serde_json::json!({
        "grants": ["net.fetch https://a.test", "net.websocket wss://a.test"]
    });
    let web_tx_err = check_service_grants(kt.path(), &with_all, Some(Host::Web)).unwrap_err();
    assert!(
        web_tx_err.to_lowercase().contains("web") || web_tx_err.to_lowercase().contains("browser"),
        "expected web transfer refusal: {web_tx_err}"
    );

    let kt_tcp = tempfile::tempdir().unwrap();
    fs::write(
        kt_tcp.path().join("app.kt"),
        "import java.net.ServerSocket\nval exactApp = exactExport(::App, \"p\")\nclass App { fun p() { ServerSocket(0).close() } }\n",
    )
    .unwrap();
    let web_tcp_err = check_service_grants(kt_tcp.path(), &empty, Some(Host::Web)).unwrap_err();
    assert!(
        web_tcp_err.to_lowercase().contains("tcp") || web_tcp_err.to_lowercase().contains("web"),
        "expected web tcp refusal: {web_tcp_err}"
    );
}

fn need_of(file: &str, code: &str) -> ServicesNeed {
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join(file), code).unwrap();
    services_need(app.path(), &serde_json::json!({}))
}

#[test]
fn a_service_is_found_however_the_code_names_it() {
    type Service = fn(ServicesNeed) -> bool;
    let timers: Service = |need| need.timers;
    let secrets: Service = |need| need.secrets;
    let cases: &[(&str, &str, Service)] = &[
        ("app.cpp", "co_await exact::sleep_ms(50);", timers),
        ("app.cpp", "co_await exact::timeout_ms(50, work());", timers),
        ("app.cpp", "auto t = exact::Instant::now();", timers),
        ("app.cpp", "using namespace exact;\nauto t = sleep_ms(5);", timers),
        ("app.cpp", "namespace s = exact::secrets;\ns::read(\"k\");", secrets),
        ("app.cpp", "auto s = R\"(she said \"hi)\";\nexact::secrets::read(\"k\");", secrets),
        ("app.lsr", "use exact_app\nfn f(rt: u64) -> u64:\n\treturn clock_now_ms(rt)", timers),
        ("app.lsr", "use exact_app as ex\nfn f(call: u64):\n\tex_secret_read(call, \"k\", 1, 0)", secrets),
        ("app.blood", "fn f(rt: exact.Runtime) -> u64 { exact.clock_now_ms(rt) }", timers),
        ("app.zig", "const secrets = @import(\"exact_app\").secrets;", secrets),
        ("app.zig", "const ex = @import(\"exact_app\");\nconst s = ex.secrets;", secrets),
        ("app.zig", "const exact = @import(\"exact_app\");\nconst s = \n    \\\\He is 6'1\" tall\n;\nfn f() void { exact.secrets.read(); }", secrets),
    ];
    for (file, code, found) in cases {
        assert!(found(need_of(file, code)), "{file}: {code}");
    }
}

#[test]
fn an_app_s_own_functions_are_no_services() {
    for (file, code) in [
        (
            "app.rs",
            "fn transfer_list() {}\nfn f() { transfer_list(); ws_send(); timer_set(1); }",
        ),
        (
            "app.swift",
            "func http_get(_ n: Int) {}\nfunc f() { http_get(1); secret_read() }",
        ),
        (
            "app.c",
            "void transfer_cancel(int id);\nvoid f(void) { transfer_cancel(1); life_state(); }",
        ),
        ("app.blood", "fn f() { app.http_get(1); secret_word() }"),
        (
            "app.lsr",
            "use exact_app\nfn secret_word() -> u32:\n\treturn 1",
        ),
    ] {
        assert_eq!(need_of(file, code), ServicesNeed::default(), "{file}");
        let app = tempfile::tempdir().unwrap();
        fs::write(app.path().join(file), code).unwrap();
        check_service_grants(app.path(), &serde_json::json!({}), None).unwrap();
    }
}

#[test]
fn files_that_the_code_includes_are_read_and_others_are_not() {
    let app = tempfile::tempdir().unwrap();
    let write = |path: &str, code: &str| {
        let path = app.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, code).unwrap();
    };
    let need = || services_need(app.path(), &serde_json::json!({}));
    write(
        "net/store.hpp",
        "inline auto f() { return exact::secrets::read(\"k\"); }",
    );
    write(
        "server/tool.zig",
        "const exact = @import(\"exact_app\");\nconst f = exact.files;",
    );
    write(
        "lib/store.zig",
        "const exact = @import(\"exact_app\");\nconst l = exact.life;",
    );
    write("wait/mod.rs", "mod inner;");
    write(
        "wait/inner.rs",
        "pub async fn f() { exact_app::sleep(D).await }",
    );
    write("app.cpp", "");
    write("app.zig", "");
    write("app.rs", "");
    assert_eq!(need(), ServicesNeed::default());
    write("app.cpp", "#include \"net/store.hpp\"");
    write("app.zig", "const store = @import(\"lib/store.zig\");");
    write("app.rs", "pub(crate) mod wait;");
    let found = need();
    assert!(found.secrets && found.life && found.timers, "{found:?}");
    assert!(!found.files, "{found:?}");
}

#[test]
fn packages_are_found_through_a_name_of_the_app_s_own() {
    for (file, code) in [
        (
            "app.zig",
            "const device = @import(\"exact_packages\").device;",
        ),
        (
            "app.zig",
            "const p = @import(\"exact_packages\");\nconst d = p.device;",
        ),
        (
            "app.cpp",
            "namespace pk = exact::packages;\npk::device::get_info();",
        ),
        (
            "app.cpp",
            "using namespace exact::packages;\ndevice::get_info();",
        ),
        (
            "app.lsr",
            "use exact_packages as pk\nfn f(call: u64):\n\tpk_pkg_device_get_info(call, 1, 0)",
        ),
    ] {
        let app = tempfile::tempdir().unwrap();
        fs::write(app.path().join(file), code).unwrap();
        let found = crate::codegen_packages::scan_compiled_package_refs(app.path());
        assert!(found.contains_key("@exact/device"), "{file}: {code}");
    }
}

/// Every name that the C++ and Zig kits offer directly is a service, or listed here as none.
#[test]
fn no_part_of_the_cpp_and_zig_kits_is_unknown() {
    let zig = include_str!("../../zig/exact_app.zig");
    for line in zig.lines() {
        let Some((name, _)) = line
            .strip_prefix("pub const ")
            .and_then(|rest| rest.split_once(" = "))
            .filter(|(_, full)| full.starts_with("services.") || full.starts_with("net."))
        else {
            continue;
        };
        let is_type = name.starts_with(char::is_uppercase) && name != "Refresher";
        if is_type || name == "offWake" {
            continue;
        }
        let code = format!("const exact = @import(\"exact_app\");\nconst x = exact.{name};");
        assert_ne!(need_of("app.zig", &code), ServicesNeed::default(), "{name}");
    }
    let cpp = [
        include_str!("../../cpp/exact_services.hpp"),
        include_str!("../../cpp/exact_streams.hpp"),
        include_str!("../../cpp/exact_ws.hpp"),
    ];
    for line in cpp.iter().flat_map(|kit| kit.lines()) {
        let Some(name) = line.strip_prefix("namespace ") else {
            continue;
        };
        let name = name.trim_end_matches(" {");
        if name == "exact" || name.contains("detail") || matches!(name, "keys" | "private_files") {
            continue;
        }
        let code = format!("auto x = exact::{name}::f();");
        assert_ne!(need_of("app.cpp", &code), ServicesNeed::default(), "{name}");
    }
}
