/* C++20 device packages, platform main-thread handles, streams to a screen, and resource
 * refreshing over `exact_services.h` (LLP 1279 step 5c / step 6d).
 * Included automatically by `exact_app.hpp`. */
#ifndef EXACT_STREAMS_HPP
#define EXACT_STREAMS_HPP

namespace exact {

/* --- Device packages (`exact::packages::*`, backed by generated `exact_packages.h`) --- */
namespace packages {

struct RawReply {
    std::vector<uint8_t> value;
    std::vector<std::vector<uint8_t>> views;
};

template <class T> class Subscription;

namespace detail {

template <class T> struct PkgCodec;

template <> struct PkgCodec<exact::Unit> {
    static bool write(exact_buf *w, std::vector<std::vector<uint8_t>> *, exact::Unit) {
        return exact_val_w_unit(w);
    }
    static bool read(
        exact_runtime *, exact_val_r *r, const std::vector<std::vector<uint8_t>> &, exact::Unit *
    ) {
        return exact_val_r_unit(r);
    }
};
template <> struct PkgCodec<bool> {
    static bool write(exact_buf *w, std::vector<std::vector<uint8_t>> *, bool v) {
        return exact_val_w_bool(w, v);
    }
    static bool read(
        exact_runtime *, exact_val_r *r, const std::vector<std::vector<uint8_t>> &, bool *out
    ) {
        return exact_val_r_bool(r, out);
    }
};
template <> struct PkgCodec<double> {
    static bool write(exact_buf *w, std::vector<std::vector<uint8_t>> *, double v) {
        return exact_val_w_f64(w, v);
    }
    static bool read(
        exact_runtime *, exact_val_r *r, const std::vector<std::vector<uint8_t>> &, double *out
    ) {
        return exact_val_r_f64(r, out);
    }
};
template <> struct PkgCodec<std::string> {
    static bool write(exact_buf *w, std::vector<std::vector<uint8_t>> *, const std::string &v) {
        return exact_val_w_str(w, exact::detail::to_exact_str(v));
    }
    static bool read(
        exact_runtime *, exact_val_r *r, const std::vector<std::vector<uint8_t>> &, std::string *out
    ) {
        exact_str s{};
        if (!exact_val_r_str(r, &s)) return false;
        out->assign(s.data, s.len);
        return true;
    }
};
template <> struct PkgCodec<std::vector<uint8_t>> {
    static bool write(
        exact_buf *w, std::vector<std::vector<uint8_t>> *views, const std::vector<uint8_t> &v
    ) {
        size_t idx = views->size();
        views->push_back(v);
        exact_buf tag;
        exact_buf_init(&tag);
        exact_buf_push(&tag, '@');
        exact_buf_fmt_u64(&tag, static_cast<uint64_t>(idx));
        bool ok = exact_val_w_str(w, exact_buf_as_str(&tag));
        exact_buf_free(&tag);
        return ok;
    }
    static bool read(
        exact_runtime *rt, exact_val_r *r, const std::vector<std::vector<uint8_t>> &views,
        std::vector<uint8_t> *out
    ) {
        exact_str s{};
        if (!exact_val_r_str(r, &s)) return false;
        std::vector<exact_bytes> cviews;
        cviews.reserve(views.size());
        for (const auto &v : views) {
            cviews.push_back(exact_bytes{ v.empty() ? nullptr : v.data(), v.size() });
        }
        exact_bytes resolved{};
        if (!exact_pkg_resolve_bytes(
                rt, s, cviews.empty() ? nullptr : cviews.data(), cviews.size(), &resolved)) {
            return false;
        }
        out->clear();
        if (resolved.length > 0 && resolved.data) {
            *out = std::vector<uint8_t>(resolved.data, resolved.data + resolved.length);
        }
        return true;
    }
};
template <class T> struct PkgCodec<std::optional<T>> {
    static bool write(
        exact_buf *w, std::vector<std::vector<uint8_t>> *views, const std::optional<T> &v
    ) {
        return v ? (exact_val_w_some(w) && PkgCodec<T>::write(w, views, *v)) : exact_val_w_none(w);
    }
    static bool read(
        exact_runtime *rt, exact_val_r *r, const std::vector<std::vector<uint8_t>> &views,
        std::optional<T> *out
    ) {
        bool some = false;
        if (!exact_val_r_opt_tag(r, &some)) return false;
        if (!some) { out->reset(); return true; }
        T v{};
        if (!PkgCodec<T>::read(rt, r, views, &v)) return false;
        *out = std::move(v);
        return true;
    }
};
template <class T> struct PkgCodec<std::vector<T>> {
    static bool write(
        exact_buf *w, std::vector<std::vector<uint8_t>> *views, const std::vector<T> &v
    ) {
        if (!exact_val_w_list(w, static_cast<uint32_t>(v.size()))) return false;
        for (const auto &item : v) if (!PkgCodec<T>::write(w, views, item)) return false;
        return true;
    }
    static bool read(
        exact_runtime *rt, exact_val_r *r, const std::vector<std::vector<uint8_t>> &views,
        std::vector<T> *out
    ) {
        uint32_t n = 0u;
        if (!exact_val_r_list(r, &n)) return false;
        out->clear();
        out->reserve(n);
        for (uint32_t i = 0u; i < n; i++) {
            T item{};
            if (!PkgCodec<T>::read(rt, r, views, &item)) return false;
            out->push_back(std::move(item));
        }
        return true;
    }
};

template <> struct PkgCodec<RawReply> {
    static bool read(
        exact_runtime *, exact_val_r *r, const std::vector<std::vector<uint8_t>> &views,
        RawReply *out
    ) {
        out->value.clear();
        if (r && r->data && r->len > r->pos) {
            out->value = std::vector<uint8_t>(r->data + r->pos, r->data + r->len);
            r->pos = r->len;
        }
        out->views = views;
        return true;
    }
};

using PkgEmptyFn = void (*)(exact_call *, exact_pkg_cb, exact_drop_cb, void *);
using PkgArgsFn = void (*)(
    exact_call *, const uint8_t *, size_t, const exact_bytes *, size_t,
    exact_pkg_cb, exact_drop_cb, void *);
using PkgSubFn = uint64_t (*)(
    exact_call *, const uint8_t *, size_t, const exact_bytes *, size_t,
    exact_pkg_event_cb, exact_drop_cb, void *);

struct PkgSlot {
    int refs = 2;
    bool active = true;
    exact::detail::PromiseBase *parent = nullptr;
    std::coroutine_handle<> caller{};
    std::optional<RawReply> *outcome = nullptr;
    void release() noexcept { if (--refs == 0) delete this; }
};

inline void pkg_on_reply_(exact_call *, const exact_pkg_reply *r, void *ud) {
    auto *slot = static_cast<PkgSlot *>(ud);
    if (!slot->active) { slot->release(); return; }
    slot->active = false;
    auto *parent = slot->parent;
    auto caller = slot->caller;
    auto *out = slot->outcome;
    slot->release();
    if (!r->ok) {
        parent->error = Error::code(
            exact::detail::from_exact_str(r->code), exact::detail::from_exact_str(r->message));
        auto next = parent->complete_or_propagate();
        if (next && next != std::noop_coroutine()) next.resume();
        return;
    }
    RawReply rep;
    if (r->value.length > 0 && r->value.data) {
        rep.value = std::vector<uint8_t>(r->value.data, r->value.data + r->value.length);
    }
    rep.views.reserve(r->view_count);
    for (size_t i = 0; i < r->view_count; i++) {
        if (r->views[i].length > 0 && r->views[i].data) {
            rep.views.emplace_back(r->views[i].data, r->views[i].data + r->views[i].length);
        } else {
            rep.views.emplace_back();
        }
    }
    *out = std::move(rep);
    caller.resume();
}

inline void pkg_on_drop_(void *ud) {
    auto *slot = static_cast<PkgSlot *>(ud);
    slot->active = false;
    slot->release();
}

struct PkgCallAwaitable {
    PkgEmptyFn empty_fn = nullptr;
    PkgArgsFn args_fn = nullptr;
    exact_buf args{};
    bool has_args = false;
    std::vector<std::vector<uint8_t>> views;
    PkgSlot *slot = nullptr;
    std::optional<RawReply> outcome;

