/* Shared native C11 ABI shim for Kotlin/Native app libraries on macOS, iOS, watchOS, Linux, and
 * Windows (LLP 1279 D1, D2, D6).
 *
 * Included by generated `exact_kotlin_native_entry.c` (exporting `exact_library_kotlin`) and by
 * native fixture tests. Holds zero process-wide mutable state (P12): every open session owns its
 * own `exact_kn_session_t` and `StableRef<NativeSession>`. */
#if !defined(_WIN32)
#ifndef _POSIX_C_SOURCE
#define _POSIX_C_SOURCE 200809L
#endif
#ifndef _XOPEN_SOURCE
#define _XOPEN_SOURCE 700
#endif
#endif

#include "exact_library.h"

#include <math.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <io.h>
#include <malloc.h>
#include <windows.h>
#else
#include <pthread.h>
#include <sched.h>
#include <time.h>
#include <unistd.h>
#endif

#define KN_OUT_SHRINK_THRESHOLD 262144u

/* Symbols exported by `app-library/kotlin/src/native/Platform.kt` (`@CName`). */
extern void exact_kn_init_ops(const void *const *ops);
extern int32_t exact_kn_turn(
    void *kt_session,
    const uint8_t *records_data,
    int64_t records_len,
    const uint64_t *view_handles,
    const uint8_t *const *view_ptrs,
    const int64_t *view_lens,
    int32_t view_count,
    void *c_session
);
extern void exact_kn_close(void *kt_session);
/* A closure for the main thread can outlive the close. It then finds nothing to run. */
extern void exact_kn_free(void *kt_session);
extern void exact_kn_invoke_main(
    void *kt_session,
    int64_t closure_id,
    int32_t platform_kind,
    void *ios_window_scene,
    void *ios_window,
    void *ios_view_controller,
    void *macos_window,
    void *windows_hwnd,
    void *linux_gtk_window,
    void *watchos_application,
    void *watchos_device
);
extern void exact_kn_drop_main(void *kt_session, int64_t closure_id);

/* Reference-counted 8-byte-aligned native buffer for `EXACT_ANSWER_VIEW`, direct `Table<R>`,
 * and direct `String` returns, matching Exact's O(1) `drop_view` contract. */
typedef struct {
    _Atomic(size_t) refs;
    size_t length;
    _Alignas(8) uint8_t data[];
} exact_kn_slab_t;

static exact_kn_slab_t *kn_slab_alloc_ptr(const uint8_t *src, size_t len) {
    size_t total = offsetof(exact_kn_slab_t, data) + (len ? len : 1u);
    exact_kn_slab_t *s = NULL;
#ifdef _WIN32
    s = (exact_kn_slab_t *)_aligned_malloc(total, 8);
#else
    if (posix_memalign((void **)&s, 8, total) != 0) s = NULL;
#endif
    if (s == NULL) return NULL;
    atomic_init(&s->refs, 1);
    s->length = len;
    if (len > 0 && src != NULL) memcpy(s->data, src, len);
    return s;
}

static uint64_t kn_op_alloc_slab(const uint8_t *src, int64_t len) {
    if (len < 0) return 0;
    exact_kn_slab_t *s = kn_slab_alloc_ptr(src, (size_t)len);
    return (uint64_t)(uintptr_t)s;
}

static void kn_op_retain_slab(uint64_t handle) {
    exact_kn_slab_t *s = (exact_kn_slab_t *)(uintptr_t)handle;
    if (s != NULL) atomic_fetch_add_explicit(&s->refs, 1, memory_order_relaxed);
}

static void kn_drop_view(uint64_t handle) {
    exact_kn_slab_t *s = (exact_kn_slab_t *)(uintptr_t)handle;
    if (s == NULL) return;
    if (atomic_fetch_sub_explicit(&s->refs, 1, memory_order_acq_rel) == 1) {
#ifdef _WIN32
        _aligned_free(s);
#else
        free(s);
#endif
    }
}

static uint8_t *kn_op_slab_data(uint64_t handle) {
    exact_kn_slab_t *s = (exact_kn_slab_t *)(uintptr_t)handle;
    return s != NULL ? s->data : NULL;
}

