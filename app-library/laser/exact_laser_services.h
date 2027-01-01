/* C11 host services, packages, platform handles, streams, and refresh bridge for Laser S
 * (`app.lsr`) over `exact_services.h` and `exact_net.h` (LLP 1279 step 6d).
 * Included by `exact_laser_bridge.h`. */
#ifndef EXACT_LASER_SERVICES_H
#define EXACT_LASER_SERVICES_H

/* Optional dispatchers implemented in generated `exact_laser_bridge.c`. */
static void exact_lsr_dispatch_timer_(
    void *app_state, uint64_t call_h, uint64_t tid, uint64_t tag, uint64_t ctx);
static void exact_lsr_dispatch_life_(
    void *app_state, uint64_t rt_h, uint32_t kind, uint64_t task_id, uint64_t tag, uint64_t ctx);
static void exact_lsr_dispatch_service_(
    void *app_state, uint64_t call_h, uint64_t tag, uint64_t ctx,
    uint64_t rep_h, uint64_t task_id, uint64_t remaining_ms,
    bool ok, bool has_data, bool has_remaining_ms);
static void exact_lsr_dispatch_file_change_(
    void *app_state, uint64_t rt_h, uint64_t watch_id, uint32_t change_kind,
    const uint8_t *path, uint32_t n_path, uint64_t tag, uint64_t ctx);
static void exact_lsr_dispatch_http_stream_(
    void *app_state, uint64_t call_h, uint64_t req_id, uint32_t kind, uint32_t flags,
    uint64_t handle, uint64_t a, uint64_t b, uint64_t tag, uint64_t ctx);
static void exact_lsr_dispatch_transfer_(
    void *app_state, uint64_t call_h, uint64_t tag, uint64_t ctx,
    uint32_t kind, uint64_t handle, bool ok);
static void exact_lsr_dispatch_ws_(
    void *app_state, uint64_t rt_h, uint64_t sock_id, uint32_t kind, uint32_t code,
    uint64_t handle, uint64_t tag, uint64_t ctx);
static void exact_lsr_dispatch_package_(
    void *app_state, uint64_t rt_h, uint64_t call_h, uint64_t tag, uint64_t ctx,
    uint32_t ev_kind, uint64_t rep_h, bool ok);
static uint64_t exact_lsr_dispatch_on_main_(
    uint32_t platform_kind, uint64_t android_application, uint64_t android_activity,
    uint64_t java_vm, uint64_t class_loader, uint64_t ios_window_scene,
    uint64_t ios_window, uint64_t ios_view_controller, uint64_t macos_window,
    uint64_t windows_hwnd, uint64_t linux_gtk_window, uint64_t watch_app, uint64_t watch_device, uint64_t tag, uint64_t ctx);
static void exact_lsr_dispatch_platform_(
    void *app_state, uint64_t call_h, uint64_t tag, uint64_t ctx,
    uint64_t result, bool ok);
static void exact_lsr_dispatch_stream_demand_(
    void *app_state, uint64_t call_h, uint32_t credits, uint64_t tag, uint64_t ctx);
static void exact_lsr_dispatch_wake_(
    void *app_state, uint64_t rt_h, uint64_t tag, uint64_t ctx);

/* --- Runtime / call lookup & generic borrowed bytes view --- */
typedef struct exact_lsr_bytes_view_ {
    const uint8_t *data;
    size_t len;
} exact_lsr_bytes_view_;

typedef struct exact_lsr_headers_view_ {
    const exact_header *headers;
    size_t count;
} exact_lsr_headers_view_;

uint64_t exact_lsr_call_rt(uint64_t call_h) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    return call ? (uint64_t)(uintptr_t)exact_call_runtime(call) : 0u;
}

uint64_t exact_lsr_call_id(uint64_t call_h) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    return call ? exact_call_id(call) : EXACT_SESSION;
}

uint64_t exact_lsr_call_by_id(uint64_t rt_h, uint64_t call_id) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (!rt || call_id == EXACT_SESSION) return 0u;
    return (uint64_t)(uintptr_t)exact_call_by_id(rt, call_id);
}

uint32_t exact_lsr_bytes_len(uint64_t h) {
    const exact_lsr_bytes_view_ *v = (const exact_lsr_bytes_view_ *)(uintptr_t)h;
    return v ? (uint32_t)v->len : 0u;
}

void exact_lsr_bytes_copy(uint64_t h, uint8_t *dst, uint32_t n_dst) {
    const exact_lsr_bytes_view_ *v = (const exact_lsr_bytes_view_ *)(uintptr_t)h;
    if (v && v->data && n_dst > 0u && n_dst <= v->len) memcpy(dst, v->data, n_dst);
}

uint32_t exact_lsr_headers_find_len(uint64_t h, const uint8_t *name, uint32_t n_name) {
    const exact_lsr_headers_view_ *v = (const exact_lsr_headers_view_ *)(uintptr_t)h;
    if (!v || !v->headers) return 0u;
    char *k = exact_lsr_dup_cstr_(name, n_name);
    exact_str found = exact_headers_find(v->headers, v->count, k);
    free(k);
    return (uint32_t)found.len;
}

void exact_lsr_headers_find_copy(
    uint64_t h, const uint8_t *name, uint32_t n_name, uint8_t *dst, uint32_t n_dst
) {
    const exact_lsr_headers_view_ *v = (const exact_lsr_headers_view_ *)(uintptr_t)h;
    if (!v || !v->headers || n_dst == 0u) return;
    char *k = exact_lsr_dup_cstr_(name, n_name);
    exact_str found = exact_headers_find(v->headers, v->count, k);
    free(k);
    if (found.data && n_dst <= found.len) memcpy(dst, found.data, n_dst);
}

