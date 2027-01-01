//! End-to-end tests for Alien Step 5c capabilities: typed device packages (all shipped
//! declarations + P9 unused-package omission), platform main-thread handles (including cancel-
//! before-run safety), latest & every streams (with backpressure, tables, bytes, keep-open),
//! resource refresh, and service-grant checks (LLP 1279 step 6c).

use crate::{
    check_service_grants,
    codegen::ContractPlans,
    codegen_alien_packages::{render_packages_alien, scan_alien_exact_packages},
    codegen_packages::PACKAGE_DECLARATIONS,
    host_target, services_need, CrateType, Host, Language, Package,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn compile_c_driver(dir: &Path, driver_src: &str) -> PathBuf {
    let root = repo_root();
    let driver_c = dir.join("driver.c");
    let driver_bin = dir.join("driver");
    fs::write(&driver_c, driver_src).unwrap();
    let cc = Command::new("cc")
        .args(["-std=c11", "-O1"])
        .arg("-I")
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg(&driver_c)
        .args(["-lpthread", "-o"])
        .arg(&driver_bin)
        .output()
        .unwrap();
    assert!(
        cc.status.success(),
        "compile C driver failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    driver_bin
}

fn build_alien_app(dir: &Path, app_json: &str, app_aln: &str, plans: &ContractPlans) -> PathBuf {
    let app = dir.join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(app.join("app.json"), app_json).unwrap();
    fs::write(app.join("app.aln"), app_aln).unwrap();
    let work = dir.join("work");
    let target = host_target();
    Package {
        app: &app,
        root: repo_root(),
        work: &work,
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(plans),
    }
    .build_lang(Language::Alien, false)
    .unwrap()
    .library
}

#[test]
fn step5c_packages_codegen_all_31_packages_compile_and_p9_emits_only_used() {
    // 1. P9: unused app gets an empty `exact_packages` module with zero `pkg-` functions.
    let empty = render_packages_alien(&BTreeSet::new()).unwrap();
    assert!(
        !empty.contains("pkg-device") && !empty.contains("(def pkg-"),
        "unused exact_packages.aln must emit no package bindings:\n{empty}"
    );

    // 2. Single used package emits ONLY that package.
    let mut only_device = BTreeSet::new();
    only_device.insert("@exact/device".to_owned());
    let dev_src = render_packages_alien(&only_device).unwrap();
    assert!(dev_src.contains("(def pkg-device-get-info"));
    assert!(dev_src.contains("(def pkg-device-get-network"));
    assert!(dev_src.contains("(def pkg-device-network-changes"));
    assert!(
        !dev_src.contains("pkg-location-") && !dev_src.contains("pkg-clipboard-"),
        "single-package exact_packages.aln must not emit unused packages"
    );

    // 3. Scanner discovers used packages & members, including `@exact/location`'s `current` alias.
    let mut scanned = BTreeMap::new();
    scan_alien_exact_packages(
        "(pkg-device-get-info) (pkg-device-network-changes-next sub) (pkg-location-current) (pkg-local-auth-can-authenticate)",
        &mut scanned,
    );
    assert!(scanned.get("@exact/device").unwrap().contains("getInfo"));
    assert!(scanned
        .get("@exact/device")
        .unwrap()
        .contains("networkChanges"));
    assert!(scanned
        .get("@exact/location")
        .unwrap()
        .contains("getCurrentPosition"));
    assert!(scanned
        .get("@exact/local-auth")
        .unwrap()
        .contains("canAuthenticate"));

    // 4. All shipped `@exact/*` packages render and compile cleanly with `alien`.
    let all_pkgs: BTreeSet<String> = PACKAGE_DECLARATIONS
        .iter()
        .map(|&(pkg, _, _)| pkg.to_owned())
        .collect();
    assert_eq!(all_pkgs.len(), 32, "expected 32 shipped packages");
    let all_src = render_packages_alien(&all_pkgs).unwrap();
    assert!(all_src.contains("(def pkg-location-current"));

    if !crate::test_compiler(Language::Alien) {
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    let pkgs_json: Vec<String> = all_pkgs.iter().map(|p| format!("\"{p}\"")).collect();
    fs::write(
        app.join("app.json"),
        format!(
            r#"{{"app":{{"id":"dev.exact.allpkgs","name":"AllPkgs"}},"packages":[{}]}}"#,
            pkgs_json.join(",")
        ),
    )
    .unwrap();
    fs::write(
        app.join("app.aln"),
        r#"(import exact_app)
(import exact_packages)
(def exact-sources () -> str "ping")
(def ping () -> Task
  (task-do
    (v <- (task-ok (exact-packages-version)))
    (task-ok (number-to-string v))))
"#,
    )
    .unwrap();
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let string = b.primitive(exact_plan::TypeKind::String);
    b.source("ping", &[], string);
    let plans = ContractPlans::from_plan(b.finish().unwrap());
    let work = dir.path().join("work");
    let target = host_target();
    let built = Package {
        app: &app,
        root: repo_root(),
        work: &work,
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    }
    .build_lang(Language::Alien, false)
    .expect("all shipped @exact/* packages must compile cleanly in exact_packages.aln");
    assert!(built.library.is_file());
}

#[test]
fn step5c_services_detection_and_web_platform_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.svcneed","name":"SvcNeed"}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.aln"),
        r#";; comment mentioning platform-main and stream-open-latest
(import exact_app)
(def exact-sources () -> str "probe")
(def probe () -> Task
  (task-do
    (refresh "probe")
    (task-ok "pkg-device-get-info")))
"#,
    )
    .unwrap();
    let manifest: serde_json::Value =
        serde_json::json!({"app":{"id":"dev.exact.svcneed","name":"SvcNeed"}});
    let need = services_need(app, &manifest);
    assert!(need.refresh, "refresh call must be detected");
    assert!(!need.platform, "commented platform-main must be ignored");
    assert!(
        !need.streams,
        "commented stream-open-latest must be ignored"
    );
    assert!(!need.packages, "quoted pkg-device-get-info must be ignored");

    // Now use packages, platform, streams, refresh, files, life, and transfers for real.
    fs::write(
        app.join("app.aln"),
        r#"(import exact_app)
(import exact_packages)
(def exact-sources () -> str "probe")
(def exact-main () -> str "h")
(def h ((p PlatformHandles) (a str)) -> str (cat (platform-kind-name (PlatformHandles-kind p)) a))
(def probe () -> Task
  (task-do
    (_ <- (pkg-device-get-info))
    (_ <- (platform-main "h" ""))
    (_ <- (stream-open-latest))
    (_ <- (file-dirs))
    (_ <- (life-state))
    (_ <- (transfer-list))
    (refresh-all)
    (task-ok "ok")))
"#,
    )
    .unwrap();
    let need = services_need(app, &manifest);
    assert!(need.packages);
    assert!(need.platform);
    assert!(need.streams);
    assert!(need.refresh);
    assert!(need.files);
    assert!(need.life);
    assert!(need.transfers);

    // Web must refuse platform handles clearly; native hosts allow it.
    let plat_manifest: serde_json::Value = serde_json::json!({
        "app": {"id": "dev.exact.svcneed", "name": "SvcNeed"},
        "grants": ["net.fetch https://api.example.com"]
    });
    fs::write(
        app.join("app.aln"),
        r#"(import exact_app)
(def exact-sources () -> str "probe")
(def exact-main () -> str "h")
(def h ((p PlatformHandles) (a str)) -> str (cat (platform-kind-name (PlatformHandles-kind p)) a))
(def probe () -> Task (platform-main "h" ""))
"#,
    )
    .unwrap();
    let web_err = check_service_grants(app, &plat_manifest, Some(Host::Web))
        .expect_err("Host::Web must refuse platform handles in app.aln");
    assert!(
        web_err.to_ascii_lowercase().contains("native window")
            || web_err.to_ascii_lowercase().contains("web"),
        "unexpected web platform error: {web_err}"
    );
    check_service_grants(app, &plat_manifest, Some(Host::Hostless))
        .expect("Hostless allows platform handles");
    check_service_grants(app, &plat_manifest, Some(Host::Macos))
        .expect("macOS allows platform handles");
}

