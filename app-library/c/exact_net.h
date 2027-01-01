/* Streaming HTTP, foreground progress, background transfers, and WebSocket helpers for C11 app
 * code (LLP 1279 step 5b). Included automatically by `exact_app.h`; shared by C, C++, Zig,
 * Laser S, and Blood so every language uses one encoder and one decoder. */
#ifndef EXACT_NET_H
#define EXACT_NET_H

#include "exact_library.h"
#include "exact_slab.h"

/* --- Unified network error kind & structured error types --- */
typedef struct {
    int kind; /* EXACT_NET_ERR_* */
    exact_str message;
} exact_http_error;

typedef struct {
    bool upload;
    uint64_t bytes_done;
    bool has_total;
    uint64_t bytes_total;
} exact_http_progress;

typedef struct {
    int kind; /* EXACT_NET_ERR_* */
    bool has_status;
    uint16_t status;
    const exact_header *headers;
    size_t header_count;
    exact_str message;
} exact_ws_error;

typedef struct {
    int body_kind; /* EXACT_HTTP_BODY_* */
    const uint8_t *body_data;
    size_t body_len;
    bool has_stream_len;
    uint64_t stream_len;
    const char *body_file_path;
    uint64_t body_file_start;
    bool has_body_file_len;
    uint64_t body_file_len;
    int response_kind; /* EXACT_HTTP_RESPONSE_* */
    const char *save_file_path;
    bool report_progress;
} exact_http_open_opts;

typedef struct {
    void (*on_head)(
        exact_call *call, uint64_t req_id, uint16_t status,
        const exact_header *headers, size_t header_count, void *userdata);
    void (*on_chunk)(
        exact_call *call, uint64_t req_id, exact_bytes chunk, bool done, void *userdata);
    void (*on_body_want)(
        exact_call *call, uint64_t req_id, size_t max_bytes, void *userdata);
    void (*on_progress)(
        exact_call *call, uint64_t req_id, const exact_http_progress *progress, void *userdata);
    void (*on_file_done)(
        exact_call *call, uint64_t req_id, uint64_t bytes_written, void *userdata);
    void (*on_failed)(
        exact_call *call, uint64_t req_id, const exact_http_error *err, void *userdata);
    exact_drop_cb on_drop;
} exact_http_stream_cbs;

typedef struct {
    exact_str id;
    exact_str direction;
    exact_str url;
    exact_str file_path;
    exact_str state;
    uint64_t bytes_done;
    bool has_total;
    uint64_t bytes_total;
    bool has_status;
    uint16_t status;
    bool has_error;
    exact_str error;
    const exact_header *headers;
    size_t header_count;
    bool has_body_b64;
    exact_str body_b64;
} exact_transfer_info;

typedef struct {
    exact_str id;
    int kind; /* EXACT_TRANSFER_EVENT_* */
    uint64_t bytes_done;
    bool has_total;
    uint64_t bytes_total;
    bool has_status;
    uint16_t status;
    bool has_error;
    exact_str error;
    const exact_header *headers;
    size_t header_count;
    bool has_body_b64;
    exact_str body_b64;
} exact_transfer_event;

typedef struct {
    bool ok;
    exact_bytes value; /* plan-encoded value valid for the turn */
    exact_str code;
    exact_str message;
} exact_transfer_reply;

/* What `exact_transfer_start` moves. A `notice_title` asks Android 14 and later for a
 * user-initiated data transfer job, which shows a progress notification with this text:
 * https://developer.android.com/develop/background-work/background-tasks/uidt */
typedef struct {
    bool upload;
    const char *id;
    const char *method; /* NULL: PUT for an upload, GET for a download */
    const char *url;
    const exact_header *headers;
    size_t header_count;
    const char *file_path;
    const char *notice_title;
    const char *notice_body;
} exact_transfer_opts;

typedef void (*exact_transfer_cb)(
    exact_call *call, const exact_transfer_reply *reply, void *userdata);
typedef void (*exact_transfer_event_cb)(
    exact_runtime *rt, const exact_transfer_event *ev, void *userdata);

typedef struct {
    void (*on_open)(
        exact_runtime *rt, uint64_t sock_id, exact_str protocol,
        const exact_header *headers, size_t header_count, void *userdata);
    void (*on_message)(
        exact_runtime *rt, uint64_t sock_id, int kind, exact_bytes payload, void *userdata);
    void (*on_sent)(
        exact_runtime *rt, uint64_t sock_id, uint64_t seq, bool ok,
        exact_str reason, void *userdata);
    void (*on_closed)(
        exact_runtime *rt, uint64_t sock_id, uint16_t code, exact_str reason,
        bool clean, void *userdata);
    void (*on_failed)(
        exact_runtime *rt, uint64_t sock_id, const exact_ws_error *err, void *userdata);
    exact_drop_cb on_drop;
} exact_ws_cbs;

typedef struct exact_net_http_stream_ {
    uint64_t call_id;
    uint64_t req_id;
    exact_http_stream_cbs cbs;
    void *userdata;
    struct exact_net_http_stream_ *next;
} exact_net_http_stream_;

typedef struct exact_net_transfer_op_ {
    uint64_t call_id;
    uint64_t req_id;
    exact_transfer_cb on_reply;
    exact_drop_cb on_drop;
    void *userdata;
    struct exact_net_transfer_op_ *next;
} exact_net_transfer_op_;

typedef struct exact_net_transfer_sub_ {
    uint64_t sub_id;
    bool dead;
    exact_transfer_event_cb on_event;
    exact_drop_cb on_drop;
    void *userdata;
    struct exact_net_transfer_sub_ *next;
} exact_net_transfer_sub_;

typedef struct exact_net_ws_ {
    uint64_t call_id;
    uint64_t sock_id;
    uint64_t next_seq;
    exact_ws_cbs cbs;
    void *userdata;
    struct exact_net_ws_ *next;
} exact_net_ws_;

struct exact_net_state_ {
    uint64_t next_transfer_sub;
    uint64_t next_socket;
    uint32_t transfer_dispatch_depth;
    exact_net_http_stream_ *streams;
    exact_net_transfer_op_ *transfer_ops;
    exact_net_transfer_sub_ *transfer_subs;
    exact_net_ws_ *sockets;
};

static inline struct exact_net_state_ *exact_net_ensure_(exact_runtime *rt) {
    if (!rt->net) {
        rt->net = (struct exact_net_state_ *)calloc(1, sizeof(struct exact_net_state_));
        if (!rt->net) abort();
    }
    return rt->net;
}

static inline const char *exact_net_error_kind_name(int kind) {
    switch (kind) {
        case EXACT_NET_ERR_TIMEOUT: return "timeout";
        case EXACT_NET_ERR_NO_CONNECTION: return "no_connection";
        case EXACT_NET_ERR_NAME_NOT_FOUND: return "name_not_found";
        case EXACT_NET_ERR_TLS: return "tls";
        case EXACT_NET_ERR_REFUSED_BY_GRANT: return "refused_by_grant";
        case EXACT_NET_ERR_CANCELLED: return "cancelled";
        case EXACT_NET_ERR_HTTP_STATUS: return "http_status";
        case EXACT_NET_ERR_INVALID_INPUT: return "invalid_input";
        case EXACT_NET_ERR_PROTOCOL: return "protocol";
        case EXACT_NET_ERR_UNSENT: return "unsent";
        default: return "other";
    }
}

