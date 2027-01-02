//! Guide examples and multi-language integration tests for additional compiled app-code
//! languages (`app.zig`, `app.lsr`, `app.blood`) across hostless `exact test` and `exact test web`
//! (LLP 1279 D1, D4, D6).

use std::fs;
use std::path::Path;

fn exact(args: &[&str], cwd: &Path) -> exact_op::Envelope {
    let owned: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    exact_cli::run(&owned, cwd)
}

fn assert_all_tests_passed(env: &exact_op::Envelope, label: &str) {
    assert_eq!(
        env.exit_code,
        0,
        "{label}: expected exit 0, got {}:\n{}",
        env.exit_code,
        serde_json::to_string_pretty(env).unwrap_or_default()
    );
    let tests = env.result["tests"]
        .as_array()
        .unwrap_or_else(|| panic!("{label}: missing result.tests: {}", env.result));
    assert!(!tests.is_empty(), "{label}: ran 0 tests");
    for row in tests {
        assert!(
            row.get("unknown").is_none(),
            "{label}: test {} was unknown: {row}",
            row["name"]
        );
        let failed = row["failures"].as_array().map_or(0, Vec::len);
        assert_eq!(failed, 0, "{label}: test {} failed: {row}", row["name"]);
    }
}

const TRIPS_CONTRACT: &str = r#"type Trip = {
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
"#;

const TRIPS_TEST: &str = r#"test "Adds a trip and refuses an empty name":
  expect text "summary" == "Trips: 2, 22 km, fastest: Forest"
  tap "save"
  expect text "save-code" == "Not saved: E_EMPTY"
  type "draft" "Coast"
  tap "save"
  expect text "summary" == "Trips: 3, 34 km, fastest: Coast"
"#;

