//! Unified cross-language capability suite and hostless compiled app-code tests
//! (LLP 1279.000 D1, D6).
//!
//! Driven directly by `app-library/tables/capabilities.toml`:
//! - Verifies every `suite = true` row has all required programs and no orphan files exist.
//! - Runs every `works` cell in `exact test` (hostless) and `exact test web` against the same
//!   unchanged `app.test.contract`.
//! - Verifies every `gap` cell still fails so closed gaps are never forgotten.
//! - Verifies each suite row catches seeded mistakes (W1).
//! - Covers hostless `exact test` with `app.rs`, `app.c`, `app.swift`, coexistence with `app.ts`,
//!   direct functions (`exact:app` / `exact:table`), HTTP fixtures, reload/sign-out/drop/end-of-test
//!   closing, shared `exact check` build folder caching, and refusal messages.

use exact_library_build::{capabilities, Host};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

#[path = "app_code_suite_services.rs"]
mod services;

const SUITE_LANGUAGES: &[&str] = &[
    "ts", "rust", "c", "cpp", "zig", "laser", "blood", "swift", "kotlin", "alien",
];
const SHARED_FILES: &[&str] = &["app.json", "app.contract", "app.test.contract"];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("cli crate sits directly under repository root")
        .to_path_buf()
}

fn suite_root() -> PathBuf {
    repo_root().join("app-library/suite")
}

fn lang_file(id: &str) -> &'static str {
    capabilities::LANGUAGES
        .iter()
        .find(|l| l.id == id)
        .unwrap_or_else(|| panic!("unknown language `{id}` in capabilities.toml"))
        .file
}

fn exact(args: &[&str], cwd: &Path) -> exact_op::Envelope {
    let owned: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    exact_cli::run(&owned, cwd)
}

/// Checks that `dir` matches `app-library/tables/capabilities.toml`: every suite capability cell
/// has its program file, and every folder and program file in `dir` belongs to a table cell.
fn check_suite_layout(dir: &Path) -> Result<(), String> {
    let expected_caps: BTreeSet<&str> = capabilities::CAPABILITIES
        .iter()
        .filter(|cap| cap.suite)
        .map(|cap| cap.id)
        .collect();

    let mut actual_caps = BTreeSet::new();
    let entries = fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.path().is_dir() {
            actual_caps.insert(name);
        } else {
            return Err(format!(
                "unexpected file `{name}` at top level of suite directory {}",
                dir.display()
            ));
        }
    }

    for cap in &expected_caps {
        if !actual_caps.contains(*cap) {
            return Err(format!(
                "capability `{cap}` has suite = true in capabilities.toml, but {}/{cap} is missing",
                dir.display()
            ));
        }
    }
    for cap in &actual_caps {
        if !expected_caps.contains(cap.as_str()) {
            return Err(format!(
                "suite directory `{cap}` has no suite = true capability row in capabilities.toml"
            ));
        }
    }

    let expected_lang_files: BTreeSet<&str> =
        SUITE_LANGUAGES.iter().map(|id| lang_file(id)).collect();
    let mut allowed_files: BTreeSet<&str> = SHARED_FILES.iter().copied().collect();
    allowed_files.extend(expected_lang_files.iter().copied());

    for cap in &expected_caps {
        let cap_dir = dir.join(cap);
        for shared in SHARED_FILES {
            if !cap_dir.join(shared).is_file() {
                return Err(format!("suite `{cap}` is missing `{shared}`"));
            }
        }
        for &lang in SUITE_LANGUAGES {
            let file = lang_file(lang);
            if !cap_dir.join(file).is_file() {
                return Err(format!(
                    "capability `{cap}` language `{lang}` has no program `{file}` in {}",
                    cap_dir.display()
                ));
            }
        }
        let mut seen = BTreeSet::new();
        for entry in fs::read_dir(&cap_dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_dir() {
                return Err(format!("unexpected subdirectory `{cap}/{name}` in suite"));
            }
            seen.insert(name);
        }
        for file in seen {
            if !allowed_files.contains(file.as_str()) {
                return Err(format!(
                    "suite program `{cap}/{file}` has no matching cell in capabilities.toml"
                ));
            }
        }
    }
    Ok(())
}

/// Stages one `(capability, language)` cell into an isolated temporary folder by explicit file
/// names (never directory iteration order).
fn stage_cell(cap: &str, lang: &str) -> tempfile::TempDir {
    let src = suite_root().join(cap);
    let tmp = tempfile::tempdir().unwrap();
    for name in SHARED_FILES {
        fs::copy(src.join(name), tmp.path().join(name))
            .unwrap_or_else(|e| panic!("copy {cap}/{name}: {e}"));
    }
    let file = lang_file(lang);
    fs::copy(src.join(file), tmp.path().join(file))
        .unwrap_or_else(|e| panic!("copy {cap}/{file}: {e}"));
    tmp
}

fn run_cell(dir: &Path, runner: &str) -> exact_op::Envelope {
    match runner {
        "hostless" => exact(&["test"], dir),
        "web" => exact(&["test", "web"], dir),
        other => panic!("unknown suite runner `{other}` in capabilities.toml"),
    }
}

