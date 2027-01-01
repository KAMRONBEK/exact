/* Typed C11 suite program for `http_stream` (LLP 1279 step 5b). */
#include "exact_types.h"

typedef struct {
    uint64_t stream_req;
    uint64_t wait_call;
    int wait_op; /* 1=open, 2=next, 3=rest */
    uint16_t head_status;
    char mode[64];
    size_t mode_len;
    uint8_t *acc;
    size_t acc_len;
    exact_runtime *rt;
} App;

static void on_head(
    exact_call *call, uint64_t req_id, uint16_t status,
    const exact_header *headers, size_t header_count, void *ud
) {
    (void)call; (void)req_id;
    App *st = (App *)ud;
    st->head_status = status;
    exact_str mode = exact_headers_find(headers, header_count, "x-mode");
    st->mode_len = mode.len < sizeof(st->mode) ? mode.len : 0u;
    if (st->mode_len) memcpy(st->mode, mode.data, st->mode_len);
}

static void on_chunk(
    exact_call *call, uint64_t req_id, exact_bytes bytes, bool done, void *ud
) {
    (void)call;
    App *st = (App *)ud;
    exact_call *wait = st->wait_call ? exact_call_by_id(st->rt, st->wait_call) : NULL;
    if (!wait) return;
    if (st->wait_op == 1) {
        exact_buf msg;
        exact_buf_init(&msg);
        exact_buf_fmt_u64(&msg, st->head_status);
        exact_buf_push(&msg, ':');
        if (st->mode_len) exact_buf_append(&msg, (const uint8_t *)st->mode, st->mode_len);
        exact_buf_push(&msg, ':');
        if (bytes.length) exact_buf_append(&msg, bytes.data, bytes.length);
        st->wait_call = 0u;
        exact_answer_streamOp(wait, exact_buf_as_str(&msg));
        exact_buf_free(&msg);
    } else if (st->wait_op == 2) {
        st->wait_call = 0u;
        exact_answer_streamOp(wait, exact_str_from_bytes(bytes));
    } else if (st->wait_op == 3) {
        if (bytes.length) {
            st->acc = (uint8_t *)realloc(st->acc, st->acc_len + bytes.length);
            if (!st->acc) abort();
            memcpy(st->acc + st->acc_len, bytes.data, bytes.length);
            st->acc_len += bytes.length;
        }
        if (done) {
            exact_buf msg;
            exact_buf_init(&msg);
            if (st->acc_len) exact_buf_append(&msg, st->acc, st->acc_len);
            exact_buf_cstr(&msg, ":eof");
            st->wait_call = 0u;
            exact_answer_streamOp(wait, exact_buf_as_str(&msg));
            exact_buf_free(&msg);
            free(st->acc); st->acc = NULL; st->acc_len = 0u;
        } else {
            exact_http_read(st->rt, req_id);
        }
    }
}

static void on_failed(exact_call *call, uint64_t req_id, const exact_http_error *err, void *ud) {
    (void)call; (void)req_id;
    App *st = (App *)ud;
    exact_call *wait = st->wait_call ? exact_call_by_id(st->rt, st->wait_call) : NULL;
    st->wait_call = 0u;
    if (wait) exact_fail_str(wait, exact_str_lit("E_NETWORK"), err->message);
}

static void on_whole_reply(exact_call *call, const exact_http_reply *rep, void *userdata) {
    (void)userdata;
    if (!call) return;
    if (!rep->ok) {
        exact_fail_str(call, exact_str_lit("E_NETWORK"), rep->error);
        return;
    }
    exact_buf msg;
    exact_buf_init(&msg);
    exact_buf_fmt_u64(&msg, rep->status);
    exact_buf_push(&msg, ':');
    if (rep->body.length) exact_buf_append(&msg, rep->body.data, rep->body.length);
    exact_answer_streamOp(call, exact_buf_as_str(&msg));
    exact_buf_free(&msg);
}

static void app_open(App *app, exact_runtime *rt) { app->rt = rt; }
static void app_close(App *app) { free(app->acc); }

static void streamOp(App *app, exact_call *call, exact_str op) {
    exact_runtime *rt = exact_call_runtime(call);
    if (exact_str_eq_cstr(op, "open")) {
        app->wait_call = exact_call_id(call);
        app->wait_op = 1;
        app->head_status = 0u;
        app->mode_len = 0u;
        exact_http_req req = exact_http_get("https://api.example.test/stream");
        exact_http_open_opts opts;
        memset(&opts, 0, sizeof(opts));
        opts.body_kind = EXACT_HTTP_BODY_NONE;
        opts.response_kind = EXACT_HTTP_RESPONSE_STREAM;
        exact_http_stream_cbs cbs;
        memset(&cbs, 0, sizeof(cbs));
        cbs.on_head = on_head;
        cbs.on_chunk = on_chunk;
        cbs.on_failed = on_failed;
        app->stream_req = exact_http_open(rt, EXACT_SESSION, &req, &opts, &cbs, app);
        exact_http_req_free(&req);
    } else if (exact_str_eq_cstr(op, "next")) {
        app->wait_call = exact_call_id(call);
        app->wait_op = 2;
        exact_http_read(rt, app->stream_req);
    } else if (exact_str_eq_cstr(op, "rest")) {
        app->wait_call = exact_call_id(call);
        app->wait_op = 3;
        free(app->acc); app->acc = NULL; app->acc_len = 0u;
        exact_http_read(rt, app->stream_req);
    } else {
        exact_http_req req = exact_http_get("https://api.example.test/stream");
        exact_http_send(call, &req, on_whole_reply, app);
    }
}

EXACT_EXPORT_APP(App, app_open, app_close, streamOp);
