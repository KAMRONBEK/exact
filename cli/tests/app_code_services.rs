//! Hostless Step 5a service tests, pre-build grant checks, and multi-language service sharing
//! tests for compiled app code (LLP 1279 step 5, LLP 1279.000 D4).

use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("cli crate sits directly under repository root")
        .to_path_buf()
}

fn exact(args: &[&str], cwd: &Path) -> exact_op::Envelope {
    let owned: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    exact_cli::run(&owned, cwd)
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
#[ignore = "compiles app.rs to verify native files, blocking, watch, picked handles, and life task; scheduled by app-library-suite"]
fn hostless_native_files_dirs_blocking_assets_watch_and_life_task() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("assets")).unwrap();
    fs::write(dir.path().join("assets/greeting.txt"), "hello-asset").unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.test.files.native","name":"NativeFiles"}}"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"component App:
  mutation step as shape string
  action run(op: string):
    send step = runOp(op)
  view:
    column:
      text match step { case some(v) => v, case none => "idle" } testId="step"
      button "DirsAndBlocking" press=run("dirs") testId="dirs"
      button "ReadMarker" press=run("read-marker") testId="read-marker"
      button "Asset" press=run("asset") testId="asset"
      button "Picked" press=run("picked") testId="picked"
      button "Watch" press=run("watch") testId="watch"
      button "LifeTask" press=run("life-task") testId="life-task"
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{blocking, files, life, Error};

#[derive(Default)]
struct NativeFilesApp;

exact_app::export!(NativeFilesApp: runOp);

impl NativeFilesApp {
    async fn run_op(&self, op: String) -> Result<String, Error> {
        match op.as_str() {
            "dirs" => {
                let dirs = files::dirs().await?;
                let target = dirs.data.join("marker.txt");
                let has_all = dirs.caches.exists()
                    && dirs.temp.exists()
                    && dirs.shared.as_ref().is_some_and(|p| p.exists())
                    && dirs.assets.as_ref().is_some_and(|p| p.exists());
                let written = blocking(move || {
                    std::fs::write(&target, b"persisted-native")
                        .and_then(|()| std::fs::read_to_string(&target))
                })
                .await
                .map_err(|e| Error::code("E_THREAD", e.to_string()))?
                .map_err(|e| Error::code("E_IO", e.to_string()))?;
                Ok(format!("{has_all}:{written}"))
            }
            "read-marker" => {
                let dirs = files::dirs().await?;
                let target = dirs.data.join("marker.txt");
                match std::fs::read_to_string(&target) {
                    Ok(s) => Ok(s),
                    Err(_) => Ok("absent".into()),
                }
            }
            "asset" => files::asset_string("greeting.txt").await,
            "picked" => {
                let picked = files::pick(&files::PickOptions::default()).await?;
                let handle = files::open_picked(&picked[0].token, false).await?;
                let path = handle
                    .path
                    .clone()
                    .ok_or_else(|| Error::code("E_NO_PATH", "expected path"))?;
                let content = blocking(move || std::fs::read_to_string(path))
                    .await
                    .map_err(|e| Error::code("E_THREAD", e.to_string()))?
                    .map_err(|e| Error::code("E_IO", e.to_string()))?;
                handle.close();
                Ok(content)
            }
            "watch" => {
                let dirs = files::dirs().await?;
                let watch_dir = dirs.temp.join("watched");
                std::fs::create_dir_all(&watch_dir)
                    .map_err(|e| Error::code("E_IO", e.to_string()))?;
                let mut watcher = files::watch(&watch_dir, false).await?;
                let file = watch_dir.join("note.txt");
                blocking(move || std::fs::write(file, b"changed"))
                    .await
                    .map_err(|e| Error::code("E_THREAD", e.to_string()))?
                    .map_err(|e| Error::code("E_IO", e.to_string()))?;
                let ev = watcher.next().await;
                drop(watcher);
                Ok(if ev.is_some() { "watched" } else { "closed" }.into())
            }
            "life-task" => {
                let task = life::begin_background_task("flush").await?;
                let rem = task.remaining().map(|d| d.as_secs()).unwrap_or(0);
                task.end();
                Ok(format!("rem:{rem}"))
            }
            other => Err(Error::code("E_UNKNOWN", other)),
        }
    }
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.test.contract"),
        r#"test "native dirs, blocking I/O, reload persistence, asset, picked, watch, and life task":
  tap "dirs"
  expect text "step" == "true:persisted-native"
  reload
  tap "read-marker"
  expect text "step" == "persisted-native"
  tap "asset"
  expect text "step" == "hello-asset"
  tap "picked"
  expect text "step" == "picked-content"
  tap "watch"
  expect text "step" == "watched"
  tap "life-task"
  expect text "step" == "rem:30"

test "second test starts with an isolated temporary folder":
  tap "read-marker"
  expect text "step" == "absent"
"#,
    )
    .unwrap();
    let out = exact(&["test"], dir.path());
    assert_all_tests_passed(&out, "hostless native files and life task");
}