fn assert_all_tests_passed(env: &exact_op::Envelope, label: &str) {
    assert_eq!(
        env.exit_code, 0,
        "{label} failed (exit {}):\n{}\n{:?}",
        env.exit_code, env.text, env.findings
    );
    assert!(
        env.findings.is_empty(),
        "{label} had findings: {:?}",
        env.findings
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

#[test]
fn capability_suite_matches_table_and_has_no_missing_or_orphan_programs() {
    check_suite_layout(&suite_root()).expect("suite layout matches capabilities.toml");
}

pub(crate) fn run_suite_for_languages(requested: &[&str]) {
    check_suite_layout(&suite_root()).unwrap();
    let suite_hosts: Vec<Host> = Host::ALL
        .iter()
        .copied()
        .filter(|h| h.suite_runner().is_some())
        .collect();
    assert!(!suite_hosts.is_empty());

    let languages: Vec<&str> = requested
        .iter()
        .copied()
        .filter(|&lang| {
            let file = lang_file(lang);
            exact_library_build::Language::ALL
                .into_iter()
                .find(|l| l.file_name() == file)
                .is_none_or(exact_library_build::test_compiler)
        })
        .collect();

    let mut works_ran = 0usize;
    let mut gaps_checked = 0usize;
    let mut refused_checked = 0usize;

    for cap in capabilities::CAPABILITIES.iter().filter(|c| c.suite) {
        for &lang in &languages {
            let staged = stage_cell(cap.id, lang);
            for &host in &suite_hosts {
                let runner = host.suite_runner().unwrap();
                let cell = capabilities::cell(cap.id, lang, host)
                    .unwrap_or_else(|| panic!("missing cell {}.{}.{}", cap.id, lang, host.id()));
                let label = format!("{}/{}/{}", cap.id, lang, host.id());
                let env = run_cell(staged.path(), runner);
                match cell.status {
                    capabilities::CellStatus::Works => {
                        assert_all_tests_passed(&env, &label);
                        works_ran += 1;
                    }
                    capabilities::CellStatus::Gap { date, reason } => {
                        assert_ne!(
                            env.exit_code, 0,
                            "gap cell {label} (recorded {date}: {reason}) unexpectedly passed! \
                             Update app-library/tables/capabilities.toml."
                        );
                        gaps_checked += 1;
                    }
                    capabilities::CellStatus::Refused { .. } => {
                        assert_ne!(env.exit_code, 0, "refused cell {label} unexpectedly passed");
                        refused_checked += 1;
                    }
                }
            }
        }
    }

    let expected_works: usize = capabilities::CAPABILITIES
        .iter()
        .filter(|c| c.suite)
        .flat_map(|c| c.cells.iter())
        .filter(|cell| {
            languages.contains(&cell.language)
                && cell.host.suite_runner().is_some()
                && matches!(cell.status, capabilities::CellStatus::Works)
        })
        .count();
    let expected_gaps: usize = capabilities::CAPABILITIES
        .iter()
        .filter(|c| c.suite)
        .flat_map(|c| c.cells.iter())
        .filter(|cell| {
            languages.contains(&cell.language)
                && cell.host.suite_runner().is_some()
                && matches!(cell.status, capabilities::CellStatus::Gap { .. })
        })
        .count();
    let expected_refused: usize = capabilities::CAPABILITIES
        .iter()
        .filter(|c| c.suite)
        .flat_map(|c| c.cells.iter())
        .filter(|cell| {
            languages.contains(&cell.language)
                && cell.host.suite_runner().is_some()
                && matches!(cell.status, capabilities::CellStatus::Refused { .. })
        })
        .count();
    assert_eq!(
        works_ran, expected_works,
        "expected {expected_works} passing works cells"
    );
    assert_eq!(
        gaps_checked, expected_gaps,
        "expected {expected_gaps} verified gap cells"
    );
    assert_eq!(
        refused_checked, expected_refused,
        "expected {expected_refused} verified refused cells"
    );
}

#[test]
#[ignore = "compiles app code and runs browser suite; scheduled by app-library-suite"]
fn unified_suite_runs_every_works_cell_and_verifies_every_gap_still_fails() {
    run_suite_for_languages(SUITE_LANGUAGES);
}

#[test]
#[ignore = "compiles app.aln across all 18 suite rows on hostless and web"]
fn alien_suite_passes_hostless_and_web() {
    run_suite_for_languages(&["alien"]);
}

#[test]
#[ignore = "compiles app code to verify seeded suite failures; scheduled by app-library-suite"]
fn seeded_mistakes_fail_each_suite_row() {
    let cases: &[(&str, &str, &str, &str)] = &[
        ("resource", "rust", "hello:{key}", "wrong:{key}"),
        ("resource", "rust", "E_REFUSED", "E_OTHER"),
        ("resource", "ts", "\"hello:\"", "\"wrong:\""),
        ("action", "rust", "saved:{item}", "wrong:{item}"),
        ("action", "rust", "E_REFUSED", "E_OTHER"),
        ("action", "c", "\"saved:\"", "\"wrong:\""),
        ("concurrent", "rust", "fast:{}", "blocked:{}"),
        ("concurrent", "rust", "E_REFUSED", "E_OTHER"),
        (
            "concurrent",
            "rust",
            "join_all((0..total)",
            "join_all((0..16)",
        ),
        (
            "concurrent",
            "rust",
            "{total}:{a}:{b}:{c}",
            "{total}:{c}:{b}:{a}",
        ),
        ("concurrent", "rust", "bg.set(", "// bg.set("),
        ("concurrent", "c", "slot->index = i;", "slot->index = 0;"),
        (
            "concurrent",
            "c",
            "exact_http_spawn(exact_call_runtime(call), &req, on_bg, NULL, app);",
            "exact_http_send(call, &req, on_bg, app);",
        ),
        (
            "concurrent",
            "cpp",
            "exact::spawn(run_bg(&bg));",
            "// exact::spawn(run_bg(&bg));",
        ),
        (
            "concurrent",
            "zig",
            "req.spawn(call.runtime(), self, onBgReply, null);",
            "req.send(call, self, onSlowReply, null);",
        ),
        (
            "concurrent",
            "laser",
            "http_post(\"https://api.example.test/bg\").json_bytes(\"\\\"audit\\\"\").spawn(call, TAG_BG, 0)",
            "http_post(\"https://api.example.test/bg\").json_bytes(\"\\\"audit\\\"\").send(call, TAG_BG, 0)",
        ),
        (
            "concurrent",
            "blood",
            "exact.http_spawn(req, call, TAG_BG, 0)",
            "exact.http_send(req, call, TAG_BG, 0)",
        ),
        (
            "concurrent",
            "alien",
            "(task-spawn",
            "(task-do",
        ),
        ("http", "rust", "X-Client", "X-Wrong"),
        (
            "http",
            "rust",
            "https://denied.example.test/nope",
            "https://api.example.test/profile",
        ),
        ("tables", "rust", "{tag}-{i}", "wrong-{i}"),
        (
            "tables",
            "c",
            "exact_answer_echoItems(call, items);",
            "exact_fail(call, \"E_BAD\", \"bad\");",
        ),
        ("tables", "cpp", "co_return items;", "co_return exact::Error::code(\"E_BAD\", \"bad\");"),
        ("tables", "zig", "call.answer(items);", "call.fail(\"E_BAD\", \"bad\");"),
        ("tables", "laser", "answer_echoItems(call, items)", "exact_fail(call, \"E_BAD\", \"bad\")"),
        (
            "tables",
            "blood",
            "exact_types.answer_echoItems(call, items)",
            "exact.fail(call, \"E_BAD\", \"bad\")",
        ),
        ("tables", "ts", "`${tag}-${i}`", "`wrong-${i}`"),
        ("keep_table", "rust", "kept:{len}", "wrong:{len}"),
        ("keep_table", "c", "\"kept:\"", "\"bad:\""),
        ("keep_table", "cpp", "\"kept:\"", "\"bad:\""),
        ("keep_table", "zig", "\"kept:{d}\"", "\"bad:{d}\""),
        ("keep_table", "laser", "\"kept:\"", "\"bad:\""),
        ("keep_table", "blood", "\"kept:${n}\"", "\"bad:${n}\""),
        ("keep_table", "alien", "\"kept:\"", "\"bad:\""),
        (
            "large_table",
            "rust",
            "{id_sum}:{bytes}:ok",
            "{id_sum}:0:ok",
        ),
        ("large_table", "c", ":ok", ":no"),
        ("large_table", "cpp", ":ok", ":no"),
        ("large_table", "zig", ":ok", ":no"),
        ("large_table", "laser", ":ok", ":no"),
        ("large_table", "blood", ":ok", ":no"),
        ("large_table", "alien", ":ok", ":no"),
        ("collections", "rust", "note:{clean}", "bad:{clean}"),
        ("collections", "rust", "E_REFUSED", "E_OTHER"),
        ("collections", "c", "\"note:\"", "\"bad:\""),
        ("collections", "cpp", "\"note:\"", "\"bad:\""),
        ("collections", "zig", "\"note:{s}\"", "\"bad:{s}\""),
        ("collections", "laser", "\"note:\"", "\"bad:\""),
        ("collections", "blood", "\"note:${clean}\"", "\"bad:${clean}\""),
        ("collections", "swift", "\"note:\\(clean)\"", "\"bad:\\(clean)\""),
        ("collections", "kotlin", "\"note:$clean\"", "\"bad:$clean\""),
        ("collections", "alien", "\"note:\"", "\"bad:\""),
        (
            "large_table",
            "ts",
            "`${idSum}:${bytes}:ok`",
            "`${idSum}:0:ok`",
        ),
    ];
    assert_seeded_mistakes_caught(cases);
}

fn assert_seeded_mistakes_caught(cases: &[(&str, &str, &str, &str)]) {
    for &(cap, lang, from, to) in cases {
        let file_name = lang_file(lang);
        if exact_library_build::Language::ALL
            .into_iter()
            .find(|l| l.file_name() == file_name)
            .is_some_and(|l| !exact_library_build::test_compiler(l))
        {
            continue;
        }
        let staged = stage_cell(cap, lang);
        let file = staged.path().join(file_name);
        let orig = fs::read_to_string(&file).unwrap();
        assert!(
            orig.contains(from),
            "seed needle `{from}` not found in {cap}/{}",
            lang_file(lang)
        );
        fs::write(&file, orig.replacen(from, to, 1)).unwrap();
        let env = run_cell(staged.path(), "hostless");
        assert_ne!(
            env.exit_code, 0,
            "seeded mistake {cap}/{lang} ({from} -> {to}) was not caught by app.test.contract!"
        );
    }
}

#[test]
#[ignore = "compiles app.rs and app.swift for hostless exact test; scheduled by app-library-suite"]
fn hostless_compiled_app_code_features_direct_caching_and_refusals() {
    // 1. Coexistence (app.rs + app.ts) + direct functions (exact:app + exact:table), both with a
    //    compiled source and direct-only.
    let mixed = tempfile::tempdir().unwrap();
    fs::write(
        mixed.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.test.direct","name":"Direct"}}"#,
    )
    .unwrap();
    fs::write(
        mixed.path().join("app.contract"),
        r#"type Order = { price: number, active: bool }

component App:
  resource fromRust = greeting() as shape string else empty()
  resource fromTs = total() as shape number else empty()
  view:
    column:
      text fromRust testId="rust"
      text `${fromTs}` testId="ts"
"#,
    )
    .unwrap();
    fs::write(
        mixed.path().join("app.rs"),
        r#"use exact_app::{Error, Rows};
use exact_types::Order;

#[derive(Default)]
struct Mixed;

exact_app::export!(Mixed: greeting; sum_active);

impl Mixed {
    async fn greeting(&self) -> Result<String, Error> {
        Ok("from-rs".into())
    }
}

fn sum_active(orders: Rows<'_, Order>, min_price: f64) -> f64 {
    orders
        .iter()
        .filter(|o| o.active() && o.price() >= min_price)
        .map(|o| o.price())
        .sum()
}
"#,
    )
    .unwrap();
    fs::write(
        mixed.path().join("app.ts"),
        r#"import { sum_active } from "exact:app";
import { table } from "exact:table";

export function total(): number {
  const rows = table.Order([
    { price: 12, active: true },
    { price: 4, active: true },
    { price: 20, active: false },
    { price: 18, active: true },
  ]);
  return sum_active(rows, 10);
}
"#,
    )
    .unwrap();
    fs::write(
        mixed.path().join("app.test.contract"),
        r#"test "coexistence and direct functions":
  expect text "rust" == "from-rs"
  expect text "ts" == "30"
"#,
    )
    .unwrap();
    let out = exact(&["test"], mixed.path());
    assert_all_tests_passed(&out, "coexistence + direct");

    // 2. HTTP fixtures (answer, fail, pass, defer/release, unanswered naming method+URL),
    //    reload reset, Drop on cancelled call, end-of-test fresh state, and shared check cache.
    let http_dir = tempfile::tempdir().unwrap();
    fs::write(
        http_dir.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.test.http","name":"HttpFull"},"grants":["net.fetch https://api.example.test"]}"#,
    )
    .unwrap();
    fs::write(
        http_dir.path().join("app.contract"),
        r#"component App:
  state open = false
  resource slow = slow() when open as shape string else empty()
  mutation pinged as shape string
  mutation saved as shape string
  action toggle:
    open = !open
  action ping:
    send pinged = ping()
  action save(kind: string):
    send saved = saveItem(kind)
  view:
    column:
      text slow testId="slow"
      text match pinged { case some(v) => v, case none => "none" } testId="pinged"
      text match saved { case some(v) => v, case none => "none" } testId="saved"
      if failed(saved):
        text "Save failed" testId="save-failed"
      button "Toggle" press=toggle testId="toggle"
      button "Ping" press=ping testId="ping"
      button "Save" press=save("ok") testId="save"
      button "Missing" press=save("missing") testId="missing"
"#,
    )
    .unwrap();
    let make_app_rs = |tag: &str| {
        format!(
            r#"use exact_app::{{http, Error, State}};

#[derive(Default)]
struct Full {{
    seen: State<u32>,
    dropped: State<u32>,
}}

struct DropGuard<'a>(&'a State<u32>, bool);
impl Drop for DropGuard<'_> {{
    fn drop(&mut self) {{
        if !self.1 {{
            self.0.set(self.0.get() + 1);
        }}
    }}
}}

exact_app::export!(Full: slow, ping, saveItem);

impl Full {{
    async fn slow(&self) -> Result<String, Error> {{
        let mut guard = DropGuard(&self.dropped, false);
        let reply = http::get("https://api.example.test/slow").send().await?;
        guard.1 = true;
        Ok(String::from_utf8_lossy(&reply.body).into_owned())
    }}

    async fn ping(&self) -> Result<String, Error> {{
        let next = self.seen.get() + 1;
        self.seen.set(next);
        Ok(format!("{tag}:seen={{next}}:dropped={{}}", self.dropped.get()))
    }}

    async fn save_item(&self, kind: String) -> Result<String, Error> {{
        let url = if kind == "missing" {{
            "https://api.example.test/missing"
        }} else {{
            "https://api.example.test/items"
        }};
        let reply = http::post(url).body("tea").send().await?;
        Ok(format!("{{}}:{{}}", reply.status, String::from_utf8_lossy(&reply.body)))
    }}
}}
"#
        )
    };
    fs::write(http_dir.path().join("app.rs"), make_app_rs("v1")).unwrap();
    fs::write(
        http_dir.path().join("app.test.contract"),
        r#"test "fail, pass, drop, and reload":
  answer fetch "https://api.example.test/" with 200 "fallback"
  answer fetch "https://api.example.test/items" method POST with 201 "specific"
  tap "save"
  expect text "saved" == "201:specific"
  pass fetch "https://api.example.test/items"
  tap "save"
  expect text "saved" == "200:fallback"
  fail fetch "https://api.example.test/items" times 1
  tap "save"
  expect tree has "save-failed"

  answer fetch "https://api.example.test/slow" with 200 "late"
  defer fetch "https://api.example.test/slow"
  tap "ping"
  expect text "pinged" == "v1:seen=1:dropped=0"
  tap "toggle"
  tap "toggle"
  tap "ping"
  expect text "pinged" == "v1:seen=2:dropped=1"
  reload
  tap "ping"
  expect text "pinged" == "v1:seen=1:dropped=0"

test "fresh library state per test":
  tap "ping"
  expect text "pinged" == "v1:seen=1:dropped=0"
"#,
    )
    .unwrap();

    // First run compiles app.rs into the shared `exact check` work folder.
    let plan = contract::compile_path(&http_dir.path().join("app.contract")).unwrap();
    let plans = contract::app_code_plans(http_dir.path(), Some(&plan), None).unwrap();
    let first =
        exact_library_build::build_host_libraries(http_dir.path(), &repo_root(), Some(&plans))
            .unwrap()
            .remove(0);
    assert!(first.rebuilt, "first build must compile app.rs");

    // Unchanged run builds nothing (`rebuilt == false`).
    let second =
        exact_library_build::build_host_libraries(http_dir.path(), &repo_root(), Some(&plans))
            .unwrap()
            .remove(0);
    assert!(!second.rebuilt, "unchanged run must skip compilation");
    assert_eq!(first.library, second.library);

    let out = exact(&["test"], http_dir.path());
    assert_all_tests_passed(&out, "http full v1");

    // Editing app.rs rebuilds and `exact test` sees the updated behavior.
    fs::write(http_dir.path().join("app.rs"), make_app_rs("v2")).unwrap();
    let third =
        exact_library_build::build_host_libraries(http_dir.path(), &repo_root(), Some(&plans))
            .unwrap()
            .remove(0);
    assert!(third.rebuilt, "edited app.rs must rebuild");
    fs::write(
        http_dir.path().join("app.test.contract"),
        r#"test "sees edited app.rs":
  tap "ping"
  expect text "pinged" == "v2:seen=1:dropped=0"
"#,
    )
    .unwrap();
    let out = exact(&["test"], http_dir.path());
    assert_all_tests_passed(&out, "http full v2");

    // Unanswered HTTP request fails naming its method and URL.
    fs::write(
        http_dir.path().join("app.test.contract"),
        r#"test "unanswered":
  tap "missing"
"#,
    )
    .unwrap();
    let out = exact(&["test"], http_dir.path());
    assert_ne!(out.exit_code, 0);
    assert!(
        out.findings.iter().any(|f| f.message.contains("POST")
            && f.message.contains("https://api.example.test/missing")),
        "unanswered request must name method and URL: {:?}",
        out.findings
    );

    // 3. app.swift in `exact test` on macOS (at default macOS 14.0 floor).
    #[cfg(target_os = "macos")]
    {
        let swift = tempfile::tempdir().unwrap();
        fs::write(
            swift.path().join("app.json"),
            r#"{"app":{"id":"dev.exact.test.swift","name":"SwiftTest"}}"#,
        )
        .unwrap();
        fs::write(
            swift.path().join("app.contract"),
            "component App:\n  resource hello = hello() as shape string else empty()\n  view:\n    text hello testId=\"hello\"\n",
        )
        .unwrap();
        fs::write(
            swift.path().join("app.swift"),
            r#"import ExactApp

final class SwiftTest {
  func hello() -> String { "from-swift" }
}

let exactApp = exactExport(SwiftTest.self, "hello")
"#,
        )
        .unwrap();
        fs::write(
            swift.path().join("app.test.contract"),
            "test \"app.swift\":\n  expect text \"hello\" == \"from-swift\"\n",
        )
        .unwrap();
        let out = exact(&["test"], swift.path());
        assert_all_tests_passed(&out, "hostless app.swift");
    }

    // 4. app.kt in hostless `exact test` via embedded JVM.
    if exact_library_build::test_compiler(exact_library_build::Language::Kotlin) {
        let kt = tempfile::tempdir().unwrap();
        fs::write(
            kt.path().join("app.json"),
            r#"{"app":{"id":"dev.exact.test.kt","name":"KtTest"}}"#,
        )
        .unwrap();
        fs::write(
            kt.path().join("app.contract"),
            "component App:\n  resource hello = hello() as shape string else empty()\n  view:\n    text hello testId=\"hello\"\n",
        )
        .unwrap();
        fs::write(
            kt.path().join("app.kt"),
            r#"import exact.app.*

class KtTest {
  fun hello(): String = "from-kotlin"
}

val exactApp = exactExport(::KtTest, "hello")
"#,
        )
        .unwrap();
        fs::write(
            kt.path().join("app.test.contract"),
            "test \"app.kt\":\n  expect text \"hello\" == \"from-kotlin\"\n",
        )
        .unwrap();
        let out = exact(&["test"], kt.path());
        assert_all_tests_passed(&out, "hostless app.kt");
    }

    // 5. Missing app implementation failure does not speak of a data crate.
    let missing = tempfile::tempdir().unwrap();
    fs::write(
        missing.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.test.missing","name":"Missing"}}"#,
    )
    .unwrap();
    fs::write(
        missing.path().join("app.contract"),
        "component App:\n  resource hello = hello() as shape string else empty()\n  view:\n    text hello testId=\"hello\"\n",
    )
    .unwrap();
    fs::write(
        missing.path().join("app.test.contract"),
        "test \"missing\":\n  expect text \"hello\" == \"hi\"\n",
    )
    .unwrap();
    let out = exact(&["test"], missing.path());
    assert_ne!(out.exit_code, 0);
    for f in &out.findings {
        assert!(
            !f.message.to_ascii_lowercase().contains("data crate"),
            "missing-source failure must not speak of a data crate: {}",
            f.message
        );
    }
}

