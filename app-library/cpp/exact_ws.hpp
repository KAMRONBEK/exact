/* C++20 WebSockets (`exact::socket::*`) over the single C `exact_net.h` interface
 * (LLP 1279 step 5b / step 6d). Included automatically by `exact_app.hpp`. */
#ifndef EXACT_WS_HPP
#define EXACT_WS_HPP

namespace exact {

namespace socket {

using ErrorKind = exact::NetErrorKind;

enum class MessageKind : int {
    Text = EXACT_WS_TEXT,
    Binary = EXACT_WS_BINARY,
    Ping = EXACT_WS_PING,
    Pong = EXACT_WS_PONG,
};

/* `text` holds a text message, `bytes` the payload of every other kind. */
struct Message {
    MessageKind kind = MessageKind::Text;
    bool is_binary = false;
    std::string text;
    std::vector<uint8_t> bytes;
};

struct ClosedInfo {
    uint16_t code = 1000;
    std::string reason;
    bool clean = true;
};

namespace detail_ws {

inline Error ws_error_to_err(const exact_ws_error *e) {
    return Error::network(
        exact_ws_error_code(e->kind),
        static_cast<NetErrorKind>(e->kind),
        exact::detail::from_exact_str(e->message),
        e->has_status ? std::optional<uint16_t>(e->status) : std::nullopt,
        http::detail_net::copy_headers(e->headers, e->header_count));
}

struct WsState {
    size_t refs = 2; /* 1 for Socket / ConnectBuilder, 1 for C callbacks */
    exact_runtime *rt = nullptr;
    uint64_t sock_id = 0;
    bool opened = false;
    bool closed = false;
    std::string protocol;
    std::vector<http::Header> headers;
    std::optional<ClosedInfo> closed_info;
    std::optional<Error> error;
    bool read_in_flight = false;
    exact::detail::Queue<Message> msgs;

    exact::detail::WaitList open_waiters;
    exact::detail::WaitList recv_waiters;
    exact::detail::WaitList send_waiters;
    exact::detail::WaitList close_waiters;

    void retain() noexcept { refs++; }
    void release() noexcept { if (--refs == 0) delete this; }

    static void on_open(
        exact_runtime *, uint64_t, exact_str proto,
        const exact_header *hdrs, size_t hcount, void *ud
    ) {
        auto *st = static_cast<WsState *>(ud);
        st->opened = true;
        st->protocol = std::string(exact::detail::from_exact_str(proto));
        st->headers = http::detail_net::copy_headers(hdrs, hcount);
        st->retain();
        st->open_waiters.wake_all();
        st->release();
    }
    static void on_message(
        exact_runtime *, uint64_t, int kind, exact_bytes payload, void *ud
    ) {
        auto *st = static_cast<WsState *>(ud);
        st->read_in_flight = false;
        Message m;
        m.kind = static_cast<MessageKind>(kind);
        m.is_binary = kind == EXACT_WS_BINARY;
        if (kind != EXACT_WS_TEXT) {
            if (payload.length > 0 && payload.data) {
                m.bytes = std::vector<uint8_t>(payload.data, payload.data + payload.length);
            }
        } else {
            if (payload.length > 0 && payload.data) {
                m.text.assign(reinterpret_cast<const char *>(payload.data), payload.length);
            }
        }
        st->msgs.push(std::move(m));
        st->retain();
        st->recv_waiters.wake_one();
        if (!st->recv_waiters.empty()) st->want_message();
        st->release();
    }
    /* Asks for one message at a time, so that a wait that timed out leaves no second one due. */
    void want_message() {
        if (read_in_flight || closed) return;
        read_in_flight = true;
        exact_ws_read(rt, sock_id, 1u);
    }
    static void on_sent(
        exact_runtime *, uint64_t, uint64_t seq, bool ok, exact_str reason, void *ud
    ) {
        auto *st = static_cast<WsState *>(ud);
        st->retain();
        if (ok) {
            st->send_waiters.wake_tag(seq);
        } else {
            Error err = Error::code("E_SOCKET", exact::detail::from_exact_str(reason));
            st->send_waiters.fail_tag(seq, err);
        }
        st->release();
    }
    static void on_closed(
        exact_runtime *, uint64_t, uint16_t code, exact_str reason, bool clean, void *ud
    ) {
        auto *st = static_cast<WsState *>(ud);
        st->closed = true;
        st->closed_info = ClosedInfo{
            code, std::string(exact::detail::from_exact_str(reason)), clean
        };
        Error closed_err = Error::code("E_CLOSED", "websocket closed");
        st->retain();
        st->open_waiters.fail_all(closed_err);
        st->recv_waiters.wake_all();
        st->send_waiters.fail_all(closed_err);
        st->close_waiters.wake_all();
        st->release();
        st->release();
    }
    static void on_failed(
        exact_runtime *, uint64_t, const exact_ws_error *err, void *ud
    ) {
        auto *st = static_cast<WsState *>(ud);
        st->closed = true;
        st->error = ws_error_to_err(err);
        Error copy = *st->error;
        st->retain();
        st->open_waiters.fail_all(copy);
        st->recv_waiters.fail_all(copy);
        st->send_waiters.fail_all(copy);
        st->close_waiters.fail_all(copy);
        st->release();
        st->release();
    }
    static void on_drop(void *ud) {
        auto *st = static_cast<WsState *>(ud);
        st->closed = true;
        Error closed_err = Error::code("E_CLOSED", "websocket closed");
        st->retain();
        st->open_waiters.fail_all(closed_err);
        st->recv_waiters.wake_all();
        st->send_waiters.fail_all(closed_err);
        st->close_waiters.fail_all(closed_err);
        st->release();
        st->release();
    }
};

} /* namespace detail_ws */

class Socket {
    detail_ws::WsState *st_ = nullptr;
public:
    Socket() noexcept = default;
    explicit Socket(detail_ws::WsState *st) noexcept : st_(st) {}
    Socket(const Socket &) = delete;
    Socket &operator=(const Socket &) = delete;
    Socket(Socket &&o) noexcept : st_(std::exchange(o.st_, nullptr)) {}
    Socket &operator=(Socket &&o) noexcept {
        if (this != &o) { drop_now(); st_ = std::exchange(o.st_, nullptr); }
        return *this;
    }
    ~Socket() noexcept { drop_now(); }

