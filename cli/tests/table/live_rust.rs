//! Which apps `exact check` and `exact preview` admit with live Rust queries.
use super::{finding, run};

#[test]
fn seeded_live_rust_queries_cannot_be_repaired_by_generating_a_snapshot() {
    let contract = br#"component App:
  resource answer = countLetters("a") as shape number
  action reload:
    refresh answer
  view:
    column:
      button "Refresh" press=reload
      text answer.toString()
"#;
    let (answer, _) = run(
        "exact check linux",
        &[
            ("app.contract", contract),
            (
                "app.json",
                br#"{"app":{"id":"org.exact.fixture.data","name":"Letter count"},"rust":{"module":{"package":"web-fixture-rust-data"}}}"#,
            ),
        ],
    );
    assert_ne!(answer.exit_code, 0);
    assert!(
        answer
            .findings
            .iter()
            .any(|d| d.message.contains("live Rust")
                && d.message.contains("countLetters")
                && !d.message.contains("exact-web-bake")),
        "{:?}",
        answer.findings
    );
}

pub(in super::super) fn live_files<'a>(
    contract: &'a [u8],
    app: &'a [u8],
) -> Vec<(&'a str, &'a [u8])> {
    let logic = br#"[package]
name="sample-logic"
version="0.1.0"
[lib]
crate-type=["cdylib"]
[dependencies]
sample-data={path="../data"}
exact-logic-abi={path="../../sdk/logic/abi"}"#;
    let data = br#"[package]
name="sample-data"
edition="2021"
version="0.1.0"
[dependencies]
exact-data-seam={path="../../sdk/data/seam"}"#;
    vec![
        ("app.contract", contract),
        ("app.json", app),
        ("logic/Cargo.toml", logic),
        ("data/Cargo.toml", data),
        (
            "data/src/lib.rs",
            br#"compile_error!("check must not compile application code");"#,
        ),
        (
            "logic/src/lib.rs",
            b"exact_logic_abi::export!(sample_data::Queries,sample_data::Queries);exact_logic_abi::export_draw!(sample_data::Queries);",
        ),
    ]
}

pub(super) const LIVE_APP: &[u8] = br#"{"app":{"id":"org.example.live","name":"Live"},"rust":{"module":{"package":"sample-logic"}}}"#;
pub(super) const LIVE_QUERY: &[u8] = br#"component App:
  state page = 1
  resource count = articles(page) as shape number
  view:
    text count.toString()
"#;

#[cfg(target_os = "macos")]
#[test]
fn live_rust_queries_need_a_standalone_ios_preview() {
    use exact_apple_tool::build::resident::{InteractiveHost, Resident};
    let app = super::super::Scratch::new(&live_files(LIVE_QUERY, LIVE_APP));
    let preview = || Resident::preflight_interactive("dev", &app.0).unwrap().host;
    assert!(
        matches!(preview(), InteractiveHost::Standalone(reason) if reason.contains("rust.module.package"))
    );
    std::fs::write(
        app.0.join("app.ts"),
        "export function articles(page: number) { return page }",
    )
    .unwrap();
    assert!(matches!(preview(), InteractiveHost::Resident));
}

#[test]
fn live_rust_queries_refuse_a_data_actor_with_or_without_a_source_map() {
    let manifest = br#"{"app":{"id":"org.example.live","name":"Live"},"rust":{"module":{"package":"sample-logic"}},"dataActor":{"scope":"session-reset","sources":["articles"]}}"#;
    let files = live_files(LIVE_QUERY, manifest);
    let (android, _) = run("exact check android", &files);
    assert!(
        android
            .findings
            .iter()
            .any(|d| d.message.contains("dataActor") && d.message.contains("articles")),
        "{:?}",
        android.findings
    );
    let (out, app) = run("exact check macos", &files);
    assert!(
        out.findings.iter().any(|d| d.message.contains("dataActor")),
        "{:?}",
        out.findings
    );
    let plan = contract::compile(std::str::from_utf8(LIVE_QUERY).unwrap()).unwrap();
    let config = exact_macos::MacosAppConfig::load(&app.0).unwrap();
    let error = exact_macos::calls::compile(&plan, &app.0, &config, false, false).unwrap_err();
    assert!(error.contains("dataActor"), "{error}");
}

const APP: &[u8] = br#"{"app":{"id":"org.example.live","name":"Live"}}"#;
const ARTICLES: &[u8] = br#"exact_app::export!(App: articles);

#[derive(Default)]
struct App;

impl App {
    async fn articles(&self, page: f64) -> Result<f64, exact_app::Error> {
        Ok(page)
    }
}
"#;

