//! End-to-end verification of Alien v0.1.1 compiled app code (`codegen_alien.rs`, `alien.rs`,
//! `direct_alien.rs`), pure Alien IBSL v1 table builder bit-exactness (`GOLDEN_ORDER_BYTES`),
//! strict RFC 8259 JSON with RFC 6901 error paths, direct functions, trap containment, plain
//! Wasm32 import rewriting (with seeded invalid-import refusal), exact version pinning,
//! watchOS/Windows/armv7 target refusals, and LLP 1279 D6 large-runtime exclusion.

use crate::{
    alien::{alien_target, rewrite_wasm_exact_imports},
    codegen::ContractPlans,
    detect_all, find_alien, host_target, CrateType, Language, Package, REQUIRED_ALIEN_VERSION,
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

fn build_alien_test_plans() -> ContractPlans {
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
    b.source("selftest", &[], string);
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
fn large_runtime_exclusion_refuses_kotlin_plus_alien_and_allows_rust_plus_alien() {
    let dir = tempfile::tempdir().unwrap();
    let both_large = dir.path().join("both_large");
    fs::create_dir_all(&both_large).unwrap();
    fs::write(
        both_large.join("app.kt"),
        "class K { suspend fun a(): String = \"k\" }\nval exactApp = exactExport(::K, \"a\")\n",
    )
    .unwrap();
    fs::write(
        both_large.join("app.aln"),
        "(import exact_app)\n(def exact-sources () -> str \"b\")\n(def b () -> Task (task-ok \"a\"))\n",
    )
    .unwrap();

    let err = detect_all(&both_large).unwrap_err();
    assert!(
        err.contains("app.kt") && err.contains("app.aln") && err.contains("large runtime"),
        "unexpected large-runtime refusal: {err}"
    );

    let mixed_ok = dir.path().join("mixed_ok");
    fs::create_dir_all(&mixed_ok).unwrap();
    fs::write(mixed_ok.join("app.rs"), "exact_app::export!(App: a);\n").unwrap();
    fs::write(
        mixed_ok.join("app.aln"),
        "(import exact_app)\n(def exact-sources () -> str \"b\")\n(def b () -> Task (task-ok \"a\"))\n",
    )
    .unwrap();
    let langs = detect_all(&mixed_ok).unwrap();
    assert_eq!(langs.len(), 2);
    assert_eq!(langs[0].0, Language::Rust);
    assert_eq!(langs[1].0, Language::Alien);
}

#[test]
fn wasm_import_rewriter_rewrites_env_to_exact_and_refuses_unknown_imports() {
    fn encode_wasm_with_imports(imports: &[(&str, &str)]) -> Vec<u8> {
        let mut out = b"\0asm\x01\0\0\0".to_vec();
        // Type section (1): () -> ()
        out.extend_from_slice(&[1, 4, 1, 0x60, 0, 0]);
        // Import section (2)
        let mut sec = vec![imports.len() as u8];
        for &(m, n) in imports {
            sec.push(m.len() as u8);
            sec.extend_from_slice(m.as_bytes());
            sec.push(n.len() as u8);
            sec.extend_from_slice(n.as_bytes());
            sec.push(0); // func
            sec.push(0); // type idx 0
        }
        out.push(2);
        out.push(sec.len() as u8);
        out.extend_from_slice(&sec);
        out
    }

    let ok_wasm = encode_wasm_with_imports(&[("env", "read"), ("env", "wake")]);
    let rewritten = rewrite_wasm_exact_imports(&ok_wasm).unwrap();
    assert!(rewritten.windows(5).any(|w| w == b"exact"));
    assert!(!rewritten.windows(3).any(|w| w == b"env"));

    // Seeded invalid import must be refused (W1).
    let bad_wasm =
        encode_wasm_with_imports(&[("env", "read"), ("wasi_snapshot_preview1", "fd_write")]);
    let err = rewrite_wasm_exact_imports(&bad_wasm).unwrap_err();
    assert!(
        err.contains("wasi_snapshot_preview1.fd_write"),
        "expected invalid import refusal: {err}"
    );
}

#[test]
fn alien_target_refuses_watchos_windows_and_armv7_android() {
    assert_eq!(
        alien_target("aarch64-apple-darwin").unwrap(),
        "aarch64-apple-darwin"
    );
    assert_eq!(
        alien_target("aarch64-apple-ios").unwrap(),
        "aarch64-apple-ios"
    );
    assert_eq!(
        alien_target("aarch64-apple-ios-sim").unwrap(),
        "aarch64-apple-ios-sim"
    );
    assert_eq!(
        alien_target("aarch64-linux-android").unwrap(),
        "aarch64-linux-android"
    );
    assert_eq!(
        alien_target("x86_64-linux-android").unwrap(),
        "x86-64-linux-android"
    );
    assert_eq!(
        alien_target("x86_64-unknown-linux-gnu").unwrap(),
        "x86-64-linux"
    );
    assert_eq!(
        alien_target("aarch64-unknown-linux-gnu").unwrap(),
        "aarch64-linux"
    );
    assert_eq!(
        alien_target("wasm32-unknown-unknown").unwrap(),
        "wasm32-unknown-unknown"
    );

    assert!(alien_target("aarch64-apple-watchos")
        .unwrap_err()
        .contains("watchOS"));
    assert!(alien_target("armv7-linux-androideabi")
        .unwrap_err()
        .contains("32-bit ARM"));
    assert!(alien_target("x86_64-pc-windows-msvc")
        .unwrap_err()
        .contains("Windows"));
}

#[cfg(unix)]
#[test]
fn alien_version_pin_refuses_mismatched_compiler() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let fake = dir.path().join("fake-alien");
    fs::write(&fake, "#!/bin/sh\necho 'alien v0.1.0'\n").unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let err = find_alien(&[("EXACT_ALIEN", fake.to_str().unwrap())]).unwrap_err();
    assert!(
        err.contains(REQUIRED_ALIEN_VERSION) && err.contains("0.1.0"),
        "expected version pin refusal: {err}"
    );
}

#[test]
fn alien_table_builder_matches_golden_bytes_json_paths_direct_and_trap_barrier() {
    if !crate::test_compiler(Language::Alien) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.alntest","name":"AlienTest"}}"#,
    )
    .unwrap();
    let contract = r#"enum Priority = *"normal" | "urgent"
type Order = { price: number, active: bool, name: string }
type Note = { id: string, title: string, priority: Priority = "normal", tag: string? }
type Total = { amount: number, count: number }

component App:
  resource notes = notes() as shape Note[] else empty()
  resource selftest = selftest() as shape string else empty()
  view:
    text `${selftest}`
"#;
    fs::write(app.join("app.contract"), contract).unwrap();

    let app_aln = r#"(import exact_app)
(import exact_types)

(def exact-sources () -> str "notes, selftest")
(def exact-direct () -> str "sumOrders, checkedDouble, explode, buildOrders, passOrders")

(def notes () -> Task !ffi
  (let ((b (Note-builder-new)))
    (let ((empty (Note-builder-finish b)))
      (if (null empty)
        (task-fail "E_TABLE" "empty build failed")
        (task-ok empty)))))

(def selftest () -> Task
  (let ((r1 (Note-from-json "{\"id\":\"n1\",\"title\":\"hello\",\"priority\":\"normal\"}")))
    (match r1
      ((Err e) (task-fail (AppError-code e) (AppError-message e)))
      ((Ok n1)
       (let ((r2 (Note-from-json "{\"id\":\"n2\",\"title\":123,\"priority\":\"normal\"}")))
         (match r2
           ((Ok _) (task-fail "E_TEST" "bad json should fail"))
           ((Err e2)
            (let ((r3 (Note-from-json "{\"id\":\"n3\",\"title\":\"ok\",\"title\":\"dup\",\"priority\":\"normal\"}")))
              (match r3
                ((Ok _) (task-fail "E_TEST" "dup key should fail"))
                ((Err _)
                 (let ((r4 (Note-from-json "{\"id\":\"n4\",\"title\":\"ok\"}")))
                   (match r4
                     ((Ok _) (task-fail "E_TEST" "missing priority should fail"))
                     ((Err _)
                      (if (and (equal (Note-id n1) "n1")
                               (equal (Priority-to-str (Note-priority n1)) "normal")
                               (not (opt-some? (Note-tag n1)))
                               (equal (AppError-code e2) "E_JSON"))
                        (task-ok (cat "all-ok:" (AppError-message e2)))
                        (task-fail "E_TEST" "note fields mismatch")))))))))))))))

(def- sum-loop ((rows OrderRows) (min-price f64) (i i64) (n i64) (amt f64) (cnt f64)) -> Total !ffi
  (if (>= i n)
    (make-Total amt cnt)
    (let ((p (Order-rows-price rows i))
          (act (Order-rows-active rows i)))
      (if (and act (f64>= p min-price))
        (sum-loop rows min-price (+ i 1) n (f64+ amt p) (f64+ cnt 1.0))
        (sum-loop rows min-price (+ i 1) n amt cnt)))))

(def sum-orders ((rows OrderRows) (min-price f64)) -> Total !ffi
  (sum-loop rows min-price 0 (Order-rows-len rows) 0.0 0.0))

(def checked-double ((x f64)) -> (Result f64 i64)
  (if (f64< x 0.0)
    (Err -2)
    (Ok (f64* x 2.0))))

(def explode ((x f64)) -> f64
  (let ((_ x))
    (error "boom from alien")))

(def build-orders ((second-price f64)) -> (Result OrderTable i64) !ffi
  (let ((b (Order-builder-new)))
    (if (and (Order-builder-push b (make-Order 12.5 t "hi"))
             (Order-builder-push b (make-Order second-price nil "ok")))
      (let ((t (Order-builder-finish b)))
        (if (null t) (Err -3) (Ok t)))
      (Err -3))))

(def pass-orders ((tbl OrderTable)) -> OrderTable
  tbl)
"#;
    fs::write(app.join("app.aln"), app_aln).unwrap();

    let plans = build_alien_test_plans();
    let root = repo_root();
    let target = host_target();
    let work = dir.path().join("work");

    // 1. Native Cdylib build + live C driver check.
    let built = Package {
        app: &app,
        root,
        work: &work,
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    }
    .build_lang(Language::Alien, false)
    .unwrap();

    let expected_hex: String = GOLDEN_ORDER_BYTES
        .iter()
        .map(|b| format!("0x{b:02x}"))
        .collect::<Vec<_>>()
        .join(", ");
    let lib_path = built.library.to_string_lossy().replace('\\', "\\\\");
    let driver_c = dir.path().join("driver.c");
    fs::write(
        &driver_c,
        format!(
            r#"#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

static const uint8_t GOLDEN[] = {{ {expected_hex} }};
static void noop_wake(void *c, uint64_t o) {{ (void)c; (void)o; }}

int main(void) {{
    void *h = dlopen("{lib_path}", RTLD_NOW);
    if (!h) {{ printf("dlopen failed: %s\n", dlerror()); return 1; }}
    exact_library_entry *entry = (exact_library_entry *)dlsym(h, "exact_library_alien");
    if (!entry) {{ puts("dlsym failed"); return 2; }}
    exact_platform plat = {{ NULL, NULL }};
    const exact_library *lib = entry(&plat);
    if (!lib || lib->version != EXACT_LIBRARY_VERSION || lib->function_count != 5u || !lib->drop_view) return 3;

    // Direct call 0: sumOrders over GOLDEN_ORDER_BYTES.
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
    if (amount != 12.5 || count != 1.0) {{ printf("sum got %f %f\n", amount, count); return 5; }}

    // Direct call 1: checkedDouble ok & fallible error.
    exact_direct_fn dbl_fn = (exact_direct_fn)lib->functions[1];
    exact_direct_arg ok_arg; ok_arg.number = 3.0;
    double res = 0.0;
    if (dbl_fn(&ok_arg, &res) != 0 || res != 6.0) return 6;
    exact_direct_arg bad_arg; bad_arg.number = -1.0;
    if (dbl_fn(&bad_arg, &res) != -2) return 7;

    // Direct call 2: Alien error trap contained to EXACT_ERR_PANIC (-1).
    exact_direct_fn exp_fn = (exact_direct_fn)lib->functions[2];
    int32_t trap_rc = exp_fn(&bad_arg, &res);
    if (trap_rc != EXACT_ERR_PANIC) {{ printf("explode rc=%d\n", trap_rc); return 8; }}

    // Direct calls 3 & 4: bit-exact GOLDEN_ORDER_BYTES table return + O(1) pass-back + drop_view.
    exact_direct_fn build_fn = (exact_direct_fn)lib->functions[3];
    exact_direct_fn pass_fn = (exact_direct_fn)lib->functions[4];
    exact_direct_arg p_arg; p_arg.number = 4.0;
    exact_view built_v = {{0, {{NULL, 0}}}};
    if (build_fn(&p_arg, &built_v) != 0) return 13;
    if (built_v.handle == 0 || built_v.bytes.length != sizeof(GOLDEN) ||
        memcmp(built_v.bytes.data, GOLDEN, sizeof(GOLDEN)) != 0) {{
        printf("golden mismatch len=%zu exp=%zu\n", built_v.bytes.length, sizeof(GOLDEN));
        return 14;
    }}
    exact_direct_arg pass_arg; pass_arg.view = built_v;
    exact_view passed = {{0, {{NULL, 0}}}};
    if (pass_fn(&pass_arg, &passed) != 0) return 15;
    if (passed.handle != built_v.handle || passed.bytes.data != built_v.bytes.data) return 16;
    lib->drop_view(passed.handle);
    lib->drop_view(built_v.handle);

    // Run `selftest` turn and verify JSON + RFC 6901 pointer answer.
    exact_host host = {{ 1u, NULL, noop_wake }};
    void *inst = lib->open(&host);
    if (!inst) return 9;

    exact_buf ev1; exact_buf_init(&ev1);
    exact_val_w_list(&ev1, 1u);
    exact_val_w_list(&ev1, 2u);
    exact_val_w_f64(&ev1, (double)EXACT_OPENED);
    exact_val_w_bool(&ev1, false);
    exact_batch b1 = {{ {{ ev1.data, ev1.len }}, NULL, 0u }};
    exact_batch w1 = {{ {{ NULL, 0u }}, NULL, 0u }};
    if (lib->turn(inst, &b1, &w1) != 0) return 10;
    lib->release(inst);
    exact_buf_free(&ev1);

    exact_buf ev2; exact_buf_init(&ev2);
    exact_val_w_list(&ev2, 1u);
    exact_val_w_list(&ev2, 5u);
    exact_val_w_f64(&ev2, (double)EXACT_CALL);
    exact_val_w_f64(&ev2, 1.0);
    exact_val_w_cstr(&ev2, "selftest");
    exact_val_w_list(&ev2, 0u);
    exact_val_w_list(&ev2, 0u);
    exact_batch b2 = {{ {{ ev2.data, ev2.len }}, NULL, 0u }};
    exact_batch w2 = {{ {{ NULL, 0u }}, NULL, 0u }};
    if (lib->turn(inst, &b2, &w2) != 0) return 11;
    if (!w2.records.data || w2.records.length == 0) return 12;
    exact_val_r vr = {{ w2.records.data, w2.records.length, 0 }};
    uint32_t batch_n = 0, rec_n = 0; double kind = 0, cid = 0; exact_str ans;
    if (!exact_val_r_list(&vr, &batch_n) || batch_n != 1u ||
        !exact_val_r_list(&vr, &rec_n) ||
        !exact_val_r_f64(&vr, &kind) ||
        !exact_val_r_f64(&vr, &cid)) {{
        printf("bad header decode batch=%u rec=%u kind=%f\n", batch_n, rec_n, kind);
        return 17;
    }}
    if (rec_n != 3u || kind != (double)EXACT_ANSWER) {{
        exact_str fc = {{0, 0}}, fm = {{0, 0}};
        exact_val_r_str(&vr, &fc);
        exact_val_r_str(&vr, &fm);
        printf("got kind=%f rec_n=%u code=%.*s msg=%.*s\n", kind, rec_n, (int)fc.len, fc.data, (int)fm.len, fm.data);
        return 17;
    }}
    if (cid != 1.0 || !exact_val_r_str(&vr, &ans)) {{
        puts("bad answer str decode");
        return 17;
    }}
    if (ans.len < 7 || memcmp(ans.data, "all-ok:", 7) != 0 ||
        !memchr(ans.data, '/', ans.len)) {{
        printf("unexpected answer: %.*s\n", (int)ans.len, ans.data);
        return 18;
    }}
    lib->release(inst);
    exact_buf_free(&ev2);
    lib->close(inst);
    dlclose(h);
    return 0;
}}
"#
        ),
    )
    .unwrap();

    let driver_bin = dir.path().join("driver");
    let cc_out = Command::new("cc")
        .args(["-std=c11", "-O1"])
        .arg("-I")
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg(&driver_c)
        .arg("-o")
        .arg(&driver_bin)
        .output()
        .unwrap();
    assert!(
        cc_out.status.success(),
        "compile driver failed:\n{}",
        String::from_utf8_lossy(&cc_out.stderr)
    );
    let run_out = Command::new(&driver_bin).output().unwrap();
    assert!(
        run_out.status.success(),
        "driver exited {:?}:\nstdout: {}\nstderr: {}",
        run_out.status.code(),
        String::from_utf8_lossy(&run_out.stdout),
        String::from_utf8_lossy(&run_out.stderr)
    );

    // 2. Wasm32 plain-module build + verify imports are ONLY `exact.read` and `exact.wake`.
    let wasm_built = Package {
        app: &app,
        root,
        work: &work,
        target: "wasm32-unknown-unknown",
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    }
    .build_lang(Language::Alien, false)
    .unwrap();
    let wasm_bytes = fs::read(&wasm_built.library).unwrap();
    assert!(wasm_bytes.starts_with(b"\0asm\x01\0\0\0"));
    // Re-running rewriter validates every import is `exact.read` / `exact.wake`.
    let _ = rewrite_wasm_exact_imports(&wasm_bytes).unwrap();
}