/* OS primitives invoked from Kotlin/Native through the read-only `g_kn_ops` table. */
static void kn_op_wake(void *wake_fn, void *ctx, uint64_t opening) {
    if (wake_fn != NULL) {
        void (*fn)(void *, uint64_t) = (void (*)(void *, uint64_t))wake_fn;
        fn(ctx, opening);
    }
}

static void kn_op_close_fd(int32_t fd) {
    if (fd < 0) return;
#ifdef _WIN32
    _close(fd);
#else
    close(fd);
#endif
}

static int64_t kn_op_wall_time_ms(void) {
#ifdef _WIN32
    FILETIME ft;
    GetSystemTimeAsFileTime(&ft);
    uint64_t ticks = ((uint64_t)ft.dwHighDateTime << 32) | (uint64_t)ft.dwLowDateTime;
    const uint64_t epoch_diff = 116444736000000000ULL;
    return ticks >= epoch_diff ? (int64_t)((ticks - epoch_diff) / 10000ULL) : 0;
#else
    struct timespec ts;
    if (clock_gettime(CLOCK_REALTIME, &ts) != 0) return 0;
    return (int64_t)ts.tv_sec * 1000LL + (int64_t)(ts.tv_nsec / 1000000L);
#endif
}

#ifdef _WIN32
static void *kn_op_mutex_new(void) {
    CRITICAL_SECTION *m = (CRITICAL_SECTION *)malloc(sizeof(CRITICAL_SECTION));
    if (m != NULL) InitializeCriticalSection(m);
    return m;
}
static void kn_op_mutex_free(void *m) {
    if (m != NULL) {
        DeleteCriticalSection((CRITICAL_SECTION *)m);
        free(m);
    }
}
static void kn_op_mutex_lock(void *m) { EnterCriticalSection((CRITICAL_SECTION *)m); }
static void kn_op_mutex_unlock(void *m) { LeaveCriticalSection((CRITICAL_SECTION *)m); }
static void *kn_op_cond_new(void) {
    CONDITION_VARIABLE *c = (CONDITION_VARIABLE *)malloc(sizeof(CONDITION_VARIABLE));
    if (c != NULL) InitializeConditionVariable(c);
    return c;
}
static void kn_op_cond_free(void *c) { free(c); }
static void kn_op_cond_wait(void *c, void *m) {
    SleepConditionVariableCS((CONDITION_VARIABLE *)c, (CRITICAL_SECTION *)m, INFINITE);
}
static void kn_op_cond_signal_all(void *c) { WakeAllConditionVariable((CONDITION_VARIABLE *)c); }
static int64_t kn_op_thread_id(void) { return (int64_t)GetCurrentThreadId(); }
static void kn_op_thread_yield(void) { SwitchToThread(); }
#else
static void *kn_op_mutex_new(void) {
    pthread_mutex_t *m = (pthread_mutex_t *)malloc(sizeof(pthread_mutex_t));
    if (m != NULL) {
        pthread_mutexattr_t attr;
        pthread_mutexattr_init(&attr);
        pthread_mutexattr_settype(&attr, PTHREAD_MUTEX_RECURSIVE);
        pthread_mutex_init(m, &attr);
        pthread_mutexattr_destroy(&attr);
    }
    return m;
}
static void kn_op_mutex_free(void *m) {
    if (m != NULL) {
        pthread_mutex_destroy((pthread_mutex_t *)m);
        free(m);
    }
}
static void kn_op_mutex_lock(void *m) { pthread_mutex_lock((pthread_mutex_t *)m); }
static void kn_op_mutex_unlock(void *m) { pthread_mutex_unlock((pthread_mutex_t *)m); }
static void *kn_op_cond_new(void) {
    pthread_cond_t *c = (pthread_cond_t *)malloc(sizeof(pthread_cond_t));
    if (c != NULL) pthread_cond_init(c, NULL);
    return c;
}
static void kn_op_cond_free(void *c) {
    if (c != NULL) {
        pthread_cond_destroy((pthread_cond_t *)c);
        free(c);
    }
}
static void kn_op_cond_wait(void *c, void *m) {
    pthread_cond_wait((pthread_cond_t *)c, (pthread_mutex_t *)m);
}
static void kn_op_cond_signal_all(void *c) { pthread_cond_broadcast((pthread_cond_t *)c); }
static int64_t kn_op_thread_id(void) { return (int64_t)(uintptr_t)pthread_self(); }
static void kn_op_thread_yield(void) { sched_yield(); }
#endif

