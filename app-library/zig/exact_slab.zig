//! Plan Value binary codec and IBSL v1 zero-copy table reader & builder for Zig 0.15.2
//! (LLP 1279 D1, D4, D6). Matches `exact_slab::GOLDEN_ORDER_BYTES` bit-for-bit.

const std = @import("std");
const builtin = @import("builtin");

const is_wasm = builtin.cpu.arch == .wasm32;

// Plan value tags (matching app-library/abi/src/constants.rs).
pub const TAG_NUMBER: u8 = 0;
pub const TAG_BOOL: u8 = 1;
pub const TAG_TEXT: u8 = 2;
pub const TAG_UNIT: u8 = 3;
pub const TAG_NONE: u8 = 4;
pub const TAG_SOME: u8 = 5;
pub const TAG_LIST: u8 = 6;
pub const TAG_RECORD: u8 = 7;

// IBSL v1 constants (matching app-library/slab/src/lib.rs).
pub const SLAB_MAGIC: u32 = 0x4c534249;
pub const SLAB_VERSION: u32 = 1;
pub const SLAB_HEADER_BYTES: usize = 64;
pub const SLAB_DIR_ENTRY_BYTES: usize = 24;
pub const SLAB_FLAG_ASCII_ONLY: u32 = 1;
pub const SLAB_FLAG_STR_OFFS_UTF16: u32 = 2;
pub const SLAB_FLAG_HAS_NULL_MASK: u32 = 4;
pub const SLAB_MAX_BYTES: usize = if (is_wasm)
    (16 << 20)
else if (@sizeOf(usize) > 4)
    0xffff_fff8
else
    std.math.maxInt(usize) & ~@as(usize, 7);

// Direct error codes.
pub const ERR_PANIC: i32 = -1;
pub const ERR_INVALID: i32 = -2;
pub const ERR_TABLE: i32 = -3;
pub const ERR_UTF8: i32 = -4;

pub const ColKind = enum { f64, bool, str };

pub const ColMeta = struct {
    field_index: usize,
    kind: ColKind,
    nullable: bool,
    offset: usize,
};

pub const TableMeta = struct {
    schema_id: u64,
    stride: usize,
    has_null_mask: bool,
    cols: []const ColMeta,
};

pub const ValWriter = struct {
    buf: *std.ArrayList(u8),
    alloc: std.mem.Allocator,

    pub fn u8Byte(self: *ValWriter, v: u8) !void {
        try self.buf.append(self.alloc, v);
    }
    pub fn u32Le(self: *ValWriter, v: u32) !void {
        var b: [4]u8 = undefined;
        std.mem.writeInt(u32, &b, v, .little);
        try self.buf.appendSlice(self.alloc, &b);
    }
    pub fn f64Val(self: *ValWriter, v: f64) !void {
        try self.u8Byte(TAG_NUMBER);
        var b: [8]u8 = undefined;
        std.mem.writeInt(u64, &b, @bitCast(v), .little);
        try self.buf.appendSlice(self.alloc, &b);
    }
    pub fn boolVal(self: *ValWriter, v: bool) !void {
        try self.buf.appendSlice(self.alloc, &[_]u8{ TAG_BOOL, if (v) 1 else 0 });
    }
    pub fn textVal(self: *ValWriter, s: []const u8) !void {
        try self.u8Byte(TAG_TEXT);
        try self.u32Le(@intCast(s.len));
        try self.buf.appendSlice(self.alloc, s);
    }
    pub fn unitVal(self: *ValWriter) !void {
        try self.u8Byte(TAG_UNIT);
    }
    pub fn noneVal(self: *ValWriter) !void {
        try self.u8Byte(TAG_NONE);
    }
    pub fn someVal(self: *ValWriter) !void {
        try self.u8Byte(TAG_SOME);
    }
    pub fn listHeader(self: *ValWriter, n: u32) !void {
        try self.u8Byte(TAG_LIST);
        try self.u32Le(n);
    }
    pub fn recordHeader(self: *ValWriter, n: u32) !void {
        try self.u8Byte(TAG_RECORD);
        try self.u32Le(n);
    }
};

