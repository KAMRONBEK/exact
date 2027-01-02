const SWIFT_GREETING: &str = r#"import ExactApp

final class Notes {
  func greeting() -> String { "hi" }
}

let exactApp = exactExport(Notes.self, "greeting")
"#;

fn sdk_available(tools: Result<(), String>) -> bool {
    let Err(reason) = tools else { return true };
    assert!(
        std::env::var_os("EXACT_REQUIRE_ALL_LANGS").is_none_or(|v| v != "1"),
        "{reason}"
    );
    eprintln!("skipped: {reason}");
    false
}

#[test]
fn android_app_rs_refuses_unsupported_combinations_and_admits_standalone() {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    let app_json = r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"grants":["net.fetch http://127.0.0.1:4799"]}"#;
    let contract =
        "component App:\n  resource g = greeting() as shape string\n  view:\n    text g\n";
    write("app.json", app_json);
    write("app.contract", contract);
    write(
        "app.rs",
        "use exact_app::Error;\n#[derive(Default)]\nstruct Notes;\nexact_app::export!(Notes: greeting);\nimpl Notes {\n    async fn greeting(&self) -> Result<String, Error> { Ok(\"hi\".into()) }\n}\n",
    );

    let run = |args: &[&str]| {
        let args: Vec<_> = args.iter().map(|s| s.to_string()).collect();
        crate::run(&args, app.path())
    };

    // Standalone app.rs passes both development and release checks.
    for args in [
        &["check", "android"][..],
        &["check", "android", "--release"][..],
    ] {
        let out = run(args);
        assert_eq!(out.result["ok"], true, "{args:?}: {:?}", out.findings);
    }

    // Signed updates (`delivery.json`) combine cleanly with app.rs on Android.
    write("delivery.json", r#"{"target":"android-arm64"}"#);
    let delivery = run(&["check", "android"]);
    assert_eq!(delivery.result["ok"], true, "{:?}", delivery.findings);
    std::fs::remove_file(app.path().join("delivery.json")).unwrap();

    // Host pack is refused in check and build.
    let pack = run(&["check", "android", "--host-pack", "/tmp/pack"]);
    assert_eq!(pack.result["ok"], false);
    assert!(
        pack.findings
            .iter()
            .any(|f| f.message.contains("host pack")),
        "{:?}",
        pack.findings
    );
    let build_pack = run(&["build", "android", "--host-pack", "/tmp/pack"]);
    assert_eq!(build_pack.verdict, exact_op::Verdict::Findings);
    assert!(
        build_pack
            .findings
            .iter()
            .any(|f| f.message.contains("host pack")),
        "{:?}",
        build_pack.findings
    );

    // Collections combine cleanly with app.rs on Android.
    write(
        "app.contract",
        "type Note = { id: string, title: string }\ncollection notes: Note key id origin:\n  order (id asc)\n\ncomponent App:\n  resource g = greeting() as shape string\n  view:\n    column:\n      text g\n      list virtualized=true height=240 estimated-item-height=40:\n        for n in notes:\n          row height=40:\n            text n.title\n",
    );
    let collection = run(&["check", "android"]);
    assert_eq!(collection.result["ok"], true, "{:?}", collection.findings);
    write("app.contract", contract);

    // Removing the duplicate owner leaves a standalone C source.
    write("app.json", app_json);
    write(
        "app.c",
        r#"#include "exact_types.h"
typedef struct { int unused; } App;
static void greeting(App *a, exact_call *call) { (void)a; exact_answer_greeting(call, exact_str_lit("ok")); }
EXACT_EXPORT(App, greeting);
"#,
    );
    let dup = run(&["check", "android"]);
    assert_eq!(dup.result["ok"], false);
    assert!(
        dup.findings.iter().any(|f| f.message.contains("app.rs")
            && f.message.contains("app.c")
            && f.message.contains("greeting")),
        "{:?}",
        dup.findings
    );
    std::fs::remove_file(app.path().join("app.rs")).unwrap();
    let c_ok = run(&["check", "android"]);
    assert_eq!(c_ok.result["ok"], true, "{:?}", c_ok.findings);
    let c_rel = run(&["check", "android", "--release"]);
    assert_eq!(c_rel.result["ok"], true, "{:?}", c_rel.findings);

    std::fs::remove_file(app.path().join("app.c")).unwrap();
    write("app.swift", SWIFT_GREETING);
    if sdk_available(exact_library_build::check_swift_android_tools()) {
        for args in [
            &["check", "android"][..],
            &["build", "android", "--plan"][..],
        ] {
            let swift = run(args);
            assert_eq!(swift.exit_code, 0, "{args:?}: {:?}", swift.findings);
        }
    }
}

#[test]
fn check_and_build_web_refuse_host_pack_and_unsupported_app_rs_features() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let manifest = r#"{"app":{"id":"dev.exact.checkapp","name":"CheckApp"}}"#;
    let contract = "component App:\n  resource greeting = greeting() as shape string\n  view:\n    text greeting\n";
    let app_rs = r#"use exact_app::Error;