/* --- Timers, clock, random --- */
static void exact_lsr_on_timer_(exact_call *call, uint64_t tid, void *raw) {
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)raw;
    if (!cb) return;
    exact_runtime *rt = cb->rt;
    uint64_t tag = cb->tag, ctx = cb->ctx;
    free(cb);
    if (rt && rt->app) exact_lsr_dispatch_timer_(rt->app, (uint64_t)(uintptr_t)call, tid, tag, ctx);
}

uint64_t exact_lsr_timer_set(uint64_t call_h, uint64_t ms, uint64_t tag, uint64_t ctx) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return 0u;
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    return exact_timer_set(call, ms, exact_lsr_on_timer_, exact_lsr_drop_cb_, cb);
}

uint64_t exact_lsr_timer_set_session(uint64_t rt_h, uint64_t ms, uint64_t tag, uint64_t ctx) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (!rt) return 0u;
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = rt;
    cb->tag = tag;
    cb->ctx = ctx;
    return exact_timer_set_rt(rt, EXACT_SESSION, ms, exact_lsr_on_timer_, exact_lsr_drop_cb_, cb);
}

void exact_lsr_timer_clear(uint64_t rt_h, uint64_t tid) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (rt) exact_timer_clear(rt, tid);
}

double exact_lsr_now_ms(uint64_t rt_h) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    return rt ? (double)exact_now_ms(rt) : 0.0;
}

uint64_t exact_lsr_mono_ns(uint64_t rt_h) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    return rt ? exact_mono_ns(rt) : 0u;
}

void exact_lsr_random_bytes(uint64_t rt_h, uint8_t *dst, uint32_t n_dst) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (rt && dst && n_dst > 0u) exact_random_bytes(rt, dst, n_dst);
}

/* --- Shared service callback & meta accessors --- */
static void exact_lsr_on_svc_(exact_call *call, const exact_svc_reply *rep, void *raw) {
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)raw;
    if (!cb) return;
    exact_runtime *rt = cb->rt;
    uint64_t tag = cb->tag, ctx = cb->ctx;
    free(cb);
    if (!rt || !rt->app) return;
    exact_lsr_dispatch_service_(
        rt->app, (uint64_t)(uintptr_t)call, tag, ctx,
        (uint64_t)(uintptr_t)rep,
        rep ? rep->task_id : 0u,
        rep ? (uint64_t)rep->remaining_ms : 0u,
        rep ? rep->ok : false,
        rep ? rep->has_data : false,
        rep ? rep->has_remaining_ms : false);
}

uint32_t exact_lsr_svc_data_len(uint64_t h) {
    const exact_svc_reply *r = (const exact_svc_reply *)(uintptr_t)h;
    return (r && r->has_data) ? (uint32_t)r->data.length : 0u;
}
void exact_lsr_svc_data_copy(uint64_t h, uint8_t *dst, uint32_t n_dst) {
    const exact_svc_reply *r = (const exact_svc_reply *)(uintptr_t)h;
    if (r && r->has_data && r->data.data && n_dst > 0u && n_dst <= r->data.length) {
        memcpy(dst, r->data.data, n_dst);
    }
}
uint32_t exact_lsr_svc_meta_len(uint64_t h) {
    const exact_svc_reply *r = (const exact_svc_reply *)(uintptr_t)h;
    return r ? (uint32_t)r->meta.length : 0u;
}
void exact_lsr_svc_meta_copy(uint64_t h, uint8_t *dst, uint32_t n_dst) {
    const exact_svc_reply *r = (const exact_svc_reply *)(uintptr_t)h;
    if (r && r->meta.data && n_dst > 0u && n_dst <= r->meta.length) {
        memcpy(dst, r->meta.data, n_dst);
    }
}
bool exact_lsr_svc_meta_bool(uint64_t h) {
    const exact_svc_reply *r = (const exact_svc_reply *)(uintptr_t)h;
    return r ? exact_svc_meta_bool(r->meta) : false;
}
bool exact_lsr_svc_meta_is_none(uint64_t h) {
    const exact_svc_reply *r = (const exact_svc_reply *)(uintptr_t)h;
    return r ? exact_svc_meta_is_none(r->meta) : true;
}
uint32_t exact_lsr_svc_meta_first_str_len(uint64_t h) {
    const exact_svc_reply *r = (const exact_svc_reply *)(uintptr_t)h;
    return r ? (uint32_t)exact_svc_meta_first_str(r->meta).len : 0u;
}
void exact_lsr_svc_meta_first_str_copy(uint64_t h, uint8_t *dst, uint32_t n_dst) {
    const exact_svc_reply *r = (const exact_svc_reply *)(uintptr_t)h;
    if (!r || n_dst == 0u) return;
    exact_str s = exact_svc_meta_first_str(r->meta);
    if (s.data && n_dst <= s.len) memcpy(dst, s.data, n_dst);
}
uint32_t exact_lsr_svc_code_len(uint64_t h) {
    const exact_svc_reply *r = (const exact_svc_reply *)(uintptr_t)h;
    return r ? (uint32_t)r->code.len : 0u;
}
void exact_lsr_svc_code_copy(uint64_t h, uint8_t *dst, uint32_t n_dst) {
    const exact_svc_reply *r = (const exact_svc_reply *)(uintptr_t)h;
    if (r && r->code.data && n_dst > 0u && n_dst <= r->code.len) memcpy(dst, r->code.data, n_dst);
}
uint32_t exact_lsr_svc_msg_len(uint64_t h) {
    const exact_svc_reply *r = (const exact_svc_reply *)(uintptr_t)h;
    return r ? (uint32_t)r->message.len : 0u;
}
void exact_lsr_svc_msg_copy(uint64_t h, uint8_t *dst, uint32_t n_dst) {
    const exact_svc_reply *r = (const exact_svc_reply *)(uintptr_t)h;
    if (r && r->message.data && n_dst > 0u && n_dst <= r->message.len) {
        memcpy(dst, r->message.data, n_dst);
    }
}