typedef struct {
    exact_host host;
    void *kt_session;
    _Atomic(size_t) refs;

    /* Reusable scratch buffers for outgoing turn work (valid until `release`). */
    uint8_t *out_rec;
    size_t out_rec_cap;
    size_t out_rec_len;
    exact_view *out_views;
    size_t out_views_cap;
    size_t out_views_count;
    uint8_t **out_bufs;
    size_t out_bufs_cap;
    size_t out_bufs_count;

    /* Reusable scratch arrays for unpacking incoming event views. */
    uint64_t *in_handles;
    const uint8_t **in_ptrs;
    int64_t *in_lens;
    size_t in_cap;
} exact_kn_session_t;

typedef struct {
    exact_kn_session_t *session;
    int64_t closure_id;
} exact_kn_main_ctx_t;

static void kn_session_release_ref(exact_kn_session_t *s) {
    if (atomic_fetch_sub_explicit(&s->refs, 1, memory_order_acq_rel) == 1) {
        for (size_t i = 0; i < s->out_bufs_count; i++) free(s->out_bufs[i]);
        free(s->out_bufs);
        free(s->out_views);
        free(s->out_rec);
        free(s->in_handles);
        free(s->in_ptrs);
        free(s->in_lens);
        exact_kn_free(s->kt_session);
        free(s);
    }
}

static void kn_main_run(void *user_data, const exact_platform_handles *handles) {
    exact_kn_main_ctx_t *ctx = (exact_kn_main_ctx_t *)user_data;
    if (ctx == NULL) return;
    exact_kn_session_t *s = ctx->session;
    int64_t cid = ctx->closure_id;
    free(ctx);
    if (handles != NULL) {
        exact_kn_invoke_main(
            s->kt_session,
            cid,
            (int32_t)handles->platform_kind,
            handles->ios_window_scene,
            handles->ios_window,
            handles->ios_view_controller,
            handles->macos_window,
            handles->windows_hwnd,
            handles->linux_gtk_window,
            handles->watchos_application,
            handles->watchos_device
        );
    } else {
        exact_kn_drop_main(s->kt_session, cid);
    }
    kn_session_release_ref(s);
}

static void kn_main_drop(void *user_data) {
    exact_kn_main_ctx_t *ctx = (exact_kn_main_ctx_t *)user_data;
    if (ctx == NULL) return;
    exact_kn_session_t *s = ctx->session;
    int64_t cid = ctx->closure_id;
    free(ctx);
    exact_kn_drop_main(s->kt_session, cid);
    kn_session_release_ref(s);
}

static void kn_clear_out_bufs(exact_kn_session_t *s) {
    for (size_t i = 0; i < s->out_bufs_count; i++) {
        free(s->out_bufs[i]);
    }
    s->out_bufs_count = 0;
}

static bool kn_push_out_buf(exact_kn_session_t *s, uint8_t *buf) {
    if (s->out_bufs_count == s->out_bufs_cap) {
        size_t next = s->out_bufs_cap ? s->out_bufs_cap * 2 : 8;
        uint8_t **grown = (uint8_t **)realloc(s->out_bufs, next * sizeof(uint8_t *));
        if (grown == NULL) return false;
        s->out_bufs = grown;
        s->out_bufs_cap = next;
    }
    s->out_bufs[s->out_bufs_count++] = buf;
    return true;
}

