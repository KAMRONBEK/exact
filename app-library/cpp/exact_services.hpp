/* C++20 host services (timers, clock, random, app life, secrets, files, background) over the
 * single C `exact_services.h` interface (LLP 1279 step 5 / step 6d).
 * Included automatically by `exact_app.hpp`. */
#ifndef EXACT_SERVICES_HPP
#define EXACT_SERVICES_HPP

namespace exact {

/* --- Clock, random, sleep, and timeout --- */
inline uint64_t now_ms() noexcept {
    exact_runtime *rt = detail::active_rt_slot();
    return rt ? exact_now_ms(rt) : 0u;
}

inline uint64_t mono_ns() noexcept {
    exact_runtime *rt = detail::active_rt_slot();
    return rt ? exact_mono_ns(rt) : 0u;
}

struct Instant {
    uint64_t ns = 0;

    static Instant now() noexcept { return Instant{ mono_ns() }; }
    uint64_t elapsed_ns() const noexcept {
        uint64_t cur = mono_ns();
        return cur >= ns ? (cur - ns) : 0u;
    }
    uint64_t elapsed_ms() const noexcept { return elapsed_ns() / 1000000u; }
};

inline std::vector<uint8_t> random_bytes(size_t n) {
    std::vector<uint8_t> out(n);
    if (exact_runtime *rt = detail::active_rt_slot()) {
        if (n > 0) exact_random_bytes(rt, out.data(), n);
    }
    return out;
}

struct SleepAwaitable {
    struct Slot {
        int refs = 2;
        bool active = true;
        exact_runtime *rt = nullptr;
        uint64_t tid = 0;
        std::coroutine_handle<> caller{};
        void release() noexcept { if (--refs == 0) delete this; }
    };
    uint64_t ms = 0;
    Slot *slot = nullptr;

    explicit SleepAwaitable(uint64_t delay_ms) noexcept : ms(delay_ms) {}
    SleepAwaitable(const SleepAwaitable &) = delete;
    SleepAwaitable(SleepAwaitable &&o) noexcept
        : ms(o.ms), slot(std::exchange(o.slot, nullptr)) {}
    ~SleepAwaitable() noexcept {
        if (slot) {
            Slot *s = std::exchange(slot, nullptr);
            if (s->active) {
                s->active = false;
                exact_timer_clear(s->rt, s->tid);
            }
            s->release();
        }
    }
    bool await_ready() const noexcept { return false; }
    std::coroutine_handle<> await_suspend(std::coroutine_handle<> h, detail::PromiseBase *p) {
        slot = new Slot{ 2, true, p->rt, 0u, h };
        slot->tid = exact_timer_set_rt(p->rt, p->call_id, ms, &on_fire, &on_drop, slot);
        return std::noop_coroutine();
    }
    void await_resume() noexcept {
        if (slot) {
            slot->active = false;
            slot->release();
            slot = nullptr;
        }
    }

