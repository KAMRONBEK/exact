/* C11 host services helpers (timers, clock, app life, secrets, files, background) built on
 * `exact_app.h` (LLP 1279 step 5). Included by `exact_app.h` after core runtime declarations;
 * compiles natively and on freestanding wasm32 in C11 and C++20. */
#ifndef EXACT_SERVICES_H
#define EXACT_SERVICES_H

typedef struct {
    bool valid;
    double wall_secs;
    double wall_nanos;
    double mono_secs;
    double mono_nanos;
    uint32_t entropy[8];
} exact_clock_sample;

typedef struct {
    bool ok;
    bool has_data;
    exact_bytes data;
    exact_bytes meta; /* encoded plan value bytes valid for the turn */
    exact_str code;
    exact_str message;
    uint64_t task_id; /* populated for EXACT_LIFE_TASK_RESULT */
    bool has_remaining_ms;
    double remaining_ms;
    uint8_t grant; /* internal: `EXACT_GRANT_*_` */
} exact_svc_reply;

/* What a successful reply hands over. Exact's kits give it back when nobody waits any more. */
#define EXACT_GRANT_TASK_ 1u
#define EXACT_GRANT_WATCH_ 2u
#define EXACT_GRANT_PICKED_ 3u

typedef struct {
    bool ok;
    exact_bytes value; /* plan-encoded result/payload bytes valid for the turn */
    const exact_bytes *views;
    size_t view_count;
    exact_str code;
    exact_str message;
} exact_pkg_reply;

typedef void (*exact_timer_cb)(exact_call *call, uint64_t timer_id, void *userdata);
typedef void (*exact_life_cb)(exact_runtime *rt, int kind, uint64_t task_id, void *userdata);
typedef void (*exact_svc_cb)(exact_call *call, const exact_svc_reply *reply, void *userdata);
typedef void (*exact_file_watch_cb)(
    exact_runtime *rt, uint64_t watch_id, int change_kind, exact_str path, void *userdata);
typedef void (*exact_pkg_cb)(exact_call *call, const exact_pkg_reply *reply, void *userdata);
typedef void (*exact_pkg_event_cb)(
    exact_call *call, int event_kind, const exact_pkg_reply *ev, void *userdata);
typedef void (*exact_stream_demand_cb)(exact_call *call, uint32_t credits, void *userdata);
typedef void (*exact_wake_cb)(exact_runtime *rt, void *userdata);
typedef exact_shared_ exact_refresher;

/* ChaCha20 generator seeded with the 256 bits of `EXACT_CLOCK`, the same as in `app.rs`. */
typedef struct {
    uint32_t key[8];
    uint64_t counter;
    uint8_t buf[64];
    size_t pos;
    bool seeded;
} exact_rng_;

typedef struct exact_svc_timer_ {
    uint64_t call_id;
    uint64_t timer_id;
    exact_timer_cb on_fire;
    exact_drop_cb on_drop;
    void *userdata;
    struct exact_svc_timer_ *next;
} exact_svc_timer_;

typedef struct exact_svc_op_ {
    uint8_t event_kind;
    uint8_t grant;
    uint64_t call_id;
    uint64_t req_id;
    exact_svc_cb on_reply;
    exact_pkg_cb on_pkg_reply;
    exact_drop_cb on_drop;
    void *userdata;
    struct exact_svc_op_ *next;
} exact_svc_op_;

typedef struct exact_pkg_sub_ {
    uint64_t call_id;
    uint64_t sub_id;
    exact_pkg_event_cb on_event;
    exact_drop_cb on_drop;
    void *userdata;
    struct exact_pkg_sub_ *next;
} exact_pkg_sub_;

typedef struct exact_stream_cb_ {
    uint64_t call_id;
    exact_stream_demand_cb on_demand;
    exact_drop_cb on_drop;
    void *userdata;
    struct exact_stream_cb_ *next;
} exact_stream_cb_;

typedef struct exact_wake_sub_ {
    uint64_t sub_id;
    bool dead;
    exact_wake_cb cb;
    exact_drop_cb on_drop;
    void *userdata;
    struct exact_wake_sub_ *next;
} exact_wake_sub_;

struct exact_svc_state_ {
    exact_clock_sample clock;
    int life_state;
    exact_life_cb life_cb;
    exact_drop_cb life_drop;
    void *life_ud;
    exact_file_watch_cb file_watch_cb;
    exact_drop_cb file_watch_drop;
    void *file_watch_ud;
    uint64_t next_timer;
    uint64_t next_pkg_sub;
    uint64_t next_wake_sub;
    uint32_t wake_dispatch_depth;
    exact_rng_ rng;
    exact_svc_timer_ *timers;
    exact_svc_op_ *ops;
    exact_pkg_sub_ *pkg_subs;
    exact_stream_cb_ *streams;
    exact_wake_sub_ *wake_subs;
};

static inline struct exact_svc_state_ *exact_svc_ensure_(exact_runtime *rt) {
    if (!rt->svc) {
        rt->svc = (struct exact_svc_state_ *)calloc(1, sizeof(struct exact_svc_state_));
        if (!rt->svc) abort();
        rt->svc->life_state = EXACT_LIFE_FOREGROUND;
    }
    return rt->svc;
}

static inline void exact_svc_emit_timer_clear_(exact_runtime *rt, uint64_t timer_id) {
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = EXACT_SESSION;
    item->kind = EXACT_TIMER_CLEAR;
    exact_val_w_list(&item->record, 2u);
    exact_val_w_f64(&item->record, (double)EXACT_TIMER_CLEAR);
    exact_val_w_f64(&item->record, (double)timer_id);
    exact_work_push_(rt, item);
}

