/* C11 host bridge for Zig 0.15.2 compiled app code (`app.zig`) built on the single
 * `exact_app.h` / `exact_services.h` / `exact_net.h` interface (LLP 1279 step 6d).
 *
 * On freestanding wasm32, routes `exact_app.h` heap allocations through Zig's
 * `std.heap.wasm_allocator` so Zig and C share one linear heap cleanly. */
#if defined(__wasm__)
#define EXACT_WASM_EXTERNAL_ALLOC_ 1
#include <stddef.h>
#include <stdint.h>
extern void *exact_zig_wasm_alloc(size_t size, size_t align);
extern void exact_zig_wasm_free(void *ptr, size_t size);
void *exact_wasm_ext_alloc_(size_t size, size_t align) {
    return exact_zig_wasm_alloc(size, align);
}
void exact_wasm_ext_free_(void *ptr, size_t size) {
    exact_zig_wasm_free(ptr, size);
}
#endif

#include "exact_app.h"

typedef void *(*exact_zig_app_open_cb)(exact_runtime *rt);
typedef void (*exact_zig_app_close_cb)(void *app_ptr);
typedef bool (*exact_zig_dispatch_cb)(
    exact_runtime *rt, exact_call *call, const uint8_t *source, size_t source_len,
    const uint8_t *args, size_t args_len, const exact_view *views, size_t view_count);

typedef struct exact_zig_rt_state_ {
    exact_zig_app_open_cb app_open;
    exact_zig_app_close_cb app_close;
    exact_zig_dispatch_cb dispatch;
    void *app_ptr;
} exact_zig_rt_state_;

typedef struct exact_zig_hooks_init_ {
    exact_zig_app_open_cb app_open;
    exact_zig_app_close_cb app_close;
    exact_zig_dispatch_cb dispatch;
} exact_zig_hooks_init_;

#if defined(__wasm__)
static exact_zig_hooks_init_ exact_zig_pending_init_;
#elif defined(_WIN32)
static __declspec(thread) exact_zig_hooks_init_ exact_zig_pending_init_;
#else
static _Thread_local exact_zig_hooks_init_ exact_zig_pending_init_;
#endif

static char *exact_zig_cstr_(const uint8_t *data, size_t len) {
    char *s = (char *)malloc(len + 1u);
    if (!s) abort();
    if (len > 0u && data) memcpy(s, data, len);
    s[len] = '\0';
    return s;
}

static void exact_zig_hook_open_(void *raw_state, exact_runtime *rt) {
    exact_zig_rt_state_ *st = (exact_zig_rt_state_ *)raw_state;
    st->app_open = exact_zig_pending_init_.app_open;
    st->app_close = exact_zig_pending_init_.app_close;
    st->dispatch = exact_zig_pending_init_.dispatch;
    st->app_ptr = st->app_open ? st->app_open(rt) : NULL;
}

static void exact_zig_hook_close_(void *raw_state) {
    exact_zig_rt_state_ *st = (exact_zig_rt_state_ *)raw_state;
    if (st && st->app_close && st->app_ptr) {
        st->app_close(st->app_ptr);
        st->app_ptr = NULL;
    }
}

static bool exact_zig_hook_dispatch_(
    void *raw_state, exact_call *call, exact_str source, exact_val_r *args,
    const exact_view *views, size_t view_count
) {
    exact_zig_rt_state_ *st = (exact_zig_rt_state_ *)raw_state;
    if (!st || !st->dispatch) return false;
    const uint8_t *args_ptr = (args && args->len > args->pos) ? (args->data + args->pos) : NULL;
    size_t args_len = (args && args->len > args->pos) ? (args->len - args->pos) : 0u;
    return st->dispatch(
        call->rt, call, (const uint8_t *)source.data, source.len,
        args_ptr, args_len, views, view_count);
}

