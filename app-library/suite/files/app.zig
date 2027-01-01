//! Typed Zig 0.15.2 suite program for `files` (LLP 1279 step 6d).
const std = @import("std");
const exact = @import("exact_app");

pub const exact_sources = .{"fileOp"};

const FileCtx = struct {
    op: u8,
};

fn dropCtx(ud: ?*anyopaque) void {
    const ctx: *FileCtx = @ptrCast(@alignCast(ud orelse return));
    exact.allocator.destroy(ctx);
}

fn onFile(call: *exact.Call, rep: exact.SvcReply, ud: ?*anyopaque) void {
    const ctx: *FileCtx = @ptrCast(@alignCast(ud orelse return));
    const op = ctx.op;
    exact.allocator.destroy(ctx);
    if (!rep.ok) {
        call.fail(rep.code, rep.message);
        return;
    }
    switch (op) {
        1 => call.answer(@as([]const u8, "wrote")),
        2 => {
            if (!rep.metaBool() or !rep.has_data) {
                call.answer(@as([]const u8, "missing"));
            } else {
                call.answer(rep.data);
            }
        },
        3 => call.answer(rep.metaFirstStr()),
        else => call.answer(@as([]const u8, "removed")),
    }
}

pub const App = struct {
    pub fn fileOp(_: *App, call: *exact.Call, op: []const u8) void {
        const ctx = exact.allocator.create(FileCtx) catch return;
        if (std.mem.eql(u8, op, "write")) {
            ctx.* = .{ .op = 1 };
            exact.files.privateWrite(call, "notes/hello.txt", "from-files", ctx, onFile, dropCtx);
        } else if (std.mem.eql(u8, op, "read")) {
            ctx.* = .{ .op = 2 };
            exact.files.privateRead(call, "notes/hello.txt", ctx, onFile, dropCtx);
        } else if (std.mem.eql(u8, op, "list")) {
            ctx.* = .{ .op = 3 };
            exact.files.privateList(call, "notes", ctx, onFile, dropCtx);
        } else {
            ctx.* = .{ .op = 4 };
            exact.files.privateRemove(call, "notes/hello.txt", ctx, onFile, dropCtx);
        }
    }
};