#[test]
#[ignore = "compiles app.rs to verify spawn and test-clock timeouts in exact test; scheduled by app-library-suite"]
fn hostless_spawn_and_request_timeouts_under_test_clock() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.test.spawn.timeout","name":"SpawnTimeout"},"grants":["net.fetch https://api.example.test","net.fetch https://cdn.example.test"]}"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"component App:
  state n = 0
  resource status = bgStatus(n) as shape string else empty()
  mutation bg as shape string
  mutation req as shape string
  action bump:
    n = n + 1
  action runBg(mode: string):
    send bg = runBg(mode)
  action runReq(mode: string):
    send req = runReq(mode)
  derive reqErr = match failure(req) { case some(f) => f.message, case none => "" }
  view:
    column:
      text status testId="status"
      text match bg { case some(v) => v, case none => "none" } testId="bg"
      text match req { case some(v) => v, case none => "none" } testId="req"
      text reqErr testId="req-err"
      if pending(req):
        text "Pending" testId="req-pending"
      if failed(req):
        text "Req failed" testId="req-failed"
      button "Bump" press=bump testId="bump"
      button "Bg immediate" press=runBg("immediate") testId="bg-immediate"
      button "Bg chain" press=runBg("chain") testId="bg-chain"
      button "Bg timeout" press=runBg("timeout") testId="bg-timeout"
      button "Bg missing" press=runBg("missing") testId="bg-missing"
      button "Req limit" press=runReq("limit") testId="req-limit"
      button "Req none" press=runReq("none") testId="req-none"
      button "Req idle" press=runReq("idle") testId="req-idle"
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{http, spawn, Error, State};
use std::rc::Rc;
use std::time::Duration;