pub fn writeValue(w: *ValWriter, val: anytype) !void {
    const T = @TypeOf(val);
    if (T == f64) return w.f64Val(val);
    if (T == bool) return w.boolVal(val);
    if (T == void) return w.unitVal();
    if (T == []const u8 or T == []u8) return w.textVal(val);
    switch (@typeInfo(T)) {
        .pointer => |p| {
            if (p.size == .one and @typeInfo(p.child) == .array) {
                const arr = @typeInfo(p.child).array;
                if (arr.child == u8) return w.textVal(val[0..]);
                try w.listHeader(@intCast(arr.len));
                for (val.*) |item| try writeValue(w, item);
                return;
            }
            if (p.size == .slice) {
                if (p.child == u8) return w.textVal(val);
                try w.listHeader(@intCast(val.len));
                for (val) |item| try writeValue(w, item);
                return;
            }
            @compileError("unsupported plan value pointer type");
        },
        .optional => {
            if (val) |inner| {
                try w.someVal();
                try writeValue(w, inner);
            } else {
                try w.noneVal();
            }
        },
        .@"enum" => {
            const wire = if (@hasDecl(T, "wireName")) T.wireName(val) else @tagName(val);
            try w.textVal(wire);
        },
        .@"struct" => |st| {
            try w.recordHeader(@intCast(st.fields.len));
            inline for (st.fields) |f| {
                try writeValue(w, @field(val, f.name));
            }
        },
        .@"union" => {
            if (@hasDecl(T, "writePlan")) {
                try T.writePlan(val, w);
                return;
            }
            @compileError("tagged union missing writePlan: " ++ @typeName(T));
        },
        else => @compileError("unsupported plan value type: " ++ @typeName(T)),
    }
}

pub const ValReader = struct {
    data: []const u8,
    pos: usize = 0,

    pub fn readU8(self: *ValReader) !u8 {
        if (self.pos >= self.data.len) return error.InvalidValue;
        const v = self.data[self.pos];
        self.pos += 1;
        return v;
    }
    pub fn readU32(self: *ValReader) !u32 {
        if (self.data.len - self.pos < 4) return error.InvalidValue;
        const v = std.mem.readInt(u32, self.data[self.pos..][0..4], .little);
        self.pos += 4;
        return v;
    }
    pub fn readF64(self: *ValReader) !f64 {
        if ((try self.readU8()) != TAG_NUMBER or self.data.len - self.pos < 8) return error.InvalidValue;
        const bits = std.mem.readInt(u64, self.data[self.pos..][0..8], .little);
        self.pos += 8;
        return @bitCast(bits);
    }
    pub fn readBool(self: *ValReader) !bool {
        if ((try self.readU8()) != TAG_BOOL) return error.InvalidValue;
        return (try self.readU8()) != 0;
    }
    pub fn readText(self: *ValReader) ![]const u8 {
        if ((try self.readU8()) != TAG_TEXT) return error.InvalidValue;
        const n = try self.readU32();
        if (self.data.len - self.pos < n) return error.InvalidValue;
        const s = self.data[self.pos .. self.pos + n];
        self.pos += n;
        return s;
    }
    pub fn readUnit(self: *ValReader) !void {
        if ((try self.readU8()) != TAG_UNIT) return error.InvalidValue;
    }
    pub fn readListLen(self: *ValReader) !u32 {
        if ((try self.readU8()) != TAG_LIST) return error.InvalidValue;
        return self.readU32();
    }
    pub fn readRecordLen(self: *ValReader) !u32 {
        if ((try self.readU8()) != TAG_RECORD) return error.InvalidValue;
        return self.readU32();
    }
    pub fn readOptTag(self: *ValReader) !bool {
        const t = try self.readU8();
        if (t == TAG_NONE) return false;
        if (t == TAG_SOME) return true;
        return error.InvalidValue;
    }
    pub fn skip(self: *ValReader) !void {
        try self.skipDepth(0);
    }
    fn skipDepth(self: *ValReader, depth: usize) !void {
        if (depth > 64) return error.InvalidValue;
        switch (try self.readU8()) {
            TAG_NUMBER => {
                if (self.data.len - self.pos < 8) return error.InvalidValue;
                self.pos += 8;
            },
            TAG_BOOL => _ = try self.readU8(),
            TAG_TEXT => {
                const n = try self.readU32();
                if (self.data.len - self.pos < n) return error.InvalidValue;
                self.pos += n;
            },
            TAG_UNIT, TAG_NONE => {},
            TAG_SOME => try self.skipDepth(depth + 1),
            TAG_LIST, TAG_RECORD => {
                const n = try self.readU32();
                for (0..n) |_| try self.skipDepth(depth + 1);
            },
            else => return error.InvalidValue,
        }
    }
};

