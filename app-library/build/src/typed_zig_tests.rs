//! End-to-end verification of the Zig 0.15.2 template (`codegen_zig.rs`), Zig SDK (`exact_app.zig`,
//! `exact_slab.zig`, `exact_json.zig`), IBSL v1 table builder bit-exactness (`GOLDEN_ORDER_BYTES`),
//! strict RFC 8259 JSON with RFC 6901 error paths, direct functions, `code.zig` named modules, and
//! exact Zig version pinning (LLP 1279 D1, D4, D6).

use crate::{
    codegen::ContractPlans, find_zig, host_target, CrateType, Language, Package,
    REQUIRED_ZIG_VERSION,
};
use exact_slab::GOLDEN_ORDER_BYTES;
use std::fs;
use std::path::Path;
use std::process::Command;

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn build_zig_test_plans() -> ContractPlans {
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let num = b.primitive(exact_plan::TypeKind::Number);
    let boolean = b.primitive(exact_plan::TypeKind::Bool);
    let string = b.primitive(exact_plan::TypeKind::String);
    let opt_str = b.option(string);
    let priority = b.string_enum(&["normal".to_string(), "urgent".to_string()]);
    let order = b.record(
        "Order",
        &[("price", num), ("active", boolean), ("name", string)],
    );
    let _orders = b.list(order);
    let total = b.record("Total", &[("amount", num), ("count", num)]);
    let note = b.record(
        "Note",
        &[
            ("id", string),
            ("title", string),
            ("priority", priority),
            ("tag", opt_str),
        ],
    );
    let notes_list = b.list(note);
    b.source("notes", &[], notes_list);
    let _ = total;
    let mut plans = ContractPlans::from_plan(b.finish().unwrap());
    plans.string_enums.push(crate::StringEnumDecl {
        name: "Priority".into(),
        values: vec!["normal".into(), "urgent".into()],
        default: Some("normal".into()),
    });
    plans
}

#[test]
fn zig_table_builder_matches_golden_bytes_json_paths_and_direct_entry() {
    if !crate::test_compiler(Language::Zig) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.zigtest","name":"ZigTest"}}"#,
    )
    .unwrap();
    let contract = r#"enum Priority = *"normal" | "urgent"
type Order = { price: number, active: bool, name: string }
type Note = { id: string, title: string, priority: Priority = "normal", tag: string? }
type Total = { amount: number, count: number }

component App:
  resource notes = notes() as shape Note[] else empty()
  view:
    text `ok`
"#;
    fs::write(app.join("app.contract"), contract).unwrap();

    let app_zig = r#"const exact = @import("exact_app");
const types = @import("exact_types");

pub const exact_sources = .{"notes"};
pub const exact_direct = .{ "sum_orders", "checked_double", "build_orders", "pass_orders" };

pub const App = struct {
    pub fn notes(_: *App, call: *exact.Call) void {
        var b = exact.TableBuilder(types.Note).init(call.turnAllocator());
        defer b.deinit();
        var t = b.finish() catch {
            call.fail("E_TABLE", "failed");
            return;
        };
        defer t.release();
        call.answer(t);
    }
};

pub fn sum_orders(rows: exact.Rows(types.Order), min_price: f64) types.Total {
    var out = types.Total{ .amount = 0.0, .count = 0.0 };
    for (0..rows.len()) |i| {
        const row = rows.get(i);
        if (row.active() and row.price() >= min_price) {
            out.amount += row.price();
            out.count += 1.0;
        }
    }
    return out;
}

pub fn checked_double(x: f64) !f64 {
    if (x < 0.0) return error.Negative;
    return x * 2.0;
}

pub fn build_orders(second_price: f64) !exact.Table(types.Order) {
    var b = exact.TableBuilder(types.Order).init(exact.allocator);
    defer b.deinit();
    try b.push(.{ .price = 12.5, .active = true, .name = "hi" });
    try b.push(.{ .price = second_price, .active = false, .name = "ok" });
    return try b.finish();
}