    PkgCallAwaitable(PkgEmptyFn fn) noexcept : empty_fn(fn) {}
    PkgCallAwaitable(PkgArgsFn fn, exact_buf a, std::vector<std::vector<uint8_t>> v) noexcept
        : args_fn(fn), args(a), has_args(true), views(std::move(v)) {}
    PkgCallAwaitable(const PkgCallAwaitable &) = delete;
    PkgCallAwaitable(PkgCallAwaitable &&o) noexcept
        : empty_fn(o.empty_fn), args_fn(o.args_fn), args(o.args),
          has_args(std::exchange(o.has_args, false)), views(std::move(o.views)),
          slot(std::exchange(o.slot, nullptr)), outcome(std::move(o.outcome)) {
        if (slot) slot->outcome = &outcome;
    }
    ~PkgCallAwaitable() noexcept {
        if (slot) {
            slot->active = false;
            slot->release();
            slot = nullptr;
        }
        if (has_args) exact_buf_free(&args);
    }
    bool await_ready() const noexcept { return false; }
    std::coroutine_handle<> await_suspend(std::coroutine_handle<> h, exact::detail::PromiseBase *p) {
        slot = new PkgSlot{ 2, true, p, h, &outcome };
        exact_call scratch{};
        exact_call *call = exact::detail::resolve_call(p->rt, p->call_id, &scratch);
        if (empty_fn) {
            empty_fn(call, &pkg_on_reply_, &pkg_on_drop_, slot);
        } else {
            std::vector<exact_bytes> cviews;
            cviews.reserve(views.size());
            for (const auto &v : views) {
                cviews.push_back(exact_bytes{ v.empty() ? nullptr : v.data(), v.size() });
            }
            args_fn(
                call, args.data, args.len, cviews.empty() ? nullptr : cviews.data(), cviews.size(),
                &pkg_on_reply_, &pkg_on_drop_, slot);
        }
        return std::noop_coroutine();
    }
    RawReply await_resume() {
        if (slot) {
            slot->active = false;
            slot->release();
            slot = nullptr;
        }
        return std::move(*outcome);
    }
};

struct RawPkgCallAwaitable {
    std::string pkg;
    std::string op;
    std::vector<uint8_t> args;
    std::vector<std::vector<uint8_t>> views;
    PkgSlot *slot = nullptr;
    std::optional<RawReply> outcome;