static inline const char *exact_http_error_code(int kind) {
    (void)kind;
    return "E_NETWORK";
}

static inline const char *exact_ws_error_code(int kind) {
    switch (kind) {
        case EXACT_NET_ERR_TIMEOUT: return "E_TIMEOUT";
        case EXACT_NET_ERR_REFUSED_BY_GRANT: return "E_DENIED";
        case EXACT_NET_ERR_CANCELLED: return "E_CANCELLED";
        case EXACT_NET_ERR_INVALID_INPUT: return "E_INVALID";
        case EXACT_NET_ERR_PROTOCOL: return "E_PROTOCOL";
        default: return "E_SOCKET";
    }
}

static inline int exact_transfer_error_kind(exact_str code) {
    if (exact_str_eq_cstr(code, "E_ALREADY_RUNNING")
        || exact_str_eq_cstr(code, "E_INVALID")) return EXACT_NET_ERR_INVALID_INPUT;
    if (exact_str_eq_cstr(code, "E_NETWORK")) return EXACT_NET_ERR_NO_CONNECTION;
    if (exact_str_eq_cstr(code, "E_DENIED")) return EXACT_NET_ERR_REFUSED_BY_GRANT;
    if (exact_str_eq_cstr(code, "E_CANCELLED")) return EXACT_NET_ERR_CANCELLED;
    if (exact_str_eq_cstr(code, "E_TIMEOUT")) return EXACT_NET_ERR_TIMEOUT;
    return EXACT_NET_ERR_OTHER;
}

static inline const char *exact_transfer_error_code(exact_str code) {
    if (exact_str_eq_cstr(code, "E_ALREADY_RUNNING")) return "E_ALREADY_RUNNING";
    if (exact_str_eq_cstr(code, "E_UNSUPPORTED")) return "E_UNSUPPORTED";
    if (exact_str_eq_cstr(code, "E_NETWORK")) return "E_NETWORK";
    if (exact_str_eq_cstr(code, "E_DENIED")) return "E_DENIED";
    if (exact_str_eq_cstr(code, "E_INVALID")) return "E_INVALID";
    if (exact_str_eq_cstr(code, "E_CANCELLED")) return "E_CANCELLED";
    if (exact_str_eq_cstr(code, "E_TIMEOUT")) return "E_TIMEOUT";
    return "E_TRANSFER";
}

static inline exact_str exact_headers_find_(
    const exact_header *headers, size_t count, const char *name
) {
    exact_str none = { NULL, 0u };
    if (!headers || !name) return none;
    size_t n = strlen(name);
    for (size_t i = 0; i < count; i++) {
        exact_str k = headers[i].name;
        if (k.len != n) continue;
        bool eq = true;
        for (size_t j = 0; j < n; j++) {
            char a = k.data[j], b = name[j];
            if (a >= 'A' && a <= 'Z') a = (char)(a - 'A' + 'a');
            if (b >= 'A' && b <= 'Z') b = (char)(b - 'A' + 'a');
            if (a != b) { eq = false; break; }
        }
        if (eq) return headers[i].value;
    }
    return none;
}

static inline exact_str exact_headers_find(
    const exact_header *headers, size_t count, const char *name
) {
    return exact_headers_find_(headers, count, name);
}

static inline exact_str exact_http_reply_header(const exact_http_reply *reply, const char *name) {
    if (!reply) { exact_str none = { NULL, 0u }; return none; }
    return exact_headers_find_(reply->headers, reply->header_count, name);
}

static inline exact_str exact_ws_error_header(const exact_ws_error *err, const char *name) {
    if (!err) { exact_str none = { NULL, 0u }; return none; }
    return exact_headers_find_(err->headers, err->header_count, name);
}

static inline void exact_net_write_headers_(
    exact_buf *b, const exact_header *headers, size_t count
) {
    if (count > (size_t)UINT32_MAX) abort();
    exact_val_w_list(b, (uint32_t)count);
    for (size_t i = 0; i < count; i++) {
        exact_val_w_list(b, 2u);
        exact_val_w_str(b, headers[i].name);
        exact_val_w_str(b, headers[i].value);
    }
}

/* --- Whole-reply HTTP send / spawn --- */
static inline void exact_http_send_impl_(
    exact_runtime *rt, uint64_t call_id, const exact_http_req *req,
    exact_http_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    uint64_t req_id = ++rt->next_req;
    exact_pending_req_ *p = (exact_pending_req_ *)calloc(1, sizeof(exact_pending_req_));
    if (!p) abort();
    p->call_id = call_id;
    p->req_id = req_id;
    p->on_reply = on_reply;
    p->on_drop = on_drop;
    p->userdata = userdata;
    p->next = rt->reqs;
    rt->reqs = p;

    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call_id;
    item->req_id = req_id;
    item->kind = EXACT_SEND;
    exact_val_w_list(&item->record, 8u);
    exact_val_w_f64(&item->record, (double)EXACT_SEND);
    exact_val_w_f64(&item->record, (double)call_id);
    exact_val_w_f64(&item->record, (double)req_id);
    exact_val_w_str(&item->record, req->method);
    exact_val_w_str(&item->record, req->url);
    exact_net_write_headers_(&item->record, req->headers, req->header_count);
    if (req->body && req->body_len > 0) {
        item->body = (uint8_t *)malloc(req->body_len);
        if (!item->body) abort();
        memcpy(item->body, req->body, req->body_len);
        item->body_len = req->body_len;
        item->has_body = true;
    } else if (req->body != NULL) {
        item->has_body = true;
        item->body_len = 0;
    }
    item->has_timeout = req->has_timeout;
    item->timeout_ms = req->timeout_ms;
    exact_work_push_(rt, item);
}

static inline void exact_http_send_with_drop(
    exact_call *call, exact_http_req *req,
    exact_http_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    exact_http_send_impl_(call->rt, call->id, req, on_reply, on_drop, userdata);
    exact_http_req_free(req);
}

static inline void exact_http_send(
    exact_call *call, exact_http_req *req, exact_http_cb on_reply, void *userdata
) {
    exact_http_send_with_drop(call, req, on_reply, NULL, userdata);
}

static inline void exact_http_spawn(
    exact_runtime *rt, exact_http_req *req,
    exact_http_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    exact_http_send_impl_(rt, EXACT_SESSION, req, on_reply, on_drop, userdata);
    exact_http_req_free(req);
}

