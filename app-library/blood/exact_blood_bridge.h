/* C11 host bridge for Blood 0.0.28 compiled app code (`app.blood`) built on `exact_app.h` and
 * `exact_schema_json.h` (LLP 1279 D1, D4, D6).
 *
 * On wasm32, delegates `exact_app.h`'s allocator to Blood's `blood_alloc`/`blood_free` so both
 * runtimes share one linear heap with zero `__heap_base` conflict. On native hosts, uses
 * `--rt-prefix exact_blood` and checks `exact_blood_last_trap_code()` so traps end only the
 * library without crashing the host process.
 *
 * All tables and builders are tracked by generational handles in the active runtime or direct-call
 * scope: releasing twice is a safe no-op, stale handles are rejected, and closing the runtime or
 * finishing a direct call (including after a trap) releases every remaining table and builder. */
#ifndef EXACT_BLOOD_BRIDGE_H
#define EXACT_BLOOD_BRIDGE_H

#if defined(__wasm__)
#define EXACT_BLD_TLS_
#define EXACT_WASM_EXTERNAL_ALLOC_ 1
#include <stddef.h>
#include <stdint.h>
extern void *blood_alloc(size_t size, size_t align);
extern void blood_free(void *ptr, size_t size);
__attribute__((weak)) extern void __wasm_call_ctors(void);
void *exact_wasm_ext_alloc_(size_t size, size_t align) { return blood_alloc(size, align); }
void exact_wasm_ext_free_(void *ptr, size_t size) { blood_free(ptr, size); }
#else
#include <stddef.h>
#include <stdint.h>
#if defined(_WIN32)
#define EXACT_BLD_TLS_ __declspec(thread)
/* On PE/COFF Windows, `--rt-prefix` aliases exports at link time while the internal
 * runtime symbols keep their `blood_*` names. */
extern int32_t blood_thread_enter(void);
extern int32_t blood_last_trap_code(void);
#define exact_blood_thread_enter blood_thread_enter
#define exact_blood_last_trap_code blood_last_trap_code
#else
#define EXACT_BLD_TLS_ _Thread_local
extern int32_t exact_blood_thread_enter(void);
extern int32_t exact_blood_last_trap_code(void);
#endif
#endif

#include "exact_app.h"
#include "exact_schema_json.h"

static const exact_sch_table *exact_bld_schema_ptr_(void);

typedef struct exact_bld_res_ {
    bool ok;
    exact_buf data;
} exact_bld_res_;

typedef struct exact_bld_cb_ {
    exact_runtime *rt;
    uint64_t tag;
    uint64_t ctx;
} exact_bld_cb_;

typedef struct exact_bld_http_builder_ {
    exact_http_req req;
    exact_buf method_buf;
    exact_buf url_buf;
    exact_buf body_buf;
    char **hdr_names;
    char **hdr_vals;
    size_t hdr_count;
    size_t hdr_cap;
} exact_bld_http_builder_;

typedef struct exact_bld_table_slot_ {
    uint32_t gen;
    bool in_use;
    bool opened;
    exact_table_ref_ ref;
    exact_bytes borrowed;
    exact_slab_header hdr;
} exact_bld_table_slot_;

typedef struct exact_bld_builder_slot_ {
    uint32_t gen;
    bool in_use;
    bool in_row;
    exact_slab_builder sb;
    size_t row_offset;
    size_t row_pool_start;
} exact_bld_builder_slot_;

typedef struct exact_bld_scope_ {
    exact_bld_table_slot_ *tables;
    size_t tables_cap;
    exact_bld_builder_slot_ *builders;
    size_t builders_cap;
    exact_view direct_ret_view;
    uint32_t next_gen;
} exact_bld_scope_;

typedef struct exact_bld_app_box_ {
    uint64_t box_handle;
    bool trapped;
    exact_bld_scope_ scope;
    uint64_t *turn_inputs;
    size_t turn_inputs_len;
    size_t turn_inputs_cap;
} exact_bld_app_box_;

static EXACT_BLD_TLS_ exact_bld_scope_ *exact_bld_active_scope_ = NULL;

static inline void exact_bld_check_trap_(exact_bld_app_box_ *box) {
#ifndef __wasm__
    if (exact_blood_last_trap_code() != 0 && box) box->trapped = true;
#else
    (void)box;
#endif
}