    const std::string &protocol() const noexcept { return st_->protocol; }
    const std::vector<http::Header> &headers() const noexcept { return st_->headers; }

    std::optional<std::string_view> header(std::string_view name) const noexcept {
        if (!st_) return std::nullopt;
        return http::detail_net::find_header(st_->headers, name);
    }

    /* How the peer closed. Empty while the socket is open, and after a connection failed. */
    std::optional<ClosedInfo> closed_info() const {
        return st_ ? st_->closed_info : std::nullopt;
    }

    void drop_now() noexcept {
        if (!st_) return;
        auto *st = std::exchange(st_, nullptr);
        if (!st->closed && st->rt && st->sock_id) exact_ws_drop(st->rt, st->sock_id);
        st->release();
    }

    struct RecvAwaitable {
        detail_ws::WsState *st;
        exact::detail::WaitNode wait;

        explicit RecvAwaitable(detail_ws::WsState *s) noexcept : st(s) {}
        bool await_ready() const noexcept {
            return !st || !st->msgs.empty() || (st->closed && !st->error);
        }
        std::coroutine_handle<> await_suspend(
            std::coroutine_handle<> h, exact::detail::PromiseBase *p
        ) {
            if (!st->msgs.empty()) return h;
            if (st->closed) {
                if (st->error) {
                    p->error = *st->error;
                    return p->complete_or_propagate();
                }
                return h;
            }
            st->recv_waiters.push(&wait, h, p, 0u, true);
            st->want_message();
            return std::noop_coroutine();
        }
        std::optional<Message> await_resume() {
            if (!st || st->msgs.empty()) return std::nullopt;
            return st->msgs.pop();
        }
    };
    RecvAwaitable recv() const noexcept { return RecvAwaitable(st_); }

    struct SendAwaitable {
        detail_ws::WsState *st;
        int kind;
        std::vector<uint8_t> payload;
        exact::detail::WaitNode wait;

        SendAwaitable(detail_ws::WsState *s, int k, std::vector<uint8_t> p)
            : st(s), kind(k), payload(std::move(p)) {}
        bool await_ready() const noexcept { return false; }
        std::coroutine_handle<> await_suspend(
            std::coroutine_handle<> h, exact::detail::PromiseBase *p
        ) {
            if (!st || st->closed) {
                p->error = Error::code("E_CLOSED", "websocket closed");
                return p->complete_or_propagate();
            }
            uint64_t seq = exact_ws_send(
                st->rt, st->sock_id, kind, payload.data(), payload.size());
            st->send_waiters.push(&wait, h, p, seq, true);
            return std::noop_coroutine();
        }
        void await_resume() const noexcept {}
    };

    SendAwaitable send_text(std::string_view text) const {
        std::vector<uint8_t> bytes(
            reinterpret_cast<const uint8_t *>(text.data()),
            reinterpret_cast<const uint8_t *>(text.data()) + text.size());
        return SendAwaitable(st_, EXACT_WS_TEXT, std::move(bytes));
    }
    SendAwaitable send_binary(const std::vector<uint8_t> &bytes) const {
        return SendAwaitable(st_, EXACT_WS_BINARY, bytes);
    }
    SendAwaitable send_ping(const std::vector<uint8_t> &bytes = {}) const {
        return SendAwaitable(st_, EXACT_WS_PING, bytes);
    }
    SendAwaitable send_pong(const std::vector<uint8_t> &bytes = {}) const {
        return SendAwaitable(st_, EXACT_WS_PONG, bytes);
    }

    struct CloseAwaitable {
        detail_ws::WsState *st;
        uint16_t code;
        std::string reason;
        exact::detail::WaitNode wait;

