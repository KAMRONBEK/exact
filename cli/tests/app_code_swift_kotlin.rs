//! Swift and Kotlin capability suite and guide verification tests (LLP 1279 D1, D4, D6).

use exact_library_build::Language;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("cli is one level under repository root")
        .to_path_buf()
}

fn exact(args: &[&str], cwd: &Path) -> exact_op::Envelope {
    let owned: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    exact_cli::run(&owned, cwd)
}

fn assert_all_tests_passed(env: &exact_op::Envelope, label: &str) {
    assert_eq!(
        env.exit_code,
        0,
        "{label}: expected exit 0, got {}:\n{}",
        env.exit_code,
        serde_json::to_string_pretty(env).unwrap_or_default()
    );
    let tests = env.result["tests"]
        .as_array()
        .unwrap_or_else(|| panic!("{label}: missing result.tests: {}", env.result));
    assert!(!tests.is_empty(), "{label}: ran 0 tests");
    for row in tests {
        assert!(
            row.get("unknown").is_none(),
            "{label}: test {} was unknown: {row}",
            row["name"]
        );
        let failed = row["failures"].as_array().map_or(0, Vec::len);
        assert_eq!(failed, 0, "{label}: test {} failed: {row}", row["name"]);
    }
}

/// Extracts named fenced code blocks (` ```lang filename `) from the section starting at `heading`
/// up to the next `## ` heading in a markdown guide page.
fn extract_section_files(doc: &str, heading: &str) -> BTreeMap<String, String> {
    let mut in_section = false;
    let mut current_file: Option<String> = None;
    let mut buf = String::new();
    let mut files = BTreeMap::new();
    for line in doc.lines() {
        if let Some(ref fname) = current_file {
            if line.trim_end() == "```" {
                files.insert(fname.clone(), std::mem::take(&mut buf));
                current_file = None;
            } else {
                buf.push_str(line);
                buf.push('\n');
            }
            continue;
        }
        if line == heading {
            in_section = true;
            continue;
        }
        if in_section && line.starts_with("## ") {
            break;
        }
        if in_section {
            if let Some(rest) = line.strip_prefix("```") {
                let parts: Vec<&str> = rest.split_whitespace().collect();
                if parts.len() >= 2 {
                    current_file = Some(parts[1].to_owned());
                    buf.clear();
                }
            }
        }
    }
    files
}

fn write_files(dir: &Path, files: &BTreeMap<String, String>, required: &[&str]) {
    for &name in required {
        let body = files
            .get(name)
            .unwrap_or_else(|| panic!("guide section missing fenced block `{name}`"));
        fs::write(dir.join(name), body).unwrap();
    }
}

#[allow(dead_code)]
#[path = "../../app-library/fixtures/combined/cases.rs"]
mod combined;

#[test]
fn compiled_device_calls_share_a_screen_with_live_queries() {
    let fixture = repo_root().join("app-library/fixtures/combined");
    for (lang, ext) in [(Language::Swift, "swift"), (Language::Kotlin, "kt")] {
        if !exact_library_build::test_compiler(lang) {
            continue;
        }
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path();
        combined::query(app, ext);
        let script = fs::read_to_string(fixture.join("app.test.contract"))
            .unwrap()
            .replace("LANG", lang.id())
            .replace("1:10", "1:42")
            .replace("2:30", "2:43");
        fs::write(app.join("app.test.contract"), &script).unwrap();
        assert_all_tests_passed(&exact(&["test"], app), lang.file_name());
        let data = app.join("data/src/lib.rs");
        let code = fs::read_to_string(&data).unwrap();
        fs::write(data, code.replace("41.0", "40.0")).unwrap();
        let wrong = exact(&["test"], app);
        assert_ne!(wrong.exit_code, 0);
        assert!(
            wrong.result["tests"][0]["failures"]
                .to_string()
                .contains("41"),
            "{}",
            wrong.result
        );
    }
}

#[test]
fn swift_and_kotlin_device_calls_run_beside_a_session_actor() {
    let fixture = repo_root().join("app-library/fixtures/combined");
    for lang in [Language::Swift, Language::Kotlin] {
        if !exact_library_build::test_compiler(lang) {
            continue;
        }
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path();
        for name in ["app.json", "app.contract", "app.ts", lang.file_name()] {
            fs::copy(fixture.join(name), app.join(name)).unwrap();
        }
        let script = fs::read_to_string(fixture.join("app.test.contract"))
            .unwrap()
            .replace("LANG", lang.id());
        let path = app.join("app.test.contract");
        fs::write(&path, &script).unwrap();
        assert_all_tests_passed(&exact(&["test"], app), lang.file_name());

        // A fresh realm per call would lose the first score.
        let ts = app.join("app.ts");
        let code = fs::read_to_string(&ts).unwrap();
        fs::write(ts, code.replace("total +=", "total =")).unwrap();
        let wrong = exact(&["test"], app);
        assert_ne!(wrong.exit_code, 0);
        let failures = &wrong.result["tests"][0]["failures"];
        assert!(
            failures.as_array().is_some_and(|f| !f.is_empty()),
            "{}",
            wrong.result
        );
    }
}