/* --- Runtime & lifecycle --- */
void *exact_zig_rt_open(
    const exact_host *host, exact_zig_app_open_cb app_open,
    exact_zig_app_close_cb app_close, exact_zig_dispatch_cb dispatch
) {
    exact_zig_pending_init_.app_open = app_open;
    exact_zig_pending_init_.app_close = app_close;
    exact_zig_pending_init_.dispatch = dispatch;
    exact_hooks_ hooks = {
        sizeof(exact_zig_rt_state_),
        exact_zig_hook_open_,
        exact_zig_hook_close_,
        exact_zig_hook_dispatch_,
        NULL,
    };
    return exact_rt_open_(host, hooks);
}

int32_t exact_zig_rt_turn(void *raw, const exact_batch *events, exact_batch *work) {
    return exact_rt_turn_(raw, events, work);
}

void exact_zig_rt_release(void *raw) { exact_rt_release_(raw); }
void exact_zig_rt_close(void *raw) { exact_rt_close_(raw); }
void exact_zig_drop_view(uint64_t handle) { exact_drop_view_impl_(handle); }

void *exact_zig_rt_app_ptr(exact_runtime *rt) {
    if (!rt || !rt->app) return NULL;
    return ((exact_zig_rt_state_ *)rt->app)->app_ptr;
}

bool exact_zig_rt_after_failure(exact_runtime *rt) { return rt ? exact_after_failure(rt) : false; }
void exact_zig_rt_reopen(exact_runtime *rt) { if (rt) exact_reopen(rt); }
void *exact_zig_arena_alloc(exact_runtime *rt, size_t size) { return exact_arena_alloc(rt, size); }
exact_runtime *exact_zig_call_rt(exact_call *call) { return call ? call->rt : NULL; }
uint64_t exact_zig_call_id(exact_call *call) { return call ? call->id : EXACT_SESSION; }
exact_call *exact_zig_call_by_id(exact_runtime *rt, uint64_t call_id) {
    return rt ? exact_call_by_id(rt, call_id) : NULL;
}

void exact_zig_call_on_drop(exact_call *call, exact_drop_cb cb, void *ctx) {
    if (call) exact_call_on_drop(call, cb, ctx);
}

void exact_zig_answer_encoded(exact_call *call, const uint8_t *data, size_t len) {
    if (call) exact_answer_encoded_(call, data, len);
}

void exact_zig_answer_table(exact_call *call, exact_table_ref_ ref) {
    if (call) exact_answer_table_(call, ref);
}

void exact_zig_fail(
    exact_call *call, const uint8_t *code, size_t code_len, const uint8_t *msg, size_t msg_len
) {
    if (!call) return;
    exact_str c = { (const char *)code, code_len };
    exact_str m = { (const char *)msg, msg_len };
    exact_fail_str(call, c, m);
}

/* --- Unified IBSL v1 table ref lifecycle --- */
exact_table_ref_ exact_zig_table_from_view(exact_runtime *rt, exact_view view) {
    return exact_table_ref_from_view_(rt, view);
}

/* A table whose bytes the caller writes before anyone else sees it. */
exact_table_ref_ exact_zig_table_alloc(size_t total, const exact_slab_header *header, uint8_t **bytes) {
    exact_slab_buf_ *buf = exact_slab_buf_alloc_(total);
    if (!buf) {
        exact_table_ref_ empty = { NULL, NULL };
        return empty;
    }
    buf->header = *header;
    *bytes = buf->bytes;
    return exact_table_ref_from_owned_(buf);
}

exact_table_ref_ exact_zig_table_from_direct(
    const exact_view *v, uint64_t schema_id, size_t stride, bool has_null_mask
) {
    exact_table_ref_ empty = { NULL, NULL };
    exact_slab_buf_ *buf = exact_slab_buf_from_direct_(v, schema_id, stride, has_null_mask);
    return buf ? exact_table_ref_from_owned_(buf) : empty;
}