    static void on_fire(exact_call *, uint64_t, void *ud) {
        auto *s = static_cast<Slot *>(ud);
        if (!s->active) { s->release(); return; }
        s->active = false;
        auto h = s->caller;
        s->release();
        h.resume();
    }
    static void on_drop(void *ud) {
        auto *s = static_cast<Slot *>(ud);
        s->active = false;
        s->release();
    }
};

inline SleepAwaitable sleep(uint64_t ms) noexcept { return SleepAwaitable(ms); }
inline SleepAwaitable sleep_ms(uint64_t ms) noexcept { return SleepAwaitable(ms); }

template <class T> struct TimeoutAwaitable {
    struct TimerSlot {
        TimeoutAwaitable *owner = nullptr;
    };
    struct PendingNode : detail::PendingTimeoutNode {
        TimeoutAwaitable *owner = nullptr;
    };
    uint64_t ms = 0;
    Task<T> task;
    detail::PromiseBase *parent = nullptr;
    std::coroutine_handle<> caller{};
    exact_runtime *rt = nullptr;
    uint64_t tid = 0;
    TimerSlot *tslot = nullptr;
    PendingNode pending{};
    bool settled = false;
    bool timed_out = false;
    bool launching = false;

    TimeoutAwaitable(uint64_t delay_ms, Task<T> t) noexcept : ms(delay_ms), task(std::move(t)) {
        pending.owner = this;
        pending.fire = &on_deferred_timeout;
    }
    TimeoutAwaitable(const TimeoutAwaitable &) = delete;
    TimeoutAwaitable(TimeoutAwaitable &&o) noexcept
        : ms(o.ms), task(std::move(o.task)), parent(o.parent), caller(o.caller), rt(o.rt),
          tid(o.tid), tslot(std::exchange(o.tslot, nullptr)), settled(o.settled),
          timed_out(o.timed_out), launching(o.launching) {
        if (tslot) tslot->owner = this;
        pending.owner = this;
        pending.fire = &on_deferred_timeout;
        if (o.pending.linked) {
            if (auto *cs = detail::cpp_state(rt)) {
                cs->unlink_timeout(&o.pending);
                cs->link_timeout(&pending);
            }
        }
    }
    ~TimeoutAwaitable() noexcept {
        if (pending.linked) {
            if (auto *cs = detail::cpp_state(rt)) cs->unlink_timeout(&pending);
        }
        if (tslot) {
            tslot->owner = nullptr;
            uint64_t id = tid;
            exact_runtime *r = rt;
            tslot = nullptr;
            if (r && id) exact_timer_clear(r, id);
        }
    }
    bool await_ready() const noexcept { return false; }
    std::coroutine_handle<> await_suspend(std::coroutine_handle<> h, detail::PromiseBase *p) {
        parent = p;
        caller = h;
        rt = p->rt;
        pending.owner = this;
        launching = true;
        auto &pr = task.raw_handle().promise();
        pr.rt = p->rt;
        pr.call_id = p->call_id;
        pr.on_done = &on_task_done;
        pr.done_ctx = this;
        task.raw_handle().resume();
        launching = false;
        if (settled) return caller;
        tslot = new TimerSlot{ this };
        tid = exact_timer_set_rt(p->rt, p->call_id, ms, &on_timer_fire, &on_timer_drop, tslot);
        return std::noop_coroutine();
    }
    Result<T> await_resume() {
        if (timed_out) return Error::code("E_TIMEOUT", "timed out");
        auto &pr = task.raw_handle().promise();
        if (pr.fatal) {
            parent->mark_fatal();
            return Error::code("E_PANIC", "uncaught C++ exception");
        }
        if (pr.error) return std::move(*pr.error);
        if constexpr (std::is_void_v<T>) return Result<void>::ok();
        else return Result<T>::ok(std::move(*pr.value));
    }
    static std::coroutine_handle<> on_task_done(void *ud) {
        auto *self = static_cast<TimeoutAwaitable *>(ud);
        if (self->settled) return std::noop_coroutine();
        self->settled = true;
        if (self->pending.linked) {
            if (auto *cs = detail::cpp_state(self->rt)) cs->unlink_timeout(&self->pending);
        }
        if (self->tslot) {
            self->tslot->owner = nullptr;
            uint64_t id = self->tid;
            exact_runtime *r = self->rt;
            self->tslot = nullptr;
            if (r && id) exact_timer_clear(r, id);
        }
        return self->launching ? std::noop_coroutine() : self->caller;
    }
    static void on_timer_fire(exact_call *, uint64_t, void *ud) {
        auto *ts = static_cast<TimerSlot *>(ud);
        auto *self = ts->owner;
        delete ts;
        if (!self || self->settled) return;
        self->tslot = nullptr;
        self->tid = 0;
        /* Defer firing until all events in this turn batch have been delivered so a value arriving
         * in the same turn as the time limit always wins. */
        if (auto *cs = detail::cpp_state(self->rt)) {
            self->pending.owner = self;
            cs->link_timeout(&self->pending);
        } else {
            on_deferred_timeout(&self->pending);
        }
    }
    static void on_deferred_timeout(detail::PendingTimeoutNode *node) {
        auto *self = static_cast<PendingNode *>(node)->owner;
        if (!self || self->settled) return;
        self->settled = true;
        self->timed_out = true;
        if (auto h = self->task.release_handle()) h.destroy();
        self->caller.resume();
    }
    static void on_timer_drop(void *ud) {
        auto *ts = static_cast<TimerSlot *>(ud);
        if (ts->owner) ts->owner->tslot = nullptr;
        delete ts;
    }
};

template <class T> TimeoutAwaitable<T> timeout(uint64_t ms, Task<T> task) noexcept {
    return TimeoutAwaitable<T>(ms, std::move(task));
}
template <class T> TimeoutAwaitable<T> timeout_ms(uint64_t ms, Task<T> task) noexcept {
    return TimeoutAwaitable<T>(ms, std::move(task));
}

/* --- App life (`exact::life::*`) --- */
namespace life {

enum class State : int {
    Foreground = EXACT_LIFE_FOREGROUND,
    Background = EXACT_LIFE_BACKGROUND,
};

inline State state() noexcept {
    exact_runtime *rt = detail::active_rt_slot();
    return (rt && exact_life_state(rt) == EXACT_LIFE_BACKGROUND)
        ? State::Background : State::Foreground;
}

class BackgroundTask {
    exact_runtime *rt_ = nullptr;
    uint64_t id_ = 0;
    std::optional<uint64_t> remaining_ms_;
public:
    BackgroundTask() noexcept = default;
    BackgroundTask(exact_runtime *rt, uint64_t id, std::optional<double> rem) noexcept
        : rt_(rt), id_(id) {
        if (rem && *rem >= 0.0) remaining_ms_ = static_cast<uint64_t>(*rem);
    }
    BackgroundTask(const BackgroundTask &) = delete;
    BackgroundTask &operator=(const BackgroundTask &) = delete;
    BackgroundTask(BackgroundTask &&o) noexcept
        : rt_(std::exchange(o.rt_, nullptr)), id_(std::exchange(o.id_, 0u)),
          remaining_ms_(o.remaining_ms_) {}
    BackgroundTask &operator=(BackgroundTask &&o) noexcept {
        if (this != &o) {
            end();
            rt_ = std::exchange(o.rt_, nullptr);
            id_ = std::exchange(o.id_, 0u);
            remaining_ms_ = o.remaining_ms_;
        }
        return *this;
    }
    ~BackgroundTask() noexcept { end(); }

    uint64_t id() const noexcept { return id_; }
    std::optional<uint64_t> remaining_ms() const noexcept { return remaining_ms_; }
    void end() noexcept {
        if (rt_ && id_ != 0) {
            exact_life_end_task(rt_, id_);
            id_ = 0;
            rt_ = nullptr;
        }
    }
};

enum class EventKind : int {
    Foreground = EXACT_LIFE_FOREGROUND,
    Background = EXACT_LIFE_BACKGROUND,
    MemoryWarning = EXACT_LIFE_MEMORY_WARNING,
    TaskExpiring = EXACT_LIFE_TASK_EXPIRING,
};

struct Event {
    EventKind kind = EventKind::Foreground;
    uint64_t task_id = 0;
};

namespace detail_life {

struct LifeSub;

struct LifeHub {
    exact_runtime *rt = nullptr;
    size_t refs = 1;
    bool closed = false;
    LifeSub *subs = nullptr;

    void retain() noexcept { refs++; }
    void release() noexcept { if (--refs == 0) delete this; }
    static void on_event(exact_runtime *, int kind, uint64_t task_id, void *ud);
    static void on_drop(void *ud);
};

struct LifeSub {
    LifeHub *hub = nullptr;
    LifeSub *prev = nullptr;
    LifeSub *next = nullptr;
    bool ended = false;
    exact::detail::Queue<Event> queue;
    exact::detail::WaitList waiters;