        CloseAwaitable(detail_ws::WsState *s, uint16_t c, std::string r)
            : st(s), code(c), reason(std::move(r)) {}
        bool await_ready() const noexcept { return st && st->closed_info.has_value(); }
        std::coroutine_handle<> await_suspend(
            std::coroutine_handle<> h, exact::detail::PromiseBase *p
        ) {
            if (!st || st->closed) {
                p->error = st && st->error
                    ? *st->error : Error::code("E_CLOSED", "websocket closed");
                return p->complete_or_propagate();
            }
            st->close_waiters.push(&wait, h, p, 0u, true);
            exact_ws_close(st->rt, st->sock_id, code, reason.c_str());
            return std::noop_coroutine();
        }
        ClosedInfo await_resume() { return *st->closed_info; }
    };
    CloseAwaitable close(uint16_t code = 1000, std::string_view reason = "") const {
        return CloseAwaitable(st_, code, std::string(reason));
    }
};

struct TryConnectAwaiter;

class ConnectBuilder {
    std::string url_;
    std::vector<http::Header> headers_;
    std::vector<std::string> protocols_;
    bool unwrap_error_ = true;
    detail_ws::WsState *st_ = nullptr;
    exact::detail::WaitNode wait_;
    friend struct TryConnectAwaiter;
public:
    explicit ConnectBuilder(std::string url) : url_(std::move(url)) {}
    ConnectBuilder(const ConnectBuilder &) = delete;
    ConnectBuilder(ConnectBuilder &&o) noexcept
        : url_(std::move(o.url_)), headers_(std::move(o.headers_)),
          protocols_(std::move(o.protocols_)), unwrap_error_(o.unwrap_error_),
          st_(std::exchange(o.st_, nullptr)), wait_(std::move(o.wait_)) {}
    ~ConnectBuilder() noexcept {
        wait_.unlink();
        if (st_) {
            if (!st_->closed && !st_->opened && st_->rt && st_->sock_id) {
                exact_ws_drop(st_->rt, st_->sock_id);
            }
            st_->release();
        }
    }

    ConnectBuilder &&header(std::string_view k, std::string_view v) && {
        headers_.push_back(http::Header{ std::string(k), std::string(v) });
        return std::move(*this);
    }
    ConnectBuilder &&protocol(std::string_view p) && {
        protocols_.emplace_back(p);
        return std::move(*this);
    }

    TryConnectAwaiter try_connect() &&;

    bool await_ready() const noexcept { return false; }
    std::coroutine_handle<> await_suspend(std::coroutine_handle<> h, exact::detail::PromiseBase *p) {
        st_ = new detail_ws::WsState();
        st_->rt = p->rt;
        st_->open_waiters.push(&wait_, h, p, 0u, unwrap_error_);
        std::vector<exact_header> ch;
        ch.reserve(headers_.size());
        for (const auto &hdr : headers_) {
            ch.push_back(exact_header{
                exact::detail::to_exact_str(hdr.name),
                exact::detail::to_exact_str(hdr.value),
            });
        }
        std::vector<const char *> cp;
        cp.reserve(protocols_.size());
        for (const auto &pr : protocols_) cp.push_back(pr.c_str());

        exact_ws_cbs cbs{};
        cbs.on_open = &detail_ws::WsState::on_open;
        cbs.on_message = &detail_ws::WsState::on_message;
        cbs.on_sent = &detail_ws::WsState::on_sent;
        cbs.on_closed = &detail_ws::WsState::on_closed;
        cbs.on_failed = &detail_ws::WsState::on_failed;
        cbs.on_drop = &detail_ws::WsState::on_drop;

        /* Bind connecting sockets to the opening call; `exact_net.h` promotes opened sockets to
         * `EXACT_SESSION` at `EXACT_WS_OPENED` so an opened `Socket` outlives its call. */
        st_->sock_id = exact_ws_connect(
            p->rt, p->call_id, url_.c_str(),
            ch.empty() ? nullptr : ch.data(), ch.size(),
            cp.empty() ? nullptr : cp.data(), cp.size(),
            &cbs, st_);
        return std::noop_coroutine();
    }
    Socket await_resume() { return Socket(std::exchange(st_, nullptr)); }
};

struct TryConnectAwaiter {
    ConnectBuilder builder;
    bool await_ready() const noexcept { return false; }
    std::coroutine_handle<> await_suspend(
        std::coroutine_handle<> h, exact::detail::PromiseBase *p
    ) {
        builder.unwrap_error_ = false;
        return builder.await_suspend(h, p);
    }
    Result<Socket> await_resume() {
        auto *s = std::exchange(builder.st_, nullptr);
        if (builder.wait_.error) {
            Error e = std::move(*builder.wait_.error);
            if (s) s->release();
            return e;
        }
        if (!s) return Error::code("E_SOCKET", "websocket failed");
        if (s->error) {
            Error e = *s->error;
            s->release();
            return e;
        }
        return Socket(s);
    }
};

inline TryConnectAwaiter ConnectBuilder::try_connect() && {
    return TryConnectAwaiter{ std::move(*this) };
}

inline ConnectBuilder connect(std::string_view url) { return ConnectBuilder(std::string(url)); }

} /* namespace socket */

} /* namespace exact */

#endif /* EXACT_WS_HPP */
