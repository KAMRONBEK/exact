//! Runs the shared network rules (`app-library/fixtures/net_rules.rs`) over C11, C++20, Zig 0.15.2,
//! Laser S, and Blood 0.0.28 (LLP 1279 step 6d, second pass).
#![cfg(unix)]

use exact_library_abi as abi;
use exact_library_build::{find_blood, find_laser, find_zig, Language};
use exact_library_carrier::{
    Carrier, ClockSample, Failure, Library, Replies, Request, ServiceOp, Services, Token,
    WsEventWire,
};
use exact_plan::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{mpsc::channel, OnceLock},
    time::Duration,
};

#[path = "../../../fixtures/net_rules.rs"]
mod net_rules;

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn rules_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/net_rules")
}

fn work_dir(lang: &str) -> PathBuf {
    let dir = repo_root()
        .join("target/net-rules-test")
        .join(format!("{lang}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn dylib_ext() -> &'static str {
    if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    }
}

fn load_library(path: &Path, entry_sym: &[u8]) -> Library {
    let lib = unsafe { libloading::Library::new(path) }
        .unwrap_or_else(|e| panic!("dlopen {}: {e}", path.display()));
    let entry: libloading::Symbol<
        unsafe extern "C" fn(*const abi::Platform) -> *const abi::Library,
    > = unsafe { lib.get(entry_sym) }
        .unwrap_or_else(|e| panic!("dlsym {}: {e}", String::from_utf8_lossy(entry_sym)));
    let table = unsafe { entry(&abi::Platform::NONE) };
    // Keep the loaded shared library resident for the lifetime of the test process.
    std::mem::forget(lib);
    unsafe { Library::new(table) }.unwrap()
}

fn build_c() -> Library {
    static LIB: OnceLock<Library> = OnceLock::new();
    LIB.get_or_init(|| {
        let root = repo_root();
        let out = work_dir("c").join(format!("librules_c.{}", dylib_ext()));
        let cc = Command::new("clang")
            .args([
                "-shared",
                "-fPIC",
                "-std=c11",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-Wno-unused-function",
                "-I",
            ])
            .arg(root.join("app-library/abi/include"))
            .arg("-I")
            .arg(root.join("app-library/c"))
            .arg(rules_dir().join("rules_c.c"))
            .args(["-lpthread", "-o"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(
            cc.status.success(),
            "compile C rules:\n{}",
            String::from_utf8_lossy(&cc.stderr)
        );
        load_library(&out, b"exact_library_rules_c\0")
    })
    .clone()
}

fn build_cpp() -> Library {
    static LIB: OnceLock<Library> = OnceLock::new();
    LIB.get_or_init(|| {
        let root = repo_root();
        let out = work_dir("cpp").join(format!("librules_cpp.{}", dylib_ext()));
        let cc = Command::new("clang++")
            .args([
                "-shared",
                "-fPIC",
                "-std=c++20",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-Wno-unused-function",
                "-I",
            ])
            .arg(root.join("app-library/abi/include"))
            .arg("-I")
            .arg(root.join("app-library/c"))
            .arg("-I")
            .arg(root.join("app-library/cpp"))
            .arg(rules_dir().join("rules_cpp.cpp"))
            .args(["-lpthread", "-o"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(
            cc.status.success(),
            "compile C++ rules:\n{}",
            String::from_utf8_lossy(&cc.stderr)
        );
        load_library(&out, b"exact_library_rules_cpp\0")
    })
    .clone()
}

fn build_zig() -> Option<Library> {
    static LIB: OnceLock<Library> = OnceLock::new();
    exact_library_build::test_compiler(Language::Zig).then(|| {
        LIB.get_or_init(|| {
            let zig = find_zig(&[]).unwrap();
            let root = repo_root();
            let dir = work_dir("zig");
            let bridge_obj = dir.join("exact_zig_bridge.o");
            let cc = Command::new("clang")
                .args(["-c", "-fPIC", "-std=c11", "-Wno-unused-function", "-I"])
                .arg(root.join("app-library/abi/include"))
                .arg("-I")
                .arg(root.join("app-library/c"))
                .arg(root.join("app-library/zig/exact_zig_bridge.c"))
                .arg("-o")
                .arg(&bridge_obj)
                .output()
                .unwrap();
            assert!(
                cc.status.success(),
                "compile Zig bridge:\n{}",
                String::from_utf8_lossy(&cc.stderr)
            );
            let out = dir.join(format!("librules_zig.{}", dylib_ext()));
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
            let zc = Command::new(&zig)
                .args([
                    "build-lib",
                    "-dynamic",
                    "-target",
                    ztarget,
                    "-ODebug",
                    "-lc",
                    "--cache-dir",
                ])
                .arg(dir.join("cache-local"))
                .arg("--global-cache-dir")
                .arg(dir.join("cache-global"))
                .args(["--dep", "exact_app"])
                .arg(format!(
                    "-Mroot={}",
                    rules_dir().join("rules_zig.zig").display()
                ))
                .args(["-target", ztarget, "-ODebug"])
                .arg(format!(
                    "-Mexact_app={}",
                    root.join("app-library/zig/exact_app.zig").display()
                ))
                .arg(&bridge_obj)
                .arg(format!("-femit-bin={}", out.display()))
                .output()
                .unwrap();
            assert!(
                zc.status.success(),
                "compile Zig rules:\n{}",
                String::from_utf8_lossy(&zc.stderr)
            );
            load_library(&out, b"exact_library_rules_zig\0")
        })
        .clone()
    })
}

const LASER_BRIDGE_C: &str = r#"#include "exact_laser_bridge.h"

static const exact_sch_table exact_lsr_schema_ = { NULL, 0u };
static const exact_sch_table *exact_lsr_schema_ptr_(void) { return &exact_lsr_schema_; }

void rules_lsr_pkg_send(uint64_t call_h, uint64_t tag, uint64_t ctx) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return;
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    exact_buf a;
    exact_buf_init(&a);
    exact_val_w_list(&a, 1u);
    exact_val_w_cstr(&a, "@0");
    exact_bytes v = { (const uint8_t *)"to", 2u };
    exact_package_call(
        call, "@test/bytes", "send", a.data, a.len, &v, 1u,
        exact_lsr_on_pkg_reply_, exact_lsr_drop_cb_, cb);
    exact_buf_free(&a);
}

#include "laser_out.c"

typedef struct exact_lsr_state_ {
    T_ExactAppBox box;
    exact_lsr_scope_ scope;
} exact_lsr_state_;

static void exact_lsr_dispatch_http_(void *s, uint64_t c, uint64_t t, uint64_t x, uint64_t r, uint32_t st, bool ok) {
    DOOR(exact_laser_http)(&((exact_lsr_state_ *)s)->box, c, t, x, r, st, ok);
}
static void exact_lsr_dispatch_drop_(void *s, uint64_t t, uint64_t x) {
    DOOR(exact_laser_drop)(&((exact_lsr_state_ *)s)->box, t, x);
}
static void exact_lsr_dispatch_timer_(void *s, uint64_t c, uint64_t tid, uint64_t t, uint64_t x) {
    DOOR(exact_laser_timer)(&((exact_lsr_state_ *)s)->box, c, tid, t, x);
}
static void exact_lsr_dispatch_life_(void *s, uint64_t rt, uint32_t k, uint64_t tid, uint64_t t, uint64_t x) {
    DOOR(exact_laser_life)(&((exact_lsr_state_ *)s)->box, rt, k, tid, t, x);
}
static void exact_lsr_dispatch_service_(void *s, uint64_t c, uint64_t t, uint64_t x, uint64_t r, uint64_t tid, uint64_t rem, bool ok, bool hd, bool hr) {
    DOOR(exact_laser_service)(&((exact_lsr_state_ *)s)->box, c, t, x, r, tid, rem, ok, hd, hr);
}
static void exact_lsr_dispatch_http_stream_(void *s, uint64_t c, uint64_t r, uint32_t k, uint32_t fl, uint64_t h, uint64_t a, uint64_t b, uint64_t t, uint64_t x) {
    DOOR(exact_laser_http_stream)(&((exact_lsr_state_ *)s)->box, c, r, k, fl, h, a, b, t, x);
}
static void exact_lsr_dispatch_transfer_(void *s, uint64_t c, uint64_t t, uint64_t x, uint32_t k, uint64_t h, bool ok) {
    DOOR(exact_laser_transfer)(&((exact_lsr_state_ *)s)->box, c, t, x, k, h, ok);
}
static void exact_lsr_dispatch_ws_(void *s, uint64_t rt, uint64_t sid, uint32_t k, uint32_t code, uint64_t h, uint64_t t, uint64_t x) {
    DOOR(exact_laser_ws)(&((exact_lsr_state_ *)s)->box, rt, sid, k, code, h, t, x);
}
static void exact_lsr_dispatch_package_(void *s, uint64_t rt, uint64_t c, uint64_t t, uint64_t x, uint32_t ek, uint64_t r, bool ok) {
    DOOR(exact_laser_package)(&((exact_lsr_state_ *)s)->box, rt, c, t, x, ek, r, ok);
}
static void exact_lsr_dispatch_file_change_(void *s, uint64_t rt, uint64_t w, uint32_t k, const uint8_t *p, uint32_t n, uint64_t t, uint64_t x) { (void)s;(void)rt;(void)w;(void)k;(void)p;(void)n;(void)t;(void)x; }
static uint64_t exact_lsr_dispatch_on_main_(uint32_t pk, uint64_t a, uint64_t b, uint64_t c, uint64_t d, uint64_t e, uint64_t f, uint64_t g, uint64_t h, uint64_t i, uint64_t j, uint64_t w, uint64_t v, uint64_t t, uint64_t x) { (void)a;(void)b;(void)c;(void)d;(void)e;(void)f;(void)g;(void)h;(void)i;(void)j;(void)w;(void)v;(void)t;(void)x; return (uint64_t)pk; }
static void exact_lsr_dispatch_platform_(void *s, uint64_t c, uint64_t t, uint64_t x, uint64_t r, bool ok) {
    DOOR(exact_laser_platform)(&((exact_lsr_state_ *)s)->box, c, t, x, r, ok);
}
static void exact_lsr_dispatch_stream_demand_(void *s, uint64_t c, uint32_t cr, uint64_t t, uint64_t x) { (void)s;(void)c;(void)cr;(void)t;(void)x; }
static void exact_lsr_dispatch_wake_(void *s, uint64_t rt, uint64_t t, uint64_t x) { (void)s;(void)rt;(void)t;(void)x; }

static void exact_lsr_app_close_(void *app) {
    exact_lsr_state_ *st = (exact_lsr_state_ *)app;
    if (!st) return;
    end_ExactAppBox(&st->box);
    exact_lsr_scope_destroy_(&st->scope);
}

static bool exact_lsr_dispatch_(
    void *app, exact_call *call, exact_str source,
    exact_val_r *args, const exact_view *views, size_t view_count
) {
    (void)views; (void)view_count;
    exact_lsr_state_ *st = (exact_lsr_state_ *)app;
    exact_lsr_scope_ *prev = exact_lsr_active_scope_;
    exact_lsr_active_scope_ = &st->scope;
    const uint8_t *dp = (args && args->len > 0) ? args->data : NULL;
    uint32_t dl = args ? (uint32_t)args->len : 0u;
    bool ok = DOOR(exact_laser_dispatch)(
        &st->box, (uint64_t)(uintptr_t)call,
        (const uint8_t *)source.data, (uint32_t)source.len, dp, dl, NULL, 0u);
    exact_lsr_active_scope_ = prev;
    return ok;
}

static const exact_source_export_ RULES_SRCS[] = {
    { "rules open and keep", "" },
    { "rules read kept", "" },
    { "rules package bytes", "" },
    { "rules http error", "" },
    { "rules socket error", "" },
    { "rules transfer error", "" },
};

static void *rules_open(const exact_host *host) {
    exact_hooks_ h;
    memset(&h, 0, sizeof(h));
    h.app_size = sizeof(exact_lsr_state_);
    h.app_close = exact_lsr_app_close_;
    h.dispatch = exact_lsr_dispatch_;
    return exact_rt_open_(host, h);
}

EXACT_EMIT_LIBRARY_NAMED_(
    exact_library_rules_laser,
    rules_open, exact_rt_turn_, exact_rt_release_, exact_rt_close_,
    RULES_SRCS, sizeof(RULES_SRCS) / sizeof(RULES_SRCS[0]),
    NULL, NULL, NULL, 0u
);
"#;

fn build_laser() -> Option<Library> {
    static LIB: OnceLock<Library> = OnceLock::new();
    exact_library_build::test_compiler(Language::Laser).then(|| {
        LIB.get_or_init(|| {
            let laser_py = find_laser(&[]).unwrap();
            let root = repo_root();
            let dir = work_dir("laser");
            let src = dir.join("src");
            fs::create_dir_all(&src).unwrap();
            fs::copy(
                root.join("app-library/laser/exact_app.lsr"),
                src.join("exact_app.lsr"),
            )
            .unwrap();
            fs::copy(
                rules_dir().join("rules_laser.lsr"),
                src.join("rules_laser.lsr"),
            )
            .unwrap();
            fs::write(src.join("bridge.c"), LASER_BRIDGE_C).unwrap();
            let laser_c = src.join("laser_out.c");
            let py = Command::new("python3")
                .arg("-B")
                .arg(&laser_py)
                .args(["build"])
                .arg(src.join("rules_laser.lsr"))
                .args(["--whole", "-o"])
                .arg(&laser_c)
                .env("LASER_TURNS", "1")
                .env("LASER_CACHE", dir.join("cache"))
                .output()
                .unwrap();
            assert!(
                py.status.success(),
                "laser codegen:\n{}",
                String::from_utf8_lossy(&py.stderr)
            );
            let out = dir.join(format!("librules_laser.{}", dylib_ext()));
            let cc = Command::new("clang")
                .args([
                    "-shared",
                    "-fPIC",
                    "-std=gnu11",
                    "-fno-strict-aliasing",
                    "-ffp-contract=off",
                    "-Wno-ignored-attributes",
                    "-Wno-unused-function",
                    "-Wno-unused-parameter",
                    "-Wno-parentheses",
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
                .args(["-lm", "-lpthread", "-o"])
                .arg(&out)
                .output()
                .unwrap();
            assert!(
                cc.status.success(),
                "compile Laser S rules:\n{}",
                String::from_utf8_lossy(&cc.stderr)
            );
            load_library(&out, b"exact_library_rules_laser\0")
        })
        .clone()
    })
}

const BLOOD_BRIDGE_C: &str = r#"#include "exact_blood_bridge.h"

static const exact_sch_table exact_bld_schema_ = { NULL, 0u };
static const exact_sch_table *exact_bld_schema_ptr_(void) { return &exact_bld_schema_; }

extern uint64_t exact_blood_entry_open(uint64_t rt_h);
extern void exact_blood_entry_close(uint64_t h);
extern bool exact_blood_entry_dispatch(
    uint64_t box_h, uint64_t call_h,
    const uint8_t *src, size_t n_src,
    const uint8_t *data, size_t n_data,
    const uint64_t *views, size_t n_views
);
extern void exact_blood_entry_http(uint64_t b, uint64_t c, uint64_t t, uint64_t x, uint64_t r, uint32_t s, bool ok);
extern void exact_blood_entry_drop(uint64_t b, uint64_t t, uint64_t x);
extern void exact_blood_entry_timer(uint64_t b, uint64_t c, uint64_t tid, uint64_t t, uint64_t x);
extern void exact_blood_entry_life(uint64_t b, uint64_t rt, uint32_t k, uint64_t tid, uint64_t t, uint64_t x);
extern void exact_blood_entry_service(uint64_t b, uint64_t c, uint64_t t, uint64_t x, uint64_t r, uint64_t tid, uint64_t rem, bool ok, bool hd, bool hr);
extern void exact_blood_entry_http_stream(uint64_t b, uint64_t c, uint64_t req, uint32_t k, uint32_t fl, uint64_t h, uint64_t a, uint64_t bb, uint64_t t, uint64_t x);
extern void exact_blood_entry_transfer(uint64_t b, uint64_t c, uint64_t t, uint64_t x, uint32_t k, uint64_t h, bool ok);
extern void exact_blood_entry_ws(uint64_t b, uint64_t rt, uint64_t sid, uint32_t k, uint32_t code, uint64_t h, uint64_t t, uint64_t x);
extern void exact_blood_entry_package(uint64_t b, uint64_t rt, uint64_t c, uint64_t t, uint64_t x, uint32_t ek, uint64_t r, bool ok);
extern void exact_blood_entry_platform(uint64_t b, uint64_t c, uint64_t t, uint64_t x, uint64_t r, bool ok);

static void exact_bld_dispatch_http_(exact_bld_app_box_ *box, uint64_t c, uint64_t t, uint64_t x, uint64_t r, uint32_t s, bool ok) {
    exact_blood_entry_http(box->box_handle, c, t, x, r, s, ok);
}
static void exact_bld_dispatch_drop_(exact_bld_app_box_ *box, uint64_t t, uint64_t x) {
    exact_blood_entry_drop(box->box_handle, t, x);
}
static void exact_bld_dispatch_timer_(exact_bld_app_box_ *box, uint64_t c, uint64_t tid, uint64_t t, uint64_t x) {
    exact_blood_entry_timer(box->box_handle, c, tid, t, x);
}
static void exact_bld_dispatch_life_(exact_bld_app_box_ *box, uint64_t rt, uint32_t k, uint64_t tid, uint64_t t, uint64_t x) {
    exact_blood_entry_life(box->box_handle, rt, k, tid, t, x);
}
static void exact_bld_dispatch_service_(exact_bld_app_box_ *box, uint64_t c, uint64_t t, uint64_t x, uint64_t r, uint64_t tid, uint64_t rem, bool ok, bool hd, bool hr) {
    exact_blood_entry_service(box->box_handle, c, t, x, r, tid, rem, ok, hd, hr);
}
static void exact_bld_dispatch_file_change_(exact_bld_app_box_ *box, uint64_t rt, uint64_t w, uint32_t k, const uint8_t *p, size_t n, uint64_t t, uint64_t x) { (void)box;(void)rt;(void)w;(void)k;(void)p;(void)n;(void)t;(void)x; }
static void exact_bld_dispatch_http_stream_(exact_bld_app_box_ *box, uint64_t c, uint64_t req, uint32_t k, uint32_t fl, uint64_t h, uint64_t a, uint64_t b, uint64_t t, uint64_t x) {
    exact_blood_entry_http_stream(box->box_handle, c, req, k, fl, h, a, b, t, x);
}
static void exact_bld_dispatch_transfer_(exact_bld_app_box_ *box, uint64_t c, uint64_t t, uint64_t x, uint32_t k, uint64_t h, bool ok) {
    exact_blood_entry_transfer(box->box_handle, c, t, x, k, h, ok);
}
static void exact_bld_dispatch_ws_(exact_bld_app_box_ *box, uint64_t rt, uint64_t sid, uint32_t k, uint32_t code, uint64_t h, uint64_t t, uint64_t x) {
    exact_blood_entry_ws(box->box_handle, rt, sid, k, code, h, t, x);
}
static void exact_bld_dispatch_package_(exact_bld_app_box_ *box, uint64_t rt, uint64_t c, uint64_t t, uint64_t x, uint32_t ek, uint64_t r, bool ok) {
    exact_blood_entry_package(box->box_handle, rt, c, t, x, ek, r, ok);
}
static uint64_t exact_bld_dispatch_on_main_(uint32_t pk, uint64_t a, uint64_t b, uint64_t c, uint64_t d, uint64_t e, uint64_t f, uint64_t g, uint64_t h, uint64_t i, uint64_t j, uint64_t w, uint64_t v, uint64_t t, uint64_t x) { (void)a;(void)b;(void)c;(void)d;(void)e;(void)f;(void)g;(void)h;(void)i;(void)j;(void)w;(void)v;(void)t;(void)x; return (uint64_t)pk; }
static void exact_bld_dispatch_platform_(exact_bld_app_box_ *box, uint64_t c, uint64_t t, uint64_t x, uint64_t r, bool ok) {
    exact_blood_entry_platform(box->box_handle, c, t, x, r, ok);
}
static void exact_bld_dispatch_stream_demand_(exact_bld_app_box_ *box, uint64_t c, uint32_t cr, uint64_t t, uint64_t x) { (void)box;(void)c;(void)cr;(void)t;(void)x; }
static void exact_bld_dispatch_wake_(exact_bld_app_box_ *box, uint64_t rt, uint64_t t, uint64_t x) { (void)box;(void)rt;(void)t;(void)x; }

void rules_bld_pkg_send(uint64_t call_h, uint64_t tag, uint64_t ctx) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return;
    exact_bld_cb_ *cb = (exact_bld_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    exact_buf a;
    exact_buf_init(&a);
    exact_val_w_list(&a, 1u);
    exact_val_w_cstr(&a, "@0");
    exact_bytes v = { (const uint8_t *)"to", 2u };
    exact_package_call(
        call, "@test/bytes", "send", a.data, a.len, &v, 1u,
        exact_bld_on_pkg_reply_, exact_bld_drop_cb_, cb);
    exact_buf_free(&a);
}

static void exact_bld_app_open_(void *app, exact_runtime *rt) {
    exact_bld_app_box_ *box = (exact_bld_app_box_ *)app;
    box->box_handle = exact_blood_entry_open((uint64_t)(uintptr_t)rt);
}
static void exact_bld_app_close_(void *app) {
    exact_bld_app_box_ *box = (exact_bld_app_box_ *)app;
    if (!box) return;
    if (box->box_handle) {
        exact_blood_entry_close(box->box_handle);
        box->box_handle = 0u;
    }
    exact_bld_scope_destroy_(&box->scope);
}
static bool exact_bld_dispatch_(
    void *app, exact_call *call, exact_str source,
    exact_val_r *args, const exact_view *views, size_t view_count
) {
    (void)views; (void)view_count;
    exact_bld_app_box_ *box = (exact_bld_app_box_ *)app;
    const uint8_t *dp = (args && args->len > 0) ? args->data : NULL;
    size_t dl = args ? args->len : 0u;
    return exact_blood_entry_dispatch(
        box->box_handle, (uint64_t)(uintptr_t)call,
        (const uint8_t *)source.data, source.len, dp, dl, NULL, 0u);
}

static const exact_source_export_ RULES_SRCS[] = {
    { "rules open and keep", "" },
    { "rules read kept", "" },
    { "rules package bytes", "" },
    { "rules http error", "" },
    { "rules socket error", "" },
    { "rules transfer error", "" },
};

static void *rules_open(const exact_host *host) {
    exact_hooks_ h;
    memset(&h, 0, sizeof(h));
    h.app_size = sizeof(exact_bld_app_box_);
    h.app_open = exact_bld_app_open_;
    h.app_close = exact_bld_app_close_;
    h.dispatch = exact_bld_dispatch_;
    return exact_rt_open_(host, h);
}

EXACT_EMIT_LIBRARY_NAMED_(
    exact_bld_library_entry,
    rules_open, exact_rt_turn_, exact_rt_release_, exact_rt_close_,
    RULES_SRCS, sizeof(RULES_SRCS) / sizeof(RULES_SRCS[0]),
    NULL, NULL, NULL, 0u
);
"#;

fn build_blood() -> Option<Library> {
    static LIB: OnceLock<Library> = OnceLock::new();
    exact_library_build::test_compiler(Language::Blood).then(|| {
        LIB.get_or_init(|| {
            let blood = find_blood(&[]).unwrap();
            let root = repo_root();
            let dir = work_dir("blood");
            let pkg = dir.join("pkg");
            let src = pkg.join("src");
            let inc = pkg.join("include");
            fs::create_dir_all(&src).unwrap();
            fs::create_dir_all(&inc).unwrap();

            for p in [
                "app-library/abi/include/exact_library.h",
                "app-library/c/exact_app.h",
                "app-library/c/exact_net.h",
                "app-library/c/exact_services.h",
                "app-library/c/exact_services_internal.h",
                "app-library/c/exact_slab.h",
                "app-library/c/exact_json.h",
                "app-library/c/exact_schema_json.h",
                "app-library/blood/exact_blood_bridge.h",
                "app-library/blood/exact_blood_services.h",
                "app-library/blood/exact_blood_net.h",
            ] {
                let full = root.join(p);
                fs::copy(&full, inc.join(full.file_name().unwrap())).unwrap();
            }
            fs::copy(
                root.join("app-library/blood/exact_app.blood"),
                src.join("exact_app.blood"),
            )
            .unwrap();
            fs::copy(
                root.join("app-library/blood/exact_net.blood"),
                src.join("exact_net.blood"),
            )
            .unwrap();
            fs::copy(
                rules_dir().join("rules_blood.blood"),
                src.join("main.blood"),
            )
            .unwrap();
            fs::write(src.join("bridge.c"), BLOOD_BRIDGE_C).unwrap();
            fs::write(
                pkg.join("package.blood"),
                r#"Package {
  name: "rules_blood"
  ffi: Ffi {
    symbols: ["exact_bld_*", "exact_blood_entry_*", "rules_bld_*", "exact_library_rules_blood"]
    common: Link {
      c_sources: ["src/bridge.c"]
      include_dirs: ["include"]
      c_flags: ["-std=c11", "-Wno-unused-function", "-Wno-unused-parameter"]
    }
  }
}
"#,
            )
            .unwrap();

            let out = dir.join(format!("librules_blood.{}", dylib_ext()));
            let mut cmd = Command::new(&blood);
            cmd.current_dir(&pkg)
                .args([
                    "build",
                    "rules_blood",
                    "--emit",
                    "cdylib",
                    "--dev",
                    "--rt-prefix",
                    "exact_blood",
                    "-o",
                ])
                .arg(&out)
                .env("BLOOD_OFFLINE", "1");
            if cfg!(target_os = "macos") && Path::new("/usr/bin/clang").is_file() {
                cmd.env("BLOOD_CC", "/usr/bin/clang");
            }
            let res = cmd.output().unwrap();
            assert!(
                res.status.success(),
                "compile Blood rules:\nstdout: {}\nstderr: {}",
                String::from_utf8_lossy(&res.stdout),
                String::from_utf8_lossy(&res.stderr)
            );
            load_library(&out, b"exact_library_rules_blood\0")
        })
        .clone()
    })
}

mod c_rules {
    use super::{build_c, net_rules};
    // C is a callback kit without coroutines, task time limits, or pull-buffered
    // streams/subscriptions; rules left out:
    // - two_tasks_read_one_socket (no coroutine tasks)
    // - two_tasks_read_one_reply (no coroutine tasks)
    // - stopped_read_leaves_the_reply_open (no per-read awaitable or timeout)
    // - time_limit_loses_no_bytes (no task time-limit combinator)
    // - reply_that_ends_first_ends_the_upload (no async BodySender channel)
    // - closed_upload_ends_a_waiting_send (no async BodySender channel)
    // - package_events_wait_for_a_reader (push callback, not pull next())
    // - stopped_event_read_still_unsubscribes (no per-read awaitable or timeout)
    net_rules::net_rules!(build_c:
        open_socket_outlives_its_call
        connecting_socket_closes_with_its_call
        package_bytes_travel_beside_the_value
        errors_have_the_same_codes
    );
}

mod cpp_rules {
    use super::{build_cpp, net_rules};
    net_rules::net_rules!(build_cpp:
        open_socket_outlives_its_call
        connecting_socket_closes_with_its_call
        two_tasks_read_one_socket
        two_tasks_read_one_reply
        stopped_read_leaves_the_reply_open
        time_limit_loses_no_bytes
        reply_that_ends_first_ends_the_upload
        closed_upload_ends_a_waiting_send
        package_bytes_travel_beside_the_value
        package_events_wait_for_a_reader
        stopped_event_read_still_unsubscribes
        errors_have_the_same_codes
    );
}

mod zig_rules {
    use super::{build_zig, net_rules};
    // Zig is a callback kit without coroutines, task time limits, or pull-buffered
    // streams/subscriptions; rules left out:
    // - two_tasks_read_one_socket (no coroutine tasks)
    // - two_tasks_read_one_reply (no coroutine tasks)
    // - stopped_read_leaves_the_reply_open (no per-read awaitable or timeout)
    // - time_limit_loses_no_bytes (no task time-limit combinator)
    // - reply_that_ends_first_ends_the_upload (no async BodySender channel)
    // - closed_upload_ends_a_waiting_send (no async BodySender channel)
    // - package_events_wait_for_a_reader (push callback, not pull next())
    // - stopped_event_read_still_unsubscribes (no per-read awaitable or timeout)
    net_rules::net_rules!(optional build_zig:
        open_socket_outlives_its_call
        connecting_socket_closes_with_its_call
        package_bytes_travel_beside_the_value
        errors_have_the_same_codes
    );
}

mod laser_rules {
    use super::{build_laser, net_rules};
    // Laser S is a callback kit without coroutines, task time limits, or pull-buffered
    // streams/subscriptions; rules left out:
    // - two_tasks_read_one_socket (no coroutine tasks)
    // - two_tasks_read_one_reply (no coroutine tasks)
    // - stopped_read_leaves_the_reply_open (no per-read awaitable or timeout)
    // - time_limit_loses_no_bytes (no task time-limit combinator)
    // - reply_that_ends_first_ends_the_upload (no async BodySender channel)
    // - closed_upload_ends_a_waiting_send (no async BodySender channel)
    // - package_events_wait_for_a_reader (push callback, not pull next())
    // - stopped_event_read_still_unsubscribes (no per-read awaitable or timeout)
    net_rules::net_rules!(optional build_laser:
        open_socket_outlives_its_call
        connecting_socket_closes_with_its_call
        package_bytes_travel_beside_the_value
        errors_have_the_same_codes
    );
}

mod blood_rules {
    use super::{build_blood, net_rules};
    // Blood is a callback kit without coroutines, task time limits, or pull-buffered
    // streams/subscriptions; rules left out:
    // - two_tasks_read_one_socket (no coroutine tasks)
    // - two_tasks_read_one_reply (no coroutine tasks)
    // - stopped_read_leaves_the_reply_open (no per-read awaitable or timeout)
    // - time_limit_loses_no_bytes (no task time-limit combinator)
    // - reply_that_ends_first_ends_the_upload (no async BodySender channel)
    // - closed_upload_ends_a_waiting_send (no async BodySender channel)
    // - package_events_wait_for_a_reader (push callback, not pull next())
    // - stopped_event_read_still_unsubscribes (no per-read awaitable or timeout)
    net_rules::net_rules!(optional build_blood:
        open_socket_outlives_its_call
        connecting_socket_closes_with_its_call
        package_bytes_travel_beside_the_value
        errors_have_the_same_codes
    );
}

struct Collect(std::sync::mpsc::Sender<ServiceOp>);

impl Services for Collect {
    fn send(&mut self, _: Token, _: Request) {}
    fn stop(&mut self, _: Token) {}
    fn close_opening(&mut self, _: u64) {}
    fn clock(&mut self) -> Option<ClockSample> {
        None
    }
    fn service(&mut self, op: ServiceOp) {
        let _ = self.0.send(op);
    }
}

#[test]
fn notice_of_a_user_initiated_transfer_all_five_languages() {
    for (name, lib) in [
        ("C", Some(build_c())),
        ("C++", Some(build_cpp())),
        ("Zig", build_zig()),
        ("Laser S", build_laser()),
        ("Blood", build_blood()),
    ] {
        let Some(lib) = lib else { continue };
        let (ops_tx, ops_rx) = channel();
        let carrier = Carrier::start(lib, move |_| Collect(ops_tx));
        let args = Value::list(vec![]).to_bytes();
        carrier.ask("rules transfer notice", args, vec![], |_| {});
        let ServiceOp::Transfer { req, .. } = ops_rx.recv_timeout(Duration::from_secs(5)).unwrap()
        else {
            panic!("{name}: expected a transfer");
        };
        let text = |s: &str| Value::from(s);
        let notice = vec![text("Sending photos"), Value::some(text("42 pictures"))];
        let want = Value::list(vec![
            text("PUT"),
            text("https://api.test/photos"),
            Value::list(vec![]),
            text("photos.zip"),
            Value::some(Value::list(notice)),
        ]);
        assert_eq!(req.transfer_id, "photos", "{name}");
        assert_eq!(Value::from_bytes(&req.extra).unwrap(), want, "{name}");
    }
}

#[test]
fn refused_handshake_status_and_headers_all_five_languages() {
    for (name, lib) in [
        ("C", Some(build_c())),
        ("C++", Some(build_cpp())),
        ("Zig", build_zig()),
        ("Laser S", build_laser()),
        ("Blood", build_blood()),
    ] {
        let Some(lib) = lib else { continue };
        let (ops_tx, ops_rx) = channel();
        let (rep_tx, rep_rx) = channel::<Replies>();
        let carrier = Carrier::start(lib, move |replies| {
            rep_tx.send(replies).unwrap();
            Collect(ops_tx)
        });
        let replies = rep_rx.recv().unwrap();
        let (ans_tx, ans_rx) = channel();
        carrier.ask(
            "rules socket error",
            Value::list(vec![]).to_bytes(),
            vec![],
            move |res| {
                let _ = ans_tx.send(match res {
                    Ok(a) => Value::from_bytes(a.bytes())
                        .unwrap()
                        .as_str()
                        .unwrap()
                        .to_owned(),
                    Err(Failure::App { code, message }) => format!("{code}: {message}"),
                    Err(other) => format!("{other:?}"),
                });
            },
        );
        let ServiceOp::WsConnect {
            opening, socket, ..
        } = ops_rx.recv_timeout(Duration::from_secs(5)).unwrap()
        else {
            panic!("{name}: expected WsConnect");
        };
        replies.push_ws(
            opening,
            socket,
            WsEventWire::Failed {
                kind: abi::net_error_kind::OTHER,
                reason: "forbidden".into(),
                status: Some(403),
                headers: vec![("X-Reason".into(), "blocked-by-policy".into())],
            },
        );
        let got = ans_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(
            got, "E_SOCKET http status 403 blocked-by-policy",
            "{name} failed to read refused handshake status + headers"
        );
    }
}