bool exact_zig_table_into_direct_view(
    exact_table_ref_ *ref, uint64_t schema_id, size_t stride, bool has_null_mask, exact_view *out
) {
    return exact_table_ref_into_direct_view_(ref, schema_id, stride, has_null_mask, out);
}

bool exact_zig_bytes_into_direct_view(const uint8_t *data, size_t len, exact_view *out) {
    exact_bytes s = { data, len };
    return exact_bytes_into_direct_view_(s, out);
}

bool exact_zig_str_into_direct_view(const uint8_t *data, size_t len, exact_view *out) {
    exact_str s = { (const char *)data, len };
    return exact_str_into_direct_view_(s, out);
}

exact_table_ref_ exact_zig_table_retain(exact_table_ref_ ref) {
    return exact_table_ref_retain_(ref);
}

void exact_zig_table_release(exact_table_ref_ *ref) { exact_table_ref_release_(ref); }

exact_bytes exact_zig_table_bytes(exact_table_ref_ ref) { return exact_table_ref_bytes_(ref); }

/* --- HTTP (whole, streaming, upload, file download) --- */
void exact_zig_http_send(
    exact_runtime *rt, uint64_t call_id,
    const uint8_t *method, size_t method_len, const uint8_t *url, size_t url_len,
    const exact_header *hdrs, size_t hcount,
    const uint8_t *body, size_t body_len, bool has_body,
    bool has_timeout, uint64_t timeout_ms,
    exact_http_cb on_reply, exact_drop_cb on_drop, void *ctx
) {
    char *m = exact_zig_cstr_(method, method_len);
    char *u = exact_zig_cstr_(url, url_len);
    exact_http_req req = exact_http_request(m, u);
    for (size_t i = 0; i < hcount; i++) {
        exact_http_header_str(&req, hdrs[i].name, hdrs[i].value);
    }
    if (has_body) exact_http_body(&req, body, body_len);
    if (has_timeout) {
        if (timeout_ms == 0u) exact_http_no_timeout(&req);
        else exact_http_timeout_ms(&req, timeout_ms);
    }
    exact_http_send_impl_(rt, call_id, &req, on_reply, on_drop, ctx);
    exact_http_req_free(&req);
    free(m);
    free(u);
}

uint64_t exact_zig_http_open(
    exact_runtime *rt, uint64_t call_id,
    const uint8_t *method, size_t method_len, const uint8_t *url, size_t url_len,
    const exact_header *hdrs, size_t hcount,
    bool has_timeout, uint64_t timeout_ms,
    const exact_http_open_opts *opts, const exact_http_stream_cbs *cbs, void *ctx
) {
    char *m = exact_zig_cstr_(method, method_len);
    char *u = exact_zig_cstr_(url, url_len);
    exact_http_req req = exact_http_request(m, u);
    for (size_t i = 0; i < hcount; i++) {
        exact_http_header_str(&req, hdrs[i].name, hdrs[i].value);
    }
    if (has_timeout) {
        if (timeout_ms == 0u) exact_http_no_timeout(&req);
        else exact_http_timeout_ms(&req, timeout_ms);
    }
    uint64_t id = exact_http_open(rt, call_id, &req, opts, cbs, ctx);
    exact_http_req_free(&req);
    free(m);
    free(u);
    return id;
}

void exact_zig_http_read(exact_runtime *rt, uint64_t req_id) { exact_http_read(rt, req_id); }

void exact_zig_http_body_chunk(
    exact_runtime *rt, uint64_t req_id, const uint8_t *data, size_t len, bool has_data, bool eof
) {
    exact_http_body_chunk(rt, req_id, data, len, has_data, eof);
}

void exact_zig_http_cancel(exact_runtime *rt, uint64_t req_id) { exact_http_cancel(rt, req_id); }

/* --- Timers, clock, random --- */
uint64_t exact_zig_timer_set(
    exact_runtime *rt, uint64_t call_id, uint64_t delay_ms,
    exact_timer_cb on_fire, exact_drop_cb on_drop, void *ctx
) {
    return exact_timer_set_rt(rt, call_id, delay_ms, on_fire, on_drop, ctx);
}