#[test]
fn exact_check_names_missing_service_grants_and_settings_before_build() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"component App:
  resource status = run() as shape string else empty()
  view:
    text status
"#,
    )
    .unwrap();
    let base_manifest = |extra: &str| {
        format!(
            r#"{{
  "name": "CheckServices",
  "app": {{ "id": "dev.exact.checkservices", "name": "CheckServices" }},
  "host": {{ "ios": {{ "minimumOS": "18.0" }}, "macos": {{ "minimumOS": "15.0" }} }}{extra}
}}"#
        )
    };
    let findings_text = |env: &exact_op::Envelope| -> String {
        format!(
            "{}\n{}",
            env.text,
            env.findings
                .iter()
                .map(|f| f.message.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        )
    };

    // 1. Missing net.fetch caught before Cargo compiles app.rs (deliberate syntax/type sentinel
    //    proves check refuses on the missing grant before invoking rustc).
    fs::write(dir.path().join("app.json"), base_manifest("")).unwrap();
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{http, Error};
exact_app::export!(App: run);
#[derive(Default)] struct App;
impl App {
    async fn run(&self) -> Result<String, Error> {
        let _ = http::get("https://api.example.test/ok").send().await?;
        let _: THIS_WOULD_FAIL_IF_CARGO_RAN = ();
        Ok("ok".into())
    }
}
"#,
    )
    .unwrap();
    for args in [
        &["check"][..],
        &["check", "ios"][..],
        &["check", "android"][..],
        &["check", "macos"][..],
        &["check", "web"][..],
    ] {
        let out = exact(args, dir.path());
        assert_ne!(out.exit_code, 0, "{args:?} unexpectedly succeeded");
        let text = findings_text(&out);
        assert!(
            text.contains("net.fetch") && !text.contains("THIS_WOULD_FAIL_IF_CARGO_RAN"),
            "{args:?} did not fail before build naming net.fetch:\n{text}"
        );
    }

    // 2. Missing secret.keep on Android and missing NSFaceIDUsageDescription on iOS.
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{secrets, Error};
exact_app::export!(App: run);
#[derive(Default)] struct App;
impl App {
    async fn run(&self) -> Result<String, Error> {
        let opts = secrets::Options::new().unlock(secrets::UnlockPolicy::UserPresence);
        let _ = secrets::read_with("tok", &opts).await?;
        let _: THIS_WOULD_FAIL_IF_CARGO_RAN = ();
        Ok("ok".into())
    }
}
"#,
    )
    .unwrap();
    let android_no_secret = exact(&["check", "android"], dir.path());
    assert_ne!(android_no_secret.exit_code, 0);
    let text = findings_text(&android_no_secret);
    assert!(
        text.contains("secret.keep") && !text.contains("THIS_WOULD_FAIL_IF_CARGO_RAN"),
        "check android did not name missing secret.keep before build:\n{text}"
    );

    fs::write(
        dir.path().join("app.json"),
        base_manifest(r#", "grants": ["secret.keep tok"]"#),
    )
    .unwrap();
    let ios_no_face = exact(&["check", "ios"], dir.path());
    assert_ne!(ios_no_face.exit_code, 0);
    let text = findings_text(&ios_no_face);
    assert!(
        text.contains("apple.permissions.NSFaceIDUsageDescription")
            && !text.contains("THIS_WOULD_FAIL_IF_CARGO_RAN"),
        "check ios did not name missing NSFaceIDUsageDescription before build:\n{text}"
    );
    // One app folder serves native hosts and the web, so a web check accepts the code and only its
    // call is refused: the check gets as far as the compiler.
    let web_secret = exact(&["check", "web"], dir.path());
    assert_ne!(web_secret.exit_code, 0);
    let text = findings_text(&web_secret);
    assert!(
        text.contains("THIS_WOULD_FAIL_IF_CARGO_RAN"),
        "check web stopped before the compiler:\n{text}"
    );

    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{secrets, Error};
exact_app::export!(App: run);
#[derive(Default)] struct App;
impl App {
    async fn run(&self) -> Result<String, Error> {
        let opts = secrets::Options::new().access_group("TEAM.shared");
        let _ = secrets::read_with("tok", &opts).await?;
        let _: THIS_WOULD_FAIL_IF_CARGO_RAN = ();
        Ok("ok".into())
    }
}
"#,
    )
    .unwrap();
    let ios_no_kc = exact(&["check", "ios"], dir.path());
    assert_ne!(ios_no_kc.exit_code, 0);
    let text = findings_text(&ios_no_kc);
    assert!(
        text.contains("host.ios.keychainGroups") && !text.contains("THIS_WOULD_FAIL_IF_CARGO_RAN"),
        "check ios did not name missing host.ios.keychainGroups before build:\n{text}"
    );

    // 3. Missing background.sync and missing background_tasks on iOS & Android.
    fs::write(dir.path().join("app.json"), base_manifest("")).unwrap();
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{background, Error};
exact_app::export!(App: run);
#[derive(Default)] struct App;
impl App {
    async fn run(&self) -> Result<String, Error> {
        background::register("sync", &background::TaskSpec::refresh("run")).await?;
        let _: THIS_WOULD_FAIL_IF_CARGO_RAN = ();
        Ok("ok".into())
    }
}
"#,
    )
    .unwrap();
    let no_bg_grant = exact(&["check", "ios"], dir.path());
    assert_ne!(no_bg_grant.exit_code, 0);
    let text = findings_text(&no_bg_grant);
    assert!(
        text.contains("background.sync") && !text.contains("THIS_WOULD_FAIL_IF_CARGO_RAN"),
        "check ios did not name missing background.sync:\n{text}"
    );

    fs::write(
        dir.path().join("app.json"),
        base_manifest(r#", "grants": ["background.sync"]"#),
    )
    .unwrap();
    for host in ["ios", "android"] {
        let out = exact(&["check", host], dir.path());
        assert_ne!(out.exit_code, 0);
        let text = findings_text(&out);
        assert!(
            text.contains("background_tasks") && !text.contains("THIS_WOULD_FAIL_IF_CARGO_RAN"),
            "check {host} did not name missing background_tasks:\n{text}"
        );
    }

    // 4. Missing host.ios.appGroups / host.macos.appGroups when reading dirs.shared.
    fs::write(dir.path().join("app.json"), base_manifest("")).unwrap();
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{files, Error};
exact_app::export!(App: run);
#[derive(Default)] struct App;
impl App {
    async fn run(&self) -> Result<String, Error> {
        let dirs = files::dirs().await?;
        let _ = dirs.shared;
        let _: THIS_WOULD_FAIL_IF_CARGO_RAN = ();
        Ok("ok".into())
    }
}
"#,
    )
    .unwrap();
    let ios_no_group = exact(&["check", "ios"], dir.path());
    assert_ne!(ios_no_group.exit_code, 0);
    assert!(
        findings_text(&ios_no_group).contains("host.ios.appGroups"),
        "{}",
        findings_text(&ios_no_group)
    );
    let mac_no_group = exact(&["check", "macos"], dir.path());
    assert_ne!(mac_no_group.exit_code, 0);
    assert!(
        findings_text(&mac_no_group).contains("host.macos.appGroups"),
        "{}",
        findings_text(&mac_no_group)
    );

    // 5. app-library/phone-check declares every grant and setting it needs and checks clean
    //    on native hosts, while web refuses its native-only secrets/background grants.
    //    Run against a temporary copy so the checkout's app-library/phone-check never gains `.exact/`.
    let phone_check_src = repo_root().join("app-library/phone-check");
    let ran_here = phone_check_src.join(".exact").exists();
    let phone_check_copy = tempfile::tempdir().unwrap();
    copy_dir_without_exact(&phone_check_src, phone_check_copy.path());
    for args in [
        &["check"][..],
        &["check", "ios"][..],
        &["check", "android"][..],
        &["check", "macos"][..],
    ] {
        let out = exact(args, phone_check_copy.path());
        assert_eq!(
            out.exit_code, 0,
            "phone-check {args:?} failed:\n{}\n{:?}",
            out.text, out.findings
        );
        assert!(
            out.findings.is_empty(),
            "phone-check {args:?} emitted unexpected findings: {:?}",
            out.findings
        );
    }
    let web_phone_check = exact(&["check", "web"], phone_check_copy.path());
    assert_ne!(web_phone_check.exit_code, 0);
    assert_eq!(
        phone_check_src.join(".exact").exists(),
        ran_here,
        "checking phone-check must not leave .exact/ inside the checkout"
    );
}