#[derive(Default)]
struct SpawnTimeoutApp {
    bg: Rc<State<String>>,
}

exact_app::export!(SpawnTimeoutApp: bgStatus, runBg, runReq);

impl SpawnTimeoutApp {
    async fn bg_status(&self, _n: f64) -> Result<String, Error> {
        let value = self.bg.get();
        Ok(if value.is_empty() {
            "idle".into()
        } else {
            value
        })
    }

    async fn run_bg(&self, mode: String) -> Result<String, Error> {
        let bg = Rc::clone(&self.bg);
        spawn(async move {
            let outcome = match mode.as_str() {
                "immediate" => http::post("https://api.example.test/audit")
                    .json(&"now")
                    .send()
                    .await
                    .map(|r| String::from_utf8_lossy(&r.body).into_owned()),
                "chain" => match http::post("https://api.example.test/step1")
                    .json(&"one")
                    .send()
                    .await
                {
                    Ok(first) => http::get("https://cdn.example.test/step2")
                        .send()
                        .await
                        .map(|second| {
                            format!(
                                "{}+{}",
                                String::from_utf8_lossy(&first.body),
                                String::from_utf8_lossy(&second.body)
                            )
                        }),
                    Err(err) => Err(err),
                },
                "timeout" => http::get("https://api.example.test/bg-slow")
                    .timeout(Duration::from_millis(500))
                    .send()
                    .await
                    .map(|r| String::from_utf8_lossy(&r.body).into_owned()),
                _ => http::post("https://api.example.test/unanswered")
                    .body("x")
                    .send()
                    .await
                    .map(|r| String::from_utf8_lossy(&r.body).into_owned()),
            };
            match outcome {
                Ok(text) => bg.set(text),
                Err(err) => bg.set(format!("err:{}", err.message())),
            }
        });
        Ok("launched".into())
    }

