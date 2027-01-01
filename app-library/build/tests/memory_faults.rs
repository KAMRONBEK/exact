//! Pre-fix and regression tests for Section B2 and Section C (C1-C6) faults of C, C++,
//! Laser S, and Blood (LLP 1279 step 6d, second pass).
#![cfg(unix)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Apple's compiler has no leak detector.
const ASAN_OPTIONS: &str = if cfg!(target_os = "linux") {
    "detect_leaks=1:abort_on_error=1"
} else {
    "detect_leaks=0:abort_on_error=1"
};

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn compile_and_run(
    compiler: &str,
    args: &[&str],
    includes: &[PathBuf],
    src_name: &str,
    src: &str,
    label: &str,
) {
    let dir = tempfile::tempdir().unwrap();
    let src_path = dir.path().join(src_name);
    let bin_path = dir.path().join("test_bin");
    fs::write(&src_path, src).unwrap();

    let mut cmd = Command::new(compiler);
    cmd.args(args);
    for inc in includes {
        cmd.arg("-I").arg(inc);
    }
    cmd.arg(&src_path).args(["-lpthread", "-o"]).arg(&bin_path);
    let cc = cmd.output().unwrap();
    assert!(
        cc.status.success(),
        "{label} compile failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let out = Command::new(&bin_path)
        .env("ASAN_OPTIONS", ASAN_OPTIONS)
        .env("TSAN_OPTIONS", "halt_on_error=1")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{label} failed (exit {:?}):\nstdout:\n{}\nstderr:\n{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn b2_cpp_connect_binds_socket_to_call_id() {
    let root = repo_root();
    let src = r#"
#include "exact_app.hpp"
#include <cstdio>
#include <cstdlib>

struct App {
    std::optional<exact::socket::Socket> kept;
    exact::Task<std::string> open_ws() {
        kept = co_await exact::socket::connect("wss://chat.test/live");
        co_return "opened";
    }
};

static void noop_wake(void *, uint64_t) {}

static bool dispatch(void *raw_state, exact_call *call, exact_str, exact_val_r *, const exact_view *, size_t) {
    auto *st = static_cast<exact::detail::CppRtState *>(raw_state);
    auto *app = static_cast<App *>(st->user_app);
    exact::detail::run_call_task<std::string>(call, app->open_ws());
    return true;
}

static void run_batch(exact_runtime *rt, const exact_buf *ev, exact_batch *w) {
    exact_batch in{};
    in.records.data = ev->data;
    in.records.length = ev->len;
    if (exact::detail::guarded_turn(rt, &in, w) != 0) abort();
}

int main() {
    exact_host host{ 1u, nullptr, noop_wake };
    exact_hooks_ h{};
    h.app_size = sizeof(exact::detail::CppRtState);
    h.app_open = &exact::detail::cpp_app_open<App>;
    h.app_close = &exact::detail::cpp_app_close;
    h.dispatch = &dispatch;
    auto *rt = static_cast<exact_runtime *>(exact::detail::guarded_open(&host, h));
    if (!rt) return 1;

    // 1. OPENED
    exact_buf b; exact_buf_init(&b);
    exact_val_w_list(&b, 1u);
    exact_val_w_list(&b, 2u);
    exact_val_w_f64(&b, (double)EXACT_OPENED);
    exact_val_w_bool(&b, false);
    exact_batch w{};
    run_batch(rt, &b, &w);
    exact::detail::guarded_release(rt);
    exact_buf_free(&b);

    // 2. CALL(id=7)
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u);
    exact_val_w_list(&b, 5u);
    exact_val_w_f64(&b, (double)EXACT_CALL);
    exact_val_w_f64(&b, 7.0);
    exact_val_w_cstr(&b, "open_ws");
    exact_val_w_list(&b, 0u);
    exact_val_w_list(&b, 0u);
    run_batch(rt, &b, &w);
    exact::detail::guarded_release(rt);
    exact_buf_free(&b);

    if (!rt->net || !rt->net->sockets) {
        fprintf(stderr, "no connecting socket registered\n");
        exact::detail::guarded_close(rt);
        return 2;
    }
    uint64_t sid = rt->net->sockets->sock_id;
    uint64_t cid_while_connecting = rt->net->sockets->call_id;
    if (cid_while_connecting != 7u) {
        fprintf(stderr, "connecting socket call_id=%llu, expected 7 (not EXACT_SESSION)\n",
                (unsigned long long)cid_while_connecting);
        exact::detail::guarded_close(rt);
        return 3;
    }

    // 3. WS_OPENED moves socket to EXACT_SESSION
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u);
    exact_val_w_list(&b, 4u);
    exact_val_w_f64(&b, (double)EXACT_WS_OPENED);
    exact_val_w_f64(&b, (double)sid);
    exact_val_w_cstr(&b, "");
    exact_val_w_list(&b, 0u);
    run_batch(rt, &b, &w);
    exact::detail::guarded_release(rt);
    exact_buf_free(&b);

    if (!rt->net || !rt->net->sockets || rt->net->sockets->call_id != EXACT_SESSION) {
        fprintf(stderr, "opened socket call_id=%llu, expected EXACT_SESSION\n",
                (unsigned long long)(rt->net && rt->net->sockets ? rt->net->sockets->call_id : 999u));
        exact::detail::guarded_close(rt);
        return 4;
    }
    exact::detail::guarded_close(rt);
    return 0;
}
"#;
    compile_and_run(
        "clang++",
        &[
            "-std=c++20",
            "-fsanitize=address",
            "-fno-omit-frame-pointer",
            "-g",
            "-Wno-unused-function",
        ],
        &[
            root.join("app-library/abi/include"),
            root.join("app-library/c"),
            root.join("app-library/cpp"),
        ],
        "b2_connect.cpp",
        src,
        "B2 C++ connect call_id",
    );
}

#[test]
fn c1_cpp_dropped_waiter_no_uaf_and_error_reaches_all_waiters() {
    let root = repo_root();
    let src = r#"
#include "exact_app.hpp"
#include <cstdio>
#include <cstdlib>

struct App {
    std::optional<exact::socket::Socket> kept;

    static exact::Task<std::optional<exact::socket::Message>> recv_once(const exact::socket::Socket *s) {
        co_return co_await s->recv();
    }

    static exact::Task<std::string> recv_err_code(const exact::socket::Socket *s) {
        auto r = co_await exact::try_(recv_once(s));
        if (r.is_err()) co_return r.error().code_str();
        co_return "none";
    }

    exact::Task<std::string> run_uaf_check() {
        kept = co_await exact::socket::connect("wss://chat.test/live");
        (void)co_await exact::timeout(1, recv_once(&(*kept)));
        co_return "timed_out";
    }

    exact::Task<std::string> run_two_waiters_err() {
        auto s = co_await exact::socket::connect("wss://chat.test/live");
        auto [e1, e2] = co_await exact::join(recv_err_code(&s), recv_err_code(&s));
        co_return e1 + "|" + e2;
    }
};

static void noop_wake(void *, uint64_t) {}

static bool dispatch(void *raw_state, exact_call *call, exact_str source, exact_val_r *, const exact_view *, size_t) {
    auto *st = static_cast<exact::detail::CppRtState *>(raw_state);
    auto *app = static_cast<App *>(st->user_app);
    if (exact_str_eq_cstr(source, "uaf")) {
        exact::detail::run_call_task<std::string>(call, app->run_uaf_check());
        return true;
    }
    if (exact_str_eq_cstr(source, "two_err")) {
        exact::detail::run_call_task<std::string>(call, app->run_two_waiters_err());
        return true;
    }
    return false;
}

static void run_turn(exact_runtime *rt, const exact_buf *ev, const exact_view *views, size_t nviews, exact_batch *w) {
    exact_batch in{};
    in.records.data = ev->data;
    in.records.length = ev->len;
    in.views = views;
    in.view_count = nviews;
    if (exact::detail::guarded_turn(rt, &in, w) != 0) abort();
}

static bool extract_answer_str(const exact_batch *w, std::string *out) {
    exact_val_r r{ w->records.data, w->records.length, 0u };
    uint32_t wc = 0u;
    if (!exact_val_r_list(&r, &wc)) return false;
    for (uint32_t i = 0; i < wc; i++) {
        uint32_t fc = 0u; double kind = 0.0;
        if (!exact_val_r_list(&r, &fc) || fc < 1u || !exact_val_r_f64(&r, &kind)) return false;
        if ((int)kind == EXACT_ANSWER && fc == 3u) {
            double cid = 0.0; exact_str s{};
            if (!exact_val_r_f64(&r, &cid) || !exact_val_r_str(&r, &s)) return false;
            out->assign(s.data ? s.data : "", s.len);
            return true;
        }
        for (uint32_t j = 1u; j < fc; j++) if (!exact_val_r_skip(&r)) return false;
    }
    return false;
}

int main() {
    exact_host host{ 1u, nullptr, noop_wake };
    exact_hooks_ h{};
    h.app_size = sizeof(exact::detail::CppRtState);
    h.app_open = &exact::detail::cpp_app_open<App>;
    h.app_close = &exact::detail::cpp_app_close;
    h.dispatch = &dispatch;
    auto *rt = static_cast<exact_runtime *>(exact::detail::guarded_open(&host, h));

    exact_buf b; exact_batch w{};
    // OPENED
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u); exact_val_w_list(&b, 2u);
    exact_val_w_f64(&b, (double)EXACT_OPENED); exact_val_w_bool(&b, false);
    run_turn(rt, &b, nullptr, 0u, &w); exact::detail::guarded_release(rt); exact_buf_free(&b);

    // Part A: uaf check
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u); exact_val_w_list(&b, 5u);
    exact_val_w_f64(&b, (double)EXACT_CALL); exact_val_w_f64(&b, 1.0);
    exact_val_w_cstr(&b, "uaf"); exact_val_w_list(&b, 0u); exact_val_w_list(&b, 0u);
    run_turn(rt, &b, nullptr, 0u, &w); exact::detail::guarded_release(rt); exact_buf_free(&b);

    uint64_t sid = rt->net->sockets->sock_id;
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u); exact_val_w_list(&b, 4u);
    exact_val_w_f64(&b, (double)EXACT_WS_OPENED); exact_val_w_f64(&b, (double)sid);
    exact_val_w_cstr(&b, ""); exact_val_w_list(&b, 0u);
    run_turn(rt, &b, nullptr, 0u, &w); exact::detail::guarded_release(rt); exact_buf_free(&b);

    // Fire timeout timer -> destroys RecvAwaitable frame while kept socket lives
    uint64_t tid = rt->svc->timers->timer_id;
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u); exact_val_w_list(&b, 2u);
    exact_val_w_f64(&b, (double)EXACT_TIMER_FIRED); exact_val_w_f64(&b, (double)tid);
    run_turn(rt, &b, nullptr, 0u, &w); exact::detail::guarded_release(rt); exact_buf_free(&b);

    // Deliver WS_MESSAGE to kept socket: must NOT UAF on destroyed RecvAwaitable!
    const char *msg = "late";
    exact_view mv{ 10u, { (const uint8_t *)msg, 4u } };
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u); exact_val_w_list(&b, 4u);
    exact_val_w_f64(&b, (double)EXACT_WS_MESSAGE); exact_val_w_f64(&b, (double)sid);
    exact_val_w_f64(&b, (double)EXACT_WS_TEXT); exact_val_w_some(&b); exact_val_w_f64(&b, 0.0);
    run_turn(rt, &b, &mv, 1u, &w); exact::detail::guarded_release(rt); exact_buf_free(&b);

    // Part B: two waiters on one socket both receive failure
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u); exact_val_w_list(&b, 5u);
    exact_val_w_f64(&b, (double)EXACT_CALL); exact_val_w_f64(&b, 2.0);
    exact_val_w_cstr(&b, "two_err"); exact_val_w_list(&b, 0u); exact_val_w_list(&b, 0u);
    run_turn(rt, &b, nullptr, 0u, &w); exact::detail::guarded_release(rt); exact_buf_free(&b);

    uint64_t sid2 = rt->net->sockets->sock_id;
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u); exact_val_w_list(&b, 4u);
    exact_val_w_f64(&b, (double)EXACT_WS_OPENED); exact_val_w_f64(&b, (double)sid2);
    exact_val_w_cstr(&b, ""); exact_val_w_list(&b, 0u);
    run_turn(rt, &b, nullptr, 0u, &w); exact::detail::guarded_release(rt); exact_buf_free(&b);

    // Fail the socket: both waiters must receive E_SOCKET
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u); exact_val_w_list(&b, 6u);
    exact_val_w_f64(&b, (double)EXACT_WS_FAILED); exact_val_w_f64(&b, (double)sid2);
    exact_val_w_f64(&b, (double)EXACT_NET_ERR_NO_CONNECTION); exact_val_w_cstr(&b, "lost");
    exact_val_w_none(&b); exact_val_w_list(&b, 0u);
    run_turn(rt, &b, nullptr, 0u, &w);
    std::string ans;
    bool got = extract_answer_str(&w, &ans);
    exact::detail::guarded_release(rt); exact_buf_free(&b);
    exact::detail::guarded_close(rt);

    if (!got || ans != "E_SOCKET|E_SOCKET") {
        fprintf(stderr, "expected two waiters to both get E_SOCKET, got=%d ans='%s'\n", (int)got, ans.c_str());
        return 5;
    }
    return 0;
}
"#;
    compile_and_run(
        "clang++",
        &[
            "-std=c++20",
            "-fsanitize=address",
            "-fno-omit-frame-pointer",
            "-g",
            "-Wno-unused-function",
        ],
        &[
            root.join("app-library/abi/include"),
            root.join("app-library/c"),
            root.join("app-library/cpp"),
        ],
        "c1_waitlist.cpp",
        src,
        "C1 C++ WaitList UAF and broadcast error",
    );
}