fn copy_dir_without_exact(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name == ".exact" || name == "target" {
            continue;
        }
        let from = entry.path();
        let to = dst.join(name);
        if from.is_dir() {
            copy_dir_without_exact(&from, &to);
        } else {
            fs::copy(&from, &to).unwrap();
        }
    }
}

#[test]
#[ignore = "compiles app.rs and app.c to verify seeded service suite failures; scheduled by app-library-suite"]
fn seeded_service_mistakes_fail_each_suite_row() {
    let cases: &[(&str, &str, &str, &str)] = &[
        ("timers", "app.rs", "slept:{want}", "wrong:{want}"),
        ("timers", "app.c", "\"timed-out\"", "\"finished\""),
        ("timers", "app.swift", "slept:\\(want)", "wrong:\\(want)"),
        ("timers", "app.kt", "slept:$want", "wrong:$want"),
        ("life", "app.rs", "\"foreground\"", "\"background\""),
        ("life", "app.c", "\"life-ok\"", "\"life-bad\""),
        ("life", "app.swift", "\"life-ok\"", "\"life-bad\""),
        ("life", "app.kt", "\"life-ok\"", "\"life-bad\""),
        ("secrets", "app.rs", "72 * 1024", "16 * 1024"),
        ("secrets", "app.c", "\"keys-ok\"", "\"keys-bad\""),
        ("secrets", "app.swift", "72 * 1024", "16 * 1024"),
        ("secrets", "app.kt", "72 * 1024", "16 * 1024"),
        ("files", "app.rs", "b\"from-files\"", "b\"wrong-data\""),
        ("files", "app.c", "\"from-files\"", "\"wrong-data\""),
        ("files", "app.swift", "\"from-files\"", "\"wrong-data\""),
        ("files", "app.kt", "\"from-files\"", "\"wrong-data\""),
        ("background", "app.rs", "b\"bg-done\"", "b\"bg-wrong\""),
        ("background", "app.c", "\"bg-done\"", "\"bg-wrong\""),
        ("background", "app.swift", "\"bg-done\"", "\"bg-wrong\""),
        ("background", "app.kt", "\"bg-done\"", "\"bg-wrong\""),
    ];
    let suite = repo_root().join("app-library/suite");
    for &(cap, file, from, to) in cases {
        let src = suite.join(cap);
        let tmp = tempfile::tempdir().unwrap();
        for name in ["app.json", "app.contract", "app.test.contract", file] {
            fs::copy(src.join(name), tmp.path().join(name)).unwrap();
        }
        let target = tmp.path().join(file);
        let orig = fs::read_to_string(&target).unwrap();
        assert!(orig.contains(from), "seed `{from}` missing in {cap}/{file}");
        fs::write(&target, orig.replacen(from, to, 1)).unwrap();
        let env = exact(&["test"], tmp.path());
        assert_ne!(
            env.exit_code, 0,
            "seeded mistake {cap}/{file} ({from} -> {to}) was not caught!"
        );
    }
}

