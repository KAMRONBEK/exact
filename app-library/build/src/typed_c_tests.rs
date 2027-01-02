//! Typed C11 end-to-end tests: generated `exact_types.h`, IBSL v1 table builder matching
//! `exact_slab::GOLDEN_ORDER_BYTES`, strict RFC 8259 JSON with RFC 6901 paths, direct functions,
//! `code.c` sibling sources/includes/archives/flags, and `exact check` type-mismatch refusals.
#![cfg(target_os = "macos")]

use crate::{c, codegen::ContractPlans, CrateType, Language, Package};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .canonicalize()
        .unwrap()
}

fn build_c_test_plans() -> ContractPlans {
    let contract_src = r#"
enum Sort = *"featured" | "price-asc"
enum Draft = Clean | Editing(text: string)
type Order = { price: number, quantity: number, active: bool, name: string }
type Total = { amount: number, orders: number }
type Item = { title: string, count: number = 1, tag: string?, sort: Sort = "featured", draft: Draft }

component App:
  resource greet = greet(name) as shape string
  resource summarize = summarize(orders, least) as shape Total
  view:
    text greet
"#;
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.contract"), contract_src).unwrap();
    // Construct a plan directly via exact_plan::builder so this crate has no cycle on `contract`.
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let num = b.primitive(exact_plan::TypeKind::Number);
    let boolean = b.primitive(exact_plan::TypeKind::Bool);
    let string = b.primitive(exact_plan::TypeKind::String);
    let opt_str = b.option(string);
    let sort = b.string_enum(&["featured".to_string(), "price-asc".to_string()]);
    let draft = b.record("Draft", &[("$", string), ("Editing__text", string)]);
    let order = b.record(
        "Order",
        &[("price", num), ("active", boolean), ("name", string)],
    );
    let orders = b.list(order);
    let total = b.record("Total", &[("amount", num), ("orders", num)]);
    let item = b.record(
        "Item",
        &[
            ("title", string),
            ("count", num),
            ("tag", opt_str),
            ("sort", sort),
            ("draft", draft),
        ],
    );
    let _items = b.list(item);
    b.source("greet", &[string], string);
    b.source("summarize", &[orders, num], total);
    let mut plans = ContractPlans::from_plan(b.finish().unwrap());
    plans.string_enums.push(crate::StringEnumDecl {
        name: "Sort".into(),
        values: vec!["featured".into(), "price-asc".into()],
        default: Some("featured".into()),
    });
    plans.string_enums.push(crate::StringEnumDecl {
        name: "Kind".into(),
        values: ["", "Opened", "Empty"].map(String::from).into(),
        default: None,
    });
    plans.tagged_enums.push(crate::TaggedEnumDecl {
        name: "Draft".into(),
        variants: vec![
            crate::TaggedVariantDecl {
                name: "Clean".into(),
                fields: vec![],
            },
            crate::TaggedVariantDecl {
                name: "Editing".into(),
                fields: vec!["text".into()],
            },
        ],
    });
    plans
}