pub fn readValue(comptime T: type, alloc: std.mem.Allocator, r: *ValReader) !T {
    if (T == f64) return r.readF64();
    if (T == bool) return r.readBool();
    if (T == void) {
        try r.readUnit();
        return {};
    }
    if (T == []const u8) return r.readText();
    switch (@typeInfo(T)) {
        .pointer => |p| {
            if (p.size == .slice) {
                const n = try r.readListLen();
                const items = try alloc.alloc(p.child, n);
                for (0..n) |i| {
                    items[i] = try readValue(p.child, alloc, r);
                }
                return items;
            }
            @compileError("unsupported plan read pointer type");
        },
        .optional => |opt| {
            if (!try r.readOptTag()) return null;
            return try readValue(opt.child, alloc, r);
        },
        .@"enum" => {
            const s = try r.readText();
            if (@hasDecl(T, "fromWire")) {
                return T.fromWire(s) orelse error.InvalidValue;
            }
            inline for (@typeInfo(T).@"enum".fields) |f| {
                if (std.mem.eql(u8, s, f.name)) return @enumFromInt(f.value);
            }
            return error.InvalidValue;
        },
        .@"struct" => |st| {
            const n = try r.readRecordLen();
            if (n != st.fields.len) return error.InvalidValue;
            var out: T = undefined;
            inline for (st.fields) |f| {
                @field(out, f.name) = try readValue(f.type, alloc, r);
            }
            return out;
        },
        .@"union" => {
            if (@hasDecl(T, "readPlan")) {
                return T.readPlan(alloc, r);
            }
            @compileError("tagged union missing readPlan: " ++ @typeName(T));
        },
        else => @compileError("unsupported plan read type: " ++ @typeName(T)),
    }
}

// --- IBSL v1 zero-copy reader & builder ---
pub const SlabHeader = extern struct {
    row_count: usize,
    rows_offset: usize,
    pool_offset: usize,
    pool_end: usize,
    flags: u32,
};

fn get32(p: []const u8, at: usize) u32 {
    return std.mem.readInt(u32, p[at..][0..4], .little);
}
fn get64(p: []const u8, at: usize) u64 {
    return std.mem.readInt(u64, p[at..][0..8], .little);
}
fn align8(n: usize) usize {
    return (n + 7) & ~@as(usize, 7);
}

pub fn openHeader(bytes: []const u8, meta: TableMeta) !SlabHeader {
    if (bytes.len < SLAB_HEADER_BYTES) return error.InvalidTable;
    if (get32(bytes, 0) != SLAB_MAGIC or get32(bytes, 4) != SLAB_VERSION) return error.InvalidTable;
    if (get64(bytes, 8) != meta.schema_id) return error.InvalidTable;
    const row_count: usize = get32(bytes, 24);
    const stride: usize = get32(bytes, 28);
    const flags = get32(bytes, 32);
    if (stride != meta.stride) return error.InvalidTable;
    const allowed = SLAB_FLAG_ASCII_ONLY | SLAB_FLAG_STR_OFFS_UTF16 | SLAB_FLAG_HAS_NULL_MASK;
    if ((flags & ~allowed) != 0) return error.InvalidTable;
    if ((flags & SLAB_FLAG_STR_OFFS_UTF16) != 0) return error.InvalidTable;
    if (((flags & SLAB_FLAG_HAS_NULL_MASK) != 0) != meta.has_null_mask) return error.InvalidTable;
    const dir_off: usize = get32(bytes, 36);
    const rows_off: usize = get32(bytes, 40);
    const pool_off: usize = get32(bytes, 44);
    const pool_len: usize = get32(bytes, 48);
    const total_bytes = get64(bytes, 56);
    const exp_rows = std.math.add(
        usize,
        SLAB_HEADER_BYTES,
        std.math.mul(usize, row_count, SLAB_DIR_ENTRY_BYTES) catch return error.InvalidTable,
    ) catch return error.InvalidTable;
    const exp_pool = std.math.add(
        usize,
        exp_rows,
        std.math.mul(usize, row_count, stride) catch return error.InvalidTable,
    ) catch return error.InvalidTable;
    const pool_end = std.math.add(usize, pool_off, pool_len) catch return error.InvalidTable;
    if (dir_off != SLAB_HEADER_BYTES or rows_off != exp_rows or pool_off != exp_pool or total_bytes != bytes.len or pool_end > bytes.len) {
        return error.InvalidTable;
    }
    return .{
        .row_count = row_count,
        .rows_offset = rows_off,
        .pool_offset = pool_off,
        .pool_end = pool_end,
        .flags = flags,
    };
}

