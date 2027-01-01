/* Header-only C++20 SDK for compiled app code beside `app.contract` (LLP 1279 D1, D4, D6).
 *
 * Uses C++20 stackless coroutines (`co_await exact::http::get(..).send()`), RAII for tables and
 * calls, strict RFC 8259 JSON, and IBSL v1 zero-copy readers/builders. Uncaught C++ exceptions
 * never cross the C ABI; on native hosts they end the library like a Rust panic. */
#ifndef EXACT_APP_HPP
#define EXACT_APP_HPP

#include "exact_app.h"

#ifdef __wasm__
#include "exact_wasm_std.hpp"
#else
#include <algorithm>
#include <coroutine>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <optional>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <utility>
#include <variant>
#include <vector>
#endif

namespace exact {

struct Unit {};

struct Header {
    std::string name;
    std::string value;
};

enum class NetErrorKind : int {
    Other = EXACT_NET_ERR_OTHER,
    Timeout = EXACT_NET_ERR_TIMEOUT,
    NoConnection = EXACT_NET_ERR_NO_CONNECTION,
    NameNotFound = EXACT_NET_ERR_NAME_NOT_FOUND,
    Tls = EXACT_NET_ERR_TLS,
    RefusedByGrant = EXACT_NET_ERR_REFUSED_BY_GRANT,
    Cancelled = EXACT_NET_ERR_CANCELLED,
    HttpStatus = EXACT_NET_ERR_HTTP_STATUS,
    InvalidInput = EXACT_NET_ERR_INVALID_INPUT,
    Protocol = EXACT_NET_ERR_PROTOCOL,
    Unsent = EXACT_NET_ERR_UNSENT,
};

inline const char *net_error_kind_name(NetErrorKind k) noexcept {
    return exact_net_error_kind_name(static_cast<int>(k));
}

struct Error {
    std::string code_;
    std::string message_;
    NetErrorKind kind_ = NetErrorKind::Other;
    std::optional<uint16_t> status_{};
    std::vector<Header> headers_{};

    static Error code(std::string_view c, std::string_view m) {
        return Error{ std::string(c), std::string(m), NetErrorKind::Other, std::nullopt, {} };
    }
    static Error network(
        std::string_view c, NetErrorKind k, std::string_view m,
        std::optional<uint16_t> st = std::nullopt, std::vector<Header> hdrs = {}
    ) {
        return Error{ std::string(c), std::string(m), k, st, std::move(hdrs) };
    }
    static Error signed_out() { return code("E_SIGNED_OUT", "signed out"); }
    const std::string &code_str() const noexcept { return code_; }
    const std::string &message() const noexcept { return message_; }
    NetErrorKind kind() const noexcept { return kind_; }
    const char *kind_name() const noexcept { return net_error_kind_name(kind_); }
    std::optional<uint16_t> status() const noexcept { return status_; }
    const std::vector<Header> &headers() const noexcept { return headers_; }
    std::optional<std::string_view> header(std::string_view name) const noexcept {
        for (const auto &h : headers_) {
            if (h.name.size() != name.size()) continue;
            bool eq = true;
            for (size_t i = 0; i < name.size(); i++) {
                char a = h.name[i], b = name[i];
                if (a >= 'A' && a <= 'Z') a = static_cast<char>(a - 'A' + 'a');
                if (b >= 'A' && b <= 'Z') b = static_cast<char>(b - 'A' + 'a');
                if (a != b) { eq = false; break; }
            }
            if (eq) return std::string_view(h.value);
        }
        return std::nullopt;
    }
};

template <class T> class Result {
    bool ok_ = false;
    std::optional<T> val_;
    Error err_;
public:
    Result(T v) : ok_(true), val_(std::move(v)) {}
    Result(Error e) : ok_(false), err_(std::move(e)) {}
    static Result ok(T v) { return Result(std::move(v)); }
    static Result err(Error e) { return Result(std::move(e)); }
    bool is_ok() const noexcept { return ok_; }
    bool is_err() const noexcept { return !ok_; }
    explicit operator bool() const noexcept { return ok_; }
    T &value() { return *val_; }
    const T &value() const { return *val_; }
    T &operator*() { return *val_; }
    const T &operator*() const { return *val_; }
    T *operator->() { return &(*val_); }
    const T *operator->() const { return &(*val_); }
    T &&take_value() { return std::move(*val_); }
    const Error &error() const noexcept { return err_; }
    Error &&take_error() noexcept { return std::move(err_); }
};

template <> class Result<void> {
    bool ok_ = true;
    Error err_;
public:
    Result() : ok_(true) {}
    Result(Error e) : ok_(false), err_(std::move(e)) {}
    static Result ok() { return Result(); }
    static Result err(Error e) { return Result(std::move(e)); }
    bool is_ok() const noexcept { return ok_; }
    bool is_err() const noexcept { return !ok_; }
    explicit operator bool() const noexcept { return ok_; }
    const Error &error() const noexcept { return err_; }
    Error &&take_error() noexcept { return std::move(err_); }
};

/* --- Per-library C++ runtime state attached to exact_runtime::app --- */
namespace detail {

struct SpawnNode {
    SpawnNode *prev = nullptr;
    SpawnNode *next = nullptr;
    std::coroutine_handle<> coro{};
    void (*destroy_self)(SpawnNode *) = nullptr;
};

struct PendingTimeoutNode {
    PendingTimeoutNode *prev = nullptr;
    PendingTimeoutNode *next = nullptr;
    bool linked = false;
    void (*fire)(PendingTimeoutNode *) = nullptr;
};

struct CppRtState {
    exact_runtime *rt = nullptr;
    bool fatal = false;
    SpawnNode *spawns = nullptr;
    PendingTimeoutNode *pending_timeouts = nullptr;
    void *life_hub = nullptr;
    void *watch_hub = nullptr;
    void *user_app = nullptr;
    void (*destroy_app)(void *) = nullptr;