#[derive(Default)]
struct CheckApp;
exact_app::export!(CheckApp: greeting);
impl CheckApp {
    async fn greeting(&self) -> Result<String, Error> {
        Ok("ok".into())
    }
}
"#;
    std::fs::write(root.join("app.json"), manifest).unwrap();
    std::fs::write(root.join("app.contract"), contract).unwrap();
    std::fs::write(root.join("app.rs"), app_rs).unwrap();

    // Standalone app.rs passes `exact check web`.
    let ok = crate::run(&["check".into(), "web".into()], root);
    assert!(
        ok.findings.is_empty(),
        "check web failed: {:?}",
        ok.findings
    );

    // `--host-pack` is refused on both `exact check web` and `exact build web`.
    let pack = root.join("fake.pack");
    std::fs::write(&pack, b"").unwrap();
    for verb in ["check", "build"] {
        let out = crate::run(
            &[
                verb.into(),
                "web".into(),
                "--host-pack".into(),
                pack.to_string_lossy().into_owned(),
            ],
            root,
        );
        assert_ne!(out.exit_code, 0, "{verb} web --host-pack must fail");
        assert!(
            out.findings
                .iter()
                .any(|f| f.message.contains("host pack") && f.message.contains("omit --host-pack")),
            "{verb}: {:?}",
            out.findings
        );
    }

    // `delivery.json` is refused by `exact check web`.
    std::fs::write(root.join("delivery.json"), r#"{"version":1}"#).unwrap();
    let del = crate::run(&["check".into(), "web".into()], root);
    assert!(
        del.findings
            .iter()
            .any(|f| f.message.contains("delivery.json")),
        "{:?}",
        del.findings
    );
    std::fs::remove_file(root.join("delivery.json")).unwrap();

    // `dataActor` is refused by `exact check web`.
    std::fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"dev.exact.checkapp","name":"CheckApp"},"dataActor":{"sources":["greeting"]}}"#,
    )
    .unwrap();
    let actor = crate::run(&["check".into(), "web".into()], root);
    assert!(
        actor
            .findings
            .iter()
            .any(|f| f.message.contains("dataActor")),
        "{:?}",
        actor.findings
    );
    std::fs::write(root.join("app.json"), manifest).unwrap();

    // `collection` is refused by `exact check web`.
    std::fs::write(
        root.join("app.contract"),
        "type Note = { id: string, title: string }\ncollection notes: Note key id origin:\n  order (id)\ncomponent App:\n  resource greeting = greeting() as shape string\n  view:\n    text greeting\n",
    )
    .unwrap();
    let coll = crate::run(&["check".into(), "web".into()], root);
    assert!(
        coll.findings
            .iter()
            .any(|f| f.message.contains("collection")),
        "{:?}",
        coll.findings
    );

    // Both verbs must name the two owners of greeting.
    std::fs::write(root.join("app.contract"), contract).unwrap();
    std::fs::write(
        root.join("app.c"),
        r#"#include "exact_types.h"
typedef struct { int unused; } App;
static void greeting(App *a, exact_call *call) { (void)a; exact_answer_greeting(call, exact_str_lit("ok")); }
EXACT_EXPORT(App, greeting);
"#,
    )
    .unwrap();
    for verb in ["check", "build"] {
        let dup = crate::run(&[verb.into(), "web".into()], root);
        assert_ne!(
            dup.exit_code, 0,
            "{verb} web with duplicate greeting in app.rs + app.c must fail"
        );
        assert!(
            dup.findings.iter().any(|f| f.message.contains("app.rs")
                && f.message.contains("app.c")
                && f.message.contains("greeting")),
            "{verb}: {:?}",
            dup.findings
        );
    }

    std::fs::remove_file(root.join("app.rs")).unwrap();
    std::fs::remove_file(root.join("app.c")).unwrap();
    if !sdk_available(exact_library_build::check_swift_wasm_tools()) {
        return;
    }
    let file = root.join("app.swift");
    for verb in ["check", "build"] {
        let args = [verb.into(), "web".into()];
        std::fs::write(&file, SWIFT_GREETING).unwrap();
        let ok = crate::run(&args, root);
        assert_eq!(ok.exit_code, 0, "{verb}: {:?}", ok.findings);

        std::fs::write(&file, SWIFT_GREETING.replace(r#""hi""#, "42")).unwrap();
        let bad = crate::run(&args, root);
        assert_ne!(bad.exit_code, 0);
        assert!(
            bad.findings
                .iter()
                .any(|f| f.message.contains("app.swift") && f.message.contains("String")),
            "{verb}: {:?}",
            bad.findings
        );
    }
}

#[test]
fn all_hosts_accept_direct_functions_in_check() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let write = |name: &str, text: &str| std::fs::write(root.join(name), text).unwrap();

    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.directcheck","name":"DirectCheck"}}"#,
    );
    write(
        "app.contract",
        r#"type Order = { price: number, active: bool }
component App:
  resource total = score() as shape number
  view:
    text "{total}"
"#,
    );
    write(
        "app.rs",
        r#"use exact_app::Rows;
use exact_types::Order;
exact_app::export!(direct: best);
fn best(orders: Rows<'_, Order>, min_price: f64) -> f64 {
    let _ = (orders, min_price);
    0.0
}
"#,
    );
    write(
        "app.ts",
        r#"import { best } from "exact:app";
import { table } from "exact:table";
export function score(): number {
    return best(table.Order([{ price: 10, active: true }]), 5);
}
"#,
    );

    // All six hosts accept both direct-only and unused-source + direct app.rs.
    for target in ["macos", "ios", "android", "web", "linux", "windows"] {
        let ok = crate::run(&["check".into(), target.into()], root);
        assert_eq!(
            ok.exit_code, 0,
            "exact check {target} failed: {:?}",
            ok.findings
        );
    }
    write(
        "app.rs",
        r#"use exact_app::{Error, Rows};
use exact_types::Order;
#[derive(Default)]
struct Orders;
exact_app::export!(Orders: desktopOnly; best);
impl Orders {
    async fn desktop_only(&self) -> Result<String, Error> {
        Ok(String::new())
    }
}
fn best(orders: Rows<'_, Order>, min_price: f64) -> f64 {
    let _ = (orders, min_price);
    0.0
}
"#,
    );
    for target in ["macos", "ios", "android", "web", "linux", "windows"] {
        let ok = crate::run(&["check".into(), target.into()], root);
        assert_eq!(
            ok.exit_code, 0,
            "exact check {target} with unused source + direct failed: {:?}",
            ok.findings
        );
    }

    // Direct-only app.c is also accepted by all four hosts.
    std::fs::remove_file(root.join("app.rs")).unwrap();
    write(
        "app.c",
        r#"#include "exact_types.h"
static double best(OrderRows orders, double min_price) {
    (void)orders; (void)min_price;
    return 0.0;
}
EXACT_EXPORT_DIRECT(best);
"#,
    );
    for target in ["macos", "ios", "android", "web"] {
        let ok = crate::run(&["check".into(), target.into()], root);
        assert_eq!(
            ok.exit_code, 0,
            "exact check {target} with app.c direct failed: {:?}",
            ok.findings
        );
    }
    std::fs::remove_file(root.join("app.c")).unwrap();

    // Direct-only app.swift and app.kt are accepted by their hosts too.
    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.directcheck","name":"DirectCheck"}}"#,
    );
    let direct_langs: &[(&str, &str, &[&str])] = &[
        (
            "app.swift",
            "import ExactApp\nimport ExactTypes\nfunc best(_ orders: Rows<Order>, _ minPrice: Double) -> Double { 0.0 }\nlet exactApp = exactExport(direct: \"best\")\n",
            &["macos", "ios"],
        ),
        (
            "app.kt",
            "import exact.app.*\nimport exact.types.*\nfun best(orders: Rows<Order>, minPrice: Double): Double = 0.0\nval exactApp = exactExport(direct = listOf(\"best\"))\n",
            &["android", "web"],
        ),
    ];
    let kotlin = ["EXACT_JAVA_HOME", "EXACT_KOTLIN_HOME"]
        .iter()
        .all(|home| std::env::var_os(home).is_some_and(|path| !path.is_empty()));
    for &(file, body, targets) in direct_langs {
        if file == "app.kt" && !kotlin {
            eprintln!("skipped app.kt: this computer names no JDK or Kotlin compiler");
            continue;
        }
        write(file, body);
        for &target in targets {
            let out = crate::run(&["check".into(), target.into()], root);
            assert_eq!(
                out.exit_code, 0,
                "exact check {target} with {file} direct failed: {:?}",
                out.findings
            );
        }
        std::fs::remove_file(root.join(file)).unwrap();
    }
}

