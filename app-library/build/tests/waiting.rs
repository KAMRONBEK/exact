//! What a wait does when its call is dropped, its time runs out or the library closes, in C and
//! C++ (LLP 1279 step 6d). Every program runs under AddressSanitizer and checks the work records
//! that it hands to the host.
#![cfg(unix)]

use std::{fs, path::Path, process::Command};

const HOST: &str = r#"
#include <cstdio>
#include <cstdlib>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "line %d: %s\n", __LINE__, #x); exit(1); } } while (0)

static void no_wake(void *, uint64_t) {}

struct Events {
    exact_buf b;
    uint32_t n = 0;
    std::vector<exact_view> views;
    Events() { exact_buf_init(&b); exact_val_w_list(&b, 0u); }
    ~Events() { exact_buf_free(&b); }
    Events &add(uint32_t fields, int kind) {
        n++;
        memcpy(b.data + 1, &n, 4);
        exact_val_w_list(&b, fields);
        return num(kind);
    }
    Events &num(double v) { exact_val_w_f64(&b, v); return *this; }
    Events &str(const char *v) { exact_val_w_cstr(&b, v); return *this; }
    Events &flag(bool v) { exact_val_w_bool(&b, v); return *this; }
    Events &list(uint32_t v) { exact_val_w_list(&b, v); return *this; }
    Events &none() { exact_val_w_none(&b); return *this; }
    Events &some() { exact_val_w_some(&b); return *this; }
};

template <class App> struct Library {
    exact_runtime *rt;
    exact_host host{ 1u, nullptr, no_wake };
    std::string work; /* the last turn's records, as "kind a b;" with the numbers of each */

    explicit Library(decltype(exact_hooks_::dispatch) dispatch) {
        exact_hooks_ h{};
        h.app_size = sizeof(exact::detail::CppRtState);
        h.app_open = &exact::detail::cpp_app_open<App>;
        h.app_close = &exact::detail::cpp_app_close;
        h.dispatch = dispatch;
        rt = static_cast<exact_runtime *>(exact::detail::guarded_open(&host, h));
        turn(Events().add(2, EXACT_OPENED).flag(false));
    }
    void turn(Events &ev) {
        exact_batch in{}, w{};
        in.records.data = ev.b.data;
        in.records.length = ev.b.len;
        in.views = ev.views.data();
        in.view_count = ev.views.size();
        CHECK(exact::detail::guarded_turn(rt, &in, &w) == 0);
        work.clear();
        uint32_t n = 0, fields = 0;
        exact_val_r r{ w.records.data, w.records.length, 0 };
        if (w.records.length) CHECK(exact_val_r_list(&r, &n));
        for (uint32_t i = 0; i < n; i++) {
            CHECK(exact_val_r_list(&r, &fields));
            for (uint32_t f = 0; f < fields; f++) {
                size_t at = r.pos;
                double v = 0;
                if (exact_val_r_f64(&r, &v)) {
                    work += (f ? " " : "") + std::to_string(static_cast<long long>(v));
                } else {
                    r.pos = at;
                    CHECK(exact_val_r_skip(&r));
                }
            }
            work += ";";
        }
        exact::detail::guarded_release(rt);
    }
    void turn(Events &&ev) { turn(ev); }
    void call(int id, const char *source) {
        turn(Events().add(5, EXACT_CALL).num(id).str(source).list(0).list(0));
    }
    void drop(int id) { turn(Events().add(2, EXACT_DROPPED).num(id)); }
    void fire(int timer) { turn(Events().add(2, EXACT_TIMER_FIRED).num(timer)); }
    void close() { exact::detail::guarded_close(rt); }
    bool did(const std::string &record) const {
        return (";" + work).find(";" + record + ";") != std::string::npos;
    }
};

struct App;
static exact::Task<std::string> start(App *app, std::string source);
static bool dispatch(void *raw, exact_call *call, exact_str source, exact_val_r *, const exact_view *, size_t) {
    auto *app = static_cast<App *>(static_cast<exact::detail::CppRtState *>(raw)->user_app);
    exact::detail::run_call_task<std::string>(call, start(app, std::string(source.data, source.len)));
    return true;
}
"#;

/// Apple's compiler has no leak detector.
const ASAN_OPTIONS: &str = if cfg!(target_os = "linux") {
    "detect_leaks=1:abort_on_error=1"
} else {
    "detect_leaks=0:abort_on_error=1"
};

