/* C11 rules library answering `app-library/fixtures/net_rules.rs` (LLP 1279 step 6d). */
#include "exact_app.h"

typedef struct {
    uint64_t kept_sock;
    uint64_t open_call_id;
    uint64_t read_call_id;
    uint64_t err_call_id;
} RulesApp;

static void answer_text(exact_call *call, const char *s, size_t len) {
    exact_buf b;
    exact_buf_init(&b);
    exact_val_w_str(&b, exact_str_make_(s, len));
    exact_answer_encoded_(call, b.data, b.len);
    exact_buf_free(&b);
}

static void answer_cstr(exact_call *call, const char *s) {
    answer_text(call, s, strlen(s));
}

static void on_keep_timer(exact_call *call, uint64_t tid, void *ud) {
    (void)tid;
    (void)ud;
    if (call) answer_cstr(call, "slept");
}

static void on_ws_open(
    exact_runtime *rt, uint64_t sid, exact_str proto,
    const exact_header *hdrs, size_t hcount, void *ud
) {
    (void)proto; (void)hdrs; (void)hcount;
    RulesApp *app = (RulesApp *)ud;
    app->kept_sock = sid;
    exact_call *call = exact_call_find_(rt, app->open_call_id);
    if (call) {
        exact_timer_set(call, 3600000u, on_keep_timer, NULL, NULL);
    }
}

static void on_ws_msg(exact_runtime *rt, uint64_t sid, int kind, exact_bytes buf, void *ud) {
    (void)sid; (void)kind;
    RulesApp *app = (RulesApp *)ud;
    exact_call *call = exact_call_find_(rt, app->read_call_id);
    app->read_call_id = 0u;
    if (call) {
        answer_text(call, (const char *)buf.data, buf.length);
    }
}

static const char *rule_kind_str(int kind) {
    if (kind == EXACT_NET_ERR_HTTP_STATUS) return "http status";
    if (kind == EXACT_NET_ERR_REFUSED_BY_GRANT) return "refused by grant";
    return exact_net_error_kind_name(kind);
}

static void on_ws_failed_err(exact_runtime *rt, uint64_t sid, const exact_ws_error *err, void *ud) {
    (void)sid;
    RulesApp *app = (RulesApp *)ud;
    exact_call *call = exact_call_find_(rt, app->err_call_id);
    app->err_call_id = 0u;
    if (!call) return;
    exact_buf b;
    exact_buf_init(&b);
    exact_buf_cstr(&b, exact_ws_error_code(err->kind));
    exact_buf_push(&b, ' ');
    exact_buf_cstr(&b, rule_kind_str(err->kind));
    exact_buf_push(&b, ' ');
    exact_buf_fmt_i64(&b, err->has_status ? (int64_t)err->status : 0);
    exact_str hdr = exact_ws_error_header(err, "x-reason");
    if (hdr.len > 0u) {
        exact_buf_push(&b, ' ');
        exact_buf_append(&b, hdr.data, hdr.len);
    }
    answer_text(call, (const char *)b.data, b.len);
    exact_buf_free(&b);
}

static void on_http_failed(
    exact_call *call, uint64_t req_id, const exact_http_error *err, void *ud
) {
    (void)req_id; (void)ud;
    if (!call) return;
    exact_buf b;
    exact_buf_init(&b);
    exact_buf_cstr(&b, exact_http_error_code(err->kind));
    exact_buf_push(&b, ' ');
    exact_buf_cstr(&b, rule_kind_str(err->kind));
    answer_text(call, (const char *)b.data, b.len);
    exact_buf_free(&b);
}

static void on_transfer_reply(exact_call *call, const exact_transfer_reply *rep, void *ud) {
    (void)ud;
    if (!call) return;
    if (rep->ok) {
        answer_cstr(call, "ok");
        return;
    }
    int kind = exact_transfer_error_kind(rep->code);
    exact_buf b;
    exact_buf_init(&b);
    exact_buf_cstr(&b, exact_transfer_error_code(rep->code));
    exact_buf_push(&b, ' ');
    exact_buf_cstr(&b, rule_kind_str(kind));
    answer_text(call, (const char *)b.data, b.len);
    exact_buf_free(&b);
}