#[test]
fn c2_cpp_timeout_single_turn_value_wins() {
    let root = repo_root();
    let src = r#"
#include "exact_app.hpp"
#include <cstdio>
#include <cstdlib>

struct App {
    static exact::Task<std::optional<std::vector<uint8_t>>> chunk_task(exact::http::StreamReply *r) {
        co_return co_await r->chunk();
    }
    exact::Task<std::string> race() {
        auto reply = co_await exact::http::get("https://api.test/").open();
        auto r = co_await exact::timeout(1, chunk_task(&reply));
        if (r.is_err()) co_return r.error();
        if (!r.value()) co_return "eof";
        co_return std::string(reinterpret_cast<const char *>(r.value()->data()), r.value()->size());
    }
};

static void noop_wake(void *, uint64_t) {}
static bool dispatch(void *raw_state, exact_call *call, exact_str, exact_val_r *, const exact_view *, size_t) {
    auto *st = static_cast<exact::detail::CppRtState *>(raw_state);
    auto *app = static_cast<App *>(st->user_app);
    exact::detail::run_call_task<std::string>(call, app->race());
    return true;
}

static void run_turn(exact_runtime *rt, const exact_buf *ev, const exact_view *views, size_t nviews, exact_batch *w) {
    exact_batch in{};
    in.records.data = ev->data;
    in.records.length = ev->len;
    in.views = views;
    in.view_count = nviews;
    if (exact::detail::guarded_turn(rt, &in, w) != 0) abort();
}

int main() {
    exact_host host{ 1u, nullptr, noop_wake };
    exact_hooks_ h{};
    h.app_size = sizeof(exact::detail::CppRtState);
    h.app_open = &exact::detail::cpp_app_open<App>;
    h.app_close = &exact::detail::cpp_app_close;
    h.dispatch = &dispatch;
    auto *rt = static_cast<exact_runtime *>(exact::detail::guarded_open(&host, h));

    exact_buf b; exact_batch w{};
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u); exact_val_w_list(&b, 2u);
    exact_val_w_f64(&b, (double)EXACT_OPENED); exact_val_w_bool(&b, false);
    run_turn(rt, &b, nullptr, 0u, &w); exact::detail::guarded_release(rt); exact_buf_free(&b);

    exact_buf_init(&b);
    exact_val_w_list(&b, 1u); exact_val_w_list(&b, 5u);
    exact_val_w_f64(&b, (double)EXACT_CALL); exact_val_w_f64(&b, 1.0);
    exact_val_w_cstr(&b, "race"); exact_val_w_list(&b, 0u); exact_val_w_list(&b, 0u);
    run_turn(rt, &b, nullptr, 0u, &w); exact::detail::guarded_release(rt); exact_buf_free(&b);

    uint64_t req_id = rt->net->streams->req_id;
    // Send HEAD -> starts timeout(1, chunk_task)
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u); exact_val_w_list(&b, 4u);
    exact_val_w_f64(&b, (double)EXACT_HTTP_HEAD); exact_val_w_f64(&b, (double)req_id);
    exact_val_w_f64(&b, 200.0); exact_val_w_list(&b, 0u);
    run_turn(rt, &b, nullptr, 0u, &w); exact::detail::guarded_release(rt); exact_buf_free(&b);

    uint64_t tid = rt->svc->timers->timer_id;
    // Send BOTH TIMER_FIRED (first!) and HTTP_CHUNK ("in time") in ONE turn!
    const char *txt = "in time";
    exact_view cv{ 20u, { (const uint8_t *)txt, 7u } };
    exact_buf_init(&b);
    exact_val_w_list(&b, 2u);
    // Event 1: TIMER_FIRED
    exact_val_w_list(&b, 2u);
    exact_val_w_f64(&b, (double)EXACT_TIMER_FIRED);
    exact_val_w_f64(&b, (double)tid);
    // Event 2: HTTP_CHUNK
    exact_val_w_list(&b, 4u);
    exact_val_w_f64(&b, (double)EXACT_HTTP_CHUNK);
    exact_val_w_f64(&b, (double)req_id);
    exact_val_w_some(&b); exact_val_w_f64(&b, 0.0);
    exact_val_w_bool(&b, true);
    run_turn(rt, &b, &cv, 1u, &w);

    exact_val_r r{ w.records.data, w.records.length, 0u };
    uint32_t wc = 0u;
    std::string ans;
    std::string fail_code;
    if (exact_val_r_list(&r, &wc)) {
        for (uint32_t i = 0; i < wc; i++) {
            uint32_t fc = 0u; double kind = 0.0;
            if (!exact_val_r_list(&r, &fc) || !exact_val_r_f64(&r, &kind)) break;
            if ((int)kind == EXACT_ANSWER && fc == 3u) {
                double cid = 0.0; exact_str s{};
                exact_val_r_f64(&r, &cid); exact_val_r_str(&r, &s);
                ans.assign(s.data, s.len);
            } else if ((int)kind == EXACT_FAIL && fc == 4u) {
                double cid = 0.0; exact_str c{}, m{};
                exact_val_r_f64(&r, &cid); exact_val_r_str(&r, &c); exact_val_r_str(&r, &m);
                fail_code.assign(c.data, c.len);
            } else {
                for (uint32_t j = 1u; j < fc; j++) exact_val_r_skip(&r);
            }
        }
    }
    exact::detail::guarded_release(rt); exact_buf_free(&b);
    exact::detail::guarded_close(rt);

    if (ans != "in time") {
        fprintf(stderr, "expected answer 'in time', got ans='%s' fail='%s'\n", ans.c_str(), fail_code.c_str());
        return 2;
    }
    return 0;
}
"#;
    compile_and_run(
        "clang++",
        &[
            "-std=c++20",
            "-fsanitize=address",
            "-fno-omit-frame-pointer",
            "-g",
            "-Wno-unused-function",
        ],
        &[
            root.join("app-library/abi/include"),
            root.join("app-library/c"),
            root.join("app-library/cpp"),
        ],
        "c2_timeout.cpp",
        src,
        "C2 C++ single-turn timeout value wins",
    );
}