void exact_zig_timer_clear(exact_runtime *rt, uint64_t tid) { exact_timer_clear(rt, tid); }
uint64_t exact_zig_now_ms(exact_runtime *rt) { return exact_now_ms(rt); }
uint64_t exact_zig_mono_ns(exact_runtime *rt) { return exact_mono_ns(rt); }

void exact_zig_random_bytes(exact_runtime *rt, uint8_t *out, size_t len) {
    exact_random_bytes(rt, out, len);
}

/* --- App life --- */
int32_t exact_zig_life_state(exact_runtime *rt) { return exact_life_state(rt); }

void exact_zig_life_on_event(
    exact_runtime *rt, exact_life_cb cb, exact_drop_cb on_drop, void *ctx
) {
    exact_life_on_event_with_drop(rt, cb, on_drop, ctx);
}

void exact_zig_life_begin_task(
    exact_call *call, const uint8_t *name, size_t name_len,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *ctx
) {
    char *s = exact_zig_cstr_(name, name_len);
    exact_life_begin_task(call, s, on_reply, on_drop, ctx);
    free(s);
}

void exact_zig_life_end_task(exact_runtime *rt, uint64_t tid) { exact_life_end_task(rt, tid); }

/* --- Secrets --- */
void exact_zig_secret_send(
    exact_call *call, int32_t action, const uint8_t *key, size_t key_len,
    const uint8_t *data, size_t data_len, bool has_data,
    bool has_opts, int32_t accessible, int32_t unlock,
    const uint8_t *prompt, size_t prompt_len,
    const uint8_t *access_group, size_t ag_len,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *ctx
) {
    static const uint8_t empty_byte = 0u;
    char *k = exact_zig_cstr_(key, key_len);
    exact_buf opts;
    exact_buf_init(&opts);
    if (has_opts) {
        char *pr = prompt_len > 0u ? exact_zig_cstr_(prompt, prompt_len) : NULL;
        char *ag = ag_len > 0u ? exact_zig_cstr_(access_group, ag_len) : NULL;
        exact_secret_opts_write(&opts, accessible, unlock, pr, ag);
        free(pr);
        free(ag);
    }
    const uint8_t *dp = has_data ? (data_len > 0u ? data : &empty_byte) : NULL;
    exact_secret_send(
        call, action, k, dp, has_data ? data_len : 0u,
        has_opts ? opts.data : NULL, has_opts ? opts.len : 0u,
        on_reply, on_drop, ctx);
    exact_buf_free(&opts);
    free(k);
}

/* --- Files --- */
void exact_zig_file_send_extra(
    exact_call *call, int32_t action, const uint8_t *arg, size_t arg_len,
    const uint8_t *data, size_t data_len, bool has_data,
    const uint8_t *extra, size_t extra_len,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *ctx
) {
    static const uint8_t empty_byte = 0u;
    char *a = exact_zig_cstr_(arg, arg_len);
    const uint8_t *dp = has_data ? (data_len > 0u ? data : &empty_byte) : NULL;
    exact_file_send(
        call, action, a, dp, has_data ? data_len : 0u,
        extra_len > 0u ? extra : NULL, extra_len, on_reply, on_drop, ctx);
    free(a);
}

void exact_zig_file_send(
    exact_call *call, int32_t action, const uint8_t *arg, size_t arg_len,
    const uint8_t *data, size_t data_len, bool has_data,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *ctx
) {
    exact_zig_file_send_extra(
        call, action, arg, arg_len, data, data_len, has_data, NULL, 0u, on_reply, on_drop, ctx);
}

void exact_zig_file_send_session_extra(
    exact_runtime *rt, int32_t action, const uint8_t *extra, size_t extra_len
) {
    if (!rt) return;
    exact_call sc;
    memset(&sc, 0, sizeof(sc));
    sc.rt = rt;
    sc.id = EXACT_SESSION;
    exact_file_send(&sc, action, "", NULL, 0u, extra_len > 0u ? extra : NULL, extra_len, NULL, NULL, NULL);
}

