/* C11 SDK and runtime for compiled app code beside `app.contract` (LLP 1279 D1, D4, D6).
 *
 * Include `exact_app.h` and the generated `exact_types.h`, then name your app struct and sources:
 *     EXACT_EXPORT(App, greeting, addNote);
 * And optional synchronous direct functions called from `app.ts`:
 *     EXACT_EXPORT_DIRECT(total);
 * The same file compiles natively (macOS, iOS, watchOS, Android, Linux, Windows, hostless) and to
 * freestanding wasm32. */
#ifndef EXACT_APP_H
#define EXACT_APP_H

#include "exact_library.h"

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
#define EXACT_NORETURN_ [[noreturn]]
#define EXACT_EXTERN_C_ extern "C"
#define EXACT_EXTERN_C_DECL_ extern "C"
#else
#define EXACT_NORETURN_ _Noreturn
#define EXACT_EXTERN_C_
#define EXACT_EXTERN_C_DECL_ extern
#endif

#ifdef __wasm__
EXACT_EXTERN_C_DECL_ __attribute__((import_module("exact"), import_name("read")))
int32_t exact_wasm_read(uint64_t handle, size_t from, size_t length, uint8_t *into);

EXACT_EXTERN_C_DECL_ __attribute__((import_module("exact"), import_name("wake")))
void exact_wasm_wake(uint64_t opening);

static inline void exact_wasm_wake_trampoline_(void *context, uint64_t opening) {
    (void)context;
    exact_wasm_wake(opening);
}

EXACT_NORETURN_ static inline void abort(void) { __builtin_trap(); }

EXACT_EXTERN_C_ __attribute__((weak, no_builtin("memcpy")))
void *memcpy(void *dst, const void *src, size_t n) {
    uint8_t *d = (uint8_t *)dst;
    const uint8_t *s = (const uint8_t *)src;
    for (size_t i = 0; i < n; i++) d[i] = s[i];
    return dst;
}

EXACT_EXTERN_C_ __attribute__((weak, no_builtin("memmove")))
void *memmove(void *dst, const void *src, size_t n) {
    uint8_t *d = (uint8_t *)dst;
    const uint8_t *s = (const uint8_t *)src;
    if ((uintptr_t)d < (uintptr_t)s) {
        for (size_t i = 0; i < n; i++) d[i] = s[i];
    } else if ((uintptr_t)d > (uintptr_t)s) {
        for (size_t i = n; i > 0; i--) d[i - 1u] = s[i - 1u];
    }
    return dst;
}

EXACT_EXTERN_C_ __attribute__((weak, no_builtin("memset")))
void *memset(void *dst, int c, size_t n) {
    uint8_t *d = (uint8_t *)dst;
    for (size_t i = 0; i < n; i++) d[i] = (uint8_t)c;
    return dst;
}

EXACT_EXTERN_C_ __attribute__((weak, no_builtin("memcmp")))
int memcmp(const void *a, const void *b, size_t n) {
    const uint8_t *p = (const uint8_t *)a, *q = (const uint8_t *)b;
    for (size_t i = 0; i < n; i++) {
        if (p[i] != q[i]) return (int)p[i] - (int)q[i];
    }
    return 0;
}

EXACT_EXTERN_C_ __attribute__((weak, no_builtin("strlen")))
size_t strlen(const char *s) {
    size_t n = 0;
    while (s[n]) n++;
    return n;
}

#ifdef EXACT_WASM_EXTERNAL_ALLOC_
/* Host language runtime (e.g. Blood wasm32) supplies the single shared linear-memory heap. */
EXACT_EXTERN_C_DECL_ void *exact_wasm_ext_alloc_(size_t size, size_t align);
EXACT_EXTERN_C_DECL_ void exact_wasm_ext_free_(void *ptr, size_t size);

typedef struct {
    size_t size;
    size_t pad;
} exact_wasm_ext_hdr_;

static inline void *malloc(size_t n) {
    if (n > (1u << 30)) return NULL;
    size_t aligned = n ? ((n + 15u) & ~(size_t)15u) : 16u;
    size_t total = sizeof(exact_wasm_ext_hdr_) + aligned;
    exact_wasm_ext_hdr_ *h = (exact_wasm_ext_hdr_ *)exact_wasm_ext_alloc_(total, 16u);
    if (!h) return NULL;
    h->size = aligned;
    h->pad = total;
    return h + 1;
}

static inline void free(void *p) {
    if (!p) return;
    exact_wasm_ext_hdr_ *h = ((exact_wasm_ext_hdr_ *)p) - 1;
    exact_wasm_ext_free_(h, h->pad);
}

static inline void *calloc(size_t count, size_t size) {
    if (count && size > SIZE_MAX / count) return NULL;
    size_t total = count * size;
    void *p = malloc(total);
    if (p) memset(p, 0, total);
    return p;
}

static inline void *realloc(void *p, size_t size) {
    if (!p) return malloc(size);
    if (!size) {
        free(p);
        return NULL;
    }
    exact_wasm_ext_hdr_ *h = ((exact_wasm_ext_hdr_ *)p) - 1;
    if (h->size >= size) return p;
    void *q = malloc(size);
    if (!q) return NULL;
    memcpy(q, p, h->size);
    free(p);
    return q;
}
#else
EXACT_EXTERN_C_DECL_ unsigned char __heap_base;

typedef struct exact_wasm_block_ {
    size_t size;
    struct exact_wasm_block_ *next;
    uint32_t free;
    uint32_t pad;
} exact_wasm_block_t_;

/* One heap for every file of the app. Without the initial values, C++ reads `extern "C"` as a
   declaration, and the linker puts both weak names at address 0. */
EXACT_EXTERN_C_ __attribute__((weak)) uintptr_t exact_wasm_brk_ = 0;
EXACT_EXTERN_C_ __attribute__((weak)) exact_wasm_block_t_ *exact_wasm_free_ = NULL;

static inline void *malloc(size_t n) {
    if (n > (1u << 30)) return NULL;
    size_t aligned = n ? ((n + 15u) & ~(size_t)15u) : 16u;
    for (exact_wasm_block_t_ **prev = &exact_wasm_free_; *prev; prev = &(*prev)->next) {
        exact_wasm_block_t_ *cur = *prev;
        if (cur->size < aligned) continue;
        if (cur->size >= aligned + sizeof(exact_wasm_block_t_) + 16u) {
            exact_wasm_block_t_ *rem = (exact_wasm_block_t_ *)((uint8_t *)(cur + 1) + aligned);
            rem->size = cur->size - aligned - sizeof(exact_wasm_block_t_);
            rem->next = cur->next;
            rem->free = 1;
            rem->pad = 0;
            *prev = rem;
            cur->size = aligned;
        } else {
            *prev = cur->next;
        }
        cur->free = 0;
        cur->next = NULL;
        return cur + 1;
    }
    if (!exact_wasm_brk_) exact_wasm_brk_ = ((uintptr_t)&__heap_base + 15u) & ~(uintptr_t)15u;
    size_t total = sizeof(exact_wasm_block_t_) + aligned;
    if (exact_wasm_brk_ > UINTPTR_MAX - total) return NULL;
    uintptr_t next_brk = exact_wasm_brk_ + total;
    size_t cur_pages = __builtin_wasm_memory_size(0);
    size_t need_pages = ((next_brk - 1u) / 65536u) + 1u;
    if (need_pages > cur_pages) {
        if (__builtin_wasm_memory_grow(0, need_pages - cur_pages) == (size_t)-1) return NULL;
    }
    exact_wasm_block_t_ *b = (exact_wasm_block_t_ *)exact_wasm_brk_;
    exact_wasm_brk_ = next_brk;
    b->size = aligned;
    b->next = NULL;
    b->free = 0;
    b->pad = 0;
    return b + 1;
}