#[test]
fn c3_cpp_main_thread_cancel_tsan() {
    let root = repo_root();
    let src = r#"
#include "exact_app.hpp"
#include <cstdio>
#include <cstdlib>
#include <thread>

struct App {
    exact::Task<std::string> probe() {
        int v = co_await exact::platform::main_thread([](exact::platform::Platform p) -> int {
            return static_cast<int>(p.kind()) + 41;
        });
        co_return std::to_string(v);
    }
};

static void noop_wake(void *, uint64_t) {}
static bool dispatch(void *raw_state, exact_call *call, exact_str, exact_val_r *, const exact_view *, size_t) {
    auto *st = static_cast<exact::detail::CppRtState *>(raw_state);
    auto *app = static_cast<App *>(st->user_app);
    exact::detail::run_call_task<std::string>(call, app->probe());
    return true;
}

static bool take_main_closure(const exact_batch *w, exact_main_closure *out) {
    exact_val_r r{ w->records.data, w->records.length, 0u };
    uint32_t wc = 0u;
    if (!exact_val_r_list(&r, &wc)) return false;
    for (uint32_t i = 0; i < wc; i++) {
        uint32_t fc = 0u; double kind = 0.0;
        if (!exact_val_r_list(&r, &fc) || !exact_val_r_f64(&r, &kind)) return false;
        if ((int)kind == EXACT_PLATFORM_MAIN && fc == 4u) {
            double cid = 0.0, req = 0.0, place = 0.0;
            exact_val_r_f64(&r, &cid); exact_val_r_f64(&r, &req); exact_val_r_f64(&r, &place);
            const exact_view &v = w->views[(size_t)place];
            memcpy(out, v.bytes.data, sizeof(*out));
            return true;
        }
        for (uint32_t j = 1u; j < fc; j++) exact_val_r_skip(&r);
    }
    return false;
}

int main() {
    exact_host host{ 1u, nullptr, noop_wake };
    exact_hooks_ h{};
    h.app_size = sizeof(exact::detail::CppRtState);
    h.app_open = &exact::detail::cpp_app_open<App>;
    h.app_close = &exact::detail::cpp_app_close;
    h.dispatch = &dispatch;
    auto *rt = static_cast<exact_runtime *>(exact::detail::guarded_open(&host, h));

    exact_buf b; exact_batch in{}, w{};
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u); exact_val_w_list(&b, 2u);
    exact_val_w_f64(&b, (double)EXACT_OPENED); exact_val_w_bool(&b, false);
    in.records = { b.data, b.len };
    exact::detail::guarded_turn(rt, &in, &w); exact::detail::guarded_release(rt); exact_buf_free(&b);

    for (int iter = 0; iter < 50; iter++) {
        double cid = (double)(iter + 1);
        exact_buf_init(&b);
        exact_val_w_list(&b, 1u); exact_val_w_list(&b, 5u);
        exact_val_w_f64(&b, (double)EXACT_CALL); exact_val_w_f64(&b, cid);
        exact_val_w_cstr(&b, "probe"); exact_val_w_list(&b, 0u); exact_val_w_list(&b, 0u);
        in = {}; in.records = { b.data, b.len };
        exact::detail::guarded_turn(rt, &in, &w);
        exact_main_closure mc{};
        if (!take_main_closure(&w, &mc)) return 2;
        exact::detail::guarded_release(rt); exact_buf_free(&b);

        // Race main thread running closure against turn thread dropping call!
        std::thread main_th([mc]() {
            exact_platform_handles handles{};
            handles.platform_kind = EXACT_PLATFORM_MACOS;
            mc.run(mc.user_data, &handles);
        });
        exact_buf_init(&b);
        exact_val_w_list(&b, 1u); exact_val_w_list(&b, 2u);
        exact_val_w_f64(&b, (double)EXACT_DROPPED); exact_val_w_f64(&b, cid);
        in = {}; in.records = { b.data, b.len };
        exact::detail::guarded_turn(rt, &in, &w);
        exact::detail::guarded_release(rt); exact_buf_free(&b);
        main_th.join();
    }

    exact::detail::guarded_close(rt);
    return 0;
}
"#;
    compile_and_run(
        "clang++",
        &[
            "-std=c++20",
            "-fsanitize=thread",
            "-fno-omit-frame-pointer",
            "-g",
            "-Wno-unused-function",
        ],
        &[
            root.join("app-library/abi/include"),
            root.join("app-library/c"),
            root.join("app-library/cpp"),
        ],
        "c3_cpp_tsan.cpp",
        src,
        "C3 C++ MainThreadAwaitable TSan cancel race",
    );
}

