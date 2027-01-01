//! TDD regression tests for LLP 1279 Step 6c third-pass Alien repairs (Items 2-6).
//! Each test is seen to fail before its fix is applied (W1).

use crate::{codegen::ContractPlans, host_target, CrateType, Language, Package};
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

fn run_c_driver(dir: &Path, driver_src: &str) -> std::process::Output {
    let root = repo_root();
    let driver_c = dir.join("driver.c");
    let driver_bin = dir.join("driver");
    fs::write(&driver_c, driver_src).unwrap();
    let cc = Command::new("cc")
        .args(["-std=c11", "-O2"])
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
    Command::new(&driver_bin).output().unwrap()
}

fn build_alien_app(dir: &Path, app_aln: &str, plans: &ContractPlans, release: bool) -> PathBuf {
    let app = dir.join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.alnpass3","name":"AlienPass3"}}"#,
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
    .build_lang(Language::Alien, release)
    .unwrap()
    .library
}

#[test]
fn item4_waiting_message_queue_scales_linearly_to_100k() {
    if !crate::test_compiler(Language::Alien) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let num = b.primitive(exact_plan::TypeKind::Number);
    let string = b.primitive(exact_plan::TypeKind::String);
    b.source("openSock", &[], string);
    b.source("drainN", &[num], string);
    let plans = ContractPlans::from_plan(b.finish().unwrap());

    let app_aln = r#"(import exact_app)

(def exact-sources () -> str "openSock, drainN")

(def open-sock () -> Task
  (task-do
    (sock <- (ws-connect "wss://chat.example.test/q" nil nil))
    (state-set sock)
    (task-ok "opened")))

(def- drain-loop ((sock WsSocket) (i i64) (n i64) (bad i64)) -> Task
  (if (>= i n)
    (task-ok (if (= bad 0) (cat "ok:" (number-to-string n)) (cat "bad:" (number-to-string bad))))
    (task-do
      (m <- (ws-recv sock))
      (match m
        ((Err _) (task-fail "E_CLOSED" "closed early"))
        ((Ok msg)
         (let ((ok (equal (WsMsg-data msg) (number-to-string i))))
           (drain-loop sock (+ i 1) n (if ok bad (+ bad 1)))))))))

(def drain-n ((nf f64)) -> Task
  (task-do
    (sock <- (state-get))
    (drain-loop sock 0 (f64->int nf) 0)))
"#;
    let lib_path = build_alien_app(dir.path(), app_aln, &plans, true);
    let lib_escaped = lib_path.to_string_lossy().replace('\\', "\\\\");

    let driver = format!(
        r#"#define _GNU_SOURCE // clock_gettime, which strict C hides
#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static void noop_wake(void *c, uint64_t o) {{ (void)c; (void)o; }}

static uint64_t now_ns(void) {{
    struct timespec ts;
    clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &ts);
    return (uint64_t)ts.tv_sec * 1000000000ULL + (uint64_t)ts.tv_nsec;
}}

static double find_ws_connect_sid(const exact_batch *w) {{
    exact_val_r r = {{ w->records.data, w->records.length, 0 }};
    uint32_t bn = 0;
    if (!exact_val_r_list(&r, &bn)) return 0;
    for (uint32_t i = 0; i < bn; i++) {{
        uint32_t rn = 0; double k = 0, cid = 0, sid = 0;
        if (!exact_val_r_list(&r, &rn) || !exact_val_r_f64(&r, &k)) return 0;
        if ((int)k == EXACT_WS_CONNECT && rn >= 3u) {{
            exact_val_r_f64(&r, &cid);
            exact_val_r_f64(&r, &sid);
            return sid;
        }}
        for (uint32_t f = 1u; f < rn; f++) exact_val_r_skip(&r);
    }}
    return 0;
}}

static int find_answer(const exact_batch *w, char *buf, size_t cap) {{
    if (!w->records.data || !w->records.length) return 0;
    exact_val_r r = {{ w->records.data, w->records.length, 0 }};
    uint32_t bn = 0;
    if (!exact_val_r_list(&r, &bn)) return 0;
    for (uint32_t i = 0; i < bn; i++) {{
        uint32_t rn = 0; double k = 0;
        if (!exact_val_r_list(&r, &rn) || !exact_val_r_f64(&r, &k)) return 0;
        if ((int)k == EXACT_ANSWER && rn == 3u) {{
            double cid = 0; exact_str s = {{0}};
            exact_val_r_f64(&r, &cid); exact_val_r_str(&r, &s);
            size_t n = s.len < cap - 1 ? s.len : cap - 1;
            memcpy(buf, s.data, n); buf[n] = '\0';
            return 1;
        }}
        for (uint32_t f = 1u; f < rn; f++) exact_val_r_skip(&r);
    }}
    return 0;
}}

static double bench_queue(const exact_library *lib, void *inst, double sid, int n, uint64_t *cid) {{
    const int chunk = 500;
    char **payloads = (char **)malloc((size_t)n * sizeof(char *));
    size_t *lens = (size_t *)malloc((size_t)n * sizeof(size_t));
    for (int i = 0; i < n; i++) {{
        payloads[i] = (char *)malloc(16);
        lens[i] = (size_t)snprintf(payloads[i], 16, "%d", i);
    }}

    uint64_t t0 = now_ns();
    for (int off = 0; off < n; off += chunk) {{
        int take = (n - off < chunk) ? (n - off) : chunk;
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, (uint32_t)take);
        exact_view *views = (exact_view *)malloc((size_t)take * sizeof(exact_view));
        for (int j = 0; j < take; j++) {{
            int idx = off + j;
            views[j].handle = (uint64_t)(idx + 1);
            views[j].bytes.data = (const uint8_t *)payloads[idx];
            views[j].bytes.length = lens[idx];
            exact_val_w_list(&ev, 4u);
            exact_val_w_f64(&ev, (double)EXACT_WS_MESSAGE);
            exact_val_w_f64(&ev, sid);
            exact_val_w_f64(&ev, (double)EXACT_WS_TEXT);
            exact_val_w_some(&ev);
            exact_val_w_f64(&ev, (double)j);
        }}
        exact_batch b = {{ {{ ev.data, ev.len }}, views, (size_t)take }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        if (lib->turn(inst, &b, &w) != 0) {{ fprintf(stderr, "enqueue turn failed\n"); exit(20); }}
        lib->release(inst);
        free(views);
        exact_buf_free(&ev);
    }}

    exact_buf ev; exact_buf_init(&ev);
    exact_val_w_list(&ev, 1u);
    exact_val_w_list(&ev, 5u);
    exact_val_w_f64(&ev, (double)EXACT_CALL);
    exact_val_w_f64(&ev, (double)(*cid)++);
    exact_val_w_cstr(&ev, "drainN");
    exact_val_w_list(&ev, 1u);
    exact_val_w_f64(&ev, (double)n);
    exact_val_w_list(&ev, 0u);
    exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
    exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
    if (lib->turn(inst, &b, &w) != 0) {{ fprintf(stderr, "drain turn failed\n"); exit(21); }}
    char ans[64] = {{0}};
    int got = find_answer(&w, ans, sizeof(ans));
    lib->release(inst);
    exact_buf_free(&ev);
    uint64_t t1 = now_ns();

    for (int i = 0; i < n; i++) free(payloads[i]);
    free(payloads);
    free(lens);

    char want[64];
    snprintf(want, sizeof(want), "ok:%d", n);
    if (!got || strcmp(ans, want) != 0) {{
        fprintf(stderr, "drain(%d) expected '%s', got '%s'\n", n, want, ans);
        exit(22);
    }}
    return (double)(t1 - t0) / 1e6;
}}

int main(void) {{
    void *h = dlopen("{lib_escaped}", RTLD_NOW | RTLD_NODELETE);
    if (!h) {{ fprintf(stderr, "dlopen: %s\n", dlerror()); return 1; }}
    exact_library_entry *entry = (exact_library_entry *)dlsym(h, "exact_library_alien");
    exact_platform plat = {{ NULL, NULL }};
    const exact_library *lib = entry(&plat);
    exact_host host = {{ 1u, NULL, noop_wake }};
    void *inst = lib->open(&host);
    if (!inst) return 2;

    uint64_t cid = 1;
    exact_buf ev; exact_buf_init(&ev);
    exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 5u);
    exact_val_w_f64(&ev, (double)EXACT_CALL); exact_val_w_f64(&ev, (double)cid++);
    exact_val_w_cstr(&ev, "openSock"); exact_val_w_list(&ev, 0u); exact_val_w_list(&ev, 0u);
    exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
    exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
    if (lib->turn(inst, &b, &w) != 0) return 3;
    double sid = find_ws_connect_sid(&w);
    lib->release(inst); exact_buf_free(&ev);
    if (sid <= 0) return 4;

    exact_buf_init(&ev);
    exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 4u);
    exact_val_w_f64(&ev, (double)EXACT_WS_OPENED); exact_val_w_f64(&ev, sid);
    exact_val_w_cstr(&ev, ""); exact_val_w_list(&ev, 0u);
    b.records.data = ev.data; b.records.length = ev.len;
    if (lib->turn(inst, &b, &w) != 0) return 5;
    lib->release(inst); exact_buf_free(&ev);

    /* Warm up GC/JIT paths. */
    (void)bench_queue(lib, inst, sid, 500, &cid);

    double t10k = bench_queue(lib, inst, sid, 10000, &cid);
    double t100k = bench_queue(lib, inst, sid, 100000, &cid);
    double r10 = t100k / (t10k > 0.01 ? t10k : 0.01);
    printf("queue_100k=%.2fms ratio_10x=%.2f\n", t100k, r10);
    if (r10 > 40.0) {{ /* Ten times the messages cost a copying queue 100 times as much. */
        fprintf(stderr, "NONLINEAR_100K: 100k/10k ratio=%.2fx (t10k=%.2fms, t100k=%.2fms)\n", r10, t10k, t100k);
        lib->close(inst);
        return 31;
    }}

    lib->close(inst);
    return 0;
}}
"#
    );

    let out = run_c_driver(dir.path(), &driver);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    eprintln!("{stdout}");
    assert!(
        out.status.success(),
        "item4 100k waiting message queue failed ({:?}):\nstdout: {stdout}\nstderr: {stderr}",
        out.status
    );
}

