/* Native C11 bridge for ordinary Alien v0.1.1 compiled app code (`app.aln`) (LLP 1279 D1, D4, D6).
 *
 * Provides:
 * - Atomic-refcounted raw IBSL v1 slab buffers (`exact_alien_slab_*`) and thread-safe
 *   `exact_alien_drop_view(handle)` callable from any thread, including after `close`.
 * - Unbounded raw heap allocations (`exact_alien_raw_*`) so native tables are bounded only by
 *   IBSL v1's 4 GiB offsets and host memory, with zero GC heap pressure.
 * - `exact_library` vtable wrappers forwarding `open`/`turn`/`release`/`close` to Alien's
 *   `export-c` entry points with fault containment via `exact_alien_alien_last_error()`. */
#ifndef EXACT_ALIEN_BRIDGE_H
#define EXACT_ALIEN_BRIDGE_H

#include "exact_library.h"
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#if !defined(__wasm__) && !defined(_WIN32)
#include <unistd.h>
#endif

#define EXACT_ALIEN_HIDDEN_ __attribute__((visibility("hidden")))

typedef _Atomic uint32_t exact_alien_atomic_u32_;
static inline void exact_alien_rc_init_(exact_alien_atomic_u32_ *p, uint32_t v) {
    atomic_init(p, v);
}
static inline uint32_t exact_alien_rc_inc_(exact_alien_atomic_u32_ *p) {
    return atomic_fetch_add_explicit(p, 1u, memory_order_relaxed);
}
static inline uint32_t exact_alien_rc_dec_(exact_alien_atomic_u32_ *p) {
    return atomic_fetch_sub_explicit(p, 1u, memory_order_acq_rel);
}

#define EXACT_ALIEN_ERR_PANIC (-1)

/* Prefixed Alien runtime lifecycle symbols (--lib-prefix exact_alien_). */
extern int32_t exact_alien_alien_lib_init(void);
extern const char *exact_alien_alien_last_error(void);

/* Generated Alien entry exports. */
extern void *exact_alien_entry_open(const void *host);
extern int32_t exact_alien_entry_turn(void *app, const void *events, void *work);
extern void exact_alien_entry_release(void *app);
extern void exact_alien_entry_close(void *app);
extern int32_t exact_alien_entry_main(
    int32_t handler_idx, const void *handles, const void *arg_ptr, uint64_t arg_len, void *ctx_ptr
);

#define EXACT_ALIEN_SLAB_MAGIC_ 0x4541534Cu

typedef struct {
    exact_alien_atomic_u32_ refcount;
    uint32_t magic;
    uint64_t byte_len;
    /* Followed immediately by 8-byte-aligned IBSL v1 payload bytes. */
} exact_alien_slab_hdr_;

EXACT_ALIEN_HIDDEN_ uint64_t exact_alien_slab_alloc(uint64_t byte_len) {
    size_t sz = (size_t)byte_len;
    if ((uint64_t)sz != byte_len || sz > SIZE_MAX - sizeof(exact_alien_slab_hdr_)) {
        return 0u;
    }
    exact_alien_slab_hdr_ *h =
        (exact_alien_slab_hdr_ *)calloc(1u, sizeof(exact_alien_slab_hdr_) + sz);
    if (!h) return 0u;
    exact_alien_rc_init_(&h->refcount, 1u);
    h->magic = EXACT_ALIEN_SLAB_MAGIC_;
    h->byte_len = byte_len;
    return (uint64_t)(uintptr_t)h;
}

EXACT_ALIEN_HIDDEN_ void *exact_alien_slab_ptr(uint64_t handle) {
    if (handle == 0u) return NULL;
    exact_alien_slab_hdr_ *h = (exact_alien_slab_hdr_ *)(uintptr_t)handle;
    return (void *)(h + 1);
}

EXACT_ALIEN_HIDDEN_ uint64_t exact_alien_slab_len(uint64_t handle) {
    if (handle == 0u) return 0u;
    exact_alien_slab_hdr_ *h = (exact_alien_slab_hdr_ *)(uintptr_t)handle;
    return h->byte_len;
}

EXACT_ALIEN_HIDDEN_ uint64_t exact_alien_slab_retain(uint64_t handle) {
    if (handle == 0u) return 0u;
    exact_alien_slab_hdr_ *h = (exact_alien_slab_hdr_ *)(uintptr_t)handle;
    exact_alien_rc_inc_(&h->refcount);
    return handle;
}