fn compiled<'a>(contract: &'a [u8], rust: &'a [u8]) -> [(&'static str, &'a [u8]); 3] {
    [
        ("app.contract", contract),
        ("app.json", APP),
        ("app.rs", rust),
    ]
}

#[test]
fn live_rust_answers_mutations_beside_other_providers() {
    let source = r#"api desk:
  url "https://example.com"
  source save(page: number) -> number:
    post "/save"
    body json
component App:
  state page = 1
  resource count = articles(page) as shape number
  mutation saved as shape number
  action save:
    send saved = desk.save(page)
  view:
    button count.toString() press=save
"#;
    let builtin = br#"component App:
  state draft = ""
  resource count = articles(1) as shape number
  mutation result as shape RangeResult
  action insert(range: TextRange):
    send result = commitTextRange(range=range, replacement=some("x"))
  view:
    column:
      text count.toString()
      textarea id="note" aria-label="Note" placeholder="Note" bind=draft selectionchange=insert
"#;
    for command in [
        "exact check ios",
        "exact check macos",
        "exact check android",
        "exact check windows",
    ] {
        let (out, _) = run(command, &compiled(source.as_bytes(), ARTICLES));
        assert_eq!(out.exit_code, 0, "{command}: {:?}", out.findings);
    }
    // An app can send to app.rs without any resource.
    let keep = r#"impl App {
    async fn keep(&self, page: f64) -> Result<bool, exact_app::Error> {
        Ok(page > 0.0)
    }
}
"#;
    let both = std::str::from_utf8(ARTICLES)
        .unwrap()
        .replace("App: articles", "App: articles, keep")
        + keep;
    let mutation =
        format!("exact_app::export!(App: keep);\n#[derive(Default)]\nstruct App;\n{keep}");
    let sends = r#"component App:
  resource count = articles(1) as shape number
  mutation saved as shape bool refreshes count
  action save:
    send saved = keep(2)
  view:
    button count.toString() press=save
"#;
    let only = sends
        .replace("  resource count = articles(1) as shape number\n", "")
        .replace(" refreshes count", "")
        .replace("count.toString()", "\"Save\"");
    for host in ["ios", "macos", "android", "windows", "linux"] {
        for (source, rust) in [(sends, &both), (&*only, &mutation)] {
            let (out, _) = run(
                &format!("exact check {host}"),
                &compiled(source.as_bytes(), rust.as_bytes()),
            );
            assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        }
    }
    for command in ["exact check ios", "exact check macos"] {
        let (out, _) = run(command, &compiled(builtin, ARTICLES));
        assert_eq!(out.exit_code, 0, "{command}: {:?}", out.findings);
    }
}

