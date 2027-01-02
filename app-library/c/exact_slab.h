/* Plan Value codec and IBSL v1 zero-copy table reader & builder for C11 app code (LLP 1279 D1).
 * Included by `exact_app.h`; compiles natively and on freestanding wasm32. */
#ifndef EXACT_SLAB_H
#define EXACT_SLAB_H

#include "exact_library.h"
#include "exact_json.h"

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#if defined(_MSC_VER) && !defined(__clang__)
#include <intrin.h>
#endif

/* --- Direct-function error codes (matching app-library/sdk/src/slab.rs) --- */
#define EXACT_ERR_PANIC (-1)
#define EXACT_ERR_INVALID (-2)
#define EXACT_ERR_TABLE (-3)
#define EXACT_ERR_UTF8 (-4)

/* --- IBSL v1 constants (matching app-library/slab/src/lib.rs) --- */
#define EXACT_SLAB_MAGIC 0x4c534249u
#define EXACT_SLAB_VERSION 1u
#define EXACT_SLAB_HEADER_BYTES 64u
#define EXACT_SLAB_DIR_ENTRY_BYTES 24u
#define EXACT_SLAB_FLAG_ASCII_ONLY 1u
#define EXACT_SLAB_FLAG_STR_OFFS_UTF16 2u
#define EXACT_SLAB_FLAG_HAS_NULL_MASK 4u
#ifdef __wasm__
#define EXACT_SLAB_MAX_BYTES ((size_t)EXACT_WASM_BYTES)
#else
#if SIZE_MAX > 0xffffffffu
#define EXACT_SLAB_MAX_BYTES ((size_t)0xfffffff8u)
#else
#define EXACT_SLAB_MAX_BYTES (SIZE_MAX & ~(size_t)7u)
#endif
#endif

/* --- String and primitive wrapper types --- */
typedef struct {
    const char *data;
    size_t len;
} exact_str;

typedef struct { uint8_t unused_; } exact_unit;
typedef struct { bool some; double value; } exact_f64_opt;
typedef struct { bool some; bool value; } exact_bool_opt;
typedef struct { bool some; exact_str value; } exact_str_opt;
typedef struct { double *items; size_t len; } exact_f64_list;
typedef struct { bool *items; size_t len; } exact_bool_list;
typedef struct { exact_str *items; size_t len; } exact_str_list;

static inline exact_str exact_str_make_(const char *s, size_t n) {
    exact_str r = { s, n };
    return r;
}

#define exact_str_lit(LIT) exact_str_make_((LIT), sizeof(LIT) - 1u)

static inline exact_str exact_str_from_cstr(const char *s) {
    exact_str r = { s ? s : "", s ? strlen(s) : 0u };
    return r;
}

static inline exact_str exact_str_from_bytes(exact_bytes b) {
    exact_str r = { b.data ? (const char *)b.data : "", b.length };
    return r;
}

static inline bool exact_buf_fmt_u64(exact_buf *b, uint64_t v) {
    char tmp[32];
    size_t n = exact_fmt_u64_(v, tmp);
    return exact_buf_append(b, tmp, n);
}

static inline bool exact_buf_fmt_i64(exact_buf *b, int64_t v) {
    if (v < 0) {
        if (!exact_buf_push(b, '-')) return false;
        return exact_buf_fmt_u64(b, (uint64_t)(-(v + 1)) + 1u);
    }
    return exact_buf_fmt_u64(b, (uint64_t)v);
}

static inline exact_str exact_buf_as_str(const exact_buf *b) {
    exact_str r = { b->data ? (const char *)b->data : "", b->len };
    return r;
}

static inline bool exact_str_eq(exact_str a, exact_str b) {
    return a.len == b.len && (a.len == 0 || memcmp(a.data, b.data, a.len) == 0);
}

static inline bool exact_str_eq_cstr(exact_str a, const char *b) {
    size_t n = strlen(b);
    return a.len == n && (n == 0 || memcmp(a.data, b, n) == 0);
}

static inline exact_str exact_str_dup(exact_str s) {
    char *copy = (char *)malloc(s.len + 1u);
    if (!copy) abort();
    if (s.len) memcpy(copy, s.data, s.len);
    copy[s.len] = '\0';
    exact_str r = { copy, s.len };
    return r;
}

static inline void exact_str_free(exact_str *s) {
    if (s && s->data) {
        free((void *)s->data);
        s->data = NULL;
        s->len = 0;
    }
}