#[test]
fn step5c_runtime_packages_platform_streams_and_refresh_end_to_end() {
    if !crate::test_compiler(Language::Alien) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let num = b.primitive(exact_plan::TypeKind::Number);
    let string = b.primitive(exact_plan::TypeKind::String);
    let row = b.record("Row", &[("id", num), ("label", string)]);
    let row_list = b.list(row);
    b.source("probePkg", &[], string);
    b.source("probePlatform", &[], string);
    b.source("probePlatformCancel", &[], string);
    b.source("probeLatest", &[], string);
    b.source("probeEvery", &[], num);
    b.source("probeTableStream", &[], row_list);
    b.source("probeBytesStream", &[], string);
    b.source("probeRefresh", &[], string);
    let plans = ContractPlans::from_plan(b.finish().unwrap());

    let app_json =
        r#"{"app":{"id":"dev.exact.step5c","name":"Step5c"},"packages":["@exact/device"]}"#;
    let app_aln = r#"(import exact_app)
(import exact_types)
(import exact_packages)

(def exact-sources () -> str "probePkg, probePlatform, probePlatformCancel, probeLatest, probeEvery, probeTableStream, probeBytesStream, probeRefresh")

(def exact-main () -> str "readHandles, shouldNotRun")

(def read-handles ((p PlatformHandles) (arg str)) -> str
  (cat (platform-kind-name (PlatformHandles-kind p)) ":"
       (number-to-string (PlatformHandles-macos-window p)) ":" arg))

(def should-not-run ((p PlatformHandles) (arg str)) -> str
  (let ((_ p) (__ arg)) "RAN-AFTER-CANCEL"))

(def probe-pkg () -> Task
  (task-do
    (pair <- (task-join (pkg-device-get-info) (pkg-device-get-network)))
    (r-info <- (task-ok (car pair)))
    (r-net <- (task-ok (cdr pair)))
    (sub <- (pkg-device-network-changes))
    (ev <- (pkg-device-network-changes-next sub))
    (match r-info
      ((Err e) (task-fail (AppError-code e) (AppError-message e)))
      ((Ok info)
       (match r-net
         ((Err e) (task-fail (AppError-code e) (AppError-message e)))
         ((Ok net)
          (match ev
            ((Err e) (task-fail (AppError-code e) (AppError-message e)))
            ((Ok opt-ev)
             (match opt-ev
               ((None) (task-ok "eof"))
               ((Some nev)
                (task-ok
                  (cat (Device-DeviceInfo-os info) ":"
                       (number-to-string (f64->int (Device-DeviceInfo-logical-cpus info))) ":"
                       (Device-NetworkState-connection net) ":"
                       (Device-NetworkState-connection nev)))))))))))))

(def probe-platform () -> Task
  (task-do
    (res <- (platform-main "readHandles" "hi"))
    (match res
      ((Err e) (task-fail (AppError-code e) (AppError-message e)))
      ((Ok s) (task-ok s)))))

(def probe-platform-cancel () -> Task
  (task-do
    (res <- (task-race (platform-main "shouldNotRun" "x") (task-ok "winner")))
    (task-ok res)))

(def probe-latest () -> Task
  (task-do
    (stream-open-latest)
    (stream-send "v1")
    (stream-send "v2")
    (stream-keep-open)
    (task-ok "")))

(def probe-every () -> Task
  (task-do
    (stream-open-every 2)
    (stream-send 1.0)
    (stream-send 2.0)
    (stream-send 3.0)
    (stream-end)
    (task-ok 0.0)))

(def probe-table-stream () -> Task (!ffi !dyn)
  (let ((b (Row-builder-new)))
    (Row-builder-push b (make-Row 1.0 "alpha"))
    (Row-builder-push b (make-Row 2.0 "beta"))
    (let ((tbl (Row-builder-finish b)))
      (if (null tbl)
        (task-fail "E_TABLE" "build failed")
        (task-do
          (stream-open-latest)
          (Row-stream-send tbl)
          (stream-end)
          (task-ok nil))))))

(def probe-bytes-stream () -> Task
  (task-do
    (stream-open-latest)
    (stream-send-bytes "raw-bytes-ok")
    (stream-end)
    (task-ok "")))

(def probe-refresh () -> Task
  (task-do
    (refresh "probePkg")
    (refresh-many (list "probePkg" "probePlatform"))
    (task-spawn (refresh-all))
    (task-ok "refreshed")))
"#;

    let lib_path = build_alien_app(dir.path(), app_json, app_aln, &plans);
    let lib_escaped = lib_path.to_string_lossy().replace('\\', "\\\\");

    let driver_src = format!(
        r#"#include "exact_library.h"
#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void die(const char *msg) {{ fprintf(stderr, "FAIL: %s\n", msg); exit(1); }}

static void noop_wake(void *c, uint64_t o) {{ (void)c; (void)o; }}
static int run_turn(const exact_library *lib, void *app, exact_buf *ev, exact_batch *work) {{
    exact_batch in = {{ {{ ev->data, ev->len }}, NULL, 0 }};
    memset(work, 0, sizeof(*work));
    int32_t rc = lib->turn(app, &in, work);
    if (rc != 0) {{ fprintf(stderr, "FAIL: turn rc=%d\n", rc); exit(1); }}
    return 0;
}}

static void push_call(exact_buf *b, double call_id, const char *src) {{
    exact_val_w_list(b, 5);
    exact_val_w_f64(b, (double)EXACT_CALL);
    exact_val_w_f64(b, call_id);
    exact_val_w_cstr(b, src);
    exact_val_w_list(b, 0);
    exact_val_w_list(b, 0);
}}

int main(void) {{
    void *dl = dlopen("{lib_escaped}", RTLD_NOW);
    if (!dl) die(dlerror());
    exact_library_entry *entry = (exact_library_entry *)dlsym(dl, "exact_library_alien");
    if (!entry) die("missing exact_library_alien");
    exact_platform plat = {{ NULL, NULL }};
    const exact_library *lib = entry(&plat);
    if (!lib) die("null library");
    exact_host host = {{ 1u, NULL, noop_wake }};
    void *app = lib->open(&host);
    if (!app) die("open failed");

    exact_buf ev; exact_batch work;
    /* 1. probePkg: parallel getInfo + getNetwork + networkChanges event + auto-unsubscribe on return */
    exact_buf_init(&ev);
    exact_val_w_list(&ev, 1);
    push_call(&ev, 1.0, "probePkg");
    run_turn(lib, app, &ev, &work);
    exact_buf_free(&ev);

    double req_info = 0, req_net = 0;
    {{
        exact_val_r r = {{ work.records.data, work.records.length, 0 }};
        uint32_t n = 0; if (!exact_val_r_list(&r, &n) || n != 2) die("expected 2 parallel pkg calls");
        for (uint32_t i = 0; i < n; i++) {{
            uint32_t f = 0; double k = 0, cid = 0, rid = 0;
            exact_str pkg = {{0}}, op = {{0}};
            if (!exact_val_r_list(&r, &f) || f != 7) die("pkg call fields");
            exact_val_r_f64(&r, &k); exact_val_r_f64(&r, &cid); exact_val_r_f64(&r, &rid);
            exact_val_r_str(&r, &pkg); exact_val_r_str(&r, &op);
            exact_val_r_skip(&r); exact_val_r_skip(&r);
            if ((int)k != EXACT_PACKAGE_CALL) die("not PACKAGE_CALL");
            if (op.len == 7 && memcmp(op.data, "getInfo", 7) == 0) req_info = rid;
            if (op.len == 10 && memcmp(op.data, "getNetwork", 10) == 0) req_net = rid;
        }}
    }}
    if (req_info == 0 || req_net == 0) die("missing info/net req ids");
    lib->release(app);

    /* Reply to both parallel package calls -> Alien subscribes to networkChanges */
    exact_buf_init(&ev);
    exact_val_w_list(&ev, 2);
    /* getInfo reply: Record(arch, logicalCpus, os) sorted alphabetically */
    exact_val_w_list(&ev, 7);
    exact_val_w_f64(&ev, (double)EXACT_PACKAGE_RESULT);
    exact_val_w_f64(&ev, req_info);
    exact_val_w_bool(&ev, true);
    exact_val_w_record(&ev, 3);
    exact_val_w_cstr(&ev, "arm64");
    exact_val_w_f64(&ev, 8.0);
    exact_val_w_cstr(&ev, "macos");
    exact_val_w_list(&ev, 0);
    exact_val_w_cstr(&ev, ""); exact_val_w_cstr(&ev, "");
    /* getNetwork reply: Record(connection, isInternetReachable, revision, saveData) */
    exact_val_w_list(&ev, 7);
    exact_val_w_f64(&ev, (double)EXACT_PACKAGE_RESULT);
    exact_val_w_f64(&ev, req_net);
    exact_val_w_bool(&ev, true);
    exact_val_w_record(&ev, 4);
    exact_val_w_cstr(&ev, "wifi");
    exact_val_w_some(&ev); exact_val_w_bool(&ev, true);
    exact_val_w_f64(&ev, 1.0);
    exact_val_w_bool(&ev, false);
    exact_val_w_list(&ev, 0);
    exact_val_w_cstr(&ev, ""); exact_val_w_cstr(&ev, "");
    run_turn(lib, app, &ev, &work);
    exact_buf_free(&ev);

    double sub_id = 0;
    {{
        exact_val_r r = {{ work.records.data, work.records.length, 0 }};
        uint32_t n = 0; if (!exact_val_r_list(&r, &n) || n != 1) die("expected 1 subscribe");
        uint32_t f = 0; double k = 0, cid = 0;
        exact_val_r_list(&r, &f); exact_val_r_f64(&r, &k); exact_val_r_f64(&r, &cid); exact_val_r_f64(&r, &sub_id);
        if ((int)k != EXACT_PACKAGE_SUBSCRIBE) die("expected PACKAGE_SUBSCRIBE");
    }}
    lib->release(app);

    /* Deliver 1 networkChanges event -> expect ANSWER "macos:8:wifi:cellular" */
    exact_buf_init(&ev);
    exact_val_w_list(&ev, 1);
    exact_val_w_list(&ev, 7);
    exact_val_w_f64(&ev, (double)EXACT_PACKAGE_EVENT);
    exact_val_w_f64(&ev, sub_id);
    exact_val_w_f64(&ev, (double)EXACT_PKG_EVENT_ITEM);
    exact_val_w_record(&ev, 4);
    exact_val_w_cstr(&ev, "cellular");
    exact_val_w_some(&ev); exact_val_w_bool(&ev, true);
    exact_val_w_f64(&ev, 2.0);
    exact_val_w_bool(&ev, false);
    exact_val_w_list(&ev, 0);
    exact_val_w_cstr(&ev, ""); exact_val_w_cstr(&ev, "");
    run_turn(lib, app, &ev, &work);
    exact_buf_free(&ev);
    {{
        exact_val_r r = {{ work.records.data, work.records.length, 0 }};
        uint32_t n = 0; exact_val_r_list(&r, &n);
        if (n != 1) die("expected 1 answer for probePkg");
        uint32_t f = 0; double k = 0, cid = 0; exact_str ans = {{0}};
        exact_val_r_list(&r, &f); exact_val_r_f64(&r, &k); exact_val_r_f64(&r, &cid); exact_val_r_str(&r, &ans);
        if ((int)k != EXACT_ANSWER) die("expected EXACT_ANSWER for probePkg");
        if (ans.len != 21 || memcmp(ans.data, "macos:8:wifi:cellular", 21) != 0) die("wrong probePkg answer");
    }}
    lib->release(app);

    /* 2. probePlatform: executes exact_main_closure with fake macos_window pointer */
    exact_buf_init(&ev);
    exact_val_w_list(&ev, 1);
    push_call(&ev, 2.0, "probePlatform");
    run_turn(lib, app, &ev, &work);
    exact_buf_free(&ev);
    double main_req = 0;
    exact_main_closure cl = {{0}};
    {{
        exact_val_r r = {{ work.records.data, work.records.length, 0 }};
        uint32_t n = 0; exact_val_r_list(&r, &n);
        if (n != 1 || work.view_count != 1) die("expected 1 platform_main work + 1 view");
        uint32_t f = 0; double k = 0, cid = 0, pl = 0;
        exact_val_r_list(&r, &f); exact_val_r_f64(&r, &k); exact_val_r_f64(&r, &cid);
        exact_val_r_f64(&r, &main_req); exact_val_r_f64(&r, &pl);
        if ((int)k != EXACT_PLATFORM_MAIN) die("expected PLATFORM_MAIN");
        if (work.views[0].bytes.length != sizeof(exact_main_closure)) die("bad closure size");
        memcpy(&cl, work.views[0].bytes.data, sizeof(cl));
    }}
    lib->release(app);
    /* Run closure on "main thread" with fake macos_window = 0x1234 */
    exact_platform_handles handles;
    memset(&handles, 0, sizeof(handles));
    handles.size = (uint32_t)sizeof(handles);
    handles.platform_kind = EXACT_PLATFORM_MACOS;
    handles.macos_window = (void *)(uintptr_t)0x1234u;
    cl.run(cl.user_data, &handles);

    exact_buf_init(&ev);
    exact_val_w_list(&ev, 1);
    exact_val_w_list(&ev, 5);
    exact_val_w_f64(&ev, (double)EXACT_PLATFORM_MAIN_RESULT);
    exact_val_w_f64(&ev, main_req);
    exact_val_w_bool(&ev, true);
    exact_val_w_cstr(&ev, ""); exact_val_w_cstr(&ev, "");
    run_turn(lib, app, &ev, &work);
    exact_buf_free(&ev);
    {{
        exact_val_r r = {{ work.records.data, work.records.length, 0 }};
        uint32_t n = 0; exact_val_r_list(&r, &n);
        uint32_t f = 0; double k = 0, cid = 0; exact_str ans = {{0}};
        exact_val_r_list(&r, &f); exact_val_r_f64(&r, &k); exact_val_r_f64(&r, &cid); exact_val_r_str(&r, &ans);
        if ((int)k != EXACT_ANSWER) die("expected ANSWER for probePlatform");
        if (ans.len != 13 || memcmp(ans.data, "macos:4660:hi", 13) != 0) {{
            fprintf(stderr, "got platform: %.*s\n", (int)ans.len, ans.data);
            die("wrong probePlatform answer");
        }}
    }}
    lib->release(app);

    /* 3. probePlatformCancel: cancelled platform-main closure must NOT invoke Alien handler */
    exact_buf_init(&ev);
    exact_val_w_list(&ev, 1);
    push_call(&ev, 3.0, "probePlatformCancel");
    run_turn(lib, app, &ev, &work);
    exact_buf_free(&ev);
    int saw_cancel_cl = 0;
    exact_main_closure cancel_cl = {{0}};
    {{
        exact_val_r r = {{ work.records.data, work.records.length, 0 }};
        uint32_t n = 0; exact_val_r_list(&r, &n);
        for (uint32_t i = 0; i < n; i++) {{
            uint32_t f = 0; double k = 0;
            exact_val_r_list(&r, &f); exact_val_r_f64(&r, &k);
            if ((int)k == EXACT_PLATFORM_MAIN) {{
                double cid = 0, rid = 0, pl = 0;
                exact_val_r_f64(&r, &cid); exact_val_r_f64(&r, &rid); exact_val_r_f64(&r, &pl);
                memcpy(&cancel_cl, work.views[(size_t)pl].bytes.data, sizeof(cancel_cl));
                saw_cancel_cl = 1;
            }} else {{
                for (uint32_t j = 1; j < f; j++) exact_val_r_skip(&r);
            }}
        }}
    }}
    lib->release(app);
    if (saw_cancel_cl) {{
        /* Running a cancelled closure must be a safe no-op that frees its ref cleanly. */
        cancel_cl.run(cancel_cl.user_data, &handles);
    }}

    /* 4. probeLatest: OPEN(LATEST, 1) + 2 EMITs, NO STREAM_END and NO ANSWER (keep-open) */
    exact_buf_init(&ev);
    exact_val_w_list(&ev, 1);
    push_call(&ev, 4.0, "probeLatest");
    run_turn(lib, app, &ev, &work);
    exact_buf_free(&ev);
    {{
        exact_val_r r = {{ work.records.data, work.records.length, 0 }};
        uint32_t n = 0; exact_val_r_list(&r, &n);
        if (n != 3) {{ fprintf(stderr, "latest records=%u\n", n); die("expected 3 records for probeLatest"); }}
        uint32_t f = 0; double k = 0;
        exact_val_r_list(&r, &f); exact_val_r_f64(&r, &k);
        if ((int)k != EXACT_STREAM_OPEN) die("expected STREAM_OPEN");
        for (uint32_t j = 1; j < f; j++) exact_val_r_skip(&r);
        exact_val_r_list(&r, &f); exact_val_r_f64(&r, &k);
        if ((int)k != EXACT_STREAM_EMIT) die("expected STREAM_EMIT 1");
        for (uint32_t j = 1; j < f; j++) exact_val_r_skip(&r);
        exact_val_r_list(&r, &f); exact_val_r_f64(&r, &k);
        if ((int)k != EXACT_STREAM_EMIT) die("expected STREAM_EMIT 2");
    }}
    lib->release(app);

    /* 5. probeEvery: cap=2 emits 2 items, suspends on 3rd until STREAM_DEMAND arrives */
    exact_buf_init(&ev);
    exact_val_w_list(&ev, 1);
    push_call(&ev, 5.0, "probeEvery");
    run_turn(lib, app, &ev, &work);
    exact_buf_free(&ev);
    {{
        exact_val_r r = {{ work.records.data, work.records.length, 0 }};
        uint32_t n = 0; exact_val_r_list(&r, &n);
        if (n != 3) {{ fprintf(stderr, "every turn1 records=%u\n", n); die("expected OPEN + 2 EMITs"); }}
    }}
    lib->release(app);

    exact_buf_init(&ev);
    exact_val_w_list(&ev, 1);
    exact_val_w_list(&ev, 3);
    exact_val_w_f64(&ev, (double)EXACT_STREAM_DEMAND);
    exact_val_w_f64(&ev, 5.0);
    exact_val_w_f64(&ev, 2.0);
    run_turn(lib, app, &ev, &work);
    exact_buf_free(&ev);
    {{
        exact_val_r r = {{ work.records.data, work.records.length, 0 }};
        uint32_t n = 0; exact_val_r_list(&r, &n);
        if (n != 2) {{ fprintf(stderr, "every turn2 records=%u\n", n); die("expected EMIT 3 + STREAM_END"); }}
        uint32_t f = 0; double k = 0;
        exact_val_r_list(&r, &f); exact_val_r_f64(&r, &k);
        if ((int)k != EXACT_STREAM_EMIT) die("expected STREAM_EMIT 3");
        for (uint32_t j = 1; j < f; j++) exact_val_r_skip(&r);
        exact_val_r_list(&r, &f); exact_val_r_f64(&r, &k);
        if ((int)k != EXACT_STREAM_END) die("expected STREAM_END");
    }}
    lib->release(app);

    /* 6. probeTableStream & probeBytesStream */
    exact_buf_init(&ev);
    exact_val_w_list(&ev, 2);
    push_call(&ev, 6.0, "probeTableStream");
    push_call(&ev, 7.0, "probeBytesStream");
    run_turn(lib, app, &ev, &work);
    exact_buf_free(&ev);
    {{
        int saw_tbl_view = 0, saw_bytes_view = 0;
        exact_val_r r = {{ work.records.data, work.records.length, 0 }};
        uint32_t n = 0; exact_val_r_list(&r, &n);
        for (uint32_t i = 0; i < n; i++) {{
            uint32_t f = 0; double k = 0;
            exact_val_r_list(&r, &f); exact_val_r_f64(&r, &k);
            if ((int)k == EXACT_STREAM_EMIT_VIEW) {{
                double cid = 0, pl = 0; bool is_bytes = false;
                exact_val_r_f64(&r, &cid); exact_val_r_f64(&r, &pl); exact_val_r_bool(&r, &is_bytes);
                exact_view v = work.views[(size_t)pl];
                if (!is_bytes && v.bytes.length >= 64 && memcmp(v.bytes.data, "IBSL", 4) == 0) saw_tbl_view = 1;
                if (is_bytes && v.bytes.length == 12 && memcmp(v.bytes.data, "raw-bytes-ok", 12) == 0) saw_bytes_view = 1;
            }} else {{
                for (uint32_t j = 1; j < f; j++) exact_val_r_skip(&r);
            }}
        }}
        if (!saw_tbl_view) die("missing IBSL table stream view");
        if (!saw_bytes_view) die("missing raw bytes stream view");
    }}
    lib->release(app);

    /* 7. probeRefresh: 3 REFRESH records (single, many, all from task-spawn) + ANSWER */
    exact_buf_init(&ev);
    exact_val_w_list(&ev, 1);
    push_call(&ev, 8.0, "probeRefresh");
    run_turn(lib, app, &ev, &work);
    exact_buf_free(&ev);
    {{
        int refresh_cnt = 0, saw_empty_all = 0, saw_ans = 0;
        exact_val_r r = {{ work.records.data, work.records.length, 0 }};
        uint32_t n = 0; exact_val_r_list(&r, &n);
        for (uint32_t i = 0; i < n; i++) {{
            uint32_t f = 0; double k = 0;
            exact_val_r_list(&r, &f); exact_val_r_f64(&r, &k);
            if ((int)k == EXACT_REFRESH) {{
                uint32_t ln = 0; exact_val_r_list(&r, &ln);
                for (uint32_t j = 0; j < ln; j++) exact_val_r_skip(&r);
                refresh_cnt++;
                if (ln == 0) saw_empty_all = 1;
            }} else if ((int)k == EXACT_ANSWER) {{
                saw_ans = 1;
                for (uint32_t j = 1; j < f; j++) exact_val_r_skip(&r);
            }} else {{
                for (uint32_t j = 1; j < f; j++) exact_val_r_skip(&r);
            }}
        }}
        if (refresh_cnt != 3 || !saw_empty_all || !saw_ans) {{
            fprintf(stderr, "refresh_cnt=%d all=%d ans=%d\n", refresh_cnt, saw_empty_all, saw_ans);
            die("wrong refresh records");
        }}
    }}
    lib->release(app);

    lib->close(app);
    dlclose(dl);
    printf("step5c all ok\n");
    return 0;
}}
"#
    );

    let bin = compile_c_driver(dir.path(), &driver_src);
    let out = Command::new(&bin).output().unwrap();
    assert!(
        out.status.success(),
        "step5c driver failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("step5c all ok"));
}

#[test]
fn what_arrives_after_its_call_ended_is_given_back() {
    if !crate::test_compiler(Language::Alien) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let string = b.primitive(exact_plan::TypeKind::String);
    for source in ["beginTask", "startWatch", "openPicked"] {
        b.source(source, &[], string);
    }
    let plans = ContractPlans::from_plan(b.finish().unwrap());
    let app = r#"(import exact_app)
(import exact_pv)

(def exact-sources () -> str "beginTask, startWatch, openPicked")

(def begin-task () -> Task
  (task-do (_ <- (life-begin-task "sync")) (task-ok "")))

(def start-watch () -> Task
  (task-do (_ <- (file-watch-start "/tmp/x")) (task-ok "")))

(def open-picked () -> Task
  (task-do (_ <- (file-call (FILE_OPEN_PICKED) "tok" "" nil (PvBool nil))) (task-ok "")))
"#;
    let app_json = r#"{"app":{"id":"dev.exact.alnlate","name":"AlienLate"}}"#;
    let library = build_alien_app(dir.path(), app_json, app, &plans);
    let driver = r#"#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <unistd.h>

static void no_wake(void *c, uint64_t o) { (void)c; (void)o; }
static const exact_library *lib;
static void *app;
static double seen[8]; /* the last work record's numbers */

static void begin(exact_buf *e, uint32_t fields, int kind) {
    exact_buf_init(e);
    exact_val_w_list(e, 1u);
    exact_val_w_list(e, fields);
    exact_val_w_f64(e, kind);
}
static int turn(exact_buf *e) {
    exact_batch in = { { e->data, e->len }, NULL, 0u }, w = { { NULL, 0u }, NULL, 0u };
    int rc = lib->turn(app, &in, &w);
    exact_buf_free(e);
    exact_val_r r = { w.records.data, w.records.length, 0 };
    uint32_t n = 0, fields = 0;
    for (int i = 0; i < 8; i++) seen[i] = -1;
    if (w.records.length) exact_val_r_list(&r, &n);
    while (n--) {
        exact_val_r_list(&r, &fields);
        for (uint32_t i = 0; i < fields; i++) {
            size_t at = r.pos;
            seen[i] = -1;
            if (!exact_val_r_f64(&r, &seen[i])) { r.pos = at; exact_val_r_skip(&r); }
        }
    }
    lib->release(app);
    return rc;
}
static double call_and_drop(int id, const char *source) {
    exact_buf e;
    begin(&e, 5, EXACT_CALL);
    exact_val_w_f64(&e, id);
    exact_val_w_cstr(&e, source);
    exact_val_w_list(&e, 0u);
    exact_val_w_list(&e, 0u);
    turn(&e);
    double request = seen[2];
    begin(&e, 2, EXACT_DROPPED);
    exact_val_w_f64(&e, id);
    turn(&e);
    return request;
}
static void end(exact_buf *e) { exact_val_w_cstr(e, ""); exact_val_w_cstr(e, ""); }

int main(int argc, char **argv) {
    (void)argc;
    void *h = dlopen(argv[1], RTLD_NOW);
    if (!h) { puts(dlerror()); return 1; }
    exact_platform plat = { NULL, NULL };
    lib = ((exact_library_entry *)dlsym(h, "exact_library_alien"))(&plat);
    exact_host host = { 1u, NULL, no_wake };
    app = lib->open(&host);
    exact_buf e;

    double request = call_and_drop(7, "beginTask");
    begin(&e, 7, EXACT_LIFE_TASK_RESULT);
    exact_val_w_f64(&e, request); exact_val_w_bool(&e, true); exact_val_w_f64(&e, 55);
    exact_val_w_none(&e); end(&e);
    if (turn(&e) || seen[0] != EXACT_LIFE_END_TASK || seen[1] != 55) return 2;

    request = call_and_drop(8, "startWatch");
    begin(&e, 7, EXACT_FILE_RESULT);
    exact_val_w_f64(&e, request); exact_val_w_bool(&e, true); exact_val_w_none(&e);
    exact_val_w_f64(&e, 9); end(&e);
    if (turn(&e) || seen[0] != EXACT_FILE || seen[3] != EXACT_FILE_WATCH_STOP || seen[6] != 9) return 3;

    int fds[2];
    if (pipe(fds)) return 4;
    request = call_and_drop(9, "openPicked");
    begin(&e, 7, EXACT_FILE_RESULT);
    exact_val_w_f64(&e, request); exact_val_w_bool(&e, true); exact_val_w_none(&e);
    exact_val_w_list(&e, 3u); exact_val_w_f64(&e, 4); exact_val_w_none(&e);
    exact_val_w_some(&e); exact_val_w_f64(&e, fds[1]); end(&e);
    if (turn(&e) || seen[0] != EXACT_FILE || seen[3] != EXACT_FILE_CLOSE_PICKED || seen[6] != 4) return 5;
    if (write(fds[1], "x", 1) == 1) return 6;
    lib->close(app);
    return 0;
}
"#;
    let out = Command::new(compile_c_driver(dir.path(), driver))
        .arg(&library)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{:?}\n{}{}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}
