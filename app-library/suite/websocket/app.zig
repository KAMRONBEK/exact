//! Typed Zig 0.15.2 suite program for `websocket` (LLP 1279 step 6d).
const std = @import("std");
const exact = @import("exact_app");

pub const exact_sources = .{"wsOp"};

const WsOpKind = enum { none, open, exchange, close, denied };

pub const App = struct {
    live_sock: u64 = 0,
    denied_sock: u64 = 0,
    wait_call: u64 = 0,
    op: WsOpKind = .none,
    proto: [64]u8 = undefined,
    proto_len: usize = 0,

    fn takeCall(self: *App, rt: *exact.Runtime) ?*exact.Call {
        const cid = self.wait_call;
        self.wait_call = 0;
        if (cid == 0) return null;
        return rt.callById(cid);
    }

    fn onOpen(rt: *exact.Runtime, sock_id: u64, proto: []const u8, _: []const exact.Header, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        if (sock_id == self.live_sock and self.op == .open) {
            const n = @min(proto.len, self.proto.len);
            @memcpy(self.proto[0..n], proto[0..n]);
            self.proto_len = n;
            exact.ws.read(rt, sock_id, 1);
        }
    }

    fn onMessage(rt: *exact.Runtime, sock_id: u64, _: i32, payload: []const u8, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        if (sock_id != self.live_sock) return;
        const call = self.takeCall(rt) orelse return;
        if (self.op == .open) {
            const msg = std.fmt.allocPrint(
                call.turnAllocator(),
                "{s}:{s}",
                .{ self.proto[0..self.proto_len], payload },
            ) catch return;
            call.answer(msg);
        } else if (self.op == .exchange) {
            call.answer(payload);
        }
    }

    fn onClosed(rt: *exact.Runtime, sock_id: u64, code: u16, reason: []const u8, _: bool, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        if (sock_id != self.live_sock or self.op != .close) return;
        const call = self.takeCall(rt) orelse return;
        const msg = std.fmt.allocPrint(call.turnAllocator(), "closed:{d}:{s}", .{ code, reason }) catch return;
        call.answer(msg);
    }

    fn onFailed(rt: *exact.Runtime, sock_id: u64, err: exact.WsError, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        const call = self.takeCall(rt) orelse return;
        if (sock_id == self.denied_sock and self.op == .denied) {
            call.answer("denied");
        } else {
            call.fail("E_SOCKET", err.message);
        }
    }

    pub fn wsOp(self: *App, call: *exact.Call, op: []const u8) void {
        const rt = call.runtime();
        self.wait_call = call.id();
        const cbs = exact.WsCbs{
            .on_open = onOpen,
            .on_message = onMessage,
            .on_closed = onClosed,
            .on_failed = onFailed,
        };
        if (std.mem.eql(u8, op, "open")) {
            self.op = .open;
            const protos = [_][]const u8{"chat.v1"};
            self.live_sock = exact.ws.connect(rt, exact.SESSION, "wss://chat.example.test/live", &.{}, &protos, cbs, self);
        } else if (std.mem.eql(u8, op, "exchange")) {
            self.op = .exchange;
            _ = exact.ws.sendText(rt, self.live_sock, "ping-from-app");
            exact.ws.read(rt, self.live_sock, 1);
        } else if (std.mem.eql(u8, op, "close")) {
            self.op = .close;
            exact.ws.close(rt, self.live_sock, 4001, "done");
        } else {
            self.op = .denied;
            self.denied_sock = exact.ws.connect(rt, exact.SESSION, "wss://evil.example.test/nope", &.{}, &.{}, cbs, self);
        }
    }
};
