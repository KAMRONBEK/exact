//! Zig 0.15.2 streaming HTTP, incremental/file upload, direct file download, background transfers,
//! and WebSockets over `exact_zig_bridge.c` (`exact_net.h`) (LLP 1279 step 6d).
//! Zero duplicate wire record encoders.

const std = @import("std");
const exact = @import("exact_app.zig");
const abi = exact.abi;

// --- C ABI mirror structs matching `app-library/c/exact_net.h` ---
pub const CHttpError = extern struct {
    kind: i32,
    message: exact.CStr,
};

pub const CHttpProgress = extern struct {
    upload: bool,
    bytes_done: u64,
    has_total: bool,
    bytes_total: u64,
};

pub const CWsError = extern struct {
    kind: i32,
    has_status: bool,
    status: u16,
    headers: ?[*]const exact.CHeader,
    header_count: usize,
    message: exact.CStr,
};

pub const CHttpOpenOpts = extern struct {
    body_kind: i32 = abi.HTTP_BODY_NONE,
    body_data: ?[*]const u8 = null,
    body_len: usize = 0,
    has_stream_len: bool = false,
    stream_len: u64 = 0,
    body_file_path: ?[*:0]const u8 = null,
    body_file_start: u64 = 0,
    has_body_file_len: bool = false,
    body_file_len: u64 = 0,
    response_kind: i32 = abi.HTTP_RESPONSE_STREAM,
    save_file_path: ?[*:0]const u8 = null,
    report_progress: bool = false,
};

pub const CHttpStreamCbs = extern struct {
    on_head: ?*const fn (?*exact.Call, u64, u16, ?[*]const exact.CHeader, usize, ?*anyopaque) callconv(.c) void = null,
    on_chunk: ?*const fn (?*exact.Call, u64, exact.Bytes, bool, ?*anyopaque) callconv(.c) void = null,
    on_body_want: ?*const fn (?*exact.Call, u64, usize, ?*anyopaque) callconv(.c) void = null,
    on_progress: ?*const fn (?*exact.Call, u64, *const CHttpProgress, ?*anyopaque) callconv(.c) void = null,
    on_file_done: ?*const fn (?*exact.Call, u64, u64, ?*anyopaque) callconv(.c) void = null,
    on_failed: ?*const fn (?*exact.Call, u64, *const CHttpError, ?*anyopaque) callconv(.c) void = null,
    on_drop: ?exact.CDropCb = null,
};

pub const CTransferInfo = extern struct {
    id: exact.CStr,
    direction: exact.CStr,
    url: exact.CStr,
    file_path: exact.CStr,
    state: exact.CStr,
    bytes_done: u64,
    has_total: bool,
    bytes_total: u64,
    has_status: bool,
    status: u16,
    has_error: bool,
    error_msg: exact.CStr,
    headers: ?[*]const exact.CHeader,
    header_count: usize,
    has_body_b64: bool,
    body_b64: exact.CStr,
};

pub const CTransferEvent = extern struct {
    id: exact.CStr,
    kind: i32,
    bytes_done: u64,
    has_total: bool,
    bytes_total: u64,
    has_status: bool,
    status: u16,
    has_error: bool,
    error_msg: exact.CStr,
    headers: ?[*]const exact.CHeader,
    header_count: usize,
    has_body_b64: bool,
    body_b64: exact.CStr,
};

pub const CTransferReply = extern struct {
    ok: bool,
    value: exact.Bytes,
    code: exact.CStr,
    message: exact.CStr,
};

pub const CTransferCb = *const fn (?*exact.Call, *const CTransferReply, ?*anyopaque) callconv(.c) void;
pub const CTransferEventCb = *const fn (*exact.Runtime, *const CTransferEvent, ?*anyopaque) callconv(.c) void;

pub const CWsCbs = extern struct {
    on_open: ?*const fn (*exact.Runtime, u64, exact.CStr, ?[*]const exact.CHeader, usize, ?*anyopaque) callconv(.c) void = null,
    on_message: ?*const fn (*exact.Runtime, u64, i32, exact.Bytes, ?*anyopaque) callconv(.c) void = null,
    on_sent: ?*const fn (*exact.Runtime, u64, u64, bool, exact.CStr, ?*anyopaque) callconv(.c) void = null,
    on_closed: ?*const fn (*exact.Runtime, u64, u16, exact.CStr, bool, ?*anyopaque) callconv(.c) void = null,
    on_failed: ?*const fn (*exact.Runtime, u64, *const CWsError, ?*anyopaque) callconv(.c) void = null,
    on_drop: ?exact.CDropCb = null,
};