#[test]
fn item3_ws_failed_after_open_ends_readers_senders_and_closers() {
    if !crate::test_compiler(Language::Alien) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let string = b.primitive(exact_plan::TypeKind::String);
    b.source("openAndWaitAll", &[], string);
    let plans = ContractPlans::from_plan(b.finish().unwrap());

    let app_aln = r#"(import exact_app)

(def exact-sources () -> str "openAndWaitAll")

(def open-and-wait-all () -> Task
  (task-do
    (sock <- (ws-connect "wss://chat.example.test/fail-after-open" nil nil))
    (res <- (task-join-all
              (list
                (task-catch (task-do (_ <- (ws-recv sock)) (task-ok "recv-ok"))
                            (lambda (e) (task-ok (cat "recv:" (AppError-code e)))))
                (task-catch (task-do (_ <- (ws-send-text sock "hi")) (task-ok "send-ok"))
                            (lambda (e) (task-ok (cat "send:" (AppError-code e)))))
                (task-catch (task-do (_ <- (ws-close sock 1000 "bye")) (task-ok "close-ok"))
                            (lambda (e) (task-ok (cat "close:" (AppError-code e))))))))
    (task-ok (cat (car res) "|" (car (cdr res)) "|" (car (cdr (cdr res)))))))
"#;
    let lib_path = build_alien_app(dir.path(), app_aln, &plans, false);
    let lib_escaped = lib_path.to_string_lossy().replace('\\', "\\\\");

    let driver = format!(
        r#"#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

static void noop_wake(void *c, uint64_t o) {{ (void)c; (void)o; }}

static double find_ws_connect_sid(const exact_batch *w) {{
    exact_val_r r = {{ w->records.data, w->records.length, 0 }};
    uint32_t bn = 0;
    if (!exact_val_r_list(&r, &bn)) return 0;
    for (uint32_t i = 0; i < bn; i++) {{
        uint32_t rn = 0; double k = 0, cid = 0, sid = 0;
        if (!exact_val_r_list(&r, &rn) || !exact_val_r_f64(&r, &k)) return 0;
        if ((int)k == EXACT_WS_CONNECT && rn >= 3u) {{
            exact_val_r_f64(&r, &cid); exact_val_r_f64(&r, &sid);
            return sid;
        }}
        for (uint32_t f = 1u; f < rn; f++) exact_val_r_skip(&r);
    }}
    return 0;
}}

static int find_answer(const exact_batch *w, char *buf, size_t cap) {{
    if (!w->records.data || !w->records.length) return 0;
    exact_val_r r = {{ w->records.data, w->records.length, 0 }};
    uint32_t bn = 0;
    if (!exact_val_r_list(&r, &bn)) return 0;
    for (uint32_t i = 0; i < bn; i++) {{
        uint32_t rn = 0; double k = 0;
        if (!exact_val_r_list(&r, &rn) || !exact_val_r_f64(&r, &k)) return 0;
        if ((int)k == EXACT_ANSWER && rn == 3u) {{
            double cid = 0; exact_str s = {{0}};
            exact_val_r_f64(&r, &cid); exact_val_r_str(&r, &s);
            size_t n = s.len < cap - 1 ? s.len : cap - 1;
            memcpy(buf, s.data, n); buf[n] = '\0';
            return 1;
        }}
        for (uint32_t f = 1u; f < rn; f++) exact_val_r_skip(&r);
    }}
    return 0;
}}

int main(void) {{
    void *h = dlopen("{lib_escaped}", RTLD_NOW | RTLD_NODELETE);
    if (!h) return 1;
    exact_library_entry *entry = (exact_library_entry *)dlsym(h, "exact_library_alien");
    exact_platform plat = {{ NULL, NULL }};
    const exact_library *lib = entry(&plat);
    exact_host host = {{ 1u, NULL, noop_wake }};
    void *inst = lib->open(&host);
    if (!inst) return 2;

    exact_buf ev; exact_buf_init(&ev);
    exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 5u);
    exact_val_w_f64(&ev, (double)EXACT_CALL); exact_val_w_f64(&ev, 1.0);
    exact_val_w_cstr(&ev, "openAndWaitAll"); exact_val_w_list(&ev, 0u); exact_val_w_list(&ev, 0u);
    exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
    exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
    if (lib->turn(inst, &b, &w) != 0) return 3;
    double sid = find_ws_connect_sid(&w);
    lib->release(inst); exact_buf_free(&ev);
    if (sid <= 0) return 4;

    /* Deliver WS_OPENED so recv/send/close all start waiting. */
    exact_buf_init(&ev);
    exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 4u);
    exact_val_w_f64(&ev, (double)EXACT_WS_OPENED); exact_val_w_f64(&ev, sid);
    exact_val_w_cstr(&ev, ""); exact_val_w_list(&ev, 0u);
    b.records.data = ev.data; b.records.length = ev.len;
    if (lib->turn(inst, &b, &w) != 0) return 5;
    lib->release(inst); exact_buf_free(&ev);

    /* Now deliver WS_FAILED after the socket opened (open-w is empty). */
    exact_buf_init(&ev);
    exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 6u);
    exact_val_w_f64(&ev, (double)EXACT_WS_FAILED); exact_val_w_f64(&ev, sid);
    exact_val_w_f64(&ev, (double)EXACT_NET_ERR_NO_CONNECTION);
    exact_val_w_cstr(&ev, "peer reset");
    exact_val_w_none(&ev);
    exact_val_w_list(&ev, 0u);
    b.records.data = ev.data; b.records.length = ev.len;
    if (lib->turn(inst, &b, &w) != 0) return 6;
    char ans[256] = {{0}};
    int got = find_answer(&w, ans, sizeof(ans));
    lib->release(inst); exact_buf_free(&ev);
    lib->close(inst);

    if (!got) {{
        fprintf(stderr, "WS_FAILED_DROPPED: openAndWaitAll never answered (readers/senders/closers hung forever)\n");
        return 10;
    }}
    if (strcmp(ans, "recv:E_SOCKET|send:E_SOCKET|close:E_SOCKET") != 0) {{
        fprintf(stderr, "unexpected answer: '%s'\n", ans);
        return 11;
    }}
    return 0;
}}
"#
    );

    let out = run_c_driver(dir.path(), &driver);
    assert!(
        out.status.success(),
        "item3 WS_FAILED after open failed ({:?}):\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn item2_http_send_error_and_multi_waiter_fifo_subs() {
    if !crate::test_compiler(Language::Alien) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let string = b.primitive(exact_plan::TypeKind::String);
    b.source("sendErr", &[], string);
    b.source("twoTransferReaders", &[], string);
    b.source("twoPkgReaders", &[], string);
    let plans = ContractPlans::from_plan(b.finish().unwrap());

    let app_aln = r#"(import exact_app)
(import exact_pv)

(def exact-sources () -> str "sendErr, twoTransferReaders, twoPkgReaders")

(def send-err () -> Task
  (task-catch
    (task-do
      (rep <- (http-send (http-get "https://api.example.test/unsent")))
      (task-ok (cat "reply:" (number-to-string (HttpReply-status rep)))))
    (lambda (e)
      (task-ok (cat (AppError-code e) ":" (net-error-kind-name (AppError-kind e)) ":" (AppError-message e))))))

(def two-transfer-readers () -> Task
  (task-do
    (sub <- (transfer-subscribe))
    (pair <- (task-join
               (task-do (ev <- (transfer-sub-next sub)) (task-ok (TransferEv-id ev)))
               (task-do (ev <- (transfer-sub-next sub)) (task-ok (TransferEv-id ev)))))
    (transfer-unsubscribe sub)
    (task-ok (cat (car pair) "|" (cdr pair)))))

(def two-pkg-readers () -> Task
  (with-pkg-sub (pkg-subscribe "@test/demo" "ev" (PvList nil) nil)
    (lambda (sub)
      (task-do
        (pair <- (task-join
                   (task-do (ev <- (pkg-sub-next sub))
                            (task-ok (match (PkgEvent-value ev) ((PvText s) s) (_ ""))))
                   (task-do (ev <- (pkg-sub-next sub))
                            (task-ok (match (PkgEvent-value ev) ((PvText s) s) (_ ""))))))
        (task-ok (cat (car pair) "|" (cdr pair)))))))
"#;
    let lib_path = build_alien_app(dir.path(), app_aln, &plans, false);
    let lib_escaped = lib_path.to_string_lossy().replace('\\', "\\\\");

    let driver = format!(
        r#"#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

static void noop_wake(void *c, uint64_t o) {{ (void)c; (void)o; }}

static double find_work_a2(const exact_batch *w, int want_kind) {{
    if (!w->records.data || !w->records.length) return 0;
    exact_val_r r = {{ w->records.data, w->records.length, 0 }};
    uint32_t bn = 0;
    if (!exact_val_r_list(&r, &bn)) return 0;
    for (uint32_t i = 0; i < bn; i++) {{
        uint32_t rn = 0; double k = 0, a1 = 0, a2 = 0;
        if (!exact_val_r_list(&r, &rn) || !exact_val_r_f64(&r, &k)) return 0;
        if ((int)k == want_kind && rn >= 3u) {{
            exact_val_r_f64(&r, &a1); exact_val_r_f64(&r, &a2);
            return a2;
        }}
        for (uint32_t f = 1u; f < rn; f++) exact_val_r_skip(&r);
    }}
    return 0;
}}

static int find_answer(const exact_batch *w, char *buf, size_t cap) {{
    if (!w->records.data || !w->records.length) return 0;
    exact_val_r r = {{ w->records.data, w->records.length, 0 }};
    uint32_t bn = 0;
    if (!exact_val_r_list(&r, &bn)) return 0;
    for (uint32_t i = 0; i < bn; i++) {{
        uint32_t rn = 0; double k = 0;
        if (!exact_val_r_list(&r, &rn) || !exact_val_r_f64(&r, &k)) return 0;
        if ((int)k == EXACT_ANSWER && rn == 3u) {{
            double cid = 0; exact_str s = {{0}};
            exact_val_r_f64(&r, &cid); exact_val_r_str(&r, &s);
            size_t n = s.len < cap - 1 ? s.len : cap - 1;
            memcpy(buf, s.data, n); buf[n] = '\0';
            return 1;
        }}
        for (uint32_t f = 1u; f < rn; f++) exact_val_r_skip(&r);
    }}
    return 0;
}}

int main(void) {{
    void *h = dlopen("{lib_escaped}", RTLD_NOW | RTLD_NODELETE);
    if (!h) return 1;
    exact_library_entry *entry = (exact_library_entry *)dlsym(h, "exact_library_alien");
    exact_platform plat = {{ NULL, NULL }};
    const exact_library *lib = entry(&plat);
    exact_host host = {{ 1u, NULL, noop_wake }};
    void *inst = lib->open(&host);
    if (!inst) return 2;
    char ans[256] = {{0}};

    /* 1. Plain http-send failing with NET_ERR_UNSENT returns AppError, not status 0 reply. */
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 5u);
        exact_val_w_f64(&ev, (double)EXACT_CALL); exact_val_w_f64(&ev, 1.0);
        exact_val_w_cstr(&ev, "sendErr"); exact_val_w_list(&ev, 0u); exact_val_w_list(&ev, 0u);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        if (lib->turn(inst, &b, &w) != 0) return 10;
        double req = find_work_a2(&w, EXACT_HTTP_OPEN);
        lib->release(inst); exact_buf_free(&ev);
        if (req <= 0) return 11;

        exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 4u);
        exact_val_w_f64(&ev, (double)EXACT_HTTP_FAILED); exact_val_w_f64(&ev, req);
        exact_val_w_f64(&ev, (double)EXACT_NET_ERR_UNSENT);
        exact_val_w_cstr(&ev, "never sent");
        b.records.data = ev.data; b.records.length = ev.len;
        if (lib->turn(inst, &b, &w) != 0) return 12;
        int got = find_answer(&w, ans, sizeof(ans));
        lib->release(inst); exact_buf_free(&ev);
        if (!got || strcmp(ans, "E_NETWORK:unsent:never sent") != 0) {{
            fprintf(stderr, "sendErr got '%s'\n", ans); return 13;
        }}
    }}

    /* 2. Two tasks reading one transfer subscription receive events in strict FIFO order. */
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 5u);
        exact_val_w_f64(&ev, (double)EXACT_CALL); exact_val_w_f64(&ev, 2.0);
        exact_val_w_cstr(&ev, "twoTransferReaders"); exact_val_w_list(&ev, 0u); exact_val_w_list(&ev, 0u);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        if (lib->turn(inst, &b, &w) != 0) return 20;
        lib->release(inst); exact_buf_free(&ev);

        exact_buf_init(&ev);
        exact_val_w_list(&ev, 2u);
        const char *ids[2] = {{ "t-first", "t-second" }};
        for (int i = 0; i < 2; i++) {{
            exact_val_w_list(&ev, 9u);
            exact_val_w_f64(&ev, (double)EXACT_TRANSFER_EVENT);
            exact_val_w_cstr(&ev, ids[i]);
            exact_val_w_f64(&ev, (double)EXACT_TRANSFER_EVENT_PROGRESS);
            exact_val_w_f64(&ev, (double)(i + 1));
            exact_val_w_none(&ev); exact_val_w_none(&ev); exact_val_w_none(&ev);
            exact_val_w_list(&ev, 0u); exact_val_w_none(&ev);
        }}
        b.records.data = ev.data; b.records.length = ev.len;
        if (lib->turn(inst, &b, &w) != 0) return 21;
        int got = find_answer(&w, ans, sizeof(ans));
        lib->release(inst); exact_buf_free(&ev);
        if (!got || strcmp(ans, "t-first|t-second") != 0) {{
            fprintf(stderr, "twoTransferReaders got '%s'\n", ans); return 22;
        }}
    }}

    /* 3. Two tasks reading one package subscription receive events in strict FIFO order. */
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 5u);
        exact_val_w_f64(&ev, (double)EXACT_CALL); exact_val_w_f64(&ev, 3.0);
        exact_val_w_cstr(&ev, "twoPkgReaders"); exact_val_w_list(&ev, 0u); exact_val_w_list(&ev, 0u);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        if (lib->turn(inst, &b, &w) != 0) return 30;
        double sub_id = find_work_a2(&w, EXACT_PACKAGE_SUBSCRIBE);
        lib->release(inst); exact_buf_free(&ev);
        if (sub_id <= 0) return 31;

        exact_buf_init(&ev);
        exact_val_w_list(&ev, 2u);
        const char *vals[2] = {{ "p-first", "p-second" }};
        for (int i = 0; i < 2; i++) {{
            exact_val_w_list(&ev, 7u);
            exact_val_w_f64(&ev, (double)EXACT_PACKAGE_EVENT);
            exact_val_w_f64(&ev, sub_id);
            exact_val_w_f64(&ev, (double)EXACT_PKG_EVENT_ITEM);
            exact_val_w_cstr(&ev, vals[i]);
            exact_val_w_list(&ev, 0u);
            exact_val_w_cstr(&ev, "");
            exact_val_w_cstr(&ev, "");
        }}
        b.records.data = ev.data; b.records.length = ev.len;
        if (lib->turn(inst, &b, &w) != 0) return 32;
        int got = find_answer(&w, ans, sizeof(ans));
        lib->release(inst); exact_buf_free(&ev);
        if (!got || strcmp(ans, "p-first|p-second") != 0) {{
            fprintf(stderr, "twoPkgReaders got '%s'\n", ans); return 33;
        }}
    }}

    lib->close(inst);
    return 0;
}}
"#
    );

    let out = run_c_driver(dir.path(), &driver);
    assert!(
        out.status.success(),
        "item2 http-send error / multi-waiter FIFO subs failed ({:?}):\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn parse_alien_structs(src: &str) -> std::collections::BTreeMap<String, Vec<String>> {
    let mut out = std::collections::BTreeMap::new();
    let lines: Vec<&str> = src.lines().collect();
    let mut i = 0usize;
    while i < lines.len() {
        let t = lines[i].trim();
        if let Some(rest) = t.strip_prefix("(struct ") {
            let name = rest
                .split_whitespace()
                .next()
                .unwrap()
                .trim_end_matches(')');
            let mut fields = Vec::new();
            let mut depth = t.matches('(').count() as isize - t.matches(')').count() as isize;
            i += 1;
            while i < lines.len() && depth > 0 {
                let lt = lines[i].trim();
                if let Some(after) = lt.strip_prefix('(') {
                    if let Some(fname) = after.split_whitespace().next() {
                        fields.push(fname.to_owned());
                    }
                }
                depth += lt.matches('(').count() as isize - lt.matches(')').count() as isize;
                i += 1;
            }
            out.insert(name.to_owned(), fields);
            continue;
        }
        i += 1;
    }
    out
}

