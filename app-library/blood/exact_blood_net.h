/* C11 streaming HTTP, background transfers, WebSockets, and network error bridge for Blood 0.0.28
 * (`app.blood`) over `exact_net.h` (LLP 1279 step 6d). Included by `exact_blood_services.h`. */
#ifndef EXACT_BLOOD_NET_H
#define EXACT_BLOOD_NET_H

/* --- Streaming HTTP, incremental/file upload, direct file download --- */
static void exact_bld_hs_head_(
    exact_call *call, uint64_t req_id, uint16_t status,
    const exact_header *hdrs, size_t n, void *raw
) {
    exact_bld_cb_ *cb = (exact_bld_cb_ *)raw;
    if (!cb || !cb->rt || !cb->rt->app) return;
    exact_bld_headers_view_ hv = { hdrs, n };
    exact_bld_dispatch_http_stream_(
        (exact_bld_app_box_ *)cb->rt->app, (uint64_t)(uintptr_t)call, req_id, 1u, (uint32_t)status,
        (uint64_t)(uintptr_t)&hv, 0u, 0u, cb->tag, cb->ctx);
}

static void exact_bld_hs_chunk_(
    exact_call *call, uint64_t req_id, exact_bytes chunk, bool done, void *raw
) {
    exact_bld_cb_ *cb = (exact_bld_cb_ *)raw;
    if (!cb) return;
    exact_runtime *rt = cb->rt;
    uint64_t tag = cb->tag, ctx = cb->ctx;
    if (done) free(cb);
    if (!rt || !rt->app) return;
    exact_bld_bytes_view_ bv = { chunk.data, chunk.length };
    exact_bld_dispatch_http_stream_(
        (exact_bld_app_box_ *)rt->app, (uint64_t)(uintptr_t)call, req_id, 2u, done ? 1u : 0u,
        (uint64_t)(uintptr_t)&bv, 0u, 0u, tag, ctx);
}

static void exact_bld_hs_want_(exact_call *call, uint64_t req_id, size_t max_bytes, void *raw) {
    exact_bld_cb_ *cb = (exact_bld_cb_ *)raw;
    if (!cb || !cb->rt || !cb->rt->app) return;
    exact_bld_dispatch_http_stream_(
        (exact_bld_app_box_ *)cb->rt->app, (uint64_t)(uintptr_t)call, req_id, 3u, 0u,
        0u, (uint64_t)max_bytes, 0u, cb->tag, cb->ctx);
}

static void exact_bld_hs_progress_(
    exact_call *call, uint64_t req_id, const exact_http_progress *p, void *raw
) {
    exact_bld_cb_ *cb = (exact_bld_cb_ *)raw;
    if (!cb || !cb->rt || !cb->rt->app || !p) return;
    uint32_t flags = (p->upload ? 1u : 0u) | (p->has_total ? 2u : 0u);
    exact_bld_dispatch_http_stream_(
        (exact_bld_app_box_ *)cb->rt->app, (uint64_t)(uintptr_t)call, req_id, 4u, flags,
        0u, p->bytes_done, p->bytes_total, cb->tag, cb->ctx);
}

static void exact_bld_hs_file_done_(exact_call *call, uint64_t req_id, uint64_t written, void *raw) {
    exact_bld_cb_ *cb = (exact_bld_cb_ *)raw;
    if (!cb) return;
    exact_runtime *rt = cb->rt;
    uint64_t tag = cb->tag, ctx = cb->ctx;
    free(cb);
    if (!rt || !rt->app) return;
    exact_bld_dispatch_http_stream_(
        (exact_bld_app_box_ *)rt->app, (uint64_t)(uintptr_t)call, req_id, 5u, 0u,
        0u, written, 0u, tag, ctx);
}

static void exact_bld_hs_failed_(
    exact_call *call, uint64_t req_id, const exact_http_error *err, void *raw
) {
    exact_bld_cb_ *cb = (exact_bld_cb_ *)raw;
    if (!cb) return;
    exact_runtime *rt = cb->rt;
    uint64_t tag = cb->tag, ctx = cb->ctx;
    free(cb);
    if (!rt || !rt->app) return;
    exact_bld_bytes_view_ bv = {
        err ? (const uint8_t *)err->message.data : NULL,
        err ? err->message.len : 0u
    };
    exact_bld_dispatch_http_stream_(
        (exact_bld_app_box_ *)rt->app, (uint64_t)(uintptr_t)call, req_id, 6u,
        err ? (uint32_t)err->kind : 0u, (uint64_t)(uintptr_t)&bv, 0u, 0u, tag, ctx);
}

