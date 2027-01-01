/* Shared C++20 intrusive waiter list, FIFO queue, and single-shot service awaitable
 * (LLP 1279 step 6d). Included automatically by `exact_app.hpp`. */
#ifndef EXACT_WAIT_HPP
#define EXACT_WAIT_HPP

namespace exact {

namespace detail {

inline exact_call *resolve_call(
    exact_runtime *rt, uint64_t call_id, exact_call *session_scratch
) noexcept {
    if (call_id != EXACT_SESSION) {
        if (exact_call *c = exact_call_find_(rt, call_id)) return c;
    }
    session_scratch->id = EXACT_SESSION;
    session_scratch->rt = rt;
    session_scratch->answered = false;
    session_scratch->drops = nullptr;
    session_scratch->next = nullptr;
    return session_scratch;
}

template <class T> struct Queue {
    std::vector<std::optional<T>> items;
    size_t head = 0;

    bool empty() const noexcept { return head >= items.size(); }
    void push(T v) { items.emplace_back(std::move(v)); }
    T pop() {
        T out = std::move(*items[head]);
        items[head].reset();
        head++;
        if (head == items.size()) {
            items.clear();
            head = 0;
        }
        return out;
    }
};

struct WaitList;

/* Intrusive waiter node owned inside an awaitable frame. Destroying the frame (e.g. call drop or
 * `exact::timeout`) unlinks the node in O(1) so a later event can never resume freed memory. */
struct WaitNode {
    WaitList *list = nullptr;
    WaitNode *prev = nullptr;
    WaitNode *next = nullptr;
    std::coroutine_handle<> coro{};
    PromiseBase *parent = nullptr;
    uint64_t tag = 0;
    void *payload = nullptr;
    bool unwrap_error = true;
    std::optional<Error> error;

    WaitNode() noexcept = default;
    WaitNode(const WaitNode &) = delete;
    WaitNode &operator=(const WaitNode &) = delete;
    WaitNode(WaitNode &&o) noexcept;
    WaitNode &operator=(WaitNode &&o) noexcept;
    ~WaitNode() noexcept { unlink(); }

    void unlink() noexcept;
};

struct WaitList {
    WaitNode *head = nullptr;
    WaitNode *tail = nullptr;

    WaitList() noexcept = default;
    WaitList(const WaitList &) = delete;
    WaitList &operator=(const WaitList &) = delete;
    ~WaitList() noexcept {
        while (head) head->unlink();
    }

    bool empty() const noexcept { return head == nullptr; }

    void push(
        WaitNode *n, std::coroutine_handle<> h, PromiseBase *p,
        uint64_t tag = 0, bool unwrap_error = true, void *payload = nullptr
    ) noexcept {
        n->unlink();
        n->list = this;
        n->coro = h;
        n->parent = p;
        n->tag = tag;
        n->payload = payload;
        n->unwrap_error = unwrap_error;
        n->error.reset();
        n->prev = tail;
        n->next = nullptr;
        if (tail) tail->next = n;
        else head = n;
        tail = n;
    }

    WaitNode *pop_front() noexcept {
        WaitNode *n = head;
        if (!n) return nullptr;
        n->unlink();
        return n;
    }

    WaitNode *pop_tag(uint64_t tag) noexcept {
        for (WaitNode *n = head; n; n = n->next) {
            if (n->tag == tag) {
                n->unlink();
                return n;
            }
        }
        return nullptr;
    }

    /* The waiter's frame is about to be destroyed with its call or the library. */
    static bool ending(const WaitNode *n) noexcept {
        const PromiseBase *p = n->parent;
        return p && p->rt
            && (p->rt->closing || (p->rt->dropping && p->rt->dropping_call == p->call_id));
    }

    static void resume_ok(WaitNode *n) {
        if (!n || ending(n)) return;
        auto h = n->coro;
        n->coro = nullptr;
        n->parent = nullptr;
        if (h) h.resume();
    }

    static void resume_err(WaitNode *n, const Error &err) {
        if (!n || ending(n)) return;
        auto h = n->coro;
        auto *p = n->parent;
        bool unwrap = n->unwrap_error;
        n->coro = nullptr;
        n->parent = nullptr;
        if (unwrap && p) {
            p->error = err;
            auto next = p->complete_or_propagate();
            if (next && next != std::noop_coroutine()) next.resume();
            return;
        }
        n->error = err;
        if (h) h.resume();
    }

    bool wake_one() {
        WaitNode *n = pop_front();
        if (!n) return false;
        resume_ok(n);
        return true;
    }

    bool wake_tag(uint64_t tag) {
        WaitNode *n = pop_tag(tag);
        if (!n) return false;
        resume_ok(n);
        return true;
    }

    bool fail_tag(uint64_t tag, const Error &err) {
        WaitNode *n = pop_tag(tag);
        if (!n) return false;
        resume_err(n, err);
        return true;
    }

    void detach_into(WaitList &dst) noexcept {
        dst.head = head;
        dst.tail = tail;
        head = nullptr;
        tail = nullptr;
        for (WaitNode *n = dst.head; n; n = n->next) n->list = &dst;
    }

    void wake_all() {
        WaitList batch;
        detach_into(batch);
        while (WaitNode *n = batch.pop_front()) {
            resume_ok(n);
        }
    }

