//! Zig 0.15.2 rules library answering `app-library/fixtures/net_rules.rs` (LLP 1279 step 6d).
const std = @import("std");
const exact = @import("exact_app");

const App = struct {
    kept_sock: u64 = 0,
    open_call_id: u64 = 0,
    read_call_id: u64 = 0,
    err_call_id: u64 = 0,
};

fn onKeepTimer(call: ?*exact.Call, _: u64, _: ?*anyopaque) void {
    if (call) |c| c.answer("slept");
}

fn onWsOpen(rt: *exact.Runtime, sid: u64, _: []const u8, _: []const exact.Header, ud: ?*anyopaque) void {
    const app: *App = @ptrCast(@alignCast(ud orelse return));
    app.kept_sock = sid;
    if (rt.callById(app.open_call_id)) |c| {
        _ = exact.timers.set(c, 3_600_000, null, onKeepTimer, null);
    }
}

fn onWsMsg(rt: *exact.Runtime, _: u64, _: i32, payload: []const u8, ud: ?*anyopaque) void {
    const app: *App = @ptrCast(@alignCast(ud orelse return));
    const cid = app.read_call_id;
    app.read_call_id = 0;
    if (rt.callById(cid)) |c| {
        c.answer(payload);
    }
}

fn ruleKindStr(k: exact.NetErrorKind) []const u8 {
    return switch (k) {
        .http_status => "http status",
        .refused_by_grant => "refused by grant",
        else => k.name(),
    };
}

fn onWsFailedErr(rt: *exact.Runtime, _: u64, err: exact.WsError, ud: ?*anyopaque) void {
    const app: *App = @ptrCast(@alignCast(ud orelse return));
    const cid = app.err_call_id;
    app.err_call_id = 0;
    if (rt.callById(cid)) |c| {
        const msg = if (err.header("x-reason")) |hdr|
            std.fmt.allocPrint(
                c.turnAllocator(),
                "{s} {s} {d} {s}",
                .{ err.code, ruleKindStr(err.kind), err.status orelse 0, hdr },
            ) catch return
        else
            std.fmt.allocPrint(
                c.turnAllocator(),
                "{s} {s} {d}",
                .{ err.code, ruleKindStr(err.kind), err.status orelse 0 },
            ) catch return;
        c.answer(msg);
    }
}

fn onHttpFailed(call: ?*exact.Call, _: u64, err: exact.HttpError, _: ?*anyopaque) void {
    if (call) |c| {
        const msg = std.fmt.allocPrint(
            c.turnAllocator(),
            "{s} {s}",
            .{ err.code, ruleKindStr(err.kind) },
        ) catch return;
        c.answer(msg);
    }
}

fn onTransferReply(call: *exact.Call, rep: exact.TransferReply, _: ?*anyopaque) void {
    if (rep.ok) {
        call.answer("ok");
        return;
    }
    const msg = std.fmt.allocPrint(
        call.turnAllocator(),
        "{s} {s}",
        .{ rep.errorCode(), ruleKindStr(rep.errorKind()) },
    ) catch return;
    call.answer(msg);
}

fn onPkgReply(call: *exact.Call, rep: exact.PkgReply, _: ?*anyopaque) void {
    if (!rep.ok) {
        call.fail(rep.code, rep.message);
        return;
    }
    var r = exact.slab.ValReader{ .data = rep.value };
    const resolved = exact.packages.readBytesRef(call.runtime(), call.turnAllocator(), &r, rep.views) catch {
        call.fail("E_DECODE", "failed to resolve bytes");
        return;
    };
    call.answer(resolved);
}

fn openApp(_: *exact.Runtime) callconv(.c) ?*anyopaque {
    const inst = exact.allocator.create(App) catch return null;
    inst.* = .{};
    return inst;
}

fn closeApp(raw: ?*anyopaque) callconv(.c) void {
    const inst: *App = @ptrCast(@alignCast(raw orelse return));
    exact.allocator.destroy(inst);
}

