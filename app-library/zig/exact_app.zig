//! Zig 0.15.2 SDK and runtime for compiled app code beside `app.contract` (LLP 1279 D1, D4, D6, step 6d).
//! Delegates turns, work items, services, networking, and IBSL v1 table lifetimes to the single
//! C interface (`exact_zig_bridge.c` over `exact_app.h`, `exact_services.h`, `exact_net.h`).

const std = @import("std");
const builtin = @import("builtin");

pub const abi = @import("exact_abi.zig");
pub const json = @import("exact_json.zig");
pub const slab = @import("exact_slab.zig");
pub const services = @import("exact_services.zig");
pub const net = @import("exact_net.zig");

pub const Rows = slab.Rows;

pub const LIBRARY_VERSION: u32 = abi.LIBRARY_VERSION;
pub const SESSION: u64 = abi.SESSION;
pub const EXPORT_SOURCE: f64 = abi.EXPORT_SOURCE;
pub const EXPORT_FUNCTION: f64 = abi.EXPORT_FUNCTION;

// Re-export service and networking namespaces directly on `exact`.
pub const timers = services.timers;
pub const life = services.life;
pub const secrets = services.secrets;
pub const files = services.files;
pub const background = services.background;
pub const packages = services.packages;
pub const platform = services.platform;
pub const stream = services.stream;
pub const refresh = services.refresh;
pub const refreshMany = services.refreshMany;
pub const refreshAll = services.refreshAll;
pub const Refresher = services.Refresher;
pub const onWake = services.onWake;
pub const offWake = services.offWake;
pub const nowMs = services.nowMs;
pub const monoNs = services.monoNs;
pub const randomBytes = services.randomBytes;
pub const SvcReply = services.SvcReply;
pub const SvcCb = services.SvcCb;
pub const PkgReply = services.PkgReply;
pub const PkgCb = services.PkgCb;
pub const PkgEventCb = services.PkgEventCb;
pub const TimerCb = services.TimerCb;
pub const LifeCb = services.LifeCb;
pub const FileWatchCb = services.FileWatchCb;
pub const StreamDemandCb = services.StreamDemandCb;
pub const WakeCb = services.WakeCb;
pub const PlatformHandles = services.PlatformHandles;
pub const PlatformKind = services.PlatformKind;
pub const transfers = net.transfers;
pub const TransferStartOpts = net.TransferStartOpts;
pub const ws = net.ws;
pub const HttpStreamCbs = net.HttpStreamCbs;
pub const HttpOpenOpts = net.HttpOpenOpts;
pub const NetErrorKind = net.ErrorKind;
pub const HttpError = net.HttpError;
pub const HttpProgress = net.HttpProgress;
pub const TransferInfo = net.TransferInfo;
pub const TransferEvent = net.TransferEvent;
pub const TransferReply = net.TransferReply;
pub const WsCbs = net.WsCbs;
pub const WsError = net.WsError;

// --- C ABI structs matching app-library/abi/include/exact_library.h & exact_app.h ---
pub const Bytes = extern struct {
    data: ?[*]const u8 = null,
    length: usize = 0,

    pub fn slice(self: Bytes) []const u8 {
        if (self.length == 0) return &.{};
        return self.data.?[0..self.length];
    }

    pub fn fromSlice(s: []const u8) Bytes {
        return .{
            .data = if (s.len > 0) s.ptr else null,
            .length = s.len,
        };
    }
};

pub const CStr = extern struct {
    data: ?[*]const u8 = null,
    len: usize = 0,

    pub fn slice(self: CStr) []const u8 {
        if (self.len == 0) return &.{};
        return self.data.?[0..self.len];
    }

    pub fn fromSlice(s: []const u8) CStr {
        return .{
            .data = if (s.len > 0) s.ptr else null,
            .len = s.len,
        };
    }
};

pub const CHeader = extern struct {
    name: CStr,
    value: CStr,
};

pub const TableRef = extern struct {
    owned: ?*anyopaque = null,
    held: ?*anyopaque = null,
};

pub const View = extern struct {
    handle: u64,
    bytes: Bytes,
};

pub const Batch = extern struct {
    records: Bytes,
    views: ?[*]const View,
    view_count: usize,
};

pub const Host = extern struct {
    opening: u64,
    context: ?*anyopaque,
    wake: ?*const fn (?*anyopaque, u64) callconv(.c) void,
};