    async fn run_req(&self, mode: String) -> Result<String, Error> {
        let builder = match mode.as_str() {
            "limit" => http::get("https://api.example.test/slow/limit")
                .timeout(Duration::from_millis(500)),
            "none" => http::get("https://api.example.test/slow/none").no_timeout(),
            _ => http::get("https://api.example.test/slow/idle"),
        };
        let reply = builder.send().await?;
        Ok(String::from_utf8_lossy(&reply.body).into_owned())
    }
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.test.contract"),
        r#"test "spawned immediate, chained, and failed work settles before the next step":
  answer fetch "https://api.example.test/audit" method POST with 200 "audited"
  tap "bg-immediate"
  expect text "bg" == "launched"
  expect request POST "https://api.example.test/audit" "now"
  tap "bump"
  expect text "status" == "audited"
  expect no failures

  answer fetch "https://api.example.test/step1" method POST with 200 "one"
  answer fetch "https://cdn.example.test/step2" with 200 "two"
  tap "bg-chain"
  expect text "bg" == "launched"
  tap "bump"
  expect text "status" == "one+two"
  expect no failures

  pass fetch "https://api.example.test/audit"
  fail fetch "https://api.example.test/audit" times 1
  tap "bg-immediate"
  expect text "bg" == "launched"
  tap "bump"
  expect text "status" == "err:fetch failed (driver fault): https://api.example.test/audit"

test "request timeout ends when the test clock passes it and spares no_timeout and idle":
  answer fetch "https://api.example.test/slow/limit" with 200 "ok-limit"
  answer fetch "https://api.example.test/slow/none" with 200 "ok-none"
  answer fetch "https://api.example.test/slow/idle" with 200 "ok-idle"
  defer fetch "https://api.example.test/slow/"
  tap "req-limit"
  expect request GET "https://api.example.test/slow/limit"
  clock +400
  expect tree has "req-pending"
  expect text "req" == "none"
  clock +100
  expect tree has "req-failed"
  expect text "req-err" == "The request timed out."

