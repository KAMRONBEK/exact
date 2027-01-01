//! Typed Zig 0.15.2 suite program for `life` (LLP 1279 step 6d).
const std = @import("std");
const exact = @import("exact_app");

pub const exact_sources = .{ "lifeStatus", "probeBgTask" };

fn onBgTask(call: *exact.Call, rep: exact.SvcReply, _: ?*anyopaque) void {
    if (rep.ok) {
        if (rep.task_id == 0) {
            call.fail("E_BAD_TASK", "missing task id");
            return;
        }
        exact.life.endBackgroundTask(call.runtime(), rep.task_id);
        call.answer(@as([]const u8, "life-ok"));
        return;
    }
    if (std.mem.eql(u8, rep.code, "E_UNSUPPORTED")) {
        call.answer(@as([]const u8, "life-ok"));
        return;
    }
    call.fail(rep.code, rep.message);
}

pub const App = struct {
    pub fn lifeStatus(_: *App, call: *exact.Call) void {
        const s: []const u8 = if (exact.life.state(call.runtime()) == .background)
            "background"
        else
            "foreground";
        call.answer(s);
    }

    pub fn probeBgTask(_: *App, call: *exact.Call) void {
        exact.life.beginBackgroundTask(call, "flush", null, onBgTask, null);
    }
};
