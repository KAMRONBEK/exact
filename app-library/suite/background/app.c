/* Typed C11 suite program for `background` (LLP 1279 step 5). */
#include "exact_types.h"

typedef struct { int unused; } BgApp;

typedef struct {
    char lifetime[32];
    size_t lifetime_len;
} SchedCtx;

static void free_ctx(void *ud) { free(ud); }

static void on_registered(exact_call *call, const exact_svc_reply *rep, void *ud) {
    SchedCtx *ctx = (SchedCtx *)ud;
    if (!rep->ok) {
        free(ctx);
        exact_fail_str(call, rep->code, rep->message);
        return;
    }
    char out[64];
    memcpy(out, "scheduled:", 10u);
    memcpy(out + 10u, ctx->lifetime, ctx->lifetime_len);
    exact_str s = { out, 10u + ctx->lifetime_len };
    free(ctx);
    exact_answer_scheduleWork(call, s);
}

static void on_avail(exact_call *call, const exact_svc_reply *rep, void *ud) {
    SchedCtx *ctx = (SchedCtx *)ud;
    if (!rep->ok) {
        free(ctx);
        exact_fail_str(call, rep->code, rep->message);
        return;
    }
    exact_val_r r = { rep->meta.data, rep->meta.length, 0 };
    uint32_t n = 0;
    exact_str lt = { "", 0 };
    if (exact_val_r_list(&r, &n) && n >= 1u) {
        (void)exact_val_r_str(&r, &lt);
    }
    ctx->lifetime_len = lt.len < sizeof(ctx->lifetime) ? lt.len : sizeof(ctx->lifetime) - 1u;
    if (ctx->lifetime_len) memcpy(ctx->lifetime, lt.data, ctx->lifetime_len);

    exact_bg_register(
        call, "sync", "refresh", "bgTick", true, 5000.0, true, false,
        on_registered, free_ctx, ctx);
}

static void scheduleWork(BgApp *app, exact_call *call) {
    (void)app;
    SchedCtx *ctx = (SchedCtx *)calloc(1, sizeof(SchedCtx));
    if (!ctx) abort();
    exact_bg_send(call, EXACT_BG_AVAILABILITY, "", NULL, 0, on_avail, free_ctx, ctx);
}

static void on_read(exact_call *call, const exact_svc_reply *rep, void *ud) {
    (void)ud;
    bool found = rep->ok && rep->meta.length >= 2u
        && rep->meta.data[0] == EXACT_BOOL && rep->meta.data[1] != 0;
    if (found && rep->has_data) {
        exact_str s = { (const char *)rep->data.data, rep->data.length };
        exact_answer_readWork(call, s);
    } else {
        exact_answer_readWork(call, exact_str_lit("pending"));
    }
}

static void readWork(BgApp *app, exact_call *call) {
    (void)app;
    exact_file_send(call, EXACT_FILE_PRIVATE_READ, "bg-status.txt",
        NULL, 0, NULL, 0, on_read, NULL, NULL);
}

static void on_cancel(exact_call *call, const exact_svc_reply *rep, void *ud) {
    (void)ud;
    if (!rep->ok) {
        exact_fail_str(call, rep->code, rep->message);
        return;
    }
    exact_answer_cancelWork(call, exact_str_lit("cancelled"));
}

static void cancelWork(BgApp *app, exact_call *call) {
    (void)app;
    exact_bg_send(call, EXACT_BG_UNREGISTER, "sync", NULL, 0, on_cancel, NULL, NULL);
}

static void on_bg_write(exact_call *call, const exact_svc_reply *rep, void *ud) {
    (void)ud;
    if (!rep->ok) {
        exact_fail_str(call, rep->code, rep->message);
        return;
    }
    exact_answer_bgTick(call, exact_str_lit("done"));
}

static void bgTick(BgApp *app, exact_call *call) {
    (void)app;
    exact_file_send(call, EXACT_FILE_PRIVATE_WRITE, "bg-status.txt",
        (const uint8_t *)"bg-done", 7u, NULL, 0, on_bg_write, NULL, NULL);
}

EXACT_EXPORT(BgApp, scheduleWork, readWork, cancelWork, bgTick);