    void link_spawn(SpawnNode *n) noexcept {
        n->prev = nullptr;
        n->next = spawns;
        if (spawns) spawns->prev = n;
        spawns = n;
    }
    void unlink_spawn(SpawnNode *n) noexcept {
        if (n->prev) n->prev->next = n->next;
        else if (spawns == n) spawns = n->next;
        if (n->next) n->next->prev = n->prev;
        n->prev = nullptr;
        n->next = nullptr;
    }
    void link_timeout(PendingTimeoutNode *n) noexcept {
        if (n->linked) return;
        n->linked = true;
        n->prev = nullptr;
        n->next = pending_timeouts;
        if (pending_timeouts) pending_timeouts->prev = n;
        pending_timeouts = n;
    }
    void unlink_timeout(PendingTimeoutNode *n) noexcept {
        if (!n->linked) return;
        if (n->prev) n->prev->next = n->next;
        else if (pending_timeouts == n) pending_timeouts = n->next;
        if (n->next) n->next->prev = n->prev;
        n->prev = nullptr;
        n->next = nullptr;
        n->linked = false;
    }
    void drain_pending_timeouts() {
        while (pending_timeouts) {
            PendingTimeoutNode *n = pending_timeouts;
            unlink_timeout(n);
            if (n->fire) n->fire(n);
        }
    }
    void destroy_all_spawns() noexcept {
        while (pending_timeouts) unlink_timeout(pending_timeouts);
        while (spawns) {
            SpawnNode *n = spawns;
            unlink_spawn(n);
            auto h = n->coro;
            n->coro = nullptr;
            if (h) h.destroy();
            if (n->destroy_self) n->destroy_self(n);
        }
    }
};

/* Active runtime context during a single-threaded turn (not process-wide state: bound for the
 * duration of one turn call on the library's own thread, cleared on exit). */
inline exact_runtime *&active_rt_slot() noexcept {
#ifdef __wasm__
    static exact_runtime *slot = nullptr;
    return slot;
#else
    thread_local exact_runtime *slot = nullptr;
    return slot;
#endif
}

struct TurnScope {
    exact_runtime *prev;
    explicit TurnScope(exact_runtime *rt) noexcept : prev(active_rt_slot()) {
        active_rt_slot() = rt;
    }
    ~TurnScope() noexcept { active_rt_slot() = prev; }
};

inline CppRtState *cpp_state(exact_runtime *rt) noexcept {
    return rt ? static_cast<CppRtState *>(rt->app) : nullptr;
}

inline exact_str to_exact_str(std::string_view sv) noexcept {
    return exact_str_make_(sv.data(), sv.size());
}

inline std::string_view from_exact_str(exact_str s) noexcept {
    return std::string_view(s.data ? s.data : "", s.len);
}

inline std::string trim_copy(std::string_view sv) {
    exact_str t = exact_str_trim(to_exact_str(sv));
    return std::string(t.data, t.len);
}

} /* namespace detail */

inline bool after_failure() noexcept {
    exact_runtime *rt = detail::active_rt_slot();
    return rt ? exact_after_failure(rt) : false;
}

inline void reopen() noexcept {
    if (exact_runtime *rt = detail::active_rt_slot()) exact_reopen(rt);
}

/* --- Strict RFC 8259 JSON codecs (backed by exact_json.h) --- */
namespace json {

template <class T> struct Codec;

template <class T> Result<std::string> encode(const T &v) {
    exact_buf b;
    exact_buf_init(&b);
    exact_json_err err{};
    if (!Codec<T>::write(&b, v, &err)) {
        exact_buf_free(&b);
        return Error::code("E_JSON", err.message[0] ? err.message : "invalid JSON value");
    }
    std::string out(reinterpret_cast<const char *>(b.data), b.len);
    exact_buf_free(&b);
    return out;
}

template <class T> Result<T> decode(std::string_view text) {
    exact_json_r r{};
    exact_json_r_init(&r, reinterpret_cast<const uint8_t *>(text.data()), text.size());
    exact_json_path path{};
    exact_json_path_init(&path);
    exact_json_err err{};
    T out{};
    bool ok = Codec<T>::read(&r, &out, &path, &err) && exact_json_r_end(&r, &path, &err);
    if (!ok) {
        return Error::code("E_JSON", err.message[0] ? err.message : "invalid JSON");
    }
    return out;
}

template <> struct Codec<double> {
    static bool write(exact_buf *w, double v, exact_json_err *e) {
        return exact_json_write_f64(w, v, e);
    }
    static bool read(exact_json_r *r, double *out, exact_json_path *p, exact_json_err *e) {
        return exact_json_r_f64(r, out, p, e);
    }
};
template <> struct Codec<bool> {
    static bool write(exact_buf *w, bool v, exact_json_err *) {
        return exact_json_write_bool(w, v);
    }
    static bool read(exact_json_r *r, bool *out, exact_json_path *p, exact_json_err *e) {
        return exact_json_r_bool(r, out, p, e);
    }
};
template <> struct Codec<std::string> {
    static bool write(exact_buf *w, const std::string &v, exact_json_err *) {
        return exact_json_write_str(w, v.data(), v.size());
    }
    static bool read(exact_json_r *r, std::string *out, exact_json_path *p, exact_json_err *e) {
        exact_buf b; exact_buf_init(&b);
        if (!exact_json_r_string_buf(r, &b, p, e)) { exact_buf_free(&b); return false; }
        out->assign(reinterpret_cast<const char *>(b.data), b.len);
        exact_buf_free(&b);
        return true;
    }
};
template <> struct Codec<std::string_view> {
    static bool write(exact_buf *w, std::string_view v, exact_json_err *) {
        return exact_json_write_str(w, v.data(), v.size());
    }
};
template <> struct Codec<Unit> {
    static bool write(exact_buf *w, Unit, exact_json_err *) { return exact_json_write_null(w); }
    static bool read(exact_json_r *r, Unit *, exact_json_path *p, exact_json_err *e) {
        return exact_json_r_null(r, p, e);
    }
};
template <class T> struct Codec<std::optional<T>> {
    static bool write(exact_buf *w, const std::optional<T> &v, exact_json_err *e) {
        return v ? Codec<T>::write(w, *v, e) : exact_json_write_null(w);
    }
    static bool read(exact_json_r *r, std::optional<T> *out, exact_json_path *p, exact_json_err *e) {
        if (exact_json_r_peek(r) == 'n') {
            if (!exact_json_r_null(r, p, e)) return false;
            out->reset();
            return true;
        }
        T v{};
        if (!Codec<T>::read(r, &v, p, e)) return false;
        *out = std::move(v);
        return true;
    }
};
template <class T> struct Codec<std::vector<T>> {
    static bool write(exact_buf *w, const std::vector<T> &v, exact_json_err *e) {
        if (!exact_buf_push(w, '[')) return false;
        for (size_t i = 0; i < v.size(); i++) {
            if (i > 0 && !exact_buf_push(w, ',')) return false;
            if (!Codec<T>::write(w, v[i], e)) return false;
        }
        return exact_buf_push(w, ']');
    }
    static bool read(exact_json_r *r, std::vector<T> *out, exact_json_path *p, exact_json_err *e) {
        out->clear();
        if (!exact_json_r_open(r, '[', "array", p, e)) return false;
        if (exact_json_r_take(r, ']')) { exact_json_r_close(r); return true; }
        size_t idx = 0;
        for (;;) {
            exact_json_path_push_index(p, idx++);
            T item{};
            bool ok = Codec<T>::read(r, &item, p, e);
            exact_json_path_pop(p);
            if (!ok) { exact_json_r_close(r); return false; }
            out->push_back(std::move(item));
            if (exact_json_r_take(r, ',')) continue;
            if (exact_json_r_take(r, ']')) { exact_json_r_close(r); return true; }
            exact_json_set_err(e, p, "expected ',' or ']'");
            exact_json_r_close(r);
            return false;
        }
    }
};

} /* namespace json */

/* --- Plan value binary codecs (backed by exact_slab.h) --- */
namespace plan {

template <class T> struct Codec;

template <> struct Codec<double> {
    static bool write(exact_buf *w, double v) { return exact_val_w_f64(w, v); }
    static bool read(exact_val_r *r, double *out) { return exact_val_r_f64(r, out); }
};
template <> struct Codec<bool> {
    static bool write(exact_buf *w, bool v) { return exact_val_w_bool(w, v); }
    static bool read(exact_val_r *r, bool *out) { return exact_val_r_bool(r, out); }
};
template <> struct Codec<std::string> {
    static bool write(exact_buf *w, const std::string &v) {
        return exact_val_w_str(w, detail::to_exact_str(v));
    }
    static bool read(exact_val_r *r, std::string *out) {
        exact_str s{};
        if (!exact_val_r_str(r, &s)) return false;
        out->assign(s.data, s.len);
        return true;
    }
};
template <> struct Codec<Unit> {
    static bool write(exact_buf *w, Unit) { return exact_val_w_unit(w); }
    static bool read(exact_val_r *r, Unit *) { return exact_val_r_unit(r); }
};
template <class T> struct Codec<std::optional<T>> {
    static bool write(exact_buf *w, const std::optional<T> &v) {
        return v ? (exact_val_w_some(w) && Codec<T>::write(w, *v)) : exact_val_w_none(w);
    }
    static bool read(exact_val_r *r, std::optional<T> *out) {
        bool some = false;
        if (!exact_val_r_opt_tag(r, &some)) return false;
        if (!some) { out->reset(); return true; }
        T v{};
        if (!Codec<T>::read(r, &v)) return false;
        *out = std::move(v);
        return true;
    }
};
template <class T> struct Codec<std::vector<T>> {
    static bool write(exact_buf *w, const std::vector<T> &v) {
        if (!exact_val_w_list(w, static_cast<uint32_t>(v.size()))) return false;
        for (const auto &item : v) if (!Codec<T>::write(w, item)) return false;
        return true;
    }
    static bool read(exact_val_r *r, std::vector<T> *out) {
        uint32_t n = 0;
        if (!exact_val_r_list(r, &n)) return false;
        out->clear();
        out->reserve(n);
        for (uint32_t i = 0; i < n; i++) {
            T item{};
            if (!Codec<T>::read(r, &item)) return false;
            out->push_back(std::move(item));
        }
        return true;
    }
};

} /* namespace plan */

/* --- Zero-copy IBSL v1 RAII Tables, Rows, and TableBuilder --- */
template <class T> struct RowTraits;
template <class T> class Table;

template <class T> class Rows {
    const uint8_t *rows_ = nullptr;
    const uint8_t *pool_ = nullptr;
    size_t pool_len_ = 0;
    size_t len_ = 0;
public:
    using RowView = typename RowTraits<T>::RowView;
    Rows() noexcept = default;
    Rows(const uint8_t *rows, const uint8_t *pool, size_t pool_len, size_t len) noexcept
        : rows_(rows), pool_(pool), pool_len_(pool_len), len_(len) {}

    static bool open(const uint8_t *bytes, size_t total, Rows *out) noexcept {
        exact_slab_header h{};
        if (!exact_slab_header_open(
                bytes, total, total,
                RowTraits<T>::schema_id, RowTraits<T>::stride, RowTraits<T>::has_null_mask, &h)) {
            return false;
        }
        *out = Rows(
            bytes + h.rows_offset,
            bytes + h.pool_offset,
            h.pool_end - h.pool_offset,
            h.row_count);
        return true;
    }

    size_t size() const noexcept { return len_; }
    bool empty() const noexcept { return len_ == 0; }
    RowView operator[](size_t i) const noexcept {
        if (i >= len_) abort();
        return RowView{ rows_ + i * RowTraits<T>::stride, pool_, pool_len_ };
    }

    struct Iterator {
        const Rows *owner;
        size_t idx;
        RowView operator*() const noexcept { return (*owner)[idx]; }
        Iterator &operator++() noexcept { idx++; return *this; }
        bool operator!=(const Iterator &o) const noexcept { return idx != o.idx; }
        bool operator==(const Iterator &o) const noexcept { return idx == o.idx; }
    };
    Iterator begin() const noexcept { return { this, 0 }; }
    Iterator end() const noexcept { return { this, len_ }; }

    std::vector<T> to_vec() const {
        std::vector<T> out;
        out.reserve(len_);
        for (size_t i = 0; i < len_; i++) out.push_back(RowTraits<T>::to_owned((*this)[i]));
        return out;
    }
};

template <class T> class TableBuilder {
    exact_slab_builder b_{};
public:
    explicit TableBuilder(size_t capacity = 0) {
        exact_slab_builder_init(
            &b_, RowTraits<T>::schema_id, RowTraits<T>::stride, RowTraits<T>::has_null_mask, capacity);
    }
    TableBuilder(const TableBuilder &) = delete;
    TableBuilder &operator=(const TableBuilder &) = delete;
    TableBuilder(TableBuilder &&o) noexcept : b_(o.b_) {
        exact_buf_init(&o.b_.rows);
        exact_buf_init(&o.b_.pool);
        o.b_.row_count = 0;
    }
    ~TableBuilder() noexcept { exact_slab_builder_free(&b_); }

    bool push(const T &row) {
        uint8_t *slot = exact_slab_builder_begin_row(&b_);
        if (!slot) return false;
        if (!RowTraits<T>::write_row(&b_, slot, row)) {
            b_.rows.len -= b_.stride;
            b_.row_count--;
            return false;
        }
        return true;
    }
    size_t size() const noexcept { return b_.row_count; }
    Result<Table<T>> finish();
};

template <class T> class Table {
    exact_table_ref_ ref_{ nullptr, nullptr };
public:
    using RowView = typename RowTraits<T>::RowView;
    Table() noexcept = default;
    explicit Table(exact_table_ref_ ref) noexcept : ref_(ref) {}
    Table(const Table &o) noexcept : ref_(exact_table_ref_retain_(o.ref_)) {}
    Table(Table &&o) noexcept : ref_(o.ref_) {
        o.ref_.owned = nullptr;
        o.ref_.held = nullptr;
    }
    ~Table() noexcept { exact_table_ref_release_(&ref_); }
    Table &operator=(const Table &o) noexcept {
        if (this != &o) {
            exact_table_ref_ next = exact_table_ref_retain_(o.ref_);
            exact_table_ref_release_(&ref_);
            ref_ = next;
        }
        return *this;
    }
    Table &operator=(Table &&o) noexcept {
        if (this != &o) {
            exact_table_ref_release_(&ref_);
            ref_ = o.ref_;
            o.ref_.owned = nullptr;
            o.ref_.held = nullptr;
        }
        return *this;
    }

    explicit operator bool() const noexcept { return ref_.owned != nullptr || ref_.held != nullptr; }

    static Result<Table<T>> try_from_vec(const std::vector<T> &items) {
        TableBuilder<T> b(items.size());
        for (const auto &item : items) {
            if (!b.push(item)) return Error::code("E_TABLE", "failed to encode table row");
        }
        return b.finish();
    }

    static bool from_direct(const exact_view *v, Table<T> *out) noexcept {
        exact_slab_buf_ *buf = exact_slab_buf_from_direct_(
            v, RowTraits<T>::schema_id, RowTraits<T>::stride, RowTraits<T>::has_null_mask);
        if (!buf) return false;
        *out = Table<T>(exact_table_ref_from_owned_(buf));
        return true;
    }

    bool into_direct_view(exact_view *out) noexcept {
        return exact_table_ref_into_direct_view_(
            &ref_, RowTraits<T>::schema_id, RowTraits<T>::stride, RowTraits<T>::has_null_mask, out);
    }

    exact_table_ref_ raw_ref() const noexcept { return ref_; }
    exact_bytes raw_bytes() const noexcept { return exact_table_ref_bytes_(ref_); }
    const uint8_t *data_ptr() const noexcept { return raw_bytes().data; }
    size_t byte_len() const noexcept { return raw_bytes().length; }

    Rows<T> rows() const noexcept {
        Rows<T> out;
        exact_bytes b = exact_table_ref_bytes_(ref_);
        if (b.length == 0 || !b.data) return out;
        if (!Rows<T>::open(b.data, b.length, &out)) abort();
        return out;
    }
    template <class Fn> auto rows(Fn &&fn) const { return fn(rows()); }
    size_t size() const noexcept { return rows().size(); }
    bool empty() const noexcept { return rows().empty(); }
    RowView operator[](size_t i) const noexcept { return rows()[i]; }
    std::vector<T> to_vec() const { return rows().to_vec(); }
};

template <class T> inline Result<Table<T>> TableBuilder<T>::finish() {
    exact_slab_buf_ *buf = exact_slab_buf_finish_(&b_);
    if (!buf) {
        return Error::code("E_TABLE", "failed to encode IBSL v1 table");
    }
    return Table<T>(exact_table_ref_from_owned_(buf));
}

namespace json {
template <class T> struct Codec<Table<T>> {
    static bool write(exact_buf *w, const Table<T> &t, exact_json_err *e) {
        auto r = t.rows();
        if (!exact_buf_push(w, '[')) return false;
        for (size_t i = 0; i < r.size(); i++) {
            if (i > 0 && !exact_buf_push(w, ',')) return false;
            T item = RowTraits<T>::to_owned(r[i]);
            if (!Codec<T>::write(w, item, e)) return false;
        }
        return exact_buf_push(w, ']');
    }
    static bool read(exact_json_r *r, Table<T> *out, exact_json_path *p, exact_json_err *e) {
        TableBuilder<T> b;
        if (!exact_json_r_open(r, '[', "array", p, e)) return false;
        if (!exact_json_r_take(r, ']')) {
            size_t idx = 0;
            for (;;) {
                exact_json_path_push_index(p, idx++);
                T item{};
                bool ok = Codec<T>::read(r, &item, p, e);
                exact_json_path_pop(p);
                if (!ok) { exact_json_r_close(r); return false; }
                if (!b.push(item)) {
                    exact_json_set_err(e, p, "failed to encode table row");
                    exact_json_r_close(r);
                    return false;
                }
                if (exact_json_r_take(r, ',')) continue;
                if (exact_json_r_take(r, ']')) break;
                exact_json_set_err(e, p, "expected ',' or ']'");
                exact_json_r_close(r);
                return false;
            }
        }
        exact_json_r_close(r);
        auto built = b.finish();
        if (!built) {
            exact_json_set_err(e, p, built.error().message().c_str());
            return false;
        }
        *out = built.take_value();
        return true;
    }
};
} /* namespace json */

/* --- C++20 Task<T> coroutine runtime & awaitables --- */
template <class T = void> class Task;

namespace detail {

struct PromiseBase {
    exact_runtime *rt = nullptr;
    uint64_t call_id = EXACT_SESSION;
    std::coroutine_handle<> continuation{};
    PromiseBase *propagate_to = nullptr;
    std::coroutine_handle<> (*on_done)(void *) = nullptr;
    void *done_ctx = nullptr;
    std::optional<Error> error{};
    bool fatal = false;