static inline exact_clock_sample exact_clock(exact_runtime *rt) {
    if (!rt->svc) {
        exact_clock_sample empty;
        memset(&empty, 0, sizeof(empty));
        return empty;
    }
    return rt->svc->clock;
}

static inline uint64_t exact_now_ms(exact_runtime *rt) {
    exact_clock_sample c = exact_clock(rt);
    double ms = c.wall_secs * 1000.0 + c.wall_nanos / 1000000.0;
    return ms > 0.0 ? (uint64_t)ms : 0u;
}

static inline uint64_t exact_mono_ns(exact_runtime *rt) {
    exact_clock_sample c = exact_clock(rt);
    uint64_t s = c.mono_secs > 0.0 ? (uint64_t)c.mono_secs : 0u;
    uint64_t ns = c.mono_nanos > 0.0 ? (uint64_t)c.mono_nanos : 0u;
    return s * 1000000000ULL + ns;
}

static inline uint32_t exact_rotl32_(uint32_t v, int n) { return (v << n) | (v >> (32 - n)); }

static inline void exact_rng_quarter_(uint32_t *x, int a, int b, int c, int d) {
    x[a] += x[b]; x[d] = exact_rotl32_(x[d] ^ x[a], 16);
    x[c] += x[d]; x[b] = exact_rotl32_(x[b] ^ x[c], 12);
    x[a] += x[b]; x[d] = exact_rotl32_(x[d] ^ x[a], 8);
    x[c] += x[d]; x[b] = exact_rotl32_(x[b] ^ x[c], 7);
}

static inline void exact_rng_reseed_(exact_rng_ *g, const uint32_t entropy[8]) {
    for (int i = 0; i < 8; i++) g->key[i] = exact_rotl32_(g->key[i], 7) ^ entropy[i];
    g->counter++;
    g->pos = sizeof(g->buf);
    g->seeded = true;
}

static inline void exact_rng_refill_(exact_rng_ *g) {
    uint32_t state[16] = { 0x61707865u, 0x3320646eu, 0x79622d32u, 0x6b206574u };
    for (int i = 0; i < 8; i++) state[4 + i] = g->key[i];
    state[12] = (uint32_t)g->counter;
    state[13] = (uint32_t)(g->counter >> 32);
    state[14] = 0x65786163u;
    state[15] = 0x7433726eu;
    g->counter++;
    uint32_t x[16];
    memcpy(x, state, sizeof(x));
    for (int i = 0; i < 10; i++) {
        exact_rng_quarter_(x, 0, 4, 8, 12);
        exact_rng_quarter_(x, 1, 5, 9, 13);
        exact_rng_quarter_(x, 2, 6, 10, 14);
        exact_rng_quarter_(x, 3, 7, 11, 15);
        exact_rng_quarter_(x, 0, 5, 10, 15);
        exact_rng_quarter_(x, 1, 6, 11, 12);
        exact_rng_quarter_(x, 2, 7, 8, 13);
        exact_rng_quarter_(x, 3, 4, 9, 14);
    }
    for (int i = 0; i < 64; i++) {
        uint32_t word = x[i / 4] + state[i / 4];
        g->buf[i] = (uint8_t)(word >> (8 * (i % 4)));
    }
    g->pos = 0u;
}

static inline void exact_rng_fill_(exact_rng_ *g, uint8_t *out, size_t len) {
    if (!g->seeded) abort(); /* Without a seed anybody could predict the bytes. */
    for (size_t i = 0u; i < len; i++) {
        if (g->pos == sizeof(g->buf)) exact_rng_refill_(g);
        out[i] = g->buf[g->pos++];
    }
}

/* Cryptographically secure random bytes, from the system's source (in `exact test`, from a fixed
 * seed). */
static inline void exact_random_bytes(exact_runtime *rt, uint8_t *out, size_t len) {
    if (!out || len == 0u) return;
    exact_rng_fill_(&exact_svc_ensure_(rt)->rng, out, len);
}

static inline int exact_life_state(exact_runtime *rt) {
    return rt->svc ? rt->svc->life_state : EXACT_LIFE_FOREGROUND;
}

static inline void exact_life_on_event_with_drop(
    exact_runtime *rt, exact_life_cb cb, exact_drop_cb on_drop, void *userdata
) {
    struct exact_svc_state_ *svc = exact_svc_ensure_(rt);
    exact_drop_cb prev_drop = svc->life_drop;
    void *prev_ud = svc->life_ud;
    svc->life_cb = cb;
    svc->life_drop = on_drop;
    svc->life_ud = userdata;
    if (prev_drop) prev_drop(prev_ud);
}

static inline void exact_life_on_event(exact_runtime *rt, exact_life_cb cb, void *userdata) {
    exact_life_on_event_with_drop(rt, cb, NULL, userdata);
}

static inline void exact_file_on_change_with_drop(
    exact_runtime *rt, exact_file_watch_cb cb, exact_drop_cb on_drop, void *userdata
) {
    struct exact_svc_state_ *svc = exact_svc_ensure_(rt);
    exact_drop_cb prev_drop = svc->file_watch_drop;
    void *prev_ud = svc->file_watch_ud;
    svc->file_watch_cb = cb;
    svc->file_watch_drop = on_drop;
    svc->file_watch_ud = userdata;
    if (prev_drop) prev_drop(prev_ud);
}

static inline void exact_file_on_change(
    exact_runtime *rt, exact_file_watch_cb cb, void *userdata
) {
    exact_file_on_change_with_drop(rt, cb, NULL, userdata);
}