#[test]
fn mixed_rust_and_c_share_secrets_timers_files_and_life() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{
  "name": "MixedServices",
  "app": { "id": "dev.exact.mixed.services", "name": "MixedServices" },
  "grants": ["secret.keep shared_tok"]
}"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"component App:
  mutation rsOut as shape string
  mutation cOut as shape string
  action rsSleep:
    send rsOut = rustSleep(100)
  action cSleep:
    send cOut = cSleep(200)
  action rsWrite:
    send rsOut = rustWrite()
  action cRead:
    send cOut = cRead()
  action cDenied:
    send cOut = cDenied()
  action rsLife:
    send rsOut = rustLife()
  action cLife:
    send cOut = cLife()
  view:
    column:
      text match rsOut { case some(v) => v, case none => "none" } testId="rs"
      text match cOut { case some(v) => v, case none => "none" } testId="c"
      button "RsSleep" press=rsSleep testId="rs-sleep"
      button "CSleep" press=cSleep testId="c-sleep"
      button "RsWrite" press=rsWrite testId="rs-write"
      button "CRead" press=cRead testId="c-read"
      button "CDenied" press=cDenied testId="c-denied"
      button "RsLife" press=rsLife testId="rs-life"
      button "CLife" press=cLife testId="c-life"
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{files, life, secrets, sleep, Error};
use std::time::Duration;