/* --- Life --- */
uint32_t exact_lsr_life_state(uint64_t rt_h) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    return rt ? (uint32_t)exact_life_state(rt) : (uint32_t)EXACT_LIFE_FOREGROUND;
}
static void exact_lsr_on_life_(exact_runtime *rt, int kind, uint64_t task_id, void *raw) {
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)raw;
    if (!cb || !rt || !rt->app) return;
    exact_lsr_dispatch_life_(rt->app, (uint64_t)(uintptr_t)rt, (uint32_t)kind, task_id, cb->tag, cb->ctx);
}
void exact_lsr_life_on_event(uint64_t rt_h, uint64_t tag, uint64_t ctx) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (!rt) return;
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = rt;
    cb->tag = tag;
    cb->ctx = ctx;
    exact_life_on_event_with_drop(rt, exact_lsr_on_life_, exact_lsr_drop_cb_, cb);
}
void exact_lsr_life_begin_task(
    uint64_t call_h, const uint8_t *name, uint32_t n_name, uint64_t tag, uint64_t ctx
) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return;
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    char *nm = exact_lsr_dup_cstr_(name, n_name);
    exact_life_begin_task(call, nm, exact_lsr_on_svc_, exact_lsr_drop_cb_, cb);
    free(nm);
}
void exact_lsr_life_end_task(uint64_t rt_h, uint64_t task_id) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (rt) exact_life_end_task(rt, task_id);
}

/* --- Secrets --- */
void exact_lsr_secret_send(
    uint64_t call_h, uint32_t action, const uint8_t *key, uint32_t n_key,
    const uint8_t *data, uint32_t n_data, bool has_data, uint64_t tag, uint64_t ctx
) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return;
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    char *k = exact_lsr_dup_cstr_(key, n_key);
    exact_secret_send(
        call, (int)action, k,
        has_data ? data : NULL, has_data ? n_data : 0u,
        NULL, 0u, exact_lsr_on_svc_, exact_lsr_drop_cb_, cb);
    free(k);
}

void exact_lsr_secret_send_opts(
    uint64_t call_h, uint32_t action, const uint8_t *key, uint32_t n_key,
    const uint8_t *data, uint32_t n_data, bool has_data,
    uint32_t accessible, uint32_t unlock,
    const uint8_t *prompt, uint32_t n_prompt,
    const uint8_t *access_group, uint32_t n_ag,
    uint64_t tag, uint64_t ctx
) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return;
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    char *k = exact_lsr_dup_cstr_(key, n_key);
    char *pr = n_prompt > 0u ? exact_lsr_dup_cstr_(prompt, n_prompt) : NULL;
    char *ag = n_ag > 0u ? exact_lsr_dup_cstr_(access_group, n_ag) : NULL;
    exact_buf opts;
    exact_buf_init(&opts);
    exact_secret_opts_write(&opts, (int)accessible, (int)unlock, pr, ag);
    exact_secret_send(
        call, (int)action, k,
        has_data ? data : NULL, has_data ? n_data : 0u,
        opts.data, opts.len, exact_lsr_on_svc_, exact_lsr_drop_cb_, cb);
    exact_buf_free(&opts);
    free(ag);
    free(pr);
    free(k);
}

/* --- Files (dirs, assets, private, watchers, picked files/folders) --- */
void exact_lsr_file_send(
    uint64_t call_h, uint32_t action, const uint8_t *path, uint32_t n_path,
    const uint8_t *data, uint32_t n_data, bool has_data, uint64_t tag, uint64_t ctx
) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return;
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    char *p = exact_lsr_dup_cstr_(path, n_path);
    exact_file_send(
        call, (int)action, p,
        has_data ? data : NULL, has_data ? n_data : 0u,
        NULL, 0u, exact_lsr_on_svc_, exact_lsr_drop_cb_, cb);
    free(p);
}

static void exact_lsr_on_file_change_(
    exact_runtime *rt, uint64_t watch_id, int change_kind, exact_str path, void *raw
) {
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)raw;
    if (!cb || !rt || !rt->app) return;
    exact_lsr_dispatch_file_change_(
        rt->app, (uint64_t)(uintptr_t)rt, watch_id, (uint32_t)change_kind,
        (const uint8_t *)path.data, (uint32_t)path.len, cb->tag, cb->ctx);
}

void exact_lsr_file_on_change(uint64_t rt_h, uint64_t tag, uint64_t ctx) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (!rt) return;
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = rt;
    cb->tag = tag;
    cb->ctx = ctx;
    exact_file_on_change_with_drop(rt, exact_lsr_on_file_change_, exact_lsr_drop_cb_, cb);
}

void exact_lsr_file_watch_start(
    uint64_t call_h, const uint8_t *path, uint32_t n_path, bool recursive, uint64_t tag, uint64_t ctx
) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return;
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    char *p = exact_lsr_dup_cstr_(path, n_path);
    exact_buf extra;
    exact_buf_init(&extra);
    exact_val_w_bool(&extra, recursive);
    exact_file_send(
        call, EXACT_FILE_WATCH_START, p, NULL, 0u, extra.data, extra.len,
        exact_lsr_on_svc_, exact_lsr_drop_cb_, cb);
    exact_buf_free(&extra);
    free(p);
}

uint64_t exact_lsr_file_watch_id(uint64_t rep_h) {
    const exact_svc_reply *r = (const exact_svc_reply *)(uintptr_t)rep_h;
    if (!r || !r->ok) return 0u;
    exact_val_r vr = { r->meta.data, r->meta.length, 0u };
    double wid = 0.0;
    return (exact_val_r_f64(&vr, &wid) && wid > 0.0) ? (uint64_t)wid : 0u;
}

