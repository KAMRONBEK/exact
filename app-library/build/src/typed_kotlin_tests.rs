//! End-to-end verification of the Kotlin template (`codegen_kotlin.rs`), `exact.app` SDK, IBSL v1
//! table builder bit-exactness (`GOLDEN_ORDER_BYTES`), strict RFC 8259 JSON with RFC 6901 error
//! paths, tagged enums, direct functions (JNI with zero-copy passback + Wasm), hostless JVM
//! `Cdylib` loading, and `check_kotlin` (LLP 1279 D1, D4, D6).

use crate::{codegen::ContractPlans, host_target, CrateType, Language, Package};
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

fn build_kotlin_test_plans() -> ContractPlans {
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
    let orders_list = b.list(order);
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
    let priority_field = exact_plan::FieldsId(b.plan().type_(note).fields.start + 2);
    b.field_default(priority_field, exact_plan::TypeKind::String, "normal");
    let notes_list = b.list(note);
    let draft = b.record("Draft", &[("$", string), ("Editing__text", string)]);
    b.source("notes", &[], notes_list);
    b.source("filterOrders", &[orders_list, num], orders_list);
    b.source("roundtripDraft", &[draft], draft);
    // The parameters of routes without a parameter.
    let params = b.record("Params", &[]);
    b.source("roundtripParams", &[params], params);
    b.source("crash", &[], string);
    let _ = total;
    let mut plans = ContractPlans::from_plan(b.finish().unwrap());
    plans.string_enums.push(crate::StringEnumDecl {
        name: "Priority".into(),
        values: vec!["normal".into(), "urgent".into()],
        default: Some("normal".into()),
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

const TEST_CONTRACT: &str = r#"enum Priority = *"normal" | "urgent"
enum Draft = Clean | Editing(text: string)
type Order = { price: number, active: bool, name: string }
type Note = { id: string, title: string, priority: Priority = "normal", tag: string? }
type Total = { amount: number, count: number }

component App:
  resource notes = notes() as shape Note[] else empty()
  resource crash = crash() as shape string else empty()
  view:
    text `${crash}`
"#;

const TEST_APP_KT: &str = r#"import exact.app.*
import exact.types.*

class TestApp {
    fun notes(): Table<Note> {
        val b = TableBuilder(Note, 2)
        b.push(Note(id = "1", title = "Alpha", priority = Priority.URGENT, tag = "t"))
        return b.finish()
    }

    fun filterOrders(orders: Table<Order>, minPrice: Double): Table<Order> {
        val b = TableBuilder(Order)
        for (row in orders) {
            if (row.active && row.price >= minPrice) {
                b.push(row.toOwned())
            }
        }
        return b.finish()
    }

    fun roundtripDraft(d: Draft): Draft = d

    fun roundtripParams(p: Params): Params = p

    fun crash(): String {
        throw RuntimeException("asked for")
    }
}

fun sumOrders(rows: Rows<Order>, minPrice: Double): Total {
    var amount = 0.0
    var count = 0.0
    for (row in rows) {
        if (row.active && row.price >= minPrice) {
            amount += row.price
            count += 1.0
        }
    }
    return Total(amount = amount, count = count)
}

fun echoOrders(orders: Table<Order>): Table<Order> = orders

fun checkCode(x: Double): Double {
    if (x < 0.0) throw DirectError(42)
    if (x == 0.0) throw IllegalStateException("zero")
    return x * 2.0
}

val exactApp = exactExport(
    ::TestApp,
    "notes",
    "filterOrders",
    "roundtripDraft",
    "roundtripParams",
    "crash",
    direct = listOf("sumOrders", "echoOrders", "checkCode"),
)
"#;

#[test]
fn kotlin_table_builder_matches_golden_bytes_json_paths_and_direct_entry() {
    if !crate::test_compiler(Language::Kotlin) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.kttest","name":"KtTest"}}"#,
    )
    .unwrap();
    fs::write(app.join("app.contract"), TEST_CONTRACT).unwrap();
    fs::write(app.join("app.kt"), TEST_APP_KT).unwrap();

    let plans = build_kotlin_test_plans();
    let root = repo_root();
    let target = host_target();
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
    .build_lang(Language::Kotlin, false)
    .unwrap();
    assert!(built.library.is_file());

    // 1. Run a Kotlin JVM driver verifying IBSL v1 golden bytes, TableEditor, NaN rejection,
    //    JSON round-trip with defaults + surrogate pairs + RFC 6901 error paths + Draft enum.
    let tools = crate::kotlin::find_kotlin_tools().unwrap();
    let golden_bytes: String = GOLDEN_ORDER_BYTES
        .iter()
        .map(|b| format!("({}).toByte()", *b as i8))
        .collect::<Vec<_>>()
        .join(", ");
    let kt_driver = dir.path().join("KtDriver.kt");
    fs::write(
        &kt_driver,
        format!(
            r#"import exact.app.*
import exact.types.*

fun fail(msg: String, code: Int): Nothing {{
    System.err.println("FAIL: $msg")
    kotlin.system.exitProcess(code)
}}

fun main() {{
    val golden = byteArrayOf({golden_bytes})
    val b = TableBuilder(Order, 2)
    b.push(Order(price = 12.5, active = true, name = "hi"))
    b.push(Order(price = 4.0, active = false, name = "ok"))
    val table = b.finish()
    val bytes = table.copyBytes()
    if (!bytes.contentEquals(golden)) fail("golden mismatch len=${{bytes.size}} want=${{golden.size}}", 1)

    // NaN rejected.
    val bad = TableBuilder(Order)
    var nanRejected = false
    try {{
        bad.push(Order(price = Double.NaN, active = true, name = "x"))
    }} catch (_: ExactError) {{
        nanRejected = true
    }}
    if (!nanRejected) fail("NaN accepted", 2)

    // Zero-copy List<T> / RandomAccess ergonomics on both Table<T> and Rows<T>.
    val rows = table.rows()
    if (table !is List<Order> || table !is RandomAccess) fail("Table is not RandomAccess List", 3)
    if (rows !is List<Order> || rows !is RandomAccess) fail("Rows is not RandomAccess List", 3)
    if (rows.size != 2 || rows[0].price != 12.5 || !rows[0].active || rows[0].name != "hi") fail("row0", 3)
    if (rows[1].price != 4.0 || rows[1].active || rows[1].name != "ok") fail("row1", 4)
    val (p0, a0, n0) = table[0]
    if (p0 != 12.5 || !a0 || n0 != "hi") fail("destructuring", 4)
    if (table[0] != Order(price = 12.5, active = true, name = "hi")) fail("equals owned", 4)
    if (table[0].hashCode() != Order(price = 12.5, active = true, name = "hi").hashCode()) fail("hashCode", 4)
    if (table[0].copy(price = 99.0).price != 99.0) fail("copy", 4)
    val multi = Table.fromList(Order, listOf(
        Order(price = 20.0, active = true, name = "zeta"),
        Order(price = 3.0, active = false, name = "skip"),
        Order(price = 10.0, active = true, name = "caf\u00e9"),
    ))
    val filtered = multi.filter {{ it.active && it.price > 5.0 }}.sortedBy {{ it.name }}
    if (filtered.size != 2 || filtered[0].name != "caf\u00e9" || filtered[1].name != "zeta") fail("filter/sortedBy", 4)
    // Slab-to-slab Table.fromList without decoding strings (untouched strings copied raw).
    val rebuilt = Table.fromList(Order, multi.filter {{ it.price >= 10.0 }})
    if (rebuilt.size != 2 || rebuilt[0].name != "zeta" || rebuilt[1].name != "caf\u00e9") fail("slab-to-slab", 4)
    val ed = table.edit()
    ed.set(1, Order(price = 9.0, active = true, name = "more"))
    val edited = ed.finish()
    if (edited.size != 2 || edited[1].name != "more" || edited[1].price != 9.0) fail("edited", 5)
    if (table[1].name != "ok") fail("original mutated", 6)

    // Strict RFC 8259 JSON: defaults, surrogate pair, unknown field skip, RFC 6901 `/1/title`, Draft.
    val jsonIn = "[{{\"id\":\"1\",\"title\":\"a\\uD83D\\uDE00b\",\"extra\":99}},{{\"id\":\"2\",\"title\":\"ok\",\"priority\":\"urgent\",\"tag\":\"v\"}}]"
    val notes = decodeJson(Note.listCodec, jsonIn)
    if (notes.size != 2 || notes[0].priority != Priority.NORMAL || notes[0].tag != null) fail("notes[0]", 7)
    if (notes[0].title != "a\uD83D\uDE00b") fail("surrogate: ${{notes[0].title}}", 8)
    if (notes[1].priority != Priority.URGENT || notes[1].tag != "v") fail("notes[1]", 9)
    val reDec = decodeJson(Note.listCodec, encodeJson(Note.listCodec, notes))
    if (reDec != notes) fail("roundtrip mismatch", 10)

    var gotPathErr = false
    try {{
        decodeJson(Note.listCodec, "[{{\"id\":\"1\",\"title\":\"ok\"}},{{\"id\":\"2\",\"title\":123}}]")
    }} catch (e: ExactError) {{
        if (e.code == "E_JSON" && e.message.contains("/1/title")) gotPathErr = true
    }}
    if (!gotPathErr) fail("missing /1/title error", 11)

    var infRejected = false
    try {{
        encodeJson(Order, Order(price = Double.POSITIVE_INFINITY, active = true, name = "x"))
    }} catch (_: ExactError) {{
        infRejected = true
    }}
    if (!infRejected) fail("infinity encoded", 12)

    val clean = decodeJson(Draft, "\"Clean\"")
    val editing = decodeJson(Draft, "{{\"text\":\"hi\",\"$\":\"Editing\"}}")
    if (clean != Draft.Clean || editing != Draft.Editing("hi")) fail("Draft decode", 13)
    if (decodeJson(Draft, encodeJson(Draft, editing)) != editing) fail("Draft roundtrip", 14)
    if (decodeJson(Params, encodeJson(Params, Params())) != Params()) fail("Params roundtrip", 15)
    if (Params.fromExactValue(Params.toExactValue(Params())) != Params()) fail("Params value", 16)

    println("KT_JVM_DRIVER_OK")
}}
"#
        ),
    )
    .unwrap();

    let sep = if cfg!(windows) { ";" } else { ":" };
    let sdk_jar = work.join("kotlin/exact-app.jar");
    let types_jar = work.join("kotlin/exact-types.jar");
    let driver_jar = dir.path().join("kt-driver.jar");
    let cp = format!(
        "{}{sep}{}{sep}{}",
        sdk_jar.display(),
        types_jar.display(),
        tools.stdlib_jar.display()
    );
    let mut kc = Command::new(&tools.java);
    kc.args(["-cp"])
        .arg(&tools.compiler_jar)
        .args([
            "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler",
            "-no-stdlib",
            "-no-reflect",
            "-jvm-target",
            "17",
            "-cp",
            &cp,
            "-d",
        ])
        .arg(&driver_jar)
        .arg(&kt_driver);
    crate::run(kc, "compile KtDriver.kt").unwrap();
    let run_cp = format!("{}{sep}{cp}", driver_jar.display());
    let run_out = Command::new(&tools.java)
        .args(["-cp", &run_cp, "KtDriverKt"])
        .output()
        .unwrap();
    assert!(
        run_out.status.success()
            && String::from_utf8_lossy(&run_out.stdout).trim() == "KT_JVM_DRIVER_OK",
        "KtDriver failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run_out.stdout),
        String::from_utf8_lossy(&run_out.stderr)
    );

    // 2. dlopen the hostless `Cdylib` directly in C (passing NULL platform, proving hostless
    //    `exact_library_kotlin` self-bootstraps HotSpot + URLClassLoader!) and exercise:
    //    - `sumOrders(GOLDEN, 5.0)` -> Total(12.5, 1.0)
    //    - `echoOrders` zero-copy passback reusing the exact same handle & data address + `drop_view`
    //    - `checkCode`: DirectError(42) -> 42, uncaught IllegalStateException -> -2
    //    - Session turns: `notes()` -> `EXACT_ANSWER_VIEW`, `crash()` -> turn failure code 1.
    let expected_hex: String = GOLDEN_ORDER_BYTES
        .iter()
        .map(|b| format!("0x{b:02x}"))
        .collect::<Vec<_>>()
        .join(", ");
    let lib_path = built.library.to_string_lossy().replace('\\', "\\\\");
    let c_driver = dir.path().join("c_driver.c");
    fs::write(
        &c_driver,
        format!(
            r#"#include "exact_library.h"
#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

static const uint8_t GOLDEN[] = {{ {expected_hex} }};
static void noop_wake(void *ctx, uint64_t opening) {{ (void)ctx; (void)opening; }}

int main(void) {{
    void *h = dlopen("{lib_path}", RTLD_NOW);
    if (!h) {{ printf("dlopen failed: %s\n", dlerror()); return 1; }}
    exact_library_entry *entry = (exact_library_entry *)dlsym(h, "exact_library_kotlin");
    if (!entry) {{ puts("dlsym failed"); return 2; }}
    exact_platform plat = {{ NULL, NULL }};
    const exact_library *lib = entry(&plat);
    if (!lib || lib->function_count != 3u || !lib->drop_view) {{ puts("bad lib"); return 3; }}

    exact_direct_fn sum_fn = (exact_direct_fn)lib->functions[0];
    exact_direct_arg sum_args[2];
    sum_args[0].view = (exact_view){{ 0u, {{ GOLDEN, sizeof(GOLDEN) }} }};
    sum_args[1].number = 5.0;
    uint8_t total_out[16] = {{0}};
    if (sum_fn(sum_args, total_out) != 0) {{ puts("sumOrders failed"); return 4; }}
    double amount = 0.0, count = 0.0;
    memcpy(&amount, total_out, 8);
    memcpy(&count, total_out + 8, 8);
    if (amount != 12.5 || count != 1.0) {{ printf("sumOrders %f %f\n", amount, count); return 5; }}

    exact_direct_fn echo_fn = (exact_direct_fn)lib->functions[1];
    exact_direct_arg in1;
    in1.view = (exact_view){{ 0u, {{ GOLDEN, sizeof(GOLDEN) }} }};
    exact_view echoed1 = {{0}};
    if (echo_fn(&in1, &echoed1) != 0 || echoed1.handle == 0 || echoed1.bytes.length != sizeof(GOLDEN)) {{
        puts("echo1 failed"); return 6;
    }}
    exact_direct_arg in2;
    in2.view = echoed1;
    exact_view echoed2 = {{0}};
    if (echo_fn(&in2, &echoed2) != 0 || echoed2.handle != echoed1.handle || echoed2.bytes.data != echoed1.bytes.data) {{
        puts("echo2 did not reuse handle/data with zero copy"); return 7;
    }}
    lib->drop_view(echoed1.handle);
    lib->drop_view(echoed2.handle);

    exact_direct_fn check_fn = (exact_direct_fn)lib->functions[2];
    exact_direct_arg a_ok; a_ok.number = 3.0;
    double out_v = 0.0;
    if (check_fn(&a_ok, &out_v) != 0 || out_v != 6.0) {{ puts("checkCode ok"); return 8; }}
    exact_direct_arg a_42; a_42.number = -1.0;
    if (check_fn(&a_42, &out_v) != 42) {{ puts("checkCode 42"); return 9; }}
    exact_direct_arg a_err; a_err.number = 0.0;
    if (check_fn(&a_err, &out_v) != -2) {{ puts("checkCode generic"); return 10; }}

    exact_host host = {{ 1u, NULL, noop_wake }};
    void *inst = lib->open(&host);
    if (!inst) {{ puts("open failed"); return 11; }}

    exact_buf open_ev; exact_buf_init(&open_ev);
    exact_val_w_list(&open_ev, 1u);
    exact_val_w_list(&open_ev, 2u);
    exact_val_w_f64(&open_ev, (double)EXACT_OPENED);
    exact_val_w_bool(&open_ev, false);
    exact_batch ev1 = {{ {{ open_ev.data, open_ev.len }}, NULL, 0u }};
    exact_batch w1 = {{0}};
    if (lib->turn(inst, &ev1, &w1) != 0) {{ puts("open turn"); return 12; }}
    lib->release(inst);
    exact_buf_free(&open_ev);

    exact_buf notes_ev; exact_buf_init(&notes_ev);
    exact_val_w_list(&notes_ev, 1u);
    exact_val_w_list(&notes_ev, 5u);
    exact_val_w_f64(&notes_ev, (double)EXACT_CALL);
    exact_val_w_f64(&notes_ev, 1.0);
    exact_val_w_str(&notes_ev, exact_str_lit("notes"));
    exact_val_w_list(&notes_ev, 0u);
    exact_val_w_list(&notes_ev, 0u);
    exact_batch ev2 = {{ {{ notes_ev.data, notes_ev.len }}, NULL, 0u }};
    exact_batch w2 = {{0}};
    if (lib->turn(inst, &ev2, &w2) != 0 || w2.view_count != 1u || w2.views[0].handle == 0) {{
        puts("notes turn failed"); return 13;
    }}
    lib->drop_view(w2.views[0].handle);
    lib->release(inst);
    exact_buf_free(&notes_ev);

    exact_buf crash_ev; exact_buf_init(&crash_ev);
    exact_val_w_list(&crash_ev, 1u);
    exact_val_w_list(&crash_ev, 5u);
    exact_val_w_f64(&crash_ev, (double)EXACT_CALL);
    exact_val_w_f64(&crash_ev, 2.0);
    exact_val_w_str(&crash_ev, exact_str_lit("crash"));
    exact_val_w_list(&crash_ev, 0u);
    exact_val_w_list(&crash_ev, 0u);
    exact_batch ev3 = {{ {{ crash_ev.data, crash_ev.len }}, NULL, 0u }};
    exact_batch w3 = {{0}};
    if (lib->turn(inst, &ev3, &w3) == 0) {{ puts("crash returned 0"); return 14; }}
    exact_buf_free(&crash_ev);

    lib->close(inst);
    printf("KT_HOSTLESS_DRIVER_OK\n");
    return 0;
}}
"#
        ),
    )
    .unwrap();

    let c_bin = dir.path().join("c_driver");
    let cc_out = Command::new("clang")
        .args(["-std=c11", "-I"])
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg(&c_driver)
        .arg("-o")
        .arg(&c_bin)
        .output()
        .unwrap();
    assert!(
        cc_out.status.success(),
        "C driver compile failed:\n{}",
        String::from_utf8_lossy(&cc_out.stderr)
    );
    let c_run = Command::new(&c_bin).output().unwrap();
    assert!(
        c_run.status.success()
            && String::from_utf8_lossy(&c_run.stdout).trim() == "KT_HOSTLESS_DRIVER_OK",
        "C hostless driver failed ({:?}):\nstdout: {}\nstderr: {}",
        c_run.status.code(),
        String::from_utf8_lossy(&c_run.stdout),
        String::from_utf8_lossy(&c_run.stderr)
    );
}

#[test]
fn kotlin_check_catches_signature_errors_and_builds_wasm_direct() {
    if !crate::test_compiler(Language::Kotlin) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.ktcheck","name":"KtCheck"}}"#,
    )
    .unwrap();
    fs::write(app.join("app.contract"), TEST_CONTRACT).unwrap();
    fs::write(app.join("app.kt"), TEST_APP_KT).unwrap();

    let plans = build_kotlin_test_plans();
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
    pkg.check_all(false)
        .expect("valid app.kt must pass check_all");

    // Also compile typed + direct app.kt to Kotlin/Wasm when kotlinc-js is present.
    if crate::check_kotlin_wasm_tools().is_ok() {
        let wasm_pkg = Package {
            app: &app,
            root: repo_root(),
            work: &work,
            target: "wasm32-unknown-unknown",
            crate_type: CrateType::Cdylib,
            env: &[],
            plans: Some(&plans),
        };
        let wasm = wasm_pkg.build_lang(Language::Kotlin, false).unwrap();
        assert!(fs::read(&wasm.library).unwrap().starts_with(b"\0asm"));
    }

    // Wrong return type (`String` instead of `Table<Note>`) must fail `check_all`.
    fs::write(
        app.join("app.kt"),
        TEST_APP_KT
            .replace("fun notes(): Table<Note>", "fun notes(): String")
            .replace("return b.finish()", "return \"wrong\""),
    )
    .unwrap();
    let err = pkg
        .check_all(false)
        .expect_err("wrong return type in app.kt must fail check_all");
    assert!(err.contains("check app.kt:"), "{err}");
}

#[test]
fn kotlin_rows_outliving_table_direct_escape_owned_direct_and_reachability_fences() {
    if !crate::test_compiler(Language::Kotlin) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.ktlife","name":"KtLife"}}"#,
    )
    .unwrap();
    let contract = r#"type Order = { price: number, active: bool, name: string }

component App:
  resource stash = stashTableRows(empty()) as shape string else empty()
  resource gc = triggerGc() as shape string else empty()
  resource read = readStashedTableRows() as shape string else empty()
  resource closeCheck = closeTableInvalidatesRows(empty()) as shape string else empty()
  view:
    text `${read}`
"#;
    fs::write(app.join("app.contract"), contract).unwrap();

    let app_kt = r#"import exact.app.*
import exact.types.*

private var leakedDirectRows: Rows<Order>? = null
private var leakedDirectRow: Order? = null
private var leakedDirectIter: Iterator<Order>? = null
private var stashedOwnedTable: Table<Order>? = null

class LifeApp {
    private var keptRows: Rows<Order>? = null
    private var keptRow: Order? = null

    fun stashTableRows(orders: Table<Order>): String {
        // Drop `orders`; keep only `rows()` and a row from it.
        val r = orders.rows()
        keptRows = r
        keptRow = r[0]
        return "stashed"
    }

    fun triggerGc(): String {
        for (i in 0 until 6) {
            System.gc()
            val waste = ByteArray(1 shl 18)
            if (waste.isEmpty()) break
            Thread.sleep(15)
        }
        System.gc()
        return "gc"
    }

    fun readStashedTableRows(): String {
        val r = keptRows ?: return "missing-rows"
        val row = keptRow ?: return "missing-row"
        return "${r[0].name}:${row.name}:${row.price}"
    }

    fun closeTableInvalidatesRows(orders: Table<Order>): String {
        val r = orders.rows()
        val row = r[0]
        orders.close()
        var thrown = 0
        try { r[0] } catch (_: IllegalStateException) { thrown++ }
        try { row.price } catch (_: IllegalStateException) { thrown++ }
        return "thrown=$thrown"
    }
}

fun stashDirect(rows: Rows<Order>): Double {
    leakedDirectRows = rows
    leakedDirectRow = rows[0]
    leakedDirectIter = rows.iterator()
    return rows.size.toDouble()
}

fun probeLeakedDirect(): Double {
    val rows = leakedDirectRows ?: return -1.0
    val row = leakedDirectRow ?: return -2.0
    val iter = leakedDirectIter ?: return -3.0
    var caught = 0
    fun expectInvalid(block: () -> Any?) {
        try {
            block()
        } catch (e: IllegalStateException) {
            if (e.message?.contains("direct call") == true) caught++
        }
    }
    expectInvalid { rows[0] }
    expectInvalid { rows.toList() }
    expectInvalid { rows.iterator().next() }
    expectInvalid { iter.next() }
    expectInvalid { row.price }
    expectInvalid { row.name }
    expectInvalid { row.toOwned() }
    return caught.toDouble()
}

fun echoOwned(orders: Table<Order>): Table<Order> = orders

fun stashOwnedDirect(orders: Table<Order>): Double {
    stashedOwnedTable = orders
    return orders.size.toDouble()
}

fun readStashedOwnedDirect(): Double {
    val t = stashedOwnedTable ?: return -1.0
    val r = t.rows()
    val ok = r[0].name == "hi" && r[1].name == "ok"
    return if (ok) r[0].price + r[1].price else -2.0
}

val exactApp = exactExport(
    ::LifeApp,
    "stashTableRows",
    "triggerGc",
    "readStashedTableRows",
    "closeTableInvalidatesRows",
    direct = listOf("stashDirect", "probeLeakedDirect", "echoOwned", "stashOwnedDirect", "readStashedOwnedDirect"),
)
"#;
    fs::write(app.join("app.kt"), app_kt).unwrap();

    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let num = b.primitive(exact_plan::TypeKind::Number);
    let boolean = b.primitive(exact_plan::TypeKind::Bool);
    let string = b.primitive(exact_plan::TypeKind::String);
    let order = b.record(
        "Order",
        &[("price", num), ("active", boolean), ("name", string)],
    );
    let orders_list = b.list(order);
    b.source("stashTableRows", &[orders_list], string);
    b.source("triggerGc", &[], string);
    b.source("readStashedTableRows", &[], string);
    b.source("closeTableInvalidatesRows", &[orders_list], string);
    let plans = ContractPlans::from_plan(b.finish().unwrap());

    let root = repo_root();
    let target = host_target();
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
    .build_lang(Language::Kotlin, false)
    .unwrap();

    // Items 1 & 2: Drive the compiled hostless Cdylib from C.
    let expected_hex: String = GOLDEN_ORDER_BYTES
        .iter()
        .map(|b| format!("0x{b:02x}"))
        .collect::<Vec<_>>()
        .join(", ");
    let lib_path = built.library.to_string_lossy().replace('\\', "\\\\");
    let c_driver = dir.path().join("kt_life_driver.c");
    fs::write(
        &c_driver,
        format!(
            r#"#include "exact_library.h"
#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static const uint8_t GOLDEN[] = {{ {expected_hex} }};
static void noop_wake(void *ctx, uint64_t opening) {{ (void)ctx; (void)opening; }}

static bool batch_has_control(const exact_batch *b, uint32_t kind, uint64_t handle) {{
    if (!b->records.data || b->records.length == 0) return false;
    exact_val_r r = {{ b->records.data, b->records.length, 0 }};
    uint32_t n = 0;
    if (!exact_val_r_list(&r, &n)) return false;
    for (uint32_t i = 0; i < n; i++) {{
        uint32_t rn = 0;
        double rk = 0.0, rh = 0.0;
        if (!exact_val_r_list(&r, &rn)) return false;
        if (rn >= 2 && exact_val_r_f64(&r, &rk) && exact_val_r_f64(&r, &rh)) {{
            if ((uint32_t)rk == kind && (uint64_t)rh == handle) return true;
            for (uint32_t j = 2; j < rn; j++) if (!exact_val_r_skip(&r)) return false;
        }} else {{
            for (uint32_t j = 0; j < rn; j++) if (!exact_val_r_skip(&r)) return false;
        }}
    }}
    return false;
}}

static bool batch_answer_text(const exact_batch *b, char *out, size_t cap) {{
    if (!b->records.data || b->records.length == 0) return false;
    exact_val_r r = {{ b->records.data, b->records.length, 0 }};
    uint32_t n = 0;
    if (!exact_val_r_list(&r, &n)) return false;
    for (uint32_t i = 0; i < n; i++) {{
        uint32_t rn = 0;
        double rk = 0.0;
        if (!exact_val_r_list(&r, &rn)) return false;
        if (rn == 3 && exact_val_r_f64(&r, &rk) && (uint32_t)rk == EXACT_ANSWER) {{
            double cid = 0.0;
            exact_str s = {{0}};
            if (exact_val_r_f64(&r, &cid) && exact_val_r_str(&r, &s) && s.len < cap) {{
                memcpy(out, s.data, s.len);
                out[s.len] = '\0';
                return true;
            }}
            return false;
        }} else {{
            for (uint32_t j = 1; j < rn; j++) if (!exact_val_r_skip(&r)) return false;
        }}
    }}
    return false;
}}

int main(void) {{
    void *h = dlopen("{lib_path}", RTLD_NOW);
    if (!h) {{ printf("dlopen failed: %s\n", dlerror()); return 1; }}
    exact_library_entry *entry = (exact_library_entry *)dlsym(h, "exact_library_kotlin");
    if (!entry) {{ puts("dlsym failed"); return 2; }}
    exact_platform plat = {{ NULL, NULL }};
    const exact_library *lib = entry(&plat);
    if (!lib || lib->function_count != 5u) {{ puts("bad lib"); return 3; }}

    /* Item 2: Direct-call `Rows` and its row/iterator must throw after `stashDirect` returns. */
    exact_direct_fn stash_direct = (exact_direct_fn)lib->functions[0];
    exact_direct_fn probe_direct = (exact_direct_fn)lib->functions[1];
    exact_direct_fn echo_owned = (exact_direct_fn)lib->functions[2];
    exact_direct_fn stash_owned = (exact_direct_fn)lib->functions[3];
    exact_direct_fn read_owned = (exact_direct_fn)lib->functions[4];

    uint8_t *tmp = (uint8_t *)malloc(sizeof(GOLDEN));
    memcpy(tmp, GOLDEN, sizeof(GOLDEN));
    exact_direct_arg darg;
    darg.view = (exact_view){{ 0u, {{ tmp, sizeof(GOLDEN) }} }};
    double cnt = 0.0;
    if (stash_direct(&darg, &cnt) != 0 || cnt != 2.0) {{ puts("stashDirect failed"); return 4; }}
    memset(tmp, 0xDE, sizeof(GOLDEN));
    free(tmp);

    double caught = 0.0;
    if (probe_direct(NULL, &caught) != 0 || caught != 7.0) {{
        printf("probeLeakedDirect failed: caught=%.0f (expected 7)\n", caught);
        return 5;
    }}

    /* Owned `Table<Order>` from `fromDirect` with native handle survives caller `drop_view`. */
    exact_direct_arg ein;
    ein.view = (exact_view){{ 0u, {{ GOLDEN, sizeof(GOLDEN) }} }};
    exact_view native_view = {{0}};
    if (echo_owned(&ein, &native_view) != 0 || native_view.handle == 0) {{ puts("echoOwned failed"); return 6; }}
    exact_direct_arg sin;
    sin.view = native_view;
    double scnt = 0.0;
    if (stash_owned(&sin, &scnt) != 0 || scnt != 2.0) {{ puts("stashOwnedDirect failed"); return 7; }}
    lib->drop_view(native_view.handle);
    double sum_owned = 0.0;
    if (read_owned(NULL, &sum_owned) != 0 || sum_owned != 16.5) {{
        printf("readStashedOwnedDirect failed: %.2f\n", sum_owned);
        return 8;
    }}

    /* Item 1: `Table.rows()` and `table.rows()[0]` keep `PlatformAutoHold` alive across GC. */
    exact_host host = {{ 1u, NULL, noop_wake }};
    void *inst = lib->open(&host);
    if (!inst) {{ puts("open failed"); return 9; }}

    exact_buf open_ev; exact_buf_init(&open_ev);
    exact_val_w_list(&open_ev, 1u);
    exact_val_w_list(&open_ev, 2u);
    exact_val_w_f64(&open_ev, (double)EXACT_OPENED);
    exact_val_w_bool(&open_ev, false);
    exact_batch ev0 = {{ {{ open_ev.data, open_ev.len }}, NULL, 0u }};
    exact_batch w0 = {{0}};
    if (lib->turn(inst, &ev0, &w0) != 0) {{ puts("open turn"); return 10; }}
    lib->release(inst);
    exact_buf_free(&open_ev);

    uint8_t *held_buf = (uint8_t *)malloc(sizeof(GOLDEN));
    memcpy(held_buf, GOLDEN, sizeof(GOLDEN));
    exact_view held_view = {{ 888u, {{ held_buf, sizeof(GOLDEN) }} }};
    exact_buf ev1_b; exact_buf_init(&ev1_b);
    exact_val_w_list(&ev1_b, 1u);
    exact_val_w_list(&ev1_b, 5u);
    exact_val_w_f64(&ev1_b, (double)EXACT_CALL);
    exact_val_w_f64(&ev1_b, 1.0);
    exact_val_w_str(&ev1_b, exact_str_lit("stashTableRows"));
    exact_val_w_list(&ev1_b, 0u);
    exact_val_w_list(&ev1_b, 1u);
    exact_val_w_f64(&ev1_b, 0.0);
    exact_batch ev1 = {{ {{ ev1_b.data, ev1_b.len }}, &held_view, 1u }};
    exact_batch w1 = {{0}};
    if (lib->turn(inst, &ev1, &w1) != 0) {{ puts("stashTableRows turn"); return 11; }}
    if (!batch_has_control(&w1, EXACT_KEEP, 888u)) {{ puts("missing EXACT_KEEP for table"); return 12; }}
    lib->release(inst);
    exact_buf_free(&ev1_b);

    /* Acknowledge EXACT_KEEP and trigger heavy GC; `EXACT_RELEASE` must NOT fire while Rows lives! */
    exact_buf ev2_b; exact_buf_init(&ev2_b);
    exact_val_w_list(&ev2_b, 2u);
    exact_val_w_list(&ev2_b, 3u);
    exact_val_w_f64(&ev2_b, (double)EXACT_KEPT);
    exact_val_w_f64(&ev2_b, 888.0);
    exact_val_w_bool(&ev2_b, true);
    exact_val_w_list(&ev2_b, 5u);
    exact_val_w_f64(&ev2_b, (double)EXACT_CALL);
    exact_val_w_f64(&ev2_b, 2.0);
    exact_val_w_str(&ev2_b, exact_str_lit("triggerGc"));
    exact_val_w_list(&ev2_b, 0u);
    exact_val_w_list(&ev2_b, 0u);
    exact_batch ev2 = {{ {{ ev2_b.data, ev2_b.len }}, NULL, 0u }};
    exact_batch w2 = {{0}};
    if (lib->turn(inst, &ev2, &w2) != 0) {{ puts("gc turn"); return 13; }}
    if (batch_has_control(&w2, EXACT_RELEASE, 888u)) {{
        puts("premature EXACT_RELEASE fired while Table.rows() was still reachable!");
        return 14;
    }}
    lib->release(inst);
    exact_buf_free(&ev2_b);

    /* Run another turn so `pollAutoHolds()` runs after GC, and read the stashed rows. */
    exact_buf ev3_b; exact_buf_init(&ev3_b);
    exact_val_w_list(&ev3_b, 1u);
    exact_val_w_list(&ev3_b, 5u);
    exact_val_w_f64(&ev3_b, (double)EXACT_CALL);
    exact_val_w_f64(&ev3_b, 3.0);
    exact_val_w_str(&ev3_b, exact_str_lit("readStashedTableRows"));
    exact_val_w_list(&ev3_b, 0u);
    exact_val_w_list(&ev3_b, 0u);
    exact_batch ev3 = {{ {{ ev3_b.data, ev3_b.len }}, NULL, 0u }};
    exact_batch w3 = {{0}};
    if (lib->turn(inst, &ev3, &w3) != 0) {{ puts("read turn"); return 15; }}
    if (batch_has_control(&w3, EXACT_RELEASE, 888u)) {{
        puts("premature EXACT_RELEASE fired on turn after GC while Table.rows() was still live!");
        return 16;
    }}
    char ans[128] = {{0}};
    if (!batch_answer_text(&w3, ans, sizeof(ans)) || strcmp(ans, "hi:hi:12.5") != 0) {{
        printf("unexpected readStashedTableRows: %s\n", ans);
        return 17;
    }}
    lib->release(inst);
    exact_buf_free(&ev3_b);

    /* Closing a Table explicitly must invalidate Rows and rows obtained from it. */
    exact_view close_view = {{ 889u, {{ held_buf, sizeof(GOLDEN) }} }};
    exact_buf ev4_b; exact_buf_init(&ev4_b);
    exact_val_w_list(&ev4_b, 1u);
    exact_val_w_list(&ev4_b, 5u);
    exact_val_w_f64(&ev4_b, (double)EXACT_CALL);
    exact_val_w_f64(&ev4_b, 4.0);
    exact_val_w_str(&ev4_b, exact_str_lit("closeTableInvalidatesRows"));
    exact_val_w_list(&ev4_b, 0u);
    exact_val_w_list(&ev4_b, 1u);
    exact_val_w_f64(&ev4_b, 0.0);
    exact_batch ev4 = {{ {{ ev4_b.data, ev4_b.len }}, &close_view, 1u }};
    exact_batch w4 = {{0}};
    if (lib->turn(inst, &ev4, &w4) != 0) {{ puts("closeCheck turn"); return 18; }}
    memset(ans, 0, sizeof(ans));
    if (!batch_answer_text(&w4, ans, sizeof(ans)) || strcmp(ans, "thrown=2") != 0) {{
        printf("closeTableInvalidatesRows failed: %s\n", ans);
        return 19;
    }}
    lib->release(inst);
    exact_buf_free(&ev4_b);

    lib->close(inst);
    free(held_buf);
    printf("KT_LIFE_DRIVER_OK\n");
    return 0;
}}
"#
        ),
    )
    .unwrap();

    let c_bin = dir.path().join("kt_life_driver");
    let cc_out = Command::new("clang")
        .args(["-std=c11", "-I"])
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg(&c_driver)
        .arg("-o")
        .arg(&c_bin)
        .output()
        .unwrap();
    assert!(
        cc_out.status.success(),
        "C driver compile failed:\n{}",
        String::from_utf8_lossy(&cc_out.stderr)
    );
    let c_run = Command::new(&c_bin).output().unwrap();
    assert!(
        c_run.status.success()
            && String::from_utf8_lossy(&c_run.stdout).trim() == "KT_LIFE_DRIVER_OK",
        "C life driver failed ({:?}):\nstdout: {}\nstderr: {}",
        c_run.status.code(),
        String::from_utf8_lossy(&c_run.stdout),
        String::from_utf8_lossy(&c_run.stderr)
    );

    // Item 3: Verify `Reference.reachabilityFence` is emitted after buffer reads in compiled bytecode.
    let tools = crate::kotlin::find_kotlin_tools().unwrap();
    let javap = tools.java_home.join("bin/javap");
    let sdk_jar = work.join("kotlin/exact-app.jar");
    let types_jar = work.join("kotlin/exact-types.jar");
    let javap_sdk = Command::new(&javap)
        .args(["-c", "-p", "-cp"])
        .arg(&sdk_jar)
        .args([
            "exact.app.PlatformKt",
            "exact.app.SlabSource",
            "exact.app.Table",
            "exact.app.Rows",
        ])
        .output()
        .unwrap();
    let sdk_bc = String::from_utf8_lossy(&javap_sdk.stdout);
    assert!(
        sdk_bc.contains("java/lang/ref/Reference.reachabilityFence"),
        "expected java.lang.ref.Reference.reachabilityFence in exact-app.jar bytecode"
    );
    assert!(
        sdk_bc.matches("SlabSource.keepAlive").count() >= 10,
        "expected SlabSource.keepAlive calls in SlabSource readers and Table/Rows bulk operations, found {}",
        sdk_bc.matches("SlabSource.keepAlive").count()
    );
    let javap_types = Command::new(&javap)
        .args(["-c", "-p", "-cp"])
        .arg(&types_jar)
        .args(["exact.types.Order", "exact.types.Order$Companion"])
        .output()
        .unwrap();
    let types_bc = String::from_utf8_lossy(&javap_types.stdout);
    assert!(
        types_bc.contains("SlabSource.readDouble")
            && types_bc.contains("SlabSource.readBool")
            && types_bc.contains("SlabSource.readString")
            && types_bc.contains("SlabSource.keepAlive"),
        "expected generated Order getters and codec to route through fenced SlabSource readers:\n{types_bc}"
    );
}

