/* Internal turn-emission, event-dispatch, and cleanup helpers for `exact_services.h`.
 * Included at the bottom of `exact_services.h`; not a standalone header. */
#ifndef EXACT_SERVICES_INTERNAL_H
#define EXACT_SERVICES_INTERNAL_H

static inline size_t exact_out_alloc_view_(exact_runtime *rt, size_t *view_cap) {
    if (rt->out_view_count == *view_cap) {
        *view_cap = *view_cap ? *view_cap * 2u : 8u;
        rt->out_views = (exact_view *)realloc(rt->out_views, *view_cap * sizeof(exact_view));
        rt->out_bodies = (uint8_t **)realloc(rt->out_bodies, *view_cap * sizeof(uint8_t *));
        rt->out_slabs = (exact_slab_buf_ **)realloc(rt->out_slabs, *view_cap * sizeof(exact_slab_buf_ *));
        if (!rt->out_views || !rt->out_bodies || !rt->out_slabs) abort();
    }
    return rt->out_view_count++;
}

static inline size_t exact_svc_push_body_view_(
    exact_runtime *rt, uint8_t *data, size_t len, size_t *view_cap
) {
    size_t place = exact_out_alloc_view_(rt, view_cap);
    rt->out_views[place].handle = 0;
    rt->out_views[place].bytes.data = data;
    rt->out_views[place].bytes.length = len;
    rt->out_bodies[place] = data;
    rt->out_slabs[place] = NULL;
    return place;
}

static inline void exact_out_push_body_(
    exact_runtime *rt, exact_work_item_ *item, size_t *view_cap, size_t *body_bytes
) {
    size_t place = exact_svc_push_body_view_(rt, item->body, item->body_len, view_cap);
    item->body = NULL;
    *body_bytes += item->body_len;
    exact_val_w_some(&rt->out_records);
    exact_val_w_f64(&rt->out_records, (double)place);
}

static inline size_t exact_svc_push_slab_view_(
    exact_runtime *rt, exact_slab_buf_ *buf, size_t *view_cap, size_t *body_bytes
) {
    size_t place = exact_out_alloc_view_(rt, view_cap);
    rt->out_bodies[place] = NULL;
#ifdef __wasm__
    rt->out_views[place].handle = 0;
    rt->out_views[place].bytes.data = buf->bytes;
    rt->out_views[place].bytes.length = buf->length;
    rt->out_slabs[place] = buf;
    *body_bytes += buf->length;
#else
    (void)body_bytes;
    rt->out_views[place].handle = (uint64_t)(uintptr_t)buf;
    rt->out_views[place].bytes.data = buf->bytes;
    rt->out_views[place].bytes.length = buf->length;
    rt->out_slabs[place] = NULL;
#endif
    return place;
}

static inline void exact_svc_sweep_wakes_(struct exact_svc_state_ *svc) {
    if (!svc || svc->wake_dispatch_depth > 0u) return;
    for (;;) {
        exact_wake_sub_ **p = &svc->wake_subs;
        while (*p && !(*p)->dead) p = &(*p)->next;
        exact_wake_sub_ *hit = *p;
        if (!hit) return;
        *p = hit->next;
        exact_drop_cb dr = hit->on_drop;
        void *ud = hit->userdata;
        free(hit);
        if (dr) dr(ud); /* may remove other subscriptions, so the walk starts again */
    }
}

static inline void exact_svc_drain_pending_(exact_runtime *rt) {
    if (!rt || !rt->shared) return;
    exact_shared_ *sh = rt->shared;
    exact_lock_acquire_(&sh->mu);
    bool woke = sh->wake_pending;
    bool all = sh->pending_refresh_all;
    exact_str_node_ *names_list = sh->pending_refreshes;
    sh->wake_pending = false;
    sh->pending_refresh_all = false;
    sh->pending_refreshes = NULL;
    exact_lock_release_(&sh->mu);

    if (all) {
        exact_refresh_all(rt);
    } else if (names_list) {
        size_t n = 0u;
        for (exact_str_node_ *c = names_list; c; c = c->next) n++;
        const char **arr = (const char **)malloc(n * sizeof(char *));
        if (!arr) abort();
        size_t idx = n;
        for (exact_str_node_ *c = names_list; c; c = c->next) arr[--idx] = c->text;
        exact_refresh_many(rt, arr, n);
        free(arr);
    }
    while (names_list) {
        exact_str_node_ *d = names_list;
        names_list = d->next;
        free(d->text);
        free(d);
    }

    if (woke && rt->svc && rt->svc->wake_subs) {
        struct exact_svc_state_ *svc = rt->svc;
        uint64_t max_id = svc->next_wake_sub;
        svc->wake_dispatch_depth++;
        for (exact_wake_sub_ *s = svc->wake_subs; s; s = s->next) {
            if (!s->dead && s->sub_id <= max_id && s->cb) s->cb(rt, s->userdata);
        }
        svc->wake_dispatch_depth--;
        exact_svc_sweep_wakes_(svc);
    }
}