pub fn pass_orders(t: exact.Table(types.Order)) exact.Table(types.Order) {
    return t.retain();
}
"#;
    fs::write(app.join("app.zig"), app_zig).unwrap();

    let plans = build_zig_test_plans();
    let root = repo_root();
    let target = host_target();
    let work = dir.path().join("work");

    // 1. Build app.zig as a host Cdylib exporting `exact_library_zig`.
    let built = Package {
        app: &app,
        root,
        work: &work,
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    }
    .build_lang(Language::Zig, false)
    .unwrap();

    // 2. Run a Zig test executable against the generated `exact_types.zig` + `exact_app.zig`
    //    verifying IBSL v1 golden bytes, NaN refusal, strict RFC 8259 JSON + RFC 6901 error paths.
    let gen_types = built.library.with_file_name("gen/exact_types.zig");
    let expected_hex: String = GOLDEN_ORDER_BYTES
        .iter()
        .map(|b| format!("0x{b:02x}"))
        .collect::<Vec<_>>()
        .join(", ");
    let driver_zig = dir.path().join("driver.zig");
    fs::write(
        &driver_zig,
        format!(
            r#"const std = @import("std");
const exact = @import("exact_app");
const types = @import("exact_types");

const GOLDEN = [_]u8{{ {expected_hex} }};

pub fn main() !void {{
    const alloc = std.heap.page_allocator;

    // IBSL v1 TableBuilder matches GOLDEN_ORDER_BYTES bit-for-bit.
    var b = exact.TableBuilder(types.Order).init(alloc);
    defer b.deinit();
    try b.push(.{{ .price = 12.5, .active = true, .name = "hi" }});
    try b.push(.{{ .price = 4.0, .active = false, .name = "ok" }});
    var tbl = try b.finish();
    defer tbl.release();
    const bytes = tbl.bytes();
    if (!std.mem.eql(u8, bytes, &GOLDEN)) {{
        std.debug.print("golden mismatch len={{d}} want={{d}}\n", .{{ bytes.len, GOLDEN.len }});
        return error.GoldenMismatch;
    }}

    // NaN is refused by TableBuilder.
    var bad_b = exact.TableBuilder(types.Order).init(alloc);
    defer bad_b.deinit();
    if (bad_b.push(.{{ .price = std.math.nan(f64), .active = true, .name = "x" }})) |_| {{
        return error.NanAccepted;
    }} else |_| {{}}

    // Zero-copy Rows(Order) read.
    const rows = try tbl.open();
    if (rows.len() != 2) return error.RowLen;
    if (rows.get(0).price() != 12.5 or !rows.get(0).active() or !std.mem.eql(u8, rows.get(0).name(), "hi")) return error.Row0;
    if (rows.get(1).price() != 4.0 or rows.get(1).active() or !std.mem.eql(u8, rows.get(1).name(), "ok")) return error.Row1;

    // Strict RFC 8259 JSON round-trip + surrogate pairs + optional omission + unknown key skip.
    const ok_json =
        "[{{\"id\":\"1\",\"title\":\"a\\uD83D\\uDE00b\",\"priority\":\"normal\",\"extra\":99}},{{\"id\":\"2\",\"title\":\"ok\",\"priority\":\"urgent\",\"tag\":\"v\"}}]";
    switch (exact.json.decode([]const types.Note, alloc, ok_json)) {{
        .ok => |ns| {{
            if (ns.len != 2) return error.JsonLen;
            if (ns[0].priority != .normal or ns[0].tag != null) return error.JsonDefaults;
            if (!std.mem.eql(u8, ns[0].title, "a\xf0\x9f\x98\x80b")) return error.JsonSurrogate;
            if (ns[1].priority != .urgent or ns[1].tag == null or !std.mem.eql(u8, ns[1].tag.?, "v")) return error.JsonItem1;
        }},
        .err => |e| {{
            std.debug.print("json decode failed: {{s}}\n", .{{e.message}});
            return error.JsonDecodeFailed;
        }},
    }}

    // RFC 6901 error path `/1/title`.
    const bad_path =
        "[{{\"id\":\"1\",\"title\":\"ok\",\"priority\":\"normal\"}},{{\"id\":\"2\",\"title\":123,\"priority\":\"normal\"}}]";
    switch (exact.json.decode([]const types.Note, alloc, bad_path)) {{
        .ok => return error.BadPathAccepted,
        .err => |e| {{
            if (!std.mem.eql(u8, e.code, "E_JSON") or std.mem.indexOf(u8, e.message, "/1/title") == null) {{
                std.debug.print("expected /1/title error, got {{s}}: {{s}}\n", .{{ e.code, e.message }});
                return error.BadPathWrong;
            }}
        }},
    }}

    // Duplicate object key refusal.
    switch (exact.json.decode(types.Note, alloc, "{{\"id\":\"1\",\"id\":\"2\",\"title\":\"x\"}}")) {{
        .ok => return error.DupKeyAccepted,
        .err => {{}},
    }}

    // Non-finite number refusal in encode.
    switch (exact.json.encode(alloc, types.Order{{ .price = std.math.inf(f64), .active = true, .name = "x" }})) {{
        .ok => return error.InfEncoded,
        .err => {{}},
    }}
}}
"#
        ),
    )
    .unwrap();

    let zig = find_zig(&[]).unwrap();
    let driver_bin = dir.path().join("zig_driver");
    let cache_dir = work.join("zig/cache");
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
    let status = Command::new(&zig)
        .args(["build-exe", "--cache-dir"])
        .arg(cache_dir.join("local"))
        .arg("--global-cache-dir")
        .arg(cache_dir.join("global"))
        .args(["-target", ztarget, "-lc", "-cflags", "-std=c11", "--"])
        .arg("-I")
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg("-I")
        .arg(root.join("app-library/zig"))
        .arg(root.join("app-library/zig/exact_zig_bridge.c"))
        .args(["--dep", "exact_app", "--dep", "exact_types"])
        .arg(format!("-Mroot={}", driver_zig.display()))
        .args(["-target", ztarget])
        .arg(format!(
            "-Mexact_app={}",
            root.join("app-library/zig/exact_app.zig").display()
        ))
        .args(["-target", ztarget, "--dep", "exact_app"])
        .arg(format!("-Mexact_types={}", gen_types.display()))
        .arg(format!("-femit-bin={}", driver_bin.display()))
        .status()
        .unwrap();
    assert!(status.success(), "compile Zig SDK driver");
    let run = Command::new(&driver_bin).output().unwrap();
    assert!(
        run.status.success(),
        "Zig SDK driver failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );

    // 3. dlopen `exact_library_zig` from C and verify direct functions (`sum_orders`, `checked_double`).
    let dl_c = dir.path().join("dl_driver.c");
    let lib_path = built.library.to_string_lossy().replace('\\', "\\\\");
    fs::write(
        &dl_c,
        format!(
            r#"#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

static const uint8_t GOLDEN[] = {{ {expected_hex} }};
static void noop_wake(void *ctx, uint64_t opening) {{ (void)ctx; (void)opening; }}

int main(void) {{
    void *h = dlopen("{lib_path}", RTLD_NOW);
    if (!h) {{ printf("dlopen failed: %s\n", dlerror()); return 1; }}
    exact_library_entry *entry = (exact_library_entry *)dlsym(h, "exact_library_zig");
    if (!entry) {{ puts("dlsym failed"); return 2; }}
    exact_platform plat = {{ NULL, NULL }};
    const exact_library *lib = entry(&plat);
    if (!lib || lib->version != EXACT_LIBRARY_VERSION || lib->function_count != 4u || !lib->drop_view) return 3;

    exact_direct_fn sum_fn = (exact_direct_fn)lib->functions[0];
    exact_direct_arg args[2];
    args[0].view.handle = 1u;
    args[0].view.bytes.data = GOLDEN;
    args[0].view.bytes.length = sizeof(GOLDEN);
    args[1].number = 5.0;
    uint8_t out[16] = {{0}};
    if (sum_fn(args, out) != 0) return 4;
    double amount = 0.0, count = 0.0;
    memcpy(&amount, out + 0, 8u);
    memcpy(&count, out + 8, 8u);
    if (amount != 12.5 || count != 1.0) return 5;

    exact_direct_fn dbl_fn = (exact_direct_fn)lib->functions[1];
    exact_direct_arg ok_arg; ok_arg.number = 3.0;
    double res = 0.0;
    if (dbl_fn(&ok_arg, &res) != 0 || res != 6.0) return 6;
    exact_direct_arg bad_arg; bad_arg.number = -1.0;
    if (dbl_fn(&bad_arg, &res) == 0) return 7;

    // Direct zero-copy Table return and O(1) pass-back with drop_view.
    exact_direct_fn build_fn = (exact_direct_fn)lib->functions[2];
    exact_direct_fn pass_fn = (exact_direct_fn)lib->functions[3];
    exact_direct_arg p_arg; p_arg.number = 4.0;
    exact_view built = {{0, {{NULL, 0}}}};
    if (build_fn(&p_arg, &built) != 0) return 8;
    if (built.handle == 0 || built.bytes.length != sizeof(GOLDEN) ||
        memcmp(built.bytes.data, GOLDEN, sizeof(GOLDEN)) != 0) return 9;
    exact_direct_arg pass_arg; pass_arg.view = built;
    exact_view passed = {{0, {{NULL, 0}}}};
    if (pass_fn(&pass_arg, &passed) != 0) return 10;
    if (passed.handle != built.handle || passed.bytes.data != built.bytes.data) return 11;
    lib->drop_view(passed.handle);
    lib->drop_view(built.handle);

    // Unsolicited service replies and unknown future host events must not break a Zig app.
    exact_host host = {{ 1u, NULL, noop_wake }};
    void *inst = lib->open(&host);
    if (!inst) return 12;
    exact_buf ev; exact_buf_init(&ev);
    exact_val_w_list(&ev, 7u);
    exact_val_w_list(&ev, 2u);
    exact_val_w_f64(&ev, (double)EXACT_OPENED);
    exact_val_w_bool(&ev, false);
    exact_val_w_list(&ev, 6u);
    exact_val_w_f64(&ev, (double)EXACT_CLOCK);
    exact_val_w_f64(&ev, 1700000000.0);
    exact_val_w_f64(&ev, 0.0);
    exact_val_w_f64(&ev, 1.0);
    exact_val_w_f64(&ev, 0.0);
    exact_val_w_list(&ev, 8u);
    for (int i = 0; i < 8; i++) exact_val_w_f64(&ev, (double)i);
    exact_val_w_list(&ev, 3u);
    exact_val_w_f64(&ev, (double)EXACT_LIFE);
    exact_val_w_f64(&ev, (double)EXACT_LIFE_BACKGROUND);
    exact_val_w_f64(&ev, 0.0);
    exact_val_w_list(&ev, 7u);
    exact_val_w_f64(&ev, (double)EXACT_SECRET_RESULT);
    exact_val_w_f64(&ev, 91.0);
    exact_val_w_bool(&ev, true);
    exact_val_w_none(&ev);
    exact_val_w_bool(&ev, false);
    exact_val_w_cstr(&ev, "");
    exact_val_w_cstr(&ev, "");
    exact_val_w_list(&ev, 7u);
    exact_val_w_f64(&ev, (double)EXACT_FILE_RESULT);
    exact_val_w_f64(&ev, 92.0);
    exact_val_w_bool(&ev, false);
    exact_val_w_none(&ev);
    exact_val_w_unit(&ev);
    exact_val_w_cstr(&ev, "E_UNSUPPORTED");
    exact_val_w_cstr(&ev, "ignored");
    exact_val_w_list(&ev, 3u);
    exact_val_w_f64(&ev, 99.0);
    exact_val_w_cstr(&ev, "future-host-reply");
    exact_val_w_list(&ev, 2u);
    exact_val_w_f64(&ev, 1.0);
    exact_val_w_bool(&ev, true);
    exact_val_w_list(&ev, 5u);
    exact_val_w_f64(&ev, (double)EXACT_CALL);
    exact_val_w_f64(&ev, 1.0);
    exact_val_w_cstr(&ev, "notes");
    exact_val_w_list(&ev, 0u);
    exact_val_w_list(&ev, 0u);
    exact_batch in_b = {{ {{ ev.data, ev.len }}, NULL, 0u }};
    exact_batch out_b = {{ {{ NULL, 0u }}, NULL, 0u }};
    if (lib->turn(inst, &in_b, &out_b) != 0 || out_b.records.length == 0) return 13;
    lib->release(inst);
    lib->close(inst);
    exact_buf_free(&ev);
    return 0;
}}
"#
        ),
    )
    .unwrap();
    let dl_bin = dir.path().join("dl_driver");
    let cc = Command::new("clang")
        .args(["-std=c11", "-I"])
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg(&dl_c)
        .arg("-o")
        .arg(&dl_bin)
        .status()
        .unwrap();
    assert!(cc.success(), "compile dl_driver");
    let dl_run = Command::new(&dl_bin).output().unwrap();
    assert!(
        dl_run.status.success(),
        "dl_driver failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&dl_run.stdout),
        String::from_utf8_lossy(&dl_run.stderr)
    );
}

