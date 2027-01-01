//! Typed Zig 0.15.2 suite program for `http_upload` (LLP 1279 step 6d).
const std = @import("std");
const exact = @import("exact_app");

pub const exact_sources = .{"uploadOp"};

const UploadCtx = struct {
    rt: *exact.Runtime,
    call: *exact.Call,
    status: u16 = 0,
    sent_parts: u8 = 0,
    saved_bytes: u64 = 0,
    body: std.ArrayList(u8) = .empty,

    fn destroy(self: *UploadCtx) void {
        self.body.deinit(exact.allocator);
        exact.allocator.destroy(self);
    }
};

fn dropUpload(ud: ?*anyopaque) void {
    const ctx: *UploadCtx = @ptrCast(@alignCast(ud orelse return));
    ctx.destroy();
}

fn onHead(_: ?*exact.Call, req_id: u64, status: u16, _: []const exact.Header, ud: ?*anyopaque) void {
    const ctx: *UploadCtx = @ptrCast(@alignCast(ud orelse return));
    ctx.status = status;
    exact.http.read(ctx.rt, req_id);
}

fn onChunk(_: ?*exact.Call, req_id: u64, chunk: []const u8, done: bool, ud: ?*anyopaque) void {
    const ctx: *UploadCtx = @ptrCast(@alignCast(ud orelse return));
    if (chunk.len > 0) ctx.body.appendSlice(exact.allocator, chunk) catch return;
    if (done) {
        const msg = std.fmt.allocPrint(ctx.call.turnAllocator(), "{d}:{s}", .{ ctx.status, ctx.body.items }) catch return;
        const call = ctx.call;
        ctx.destroy();
        call.answer(msg);
    } else {
        exact.http.read(ctx.rt, req_id);
    }
}

fn onBodyWant(_: ?*exact.Call, req_id: u64, _: usize, ud: ?*anyopaque) void {
    const ctx: *UploadCtx = @ptrCast(@alignCast(ud orelse return));
    if (ctx.sent_parts == 0) {
        ctx.sent_parts = 1;
        exact.http.bodyChunk(ctx.rt, req_id, "{\"part\":\"A-", false);
    } else if (ctx.sent_parts == 1) {
        ctx.sent_parts = 2;
        exact.http.bodyChunk(ctx.rt, req_id, "B\"}", true);
    }
}

fn onFailed(_: ?*exact.Call, _: u64, err: exact.HttpError, ud: ?*anyopaque) void {
    const ctx: *UploadCtx = @ptrCast(@alignCast(ud orelse return));
    const call = ctx.call;
    ctx.destroy();
    call.fail("E_HTTP", err.message);
}

fn onFileWrote(call: *exact.Call, rep: exact.SvcReply, ud: ?*anyopaque) void {
    const ctx: *UploadCtx = @ptrCast(@alignCast(ud orelse return));
    if (!rep.ok) {
        ctx.destroy();
        call.fail(rep.code, rep.message);
        return;
    }
    var req = exact.http.put("https://api.example.test/file-up");
    _ = req.open(
        call.runtime(),
        call.id(),
        .{ .body_kind = exact.abi.HTTP_BODY_FILE, .body_file_path = "up.txt" },
        .{ .on_head = onHead, .on_chunk = onChunk, .on_failed = onFailed, .on_drop = dropUpload },
        ctx,
    );
}

fn onSavedRead(call: *exact.Call, rep: exact.SvcReply, ud: ?*anyopaque) void {
    const ctx: *UploadCtx = @ptrCast(@alignCast(ud orelse return));
    const written = ctx.saved_bytes;
    ctx.destroy();
    if (!rep.ok) {
        call.fail(rep.code, rep.message);
        return;
    }
    const content: []const u8 = if (rep.metaBool() and rep.has_data) rep.data else "";
    const msg = std.fmt.allocPrint(call.turnAllocator(), "{d}:{s}", .{ written, content }) catch return;
    call.answer(msg);
}

fn onFileDone(_: ?*exact.Call, _: u64, written: u64, ud: ?*anyopaque) void {
    const ctx: *UploadCtx = @ptrCast(@alignCast(ud orelse return));
    ctx.saved_bytes = written;
    exact.files.privateRead(ctx.call, "saved.txt", ctx, onSavedRead, dropUpload);
}

pub const App = struct {
    pub fn uploadOp(_: *App, call: *exact.Call, op: []const u8) void {
        const ctx = exact.allocator.create(UploadCtx) catch return;
        ctx.* = .{ .rt = call.runtime(), .call = call };
        if (std.mem.eql(u8, op, "stream")) {
            var req = exact.http.post("https://api.example.test/stream-up");
            _ = req.open(
                call.runtime(),
                call.id(),
                .{ .body_kind = exact.abi.HTTP_BODY_STREAM },
                .{
                    .on_head = onHead,
                    .on_chunk = onChunk,
                    .on_body_want = onBodyWant,
                    .on_failed = onFailed,
                    .on_drop = dropUpload,
                },
                ctx,
            );
        } else if (std.mem.eql(u8, op, "file")) {
            exact.files.privateWrite(call, "up.txt", "{\"v\":123456}", ctx, onFileWrote, dropUpload);
        } else if (std.mem.eql(u8, op, "range")) {
            var req = exact.http.put("https://api.example.test/range-up");
            _ = req.open(
                call.runtime(),
                call.id(),
                .{
                    .body_kind = exact.abi.HTTP_BODY_FILE,
                    .body_file_path = "up.txt",
                    .body_file_start = 5,
                    .body_file_len = 6,
                },
                .{ .on_head = onHead, .on_chunk = onChunk, .on_failed = onFailed, .on_drop = dropUpload },
                ctx,
            );
        } else if (std.mem.eql(u8, op, "download")) {
            var req = exact.http.get("https://api.example.test/download");
            _ = req.open(
                call.runtime(),
                call.id(),
                .{ .response_kind = exact.abi.HTTP_RESPONSE_FILE, .save_file_path = "saved.txt" },
                .{ .on_file_done = onFileDone, .on_failed = onFailed, .on_drop = dropUpload },
                ctx,
            );
        } else {
            ctx.destroy();
            call.fail("E_BAD_OP", op);
        }
    }
};