static inline void free(void *p) {
    if (!p) return;
    exact_wasm_block_t_ *b = ((exact_wasm_block_t_ *)p) - 1;
    if (b->free) abort();
    b->free = 1;
    exact_wasm_block_t_ *prev = NULL, *cur = exact_wasm_free_;
    while (cur && cur < b) {
        prev = cur;
        cur = cur->next;
    }
    b->next = cur;
    if (prev) prev->next = b;
    else exact_wasm_free_ = b;
    if (cur && (uint8_t *)(b + 1) + b->size == (uint8_t *)cur) {
        b->size += sizeof(exact_wasm_block_t_) + cur->size;
        b->next = cur->next;
    }
    if (prev && (uint8_t *)(prev + 1) + prev->size == (uint8_t *)b) {
        prev->size += sizeof(exact_wasm_block_t_) + b->size;
        prev->next = b->next;
    }
}

static inline void *calloc(size_t count, size_t size) {
    if (count && size > SIZE_MAX / count) return NULL;
    size_t total = count * size;
    void *p = malloc(total);
    if (p) memset(p, 0, total);
    return p;
}

static inline void *realloc(void *p, size_t size) {
    if (!p) return malloc(size);
    if (!size) {
        free(p);
        return NULL;
    }
    exact_wasm_block_t_ *b = ((exact_wasm_block_t_ *)p) - 1;
    if (b->size >= size) return p;
    void *q = malloc(size);
    if (!q) return NULL;
    memcpy(q, p, b->size);
    free(p);
    return q;
}
#endif
#elif defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include <stdlib.h>
#include <string.h>
#else
#include <pthread.h>
#include <stdlib.h>
#include <string.h>
#endif

#if defined(__wasm__)
typedef int exact_lock_t_;
typedef int exact_cond_t_;
static inline void exact_lock_init_(exact_lock_t_ *l) { (void)l; }
static inline void exact_lock_destroy_(exact_lock_t_ *l) { (void)l; }
static inline void exact_lock_acquire_(exact_lock_t_ *l) { (void)l; }
static inline void exact_lock_release_(exact_lock_t_ *l) { (void)l; }
static inline void exact_cond_init_(exact_cond_t_ *c) { (void)c; }
static inline void exact_cond_destroy_(exact_cond_t_ *c) { (void)c; }
static inline void exact_cond_broadcast_(exact_cond_t_ *c) { (void)c; }
static inline void exact_cond_wait_(exact_cond_t_ *c, exact_lock_t_ *l) { (void)c; (void)l; }
#elif defined(_WIN32)
typedef CRITICAL_SECTION exact_lock_t_;
typedef CONDITION_VARIABLE exact_cond_t_;
static inline void exact_lock_init_(exact_lock_t_ *l) { InitializeCriticalSection(l); }
static inline void exact_lock_destroy_(exact_lock_t_ *l) { DeleteCriticalSection(l); }
static inline void exact_lock_acquire_(exact_lock_t_ *l) { EnterCriticalSection(l); }
static inline void exact_lock_release_(exact_lock_t_ *l) { LeaveCriticalSection(l); }
static inline void exact_cond_init_(exact_cond_t_ *c) { InitializeConditionVariable(c); }
static inline void exact_cond_destroy_(exact_cond_t_ *c) { (void)c; }
static inline void exact_cond_broadcast_(exact_cond_t_ *c) { WakeAllConditionVariable(c); }
static inline void exact_cond_wait_(exact_cond_t_ *c, exact_lock_t_ *l) {
    SleepConditionVariableCS(c, l, INFINITE);
}
#else
typedef pthread_mutex_t exact_lock_t_;
typedef pthread_cond_t exact_cond_t_;
static inline void exact_lock_init_(exact_lock_t_ *l) { pthread_mutex_init(l, NULL); }
static inline void exact_lock_destroy_(exact_lock_t_ *l) { pthread_mutex_destroy(l); }
static inline void exact_lock_acquire_(exact_lock_t_ *l) { pthread_mutex_lock(l); }
static inline void exact_lock_release_(exact_lock_t_ *l) { pthread_mutex_unlock(l); }
static inline void exact_cond_init_(exact_cond_t_ *c) { pthread_cond_init(c, NULL); }
static inline void exact_cond_destroy_(exact_cond_t_ *c) { pthread_cond_destroy(c); }
static inline void exact_cond_broadcast_(exact_cond_t_ *c) { pthread_cond_broadcast(c); }
static inline void exact_cond_wait_(exact_cond_t_ *c, exact_lock_t_ *l) { pthread_cond_wait(c, l); }
#endif

#include "exact_json.h"
#include "exact_slab.h"

/* --- View reading helper --- */
static inline bool exact_view_read(const exact_view *view, size_t from, size_t length, uint8_t *into) {
    if (!view || (length && !into)) return false;
#ifdef __wasm__
    uint8_t empty = 0;
    return exact_wasm_read(view->handle, from, length, length ? into : &empty) == 0;
#else
    if (length && !view->bytes.data) return false;
    if (from > view->bytes.length || length > view->bytes.length - from) return false;
    if (length) memcpy(into, view->bytes.data + from, length);
    return true;
#endif
}

/* --- Runtime: turns, per-turn arena, concurrent HTTP, spawn, drop hooks, unified tables --- */
typedef struct exact_runtime exact_runtime;
typedef struct exact_call exact_call;
typedef struct exact_held_ exact_held_;

typedef struct {
    exact_slab_buf_ *owned;
    exact_held_ *held;
} exact_table_ref_;

typedef struct {
    bool ok;
    uint16_t status;
    const exact_header *headers;
    size_t header_count;
    exact_bytes body;
    exact_str error;
    int error_kind; /* `EXACT_NET_ERR_*` when `ok` is false */
    exact_runtime *rt;
} exact_http_reply;

typedef void (*exact_http_cb)(exact_call *call, const exact_http_reply *reply, void *userdata);
typedef void (*exact_drop_cb)(void *userdata);

typedef struct exact_arena_node_ {
    struct exact_arena_node_ *next;
    uint64_t align_;
} exact_arena_node_;

typedef struct exact_drop_hook_ {
    exact_drop_cb fn;
    void *userdata;
    struct exact_drop_hook_ *next;
} exact_drop_hook_;

struct exact_call {
    uint64_t id;
    exact_runtime *rt;
    bool answered;
    exact_drop_hook_ *drops;
    struct exact_call *next;
};

typedef struct exact_pending_req_ {
    uint64_t call_id;
    uint64_t req_id;
    exact_http_cb on_reply;
    exact_drop_cb on_drop;
    void *userdata;
    struct exact_pending_req_ *next;
} exact_pending_req_;

typedef struct exact_work_item_ {
    uint64_t call_id;
    uint64_t req_id;
    uint64_t ws_seq;
    uint8_t kind;
    exact_buf record;
    exact_buf suffix;
    uint8_t *body;
    size_t body_len;
    bool has_body;
    uint8_t **extra_views;
    size_t *extra_view_lens;
    size_t extra_view_count;
    uint8_t *tail;
    size_t tail_len;
    bool has_timeout;
    uint64_t timeout_ms;
    bool is_bytes_sample;
    bool has_main_closure;
    exact_main_closure main_closure;
    exact_slab_buf_ *owned_table;
    exact_held_ *held_table;
    struct exact_work_item_ *next;
} exact_work_item_;

typedef struct exact_u64_node_ {
    uint64_t value;
    struct exact_u64_node_ *next;
} exact_u64_node_;

typedef struct exact_str_node_ {
    char *text;
    struct exact_str_node_ *next;
} exact_str_node_;