#[test]
fn c4_laser_life_event_second_turn_asan() {
    let root = repo_root();
    // 1. Laser S C4: life_on_event across two turns under ASan
    let laser_c4 = r#"
#include "exact_laser_bridge.h"
#include <stdio.h>
#include <stdlib.h>

static const exact_sch_table exact_lsr_schema_ = { NULL, 0u };
static const exact_sch_table *exact_lsr_schema_ptr_(void) { return &exact_lsr_schema_; }

static int g_life_events = 0;
static void exact_lsr_dispatch_http_(void *a, uint64_t c, uint64_t t, uint64_t x, uint64_t r, uint32_t s, bool o) { (void)a;(void)c;(void)t;(void)x;(void)r;(void)s;(void)o; }
static void exact_lsr_dispatch_drop_(void *a, uint64_t t, uint64_t x) { (void)a;(void)t;(void)x; }
static void exact_lsr_dispatch_timer_(void *a, uint64_t c, uint64_t id, uint64_t t, uint64_t x) { (void)a;(void)c;(void)id;(void)t;(void)x; }
static void exact_lsr_dispatch_life_(void *a, uint64_t rt, uint32_t k, uint64_t tid, uint64_t t, uint64_t x) {
    (void)a; (void)rt; (void)tid;
    if (t == 77u && x == 88u && (k == EXACT_LIFE_FOREGROUND || k == EXACT_LIFE_BACKGROUND)) g_life_events++;
}
static void exact_lsr_dispatch_service_(void *a, uint64_t c, uint64_t t, uint64_t x, uint64_t r, uint64_t id, uint64_t rem, bool o, bool hd, bool hr) { (void)a;(void)c;(void)t;(void)x;(void)r;(void)id;(void)rem;(void)o;(void)hd;(void)hr; }
static void exact_lsr_dispatch_http_stream_(void *a, uint64_t c, uint64_t r, uint32_t k, uint32_t f, uint64_t h, uint64_t x, uint64_t y, uint64_t t, uint64_t z) { (void)a;(void)c;(void)r;(void)k;(void)f;(void)h;(void)x;(void)y;(void)t;(void)z; }
static void exact_lsr_dispatch_transfer_(void *a, uint64_t c, uint64_t t, uint64_t x, uint32_t k, uint64_t h, bool o) { (void)a;(void)c;(void)t;(void)x;(void)k;(void)h;(void)o; }
static void exact_lsr_dispatch_ws_(void *a, uint64_t rt, uint64_t s, uint32_t k, uint32_t c, uint64_t h, uint64_t t, uint64_t x) { (void)a;(void)rt;(void)s;(void)k;(void)c;(void)h;(void)t;(void)x; }
static void exact_lsr_dispatch_package_(void *a, uint64_t rt, uint64_t c, uint64_t t, uint64_t x, uint32_t ek, uint64_t r, bool o) { (void)a;(void)rt;(void)c;(void)t;(void)x;(void)ek;(void)r;(void)o; }
static void exact_lsr_dispatch_file_change_(void *a, uint64_t rt, uint64_t w, uint32_t k, const uint8_t *p, uint32_t n, uint64_t t, uint64_t x) { (void)a;(void)rt;(void)w;(void)k;(void)p;(void)n;(void)t;(void)x; }
static uint64_t exact_lsr_dispatch_on_main_(uint32_t pk, uint64_t a, uint64_t b, uint64_t c, uint64_t d, uint64_t e, uint64_t f, uint64_t g, uint64_t h, uint64_t i, uint64_t j, uint64_t w, uint64_t v, uint64_t t, uint64_t x) { (void)a;(void)b;(void)c;(void)d;(void)e;(void)f;(void)g;(void)h;(void)i;(void)j;(void)w;(void)v;(void)t;(void)x; return (uint64_t)pk; }
static void exact_lsr_dispatch_platform_(void *a, uint64_t c, uint64_t t, uint64_t x, uint64_t r, bool o) { (void)a;(void)c;(void)t;(void)x;(void)r;(void)o; }
static void exact_lsr_dispatch_stream_demand_(void *a, uint64_t c, uint32_t cr, uint64_t t, uint64_t x) { (void)a;(void)c;(void)cr;(void)t;(void)x; }
static void exact_lsr_dispatch_wake_(void *a, uint64_t rt, uint64_t t, uint64_t x) { (void)a;(void)rt;(void)t;(void)x; }

static void noop_wake(void *c, uint64_t o) { (void)c; (void)o; }
static void app_open(void *app, exact_runtime *rt) {
    (void)app;
    exact_lsr_life_on_event((uint64_t)(uintptr_t)rt, 77u, 88u);
}

int main(void) {
    exact_host host = { 1u, NULL, noop_wake };
    exact_hooks_ h; memset(&h, 0, sizeof(h));
    h.app_size = 16u;
    h.app_open = app_open;
    exact_runtime *rt = (exact_runtime *)exact_rt_open_(&host, h);
    exact_buf b; exact_batch in, w;

    // Turn 1: OPENED + LIFE(FOREGROUND)
    exact_buf_init(&b);
    exact_val_w_list(&b, 2u);
    exact_val_w_list(&b, 2u); exact_val_w_f64(&b, (double)EXACT_OPENED); exact_val_w_bool(&b, false);
    exact_val_w_list(&b, 3u); exact_val_w_f64(&b, (double)EXACT_LIFE); exact_val_w_f64(&b, (double)EXACT_LIFE_FOREGROUND); exact_val_w_f64(&b, 0.0);
    memset(&in, 0, sizeof(in)); in.records.data = b.data; in.records.length = b.len;
    exact_rt_turn_(rt, &in, &w); exact_rt_release_(rt); exact_buf_free(&b);

    // Turn 2: LIFE(BACKGROUND) -> reads exact_lsr_cb_ after turn 1 cleared arena!
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u);
    exact_val_w_list(&b, 3u); exact_val_w_f64(&b, (double)EXACT_LIFE); exact_val_w_f64(&b, (double)EXACT_LIFE_BACKGROUND); exact_val_w_f64(&b, 0.0);
    memset(&in, 0, sizeof(in)); in.records.data = b.data; in.records.length = b.len;
    exact_rt_turn_(rt, &in, &w); exact_rt_release_(rt); exact_buf_free(&b);

    exact_rt_close_(rt);
    if (g_life_events != 2) {
        fprintf(stderr, "expected 2 life events, got %d\n", g_life_events);
        return 2;
    }
    return 0;
}
"#;
    compile_and_run(
        "clang",
        &[
            "-std=gnu11", // sigsetjmp, which strict C hides on Linux
            "-fsanitize=address",
            "-fno-omit-frame-pointer",
            "-g",
            "-Wno-unused-function",
        ],
        &[
            root.join("app-library/abi/include"),
            root.join("app-library/c"),
            root.join("app-library/laser"),
        ],
        "c4_laser_life.c",
        laser_c4,
        "C4 Laser S life_on_event arena UAF",
    );
}