static inline exact_str exact_str_trim(exact_str s) {
    size_t lo = 0, hi = s.len;
    while (lo < hi && (s.data[lo] == ' ' || s.data[lo] == '\t'
        || s.data[lo] == '\r' || s.data[lo] == '\n')) lo++;
    while (hi > lo && (s.data[hi - 1u] == ' ' || s.data[hi - 1u] == '\t'
        || s.data[hi - 1u] == '\r' || s.data[hi - 1u] == '\n')) hi--;
    exact_str r = { s.data + lo, hi - lo };
    return r;
}

static inline bool exact_direct_read_str(const exact_bytes *b, exact_str *out) {
    if (b->length == 0) {
        out->data = "";
        out->len = 0;
        return true;
    }
    if (!b->data || !exact_utf8_valid_(b->data, b->length)) return false;
    out->data = (const char *)b->data;
    out->len = b->length;
    return true;
}

/* --- Plan value binary writer & reader (matching app-library/sdk/src/value.rs) --- */
static inline bool exact_val_w_u8(exact_buf *w, uint8_t v) { return exact_buf_push(w, v); }
static inline bool exact_val_w_u32(exact_buf *w, uint32_t v) { return exact_buf_append(w, &v, 4u); }
static inline bool exact_val_w_f64(exact_buf *w, double v) {
    return exact_val_w_u8(w, EXACT_NUMBER) && exact_buf_append(w, &v, 8u);
}
static inline bool exact_val_w_bool(exact_buf *w, bool v) {
    uint8_t pair[2] = { EXACT_BOOL, (uint8_t)(v ? 1u : 0u) };
    return exact_buf_append(w, pair, 2u);
}
static inline bool exact_val_w_str(exact_buf *w, exact_str s) {
    if (s.len > (size_t)UINT32_MAX) return false;
    uint32_t n = (uint32_t)s.len;
    return exact_val_w_u8(w, EXACT_TEXT) && exact_val_w_u32(w, n)
        && exact_buf_append(w, s.data, s.len);
}
static inline bool exact_val_w_cstr(exact_buf *w, const char *s) {
    return exact_val_w_str(w, exact_str_from_cstr(s));
}
static inline bool exact_val_w_unit(exact_buf *w) { return exact_val_w_u8(w, EXACT_UNIT); }
static inline bool exact_val_w_none(exact_buf *w) { return exact_val_w_u8(w, EXACT_NONE); }
static inline bool exact_val_w_some(exact_buf *w) { return exact_val_w_u8(w, EXACT_SOME); }
static inline bool exact_val_w_list(exact_buf *w, uint32_t n) {
    return exact_val_w_u8(w, EXACT_LIST) && exact_val_w_u32(w, n);
}
static inline bool exact_val_w_record(exact_buf *w, uint32_t n) {
    return exact_val_w_u8(w, EXACT_RECORD) && exact_val_w_u32(w, n);
}

typedef struct {
    const uint8_t *data;
    size_t len;
    size_t pos;
} exact_val_r;

static inline bool exact_val_r_u8(exact_val_r *r, uint8_t *out) {
    if (r->pos >= r->len) return false;
    *out = r->data[r->pos++];
    return true;
}
static inline bool exact_val_r_u32(exact_val_r *r, uint32_t *out) {
    if (r->len - r->pos < 4u) return false;
    memcpy(out, r->data + r->pos, 4u);
    r->pos += 4u;
    return true;
}
static inline bool exact_val_r_f64(exact_val_r *r, double *out) {
    uint8_t tag = 0;
    if (!exact_val_r_u8(r, &tag) || tag != EXACT_NUMBER || r->len - r->pos < 8u) return false;
    memcpy(out, r->data + r->pos, 8u);
    r->pos += 8u;
    return true;
}
static inline bool exact_val_r_bool(exact_val_r *r, bool *out) {
    uint8_t tag = 0, v = 0;
    if (!exact_val_r_u8(r, &tag) || tag != EXACT_BOOL || !exact_val_r_u8(r, &v)) return false;
    *out = v != 0;
    return true;
}
static inline bool exact_val_r_str(exact_val_r *r, exact_str *out) {
    uint8_t tag = 0;
    uint32_t n = 0;
    if (!exact_val_r_u8(r, &tag) || tag != EXACT_TEXT || !exact_val_r_u32(r, &n)
        || r->len - r->pos < n) return false;
    out->data = (const char *)(r->data + r->pos);
    out->len = n;
    r->pos += n;
    return true;
}
static inline bool exact_val_r_unit(exact_val_r *r) {
    uint8_t tag = 0;
    return exact_val_r_u8(r, &tag) && tag == EXACT_UNIT;
}
static inline bool exact_val_r_list(exact_val_r *r, uint32_t *out) {
    uint8_t tag = 0;
    return exact_val_r_u8(r, &tag) && tag == EXACT_LIST && exact_val_r_u32(r, out);
}
static inline bool exact_val_r_record(exact_val_r *r, uint32_t *out) {
    uint8_t tag = 0;
    return exact_val_r_u8(r, &tag) && tag == EXACT_RECORD && exact_val_r_u32(r, out);
}
static inline bool exact_val_r_opt_tag(exact_val_r *r, bool *is_some) {
    uint8_t tag = 0;
    if (!exact_val_r_u8(r, &tag)) return false;
    if (tag == EXACT_NONE) { *is_some = false; return true; }
    if (tag == EXACT_SOME) { *is_some = true; return true; }
    return false;
}