    RawPkgCallAwaitable(
        std::string p, std::string o, std::vector<uint8_t> a, std::vector<std::vector<uint8_t>> v
    ) noexcept : pkg(std::move(p)), op(std::move(o)), args(std::move(a)), views(std::move(v)) {}
    RawPkgCallAwaitable(const RawPkgCallAwaitable &) = delete;
    RawPkgCallAwaitable(RawPkgCallAwaitable &&o) noexcept
        : pkg(std::move(o.pkg)), op(std::move(o.op)), args(std::move(o.args)),
          views(std::move(o.views)), slot(std::exchange(o.slot, nullptr)),
          outcome(std::move(o.outcome)) {
        if (slot) slot->outcome = &outcome;
    }
    ~RawPkgCallAwaitable() noexcept {
        if (slot) { slot->active = false; slot->release(); slot = nullptr; }
    }
    bool await_ready() const noexcept { return false; }
    std::coroutine_handle<> await_suspend(std::coroutine_handle<> h, exact::detail::PromiseBase *p) {
        slot = new PkgSlot{ 2, true, p, h, &outcome };
        exact_call scratch{};
        exact_call *call = exact::detail::resolve_call(p->rt, p->call_id, &scratch);
        std::vector<exact_bytes> cviews;
        cviews.reserve(views.size());
        for (const auto &v : views) {
            cviews.push_back(exact_bytes{ v.empty() ? nullptr : v.data(), v.size() });
        }
        exact_package_call(
            call, pkg.c_str(), op.c_str(),
            args.empty() ? nullptr : args.data(), args.size(),
            cviews.empty() ? nullptr : cviews.data(), cviews.size(),
            &pkg_on_reply_, &pkg_on_drop_, slot);
        return std::noop_coroutine();
    }
    RawReply await_resume() {
        if (slot) { slot->active = false; slot->release(); slot = nullptr; }
        return std::move(*outcome);
    }
};

inline PkgCallAwaitable call_empty_c(PkgEmptyFn fn) noexcept { return PkgCallAwaitable(fn); }
inline PkgCallAwaitable call_args_c(
    PkgArgsFn fn, exact_buf args, std::vector<std::vector<uint8_t>> views
) noexcept {
    return PkgCallAwaitable(fn, args, std::move(views));
}

template <class T> struct SubState {
    exact_runtime *rt = nullptr;
    uint64_t sub_id = 0;
    size_t refs = 2;
    bool ended = false;
    std::optional<Error> error;
    exact::detail::Queue<T> queue;
    exact::detail::WaitList waiters;

    void retain() noexcept { refs++; }
    void release() noexcept { if (--refs == 0) delete this; }

    static void on_event(exact_call *, int ev_kind, const exact_pkg_reply *rep, void *ud) {
        auto *st = static_cast<SubState *>(ud);
        if (ev_kind == EXACT_PKG_EVENT_ITEM) {
            std::vector<std::vector<uint8_t>> views;
            views.reserve(rep->view_count);
            for (size_t i = 0; i < rep->view_count; i++) {
                if (rep->views[i].length > 0 && rep->views[i].data) {
                    views.emplace_back(rep->views[i].data, rep->views[i].data + rep->views[i].length);
                } else {
                    views.emplace_back();
                }
            }
            exact_val_r r{ rep->value.data, rep->value.length, 0u };
            T item{};
            if (PkgCodec<T>::read(st->rt, &r, views, &item)) {
                st->queue.push(std::move(item));
            }
            st->retain();
            if (!st->queue.empty()) st->waiters.wake_one();
            st->release();
            return;
        }
        st->ended = true;
        if (ev_kind == EXACT_PKG_EVENT_ERROR) {
            st->error = Error::code(
                exact::detail::from_exact_str(rep->code),
                exact::detail::from_exact_str(rep->message));
        }
        st->retain();
        if (st->queue.empty() && st->error) {
            Error err = *st->error;
            st->waiters.fail_all(err);
        } else {
            st->waiters.wake_all();
        }
        st->release();
        st->release();
    }
    static void on_drop(void *ud) {
        auto *st = static_cast<SubState *>(ud);
        st->ended = true;
        st->retain();
        st->waiters.wake_all();
        st->release();
        st->release();
    }
};

template <class T> Subscription<T> subscribe_c(
    PkgSubFn fn, exact_buf args, std::vector<std::vector<uint8_t>> views
);

} /* namespace detail */

template <class T> class Subscription {
    detail::SubState<T> *st_ = nullptr;
public:
    Subscription() noexcept = default;
    explicit Subscription(detail::SubState<T> *st) noexcept : st_(st) {}
    Subscription(const Subscription &) = delete;
    Subscription &operator=(const Subscription &) = delete;
    Subscription(Subscription &&o) noexcept : st_(std::exchange(o.st_, nullptr)) {}
    Subscription &operator=(Subscription &&o) noexcept {
        if (this != &o) { close(); st_ = std::exchange(o.st_, nullptr); }
        return *this;
    }
    ~Subscription() noexcept { close(); }

    void close() noexcept {
        if (!st_) return;
        auto *st = std::exchange(st_, nullptr);
        if (!st->ended && st->rt && st->sub_id) {
            exact_package_unsubscribe(st->rt, st->sub_id);
        }
        st->release();
    }

    struct NextAwaitable {
        detail::SubState<T> *st;
        exact::detail::WaitNode wait;

        explicit NextAwaitable(detail::SubState<T> *s) noexcept : st(s) {}
        bool await_ready() const noexcept {
            return !st || !st->queue.empty() || (st->ended && !st->error);
        }
        std::coroutine_handle<> await_suspend(
            std::coroutine_handle<> h, exact::detail::PromiseBase *p
        ) {
            if (!st->queue.empty()) return h;
            if (st->ended) {
                if (st->error) {
                    p->error = *st->error;
                    return p->complete_or_propagate();
                }
                return h;
            }
            st->waiters.push(&wait, h, p, 0u, true);
            return std::noop_coroutine();
        }
        std::optional<T> await_resume() {
            if (!st || st->queue.empty()) return std::nullopt;
            return st->queue.pop();
        }
    };
    NextAwaitable next() noexcept { return NextAwaitable(st_); }
};

namespace detail {
template <class T> Subscription<T> subscribe_c(
    PkgSubFn fn, exact_buf args, std::vector<std::vector<uint8_t>> views
) {
    exact_runtime *rt = exact::detail::active_rt_slot();
    auto *st = new SubState<T>();
    st->rt = rt;
    exact_call scratch{};
    exact_call *call = exact::detail::resolve_call(rt, EXACT_SESSION, &scratch);
    std::vector<exact_bytes> cviews;
    cviews.reserve(views.size());
    for (const auto &v : views) {
        cviews.push_back(exact_bytes{ v.empty() ? nullptr : v.data(), v.size() });
    }
    st->sub_id = fn(
        call, args.data, args.len, cviews.empty() ? nullptr : cviews.data(), cviews.size(),
        &SubState<T>::on_event, &SubState<T>::on_drop, st);
    exact_buf_free(&args);
    return Subscription<T>(st);
}
} /* namespace detail */

inline detail::RawPkgCallAwaitable call(
    std::string_view pkg, std::string_view op,
    std::vector<uint8_t> args_encoded = {},
    std::vector<std::vector<uint8_t>> views = {}
) {
    return detail::RawPkgCallAwaitable(
        std::string(pkg), std::string(op), std::move(args_encoded), std::move(views));
}

template <class T = RawReply> inline Subscription<T> subscribe(
    std::string_view pkg, std::string_view event_name,
    const std::vector<uint8_t> &args_encoded = {},
    const std::vector<std::vector<uint8_t>> &views = {}
) {
    exact_runtime *rt = exact::detail::active_rt_slot();
    auto *st = new detail::SubState<T>();
    st->rt = rt;
    if (!rt) {
        st->ended = true;
        st->refs = 1;
        return Subscription<T>(st);
    }
    exact_call scratch{};
    exact_call *call = exact::detail::resolve_call(rt, EXACT_SESSION, &scratch);
    std::vector<exact_bytes> cviews;
    cviews.reserve(views.size());
    for (const auto &v : views) {
        cviews.push_back(exact_bytes{ v.empty() ? nullptr : v.data(), v.size() });
    }
    std::string p(pkg), e(event_name);
    st->sub_id = exact_package_subscribe(
        call, p.c_str(), e.c_str(),
        args_encoded.empty() ? nullptr : args_encoded.data(), args_encoded.size(),
        cviews.empty() ? nullptr : cviews.data(), cviews.size(),
        &detail::SubState<T>::on_event, &detail::SubState<T>::on_drop, st);
    return Subscription<T>(st);
}

inline std::optional<std::vector<uint8_t>> resolve_bytes(
    std::string_view text, const std::vector<std::vector<uint8_t>> &views = {}
) {
    exact_runtime *rt = exact::detail::active_rt_slot();
    if (!rt) return std::nullopt;
    std::vector<exact_bytes> cviews;
    cviews.reserve(views.size());
    for (const auto &v : views) {
        cviews.push_back(exact_bytes{ v.empty() ? nullptr : v.data(), v.size() });
    }
    exact_bytes out{};
    if (!exact_pkg_resolve_bytes(
            rt, exact::detail::to_exact_str(text),
            cviews.empty() ? nullptr : cviews.data(), cviews.size(), &out)) {
        return std::nullopt;
    }
    if (out.length == 0u || !out.data) return std::vector<uint8_t>{};
    return std::vector<uint8_t>(out.data, out.data + out.length);
}

} /* namespace packages */

/* --- Platform main-thread handles (`exact::platform::*`) --- */
namespace platform {

enum class PlatformKind : uint32_t {
    Hostless = EXACT_PLATFORM_HOSTLESS,
    Ios = EXACT_PLATFORM_IOS,
    Macos = EXACT_PLATFORM_MACOS,
    Android = EXACT_PLATFORM_ANDROID,
    Windows = EXACT_PLATFORM_WINDOWS,
    Linux = EXACT_PLATFORM_LINUX,
    Web = EXACT_PLATFORM_WEB,
    Watchos = EXACT_PLATFORM_WATCHOS,
};

inline const char *kind_name(PlatformKind k) noexcept {
    switch (k) {
        case PlatformKind::Hostless: return "hostless";
        case PlatformKind::Ios: return "ios";
        case PlatformKind::Macos: return "macos";
        case PlatformKind::Android: return "android";
        case PlatformKind::Windows: return "windows";
        case PlatformKind::Linux: return "linux";
        case PlatformKind::Web: return "web";
        case PlatformKind::Watchos: return "watchos";
    }
    return "unknown";
}

class Platform {
    const exact_platform_handles *h_ = nullptr;
public:
    explicit Platform(const exact_platform_handles *h) noexcept : h_(h) {}
    PlatformKind kind() const noexcept {
        return h_ ? static_cast<PlatformKind>(h_->platform_kind) : PlatformKind::Hostless;
    }
    void *ios_window_scene() const noexcept { return h_ ? h_->ios_window_scene : nullptr; }
    void *ios_window() const noexcept { return h_ ? h_->ios_window : nullptr; }
    void *ios_view_controller() const noexcept { return h_ ? h_->ios_view_controller : nullptr; }
    void *macos_window() const noexcept { return h_ ? h_->macos_window : nullptr; }
    void *android_application() const noexcept { return h_ ? h_->android_application : nullptr; }
    void *android_activity() const noexcept { return h_ ? h_->android_activity : nullptr; }
    void *java_vm() const noexcept { return h_ ? h_->java_vm : nullptr; }
    void *class_loader() const noexcept { return h_ ? h_->class_loader : nullptr; }
    void *windows_hwnd() const noexcept { return h_ ? h_->windows_hwnd : nullptr; }
    void *linux_gtk_window() const noexcept { return h_ ? h_->linux_gtk_window : nullptr; }
    void *watchos_application() const noexcept { return h_ ? h_->watchos_application : nullptr; }
    void *watchos_device() const noexcept { return h_ ? h_->watchos_device : nullptr; }
};

template <class Fn, class R> struct MainThreadAwaitable {
    using Storage = std::conditional_t<std::is_void_v<R>, Unit, R>;
    struct Slot {
        volatile int64_t refs = 3; /* 1 for run/drop_ctx, 1 for on_done/on_drop, 1 for awaitable */
        volatile int32_t cancelled = 0;
        volatile int32_t threw = 0;
        Fn fn;
        detail::PromiseBase *parent = nullptr;
        std::coroutine_handle<> caller{};
        std::optional<Storage> result;

        explicit Slot(Fn f) : fn(std::move(f)) {}
        void release() noexcept {
            if (exact_ref_dec_(&refs) == 0) delete this;
        }
    };
    Fn fn;
    Slot *slot = nullptr;

    explicit MainThreadAwaitable(Fn f) : fn(std::move(f)) {}
    MainThreadAwaitable(const MainThreadAwaitable &) = delete;
    MainThreadAwaitable(MainThreadAwaitable &&o) noexcept
        : fn(std::move(o.fn)), slot(std::exchange(o.slot, nullptr)) {}
    ~MainThreadAwaitable() noexcept {
        if (slot) {
            exact_flag_set_(&slot->cancelled, 1);
            slot->release();
            slot = nullptr;
        }
    }
    bool await_ready() const noexcept { return false; }
    std::coroutine_handle<> await_suspend(std::coroutine_handle<> h, detail::PromiseBase *p) {
        slot = new Slot(std::move(fn));
        slot->parent = p;
        slot->caller = h;
        exact_call scratch{};
        exact_call *call = detail::resolve_call(p->rt, p->call_id, &scratch);
        exact_platform_main_thread(
            call, &run_on_main, &drop_ctx, slot, &on_done, &on_drop, slot);
        return std::noop_coroutine();
    }
    R await_resume() {
        Slot *s = std::exchange(slot, nullptr);
        if constexpr (std::is_void_v<R>) {
            if (s) {
                exact_flag_set_(&s->cancelled, 1);
                s->release();
            }
            return;
        } else {
            R val = std::move(*s->result);
            exact_flag_set_(&s->cancelled, 1);
            s->release();
            return val;
        }
    }
    static void run_on_main(void *ud, const exact_platform_handles *handles) {
        auto *s = static_cast<Slot *>(ud);
        if (exact_flag_get_(&s->cancelled) == 0) {
#ifdef __cpp_exceptions
            try { run_fn(s, handles); } catch (...) { exact_flag_set_(&s->threw, 1); }
#else
            run_fn(s, handles);
#endif
        }
        s->release();
    }
    static void run_fn(Slot *s, const exact_platform_handles *handles) {
        if constexpr (std::is_void_v<R>) {
            s->fn(Platform(handles));
            s->result.emplace(Unit{});
        } else {
            s->result.emplace(s->fn(Platform(handles)));
        }
    }
    static void drop_ctx(void *ud) { static_cast<Slot *>(ud)->release(); }
    static void on_done(exact_call *, const exact_svc_reply *rep, void *ud) {
        auto *s = static_cast<Slot *>(ud);
        bool active = exact_flag_get_(&s->cancelled) == 0;
        auto *parent = s->parent;
        auto caller = s->caller;
        if (!active) {
            s->release();
            return;
        }
        bool threw = exact_flag_get_(&s->threw) != 0;
        if (!rep->ok || threw) {
            exact_flag_set_(&s->cancelled, 1);
            s->release();
            parent->error = threw
                ? Error::code("E_PANIC", "uncaught C++ exception on the main thread")
                : Error::code(
                    detail::from_exact_str(rep->code), detail::from_exact_str(rep->message));
            auto next = parent->complete_or_propagate();
            if (next && next != std::noop_coroutine()) next.resume();
            return;
        }
        s->release();
        caller.resume();
    }
    static void on_drop(void *ud) {
        auto *s = static_cast<Slot *>(ud);
        exact_flag_set_(&s->cancelled, 1);
        s->release();
    }
};

template <class Fn> auto main_thread(Fn fn) {
    using R = decltype(fn(Platform(nullptr)));
    return MainThreadAwaitable<Fn, R>(std::move(fn));
}

} /* namespace platform */

/* --- Streams to a screen (`exact::Stream<T>`, `exact::EveryStream<T>`, `exact::Bytes`) --- */
struct Bytes {
    std::vector<uint8_t> data;