    void unlink() noexcept {
        if (!hub) return;
        if (prev) prev->next = next;
        else if (hub->subs == this) hub->subs = next;
        if (next) next->prev = prev;
        prev = nullptr;
        next = nullptr;
        auto *h = std::exchange(hub, nullptr);
        h->release();
    }
};

inline void LifeHub::on_event(exact_runtime *, int kind, uint64_t task_id, void *ud) {
    auto *hub = static_cast<LifeHub *>(ud);
    Event ev{ static_cast<EventKind>(kind), task_id };
    std::vector<LifeSub *> targets;
    for (LifeSub *s = hub->subs; s; s = s->next) targets.push_back(s);
    hub->retain();
    for (LifeSub *s : targets) {
        /* Confirm subscriber is still linked before touching it. */
        bool alive = false;
        for (LifeSub *c = hub->subs; c; c = c->next) {
            if (c == s) { alive = true; break; }
        }
        if (!alive) continue;
        s->queue.push(ev);
        s->waiters.wake_one();
    }
    hub->release();
}

inline void LifeHub::on_drop(void *ud) {
    auto *hub = static_cast<LifeHub *>(ud);
    if (auto *cs = exact::detail::cpp_state(hub->rt)) {
        if (cs->life_hub == hub) cs->life_hub = nullptr;
    }
    hub->closed = true;
    hub->retain();
    while (hub->subs) {
        LifeSub *s = hub->subs;
        s->ended = true;
        s->unlink();
        s->waiters.wake_all();
    }
    hub->release();
    hub->release();
}

inline LifeHub *ensure_hub(exact_runtime *rt) {
    auto *cs = exact::detail::cpp_state(rt);
    if (!rt || !cs) return nullptr;
    if (cs->life_hub) return static_cast<LifeHub *>(cs->life_hub);
    auto *hub = new LifeHub();
    hub->rt = rt;
    hub->refs = 1;
    cs->life_hub = hub;
    exact_life_on_event_with_drop(rt, &LifeHub::on_event, &LifeHub::on_drop, hub);
    return hub;
}

} /* namespace detail_life */

class LifeEvents {
    detail_life::LifeSub *sub_ = nullptr;
public:
    LifeEvents() noexcept = default;
    explicit LifeEvents(detail_life::LifeSub *sub) noexcept : sub_(sub) {}
    LifeEvents(const LifeEvents &) = delete;
    LifeEvents &operator=(const LifeEvents &) = delete;
    LifeEvents(LifeEvents &&o) noexcept : sub_(std::exchange(o.sub_, nullptr)) {}
    LifeEvents &operator=(LifeEvents &&o) noexcept {
        if (this != &o) { close(); sub_ = std::exchange(o.sub_, nullptr); }
        return *this;
    }
    ~LifeEvents() noexcept { close(); }

    void close() noexcept {
        if (!sub_) return;
        auto *s = std::exchange(sub_, nullptr);
        s->ended = true;
        s->unlink();
        s->waiters.wake_all();
        delete s;
    }

    struct NextAwaitable {
        detail_life::LifeSub *sub;
        exact::detail::WaitNode wait;

        explicit NextAwaitable(detail_life::LifeSub *s) noexcept : sub(s) {}
        bool await_ready() const noexcept { return !sub || !sub->queue.empty() || sub->ended; }
        std::coroutine_handle<> await_suspend(
            std::coroutine_handle<> h, exact::detail::PromiseBase *p
        ) {
            if (!sub || !sub->queue.empty() || sub->ended) return h;
            sub->waiters.push(&wait, h, p, 0u, false);
            return std::noop_coroutine();
        }
        std::optional<Event> await_resume() {
            if (!sub || sub->queue.empty()) return std::nullopt;
            return sub->queue.pop();
        }
    };

    NextAwaitable next() noexcept { return NextAwaitable(sub_); }
};

inline LifeEvents events() {
    auto *hub = detail_life::ensure_hub(detail::active_rt_slot());
    if (!hub) return LifeEvents();
    auto *sub = new detail_life::LifeSub();
    hub->retain();
    sub->hub = hub;
    sub->next = hub->subs;
    if (hub->subs) hub->subs->prev = sub;
    hub->subs = sub;
    return LifeEvents(sub);
}

inline Task<std::optional<Event>> next() {
    auto evs = events();
    co_return co_await evs.next();
}

inline Task<BackgroundTask> begin_background_task(std::string_view name) {
    std::string nm(name);
    auto rep = co_await detail::make_svc_await(
        [nm = std::move(nm)](exact_call *c, exact_svc_cb cb, exact_drop_cb dr, void *ud) {
            exact_life_begin_task(c, nm.c_str(), cb, dr, ud);
        });
    co_return BackgroundTask(detail::active_rt_slot(), rep.task_id, rep.remaining_ms);
}

} /* namespace life */

/* --- Secrets & hardware keys (`exact::secrets::*`) --- */
namespace secrets {

enum class Accessible : int {
    AfterFirstUnlockThisDeviceOnly = EXACT_SECRET_AFTER_FIRST_UNLOCK_THIS_DEVICE_ONLY,
    AfterFirstUnlock = EXACT_SECRET_AFTER_FIRST_UNLOCK,
    WhenUnlockedThisDeviceOnly = EXACT_SECRET_WHEN_UNLOCKED_THIS_DEVICE_ONLY,
    WhenUnlocked = EXACT_SECRET_WHEN_UNLOCKED,
    WhenPasscodeSetThisDeviceOnly = EXACT_SECRET_WHEN_PASSCODE_SET_THIS_DEVICE_ONLY,
};

enum class UnlockPolicy : int {
    None = EXACT_SECRET_UNLOCK_NONE,
    UserPresence = EXACT_SECRET_UNLOCK_USER_PRESENCE,
    BiometryAny = EXACT_SECRET_UNLOCK_BIOMETRY_ANY,
    BiometryCurrentSet = EXACT_SECRET_UNLOCK_BIOMETRY_CURRENT_SET,
    DevicePasscode = EXACT_SECRET_UNLOCK_DEVICE_PASSCODE,
};

struct Options {
    Accessible accessible_ = Accessible::AfterFirstUnlockThisDeviceOnly;
    UnlockPolicy unlock_ = UnlockPolicy::None;
    std::string prompt_;
    std::string access_group_;