extern fn exact_zig_http_open(
    *exact.Runtime,
    u64,
    ?[*]const u8,
    usize,
    ?[*]const u8,
    usize,
    ?[*]const exact.CHeader,
    usize,
    bool,
    u64,
    *const CHttpOpenOpts,
    *const CHttpStreamCbs,
    ?*anyopaque,
) callconv(.c) u64;
extern fn exact_zig_http_read(*exact.Runtime, u64) callconv(.c) void;
extern fn exact_zig_http_body_chunk(*exact.Runtime, u64, ?[*]const u8, usize, bool, bool) callconv(.c) void;
extern fn exact_zig_http_cancel(*exact.Runtime, u64) callconv(.c) void;

extern fn exact_zig_transfer_start(
    *exact.Call,
    bool,
    ?[*]const u8,
    usize,
    ?[*]const u8,
    usize,
    ?[*]const u8,
    usize,
    ?[*]const exact.CHeader,
    usize,
    ?[*]const u8,
    usize,
    ?[*]const u8,
    usize,
    ?[*]const u8,
    usize,
    CTransferCb,
    ?exact.CDropCb,
    ?*anyopaque,
) callconv(.c) u64;
extern fn exact_zig_transfer_list(*exact.Call, CTransferCb, ?exact.CDropCb, ?*anyopaque) callconv(.c) u64;
extern fn exact_zig_transfer_status(*exact.Call, ?[*]const u8, usize, CTransferCb, ?exact.CDropCb, ?*anyopaque) callconv(.c) u64;
extern fn exact_zig_transfer_cancel(*exact.Call, ?[*]const u8, usize, CTransferCb, ?exact.CDropCb, ?*anyopaque) callconv(.c) u64;
extern fn exact_zig_transfer_forget(*exact.Call, ?[*]const u8, usize, CTransferCb, ?exact.CDropCb, ?*anyopaque) callconv(.c) u64;
extern fn exact_zig_transfer_on_event(*exact.Runtime, CTransferEventCb, ?exact.CDropCb, ?*anyopaque) callconv(.c) u64;
extern fn exact_zig_transfer_off_event(*exact.Runtime, u64) callconv(.c) void;
extern fn exact_zig_transfer_decode_info(*exact.Runtime, ?[*]const u8, usize, *CTransferInfo) callconv(.c) bool;
extern fn exact_zig_transfer_decode_opt_info(*exact.Runtime, ?[*]const u8, usize, *bool, *CTransferInfo) callconv(.c) bool;
extern fn exact_zig_transfer_list_has(*exact.Runtime, ?[*]const u8, usize, ?[*]const u8, usize) callconv(.c) bool;

extern fn exact_zig_ws_connect(
    *exact.Runtime,
    u64,
    ?[*]const u8,
    usize,
    ?[*]const exact.CHeader,
    usize,
    ?[*]const exact.CStr,
    usize,
    *const CWsCbs,
    ?*anyopaque,
) callconv(.c) u64;
extern fn exact_zig_ws_send(*exact.Runtime, u64, i32, ?[*]const u8, usize) callconv(.c) u64;
extern fn exact_zig_ws_read(*exact.Runtime, u64, u32) callconv(.c) void;
extern fn exact_zig_ws_close(*exact.Runtime, u64, u16, ?[*]const u8, usize) callconv(.c) void;
extern fn exact_zig_ws_drop(*exact.Runtime, u64) callconv(.c) void;
extern fn exact_zig_net_error_kind_name(i32) callconv(.c) exact.CStr;
extern fn exact_zig_http_error_code(i32) callconv(.c) exact.CStr;
extern fn exact_zig_ws_error_code(i32) callconv(.c) exact.CStr;
extern fn exact_zig_transfer_error_kind(?[*]const u8, usize) callconv(.c) i32;
extern fn exact_zig_transfer_error_code(?[*]const u8, usize) callconv(.c) exact.CStr;

// --- Idiomatic Zig types ---
pub const ErrorKind = enum(i32) {
    other = abi.NET_ERR_OTHER,
    timeout = abi.NET_ERR_TIMEOUT,
    no_connection = abi.NET_ERR_NO_CONNECTION,
    name_not_found = abi.NET_ERR_NAME_NOT_FOUND,
    tls = abi.NET_ERR_TLS,
    refused_by_grant = abi.NET_ERR_REFUSED_BY_GRANT,
    cancelled = abi.NET_ERR_CANCELLED,
    http_status = abi.NET_ERR_HTTP_STATUS,
    invalid_input = abi.NET_ERR_INVALID_INPUT,
    protocol = abi.NET_ERR_PROTOCOL,
    unsent = abi.NET_ERR_UNSENT,

    pub fn fromWire(raw: i32) ErrorKind {
        return switch (raw) {
            abi.NET_ERR_TIMEOUT => .timeout,
            abi.NET_ERR_NO_CONNECTION => .no_connection,
            abi.NET_ERR_NAME_NOT_FOUND => .name_not_found,
            abi.NET_ERR_TLS => .tls,
            abi.NET_ERR_REFUSED_BY_GRANT => .refused_by_grant,
            abi.NET_ERR_CANCELLED => .cancelled,
            abi.NET_ERR_HTTP_STATUS => .http_status,
            abi.NET_ERR_INVALID_INPUT => .invalid_input,
            abi.NET_ERR_PROTOCOL => .protocol,
            abi.NET_ERR_UNSENT => .unsent,
            else => .other,
        };
    }

    pub fn name(self: ErrorKind) []const u8 {
        return exact_zig_net_error_kind_name(@intFromEnum(self)).slice();
    }
};