uint64_t exact_bld_http_open_ext(
    uint64_t rt_h, uint64_t call_id, uint64_t req_h,
    uint32_t body_kind, bool has_stream_len, uint64_t stream_len,
    const uint8_t *body_file, size_t n_body_file,
    uint64_t file_start, bool has_file_len, uint64_t file_len,
    uint32_t resp_kind, const uint8_t *save_file, size_t n_save_file,
    bool report_progress, uint64_t tag, uint64_t ctx
) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    exact_bld_http_builder_ *b = (exact_bld_http_builder_ *)(uintptr_t)req_h;
    if (!b) return 0u;
    if (!rt) { exact_bld_http_free_(b); return 0u; }
    exact_bld_cb_ *cb = (exact_bld_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = rt;
    cb->tag = tag;
    cb->ctx = ctx;

    char *bf = n_body_file > 0u ? exact_bld_dup_cstr_(body_file, n_body_file) : NULL;
    char *sf = n_save_file > 0u ? exact_bld_dup_cstr_(save_file, n_save_file) : NULL;
    exact_http_open_opts opts;
    memset(&opts, 0, sizeof(opts));
    opts.body_kind = (int)body_kind;
    if (body_kind == EXACT_HTTP_BODY_BYTES && b->body_buf.len > 0u) {
        opts.body_data = b->body_buf.data;
        opts.body_len = b->body_buf.len;
    }
    opts.has_stream_len = has_stream_len;
    opts.stream_len = stream_len;
    opts.body_file_path = bf;
    opts.body_file_start = file_start;
    opts.has_body_file_len = has_file_len;
    opts.body_file_len = file_len;
    opts.response_kind = (int)resp_kind;
    opts.save_file_path = sf;
    opts.report_progress = report_progress;

    exact_http_stream_cbs cbs;
    memset(&cbs, 0, sizeof(cbs));
    cbs.on_head = exact_bld_hs_head_;
    cbs.on_chunk = exact_bld_hs_chunk_;
    cbs.on_body_want = exact_bld_hs_want_;
    cbs.on_progress = exact_bld_hs_progress_;
    cbs.on_file_done = exact_bld_hs_file_done_;
    cbs.on_failed = exact_bld_hs_failed_;
    cbs.on_drop = exact_bld_drop_cb_;

    uint64_t id = exact_http_open(rt, call_id, &b->req, &opts, &cbs, cb);
    free(bf);
    free(sf);
    exact_bld_http_free_(b);
    return id;
}

uint64_t exact_bld_http_open(
    uint64_t rt_h, uint64_t call_id, uint64_t req_h,
    uint32_t body_kind, const uint8_t *body_file, size_t n_body_file,
    uint64_t file_start, bool has_file_len, uint64_t file_len,
    uint32_t resp_kind, const uint8_t *save_file, size_t n_save_file,
    bool report_progress, uint64_t tag, uint64_t ctx
) {
    return exact_bld_http_open_ext(
        rt_h, call_id, req_h, body_kind, false, 0u,
        body_file, n_body_file, file_start, has_file_len, file_len,
        resp_kind, save_file, n_save_file, report_progress, tag, ctx);
}

void exact_bld_http_read(uint64_t rt_h, uint64_t req_id) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (rt) exact_http_read(rt, req_id);
}

void exact_bld_http_body_chunk(
    uint64_t rt_h, uint64_t req_id, const uint8_t *data, size_t n_data, bool has_data, bool eof
) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (rt) exact_http_body_chunk(rt, req_id, has_data ? data : NULL, has_data ? n_data : 0u, has_data, eof);
}

void exact_bld_http_cancel(uint64_t rt_h, uint64_t req_id) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (rt) exact_http_cancel(rt, req_id);
}

/* --- Background transfers --- */
typedef struct exact_bld_xfer_builder_ {
    char *id;
    char *method;
    char *url;
    char *path;
    char *notice_title;
    char *notice_body;
    exact_header *headers;
    char **hdr_names;
    char **hdr_vals;
    size_t hdr_count;
    size_t hdr_cap;
} exact_bld_xfer_builder_;

static void exact_bld_xfer_builder_free_(exact_bld_xfer_builder_ *b) {
    if (!b) return;
    free(b->id);
    free(b->method);
    free(b->url);
    free(b->path);
    free(b->notice_title);
    free(b->notice_body);
    for (size_t i = 0u; i < b->hdr_count; i++) {
        free(b->hdr_names[i]);
        free(b->hdr_vals[i]);
    }
    free(b->hdr_names);
    free(b->hdr_vals);
    free(b->headers);
    free(b);
}

uint64_t exact_bld_transfer_new(
    const uint8_t *id, size_t n_id,
    const uint8_t *url, size_t n_url,
    const uint8_t *path, size_t n_path
) {
    exact_bld_xfer_builder_ *b = (exact_bld_xfer_builder_ *)calloc(1, sizeof(*b));
    if (!b) abort();
    b->id = exact_bld_dup_cstr_(id, n_id);
    b->url = exact_bld_dup_cstr_(url, n_url);
    b->path = exact_bld_dup_cstr_(path, n_path);
    return (uint64_t)(uintptr_t)b;
}

void exact_bld_transfer_method(uint64_t h, const uint8_t *m, size_t n_m) {
    exact_bld_xfer_builder_ *b = (exact_bld_xfer_builder_ *)(uintptr_t)h;
    if (!b) return;
    free(b->method);
    b->method = n_m > 0u ? exact_bld_dup_cstr_(m, n_m) : NULL;
}

void exact_bld_transfer_user_initiated(
    uint64_t h, const uint8_t *title, uint32_t n_title, const uint8_t *body, uint32_t n_body
) {
    exact_bld_xfer_builder_ *b = (exact_bld_xfer_builder_ *)(uintptr_t)h;
    if (!b) return;
    free(b->notice_title);
    free(b->notice_body);
    b->notice_title = exact_bld_dup_cstr_(title, n_title);
    b->notice_body = n_body > 0u ? exact_bld_dup_cstr_(body, n_body) : NULL;
}