typedef struct exact_shared_ {
    exact_host host;
    size_t refs;
    bool turning;
    bool closed;
    bool wake_pending;
    bool pending_refresh_all;
    exact_held_ *held_list;
    exact_u64_node_ *free_handles;
    exact_str_node_ *pending_refreshes;
    exact_lock_t_ mu;
    exact_cond_t_ cv;
} exact_shared_;

struct exact_held_ {
    exact_shared_ *shared;
    uint64_t handle;
    exact_bytes bytes;
    uint8_t *wasm_copy;
    size_t refs;
    bool pending_keep;
    bool kept_sent;
    struct exact_held_ *next;
};

typedef bool (*exact_dispatch_fn_)(
    void *app, exact_call *call, exact_str source, exact_val_r *args,
    const exact_view *views, size_t view_count
);

typedef void (*exact_event_cb)(
    void *app, exact_runtime *rt, int kind, exact_val_r *r,
    uint32_t fields, const exact_batch *events
);

typedef struct {
    size_t app_size;
    void (*app_open)(void *app, exact_runtime *rt);
    void (*app_close)(void *app);
    exact_dispatch_fn_ dispatch;
    void (*post_events)(void *app, exact_runtime *rt);
} exact_hooks_;

struct exact_svc_state_;
struct exact_net_state_;

struct exact_runtime {
    /* While a call is dropped or the library closes, C++ leaves the waiting coroutines asleep:
     * their frames are destroyed right after, and must not run on. */
    bool closing;
    bool dropping;
    uint64_t dropping_call;
    exact_shared_ *shared;
    exact_hooks_ hooks;
    exact_event_cb on_event;
    void *app;
    bool after_failure;
    bool reopen;
    uint64_t turn_seq;
    uint64_t next_req;
    exact_call *calls;
    exact_pending_req_ *reqs;
    struct exact_svc_state_ *svc;
    struct exact_net_state_ *net;
    exact_work_item_ *work_head;
    exact_work_item_ *work_tail;
    exact_arena_node_ *arena;
    /* Output batch buffers alive until release(). */
    exact_buf out_records;
    exact_view *out_views;
    uint8_t **out_bodies;
    exact_slab_buf_ **out_slabs;
    size_t out_view_count;
};

static inline void *exact_arena_alloc(exact_runtime *rt, size_t n) {
    if (n > SIZE_MAX - 7u - sizeof(exact_arena_node_)) abort();
    size_t aligned = n ? ((n + 7u) & ~(size_t)7u) : 8u;
    exact_arena_node_ *node = (exact_arena_node_ *)malloc(sizeof(exact_arena_node_) + aligned);
    if (!node) abort();
    node->next = rt->arena;
    rt->arena = node;
    return (void *)(node + 1);
}

static inline void exact_arena_clear_(exact_runtime *rt) {
    exact_arena_node_ *cur = rt->arena;
    while (cur) {
        exact_arena_node_ *next = cur->next;
        free(cur);
        cur = next;
    }
    rt->arena = NULL;
}

static inline exact_runtime *exact_call_runtime(exact_call *call) { return call->rt; }
static inline uint64_t exact_call_id(const exact_call *call) { return call ? call->id : 0u; }
static inline void *exact_call_app(exact_call *call) { return call->rt->app; }
static inline bool exact_after_failure(exact_runtime *rt) { return rt->after_failure; }
static inline void exact_reopen(exact_runtime *rt) { rt->reopen = true; }
static inline uint64_t exact_next_req_id(exact_runtime *rt) { return ++rt->next_req; }
static inline void exact_set_event_handler(exact_runtime *rt, exact_event_cb fn) { rt->on_event = fn; }

static inline void exact_work_push_(exact_runtime *rt, exact_work_item_ *item) {
    item->next = NULL;
    if (rt->work_tail) rt->work_tail->next = item;
    else rt->work_head = item;
    rt->work_tail = item;
}

static inline void exact_call_on_drop(exact_call *call, exact_drop_cb fn, void *userdata) {
    if (!call || !fn) return;
    exact_drop_hook_ *h = (exact_drop_hook_ *)malloc(sizeof(exact_drop_hook_));
    if (!h) abort();
    h->fn = fn;
    h->userdata = userdata;
    h->next = call->drops;
    call->drops = h;
}

static inline void exact_call_unlink_(exact_runtime *rt, exact_call *call, bool run_drops) {
    for (exact_call **p = &rt->calls; *p; p = &(*p)->next) {
        if (*p == call) { *p = call->next; break; }
    }
    exact_drop_hook_ *h = call->drops;
    while (h) {
        exact_drop_hook_ *next = h->next;
        if (run_drops && h->fn) h->fn(h->userdata);
        free(h);
        h = next;
    }
    free(call);
}

static inline exact_call *exact_call_find_(exact_runtime *rt, uint64_t id) {
    for (exact_call *c = rt->calls; c; c = c->next) {
        if (c->id == id) return c;
    }
    return NULL;
}

static inline exact_call *exact_call_by_id(exact_runtime *rt, uint64_t id) {
    return exact_call_find_(rt, id);
}

static inline exact_bytes exact_view_bytes(exact_runtime *rt, const exact_view *v) {
    exact_bytes out = { NULL, v ? v->bytes.length : 0u };
    if (!v || v->bytes.length == 0u) return out;
#ifdef __wasm__
    uint8_t *copy = (uint8_t *)exact_arena_alloc(rt, v->bytes.length);
    if (!exact_view_read(v, 0u, v->bytes.length, copy)) { out.length = 0u; return out; }
    out.data = copy;
#else
    (void)rt;
    out.data = v->bytes.data;
#endif
    return out;
}

static inline void exact_work_raw(
    exact_runtime *rt, uint64_t call_id, const exact_buf *prefix,
    const uint8_t *view_data, size_t view_len, bool has_view, const exact_buf *suffix
) {
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call_id;
    item->kind = 0u;
    if (prefix && prefix->len) exact_buf_append(&item->record, prefix->data, prefix->len);
    if (has_view) {
        item->has_body = true;
        item->body_len = view_len;
        if (view_len && view_data) {
            item->body = (uint8_t *)malloc(view_len);
            if (!item->body) abort();
            memcpy(item->body, view_data, view_len);
        }
    }
    if (suffix && suffix->len) exact_buf_append(&item->suffix, suffix->data, suffix->len);
    exact_work_push_(rt, item);
}

static inline void exact_answer_encoded_(exact_call *call, const uint8_t *val, size_t val_len) {
    if (!call || call->answered) return;
    call->answered = true;
    exact_runtime *rt = call->rt;
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->kind = EXACT_ANSWER;
    exact_val_w_list(&item->record, 3u);
    exact_val_w_f64(&item->record, (double)EXACT_ANSWER);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_buf_append(&item->record, val, val_len);
    exact_work_push_(rt, item);
    exact_call_unlink_(rt, call, false);
}

static inline void exact_fail_str(exact_call *call, exact_str code, exact_str message) {
    if (!call || call->answered) return;
    call->answered = true;
    exact_runtime *rt = call->rt;
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->kind = EXACT_FAIL;
    exact_val_w_list(&item->record, 4u);
    exact_val_w_f64(&item->record, (double)EXACT_FAIL);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_val_w_str(&item->record, code);
    exact_val_w_str(&item->record, message);
    exact_work_push_(rt, item);
    exact_call_unlink_(rt, call, false);
}

static inline void exact_fail(exact_call *call, const char *code, const char *message) {
    exact_fail_str(call, exact_str_from_cstr(code), exact_str_from_cstr(message));
}