#[test]
fn c4_blood_life_event_second_turn_asan() {
    let root = repo_root();
    // 2. Blood C4: life_on_event across two turns under ASan
    let blood_c4 = r#"
#include "exact_blood_bridge.h"
int32_t exact_blood_last_trap_code(void) { return 0; }
#include <stdio.h>
#include <stdlib.h>

static const exact_sch_table exact_bld_schema_ = { NULL, 0u };
static const exact_sch_table *exact_bld_schema_ptr_(void) { return &exact_bld_schema_; }

static int g_life_events = 0;
static void exact_bld_dispatch_http_(exact_bld_app_box_ *a, uint64_t c, uint64_t t, uint64_t x, uint64_t r, uint32_t s, bool o) { (void)a;(void)c;(void)t;(void)x;(void)r;(void)s;(void)o; }
static void exact_bld_dispatch_drop_(exact_bld_app_box_ *a, uint64_t t, uint64_t x) { (void)a;(void)t;(void)x; }
static void exact_bld_dispatch_timer_(exact_bld_app_box_ *a, uint64_t c, uint64_t id, uint64_t t, uint64_t x) { (void)a;(void)c;(void)id;(void)t;(void)x; }
static void exact_bld_dispatch_life_(exact_bld_app_box_ *a, uint64_t rt, uint32_t k, uint64_t tid, uint64_t t, uint64_t x) {
    (void)a; (void)rt; (void)tid;
    if (t == 77u && x == 88u && (k == EXACT_LIFE_FOREGROUND || k == EXACT_LIFE_BACKGROUND)) g_life_events++;
}
static void exact_bld_dispatch_service_(exact_bld_app_box_ *a, uint64_t c, uint64_t t, uint64_t x, uint64_t r, uint64_t id, uint64_t rem, bool o, bool hd, bool hr) { (void)a;(void)c;(void)t;(void)x;(void)r;(void)id;(void)rem;(void)o;(void)hd;(void)hr; }
static void exact_bld_dispatch_http_stream_(exact_bld_app_box_ *a, uint64_t c, uint64_t r, uint32_t k, uint32_t f, uint64_t h, uint64_t x, uint64_t y, uint64_t t, uint64_t z) { (void)a;(void)c;(void)r;(void)k;(void)f;(void)h;(void)x;(void)y;(void)t;(void)z; }
static void exact_bld_dispatch_transfer_(exact_bld_app_box_ *a, uint64_t c, uint64_t t, uint64_t x, uint32_t k, uint64_t h, bool o) { (void)a;(void)c;(void)t;(void)x;(void)k;(void)h;(void)o; }
static void exact_bld_dispatch_ws_(exact_bld_app_box_ *a, uint64_t rt, uint64_t s, uint32_t k, uint32_t c, uint64_t h, uint64_t t, uint64_t x) { (void)a;(void)rt;(void)s;(void)k;(void)c;(void)h;(void)t;(void)x; }
static void exact_bld_dispatch_package_(exact_bld_app_box_ *a, uint64_t rt, uint64_t c, uint64_t t, uint64_t x, uint32_t ek, uint64_t r, bool o) { (void)a;(void)rt;(void)c;(void)t;(void)x;(void)ek;(void)r;(void)o; }
static void exact_bld_dispatch_file_change_(exact_bld_app_box_ *a, uint64_t rt, uint64_t w, uint32_t k, const uint8_t *p, size_t n, uint64_t t, uint64_t x) { (void)a;(void)rt;(void)w;(void)k;(void)p;(void)n;(void)t;(void)x; }
static uint64_t exact_bld_dispatch_on_main_(uint32_t pk, uint64_t a, uint64_t b, uint64_t c, uint64_t d, uint64_t e, uint64_t f, uint64_t g, uint64_t h, uint64_t i, uint64_t j, uint64_t w, uint64_t v, uint64_t t, uint64_t x) { (void)a;(void)b;(void)c;(void)d;(void)e;(void)f;(void)g;(void)h;(void)i;(void)j;(void)w;(void)v;(void)t;(void)x; return (uint64_t)pk; }
static void exact_bld_dispatch_platform_(exact_bld_app_box_ *a, uint64_t c, uint64_t t, uint64_t x, uint64_t r, bool o) { (void)a;(void)c;(void)t;(void)x;(void)r;(void)o; }
static void exact_bld_dispatch_stream_demand_(exact_bld_app_box_ *a, uint64_t c, uint32_t cr, uint64_t t, uint64_t x) { (void)a;(void)c;(void)cr;(void)t;(void)x; }
static void exact_bld_dispatch_wake_(exact_bld_app_box_ *a, uint64_t rt, uint64_t t, uint64_t x) { (void)a;(void)rt;(void)t;(void)x; }

static void noop_wake(void *c, uint64_t o) { (void)c; (void)o; }
static void app_open(void *app, exact_runtime *rt) {
    (void)app;
    exact_bld_life_on_event((uint64_t)(uintptr_t)rt, 77u, 88u);
}

int main(void) {
    exact_host host = { 1u, NULL, noop_wake };
    exact_hooks_ h; memset(&h, 0, sizeof(h));
    h.app_size = sizeof(exact_bld_app_box_);
    h.app_open = app_open;
    exact_runtime *rt = (exact_runtime *)exact_rt_open_(&host, h);
    exact_buf b; exact_batch in, w;

    exact_buf_init(&b);
    exact_val_w_list(&b, 2u);
    exact_val_w_list(&b, 2u); exact_val_w_f64(&b, (double)EXACT_OPENED); exact_val_w_bool(&b, false);
    exact_val_w_list(&b, 3u); exact_val_w_f64(&b, (double)EXACT_LIFE); exact_val_w_f64(&b, (double)EXACT_LIFE_FOREGROUND); exact_val_w_f64(&b, 0.0);
    memset(&in, 0, sizeof(in)); in.records.data = b.data; in.records.length = b.len;
    exact_rt_turn_(rt, &in, &w); exact_rt_release_(rt); exact_buf_free(&b);

    exact_buf_init(&b);
    exact_val_w_list(&b, 1u);
    exact_val_w_list(&b, 3u); exact_val_w_f64(&b, (double)EXACT_LIFE); exact_val_w_f64(&b, (double)EXACT_LIFE_BACKGROUND); exact_val_w_f64(&b, 0.0);
    memset(&in, 0, sizeof(in)); in.records.data = b.data; in.records.length = b.len;
    exact_rt_turn_(rt, &in, &w); exact_rt_release_(rt); exact_buf_free(&b);

    exact_rt_close_(rt);
    if (g_life_events != 2) {
        fprintf(stderr, "expected 2 life events, got %d\n", g_life_events);
        return 2;
    }
    return 0;
}
"#;
    compile_and_run(
        "clang",
        &[
            "-std=gnu11", // sigsetjmp, which strict C hides on Linux
            "-fsanitize=address",
            "-fno-omit-frame-pointer",
            "-g",
            "-Wno-unused-function",
        ],
        &[
            root.join("app-library/abi/include"),
            root.join("app-library/c"),
            root.join("app-library/blood"),
        ],
        "c4_blood_life.c",
        blood_c4,
        "C4 Blood life_on_event arena UAF",
    );
}