static void exact_bld_dispatch_http_(
    exact_bld_app_box_ *box, uint64_t call_h, uint64_t tag, uint64_t ctx,
    uint64_t rep_h, uint32_t status, bool ok
);
static void exact_bld_dispatch_drop_(exact_bld_app_box_ *box, uint64_t tag, uint64_t ctx);

/* --- Generational scope management (zero leaks, zero double-frees) --- */
static uint32_t exact_bld_next_gen_(exact_bld_scope_ *sc) {
    sc->next_gen++;
    if (sc->next_gen == 0u) sc->next_gen = 1u;
    return sc->next_gen;
}

static uint64_t exact_bld_scope_alloc_table_(
    exact_bld_scope_ *sc, exact_table_ref_ ref, exact_bytes borrowed
) {
    if (!sc) {
        exact_table_ref_release_(&ref);
        return 0u;
    }
    size_t idx = sc->tables_cap;
    for (size_t i = 0; i < sc->tables_cap; i++) {
        if (!sc->tables[i].in_use) { idx = i; break; }
    }
    if (idx == sc->tables_cap) {
        size_t next = sc->tables_cap ? sc->tables_cap * 2u : 8u;
        exact_bld_table_slot_ *arr =
            (exact_bld_table_slot_ *)realloc(sc->tables, next * sizeof(*arr));
        if (!arr) {
            exact_table_ref_release_(&ref);
            abort();
        }
        memset(arr + sc->tables_cap, 0, (next - sc->tables_cap) * sizeof(*arr));
        sc->tables = arr;
        sc->tables_cap = next;
    }
    exact_bld_table_slot_ *s = &sc->tables[idx];
    memset(s, 0, sizeof(*s));
    s->gen = exact_bld_next_gen_(sc);
    s->in_use = true;
    s->ref = ref;
    s->borrowed = borrowed;
    return ((uint64_t)s->gen << 32) | (uint64_t)(idx + 1u);
}

static exact_bld_table_slot_ *exact_bld_scope_get_table_(exact_bld_scope_ *sc, uint64_t h) {
    if (!sc || h == 0u) return NULL;
    uint32_t idx1 = (uint32_t)(h & 0xffffffffu);
    uint32_t gen = (uint32_t)(h >> 32);
    if (idx1 == 0u || (size_t)(idx1 - 1u) >= sc->tables_cap) return NULL;
    exact_bld_table_slot_ *s = &sc->tables[idx1 - 1u];
    if (!s->in_use || s->gen != gen) return NULL;
    return s;
}

static exact_bytes exact_bld_slot_bytes_(exact_bld_table_slot_ *s) {
    if (s->borrowed.data || (!s->ref.owned && !s->ref.held)) return s->borrowed;
    return exact_table_ref_bytes_(s->ref);
}

static exact_bld_builder_slot_ *exact_bld_scope_get_builder_(exact_bld_scope_ *sc, uint64_t h) {
    if (!sc || h == 0u) return NULL;
    uint32_t idx1 = (uint32_t)(h & 0xffffffffu);
    uint32_t gen = (uint32_t)(h >> 32);
    if (idx1 == 0u || (size_t)(idx1 - 1u) >= sc->builders_cap) return NULL;
    exact_bld_builder_slot_ *b = &sc->builders[idx1 - 1u];
    if (!b->in_use || b->gen != gen) return NULL;
    return b;
}

static inline void exact_bld_scope_destroy_(exact_bld_scope_ *sc) {
    if (!sc) return;
    for (size_t i = 0; i < sc->builders_cap; i++) {
        if (sc->builders[i].in_use) {
            exact_slab_builder_free(&sc->builders[i].sb);
            sc->builders[i].in_use = false;
            sc->builders[i].gen++;
        }
    }
    free(sc->builders);
    sc->builders = NULL;
    sc->builders_cap = 0u;
    for (size_t i = 0; i < sc->tables_cap; i++) {
        if (sc->tables[i].in_use) {
            exact_table_ref_ ref = sc->tables[i].ref;
            memset(&sc->tables[i].ref, 0, sizeof(ref));
            sc->tables[i].in_use = false;
            sc->tables[i].gen++;
            exact_table_ref_release_(&ref);
        }
    }
    free(sc->tables);
    sc->tables = NULL;
    sc->tables_cap = 0u;
    if (sc->direct_ret_view.handle != 0u) {
        exact_drop_view_impl_(sc->direct_ret_view.handle);
        sc->direct_ret_view.handle = 0u;
    }
}