#[test]
fn live_rust_queries_allow_local_module_sends() {
    let manifest = br#"{"app":{"id":"org.example.live","name":"Live"},"packages":["local/meter"]}"#;
    let source = br#"use read from "local/meter"
component App:
  resource count = articles(1) as shape number
  mutation reading as shape string
  action measure:
    send reading = read()
  view:
    button count.toString() press=measure
"#;
    let mut files: Vec<(&str, &[u8])> = vec![
        ("app.contract", source),
        ("app.json", manifest),
        ("app.rs", ARTICLES),
    ];
    files.push((
        "modules/meter/module.contract",
        b"module:\n  async read() -> string\n",
    ));
    files.push(("modules/meter/ios/Meter.swift", b""));
    files.push(("modules/meter/macos/Meter.swift", b""));
    files.push(("modules/meter/windows/lib.rs", b""));
    for host in ["ios", "macos", "windows"] {
        let (out, _) = run(&format!("exact check {host}"), &files);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
}

#[test]
fn live_rust_queries_require_a_linked_provider() {
    let mut files = live_files(LIVE_QUERY, LIVE_APP);
    for host in ["ios", "macos", "android"] {
        let (pack, _) = run(&format!("exact check {host} --host-pack pack"), &files);
        assert_ne!(pack.exit_code, 0);
        if host == "android" {
            assert_eq!(pack.findings.len(), 1, "{:?}", pack.findings);
        }
        assert!(
            pack.findings
                .iter()
                .any(|d| d.message.contains("rust.module.package")
                    && d.message.contains("standalone")
                    && (host != "ios" || d.message.contains("--sign-identity"))),
            "{:?}",
            pack.findings
        );
    }

    let app = compiled(LIVE_QUERY, ARTICLES);
    for (command, files) in [
        ("exact check android", &app[..]),
        ("exact check android", &files),
        ("exact check macos", &app),
        ("exact check ios", &app),
        ("exact check ios", &files),
        ("exact build ios --sdk simulator --plan", &files),
        (
            "exact build ios --release --profile app-store --plan",
            &files,
        ),
    ] {
        let (answer, dir) = run(command, files);
        assert_eq!(answer.exit_code, 0, "{command}: {:?}", answer.findings);
        assert!(!dir.0.join("target").exists());
        if command.contains("build") {
            assert_eq!(answer.result["build_mode"], "local-xcode");
        }
    }
    let (mac, _) = run("exact check macos", &files);
    assert_ne!(mac.exit_code, 0);
    let refused = |d: &exact_diag::Diagnostic| d.message.contains("cannot show its canvas");
    assert!(mac.findings.iter().any(refused), "{:?}", mac.findings);
    let without = |folder: &str| -> Vec<_> {
        let kept = files.iter().filter(|(name, _)| !name.starts_with(folder));
        kept.copied().collect()
    };
    let (missing, _) = run("exact check android", &without("logic/"));
    assert!(
        missing.findings.iter().any(|d| [
            "rust.module.package",
            "sample-logic",
            "articles",
            "app.ts"
        ]
        .iter()
        .all(|part| d.message.contains(part))),
        "{:?}",
        missing.findings
    );
    let (mac, _) = run("exact check macos", &without("logic/"));
    assert_ne!(mac.exit_code, 0);
    assert!(
        mac.findings.iter().all(|d| d.message.contains("/logic")),
        "{:?}",
        mac.findings
    );
    let app = super::super::Scratch::new(&files);
    std::fs::create_dir(app.0.join("app.ibc")).unwrap();
    let ios = exact_cli::run(&["check".into(), "ios".into()], &app.0);
    assert!(
        ios.findings
            .iter()
            .any(|d| d.message.contains("app.ibc directory")),
        "{:?}",
        ios.findings
    );
    let mut fixed = files.clone();
    fixed.push(("rust/Cargo.toml", b""));
    let (android, _) = run("exact check android", &fixed);
    assert!(
        finding(&android, "rust.module.package").is_none(),
        "{:?}",
        android.findings
    );
    // An app without queries still builds on the host pack that the command names.
    let mut still = files.clone();
    still[0].1 = b"component App:\n  view:\n    text \"hello\"\n";
    let (plain, _) = run("exact check android --host-pack pack", &still);
    assert_eq!(plain.exit_code, 0, "{:?}", plain.findings);
    let (host, _) = run("exact build ios --host-pack missing --plan", &still);
    assert!(
        host.findings.iter().any(|d| d.message.contains("missing")),
        "{:?}",
        host.findings
    );
    files.last_mut().unwrap().1 = b"exact_logic_abi::export!(other::Queries,other::Queries);exact_logic_abi::export_draw!(other::Queries);";
    for command in [
        "exact check ios",
        "exact check macos",
        "exact check android",
    ] {
        let (answer, _) = run(command, &files);
        assert_ne!(answer.exit_code, 0, "{command}");
        assert!(
            answer
                .findings
                .iter()
                .any(|d| d.message.contains("logic/src/lib.rs")
                    && d.message.contains("sample-logic")),
            "{:?}",
            answer.findings
        );
    }
}

#[test]
fn seeded_live_rust_queries_select_the_declared_export_without_building() {
    let contract = br#"component App:
  state n = 0
  resource result = twice(n) as shape number
  action increment:
    n = n + 1
  view:
    column:
      button "Add" press=increment
      text result.toString()
"#;
    let app = br#"{
        "app": {"id":"org.example.live","name":"Live"},
        "rust": {"module":{"package":"sample-logic"}}
    }"#;
    let mut files = live_files(contract, app);
    let (answer, dir) = run("exact check linux", &files);
    assert_eq!(answer.exit_code, 0, "{:?}", answer.findings);
    assert!(!dir.0.join("target").exists());
    for bad in [
        "exact_logic_abi::export!(sample_data::r#type,sample_data::r#type);",
        "exact_logic_abi::export!(other::Queries,other::Queries);",
        "exact_logic_abi::export!(sample_data::Queries,sample_data::Other);",
        "#[cfg(any())] exact_logic_abi::export!(sample_data::Queries,sample_data::Queries);",
        "exact_logic_abi::export!(sample_data::Queries,sample_data::Queries); mod extra;",
    ] {
        let mut variant = files.clone();
        let bad = format!("exact_logic_abi::export_draw!(sample_data::Queries); {bad}");
        variant.last_mut().unwrap().1 = bad.as_bytes();
        assert_ne!(run("exact check linux", &variant).0.exit_code, 0, "{bad}");
    }
    let mut commented = files.clone();
    commented.last_mut().unwrap().1 =
        b"// exact_logic_abi::export!(sample_data::Queries,sample_data::Queries);";
    assert_ne!(run("exact check linux", &commented).0.exit_code, 0);
    for prefix in ["sdk/", "../../sdk", ""] {
        let mut variant = files.clone();
        let manifests = [2, 3].map(|i| {
            std::str::from_utf8(files[i].1)
                .unwrap()
                .replace("../../sdk/", prefix)
        });
        variant[2].1 = manifests[0].as_bytes();
        variant[3].1 = manifests[1].as_bytes();
        assert_ne!(
            run("exact check linux", &variant).0.exit_code,
            0,
            "{prefix}"
        );
    }
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        let mut release = files.clone();
        release[0].1 = br#"type Delivery = { version: string, buildNumber: string }
component App:
  resource delivery = exactDelivery() as shape Delivery
  resource result = twice(1) as shape number
  view:
    text `${delivery.version} ${delivery.buildNumber} ${result}`
"#;
        release[1].1 = br#"{
          "app":{"id":"org.example.live","name":"Live","version":"0.0.1","buildNumber":"9"},
          "host":{"linux":{"buildNumber":"007"}},
          "rust":{"module":{"package":"sample-logic"}}
        }"#;
        let (check, _) = run("exact check linux", &release);
        assert_eq!(check.exit_code, 0, "{:?}", check.findings);
        let plan = "exact build linux --release --plan";
        for (flags, version, number) in [
            ("", env!("CARGO_PKG_VERSION"), "007"),
            ("--version 2.0 --build-number 010", "2.0", "010"),
        ] {
            let (answer, dir) = run(&format!("{plan} {flags}"), &release);
            assert_eq!(answer.exit_code, 0, "{:?}", answer.findings);
            let facts = &answer.result["host"]["delivery"];
            assert_eq!(facts["version"], version);
            assert_eq!(facts["buildNumber"], number);
            assert!(!dir.0.join("target").exists());
        }
        for command in [
            "exact build linux --plan --build-number 1",
            "exact build linux --plan --release --build-number ../1",
            "exact build linux --plan --release --version 1..2",
        ] {
            assert_ne!(run(command, &release).0.exit_code, 0);
        }
        assert_ne!(
            run(&format!("{plan} --build-number 1"), &files).0.exit_code,
            0
        );
        let plan = "exact build linux --plan";
        let mut own = files.clone();
        own.push(("data/Cargo.lock", b"version = 4\n"));
        let (answer, _) = run(plan, &own);
        assert!(answer.result["host"].get("app_lock").is_none());
        // The folder of this test is in Exact's own workspace.
        let manifest = [files[3].1, b"\n[workspace]\n"].concat();
        own[3].1 = &manifest;
        let (answer, _) = run(plan, &own);
        let sha256 = "083791b01c1a67ae66aca99070c9ee48082d04307473d494376e6de7cf9a654a";
        assert_eq!(answer.result["host"]["app_lock"], sha256);
    }
    files.push(("rust/answers.json", b"[]"));
    assert_ne!(run("exact check linux", &files).0.exit_code, 0);
}