#[derive(Default)]
struct RustPart;

exact_app::export!(RustPart: rustSleep, rustWrite, rustLife);

impl RustPart {
    async fn rust_sleep(&self, ms: f64) -> Result<String, Error> {
        let want = ms.max(0.0) as u64;
        sleep(Duration::from_millis(want)).await;
        Ok(format!("rs-slept:{want}"))
    }

    async fn rust_write(&self) -> Result<String, Error> {
        secrets::write("shared_tok", b"from-rust").await?;
        files::private::write("shared/note.txt", b"file-from-rust").await?;
        Ok("rs-wrote".into())
    }

    async fn rust_life(&self) -> Result<String, Error> {
        let task = life::begin_background_task("rs").await?;
        task.end();
        Ok(format!("rs:{:?}", life::state()))
    }
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.c"),
        r#"#include "exact_types.h"

typedef struct { int unused; } CPart;
typedef struct { uint64_t ms; } SleepCtx;
typedef struct { char secret[32]; size_t secret_len; } ReadCtx;

static void free_ctx(void *ud) { free(ud); }

static void on_c_sleep(exact_call *call, uint64_t tid, void *ud) {
    (void)tid;
    SleepCtx *ctx = (SleepCtx *)ud;
    free(ctx);
    exact_answer_cSleep(call, exact_str_lit("c-slept:200"));
}

static void cSleep(CPart *app, exact_call *call, double ms) {
    (void)app;
    SleepCtx *ctx = (SleepCtx *)calloc(1, sizeof(SleepCtx));
    if (!ctx) abort();
    ctx->ms = (uint64_t)(ms > 0.0 ? ms : 0.0);
    exact_timer_set(call, ctx->ms, on_c_sleep, free_ctx, ctx);
}

static void on_c_file(exact_call *call, const exact_svc_reply *rep, void *ud) {
    ReadCtx *ctx = (ReadCtx *)ud;
    if (!rep->ok || !rep->has_data) {
        free(ctx);
        exact_fail(call, "E_MISSING", "file missing");
        return;
    }
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_append(&out, (const uint8_t *)ctx->secret, ctx->secret_len);
    exact_buf_cstr(&out, "+");
    exact_buf_append(&out, rep->data.data, rep->data.length);
    free(ctx);
    exact_answer_cRead(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}

static void on_c_secret(exact_call *call, const exact_svc_reply *rep, void *ud) {
    ReadCtx *ctx = (ReadCtx *)ud;
    if (!rep->ok || !rep->has_data) {
        free(ctx);
        exact_fail(call, "E_MISSING", "secret missing");
        return;
    }
    ctx->secret_len = rep->data.length < sizeof(ctx->secret) ? rep->data.length : sizeof(ctx->secret);
    memcpy(ctx->secret, rep->data.data, ctx->secret_len);
    exact_file_send(call, EXACT_FILE_PRIVATE_READ, "shared/note.txt",
        NULL, 0, NULL, 0, on_c_file, free_ctx, ctx);
}

static void cRead(CPart *app, exact_call *call) {
    (void)app;
    ReadCtx *ctx = (ReadCtx *)calloc(1, sizeof(ReadCtx));
    if (!ctx) abort();
    exact_secret_send(call, EXACT_SECRET_READ, "shared_tok",
        NULL, 0, NULL, 0, on_c_secret, free_ctx, ctx);
}

static void on_c_denied(exact_call *call, const exact_svc_reply *rep, void *ud) {
    (void)ud;
    bool denied = !rep->ok && exact_str_eq_cstr(rep->code, "E_DENIED");
    exact_answer_cDenied(call, exact_str_from_cstr(denied ? "c-denied" : "unexpected"));
}

static void cDenied(CPart *app, exact_call *call) {
    (void)app;
    exact_secret_send(call, EXACT_SECRET_READ, "other_secret",
        NULL, 0, NULL, 0, on_c_denied, NULL, NULL);
}

static void on_c_life_task(exact_call *call, const exact_svc_reply *rep, void *ud) {
    (void)ud;
    if (rep->ok && rep->task_id > 0) exact_life_end_task(exact_call_runtime(call), rep->task_id);
    const char *st = exact_life_state(exact_call_runtime(call)) == EXACT_LIFE_BACKGROUND
        ? "c:Background"
        : "c:Foreground";
    exact_answer_cLife(call, exact_str_from_cstr(st));
}

static void cLife(CPart *app, exact_call *call) {
    (void)app;
    exact_life_begin_task(call, "c", on_c_life_task, NULL, NULL);
}

EXACT_EXPORT(CPart, cSleep, cRead, cDenied, cLife);
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.test.contract"),
        r#"test "Rust and C share grants, secrets, files, concurrent timers, and app life":
  tap "rs-sleep"
  tap "c-sleep"
  clock +120
  expect text "rs" == "rs-slept:100"
  expect text "c" == "none"
  clock +100
  expect text "c" == "c-slept:200"
  tap "rs-write"
  expect text "rs" == "rs-wrote"
  reload
  tap "c-read"
  expect text "c" == "from-rust+file-from-rust"
  tap "c-denied"
  expect text "c" == "c-denied"
  tap "rs-life"
  expect text "rs" == "rs:Foreground"
  tap "c-life"
  expect text "c" == "c:Foreground"
"#,
    )
    .unwrap();

