/* Typed C11 suite program for `websocket` (LLP 1279 step 5b). */
#include "exact_types.h"

static const uint8_t MSG_OUT[] = "ping-from-app";

typedef struct {
    uint64_t live_sock;
    uint64_t denied_sock;
    uint64_t wait_call;
    int op; /* 1=open, 2=exchange, 3=close, 4=denied */
    char proto[64];
    size_t proto_len;
} App;

static void on_ws_open(
    exact_runtime *rt, uint64_t sock_id, exact_str proto,
    const exact_header *headers, size_t header_count, void *ud
) {
    (void)headers; (void)header_count;
    App *st = (App *)ud;
    if (sock_id == st->live_sock && st->op == 1) {
        st->proto_len = proto.len < sizeof(st->proto) ? proto.len : 0u;
        if (st->proto_len) memcpy(st->proto, proto.data, st->proto_len);
        exact_ws_read(rt, sock_id, 1u);
    }
}

static void on_ws_message(
    exact_runtime *rt, uint64_t sock_id, int kind, exact_bytes buf, void *ud
) {
    (void)kind;
    App *st = (App *)ud;
    if (sock_id != st->live_sock || !st->wait_call) return;
    exact_call *call = exact_call_by_id(rt, st->wait_call);
    st->wait_call = 0u;
    if (!call) return;
    if (st->op == 1) {
        exact_buf msg;
        exact_buf_init(&msg);
        if (st->proto_len) exact_buf_append(&msg, (const uint8_t *)st->proto, st->proto_len);
        exact_buf_push(&msg, ':');
        if (buf.length) exact_buf_append(&msg, buf.data, buf.length);
        exact_answer_wsOp(call, exact_buf_as_str(&msg));
        exact_buf_free(&msg);
    } else if (st->op == 2) {
        exact_answer_wsOp(call, exact_str_from_bytes(buf));
    }
}

static void on_ws_closed(
    exact_runtime *rt, uint64_t sock_id, uint16_t code, exact_str reason, bool clean, void *ud
) {
    (void)clean;
    App *st = (App *)ud;
    if (sock_id != st->live_sock || st->op != 3 || !st->wait_call) return;
    exact_call *call = exact_call_by_id(rt, st->wait_call);
    st->wait_call = 0u;
    if (!call) return;
    exact_buf msg;
    exact_buf_init(&msg);
    exact_buf_cstr(&msg, "closed:");
    exact_buf_fmt_u64(&msg, code);
    exact_buf_push(&msg, ':');
    if (reason.len) exact_buf_append(&msg, (const uint8_t *)reason.data, reason.len);
    exact_answer_wsOp(call, exact_buf_as_str(&msg));
    exact_buf_free(&msg);
}

static void on_ws_failed(exact_runtime *rt, uint64_t sock_id, const exact_ws_error *err, void *ud) {
    App *st = (App *)ud;
    exact_call *call = st->wait_call ? exact_call_by_id(rt, st->wait_call) : NULL;
    st->wait_call = 0u;
    if (!call) return;
    if (sock_id == st->denied_sock && st->op == 4) {
        exact_answer_wsOp(call, exact_str_lit("denied"));
    } else {
        exact_fail_str(call, exact_str_lit("E_SOCKET"), err->message);
    }
}

static void wsOp(App *app, exact_call *call, exact_str op) {
    exact_runtime *rt = exact_call_runtime(call);
    app->wait_call = exact_call_id(call);
    exact_ws_cbs cbs;
    memset(&cbs, 0, sizeof(cbs));
    cbs.on_open = on_ws_open;
    cbs.on_message = on_ws_message;
    cbs.on_closed = on_ws_closed;
    cbs.on_failed = on_ws_failed;
    if (exact_str_eq_cstr(op, "open")) {
        app->op = 1;
        const char *protos[1] = { "chat.v1" };
        app->live_sock = exact_ws_connect(
            rt, EXACT_SESSION, "wss://chat.example.test/live", NULL, 0u, protos, 1u, &cbs, app);
    } else if (exact_str_eq_cstr(op, "exchange")) {
        app->op = 2;
        exact_ws_send(rt, app->live_sock, EXACT_WS_TEXT, MSG_OUT, 13u);
        exact_ws_read(rt, app->live_sock, 1u);
    } else if (exact_str_eq_cstr(op, "close")) {
        app->op = 3;
        exact_ws_close(rt, app->live_sock, 4001u, "done");
    } else {
        app->op = 4;
        app->denied_sock = exact_ws_connect(
            rt, EXACT_SESSION, "wss://evil.example.test/nope", NULL, 0u, NULL, 0u, &cbs, app);
    }
}

EXACT_EXPORT(App, wsOp);