pub const HttpError = struct {
    kind: ErrorKind,
    code: []const u8,
    message: []const u8,
};

pub const HttpProgress = struct {
    upload: bool,
    bytes_done: u64,
    bytes_total: ?u64,
};

pub const HttpOpenOpts = struct {
    body_kind: i32 = abi.HTTP_BODY_NONE,
    body_data: ?[]const u8 = null,
    stream_len: ?u64 = null,
    body_file_path: ?[]const u8 = null,
    body_file_start: u64 = 0,
    body_file_len: ?u64 = null,
    response_kind: i32 = abi.HTTP_RESPONSE_STREAM,
    save_file_path: ?[]const u8 = null,
    report_progress: bool = false,
};

pub const HttpStreamCbs = struct {
    on_head: ?*const fn (?*exact.Call, u64, u16, []const exact.Header, ?*anyopaque) void = null,
    on_chunk: ?*const fn (?*exact.Call, u64, []const u8, bool, ?*anyopaque) void = null,
    on_body_want: ?*const fn (?*exact.Call, u64, usize, ?*anyopaque) void = null,
    on_progress: ?*const fn (?*exact.Call, u64, HttpProgress, ?*anyopaque) void = null,
    on_file_done: ?*const fn (?*exact.Call, u64, u64, ?*anyopaque) void = null,
    on_failed: ?*const fn (?*exact.Call, u64, HttpError, ?*anyopaque) void = null,
    on_drop: ?exact.DropCb = null,
};

const HttpStreamThunk = struct {
    rt: *exact.Runtime,
    cbs: HttpStreamCbs,
    ctx: ?*anyopaque,

    fn cHead(call: ?*exact.Call, req_id: u64, status: u16, hdrs: ?[*]const exact.CHeader, n: usize, ud: ?*anyopaque) callconv(.c) void {
        const self: *HttpStreamThunk = @ptrCast(@alignCast(ud orelse return));
        if (self.cbs.on_head) |f| {
            const zh = exact.copyCHeaders(self.rt.turnAllocator(), hdrs, n);
            f(call, req_id, status, zh, self.ctx);
        }
    }
    fn cChunk(call: ?*exact.Call, req_id: u64, chunk: exact.Bytes, done: bool, ud: ?*anyopaque) callconv(.c) void {
        const self: *HttpStreamThunk = @ptrCast(@alignCast(ud orelse return));
        const f = self.cbs.on_chunk;
        const ctx = self.ctx;
        if (done) exact.allocator.destroy(self);
        if (f) |cb| cb(call, req_id, chunk.slice(), done, ctx);
    }
    fn cBodyWant(call: ?*exact.Call, req_id: u64, max_bytes: usize, ud: ?*anyopaque) callconv(.c) void {
        const self: *HttpStreamThunk = @ptrCast(@alignCast(ud orelse return));
        if (self.cbs.on_body_want) |f| f(call, req_id, max_bytes, self.ctx);
    }
    fn cProgress(call: ?*exact.Call, req_id: u64, p: *const CHttpProgress, ud: ?*anyopaque) callconv(.c) void {
        const self: *HttpStreamThunk = @ptrCast(@alignCast(ud orelse return));
        if (self.cbs.on_progress) |f| {
            f(call, req_id, .{
                .upload = p.upload,
                .bytes_done = p.bytes_done,
                .bytes_total = if (p.has_total) p.bytes_total else null,
            }, self.ctx);
        }
    }
    fn cFileDone(call: ?*exact.Call, req_id: u64, written: u64, ud: ?*anyopaque) callconv(.c) void {
        const self: *HttpStreamThunk = @ptrCast(@alignCast(ud orelse return));
        const f = self.cbs.on_file_done;
        const ctx = self.ctx;
        exact.allocator.destroy(self);
        if (f) |cb| cb(call, req_id, written, ctx);
    }
    fn cFailed(call: ?*exact.Call, req_id: u64, err: *const CHttpError, ud: ?*anyopaque) callconv(.c) void {
        const self: *HttpStreamThunk = @ptrCast(@alignCast(ud orelse return));
        const f = self.cbs.on_failed;
        const ctx = self.ctx;
        exact.allocator.destroy(self);
        if (f) |cb| cb(call, req_id, .{
            .kind = ErrorKind.fromWire(err.kind),
            .code = exact_zig_http_error_code(err.kind).slice(),
            .message = err.message.slice(),
        }, ctx);
    }
    fn cDrop(ud: ?*anyopaque) callconv(.c) void {
        const self: *HttpStreamThunk = @ptrCast(@alignCast(ud orelse return));
        const f = self.cbs.on_drop;
        const ctx = self.ctx;
        exact.allocator.destroy(self);
        if (f) |cb| cb(ctx);
    }
};

