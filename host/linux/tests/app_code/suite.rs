//! Shared desktop session test suite for compiled app code (`app.rs` and `app.c`, LLP 1279).
//! Included by both `host/linux/tests/app_code.rs` and `host/windows/tests/app_code.rs` so both
//! hosts test the exact same `fixture.rs` and `fixture.c` end to end.
use crate::exact_linux::{
    app_code::{AppCode, ScriptWithAppCode},
    Calls, Host, Http,
};
use exact_js_ts_build::{calls, direct::DirectSurface, PublicEnv};
use exact_library_build::{build_shared, direct, Host as BuildHost};
use exact_plan::Plan;
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

const FIXTURE_RS: &str = include_str!("fixture.rs");
const FIXTURE_C: &str = include_str!("fixture.c");

const APP_TS: &str = r#"import { best } from "exact:app";
import { table } from "exact:table";

export function orders(): { price: number; qty: number; active: boolean }[] {
    return [
        { price: 10, qty: 3, active: true },
        { price: 7, qty: 2, active: false },
        { price: 5, qty: 4, active: true },
    ];
}

export function directTotal(): number {
    return best(
        table.Order([
            { price: 10, qty: 2, active: true },
            { price: 4, qty: 5, active: true },
            { price: 50, qty: 1, active: false },
        ]),
        5,
    );
}
"#;

const CONTRACT_TEMPLATE: &str = r#"type Order = { price: number, qty: number, active: bool }

routes nav:
  home "/"
  detail "/detail"

component App:
  state runSlow = false
  state runSecond = false
  state runDrop = false
  state runBurst = false
  state runSpawn = false
  resource greet = greeting() as shape string else empty()
  resource second = fast() when runSecond as shape string else empty()
  resource held = slow("{HOLD_URL}") when runSlow as shape string else empty()
  resource dropped = slow("{DROP_URL}") when runDrop as shape string else empty()
  resource bursted = burst("{BASE_URL}", 200) when runBurst as shape number else empty()
  resource spawned = spawnBg("{SPAWN_URL}") when runSpawn as shape string else empty()
  resource rows = orders() as shape Order[] else empty()
  resource tableSum = sumOrders(rows) when rows.length > 0 as shape number else empty()
  resource directSum = directTotal() as shape number else empty()
  mutation writeCall as shape string
  mutation denyCall as shape number
  derive writeErr = match failure(writeCall) { case some(f) => f.code, case none => "none" }
  derive denyErr = match failure(denyCall) { case some(f) => f.code, case none => "none" }
  action startSlow:
    runSlow = true
  action startSecond:
    runSecond = true
  action startDrop:
    runDrop = true
  action stopDrop:
    runDrop = false
  action startBurst:
    runBurst = true
  action startSpawn:
    runSpawn = true
  action triggerWritePanic:
    send writeCall = writeThenPanic("{WRITE_URL}", "once-only")
  action triggerDenied:
    send denyCall = denied("{DENIED_URL}")
  action goDetail:
    nav = open(nav, path("detail"))
  view:
    column:
      if top(nav).name == "home":
        column:
          text `greet:${greet}` testId="greet"
          text `second:${second}` testId="second"
          text `held:${pending(held) ? "pending" : held}` testId="held"
          text `dropped:${pending(dropped) ? "pending" : dropped}` testId="dropped"
          text `burst:${bursted}` testId="burst"
          text `spawn:${spawned}` testId="spawn"
          text `table:${tableSum}` testId="table"
          text `direct:${directSum}` testId="direct"
          text `writeErr:${writeErr}` testId="writeErr"
          text `denyErr:${denyErr}` testId="denyErr"
          button press=startSlow testId="start-slow":
            text "StartSlow"
          button press=startSecond testId="start-second":
            text "StartSecond"
          button press=startDrop testId="start-drop":
            text "StartDrop"
          button press=stopDrop testId="stop-drop":
            text "StopDrop"
          button press=startBurst testId="start-burst":
            text "StartBurst"
          button press=startSpawn testId="start-spawn":
            text "StartSpawn"
          button press=triggerWritePanic testId="write-panic":
            text "WritePanic"
          button press=triggerDenied testId="denied":
            text "Denied"
          button press=goDetail testId="go-detail":
            text "GoDetail"
      if top(nav).name == "detail":
        text "on-detail" testId="detail"
"#;

const LANG_CONTRACT: &str = r#"type Item = { id: number, active: bool, label: string }
type Chunk = { id: number, body: string }

component App:
  state runLarge = false
  resource items = makeItems(3, "desk") as shape Item[] else empty()
  resource echoed = echoItems(items) when items.length > 0 as shape Item[] else empty()
  resource summary = sumItems(echoed) when echoed.length > 0 as shape string else empty()
  resource kept = keepItems(items) when items.length > 0 as shape string else empty()
  resource read = readKept() when kept == "kept" as shape string else empty()
  resource directVal = directCheck() as shape number else empty()
  resource large = makeLarge(17) when runLarge as shape Chunk[] else empty()
  resource largeOut = measureLarge(large) when large.length > 0 as shape string else empty()
  action startLarge:
    runLarge = true
  view:
    column:
      text summary testId="summary"
      text read testId="kept"
      text `direct:${directVal}` testId="direct"
      text largeOut testId="large"
      button press=startLarge testId="start-large":
        text "Large"
"#;

const LANG_APP_TS: &str = r#"import { scaleItems } from "exact:app";
import { table } from "exact:table";

export function directCheck(): number {
    return scaleItems(
        table.Item([
            { id: 2, active: true, label: "a" },
            { id: 3, active: false, label: "b" },
            { id: 5, active: true, label: "c" },
        ]),
        10,
    );
}
"#;

const LANG_C_SRC: &str = r#"#include "exact_types.h"

#define ONE_MIB (1024u * 1024u)

typedef struct {
    ItemTable held;
} App;

static void app_close(App *app) {
    ItemTable_release(&app->held);
}

static void makeItems(App *app, exact_call *call, double count, exact_str tag) {
    (void)app;
    size_t n = count > 0.0 ? (size_t)count : 0u;
    ItemBuilder b;
    ItemBuilder_init(&b, n);
    for (size_t i = 0; i < n; i++) {
        exact_buf lbl;
        exact_buf_init(&lbl);
        exact_buf_append(&lbl, tag.data, tag.len);
        exact_buf_push(&lbl, '-');
        exact_buf_fmt_u64(&lbl, (uint64_t)i);
        Item row = { (double)i, (i % 2u) == 0u, exact_buf_as_str(&lbl) };
        ItemBuilder_push(&b, &row);
        exact_buf_free(&lbl);
    }
    ItemTable t = ItemBuilder_finish(&b);
    exact_answer_makeItems(call, t);
    ItemTable_release(&t);
}

static void echoItems(App *app, exact_call *call, ItemTable items) {
    (void)app;
    exact_answer_echoItems(call, items);
}