void exact_lsr_file_watch_stop(uint64_t rt_h, uint64_t watch_id) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (!rt || watch_id == 0u) return;
    exact_call sc;
    memset(&sc, 0, sizeof(sc));
    sc.rt = rt;
    sc.id = EXACT_SESSION;
    exact_buf extra;
    exact_buf_init(&extra);
    exact_val_w_f64(&extra, (double)watch_id);
    exact_file_send(&sc, EXACT_FILE_WATCH_STOP, "", NULL, 0u, extra.data, extra.len, NULL, NULL, NULL);
    exact_buf_free(&extra);
}

void exact_lsr_file_pick(
    uint64_t call_h, bool directory, bool multiple, bool writable,
    const uint8_t *types_csv, uint32_t n_csv, uint64_t tag, uint64_t ctx
) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return;
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    exact_buf extra;
    exact_buf_init(&extra);
    exact_val_w_list(&extra, 4u);
    exact_val_w_bool(&extra, directory);
    exact_val_w_bool(&extra, multiple);
    uint32_t tc = 0u;
    if (n_csv > 0u && types_csv) {
        tc = 1u;
        for (uint32_t i = 0u; i < n_csv; i++) if (types_csv[i] == ',') tc++;
    }
    exact_val_w_list(&extra, tc);
    if (tc > 0u) {
        uint32_t start = 0u;
        for (uint32_t i = 0u; i <= n_csv; i++) {
            if (i == n_csv || types_csv[i] == ',') {
                exact_str item = { (const char *)(types_csv + start), (size_t)(i - start) };
                exact_val_w_str(&extra, item);
                start = i + 1u;
            }
        }
    }
    exact_val_w_bool(&extra, writable);
    exact_file_send(
        call, EXACT_FILE_PICK, "", NULL, 0u, extra.data, extra.len,
        exact_lsr_on_svc_, exact_lsr_drop_cb_, cb);
    exact_buf_free(&extra);
}

static bool exact_lsr_pick_item_(
    const exact_svc_reply *r, uint32_t idx, exact_str *tok, exact_str *name,
    bool *is_dir, exact_str *path
) {
    if (!r || !r->ok) return false;
    exact_val_r vr = { r->meta.data, r->meta.length, 0u };
    uint32_t n = 0u;
    if (!exact_val_r_list(&vr, &n) || idx >= n) return false;
    for (uint32_t i = 0u; i <= idx; i++) {
        uint32_t fc = 0u;
        bool has_p = false;
        exact_str t = { "", 0u }, nm = { "", 0u }, p = { "", 0u };
        bool d = false;
        if (!exact_val_r_list(&vr, &fc) || fc != 4u || !exact_val_r_str(&vr, &t)
            || !exact_val_r_str(&vr, &nm) || !exact_val_r_bool(&vr, &d)
            || !exact_val_r_opt_tag(&vr, &has_p)) return false;
        if (has_p && !exact_val_r_str(&vr, &p)) return false;
        if (i == idx) {
            if (tok) *tok = t;
            if (name) *name = nm;
            if (is_dir) *is_dir = d;
            if (path) *path = p;
            return true;
        }
    }
    return false;
}

uint32_t exact_lsr_file_pick_count(uint64_t rep_h) {
    const exact_svc_reply *r = (const exact_svc_reply *)(uintptr_t)rep_h;
    if (!r || !r->ok) return 0u;
    exact_val_r vr = { r->meta.data, r->meta.length, 0u };
    uint32_t n = 0u;
    return exact_val_r_list(&vr, &n) ? n : 0u;
}

uint32_t exact_lsr_file_pick_field_len(uint64_t rep_h, uint32_t idx, uint32_t field) {
    exact_str tok, name, path;
    bool is_dir = false;
    if (!exact_lsr_pick_item_((const exact_svc_reply *)(uintptr_t)rep_h, idx, &tok, &name, &is_dir, &path)) {
        return 0u;
    }
    if (field == 0u) return (uint32_t)tok.len;
    if (field == 1u) return (uint32_t)name.len;
    return (uint32_t)path.len;
}

void exact_lsr_file_pick_field_copy(
    uint64_t rep_h, uint32_t idx, uint32_t field, uint8_t *dst, uint32_t n
) {
    exact_str tok, name, path;
    bool is_dir = false;
    if (n == 0u || !exact_lsr_pick_item_((const exact_svc_reply *)(uintptr_t)rep_h, idx, &tok, &name, &is_dir, &path)) {
        return;
    }
    exact_str s = field == 0u ? tok : (field == 1u ? name : path);
    if (s.data && n <= s.len) memcpy(dst, s.data, n);
}

bool exact_lsr_file_pick_is_dir(uint64_t rep_h, uint32_t idx) {
    bool is_dir = false;
    return exact_lsr_pick_item_((const exact_svc_reply *)(uintptr_t)rep_h, idx, NULL, NULL, &is_dir, NULL) && is_dir;
}

void exact_lsr_file_open_picked(
    uint64_t call_h, const uint8_t *tok, uint32_t n_tok, bool writable, uint64_t tag, uint64_t ctx
) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return;
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    char *t = exact_lsr_dup_cstr_(tok, n_tok);
    exact_buf extra;
    exact_buf_init(&extra);
    exact_val_w_bool(&extra, writable);
    exact_file_send(
        call, EXACT_FILE_OPEN_PICKED, t, NULL, 0u, extra.data, extra.len,
        exact_lsr_on_svc_, exact_lsr_drop_cb_, cb);
    exact_buf_free(&extra);
    free(t);
}