static inline void exact_svc_item_extra_(
    const exact_work_item_ *item, size_t *extra_rec, size_t *extra_body
) {
    if (item->kind == EXACT_SEND || item->kind == EXACT_SECRET || item->kind == EXACT_FILE) {
        *extra_rec += 20u;
    } else if (item->kind == EXACT_ANSWER_VIEW || item->kind == EXACT_PLATFORM_MAIN) {
        *extra_rec += 9u;
    } else if (item->kind == EXACT_STREAM_EMIT_VIEW) {
        *extra_rec += 10u;
    } else if (item->kind == EXACT_PACKAGE_CALL || item->kind == EXACT_PACKAGE_SUBSCRIBE) {
        *extra_rec += 5u + item->extra_view_count * 9u;
        for (size_t i = 0; i < item->extra_view_count; i++) *extra_body += item->extra_view_lens[i];
    }
#ifdef __wasm__
    if ((item->kind == EXACT_ANSWER_VIEW || item->kind == EXACT_STREAM_EMIT_VIEW)
        && item->owned_table) {
        *extra_body += item->owned_table->length;
    }
#endif
}

static inline void exact_svc_emit_work_item_(
    exact_runtime *rt, exact_work_item_ *item, size_t *view_cap, size_t *body_bytes
) {
    if (item->kind == EXACT_SECRET || item->kind == EXACT_FILE) {
        if (item->has_body) {
            exact_out_push_body_(rt, item, view_cap, body_bytes);
        } else {
            exact_val_w_none(&rt->out_records);
        }
        if (item->tail && item->tail_len > 0) {
            exact_buf_append(&rt->out_records, item->tail, item->tail_len);
        }
    } else if (item->kind == EXACT_PACKAGE_CALL || item->kind == EXACT_PACKAGE_SUBSCRIBE) {
        exact_val_w_list(&rt->out_records, (uint32_t)item->extra_view_count);
        for (size_t i = 0; i < item->extra_view_count; i++) {
            size_t place = exact_svc_push_body_view_(
                rt, item->extra_views[i], item->extra_view_lens[i], view_cap);
            item->extra_views[i] = NULL;
            *body_bytes += item->extra_view_lens[i];
            exact_val_w_f64(&rt->out_records, (double)place);
        }
    } else if (item->kind == EXACT_PLATFORM_MAIN && item->has_main_closure) {
        size_t sz = sizeof(exact_main_closure);
        uint8_t *copy = (uint8_t *)malloc(sz);
        if (!copy) abort();
        memcpy(copy, &item->main_closure, sz);
        item->has_main_closure = false; /* ownership transfers to Exact */
        size_t place = exact_svc_push_body_view_(rt, copy, sz, view_cap);
        *body_bytes += sz;
        exact_val_w_f64(&rt->out_records, (double)place);
    } else if (item->kind == EXACT_STREAM_EMIT_VIEW && item->owned_table) {
        size_t place = exact_svc_push_slab_view_(rt, item->owned_table, view_cap, body_bytes);
        item->owned_table = NULL;
        exact_val_w_f64(&rt->out_records, (double)place);
        exact_val_w_bool(&rt->out_records, item->is_bytes_sample);
    } else if (item->kind == EXACT_STREAM_EMIT_HANDLE && item->held_table) {
        exact_held_release_(item->held_table);
        item->held_table = NULL;
    }
}