static void sumItems(App *app, exact_call *call, ItemTable items) {
    (void)app;
    ItemRows rows = ItemTable_rows(items);
    int64_t sum = 0;
    for (size_t i = 0; i < rows.len; i++) sum += (int64_t)ItemRow_id(ItemRows_get(rows, i));
    exact_str first = rows.len > 0 ? ItemRow_label(ItemRows_get(rows, 0)) : exact_str_lit("");
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_cstr(&out, "c:");
    exact_buf_fmt_u64(&out, (uint64_t)rows.len);
    exact_buf_push(&out, ':');
    exact_buf_fmt_i64(&out, sum);
    exact_buf_push(&out, ':');
    exact_buf_append(&out, first.data, first.len);
    exact_answer_sumItems(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}

static void keepItems(App *app, exact_call *call, ItemTable items) {
    ItemTable_release(&app->held);
    app->held = ItemTable_retain(items);
    exact_answer_keepItems(call, exact_str_lit("kept"));
}

static void readKept(App *app, exact_call *call) {
    ItemRows rows = ItemTable_rows(app->held);
    int64_t sum = 0;
    for (size_t i = 0; i < rows.len; i++) sum += (int64_t)ItemRow_id(ItemRows_get(rows, i));
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_fmt_u64(&out, (uint64_t)rows.len);
    exact_buf_push(&out, ':');
    exact_buf_fmt_i64(&out, sum);
    exact_answer_readKept(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}

static void makeLarge(App *app, exact_call *call, double count) {
    (void)app;
    size_t n = count > 0.0 ? (size_t)count : 0u;
    ChunkBuilder b;
    ChunkBuilder_init(&b, n);
    char *body = (char *)malloc(ONE_MIB);
    for (size_t i = 0; i < n; i++) {
        memset(body, (int)('A' + (i % 26u)), ONE_MIB);
        Chunk row = { (double)i, { body, ONE_MIB } };
        ChunkBuilder_push(&b, &row);
    }
    free(body);
    ChunkTable t = ChunkBuilder_finish(&b);
    exact_answer_makeLarge(call, t);
    ChunkTable_release(&t);
}

static void measureLarge(App *app, exact_call *call, ChunkTable chunks) {
    (void)app;
    ChunkRows rows = ChunkTable_rows(chunks);
    int64_t id_sum = 0;
    uint64_t bytes = 0;
    for (size_t i = 0; i < rows.len; i++) {
        ChunkRow r = ChunkRows_get(rows, i);
        id_sum += (int64_t)ChunkRow_id(r);
        exact_str b = ChunkRow_body(r);
        bytes += (uint64_t)b.len;
    }
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_fmt_i64(&out, id_sum);
    exact_buf_push(&out, ':');
    exact_buf_fmt_u64(&out, bytes);
    exact_buf_cstr(&out, ":ok");
    exact_answer_measureLarge(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}

static double scaleItems(ItemRows rows, double factor) {
    double sum = 0.0;
    for (size_t i = 0; i < rows.len; i++) {
        ItemRow r = ItemRows_get(rows, i);
        if (ItemRow_active(r)) sum += ItemRow_id(r);
    }
    return sum * factor;
}

EXACT_EXPORT_APP(App, NULL, app_close, makeItems, echoItems, sumItems, keepItems, readKept, makeLarge, measureLarge);
EXACT_EXPORT_DIRECT(scaleItems);
"#;

const LANG_CPP_SRC: &str = r#"#include "exact_types.hpp"
#include <algorithm>
#include <thread>

struct App {
    exact::Table<Item> held;
    std::thread worker;

    ~App() {
        if (worker.joinable()) worker.join();
    }

    exact::Task<exact::Table<Item>> makeItems(double count, std::string tag) {
        size_t n = count > 0.0 ? static_cast<size_t>(count) : 0u;
        exact::TableBuilder<Item> b(n);
        for (size_t i = 0; i < n; i++) {
            b.push(Item{ static_cast<double>(i), (i % 2u) == 0u, tag + "-" + std::to_string(i) });
        }
        co_return co_await b.finish();
    }

    exact::Task<exact::Table<Item>> echoItems(exact::Table<Item> items) {
        co_return items;
    }

    exact::Task<std::string> sumItems(exact::Table<Item> items) {
        co_return items.rows([](exact::Rows<Item> rows) {
            long long sum = 0;
            for (auto r : rows) sum += static_cast<long long>(r.id());
            std::string first = rows.empty() ? std::string() : std::string(rows[0].label());
            return "cpp:" + std::to_string(rows.size()) + ":" + std::to_string(sum) + ":" + first;
        });
    }

    exact::Task<std::string> keepItems(exact::Table<Item> items) {
        held = items;
        if (worker.joinable()) worker.join();
        exact::Table<Item> bg = items;
        worker = std::thread([bg = std::move(bg)]() {
            bg.rows([](exact::Rows<Item> rows) {
                volatile double acc = 0.0;
                for (auto r : rows) acc += r.id();
                (void)acc;
            });
        });
        co_return std::string("kept");
    }

    exact::Task<std::string> readKept() {
        co_return held.rows([](exact::Rows<Item> rows) {
            long long sum = 0;
            for (auto r : rows) sum += static_cast<long long>(r.id());
            return std::to_string(rows.size()) + ":" + std::to_string(sum);
        });
    }

    exact::Task<exact::Table<Chunk>> makeLarge(double count) {
        size_t n = count > 0.0 ? static_cast<size_t>(count) : 0u;
        exact::TableBuilder<Chunk> b(n);
        std::string body(1024u * 1024u, 'A');
        for (size_t i = 0; i < n; i++) {
            std::fill(body.begin(), body.end(), static_cast<char>('A' + (i % 26u)));
            b.push(Chunk{ static_cast<double>(i), body });
        }
        co_return co_await b.finish();
    }

    exact::Task<std::string> measureLarge(exact::Table<Chunk> chunks) {
        co_return chunks.rows([](exact::Rows<Chunk> rows) {
            long long id_sum = 0;
            size_t bytes = 0u;
            for (auto r : rows) {
                id_sum += static_cast<long long>(r.id());
                bytes += r.body().size();
            }
            return std::to_string(id_sum) + ":" + std::to_string(bytes) + ":ok";
        });
    }
};

static double scaleItems(exact::Rows<Item> rows, double factor) {
    double sum = 0.0;
    for (auto r : rows) {
        if (r.active()) sum += r.id();
    }
    return sum * factor;
}

EXACT_EXPORT(App, makeItems, echoItems, sumItems, keepItems, readKept, makeLarge, measureLarge);
EXACT_EXPORT_DIRECT(scaleItems);
"#;

const LANG_ZIG_SRC: &str = r#"const std = @import("std");
const exact = @import("exact_app");
const types = @import("exact_types");

pub const exact_sources = .{
    "makeItems", "echoItems", "sumItems", "keepItems", "readKept", "makeLarge", "measureLarge",
};
pub const exact_direct = .{"scaleItems"};

fn readWorker(tbl_in: exact.Table(types.Item)) void {
    var tbl = tbl_in;
    defer tbl.release();
    const rows = tbl.rows() catch return;
    var acc: f64 = 0.0;
    for (0..rows.len()) |i| acc += rows.get(i).id();
    std.mem.doNotOptimizeAway(&acc);
}

pub const App = struct {
    held: ?exact.Table(types.Item) = null,
    worker: ?std.Thread = null,

    pub fn deinit(self: *App, _: std.mem.Allocator) void {
        if (self.worker) |w| {
            w.join();
            self.worker = null;
        }
        if (self.held) |*h| {
            h.release();
            self.held = null;
        }
    }

    pub fn makeItems(_: *App, call: *exact.Call, count: f64, tag: []const u8) void {
        const n: usize = @intFromFloat(count);
        const arena = call.turnAllocator();
        var b = exact.TableBuilder(types.Item).init(arena);
        defer b.deinit();
        for (0..n) |i| {
            const lbl = std.fmt.allocPrint(arena, "{s}-{d}", .{ tag, i }) catch return;
            b.push(.{ .id = @floatFromInt(i), .active = (i % 2) == 0, .label = lbl }) catch return;
        }
        var t = b.finish() catch return;
        defer t.release();
        call.answer(t);
    }

    pub fn echoItems(_: *App, call: *exact.Call, items: exact.Table(types.Item)) void {
        call.answer(items);
    }

    pub fn sumItems(_: *App, call: *exact.Call, items: exact.Table(types.Item)) void {
        const rows = items.rows() catch return;
        var sum: i64 = 0;
        for (0..rows.len()) |i| sum += @intFromFloat(rows.get(i).id());
        const first = if (rows.len() > 0) rows.get(0).label() else "";
        const out = std.fmt.allocPrint(
            call.turnAllocator(),
            "zig:{d}:{d}:{s}",
            .{ rows.len(), sum, first },
        ) catch return;
        call.answer(out);
    }

    pub fn keepItems(self: *App, call: *exact.Call, items: exact.Table(types.Item)) void {
        if (self.held) |*old| old.release();
        self.held = items.retain();
        if (self.worker) |w| {
            w.join();
            self.worker = null;
        }
        const bg = items.retain();
        self.worker = std.Thread.spawn(.{}, readWorker, .{bg}) catch blk: {
            var drop_bg = bg;
            drop_bg.release();
            break :blk null;
        };
        call.answer("kept");
    }

    pub fn readKept(self: *App, call: *exact.Call) void {
        const held = self.held orelse return;
        const rows = held.rows() catch return;
        var sum: i64 = 0;
        for (0..rows.len()) |i| sum += @intFromFloat(rows.get(i).id());
        const out = std.fmt.allocPrint(call.turnAllocator(), "{d}:{d}", .{ rows.len(), sum }) catch return;
        call.answer(out);
    }

    pub fn makeLarge(_: *App, call: *exact.Call, count: f64) void {
        const n: usize = @intFromFloat(count);
        const arena = call.turnAllocator();
        const body = arena.alloc(u8, 1024 * 1024) catch return;
        var b = exact.TableBuilder(types.Chunk).init(arena);
        defer b.deinit();
        for (0..n) |i| {
            @memset(body, @as(u8, 'A') + @as(u8, @intCast(i % 26)));
            b.push(.{ .id = @floatFromInt(i), .body = body }) catch return;
        }
        var t = b.finish() catch return;
        defer t.release();
        call.answer(t);
    }

    pub fn measureLarge(_: *App, call: *exact.Call, chunks: exact.Table(types.Chunk)) void {
        const rows = chunks.rows() catch return;
        var id_sum: i64 = 0;
        var bytes: usize = 0;
        for (0..rows.len()) |i| {
            const r = rows.get(i);
            id_sum += @intFromFloat(r.id());
            bytes += r.body().len;
        }
        const out = std.fmt.allocPrint(call.turnAllocator(), "{d}:{d}:ok", .{ id_sum, bytes }) catch return;
        call.answer(out);
    }
};

pub fn scaleItems(rows: exact.Rows(types.Item), factor: f64) f64 {
    var sum: f64 = 0.0;
    for (0..rows.len()) |i| {
        const r = rows.get(i);
        if (r.active()) sum += r.id();
    }
    return sum * factor;
}
"#;

const LANG_LASER_SRC: &str = "use exact_app\nuse exact_types\nuse text\n\nconst EXACT_SOURCES = \"makeItems, echoItems, sumItems, keepItems, readKept, makeLarge, measureLarge\"\nconst EXACT_DIRECT = \"scaleItems\"\n\nrecord App:\n\theld: ItemTable\n\nfn makeItems(edit app: App, call: u64, count: f64, tag: u8[]):\n\tlet n = u32(count)\n\tvar b = ItemBuilder_new()\n\tfor i in 0..<n:\n\t\tvar lbl: u8[+]\n\t\tlbl.add_all(tag)\n\t\tlbl.add(45)\n\t\tlbl.add_number(i)\n\t\tItemBuilder_push(edit b, Item(id: f64(i), active: (i % 2) == 0, label: take(edit lbl))) else:\n\t\t\tItemBuilder_free(b)\n\t\t\texact_fail(call, \"E_TABLE\", \"push\")\n\t\t\treturn\n\tlet t = ItemBuilder_finish(b) else:\n\t\texact_fail(call, \"E_TABLE\", \"finish\")\n\t\treturn\n\tanswer_makeItems(call, t)\n\tItemTable_release(t)\n\nfn echoItems(edit app: App, call: u64, items: ItemTable):\n\tanswer_echoItems(call, items)\n\nfn sumItems(edit app: App, call: u64, items: ItemTable):\n\tlet rows = ItemTable_open(items) else:\n\t\texact_fail(call, \"E_TABLE\", \"open\")\n\t\treturn\n\tlet n = ItemRows_len(rows)\n\tvar sum: i64 = 0\n\tfor i in 0..<n:\n\t\tsum += i64(ItemRows_id(rows, i))\n\tvar first = str(\"\")\n\tif n > 0: first = ItemRows_label(rows, 0)\n\tvar out: u8[+]\n\tout.add_all(\"laser:\")\n\tout.add_number(n)\n\tout.add(58)\n\tout.add_number(sum)\n\tout.add(58)\n\tout.add_all(first)\n\tanswer_sumItems(call, out)\n\nfn keepItems(edit app: App, call: u64, items: ItemTable):\n\tItemTable_release(app.held)\n\tapp.held = ItemTable_retain(items)\n\tanswer_keepItems(call, \"kept\")\n\nfn readKept(edit app: App, call: u64):\n\tlet rows = ItemTable_open(app.held) else:\n\t\texact_fail(call, \"E_TABLE\", \"open\")\n\t\treturn\n\tlet n = ItemRows_len(rows)\n\tvar sum: i64 = 0\n\tfor i in 0..<n:\n\t\tsum += i64(ItemRows_id(rows, i))\n\tvar out: u8[+]\n\tout.add_number(n)\n\tout.add(58)\n\tout.add_number(sum)\n\tanswer_readKept(call, out)\n\nfn makeLarge(edit app: App, call: u64, count: f64):\n\tlet n = u32(count)\n\tvar b = ChunkBuilder_new()\n\tfor i in 0..<n:\n\t\tlet ch = u8(65 + (i % 26))\n\t\tvar body: u8[+]\n\t\tbody.add_many(1048576, ch)\n\t\tChunkBuilder_push(edit b, Chunk(id: f64(i), body: take(edit body))) else:\n\t\t\tChunkBuilder_free(b)\n\t\t\texact_fail(call, \"E_TABLE\", \"push\")\n\t\t\treturn\n\tlet t = ChunkBuilder_finish(b) else:\n\t\texact_fail(call, \"E_TABLE\", \"finish\")\n\t\treturn\n\tanswer_makeLarge(call, t)\n\tChunkTable_release(t)\n\nfn measureLarge(edit app: App, call: u64, chunks: ChunkTable):\n\tlet rows = ChunkTable_open(chunks) else:\n\t\texact_fail(call, \"E_TABLE\", \"open\")\n\t\treturn\n\tvar id_sum: i64 = 0\n\tvar bytes: u64 = 0\n\tfor i in 0..<ChunkRows_len(rows):\n\t\tid_sum += i64(ChunkRows_id(rows, i))\n\t\tbytes += u64(ChunkRows_body(rows, i).len)\n\tvar out: u8[+]\n\tout.add_number(id_sum)\n\tout.add(58)\n\tout.add_number(bytes)\n\tout.add_all(\":ok\")\n\tanswer_measureLarge(call, out)\n\nfn scaleItems(rows: ItemRows, factor: f64) -> f64:\n\tvar sum: f64 = 0.0\n\tfor i in 0..<ItemRows_len(rows):\n\t\tif ItemRows_active(rows, i): sum += ItemRows_id(rows, i)\n\treturn sum * factor\n";

const LANG_ALIEN_SRC: &str = include_str!("alien_src.aln");

const LANG_BLOOD_SRC: &str = r#"namespace app

pub const EXACT_SOURCES: str = "makeItems, echoItems, sumItems, keepItems, readKept, makeLarge, measureLarge"
pub const EXACT_DIRECT: str = "scaleItems"

pub struct App { pub held: exact_types.ItemTable }
pub fn app_init() -> App { App { held: exact_types.ItemTable { handle: 0 } } }

pub fn makeItems(mut app: App, call: exact.Call, count: f64, tag: str) needs { exact.Host } {
    let n: u32 = if count > 0.0 { count.to_u32() } else { 0 }
    let b = exact_types.ItemBuilder_new()
    let i: u32 = 0
    while i < n {
        try {
            exact_types.ItemBuilder_push(mut b, exact_types.Item { id: i.to_f64(), active: (i % 2) == 0, label: "${tag}-${i}" })?
        } catch {
            e => { exact_types.ItemBuilder_free(b); exact.fail(call, e.code, e.message); return }
        }
        i = i + 1
    }
    let t = try { exact_types.ItemBuilder_finish(b)? } catch {
        e => { exact.fail(call, e.code, e.message); return }
    }
    exact_types.answer_makeItems(call, t)
    exact_types.ItemTable_release(t)
}

pub fn echoItems(mut app: App, call: exact.Call, items: exact_types.ItemTable) needs { exact.Host } {
    exact_types.answer_echoItems(call, items)
}

pub fn sumItems(mut app: App, call: exact.Call, items: exact_types.ItemTable) needs { exact.Host } {
    let rows = try { exact_types.ItemTable_open(items)? } catch {
        e => { exact.fail(call, e.code, e.message); return }
    }
    let n = exact_types.ItemRows_len(rows)
    let sum: i64 = 0
    let i: u32 = 0
    while i < n {
        sum = sum + exact_types.ItemRows_id(rows, i).to_i64()
        i = i + 1
    }
    let first = if n > 0 { exact_types.ItemRows_label(rows, 0) } else { "" }
    exact_types.answer_sumItems(call, "blood:${n}:${sum}:${first}")
}

pub fn keepItems(mut app: App, call: exact.Call, items: exact_types.ItemTable) needs { exact.Host } {
    if app.held.handle != 0 { exact_types.ItemTable_release(app.held) }
    app.held = exact_types.ItemTable_retain(items)
    exact_types.answer_keepItems(call, "kept")
}

pub fn readKept(mut app: App, call: exact.Call) needs { exact.Host } {
    let rows = try { exact_types.ItemTable_open(app.held)? } catch {
        e => { exact.fail(call, e.code, e.message); return }
    }
    let n = exact_types.ItemRows_len(rows)
    let sum: i64 = 0
    let i: u32 = 0
    while i < n {
        sum = sum + exact_types.ItemRows_id(rows, i).to_i64()
        i = i + 1
    }
    exact_types.answer_readKept(call, "${n}:${sum}")
}

pub fn makeLarge(mut app: App, call: exact.Call, count: f64) needs { exact.Host } {
    let n: u32 = if count > 0.0 { count.to_u32() } else { 0 }
    let b = exact_types.ChunkBuilder_new()
    let i: u32 = 0
    while i < n {
        let ch: u8 = (65 + (i % 26)).to_u8()
        let buf = std.bytes.Bytes.with_capacity(1048576)
        buf.resize(1048576, ch)
        try {
            exact_types.ChunkBuilder_push(mut b, exact_types.Chunk { id: i.to_f64(), body: buf.into_str_lossy() })?
        } catch {
            e => { exact_types.ChunkBuilder_free(b); exact.fail(call, e.code, e.message); return }
        }
        i = i + 1
    }
    let t = try { exact_types.ChunkBuilder_finish(b)? } catch {
        e => { exact.fail(call, e.code, e.message); return }
    }
    exact_types.answer_makeLarge(call, t)
    exact_types.ChunkTable_release(t)
}

pub fn measureLarge(mut app: App, call: exact.Call, chunks: exact_types.ChunkTable) needs { exact.Host } {
    let rows = try { exact_types.ChunkTable_open(chunks)? } catch {
        e => { exact.fail(call, e.code, e.message); return }
    }
    let n = exact_types.ChunkRows_len(rows)
    let id_sum: i64 = 0
    let bytes: u64 = 0
    let i: u32 = 0
    while i < n {
        id_sum = id_sum + exact_types.ChunkRows_id(rows, i).to_i64()
        bytes = bytes + exact_types.ChunkRows_body(rows, i).len()
        i = i + 1
    }
    exact_types.answer_measureLarge(call, "${id_sum}:${bytes}:ok")
}

pub fn scaleItems(rows: exact_types.ItemRows, factor: f64) -> f64 needs { exact.Host } {
    let sum: f64 = 0.0
    let n = exact_types.ItemRows_len(rows)
    let i: u32 = 0
    while i < n {
        if exact_types.ItemRows_active(rows, i) {
            sum = sum + exact_types.ItemRows_id(rows, i)
        }
        i = i + 1
    }
    sum * factor
}
"#;

fn run_lang_desktop_check(
    build_host: BuildHost,
    contract_target: &str,
    work_root: &Path,
    lib_name: &str,
    lang: &str,
    file: &str,
    source: &str,
) {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let manifest = serde_json::json!({
        "app": { "id": format!("dev.exact.desktop.{lang}"), "name": format!("Desktop-{lang}") }
    });
    std::fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    std::fs::write(app.join("app.contract"), LANG_CONTRACT).unwrap();
    std::fs::write(app.join(file), source).unwrap();
    std::fs::write(app.join("app.ts"), LANG_APP_TS).unwrap();

    let compiled = contract::CompileSession::new()
        .compile_path_ported_for_target(&app.join("app.contract"), contract_target)
        .unwrap();
    let contract::PortCompiled::Ordinary(plan, map) = compiled else {
        panic!("expected ordinary plan for {lang}");
    };
    let plans = contract::app_code_plans(app, Some(&plan), Some(contract_target)).unwrap();
    let lib_path = work_root.join(format!("lang_{lang}_{lib_name}"));
    build_shared(
        app,
        &workspace_root(),
        &work_root.join(format!("build-lang-{lang}")),
        build_host,
        exact_toolchain_api::TARGET,
        &manifest,
        Some(&plans),
        false,
        &lib_path,
    )
    .unwrap_or_else(|e| panic!("{lang} desktop build_shared failed: {e}"));

    let owned: Vec<String> = [
        "makeItems",
        "echoItems",
        "sumItems",
        "keepItems",
        "readKept",
        "makeLarge",
        "measureLarge",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let inspected = direct::inspect(app).unwrap();
    let surface = DirectSurface {
        tables: inspected.tables,
        functions: inspected.functions,
    };
    let decls = contract::typescript_exporting(&plan, None, &owned).unwrap();
    let env = PublicEnv::for_app(map.app_settings().unwrap(), map.api_bases().keys().cloned());
    let ibc = calls::compile_with_direct(
        app,
        &decls,
        &["directCheck".to_owned()],
        false,
        &env,
        Some(&surface),
    )
    .unwrap_or_else(|e| panic!("{lang} compile_with_direct failed: {e}"));

    let app_code = AppCode::open_file(
        &lib_path,
        None,
        &plan,
        false,
        crate::exact_linux::app_code::AppIdentity::new(&plan.app_id, false),
    )
    .unwrap_or_else(|e| panic!("{lang} desktop open_file failed: {e}"));
    let carrier = ScriptWithAppCode::open(app_code, plan.clone(), ibc, ())
        .unwrap_or_else(|e| panic!("{lang} ScriptWithAppCode::open failed: {e}"));
    let (tx, rx) = mpsc::channel();
    let mut host = Host::boot(plan, "/", carrier, (), (800, 600)).unwrap();
    host.wake_with(Box::new(move || {
        let _ = tx.send(());
    }));

    let want_summary = format!("{lang}:3:3:desk-0");
    wait_until(
        &mut host,
        &rx,
        &format!("{lang} tables + keep_table + direct"),
        |h| {
            text_of(h, "summary").as_deref() == Some(want_summary.as_str())
                && text_of(h, "kept").as_deref() == Some("3:3")
                && text_of(h, "direct").as_deref() == Some("direct:70")
        },
    );

    press_test_id(&mut host, "start-large");
    wait_until(
        &mut host,
        &rx,
        &format!("{lang} large_table >16 MiB"),
        |h| text_of(h, "large").as_deref() == Some("136:17825792:ok"),
    );
    eprintln!("desktop suite OK: {lang} (tables, keep_table, large_table >16 MiB, direct)");
}

const C_CONTRACT: &str = r#"component App:
  resource msg = hello() as shape string else empty()
  view:
    text msg testId="c-msg"
"#;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .canonicalize()
        .unwrap()
}

fn text_of<C: Calls, H: Http>(host: &Host<C, H>, test_id: &str) -> Option<String> {
    host.text(test_id)
}

fn wait_until<C: Calls, H: Http>(
    host: &mut Host<C, H>,
    wakes: &mpsc::Receiver<()>,
    what: &str,
    mut done: impl FnMut(&Host<C, H>) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        host.settle().unwrap();
        host.frame().unwrap();
        if done(host) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}: greet={:?} second={:?} held={:?} dropped={:?} table={:?} direct={:?} writeErr={:?} denyErr={:?} detail={:?} c-msg={:?}",
            text_of(host, "greet"),
            text_of(host, "second"),
            text_of(host, "held"),
            text_of(host, "dropped"),
            text_of(host, "table"),
            text_of(host, "direct"),
            text_of(host, "writeErr"),
            text_of(host, "denyErr"),
            text_of(host, "detail"),
            text_of(host, "c-msg"),
        );
        let _ = wakes.recv_timeout(Duration::from_millis(50));
    }
}