static inline uint64_t exact_timer_set_rt(
    exact_runtime *rt, uint64_t call_id, uint64_t delay_ms,
    exact_timer_cb on_fire, exact_drop_cb on_drop, void *userdata
) {
    struct exact_svc_state_ *svc = exact_svc_ensure_(rt);
    uint64_t tid = ++svc->next_timer;
    exact_svc_timer_ *t = (exact_svc_timer_ *)calloc(1, sizeof(exact_svc_timer_));
    if (!t) abort();
    t->call_id = call_id;
    t->timer_id = tid;
    t->on_fire = on_fire;
    t->on_drop = on_drop;
    t->userdata = userdata;
    t->next = svc->timers;
    svc->timers = t;

    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call_id;
    item->kind = EXACT_TIMER_SET;
    exact_val_w_list(&item->record, 5u);
    exact_val_w_f64(&item->record, (double)EXACT_TIMER_SET);
    exact_val_w_f64(&item->record, (double)call_id);
    exact_val_w_f64(&item->record, (double)tid);
    exact_val_w_f64(&item->record, (double)(delay_ms / 1000u));
    exact_val_w_f64(&item->record, (double)((delay_ms % 1000u) * 1000000u));
    exact_work_push_(rt, item);
    return tid;
}

static inline uint64_t exact_timer_set(
    exact_call *call, uint64_t delay_ms,
    exact_timer_cb on_fire, exact_drop_cb on_drop, void *userdata
) {
    return exact_timer_set_rt(call->rt, call->id, delay_ms, on_fire, on_drop, userdata);
}

static inline void exact_timer_clear(exact_runtime *rt, uint64_t timer_id) {
    if (rt->svc) {
        for (exact_svc_timer_ **p = &rt->svc->timers; *p; p = &(*p)->next) {
            if ((*p)->timer_id == timer_id) {
                exact_svc_timer_ *hit = *p;
                *p = hit->next;
                if (hit->on_drop) hit->on_drop(hit->userdata);
                free(hit);
                break;
            }
        }
    }
    exact_svc_emit_timer_clear_(rt, timer_id);
}

static inline exact_svc_op_ *exact_svc_push_op_(
    exact_runtime *rt, uint8_t event_kind, uint64_t call_id, uint64_t req_id,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    struct exact_svc_state_ *svc = exact_svc_ensure_(rt);
    exact_svc_op_ *op = (exact_svc_op_ *)calloc(1, sizeof(exact_svc_op_));
    if (!op) abort();
    op->event_kind = event_kind;
    op->call_id = call_id;
    op->req_id = req_id;
    op->on_reply = on_reply;
    op->on_drop = on_drop;
    op->userdata = userdata;
    op->next = svc->ops;
    svc->ops = op;
    return op;
}

static inline void exact_life_begin_task(
    exact_call *call, const char *name,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    exact_runtime *rt = call->rt;
    uint64_t req_id = ++rt->next_req;
    exact_svc_push_op_(rt, EXACT_LIFE_TASK_RESULT, call->id, req_id, on_reply, on_drop, userdata)
        ->grant = EXACT_GRANT_TASK_;
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->req_id = req_id;
    item->kind = EXACT_LIFE_BEGIN_TASK;
    exact_val_w_list(&item->record, 4u);
    exact_val_w_f64(&item->record, (double)EXACT_LIFE_BEGIN_TASK);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_val_w_f64(&item->record, (double)req_id);
    exact_val_w_cstr(&item->record, name ? name : "");
    exact_work_push_(rt, item);
}

static inline void exact_life_end_task(exact_runtime *rt, uint64_t task_id) {
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = EXACT_SESSION;
    item->kind = EXACT_LIFE_END_TASK;
    exact_val_w_list(&item->record, 2u);
    exact_val_w_f64(&item->record, (double)EXACT_LIFE_END_TASK);
    exact_val_w_f64(&item->record, (double)task_id);
    exact_work_push_(rt, item);
}

static inline void exact_svc_send_view_op_(
    exact_call *call, uint8_t work_kind, uint8_t event_kind, int action, const char *arg,
    const uint8_t *data, size_t data_len, const uint8_t *tail, size_t tail_len,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    exact_runtime *rt = call->rt;
    uint64_t req_id = ++rt->next_req;
    exact_svc_op_ *op = exact_svc_push_op_(
        rt, event_kind, call->id, req_id, on_reply, on_drop, userdata);
    if (work_kind == EXACT_FILE && action == EXACT_FILE_WATCH_START) op->grant = EXACT_GRANT_WATCH_;
    if (work_kind == EXACT_FILE && action == EXACT_FILE_OPEN_PICKED) op->grant = EXACT_GRANT_PICKED_;
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->req_id = req_id;
    item->kind = work_kind;
    exact_val_w_list(&item->record, 7u);
    exact_val_w_f64(&item->record, (double)work_kind);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_val_w_f64(&item->record, (double)req_id);
    exact_val_w_f64(&item->record, (double)action);
    exact_val_w_cstr(&item->record, arg ? arg : "");
    if (data != NULL) {
        item->has_body = true;
        item->body_len = data_len;
        if (data_len > 0) {
            item->body = (uint8_t *)malloc(data_len);
            if (!item->body) abort();
            memcpy(item->body, data, data_len);
        }
    }
    if (tail && tail_len > 0) {
        item->tail = (uint8_t *)malloc(tail_len);
        if (!item->tail) abort();
        memcpy(item->tail, tail, tail_len);
        item->tail_len = tail_len;
    }
    exact_work_push_(rt, item);
}

#if !defined(__wasm__) && !defined(_WIN32)
/* `close` under a name that no function of an app can clash with. */
#define EXACT_SYMBOL_TEXT_(s) #s
#define EXACT_SYMBOL_PREFIX_(p) EXACT_SYMBOL_TEXT_(p)
EXACT_EXTERN_C_ int exact_fd_close_(int fd)
    __asm__(EXACT_SYMBOL_PREFIX_(__USER_LABEL_PREFIX__) "close");