int32_t exact_bld_direct_ret_bytes(const uint8_t *data, size_t len) {
    exact_bytes bytes = { data, len };
    if (!exact_bld_active_scope_) return EXACT_ERR_INVALID;
    return exact_bytes_into_direct_view_(bytes, &exact_bld_active_scope_->direct_ret_view)
        ? 0 : EXACT_ERR_INVALID;
}

int32_t exact_bld_direct_ret_str(const uint8_t *data, size_t len) {
    if (!exact_bld_active_scope_) return EXACT_ERR_INVALID;
    if (exact_bld_active_scope_->direct_ret_view.handle != 0u) {
        exact_drop_view_impl_(exact_bld_active_scope_->direct_ret_view.handle);
    }
    memset(&exact_bld_active_scope_->direct_ret_view, 0, sizeof(exact_view));
    exact_str s = { (const char *)data, len };
    if (!exact_str_into_direct_view_(s, &exact_bld_active_scope_->direct_ret_view)) {
        return EXACT_ERR_UTF8;
    }
    return 0;
}

static inline int32_t exact_bld_table_take_direct_view_(
    exact_bld_scope_ *sc, uint64_t h,
    uint64_t schema_id, uint32_t stride, bool has_null_mask, exact_view *out
) {
    exact_bld_table_slot_ *s = exact_bld_scope_get_table_(sc, h);
    if (!s || (!s->ref.owned && !s->ref.held)) return EXACT_ERR_TABLE;
    exact_bytes b = exact_table_ref_bytes_(s->ref);
    exact_slab_header hdr;
    if (!exact_slab_header_open(
            b.data, b.length, b.length, schema_id, stride, has_null_mask, &hdr)) {
        return EXACT_ERR_TABLE;
    }
    exact_table_ref_ ref = s->ref;
    memset(&s->ref, 0, sizeof(ref));
    s->in_use = false;
    s->opened = false;
    s->gen++;
    if (!exact_table_ref_into_direct_view_(&ref, schema_id, stride, has_null_mask, out)) {
        exact_table_ref_release_(&ref);
        return EXACT_ERR_TABLE;
    }
    return 0;
}

/* --- Call & runtime handle helpers (Blood slices pass `(const uint8_t *, size_t)`) --- */
void exact_bld_answer_raw(uint64_t call_h, const uint8_t *pv, size_t n_pv) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return;
    exact_answer_encoded_(call, pv, n_pv);
}

void exact_bld_answer_table(uint64_t call_h, uint64_t table_h) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return;
    exact_bld_table_slot_ *s = exact_bld_scope_get_table_(exact_bld_active_scope_, table_h);
    if (!s || (!s->ref.owned && !s->ref.held)) {
        exact_fail(call, "E_TABLE", "invalid or released table");
        return;
    }
    exact_answer_table_(call, s->ref);
}

void exact_bld_fail_raw(
    uint64_t call_h, const uint8_t *code, size_t n_code, const uint8_t *msg, size_t n_msg
) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return;
    exact_str c = { (const char *)code, n_code };
    exact_str m = { (const char *)msg, n_msg };
    exact_fail_str(call, c, m);
}

bool exact_bld_after_failure(uint64_t call_h) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    return call ? exact_after_failure(exact_call_runtime(call)) : false;
}

void exact_bld_reopen(uint64_t call_h) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (call) exact_reopen(exact_call_runtime(call));
}

static void exact_bld_drop_cb_(void *raw) {
    exact_bld_cb_ *cb = (exact_bld_cb_ *)raw;
    if (!cb) return;
    if (cb->rt && cb->rt->app) {
        exact_bld_dispatch_drop_((exact_bld_app_box_ *)cb->rt->app, cb->tag, cb->ctx);
    }
    free(cb);
}

void exact_bld_call_on_drop(uint64_t call_h, uint64_t tag, uint64_t ctx) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return;
    exact_bld_cb_ *cb = (exact_bld_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) return;
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    exact_call_on_drop(call, exact_bld_drop_cb_, cb);
}

/* --- HTTP request builder, send, spawn, and reply accessors --- */
static char *exact_bld_dup_cstr_(const uint8_t *data, size_t len) {
    char *s = (char *)malloc(len + 1u);
    if (!s) abort();
    if (len > 0) memcpy(s, data, len);
    s[len] = '\0';
    return s;
}