bool exact_zig_file_decode_dirs(const uint8_t *meta, size_t meta_len, exact_file_dirs_info *out) {
    exact_bytes b = { meta, meta_len };
    return exact_file_decode_dirs(b, out);
}

void exact_zig_file_on_change(
    exact_runtime *rt, exact_file_watch_cb cb, exact_drop_cb on_drop, void *ctx
) {
    exact_file_on_change_with_drop(rt, cb, on_drop, ctx);
}

/* --- Background --- */
void exact_zig_bg_send(
    exact_call *call, int32_t action, const uint8_t *id, size_t id_len,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *ctx
) {
    char *tid = exact_zig_cstr_(id, id_len);
    exact_bg_send(call, action, tid, NULL, 0u, on_reply, on_drop, ctx);
    free(tid);
}

void exact_zig_bg_register(
    exact_call *call, const uint8_t *id, size_t id_len,
    const uint8_t *kind, size_t kind_len, const uint8_t *handler, size_t handler_len,
    bool has_min_ms, double min_ms, bool requires_network, bool requires_charging,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *ctx
) {
    char *tid = exact_zig_cstr_(id, id_len);
    char *k = exact_zig_cstr_(kind, kind_len);
    char *h = exact_zig_cstr_(handler, handler_len);
    exact_bg_register(
        call, tid, k, h, has_min_ms, min_ms, requires_network, requires_charging,
        on_reply, on_drop, ctx);
    free(tid);
    free(k);
    free(h);
}

void exact_zig_bg_request(
    exact_call *call, const uint8_t *id, size_t id_len,
    bool has_min_ms, double min_ms, bool requires_network, bool requires_charging,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *ctx
) {
    char *tid = exact_zig_cstr_(id, id_len);
    exact_bg_request(
        call, tid, has_min_ms, min_ms, requires_network, requires_charging,
        on_reply, on_drop, ctx);
    free(tid);
}

bool exact_zig_bg_decode_availability(
    const uint8_t *meta, size_t meta_len, exact_bg_availability_info *out
) {
    exact_bytes b = { meta, meta_len };
    return exact_bg_decode_availability(b, out);
}

/* --- Background transfers --- */
uint64_t exact_zig_transfer_start(
    exact_call *call, bool is_upload,
    const uint8_t *id, size_t id_len, const uint8_t *method, size_t method_len,
    const uint8_t *url, size_t url_len, const exact_header *hdrs, size_t hcount,
    const uint8_t *path, size_t path_len, const uint8_t *notice_title, size_t notice_title_len,
    const uint8_t *notice_body, size_t notice_body_len,
    exact_transfer_cb on_reply, exact_drop_cb on_drop, void *ctx
) {
    char *tid = exact_zig_cstr_(id, id_len);
    char *m = exact_zig_cstr_(method, method_len);
    char *u = exact_zig_cstr_(url, url_len);
    char *p = exact_zig_cstr_(path, path_len);
    char *title = notice_title ? exact_zig_cstr_(notice_title, notice_title_len) : NULL;
    char *body = notice_body ? exact_zig_cstr_(notice_body, notice_body_len) : NULL;
    exact_transfer_opts opts = {
        .upload = is_upload,
        .id = tid,
        .method = m,
        .url = u,
        .headers = hdrs,
        .header_count = hcount,
        .file_path = p,
        .notice_title = title,
        .notice_body = body,
    };
    uint64_t req_id = exact_transfer_start(call, &opts, on_reply, on_drop, ctx);
    free(title);
    free(body);
    free(tid);
    free(m);
    free(u);
    free(p);
    return req_id;
}

uint64_t exact_zig_transfer_list(
    exact_call *call, exact_transfer_cb on_reply, exact_drop_cb on_drop, void *ctx
) {
    return exact_transfer_list(call, on_reply, on_drop, ctx);
}