#endif

/* Ends what a reply handed over when its call is gone or stopped waiting. */
static inline void exact_svc_give_back_(exact_runtime *rt, const exact_svc_reply *rep) {
    if (!rep->ok || rep->grant == 0u || rt->closing) return;
    if (rep->grant == EXACT_GRANT_TASK_) {
        if (rep->task_id != 0u) exact_life_end_task(rt, rep->task_id);
        return;
    }
    exact_val_r r = { rep->meta.data, rep->meta.length, 0 };
    double id = 0.0;
    uint32_t fields = 0u;
    if (rep->grant == EXACT_GRANT_PICKED_ && (!exact_val_r_list(&r, &fields) || fields != 3u)) return;
    if (!exact_val_r_f64(&r, &id)) return;
#if !defined(__wasm__) && !defined(_WIN32)
    bool some = false;
    double fd = -1.0;
    if (rep->grant == EXACT_GRANT_PICKED_ && exact_val_r_skip(&r) && exact_val_r_opt_tag(&r, &some)
        && some && exact_val_r_f64(&r, &fd) && fd >= 0.0) {
        (void)exact_fd_close_((int)fd);
    }
#endif
    if (id <= 0.0) return;
    exact_call session;
    memset(&session, 0, sizeof(session));
    session.rt = rt;
    session.id = EXACT_SESSION;
    exact_buf extra;
    exact_buf_init(&extra);
    exact_val_w_f64(&extra, id);
    exact_svc_send_view_op_(
        &session, EXACT_FILE, EXACT_FILE_RESULT,
        rep->grant == EXACT_GRANT_WATCH_ ? EXACT_FILE_WATCH_STOP : EXACT_FILE_CLOSE_PICKED,
        "", NULL, 0u, extra.data, extra.len, NULL, NULL, NULL);
    exact_buf_free(&extra);
}

static inline void exact_secret_send(
    exact_call *call, int action, const char *key,
    const uint8_t *data, size_t data_len,
    const uint8_t *opts_encoded, size_t opts_len,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    static const uint8_t empty_list[5] = { EXACT_LIST, 0, 0, 0, 0 };
    const uint8_t *tail = (opts_encoded && opts_len > 0) ? opts_encoded : empty_list;
    size_t tail_len = (opts_encoded && opts_len > 0) ? opts_len : sizeof(empty_list);
    exact_svc_send_view_op_(
        call, EXACT_SECRET, EXACT_SECRET_RESULT, action, key, data, data_len,
        tail, tail_len, on_reply, on_drop, userdata);
}

static inline void exact_file_send(
    exact_call *call, int action, const char *arg,
    const uint8_t *data, size_t data_len,
    const uint8_t *extra_encoded, size_t extra_len,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    static const uint8_t unit_val[1] = { EXACT_UNIT };
    const uint8_t *tail = (extra_encoded && extra_len > 0) ? extra_encoded : unit_val;
    size_t tail_len = (extra_encoded && extra_len > 0) ? extra_len : sizeof(unit_val);
    exact_svc_send_view_op_(
        call, EXACT_FILE, EXACT_FILE_RESULT, action, arg, data, data_len,
        tail, tail_len, on_reply, on_drop, userdata);
}

static inline void exact_bg_send(
    exact_call *call, int action, const char *task_id,
    const uint8_t *extra_encoded, size_t extra_len,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    exact_runtime *rt = call->rt;
    uint64_t req_id = ++rt->next_req;
    exact_svc_push_op_(rt, EXACT_BG_RESULT, call->id, req_id, on_reply, on_drop, userdata);
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->req_id = req_id;
    item->kind = EXACT_BG;
    exact_val_w_list(&item->record, 6u);
    exact_val_w_f64(&item->record, (double)EXACT_BG);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_val_w_f64(&item->record, (double)req_id);
    exact_val_w_f64(&item->record, (double)action);
    exact_val_w_cstr(&item->record, task_id ? task_id : "");
    if (extra_encoded && extra_len > 0) {
        exact_buf_append(&item->record, extra_encoded, extra_len);
    } else {
        exact_val_w_unit(&item->record);
    }
    exact_work_push_(rt, item);
}

static inline void exact_secret_opts_write(
    exact_buf *out, int accessible, int unlock, const char *prompt, const char *access_group
) {
    exact_val_w_list(out, 4u);
    exact_val_w_f64(out, (double)accessible);
    exact_val_w_f64(out, (double)unlock);
    if (prompt && prompt[0]) {
        exact_val_w_some(out);
        exact_val_w_cstr(out, prompt);
    } else {
        exact_val_w_none(out);
    }
    if (access_group && access_group[0]) {
        exact_val_w_some(out);
        exact_val_w_cstr(out, access_group);
    } else {
        exact_val_w_none(out);
    }
}

static inline void exact_bg_register(
    exact_call *call, const char *task_id, const char *kind, const char *handler,
    bool has_min_ms, double min_ms, bool requires_network, bool requires_charging,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    exact_buf extra;
    exact_buf_init(&extra);
    exact_val_w_list(&extra, 5u);
    exact_val_w_cstr(&extra, kind ? kind : "refresh");
    exact_val_w_cstr(&extra, handler ? handler : "");
    if (has_min_ms) {
        exact_val_w_some(&extra);
        exact_val_w_f64(&extra, min_ms);
    } else {
        exact_val_w_none(&extra);
    }
    exact_val_w_bool(&extra, requires_network);
    exact_val_w_bool(&extra, requires_charging);
    exact_bg_send(
        call, EXACT_BG_REGISTER, task_id, extra.data, extra.len, on_reply, on_drop, userdata);
    exact_buf_free(&extra);
}