#[test]
fn c3_laser_main_ctx_cancel_tsan() {
    let root = repo_root();
    // 3. Laser S C3: exact_lsr_main_ctx_ cancel race under TSan
    let laser_c3 = r#"
#include "exact_laser_bridge.h"
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>

static const exact_sch_table exact_lsr_schema_ = { NULL, 0u };
static const exact_sch_table *exact_lsr_schema_ptr_(void) { return &exact_lsr_schema_; }

static void exact_lsr_dispatch_http_(void *a, uint64_t c, uint64_t t, uint64_t x, uint64_t r, uint32_t s, bool o) { (void)a;(void)c;(void)t;(void)x;(void)r;(void)s;(void)o; }
static void exact_lsr_dispatch_drop_(void *a, uint64_t t, uint64_t x) { (void)a;(void)t;(void)x; }
static void exact_lsr_dispatch_timer_(void *a, uint64_t c, uint64_t id, uint64_t t, uint64_t x) { (void)a;(void)c;(void)id;(void)t;(void)x; }
static void exact_lsr_dispatch_life_(void *a, uint64_t rt, uint32_t k, uint64_t tid, uint64_t t, uint64_t x) { (void)a;(void)rt;(void)k;(void)tid;(void)t;(void)x; }
static void exact_lsr_dispatch_service_(void *a, uint64_t c, uint64_t t, uint64_t x, uint64_t r, uint64_t id, uint64_t rem, bool o, bool hd, bool hr) { (void)a;(void)c;(void)t;(void)x;(void)r;(void)id;(void)rem;(void)o;(void)hd;(void)hr; }
static void exact_lsr_dispatch_http_stream_(void *a, uint64_t c, uint64_t r, uint32_t k, uint32_t f, uint64_t h, uint64_t x, uint64_t y, uint64_t t, uint64_t z) { (void)a;(void)c;(void)r;(void)k;(void)f;(void)h;(void)x;(void)y;(void)t;(void)z; }
static void exact_lsr_dispatch_transfer_(void *a, uint64_t c, uint64_t t, uint64_t x, uint32_t k, uint64_t h, bool o) { (void)a;(void)c;(void)t;(void)x;(void)k;(void)h;(void)o; }
static void exact_lsr_dispatch_ws_(void *a, uint64_t rt, uint64_t s, uint32_t k, uint32_t c, uint64_t h, uint64_t t, uint64_t x) { (void)a;(void)rt;(void)s;(void)k;(void)c;(void)h;(void)t;(void)x; }
static void exact_lsr_dispatch_package_(void *a, uint64_t rt, uint64_t c, uint64_t t, uint64_t x, uint32_t ek, uint64_t r, bool o) { (void)a;(void)rt;(void)c;(void)t;(void)x;(void)ek;(void)r;(void)o; }
static void exact_lsr_dispatch_file_change_(void *a, uint64_t rt, uint64_t w, uint32_t k, const uint8_t *p, uint32_t n, uint64_t t, uint64_t x) { (void)a;(void)rt;(void)w;(void)k;(void)p;(void)n;(void)t;(void)x; }
static uint64_t exact_lsr_dispatch_on_main_(uint32_t pk, uint64_t a, uint64_t b, uint64_t c, uint64_t d, uint64_t e, uint64_t f, uint64_t g, uint64_t h, uint64_t i, uint64_t j, uint64_t w, uint64_t v, uint64_t t, uint64_t x) { (void)a;(void)b;(void)c;(void)d;(void)e;(void)f;(void)g;(void)h;(void)i;(void)j;(void)w;(void)v;(void)t;(void)x; return (uint64_t)pk; }
static void exact_lsr_dispatch_platform_(void *a, uint64_t c, uint64_t t, uint64_t x, uint64_t r, bool o) { (void)a;(void)c;(void)t;(void)x;(void)r;(void)o; }
static void exact_lsr_dispatch_stream_demand_(void *a, uint64_t c, uint32_t cr, uint64_t t, uint64_t x) { (void)a;(void)c;(void)cr;(void)t;(void)x; }
static void exact_lsr_dispatch_wake_(void *a, uint64_t rt, uint64_t t, uint64_t x) { (void)a;(void)rt;(void)t;(void)x; }

static void noop_wake(void *c, uint64_t o) { (void)c; (void)o; }
static bool disp(void *a, exact_call *call, exact_str s, exact_val_r *r, const exact_view *v, size_t n) {
    (void)a; (void)s; (void)r; (void)v; (void)n;
    exact_lsr_platform_main_thread((uint64_t)(uintptr_t)call, 1u, 2u);
    return true;
}

static bool take_mc(const exact_batch *w, exact_main_closure *out) {
    exact_val_r r = { w->records.data, w->records.length, 0u };
    uint32_t wc = 0u;
    if (!exact_val_r_list(&r, &wc)) return false;
    for (uint32_t i = 0; i < wc; i++) {
        uint32_t fc = 0u; double kind = 0.0;
        if (!exact_val_r_list(&r, &fc) || !exact_val_r_f64(&r, &kind)) return false;
        if ((int)kind == EXACT_PLATFORM_MAIN && fc == 4u) {
            double cid = 0, req = 0, place = 0;
            exact_val_r_f64(&r, &cid); exact_val_r_f64(&r, &req); exact_val_r_f64(&r, &place);
            memcpy(out, w->views[(size_t)place].bytes.data, sizeof(*out));
            return true;
        }
        for (uint32_t j = 1u; j < fc; j++) exact_val_r_skip(&r);
    }
    return false;
}

static void *run_main_th(void *raw) {
    exact_main_closure *mc = (exact_main_closure *)raw;
    exact_platform_handles h; memset(&h, 0, sizeof(h));
    h.platform_kind = EXACT_PLATFORM_MACOS;
    mc->run(mc->user_data, &h);
    return NULL;
}

int main(void) {
    exact_host host = { 1u, NULL, noop_wake };
    exact_hooks_ h; memset(&h, 0, sizeof(h));
    h.app_size = 16u;
    h.dispatch = disp;
    exact_runtime *rt = (exact_runtime *)exact_rt_open_(&host, h);
    exact_buf b; exact_batch in, w;

    exact_buf_init(&b);
    exact_val_w_list(&b, 1u); exact_val_w_list(&b, 2u);
    exact_val_w_f64(&b, (double)EXACT_OPENED); exact_val_w_bool(&b, false);
    memset(&in, 0, sizeof(in)); in.records.data = b.data; in.records.length = b.len;
    exact_rt_turn_(rt, &in, &w); exact_rt_release_(rt); exact_buf_free(&b);

    for (int iter = 0; iter < 50; iter++) {
        double cid = (double)(iter + 1);
        exact_buf_init(&b);
        exact_val_w_list(&b, 1u); exact_val_w_list(&b, 5u);
        exact_val_w_f64(&b, (double)EXACT_CALL); exact_val_w_f64(&b, cid);
        exact_val_w_cstr(&b, "p"); exact_val_w_list(&b, 0u); exact_val_w_list(&b, 0u);
        memset(&in, 0, sizeof(in)); in.records.data = b.data; in.records.length = b.len;
        exact_rt_turn_(rt, &in, &w);
        exact_main_closure mc;
        if (!take_mc(&w, &mc)) return 2;
        exact_rt_release_(rt); exact_buf_free(&b);

        pthread_t th;
        pthread_create(&th, NULL, run_main_th, &mc);
        exact_buf_init(&b);
        exact_val_w_list(&b, 1u); exact_val_w_list(&b, 2u);
        exact_val_w_f64(&b, (double)EXACT_DROPPED); exact_val_w_f64(&b, cid);
        memset(&in, 0, sizeof(in)); in.records.data = b.data; in.records.length = b.len;
        exact_rt_turn_(rt, &in, &w); exact_rt_release_(rt); exact_buf_free(&b);
        pthread_join(th, NULL);
    }
    exact_rt_close_(rt);
    return 0;
}
"#;
    compile_and_run(
        "clang",
        &[
            "-std=gnu11", // sigsetjmp, which strict C hides on Linux
            "-fsanitize=thread",
            "-fno-omit-frame-pointer",
            "-g",
            "-Wno-unused-function",
        ],
        &[
            root.join("app-library/abi/include"),
            root.join("app-library/c"),
            root.join("app-library/laser"),
        ],
        "c3_laser_tsan.c",
        laser_c3,
        "C3 Laser S exact_lsr_main_ctx_ TSan race",
    );
}