#[test]
fn desktop_app_code_check_admits_standalone_and_refuses_unsupported_combinations() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let write = |name: &str, text: &str| std::fs::write(root.join(name), text).unwrap();
    let app_json = r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"grants":["net.fetch http://127.0.0.1:4799"]}"#;
    let contract =
        "component App:\n  resource g = greeting() as shape string\n  view:\n    text g\n";
    let run = |args: &[&str]| {
        let args: Vec<_> = args.iter().map(|s| s.to_string()).collect();
        crate::run(&args, root)
    };

    write("app.json", app_json);
    write("app.contract", contract);
    write(
        "app.rs",
        "use exact_app::Error;\n#[derive(Default)]\nstruct Notes;\nexact_app::export!(Notes: greeting);\nimpl Notes {\n    async fn greeting(&self) -> Result<String, Error> { Ok(\"hi\".into()) }\n}\n",
    );

    let release_runs = |host: &str| {
        (host == "linux" && cfg!(all(target_os = "linux", target_arch = "x86_64")))
            || (host == "windows" && cfg!(all(target_os = "windows", target_arch = "x86_64")))
    };

    for host in ["linux", "windows"] {
        let ok = run(&["check", host]);
        assert_eq!(ok.result["ok"], true, "check {host}: {:?}", ok.findings);
        if release_runs(host) {
            let rel = run(&["check", host, "--release"]);
            assert_eq!(
                rel.result["ok"], true,
                "check {host} --release: {:?}",
                rel.findings
            );
        }

        // Signed updates (`delivery.json`) in the app directory do not block desktop `check`.
        write("delivery.json", r#"{"version":1}"#);
        let del = run(&["check", host]);
        assert_eq!(
            del.result["ok"], true,
            "{host} delivery.json: {:?}",
            del.findings
        );
        std::fs::remove_file(root.join("delivery.json")).unwrap();

        // Collections: allowed on Linux, refused on Windows.
        write(
            "app.contract",
            "type Note = { id: string, title: string }\ncollection notes: Note key id origin:\n  order (id asc)\n\ncomponent App:\n  resource g = greeting() as shape string\n  view:\n    column:\n      text g\n      list virtualized=true height=240 estimated-item-height=40:\n        for n in notes:\n          row height=40:\n            text n.title\n",
        );
        let coll = run(&["check", host]);
        if host == "linux" {
            assert_eq!(
                coll.result["ok"], true,
                "linux collection: {:?}",
                coll.findings
            );
        } else {
            assert_eq!(coll.result["ok"], false, "{host} collection");
            assert!(
                coll.findings
                    .iter()
                    .any(|f| f.message.contains("collection")),
                "{host}: {:?}",
                coll.findings
            );
        }
        write("app.contract", contract);

        // `dataActor` refused naming app.rs.
        write(
            "app.json",
            r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"dataActor":{"scope":"session-reset","sources":["greeting"]}}"#,
        );
        let actor = run(&["check", host]);
        assert_eq!(actor.result["ok"], false, "{host} dataActor");
        assert!(
            actor
                .findings
                .iter()
                .any(|f| f.message.contains("app.rs") && f.message.contains("dataActor")),
            "{host}: {:?}",
            actor.findings
        );
        write("app.json", app_json);

        // Missing source without app.ts refused naming app.rs and the source.
        write(
            "app.contract",
            "component App:\n  resource a = greeting() as shape string\n  resource b = other() as shape string\n  view:\n    text a\n",
        );
        let missing = run(&["check", host]);
        assert_eq!(missing.result["ok"], false, "{host} missing source");
        assert!(
            missing
                .findings
                .iter()
                .any(|f| f.message.contains("app.rs") && f.message.contains("other")),
            "{host}: {:?}",
            missing.findings
        );

        // Split sources across app.rs and app.ts are admitted; overlap is refused.
        write(
            "app.ts",
            "export function other(): string { return 'ts'; }\n",
        );
        let split = run(&["check", host]);
        assert_eq!(
            split.result["ok"], true,
            "{host} split: {:?}",
            split.findings
        );

        write(
            "app.ts",
            "export function greeting(): string { return 'ts'; }\nexport function other(): string { return 'ts'; }\n",
        );
        let overlap = run(&["check", host]);
        assert_eq!(overlap.result["ok"], false, "{host} overlap");
        assert!(
            overlap
                .findings
                .iter()
                .any(|f| f.message.contains("app.rs") && f.message.contains("greeting")),
            "{host}: {:?}",
            overlap.findings
        );
        std::fs::remove_file(root.join("app.ts")).unwrap();
        write("app.contract", contract);

        // Two compiled files claiming the same source are refused.
        write(
            "app.c",
            "#include \"exact_types.h\"\ntypedef struct { int unused; } App;\nstatic void greeting(App *a, exact_call *c) { (void)a; exact_answer_greeting(c, exact_str_lit(\"c\")); }\nEXACT_EXPORT(App, greeting);\n",
        );
        let dup = run(&["check", host]);
        assert_eq!(dup.result["ok"], false, "{host} duplicate");
        assert!(
            dup.findings
                .iter()
                .any(|f| f.message.contains("both answer") && f.message.contains("greeting")),
            "{host}: {:?}",
            dup.findings
        );
        std::fs::remove_file(root.join("app.c")).unwrap();
    }

    // Linux signed updates (`host.linux.updates`) admit `nextLaunch` and refuse `live` with
    // compiled app code.
    let delivery_json = {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        use sha2::{Digest, Sha256};
        let pair = |seed: u8| Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap();
        let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let key_id = |k: &Ed25519KeyPair| hex(&Sha256::digest(k.public_key().as_ref()));
        let key_line =
            |k: &Ed25519KeyPair| format!("{} {}", key_id(k), hex(k.public_key().as_ref()));
        let (root_k, targets_k, ts_k) = (pair(41), pair(42), pair(43));
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let body = format!(
            "exact-trust-v1:root\ndomain dev.exact.notes\nchannel stable\nversion 1\n\
             issued_at {now}\nexpires_at {}\nfreshness automated:86400\n\
             max_targets_validity 86400\nroot_threshold 1\nroot_keys 1\n{}\n\
             targets_threshold 1\ntargets_keys 1\n{}\ntimestamp_threshold 1\n\
             timestamp_keys 1\n{}",
            now + 86_400 * 90,
            key_line(&root_k),
            key_line(&targets_k),
            key_line(&ts_k),
        );
        let sig = root_k.sign(body.as_bytes());
        let root_text = format!(
            "{body}\n---\nsig {} {}\n",
            key_id(&root_k),
            hex(sig.as_ref())
        );
        serde_json::json!({
            "domain": "dev.exact.notes",
            "channel": "stable",
            "origin": "https://updates.example.com",
            "root_version": 1,
            "root_text": root_text,
            "target": "linux",
            "runtime_abi": 1,
            "plan_format": exact_plan::FORMAT_VERSION,
            "schema_version": 1
        })
        .to_string()
    };
    write("delivery.json", &delivery_json);
    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"host":{"linux":{"updates":{"mode":"live","slots":{}}}}}"#,
    );
    let updates = run(&["check", "linux"]);
    assert_eq!(updates.result["ok"], false);
    assert!(
        updates
            .findings
            .iter()
            .any(|f| f.message.contains("nextLaunch") && f.message.contains("host.linux.updates")),
        "{:?}",
        updates.findings
    );
    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"host":{"linux":{"updates":{"mode":"nextLaunch"}}}}"#,
    );
    let updates_ok = run(&["check", "linux"]);
    assert_eq!(
        updates_ok.result["ok"], true,
        "linux nextLaunch updates: {:?}",
        updates_ok.findings
    );
    std::fs::remove_file(root.join("delivery.json")).unwrap();
    write("app.json", app_json);

    // Lifted Exact-owned refusals (LLP 1279): copyText, native modules, reminders, uniform
    // renderer, iframe, event_streams, live activities, Linux drawings, and Linux document store.
    // 1. copyText on both Linux and Windows.
    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"grants":["clipboard.write"]}"#,
    );
    write(
        "app.contract",
        "component App:\n  resource g = greeting() as shape string\n  action copy:\n    copyText(g)\n  view:\n    column:\n      text g\n      button \"Copy\" press=copy\n",
    );
    for host in ["linux", "windows"] {
        let out = run(&["check", host]);
        assert_eq!(
            out.result["ok"], true,
            "{host} copyText: {:?}",
            out.findings
        );
    }

    // 2. Native module (`local/meter`) on both Linux and Windows.
    std::fs::create_dir_all(root.join("modules/meter/linux")).unwrap();
    std::fs::create_dir_all(root.join("modules/meter/windows")).unwrap();
    write(
        "modules/meter/module.contract",
        "module:\n  async read() -> string\n",
    );
    write("modules/meter/linux/lib.rs", "// boundary double\n");
    write("modules/meter/windows/lib.rs", "// boundary double\n");
    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"packages":["local/meter"]}"#,
    );
    write(
        "app.contract",
        "use read from \"local/meter\"\ncomponent App:\n  resource g = greeting() as shape string\n  mutation r as shape string\n  action go:\n    send r = read()\n  view:\n    column:\n      text g\n      button \"Read\" press=go\n",
    );
    for host in ["linux", "windows"] {
        let out = run(&["check", host]);
        assert_eq!(
            out.result["ok"], true,
            "{host} native module: {:?}",
            out.findings
        );
    }

    // 3. Uniform renderer on both Linux and Windows.
    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"renderer":"uniform"}"#,
    );
    write("app.contract", contract);
    for host in ["linux", "windows"] {
        let out = run(&["check", host]);
        assert_eq!(out.result["ok"], true, "{host} uniform: {:?}", out.findings);
    }

    // 4. Reminders (`@exact/notifications`) on Linux.
    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"packages":["@exact/notifications"],"grants":["notifications.deliver"]}"#,
    );
    write(
        "app.contract",
        "use cancelLocal from \"@exact/notifications\"\ncomponent App:\n  resource g = greeting() as shape string\n  action clear:\n    cancelLocal(id=\"one\")\n  view:\n    column:\n      text g\n      button \"Clear\" press=clear\n",
    );
    let rem = run(&["check", "linux"]);
    assert_eq!(
        rem.result["ok"], true,
        "linux reminders: {:?}",
        rem.findings
    );

    // 5. `iframe` on both Linux and Windows.
    std::fs::create_dir_all(root.join("deck")).unwrap();
    write("deck/index.html", "<!doctype html><p>hi</p>");
    write("app.json", app_json);
    write(
        "app.contract",
        "component App:\n  resource g = greeting() as shape string\n  view:\n    column:\n      text g\n      iframe src=\"/deck/index.html\" sandbox=\"\" width=\"100%\" height=120\n",
    );
    for host in ["linux", "windows"] {
        let out = run(&["check", host]);
        assert_eq!(out.result["ok"], true, "{host} iframe: {:?}", out.findings);
    }

    // 6. `event_streams` (SSE) on both Linux and Windows.
    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"event_streams":{"updates":{"on_event":"record"}}}"#,
    );
    write(
        "app.contract",
        "source feed() -> string:\n  url \"https://api.example.test/events\"\ncomponent App:\n  state seen = 0\n  resource g = greeting() as shape string\n  resource updates = feed() as shape string else empty()\n  action record:\n    seen = seen + 1\n  view:\n    column:\n      text g\n      text `${seen}`\n",
    );
    for host in ["linux", "windows"] {
        let out = run(&["check", host]);
        assert_eq!(
            out.result["ok"], true,
            "{host} event_streams: {:?}",
            out.findings
        );
    }

    // 6b. `event_streams` (WebSocket) on both Linux and Windows.
    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"grants":["net.websocket wss://api.example.test"],"event_streams":{"updates":{"on_event":"record"}}}"#,
    );
    write(
        "app.contract",
        "source feed() -> string:\n  url \"wss://api.example.test/ws\"\ncomponent App:\n  state seen = 0\n  resource g = greeting() as shape string\n  resource updates = feed() as shape string else empty()\n  action record:\n    seen = seen + 1\n  view:\n    column:\n      text g\n      text `${seen}`\n",
    );
    for host in ["linux", "windows"] {
        let out = run(&["check", host]);
        assert_eq!(
            out.result["ok"], true,
            "{host} websocket event_streams: {:?}",
            out.findings
        );
    }

    // 6c. Single-file Windows portable build (`--out Notes.exe`) requires `--release` and compiles
    // cleanly into a Cargo-staged portable package without refusing app.rs.
    write("app.json", app_json);
    write("app.contract", contract);
    let non_release_exe = root.join("Notes.exe");
    let debug_portable = run(&[
        "build",
        "windows",
        "--out",
        non_release_exe.to_str().unwrap(),
    ]);
    assert_ne!(debug_portable.exit_code, 0, "{:?}", debug_portable.findings);
    assert!(
        debug_portable
            .findings
            .iter()
            .any(|f| f.message.contains("--release")),
        "{:?}",
        debug_portable.findings
    );
    let portable_pkg = crate::ops::windows::compile_with(root, false, false, true).unwrap();
    assert!(portable_pkg.app.app_code.is_some());
    assert!(
        portable_pkg.is_cargo_built(),
        "portable app.rs Windows build must route through the Cargo-built provider"
    );

    // 7. Live activities on Linux.
    let rest_component = r#"component Rest
  props
    set: string
  view
    view slot="lockScreen"
      text set
    view slot="compactLeading"
      text set
    view slot="compactTrailing"
      text set
    view slot="minimal"
      text set
    view slot="expanded"
      view slot="leading"
        text set
      view slot="trailing"
        text set
      view slot="center"
        text set
      view slot="bottom"
        text set