pub const Platform = extern struct {
    java_vm: ?*anyopaque,
    class_loader: ?*anyopaque,
};

pub const DirectArg = extern union {
    view: View,
    bytes: Bytes,
    number: f64,
    boolean: u8,
};

pub const DirectFn = *const fn (?[*]const DirectArg, ?*anyopaque) callconv(.c) i32;

pub const Library = extern struct {
    version: u32,
    size: u32,
    exports: Bytes,
    functions: ?[*]const ?*const anyopaque,
    function_count: usize,
    open: *const fn (?*const Host) callconv(.c) ?*anyopaque,
    turn: *const fn (?*anyopaque, ?*const Batch, ?*Batch) callconv(.c) i32,
    release: *const fn (?*anyopaque) callconv(.c) void,
    close: *const fn (?*anyopaque) callconv(.c) void,
    drop_view: ?*const fn (u64) callconv(.c) void = null,
};

pub const CHttpReply = extern struct {
    ok: bool,
    status: u16,
    headers: ?[*]const CHeader,
    header_count: usize,
    body: Bytes,
    error_msg: CStr,
    error_kind: c_int,
};

pub const CDropCb = *const fn (?*anyopaque) callconv(.c) void;
pub const CHttpCb = *const fn (?*Call, *const CHttpReply, ?*anyopaque) callconv(.c) void;
pub const CAppOpenCb = *const fn (*Runtime) callconv(.c) ?*anyopaque;
pub const CAppCloseCb = *const fn (?*anyopaque) callconv(.c) void;
pub const CDispatchCb = *const fn (
    *Runtime,
    *Call,
    ?[*]const u8,
    usize,
    ?[*]const u8,
    usize,
    ?[*]const View,
    usize,
) callconv(.c) bool;

// --- C bridge externs implemented in `exact_zig_bridge.c` ---
extern fn exact_zig_rt_open(?*const Host, ?CAppOpenCb, ?CAppCloseCb, ?CDispatchCb) callconv(.c) ?*anyopaque;
extern fn exact_zig_rt_turn(?*anyopaque, ?*const Batch, ?*Batch) callconv(.c) i32;
extern fn exact_zig_rt_release(?*anyopaque) callconv(.c) void;
extern fn exact_zig_rt_close(?*anyopaque) callconv(.c) void;
extern fn exact_zig_drop_view(u64) callconv(.c) void;
extern fn exact_zig_rt_app_ptr(*Runtime) callconv(.c) ?*anyopaque;
extern fn exact_zig_rt_after_failure(*const Runtime) callconv(.c) bool;
extern fn exact_zig_rt_reopen(*Runtime) callconv(.c) void;
extern fn exact_zig_arena_alloc(*Runtime, usize) callconv(.c) ?*anyopaque;
extern fn exact_zig_call_rt(*Call) callconv(.c) *Runtime;
extern fn exact_zig_call_id(*Call) callconv(.c) u64;
extern fn exact_zig_call_by_id(*Runtime, u64) callconv(.c) ?*Call;
extern fn exact_zig_call_on_drop(*Call, CDropCb, ?*anyopaque) callconv(.c) void;
extern fn exact_zig_answer_encoded(*Call, ?[*]const u8, usize) callconv(.c) void;
extern fn exact_zig_answer_table(*Call, TableRef) callconv(.c) void;
extern fn exact_zig_fail(*Call, ?[*]const u8, usize, ?[*]const u8, usize) callconv(.c) void;
extern fn exact_zig_table_from_view(*Runtime, View) callconv(.c) TableRef;
extern fn exact_zig_table_alloc(usize, *const slab.SlabHeader, *[*]u8) callconv(.c) TableRef;
extern fn exact_zig_table_from_direct(*const View, u64, usize, bool) callconv(.c) TableRef;
extern fn exact_zig_table_into_direct_view(*TableRef, u64, usize, bool, *View) callconv(.c) bool;
extern fn exact_zig_bytes_into_direct_view(?[*]const u8, usize, *View) callconv(.c) bool;