    void mark_fatal() noexcept {
        fatal = true;
        if (auto *st = cpp_state(rt)) st->fatal = true;
    }
    std::coroutine_handle<> complete_or_propagate() noexcept {
        if (on_done) {
            auto fn = on_done;
            void *ctx = done_ctx;
            on_done = nullptr;
            return fn(ctx);
        }
        if ((error || fatal) && propagate_to) {
            if (fatal) propagate_to->mark_fatal();
            else propagate_to->error = std::move(*error);
            return propagate_to->complete_or_propagate();
        }
        if (continuation) return continuation;
        return std::noop_coroutine();
    }
    void unhandled_exception() noexcept {
#ifdef __cpp_exceptions
        mark_fatal();
#endif
    }
    std::suspend_always initial_suspend() noexcept { return {}; }
    struct FinalAwaiter {
        bool await_ready() const noexcept { return false; }
        template <class P>
        std::coroutine_handle<> await_suspend(std::coroutine_handle<P> h) noexcept {
            return h.promise().complete_or_propagate();
        }
        void await_resume() const noexcept {}
    };
    FinalAwaiter final_suspend() noexcept { return {}; }
};

template <class U> struct ResultAwaiter {
    Result<U> res;
    PromiseBase *parent = nullptr;
    bool await_ready() const noexcept { return res.is_ok(); }
    std::coroutine_handle<> await_suspend(std::coroutine_handle<>) noexcept {
        parent->error = res.take_error();
        return parent->complete_or_propagate();
    }
    U await_resume() { return res.take_value(); }
};

template <> struct ResultAwaiter<void> {
    Result<void> res;
    PromiseBase *parent = nullptr;
    bool await_ready() const noexcept { return res.is_ok(); }
    std::coroutine_handle<> await_suspend(std::coroutine_handle<>) noexcept {
        parent->error = res.take_error();
        return parent->complete_or_propagate();
    }
    void await_resume() {}
};

struct ErrorAwaiter {
    Error err;
    PromiseBase *parent = nullptr;
    bool await_ready() const noexcept { return false; }
    std::coroutine_handle<> await_suspend(std::coroutine_handle<>) noexcept {
        parent->error = std::move(err);
        return parent->complete_or_propagate();
    }
    void await_resume() {}
};

template <class A> struct ContextualAwaitable {
    A inner;
    PromiseBase *parent;
    bool await_ready() const noexcept { return inner.await_ready(); }
    auto await_suspend(std::coroutine_handle<> h) {
        return inner.await_suspend(h, parent);
    }
    auto await_resume() { return inner.await_resume(); }
};

template <class T> struct Promise : PromiseBase {
    std::optional<T> value{};

    Task<T> get_return_object() noexcept;
    void return_value(T v) { value = std::move(v); }
    void return_value(Error e) { error = std::move(e); }

    template <class U> ResultAwaiter<U> await_transform(Result<U> r) noexcept {
        return { std::move(r), this };
    }
    ErrorAwaiter await_transform(Error e) noexcept {
        return { std::move(e), this };
    }
    template <class A> auto await_transform(A &&a) {
        using D = std::remove_cvref_t<A>;
        if constexpr (requires { a.await_suspend(std::coroutine_handle<>{}, static_cast<PromiseBase *>(nullptr)); }) {
            return ContextualAwaitable<D>{ std::forward<A>(a), this };
        } else {
            return std::forward<A>(a);
        }
    }
};

template <> struct Promise<void> : PromiseBase {
    Task<void> get_return_object() noexcept;
    void return_void() noexcept {}

    template <class U> ResultAwaiter<U> await_transform(Result<U> r) noexcept {
        return { std::move(r), this };
    }
    ErrorAwaiter await_transform(Error e) noexcept {
        return { std::move(e), this };
    }
    template <class A> auto await_transform(A &&a) {
        using D = std::remove_cvref_t<A>;
        if constexpr (requires { a.await_suspend(std::coroutine_handle<>{}, static_cast<PromiseBase *>(nullptr)); }) {
            return ContextualAwaitable<D>{ std::forward<A>(a), this };
        } else {
            return std::forward<A>(a);
        }
    }
};

} /* namespace detail */

template <class T> class Task {
public:
    using promise_type = detail::Promise<T>;
    using handle_type = std::coroutine_handle<promise_type>;
private:
    handle_type h_{};
public:
    Task() noexcept = default;
    explicit Task(handle_type h) noexcept : h_(h) {}
    Task(const Task &) = delete;
    Task &operator=(const Task &) = delete;
    Task(Task &&o) noexcept : h_(std::exchange(o.h_, nullptr)) {}
    Task &operator=(Task &&o) noexcept {
        if (this != &o) {
            if (h_) h_.destroy();
            h_ = std::exchange(o.h_, nullptr);
        }
        return *this;
    }
    ~Task() noexcept { if (h_) h_.destroy(); }

    handle_type raw_handle() const noexcept { return h_; }
    handle_type release_handle() noexcept { return std::exchange(h_, nullptr); }

    bool await_ready() const noexcept { return false; }
    std::coroutine_handle<> await_suspend(
        std::coroutine_handle<> caller, detail::PromiseBase *parent
    ) noexcept {
        auto &p = h_.promise();
        p.rt = parent->rt;
        p.call_id = parent->call_id;
        p.continuation = caller;
        p.propagate_to = parent;
        return h_;
    }
    T await_resume() {
        if constexpr (!std::is_void_v<T>) return std::move(*h_.promise().value);
    }
};

template <class T> struct TryTaskAwaitable {
    Task<T> task;
    bool await_ready() const noexcept { return false; }
    std::coroutine_handle<> await_suspend(
        std::coroutine_handle<> caller, detail::PromiseBase *parent
    ) noexcept {
        auto &p = task.raw_handle().promise();
        p.rt = parent->rt;
        p.call_id = parent->call_id;
        p.continuation = caller;
        p.propagate_to = nullptr;
        return task.raw_handle();
    }
    Result<T> await_resume() {
        auto &p = task.raw_handle().promise();
        if (p.error) return Result<T>::err(std::move(*p.error));
        if constexpr (std::is_void_v<T>) return Result<void>::ok();
        else return Result<T>::ok(std::move(*p.value));
    }
};

template <class T> TryTaskAwaitable<T> try_(Task<T> task) noexcept {
    return TryTaskAwaitable<T>{ std::move(task) };
}

namespace detail {
template <class T> Task<T> Promise<T>::get_return_object() noexcept {
    return Task<T>(std::coroutine_handle<Promise<T>>::from_promise(*this));
}
inline Task<void> Promise<void>::get_return_object() noexcept {
    return Task<void>(std::coroutine_handle<Promise<void>>::from_promise(*this));
}
} /* namespace detail */

/* --- HTTP client (`co_await exact::http::get(url).send()`) --- */
namespace http {

using Header = exact::Header;
using ErrorKind = exact::NetErrorKind;

struct Reply {
    uint16_t status = 0;
    std::vector<Header> headers;
    std::vector<uint8_t> body;