uint64_t exact_zig_transfer_status(
    exact_call *call, const uint8_t *id, size_t id_len,
    exact_transfer_cb on_reply, exact_drop_cb on_drop, void *ctx
) {
    char *tid = exact_zig_cstr_(id, id_len);
    uint64_t r = exact_transfer_status(call, tid, on_reply, on_drop, ctx);
    free(tid);
    return r;
}

uint64_t exact_zig_transfer_cancel(
    exact_call *call, const uint8_t *id, size_t id_len,
    exact_transfer_cb on_reply, exact_drop_cb on_drop, void *ctx
) {
    char *tid = exact_zig_cstr_(id, id_len);
    uint64_t r = exact_transfer_cancel(call, tid, on_reply, on_drop, ctx);
    free(tid);
    return r;
}

uint64_t exact_zig_transfer_forget(
    exact_call *call, const uint8_t *id, size_t id_len,
    exact_transfer_cb on_reply, exact_drop_cb on_drop, void *ctx
) {
    char *tid = exact_zig_cstr_(id, id_len);
    uint64_t r = exact_transfer_forget_cb(call, tid, on_reply, on_drop, ctx);
    free(tid);
    return r;
}

uint64_t exact_zig_transfer_on_event(
    exact_runtime *rt, exact_transfer_event_cb cb, exact_drop_cb on_drop, void *ctx
) {
    return exact_transfer_on_event(rt, cb, on_drop, ctx);
}

void exact_zig_transfer_off_event(exact_runtime *rt, uint64_t sub_id) {
    exact_transfer_off_event(rt, sub_id);
}

bool exact_zig_transfer_decode_info(
    exact_runtime *rt, const uint8_t *data, size_t len, exact_transfer_info *out
) {
    exact_val_r r = { data, len, 0u };
    return exact_transfer_decode_info(rt, &r, out);
}

bool exact_zig_transfer_decode_opt_info(
    exact_runtime *rt, const uint8_t *data, size_t len, bool *found, exact_transfer_info *out
) {
    exact_bytes b = { data, len };
    return exact_transfer_decode_opt_info(rt, b, found, out);
}

bool exact_zig_transfer_list_has(
    exact_runtime *rt, const uint8_t *data, size_t len, const uint8_t *id, size_t id_len
) {
    exact_val_r r = { data, len, 0u };
    uint32_t n = 0u;
    if (!exact_val_r_list(&r, &n)) return false;
    for (uint32_t i = 0u; i < n; i++) {
        exact_transfer_info info;
        if (!exact_transfer_decode_info(rt, &r, &info)) return false;
        if (info.id.len == id_len && (id_len == 0u || memcmp(info.id.data, id, id_len) == 0)) {
            return true;
        }
    }
    return false;
}

/* --- WebSockets --- */
uint64_t exact_zig_ws_connect(
    exact_runtime *rt, uint64_t call_id, const uint8_t *url, size_t url_len,
    const exact_header *hdrs, size_t hcount,
    const exact_str *protos, size_t pcount,
    const exact_ws_cbs *cbs, void *ctx
) {
    char *u = exact_zig_cstr_(url, url_len);
    char **ps = pcount ? (char **)calloc(pcount, sizeof(char *)) : NULL;
    for (size_t i = 0; i < pcount; i++) {
        ps[i] = exact_zig_cstr_((const uint8_t *)protos[i].data, protos[i].len);
    }
    uint64_t sid = exact_ws_connect(
        rt, call_id, u, hdrs, hcount, (const char *const *)ps, pcount, cbs, ctx);
    for (size_t i = 0; i < pcount; i++) free(ps[i]);
    free(ps);
    free(u);
    return sid;
}

uint64_t exact_zig_ws_send(
    exact_runtime *rt, uint64_t sock_id, int32_t kind, const uint8_t *data, size_t len
) {
    return exact_ws_send(rt, sock_id, kind, data, len);
}