extern fn exact_zig_str_into_direct_view(?[*]const u8, usize, *View) callconv(.c) bool;
extern fn exact_zig_table_retain(TableRef) callconv(.c) TableRef;
extern fn exact_zig_table_release(*TableRef) callconv(.c) void;
extern fn exact_zig_table_bytes(TableRef) callconv(.c) Bytes;
extern fn exact_zig_http_send(
    *Runtime,
    u64,
    ?[*]const u8,
    usize,
    ?[*]const u8,
    usize,
    ?[*]const CHeader,
    usize,
    ?[*]const u8,
    usize,
    bool,
    bool,
    u64,
    CHttpCb,
    ?CDropCb,
    ?*anyopaque,
) callconv(.c) void;

pub fn dropView(handle: u64) callconv(.c) void {
    exact_zig_drop_view(handle);
}

pub fn bytesIntoDirectView(s: []const u8) !View {
    var out: View = undefined;
    if (!exact_zig_bytes_into_direct_view(if (s.len > 0) s.ptr else null, s.len, &out)) {
        return error.OutOfMemory;
    }
    return out;
}

pub fn strIntoDirectView(s: []const u8) !View {
    var out: View = undefined;
    if (!exact_zig_str_into_direct_view(if (s.len > 0) s.ptr else null, s.len, &out)) {
        return error.InvalidUtf8;
    }
    return out;
}

// --- Native libc-backed allocator & wasm32 wasm_allocator ---
const is_wasm = builtin.cpu.arch == .wasm32;

const wasm_imports = if (is_wasm) struct {
    extern "exact" fn wake(opening: u64) void;
} else struct {};

const c_alloc_impl = if (!is_wasm) struct {
    extern fn malloc(n: usize) callconv(.c) ?*anyopaque;
    extern fn free(p: ?*anyopaque) callconv(.c) void;

    fn allocFn(_: *anyopaque, len: usize, alignment: std.mem.Alignment, _: usize) ?[*]u8 {
        const align_bytes = @max(alignment.toByteUnits(), @sizeOf(usize));
        const total = std.math.add(usize, len, align_bytes + @sizeOf(usize)) catch return null;
        const raw = malloc(total) orelse return null;
        const base = @intFromPtr(raw);
        const aligned = (base + @sizeOf(usize) + align_bytes - 1) & ~(align_bytes - 1);
        const header: *usize = @ptrFromInt(aligned - @sizeOf(usize));
        header.* = base;
        return @ptrFromInt(aligned);
    }
    fn resizeFn(_: *anyopaque, _: []u8, _: std.mem.Alignment, _: usize, _: usize) bool {
        return false;
    }
    fn remapFn(_: *anyopaque, _: []u8, _: std.mem.Alignment, _: usize, _: usize) ?[*]u8 {
        return null;
    }
    fn freeFn(_: *anyopaque, buf: []u8, _: std.mem.Alignment, _: usize) void {
        const aligned = @intFromPtr(buf.ptr);
        const header: *usize = @ptrFromInt(aligned - @sizeOf(usize));
        free(@ptrFromInt(header.*));
    }

    const vtable: std.mem.Allocator.VTable = .{
        .alloc = allocFn,
        .resize = resizeFn,
        .remap = remapFn,
        .free = freeFn,
    };
} else struct {};

pub const allocator: std.mem.Allocator = if (is_wasm)
    std.heap.wasm_allocator
else
    .{ .ptr = undefined, .vtable = &c_alloc_impl.vtable };

fn arenaAllocFn(ctx: *anyopaque, len: usize, alignment: std.mem.Alignment, _: usize) ?[*]u8 {
    const rt: *Runtime = @ptrCast(@alignCast(ctx));
    const align_bytes = @max(alignment.toByteUnits(), 8);
    const total = std.math.add(usize, len, align_bytes) catch return null;
    const raw = exact_zig_arena_alloc(rt, total) orelse return null;
    const base = @intFromPtr(raw);
    const aligned = (base + align_bytes - 1) & ~(align_bytes - 1);
    return @ptrFromInt(aligned);
}
fn arenaResizeFn(_: *anyopaque, _: []u8, _: std.mem.Alignment, _: usize, _: usize) bool {
    return false;
}
fn arenaRemapFn(_: *anyopaque, _: []u8, _: std.mem.Alignment, _: usize, _: usize) ?[*]u8 {
    return null;
}
fn arenaFreeFn(_: *anyopaque, _: []u8, _: std.mem.Alignment, _: usize) void {}

const arena_vtable: std.mem.Allocator.VTable = .{
    .alloc = arenaAllocFn,
    .resize = arenaResizeFn,
    .remap = arenaRemapFn,
    .free = arenaFreeFn,
};

