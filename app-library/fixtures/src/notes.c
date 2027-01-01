/* The library of lib.rs, in C. */
#include "exact_library.h"

#include <stdbool.h>
#ifdef __wasm__
/* Built without a C library for wasm32-unknown-unknown. */

__attribute__((import_module("exact"), import_name("read")))
extern int32_t exact_wasm_read(uint64_t handle, size_t from, size_t length, uint8_t *into);

static _Noreturn void abort(void) { __builtin_trap(); }

__attribute__((no_builtin("memcpy")))
void *memcpy(void *dst, const void *src, size_t n) {
    uint8_t *d = dst;
    const uint8_t *s = src;
    for (size_t i = 0; i < n; i++) d[i] = s[i];
    return dst;
}

__attribute__((no_builtin("memset")))
void *memset(void *dst, int c, size_t n) {
    uint8_t *d = dst;
    for (size_t i = 0; i < n; i++) d[i] = (uint8_t)c;
    return dst;
}

__attribute__((no_builtin("memcmp")))
static int memcmp(const void *a, const void *b, size_t n) {
    const uint8_t *p = a, *q = b;
    for (size_t i = 0; i < n; i++) {
        if (p[i] != q[i]) return (int)p[i] - (int)q[i];
    }
    return 0;
}

static size_t strlen(const char *s) {
    size_t n = 0;
    while (s[n]) n++;
    return n;
}

extern unsigned char __heap_base;

typedef struct block {
    size_t size;
    struct block *next;
    uint32_t free;
    uint32_t pad;
} block_t;

static uintptr_t heap_brk;
static block_t *free_list;