#[test]
fn zig_code_config_named_module_sibling_and_check_all() {
    if !crate::test_compiler(Language::Zig) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(app.join("vendor")).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{
  "app": { "id": "dev.exact.zigcfg", "name": "ZigCfg" },
  "code": {
    "zig": {
      "libraries": [{ "name": "mathmod", "path": "vendor/math.zig" }]
    }
  }
}"#,
    )
    .unwrap();
    fs::write(
        app.join("vendor/math.zig"),
        "pub fn triple(x: f64) f64 { return x * 3.0; }\n",
    )
    .unwrap();
    fs::write(
        app.join("helper.zig"),
        "pub fn addOne(x: f64) f64 { return x + 1.0; }\n",
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  resource val = val() as shape number else empty()\n  view:\n    text `${val}`\n",
    )
    .unwrap();
    fs::write(
        app.join("app.zig"),
        r#"const exact = @import("exact_app");
const mathmod = @import("mathmod");
const helper = @import("helper.zig");

pub const exact_sources = .{"val"};

pub const App = struct {
    pub fn val(_: *App, call: *exact.Call) void {
        call.answer(helper.addOne(mathmod.triple(6.0)));
    }
};
"#,
    )
    .unwrap();

    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let num = b.primitive(exact_plan::TypeKind::Number);
    b.source("val", &[], num);
    let plans = ContractPlans::from_plan(b.finish().unwrap());
    let target = host_target();
    let work = dir.path().join("work");
    let pkg = Package {
        app: &app,
        root: repo_root(),
        work: &work,
        target: &target,
        crate_type: CrateType::StaticLib,
        env: &[],
        plans: Some(&plans),
    };
    pkg.check_all(false).unwrap();
    let built = pkg.build_lang(Language::Zig, true).unwrap();
    assert!(built.library.is_file());
    assert!(built.files.iter().any(|p| p.ends_with("helper.zig")));
    assert!(built.files.iter().any(|p| p.ends_with("vendor/math.zig")));
    // Verify the repacked static archive contains `exact_library_zig` (regression for Zig 0.15.2
    // unaligned archive members being dropped by Apple `libtool -static`).
    let nm = Command::new("nm")
        .arg(&built.library)
        .output()
        .expect("nm on Zig staticlib");
    assert!(nm.status.success());
    let syms = String::from_utf8_lossy(&nm.stdout);
    assert!(
        syms.contains("exact_library_zig"),
        "Zig static archive missing exact_library_zig:\n{syms}"
    );

    // Type error in app.zig is caught by check_all.
    fs::write(
        app.join("app.zig"),
        r#"const exact = @import("exact_app");
pub const exact_sources = .{"val"};
pub const App = struct {
    pub fn val(_: *App, call: *exact.Call) void {
        const bad: i32 = "not a number";
        call.answer(@as(f64, @floatFromInt(bad)));
    }
};
"#,
    )
    .unwrap();
    assert!(pkg.check_all(false).is_err());
}

