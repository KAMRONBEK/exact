//! Apps with code in several languages, and the values that direct functions of each language return
//! (LLP 1279 D1, D4).

use super::app_code_suite::{assert_all_tests_passed, exact};
use std::fs;

#[test]
fn mixed_rust_c_ts_and_c_guide_example_pass_hostless_and_web() {
    // 1. Mixed-language app: app.rs + app.c + app.ts owning disjoint sources and direct functions,
    // sharing one `table.Order(...)` handle across Rust and C direct calls on hostless and web.
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"name":"Mixed","app":{"id":"com.example.mixed","name":"Mixed"}}"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"type Order = { price: number, quantity: number }
type Total = { amount: number, orders: number }

component App:
  resource rustText = fromRust() as shape string
  resource cText = fromC() as shape string
  resource summary = combined(5) as shape string
  view:
    column:
      text rustText testId="rust"
      text cText testId="c"
      text summary testId="summary"
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{Error, Rows};
use exact_types::Order;

#[derive(Default)]
struct RustPart;

exact_app::export!(RustPart: fromRust; rustCount);

impl RustPart {
    async fn from_rust(&self) -> Result<String, Error> {
        Ok("rust-ok".into())
    }
}

fn rustCount(orders: Rows<'_, Order>) -> f64 {
    orders.len() as f64
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.c"),
        r#"#include "exact_types.h"

typedef struct { int unused; } CPart;

static void fromC(CPart *app, exact_call *call) {
    (void)app;
    exact_answer_fromC(call, exact_str_lit("c-ok"));
}

static Total cTotal(OrderRows orders, double least) {
    Total t = { 0.0, 0.0 };
    for (size_t i = 0; i < OrderRows_len(orders); i++) {
        OrderRow o = OrderRows_get(orders, i);
        if (OrderRow_price(o) >= least) {
            t.amount += OrderRow_price(o) * OrderRow_quantity(o);
            t.orders += 1.0;
        }
    }
    return t;
}

EXACT_EXPORT(CPart, fromC);
EXACT_EXPORT_DIRECT(cTotal);
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.ts"),
        r#"import { rustCount, cTotal } from "exact:app";
import { table } from "exact:table";

const orders = table.Order([
  { price: 4, quantity: 10 },
  { price: 12.5, quantity: 2 },
  { price: 30, quantity: 1 },
]);

export function combined(least: number): string {
  const n = rustCount(orders);
  const t = cTotal(orders, least);
  return `${n}:${t.orders}:${t.amount}`;
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.test.contract"),
        r#"test "mixed Rust + C + TS sources and shared table direct calls":
  expect text "rust" == "rust-ok"
  expect text "c" == "c-ok"
  expect text "summary" == "3:2:55"
"#,
    )
    .unwrap();

    let hostless = exact(&["test"], dir.path());
    assert_all_tests_passed(&hostless, "mixed Rust+C+TS hostless");
    let web = exact(&["test", "web"], dir.path());
    assert_all_tests_passed(&web, "mixed Rust+C+TS web");

    // 2. Checked example from `docs/site/pages/c.md` (Trips app with Table + mutation + error code).
    let guide = tempfile::tempdir().unwrap();
    fs::write(
        guide.path().join("app.json"),
        r#"{"name":"Trips","app":{"id":"com.example.trips","name":"Trips"}}"#,
    )
    .unwrap();
    fs::write(
        guide.path().join("app.contract"),
        r#"type Trip = {
  name: string,
  km: number,
  minutes: number,
}

type Summary = {
  count: number,
  km: number,
  fastest: string,
}

type Saved = {
  name: string,
}

component App:
  state least = 0
  state draft = ""
  resource trips = trips() as shape Trip[] else empty()
  resource summary = summarize(trips, least) as shape Summary
  mutation saved as shape Saved refreshes trips
  derive saveCode = match failure(saved) { case some(f) => f.code, case none => "" }
  action edit(v: string):
    draft = v
  action save:
    send saved = addTrip(draft, 12)
  action onlyLong:
    least = 10
  view:
    column gap=8 padding=16:
      text `Trips: ${summary.count}, ${summary.km} km, fastest: ${summary.fastest}` testId="summary"
      button "Only long trips" press=onlyLong testId="long"
      input value=draft input=edit aria-label="Name" placeholder="Name" testId="draft"
      button "Add 12 km" press=save testId="save"
      if saveCode != "":
        text `Not saved: ${saveCode}` role="status" testId="save-code"
"#,
    )
    .unwrap();
    fs::write(
        guide.path().join("app.c"),
        r#"#include "exact_types.h"

typedef struct {
    Trip *added;
    size_t count;
    size_t cap;
} App;

static void app_close(App *app) {
    for (size_t i = 0; i < app->count; i++) exact_str_free(&app->added[i].name);
    free(app->added);
}

static void trips(App *app, exact_call *call) {
    TripBuilder b;
    TripBuilder_init(&b, 2u + app->count);
    Trip t0 = { .name = exact_str_lit("Harbor"), .km = 4.0, .minutes = 14.0 };
    Trip t1 = { .name = exact_str_lit("Forest"), .km = 18.0, .minutes = 52.0 };
    TripBuilder_push(&b, &t0);
    TripBuilder_push(&b, &t1);
    for (size_t i = 0; i < app->count; i++) TripBuilder_push(&b, &app->added[i]);
    TripTable tbl = TripBuilder_finish(&b);
    exact_answer_trips(call, tbl);
    TripTable_release(&tbl);
}

static void summarize(App *app, exact_call *call, TripTable trips, double least) {
    (void)app;
    TripRows rows;
    if (!TripTable_open(trips, &rows)) {
        exact_fail(call, "E_TABLE", "invalid trips table");
        return;
    }
    Summary s = { .count = 0.0, .km = 0.0, .fastest = exact_str_lit("none") };
    double best = 0.0;
    for (size_t i = 0; i < TripRows_len(rows); i++) {
        TripRow r = TripRows_get(rows, i);
        double km = TripRow_km(r);
        if (km < least) continue;
        s.count += 1.0;
        s.km += km;
        double speed = km / TripRow_minutes(r);
        if (speed > best) {
            best = speed;
            s.fastest = TripRow_name(r);
        }
    }
    exact_answer_summarize(call, s);
}

static void addTrip(App *app, exact_call *call, exact_str raw_name, double km) {
    exact_str name = exact_str_trim(raw_name);
    if (name.len == 0) {
        exact_fail(call, "E_EMPTY", "A name is required");
        return;
    }
    if (app->count == app->cap) {
        size_t next = app->cap ? app->cap * 2u : 4u;
        app->added = (Trip *)realloc(app->added, next * sizeof(Trip));
        app->cap = next;
    }
    app->added[app->count++] = (Trip){
        .name = exact_str_dup(name),
        .km = km,
        .minutes = 30.0,
    };
    exact_answer_addTrip(call, (Saved){ .name = name });
}

EXACT_EXPORT_APP(App, NULL, app_close, trips, summarize, addTrip);
"#,
    )
    .unwrap();
    fs::write(
        guide.path().join("app.test.contract"),
        r#"test "Adds a trip and refuses an empty name":
  expect text "summary" == "Trips: 2, 22 km, fastest: Forest"
  tap "save"
  expect text "save-code" == "Not saved: E_EMPTY"
  type "draft" "Coast"
  tap "save"
  expect text "summary" == "Trips: 3, 34 km, fastest: Coast"
"#,
    )
    .unwrap();

    let guide_hostless = exact(&["test"], guide.path());
    assert_all_tests_passed(&guide_hostless, "C guide example hostless");
    let guide_web = exact(&["test", "web"], guide.path());
    assert_all_tests_passed(&guide_web, "C guide example web");
}