void exact_zig_ws_read(exact_runtime *rt, uint64_t sock_id, uint32_t credits) {
    exact_ws_read(rt, sock_id, credits);
}

void exact_zig_ws_close(
    exact_runtime *rt, uint64_t sock_id, uint16_t code, const uint8_t *reason, size_t reason_len
) {
    char *r = exact_zig_cstr_(reason, reason_len);
    exact_ws_close(rt, sock_id, code, r);
    free(r);
}

void exact_zig_ws_drop(exact_runtime *rt, uint64_t sock_id) { exact_ws_drop(rt, sock_id); }

exact_str exact_zig_net_error_kind_name(int32_t kind) {
    return exact_str_from_cstr(exact_net_error_kind_name((int)kind));
}

exact_str exact_zig_http_error_code(int32_t kind) {
    return exact_str_from_cstr(exact_http_error_code((int)kind));
}

exact_str exact_zig_ws_error_code(int32_t kind) {
    return exact_str_from_cstr(exact_ws_error_code((int)kind));
}

int32_t exact_zig_transfer_error_kind(const uint8_t *code, size_t code_len) {
    exact_str s = { (const char *)code, code_len };
    return (int32_t)exact_transfer_error_kind(s);
}

exact_str exact_zig_transfer_error_code(const uint8_t *code, size_t code_len) {
    exact_str s = { (const char *)code, code_len };
    return exact_str_from_cstr(exact_transfer_error_code(s));
}

/* --- Packages --- */
void exact_zig_package_call(
    exact_call *call, const uint8_t *pkg, size_t pkg_len, const uint8_t *op, size_t op_len,
    const uint8_t *args, size_t args_len, const exact_bytes *views, size_t vcount,
    exact_pkg_cb on_reply, exact_drop_cb on_drop, void *ctx
) {
    char *p = exact_zig_cstr_(pkg, pkg_len);
    char *o = exact_zig_cstr_(op, op_len);
    exact_package_call(call, p, o, args, args_len, views, vcount, on_reply, on_drop, ctx);
    free(p);
    free(o);
}

uint64_t exact_zig_package_subscribe(
    exact_call *call, const uint8_t *pkg, size_t pkg_len, const uint8_t *ev, size_t ev_len,
    const uint8_t *args, size_t args_len, const exact_bytes *views, size_t vcount,
    exact_pkg_event_cb on_event, exact_drop_cb on_drop, void *ctx
) {
    char *p = exact_zig_cstr_(pkg, pkg_len);
    char *e = exact_zig_cstr_(ev, ev_len);
    uint64_t sid = exact_package_subscribe(
        call, p, e, args, args_len, views, vcount, on_event, on_drop, ctx);
    free(p);
    free(e);
    return sid;
}

void exact_zig_package_unsubscribe(exact_runtime *rt, uint64_t sub_id) {
    exact_package_unsubscribe(rt, sub_id);
}

bool exact_zig_pkg_resolve_bytes(
    exact_runtime *rt, const uint8_t *text, size_t text_len,
    const exact_bytes *views, size_t vcount, exact_bytes *out
) {
    exact_str s = { (const char *)text, text_len };
    return exact_pkg_resolve_bytes(rt, s, views, vcount, out);
}

/* --- Platform main-thread handles --- */
void exact_zig_platform_main_thread(
    exact_call *call, exact_main_fn run, exact_main_drop_fn drop_ctx, void *ud,
    exact_svc_cb on_done, exact_drop_cb on_drop, void *done_ud
) {
    exact_platform_main_thread(call, run, drop_ctx, ud, on_done, on_drop, done_ud);
}

/* --- Streams to a screen --- */
void exact_zig_stream_open(exact_call *call, int32_t kind, uint32_t cap) {
    exact_stream_open(call, kind, cap);
}

