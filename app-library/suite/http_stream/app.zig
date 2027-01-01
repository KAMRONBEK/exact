//! Typed Zig 0.15.2 suite program for `http_stream` (LLP 1279 step 6d).
const std = @import("std");
const exact = @import("exact_app");

pub const exact_sources = .{"streamOp"};

const Mode = enum { idle, open, next, rest };

pub const App = struct {
    rt: *exact.Runtime,
    stream_req: u64 = 0,
    status: u16 = 0,
    x_mode: [64]u8 = undefined,
    x_mode_len: usize = 0,
    mode: Mode = .idle,
    wait_call: u64 = 0,
    rest_buf: std.ArrayList(u8) = .empty,

    pub fn init(rt: *exact.Runtime) App {
        return .{ .rt = rt };
    }

    pub fn deinit(self: *App, alloc: std.mem.Allocator) void {
        self.rest_buf.deinit(alloc);
    }

    fn takeCall(self: *App) ?*exact.Call {
        const cid = self.wait_call;
        self.wait_call = 0;
        if (cid == 0) return null;
        return self.rt.callById(cid);
    }

    fn onHead(_: ?*exact.Call, req_id: u64, status: u16, headers: []const exact.Header, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        if (req_id != self.stream_req) return;
        self.status = status;
        self.x_mode_len = 0;
        for (headers) |h| {
            if (std.ascii.eqlIgnoreCase(h.name, "x-mode")) {
                const n = @min(h.value.len, self.x_mode.len);
                @memcpy(self.x_mode[0..n], h.value[0..n]);
                self.x_mode_len = n;
                break;
            }
        }
    }

    fn onChunk(_: ?*exact.Call, req_id: u64, chunk: []const u8, done: bool, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        if (req_id != self.stream_req) return;
        if (self.mode == .open) {
            const call = self.takeCall() orelse return;
            self.mode = .idle;
            const msg = std.fmt.allocPrint(
                call.turnAllocator(),
                "{d}:{s}:{s}",
                .{ self.status, self.x_mode[0..self.x_mode_len], chunk },
            ) catch return;
            call.answer(msg);
        } else if (self.mode == .next) {
            const call = self.takeCall() orelse return;
            self.mode = .idle;
            call.answer(chunk);
        } else if (self.mode == .rest) {
            if (chunk.len > 0) self.rest_buf.appendSlice(exact.allocator, chunk) catch return;
            if (done) {
                const call = self.takeCall() orelse return;
                self.mode = .idle;
                self.stream_req = 0;
                const msg = std.fmt.allocPrint(call.turnAllocator(), "{s}:eof", .{self.rest_buf.items}) catch return;
                self.rest_buf.clearRetainingCapacity();
                call.answer(msg);
            } else {
                exact.http.read(self.rt, req_id);
            }
        }
    }

    fn onFailed(_: ?*exact.Call, req_id: u64, err: exact.HttpError, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        if (req_id != self.stream_req) return;
        self.stream_req = 0;
        self.mode = .idle;
        if (self.takeCall()) |call| {
            call.fail("E_HTTP", err.message);
        }
    }

    fn onWhole(call: *exact.Call, reply: exact.HttpReply, _: ?*anyopaque) void {
        if (!reply.ok) {
            call.fail("E_HTTP", reply.err_msg);
            return;
        }
        const msg = std.fmt.allocPrint(call.turnAllocator(), "{d}:{s}", .{ reply.status, reply.body }) catch return;
        call.answer(msg);
    }

    pub fn streamOp(self: *App, call: *exact.Call, op: []const u8) void {
        if (std.mem.eql(u8, op, "open")) {
            self.wait_call = call.id();
            self.mode = .open;
            var req = exact.http.get("https://api.example.test/stream");
            self.stream_req = req.open(
                call.runtime(),
                exact.SESSION,
                .{},
                .{ .on_head = onHead, .on_chunk = onChunk, .on_failed = onFailed },
                self,
            );
        } else if (std.mem.eql(u8, op, "next")) {
            if (self.stream_req == 0) {
                call.fail("E_STATE", "no open stream");
                return;
            }
            self.wait_call = call.id();
            self.mode = .next;
            exact.http.read(call.runtime(), self.stream_req);
        } else if (std.mem.eql(u8, op, "rest")) {
            if (self.stream_req == 0) {
                call.fail("E_STATE", "no open stream");
                return;
            }
            self.wait_call = call.id();
            self.mode = .rest;
            self.rest_buf.clearRetainingCapacity();
            exact.http.read(call.runtime(), self.stream_req);
        } else if (std.mem.eql(u8, op, "whole")) {
            var req = exact.http.get("https://api.example.test/stream");
            req.send(call, null, onWhole, null);
        } else {
            call.fail("E_BAD_OP", op);
        }
    }
};
