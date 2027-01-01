/* Minimal freestanding C++20 standard library subset for wasm32-unknown-unknown (LLP 1279 D2).
 * Included only under `#ifdef __wasm__` where no libc++ sysroot is linked; uses exact_app.h's
 * freestanding allocator and imports nothing beyond `exact.read` and `exact.wake`. */
#ifndef EXACT_WASM_STD_HPP
#define EXACT_WASM_STD_HPP

#ifdef __wasm__

#include <stddef.h>
#include <stdint.h>

/* Forward declarations of exact_app.h's freestanding allocator. */
#ifndef EXACT_APP_H
#error "Include exact_app.h before exact_wasm_std.hpp on wasm32"
#endif

__attribute__((weak)) void *operator new(size_t n) {
    void *p = malloc(n ? n : 1u);
    if (!p) abort();
    return p;
}
__attribute__((weak)) void *operator new[](size_t n) { return ::operator new(n); }
__attribute__((weak)) void operator delete(void *p) noexcept { free(p); }
__attribute__((weak)) void operator delete[](void *p) noexcept { free(p); }
__attribute__((weak)) void operator delete(void *p, size_t) noexcept { free(p); }
__attribute__((weak)) void operator delete[](void *p, size_t) noexcept { free(p); }
inline void *operator new(size_t, void *p) noexcept { return p; }
inline void *operator new[](size_t, void *p) noexcept { return p; }
inline void operator delete(void *, void *) noexcept {}
inline void operator delete[](void *, void *) noexcept {}