fn press_test_id<C: Calls, H: Http>(host: &mut Host<C, H>, test_id: &str) {
    let id = host
        .find(test_id)
        .unwrap_or_else(|| panic!("missing testId {test_id}"));
    host.press(id).unwrap();
    host.settle().unwrap();
    host.frame().unwrap();
}

struct TestServer {
    addr: SocketAddr,
    writes: Arc<AtomicUsize>,
    burst_conns: Arc<AtomicUsize>,
    spawn_seen: Arc<AtomicBool>,
    hold_release: Arc<Mutex<Option<mpsc::Sender<()>>>>,
    hold_seen: Arc<AtomicBool>,
    drop_seen: Arc<AtomicBool>,
    drop_closed: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl TestServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let writes = Arc::new(AtomicUsize::new(0));
        let burst_conns = Arc::new(AtomicUsize::new(0));
        let spawn_seen = Arc::new(AtomicBool::new(false));
        let hold_seen = Arc::new(AtomicBool::new(false));
        let drop_seen = Arc::new(AtomicBool::new(false));
        let drop_closed = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<()>();
        let hold_rx = Arc::new(Mutex::new(Some(rx)));
        let hold_release = Arc::new(Mutex::new(Some(tx)));

        let s_writes = writes.clone();
        let s_burst_conns = burst_conns.clone();
        let s_spawn_seen = spawn_seen.clone();
        let s_hold_seen = hold_seen.clone();
        let s_drop_seen = drop_seen.clone();
        let s_drop_closed = drop_closed.clone();
        let s_stop = stop.clone();