#[test]
fn direct_unit_and_string_returns_work_for_cpp_zig_laser_blood() {
    let app_json = r#"{"app":{"id":"dev.exact.direct.unitstr4","name":"DirectUnitStr4"}}"#;
    let contract = r#"component App:
  resource report = report() as shape string else empty()
  view:
    text report testId="report"
"#;
    let app_ts = r#"import { ping, greet, checkErr, greetErr } from "exact:app";

export function report(): string {
  const u = ping(3);
  checkErr(1);
  const g1 = greet("héllo");
  const g2 = greet("");
  const g3 = greetErr("wörld");
  let c1 = false;
  try { checkErr(-1); } catch { c1 = true; }
  let c2 = false;
  try { greetErr(""); } catch { c2 = true; }
  return `${typeof u}|${g1}|${g2.length}|${g3}|${c1}|${c2}`;
}
"#;
    let test_contract = r#"test "direct void and string returns":
  expect text "report" == "undefined|hi:héllo|0|ok:wörld|true|true"
"#;

    let cpp_src = r#"#include "exact_types.hpp"
#include <string>
#include <string_view>

void ping(double n) { (void)n; }

std::string greet(std::string_view name) {
    return name.empty() ? std::string() : "hi:" + std::string(name);
}

exact::Result<void> checkErr(double x) {
    if (x < 0.0) return exact::Error::code("E_NEG", "neg");
    return exact::Result<void>::ok();
}

exact::Result<std::string> greetErr(std::string_view name) {
    if (name.empty()) return exact::Error::code("E_EMPTY", "empty");
    return "ok:" + std::string(name);
}

EXACT_EXPORT_DIRECT(ping, greet, checkErr, greetErr);
"#;

    let zig_src = r#"const std = @import("std");
pub const exact_direct = .{ "ping", "greet", "checkErr", "greetErr" };

var g_buf: [128]u8 = undefined;

pub fn ping(n: f64) void {
    _ = n;
}

pub fn greet(name: []const u8) []const u8 {
    if (name.len == 0) return "";
    return std.fmt.bufPrint(&g_buf, "hi:{s}", .{name}) catch "";
}

pub fn checkErr(x: f64) !void {
    if (x < 0.0) return error.Negative;
}

pub fn greetErr(name: []const u8) ![]const u8 {
    if (name.len == 0) return error.Empty;
    return std.fmt.bufPrint(&g_buf, "ok:{s}", .{name}) catch return error.TooLong;
}
"#;

    let lsr_src = r#"use exact_app

const EXACT_DIRECT = "ping, greet, checkErr, greetErr"

fn ping(n: f64):
	let _ = n

fn greet(name: u8[]) -> u8[+]:
	var out: u8[+]
	if name.len > 0:
		out.add_all("hi:")
		out.add_all(name)
	return out

fn checkErr(x: f64) or ExactErr:
	if x < 0.0: return ExactErr.Failed

fn greetErr(name: u8[]) -> u8[+] or ExactErr:
	if name.len == 0: return ExactErr.Failed
	var out: u8[+]
	out.add_all("ok:")
	out.add_all(name)
	return out
"#;

    let bld_src = r#"namespace app

pub const EXACT_DIRECT: str = "ping, greet, checkErr, greetErr"

pub fn ping(n: f64) {
    let _ = n
}

pub fn greet(name: str) -> str {
    if name == "" { "" } else { "hi:${name}" }
}

pub fn checkErr(x: f64) fails { exact.Error } {
    if x < 0.0 { fail exact.error("E_NEG", "neg") }
}

pub fn greetErr(name: str) -> str fails { exact.Error } {
    if name == "" { fail exact.error("E_EMPTY", "empty") }
    "ok:${name}"
}
"#;

    use exact_library_build::Language;
    for &(label, lang, src) in &[
        ("cpp", Language::Cpp, cpp_src),
        ("zig", Language::Zig, zig_src),
        ("laser", Language::Laser, lsr_src),
        ("blood", Language::Blood, bld_src),
    ] {
        if !exact_library_build::test_compiler(lang) {
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("app.json"), app_json).unwrap();
        fs::write(dir.path().join("app.contract"), contract).unwrap();
        fs::write(dir.path().join("app.ts"), app_ts).unwrap();
        fs::write(dir.path().join("app.test.contract"), test_contract).unwrap();
        fs::write(dir.path().join(lang.file_name()), src).unwrap();

        let hostless = exact(&["test", dir.path().to_str().unwrap()], dir.path());
        assert_all_tests_passed(&hostless, &format!("direct unit/string {label} (hostless)"));

        let web = exact(&["test", "web", dir.path().to_str().unwrap()], dir.path());
        assert_all_tests_passed(&web, &format!("direct unit/string {label} (web)"));
    }
}