#[test]
#[ignore = "compiles Zig and Rust for hostless and web exact test; scheduled by app-library-suite"]
fn zig_guide_example_and_mixed_rust_zig_ts_pass_hostless_and_web() {
    if !exact_library_build::test_compiler(exact_library_build::Language::Zig) {
        return;
    }
    // 1. Checked example from `docs/site/pages/zig.md` (Trips app with IBSL Table<Trip>).
    let guide = tempfile::tempdir().unwrap();
    fs::write(
        guide.path().join("app.json"),
        r#"{"name":"Trips","app":{"id":"com.example.trips.zig","name":"Trips"}}"#,
    )
    .unwrap();
    fs::write(guide.path().join("app.contract"), TRIPS_CONTRACT).unwrap();
    fs::write(
        guide.path().join("app.zig"),
        r#"const std = @import("std");
const exact = @import("exact_app");
const types = @import("exact_types");

pub const exact_sources = .{ "trips", "summarize", "addTrip" };

pub const App = struct {
    added: std.ArrayList(types.Trip) = .empty,

    pub fn deinit(self: *App, alloc: std.mem.Allocator) void {
        for (self.added.items) |t| alloc.free(t.name);
        self.added.deinit(alloc);
    }

    pub fn trips(self: *App, call: *exact.Call) void {
        var b = exact.TableBuilder(types.Trip).init(call.turnAllocator());
        defer b.deinit();
        b.push(.{ .name = "Harbor", .km = 4.0, .minutes = 14.0 }) catch return;
        b.push(.{ .name = "Forest", .km = 18.0, .minutes = 52.0 }) catch return;
        for (self.added.items) |t| b.push(t) catch return;
        var tbl = b.finish() catch {
            call.fail("E_TABLE", "failed to build trips");
            return;
        };
        defer tbl.release();
        call.answer(tbl);
    }

    pub fn summarize(_: *App, call: *exact.Call, table: exact.Table(types.Trip), least: f64) void {
        const rows = table.open() catch {
            call.fail("E_TABLE", "invalid table");
            return;
        };
        var out = types.Summary{ .count = 0.0, .km = 0.0, .fastest = "none" };
        var best: f64 = 0.0;
        for (0..rows.len()) |i| {
            const trip = rows.get(i);
            if (trip.km() < least) continue;
            out.count += 1.0;
            out.km += trip.km();
            const speed = trip.km() / trip.minutes();
            if (speed > best) {
                best = speed;
                out.fastest = trip.name();
            }
        }
        call.answer(out);
    }

    pub fn addTrip(self: *App, call: *exact.Call, name: []const u8, km: f64) void {
        const clean = std.mem.trim(u8, name, " \t\r\n");
        if (clean.len == 0) {
            call.fail("E_EMPTY", "A name is required");
            return;
        }
        const owned = exact.allocator.dupe(u8, clean) catch {
            call.fail("E_OOM", "out of memory");
            return;
        };
        self.added.append(exact.allocator, .{ .name = owned, .km = km, .minutes = 30.0 }) catch {
            exact.allocator.free(owned);
            call.fail("E_OOM", "out of memory");
            return;
        };
        call.answer(types.Saved{ .name = owned });
    }
};
"#,
    )
    .unwrap();
    fs::write(guide.path().join("app.test.contract"), TRIPS_TEST).unwrap();

    let guide_hostless = exact(&["test"], guide.path());
    assert_all_tests_passed(&guide_hostless, "Zig guide example hostless");
    let guide_web = exact(&["test", "web"], guide.path());
    assert_all_tests_passed(&guide_web, "Zig guide example web");

    // 2. Mixed app.rs + app.zig + app.ts with disjoint sources and shared table direct calls.
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.mixed.zig","name":"MixedZig"}}"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"type Order = { price: number, quantity: number }
type Total = { amount: number, orders: number }

component App:
  resource r = fromRust() as shape string
  resource z = fromZig() as shape string
  resource s = combined(10) as shape string
  view:
    column:
      text r testId="rust"
      text z testId="zig"
      text s testId="summary"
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
    async fn from_rust(&self) -> Result<String, Error> { Ok("rust-ok".into()) }
}
fn rustCount(orders: Rows<'_, Order>) -> f64 { orders.len() as f64 }
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.zig"),
        r#"const exact = @import("exact_app");
const types = @import("exact_types");

pub const exact_sources = .{"fromZig"};
pub const exact_direct = .{"zigTotal"};

pub const App = struct {
    pub fn fromZig(_: *App, call: *exact.Call) void {
        call.answer("zig-ok");
    }
};

pub fn zigTotal(orders: exact.Rows(types.Order), least: f64) types.Total {
    var t = types.Total{ .amount = 0.0, .orders = 0.0 };
    for (0..orders.len()) |i| {
        const o = orders.get(i);
        if (o.price() >= least) {
            t.amount += o.price() * o.quantity();
            t.orders += 1.0;
        }
    }
    return t;
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.ts"),
        r#"import { rustCount, zigTotal } from "exact:app";
import { table } from "exact:table";

const orders = table.Order([
  { price: 4, quantity: 10 },
  { price: 12.5, quantity: 2 },
  { price: 30, quantity: 1 },
]);

export function combined(least: number): string {
  const n = rustCount(orders);
  const t = zigTotal(orders, least);
  return `${n}:${t.orders}:${t.amount}`;
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.test.contract"),
        r#"test "mixed Rust + Zig + TS sources and shared table direct calls":
  expect text "rust" == "rust-ok"
  expect text "zig" == "zig-ok"
  expect text "summary" == "3:2:55"
"#,
    )
    .unwrap();

    let hostless = exact(&["test"], dir.path());
    assert_all_tests_passed(&hostless, "mixed Rust+Zig+TS hostless");
    let web = exact(&["test", "web"], dir.path());
    assert_all_tests_passed(&web, "mixed Rust+Zig+TS web");
}

#[test]
#[ignore = "compiles Laser S and Rust for hostless and web exact test; scheduled by app-library-suite"]
fn laser_guide_example_and_mixed_rust_laser_ts_pass_hostless_and_web() {
    if !exact_library_build::test_compiler(exact_library_build::Language::Laser) {
        return;
    }
    // 1. Checked example from `docs/site/pages/laser-s.md` (Trips app with IBSL TripTable).
    let guide = tempfile::tempdir().unwrap();
    fs::write(
        guide.path().join("app.json"),
        r#"{"name":"Trips","app":{"id":"com.example.trips.laser","name":"Trips"}}"#,
    )
    .unwrap();
    fs::write(guide.path().join("app.contract"), TRIPS_CONTRACT).unwrap();
    fs::write(
        guide.path().join("app.lsr"),
        "use exact_app\nuse exact_types\nuse text\n\n\
         const EXACT_SOURCES = \"trips, summarize, addTrip\"\n\n\
         record App:\n\tadded: Trip[+]\n\n\
         fn trips(edit app: App, call: u64):\n\
         \tvar b = TripBuilder_new()\n\
         \tTripBuilder_push(edit b, Trip(name: str(\"Harbor\"), km: 4.0, minutes: 14.0)) else:\n\
         \t\texact_fail(call, \"E_TABLE\", \"push failed\")\n\
         \t\treturn\n\
         \tTripBuilder_push(edit b, Trip(name: str(\"Forest\"), km: 18.0, minutes: 52.0)) else:\n\
         \t\texact_fail(call, \"E_TABLE\", \"push failed\")\n\
         \t\treturn\n\
         \tfor t in app.added:\n\
         \t\tTripBuilder_push(edit b, t) else:\n\
         \t\t\texact_fail(call, \"E_TABLE\", \"push failed\")\n\
         \t\t\treturn\n\
         \tlet tbl = TripBuilder_finish(b) else:\n\
         \t\texact_fail(call, \"E_TABLE\", \"finish failed\")\n\
         \t\treturn\n\
         \tanswer_trips(call, tbl)\n\
         \tTripTable_release(tbl)\n\n\
         fn summarize(edit app: App, call: u64, table: TripTable, least: f64):\n\
         \tlet rows = TripTable_open(table) else:\n\
         \t\texact_fail(call, \"E_TABLE\", \"invalid table\")\n\
         \t\treturn\n\
         \tvar count: f64 = 0.0\n\
         \tvar km: f64 = 0.0\n\
         \tvar best: f64 = 0.0\n\
         \tvar fastest = str(\"none\")\n\
         \tfor i in 0..<TripRows_len(rows):\n\
         \t\tlet d = TripRows_km(rows, i)\n\
         \t\tif d < least: continue\n\
         \t\tcount += 1.0\n\
         \t\tkm += d\n\
         \t\tlet speed = d / TripRows_minutes(rows, i)\n\
         \t\tif speed > best:\n\
         \t\t\tbest = speed\n\
         \t\t\tfastest = TripRows_name(rows, i)\n\
         \tanswer_summarize(call, Summary(count:, km:, fastest: take(edit fastest)))\n\n\
         fn addTrip(edit app: App, call: u64, name: u8[], km: f64):\n\
         \tlet p = trim(name)\n\
         \tif p.from >= p.to:\n\
         \t\texact_fail(call, \"E_EMPTY\", \"A name is required\")\n\
         \t\treturn\n\
         \tvar clean = str(name[p.from..<p.to])\n\
         \tapp.added.add(Trip(name: copy(clean), km:, minutes: 30.0))\n\
         \tanswer_addTrip(call, Saved(name: take(edit clean)))\n",
    )
    .unwrap();
    fs::write(guide.path().join("app.test.contract"), TRIPS_TEST).unwrap();

    let guide_hostless = exact(&["test"], guide.path());
    assert_all_tests_passed(&guide_hostless, "Laser S guide example hostless");
    let guide_web = exact(&["test", "web"], guide.path());
    assert_all_tests_passed(&guide_web, "Laser S guide example web");

    // 2. Mixed app.rs + app.lsr + app.ts with disjoint sources and shared table direct calls.
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.mixed.laser","name":"MixedLaser"}}"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"type Order = { price: number, quantity: number }
type Total = { amount: number, orders: number }

component App:
  resource r = fromRust() as shape string
  resource l = fromLaser() as shape string
  resource s = combined(10) as shape string
  view:
    column:
      text r testId="rust"
      text l testId="laser"
      text s testId="summary"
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
    async fn from_rust(&self) -> Result<String, Error> { Ok("rust-ok".into()) }
}
fn rustCount(orders: Rows<'_, Order>) -> f64 { orders.len() as f64 }
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.lsr"),
        "use exact_app\nuse exact_types\n\n\
         const EXACT_SOURCES = \"fromLaser\"\n\
         const EXACT_DIRECT = \"laserTotal\"\n\n\
         record App:\n\t_unused: u32\n\n\
         fn fromLaser(edit app: App, call: u64):\n\
         \tanswer_fromLaser(call, \"laser-ok\")\n\n\
         fn laserTotal(orders: OrderRows, least: f64) -> Total:\n\
         \tvar amount: f64 = 0.0\n\
         \tvar count: f64 = 0.0\n\
         \tfor i in 0..<OrderRows_len(orders):\n\
         \t\tlet p = OrderRows_price(orders, i)\n\
         \t\tif p >= least:\n\
         \t\t\tamount += p * OrderRows_quantity(orders, i)\n\
         \t\t\tcount += 1.0\n\
         \treturn Total(amount:, orders: count)\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("app.ts"),
        r#"import { rustCount, laserTotal } from "exact:app";
import { table } from "exact:table";

const orders = table.Order([
  { price: 4, quantity: 10 },
  { price: 12.5, quantity: 2 },
  { price: 30, quantity: 1 },
]);

export function combined(least: number): string {
  const n = rustCount(orders);
  const t = laserTotal(orders, least);
  return `${n}:${t.orders}:${t.amount}`;
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.test.contract"),
        r#"test "mixed Rust + Laser S + TS sources and shared table direct calls":
  expect text "rust" == "rust-ok"
  expect text "laser" == "laser-ok"
  expect text "summary" == "3:2:55"
"#,
    )
    .unwrap();

    let hostless = exact(&["test"], dir.path());
    assert_all_tests_passed(&hostless, "mixed Rust+Laser+TS hostless");
    let web = exact(&["test", "web"], dir.path());
    assert_all_tests_passed(&web, "mixed Rust+Laser+TS web");
}

#[test]
#[ignore = "compiles Blood 0.0.28 + Rust + TS on hostless and web; scheduled by app-library-suite"]
fn blood_guide_example_and_mixed_rust_blood_ts_pass_hostless_and_web() {
    if !exact_library_build::test_compiler(exact_library_build::Language::Blood) {
        return;
    }
    // 1. Checked example from `docs/site/pages/blood.md` (Trips app with IBSL TripTable).
    let guide = tempfile::tempdir().unwrap();
    fs::write(
        guide.path().join("app.json"),
        r#"{"name":"Trips","app":{"id":"com.example.trips.blood","name":"Trips"}}"#,
    )
    .unwrap();
    fs::write(guide.path().join("app.contract"), TRIPS_CONTRACT).unwrap();
    fs::write(
        guide.path().join("app.blood"),
        r#"namespace app

pub const EXACT_SOURCES: str = "trips, summarize, addTrip"

pub struct App {
    pub added: Vec<exact_types.Trip>
}

pub fn app_init() -> App {
    App { added: [] }
}

pub fn trips(mut app: App, call: exact.Call) needs { exact.Host } {
    let b = exact_types.TripBuilder_new()
    try {
        exact_types.TripBuilder_push(mut b, exact_types.Trip { name: "Harbor", km: 4.0, minutes: 14.0 })?
        exact_types.TripBuilder_push(mut b, exact_types.Trip { name: "Forest", km: 18.0, minutes: 52.0 })?
        let i: u64 = 0
        while i < app.added.len() {
            let t = app.added[i]
            exact_types.TripBuilder_push(mut b, exact_types.Trip { name: t.name.clone(), km: t.km, minutes: t.minutes })?
            i = i + 1
        }
    } catch {
        e => { exact.fail(call, e.code, e.message); return }
    }
    let tbl = try { exact_types.TripBuilder_finish(b)? } catch {
        e => { exact.fail(call, e.code, e.message); return }
    }
    exact_types.answer_trips(call, tbl)
    exact_types.TripTable_release(tbl)
}

pub fn summarize(mut app: App, call: exact.Call, table: exact_types.TripTable, least: f64) needs { exact.Host } {
    let rows = try { exact_types.TripTable_open(table)? } catch {
        e => { exact.fail(call, e.code, e.message); return }
    }
    let count: f64 = 0.0
    let km: f64 = 0.0
    let best: f64 = 0.0
    let fastest = "none"
    let n = exact_types.TripRows_len(rows)
    let i: u32 = 0
    while i < n {
        let d = exact_types.TripRows_km(rows, i)
        if d >= least {
            count = count + 1.0
            km = km + d
            let speed = d / exact_types.TripRows_minutes(rows, i)
            if speed > best {
                best = speed
                fastest = exact_types.TripRows_name(rows, i)
            }
        }
        i = i + 1
    }
    exact_types.answer_summarize(call, exact_types.Summary { count: count, km: km, fastest: fastest })
}

pub fn addTrip(mut app: App, call: exact.Call, name: str, km: f64) needs { exact.Host } {
    let clean = name.trim()
    if clean.is_empty() {
        exact.fail(call, "E_EMPTY", "A name is required")
        return
    }
    app.added.push(exact_types.Trip { name: clean.clone(), km: km, minutes: 30.0 })
    exact_types.answer_addTrip(call, exact_types.Saved { name: clean })
}
"#,
    )
    .unwrap();
    fs::write(guide.path().join("app.test.contract"), TRIPS_TEST).unwrap();
    let hostless = exact(&["test"], guide.path());
    assert_all_tests_passed(&hostless, "Blood guide hostless");
    let web = exact(&["test", "web"], guide.path());
    assert_all_tests_passed(&web, "Blood guide web");

    // 2. Mixed Rust + Blood + TS in one app sharing an IBSL table across direct functions.
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.mix.rustblood","name":"MixRustBlood"}}"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"type Order = { price: number, active: bool }
type Total = { orders: number, amount: number }

component App:
  state least = 10
  resource fromRust = rustTag() as shape string else empty()
  resource fromBlood = bloodTag() as shape string else empty()
  resource summary = summary(least) as shape string else empty()
  view:
    column:
      text fromRust testId="rust"
      text fromBlood testId="blood"
      text summary testId="summary"
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{Error, Rows};
use exact_types::Order;

#[derive(Default)]
struct R;
exact_app::export!(R: rustTag; rust_count);

impl R {
    async fn rust_tag(&self) -> Result<String, Error> {
        Ok("rust-ok".into())
    }
}

fn rust_count(rows: Rows<'_, Order>) -> f64 {
    rows.iter().filter(|r| r.active()).count() as f64
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.blood"),
        r#"namespace app

pub const EXACT_SOURCES: str = "bloodTag"
pub const EXACT_DIRECT: str = "bloodTotal"

pub struct App { pub unused: u32 }

pub fn app_init() -> App { App { unused: 0 } }

pub fn bloodTag(mut app: App, call: exact.Call) needs { exact.Host } {
    exact_types.answer_bloodTag(call, "blood-ok")
}

pub fn bloodTotal(rows: exact_types.OrderRows, least: f64) -> exact_types.Total needs { exact.Host } {
    let orders: f64 = 0.0
    let amount: f64 = 0.0
    let n = exact_types.OrderRows_len(rows)
    let i: u32 = 0
    while i < n {
        if exact_types.OrderRows_active(rows, i) && exact_types.OrderRows_price(rows, i) >= least {
            orders = orders + 1.0
            amount = amount + exact_types.OrderRows_price(rows, i)
        }
        i = i + 1
    }
    exact_types.Total { orders: orders, amount: amount }
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.ts"),
        r#"import { rust_count, bloodTotal } from "exact:app";
import { table } from "exact:table";

export function summary(least: number): string {
  const orders = table.Order([
    { price: 25, active: true },
    { price: 5, active: true },
    { price: 40, active: false },
    { price: 30, active: true },
  ]);
  const n = rust_count(orders);
  const t = bloodTotal(orders, least);
  return `${n}:${t.orders}:${t.amount}`;
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.test.contract"),
        r#"test "mixed Rust + Blood + TS sources and shared table direct calls":
  expect text "rust" == "rust-ok"
  expect text "blood" == "blood-ok"
  expect text "summary" == "3:2:55"
"#,
    )
    .unwrap();

    let hostless = exact(&["test"], dir.path());
    assert_all_tests_passed(&hostless, "mixed Rust+Blood+TS hostless");
    let web = exact(&["test", "web"], dir.path());
    assert_all_tests_passed(&web, "mixed Rust+Blood+TS web");
}

#[test]
#[ignore = "compiles app.cpp and app.rs for hostless and Chrome exact test"]
fn cpp_guide_example_and_mixed_rust_cpp_ts_pass_hostless_and_web() {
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
        guide.path().join("app.cpp"),
        r#"#include "exact_types.hpp"

struct App {
    std::vector<Trip> added;

    exact::Task<exact::Table<Trip>> trips() {
        exact::TableBuilder<Trip> b(2u + added.size());
        b.push(Trip{ "Harbor", 4.0, 14.0 });
        b.push(Trip{ "Forest", 18.0, 52.0 });
        for (const auto &t : added) b.push(t);
        co_return co_await b.finish();
    }

    exact::Task<Summary> summarize(exact::Table<Trip> trips, double least) {
        co_return trips.rows([least](exact::Rows<Trip> rows) {
            Summary out{ 0.0, 0.0, "none" };
            double best = 0.0;
            for (auto trip : rows) {
                if (trip.km() < least) continue;
                out.count += 1.0;
                out.km += trip.km();
                double speed = trip.km() / trip.minutes();
                if (speed > best) {
                    best = speed;
                    out.fastest = std::string(trip.name());
                }
            }
            return out;
        });
    }

    exact::Task<Saved> addTrip(std::string name, double km) {
        std::string clean = exact::detail::trim_copy(name);
        if (clean.empty()) {
            co_return exact::Error::code("E_EMPTY", "A name is required");
        }
        added.push_back(Trip{ clean, km, 30.0 });
        co_return Saved{ clean };
    }
};

EXACT_EXPORT(App, trips, summarize, addTrip);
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
    assert_all_tests_passed(&guide_hostless, "C++ guide example hostless");
    let guide_web = exact(&["test", "web"], guide.path());
    assert_all_tests_passed(&guide_web, "C++ guide example web");

    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.mixed.cpp","name":"MixedCpp"}}"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"type Order = { price: number, quantity: number }
type Total = { amount: number, orders: number }

component App:
  resource r = fromRust() as shape string
  resource c = fromCpp() as shape string
  resource s = combined(10) as shape string
  view:
    column:
      text r testId="rust"
      text c testId="cpp"
      text s testId="summary"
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
    async fn from_rust(&self) -> Result<String, Error> { Ok("rust-ok".into()) }
}
fn rustCount(orders: Rows<'_, Order>) -> f64 { orders.len() as f64 }
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.cpp"),
        r#"#include "exact_types.hpp"

struct CppPart {
    exact::Task<std::string> fromCpp() {
        co_return std::string("cpp-ok");
    }
};

static Total cppTotal(exact::Rows<Order> orders, double least) {
    Total t{ 0.0, 0.0 };
    for (auto o : orders) {
        if (o.price() >= least) {
            t.amount += o.price() * o.quantity();
            t.orders += 1.0;
        }
    }
    return t;
}

EXACT_EXPORT(CppPart, fromCpp);
EXACT_EXPORT_DIRECT(cppTotal);
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.ts"),
        r#"import { rustCount, cppTotal } from "exact:app";
import { table } from "exact:table";

const orders = table.Order([
  { price: 4, quantity: 10 },
  { price: 12.5, quantity: 2 },
  { price: 30, quantity: 1 },
]);

export function combined(least: number): string {
  const n = rustCount(orders);
  const t = cppTotal(orders, least);
  return `${n}:${t.orders}:${t.amount}`;
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.test.contract"),
        r#"test "mixed Rust + C++ + TS sources and shared table direct calls":
  expect text "rust" == "rust-ok"
  expect text "cpp" == "cpp-ok"
  expect text "summary" == "3:2:55"
"#,
    )
    .unwrap();

    let hostless = exact(&["test"], dir.path());
    assert_all_tests_passed(&hostless, "mixed Rust+C+++TS hostless");
    let web = exact(&["test", "web"], dir.path());
    assert_all_tests_passed(&web, "mixed Rust+C+++TS web");
}

#[test]
#[ignore = "compiles C++, Zig, Laser S, and Blood beside a TypeScript dataActor"]
fn hostless_data_actor_in_app_ts_beside_multi_language_compiled_apps() {
    use exact_library_build::{test_compiler, Language};

    let cases: &[(Language, &str)] = &[
        (
            Language::Cpp,
            r#"#include "exact_types.hpp"
struct ActorCpp {
    uint32_t calls = 0;
    exact::Task<std::string> banner(double step) {
        calls += 1;
        co_return "cpp#" + std::to_string(calls) + "@" + std::to_string(static_cast<uint32_t>(step));
    }
};
static double scale(double value) { return value * 10.0; }
EXACT_EXPORT(ActorCpp, banner);
EXACT_EXPORT_DIRECT(scale);
"#,
        ),
        (
            Language::Zig,
            r#"const std = @import("std");
const exact = @import("exact_app");
pub const exact_sources = .{"banner"};
pub const exact_direct = .{"scale"};
pub const App = struct {
    calls: u32 = 0,
    pub fn banner(self: *App, call: *exact.Call, step: f64) void {
        self.calls += 1;
        const out = std.fmt.allocPrint(call.turnAllocator(), "zig#{d}@{d}", .{ self.calls, @as(u32, @intFromFloat(step)) }) catch {
            call.fail("E_OOM", "oom");
            return;
        };
        call.answer(out);
    }
};
pub fn scale(value: f64) f64 { return value * 10.0; }
"#,
        ),
        (
            Language::Laser,
            r#"use exact_app
use exact_types
const EXACT_SOURCES = "banner"
const EXACT_DIRECT = "scale"
record App:
	calls: u32
fn banner(edit app: App, call: u64, step: f64):
	app.calls += 1
	var out: u8[+]
	out.add_all("laser#")
	out.add_number(app.calls)
	out.add(64)
	out.add_number(u32(step))
	answer_banner(call, out)
fn scale(value: f64) -> f64:
	return value * 10.0
"#,
        ),
        (
            Language::Blood,
            r#"namespace app
pub const EXACT_SOURCES: str = "banner"
pub const EXACT_DIRECT: str = "scale"
pub struct App { pub calls: u32 }
pub fn app_init() -> App { App { calls: 0 } }
pub fn banner(mut app: App, call: exact.Call, step: f64) needs { exact.Host } {
    app.calls = app.calls + 1
    let s: u32 = step.to_u32()
    exact_types.answer_banner(call, "blood#${app.calls}@${s}")
}
pub fn scale(value: f64) -> f64 { value * 10.0 }
"#,
        ),
    ];

    for &(lang, code) in cases {
        if !test_compiler(lang) {
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("app.json"),
            r#"{"app":{"id":"dev.exact.test.actor.lang","name":"ActorLang"},"dataActor":{"scope":"session-reset","sources":["nextScore"]}}"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("app.contract"),
            r#"routes nav:
  tab home "/"
  tab account "/account"
    when signedIn else redirect signedOut
  signedOut "/out"

component App:
  state signedIn = true
  state step = 1
  resource banner = banner(step) as shape string
  resource score = nextScore(step) as shape number
  action bump:
    step = step + 1
  action leave:
    signedIn = false
  view:
    column:
      text `${top(nav).name}:${banner}:${score}` testId="status"
      button "Bump" press=bump testId="bump"
      button "Leave" press=leave testId="leave"
"#,
        )
        .unwrap();
        fs::write(dir.path().join(lang.file_name()), code).unwrap();
        fs::write(
            dir.path().join("app.ts"),
            "import { scale } from \"exact:app\";\nlet total = 0;\nexport function nextScore(step: number): number { total += scale(step); return total; }\n",
        )
        .unwrap();
        let tag = lang.id();
        fs::write(
            dir.path().join("app.test.contract"),
            format!(
                "test \"dataActor beside {tag}\":\n  expect text \"status\" == \"home:{tag}#1@1:10\"\n  tap \"bump\"\n  expect text \"status\" == \"home:{tag}#2@2:30\"\n  tap \"leave\"\n  expect text \"status\" == \"signedOut:{tag}#1@2:20\"\n  tap \"bump\"\n  expect text \"status\" == \"signedOut:{tag}#2@3:50\"\n  expect no failures\n"
            ),
        )
        .unwrap();
        let out = exact(&["test"], dir.path());
        assert_all_tests_passed(
            &out,
            &format!("hostless dataActor beside {}", lang.file_name()),
        );
    }
}

fn equal_names(lang: exact_library_build::Language, source: &str) {
    if !exact_library_build::test_compiler(lang) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.cards","name":"Cards"},"packages":["local/deck","local/hand"]}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r#"use deal as firstCard from "local/deck"
use deal as nextCard from "local/hand"
component App:
  resource first = firstCard() as shape string
  resource second = nextCard() as shape string
  view:
    column:
      text first testId="one"
      text second testId="two"
"#,
    )
    .unwrap();
    fs::write(
        app.join("app.test.contract"),
        r#"test "each library calls its own helper":
  expect text "one" == "Deck 31"
  expect text "two" == "Hand 42"
"#,
    )
    .unwrap();
    for (name, value) in [("deck", "Deck 31"), ("hand", "Hand 42")] {
        let module = app.join("modules").join(name);
        fs::create_dir_all(&module).unwrap();
        fs::write(
            module.join("module.contract"),
            "module:\n  read deal() -> string\n",
        )
        .unwrap();
        fs::write(module.join(lang.file_name()), source.replace("CARD", value)).unwrap();
    }
    assert_all_tests_passed(&exact(&["test"], app), lang.file_name());
    if lang == exact_library_build::Language::Kotlin {
        let path = app.join("modules/deck/app.kt");
        let broken = source.replace(" = cards()", " = missingCall()");
        fs::write(&path, &broken).unwrap();
        let line = broken
            .lines()
            .position(|line| line.contains("missingCall"))
            .unwrap()
            + 1;
        let result = exact(&["test"], app);
        let why = format!("{:?}", result.findings).replace("\\", "/");
        assert!(
            why.contains(&format!("modules/deck/app.kt:{line}:")) && !why.contains("/scoped/"),
            "{why}"
        );
    }
}

#[test]
#[ignore = "compiles two Zig modules"]
fn equal_names_zig() {
    equal_names(
        exact_library_build::Language::Zig,
        r#"const exact = @import("exact_app");
pub const exact_sources = .{"deal"};
pub fn cards() []const u8 { return "CARD"; }
pub const App = struct {
    pub fn deal(_: *App, call: *exact.Call) void {
        call.answer(cards());
    }
};
"#,
    );
}

#[test]
#[ignore = "compiles two Laser S modules"]
fn equal_names_laser() {
    equal_names(
        exact_library_build::Language::Laser,
        r#"use exact_app
use exact_types

const EXACT_SOURCES = "deal"

record App:
	_unused: u32

fn cards(call: u64):
	answer_deal(call, "CARD")

fn deal(edit app: App, call: u64):
	cards(call)
"#,
    );
}

#[test]
#[ignore = "compiles two Blood modules"]
fn equal_names_blood() {
    equal_names(
        exact_library_build::Language::Blood,
        r#"namespace app
pub const EXACT_SOURCES: str = "deal"
pub struct App { pub unused: u32 }
pub fn app_init() -> App { App { unused: 0 } }
pub fn cards() -> str { "CARD" }
pub fn deal(mut app: App, call: exact.Call) needs { exact.Host } {
    exact_types.answer_deal(call, cards())
}
"#,
    );
}

#[test]
#[ignore = "compiles two Swift modules"]
fn equal_names_swift() {
    if !exact_library_build::test_compiler(exact_library_build::Language::Swift) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.cards","name":"Cards"},"packages":["local/deck","local/hand"]}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r#"use Card as DeckCard, draw as one from "local/deck"
use Card as HandCard, draw as two from "local/hand"
component App:
  resource a = one() as shape DeckCard
  resource b = two() as shape HandCard
  view:
    text `${a.rank} ${b.suit}` testId="n"
"#,
    )
    .unwrap();
    fs::write(
        app.join("app.test.contract"),
        r#"test "both":
  expect text "n" == "Deck Hand"
"#,
    )
    .unwrap();
    for (module, field, value) in [("deck", "rank", "Deck"), ("hand", "suit", "Hand")] {
        let dir = app.join("modules").join(module);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("module.contract"),
            format!("type Card = {{ {field}: string }}\nmodule:\n  read draw() -> Card\n"),
        )
        .unwrap();
        fs::write(
            dir.join("app.swift"),
            format!(
                r#"import ExactApp
import ExactTypes

func cards() -> Any {{ Card({field}: "{value}") }}

final class Game {{
  func draw() -> Card {{ cards() as! Card }}
}}

let exactApp = exactExport(Game.self, "draw")
"#
            ),
        )
        .unwrap();
    }
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_exact"))
        .current_dir(app)
        .arg("test")
        .output()
        .unwrap();
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.status.success()
            && log.contains("1 tests, 0 failed")
            && !log.contains("implemented in both"),
        "{log}"
    );
}