    Options &accessible(Accessible a) & { accessible_ = a; return *this; }
    Options &&accessible(Accessible a) && { accessible_ = a; return std::move(*this); }
    Options &unlock(UnlockPolicy u) & { unlock_ = u; return *this; }
    Options &&unlock(UnlockPolicy u) && { unlock_ = u; return std::move(*this); }
    Options &prompt(std::string_view p) & { prompt_ = std::string(p); return *this; }
    Options &&prompt(std::string_view p) && { prompt_ = std::string(p); return std::move(*this); }
    Options &access_group(std::string_view g) & { access_group_ = std::string(g); return *this; }
    Options &&access_group(std::string_view g) && { access_group_ = std::string(g); return std::move(*this); }
};

namespace detail_sec {
inline Task<detail::SvcReply> send_op(
    int action, std::string key, std::optional<std::vector<uint8_t>> data, const Options *opts
) {
    std::vector<uint8_t> enc_opts;
    if (opts) {
        exact_buf b;
        exact_buf_init(&b);
        exact_secret_opts_write(
            &b, static_cast<int>(opts->accessible_), static_cast<int>(opts->unlock_),
            opts->prompt_.empty() ? nullptr : opts->prompt_.c_str(),
            opts->access_group_.empty() ? nullptr : opts->access_group_.c_str());
        if (b.len > 0) enc_opts = std::vector<uint8_t>(b.data, b.data + b.len);
        exact_buf_free(&b);
    }
    co_return co_await detail::make_svc_await(
        [action, key = std::move(key), data = std::move(data), enc_opts = std::move(enc_opts)](
            exact_call *c, exact_svc_cb cb, exact_drop_cb dr, void *ud
        ) {
            static const uint8_t empty_byte = 0;
            const uint8_t *dp = data ? (data->empty() ? &empty_byte : data->data()) : nullptr;
            size_t dl = data ? data->size() : 0u;
            exact_secret_send(
                c, action, key.c_str(), dp, dl,
                enc_opts.empty() ? nullptr : enc_opts.data(), enc_opts.size(), cb, dr, ud);
        });
}
} /* namespace detail_sec */

inline Task<std::optional<std::vector<uint8_t>>> read_with(std::string_view key, const Options &opts) {
    auto rep = co_await detail_sec::send_op(EXACT_SECRET_READ, std::string(key), std::nullopt, &opts);
    if (!exact_svc_meta_bool(detail::as_exact_bytes(rep.meta))) co_return std::nullopt;
    co_return std::move(rep.data);
}

inline Task<std::optional<std::vector<uint8_t>>> read(std::string_view key) {
    auto rep = co_await detail_sec::send_op(EXACT_SECRET_READ, std::string(key), std::nullopt, nullptr);
    if (!exact_svc_meta_bool(detail::as_exact_bytes(rep.meta))) co_return std::nullopt;
    co_return std::move(rep.data);
}

inline Task<std::optional<std::string>> read_string(std::string_view key) {
    auto got = co_await read(key);
    if (!got) co_return std::nullopt;
    co_return std::string(reinterpret_cast<const char *>(got->data()), got->size());
}

inline Task<void> write_with(
    std::string_view key, const std::vector<uint8_t> &value, const Options &opts
) {
    (void)co_await detail_sec::send_op(EXACT_SECRET_WRITE, std::string(key), value, &opts);
}

inline Task<void> write_with(std::string_view key, std::string_view value, const Options &opts) {
    std::vector<uint8_t> bytes(
        reinterpret_cast<const uint8_t *>(value.data()),
        reinterpret_cast<const uint8_t *>(value.data()) + value.size());
    (void)co_await detail_sec::send_op(
        EXACT_SECRET_WRITE, std::string(key), std::move(bytes), &opts);
}

inline Task<void> write(std::string_view key, const std::vector<uint8_t> &value) {
    (void)co_await detail_sec::send_op(EXACT_SECRET_WRITE, std::string(key), value, nullptr);
}

inline Task<void> write(std::string_view key, std::string_view value) {
    std::vector<uint8_t> bytes(
        reinterpret_cast<const uint8_t *>(value.data()),
        reinterpret_cast<const uint8_t *>(value.data()) + value.size());
    (void)co_await detail_sec::send_op(
        EXACT_SECRET_WRITE, std::string(key), std::move(bytes), nullptr);
}

inline Task<void> del_with(std::string_view key, const Options &opts) {
    (void)co_await detail_sec::send_op(EXACT_SECRET_DELETE, std::string(key), std::nullopt, &opts);
}

inline Task<void> del(std::string_view key) {
    (void)co_await detail_sec::send_op(EXACT_SECRET_DELETE, std::string(key), std::nullopt, nullptr);
}

namespace keys {

using KeyOptions = Options;

struct KeyHandle {
    std::vector<uint8_t> public_key;
};

inline Task<KeyHandle> make(std::string_view name, const KeyOptions &opts = {}) {
    auto rep = co_await detail_sec::send_op(EXACT_SECRET_KEY_MAKE, std::string(name), std::nullopt, &opts);
    co_return KeyHandle{ std::move(rep.data) };
}

inline Task<std::optional<std::vector<uint8_t>>> public_key(std::string_view name) {
    auto rep = co_await detail_sec::send_op(EXACT_SECRET_KEY_PUBLIC, std::string(name), std::nullopt, nullptr);
    if (exact_svc_meta_is_none(detail::as_exact_bytes(rep.meta))) co_return std::nullopt;
    co_return std::move(rep.data);
}

inline Task<std::vector<uint8_t>> sign(
    std::string_view name, const std::vector<uint8_t> &message, const KeyOptions &opts = {}
) {
    auto rep = co_await detail_sec::send_op(EXACT_SECRET_KEY_SIGN, std::string(name), message, &opts);
    co_return std::move(rep.data);
}

inline Task<std::vector<uint8_t>> sign(
    std::string_view name, std::string_view message, const KeyOptions &opts = {}
) {
    std::vector<uint8_t> bytes(
        reinterpret_cast<const uint8_t *>(message.data()),
        reinterpret_cast<const uint8_t *>(message.data()) + message.size());
    auto rep = co_await detail_sec::send_op(EXACT_SECRET_KEY_SIGN, std::string(name), std::move(bytes), &opts);
    co_return std::move(rep.data);
}

inline Task<std::vector<uint8_t>> decrypt(
    std::string_view name, const std::vector<uint8_t> &ciphertext, const KeyOptions &opts = {}
) {
    auto rep = co_await detail_sec::send_op(EXACT_SECRET_KEY_DECRYPT, std::string(name), ciphertext, &opts);
    co_return std::move(rep.data);
}

inline Task<std::vector<uint8_t>> agree(
    std::string_view name, const std::vector<uint8_t> &peer_pub, const KeyOptions &opts = {}
) {
    auto rep = co_await detail_sec::send_op(EXACT_SECRET_KEY_AGREE, std::string(name), peer_pub, &opts);
    co_return std::move(rep.data);
}

inline Task<void> del(std::string_view name, const KeyOptions &opts = {}) {
    (void)co_await detail_sec::send_op(EXACT_SECRET_KEY_DELETE, std::string(name), std::nullopt, &opts);
}

} /* namespace keys */

} /* namespace secrets */

/* --- Files (`exact::files::*`) --- */
namespace files {

struct Dirs {
    std::string data;
    std::string caches;
    std::string temp;
    std::optional<std::string> shared;
    std::optional<std::string> assets;
};

namespace detail_files {
inline Task<detail::SvcReply> send_op(
    int action, std::string arg, std::optional<std::vector<uint8_t>> data = std::nullopt,
    std::optional<std::vector<uint8_t>> extra = std::nullopt
) {
    co_return co_await detail::make_svc_await(
        [action, arg = std::move(arg), data = std::move(data), extra = std::move(extra)](
            exact_call *c, exact_svc_cb cb, exact_drop_cb dr, void *ud
        ) {
            static const uint8_t empty_byte = 0;
            const uint8_t *dp = data ? (data->empty() ? &empty_byte : data->data()) : nullptr;
            size_t dl = data ? data->size() : 0u;
            const uint8_t *ep = (extra && !extra->empty()) ? extra->data() : nullptr;
            size_t el = extra ? extra->size() : 0u;
            exact_file_send(c, action, arg.c_str(), dp, dl, ep, el, cb, dr, ud);
        });
}

inline void send_session_extra(exact_runtime *rt, int action, const uint8_t *extra, size_t len) {
    if (!rt) return;
    exact_call sc{};
    sc.rt = rt;
    sc.id = EXACT_SESSION;
    exact_file_send(&sc, action, "", nullptr, 0u, extra, len, nullptr, nullptr, nullptr);
}
} /* namespace detail_files */

struct PickOptions {
    bool directory = false;
    bool multiple = false;
    bool writable = false;
    std::vector<std::string> types;
};

struct Picked {
    std::string token;
    std::string name;
    bool is_dir = false;
    std::optional<std::string> path;
};

inline Task<std::vector<Picked>> pick(const PickOptions &opts = {}) {
    exact_buf extra;
    exact_buf_init(&extra);
    exact_val_w_list(&extra, 4u);
    exact_val_w_bool(&extra, opts.directory);
    exact_val_w_bool(&extra, opts.multiple);
    exact_val_w_list(&extra, static_cast<uint32_t>(opts.types.size()));
    for (const auto &t : opts.types) exact_val_w_str(&extra, detail::to_exact_str(t));
    exact_val_w_bool(&extra, opts.writable);
    std::vector<uint8_t> eb(extra.data, extra.data + extra.len);
    exact_buf_free(&extra);

    auto rep = co_await detail_files::send_op(EXACT_FILE_PICK, "", std::nullopt, std::move(eb));
    exact_val_r r{ rep.meta.data(), rep.meta.size(), 0u };
    uint32_t n = 0u;
    if (!exact_val_r_list(&r, &n)) co_return Error::code("E_PROTOCOL", "invalid pick reply");
    std::vector<Picked> out;
    out.reserve(n);
    for (uint32_t i = 0u; i < n; i++) {
        uint32_t fc = 0u;
        exact_str tok{}, name{};
        bool is_dir = false, has_path = false;
        if (!exact_val_r_list(&r, &fc) || fc != 4u
            || !exact_val_r_str(&r, &tok) || !exact_val_r_str(&r, &name)
            || !exact_val_r_bool(&r, &is_dir) || !exact_val_r_opt_tag(&r, &has_path)) {
            co_return Error::code("E_PROTOCOL", "invalid picked item");
        }
        Picked item;
        item.token = std::string(detail::from_exact_str(tok));
        item.name = std::string(detail::from_exact_str(name));
        item.is_dir = is_dir;
        if (has_path) {
            exact_str ps{};
            if (!exact_val_r_str(&r, &ps)) co_return Error::code("E_PROTOCOL", "invalid picked path");
            item.path = std::string(detail::from_exact_str(ps));
        }
        out.push_back(std::move(item));
    }
    co_return out;
}

class PickedHandle {
    exact_runtime *rt_ = nullptr;
    uint64_t lease_id_ = 0;
public:
    std::optional<std::string> path;
    std::optional<int32_t> fd;

