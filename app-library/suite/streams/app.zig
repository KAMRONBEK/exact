//! Typed Zig 0.15.2 suite program for `streams` (LLP 1279 step 6d).
const std = @import("std");
const exact = @import("exact_app");
const types = @import("exact_types");

pub const exact_sources = .{ "prices", "ticks", "tableStream", "bytesStream", "countTo", "silent" };

fn onPricesStep(maybe_call: ?*exact.Call, _: u64, _: ?*anyopaque) void {
    const call = maybe_call orelse return;
    exact.stream.emit(call, types.Price{ .amount = 20.0, .currency = "USD" });
    exact.stream.emit(call, types.Price{ .amount = 30.0, .currency = "USD" });
}

fn onRowsStep(maybe_call: ?*exact.Call, _: u64, _: ?*anyopaque) void {
    const call = maybe_call orelse return;
    var b = exact.TableBuilder(types.Row).init(exact.allocator);
    b.push(.{ .id = 1.0, .label = "alpha" }) catch return;
    b.push(.{ .id = 2.0, .label = "beta" }) catch return;
    var tbl = b.finish() catch return;
    defer tbl.release();
    exact.stream.emit(call, tbl);
    exact.stream.end(call);
}

fn onBytesStep(maybe_call: ?*exact.Call, _: u64, _: ?*anyopaque) void {
    const call = maybe_call orelse return;
    exact.stream.emitBytes(call, "stream-bytes-ok");
    exact.stream.end(call);
}

pub const App = struct {
    pub fn prices(_: *App, call: *exact.Call) void {
        exact.stream.openLatest(call);
        exact.stream.emit(call, types.Price{ .amount = 10.0, .currency = "USD" });
        _ = exact.timers.set(call, 5, null, onPricesStep, null);
    }

    pub fn ticks(_: *App, call: *exact.Call) void {
        exact.stream.openEvery(call, 16);
        var i: usize = 1;
        while (i <= 5) : (i += 1) {
            exact.stream.emit(call, @as(f64, @floatFromInt(i)));
        }
        exact.stream.end(call);
    }

    pub fn tableStream(_: *App, call: *exact.Call) void {
        exact.stream.openLatest(call);
        var b = exact.TableBuilder(types.Row).init(exact.allocator);
        b.push(.{ .id = 1.0, .label = "alpha" }) catch return;
        var tbl = b.finish() catch return;
        defer tbl.release();
        exact.stream.emit(call, tbl);
        _ = exact.timers.set(call, 5, null, onRowsStep, null);
    }

    pub fn bytesStream(_: *App, call: *exact.Call) void {
        exact.stream.openLatest(call);
        exact.stream.emitBytes(call, "first");
        _ = exact.timers.set(call, 5, null, onBytesStep, null);
    }

    pub fn countTo(_: *App, call: *exact.Call, id: []const u8) void {
        exact.stream.openEvery(call, 16);
        var i: usize = 1;
        while (i <= id.len + 2) : (i += 1) {
            exact.stream.emit(call, @as(f64, @floatFromInt(i)));
        }
        exact.stream.end(call);
    }

    pub fn silent(_: *App, call: *exact.Call) void {
        exact.stream.openLatest(call);
        exact.stream.end(call);
    }
};
