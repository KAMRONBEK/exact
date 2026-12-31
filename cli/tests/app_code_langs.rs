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
#[ignore = "compiles app.aln and app.rs for hostless and Chrome exact test"]
fn alien_guide_example_and_mixed_rust_alien_ts_pass_hostless_and_web() {
    if !exact_library_build::test_compiler(exact_library_build::Language::Alien) {
        return;
    }
    // 1. Checked example from `docs/site/pages/alien.md` (Trips app with IBSL TripTable).
    let guide = tempfile::tempdir().unwrap();
    fs::write(
        guide.path().join("app.json"),
        r#"{"name":"Trips","app":{"id":"com.example.trips.alien","name":"Trips"}}"#,
    )
    .unwrap();
    fs::write(guide.path().join("app.contract"), TRIPS_CONTRACT).unwrap();
    fs::write(
        guide.path().join("app.aln"),
        r#"(import exact_app)
(import exact_types)

(def exact-sources () -> str "trips, summarize, addTrip")

(def- push-added ((b TripBuilder) (xs (list Trip))) -> bool !ffi
  (if (null xs)
    t
    (if (Trip-builder-push b (car xs))
      (push-added b (cdr xs))
      nil)))

(def trips () -> Task (!ffi !dyn)
  (task-do
    (added <- (state-get))
    (let b (Trip-builder-new))
    (if (and (Trip-builder-push b (make-Trip "Harbor" 4.0 14.0))
             (Trip-builder-push b (make-Trip "Forest" 18.0 52.0))
             (push-added b (reverse added)))
      (let ((tbl (Trip-builder-finish b)))
        (if (null tbl)
          (task-fail "E_TABLE" "build failed")
          (task-ok tbl)))
      (task-fail "E_TABLE" "push failed"))))

(def- summarize-loop ((r TripRows) (least f64) (i i64) (n i64)
                      (cnt f64) (km f64) (best f64) (fastest str)) -> Summary !ffi
  (if (>= i n)
    (make-Summary cnt km fastest)
    (let ((d (Trip-rows-km r i)))
      (if (f64>= d least)
        (let ((speed (f64/ d (Trip-rows-minutes r i))))
          (if (f64> speed best)
            (summarize-loop r least (+ i 1) n (f64+ cnt 1.0) (f64+ km d) speed (Trip-rows-name r i))
            (summarize-loop r least (+ i 1) n (f64+ cnt 1.0) (f64+ km d) best fastest)))
        (summarize-loop r least (+ i 1) n cnt km best fastest)))))

(def summarize ((table TripTable) (least f64)) -> Task !ffi
  (let ((r (Trip-table-open table)))
    (task-ok (summarize-loop r least 0 (Trip-rows-len r) 0.0 0.0 0.0 "none"))))

(def add-trip ((name str) (km f64)) -> Task
  (let ((clean (str-trim name)))
    (if (= (len clean) 0)
      (task-fail "E_EMPTY" "A name is required")
      (task-do
        (added <- (state-get))
        (state-set (cons (make-Trip clean km 30.0) added))
        (task-ok (make-Saved clean))))))
"#,
    )
    .unwrap();
    fs::write(guide.path().join("app.test.contract"), TRIPS_TEST).unwrap();
    let hostless = exact(&["test"], guide.path());
    assert_all_tests_passed(&hostless, "Alien guide hostless");
    let web = exact(&["test", "web"], guide.path());
    assert_all_tests_passed(&web, "Alien guide web");

    // 1b. Checked `task-race` example from `docs/site/pages/alien.md` (loser cancelled + on-drop runs).
    let race_dir = tempfile::tempdir().unwrap();
    fs::write(
        race_dir.path().join("app.json"),
        r#"{"app":{"id":"com.example.race.alien","name":"Race"},"grants":["net.fetch https://api.example.test"]}"#,
    )
    .unwrap();
    fs::write(
        race_dir.path().join("app.contract"),
        r#"component App:
  state active = false
  resource raced = fetchWithTimeout() when active as shape string else empty()
  resource dropped = dropCount() as shape number else empty()
  action go:
    active = true
  view:
    column:
      text raced testId="raced"
      text `${dropped}` testId="dropped"
      button "Go" press=go testId="go"
"#,
    )
    .unwrap();
    fs::write(
        race_dir.path().join("app.aln"),
        r#"(import exact_app)

(def exact-sources () -> str "fetchWithTimeout, dropCount")

(def app-init () -> i64 0)

(def- inc-drops () -> Task
  (task-do
    (n <- (state-get))
    (state-set (+ n 1))
    (refresh "dropCount")
    (task-ok nil)))

(def fetch-with-timeout () -> Task
  (task-race
    (task-on-drop
      (inc-drops)
      (task-do
        (rep <- (http-send (http-get "https://api.example.test/slow")))
        (task-ok (cat "reply:" (HttpReply-body rep)))))
    (task-do
      (sleep 20)
      (task-ok "timed-out"))))

(def drop-count () -> Task
  (task-do
    (n <- (state-get))
    (task-ok (f64 n))))
"#,
    )
    .unwrap();
    fs::write(
        race_dir.path().join("app.test.contract"),
        r#"test "task-race settles with timeout and runs loser task-on-drop":
  answer fetch "https://api.example.test/slow" with 200 "late"
  defer fetch "https://api.example.test/slow"
  tap "go"
  clock +30
  expect text "raced" == "timed-out"
  expect text "dropped" == "1"
"#,
    )
    .unwrap();
    let race_hostless = exact(&["test"], race_dir.path());
    assert_all_tests_passed(&race_hostless, "Alien guide task-race hostless");
    let race_web = exact(&["test", "web"], race_dir.path());
    assert_all_tests_passed(&race_web, "Alien guide task-race web");

    // 1c. Checked streams example from `docs/site/pages/alien.md` (latest + every streams).
    let stream_dir = tempfile::tempdir().unwrap();
    fs::write(
        stream_dir.path().join("app.json"),
        r#"{"app":{"id":"com.example.stream.alien","name":"Stream"}}"#,
    )
    .unwrap();
    fs::write(
        stream_dir.path().join("app.contract"),
        r#"type Price = { amount: number, currency: string }

component App:
  state active = false
  resource quote = prices() when active as shape Price
  resource tick = ticks() when active as shape number
  action start:
    active = true
  view:
    column:
      text `${quote.amount}:${quote.currency}` testId="quote"
      text `${tick}` testId="tick"
      button "Start" press=start testId="start"
"#,
    )
    .unwrap();
    fs::write(
        stream_dir.path().join("app.aln"),
        r#"(import exact_app)
(import exact_types)

(def exact-sources () -> str "prices, ticks")

(def prices () -> Task
  (task-do
    (stream-open-latest)
    (stream-send (make-Price 10.0 "USD"))
    (sleep 10)
    (stream-send (make-Price 25.0 "USD"))
    (stream-keep-open)
    (task-ok nil)))

(def- send-ticks ((cur i64) (end i64)) -> Task
  (if (> cur end)
    (task-ok nil)
    (task-do
      (stream-send (f64 cur))
      (send-ticks (+ cur 1) end))))

(def ticks () -> Task
  (task-do
    (stream-open-every 8)
    (send-ticks 1 4)
    (stream-end)
    (task-ok nil)))
"#,
    )
    .unwrap();
    fs::write(
        stream_dir.path().join("app.test.contract"),
        r#"test "Alien guide latest and every streams deliver values to the screen":
  tap "start"
  clock +30
  expect text "quote" == "25:USD"
  expect text "tick" == "4"
"#,
    )
    .unwrap();
    let stream_hostless = exact(&["test"], stream_dir.path());
    assert_all_tests_passed(&stream_hostless, "Alien guide streams hostless");
    let stream_web = exact(&["test", "web"], stream_dir.path());
    assert_all_tests_passed(&stream_web, "Alien guide streams web");

    // 2. Mixed Rust + Alien + TS in one app sharing an IBSL table across direct functions.
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.mix.rustalien","name":"MixRustAlien"}}"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"type Order = { price: number, active: bool }
type Total = { orders: number, amount: number }

component App:
  state least = 10
  resource fromRust = rustTag() as shape string else empty()
  resource fromAlien = alienTag() as shape string else empty()
  resource summary = summary(least) as shape string else empty()
  view:
    column:
      text fromRust testId="rust"
      text fromAlien testId="alien"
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
        dir.path().join("app.aln"),
        r#"(import exact_app)
(import exact_types)

(def exact-sources () -> str "alienTag")
(def exact-direct () -> str "alienTotal")

(def alien-tag () -> Task (task-ok "alien-ok"))

(def- total-loop ((r OrderRows) (least f64) (i i64) (n i64) (cnt f64) (amt f64)) -> Total !ffi
  (if (>= i n)
    (make-Total cnt amt)
    (let ((p (Order-rows-price r i)))
      (if (and (Order-rows-active r i) (f64>= p least))
        (total-loop r least (+ i 1) n (f64+ cnt 1.0) (f64+ amt p))
        (total-loop r least (+ i 1) n cnt amt)))))

(def alien-total ((rows OrderRows) (least f64)) -> Total !ffi
  (total-loop rows least 0 (Order-rows-len rows) 0.0 0.0))
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.ts"),
        r#"import { rust_count, alienTotal } from "exact:app";
import { table } from "exact:table";

export function summary(least: number): string {
  const orders = table.Order([
    { price: 25, active: true },
    { price: 5, active: true },
    { price: 40, active: false },
    { price: 30, active: true },
  ]);
  const n = rust_count(orders);
  const t = alienTotal(orders, least);
  return `${n}:${t.orders}:${t.amount}`;
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("app.test.contract"),
        r#"test "mixed Rust + Alien + TS sources and shared table direct calls":
  expect text "rust" == "rust-ok"
  expect text "alien" == "alien-ok"
  expect text "summary" == "3:2:55"
"#,
    )
    .unwrap();

    let hostless = exact(&["test"], dir.path());
    assert_all_tests_passed(&hostless, "mixed Rust+Alien+TS hostless");
    let web = exact(&["test", "web"], dir.path());
    assert_all_tests_passed(&web, "mixed Rust+Alien+TS web");

    // 3. Mixing two large-runtime languages (`app.kt` + `app.aln`) is refused by name (LLP 1279 D6).
    let clash = tempfile::tempdir().unwrap();
    fs::write(
        clash.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.mix.clash","name":"Clash"}}"#,
    )
    .unwrap();
    fs::write(
        clash.path().join("app.contract"),
        "component App:\n  resource a = a() as shape string\n  resource b = b() as shape string\n  view:\n    text a\n",
    )
    .unwrap();
    fs::write(
        clash.path().join("app.kt"),
        "class K { suspend fun a(): String = \"k\" }\nval exactApp = exactExport(::K, \"a\")\n",
    )
    .unwrap();
    fs::write(
        clash.path().join("app.aln"),
        "(import exact_app)\n(def exact-sources () -> str \"b\")\n(def b () -> Task (task-ok \"a\"))\n",
    )
    .unwrap();
    let refused = exact(&["check"], clash.path());
    assert_ne!(refused.exit_code, 0, "app.kt + app.aln must be refused");
    let msg = serde_json::to_string(&refused).unwrap_or_default();
    assert!(
        msg.contains("app.kt") && msg.contains("app.aln"),
        "refusal should name both files: {msg}"
    );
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
        (
            Language::Alien,
            r#"(import exact_app)
(def exact-sources () -> str "banner")
(def exact-direct () -> str "scale")
(def app-init () -> i64 0)
(def banner ((step f64)) -> Task
  (task-do
    (n0 <- (state-get))
    (let n (+ n0 1))
    (state-set n)
    (task-ok (cat "alien#" (number-to-string n) "@" (f64-int-str step)))))
(def scale ((value f64)) -> f64 (f64* value 10.0))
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