    PickedHandle() noexcept = default;
    PickedHandle(
        exact_runtime *rt, uint64_t lease, std::optional<std::string> p, std::optional<int32_t> f
    ) noexcept : rt_(rt), lease_id_(lease), path(std::move(p)), fd(f) {}
    PickedHandle(const PickedHandle &) = delete;
    PickedHandle &operator=(const PickedHandle &) = delete;
    PickedHandle(PickedHandle &&o) noexcept
        : rt_(std::exchange(o.rt_, nullptr)), lease_id_(std::exchange(o.lease_id_, 0u)),
          path(std::move(o.path)), fd(o.fd) {}
    PickedHandle &operator=(PickedHandle &&o) noexcept {
        if (this != &o) {
            close();
            rt_ = std::exchange(o.rt_, nullptr);
            lease_id_ = std::exchange(o.lease_id_, 0u);
            path = std::move(o.path);
            fd = o.fd;
        }
        return *this;
    }
    ~PickedHandle() noexcept { close(); }

    uint64_t lease_id() const noexcept { return lease_id_; }
    void close() noexcept {
        if (!rt_ || lease_id_ == 0u) return;
        exact_runtime *rt = std::exchange(rt_, nullptr);
        uint64_t id = std::exchange(lease_id_, 0u);
        exact_buf extra;
        exact_buf_init(&extra);
        exact_val_w_f64(&extra, static_cast<double>(id));
        detail_files::send_session_extra(rt, EXACT_FILE_CLOSE_PICKED, extra.data, extra.len);
        exact_buf_free(&extra);
    }
};

inline Task<PickedHandle> open_picked(std::string_view token, bool writable = false) {
    exact_buf extra;
    exact_buf_init(&extra);
    exact_val_w_bool(&extra, writable);
    std::vector<uint8_t> eb(extra.data, extra.data + extra.len);
    exact_buf_free(&extra);

    auto rep = co_await detail_files::send_op(
        EXACT_FILE_OPEN_PICKED, std::string(token), std::nullopt, std::move(eb));
    exact_val_r r{ rep.meta.data(), rep.meta.size(), 0u };
    uint32_t fc = 0u;
    double lease_f = 0.0;
    bool has_path = false, has_fd = false;
    if (!exact_val_r_list(&r, &fc) || fc != 3u || !exact_val_r_f64(&r, &lease_f)
        || !exact_val_r_opt_tag(&r, &has_path)) {
        co_return Error::code("E_PROTOCOL", "invalid open_picked reply");
    }
    std::optional<std::string> path;
    if (has_path) {
        exact_str ps{};
        if (!exact_val_r_str(&r, &ps)) co_return Error::code("E_PROTOCOL", "invalid open_picked path");
        path = std::string(detail::from_exact_str(ps));
    }
    if (!exact_val_r_opt_tag(&r, &has_fd)) {
        co_return Error::code("E_PROTOCOL", "invalid open_picked fd tag");
    }
    std::optional<int32_t> fd;
    if (has_fd) {
        double fdf = 0.0;
        if (!exact_val_r_f64(&r, &fdf)) co_return Error::code("E_PROTOCOL", "invalid open_picked fd");
        fd = static_cast<int32_t>(fdf);
    }
    uint64_t lease = lease_f > 0.0 ? static_cast<uint64_t>(lease_f) : 0u;
    co_return PickedHandle(detail::active_rt_slot(), lease, std::move(path), fd);
}

enum class ChangeKind : int {
    Created = EXACT_FILE_CHANGE_CREATED,
    Modified = EXACT_FILE_CHANGE_MODIFIED,
    Removed = EXACT_FILE_CHANGE_REMOVED,
    Renamed = EXACT_FILE_CHANGE_RENAMED,
    Rescan = EXACT_FILE_CHANGE_RESCAN,
};

struct Change {
    uint64_t watch_id = 0;
    ChangeKind kind = ChangeKind::Modified;
    std::string path;
};

namespace detail_watch {

struct WatchSub;

struct WatchHub {
    exact_runtime *rt = nullptr;
    size_t refs = 1;
    bool closed = false;
    WatchSub *subs = nullptr;