#[test]
fn alien_sibling_module_code_config_check_all_and_delivery_digest() {
    if !crate::test_compiler(Language::Alien) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{
  "app": { "id": "dev.exact.alnsib", "name": "AlienSib" },
  "code": { "alien": { "sources": ["helper.aln"], "flags": ["-O2"] } }
}"#,
    )
    .unwrap();
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let string = b.primitive(exact_plan::TypeKind::String);
    b.source("greet", &[], string);
    fs::write(
        app.join("helper.aln"),
        "(module helper\n  (export helper-msg)\n  (def helper-msg () -> str \"from-sibling\"))\n",
    )
    .unwrap();
    fs::write(
        app.join("app.aln"),
        "(import exact_app)\n(import helper)\n(def exact-sources () -> str \"greet\")\n(def greet () -> Task (task-ok (helper-msg)))\n",
    )
    .unwrap();

    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(app.join("app.json")).unwrap()).unwrap();
    let plan = b.finish().unwrap();
    let d1 = crate::delivery::delivery_digest(&app, &plan, &manifest)
        .unwrap()
        .unwrap();
    let plans = ContractPlans::from_plan(plan.clone());

    let work = dir.path().join("work");
    let target = host_target();
    let pkg = Package {
        app: &app,
        root: repo_root(),
        work: &work,
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    };
    pkg.check_all(false).unwrap();
    let built = pkg.build_lang(Language::Alien, false).unwrap();
    assert!(built.library.is_file());

    // Changing the sibling `.aln` source changes the delivery digest (W1).
    fs::write(
        app.join("helper.aln"),
        "(module helper\n  (export helper-msg)\n  (def helper-msg () -> str \"updated-sibling\"))\n",
    )
    .unwrap();
    let d2 = crate::delivery::delivery_digest(&app, &plan, &manifest)
        .unwrap()
        .unwrap();
    assert_ne!(d1, d2, "sibling .aln edit must change delivery code digest");
}