    let out = exact(&["test"], dir.path());
    assert_all_tests_passed(&out, "mixed Rust + C shared services");
}

#[test]
#[ignore = "compiles app.swift and app.kt to verify native services, Flow, blocking pool, and pre-build grant checks"]
fn hostless_swift_and_kotlin_services_full_parity() {
    use exact_library_build::Language;

    let contract_src = r#"component App:
  mutation step as shape string
  action run(op: string):
    send step = runOp(op)
  view:
    column:
      text match step { case some(v) => v, case none => "idle" } testId="step"
      button "Dirs" press=run("dirs") testId="dirs"
      button "ReadMarker" press=run("read-marker") testId="read-marker"
      button "Asset" press=run("asset") testId="asset"
      button "Picked" press=run("picked") testId="picked"
      button "Watch" press=run("watch") testId="watch"
      button "LifeTask" press=run("life-task") testId="life-task"
      button "Interval" press=run("interval") testId="interval"
"#;
    let test_contract = r#"test "native dirs, blocking, reload, asset, picked, watch, life task, and interval":
  tap "dirs"
  expect text "step" == "true:persisted-native"
  reload
  tap "read-marker"
  expect text "step" == "persisted-native"
  tap "asset"
  expect text "step" == "hello-asset"
  tap "picked"
  expect text "step" == "picked-content"
  tap "watch"
  expect text "step" == "watched"
  tap "life-task"
  expect text "step" == "rem:30"
  tap "interval"
  clock +25
  expect text "step" == "ticks:2"

test "second test starts with an isolated temporary folder":
  tap "read-marker"
  expect text "step" == "absent"
"#;

    if exact_library_build::test_compiler(Language::Swift) {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("assets")).unwrap();
        fs::write(dir.path().join("assets/greeting.txt"), "hello-asset").unwrap();
        fs::write(
            dir.path().join("app.json"),
            r#"{"app":{"id":"dev.exact.test.swift.native","name":"SwiftNative"}}"#,
        )
        .unwrap();
        fs::write(dir.path().join("app.contract"), contract_src).unwrap();
        fs::write(dir.path().join("app.test.contract"), test_contract).unwrap();
        fs::write(
            dir.path().join("app.swift"),
            r#"import ExactApp
import Foundation

final class SwiftNativeApp {
  func runOp(_ op: String) async throws -> String {
    switch op {
    case "dirs":
      let dirs = try await Files.dirs()
      let target = dirs.data + "/marker.txt"
      let fm = FileManager.default
      let hasAll =
        fm.fileExists(atPath: dirs.caches) && fm.fileExists(atPath: dirs.temp)
        && (dirs.shared.map { fm.fileExists(atPath: $0) } ?? false)
        && (dirs.assets.map { fm.fileExists(atPath: $0) } ?? false)
      let written = try await blocking {
        try "persisted-native".write(toFile: target, atomically: true, encoding: .utf8)
        return try String(contentsOfFile: target, encoding: .utf8)
      }
      return "\(hasAll):\(written)"
    case "read-marker":
      let dirs = try await Files.dirs()
      let target = dirs.data + "/marker.txt"
      return (try? String(contentsOfFile: target, encoding: .utf8)) ?? "absent"
    case "asset":
      return try await Files.assetString("greeting.txt")
    case "picked":
      let picked = try await Files.pick()
      let handle = try await Files.openPicked(picked[0].token, writable: false)
      guard let path = handle.path else {
        throw ExactError.code("E_NO_PATH", "expected path")
      }
      let content = try await blocking { try String(contentsOfFile: path, encoding: .utf8) }
      handle.close()
      return content
    case "watch":
      let dirs = try await Files.dirs()
      let watchDir = dirs.temp + "/watched"
      try FileManager.default.createDirectory(atPath: watchDir, withIntermediateDirectories: true)
      let watcher = try await Files.watch(watchDir, recursive: false)
      let file = watchDir + "/note.txt"
      try await blocking { try "changed".write(toFile: file, atomically: true, encoding: .utf8) }
      var saw = false
      for await _ in watcher {
        saw = true
        break
      }
      watcher.stop()
      return saw ? "watched" : "closed"
    case "life-task":
      let task = try await Life.beginBackgroundTask(name: "flush")
      let rem = (task.remainingMs ?? 0) / 1000
      task.end()
      return "rem:\(rem)"
    case "interval":
      var count = 0
      for try await _ in interval(milliseconds: 10) {
        count += 1
        if count == 2 { break }
      }
      return "ticks:\(count)"
    default:
      throw ExactError.code("E_UNKNOWN", op)
    }
  }
}

let exactApp = exactExport(SwiftNativeApp.self, "runOp")
"#,
        )
        .unwrap();
        let out = exact(&["test"], dir.path());
        assert_all_tests_passed(&out, "hostless Swift native services");
    }

    if exact_library_build::test_compiler(Language::Kotlin) {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("assets")).unwrap();
        fs::write(dir.path().join("assets/greeting.txt"), "hello-asset").unwrap();
        fs::write(
            dir.path().join("app.json"),
            r#"{"app":{"id":"dev.exact.test.kotlin.native","name":"KotlinNative"}}"#,
        )
        .unwrap();
        fs::write(dir.path().join("app.contract"), contract_src).unwrap();
        fs::write(dir.path().join("app.test.contract"), test_contract).unwrap();
        // Exercise `kotlinx.coroutines` Flow extensions (`Files.watchFlow`, `Time.intervalFlow`).
        fs::write(
            dir.path().join("app.kt"),
            r#"import exact.app.*
import java.io.File
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.take
import kotlinx.coroutines.flow.toList
import kotlin.time.Duration.Companion.milliseconds

class KotlinNativeApp {
    suspend fun runOp(op: String): String = when (op) {
        "dirs" -> {
            val dirs = Files.dirs()
            val target = File(dirs.data, "marker.txt")
            val hasAll = File(dirs.caches).exists() &&
                File(dirs.temp).exists() &&
                (dirs.shared?.let { File(it).exists() } ?: false) &&
                (dirs.assets?.let { File(it).exists() } ?: false)
            val written = blocking {
                target.writeText("persisted-native")
                target.readText()
            }
            "$hasAll:$written"
        }
        "read-marker" -> {
            val dirs = Files.dirs()
            val target = File(dirs.data, "marker.txt")
            if (target.exists()) target.readText() else "absent"
        }
        "asset" -> Files.assetString("greeting.txt")
        "picked" -> {
            val picked = Files.pick()
            Files.openPicked(picked[0].token, writable = false).use { handle ->
                val path = handle.path ?: throw ExactError.code("E_NO_PATH", "expected path")
                blocking { File(path).readText() }
            }
        }
        "watch" -> {
            val dirs = Files.dirs()
            val watchDir = File(dirs.temp, "watched")
            watchDir.mkdirs()
            val watcher = Files.watch(watchDir.path, recursive = false)
            blocking { File(watchDir, "note.txt").writeText("changed") }
            val ev = watcher.asFlow().first()
            if (ev.path.isNotEmpty()) "watched" else "closed"
        }
        "life-task" -> {
            Life.beginBackgroundTask("flush").use { task ->
                val rem = (task.remainingMs ?: 0L) / 1000L
                "rem:$rem"
            }
        }
        "interval" -> {
            val ticks = Time.intervalFlow(10.milliseconds).take(2).toList()
            "ticks:${ticks.size}"
        }
        else -> throw ExactError.code("E_UNKNOWN", op)
    }
}

val exactApp = exactExport(::KotlinNativeApp, "runOp")
"#,
        )
        .unwrap();
        let out = exact(&["test"], dir.path());
        assert_all_tests_passed(&out, "hostless Kotlin native services + Flow");
    }
}