static void exact_bld_http_free_(exact_bld_http_builder_ *b) {
    if (!b) return;
    exact_buf_free(&b->method_buf);
    exact_buf_free(&b->url_buf);
    exact_buf_free(&b->body_buf);
    for (size_t i = 0; i < b->hdr_count; i++) {
        free(b->hdr_names[i]);
        free(b->hdr_vals[i]);
    }
    free(b->hdr_names);
    free(b->hdr_vals);
    free(b);
}

uint64_t exact_bld_http_new(
    const uint8_t *method, size_t n_method, const uint8_t *url, size_t n_url
) {
    exact_bld_http_builder_ *b = (exact_bld_http_builder_ *)calloc(1, sizeof(*b));
    if (!b) abort();
    exact_buf_init(&b->method_buf);
    exact_buf_append(&b->method_buf, method, n_method);
    exact_buf_push(&b->method_buf, 0);
    exact_buf_init(&b->url_buf);
    exact_buf_append(&b->url_buf, url, n_url);
    exact_buf_push(&b->url_buf, 0);
    exact_buf_init(&b->body_buf);
    b->req = exact_http_request((const char *)b->method_buf.data, (const char *)b->url_buf.data);
    return (uint64_t)(uintptr_t)b;
}

void exact_bld_http_header(
    uint64_t req_h, const uint8_t *name, size_t n_name, const uint8_t *val, size_t n_val
) {
    exact_bld_http_builder_ *b = (exact_bld_http_builder_ *)(uintptr_t)req_h;
    if (!b) return;
    if (b->hdr_count == b->hdr_cap) {
        size_t next = b->hdr_cap ? b->hdr_cap * 2u : 4u;
        b->hdr_names = (char **)realloc(b->hdr_names, next * sizeof(char *));
        b->hdr_vals = (char **)realloc(b->hdr_vals, next * sizeof(char *));
        b->hdr_cap = next;
    }
    char *k = exact_bld_dup_cstr_(name, n_name);
    char *v = exact_bld_dup_cstr_(val, n_val);
    b->hdr_names[b->hdr_count] = k;
    b->hdr_vals[b->hdr_count] = v;
    b->hdr_count++;
    exact_http_header(&b->req, k, v);
}

void exact_bld_http_bearer(uint64_t req_h, const uint8_t *tok, size_t n_tok) {
    exact_buf v;
    exact_buf_init(&v);
    exact_buf_cstr(&v, "Bearer ");
    exact_buf_append(&v, tok, n_tok);
    exact_bld_http_header(req_h, (const uint8_t *)"Authorization", 13u, v.data, v.len);
    exact_buf_free(&v);
}

void exact_bld_http_body(uint64_t req_h, const uint8_t *data, size_t n_data) {
    exact_bld_http_builder_ *b = (exact_bld_http_builder_ *)(uintptr_t)req_h;
    if (!b) return;
    b->body_buf.len = 0;
    exact_buf_append(&b->body_buf, data, n_data);
    exact_http_body(&b->req, b->body_buf.data, b->body_buf.len);
}

void exact_bld_http_json_bytes(uint64_t req_h, const uint8_t *data, size_t n_data) {
    exact_bld_http_builder_ *b = (exact_bld_http_builder_ *)(uintptr_t)req_h;
    if (!b) return;
    b->body_buf.len = 0;
    exact_buf_append(&b->body_buf, data, n_data);
    exact_http_json_bytes(&b->req, b->body_buf.data, b->body_buf.len);
}

void exact_bld_http_timeout(uint64_t req_h, uint64_t ms) {
    exact_bld_http_builder_ *b = (exact_bld_http_builder_ *)(uintptr_t)req_h;
    if (b) exact_http_timeout_ms(&b->req, ms);
}

void exact_bld_http_no_timeout(uint64_t req_h) {
    exact_bld_http_builder_ *b = (exact_bld_http_builder_ *)(uintptr_t)req_h;
    if (b) exact_http_no_timeout(&b->req);
}

static void exact_bld_on_http_reply_(exact_call *call, const exact_http_reply *reply, void *raw) {
    exact_bld_cb_ *cb = (exact_bld_cb_ *)raw;
    if (!cb) return;
    exact_runtime *rt = cb->rt;
    uint64_t tag = cb->tag;
    uint64_t ctx = cb->ctx;
    free(cb);
    if (!rt || !rt->app) return;
    exact_bld_dispatch_http_(
        (exact_bld_app_box_ *)rt->app,
        (uint64_t)(uintptr_t)call,
        tag,
        ctx,
        (uint64_t)(uintptr_t)reply,
        reply ? (uint32_t)reply->status : 0u,
        reply ? reply->ok : false
    );
}