fn parse_c_public_structs(src: &str) -> std::collections::BTreeMap<String, Vec<String>> {
    let mut out = std::collections::BTreeMap::new();
    let lines: Vec<&str> = src.lines().collect();
    let mut i = 0usize;
    while i < lines.len() {
        let t = lines[i].trim();
        if t == "typedef struct {" {
            let mut fields = Vec::new();
            i += 1;
            while i < lines.len() {
                let lt = lines[i].trim();
                if lt.starts_with('}') {
                    let sname = lt
                        .trim_start_matches('}')
                        .trim()
                        .trim_end_matches(';')
                        .trim();
                    if sname.starts_with("exact_") && !sname.ends_with('_') {
                        out.insert(sname.to_owned(), fields);
                    }
                    break;
                }
                // Strip /* ... */ comments and extract field identifier before `;` or `[`.
                let code = lt.split("/*").next().unwrap_or("").trim();
                if let Some(semi) = code.find(';') {
                    let decl = code[..semi].trim();
                    if let Some(tok) = decl.split_whitespace().last() {
                        let ident = tok
                            .trim_start_matches('*')
                            .split('[')
                            .next()
                            .unwrap_or("")
                            .trim();
                        if !ident.is_empty() {
                            fields.push(ident.to_owned());
                        }
                    }
                }
                i += 1;
            }
        }
        i += 1;
    }
    out
}

