//! Compiles and runs `apple/native-views/LibraryServices.swift` directly on macOS against C
//! probes verifying teardown, scoped cancellation, `ExactBgCancel` concurrency, `ExpireBox`
//! exact-once ownership, and zero-deadlock `runOnMainAbortable` during `stop()` (`LLP 1279`).
#![cfg(target_os = "macos")]

use exact_apple_tool::{build::LIBRARY_SERVICES_HEADER, root};
use std::fs;
use std::process::Command;

#[test]
fn library_services_swift_teardown_cancellation_and_zero_deadlock() {
    let dir = tempfile::tempdir().unwrap();
    let header = dir.path().join("bridge.h");
    let stub_c = dir.path().join("stubs.c");
    let stub_o = dir.path().join("stubs.o");
    let bin = dir.path().join("LibraryServicesHostTest");

    fs::write(
        &header,
        format!(
            "#include <stdbool.h>\n#include <stddef.h>\n#include <stdint.h>\n\
             {LIBRARY_SERVICES_HEADER}\
             void *test_life_pusher_new(void);\n\
             int test_life_free_count(void);\n\
             int test_life_uaf_count(void);\n\
             int test_bg_cancel_uaf_count(void);\n\
             int test_bg_cancel_double_free_count(void);\n\
             int test_bg_cancel_live_count(void);\n\
             int test_bg_cancel_trigger_count(void);\n"
        ),
    )
    .unwrap();

    fs::write(
        &stub_c,
        r#"
#include <stdatomic.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>

typedef struct { atomic_int state; } Handle;
static atomic_int life_freed = 0;
static atomic_int life_uaf = 0;
static atomic_int bg_uaf = 0;
static atomic_int bg_double_free = 0;
static atomic_int bg_live = 0;
static atomic_int bg_trigger = 0;

void *test_life_pusher_new(void) {
    Handle *h = calloc(1, sizeof(Handle));
    atomic_store(&h->state, 1);
    return h;
}
int test_life_free_count(void) { return atomic_load(&life_freed); }
int test_life_uaf_count(void) { return atomic_load(&life_uaf); }
int test_bg_cancel_uaf_count(void) { return atomic_load(&bg_uaf); }
int test_bg_cancel_double_free_count(void) { return atomic_load(&bg_double_free); }
int test_bg_cancel_live_count(void) { return atomic_load(&bg_live); }
int test_bg_cancel_trigger_count(void) { return atomic_load(&bg_trigger); }

void *exact_library_services_install(
    void *w, void *h, const void *hooks, const void *folders, const uint8_t *ag, size_t ag_len
) {
    (void)w; (void)h; (void)hooks; (void)folders; (void)ag; (void)ag_len;
    return test_life_pusher_new();
}
void exact_library_push_life(void *p, uint8_t kind, uint64_t task_id) {
    (void)kind; (void)task_id;
    if (!p) return;
    Handle *h = (Handle *)p;
    if (atomic_load(&h->state) != 1) atomic_fetch_add(&life_uaf, 1);
}
void exact_library_life_free(void *p) {
    if (!p) return;
    Handle *h = (Handle *)p;
    int prev = atomic_exchange(&h->state, 2);
    if (prev != 1) atomic_fetch_add(&life_uaf, 1);
    atomic_fetch_add(&life_freed, 1);
}
void *exact_library_background_cancel_new(void) {
    Handle *h = calloc(1, sizeof(Handle));
    atomic_store(&h->state, 1);
    atomic_fetch_add(&bg_live, 1);
    return h;
}
void exact_library_background_cancel_trigger(void *p) {
    if (!p) return;
    Handle *h = (Handle *)p;
    if (atomic_load(&h->state) != 1) atomic_fetch_add(&bg_uaf, 1);
    atomic_fetch_add(&bg_trigger, 1);
}
void exact_library_background_cancel_free(void *p) {
    if (!p) return;
    Handle *h = (Handle *)p;
    int prev = atomic_exchange(&h->state, 2);
    if (prev != 1) atomic_fetch_add(&bg_double_free, 1);
    atomic_fetch_sub(&bg_live, 1);
}
int32_t exact_library_background_run(
    const uint8_t *plan, size_t plan_len, const void *l,
    const uint8_t *s, size_t s_len, const uint8_t *a, size_t a_len,
    uint64_t ms, void *c, const void *f, const uint8_t *ag, size_t ag_len,
    const void *http, const void *transfers, const void *sockets,
    void *ctx, void (*write)(void *, const uint8_t *, size_t)
) {
    (void)plan; (void)plan_len; (void)l; (void)s; (void)s_len; (void)a; (void)a_len;
    (void)ms; (void)c; (void)f; (void)ag; (void)ag_len;
    (void)http; (void)transfers; (void)sockets; (void)ctx; (void)write;
    return 0;
}
"#,
    )
    .unwrap();

    let clang = Command::new("xcrun")
        .args(["clang", "-c", "-o"])
        .arg(&stub_o)
        .arg(&stub_c)
        .output()
        .expect("run clang");
    assert!(
        clang.status.success(),
        "clang failed: {}",
        String::from_utf8_lossy(&clang.stderr)
    );

    let swiftc = Command::new("xcrun")
        .args([
            "swiftc",
            "-swift-version",
            "5",
            "-parse-as-library",
            "-import-objc-header",
        ])
        .arg(&header)
        .arg(root().join("apple/native-views/LibraryServices.swift"))
        .arg(root().join("apple/tool/tests/LibraryServicesHostTest.swift"))
        .arg(&stub_o)
        .args([
            "-framework",
            "AppKit",
            "-framework",
            "LocalAuthentication",
            "-o",
        ])
        .arg(&bin)
        .output()
        .expect("run swiftc");
    assert!(
        swiftc.status.success(),
        "swiftc failed:\n{}",
        String::from_utf8_lossy(&swiftc.stderr)
    );

    let run = Command::new(&bin).output().expect("run swift host test");
    let stdout = String::from_utf8_lossy(&run.stdout);
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        run.status.success() && stdout.contains("LibraryServicesHostTest passed"),
        "LibraryServicesHostTest failed:\nstdout: {stdout}\nstderr: {stderr}"
    );
}