void exact_bld_transfer_header(
    uint64_t h, const uint8_t *name, size_t n_name, const uint8_t *val, size_t n_val
) {
    exact_bld_xfer_builder_ *b = (exact_bld_xfer_builder_ *)(uintptr_t)h;
    if (!b) return;
    if (b->hdr_count == b->hdr_cap) {
        size_t next = b->hdr_cap ? b->hdr_cap * 2u : 4u;
        b->headers = (exact_header *)realloc(b->headers, next * sizeof(exact_header));
        b->hdr_names = (char **)realloc(b->hdr_names, next * sizeof(char *));
        b->hdr_vals = (char **)realloc(b->hdr_vals, next * sizeof(char *));
        if (!b->headers || !b->hdr_names || !b->hdr_vals) abort();
        b->hdr_cap = next;
    }
    char *k = exact_bld_dup_cstr_(name, n_name);
    char *v = exact_bld_dup_cstr_(val, n_val);
    b->hdr_names[b->hdr_count] = k;
    b->hdr_vals[b->hdr_count] = v;
    b->headers[b->hdr_count].name = (exact_str){ k, n_name };
    b->headers[b->hdr_count].value = (exact_str){ v, n_val };
    b->hdr_count++;
}

static void exact_bld_on_transfer_reply_(
    exact_call *call, const exact_transfer_reply *rep, void *raw
) {
    exact_bld_cb_ *cb = (exact_bld_cb_ *)raw;
    if (!cb) return;
    exact_runtime *rt = cb->rt;
    uint64_t tag = cb->tag, ctx = cb->ctx;
    free(cb);
    if (!rt || !rt->app) return;
    exact_bld_dispatch_transfer_(
        (exact_bld_app_box_ *)rt->app, (uint64_t)(uintptr_t)call, tag, ctx, 0u,
        (uint64_t)(uintptr_t)rep, rep ? rep->ok : false);
}

static void exact_bld_on_transfer_event_(
    exact_runtime *rt, const exact_transfer_event *ev, void *raw
) {
    exact_bld_cb_ *cb = (exact_bld_cb_ *)raw;
    if (!cb || !rt || !rt->app || !ev) return;
    exact_bld_dispatch_transfer_(
        (exact_bld_app_box_ *)rt->app, (uint64_t)(uintptr_t)rt, cb->tag, cb->ctx,
        (uint32_t)ev->kind, (uint64_t)(uintptr_t)ev, true);
}

uint64_t exact_bld_transfer_start_req(
    uint64_t call_h, uint64_t req_h, bool is_upload, uint64_t tag, uint64_t ctx
) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    exact_bld_xfer_builder_ *b = (exact_bld_xfer_builder_ *)(uintptr_t)req_h;
    if (!b) return 0u;
    if (!call) { exact_bld_xfer_builder_free_(b); return 0u; }
    exact_bld_cb_ *cb = (exact_bld_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    const exact_transfer_opts opts = {
        .upload = is_upload,
        .id = b->id,
        .method = b->method,
        .url = b->url,
        .headers = b->headers,
        .header_count = b->hdr_count,
        .file_path = b->path,
        .notice_title = b->notice_title,
        .notice_body = b->notice_body,
    };
    uint64_t r = exact_transfer_start(
        call, &opts, exact_bld_on_transfer_reply_, exact_bld_drop_cb_, cb);
    exact_bld_xfer_builder_free_(b);
    return r;
}

uint64_t exact_bld_transfer_start_download(
    uint64_t call_h, const uint8_t *id, size_t n_id,
    const uint8_t *url, size_t n_url, const uint8_t *path, size_t n_path,
    uint64_t tag, uint64_t ctx
) {
    uint64_t req = exact_bld_transfer_new(id, n_id, url, n_url, path, n_path);
    return exact_bld_transfer_start_req(call_h, req, false, tag, ctx);
}

uint64_t exact_bld_transfer_start_upload(
    uint64_t call_h, const uint8_t *id, size_t n_id,
    const uint8_t *url, size_t n_url, const uint8_t *path, size_t n_path,
    uint64_t tag, uint64_t ctx
) {
    uint64_t req = exact_bld_transfer_new(id, n_id, url, n_url, path, n_path);
    return exact_bld_transfer_start_req(call_h, req, true, tag, ctx);
}

uint64_t exact_bld_transfer_op(
    uint64_t call_h, uint32_t op, const uint8_t *id, size_t n_id, uint64_t tag, uint64_t ctx
) {
    exact_call *call = (exact_call *)(uintptr_t)call_h;
    if (!call) return 0u;
    exact_bld_cb_ *cb = (exact_bld_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = exact_call_runtime(call);
    cb->tag = tag;
    cb->ctx = ctx;
    char *i = exact_bld_dup_cstr_(id, n_id);
    uint64_t r = 0u;
    if (op == EXACT_TRANSFER_LIST) r = exact_transfer_list(call, exact_bld_on_transfer_reply_, exact_bld_drop_cb_, cb);
    else if (op == EXACT_TRANSFER_STATUS) r = exact_transfer_status(call, i, exact_bld_on_transfer_reply_, exact_bld_drop_cb_, cb);
    else if (op == EXACT_TRANSFER_CANCEL) r = exact_transfer_cancel(call, i, exact_bld_on_transfer_reply_, exact_bld_drop_cb_, cb);
    else if (op == EXACT_TRANSFER_FORGET) r = exact_transfer_forget_cb(call, i, exact_bld_on_transfer_reply_, exact_bld_drop_cb_, cb);
    else free(cb);
    free(i);
    return r;
}

uint64_t exact_bld_transfer_on_event(uint64_t rt_h, uint64_t tag, uint64_t ctx) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (!rt) return 0u;
    exact_bld_cb_ *cb = (exact_bld_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = rt;
    cb->tag = tag;
    cb->ctx = ctx;
    return exact_transfer_on_event(rt, exact_bld_on_transfer_event_, exact_bld_drop_cb_, cb);
}

void exact_bld_transfer_off_event(uint64_t rt_h, uint64_t sub_id) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (rt) exact_transfer_off_event(rt, sub_id);
}