    void retain() noexcept { refs++; }
    void release() noexcept { if (--refs == 0) delete this; }
    static void on_change(
        exact_runtime *, uint64_t watch_id, int change_kind, exact_str path, void *ud);
    static void on_drop(void *ud);
};

struct WatchSub {
    WatchHub *hub = nullptr;
    uint64_t watch_id = 0;
    WatchSub *prev = nullptr;
    WatchSub *next = nullptr;
    bool ended = false;
    exact::detail::Queue<Change> queue;
    exact::detail::WaitList waiters;

    void unlink() noexcept {
        if (!hub) return;
        if (prev) prev->next = next;
        else if (hub->subs == this) hub->subs = next;
        if (next) next->prev = prev;
        prev = nullptr;
        next = nullptr;
        auto *h = std::exchange(hub, nullptr);
        h->release();
    }
};

inline void WatchHub::on_change(
    exact_runtime *, uint64_t watch_id, int change_kind, exact_str path, void *ud
) {
    auto *hub = static_cast<WatchHub *>(ud);
    Change ch{
        watch_id,
        static_cast<ChangeKind>(change_kind),
        std::string(detail::from_exact_str(path)),
    };
    WatchSub *hit = nullptr;
    for (WatchSub *s = hub->subs; s; s = s->next) {
        if (s->watch_id == watch_id) { hit = s; break; }
    }
    if (!hit) return;
    hub->retain();
    hit->queue.push(std::move(ch));
    hit->waiters.wake_one();
    hub->release();
}

inline void WatchHub::on_drop(void *ud) {
    auto *hub = static_cast<WatchHub *>(ud);
    if (auto *cs = exact::detail::cpp_state(hub->rt)) {
        if (cs->watch_hub == hub) cs->watch_hub = nullptr;
    }
    hub->closed = true;
    hub->retain();
    while (hub->subs) {
        WatchSub *s = hub->subs;
        s->ended = true;
        s->unlink();
        s->waiters.wake_all();
    }
    hub->release();
    hub->release();
}

inline WatchHub *ensure_hub(exact_runtime *rt) {
    auto *cs = exact::detail::cpp_state(rt);
    if (!rt || !cs) return nullptr;
    if (cs->watch_hub) return static_cast<WatchHub *>(cs->watch_hub);
    auto *hub = new WatchHub();
    hub->rt = rt;
    hub->refs = 1;
    cs->watch_hub = hub;
    exact_file_on_change_with_drop(rt, &WatchHub::on_change, &WatchHub::on_drop, hub);
    return hub;
}

} /* namespace detail_watch */

class Watcher {
    detail_watch::WatchSub *sub_ = nullptr;
public:
    Watcher() noexcept = default;
    explicit Watcher(detail_watch::WatchSub *sub) noexcept : sub_(sub) {}
    Watcher(const Watcher &) = delete;
    Watcher &operator=(const Watcher &) = delete;
    Watcher(Watcher &&o) noexcept : sub_(std::exchange(o.sub_, nullptr)) {}
    Watcher &operator=(Watcher &&o) noexcept {
        if (this != &o) { stop(); sub_ = std::exchange(o.sub_, nullptr); }
        return *this;
    }
    ~Watcher() noexcept { stop(); }