static inline exact_held_ *exact_held_acquire_(exact_runtime *rt, exact_view view) {
    exact_shared_ *sh = rt->shared;
    exact_lock_acquire_(&sh->mu);
    for (exact_held_ *h = sh->held_list; h; h = h->next) {
        if (h->handle == view.handle) {
            h->refs++;
            exact_lock_release_(&sh->mu);
            return h;
        }
    }
    exact_held_ *h = (exact_held_ *)calloc(1, sizeof(exact_held_));
    if (!h) abort();
    h->shared = sh;
    h->handle = view.handle;
    h->bytes = view.bytes;
    h->refs = 1u;
    h->pending_keep = true;
    h->kept_sent = false;
    h->next = sh->held_list;
    sh->held_list = h;
    exact_lock_release_(&sh->mu);
    return h;
}

static inline exact_held_ *exact_held_retain_(exact_held_ *h) {
    if (!h) return NULL;
    exact_lock_acquire_(&h->shared->mu);
    h->refs++;
    exact_lock_release_(&h->shared->mu);
    return h;
}

static inline void exact_held_release_(exact_held_ *h) {
    if (!h) return;
    exact_shared_ *sh = h->shared;
    exact_lock_acquire_(&sh->mu);
    if (--h->refs > 0) {
        exact_lock_release_(&sh->mu);
        return;
    }
    for (exact_held_ **p = &sh->held_list; *p; p = &(*p)->next) {
        if (*p == h) { *p = h->next; break; }
    }
    bool wake_now = false;
    if (h->kept_sent) {
        exact_u64_node_ *node = (exact_u64_node_ *)malloc(sizeof(exact_u64_node_));
        if (!node) abort();
        node->value = h->handle;
        node->next = sh->free_handles;
        sh->free_handles = node;
        wake_now = !sh->turning;
    }
    exact_host host = sh->host;
    if (!sh->held_list) exact_cond_broadcast_(&sh->cv);
    exact_lock_release_(&sh->mu);
    free(h->wasm_copy);
    free(h);
    if (wake_now) {
#ifndef __wasm__
        if (host.wake) host.wake(host.context, host.opening);
#else
        exact_wasm_wake(host.opening);
#endif
    }
}

static inline exact_bytes exact_held_bytes_(exact_held_ *h) {
    if (!h) { exact_bytes e = { NULL, 0 }; return e; }
#ifdef __wasm__
    if (!h->wasm_copy && h->bytes.length > 0) {
        h->wasm_copy = (uint8_t *)malloc(h->bytes.length);
        if (!h->wasm_copy) abort();
        if (exact_wasm_read(h->handle, 0, h->bytes.length, h->wasm_copy) != 0) {
            free(h->wasm_copy);
            h->wasm_copy = NULL;
            exact_bytes e = { NULL, 0 };
            return e;
        }
    }
    exact_bytes out = { h->wasm_copy, h->bytes.length };
    return out;
#else
    return h->bytes;
#endif
}

static inline exact_table_ref_ exact_table_ref_from_view_(exact_runtime *rt, exact_view view) {
    exact_table_ref_ r = { NULL, exact_held_acquire_(rt, view) };
    return r;
}

static inline exact_table_ref_ exact_table_ref_from_owned_(exact_slab_buf_ *buf) {
    exact_table_ref_ r = { buf, NULL };
    return r;
}

static inline exact_table_ref_ exact_table_ref_retain_(exact_table_ref_ r) {
    exact_table_ref_ out = {
        r.owned ? exact_slab_buf_retain_(r.owned) : NULL,
        r.held ? exact_held_retain_(r.held) : NULL,
    };
    return out;
}

static inline void exact_table_ref_release_(exact_table_ref_ *r) {
    if (!r) return;
    if (r->owned) { exact_slab_buf_release_(r->owned); r->owned = NULL; }
    if (r->held) { exact_held_release_(r->held); r->held = NULL; }
}

static inline exact_bytes exact_table_ref_bytes_(exact_table_ref_ r) {
    if (r.owned) {
        exact_bytes b = { r.owned->bytes, r.owned->length };
        return b;
    }
    if (r.held) return exact_held_bytes_(r.held);
    exact_bytes e = { NULL, 0 };
    return e;
}

static inline bool exact_table_ref_into_direct_view_(
    exact_table_ref_ *r, uint64_t schema_id, size_t stride, bool has_null_mask, exact_view *out
) {
    if (!r || !out) return false;
    if (r->owned) {
        exact_slab_buf_ *buf = r->owned;
        r->owned = NULL;
        *out = exact_slab_buf_into_direct_view_(buf);
        return true;
    }
    if (r->held) {
        exact_bytes b = exact_held_bytes_(r->held);
        exact_slab_buf_ *buf = exact_slab_buf_from_bytes_(
            b.data, b.length, schema_id, stride, has_null_mask);
        exact_held_release_(r->held);
        r->held = NULL;
        if (!buf) return false;
        *out = exact_slab_buf_into_direct_view_(buf);
        return true;
    }
    return false;
}

static inline void exact_answer_table_(exact_call *call, exact_table_ref_ ref) {
    if (!call || call->answered) return;
    if (!ref.owned && !ref.held) {
        exact_fail(call, "E_TABLE", "cannot answer with an empty table handle");
        return;
    }
    call->answered = true;
    exact_runtime *rt = call->rt;
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    if (ref.owned) {
        item->kind = EXACT_ANSWER_VIEW;
        item->owned_table = exact_slab_buf_retain_(ref.owned);
        exact_val_w_list(&item->record, 3u);
        exact_val_w_f64(&item->record, (double)EXACT_ANSWER_VIEW);
        exact_val_w_f64(&item->record, (double)call->id);
    } else {
        item->kind = EXACT_ANSWER_HANDLE;
        item->held_table = exact_held_retain_(ref.held);
        exact_val_w_list(&item->record, 3u);
        exact_val_w_f64(&item->record, (double)EXACT_ANSWER_HANDLE);
        exact_val_w_f64(&item->record, (double)call->id);
        exact_val_w_f64(&item->record, (double)ref.held->handle);
    }
    exact_work_push_(rt, item);
    exact_call_unlink_(rt, call, false);
}

/* --- Core open / turn / release / close implementation --- */
static inline void *exact_rt_open_(const exact_host *host, exact_hooks_ hooks) {
    if (!host) return NULL;
    exact_runtime *rt = (exact_runtime *)calloc(1, sizeof(exact_runtime));
    exact_shared_ *sh = (exact_shared_ *)calloc(1, sizeof(exact_shared_));
    if (!rt || !sh) { free(rt); free(sh); return NULL; }
    sh->host = *host;
    sh->refs = 1u;
    exact_lock_init_(&sh->mu);
    exact_cond_init_(&sh->cv);
    rt->shared = sh;
    rt->hooks = hooks;
    return rt;
}

static inline void exact_rt_release_(void *raw) {
    exact_runtime *rt = (exact_runtime *)raw;
    if (!rt) return;
    exact_buf_free(&rt->out_records);
    for (size_t i = 0; i < rt->out_view_count; i++) {
        free(rt->out_bodies[i]);
        exact_slab_buf_release_(rt->out_slabs[i]);
    }
    free(rt->out_bodies);
    free(rt->out_slabs);
    free(rt->out_views);
    rt->out_bodies = NULL;
    rt->out_slabs = NULL;
    rt->out_views = NULL;
    rt->out_view_count = 0;
}

static inline void exact_work_free_(exact_work_item_ *d) {
    exact_buf_free(&d->record);
    exact_buf_free(&d->suffix);
    free(d->body);
    if (d->extra_views) {
        for (size_t i = 0; i < d->extra_view_count; i++) free(d->extra_views[i]);
        free(d->extra_views);
        free(d->extra_view_lens);
    }
    free(d->tail);
    if (d->has_main_closure && d->main_closure.drop_ctx) {
        d->main_closure.drop_ctx(d->main_closure.user_data);
    }
    exact_slab_buf_release_(d->owned_table);
    exact_held_release_(d->held_table);
    free(d);
}

