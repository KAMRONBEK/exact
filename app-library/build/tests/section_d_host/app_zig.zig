//! Zig 0.15.2 host behavioral test covering every Section D capability on a real Carrier.
const std = @import("std");
const exact = @import("exact_app");

pub const exact_sources = .{
    "probeLife",
    "probeFiles",
    "probeProgress",
    "probeTransfer",
    "probeWs",
    "probeSecretsBg",
    "probeStream",
    "probeRefresh",
    "probePlatform",
    "probeMainStop",
    "probeDropStop",
    "probeSendKind",
    "probePackage",
};

pub const App = struct {
    rt: *exact.Runtime,
    main_drops: u32 = 0,
    life_call: u64 = 0,
    life_count: u32 = 0,
    life_bg: bool = false,
    life_mem: bool = false,

    file_call: u64 = 0,
    watch_id: u64 = 0,
    file_mod_path: [64]u8 = undefined,
    file_mod_len: usize = 0,
    pick_tok: [32]u8 = undefined,
    pick_tok_len: usize = 0,
    pick_name: [32]u8 = undefined,
    pick_name_len: usize = 0,
    open_lease: u64 = 0,
    open_path: [64]u8 = undefined,
    open_path_len: usize = 0,
    open_fd: i32 = -1,
    dir_data: [64]u8 = undefined,
    dir_data_len: usize = 0,

    prog_call: u64 = 0,
    prog_status: u16 = 0,
    prog_up: bool = false,
    prog_done: u64 = 0,
    prog_total: u64 = 0,
    prog_body: [64]u8 = undefined,
    prog_body_len: usize = 0,

    xfer_call: u64 = 0,
    xfer_sub: u64 = 0,
    xfer_info_buf: [128]u8 = undefined,
    xfer_info_len: usize = 0,
    xfer_ev1_ok: bool = false,
    xfer_ev2_buf: [128]u8 = undefined,
    xfer_ev2_len: usize = 0,

    ws_call: u64 = 0,
    ws_proto: [32]u8 = undefined,
    ws_proto_len: usize = 0,
    ws_hdr: [32]u8 = undefined,
    ws_hdr_len: usize = 0,

    sec_call: u64 = 0,
    sec_dec: [32]u8 = undefined,
    sec_dec_len: usize = 0,

    wake_call: u64 = 0,
    wake_sub: u64 = 0,

    plat_sum: std.atomic.Value(u64) = std.atomic.Value(u64).init(0),

    pub fn init(rt: *exact.Runtime) App {
        return .{ .rt = rt };
    }

    pub fn probeLife(self: *App, call: *exact.Call) void {
        self.life_call = call.id();
        exact.life.onEvent(self.rt, self, onLifeEv, null);
    }
    fn onLifeEv(rt: *exact.Runtime, kind: i32, _: u64, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        if (kind == exact.abi.LIFE_BACKGROUND) self.life_bg = true;
        if (kind == exact.abi.LIFE_MEMORY_WARNING) self.life_mem = true;
        self.life_count += 1;
        if (self.life_count == 2) {
            if (rt.callById(self.life_call)) |c| {
                const msg = if (self.life_bg and self.life_mem) "life:bg:mem" else "life:bad";
                c.answer(msg);
            }
        }
    }

    pub fn probeFiles(self: *App, call: *exact.Call) void {
        self.file_call = call.id();
        exact.files.onChange(self.rt, self, onFileCh, null);
        exact.files.watchStart(call, "docs", true, self, onWatchStarted, null);
    }
    fn onWatchStarted(_: *exact.Call, rep: exact.SvcReply, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        self.watch_id = exact.files.decodeWatchId(rep.meta) orelse 0;
    }
    fn onFileCh(rt: *exact.Runtime, _: u64, kind: i32, path: []const u8, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        if (kind == exact.abi.FILE_CHANGE_MODIFIED) {
            @memcpy(self.file_mod_path[0..path.len], path);
            self.file_mod_len = path.len;
        }
        exact.files.watchStop(rt, self.watch_id);
        if (rt.callById(self.file_call)) |c| {
            exact.files.pick(
                c,
                .{ .directory = false, .multiple = true, .writable = true, .types = &.{"image/png"} },
                self,
                onPicked,
                null,
            );
        }
    }
    fn onPicked(call: *exact.Call, rep: exact.SvcReply, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        const items = exact.files.decodePicked(exact.allocator, rep.meta) catch return;
        defer exact.allocator.free(items);
        @memcpy(self.pick_tok[0..items[0].token.len], items[0].token);
        self.pick_tok_len = items[0].token.len;
        @memcpy(self.pick_name[0..items[0].name.len], items[0].name);
        self.pick_name_len = items[0].name.len;
        exact.files.openPicked(call, self.pick_tok[0..self.pick_tok_len], true, self, onOpenPicked, null);
    }
    fn onOpenPicked(call: *exact.Call, rep: exact.SvcReply, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        const op = exact.files.decodeOpenPicked(rep.meta) orelse return;
        self.open_lease = op.lease_id;
        if (op.path) |p| {
            @memcpy(self.open_path[0..p.len], p);
            self.open_path_len = p.len;
        }
        self.open_fd = op.fd orelse -1;
        exact.files.closePicked(call.runtime(), self.open_lease);
        exact.files.dirs(call, self, onDirs, null);
    }
    fn onDirs(call: *exact.Call, rep: exact.SvcReply, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        const d = exact.files.decodeDirs(rep.meta) orelse return;
        @memcpy(self.dir_data[0..d.data.len], d.data);
        self.dir_data_len = d.data.len;
        exact.files.asset(call, "hi.txt", self, onAsset, null);
    }
    fn onAsset(call: *exact.Call, rep: exact.SvcReply, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        var buf: [256]u8 = undefined;
        const out = std.fmt.bufPrint(&buf, "files:mod:{s}:{s}:{s}:{d}:{s}:{d}:{s}:{s}", .{
            self.file_mod_path[0..self.file_mod_len],
            self.pick_tok[0..self.pick_tok_len],
            self.pick_name[0..self.pick_name_len],
            self.open_lease,
            self.open_path[0..self.open_path_len],
            self.open_fd,
            self.dir_data[0..self.dir_data_len],
            rep.data,
        }) catch "err";
        call.answer(out);
    }

    pub fn probeProgress(self: *App, call: *exact.Call) void {
        self.prog_call = call.id();
        var req = exact.http.post("https://api.test/up");
        _ = req.open(
            self.rt,
            call.id(),
            .{ .body_kind = exact.abi.HTTP_BODY_STREAM, .stream_len = 11, .report_progress = true },
            .{
                .on_head = onProgHead,
                .on_chunk = onProgChunk,
                .on_body_want = onProgWant,
                .on_progress = onProgProgress,
            },
            self,
        );
    }
    fn onProgWant(call: ?*exact.Call, req_id: u64, _: usize, _: ?*anyopaque) void {
        if (call) |c| {
            const raw = [_]u8{ 0x00, 0xff, 0xfe, 0x7f };
            exact.http.bodyChunk(c.runtime(), req_id, &raw, true);
        }
    }
    fn onProgProgress(_: ?*exact.Call, _: u64, p: exact.HttpProgress, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        self.prog_up = p.upload;
        self.prog_done = p.bytes_done;
        self.prog_total = p.bytes_total orelse 0;
    }
    fn onProgHead(_: ?*exact.Call, _: u64, status: u16, _: []const exact.Header, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        self.prog_status = status;
    }
    fn onProgChunk(call: ?*exact.Call, _: u64, chunk: []const u8, done: bool, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        if (chunk.len > 0) {
            @memcpy(self.prog_body[self.prog_body_len .. self.prog_body_len + chunk.len], chunk);
            self.prog_body_len += chunk.len;
        }
        if (done) {
            if (call) |c| {
                var buf: [128]u8 = undefined;
                const dir = if (self.prog_up) "up" else "dn";
                const out = std.fmt.bufPrint(&buf, "prog:{s}:{d}/{d}:{d}:{s}", .{
                    dir,
                    self.prog_done,
                    self.prog_total,
                    self.prog_status,
                    self.prog_body[0..self.prog_body_len],
                }) catch "err";
                c.answer(out);
            }
        }
    }

    pub fn probeTransfer(self: *App, call: *exact.Call) void {
        self.xfer_call = call.id();
        self.xfer_sub = exact.transfers.onEvent(self.rt, self, onXferEv, null);
        const hdrs = [_]exact.Header{.{ .name = "X-Up", .value = "tok" }};
        _ = exact.transfers.startUploadWith(
            call,
            "up-1",
            "https://api.test/bgup",
            "/tmp/in.bin",
            .{ .method = "POST", .headers = &hdrs },
            self,
            onXferStarted,
            null,
        );
    }
    fn onXferStarted(call: *exact.Call, rep: exact.TransferReply, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        const info = exact.transfers.decodeInfo(call.runtime(), rep.value) orelse return;
        const s = std.fmt.bufPrint(&self.xfer_info_buf, "{s}:{s}:{s}:{s}", .{
            info.id, info.direction, info.state, info.header("x-info") orelse "",
        }) catch return;
        self.xfer_info_len = s.len;
    }
    fn onXferEv(rt: *exact.Runtime, ev: exact.TransferEvent, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        if (ev.kind == exact.abi.TRANSFER_EVENT_PROGRESS) {
            self.xfer_ev1_ok = (ev.status == null);
        } else if (ev.kind == exact.abi.TRANSFER_EVENT_COMPLETED) {
            const s = std.fmt.bufPrint(&self.xfer_ev2_buf, "{d}:{s}:{s}", .{
                ev.status orelse 0,
                ev.header("x-srv") orelse "",
                ev.body_b64 orelse "",
            }) catch return;
            self.xfer_ev2_len = s.len;
            if (rt.callById(self.xfer_call)) |c| {
                _ = exact.transfers.forget(c, "up-1", self, onXferForgot, null);
            }
        }
    }
    fn onXferForgot(call: *exact.Call, _: exact.TransferReply, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        var buf: [256]u8 = undefined;
        const nost = if (self.xfer_ev1_ok) "nostatus=0" else "nostatus=BAD";
        const out = std.fmt.bufPrint(&buf, "xfer:{s}:{s}:{s}:forgot", .{
            self.xfer_info_buf[0..self.xfer_info_len],
            nost,
            self.xfer_ev2_buf[0..self.xfer_ev2_len],
        }) catch "err";
        call.answer(out);
    }

    pub fn probeWs(self: *App, call: *exact.Call) void {
        self.ws_call = call.id();
        const hdrs = [_]exact.Header{.{ .name = "X-Ws", .value = "h1" }};
        const protos = [_][]const u8{ "chat.v2", "chat.v1" };
        _ = exact.ws.connect(self.rt, call.id(), "wss://chat.test/live", &hdrs, &protos, .{
            .on_open = onWsOpen,
            .on_closed = onWsClosed,
        }, self);
    }
    fn onWsOpen(rt: *exact.Runtime, sid: u64, proto: []const u8, hdrs: []const exact.Header, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        @memcpy(self.ws_proto[0..proto.len], proto);
        self.ws_proto_len = proto.len;
        for (hdrs) |h| {
            if (std.ascii.eqlIgnoreCase(h.name, "x-server-tag")) {
                @memcpy(self.ws_hdr[0..h.value.len], h.value);
                self.ws_hdr_len = h.value.len;
            }
        }
        const raw = [_]u8{ 0x00, 0xff, 0xfe, 0x7f };
        _ = exact.ws.sendBinary(rt, sid, &raw);
        _ = exact.ws.sendPing(rt, sid, "p1");
        _ = exact.ws.sendPong(rt, sid, "p2");
        exact.ws.read(rt, sid, 1);
    }
    fn onWsClosed(rt: *exact.Runtime, _: u64, _: u16, _: []const u8, clean: bool, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        if (rt.callById(self.ws_call)) |c| {
            var buf: [128]u8 = undefined;
            const cl = if (clean) "clean" else "dirty";
            const out = std.fmt.bufPrint(&buf, "ws:{s}:{s}:{s}", .{
                self.ws_proto[0..self.ws_proto_len],
                self.ws_hdr[0..self.ws_hdr_len],
                cl,
            }) catch "err";
            c.answer(out);
        }
    }

    const sec_opts = exact.secrets.Options{
        .accessible = exact.abi.SECRET_ACCESSIBLE_WHEN_UNLOCKED_THIS_DEVICE_ONLY,
        .unlock = exact.abi.SECRET_UNLOCK_USER_PRESENCE,
        .prompt = "auth-now",
        .access_group = "grp.shared",
    };

    pub fn probeSecretsBg(self: *App, call: *exact.Call) void {
        self.sec_call = call.id();
        exact.secrets.send(call, exact.abi.SECRET_WRITE, "k1", "v1", sec_opts, self, onSecW, null);
    }
    fn onSecW(call: *exact.Call, _: exact.SvcReply, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        exact.secrets.send(call, exact.abi.SECRET_DELETE, "k1", null, sec_opts, self, onSecD, null);
    }
    fn onSecD(call: *exact.Call, _: exact.SvcReply, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        exact.secrets.send(call, exact.abi.SECRET_KEY_MAKE, "ek1", null, sec_opts, self, onSecKM, null);
    }
    fn onSecKM(call: *exact.Call, _: exact.SvcReply, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        const ct = [_]u8{ 1, 2, 3 };
        exact.secrets.send(call, exact.abi.SECRET_KEY_DECRYPT, "ek1", &ct, sec_opts, self, onSecDec, null);
    }
    fn onSecDec(call: *exact.Call, rep: exact.SvcReply, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        @memcpy(self.sec_dec[0..rep.data.len], rep.data);
        self.sec_dec_len = rep.data.len;
        exact.background.request(call, "sync-1", .{ .earliest_ms = 500, .requires_network = true }, self, onBgReq, null);
    }
    fn onBgReq(call: *exact.Call, _: exact.SvcReply, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        exact.background.availability(call, self, onBgAv, null);
    }
    fn onBgAv(call: *exact.Call, rep: exact.SvcReply, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        const av = exact.background.decodeAvailability(rep.meta) orelse return;
        var buf: [128]u8 = undefined;
        const out = std.fmt.bufPrint(&buf, "secbg:{s}:{s}:{s}", .{
            self.sec_dec[0..self.sec_dec_len], av.lifetime, av.reason,
        }) catch "err";
        call.answer(out);
    }

    pub fn probeStream(self: *App, call: *exact.Call) void {
        _ = self;
        exact.stream.openEvery(call, 2);
        exact.stream.onDemand(call, null, onDemand, null);
    }
    fn onDemand(call: *exact.Call, credits: u32, _: ?*anyopaque) void {
        if (credits == 3) {
            const raw = [_]u8{ 0x01, 0x00, 0xff };
            exact.stream.emitBytes(call, &raw);
            exact.stream.end(call);
        }
    }

    pub fn probeRefresh(self: *App, call: *exact.Call) void {
        self.wake_call = call.id();
        self.wake_sub = exact.onWake(self.rt, self, onWakeCb, null);
        exact.refreshMany(self.rt, &.{ "probeLife", "probeFiles" });
        const r = exact.Refresher.init(self.rt);
        const th = std.Thread.spawn(.{}, bgRefreshThread, .{r}) catch @trap();
        th.detach();
    }
    fn bgRefreshThread(r_in: exact.Refresher) void {
        var r = r_in;
        r.refreshMany(&.{ "probeWs", "probePackage" });
        r.wake();
        r.deinit();
    }
    fn onWakeCb(rt: *exact.Runtime, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        if (rt.callById(self.wake_call)) |c| {
            self.wake_call = 0;
            c.answer("woken");
        }
    }

    pub fn probePlatform(self: *App, call: *exact.Call) void {
        exact.platform.mainThread(call, self, onMainRun, onMainDone, null);
    }
    fn onMainRun(ud: ?*anyopaque, h: *const exact.PlatformHandles) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        const sum: u64 = @as(u64, h.platform_kind) +
            @intFromPtr(h.android_application) +
            @intFromPtr(h.android_activity) +
            @intFromPtr(h.java_vm) +
            @intFromPtr(h.class_loader) +
            @intFromPtr(h.ios_window_scene) +
            @intFromPtr(h.ios_window) +
            @intFromPtr(h.ios_view_controller) +
            @intFromPtr(h.macos_window) +
            @intFromPtr(h.windows_hwnd) +
            @intFromPtr(h.linux_gtk_window) + @intFromPtr(h.watchos_application) + @intFromPtr(h.watchos_device);
        self.plat_sum.store(sum, .release);
    }
    fn onMainDone(call: *exact.Call, _: exact.SvcReply, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        var buf: [64]u8 = undefined;
        const out = std.fmt.bufPrint(&buf, "plat:{d}", .{self.plat_sum.load(.acquire)}) catch "err";
        call.answer(out);
    }

    pub fn probeMainStop(self: *App, call: *exact.Call) void {
        exact.platform.mainThread(call, self, onMainRun, onMainOnce, onMainDropped);
    }
    fn onMainOnce(call: *exact.Call, _: exact.SvcReply, ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        call.answer(if (self.main_drops == 0) "main:stopped" else "main:dropped after done");
    }
    fn onMainDropped(ud: ?*anyopaque) void {
        const self: *App = @ptrCast(@alignCast(ud orelse return));
        self.main_drops += 1;
    }

    pub fn probeSendKind(_: *App, call: *exact.Call) void {
        var req = exact.http.get("https://api.test/slow");
        req.send(call, null, onSlow, null);
    }
    fn onSlow(call: *exact.Call, rep: exact.HttpReply, _: ?*anyopaque) void {
        var buf: [64]u8 = undefined;
        const kind = @intFromEnum(rep.err_kind);
        call.answer(std.fmt.bufPrint(&buf, "send:{d}:{s}", .{ kind, rep.err_msg }) catch "err");
    }

    pub fn probeDropStop(_: *App, _: *exact.Call) void {}

    pub fn probePackage(self: *App, call: *exact.Call) void {
        var abuf: std.ArrayList(u8) = .empty;
        defer abuf.deinit(exact.allocator);
        var w = exact.slab.ValWriter{ .buf = &abuf, .alloc = exact.allocator };
        w.listHeader(1) catch @trap();
        w.textVal("@0") catch @trap();
        const views = [_][]const u8{"bin-in"};
        exact.packages.call(call, "@test/raw", "echo", abuf.items, &views, self, onPkgDone, null);
    }
    fn onPkgDone(call: *exact.Call, rep: exact.PkgReply, _: ?*anyopaque) void {
        var r = exact.slab.ValReader{ .data = rep.value };
        const tok = r.readText() catch return;
        const resolved = exact.packages.resolveBytes(call.runtime(), call.runtime().turnAllocator(), tok, rep.views) catch return;
        var buf: [64]u8 = undefined;
        const out = std.fmt.bufPrint(&buf, "pkg:{s}", .{resolved}) catch "err";
        call.answer(out);
    }
};