static int32_t kn_op_turn_begin_work(
    void *c_session_ptr,
    const uint8_t *rec_data,
    int64_t rec_len,
    int32_t view_count
) {
    exact_kn_session_t *s = (exact_kn_session_t *)c_session_ptr;
    if (s == NULL || rec_len < 0 || view_count < 0) return 1;
    kn_clear_out_bufs(s);
    size_t rlen = (size_t)rec_len;
    if (rlen > s->out_rec_cap) {
        size_t next = s->out_rec_cap ? s->out_rec_cap : 4096u;
        while (next < rlen) next = next < (1u << 28) ? next * 2u : rlen;
        uint8_t *grown = (uint8_t *)realloc(s->out_rec, next);
        if (grown == NULL) return 1;
        s->out_rec = grown;
        s->out_rec_cap = next;
    }
    if (rlen > 0 && rec_data != NULL) memcpy(s->out_rec, rec_data, rlen);
    s->out_rec_len = rlen;

    size_t vc = (size_t)view_count;
    if (vc > s->out_views_cap) {
        exact_view *grown = (exact_view *)realloc(s->out_views, vc * sizeof(exact_view));
        if (grown == NULL) return 1;
        s->out_views = grown;
        s->out_views_cap = vc;
    }
    for (size_t i = 0; i < vc; i++) {
        s->out_views[i].handle = 0;
        s->out_views[i].bytes.data = NULL;
        s->out_views[i].bytes.length = 0;
    }
    s->out_views_count = vc;
    return 0;
}

static int32_t kn_op_turn_set_view(
    void *c_session_ptr,
    int32_t index,
    const uint8_t *data,
    int64_t len,
    int32_t flags,
    int64_t closure_id
) {
    exact_kn_session_t *s = (exact_kn_session_t *)c_session_ptr;
    if (s == NULL || index < 0 || (size_t)index >= s->out_views_count || len < 0) return 1;
    exact_view *v = &s->out_views[index];
    if ((flags & 2) != 0) {
        exact_kn_main_ctx_t *mctx = (exact_kn_main_ctx_t *)malloc(sizeof(exact_kn_main_ctx_t));
        exact_main_closure *mc = (exact_main_closure *)malloc(sizeof(exact_main_closure));
        if (mctx == NULL || mc == NULL) {
            free(mctx);
            free(mc);
            return 1;
        }
        atomic_fetch_add_explicit(&s->refs, 1, memory_order_relaxed);
        mctx->session = s;
        mctx->closure_id = closure_id;
        mc->run = kn_main_run;
        mc->drop_ctx = kn_main_drop;
        mc->user_data = mctx;
        if (!kn_push_out_buf(s, (uint8_t *)mc)) {
            free(mc);
            kn_main_drop(mctx);
            return 1;
        }
        v->handle = 0;
        v->bytes.data = (const uint8_t *)mc;
        v->bytes.length = sizeof(exact_main_closure);
        return 0;
    }
    if ((flags & 1) != 0) {
        exact_kn_slab_t *slab = kn_slab_alloc_ptr(data, (size_t)len);
        if (slab == NULL) return 1;
        v->handle = (uint64_t)(uintptr_t)slab;
        v->bytes.data = slab->data;
        v->bytes.length = slab->length;
        return 0;
    }
    size_t blen = (size_t)len;
    if (blen == 0) {
        v->handle = 0;
        v->bytes.data = NULL;
        v->bytes.length = 0;
        return 0;
    }
    uint8_t *copy = (uint8_t *)malloc(blen);
    if (copy == NULL) return 1;
    if (data != NULL) memcpy(copy, data, blen);
    if (!kn_push_out_buf(s, copy)) {
        free(copy);
        return 1;
    }
    v->handle = 0;
    v->bytes.data = copy;
    v->bytes.length = blen;
    return 0;
}

static int32_t kn_op_set_exports(void *out_bytes_ptr, const uint8_t *data, int64_t len) {
    exact_bytes *dst = (exact_bytes *)out_bytes_ptr;
    if (dst == NULL || len < 0) return 1;
    size_t n = (size_t)len;
    if (n == 0) {
        dst->data = NULL;
        dst->length = 0;
        return 0;
    }
    uint8_t *copy = (uint8_t *)malloc(n);
    if (copy == NULL) return 1;
    if (data != NULL) memcpy(copy, data, n);
    dst->data = copy;
    dst->length = n;
    return 0;
}