void exact_zig_stream_on_demand(
    exact_call *call, exact_stream_demand_cb on_demand, exact_drop_cb on_drop, void *ctx
) {
    exact_stream_on_demand(call, on_demand, on_drop, ctx);
}

void exact_zig_stream_emit(exact_call *call, const uint8_t *data, size_t len) {
    exact_stream_emit(call, data, len);
}

void exact_zig_stream_emit_table(exact_call *call, exact_table_ref_ ref) {
    exact_stream_emit_table(call, ref);
}

void exact_zig_stream_emit_bytes(exact_call *call, const uint8_t *data, size_t len) {
    exact_stream_emit_bytes(call, data, len);
}

void exact_zig_stream_end(exact_call *call) { exact_stream_end(call); }

/* --- Resource waking / refresh --- */
void exact_zig_refresh(exact_runtime *rt, const uint8_t *name, size_t name_len) {
    char *s = exact_zig_cstr_(name, name_len);
    exact_refresh(rt, s);
    free(s);
}

void exact_zig_refresh_many(exact_runtime *rt, const exact_str *names, size_t count) {
    if (!rt) return;
    if (!names || count == 0u) { exact_refresh_all(rt); return; }
    char **arr = (char **)calloc(count, sizeof(char *));
    if (!arr) abort();
    for (size_t i = 0u; i < count; i++) {
        arr[i] = exact_zig_cstr_((const uint8_t *)names[i].data, names[i].len);
    }
    exact_refresh_many(rt, (const char *const *)arr, count);
    for (size_t i = 0u; i < count; i++) free(arr[i]);
    free(arr);
}

void exact_zig_refresh_all(exact_runtime *rt) { exact_refresh_all(rt); }

exact_refresher *exact_zig_refresher_new(exact_runtime *rt) { return exact_refresher_new(rt); }
exact_refresher *exact_zig_refresher_clone(exact_refresher *r) { return exact_refresher_clone(r); }
void exact_zig_refresher_free(exact_refresher *r) { exact_refresher_free(r); }

void exact_zig_refresher_refresh(exact_refresher *r, const uint8_t *name, size_t name_len) {
    if (!r) return;
    char *s = exact_zig_cstr_(name, name_len);
    exact_refresher_refresh(r, s);
    free(s);
}

void exact_zig_refresher_refresh_many(exact_refresher *r, const exact_str *names, size_t count) {
    if (!r) return;
    if (!names || count == 0u) { exact_refresher_refresh_all(r); return; }
    char **arr = (char **)calloc(count, sizeof(char *));
    if (!arr) abort();
    for (size_t i = 0u; i < count; i++) {
        arr[i] = exact_zig_cstr_((const uint8_t *)names[i].data, names[i].len);
    }
    exact_refresher_refresh_many(r, (const char *const *)arr, count);
    for (size_t i = 0u; i < count; i++) free(arr[i]);
    free(arr);
}

void exact_zig_refresher_refresh_all(exact_refresher *r) { exact_refresher_refresh_all(r); }
void exact_zig_refresher_wake(exact_refresher *r) { exact_refresher_wake(r); }

uint64_t exact_zig_on_wake(
    exact_runtime *rt, exact_wake_cb cb, exact_drop_cb on_drop, void *ctx
) {
    return exact_on_wake(rt, cb, on_drop, ctx);
}

void exact_zig_off_wake(exact_runtime *rt, uint64_t sub_id) { exact_off_wake(rt, sub_id); }

/* --- Shared meta helpers --- */
bool exact_zig_svc_meta_bool(const uint8_t *meta, size_t len) {
    exact_bytes b = { meta, len };
    return exact_svc_meta_bool(b);
}

bool exact_zig_svc_meta_is_none(const uint8_t *meta, size_t len) {
    exact_bytes b = { meta, len };
    return exact_svc_meta_is_none(b);
}

exact_str exact_zig_svc_meta_first_str(const uint8_t *meta, size_t len) {
    exact_bytes b = { meta, len };
    return exact_svc_meta_first_str(b);
}
