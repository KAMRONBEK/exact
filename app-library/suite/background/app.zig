//! Typed Zig 0.15.2 suite program for `background` (LLP 1279 step 6d).
const std = @import("std");
const exact = @import("exact_app");

pub const exact_sources = .{ "scheduleWork", "readWork", "cancelWork", "bgTick" };

const SchedCtx = struct {
    lifetime: [64]u8 = undefined,
    lifetime_len: usize = 0,
};

fn dropSched(ud: ?*anyopaque) void {
    const ctx: *SchedCtx = @ptrCast(@alignCast(ud orelse return));
    exact.allocator.destroy(ctx);
}

fn onRegistered(call: *exact.Call, rep: exact.SvcReply, ud: ?*anyopaque) void {
    const ctx: *SchedCtx = @ptrCast(@alignCast(ud orelse return));
    defer exact.allocator.destroy(ctx);
    if (!rep.ok) {
        call.fail(rep.code, rep.message);
        return;
    }
    const msg = std.fmt.allocPrint(call.turnAllocator(), "scheduled:{s}", .{ctx.lifetime[0..ctx.lifetime_len]}) catch return;
    call.answer(msg);
}

fn onAvail(call: *exact.Call, rep: exact.SvcReply, ud: ?*anyopaque) void {
    const ctx: *SchedCtx = @ptrCast(@alignCast(ud orelse return));
    if (!rep.ok) {
        exact.allocator.destroy(ctx);
        call.fail(rep.code, rep.message);
        return;
    }
    const avail = exact.background.decodeAvailability(rep.meta) orelse {
        exact.allocator.destroy(ctx);
        call.fail("E_PROTOCOL", "invalid background availability");
        return;
    };
    const n = @min(avail.lifetime.len, ctx.lifetime.len);
    @memcpy(ctx.lifetime[0..n], avail.lifetime[0..n]);
    ctx.lifetime_len = n;
    exact.background.register(
        call,
        "sync",
        .{ .kind = "refresh", .handler = "bgTick", .earliest_ms = 5000.0, .requires_network = true },
        ctx,
        onRegistered,
        dropSched,
    );
}

fn onReadWork(call: *exact.Call, rep: exact.SvcReply, _: ?*anyopaque) void {
    if (!rep.ok) {
        call.fail(rep.code, rep.message);
        return;
    }
    if (!rep.metaBool() or !rep.has_data) {
        call.answer(@as([]const u8, "pending"));
    } else {
        call.answer(rep.data);
    }
}

fn onCancel(call: *exact.Call, rep: exact.SvcReply, _: ?*anyopaque) void {
    if (!rep.ok) {
        call.fail(rep.code, rep.message);
        return;
    }
    call.answer(@as([]const u8, "cancelled"));
}

fn onTickWrote(call: *exact.Call, rep: exact.SvcReply, _: ?*anyopaque) void {
    if (!rep.ok) {
        call.fail(rep.code, rep.message);
        return;
    }
    call.answer(@as([]const u8, "done"));
}

pub const App = struct {
    pub fn scheduleWork(_: *App, call: *exact.Call) void {
        const ctx = exact.allocator.create(SchedCtx) catch return;
        ctx.* = .{};
        exact.background.availability(call, ctx, onAvail, dropSched);
    }

    pub fn readWork(_: *App, call: *exact.Call) void {
        exact.files.privateRead(call, "bg-status.txt", null, onReadWork, null);
    }

    pub fn cancelWork(_: *App, call: *exact.Call) void {
        exact.background.unregister(call, "sync", null, onCancel, null);
    }

    pub fn bgTick(_: *App, call: *exact.Call) void {
        exact.files.privateWrite(call, "bg-status.txt", "bg-done", null, onTickWrote, null);
    }
};