static bool exact_lsr_open_picked_dec_(
    const exact_svc_reply *r, uint64_t *lease, exact_str *path, bool *has_fd, int32_t *fd
) {
    if (!r || !r->ok) return false;
    exact_val_r vr = { r->meta.data, r->meta.length, 0u };
    uint32_t fc = 0u;
    double lf = 0.0, fdf = 0.0;
    bool hp = false, hf = false;
    exact_str ps = { "", 0u };
    if (!exact_val_r_list(&vr, &fc) || fc != 3u || !exact_val_r_f64(&vr, &lf)
        || !exact_val_r_opt_tag(&vr, &hp)) return false;
    if (hp && !exact_val_r_str(&vr, &ps)) return false;
    if (!exact_val_r_opt_tag(&vr, &hf)) return false;
    if (hf && !exact_val_r_f64(&vr, &fdf)) return false;
    if (lease) *lease = lf > 0.0 ? (uint64_t)lf : 0u;
    if (path) *path = ps;
    if (has_fd) *has_fd = hf;
    if (fd) *fd = hf ? (int32_t)fdf : -1;
    return true;
}

uint64_t exact_lsr_file_picked_lease_id(uint64_t rep_h) {
    uint64_t l = 0u;
    return exact_lsr_open_picked_dec_((const exact_svc_reply *)(uintptr_t)rep_h, &l, NULL, NULL, NULL) ? l : 0u;
}
uint32_t exact_lsr_file_picked_path_len(uint64_t rep_h) {
    exact_str p = { "", 0u };
    return exact_lsr_open_picked_dec_((const exact_svc_reply *)(uintptr_t)rep_h, NULL, &p, NULL, NULL) ? (uint32_t)p.len : 0u;
}
void exact_lsr_file_picked_path_copy(uint64_t rep_h, uint8_t *dst, uint32_t n) {
    exact_str p = { "", 0u };
    if (n > 0u && exact_lsr_open_picked_dec_((const exact_svc_reply *)(uintptr_t)rep_h, NULL, &p, NULL, NULL)
        && p.data && n <= p.len) {
        memcpy(dst, p.data, n);
    }
}
bool exact_lsr_file_picked_has_fd(uint64_t rep_h) {
    bool hf = false;
    return exact_lsr_open_picked_dec_((const exact_svc_reply *)(uintptr_t)rep_h, NULL, NULL, &hf, NULL) && hf;
}
int32_t exact_lsr_file_picked_fd(uint64_t rep_h) {
    int32_t fd = -1;
    return exact_lsr_open_picked_dec_((const exact_svc_reply *)(uintptr_t)rep_h, NULL, NULL, NULL, &fd) ? fd : -1;
}
void exact_lsr_file_close_picked(uint64_t rt_h, uint64_t lease_id) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (!rt || lease_id == 0u) return;
    exact_call sc;
    memset(&sc, 0, sizeof(sc));
    sc.rt = rt;
    sc.id = EXACT_SESSION;
    exact_buf extra;
    exact_buf_init(&extra);
    exact_val_w_f64(&extra, (double)lease_id);
    exact_file_send(&sc, EXACT_FILE_CLOSE_PICKED, "", NULL, 0u, extra.data, extra.len, NULL, NULL, NULL);
    exact_buf_free(&extra);
}

uint32_t exact_lsr_file_dirs_len(uint64_t rep_h, uint32_t field) {
    const exact_svc_reply *r = (const exact_svc_reply *)(uintptr_t)rep_h;
    exact_file_dirs_info info;
    if (!r || !exact_file_decode_dirs(r->meta, &info)) return 0u;
    switch (field) {
        case 0: return (uint32_t)info.data.len;
        case 1: return (uint32_t)info.caches.len;
        case 2: return (uint32_t)info.temp.len;
        case 3: return info.has_shared ? (uint32_t)info.shared.len : 0u;
        case 4: return info.has_assets ? (uint32_t)info.assets.len : 0u;
        default: return 0u;
    }
}
void exact_lsr_file_dirs_copy(uint64_t rep_h, uint32_t field, uint8_t *dst, uint32_t n_dst) {
    const exact_svc_reply *r = (const exact_svc_reply *)(uintptr_t)rep_h;
    exact_file_dirs_info info;
    if (!r || n_dst == 0u || !exact_file_decode_dirs(r->meta, &info)) return;
    exact_str s = { NULL, 0u };
    switch (field) {
        case 0: s = info.data; break;
        case 1: s = info.caches; break;
        case 2: s = info.temp; break;
        case 3: if (info.has_shared) s = info.shared; break;
        case 4: if (info.has_assets) s = info.assets; break;
        default: break;
    }
    if (s.data && n_dst <= s.len) memcpy(dst, s.data, n_dst);
}

/* --- Background work --- */
void exact_lsr_bg_send(
    uint64_t call_h, uint32_t action, const uint8_t *id, uint32_t n_id, uint64_t tag, uint64_t ctx
) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return;
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    char *s = exact_lsr_dup_cstr_(id, n_id);
    exact_bg_send(call, (int)action, s, NULL, 0u, exact_lsr_on_svc_, exact_lsr_drop_cb_, cb);
    free(s);
}

void exact_lsr_bg_register(
    uint64_t call_h, const uint8_t *id, uint32_t n_id,
    const uint8_t *kind, uint32_t n_kind, const uint8_t *handler, uint32_t n_handler,
    bool has_earliest, double earliest_ms, bool requires_network, bool requires_charging,
    uint64_t tag, uint64_t ctx
) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return;
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    char *i = exact_lsr_dup_cstr_(id, n_id);
    char *k = exact_lsr_dup_cstr_(kind, n_kind);
    char *h = exact_lsr_dup_cstr_(handler, n_handler);
    exact_bg_register(
        call, i, k, h, has_earliest, earliest_ms, requires_network, requires_charging,
        exact_lsr_on_svc_, exact_lsr_drop_cb_, cb);
    free(h);
    free(k);
    free(i);
}