fn extract_alien_fn_body<'a>(src: &'a str, def_prefix: &str) -> &'a str {
    let start = src
        .find(def_prefix)
        .unwrap_or_else(|| panic!("missing function `{def_prefix}`"));
    let slice = &src[start..];
    let mut depth = 0isize;
    for (idx, b) in slice.bytes().enumerate() {
        if b == b'(' {
            depth += 1;
        } else if b == b')' {
            depth -= 1;
            if depth == 0 {
                return &slice[..=idx];
            }
        }
    }
    slice
}

fn audit_platform_fields(
    exact_app_aln: &str,
    exact_net_aln: &str,
    exact_svc_aln: &str,
    exact_net_h: &str,
    exact_services_h: &str,
    exact_library_h: &str,
    capabilities_toml: &str,
) -> Vec<String> {
    let mut failures = Vec::new();
    let aln_structs = parse_alien_structs(exact_app_aln);

    let has_field = |st: &str, field: &str| -> bool {
        aln_structs
            .get(st)
            .is_some_and(|fs| fs.iter().any(|f| f == field))
    };

    // 1. Check every public C struct in exact_net.h, exact_services.h, and exact_platform_handles.
    let mut c_structs = parse_c_public_structs(exact_net_h);
    c_structs.extend(parse_c_public_structs(exact_services_h));
    if let Some(ph) = parse_c_public_structs(exact_library_h).remove("exact_platform_handles") {
        c_structs.insert("exact_platform_handles".into(), ph);
    }

    // The options and callback tables of C's calls, and the answers that Alien hands on undecoded.
    for name in [
        "exact_http_open_opts",
        "exact_http_stream_cbs",
        "exact_ws_cbs",
        "exact_transfer_opts",
        "exact_transfer_reply",
        "exact_transfer_info",
        "exact_file_dirs_info",
        "exact_bg_availability_info",
    ] {
        c_structs.remove(name);
    }

    for (c_name, fields) in &c_structs {
        for field in fields {
            let kebab = field.replace('_', "-");
            let mapped = match (c_name.as_str(), field.as_str()) {
                ("exact_http_error", "kind" | "message") => has_field("AppError", &kebab),
                ("exact_http_progress", _) => has_field("HttpProgress", &kebab),
                ("exact_ws_error", "header_count") => has_field("AppError", "headers"),
                ("exact_ws_error", _) => has_field("AppError", &kebab),
                ("exact_transfer_event", "headers" | "header_count") => {
                    has_field("TransferEv", "response-headers")
                }
                ("exact_transfer_event", "has_body_b64") => has_field("TransferEv", "has-body"),
                ("exact_transfer_event", "body_b64") => has_field("TransferEv", "response-body"),
                ("exact_transfer_event", _) => has_field("TransferEv", &kebab),
                ("exact_clock_sample", _) => has_field("Clock", &kebab),
                ("exact_svc_reply", "task_id") => has_field("LifeTask", "id"),
                ("exact_svc_reply", "has_remaining_ms") => has_field("LifeTask", "has-remaining"),
                ("exact_svc_reply", "remaining_ms") => has_field("LifeTask", "remaining-ms"),
                // Says what to give back when nobody takes the reply; Alien's runtime does that.
                ("exact_svc_reply", "grant") => true,
                ("exact_svc_reply", _) => has_field("SvcReply", &kebab),
                ("exact_pkg_reply", "view_count") => has_field("PkgReply", "views"),
                ("exact_pkg_reply", _) => has_field("PkgReply", &kebab),
                ("exact_platform_handles", "size") => true,
                ("exact_platform_handles", "platform_kind") => has_field("PlatformHandles", "kind"),
                ("exact_platform_handles", _) => has_field("PlatformHandles", &kebab),
                _ => false,
            };
            if !mapped {
                failures.push(format!(
                    "C struct `{c_name}.{field}` is missing from Alien types in exact_app.aln"
                ));
            }
        }
    }

    // 2. Check every non-superseded event record in capabilities.toml:
    //    - No `pv-r-skip` inside its Alien event handler.
    //    - Every payload field exists on the corresponding Alien struct.
    let event_handlers: &[(&str, &str, &str)] = &[
        ("CLOCK", "svc", "(def handle-clock "),
        ("LIFE", "svc", "(def handle-life "),
        ("LIFE_TASK_RESULT", "svc", "(def handle-life-task-result "),
        ("SECRET_RESULT", "svc", "(def handle-svc-view-result "),
        ("FILE_RESULT", "svc", "(def handle-svc-view-result "),
        ("FILE_CHANGED", "svc", "(def handle-file-changed "),
        ("BG_RESULT", "svc", "(def handle-svc-val-result "),
        ("PACKAGE_RESULT", "svc", "(def handle-pkg-result "),
        ("PACKAGE_EVENT", "svc", "(def handle-pkg-event "),
        (
            "PLATFORM_MAIN_RESULT",
            "svc",
            "(def handle-platform-main-result ",
        ),
        ("STREAM_DEMAND", "svc", "(def handle-stream-demand "),
        ("HTTP_HEAD", "net", "(def handle-http-head "),
        ("HTTP_CHUNK", "net", "(def handle-http-chunk "),
        ("HTTP_BODY_WANT", "net", "(def handle-http-body-want "),
        ("HTTP_FAILED", "net", "(def handle-http-failed "),
        ("HTTP_FILE_DONE", "net", "(def handle-http-file-done "),
        ("TRANSFER_RESULT", "net", "(def handle-transfer-result "),
        ("TRANSFER_EVENT", "net", "(def handle-transfer-event "),
        ("HTTP_PROGRESS", "net", "(def handle-http-progress "),
        ("WS_OPENED", "net", "(def handle-ws-opened "),
        ("WS_MESSAGE", "net", "(def handle-ws-message "),
        ("WS_SENT", "net", "(def handle-ws-sent "),
        ("WS_CLOSED", "net", "(def handle-ws-closed "),
        ("WS_FAILED", "net", "(def handle-ws-failed "),
    ];
    for &(ev, which, fn_prefix) in event_handlers {
        let src = if which == "net" {
            exact_net_aln
        } else {
            exact_svc_aln
        };
        let body = extract_alien_fn_body(src, fn_prefix);
        if body.contains("pv-r-skip") {
            failures.push(format!(
                "EVENT_{ev} handler `{fn_prefix}` skips platform fields with pv-r-skip"
            ));
        }
    }

    // Verify all event & work payload fields from capabilities.toml exist on Alien types.
    let required_alien_fields: &[(&str, &[&str])] = &[
        (
            "TransferEv",
            &[
                "id",
                "kind",
                "bytes-done",
                "has-total",
                "bytes-total",
                "has-status",
                "status",
                "has-error",
                "error",
                "response-headers",
                "has-body",
                "response-body",
            ],
        ),
        ("HttpFileReply", &["status", "headers", "bytes-written"]),
        ("HttpReq", &["body-len", "has-body-len"]),
        (
            "TransferReq",
            &[
                "action",
                "id",
                "method",
                "url",
                "headers",
                "path",
                "has-user-initiated",
                "user-initiated-title",
                "has-user-initiated-body",
                "user-initiated-body",
            ],
        ),
        (
            "Clock",
            &[
                "valid",
                "wall-secs",
                "wall-nanos",
                "mono-secs",
                "mono-nanos",
                "entropy",
            ],
        ),
        ("HttpStream", &["req-id", "status", "headers"]),
        ("HttpChunk", &["data", "has-data", "done"]),
        ("WsSocket", &["id", "protocol", "headers"]),
        ("WsMsg", &["kind", "data", "has-data"]),
        ("WsClose", &["code", "reason", "clean"]),
        ("LifeEvent", &["kind", "task-id"]),
        ("FileChange", &["watch-id", "kind", "path"]),
        ("PkgEvent", &["kind", "value", "views", "code", "message"]),
    ];
    for &(st, fields) in required_alien_fields {
        for &f in fields {
            if !has_field(st, f) {
                failures.push(format!("Alien struct `{st}` is missing field `{f}`"));
            }
        }
    }

    // Verify HTTP_BODY_STREAM open size is actually encoded in `encode-http-open`.
    let encode_open = extract_alien_fn_body(exact_net_aln, "(def- encode-http-open ");
    if !encode_open.contains("HttpReq-has-body-len") || !encode_open.contains("HttpReq-body-len") {
        failures.push(
            "encode-http-open does not encode optional body length for HTTP_BODY_STREAM".into(),
        );
    }

    // Verify every public sub_enum constant in capabilities.toml (secret_unlock, net_error_kind, etc.)
    // is exported by exact_app.aln.
    let mut cur_prefix = String::new();
    let mut in_sub_enum_item = false;
    for line in capabilities_toml.lines() {
        let t = line.trim();
        if t == "[[abi.sub_enum]]" {
            cur_prefix.clear();
            in_sub_enum_item = false;
        } else if t == "[[abi.sub_enum.item]]" {
            in_sub_enum_item = true;
        } else if t.starts_with('[') {
            in_sub_enum_item = false;
        } else if !in_sub_enum_item {
            if let Some(v) = t.strip_prefix("kt_prefix = ") {
                cur_prefix = v.trim_matches('"').to_owned();
            }
        } else if in_sub_enum_item && !cur_prefix.is_empty() {
            if let Some(v) = t.strip_prefix("name = ") {
                let name = v.trim_matches('"');
                if !matches!(cur_prefix.as_str(), "HTTP_BODY" | "HTTP_RESPONSE") {
                    let sym = format!("{cur_prefix}_{name}");
                    if !exact_app_aln.contains(&format!("(def {sym} ")) {
                        failures.push(format!(
                            "capabilities.toml constant `{sym}` is not exported by exact_app.aln"
                        ));
                    }
                }
            }
        }
    }

    failures
}