pub fn openRequest(
    rt: *exact.Runtime,
    call_id: u64,
    req: *exact.HttpRequest,
    opts: HttpOpenOpts,
    cbs: HttpStreamCbs,
    ctx: ?*anyopaque,
) u64 {
    const thunk = exact.allocator.create(HttpStreamThunk) catch @trap();
    thunk.* = .{ .rt = rt, .cbs = cbs, .ctx = ctx };

    var chdrs: std.ArrayList(exact.CHeader) = .empty;
    defer chdrs.deinit(exact.allocator);
    for (req.headers.items) |h| {
        chdrs.append(exact.allocator, .{
            .name = exact.CStr.fromSlice(h.name),
            .value = exact.CStr.fromSlice(h.value),
        }) catch @trap();
    }
    const bf_z = if (opts.body_file_path) |p| exact.allocator.dupeZ(u8, p) catch @trap() else null;
    defer if (bf_z) |z| exact.allocator.free(z);
    const sf_z = if (opts.save_file_path) |p| exact.allocator.dupeZ(u8, p) catch @trap() else null;
    defer if (sf_z) |z| exact.allocator.free(z);

    const bdata = opts.body_data orelse req.body_bytes;
    const copts = CHttpOpenOpts{
        .body_kind = opts.body_kind,
        .body_data = if (bdata) |s| (if (s.len > 0) s.ptr else null) else null,
        .body_len = if (bdata) |s| s.len else 0,
        .has_stream_len = opts.stream_len != null,
        .stream_len = opts.stream_len orelse 0,
        .body_file_path = if (bf_z) |z| z.ptr else null,
        .body_file_start = opts.body_file_start,
        .has_body_file_len = opts.body_file_len != null,
        .body_file_len = opts.body_file_len orelse 0,
        .response_kind = opts.response_kind,
        .save_file_path = if (sf_z) |z| z.ptr else null,
        .report_progress = opts.report_progress,
    };
    const ccbs = CHttpStreamCbs{
        .on_head = HttpStreamThunk.cHead,
        .on_chunk = HttpStreamThunk.cChunk,
        .on_body_want = HttpStreamThunk.cBodyWant,
        .on_progress = HttpStreamThunk.cProgress,
        .on_file_done = HttpStreamThunk.cFileDone,
        .on_failed = HttpStreamThunk.cFailed,
        .on_drop = HttpStreamThunk.cDrop,
    };
    return exact_zig_http_open(
        rt,
        call_id,
        if (req.method.len > 0) req.method.ptr else null,
        req.method.len,
        if (req.url.len > 0) req.url.ptr else null,
        req.url.len,
        if (chdrs.items.len > 0) chdrs.items.ptr else null,
        chdrs.items.len,
        req.has_timeout,
        req.timeout_ms,
        &copts,
        &ccbs,
        thunk,
    );
}

pub fn httpRead(rt: *exact.Runtime, req_id: u64) void {
    exact_zig_http_read(rt, req_id);
}

pub fn httpBodyChunk(rt: *exact.Runtime, req_id: u64, data: ?[]const u8, eof: bool) void {
    exact_zig_http_body_chunk(
        rt,
        req_id,
        if (data) |d| (if (d.len > 0) d.ptr else null) else null,
        if (data) |d| d.len else 0,
        data != null,
        eof,
    );
}

pub fn httpCancel(rt: *exact.Runtime, req_id: u64) void {
    exact_zig_http_cancel(rt, req_id);
}

// --- Background transfers ---
pub const TransferStartOpts = struct {
    method: ?[]const u8 = null,
    headers: []const exact.Header = &.{},
    /// Asks Android 14 and later for a user-initiated data transfer job, whose progress
    /// notification shows this title and body. Other systems ignore it.
    notice_title: ?[]const u8 = null,
    notice_body: ?[]const u8 = null,
};