static inline bool exact_val_r_skip_(exact_val_r *r, int depth) {
    if (depth > 64) return false;
    uint8_t tag = 0;
    if (!exact_val_r_u8(r, &tag)) return false;
    switch (tag) {
        case EXACT_NUMBER:
            if (r->len - r->pos < 8u) return false;
            r->pos += 8u;
            return true;
        case EXACT_BOOL:
            if (r->pos >= r->len) return false;
            r->pos += 1u;
            return true;
        case EXACT_TEXT: {
            uint32_t n = 0;
            if (!exact_val_r_u32(r, &n) || r->len - r->pos < n) return false;
            r->pos += n;
            return true;
        }
        case EXACT_UNIT:
        case EXACT_NONE:
            return true;
        case EXACT_SOME:
            return exact_val_r_skip_(r, depth + 1);
        case EXACT_LIST:
        case EXACT_RECORD: {
            uint32_t n = 0;
            if (!exact_val_r_u32(r, &n)) return false;
            for (uint32_t i = 0; i < n; i++) {
                if (!exact_val_r_skip_(r, depth + 1)) return false;
            }
            return true;
        }
        default:
            return false;
    }
}
static inline bool exact_val_r_skip(exact_val_r *r) { return exact_val_r_skip_(r, 0); }

/* --- IBSL v1 zero-copy reader & builder --- */
typedef struct {
    size_t row_count;
    size_t rows_offset;
    size_t pool_offset;
    size_t pool_end;
    uint32_t flags;
} exact_slab_header;

static inline uint32_t exact_get32_(const uint8_t *p, size_t at) {
    uint32_t v = 0;
    memcpy(&v, p + at, 4u);
    return v;
}
static inline uint64_t exact_get64_(const uint8_t *p, size_t at) {
    uint64_t v = 0;
    memcpy(&v, p + at, 8u);
    return v;
}
static inline size_t exact_align8_(size_t n) { return (n + 7u) & ~(size_t)7u; }