#[test]
#[ignore = "compiles two Kotlin modules"]
fn equal_names_kotlin() {
    equal_names(
        exact_library_build::Language::Kotlin,
        r#"import exact.app.*

fun cards(): String = "CARD"

class Hand {
    fun deal(): String = cards()
}

val exactApp = exactExport(::Hand, "deal")
"#,
    );
}

#[test]
#[ignore = "builds and calls two Rust libraries on the host and on the web"]
fn namespace_and_named_imports_reach_distinct_libraries() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.names","name":"Names"},"packages":["local/deck","local/hand"]}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r#"component App:
  resource result = scores() as shape string else empty()
  view:
    text result testId="scores"
"#,
    )
    .unwrap();
    fs::write(
        app.join("app.test.contract"),
        r#"test "both scores":
  expect text "scores" == "Deck 31 Hand 42"
"#,
    )
    .unwrap();
    fs::write(
        app.join("app.ts"),
        r#"import * as deck from "exact:app/local/deck"
import { score as hand } from "exact:app/local/hand"
export function scores(): string { return "Deck " + deck.score() + " Hand " + hand() }
"#,
    )
    .unwrap();
    for (name, value) in [("deck", "31"), ("hand", "42")] {
        let module = app.join("modules").join(name);
        fs::create_dir_all(&module).unwrap();
        fs::write(
            module.join("module.contract"),
            "module:\n  read value() -> number\n",
        )
        .unwrap();
        fs::write(
            module.join("app.rs"),
            r#"#[derive(Default)]
struct App;
exact_app::export!(App: value; score);
impl App {
    async fn value(&self) -> Result<f64, exact_app::Error> { Ok(score()) }
}
fn score() -> f64 { POINTS.0 }
"#
            .replace("POINTS", value),
        )
        .unwrap();
    }
    for args in [&["test"][..], &["test", "web"]] {
        assert_all_tests_passed(&exact(args, app), &args.join(" "));
    }
}