#[test]
fn kotlin_typed_streams_and_packages_compile_and_reject_mismatched_bytes_type() {
    if !crate::test_compiler(Language::Kotlin) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.kt5c","name":"Kt5c"}}"#,
    )
    .unwrap();

    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let num = b.primitive(exact_plan::TypeKind::Number);
    let string = b.primitive(exact_plan::TypeKind::String);
    let tick = b.record("Tick", &[("n", num), ("label", string)]);
    let ticks_list = b.list(tick);
    b.source("latestTick", &[string], tick);
    b.source("everyNum", &[num], num);
    b.source("tableFeed", &[], ticks_list);
    b.source("rawFeed", &[], string);
    b.source("deviceArch", &[], string);
    let plans = ContractPlans::from_plan(b.finish().unwrap());

    let app_kt = r#"import exact.app.*
import exact.packages.*
import exact.types.*

class StreamApp {
    suspend fun latestTick(tag: String, out: Stream<Tick>) {
        out.push(Tick(n = 1.0, label = tag))
    }

    suspend fun everyNum(count: Double, out: EveryStream<Double>) {
        val n = count.toInt().coerceAtLeast(1)
        for (i in 1..n) {
            out.send(i.toDouble())
        }
    }

    suspend fun tableFeed(out: Stream<Table<Tick>>) {
        val tb = TableBuilder(Tick, 1)
        tb.push(Tick(n = 42.0, label = "ok"))
        out.push(tb.finish())
    }