"#;
    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"live_activities":[{"kind":"rest","component":"Rest","state":"NextProps","preview":{"set":"Set 1"}}]}"#,
    );
    write(
        "app.contract",
        &format!(
            r#"type NextProps = {{ set: string }}
type Started = {{ id: string }}

component App:
  resource g = greeting() as shape string
  mutation started as shape Started
  action begin:
    send started = startActivity("rest", NextProps(set="Set 1"))
  view:
    column:
      text g
      button "Start" press=begin
{rest_component}"#
        ),
    );
    let act = run(&["check", "linux"]);
    assert_eq!(
        act.result["ok"], true,
        "linux live activities: {:?}",
        act.findings
    );

    // 8. Linux drawing (`host.linux.drawing`) without `rust.module.package`.
    std::fs::create_dir_all(root.join("data/src")).unwrap();
    write("data/src/lib.rs", "pub struct MapDrawing;\n");
    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"live_activities":[{"kind":"rest","component":"Rest","state":"NextProps","preview":{"set":"Set 1"}}],"host":{"linux":{"drawing":{"drawers":["map"],"source":"MapDrawing"}}}}"#,
    );
    write(
        "app.contract",
        &format!(
            r#"type NextProps = {{ set: string }}
type Started = {{ id: string }}

component App:
  resource g = greeting() as shape string
  mutation started as shape Started
  action begin:
    send started = startActivity("rest", NextProps(set="Set 1"))
  view:
    column:
      text g
      canvas surface=map width=120 height=80
      button "Start" press=begin
{rest_component}"#
        ),
    );
    let draw = run(&["check", "linux"]);
    assert_eq!(
        draw.result["ok"], true,
        "linux drawing: {:?}",
        draw.findings
    );

    // 9. Linux document store (`host.linux.store` with fieldbook adapter) + standalone app.rs
    // (answering `writingStats` with zero `app.ts`).
    let fieldbook_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/fieldbook");
    let store_dir = tempfile::tempdir().unwrap();
    for file in ["store.rs", "app.json", "app.contract"] {
        std::fs::copy(fieldbook_root.join(file), store_dir.path().join(file)).unwrap();
    }
    std::fs::write(
        store_dir.path().join("app.rs"),
        r#"use exact_app::Error;
use exact_types::WritingStats;

#[derive(Default)]
struct FieldbookApp;

exact_app::export!(FieldbookApp: writingStats);

impl FieldbookApp {
    async fn writing_stats(&self, text: String) -> Result<WritingStats, Error> {
        let words = text.split_whitespace().count() as f64;
        Ok(WritingStats {
            words,
            minutes: (words / 200.0).ceil(),
            characters: text.chars().count() as f64,
        })
    }
}
"#,
    )
    .unwrap();
    let store_check = crate::run(&["check".into(), "linux".into()], store_dir.path());
    assert_eq!(
        store_check.result["ok"], true,
        "linux host.linux.store: {:?}",
        store_check.findings
    );

    // Restore plain contract & app.json for the remaining app.c / app.swift / app.kt checks.
    write("app.json", app_json);
    write("app.contract", contract);

    std::fs::remove_file(root.join("app.rs")).unwrap();
    write(
        "app.c",
        "#include \"exact_types.h\"\ntypedef struct { int unused; } App;\nstatic void greeting(App *a, exact_call *c) { (void)a; exact_answer_greeting(c, exact_str_lit(\"c\")); }\nEXACT_EXPORT(App, greeting);\n",
    );

    for host in ["linux", "windows"] {
        let ok = run(&["check", host]);
        assert_eq!(
            ok.result["ok"], true,
            "app.c check {host}: {:?}",
            ok.findings
        );
        if release_runs(host) {
            let rel = run(&["check", host, "--release"]);
            assert_eq!(
                rel.result["ok"], true,
                "app.c check {host} --release: {:?}",
                rel.findings
            );
        }
    }
    std::fs::remove_file(root.join("app.c")).unwrap();

    let kotlin_greeting = r#"import exact.app.*