fn dispatch(
    rt: *exact.Runtime,
    call: *exact.Call,
    source_ptr: ?[*]const u8,
    source_len: usize,
    _: ?[*]const u8,
    _: usize,
    _: ?[*]const exact.View,
    _: usize,
) callconv(.c) bool {
    const app = rt.app(App);
    const source: []const u8 = if (source_len > 0) source_ptr.?[0..source_len] else &.{};

    if (std.mem.eql(u8, source, "rules open and keep")) {
        app.open_call_id = call.id();
        _ = exact.ws.connect(rt, call.id(), "wss://chat.test/live", &.{}, &.{}, .{
            .on_open = onWsOpen,
            .on_message = onWsMsg,
        }, app);
        return true;
    }
    if (std.mem.eql(u8, source, "rules read kept")) {
        app.read_call_id = call.id();
        exact.ws.read(rt, app.kept_sock, 1);
        return true;
    }
    if (std.mem.eql(u8, source, "rules package bytes")) {
        var buf: std.ArrayList(u8) = .empty;
        defer buf.deinit(exact.allocator);
        var w = exact.slab.ValWriter{ .buf = &buf, .alloc = exact.allocator };
        w.listHeader(1) catch return false;
        w.textVal("@0") catch return false;
        const views = [_][]const u8{"to"};
        exact.packages.call(call, "@test/bytes", "send", buf.items, &views, null, onPkgReply, null);
        return true;
    }
    if (std.mem.eql(u8, source, "rules http error")) {
        var req = exact.http.get("https://api.test/");
        defer req.deinit();
        _ = exact.net.openRequest(rt, call.id(), &req, .{}, .{ .on_failed = onHttpFailed }, null);
        return true;
    }
    if (std.mem.eql(u8, source, "rules socket error")) {
        app.err_call_id = call.id();
        _ = exact.ws.connect(rt, call.id(), "wss://chat.test/live", &.{}, &.{}, .{
            .on_failed = onWsFailedErr,
        }, app);
        return true;
    }
    if (std.mem.eql(u8, source, "rules transfer error")) {
        _ = exact.transfers.list(call, null, onTransferReply, null);
        return true;
    }
    if (std.mem.eql(u8, source, "rules transfer notice")) {
        _ = exact.transfers.startUploadWith(call, "photos", "https://api.test/photos", "photos.zip", .{
            .notice_title = "Sending photos",
            .notice_body = "42 pictures",
        }, null, onTransferReply, null);
        return true;
    }
    return false;
}

const EXPORTED_SOURCES = [_]exact.SourceExport{
    .{ .name = "rules open and keep" },
    .{ .name = "rules read kept" },
    .{ .name = "rules package bytes" },
    .{ .name = "rules http error" },
    .{ .name = "rules socket error" },
    .{ .name = "rules transfer error" },
    .{ .name = "rules transfer notice" },
};

fn rtOpen(host: ?*const exact.Host) callconv(.c) ?*anyopaque {
    return exact.Runtime.openImpl(host, openApp, closeApp, dispatch);
}
fn rtTurn(raw: ?*anyopaque, ev: ?*const exact.Batch, w: ?*exact.Batch) callconv(.c) i32 {
    return exact.Runtime.turnImpl(raw, ev, w);
}
fn rtRelease(raw: ?*anyopaque) callconv(.c) void {
    exact.Runtime.releaseImpl(raw);
}
fn rtClose(raw: ?*anyopaque) callconv(.c) void {
    exact.Runtime.closeImpl(raw);
}

var lib_init = false;
var lib_table: exact.Library = undefined;

pub export fn exact_library_rules_zig(_: ?*const exact.Platform) callconv(.c) *const exact.Library {
    if (!lib_init) {
        lib_table = .{
            .version = exact.LIBRARY_VERSION,
            .size = @sizeOf(exact.Library),
            .exports = exact.encodeExports(&EXPORTED_SOURCES, &.{}),
            .functions = null,
            .function_count = 0,
            .open = rtOpen,
            .turn = rtTurn,
            .release = rtRelease,
            .close = rtClose,
            .drop_view = exact.dropView,
        };
        lib_init = true;
    }
    return &lib_table;
}
