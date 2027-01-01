//! Typed Zig 0.15.2 suite program for `http_transfer` (LLP 1279 step 6d).
const std = @import("std");
const exact = @import("exact_app");

pub const exact_sources = .{"transferOp"};

pub const App = struct {
    wait_start_call: u64 = 0,
    found_state: [32]u8 = undefined,
    found_state_len: usize = 0,
    sub_id: u64 = 0,

    pub fn init(rt: *exact.Runtime) App {
        return .{ .sub_id = exact.transfers.onEvent(rt, null, onTransferEvent, null) };
    }

    fn onTransferEvent(rt: *exact.Runtime, ev: exact.TransferEvent, _: ?*anyopaque) void {
        const self = rt.app(App);
        if (self.wait_start_call == 0) return;
        if (ev.kind != exact.abi.TRANSFER_EVENT_COMPLETED or !std.mem.eql(u8, ev.id, "bg-1")) return;
        const call = rt.callById(self.wait_start_call) orelse return;
        self.wait_start_call = 0;
        const status: u16 = ev.status orelse 200;
        const msg = std.fmt.allocPrint(
            call.turnAllocator(),
            "{s}:{d}:{d}",
            .{ ev.id, status, ev.bytes_done },
        ) catch return;
        call.answer(msg);
    }

    fn onStartReply(call: *exact.Call, rep: exact.TransferReply, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        if (!rep.ok) {
            self.wait_start_call = 0;
            call.fail(rep.code, rep.message);
        }
    }

    fn onFoundRead(call: *exact.Call, rep: exact.SvcReply, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        if (!rep.ok) {
            call.fail(rep.code, rep.message);
            return;
        }
        const data: []const u8 = if (rep.has_data) rep.data else "";
        const msg = std.fmt.allocPrint(
            call.turnAllocator(),
            "found:{s}:{s}",
            .{ self.found_state[0..self.found_state_len], data },
        ) catch return;
        call.answer(msg);
    }

    fn onStatusReply(call: *exact.Call, rep: exact.TransferReply, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        if (!rep.ok) {
            call.fail(rep.code, rep.message);
            return;
        }
        const opt = exact.transfers.decodeOptInfo(call.runtime(), rep.value) orelse {
            call.fail("E_DECODE", "invalid status payload");
            return;
        };
        const info = opt orelse {
            call.fail("E_MISSING", "missing");
            return;
        };
        const n = @min(info.state.len, self.found_state.len);
        @memcpy(self.found_state[0..n], info.state[0..n]);
        self.found_state_len = n;
        exact.files.privateRead(call, "archive.bin", self, onFoundRead, null);
    }

    fn onCancelDone(call: *exact.Call, rep: exact.TransferReply, _: ?*anyopaque) void {
        if (!rep.ok) {
            call.fail(rep.code, rep.message);
            return;
        }
        call.answer("cancelled");
    }

    fn onCancelStarted(call: *exact.Call, rep: exact.TransferReply, _: ?*anyopaque) void {
        if (!rep.ok) {
            call.fail(rep.code, rep.message);
            return;
        }
        _ = exact.transfers.cancel(call, "bg-2", null, onCancelDone, null);
    }

    pub fn transferOp(self: *App, call: *exact.Call, op: []const u8) void {
        if (std.mem.eql(u8, op, "start")) {
            self.wait_start_call = call.id();
            _ = exact.transfers.startDownload(
                call,
                "bg-1",
                "https://api.example.test/archive.bin",
                "archive.bin",
                self,
                onStartReply,
                null,
            );
        } else if (std.mem.eql(u8, op, "find")) {
            _ = exact.transfers.status(call, "bg-1", self, onStatusReply, null);
        } else {
            _ = exact.transfers.startDownload(
                call,
                "bg-2",
                "https://api.example.test/slow.bin",
                "slow.bin",
                null,
                onCancelStarted,
                null,
            );
        }
    }
};