static inline void exact_bg_request(
    exact_call *call, const char *task_id,
    bool has_min_ms, double min_ms, bool requires_network, bool requires_charging,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    exact_buf extra;
    exact_buf_init(&extra);
    exact_val_w_list(&extra, 3u);
    if (has_min_ms) {
        exact_val_w_some(&extra);
        exact_val_w_f64(&extra, min_ms);
    } else {
        exact_val_w_none(&extra);
    }
    exact_val_w_bool(&extra, requires_network);
    exact_val_w_bool(&extra, requires_charging);
    exact_bg_send(
        call, EXACT_BG_REQUEST, task_id, extra.data, extra.len, on_reply, on_drop, userdata);
    exact_buf_free(&extra);
}

typedef struct {
    exact_str lifetime;
    exact_str reason;
} exact_bg_availability_info;

static inline bool exact_bg_decode_availability(
    exact_bytes meta, exact_bg_availability_info *out
) {
    exact_val_r r = { meta.data, meta.length, 0u };
    uint32_t n = 0u;
    if (!exact_val_r_list(&r, &n) || n != 2u) return false;
    return exact_val_r_str(&r, &out->lifetime) && exact_val_r_str(&r, &out->reason);
}

typedef struct {
    exact_str data;
    exact_str caches;
    exact_str temp;
    bool has_shared;
    exact_str shared;
    bool has_assets;
    exact_str assets;
} exact_file_dirs_info;

static inline bool exact_file_decode_dirs(exact_bytes meta, exact_file_dirs_info *out) {
    memset(out, 0, sizeof(*out));
    exact_val_r r = { meta.data, meta.length, 0u };
    uint32_t n = 0u;
    if (!exact_val_r_list(&r, &n) || n != 5u) return false;
    if (!exact_val_r_str(&r, &out->data) || !exact_val_r_str(&r, &out->caches)
        || !exact_val_r_str(&r, &out->temp)) return false;
    if (!exact_val_r_opt_tag(&r, &out->has_shared)) return false;
    if (out->has_shared && !exact_val_r_str(&r, &out->shared)) return false;
    if (!exact_val_r_opt_tag(&r, &out->has_assets)) return false;
    if (out->has_assets && !exact_val_r_str(&r, &out->assets)) return false;
    return true;
}

static inline bool exact_svc_meta_bool(exact_bytes meta) {
    return meta.length >= 2u && meta.data && meta.data[0] == EXACT_BOOL && meta.data[1] != 0u;
}

static inline bool exact_svc_meta_is_none(exact_bytes meta) {
    return meta.length >= 1u && meta.data && meta.data[0] == EXACT_NONE;
}

static inline exact_str exact_svc_meta_first_str(exact_bytes meta) {
    exact_val_r r = { meta.data, meta.length, 0u };
    uint32_t n = 0u;
    exact_str out = { "", 0u };
    if (exact_val_r_list(&r, &n) && n > 0u) {
        (void)exact_val_r_str(&r, &out);
    }
    return out;
}

/* Resolves a package `bytes` wire text field (`@<index>` sidecar view or base64 text) into
 * turn-arena bytes so C, C++, Zig, Laser S, and Blood share one decoder. */
static inline bool exact_pkg_resolve_bytes(
    exact_runtime *rt, exact_str text, const exact_bytes *views, size_t view_count,
    exact_bytes *out
) {
    if (!out) return false;
    out->data = NULL;
    out->length = 0u;
    if (text.len >= 2u && text.data && text.data[0] == '@') {
        size_t idx = 0u;
        for (size_t i = 1u; i < text.len; i++) {
            char c = text.data[i];
            if (c < '0' || c > '9') return false;
            if (idx > (SIZE_MAX - 9u) / 10u) return false;
            idx = idx * 10u + (size_t)(c - '0');
        }
        if (idx >= view_count) return false;
        *out = views[idx];
        return true;
    }
    size_t cap = (text.len * 3u) / 4u + 1u;
    uint8_t *dst = (uint8_t *)exact_arena_alloc(rt, cap);
    size_t written = 0u;
    uint32_t acc = 0u;
    unsigned bits = 0u;
    for (size_t i = 0u; i < text.len; i++) {
        uint8_t b = (uint8_t)text.data[i];
        if (b == '=' || b == ' ' || b == '\t' || b == '\r' || b == '\n') continue;
        uint8_t v = 0u;
        if (b >= 'A' && b <= 'Z') v = (uint8_t)(b - 'A');
        else if (b >= 'a' && b <= 'z') v = (uint8_t)(b - 'a' + 26u);
        else if (b >= '0' && b <= '9') v = (uint8_t)(b - '0' + 52u);
        else if (b == '+' || b == '-') v = 62u;
        else if (b == '/' || b == '_') v = 63u;
        else return false;
        acc = (acc << 6) | (uint32_t)v;
        bits += 6u;
        if (bits >= 8u) {
            bits -= 8u;
            dst[written++] = (uint8_t)((acc >> bits) & 0xffu);
        }
    }
    out->data = dst;
    out->length = written;
    return true;
}

/* --- Device packages (LLP 1279 step 5c) --- */
static inline void exact_svc_copy_views_(
    exact_work_item_ *item, const exact_bytes *views, size_t view_count
) {
    if (!views || view_count == 0) return;
    item->extra_views = (uint8_t **)calloc(view_count, sizeof(uint8_t *));
    item->extra_view_lens = (size_t *)calloc(view_count, sizeof(size_t));
    if (!item->extra_views || !item->extra_view_lens) abort();
    item->extra_view_count = view_count;
    for (size_t i = 0; i < view_count; i++) {
        item->extra_view_lens[i] = views[i].length;
        if (views[i].length > 0 && views[i].data) {
            item->extra_views[i] = (uint8_t *)malloc(views[i].length);
            if (!item->extra_views[i]) abort();
            memcpy(item->extra_views[i], views[i].data, views[i].length);
        }
    }
}

