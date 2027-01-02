//! End-to-end Linux and Windows desktop build, side-by-side runtime staging, ABI execution,
//! size, and warm edit-time verification for `app.swift` (Swift 6.4.4) and `app.kt`
//! (Kotlin/Native 2.5.0) (LLP 1279 step 6e).
#![cfg(any(target_os = "linux", target_os = "windows"))]

use exact_library_build::{
    check_desktop, check_kotlin_native_tools, desktop, find_swift_org_toolchain, host_target,
    ContractPlans, Host,
};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("app-library/build is two levels under repo root")
        .to_path_buf()
}

fn build_desktop_test_plans() -> ContractPlans {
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

const DESKTOP_DRIVER_C: &str = r#"#include "exact_library.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#else
#include <dlfcn.h>
#endif

typedef struct {
    exact_library_entry *const *entries;
    size_t count;
    const uint8_t *grants;
    size_t length;
    const uint8_t *sources;
    size_t sources_length;
} exact_app_libraries_table;

typedef const exact_app_libraries_table *(*app_libraries_fn)(void);

static void nop_wake(void *ctx, uint64_t opening) { (void)ctx; (void)opening; }

static size_t put_u32(uint8_t *b, size_t o, uint32_t v) { memcpy(b + o, &v, 4); return o + 4; }
static size_t put_f64(uint8_t *b, size_t o, double v) { memcpy(b + o, &v, 8); return o + 8; }
static size_t put_num(uint8_t *b, size_t o, double v) { b[o++] = EXACT_NUMBER; return put_f64(b, o, v); }
static size_t put_text(uint8_t *b, size_t o, const char *s) {
    uint32_t n = (uint32_t)strlen(s);
    b[o++] = EXACT_TEXT; o = put_u32(b, o, n);
    memcpy(b + o, s, n); return o + n;
}

static const uint8_t *find_bytes(const uint8_t *hay, size_t hlen, const void *needle, size_t nlen) {
    if (nlen == 0) return hay;
    if (nlen > hlen) return NULL;
    for (size_t i = 0; i + nlen <= hlen; i++) {
        if (memcmp(hay + i, needle, nlen) == 0) return hay + i;
    }
    return NULL;
}

static size_t build_call_batch(uint8_t *buf, uint64_t call_id, const char *src, int has_num, double num_arg, int has_tbl) {
    size_t o = 0;
    buf[o++] = EXACT_LIST; o = put_u32(buf, o, 1);
    buf[o++] = EXACT_LIST; o = put_u32(buf, o, 5);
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
    if (argc < 3) { fprintf(stderr, "usage: driver <lib> <want_summary>\n"); return 2; }
    const char *lib_path = argv[1];
    const char *want_summary = argv[2];
    int check_pass_table = (argc >= 4 && strcmp(argv[3], "pass_table") == 0);

#ifdef _WIN32
    HMODULE dl = LoadLibraryExA(lib_path, NULL, LOAD_WITH_ALTERED_SEARCH_PATH);
    if (!dl) { fprintf(stderr, "LoadLibraryExA failed err=%lu\n", GetLastError()); return 3; }
    app_libraries_fn entry = (app_libraries_fn)GetProcAddress(dl, "exact_app_libraries");
    if (!entry) { fprintf(stderr, "GetProcAddress exact_app_libraries missing\n"); return 4; }
#else
    void *dl = dlopen(lib_path, RTLD_NOW | RTLD_LOCAL);
    if (!dl) { fprintf(stderr, "dlopen: %s\n", dlerror()); return 3; }
    app_libraries_fn entry = (app_libraries_fn)dlsym(dl, "exact_app_libraries");
    if (!entry) { fprintf(stderr, "dlsym exact_app_libraries missing\n"); return 4; }
#endif

    const exact_app_libraries_table *tbl = entry();
    if (!tbl || tbl->count < 1 || !tbl->entries || !tbl->entries[0]) {
        fprintf(stderr, "bad exact_app_libraries table\n"); return 5;
    }
    const exact_library *lib = tbl->entries[0](NULL);
    if (!lib) {
        fprintf(stderr, "exact_library entry returned NULL\n"); return 5;
    }
    size_t want_fns = check_pass_table ? 5 : 4;
    if (lib->version != EXACT_LIBRARY_VERSION || lib->function_count != want_fns) {
        fprintf(stderr, "bad library header ver=%u fns=%zu\n", lib->version, lib->function_count); return 5;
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
        if (lib->turn(app, &in, &out) != 0) { fprintf(stderr, "turn opened failed\n"); return 70; }
        lib->release(app);
    }

    /* 1. summary(50) */
    in.records.data = ev;
    in.records.length = build_call_batch(ev, 1, "summary", 1, 50.0, 0);
    if (lib->turn(app, &in, &out) != 0) { fprintf(stderr, "turn summary failed\n"); return 7; }
    if (!out.records.data || !find_bytes(out.records.data, out.records.length, want_summary, strlen(want_summary))) {
        fprintf(stderr, "summary answer mismatch\n"); return 8;
    }
    lib->release(app);

    /* 2. makeOrders() */
    in.records.length = build_call_batch(ev, 2, "makeOrders", 0, 0.0, 0);
    in.views = NULL; in.view_count = 0;
    if (lib->turn(app, &in, &out) != 0 || out.view_count != 1 || out.views[0].handle == 0) {
        fprintf(stderr, "turn makeOrders failed\n"); return 9;
    }
    uint64_t tbl_handle = out.views[0].handle;
    size_t tbl_len = out.views[0].bytes.length;
    uint8_t *tbl_copy = (uint8_t *)malloc(tbl_len);
    memcpy(tbl_copy, out.views[0].bytes.data, tbl_len);
    lib->release(app);

    /* 3. sumOrders(table, 50) -> 180.0 */
    exact_view tbl_view = { 99, { tbl_copy, tbl_len } };
    in.records.length = build_call_batch(ev, 3, "sumOrders", 1, 50.0, 1);
    in.views = &tbl_view; in.view_count = 1;
    if (lib->turn(app, &in, &out) != 0) { fprintf(stderr, "turn sumOrders failed\n"); return 10; }
    double want_total = 180.0;
    if (!out.records.data || !find_bytes(out.records.data, out.records.length, &want_total, 8)) {
        fprintf(stderr, "sumOrders answer mismatch\n"); return 11;
    }
    lib->release(app);

    /* 4. Direct functions */
    exact_direct_fn summarize_fn = (exact_direct_fn)lib->functions[0];
    exact_direct_fn ping_fn = (exact_direct_fn)lib->functions[1];
    exact_direct_fn greet_fn = (exact_direct_fn)lib->functions[2];
    exact_direct_fn fail_fn = (exact_direct_fn)lib->functions[3];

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
    greet_args[0].bytes.data = (const uint8_t *)"desk";
    greet_args[0].bytes.length = 4;
    exact_view greet_out = {0};
    if (greet_fn(greet_args, &greet_out) != 0 || greet_out.bytes.length != 7 ||
        memcmp(greet_out.bytes.data, "hi:desk", 7) != 0) {
        fprintf(stderr, "greetDirect failed\n"); return 14;
    }
    if (lib->drop_view && greet_out.handle) lib->drop_view(greet_out.handle);

    exact_direct_arg fail_args[1] = {0};
    fail_args[0].number = 7.0;
    if (fail_fn(fail_args, NULL) != 7) { fprintf(stderr, "failDirect failed\n"); return 15; }

    if (check_pass_table) {
        exact_direct_fn pass_fn = (exact_direct_fn)lib->functions[4];
        exact_direct_arg pass_args[1] = {0};
        pass_args[0].view.handle = tbl_handle;
        pass_args[0].view.bytes.data = tbl_copy;
        pass_args[0].view.bytes.length = tbl_len;
        exact_view pass_out = {0};
        if (pass_fn(pass_args, &pass_out) != 0 || pass_out.handle != tbl_handle || pass_out.bytes.length != tbl_len) {
            fprintf(stderr, "passTableDirect failed\n"); return 16;
        }
        if (lib->drop_view) lib->drop_view(pass_out.handle);
    }
    if (lib->drop_view) lib->drop_view(tbl_handle);

    lib->close(app);
    free(tbl_copy);
    printf("DESKTOP_DRIVER_OK\n");
    return 0;
}
"#;

fn compile_driver(dir: &Path) -> PathBuf {
    let src = dir.join("driver.c");
    fs::write(&src, DESKTOP_DRIVER_C).unwrap();
    let abi_inc = repo_root().join("app-library/abi/include");
    #[cfg(windows)]
    {
        let bin = dir.join("driver.exe");
        let target = host_target();
        let cl = cc::windows_registry::find_tool(&target, "cl.exe").expect("cl.exe");
        let mut cmd = cl.to_command();
        let out = cmd
            .args(["/nologo", "/O2", "/I"])
            .arg(&abi_inc)
            .arg(&src)
            .arg(format!("/Fe:{}", bin.display()))
            .arg(format!("/Fo:{}\\", dir.display()))
            .output()
            .expect("run cl.exe");
        assert!(
            out.status.success(),
            "cl.exe driver failed:\n{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        bin
    }
    #[cfg(not(windows))]
    {
        let bin = dir.join("driver");
        let cc = if cfg!(target_os = "macos") {
            "clang"
        } else {
            "cc"
        };
        let out = Command::new(cc)
            .args(["-std=c11", "-O2", "-I"])
            .arg(&abi_inc)
            .arg(&src)
            .args(["-ldl", "-o"])
            .arg(&bin)
            .output()
            .expect("compile C driver");
        assert!(
            out.status.success(),
            "compile driver failed:\n{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        bin
    }
}

fn dir_bytes_excluding(dir: &Path, main_file: &Path) -> (u64, Vec<(String, u64)>) {
    let mut total = 0u64;
    let mut files = Vec::new();
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_file() && p != main_file {
                let sz = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                let name = e.file_name().to_string_lossy().into_owned();
                total += sz;
                files.push((name, sz));
            }
        }
    }
    files.sort();
    (total, files)
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
#[test]
fn desktop_swift_builds_stages_runtime_and_runs_sources_tables_direct() {
    if find_swift_org_toolchain(&[], false).is_err() {
        eprintln!("skipped: Swift 6.4.4 toolchain not configured");
        return;
    }

    let host = if cfg!(windows) {
        Host::Windows
    } else {
        Host::Linux
    };
    let target = host_target();
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    let pkg = dir.path().join("MyCalc");
    fs::create_dir_all(&app).unwrap();
    fs::create_dir_all(pkg.join("Sources/MyCalc")).unwrap();

    fs::write(
        pkg.join("Package.swift"),
        r#"// swift-tools-version: 6.0
import PackageDescription
let package = Package(
    name: "MyCalc",
    products: [.library(name: "MyCalc", targets: ["MyCalc"])],
    targets: [.target(name: "MyCalc")]
)
"#,
    )
    .unwrap();
    fs::write(
        pkg.join("Sources/MyCalc/Calc.swift"),
        "public func weighted(_ a: Int, _ b: Int) -> Int { a * 10 + b }\n",
    )
    .unwrap();

    let manifest = json!({
        "app": { "id": "dev.exact.desk.swift", "name": "DeskSwift" },
        "code": {
            "swift": {
                "packages": [{ "path": "../MyCalc", "products": ["MyCalc"] }]
            }
        }
    });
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
    let app_swift = r#"import ExactApp
import ExactTypes
import MyCalc

func summarizeDirect(_ orders: Rows<Order>, _ least: Double) -> DirectSummary {
  var amount = 0.0
  var count = 0.0
  for row in orders {
    if row.active && row.price >= least {
      amount += row.price * row.quantity
      count += 1.0
    }
  }
  return DirectSummary(amount: amount, count: count)
}

func pingDirect(_ n: Double) {}

func greetDirect(_ name: String) -> String {
  name.isEmpty ? "" : "hi:\(name)"
}

func failDirect(_ code: Double) throws {
  if code > 0.0 { throw DirectError(Int32(code)) }
}

final class DeskApp {
  func summary(_ least: Double) -> String {
    "desk-swift:pkg=\(weighted(4, 2)):least=\(Int(least))"
  }

  func sumOrders(_ orders: Table<Order>, _ least: Double) -> Double {
    var total = 0.0
    for row in orders {
      if row.active && row.price >= least {
        total += row.price * row.quantity
      }
    }
    return total
  }

  func makeOrders() throws -> Table<Order> {
    var b = TableBuilder<Order>(capacity: 2)
    try b.push(Order(price: 25.0, quantity: 2.0, active: true, name: "tea"))
    try b.push(Order(price: 60.0, quantity: 3.0, active: true, name: "beans"))
    return b.finish()
  }
}

let exactApp = exactExport(
  DeskApp.self,
  "summary",
  "sumOrders",
  "makeOrders",
  direct: "summarizeDirect", "pingDirect", "greetDirect", "failDirect"
)
"#;

    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    fs::write(app.join("app.contract"), contract).unwrap();
    fs::write(app.join("app.swift"), app_swift).unwrap();

    let plans = build_desktop_test_plans();
    let checked = check_desktop(&app, host, &manifest, &["summary".into()])
        .expect("check_desktop swift")
        .expect("some desktop app code");
    assert_eq!(checked.file_name(), "app.swift");

    let work = dir.path().join("work");
    fs::write(
        app.join("app.swift"),
        "import ExactApp\n#error(\"desktop type check\")\n",
    )
    .unwrap();
    let package = exact_library_build::Package {
        app: &app,
        root: &repo_root(),
        work: &work,
        target: &target,
        crate_type: exact_library_build::CrateType::StaticLib,
        env: &[],
        plans: Some(&plans),
    };
    package
        .check_all(false)
        .expect_err("an invalid app.swift must fail exact check");
    fs::write(app.join("app.swift"), app_swift).unwrap();
    package.check_all(false).expect("check the desktop package");
    #[cfg(windows)]
    exact_library_build::build_host_libraries(
        &app.canonicalize().unwrap(),
        &repo_root().canonicalize().unwrap(),
        Some(&plans),
    )
    .expect("exact test passes canonical Windows paths to the compiler");
    #[cfg(target_os = "linux")]
    {
        let libraries = exact_library_build::build_host_libraries(&app, &repo_root(), Some(&plans))
            .expect("build for exact test");
        let symbols = Command::new("nm")
            .args(["-D", "--defined-only"])
            .arg(&libraries[0].library)
            .output()
            .unwrap();
        assert!(symbols.status.success());
        assert!(
            String::from_utf8_lossy(&symbols.stdout)
                .lines()
                .any(|line| line.ends_with(" T exact_library_swift")),
            "exact test needs the Swift entry point in the dynamic symbol table"
        );
        let tags = Command::new("readelf")
            .arg("-d")
            .arg(&libraries[0].library)
            .output()
            .unwrap();
        assert!(tags.status.success());
        let tags = String::from_utf8_lossy(&tags.stdout);
        assert!(
            tags.lines()
                .any(|line| line.contains("PATH)") && line.ends_with("[$ORIGIN]")),
            "a staged library must resolve Swift beside itself: {tags}"
        );
    }
    let out_dir = dir.path().join("stage-release");
    let out_lib = out_dir.join(desktop::library_file(host));
    desktop::build_shared(
        &app,
        &repo_root(),
        &work,
        host,
        &target,
        &manifest,
        Some(&plans),
        true,
        &out_lib,
    )
    .expect("desktop::build_shared release app.swift");
    assert!(out_lib.is_file());

    let main_bytes = fs::metadata(&out_lib).unwrap().len();
    let (rt_bytes, rt_files) = dir_bytes_excluding(&out_dir, &out_lib);
    eprintln!(
        "Desktop Swift release ({target}): lib={main_bytes} B, staged_runtime={rt_bytes} B ({} files: {:?})",
        rt_files.len(),
        rt_files.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>()
    );
    assert!(
        rt_bytes > 0,
        "expected Swift runtime shared libraries staged beside {}",
        out_lib.display()
    );

    // Run C driver with clean loader environment to prove `$ORIGIN` / side-by-side DLL staging works.
    let driver = compile_driver(dir.path());
    let mut run_drv = Command::new(&driver);
    run_drv
        .env_remove("LD_LIBRARY_PATH")
        .arg(&out_lib)
        .arg("desk-swift:pkg=42:least=50");
    let out = run_drv.output().expect("run desktop Swift driver");
    assert!(
        out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "DESKTOP_DRIVER_OK",
        "desktop Swift driver failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    // Measure 3 warm single-line dev edits.
    let dev_out = dir
        .path()
        .join("stage-dev")
        .join(desktop::library_file(host));
    desktop::build_shared(
        &app,
        &repo_root(),
        &work,
        host,
        &target,
        &manifest,
        Some(&plans),
        false,
        &dev_out,
    )
    .expect("warmup dev build");
    let runtime = dev_out.parent().unwrap().join(&rt_files[0].0);
    let expected = fs::read(&runtime).unwrap();
    fs::write(&runtime, vec![0; expected.len()]).unwrap();
    let mut edit_ms = Vec::new();
    for i in 1..=3 {
        fs::write(
            app.join("app.swift"),
            app_swift.replace("desk-swift:pkg=", &format!("desk-swift-{i}:pkg=")),
        )
        .unwrap();
        let t0 = Instant::now();
        desktop::build_shared(
            &app,
            &repo_root(),
            &work,
            host,
            &target,
            &manifest,
            Some(&plans),
            false,
            &dev_out,
        )
        .expect("warm dev edit");
        edit_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    assert!(
        fs::read(&runtime).unwrap() == expected,
        "stale Swift runtime"
    );
    eprintln!("Desktop Swift warm single-line dev edits ({target}, ms): {edit_ms:?}");

    // Measure `import Foundation` release staging size and runtime execution.
    let fnd_app = dir.path().join("app-foundation");
    fs::create_dir_all(&fnd_app).unwrap();
    let fnd_manifest = json!({ "app": { "id": "dev.exact.desk.fnd", "name": "DeskFnd" } });
    fs::write(fnd_app.join("app.json"), fnd_manifest.to_string()).unwrap();
    fs::write(fnd_app.join("app.contract"), contract).unwrap();
    fs::write(
        fnd_app.join("app.swift"),
        r#"import ExactApp
import ExactTypes
import Foundation

func summarizeDirect(_ orders: Rows<Order>, _ least: Double) -> DirectSummary {
  var amount = 0.0; var count = 0.0
  for row in orders { if row.active && row.price >= least { amount += row.price * row.quantity; count += 1.0 } }
  return DirectSummary(amount: amount, count: count)
}
func pingDirect(_ n: Double) {}
func greetDirect(_ name: String) -> String { name.isEmpty ? "" : "hi:\(name)" }
func failDirect(_ code: Double) throws { if code > 0.0 { throw DirectError(Int32(code)) } }

final class FndApp {
  func summary(_ least: Double) -> String {
    let loc = Locale(identifier: "en_US")
    let lang = loc.localizedString(forLanguageCode: "ja") ?? "ja"
    return "fnd:\(lang):\(UUID().uuidString.count):\(Int(least))"
  }
  func sumOrders(_ orders: Table<Order>, _ least: Double) -> Double {
    var t = 0.0; for r in orders { if r.active && r.price >= least { t += r.price * r.quantity } }; return t
  }
  func makeOrders() throws -> Table<Order> {
    var b = TableBuilder<Order>(capacity: 2)
    try b.push(Order(price: 25.0, quantity: 2.0, active: true, name: "tea"))
    try b.push(Order(price: 60.0, quantity: 3.0, active: true, name: "beans"))
    return b.finish()
  }
}

let exactApp = exactExport(
  FndApp.self, "summary", "sumOrders", "makeOrders",
  direct: "summarizeDirect", "pingDirect", "greetDirect", "failDirect"
)
"#,
    )
    .unwrap();
    let fnd_dir = dir.path().join("stage-foundation");
    let fnd_lib = fnd_dir.join(desktop::library_file(host));
    desktop::build_shared(
        &fnd_app,
        &repo_root(),
        &work,
        host,
        &target,
        &fnd_manifest,
        Some(&plans),
        true,
        &fnd_lib,
    )
    .expect("desktop::build_shared Foundation app.swift");
    let fnd_main = fs::metadata(&fnd_lib).unwrap().len();
    let (fnd_rt, fnd_files) = dir_bytes_excluding(&fnd_dir, &fnd_lib);
    eprintln!(
        "Desktop Swift+Foundation release ({target}): lib={fnd_main} B, staged_runtime={fnd_rt} B ({} files)",
        fnd_files.len()
    );
    let out_fnd = Command::new(&driver)
        .env_remove("LD_LIBRARY_PATH")
        .arg(&fnd_lib)
        .arg("fnd:Japanese:36:50")
        .output()
        .expect("run Foundation desktop driver");
    assert!(
        out_fnd.status.success()
            && String::from_utf8_lossy(&out_fnd.stdout).trim() == "DESKTOP_DRIVER_OK",
        "desktop Swift+Foundation driver failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out_fnd.stdout),
        String::from_utf8_lossy(&out_fnd.stderr)
    );
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
#[test]
fn desktop_kotlin_builds_and_runs_sources_tables_direct() {
    let host = if cfg!(windows) {
        Host::Windows
    } else {
        Host::Linux
    };
    let target = host_target();
    let dir = tempfile::tempdir().unwrap();

    // Allow verifying a pre-cross-compiled Kotlin/Native desktop library on Linux aarch64 where
    // JetBrains does not ship a host `konanc` binary.
    if let Ok(prebuilt) = std::env::var("EXACT_KN_DESKTOP_LIB") {
        if !prebuilt.is_empty() {
            let driver = compile_driver(dir.path());
            let out = Command::new(&driver)
                .arg(&prebuilt)
                .arg("desk-kn:least=50")
                .arg("pass_table")
                .output()
                .expect("run prebuilt Kotlin/Native desktop driver");
            assert!(
                out.status.success()
                    && String::from_utf8_lossy(&out.stdout).trim() == "DESKTOP_DRIVER_OK",
                "prebuilt Kotlin/Native desktop driver failed:\nstdout:\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            return;
        }
    }

    if check_kotlin_native_tools(&[]).is_err() {
        eprintln!("skipped: EXACT_KOTLIN_NATIVE_HOME (Kotlin/Native 2.5.0) is not configured");
        return;
    }

    let app = dir.path().join("app-kt");
    fs::create_dir_all(&app).unwrap();
    let manifest = json!({ "app": { "id": "dev.exact.desk.kt", "name": "DeskKt" } });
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
    let app_kt = r#"import exact.app.*
import exact.types.*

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

class DeskKtApp {
    fun summary(least: Double): String = "desk-kn:least=${least.toInt()}"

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
    ::DeskKtApp,
    "summary",
    "sumOrders",
    "makeOrders",
    direct = listOf("summarizeDirect", "pingDirect", "greetDirect", "failDirect", "passTableDirect"),
)
"#;

    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    fs::write(app.join("app.contract"), contract).unwrap();
    fs::write(app.join("app.kt"), app_kt).unwrap();

    let plans = build_desktop_test_plans();
    let checked = check_desktop(&app, host, &manifest, &["summary".into()])
        .expect("check_desktop kotlin")
        .expect("some desktop app code");
    assert_eq!(checked.file_name(), "app.kt");
    #[cfg(windows)]
    exact_library_build::build_host_libraries(
        &app.canonicalize().unwrap(),
        &repo_root().canonicalize().unwrap(),
        Some(&plans),
    )
    .expect("exact test passes canonical Windows paths to the compiler");

    let work = dir.path().join("work");
    let out_lib = dir
        .path()
        .join("stage-release")
        .join(desktop::library_file(host));
    desktop::build_shared(
        &app,
        &repo_root(),
        &work,
        host,
        &target,
        &manifest,
        Some(&plans),
        true,
        &out_lib,
    )
    .expect("desktop::build_shared release app.kt");
    assert!(out_lib.is_file());
    let rel_bytes = fs::metadata(&out_lib).unwrap().len();
    eprintln!("Desktop Kotlin/Native release ({target}): lib={rel_bytes} B");

    let driver = compile_driver(dir.path());
    let out = Command::new(&driver)
        .arg(&out_lib)
        .arg("desk-kn:least=50")
        .arg("pass_table")
        .output()
        .expect("run desktop Kotlin/Native driver");
    assert!(
        out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "DESKTOP_DRIVER_OK",
        "desktop Kotlin/Native driver failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    // Measure 3 warm single-line dev edits.
    let dev_lib = dir
        .path()
        .join("stage-dev")
        .join(desktop::library_file(host));
    desktop::build_shared(
        &app,
        &repo_root(),
        &work,
        host,
        &target,
        &manifest,
        Some(&plans),
        false,
        &dev_lib,
    )
    .expect("warmup dev build");
    let mut edit_ms = Vec::new();
    for i in 1..=3 {
        fs::write(
            app.join("app.kt"),
            app_kt.replace("desk-kn:least=", &format!("desk-kn-{i}:least=")),
        )
        .unwrap();
        let t0 = Instant::now();
        desktop::build_shared(
            &app,
            &repo_root(),
            &work,
            host,
            &target,
            &manifest,
            Some(&plans),
            false,
            &dev_lib,
        )
        .expect("warm dev edit");
        edit_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    eprintln!("Desktop Kotlin/Native warm single-line dev edits ({target}, ms): {edit_ms:?}");
}

#[test]
fn desktop_rust_libraries_keep_separate_entries() {
    use exact_library_abi::{Entry, Platform};
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let module = app.join("modules/deck");
    fs::create_dir_all(&module).unwrap();
    let manifest = json!({"packages": ["local/deck"]});
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    fs::write(
        module.join("module.contract"),
        "module:\n  read deal() -> number\n",
    )
    .unwrap();
    let mut plan = exact_plan::builder::PlanBuilder::new(0, 0);
    let number = plan.primitive(exact_plan::TypeKind::Number);
    for (path, op) in [(app, "player"), (module.as_path(), "deal")] {
        plan.source(
            if op == "deal" { "local/deck.deal" } else { op },
            &[],
            number,
        );
        fs::write(
            path.join("app.rs"),
            format!(
                "#[derive(Default)]
struct App;
exact_app::export!(App: {op});
impl App {{
    async fn {op}(&self) -> Result<f64, exact_app::Error> {{ Ok(7.0) }}
}}
"
            ),
        )
        .unwrap();
    }
    let mut plans = ContractPlans::from_plan(plan.finish().unwrap());
    plans.provider_sources.insert(
        "local/deck.deal".into(),
        exact_library_build::codegen::ProviderSource::Operation,
    );
    let host = if cfg!(windows) {
        Host::Windows
    } else {
        Host::Linux
    };
    let out = app.join(desktop::library_file(host));
    desktop::build_shared(
        app,
        &repo_root(),
        &app.join("work"),
        host,
        &host_target(),
        &manifest,
        Some(&plans),
        false,
        &out,
    )
    .unwrap();
    #[repr(C)]
    struct Entries {
        entries: *const Entry,
        count: usize,
    }
    // Read the common prefix of the generated table while the library is loaded.
    unsafe {
        let lib = libloading::Library::new(out).unwrap();
        let load = lib
            .get::<unsafe extern "C" fn() -> *const Entries>(desktop::EXPORT.as_bytes())
            .unwrap();
        let table = &*load();
        assert_eq!(table.count, 2);
        for (entry, name) in std::slice::from_raw_parts(table.entries, table.count)
            .iter()
            .zip(["player", "local/deck.deal"])
        {
            let exports = (*entry(&Platform::NONE)).exports;
            let bytes = std::slice::from_raw_parts(exports.data, exports.length);
            assert!(
                bytes.windows(name.len()).any(|s| s == name.as_bytes()),
                "{name}"
            );
        }
    }
}