fn wasmWakeTrampoline(_: ?*anyopaque, opening: u64) callconv(.c) void {
    if (is_wasm) wasm_imports.wake(opening);
}

// --- Public SDK types: Header, HttpReply, HttpRequest, Table(T), TableBuilder(T), Call, Runtime ---
pub const Header = struct {
    name: []const u8,
    value: []const u8,
};

pub const HttpReply = struct {
    ok: bool,
    status: u16,
    headers: []const Header,
    body: []const u8,
    err_msg: []const u8,
    /// Why a request failed, when `ok` is false.
    err_kind: @import("exact_net.zig").ErrorKind = .other,

    pub fn header(self: HttpReply, name: []const u8) ?[]const u8 {
        for (self.headers) |h| {
            if (std.ascii.eqlIgnoreCase(h.name, name)) return h.value;
        }
        return null;
    }

    pub fn jsonDecode(self: HttpReply, comptime T: type, alloc: std.mem.Allocator) json.Result(T) {
        return json.decode(T, alloc, self.body);
    }
};

pub const HttpCb = *const fn (*Call, HttpReply, ?*anyopaque) void;
pub const SpawnHttpCb = *const fn (*Runtime, HttpReply, ?*anyopaque) void;
pub const DropCb = *const fn (?*anyopaque) void;

pub fn copyCHeaders(alloc: std.mem.Allocator, ptr: ?[*]const CHeader, count: usize) []const Header {
    if (count == 0 or ptr == null) return &.{};
    const out = alloc.alloc(Header, count) catch return &.{};
    const src = ptr.?[0..count];
    for (src, 0..) |h, i| {
        out[i] = .{ .name = h.name.slice(), .value = h.value.slice() };
    }
    return out;
}

const HttpThunk = struct {
    rt: *Runtime,
    on_call: ?HttpCb,
    on_spawn: ?SpawnHttpCb,
    on_drop: ?DropCb,
    ctx: ?*anyopaque,

    fn cReply(call: ?*Call, rep: *const CHttpReply, ud: ?*anyopaque) callconv(.c) void {
        const self: *HttpThunk = @ptrCast(@alignCast(ud orelse return));
        const rt = self.rt;
        const on_call = self.on_call;
        const on_spawn = self.on_spawn;
        const ctx = self.ctx;
        allocator.destroy(self);

        const arena = rt.turnAllocator();
        const hdrs = copyCHeaders(arena, rep.headers, rep.header_count);
        const zrep = HttpReply{
            .ok = rep.ok,
            .status = rep.status,
            .headers = hdrs,
            .body = rep.body.slice(),
            .err_msg = rep.error_msg.slice(),
            .err_kind = @import("exact_net.zig").ErrorKind.fromWire(rep.error_kind),
        };
        if (on_call) |cb| {
            if (call) |c| cb(c, zrep, ctx);
        } else if (on_spawn) |cb| {
            cb(rt, zrep, ctx);
        }
    }

    fn cDrop(ud: ?*anyopaque) callconv(.c) void {
        const self: *HttpThunk = @ptrCast(@alignCast(ud orelse return));
        const on_drop = self.on_drop;
        const ctx = self.ctx;
        allocator.destroy(self);
        if (on_drop) |f| f(ctx);
    }
};

const DropThunk = struct {
    cb: DropCb,
    ctx: ?*anyopaque,

    fn cDrop(ud: ?*anyopaque) callconv(.c) void {
        const self: *DropThunk = @ptrCast(@alignCast(ud orelse return));
        const cb = self.cb;
        const ctx = self.ctx;
        allocator.destroy(self);
        cb(ctx);
    }
};