#[test]
fn item5_all_capabilities_and_c_header_fields_exist_in_alien_types() {
    let root = repo_root();
    let exact_app_aln = fs::read_to_string(root.join("app-library/alien/exact_app.aln")).unwrap();
    let exact_net_aln = fs::read_to_string(root.join("app-library/alien/exact_net.aln")).unwrap();
    let exact_svc_aln = fs::read_to_string(root.join("app-library/alien/exact_svc.aln")).unwrap();
    let exact_net_h = fs::read_to_string(root.join("app-library/c/exact_net.h")).unwrap();
    let exact_services_h = fs::read_to_string(root.join("app-library/c/exact_services.h")).unwrap();
    let exact_library_h =
        fs::read_to_string(root.join("app-library/abi/include/exact_library.h")).unwrap();
    let capabilities_toml =
        fs::read_to_string(root.join("app-library/tables/capabilities.toml")).unwrap();

    let failures = audit_platform_fields(
        &exact_app_aln,
        &exact_net_aln,
        &exact_svc_aln,
        &exact_net_h,
        &exact_services_h,
        &exact_library_h,
        &capabilities_toml,
    );
    assert!(
        failures.is_empty(),
        "Item 5 platform field audit found {} gap(s):\n{}",
        failures.len(),
        failures.join("\n")
    );

    // W1 seeded mutation 1: adding a new C field must fail the audit.
    let mut seeded_net_h = exact_net_h.clone();
    seeded_net_h = seeded_net_h.replacen(
        "bool has_total;",
        "bool has_total;\n    int seeded_extra_field;",
        1,
    );
    let f1 = audit_platform_fields(
        &exact_app_aln,
        &exact_net_aln,
        &exact_svc_aln,
        &seeded_net_h,
        &exact_services_h,
        &exact_library_h,
        &capabilities_toml,
    );
    assert!(
        f1.iter().any(|s| s.contains("seeded_extra_field")),
        "W1 seeded C struct field must fail audit"
    );

    // W1 seeded mutation 2: introducing pv-r-skip in handle-transfer-event must fail the audit.
    let seeded_net_aln = exact_net_aln.replacen(
        "(def handle-transfer-event ",
        "(def handle-transfer-event ;; pv-r-skip\n",
        1,
    );
    let f2 = audit_platform_fields(
        &exact_app_aln,
        &seeded_net_aln,
        &exact_svc_aln,
        &exact_net_h,
        &exact_services_h,
        &exact_library_h,
        &capabilities_toml,
    );
    assert!(
        f2.iter().any(|s| s.contains("EVENT_TRANSFER_EVENT")),
        "W1 seeded pv-r-skip in event handler must fail audit"
    );
}