  tap "req-limit"
  clock +300
  expect tree has "req-pending"
  release fetch "https://api.example.test/slow/"
  expect text "req" == "ok-limit"
  clock +500
  expect text "req" == "ok-limit"

  defer fetch "https://api.example.test/slow/none"
  tap "req-none"
  clock +60000
  expect tree has "req-pending"
  expect text "req" == "ok-limit"
  release fetch "https://api.example.test/slow/none"
  expect text "req" == "ok-none"

  defer fetch "https://api.example.test/slow/idle"
  tap "req-idle"
  clock +60000
  expect tree has "req-pending"
  expect text "req" == "ok-none"
  release fetch "https://api.example.test/slow/idle"
  expect text "req" == "ok-idle"

test "spawned request timeout ends under the test clock":
  answer fetch "https://api.example.test/bg-slow" with 200 "late"
  defer fetch "https://api.example.test/bg-slow"
  tap "bg-timeout"
  expect text "bg" == "launched"
  expect request GET "https://api.example.test/bg-slow"
  clock +400
  tap "bump"
  expect text "status" == "idle"
  clock +100
  tap "bump"
  expect text "status" == "err:The request timed out."
  expect no failures
"#,
    )
    .unwrap();
    let out = exact(&["test"], dir.path());
    assert_all_tests_passed(&out, "hostless spawn and timeouts");

    // Unanswered request from session-owned work fails naming its method and URL.
    fs::write(
        dir.path().join("app.test.contract"),
        r#"test "unanswered spawned request":
  tap "bg-missing"
"#,
    )
    .unwrap();
    let out = exact(&["test"], dir.path());
    assert_ne!(out.exit_code, 0);
    assert!(
        out.findings.iter().any(|f| f.message.contains("POST")
            && f.message.contains("https://api.example.test/unanswered")),
        "unanswered spawned request must name method and URL: {:?}",
        out.findings
    );
}

#[test]
fn hostless_collection_beside_app_rs_reads_and_writes_through_engine() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.test.collection.rs","name":"CollectionRs"}}"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"type Note = { id: string, title: string }

collection notes: Note key id origin:
  order (id)