namespace std {

using ::size_t;
using ::ptrdiff_t;
using ::int8_t;
using ::int16_t;
using ::int32_t;
using ::int64_t;
using ::uint8_t;
using ::uint16_t;
using ::uint32_t;
using ::uint64_t;
using ::uintptr_t;
using nullptr_t = decltype(nullptr);

/* --- Type traits & utility --- */
template <class T> struct remove_reference { using type = T; };
template <class T> struct remove_reference<T &> { using type = T; };
template <class T> struct remove_reference<T &&> { using type = T; };
template <class T> using remove_reference_t = typename remove_reference<T>::type;

template <class T> struct remove_cv { using type = T; };
template <class T> struct remove_cv<const T> { using type = T; };
template <class T> struct remove_cv<volatile T> { using type = T; };
template <class T> struct remove_cv<const volatile T> { using type = T; };
template <class T> using remove_cv_t = typename remove_cv<T>::type;
template <class T> using remove_cvref_t = remove_cv_t<remove_reference_t<T>>;

template <class T, class U> struct is_same { static constexpr bool value = false; };
template <class T> struct is_same<T, T> { static constexpr bool value = true; };
template <class T, class U> inline constexpr bool is_same_v = is_same<T, U>::value;

template <class T> struct is_void { static constexpr bool value = is_same_v<remove_cv_t<T>, void>; };
template <class T> inline constexpr bool is_void_v = is_void<T>::value;

template <bool B, class T = void> struct enable_if {};
template <class T> struct enable_if<true, T> { using type = T; };
template <bool B, class T = void> using enable_if_t = typename enable_if<B, T>::type;

template <bool B, class T, class F> struct conditional { using type = T; };
template <class T, class F> struct conditional<false, T, F> { using type = F; };
template <bool B, class T, class F> using conditional_t = typename conditional<B, T, F>::type;

template <class T>
constexpr remove_reference_t<T> &&move(T &&t) noexcept {
    return static_cast<remove_reference_t<T> &&>(t);
}
template <class T> T &&declval() noexcept;
template <class T>
constexpr T &&forward(remove_reference_t<T> &t) noexcept {
    return static_cast<T &&>(t);
}
template <class T>
constexpr T &&forward(remove_reference_t<T> &&t) noexcept {
    return static_cast<T &&>(t);
}
template <class T, class U = T>
constexpr T exchange(T &obj, U &&new_val) noexcept {
    T old = std::move(obj);
    obj = std::forward<U>(new_val);
    return old;
}
template <class T>
constexpr void swap(T &a, T &b) noexcept {
    T tmp = std::move(a);
    a = std::move(b);
    b = std::move(tmp);
}

template <class T> struct initializer_list {
    const T *first_;
    size_t len_;
    constexpr initializer_list() noexcept : first_(nullptr), len_(0) {}
    constexpr size_t size() const noexcept { return len_; }
    constexpr const T *begin() const noexcept { return first_; }
    constexpr const T *end() const noexcept { return first_ + len_; }
};

template <size_t... Is> struct index_sequence {};
template <size_t N, size_t... Is> struct make_index_seq_ : make_index_seq_<N - 1, N - 1, Is...> {};
template <size_t... Is> struct make_index_seq_<0, Is...> { using type = index_sequence<Is...>; };
template <size_t N> using make_index_sequence = typename make_index_seq_<N>::type;

/* --- Coroutines (C++20) --- */
template <class R, class... Args>
struct coroutine_traits {
    using promise_type = typename R::promise_type;
};

template <class P = void> struct coroutine_handle;

template <> struct coroutine_handle<void> {
    void *ptr_ = nullptr;
    constexpr coroutine_handle() noexcept = default;
    constexpr coroutine_handle(nullptr_t) noexcept : ptr_(nullptr) {}
    void *address() const noexcept { return ptr_; }
    static constexpr coroutine_handle from_address(void *a) noexcept {
        coroutine_handle h;
        h.ptr_ = a;
        return h;
    }
    explicit operator bool() const noexcept { return ptr_ != nullptr; }
    bool done() const noexcept { return __builtin_coro_done(ptr_); }
    void resume() const { __builtin_coro_resume(ptr_); }
    void operator()() const { resume(); }
    void destroy() const { __builtin_coro_destroy(ptr_); }
    friend constexpr bool operator==(coroutine_handle a, coroutine_handle b) noexcept {
        return a.ptr_ == b.ptr_;
    }
    friend constexpr bool operator!=(coroutine_handle a, coroutine_handle b) noexcept {
        return a.ptr_ != b.ptr_;
    }
};

template <class P> struct coroutine_handle : coroutine_handle<void> {
    using coroutine_handle<void>::coroutine_handle;
    static coroutine_handle from_promise(P &pr) noexcept {
        coroutine_handle h;
        h.ptr_ = __builtin_coro_promise(&pr, alignof(P), true);
        return h;
    }
    static constexpr coroutine_handle from_address(void *a) noexcept {
        coroutine_handle h;
        h.ptr_ = a;
        return h;
    }
    P &promise() const noexcept {
        return *static_cast<P *>(__builtin_coro_promise(ptr_, alignof(P), false));
    }
};

struct suspend_always {
    constexpr bool await_ready() const noexcept { return false; }
    constexpr void await_suspend(coroutine_handle<>) const noexcept {}
    constexpr void await_resume() const noexcept {}
};
struct suspend_never {
    constexpr bool await_ready() const noexcept { return true; }
    constexpr void await_suspend(coroutine_handle<>) const noexcept {}
    constexpr void await_resume() const noexcept {}
};
inline coroutine_handle<> noop_coroutine() noexcept {
    return coroutine_handle<>::from_address(__builtin_coro_noop());
}

/* --- string_view --- */
class string_view {
    const char *p_ = "";
    size_t n_ = 0;
public:
    static constexpr size_t npos = static_cast<size_t>(-1);
    constexpr string_view() noexcept = default;
    constexpr string_view(const char *s, size_t n) noexcept : p_(s ? s : ""), n_(n) {}
    string_view(const char *s) noexcept : p_(s ? s : ""), n_(s ? strlen(s) : 0u) {}
    constexpr const char *data() const noexcept { return p_; }
    constexpr size_t size() const noexcept { return n_; }
    constexpr size_t length() const noexcept { return n_; }
    constexpr bool empty() const noexcept { return n_ == 0; }
    constexpr char operator[](size_t i) const noexcept { return p_[i]; }
    constexpr const char *begin() const noexcept { return p_; }
    constexpr const char *end() const noexcept { return p_ + n_; }
    constexpr string_view substr(size_t pos, size_t count = npos) const noexcept {
        if (pos >= n_) return {};
        size_t rem = n_ - pos;
        return { p_ + pos, count < rem ? count : rem };
    }
    bool starts_with(string_view pre) const noexcept {
        return n_ >= pre.n_ && (pre.n_ == 0 || memcmp(p_, pre.p_, pre.n_) == 0);
    }
    size_t find(char c, size_t pos = 0) const noexcept {
        for (size_t i = pos; i < n_; i++) if (p_[i] == c) return i;
        return npos;
    }
    friend bool operator==(string_view a, string_view b) noexcept {
        return a.n_ == b.n_ && (a.n_ == 0 || memcmp(a.p_, b.p_, a.n_) == 0);
    }
    friend bool operator!=(string_view a, string_view b) noexcept { return !(a == b); }
};

/* --- string --- */
class string {
    char *p_ = nullptr;
    size_t n_ = 0;
    size_t cap_ = 0;
    void grow_(size_t need) {
        if (need <= cap_) return;
        size_t next = cap_ ? cap_ * 2u : 16u;
        while (next < need) next *= 2u;
        char *q = static_cast<char *>(realloc(p_, next + 1u));
        if (!q) abort();
        p_ = q;
        cap_ = next;
    }
public:
    static constexpr size_t npos = static_cast<size_t>(-1);
    string() noexcept = default;
    string(const char *s) { assign(s ? s : "", s ? strlen(s) : 0u); }
    string(const char *s, size_t n) { assign(s, n); }
    explicit string(string_view sv) { assign(sv.data(), sv.size()); }
    string(size_t n, char c) {
        if (n) { grow_(n); memset(p_, c, n); p_[n] = '\0'; n_ = n; }
    }
    string(const string &o) { assign(o.data(), o.size()); }
    string(string &&o) noexcept : p_(o.p_), n_(o.n_), cap_(o.cap_) {
        o.p_ = nullptr; o.n_ = 0; o.cap_ = 0;
    }
    ~string() { free(p_); }
    string &operator=(const string &o) {
        if (this != &o) assign(o.data(), o.size());
        return *this;
    }
    string &operator=(string &&o) noexcept {
        if (this != &o) {
            free(p_);
            p_ = o.p_; n_ = o.n_; cap_ = o.cap_;
            o.p_ = nullptr; o.n_ = 0; o.cap_ = 0;
        }
        return *this;
    }
    string &operator=(const char *s) { assign(s ? s : "", s ? strlen(s) : 0u); return *this; }
    string &operator=(string_view sv) { assign(sv.data(), sv.size()); return *this; }
    void assign(const char *s, size_t n) {
        n_ = 0;
        if (n) { grow_(n); memcpy(p_, s, n); p_[n] = '\0'; n_ = n; }
        else if (p_) p_[0] = '\0';
    }
    void reserve(size_t cap) { grow_(cap); }
    void clear() noexcept { n_ = 0; if (p_) p_[0] = '\0'; }
    void push_back(char c) { grow_(n_ + 1u); p_[n_++] = c; p_[n_] = '\0'; }
    string &append(const char *s, size_t n) {
        if (n) { grow_(n_ + n); memcpy(p_ + n_, s, n); n_ += n; p_[n_] = '\0'; }
        return *this;
    }
    string &append(string_view sv) { return append(sv.data(), sv.size()); }
    string &operator+=(string_view sv) { return append(sv); }
    string &operator+=(const char *s) { return append(s ? s : "", s ? strlen(s) : 0u); }
    string &operator+=(char c) { push_back(c); return *this; }
    const char *c_str() const noexcept { return p_ ? p_ : ""; }
    const char *data() const noexcept { return p_ ? p_ : ""; }
    char *data() noexcept { return p_; }
    size_t size() const noexcept { return n_; }
    size_t length() const noexcept { return n_; }
    bool empty() const noexcept { return n_ == 0; }
    char &operator[](size_t i) noexcept { return p_[i]; }
    char operator[](size_t i) const noexcept { return p_[i]; }
    const char *begin() const noexcept { return data(); }
    const char *end() const noexcept { return data() + n_; }
    operator string_view() const noexcept { return { data(), n_ }; }
    string substr(size_t pos, size_t count = npos) const {
        string_view sv(*this);
        return string(sv.substr(pos, count));
    }
    friend string operator+(const string &a, const string &b) {
        string r; r.reserve(a.n_ + b.n_); r.append(a); r.append(b); return r;
    }
    friend string operator+(const string &a, const char *b) {
        size_t bn = b ? strlen(b) : 0u;
        string r; r.reserve(a.n_ + bn); r.append(a); r.append(b ? b : "", bn); return r;
    }
    friend string operator+(const char *a, const string &b) {
        size_t an = a ? strlen(a) : 0u;
        string r; r.reserve(an + b.n_); r.append(a ? a : "", an); r.append(b); return r;
    }
    friend string operator+(const string &a, string_view b) {
        string r; r.reserve(a.n_ + b.size()); r.append(a); r.append(b); return r;
    }
    friend bool operator==(const string &a, const string &b) noexcept {
        return string_view(a) == string_view(b);
    }
    friend bool operator!=(const string &a, const string &b) noexcept { return !(a == b); }
    friend bool operator==(const string &a, const char *b) noexcept {
        return string_view(a) == string_view(b);
    }
    friend bool operator==(const string &a, string_view b) noexcept {
        return string_view(a) == b;
    }
};

inline string to_string(int64_t v) {
    exact_buf b; exact_buf_init(&b);
    exact_buf_fmt_i64(&b, v);
    string s(reinterpret_cast<const char *>(b.data), b.len);
    exact_buf_free(&b);
    return s;
}
inline string to_string(uint64_t v) {
    exact_buf b; exact_buf_init(&b);
    exact_buf_fmt_u64(&b, v);
    string s(reinterpret_cast<const char *>(b.data), b.len);
    exact_buf_free(&b);
    return s;
}
inline string to_string(int v) { return to_string(static_cast<int64_t>(v)); }
inline string to_string(unsigned v) { return to_string(static_cast<uint64_t>(v)); }
inline string to_string(long v) { return to_string(static_cast<int64_t>(v)); }
inline string to_string(unsigned long v) { return to_string(static_cast<uint64_t>(v)); }

/* --- vector<T> --- */
template <class T> class vector {
    T *p_ = nullptr;
    size_t n_ = 0;
    size_t cap_ = 0;
    void reallocate_(size_t next) {
        T *q = static_cast<T *>(malloc(next * sizeof(T)));
        if (!q) abort();
        for (size_t i = 0; i < n_; i++) {
            ::new (static_cast<void *>(q + i)) T(std::move(p_[i]));
            p_[i].~T();
        }
        free(p_);
        p_ = q;
        cap_ = next;
    }
public:
    vector() noexcept = default;
    explicit vector(size_t n) {
        if (n) {
            reallocate_(n);
            for (size_t i = 0; i < n; i++) ::new (static_cast<void *>(p_ + i)) T();
            n_ = n;
        }
    }
    vector(size_t n, const T &val) {
        if (n) {
            reallocate_(n);
            for (size_t i = 0; i < n; i++) ::new (static_cast<void *>(p_ + i)) T(val);
            n_ = n;
        }
    }
    vector(initializer_list<T> init) {
        if (init.size()) {
            reallocate_(init.size());
            for (const T *it = init.begin(); it != init.end(); ++it) {
                ::new (static_cast<void *>(p_ + n_)) T(*it);
                n_++;
            }
        }
    }
    template <class It> vector(It first, It last) {
        for (; first != last; ++first) push_back(*first);
    }
    vector(const vector &o) {
        if (o.n_) {
            reallocate_(o.n_);
            for (size_t i = 0; i < o.n_; i++) ::new (static_cast<void *>(p_ + i)) T(o.p_[i]);
            n_ = o.n_;
        }
    }
    vector(vector &&o) noexcept : p_(o.p_), n_(o.n_), cap_(o.cap_) {
        o.p_ = nullptr; o.n_ = 0; o.cap_ = 0;
    }
    ~vector() { clear(); free(p_); }
    vector &operator=(const vector &o) {
        if (this != &o) {
            clear();
            if (o.n_ > cap_) { free(p_); p_ = nullptr; cap_ = 0; reallocate_(o.n_); }
            for (size_t i = 0; i < o.n_; i++) ::new (static_cast<void *>(p_ + i)) T(o.p_[i]);
            n_ = o.n_;
        }
        return *this;
    }
    vector &operator=(vector &&o) noexcept {
        if (this != &o) {
            clear(); free(p_);
            p_ = o.p_; n_ = o.n_; cap_ = o.cap_;
            o.p_ = nullptr; o.n_ = 0; o.cap_ = 0;
        }
        return *this;
    }
    void reserve(size_t need) { if (need > cap_) reallocate_(need); }
    void clear() noexcept {
        for (size_t i = n_; i > 0; i--) p_[i - 1u].~T();
        n_ = 0;
    }
    void push_back(const T &v) {
        if (n_ == cap_) reallocate_(cap_ ? cap_ * 2u : 4u);
        ::new (static_cast<void *>(p_ + n_)) T(v);
        n_++;
    }
    void push_back(T &&v) {
        if (n_ == cap_) reallocate_(cap_ ? cap_ * 2u : 4u);
        ::new (static_cast<void *>(p_ + n_)) T(std::move(v));
        n_++;
    }
    template <class... Args> T &emplace_back(Args &&...args) {
        if (n_ == cap_) reallocate_(cap_ ? cap_ * 2u : 4u);
        T *slot = ::new (static_cast<void *>(p_ + n_)) T(std::forward<Args>(args)...);
        n_++;
        return *slot;
    }
    void resize(size_t count) {
        while (n_ > count) p_[--n_].~T();
        if (count > cap_) reallocate_(count);
        while (n_ < count) { ::new (static_cast<void *>(p_ + n_)) T(); n_++; }
    }
    T *data() noexcept { return p_; }
    const T *data() const noexcept { return p_; }
    size_t size() const noexcept { return n_; }
    bool empty() const noexcept { return n_ == 0; }
    T &operator[](size_t i) noexcept { return p_[i]; }
    const T &operator[](size_t i) const noexcept { return p_[i]; }
    T &back() noexcept { return p_[n_ - 1u]; }
    const T &back() const noexcept { return p_[n_ - 1u]; }
    T *begin() noexcept { return p_; }
    T *end() noexcept { return p_ + n_; }
    const T *begin() const noexcept { return p_; }
    const T *end() const noexcept { return p_ + n_; }
};

/* --- optional<T> --- */
struct nullopt_t { explicit constexpr nullopt_t(int) noexcept {} };
inline constexpr nullopt_t nullopt{0};

template <class T> class optional {
    alignas(T) unsigned char buf_[sizeof(T)];
    bool has_ = false;
    T *ptr_() noexcept { return reinterpret_cast<T *>(buf_); }
    const T *ptr_() const noexcept { return reinterpret_cast<const T *>(buf_); }
public:
    optional() noexcept = default;
    optional(nullopt_t) noexcept {}
    optional(const T &v) { ::new (buf_) T(v); has_ = true; }
    optional(T &&v) noexcept { ::new (buf_) T(std::move(v)); has_ = true; }
    optional(const optional &o) { if (o.has_) { ::new (buf_) T(*o.ptr_()); has_ = true; } }
    optional(optional &&o) noexcept { if (o.has_) { ::new (buf_) T(std::move(*o.ptr_())); has_ = true; } }
    ~optional() { reset(); }
    optional &operator=(nullopt_t) noexcept { reset(); return *this; }
    optional &operator=(const optional &o) {
        if (this != &o) {
            reset();
            if (o.has_) { ::new (buf_) T(*o.ptr_()); has_ = true; }
        }
        return *this;
    }
    optional &operator=(optional &&o) noexcept {
        if (this != &o) {
            reset();
            if (o.has_) { ::new (buf_) T(std::move(*o.ptr_())); has_ = true; }
        }
        return *this;
    }
    void reset() noexcept { if (has_) { ptr_()->~T(); has_ = false; } }
    template <class... Args> T &emplace(Args &&...args) {
        reset();
        T *p = ::new (buf_) T(std::forward<Args>(args)...);
        has_ = true;
        return *p;
    }
    bool has_value() const noexcept { return has_; }
    explicit operator bool() const noexcept { return has_; }
    T &value() noexcept { if (!has_) abort(); return *ptr_(); }
    const T &value() const noexcept { if (!has_) abort(); return *ptr_(); }
    T &operator*() noexcept { return value(); }
    const T &operator*() const noexcept { return value(); }
    T *operator->() noexcept { return &value(); }
    const T *operator->() const noexcept { return &value(); }
    T value_or(T fallback) const { return has_ ? *ptr_() : std::move(fallback); }
};

/* --- pair & tuple (with structured binding support) --- */
template <class A, class B> struct pair {
    A first;
    B second;
};

template <size_t I, class T> struct tuple_leaf_ { T value; };
template <class Seq, class... Ts> struct tuple_impl_;
template <size_t... Is, class... Ts>
struct tuple_impl_<index_sequence<Is...>, Ts...> : tuple_leaf_<Is, Ts>... {};

template <class... Ts>
struct tuple : tuple_impl_<make_index_sequence<sizeof...(Ts)>, Ts...> {
    tuple() = default;
    template <class... Us, enable_if_t<sizeof...(Us) == sizeof...(Ts), int> = 0>
    tuple(Us &&...us) : tuple(make_index_sequence<sizeof...(Ts)>{}, std::forward<Us>(us)...) {}
private:
    template <size_t... Is, class... Us>
    tuple(index_sequence<Is...>, Us &&...us)
        : tuple_impl_<index_sequence<Is...>, Ts...>{ tuple_leaf_<Is, Ts>{ std::forward<Us>(us) }... } {}
};

template <class T> struct tuple_size;
template <class... Ts> struct tuple_size<tuple<Ts...>> {
    static constexpr size_t value = sizeof...(Ts);
};
template <size_t I, class T> struct tuple_element;
template <size_t I, class Head, class... Tail>
struct tuple_element<I, tuple<Head, Tail...>> : tuple_element<I - 1, tuple<Tail...>> {};
template <class Head, class... Tail>
struct tuple_element<0, tuple<Head, Tail...>> { using type = Head; };

template <size_t I, class... Ts>
typename tuple_element<I, tuple<Ts...>>::type &get(tuple<Ts...> &t) noexcept {
    using E = typename tuple_element<I, tuple<Ts...>>::type;
    return static_cast<tuple_leaf_<I, E> &>(t).value;
}
template <size_t I, class... Ts>
const typename tuple_element<I, tuple<Ts...>>::type &get(const tuple<Ts...> &t) noexcept {
    using E = typename tuple_element<I, tuple<Ts...>>::type;
    return static_cast<const tuple_leaf_<I, E> &>(t).value;
}
template <size_t I, class... Ts>
typename tuple_element<I, tuple<Ts...>>::type &&get(tuple<Ts...> &&t) noexcept {
    using E = typename tuple_element<I, tuple<Ts...>>::type;
    return std::move(static_cast<tuple_leaf_<I, E> &>(t).value);
}

/* --- variant<Ts...> --- */
struct monostate {};

template <class... Ts> struct var_max_;
template <class T> struct var_max_<T> {
    static constexpr size_t size = sizeof(T);
    static constexpr size_t align = alignof(T);
};
template <class T, class... Rest> struct var_max_<T, Rest...> {
    static constexpr size_t size = sizeof(T) > var_max_<Rest...>::size ? sizeof(T) : var_max_<Rest...>::size;
    static constexpr size_t align = alignof(T) > var_max_<Rest...>::align ? alignof(T) : var_max_<Rest...>::align;
};

template <class Target, size_t I, class... Ts> struct var_idx_;
template <class Target, size_t I, class Head, class... Tail>
struct var_idx_<Target, I, Head, Tail...>
    : conditional_t<is_same_v<Target, Head>, index_sequence<I>, var_idx_<Target, I + 1, Tail...>> {};
template <class Target, class... Ts> struct var_index_of;
template <class Target, size_t I> struct var_index_of_extract_;
template <size_t I> struct var_index_of_extract_<index_sequence<I>, 0> { static constexpr size_t value = I; };
template <class Target, class... Ts>
inline constexpr size_t var_index_v_ = var_index_of_extract_<var_idx_<Target, 0, Ts...>, 0>::value;

template <size_t I, class... Ts> struct var_nth_;
template <size_t I, class Head, class... Tail> struct var_nth_<I, Head, Tail...> : var_nth_<I - 1, Tail...> {};
template <class Head, class... Tail> struct var_nth_<0, Head, Tail...> { using type = Head; };

template <class... Ts> class variant {
    alignas(var_max_<Ts...>::align) unsigned char buf_[var_max_<Ts...>::size];
    size_t idx_ = 0;

    template <size_t I> void destroy_at_() noexcept {
        if constexpr (I < sizeof...(Ts)) {
            if (idx_ == I) {
                using T = typename var_nth_<I, Ts...>::type;
                reinterpret_cast<T *>(buf_)->~T();
            } else {
                destroy_at_<I + 1>();
            }
        }
    }
    template <size_t I> void copy_from_(const variant &o) {
        if constexpr (I < sizeof...(Ts)) {
            if (o.idx_ == I) {
                using T = typename var_nth_<I, Ts...>::type;
                ::new (buf_) T(*reinterpret_cast<const T *>(o.buf_));
                idx_ = I;
            } else {
                copy_from_<I + 1>(o);
            }
        }
    }
    template <size_t I> void move_from_(variant &&o) noexcept {
        if constexpr (I < sizeof...(Ts)) {
            if (o.idx_ == I) {
                using T = typename var_nth_<I, Ts...>::type;
                ::new (buf_) T(std::move(*reinterpret_cast<T *>(o.buf_)));
                idx_ = I;
            } else {
                move_from_<I + 1>(std::move(o));
            }
        }
    }
public:
    variant() {
        using T0 = typename var_nth_<0, Ts...>::type;
        ::new (buf_) T0();
        idx_ = 0;
    }
    template <class U, class D = remove_cvref_t<U>, enable_if_t<!is_same_v<D, variant>, int> = 0>
    variant(U &&v) {
        ::new (buf_) D(std::forward<U>(v));
        idx_ = var_index_v_<D, Ts...>;
    }
    variant(const variant &o) { copy_from_<0>(o); }
    variant(variant &&o) noexcept { move_from_<0>(std::move(o)); }
    ~variant() { destroy_at_<0>(); }
    variant &operator=(const variant &o) {
        if (this != &o) { destroy_at_<0>(); copy_from_<0>(o); }
        return *this;
    }
    variant &operator=(variant &&o) noexcept {
        if (this != &o) { destroy_at_<0>(); move_from_<0>(std::move(o)); }
        return *this;
    }
    size_t index() const noexcept { return idx_; }
    void *raw_buf_() noexcept { return buf_; }
    const void *raw_buf_() const noexcept { return buf_; }
};

template <class T, class... Ts>
bool holds_alternative(const variant<Ts...> &v) noexcept {
    return v.index() == var_index_v_<T, Ts...>;
}
template <class T, class... Ts>
T *get_if(variant<Ts...> *v) noexcept {
    if (!v || v->index() != var_index_v_<T, Ts...>) return nullptr;
    return reinterpret_cast<T *>(v->raw_buf_());
}
template <class T, class... Ts>
const T *get_if(const variant<Ts...> *v) noexcept {
    if (!v || v->index() != var_index_v_<T, Ts...>) return nullptr;
    return reinterpret_cast<const T *>(v->raw_buf_());
}
template <class T, class... Ts>
T &get(variant<Ts...> &v) {
    T *p = get_if<T>(&v);
    if (!p) abort();
    return *p;
}
template <class T, class... Ts>
const T &get(const variant<Ts...> &v) {
    const T *p = get_if<T>(&v);
    if (!p) abort();
    return *p;
}
template <size_t I, class... Ts>
typename var_nth_<I, Ts...>::type &get(variant<Ts...> &v) {
    if (v.index() != I) abort();
    return *reinterpret_cast<typename var_nth_<I, Ts...>::type *>(v.raw_buf_());
}
template <size_t I, class... Ts>
const typename var_nth_<I, Ts...>::type &get(const variant<Ts...> &v) {
    if (v.index() != I) abort();
    return *reinterpret_cast<const typename var_nth_<I, Ts...>::type *>(v.raw_buf_());
}

template <class T> constexpr const T &min(const T &a, const T &b) { return b < a ? b : a; }

} /* namespace std */

#endif /* __wasm__ */
#endif /* EXACT_WASM_STD_HPP */