fn run(compiler: &str, name: &str, source: &str) {
    let kits = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (src, bin) = (dir.path().join(name), dir.path().join("program"));
    fs::write(&src, source).unwrap();
    let mut cc = Command::new(compiler);
    if compiler == "clang++" {
        cc.arg("-std=c++20");
    }
    for include in ["abi/include", "c", "cpp"] {
        cc.arg("-I").arg(kits.join(include));
    }
    cc.args(["-fsanitize=address,undefined", "-fno-omit-frame-pointer"]);
    cc.args(["-g", "-Wno-unused-function"]).arg(&src);
    let out = cc.args(["-lpthread", "-o"]).arg(&bin).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = Command::new(&bin)
        .env("ASAN_OPTIONS", ASAN_OPTIONS)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{name}: {:?}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
}

fn run_cpp(name: &str, program: &str) {
    run(
        "clang++",
        name,
        &format!("#include \"exact_app.hpp\"\n{HOST}\n{program}"),
    );
}

#[test]
fn a_dropped_call_runs_no_further_in_cpp() {
    run_cpp(
        "dropped.cpp",
        r#"
static int went_on, ended;
struct End { ~End() { ended++; } };
struct App {};
static exact::Task<std::string> start(App *, std::string source) {
    End end;
    if (source == "save") {
        (void)co_await exact::http::get("https://a.test/x").save_to_file("/tmp/x.bin");
    } else if (source == "upload") {
        (void)co_await exact::http::post("https://a.test/x").body_file("/tmp/x.bin").send();
    } else if (source == "life") {
        for (;;) { (void)co_await exact::life::next(); if (++went_on > 9) _exit(9); }
    } else {
        /* A loop that connects again must not spin while its call goes away. */
        for (;;) {
            auto r = co_await exact::socket::connect("wss://a.test/live").try_connect();
            if (r.is_ok()) co_return "";
            if (++went_on > 9) _exit(9);
        }
    }
    went_on++;
    co_return "";
}
int main() {
    int calls = 0;
    for (const char *source : { "save", "upload", "life", "connect" }) {
        for (bool drop : { true, false }) {
            Library<App> lib(dispatch);
            lib.call(7, source);
            CHECK(ended == calls);
            if (drop) { lib.drop(7); CHECK(ended == calls + 1); }
            lib.close();
            CHECK(ended == ++calls);
            CHECK(went_on == 0);
        }
    }
}
"#,
    );
}

#[test]
fn what_arrives_after_a_wait_ended_is_given_back() {
    run_cpp(
        "late.cpp",
        r#"
struct App {};
static exact::Task<std::string> start(App *, std::string source) {
    if (source == "task") (void)co_await exact::timeout(1000, exact::life::begin_background_task("sync"));
    if (source == "watch") (void)co_await exact::timeout(1000, exact::files::watch("/tmp/x"));
    if (source == "pick") (void)co_await exact::timeout(1000, exact::files::open_picked("tok", false));
    co_return "";
}
static Events &granted(Events &ev, const char *source, int request, int fd) {
    switch (source[0]) {
    case 't':
        return ev.add(7, EXACT_LIFE_TASK_RESULT).num(request).flag(true).num(55).none().str("").str("");
    case 'w':
        return ev.add(7, EXACT_FILE_RESULT).num(request).flag(true).none().num(9).str("").str("");
    default:
        return ev.add(7, EXACT_FILE_RESULT).num(request).flag(true).none()
            .list(3).num(4).none().some().num(fd).str("").str("");
    }
}
int main() {
    std::string end_task = std::to_string(EXACT_LIFE_END_TASK) + " 55";
    std::string file = std::to_string(EXACT_FILE) + " ";
    for (const char *source : { "task", "watch", "pick" }) {
        for (bool same_turn : { true, false }) {
            int fds[2];
            CHECK(pipe(fds) == 0);
            Library<App> lib(dispatch);
            lib.call(7, source);
            Events late;
            if (same_turn) late.add(2, EXACT_DROPPED).num(7);
            else lib.fire(1);
            lib.turn(granted(late, source, 1, fds[1]));
            int action = source[0] == 'w' ? EXACT_FILE_WATCH_STOP : EXACT_FILE_CLOSE_PICKED;
            if (source[0] == 't') CHECK(lib.did(end_task));
            else CHECK((";" + lib.work).find(";" + file) != std::string::npos
                && lib.work.find(" " + std::to_string(action)) != std::string::npos);
            CHECK((write(fds[1], "x", 1) == 1) == (source[0] != 'p'));
            lib.close();
        }
    }
}
"#,
    );
}