component App:
  state draft = "milk"
  state chosen = ""
  resource summary = summarize(chosen) as shape string
  mutation prepared as shape string then commitNote
  mutation tagged as shape Note then saveTagged
  action edit(v: string):
    draft = v
  action prepare:
    send prepared = formatTitle(draft)
  action commitNote:
    match prepared:
      case some(title):
        write added = notes.add(Note(title=title))
      case none:
        draft = draft
  action tagRow(n: Note):
    chosen = n.title
    send tagged = tagNote(n)
  action saveTagged:
    match tagged:
      case some(updated):
        write saved = notes.put(Note(id=updated.id, title=updated.title))
      case none:
        draft = draft
  view:
    column:
      text summary testId="summary"
      input value=draft input=edit aria-label="Draft" testId="draft"
      button "Add" press=prepare testId="add"
      list virtualized=true height=200 estimated-item-height=40:
        for n in notes:
          row height=40:
            button press=tagRow(n) appearance="none" testId=`note-${n.title}`:
              text n.title
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::Error;
use exact_types::Note;

#[derive(Default)]
struct CollectionApp;

exact_app::export!(CollectionApp: summarize, formatTitle, tagNote);

impl CollectionApp {
    async fn summarize(&self, chosen: String) -> Result<String, Error> {
        if chosen.is_empty() {
            Ok("none".into())
        } else {
            Ok(format!("picked:{chosen}"))
        }
    }

    async fn format_title(&self, raw: String) -> Result<String, Error> {
        Ok(raw.trim().to_uppercase())
    }

    async fn tag_note(&self, note: Note) -> Result<Note, Error> {
        Ok(Note {
            id: note.id,
            title: format!("{}-OK", note.title),
        })
    }
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.test.contract"),
        r#"test "app.rs reads collection rows and writes through engine":
  expect text "summary" == "none"
  tap "add"
  expect text "note-MILK" == "MILK"
  tap "note-MILK"
  expect text "summary" == "picked:MILK"
  expect text "note-MILK-OK" == "MILK-OK"
  type "draft" "  bread  "
  tap "add"
  expect text "note-BREAD" == "BREAD"
  expect no failures
"#,
    )
    .unwrap();
    let out = exact(&["test"], dir.path());
    assert_all_tests_passed(&out, "hostless collection beside app.rs");
}

#[test]
fn hostless_data_actor_in_app_ts_beside_app_rs_and_direct_functions() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.test.actor.rs","name":"ActorRs"},"dataActor":{"scope":"session-reset","sources":["nextScore"]}}"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"routes nav:
  tab home "/"
  tab account "/account"
    when signedIn else redirect signedOut
  signedOut "/out"

component App:
  state signedIn = true
  state step = 1
  resource banner = banner(step) as shape string
  resource score = nextScore(step) as shape number
  action bump:
    step = step + 1
  action leave:
    signedIn = false
  view:
    column:
      text `${top(nav).name}:${banner}:${score}` testId="status"
      button "Bump" press=bump testId="bump"
      button "Leave" press=leave testId="leave"
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::Error;
use std::cell::Cell;

#[derive(Default)]
struct ActorRust {
    calls: Cell<u32>,
}

exact_app::export!(ActorRust: banner; scale);

impl ActorRust {
    async fn banner(&self, step: f64) -> Result<String, Error> {
        let next = self.calls.get() + 1;
        self.calls.set(next);
        Ok(format!("rs#{next}@{}", step as u32))
    }
}

fn scale(value: f64) -> f64 {
    value * 10.0
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.ts"),
        r#"import { scale } from "exact:app";

let total = 0;

export function nextScore(step: number): number {
  total += scale(step);
  return total;
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.test.contract"),
        r#"test "dataActor in app.ts and app.rs both run, call direct fns, and reset on navigation":
  expect text "status" == "home:rs#1@1:10"
  tap "bump"
  expect text "status" == "home:rs#2@2:30"
  tap "leave"
  expect text "status" == "signedOut:rs#1@2:20"
  tap "bump"
  expect text "status" == "signedOut:rs#2@3:50"
  expect no failures
"#,
    )
    .unwrap();
    let out = exact(&["test"], dir.path());
    assert_all_tests_passed(&out, "hostless dataActor beside app.rs");
}

#[test]
fn mixed_rust_c_ts_and_c_guide_example_pass_hostless_and_web() {
    // 1. Mixed-language app: app.rs + app.c + app.ts owning disjoint sources and direct functions,
    // sharing one `table.Order(...)` handle across Rust and C direct calls on hostless and web.
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"name":"Mixed","app":{"id":"com.example.mixed","name":"Mixed"}}"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"type Order = { price: number, quantity: number }
type Total = { amount: number, orders: number }

component App:
  resource rustText = fromRust() as shape string
  resource cText = fromC() as shape string
  resource summary = combined(5) as shape string
  view:
    column:
      text rustText testId="rust"
      text cText testId="c"
      text summary testId="summary"
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{Error, Rows};
use exact_types::Order;

#[derive(Default)]
struct RustPart;

exact_app::export!(RustPart: fromRust; rustCount);

impl RustPart {
    async fn from_rust(&self) -> Result<String, Error> {
        Ok("rust-ok".into())
    }
}