    std::optional<std::string_view> header(std::string_view name) const noexcept {
        for (const auto &h : headers) {
            if (h.name.size() != name.size()) continue;
            bool eq = true;
            for (size_t i = 0; i < name.size(); i++) {
                char a = h.name[i], b = name[i];
                if (a >= 'A' && a <= 'Z') a = static_cast<char>(a - 'A' + 'a');
                if (b >= 'A' && b <= 'Z') b = static_cast<char>(b - 'A' + 'a');
                if (a != b) { eq = false; break; }
            }
            if (eq) return std::string_view(h.value);
        }
        return std::nullopt;
    }
    std::string_view text() const noexcept {
        return std::string_view(reinterpret_cast<const char *>(body.data()), body.size());
    }
    template <class T> Result<T> try_json() const { return json::decode<T>(text()); }
    template <class T> Result<T> json() const { return json::decode<T>(text()); }
};

class Request;
namespace detail_net {
struct BodyChannelState;
struct StreamState;
uint64_t start_stream(
    exact_runtime *, uint64_t, Request &, int, const char *, StreamState *);
}
class BodyStream;
struct SendAwaiter;
struct TrySendAwaiter;
struct OpenAwaiter;
struct SaveToFileAwaiter;
struct HttpAwaitable;

struct Progress {
    bool upload = false;
    uint64_t bytes_done = 0;
    std::optional<uint64_t> bytes_total;
};

struct ProgressCb {
    void (*call)(void *, const Progress &) = nullptr;
    void (*destroy)(void *) = nullptr;
    void *ctx = nullptr;