void exact_lsr_bg_request(
    uint64_t call_h, const uint8_t *id, uint32_t n_id,
    bool has_earliest, double earliest_ms, bool requires_network, bool requires_charging,
    uint64_t tag, uint64_t ctx
) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return;
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    char *i = exact_lsr_dup_cstr_(id, n_id);
    exact_bg_request(
        call, i, has_earliest, earliest_ms, requires_network, requires_charging,
        exact_lsr_on_svc_, exact_lsr_drop_cb_, cb);
    free(i);
}

uint32_t exact_lsr_bg_avail_len(uint64_t rep_h, uint32_t field) {
    const exact_svc_reply *r = (const exact_svc_reply *)(uintptr_t)rep_h;
    exact_bg_availability_info info;
    if (!r || !exact_bg_decode_availability(r->meta, &info)) return 0u;
    exact_str s = field == 0u ? info.lifetime : info.reason;
    return (uint32_t)s.len;
}
void exact_lsr_bg_avail_copy(uint64_t rep_h, uint32_t field, uint8_t *dst, uint32_t n_dst) {
    const exact_svc_reply *r = (const exact_svc_reply *)(uintptr_t)rep_h;
    exact_bg_availability_info info;
    if (!r || n_dst == 0u || !exact_bg_decode_availability(r->meta, &info)) return;
    exact_str s = field == 0u ? info.lifetime : info.reason;
    if (s.data && n_dst <= s.len) memcpy(dst, s.data, n_dst);
}

/* --- Packages --- */
static void exact_lsr_on_pkg_reply_(exact_call *call, const exact_pkg_reply *rep, void *raw) {
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)raw;
    if (!cb) return;
    exact_runtime *rt = cb->rt;
    uint64_t tag = cb->tag, ctx = cb->ctx;
    free(cb);
    if (!rt || !rt->app) return;
    exact_lsr_dispatch_package_(
        rt->app, (uint64_t)(uintptr_t)rt, (uint64_t)(uintptr_t)call, tag, ctx, 0u,
        (uint64_t)(uintptr_t)rep, rep ? rep->ok : false);
}

static void exact_lsr_on_pkg_event_(
    exact_call *call, int ev_kind, const exact_pkg_reply *rep, void *raw
) {
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)raw;
    if (!cb) return;
    exact_runtime *rt = cb->rt;
    uint64_t tag = cb->tag, ctx = cb->ctx;
    if (ev_kind != EXACT_PKG_EVENT_ITEM) free(cb);
    if (!rt || !rt->app) return;
    exact_lsr_dispatch_package_(
        rt->app, (uint64_t)(uintptr_t)rt, (uint64_t)(uintptr_t)call, tag, ctx, (uint32_t)ev_kind,
        (uint64_t)(uintptr_t)rep, rep ? rep->ok : false);
}

void exact_lsr_pkg_call(
    uint64_t call_h, const uint8_t *pkg, uint32_t n_pkg, const uint8_t *op, uint32_t n_op,
    const uint8_t *args, uint32_t n_args, const uint8_t *view, uint32_t n_view, bool has_view,
    uint64_t tag, uint64_t ctx
) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return;
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    char *p = exact_lsr_dup_cstr_(pkg, n_pkg);
    char *o = exact_lsr_dup_cstr_(op, n_op);
    exact_bytes bv = { view, n_view };
    exact_package_call(
        call, p, o, args, n_args, has_view ? &bv : NULL, has_view ? 1u : 0u,
        exact_lsr_on_pkg_reply_, exact_lsr_drop_cb_, cb);
    free(o);
    free(p);
}

uint64_t exact_lsr_pkg_subscribe(
    uint64_t call_h, const uint8_t *pkg, uint32_t n_pkg, const uint8_t *ev, uint32_t n_ev,
    const uint8_t *args, uint32_t n_args, const uint8_t *view, uint32_t n_view, bool has_view,
    uint64_t tag, uint64_t ctx
) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return 0u;
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    char *p = exact_lsr_dup_cstr_(pkg, n_pkg);
    char *e = exact_lsr_dup_cstr_(ev, n_ev);
    exact_bytes bv = { view, n_view };
    uint64_t sid = exact_package_subscribe(
        call, p, e, args, n_args, has_view ? &bv : NULL, has_view ? 1u : 0u,
        exact_lsr_on_pkg_event_, exact_lsr_drop_cb_, cb);
    free(e);
    free(p);
    return sid;
}