static void *malloc(size_t n) {
    if (n > (1u << 30)) return NULL;
    size_t aligned = n ? ((n + 15u) & ~(size_t)15u) : 16u;
    for (block_t **prev = &free_list; *prev; prev = &(*prev)->next) {
        block_t *cur = *prev;
        if (cur->size < aligned) continue;
        if (cur->size >= aligned + sizeof(block_t) + 16u) {
            block_t *rem = (block_t *)((uint8_t *)(cur + 1) + aligned);
            rem->size = cur->size - aligned - sizeof(block_t);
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
    if (!heap_brk) heap_brk = ((uintptr_t)&__heap_base + 15u) & ~(uintptr_t)15u;
    size_t total = sizeof(block_t) + aligned;
    if (heap_brk > UINTPTR_MAX - total) return NULL;
    uintptr_t next_brk = heap_brk + total;
    size_t mem_bytes = __builtin_wasm_memory_size(0) * 65536u;
    if (next_brk > mem_bytes) {
        size_t need_pages = ((next_brk - mem_bytes) + 65535u) / 65536u;
        if (__builtin_wasm_memory_grow(0, need_pages) == (size_t)-1) return NULL;
    }
    block_t *b = (block_t *)heap_brk;
    heap_brk = next_brk;
    b->size = aligned;
    b->next = NULL;
    b->free = 0;
    b->pad = 0;
    return b + 1;
}

static void free(void *p) {
    if (!p) return;
    block_t *b = ((block_t *)p) - 1;
    b->free = 1;
    block_t *prev = NULL, *cur = free_list;
    while (cur && cur < b) {
        prev = cur;
        cur = cur->next;
    }
    b->next = cur;
    if (prev) prev->next = b;
    else free_list = b;
    if (cur && (uint8_t *)(b + 1) + b->size == (uint8_t *)cur) {
        b->size += sizeof(block_t) + cur->size;
        b->next = cur->next;
    }
    if (prev && (uint8_t *)(prev + 1) + prev->size == (uint8_t *)b) {
        prev->size += sizeof(block_t) + b->size;
        prev->next = b->next;
    }
}

static void *calloc(size_t count, size_t size) {
    if (count && size > SIZE_MAX / count) return NULL;
    size_t total = count * size;
    void *p = malloc(total);
    if (p) memset(p, 0, total);
    return p;
}

static void *realloc(void *p, size_t size) {
    if (!p) return malloc(size);
    if (!size) {
        free(p);
        return NULL;
    }
    block_t *b = ((block_t *)p) - 1;
    if (b->size >= size) return p;
    void *q = malloc(size);
    if (!q) return NULL;
    memcpy(q, p, b->size);
    free(p);
    return q;
}
#elif defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <stdlib.h>
#include <string.h>
typedef volatile LONG exact_atomic_bool;
static inline void exact_atomic_store(exact_atomic_bool *p, bool v) {
    InterlockedExchange(p, v ? 1 : 0);
}
static inline bool exact_atomic_load(exact_atomic_bool *p) {
    return InterlockedCompareExchange(p, 0, 0) != 0;
}
#else
#include <pthread.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
typedef atomic_bool exact_atomic_bool;
static inline void exact_atomic_store(exact_atomic_bool *p, bool v) {
    atomic_store(p, v);
}
static inline bool exact_atomic_load(exact_atomic_bool *p) {
    return atomic_load(p);
}
#endif

#define NOTES "https://notes.test/notes"
#define TYPES "notes-1"

/* Writing values. */

typedef struct {
    uint8_t *data;
    size_t length, room;
} out_t;

static void put(out_t *out, const void *bytes, size_t length) {
    if (out->length + length > out->room) {
        out->room = (out->length + length) * 2;
        out->data = realloc(out->data, out->room);
        if (!out->data) abort();
    }
    if (length) memcpy(out->data + out->length, bytes, length);
    out->length += length;
}

static void put_tag(out_t *out, uint8_t tag) { put(out, &tag, 1); }

static void put_count(out_t *out, uint8_t tag, uint32_t count) {
    put_tag(out, tag);
    put(out, &count, 4);
}

static void put_number(out_t *out, double number) {
    put_tag(out, EXACT_NUMBER);
    put(out, &number, 8);
}

static void put_bool(out_t *out, uint8_t value) {
    put_tag(out, EXACT_BOOL);
    put(out, &value, 1);
}

static void put_text(out_t *out, const void *text, size_t length) {
    put_count(out, EXACT_TEXT, (uint32_t)length);
    put(out, text, length);
}

static void put_string(out_t *out, const char *text) { put_text(out, text, strlen(text)); }

/* Reading values. A read of anything else than what it expects sets `wrong`. */

typedef struct {
    const uint8_t *at, *end;
    bool wrong;
} in_t;

static void take(in_t *in, void *to, size_t length) {
    if ((size_t)(in->end - in->at) < length) {
        in->wrong = true;
        memset(to, 0, length);
        return;
    }
    memcpy(to, in->at, length);
    in->at += length;
}

static void expect(in_t *in, uint8_t tag) {
    uint8_t found;
    take(in, &found, 1);
    in->wrong = in->wrong || found != tag;
}

static uint32_t take_count(in_t *in, uint8_t tag) {
    uint32_t count;
    expect(in, tag);
    take(in, &count, 4);
    return in->wrong ? 0 : count;
}

static double take_number(in_t *in) {
    double number;
    expect(in, EXACT_NUMBER);
    take(in, &number, 8);
    return number;
}

static bool take_bool(in_t *in) {
    uint8_t value;
    expect(in, EXACT_BOOL);
    take(in, &value, 1);
    return value != 0;
}

static exact_bytes take_text(in_t *in) {
    exact_bytes text = {in->at, take_count(in, EXACT_TEXT)};
    text.data = in->at;
    if ((size_t)(in->end - in->at) < text.length) {
        in->wrong = true;
        text.length = 0;
    }
    in->at += text.length;
    return text;
}

static bool is(exact_bytes text, const char *name) {
    return text.length == strlen(name) && memcmp(text.data, name, text.length) == 0;
}

static bool eq_ascii_ci(exact_bytes text, const char *name) {
    size_t len = strlen(name);
    if (text.length != len) return false;
    for (size_t i = 0; i < len; i++) {
        uint8_t a = text.data[i], b = (uint8_t)name[i];
        if (a >= 'A' && a <= 'Z') a = (uint8_t)(a + 32);
        if (b >= 'A' && b <= 'Z') b = (uint8_t)(b + 32);
        if (a != b) return false;
    }
    return true;
}

static exact_bytes str_bytes(const char *s) {
    exact_bytes b;
    b.data = (const uint8_t *)s;
    b.length = strlen(s);
    return b;
}

typedef struct {
    exact_bytes name, value;
} header_t;

/* The app. */

typedef struct {
    double total;
    uint32_t active, row;
} best_t;

typedef struct app app_t;

/* A call that waits: for a reply, for a table to be kept, or for a thread. */
typedef struct waiting {
    struct waiting *next;
    app_t *app;
    double call;
    double request;
    uint64_t handle;
    exact_bytes table;
    uint32_t rounds;
    bool crash, started, dropped, with_headers, fanout, session, echo;
#ifdef _WIN32
    HANDLE thread;
    exact_atomic_bool done;
#elif !defined(__wasm__)
    pthread_t thread;
    exact_atomic_bool done;
#endif
    double total;
} waiting_t;

struct app {
    exact_host host;
    waiting_t *waiting;
    double requests;
    uint32_t count;
    bool after_failure;
#ifdef __wasm__
    bool closing;
    bool reading; /* whether `sum` has read its table once */
#else
    exact_atomic_bool closing;
    exact_atomic_bool reading; /* whether `sum` has read its table once */
#endif
    out_t records, body;
    uint32_t record_count;
    exact_view *views;
    size_t view_count, view_cap;
    void **owned_turn_bufs;
    size_t owned_turn_count, owned_turn_cap;
};

static size_t push_view(app_t *app, uint64_t handle, const uint8_t *data, size_t length) {
    if (app->view_count == app->view_cap) {
        size_t next = app->view_cap ? app->view_cap * 2 : 4;
        app->views = realloc(app->views, next * sizeof *app->views);
        if (!app->views) abort();
        app->view_cap = next;
    }
    size_t index = app->view_count++;
    app->views[index].handle = handle;
    app->views[index].bytes = (exact_bytes){data, length};
    return index;
}

#ifdef __wasm__
static void track_turn_buf(app_t *app, void *buf) {
    if (!buf) return;
    if (app->owned_turn_count == app->owned_turn_cap) {
        size_t next = app->owned_turn_cap ? app->owned_turn_cap * 2 : 4;
        app->owned_turn_bufs = realloc(app->owned_turn_bufs, next * sizeof *app->owned_turn_bufs);
        if (!app->owned_turn_bufs) abort();
        app->owned_turn_cap = next;
    }
    app->owned_turn_bufs[app->owned_turn_count++] = buf;
}
#endif

static void free_turn_bufs(app_t *app) {
    for (size_t i = 0; i < app->owned_turn_count; i++) free(app->owned_turn_bufs[i]);
    app->owned_turn_count = 0;
}

#ifndef __wasm__
static void app_drop_view(uint64_t handle) {
    free((void *)(uintptr_t)handle);
}
#endif

static uint32_t u32_at(const uint8_t *at) {
    uint32_t value;
    memcpy(&value, at, 4);
    return value;
}

static double f64_at(const uint8_t *at) {
    double value;
    memcpy(&value, at, 8);
    return value;
}

static best_t best_of(const uint8_t *table) {
    uint32_t count = u32_at(table + 24), stride = u32_at(table + 28);
    const uint8_t *row = table + u32_at(table + 40);
    best_t best = {0, 0, 0};
    double most = 0;
    for (uint32_t i = 0; i < count; i++, row += stride) {
        if (!u32_at(row + 16)) continue;
        double value = f64_at(row) * f64_at(row + 8);
        if (!best.active || value > most) {
            most = value;
            best.row = i;
        }
        best.total += value;
        best.active++;
    }
    return best;
}

static int32_t best(const exact_view *table, best_t *out) {
    *out = best_of(table->bytes.data);
    return 0;
}

static out_t *work(app_t *app, uint8_t kind, uint32_t fields) {
    app->record_count++;
    put_count(&app->records, EXACT_LIST, fields + 1);
    put_number(&app->records, kind);
    return &app->records;
}

static out_t *answer(app_t *app, double call) {
    out_t *out = work(app, EXACT_ANSWER, 2);
    put_number(out, call);
    return out;
}

static void fail(app_t *app, double call, const char *code, const char *message) {
    out_t *out = work(app, EXACT_FAIL, 3);
    put_number(out, call);
    put_string(out, code);
    put_string(out, message);
}

static waiting_t *wait_for(app_t *app, double call) {
    waiting_t *waiting = calloc(1, sizeof *waiting);
    if (!waiting) abort();
    waiting->app = app;
    waiting->call = call;
    waiting->next = app->waiting;
    app->waiting = waiting;
    return waiting;
}

static void forget(app_t *app, waiting_t *waiting) {
    waiting_t **at = &app->waiting;
    while (*at != waiting) at = &(*at)->next;
    *at = waiting->next;
    free(waiting);
}

/* The body is copied after the turn, so one turn sends at most one. */
static waiting_t *request_to(app_t *app, double call, const char *method, const char *url,
                             const header_t *headers, size_t header_count,
                             const exact_bytes *body, bool has_timeout, double timeout_ms) {
    waiting_t *waiting = wait_for(app, call);
    waiting->request = ++app->requests;
    out_t *out = work(app, EXACT_SEND, 7);
    put_number(out, call);
    put_number(out, waiting->request);
    put_string(out, method);
    put_string(out, url);
    put_count(out, EXACT_LIST, (uint32_t)header_count);
    for (size_t i = 0; i < header_count; i++) {
        put_count(out, EXACT_LIST, 2);
        put_text(out, headers[i].name.data, headers[i].name.length);
        put_text(out, headers[i].value.data, headers[i].value.length);
    }
    if (body) {
        app->body.length = 0;
        put(&app->body, body->data, body->length);
        size_t place = push_view(app, 0, app->body.data, app->body.length);
        put_tag(out, EXACT_SOME);
        put_number(out, (double)place);
    } else {
        put_tag(out, EXACT_NONE);
    }
    if (has_timeout) {
        put_tag(out, EXACT_SOME);
        put_number(out, timeout_ms);
    } else {
        put_tag(out, EXACT_NONE);
    }
    return waiting;
}

static waiting_t *request(app_t *app, double call, const char *method, const header_t *headers,
                          size_t header_count, const exact_bytes *body) {
    return request_to(app, call, method, NOTES, headers, header_count, body, false, 0);
}

#ifndef __wasm__
static void run_sum(waiting_t *waiting) {
    app_t *app = waiting->app;
    for (uint32_t round = 1;; round++) {
        waiting->total = best_of(waiting->table.data).total;
        exact_atomic_store(&app->reading, true);
        if (round == waiting->rounds || exact_atomic_load(&app->closing)) break;
        app->host.wake(app->host.context, app->host.opening);
    }
    exact_atomic_store(&waiting->done, true);
    app->host.wake(app->host.context, app->host.opening);
}
#ifdef _WIN32
static DWORD WINAPI sum_win(LPVOID argument) {
    run_sum((waiting_t *)argument);
    return 0;
}
#else
static void *sum(void *argument) {
    run_sum((waiting_t *)argument);
    return NULL;
}
#endif
#endif

static void misbehave(app_t *app, double call, uint32_t how) {
    switch (how) {
    case 0: /* an answer to a call that Exact never made */
        put_tag(answer(app, 999999), EXACT_UNIT);
        break;
    case 1: /* two answers */
        put_tag(answer(app, call), EXACT_UNIT);
        put_tag(answer(app, call), EXACT_UNIT);
        break;
    case 2: /* a request with a number that was used */
        app->requests = 0;
        request(app, call, "GET", NULL, 0, NULL);
        app->requests = 0;
        request(app, call, "GET", NULL, 0, NULL);
        break;
    case 3: /* a handle that it was not given */
        put_number(work(app, EXACT_KEEP, 1), 999999);
        break;
    case 4: /* a handle that it does not keep */
        put_number(work(app, EXACT_RELEASE, 1), 999999);
        break;
    case 5: /* a record that Exact does not know */
        work(app, 99, 0);
        break;
    case 6: /* a value without its end */
        put_count(answer(app, call), EXACT_TEXT, 1000);
        break;
    case 7: /* a write beside a record that is wrong: neither happens */
        request(app, call, "POST", NULL, 0, NULL);
        work(app, 99, 0);
        break;
    case 8: { /* headers is not a list */
        out_t *out = work(app, EXACT_SEND, 7);
        put_number(out, call);
        put_number(out, ++app->requests);
        put_string(out, "GET");
        put_string(out, NOTES);
        put_tag(out, EXACT_NONE);
        put_tag(out, EXACT_NONE);
        put_tag(out, EXACT_NONE);
        break;
    }
    case 9: { /* a header entry is not a list */
        out_t *out = work(app, EXACT_SEND, 7);
        put_number(out, call);
        put_number(out, ++app->requests);
        put_string(out, "GET");
        put_string(out, NOTES);
        put_count(out, EXACT_LIST, 1);
        put_string(out, "Authorization");
        put_tag(out, EXACT_NONE);
        put_tag(out, EXACT_NONE);
        break;
    }
    case 10: { /* a header entry has one field instead of two */
        out_t *out = work(app, EXACT_SEND, 7);
        put_number(out, call);
        put_number(out, ++app->requests);
        put_string(out, "GET");
        put_string(out, NOTES);
        put_count(out, EXACT_LIST, 1);
        put_count(out, EXACT_LIST, 1);
        put_string(out, "Authorization");
        put_tag(out, EXACT_NONE);
        put_tag(out, EXACT_NONE);
        break;
    }
    case 11: { /* a header value is not text */
        out_t *out = work(app, EXACT_SEND, 7);
        put_number(out, call);
        put_number(out, ++app->requests);
        put_string(out, "GET");
        put_string(out, NOTES);
        put_count(out, EXACT_LIST, 1);
        put_count(out, EXACT_LIST, 2);
        put_string(out, "X-Count");
        put_number(out, 1);
        put_tag(out, EXACT_NONE);
        put_tag(out, EXACT_NONE);
        break;
    }
    case 12: { /* send without the timeout field */
        out_t *out = work(app, EXACT_SEND, 6);
        put_number(out, call);
        put_number(out, ++app->requests);
        put_string(out, "GET");
        put_string(out, NOTES);
        put_count(out, EXACT_LIST, 0);
        put_tag(out, EXACT_NONE);
        break;
    }
    case 13: { /* a header entry has three fields instead of two */
        out_t *out = work(app, EXACT_SEND, 7);
        put_number(out, call);
        put_number(out, ++app->requests);
        put_string(out, "GET");
        put_string(out, NOTES);
        put_count(out, EXACT_LIST, 1);
        put_count(out, EXACT_LIST, 3);
        put_string(out, "X-A");
        put_string(out, "1");
        put_string(out, "2");
        put_tag(out, EXACT_NONE);
        put_tag(out, EXACT_NONE);
        break;
    }
    case 14: { /* a header name is not text */
        out_t *out = work(app, EXACT_SEND, 7);
        put_number(out, call);
        put_number(out, ++app->requests);
        put_string(out, "GET");
        put_string(out, NOTES);
        put_count(out, EXACT_LIST, 1);
        put_count(out, EXACT_LIST, 2);
        put_number(out, 1);
        put_string(out, "v");
        put_tag(out, EXACT_NONE);
        put_tag(out, EXACT_NONE);
        break;
    }
    }
}

static bool called(app_t *app, in_t *in, const exact_view *views, size_t view_count) {
    double call = take_number(in);
    exact_bytes source = take_text(in);
    uint32_t count = take_count(in, EXACT_LIST);
    exact_bytes text = {NULL, 0}, second = {NULL, 0};
    double number = 0;
    if (count == 1 && !in->wrong && in->at < in->end) {
        if (*in->at == EXACT_TEXT) text = take_text(in);
        else number = take_number(in);
    } else if (count == 2) {
        text = take_text(in);
        second = take_text(in);
    }
    exact_view table = {0, {NULL, 0}};
    if (take_count(in, EXACT_LIST) == 1) {
        size_t place = (size_t)take_number(in);
        if (place >= view_count) return false;
        table = views[place];
    }
    if (in->wrong) return false;

    if (is(source, "addNote") || is(source, "addThenCrash")) {
        if (text.length == 0) fail(app, call, "E_EMPTY", "A title is required");
        else {
            header_t ct;
            ct.name = str_bytes("Content-Type");
            ct.value = str_bytes("text/plain");
            request(app, call, "POST", &ct, 1, &text)->crash = is(source, "addThenCrash");
        }
    } else if (is(source, "putNote") && count == 2) {
        header_t headers[3];
        headers[0].name = str_bytes("Authorization");
        headers[0].value = second;
        headers[1].name = str_bytes("X-Tag");
        headers[1].value = str_bytes("a");
        headers[2].name = str_bytes("X-Tag");
        headers[2].value = str_bytes("b");
        request(app, call, "PUT", headers, 3, &text)->with_headers = true;
    } else if (is(source, "readNotes")) {
        request(app, call, "GET", NULL, 0, NULL);
    } else if (is(source, "count")) {
        out_t *out = answer(app, call);
        put_count(out, EXACT_RECORD, 2);
        put_number(out, ++app->count);
        put_bool(out, app->after_failure);
    } else if (is(source, "sum")) {
        waiting_t *waiting = wait_for(app, call);
        waiting->handle = table.handle;
        waiting->table = table.bytes;
        waiting->rounds = (uint32_t)number;
        put_number(work(app, EXACT_KEEP, 1), (double)table.handle);
    } else if (is(source, "crash")) {
        return false;
    } else if (is(source, "signOut")) {
        put_tag(answer(app, call), EXACT_UNIT);
        work(app, EXACT_REOPEN, 0);
    } else if (is(source, "reading")) {
#ifdef __wasm__
        put_bool(answer(app, call), app->reading);
#else
        put_bool(answer(app, call), exact_atomic_load(&app->reading));
#endif
    } else if (is(source, "fanOut")) {
        uint32_t n = (uint32_t)number;
        if (n == 0) {
            put_number(answer(app, call), 0);
        } else {
            for (uint32_t i = 0; i < n; i++) {
                waiting_t *w = request_to(app, call, "GET", NOTES, NULL, 0, NULL, true, 2500);
                w->fanout = true;
                w->rounds = n;
            }
        }
    } else if (is(source, "spawnWork")) {
        waiting_t *bg = request_to(app, EXACT_SESSION, "GET", "https://notes.test/bg", NULL, 0, NULL, true, 0);
        bg->session = true;
        request_to(app, call, "GET", "https://notes.test/fg", NULL, 0, NULL, false, 0);
    } else if (is(source, "makeTable")) {
        size_t len = (size_t)number;
        uint8_t *buf = malloc(len ? len : 1);
        if (!buf) return false;
        for (size_t i = 0; i < len; i++) buf[i] = (uint8_t)(i % 251u);
#ifdef __wasm__
        track_turn_buf(app, buf);
        size_t place = push_view(app, 0, buf, len);
#else
        size_t place = push_view(app, (uint64_t)(uintptr_t)buf, buf, len);
#endif
        out_t *out = work(app, EXACT_ANSWER_VIEW, 2);
        put_number(out, call);
        put_number(out, (double)place);
    } else if (is(source, "echoTable")) {
        if (number == 0.0) {
            out_t *out = work(app, EXACT_ANSWER_HANDLE, 2);
            put_number(out, call);
            put_number(out, (double)table.handle);
        } else {
            waiting_t *waiting = wait_for(app, call);
            waiting->handle = table.handle;
            waiting->table = table.bytes;
            waiting->echo = true;
            put_number(work(app, EXACT_KEEP, 1), (double)table.handle);
        }
    } else if (is(source, "misbehave")) {
        misbehave(app, call, (uint32_t)number);
    } else {
        fail(app, call, "E_ARGUMENTS", "no such source");
    }
    return true;
}

static bool replied(app_t *app, in_t *in, const exact_view *views, size_t view_count, bool ok) {
    double number = take_number(in);
    double status = ok ? take_number(in) : 0;
    const uint8_t *headers_start = in->at;
    size_t headers_length = 0;
    exact_bytes etag = {NULL, 0};
    bool has_etag = false;
    if (ok) {
        uint32_t header_count = take_count(in, EXACT_LIST);
        for (uint32_t i = 0; i < header_count && !in->wrong; i++) {
            if (take_count(in, EXACT_LIST) != 2) {
                in->wrong = true;
                break;
            }
            exact_bytes name = take_text(in);
            exact_bytes value = take_text(in);
            if (!in->wrong && !has_etag && eq_ascii_ci(name, "etag")) {
                etag = value;
                has_etag = true;
            }
        }
        headers_length = (size_t)(in->at - headers_start);
    }
    size_t place = ok ? (size_t)take_number(in) : 0;
    exact_bytes reason = {NULL, 0};
    if (!ok) {
        reason = take_text(in);
        (void)take_number(in);
    }
    if (in->wrong || (ok && place >= view_count)) return false;
    waiting_t *waiting = app->waiting;
    while (waiting && waiting->request != number) waiting = waiting->next;
    if (!waiting) return true;
    if (waiting->session) {
        forget(app, waiting);
        return true;
    }
    if (waiting->echo) {
        if (!waiting->dropped) {
            if (ok) {
                out_t *out = work(app, EXACT_ANSWER_HANDLE, 2);
                put_number(out, waiting->call);
                put_number(out, (double)waiting->handle);
            } else {
                out_t *out = work(app, EXACT_FAIL, 3);
                put_number(out, waiting->call);
                put_string(out, "E_NETWORK");
                put_text(out, reason.data, reason.length);
            }
        }
        put_number(work(app, EXACT_RELEASE, 1), (double)waiting->handle);
        forget(app, waiting);
        return true;
    }
    if (waiting->fanout) {
        double call = waiting->call;
        uint32_t total = waiting->rounds;
        forget(app, waiting);
        if (!ok) {
            for (waiting_t *w = app->waiting, *next; w; w = next) {
                next = w->next;
                if (w->call == call) forget(app, w);
            }
            out_t *out = work(app, EXACT_FAIL, 3);
            put_number(out, call);
            put_string(out, "E_NETWORK");
            put_text(out, reason.data, reason.length);
            return true;
        }
        bool more = false;
        for (waiting_t *w = app->waiting; w; w = w->next) {
            if (w->call == call) {
                more = true;
                break;
            }
        }
        if (!more) {
            put_number(answer(app, call), (double)total);
        }
        return true;
    }
    if (ok && waiting->crash) return false;
    if (ok) {
        out_t *out = answer(app, waiting->call);
        put_count(out, EXACT_RECORD, waiting->with_headers ? 4 : 2);
        put_number(out, status);
#ifdef __wasm__
        size_t len = views[place].bytes.length;
        uint8_t *buf = len ? malloc(len) : NULL;
        if (len && !buf) return false;
        uint8_t empty = 0;
        if (exact_wasm_read(views[place].handle, 0, len, buf ? buf : &empty) != 0) {
            free(buf);
            return false;
        }
        put_text(out, buf ? buf : &empty, len);
        free(buf);
#else
        put_text(out, views[place].bytes.data, views[place].bytes.length);
#endif
        if (waiting->with_headers) {
            put_text(out, etag.data ? etag.data : (const uint8_t *)"", etag.length);
            put(out, headers_start, headers_length);
        }
    } else {
        out_t *out = work(app, EXACT_FAIL, 3);
        put_number(out, waiting->call);
        put_string(out, "E_NETWORK");
        put_text(out, reason.data, reason.length);
    }
    forget(app, waiting);
    return true;
}

static bool kept(app_t *app, in_t *in) {
    uint64_t handle = (uint64_t)take_number(in);
    bool ok = take_bool(in);
    waiting_t *waiting = app->waiting;
    while (waiting && waiting->handle != handle) waiting = waiting->next;
    if (in->wrong || !waiting) return false;
    if (!ok) {
        if (!waiting->dropped) fail(app, waiting->call, "E_MEMORY", "Exact cannot keep another table");
        forget(app, waiting);
    } else if (waiting->echo) {
        waiting->request = ++app->requests;
        out_t *out = work(app, EXACT_SEND, 7);
        put_number(out, waiting->call);
        put_number(out, waiting->request);
        put_string(out, "GET");
        put_string(out, NOTES);
        put_count(out, EXACT_LIST, 0);
        put_tag(out, EXACT_NONE);
        put_tag(out, EXACT_NONE);
    } else {
#ifdef __wasm__
        size_t len = waiting->table.length;
        uint8_t *buf = len ? malloc(len) : NULL;
        if (len && !buf) return false;
        uint8_t empty = 0;
        if (exact_wasm_read(waiting->handle, 0, len, buf ? buf : &empty) != 0) {
            free(buf);
            return false;
        }
        double total = best_of(buf ? buf : &empty).total;
        free(buf);
        app->reading = true;
        put_number(work(app, EXACT_RELEASE, 1), (double)waiting->handle);
        if (!waiting->dropped) put_number(answer(app, waiting->call), total);
        forget(app, waiting);
#else
#ifdef _WIN32
        waiting->thread = CreateThread(NULL, 0, sum_win, waiting, 0, NULL);
        if (!waiting->thread) return false;
        waiting->started = true;
#else
        if (pthread_create(&waiting->thread, NULL, sum, waiting) != 0) return false;
        waiting->started = true;
#endif
#endif
    }
    return true;
}

static bool hear(app_t *app, in_t *in, const exact_batch *events) {
    uint32_t fields = take_count(in, EXACT_LIST);
    if (fields == 0) return false;
    switch ((int)take_number(in)) {
    case EXACT_OPENED:
        app->after_failure = take_bool(in);
        return !in->wrong;
    case EXACT_CALL:
        return called(app, in, events->views, events->view_count);
    case EXACT_DROPPED: {
        double call = take_number(in);
        for (waiting_t *waiting = app->waiting, *next; waiting; waiting = next) {
            next = waiting->next;
            if (waiting->call != call) continue;
            if (waiting->handle) waiting->dropped = true;
            else forget(app, waiting);
        }
        return !in->wrong;
    }
    case EXACT_REPLY:
        return replied(app, in, events->views, events->view_count, true);
    case EXACT_REPLY_FAILED:
        return replied(app, in, events->views, events->view_count, false);
    case EXACT_KEPT:
        return kept(app, in);
    case EXACT_CLOCK: {
        (void)take_number(in);
        (void)take_number(in);
        (void)take_number(in);
        (void)take_number(in);
        uint32_t words = take_count(in, EXACT_LIST);
        for (uint32_t i = 0; i < words; i++) (void)take_number(in);
        return !in->wrong;
    }
    default:
        return false;
    }
}

static void *app_open(const exact_host *host) {
    app_t *app = calloc(1, sizeof *app);
    if (app) app->host = *host;
    return app;
}

static int32_t app_turn(void *open, const exact_batch *events, exact_batch *out) {
    app_t *app = open;
    app->records.length = 0;
    app->record_count = 0;
    app->view_count = 0;
    put_count(&app->records, EXACT_LIST, 0);

    in_t in;
    in.at = events->records.data;
    in.end = events->records.data + events->records.length;
    in.wrong = false;
    uint32_t count = take_count(&in, EXACT_LIST);
    for (uint32_t i = 0; i < count; i++) {
        if (!hear(app, &in, events)) return 3;
    }
#ifndef __wasm__
    for (waiting_t *waiting = app->waiting, *next; waiting; waiting = next) {
        next = waiting->next;
        if (!waiting->started || !exact_atomic_load(&waiting->done)) continue;
#ifdef _WIN32
        WaitForSingleObject(waiting->thread, INFINITE);
        CloseHandle(waiting->thread);
#else
        pthread_join(waiting->thread, NULL);
#endif
        put_number(work(app, EXACT_RELEASE, 1), (double)waiting->handle);
        if (!waiting->dropped) put_number(answer(app, waiting->call), waiting->total);
        forget(app, waiting);
    }
#endif

    memcpy(app->records.data + 1, &app->record_count, 4);
    out->records.data = app->records.data;
    out->records.length = app->records.length;
    out->views = app->view_count ? app->views : NULL;
    out->view_count = app->view_count;
    return 0;
}

static void app_release(void *open) {
    app_t *app = open;
    free_turn_bufs(app);
}

static void app_close(void *open) {
    app_t *app = open;
#ifdef __wasm__
    app->closing = true;
    while (app->waiting) forget(app, app->waiting);
#else
    exact_atomic_store(&app->closing, true);
    while (app->waiting) {
        if (app->waiting->started) {
#ifdef _WIN32
            WaitForSingleObject(app->waiting->thread, INFINITE);
            CloseHandle(app->waiting->thread);
#else
            pthread_join(app->waiting->thread, NULL);
#endif
        }
        forget(app, app->waiting);
    }
#endif
    free_turn_bufs(app);
    free(app->owned_turn_bufs);
    free(app->views);
    free(app->records.data);
    free(app->body.data);
    free(app);
}

static uint8_t exports[1024];
static exact_library library = {
    EXACT_LIBRARY_VERSION, sizeof(exact_library), {exports, 0}, NULL, 0,
    app_open, app_turn, app_release, app_close,
#ifdef __wasm__
    NULL,
#else
    app_drop_view,
#endif
};
static const void *const functions[] = {(const void *)best};

/* The build writes the exports as constant bytes. This fixture writes them at the first use. */
static void write_exports(void) {
    static const char *const names[] = {"addNote",    "putNote",   "readNotes",    "count",
                                        "sum",        "crash",     "addThenCrash", "signOut",
                                        "reading",    "fanOut",    "spawnWork",    "makeTable",
                                        "echoTable",  "misbehave", "best"};
    uint32_t count = sizeof names / sizeof *names;
    out_t out = {NULL, 0, 0};
    put_count(&out, EXACT_LIST, count);
    for (uint32_t i = 0; i < count; i++) {
        put_count(&out, EXACT_LIST, 3);
        put_number(&out, i + 1 == count ? EXACT_EXPORT_FUNCTION : EXACT_EXPORT_SOURCE);
        put_string(&out, names[i]);
        put_string(&out, TYPES);
    }
    if (out.length > sizeof exports) abort();
    memcpy(exports, out.data, out.length);
    library.exports.length = out.length;
    library.functions = functions;
    library.function_count = sizeof functions / sizeof *functions;
    free(out.data);
}

#ifdef __wasm__
static uint8_t *reserve_buf;
static size_t reserve_cap;

__attribute__((export_name("exact_library")))
const exact_library *exact_wasm_library(void) {
    if (!library.exports.length) write_exports();
    return &library;
}

__attribute__((export_name("exact_reserve")))
void *exact_wasm_reserve(size_t length) {
    size_t need = length ? length : 16u;
    if (need > reserve_cap) {
        uint8_t *grown = realloc(reserve_buf, need);
        if (!grown) return NULL;
        reserve_buf = grown;
        reserve_cap = need;
    }
    return reserve_buf;
}

__attribute__((export_name("exact_open")))
void *exact_wasm_open(const exact_host *host) {
    return app_open(host);
}

__attribute__((export_name("exact_turn")))
int32_t exact_wasm_turn(void *open, const exact_batch *events, exact_batch *out) {
    return app_turn(open, events, out);
}

__attribute__((export_name("exact_release")))
void exact_wasm_release(void *app) {
    app_release(app);
}

__attribute__((export_name("exact_close")))
void exact_wasm_close(void *open) {
    app_close(open);
}

__attribute__((export_name("exact_function_best")))
int32_t exact_wasm_best(const exact_view *table, best_t *out) {
    return best(table, out);
}
#else
#ifdef _WIN32
static BOOL CALLBACK write_exports_once(PINIT_ONCE once, PVOID param, PVOID *ctx) {
    (void)once;
    (void)param;
    (void)ctx;
    write_exports();
    return TRUE;
}
#endif

const exact_library *exact_library_notes_c(const exact_platform *platform) {
    (void)platform;
#ifdef _WIN32
    static INIT_ONCE once = INIT_ONCE_STATIC_INIT;
    InitOnceExecuteOnce(&once, write_exports_once, NULL, NULL);
#else
    static pthread_once_t once = PTHREAD_ONCE_INIT;
    pthread_once(&once, write_exports);
#endif
    return &library;
}

size_t notes_layout(size_t *out) {
    const size_t layout[] = {
        sizeof(exact_bytes),
        offsetof(exact_bytes, length),
        sizeof(exact_view),
        offsetof(exact_view, bytes),
        sizeof(exact_batch),
        offsetof(exact_batch, views),
        offsetof(exact_batch, view_count),
        sizeof(exact_host),
        offsetof(exact_host, context),
        offsetof(exact_host, wake),
        sizeof(exact_library),
        offsetof(exact_library, exports),
        offsetof(exact_library, functions),
        offsetof(exact_library, function_count),
        offsetof(exact_library, open),
        offsetof(exact_library, turn),
        offsetof(exact_library, release),
        offsetof(exact_library, close),
        offsetof(exact_library, drop_view),
        sizeof(exact_platform),
        offsetof(exact_platform, class_loader),
    };
    memcpy(out, layout, sizeof layout);
    return sizeof layout / sizeof *layout;
}
#endif