    ProgressCb() noexcept = default;
    ProgressCb(const ProgressCb &) = delete;
    ProgressCb &operator=(const ProgressCb &) = delete;
    ProgressCb(ProgressCb &&o) noexcept
        : call(std::exchange(o.call, nullptr)),
          destroy(std::exchange(o.destroy, nullptr)),
          ctx(std::exchange(o.ctx, nullptr)) {}
    ProgressCb &operator=(ProgressCb &&o) noexcept {
        if (this != &o) {
            reset();
            call = std::exchange(o.call, nullptr);
            destroy = std::exchange(o.destroy, nullptr);
            ctx = std::exchange(o.ctx, nullptr);
        }
        return *this;
    }
    ~ProgressCb() noexcept { reset(); }
    void reset() noexcept {
        if (destroy && ctx) destroy(ctx);
        call = nullptr;
        destroy = nullptr;
        ctx = nullptr;
    }
    explicit operator bool() const noexcept { return call != nullptr; }
    void invoke(const Progress &p) const { if (call) call(ctx, p); }

    template <class Fn> static ProgressCb make(Fn &&fn) {
        using F = std::remove_cvref_t<Fn>;
        ProgressCb out;
        out.ctx = new F(std::forward<Fn>(fn));
        out.call = [](void *c, const Progress &p) { (*static_cast<F *>(c))(p); };
        out.destroy = [](void *c) { delete static_cast<F *>(c); };
        return out;
    }
};

class Request {
    std::string method_;
    std::string url_;
    std::vector<Header> headers_;
    std::vector<uint8_t> body_;
    bool has_body_ = false;
    int body_kind_ = EXACT_HTTP_BODY_NONE;
    bool has_stream_len_ = false;
    uint64_t stream_len_ = 0;
    std::string body_file_path_;
    uint64_t body_file_start_ = 0;
    bool has_body_file_len_ = false;
    uint64_t body_file_len_ = 0;
    detail_net::BodyChannelState *body_stream_ = nullptr;
    ProgressCb progress_cb_{};
    bool has_timeout_ = false;
    uint64_t timeout_ms_ = 0;
    std::optional<Error> build_err_;
    friend struct HttpAwaitable;
    friend struct OpenAwaiter;
    friend struct SaveToFileAwaiter;
    friend uint64_t detail_net::start_stream(
        exact_runtime *, uint64_t, Request &, int, const char *,
        detail_net::StreamState *);

public:
    Request(std::string method, std::string url)
        : method_(std::move(method)), url_(std::move(url)) {}
    Request(const Request &) = delete;
    Request &operator=(const Request &) = delete;
    Request(Request &&o) noexcept
        : method_(std::move(o.method_)), url_(std::move(o.url_)),
          headers_(std::move(o.headers_)), body_(std::move(o.body_)),
          has_body_(o.has_body_), body_kind_(o.body_kind_),
          has_stream_len_(o.has_stream_len_), stream_len_(o.stream_len_),
          body_file_path_(std::move(o.body_file_path_)),
          body_file_start_(o.body_file_start_),
          has_body_file_len_(o.has_body_file_len_),
          body_file_len_(o.body_file_len_),
          body_stream_(std::exchange(o.body_stream_, nullptr)),
          progress_cb_(std::move(o.progress_cb_)),
          has_timeout_(o.has_timeout_), timeout_ms_(o.timeout_ms_),
          build_err_(std::move(o.build_err_)) {}
    ~Request() noexcept;

