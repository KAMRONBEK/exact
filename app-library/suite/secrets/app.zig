//! Typed Zig 0.15.2 suite program for `secrets` (LLP 1279 step 6d).
const std = @import("std");
const exact = @import("exact_app");

pub const exact_sources = .{"secretOp"};

const SecretCtx = struct {
    step: u8,
    pub1: [65]u8 = undefined,
    pub1_len: usize = 0,
    pub2: [65]u8 = undefined,
    pub2_len: usize = 0,
    shared1: [32]u8 = undefined,
    shared1_len: usize = 0,
};

fn dropCtx(ud: ?*anyopaque) void {
    const ctx: *SecretCtx = @ptrCast(@alignCast(ud orelse return));
    exact.allocator.destroy(ctx);
}

fn onSecret(call: *exact.Call, rep: exact.SvcReply, ud: ?*anyopaque) void {
    const ctx: *SecretCtx = @ptrCast(@alignCast(ud orelse return));
    if (ctx.step == 4) {
        const denied = !rep.ok and std.mem.eql(u8, rep.code, "E_DENIED");
        exact.allocator.destroy(ctx);
        call.answer(@as([]const u8, if (denied) "denied" else "unexpected"));
        return;
    }
    if (!rep.ok) {
        exact.allocator.destroy(ctx);
        call.fail(rep.code, rep.message);
        return;
    }
    switch (ctx.step) {
        1 => {
            const found = rep.metaBool();
            exact.allocator.destroy(ctx);
            call.answer(if (found) rep.data else @as([]const u8, "missing"));
        },
        2 => {
            ctx.step = 3;
            exact.secrets.read(call, "token", ctx, onSecret, dropCtx);
        },
        3 => {
            const msg = std.fmt.allocPrint(call.turnAllocator(), "big:{d}", .{rep.data.len}) catch return;
            exact.allocator.destroy(ctx);
            call.answer(msg);
        },
        5 => {
            exact.allocator.destroy(ctx);
            call.answer(@as([]const u8, "saved"));
        },
        6 => {
            exact.allocator.destroy(ctx);
            call.answer(@as([]const u8, "deleted"));
        },
        10 => {
            if (rep.data.len <= 65) {
                @memcpy(ctx.pub1[0..rep.data.len], rep.data);
                ctx.pub1_len = rep.data.len;
            }
            ctx.step = 11;
            exact.secrets.keyMake(call, "hw_peer", ctx, onSecret, dropCtx);
        },
        11 => {
            if (rep.data.len <= 65) {
                @memcpy(ctx.pub2[0..rep.data.len], rep.data);
                ctx.pub2_len = rep.data.len;
            }
            ctx.step = 12;
            exact.secrets.keySign(call, "hw_key", "challenge", ctx, onSecret, dropCtx);
        },
        12 => {
            ctx.step = 13;
            exact.secrets.keyAgree(call, "hw_key", ctx.pub2[0..ctx.pub2_len], ctx, onSecret, dropCtx);
        },
        13 => {
            if (rep.data.len <= 32) {
                @memcpy(ctx.shared1[0..rep.data.len], rep.data);
                ctx.shared1_len = rep.data.len;
            }
            ctx.step = 14;
            exact.secrets.keyAgree(call, "hw_peer", ctx.pub1[0..ctx.pub1_len], ctx, onSecret, dropCtx);
        },
        14 => {
            const ok = ctx.pub1_len == 65 and ctx.shared1_len == 32 and
                rep.data.len == 32 and std.mem.eql(u8, ctx.shared1[0..32], rep.data);
            ctx.step = if (ok) 15 else 99;
            exact.secrets.keyDelete(call, "hw_key", ctx, onSecret, dropCtx);
        },
        15 => {
            ctx.step = 16;
            exact.secrets.keyPublic(call, "hw_key", ctx, onSecret, dropCtx);
        },
        16 => {
            const gone = rep.metaIsNone();
            exact.allocator.destroy(ctx);
            call.answer(@as([]const u8, if (gone) "keys-ok" else "keys-bad"));
        },
        else => {
            exact.allocator.destroy(ctx);
            call.answer(@as([]const u8, "keys-bad"));
        },
    }
}

pub const App = struct {
    pub fn secretOp(_: *App, call: *exact.Call, op: []const u8) void {
        const ctx = exact.allocator.create(SecretCtx) catch return;
        ctx.* = .{ .step = 0 };
        if (std.mem.eql(u8, op, "read")) {
            ctx.step = 1;
            exact.secrets.read(call, "token", ctx, onSecret, dropCtx);
        } else if (std.mem.eql(u8, op, "big")) {
            ctx.step = 2;
            const big = exact.allocator.alloc(u8, 72 * 1024) catch return;
            defer exact.allocator.free(big);
            @memset(big, 'K');
            exact.secrets.write(call, "token", big, ctx, onSecret, dropCtx);
        } else if (std.mem.eql(u8, op, "denied")) {
            ctx.step = 4;
            exact.secrets.read(call, "ungranted", ctx, onSecret, dropCtx);
        } else if (std.mem.eql(u8, op, "save")) {
            ctx.step = 5;
            exact.secrets.write(call, "token", "after-reload", ctx, onSecret, dropCtx);
        } else if (std.mem.eql(u8, op, "delete")) {
            ctx.step = 6;
            exact.secrets.delete(call, "token", ctx, onSecret, dropCtx);
        } else if (std.mem.eql(u8, op, "keys")) {
            ctx.step = 10;
            exact.secrets.keyMake(call, "hw_key", ctx, onSecret, dropCtx);
        } else {
            exact.allocator.destroy(ctx);
            call.fail("E_BAD_OP", op);
        }
    }
};