        thread::spawn(move || {
            while !s_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let writes = s_writes.clone();
                        let burst_conns = s_burst_conns.clone();
                        let spawn_seen = s_spawn_seen.clone();
                        let hold_seen = s_hold_seen.clone();
                        let drop_seen = s_drop_seen.clone();
                        let drop_closed = s_drop_closed.clone();
                        let hold_rx = hold_rx.clone();
                        let stop = s_stop.clone();
                        thread::spawn(move || {
                            handle_conn(
                                &mut stream,
                                writes,
                                burst_conns,
                                spawn_seen,
                                hold_seen,
                                drop_seen,
                                drop_closed,
                                hold_rx,
                                stop,
                            );
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            addr,
            writes,
            burst_conns,
            spawn_seen,
            hold_release,
            hold_seen,
            drop_seen,
            drop_closed,
            stop,
        }
    }

    fn release_hold(&self) {
        if let Some(tx) = self.hold_release.lock().unwrap().take() {
            let _ = tx.send(());
        }
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.release_hold();
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_conn(
    stream: &mut TcpStream,
    writes: Arc<AtomicUsize>,
    burst_conns: Arc<AtomicUsize>,
    spawn_seen: Arc<AtomicBool>,
    hold_seen: Arc<AtomicBool>,
    drop_seen: Arc<AtomicBool>,
    drop_closed: Arc<AtomicBool>,
    hold_rx: Arc<Mutex<Option<mpsc::Receiver<()>>>>,
    stop: Arc<AtomicBool>,
) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut counted_burst = false;
    let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
    loop {
        let mut first = String::new();
        match std::io::BufRead::read_line(&mut reader, &mut first) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let mut content_len = 0usize;
        loop {
            let mut line = String::new();
            match std::io::BufRead::read_line(&mut reader, &mut line) {
                Ok(0) | Err(_) => return,
                Ok(_) => {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = trimmed.split_once(':') {
                        if k.eq_ignore_ascii_case("content-length") {
                            content_len = v.trim().parse().unwrap_or(0);
                        }
                    }
                }
            }
        }
        if content_len > 0 {
            let mut body = vec![0u8; content_len];
            if reader.read_exact(&mut body).is_err() {
                return;
            }
        }
        let path = first.split_whitespace().nth(1).unwrap_or("/");
        match path {
            "/hold" => {
                hold_seen.store(true, Ordering::SeqCst);
                if let Some(rx) = hold_rx.lock().unwrap().take() {
                    let _ = rx.recv_timeout(Duration::from_secs(10));
                }
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\nreleased",
                );
                return;
            }
            "/drop" => {
                drop_seen.store(true, Ordering::SeqCst);
                let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
                let deadline = Instant::now() + Duration::from_secs(10);
                let mut probe = [0u8; 16];
                while Instant::now() < deadline && !stop.load(Ordering::Relaxed) {
                    match stream.read(&mut probe) {
                        Ok(0) => {
                            drop_closed.store(true, Ordering::SeqCst);
                            return;
                        }
                        Err(e)
                            if matches!(
                                e.kind(),
                                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                            ) => {}
                        Err(_) => {
                            drop_closed.store(true, Ordering::SeqCst);
                            return;
                        }
                        Ok(_) => {}
                    }
                }
                return;
            }
            "/write" => {
                writes.fetch_add(1, Ordering::SeqCst);
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\nConnection: close\r\n\r\nwritten",
                );
                return;
            }
            "/spawn" => {
                spawn_seen.store(true, Ordering::SeqCst);
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                );
                return;
            }
            p if p.starts_with("/burst/") => {
                if !counted_burst {
                    counted_burst = true;
                    burst_conns.fetch_add(1, Ordering::SeqCst);
                }
                if stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                    .is_err()
                {
                    return;
                }
            }
            _ => {
                let _ = stream.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                return;
            }
        }
    }
}

