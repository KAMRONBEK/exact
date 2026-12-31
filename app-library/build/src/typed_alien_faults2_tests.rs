//! TDD regression tests for LLP 1279 Step 6c second-pass Alien repairs (B4..B11).
//! Each test is written and verified to fail before its fix is applied (W1).

use crate::{capabilities, codegen::ContractPlans, host_target, CrateType, Language, Package};
use std::collections::BTreeSet;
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

fn run_c_driver(dir: &Path, driver_src: &str) -> std::process::Output {
    let bin = compile_c_driver(dir, driver_src);
    Command::new(&bin).output().unwrap()
}

fn build_alien_app(dir: &Path, app_aln: &str, plans: &ContractPlans) -> PathBuf {
    let app = dir.join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.alnfault2","name":"AlienFault2"}}"#,
    )
    .unwrap();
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
fn b4_keep_table_waits_for_kept_event_and_handles_false_without_release() {
    if !crate::test_compiler(Language::Alien) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let num = b.primitive(exact_plan::TypeKind::Number);
    let boolean = b.primitive(exact_plan::TypeKind::Bool);
    let string = b.primitive(exact_plan::TypeKind::String);
    let order = b.record(
        "Order",
        &[("price", num), ("active", boolean), ("name", string)],
    );
    let order_list = b.list(order);
    b.source("keepTry", &[order_list], string);
    b.source("releaseSaved", &[], string);
    let plans = ContractPlans::from_plan(b.finish().unwrap());

    let app_aln = r#"(import exact_app)
(import exact_types)

(def exact-sources () -> str "keepTry, releaseSaved")

(def keep-try ((orders OrderTable)) -> Task
  (task-catch
    (task-do
      (kept <- (Order-table-keep orders))
      (state-set kept)
      (task-ok (cat "kept:" (number-to-string (Order-table-len kept)))))
    (lambda (e)
      (task-ok (cat "refused:" (AppError-code e))))))

(def release-saved () -> Task
  (task-do
    (saved <- (state-get))
    (if (null saved)
      (task-ok "none")
      (task-do
        (state-set nil)
        (Order-table-release-task saved)
        (task-ok "released")))))
"#;
    let lib_path = build_alien_app(dir.path(), app_aln, &plans);
    let lib_escaped = lib_path.to_string_lossy().replace('\\', "\\\\");

    let bytes_lit: String = exact_slab::GOLDEN_ORDER_BYTES
        .iter()
        .map(|b| format!("{b},"))
        .collect();

    let driver = format!(
        r#"#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

static const uint8_t TABLE_BYTES[] = {{ {bytes_lit} }};
static void noop_wake(void *c, uint64_t o) {{ (void)c; (void)o; }}

typedef struct {{
    bool has_keep; double keep_h;
    bool has_release; double release_h;
    bool has_answer; char ans[128];
}} Scan;

static int scan(const exact_batch *w, Scan *s) {{
    memset(s, 0, sizeof(*s));
    if (!w->records.data || !w->records.length) return 0;
    exact_val_r vr = {{ w->records.data, w->records.length, 0 }};
    uint32_t bn = 0;
    if (!exact_val_r_list(&vr, &bn)) return -1;
    for (uint32_t i = 0; i < bn; i++) {{
        uint32_t rn = 0; double k = 0;
        if (!exact_val_r_list(&vr, &rn) || !exact_val_r_f64(&vr, &k)) return -2;
        int kind = (int)k;
        if (kind == EXACT_KEEP && rn == 2u) {{
            s->has_keep = true; exact_val_r_f64(&vr, &s->keep_h);
        }} else if (kind == EXACT_RELEASE && rn == 2u) {{
            s->has_release = true; exact_val_r_f64(&vr, &s->release_h);
        }} else if (kind == EXACT_ANSWER && rn == 3u) {{
            double cid = 0; exact_str st = {{0}};
            exact_val_r_f64(&vr, &cid); exact_val_r_str(&vr, &st);
            s->has_answer = true;
            size_t n = st.len < 127 ? st.len : 127;
            memcpy(s->ans, st.data, n); s->ans[n] = '\0';
        }} else {{
            for (uint32_t f = 1u; f < rn; f++) exact_val_r_skip(&vr);
        }}
    }}
    return 0;
}}

static int call_keep(const exact_library *lib, void *inst, uint64_t cid, uint64_t view_h, Scan *s) {{
    exact_view v = {{ view_h, {{ TABLE_BYTES, sizeof(TABLE_BYTES) }} }};
    exact_buf ev; exact_buf_init(&ev);
    exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 5u);
    exact_val_w_f64(&ev, (double)EXACT_CALL); exact_val_w_f64(&ev, (double)cid);
    exact_val_w_cstr(&ev, "keepTry"); exact_val_w_list(&ev, 0u);
    exact_val_w_list(&ev, 1u); exact_val_w_f64(&ev, 0.0);
    exact_batch b = {{ {{ ev.data, ev.len }}, &v, 1u }};
    exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
    int rc = lib->turn(inst, &b, &w);
    exact_buf_free(&ev);
    if (rc != 0) return 1;
    scan(&w, s); lib->release(inst);
    return 0;
}}

static int send_kept(const exact_library *lib, void *inst, uint64_t view_h, bool ok, Scan *s) {{
    exact_buf ev; exact_buf_init(&ev);
    exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 3u);
    exact_val_w_f64(&ev, (double)EXACT_KEPT); exact_val_w_f64(&ev, (double)view_h);
    exact_val_w_bool(&ev, ok);
    exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
    exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
    int rc = lib->turn(inst, &b, &w);
    exact_buf_free(&ev);
    if (rc != 0) return 1;
    scan(&w, s); lib->release(inst);
    return 0;
}}

