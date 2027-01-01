//! A wake of a background task sends the `exact:http` requests of its handler.
use super::*;

#[test]
fn a_handler_is_verified_with_what_a_wake_supplies() {
    let plan = sample_plan();
    let mut manifest = contract::Manifest::default();
    manifest.json = serde_json::json!({
        "background_tasks": [{ "id": "vehicle", "kind": "refresh", "handler": "refreshVehicle" }]
    });
    for (import, grant) in [
        ("exact:secrets", "secret.keep totp.entries"),
        ("exact:http", "net.fetch https://api.example.test"),
    ] {
        let keeps = import == "exact:secrets";
        let name = if keeps { "read" } else { "fetch" };
        let source = |handler: &str| {
            format!(
                "import {{ {name} }} from \"{import}\";\nfunction {handler}() {{ return true; }}\nfunction other() {{ return {name}(\"totp.entries\"); }}\nexport {{ {handler}, other }};"
            )
        };
        let bytes = |handler: &str| {
            let text = source(handler);
            let range = text.rfind("export {").unwrap()..text.len();
            let bindings = [handler, "other"].map(|n| (n.to_owned(), n.to_owned()));
            let input = exact_js_ibex_compile::BundleInput::admit(&text, range.clone(), &bindings);
            let input = input.unwrap();
            let input = if keeps {
                input.with_secrets()
            } else {
                input.with_http()
            };
            let module =
                exact_js_ibex_compile::compile_bundle("app.bundle.mjs", &input, Some(range));
            let (module, lines) = (module.unwrap(), [grant.to_owned()]);
            if keeps {
                module.with_secret_grants(&lines).bytes
            } else {
                module.with_fetch_grants(&lines).bytes
            }
        };
        let verify = |ibc: &[u8]| prepare("com.example.dash", &manifest, &plan, Some(ibc), false);
        let verified = verify(&bytes("refreshVehicle"));
        assert_eq!(verified.unwrap().len(), 1);
        if !keeps {
            let refused = prepare(
                "com.example.dash",
                &pressed_manifest("answer"),
                &pressed_plan(),
                Some(&bytes("answer")),
                false,
            )
            .unwrap_err()
            .to_string();
            assert!(
                refused.contains("Live Activity press") && refused.contains("exact:http"),
                "{refused}"
            );
        }
        let missing = verify(&bytes("renamed")).unwrap_err().to_string();
        assert!(missing.contains("refreshVehicle"), "{missing}");
    }
    // 1.5: A Live Activity press cannot run an app.ts that imports `exact:app`.
    let text = "function answer(a, n, v) { return a + n + v; }\nexport { answer };";
    let range = text.rfind("export {").unwrap()..text.len();
    let bindings = [("answer".into(), "answer".into())];
    let input = exact_js_ibex_compile::BundleInput::admit(text, range.clone(), &bindings).unwrap();
    let direct_trailer = exact_js_api::direct::DirectTrailer {
        tables: Vec::new(),
        functions: vec![exact_js_api::direct::DirectFunction {
            name: "best".into(),
            params: Vec::new(),
            ret: exact_js_api::direct::DirectReturn::Number,
        }],
    };
    let direct_ibc = exact_js_ibex_compile::compile_bundle("app.bundle.mjs", &input, Some(range))
        .unwrap()
        .with_direct_trailer(&direct_trailer)
        .bytes;
    let refused = prepare(
        "com.example.dash",
        &pressed_manifest("answer"),
        &pressed_plan(),
        Some(&direct_ibc),
        false,
    )
    .unwrap_err()
    .to_string();
    assert!(
        refused.contains("Live Activity press") && refused.contains("exact:app"),
        "{refused}"
    );
}

/// The transport reaches each task of an app that imports `exact:http`, and no press.
#[test]
fn only_the_tasks_of_an_app_with_http_get_a_transport() {
    let mut manifest = contract::Manifest::default();
    manifest.json = serde_json::json!({
        "background_tasks": [
            { "id": "vehicle", "kind": "refresh", "handler": "refreshVehicle" },
            { "id": "nights", "kind": "module", "handler": "drainOutbox" }
        ]
    });
    let ibc = valid_sample_ibc();
    let tasks = prepare(
        "com.example.dash",
        &manifest,
        &sample_plan(),
        Some(&ibc),
        false,
    )
    .unwrap();
    let presses = [("fast".to_owned(), "refreshVehicle".to_owned())];
    let sends = "exactInvokeBundledBackgroundHandler(name, context, prepareHTTP: { WakeHTTP($0, context, name) })";
    let plain = "exactInvokeBundledBackgroundHandler(name, context)";
    for app_modules in [false, true] {
        let emit = |tasks: &[_], http| {
            let mut out = String::new();
            emit_hooks(
                &mut out,
                tasks,
                &presses,
                &std::collections::BTreeSet::new(),
                app_modules,
                http,
                false,
                false,
                false,
                None,
                false,
            );
            out
        };
        let with = emit(&tasks, true);
        assert_eq!(with.matches(sends).count(), 2, "{with}");
        assert!(!with.contains(plain), "{with}");
        assert_eq!(with.matches("WakeHTTP").count(), 2, "{with}");
        assert!(
            with.contains("exactInvokeBundledBackgroundHandler(source, context, args)"),
            "{with}"
        );
        let without = emit(&tasks, false);
        assert_eq!(without.matches(plain).count(), 2, "{without}");
        assert!(!without.contains("WakeHTTP"), "{without}");
        assert!(!emit(&[], true).contains("WakeHTTP"));
    }
}