pub const TransferInfo = struct {
    id: []const u8,
    direction: []const u8,
    url: []const u8,
    file_path: []const u8,
    state: []const u8,
    bytes_done: u64,
    bytes_total: ?u64,
    status: ?u16,
    error_msg: ?[]const u8,
    headers: []const exact.Header,
    body_b64: ?[]const u8,

    pub fn header(self: TransferInfo, name: []const u8) ?[]const u8 {
        for (self.headers) |h| {
            if (std.ascii.eqlIgnoreCase(h.name, name)) return h.value;
        }
        return null;
    }
};

pub const TransferEvent = struct {
    id: []const u8,
    kind: i32,
    bytes_done: u64,
    bytes_total: ?u64,
    status: ?u16,
    error_msg: ?[]const u8,
    headers: []const exact.Header,
    body_b64: ?[]const u8,

    pub fn header(self: TransferEvent, name: []const u8) ?[]const u8 {
        for (self.headers) |h| {
            if (std.ascii.eqlIgnoreCase(h.name, name)) return h.value;
        }
        return null;
    }
};

pub const TransferReply = struct {
    ok: bool,
    value: []const u8,
    code: []const u8,
    message: []const u8,

    pub fn errorKind(self: TransferReply) ErrorKind {
        return ErrorKind.fromWire(
            exact_zig_transfer_error_kind(if (self.code.len > 0) self.code.ptr else null, self.code.len),
        );
    }

    pub fn errorCode(self: TransferReply) []const u8 {
        return exact_zig_transfer_error_code(if (self.code.len > 0) self.code.ptr else null, self.code.len).slice();
    }
};

pub const TransferCb = *const fn (*exact.Call, TransferReply, ?*anyopaque) void;
pub const TransferEventCb = *const fn (*exact.Runtime, TransferEvent, ?*anyopaque) void;

const TransferThunk = struct {
    cb: TransferCb,
    on_drop: ?exact.DropCb,
    ctx: ?*anyopaque,

    fn cReply(call: ?*exact.Call, r: *const CTransferReply, ud: ?*anyopaque) callconv(.c) void {
        const self: *TransferThunk = @ptrCast(@alignCast(ud orelse return));
        const cb = self.cb;
        const ctx = self.ctx;
        exact.allocator.destroy(self);
        if (call) |c| {
            cb(c, .{
                .ok = r.ok,
                .value = r.value.slice(),
                .code = r.code.slice(),
                .message = r.message.slice(),
            }, ctx);
        }
    }
    fn cDrop(ud: ?*anyopaque) callconv(.c) void {
        const self: *TransferThunk = @ptrCast(@alignCast(ud orelse return));
        const f = self.on_drop;
        const ctx = self.ctx;
        exact.allocator.destroy(self);
        if (f) |cb| cb(ctx);
    }
};

const TransferSubThunk = struct {
    cb: TransferEventCb,
    on_drop: ?exact.DropCb,
    ctx: ?*anyopaque,

    fn cEvent(rt: *exact.Runtime, ev: *const CTransferEvent, ud: ?*anyopaque) callconv(.c) void {
        const self: *TransferSubThunk = @ptrCast(@alignCast(ud orelse return));
        const zh = exact.copyCHeaders(rt.turnAllocator(), ev.headers, ev.header_count);
        self.cb(rt, .{
            .id = ev.id.slice(),
            .kind = ev.kind,
            .bytes_done = ev.bytes_done,
            .bytes_total = if (ev.has_total) ev.bytes_total else null,
            .status = if (ev.has_status) ev.status else null,
            .error_msg = if (ev.has_error) ev.error_msg.slice() else null,
            .headers = zh,
            .body_b64 = if (ev.has_body_b64) ev.body_b64.slice() else null,
        }, self.ctx);
    }
    fn cDrop(ud: ?*anyopaque) callconv(.c) void {
        const self: *TransferSubThunk = @ptrCast(@alignCast(ud orelse return));
        const f = self.on_drop;
        const ctx = self.ctx;
        exact.allocator.destroy(self);
        if (f) |cb| cb(ctx);
    }
};

fn infoFromC(rt: *exact.Runtime, c: CTransferInfo) TransferInfo {
    const zh = exact.copyCHeaders(rt.turnAllocator(), c.headers, c.header_count);
    return .{
        .id = c.id.slice(),
        .direction = c.direction.slice(),
        .url = c.url.slice(),
        .file_path = c.file_path.slice(),
        .state = c.state.slice(),
        .bytes_done = c.bytes_done,
        .bytes_total = if (c.has_total) c.bytes_total else null,
        .status = if (c.has_status) c.status else null,
        .error_msg = if (c.has_error) c.error_msg.slice() else null,
        .headers = zh,
        .body_b64 = if (c.has_body_b64) c.body_b64.slice() else null,
    };
}