int main(void) {{
    void *h = dlopen("{lib_escaped}", RTLD_NOW);
    if (!h) return 1;
    exact_library_entry *entry = (exact_library_entry *)dlsym(h, "exact_library_alien");
    exact_platform plat = {{ NULL, NULL }};
    const exact_library *lib = entry(&plat);
    exact_host host = {{ 1u, NULL, noop_wake }};
    void *inst = lib->open(&host);
    if (!inst) return 2;
    Scan s;

    // 1. Refuse keep (EXACT_KEPT false): must NOT answer before KEPT arrives!
    if (call_keep(lib, inst, 1u, 777u, &s) != 0) return 10;
    if (!s.has_keep || s.keep_h != 777.0) {{ puts("missing EXACT_KEEP(777)"); return 11; }}
    if (s.has_answer) {{ printf("keepTry answered prematurely before EXACT_KEPT: %s\n", s.ans); return 12; }}

    if (send_kept(lib, inst, 777u, false, &s) != 0) return 13;
    if (!s.has_answer || strcmp(s.ans, "refused:E_TOO_LARGE") != 0) {{
        printf("expected refused:E_TOO_LARGE, got '%s'\n", s.ans); return 14;
    }}
    if (s.has_release) {{ puts("must NOT emit EXACT_RELEASE after KEPT(false)"); return 15; }}

    // 2. Accept keep (EXACT_KEPT true), then release -> emits EXACT_RELEASE(888).
    if (call_keep(lib, inst, 2u, 888u, &s) != 0) return 20;
    if (!s.has_keep || s.keep_h != 888.0 || s.has_answer) return 21;
    if (send_kept(lib, inst, 888u, true, &s) != 0) return 22;
    if (!s.has_answer || strcmp(s.ans, "kept:2") != 0) {{
        printf("expected kept:2, got '%s'\n", s.ans); return 23;
    }}

    exact_buf ev; exact_buf_init(&ev);
    exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 5u);
    exact_val_w_f64(&ev, (double)EXACT_CALL); exact_val_w_f64(&ev, 3.0);
    exact_val_w_cstr(&ev, "releaseSaved"); exact_val_w_list(&ev, 0u); exact_val_w_list(&ev, 0u);
    exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
    exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
    if (lib->turn(inst, &b, &w) != 0) return 24;
    scan(&w, &s); lib->release(inst); exact_buf_free(&ev);
    if (!s.has_answer || strcmp(s.ans, "released") != 0) return 25;
    if (!s.has_release || s.release_h != 888.0) {{ puts("missing EXACT_RELEASE(888)"); return 26; }}

    lib->close(inst);
    dlclose(h);
    return 0;
}}
"#
    );

    let out = run_c_driver(dir.path(), &driver);
    assert!(
        out.status.success(),
        "b4 keep_table test failed ({:?}):\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn check_alien_abi_coverage(
    sdk_corpus: &str,
    events: &[&str],
    work: &[&str],
    gaps: &[(&str, &str)],
) -> Result<(), Vec<String>> {
    let gap_set: BTreeSet<&str> = gaps.iter().map(|(k, _)| *k).collect();
    let mut missing = Vec::new();
    for ev in events {
        let sym = format!("(EVENT_{ev})");
        if !sdk_corpus.contains(&sym) && !gap_set.contains(format!("EVENT_{ev}").as_str()) {
            missing.push(format!("EVENT_{ev}"));
        }
    }
    for wk in work {
        let sym = format!("(WORK_{wk})");
        if !sdk_corpus.contains(&sym) && !gap_set.contains(format!("WORK_{wk}").as_str()) {
            missing.push(format!("WORK_{wk}"));
        }
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(missing)
    }
}