/// Runs the emitted hook and `WakeHTTP.swift` with doubles of the native functions.
#[cfg(target_os = "macos")]
#[test]
fn a_wake_installs_its_transport_and_expiry_cancels_it() {
    let mut manifest = contract::Manifest::default();
    manifest.json = serde_json::json!({
        "background_tasks": [{ "id": "vehicle", "kind": "refresh", "handler": "refreshVehicle" }]
    });
    let ibc = valid_sample_ibc();
    let tasks = prepare(
        "com.example.dash",
        &manifest,
        &sample_plan(),
        Some(&ibc),
        false,
    )
    .unwrap();
    let presses = [("fast".to_owned(), "refreshVehicle".to_owned())];
    let mut hook = String::from("import Foundation\n");
    emit_hooks(
        &mut hook,
        &tasks,
        &presses,
        &std::collections::BTreeSet::new(),
        false,
        true,
        false,
        false,
        false,
        None,
        false,
    );

    let system = SCHEDULER.replace(
        "public final class AppDelegate: NSObject {}\n",
        "public class UIApplication: NSObject { public struct LaunchOptionsKey: Hashable {} }\n\
         @MainActor public final class AppDelegate: NSObject {}\n",
    );
    assert_ne!(system, SCHEDULER);
    let probe = r#"
import Foundation

typealias Start = @convention(c) (
  UnsafePointer<UInt8>?, Int, UnsafePointer<UInt8>?, Int, UnsafeRawPointer?, UnsafeRawPointer?
) -> UnsafeMutableRawPointer?
typealias Control = @convention(c) (UnsafeMutableRawPointer?, Bool) -> Void
func startIbexHTTP(
  _: UnsafePointer<UInt8>?, _: Int, _: UnsafePointer<UInt8>?, _: Int, _: UnsafeRawPointer?,
  _: UnsafeRawPointer?
) -> UnsafeMutableRawPointer? { nil }
func controlIbexHTTP(_: UnsafeMutableRawPointer?, _: Bool) {}

final class Native: @unchecked Sendable {
  var log: [String] = []
  var installs = true
  var duringCall: () -> Void = {}
  let reply = UnsafeMutablePointer<UInt8>.allocate(capacity: 2)
}
let native = Native()

func exact_wake_http_install(
  _: UnsafeMutableRawPointer, _ name: UnsafePointer<UInt8>?, _ count: Int, _: Start, _: Control
) -> UnsafeMutableRawPointer? {
  let handler = String(decoding: UnsafeBufferPointer(start: name, count: count), as: UTF8.self)
  native.log.append("install \(handler)")
  return native.installs ? UnsafeMutableRawPointer(bitPattern: 2) : nil
}
func exact_wake_http_cancel(_: UnsafeMutableRawPointer) { native.log.append("cancel") }
func exact_wake_http_free(_: UnsafeMutableRawPointer) { native.log.append("free") }
func exact_ibex_carrier_call(
  _: UnsafeMutableRawPointer, _: UnsafePointer<UInt8>?, _: Int, _: UnsafePointer<UInt8>?, _: Int,
  _ out: UnsafeMutablePointer<UnsafePointer<UInt8>?>, _ count: UnsafeMutablePointer<Int>
) -> Bool {
  native.log.append("call")
  native.duringCall()
  native.reply[0] = 1
  native.reply[1] = 1
  out.pointee = UnsafePointer(native.reply)
  count.pointee = 2
  return true
}
func loadBundledPlan() throws -> Data { Data([1]) }

@main struct Probe {
  @MainActor static func main() {
    func check(_ log: [String], _ outcome: Bool, _ what: String) {
      guard native.log == log, outcome else {
        fputs("FAIL: \(what): \(native.log)\n", stderr)
        exit(1)
      }
      native.log = []
    }
    let app = AppDelegate()
    _ = app.application(UIApplication(), didFinishLaunchingWithOptions: nil)
    let handler = exactBackgroundHost(for: app)!.handler(for: "vehicle")!

    var wake = ExactBackgroundWakeContext(moduleTask: "vehicle")
    var outcome = handler.run(context: wake)
    check(["install refreshVehicle", "call", "free"], outcome == .done, "a wake sends")

    // The ticket is gone, so a late expiry reaches nothing.
    wake.expire()
    check([], true, "expiry after the wake")

    wake = ExactBackgroundWakeContext(moduleTask: "vehicle")
    native.duringCall = { wake.expire() }
    outcome = handler.run(context: wake)
    check(
      ["install refreshVehicle", "call", "cancel", "free"], outcome == .retry,
      "expiry cancels the request and discards the reply")
    native.duringCall = {}

    native.installs = false
    outcome = handler.run(context: ExactBackgroundWakeContext(moduleTask: "vehicle"))
    check(["install refreshVehicle"], outcome == .retry, "a refused transport runs no handler")
    native.installs = true

    outcome = exactRunActivityPress(
      "refreshVehicle", ExactBackgroundWakeContext(moduleTask: "press"), Data([6, 0, 0, 0, 0]))
    check(["call"], outcome == .done, "a press gets no transport")
  }
}
"#;
    let adapted = |source: &str| {
        [
            "BackgroundTasks",
            "ExactBackgroundAdapter",
            "ExactModules",
            "UIKit",
        ]
        .iter()
        .fold(source.to_owned(), |text, module| {
            text.replace(&format!("import {module}\n"), "")
        })
    };
    let read = |path: &str| adapted(&fs::read_to_string(root().join(path)).unwrap());
    let hook = adapted(&hook);
    let transport = read("apple/background/WakeHTTP.swift");
    let host = format!(
        "{}\n{}",
        read("apple/background/BackgroundHost.swift"),
        read("apple/background/BackgroundIbex.swift")
    );
    let store = read("modules/packages/background/swift/ExactBackgroundStore.swift");
    let run = |hook: &str, transport: &str| -> std::result::Result<(), String> {
        let dir = tempfile::tempdir().unwrap();
        let mut compile = std::process::Command::new("swiftc");
        compile.args(["-swift-version", "5", "-o"]);
        compile.arg(dir.path().join("probe"));
        for (name, text) in [
            ("System", &*system),
            ("Store", &*store),
            ("Host", &*host),
            ("Transport", transport),
            ("Hook", hook),
            ("Probe", probe),
        ] {
            let path = dir.path().join(name).with_extension("swift");
            fs::write(&path, text).unwrap();
            compile.arg(path);
        }
        let built = compile.output().unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        fs::write(dir.path().join("app.ibc"), [1]).unwrap();
        let out = std::process::Command::new(dir.path().join("probe"))
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&out.stderr).into_owned();
        out.status.success().then_some(()).ok_or(error)
    };
    let without = |text: &str, part: &str| {
        assert_eq!(text.matches(part).count(), 1, "{text}");
        text.replace(part, "")
    };
    let unwired = without(&hook, ", prepareHTTP: { WakeHTTP($0, context, name) }");
    let deaf = without(
        &transport,
        "    context.onExpire { [weak self] in self?.cancel() }\n",
    );
    std::thread::scope(|scope| {
        let whole = scope.spawn(|| run(&hook, &transport));
        let unwired = scope.spawn(|| run(&unwired, &transport));
        let deaf = scope.spawn(|| run(&hook, &deaf));
        whole.join().unwrap().unwrap();
        let error = unwired.join().unwrap().unwrap_err();
        assert!(error.contains("FAIL: a wake sends"), "{error}");
        let error = deaf.join().unwrap().unwrap_err();
        assert!(error.contains("FAIL: expiry cancels"), "{error}");
    });
}