#[test]
fn swift_and_kotlin_step5bc_suite_rows_pass_hostless_and_web() {
    let suite_root = repo_root().join("app-library/suite");
    let rows: &[(&str, bool)] = &[
        ("http_stream", true),
        ("http_upload", true),
        ("http_transfer", false),
        ("websocket", true),
        ("tcp_udp", false),
        ("packages", true),
        ("platform", false),
        ("streams", true),
        ("refresh", true),
    ];
    for &(cap, kotlin_web_works) in rows {
        for &(lang, run_web, web_works) in &[
            (
                Language::Swift,
                exact_library_build::check_swift_wasm_tools().is_ok(),
                kotlin_web_works,
            ),
            (Language::Kotlin, true, kotlin_web_works),
        ] {
            if !exact_library_build::test_compiler(lang) {
                continue;
            }
            let dir = crate::app_code_suite::stage_cell(cap, lang.id());
            let hostless = exact(&["test", dir.path().to_str().unwrap()], dir.path());
            assert_all_tests_passed(&hostless, &format!("{cap}/{}/hostless", lang.file_name()));
            if run_web {
                let web = exact(&["test", "web", dir.path().to_str().unwrap()], dir.path());
                if web_works {
                    assert_all_tests_passed(&web, &format!("{cap}/{}/web", lang.file_name()));
                } else {
                    assert_ne!(
                        web.exit_code,
                        0,
                        "{cap}/{}/web unexpectedly passed (must be refused)",
                        lang.file_name()
                    );
                }
            }
        }
    }

    // W1 seeded-failure checks for Swift and Kotlin across the 5b/5c suite rows.
    let seeded: &[(&str, Language, &str, &str)] = &[
        (
            "websocket",
            Language::Swift,
            "\"ping-from-app\"",
            "\"wrong-from-app\"",
        ),
        (
            "websocket",
            Language::Kotlin,
            "\"ping-from-app\"",
            "\"wrong-from-app\"",
        ),
        ("http_stream", Language::Swift, ":eof", ":bad"),
        ("http_stream", Language::Kotlin, ":eof", ":bad"),
        (
            "packages",
            Language::Swift,
            "refused:\\(err.code)",
            "refused:E_WRONG",
        ),
        (
            "packages",
            Language::Kotlin,
            "refused:${err.code}",
            "refused:E_WRONG",
        ),
        ("streams", Language::Swift, "amount: 30.0", "amount: 25.0"),
        (
            "streams",
            Language::Kotlin,
            "amount = 30.0",
            "amount = 25.0",
        ),
        (
            "refresh",
            Language::Swift,
            "try refresh(\"readCounter\")",
            "",
        ),
        ("refresh", Language::Kotlin, "refresh(\"readCounter\")", ""),
    ];
    for &(cap, lang, from, to) in seeded {
        if !exact_library_build::test_compiler(lang) {
            continue;
        }
        let src = suite_root.join(cap);
        let dir = tempfile::tempdir().unwrap();
        for shared in ["app.json", "app.contract", "app.test.contract"] {
            fs::copy(src.join(shared), dir.path().join(shared)).unwrap();
        }
        let body = fs::read_to_string(src.join(lang.file_name())).unwrap();
        assert!(
            body.contains(from),
            "seed needle `{from}` missing from {cap}/{}",
            lang.file_name()
        );
        fs::write(
            dir.path().join(lang.file_name()),
            body.replacen(from, to, 1),
        )
        .unwrap();
        let env = exact(&["test", dir.path().to_str().unwrap()], dir.path());
        assert_ne!(
            env.exit_code,
            0,
            "seeded mutation for {cap}/{} unexpectedly passed",
            lang.file_name()
        );
    }
}