static inline bool exact_slab_header_open(
    const uint8_t *head, size_t head_len, size_t total_len,
    uint64_t schema_id, size_t row_stride, bool has_null_mask,
    exact_slab_header *out
) {
    if (!head || head_len < EXACT_SLAB_HEADER_BYTES || total_len < EXACT_SLAB_HEADER_BYTES) {
        return false;
    }
    if (exact_get32_(head, 0) != EXACT_SLAB_MAGIC
        || exact_get32_(head, 4) != EXACT_SLAB_VERSION) {
        return false;
    }
    if (exact_get64_(head, 8) != schema_id) return false;
    size_t row_count = (size_t)exact_get32_(head, 24);
    size_t stride = (size_t)exact_get32_(head, 28);
    uint32_t flags = exact_get32_(head, 32);
    if (stride != row_stride) return false;
    uint32_t allowed_flags = EXACT_SLAB_FLAG_ASCII_ONLY
        | EXACT_SLAB_FLAG_STR_OFFS_UTF16 | EXACT_SLAB_FLAG_HAS_NULL_MASK;
    if ((flags & ~allowed_flags) != 0) return false;
    if ((flags & EXACT_SLAB_FLAG_STR_OFFS_UTF16) != 0) return false;
    if (((flags & EXACT_SLAB_FLAG_HAS_NULL_MASK) != 0) != has_null_mask) return false;
    size_t dir_off = (size_t)exact_get32_(head, 36);
    size_t rows_off = (size_t)exact_get32_(head, 40);
    size_t pool_off = (size_t)exact_get32_(head, 44);
    size_t pool_len = (size_t)exact_get32_(head, 48);
    uint64_t total_bytes = exact_get64_(head, 56);
    if (row_count > (SIZE_MAX - EXACT_SLAB_HEADER_BYTES) / EXACT_SLAB_DIR_ENTRY_BYTES) {
        return false;
    }
    size_t exp_rows = EXACT_SLAB_HEADER_BYTES + row_count * EXACT_SLAB_DIR_ENTRY_BYTES;
    if (stride > 0 && row_count > (SIZE_MAX - exp_rows) / stride) return false;
    size_t exp_pool = exp_rows + row_count * stride;
    if (pool_len > SIZE_MAX - pool_off) return false;
    size_t pool_end = pool_off + pool_len;
    if (dir_off != EXACT_SLAB_HEADER_BYTES || rows_off != exp_rows || pool_off != exp_pool
        || total_bytes != (uint64_t)total_len || pool_end > total_len) {
        return false;
    }
    out->row_count = row_count;
    out->rows_offset = rows_off;
    out->pool_offset = pool_off;
    out->pool_end = pool_end;
    out->flags = flags;
    return true;
}

static inline bool exact_slab_is_null(const uint8_t *row, size_t field_index) {
    return (exact_get64_(row, 0) & (1ULL << field_index)) != 0;
}
static inline double exact_slab_f64(const uint8_t *row, size_t offset) {
    double v = 0.0;
    memcpy(&v, row + offset, 8u);
    return v;
}
static inline bool exact_slab_bool(const uint8_t *row, size_t offset) {
    return exact_get32_(row, offset) != 0;
}
static inline exact_str exact_slab_str(
    const uint8_t *row, const uint8_t *pool, size_t pool_len, size_t offset
) {
    uint32_t start = exact_get32_(row, offset);
    uint32_t len = exact_get32_(row, offset + 4u);
    if ((size_t)start > pool_len || (size_t)len > pool_len - (size_t)start) abort();
    exact_str s = { (const char *)(pool + start), (size_t)len };
    return s;
}

typedef struct {
    uint64_t schema_id;
    size_t stride;
    bool has_null_mask;
    exact_buf rows;
    exact_buf pool;
    size_t row_count;
    bool ascii_only;
} exact_slab_builder;

static inline void exact_slab_builder_init(
    exact_slab_builder *b, uint64_t schema_id, size_t stride, bool has_null_mask, size_t cap
) {
    b->schema_id = schema_id;
    b->stride = stride;
    b->has_null_mask = has_null_mask;
    exact_buf_init(&b->rows);
    exact_buf_init(&b->pool);
    if (cap > 0 && cap <= EXACT_SLAB_MAX_BYTES / (stride ? stride : 8u)) {
        exact_buf_reserve(&b->rows, cap * stride);
    }
    b->row_count = 0;
    b->ascii_only = true;
}

static inline void exact_slab_builder_free(exact_slab_builder *b) {
    exact_buf_free(&b->rows);
    exact_buf_free(&b->pool);
    b->row_count = 0;
}

static inline uint8_t *exact_slab_builder_begin_row(exact_slab_builder *b) {
    if (b->row_count >= (size_t)UINT32_MAX) return NULL;
    size_t next_count = b->row_count + 1u;
    size_t per_row = EXACT_SLAB_DIR_ENTRY_BYTES + b->stride;
    if (per_row > 0 && next_count > (EXACT_SLAB_MAX_BYTES - EXACT_SLAB_HEADER_BYTES) / per_row) {
        return NULL;
    }
    size_t rows_end = EXACT_SLAB_HEADER_BYTES + next_count * per_row;
    if (b->pool.len > EXACT_SLAB_MAX_BYTES - rows_end) return NULL;
    if (exact_align8_(rows_end + b->pool.len) > EXACT_SLAB_MAX_BYTES) return NULL;
    if (!exact_buf_reserve(&b->rows, b->stride)) return NULL;
    uint8_t *row = b->rows.data + b->rows.len;
    memset(row, 0, b->stride);
    b->rows.len += b->stride;
    b->row_count = next_count;
    return row;
}