#[test]
fn item_7_background_transfers_delegate_emitted_only_when_selected() {
    let mut plain = String::new();
    SwiftHooks {
        app_code: true,
        app_http: true,
        ..SwiftHooks::default()
    }
    .emit(&mut plain);
    assert!(
        plain.contains("func makeLibraryTransferHooks() -> ExactLibraryTransferHooks? { nil }"),
        "HTTP app without transfers must emit nil transfer hooks stub"
    );
    assert!(
        !plain.contains("handleEventsForBackgroundURLSession"),
        "HTTP app without transfers must not emit AppDelegate background session hook (P9)"
    );

    let mut with_transfers = String::new();
    SwiftHooks {
        app_code: true,
        app_http: true,
        app_services: exact_library_build::ServicesNeed {
            transfers: true,
            ..Default::default()
        },
        ..SwiftHooks::default()
    }
    .emit(&mut with_transfers);
    assert!(
        with_transfers.contains("handleEventsForBackgroundURLSession"),
        "app with transfers must emit AppDelegate background session hook"
    );
    assert!(
        with_transfers.contains("exactHandleLibraryBackgroundURLSession")
            && with_transfers.contains("exact_library_transfer_wake"),
        "app with transfers must wire exactHandleLibraryBackgroundURLSession and headless wake"
    );
    assert!(
        !with_transfers
            .contains("func makeLibraryTransferHooks() -> ExactLibraryTransferHooks? { nil }"),
        "app with transfers must link real LibraryHttpTransfers instead of nil stub"
    );
}

#[test]
fn adapter_preserves_missing_compiler_diagnostic() {
    use std::process::Command;

    const CHILD: &str = "EXACT_TEST_MISSING_COMPILER";
    let temp = tempfile::tempdir().unwrap();
    let out = temp.path();
    if std::env::var_os(CHILD).is_none() {
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "adapter_preserves_missing_compiler_diagnostic",
                "--nocapture",
            ])
            .env("EXACT_APPLE_TOOLS", out)
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
        return;
    }
    let error = crate::build::clipboard::attach(
        out,
        "missing",
        "arm64-apple-ios17.0",
        out,
        &mut Vec::new(),
        None,
    )
    .unwrap_err();
    let crate::Failure::Environment(message) = error else {
        panic!("unexpected adapter failure: {error:?}");
    };
    let missing = Command::new(out.join("xcrun")).output().unwrap_err();
    assert_eq!(
        message,
        format!("cannot start xcrun: {missing}; install the pinned toolchain and the Xcode SDK")
    );
}