    Request &&header(std::string_view name, std::string_view value) && {
        headers_.push_back(Header{ std::string(name), std::string(value) });
        return std::move(*this);
    }
    Request &&bearer(std::string_view token) && {
        std::string v = "Bearer ";
        v.append(token.data(), token.size());
        headers_.push_back(Header{ "Authorization", std::move(v) });
        return std::move(*this);
    }
    Request &&body(std::string_view bytes) && {
        body_ = std::vector<uint8_t>(
            reinterpret_cast<const uint8_t *>(bytes.data()),
            reinterpret_cast<const uint8_t *>(bytes.data()) + bytes.size());
        has_body_ = true;
        body_kind_ = EXACT_HTTP_BODY_BYTES;
        return std::move(*this);
    }
    Request &&body(const std::vector<uint8_t> &bytes) && {
        body_ = bytes;
        has_body_ = true;
        body_kind_ = EXACT_HTTP_BODY_BYTES;
        return std::move(*this);
    }
    Request &&body_file(std::string_view path) && {
        body_file_path_ = std::string(path);
        body_file_start_ = 0;
        has_body_file_len_ = false;
        body_file_len_ = 0;
        has_body_ = false;
        body_kind_ = EXACT_HTTP_BODY_FILE;
        return std::move(*this);
    }
    Request &&body_file_range(std::string_view path, uint64_t start, uint64_t len) && {
        body_file_path_ = std::string(path);
        body_file_start_ = start;
        has_body_file_len_ = true;
        body_file_len_ = len;
        has_body_ = false;
        body_kind_ = EXACT_HTTP_BODY_FILE;
        return std::move(*this);
    }
    Request &&body_stream(BodyStream stream) &&;
    Request &&body_stream(BodyStream stream, uint64_t length) &&;
    template <class Fn> Request &&on_progress(Fn &&fn) && {
        progress_cb_ = ProgressCb::make(std::forward<Fn>(fn));
        return std::move(*this);
    }
    template <class T> Request &&json(const T &v) && {
        auto enc = exact::json::encode(v);
        if (!enc) {
            build_err_ = enc.take_error();
            return std::move(*this);
        }
        bool has_ct = false;
        for (const auto &h : headers_) {
            if (h.name.size() == 12u) {
                const char *ct = "content-type";
                bool eq = true;
                for (size_t i = 0; i < 12u; i++) {
                    char a = (h.name[i] >= 'A' && h.name[i] <= 'Z')
                        ? static_cast<char>(h.name[i] - 'A' + 'a') : h.name[i];
                    if (a != ct[i]) { eq = false; break; }
                }
                if (eq) { has_ct = true; break; }
            }
        }
        if (!has_ct) headers_.push_back(Header{ "Content-Type", "application/json" });
        const std::string &s = enc.value();
        body_ = std::vector<uint8_t>(
            reinterpret_cast<const uint8_t *>(s.data()),
            reinterpret_cast<const uint8_t *>(s.data()) + s.size());
        has_body_ = true;
        body_kind_ = EXACT_HTTP_BODY_BYTES;
        return std::move(*this);
    }
    Request &&timeout_ms(uint64_t ms) && {
        has_timeout_ = true;
        timeout_ms_ = ms > 0 ? ms : 1u;
        return std::move(*this);
    }
    Request &&no_timeout() && {
        has_timeout_ = true;
        timeout_ms_ = 0;
        return std::move(*this);
    }