/* --- Streaming HTTP, incremental upload, file upload, and direct file download --- */
static inline uint64_t exact_http_open(
    exact_runtime *rt, uint64_t call_id, const exact_http_req *req,
    const exact_http_open_opts *opts, const exact_http_stream_cbs *cbs, void *userdata
) {
    struct exact_net_state_ *net = exact_net_ensure_(rt);
    uint64_t req_id = ++rt->next_req;
    exact_net_http_stream_ *st =
        (exact_net_http_stream_ *)calloc(1, sizeof(exact_net_http_stream_));
    if (!st) abort();
    st->call_id = call_id;
    st->req_id = req_id;
    if (cbs) st->cbs = *cbs;
    st->userdata = userdata;
    st->next = net->streams;
    net->streams = st;

    exact_http_open_opts d;
    memset(&d, 0, sizeof(d));
    if (opts) d = *opts;

    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call_id;
    item->req_id = req_id;
    item->kind = EXACT_HTTP_OPEN;
    exact_val_w_list(&item->record, 10u);
    exact_val_w_f64(&item->record, (double)EXACT_HTTP_OPEN);
    exact_val_w_f64(&item->record, (double)call_id);
    exact_val_w_f64(&item->record, (double)req_id);
    exact_val_w_str(&item->record, req->method);
    exact_val_w_str(&item->record, req->url);
    exact_net_write_headers_(&item->record, req->headers, req->header_count);

    exact_buf *tail_dst = &item->record;
    if (d.body_kind == EXACT_HTTP_BODY_BYTES) {
        const uint8_t *bdata = d.body_data ? d.body_data : req->body;
        size_t blen = d.body_data ? d.body_len : req->body_len;
        exact_val_w_list(&item->record, 2u);
        exact_val_w_f64(&item->record, (double)EXACT_HTTP_BODY_BYTES);
        item->has_body = true;
        item->body_len = blen;
        if (blen > 0 && bdata) {
            item->body = (uint8_t *)malloc(blen);
            if (!item->body) abort();
            memcpy(item->body, bdata, blen);
        }
        tail_dst = &item->suffix;
    } else if (d.body_kind == EXACT_HTTP_BODY_STREAM) {
        exact_val_w_list(&item->record, 2u);
        exact_val_w_f64(&item->record, (double)EXACT_HTTP_BODY_STREAM);
        if (d.has_stream_len) {
            exact_val_w_some(&item->record);
            exact_val_w_f64(&item->record, (double)d.stream_len);
        } else {
            exact_val_w_none(&item->record);
        }
    } else if (d.body_kind == EXACT_HTTP_BODY_FILE) {
        exact_val_w_list(&item->record, 4u);
        exact_val_w_f64(&item->record, (double)EXACT_HTTP_BODY_FILE);
        exact_val_w_cstr(&item->record, d.body_file_path ? d.body_file_path : "");
        exact_val_w_f64(&item->record, (double)d.body_file_start);
        if (d.has_body_file_len) {
            exact_val_w_some(&item->record);
            exact_val_w_f64(&item->record, (double)d.body_file_len);
        } else {
            exact_val_w_none(&item->record);
        }
    } else {
        exact_val_w_list(&item->record, 1u);
        exact_val_w_f64(&item->record, (double)EXACT_HTTP_BODY_NONE);
    }

    if (d.response_kind == EXACT_HTTP_RESPONSE_FILE) {
        exact_val_w_list(tail_dst, 2u);
        exact_val_w_f64(tail_dst, (double)EXACT_HTTP_RESPONSE_FILE);
        exact_val_w_cstr(tail_dst, d.save_file_path ? d.save_file_path : "");
    } else {
        exact_val_w_list(tail_dst, 1u);
        exact_val_w_f64(tail_dst, (double)EXACT_HTTP_RESPONSE_STREAM);
    }
    if (req->has_timeout) {
        exact_val_w_some(tail_dst);
        exact_val_w_f64(tail_dst, (double)req->timeout_ms);
    } else {
        exact_val_w_none(tail_dst);
    }
    exact_val_w_bool(tail_dst, d.report_progress);
    exact_work_push_(rt, item);
    return req_id;
}

static inline void exact_http_read(exact_runtime *rt, uint64_t req_id) {
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = EXACT_SESSION;
    item->req_id = req_id;
    item->kind = EXACT_HTTP_READ;
    exact_val_w_list(&item->record, 2u);
    exact_val_w_f64(&item->record, (double)EXACT_HTTP_READ);
    exact_val_w_f64(&item->record, (double)req_id);
    exact_work_push_(rt, item);
}

static inline void exact_http_body_chunk(
    exact_runtime *rt, uint64_t req_id, const uint8_t *data, size_t len, bool has_data, bool eof
) {
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = EXACT_SESSION;
    item->req_id = req_id;
    item->kind = EXACT_HTTP_BODY_CHUNK;
    exact_val_w_list(&item->record, 4u);
    exact_val_w_f64(&item->record, (double)EXACT_HTTP_BODY_CHUNK);
    exact_val_w_f64(&item->record, (double)req_id);
    if (has_data) {
        item->has_body = true;
        item->body_len = len;
        if (len > 0 && data) {
            item->body = (uint8_t *)malloc(len);
            if (!item->body) abort();
            memcpy(item->body, data, len);
        }
    }
    exact_val_w_bool(&item->suffix, eof);
    exact_work_push_(rt, item);
}

static inline void exact_net_emit_http_cancel_(exact_runtime *rt, uint64_t req_id) {
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = EXACT_SESSION;
    item->req_id = req_id;
    item->kind = EXACT_HTTP_CANCEL;
    exact_val_w_list(&item->record, 2u);
    exact_val_w_f64(&item->record, (double)EXACT_HTTP_CANCEL);
    exact_val_w_f64(&item->record, (double)req_id);
    exact_work_push_(rt, item);
}

static inline void exact_http_cancel(exact_runtime *rt, uint64_t req_id) {
    if (rt->net) {
        for (exact_net_http_stream_ **p = &rt->net->streams; *p; p = &(*p)->next) {
            if ((*p)->req_id == req_id) {
                exact_net_http_stream_ *hit = *p;
                *p = hit->next;
                if (hit->cbs.on_drop) hit->cbs.on_drop(hit->userdata);
                free(hit);
                break;
            }
        }
    }
    exact_net_emit_http_cancel_(rt, req_id);
}

/* --- Background transfers --- */
static inline uint64_t exact_transfer_op_(
    exact_runtime *rt, uint64_t call_id, int action, const char *transfer_id,
    const uint8_t *extra, size_t extra_len,
    exact_transfer_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    struct exact_net_state_ *net = exact_net_ensure_(rt);
    uint64_t req_id = ++rt->next_req;
    if (on_reply || on_drop) {
        exact_net_transfer_op_ *op =
            (exact_net_transfer_op_ *)calloc(1, sizeof(exact_net_transfer_op_));
        if (!op) abort();
        op->call_id = call_id;
        op->req_id = req_id;
        op->on_reply = on_reply;
        op->on_drop = on_drop;
        op->userdata = userdata;
        op->next = net->transfer_ops;
        net->transfer_ops = op;
    }
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call_id;
    item->req_id = req_id;
    item->kind = EXACT_TRANSFER;
    exact_val_w_list(&item->record, 6u);
    exact_val_w_f64(&item->record, (double)EXACT_TRANSFER);
    exact_val_w_f64(&item->record, (double)call_id);
    exact_val_w_f64(&item->record, (double)req_id);
    exact_val_w_f64(&item->record, (double)action);
    exact_val_w_cstr(&item->record, transfer_id ? transfer_id : "");
    if (extra && extra_len > 0) {
        exact_buf_append(&item->record, extra, extra_len);
    } else {
        exact_val_w_unit(&item->record);
    }
    exact_work_push_(rt, item);
    return req_id;
}