static inline bool exact_f64_to_u64_(double v, uint64_t *out) {
    if (!exact_is_finite_(v) || v < 0.0 || v >= 9007199254740992.0) return false;
    uint64_t u = (uint64_t)v;
    if ((double)u != v) return false;
    *out = u;
    return true;
}

#include "exact_services.h"
#include "exact_net.h"

static inline void exact_rt_drop_call_(exact_runtime *rt, uint64_t call_id) {
    rt->dropping = true;
    rt->dropping_call = call_id;
    for (exact_work_item_ **p = &rt->work_head; *p; ) {
        if ((*p)->call_id == call_id) {
            exact_work_item_ *d = *p;
            *p = d->next;
            exact_work_free_(d);
        } else {
            p = &(*p)->next;
        }
    }
    rt->work_tail = NULL;
    for (exact_work_item_ *w = rt->work_head; w; w = w->next) rt->work_tail = w;

    for (;;) {
        exact_pending_req_ *hit = NULL;
        for (exact_pending_req_ **p = &rt->reqs; *p; p = &(*p)->next) {
            if ((*p)->call_id == call_id) {
                hit = *p;
                *p = hit->next;
                break;
            }
        }
        if (!hit) break;
        if (hit->on_drop) hit->on_drop(hit->userdata);
        free(hit);
    }
    exact_svc_drop_call_(rt, call_id);
    exact_net_drop_call_(rt, call_id);
    exact_call *c = exact_call_find_(rt, call_id);
    if (c) exact_call_unlink_(rt, c, true);
    rt->dropping = false;
}

static inline int32_t exact_turn_bad_(exact_runtime *rt) {
    exact_lock_acquire_(&rt->shared->mu);
    rt->shared->turning = false;
    exact_lock_release_(&rt->shared->mu);
    exact_arena_clear_(rt);
    return 2;
}