uint32_t exact_bld_transfer_reply_code_len(uint64_t h) {
    const exact_transfer_reply *r = (const exact_transfer_reply *)(uintptr_t)h;
    return r ? (uint32_t)r->code.len : 0u;
}
void exact_bld_transfer_reply_code_copy(uint64_t h, uint8_t *dst, size_t n) {
    const exact_transfer_reply *r = (const exact_transfer_reply *)(uintptr_t)h;
    if (r && r->code.data && n > 0u && n <= r->code.len) memcpy(dst, r->code.data, n);
}
uint32_t exact_bld_transfer_reply_msg_len(uint64_t h) {
    const exact_transfer_reply *r = (const exact_transfer_reply *)(uintptr_t)h;
    return r ? (uint32_t)r->message.len : 0u;
}
void exact_bld_transfer_reply_msg_copy(uint64_t h, uint8_t *dst, size_t n) {
    const exact_transfer_reply *r = (const exact_transfer_reply *)(uintptr_t)h;
    if (r && r->message.data && n > 0u && n <= r->message.len) memcpy(dst, r->message.data, n);
}

/* Turn-arena decoded TransferInfo accessors for start/status/list replies. */
uint64_t exact_bld_transfer_decode_info(uint64_t rt_h, uint64_t rep_h) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    const exact_transfer_reply *r = (const exact_transfer_reply *)(uintptr_t)rep_h;
    if (!rt || !r || !r->ok) return 0u;
    exact_transfer_info *info = (exact_transfer_info *)exact_arena_alloc(rt, sizeof(*info));
    exact_val_r vr = { r->value.data, r->value.length, 0u };
    if (!exact_transfer_decode_info(rt, &vr, info)) return 0u;
    return (uint64_t)(uintptr_t)info;
}

uint64_t exact_bld_transfer_decode_opt_info(uint64_t rt_h, uint64_t rep_h) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    const exact_transfer_reply *r = (const exact_transfer_reply *)(uintptr_t)rep_h;
    if (!rt || !r || !r->ok) return 0u;
    bool found = false;
    exact_transfer_info *info = (exact_transfer_info *)exact_arena_alloc(rt, sizeof(*info));
    if (!exact_transfer_decode_opt_info(rt, r->value, &found, info) || !found) return 0u;
    return (uint64_t)(uintptr_t)info;
}

uint32_t exact_bld_transfer_list_count(uint64_t rep_h) {
    const exact_transfer_reply *r = (const exact_transfer_reply *)(uintptr_t)rep_h;
    if (!r || !r->ok) return 0u;
    exact_val_r vr = { r->value.data, r->value.length, 0u };
    uint32_t n = 0u;
    return exact_val_r_list(&vr, &n) ? n : 0u;
}

uint64_t exact_bld_transfer_list_get(uint64_t rt_h, uint64_t rep_h, uint32_t idx) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    const exact_transfer_reply *r = (const exact_transfer_reply *)(uintptr_t)rep_h;
    if (!rt || !r || !r->ok) return 0u;
    exact_val_r vr = { r->value.data, r->value.length, 0u };
    uint32_t n = 0u;
    if (!exact_val_r_list(&vr, &n) || idx >= n) return 0u;
    exact_transfer_info *info = (exact_transfer_info *)exact_arena_alloc(rt, sizeof(*info));
    for (uint32_t i = 0u; i <= idx; i++) {
        if (!exact_transfer_decode_info(rt, &vr, info)) return 0u;
    }
    return (uint64_t)(uintptr_t)info;
}

static exact_str exact_bld_xfer_info_str_(const exact_transfer_info *i, uint32_t field) {
    exact_str empty = { "", 0u };
    if (!i) return empty;
    switch (field) {
        case 0: return i->id;
        case 1: return i->direction;
        case 2: return i->url;
        case 3: return i->file_path;
        case 4: return i->state;
        case 5: return i->has_error ? i->error : empty;
        case 6: return i->has_body_b64 ? i->body_b64 : empty;
        default: return empty;
    }
}