static inline void exact_package_call(
    exact_call *call, const char *package_name, const char *operation,
    const uint8_t *args_encoded, size_t args_len,
    const exact_bytes *views, size_t view_count,
    exact_pkg_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    exact_runtime *rt = call->rt;
    uint64_t req_id = ++rt->next_req;
    exact_svc_op_ *op = exact_svc_push_op_(
        rt, EXACT_PACKAGE_RESULT, call->id, req_id, NULL, on_drop, userdata);
    op->on_pkg_reply = on_reply;

    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->req_id = req_id;
    item->kind = EXACT_PACKAGE_CALL;
    exact_val_w_list(&item->record, 7u);
    exact_val_w_f64(&item->record, (double)EXACT_PACKAGE_CALL);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_val_w_f64(&item->record, (double)req_id);
    exact_val_w_cstr(&item->record, package_name ? package_name : "");
    exact_val_w_cstr(&item->record, operation ? operation : "");
    if (args_encoded && args_len > 0) {
        exact_buf_append(&item->record, args_encoded, args_len);
    } else {
        exact_val_w_list(&item->record, 0u);
    }
    exact_svc_copy_views_(item, views, view_count);
    exact_work_push_(rt, item);
}

static inline uint64_t exact_package_subscribe(
    exact_call *call, const char *package_name, const char *event_name,
    const uint8_t *args_encoded, size_t args_len,
    const exact_bytes *views, size_t view_count,
    exact_pkg_event_cb on_event, exact_drop_cb on_drop, void *userdata
) {
    exact_runtime *rt = call->rt;
    struct exact_svc_state_ *svc = exact_svc_ensure_(rt);
    uint64_t sub_id = ++svc->next_pkg_sub;
    exact_pkg_sub_ *sub = (exact_pkg_sub_ *)calloc(1, sizeof(exact_pkg_sub_));
    if (!sub) abort();
    sub->call_id = call->id;
    sub->sub_id = sub_id;
    sub->on_event = on_event;
    sub->on_drop = on_drop;
    sub->userdata = userdata;
    sub->next = svc->pkg_subs;
    svc->pkg_subs = sub;

    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->kind = EXACT_PACKAGE_SUBSCRIBE;
    exact_val_w_list(&item->record, 7u);
    exact_val_w_f64(&item->record, (double)EXACT_PACKAGE_SUBSCRIBE);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_val_w_f64(&item->record, (double)sub_id);
    exact_val_w_cstr(&item->record, package_name ? package_name : "");
    exact_val_w_cstr(&item->record, event_name ? event_name : "");
    if (args_encoded && args_len > 0) {
        exact_buf_append(&item->record, args_encoded, args_len);
    } else {
        exact_val_w_list(&item->record, 0u);
    }
    exact_svc_copy_views_(item, views, view_count);
    exact_work_push_(rt, item);
    return sub_id;
}

static inline void exact_package_unsubscribe(exact_runtime *rt, uint64_t sub_id) {
    if (rt->svc) {
        for (exact_pkg_sub_ **p = &rt->svc->pkg_subs; *p; p = &(*p)->next) {
            if ((*p)->sub_id == sub_id) {
                exact_pkg_sub_ *hit = *p;
                *p = hit->next;
                if (hit->on_drop) hit->on_drop(hit->userdata);
                free(hit);
                break;
            }
        }
    }
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = EXACT_SESSION;
    item->kind = EXACT_PACKAGE_UNSUBSCRIBE;
    exact_val_w_list(&item->record, 2u);
    exact_val_w_f64(&item->record, (double)EXACT_PACKAGE_UNSUBSCRIBE);
    exact_val_w_f64(&item->record, (double)sub_id);
    exact_work_push_(rt, item);
}

/* --- Platform main-thread handles (LLP 1279 step 5c) ---
 * Runs `run(user_data, handles)` on the host's main/UI thread.
 *
 * HANDLE LIFETIME: every non-null pointer inside `handles` (`android_application`,
 * `android_activity`, `java_vm`, `class_loader`, `ios_window_scene`, `ios_window`,
 * `ios_view_controller`, `macos_window`, `windows_hwnd`, `linux_gtk_window`) is borrowed
 * ONLY for the synchronous duration of `run`. Do NOT store, cache, or use any handle after
 * `run` returns.
 *
 * OWNERSHIP: either `run` OR `drop_ctx` is invoked exactly once for `user_data`. */
static inline void exact_platform_main_thread(
    exact_call *call, exact_main_fn run, exact_main_drop_fn drop_ctx, void *user_data,
    exact_svc_cb on_done, exact_drop_cb on_drop, void *done_userdata
) {
#ifdef __wasm__
    (void)run;
    if (drop_ctx) drop_ctx(user_data);
    if (on_done) {
        exact_svc_reply rep;
        memset(&rep, 0, sizeof(rep));
        rep.ok = false;
        rep.code = exact_str_lit("E_UNSUPPORTED");
        rep.message = exact_str_lit(
            "A web page has no native window, activity, or view controller handles; "
            "use browser APIs or device packages instead.");
        on_done(call, &rep, done_userdata);
    } else if (on_drop) {
        on_drop(done_userdata);
    }
#else
    if (!run || !drop_ctx) {
        if (drop_ctx) drop_ctx(user_data);
        if (on_done) {
            exact_svc_reply rep;
            memset(&rep, 0, sizeof(rep));
            rep.ok = false;
            rep.code = exact_str_lit("E_INVALID_ARG");
            rep.message = exact_str_lit("run and drop_ctx must both be non-null");
            on_done(call, &rep, done_userdata);
        } else if (on_drop) {
            on_drop(done_userdata);
        }
        return;
    }
    exact_runtime *rt = call->rt;
    uint64_t req_id = ++rt->next_req;
    exact_svc_push_op_(
        rt, EXACT_PLATFORM_MAIN_RESULT, call->id, req_id, on_done, on_drop, done_userdata);
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->req_id = req_id;
    item->kind = EXACT_PLATFORM_MAIN;
    item->has_main_closure = true;
    item->main_closure.run = run;
    item->main_closure.drop_ctx = drop_ctx;
    item->main_closure.user_data = user_data;
    exact_val_w_list(&item->record, 4u);
    exact_val_w_f64(&item->record, (double)EXACT_PLATFORM_MAIN);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_val_w_f64(&item->record, (double)req_id);
    exact_work_push_(rt, item);
#endif
}