static inline void exact_slab_builder_null(uint8_t *row, size_t field_index) {
    uint64_t mask = exact_get64_(row, 0) | (1ULL << field_index);
    memcpy(row, &mask, 8u);
}

static inline bool exact_slab_builder_f64(uint8_t *row, size_t offset, double value) {
    if (!exact_is_finite_(value)) return false;
    if (value == 0.0) value = 0.0;
    memcpy(row + offset, &value, 8u);
    return true;
}

static inline void exact_slab_builder_bool(uint8_t *row, size_t offset, bool value) {
    uint32_t v = value ? 1u : 0u;
    memcpy(row + offset, &v, 4u);
}

static inline bool exact_slab_builder_str(
    exact_slab_builder *b, uint8_t *row, size_t offset, exact_str s
) {
    if (s.len > 0 && (!s.data || !exact_utf8_valid_((const uint8_t *)s.data, s.len))) {
        return false;
    }
    size_t start = b->pool.len;
    size_t rows_end = EXACT_SLAB_HEADER_BYTES
        + b->row_count * EXACT_SLAB_DIR_ENTRY_BYTES + b->rows.len;
    if (s.len > (size_t)UINT32_MAX || start > (size_t)UINT32_MAX - s.len) return false;
    if (rows_end > EXACT_SLAB_MAX_BYTES || start > EXACT_SLAB_MAX_BYTES - rows_end
        || s.len > EXACT_SLAB_MAX_BYTES - rows_end - start
        || exact_align8_(rows_end + start + s.len) > EXACT_SLAB_MAX_BYTES) {
        return false;
    }
    for (size_t i = 0; i < s.len; i++) {
        if ((uint8_t)s.data[i] >= 0x80u) { b->ascii_only = false; break; }
    }
    if (!exact_buf_append(&b->pool, s.data, s.len)) return false;
    uint32_t u_start = (uint32_t)start;
    uint32_t u_len = (uint32_t)s.len;
    memcpy(row + offset, &u_start, 4u);
    memcpy(row + offset + 4u, &u_len, 4u);
    return true;
}

static inline bool exact_slab_builder_measure_(
    const exact_slab_builder *b, size_t *rows_off_out, size_t *pool_off_out, size_t *total_out
) {
    if (b->row_count > (size_t)UINT32_MAX || b->pool.len > (size_t)UINT32_MAX) return false;
    size_t rows_off = EXACT_SLAB_HEADER_BYTES + b->row_count * EXACT_SLAB_DIR_ENTRY_BYTES;
    size_t pool_off = rows_off + b->rows.len;
    if (rows_off > (size_t)UINT32_MAX || pool_off > (size_t)UINT32_MAX) return false;
    if (b->pool.len > EXACT_SLAB_MAX_BYTES - pool_off) return false;
    size_t total = exact_align8_(pool_off + b->pool.len);
    if (total > EXACT_SLAB_MAX_BYTES) return false;
    *rows_off_out = rows_off;
    *pool_off_out = pool_off;
    *total_out = total;
    return true;
}

static inline void exact_slab_builder_write_into_(
    const exact_slab_builder *b, uint8_t *dst, size_t rows_off, size_t pool_off, size_t total
) {
    memset(dst, 0, total);
    uint32_t magic = EXACT_SLAB_MAGIC, ver = EXACT_SLAB_VERSION;
    uint64_t slab_id = 1u, total64 = (uint64_t)total;
    uint32_t count = (uint32_t)b->row_count, stride = (uint32_t)b->stride;
    uint32_t flags = (b->ascii_only ? EXACT_SLAB_FLAG_ASCII_ONLY : 0u)
        | (b->has_null_mask ? EXACT_SLAB_FLAG_HAS_NULL_MASK : 0u);
    uint32_t hdr = EXACT_SLAB_HEADER_BYTES;
    uint32_t u_rows = (uint32_t)rows_off, u_pool = (uint32_t)pool_off;
    uint32_t u_plen = (uint32_t)b->pool.len;
    memcpy(dst + 0, &magic, 4u);
    memcpy(dst + 4, &ver, 4u);
    memcpy(dst + 8, &b->schema_id, 8u);
    memcpy(dst + 16, &slab_id, 8u);
    memcpy(dst + 24, &count, 4u);
    memcpy(dst + 28, &stride, 4u);
    memcpy(dst + 32, &flags, 4u);
    memcpy(dst + 36, &hdr, 4u);
    memcpy(dst + 40, &u_rows, 4u);
    memcpy(dst + 44, &u_pool, 4u);
    memcpy(dst + 48, &u_plen, 4u);
    memcpy(dst + 56, &total64, 8u);
    uint64_t rev = 1u;
    for (size_t r = 0; r < b->row_count; r++) {
        memcpy(dst + EXACT_SLAB_HEADER_BYTES + r * EXACT_SLAB_DIR_ENTRY_BYTES + 8u, &rev, 8u);
    }
    if (b->rows.len) memcpy(dst + rows_off, b->rows.data, b->rows.len);
    if (b->pool.len) memcpy(dst + pool_off, b->pool.data, b->pool.len);
}