static inline uint64_t exact_transfer_start(
    exact_call *call, const exact_transfer_opts *opts,
    exact_transfer_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    int action = opts->upload ? EXACT_TRANSFER_START_UPLOAD : EXACT_TRANSFER_START_DOWNLOAD;
    exact_buf extra;
    exact_buf_init(&extra);
    exact_val_w_list(&extra, opts->notice_title ? 5u : 4u);
    exact_val_w_cstr(&extra, opts->method ? opts->method : (opts->upload ? "PUT" : "GET"));
    exact_val_w_cstr(&extra, opts->url ? opts->url : "");
    exact_net_write_headers_(&extra, opts->headers, opts->header_count);
    exact_val_w_cstr(&extra, opts->file_path ? opts->file_path : "");
    if (opts->notice_title) {
        exact_val_w_some(&extra);
        exact_val_w_list(&extra, 2u);
        exact_val_w_cstr(&extra, opts->notice_title);
        if (opts->notice_body) {
            exact_val_w_some(&extra);
            exact_val_w_cstr(&extra, opts->notice_body);
        } else {
            exact_val_w_none(&extra);
        }
    }
    uint64_t req_id = exact_transfer_op_(
        call->rt, call->id, action, opts->id, extra.data, extra.len,
        on_reply, on_drop, userdata);
    exact_buf_free(&extra);
    return req_id;
}

static inline uint64_t exact_transfer_list(
    exact_call *call, exact_transfer_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    return exact_transfer_op_(
        call->rt, call->id, EXACT_TRANSFER_LIST, "", NULL, 0u, on_reply, on_drop, userdata);
}

static inline uint64_t exact_transfer_status(
    exact_call *call, const char *transfer_id,
    exact_transfer_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    return exact_transfer_op_(
        call->rt, call->id, EXACT_TRANSFER_STATUS, transfer_id, NULL, 0u, on_reply, on_drop, userdata);
}

static inline uint64_t exact_transfer_cancel(
    exact_call *call, const char *transfer_id,
    exact_transfer_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    return exact_transfer_op_(
        call->rt, call->id, EXACT_TRANSFER_CANCEL, transfer_id, NULL, 0u, on_reply, on_drop, userdata);
}

static inline uint64_t exact_transfer_forget_cb(
    exact_call *call, const char *transfer_id,
    exact_transfer_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    return exact_transfer_op_(
        call->rt, call->id, EXACT_TRANSFER_FORGET, transfer_id, NULL, 0u, on_reply, on_drop, userdata);
}

static inline uint64_t exact_transfer_forget(
    exact_runtime *rt, uint64_t call_id, const char *transfer_id
) {
    return exact_transfer_op_(
        rt, call_id, EXACT_TRANSFER_FORGET, transfer_id, NULL, 0u, NULL, NULL, NULL);
}

static inline uint64_t exact_transfer_on_event(
    exact_runtime *rt, exact_transfer_event_cb cb, exact_drop_cb on_drop, void *userdata
) {
    struct exact_net_state_ *net = exact_net_ensure_(rt);
    uint64_t sub_id = ++net->next_transfer_sub;
    exact_net_transfer_sub_ *sub =
        (exact_net_transfer_sub_ *)calloc(1, sizeof(exact_net_transfer_sub_));
    if (!sub) abort();
    sub->sub_id = sub_id;
    sub->on_event = cb;
    sub->on_drop = on_drop;
    sub->userdata = userdata;
    sub->next = net->transfer_subs;
    net->transfer_subs = sub;
    return sub_id;
}

static inline void exact_transfer_off_event(exact_runtime *rt, uint64_t sub_id) {
    if (!rt->net) return;
    if (rt->net->transfer_dispatch_depth > 0u) {
        for (exact_net_transfer_sub_ *s = rt->net->transfer_subs; s; s = s->next) {
            if (!s->dead && s->sub_id == sub_id) {
                s->dead = true;
                s->on_event = NULL;
                exact_drop_cb drop = s->on_drop;
                void *ud = s->userdata;
                s->on_drop = NULL;
                s->userdata = NULL;
                if (drop) drop(ud);
                break;
            }
        }
        return;
    }
    for (exact_net_transfer_sub_ **p = &rt->net->transfer_subs; *p; p = &(*p)->next) {
        if ((*p)->sub_id == sub_id) {
            exact_net_transfer_sub_ *hit = *p;
            *p = hit->next;
            if (!hit->dead && hit->on_drop) hit->on_drop(hit->userdata);
            free(hit);
            break;
        }
    }
}

/* --- WebSockets --- */
static inline uint64_t exact_ws_connect(
    exact_runtime *rt, uint64_t call_id, const char *url,
    const exact_header *headers, size_t header_count,
    const char *const *protocols, size_t protocol_count,
    const exact_ws_cbs *cbs, void *userdata
) {
    struct exact_net_state_ *net = exact_net_ensure_(rt);
    uint64_t sock_id = ++net->next_socket;
    exact_net_ws_ *ws = (exact_net_ws_ *)calloc(1, sizeof(exact_net_ws_));
    if (!ws) abort();
    ws->call_id = call_id;
    ws->sock_id = sock_id;
    if (cbs) ws->cbs = *cbs;
    ws->userdata = userdata;
    ws->next = net->sockets;
    net->sockets = ws;

    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call_id;
    item->req_id = sock_id;
    item->kind = EXACT_WS_CONNECT;
    exact_val_w_list(&item->record, 6u);
    exact_val_w_f64(&item->record, (double)EXACT_WS_CONNECT);
    exact_val_w_f64(&item->record, (double)call_id);
    exact_val_w_f64(&item->record, (double)sock_id);
    exact_val_w_cstr(&item->record, url ? url : "");
    exact_net_write_headers_(&item->record, headers, header_count);
    if (protocol_count > (size_t)UINT32_MAX) abort();
    exact_val_w_list(&item->record, (uint32_t)protocol_count);
    for (size_t i = 0; i < protocol_count; i++) {
        exact_val_w_cstr(&item->record, protocols[i] ? protocols[i] : "");
    }
    exact_work_push_(rt, item);
    return sock_id;
}

static inline uint64_t exact_ws_send(
    exact_runtime *rt, uint64_t sock_id, int kind, const uint8_t *payload, size_t payload_len
) {
    uint64_t seq = 1u;
    if (rt->net) {
        for (exact_net_ws_ *ws = rt->net->sockets; ws; ws = ws->next) {
            if (ws->sock_id == sock_id) { seq = ++ws->next_seq; break; }
        }
    }
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = EXACT_SESSION;
    item->req_id = sock_id;
    item->ws_seq = seq;
    item->kind = EXACT_WS_SEND;
    exact_val_w_list(&item->record, 5u);
    exact_val_w_f64(&item->record, (double)EXACT_WS_SEND);
    exact_val_w_f64(&item->record, (double)sock_id);
    exact_val_w_f64(&item->record, (double)seq);
    exact_val_w_f64(&item->record, (double)kind);
    if (payload != NULL) {
        item->has_body = true;
        item->body_len = payload_len;
        if (payload_len > 0) {
            item->body = (uint8_t *)malloc(payload_len);
            if (!item->body) abort();
            memcpy(item->body, payload, payload_len);
        }
    }
    exact_work_push_(rt, item);
    return seq;
}