fn rustCount(orders: Rows<'_, Order>) -> f64 {
    orders.len() as f64
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.c"),
        r#"#include "exact_types.h"

typedef struct { int unused; } CPart;

static void fromC(CPart *app, exact_call *call) {
    (void)app;
    exact_answer_fromC(call, exact_str_lit("c-ok"));
}

static Total cTotal(OrderRows orders, double least) {
    Total t = { 0.0, 0.0 };
    for (size_t i = 0; i < OrderRows_len(orders); i++) {
        OrderRow o = OrderRows_get(orders, i);
        if (OrderRow_price(o) >= least) {
            t.amount += OrderRow_price(o) * OrderRow_quantity(o);
            t.orders += 1.0;
        }
    }
    return t;
}

EXACT_EXPORT(CPart, fromC);
EXACT_EXPORT_DIRECT(cTotal);
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.ts"),
        r#"import { rustCount, cTotal } from "exact:app";
import { table } from "exact:table";

const orders = table.Order([
  { price: 4, quantity: 10 },
  { price: 12.5, quantity: 2 },
  { price: 30, quantity: 1 },
]);

export function combined(least: number): string {
  const n = rustCount(orders);
  const t = cTotal(orders, least);
  return `${n}:${t.orders}:${t.amount}`;
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.test.contract"),
        r#"test "mixed Rust + C + TS sources and shared table direct calls":
  expect text "rust" == "rust-ok"
  expect text "c" == "c-ok"
  expect text "summary" == "3:2:55"
"#,
    )
    .unwrap();

    let hostless = exact(&["test"], dir.path());
    assert_all_tests_passed(&hostless, "mixed Rust+C+TS hostless");
    let web = exact(&["test", "web"], dir.path());
    assert_all_tests_passed(&web, "mixed Rust+C+TS web");

    // 2. Checked example from `docs/site/pages/c.md` (Trips app with Table + mutation + error code).
    let guide = tempfile::tempdir().unwrap();
    fs::write(
        guide.path().join("app.json"),
        r#"{"name":"Trips","app":{"id":"com.example.trips","name":"Trips"}}"#,
    )
    .unwrap();
    fs::write(
        guide.path().join("app.contract"),
        r#"type Trip = {
  name: string,
  km: number,
  minutes: number,
}

type Summary = {
  count: number,
  km: number,
  fastest: string,
}

type Saved = {
  name: string,
}

component App:
  state least = 0
  state draft = ""
  resource trips = trips() as shape Trip[] else empty()
  resource summary = summarize(trips, least) as shape Summary
  mutation saved as shape Saved refreshes trips
  derive saveCode = match failure(saved) { case some(f) => f.code, case none => "" }
  action edit(v: string):
    draft = v
  action save:
    send saved = addTrip(draft, 12)
  action onlyLong:
    least = 10
  view:
    column gap=8 padding=16:
      text `Trips: ${summary.count}, ${summary.km} km, fastest: ${summary.fastest}` testId="summary"
      button "Only long trips" press=onlyLong testId="long"
      input value=draft input=edit aria-label="Name" placeholder="Name" testId="draft"
      button "Add 12 km" press=save testId="save"
      if saveCode != "":
        text `Not saved: ${saveCode}` role="status" testId="save-code"
"#,
    )
    .unwrap();
    fs::write(
        guide.path().join("app.c"),
        r#"#include "exact_types.h"

typedef struct {
    Trip *added;
    size_t count;
    size_t cap;
} App;

static void app_close(App *app) {
    for (size_t i = 0; i < app->count; i++) exact_str_free(&app->added[i].name);
    free(app->added);
}

static void trips(App *app, exact_call *call) {
    TripBuilder b;
    TripBuilder_init(&b, 2u + app->count);
    Trip t0 = { .name = exact_str_lit("Harbor"), .km = 4.0, .minutes = 14.0 };
    Trip t1 = { .name = exact_str_lit("Forest"), .km = 18.0, .minutes = 52.0 };
    TripBuilder_push(&b, &t0);
    TripBuilder_push(&b, &t1);
    for (size_t i = 0; i < app->count; i++) TripBuilder_push(&b, &app->added[i]);
    TripTable tbl = TripBuilder_finish(&b);
    exact_answer_trips(call, tbl);
    TripTable_release(&tbl);
}

static void summarize(App *app, exact_call *call, TripTable trips, double least) {
    (void)app;
    TripRows rows;
    if (!TripTable_open(trips, &rows)) {
        exact_fail(call, "E_TABLE", "invalid trips table");
        return;
    }
    Summary s = { .count = 0.0, .km = 0.0, .fastest = exact_str_lit("none") };
    double best = 0.0;
    for (size_t i = 0; i < TripRows_len(rows); i++) {
        TripRow r = TripRows_get(rows, i);
        double km = TripRow_km(r);
        if (km < least) continue;
        s.count += 1.0;
        s.km += km;
        double speed = km / TripRow_minutes(r);
        if (speed > best) {
            best = speed;
            s.fastest = TripRow_name(r);
        }
    }
    exact_answer_summarize(call, s);
}

static void addTrip(App *app, exact_call *call, exact_str raw_name, double km) {
    exact_str name = exact_str_trim(raw_name);
    if (name.len == 0) {
        exact_fail(call, "E_EMPTY", "A name is required");
        return;
    }
    if (app->count == app->cap) {
        size_t next = app->cap ? app->cap * 2u : 4u;
        app->added = (Trip *)realloc(app->added, next * sizeof(Trip));
        app->cap = next;
    }
    app->added[app->count++] = (Trip){
        .name = exact_str_dup(name),
        .km = km,
        .minutes = 30.0,
    };
    exact_answer_addTrip(call, (Saved){ .name = name });
}

EXACT_EXPORT_APP(App, NULL, app_close, trips, summarize, addTrip);
"#,
    )
    .unwrap();
    fs::write(
        guide.path().join("app.test.contract"),
        r#"test "Adds a trip and refuses an empty name":
  expect text "summary" == "Trips: 2, 22 km, fastest: Forest"
  tap "save"
  expect text "save-code" == "Not saved: E_EMPTY"
  type "draft" "Coast"
  tap "save"
  expect text "summary" == "Trips: 3, 34 km, fastest: Coast"
"#,
    )
    .unwrap();

    let guide_hostless = exact(&["test"], guide.path());
    assert_all_tests_passed(&guide_hostless, "C guide example hostless");
    let guide_web = exact(&["test", "web"], guide.path());
    assert_all_tests_passed(&guide_web, "C guide example web");
}