EXACT_ALIEN_HIDDEN_ void exact_alien_slab_release(uint64_t handle) {
    if (handle == 0u) return;
    exact_alien_slab_hdr_ *h = (exact_alien_slab_hdr_ *)(uintptr_t)handle;
    if (exact_alien_rc_dec_(&h->refcount) == 1u) {
        h->magic = 0u;
        free(h);
    }
}

/* Prepares an owned direct-function table argument in C so its refcount is always released
 * by the C wrapper even if the Alien direct function traps before returning. */
static inline int32_t exact_alien_prepare_owned_view_(
    const exact_view *in_v, exact_view *out_v, uint64_t *owned_h
) {
    *out_v = *in_v;
    *owned_h = 0u;
    if (!in_v->bytes.data || in_v->bytes.length < 64u) {
        return 0;
    }
    if (in_v->handle != 0u
        && (uintptr_t)in_v->handle + sizeof(exact_alien_slab_hdr_) == (uintptr_t)in_v->bytes.data) {
        exact_alien_slab_hdr_ *h = (exact_alien_slab_hdr_ *)(uintptr_t)in_v->handle;
        if (h->magic == EXACT_ALIEN_SLAB_MAGIC_ && h->byte_len == in_v->bytes.length) {
            exact_alien_slab_retain(in_v->handle);
            *owned_h = in_v->handle;
            return 0;
        }
    }
    uint64_t sh = exact_alien_slab_alloc((uint64_t)in_v->bytes.length);
    if (sh == 0u) return EXACT_ALIEN_ERR_PANIC;
    void *dst = exact_alien_slab_ptr(sh);
    memcpy(dst, in_v->bytes.data, in_v->bytes.length);
    out_v->handle = sh;
    out_v->bytes.data = (const uint8_t *)dst;
    out_v->bytes.length = in_v->bytes.length;
    *owned_h = sh;
    return 0;
}

static void exact_alien_drop_view_(uint64_t handle) {
    exact_alien_slab_release(handle);
}

EXACT_ALIEN_HIDDEN_ void *exact_alien_raw_alloc(uint64_t byte_len) {
    size_t sz = (size_t)byte_len;
    if ((uint64_t)sz != byte_len) return NULL;
    if (sz == 0u) sz = 8u;
    return calloc(1u, sz);
}

EXACT_ALIEN_HIDDEN_ void *exact_alien_raw_realloc(void *ptr, uint64_t byte_len) {
    size_t sz = (size_t)byte_len;
    if ((uint64_t)sz != byte_len) return NULL;
    if (sz == 0u) sz = 8u;
    return realloc(ptr, sz);
}

EXACT_ALIEN_HIDDEN_ void exact_alien_raw_free(void *ptr) {
    free(ptr);
}

/* --- Platform main-thread closure bridge (LLP 1279 step 5c) ---
 * Never passes GC-heap pointers across threads: copies UTF-8 arg/result bytes through raw
 * C allocations owned by an atomic-refcounted context (refs=2: Exact closure + Alien waiter). */
typedef struct {
    exact_alien_atomic_u32_ refs;
    exact_alien_atomic_u32_ cancelled;
    int32_t handler_idx;
    uint32_t platform_kind;
    int32_t rc;
    char *arg_bytes;
    uint64_t arg_len;
    char *res_bytes;
    uint64_t res_len;
} exact_alien_main_ctx_;

EXACT_ALIEN_HIDDEN_ void exact_alien_fd_close(int32_t fd) {
#if !defined(__wasm__) && !defined(_WIN32)
    (void)close(fd);
#else
    (void)fd;
#endif
}

EXACT_ALIEN_HIDDEN_ void exact_alien_main_ctx_release(void *raw) {
    if (!raw) return;
    exact_alien_main_ctx_ *c = (exact_alien_main_ctx_ *)raw;
    if (exact_alien_rc_dec_(&c->refs) == 1u) {
        free(c->arg_bytes);
        free(c->res_bytes);
        free(c);
    }
}

EXACT_ALIEN_HIDDEN_ void exact_alien_main_ctx_cancel(void *raw) {
    if (!raw) return;
    exact_alien_main_ctx_ *c = (exact_alien_main_ctx_ *)raw;
    atomic_store_explicit(&c->cancelled, 1u, memory_order_release);
    exact_alien_main_ctx_release(c);
}

EXACT_ALIEN_HIDDEN_ int32_t exact_alien_main_write_res(void *raw, const void *ptr, uint64_t len) {
    if (!raw) return -1;
    exact_alien_main_ctx_ *c = (exact_alien_main_ctx_ *)raw;
    free(c->res_bytes);
    c->res_bytes = NULL;
    c->res_len = 0u;
    if (len > 0u) {
        size_t sz = (size_t)len;
        if ((uint64_t)sz != len) return -1;
        c->res_bytes = (char *)malloc(sz);
        if (!c->res_bytes) return -1;
        memcpy(c->res_bytes, ptr, sz);
        c->res_len = len;
    }
    return 0;
}