class Notes {
    fun greeting(): String = "hi"
}

val exactApp = exactExport(::Notes, "greeting")
"#;
    use exact_library_build::{check_kotlin_native_tools, test_compiler, Language};
    for (file, body, available) in [
        ("app.swift", SWIFT_GREETING, test_compiler(Language::Swift)),
        (
            "app.kt",
            kotlin_greeting,
            sdk_available(check_kotlin_native_tools(&[])),
        ),
    ] {
        if !available {
            continue;
        }
        write(file, body);
        for host in ["linux", "windows"] {
            let out = run(&["check", host]);
            assert_eq!(out.exit_code, 0, "{host} {file}: {:?}", out.findings);
        }
        std::fs::remove_file(root.join(file)).unwrap();
    }
}

#[test]
fn typed_app_rs_signature_errors_contract_edit_platform_arms_and_cargo_toml_surface_in_cli() {
    use crate::ops::dev::server::DevServer;

    let temp = tempfile::tempdir().unwrap();
    let helper = temp.path().join("helper");
    std::fs::create_dir_all(helper.join("src")).unwrap();
    std::fs::write(
        helper.join("Cargo.toml"),
        "[package]\nname = \"cli-helper\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        helper.join("src/lib.rs"),
        "pub fn prefix(s: &str) -> String { format!(\"p:{s}\") }\n",
    )
    .unwrap();

    let app = temp.path().join("app");
    std::fs::create_dir_all(&app).unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.join(name), text).unwrap();

    let manifest = r#"{"app":{"id":"dev.exact.typedcli","name":"TypedCli"}}"#;
    let contract = r#"type Page = { platform: string }