static void on_pkg_reply(exact_call *call, const exact_pkg_reply *rep, void *ud) {
    (void)ud;
    if (!call) return;
    if (!rep->ok) {
        exact_fail_str(call, rep->code, rep->message);
        return;
    }
    exact_val_r r = { rep->value.data, rep->value.length, 0u };
    exact_str tok = { NULL, 0u };
    exact_bytes out = { NULL, 0u };
    if (!exact_val_r_str(&r, &tok)
        || !exact_pkg_resolve_bytes(exact_call_runtime(call), tok, rep->views, rep->view_count, &out)) {
        exact_fail(call, "E_DECODE", "failed to decode package bytes");
        return;
    }
    answer_text(call, (const char *)out.data, out.length);
}

static bool dispatch(
    void *raw_app, exact_call *call, exact_str source,
    exact_val_r *args, const exact_view *views, size_t view_count
) {
    (void)args; (void)views; (void)view_count;
    RulesApp *app = (RulesApp *)raw_app;
    exact_runtime *rt = exact_call_runtime(call);

    if (exact_str_eq_cstr(source, "rules open and keep")) {
        app->open_call_id = exact_call_id(call);
        exact_ws_cbs cbs;
        memset(&cbs, 0, sizeof(cbs));
        cbs.on_open = on_ws_open;
        cbs.on_message = on_ws_msg;
        exact_ws_connect(rt, exact_call_id(call), "wss://chat.test/live", NULL, 0u, NULL, 0u, &cbs, app);
        return true;
    }
    if (exact_str_eq_cstr(source, "rules read kept")) {
        app->read_call_id = exact_call_id(call);
        exact_ws_read(rt, app->kept_sock, 1u);
        return true;
    }
    if (exact_str_eq_cstr(source, "rules package bytes")) {
        exact_buf a;
        exact_buf_init(&a);
        exact_val_w_list(&a, 1u);
        exact_val_w_cstr(&a, "@0");
        exact_bytes v = { (const uint8_t *)"to", 2u };
        exact_package_call(call, "@test/bytes", "send", a.data, a.len, &v, 1u, on_pkg_reply, NULL, NULL);
        exact_buf_free(&a);
        return true;
    }
    if (exact_str_eq_cstr(source, "rules http error")) {
        exact_http_req req = exact_http_get("https://api.test/");
        exact_http_open_opts opts;
        memset(&opts, 0, sizeof(opts));
        opts.body_kind = EXACT_HTTP_BODY_NONE;
        opts.response_kind = EXACT_HTTP_RESPONSE_STREAM;
        exact_http_stream_cbs cbs;
        memset(&cbs, 0, sizeof(cbs));
        cbs.on_failed = on_http_failed;
        exact_http_open(rt, exact_call_id(call), &req, &opts, &cbs, NULL);
        return true;
    }
    if (exact_str_eq_cstr(source, "rules socket error")) {
        app->err_call_id = exact_call_id(call);
        exact_ws_cbs cbs;
        memset(&cbs, 0, sizeof(cbs));
        cbs.on_failed = on_ws_failed_err;
        exact_ws_connect(rt, exact_call_id(call), "wss://chat.test/live", NULL, 0u, NULL, 0u, &cbs, app);
        return true;
    }
    if (exact_str_eq_cstr(source, "rules transfer error")) {
        exact_transfer_list(call, on_transfer_reply, NULL, NULL);
        return true;
    }
    if (exact_str_eq_cstr(source, "rules transfer notice")) {
        const exact_transfer_opts opts = {
            .upload = true,
            .id = "photos",
            .url = "https://api.test/photos",
            .file_path = "photos.zip",
            .notice_title = "Sending photos",
            .notice_body = "42 pictures",
        };
        exact_transfer_start(call, &opts, on_transfer_reply, NULL, NULL);
        return true;
    }
    return false;
}

static const exact_source_export_ RULES_SRCS[] = {
    { "rules open and keep", "" },
    { "rules read kept", "" },
    { "rules package bytes", "" },
    { "rules http error", "" },
    { "rules socket error", "" },
    { "rules transfer error", "" },
    { "rules transfer notice", "" },
};

static void *rules_open(const exact_host *host) {
    exact_hooks_ h;
    memset(&h, 0, sizeof(h));
    h.app_size = sizeof(RulesApp);
    h.dispatch = dispatch;
    return exact_rt_open_(host, h);
}

EXACT_EMIT_LIBRARY_NAMED_(
    exact_library_rules_c,
    rules_open, exact_rt_turn_, exact_rt_release_, exact_rt_close_,
    RULES_SRCS, sizeof(RULES_SRCS) / sizeof(RULES_SRCS[0]),
    NULL, NULL, NULL, 0u
);