uint32_t exact_bld_transfer_info_str_len(uint64_t info_h, uint32_t field) {
    return (uint32_t)exact_bld_xfer_info_str_((const exact_transfer_info *)(uintptr_t)info_h, field).len;
}
void exact_bld_transfer_info_str_copy(uint64_t info_h, uint32_t field, uint8_t *dst, size_t n) {
    exact_str s = exact_bld_xfer_info_str_((const exact_transfer_info *)(uintptr_t)info_h, field);
    if (s.data && n > 0u && n <= s.len) memcpy(dst, s.data, n);
}
uint64_t exact_bld_transfer_info_bytes_done(uint64_t info_h) {
    const exact_transfer_info *i = (const exact_transfer_info *)(uintptr_t)info_h;
    return i ? i->bytes_done : 0u;
}
bool exact_bld_transfer_info_has_total(uint64_t info_h) {
    const exact_transfer_info *i = (const exact_transfer_info *)(uintptr_t)info_h;
    return i && i->has_total;
}
uint64_t exact_bld_transfer_info_bytes_total(uint64_t info_h) {
    const exact_transfer_info *i = (const exact_transfer_info *)(uintptr_t)info_h;
    return (i && i->has_total) ? i->bytes_total : 0u;
}
bool exact_bld_transfer_info_has_status(uint64_t info_h) {
    const exact_transfer_info *i = (const exact_transfer_info *)(uintptr_t)info_h;
    return i && i->has_status;
}
uint32_t exact_bld_transfer_info_status(uint64_t info_h) {
    const exact_transfer_info *i = (const exact_transfer_info *)(uintptr_t)info_h;
    return (i && i->has_status) ? (uint32_t)i->status : 0u;
}
bool exact_bld_transfer_info_has_error(uint64_t info_h) {
    const exact_transfer_info *i = (const exact_transfer_info *)(uintptr_t)info_h;
    return i && i->has_error;
}
bool exact_bld_transfer_info_has_body_b64(uint64_t info_h) {
    const exact_transfer_info *i = (const exact_transfer_info *)(uintptr_t)info_h;
    return i && i->has_body_b64;
}
uint32_t exact_bld_transfer_info_header_len(uint64_t info_h, const uint8_t *name, size_t n_name) {
    const exact_transfer_info *i = (const exact_transfer_info *)(uintptr_t)info_h;
    if (!i || !i->headers) return 0u;
    char *k = exact_bld_dup_cstr_(name, n_name);
    exact_str v = exact_headers_find(i->headers, i->header_count, k);
    free(k);
    return (uint32_t)v.len;
}
void exact_bld_transfer_info_header_copy(
    uint64_t info_h, const uint8_t *name, size_t n_name, uint8_t *dst, size_t n
) {
    const exact_transfer_info *i = (const exact_transfer_info *)(uintptr_t)info_h;
    if (!i || !i->headers || n == 0u) return;
    char *k = exact_bld_dup_cstr_(name, n_name);
    exact_str v = exact_headers_find(i->headers, i->header_count, k);
    free(k);
    if (v.data && n <= v.len) memcpy(dst, v.data, n);
}

uint32_t exact_bld_transfer_opt_state_len(uint64_t rt_h, uint64_t rep_h) {
    uint64_t ih = exact_bld_transfer_decode_opt_info(rt_h, rep_h);
    return exact_bld_transfer_info_str_len(ih, 4u);
}
void exact_bld_transfer_opt_state_copy(uint64_t rt_h, uint64_t rep_h, uint8_t *dst, size_t n) {
    uint64_t ih = exact_bld_transfer_decode_opt_info(rt_h, rep_h);
    exact_bld_transfer_info_str_copy(ih, 4u, dst, n);
}

/* TransferEvent full field accessors (missing status is 0 with has_status=false, never 200). */
uint32_t exact_bld_transfer_ev_id_len(uint64_t h) {
    const exact_transfer_event *e = (const exact_transfer_event *)(uintptr_t)h;
    return e ? (uint32_t)e->id.len : 0u;
}
void exact_bld_transfer_ev_id_copy(uint64_t h, uint8_t *dst, size_t n) {
    const exact_transfer_event *e = (const exact_transfer_event *)(uintptr_t)h;
    if (e && e->id.data && n > 0u && n <= e->id.len) memcpy(dst, e->id.data, n);
}
uint64_t exact_bld_transfer_ev_bytes_done(uint64_t h) {
    const exact_transfer_event *e = (const exact_transfer_event *)(uintptr_t)h;
    return e ? e->bytes_done : 0u;
}
bool exact_bld_transfer_ev_has_total(uint64_t h) {
    const exact_transfer_event *e = (const exact_transfer_event *)(uintptr_t)h;
    return e && e->has_total;
}
uint64_t exact_bld_transfer_ev_bytes_total(uint64_t h) {
    const exact_transfer_event *e = (const exact_transfer_event *)(uintptr_t)h;
    return (e && e->has_total) ? e->bytes_total : 0u;
}
bool exact_bld_transfer_ev_has_status(uint64_t h) {
    const exact_transfer_event *e = (const exact_transfer_event *)(uintptr_t)h;
    return e && e->has_status;
}
uint32_t exact_bld_transfer_ev_status(uint64_t h) {
    const exact_transfer_event *e = (const exact_transfer_event *)(uintptr_t)h;
    return (e && e->has_status) ? (uint32_t)e->status : 0u;
}
bool exact_bld_transfer_ev_has_error(uint64_t h) {
    const exact_transfer_event *e = (const exact_transfer_event *)(uintptr_t)h;
    return e && e->has_error;
}
uint32_t exact_bld_transfer_ev_error_len(uint64_t h) {
    const exact_transfer_event *e = (const exact_transfer_event *)(uintptr_t)h;
    return (e && e->has_error) ? (uint32_t)e->error.len : 0u;
}
void exact_bld_transfer_ev_error_copy(uint64_t h, uint8_t *dst, size_t n) {
    const exact_transfer_event *e = (const exact_transfer_event *)(uintptr_t)h;
    if (e && e->has_error && e->error.data && n > 0u && n <= e->error.len) memcpy(dst, e->error.data, n);
}
bool exact_bld_transfer_ev_has_body_b64(uint64_t h) {
    const exact_transfer_event *e = (const exact_transfer_event *)(uintptr_t)h;
    return e && e->has_body_b64;
}
uint32_t exact_bld_transfer_ev_body_b64_len(uint64_t h) {
    const exact_transfer_event *e = (const exact_transfer_event *)(uintptr_t)h;
    return (e && e->has_body_b64) ? (uint32_t)e->body_b64.len : 0u;
}
void exact_bld_transfer_ev_body_b64_copy(uint64_t h, uint8_t *dst, size_t n) {
    const exact_transfer_event *e = (const exact_transfer_event *)(uintptr_t)h;
    if (e && e->has_body_b64 && e->body_b64.data && n > 0u && n <= e->body_b64.len) {
        memcpy(dst, e->body_b64.data, n);
    }
}
uint32_t exact_bld_transfer_ev_header_len(uint64_t h, const uint8_t *name, size_t n_name) {
    const exact_transfer_event *e = (const exact_transfer_event *)(uintptr_t)h;
    if (!e || !e->headers) return 0u;
    char *k = exact_bld_dup_cstr_(name, n_name);
    exact_str v = exact_headers_find(e->headers, e->header_count, k);
    free(k);
    return (uint32_t)v.len;
}
void exact_bld_transfer_ev_header_copy(
    uint64_t h, const uint8_t *name, size_t n_name, uint8_t *dst, size_t n
) {
    const exact_transfer_event *e = (const exact_transfer_event *)(uintptr_t)h;
    if (!e || !e->headers || n == 0u) return;
    char *k = exact_bld_dup_cstr_(name, n_name);
    exact_str v = exact_headers_find(e->headers, e->header_count, k);
    free(k);
    if (v.data && n <= v.len) memcpy(dst, v.data, n);
}