    uint64_t id() const noexcept { return sub_ ? sub_->watch_id : 0u; }

    void stop() noexcept {
        if (!sub_) return;
        auto *s = std::exchange(sub_, nullptr);
        exact_runtime *rt = (s->hub && !s->hub->closed) ? s->hub->rt : nullptr;
        uint64_t wid = s->watch_id;
        s->ended = true;
        s->unlink();
        s->waiters.wake_all();
        delete s;
        if (rt && wid != 0u) {
            exact_buf extra;
            exact_buf_init(&extra);
            exact_val_w_f64(&extra, static_cast<double>(wid));
            detail_files::send_session_extra(rt, EXACT_FILE_WATCH_STOP, extra.data, extra.len);
            exact_buf_free(&extra);
        }
    }

    struct NextAwaitable {
        detail_watch::WatchSub *sub;
        exact::detail::WaitNode wait;

        explicit NextAwaitable(detail_watch::WatchSub *s) noexcept : sub(s) {}
        bool await_ready() const noexcept { return !sub || !sub->queue.empty() || sub->ended; }
        std::coroutine_handle<> await_suspend(
            std::coroutine_handle<> h, exact::detail::PromiseBase *p
        ) {
            if (!sub || !sub->queue.empty() || sub->ended) return h;
            sub->waiters.push(&wait, h, p, 0u, false);
            return std::noop_coroutine();
        }
        std::optional<Change> await_resume() {
            if (!sub || sub->queue.empty()) return std::nullopt;
            return sub->queue.pop();
        }
    };