static inline int32_t exact_rt_turn_(void *raw, const exact_batch *events, exact_batch *work) {
    exact_runtime *rt = (exact_runtime *)raw;
    if (!rt || !events || !work) return 2;
    work->records.data = NULL;
    work->records.length = 0;
    work->views = NULL;
    work->view_count = 0;

    exact_lock_acquire_(&rt->shared->mu);
    rt->shared->turning = true;
    exact_lock_release_(&rt->shared->mu);

    exact_val_r r = { events->records.data, events->records.length, 0 };
    uint32_t count = 0;
    if (events->records.length > 0) {
        if (!exact_val_r_list(&r, &count)) return exact_turn_bad_(rt);
    }
    for (uint32_t i = 0; i < count; i++) {
        uint32_t fields = 0;
        double kind_f = 0.0;
        uint64_t kind_u = 0;
        if (!exact_val_r_list(&r, &fields) || fields < 1u || !exact_val_r_f64(&r, &kind_f)
            || !exact_f64_to_u64_(kind_f, &kind_u) || kind_u > 255u) {
            return exact_turn_bad_(rt);
        }
        int kind = (int)kind_u;
        if (kind == EXACT_OPENED && fields == 2u) {
            bool af = false;
            if (!exact_val_r_bool(&r, &af)) return exact_turn_bad_(rt);
            rt->after_failure = af;
            if (rt->hooks.app_size > 0) {
                rt->app = calloc(1, rt->hooks.app_size);
                if (!rt->app) abort();
            }
            if (rt->hooks.app_open) rt->hooks.app_open(rt->app, rt);
        } else if (kind == EXACT_CALL && fields == 5u) {
            double id_f = 0.0;
            uint64_t call_id = 0;
            exact_str source = { NULL, 0 };
            if (!exact_val_r_f64(&r, &id_f) || !exact_f64_to_u64_(id_f, &call_id)
                || !exact_val_r_str(&r, &source)) {
                return exact_turn_bad_(rt);
            }
            size_t args_start = r.pos;
            if (!exact_val_r_skip(&r)) return exact_turn_bad_(rt);
            size_t args_end = r.pos;
            uint32_t place_count = 0;
            if (!exact_val_r_list(&r, &place_count)) return exact_turn_bad_(rt);
            if ((size_t)place_count > SIZE_MAX / sizeof(exact_view)) return exact_turn_bad_(rt);
            exact_view *tables = place_count
                ? (exact_view *)exact_arena_alloc(rt, (size_t)place_count * sizeof(exact_view))
                : NULL;
            for (uint32_t t = 0; t < place_count; t++) {
                double pf = 0.0;
                uint64_t pu = 0;
                if (!exact_val_r_f64(&r, &pf) || !exact_f64_to_u64_(pf, &pu)
                    || pu >= (uint64_t)events->view_count) {
                    return exact_turn_bad_(rt);
                }
                tables[t] = events->views[(size_t)pu];
            }
            exact_call *call = (exact_call *)calloc(1, sizeof(exact_call));
            if (!call) abort();
            call->id = call_id;
            call->rt = rt;
            call->next = rt->calls;
            rt->calls = call;
            exact_val_r args_r = { r.data + args_start, args_end - args_start, 0 };
            if (!rt->hooks.dispatch || !rt->hooks.dispatch(rt->app, call, source, &args_r, tables, place_count)) {
                exact_fail_str(call, exact_str_lit("E_UNKNOWN"), source);
            }
        } else if (kind == EXACT_DROPPED && fields == 2u) {
            double id_f = 0.0;
            uint64_t drop_id = 0;
            if (!exact_val_r_f64(&r, &id_f) || !exact_f64_to_u64_(id_f, &drop_id)) {
                return exact_turn_bad_(rt);
            }
            exact_rt_drop_call_(rt, drop_id);
        } else if (kind == EXACT_REPLY && fields == 5u) {
            double req_f = 0.0, status_f = 0.0, place_f = 0.0;
            uint64_t req_id = 0, status_u = 0, place_u = 0;
            uint32_t hcount = 0;
            if (!exact_val_r_f64(&r, &req_f) || !exact_f64_to_u64_(req_f, &req_id)
                || !exact_val_r_f64(&r, &status_f) || !exact_f64_to_u64_(status_f, &status_u)
                || status_u > 65535u
                || !exact_val_r_list(&r, &hcount)) {
                return exact_turn_bad_(rt);
            }
            if ((size_t)hcount > SIZE_MAX / sizeof(exact_header)) return exact_turn_bad_(rt);
            exact_header *hdrs = hcount
                ? (exact_header *)exact_arena_alloc(rt, (size_t)hcount * sizeof(exact_header))
                : NULL;
            for (uint32_t h = 0; h < hcount; h++) {
                uint32_t pair = 0;
                if (!exact_val_r_list(&r, &pair) || pair != 2u
                    || !exact_val_r_str(&r, &hdrs[h].name)
                    || !exact_val_r_str(&r, &hdrs[h].value)) {
                    return exact_turn_bad_(rt);
                }
            }
            if (!exact_val_r_f64(&r, &place_f) || !exact_f64_to_u64_(place_f, &place_u)
                || place_u >= (uint64_t)events->view_count) {
                return exact_turn_bad_(rt);
            }
            const exact_view *v = &events->views[(size_t)place_u];
            exact_bytes body = { NULL, v->bytes.length };
            if (v->bytes.length > 0) {
#ifdef __wasm__
                uint8_t *copy = (uint8_t *)exact_arena_alloc(rt, v->bytes.length);
                if (!exact_view_read(v, 0, v->bytes.length, copy)) return exact_turn_bad_(rt);
                body.data = copy;
#else
                body.data = v->bytes.data;
#endif
            }
            exact_pending_req_ *hit = NULL;
            for (exact_pending_req_ **p = &rt->reqs; *p; p = &(*p)->next) {
                if ((*p)->req_id == req_id) { hit = *p; *p = hit->next; break; }
            }
            if (hit) {
                exact_call *call = (hit->call_id == EXACT_SESSION)
                    ? NULL : exact_call_find_(rt, hit->call_id);
                if (hit->call_id == EXACT_SESSION || call != NULL) {
                    exact_http_reply rep;
                    rep.ok = true;
                    rep.status = (uint16_t)status_u;
                    rep.headers = hdrs;
                    rep.header_count = hcount;
                    rep.body = body;
                    rep.error = exact_str_lit("");
                    rep.error_kind = 0;
                    rep.rt = rt;
                    if (hit->on_reply) hit->on_reply(call, &rep, hit->userdata);
                } else if (hit->on_drop) {
                    hit->on_drop(hit->userdata);
                }
                free(hit);
            }
        } else if (kind == EXACT_REPLY_FAILED && fields == 4u) {
            double req_f = 0.0, why_f = 0.0;
            uint64_t req_id = 0;
            exact_str why = { NULL, 0 };
            if (!exact_val_r_f64(&r, &req_f) || !exact_f64_to_u64_(req_f, &req_id)
                || !exact_val_r_str(&r, &why) || !exact_val_r_f64(&r, &why_f)) {
                return exact_turn_bad_(rt);
            }
            exact_pending_req_ *hit = NULL;
            for (exact_pending_req_ **p = &rt->reqs; *p; p = &(*p)->next) {
                if ((*p)->req_id == req_id) { hit = *p; *p = hit->next; break; }
            }
            if (hit) {
                exact_call *call = (hit->call_id == EXACT_SESSION)
                    ? NULL : exact_call_find_(rt, hit->call_id);
                if (hit->call_id == EXACT_SESSION || call != NULL) {
                    exact_http_reply rep;
                    memset(&rep, 0, sizeof(rep));
                    rep.ok = false;
                    rep.error = why;
                    rep.error_kind = (int)why_f;
                    rep.rt = rt;
                    if (hit->on_reply) hit->on_reply(call, &rep, hit->userdata);
                } else if (hit->on_drop) {
                    hit->on_drop(hit->userdata);
                }
                free(hit);
            }
        } else if (kind == EXACT_KEPT && fields == 3u) {
            double h_f = 0.0;
            uint64_t handle = 0;
            bool ok = false;
            if (!exact_val_r_f64(&r, &h_f) || !exact_f64_to_u64_(h_f, &handle)
                || !exact_val_r_bool(&r, &ok)) {
                return exact_turn_bad_(rt);
            }
            if (!ok) {
                /* WebAssembly rejected an auto-keep (256 MiB cap): do not emit RELEASE later. */
                exact_lock_acquire_(&rt->shared->mu);
                for (exact_held_ *h = rt->shared->held_list; h; h = h->next) {
                    if (h->handle == handle) { h->kept_sent = false; break; }
                }
                exact_lock_release_(&rt->shared->mu);
            }
        } else {
            size_t ev_start = r.pos;
            int handled = exact_svc_handle_event_(rt, events, kind, fields, &r);
            if (handled == 0) {
                handled = exact_net_handle_event_(rt, events, kind, fields, &r);
            }
            if (handled < 0) return exact_turn_bad_(rt);
            if (handled == 0) {
                for (uint32_t f = 1u; f < fields; f++) {
                    if (!exact_val_r_skip(&r)) return exact_turn_bad_(rt);
                }
            }
            if (handled != 1 && rt->on_event) {
                exact_val_r ev_r = { r.data + ev_start, r.pos - ev_start, 0u };
                rt->on_event(rt->app, rt, kind, &ev_r, fields, events);
            }
        }
    }

    exact_svc_drain_pending_(rt);
    if (rt->hooks.post_events) rt->hooks.post_events(rt->app, rt);

    /* Emit work records. On wasm32, split across turns under EXACT_WASM_RECORDS / EXACT_WASM_BYTES
     * while reserving room for pending auto-keeps; native hosts impose no batch limit. */
    exact_buf_init(&rt->out_records);
    if (!exact_val_w_list(&rt->out_records, 0u)) abort();
    uint32_t emitted = 0;
    size_t body_bytes = 0;
#ifdef __wasm__
    size_t room = EXACT_WASM_RECORDS - 1u;
    size_t max_bytes = EXACT_WASM_BYTES;
    size_t max_records = EXACT_WASM_RECORDS;
    size_t pending_keeps = 0;
    exact_lock_acquire_(&rt->shared->mu);
    for (exact_held_ *h = rt->shared->held_list; h; h = h->next) {
        if (h->pending_keep) pending_keeps++;
    }
    exact_lock_release_(&rt->shared->mu);
    size_t work_room = (room > pending_keeps) ? (room - pending_keeps) : 0u;
    size_t keep_byte_reserve = pending_keeps * 24u;
#else
    size_t room = (size_t)UINT32_MAX - 1u;
    size_t max_bytes = SIZE_MAX;
    size_t max_records = (size_t)UINT32_MAX;
    size_t work_room = room;
    size_t keep_byte_reserve = 0u;
#endif
    bool more = false;
    size_t view_cap = 0;

    while (rt->work_head) {
        exact_work_item_ *item = rt->work_head;
        size_t extra_rec = item->record.len + item->suffix.len + item->tail_len
            + (item->kind == 0u && item->has_body ? 10u : 0u);
        size_t extra_body = item->has_body ? item->body_len : 0u;
        exact_svc_item_extra_(item, &extra_rec, &extra_body);
        exact_net_item_extra_(item, &extra_rec, &extra_body);
        size_t projected = rt->out_records.len + extra_rec + body_bytes + extra_body
            + keep_byte_reserve + 64u;
        if (emitted >= work_room || projected > max_bytes) {
            if (emitted == 0) {
                rt->work_head = item->next;
                if (!rt->work_head) rt->work_tail = NULL;
                if (item->kind == EXACT_SEND) {
                    exact_pending_req_ *hit = NULL;
                    for (exact_pending_req_ **p = &rt->reqs; *p; p = &(*p)->next) {
                        if ((*p)->req_id == item->req_id) { hit = *p; *p = hit->next; break; }
                    }
                    if (hit) {
                        exact_call *c = hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
                        exact_http_reply rep;
                        memset(&rep, 0, sizeof(rep));
                        rep.ok = false;
                        rep.error = exact_str_lit("WebAssembly memory limit: payload exceeds 16 MiB batch limit");
                        rep.rt = rt;
                        if (hit->on_reply && (hit->call_id == EXACT_SESSION || c)) {
                            hit->on_reply(c, &rep, hit->userdata);
                        } else if (hit->on_drop) {
                            hit->on_drop(hit->userdata);
                        }
                        free(hit);
                    }
                } else if (!exact_svc_refuse_wasm_(rt, item)
                    && !exact_net_refuse_wasm_(rt, item)
                    && item->call_id != EXACT_SESSION) {
                    exact_val_w_list(&rt->out_records, 4u);
                    exact_val_w_f64(&rt->out_records, (double)EXACT_FAIL);
                    exact_val_w_f64(&rt->out_records, (double)item->call_id);
                    exact_val_w_cstr(&rt->out_records, "E_TOO_LARGE");
                    exact_val_w_cstr(&rt->out_records, "WebAssembly memory limit: payload exceeds 16 MiB batch limit");
                    emitted++;
                }
                exact_work_free_(item);
                continue;
            }
            more = true;
            break;
        }
        rt->work_head = item->next;
        if (!rt->work_head) rt->work_tail = NULL;

        exact_buf_append(&rt->out_records, item->record.data, item->record.len);
        if (item->kind == EXACT_SEND) {
            if (item->has_body) {
                exact_out_push_body_(rt, item, &view_cap, &body_bytes);
            } else {
                exact_val_w_none(&rt->out_records);
            }
            if (item->has_timeout) {
                exact_val_w_some(&rt->out_records);
                exact_val_w_f64(&rt->out_records, (double)item->timeout_ms);
            } else {
                exact_val_w_none(&rt->out_records);
            }
        } else if (item->kind == EXACT_ANSWER_VIEW && item->owned_table) {
            size_t place = exact_svc_push_slab_view_(rt, item->owned_table, &view_cap, &body_bytes);
            item->owned_table = NULL;
            exact_val_w_f64(&rt->out_records, (double)place);
        } else if (item->kind == 0u) {
            if (item->has_body) {
                exact_out_push_body_(rt, item, &view_cap, &body_bytes);
            }
            if (item->suffix.len > 0u) {
                exact_buf_append(&rt->out_records, item->suffix.data, item->suffix.len);
            }
        } else if (item->kind == EXACT_ANSWER_HANDLE && item->held_table) {
            /* Drop the hold AFTER writing ANSWER_HANDLE: skips KEEP+RELEASE if same-turn,
             * or queues RELEASE right after ANSWER_HANDLE in this batch if kept earlier. */
            exact_held_release_(item->held_table);
            item->held_table = NULL;
        } else {
            exact_svc_emit_work_item_(rt, item, &view_cap, &body_bytes);
            exact_net_emit_work_item_(rt, item, &view_cap, &body_bytes);
        }
        emitted++;
        exact_work_free_(item);
    }

    /* Emit EXACT_KEEP for any incoming table still held past this turn, then EXACT_RELEASE for
     * previously kept tables whose last reference dropped. */
    exact_u64_node_ *auto_keeps = NULL;
    exact_u64_node_ *frees = NULL;
    exact_lock_acquire_(&rt->shared->mu);
    for (exact_held_ *h = rt->shared->held_list; h; h = h->next) {
        if (h->pending_keep) {
            h->pending_keep = false;
            h->kept_sent = true;
            exact_u64_node_ *n = (exact_u64_node_ *)malloc(sizeof(exact_u64_node_));
            if (!n) abort();
            n->value = h->handle;
            n->next = auto_keeps;
            auto_keeps = n;
        }
    }
    frees = rt->shared->free_handles;
    rt->shared->free_handles = NULL;
    exact_lock_release_(&rt->shared->mu);

    while (auto_keeps && emitted < room) {
        exact_u64_node_ *n = auto_keeps;
        auto_keeps = n->next;
        exact_val_w_list(&rt->out_records, 2u);
        exact_val_w_f64(&rt->out_records, (double)EXACT_KEEP);
        exact_val_w_f64(&rt->out_records, (double)n->value);
        emitted++;
        free(n);
    }
    while (auto_keeps) {
        exact_u64_node_ *n = auto_keeps;
        auto_keeps = n->next;
        exact_lock_acquire_(&rt->shared->mu);
        for (exact_held_ *h = rt->shared->held_list; h; h = h->next) {
            if (h->handle == n->value) { h->kept_sent = false; break; }
        }
        exact_lock_release_(&rt->shared->mu);
        free(n);
    }
    while (frees && emitted < room) {
        exact_u64_node_ *n = frees;
        frees = n->next;
        exact_val_w_list(&rt->out_records, 2u);
        exact_val_w_f64(&rt->out_records, (double)EXACT_RELEASE);
        exact_val_w_f64(&rt->out_records, (double)n->value);
        emitted++;
        free(n);
    }
    if (frees) {
        more = true;
        exact_lock_acquire_(&rt->shared->mu);
        exact_u64_node_ *tail = frees;
        while (tail->next) tail = tail->next;
        tail->next = rt->shared->free_handles;
        rt->shared->free_handles = frees;
        exact_lock_release_(&rt->shared->mu);
    }

    bool did_reopen = false;
    if (rt->reopen) {
        exact_val_w_list(&rt->out_records, 1u);
        exact_val_w_f64(&rt->out_records, (double)EXACT_REOPEN);
        emitted++;
        rt->reopen = false;
        did_reopen = true;
    } else if (more) {
        exact_val_w_list(&rt->out_records, 1u);
        exact_val_w_f64(&rt->out_records, (double)EXACT_AGAIN);
        emitted++;
    }

    exact_lock_acquire_(&rt->shared->mu);
    rt->shared->turning = false;
    bool late_free = rt->shared->free_handles != NULL
        || rt->shared->wake_pending
        || rt->shared->pending_refresh_all
        || rt->shared->pending_refreshes != NULL;
    exact_lock_release_(&rt->shared->mu);
    if (late_free && !more && !did_reopen && emitted < max_records) {
        exact_val_w_list(&rt->out_records, 1u);
        exact_val_w_f64(&rt->out_records, (double)EXACT_AGAIN);
        emitted++;
    }

    rt->turn_seq++;
    exact_arena_clear_(rt);

    if (emitted > 0) {
        memcpy(rt->out_records.data + 1u, &emitted, 4u);
        work->records.data = rt->out_records.data;
        work->records.length = rt->out_records.len;
        work->views = rt->out_views;
        work->view_count = rt->out_view_count;
    } else {
        exact_buf_free(&rt->out_records);
    }
    return 0;
}