static inline bool exact_slab_builder_finish(exact_slab_builder *b, exact_buf *out) {
    size_t rows_off = 0, pool_off = 0, total = 0;
    if (!exact_slab_builder_measure_(b, &rows_off, &pool_off, &total)) return false;
    out->len = 0;
    if (!exact_buf_reserve(out, total)) return false;
    out->len = total;
    exact_slab_builder_write_into_(b, out->data, rows_off, pool_off, total);
    return true;
}

/* --- Atomic reference-counted owned IBSL v1 slab buffer for zero-copy handoff (`drop_view`) --- */
static inline int64_t exact_ref_inc_(volatile int64_t *p) {
#if defined(__wasm__)
    return ++(*p);
#elif defined(_MSC_VER) && !defined(__clang__)
    return _InterlockedIncrement64(p);
#else
    return __atomic_add_fetch(p, 1, __ATOMIC_RELAXED);
#endif
}

static inline int64_t exact_ref_dec_(volatile int64_t *p) {
#if defined(__wasm__)
    return --(*p);
#elif defined(_MSC_VER) && !defined(__clang__)
    return _InterlockedDecrement64(p);
#else
    return __atomic_sub_fetch(p, 1, __ATOMIC_ACQ_REL);
#endif
}

static inline void exact_flag_set_(volatile int32_t *p, int32_t v) {
#if defined(__wasm__)
    *p = v;
#elif defined(_MSC_VER) && !defined(__clang__)
    _InterlockedExchange((volatile long *)p, (long)v);
#else
    __atomic_store_n(p, v, __ATOMIC_RELEASE);
#endif
}

static inline int32_t exact_flag_get_(const volatile int32_t *p) {
#if defined(__wasm__)
    return *p;
#elif defined(_MSC_VER) && !defined(__clang__)
    return (int32_t)_InterlockedCompareExchange((volatile long *)p, 0L, 0L);
#else
    return __atomic_load_n(p, __ATOMIC_ACQUIRE);
#endif
}

typedef struct exact_slab_buf_ {
    volatile int64_t refs;
    size_t length;
    exact_slab_header header;
    uint8_t *bytes;
} exact_slab_buf_;

static inline exact_slab_buf_ *exact_slab_buf_alloc_(size_t total) {
    size_t hdr_size = exact_align8_(sizeof(exact_slab_buf_));
    if (total > SIZE_MAX - hdr_size) return NULL;
    exact_slab_buf_ *buf = (exact_slab_buf_ *)malloc(hdr_size + total);
    if (!buf) return NULL;
    buf->refs = 1;
    buf->length = total;
    memset(&buf->header, 0, sizeof(buf->header));
    buf->bytes = ((uint8_t *)buf) + hdr_size;
    return buf;
}

static inline exact_slab_buf_ *exact_slab_buf_retain_(exact_slab_buf_ *b) {
    if (b) exact_ref_inc_(&b->refs);
    return b;
}

static inline void exact_slab_buf_release_(exact_slab_buf_ *b) {
    if (!b) return;
    if (exact_ref_dec_(&b->refs) == 0) free(b);
}

static inline exact_slab_buf_ *exact_slab_buf_finish_(exact_slab_builder *b) {
    size_t rows_off = 0, pool_off = 0, total = 0;
    if (!exact_slab_builder_measure_(b, &rows_off, &pool_off, &total)) {
        exact_slab_builder_free(b);
        return NULL;
    }
    exact_slab_buf_ *buf = exact_slab_buf_alloc_(total);
    if (!buf) {
        exact_slab_builder_free(b);
        return NULL;
    }
    exact_slab_builder_write_into_(b, buf->bytes, rows_off, pool_off, total);
    buf->header.row_count = b->row_count;
    buf->header.rows_offset = rows_off;
    buf->header.pool_offset = pool_off;
    buf->header.pool_end = pool_off + b->pool.len;
    buf->header.flags = (b->ascii_only ? EXACT_SLAB_FLAG_ASCII_ONLY : 0u)
        | (b->has_null_mask ? EXACT_SLAB_FLAG_HAS_NULL_MASK : 0u);
    exact_slab_builder_free(b);
    return buf;
}