#[test]
fn swift_guide_examples_compile_and_pass_hostless() {
    if !exact_library_build::test_compiler(Language::Swift) {
        return;
    }
    let doc = fs::read_to_string(repo_root().join("docs/site/pages/swift.md")).unwrap();

    // 1. Checked `Trips` example from `docs/site/pages/swift.md`.
    let trips_files = extract_section_files(&doc, "## Write a function");
    let trips_dir = tempfile::tempdir().unwrap();
    write_files(
        trips_dir.path(),
        &trips_files,
        &["app.json", "app.contract", "app.swift", "app.test.contract"],
    );
    let trips_env = exact(
        &["test", trips_dir.path().to_str().unwrap()],
        trips_dir.path(),
    );
    assert_all_tests_passed(&trips_env, "swift.md Trips (hostless)");

    // 2. Checked `Orders` direct-function + `app.ts` example from `docs/site/pages/swift.md`.
    let orders_files = extract_section_files(&doc, "## Call Swift from TypeScript");
    let orders_dir = tempfile::tempdir().unwrap();
    write_files(
        orders_dir.path(),
        &orders_files,
        &["app.json", "app.contract", "app.swift", "app.ts"],
    );
    fs::write(
        orders_dir.path().join("app.test.contract"),
        "test \"Direct Swift function computes order total\":\n  expect text \"report\" == \"2 orders, 55\"\n",
    )
    .unwrap();
    let orders_env = exact(
        &["test", orders_dir.path().to_str().unwrap()],
        orders_dir.path(),
    );
    assert_all_tests_passed(&orders_env, "swift.md Orders direct (hostless)");

    // 3. Checked `LiveFeed` streams + refresh example from `docs/site/pages/swift.md`.
    let live_files = extract_section_files(&doc, "## Stream values to a screen and wake resources");
    let live_dir = tempfile::tempdir().unwrap();
    write_files(
        live_dir.path(),
        &live_files,
        &["app.json", "app.contract", "app.swift", "app.test.contract"],
    );
    let live_env = exact(
        &["test", live_dir.path().to_str().unwrap()],
        live_dir.path(),
    );
    assert_all_tests_passed(&live_env, "swift.md LiveFeed streams+refresh (hostless)");

    let picker = extract_section_files(&doc, "## Localize a language picker");
    let dir = tempfile::tempdir().unwrap();
    write_files(dir.path(), &picker, &["app.json", "app.contract", "app.ts"]);
    fs::write(
        dir.path().join("app.test.contract"),
        r#"test "Language picker":
  expect text "japan" == "Japanese / Japan / Japanese Yen"
  tap "de"
  expect text "japan" == "Japanisch / Japan / Japanischer Yen"
"#,
    )
    .unwrap();
    let env = exact(&["test", dir.path().to_str().unwrap()], dir.path());
    assert_all_tests_passed(&env, "TypeScript language picker");
}

#[test]
fn kotlin_guide_examples_compile_and_pass_hostless_and_web() {
    if !exact_library_build::test_compiler(Language::Kotlin) {
        return;
    }
    let doc = fs::read_to_string(repo_root().join("docs/site/pages/kotlin.md")).unwrap();

    // 1. Checked `Trips` example from `docs/site/pages/kotlin.md` (hostless JVM + Chrome Wasm).
    let trips_files = extract_section_files(&doc, "## Write a function");
    let trips_dir = tempfile::tempdir().unwrap();
    write_files(
        trips_dir.path(),
        &trips_files,
        &["app.json", "app.contract", "app.kt", "app.test.contract"],
    );
    let trips_hostless = exact(
        &["test", trips_dir.path().to_str().unwrap()],
        trips_dir.path(),
    );
    assert_all_tests_passed(&trips_hostless, "kotlin.md Trips (hostless JVM)");

    let trips_web = exact(
        &["test", "web", trips_dir.path().to_str().unwrap()],
        trips_dir.path(),
    );
    assert_all_tests_passed(&trips_web, "kotlin.md Trips (web Chrome)");

    // 2. Checked `Orders` direct-function + `app.ts` example from `docs/site/pages/kotlin.md`.
    let orders_files = extract_section_files(&doc, "## Call Kotlin from TypeScript");
    let orders_dir = tempfile::tempdir().unwrap();
    write_files(
        orders_dir.path(),
        &orders_files,
        &["app.json", "app.contract", "app.kt", "app.ts"],
    );
    fs::write(
        orders_dir.path().join("app.test.contract"),
        "test \"Direct Kotlin function computes order total\":\n  expect text \"report\" == \"2 orders, 55\"\n",
    )
    .unwrap();
    let orders_hostless = exact(
        &["test", orders_dir.path().to_str().unwrap()],
        orders_dir.path(),
    );
    assert_all_tests_passed(&orders_hostless, "kotlin.md Orders direct (hostless JVM)");

    let orders_web = exact(
        &["test", "web", orders_dir.path().to_str().unwrap()],
        orders_dir.path(),
    );
    assert_all_tests_passed(&orders_web, "kotlin.md Orders direct (web Chrome)");

    // 3. Checked `LiveFeed` streams + refresh example from `docs/site/pages/kotlin.md`.
    let live_files = extract_section_files(&doc, "## Stream values to a screen and wake resources");
    let live_dir = tempfile::tempdir().unwrap();
    write_files(
        live_dir.path(),
        &live_files,
        &["app.json", "app.contract", "app.kt", "app.test.contract"],
    );
    let live_hostless = exact(
        &["test", live_dir.path().to_str().unwrap()],
        live_dir.path(),
    );
    assert_all_tests_passed(
        &live_hostless,
        "kotlin.md LiveFeed streams+refresh (hostless JVM)",
    );

    let live_web = exact(
        &["test", "web", live_dir.path().to_str().unwrap()],
        live_dir.path(),
    );
    assert_all_tests_passed(&live_web, "kotlin.md LiveFeed streams+refresh (web Chrome)");
}

