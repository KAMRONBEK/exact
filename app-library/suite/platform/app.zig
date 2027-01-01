//! Typed Zig 0.15.2 suite program for `platform` (LLP 1279 step 6d).
const std = @import("std");
const exact = @import("exact_app");

pub const exact_sources = .{"probePlatform"};

const MainCtx = struct {
    kind: exact.PlatformKind = .hostless,
    value: i64 = 0,

    fn onRun(ud: ?*anyopaque, handles: *const exact.PlatformHandles) void {
        const self: *MainCtx = @ptrCast(@alignCast(ud orelse return));
        self.kind = handles.kind();
        if (self.kind == .watchos and
            (handles.watchos_application == null or handles.watchos_device == null)) return;
        self.value = 42;
    }

    fn onDone(call: *exact.Call, rep: exact.SvcReply, ud: ?*anyopaque) void {
        const self: *MainCtx = @ptrCast(@alignCast(ud orelse return));
        defer exact.allocator.destroy(self);
        if (!rep.ok) {
            call.fail("E_UNSUPPORTED", "platform main_thread failed");
            return;
        }
        const msg = std.fmt.allocPrint(
            call.turnAllocator(),
            "platform:{s}:{d}",
            .{ self.kind.label(), self.value },
        ) catch return;
        call.answer(msg);
    }

    fn onDrop(ud: ?*anyopaque) void {
        const self: *MainCtx = @ptrCast(@alignCast(ud orelse return));
        exact.allocator.destroy(self);
    }
};

pub const App = struct {
    pub fn probePlatform(_: *App, call: *exact.Call) void {
        const ctx = exact.allocator.create(MainCtx) catch return;
        ctx.* = .{};
        exact.platform.mainThread(call, ctx, MainCtx.onRun, MainCtx.onDone, MainCtx.onDrop);
    }
};