    Bytes() = default;
    explicit Bytes(std::vector<uint8_t> d) : data(std::move(d)) {}
    explicit Bytes(std::string_view sv)
        : data(reinterpret_cast<const uint8_t *>(sv.data()),
               reinterpret_cast<const uint8_t *>(sv.data()) + sv.size()) {}
    Bytes(const uint8_t *p, size_t n) : data(p, p + n) {}
};

namespace detail {

struct StreamState {
    exact_runtime *rt = nullptr;
    uint64_t call_id = 0;
    int mode = EXACT_STREAM_LATEST;
    size_t total_refs = 1;
    size_t user_refs = 0;
    bool closed = false;
    bool closing_self = false;
    bool dropped = false;
    uint32_t credits = 1;
    WaitList waiters;
    Task<void> driver_task{};

    void retain_total() noexcept { total_refs++; }
    void retain_user() noexcept { total_refs++; user_refs++; }
    void release_total() noexcept { if (--total_refs == 0) delete this; }
    void close_now() noexcept {
        if (closed || dropped) return;
        closed = true;
        if (rt && call_id != 0) {
            if (exact_call *c = exact_call_find_(rt, call_id)) {
                closing_self = true;
                exact_stream_end(c);
                closing_self = false;
            }
        }
        retain_total();
        waiters.fail_all(Error::code("E_CLOSED", "stream closed"));
        release_total();
    }
    void release_user() noexcept {
        if (user_refs > 0 && --user_refs == 0) close_now();
        release_total();
    }
    static void on_demand(exact_call *, uint32_t more, void *ud) {
        auto *st = static_cast<StreamState *>(ud);
        st->credits += more;
        st->retain_total();
        while (!st->closed && !st->dropped && st->credits > 0 && !st->waiters.empty()) {
            if (!st->waiters.wake_one()) break;
        }
        st->release_total();
    }
    static std::coroutine_handle<> on_driver_done(void *ud) {
        auto *st = static_cast<StreamState *>(ud);
        auto h = st->driver_task.release_handle();
        if (h) {
            auto &p = h.promise();
            if (p.fatal) {
                if (auto *cs = cpp_state(p.rt)) cs->fatal = true;
            } else if (p.error && !st->closed && !st->dropped) {
                st->closed = true;
                if (exact_call *c = exact_call_find_(st->rt, st->call_id)) {
                    exact_fail_str(
                        c, to_exact_str(p.error->code_str()), to_exact_str(p.error->message()));
                }
            }
            h.destroy();
        }
        st->release_total();
        return std::noop_coroutine();
    }
    static void on_drop(void *ud) {
        auto *st = static_cast<StreamState *>(ud);
        bool external_drop = !st->closing_self;
        st->dropped = true;
        if (external_drop) {
            if (auto h = st->driver_task.release_handle()) {
                /* Host dropped call before driver finished; destroy driver and drop its ref. */
                h.destroy();
                st->total_refs--;
            }
        }
        st->retain_total();
        st->waiters.fail_all(Error::code("E_CLOSED", "stream closed"));
        st->release_total();
        st->release_total();
    }
};

template <class T> inline void stream_emit_value_(exact_call *call, const T &val) {
    if constexpr (std::is_same_v<T, Bytes>) {
        exact_stream_emit_bytes(call, val.data.data(), val.data.size());
    } else if constexpr (IsTable<T>::value) {
        exact_stream_emit_table(call, val.raw_ref());
    } else {
        exact_buf b;
        exact_buf_init(&b);
        plan::Codec<T>::write(&b, val);
        exact_stream_emit(call, b.data, b.len);
        exact_buf_free(&b);
    }
}

template <class T, int Mode> class StreamHandle {
    StreamState *st_ = nullptr;
public:
    StreamHandle() noexcept = default;
    explicit StreamHandle(StreamState *st) noexcept : st_(st) {
        if (st_) st_->retain_user();
    }
    StreamHandle(const StreamHandle &o) noexcept : st_(o.st_) {
        if (st_) st_->retain_user();
    }
    StreamHandle(StreamHandle &&o) noexcept : st_(std::exchange(o.st_, nullptr)) {}
    ~StreamHandle() noexcept { if (st_) st_->release_user(); }
    StreamHandle &operator=(const StreamHandle &o) noexcept {
        if (this != &o) {
            if (st_) st_->release_user();
            st_ = o.st_;
            if (st_) st_->retain_user();
        }
        return *this;
    }
    StreamHandle &operator=(StreamHandle &&o) noexcept {
        if (this != &o) {
            if (st_) st_->release_user();
            st_ = std::exchange(o.st_, nullptr);
        }
        return *this;
    }

    struct SendAwaitable {
        StreamState *st;
        T value;
        WaitNode wait;

        SendAwaitable(StreamState *s, T v) : st(s), value(std::move(v)) {}
        bool await_ready() const noexcept {
            return !st || st->closed || st->dropped
                || Mode == EXACT_STREAM_LATEST
                || (st->credits > 0 && st->waiters.empty());
        }
        std::coroutine_handle<> await_suspend(std::coroutine_handle<> h, PromiseBase *p) {
            if (!st || st->closed || st->dropped) return h;
            if (Mode == EXACT_STREAM_LATEST || (st->credits > 0 && st->waiters.empty())) return h;
            st->waiters.push(&wait, h, p, 0u, false);
            return std::noop_coroutine();
        }
        Result<void> await_resume() {
            if (wait.error) return std::move(*wait.error);
            if (!st || st->closed || st->dropped) {
                return Error::code("E_CLOSED", "stream closed");
            }
            exact_call *call = exact_call_find_(st->rt, st->call_id);
            if (!call) {
                st->dropped = true;
                return Error::code("E_CLOSED", "stream closed");
            }
            if (Mode == EXACT_STREAM_EVERY && st->credits > 0) st->credits--;
            stream_emit_value_(call, value);
            return Result<void>::ok();
        }
    };

    SendAwaitable send(T value) const { return SendAwaitable(st_, std::move(value)); }
    void close() const noexcept { if (st_) st_->close_now(); }
};

inline StreamState *open_stream_state(exact_call *call, int mode) {
    uint32_t cap = (mode == EXACT_STREAM_EVERY) ? 64u : 1u;
    exact_stream_open(call, mode, cap);
    auto *st = new StreamState();
    st->rt = call->rt;
    st->call_id = call->id;
    st->mode = mode;
    st->credits = cap;
    st->total_refs = 2; /* 1 for driver coroutine, 1 for exact_stream_on_demand */
    exact_stream_on_demand(call, &StreamState::on_demand, &StreamState::on_drop, st);
    return st;
}

inline void run_stream_task(exact_call *call, Task<void> task, StreamState *st) {
    st->driver_task = std::move(task);
    auto &p = st->driver_task.raw_handle().promise();
    p.rt = call->rt;
    p.call_id = call->id;
    p.on_done = &StreamState::on_driver_done;
    p.done_ctx = st;
    st->driver_task.raw_handle().resume();
}

} /* namespace detail */

template <class T> using Stream = detail::StreamHandle<T, EXACT_STREAM_LATEST>;
template <class T> using EveryStream = detail::StreamHandle<T, EXACT_STREAM_EVERY>;

namespace detail {

template <class T> struct TypeOf { using type = T; };

/* The standard's `is_invocable_v` and `invoke_result_t`, which the web's small library lacks. */
template <class Invoke, class... Args>
concept takes = requires(Invoke &invoke, Args &&...args) { invoke(static_cast<Args &&>(args)...); };
template <class Invoke, class... Args>
using Answer = decltype(std::declval<Invoke &>()(std::declval<Args>()...));

/* The stream that `Invoke`, a source's method with its Contract parameters filled in, takes as its
 * last argument, or `void` when it takes none. `Ret` is the Contract's type; a source of strings
 * may stream bytes. */
template <class Ret, class Invoke> constexpr auto source_stream() {
    using Alt = std::conditional_t<std::is_same_v<Ret, std::string>, Bytes, Ret>;
    if constexpr (takes<Invoke, Stream<Ret>>) {
        return TypeOf<Stream<Ret>>{};
    } else if constexpr (takes<Invoke, EveryStream<Ret>>) {
        return TypeOf<EveryStream<Ret>>{};
    } else if constexpr (takes<Invoke, Stream<Alt>>) {
        return TypeOf<Stream<Alt>>{};
    } else if constexpr (takes<Invoke, EveryStream<Alt>>) {
        return TypeOf<EveryStream<Alt>>{};
    } else {
        static_assert(
            takes<Invoke>,
            "a source takes the Contract's parameters, and after them it may take an "
            "exact::Stream or exact::EveryStream of the Contract's type");
        return TypeOf<void>{};
    }
}

template <class T, int Mode> constexpr int stream_mode(TypeOf<StreamHandle<T, Mode>>) {
    return Mode;
}

template <class Ret, class Invoke> void run_source(exact_call *call, Invoke invoke) {
    constexpr auto stream = source_stream<Ret, Invoke>();
    using Out = typename decltype(stream)::type;
    if constexpr (std::is_void_v<Out>) {
        Task<Ret> task = invoke();
        run_call_task<Ret>(call, std::move(task));
    } else {
        auto *st = open_stream_state(call, stream_mode(stream));
        Task<void> task = invoke(Out(st));
        run_stream_task(call, std::move(task), st);
    }
}

/* Checks a source that this system's screens do not use, without keeping code for it. */
template <class Ret, class Invoke> void check_source(Invoke) {
    using Out = typename decltype(source_stream<Ret, Invoke>())::type;
    if constexpr (std::is_void_v<Out>) {
        static_assert(std::is_same_v<Answer<Invoke>, Task<Ret>>);
    } else {
        static_assert(std::is_same_v<Answer<Invoke, Out>, Task<void>>);
    }
}

} /* namespace detail */

/* --- Resource waking / refresh (`exact::refresh*`) --- */
inline void refresh(std::string_view source) noexcept {
    if (exact_runtime *rt = detail::active_rt_slot()) {
        std::string s(source);
        exact_refresh(rt, s.c_str());
    }
}

inline void refresh_all() noexcept {
    if (exact_runtime *rt = detail::active_rt_slot()) exact_refresh_all(rt);
}

inline void refresh_many(const std::vector<std::string> &sources) {
    exact_runtime *rt = detail::active_rt_slot();
    if (!rt) return;
    std::vector<const char *> ptrs;
    ptrs.reserve(sources.size());
    for (const auto &s : sources) ptrs.push_back(s.c_str());
    exact_refresh_many(rt, ptrs.empty() ? nullptr : ptrs.data(), ptrs.size());
}

class Refresher {
    exact_refresher *raw_ = nullptr;
public:
    Refresher() noexcept = default;
    explicit Refresher(exact_runtime *rt) noexcept
        : raw_(rt ? exact_refresher_new(rt) : nullptr) {}
    Refresher(const Refresher &o) noexcept
        : raw_(o.raw_ ? exact_refresher_clone(o.raw_) : nullptr) {}
    Refresher &operator=(const Refresher &o) noexcept {
        if (this != &o) {
            if (raw_) exact_refresher_free(raw_);
            raw_ = o.raw_ ? exact_refresher_clone(o.raw_) : nullptr;
        }
        return *this;
    }
    Refresher(Refresher &&o) noexcept : raw_(std::exchange(o.raw_, nullptr)) {}
    Refresher &operator=(Refresher &&o) noexcept {
        if (this != &o) {
            if (raw_) exact_refresher_free(raw_);
            raw_ = std::exchange(o.raw_, nullptr);
        }
        return *this;
    }
    ~Refresher() noexcept {
        if (raw_) { exact_refresher_free(raw_); raw_ = nullptr; }
    }