void exact_bld_http_send(uint64_t call_h, uint64_t req_h, uint64_t tag, uint64_t ctx) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    exact_bld_http_builder_ *b = (exact_bld_http_builder_ *)(uintptr_t)req_h;
    if (!b) return;
    if (!call) { exact_bld_http_free_(b); return; }
    exact_bld_cb_ *cb = (exact_bld_cb_ *)calloc(1, sizeof(*cb));
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    exact_http_send_with_drop(call, &b->req, exact_bld_on_http_reply_, exact_bld_drop_cb_, cb);
    exact_bld_http_free_(b);
}

void exact_bld_http_spawn(uint64_t call_h, uint64_t req_h, uint64_t tag, uint64_t ctx) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    exact_bld_http_builder_ *b = (exact_bld_http_builder_ *)(uintptr_t)req_h;
    if (!b) return;
    if (!call) { exact_bld_http_free_(b); return; }
    exact_bld_cb_ *cb = (exact_bld_cb_ *)calloc(1, sizeof(*cb));
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    exact_http_spawn(exact_call_runtime(call), &b->req, exact_bld_on_http_reply_, exact_bld_drop_cb_, cb);
    exact_bld_http_free_(b);
}

uint32_t exact_bld_reply_body_len(uint64_t rep_h) {
    const exact_http_reply *r = (const exact_http_reply *)(uintptr_t)rep_h;
    return r ? (uint32_t)r->body.length : 0u;
}

void exact_bld_reply_body_copy(uint64_t rep_h, uint8_t *dst, size_t n_dst) {
    const exact_http_reply *r = (const exact_http_reply *)(uintptr_t)rep_h;
    if (r && r->body.data && n_dst > 0 && n_dst <= r->body.length) {
        memcpy(dst, r->body.data, n_dst);
    }
}

uint32_t exact_bld_reply_header_len(uint64_t rep_h, const uint8_t *name, size_t n_name) {
    const exact_http_reply *r = (const exact_http_reply *)(uintptr_t)rep_h;
    if (!r) return 0u;
    char *k = exact_bld_dup_cstr_(name, n_name);
    exact_str v = exact_http_reply_header(r, k);
    free(k);
    return (uint32_t)v.len;
}

void exact_bld_reply_header_copy(
    uint64_t rep_h, const uint8_t *name, size_t n_name, uint8_t *dst, size_t n_dst
) {
    const exact_http_reply *r = (const exact_http_reply *)(uintptr_t)rep_h;
    if (!r || n_dst == 0) return;
    char *k = exact_bld_dup_cstr_(name, n_name);
    exact_str v = exact_http_reply_header(r, k);
    free(k);
    if (v.data && n_dst <= v.len) memcpy(dst, v.data, n_dst);
}

uint32_t exact_bld_reply_error_len(uint64_t rep_h) {
    const exact_http_reply *r = (const exact_http_reply *)(uintptr_t)rep_h;
    return r ? (uint32_t)r->error.len : 0u;
}

uint32_t exact_bld_reply_error_kind(uint64_t rep_h) {
    const exact_http_reply *r = (const exact_http_reply *)(uintptr_t)rep_h;
    return r ? (uint32_t)r->error_kind : 0u;
}

void exact_bld_reply_error_copy(uint64_t rep_h, uint8_t *dst, size_t n_dst) {
    const exact_http_reply *r = (const exact_http_reply *)(uintptr_t)rep_h;
    if (r && r->error.data && n_dst > 0 && n_dst <= r->error.len) {
        memcpy(dst, r->error.data, n_dst);
    }
}

/* --- Zero-copy IBSL v1 tables & builders --- */
uint32_t exact_bld_table_open(
    uint64_t table_h, uint64_t schema_id, uint32_t stride, bool need_null_mask
) {
    exact_bld_table_slot_ *s = exact_bld_scope_get_table_(exact_bld_active_scope_, table_h);
    if (!s) return 0xffffffffu;
    if (!s->opened) {
        exact_bytes b = exact_bld_slot_bytes_(s);
        if (!exact_slab_header_open(
                b.data, b.length, b.length, schema_id, stride, need_null_mask, &s->hdr)) {
            return 0xffffffffu;
        }
        s->opened = true;
    }
    return (uint32_t)s->hdr.row_count;
}