#[test]
fn fixed_rust_answers_warn_only_for_unanswered_ios_calls() {
    let calls = include_bytes!("../../../apple/tool/tests/unanswered.contract");
    let live = live_files(calls, LIVE_APP);
    assert!(run("exact check ios", &live).0.findings.is_empty());
    let mut fixed: Vec<(&str, &[u8])> = vec![
        ("app.contract", calls),
        ("app.json", LIVE_APP),
        ("rust/answers.json", b"[]"),
    ];
    let out = run("exact check ios", &fixed).0;
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    let [warning] = &out.findings[..] else {
        panic!("{:?}", out.findings)
    };
    assert_eq!(warning.id, "check.warning");
    assert_eq!(warning.range.as_ref().unwrap().file, "app.json");
    for word in ["iOS", "rust/answers.json", "board", "nearest", "app.ts"] {
        assert!(warning.message.contains(word), "{warning:?}");
    }
    assert_eq!(run("exact check ios --strict", &fixed).0.exit_code, 1);
    let release = run("exact check ios --release", &fixed).0;
    assert_eq!(release.exit_code, 1);
    assert_eq!(release.findings.len(), 1);
    fixed[0].1 = b"component App:\n  view:\n    text \"Hi\"\n";
    assert!(run("exact check ios", &fixed).0.findings.is_empty());
}
