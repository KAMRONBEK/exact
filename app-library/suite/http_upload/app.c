/* Typed C11 suite program for `http_upload` (LLP 1279 step 5b). */
#include "exact_types.h"

static const uint8_t PART_A[] = "{\"part\":\"A-";
static const uint8_t PART_B[] = "B\"}";
static const uint8_t FILE_DATA[] = "{\"v\":123456}";

typedef struct { int unused; } App;

typedef struct {
    int stream_step;
    uint16_t status;
    uint64_t dl_written;
    exact_buf acc;
} UploadCtx;

static void free_ctx(void *ud) {
    UploadCtx *ctx = (UploadCtx *)ud;
    if (!ctx) return;
    exact_buf_free(&ctx->acc);
    free(ctx);
}

static void on_body_want(exact_call *call, uint64_t req_id, size_t max_bytes, void *ud) {
    (void)max_bytes;
    UploadCtx *ctx = (UploadCtx *)ud;
    exact_runtime *rt = exact_call_runtime(call);
    if (ctx->stream_step == 0) {
        ctx->stream_step = 1;
        exact_http_body_chunk(rt, req_id, PART_A, 11u, true, false);
    } else if (ctx->stream_step == 1) {
        ctx->stream_step = 2;
        exact_http_body_chunk(rt, req_id, PART_B, 3u, true, true);
    }
}

static void on_head(
    exact_call *call, uint64_t req_id, uint16_t status,
    const exact_header *headers, size_t header_count, void *ud
) {
    (void)call; (void)req_id; (void)headers; (void)header_count;
    ((UploadCtx *)ud)->status = status;
}

static void on_chunk(exact_call *call, uint64_t req_id, exact_bytes bytes, bool done, void *ud) {
    UploadCtx *ctx = (UploadCtx *)ud;
    if (bytes.length) exact_buf_append(&ctx->acc, bytes.data, bytes.length);
    if (done) {
        exact_buf msg;
        exact_buf_init(&msg);
        exact_buf_fmt_u64(&msg, ctx->status);
        exact_buf_push(&msg, ':');
        if (ctx->acc.len) exact_buf_append(&msg, ctx->acc.data, ctx->acc.len);
        exact_answer_uploadOp(call, exact_buf_as_str(&msg));
        exact_buf_free(&msg);
        free_ctx(ctx);
    } else {
        exact_http_read(exact_call_runtime(call), req_id);
    }
}

static void on_failed(exact_call *call, uint64_t req_id, const exact_http_error *err, void *ud) {
    (void)req_id;
    free_ctx(ud);
    exact_fail_str(call, exact_str_lit("E_NETWORK"), err->message);
}

static void on_dl_read(exact_call *call, const exact_svc_reply *rep, void *ud) {
    UploadCtx *ctx = (UploadCtx *)ud;
    if (!rep->ok) {
        free_ctx(ctx);
        exact_fail_str(call, rep->code, rep->message);
        return;
    }
    exact_buf msg;
    exact_buf_init(&msg);
    exact_buf_fmt_u64(&msg, ctx->dl_written);
    exact_buf_push(&msg, ':');
    if (rep->has_data && rep->data.length) exact_buf_append(&msg, rep->data.data, rep->data.length);
    exact_answer_uploadOp(call, exact_buf_as_str(&msg));
    exact_buf_free(&msg);
    free_ctx(ctx);
}

static void on_file_done(exact_call *call, uint64_t req_id, uint64_t written, void *ud) {
    (void)req_id;
    UploadCtx *ctx = (UploadCtx *)ud;
    ctx->dl_written = written;
    exact_file_send(
        call, EXACT_FILE_PRIVATE_READ, "saved.txt", NULL, 0u, NULL, 0u,
        on_dl_read, free_ctx, ctx);
}

static void on_file_written(exact_call *call, const exact_svc_reply *rep, void *ud) {
    UploadCtx *ctx = (UploadCtx *)ud;
    if (!rep->ok) {
        free_ctx(ctx);
        exact_fail_str(call, rep->code, rep->message);
        return;
    }
    exact_http_req req = exact_http_put("https://api.example.test/file-up");
    exact_http_open_opts opts;
    memset(&opts, 0, sizeof(opts));
    opts.body_kind = EXACT_HTTP_BODY_FILE;
    opts.body_file_path = "up.txt";
    opts.response_kind = EXACT_HTTP_RESPONSE_STREAM;
    exact_http_stream_cbs cbs;
    memset(&cbs, 0, sizeof(cbs));
    cbs.on_head = on_head;
    cbs.on_chunk = on_chunk;
    cbs.on_failed = on_failed;
    cbs.on_drop = free_ctx;
    exact_http_open(exact_call_runtime(call), exact_call_id(call), &req, &opts, &cbs, ctx);
    exact_http_req_free(&req);
}

static void uploadOp(App *app, exact_call *call, exact_str op) {
    (void)app;
    UploadCtx *ctx = (UploadCtx *)calloc(1, sizeof(UploadCtx));
    if (!ctx) abort();
    exact_buf_init(&ctx->acc);
    exact_http_stream_cbs cbs;
    memset(&cbs, 0, sizeof(cbs));
    cbs.on_head = on_head;
    cbs.on_chunk = on_chunk;
    cbs.on_failed = on_failed;
    cbs.on_drop = free_ctx;
    if (exact_str_eq_cstr(op, "stream")) {
        exact_http_req req = exact_http_post("https://api.example.test/stream-up");
        exact_http_open_opts opts;
        memset(&opts, 0, sizeof(opts));
        opts.body_kind = EXACT_HTTP_BODY_STREAM;
        opts.response_kind = EXACT_HTTP_RESPONSE_STREAM;
        cbs.on_body_want = on_body_want;
        exact_http_open(exact_call_runtime(call), exact_call_id(call), &req, &opts, &cbs, ctx);
        exact_http_req_free(&req);
    } else if (exact_str_eq_cstr(op, "file")) {
        exact_file_send(
            call, EXACT_FILE_PRIVATE_WRITE, "up.txt", FILE_DATA, 12u, NULL, 0u,
            on_file_written, free_ctx, ctx);
    } else if (exact_str_eq_cstr(op, "range")) {
        exact_http_req req = exact_http_put("https://api.example.test/range-up");
        exact_http_open_opts opts;
        memset(&opts, 0, sizeof(opts));
        opts.body_kind = EXACT_HTTP_BODY_FILE;
        opts.body_file_path = "up.txt";
        opts.body_file_start = 5u;
        opts.has_body_file_len = true;
        opts.body_file_len = 6u;
        opts.response_kind = EXACT_HTTP_RESPONSE_STREAM;
        exact_http_open(exact_call_runtime(call), exact_call_id(call), &req, &opts, &cbs, ctx);
        exact_http_req_free(&req);
    } else {
        exact_http_req req = exact_http_get("https://api.example.test/download");
        exact_http_open_opts opts;
        memset(&opts, 0, sizeof(opts));
        opts.body_kind = EXACT_HTTP_BODY_NONE;
        opts.response_kind = EXACT_HTTP_RESPONSE_FILE;
        opts.save_file_path = "saved.txt";
        cbs.on_file_done = on_file_done;
        exact_http_open(exact_call_runtime(call), exact_call_id(call), &req, &opts, &cbs, ctx);
        exact_http_req_free(&req);
    }
}

EXACT_EXPORT(App, uploadOp);