#[test]
fn c3_blood_main_ctx_cancel_tsan() {
    let root = repo_root();
    let blood_c3 = r#"
#include "exact_blood_bridge.h"
int32_t exact_blood_last_trap_code(void) { return 0; }
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>

static const exact_sch_table exact_bld_schema_ = { NULL, 0u };
static const exact_sch_table *exact_bld_schema_ptr_(void) { return &exact_bld_schema_; }

static void exact_bld_dispatch_http_(exact_bld_app_box_ *a, uint64_t c, uint64_t t, uint64_t x, uint64_t r, uint32_t s, bool o) { (void)a;(void)c;(void)t;(void)x;(void)r;(void)s;(void)o; }
static void exact_bld_dispatch_drop_(exact_bld_app_box_ *a, uint64_t t, uint64_t x) { (void)a;(void)t;(void)x; }
static void exact_bld_dispatch_timer_(exact_bld_app_box_ *a, uint64_t c, uint64_t id, uint64_t t, uint64_t x) { (void)a;(void)c;(void)id;(void)t;(void)x; }
static void exact_bld_dispatch_life_(exact_bld_app_box_ *a, uint64_t rt, uint32_t k, uint64_t tid, uint64_t t, uint64_t x) { (void)a;(void)rt;(void)k;(void)tid;(void)t;(void)x; }
static void exact_bld_dispatch_service_(exact_bld_app_box_ *a, uint64_t c, uint64_t t, uint64_t x, uint64_t r, uint64_t id, uint64_t rem, bool o, bool hd, bool hr) { (void)a;(void)c;(void)t;(void)x;(void)r;(void)id;(void)rem;(void)o;(void)hd;(void)hr; }
static void exact_bld_dispatch_http_stream_(exact_bld_app_box_ *a, uint64_t c, uint64_t r, uint32_t k, uint32_t f, uint64_t h, uint64_t x, uint64_t y, uint64_t t, uint64_t z) { (void)a;(void)c;(void)r;(void)k;(void)f;(void)h;(void)x;(void)y;(void)t;(void)z; }
static void exact_bld_dispatch_transfer_(exact_bld_app_box_ *a, uint64_t c, uint64_t t, uint64_t x, uint32_t k, uint64_t h, bool o) { (void)a;(void)c;(void)t;(void)x;(void)k;(void)h;(void)o; }
static void exact_bld_dispatch_ws_(exact_bld_app_box_ *a, uint64_t rt, uint64_t s, uint32_t k, uint32_t c, uint64_t h, uint64_t t, uint64_t x) { (void)a;(void)rt;(void)s;(void)k;(void)c;(void)h;(void)t;(void)x; }
static void exact_bld_dispatch_package_(exact_bld_app_box_ *a, uint64_t rt, uint64_t c, uint64_t t, uint64_t x, uint32_t ek, uint64_t r, bool o) { (void)a;(void)rt;(void)c;(void)t;(void)x;(void)ek;(void)r;(void)o; }
static void exact_bld_dispatch_file_change_(exact_bld_app_box_ *a, uint64_t rt, uint64_t w, uint32_t k, const uint8_t *p, size_t n, uint64_t t, uint64_t x) { (void)a;(void)rt;(void)w;(void)k;(void)p;(void)n;(void)t;(void)x; }
static uint64_t exact_bld_dispatch_on_main_(uint32_t pk, uint64_t a, uint64_t b, uint64_t c, uint64_t d, uint64_t e, uint64_t f, uint64_t g, uint64_t h, uint64_t i, uint64_t j, uint64_t w, uint64_t v, uint64_t t, uint64_t x) { (void)a;(void)b;(void)c;(void)d;(void)e;(void)f;(void)g;(void)h;(void)i;(void)j;(void)w;(void)v;(void)t;(void)x; return (uint64_t)pk; }
static void exact_bld_dispatch_platform_(exact_bld_app_box_ *a, uint64_t c, uint64_t t, uint64_t x, uint64_t r, bool o) { (void)a;(void)c;(void)t;(void)x;(void)r;(void)o; }
static void exact_bld_dispatch_stream_demand_(exact_bld_app_box_ *a, uint64_t c, uint32_t cr, uint64_t t, uint64_t x) { (void)a;(void)c;(void)cr;(void)t;(void)x; }
static void exact_bld_dispatch_wake_(exact_bld_app_box_ *a, uint64_t rt, uint64_t t, uint64_t x) { (void)a;(void)rt;(void)t;(void)x; }

static void noop_wake(void *c, uint64_t o) { (void)c; (void)o; }
static bool disp(void *a, exact_call *call, exact_str s, exact_val_r *r, const exact_view *v, size_t n) {
    (void)a; (void)s; (void)r; (void)v; (void)n;
    exact_bld_platform_main_thread((uint64_t)(uintptr_t)call, 1u, 2u);
    return true;
}

static bool take_mc(const exact_batch *w, exact_main_closure *out) {
    exact_val_r r = { w->records.data, w->records.length, 0u };
    uint32_t wc = 0u;
    if (!exact_val_r_list(&r, &wc)) return false;
    for (uint32_t i = 0; i < wc; i++) {
        uint32_t fc = 0u; double kind = 0.0;
        if (!exact_val_r_list(&r, &fc) || !exact_val_r_f64(&r, &kind)) return false;
        if ((int)kind == EXACT_PLATFORM_MAIN && fc == 4u) {
            double cid = 0, req = 0, place = 0;
            exact_val_r_f64(&r, &cid); exact_val_r_f64(&r, &req); exact_val_r_f64(&r, &place);
            memcpy(out, w->views[(size_t)place].bytes.data, sizeof(*out));
            return true;
        }
        for (uint32_t j = 1u; j < fc; j++) exact_val_r_skip(&r);
    }
    return false;
}

static void *run_main_th(void *raw) {
    exact_main_closure *mc = (exact_main_closure *)raw;
    exact_platform_handles h; memset(&h, 0, sizeof(h));
    h.platform_kind = EXACT_PLATFORM_MACOS;
    mc->run(mc->user_data, &h);
    return NULL;
}

int main(void) {
    exact_host host = { 1u, NULL, noop_wake };
    exact_hooks_ h; memset(&h, 0, sizeof(h));
    h.app_size = sizeof(exact_bld_app_box_);
    h.dispatch = disp;
    exact_runtime *rt = (exact_runtime *)exact_rt_open_(&host, h);
    exact_buf b; exact_batch in, w;

    exact_buf_init(&b);
    exact_val_w_list(&b, 1u); exact_val_w_list(&b, 2u);
    exact_val_w_f64(&b, (double)EXACT_OPENED); exact_val_w_bool(&b, false);
    memset(&in, 0, sizeof(in)); in.records.data = b.data; in.records.length = b.len;
    exact_rt_turn_(rt, &in, &w); exact_rt_release_(rt); exact_buf_free(&b);

    for (int iter = 0; iter < 50; iter++) {
        double cid = (double)(iter + 1);
        exact_buf_init(&b);
        exact_val_w_list(&b, 1u); exact_val_w_list(&b, 5u);
        exact_val_w_f64(&b, (double)EXACT_CALL); exact_val_w_f64(&b, cid);
        exact_val_w_cstr(&b, "p"); exact_val_w_list(&b, 0u); exact_val_w_list(&b, 0u);
        memset(&in, 0, sizeof(in)); in.records.data = b.data; in.records.length = b.len;
        exact_rt_turn_(rt, &in, &w);
        exact_main_closure mc;
        if (!take_mc(&w, &mc)) return 2;
        exact_rt_release_(rt); exact_buf_free(&b);

        pthread_t th;
        pthread_create(&th, NULL, run_main_th, &mc);
        exact_buf_init(&b);
        exact_val_w_list(&b, 1u); exact_val_w_list(&b, 2u);
        exact_val_w_f64(&b, (double)EXACT_DROPPED); exact_val_w_f64(&b, cid);
        memset(&in, 0, sizeof(in)); in.records.data = b.data; in.records.length = b.len;
        exact_rt_turn_(rt, &in, &w); exact_rt_release_(rt); exact_buf_free(&b);
        pthread_join(th, NULL);
    }
    exact_rt_close_(rt);
    return 0;
}
"#;
    compile_and_run(
        "clang",
        &[
            "-std=gnu11", // sigsetjmp, which strict C hides on Linux
            "-fsanitize=thread",
            "-fno-omit-frame-pointer",
            "-g",
            "-Wno-unused-function",
        ],
        &[
            root.join("app-library/abi/include"),
            root.join("app-library/c"),
            root.join("app-library/blood"),
        ],
        "c3_blood_tsan.c",
        blood_c3,
        "C3 Blood exact_bld_main_ctx_ TSan race",
    );
}

#[test]
fn c5_c_list_mutation_during_callbacks_asan() {
    let root = repo_root();
    let src = r#"
#include "exact_app.h"
#include <stdio.h>
#include <stdlib.h>

typedef struct {
    exact_runtime *rt;
    uint64_t kill_stream;
    uint64_t kill_timer;
    uint64_t kill_sub;
    int sub_calls;
} MutCtx;

static void noop_wake(void *c, uint64_t o) { (void)c; (void)o; }

static void on_stream_drop(void *ud) {
    MutCtx *m = (MutCtx *)ud;
    if (m->kill_stream) {
        uint64_t id = m->kill_stream;
        m->kill_stream = 0u;
        exact_http_cancel(m->rt, id);
    }
}

static void on_timer_drop(void *ud) {
    MutCtx *m = (MutCtx *)ud;
    if (m->kill_timer) {
        uint64_t id = m->kill_timer;
        m->kill_timer = 0u;
        exact_timer_clear(m->rt, id);
    }
}

static void on_transfer_ev(exact_runtime *rt, const exact_transfer_event *ev, void *ud) {
    (void)ev;
    MutCtx *m = (MutCtx *)ud;
    m->sub_calls++;
    if (m->kill_sub) {
        uint64_t id = m->kill_sub;
        m->kill_sub = 0u;
        exact_transfer_off_event(rt, id);
    }
}

int main(void) {
    exact_host host = { 1u, NULL, noop_wake };
    exact_hooks_ h; memset(&h, 0, sizeof(h));
    exact_runtime *rt = (exact_runtime *)exact_rt_open_(&host, h);
    exact_buf b; exact_batch in, w;

    // OPENED
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u); exact_val_w_list(&b, 2u);
    exact_val_w_f64(&b, (double)EXACT_OPENED); exact_val_w_bool(&b, false);
    memset(&in, 0, sizeof(in)); in.records.data = b.data; in.records.length = b.len;
    exact_rt_turn_(rt, &in, &w); exact_rt_release_(rt); exact_buf_free(&b);

    MutCtx ctx = { rt, 0u, 0u, 0u, 0 };

    // 1. exact_net_drop_call_: list is S2(call=2) -> S1(call=1) -> S0(call=1).
    //    Dropping call 1 unlinks S1 while p=&S2->next; S1's on_drop cancels S2 (freeing S2)!
    exact_http_req req = exact_http_get("https://api.test/");
    exact_http_open_opts opts; memset(&opts, 0, sizeof(opts));
    exact_http_stream_cbs scbs; memset(&scbs, 0, sizeof(scbs));
    exact_http_stream_cbs scbs_mut; memset(&scbs_mut, 0, sizeof(scbs_mut));
    scbs_mut.on_drop = on_stream_drop;
    exact_http_open(rt, 1u, &req, &opts, &scbs, NULL);
    exact_http_open(rt, 1u, &req, &opts, &scbs_mut, &ctx);
    ctx.kill_stream = exact_http_open(rt, 2u, &req, &opts, &scbs, NULL);

    // 2. exact_svc_drop_call_: list is T2(call=2) -> T1(call=1) -> T0(call=1).
    //    Dropping call 1 unlinks T1 while p=&T2->next; T1's on_drop clears T2 (freeing T2)!
    exact_call c1; memset(&c1, 0, sizeof(c1)); c1.id = 1u; c1.rt = rt;
    exact_call c2; memset(&c2, 0, sizeof(c2)); c2.id = 2u; c2.rt = rt;
    exact_timer_set(&c1, 1000u, NULL, NULL, NULL);
    exact_timer_set(&c1, 1000u, NULL, on_timer_drop, &ctx);
    ctx.kill_timer = exact_timer_set(&c2, 1000u, NULL, NULL, NULL);

    // Trigger DROPPED(1)
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u); exact_val_w_list(&b, 2u);
    exact_val_w_f64(&b, (double)EXACT_DROPPED); exact_val_w_f64(&b, 1.0);
    memset(&in, 0, sizeof(in)); in.records.data = b.data; in.records.length = b.len;
    exact_rt_turn_(rt, &in, &w); exact_rt_release_(rt); exact_buf_free(&b);

    // 3. EXACT_TRANSFER_EVENT: list is sub2 -> sub1. sub2 removes sub1 during callback!
    uint64_t sub1 = exact_transfer_on_event(rt, on_transfer_ev, NULL, &ctx);
    ctx.kill_sub = sub1;
    (void)exact_transfer_on_event(rt, on_transfer_ev, NULL, &ctx);

    exact_buf_init(&b);
    exact_val_w_list(&b, 1u);
    exact_val_w_list(&b, 9u);
    exact_val_w_f64(&b, (double)EXACT_TRANSFER_EVENT);
    exact_val_w_cstr(&b, "t1");
    exact_val_w_f64(&b, (double)EXACT_TRANSFER_EVENT_PROGRESS);
    exact_val_w_f64(&b, 10.0);
    exact_val_w_none(&b);
    exact_val_w_none(&b);
    exact_val_w_none(&b);
    exact_val_w_list(&b, 0u);
    exact_val_w_none(&b);
    memset(&in, 0, sizeof(in)); in.records.data = b.data; in.records.length = b.len;
    exact_rt_turn_(rt, &in, &w); exact_rt_release_(rt); exact_buf_free(&b);

    if (ctx.sub_calls != 1) {
        fprintf(stderr, "removed transfer sub was still called! sub_calls=%d\n", ctx.sub_calls);
        exact_rt_close_(rt);
        return 3;
    }

    exact_rt_close_(rt);
    return 0;
}
"#;
    compile_and_run(
        "clang",
        &[
            "-std=gnu11", // sigsetjmp, which strict C hides on Linux
            "-fsanitize=address",
            "-fno-omit-frame-pointer",
            "-g",
            "-Wno-unused-function",
        ],
        &[
            root.join("app-library/abi/include"),
            root.join("app-library/c"),
        ],
        "c5_list_mut.c",
        src,
        "C5 C list mutation during callbacks ASan",
    );
}