pub fn run_desktop_session(
    build_host: BuildHost,
    contract_target: &str,
    admit_hook: impl Fn(&Plan, &ScriptWithAppCode<()>),
) {
    let server = TestServer::start();
    let denied_server = TcpListener::bind("127.0.0.1:0").unwrap();
    let denied_addr = denied_server.local_addr().unwrap();

    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let manifest_json = serde_json::json!({
        "app": { "id": "dev.exact.desktoptest", "name": "DesktopTest" },
        "grants": [format!("net.fetch http://{}", server.addr)]
    });
    std::fs::write(
        app.join("app.json"),
        serde_json::to_string_pretty(&manifest_json).unwrap(),
    )
    .unwrap();
    let contract_src = CONTRACT_TEMPLATE
        .replace("{BASE_URL}", &format!("http://{}", server.addr))
        .replace("{HOLD_URL}", &format!("http://{}/hold", server.addr))
        .replace("{DROP_URL}", &format!("http://{}/drop", server.addr))
        .replace("{SPAWN_URL}", &format!("http://{}/spawn", server.addr))
        .replace("{WRITE_URL}", &format!("http://{}/write", server.addr))
        .replace("{DENIED_URL}", &format!("http://{denied_addr}/secret"));
    std::fs::write(app.join("app.contract"), &contract_src).unwrap();
    std::fs::write(app.join("app.rs"), FIXTURE_RS).unwrap();
    std::fs::write(app.join("app.ts"), APP_TS).unwrap();

    let compiled = contract::CompileSession::new()
        .compile_path_ported_for_target(&app.join("app.contract"), contract_target)
        .unwrap();
    let contract::PortCompiled::Ordinary(plan, map) = compiled else {
        panic!("expected ordinary plan");
    };

    let plans = contract::app_code_plans(app, Some(&plan), Some(contract_target)).unwrap();
    let work = tempfile::tempdir().unwrap();
    let lib_name = exact_library_build::library_file(build_host);
    let lib_path = work.path().join(lib_name);
    build_shared(
        app,
        &workspace_root(),
        &work.path().join("build"),
        build_host,
        exact_toolchain_api::TARGET,
        &manifest_json,
        Some(&plans),
        false,
        &lib_path,
    )
    .unwrap();

    let owned = vec![
        "greeting".to_owned(),
        "slow".to_owned(),
        "fast".to_owned(),
        "burst".to_owned(),
        "spawnBg".to_owned(),
        "writeThenPanic".to_owned(),
        "sumOrders".to_owned(),
        "denied".to_owned(),
    ];
    let inspected = direct::inspect(app).unwrap();
    let surface = DirectSurface {
        tables: inspected.tables,
        functions: inspected.functions,
    };
    let decls = contract::typescript_exporting(&plan, None, &owned).unwrap();
    let env = PublicEnv::for_app(map.app_settings().unwrap(), map.api_bases().keys().cloned());
    let ibc = calls::compile_with_direct(
        app,
        &decls,
        &["orders".to_owned(), "directTotal".to_owned()],
        false,
        &env,
        Some(&surface),
    )
    .unwrap();

    let dev_nav = tempfile::tempdir().unwrap();
    let app_code = AppCode::open_file(
        &lib_path,
        None,
        &plan,
        true,
        crate::exact_linux::app_code::AppIdentity::new(&plan.app_id, false),
    )
    .unwrap()
    .with_dev_nav(Some(dev_nav.path().to_path_buf()));
    let calls_carrier = ScriptWithAppCode::open(app_code, plan.clone(), ibc.clone(), ()).unwrap();
    admit_hook(&plan, &calls_carrier);

    let (wake_tx, wake_rx) = mpsc::channel();
    let mut host = Host::boot(plan.clone(), "/", calls_carrier, (), (800, 600)).unwrap();
    host.wake_with(Box::new(move || {
        let _ = wake_tx.send(());
    }));

    // 1. Resource answer, IBSL table view (`sumOrders`), and direct function (`exact:app` + `exact:table`).
    wait_until(&mut host, &wake_rx, "initial resources", |h| {
        text_of(h, "greet").as_deref() == Some("greet:hello from app.rs")
            && text_of(h, "table").as_deref() == Some("table:50")
            && text_of(h, "direct").as_deref() == Some("direct:20")
    });

    // 2. Hold one HTTP call while another call (`fast`) answers and an ungranted HTTP call fails,
    //    then release the held call.
    press_test_id(&mut host, "start-slow");
    let hold_deadline = Instant::now() + Duration::from_secs(10);
    while !server.hold_seen.load(Ordering::SeqCst) {
        assert!(
            Instant::now() < hold_deadline,
            "held request never reached server"
        );
        host.settle().unwrap();
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(text_of(&host, "held").as_deref(), Some("held:pending"));
    press_test_id(&mut host, "start-second");
    press_test_id(&mut host, "denied");
    wait_until(
        &mut host,
        &wake_rx,
        "second call + denied error while held",
        |h| {
            text_of(h, "second").as_deref() == Some("second:fast-ok")
                && text_of(h, "denyErr").is_some_and(|t| t != "denyErr:none")
        },
    );
    assert_eq!(text_of(&host, "held").as_deref(), Some("held:pending"));
    server.release_hold();
    wait_until(&mut host, &wake_rx, "held call released", |h| {
        text_of(h, "held").as_deref() == Some("held:200:released")
    });

    // 2b. 200 concurrent requests via `join_all` reuse pooled connections, and `spawn` runs
    //     session-owned work after its caller returns.
    press_test_id(&mut host, "start-burst");
    wait_until(&mut host, &wake_rx, "200 concurrent burst", |h| {
        text_of(h, "burst").as_deref() == Some("burst:200")
    });
    assert!(
        server.burst_conns.load(Ordering::SeqCst) <= 100,
        "200 concurrent burst opened {} sockets instead of reusing pooled connections",
        server.burst_conns.load(Ordering::SeqCst)
    );
    press_test_id(&mut host, "start-spawn");
    wait_until(&mut host, &wake_rx, "spawned source", |h| {
        text_of(h, "spawn").as_deref() == Some("spawn:spawned")
    });
    let spawn_deadline = Instant::now() + Duration::from_secs(5);
    while !server.spawn_seen.load(Ordering::SeqCst) {
        assert!(
            Instant::now() < spawn_deadline,
            "spawned background HTTP request never reached server"
        );
        thread::sleep(Duration::from_millis(5));
    }

    // 3. Panic after write delivers E_UNKNOWN and executes the write exactly once.
    press_test_id(&mut host, "write-panic");
    wait_until(&mut host, &wake_rx, "write panic E_UNKNOWN", |h| {
        text_of(h, "writeErr").as_deref() == Some("writeErr:E_UNKNOWN")
    });
    assert_eq!(server.writes.load(Ordering::SeqCst), 1);

    // 4. Dropped call stops its HTTP request and delivers no answer.
    press_test_id(&mut host, "start-drop");
    let drop_deadline = Instant::now() + Duration::from_secs(10);
    while !server.drop_seen.load(Ordering::SeqCst) {
        assert!(
            Instant::now() < drop_deadline,
            "drop request never reached server"
        );
        host.settle().unwrap();
        thread::sleep(Duration::from_millis(10));
    }
    press_test_id(&mut host, "stop-drop");
    let close_deadline = Instant::now() + Duration::from_secs(10);
    while !server.drop_closed.load(Ordering::SeqCst) {
        assert!(
            Instant::now() < close_deadline,
            "dropped request was not stopped"
        );
        host.settle().unwrap();
        thread::sleep(Duration::from_millis(10));
    }
    host.settle().unwrap();
    host.frame().unwrap();
    assert_eq!(text_of(&host, "dropped").as_deref(), Some("dropped:"));

    // 5. Dev navigation snapshot persists across session restart.
    press_test_id(&mut host, "go-detail");
    wait_until(&mut host, &wake_rx, "detail route", |h| {
        text_of(h, "detail").as_deref() == Some("on-detail")
    });
    drop(host);

    let app_code2 = AppCode::open_file(
        &lib_path,
        None,
        &plan,
        true,
        crate::exact_linux::app_code::AppIdentity::new(&plan.app_id, false),
    )
    .unwrap()
    .with_dev_nav(Some(dev_nav.path().to_path_buf()));
    let calls2 = ScriptWithAppCode::open(app_code2, plan.clone(), ibc, ()).unwrap();
    let mut restored = Host::boot(plan, "/", calls2, (), (800, 600)).unwrap();
    restored.frame().unwrap();
    assert_eq!(text_of(&restored, "detail").as_deref(), Some("on-detail"));

    // 6. Real `app.c` compiled, loaded, and answering a resource.
    let c_dir = tempfile::tempdir().unwrap();
    let c_manifest = serde_json::json!({ "app": { "id": "dev.exact.ctest", "name": "CTest" } });
    std::fs::write(c_dir.path().join("app.json"), c_manifest.to_string()).unwrap();
    std::fs::write(c_dir.path().join("app.contract"), C_CONTRACT).unwrap();
    std::fs::write(c_dir.path().join("app.c"), FIXTURE_C).unwrap();
    let c_plan = contract::compile(C_CONTRACT).unwrap();
    let c_plans =
        contract::app_code_plans(c_dir.path(), Some(&c_plan), Some(build_host.id())).unwrap();
    let c_lib = work.path().join(format!("c_{lib_name}"));
    build_shared(
        c_dir.path(),
        &workspace_root(),
        &work.path().join("build-c"),
        build_host,
        exact_toolchain_api::TARGET,
        &c_manifest,
        Some(&c_plans),
        false,
        &c_lib,
    )
    .unwrap();
    let c_code = AppCode::open_file(
        &c_lib,
        None,
        &c_plan,
        false,
        crate::exact_linux::app_code::AppIdentity::new(&c_plan.app_id, false),
    )
    .unwrap();
    let (c_tx, c_rx) = mpsc::channel();
    let mut c_host = Host::boot(c_plan, "/", c_code, (), (800, 600)).unwrap();
    c_host.wake_with(Box::new(move || {
        let _ = c_tx.send(());
    }));
    wait_until(&mut c_host, &c_rx, "app.c greeting", |h| {
        text_of(h, "c-msg").as_deref() == Some("hello from app.c")
    });

    // 7. Zero-copy tables, kept tables, large tables (>16 MiB), and direct functions across
    //    C, C++, and (when their pinned compilers are present) Zig, Laser S, and Blood.
    let require_all = std::env::var("EXACT_REQUIRE_ALL_LANGS").as_deref() == Ok("1");
    run_lang_desktop_check(
        build_host,
        contract_target,
        work.path(),
        lib_name,
        "c",
        "app.c",
        LANG_C_SRC,
    );
    run_lang_desktop_check(
        build_host,
        contract_target,
        work.path(),
        lib_name,
        "cpp",
        "app.cpp",
        LANG_CPP_SRC,
    );
    for (lang_enum, lang, file, src, found) in [
        (
            exact_library_build::Language::Zig,
            "zig",
            "app.zig",
            LANG_ZIG_SRC,
            exact_library_build::find_zig(&[]),
        ),
        (
            exact_library_build::Language::Blood,
            "blood",
            "app.blood",
            LANG_BLOOD_SRC,
            exact_library_build::find_blood(&[]),
        ),
        (
            exact_library_build::Language::Laser,
            "laser",
            "app.lsr",
            LANG_LASER_SRC,
            exact_library_build::find_laser(&[]),
        ),
        (
            exact_library_build::Language::Alien,
            "alien",
            "app.aln",
            LANG_ALIEN_SRC,
            exact_library_build::find_alien(&[]),
        ),
    ] {
        if let Err(expected_refusal) = lang_enum.check_host(build_host) {
            let ref_dir = tempfile::tempdir().unwrap();
            let ref_manifest = serde_json::json!({
                "app": { "id": format!("dev.exact.refuse.{lang}"), "name": format!("Refuse-{lang}") }
            });
            std::fs::write(ref_dir.path().join("app.json"), ref_manifest.to_string()).unwrap();
            std::fs::write(ref_dir.path().join("app.contract"), LANG_CONTRACT).unwrap();
            std::fs::write(ref_dir.path().join(file), src).unwrap();
            let got = exact_library_build::check_desktop(
                ref_dir.path(),
                build_host,
                &ref_manifest,
                &["makeItems".to_owned()],
            )
            .expect_err(&format!("{lang} should be refused on {}", build_host.id()));
            assert_eq!(got, expected_refusal);
            eprintln!(
                "desktop suite OK: {lang} refused on {} with: {got}",
                build_host.id()
            );
            continue;
        }
        match found {
            Ok(_) => run_lang_desktop_check(
                build_host,
                contract_target,
                work.path(),
                lib_name,
                lang,
                file,
                src,
            ),
            Err(why) if require_all => {
                panic!("EXACT_REQUIRE_ALL_LANGS=1 but {lang} compiler missing: {why}")
            }
            Err(why) => eprintln!("desktop suite skipping {lang} (compiler unavailable): {why}"),
        }
    }
}

/// Runs `app.rs` beside a second Rust `Calls` provider (representing `rust.module.package`
/// queries) in one headless desktop session on both Linux and Windows (LLP 1279).
pub(crate) fn run_queries_combine(build_host: BuildHost, label: &str) {
    struct CombinedCalls {
        app_code: AppCode,
    }

    impl std::panic::UnwindSafe for CombinedCalls {}

    impl Calls for CombinedCalls {
        fn cancellable() -> bool {
            true
        }

        fn cancel(&mut self, key: u64) {
            self.app_code.cancel(key);
        }

        fn call_bytes(
            &mut self,
            source: &str,
            args: &[u8],
            answer: crate::exact_linux::Answer,
        ) -> Option<crate::exact_linux::Answer> {
            self.app_code.call_bytes(source, args, answer)
        }

        fn poll(&mut self) {
            self.app_code.poll();
        }

        fn call(
            &mut self,
            source: &str,
            _args: &[exact_plan::Value],
            answer: crate::exact_linux::Answer,
        ) {
            if source == "fromQuery" {
                answer.give(Ok(exact_plan::Value::from("query:ok")));
            } else {
                answer.give(Err(format!("unexpected source {source}")));
            }
        }
    }

    let work = tempfile::tempdir().unwrap();
    let app_dir = work.path().join("app");
    std::fs::create_dir_all(&app_dir).unwrap();
    let manifest =
        serde_json::json!({ "app": { "id": format!("dev.exact.{label}.combo"), "name": "Combo" } });
    let contract_src = r#"component App:
  resource a = fromRs() as shape string else empty()
  resource b = fromQuery() as shape string else empty()
  view:
    column:
      text `${a}|${b}` testId="combo"
"#;
    std::fs::write(app_dir.join("app.json"), manifest.to_string()).unwrap();
    std::fs::write(app_dir.join("app.contract"), contract_src).unwrap();
    std::fs::write(
        app_dir.join("app.rs"),
        r#"use exact_app::Error;
#[derive(Default)]
struct ComboApp;
exact_app::export!(ComboApp: fromRs);
impl ComboApp {
    async fn from_rs(&self) -> Result<String, Error> { Ok("rs:ok".into()) }
}
"#,
    )
    .unwrap();
    let plan = contract::compile(contract_src).unwrap();
    let plans = contract::app_code_plans(&app_dir, None, Some(label)).unwrap();
    let lib_name = if cfg!(windows) {
        "exact_app_code.dll"
    } else {
        "libexact_app_code.so"
    };
    let lib_path = work.path().join(lib_name);
    build_shared(
        &app_dir,
        &workspace_root(),
        &work.path().join("build-rs"),
        build_host,
        exact_toolchain_api::TARGET,
        &manifest,
        Some(&plans),
        false,
        &lib_path,
    )
    .unwrap();
    let app_code = AppCode::open_file(
        &lib_path,
        None,
        &plan,
        false,
        crate::exact_linux::app_code::AppIdentity::new(&plan.app_id, false),
    )
    .unwrap();
    let (tx, rx) = mpsc::channel();
    let mut host = Host::boot(plan, "/", CombinedCalls { app_code }, (), (800, 600)).unwrap();
    host.wake_with(Box::new(move || {
        let _ = tx.send(());
    }));
    wait_until(&mut host, &rx, "app.rs + Rust query", |h| {
        text_of(h, "combo").as_deref() == Some("rs:ok|query:ok")
    });
}