    SendAwaiter send() &&;
    TrySendAwaiter try_send() &&;
    OpenAwaiter open() &&;
    SaveToFileAwaiter save_to_file(std::string_view path) &&;
};

inline Request request(std::string_view method, std::string_view url) {
    return Request(std::string(method), std::string(url));
}
inline Request get(std::string_view url) { return request("GET", url); }
inline Request post(std::string_view url) { return request("POST", url); }
inline Request put(std::string_view url) { return request("PUT", url); }
inline Request patch(std::string_view url) { return request("PATCH", url); }
inline Request del(std::string_view url) { return request("DELETE", url); }

} /* namespace http */

/* --- Structured concurrency (`join`, `join_all`) and session work (`spawn`) --- */
template <class T> struct JoinAllBase {
    std::vector<Task<T>> tasks;
    bool unwrap_error = true;
    detail::PromiseBase *parent = nullptr;
    std::coroutine_handle<> caller{};
    size_t remaining = 0;
    bool launching = false;

    bool await_ready() const noexcept { return tasks.empty(); }
    std::coroutine_handle<> await_suspend(std::coroutine_handle<> h, detail::PromiseBase *p) {
        parent = p;
        caller = h;
        remaining = tasks.size();
        launching = true;
        for (auto &t : tasks) {
            auto &pr = t.raw_handle().promise();
            pr.rt = p->rt;
            pr.call_id = p->call_id;
            pr.on_done = &JoinAllBase::on_child_done;
            pr.done_ctx = this;
            t.raw_handle().resume();
        }
        launching = false;
        if (remaining > 0) return std::noop_coroutine();
        return finish_or_resume_();
    }
    std::coroutine_handle<> finish_or_resume_() noexcept {
        if (unwrap_error) {
            for (auto &t : tasks) {
                auto &pr = t.raw_handle().promise();
                if (pr.fatal) {
                    parent->mark_fatal();
                    return parent->complete_or_propagate();
                }
                if (pr.error) {
                    parent->error = std::move(*pr.error);
                    return parent->complete_or_propagate();
                }
            }
        }
        return caller;
    }
    static std::coroutine_handle<> on_child_done(void *ud) {
        auto *self = static_cast<JoinAllBase *>(ud);
        self->remaining--;
        if (self->remaining == 0 && !self->launching) {
            return self->finish_or_resume_();
        }
        return std::noop_coroutine();
    }
};

template <class T> struct JoinAllAwaitable : JoinAllBase<T> {
    std::vector<T> await_resume() {
        std::vector<T> out;
        out.reserve(this->tasks.size());
        for (auto &t : this->tasks) out.push_back(std::move(*t.raw_handle().promise().value));
        return out;
    }
};

template <class T> struct TryJoinAllAwaitable : JoinAllBase<T> {
    Result<std::vector<T>> await_resume() {
        std::vector<T> out;
        out.reserve(this->tasks.size());
        for (auto &t : this->tasks) {
            auto &pr = t.raw_handle().promise();
            if (pr.fatal) {
                this->parent->mark_fatal();
                return Error::code("E_PANIC", "uncaught C++ exception");
            }
            if (pr.error) return std::move(*pr.error);
            out.push_back(std::move(*pr.value));
        }
        return out;
    }
};

template <class T> JoinAllAwaitable<T> join_all(std::vector<Task<T>> tasks) {
    return JoinAllAwaitable<T>{ { std::move(tasks), true } };
}
template <class T> TryJoinAllAwaitable<T> try_join_all(std::vector<Task<T>> tasks) {
    return TryJoinAllAwaitable<T>{ { std::move(tasks), false } };
}

template <class A, class B> struct JoinPairAwaitable {
    Task<A> first;
    Task<B> second;
    detail::PromiseBase *parent = nullptr;
    std::coroutine_handle<> caller{};
    size_t remaining = 2;
    bool launching = false;

    bool await_ready() const noexcept { return false; }
    std::coroutine_handle<> await_suspend(std::coroutine_handle<> h, detail::PromiseBase *p) {
        parent = p;
        caller = h;
        remaining = 2;
        launching = true;
        auto start = [&](auto &t) {
            auto &pr = t.raw_handle().promise();
            pr.rt = p->rt;
            pr.call_id = p->call_id;
            pr.on_done = &JoinPairAwaitable::on_child_done;
            pr.done_ctx = this;
            t.raw_handle().resume();
        };
        start(first);
        start(second);
        launching = false;
        if (remaining > 0) return std::noop_coroutine();
        return finish_or_resume_();
    }
    std::coroutine_handle<> finish_or_resume_() noexcept {
        auto &pa = first.raw_handle().promise();
        auto &pb = second.raw_handle().promise();
        if (pa.fatal || pb.fatal) {
            parent->mark_fatal();
            return parent->complete_or_propagate();
        }
        if (pa.error) { parent->error = std::move(*pa.error); return parent->complete_or_propagate(); }
        if (pb.error) { parent->error = std::move(*pb.error); return parent->complete_or_propagate(); }
        return caller;
    }
    static std::coroutine_handle<> on_child_done(void *ud) {
        auto *self = static_cast<JoinPairAwaitable *>(ud);
        self->remaining--;
        if (self->remaining == 0 && !self->launching) {
            return self->finish_or_resume_();
        }
        return std::noop_coroutine();
    }
    std::tuple<A, B> await_resume() {
        return std::tuple<A, B>(
            std::move(*first.raw_handle().promise().value),
            std::move(*second.raw_handle().promise().value));
    }
};

template <class A, class B> JoinPairAwaitable<A, B> join(Task<A> a, Task<B> b) {
    return JoinPairAwaitable<A, B>{ std::move(a), std::move(b) };
}

inline void spawn(Task<void> task) {
    exact_runtime *rt = detail::active_rt_slot();
    auto *st = detail::cpp_state(rt);
    if (!rt || !st) return;
    struct Driver {
        detail::SpawnNode node;
        detail::CppRtState *st;
        static void destroy_node(detail::SpawnNode *n) {
            delete reinterpret_cast<Driver *>(n);
        }
        static std::coroutine_handle<> on_done(void *ud) {
            auto *d = static_cast<Driver *>(ud);
            d->st->unlink_spawn(&d->node);
            auto h = d->node.coro;
            d->node.coro = nullptr;
            if (h) h.destroy();
            delete d;
            return std::noop_coroutine();
        }
    };
    auto *d = new Driver{ {}, st };
    d->node.destroy_self = &Driver::destroy_node;
    auto h = task.release_handle();
    d->node.coro = h;
    st->link_spawn(&d->node);
    auto &p = h.promise();
    p.rt = rt;
    p.call_id = EXACT_SESSION;
    p.on_done = &Driver::on_done;
    p.done_ctx = d;
    h.resume();
}

/* --- Internal call driver & C ABI barrier used by generated `exact_types.hpp` --- */
namespace detail {

template <class T> struct IsTable { static constexpr bool value = false; };
template <class T> struct IsTable<Table<T>> { static constexpr bool value = true; };

template <class R> struct CallDriver {
    exact_call *call;
    Task<R> task;
    bool finished = false;

    static std::coroutine_handle<> on_done(void *ud) {
        auto *d = static_cast<CallDriver *>(ud);
        auto &p = d->task.raw_handle().promise();
        if (p.fatal) {
            if (auto *st = cpp_state(p.rt)) st->fatal = true;
            return std::noop_coroutine();
        }
        d->finished = true;
        if (p.error) {
            exact_fail_str(d->call, to_exact_str(p.error->code_str()), to_exact_str(p.error->message()));
        } else if constexpr (IsTable<R>::value) {
            exact_answer_table_(d->call, p.value->raw_ref());
        } else {
            exact_buf b;
            exact_buf_init(&b);
            if constexpr (std::is_void_v<R>) {
                exact_val_w_unit(&b);
            } else {
                plan::Codec<R>::write(&b, *p.value);
            }
            exact_answer_encoded_(d->call, b.data, b.len);
            exact_buf_free(&b);
        }
        delete d;
        return std::noop_coroutine();
    }
    static void on_drop(void *ud) {
        auto *d = static_cast<CallDriver *>(ud);
        if (!d->finished) delete d;
    }
};

template <class R> void run_call_task(exact_call *call, Task<R> task) {
    auto *d = new CallDriver<R>{ call, std::move(task), false };
    exact_call_on_drop(call, &CallDriver<R>::on_drop, d);
    auto &p = d->task.raw_handle().promise();
    p.rt = call->rt;
    p.call_id = call->id;
    p.on_done = &CallDriver<R>::on_done;
    p.done_ctx = d;
    d->task.raw_handle().resume();
}

template <class App> void cpp_app_open(void *raw_state, exact_runtime *rt) {
    auto *st = static_cast<CppRtState *>(raw_state);
    st->rt = rt;
    st->fatal = false;
    st->spawns = nullptr;
    st->user_app = new App();
    st->destroy_app = [](void *p) { delete static_cast<App *>(p); };
}

inline void cpp_app_close(void *raw_state) noexcept {
    auto *st = static_cast<CppRtState *>(raw_state);
    if (!st) return;
    st->destroy_all_spawns();
    if (st->user_app && st->destroy_app) {
        st->destroy_app(st->user_app);
        st->user_app = nullptr;
    }
}

inline void cpp_post_events(void *raw_state, exact_runtime *) {
    if (auto *st = static_cast<CppRtState *>(raw_state)) {
        st->drain_pending_timeouts();
    }
}

inline void *guarded_open(const exact_host *host, exact_hooks_ hooks) noexcept {
    if (!hooks.post_events) hooks.post_events = &cpp_post_events;
#ifdef __cpp_exceptions
    try { return exact_rt_open_(host, hooks); } catch (...) { return nullptr; }
#else
    return exact_rt_open_(host, hooks);
#endif
}

inline int32_t guarded_turn(void *raw, const exact_batch *events, exact_batch *work) noexcept {
    auto *rt = static_cast<exact_runtime *>(raw);
    TurnScope scope(rt);
#ifdef __cpp_exceptions
    try {
        int32_t rc = exact_rt_turn_(raw, events, work);
        if (rc != 0) return rc;
        auto *st = cpp_state(rt);
        return (st && st->fatal) ? 1 : 0;
    } catch (...) {
        return 1;
    }
#else
    int32_t rc = exact_rt_turn_(raw, events, work);
    if (rc != 0) return rc;
    auto *st = cpp_state(rt);
    return (st && st->fatal) ? 1 : 0;
#endif
}

inline void guarded_release(void *raw) noexcept {
#ifdef __cpp_exceptions
    try { exact_rt_release_(raw); } catch (...) {}
#else
    exact_rt_release_(raw);
#endif
}

inline void guarded_close(void *raw) noexcept {
    auto *rt = static_cast<exact_runtime *>(raw);
    TurnScope scope(rt);
#ifdef __cpp_exceptions
    try { exact_rt_close_(raw); } catch (...) {}
#else
    exact_rt_close_(raw);
#endif
}

} /* namespace detail */

} /* namespace exact */