static inline exact_slab_buf_ *exact_slab_buf_from_bytes_(
    const uint8_t *bytes, size_t len, uint64_t schema_id, size_t stride, bool has_null_mask
) {
    exact_slab_header h;
    if (!exact_slab_header_open(bytes, len, len, schema_id, stride, has_null_mask, &h)) return NULL;
    exact_slab_buf_ *buf = exact_slab_buf_alloc_(len);
    if (!buf) return NULL;
    memcpy(buf->bytes, bytes, len);
    buf->header = h;
    return buf;
}

static inline exact_slab_buf_ *exact_slab_buf_from_direct_(
    const exact_view *v, uint64_t schema_id, size_t stride, bool has_null_mask
) {
    if (!v || !v->bytes.data || v->bytes.length < EXACT_SLAB_HEADER_BYTES) return NULL;
    exact_slab_header h;
    if (!exact_slab_header_open(
            v->bytes.data, v->bytes.length, v->bytes.length, schema_id, stride, has_null_mask, &h)) {
        return NULL;
    }
    if (v->handle != 0) {
        exact_slab_buf_ *b = (exact_slab_buf_ *)(uintptr_t)v->handle;
        if (b->length != v->bytes.length || b->bytes != v->bytes.data) return NULL;
        return exact_slab_buf_retain_(b);
    }
    return exact_slab_buf_from_bytes_(v->bytes.data, v->bytes.length, schema_id, stride, has_null_mask);
}

static inline exact_view exact_slab_buf_into_direct_view_(exact_slab_buf_ *b) {
    exact_view v;
    v.handle = (uint64_t)(uintptr_t)b;
    v.bytes.data = b ? b->bytes : NULL;
    v.bytes.length = b ? b->length : 0u;
    return v;
}

static inline bool exact_bytes_into_direct_view_(exact_bytes s, exact_view *out) {
    if (!out) return false;
    if (s.length == 0) {
        out->handle = 0;
        out->bytes.data = NULL;
        out->bytes.length = 0;
        return true;
    }
    if (!s.data) return false;
    exact_slab_buf_ *buf = exact_slab_buf_alloc_(s.length);
    if (!buf) return false;
    memcpy(buf->bytes, s.data, s.length);
    *out = exact_slab_buf_into_direct_view_(buf);
    return true;
}

static inline bool exact_str_into_direct_view_(exact_str s, exact_view *out) {
    exact_bytes b = { (const uint8_t *)s.data, s.len };
    if (s.len && (!s.data || !exact_utf8_valid_(b.data, b.length))) return false;
    return exact_bytes_into_direct_view_(b, out);
}

static inline void exact_drop_view_impl_(uint64_t handle) {
    if (handle != 0) exact_slab_buf_release_((exact_slab_buf_ *)(uintptr_t)handle);
}

/* --- HTTP request value & builder helpers (shared by C, C++, Laser S, Blood) --- */
typedef struct {
    exact_str name;
    exact_str value;
} exact_header;

typedef struct {
    exact_str method;
    exact_str url;
    exact_header *headers;
    size_t header_count;
    size_t header_cap;
    const uint8_t *body;
    size_t body_len;
    bool body_owned;
    bool has_timeout;
    uint64_t timeout_ms; /* 0 with has_timeout == true means no timeout */
} exact_http_req;

static inline exact_http_req exact_http_request(const char *method, const char *url) {
    exact_http_req r;
    memset(&r, 0, sizeof(r));
    r.method = exact_str_from_cstr(method);
    r.url = exact_str_from_cstr(url);
    return r;
}
static inline exact_http_req exact_http_get(const char *url) { return exact_http_request("GET", url); }
static inline exact_http_req exact_http_post(const char *url) { return exact_http_request("POST", url); }
static inline exact_http_req exact_http_put(const char *url) { return exact_http_request("PUT", url); }
static inline exact_http_req exact_http_patch(const char *url) { return exact_http_request("PATCH", url); }
static inline exact_http_req exact_http_delete(const char *url) { return exact_http_request("DELETE", url); }