type Note = { id: string, title: string }
type MacInfo = { cores: number }

component App:
  resource page = exactPage() as shape Page
  resource notes = notes() as shape Note[]
  mutation added as shape Note
  action add:
    send added = addNote("milk")
  view:
    column:
      text `${notes.length}`
      if page.platform == "macos":
        MacPanel()

component MacPanel:
  resource info = macInfo() as shape MacInfo
  view:
    text `${info.cores}`
"#;
    let valid_rs = r#"#![deny(warnings)]
use exact_app::{Error, Table};
use exact_types::{MacInfo, Note};

exact_app::export!(App: notes, addNote, macInfo);

#[derive(Default)]
struct App;

impl App {
    async fn notes(&self) -> Result<Table<Note>, Error> {
        Ok([Note { id: "1".into(), title: "ok".into() }].into_iter().collect())
    }

    async fn add_note(&self, title: String) -> Result<Note, Error> {
        Ok(Note { id: "2".into(), title })
    }

    async fn mac_info(&self) -> Result<MacInfo, Error> {
        Ok(MacInfo { cores: 8.0 })
    }
}
"#;
    write("app.json", manifest);
    write("app.contract", contract);
    write("app.rs", valid_rs);

    let run = |args: &[&str]| {
        let argv: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        crate::run(&argv, &app)
    };
    let all_messages = |env: &exact_op::Envelope| {
        env.findings
            .iter()
            .map(|f| f.message.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    };

    // Valid app passes no-host `exact check`, `exact check macos`, and `exact check web`
    // (including `#![deny(warnings)]` with `mac_info` unused on web).
    for args in [
        &["check"][..],
        &["check", "macos"][..],
        &["check", "web"][..],
    ] {
        let out = run(args);
        assert_eq!(out.exit_code, 0, "{args:?}: {}", all_messages(&out));
    }

    // All 4 signature errors surface in `exact check`, `exact check web`, `exact build web`, and `exact dev` (DevServer).
    let mut dev_server = DevServer::bind(app.clone(), Some(0), false, false).unwrap();
    let initial = dev_server.refresh();
    assert!(initial.passed, "{}", initial.summary);

    let bad_cases: &[(&str, String, &str)] = &[
        (
            "wrong arg",
            valid_rs.replace(
                "async fn add_note(&self, title: String)",
                "async fn add_note(&self, title: f64)",
            ),
            "String",
        ),
        (
            "wrong result",
            valid_rs.replace(
                "async fn notes(&self) -> Result<Table<Note>, Error> {\n        Ok([Note { id: \"1\".into(), title: \"ok\".into() }].into_iter().collect())\n    }",
                "async fn notes(&self) -> Result<String, Error> { Ok(String::new()) }",
            ),
            "Table<Note>",
        ),
        (
            "missing method",
            valid_rs.replace(
                "    async fn add_note(&self, title: String) -> Result<Note, Error> {\n        Ok(Note { id: \"2\".into(), title })\n    }\n",
                "",
            ),
            "add_note",
        ),
        (
            "non-async method",
            valid_rs.replace(
                "async fn notes(&self) -> Result<Table<Note>, Error>",
                "fn notes(&self) -> Result<Table<Note>, Error>",
            ),
            "future",
        ),
    ];

    let build_out = temp.path().join("web-out");
    for (label, broken_rs, expected_type) in bad_cases {
        write("app.rs", broken_rs);
        for args in [
            &["check"][..],
            &["check", "web"][..],
            &["build", "web", "--out", build_out.to_str().unwrap()][..],
        ] {
            let out = run(args);
            assert_ne!(out.exit_code, 0, "{label} {args:?} must fail");
            let msg = all_messages(&out);
            assert!(
                msg.contains("app.rs:")
                    && msg
                        .to_ascii_lowercase()
                        .contains(&expected_type.to_ascii_lowercase()),
                "{label} {args:?}: expected app.rs span and `{expected_type}`, got:\n{msg}"
            );
        }
        let refreshed = dev_server.refresh();
        assert!(!refreshed.passed, "{label}: dev refresh must fail");
        assert!(
            refreshed.summary.contains("app.rs:")
                && refreshed
                    .summary
                    .to_ascii_lowercase()
                    .contains(&expected_type.to_ascii_lowercase()),
            "{label}: dev refresh missing expected rustc diagnostic:\n{}",
            refreshed.summary
        );
    }

    // Restore valid app.rs, then edit app.contract to change `Note.title: string` -> `number`:
    // `exact dev` rebuilds app.rs and reports the type error.
    write("app.rs", valid_rs);
    assert!(dev_server.refresh().passed);
    write(
        "app.contract",
        &contract.replace("title: string", "title: number"),
    );
    let after_type_edit = dev_server.refresh();
    assert!(
        !after_type_edit.passed,
        "Contract type change must fail app.rs build in dev"
    );
    assert!(
        after_type_edit.summary.contains("app.rs") && after_type_edit.summary.contains("f64"),
        "expected app.rs type error after Contract edit:\n{}",
        after_type_edit.summary
    );
    write("app.contract", contract);

    // Cargo.toml beside app.rs: disallowed table refused; path dep works; check creates Cargo.lock;
    // release build enforces `--locked`.
    write("Cargo.toml", "[package]\nname = \"nope\"\n");
    let bad_toml = run(&["check"]);
    assert_ne!(bad_toml.exit_code, 0);
    assert!(
        all_messages(&bad_toml).contains("[package]"),
        "{}",
        all_messages(&bad_toml)
    );

    write(
        "Cargo.toml",
        "[dependencies]\ncli-helper = { path = \"../helper\" }\n",
    );
    write(
        "app.rs",
        &valid_rs.replace("\"ok\".into()", "cli_helper::prefix(\"ok\")"),
    );
    // Release web build without Cargo.lock must fail.
    let no_lock = run(&[
        "build",
        "web",
        "--release",
        "--out",
        build_out.to_str().unwrap(),
    ]);
    assert_ne!(no_lock.exit_code, 0);
    assert!(
        all_messages(&no_lock).contains("Cargo.lock"),
        "{}",
        all_messages(&no_lock)
    );

    // `exact check` updates Cargo.lock; release `exact build web --release` then passes under `--locked`.
    let checked = run(&["check"]);
    assert_eq!(checked.exit_code, 0, "{}", all_messages(&checked));
    assert!(app.join("Cargo.lock").is_file());
    let built = run(&[
        "build",
        "web",
        "--release",
        "--out",
        build_out.to_str().unwrap(),
    ]);
    assert_eq!(built.exit_code, 0, "{}", all_messages(&built));
}