static inline void exact_shared_release_(exact_shared_ *sh) {
    if (!sh) return;
    exact_lock_acquire_(&sh->mu);
    size_t left = --sh->refs;
    exact_lock_release_(&sh->mu);
    if (left > 0u) return;
    while (sh->free_handles) {
        exact_u64_node_ *f = sh->free_handles;
        sh->free_handles = f->next;
        free(f);
    }
    while (sh->pending_refreshes) {
        exact_str_node_ *n = sh->pending_refreshes;
        sh->pending_refreshes = n->next;
        free(n->text);
        free(n);
    }
#ifndef __wasm__
    exact_cond_destroy_(&sh->cv);
    exact_lock_destroy_(&sh->mu);
#endif
    free(sh);
}

static inline void exact_rt_close_(void *raw) {
    exact_runtime *rt = (exact_runtime *)raw;
    if (!rt) return;
    rt->closing = true;
    while (rt->reqs) {
        exact_pending_req_ *p = rt->reqs;
        rt->reqs = p->next;
        if (p->on_drop) p->on_drop(p->userdata);
        free(p);
    }
    exact_svc_close_(rt);
    exact_net_close_(rt);
    while (rt->calls) exact_call_unlink_(rt, rt->calls, true);
    while (rt->work_head) {
        exact_work_item_ *w = rt->work_head;
        rt->work_head = w->next;
        exact_work_free_(w);
    }
    if (rt->hooks.app_close && rt->app) rt->hooks.app_close(rt->app);
    free(rt->app);
    exact_arena_clear_(rt);
    exact_rt_release_(rt);
    exact_shared_ *sh = rt->shared;
#ifndef __wasm__
    exact_lock_acquire_(&sh->mu);
    while (sh->held_list != NULL) exact_cond_wait_(&sh->cv, &sh->mu);
    sh->closed = true;
    sh->wake_pending = false;
    sh->pending_refresh_all = false;
    exact_str_node_ *stale_ref = sh->pending_refreshes;
    sh->pending_refreshes = NULL;
    exact_lock_release_(&sh->mu);
    while (stale_ref) {
        exact_str_node_ *n = stale_ref;
        stale_ref = n->next;
        free(n->text);
        free(n);
    }
#else
    sh->closed = true;
    while (sh->held_list) {
        exact_held_ *h = sh->held_list;
        sh->held_list = h->next;
        free(h->wasm_copy);
        free(h);
    }
#endif
    exact_shared_release_(sh);
    free(rt);
}