#[test]
fn a_cpp_socket_reports_how_it_ended_and_asks_for_one_message_at_a_time() {
    run_cpp(
        "socket.cpp",
        r#"
using namespace exact;
struct App { std::optional<socket::Socket> s; std::string last; };
static Task<std::string> receive(socket::Socket *s) {
    auto m = co_await s->recv();
    if (!m) co_return "closed";
    co_return std::to_string(static_cast<int>(m->kind)) + std::string(m->bytes.begin(), m->bytes.end()) + m->text;
}
static Task<std::string> close_it(socket::Socket *s) {
    auto info = co_await s->close(1000, "bye");
    co_return std::to_string(info.code);
}
static App *app_;
static Task<std::string> start(App *app, std::string source) {
    app_ = app;
    if (source == "open") {
        app->s = co_await socket::connect("wss://a.test/live");
    } else {
        auto r = co_await timeout(1000, source == "recv" ? receive(&*app->s) : close_it(&*app->s));
        app->last = r.is_err() ? r.error().code_str() : r.value();
    }
    co_return "";
}
int main() {
    std::string read = std::to_string(EXACT_WS_READ) + " 1 1";
    {
        Library<App> lib(dispatch);
        lib.call(7, "open");
        lib.turn(Events().add(4, EXACT_WS_OPENED).num(1).str("").list(0));
        lib.call(8, "recv");
        CHECK(lib.did(read));
        lib.fire(1);
        CHECK(app_->last == "E_TIMEOUT");
        lib.call(9, "recv");
        CHECK(!lib.did(read)); /* the first wish for a message still stands */
        Events ping;
        exact_view v{};
        v.bytes.data = reinterpret_cast<const uint8_t *>("hi");
        v.bytes.length = 2;
        ping.views.push_back(v);
        lib.turn(ping.add(4, EXACT_WS_MESSAGE).num(1).num(EXACT_WS_PING).some().num(0));
        CHECK(app_->last == std::to_string(EXACT_WS_PING) + "hi");
        lib.close();
    }
    for (bool before : { true, false }) {
        Library<App> lib(dispatch);
        lib.call(7, "open");
        lib.turn(Events().add(4, EXACT_WS_OPENED).num(1).str("").list(0));
        if (!before) lib.call(8, "close");
        lib.turn(Events().add(6, EXACT_WS_FAILED).num(1).num(EXACT_NET_ERR_NO_CONNECTION)
                     .str("connection reset").none().list(0));
        CHECK(!app_->s->closed_info());
        if (before) lib.call(8, "close");
        CHECK(app_->last == exact_ws_error_code(EXACT_NET_ERR_NO_CONNECTION));
        lib.close();
    }
}
"#,
    );
}

#[test]
fn an_on_drop_may_remove_other_wake_subscriptions_in_c() {
    run(
        "clang",
        "wakes.c",
        r#"
#include "exact_app.h"
#include <stdio.h>
static uint64_t first, second;
static exact_runtime *runtime;
static int a, b, drops;
static void woken(exact_runtime *rt, void *which) { if (which == &a) exact_off_wake(rt, second); }
static void dropped(void *which) { drops++; if (which == &b) exact_off_wake(runtime, first); }
static void no_wake(void *c, uint64_t o) { (void)c; (void)o; }
static void opened(void *app, exact_runtime *rt) {
    (void)app;
    runtime = rt;
    second = exact_on_wake(rt, woken, dropped, &b);
    first = exact_on_wake(rt, woken, dropped, &a);
}
static size_t turn(exact_runtime *rt, exact_buf *e) {
    exact_batch in = {0}, w = {0};
    in.records.data = e->data;
    in.records.length = e->len;
    if (exact_rt_turn_(rt, &in, &w)) abort();
    size_t length = w.records.length;
    exact_rt_release_(rt);
    exact_buf_free(e);
    exact_buf_init(e);
    return length;
}
int main(void) {
    exact_host host = { 1u, NULL, no_wake };
    exact_hooks_ hooks = { 1u, opened, NULL, NULL, NULL };
    exact_runtime *rt = exact_rt_open_(&host, hooks);
    exact_buf e;
    exact_buf_init(&e);
    exact_val_w_list(&e, 1);
    exact_val_w_list(&e, 2);
    exact_val_w_f64(&e, EXACT_OPENED);
    exact_val_w_bool(&e, false);
    turn(rt, &e);
    exact_refresher *r = exact_refresher_new(rt);
    exact_refresher_wake(r);
    exact_val_w_list(&e, 0);
    size_t idle = turn(rt, &e);
    if (drops != 2) return 1;
    /* No name means no source, not every source. */
    exact_refresh_many(rt, NULL, 0);
    exact_refresher_refresh_many(r, NULL, 0);
    exact_val_w_list(&e, 0);
    if (turn(rt, &e) != idle) return 2;
    exact_refresher_free(r);
    exact_rt_close_(rt);
    return 0;
}
"#,
    );
}