void exact_lsr_pkg_unsubscribe(uint64_t rt_h, uint64_t sub_id) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (rt) exact_package_unsubscribe(rt, sub_id);
}
uint32_t exact_lsr_pkg_value_len(uint64_t h) {
    const exact_pkg_reply *r = (const exact_pkg_reply *)(uintptr_t)h;
    return r ? (uint32_t)r->value.length : 0u;
}
void exact_lsr_pkg_value_copy(uint64_t h, uint8_t *dst, uint32_t n) {
    const exact_pkg_reply *r = (const exact_pkg_reply *)(uintptr_t)h;
    if (r && r->value.data && n > 0u && n <= r->value.length) memcpy(dst, r->value.data, n);
}
uint32_t exact_lsr_pkg_code_len(uint64_t h) {
    const exact_pkg_reply *r = (const exact_pkg_reply *)(uintptr_t)h;
    return r ? (uint32_t)r->code.len : 0u;
}
void exact_lsr_pkg_code_copy(uint64_t h, uint8_t *dst, uint32_t n) {
    const exact_pkg_reply *r = (const exact_pkg_reply *)(uintptr_t)h;
    if (r && r->code.data && n > 0u && n <= r->code.len) memcpy(dst, r->code.data, n);
}
uint32_t exact_lsr_pkg_msg_len(uint64_t h) {
    const exact_pkg_reply *r = (const exact_pkg_reply *)(uintptr_t)h;
    return r ? (uint32_t)r->message.len : 0u;
}
void exact_lsr_pkg_msg_copy(uint64_t h, uint8_t *dst, uint32_t n) {
    const exact_pkg_reply *r = (const exact_pkg_reply *)(uintptr_t)h;
    if (r && r->message.data && n > 0u && n <= r->message.len) memcpy(dst, r->message.data, n);
}
uint32_t exact_lsr_pkg_resolve_bytes_len(
    uint64_t rt_h, uint64_t rep_h, const uint8_t *text, uint32_t n_text
) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    const exact_pkg_reply *r = (const exact_pkg_reply *)(uintptr_t)rep_h;
    exact_bytes out = { NULL, 0u };
    exact_str s = { (const char *)text, n_text };
    if (!rt || !r || !exact_pkg_resolve_bytes(rt, s, r->views, r->view_count, &out)) return 0u;
    return (uint32_t)out.length;
}
void exact_lsr_pkg_resolve_bytes_copy(
    uint64_t rt_h, uint64_t rep_h, const uint8_t *text, uint32_t n_text, uint8_t *dst, uint32_t n
) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    const exact_pkg_reply *r = (const exact_pkg_reply *)(uintptr_t)rep_h;
    exact_bytes out = { NULL, 0u };
    exact_str s = { (const char *)text, n_text };
    if (!rt || !r || n == 0u || !exact_pkg_resolve_bytes(rt, s, r->views, r->view_count, &out)) return;
    if (out.data && n <= out.length) memcpy(dst, out.data, n);
}

/* --- Platform main thread (`on_main` stateless hook -> `on_platform` result on turn thread) --- */
typedef struct exact_lsr_main_ctx_ {
    volatile int64_t refs;
    volatile int32_t cancelled;
    exact_runtime *rt;
    uint64_t tag;
    uint64_t ctx;
    uint64_t result;
    bool stopped; /* `on_main` stopped, so there is no result */
} exact_lsr_main_ctx_;

static void exact_lsr_main_enter_(exact_lsr_main_ctx_ *m, const exact_platform_handles *handles) {
    m->result = exact_lsr_dispatch_on_main_(
        handles->platform_kind,
        (uint64_t)(uintptr_t)handles->android_application,
        (uint64_t)(uintptr_t)handles->android_activity,
        (uint64_t)(uintptr_t)handles->java_vm,
        (uint64_t)(uintptr_t)handles->class_loader,
        (uint64_t)(uintptr_t)handles->ios_window_scene,
        (uint64_t)(uintptr_t)handles->ios_window,
        (uint64_t)(uintptr_t)handles->ios_view_controller,
        (uint64_t)(uintptr_t)handles->macos_window,
        (uint64_t)(uintptr_t)handles->windows_hwnd,
        (uint64_t)(uintptr_t)handles->linux_gtk_window,
        (uint64_t)(uintptr_t)handles->watchos_application,
        (uint64_t)(uintptr_t)handles->watchos_device,
        m->tag, m->ctx);
}

static void exact_lsr_main_release_(exact_lsr_main_ctx_ *m) {
    if (m && exact_ref_dec_(&m->refs) == 0) free(m);
}
static void exact_lsr_main_run_(void *ud, const exact_platform_handles *handles) {
    exact_lsr_main_ctx_ *m = (exact_lsr_main_ctx_ *)ud;
    if (m && handles && exact_flag_get_(&m->cancelled) == 0) {
#ifndef __wasm__
        EXACT_LSR_JMPBUF_ jb;
        EXACT_LSR_JMPBUF_ *prev = exact_lsr_jmp_;
        bool was_trapped = exact_lsr_trapped_;
        exact_lsr_jmp_ = &jb;
        if (EXACT_LSR_SETJMP_(jb) != 0) m->stopped = true;
        else exact_lsr_main_enter_(m, handles);
        exact_lsr_jmp_ = prev;
        exact_lsr_trapped_ = was_trapped;
#else
        exact_lsr_main_enter_(m, handles);
#endif
    }
    exact_lsr_main_release_(m);
}
static void exact_lsr_main_drop_ctx_(void *ud) {
    exact_lsr_main_release_((exact_lsr_main_ctx_ *)ud);
}
static void exact_lsr_main_drop_op_(void *ud) {
    exact_lsr_main_ctx_ *m = (exact_lsr_main_ctx_ *)ud;
    if (m) {
        exact_flag_set_(&m->cancelled, 1);
        exact_lsr_main_release_(m);
    }
}
static void exact_lsr_main_done_(exact_call *call, const exact_svc_reply *rep, void *ud) {
    exact_lsr_main_ctx_ *m = (exact_lsr_main_ctx_ *)ud;
    if (!m) return;
    bool active = exact_flag_get_(&m->cancelled) == 0;
    exact_runtime *rt = m->rt;
    uint64_t tag = m->tag, ctx = m->ctx;
    bool ok = rep && rep->ok && active && !m->stopped;
    uint64_t result = ok ? m->result : 0u;
    exact_lsr_main_release_(m);
    if (active && rt && rt->app) {
        exact_lsr_dispatch_platform_(
            rt->app, (uint64_t)(uintptr_t)call, tag, ctx, result, ok);
    }
}

void exact_lsr_platform_main_thread(uint64_t call_h, uint64_t tag, uint64_t ctx) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return;
    exact_lsr_main_ctx_ *m = (exact_lsr_main_ctx_ *)calloc(1, sizeof(*m));
    if (!m) abort();
    m->refs = 2;
    m->cancelled = 0;
    m->rt = exact_call_runtime(call);
    m->tag = tag;
    m->ctx = ctx;
    exact_platform_main_thread(
        call, exact_lsr_main_run_, exact_lsr_main_drop_ctx_, m,
        exact_lsr_main_done_, exact_lsr_main_drop_op_, m);
}