static inline void exact_ws_read(exact_runtime *rt, uint64_t sock_id, uint32_t credits) {
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = EXACT_SESSION;
    item->req_id = sock_id;
    item->kind = EXACT_WS_READ;
    exact_val_w_list(&item->record, 3u);
    exact_val_w_f64(&item->record, (double)EXACT_WS_READ);
    exact_val_w_f64(&item->record, (double)sock_id);
    exact_val_w_f64(&item->record, (double)credits);
    exact_work_push_(rt, item);
}

static inline void exact_net_emit_ws_close_(
    exact_runtime *rt, uint64_t sock_id, uint16_t code, const char *reason
) {
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = EXACT_SESSION;
    item->req_id = sock_id;
    item->kind = EXACT_WS_CLOSE;
    exact_val_w_list(&item->record, 4u);
    exact_val_w_f64(&item->record, (double)EXACT_WS_CLOSE);
    exact_val_w_f64(&item->record, (double)sock_id);
    exact_val_w_f64(&item->record, (double)code);
    exact_val_w_cstr(&item->record, reason ? reason : "");
    exact_work_push_(rt, item);
}

static inline void exact_ws_close(
    exact_runtime *rt, uint64_t sock_id, uint16_t code, const char *reason
) {
    exact_net_emit_ws_close_(rt, sock_id, code, reason);
}

static inline void exact_ws_drop(exact_runtime *rt, uint64_t sock_id) {
    if (rt->net) {
        for (exact_net_ws_ **p = &rt->net->sockets; *p; p = &(*p)->next) {
            if ((*p)->sock_id == sock_id) {
                exact_net_ws_ *hit = *p;
                *p = hit->next;
                if (hit->cbs.on_drop) hit->cbs.on_drop(hit->userdata);
                free(hit);
                break;
            }
        }
    }
    exact_net_emit_ws_close_(rt, sock_id, 1000u, "");
}

/* --- Safe event and value decoders --- */
static inline bool exact_net_decode_headers_(
    exact_runtime *rt, exact_val_r *r, exact_header **out_hdrs, size_t *out_count
) {
    uint32_t hcount = 0;
    if (!exact_val_r_list(r, &hcount)) return false;
    if ((size_t)hcount > SIZE_MAX / sizeof(exact_header)) return false;
    exact_header *hdrs = hcount
        ? (exact_header *)exact_arena_alloc(rt, (size_t)hcount * sizeof(exact_header))
        : NULL;
    for (uint32_t i = 0; i < hcount; i++) {
        uint32_t pair = 0;
        if (!exact_val_r_list(r, &pair) || pair != 2u
            || !exact_val_r_str(r, &hdrs[i].name)
            || !exact_val_r_str(r, &hdrs[i].value)) {
            return false;
        }
    }
    *out_hdrs = hdrs;
    *out_count = (size_t)hcount;
    return true;
}

static inline bool exact_http_read_progress_event(
    exact_val_r *r, uint64_t *req_out, exact_http_progress *out
) {
    double req_f = 0.0, dir_f = 0.0, done_f = 0.0, total_f = 0.0;
    bool has_total = false;
    if (!exact_val_r_f64(r, &req_f) || !exact_val_r_f64(r, &dir_f)
        || !exact_val_r_f64(r, &done_f) || !exact_val_r_opt_tag(r, &has_total)) {
        return false;
    }
    if (has_total && !exact_val_r_f64(r, &total_f)) return false;
    if (req_f < 0.0 || req_f >= 9e15 || done_f < 0.0 || done_f >= 9e15) return false;
    if (has_total && (total_f < 0.0 || total_f >= 9e15)) return false;
    *req_out = (uint64_t)req_f;
    out->upload = (dir_f == 0.0);
    out->bytes_done = (uint64_t)done_f;
    out->has_total = has_total;
    out->bytes_total = has_total ? (uint64_t)total_f : 0u;
    return true;
}

static inline bool exact_http_read_failed_event(
    exact_val_r *r, uint64_t *req_out, exact_http_error *out
) {
    double req_f = 0.0, kind_f = 0.0;
    exact_str why = { NULL, 0u };
    if (!exact_val_r_f64(r, &req_f) || !exact_val_r_f64(r, &kind_f)
        || !exact_val_r_str(r, &why)) {
        return false;
    }
    if (req_f < 0.0 || req_f >= 9e15 || kind_f < 0.0 || kind_f > 255.0) return false;
    *req_out = (uint64_t)req_f;
    out->kind = (int)kind_f;
    out->message = why;
    return true;
}

static inline bool exact_ws_read_failed_event(
    exact_runtime *rt, exact_val_r *r, uint64_t *sock_out, exact_ws_error *out
) {
    double sid_f = 0.0, kind_f = 0.0, status_f = 0.0;
    exact_str why = { NULL, 0u };
    bool has_status = false;
    exact_header *hdrs = NULL;
    size_t hcount = 0;
    if (!exact_val_r_f64(r, &sid_f) || !exact_val_r_f64(r, &kind_f)
        || !exact_val_r_str(r, &why) || !exact_val_r_opt_tag(r, &has_status)) {
        return false;
    }
    if (has_status && !exact_val_r_f64(r, &status_f)) return false;
    if (!exact_net_decode_headers_(rt, r, &hdrs, &hcount)) return false;
    if (sid_f < 0.0 || sid_f >= 9e15 || kind_f < 0.0 || kind_f > 255.0) return false;
    if (has_status && (status_f < 0.0 || status_f > 65535.0)) return false;
    *sock_out = (uint64_t)sid_f;
    out->kind = has_status ? EXACT_NET_ERR_HTTP_STATUS : (int)kind_f;
    out->has_status = has_status;
    out->status = has_status ? (uint16_t)status_f : 0u;
    out->headers = hdrs;
    out->header_count = hcount;
    out->message = why;
    return true;
}

static inline bool exact_transfer_decode_info(
    exact_runtime *rt, exact_val_r *r, exact_transfer_info *out
) {
    memset(out, 0, sizeof(*out));
    uint32_t n = 0u;
    double done_f = 0.0, total_f = 0.0, status_f = 0.0;
    exact_header *hdrs = NULL;
    size_t hcount = 0u;
    if (!exact_val_r_list(r, &n) || n != 11u) return false;
    if (!exact_val_r_str(r, &out->id) || !exact_val_r_str(r, &out->direction)
        || !exact_val_r_str(r, &out->url) || !exact_val_r_str(r, &out->file_path)
        || !exact_val_r_str(r, &out->state) || !exact_val_r_f64(r, &done_f)) return false;
    if (!exact_val_r_opt_tag(r, &out->has_total)) return false;
    if (out->has_total && !exact_val_r_f64(r, &total_f)) return false;
    if (!exact_val_r_opt_tag(r, &out->has_status)) return false;
    if (out->has_status && !exact_val_r_f64(r, &status_f)) return false;
    if (!exact_val_r_opt_tag(r, &out->has_error)) return false;
    if (out->has_error && !exact_val_r_str(r, &out->error)) return false;
    if (!exact_net_decode_headers_(rt, r, &hdrs, &hcount)) return false;
    if (!exact_val_r_opt_tag(r, &out->has_body_b64)) return false;
    if (out->has_body_b64 && !exact_val_r_str(r, &out->body_b64)) return false;
    out->bytes_done = done_f >= 0.0 ? (uint64_t)done_f : 0u;
    out->bytes_total = out->has_total && total_f >= 0.0 ? (uint64_t)total_f : 0u;
    out->status = out->has_status && status_f >= 0.0 && status_f <= 65535.0
        ? (uint16_t)status_f : 0u;
    out->headers = hdrs;
    out->header_count = hcount;
    return true;
}