    suspend fun rawFeed(out: Stream<Bytes>) {
        out.push(Bytes("hello"))
    }

    suspend fun deviceArch(): String {
        val info = Device.getInfo()
        return info.arch
    }
}

val exactApp = exactExport(
    ::StreamApp,
    "latestTick",
    "everyNum",
    "tableFeed",
    "rawFeed",
    "deviceArch",
)
"#;
    fs::write(app.join("app.kt"), app_kt).unwrap();

    let root = repo_root();
    let target = host_target();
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
    .build_lang(Language::Kotlin, false)
    .unwrap();
    assert!(built.library.is_file());

    // Also compile the exact same app.kt to Kotlin/Wasm when kotlinc-js is present.
    if crate::kotlin::check_kotlin_wasm_tools().is_ok() {
        let built_wasm = Package {
            app: &app,
            root,
            work: &work,
            target: "wasm32-unknown-unknown",
            crate_type: CrateType::Cdylib,
            env: &[],
            plans: Some(&plans),
        }
        .build_lang(Language::Kotlin, false)
        .unwrap();
        assert!(built_wasm.library.is_file());
    }

    // Negative check: `Stream<Bytes>` must be refused when Contract returns a non-string type.
    let bad_app = dir.path().join("bad_app");
    fs::create_dir_all(&bad_app).unwrap();
    fs::write(
        bad_app.join("app.json"),
        r#"{"app":{"id":"dev.exact.kt5c.bad","name":"Kt5cBad"}}"#,
    )
    .unwrap();
    fs::write(
        bad_app.join("app.kt"),
        r#"import exact.app.*
import exact.types.*

class BadStreamApp {
    suspend fun everyNum(count: Double, out: Stream<Bytes>) {
        out.push(Bytes("nope"))
    }
}

val exactApp = exactExport(::BadStreamApp, "everyNum")
"#,
    )
    .unwrap();
    let err = Package {
        app: &bad_app,
        root,
        work: &work,
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    }
    .build_lang(Language::Kotlin, false)
    .err()
    .expect("Stream<Bytes> with non-string Contract type must fail");
    let msg = format!("{err:#}");
    assert!(
        msg.contains("Bytes") || msg.contains("string"),
        "expected Stream<Bytes> Contract type mismatch error, got: {msg}"
    );
}
