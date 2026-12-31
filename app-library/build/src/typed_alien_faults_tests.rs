//! TDD regression tests for LLP 1279 Step 6c second-pass Alien repairs (B1..B11).
//! Each test is written and verified to fail before its fix is applied (W1).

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

fn compile_and_run_c_driver(dir: &Path, driver_src: &str) -> std::process::Output {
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
    Command::new(&driver_bin).output().unwrap()
}

fn build_alien_dylib(dir: &Path, app_aln: &str, sources: &[&str]) -> PathBuf {
    let app = dir.join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.alnfault","name":"AlienFault"}}"#,
    )
    .unwrap();
    fs::write(app.join("app.aln"), app_aln).unwrap();

    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let string = b.primitive(exact_plan::TypeKind::String);
    let num = b.primitive(exact_plan::TypeKind::Number);
    for &s in sources {
        if let Some(name) = s.strip_suffix(":str") {
            b.source(name, &[string], string);
        } else if let Some(name) = s.strip_suffix(":num") {
            b.source(name, &[num], string);
        } else {
            b.source(s, &[], string);
        }
    }
    let plans = ContractPlans::from_plan(b.finish().unwrap());
    let work = dir.join("work");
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
    .unwrap();
    built.library
}

#[test]
fn b1_constant_stack_stepper_join_all_lists_and_json_on_512kb_thread() {
    if !crate::test_compiler(Language::Alien) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app_aln = r#"(import exact_app)
(import exact_json)

(def exact-sources () -> str "steps1m, joinMany, jsonDepth, listOps")

(def- step-loop ((n i64) (acc i64)) -> Task
  (if (<= n 0)
    (task-ok (number-to-string acc))
    (task-do
      (v <- (task-ok 1))
      (step-loop (- n 1) (+ acc v)))))

(def steps1m ((count f64)) -> Task
  (step-loop (f64->int count) 0))

(def- mk-tasks ((n i64) (acc (list Task))) -> (list Task)
  (if (<= n 0)
    acc
    (mk-tasks (- n 1) (cons (task-ok n) acc))))

(def- sum-ints ((xs (list any)) (acc i64)) -> i64
  (if (null xs) acc (sum-ints (cdr xs) (+ acc (car xs)))))

(def join-many ((count f64)) -> Task
  (let ((n (f64->int count)))
    (task-do
      (res <- (task-join-all (mk-tasks n nil)))
      (task-ok (number-to-string (sum-ints res 0))))))

(def- nested-arr ((depth i64)) -> str
  (cat (str-repeat "[" depth) "0" (str-repeat "]" depth)))

(def json-depth () -> Task
  (let ((ok127 (json-parse (nested-arr 127)))
        (bad128 (json-parse (nested-arr 128))))
    (if (and (eq (car ok127) 'ok) (eq (car bad128) 'err))
      (task-ok "depth-ok")
      (task-fail "E_DEPTH"
        (cat "127=" (if (eq (car ok127) 'ok) "ok" (cdr ok127))
             " 128=" (if (eq (car bad128) 'ok) "ok" (cdr bad128)))))))
(def- mk-ints ((n i64) (acc (list i64))) -> (list i64)
  (if (<= n 0) acc (mk-ints (- n 1) (cons n acc))))

(def list-ops () -> Task
  (let* ((a (mk-ints 25000 nil))
         (b (mk-ints 25000 nil))
         (ab (list-append a b))
         (r (list-rev ab)))
    (task-ok (number-to-string (list-length r)))))
"#;
    let lib_path = build_alien_dylib(
        dir.path(),
        app_aln,
        &["steps1m:num", "joinMany:num", "jsonDepth", "listOps"],
    );
    let lib_escaped = lib_path.to_string_lossy().replace('\\', "\\\\");

    let driver = format!(
        r#"#include "exact_app.h"
#include <dlfcn.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>

static void noop_wake(void *c, uint64_t o) {{ (void)c; (void)o; }}

static int call_one(const exact_library *lib, void *inst, uint64_t cid,
                    const char *src, bool has_num, double arg, const char *want) {{
    exact_buf ev; exact_buf_init(&ev);
    exact_val_w_list(&ev, 1u);
    exact_val_w_list(&ev, 5u);
    exact_val_w_f64(&ev, (double)EXACT_CALL);
    exact_val_w_f64(&ev, (double)cid);
    exact_val_w_cstr(&ev, src);
    if (has_num) {{ exact_val_w_list(&ev, 1u); exact_val_w_f64(&ev, arg); }}
    else {{ exact_val_w_list(&ev, 0u); }}
    exact_val_w_list(&ev, 0u);
    exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
    exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
    int32_t rc = lib->turn(inst, &b, &w);
    exact_buf_free(&ev);
    if (rc != 0) {{ printf("%s turn rc=%d\n", src, rc); return 10; }}
    exact_val_r vr = {{ w.records.data, w.records.length, 0 }};
    uint32_t bn = 0, rn = 0; double kind = 0, got_id = 0; exact_str ans = {{0}};
    if (!exact_val_r_list(&vr, &bn) || bn != 1u || !exact_val_r_list(&vr, &rn)
        || !exact_val_r_f64(&vr, &kind) || !exact_val_r_f64(&vr, &got_id)) {{
        printf("%s bad batch\n", src); lib->release(inst); return 11;
    }}
    if (kind != (double)EXACT_ANSWER || !exact_val_r_str(&vr, &ans)) {{
        exact_str fc = {{0}}, fm = {{0}};
        exact_val_r_str(&vr, &fc); exact_val_r_str(&vr, &fm);
        printf("%s failed kind=%f code=%.*s msg=%.*s\n", src, kind, (int)fc.len, fc.data, (int)fm.len, fm.data);
        lib->release(inst); return 12;
    }}
    int bad = (ans.len != strlen(want) || memcmp(ans.data, want, ans.len) != 0);
    if (bad) printf("%s got '%.*s' want '%s'\n", src, (int)ans.len, ans.data, want);
    lib->release(inst);
    return bad ? 13 : 0;
}}

static void *run_on_small_stack(void *arg) {{
    const exact_library *lib = (const exact_library *)arg;
    exact_host host = {{ 1u, NULL, noop_wake }};
    void *inst = lib->open(&host);
    if (!inst) return (void *)2;

    if (call_one(lib, inst, 1u, "jsonDepth", false, 0.0, "depth-ok") != 0) return (void *)3;
    if (call_one(lib, inst, 2u, "listOps", false, 0.0, "50000") != 0) return (void *)6;
    if (call_one(lib, inst, 3u, "joinMany", true, 5000.0, "12502500") != 0) return (void *)4;
    if (call_one(lib, inst, 4u, "steps1m", true, 1000000.0, "1000000") != 0) return (void *)5;

    lib->close(inst);
    return (void *)0;
}}

int main(void) {{
    void *h = dlopen("{lib_escaped}", RTLD_NOW);
    if (!h) {{ printf("dlopen: %s\n", dlerror()); return 1; }}
    exact_library_entry *entry = (exact_library_entry *)dlsym(h, "exact_library_alien");
    exact_platform plat = {{ NULL, NULL }};
    const exact_library *lib = entry(&plat);

    pthread_attr_t attr;
    pthread_attr_init(&attr);
    pthread_attr_setstacksize(&attr, 512u * 1024u);
    pthread_t th;
    if (pthread_create(&th, &attr, run_on_small_stack, (void *)lib) != 0) return 99;
    void *res = NULL;
    pthread_join(th, &res);
    pthread_attr_destroy(&attr);
    dlclose(h);
    return (int)(intptr_t)res;
}}
"#
    );

    let out = compile_and_run_c_driver(dir.path(), &driver);
    assert!(
        out.status.success(),
        "b1 512KB stack test failed ({:?}):\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn b2_scopes_cancel_race_loser_join_all_siblings_and_dropped_calls() {
    if !crate::test_compiler(Language::Alien) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app_aln = r#"(import exact_app)

(def exact-sources () -> str "raceTest, joinFailTest, dropTest, openSock, recvSock, recvLife, recvTransfer, getLog, spawnSurvives")

(def app-init () -> (pair str any) (cons "" nil))

(def- append-log ((tag str)) -> Task
  (task-do
    (st <- (state-get))
    (state-set (cons (cat (car st) tag ";") (cdr st)))
    (task-ok nil)))

(def get-log () -> Task
  (task-do
    (st <- (state-get))
    (task-ok (car st))))

(def open-sock () -> Task
  (task-do
    (sock <- (ws-connect "wss://chat.example.test/s" nil nil))
    (st <- (state-get))
    (state-set (cons (car st) sock))
    (task-ok "opened")))

(def recv-sock () -> Task
  (task-do
    (st <- (state-get))
    (m <- (ws-recv (cdr st)))
    (match m
      ((Ok msg) (task-ok (WsMsg-data msg)))
      ((Err _) (task-ok "closed")))))

(def recv-life () -> Task
  (task-do
    (ev <- (life-next))
    (task-ok (number-to-string (LifeEvent-kind ev)))))

(def recv-transfer () -> Task
  (task-do
    (ev <- (transfer-wait "t1"))
    (task-ok (TransferEv-id ev))))

;; Race: branch A waits on sleep/http/stream/ws-recv/life/transfer/ws-connect with nested task-on-drop;
;; branch B resolves immediately (or on timer). Loser must cancel and never run side effects or steal events.
(def race-test ((mode str)) -> Task
  (task-do
    (st <- (state-get))
    (let sock (cdr st))
    (let loser
      (task-on-drop (append-log "outer")
        (task-on-drop (append-log "inner")
          (cond
            ((equal mode "http")
             (task-do (_ <- (http-send (http-get "https://api.example.test/slow"))) (append-log "LEAK_HTTP") (task-ok "bad")))
            ((equal mode "stream")
             (task-do (_ <- (http-open (http-get "https://api.example.test/stream"))) (append-log "LEAK_STREAM") (task-ok "bad")))
            ((equal mode "timer")
             (task-do (_ <- (sleep 5000)) (append-log "LEAK_TIMER") (task-ok "bad")))
            ((equal mode "ws-open")
             (task-do (_ <- (ws-connect "wss://chat.example.test/loser" nil nil)) (append-log "LEAK_WSOPEN") (task-ok "bad")))
            ((equal mode "ws-recv")
             (task-do (_ <- (ws-recv sock)) (append-log "LEAK_WSRECV") (task-ok "bad")))
            ((equal mode "life")
             (task-do (_ <- (life-next)) (append-log "LEAK_LIFE") (task-ok "bad")))
            ((equal mode "transfer")
             (task-do (_ <- (transfer-wait "t1")) (append-log "LEAK_TRANSFER") (task-ok "bad")))
            (t (task-fail "E_MODE" mode))))))
    (task-race loser (task-ok "won"))))

;; Join-all failure: branch 0 fails while branches 1..5 wait on http, stream, timer, life, transfer, ws-recv.
(def join-fail-test () -> Task
  (task-do
    (st <- (state-get))
    (let sock (cdr st))
    (task-catch
      (task-join-all
        (list
          (task-on-drop (append-log "j1") (task-do (_ <- (http-send (http-get "https://api.example.test/j"))) (append-log "LEAK_JH") (task-ok "x")))
          (task-on-drop (append-log "j2") (task-do (_ <- (sleep 5000)) (append-log "LEAK_JT") (task-ok "x")))
          (task-on-drop (append-log "j3") (task-do (_ <- (life-next)) (append-log "LEAK_JL") (task-ok "x")))
          (task-on-drop (append-log "j4") (task-do (_ <- (transfer-wait "t1")) (append-log "LEAK_JTR") (task-ok "x")))
          (task-on-drop (append-log "j5") (task-do (_ <- (ws-recv sock)) (append-log "LEAK_JWS") (task-ok "x")))
          (task-fail "E_BOOM" "branch failed")))
      (lambda (e) (task-ok (AppError-code e))))))

;; Dropped call: waits on http + timer + life + transfer + ws-recv inside nested task-on-drop.
(def drop-test () -> Task
  (task-do
    (st <- (state-get))
    (let sock (cdr st))
    (task-on-drop (append-log "d_outer")
      (task-on-drop (append-log "d_inner")
        (task-join-all
          (list
            (task-do (_ <- (http-send (http-get "https://api.example.test/d"))) (append-log "LEAK_DH") (task-ok "x"))
            (task-do (_ <- (sleep 5000)) (append-log "LEAK_DT") (task-ok "x"))
            (task-do (_ <- (life-next)) (append-log "LEAK_DL") (task-ok "x"))
            (task-do (_ <- (transfer-wait "t1")) (append-log "LEAK_DTR") (task-ok "x"))
            (task-do (_ <- (ws-recv sock)) (append-log "LEAK_DWS") (task-ok "x"))))))))

;; Spawned task lives in session scope 0, so dropping its caller must NOT cancel it.
(def spawn-survives () -> Task
  (task-do
    (task-spawn
      (task-do
        (_ <- (sleep 10))
        (append-log "spawn_ran")
        (task-ok nil)))
    (sleep 5000)
    (task-ok "never")))
"#;
    let lib_path = build_alien_dylib(
        dir.path(),
        app_aln,
        &[
            "raceTest:str",
            "joinFailTest",
            "dropTest",
            "openSock",
            "recvSock",
            "recvLife",
            "recvTransfer",
            "getLog",
            "spawnSurvives",
        ],
    );
    let lib_escaped = lib_path.to_string_lossy().replace('\\', "\\\\");

    let driver = format!(
        r#"#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

static void noop_wake(void *c, uint64_t o) {{ (void)c; (void)o; }}

typedef struct {{
    int count;
    int kinds[64];
    double arg1[64];
    double arg2[64];
    char str_ans[512];
    bool got_answer;
    uint64_t ans_call;
}} TurnScan;

static int scan_work(const exact_batch *w, TurnScan *out) {{
    memset(out, 0, sizeof(*out));
    if (!w->records.data || w->records.length == 0) return 0;
    exact_val_r vr = {{ w->records.data, w->records.length, 0 }};
    uint32_t bn = 0;
    if (!exact_val_r_list(&vr, &bn)) return -1;
    for (uint32_t i = 0; i < bn; i++) {{
        uint32_t rn = 0; double kind = 0;
        if (!exact_val_r_list(&vr, &rn) || !exact_val_r_f64(&vr, &kind)) return -2;
        int k = (int)kind;
        double a1 = 0, a2 = 0;
        if (k == EXACT_ANSWER && rn == 3u) {{
            exact_str s = {{0}};
            if (!exact_val_r_f64(&vr, &a1) || !exact_val_r_str(&vr, &s)) return -3;
            out->got_answer = true;
            out->ans_call = (uint64_t)a1;
            size_t n = s.len < sizeof(out->str_ans) - 1 ? s.len : sizeof(out->str_ans) - 1;
            memcpy(out->str_ans, s.data, n); out->str_ans[n] = '\0';
        }} else {{
            for (uint32_t f = 1u; f < rn; f++) {{
                if (f == 1u && vr.pos < vr.len && vr.data[vr.pos] == EXACT_NUMBER) {{
                    exact_val_r_f64(&vr, &a1);
                }} else if (f == 2u && vr.pos < vr.len && vr.data[vr.pos] == EXACT_NUMBER) {{
                    exact_val_r_f64(&vr, &a2);
                }} else {{
                    if (!exact_val_r_skip(&vr)) return -4;
                }}
            }}
        }}
        if (out->count < 64) {{
            out->kinds[out->count] = k;
            out->arg1[out->count] = a1;
            out->arg2[out->count] = a2;
            out->count++;
        }}
    }}
    return 0;
}}

static bool has_work(const TurnScan *s, int kind) {{
    for (int i = 0; i < s->count; i++) if (s->kinds[i] == kind) return true;
    return false;
}}

static double find_work_arg(const TurnScan *s, int kind, int which) {{
    for (int i = 0; i < s->count; i++) {{
        if (s->kinds[i] == kind) return which == 1 ? s->arg1[i] : s->arg2[i];
    }}
    return -1.0;
}}

static int run_call(const exact_library *lib, void *inst, uint64_t cid,
                    const char *src, const char *str_arg, TurnScan *out) {{
    exact_buf ev; exact_buf_init(&ev);
    exact_val_w_list(&ev, 1u);
    exact_val_w_list(&ev, 5u);
    exact_val_w_f64(&ev, (double)EXACT_CALL);
    exact_val_w_f64(&ev, (double)cid);
    exact_val_w_cstr(&ev, src);
    if (str_arg) {{ exact_val_w_list(&ev, 1u); exact_val_w_cstr(&ev, str_arg); }}
    else {{ exact_val_w_list(&ev, 0u); }}
    exact_val_w_list(&ev, 0u);
    exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
    exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
    int32_t rc = lib->turn(inst, &b, &w);
    exact_buf_free(&ev);
    if (rc != 0) {{ printf("turn rc=%d on %s\n", rc, src); return 1; }}
    int sr = scan_work(&w, out);
    lib->release(inst);
    return sr;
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
    TurnScan s;
    uint64_t cid = 1;

    // Open a shared session socket first.
    if (run_call(lib, inst, cid++, "openSock", NULL, &s) != 0) return 3;
    double live_sid = find_work_arg(&s, EXACT_WS_CONNECT, 2);
    if (live_sid <= 0) return 4;
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u);
        exact_val_w_list(&ev, 4u);
        exact_val_w_f64(&ev, (double)EXACT_WS_OPENED);
        exact_val_w_f64(&ev, live_sid);
        exact_val_w_cstr(&ev, "");
        exact_val_w_list(&ev, 0u);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        if (lib->turn(inst, &b, &w) != 0) return 5;
        scan_work(&w, &s); lib->release(inst); exact_buf_free(&ev);
        if (!s.got_answer || strcmp(s.str_ans, "opened") != 0) return 6;
    }}

    // 1. Race loser tests for every wait kind.
    // 1a. http: must emit EXACT_HTTP_CANCEL and run inner;outer on-drop.
    if (run_call(lib, inst, cid++, "raceTest", "http", &s) != 0) return 10;
    if (!s.got_answer || strcmp(s.str_ans, "won") != 0) return 11;
    if (!has_work(&s, EXACT_HTTP_CANCEL)) {{ puts("race http missing HTTP_CANCEL"); return 12; }}
    double http_req = find_work_arg(&s, EXACT_HTTP_OPEN, 2);
    // Deliver late head + chunk -> must NOT trigger LEAK_HTTP.
    {{
        const uint8_t body[] = "late";
        exact_view v = {{ 99u, {{ body, 4u }} }};
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 2u);
        exact_val_w_list(&ev, 4u);
        exact_val_w_f64(&ev, (double)EXACT_HTTP_HEAD); exact_val_w_f64(&ev, http_req);
        exact_val_w_f64(&ev, 200.0); exact_val_w_list(&ev, 0u);
        exact_val_w_list(&ev, 4u);
        exact_val_w_f64(&ev, (double)EXACT_HTTP_CHUNK); exact_val_w_f64(&ev, http_req);
        exact_val_w_some(&ev); exact_val_w_f64(&ev, 0.0); exact_val_w_bool(&ev, true);
        exact_batch b = {{ {{ ev.data, ev.len }}, &v, 1u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        lib->turn(inst, &b, &w); lib->release(inst); exact_buf_free(&ev);
    }}

    // 1b. stream: must emit EXACT_HTTP_CANCEL.
    if (run_call(lib, inst, cid++, "raceTest", "stream", &s) != 0) return 13;
    if (!has_work(&s, EXACT_HTTP_CANCEL)) {{ puts("race stream missing HTTP_CANCEL"); return 14; }}

    // 1c. timer: must emit EXACT_TIMER_CLEAR.
    if (run_call(lib, inst, cid++, "raceTest", "timer", &s) != 0) return 15;
    if (!has_work(&s, EXACT_TIMER_CLEAR)) {{ puts("race timer missing TIMER_CLEAR"); return 16; }}
    double timer_id = find_work_arg(&s, EXACT_TIMER_SET, 2);
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 2u);
        exact_val_w_f64(&ev, (double)EXACT_TIMER_FIRED); exact_val_w_f64(&ev, timer_id);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        lib->turn(inst, &b, &w); lib->release(inst); exact_buf_free(&ev);
    }}

    // 1d. ws-open: must emit EXACT_WS_CLOSE for loser socket.
    if (run_call(lib, inst, cid++, "raceTest", "ws-open", &s) != 0) return 17;
    if (!has_work(&s, EXACT_WS_CLOSE)) {{ puts("race ws-open missing WS_CLOSE"); return 18; }}

    // 1e. ws-recv: loser must NOT steal next message on live_sid.
    if (run_call(lib, inst, cid++, "raceTest", "ws-recv", &s) != 0) return 19;
    if (run_call(lib, inst, cid++, "recvSock", NULL, &s) != 0) return 20;
    {{
        const uint8_t msg[] = "for-real-waiter";
        exact_view v = {{ 100u, {{ msg, 15u }} }};
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 4u);
        exact_val_w_f64(&ev, (double)EXACT_WS_MESSAGE); exact_val_w_f64(&ev, live_sid);
        exact_val_w_f64(&ev, (double)EXACT_WS_TEXT); exact_val_w_some(&ev); exact_val_w_f64(&ev, 0.0);
        exact_batch b = {{ {{ ev.data, ev.len }}, &v, 1u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        lib->turn(inst, &b, &w); scan_work(&w, &s); lib->release(inst); exact_buf_free(&ev);
        if (!s.got_answer || strcmp(s.str_ans, "for-real-waiter") != 0) {{
            printf("ws-recv stolen by race loser! got='%s'\n", s.str_ans);
            return 21;
        }}
    }}

    // 1f. life: loser must NOT steal next life event.
    if (run_call(lib, inst, cid++, "raceTest", "life", &s) != 0) return 22;
    if (run_call(lib, inst, cid++, "recvLife", NULL, &s) != 0) return 23;
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 3u);
        exact_val_w_f64(&ev, (double)EXACT_LIFE); exact_val_w_f64(&ev, (double)EXACT_LIFE_MEMORY_WARNING);
        exact_val_w_f64(&ev, 0.0);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        lib->turn(inst, &b, &w); scan_work(&w, &s); lib->release(inst); exact_buf_free(&ev);
        if (!s.got_answer || strcmp(s.str_ans, "3") != 0) {{
            printf("life-next stolen by race loser! got='%s'\n", s.str_ans);
            return 24;
        }}
    }}

    // 1g. transfer: loser must NOT steal next transfer event.
    if (run_call(lib, inst, cid++, "raceTest", "transfer", &s) != 0) return 25;
    if (run_call(lib, inst, cid++, "recvTransfer", NULL, &s) != 0) return 26;
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 9u);
        exact_val_w_f64(&ev, (double)EXACT_TRANSFER_EVENT);
        exact_val_w_cstr(&ev, "t1"); exact_val_w_f64(&ev, 2.0); exact_val_w_f64(&ev, 10.0);
        exact_val_w_none(&ev); exact_val_w_some(&ev); exact_val_w_f64(&ev, 200.0);
        exact_val_w_none(&ev); exact_val_w_list(&ev, 0u); exact_val_w_none(&ev);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        lib->turn(inst, &b, &w); scan_work(&w, &s); lib->release(inst); exact_buf_free(&ev);
        if (!s.got_answer || strcmp(s.str_ans, "t1") != 0) {{
            printf("transfer-wait stolen by race loser! got='%s'\n", s.str_ans);
            return 27;
        }}
    }}

    // 2. Failed task-join-all cancels siblings (HTTP_CANCEL, TIMER_CLEAR, life, transfer, ws-recv).
    if (run_call(lib, inst, cid++, "joinFailTest", NULL, &s) != 0) return 30;
    if (!s.got_answer || strcmp(s.str_ans, "E_BOOM") != 0) return 31;
    if (!has_work(&s, EXACT_HTTP_CANCEL) || !has_work(&s, EXACT_TIMER_CLEAR)) {{
        puts("join-all fail missing HTTP_CANCEL or TIMER_CLEAR");
        return 32;
    }}

    // 3. Dropped call cancels all waiters & runs task-on-drop in order (d_inner then d_outer).
    uint64_t drop_cid = cid++;
    if (run_call(lib, inst, drop_cid, "dropTest", NULL, &s) != 0) return 40;
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 2u);
        exact_val_w_f64(&ev, (double)EXACT_DROPPED); exact_val_w_f64(&ev, (double)drop_cid);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        lib->turn(inst, &b, &w); scan_work(&w, &s); lib->release(inst); exact_buf_free(&ev);
        if (!has_work(&s, EXACT_HTTP_CANCEL) || !has_work(&s, EXACT_TIMER_CLEAR)) {{
            puts("dropped call missing HTTP_CANCEL or TIMER_CLEAR");
            return 41;
        }}
    }}

    // Verify a subsequent recvLife still gets the event (not stolen by joinFail or dropTest).
    if (run_call(lib, inst, cid++, "recvLife", NULL, &s) != 0) return 42;
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 3u);
        exact_val_w_f64(&ev, (double)EXACT_LIFE); exact_val_w_f64(&ev, (double)EXACT_LIFE_BACKGROUND);
        exact_val_w_f64(&ev, 0.0);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        lib->turn(inst, &b, &w); scan_work(&w, &s); lib->release(inst); exact_buf_free(&ev);
        if (!s.got_answer || strcmp(s.str_ans, "2") != 0) {{
            printf("life-next stolen after join/drop! got='%s'\n", s.str_ans);
            return 43;
        }}
    }}

    // 4. Spawned task survives its caller being dropped.
    uint64_t spawn_cid = cid++;
    if (run_call(lib, inst, spawn_cid, "spawnSurvives", NULL, &s) != 0) return 50;
    double spawn_tid = -1.0;
    for (int i = 0; i < s.count; i++) {{
        if (s.kinds[i] == EXACT_TIMER_SET && s.arg1[i] == 0.0) spawn_tid = s.arg2[i];
    }}
    if (spawn_tid <= 0) {{ puts("spawn timer missing session call_id=0"); return 51; }}
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 2u);
        exact_val_w_f64(&ev, (double)EXACT_DROPPED); exact_val_w_f64(&ev, (double)spawn_cid);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        lib->turn(inst, &b, &w); lib->release(inst); exact_buf_free(&ev);
    }}
    {{
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 2u);
        exact_val_w_f64(&ev, (double)EXACT_TIMER_FIRED); exact_val_w_f64(&ev, spawn_tid);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        lib->turn(inst, &b, &w); lib->release(inst); exact_buf_free(&ev);
    }}

    // Inspect log: must contain inner;outer (in order), j1..j5, d_inner;d_outer, spawn_ran, and ZERO LEAK_.
    if (run_call(lib, inst, cid++, "getLog", NULL, &s) != 0) return 60;
    if (strstr(s.str_ans, "LEAK_") != NULL) {{
        printf("cancelled task ran side effect! log=%s\n", s.str_ans);
        return 61;
    }}
    if (strstr(s.str_ans, "inner;outer;") == NULL) {{
        printf("missing inner;outer order! log=%s\n", s.str_ans);
        return 62;
    }}
    if (strstr(s.str_ans, "d_inner;d_outer;") == NULL) {{
        printf("missing d_inner;d_outer order! log=%s\n", s.str_ans);
        return 63;
    }}
    if (strstr(s.str_ans, "spawn_ran;") == NULL) {{
        printf("spawn did not survive caller drop! log=%s\n", s.str_ans);
        return 64;
    }}

    lib->close(inst);
    dlclose(h);
    return 0;
}}
"#
    );

    let out = compile_and_run_c_driver(dir.path(), &driver);
    assert!(
        out.status.success(),
        "b2 scope cancellation test failed ({:?}):\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn b3_session_memory_level_for_10k_reconnects_drops_and_life_events() {
    if !crate::test_compiler(Language::Alien) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app_aln = r#"(import exact_app)

(def exact-sources () -> str "reconnect, waitForever")

(def reconnect () -> Task
  (task-do
    (sock <- (ws-connect "wss://chat.example.test/live" nil nil))
    (m <- (ws-recv sock))
    (match m
      ((Ok _) (task-ok "msg"))
      ((Err _) (task-ok "closed")))))

(def wait-forever () -> Task
  (task-do
    (_ <- (sleep 60000))
    (task-ok "never")))
"#;
    let lib_path = build_alien_dylib(dir.path(), app_aln, &["reconnect", "waitForever"]);
    let lib_escaped = lib_path.to_string_lossy().replace('\\', "\\\\");

    let driver = format!(
        r#"#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>
#ifdef __APPLE__
#include <mach/mach.h>
static size_t current_rss_bytes(void) {{
    struct mach_task_basic_info info;
    mach_msg_type_number_t count = MACH_TASK_BASIC_INFO_COUNT;
    if (task_info(mach_task_self(), MACH_TASK_BASIC_INFO, (task_info_t)&info, &count) == KERN_SUCCESS) {{
        return (size_t)info.resident_size;
    }}
    return 0;
}}
#else
#include <sys/resource.h>
static size_t current_rss_bytes(void) {{
    struct rusage ru;
    getrusage(RUSAGE_SELF, &ru);
    return (size_t)ru.ru_maxrss * 1024u;
}}
#endif

static void noop_wake(void *c, uint64_t o) {{ (void)c; (void)o; }}

static double first_ws_connect_id(const exact_batch *w) {{
    if (!w->records.data || !w->records.length) return -1.0;
    exact_val_r vr = {{ w->records.data, w->records.length, 0 }};
    uint32_t bn = 0;
    if (!exact_val_r_list(&vr, &bn)) return -1.0;
    for (uint32_t i = 0; i < bn; i++) {{
        uint32_t rn = 0; double k = 0;
        if (!exact_val_r_list(&vr, &rn) || !exact_val_r_f64(&vr, &k)) return -1.0;
        if ((int)k == EXACT_WS_CONNECT && rn == 6u) {{
            double call_id = 0, sid = 0;
            if (exact_val_r_f64(&vr, &call_id) && exact_val_r_f64(&vr, &sid)) return sid;
        }}
        for (uint32_t f = 1u; f < rn; f++) exact_val_r_skip(&vr);
    }}
    return -1.0;
}}

static int run_cycle(const exact_library *lib, void *inst, uint64_t *cid, int n) {{
    for (int i = 0; i < n; i++) {{
        // 1. Reconnect: call reconnect -> WS_OPENED -> WS_CLOSED -> call finishes.
        uint64_t c1 = (*cid)++;
        exact_buf ev; exact_buf_init(&ev);
        exact_val_w_list(&ev, 1u); exact_val_w_list(&ev, 5u);
        exact_val_w_f64(&ev, (double)EXACT_CALL); exact_val_w_f64(&ev, (double)c1);
        exact_val_w_cstr(&ev, "reconnect"); exact_val_w_list(&ev, 0u); exact_val_w_list(&ev, 0u);
        exact_batch b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
        exact_batch w = {{ {{ NULL, 0u }}, NULL, 0u }};
        if (lib->turn(inst, &b, &w) != 0) return 1;
        double sid = first_ws_connect_id(&w);
        lib->release(inst); exact_buf_free(&ev);
        if (sid <= 0) return 2;

        exact_buf_init(&ev);
        exact_val_w_list(&ev, 2u);
        exact_val_w_list(&ev, 4u); exact_val_w_f64(&ev, (double)EXACT_WS_OPENED);
        exact_val_w_f64(&ev, sid); exact_val_w_cstr(&ev, ""); exact_val_w_list(&ev, 0u);
        exact_val_w_list(&ev, 5u); exact_val_w_f64(&ev, (double)EXACT_WS_CLOSED);
        exact_val_w_f64(&ev, sid); exact_val_w_f64(&ev, 1000.0); exact_val_w_cstr(&ev, "bye"); exact_val_w_bool(&ev, true);
        b.records.data = ev.data; b.records.length = ev.len;
        if (lib->turn(inst, &b, &w) != 0) return 3;
        lib->release(inst); exact_buf_free(&ev);

        // 2. Dropped call.
        uint64_t c2 = (*cid)++;
        exact_buf_init(&ev);
        exact_val_w_list(&ev, 2u);
        exact_val_w_list(&ev, 5u); exact_val_w_f64(&ev, (double)EXACT_CALL);
        exact_val_w_f64(&ev, (double)c2); exact_val_w_cstr(&ev, "waitForever");
        exact_val_w_list(&ev, 0u); exact_val_w_list(&ev, 0u);
        exact_val_w_list(&ev, 2u); exact_val_w_f64(&ev, (double)EXACT_DROPPED);
        exact_val_w_f64(&ev, (double)c2);
        b.records.data = ev.data; b.records.length = ev.len;
        if (lib->turn(inst, &b, &w) != 0) return 4;
        lib->release(inst); exact_buf_free(&ev);

        // 3. Unsolicited life event + unsolicited transfer event.
        exact_buf_init(&ev);
        exact_val_w_list(&ev, 2u);
        exact_val_w_list(&ev, 3u); exact_val_w_f64(&ev, (double)EXACT_LIFE);
        exact_val_w_f64(&ev, (double)((i & 1) ? EXACT_LIFE_FOREGROUND : EXACT_LIFE_BACKGROUND));
        exact_val_w_f64(&ev, 0.0);
        exact_val_w_list(&ev, 9u); exact_val_w_f64(&ev, (double)EXACT_TRANSFER_EVENT);
        exact_val_w_cstr(&ev, "t-unsolicited"); exact_val_w_f64(&ev, 1.0); exact_val_w_f64(&ev, (double)i);
        exact_val_w_none(&ev); exact_val_w_none(&ev); exact_val_w_none(&ev);
        exact_val_w_list(&ev, 0u); exact_val_w_none(&ev);
        b.records.data = ev.data; b.records.length = ev.len;
        if (lib->turn(inst, &b, &w) != 0) return 5;
        lib->release(inst); exact_buf_free(&ev);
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

    uint64_t cid = 1;
    if (run_cycle(lib, inst, &cid, 1000) != 0) return 10;
    size_t rss_after_1k = current_rss_bytes();
    if (run_cycle(lib, inst, &cid, 10000) != 0) return 11;
    size_t rss_after_11k = current_rss_bytes();
    long long delta = (long long)rss_after_11k - (long long)rss_after_1k;
    printf("rss_1k=%zu rss_11k=%zu delta=%lld\n", rss_after_1k, rss_after_11k, delta);

    lib->close(inst);
    dlclose(h);
    // 10,000 cycles must not retain per-cycle structures (> 2 MiB growth indicates a leak).
    if (delta > 2 * 1024 * 1024) return 20;
    return 0;
}}
"#
    );

    let out = compile_and_run_c_driver(dir.path(), &driver);
    assert!(
        out.status.success(),
        "b3 session leak test failed ({:?}):\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}