static inline bool exact_transfer_decode_opt_info(
    exact_runtime *rt, exact_bytes encoded, bool *found, exact_transfer_info *out
) {
    exact_val_r r = { encoded.data, encoded.length, 0u };
    bool some = false;
    if (!exact_val_r_opt_tag(&r, &some)) return false;
    *found = some;
    if (!some) { memset(out, 0, sizeof(*out)); return true; }
    return exact_transfer_decode_info(rt, &r, out);
}

/* --- Internal turn hooks called by `exact_app.h` --- */
static inline void exact_net_item_extra_(
    const exact_work_item_ *item, size_t *extra_rec, size_t *extra_body
) {
    (void)extra_body;
    if (item->kind == EXACT_HTTP_OPEN && item->has_body) {
        *extra_rec += 10u;
    } else if (item->kind == EXACT_HTTP_BODY_CHUNK || item->kind == EXACT_WS_SEND) {
        *extra_rec += 12u;
    }
}

static inline void exact_net_emit_work_item_(
    exact_runtime *rt, exact_work_item_ *item, size_t *view_cap, size_t *body_bytes
) {
    if (item->kind == EXACT_HTTP_OPEN && item->has_body) {
        size_t place = exact_svc_push_body_view_(rt, item->body, item->body_len, view_cap);
        item->body = NULL;
        *body_bytes += item->body_len;
        exact_val_w_f64(&rt->out_records, (double)place);
        if (item->suffix.len > 0u) {
            exact_buf_append(&rt->out_records, item->suffix.data, item->suffix.len);
        }
    } else if (item->kind == EXACT_HTTP_BODY_CHUNK) {
        if (item->has_body) {
            exact_out_push_body_(rt, item, view_cap, body_bytes);
        } else {
            exact_val_w_none(&rt->out_records);
        }
        if (item->suffix.len > 0u) {
            exact_buf_append(&rt->out_records, item->suffix.data, item->suffix.len);
        }
    } else if (item->kind == EXACT_WS_SEND) {
        if (item->has_body) {
            exact_out_push_body_(rt, item, view_cap, body_bytes);
        } else {
            exact_val_w_none(&rt->out_records);
        }
    }
}

static inline exact_net_http_stream_ *exact_net_find_stream_(
    exact_runtime *rt, uint64_t req_id, bool remove_it
) {
    if (!rt->net) return NULL;
    for (exact_net_http_stream_ **p = &rt->net->streams; *p; p = &(*p)->next) {
        if ((*p)->req_id == req_id) {
            exact_net_http_stream_ *hit = *p;
            if (remove_it) *p = hit->next;
            return hit;
        }
    }
    return NULL;
}

static inline exact_net_ws_ *exact_net_find_ws_(
    exact_runtime *rt, uint64_t sock_id, bool remove_it
) {
    if (!rt->net) return NULL;
    for (exact_net_ws_ **p = &rt->net->sockets; *p; p = &(*p)->next) {
        if ((*p)->sock_id == sock_id) {
            exact_net_ws_ *hit = *p;
            if (remove_it) *p = hit->next;
            return hit;
        }
    }
    return NULL;
}

static inline bool exact_net_refuse_wasm_(exact_runtime *rt, exact_work_item_ *item) {
    if (item->kind == EXACT_HTTP_OPEN || item->kind == EXACT_HTTP_BODY_CHUNK) {
        exact_net_http_stream_ *hit = exact_net_find_stream_(rt, item->req_id, true);
        if (!hit) return false;
        exact_call *c = hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
        exact_http_error err = {
            EXACT_NET_ERR_INVALID_INPUT,
            exact_str_lit("WebAssembly memory limit: payload exceeds 16 MiB batch limit"),
        };
        if (hit->cbs.on_failed && (hit->call_id == EXACT_SESSION || c)) {
            hit->cbs.on_failed(c, hit->req_id, &err, hit->userdata);
        } else if (hit->cbs.on_drop) {
            hit->cbs.on_drop(hit->userdata);
        }
        free(hit);
        return true;
    }
    if (item->kind == EXACT_TRANSFER && rt->net) {
        for (exact_net_transfer_op_ **p = &rt->net->transfer_ops; *p; p = &(*p)->next) {
            if ((*p)->req_id == item->req_id) {
                exact_net_transfer_op_ *hit = *p;
                *p = hit->next;
                exact_call *c =
                    hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
                exact_transfer_reply rep;
                memset(&rep, 0, sizeof(rep));
                rep.ok = false;
                rep.code = exact_str_lit("E_TOO_LARGE");
                rep.message = exact_str_lit(
                    "WebAssembly memory limit: payload exceeds 16 MiB batch limit");
                if (hit->on_reply && (hit->call_id == EXACT_SESSION || c)) {
                    hit->on_reply(c, &rep, hit->userdata);
                } else if (hit->on_drop) {
                    hit->on_drop(hit->userdata);
                }
                free(hit);
                return true;
            }
        }
    }
    if (item->kind == EXACT_WS_SEND) {
        exact_net_ws_ *ws = exact_net_find_ws_(rt, item->req_id, false);
        if (ws && ws->cbs.on_sent) {
            ws->cbs.on_sent(
                rt, ws->sock_id, item->ws_seq, false,
                exact_str_lit("WebAssembly memory limit: payload exceeds 16 MiB batch limit"),
                ws->userdata);
        }
        return ws != NULL;
    }
    return false;
}

static inline void exact_net_drop_call_(exact_runtime *rt, uint64_t call_id) {
    if (!rt->net) return;
    for (;;) {
        exact_net_http_stream_ *d = NULL;
        for (exact_net_http_stream_ **p = &rt->net->streams; *p; p = &(*p)->next) {
            if ((*p)->call_id == call_id) { d = *p; *p = d->next; break; }
        }
        if (!d) break;
        exact_net_emit_http_cancel_(rt, d->req_id);
        if (d->cbs.on_drop) d->cbs.on_drop(d->userdata);
        free(d);
    }
    for (;;) {
        exact_net_transfer_op_ *d = NULL;
        for (exact_net_transfer_op_ **p = &rt->net->transfer_ops; *p; p = &(*p)->next) {
            if ((*p)->call_id == call_id) { d = *p; *p = d->next; break; }
        }
        if (!d) break;
        if (d->on_drop) d->on_drop(d->userdata);
        free(d);
    }
    for (;;) {
        exact_net_ws_ *d = NULL;
        for (exact_net_ws_ **p = &rt->net->sockets; *p; p = &(*p)->next) {
            if ((*p)->call_id == call_id) { d = *p; *p = d->next; break; }
        }
        if (!d) break;
        exact_net_emit_ws_close_(rt, d->sock_id, 1000u, "");
        if (d->cbs.on_drop) d->cbs.on_drop(d->userdata);
        free(d);
    }
}