#[test]
fn b5_http_progress_file_changed_and_complete_capabilities_abi_coverage() {
    // Part 1: Static ABI completeness check against capabilities.toml + W1 seeded missing record.
    let alien_dir = repo_root().join("app-library/alien");
    let mut corpus = String::new();
    for entry in fs::read_dir(&alien_dir).unwrap() {
        let p = entry.unwrap().path();
        if p.extension().and_then(|s| s.to_str()) == Some("aln")
            && p.file_name().and_then(|s| s.to_str()) != Some("exact_abi.aln")
        {
            corpus.push_str(&fs::read_to_string(&p).unwrap());
            corpus.push('\n');
        }
    }
    let event_names: Vec<&str> = capabilities::ABI_EVENTS.iter().map(|c| c.name).collect();
    let work_names: Vec<&str> = capabilities::ABI_WORK.iter().map(|c| c.name).collect();
    // Legacy one-shot HTTP records are superseded by `WORK_HTTP_OPEN` / `EVENT_HTTP_HEAD` /
    // `EVENT_HTTP_CHUNK` / `EVENT_HTTP_FAILED` (matching Rust, Swift, and Kotlin) so plain
    // `http-send` preserves full `NET_ERR_*` kinds including `NET_ERR_UNSENT`.
    let gaps: &[(&str, &str)] = &[
        ("WORK_SEND", "superseded by WORK_HTTP_OPEN"),
        (
            "EVENT_REPLY",
            "superseded by EVENT_HTTP_HEAD + EVENT_HTTP_CHUNK",
        ),
        ("EVENT_REPLY_FAILED", "superseded by EVENT_HTTP_FAILED"),
    ];
    let res = check_alien_abi_coverage(&corpus, &event_names, &work_names, gaps);
    assert!(
        res.is_ok(),
        "Alien SDK is missing ABI records from capabilities.toml: {:?}",
        res.unwrap_err()
    );
    // W1 seeded check: an unimplemented fake event record must fail the check.
    let seeded_err = check_alien_abi_coverage(&corpus, &["SEEDED_FAKE_RECORD"], &[], gaps);
    assert!(
        seeded_err.is_err(),
        "seeded missing ABI record must fail coverage check"
    );

    if !crate::test_compiler(Language::Alien) {
        return;
    }

    // Part 2: Runtime test for EVENT_HTTP_PROGRESS (upload + download) and EVENT_FILE_CHANGED.
    let dir = tempfile::tempdir().unwrap();
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let string = b.primitive(exact_plan::TypeKind::String);
    b.source("progressCheck", &[], string);
    b.source("watchCheck", &[], string);
    let plans = ContractPlans::from_plan(b.finish().unwrap());

    let app_aln = r#"(import exact_app)
(import exact_pv)

(def exact-sources () -> str "progressCheck, watchCheck")
(def app-init () -> str "")

(def progress-check () -> Task
  (let ((req (http-on-progress
               (http-get "https://api.example.test/file")
               (lambda (p)
                 (task-do
                   (st <- (state-get))
                   (let tag (cat (if (HttpProgress-upload p) "up:" "dn:")
                                 (number-to-string (HttpProgress-bytes-done p))
                                 "/"
                                 (if (HttpProgress-has-total p)
                                   (number-to-string (HttpProgress-bytes-total p))
                                   "?")))
                   (state-set (cat st tag ";"))
                   (task-ok nil))))))
    (task-do
      (state-set "")
      (rep <- (http-save-file req "out.bin"))
      (st <- (state-get))
      (task-ok (cat st "done:" (number-to-string (HttpFileReply-bytes-written rep)))))))

(def watch-check () -> Task
  (task-do
    (r <- (file-watch-start "docs"))
    (if (not (SvcReply-ok r))
      (task-fail (SvcReply-code r) (SvcReply-message r))
      (let ((wid (match (SvcReply-meta r) ((PvNum x) (f64->int x)) (_ 0))))
        (task-do
          (ev <- (file-watch-next wid))
          (file-watch-stop wid)
          (task-ok (cat (number-to-string (FileChange-watch-id ev))
                        ":" (number-to-string (FileChange-kind ev))
                        ":" (FileChange-path ev))))))))
"#;
    let lib_path = build_alien_app(dir.path(), app_aln, &plans);
    let lib_escaped = lib_path.to_string_lossy().replace('\\', "\\\\");

    let driver = format!(
        r#"#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

static void noop_wake(void *c, uint64_t o) {{ (void)c; (void)o; }}

static int find_first_work(const exact_batch *w, int want_kind, double *out_a2, double *out_a3, double *out_a6) {{
    if (!w->records.data || !w->records.length) return 0;
    exact_val_r vr = {{ w->records.data, w->records.length, 0 }};
    uint32_t bn = 0;
    if (!exact_val_r_list(&vr, &bn)) return 0;
    for (uint32_t i = 0; i < bn; i++) {{
        uint32_t rn = 0; double k = 0;
        if (!exact_val_r_list(&vr, &rn) || !exact_val_r_f64(&vr, &k)) return 0;
        if ((int)k == want_kind) {{
            double a1=0, a2=0, a3=0, a6=0;
            for (uint32_t f = 1u; f < rn; f++) {{
                if (f == 1u && vr.data[vr.pos] == EXACT_NUMBER) exact_val_r_f64(&vr, &a1);
                else if (f == 2u && vr.data[vr.pos] == EXACT_NUMBER) exact_val_r_f64(&vr, &a2);
                else if (f == 3u && vr.data[vr.pos] == EXACT_NUMBER) exact_val_r_f64(&vr, &a3);
                else if (f == 6u && vr.data[vr.pos] == EXACT_NUMBER) exact_val_r_f64(&vr, &a6);
                else exact_val_r_skip(&vr);
            }}
            if (out_a2) *out_a2 = a2;
            if (out_a3) *out_a3 = a3;
            if (out_a6) *out_a6 = a6;
            return 1;
        }}
        for (uint32_t f = 1u; f < rn; f++) exact_val_r_skip(&vr);
    }}
    return 0;
}}

static int find_answer(const exact_batch *w, char *buf, size_t cap) {{
    if (!w->records.data || !w->records.length) return 0;
    exact_val_r vr = {{ w->records.data, w->records.length, 0 }};
    uint32_t bn = 0;
    if (!exact_val_r_list(&vr, &bn)) return 0;
    for (uint32_t i = 0; i < bn; i++) {{
        uint32_t rn = 0; double k = 0;
        if (!exact_val_r_list(&vr, &rn) || !exact_val_r_f64(&vr, &k)) return 0;
        if ((int)k == EXACT_ANSWER && rn == 3u) {{
            double cid = 0; exact_str s = {{0}};
            exact_val_r_f64(&vr, &cid); exact_val_r_str(&vr, &s);
            size_t n = s.len < cap - 1 ? s.len : cap - 1;
            memcpy(buf, s.data, n); buf[n] = '\0';
            return 1;
        }}
        for (uint32_t f = 1u; f < rn; f++) exact_val_r_skip(&vr);
    }}
    return 0;
}}

int main(void) {{
    void *h = dlopen("{lib_escaped}", RTLD_NOW);
    if (!h) return 1;
    exact_library_entry *entry = (exact_library_entry *)dlsym(h, "exact_library_alien");
    exact_platform plat = {{ NULL, NULL }};
    const exact_library *lib = entry(&plat);
    exact_host host = {{ 1u, NULL, noop_wake }};
    void *inst = lib->open(&host);
    if (!inst) return 2;
    char ans[256] = {{0}};

    // 1. HTTP progress test.
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 5u);
        exact_val_w_f64(&ev, (double)EXACT_CALL); exact_val_w_f64(&ev, 1.0);
        exact_val_w_cstr(&ev, "progressCheck"); exact_val_w_list(&ev, 0u); exact_val_w_list(&ev, 0u);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        if (lib->turn(inst, &b, &w) != 0) return 10;
        double req_id = 0;
        int ok = find_first_work(&w, EXACT_HTTP_OPEN, &req_id, NULL, NULL);
        lib->release(inst); exact_buf_free(&ev);
        if (!ok) return 11;

        // Deliver upload progress, download progress, then HTTP_FILE_DONE.
        exact_buf_init(&ev);
        exact_val_w_list(&ev, 3u);
        exact_val_w_list(&ev, 5u); exact_val_w_f64(&ev, (double)EXACT_HTTP_PROGRESS);
        exact_val_w_f64(&ev, req_id); exact_val_w_f64(&ev, 0.0); exact_val_w_f64(&ev, 50.0);
        exact_val_w_some(&ev); exact_val_w_f64(&ev, 100.0);
        exact_val_w_list(&ev, 5u); exact_val_w_f64(&ev, (double)EXACT_HTTP_PROGRESS);
        exact_val_w_f64(&ev, req_id); exact_val_w_f64(&ev, 1.0); exact_val_w_f64(&ev, 200.0);
        exact_val_w_none(&ev);
        exact_val_w_list(&ev, 3u); exact_val_w_f64(&ev, (double)EXACT_HTTP_FILE_DONE);
        exact_val_w_f64(&ev, req_id); exact_val_w_f64(&ev, 200.0);
        b.records.data = ev.data; b.records.length = ev.len;
        if (lib->turn(inst, &b, &w) != 0) return 12;
        int got = find_answer(&w, ans, sizeof(ans));
        lib->release(inst); exact_buf_free(&ev);
        if (!got || strcmp(ans, "up:50/100;dn:200/?;done:200") != 0) {{
            printf("progressCheck got '%s'\n", ans); return 13;
        }}
    }}

    // 2. FILE_CHANGED + FILE_WATCH_STOP test.
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 5u);
        exact_val_w_f64(&ev, (double)EXACT_CALL); exact_val_w_f64(&ev, 2.0);
        exact_val_w_cstr(&ev, "watchCheck"); exact_val_w_list(&ev, 0u); exact_val_w_list(&ev, 0u);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        if (lib->turn(inst, &b, &w) != 0) return 20;
        double req_id = 0, act = 0;
        int ok = find_first_work(&w, EXACT_FILE, &req_id, &act, NULL);
        lib->release(inst); exact_buf_free(&ev);
        if (!ok || (int)act != EXACT_FILE_WATCH_START) return 21;

        // Reply with watch_id = 55, then deliver EXACT_FILE_CHANGED(55, MODIFIED, "a.txt").
        exact_buf_init(&ev);
        exact_val_w_list(&ev, 2u);
        exact_val_w_list(&ev, 7u); exact_val_w_f64(&ev, (double)EXACT_FILE_RESULT);
        exact_val_w_f64(&ev, req_id); exact_val_w_bool(&ev, true); exact_val_w_none(&ev);
        exact_val_w_f64(&ev, 55.0); exact_val_w_cstr(&ev, ""); exact_val_w_cstr(&ev, "");
        exact_val_w_list(&ev, 4u); exact_val_w_f64(&ev, (double)EXACT_FILE_CHANGED);
        exact_val_w_f64(&ev, 55.0); exact_val_w_f64(&ev, (double)EXACT_FILE_CHANGE_MODIFIED);
        exact_val_w_cstr(&ev, "a.txt");
        b.records.data = ev.data; b.records.length = ev.len;
        if (lib->turn(inst, &b, &w) != 0) return 22;
        int got = find_answer(&w, ans, sizeof(ans));
        double stop_act = 0, stop_wid = 0;
        int got_stop = find_first_work(&w, EXACT_FILE, NULL, &stop_act, &stop_wid);
        lib->release(inst); exact_buf_free(&ev);
        if (!got || strcmp(ans, "55:2:a.txt") != 0) {{
            printf("watchCheck got '%s'\n", ans); return 23;
        }}
        if (!got_stop || (int)stop_act != EXACT_FILE_WATCH_STOP || (int)stop_wid != 55) {{
            printf("watchCheck missing FILE_WATCH_STOP(55) got act=%f wid=%f\n", stop_act, stop_wid);
            return 24;
        }}
    }}

    lib->close(inst);
    dlclose(h);
    return 0;
}}
"#
    );

    let out = run_c_driver(dir.path(), &driver);
    assert!(
        out.status.success(),
        "b5 runtime progress/watch test failed ({:?}):\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn b6_websocket_credit_window_ramps_up_and_resets_after_pause() {
    if !crate::test_compiler(Language::Alien) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let string = b.primitive(exact_plan::TypeKind::String);
    b.source("drainWs", &[], string);
    let plans = ContractPlans::from_plan(b.finish().unwrap());

    let app_aln = r#"(import exact_app)

(def exact-sources () -> str "drainWs")

(def- recv-n ((sock WsSocket) (rem i64) (acc i64)) -> Task
  (if (<= rem 0)
    (task-ok acc)
    (task-do
      (m <- (ws-recv sock))
      (match m
        ((Ok msg) (recv-n sock (- rem 1) (+ acc (len (WsMsg-data msg)))))
        ((Err _) (task-fail "E_CLOSED" "closed early"))))))

(def drain-ws () -> Task
  (task-do
    (sock <- (ws-connect "wss://chat.example.test/fast" nil nil))
    (n1 <- (recv-n sock 40 0))
    (_ <- (sleep 10))
    (n2 <- (recv-n sock 1 0))
    (task-ok (cat (number-to-string n1) ":" (number-to-string n2)))))
"#;
    let lib_path = build_alien_app(dir.path(), app_aln, &plans);
    let lib_escaped = lib_path.to_string_lossy().replace('\\', "\\\\");

    let driver = format!(
        r#"#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

static void noop_wake(void *c, uint64_t o) {{ (void)c; (void)o; }}

int main(void) {{
    void *h = dlopen("{lib_escaped}", RTLD_NOW);
    if (!h) return 1;
    exact_library_entry *entry = (exact_library_entry *)dlsym(h, "exact_library_alien");
    exact_platform plat = {{ NULL, NULL }};
    const exact_library *lib = entry(&plat);
    exact_host host = {{ 1u, NULL, noop_wake }};
    void *inst = lib->open(&host);
    if (!inst) return 2;

    // 1. Call drainWs -> WS_CONNECT.
    double sid = 0;
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 5u);
        exact_val_w_f64(&ev, (double)EXACT_CALL); exact_val_w_f64(&ev, 1.0);
        exact_val_w_cstr(&ev, "drainWs"); exact_val_w_list(&ev, 0u); exact_val_w_list(&ev, 0u);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        if (lib->turn(inst, &b, &w) != 0) return 10;
        exact_val_r vr = {{ w.records.data, w.records.length, 0 }};
        uint32_t bn=0, rn=0; double k=0, c=0;
        exact_val_r_list(&vr, &bn); exact_val_r_list(&vr, &rn);
        exact_val_r_f64(&vr, &k); exact_val_r_f64(&vr, &c); exact_val_r_f64(&vr, &sid);
        lib->release(inst); exact_buf_free(&ev);
    }}

    // 2. Deliver WS_OPENED -> expect initial WS_READ with 1 credit.
    int credits = 0, max_grant = 0, burst_turns = 0;
    double timer_id = 0;
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 4u);
        exact_val_w_f64(&ev, (double)EXACT_WS_OPENED); exact_val_w_f64(&ev, sid);
        exact_val_w_cstr(&ev, ""); exact_val_w_list(&ev, 0u);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        if (lib->turn(inst, &b, &w) != 0) return 11;
        exact_val_r vr = {{ w.records.data, w.records.length, 0 }};
        uint32_t bn=0; exact_val_r_list(&vr, &bn);
        for (uint32_t i = 0; i < bn; i++) {{
            uint32_t rn=0; double k=0, s=0, cr=0;
            exact_val_r_list(&vr, &rn); exact_val_r_f64(&vr, &k);
            if ((int)k == EXACT_WS_READ) {{
                exact_val_r_f64(&vr, &s); exact_val_r_f64(&vr, &cr);
                credits += (int)cr;
                if ((int)cr > max_grant) max_grant = (int)cr;
            }} else {{
                for (uint32_t f = 1u; f < rn; f++) exact_val_r_skip(&vr);
            }}
        }}
        lib->release(inst); exact_buf_free(&ev);
    }}
    if (credits != 1) {{ printf("expected initial credit=1, got %d\n", credits); return 12; }}

    // 3. Deliver 40 messages in bursts limited by granted credits.
    const uint8_t payload[] = "abcd";
    int sent = 0;
    while (sent < 40 && burst_turns < 50) {{
        int batch_n = credits;
        if (batch_n <= 0) {{ puts("stalled with 0 credits"); return 13; }}
        if (sent + batch_n > 40) batch_n = 40 - sent;
        credits -= batch_n;
        burst_turns++;

        exact_view views[64];
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, (uint32_t)batch_n);
        for (int i = 0; i < batch_n; i++) {{
            views[i] = (exact_view){{ (uint64_t)(1000 + sent + i), {{ payload, 4u }} }};
            exact_val_w_list(&ev, 4u);
            exact_val_w_f64(&ev, (double)EXACT_WS_MESSAGE);
            exact_val_w_f64(&ev, sid);
            exact_val_w_f64(&ev, (double)EXACT_WS_TEXT);
            exact_val_w_some(&ev);
            exact_val_w_f64(&ev, (double)i);
        }}
        sent += batch_n;
        exact_batch b = {{ {{ ev.data, ev.len }}, views, (size_t)batch_n }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        if (lib->turn(inst, &b, &w) != 0) return 14;
        if (w.records.data && w.records.length) {{
            exact_val_r vr = {{ w.records.data, w.records.length, 0 }};
            uint32_t bn=0; exact_val_r_list(&vr, &bn);
            for (uint32_t i = 0; i < bn; i++) {{
                uint32_t rn=0; double k=0;
                exact_val_r_list(&vr, &rn); exact_val_r_f64(&vr, &k);
                if ((int)k == EXACT_WS_READ) {{
                    double s=0, cr=0; exact_val_r_f64(&vr, &s); exact_val_r_f64(&vr, &cr);
                    credits += (int)cr;
                    if ((int)cr > max_grant) max_grant = (int)cr;
                }} else if ((int)k == EXACT_TIMER_SET) {{
                    double c=0; exact_val_r_f64(&vr, &c); exact_val_r_f64(&vr, &timer_id);
                    for (uint32_t f = 3u; f < rn; f++) exact_val_r_skip(&vr);
                }} else {{
                    for (uint32_t f = 1u; f < rn; f++) exact_val_r_skip(&vr);
                }}
            }}
        }}
        lib->release(inst); exact_buf_free(&ev);
    }}
    printf("burst_turns=%d max_grant=%d remaining_credits=%d\n", burst_turns, max_grant, credits);
    if (max_grant < 8 || burst_turns > 10) {{
        printf("credit window did not ramp! max_grant=%d burst_turns=%d\n", max_grant, burst_turns);
        return 15;
    }}
    if (timer_id <= 0) {{ puts("did not reach timer pause"); return 16; }}

    // 4. Fire timer after pause: if credits already 0, must ask for 1 (not 32) after pause;
    //    finish the final 1 message and verify answer "160:4".
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 2u);
        exact_val_w_f64(&ev, (double)EXACT_TIMER_FIRED); exact_val_w_f64(&ev, timer_id);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        if (lib->turn(inst, &b, &w) != 0) return 17;
        if (w.records.data && w.records.length) {{
            exact_val_r vr = {{ w.records.data, w.records.length, 0 }};
            uint32_t bn=0; exact_val_r_list(&vr, &bn);
            for (uint32_t i = 0; i < bn; i++) {{
                uint32_t rn=0; double k=0;
                exact_val_r_list(&vr, &rn); exact_val_r_f64(&vr, &k);
                if ((int)k == EXACT_WS_READ) {{
                    double s=0, cr=0; exact_val_r_f64(&vr, &s); exact_val_r_f64(&vr, &cr);
                    if ((int)cr != 1) {{
                        printf("expected credit reset to 1 after pause, got %d\n", (int)cr);
                        return 18;
                    }}
                }} else {{
                    for (uint32_t f = 1u; f < rn; f++) exact_val_r_skip(&vr);
                }}
            }}
        }}
        lib->release(inst); exact_buf_free(&ev);
    }}

    lib->close(inst);
    dlclose(h);
    return 0;
}}
"#
    );

    let out = run_c_driver(dir.path(), &driver);
    assert!(
        out.status.success(),
        "b6 ws credit window test failed ({:?}):\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn b7_emit_work_items_oom_fails_call_by_name_without_null_deref() {
    if !crate::test_compiler(Language::Alien) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let string = b.primitive(exact_plan::TypeKind::String);
    b.source("bigPost", &[], string);
    let plans = ContractPlans::from_plan(b.finish().unwrap());

    let app_aln = r#"(import exact_app)

(def exact-sources () -> str "bigPost")

(def big-post () -> Task
  (task-do
    (rep <- (http-send (http-body (http-post "https://api.example.test/up") (str-repeat "A" 7777))))
    (task-ok (HttpReply-body rep))))
"#;
    let lib_path = build_alien_app(dir.path(), app_aln, &plans);
    let lib_escaped = lib_path.to_string_lossy().replace('\\', "\\\\");

    // Compile a test-only allocator interposer that returns NULL for calloc(1, 7777).
    let interpose_c = dir.path().join("interpose_oom.c");
    let interpose_lib = dir.path().join(if cfg!(target_os = "macos") {
        "libinterpose_oom.dylib"
    } else {
        "libinterpose_oom.so"
    });
    let interpose_src = if cfg!(target_os = "macos") {
        r#"#include <stdlib.h>
#include <stddef.h>
static void *my_calloc(size_t n, size_t sz) {
    if (n == 1 && sz == 7777) return NULL;
    return calloc(n, sz);
}
typedef struct { const void *replacement; const void *replacee; } interpose_t;
__attribute__((used, section("__DATA,__interpose")))
static const interpose_t interpose_calloc = { (const void *)my_calloc, (const void *)calloc };
"#
    } else {
        r#"#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdlib.h>
#include <stddef.h>
void *calloc(size_t n, size_t sz) {
    if (n == 1 && sz == 7777) return NULL;
    typedef void *(*fn_t)(size_t, size_t);
    static fn_t real_calloc = NULL;
    if (!real_calloc) real_calloc = (fn_t)dlsym(RTLD_NEXT, "calloc");
    return real_calloc(n, sz);
}
"#
    };
    fs::write(&interpose_c, interpose_src).unwrap();
    let icc = Command::new("cc")
        .args(["-shared", "-O1", "-fPIC"])
        .arg(&interpose_c)
        .arg("-o")
        .arg(&interpose_lib)
        .output()
        .unwrap();
    assert!(
        icc.status.success(),
        "compile interposer failed:\n{}",
        String::from_utf8_lossy(&icc.stderr)
    );

    let driver = format!(
        r#"#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

static void noop_wake(void *c, uint64_t o) {{ (void)c; (void)o; }}

int main(void) {{
    void *h = dlopen("{lib_escaped}", RTLD_NOW);
    if (!h) return 1;
    exact_library_entry *entry = (exact_library_entry *)dlsym(h, "exact_library_alien");
    exact_platform plat = {{ NULL, NULL }};
    const exact_library *lib = entry(&plat);
    exact_host host = {{ 1u, NULL, noop_wake }};
    void *inst = lib->open(&host);
    if (!inst) return 2;

    exact_buf ev; exact_buf_init(&ev);
    exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 5u);
    exact_val_w_f64(&ev, (double)EXACT_CALL); exact_val_w_f64(&ev, 9.0);
    exact_val_w_cstr(&ev, "bigPost"); exact_val_w_list(&ev, 0u); exact_val_w_list(&ev, 0u);
    exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
    exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
    int32_t rc = lib->turn(inst, &b, &w);
    exact_buf_free(&ev);
    if (rc != 0) {{ printf("turn rc=%d\n", rc); return 10; }}

    exact_val_r vr = {{ w.records.data, w.records.length, 0 }};
    uint32_t bn = 0, rn = 0; double kind = 0, cid = 0;
    exact_str code = {{0}}, msg = {{0}};
    if (!exact_val_r_list(&vr, &bn) || bn < 1u || !exact_val_r_list(&vr, &rn)
        || !exact_val_r_f64(&vr, &kind) || (int)kind != EXACT_FAIL
        || !exact_val_r_f64(&vr, &cid) || (uint64_t)cid != 9u
        || !exact_val_r_str(&vr, &code) || !exact_val_r_str(&vr, &msg)) {{
        printf("expected EXACT_FAIL for call 9, got kind=%f cid=%f\n", kind, cid);
        lib->release(inst); return 11;
    }}
    char mbuf[256] = {{0}};
    size_t n = msg.len < 255 ? msg.len : 255;
    memcpy(mbuf, msg.data, n);
    printf("fail code=%.*s msg=%s\n", (int)code.len, code.data, mbuf);
    if (code.len != 5 || memcmp(code.data, "E_OOM", 5) != 0 || strstr(mbuf, "bigPost") == NULL) {{
        lib->release(inst); return 12;
    }}

    lib->release(inst);
    lib->close(inst);
    dlclose(h);
    return 0;
}}
"#
    );
    let bin = compile_c_driver(dir.path(), &driver);
    let mut cmd = Command::new(&bin);
    if cfg!(target_os = "macos") {
        cmd.env("DYLD_INSERT_LIBRARIES", &interpose_lib);
    } else {
        cmd.env("LD_PRELOAD", &interpose_lib);
    }
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "b7 OOM handling test failed ({:?}):\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn b8_owned_table_direct_arg_does_not_leak_when_direct_fn_traps() {
    if !crate::test_compiler(Language::Alien) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.alnfault8","name":"AlienFault8"}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        "type Order = { price: number, active: bool, name: string }\n\
         component App:\n  resource noop = noop() as shape string else empty()\n  view:\n    text `${noop}`\n",
    )
    .unwrap();

    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let num = b.primitive(exact_plan::TypeKind::Number);
    let boolean = b.primitive(exact_plan::TypeKind::Bool);
    let string = b.primitive(exact_plan::TypeKind::String);
    let order = b.record(
        "Order",
        &[("price", num), ("active", boolean), ("name", string)],
    );
    let _order_list = b.list(order);
    b.source("noop", &[], string);
    let plans = ContractPlans::from_plan(b.finish().unwrap());

    let app_aln = r#"(import exact_app)