#[test]
fn c6_wasm_refuse_reports_item_seq() {
    let root = repo_root();
    let src = r#"
#include "exact_app.h"
#include <stdio.h>
#include <stdlib.h>

static uint64_t g_refused_seq = 0u;
static void noop_wake(void *c, uint64_t o) { (void)c; (void)o; }
static void on_sent(exact_runtime *rt, uint64_t sid, uint64_t seq, bool ok, exact_str reason, void *ud) {
    (void)rt; (void)sid; (void)ok; (void)reason; (void)ud;
    g_refused_seq = seq;
}

int main(void) {
    exact_host host = { 1u, NULL, noop_wake };
    exact_hooks_ h; memset(&h, 0, sizeof(h));
    exact_runtime *rt = (exact_runtime *)exact_rt_open_(&host, h);
    exact_ws_cbs cbs; memset(&cbs, 0, sizeof(cbs));
    cbs.on_sent = on_sent;
    uint64_t sid = exact_ws_connect(rt, EXACT_SESSION, "wss://chat.test/live", NULL, 0u, NULL, 0u, &cbs, NULL);
    uint64_t seq1 = exact_ws_send(rt, sid, EXACT_WS_TEXT, (const uint8_t *)"one", 3u);
    uint64_t seq2 = exact_ws_send(rt, sid, EXACT_WS_TEXT, (const uint8_t *)"two", 3u);
    if (seq1 != 1u || seq2 != 2u) {
        fprintf(stderr, "unexpected seqs: %llu, %llu\n", (unsigned long long)seq1, (unsigned long long)seq2);
        exact_rt_close_(rt);
        return 1;
    }
    // Find the first EXACT_WS_SEND item (seq 1) in work_head and refuse it
    exact_work_item_ *first_send = NULL;
    for (exact_work_item_ *w = rt->work_head; w; w = w->next) {
        if (w->kind == EXACT_WS_SEND) { first_send = w; break; }
    }
    if (!first_send) { exact_rt_close_(rt); return 2; }
    exact_net_refuse_wasm_(rt, first_send);
    exact_rt_close_(rt);
    if (g_refused_seq != 1u) {
        fprintf(stderr, "exact_net_refuse_wasm_ reported seq=%llu, expected item seq 1 (not ws->next_seq=2)\n",
                (unsigned long long)g_refused_seq);
        return 3;
    }
    return 0;
}
"#;
    compile_and_run(
        "clang",
        &[
            "-std=gnu11", // sigsetjmp, which strict C hides on Linux
            "-fsanitize=address",
            "-fno-omit-frame-pointer",
            "-g",
            "-Wno-unused-function",
        ],
        &[
            root.join("app-library/abi/include"),
            root.join("app-library/c"),
        ],
        "c6_wasm_seq.c",
        src,
        "C6 exact_net_refuse_wasm_ reports item seq",
    );
}

#[test]
fn c_byte_samples_are_freed_once_read() {
    let root = repo_root();
    let src = r#"
#include "exact_app.h"

static void noop_wake(void *c, uint64_t o) { (void)c; (void)o; }
static void no_app(void *app, exact_runtime *rt) { (void)app; (void)rt; }
static void no_close(void *app) { (void)app; }

static bool dispatch(void *app, exact_call *call, exact_str name, exact_val_r *args,
                     const exact_view *views, size_t count) {
    (void)app; (void)name; (void)args; (void)views; (void)count;
    exact_stream_emit_bytes(call, (const uint8_t *)"sample", 6u);
    exact_stream_emit_bytes(call, NULL, 0u);
    exact_stream_emit_bytes(call, (const uint8_t *)"last", 4u);
    return true;
}

int main(void) {
    exact_host host = { 1u, NULL, noop_wake };
    exact_hooks_ hooks = { 1u, no_app, no_close, dispatch, NULL };
    void *rt = exact_rt_open_(&host, hooks);
    exact_buf b;
    exact_buf_init(&b);
    exact_val_w_list(&b, 2u);
    exact_val_w_list(&b, 2u);
    exact_val_w_f64(&b, (double)EXACT_OPENED);
    exact_val_w_bool(&b, false);
    exact_val_w_list(&b, 5u);
    exact_val_w_f64(&b, (double)EXACT_CALL);
    exact_val_w_f64(&b, 7.0);
    exact_val_w_cstr(&b, "samples");
    exact_val_w_list(&b, 0u);
    exact_val_w_list(&b, 0u);
    exact_batch in = { { b.data, b.len }, NULL, 0u };
    exact_batch out = { { NULL, 0u }, NULL, 0u };
    if (exact_rt_turn_(rt, &in, &out) != 0) return 1;
    if (out.view_count != 3u) return 2;
    if (out.views[0].bytes.length != 6u || memcmp(out.views[0].bytes.data, "sample", 6u) != 0) return 3;
    uint64_t handles[3];
    for (size_t i = 0; i < 3u; i++) handles[i] = out.views[i].handle;
    exact_rt_release_(rt);
    for (size_t i = 0; i < 3u; i++) exact_drop_view_impl_(handles[i]);
    exact_buf_free(&b);
    exact_rt_close_(rt);
    return 0;
}
"#;
    compile_and_run(
        "clang",
        &[
            "-std=c11",
            "-fsanitize=address",
            "-g",
            "-Wno-unused-function",
        ],
        &[
            root.join("app-library/abi/include"),
            root.join("app-library/c"),
        ],
        "samples.c",
        src,
        "C byte samples",
    );
}