#[test]
fn multi_language_compiled_background_tasks_and_live_activity_press_allow_http_and_delivery() {
    use exact_delivery::{
        encode_hex,
        host::{HostSession, SignedUpdateBundle},
        Blob, BundleManifest, DeliveryBootstrap, PriorTermination, Schema,
    };
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use sha2::{Digest, Sha256};
    use std::collections::{BTreeMap, BTreeSet};

    let plan = contract::compile(
        r#"component App:
  resource sync = refreshVehicle() as shape bool else empty()
  resource proc = drainOutbox() as shape bool else empty()
  resource act = answer("a", "stop", "") as shape string else empty()
  view:
    column:
      text (sync ? "ok" : "wait")
      text (proc ? "ok" : "wait")
      text act
"#,
    )
    .unwrap();
    let mut manifest = contract::Manifest::default();
    manifest.json = serde_json::json!({
        "app": { "id": "com.example.dash", "name": "Dash" },
        "grants": ["net.fetch https://api.example.test"],
        "background_tasks": [
            { "id": "vehicle", "kind": "refresh", "handler": "refreshVehicle" },
            { "id": "outbox", "kind": "processing", "handler": "drainOutbox" }
        ],
        "live_activities": [{
            "kind": "fast", "component": "Fast", "state": "State", "preview": {}, "press": "answer"
        }]
    });

    // Every iOS compiled language (and a mixed multi-language app) allows both background_tasks
    // and live_activities press beside over-the-air delivery.json without app.ibc.
    let single_langs: &[(&str, &str)] = &[
        (
            "app.rs",
            "exact_app::export!(Dash: refreshVehicle, drainOutbox, answer);\n",
        ),
        (
            "app.c",
            "EXACT_EXPORT(Dash, refreshVehicle, drainOutbox, answer);\n",
        ),
        (
            "app.cpp",
            "EXACT_EXPORT(Dash, refreshVehicle, drainOutbox, answer);\n",
        ),
        (
            "app.zig",
            "pub const exact_sources = .{\"refreshVehicle\", \"drainOutbox\", \"answer\"};\n",
        ),
        (
            "app.lsr",
            "const EXACT_SOURCES = \"refreshVehicle, drainOutbox, answer\"\n",
        ),
        (
            "app.blood",
            "pub const EXACT_SOURCES: str = \"refreshVehicle, drainOutbox, answer\"\n",
        ),
        (
            "app.swift",
            "let exactApp = exactExport(Dash.self, \"refreshVehicle\", \"drainOutbox\", \"answer\")\n",
        ),
    ];
    for &(file, source) in single_langs {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(file), source).unwrap();
        let (tasks, compiled) = prepare_for_app(
            Some(dir.path()),
            "com.example.dash",
            &manifest,
            &plan,
            None,
            true,
        )
        .unwrap_or_else(|e| panic!("{file} with delivery.json failed: {e}"));
        assert_eq!(tasks.len(), 2, "{file}");
        assert!(
            compiled.contains("refreshVehicle")
                && compiled.contains("drainOutbox")
                && compiled.contains("answer"),
            "{file}: {compiled:?}"
        );
    }

    // Mixed multi-language app: app.rs owns refreshVehicle + drainOutbox, app.cpp owns answer -> allowed with delivery!
    let mixed = tempfile::tempdir().unwrap();
    fs::write(
        mixed.path().join("app.rs"),
        "exact_app::export!(DashRs: refreshVehicle, drainOutbox);\n",
    )
    .unwrap();
    fs::write(
        mixed.path().join("app.cpp"),
        "EXACT_EXPORT(DashCpp, answer);\n",
    )
    .unwrap();
    let (tasks, compiled) = prepare_for_app(
        Some(mixed.path()),
        "com.example.dash",
        &manifest,
        &plan,
        None,
        true,
    )
    .expect("mixed compiled handlers allow delivery.json");
    assert_eq!(tasks.len(), 2);
    assert_eq!(
        compiled,
        BTreeSet::from([
            "refreshVehicle".to_owned(),
            "drainOutbox".to_owned(),
            "answer".to_owned()
        ])
    );

    // If ANY handler is in app.ts alongside delivery.json, refuse it.
    let mixed_ts = tempfile::tempdir().unwrap();
    fs::write(
        mixed_ts.path().join("app.rs"),
        "exact_app::export!(DashRs: refreshVehicle, drainOutbox);\n",
    )
    .unwrap();
    let ts_ibc = sample_ibc("export function answer(a, n, v) { return 'done'; }\n");
    let refused = prepare_for_app(
        Some(mixed_ts.path()),
        "com.example.dash",
        &manifest,
        &plan,
        Some(&ts_ibc),
        true,
    )
    .unwrap_err()
    .to_string();
    assert!(refused.contains("over-the-air delivery"), "{refused}");

    // Emitted hooks: no `allowHTTP` restriction, no legacy `exact_library_background_call`;
    // compiled background tasks and Live Activity presses share the single
    // `exact_library_background_run` path with active plan, folders, HTTP hooks, OS budget, and cancel.
    let presses = [("fast".to_owned(), "answer".to_owned())];
    let mut hook = String::new();
    emit_hooks(
        &mut hook,
        &tasks,
        &presses,
        &compiled,
        false,
        false,
        true,
        true,
        false,
        Some("hello.plan"),
        true,
    );
    assert!(
        !hook.contains("allowHTTP"),
        "allowHTTP must be removed: {hook}"
    );
    assert!(
        !hook.contains("exact_library_background_call"),
        "legacy exact_library_background_call must be deleted: {hook}"
    );
    assert!(
        hook.contains("exact_library_background_run(")
            && hook.contains("makeLibraryHttpHooks()")
            && hook.contains("makeLibraryTransferHooks()")
            && hook.contains("makeLibrarySocketsHooks()"),
        "compiled task & press must wire HTTP, transfers, and WebSockets via exact_library_background_run: {hook}"
    );
    assert!(
        hook.contains("DeliveryHost.activePlan() ?? (try? loadBundledPlan())"),
        "delivery-enabled hook must load active delivered plan: {hook}"
    );
    // P9: without delivery or sockets, neither DeliveryHost nor LibrarySockets is referenced.
    let mut plain_hook = String::new();
    emit_hooks(
        &mut plain_hook,
        &tasks,
        &presses,
        &compiled,
        false,
        false,
        true,
        false,
        false,
        None,
        true,
    );
    assert!(
        !plain_hook.contains("DeliveryHost") && !plain_hook.contains("makeLibrarySocketsHooks"),
        "plain hook must not mention DeliveryHost or sockets (P9): {plain_hook}"
    );

    // Real signed OTA update test: install Contract v2 into a delivery store, then read the
    // active plan for a compiled background task and verify it gets v2's plan (not v1) without
    // recording a UI boot attempt.
    let plan_v1 = plan.encode();
    let plan_v2 = contract::compile(
        r#"component App:
  resource sync = refreshVehicle() as shape bool else empty()
  resource act = answer("a", "stop", "") as shape string else empty()
  view:
    column:
      text "updated-contract-v2"
      text (sync ? "ok" : "wait")
      text act
"#,
    )
    .unwrap()
    .encode();
    assert_ne!(plan_v1, plan_v2);

    let tmp = tempfile::tempdir().unwrap();
    let emb_dir = tmp.path().join("embedded");
    let store_dir = tmp.path().join("store");
    fs::create_dir_all(&emb_dir).unwrap();
    fs::write(emb_dir.join("hello.plan"), &plan_v1).unwrap();

    let digest32 = |b: &[u8]| -> [u8; 32] { Sha256::digest(b).into() };
    let hex_of = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let mk_key = |seed: u8| Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap();
    let (k_root, k_targets, k_ts) = (mk_key(41), mk_key(42), mk_key(43));
    let kid = |k: &Ed25519KeyPair| encode_hex(digest32(k.public_key().as_ref()));
    let sign = |body: &str, k: &Ed25519KeyPair| {
        let sig = k.sign(body.as_bytes());
        format!("{body}\n---\nsig {} {}\n", kid(k), hex_of(sig.as_ref()))
    };
    let now = 1_750_000_000u64;
    let domain = "app.exact.bg";
    let channel = "prod";
    let root_text = sign(
        &format!(
            "exact-trust-v1:root\ndomain {domain}\nchannel {channel}\nversion 1\n\
             issued_at {now}\nexpires_at {}\nfreshness automated:86400\n\
             max_targets_validity 86400\nroot_threshold 1\nroot_keys 1\n{} {}\n\
             targets_threshold 1\ntargets_keys 1\n{} {}\n\
             timestamp_threshold 1\ntimestamp_keys 1\n{} {}",
            now + 86_400 * 90,
            kid(&k_root),
            hex_of(k_root.public_key().as_ref()),
            kid(&k_targets),
            hex_of(k_targets.public_key().as_ref()),
            kid(&k_ts),
            hex_of(k_ts.public_key().as_ref()),
        ),
        &k_root,
    );
    let bootstrap = DeliveryBootstrap {
        origin: "https://updates.example.test".into(),
        domain: domain.into(),
        channel: channel.into(),
        target: "ios-arm64".into(),
        runtime_abi: 1,
        plan_format: 1,
        schema_version: 1,
        min_schema_version: Some(1),
        root_version: 1,
        root_text,
        targets_seq_floor: 0,
        time_floor: 0,
        embedded_bundle_id: Some("embed-v1".into()),
        linked_capabilities: BTreeSet::new(),
        grants: BTreeSet::new(),
    };
    let bootstrap_json = serde_json::to_vec(&bootstrap).unwrap();
    let embedded_assets_json = serde_json::to_vec(&BTreeMap::from([(
        "hello.plan".to_owned(),
        Blob {
            sha256: digest32(&plan_v1),
            bytes: plan_v1.len() as u64,
        },
    )]))
    .unwrap();

    // Before any update is installed, headless background read returns bundled plan v1.
    let before = HostSession::read_active_bootstrap_asset_json(
        &bootstrap_json,
        store_dir.clone(),
        emb_dir.clone(),
        &embedded_assets_json,
        "hello.plan",
    )
    .unwrap();
    assert_eq!(
        before, plan_v1,
        "before OTA update, handler must receive bundled v1 plan"
    );

    // Stage and activate a signed update carrying Contract v2.
    let mut session = HostSession::launch_bootstrap_assets_json(
        &bootstrap_json,
        store_dir.clone(),
        emb_dir.clone(),
        &embedded_assets_json,
        PriorTermination::Unknown,
    )
    .unwrap();
    let v2_sha = digest32(&plan_v2);
    let manifest_obj = BundleManifest {
        target: "ios-arm64".into(),
        runtime_abi: 1,
        plan_format: 1,
        grants: BTreeSet::new(),
        linked_capabilities: BTreeSet::new(),
        schema: Schema {
            min_read: 1,
            max_read: 2,
            writes: 1,
        },
        assets: BTreeMap::from([(
            "hello.plan".into(),
            Blob {
                sha256: v2_sha,
                bytes: plan_v2.len() as u64,
            },
        )]),
        plan_requirements: None,
    };
    let manifest_json = serde_json::to_string(&manifest_obj).unwrap();
    let manifest_sha = encode_hex(digest32(manifest_json.as_bytes()));
    let targets = sign(
        &format!(
            "exact-trust-v1:targets\ndomain {domain}\nchannel {channel}\nsequence 2\n\
             issued_at {now}\nexpires_at {}\ntarget ios-arm64\ncommit {:040x}\n\
             manifest_sha256 {manifest_sha}\nmanifest_bytes {}",
            now + 3_600,
            2,
            manifest_json.len(),
        ),
        &k_targets,
    );
    let ts_targets_sha = encode_hex(digest32(targets.as_bytes()));
    let timestamp = sign(
        &format!(
            "exact-trust-v1:timestamp\ndomain {domain}\nchannel {channel}\ntimestamp_seq 2\n\
             issued_at {now}\nexpires_at {}\ntargets_sequence 2\ntargets_sha256 {ts_targets_sha}",
            now + 3_600,
        ),
        &k_ts,
    );
    let update = SignedUpdateBundle {
        root_chain: Vec::new(),
        timestamp: Some(timestamp),
        targets,
        manifest: manifest_json,
        blobs: BTreeMap::from([(encode_hex(v2_sha), plan_v2.clone())]),
    };
    let update_json = serde_json::to_vec(&update).unwrap();
    let id = session
        .stage_and_activate_json(&update_json, now + 10, || Some(now + 10))
        .unwrap();
    assert_eq!(id.sequence, 2);
    session.mark_clean_exit().unwrap();
    drop(session);

    // Now a headless background wake handled by compiled app code reads v2's plan, NOT v1!
    let after = HostSession::read_active_bootstrap_asset_json(
        &bootstrap_json,
        store_dir.clone(),
        emb_dir.clone(),
        &embedded_assets_json,
        "hello.plan",
    )
    .unwrap();
    assert_eq!(
        after, plan_v2,
        "after signed OTA update, handler must receive v2 plan"
    );
    let decoded_v2 = exact_plan::Plan::decode(&after).unwrap();
    let has_v2_text = (0..decoded_v2.strings.len() as u32)
        .any(|i| decoded_v2.str(exact_plan::StrId(i)) == "updated-contract-v2");
    assert!(has_v2_text, "delivered plan must carry updated Contract v2");

    // Repeated headless background wakes must NOT record UI boot attempts or demote v2!
    for _ in 0..5 {
        let again = HostSession::read_active_bootstrap_asset_json(
            &bootstrap_json,
            store_dir.clone(),
            emb_dir.clone(),
            &embedded_assets_json,
            "hello.plan",
        )
        .unwrap();
        assert_eq!(
            again, plan_v2,
            "headless wakes must never demote active update"
        );
    }

    // Run a live Swift probe of the emitted hook verifying the single unified path:
    //  1) refresh task (30_000 ms), processing task (600_000 ms), and Live Activity press
    //     (30_000 ms + args) all invoke `exact_library_background_run` with active delivered plan,
    //     folders, HTTP hooks, and cancel handle
    //  2) expiration mid-call fires `cancel.trigger()` and returns `.retry`
    //  3) authorization loss discards the reply and returns `.retry`
    //  4) reply decoding is fail-closed (`[1, 0]` -> `.retry`)
    //  5) W1 seeded mutations of the emitted hook fail each corresponding check.
    #[cfg(target_os = "macos")]
    {
        let system = SCHEDULER
            .replace(
                "public final class AppDelegate: NSObject {}\n",
                "public class UIApplication: NSObject {\n\
                   public static let shared = UIApplication()\n\
                   public var delegate: AnyObject? = nil\n\
                   public struct LaunchOptionsKey: Hashable {}\n\
                 }\n\
                 @MainActor public final class AppDelegate: NSObject {}\n",
            )
            .replace(
                "public final class ExactBackgroundCoordinator: @unchecked Sendable {\n",
                "public final class ExactBackgroundCoordinator: @unchecked Sendable {\n\
                   public static let minSyncIntervalMs: Int64 = 900_000\n\
                   public static func serving(_ app: AnyObject?) -> ExactBackgroundCoordinator? { nil }\n\
                   public func registerSync(_ req: ExactBackgroundSyncRequest) throws {}\n\
                   public func requestSync(_ req: ExactBackgroundOneShotRequest) throws {}\n\
                   public func unregisterSync(taskId: String) throws -> Bool { true }\n",
            )
            .lines()
            .filter(|line| !line.starts_with("func exact_ibex_carrier_"))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        let adapted = |source: &str| {
            [
                "BackgroundTasks",
                "ExactBackgroundAdapter",
                "ExactModules",
                "UIKit",
            ]
            .iter()
            .fold(source.to_owned(), |text, module| {
                text.replace(&format!("import {module}\n"), "")
            })
        };
        let host = adapted(
            &fs::read_to_string(root().join("apple/background/BackgroundHost.swift")).unwrap(),
        );
        let store = adapted(
            &fs::read_to_string(
                root().join("modules/packages/background/swift/ExactBackgroundStore.swift"),
            )
            .unwrap(),
        );
        let hook_src = adapted(&format!("import Foundation\n{hook}"));
        let probe = r#"
import Foundation

struct ExactAppleFolders { let tag: Int = 1 }
struct ExactLibraryHttpHooks { let tag: Int = 2 }
struct ExactLibraryTransferHooks { let tag: Int = 3 }
struct ExactLibrarySocketsHooks { let tag: Int = 4 }
func makeLibraryHttpHooks() -> ExactLibraryHttpHooks { ExactLibraryHttpHooks() }
func makeLibraryTransferHooks() -> ExactLibraryTransferHooks? { ExactLibraryTransferHooks() }
func makeLibrarySocketsHooks() -> ExactLibrarySocketsHooks { ExactLibrarySocketsHooks() }
final class ExactLibraryServicesHost {
  func runOnMainAbortable<T>(_ body: () -> T) -> T? { body() }
}
func exactLibraryAppGroupId() -> String? { nil }
func exactWithAppleFolders<R>(appGroupId _: String?, _ body: (UnsafePointer<ExactAppleFolders>) -> R) -> R {
  var f = ExactAppleFolders()
  return withUnsafePointer(to: &f, body)
}

final class Recorder: @unchecked Sendable {
  var events: [String] = []
  var activePlanData: Data? = Data([0xAA, 0xBB])
  var nextReply: [UInt8] = [1, 1]
  var duringCall: () -> Void = {}
  var cancelTriggered = false
  var cancelClosed = false
}
let rec = Recorder()

final class ExactBgCancel: @unchecked Sendable {
  var pointer: UnsafeMutableRawPointer? = UnsafeMutableRawPointer(bitPattern: 8)
  func trigger() { rec.cancelTriggered = true }
  func close() { rec.cancelClosed = true; pointer = nil }
}

enum DeliveryHost {
  static func activePlan(name: String = "hello.plan") -> Data? { rec.activePlanData }
}
func loadBundledPlan() throws -> Data { Data([0x11, 0x22]) }
func exact_app_libraries() -> UnsafeRawPointer? { UnsafeRawPointer(bitPattern: 4) }

func exact_library_background_run(
  _ plan: UnsafePointer<UInt8>?, _ planLen: Int, _: UnsafeRawPointer?,
  _ name: UnsafePointer<UInt8>?, _ nameLen: Int,
  _ args: UnsafePointer<UInt8>?, _ argsLen: Int,
  _ timeoutMs: UInt64, _ cancelPtr: UnsafeMutableRawPointer?,
  _ folders: UnsafePointer<ExactAppleFolders>?,
  _: UnsafePointer<UInt8>?, _: Int,
  _ httpHooks: UnsafeRawPointer?,
  _ transferHooks: UnsafeRawPointer?,
  _ socketsHooks: UnsafeRawPointer?,
  _ ctx: UnsafeMutableRawPointer?,
  _ write: (@convention(c) (UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, Int) -> Void)?
) -> Int32 {
  let p = Data(bytes: plan!, count: planLen).map { String(format: "%02x", $0) }.joined()
  let h = String(decoding: UnsafeBufferPointer(start: name!, count: nameLen), as: UTF8.self)
  rec.events.append("run:\(h):\(p):budget=\(timeoutMs):http=\(httpHooks != nil):transfers=\(transferHooks != nil):sockets=\(socketsHooks != nil):folders=\(folders != nil):cancel=\(cancelPtr != nil):args=\(argsLen)")
  rec.duringCall()
  rec.nextReply.withUnsafeBufferPointer { buf in write?(ctx, buf.baseAddress, buf.count) }
  return 0
}

@main struct Probe {
  @MainActor static func main() {
    func fail(_ msg: String) -> Never { fputs("FAIL: \(msg)\n", stderr); exit(1) }
    let app = AppDelegate()
    _ = app.application(UIApplication(), didFinishLaunchingWithOptions: nil)
    let refreshTask = exactBackgroundHost(for: app)!.handler(for: "vehicle")!
    let procTask = exactBackgroundHost(for: app)!.handler(for: "outbox")!

    let o1 = refreshTask.run(context: ExactBackgroundWakeContext(moduleTask: "vehicle"))
    let o2 = procTask.run(context: ExactBackgroundWakeContext(moduleTask: "outbox"))
    let o3 = exactRunActivityPress("answer", ExactBackgroundWakeContext(moduleTask: "press"), Data([6, 0, 0, 0, 0]))
    rec.activePlanData = nil
    let o4 = refreshTask.run(context: ExactBackgroundWakeContext(moduleTask: "vehicle"))
    let want = [
      "run:refreshVehicle:aabb:budget=30000:http=true:transfers=true:sockets=true:folders=true:cancel=true:args=5",
      "run:drainOutbox:aabb:budget=600000:http=true:transfers=true:sockets=true:folders=true:cancel=true:args=5",
      "run:answer:aabb:budget=30000:http=true:transfers=true:sockets=true:folders=true:cancel=true:args=5",
      "run:refreshVehicle:1122:budget=30000:http=true:transfers=true:sockets=true:folders=true:cancel=true:args=5",
    ]
    if o1 != .done || o2 != .done || o3 != .done || o4 != .done || rec.events != want {
      fail("events \(rec.events) vs \(want)")
    }

    // Fail-closed reply decoding: bool false -> .retry even when rc == 0.
    rec.nextReply = [1, 0]
    let oFalse = refreshTask.run(context: ExactBackgroundWakeContext(moduleTask: "vehicle"))
    if oFalse != .retry { fail("false reply must decode as retry") }
    rec.nextReply = [1, 1]

    // Expiration during call fires cancel.trigger() and discards the reply.
    rec.cancelTriggered = false
    let expWake = ExactBackgroundWakeContext(moduleTask: "vehicle")
    rec.duringCall = { expWake.expire() }
    let oExp = refreshTask.run(context: expWake)
    rec.duringCall = {}
    if !rec.cancelTriggered { fail("expiration must trigger cancel") }
    if oExp != .retry { fail("expired call must return retry") }

    // Same for Live Activity press expiration.
    rec.cancelTriggered = false
    let pressWake = ExactBackgroundWakeContext(moduleTask: "press")
    rec.duringCall = { pressWake.expire() }
    let oPressExp = exactRunActivityPress("answer", pressWake, Data([6, 0, 0, 0, 0]))
    rec.duringCall = {}
    if !rec.cancelTriggered || oPressExp != .retry { fail("expired press must trigger cancel and return retry") }
  }
}
"#;
        let run_probe = |hook_text: &str, host_text: &str| -> std::result::Result<(), String> {
            let dir = tempfile::tempdir().unwrap();
            let mut compile = std::process::Command::new("swiftc");
            compile
                .args(["-swift-version", "5", "-o"])
                .arg(dir.path().join("probe"));
            for (name, text) in [
                ("System", &*system),
                ("Store", &*store),
                ("Host", host_text),
                ("Hook", hook_text),
                ("Probe", probe),
            ] {
                let path = dir.path().join(name).with_extension("swift");
                fs::write(&path, text).unwrap();
                compile.arg(path);
            }
            let built = compile.output().unwrap();
            assert!(
                built.status.success(),
                "{}",
                String::from_utf8_lossy(&built.stderr)
            );
            let out = std::process::Command::new(dir.path().join("probe"))
                .output()
                .unwrap();
            if out.status.success() {
                Ok(())
            } else {
                Err(String::from_utf8_lossy(&out.stderr).into_owned())
            }
        };
        let seed_no_cancel = hook_src.replacen("onCancel: { cancel.trigger() }", "onCancel: {}", 1);
        let seed_no_delivery = hook_src.replacen(
            "DeliveryHost.activePlan() ?? (try? loadBundledPlan())",
            "try? loadBundledPlan()",
            1,
        );
        let seed_ignore_auth = host.replacen(
            "guard rc == 0, context.isAuthorized else { return .retry }",
            "guard rc == 0 else { return .retry }",
            1,
        );
        let seed_flat_budget = host.replacen("? 600_000 : 30_000", "? 30_000 : 30_000", 1);
        let seed_no_transfers = hook_src.replacen(
            "{ runWithTransfers(UnsafeRawPointer($0)) }",
            "{ _ in runWithTransfers(nil) }",
            1,
        );
        let seed_no_sockets = hook_src.replacen("UnsafeRawPointer(socketsPtr)", "nil", 1);
        assert_ne!(seed_no_cancel, hook_src);
        assert_ne!(seed_no_delivery, hook_src);
        assert_ne!(seed_ignore_auth, host);
        assert_ne!(seed_flat_budget, host);
        assert_ne!(seed_no_transfers, hook_src);
        assert_ne!(seed_no_sockets, hook_src);
        std::thread::scope(|s| {
            let base = s.spawn(|| run_probe(&hook_src, &host));
            let s1 = s.spawn(|| run_probe(&seed_no_cancel, &host));
            let s2 = s.spawn(|| run_probe(&seed_no_delivery, &host));
            let s3 = s.spawn(|| run_probe(&hook_src, &seed_ignore_auth));
            let s4 = s.spawn(|| run_probe(&hook_src, &seed_flat_budget));
            let s5 = s.spawn(|| run_probe(&seed_no_transfers, &host));
            let s6 = s.spawn(|| run_probe(&seed_no_sockets, &host));
            base.join().unwrap().expect("unified Swift probe must pass");
            let e1 = s1.join().unwrap().expect_err("no-cancel seed must fail");
            assert!(e1.contains("expiration must trigger cancel"), "{e1}");
            let e2 = s2.join().unwrap().expect_err("no-delivery seed must fail");
            assert!(e2.contains("aabb"), "{e2}");
            let e3 = s3.join().unwrap().expect_err("ignore-auth seed must fail");
            assert!(e3.contains("expired call must return retry"), "{e3}");
            let e4 = s4.join().unwrap().expect_err("flat-budget seed must fail");
            assert!(e4.contains("600000"), "{e4}");
            let e5 = s5.join().unwrap().expect_err("no-transfers seed must fail");
            assert!(e5.contains("transfers=false"), "{e5}");
            let e6 = s6.join().unwrap().expect_err("no-sockets seed must fail");
            assert!(e6.contains("sockets=false"), "{e6}");
        });
    }
}