/* --- Internal entry emission macro used by generated `exact_types.h` --- */
#ifdef __wasm__
#define EXACT_EMIT_LIBRARY_NAMED_(SYM, OPEN_FN, TURN_FN, RELEASE_FN, CLOSE_FN, SRCS, NSRCS, FNNAMES, FNDIGESTS, FNPTRS, NFNS) \
    static void exact_app_drop_view_(uint64_t h) { exact_drop_view_impl_(h); }                    \
    static exact_library exact_app_library_ = {                                                   \
        EXACT_LIBRARY_VERSION, sizeof(exact_library), {NULL, 0}, NULL, 0,                         \
        (OPEN_FN), (TURN_FN), (RELEASE_FN), (CLOSE_FN), exact_app_drop_view_};                    \
    static uint8_t *exact_app_reserve_buf_;                                                       \
    static size_t exact_app_reserve_cap_;                                                         \
    EXACT_EXTERN_C_ __attribute__((export_name("exact_library")))                                 \
    const exact_library *exact_wasm_library(void) {                                               \
        if (!exact_app_library_.exports.data) {                                                   \
            exact_app_encode_exports_all_(                                                        \
                &exact_app_library_, (SRCS), (NSRCS), (FNNAMES), (FNDIGESTS), (FNPTRS), (NFNS));  \
        }                                                                                         \
        return &exact_app_library_;                                                               \
    }                                                                                             \
    EXACT_EXTERN_C_ __attribute__((export_name("exact_reserve")))                                 \
    void *exact_wasm_reserve(size_t length) {                                                     \
        size_t need = length ? length : 16u;                                                      \
        if (need > exact_app_reserve_cap_) {                                                      \
            uint8_t *grown = (uint8_t *)realloc(exact_app_reserve_buf_, need);                    \
            if (!grown) return NULL;                                                              \
            exact_app_reserve_buf_ = grown;                                                       \
            exact_app_reserve_cap_ = need;                                                        \
        }                                                                                         \
        return exact_app_reserve_buf_;                                                            \
    }                                                                                             \
    EXACT_EXTERN_C_ __attribute__((export_name("exact_alloc")))                                   \
    void *exact_wasm_alloc(size_t length) {                                                       \
        return malloc(length ? length : 8u);                                                      \
    }                                                                                             \
    EXACT_EXTERN_C_ __attribute__((export_name("exact_free")))                                    \
    void exact_wasm_free(void *ptr, size_t length) {                                              \
        (void)length;                                                                             \
        free(ptr);                                                                                \
    }                                                                                             \
    EXACT_EXTERN_C_ __attribute__((export_name("exact_drop_view")))                               \
    void exact_wasm_drop_view(uint64_t handle) {                                                  \
        exact_drop_view_impl_(handle);                                                            \
    }                                                                                             \
    EXACT_EXTERN_C_ __attribute__((export_name("exact_open")))                                    \
    void *exact_wasm_open(const exact_host *host) {                                               \
        if (!host) return (OPEN_FN)(NULL);                                                        \
        exact_host bridged = {host->opening, host->context, exact_wasm_wake_trampoline_};         \
        return (OPEN_FN)(&bridged);                                                               \
    }                                                                                             \
    EXACT_EXTERN_C_ __attribute__((export_name("exact_turn")))                                    \
    int32_t exact_wasm_turn(void *app, const exact_batch *events, exact_batch *work) {            \
        return (TURN_FN)(app, events, work);                                                      \
    }                                                                                             \
    EXACT_EXTERN_C_ __attribute__((export_name("exact_release")))                                 \
    void exact_wasm_release(void *app) { (RELEASE_FN)(app); }                                     \
    EXACT_EXTERN_C_ __attribute__((export_name("exact_close")))                                   \
    void exact_wasm_close(void *app) { (CLOSE_FN)(app); }                                         \
    extern int exact_app_export_end_(void)
#elif defined(_WIN32)
#ifdef EXACT_WIN_DLLEXPORT_
#define EXACT_WIN_EXPORT_ __declspec(dllexport)
#else
#define EXACT_WIN_EXPORT_
#endif
#define EXACT_EMIT_LIBRARY_NAMED_(SYM, OPEN_FN, TURN_FN, RELEASE_FN, CLOSE_FN, SRCS, NSRCS, FNNAMES, FNDIGESTS, FNPTRS, NFNS) \
    static void exact_app_drop_view_(uint64_t h) { exact_drop_view_impl_(h); }                    \
    static exact_library exact_app_library_ = {                                                   \
        EXACT_LIBRARY_VERSION, sizeof(exact_library), {NULL, 0}, NULL, 0,                         \
        (OPEN_FN), (TURN_FN), (RELEASE_FN), (CLOSE_FN), exact_app_drop_view_};                    \
    static BOOL CALLBACK exact_app_init_once_(PINIT_ONCE once, PVOID param, PVOID *ctx) {         \
        (void)once; (void)param; (void)ctx;                                                       \
        exact_app_encode_exports_all_(                                                            \
            &exact_app_library_, (SRCS), (NSRCS), (FNNAMES), (FNDIGESTS), (FNPTRS), (NFNS));      \
        return TRUE;                                                                              \
    }                                                                                             \
    EXACT_EXTERN_C_ EXACT_WIN_EXPORT_ const exact_library *SYM(const exact_platform *platform) {  \
        (void)platform;                                                                           \
        static INIT_ONCE once = INIT_ONCE_STATIC_INIT;                                            \
        InitOnceExecuteOnce(&once, exact_app_init_once_, NULL, NULL);                             \
        return &exact_app_library_;                                                               \
    }                                                                                             \
    extern int exact_app_export_end_(void)
#else
#define EXACT_EMIT_LIBRARY_NAMED_(SYM, OPEN_FN, TURN_FN, RELEASE_FN, CLOSE_FN, SRCS, NSRCS, FNNAMES, FNDIGESTS, FNPTRS, NFNS) \
    static void exact_app_drop_view_(uint64_t h) { exact_drop_view_impl_(h); }                    \
    static exact_library exact_app_library_ = {                                                   \
        EXACT_LIBRARY_VERSION, sizeof(exact_library), {NULL, 0}, NULL, 0,                         \
        (OPEN_FN), (TURN_FN), (RELEASE_FN), (CLOSE_FN), exact_app_drop_view_};                    \
    static void exact_app_init_(void) {                                                           \
        exact_app_encode_exports_all_(                                                            \
            &exact_app_library_, (SRCS), (NSRCS), (FNNAMES), (FNDIGESTS), (FNPTRS), (NFNS));      \
    }                                                                                             \
    EXACT_EXTERN_C_ __attribute__((visibility("default"))) const exact_library *SYM(const exact_platform *platform) { \
        (void)platform;                                                                           \
        static pthread_once_t once = PTHREAD_ONCE_INIT;                                           \
        pthread_once(&once, exact_app_init_);                                                     \
        return &exact_app_library_;                                                               \
    }                                                                                             \
    extern int exact_app_export_end_(void)
#endif

#define EXACT_EMIT_LIBRARY_C_(OPEN_FN, TURN_FN, RELEASE_FN, CLOSE_FN, SRCS, NSRCS, FNNAMES, FNDIGESTS, FNPTRS, NFNS) \
    EXACT_EMIT_LIBRARY_NAMED_(exact_library_c, OPEN_FN, TURN_FN, RELEASE_FN, CLOSE_FN, SRCS, NSRCS, FNNAMES, FNDIGESTS, FNPTRS, NFNS)

#endif