pub const HttpRequest = struct {
    method: []const u8,
    url: []const u8,
    headers: std.ArrayList(Header) = .empty,
    owned_headers: std.ArrayList([]u8) = .empty,
    body_bytes: ?[]const u8 = null,
    body_owned: bool = false,
    has_timeout: bool = false,
    timeout_ms: u64 = 0,
    build_err: ?[]const u8 = null,
    alloc: std.mem.Allocator = allocator,

    pub fn deinit(self: *HttpRequest) void {
        self.headers.deinit(self.alloc);
        for (self.owned_headers.items) |s| self.alloc.free(s);
        self.owned_headers.deinit(self.alloc);
        if (self.body_owned) {
            if (self.body_bytes) |b| self.alloc.free(b);
            self.body_bytes = null;
            self.body_owned = false;
        }
    }

    pub fn header(self: *HttpRequest, name: []const u8, value: []const u8) *HttpRequest {
        self.headers.append(self.alloc, .{ .name = name, .value = value }) catch {
            self.build_err = "out of memory";
        };
        return self;
    }

    pub fn bearer(self: *HttpRequest, token: []const u8) *HttpRequest {
        const v = std.fmt.allocPrint(self.alloc, "Bearer {s}", .{token}) catch {
            self.build_err = "out of memory";
            return self;
        };
        self.owned_headers.append(self.alloc, v) catch {
            self.alloc.free(v);
            self.build_err = "out of memory";
            return self;
        };
        return self.header("Authorization", v);
    }

    pub fn body(self: *HttpRequest, bytes: []const u8) *HttpRequest {
        if (self.body_owned) {
            if (self.body_bytes) |b| self.alloc.free(b);
            self.body_owned = false;
        }
        self.body_bytes = bytes;
        return self;
    }

    pub fn jsonBody(self: *HttpRequest, val: anytype) *HttpRequest {
        switch (json.encode(self.alloc, val)) {
            .ok => |encoded| {
                if (self.body_owned) {
                    if (self.body_bytes) |b| self.alloc.free(b);
                }
                self.body_bytes = encoded;
                self.body_owned = true;
                var has_ct = false;
                for (self.headers.items) |h| {
                    if (std.ascii.eqlIgnoreCase(h.name, "content-type")) {
                        has_ct = true;
                        break;
                    }
                }
                if (!has_ct) _ = self.header("Content-Type", "application/json");
            },
            .err => |e| self.build_err = e.message,
        }
        return self;
    }

    pub fn timeoutMs(self: *HttpRequest, ms: u64) *HttpRequest {
        self.has_timeout = true;
        self.timeout_ms = if (ms > 0) ms else 1;
        return self;
    }

    pub fn noTimeout(self: *HttpRequest) *HttpRequest {
        self.has_timeout = true;
        self.timeout_ms = 0;
        return self;
    }

    pub fn send(
        self: *HttpRequest,
        call: *Call,
        ctx: ?*anyopaque,
        on_reply: HttpCb,
        on_drop: ?DropCb,
    ) void {
        defer self.deinit();
        if (self.build_err) |msg| {
            on_reply(call, .{ .ok = false, .status = 0, .headers = &.{}, .body = &.{}, .err_msg = msg }, ctx);
            return;
        }
        self.dispatchC(call.runtime(), call.id(), on_reply, null, on_drop, ctx);
    }

    pub fn spawn(
        self: *HttpRequest,
        rt: *Runtime,
        ctx: ?*anyopaque,
        on_reply: SpawnHttpCb,
        on_drop: ?DropCb,
    ) void {
        defer self.deinit();
        if (self.build_err) |msg| {
            on_reply(rt, .{ .ok = false, .status = 0, .headers = &.{}, .body = &.{}, .err_msg = msg }, ctx);
            return;
        }
        self.dispatchC(rt, SESSION, null, on_reply, on_drop, ctx);
    }

    pub fn open(
        self: *HttpRequest,
        rt: *Runtime,
        call_id: u64,
        opts: net.HttpOpenOpts,
        cbs: net.HttpStreamCbs,
        ctx: ?*anyopaque,
    ) u64 {
        defer self.deinit();
        return net.openRequest(rt, call_id, self, opts, cbs, ctx);
    }

    fn dispatchC(
        self: *HttpRequest,
        rt: *Runtime,
        call_id: u64,
        on_call: ?HttpCb,
        on_spawn: ?SpawnHttpCb,
        on_drop: ?DropCb,
        ctx: ?*anyopaque,
    ) void {
        const thunk = allocator.create(HttpThunk) catch @trap();
        thunk.* = .{
            .rt = rt,
            .on_call = on_call,
            .on_spawn = on_spawn,
            .on_drop = on_drop,
            .ctx = ctx,
        };
        var chdrs: std.ArrayList(CHeader) = .empty;
        defer chdrs.deinit(allocator);
        for (self.headers.items) |h| {
            chdrs.append(allocator, .{
                .name = CStr.fromSlice(h.name),
                .value = CStr.fromSlice(h.value),
            }) catch @trap();
        }
        const b = self.body_bytes;
        exact_zig_http_send(
            rt,
            call_id,
            if (self.method.len > 0) self.method.ptr else null,
            self.method.len,
            if (self.url.len > 0) self.url.ptr else null,
            self.url.len,
            if (chdrs.items.len > 0) chdrs.items.ptr else null,
            chdrs.items.len,
            if (b) |slice| (if (slice.len > 0) slice.ptr else null) else null,
            if (b) |slice| slice.len else 0,
            b != null,
            self.has_timeout,
            self.timeout_ms,
            HttpThunk.cReply,
            HttpThunk.cDrop,
            thunk,
        );
    }
};

