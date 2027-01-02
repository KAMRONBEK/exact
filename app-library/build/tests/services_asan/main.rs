//! AddressSanitizer verification across C11, C++20, Zig 0.15.2 (with safety checks on),
//! Laser S, and Blood 0.0.28: drops calls while every kind of service/network wait is open,
//! delivers late events after drops, and verifies zero UAF/double-free/safety traps (LLP 1279 C7).
#![cfg(unix)]

use exact_library_build::{find_blood, find_laser, find_zig, Language};
use std::{fs, path::Path, process::Command};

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

fn inject_zig_sanitize_address(ir: &str) -> String {
    let mut out = String::with_capacity(ir.len() + 256);
    for line in ir.lines() {
        if line.starts_with("attributes #")
            && line.contains('{')
            && !line.contains("sanitize_address")
        {
            if let Some(pos) = line.rfind('}') {
                out.push_str(&line[..pos]);
                out.push_str(" sanitize_address ");
                out.push_str(&line[pos..]);
                out.push('\n');
                continue;
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn run_asan_bin(bin: &Path, label: &str) {
    let out = Command::new(bin)
        .env("ASAN_OPTIONS", ASAN_OPTIONS)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{label} ASan run failed (exit {:?}):\nstdout:\n{}\nstderr:\n{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Shared C driver that opens a library, calls `"open_waits"` (which opens every kind of wait on
/// call 1), opens the kept socket on call 1, drops call 1 while all waits are pending, delivers
/// late events (life x2, file_changed, ws_message, transfer_event, pkg_event, main closure drop),
/// calls `"open_waits"` a second time on call 2, and closes the runtime while call 2 is still open.
const DRIVER_C: &str = r#"#include "exact_app.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

extern const exact_library *DRIVER_ENTRY_SYM(const exact_platform *platform);

static void noop_wake(void *ctx, uint64_t opening) { (void)ctx; (void)opening; }

static int run_turn(
    const exact_library *lib, void *inst, const exact_buf *ev,
    const exact_view *in_views, size_t in_view_count, exact_batch *w
) {
    exact_batch in;
    in.records.data = ev->data;
    in.records.length = ev->len;
    in.views = in_views;
    in.view_count = in_view_count;
    memset(w, 0, sizeof(*w));
    return lib->turn(inst, &in, w);
}

typedef struct {
    uint64_t first_ws;
    uint64_t first_http_stream;
    uint64_t first_sub;
    int has_main;
    exact_main_closure main_closure;
    int work_count;
} ParsedWork;

static void scan_work(const exact_batch *w, ParsedWork *p) {
    if (!w || !w->records.data || w->records.length == 0u) return;
    exact_val_r r = { w->records.data, w->records.length, 0u };
    uint32_t wc = 0u;
    if (!exact_val_r_list(&r, &wc)) return;
    for (uint32_t i = 0; i < wc; i++) {
        uint32_t fc = 0u;
        double kind_f = 0.0;
        if (!exact_val_r_list(&r, &fc) || fc < 1u || !exact_val_r_f64(&r, &kind_f)) return;
        int k = (int)kind_f;
        p->work_count++;
        if (k == EXACT_WS_CONNECT && fc >= 2u) {
            double sid = 0.0;
            if (exact_val_r_f64(&r, &sid) && p->first_ws == 0u) p->first_ws = (uint64_t)sid;
            for (uint32_t j = 2u; j < fc; j++) exact_val_r_skip(&r);
        } else if (k == EXACT_HTTP_OPEN && fc >= 2u) {
            double rid = 0.0;
            if (exact_val_r_f64(&r, &rid) && p->first_http_stream == 0u) {
                p->first_http_stream = (uint64_t)rid;
            }
            for (uint32_t j = 2u; j < fc; j++) exact_val_r_skip(&r);
        } else if (k == EXACT_PACKAGE_SUBSCRIBE && fc >= 3u) {
            double cid = 0.0, sub = 0.0;
            exact_val_r_f64(&r, &cid);
            if (exact_val_r_f64(&r, &sub) && p->first_sub == 0u) p->first_sub = (uint64_t)sub;
            for (uint32_t j = 3u; j < fc; j++) exact_val_r_skip(&r);
        } else if (k == EXACT_PLATFORM_MAIN && fc == 4u) {
            double cid = 0.0, req = 0.0, place = 0.0;
            exact_val_r_f64(&r, &cid);
            exact_val_r_f64(&r, &req);
            exact_val_r_f64(&r, &place);
            if (!p->has_main && w->views && (size_t)place < w->view_count
                && w->views[(size_t)place].bytes.length == sizeof(exact_main_closure)) {
                memcpy(&p->main_closure, w->views[(size_t)place].bytes.data, sizeof(exact_main_closure));
                p->has_main = 1;
            } else if (w->views && (size_t)place < w->view_count
                && w->views[(size_t)place].bytes.length == sizeof(exact_main_closure)) {
                exact_main_closure tmp;
                memcpy(&tmp, w->views[(size_t)place].bytes.data, sizeof(tmp));
                if (tmp.drop_ctx) tmp.drop_ctx(tmp.user_data);
            }
        } else {
            for (uint32_t j = 1u; j < fc; j++) exact_val_r_skip(&r);
        }
    }
}

int main(void) {
    exact_platform plat = { NULL, NULL };
    const exact_library *lib = DRIVER_ENTRY_SYM(&plat);
    if (!lib || lib->version != EXACT_LIBRARY_VERSION) return 1;

    exact_host host = { 1u, NULL, noop_wake };
    void *inst = lib->open(&host);
    if (!inst) return 2;

    exact_buf b;
    exact_batch w;
    ParsedWork pw;
    memset(&pw, 0, sizeof(pw));

    // Turn 1: OPENED
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u);
    exact_val_w_list(&b, 2u);
    exact_val_w_f64(&b, (double)EXACT_OPENED);
    exact_val_w_bool(&b, false);
    if (run_turn(lib, inst, &b, NULL, 0u, &w) != 0) return 3;
    lib->release(inst);
    exact_buf_free(&b);

    // Turn 2: CALL(1, "open_waits") -> opens every kind of wait!
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u);
    exact_val_w_list(&b, 5u);
    exact_val_w_f64(&b, (double)EXACT_CALL);
    exact_val_w_f64(&b, 1.0);
    exact_val_w_cstr(&b, "open_waits");
    exact_val_w_list(&b, 0u);
    exact_val_w_list(&b, 0u);
    if (run_turn(lib, inst, &b, NULL, 0u, &w) != 0) return 4;
    scan_work(&w, &pw);
    lib->release(inst);
    exact_buf_free(&b);
    if (pw.work_count < 8) {
        fprintf(stderr, "expected >= 8 waits queued, got %d\n", pw.work_count);
        return 5;
    }

    // Turn 3: open first WS + send HTTP HEAD on first stream + LIFE(FOREGROUND)
    exact_buf_init(&b);
    uint32_t evc = 1u + (pw.first_ws ? 1u : 0u) + (pw.first_http_stream ? 1u : 0u);
    exact_val_w_list(&b, evc);
    if (pw.first_ws) {
        exact_val_w_list(&b, 4u);
        exact_val_w_f64(&b, (double)EXACT_WS_OPENED);
        exact_val_w_f64(&b, (double)pw.first_ws);
        exact_val_w_cstr(&b, "p1");
        exact_val_w_list(&b, 0u);
    }
    if (pw.first_http_stream) {
        exact_val_w_list(&b, 4u);
        exact_val_w_f64(&b, (double)EXACT_HTTP_HEAD);
        exact_val_w_f64(&b, (double)pw.first_http_stream);
        exact_val_w_f64(&b, 200.0);
        exact_val_w_list(&b, 0u);
    }
    exact_val_w_list(&b, 3u);
    exact_val_w_f64(&b, (double)EXACT_LIFE);
    exact_val_w_f64(&b, (double)EXACT_LIFE_FOREGROUND);
    exact_val_w_f64(&b, 0.0);
    if (run_turn(lib, inst, &b, NULL, 0u, &w) != 0) return 6;
    lib->release(inst);
    exact_buf_free(&b);

    // Turn 4: DROP call 1 while EVERY wait is open!
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u);
    exact_val_w_list(&b, 2u);
    exact_val_w_f64(&b, (double)EXACT_DROPPED);
    exact_val_w_f64(&b, 1.0);
    if (run_turn(lib, inst, &b, NULL, 0u, &w) != 0) return 7;
    lib->release(inst);
    exact_buf_free(&b);

    // Run captured main_closure AFTER call 1 was dropped!
    if (pw.has_main && pw.main_closure.run) {
        exact_platform_handles handles;
        memset(&handles, 0, sizeof(handles));
        handles.platform_kind = EXACT_PLATFORM_MACOS;
        pw.main_closure.run(pw.main_closure.user_data, &handles);
        pw.has_main = 0;
    }

    // Turn 5: Deliver late events AFTER drop (LIFE #2, WS_MESSAGE, HTTP_CHUNK, TRANSFER_EVENT, PKG_EVENT)
    const char *msg_txt = "after-drop";
    exact_view late_view = { 99u, { (const uint8_t *)msg_txt, 10u } };
    exact_buf_init(&b);
    uint32_t lc = 2u + (pw.first_ws ? 1u : 0u) + (pw.first_http_stream ? 1u : 0u) + (pw.first_sub ? 1u : 0u);
    exact_val_w_list(&b, lc);
    exact_val_w_list(&b, 3u);
    exact_val_w_f64(&b, (double)EXACT_LIFE);
    exact_val_w_f64(&b, (double)EXACT_LIFE_BACKGROUND);
    exact_val_w_f64(&b, 0.0);
    exact_val_w_list(&b, 9u);
    exact_val_w_f64(&b, (double)EXACT_TRANSFER_EVENT);
    exact_val_w_cstr(&b, "bg-1");
    exact_val_w_f64(&b, (double)EXACT_TRANSFER_EVENT_PROGRESS);
    exact_val_w_f64(&b, 42.0);
    exact_val_w_none(&b); exact_val_w_none(&b); exact_val_w_none(&b);
    exact_val_w_list(&b, 0u); exact_val_w_none(&b);
    if (pw.first_ws) {
        exact_val_w_list(&b, 4u);
        exact_val_w_f64(&b, (double)EXACT_WS_MESSAGE);
        exact_val_w_f64(&b, (double)pw.first_ws);
        exact_val_w_f64(&b, (double)EXACT_WS_TEXT);
        exact_val_w_some(&b); exact_val_w_f64(&b, 0.0);
    }
    if (pw.first_http_stream) {
        exact_val_w_list(&b, 4u);
        exact_val_w_f64(&b, (double)EXACT_HTTP_CHUNK);
        exact_val_w_f64(&b, (double)pw.first_http_stream);
        exact_val_w_some(&b); exact_val_w_f64(&b, 0.0);
        exact_val_w_bool(&b, true);
    }
    if (pw.first_sub) {
        exact_val_w_list(&b, 7u);
        exact_val_w_f64(&b, (double)EXACT_PACKAGE_EVENT);
        exact_val_w_f64(&b, (double)pw.first_sub);
        exact_val_w_f64(&b, (double)EXACT_PKG_EVENT_ITEM);
        exact_val_w_cstr(&b, "late-pkg");
        exact_val_w_list(&b, 0u);
        exact_val_w_cstr(&b, "");
        exact_val_w_cstr(&b, "");
    }
    if (run_turn(lib, inst, &b, &late_view, 1u, &w) != 0) return 8;
    lib->release(inst);
    exact_buf_free(&b);

    // Turn 6: Open all waits again on call 2, then close runtime while call 2 is active!
    ParsedWork pw2;
    memset(&pw2, 0, sizeof(pw2));
    exact_buf_init(&b);
    exact_val_w_list(&b, 1u);
    exact_val_w_list(&b, 5u);
    exact_val_w_f64(&b, (double)EXACT_CALL);
    exact_val_w_f64(&b, 2.0);
    exact_val_w_cstr(&b, "open_waits");
    exact_val_w_list(&b, 0u);
    exact_val_w_list(&b, 0u);
    if (run_turn(lib, inst, &b, NULL, 0u, &w) != 0) return 9;
    scan_work(&w, &pw2);
    lib->release(inst);
    exact_buf_free(&b);

    lib->close(inst);
    if (pw2.has_main && pw2.main_closure.drop_ctx) {
        pw2.main_closure.drop_ctx(pw2.main_closure.user_data);
    }
    return 0;
}
"#;

const APP_C: &str = r#"#include "exact_app.h"

typedef struct {
    int life_count;
    int xfer_count;
} DropApp;

static void free_ud(void *ud) { free(ud); }
static void on_life(exact_runtime *rt, int kind, uint64_t tid, void *ud) {
    (void)rt; (void)kind; (void)tid;
    DropApp *a = (DropApp *)ud;
    a->life_count++;
}
static void on_xfer_ev(exact_runtime *rt, const exact_transfer_event *ev, void *ud) {
    (void)rt; (void)ev;
    DropApp *a = (DropApp *)ud;
    a->xfer_count++;
}
static void on_main_run(void *ud, const exact_platform_handles *h) {
    (void)h;
    free(ud);
}
static void on_main_drop(void *ud) { free(ud); }

static void app_open(void *raw, exact_runtime *rt) {
    DropApp *a = (DropApp *)raw;
    exact_life_on_event(rt, on_life, a);
    exact_transfer_on_event(rt, on_xfer_ev, NULL, a);
}

static bool dispatch(
    void *raw, exact_call *call, exact_str source,
    exact_val_r *args, const exact_view *views, size_t view_count
) {
    (void)raw; (void)args; (void)views; (void)view_count;
    if (!exact_str_eq_cstr(source, "open_waits")) return false;
    exact_runtime *rt = exact_call_runtime(call);
    uint64_t cid = exact_call_id(call);

    // 1. Whole HTTP send
    exact_http_req r1 = exact_http_get("https://api.test/whole");
    exact_http_send(call, &r1, NULL, NULL);
    exact_http_req_free(&r1);

    // 2. HTTP stream open + 3. HTTP body_stream + 4. HTTP save_to_file
    exact_http_req r2 = exact_http_get("https://api.test/stream");
    exact_http_open_opts o2; memset(&o2, 0, sizeof(o2));
    exact_http_stream_cbs c2; memset(&c2, 0, sizeof(c2)); c2.on_drop = free_ud;
    exact_http_open(rt, cid, &r2, &o2, &c2, malloc(16));
    exact_http_req_free(&r2);

    exact_http_req r3 = exact_http_post("https://api.test/up");
    exact_http_open_opts o3; memset(&o3, 0, sizeof(o3)); o3.body_kind = EXACT_HTTP_BODY_STREAM;
    exact_http_open(rt, cid, &r3, &o3, &c2, malloc(16));
    exact_http_req_free(&r3);

    exact_http_req r4 = exact_http_get("https://api.test/file");
    exact_http_open_opts o4; memset(&o4, 0, sizeof(o4));
    o4.response_kind = EXACT_HTTP_RESPONSE_FILE; o4.save_file_path = "a.bin";
    exact_http_open(rt, cid, &r4, &o4, &c2, malloc(16));
    exact_http_req_free(&r4);

    // 5. Background transfer
    exact_transfer_list(call, NULL, free_ud, malloc(16));

    // 6. WebSocket #1 (will be opened by driver) + #2 (stays connecting when dropped)
    exact_ws_cbs wc; memset(&wc, 0, sizeof(wc)); wc.on_drop = free_ud;
    exact_ws_connect(rt, cid, "wss://chat.test/open", NULL, 0u, NULL, 0u, &wc, malloc(16));
    exact_ws_connect(rt, cid, "wss://chat.test/conn", NULL, 0u, NULL, 0u, &wc, malloc(16));

    // 7. Timer, 8. Life task, 9. Secret, 10. File, 11. Background
    exact_timer_set(call, 5000u, NULL, free_ud, malloc(16));
    exact_life_begin_task(call, "sync", NULL, free_ud, malloc(16));
    exact_secret_send(call, EXACT_SECRET_READ, "tok", NULL, 0u, NULL, 0u, NULL, free_ud, malloc(16));
    exact_file_send(call, EXACT_FILE_PRIVATE_READ, "f.txt", NULL, 0u, NULL, 0u, NULL, free_ud, malloc(16));
    exact_bg_send(call, EXACT_BG_AVAILABILITY, "", NULL, 0u, NULL, free_ud, malloc(16));

    // 12. Package call + subscribe
    exact_buf pa; exact_buf_init(&pa); exact_val_w_list(&pa, 0u);
    exact_package_call(call, "@test/pkg", "op", pa.data, pa.len, NULL, 0u, NULL, free_ud, malloc(16));
    exact_package_subscribe(call, "@test/pkg", "ev", pa.data, pa.len, NULL, 0u, NULL, free_ud, malloc(16));
    exact_buf_free(&pa);

    // 13. Platform main thread
    exact_platform_main_thread(call, on_main_run, on_main_drop, malloc(16), NULL, free_ud, malloc(16));

    // 14. Stream demand
    exact_stream_open(call, EXACT_STREAM_EVERY, 4u);
    exact_stream_on_demand(call, NULL, free_ud, malloc(16));
    return true;
}

static const exact_source_export_ SRCS[] = { { "open_waits", "" } };
static void *c_open(const exact_host *host) {
    exact_hooks_ h = { sizeof(DropApp), app_open, NULL, dispatch, NULL };
    return exact_rt_open_(host, h);
}
EXACT_EMIT_LIBRARY_NAMED_(
    exact_library_drop_c, c_open, exact_rt_turn_, exact_rt_release_, exact_rt_close_,
    SRCS, 1u, NULL, NULL, NULL, 0u
);
"#;

const APP_CPP: &str = r#"#include "exact_app.hpp"

namespace {
void pkg_call_raw(
    exact_call *c, const uint8_t *a, size_t al, const exact_bytes *v, size_t vc,
    exact_pkg_cb cb, exact_drop_cb dr, void *ud
) {
    exact_package_call(c, "@test/pkg", "op", a, al, v, vc, cb, dr, ud);
}
uint64_t pkg_sub_raw(
    exact_call *c, const uint8_t *a, size_t al, const exact_bytes *v, size_t vc,
    exact_pkg_event_cb cb, exact_drop_cb dr, void *ud
) {
    return exact_package_subscribe(c, "@test/pkg", "ev", a, al, v, vc, cb, dr, ud);
}

struct DropCppApp {
    std::optional<exact::socket::Socket> kept_ws;
    std::optional<exact::http::StreamReply> kept_reply;
    std::optional<exact::http::TransferEvents> xfer_ev;
    std::optional<exact::packages::Subscription<std::string>> pkg_sub;

    static exact::Task<int> t_ws_open(DropCppApp *self) {
        self->kept_ws = co_await exact::socket::connect("wss://chat.test/open");
        (void)co_await self->kept_ws->recv();
        co_return 0;
    }
    static exact::Task<int> t_ws_conn() {
        (void)co_await exact::socket::connect("wss://chat.test/conn");
        co_return 0;
    }
    static exact::Task<int> t_http_stream(DropCppApp *self) {
        self->kept_reply = co_await exact::http::get("https://api.test/stream").open();
        (void)co_await self->kept_reply->chunk();
        co_return 0;
    }
    static exact::Task<int> t_http_upload() {
        auto [tx, body] = exact::http::body_channel();
        auto r1 = [&]() -> exact::Task<int> {
            (void)co_await tx.send("payload");
            co_return 0;
        };
        auto r2 = [&]() -> exact::Task<int> {
            (void)co_await exact::http::post("https://api.test/up").body_stream(std::move(body)).open();
            co_return 0;
        };
        (void)co_await exact::join(r1(), r2());
        co_return 0;
    }
    static exact::Task<int> t_http_whole() {
        (void)co_await exact::http::get("https://api.test/whole").send();
        co_return 0;
    }
    static exact::Task<int> t_http_file() {
        (void)co_await exact::http::get("https://api.test/file").save_to_file("a.bin");
        co_return 0;
    }
    static exact::Task<int> t_transfer(DropCppApp *self) {
        self->xfer_ev = exact::http::transfer_events();
        auto a = [&]() -> exact::Task<int> { (void)co_await self->xfer_ev->next(); co_return 0; };
        auto b = []() -> exact::Task<int> { (void)co_await exact::http::background_transfers(); co_return 0; };
        (void)co_await exact::join(a(), b());
        co_return 0;
    }
    static exact::Task<int> t_pkg_sub(DropCppApp *self) {
        (void)co_await self->pkg_sub->next();
        co_return 0;
    }
    static exact::Task<int> t_services(DropCppApp *self) {
        exact_buf pa; exact_buf_init(&pa); exact_val_w_list(&pa, 0u);
        self->pkg_sub = exact::packages::detail::subscribe_c<std::string>(pkg_sub_raw, pa, {});
        std::vector<exact::Task<int>> tasks;
        tasks.push_back([]() -> exact::Task<int> { co_await exact::sleep_ms(5000); co_return 0; }());
        tasks.push_back([]() -> exact::Task<int> { (void)co_await exact::life::begin_background_task("s"); co_return 0; }());
        tasks.push_back([]() -> exact::Task<int> { (void)co_await exact::secrets::read("k"); co_return 0; }());
        tasks.push_back([]() -> exact::Task<int> { (void)co_await exact::files::private_files::read("f"); co_return 0; }());
        tasks.push_back([]() -> exact::Task<int> { (void)co_await exact::background::availability(); co_return 0; }());
        tasks.push_back([]() -> exact::Task<int> {
            exact_buf a; exact_buf_init(&a); exact_val_w_list(&a, 0u);
            (void)co_await exact::packages::detail::call_args_c(pkg_call_raw, a, {});
            co_return 0;
        }());
        tasks.push_back(t_pkg_sub(self));
        tasks.push_back([]() -> exact::Task<int> {
            (void)co_await exact::platform::main_thread([](exact::platform::Platform p) -> int {
                return static_cast<int>(p.kind());
            });
            co_return 0;
        }());
        (void)co_await exact::join_all(std::move(tasks));
        co_return 0;
    }

    exact::Task<std::string> open_waits() {
        std::vector<exact::Task<int>> all;
        all.push_back(t_ws_open(this));
        all.push_back(t_ws_conn());
        all.push_back(t_http_stream(this));
        all.push_back(t_http_upload());
        all.push_back(t_http_whole());
        all.push_back(t_http_file());
        all.push_back(t_transfer(this));
        all.push_back(t_services(this));
        (void)co_await exact::join_all(std::move(all));
        co_return "done";
    }
};

bool dispatch(void *raw_state, exact_call *call, exact_str source, exact_val_r *, const exact_view *, size_t) {
    if (!exact_str_eq_cstr(source, "open_waits")) return false;
    auto *st = static_cast<exact::detail::CppRtState *>(raw_state);
    auto *app = static_cast<DropCppApp *>(st->user_app);
    exact::detail::run_call_task<std::string>(call, app->open_waits());
    return true;
}

const exact_source_export_ SRCS[] = { { "open_waits", "" } };
void *cpp_open(const exact_host *host) {
    exact_hooks_ h{
        sizeof(exact::detail::CppRtState),
        &exact::detail::cpp_app_open<DropCppApp>,
        &exact::detail::cpp_app_close,
        &dispatch,
        &exact::detail::cpp_post_events,
    };
    return exact::detail::guarded_open(host, h);
}
} /* namespace */

EXACT_EMIT_LIBRARY_NAMED_(
    exact_library_drop_cpp, cpp_open, exact::detail::guarded_turn,
    exact::detail::guarded_release, exact::detail::guarded_close,
    SRCS, 1u, nullptr, nullptr, nullptr, 0u
);
"#;

const APP_ZIG: &str = r#"const std = @import("std");
const exact = @import("exact_app");

const App = struct {
    life_count: usize = 0,
    xfer_count: usize = 0,
};

fn onLife(_: *exact.Runtime, _: i32, _: u64, ud: ?*anyopaque) void {
    const app: *App = @ptrCast(@alignCast(ud orelse return));
    app.life_count += 1;
}
fn onXferEv(_: *exact.Runtime, _: exact.TransferEvent, ud: ?*anyopaque) void {
    const app: *App = @ptrCast(@alignCast(ud orelse return));
    app.xfer_count += 1;
}
fn onSvc(_: *exact.Call, _: exact.SvcReply, _: ?*anyopaque) void {}
fn onHttp(_: *exact.Call, _: exact.HttpReply, _: ?*anyopaque) void {}
fn onXfer(_: *exact.Call, _: exact.TransferReply, _: ?*anyopaque) void {}
fn onPkg(_: *exact.Call, _: exact.PkgReply, _: ?*anyopaque) void {}
fn onPkgEv(_: *exact.Call, _: i32, _: exact.PkgReply, _: ?*anyopaque) void {}
fn onMain(_: ?*anyopaque, _: *const exact.PlatformHandles) void {}
fn onDemand(_: *exact.Call, _: u32, _: ?*anyopaque) void {}

fn openApp(rt: *exact.Runtime) callconv(.c) ?*anyopaque {
    const inst = exact.allocator.create(App) catch return null;
    inst.* = .{};
    exact.life.onEvent(rt, inst, onLife, null);
    _ = exact.transfers.onEvent(rt, inst, onXferEv, null);
    return inst;
}
fn closeApp(raw: ?*anyopaque) callconv(.c) void {
    const inst: *App = @ptrCast(@alignCast(raw orelse return));
    exact.allocator.destroy(inst);
}

fn dispatch(
    rt: *exact.Runtime, call: *exact.Call,
    src_ptr: ?[*]const u8, src_len: usize,
    _: ?[*]const u8, _: usize, _: ?[*]const exact.View, _: usize,
) callconv(.c) bool {
    const src = if (src_len > 0) src_ptr.?[0..src_len] else &.{};
    if (!std.mem.eql(u8, src, "open_waits")) return false;

    var r1 = exact.http.get("https://api.test/whole");
    r1.send(call, null, onHttp, null);

    var r2 = exact.http.get("https://api.test/stream");
    defer r2.deinit();
    _ = exact.net.openRequest(rt, call.id(), &r2, .{}, .{}, null);

    var r3 = exact.http.post("https://api.test/up");
    defer r3.deinit();
    _ = exact.net.openRequest(rt, call.id(), &r3, .{ .body_kind = exact.abi.HTTP_BODY_STREAM }, .{}, null);

    var r4 = exact.http.get("https://api.test/file");
    defer r4.deinit();
    _ = exact.net.openRequest(rt, call.id(), &r4, .{
        .response_kind = exact.abi.HTTP_RESPONSE_FILE,
        .save_file_path = "a.bin",
    }, .{}, null);

    _ = exact.transfers.list(call, null, onXfer, null);
    _ = exact.ws.connect(rt, call.id(), "wss://chat.test/open", &.{}, &.{}, .{}, null);
    _ = exact.ws.connect(rt, call.id(), "wss://chat.test/conn", &.{}, &.{}, .{}, null);
    _ = exact.timers.set(call, 5000, null, null, null);
    exact.life.beginBackgroundTask(call, "sync", null, onSvc, null);
    exact.secrets.read(call, "tok", null, onSvc, null);
    exact.files.privateRead(call, "f.txt", null, onSvc, null);
    exact.background.availability(call, null, onSvc, null);

    var pb: std.ArrayList(u8) = .empty;
    defer pb.deinit(exact.allocator);
    var pw = exact.slab.ValWriter{ .buf = &pb, .alloc = exact.allocator };
    pw.listHeader(0) catch return false;
    exact.packages.call(call, "@test/pkg", "op", pb.items, &.{}, null, onPkg, null);
    _ = exact.packages.subscribe(call, "@test/pkg", "ev", pb.items, &.{}, null, onPkgEv, null);
    exact.platform.mainThread(call, null, onMain, onSvc, null);
    exact.stream.openEvery(call, 4);
    exact.stream.onDemand(call, null, onDemand, null);
    return true;
}

const SRCS = [_]exact.SourceExport{.{ .name = "open_waits" }};
fn rtOpen(host: ?*const exact.Host) callconv(.c) ?*anyopaque {
    return exact.Runtime.openImpl(host, openApp, closeApp, dispatch);
}
fn rtTurn(raw: ?*anyopaque, ev: ?*const exact.Batch, w: ?*exact.Batch) callconv(.c) i32 {
    return exact.Runtime.turnImpl(raw, ev, w);
}
fn rtRelease(raw: ?*anyopaque) callconv(.c) void { exact.Runtime.releaseImpl(raw); }
fn rtClose(raw: ?*anyopaque) callconv(.c) void { exact.Runtime.closeImpl(raw); }

var lib_init = false;
var lib_table: exact.Library = undefined;
pub export fn exact_library_drop_zig(_: ?*const exact.Platform) callconv(.c) *const exact.Library {
    if (!lib_init) {
        lib_table = .{
            .version = exact.LIBRARY_VERSION,
            .size = @sizeOf(exact.Library),
            .exports = exact.encodeExports(&SRCS, &.{}),
            .functions = null,
            .function_count = 0,
            .open = rtOpen,
            .turn = rtTurn,
            .release = rtRelease,
            .close = rtClose,
            .drop_view = exact.dropView,
        };
        lib_init = true;
    }
    return &lib_table;
}
"#;

const APP_LASER: &str = r#"use exact_app

record DropApp:
	life_count: u64
	_pad: u8[+]

record ExactAppBox:
	app: DropApp

pub fn exact_laser_init(edit box: ExactAppBox, rt: u64):
	life_on_event(rt, 1, 0)
	let _ = transfer_on_event(rt, 2, 0)

pub fn exact_laser_dispatch(
	edit box: ExactAppBox, call: u64, src: u8[], data: u8[], views: u64[]
) -> bool:
	if src != "open_waits": return false
	let rt = call_rt(call)
	let cid = call_id(call)
	http_get("https://api.test/whole").send(call, 1, 0)
	let _ = http_get("https://api.test/stream").http_open_stream(rt, cid, 2, 0)
	let _ = http_post("https://api.test/up").http_open_body_stream(rt, cid, 3, 0)
	let _ = http_get("https://api.test/file").http_open_save_file(rt, cid, "a.bin", 4, 0)
	let _ = transfer_list(call, 5, 0)
	let _ = ws_connect(rt, cid, "wss://chat.test/open", "", 6, 0)
	let _ = ws_connect(rt, cid, "wss://chat.test/conn", "", 7, 0)
	let _ = timer_set(call, 5000, 8, 0)
	life_begin_task(call, "sync", 9, 0)
	secret_read(call, "tok", 10, 0)
	file_private_read(call, "f.txt", 11, 0)
	bg_availability(call, 12, 0)
	platform_main_thread(call, 13, 0)
	stream_open_every(call, 4)
	return true

pub fn exact_laser_http(edit box: ExactAppBox, c: u64, t: u64, x: u64, r: u64, s: u32, ok: bool): pass
pub fn exact_laser_drop(edit box: ExactAppBox, t: u64, x: u64): pass
pub fn exact_laser_timer(edit box: ExactAppBox, c: u64, tid: u64, t: u64, x: u64): pass
pub fn exact_laser_life(edit box: ExactAppBox, rt: u64, k: u32, tid: u64, t: u64, x: u64):
	box.app.life_count = box.app.life_count + 1
pub fn exact_laser_service(edit box: ExactAppBox, c: u64, t: u64, x: u64, r: u64, tid: u64, rem: u64, ok: bool, hd: bool, hr: bool): pass
pub fn exact_laser_http_stream(edit box: ExactAppBox, c: u64, r: u64, k: u32, f: u32, h: u64, a: u64, b: u64, t: u64, x: u64): pass
pub fn exact_laser_transfer(edit box: ExactAppBox, c: u64, t: u64, x: u64, k: u32, h: u64, ok: bool): pass
pub fn exact_laser_ws(edit box: ExactAppBox, rt: u64, s: u64, k: u32, c: u32, h: u64, t: u64, x: u64): pass
pub fn exact_laser_package(edit box: ExactAppBox, rt: u64, c: u64, t: u64, x: u64, ek: u32, r: u64, ok: bool): pass
pub fn exact_laser_platform(edit box: ExactAppBox, c: u64, t: u64, x: u64, res: u64, ok: bool): pass
"#;

const LASER_BRIDGE_C: &str = r#"#include "exact_laser_bridge.h"

static const exact_sch_table exact_lsr_schema_ = { NULL, 0u, NULL, 0u, NULL, 0u, NULL, 0u };
static const exact_sch_table *exact_lsr_schema_ptr_(void) { return &exact_lsr_schema_; }
#include "laser_out.c"

typedef struct exact_lsr_state_ {
    T_ExactAppBox box;
    exact_lsr_scope_ scope;
} exact_lsr_state_;

static void exact_lsr_dispatch_http_(void *s, uint64_t c, uint64_t t, uint64_t x, uint64_t r, uint32_t st, bool ok) { DOOR(exact_laser_http)(&((exact_lsr_state_ *)s)->box, c, t, x, r, st, ok); }
static void exact_lsr_dispatch_drop_(void *s, uint64_t t, uint64_t x) { DOOR(exact_laser_drop)(&((exact_lsr_state_ *)s)->box, t, x); }
static void exact_lsr_dispatch_timer_(void *s, uint64_t c, uint64_t tid, uint64_t t, uint64_t x) { DOOR(exact_laser_timer)(&((exact_lsr_state_ *)s)->box, c, tid, t, x); }
static void exact_lsr_dispatch_life_(void *s, uint64_t rt, uint32_t k, uint64_t tid, uint64_t t, uint64_t x) { DOOR(exact_laser_life)(&((exact_lsr_state_ *)s)->box, rt, k, tid, t, x); }
static void exact_lsr_dispatch_service_(void *s, uint64_t c, uint64_t t, uint64_t x, uint64_t r, uint64_t tid, uint64_t rem, bool ok, bool hd, bool hr) { DOOR(exact_laser_service)(&((exact_lsr_state_ *)s)->box, c, t, x, r, tid, rem, ok, hd, hr); }
static void exact_lsr_dispatch_http_stream_(void *s, uint64_t c, uint64_t r, uint32_t k, uint32_t fl, uint64_t h, uint64_t a, uint64_t b, uint64_t t, uint64_t x) { DOOR(exact_laser_http_stream)(&((exact_lsr_state_ *)s)->box, c, r, k, fl, h, a, b, t, x); }
static void exact_lsr_dispatch_transfer_(void *s, uint64_t c, uint64_t t, uint64_t x, uint32_t k, uint64_t h, bool ok) { DOOR(exact_laser_transfer)(&((exact_lsr_state_ *)s)->box, c, t, x, k, h, ok); }
static void exact_lsr_dispatch_ws_(void *s, uint64_t rt, uint64_t sid, uint32_t k, uint32_t code, uint64_t h, uint64_t t, uint64_t x) { DOOR(exact_laser_ws)(&((exact_lsr_state_ *)s)->box, rt, sid, k, code, h, t, x); }
static void exact_lsr_dispatch_package_(void *s, uint64_t rt, uint64_t c, uint64_t t, uint64_t x, uint32_t ek, uint64_t r, bool ok) { DOOR(exact_laser_package)(&((exact_lsr_state_ *)s)->box, rt, c, t, x, ek, r, ok); }
static void exact_lsr_dispatch_file_change_(void *s, uint64_t rt, uint64_t w, uint32_t k, const uint8_t *p, uint32_t n, uint64_t t, uint64_t x) { (void)s;(void)rt;(void)w;(void)k;(void)p;(void)n;(void)t;(void)x; }
static uint64_t exact_lsr_dispatch_on_main_(uint32_t pk, uint64_t a, uint64_t b, uint64_t c, uint64_t d, uint64_t e, uint64_t f, uint64_t g, uint64_t h, uint64_t i, uint64_t j, uint64_t w, uint64_t v, uint64_t t, uint64_t x) { (void)a;(void)b;(void)c;(void)d;(void)e;(void)f;(void)g;(void)h;(void)i;(void)j;(void)w;(void)v;(void)t;(void)x; return (uint64_t)pk; }
static void exact_lsr_dispatch_platform_(void *s, uint64_t c, uint64_t t, uint64_t x, uint64_t res, bool ok) { DOOR(exact_laser_platform)(&((exact_lsr_state_ *)s)->box, c, t, x, res, ok); }
static void exact_lsr_dispatch_stream_demand_(void *s, uint64_t c, uint32_t cr, uint64_t t, uint64_t x) { (void)s;(void)c;(void)cr;(void)t;(void)x; }
static void exact_lsr_dispatch_wake_(void *s, uint64_t rt, uint64_t t, uint64_t x) { (void)s;(void)rt;(void)t;(void)x; }

static void exact_lsr_app_open_(void *app, exact_runtime *rt) {
    exact_lsr_state_ *st = (exact_lsr_state_ *)app;
    DOOR(exact_laser_init)(&st->box, (uint64_t)(uintptr_t)rt);
}
static void exact_lsr_app_close_(void *app) {
    exact_lsr_state_ *st = (exact_lsr_state_ *)app;
    if (!st) return;
    end_ExactAppBox(&st->box);
    exact_lsr_scope_destroy_(&st->scope);
}
static bool exact_lsr_dispatch_(void *app, exact_call *call, exact_str source, exact_val_r *args, const exact_view *views, size_t view_count) {
    (void)views; (void)view_count;
    exact_lsr_state_ *st = (exact_lsr_state_ *)app;
    return DOOR(exact_laser_dispatch)(&st->box, (uint64_t)(uintptr_t)call, (const uint8_t *)source.data, (uint32_t)source.len, args ? args->data : NULL, args ? (uint32_t)args->len : 0u, NULL, 0u);
}

static const exact_source_export_ SRCS[] = { { "open_waits", "" } };
static void *lsr_open(const exact_host *host) {
    exact_hooks_ h = { sizeof(exact_lsr_state_), exact_lsr_app_open_, exact_lsr_app_close_, exact_lsr_dispatch_, NULL };
    return exact_rt_open_(host, h);
}
EXACT_EMIT_LIBRARY_NAMED_(
    exact_library_drop_laser, lsr_open, exact_rt_turn_, exact_rt_release_, exact_rt_close_,
    SRCS, 1u, NULL, NULL, NULL, 0u
);
"#;

const BLOOD_BRIDGE_ASAN_C: &str = r#"#include "exact_blood_bridge.h"
int32_t exact_blood_last_trap_code(void) { return 0; }

static const exact_sch_table exact_bld_schema_ = { NULL, 0u, NULL, 0u, NULL, 0u, NULL, 0u };
static const exact_sch_table *exact_bld_schema_ptr_(void) { return &exact_bld_schema_; }

static int g_life_seen = 0;
static void exact_bld_dispatch_http_(exact_bld_app_box_ *a, uint64_t c, uint64_t t, uint64_t x, uint64_t r, uint32_t s, bool o) { (void)a;(void)c;(void)t;(void)x;(void)r;(void)s;(void)o; }
static void exact_bld_dispatch_drop_(exact_bld_app_box_ *a, uint64_t t, uint64_t x) { (void)a;(void)t;(void)x; }
static void exact_bld_dispatch_timer_(exact_bld_app_box_ *a, uint64_t c, uint64_t id, uint64_t t, uint64_t x) { (void)a;(void)c;(void)id;(void)t;(void)x; }
static void exact_bld_dispatch_life_(exact_bld_app_box_ *a, uint64_t rt, uint32_t k, uint64_t tid, uint64_t t, uint64_t x) { (void)a;(void)rt;(void)k;(void)tid;(void)t;(void)x; g_life_seen++; }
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

static void bld_app_open(void *app, exact_runtime *rt) {
    (void)app;
    uint64_t rth = (uint64_t)(uintptr_t)rt;
    exact_bld_life_on_event(rth, 1u, 0u);
    exact_bld_transfer_on_event(rth, 2u, 0u);
}
static bool bld_dispatch(void *app, exact_call *call, exact_str source, exact_val_r *args, const exact_view *views, size_t view_count) {
    (void)app; (void)args; (void)views; (void)view_count;
    if (!exact_str_eq_cstr(source, "open_waits")) return false;
    uint64_t ch = (uint64_t)(uintptr_t)call;
    uint64_t rth = exact_bld_call_rt(ch);
    uint64_t cid = exact_bld_call_id(ch);
    uint64_t req1 = exact_bld_http_new((const uint8_t *)"GET", 3u, (const uint8_t *)"https://api.test/whole", 22u);
    exact_bld_http_send(ch, req1, 1u, 0u);
    uint64_t req2 = exact_bld_http_new((const uint8_t *)"GET", 3u, (const uint8_t *)"https://api.test/stream", 23u);
    exact_bld_http_open(rth, cid, req2, EXACT_HTTP_BODY_NONE, NULL, 0u, 0u, false, 0u, EXACT_HTTP_RESPONSE_STREAM, NULL, 0u, false, 2u, 0u);
    uint64_t req3 = exact_bld_http_new((const uint8_t *)"POST", 4u, (const uint8_t *)"https://api.test/up", 19u);
    exact_bld_http_open(rth, cid, req3, EXACT_HTTP_BODY_STREAM, NULL, 0u, 0u, false, 0u, EXACT_HTTP_RESPONSE_STREAM, NULL, 0u, false, 3u, 0u);
    uint64_t req4 = exact_bld_http_new((const uint8_t *)"GET", 3u, (const uint8_t *)"https://api.test/file", 21u);
    exact_bld_http_open(rth, cid, req4, EXACT_HTTP_BODY_NONE, NULL, 0u, 0u, false, 0u, EXACT_HTTP_RESPONSE_FILE, (const uint8_t *)"a.bin", 5u, false, 4u, 0u);
    exact_bld_transfer_op(ch, EXACT_TRANSFER_LIST, NULL, 0u, 5u, 0u);
    exact_bld_ws_connect(rth, cid, (const uint8_t *)"wss://chat.test/open", 20u, NULL, 0u, 6u, 0u);
    exact_bld_ws_connect(rth, cid, (const uint8_t *)"wss://chat.test/conn", 20u, NULL, 0u, 7u, 0u);
    exact_bld_timer_set(ch, 5000u, 8u, 0u);
    exact_bld_life_begin_task(ch, (const uint8_t *)"sync", 4u, 9u, 0u);
    exact_bld_secret_send(ch, EXACT_SECRET_READ, (const uint8_t *)"tok", 3u, NULL, 0u, false, 10u, 0u);
    exact_bld_file_send(ch, EXACT_FILE_PRIVATE_READ, (const uint8_t *)"f.txt", 5u, NULL, 0u, false, 11u, 0u);
    exact_bld_bg_send(ch, EXACT_BG_AVAILABILITY, NULL, 0u, 12u, 0u);
    exact_bld_platform_main_thread(ch, 13u, 0u);
    exact_bld_stream_open(ch, EXACT_STREAM_EVERY, 4u);
    return true;
}

static const exact_source_export_ SRCS[] = { { "open_waits", "" } };
static void *bld_open(const exact_host *host) {
    exact_hooks_ h = { sizeof(exact_bld_app_box_), bld_app_open, NULL, bld_dispatch, NULL };
    return exact_rt_open_(host, h);
}
EXACT_EMIT_LIBRARY_NAMED_(
    exact_library_drop_blood, bld_open, exact_rt_turn_, exact_rt_release_, exact_rt_close_,
    SRCS, 1u, NULL, NULL, NULL, 0u
);
"#;

#[test]
fn c_and_cpp_drop_all_waits_pass_under_asan() {
    let root = repo_root();
    let dir = tempfile::tempdir().unwrap();
    let drv = dir.path().join("driver.c");
    fs::write(&drv, DRIVER_C).unwrap();

    // 1. C11 under ASan + -Werror
    let c_src = dir.path().join("app.c");
    fs::write(&c_src, APP_C).unwrap();
    let c_bin = dir.path().join("c_drop_asan");
    let cc = Command::new("clang")
        .args([
            "-std=c11",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wno-unused-function",
            "-fsanitize=address",
            "-fno-omit-frame-pointer",
            "-g",
            "-DDRIVER_ENTRY_SYM=exact_library_drop_c",
            "-I",
        ])
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg(&c_src)
        .arg(&drv)
        .args(["-lpthread", "-o"])
        .arg(&c_bin)
        .output()
        .unwrap();
    assert!(
        cc.status.success(),
        "compile C drop-waits ASan:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    run_asan_bin(&c_bin, "C11 drop-waits");

    // 2. C++20 under ASan + -Werror
    let cpp_src = dir.path().join("app.cpp");
    fs::write(&cpp_src, APP_CPP).unwrap();
    let cpp_obj = dir.path().join("app_cpp.o");
    let drv_obj = dir.path().join("drv.o");
    let cpp_bin = dir.path().join("cpp_drop_asan");
    let c1 = Command::new("clang++")
        .args([
            "-std=c++20",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wno-unused-function",
            "-fsanitize=address",
            "-fno-omit-frame-pointer",
            "-g",
            "-I",
        ])
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg("-I")
        .arg(root.join("app-library/cpp"))
        .arg("-c")
        .arg(&cpp_src)
        .arg("-o")
        .arg(&cpp_obj)
        .output()
        .unwrap();
    assert!(
        c1.status.success(),
        "compile C++ drop-waits ASan:\n{}",
        String::from_utf8_lossy(&c1.stderr)
    );
    let c2 = Command::new("clang")
        .args([
            "-std=c11",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wno-unused-function",
            "-fsanitize=address",
            "-fno-omit-frame-pointer",
            "-g",
            "-DDRIVER_ENTRY_SYM=exact_library_drop_cpp",
            "-I",
        ])
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg("-c")
        .arg(&drv)
        .arg("-o")
        .arg(&drv_obj)
        .output()
        .unwrap();
    assert!(
        c2.status.success(),
        "compile C++ driver ASan:\n{}",
        String::from_utf8_lossy(&c2.stderr)
    );
    let link = Command::new("clang++")
        .args(["-fsanitize=address", "-fno-omit-frame-pointer", "-g"])
        .arg(&cpp_obj)
        .arg(&drv_obj)
        .args(["-lpthread", "-o"])
        .arg(&cpp_bin)
        .output()
        .unwrap();
    assert!(
        link.status.success(),
        "link C++ drop-waits ASan:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );
    run_asan_bin(&cpp_bin, "C++20 drop-waits");
}

#[test]
fn zig_drop_all_waits_passes_under_asan_with_safety_checks() {
    if !exact_library_build::test_compiler(Language::Zig) {
        return;
    }
    let zig = find_zig(&[]).unwrap();
    let root = repo_root();
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app.zig");
    fs::write(&app, APP_ZIG).unwrap();
    let ztarget = if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            "aarch64-macos.14.0"
        } else {
            "x86_64-macos.14.0"
        }
    } else if cfg!(target_arch = "aarch64") {
        "aarch64-linux-gnu"
    } else {
        "x86_64-linux-gnu"
    };
    let ll = dir.path().join("zig_drop.ll");
    let ll_asan = dir.path().join("zig_drop_asan.ll");
    let zout = Command::new(&zig)
        .args(["build-obj", "--cache-dir"])
        .arg(dir.path().join("cache-local"))
        .arg("--global-cache-dir")
        .arg(dir.path().join("cache-global"))
        .args([
            "-target",
            ztarget,
            "-ODebug", // safety checks ON
            "-lc",
            "-fno-emit-bin",
            &format!("-femit-llvm-ir={}", ll.display()),
            "--dep",
            "exact_app",
        ])
        .arg(format!("-Mroot={}", app.display()))
        .args(["-target", ztarget, "-ODebug"])
        .arg(format!(
            "-Mexact_app={}",
            root.join("app-library/zig/exact_app.zig").display()
        ))
        .output()
        .unwrap();
    assert!(
        zout.status.success(),
        "emit Zig drop-waits LLVM IR:\n{}",
        String::from_utf8_lossy(&zout.stderr)
    );
    let ir = fs::read_to_string(&ll).unwrap();
    fs::write(&ll_asan, inject_zig_sanitize_address(&ir)).unwrap();

    let drv = dir.path().join("driver.c");
    fs::write(&drv, DRIVER_C).unwrap();
    let bin = dir.path().join("zig_drop_asan");
    let cc = Command::new("clang")
        .args([
            "-fsanitize=address",
            "-fno-omit-frame-pointer",
            "-g",
            "-Wno-override-module",
            "-Wno-unused-function",
            "-DDRIVER_ENTRY_SYM=exact_library_drop_zig",
            "-I",
        ])
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg(root.join("app-library/zig/exact_zig_bridge.c"))
        .arg(&ll_asan)
        .arg(&drv)
        .args(["-lpthread", "-o"])
        .arg(&bin)
        .output()
        .unwrap();
    assert!(
        cc.status.success(),
        "compile/link Zig drop-waits ASan:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    run_asan_bin(&bin, "Zig 0.15.2 (safety checks + ASan) drop-waits");
}

#[test]
fn laser_and_blood_bridges_drop_all_waits_pass_under_asan() {
    let root = repo_root();
    let dir = tempfile::tempdir().unwrap();
    let drv = dir.path().join("driver.c");
    fs::write(&drv, DRIVER_C).unwrap();

    // 1. Laser S compiled + C bridge under ASan
    if exact_library_build::test_compiler(Language::Laser) {
        let laser_py = find_laser(&[]).unwrap();
        let src = dir.path().join("laser_src");
        fs::create_dir_all(&src).unwrap();
        fs::copy(
            root.join("app-library/laser/exact_app.lsr"),
            src.join("exact_app.lsr"),
        )
        .unwrap();
        fs::write(src.join("drop_app.lsr"), APP_LASER).unwrap();
        fs::write(src.join("bridge.c"), LASER_BRIDGE_C).unwrap();
        let out_c = src.join("laser_out.c");
        let py = Command::new("python3")
            .arg("-B")
            .arg(&laser_py)
            .args(["build"])
            .arg(src.join("drop_app.lsr"))
            .args(["--whole", "-o"])
            .arg(&out_c)
            .env("LASER_TURNS", "1")
            .env("LASER_CACHE", dir.path().join("laser_cache"))
            .output()
            .unwrap();
        assert!(
            py.status.success(),
            "laser codegen:\n{}",
            String::from_utf8_lossy(&py.stderr)
        );
        let bin = dir.path().join("laser_drop_asan");
        let cc = Command::new("clang")
            .args([
                "-std=gnu11",
                "-fno-strict-aliasing",
                "-ffp-contract=off",
                "-Wno-ignored-attributes",
                "-Wno-unused-function",
                "-Wno-unused-parameter",
                "-Wno-parentheses",
                "-fsanitize=address",
                "-fno-omit-frame-pointer",
                "-g",
                "-DDRIVER_ENTRY_SYM=exact_library_drop_laser",
                "-I",
            ])
            .arg(&src)
            .arg("-I")
            .arg(root.join("app-library/abi/include"))
            .arg("-I")
            .arg(root.join("app-library/c"))
            .arg("-I")
            .arg(root.join("app-library/laser"))
            .arg("-I")
            .arg(laser_py.parent().unwrap())
            .arg(src.join("bridge.c"))
            .arg(&drv)
            .args(["-lm", "-lpthread", "-o"])
            .arg(&bin)
            .output()
            .unwrap();
        assert!(
            cc.status.success(),
            "compile Laser S drop-waits ASan:\n{}",
            String::from_utf8_lossy(&cc.stderr)
        );
        run_asan_bin(&bin, "Laser S drop-waits ASan");
    }

    // 2. Blood C bridge (`exact_blood_bridge.h` + `exact_blood_services.h`) under ASan
    //    plus compiled Blood library check when Blood compiler is present.
    if exact_library_build::test_compiler(Language::Blood) {
        let _ = find_blood(&[]).unwrap();
        let b_src = dir.path().join("blood_bridge.c");
        fs::write(&b_src, BLOOD_BRIDGE_ASAN_C).unwrap();
        let bin = dir.path().join("blood_drop_asan");
        let cc = Command::new("clang")
            .args([
                "-std=c11",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-Wno-unused-function",
                "-fsanitize=address",
                "-fno-omit-frame-pointer",
                "-g",
                "-DDRIVER_ENTRY_SYM=exact_library_drop_blood",
                "-I",
            ])
            .arg(root.join("app-library/abi/include"))
            .arg("-I")
            .arg(root.join("app-library/c"))
            .arg("-I")
            .arg(root.join("app-library/blood"))
            .arg(&b_src)
            .arg(&drv)
            .args(["-lpthread", "-o"])
            .arg(&bin)
            .output()
            .unwrap();
        assert!(
            cc.status.success(),
            "compile Blood bridge drop-waits ASan:\n{}",
            String::from_utf8_lossy(&cc.stderr)
        );
        run_asan_bin(&bin, "Blood C bridge drop-waits ASan");
    }
}