/* --- Streams to a screen (LLP 1279 step 5c, LLP 1172.008 E4) --- */
static inline void exact_stream_open(exact_call *call, int kind, uint32_t capacity) {
    if (!call || call->answered) return;
    exact_runtime *rt = call->rt;
    uint32_t cap = (kind == EXACT_STREAM_EVERY) ? (capacity ? capacity : 64u) : 1u;
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->kind = EXACT_STREAM_OPEN;
    exact_val_w_list(&item->record, 4u);
    exact_val_w_f64(&item->record, (double)EXACT_STREAM_OPEN);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_val_w_f64(&item->record, (double)kind);
    exact_val_w_f64(&item->record, (double)cap);
    exact_work_push_(rt, item);
}

static inline void exact_stream_on_demand(
    exact_call *call, exact_stream_demand_cb on_demand, exact_drop_cb on_drop, void *userdata
) {
    if (!call) return;
    struct exact_svc_state_ *svc = exact_svc_ensure_(call->rt);
    for (exact_stream_cb_ *s = svc->streams; s; s = s->next) {
        if (s->call_id == call->id) {
            if (s->on_drop) s->on_drop(s->userdata);
            s->on_demand = on_demand;
            s->on_drop = on_drop;
            s->userdata = userdata;
            return;
        }
    }
    exact_stream_cb_ *s = (exact_stream_cb_ *)calloc(1, sizeof(exact_stream_cb_));
    if (!s) abort();
    s->call_id = call->id;
    s->on_demand = on_demand;
    s->on_drop = on_drop;
    s->userdata = userdata;
    s->next = svc->streams;
    svc->streams = s;
}

static inline void exact_stream_emit(
    exact_call *call, const uint8_t *encoded_val, size_t val_len
) {
    if (!call || call->answered) return;
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->kind = EXACT_STREAM_EMIT;
    exact_val_w_list(&item->record, 3u);
    exact_val_w_f64(&item->record, (double)EXACT_STREAM_EMIT);
    exact_val_w_f64(&item->record, (double)call->id);
    if (encoded_val && val_len > 0) {
        exact_buf_append(&item->record, encoded_val, val_len);
    } else {
        exact_val_w_unit(&item->record);
    }
    exact_work_push_(call->rt, item);
}

static inline void exact_stream_emit_table(exact_call *call, exact_table_ref_ ref) {
    if (!call || call->answered || (!ref.owned && !ref.held)) return;
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->is_bytes_sample = false;
    if (ref.owned) {
        item->kind = EXACT_STREAM_EMIT_VIEW;
        item->owned_table = exact_slab_buf_retain_(ref.owned);
        exact_val_w_list(&item->record, 4u);
        exact_val_w_f64(&item->record, (double)EXACT_STREAM_EMIT_VIEW);
        exact_val_w_f64(&item->record, (double)call->id);
    } else {
        item->kind = EXACT_STREAM_EMIT_HANDLE;
        item->held_table = exact_held_retain_(ref.held);
        exact_val_w_list(&item->record, 4u);
        exact_val_w_f64(&item->record, (double)EXACT_STREAM_EMIT_HANDLE);
        exact_val_w_f64(&item->record, (double)call->id);
        exact_val_w_f64(&item->record, (double)ref.held->handle);
        exact_val_w_bool(&item->record, false);
    }
    exact_work_push_(call->rt, item);
}

static inline void exact_stream_emit_bytes(exact_call *call, const uint8_t *data, size_t len) {
    if (!call || call->answered) return;
    exact_slab_buf_ *buf = exact_slab_buf_alloc_(len);
    if (!buf) abort();
    if (data) memcpy(buf->bytes, data, len);
    else memset(buf->bytes, 0, len);
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->kind = EXACT_STREAM_EMIT_VIEW;
    item->is_bytes_sample = true;
    item->owned_table = buf;
    exact_val_w_list(&item->record, 4u);
    exact_val_w_f64(&item->record, (double)EXACT_STREAM_EMIT_VIEW);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_work_push_(call->rt, item);
}

static inline void exact_stream_end(exact_call *call) {
    if (!call || call->answered) return;
    call->answered = true;
    exact_runtime *rt = call->rt;
    if (rt->svc) {
        for (exact_stream_cb_ **p = &rt->svc->streams; *p; p = &(*p)->next) {
            if ((*p)->call_id == call->id) {
                exact_stream_cb_ *d = *p;
                *p = d->next;
                if (d->on_drop) d->on_drop(d->userdata);
                free(d);
                break;
            }
        }
    }
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->kind = EXACT_STREAM_END;
    exact_val_w_list(&item->record, 2u);
    exact_val_w_f64(&item->record, (double)EXACT_STREAM_END);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_work_push_(rt, item);
    exact_call_unlink_(rt, call, false);
}