static void exact_alien_main_run_(void *user_data, const exact_platform_handles *handles) {
    exact_alien_main_ctx_ *c = (exact_alien_main_ctx_ *)user_data;
    if (!c) return;
    if (atomic_load_explicit(&c->cancelled, memory_order_acquire) != 0u) {
        exact_alien_main_ctx_release(c);
        return;
    }
    c->platform_kind = handles ? handles->platform_kind : 0u;
    if (c->handler_idx >= 0) {
        if (exact_alien_alien_lib_init() != 0) {
            c->rc = EXACT_ALIEN_ERR_PANIC;
        } else {
            int32_t rc = exact_alien_entry_main(
                c->handler_idx, handles, c->arg_bytes, c->arg_len, c);
            if (rc != 0 || exact_alien_alien_last_error() != NULL) {
                c->rc = rc != 0 ? rc : EXACT_ALIEN_ERR_PANIC;
            } else {
                c->rc = 0;
            }
        }
    } else {
        c->rc = 0;
    }
    exact_alien_main_ctx_release(c);
}

static void exact_alien_main_drop_(void *user_data) {
    exact_alien_main_ctx_release(user_data);
}

EXACT_ALIEN_HIDDEN_ void *exact_alien_main_ctx_new(
    int32_t handler_idx, const void *arg_ptr, uint64_t arg_len
) {
    exact_alien_main_ctx_ *c = (exact_alien_main_ctx_ *)calloc(1u, sizeof(exact_alien_main_ctx_));
    if (!c) return NULL;
    exact_alien_rc_init_(&c->refs, 2u);
    exact_alien_rc_init_(&c->cancelled, 0u);
    c->handler_idx = handler_idx;
    if (arg_len > 0u && arg_ptr) {
        size_t sz = (size_t)arg_len;
        if ((uint64_t)sz != arg_len) { free(c); return NULL; }
        c->arg_bytes = (char *)malloc(sz);
        if (!c->arg_bytes) { free(c); return NULL; }
        memcpy(c->arg_bytes, arg_ptr, sz);
        c->arg_len = arg_len;
    }
    return c;
}

EXACT_ALIEN_HIDDEN_ uint64_t exact_alien_main_closure_size(void) {
    return (uint64_t)sizeof(exact_main_closure);
}

EXACT_ALIEN_HIDDEN_ void exact_alien_main_closure_fill(void *dst, void *ctx_ptr) {
    exact_main_closure cl;
    cl.run = exact_alien_main_run_;
    cl.drop_ctx = exact_alien_main_drop_;
    cl.user_data = ctx_ptr;
    memcpy(dst, &cl, sizeof(cl));
}

EXACT_ALIEN_HIDDEN_ uint32_t exact_alien_main_ctx_kind(void *raw) {
    return raw ? ((exact_alien_main_ctx_ *)raw)->platform_kind : 0u;
}

EXACT_ALIEN_HIDDEN_ int32_t exact_alien_main_ctx_rc(void *raw) {
    return raw ? ((exact_alien_main_ctx_ *)raw)->rc : -1;
}

EXACT_ALIEN_HIDDEN_ const void *exact_alien_main_ctx_res_ptr(void *raw) {
    return raw ? ((exact_alien_main_ctx_ *)raw)->res_bytes : NULL;
}

EXACT_ALIEN_HIDDEN_ uint64_t exact_alien_main_ctx_res_len(void *raw) {
    return raw ? ((exact_alien_main_ctx_ *)raw)->res_len : 0u;
}

static void *exact_alien_open_(const exact_host *host) {
    if (exact_alien_alien_lib_init() != 0) return NULL;
    void *app = exact_alien_entry_open(host);
    if (!app || exact_alien_alien_last_error() != NULL) {
        return NULL;
    }
    return app;
}

static int32_t exact_alien_turn_(void *app, const exact_batch *events, exact_batch *work) {
    int32_t rc = exact_alien_entry_turn(app, events, work);
    if (rc != 0 || exact_alien_alien_last_error() != NULL) {
        return rc != 0 ? rc : EXACT_ALIEN_ERR_PANIC;
    }
    return 0;
}

static void exact_alien_release_(void *app) {
    exact_alien_entry_release(app);
}

static void exact_alien_close_(void *app) {
    exact_alien_entry_close(app);
}

#endif