pub fn slabIsNull(row: []const u8, field_index: usize) bool {
    const mask = std.mem.readInt(u64, row[0..8], .little);
    return (mask & (@as(u64, 1) << @intCast(field_index))) != 0;
}
pub fn slabF64(row: []const u8, offset: usize) f64 {
    return @bitCast(std.mem.readInt(u64, row[offset..][0..8], .little));
}
pub fn slabBool(row: []const u8, offset: usize) bool {
    return std.mem.readInt(u32, row[offset..][0..4], .little) != 0;
}
pub fn slabStr(row: []const u8, pool: []const u8, offset: usize) []const u8 {
    const start: usize = std.mem.readInt(u32, row[offset..][0..4], .little);
    const len: usize = std.mem.readInt(u32, row[offset + 4 ..][0..4], .little);
    if (start > pool.len or len > pool.len - start) @trap();
    return pool[start .. start + len];
}

pub fn Rows(comptime T: type) type {
    return struct {
        const Self = @This();
        pub const RowView = T.RowView;

        rows_bytes: []const u8 = &.{},
        pool_bytes: []const u8 = &.{},
        count: usize = 0,

        pub fn open(bytes: []const u8) !Self {
            const h = try openHeader(bytes, T.exact_table_meta);
            return .{
                .rows_bytes = bytes[h.rows_offset..h.pool_offset],
                .pool_bytes = bytes[h.pool_offset..h.pool_end],
                .count = h.row_count,
            };
        }

        pub fn len(self: Self) usize {
            return self.count;
        }

        pub fn get(self: Self, index: usize) RowView {
            if (index >= self.count) @trap();
            const s = T.exact_table_meta.stride;
            return .{
                .row = self.rows_bytes[index * s .. (index + 1) * s],
                .pool = self.pool_bytes,
            };
        }

        pub fn toSlice(self: Self, alloc: std.mem.Allocator) ![]T {
            const out = try alloc.alloc(T, self.count);
            for (0..self.count) |i| {
                out[i] = try T.fromRowView(alloc, self.get(i));
            }
            return out;
        }
    };
}