/* --- WebSockets --- */
/* Prefix-compatible with `exact_bld_bytes_view_` so `bytes_str`/`bytes_bytes` work on all WS events. */
typedef struct {
    const uint8_t *data;
    size_t len;
    const exact_header *headers;
    size_t header_count;
} exact_bld_ws_open_view_;

typedef struct {
    const uint8_t *data;
    size_t len;
    const exact_ws_error *err;
} exact_bld_ws_err_view_;

typedef struct {
    const uint8_t *data;
    size_t len;
    uint64_t seq;
} exact_bld_ws_sent_view_;

typedef struct {
    const uint8_t *data;
    size_t len;
    bool clean;
} exact_bld_ws_closed_view_;

typedef struct exact_bld_ws_builder_ {
    char *url;
    exact_header *headers;
    char **hdr_names;
    char **hdr_vals;
    size_t hdr_count;
    size_t hdr_cap;
    char **protos;
    size_t proto_count;
    size_t proto_cap;
} exact_bld_ws_builder_;

static void exact_bld_ws_builder_free_(exact_bld_ws_builder_ *b) {
    if (!b) return;
    free(b->url);
    for (size_t i = 0u; i < b->hdr_count; i++) {
        free(b->hdr_names[i]);
        free(b->hdr_vals[i]);
    }
    free(b->hdr_names);
    free(b->hdr_vals);
    free(b->headers);
    for (size_t i = 0u; i < b->proto_count; i++) free(b->protos[i]);
    free(b->protos);
    free(b);
}

uint64_t exact_bld_ws_new(const uint8_t *url, size_t n_url) {
    exact_bld_ws_builder_ *b = (exact_bld_ws_builder_ *)calloc(1, sizeof(*b));
    if (!b) abort();
    b->url = exact_bld_dup_cstr_(url, n_url);
    return (uint64_t)(uintptr_t)b;
}

void exact_bld_ws_header(
    uint64_t h, const uint8_t *name, size_t n_name, const uint8_t *val, size_t n_val
) {
    exact_bld_ws_builder_ *b = (exact_bld_ws_builder_ *)(uintptr_t)h;
    if (!b) return;
    if (b->hdr_count == b->hdr_cap) {
        size_t next = b->hdr_cap ? b->hdr_cap * 2u : 4u;
        b->headers = (exact_header *)realloc(b->headers, next * sizeof(exact_header));
        b->hdr_names = (char **)realloc(b->hdr_names, next * sizeof(char *));
        b->hdr_vals = (char **)realloc(b->hdr_vals, next * sizeof(char *));
        if (!b->headers || !b->hdr_names || !b->hdr_vals) abort();
        b->hdr_cap = next;
    }
    char *k = exact_bld_dup_cstr_(name, n_name);
    char *v = exact_bld_dup_cstr_(val, n_val);
    b->hdr_names[b->hdr_count] = k;
    b->hdr_vals[b->hdr_count] = v;
    b->headers[b->hdr_count].name = (exact_str){ k, n_name };
    b->headers[b->hdr_count].value = (exact_str){ v, n_val };
    b->hdr_count++;
}

void exact_bld_ws_protocol(uint64_t h, const uint8_t *proto, size_t n_proto) {
    exact_bld_ws_builder_ *b = (exact_bld_ws_builder_ *)(uintptr_t)h;
    if (!b || n_proto == 0u) return;
    if (b->proto_count == b->proto_cap) {
        size_t next = b->proto_cap ? b->proto_cap * 2u : 4u;
        b->protos = (char **)realloc(b->protos, next * sizeof(char *));
        if (!b->protos) abort();
        b->proto_cap = next;
    }
    b->protos[b->proto_count++] = exact_bld_dup_cstr_(proto, n_proto);
}

static void exact_bld_ws_open_(
    exact_runtime *rt, uint64_t sid, exact_str proto,
    const exact_header *hdrs, size_t n, void *raw
) {
    exact_bld_cb_ *cb = (exact_bld_cb_ *)raw;
    if (!cb || !rt || !rt->app) return;
    exact_bld_ws_open_view_ ov = { (const uint8_t *)proto.data, proto.len, hdrs, n };
    exact_bld_dispatch_ws_(
        (exact_bld_app_box_ *)rt->app, (uint64_t)(uintptr_t)rt, sid, 1u, 0u,
        (uint64_t)(uintptr_t)&ov, cb->tag, cb->ctx);
}