#[path = "app_code_streams.rs"]
mod streams;

#[cfg(all(windows, target_env = "msvc"))]
#[test]
#[ignore = "starts two Windows hosts on private desktops"]
fn msvc_accepts_rust_and_swift_beside_c() {
    use exact_library_build::Language;
    for (lang, source) in [
        (
            Language::Rust,
            r#"#[derive(Default)]
struct Game;
exact_app::export!(Game: player);
impl Game {
    async fn player(&self) -> Result<String, exact_app::Error> {
        Ok("Player 17".into())
    }
}
"#,
        ),
        (
            Language::Swift,
            r#"import ExactApp

final class Game {
  func player() -> String { "Player 17" }
}

let exactApp = exactExport(Game.self, "player")
"#,
        ),
    ] {
        if !exact_library_build::test_compiler(lang) {
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        let module = app.join("modules/deck");
        fs::create_dir_all(&module).unwrap();
        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"dev.exact.cards","name":"Cards"},"packages":["local/deck"]}"#,
        )
        .unwrap();
        fs::write(
            module.join("module.contract"),
            "module:\n  read deal() -> string\n",
        )
        .unwrap();
        fs::write(
            module.join("app.c"),
            r#"#include "exact_types.h"
typedef struct { int unused; } App;
static void deal(App *app, exact_call *call) {
    exact_answer_deal(call, (exact_str){(const uint8_t*)"Deck 31", 7});
}
EXACT_EXPORT(App, deal);
"#,
        )
        .unwrap();
        fs::write(app.join(lang.file_name()), source).unwrap();
        fs::write(
            app.join("app.contract"),
            r#"use deal from "local/deck"
component App:
  resource name = player() as shape string
  resource first = deal() as shape string
  view:
    column:
      text name testId="name"
      text first testId="first"
"#,
        )
        .unwrap();
        fs::write(
            app.join("app.test.contract"),
            r#"test "both libraries":
  expect text "name" == "Player 17"
  expect text "first" == "Deck 31"
"#,
        )
        .unwrap();
        assert_all_tests_passed(&exact(&["test", "windows"], app), lang.file_name());
    }
}