static inline bool exact_svc_refuse_wasm_(exact_runtime *rt, exact_work_item_ *item) {
    uint8_t ev = 0;
    if (item->kind == EXACT_SECRET) ev = EXACT_SECRET_RESULT;
    else if (item->kind == EXACT_FILE) ev = EXACT_FILE_RESULT;
    else if (item->kind == EXACT_BG) ev = EXACT_BG_RESULT;
    else if (item->kind == EXACT_PACKAGE_CALL) ev = EXACT_PACKAGE_RESULT;
    else if (item->kind == EXACT_PLATFORM_MAIN) ev = EXACT_PLATFORM_MAIN_RESULT;
    else return false;
    exact_svc_op_ *hit = NULL;
    if (rt->svc) {
        for (exact_svc_op_ **p = &rt->svc->ops; *p; p = &(*p)->next) {
            if ((*p)->event_kind == ev && (*p)->req_id == item->req_id) {
                hit = *p; *p = hit->next; break;
            }
        }
    }
    if (!hit) return true;
    exact_call *c = hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
    exact_str code = exact_str_lit("E_TOO_LARGE");
    exact_str msg = exact_str_lit("WebAssembly memory limit: payload exceeds 16 MiB batch limit");
    if (ev == EXACT_PACKAGE_RESULT && hit->on_pkg_reply && (hit->call_id == EXACT_SESSION || c)) {
        exact_pkg_reply rep;
        memset(&rep, 0, sizeof(rep));
        rep.ok = false; rep.code = code; rep.message = msg;
        hit->on_pkg_reply(c, &rep, hit->userdata);
    } else if (hit->on_reply && (hit->call_id == EXACT_SESSION || c)) {
        exact_svc_reply rep;
        memset(&rep, 0, sizeof(rep));
        rep.ok = false; rep.code = code; rep.message = msg;
        hit->on_reply(c, &rep, hit->userdata);
    } else if (hit->on_drop) {
        hit->on_drop(hit->userdata);
    }
    free(hit);
    return true;
}

static inline exact_svc_op_ *exact_svc_take_op_(exact_runtime *rt, uint8_t ev_kind, uint64_t req_id) {
    if (!rt->svc) return NULL;
    for (exact_svc_op_ **p = &rt->svc->ops; *p; p = &(*p)->next) {
        if ((*p)->event_kind == ev_kind && (*p)->req_id == req_id) {
            exact_svc_op_ *hit = *p;
            *p = hit->next;
            return hit;
        }
    }
    return NULL;
}

/* `call` is NULL for session work and for a call that has ended. */
static inline void exact_svc_deliver_(
    exact_runtime *rt, const exact_svc_op_ *op, exact_call *call, const exact_svc_reply *rep
) {
    if (op->on_reply && (op->call_id == EXACT_SESSION || call)) {
        op->on_reply(call, rep, op->userdata);
        return;
    }
    exact_svc_give_back_(rt, rep);
    if (op->on_drop) op->on_drop(op->userdata);
}

static inline void exact_svc_drop_call_(exact_runtime *rt, uint64_t call_id) {
    if (!rt->svc) return;
    for (;;) {
        exact_svc_timer_ *d = NULL;
        for (exact_svc_timer_ **p = &rt->svc->timers; *p; p = &(*p)->next) {
            if ((*p)->call_id == call_id) { d = *p; *p = d->next; break; }
        }
        if (!d) break;
        exact_svc_emit_timer_clear_(rt, d->timer_id);
        if (d->on_drop) d->on_drop(d->userdata);
        free(d);
    }
    for (;;) {
        exact_svc_op_ *d = NULL;
        for (exact_svc_op_ **p = &rt->svc->ops; *p; p = &(*p)->next) {
            if ((*p)->call_id == call_id) { d = *p; *p = d->next; break; }
        }
        if (!d) break;
        exact_drop_cb dr = d->on_drop;
        void *ud = d->userdata;
        if (d->grant != 0u) {
            /* The reply may already be under way: keep the entry, to give back what it brings. */
            d->call_id = EXACT_SESSION;
            d->on_reply = NULL;
            d->on_drop = NULL;
            d->next = rt->svc->ops;
            rt->svc->ops = d;
        } else {
            free(d);
        }
        if (dr) dr(ud);
    }
    for (;;) {
        exact_pkg_sub_ *d = NULL;
        for (exact_pkg_sub_ **p = &rt->svc->pkg_subs; *p; p = &(*p)->next) {
            if ((*p)->call_id == call_id) { d = *p; *p = d->next; break; }
        }
        if (!d) break;
        if (d->on_drop) d->on_drop(d->userdata);
        free(d);
    }
    for (;;) {
        exact_stream_cb_ *d = NULL;
        for (exact_stream_cb_ **p = &rt->svc->streams; *p; p = &(*p)->next) {
            if ((*p)->call_id == call_id) { d = *p; *p = d->next; break; }
        }
        if (!d) break;
        if (d->on_drop) d->on_drop(d->userdata);
        free(d);
    }
}