static inline void exact_http_header_str(exact_http_req *req, exact_str name, exact_str value) {
    if (req->header_count == req->header_cap) {
        size_t cap = req->header_cap ? req->header_cap * 2u : 4u;
        req->headers = (exact_header *)realloc(req->headers, cap * sizeof(exact_header));
        if (!req->headers) abort();
        req->header_cap = cap;
    }
    req->headers[req->header_count].name = name;
    req->headers[req->header_count].value = value;
    req->header_count++;
}
static inline void exact_http_header(exact_http_req *req, const char *name, const char *value) {
    exact_http_header_str(req, exact_str_from_cstr(name), exact_str_from_cstr(value));
}
static inline void exact_http_body(exact_http_req *req, const uint8_t *data, size_t len) {
    if (req->body_owned) free((void *)req->body);
    req->body = data;
    req->body_len = len;
    req->body_owned = false;
}
static inline void exact_http_body_take(exact_http_req *req, exact_buf *buf) {
    if (req->body_owned) free((void *)req->body);
    req->body = buf->data ? buf->data : (const uint8_t *)"";
    req->body_len = buf->len;
    req->body_owned = buf->data != NULL;
    buf->data = NULL;
    buf->len = 0;
    buf->cap = 0;
}
static inline void exact_http_ensure_json_ct_(exact_http_req *req) {
    for (size_t i = 0; i < req->header_count; i++) {
        if (req->headers[i].name.len == 12u) {
            const char *k = req->headers[i].name.data;
            const char *ct = "content-type";
            bool eq = true;
            for (size_t j = 0; j < 12u; j++) {
                char a = (k[j] >= 'A' && k[j] <= 'Z') ? (char)(k[j] - 'A' + 'a') : k[j];
                if (a != ct[j]) { eq = false; break; }
            }
            if (eq) return;
        }
    }
    exact_http_header(req, "Content-Type", "application/json");
}
static inline void exact_http_json_take(exact_http_req *req, exact_buf *buf) {
    exact_http_body_take(req, buf);
    exact_http_ensure_json_ct_(req);
}
static inline void exact_http_json_bytes(exact_http_req *req, const uint8_t *data, size_t len) {
    exact_http_body(req, data, len);
    exact_http_ensure_json_ct_(req);
}
static inline void exact_http_timeout_ms(exact_http_req *req, uint64_t ms) {
    const uint64_t max_ms = 8999999999999999ULL;
    req->has_timeout = true;
    req->timeout_ms = ms == 0u ? 1u : (ms > max_ms ? max_ms : ms);
}
static inline void exact_http_no_timeout(exact_http_req *req) {
    req->has_timeout = true;
    req->timeout_ms = 0;
}
static inline void exact_http_req_free(exact_http_req *req) {
    free(req->headers);
    if (req->body_owned) free((void *)req->body);
    memset(req, 0, sizeof(*req));
}

/* --- Export encoder (sources + direct functions with SHA-256 type digests) --- */
typedef struct {
    const char *name;
    const char *policy;
} exact_source_export_;

static inline void exact_app_encode_exports_all_(
    exact_library *lib,
    const exact_source_export_ *sources, uint32_t source_count,
    const char *const *fn_names, const char *const *fn_digests,
    const exact_direct_fn *fn_ptrs, uint32_t fn_count
) {
    exact_buf b;
    exact_buf_init(&b);
    exact_val_w_list(&b, source_count + fn_count);
    for (uint32_t i = 0; i < source_count; i++) {
        exact_val_w_list(&b, 3u);
        exact_val_w_f64(&b, (double)EXACT_EXPORT_SOURCE);
        exact_val_w_cstr(&b, sources[i].name);
        exact_val_w_cstr(&b, sources[i].policy);
    }
    for (uint32_t i = 0; i < fn_count; i++) {
        exact_val_w_list(&b, 3u);
        exact_val_w_f64(&b, (double)EXACT_EXPORT_FUNCTION);
        exact_val_w_cstr(&b, fn_names[i]);
        exact_val_w_cstr(&b, fn_digests[i]);
    }
    lib->exports.data = b.data;
    lib->exports.length = b.len;
    lib->functions = (const void *const *)fn_ptrs;
    lib->function_count = fn_count;
}

#endif