pub const http = struct {
    pub fn request(method: []const u8, url: []const u8) HttpRequest {
        return .{ .method = method, .url = url };
    }
    pub fn get(url: []const u8) HttpRequest {
        return request("GET", url);
    }
    pub fn post(url: []const u8) HttpRequest {
        return request("POST", url);
    }
    pub fn put(url: []const u8) HttpRequest {
        return request("PUT", url);
    }
    pub fn patch(url: []const u8) HttpRequest {
        return request("PATCH", url);
    }
    pub fn del(url: []const u8) HttpRequest {
        return request("DELETE", url);
    }
    pub const read = net.httpRead;
    pub const bodyChunk = net.httpBodyChunk;
    pub const cancel = net.httpCancel;
};

pub fn Table(comptime T: type) type {
    return struct {
        const Self = @This();
        pub const exact_is_table = true;
        pub const RowType = T;

        ref: TableRef = .{},

        pub fn fromView(rt: *Runtime, view: View) Self {
            return .{ .ref = exact_zig_table_from_view(rt, view) };
        }

        pub fn fromSlice(alloc: std.mem.Allocator, items: []const T) !Self {
            var b = TableBuilder(T).init(alloc);
            errdefer b.deinit();
            for (items) |item| try b.push(item);
            return b.finish();
        }

        pub fn fromDirect(v: View) !Self {
            const meta = T.exact_table_meta;
            const r = exact_zig_table_from_direct(&v, meta.schema_id, meta.stride, meta.has_null_mask);
            if (r.owned == null and r.held == null) return error.InvalidTable;
            return .{ .ref = r };
        }

        pub fn intoDirectView(self: *Self) !View {
            const meta = T.exact_table_meta;
            var out: View = undefined;
            if (!exact_zig_table_into_direct_view(&self.ref, meta.schema_id, meta.stride, meta.has_null_mask, &out)) {
                return error.InvalidTable;
            }
            return out;
        }

        pub fn isValid(self: Self) bool {
            return self.ref.owned != null or self.ref.held != null;
        }

        pub fn retain(self: Self) Self {
            return .{ .ref = exact_zig_table_retain(self.ref) };
        }

        pub fn release(self: *Self) void {
            exact_zig_table_release(&self.ref);
        }

        pub fn bytes(self: Self) []const u8 {
            return exact_zig_table_bytes(self.ref).slice();
        }

        pub fn rows(self: Self) !Rows(T) {
            return Rows(T).open(self.bytes());
        }

        pub fn open(self: Self) !Rows(T) {
            return self.rows();
        }

        pub fn len(self: Self) usize {
            const r = self.rows() catch return 0;
            return r.len();
        }

        pub fn toSlice(self: Self, alloc: std.mem.Allocator) ![]T {
            const r = try self.rows();
            return r.toSlice(alloc);
        }
    };
}

pub fn TableBuilder(comptime T: type) type {
    return struct {
        const Self = @This();
        inner: slab.SlabBuilder(T),

        pub fn init(alloc: std.mem.Allocator) Self {
            return .{ .inner = slab.SlabBuilder(T).init(alloc) };
        }

        pub fn deinit(self: *Self) void {
            self.inner.deinit();
        }

        pub fn push(self: *Self, row: T) !void {
            return self.inner.push(row);
        }

        pub fn finish(self: *Self) !Table(T) {
            defer self.inner.deinit();
            const plan = try self.inner.layout();
            var bytes: [*]u8 = undefined;
            const r = exact_zig_table_alloc(plan.total, &plan.header, &bytes);
            if (r.owned == null) return error.OutOfMemory;
            self.inner.writeInto(plan.header, bytes[0..plan.total]);
            return .{ .ref = r };
        }
    };
}

