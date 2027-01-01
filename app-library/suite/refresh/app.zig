//! Typed Zig 0.15.2 suite program for `refresh` (LLP 1279 step 6d).
const std = @import("std");
const exact = @import("exact_app");

pub const exact_sources = .{ "readCounter", "bumpOne", "bumpAll" };

pub const App = struct {
    n: u64 = 1,

    pub fn readCounter(self: *App, call: *exact.Call) void {
        const msg = std.fmt.allocPrint(call.turnAllocator(), "count:{d}", .{self.n}) catch return;
        call.answer(msg);
    }

    pub fn bumpOne(self: *App, call: *exact.Call) void {
        self.n += 1;
        exact.refresh(call.runtime(), "readCounter");
        const msg = std.fmt.allocPrint(call.turnAllocator(), "bumped:{d}", .{self.n}) catch return;
        call.answer(msg);
    }

    fn onRefreshAllTimer(maybe_call: ?*exact.Call, _: u64, ud: ?*anyopaque) void {
        const call = maybe_call orelse return;
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        exact.refreshAll(call.runtime());
        const msg = std.fmt.allocPrint(call.turnAllocator(), "bumped-all:{d}", .{self.n}) catch return;
        call.answer(msg);
    }

    pub fn bumpAll(self: *App, call: *exact.Call) void {
        self.n += 1;
        _ = exact.timers.set(call, 5, self, onRefreshAllTimer, null);
    }
};