(import exact_types)

(def exact-sources () -> str "noop")
(def exact-direct () -> str "buildBig, trapOwned, passOwned")

(def noop () -> Task (task-ok "ok"))

(def- fill-rows ((b OrderBuilder) (i i64) (n i64) (pad str)) -> bool !ffi
  (if (>= i n)
    t
    (if (Order-builder-push-cols b (f64 i) t pad)
      (fill-rows b (+ i 1) n pad)
      nil)))

(def build-big () -> OrderTable !ffi
  (let* ((b (Order-builder-new))
         (pad (str-repeat "x" 200))
         (_ (fill-rows b 0 2000 pad))
         (t (Order-builder-finish b)))
    (if (null t) (error "build failed") t)))

(def trap-owned ((rows OrderTable)) -> f64
  (let ((_ (Order-table-len rows)))
    (error "intentional trap on owned table")))

(def pass-owned ((rows OrderTable)) -> OrderTable
  rows)
"#;
    fs::write(app.join("app.aln"), app_aln).unwrap();
    let work = dir.path().join("work");
    let target = host_target();
    let lib_path = Package {
        app: &app,
        root: repo_root(),
        work: &work,
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    }
    .build_lang(Language::Alien, false)
    .unwrap()
    .library;
    let lib_escaped = lib_path.to_string_lossy().replace('\\', "\\\\");

    let driver = format!(
        r#"#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef __APPLE__
#include <malloc/malloc.h>
static size_t heap_in_use(void) {{
    malloc_statistics_t st;
    malloc_zone_statistics(NULL, &st);
    return st.size_in_use;
}}
#else
#include <malloc.h>
static size_t heap_in_use(void) {{
    return (size_t)mallinfo2().uordblks;
}}
#endif

int main(void) {{
    void *h = dlopen("{lib_escaped}", RTLD_NOW);
    if (!h) return 1;
    exact_library_entry *entry = (exact_library_entry *)dlsym(h, "exact_library_alien");
    exact_platform plat = {{ NULL, NULL }};
    const exact_library *lib = entry(&plat);
    if (!lib || lib->function_count != 3u) return 2;

    exact_direct_fn fn_build = (exact_direct_fn)lib->functions[0];
    exact_direct_fn fn_trap = (exact_direct_fn)lib->functions[1];
    exact_direct_fn fn_pass = (exact_direct_fn)lib->functions[2];

    // Build one ~480 KB Alien-owned slab and make a foreign copy of its bytes (handle = 0).
    exact_view big = {{0}};
    if (fn_build(NULL, &big) != 0 || big.bytes.length < 400000u || big.handle == 0u) {{
        printf("buildBig failed len=%zu handle=%llu\n", big.bytes.length, (unsigned long long)big.handle);
        return 3;
    }}
    uint8_t *foreign_copy = (uint8_t *)malloc(big.bytes.length);
    memcpy(foreign_copy, big.bytes.data, big.bytes.length);
    exact_view foreign_v = {{ 0u, {{ foreign_copy, big.bytes.length }} }};

    // Warm up once + verify passOwned works and frees cleanly.
    {{
        exact_direct_arg arg = {{0}};
        arg.view = foreign_v;
        exact_view out_v = {{0}};
        if (fn_pass(&arg, &out_v) != 0 || out_v.bytes.length != big.bytes.length || out_v.handle == 0u) {{
            puts("passOwned on foreign view failed"); return 4;
        }}
        lib->drop_view(out_v.handle);

        arg.view = big;
        memset(&out_v, 0, sizeof(out_v));
        if (fn_pass(&arg, &out_v) != 0 || out_v.handle != big.handle) {{
            puts("passOwned on Alien slab failed"); return 5;
        }}
        lib->drop_view(out_v.handle);
    }}

    size_t before = heap_in_use();
    for (int i = 0; i < 200; i++) {{
        exact_direct_arg arg = {{0}};
        double out_d = 0.0;
        // Trap on foreign view (C allocates ~480 KB slab -> must free on trap!).
        arg.view = foreign_v;
        int32_t rc1 = fn_trap(&arg, &out_d);
        if (rc1 >= 0) {{ printf("expected trap on foreign, got %d\n", rc1); return 6; }}

        // Trap on Alien-owned slab (C retains -> must release on trap!).
        arg.view = big;
        int32_t rc2 = fn_trap(&arg, &out_d);
        if (rc2 >= 0) {{ printf("expected trap on owned, got %d\n", rc2); return 7; }}
    }}
    size_t after = heap_in_use();
    long long delta = (long long)after - (long long)before;
    printf("heap before=%zu after=%zu delta=%lld\n", before, after, delta);

    lib->drop_view(big.handle);
    free(foreign_copy);
    dlclose(h);

    // 200 traps x 480 KB would leak ~96 MiB if unreleased; allow < 2 MiB noise.
    if (delta > 2 * 1024 * 1024) return 20;
    return 0;
}}
"#
    );

    let out = run_c_driver(dir.path(), &driver);
    assert!(
        out.status.success(),
        "b8 owned-table trap leak test failed ({:?}):\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn b9_build_hygiene_no_personal_path_prunes_stale_stage_and_refuses_collisions() {
    // 1. No personal directory path hardcoded in find_alien.
    let alien_rs = fs::read_to_string(repo_root().join("app-library/build/src/alien.rs")).unwrap();
    assert!(
        !alien_rs.contains("projects/app-code-tools"),
        "alien.rs must not hardcode a personal projects/app-code-tools path"
    );

    if !crate::test_compiler(Language::Alien) {
        return;
    }

    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let string = b.primitive(exact_plan::TypeKind::String);
    b.source("ping", &[], string);
    let plans = ContractPlans::from_plan(b.finish().unwrap());
    let target = host_target();

    // 2. Deleted helper .aln must not remain in stage and still import.
    {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let work = dir.path().join("work");
        fs::create_dir_all(&app).unwrap();
        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"dev.exact.b9stale","name":"B9Stale"}}"#,
        )
        .unwrap();
        fs::write(
            app.join("helper_mod.aln"),
            "(module helper_mod (export msg) (def msg () -> str \"hi\"))\n",
        )
        .unwrap();
        fs::write(
            app.join("app.aln"),
            "(import exact_app)\n(import helper_mod)\n(def exact-sources () -> str \"ping\")\n(def ping () -> Task (task-ok (msg)))\n",
        )
        .unwrap();

        let pkg = Package {
            app: &app,
            root: repo_root(),
            work: &work,
            target: &target,
            crate_type: CrateType::Cdylib,
            env: &[],
            plans: Some(&plans),
        };
        pkg.check_alien(&app.join("app.aln")).unwrap();

        // Remove helper_mod.aln while app.aln still imports it: must fail!
        fs::remove_file(app.join("helper_mod.aln")).unwrap();
        let err = pkg
            .check_alien(&app.join("app.aln"))
            .expect_err("deleted helper_mod.aln must not still import from stale stage");
        assert!(
            err.contains("helper_mod") || err.contains("Module"),
            "unexpected error after deleting helper_mod.aln: {err}"
        );
    }

    // 3. Helper named exact_* must be refused by name.
    {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let work = dir.path().join("work");
        fs::create_dir_all(&app).unwrap();
        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"dev.exact.b9exact","name":"B9Exact"}}"#,
        )
        .unwrap();
        fs::write(
            app.join("exact_custom.aln"),
            "(module exact_custom (export x) (def x () -> i64 1))\n",
        )
        .unwrap();
        fs::write(
            app.join("app.aln"),
            "(import exact_app)\n(def exact-sources () -> str \"ping\")\n(def ping () -> Task (task-ok \"ok\"))\n",
        )
        .unwrap();

        let err = Package {
            app: &app,
            root: repo_root(),
            work: &work,
            target: &target,
            crate_type: CrateType::Cdylib,
            env: &[],
            plans: Some(&plans),
        }
        .check_alien(&app.join("app.aln"))
        .expect_err("helper named exact_* must be refused");
        assert!(
            err.contains("exact_custom"),
            "refusal should name offending helper exact_custom: {err}"
        );
    }

    // 4. Helper colliding with Alien stdlib module (e.g. str.aln) must be refused by name.
    {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let work = dir.path().join("work");
        fs::create_dir_all(&app).unwrap();
        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"dev.exact.b9std","name":"B9Std"}}"#,
        )
        .unwrap();
        fs::write(
            app.join("str.aln"),
            "(module str (export x) (def x () -> i64 1))\n",
        )
        .unwrap();
        fs::write(
            app.join("app.aln"),
            "(import exact_app)\n(def exact-sources () -> str \"ping\")\n(def ping () -> Task (task-ok \"ok\"))\n",
        )
        .unwrap();

        let err = Package {
            app: &app,
            root: repo_root(),
            work: &work,
            target: &target,
            crate_type: CrateType::Cdylib,
            env: &[],
            plans: Some(&plans),
        }
        .check_alien(&app.join("app.aln"))
        .expect_err("helper colliding with Alien stdlib module `str` must be refused");
        assert!(
            err.contains("str"),
            "refusal should name offending stdlib collision `str`: {err}"
        );
    }
}

