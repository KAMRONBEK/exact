/* Typed C11 suite program for `platform` (LLP 1279 step 5c). */
#include "exact_types.h"

typedef struct { int unused; } PlatformApp;

typedef struct {
    int refs;
    uint32_t kind;
    int64_t value;
} MainCtx;

static void release_main(MainCtx *ctx) {
    if (!ctx) return;
    if (--ctx->refs == 0) free(ctx);
}

static void run_on_main(void *ud, const exact_platform_handles *handles) {
    MainCtx *ctx = (MainCtx *)ud;
    if (handles) {
        ctx->kind = handles->platform_kind;
        if (ctx->kind != EXACT_PLATFORM_WATCHOS ||
            (handles->watchos_application && handles->watchos_device)) {
            ctx->value = 42;
        }
    }
    release_main(ctx);
}

static void drop_main_ctx(void *ud) { release_main((MainCtx *)ud); }

static const char *kind_label(uint32_t k) {
    switch (k) {
        case EXACT_PLATFORM_HOSTLESS: return "hostless";
        case EXACT_PLATFORM_IOS: return "ios";
        case EXACT_PLATFORM_MACOS: return "macos";
        case EXACT_PLATFORM_ANDROID: return "android";
        case EXACT_PLATFORM_WINDOWS: return "windows";
        case EXACT_PLATFORM_LINUX: return "linux";
        case EXACT_PLATFORM_WEB: return "web";
        case EXACT_PLATFORM_WATCHOS: return "watchos";
        default: return "unknown";
    }
}

static void on_main_done(exact_call *call, const exact_svc_reply *rep, void *ud) {
    MainCtx *ctx = (MainCtx *)ud;
    if (!rep->ok) {
        exact_fail(call, "E_UNSUPPORTED", "platform main_thread failed");
    } else {
        exact_buf out;
        exact_buf_init(&out);
        exact_buf_cstr(&out, "platform:");
        exact_buf_cstr(&out, kind_label(ctx->kind));
        exact_buf_push(&out, ':');
        exact_buf_fmt_i64(&out, ctx->value);
        exact_answer_probePlatform(call, exact_buf_as_str(&out));
        exact_buf_free(&out);
    }
    release_main(ctx);
}

static void probePlatform(PlatformApp *app, exact_call *call) {
    (void)app;
    MainCtx *ctx = (MainCtx *)calloc(1, sizeof(MainCtx));
    if (!ctx) abort();
    ctx->refs = 2;
    exact_platform_main_thread(
        call, run_on_main, drop_main_ctx, ctx, on_main_done, drop_main_ctx, ctx);
}

EXACT_EXPORT(PlatformApp, probePlatform);