/* --- Resource waking / refresh (LLP 1279 step 5c) --- */
static inline void exact_refresh_emit_(
    exact_runtime *rt, const char *const *names, size_t count
) {
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = EXACT_SESSION;
    item->kind = EXACT_REFRESH;
    exact_val_w_list(&item->record, 2u);
    exact_val_w_f64(&item->record, (double)EXACT_REFRESH);
    exact_val_w_list(&item->record, (uint32_t)count);
    for (size_t i = 0; i < count; i++) {
        exact_val_w_cstr(&item->record, names[i] ? names[i] : "");
    }
    exact_work_push_(rt, item);
}

static inline void exact_refresh_many(
    exact_runtime *rt, const char *const *names, size_t count
) {
    if (names && count > 0u) exact_refresh_emit_(rt, names, count);
}

static inline void exact_refresh(exact_runtime *rt, const char *name) {
    if (!name || !name[0]) return;
    exact_refresh_many(rt, &name, 1u);
}

static inline void exact_refresh_all(exact_runtime *rt) {
    exact_refresh_emit_(rt, NULL, 0u); /* an empty list means every source */
}

static inline void exact_shared_release_(exact_shared_ *sh);

/* Thread-safe Refresher / wake handle usable from any OS thread. */
static inline exact_refresher *exact_refresher_new(exact_runtime *rt) {
    if (!rt || !rt->shared) return NULL;
    exact_shared_ *sh = rt->shared;
    exact_lock_acquire_(&sh->mu);
    sh->refs++;
    exact_lock_release_(&sh->mu);
    return sh;
}

static inline exact_refresher *exact_refresher_clone(exact_refresher *r) {
    if (!r) return NULL;
    exact_lock_acquire_(&r->mu);
    r->refs++;
    exact_lock_release_(&r->mu);
    return r;
}

static inline void exact_refresher_free(exact_refresher *r) {
    exact_shared_release_(r);
}

static inline void exact_refresher_notify_(exact_refresher *r, bool wake_now, exact_host host) {
    (void)r;
    if (!wake_now) return;
#ifndef __wasm__
    if (host.wake) host.wake(host.context, host.opening);
#else
    exact_wasm_wake(host.opening);
#endif
}

static inline void exact_refresher_push_(
    exact_refresher *r, const char *const *names, size_t count
) {
    if (!r) return;
    exact_lock_acquire_(&r->mu);
    if (r->closed) {
        exact_lock_release_(&r->mu);
        return;
    }
    if (!names || count == 0u) {
        r->pending_refresh_all = true;
    } else if (!r->pending_refresh_all) {
        for (size_t i = 0u; i < count; i++) {
            const char *src = names[i];
            if (!src || !src[0]) continue;
            size_t len = strlen(src);
            char *copy = (char *)malloc(len + 1u);
            exact_str_node_ *n = (exact_str_node_ *)malloc(sizeof(exact_str_node_));
            if (!copy || !n) abort();
            memcpy(copy, src, len + 1u);
            n->text = copy;
            n->next = r->pending_refreshes;
            r->pending_refreshes = n;
        }
    }
    bool wake_now = !r->turning;
    exact_host host = r->host;
    exact_lock_release_(&r->mu);
    exact_refresher_notify_(r, wake_now, host);
}

static inline void exact_refresher_refresh_many(
    exact_refresher *r, const char *const *names, size_t count
) {
    if (names && count > 0u) exact_refresher_push_(r, names, count);
}

static inline void exact_refresher_refresh(exact_refresher *r, const char *name) {
    if (!name || !name[0]) return;
    exact_refresher_refresh_many(r, &name, 1u);
}

static inline void exact_refresher_refresh_all(exact_refresher *r) {
    exact_refresher_push_(r, NULL, 0u);
}

static inline void exact_refresher_wake(exact_refresher *r) {
    if (!r) return;
    exact_lock_acquire_(&r->mu);
    if (r->closed) {
        exact_lock_release_(&r->mu);
        return;
    }
    r->wake_pending = true;
    bool wake_now = !r->turning;
    exact_host host = r->host;
    exact_lock_release_(&r->mu);
    exact_refresher_notify_(r, wake_now, host);
}

static inline uint64_t exact_on_wake(
    exact_runtime *rt, exact_wake_cb cb, exact_drop_cb on_drop, void *userdata
) {
    if (!rt) return 0u;
    struct exact_svc_state_ *svc = exact_svc_ensure_(rt);
    uint64_t id = ++svc->next_wake_sub;
    exact_wake_sub_ *s = (exact_wake_sub_ *)calloc(1, sizeof(exact_wake_sub_));
    if (!s) abort();
    s->sub_id = id;
    s->cb = cb;
    s->on_drop = on_drop;
    s->userdata = userdata;
    s->next = svc->wake_subs;
    svc->wake_subs = s;
    return id;
}

static inline void exact_off_wake(exact_runtime *rt, uint64_t sub_id) {
    if (!rt || !rt->svc) return;
    struct exact_svc_state_ *svc = rt->svc;
    for (exact_wake_sub_ **p = &svc->wake_subs; *p; p = &(*p)->next) {
        if ((*p)->sub_id == sub_id) {
            exact_wake_sub_ *hit = *p;
            if (hit->dead) return;
            if (svc->wake_dispatch_depth > 0u) {
                hit->dead = true;
                hit->cb = NULL;
                return;
            }
            *p = hit->next;
            exact_drop_cb dr = hit->on_drop;
            void *ud = hit->userdata;
            free(hit);
            if (dr) dr(ud);
            return;
        }
    }
}

#include "exact_services_internal.h"

#endif /* EXACT_SERVICES_H */