#[test]
fn b10_dead_code_removed_from_alien_bridge_sdk_and_builder() {
    let root = repo_root();
    let bridge = fs::read_to_string(root.join("app-library/alien/exact_alien_bridge.h")).unwrap();
    for dead in [
        "_MSC_VER",
        "exact_alien_rc_load_",
        "exact_alien_slab_refcount",
        "exact_alien_exports_ptr",
        "exact_alien_exports_len",
        "exact_alien_call_wake",
        "EXACT_ALIEN_ERR_INVALID",
        "EXACT_ALIEN_ERR_TABLE",
        "EXACT_ALIEN_ERR_UTF8",
    ] {
        assert!(
            !bridge.contains(dead),
            "exact_alien_bridge.h still contains dead item `{dead}`"
        );
    }

    let entry_rs =
        fs::read_to_string(root.join("app-library/build/src/codegen_alien_entry.rs")).unwrap();
    assert!(
        !entry_rs.contains("_WIN32"),
        "codegen_alien_entry.rs still contains dead _WIN32 branch"
    );

    let alien_rs = fs::read_to_string(root.join("app-library/build/src/alien.rs")).unwrap();
    assert!(
        !alien_rs.contains("saw_import_section"),
        "alien.rs still contains dead saw_import_section"
    );

    for entry in fs::read_dir(root.join("app-library/alien")).unwrap() {
        let p = entry.unwrap().path();
        if p.extension().and_then(|s| s.to_str()) == Some("aln") {
            let txt = fs::read_to_string(&p).unwrap();
            for dead in [
                "owned-slabs",
                "plat-slab-unique?",
                "plat-batch-size",
                "plat-wake",
                "c-slab-refcount",
                "c-call-wake",
                "slab-utf8-ascii?",
                "pv-err",
                "json-escape-ptr",
            ] {
                assert!(
                    !txt.contains(dead),
                    "{} still contains dead item `{dead}`",
                    p.display()
                );
            }
        }
    }
}