#[cfg(target_os = "macos")]
#[test]
fn c_table_builder_matches_golden_bytes_and_json_roundtrips_with_rfc6901_paths() {
    let app = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let plans = build_c_test_plans();

    fs::write(
        app.path().join("app.contract"),
        "type Order = { price: number, active: bool, name: string }\n\
         type Total = { amount: number, orders: number }\n\
         component App:\n  view:\n    text \"ok\"\n",
    )
    .unwrap();
    fs::write(
        app.path().join("app.c"),
        r#"#include "exact_types.h"
static Total sum_orders(OrderRows orders, double least) {
    Total t = { 0.0, 0.0 };
    for (size_t i = 0; i < OrderRows_len(orders); i++) {
        OrderRow r = OrderRows_get(orders, i);
        if (OrderRow_active(r) && OrderRow_price(r) >= least) {
            t.amount += OrderRow_price(r);
            t.orders += 1.0;
        }
    }
    return t;
}
EXACT_EXPORT_DIRECT(sum_orders);
"#,
    )
    .unwrap();

    let types_h = c::c_types_source(app.path(), &plans).unwrap();
    let inc = work.path().join("inc");
    fs::create_dir_all(&inc).unwrap();
    fs::write(inc.join("exact_types.h"), &types_h).unwrap();

    let harness = work.path().join("harness.c");
    let golden_hex: String = exact_slab::GOLDEN_ORDER_BYTES
        .iter()
        .map(|b| format!("0x{b:02x},"))
        .collect();
    fs::write(
        &harness,
        format!(
            r#"#include "exact_types.h"
#include <math.h>
#include <stdio.h>

static const uint8_t GOLDEN[] = {{ {golden_hex} }};

int main(void) {{
    /* 1. Build IBSL v1 table and verify bit-for-bit parity with exact_slab::GOLDEN_ORDER_BYTES. */
    OrderBuilder b;
    OrderBuilder_init(&b, 2u);
    Order r0 = {{ 12.5, true, exact_str_lit("hi") }};
    Order r1 = {{ 4.0, false, exact_str_lit("ok") }};
    if (!OrderBuilder_push(&b, &r0) || !OrderBuilder_push(&b, &r1)) return 1;
    OrderTable tbl = OrderBuilder_finish(&b);
    if (!OrderTable_is_valid(tbl)) return 2;
    exact_bytes built = OrderTable_bytes(tbl);

    if (built.length != sizeof(GOLDEN)) {{
        fprintf(stderr, "len mismatch: got %zu expected %zu\n", built.length, sizeof(GOLDEN));
        return 3;
    }}
    if (memcmp(built.data, GOLDEN, sizeof(GOLDEN)) != 0) {{
        for (size_t i = 0; i < sizeof(GOLDEN); i++) {{
            if (built.data[i] != GOLDEN[i]) {{
                fprintf(stderr, "byte mismatch at %zu: got 0x%02x expected 0x%02x\n", i, built.data[i], GOLDEN[i]);
                return 4;
            }}
        }}
    }}

    /* 2. Reject NaN / Infinity in table builder. */
    OrderBuilder bad_b;
    OrderBuilder_init(&bad_b, 1u);
    Order nan_row = {{ NAN, true, exact_str_lit("x") }};
    if (OrderBuilder_push(&bad_b, &nan_row)) return 5;
    OrderBuilder_free(&bad_b);

    /* 3. Zero-copy read back from built table + UTF-8 round-trip. */
    OrderRows rows;
    if (!OrderTable_open(tbl, &rows)) return 6;
    if (OrderRows_len(rows) != 2u) return 7;
    if (OrderRow_price(OrderRows_get(rows, 0)) != 12.5) return 8;
    if (!exact_str_eq_cstr(OrderRow_name(OrderRows_get(rows, 1)), "ok")) return 9;
    OrderTable_release(&tbl);

    OrderBuilder u8b;
    OrderBuilder_init(&u8b, 1u);
    Order u8r = {{ 18.0, true, exact_str_lit("caf\xc3\xa9") }};
    if (!OrderBuilder_push(&u8b, &u8r)) return 20;
    OrderTable u8tbl = OrderBuilder_finish(&u8b);
    if (!OrderTable_is_valid(u8tbl)) return 21;
    OrderRows u8rows;
    if (!OrderTable_open(u8tbl, &u8rows)) return 22;
    if (!exact_str_eq_cstr(OrderRow_name(OrderRows_get(u8rows, 0)), "caf\xc3\xa9")) return 23;
    OrderTable_release(&u8tbl);

    /* 4. Strict RFC 8259 JSON round-trip + RFC 6901 error paths + surrogate pair + duplicate keys. */
    const char *good = "{{\"title\":\"a\\uD83D\\uDE00b\",\"count\":2,\"count\":7,\"extra\":[1,2,3],\"sort\":\"price-asc\",\"draft\":{{\"$\":\"Editing\",\"text\":\"hi\"}}}}";
    Item item;
    exact_json_err err;
    if (!Item_from_json((const uint8_t *)good, strlen(good), &item, &err)) {{
        fprintf(stderr, "good json failed: %s\n", err.message);
        return 10;
    }}
    if (item.count != 7.0 || item.sort != Sort_PriceAsc || item.tag.some) return 11;
    if (item.draft.tag != Draft_Editing || !exact_str_eq_cstr(item.draft.as.Editing.text, "hi")) return 12;
    if (!exact_str_eq_cstr(item.title, "a\xf0\x9f\x98\x80" "b")) return 13;

    exact_buf encoded;
    exact_buf_init(&encoded);
    if (!Item_to_json(&item, &encoded, &err)) return 14;
    Item round;
    if (!Item_from_json(encoded.data, encoded.len, &round, &err)) return 15;
    if (round.count != 7.0 || round.sort != Sort_PriceAsc) return 16;
    Item_free(&round);
    Item_free(&item);
    exact_buf_free(&encoded);

    /* 5. RFC 6901 error path inside a list of records (`at /1/title`). */
    const char *bad_list = "[{{\"title\":\"ok\",\"count\":1,\"sort\":\"featured\",\"draft\":\"Clean\"}},{{\"title\":123,\"count\":1,\"sort\":\"featured\",\"draft\":\"Clean\"}}]";
    ItemList list;
    if (ItemList_from_json((const uint8_t *)bad_list, strlen(bad_list), &list, &err)) return 17;
    if (strstr(err.message, "/1/title") == NULL) {{
        fprintf(stderr, "missing /1/title in: %s\n", err.message);
        return 18;
    }}

    /* 6. Non-finite number in JSON encoder is refused. */
    Order bad_order = {{ INFINITY, true, exact_str_lit("inf") }};
    exact_buf jbuf;
    exact_buf_init(&jbuf);
    if (Order_to_json(&bad_order, &jbuf, &err)) return 19;
    exact_buf_free(&jbuf);

    printf("C_SLAB_JSON_OK\n");
    return 0;
}}
"#
        ),
    )
    .unwrap();

    let bin = work.path().join("harness");
    let status = Command::new("xcrun")
        .args([
            "clang", "-std=c11", "-Wall", "-Wextra", "-Werror", "-O2", "-I",
        ])
        .arg(&inc)
        .arg("-I")
        .arg(root().join("app-library/abi/include"))
        .arg("-I")
        .arg(root().join("app-library/c"))
        .arg(&harness)
        .arg("-o")
        .arg(&bin)
        .output()
        .unwrap();
    assert!(
        status.status.success(),
        "compile harness failed:\n{}",
        String::from_utf8_lossy(&status.stderr)
    );
    let out = Command::new(&bin).output().unwrap();
    assert!(
        out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "C_SLAB_JSON_OK",
        "harness failed: status={:?} stdout={} stderr={}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[cfg(target_os = "macos")]
#[test]
fn c_check_catches_signature_errors_and_code_c_compiles_siblings_archives_and_flags() {
    let app = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let plans = build_c_test_plans();
    let target = crate::host_target();
    let root_dir = root();

    fs::write(
        app.path().join("app.contract"),
        "type Order = { price: number, quantity: number, active: bool, name: string }\n\
         type Total = { amount: number, orders: number }\n\
         component App:\n  resource g = greet(\"x\") as shape string\n  view:\n    text g\n",
    )
    .unwrap();

    // Build a small sibling static archive `vendor/libscale.a` + include dir `inc/helper.h` +
    // sibling source `extra.c` + compiler flag `-DBONUS=5`.
    fs::create_dir_all(app.path().join("inc")).unwrap();
    fs::create_dir_all(app.path().join("vendor")).unwrap();
    fs::write(
        app.path().join("inc/helper.h"),
        "double helper_add(double x);\ndouble vendor_scale(double x);\n",
    )
    .unwrap();
    fs::write(
        app.path().join("extra.c"),
        "#include \"helper.h\"\ndouble helper_add(double x) { return x + (double)BONUS; }\n",
    )
    .unwrap();
    let vendor_c = work.path().join("vendor_scale.c");
    let vendor_o = work.path().join("vendor_scale.o");
    let vendor_a = app.path().join("vendor/libscale.a");
    fs::write(
        &vendor_c,
        "double vendor_scale(double x) { return x * 3.0; }\n",
    )
    .unwrap();
    assert!(Command::new("xcrun")
        .args(["clang", "-std=c11", "-c"])
        .arg(&vendor_c)
        .arg("-o")
        .arg(&vendor_o)
        .status()
        .unwrap()
        .success());
    assert!(Command::new("xcrun")
        .args(["ar", "rcs"])
        .arg(&vendor_a)
        .arg(&vendor_o)
        .status()
        .unwrap()
        .success());

    fs::write(
        app.path().join("app.json"),
        r#"{
  "app": { "id": "dev.exact.cconfig", "name": "CConfig" },
  "code": {
    "c": {
      "sources": ["extra.c"],
      "includes": ["inc"],
      "flags": ["-DBONUS=5"],
      "macos": { "libraries": ["vendor/libscale.a"] }
    }
  }
}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.c"),
        r#"#include "exact_types.h"
#include "helper.h"

typedef struct { int unused; } App;

static void greet(App *app, exact_call *call, exact_str name) {
    (void)app;
    exact_answer_greet(call, name);
}

static double calc(double n) {
    return vendor_scale(helper_add(n));
}

EXACT_EXPORT(App, greet);
EXACT_EXPORT_DIRECT(calc);
"#,
    )
    .unwrap();

    let pkg = Package {
        app: app.path(),
        root: &root_dir,
        work: work.path(),
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    };
    pkg.check_all(false)
        .expect("valid app.c with code.c config must pass check_all");
    let built = pkg
        .build_lang(Language::C, false)
        .expect("app.c with sibling source, include, archive, and flag must build");
    assert!(built.library.is_file());
    let extra_canon = app.path().join("extra.c").canonicalize().unwrap();
    assert!(
        built.files.contains(&extra_canon),
        "sibling source extra.c must be watched: {:?}",
        built.files
    );

    // Wrong parameter type on source handler must be caught by `check_all` (`clang -fsyntax-only`).
    fs::write(
        app.path().join("app.c"),
        r#"#include "exact_types.h"
typedef struct { int unused; } App;
static void greet(App *app, exact_call *call, double wrong_type) {
    (void)app; (void)wrong_type;
    exact_answer_greet(call, exact_str_lit("no"));
}
EXACT_EXPORT(App, greet);
"#,
    )
    .unwrap();
    let bad_err = pkg
        .check_all(false)
        .expect_err("wrong parameter type in app.c must fail check_all");
    assert!(bad_err.contains("app.c:"), "{bad_err}");
}

#[test]
fn static_provider_entries_are_distinct_from_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let module = app.join("modules/second");
    fs::create_dir_all(&module).unwrap();
    fs::write(app.join("app.json"), r#"{"packages":["local/second"]}"#).unwrap();
    fs::write(
        module.join("module.contract"),
        "module:\n  read wave(key: string) -> string\n",
    )
    .unwrap();
    let code = include_str!("../../suite/resource/app.c");
    fs::write(app.join("app.c"), code).unwrap();
    fs::write(module.join("app.c"), code.replace("greet", "wave")).unwrap();
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let string = b.primitive(exact_plan::TypeKind::String);
    for name in ["greet", "wave"] {
        b.source(name, &[string], string);
    }
    let plans = ContractPlans::from_plan(b.finish().unwrap());
    let package = Package {
        app,
        root: &root(),
        work: &app.join("work"),
        target: &crate::host_target(),
        crate_type: CrateType::StaticLib,
        env: &[],
        plans: Some(&plans),
    };
    let archives = package.build_all(false).unwrap();
    assert_eq!(archives.len(), 2);
    for ((_, built), name) in archives
        .iter()
        .zip(["_exact_library_c", "_exact_library_c_1"])
    {
        let output = Command::new("nm")
            .args(["-gUj"])
            .arg(&built.library)
            .output()
            .unwrap();
        assert!(output.status.success());
        let symbols = String::from_utf8(output.stdout).unwrap();
        assert!(
            symbols.lines().any(|line| line == name),
            "missing {name} in {symbols}"
        );
    }
}