/* --- Streams, refresh, thread-safe Refresher & wake --- */
void exact_lsr_stream_open(uint64_t call_h, uint32_t mode, uint32_t cap) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (call) exact_stream_open(call, (int)mode, cap);
}
static void exact_lsr_on_stream_demand_(exact_call *call, uint32_t credits, void *raw) {
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)raw;
    if (!cb || !cb->rt || !cb->rt->app) return;
    exact_lsr_dispatch_stream_demand_(
        cb->rt->app, (uint64_t)(uintptr_t)call, credits, cb->tag, cb->ctx);
}
void exact_lsr_stream_on_demand(uint64_t call_h, uint64_t tag, uint64_t ctx) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return;
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    exact_stream_on_demand(call, exact_lsr_on_stream_demand_, exact_lsr_drop_cb_, cb);
}
void exact_lsr_stream_emit_raw(uint64_t call_h, const uint8_t *pv, uint32_t n_pv) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (call) exact_stream_emit(call, pv, n_pv);
}
void exact_lsr_stream_emit_table(uint64_t call_h, uint64_t table_h) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    exact_lsr_table_slot_ *s = exact_lsr_scope_get_table_(exact_lsr_active_scope_, table_h);
    if (call && s && (s->ref.owned || s->ref.held)) exact_stream_emit_table(call, s->ref);
}
void exact_lsr_stream_emit_bytes(uint64_t call_h, const uint8_t *data, uint32_t n) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (call) exact_stream_emit_bytes(call, data, n);
}
void exact_lsr_stream_end(uint64_t call_h) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (call) exact_stream_end(call);
}

static size_t exact_lsr_split_csv_(
    const uint8_t *csv, uint32_t n_csv, char ***out_arr
) {
    if (!csv || n_csv == 0u) { *out_arr = NULL; return 0u; }
    size_t cap = 4u, count = 0u;
    char **arr = (char **)calloc(cap, sizeof(char *));
    if (!arr) abort();
    uint32_t start = 0u;
    for (uint32_t i = 0u; i <= n_csv; i++) {
        if (i == n_csv || csv[i] == ',') {
            uint32_t len = i - start;
            if (len > 0u) {
                if (count == cap) {
                    cap *= 2u;
                    arr = (char **)realloc(arr, cap * sizeof(char *));
                    if (!arr) abort();
                }
                arr[count++] = exact_lsr_dup_cstr_(csv + start, len);
            }
            start = i + 1u;
        }
    }
    *out_arr = arr;
    return count;
}

void exact_lsr_refresh(uint64_t rt_h, const uint8_t *source, uint32_t n_source) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (!rt) return;
    char *s = exact_lsr_dup_cstr_(source, n_source);
    exact_refresh(rt, s);
    free(s);
}
void exact_lsr_refresh_many(uint64_t rt_h, const uint8_t *csv, uint32_t n_csv) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (!rt) return;
    char **arr = NULL;
    size_t n = exact_lsr_split_csv_(csv, n_csv, &arr);
    exact_refresh_many(rt, (const char *const *)arr, n);
    for (size_t i = 0u; i < n; i++) free(arr[i]);
    free(arr);
}
void exact_lsr_refresh_all(uint64_t rt_h) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (rt) exact_refresh_all(rt);
}

uint64_t exact_lsr_refresher_new(uint64_t rt_h) {
    return (uint64_t)(uintptr_t)exact_refresher_new((exact_runtime *)(uintptr_t)rt_h);
}
uint64_t exact_lsr_refresher_clone(uint64_t r_h) {
    return (uint64_t)(uintptr_t)exact_refresher_clone((exact_refresher *)(uintptr_t)r_h);
}
void exact_lsr_refresher_free(uint64_t r_h) {
    exact_refresher_free((exact_refresher *)(uintptr_t)r_h);
}
void exact_lsr_refresher_refresh(uint64_t r_h, const uint8_t *src, uint32_t n_src) {
    char *s = exact_lsr_dup_cstr_(src, n_src);
    exact_refresher_refresh((exact_refresher *)(uintptr_t)r_h, s);
    free(s);
}
void exact_lsr_refresher_refresh_many(uint64_t r_h, const uint8_t *csv, uint32_t n_csv) {
    char **arr = NULL;
    size_t n = exact_lsr_split_csv_(csv, n_csv, &arr);
    exact_refresher_refresh_many((exact_refresher *)(uintptr_t)r_h, (const char *const *)arr, n);
    for (size_t i = 0u; i < n; i++) free(arr[i]);
    free(arr);
}
void exact_lsr_refresher_refresh_all(uint64_t r_h) {
    exact_refresher_refresh_all((exact_refresher *)(uintptr_t)r_h);
}
void exact_lsr_refresher_wake(uint64_t r_h) {
    exact_refresher_wake((exact_refresher *)(uintptr_t)r_h);
}

static void exact_lsr_on_wake_(exact_runtime *rt, void *raw) {
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)raw;
    if (!cb || !rt || !rt->app) return;
    exact_lsr_dispatch_wake_(rt->app, (uint64_t)(uintptr_t)rt, cb->tag, cb->ctx);
}
uint64_t exact_lsr_on_wake(uint64_t rt_h, uint64_t tag, uint64_t ctx) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (!rt) return 0u;
    exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = rt;
    cb->tag = tag;
    cb->ctx = ctx;
    return exact_on_wake(rt, exact_lsr_on_wake_, exact_lsr_drop_cb_, cb);
}
void exact_lsr_off_wake(uint64_t rt_h, uint64_t sub_id) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (rt) exact_off_wake(rt, sub_id);
}

#include "exact_laser_net.h"

#endif /* EXACT_LASER_SERVICES_H */