pub const Call = opaque {
    pub fn runtime(self: *Call) *Runtime {
        return exact_zig_call_rt(self);
    }

    pub fn id(self: *Call) u64 {
        return exact_zig_call_id(self);
    }

    pub fn turnAllocator(self: *Call) std.mem.Allocator {
        return self.runtime().turnAllocator();
    }

    pub fn onDrop(self: *Call, ctx: ?*anyopaque, cb: DropCb) void {
        const thunk = allocator.create(DropThunk) catch @trap();
        thunk.* = .{ .cb = cb, .ctx = ctx };
        exact_zig_call_on_drop(self, DropThunk.cDrop, thunk);
    }

    pub fn answer(self: *Call, val: anytype) void {
        const T = @TypeOf(val);
        if (comptime (@typeInfo(T) == .@"struct" and @hasDecl(T, "exact_is_table"))) {
            self.answerTable(val);
            return;
        }
        var buf: std.ArrayList(u8) = .empty;
        defer buf.deinit(allocator);
        var w = slab.ValWriter{ .buf = &buf, .alloc = allocator };
        slab.writeValue(&w, val) catch @trap();
        exact_zig_answer_encoded(self, if (buf.items.len > 0) buf.items.ptr else null, buf.items.len);
    }

    pub fn answerTable(self: *Call, tbl: anytype) void {
        if (!tbl.isValid()) {
            self.fail("E_TABLE", "cannot answer with an empty table handle");
            return;
        }
        exact_zig_answer_table(self, tbl.ref);
    }

    pub fn fail(self: *Call, code: []const u8, message: []const u8) void {
        exact_zig_fail(
            self,
            if (code.len > 0) code.ptr else null,
            code.len,
            if (message.len > 0) message.ptr else null,
            message.len,
        );
    }
};

pub const Runtime = opaque {
    pub fn afterFailure(self: *const Runtime) bool {
        return exact_zig_rt_after_failure(self);
    }

    pub fn reopen(self: *Runtime) void {
        exact_zig_rt_reopen(self);
    }

    pub fn turnAllocator(self: *Runtime) std.mem.Allocator {
        return .{ .ptr = self, .vtable = &arena_vtable };
    }

    pub fn app(self: *Runtime, comptime AppT: type) *AppT {
        return @ptrCast(@alignCast(exact_zig_rt_app_ptr(self).?));
    }

    pub fn callById(self: *Runtime, id: u64) ?*Call {
        return exact_zig_call_by_id(self, id);
    }

    pub fn openImpl(
        host: ?*const Host,
        app_open: ?CAppOpenCb,
        app_close: ?CAppCloseCb,
        dispatch: ?CDispatchCb,
    ) ?*anyopaque {
        return exact_zig_rt_open(host, app_open, app_close, dispatch);
    }

    pub fn turnImpl(raw: ?*anyopaque, ev: ?*const Batch, w: ?*Batch) i32 {
        return exact_zig_rt_turn(raw, ev, w);
    }

    pub fn releaseImpl(raw: ?*anyopaque) void {
        exact_zig_rt_release(raw);
    }

    pub fn closeImpl(raw: ?*anyopaque) void {
        exact_zig_rt_close(raw);
    }
};

pub const DirectExport = struct {
    name: []const u8,
    digest: []const u8,
    ptr: ?*const anyopaque,
};

pub const SourceExport = struct {
    name: []const u8,
    policy: []const u8 = "",
};

pub fn encodeExports(sources: []const SourceExport, direct: []const DirectExport) Bytes {
    var buf: std.ArrayList(u8) = .empty;
    var w = slab.ValWriter{ .buf = &buf, .alloc = allocator };
    w.listHeader(@intCast(sources.len + direct.len)) catch @trap();
    for (sources) |s| {
        w.listHeader(3) catch @trap();
        w.f64Val(EXPORT_SOURCE) catch @trap();
        w.textVal(s.name) catch @trap();
        w.textVal(s.policy) catch @trap();
    }
    for (direct) |d| {
        w.listHeader(3) catch @trap();
        w.f64Val(EXPORT_FUNCTION) catch @trap();
        w.textVal(d.name) catch @trap();
        w.textVal(d.digest) catch @trap();
    }
    return .{ .data = buf.items.ptr, .length = buf.items.len };
}

pub fn makeWasmHost(host: *const Host) Host {
    return .{
        .opening = host.opening,
        .context = host.context,
        .wake = wasmWakeTrampoline,
    };
}