#[test]
fn zig_version_pin_refuses_wrong_or_missing_compiler_with_one_sentence() {
    let dir = tempfile::tempdir().unwrap();
    let fake_zig = if cfg!(windows) {
        let p = dir.path().join("fake-zig.cmd");
        fs::write(&p, "@echo 0.14.0\r\n").unwrap();
        p
    } else {
        let p = dir.path().join("fake-zig");
        fs::write(&p, "#!/bin/sh\necho 0.14.0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&p).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&p, perms).unwrap();
        }
        p
    };

    let fake_str = fake_zig.to_string_lossy().into_owned();
    let mismatch = find_zig(&[("EXACT_ZIG", &fake_str)]).unwrap_err();
    assert!(
        mismatch.contains(REQUIRED_ZIG_VERSION) && mismatch.contains("0.14.0"),
        "unexpected mismatch error: {mismatch}"
    );
    assert!(
        !mismatch.contains('\n'),
        "refusal should be one sentence: {mismatch}"
    );

    let missing = dir.path().join("no-such-zig");
    let missing_str = missing.to_string_lossy().into_owned();
    let err = find_zig(&[("EXACT_ZIG", &missing_str)]).unwrap_err();
    assert!(
        err.contains(REQUIRED_ZIG_VERSION) && err.contains("install"),
        "unexpected missing error: {err}"
    );
    assert!(!err.contains('\n'), "refusal should be one sentence: {err}");
}