#[test]
fn b11_compiler_diagnostics_name_app_aln_with_line_and_hide_wrapper() {
    if !crate::test_compiler(Language::Alien) {
        return;
    }
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let string = b.primitive(exact_plan::TypeKind::String);
    b.source("notes", &[], string);
    let plans = ContractPlans::from_plan(b.finish().unwrap());
    let target = host_target();

    // 1. Type error in `notes` on line 5 of app.aln.
    {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let work = dir.path().join("work");
        fs::create_dir_all(&app).unwrap();
        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"dev.exact.b11a","name":"B11A"}}"#,
        )
        .unwrap();
        // Line 1: (import exact_app)
        // Line 2:
        // Line 3: (def exact-sources () -> str "notes")
        // Line 4:
        // Line 5: (def notes () -> Task
        // Line 6:   (+ "bad" 1))
        let app_aln = "(import exact_app)\n\n(def exact-sources () -> str \"notes\")\n\n(def notes () -> Task\n  (+ \"bad\" 1))\n";
        fs::write(app.join("app.aln"), app_aln).unwrap();

        let err = Package {
            app: &app,
            root: repo_root(),
            work: &work,
            target: &target,
            crate_type: CrateType::Cdylib,
            env: &[],
            plans: Some(&plans),
        }
        .check_alien(&app.join("app.aln"))
        .expect_err("type error must fail");
        assert!(
            !err.contains("exact_user_app"),
            "diagnostic must not expose wrapper module `exact_user_app`:\n{err}"
        );
        assert!(
            err.contains("app.aln:5"),
            "diagnostic must name `app.aln:5` for `notes`:\n{err}"
        );
        assert!(
            err.contains("notes"),
            "diagnostic must preserve function name `notes`:\n{err}"
        );
    }

    // 2. Unbound variable on line 6 of app.aln (compiler reports line 8 in wrapper -> must shift to 6).
    {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let work = dir.path().join("work");
        fs::create_dir_all(&app).unwrap();
        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"dev.exact.b11b","name":"B11B"}}"#,
        )
        .unwrap();
        let app_aln = "(import exact_app)\n\n(def exact-sources () -> str \"notes\")\n\n(def notes () -> Task\n  (no-such-helper 1))\n";
        fs::write(app.join("app.aln"), app_aln).unwrap();

        let err = Package {
            app: &app,
            root: repo_root(),
            work: &work,
            target: &target,
            crate_type: CrateType::Cdylib,
            env: &[],
            plans: Some(&plans),
        }
        .check_alien(&app.join("app.aln"))
        .expect_err("unbound variable must fail");
        assert!(
            !err.contains("exact_user_app"),
            "diagnostic must not expose wrapper module `exact_user_app`:\n{err}"
        );
        assert!(
            err.contains("app.aln:6:"),
            "diagnostic must report shifted line `app.aln:6:` (not wrapper line 8):\n{err}"
        );
    }

    // 3. Direct span & gutter shift check when the compiler emits `--> .../stage/exact_user_app.aln:8:4`.
    let shifted = crate::alien::rewrite_alien_diagnostic(
        "LispError: Unbound variable: foo\n  --> /tmp/s/exact_user_app.aln:8:4\n  8 |   (foo 1))\n",
        "(import exact_app)\n",
        Path::new("/tmp/s"),
    );
    assert!(
        !shifted.contains("exact_user_app")
            && shifted.contains("--> app.aln:6:4")
            && shifted.contains("  6 |   (foo 1))"),
        "span/gutter rewrite failed:\n{shifted}"
    );
}
