//! Typed Zig 0.15.2 suite program for `timers` (LLP 1279 step 6d).
const std = @import("std");
const exact = @import("exact_app");

pub const exact_sources = .{ "waitFor", "raceTimeout", "checkClock" };

const WaitCtx = struct {
    want: u64,
    start_ns: u64,
};

const RaceCtx = struct {
    cancel_id: u64,
};

const ClockCtx = struct {
    start_wall: u64,
    start_ns: u64,
    a: [16]u8,
};

fn destroyWait(ud: ?*anyopaque) void {
    const ctx: *WaitCtx = @ptrCast(@alignCast(ud orelse return));
    exact.allocator.destroy(ctx);
}

fn destroyRace(ud: ?*anyopaque) void {
    const ctx: *RaceCtx = @ptrCast(@alignCast(ud orelse return));
    exact.allocator.destroy(ctx);
}

fn destroyClock(ud: ?*anyopaque) void {
    const ctx: *ClockCtx = @ptrCast(@alignCast(ud orelse return));
    exact.allocator.destroy(ctx);
}

fn onWaitFired(call_opt: ?*exact.Call, _: u64, ud: ?*anyopaque) void {
    const ctx: *WaitCtx = @ptrCast(@alignCast(ud orelse return));
    defer exact.allocator.destroy(ctx);
    const call = call_opt orelse return;
    const elapsed_ms = (exact.monoNs(call.runtime()) -| ctx.start_ns) / 1_000_000;
    if (elapsed_ms < ctx.want) {
        call.fail("E_EARLY", "timer fired before its deadline");
        return;
    }
    const msg = std.fmt.allocPrint(call.turnAllocator(), "slept:{d}", .{ctx.want}) catch return;
    call.answer(msg);
}

fn onRaceFired(call_opt: ?*exact.Call, _: u64, ud: ?*anyopaque) void {
    const ctx: *RaceCtx = @ptrCast(@alignCast(ud orelse return));
    defer exact.allocator.destroy(ctx);
    const call = call_opt orelse return;
    exact.timers.clear(call.runtime(), ctx.cancel_id);
    call.answer(@as([]const u8, "timed-out"));
}

fn onClockFired(call_opt: ?*exact.Call, _: u64, ud: ?*anyopaque) void {
    const ctx: *ClockCtx = @ptrCast(@alignCast(ud orelse return));
    defer exact.allocator.destroy(ctx);
    const call = call_opt orelse return;
    const rt = call.runtime();
    var b: [16]u8 = undefined;
    exact.randomBytes(rt, &b);
    const elapsed_ms = (exact.monoNs(rt) -| ctx.start_ns) / 1_000_000;
    const ok = ctx.start_wall > 1_600_000_000_000 and elapsed_ms >= 10 and !std.mem.eql(u8, &ctx.a, &b);
    call.answer(@as([]const u8, if (ok) "clock-ok" else "clock-bad"));
}

pub const App = struct {
    pub fn waitFor(_: *App, call: *exact.Call, ms: f64) void {
        const ctx = exact.allocator.create(WaitCtx) catch return;
        ctx.* = .{
            .want = if (ms > 0.0) @intFromFloat(ms) else 0,
            .start_ns = exact.monoNs(call.runtime()),
        };
        _ = exact.timers.set(call, ctx.want, ctx, onWaitFired, destroyWait);
    }

    pub fn raceTimeout(_: *App, call: *exact.Call) void {
        const ctx = exact.allocator.create(RaceCtx) catch return;
        ctx.* = .{
            .cancel_id = exact.timers.set(call, 5000, null, null, null),
        };
        _ = exact.timers.set(call, 50, ctx, onRaceFired, destroyRace);
    }

    pub fn checkClock(_: *App, call: *exact.Call) void {
        const ctx = exact.allocator.create(ClockCtx) catch return;
        const rt = call.runtime();
        ctx.* = .{
            .start_wall = exact.nowMs(rt),
            .start_ns = exact.monoNs(rt),
            .a = undefined,
        };
        exact.randomBytes(rt, &ctx.a);
        _ = exact.timers.set(call, 10, ctx, onClockFired, destroyClock);
    }
};
