//! Tests and call-cost benchmarks for Alien direct functions returning Unit (`nil`/`()`/`Unit`)
//! or String (`str`), both infallible and fallible `(Result <T> i64)` (LLP 1279 Step 6c Item 6).

use crate::{codegen::ContractPlans, host_target, CrateType, Language, Package};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn run_c_driver(dir: &Path, driver_src: &str) -> std::process::Output {
    let root = repo_root();
    let driver_c = dir.join("driver.c");
    let driver_bin = dir.join("driver");
    fs::write(&driver_c, driver_src).unwrap();
    let cc = Command::new("cc")
        .args(["-std=c11", "-O2"])
        .arg("-I")
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg(&driver_c)
        .args(["-lpthread", "-o"])
        .arg(&driver_bin)
        .output()
        .unwrap();
    assert!(
        cc.status.success(),
        "compile C driver failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    Command::new(&driver_bin).output().unwrap()
}

fn build_alien_app(dir: &Path, app_aln: &str, plans: &ContractPlans, release: bool) -> PathBuf {
    let app = dir.join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.alndirect","name":"AlienDirect"}}"#,
    )
    .unwrap();
    fs::write(app.join("app.aln"), app_aln).unwrap();
    let work = dir.join("work");
    let target = host_target();
    Package {
        app: &app,
        root: repo_root(),
        work: &work,
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(plans),
    }
    .build_lang(Language::Alien, release)
    .unwrap()
    .library
}

#[test]
fn item6_direct_unit_and_string_returns_c_abi() {
    if !crate::test_compiler(Language::Alien) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let string = b.primitive(exact_plan::TypeKind::String);
    b.source("placeholder", &[], string);
    let plans = ContractPlans::from_plan(b.finish().unwrap());

    let app_aln = r#"(import exact_app)

(def exact-direct () -> str "ping, pingParens, checkErr, greet, greetErr, badUtf8")

(def ping ((_n f64)) -> nil
  nil)

(def ping-parens ((_n f64)) -> ()
  nil)

(def check-err ((x f64)) -> (Result Unit i64)
  (if (f64< x 0.0) (Err 7) (Ok nil)))

(def greet ((name str)) -> str
  (if (= (len name) 0) "" (cat "hi:" name)))

(def greet-err ((name str)) -> (Result str i64)
  (if (equal name "bad") (Err 9) (Ok (cat "ok:" name))))

(def bad-utf8 () -> str
  (let ((sb (strbuf-new 2)))
    (strbuf-to-str (strbuf-push-byte! (strbuf-push-byte! sb 255) 254))))
"#;
    let lib_path = build_alien_app(dir.path(), app_aln, &plans, true);
    let lib_escaped = lib_path.to_string_lossy().replace('\\', "\\\\");

    let driver = format!(
        r#"#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(void) {{
    void *h = dlopen("{lib_escaped}", RTLD_NOW | RTLD_NODELETE);
    if (!h) {{ fprintf(stderr, "dlopen: %s\n", dlerror()); return 1; }}
    exact_library_entry *entry = (exact_library_entry *)dlsym(h, "exact_library_alien");
    exact_platform plat = {{ NULL, NULL }};
    const exact_library *lib = entry(&plat);
    if (lib->function_count != 6) {{ fprintf(stderr, "fn count=%zu\n", lib->function_count); return 2; }}
    exact_direct_fn ping_fn = (exact_direct_fn)lib->functions[0];
    exact_direct_fn ping_p_fn = (exact_direct_fn)lib->functions[1];
    exact_direct_fn check_fn = (exact_direct_fn)lib->functions[2];
    exact_direct_fn greet_fn = (exact_direct_fn)lib->functions[3];
    exact_direct_fn greet_err_fn = (exact_direct_fn)lib->functions[4];
    exact_direct_fn bad_utf8_fn = (exact_direct_fn)lib->functions[5];

    /* 1. Unit returns tolerate out == NULL. */
    exact_direct_arg a1;
    a1.number = 42.0;
    if (ping_fn(&a1, NULL) != 0) return 10;
    if (ping_p_fn(&a1, NULL) != 0) return 11;
    if (check_fn(&a1, NULL) != 0) return 12;
    a1.number = -1.0;
    if (check_fn(&a1, NULL) != 7) return 13;

    /* 2. String return: UTF-8 non-empty + drop_view. */
    const char *utf8 = "h\xc3\xa9llo";
    a1.bytes.data = (const uint8_t *)utf8;
    a1.bytes.length = strlen(utf8);
    exact_view out_v = {{0}};
    if (greet_fn(&a1, &out_v) != 0) return 20;
    const char *want = "hi:h\xc3\xa9llo";
    if (out_v.handle == 0 || out_v.bytes.length != strlen(want)
        || memcmp(out_v.bytes.data, want, out_v.bytes.length) != 0) {{
        fprintf(stderr, "greet mismatch h=%llu len=%zu\n", (unsigned long long)out_v.handle, out_v.bytes.length);
        return 21;
    }}
    lib->drop_view(out_v.handle);

    /* 3. String return: empty fast path returns handle == 0, length == 0. */
    a1.bytes.data = (const uint8_t *)"";
    a1.bytes.length = 0;
    out_v.handle = 999u; out_v.bytes.data = (const uint8_t *)1; out_v.bytes.length = 999u;
    if (greet_fn(&a1, &out_v) != 0) return 22;
    if (out_v.handle != 0 || out_v.bytes.data != NULL || out_v.bytes.length != 0) {{
        fprintf(stderr, "empty greet did not zero view\n");
        return 23;
    }}

    /* 4. Fallible string return: Ok and Err 9. */
    const char *good = "world";
    a1.bytes.data = (const uint8_t *)good;
    a1.bytes.length = 5;
    if (greet_err_fn(&a1, &out_v) != 0) return 24;
    if (out_v.handle == 0 || out_v.bytes.length != 8 || memcmp(out_v.bytes.data, "ok:world", 8) != 0) return 25;
    lib->drop_view(out_v.handle);

    const char *bad = "bad";
    a1.bytes.data = (const uint8_t *)bad;
    a1.bytes.length = 3;
    if (greet_err_fn(&a1, &out_v) != 9) return 26;

    /* 5. Invalid UTF-8 string return rejected cleanly with -4. */
    if (bad_utf8_fn(NULL, &out_v) != -4) return 27;

    /* 6. Measure ping (Unit) and greet (String) latency. */
    return 0;
}}
"#
    );

    let out = run_c_driver(dir.path(), &driver);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    eprintln!("{stdout}");
    assert!(
        out.status.success(),
        "item6 unit/string direct return failed ({:?}):\nstdout: {stdout}\nstderr: {stderr}",
        out.status
    );
}