/// An app without a mutation or a request also runs its code on the phone.
#[cfg(target_os = "macos")]
#[test]
fn ios_checks_an_app_c_whose_answers_never_change() {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.trips","name":"Trips"}}"#,
    );
    write(
        "app.contract",
        "component App:\n  resource n = trips() as shape number\n  view:\n    text `${n} trips`\n",
    );
    write(
        "app.c",
        "#include \"exact_types.h\"\ntypedef struct { int unused; } App;\nstatic void trips(App *app, exact_call *call) { (void)app; exact_answer_trips(call, 2.0); }\nEXACT_EXPORT(App, trips);\n",
    );
    let out = crate::run(&["check".into(), "ios".into()], app.path());
    assert_eq!(out.result["ok"], true, "{:?}", out.findings);
}

#[test]
fn locale_follows_the_target_even_when_the_development_cache_is_warm() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        "component App:\n  resource title = region() as shape string\n  view:\n    text title\n",
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.ts"),
        "export function region() { const l = new Intl.Locale('ja').maximize(); return new Intl.DisplayNames(['en'], {type:'region'}).of(l.region!) ?? '' }",
    )
    .unwrap();
    let check = |host: &str| crate::run(&["check".into(), host.into()], app.path());
    for host in ["ios", "android", "windows"] {
        let result = check(host);
        assert_eq!(result.exit_code, 0, "{host}: {:?}", result.findings);
    }
    let refused = check("linux");
    assert_ne!(refused.exit_code, 0);
    assert!(
        refused
            .findings
            .iter()
            .any(|f| f.message.contains("Intl.Locale")),
        "{:?}",
        refused.findings
    );
}