#[cfg(target_os = "macos")]
#[test]
fn compiled_background_and_press_hook_typechecks_against_ios_simulator_sdk_with_services_and_http()
{
    let sdk_out = std::process::Command::new("xcrun")
        .args(["--sdk", "iphonesimulator", "--show-sdk-path"])
        .output()
        .expect("invoke xcrun --show-sdk-path");
    assert!(sdk_out.status.success());
    let sdk = String::from_utf8_lossy(&sdk_out.stdout).trim().to_string();
    let plan = contract::compile(
        r#"component App:
  resource sync = refreshVehicle() as shape bool else empty()
  resource proc = drainOutbox() as shape bool else empty()
  resource act = answer("a", "stop", "") as shape string else empty()
  view:
    column:
      text (sync ? "ok" : "wait")
      text (proc ? "ok" : "wait")
      text act
"#,
    )
    .unwrap();
    let mut manifest = contract::Manifest::default();
    manifest.json = serde_json::json!({
        "app": { "id": "com.example.dash", "name": "Dash" },
        "grants": ["net.fetch https://api.example.test"],
        "background_tasks": [
            { "id": "vehicle", "kind": "refresh", "handler": "refreshVehicle" },
            { "id": "outbox", "kind": "processing", "handler": "drainOutbox" }
        ],
        "live_activities": [{
            "kind": "fast", "component": "Fast", "state": "State", "preview": {}, "press": "answer"
        }]
    });
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.rs"),
        "exact_app::export!(Dash: refreshVehicle, drainOutbox, answer);\n",
    )
    .unwrap();
    let (tasks, compiled) = prepare_for_app(
        Some(dir.path()),
        "com.example.dash",
        &manifest,
        &plan,
        None,
        false,
    )
    .unwrap();

    let mut args = Vec::new();
    crate::build::clipboard::Adapter::Background {
        has_exact_modules: false,
    }
    .attach(
        dir.path(),
        &sdk,
        "arm64-apple-ios17.0-simulator",
        dir.path(),
        &mut args,
        None,
    )
    .expect("build ExactModules and ExactBackgroundAdapter");

    let presses = [("fast".to_owned(), "answer".to_owned())];
    for (library_http, library_transfers, library_sockets) in [
        (false, false, false),
        (true, false, false),
        (true, true, false),
        (false, false, true),
        (true, true, true),
    ] {
        let tag = format!("h{library_http}_t{library_transfers}_s{library_sockets}");
        let bridge = dir.path().join(format!("Bridge_{tag}.h"));
        let mut header = format!(
            "#include <stdbool.h>\n#include <stddef.h>\n#include <stdint.h>\n\
             const void *exact_app_libraries(void);\n{}",
            crate::build::LIBRARY_SERVICES_HEADER
        );
        if library_http {
            header.push_str(crate::build::LIBRARY_HTTP_HEADER);
        }
        if library_sockets {
            header.push_str(crate::build::LIBRARY_SOCKETS_HEADER);
        }
        fs::write(&bridge, &header).unwrap();

        let mut swift = String::from(
            "import Foundation\nimport UIKit\n\
             final class AppDelegate: UIResponder, UIApplicationDelegate {}\n\
             func loadBundledPlan() throws -> Data { Data() }\n\
             @inline(__always) func exactLibraryAppGroupId() -> String? { nil }\n",
        );
        if library_http && !library_transfers {
            swift.push_str(crate::build::LIBRARY_TRANSFERS_STUB);
        }
        emit_hooks(
            &mut swift,
            &tasks,
            &presses,
            &compiled,
            false,
            false,
            library_http,
            library_sockets,
            false,
            None,
            true,
        );
        let file = dir.path().join(format!("Links_{tag}.swift"));
        fs::write(&file, &swift).unwrap();

        let mut cmd = std::process::Command::new("xcrun");
        cmd.args([
            "--sdk",
            "iphonesimulator",
            "swiftc",
            "-sdk",
            &sdk,
            "-target",
            "arm64-apple-ios17.0-simulator",
            "-swift-version",
            "5",
            "-warnings-as-errors",
            "-typecheck",
            "-I",
        ])
        .arg(dir.path())
        .arg("-import-objc-header")
        .arg(&bridge)
        .arg(root().join("apple/native-views/LibraryServices.swift"))
        .arg(root().join("apple/background/BackgroundHost.swift"))
        .arg(root().join("apple/background/BackgroundWake.swift"))
        .arg(root().join("apple/background/PressHost.swift"))
        .arg(root().join("apple/activities/Press.swift"));
        if library_http {
            cmd.arg(root().join("apple/native-views/LibraryHttp.swift"));
            cmd.arg(root().join("apple/transport/RequestProof.swift"));
        }
        if library_transfers {
            cmd.arg(root().join("apple/native-views/LibraryHttpTransfers.swift"));
        }
        if library_sockets {
            cmd.arg(root().join("apple/native-views/LibrarySockets.swift"));
        }
        let out = cmd.arg(&file).output().expect("invoke xcrun swiftc");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success() && !stderr.contains("warning:"),
            "compiled background+press hook ({tag}) failed iOS Simulator Swift typecheck:\n{stderr}"
        );
    }
}

