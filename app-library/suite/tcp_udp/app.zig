//! Typed Zig 0.15.2 suite program for `tcp_udp` (LLP 1279 step 6d).
const std = @import("std");
const builtin = @import("builtin");
const exact = @import("exact_app");

pub const exact_sources = .{"netOp"};

const has_posix_sockets = builtin.cpu.arch != .wasm32 and builtin.os.tag != .windows;

fn runTcpEcho(out: []u8) ![]const u8 {
    if (!has_posix_sockets) return error.Unsupported;
    const posix = std.posix;
    const srv = try posix.socket(posix.AF.INET, posix.SOCK.STREAM, 0);
    defer posix.close(srv);
    var addr = std.net.Address.initIp4(.{ 127, 0, 0, 1 }, 0);
    try posix.bind(srv, &addr.any, addr.getOsSockLen());
    try posix.listen(srv, 1);
    var alen: posix.socklen_t = addr.getOsSockLen();
    try posix.getsockname(srv, &addr.any, &alen);

    const cli = try posix.socket(posix.AF.INET, posix.SOCK.STREAM, 0);
    defer posix.close(cli);
    try posix.connect(cli, &addr.any, alen);

    const peer = try posix.accept(srv, null, null, 0);
    defer posix.close(peer);

    _ = try posix.send(cli, "hello-tcp", 0);
    var buf: [64]u8 = undefined;
    const n = try posix.recv(peer, &buf, 0);
    var reply: [80]u8 = undefined;
    @memcpy(reply[0..5], "echo:");
    @memcpy(reply[5 .. 5 + n], buf[0..n]);
    _ = try posix.send(peer, reply[0 .. 5 + n], 0);
    const rn = try posix.recv(cli, out, 0);
    return out[0..rn];
}

fn runUdpEcho(out: []u8) ![]const u8 {
    if (!has_posix_sockets) return error.Unsupported;
    const posix = std.posix;
    const srv = try posix.socket(posix.AF.INET, posix.SOCK.DGRAM, 0);
    defer posix.close(srv);
    const cli = try posix.socket(posix.AF.INET, posix.SOCK.DGRAM, 0);
    defer posix.close(cli);

    var saddr = std.net.Address.initIp4(.{ 127, 0, 0, 1 }, 0);
    try posix.bind(srv, &saddr.any, saddr.getOsSockLen());
    var salen: posix.socklen_t = saddr.getOsSockLen();
    try posix.getsockname(srv, &saddr.any, &salen);

    var caddr = std.net.Address.initIp4(.{ 127, 0, 0, 1 }, 0);
    try posix.bind(cli, &caddr.any, caddr.getOsSockLen());

    _ = try posix.sendto(cli, "hello-udp", 0, &saddr.any, salen);
    var buf: [64]u8 = undefined;
    var from: posix.sockaddr.storage = undefined;
    var flen: posix.socklen_t = @sizeOf(posix.sockaddr.storage);
    const n = try posix.recvfrom(srv, &buf, 0, @ptrCast(&from), &flen);
    var reply: [80]u8 = undefined;
    @memcpy(reply[0..4], "udp:");
    @memcpy(reply[4 .. 4 + n], buf[0..n]);
    _ = try posix.sendto(srv, reply[0 .. 4 + n], 0, @ptrCast(&from), flen);
    const rn = try posix.recvfrom(cli, out, 0, null, null);
    return out[0..rn];
}

pub const App = struct {
    pub fn netOp(_: *App, call: *exact.Call, op: []const u8) void {
        if (std.mem.eql(u8, op, "life")) {
            const label: []const u8 = if (exact.life.state(call.runtime()) == .background)
                "background"
            else
                "foreground";
            call.answer(label);
            return;
        }
        if (!has_posix_sockets) {
            call.fail("E_UNSUPPORTED", "raw TCP/UDP unsupported on this target");
            return;
        }
        var out: [64]u8 = undefined;
        const echoed = if (std.mem.eql(u8, op, "tcp"))
            runTcpEcho(&out)
        else if (std.mem.eql(u8, op, "udp"))
            runUdpEcho(&out)
        else {
            call.fail("E_BAD_OP", op);
            return;
        };
        if (echoed) |slice| {
            call.answer(slice);
        } else |_| {
            call.fail("E_NET", "socket failed");
        }
    }
};