/* Immutable table of C OS & bridge callbacks passed once into Kotlin/Native. */
static const void *const g_kn_ops[20] = {
    (const void *)kn_op_wake,
    (const void *)kn_op_close_fd,
    (const void *)kn_op_wall_time_ms,
    (const void *)kn_op_mutex_new,
    (const void *)kn_op_mutex_free,
    (const void *)kn_op_mutex_lock,
    (const void *)kn_op_mutex_unlock,
    (const void *)kn_op_cond_new,
    (const void *)kn_op_cond_free,
    (const void *)kn_op_cond_wait,
    (const void *)kn_op_cond_signal_all,
    (const void *)kn_op_thread_id,
    (const void *)kn_op_thread_yield,
    (const void *)kn_op_alloc_slab,
    (const void *)kn_op_retain_slab,
    (const void *)kn_drop_view,
    (const void *)kn_op_slab_data,
    (const void *)kn_op_turn_begin_work,
    (const void *)kn_op_turn_set_view,
    (const void *)kn_op_set_exports,
};

static void *kn_open_session(
    const exact_host *host,
    void *(*open_kt)(uint64_t opening, void *host_ctx, void *wake_fn)
) {
    if (host == NULL || open_kt == NULL) return NULL;
    exact_kn_init_ops(g_kn_ops);
    exact_kn_session_t *s = (exact_kn_session_t *)calloc(1, sizeof(exact_kn_session_t));
    if (s == NULL) return NULL;
    s->host = *host;
    atomic_init(&s->refs, 1);
    s->kt_session = open_kt(host->opening, host->context, (void *)host->wake);
    if (s->kt_session == NULL) {
        free(s);
        return NULL;
    }
    return s;
}

static int32_t kn_turn(void *app, const exact_batch *events, exact_batch *work) {
    exact_kn_session_t *s = (exact_kn_session_t *)app;
    if (s == NULL || events == NULL || work == NULL) return 2;
    size_t vc = events->view_count;
    if (vc > s->in_cap) {
        uint64_t *nh = (uint64_t *)realloc(s->in_handles, vc * sizeof(uint64_t));
        const uint8_t **np = (const uint8_t **)realloc(s->in_ptrs, vc * sizeof(const uint8_t *));
        int64_t *nl = (int64_t *)realloc(s->in_lens, vc * sizeof(int64_t));
        if (nh == NULL || np == NULL || nl == NULL) {
            if (nh) s->in_handles = nh;
            if (np) s->in_ptrs = np;
            if (nl) s->in_lens = nl;
            return 1;
        }
        s->in_handles = nh;
        s->in_ptrs = np;
        s->in_lens = nl;
        s->in_cap = vc;
    }
    for (size_t i = 0; i < vc; i++) {
        s->in_handles[i] = events->views[i].handle;
        s->in_ptrs[i] = events->views[i].bytes.data;
        s->in_lens[i] = (int64_t)events->views[i].bytes.length;
    }
    int32_t status = exact_kn_turn(
        s->kt_session,
        events->records.data,
        (int64_t)events->records.length,
        vc ? s->in_handles : NULL,
        vc ? s->in_ptrs : NULL,
        vc ? s->in_lens : NULL,
        (int32_t)vc,
        s
    );
    if (status != 0) {
        work->records.data = NULL;
        work->records.length = 0;
        work->views = NULL;
        work->view_count = 0;
        return status;
    }
    work->records.data = s->out_rec_len > 0 ? s->out_rec : NULL;
    work->records.length = s->out_rec_len;
    work->views = s->out_views_count > 0 ? s->out_views : NULL;
    work->view_count = s->out_views_count;
    return 0;
}

static void kn_release(void *app) {
    exact_kn_session_t *s = (exact_kn_session_t *)app;
    if (s == NULL) return;
    kn_clear_out_bufs(s);
    if (s->out_rec_cap > KN_OUT_SHRINK_THRESHOLD) {
        free(s->out_rec);
        s->out_rec = NULL;
        s->out_rec_cap = 0;
    }
    s->out_rec_len = 0;
    s->out_views_count = 0;
}

static void kn_close(void *app) {
    exact_kn_session_t *s = (exact_kn_session_t *)app;
    if (s == NULL) return;
    exact_kn_close(s->kt_session);
    kn_session_release_ref(s);
}