template <class Fn> inline int32_t exact_cpp_try_direct_(Fn &&fn) noexcept {
#ifdef __cpp_exceptions
    try { return fn(); } catch (...) { return EXACT_ERR_PANIC; }
#else
    return fn();
#endif
}

#ifdef __wasm__
#define EXACT_CPP_WASM_DIRECT_(CFN, EXPORT_STR, WRAP_FN)                                          \
    extern "C" __attribute__((export_name(EXPORT_STR)))                                           \
    int32_t exact_wasm_fn_##CFN(const exact_direct_arg *args, void *out) {                        \
        return (WRAP_FN)(args, out);                                                              \
    }
#else
#define EXACT_CPP_WASM_DIRECT_(CFN, EXPORT_STR, WRAP_FN)
#endif

#define EXACT_EMIT_LIBRARY_CPP_(OPEN_FN, TURN_FN, RELEASE_FN, CLOSE_FN, SRCS, NSRCS, FNNAMES, FNDIGESTS, FNPTRS, NFNS) \
    EXACT_EMIT_LIBRARY_NAMED_(exact_library_cpp, OPEN_FN, TURN_FN, RELEASE_FN, CLOSE_FN, SRCS, NSRCS, FNNAMES, FNDIGESTS, FNPTRS, NFNS)

#include "exact_wait.hpp"
#include "exact_services.hpp"
#include "exact_streams.hpp"
#include "exact_net.hpp"
#include "exact_ws.hpp"

#endif /* EXACT_APP_HPP */