pub const transfers = struct {
    fn startImpl(
        call: *exact.Call,
        is_upload: bool,
        id: []const u8,
        url: []const u8,
        path: []const u8,
        opts: TransferStartOpts,
        ctx: ?*anyopaque,
        cb: TransferCb,
        on_drop: ?exact.DropCb,
    ) u64 {
        const t = exact.allocator.create(TransferThunk) catch @trap();
        t.* = .{ .cb = cb, .on_drop = on_drop, .ctx = ctx };
        const method = opts.method orelse (if (is_upload) "PUT" else "GET");
        var ch: std.ArrayList(exact.CHeader) = .empty;
        defer ch.deinit(exact.allocator);
        for (opts.headers) |h| {
            ch.append(exact.allocator, .{
                .name = exact.CStr.fromSlice(h.name),
                .value = exact.CStr.fromSlice(h.value),
            }) catch @trap();
        }
        return exact_zig_transfer_start(
            call,
            is_upload,
            if (id.len > 0) id.ptr else null,
            id.len,
            if (method.len > 0) method.ptr else null,
            method.len,
            if (url.len > 0) url.ptr else null,
            url.len,
            if (ch.items.len > 0) ch.items.ptr else null,
            ch.items.len,
            if (path.len > 0) path.ptr else null,
            path.len,
            if (opts.notice_title) |v| v.ptr else null,
            if (opts.notice_title) |v| v.len else 0,
            if (opts.notice_body) |v| v.ptr else null,
            if (opts.notice_body) |v| v.len else 0,
            TransferThunk.cReply,
            TransferThunk.cDrop,
            t,
        );
    }

    pub fn startDownload(
        call: *exact.Call,
        id: []const u8,
        url: []const u8,
        path: []const u8,
        ctx: ?*anyopaque,
        cb: TransferCb,
        on_drop: ?exact.DropCb,
    ) u64 {
        return startImpl(call, false, id, url, path, .{}, ctx, cb, on_drop);
    }

    pub fn startDownloadWith(
        call: *exact.Call,
        id: []const u8,
        url: []const u8,
        path: []const u8,
        opts: TransferStartOpts,
        ctx: ?*anyopaque,
        cb: TransferCb,
        on_drop: ?exact.DropCb,
    ) u64 {
        return startImpl(call, false, id, url, path, opts, ctx, cb, on_drop);
    }

    pub fn startUpload(
        call: *exact.Call,
        id: []const u8,
        url: []const u8,
        path: []const u8,
        ctx: ?*anyopaque,
        cb: TransferCb,
        on_drop: ?exact.DropCb,
    ) u64 {
        return startImpl(call, true, id, url, path, .{}, ctx, cb, on_drop);
    }

    pub fn startUploadWith(
        call: *exact.Call,
        id: []const u8,
        url: []const u8,
        path: []const u8,
        opts: TransferStartOpts,
        ctx: ?*anyopaque,
        cb: TransferCb,
        on_drop: ?exact.DropCb,
    ) u64 {
        return startImpl(call, true, id, url, path, opts, ctx, cb, on_drop);
    }

    pub fn list(call: *exact.Call, ctx: ?*anyopaque, cb: TransferCb, on_drop: ?exact.DropCb) u64 {
        const t = exact.allocator.create(TransferThunk) catch @trap();
        t.* = .{ .cb = cb, .on_drop = on_drop, .ctx = ctx };
        return exact_zig_transfer_list(call, TransferThunk.cReply, TransferThunk.cDrop, t);
    }

    pub fn status(call: *exact.Call, id: []const u8, ctx: ?*anyopaque, cb: TransferCb, on_drop: ?exact.DropCb) u64 {
        const t = exact.allocator.create(TransferThunk) catch @trap();
        t.* = .{ .cb = cb, .on_drop = on_drop, .ctx = ctx };
        return exact_zig_transfer_status(call, if (id.len > 0) id.ptr else null, id.len, TransferThunk.cReply, TransferThunk.cDrop, t);
    }

    pub fn cancel(call: *exact.Call, id: []const u8, ctx: ?*anyopaque, cb: TransferCb, on_drop: ?exact.DropCb) u64 {
        const t = exact.allocator.create(TransferThunk) catch @trap();
        t.* = .{ .cb = cb, .on_drop = on_drop, .ctx = ctx };
        return exact_zig_transfer_cancel(call, if (id.len > 0) id.ptr else null, id.len, TransferThunk.cReply, TransferThunk.cDrop, t);
    }

    pub fn forget(call: *exact.Call, id: []const u8, ctx: ?*anyopaque, cb: TransferCb, on_drop: ?exact.DropCb) u64 {
        const t = exact.allocator.create(TransferThunk) catch @trap();
        t.* = .{ .cb = cb, .on_drop = on_drop, .ctx = ctx };
        return exact_zig_transfer_forget(call, if (id.len > 0) id.ptr else null, id.len, TransferThunk.cReply, TransferThunk.cDrop, t);
    }

    pub fn onEvent(rt: *exact.Runtime, ctx: ?*anyopaque, cb: TransferEventCb, on_drop: ?exact.DropCb) u64 {
        const t = exact.allocator.create(TransferSubThunk) catch @trap();
        t.* = .{ .cb = cb, .on_drop = on_drop, .ctx = ctx };
        return exact_zig_transfer_on_event(rt, TransferSubThunk.cEvent, TransferSubThunk.cDrop, t);
    }

    pub fn offEvent(rt: *exact.Runtime, sub_id: u64) void {
        exact_zig_transfer_off_event(rt, sub_id);
    }

    pub fn decodeInfo(rt: *exact.Runtime, encoded: []const u8) ?TransferInfo {
        var cinfo: CTransferInfo = undefined;
        if (!exact_zig_transfer_decode_info(rt, if (encoded.len > 0) encoded.ptr else null, encoded.len, &cinfo)) {
            return null;
        }
        return infoFromC(rt, cinfo);
    }

    pub fn decodeOptInfo(rt: *exact.Runtime, encoded: []const u8) ??TransferInfo {
        var found: bool = false;
        var cinfo: CTransferInfo = undefined;
        if (!exact_zig_transfer_decode_opt_info(rt, if (encoded.len > 0) encoded.ptr else null, encoded.len, &found, &cinfo)) {
            return null;
        }
        return if (found) infoFromC(rt, cinfo) else @as(?TransferInfo, null);
    }

    pub fn listContains(rt: *exact.Runtime, encoded: []const u8, id: []const u8) bool {
        return exact_zig_transfer_list_has(
            rt,
            if (encoded.len > 0) encoded.ptr else null,
            encoded.len,
            if (id.len > 0) id.ptr else null,
            id.len,
        );
    }
};