static inline void exact_svc_close_(exact_runtime *rt) {
    if (!rt->svc) return;
    while (rt->svc->timers || rt->svc->ops || rt->svc->pkg_subs || rt->svc->streams
        || rt->svc->wake_subs || rt->svc->life_drop || rt->svc->file_watch_drop) {
        while (rt->svc->timers) {
            exact_svc_timer_ *t = rt->svc->timers;
            rt->svc->timers = t->next;
            if (t->on_drop) t->on_drop(t->userdata);
            free(t);
        }
        while (rt->svc->ops) {
            exact_svc_op_ *op = rt->svc->ops;
            rt->svc->ops = op->next;
            if (op->on_drop) op->on_drop(op->userdata);
            free(op);
        }
        while (rt->svc->pkg_subs) {
            exact_pkg_sub_ *s = rt->svc->pkg_subs;
            rt->svc->pkg_subs = s->next;
            if (s->on_drop) s->on_drop(s->userdata);
            free(s);
        }
        while (rt->svc->streams) {
            exact_stream_cb_ *s = rt->svc->streams;
            rt->svc->streams = s->next;
            if (s->on_drop) s->on_drop(s->userdata);
            free(s);
        }
        while (rt->svc->wake_subs) {
            exact_wake_sub_ *w = rt->svc->wake_subs;
            rt->svc->wake_subs = w->next;
            if (!w->dead && w->on_drop) w->on_drop(w->userdata);
            free(w);
        }
        if (rt->svc->life_drop) {
            exact_drop_cb d = rt->svc->life_drop;
            void *ud = rt->svc->life_ud;
            rt->svc->life_cb = NULL;
            rt->svc->life_drop = NULL;
            rt->svc->life_ud = NULL;
            d(ud);
        }
        if (rt->svc->file_watch_drop) {
            exact_drop_cb d = rt->svc->file_watch_drop;
            void *ud = rt->svc->file_watch_ud;
            rt->svc->file_watch_cb = NULL;
            rt->svc->file_watch_drop = NULL;
            rt->svc->file_watch_ud = NULL;
            d(ud);
        }
    }
    free(rt->svc);
    rt->svc = NULL;
}