/// A thread that Zig makes without libc has no thread state of Android's, so the first lock it takes
/// in the host's code hangs.
#[test]
fn zig_threads_on_android_are_the_systems() {
    let Some(sdk) = std::env::var_os("ANDROID_HOME").map(std::path::PathBuf::from) else {
        eprintln!("skipped: ANDROID_HOME is not set");
        return;
    };
    let env = crate::kotlin_android_tests::ndk_env(&sdk);
    if env.is_empty() || !crate::test_compiler(Language::Zig) {
        return;
    }
    let env: Vec<_> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.zig"),
        r#"const std = @import("std");
const exact = @import("exact_app");
pub const exact_sources = .{"count"};
var seen = std.atomic.Value(u32).init(0);
fn work() void {
    _ = seen.fetchAdd(1, .monotonic);
}
pub const App = struct {
    pub fn count(_: *App, call: *exact.Call) void {
        const thread = std.Thread.spawn(.{}, work, .{}) catch return;
        thread.join();
        call.answer(@as(f64, @floatFromInt(seen.load(.monotonic))));
    }
};
"#,
    )
    .unwrap();
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let number = b.primitive(exact_plan::TypeKind::Number);
    b.source("count", &[], number);
    let plans = ContractPlans::from_plan(b.finish().unwrap());
    let work = tempfile::tempdir().unwrap();
    let built = Package {
        app: app.path(),
        root: repo_root(),
        work: work.path(),
        target: "aarch64-linux-android",
        crate_type: CrateType::StaticLib,
        env: &env,
        plans: Some(&plans),
    }
    .build_lang(Language::Zig, true)
    .unwrap();
    let names = Command::new("nm").arg(&built.library).output().unwrap();
    let names = String::from_utf8_lossy(&names.stdout);
    assert!(names.contains("U pthread_create"), "{names}");
}