static inline void exact_net_close_(exact_runtime *rt) {
    if (!rt->net) return;
    while (rt->net->streams || rt->net->transfer_ops
        || rt->net->transfer_subs || rt->net->sockets) {
        while (rt->net->streams) {
            exact_net_http_stream_ *s = rt->net->streams;
            rt->net->streams = s->next;
            if (s->cbs.on_drop) s->cbs.on_drop(s->userdata);
            free(s);
        }
        while (rt->net->transfer_ops) {
            exact_net_transfer_op_ *op = rt->net->transfer_ops;
            rt->net->transfer_ops = op->next;
            if (op->on_drop) op->on_drop(op->userdata);
            free(op);
        }
        while (rt->net->transfer_subs) {
            exact_net_transfer_sub_ *sub = rt->net->transfer_subs;
            rt->net->transfer_subs = sub->next;
            if (!sub->dead && sub->on_drop) sub->on_drop(sub->userdata);
            free(sub);
        }
        while (rt->net->sockets) {
            exact_net_ws_ *ws = rt->net->sockets;
            rt->net->sockets = ws->next;
            if (ws->cbs.on_drop) ws->cbs.on_drop(ws->userdata);
            free(ws);
        }
    }
    free(rt->net);
    rt->net = NULL;
}

static inline int exact_net_handle_event_(
    exact_runtime *rt, const exact_batch *events, int kind, uint32_t fields, exact_val_r *r
) {
    if (kind == EXACT_HTTP_HEAD && fields == 4u) {
        double req_f = 0.0, status_f = 0.0;
        exact_header *hdrs = NULL;
        size_t hcount = 0u;
        if (!exact_val_r_f64(r, &req_f) || !exact_val_r_f64(r, &status_f)
            || !exact_net_decode_headers_(rt, r, &hdrs, &hcount)) return -1;
        exact_net_http_stream_ *st = exact_net_find_stream_(rt, (uint64_t)req_f, false);
        if (!st) return 2;
        exact_call *c = st->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, st->call_id);
        if (st->cbs.on_head && (st->call_id == EXACT_SESSION || c)) {
            st->cbs.on_head(c, st->req_id, (uint16_t)status_f, hdrs, hcount, st->userdata);
        }
        return 1;
    }
    if (kind == EXACT_HTTP_CHUNK && fields == 4u) {
        double req_f = 0.0, place_f = 0.0;
        bool has_b = false, done = false;
        if (!exact_val_r_f64(r, &req_f) || !exact_val_r_opt_tag(r, &has_b)) return -1;
        if (has_b && (!exact_val_r_f64(r, &place_f) || (size_t)place_f >= events->view_count)) {
            return -1;
        }
        if (!exact_val_r_bool(r, &done)) return -1;
        exact_net_http_stream_ *st = exact_net_find_stream_(rt, (uint64_t)req_f, done);
        if (!st) return 2;
        exact_bytes chunk = { NULL, 0u };
        if (has_b) chunk = exact_view_bytes(rt, &events->views[(size_t)place_f]);
        exact_call *c = st->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, st->call_id);
        if (st->cbs.on_chunk && (st->call_id == EXACT_SESSION || c)) {
            st->cbs.on_chunk(c, st->req_id, chunk, done, st->userdata);
        } else if (done && st->cbs.on_drop) {
            st->cbs.on_drop(st->userdata);
        }
        if (done) free(st);
        return 1;
    }
    if (kind == EXACT_HTTP_BODY_WANT && fields == 3u) {
        double req_f = 0.0, max_f = 0.0;
        if (!exact_val_r_f64(r, &req_f) || !exact_val_r_f64(r, &max_f)) return -1;
        exact_net_http_stream_ *st = exact_net_find_stream_(rt, (uint64_t)req_f, false);
        if (!st) return 2;
        exact_call *c = st->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, st->call_id);
        if (st->cbs.on_body_want && (st->call_id == EXACT_SESSION || c)) {
            st->cbs.on_body_want(
                c, st->req_id, max_f > 0.0 ? (size_t)max_f : 0u, st->userdata);
        }
        return 1;
    }
    if (kind == EXACT_HTTP_PROGRESS && fields == 5u) {
        uint64_t req_id = 0u;
        exact_http_progress prog;
        memset(&prog, 0, sizeof(prog));
        if (!exact_http_read_progress_event(r, &req_id, &prog)) return -1;
        exact_net_http_stream_ *st = exact_net_find_stream_(rt, req_id, false);
        if (!st) return 2;
        exact_call *c = st->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, st->call_id);
        if (st->cbs.on_progress && (st->call_id == EXACT_SESSION || c)) {
            st->cbs.on_progress(c, st->req_id, &prog, st->userdata);
        }
        return 1;
    }
    if (kind == EXACT_HTTP_FILE_DONE && fields == 3u) {
        double req_f = 0.0, written_f = 0.0;
        if (!exact_val_r_f64(r, &req_f) || !exact_val_r_f64(r, &written_f)) return -1;
        exact_net_http_stream_ *st = exact_net_find_stream_(rt, (uint64_t)req_f, true);
        if (!st) return 2;
        exact_call *c = st->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, st->call_id);
        if (st->cbs.on_file_done && (st->call_id == EXACT_SESSION || c)) {
            st->cbs.on_file_done(
                c, st->req_id, written_f > 0.0 ? (uint64_t)written_f : 0u, st->userdata);
        } else if (st->cbs.on_drop) {
            st->cbs.on_drop(st->userdata);
        }
        free(st);
        return 1;
    }
    if (kind == EXACT_HTTP_FAILED && fields == 4u) {
        uint64_t req_id = 0u;
        exact_http_error err;
        memset(&err, 0, sizeof(err));
        if (!exact_http_read_failed_event(r, &req_id, &err)) return -1;
        exact_net_http_stream_ *st = exact_net_find_stream_(rt, req_id, true);
        if (!st) return 2;
        exact_call *c = st->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, st->call_id);
        if (st->cbs.on_failed && (st->call_id == EXACT_SESSION || c)) {
            st->cbs.on_failed(c, st->req_id, &err, st->userdata);
        } else if (st->cbs.on_drop) {
            st->cbs.on_drop(st->userdata);
        }
        free(st);
        return 1;
    }
    if (kind == EXACT_TRANSFER_RESULT && fields == 6u) {
        double req_f = 0.0;
        bool ok = false;
        exact_str code = { NULL, 0u }, msg = { NULL, 0u };
        if (!exact_val_r_f64(r, &req_f) || !exact_val_r_bool(r, &ok)) return -1;
        size_t val_start = r->pos;
        if (!exact_val_r_skip(r)) return -1;
        size_t val_end = r->pos;
        if (!exact_val_r_str(r, &code) || !exact_val_r_str(r, &msg)) return -1;
        exact_net_transfer_op_ *hit = NULL;
        if (rt->net) {
            for (exact_net_transfer_op_ **p = &rt->net->transfer_ops; *p; p = &(*p)->next) {
                if ((*p)->req_id == (uint64_t)req_f) { hit = *p; *p = hit->next; break; }
            }
        }
        if (!hit) return 2;
        exact_call *c = hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
        if (hit->on_reply && (hit->call_id == EXACT_SESSION || c)) {
            exact_transfer_reply rep;
            memset(&rep, 0, sizeof(rep));
            rep.ok = ok;
            rep.value.data = r->data + val_start;
            rep.value.length = val_end - val_start;
            rep.code = code;
            rep.message = msg;
            hit->on_reply(c, &rep, hit->userdata);
        } else if (hit->on_drop) {
            hit->on_drop(hit->userdata);
        }
        free(hit);
        return 1;
    }
    if (kind == EXACT_TRANSFER_EVENT && fields == 9u) {
        exact_transfer_event ev;
        memset(&ev, 0, sizeof(ev));
        double ek_f = 0.0, done_f = 0.0, total_f = 0.0, status_f = 0.0;
        exact_header *hdrs = NULL;
        size_t hcount = 0u;
        if (!exact_val_r_str(r, &ev.id) || !exact_val_r_f64(r, &ek_f)
            || !exact_val_r_f64(r, &done_f) || !exact_val_r_opt_tag(r, &ev.has_total)) return -1;
        if (ev.has_total && !exact_val_r_f64(r, &total_f)) return -1;
        if (!exact_val_r_opt_tag(r, &ev.has_status)) return -1;
        if (ev.has_status && !exact_val_r_f64(r, &status_f)) return -1;
        if (!exact_val_r_opt_tag(r, &ev.has_error)) return -1;
        if (ev.has_error && !exact_val_r_str(r, &ev.error)) return -1;
        if (!exact_net_decode_headers_(rt, r, &hdrs, &hcount)) return -1;
        if (!exact_val_r_opt_tag(r, &ev.has_body_b64)) return -1;
        if (ev.has_body_b64 && !exact_val_r_str(r, &ev.body_b64)) return -1;
        ev.kind = (int)ek_f;
        ev.bytes_done = done_f >= 0.0 ? (uint64_t)done_f : 0u;
        ev.bytes_total = ev.has_total && total_f >= 0.0 ? (uint64_t)total_f : 0u;
        ev.status = ev.has_status && status_f >= 0.0 && status_f <= 65535.0
            ? (uint16_t)status_f : 0u;
        ev.headers = hdrs;
        ev.header_count = hcount;
        if (!rt->net || !rt->net->transfer_subs) return 2;
        uint64_t max_sub_id = rt->net->next_transfer_sub;
        rt->net->transfer_dispatch_depth++;
        for (exact_net_transfer_sub_ *s = rt->net->transfer_subs; s; s = s->next) {
            if (!s->dead && s->sub_id <= max_sub_id && s->on_event) {
                s->on_event(rt, &ev, s->userdata);
            }
        }
        rt->net->transfer_dispatch_depth--;
        if (rt->net->transfer_dispatch_depth == 0u) {
            for (exact_net_transfer_sub_ **p = &rt->net->transfer_subs; *p; ) {
                if ((*p)->dead) {
                    exact_net_transfer_sub_ *d = *p;
                    *p = d->next;
                    free(d);
                } else {
                    p = &(*p)->next;
                }
            }
        }
        return 1;
    }
    if (kind == EXACT_WS_OPENED && fields == 4u) {
        double sid_f = 0.0;
        exact_str proto = { NULL, 0u };
        exact_header *hdrs = NULL;
        size_t hcount = 0u;
        if (!exact_val_r_f64(r, &sid_f) || !exact_val_r_str(r, &proto)
            || !exact_net_decode_headers_(rt, r, &hdrs, &hcount)) return -1;
        exact_net_ws_ *ws = exact_net_find_ws_(rt, (uint64_t)sid_f, false);
        if (!ws) return 2;
        ws->call_id = EXACT_SESSION;
        if (ws->cbs.on_open) ws->cbs.on_open(rt, ws->sock_id, proto, hdrs, hcount, ws->userdata);
        return 1;
    }
    if (kind == EXACT_WS_MESSAGE && fields == 4u) {
        double sid_f = 0.0, mk_f = 0.0, place_f = 0.0;
        bool has_p = false;
        if (!exact_val_r_f64(r, &sid_f) || !exact_val_r_f64(r, &mk_f)
            || !exact_val_r_opt_tag(r, &has_p)) return -1;
        if (has_p && (!exact_val_r_f64(r, &place_f) || (size_t)place_f >= events->view_count)) {
            return -1;
        }
        exact_net_ws_ *ws = exact_net_find_ws_(rt, (uint64_t)sid_f, false);
        if (!ws) return 2;
        exact_bytes payload = { NULL, 0u };
        if (has_p) payload = exact_view_bytes(rt, &events->views[(size_t)place_f]);
        if (ws->cbs.on_message) {
            ws->cbs.on_message(rt, ws->sock_id, (int)mk_f, payload, ws->userdata);
        }
        return 1;
    }
    if (kind == EXACT_WS_SENT && fields == 5u) {
        double sid_f = 0.0, seq_f = 0.0;
        bool ok = false;
        exact_str reason = { NULL, 0u };
        if (!exact_val_r_f64(r, &sid_f) || !exact_val_r_f64(r, &seq_f)
            || !exact_val_r_bool(r, &ok) || !exact_val_r_str(r, &reason)) return -1;
        exact_net_ws_ *ws = exact_net_find_ws_(rt, (uint64_t)sid_f, false);
        if (!ws) return 2;
        if (ws->cbs.on_sent) {
            ws->cbs.on_sent(rt, ws->sock_id, (uint64_t)seq_f, ok, reason, ws->userdata);
        }
        return 1;
    }
    if (kind == EXACT_WS_CLOSED && fields == 5u) {
        double sid_f = 0.0, code_f = 0.0;
        exact_str reason = { NULL, 0u };
        bool clean = false;
        if (!exact_val_r_f64(r, &sid_f) || !exact_val_r_f64(r, &code_f)
            || !exact_val_r_str(r, &reason) || !exact_val_r_bool(r, &clean)) return -1;
        exact_net_ws_ *ws = exact_net_find_ws_(rt, (uint64_t)sid_f, true);
        if (!ws) return 2;
        if (ws->cbs.on_closed) {
            ws->cbs.on_closed(rt, ws->sock_id, (uint16_t)code_f, reason, clean, ws->userdata);
        } else if (ws->cbs.on_drop) {
            ws->cbs.on_drop(ws->userdata);
        }
        free(ws);
        return 1;
    }
    if (kind == EXACT_WS_FAILED && fields == 6u) {
        uint64_t sid = 0u;
        exact_ws_error err;
        memset(&err, 0, sizeof(err));
        if (!exact_ws_read_failed_event(rt, r, &sid, &err)) return -1;
        exact_net_ws_ *ws = exact_net_find_ws_(rt, sid, true);
        if (!ws) return 2;
        if (ws->cbs.on_failed) {
            ws->cbs.on_failed(rt, ws->sock_id, &err, ws->userdata);
        } else if (ws->cbs.on_drop) {
            ws->cbs.on_drop(ws->userdata);
        }
        free(ws);
        return 1;
    }
    return 0;
}

#endif /* EXACT_NET_H */