    void refresh(std::string_view source) const {
        if (!raw_) return;
        std::string s(source);
        exact_refresher_refresh(raw_, s.c_str());
    }
    void refresh_many(const std::vector<std::string> &sources) const {
        if (!raw_) return;
        std::vector<const char *> ptrs;
        ptrs.reserve(sources.size());
        for (const auto &s : sources) ptrs.push_back(s.c_str());
        exact_refresher_refresh_many(raw_, ptrs.empty() ? nullptr : ptrs.data(), ptrs.size());
    }
    void refresh_all() const noexcept {
        if (raw_) exact_refresher_refresh_all(raw_);
    }
    void wake() const noexcept {
        if (raw_) exact_refresher_wake(raw_);
    }
};

inline Refresher refresher() noexcept { return Refresher(detail::active_rt_slot()); }

class WakeGuard {
    exact_runtime *rt_ = nullptr;
    uint64_t sub_id_ = 0;
public:
    WakeGuard() noexcept = default;
    WakeGuard(exact_runtime *rt, uint64_t id) noexcept : rt_(rt), sub_id_(id) {}
    WakeGuard(const WakeGuard &) = delete;
    WakeGuard &operator=(const WakeGuard &) = delete;
    WakeGuard(WakeGuard &&o) noexcept
        : rt_(std::exchange(o.rt_, nullptr)), sub_id_(std::exchange(o.sub_id_, 0u)) {}
    WakeGuard &operator=(WakeGuard &&o) noexcept {
        if (this != &o) {
            cancel();
            rt_ = std::exchange(o.rt_, nullptr);
            sub_id_ = std::exchange(o.sub_id_, 0u);
        }
        return *this;
    }
    ~WakeGuard() noexcept { cancel(); }

    void cancel() noexcept {
        if (rt_ && sub_id_ != 0u) {
            exact_off_wake(rt_, sub_id_);
            rt_ = nullptr;
            sub_id_ = 0u;
        }
    }
};

template <class Fn> inline WakeGuard on_wake(Fn &&fn) {
    exact_runtime *rt = detail::active_rt_slot();
    if (!rt) return WakeGuard();
    using F = std::remove_cvref_t<Fn>;
    auto *box = new F(std::forward<Fn>(fn));
    uint64_t id = exact_on_wake(
        rt,
        [](exact_runtime *, void *ud) { (*static_cast<F *>(ud))(); },
        [](void *ud) { delete static_cast<F *>(ud); },
        box);
    return WakeGuard(rt, id);
}

} /* namespace exact */

#endif /* EXACT_STREAMS_HPP */