uint64_t exact_bld_table_retain(uint64_t table_h) {
    exact_bld_scope_ *sc = exact_bld_active_scope_;
    exact_bld_table_slot_ *s = exact_bld_scope_get_table_(sc, table_h);
    if (!s || (!s->ref.owned && !s->ref.held)) return 0u;
    exact_table_ref_ dup = exact_table_ref_retain_(s->ref);
    exact_bytes none = { NULL, 0u };
    return exact_bld_scope_alloc_table_(sc, dup, none);
}

void exact_bld_table_release(uint64_t table_h) {
    exact_bld_table_slot_ *s = exact_bld_scope_get_table_(exact_bld_active_scope_, table_h);
    if (!s) return;
    exact_table_ref_ ref = s->ref;
    memset(&s->ref, 0, sizeof(ref));
    s->in_use = false;
    s->opened = false;
    s->gen++;
    exact_table_ref_release_(&ref);
}

uint64_t exact_bld_table_from_bytes(
    const uint8_t *data, size_t n_data, uint64_t schema_id, uint32_t stride, bool need_null_mask
) {
    exact_bld_scope_ *sc = exact_bld_active_scope_;
    if (!sc) return 0u;
    exact_slab_buf_ *buf = exact_slab_buf_from_bytes_(data, n_data, schema_id, stride, need_null_mask);
    if (!buf) return 0u;
    exact_bytes none = { NULL, 0u };
    return exact_bld_scope_alloc_table_(sc, exact_table_ref_from_owned_(buf), none);
}

uint32_t exact_bld_table_bytes_len(uint64_t table_h) {
    exact_bld_table_slot_ *s = exact_bld_scope_get_table_(exact_bld_active_scope_, table_h);
    if (!s) return 0u;
    exact_bytes b = exact_bld_slot_bytes_(s);
    return b.length <= (size_t)UINT32_MAX ? (uint32_t)b.length : 0u;
}

void exact_bld_table_bytes_copy(uint64_t table_h, uint8_t *dst, size_t n_dst) {
    exact_bld_table_slot_ *s = exact_bld_scope_get_table_(exact_bld_active_scope_, table_h);
    if (!s || n_dst == 0u) return;
    exact_bytes b = exact_bld_slot_bytes_(s);
    if (b.data && n_dst <= b.length) memcpy(dst, b.data, n_dst);
}

static inline const uint8_t *exact_bld_row_ptr_(
    exact_bld_table_slot_ *s, uint32_t row, uint32_t stride
) {
    exact_bytes b = exact_bld_slot_bytes_(s);
    return b.data + s->hdr.rows_offset + (size_t)row * (size_t)stride;
}

double exact_bld_slab_f64(uint64_t view_h, uint32_t row, uint32_t stride, uint32_t offset) {
    exact_bld_table_slot_ *s = exact_bld_scope_get_table_(exact_bld_active_scope_, view_h);
    if (!s || !s->opened || row >= s->hdr.row_count) return 0.0;
    return exact_slab_f64(exact_bld_row_ptr_(s, row, stride), offset);
}

bool exact_bld_slab_bool(uint64_t view_h, uint32_t row, uint32_t stride, uint32_t offset) {
    exact_bld_table_slot_ *s = exact_bld_scope_get_table_(exact_bld_active_scope_, view_h);
    if (!s || !s->opened || row >= s->hdr.row_count) return false;
    return exact_slab_bool(exact_bld_row_ptr_(s, row, stride), offset);
}

bool exact_bld_slab_is_null(uint64_t view_h, uint32_t row, uint32_t stride, uint32_t field_idx) {
    exact_bld_table_slot_ *s = exact_bld_scope_get_table_(exact_bld_active_scope_, view_h);
    if (!s || !s->opened || row >= s->hdr.row_count) return true;
    return exact_slab_is_null(exact_bld_row_ptr_(s, row, stride), field_idx);
}

