//! Typed Zig 0.15.2 suite program for `packages` (LLP 1279 step 6d).
const std = @import("std");
const exact = @import("exact_app");
const pkgs = @import("exact_packages");

pub const exact_sources = .{ "probePackages", "probeRefusal" };

const ProbeCtx = struct {
    refs: usize = 2,
    done_calls: usize = 0,
    finished: bool = false,
    os: [64]u8 = undefined,
    os_len: usize = 0,
    cpus: i64 = 0,
    conn: [32]u8 = undefined,
    conn_len: usize = 0,
    rev: i64 = 0,

    fn release(self: *ProbeCtx) void {
        self.refs -= 1;
        if (self.refs == 0) exact.allocator.destroy(self);
    }

    fn onDrop(ud: ?*anyopaque) void {
        const self: *ProbeCtx = @ptrCast(@alignCast(ud orelse return));
        self.release();
    }

    fn maybeFinish(self: *ProbeCtx, call: *exact.Call) void {
        if (self.finished or self.done_calls < 2) return;
        self.finished = true;
        const msg = std.fmt.allocPrint(
            call.turnAllocator(),
            "{s}:{d}:{s}:{d}",
            .{ self.os[0..self.os_len], self.cpus, self.conn[0..self.conn_len], self.rev },
        ) catch return;
        call.answer(msg);
    }

    fn onInfo(call: *exact.Call, rep: exact.PkgReply, ud: ?*anyopaque) void {
        const self: *ProbeCtx = @ptrCast(@alignCast(ud orelse return));
        defer self.release();
        if (self.finished) return;
        if (!rep.ok) {
            self.finished = true;
            call.fail(rep.code, rep.message);
            return;
        }
        const info = pkgs.device.DeviceInfo.decodeReply(call.runtime(), call.turnAllocator(), rep) catch {
            self.finished = true;
            call.fail("E_DECODE", "failed to decode getInfo");
            return;
        };
        const n = @min(info.os.len, self.os.len);
        @memcpy(self.os[0..n], info.os[0..n]);
        self.os_len = n;
        self.cpus = @intFromFloat(info.logical_cpus);
        self.done_calls += 1;
        self.maybeFinish(call);
    }

    fn onNet(call: *exact.Call, rep: exact.PkgReply, ud: ?*anyopaque) void {
        const self: *ProbeCtx = @ptrCast(@alignCast(ud orelse return));
        defer self.release();
        if (self.finished) return;
        if (!rep.ok) {
            self.finished = true;
            call.fail(rep.code, rep.message);
            return;
        }
        const net = pkgs.device.NetworkState.decodeReply(call.runtime(), call.turnAllocator(), rep) catch {
            self.finished = true;
            call.fail("E_DECODE", "failed to decode getNetwork");
            return;
        };
        const conn_s = net.connection.asStr();
        const n = @min(conn_s.len, self.conn.len);
        @memcpy(self.conn[0..n], conn_s[0..n]);
        self.conn_len = n;
        self.rev = @intFromFloat(net.revision);
        self.done_calls += 1;
        self.maybeFinish(call);
    }
};

fn onRefusal(call: *exact.Call, rep: exact.PkgReply, _: ?*anyopaque) void {
    if (rep.ok) {
        call.answer("unexpected-ok");
        return;
    }
    const msg = std.fmt.allocPrint(call.turnAllocator(), "refused:{s}", .{rep.code}) catch return;
    call.answer(msg);
}

pub const App = struct {
    pub fn probePackages(_: *App, call: *exact.Call) void {
        const ctx = exact.allocator.create(ProbeCtx) catch return;
        ctx.* = .{};
        pkgs.device.getInfo(call, ctx, ProbeCtx.onInfo, ProbeCtx.onDrop);
        pkgs.device.getNetwork(call, ctx, ProbeCtx.onNet, ProbeCtx.onDrop);
    }

    pub fn probeRefusal(_: *App, call: *exact.Call) void {
        pkgs.device.getNetwork(call, null, onRefusal, null);
    }
};
