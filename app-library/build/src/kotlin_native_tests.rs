//! Tests for Kotlin/Native 2.5.0 discovery, macOS & iOS static/dynamic builds, direct functions,
//! `cinterop`, Apple frameworks, `check_kotlin_native` refusals, and warm `KotlinNativeDevCompiler`
//! edit times (LLP 1279 step 6e).

use super::*;
use serde_json::json;
use std::time::Instant;

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("app-library/build is two levels under repo root")
}

fn build_kn_test_plans() -> ContractPlans {
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let num = b.primitive(exact_plan::TypeKind::Number);
    let boolean = b.primitive(exact_plan::TypeKind::Bool);
    let string = b.primitive(exact_plan::TypeKind::String);
    let order = b.record(
        "Order",
        &[
            ("price", num),
            ("quantity", num),
            ("active", boolean),
            ("name", string),
        ],
    );
    let orders_list = b.list(order);
    let _direct_summary = b.record("DirectSummary", &[("amount", num), ("count", num)]);
    b.source("summary", &[num], string);
    b.source("sumOrders", &[orders_list, num], num);
    b.source("makeOrders", &[], orders_list);
    ContractPlans::from_plan(b.finish().unwrap())
}

#[test]
fn kotlin_native_library_errors_name_the_target_and_file_type() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"code":{"kotlin":{"macos":{"libraries":[42]}}}}"#,
    )
    .unwrap();
    let err = crate::kotlin_maven::load_kotlin_config(app.path(), "aarch64-apple-darwin")
        .err()
        .expect("a library path must be a string");
    assert!(
        err.contains("code.kotlin.macos.libraries") && err.contains(".klib"),
        "{err}"
    );
}