    void fail_all(const Error &err) {
        WaitList batch;
        detach_into(batch);
        while (WaitNode *n = batch.pop_front()) {
            resume_err(n, err);
        }
    }
};

inline void WaitNode::unlink() noexcept {
    if (!list) return;
    if (prev) prev->next = next;
    else if (list->head == this) list->head = next;
    if (next) next->prev = prev;
    else if (list->tail == this) list->tail = prev;
    list = nullptr;
    prev = nullptr;
    next = nullptr;
}

inline WaitNode::WaitNode(WaitNode &&o) noexcept
    : list(o.list), prev(o.prev), next(o.next), coro(o.coro), parent(o.parent),
      tag(o.tag), payload(o.payload), unwrap_error(o.unwrap_error), error(std::move(o.error)) {
    if (list) {
        if (prev) prev->next = this;
        else if (list->head == &o) list->head = this;
        if (next) next->prev = this;
        else if (list->tail == &o) list->tail = this;
        o.list = nullptr;
        o.prev = nullptr;
        o.next = nullptr;
    }
    o.coro = nullptr;
    o.parent = nullptr;
}

inline WaitNode &WaitNode::operator=(WaitNode &&o) noexcept {
    if (this == &o) return *this;
    unlink();
    list = o.list;
    prev = o.prev;
    next = o.next;
    coro = o.coro;
    parent = o.parent;
    tag = o.tag;
    payload = o.payload;
    unwrap_error = o.unwrap_error;
    error = std::move(o.error);
    if (list) {
        if (prev) prev->next = this;
        else if (list->head == &o) list->head = this;
        if (next) next->prev = this;
        else if (list->tail == &o) list->tail = this;
        o.list = nullptr;
        o.prev = nullptr;
        o.next = nullptr;
    }
    o.coro = nullptr;
    o.parent = nullptr;
    return *this;
}

struct SvcReply {
    bool has_data = false;
    std::vector<uint8_t> data;
    std::vector<uint8_t> meta;
    uint64_t task_id = 0;
    std::optional<double> remaining_ms;
};

struct SvcSlot {
    int refs = 2;
    bool active = true;
    bool unwrap_error = true;
    PromiseBase *parent = nullptr;
    std::coroutine_handle<> caller{};
    std::optional<Result<SvcReply>> *outcome = nullptr;
    exact_runtime *rt = nullptr;
    void release() noexcept { if (--refs == 0) delete this; }
};

inline void svc_on_reply_(exact_call *, const exact_svc_reply *r, void *ud) {
    auto *slot = static_cast<SvcSlot *>(ud);
    if (!slot->active) {
        exact_svc_give_back_(slot->rt, r);
        slot->release();
        return;
    }
    slot->active = false;
    PromiseBase *parent = slot->parent;
    auto caller = slot->caller;
    bool unwrap = slot->unwrap_error;
    auto *out = slot->outcome;
    slot->release();
    if (!r->ok) {
        Error err = Error::code(from_exact_str(r->code), from_exact_str(r->message));
        if (unwrap) {
            parent->error = std::move(err);
            auto next = parent->complete_or_propagate();
            if (next && next != std::noop_coroutine()) next.resume();
            return;
        }
        *out = Result<SvcReply>::err(std::move(err));
        caller.resume();
        return;
    }
    SvcReply rep;
    rep.has_data = r->has_data;
    if (r->has_data && r->data.length > 0 && r->data.data) {
        rep.data = std::vector<uint8_t>(r->data.data, r->data.data + r->data.length);
    }
    if (r->meta.length > 0 && r->meta.data) {
        rep.meta = std::vector<uint8_t>(r->meta.data, r->meta.data + r->meta.length);
    }
    rep.task_id = r->task_id;
    if (r->has_remaining_ms) rep.remaining_ms = r->remaining_ms;
    *out = Result<SvcReply>::ok(std::move(rep));
    caller.resume();
}

inline void svc_on_drop_(void *ud) {
    auto *slot = static_cast<SvcSlot *>(ud);
    slot->active = false;
    slot->release();
}

template <class StartFn> struct SvcAwaitable {
    StartFn start;
    bool unwrap_error = true;
    SvcSlot *slot = nullptr;
    std::optional<Result<SvcReply>> outcome;

    SvcAwaitable(StartFn s, bool unwrap = true) : start(std::move(s)), unwrap_error(unwrap) {}
    SvcAwaitable(const SvcAwaitable &) = delete;
    SvcAwaitable(SvcAwaitable &&o) noexcept
        : start(std::move(o.start)), unwrap_error(o.unwrap_error),
          slot(std::exchange(o.slot, nullptr)), outcome(std::move(o.outcome)) {
        if (slot) slot->outcome = &outcome;
    }
    ~SvcAwaitable() noexcept {
        if (slot) {
            slot->active = false;
            slot->release();
            slot = nullptr;
        }
    }
    bool await_ready() const noexcept { return false; }
    std::coroutine_handle<> await_suspend(std::coroutine_handle<> h, PromiseBase *p) {
        slot = new SvcSlot{ 2, true, unwrap_error, p, h, &outcome, p->rt };
        exact_call scratch{};
        exact_call *call = resolve_call(p->rt, p->call_id, &scratch);
        start(call, &svc_on_reply_, &svc_on_drop_, slot);
        return std::noop_coroutine();
    }
    SvcReply await_resume() {
        if (slot) {
            slot->active = false;
            slot->release();
            slot = nullptr;
        }
        return outcome->take_value();
    }
};

template <class StartFn> SvcAwaitable<StartFn> make_svc_await(StartFn fn) {
    return SvcAwaitable<StartFn>(std::move(fn), true);
}

inline exact_bytes as_exact_bytes(const std::vector<uint8_t> &v) noexcept {
    return exact_bytes{ v.empty() ? nullptr : v.data(), v.size() };
}

} /* namespace detail */

} /* namespace exact */

#endif /* EXACT_WAIT_HPP */