static inline int exact_svc_handle_event_(
    exact_runtime *rt, const exact_batch *events, int kind, uint32_t fields, exact_val_r *r
) {
    if (kind == EXACT_CLOCK && fields == 6u) {
        double ws = 0.0, wn = 0.0, ms = 0.0, mn = 0.0;
        uint32_t wc = 0;
        if (!exact_val_r_f64(r, &ws) || !exact_val_r_f64(r, &wn)
            || !exact_val_r_f64(r, &ms) || !exact_val_r_f64(r, &mn)
            || !exact_val_r_list(r, &wc)) return -1;
        struct exact_svc_state_ *svc = exact_svc_ensure_(rt);
        svc->clock.wall_secs = ws;
        svc->clock.wall_nanos = wn;
        svc->clock.mono_secs = ms;
        svc->clock.mono_nanos = mn;
        for (uint32_t k = 0; k < wc; k++) {
            double w = 0.0;
            if (!exact_val_r_f64(r, &w)) return -1;
            if (k < 8u) svc->clock.entropy[k] = (uint32_t)w;
        }
        svc->clock.valid = true;
        exact_rng_reseed_(&svc->rng, svc->clock.entropy);
        return 1;
    }
    if (kind == EXACT_TIMER_FIRED && fields == 2u) {
        double tf = 0.0;
        if (!exact_val_r_f64(r, &tf)) return -1;
        uint64_t tid = (uint64_t)tf;
        exact_svc_timer_ *hit = NULL;
        if (rt->svc) {
            for (exact_svc_timer_ **p = &rt->svc->timers; *p; p = &(*p)->next) {
                if ((*p)->timer_id == tid) { hit = *p; *p = hit->next; break; }
            }
        }
        if (hit) {
            exact_call *c = hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
            if (hit->call_id == EXACT_SESSION || c != NULL) {
                if (hit->on_fire) hit->on_fire(c, tid, hit->userdata);
            } else if (hit->on_drop) {
                hit->on_drop(hit->userdata);
            }
            free(hit);
            return 1;
        }
        return 2;
    }
    if (kind == EXACT_LIFE && fields == 3u) {
        double lkf = 0.0, tidf = 0.0;
        if (!exact_val_r_f64(r, &lkf) || !exact_val_r_f64(r, &tidf)) return -1;
        int lk = (int)lkf;
        struct exact_svc_state_ *svc = exact_svc_ensure_(rt);
        if (lk == EXACT_LIFE_FOREGROUND || lk == EXACT_LIFE_BACKGROUND) svc->life_state = lk;
        if (svc->life_cb) svc->life_cb(rt, lk, (uint64_t)tidf, svc->life_ud);
        return 1;
    }
    if (kind == EXACT_LIFE_TASK_RESULT && fields == 7u) {
        double reqf = 0.0, tidf = 0.0;
        bool ok = false, has_rem = false;
        double rem = 0.0;
        exact_str code = { NULL, 0 }, msg = { NULL, 0 };
        if (!exact_val_r_f64(r, &reqf) || !exact_val_r_bool(r, &ok) || !exact_val_r_f64(r, &tidf)) return -1;
        if (r->pos < r->len && r->data[r->pos] == EXACT_SOME) {
            r->pos++; has_rem = true;
            if (!exact_val_r_f64(r, &rem)) return -1;
        } else if (r->pos < r->len && r->data[r->pos] == EXACT_NONE) {
            r->pos++;
        } else return -1;
        if (!exact_val_r_str(r, &code) || !exact_val_r_str(r, &msg)) return -1;
        exact_svc_op_ *hit = exact_svc_take_op_(rt, EXACT_LIFE_TASK_RESULT, (uint64_t)reqf);
        if (hit) {
            exact_call *c = hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
            exact_svc_reply rep;
            memset(&rep, 0, sizeof(rep));
            rep.ok = ok; rep.task_id = (uint64_t)tidf;
            rep.has_remaining_ms = has_rem; rep.remaining_ms = rem;
            rep.code = code; rep.message = msg;
            rep.grant = hit->grant;
            exact_svc_deliver_(rt, hit, c, &rep);
            free(hit);
            return 1;
        }
        return 2;
    }
    if ((kind == EXACT_SECRET_RESULT || kind == EXACT_FILE_RESULT) && fields == 7u) {
        double reqf = 0.0, placef = 0.0;
        bool ok = false, has_data = false;
        exact_str code = { NULL, 0 }, msg = { NULL, 0 };
        if (!exact_val_r_f64(r, &reqf) || !exact_val_r_bool(r, &ok)) return -1;
        if (r->pos < r->len && r->data[r->pos] == EXACT_SOME) {
            r->pos++; has_data = true;
            if (!exact_val_r_f64(r, &placef) || (size_t)placef >= events->view_count) return -1;
        } else if (r->pos < r->len && r->data[r->pos] == EXACT_NONE) {
            r->pos++;
        } else return -1;
        size_t meta_start = r->pos;
        if (!exact_val_r_skip(r)) return -1;
        size_t meta_end = r->pos;
        if (!exact_val_r_str(r, &code) || !exact_val_r_str(r, &msg)) return -1;
        exact_svc_op_ *hit = exact_svc_take_op_(rt, (uint8_t)kind, (uint64_t)reqf);
        if (hit) {
            exact_call *c = hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
            exact_svc_reply rep;
            memset(&rep, 0, sizeof(rep));
            rep.ok = ok; rep.has_data = has_data;
            rep.meta.data = r->data + meta_start;
            rep.meta.length = meta_end - meta_start;
            rep.code = code; rep.message = msg;
            rep.grant = hit->grant;
            if (has_data) {
                const exact_view *v = &events->views[(size_t)placef];
                rep.data.length = v->bytes.length;
                if (v->bytes.length > 0) {
#ifdef __wasm__
                    uint8_t *copy = (uint8_t *)exact_arena_alloc(rt, v->bytes.length);
                    if (!exact_view_read(v, 0, v->bytes.length, copy)) { free(hit); return -1; }
                    rep.data.data = copy;
#else
                    rep.data.data = v->bytes.data;
#endif
                }
            }
            exact_svc_deliver_(rt, hit, c, &rep);
            free(hit);
            return 1;
        }
        return 2;
    }
    if (kind == EXACT_FILE_CHANGED && fields == 4u) {
        double widf = 0.0, ckf = 0.0;
        exact_str path = { NULL, 0u };
        if (!exact_val_r_f64(r, &widf) || !exact_val_r_f64(r, &ckf)
            || !exact_val_r_str(r, &path)) return -1;
        if (rt->svc && rt->svc->file_watch_cb) {
            rt->svc->file_watch_cb(rt, (uint64_t)widf, (int)ckf, path, rt->svc->file_watch_ud);
            return 1;
        }
        return 2;
    }
    if (kind == EXACT_BG_RESULT && fields == 6u) {
        double reqf = 0.0;
        bool ok = false;
        exact_str code = { NULL, 0 }, msg = { NULL, 0 };
        if (!exact_val_r_f64(r, &reqf) || !exact_val_r_bool(r, &ok)) return -1;
        size_t val_start = r->pos;
        if (!exact_val_r_skip(r)) return -1;
        size_t val_end = r->pos;
        if (!exact_val_r_str(r, &code) || !exact_val_r_str(r, &msg)) return -1;
        exact_svc_op_ *hit = exact_svc_take_op_(rt, EXACT_BG_RESULT, (uint64_t)reqf);
        if (hit) {
            exact_call *c = hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
            if (hit->call_id == EXACT_SESSION || c != NULL) {
                exact_svc_reply rep;
                memset(&rep, 0, sizeof(rep));
                rep.ok = ok;
                rep.meta.data = r->data + val_start;
                rep.meta.length = val_end - val_start;
                rep.code = code; rep.message = msg;
                if (hit->on_reply) hit->on_reply(c, &rep, hit->userdata);
            } else if (hit->on_drop) hit->on_drop(hit->userdata);
            free(hit);
            return 1;
        }
        return 2;
    }
    if (kind == EXACT_PACKAGE_RESULT && fields == 7u) {
        double reqf = 0.0;
        bool ok = false;
        uint32_t vcount = 0;
        exact_str code = { NULL, 0 }, msg = { NULL, 0 };
        if (!exact_val_r_f64(r, &reqf) || !exact_val_r_bool(r, &ok)) return -1;
        size_t val_start = r->pos;
        if (!exact_val_r_skip(r)) return -1;
        size_t val_end = r->pos;
        if (!exact_val_r_list(r, &vcount)) return -1;
        exact_bytes *vlist = vcount
            ? (exact_bytes *)exact_arena_alloc(rt, vcount * sizeof(exact_bytes)) : NULL;
        for (uint32_t k = 0; k < vcount; k++) {
            double pf = 0.0;
            if (!exact_val_r_f64(r, &pf) || (size_t)pf >= events->view_count) return -1;
            const exact_view *v = &events->views[(size_t)pf];
            vlist[k].length = v->bytes.length;
            vlist[k].data = NULL;
            if (v->bytes.length > 0) {
#ifdef __wasm__
                uint8_t *copy = (uint8_t *)exact_arena_alloc(rt, v->bytes.length);
                if (!exact_view_read(v, 0, v->bytes.length, copy)) return -1;
                vlist[k].data = copy;
#else
                vlist[k].data = v->bytes.data;
#endif
            }
        }
        if (!exact_val_r_str(r, &code) || !exact_val_r_str(r, &msg)) return -1;
        exact_svc_op_ *hit = exact_svc_take_op_(rt, EXACT_PACKAGE_RESULT, (uint64_t)reqf);
        if (hit) {
            exact_call *c = hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
            if (hit->call_id == EXACT_SESSION || c != NULL) {
                exact_pkg_reply rep;
                memset(&rep, 0, sizeof(rep));
                rep.ok = ok;
                rep.value.data = r->data + val_start;
                rep.value.length = val_end - val_start;
                rep.views = vlist; rep.view_count = vcount;
                rep.code = code; rep.message = msg;
                if (hit->on_pkg_reply) hit->on_pkg_reply(c, &rep, hit->userdata);
            } else if (hit->on_drop) hit->on_drop(hit->userdata);
            free(hit);
        }
        return 1;
    }
    if (kind == EXACT_PACKAGE_EVENT && fields == 7u) {
        double subf = 0.0, evkf = 0.0;
        uint32_t vcount = 0;
        exact_str code = { NULL, 0 }, msg = { NULL, 0 };
        if (!exact_val_r_f64(r, &subf) || !exact_val_r_f64(r, &evkf)) return -1;
        size_t val_start = r->pos;
        if (!exact_val_r_skip(r)) return -1;
        size_t val_end = r->pos;
        if (!exact_val_r_list(r, &vcount)) return -1;
        exact_bytes *vlist = vcount
            ? (exact_bytes *)exact_arena_alloc(rt, vcount * sizeof(exact_bytes)) : NULL;
        for (uint32_t k = 0; k < vcount; k++) {
            double pf = 0.0;
            if (!exact_val_r_f64(r, &pf) || (size_t)pf >= events->view_count) return -1;
            const exact_view *v = &events->views[(size_t)pf];
            vlist[k].length = v->bytes.length;
            vlist[k].data = NULL;
            if (v->bytes.length > 0) {
#ifdef __wasm__
                uint8_t *copy = (uint8_t *)exact_arena_alloc(rt, v->bytes.length);
                if (!exact_view_read(v, 0, v->bytes.length, copy)) return -1;
                vlist[k].data = copy;
#else
                vlist[k].data = v->bytes.data;
#endif
            }
        }
        if (!exact_val_r_str(r, &code) || !exact_val_r_str(r, &msg)) return -1;
        uint64_t sub_id = (uint64_t)subf;
        int ev_kind = (int)evkf;
        exact_pkg_sub_ *hit = NULL;
        if (rt->svc) {
            for (exact_pkg_sub_ **p = &rt->svc->pkg_subs; *p; p = &(*p)->next) {
                if ((*p)->sub_id == sub_id) {
                    hit = *p;
                    if (ev_kind != EXACT_PKG_EVENT_ITEM) *p = hit->next;
                    break;
                }
            }
        }
        if (hit) {
            exact_call *c = hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
            if (hit->call_id == EXACT_SESSION || c != NULL) {
                exact_pkg_reply rep;
                memset(&rep, 0, sizeof(rep));
                rep.ok = (ev_kind != EXACT_PKG_EVENT_ERROR);
                rep.value.data = r->data + val_start;
                rep.value.length = val_end - val_start;
                rep.views = vlist; rep.view_count = vcount;
                rep.code = code; rep.message = msg;
                if (hit->on_event) hit->on_event(c, ev_kind, &rep, hit->userdata);
            } else if (ev_kind != EXACT_PKG_EVENT_ITEM && hit->on_drop) {
                hit->on_drop(hit->userdata);
            }
            if (ev_kind != EXACT_PKG_EVENT_ITEM) free(hit);
        }
        return 1;
    }
    if (kind == EXACT_PLATFORM_MAIN_RESULT && fields == 5u) {
        double reqf = 0.0;
        bool ok = false;
        exact_str code = { NULL, 0 }, msg = { NULL, 0 };
        if (!exact_val_r_f64(r, &reqf) || !exact_val_r_bool(r, &ok)
            || !exact_val_r_str(r, &code) || !exact_val_r_str(r, &msg)) return -1;
        exact_svc_op_ *hit = exact_svc_take_op_(rt, EXACT_PLATFORM_MAIN_RESULT, (uint64_t)reqf);
        if (hit) {
            exact_call *c = hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
            if (hit->call_id == EXACT_SESSION || c != NULL) {
                exact_svc_reply rep;
                memset(&rep, 0, sizeof(rep));
                rep.ok = ok; rep.code = code; rep.message = msg;
                if (hit->on_reply) hit->on_reply(c, &rep, hit->userdata);
            } else if (hit->on_drop) hit->on_drop(hit->userdata);
            free(hit);
        }
        return 1;
    }
    if (kind == EXACT_STREAM_DEMAND && fields == 3u) {
        double callf = 0.0, credf = 0.0;
        if (!exact_val_r_f64(r, &callf) || !exact_val_r_f64(r, &credf)) return -1;
        uint64_t cid = (uint64_t)callf;
        uint32_t credits = (uint32_t)credf;
        if (rt->svc) {
            for (exact_stream_cb_ *s = rt->svc->streams; s; s = s->next) {
                if (s->call_id == cid) {
                    exact_call *c = exact_call_find_(rt, cid);
                    if (c && s->on_demand) s->on_demand(c, credits, s->userdata);
                    break;
                }
            }
        }
        return 1;
    }
    return 0;
}

#endif /* EXACT_SERVICES_INTERNAL_H */