uint32_t exact_bld_slab_str_len(uint64_t view_h, uint32_t row, uint32_t stride, uint32_t offset) {
    exact_bld_table_slot_ *s = exact_bld_scope_get_table_(exact_bld_active_scope_, view_h);
    if (!s || !s->opened || row >= s->hdr.row_count) return 0u;
    exact_bytes b = exact_bld_slot_bytes_(s);
    exact_str str = exact_slab_str(
        b.data + s->hdr.rows_offset + (size_t)row * (size_t)stride,
        b.data + s->hdr.pool_offset,
        s->hdr.pool_end - s->hdr.pool_offset,
        offset
    );
    return (uint32_t)str.len;
}

void exact_bld_slab_str_copy(
    uint64_t view_h, uint32_t row, uint32_t stride, uint32_t offset, uint8_t *dst, size_t n_dst
) {
    exact_bld_table_slot_ *s = exact_bld_scope_get_table_(exact_bld_active_scope_, view_h);
    if (!s || !s->opened || row >= s->hdr.row_count || n_dst == 0u) return;
    exact_bytes b = exact_bld_slot_bytes_(s);
    exact_str str = exact_slab_str(
        b.data + s->hdr.rows_offset + (size_t)row * (size_t)stride,
        b.data + s->hdr.pool_offset,
        s->hdr.pool_end - s->hdr.pool_offset,
        offset
    );
    if (str.data && n_dst <= str.len) memcpy(dst, str.data, n_dst);
}

/* --- Tracked C-backed IBSL v1 slab builder (zero-copy finish, any size on native) --- */
uint64_t exact_bld_builder_new(uint64_t schema_id, uint32_t stride, bool has_null_mask) {
    exact_bld_scope_ *sc = exact_bld_active_scope_;
    if (!sc) return 0u;
    size_t idx = sc->builders_cap;
    for (size_t i = 0; i < sc->builders_cap; i++) {
        if (!sc->builders[i].in_use) { idx = i; break; }
    }
    if (idx == sc->builders_cap) {
        size_t next = sc->builders_cap ? sc->builders_cap * 2u : 4u;
        exact_bld_builder_slot_ *arr =
            (exact_bld_builder_slot_ *)realloc(sc->builders, next * sizeof(*arr));
        if (!arr) abort();
        memset(arr + sc->builders_cap, 0, (next - sc->builders_cap) * sizeof(*arr));
        sc->builders = arr;
        sc->builders_cap = next;
    }
    exact_bld_builder_slot_ *b = &sc->builders[idx];
    memset(b, 0, sizeof(*b));
    b->gen = exact_bld_next_gen_(sc);
    b->in_use = true;
    exact_slab_builder_init(&b->sb, schema_id, stride, has_null_mask, 0u);
    return ((uint64_t)b->gen << 32) | (uint64_t)(idx + 1u);
}

static void exact_bld_builder_abort_row_(exact_bld_builder_slot_ *b) {
    if (!b || !b->in_row) return;
    b->sb.rows.len = b->row_offset;
    b->sb.pool.len = b->row_pool_start;
    if (b->sb.row_count > 0u) b->sb.row_count--;
    b->in_row = false;
}

bool exact_bld_builder_begin_row(uint64_t bh) {
    exact_bld_builder_slot_ *b = exact_bld_scope_get_builder_(exact_bld_active_scope_, bh);
    if (!b) return false;
    if (b->in_row) exact_bld_builder_abort_row_(b);
    b->row_offset = b->sb.rows.len;
    b->row_pool_start = b->sb.pool.len;
    if (!exact_slab_builder_begin_row(&b->sb)) return false;
    b->in_row = true;
    return true;
}

void exact_bld_builder_set_null(uint64_t bh, uint32_t field_idx) {
    exact_bld_builder_slot_ *b = exact_bld_scope_get_builder_(exact_bld_active_scope_, bh);
    if (!b || !b->in_row) return;
    exact_slab_builder_null(b->sb.rows.data + b->row_offset, field_idx);
}

bool exact_bld_builder_put_f64(uint64_t bh, uint32_t offset, double v) {
    exact_bld_builder_slot_ *b = exact_bld_scope_get_builder_(exact_bld_active_scope_, bh);
    if (!b || !b->in_row) return false;
    if (!exact_slab_builder_f64(b->sb.rows.data + b->row_offset, offset, v)) {
        exact_bld_builder_abort_row_(b);
        return false;
    }
    return true;
}

void exact_bld_builder_put_bool(uint64_t bh, uint32_t offset, bool v) {
    exact_bld_builder_slot_ *b = exact_bld_scope_get_builder_(exact_bld_active_scope_, bh);
    if (!b || !b->in_row) return;
    exact_slab_builder_bool(b->sb.rows.data + b->row_offset, offset, v);
}