// --- WebSockets ---
pub const WsError = struct {
    kind: ErrorKind,
    code: []const u8,
    status: ?u16,
    headers: []const exact.Header,
    message: []const u8,

    pub fn header(self: WsError, name: []const u8) ?[]const u8 {
        for (self.headers) |h| {
            if (std.ascii.eqlIgnoreCase(h.name, name)) return h.value;
        }
        return null;
    }
};

pub const WsCbs = struct {
    on_open: ?*const fn (*exact.Runtime, u64, []const u8, []const exact.Header, ?*anyopaque) void = null,
    on_message: ?*const fn (*exact.Runtime, u64, i32, []const u8, ?*anyopaque) void = null,
    on_sent: ?*const fn (*exact.Runtime, u64, u64, bool, []const u8, ?*anyopaque) void = null,
    on_closed: ?*const fn (*exact.Runtime, u64, u16, []const u8, bool, ?*anyopaque) void = null,
    on_failed: ?*const fn (*exact.Runtime, u64, WsError, ?*anyopaque) void = null,
    on_drop: ?exact.DropCb = null,
};

const WsThunk = struct {
    cbs: WsCbs,
    ctx: ?*anyopaque,

    fn cOpen(rt: *exact.Runtime, sid: u64, proto: exact.CStr, hdrs: ?[*]const exact.CHeader, n: usize, ud: ?*anyopaque) callconv(.c) void {
        const self: *WsThunk = @ptrCast(@alignCast(ud orelse return));
        if (self.cbs.on_open) |f| {
            const zh = exact.copyCHeaders(rt.turnAllocator(), hdrs, n);
            f(rt, sid, proto.slice(), zh, self.ctx);
        }
    }
    fn cMessage(rt: *exact.Runtime, sid: u64, kind: i32, payload: exact.Bytes, ud: ?*anyopaque) callconv(.c) void {
        const self: *WsThunk = @ptrCast(@alignCast(ud orelse return));
        if (self.cbs.on_message) |f| f(rt, sid, kind, payload.slice(), self.ctx);
    }
    fn cSent(rt: *exact.Runtime, sid: u64, seq: u64, ok: bool, reason: exact.CStr, ud: ?*anyopaque) callconv(.c) void {
        const self: *WsThunk = @ptrCast(@alignCast(ud orelse return));
        if (self.cbs.on_sent) |f| f(rt, sid, seq, ok, reason.slice(), self.ctx);
    }
    fn cClosed(rt: *exact.Runtime, sid: u64, code: u16, reason: exact.CStr, clean: bool, ud: ?*anyopaque) callconv(.c) void {
        const self: *WsThunk = @ptrCast(@alignCast(ud orelse return));
        const f = self.cbs.on_closed;
        const ctx = self.ctx;
        exact.allocator.destroy(self);
        if (f) |cb| cb(rt, sid, code, reason.slice(), clean, ctx);
    }
    fn cFailed(rt: *exact.Runtime, sid: u64, err: *const CWsError, ud: ?*anyopaque) callconv(.c) void {
        const self: *WsThunk = @ptrCast(@alignCast(ud orelse return));
        const f = self.cbs.on_failed;
        const ctx = self.ctx;
        exact.allocator.destroy(self);
        if (f) |cb| {
            const zh = exact.copyCHeaders(rt.turnAllocator(), err.headers, err.header_count);
            cb(rt, sid, .{
                .kind = ErrorKind.fromWire(err.kind),
                .code = exact_zig_ws_error_code(err.kind).slice(),
                .status = if (err.has_status) err.status else null,
                .headers = zh,
                .message = err.message.slice(),
            }, ctx);
        }
    }
    fn cDrop(ud: ?*anyopaque) callconv(.c) void {
        const self: *WsThunk = @ptrCast(@alignCast(ud orelse return));
        const f = self.cbs.on_drop;
        const ctx = self.ctx;
        exact.allocator.destroy(self);
        if (f) |cb| cb(ctx);
    }
};

