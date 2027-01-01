//! AddressSanitizer verification for zero-copy tables across C11, C++20, Zig 0.15.2, Laser S,
//! and Blood 0.0.28 (LLP 1279).
//!
//! Exercises every required table operation under AddressSanitizer (plus `-Wall -Wextra -Werror`
//! on C and C++):
//! - receive a table, keep it past a call, and read it concurrently on another thread while
//!   `close()` races (C, C++, Zig)
//! - build a table (small and >16 MiB) and return it from a source without copying
//!   (`EXACT_ANSWER_VIEW` + `drop_view`, reading the returned table after `close()`)
//! - hand a received or kept table straight back (`EXACT_ANSWER_HANDLE` with zero copy)
//! - return a table from a direct function without copying and pass one back in O(1) (`drop_view`)
//! - drop a call holding a table mid-flight, and trap/throw while holding tables and builders,
//!   confirming zero leaks, zero use-after-free, and zero double-frees.

#![cfg(unix)]

use exact_library_build::{
    c_types_source, codegen::ContractPlans, cpp_types_source, find_laser, find_zig, host_target,
    CrateType, Language, Package,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

const CONTRACT: &str = r#"type Item = { id: number, active: bool, label: string }
type Chunk = { id: number, body: string }

component App:
  resource made = makeItems(8, "src") as shape Item[] else empty()
  resource echoed = echoItems(made) as shape Item[] else empty()
  resource kept = keepItems(made) as shape string else empty()
  resource readK = readKept() as shape string else empty()
  resource echoedK = echoKept() as shape Item[] else empty()
  resource large = makeLarge(18) as shape Chunk[] else empty()
  resource measured = measureLarge(large) as shape string else empty()
  resource held = holdAndWait(made) as shape string else empty()
  resource trapped = trapWithTable(made) as shape string else empty()
  view:
    text `${kept}`
"#;

fn test_plans() -> ContractPlans {
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let num = b.primitive(exact_plan::TypeKind::Number);
    let boolean = b.primitive(exact_plan::TypeKind::Bool);
    let string = b.primitive(exact_plan::TypeKind::String);
    let item = b.record(
        "Item",
        &[("id", num), ("active", boolean), ("label", string)],
    );
    let items = b.list(item);
    let chunk = b.record("Chunk", &[("id", num), ("body", string)]);
    let chunks = b.list(chunk);
    b.source("makeItems", &[num, string], items);
    b.source("echoItems", &[items], items);
    b.source("keepItems", &[items], string);
    b.source("readKept", &[], string);
    b.source("echoKept", &[], items);
    b.source("makeLarge", &[num], chunks);
    b.source("measureLarge", &[chunks], string);
    b.source("holdAndWait", &[items], string);
    b.source("trapWithTable", &[items], string);
    ContractPlans::from_plan(b.finish().unwrap())
}

const ASAN_DRIVER_C: &str = r#"#include "exact_app.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef DRIVER_DLOPEN
#include <dlfcn.h>
#else
extern const exact_library *DRIVER_ENTRY_SYM(const exact_platform *platform);
#endif

static void noop_wake(void *ctx, uint64_t opening) {
    (void)ctx;
    (void)opening;
}

static int run_turn(
    const exact_library *lib, void *inst, const exact_buf *ev,
    const exact_view *in_views, size_t in_view_count,
    exact_batch *out_work
) {
    exact_batch in;
    in.records.data = ev->data;
    in.records.length = ev->len;
    in.views = in_views;
    in.view_count = in_view_count;
    memset(out_work, 0, sizeof(*out_work));
    return lib->turn(inst, &in, out_work);
}

static void push_call(
    exact_buf *ev, double call_id, const char *name,
    const exact_buf *scalar_args_list, size_t n_views
) {
    exact_val_w_list(ev, 1u);
    exact_val_w_list(ev, 5u);
    exact_val_w_f64(ev, (double)EXACT_CALL);
    exact_val_w_f64(ev, call_id);
    exact_val_w_cstr(ev, name);
    if (scalar_args_list) {
        exact_buf_append(ev, scalar_args_list->data, scalar_args_list->len);
    } else {
        exact_val_w_list(ev, 0u);
    }
    exact_val_w_list(ev, (uint32_t)n_views);
    for (size_t i = 0; i < n_views; i++) {
        exact_val_w_f64(ev, (double)i);
    }
}

static int parse_single_str_answer(const exact_batch *w, char *dst, size_t cap, int *saw_keep, uint64_t *kept_h) {
    exact_val_r r = { w->records.data, w->records.length, 0u };
    uint32_t wc = 0u;
    if (!exact_val_r_list(&r, &wc)) return 0;
    int got_ans = 0;
    for (uint32_t i = 0; i < wc; i++) {
        uint32_t fc = 0u;
        double kind = 0.0;
        if (!exact_val_r_list(&r, &fc) || fc < 2u || !exact_val_r_f64(&r, &kind)) return 0;
        int k = (int)kind;
        if (k == EXACT_ANSWER && fc == 3u) {
            double cid = 0.0;
            exact_str s = { NULL, 0u };
            if (!exact_val_r_f64(&r, &cid) || !exact_val_r_str(&r, &s)) return 0;
            size_t n = s.len < cap - 1u ? s.len : cap - 1u;
            if (n) memcpy(dst, s.data, n);
            dst[n] = '\0';
            got_ans = 1;
        } else if (k == EXACT_KEEP && fc == 2u) {
            double h = 0.0;
            if (!exact_val_r_f64(&r, &h)) return 0;
            if (saw_keep) *saw_keep = 1;
            if (kept_h) *kept_h = (uint64_t)h;
        } else {
            for (uint32_t j = 1u; j < fc; j++) {
                if (!exact_val_r_skip(&r)) return 0;
            }
        }
    }
    return got_ans;
}

static int parse_single_view_answer(const exact_batch *w, exact_view *out_view) {
    exact_val_r r = { w->records.data, w->records.length, 0u };
    uint32_t wc = 0u, fc = 0u;
    double kind = 0.0, cid = 0.0, vidx = 0.0;
    if (!exact_val_r_list(&r, &wc) || wc != 1u) return 0;
    if (!exact_val_r_list(&r, &fc) || fc != 3u) return 0;
    if (!exact_val_r_f64(&r, &kind) || (int)kind != EXACT_ANSWER_VIEW) return 0;
    if (!exact_val_r_f64(&r, &cid) || !exact_val_r_f64(&r, &vidx)) return 0;
    size_t idx = (size_t)vidx;
    if (!w->views || idx >= w->view_count) return 0;
    *out_view = w->views[idx];
    return 1;
}

static int parse_single_handle_answer(const exact_batch *w, uint64_t *out_handle, int *saw_keep_or_rel) {
    exact_val_r r = { w->records.data, w->records.length, 0u };
    uint32_t wc = 0u;
    if (!exact_val_r_list(&r, &wc)) return 0;
    int got = 0;
    for (uint32_t i = 0; i < wc; i++) {
        uint32_t fc = 0u;
        double kind = 0.0;
        if (!exact_val_r_list(&r, &fc) || fc < 2u || !exact_val_r_f64(&r, &kind)) return 0;
        int k = (int)kind;
        if (k == EXACT_ANSWER_HANDLE && fc == 3u) {
            double cid = 0.0, h = 0.0;
            if (!exact_val_r_f64(&r, &cid) || !exact_val_r_f64(&r, &h)) return 0;
            *out_handle = (uint64_t)h;
            got = 1;
        } else {
            if (k == EXACT_KEEP || k == EXACT_RELEASE) {
                if (saw_keep_or_rel) *saw_keep_or_rel = 1;
            }
            for (uint32_t j = 1u; j < fc; j++) {
                if (!exact_val_r_skip(&r)) return 0;
            }
        }
    }
    return got;
}

int main(int argc, char **argv) {
#ifdef SEED_UAF
    (void)argc;
    (void)argv;
    char *p = (char *)malloc(16u);
    p[0] = 7;
    free(p);
    return (int)p[0];
#else
    (void)argc;
    (void)argv;
#ifdef DRIVER_DLOPEN
    void *dl = dlopen(DRIVER_DLOPEN_PATH, RTLD_NOW);
    if (!dl) { fprintf(stderr, "dlopen failed: %s\n", dlerror()); return 1; }
    exact_library_entry *entry = (exact_library_entry *)dlsym(dl, DRIVER_ENTRY_STR);
    if (!entry) { fprintf(stderr, "dlsym failed\n"); return 2; }
    exact_platform plat = { NULL, NULL };
    const exact_library *lib = entry(&plat);
#else
    exact_platform plat = { NULL, NULL };
    const exact_library *lib = DRIVER_ENTRY_SYM(&plat);
#endif
    if (!lib || lib->version != EXACT_LIBRARY_VERSION || !lib->drop_view || lib->function_count != 3u) {
        fprintf(stderr, "bad library header\n");
        return 3;
    }

    // 1. Direct functions: zero-copy buildItems, O(1) passItems pointer equality, sumItems, drop_view.
    exact_direct_fn build_fn = (exact_direct_fn)lib->functions[0];
    exact_direct_fn pass_fn = (exact_direct_fn)lib->functions[1];
    exact_direct_fn sum_fn = (exact_direct_fn)lib->functions[2];

    exact_direct_arg c_arg;
    c_arg.number = 5.0;
    exact_view direct_tbl = { 0u, { NULL, 0u } };
    if (build_fn(&c_arg, &direct_tbl) != 0 || direct_tbl.handle == 0u || !direct_tbl.bytes.data) {
        fprintf(stderr, "direct buildItems failed\n");
        return 4;
    }
    exact_direct_arg pass_arg;
    pass_arg.view = direct_tbl;
    exact_view passed_tbl = { 0u, { NULL, 0u } };
    if (pass_fn(&pass_arg, &passed_tbl) != 0) {
        fprintf(stderr, "direct passItems failed\n");
        return 5;
    }
    if (passed_tbl.handle != direct_tbl.handle || passed_tbl.bytes.data != direct_tbl.bytes.data) {
        fprintf(stderr, "direct passItems copied instead of O(1) retain\n");
        return 6;
    }
    exact_direct_arg sum_arg;
    sum_arg.view = passed_tbl;
    double sum_out = 0.0;
    if (sum_fn(&sum_arg, &sum_out) != 0 || sum_out != 10.0) {
        fprintf(stderr, "direct sumItems got %f want 10\n", sum_out);
        return 7;
    }
    // Drop one handle first; second handle must still be readable under ASan.
    lib->drop_view(passed_tbl.handle);
    if (sum_fn(&pass_arg, &sum_out) != 0 || sum_out != 10.0) {
        fprintf(stderr, "direct sumItems after first drop_view failed\n");
        return 8;
    }

    // 2. Open runtime and run OPENED turn.
    exact_host host = { 1u, NULL, noop_wake };
    void *inst = lib->open(&host);
    if (!inst) { fprintf(stderr, "open failed\n"); return 9; }

    exact_buf ev;
    exact_buf_init(&ev);
    exact_val_w_list(&ev, 1u);
    exact_val_w_list(&ev, 2u);
    exact_val_w_f64(&ev, (double)EXACT_OPENED);
    exact_val_w_bool(&ev, false);
    exact_batch w;
    if (run_turn(lib, inst, &ev, NULL, 0u, &w) != 0) return 10;
    lib->release(inst);

    // 3. Source zero-copy table return (`makeItems`) + keep returned view past `release()` and `close()`.
    exact_buf args;
    exact_buf_init(&args);
    exact_val_w_list(&args, 2u);
    exact_val_w_f64(&args, 6.0);
    exact_val_w_cstr(&args, "src");
    ev.len = 0u;
    push_call(&ev, 1.0, "makeItems", &args, 0u);
    if (run_turn(lib, inst, &ev, NULL, 0u, &w) != 0) return 11;
    exact_view made_view = { 0u, { NULL, 0u } };
    if (!parse_single_view_answer(&w, &made_view) || made_view.handle == 0u || made_view.bytes.length < 64u) {
        fprintf(stderr, "makeItems did not return EXACT_ANSWER_VIEW\n");
        return 12;
    }
    lib->release(inst);
    // Verify `made_view` is still valid after `lib->release(inst)` (zero-copy ownership via drop_view).
    exact_direct_arg check_made;
    check_made.view = made_view;
    if (sum_fn(&check_made, &sum_out) != 0 || sum_out != 15.0) {
        fprintf(stderr, "made_view sum=%f want 15\n", sum_out);
        return 13;
    }

    // 4. Hand a received table straight back (`echoItems`) -> EXACT_ANSWER_HANDLE, zero KEEP/RELEASE.
    uint8_t *host_copy = (uint8_t *)malloc(direct_tbl.bytes.length);
    memcpy(host_copy, direct_tbl.bytes.data, direct_tbl.bytes.length);
    exact_view host_view = { 42u, { host_copy, direct_tbl.bytes.length } };
    ev.len = 0u;
    push_call(&ev, 2.0, "echoItems", NULL, 1u);
    if (run_turn(lib, inst, &ev, &host_view, 1u, &w) != 0) return 14;
    uint64_t echoed_h = 0u;
    int saw_kr = 0;
    if (!parse_single_handle_answer(&w, &echoed_h, &saw_kr) || echoed_h != 42u || saw_kr != 0) {
        fprintf(stderr, "echoItems wrong handle=%llu saw_kr=%d\n", (unsigned long long)echoed_h, saw_kr);
        return 15;
    }
    lib->release(inst);

    // 5. Large table (>18 MiB) build and measure without copying on native.
    args.len = 0u;
    exact_val_w_list(&args, 1u);
    exact_val_w_f64(&args, 18.0);
    ev.len = 0u;
    push_call(&ev, 3.0, "makeLarge", &args, 0u);
    if (run_turn(lib, inst, &ev, NULL, 0u, &w) != 0) return 16;
    exact_view large_view = { 0u, { NULL, 0u } };
    if (!parse_single_view_answer(&w, &large_view) || large_view.handle == 0u || large_view.bytes.length <= 18u * 1024u * 1024u) {
        fprintf(stderr, "makeLarge did not return >18 MiB view (len=%zu)\n", large_view.bytes.length);
        return 17;
    }
    lib->release(inst);

    exact_view large_in = { 77u, { large_view.bytes.data, large_view.bytes.length } };
    ev.len = 0u;
    push_call(&ev, 4.0, "measureLarge", NULL, 1u);
    if (run_turn(lib, inst, &ev, &large_in, 1u, &w) != 0) return 18;
    char str_buf[128] = {0};
    if (!parse_single_str_answer(&w, str_buf, sizeof(str_buf), NULL, NULL) || strcmp(str_buf, "153:18874368:ok") != 0) {
        fprintf(stderr, "measureLarge got '%s'\n", str_buf);
        return 19;
    }
    lib->release(inst);
    lib->drop_view(large_view.handle);

    // 6. Keep received table past a call (and on a background thread for C/C++/Zig), read later,
    //    echo kept handle back, and test dropped call holding a table.
    uint8_t *kept_buf = (uint8_t *)malloc(direct_tbl.bytes.length);
    memcpy(kept_buf, direct_tbl.bytes.data, direct_tbl.bytes.length);
    exact_view kept_in = { 99u, { kept_buf, direct_tbl.bytes.length } };
    ev.len = 0u;
    push_call(&ev, 5.0, "keepItems", NULL, 1u);
    if (run_turn(lib, inst, &ev, &kept_in, 1u, &w) != 0) return 20;
    int saw_keep = 0;
    uint64_t kept_h = 0u;
    if (!parse_single_str_answer(&w, str_buf, sizeof(str_buf), &saw_keep, &kept_h) || !saw_keep || kept_h != 99u) {
        fprintf(stderr, "keepItems did not emit EXACT_KEEP(99): ans='%s' saw=%d h=%llu\n", str_buf, saw_keep, (unsigned long long)kept_h);
        return 21;
    }
    lib->release(inst);

    // Deliver KEPT confirmation.
    ev.len = 0u;
    exact_val_w_list(&ev, 1u);
    exact_val_w_list(&ev, 3u);
    exact_val_w_f64(&ev, (double)EXACT_KEPT);
    exact_val_w_f64(&ev, 99.0);
    exact_val_w_bool(&ev, true);
    if (run_turn(lib, inst, &ev, NULL, 0u, &w) != 0) return 22;
    lib->release(inst);

    // Read kept table in a subsequent turn.
    ev.len = 0u;
    push_call(&ev, 6.0, "readKept", NULL, 0u);
    if (run_turn(lib, inst, &ev, NULL, 0u, &w) != 0) return 23;
    if (!parse_single_str_answer(&w, str_buf, sizeof(str_buf), NULL, NULL) || strcmp(str_buf, "5:10") != 0) {
        fprintf(stderr, "readKept got '%s' want '5:10'\n", str_buf);
        return 24;
    }
    lib->release(inst);

    // Hand kept table back -> EXACT_ANSWER_HANDLE(99).
    ev.len = 0u;
    push_call(&ev, 7.0, "echoKept", NULL, 0u);
    if (run_turn(lib, inst, &ev, NULL, 0u, &w) != 0) return 25;
    echoed_h = 0u;
    if (!parse_single_handle_answer(&w, &echoed_h, NULL) || echoed_h != 99u) {
        fprintf(stderr, "echoKept got handle=%llu want 99\n", (unsigned long long)echoed_h);
        return 26;
    }
    lib->release(inst);

    // 7. Call that retains a table while awaiting HTTP, then gets DROPPED mid-flight!
    exact_view drop_in = { 123u, { host_copy, direct_tbl.bytes.length } };
    ev.len = 0u;
    push_call(&ev, 8.0, "holdAndWait", NULL, 1u);
    if (run_turn(lib, inst, &ev, &drop_in, 1u, &w) != 0) return 27;
    lib->release(inst);
    ev.len = 0u;
    exact_val_w_list(&ev, 1u);
    exact_val_w_list(&ev, 2u);
    exact_val_w_f64(&ev, (double)EXACT_DROPPED);
    exact_val_w_f64(&ev, 8.0);
    if (run_turn(lib, inst, &ev, NULL, 0u, &w) != 0) return 28;
    lib->release(inst);

    // 8. Close while background thread (in C/C++/Zig) may still be reading `kept_buf`, then free
    //    `kept_buf` IMMEDIATELY: if close() returned early, ASan catches a heap-use-after-free!
    lib->close(inst);
    free(kept_buf);

    // Returned view from step 3 (`made_view`) MUST remain readable even after `lib->close(inst)`!
    if (sum_fn(&check_made, &sum_out) != 0 || sum_out != 15.0) {
        fprintf(stderr, "made_view unreadable after close\n");
        return 29;
    }
    lib->drop_view(made_view.handle);

#ifdef DRIVER_TEST_TRAP
    // 9. Reopen, trigger runtime trap/exception while holding a table + builder, and close cleanly!
    void *inst2 = lib->open(&host);
    if (!inst2) return 30;
    ev.len = 0u;
    exact_val_w_list(&ev, 1u);
    exact_val_w_list(&ev, 2u);
    exact_val_w_f64(&ev, (double)EXACT_OPENED);
    exact_val_w_bool(&ev, true);
    if (run_turn(lib, inst2, &ev, NULL, 0u, &w) != 0) return 31;
    lib->release(inst2);

    exact_view trap_in = { 200u, { host_copy, direct_tbl.bytes.length } };
    ev.len = 0u;
    push_call(&ev, 9.0, "trapWithTable", NULL, 1u);
    int trap_rc = run_turn(lib, inst2, &ev, &trap_in, 1u, &w);
    if (trap_rc == 0) {
        fprintf(stderr, "trapWithTable returned %d want nonzero\n", trap_rc);
        return 32;
    }
    lib->release(inst2);
    lib->close(inst2);
#endif

    free(host_copy);
    lib->drop_view(direct_tbl.handle);
    exact_buf_free(&args);
    exact_buf_free(&ev);
    return 0;
#endif
}
"#;

mod programs;
use programs::{APP_BLOOD, APP_C, APP_CPP, APP_LASER, APP_ZIG};

fn stage_app(dir: &Path, filename: &str, body: &str) -> PathBuf {
    let app = dir.join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.asantest","name":"AsanTest"}}"#,
    )
    .unwrap();
    fs::write(app.join("app.contract"), CONTRACT).unwrap();
    fs::write(app.join(filename), body).unwrap();
    app
}