#[test]
fn item5_runtime_preserves_transfer_fields_stream_len_file_reply_and_transfer_req() {
    if !crate::test_compiler(Language::Alien) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let string = b.primitive(exact_plan::TypeKind::String);
    b.source("clockCheck", &[], string);
    b.source("transferEvCheck", &[], string);
    b.source("streamLenCheck", &[], string);
    b.source("fileReplyCheck", &[], string);
    b.source("transferReqCheck", &[], string);
    let plans = ContractPlans::from_plan(b.finish().unwrap());

    let app_aln = r#"(import exact_app)

(def exact-sources () -> str "clockCheck, transferEvCheck, streamLenCheck, fileReplyCheck, transferReqCheck")

(def clock-check () -> Task
  (task-do
    (c <- (clock-now))
    (task-ok (if (Clock-valid c) "valid" "invalid"))))

(def transfer-ev-check () -> Task
  (task-do
    (ev <- (transfer-wait "tx-9"))
    (let hdr (transfer-ev-header ev "x-srv"))
    (task-ok (cat (TransferEv-id ev)
                  "|tot=" (if (TransferEv-has-total ev) (number-to-string (TransferEv-bytes-total ev)) "none")
                  "|st=" (if (TransferEv-has-status ev) (number-to-string (TransferEv-status ev)) "none")
                  "|err=" (if (TransferEv-has-error ev) (TransferEv-error ev) "none")
                  "|hdr=" (if (null hdr) "none" hdr)
                  "|body=" (if (TransferEv-has-body ev) (TransferEv-response-body ev) "none")))))

(def stream-len-check () -> Task
  (task-do
    (ch <- (http-body-channel-len 1234))
    (st <- (http-open (http-body-stream (http-post "https://api.example.test/up") ch)))
    (task-ok (number-to-string (HttpStream-status st)))))

(def file-reply-check () -> Task
  (task-do
    (rep <- (http-save-file (http-get "https://api.example.test/dl") "out.bin"))
    (let tag (http-file-reply-header rep "x-file"))
    (task-ok (cat (number-to-string (HttpFileReply-status rep))
                  ":" (if (null tag) "none" tag)
                  ":" (number-to-string (HttpFileReply-bytes-written rep))))))

(def transfer-req-check () -> Task
  (task-do
    (_ <- (transfer-start
            (transfer-user-initiated-body
              (transfer-header
                (transfer-method
                  (transfer-upload-req "tx-uidt" "https://api.example.test/bg" "photo.jpg")
                  "POST")
                "X-Bg" "yes")
              "Syncing" "Uploading photo")))
    (task-ok "started")))
"#;
    let lib_path = build_alien_app(dir.path(), app_aln, &plans, false);
    let lib_escaped = lib_path.to_string_lossy().replace('\\', "\\\\");

    let driver = format!(
        r#"#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

static void noop_wake(void *c, uint64_t o) {{ (void)c; (void)o; }}

static int find_answer(const exact_batch *w, char *buf, size_t cap) {{
    if (!w->records.data || !w->records.length) return 0;
    exact_val_r r = {{ w->records.data, w->records.length, 0 }};
    uint32_t bn = 0;
    if (!exact_val_r_list(&r, &bn)) return 0;
    for (uint32_t i = 0; i < bn; i++) {{
        uint32_t rn = 0; double k = 0;
        if (!exact_val_r_list(&r, &rn) || !exact_val_r_f64(&r, &k)) return 0;
        if ((int)k == EXACT_ANSWER && rn == 3u) {{
            double cid = 0; exact_str s = {{0}};
            exact_val_r_f64(&r, &cid); exact_val_r_str(&r, &s);
            size_t n = s.len < cap - 1 ? s.len : cap - 1;
            memcpy(buf, s.data, n); buf[n] = '\0';
            return 1;
        }}
        for (uint32_t f = 1u; f < rn; f++) exact_val_r_skip(&r);
    }}
    return 0;
}}

int main(void) {{
    void *h = dlopen("{lib_escaped}", RTLD_NOW | RTLD_NODELETE);
    if (!h) return 1;
    exact_library_entry *entry = (exact_library_entry *)dlsym(h, "exact_library_alien");
    exact_platform plat = {{ NULL, NULL }};
    const exact_library *lib = entry(&plat);
    exact_host host = {{ 1u, NULL, noop_wake }};
    void *inst = lib->open(&host);
    if (!inst) return 2;
    char ans[256] = {{0}};

    /* 1. Clock-valid is nil before EVENT_CLOCK and t after EVENT_CLOCK. */
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 5u);
        exact_val_w_f64(&ev, (double)EXACT_CALL); exact_val_w_f64(&ev, 1.0);
        exact_val_w_cstr(&ev, "clockCheck"); exact_val_w_list(&ev, 0u); exact_val_w_list(&ev, 0u);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        if (lib->turn(inst, &b, &w) != 0) return 10;
        if (!find_answer(&w, ans, sizeof(ans)) || strcmp(ans, "invalid") != 0) return 11;
        lib->release(inst); exact_buf_free(&ev);

        exact_buf_init(&ev);
        exact_val_w_list(&ev, 2u);
        exact_val_w_list(&ev, 6u); exact_val_w_f64(&ev, (double)EXACT_CLOCK);
        exact_val_w_f64(&ev, 100.0); exact_val_w_f64(&ev, 0.0);
        exact_val_w_f64(&ev, 10.0); exact_val_w_f64(&ev, 0.0);
        exact_val_w_list(&ev, 8u); for (int i = 0; i < 8; i++) exact_val_w_f64(&ev, (double)i);
        exact_val_w_list(&ev, 5u);
        exact_val_w_f64(&ev, (double)EXACT_CALL); exact_val_w_f64(&ev, 2.0);
        exact_val_w_cstr(&ev, "clockCheck"); exact_val_w_list(&ev, 0u); exact_val_w_list(&ev, 0u);
        b.records.data = ev.data; b.records.length = ev.len;
        if (lib->turn(inst, &b, &w) != 0) return 12;
        if (!find_answer(&w, ans, sizeof(ans)) || strcmp(ans, "valid") != 0) return 13;
        lib->release(inst); exact_buf_free(&ev);
    }}

    /* 2. EVENT_TRANSFER_EVENT preserves total, status, error, headers, and base64-decoded body. */
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 2u);
        exact_val_w_list(&ev, 5u);
        exact_val_w_f64(&ev, (double)EXACT_CALL); exact_val_w_f64(&ev, 3.0);
        exact_val_w_cstr(&ev, "transferEvCheck"); exact_val_w_list(&ev, 0u); exact_val_w_list(&ev, 0u);
        exact_val_w_list(&ev, 9u);
        exact_val_w_f64(&ev, (double)EXACT_TRANSFER_EVENT);
        exact_val_w_cstr(&ev, "tx-9");
        exact_val_w_f64(&ev, (double)EXACT_TRANSFER_EVENT_COMPLETED);
        exact_val_w_f64(&ev, 1024.0);
        exact_val_w_some(&ev); exact_val_w_f64(&ev, 2048.0);
        exact_val_w_some(&ev); exact_val_w_f64(&ev, 201.0);
        exact_val_w_some(&ev); exact_val_w_cstr(&ev, "warn");
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 2u);
        exact_val_w_cstr(&ev, "X-Srv"); exact_val_w_cstr(&ev, "bg");
        exact_val_w_some(&ev); exact_val_w_cstr(&ev, "eyJvayI6MX0="); /* {{"ok":1}} */
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        if (lib->turn(inst, &b, &w) != 0) return 20;
        int got = find_answer(&w, ans, sizeof(ans));
        lib->release(inst); exact_buf_free(&ev);
        if (!got || strcmp(ans, "tx-9|tot=2048|st=201|err=warn|hdr=bg|body={{\"ok\":1}}") != 0) {{
            fprintf(stderr, "transferEvCheck got '%s'\n", ans); return 21;
        }}
    }}

    /* 3. HTTP_BODY_STREAM encodes optional content length 1234. */
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 5u);
        exact_val_w_f64(&ev, (double)EXACT_CALL); exact_val_w_f64(&ev, 4.0);
        exact_val_w_cstr(&ev, "streamLenCheck"); exact_val_w_list(&ev, 0u); exact_val_w_list(&ev, 0u);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        if (lib->turn(inst, &b, &w) != 0) return 30;
        exact_val_r r = {{ w.records.data, w.records.length, 0 }};
        uint32_t bn = 0, rn = 0, bsn = 0; double k = 0, cid = 0, rid = 0, bk = 0, blen = 0;
        bool has_blen = false;
        exact_val_r_list(&r, &bn); exact_val_r_list(&r, &rn);
        exact_val_r_f64(&r, &k); exact_val_r_f64(&r, &cid); exact_val_r_f64(&r, &rid);
        exact_val_r_skip(&r); exact_val_r_skip(&r); exact_val_r_skip(&r); /* method, url, headers */
        exact_val_r_list(&r, &bsn); exact_val_r_f64(&r, &bk);
        exact_val_r_opt_tag(&r, &has_blen);
        if (has_blen) exact_val_r_f64(&r, &blen);
        lib->release(inst); exact_buf_free(&ev);
        if ((int)k != EXACT_HTTP_OPEN || (int)bk != EXACT_HTTP_BODY_STREAM || !has_blen || (int)blen != 1234) {{
            fprintf(stderr, "streamLenCheck bad wire: k=%d bk=%d has=%d len=%d\n", (int)k, (int)bk, has_blen, (int)blen);
            return 31;
        }}
    }}

    /* 4. http-save-file preserves status + headers from EVENT_HTTP_HEAD in HttpFileReply. */
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 5u);
        exact_val_w_f64(&ev, (double)EXACT_CALL); exact_val_w_f64(&ev, 5.0);
        exact_val_w_cstr(&ev, "fileReplyCheck"); exact_val_w_list(&ev, 0u); exact_val_w_list(&ev, 0u);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        if (lib->turn(inst, &b, &w) != 0) return 40;
        exact_val_r r = {{ w.records.data, w.records.length, 0 }};
        uint32_t bn = 0, rn = 0; double k = 0, cid = 0, rid = 0;
        exact_val_r_list(&r, &bn); exact_val_r_list(&r, &rn);
        exact_val_r_f64(&r, &k); exact_val_r_f64(&r, &cid); exact_val_r_f64(&r, &rid);
        lib->release(inst); exact_buf_free(&ev);

        exact_buf_init(&ev);
        exact_val_w_list(&ev, 2u);
        exact_val_w_list(&ev, 4u); exact_val_w_f64(&ev, (double)EXACT_HTTP_HEAD);
        exact_val_w_f64(&ev, rid); exact_val_w_f64(&ev, 201.0);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 2u);
        exact_val_w_cstr(&ev, "X-File"); exact_val_w_cstr(&ev, "abc");
        exact_val_w_list(&ev, 3u); exact_val_w_f64(&ev, (double)EXACT_HTTP_FILE_DONE);
        exact_val_w_f64(&ev, rid); exact_val_w_f64(&ev, 512.0);
        b.records.data = ev.data; b.records.length = ev.len;
        if (lib->turn(inst, &b, &w) != 0) return 41;
        int got = find_answer(&w, ans, sizeof(ans));
        lib->release(inst); exact_buf_free(&ev);
        if (!got || strcmp(ans, "201:abc:512") != 0) {{
            fprintf(stderr, "fileReplyCheck got '%s'\n", ans); return 42;
        }}
    }}

    /* 5. TransferReq encodes custom method + user-initiated title and body (5th extra slot). */
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 5u);
        exact_val_w_f64(&ev, (double)EXACT_CALL); exact_val_w_f64(&ev, 6.0);
        exact_val_w_cstr(&ev, "transferReqCheck"); exact_val_w_list(&ev, 0u); exact_val_w_list(&ev, 0u);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        if (lib->turn(inst, &b, &w) != 0) return 50;
        exact_val_r r = {{ w.records.data, w.records.length, 0 }};
        uint32_t bn = 0, rn = 0, en = 0, nn = 0; double k = 0, cid = 0, rid = 0, act = 0;
        exact_str tid = {{0}}, meth = {{0}}, url = {{0}}, path = {{0}}, title = {{0}}, body = {{0}};
        bool has_notif = false, has_body = false;
        exact_val_r_list(&r, &bn); exact_val_r_list(&r, &rn);
        exact_val_r_f64(&r, &k); exact_val_r_f64(&r, &cid); exact_val_r_f64(&r, &rid);
        exact_val_r_f64(&r, &act); exact_val_r_str(&r, &tid);
        exact_val_r_list(&r, &en);
        exact_val_r_str(&r, &meth); exact_val_r_str(&r, &url);
        exact_val_r_skip(&r); /* headers */
        exact_val_r_str(&r, &path);
        exact_val_r_opt_tag(&r, &has_notif);
        if (has_notif) {{
            exact_val_r_list(&r, &nn);
            exact_val_r_str(&r, &title);
            exact_val_r_opt_tag(&r, &has_body);
            if (has_body) exact_val_r_str(&r, &body);
        }}
        int ok_wire = ((int)k == EXACT_TRANSFER && en == 5u
            && meth.len == 4 && memcmp(meth.data, "POST", 4) == 0
            && has_notif && nn == 2u
            && title.len == 7 && memcmp(title.data, "Syncing", 7) == 0
            && has_body && body.len == 15 && memcmp(body.data, "Uploading photo", 15) == 0);
        lib->release(inst); exact_buf_free(&ev);
        if (!ok_wire) {{
            fprintf(stderr, "transferReqCheck bad wire: k=%d en=%u has_notif=%d nn=%u has_body=%d\n",
                    (int)k, en, has_notif, nn, has_body);
            return 51;
        }}
    }}

    lib->close(inst);
    return 0;
}}
"#
    );

    let out = run_c_driver(dir.path(), &driver);
    assert!(
        out.status.success(),
        "item5 runtime platform fields failed ({:?}):\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}