pub const ws = struct {
    pub fn connect(
        rt: *exact.Runtime,
        call_id: u64,
        url: []const u8,
        headers: []const exact.Header,
        protocols: []const []const u8,
        cbs: WsCbs,
        ctx: ?*anyopaque,
    ) u64 {
        const t = exact.allocator.create(WsThunk) catch @trap();
        t.* = .{ .cbs = cbs, .ctx = ctx };
        var ch: std.ArrayList(exact.CHeader) = .empty;
        defer ch.deinit(exact.allocator);
        for (headers) |h| {
            ch.append(exact.allocator, .{
                .name = exact.CStr.fromSlice(h.name),
                .value = exact.CStr.fromSlice(h.value),
            }) catch @trap();
        }
        var cp: std.ArrayList(exact.CStr) = .empty;
        defer cp.deinit(exact.allocator);
        for (protocols) |p| {
            cp.append(exact.allocator, exact.CStr.fromSlice(p)) catch @trap();
        }
        const ccbs = CWsCbs{
            .on_open = WsThunk.cOpen,
            .on_message = WsThunk.cMessage,
            .on_sent = WsThunk.cSent,
            .on_closed = WsThunk.cClosed,
            .on_failed = WsThunk.cFailed,
            .on_drop = WsThunk.cDrop,
        };
        return exact_zig_ws_connect(
            rt,
            call_id,
            if (url.len > 0) url.ptr else null,
            url.len,
            if (ch.items.len > 0) ch.items.ptr else null,
            ch.items.len,
            if (cp.items.len > 0) cp.items.ptr else null,
            cp.items.len,
            &ccbs,
            t,
        );
    }

    pub fn sendText(rt: *exact.Runtime, sock_id: u64, text: []const u8) u64 {
        return exact_zig_ws_send(rt, sock_id, abi.WS_TEXT, if (text.len > 0) text.ptr else null, text.len);
    }

    pub fn sendBinary(rt: *exact.Runtime, sock_id: u64, bytes: []const u8) u64 {
        return exact_zig_ws_send(rt, sock_id, abi.WS_BINARY, if (bytes.len > 0) bytes.ptr else null, bytes.len);
    }

    pub fn sendPing(rt: *exact.Runtime, sock_id: u64, bytes: []const u8) u64 {
        return exact_zig_ws_send(rt, sock_id, abi.WS_PING, if (bytes.len > 0) bytes.ptr else null, bytes.len);
    }

    pub fn sendPong(rt: *exact.Runtime, sock_id: u64, bytes: []const u8) u64 {
        return exact_zig_ws_send(rt, sock_id, abi.WS_PONG, if (bytes.len > 0) bytes.ptr else null, bytes.len);
    }

    pub fn read(rt: *exact.Runtime, sock_id: u64, credits: u32) void {
        exact_zig_ws_read(rt, sock_id, credits);
    }

    pub fn close(rt: *exact.Runtime, sock_id: u64, code: u16, reason: []const u8) void {
        exact_zig_ws_close(rt, sock_id, code, if (reason.len > 0) reason.ptr else null, reason.len);
    }

    pub fn drop(rt: *exact.Runtime, sock_id: u64) void {
        exact_zig_ws_drop(rt, sock_id);
    }
};