#[test]
fn background_url_session_has_one_delegate_for_both_owners() {
    let mut manifest = contract::Manifest::default();
    manifest.json = serde_json::json!({"grants":["app.launch","app.background-url-session"]});
    let dir = tempfile::tempdir().unwrap();
    for transfers in [false, true] {
        let mut hooks = SwiftHooks {
            app_code: transfers,
            app_http: transfers,
            app_modules: true,
            ..Default::default()
        };
        hooks.app_services.transfers = transfers;
        hooks
            .prepare_background(
                dir.path(),
                "org.example.photos",
                &manifest,
                &sample_plan(),
                None,
                true,
                None,
                &mut String::new(),
                &mut Vec::new(),
            )
            .unwrap();
        let mut links = String::new();
        hooks.emit(&mut links);
        assert_eq!(
            links.matches("handleEventsForBackgroundURLSession").count(),
            1
        );
        assert!(links.contains("ExactBackgroundURLSession"));
        assert_eq!(
            links.contains("exactHandleLibraryTransferEvents"),
            transfers
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn background_url_session_claim_is_exclusive_and_completion_runs_once() {
    use std::process::Command;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("Probe.swift");
    let exe = dir.path().join("probe");
    let mut swift = String::from("class UIApplication {}\n@MainActor class AppDelegate {}\n");
    crate::build::http_links::background_session_delegate(&mut swift, true, true);
    swift.push_str(r#"
import Foundation
@MainActor final class Observer: NSObject {
  var done: (@MainActor () -> Void)?
  var seen = 0
  @objc func receive(_ note: Notification) {
    seen += 1
    guard note.object as? String == "photos",
      let claim = note.userInfo?["claim"] as? @MainActor () -> (@MainActor () -> Void)?,
      let finish = claim() else { return }
    precondition(claim() == nil)
    done = finish
  }
}

@MainActor func probe(_ delegate: AppDelegate, _ app: UIApplication) {
  var completed = 0
  func wake(_ id: String) {
    delegate.application(app, handleEventsForBackgroundURLSession: id) { completed += 1 }
  }
  wake("removed")
  precondition(completed == 1)
  let observers = [Observer(), Observer()]
  for observer in observers {
    NotificationCenter.default.addObserver(observer, selector: #selector(Observer.receive),
      name: .init("ExactBackgroundURLSession"), object: nil)
  }
  wake("photos")
  precondition(completed == 1)
  wake("unknown")
  precondition(completed == 2)
  wake("library")
  precondition(completed == 3 && observers.allSatisfy { $0.seen == 2 })
  let held = observers.compactMap { $0.done }
  precondition(held.count == 1)
  held[0]()
  held[0]()
  precondition(completed == 4)
}
func defaultLibraryTransferIdentifier() -> String { "library" }
func exactHandleLibraryTransferEvents(_ owner: AnyObject, identifier: String, completionHandler: @escaping () -> Void) -> () -> Void {
  precondition(identifier == "library")
  completionHandler()
  return {}
}
@main struct Probe {
  static func main() { probe(AppDelegate(), UIApplication()) }
}
"#);
    fs::write(&source, swift).unwrap();
    assert!(Command::new("xcrun")
        .args(["swiftc", "-parse-as-library"])
        .arg(source)
        .arg("-o")
        .arg(&exe)
        .status()
        .unwrap()
        .success());
    assert!(Command::new(exe).status().unwrap().success());
}