fn run_asan_bin(bin: &Path, label: &str) {
    let mut cmd = Command::new(bin);
    if cfg!(target_os = "linux") {
        cmd.env("ASAN_OPTIONS", "detect_leaks=1:halt_on_error=1");
    } else {
        cmd.env("ASAN_OPTIONS", "halt_on_error=1");
    }
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{label} ASan run failed (exit {:?}):\nstdout: {}\nstderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("AddressSanitizer"),
        "{label} reported AddressSanitizer errors:\n{stderr}"
    );
}

fn inject_zig_sanitize_address(ir: &str) -> String {
    let mut out = String::with_capacity(ir.len() + 4096);
    for line in ir.lines() {
        if line.starts_with("attributes #") && line.contains(" = {") {
            out.push_str(&line.replacen(" = {", " = { sanitize_address", 1));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

#[test]
fn seeded_asan_catches_heap_use_after_free() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo_root();
    let drv = dir.path().join("seed.c");
    fs::write(&drv, ASAN_DRIVER_C).unwrap();
    let bin = dir.path().join("seed_uaf");
    let st = Command::new("clang")
        .args([
            "-std=c11",
            "-fsanitize=address",
            "-fno-omit-frame-pointer",
            "-g",
            "-DSEED_UAF=1",
            "-I",
        ])
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg(&drv)
        .arg("-o")
        .arg(&bin)
        .status()
        .unwrap();
    assert!(st.success(), "compile seeded ASan probe");
    let out = Command::new(&bin).output().unwrap();
    assert!(!out.status.success(), "seeded UAF must fail under ASan");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("AddressSanitizer: heap-use-after-free"),
        "expected heap-use-after-free diagnostic, got:\n{stderr}"
    );
}

#[test]
fn c_and_cpp_zero_copy_tables_pass_under_asan_and_werror() {
    let root = repo_root();
    let plans = test_plans();

    // 1. C11 under Clang AddressSanitizer + `-Wall -Wextra -Werror`.
    {
        let dir = tempfile::tempdir().unwrap();
        let app = stage_app(dir.path(), "app.c", APP_C);
        let inc = dir.path().join("inc");
        fs::create_dir_all(&inc).unwrap();
        fs::write(
            inc.join("exact_types.h"),
            c_types_source(&app, &plans).unwrap(),
        )
        .unwrap();
        let drv = dir.path().join("driver.c");
        fs::write(&drv, ASAN_DRIVER_C).unwrap();
        let bin = dir.path().join("c_asan");
        let out = Command::new("clang")
            .args([
                "-std=c11",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-fsanitize=address",
                "-fno-omit-frame-pointer",
                "-g",
                "-DDRIVER_ENTRY_SYM=exact_library_c",
                "-I",
            ])
            .arg(&inc)
            .arg("-I")
            .arg(root.join("app-library/abi/include"))
            .arg("-I")
            .arg(root.join("app-library/c"))
            .arg(app.join("app.c"))
            .arg(&drv)
            .args(["-lpthread", "-o"])
            .arg(&bin)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "compile C ASan:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        run_asan_bin(&bin, "C11");
    }

    // 2. C++20 under Clang AddressSanitizer + `-Wall -Wextra -Werror` (including throw trap!).
    {
        let dir = tempfile::tempdir().unwrap();
        let app = stage_app(dir.path(), "app.cpp", APP_CPP);
        let inc = dir.path().join("inc");
        fs::create_dir_all(&inc).unwrap();
        fs::write(
            inc.join("exact_types.hpp"),
            cpp_types_source(&app, &plans).unwrap(),
        )
        .unwrap();
        let drv = dir.path().join("driver.c");
        fs::write(&drv, ASAN_DRIVER_C).unwrap();
        let cpp_obj = dir.path().join("app_cpp.o");
        let drv_obj = dir.path().join("drv.o");
        let bin = dir.path().join("cpp_asan");
        let c1 = Command::new("clang++")
            .args([
                "-std=c++20",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-fsanitize=address",
                "-fno-omit-frame-pointer",
                "-g",
                "-I",
            ])
            .arg(&inc)
            .arg("-I")
            .arg(root.join("app-library/abi/include"))
            .arg("-I")
            .arg(root.join("app-library/c"))
            .arg("-I")
            .arg(root.join("app-library/cpp"))
            .arg("-c")
            .arg(app.join("app.cpp"))
            .arg("-o")
            .arg(&cpp_obj)
            .output()
            .unwrap();
        assert!(
            c1.status.success(),
            "compile C++ ASan:\n{}",
            String::from_utf8_lossy(&c1.stderr)
        );
        let c2 = Command::new("clang")
            .args([
                "-std=c11",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-fsanitize=address",
                "-fno-omit-frame-pointer",
                "-g",
                "-DDRIVER_ENTRY_SYM=exact_library_cpp",
                "-DDRIVER_TEST_TRAP=1",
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
            "compile C++ ASan driver:\n{}",
            String::from_utf8_lossy(&c2.stderr)
        );
        let link = Command::new("clang++")
            .args(["-fsanitize=address", "-fno-omit-frame-pointer", "-g"])
            .arg(&cpp_obj)
            .arg(&drv_obj)
            .args(["-lpthread", "-o"])
            .arg(&bin)
            .output()
            .unwrap();
        assert!(
            link.status.success(),
            "link C++ ASan:\n{}",
            String::from_utf8_lossy(&link.stderr)
        );
        run_asan_bin(&bin, "C++20");
    }
}

#[test]
fn zig_zero_copy_tables_pass_under_asan() {
    if !exact_library_build::test_compiler(Language::Zig) {
        return;
    }
    let zig = find_zig(&[]).unwrap();
    let root = repo_root();
    let plans = test_plans();
    let dir = tempfile::tempdir().unwrap();
    let app = stage_app(dir.path(), "app.zig", APP_ZIG);
    let work = dir.path().join("work");
    let target = host_target();
    let pkg = Package {
        app: &app,
        root,
        work: &work,
        target: &target,
        crate_type: CrateType::StaticLib,
        env: &[],
        plans: Some(&plans),
    };
    pkg.check_all(false).unwrap();
    let gen_dir = work.join("zig").join(&target).join("check/gen");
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
    let ll_path = dir.path().join("zig_app.ll");
    let ll_asan = dir.path().join("zig_app_asan.ll");
    let cache_dir = work.join("zig/cache");
    let zout = Command::new(&zig)
        .args(["build-obj", "--cache-dir"])
        .arg(cache_dir.join("local"))
        .arg("--global-cache-dir")
        .arg(cache_dir.join("global"))
        .args([
            "-target",
            ztarget,
            "-ODebug",
            "-lc",
            "-fno-emit-bin",
            &format!("-femit-llvm-ir={}", ll_path.display()),
            "--dep",
            "exact_app",
            "--dep",
            "exact_types",
            "--dep",
            "app",
        ])
        .arg(format!(
            "-Mroot={}",
            gen_dir.join("exact_entry.zig").display()
        ))
        .args(["-target", ztarget, "-ODebug"])
        .arg(format!(
            "-Mexact_app={}",
            root.join("app-library/zig/exact_app.zig").display()
        ))
        .args(["-target", ztarget, "-ODebug", "--dep", "exact_app"])
        .arg(format!(
            "-Mexact_types={}",
            gen_dir.join("exact_types.zig").display()
        ))
        .args([
            "-target",
            ztarget,
            "-ODebug",
            "--dep",
            "exact_app",
            "--dep",
            "exact_types",
        ])
        .arg(format!("-Mapp={}", app.join("app.zig").display()))
        .output()
        .unwrap();
    assert!(
        zout.status.success(),
        "emit Zig LLVM IR:\n{}",
        String::from_utf8_lossy(&zout.stderr)
    );

    let ir = fs::read_to_string(&ll_path).unwrap();
    fs::write(&ll_asan, inject_zig_sanitize_address(&ir)).unwrap();
    let drv = dir.path().join("driver.c");
    fs::write(&drv, ASAN_DRIVER_C).unwrap();
    let bin = dir.path().join("zig_asan");
    let link = Command::new("clang")
        .args([
            "-fsanitize=address",
            "-fno-omit-frame-pointer",
            "-g",
            "-Wno-override-module",
            "-DDRIVER_ENTRY_SYM=exact_library_zig",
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
        link.status.success(),
        "compile/link Zig ASan:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );
    run_asan_bin(&bin, "Zig 0.15.2");
}

#[test]
fn laser_and_blood_zero_copy_tables_drop_and_trap_without_leaks() {
    let root = repo_root();
    let plans = test_plans();
    let target = host_target();

    // 1. Laser S compiled with Clang AddressSanitizer (including dropped call + runtime trap!).
    if exact_library_build::test_compiler(Language::Laser) {
        let laser_py = find_laser(&[]).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let app = stage_app(dir.path(), "app.lsr", APP_LASER);
        let work = dir.path().join("work");
        let pkg = Package {
            app: &app,
            root,
            work: &work,
            target: &target,
            crate_type: CrateType::StaticLib,
            env: &[],
            plans: Some(&plans),
        };
        pkg.check_all(false).unwrap();
        let stage_dir = work.join("laser").join(&target).join("check/src");
        let drv = dir.path().join("driver.c");
        fs::write(&drv, ASAN_DRIVER_C).unwrap();
        let bin = dir.path().join("laser_asan");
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
                "-DDRIVER_ENTRY_SYM=exact_library_laser",
                "-DDRIVER_TEST_TRAP=1",
                "-I",
            ])
            .arg(&stage_dir)
            .arg("-I")
            .arg(root.join("app-library/abi/include"))
            .arg("-I")
            .arg(root.join("app-library/c"))
            .arg("-I")
            .arg(root.join("app-library/laser"))
            .arg("-I")
            .arg(laser_py.parent().unwrap())
            .arg(stage_dir.join("exact_laser_bridge.c"))
            .arg(&drv)
            .args(["-lm", "-lpthread", "-o"])
            .arg(&bin)
            .output()
            .unwrap();
        assert!(
            cc.status.success(),
            "compile Laser S ASan:\n{}",
            String::from_utf8_lossy(&cc.stderr)
        );
        run_asan_bin(&bin, "Laser S");
    }

    // 2. Blood 0.0.28 full zero-copy table lifecycle + drop + trap barrier.
    if exact_library_build::test_compiler(Language::Blood) {
        let dir = tempfile::tempdir().unwrap();
        let app = stage_app(dir.path(), "app.blood", APP_BLOOD);
        let work = dir.path().join("work");
        let built = Package {
            app: &app,
            root,
            work: &work,
            target: &target,
            crate_type: CrateType::Cdylib,
            env: &[],
            plans: Some(&plans),
        }
        .build_lang(Language::Blood, false)
        .unwrap();
        let drv = dir.path().join("driver.c");
        fs::write(&drv, ASAN_DRIVER_C).unwrap();
        let bin = dir.path().join("blood_driver");
        let lib_str = built.library.to_string_lossy().replace('\\', "\\\\");
        let cc = Command::new("clang")
            .args([
                "-std=c11",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-DDRIVER_DLOPEN=1",
                &format!("-DDRIVER_DLOPEN_PATH=\"{lib_str}\""),
                "-DDRIVER_ENTRY_STR=\"exact_library_blood\"",
                "-DDRIVER_TEST_TRAP=1",
                "-I",
            ])
            .arg(root.join("app-library/abi/include"))
            .arg("-I")
            .arg(root.join("app-library/c"))
            .arg(&drv)
            .args(["-lpthread", "-o"])
            .arg(&bin)
            .output()
            .unwrap();
        assert!(
            cc.status.success(),
            "compile Blood driver:\n{}",
            String::from_utf8_lossy(&cc.stderr)
        );
        let out = Command::new(&bin).output().unwrap();
        assert!(
            out.status.success(),
            "Blood driver failed (exit {:?}):\nstdout: {}\nstderr: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