static void exact_bld_ws_msg_(exact_runtime *rt, uint64_t sid, int kind, exact_bytes buf, void *raw) {
    exact_bld_cb_ *cb = (exact_bld_cb_ *)raw;
    if (!cb || !rt || !rt->app) return;
    exact_bld_bytes_view_ bv = { buf.data, buf.length };
    exact_bld_dispatch_ws_(
        (exact_bld_app_box_ *)rt->app, (uint64_t)(uintptr_t)rt, sid, 2u, (uint32_t)kind,
        (uint64_t)(uintptr_t)&bv, cb->tag, cb->ctx);
}

static void exact_bld_ws_sent_(exact_runtime *rt, uint64_t sid, uint64_t seq, bool ok, exact_str reason, void *raw) {
    exact_bld_cb_ *cb = (exact_bld_cb_ *)raw;
    if (!cb || !rt || !rt->app) return;
    exact_bld_ws_sent_view_ sv = { (const uint8_t *)reason.data, reason.len, seq };
    exact_bld_dispatch_ws_(
        (exact_bld_app_box_ *)rt->app, (uint64_t)(uintptr_t)rt, sid, 3u, ok ? 1u : 0u,
        (uint64_t)(uintptr_t)&sv, cb->tag, cb->ctx);
}

static void exact_bld_ws_closed_(exact_runtime *rt, uint64_t sid, uint16_t code, exact_str reason, bool clean, void *raw) {
    exact_bld_cb_ *cb = (exact_bld_cb_ *)raw;
    if (!cb) return;
    uint64_t tag = cb->tag, ctx = cb->ctx;
    free(cb);
    if (!rt || !rt->app) return;
    exact_bld_ws_closed_view_ cv = { (const uint8_t *)reason.data, reason.len, clean };
    exact_bld_dispatch_ws_(
        (exact_bld_app_box_ *)rt->app, (uint64_t)(uintptr_t)rt, sid, 4u, (uint32_t)code,
        (uint64_t)(uintptr_t)&cv, tag, ctx);
}

static void exact_bld_ws_failed_(exact_runtime *rt, uint64_t sid, const exact_ws_error *err, void *raw) {
    exact_bld_cb_ *cb = (exact_bld_cb_ *)raw;
    if (!cb) return;
    uint64_t tag = cb->tag, ctx = cb->ctx;
    free(cb);
    if (!rt || !rt->app) return;
    exact_bld_ws_err_view_ ev = {
        err ? (const uint8_t *)err->message.data : NULL,
        err ? err->message.len : 0u,
        err
    };
    exact_bld_dispatch_ws_(
        (exact_bld_app_box_ *)rt->app, (uint64_t)(uintptr_t)rt, sid, 5u,
        err ? (uint32_t)err->kind : 0u, (uint64_t)(uintptr_t)&ev, tag, ctx);
}

uint64_t exact_bld_ws_connect_req(
    uint64_t rt_h, uint64_t call_id, uint64_t req_h, uint64_t tag, uint64_t ctx
) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    exact_bld_ws_builder_ *b = (exact_bld_ws_builder_ *)(uintptr_t)req_h;
    if (!b) return 0u;
    if (!rt) { exact_bld_ws_builder_free_(b); return 0u; }
    exact_bld_cb_ *cb = (exact_bld_cb_ *)calloc(1, sizeof(*cb));
    if (!cb) abort();
    cb->rt = rt;
    cb->tag = tag;
    cb->ctx = ctx;
    exact_ws_cbs cbs;
    memset(&cbs, 0, sizeof(cbs));
    cbs.on_open = exact_bld_ws_open_;
    cbs.on_message = exact_bld_ws_msg_;
    cbs.on_sent = exact_bld_ws_sent_;
    cbs.on_closed = exact_bld_ws_closed_;
    cbs.on_failed = exact_bld_ws_failed_;
    cbs.on_drop = exact_bld_drop_cb_;
    uint64_t sid = exact_ws_connect(
        rt, call_id, b->url, b->headers, b->hdr_count,
        (const char *const *)b->protos, b->proto_count, &cbs, cb);
    exact_bld_ws_builder_free_(b);
    return sid;
}

uint64_t exact_bld_ws_connect(
    uint64_t rt_h, uint64_t call_id, const uint8_t *url, size_t n_url,
    const uint8_t *proto, size_t n_proto, uint64_t tag, uint64_t ctx
) {
    uint64_t req = exact_bld_ws_new(url, n_url);
    if (n_proto > 0u) exact_bld_ws_protocol(req, proto, n_proto);
    return exact_bld_ws_connect_req(rt_h, call_id, req, tag, ctx);
}

uint64_t exact_bld_ws_send(uint64_t rt_h, uint64_t sid, uint32_t kind, const uint8_t *data, size_t n) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    return rt ? exact_ws_send(rt, sid, (int)kind, data, n) : 0u;
}
void exact_bld_ws_read(uint64_t rt_h, uint64_t sid, uint32_t credits) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (rt) exact_ws_read(rt, sid, credits);
}
void exact_bld_ws_close(uint64_t rt_h, uint64_t sid, uint32_t code, const uint8_t *reason, size_t n) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (!rt) return;
    char *r = exact_bld_dup_cstr_(reason, n);
    exact_ws_close(rt, sid, (uint16_t)code, r);
    free(r);
}
void exact_bld_ws_drop(uint64_t rt_h, uint64_t sid) {
    exact_runtime *rt = (exact_runtime *)(uintptr_t)rt_h;
    if (rt) exact_ws_drop(rt, sid);
}