#[test]
fn direct_unit_and_string_returns_work_for_rust_c_swift_kotlin() {
    let app_json = r#"{"app":{"id":"dev.exact.direct.unitstr","name":"DirectUnitStr"}}"#;
    let contract = r#"component App:
  resource report = report() as shape string else empty()
  view:
    text report testId="report"
"#;
    let app_ts = r#"import { ping, greet, checkErr } from "exact:app";

export function report(): string {
  const u = ping(3);
  const g1 = greet("héllo");
  const g2 = greet("");
  let caught = false;
  try {
    checkErr(-1);
  } catch {
    caught = true;
  }
  return `${typeof u}|${g1}|${g2.length}|${caught}`;
}
"#;
    let test_contract = r#"test "direct void and string returns":
  expect text "report" == "undefined|hi:héllo|0|true"
"#;

    let rust_src = r#"exact_app::export!(direct: ping, greet, checkErr);

fn ping(_n: f64) {}

fn greet(name: &str) -> String {
    if name.is_empty() {
        String::new()
    } else {
        format!("hi:{name}")
    }
}

fn checkErr(x: f64) -> Result<(), i32> {
    if x < 0.0 { Err(7) } else { Ok(()) }
}
"#;

    let c_src = r#"#include "exact_types.h"

static char g_buf[128];

void ping(double n) { (void)n; }

exact_str greet(exact_str name) {
    if (name.len == 0) {
        exact_str empty = { "", 0 };
        return empty;
    }
    g_buf[0] = 'h';
    g_buf[1] = 'i';
    g_buf[2] = ':';
    size_t copy = name.len < sizeof(g_buf) - 3 ? name.len : sizeof(g_buf) - 3;
    for (size_t i = 0; i < copy; i++) {
        g_buf[3 + i] = name.data[i];
    }
    exact_str out = { g_buf, 3 + copy };
    return out;
}

int32_t checkErr(double x) {
    return x < 0.0 ? 7 : 0;
}

EXACT_EXPORT_DIRECT(ping, greet, checkErr);
"#;

    let swift_src = r#"import ExactApp

func ping(_ n: Double) {}

func greet(_ name: String) -> String {
  name.isEmpty ? "" : "hi:\(name)"
}

func checkErr(_ x: Double) throws {
  if x < 0.0 { throw DirectError(7) }
}

let exactApp = exactExport(direct: "ping", "greet", "checkErr")
"#;

    let kotlin_src = r#"import exact.app.*

fun ping(n: Double) {}

fun greet(name: String): String = if (name.isEmpty()) "" else "hi:$name"

fun checkErr(x: Double) {
    if (x < 0.0) throw DirectError(7)
}

val exactApp = exactExport(direct = listOf("ping", "greet", "checkErr"))
"#;

    let cases: &[(&str, Language, &str, bool)] = &[
        ("rust", Language::Rust, rust_src, true),
        ("c", Language::C, c_src, true),
        (
            "swift",
            Language::Swift,
            swift_src,
            exact_library_build::check_swift_wasm_tools().is_ok(),
        ),
        ("kotlin", Language::Kotlin, kotlin_src, true),
    ];

    for &(label, lang, src, run_web) in cases {
        if !exact_library_build::test_compiler(lang) {
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("app.json"), app_json).unwrap();
        fs::write(dir.path().join("app.contract"), contract).unwrap();
        fs::write(dir.path().join("app.ts"), app_ts).unwrap();
        fs::write(dir.path().join("app.test.contract"), test_contract).unwrap();
        fs::write(dir.path().join(lang.file_name()), src).unwrap();

        let hostless = exact(&["test", dir.path().to_str().unwrap()], dir.path());
        assert_all_tests_passed(&hostless, &format!("direct unit/string {label} (hostless)"));

        if run_web {
            let web = exact(&["test", "web", dir.path().to_str().unwrap()], dir.path());
            assert_all_tests_passed(&web, &format!("direct unit/string {label} (web)"));
        }
    }
}