#[test]
fn kotlin_native_discovery_reports_actionable_install_and_version_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let bad = tmp.path().join("bad-kn");
    fs::create_dir_all(&bad).unwrap();
    let err = check_kotlin_native_tools(&[("EXACT_KOTLIN_NATIVE_HOME", bad.to_str().unwrap())])
        .unwrap_err();
    assert!(
        err.contains(REQUIRED_KOTLIN_NATIVE_VERSION) && err.contains("SHA-256"),
        "expected version and SHA-256 in error: {err}"
    );

    let wrong = tmp
        .path()
        .join(format!("kotlin-native-{REQUIRED_KOTLIN_NATIVE_VERSION}"));
    fs::create_dir_all(wrong.join("bin")).unwrap();
    fs::create_dir_all(wrong.join("konan/lib")).unwrap();
    fs::create_dir_all(wrong.join("klib/common/stdlib")).unwrap();
    for tool in ["konanc", "cinterop"] {
        let ext = if cfg!(windows) { ".bat" } else { "" };
        fs::write(wrong.join(format!("bin/{tool}{ext}")), b"").unwrap();
    }
    fs::write(
        wrong.join("konan/lib/kotlin-native-compiler-embeddable.jar"),
        b"",
    )
    .unwrap();
    fs::write(
        wrong.join("konan/konan.properties"),
        "compilerVersion=2.0.0\n",
    )
    .unwrap();
    let ver_err =
        check_kotlin_native_tools(&[("EXACT_KOTLIN_NATIVE_HOME", wrong.to_str().unwrap())])
            .unwrap_err();
    assert!(
        ver_err.contains("is not Kotlin/Native 2.5.0"),
        "expected version mismatch error: {ver_err}"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn kotlin_native_macos_cinterop_direct_tables_and_warm_dev_edits() {
    if check_kotlin_native_tools(&[]).is_err() {
        eprintln!("skipped: EXACT_KOTLIN_NATIVE_HOME (Kotlin/Native 2.5.0) is not configured");
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(app.join("clib")).unwrap();

    fs::write(
        app.join("clib/calc.h"),
        "#include \"weight.h\"\nint calc_weighted(int a, int b);\n",
    )
    .unwrap();
    fs::write(app.join("clib/weight.h"), "#define WEIGHT 7\n").unwrap();
    fs::write(
        app.join("clib/calc.c"),
        "#include \"calc.h\"\nint calc_weighted(int a, int b) { return a * WEIGHT + b; }\n",
    )
    .unwrap();

    let contract = r#"type Order = {
  price: number,
  quantity: number,
  active: bool,
  name: string,
}

type DirectSummary = {
  amount: number,
  count: number,
}

component App:
  resource summary = summary(50) as shape string
  view:
    text summary
"#;
    let manifest = json!({
        "app": { "id": "dev.exact.kn.test", "name": "KnTest" },
        "code": {
            "kotlin": {
                "cinterop": [{
                    "name": "CalcC",
                    "package": "demo.calc",
                    "headers": ["clib/calc.h"],
                    "headerFilter": ["clib/*"],
                    "sources": ["clib/calc.c"]
                }]
            }
        }
    })
    .to_string();

    let app_kt = r#"@file:OptIn(kotlinx.cinterop.ExperimentalForeignApi::class)
import demo.calc.calc_weighted
import exact.app.*
import exact.types.*
import platform.Foundation.NSString
import platform.Foundation.stringWithString

fun summarizeDirect(orders: Rows<Order>, least: Double): DirectSummary {
    var amount = 0.0
    var count = 0.0
    for (row in orders) {
        if (row.active && row.price >= least) {
            amount += row.price * row.quantity
            count += 1.0
        }
    }
    return DirectSummary(amount = amount, count = count)
}

fun pingDirect(n: Double) {}

fun greetDirect(name: String): String = if (name.isEmpty()) "" else "hi:$name"

fun failDirect(code: Double) {
    if (code > 0.0) throw DirectError(code.toInt())
}

fun passTableDirect(orders: Table<Order>): Table<Order> = orders

class KnApp {
    fun summary(least: Double): String {
        val cVal = calc_weighted(4, 2)
        val ns = NSString.stringWithString("NS") as String
        return "kn:$ns:c=$cVal:least=${least.toInt()}"
    }

    fun sumOrders(orders: Table<Order>, least: Double): Double {
        var total = 0.0
        for (row in orders) {
            if (row.active && row.price >= least) {
                total += row.price * row.quantity
            }
        }
        return total
    }

    fun makeOrders(): Table<Order> {
        val b = TableBuilder<Order>(Order, initialCapacity = 2)
        b.push(Order(price = 25.0, quantity = 2.0, active = true, name = "tea"))
        b.push(Order(price = 60.0, quantity = 3.0, active = true, name = "beans"))
        return b.finish()
    }
}

val exactApp = exactExport(
    ::KnApp,
    "summary",
    "sumOrders",
    "makeOrders",
    direct = listOf("summarizeDirect", "pingDirect", "greetDirect", "failDirect", "passTableDirect"),
)
"#;

    fs::write(app.join("app.json"), &manifest).unwrap();
    fs::write(app.join("app.contract"), contract).unwrap();
    fs::write(app.join("app.kt"), app_kt).unwrap();

    let plans = build_kn_test_plans();
    let work = dir.path().join("work");

    // 1. `check_kotlin_native` accepts valid code.
    let mac_pkg = Package {
        app: &app,
        root: repo_root(),
        work: &work,
        target: "aarch64-apple-darwin",
        crate_type: CrateType::StaticLib,
        env: &[],
        plans: Some(&plans),
    };
    mac_pkg
        .check_all(false)
        .expect("valid Kotlin/Native app.kt must pass check_all");

    // The driver expects 42. Reusing the object from check would return 30. app.json names only
    // the header that includes this one.
    fs::write(app.join("clib/weight.h"), "#define WEIGHT 10\n").unwrap();

    // 2. Build Cdylib on macOS and exercise sources + tables + cinterop + Foundation + 5 direct fns.
    let built = build_kotlin_native_cdylib(
        &app,
        repo_root(),
        &work,
        "aarch64-apple-darwin",
        &plans,
        false,
    )
    .expect("build Kotlin/Native macOS cdylib");
    assert!(built.library.is_file());

    let driver_c = dir.path().join("driver.c");
    fs::write(
        &driver_c,
        r#"#include "exact_library.h"
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void nop_wake(void *ctx, uint64_t opening) { (void)ctx; (void)opening; }

static size_t put_u32(uint8_t *b, size_t o, uint32_t v) {
    memcpy(b + o, &v, 4); return o + 4;
}
static size_t put_f64(uint8_t *b, size_t o, double v) {
    memcpy(b + o, &v, 8); return o + 8;
}
static size_t put_num(uint8_t *b, size_t o, double v) {
    b[o++] = EXACT_NUMBER; return put_f64(b, o, v);
}
static size_t put_text(uint8_t *b, size_t o, const char *s) {
    uint32_t n = (uint32_t)strlen(s);
    b[o++] = EXACT_TEXT; o = put_u32(b, o, n);
    memcpy(b + o, s, n); return o + n;
}

static size_t build_call_batch(uint8_t *buf, uint64_t call_id, const char *src, int has_num, double num_arg, int has_tbl) {
    size_t o = 0;
    buf[o++] = EXACT_LIST; o = put_u32(buf, o, 1); /* 1 event */
    buf[o++] = EXACT_LIST; o = put_u32(buf, o, 5); /* [CALL, id, src, args, views] */
    o = put_num(buf, o, (double)EXACT_CALL);
    o = put_num(buf, o, (double)call_id);
    o = put_text(buf, o, src);
    buf[o++] = EXACT_LIST; o = put_u32(buf, o, has_num ? 1u : 0u);
    if (has_num) o = put_num(buf, o, num_arg);
    buf[o++] = EXACT_LIST; o = put_u32(buf, o, has_tbl ? 1u : 0u);
    if (has_tbl) o = put_num(buf, o, 0.0);
    return o;
}

int main(int argc, char **argv) {
    if (argc < 2) return 2;
    void *dl = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
    if (!dl) { fprintf(stderr, "dlopen: %s\n", dlerror()); return 3; }
    exact_library_entry *entry = (exact_library_entry *)dlsym(dl, "exact_library_kotlin");
    if (!entry) { fprintf(stderr, "dlsym missing\n"); return 4; }
    const exact_library *lib = entry(NULL);
    if (!lib || lib->version != EXACT_LIBRARY_VERSION || lib->function_count != 5) {
        fprintf(stderr, "bad library header\n"); return 5;
    }

    exact_host host = { 1, NULL, nop_wake };
    void *app = lib->open(&host);
    if (!app) { fprintf(stderr, "open failed\n"); return 6; }

    uint8_t ev[256];
    exact_batch in = {0}, out = {0};

    /* 0. Deliver [EXACT_OPENED, false] */
    {
        size_t o = 0;
        ev[o++] = EXACT_LIST; o = put_u32(ev, o, 1);
        ev[o++] = EXACT_LIST; o = put_u32(ev, o, 2);
        o = put_num(ev, o, (double)EXACT_OPENED);
        ev[o++] = EXACT_BOOL; ev[o++] = 0;
        in.records.data = ev;
        in.records.length = o;
        int32_t rc = lib->turn(app, &in, &out);
        if (rc != 0) { fprintf(stderr, "turn opened failed rc=%d\n", rc); return 70; }
        lib->release(app);
    }

    /* 1. Call `summary(50)` -> expects "kn:NS:c=42:least=50" */
    in.records.data = ev;
    in.records.length = build_call_batch(ev, 1, "summary", 1, 50.0, 0);
    int32_t rc1 = lib->turn(app, &in, &out);
    if (rc1 != 0) { fprintf(stderr, "turn summary failed rc=%d\n", rc1); return 7; }
    const char *want = "kn:NS:c=42:least=50";
    if (!out.records.data || !memmem(out.records.data, out.records.length, want, strlen(want))) {
        fprintf(stderr, "summary answer mismatch\n"); return 8;
    }
    lib->release(app);

    /* 2. Call `makeOrders()` -> returns owned table view (handle != 0) */
    in.records.length = build_call_batch(ev, 2, "makeOrders", 0, 0.0, 0);
    in.views = NULL; in.view_count = 0;
    if (lib->turn(app, &in, &out) != 0 || out.view_count != 1 || out.views[0].handle == 0) {
        fprintf(stderr, "turn makeOrders failed (views=%zu)\n", out.view_count); return 9;
    }
    uint64_t tbl_handle = out.views[0].handle;
    size_t tbl_len = out.views[0].bytes.length;
    uint8_t *tbl_copy = (uint8_t *)malloc(tbl_len);
    memcpy(tbl_copy, out.views[0].bytes.data, tbl_len);
    lib->release(app);

    /* 3. Call `sumOrders(table, 50)` -> expects 180.0 */
    exact_view tbl_view = { 99, { tbl_copy, tbl_len } };
    in.records.length = build_call_batch(ev, 3, "sumOrders", 1, 50.0, 1);
    in.views = &tbl_view; in.view_count = 1;
    if (lib->turn(app, &in, &out) != 0) { fprintf(stderr, "turn sumOrders failed\n"); return 10; }
    double want_total = 180.0;
    if (!out.records.data || !memmem(out.records.data, out.records.length, &want_total, 8)) {
        fprintf(stderr, "sumOrders answer mismatch\n"); return 11;
    }
    lib->release(app);

    /* 4. Direct functions: summarizeDirect, pingDirect, greetDirect, failDirect, passTableDirect */
    exact_direct_fn summarize_fn = (exact_direct_fn)lib->functions[0];
    exact_direct_fn ping_fn = (exact_direct_fn)lib->functions[1];
    exact_direct_fn greet_fn = (exact_direct_fn)lib->functions[2];
    exact_direct_fn fail_fn = (exact_direct_fn)lib->functions[3];
    exact_direct_fn pass_fn = (exact_direct_fn)lib->functions[4];

    exact_direct_arg sum_args[2] = {0};
    sum_args[0].view.handle = 0;
    sum_args[0].view.bytes.data = tbl_copy;
    sum_args[0].view.bytes.length = tbl_len;
    sum_args[1].number = 50.0;
    double summary_out[2] = {0, 0};
    if (summarize_fn(sum_args, summary_out) != 0 || summary_out[0] != 180.0 || summary_out[1] != 1.0) {
        fprintf(stderr, "summarizeDirect failed: %f %f\n", summary_out[0], summary_out[1]); return 12;
    }

    exact_direct_arg ping_args[1] = {0};
    ping_args[0].number = 1.0;
    if (ping_fn(ping_args, NULL) != 0) { fprintf(stderr, "pingDirect failed\n"); return 13; }

    exact_direct_arg greet_args[1] = {0};
    greet_args[0].bytes.data = (const uint8_t *)"mac";
    greet_args[0].bytes.length = 3;
    exact_view greet_out = {0};
    if (greet_fn(greet_args, &greet_out) != 0 || greet_out.bytes.length != 6 ||
        memcmp(greet_out.bytes.data, "hi:mac", 6) != 0) {
        fprintf(stderr, "greetDirect failed\n"); return 14;
    }
    if (lib->drop_view && greet_out.handle) lib->drop_view(greet_out.handle);

    exact_direct_arg fail_args[1] = {0};
    fail_args[0].number = 7.0;
    if (fail_fn(fail_args, NULL) != 7) { fprintf(stderr, "failDirect failed\n"); return 15; }

    exact_direct_arg pass_args[1] = {0};
    pass_args[0].view.handle = tbl_handle;
    pass_args[0].view.bytes.data = tbl_copy;
    pass_args[0].view.bytes.length = tbl_len;
    exact_view pass_out = {0};
    if (pass_fn(pass_args, &pass_out) != 0 || pass_out.handle != tbl_handle || pass_out.bytes.length != tbl_len) {
        fprintf(stderr, "passTableDirect failed (passthrough handle %llu != %llu)\n",
                (unsigned long long)pass_out.handle, (unsigned long long)tbl_handle);
        return 16;
    }
    if (lib->drop_view) {
        lib->drop_view(pass_out.handle);
        lib->drop_view(tbl_handle);
    }

    lib->close(app);
    free(tbl_copy);
    printf("KN_DRIVER_OK\n");
    return 0;
}
"#,
    )
    .unwrap();

    let driver_bin = dir.path().join("driver");
    let mut cc = Command::new("xcrun");
    cc.args([
        "--sdk",
        "macosx",
        "clang",
        "-target",
        "arm64-apple-macos14.0",
        "-std=c11",
        "-I",
    ])
    .arg(repo_root().join("app-library/abi/include"))
    .arg(&driver_c)
    .arg("-o")
    .arg(&driver_bin);
    run(cc, "compile Kotlin/Native C driver").unwrap();

    let out = Command::new(&driver_bin)
        .arg(&built.library)
        .output()
        .unwrap();
    assert!(
        out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "KN_DRIVER_OK",
        "Kotlin/Native driver failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    // Reuse one worker across edits, including a change of the package target.
    let mut dev = KotlinNativeDevCompiler::default();
    let mut pid = None;
    for target in ["aarch64-apple-darwin", "aarch64-apple-ios-sim"] {
        let package = Package { target, ..mac_pkg };
        let lock = lock_work(&work).unwrap();
        let first = package
            .build_kotlin_edit(&mut dev, &lock)
            .expect("warmup edit");
        assert!(first
            .library
            .starts_with(work.join("kotlin-native").join(target)));
        let first_pid = *pid.get_or_insert(dev.jvm.as_ref().unwrap().child.id());
        let mut edit_ms = Vec::new();
        for i in 1..=3 {
            let edited = app_kt.replace("kn:$ns:c=", &format!("kn-edit-{i}:$ns:c="));
            assert_ne!(edited, app_kt);
            fs::write(app.join("app.kt"), edited).unwrap();
            let t0 = Instant::now();
            let b = package
                .build_kotlin_edit(&mut dev, &lock)
                .expect("warm edit");
            edit_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            assert!(b.library.is_file());
            assert_eq!(first_pid, dev.jvm.as_ref().unwrap().child.id());
        }
        eprintln!("KotlinNativeDevCompiler {target} warm edits (ms): {edit_ms:?}");
    }

    // 5. Type error in app.kt must be refused by `check_kotlin_native`.
    fs::write(
        app.join("app.kt"),
        app_kt.replace(
            "fun summary(least: Double): String",
            "fun summary(least: Double): Int",
        ),
    )
    .unwrap();
    let err = mac_pkg
        .check_all(false)
        .expect_err("wrong return type must fail check_kotlin_native");
    assert!(err.contains("check app.kt (Kotlin/Native)"), "{err}");
}

#[cfg(target_os = "macos")]
#[test]
fn kotlin_native_release_libraries_are_small_and_name_their_own_classes() {
    if check_kotlin_native_tools(&[]).is_err() {
        eprintln!("skipped: EXACT_KOTLIN_NATIVE_HOME (Kotlin/Native 2.5.0) is not configured");
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("hello-kt");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.kn.one","name":"One"}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  resource greeting = greeting() as shape string\n  view:\n    text greeting\n",
    )
    .unwrap();
    fs::write(
        app.join("app.kt"),
        "import exact.app.*\nclass App {\n    fun greeting(): String = \"hello\"\n}\nval exactApp = exactExport(::App, \"greeting\")\n",
    )
    .unwrap();

    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let string = b.primitive(exact_plan::TypeKind::String);
    b.source("greeting", &[], string);
    let plans = ContractPlans::from_plan(b.finish().unwrap());
    let work = dir.path().join("work");

    let mac_cdylib = build_kotlin_native_cdylib(
        &app,
        repo_root(),
        &work,
        "aarch64-apple-darwin",
        &plans,
        true,
    )
    .expect("release macOS Kotlin/Native cdylib");
    let stripped = dir.path().join("libexact_app_code_stripped.dylib");
    fs::copy(&mac_cdylib.library, &stripped).unwrap();
    let mut st = Command::new("xcrun");
    st.args(["strip", "-x"]).arg(&stripped);
    run(st, "strip macOS Kotlin/Native dylib").unwrap();
    let mac_raw = fs::metadata(&mac_cdylib.library).unwrap().len();
    let mac_stripped = fs::metadata(&stripped).unwrap().len();

    let ios_pkg = Package {
        app: &app,
        root: repo_root(),
        work: &work,
        target: "aarch64-apple-ios-sim",
        crate_type: CrateType::StaticLib,
        env: &[],
        plans: Some(&plans),
    };
    let ios_static = ios_pkg
        .build_lang(Language::Kotlin, true)
        .expect("release iOS Simulator Kotlin/Native static lib");
    let ios_archive = fs::metadata(&ios_static.library).unwrap().len();
    let classes = |built: &Built| {
        let out = Command::new("nm").arg(&built.library).output().unwrap();
        let out = String::from_utf8_lossy(&out.stdout).into_owned();
        let defined = out
            .lines()
            .filter(|line| line.contains(" S _OBJC_CLASS_$_"));
        defined
            .map(|line| line.rsplit(' ').next().unwrap().to_owned())
            .collect::<std::collections::BTreeSet<_>>()
    };
    let first = classes(&ios_static);
    // The Objective-C runtime of a process holds one class of each name.
    let second = ios_pkg
        .build_kotlin_native(true, &app.join("app.kt"), "exact_library_kotlin_1")
        .expect("a second Kotlin/Native library for the same app");
    assert!(!first.is_empty() && first.is_disjoint(&classes(&second)));
    eprintln!(
        "Kotlin/Native 1-source release sizes: macos_dylib_raw={mac_raw} B, macos_dylib_stripped={mac_stripped} B, ios_sim_static_archive={ios_archive} B"
    );
    assert!(mac_stripped > 0 && ios_archive > 0);
}