uint32_t exact_bld_ws_open_header_len(uint64_t h, const uint8_t *name, size_t n_name) {
    const exact_bld_ws_open_view_ *v = (const exact_bld_ws_open_view_ *)(uintptr_t)h;
    if (!v || !v->headers) return 0u;
    char *k = exact_bld_dup_cstr_(name, n_name);
    exact_str val = exact_headers_find(v->headers, v->header_count, k);
    free(k);
    return (uint32_t)val.len;
}
void exact_bld_ws_open_header_copy(
    uint64_t h, const uint8_t *name, size_t n_name, uint8_t *dst, size_t n
) {
    const exact_bld_ws_open_view_ *v = (const exact_bld_ws_open_view_ *)(uintptr_t)h;
    if (!v || !v->headers || n == 0u) return;
    char *k = exact_bld_dup_cstr_(name, n_name);
    exact_str val = exact_headers_find(v->headers, v->header_count, k);
    free(k);
    if (val.data && n <= val.len) memcpy(dst, val.data, n);
}
uint64_t exact_bld_ws_sent_seq(uint64_t h) {
    const exact_bld_ws_sent_view_ *v = (const exact_bld_ws_sent_view_ *)(uintptr_t)h;
    return v ? v->seq : 0u;
}
bool exact_bld_ws_closed_clean(uint64_t h) {
    const exact_bld_ws_closed_view_ *v = (const exact_bld_ws_closed_view_ *)(uintptr_t)h;
    return v ? v->clean : false;
}

/* --- Unified network error kind/code & handshake refusal helpers --- */
uint32_t exact_bld_net_error_kind_name_len(uint32_t kind) {
    return (uint32_t)strlen(exact_net_error_kind_name((int)kind));
}
void exact_bld_net_error_kind_name_copy(uint32_t kind, uint8_t *dst, size_t n) {
    const char *s = exact_net_error_kind_name((int)kind);
    size_t len = strlen(s);
    if (n > 0u && n <= len) memcpy(dst, s, n);
}
uint32_t exact_bld_http_error_code_len(uint32_t kind) {
    return (uint32_t)strlen(exact_http_error_code((int)kind));
}
void exact_bld_http_error_code_copy(uint32_t kind, uint8_t *dst, size_t n) {
    const char *s = exact_http_error_code((int)kind);
    size_t len = strlen(s);
    if (n > 0u && n <= len) memcpy(dst, s, n);
}
uint32_t exact_bld_ws_error_code_len(uint32_t kind) {
    return (uint32_t)strlen(exact_ws_error_code((int)kind));
}
void exact_bld_ws_error_code_copy(uint32_t kind, uint8_t *dst, size_t n) {
    const char *s = exact_ws_error_code((int)kind);
    size_t len = strlen(s);
    if (n > 0u && n <= len) memcpy(dst, s, n);
}
bool exact_bld_ws_error_has_status(uint64_t h) {
    const exact_bld_ws_err_view_ *v = (const exact_bld_ws_err_view_ *)(uintptr_t)h;
    return v && v->err && v->err->has_status;
}
uint32_t exact_bld_ws_error_status(uint64_t h) {
    const exact_bld_ws_err_view_ *v = (const exact_bld_ws_err_view_ *)(uintptr_t)h;
    return (v && v->err && v->err->has_status) ? (uint32_t)v->err->status : 0u;
}
uint32_t exact_bld_ws_error_header_len(uint64_t h, const uint8_t *name, size_t n_name) {
    const exact_bld_ws_err_view_ *v = (const exact_bld_ws_err_view_ *)(uintptr_t)h;
    if (!v || !v->err) return 0u;
    char *nm = exact_bld_dup_cstr_(name, n_name);
    exact_str val = exact_ws_error_header(v->err, nm);
    free(nm);
    return (uint32_t)val.len;
}
void exact_bld_ws_error_header_copy(uint64_t h, const uint8_t *name, size_t n_name, uint8_t *dst, size_t n) {
    const exact_bld_ws_err_view_ *v = (const exact_bld_ws_err_view_ *)(uintptr_t)h;
    if (!v || !v->err || n == 0u) return;
    char *nm = exact_bld_dup_cstr_(name, n_name);
    exact_str val = exact_ws_error_header(v->err, nm);
    free(nm);
    if (val.data && n <= val.len) memcpy(dst, val.data, n);
}
uint32_t exact_bld_transfer_error_kind(uint64_t h) {
    const exact_transfer_reply *r = (const exact_transfer_reply *)(uintptr_t)h;
    return r ? (uint32_t)exact_transfer_error_kind(r->code) : (uint32_t)EXACT_NET_ERR_OTHER;
}
uint32_t exact_bld_transfer_error_code_len(uint64_t h) {
    const exact_transfer_reply *r = (const exact_transfer_reply *)(uintptr_t)h;
    const char *s = r ? exact_transfer_error_code(r->code) : "E_TRANSFER";
    return (uint32_t)strlen(s);
}
void exact_bld_transfer_error_code_copy(uint64_t h, uint8_t *dst, size_t n) {
    const exact_transfer_reply *r = (const exact_transfer_reply *)(uintptr_t)h;
    const char *s = r ? exact_transfer_error_code(r->code) : "E_TRANSFER";
    size_t len = strlen(s);
    if (n > 0u && n <= len) memcpy(dst, s, n);
}

#endif /* EXACT_BLOOD_NET_H */