#[test]
fn missing_app_code_inputs_name_the_manifest_on_every_host() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    std::fs::write(
        root.join("app.contract"),
        "component App:\n  view:\n    text \"Hello\"\n",
    )
    .unwrap();
    std::fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"code":{"inputs":["missing.txt"]}}"#,
    )
    .unwrap();
    std::fs::write(root.join("app.c"), "#include \"exact_types.h\"\n").unwrap();
    for host in ["ios", "android", "macos", "linux", "windows", "web", "tvos"] {
        let result = crate::run(&["check".into(), host.into()], root);
        let msg = format!("{:?}", result.findings);
        assert!(
            msg.contains("app.json") && msg.contains("missing.txt") && msg.contains("code.inputs"),
            "{host}: {msg}"
        );
    }
}

/// `app.ts` is no help for a source that `app.rs` only has to export.
#[cfg(target_os = "macos")]
#[test]
fn a_source_missing_from_the_export_list_is_the_only_finding_beside_app_ts() {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.notes","name":"Notes"}}"#,
    );
    write(
        "app.contract",
        "component App:\n  resource a = greeting() as shape string\n  resource b = recover() as shape string\n  resource c = hello() as shape string\n  view:\n    text `${a}${b}${c}`\n",
    );
    write(
        "app.ts",
        "export function hello(): string { return \"hi\"; }\n",
    );
    write(
        "app.rs",
        "use exact_app::Error;\n#[derive(Default)]\nstruct Notes;\nexact_app::export!(Notes: greeting);\nimpl Notes {\n    async fn greeting(&self) -> Result<String, Error> { Ok(\"hi\".into()) }\n    async fn recover(&self) -> Result<String, Error> { Ok(\"hi\".into()) }\n}\n",
    );
    for host in ["web", "ios", "android"] {
        let out = crate::run(&["check".into(), host.into()], app.path());
        let errors: Vec<_> = (out.findings.iter())
            .map(|f| &f.message)
            .filter(|m| m.contains("recover"))
            .collect();
        assert_eq!(errors.len(), 1, "{host}: {errors:?}");
        assert!(
            errors[0].contains("app.rs has `recover`"),
            "{host}: {errors:?}"
        );
    }
}

#[test]
fn ios_checks_watch_names_against_the_phone_module() {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"org.example.codes","name":"Codes"},
        "watch":{"source":"watch.contract","component":"Codes","sync":{"secrets":["totp.entries"]}}}"#,
    );
    for file in ["app.contract", "watch.contract"] {
        write(file, "component Codes:\n  view:\n    text \"Codes\"\n");
    }
    let run = |cmd: &str| {
        let args: Vec<_> = cmd.split_whitespace().map(str::to_string).collect();
        crate::run(&args, app.path()).findings
    };
    let missing = run("check ios");
    assert!(
        missing
            .iter()
            .any(|f| f.message.contains("totp.entries") && f.message.contains("does not keep")),
        "{missing:?}"
    );
    let module = exact_js_ibex_compile::compile_module(
        "app.bundle.mjs",
        "export function load() { return ''; }",
    )
    .unwrap();
    let grant = |line: &str| {
        let code = module.clone().with_secret_grants(&[line.into()]);
        std::fs::write(app.path().join("app.ibc"), code.bytes).unwrap();
    };
    grant("secret.keep totp.entries user-presence");
    let protected = run("check ios");
    assert!(
        protected
            .iter()
            .any(|f| f.message.contains("watch.sync.secrets") && f.message.contains("presence")),
        "{protected:?}"
    );
    grant("secret.keep totp.entries");
    let valid = run("check ios");
    assert!(valid.is_empty(), "{valid:?}");
    let build = run("build ios --plan --sdk simulator");
    assert!(
        build
            .iter()
            .any(|f| f.message.contains("watch.sync.secrets")),
        "{build:?}"
    );
}