    NextAwaitable next() noexcept { return NextAwaitable(sub_); }
};

inline Task<Watcher> watch(std::string_view path, bool recursive = false) {
    exact_runtime *rt = detail::active_rt_slot();
    auto *hub = detail_watch::ensure_hub(rt);
    exact_buf extra;
    exact_buf_init(&extra);
    exact_val_w_bool(&extra, recursive);
    std::vector<uint8_t> eb(extra.data, extra.data + extra.len);
    exact_buf_free(&extra);

    auto rep = co_await detail_files::send_op(
        EXACT_FILE_WATCH_START, std::string(path), std::nullopt, std::move(eb));
    exact_val_r r{ rep.meta.data(), rep.meta.size(), 0u };
    double widf = 0.0;
    if (!exact_val_r_f64(&r, &widf) || widf <= 0.0) {
        co_return Error::code("E_PROTOCOL", "invalid watch id");
    }
    auto *sub = new detail_watch::WatchSub();
    sub->watch_id = static_cast<uint64_t>(widf);
    if (hub) {
        hub->retain();
        sub->hub = hub;
        sub->next = hub->subs;
        if (hub->subs) hub->subs->prev = sub;
        hub->subs = sub;
    } else {
        sub->ended = true;
    }
    co_return Watcher(sub);
}

inline Task<Dirs> dirs() {
    auto rep = co_await detail_files::send_op(EXACT_FILE_DIRS, "");
    exact_file_dirs_info info{};
    if (!exact_file_decode_dirs(detail::as_exact_bytes(rep.meta), &info)) {
        co_return Error::code("E_PROTOCOL", "invalid dirs reply");
    }
    Dirs out;
    out.data = std::string(detail::from_exact_str(info.data));
    out.caches = std::string(detail::from_exact_str(info.caches));
    out.temp = std::string(detail::from_exact_str(info.temp));
    if (info.has_shared) out.shared = std::string(detail::from_exact_str(info.shared));
    if (info.has_assets) out.assets = std::string(detail::from_exact_str(info.assets));
    co_return out;
}

inline Task<std::vector<uint8_t>> asset(std::string_view path) {
    auto rep = co_await detail_files::send_op(EXACT_FILE_ASSET, std::string(path));
    co_return std::move(rep.data);
}

inline Task<std::string> asset_string(std::string_view path) {
    auto bytes = co_await asset(path);
    co_return std::string(reinterpret_cast<const char *>(bytes.data()), bytes.size());
}

namespace private_files {

inline Task<std::optional<std::vector<uint8_t>>> read(std::string_view path) {
    auto rep = co_await detail_files::send_op(EXACT_FILE_PRIVATE_READ, std::string(path));
    if (!exact_svc_meta_bool(detail::as_exact_bytes(rep.meta)) || !rep.has_data) {
        co_return std::nullopt;
    }
    co_return std::move(rep.data);
}

inline Task<std::optional<std::string>> read_string(std::string_view path) {
    auto got = co_await read(path);
    if (!got) co_return std::nullopt;
    co_return std::string(reinterpret_cast<const char *>(got->data()), got->size());
}

inline Task<void> write(std::string_view path, const std::vector<uint8_t> &bytes) {
    (void)co_await detail_files::send_op(EXACT_FILE_PRIVATE_WRITE, std::string(path), bytes);
}

inline Task<void> write(std::string_view path, std::string_view text) {
    std::vector<uint8_t> bytes(
        reinterpret_cast<const uint8_t *>(text.data()),
        reinterpret_cast<const uint8_t *>(text.data()) + text.size());
    (void)co_await detail_files::send_op(
        EXACT_FILE_PRIVATE_WRITE, std::string(path), std::move(bytes));
}

inline Task<void> remove(std::string_view path) {
    (void)co_await detail_files::send_op(EXACT_FILE_PRIVATE_REMOVE, std::string(path));
}

inline Task<std::vector<std::string>> list(std::string_view dir) {
    auto rep = co_await detail_files::send_op(EXACT_FILE_PRIVATE_LIST, std::string(dir));
    exact_val_r r{ rep.meta.data(), rep.meta.size(), 0u };
    uint32_t n = 0u;
    std::vector<std::string> out;
    if (exact_val_r_list(&r, &n)) {
        out.reserve(n);
        for (uint32_t i = 0u; i < n; i++) {
            exact_str s{};
            if (!exact_val_r_str(&r, &s)) break;
            out.emplace_back(s.data, s.len);
        }
    }
    co_return out;
}

} /* namespace private_files */

} /* namespace files */

/* --- Background work scheduling (`exact::background::*`) --- */
namespace background {

struct Availability {
    std::string lifetime;
    std::string reason;
};

struct TaskSpec {
    std::string kind = "refresh";
    std::string handler;
    std::optional<double> earliest_ms_;
    bool requires_network_ = false;
    bool requires_charging_ = false;

    static TaskSpec refresh(std::string_view handler_name) {
        return TaskSpec{ "refresh", std::string(handler_name), std::nullopt, false, false };
    }
    static TaskSpec processing(std::string_view handler_name) {
        return TaskSpec{ "processing", std::string(handler_name), std::nullopt, false, false };
    }
    TaskSpec &earliest_ms(uint64_t ms) & { earliest_ms_ = static_cast<double>(ms); return *this; }
    TaskSpec &&earliest_ms(uint64_t ms) && { earliest_ms_ = static_cast<double>(ms); return std::move(*this); }
    TaskSpec &requires_network(bool v) & { requires_network_ = v; return *this; }
    TaskSpec &&requires_network(bool v) && { requires_network_ = v; return std::move(*this); }
    TaskSpec &requires_charging(bool v) & { requires_charging_ = v; return *this; }
    TaskSpec &&requires_charging(bool v) && { requires_charging_ = v; return std::move(*this); }
};

inline Task<Availability> availability() {
    auto rep = co_await detail::make_svc_await(
        [](exact_call *c, exact_svc_cb cb, exact_drop_cb dr, void *ud) {
            exact_bg_send(c, EXACT_BG_AVAILABILITY, "", nullptr, 0u, cb, dr, ud);
        });
    exact_bg_availability_info info{};
    if (!exact_bg_decode_availability(detail::as_exact_bytes(rep.meta), &info)) {
        co_return Error::code("E_PROTOCOL", "invalid background availability");
    }
    co_return Availability{
        std::string(detail::from_exact_str(info.lifetime)),
        std::string(detail::from_exact_str(info.reason)),
    };
}

inline Task<void> register_task(std::string_view id, const TaskSpec &spec) {
    std::string tid(id);
    TaskSpec sp = spec;
    (void)co_await detail::make_svc_await(
        [tid = std::move(tid), sp = std::move(sp)](
            exact_call *c, exact_svc_cb cb, exact_drop_cb dr, void *ud
        ) {
            exact_bg_register(
                c, tid.c_str(), sp.kind.c_str(), sp.handler.c_str(),
                sp.earliest_ms_.has_value(), sp.earliest_ms_.value_or(0.0),
                sp.requires_network_, sp.requires_charging_, cb, dr, ud);
        });
}

inline Task<void> request(std::string_view id, const TaskSpec &spec) {
    std::string tid(id);
    TaskSpec sp = spec;
    (void)co_await detail::make_svc_await(
        [tid = std::move(tid), sp = std::move(sp)](
            exact_call *c, exact_svc_cb cb, exact_drop_cb dr, void *ud
        ) {
            exact_bg_request(
                c, tid.c_str(),
                sp.earliest_ms_.has_value(), sp.earliest_ms_.value_or(0.0),
                sp.requires_network_, sp.requires_charging_, cb, dr, ud);
        });
}

inline Task<void> unregister(std::string_view id) {
    std::string tid(id);
    (void)co_await detail::make_svc_await(
        [tid = std::move(tid)](exact_call *c, exact_svc_cb cb, exact_drop_cb dr, void *ud) {
            exact_bg_send(c, EXACT_BG_UNREGISTER, tid.c_str(), nullptr, 0u, cb, dr, ud);
        });
}

} /* namespace background */

} /* namespace exact */

#endif /* EXACT_SERVICES_HPP */