bool exact_bld_builder_put_str(uint64_t bh, uint32_t offset, const uint8_t *data, size_t len) {
    exact_bld_builder_slot_ *b = exact_bld_scope_get_builder_(exact_bld_active_scope_, bh);
    if (!b || !b->in_row) return false;
    exact_str s = { (const char *)data, len };
    if (!exact_slab_builder_str(&b->sb, b->sb.rows.data + b->row_offset, offset, s)) {
        exact_bld_builder_abort_row_(b);
        return false;
    }
    return true;
}

void exact_bld_builder_commit_row(uint64_t bh) {
    exact_bld_builder_slot_ *b = exact_bld_scope_get_builder_(exact_bld_active_scope_, bh);
    if (b) b->in_row = false;
}

uint64_t exact_bld_builder_finish(uint64_t bh) {
    exact_bld_scope_ *sc = exact_bld_active_scope_;
    exact_bld_builder_slot_ *b = exact_bld_scope_get_builder_(sc, bh);
    if (!b) return 0u;
    if (b->in_row) exact_bld_builder_abort_row_(b);
    exact_slab_buf_ *buf = exact_slab_buf_finish_(&b->sb);
    b->in_use = false;
    b->gen++;
    if (!buf) return 0u;
    exact_bytes none = { NULL, 0u };
    return exact_bld_scope_alloc_table_(sc, exact_table_ref_from_owned_(buf), none);
}

void exact_bld_builder_free(uint64_t bh) {
    exact_bld_builder_slot_ *b = exact_bld_scope_get_builder_(exact_bld_active_scope_, bh);
    if (!b) return;
    exact_slab_builder_free(&b->sb);
    b->in_use = false;
    b->in_row = false;
    b->gen++;
}

/* --- Schema-driven strict RFC 8259 JSON encode/decode over `exact_schema_json.h` --- */
uint64_t exact_bld_json_decode(uint32_t type_id, const uint8_t *data, size_t n_data) {
    exact_bld_res_ *res = (exact_bld_res_ *)calloc(1, sizeof(*res));
    if (!res) abort();
    exact_buf pv, err;
    exact_buf_init(&pv);
    exact_buf_init(&err);
    if (exact_schema_json_to_pv(exact_bld_schema_ptr_(), type_id, data, n_data, &pv, &err)) {
        res->ok = true;
        res->data = pv;
        exact_buf_free(&err);
    } else {
        res->ok = false;
        res->data = err;
        exact_buf_free(&pv);
    }
    return (uint64_t)(uintptr_t)res;
}

uint64_t exact_bld_json_encode(uint32_t type_id, const uint8_t *pv, size_t n_pv) {
    exact_bld_res_ *res = (exact_bld_res_ *)calloc(1, sizeof(*res));
    if (!res) abort();
    exact_buf js, err;
    exact_buf_init(&js);
    exact_buf_init(&err);
    if (exact_schema_pv_to_json(exact_bld_schema_ptr_(), type_id, pv, n_pv, &js, &err)) {
        res->ok = true;
        res->data = js;
        exact_buf_free(&err);
    } else {
        res->ok = false;
        res->data = err;
        exact_buf_free(&js);
    }
    return (uint64_t)(uintptr_t)res;
}

bool exact_bld_res_ok(uint64_t res_h) {
    exact_bld_res_ *r = (exact_bld_res_ *)(uintptr_t)res_h;
    return r ? r->ok : false;
}

uint32_t exact_bld_res_len(uint64_t res_h) {
    exact_bld_res_ *r = (exact_bld_res_ *)(uintptr_t)res_h;
    return r ? (uint32_t)r->data.len : 0u;
}

void exact_bld_res_copy(uint64_t res_h, uint8_t *dst, size_t n_dst) {
    exact_bld_res_ *r = (exact_bld_res_ *)(uintptr_t)res_h;
    if (r && r->data.data && n_dst > 0 && n_dst <= r->data.len) {
        memcpy(dst, r->data.data, n_dst);
    }
}

void exact_bld_res_free(uint64_t res_h) {
    exact_bld_res_ *r = (exact_bld_res_ *)(uintptr_t)res_h;
    if (!r) return;
    exact_buf_free(&r->data);
    free(r);
}

#include "exact_blood_services.h"

#endif