pub fn SlabBuilder(comptime T: type) type {
    const meta = T.exact_table_meta;
    return struct {
        const Self = @This();
        alloc: std.mem.Allocator,
        rows: std.ArrayList(u8) = .empty,
        pool: std.ArrayList(u8) = .empty,
        row_count: usize = 0,
        ascii_only: bool = true,

        pub fn init(alloc: std.mem.Allocator) Self {
            return .{ .alloc = alloc };
        }
        pub fn deinit(self: *Self) void {
            self.rows.deinit(self.alloc);
            self.pool.deinit(self.alloc);
            self.rows = .empty;
            self.pool = .empty;
            self.row_count = 0;
        }

        pub fn push(self: *Self, row: T) !void {
            if (self.row_count >= std.math.maxInt(u32)) return error.TableTooLarge;
            const next_count = self.row_count + 1;
            const per_row = SLAB_DIR_ENTRY_BYTES + meta.stride;
            if (per_row > 0 and next_count > (SLAB_MAX_BYTES - SLAB_HEADER_BYTES) / per_row) {
                return error.TableTooLarge;
            }
            const rows_end = SLAB_HEADER_BYTES + next_count * per_row;
            if (self.pool.items.len > SLAB_MAX_BYTES - rows_end) return error.TableTooLarge;
            if (align8(rows_end + self.pool.items.len) > SLAB_MAX_BYTES) return error.TableTooLarge;
            const start_len = self.rows.items.len;
            const pool_start = self.pool.items.len;
            try self.rows.appendNTimes(self.alloc, 0, meta.stride);
            const slot = self.rows.items[start_len .. start_len + meta.stride];
            errdefer {
                self.rows.items.len = start_len;
                self.pool.items.len = pool_start;
            }
            const st = @typeInfo(T).@"struct";
            inline for (st.fields, 0..) |f, i| {
                const col = meta.cols[i];
                const fv = @field(row, f.name);
                if (comptime col.nullable) {
                    if (fv) |inner| {
                        try self.writeField(slot, col, inner);
                    } else {
                        const m = std.mem.readInt(u64, slot[0..8], .little) | (@as(u64, 1) << @intCast(col.field_index));
                        std.mem.writeInt(u64, slot[0..8], m, .little);
                    }
                } else {
                    try self.writeField(slot, col, fv);
                }
            }
            self.row_count = next_count;
        }

        fn writeField(self: *Self, slot: []u8, comptime col: ColMeta, v: anytype) !void {
            const VT = @TypeOf(v);
            switch (comptime col.kind) {
                .f64 => {
                    if (!std.math.isFinite(v)) return error.NonFiniteNumber;
                    const clean: f64 = if (v == 0.0) 0.0 else v;
                    std.mem.writeInt(u64, slot[col.offset..][0..8], @bitCast(clean), .little);
                },
                .bool => {
                    std.mem.writeInt(u32, slot[col.offset..][0..4], if (v) 1 else 0, .little);
                },
                .str => {
                    const s: []const u8 = if (@typeInfo(VT) == .@"enum")
                        (if (@hasDecl(VT, "wireName")) VT.wireName(v) else @tagName(v))
                    else
                        v;
                    if (!std.unicode.utf8ValidateSlice(s)) return error.InvalidUtf8;
                    const rows_end = SLAB_HEADER_BYTES + (self.row_count + 1) * SLAB_DIR_ENTRY_BYTES + self.rows.items.len;
                    const start_len = self.pool.items.len;
                    if (s.len > std.math.maxInt(u32) or start_len > std.math.maxInt(u32) - s.len) {
                        return error.TableTooLarge;
                    }
                    if (rows_end > SLAB_MAX_BYTES or start_len > SLAB_MAX_BYTES - rows_end or
                        s.len > SLAB_MAX_BYTES - rows_end - start_len or
                        align8(rows_end + start_len + s.len) > SLAB_MAX_BYTES)
                    {
                        return error.TableTooLarge;
                    }
                    for (s) |b| {
                        if (b >= 0x80) {
                            self.ascii_only = false;
                            break;
                        }
                    }
                    const start: u32 = @intCast(start_len);
                    const slen: u32 = @intCast(s.len);
                    try self.pool.appendSlice(self.alloc, s);
                    std.mem.writeInt(u32, slot[col.offset..][0..4], start, .little);
                    std.mem.writeInt(u32, slot[col.offset + 4 ..][0..4], slen, .little);
                },
            }
        }

        pub const Layout = struct { total: usize, header: SlabHeader };

        pub fn layout(self: *const Self) !Layout {
            if (self.row_count > std.math.maxInt(u32) or self.pool.items.len > std.math.maxInt(u32)) {
                return error.TableTooLarge;
            }
            const rows_off = SLAB_HEADER_BYTES + self.row_count * SLAB_DIR_ENTRY_BYTES;
            const pool_off = rows_off + self.rows.items.len;
            const pool_len = self.pool.items.len;
            if (rows_off > std.math.maxInt(u32) or pool_off > std.math.maxInt(u32)) {
                return error.TableTooLarge;
            }
            if (pool_len > SLAB_MAX_BYTES - pool_off) return error.TableTooLarge;
            const total = align8(pool_off + pool_len);
            if (total > SLAB_MAX_BYTES) return error.TableTooLarge;
            return .{ .total = total, .header = .{
                .row_count = self.row_count,
                .rows_offset = rows_off,
                .pool_offset = pool_off,
                .pool_end = pool_off + pool_len,
                .flags = (if (self.ascii_only) SLAB_FLAG_ASCII_ONLY else 0) |
                    (if (meta.has_null_mask) SLAB_FLAG_HAS_NULL_MASK else 0),
            } };
        }

        /// Writes the table into `out`, which holds `layout().total` bytes.
        pub fn writeInto(self: *const Self, hdr: SlabHeader, out: []u8) void {
            const rows_off = hdr.rows_offset;
            const pool_off = hdr.pool_offset;
            const pool_len = self.pool.items.len;
            @memset(out[0..rows_off], 0);
            @memset(out[hdr.pool_end..], 0);
            std.mem.writeInt(u32, out[0..4], SLAB_MAGIC, .little);
            std.mem.writeInt(u32, out[4..8], SLAB_VERSION, .little);
            std.mem.writeInt(u64, out[8..16], meta.schema_id, .little);
            std.mem.writeInt(u64, out[16..24], 1, .little);
            std.mem.writeInt(u32, out[24..28], @intCast(self.row_count), .little);
            std.mem.writeInt(u32, out[28..32], @intCast(meta.stride), .little);
            std.mem.writeInt(u32, out[32..36], hdr.flags, .little);
            std.mem.writeInt(u32, out[36..40], SLAB_HEADER_BYTES, .little);
            std.mem.writeInt(u32, out[40..44], @intCast(rows_off), .little);
            std.mem.writeInt(u32, out[44..48], @intCast(pool_off), .little);
            std.mem.writeInt(u32, out[48..52], @intCast(pool_len), .little);
            std.mem.writeInt(u64, out[56..64], @intCast(out.len), .little);
            for (0..self.row_count) |r| {
                const off = SLAB_HEADER_BYTES + r * SLAB_DIR_ENTRY_BYTES + 8;
                std.mem.writeInt(u64, out[off..][0..8], 1, .little);
            }
            @memcpy(out[rows_off..pool_off], self.rows.items);
            @memcpy(out[pool_off..hdr.pool_end], self.pool.items);
        }
    };
}
