/* C++20 streaming HTTP, incremental/file uploads, direct file downloads, background transfers,
 * and WebSockets over the single C `exact_net.h` interface (LLP 1279 step 5b / step 6d).
 * Included automatically by `exact_app.hpp`. */
#ifndef EXACT_NET_HPP
#define EXACT_NET_HPP

namespace exact {

namespace http {

struct SavedFile {
    uint16_t status = 0;
    std::vector<Header> headers;
    uint64_t bytes_written = 0;
};

namespace detail_net {

inline std::optional<std::string_view> find_header(
    const std::vector<Header> &headers, std::string_view name
) noexcept {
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

inline std::vector<Header> copy_headers(const exact_header *hdrs, size_t n) {
    std::vector<Header> out;
    out.reserve(n);
    for (size_t i = 0; i < n; i++) {
        out.push_back(Header{
            std::string(hdrs[i].name.data, hdrs[i].name.len),
            std::string(hdrs[i].value.data, hdrs[i].value.len),
        });
    }
    return out;
}

inline Error http_error_to_err(const exact_http_error *e) {
    return Error::network(
        exact_http_error_code(e->kind),
        static_cast<NetErrorKind>(e->kind),
        exact::detail::from_exact_str(e->message));
}

struct Outgoing {
    std::vector<uint8_t> bytes;
    size_t sent = 0;
};

struct BodyChannelState {
    size_t refs = 1;
    exact_runtime *rt = nullptr;
    uint64_t req_id = 0;
    bool attached = false;
    bool sender_closed = false;
    bool eof_sent = false;
    bool closed = false;
    size_t wanted = 0; /* bytes the host has asked for and not received */
    exact::detail::WaitList send_waiters;

    void retain() noexcept { refs++; }
    void release() noexcept { if (--refs == 0) delete this; }

    void attach(exact_runtime *r, uint64_t id) {
        rt = r;
        req_id = id;
        attached = true;
        if (sender_closed && !closed && !eof_sent) {
            eof_sent = true;
            exact_http_body_chunk(rt, req_id, nullptr, 0u, false, true);
        }
    }

    void flush_if_ready() {
        if (!attached || closed || wanted == 0u) return;
        if (exact::detail::WaitNode *n = send_waiters.head) {
            auto *out = static_cast<Outgoing *>(n->payload);
            if (!send_part(out)) return;
            n->unlink();
            retain();
            exact::detail::WaitList::resume_ok(n);
            release();
            return;
        }
        if (sender_closed && !eof_sent) {
            wanted = 0u;
            eof_sent = true;
            exact_http_body_chunk(rt, req_id, nullptr, 0u, false, true);
        }
    }

    /* Sends as much as the host asked for, and tells whether these bytes are all gone. */
    bool send_part(Outgoing *out) {
        size_t n = std::min(wanted, out->bytes.size() - out->sent);
        wanted = 0u;
        exact_http_body_chunk(rt, req_id, out->bytes.data() + out->sent, n, true, false);
        out->sent += n;
        return out->sent == out->bytes.size();
    }

    void on_want(exact_runtime *r, uint64_t id, size_t max_bytes) {
        rt = r;
        req_id = id;
        attached = true;
        wanted = max_bytes;
        flush_if_ready();
    }

    void on_sender_close() {
        if (sender_closed) return;
        sender_closed = true;
        if (attached && !closed && !eof_sent) {
            eof_sent = true;
            exact_http_body_chunk(rt, req_id, nullptr, 0u, false, true);
        }
        retain();
        send_waiters.fail_all(Error::code("E_INVALID", "upload sender closed"));
        release();
    }

    void on_abort() {
        if (closed) return;
        closed = true;
        retain();
        send_waiters.fail_all(Error::code("E_CLOSED", "upload stream closed"));
        release();
    }
};

struct StreamState {
    size_t refs = 2; /* 1 for StreamReply / collector, 1 for C callbacks */
    exact_runtime *rt = nullptr;
    uint64_t req_id = 0;
    bool finished = false;
    bool head_ready = false;
    bool read_in_flight = false;
    uint16_t status = 0;
    std::vector<Header> headers;
    uint64_t bytes_written = 0;
    std::optional<Error> error;
    exact::detail::Queue<std::vector<uint8_t>> chunks;
    BodyChannelState *body_chan = nullptr;
    ProgressCb progress_cb{};
    bool collect_whole = false;
    bool save_file = false;
    exact::detail::WaitList waiters;
    std::optional<Result<Reply>> *reply_out = nullptr;
    std::vector<uint8_t> collected_body;

    ~StreamState() noexcept {
        if (body_chan) {
            body_chan->on_abort();
            body_chan->release();
        }
    }
    void retain() noexcept { refs++; }
    void release() noexcept { if (--refs == 0) delete this; }

    static void on_head(
        exact_call *, uint64_t req_id, uint16_t status,
        const exact_header *hdrs, size_t hcount, void *ud
    ) {
        auto *st = static_cast<StreamState *>(ud);
        st->req_id = req_id;
        st->status = status;
        st->headers = copy_headers(hdrs, hcount);
        st->head_ready = true;
        if (!st->collect_whole && !st->save_file) {
            st->retain();
            st->waiters.wake_all();
            st->release();
        }
    }
    static void on_chunk(
        exact_call *, uint64_t req_id, exact_bytes chunk, bool done, void *ud
    ) {
        auto *st = static_cast<StreamState *>(ud);
        st->read_in_flight = false;
        if (st->collect_whole) {
            if (chunk.length > 0 && chunk.data) {
                size_t old = st->collected_body.size();
                st->collected_body.resize(old + chunk.length);
                memcpy(st->collected_body.data() + old, chunk.data, chunk.length);
            }
            if (done) {
                st->finished = true;
                if (st->body_chan) st->body_chan->on_abort();
                if (st->reply_out) {
                    Reply rep;
                    rep.status = st->status;
                    rep.headers = std::move(st->headers);
                    rep.body = std::move(st->collected_body);
                    *st->reply_out = Result<Reply>::ok(std::move(rep));
                }
                st->retain();
                st->waiters.wake_all();
                st->release();
                st->release();
            } else {
                st->read_in_flight = true;
                exact_http_read(st->rt, req_id);
            }
            return;
        }
        if (chunk.length > 0 && chunk.data) {
            st->chunks.push(std::vector<uint8_t>(chunk.data, chunk.data + chunk.length));
        }
        if (done) {
            st->finished = true;
            if (st->body_chan) st->body_chan->on_abort();
        }
        st->retain();
        if (!st->chunks.empty()) {
            st->waiters.wake_one();
        }
        if (st->finished) {
            st->waiters.wake_all();
        } else if (!st->waiters.empty() && !st->read_in_flight) {
            st->read_in_flight = true;
            exact_http_read(st->rt, req_id);
        }
        st->release();
        if (done) st->release();
    }
    static void on_body_want(exact_call *, uint64_t req_id, size_t max_bytes, void *ud) {
        auto *st = static_cast<StreamState *>(ud);
        if (st->body_chan) st->body_chan->on_want(st->rt, req_id, max_bytes);
    }
    static void on_progress(exact_call *, uint64_t, const exact_http_progress *p, void *ud) {
        auto *st = static_cast<StreamState *>(ud);
        if (!p || !st->progress_cb) return;
        Progress out{};
        out.upload = p->upload;
        out.bytes_done = p->bytes_done;
        if (p->has_total) out.bytes_total = p->bytes_total;
        st->retain();
        st->progress_cb.invoke(out);
        st->release();
    }
    static void on_file_done(exact_call *, uint64_t, uint64_t written, void *ud) {
        auto *st = static_cast<StreamState *>(ud);
        st->bytes_written = written;
        st->finished = true;
        if (st->body_chan) st->body_chan->on_abort();
        st->retain();
        st->waiters.wake_all();
        st->release();
        st->release();
    }
    static void on_failed(exact_call *, uint64_t, const exact_http_error *err, void *ud) {
        auto *st = static_cast<StreamState *>(ud);
        st->error = http_error_to_err(err);
        st->finished = true;
        st->read_in_flight = false;
        if (st->body_chan) st->body_chan->on_abort();
        st->retain();
        Error copy = *st->error;
        st->waiters.fail_all(copy);
        st->release();
        st->release();
    }
    static void on_drop(void *ud) {
        auto *st = static_cast<StreamState *>(ud);
        st->finished = true;
        st->read_in_flight = false;
        if (st->body_chan) st->body_chan->on_abort();
        st->retain();
        st->waiters.wake_all();
        st->release();
        st->release();
    }
};

} /* namespace detail_net */

class BodySender {
    detail_net::BodyChannelState *st_ = nullptr;
public:
    BodySender() noexcept = default;
    explicit BodySender(detail_net::BodyChannelState *st) noexcept : st_(st) {}
    BodySender(const BodySender &) = delete;
    BodySender &operator=(const BodySender &) = delete;
    BodySender(BodySender &&o) noexcept : st_(std::exchange(o.st_, nullptr)) {}
    BodySender &operator=(BodySender &&o) noexcept {
        if (this != &o) {
            if (st_) {
                st_->on_sender_close();
                st_->release();
            }
            st_ = std::exchange(o.st_, nullptr);
        }
        return *this;
    }
    ~BodySender() noexcept {
        if (st_) {
            st_->on_sender_close();
            st_->release();
            st_ = nullptr;
        }
    }

    struct SendAwaitable {
        detail_net::BodyChannelState *st;
        detail_net::Outgoing out;
        exact::detail::WaitNode wait;

        SendAwaitable(detail_net::BodyChannelState *s, std::vector<uint8_t> c)
            : st(s), out{ std::move(c) } {}
        bool await_ready() const noexcept {
            return !st || st->closed || st->sender_closed || out.bytes.empty();
        }
        std::coroutine_handle<> await_suspend(
            std::coroutine_handle<> h, exact::detail::PromiseBase *p
        ) {
            bool next = st->attached && st->wanted > 0u && st->send_waiters.empty();
            if (next && st->send_part(&out)) return h;
            st->send_waiters.push(&wait, h, p, 0u, false, &out);
            return std::noop_coroutine();
        }
        Result<void> await_resume() {
            if (wait.error) return std::move(*wait.error);
            if (out.sent > 0u && out.sent == out.bytes.size()) return Result<void>::ok();
            if (!st || st->closed) return Error::code("E_CLOSED", "upload stream closed");
            if (st->sender_closed) return Error::code("E_INVALID", "upload sender closed");
            return Result<void>::ok();
        }
    };

    SendAwaitable send(std::vector<uint8_t> bytes) const {
        return SendAwaitable(st_, std::move(bytes));
    }
    SendAwaitable send(std::string_view text) const {
        std::vector<uint8_t> bytes(
            reinterpret_cast<const uint8_t *>(text.data()),
            reinterpret_cast<const uint8_t *>(text.data()) + text.size());
        return SendAwaitable(st_, std::move(bytes));
    }
    void close() noexcept {
        if (!st_) return;
        st_->on_sender_close();
    }
};

class BodyStream {
    detail_net::BodyChannelState *st_ = nullptr;
    friend class Request;
public:
    BodyStream() noexcept = default;
    explicit BodyStream(detail_net::BodyChannelState *st) noexcept : st_(st) {}
    BodyStream(const BodyStream &) = delete;
    BodyStream &operator=(const BodyStream &) = delete;
    BodyStream(BodyStream &&o) noexcept : st_(std::exchange(o.st_, nullptr)) {}
    BodyStream &operator=(BodyStream &&o) noexcept {
        if (this != &o) {
            if (st_) st_->release();
            st_ = std::exchange(o.st_, nullptr);
        }
        return *this;
    }
    ~BodyStream() noexcept { if (st_) st_->release(); }
    detail_net::BodyChannelState *release_state() noexcept { return std::exchange(st_, nullptr); }
};

inline std::pair<BodySender, BodyStream> body_channel() {
    auto *st = new detail_net::BodyChannelState();
    st->refs = 2;
    return { BodySender(st), BodyStream(st) };
}

class StreamReply {
    detail_net::StreamState *st_ = nullptr;
public:
    uint16_t status = 0;
    std::vector<Header> headers;

    StreamReply() noexcept = default;
    explicit StreamReply(detail_net::StreamState *st) noexcept
        : st_(st), status(st->status), headers(st->headers) {}
    StreamReply(const StreamReply &) = delete;
    StreamReply &operator=(const StreamReply &) = delete;
    StreamReply(StreamReply &&o) noexcept
        : st_(std::exchange(o.st_, nullptr)), status(o.status), headers(std::move(o.headers)) {}
    StreamReply &operator=(StreamReply &&o) noexcept {
        if (this != &o) {
            cancel();
            st_ = std::exchange(o.st_, nullptr);
            status = o.status;
            headers = std::move(o.headers);
        }
        return *this;
    }
    ~StreamReply() noexcept { cancel(); }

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

    void cancel() noexcept {
        if (!st_) return;
        auto *st = std::exchange(st_, nullptr);
        if (!st->finished && st->rt && st->req_id) {
            exact_http_cancel(st->rt, st->req_id);
        }
        st->release();
    }

    struct ChunkAwaitable {
        detail_net::StreamState *st;
        exact::detail::WaitNode wait;

        explicit ChunkAwaitable(detail_net::StreamState *s) noexcept : st(s) {}
        bool await_ready() const noexcept {
            return !st || !st->chunks.empty() || (st->finished && !st->error);
        }
        std::coroutine_handle<> await_suspend(
            std::coroutine_handle<> h, exact::detail::PromiseBase *p
        ) {
            if (!st->chunks.empty()) return h;
            if (st->finished) {
                if (st->error) {
                    p->error = *st->error;
                    return p->complete_or_propagate();
                }
                return h;
            }
            st->waiters.push(&wait, h, p, 0u, true);
            if (!st->read_in_flight) {
                st->read_in_flight = true;
                exact_http_read(st->rt, st->req_id);
            }
            return std::noop_coroutine();
        }
        std::optional<std::vector<uint8_t>> await_resume() {
            if (!st || st->chunks.empty()) return std::nullopt;
            return st->chunks.pop();
        }
    };

    ChunkAwaitable chunk() noexcept { return ChunkAwaitable(st_); }
};

inline Request &&Request::body_stream(BodyStream stream) && {
    if (body_stream_) body_stream_->release();
    body_stream_ = stream.release_state();
    body_kind_ = EXACT_HTTP_BODY_STREAM;
    has_stream_len_ = false;
    stream_len_ = 0;
    has_body_ = false;
    return std::move(*this);
}

inline Request &&Request::body_stream(BodyStream stream, uint64_t length) && {
    if (body_stream_) body_stream_->release();
    body_stream_ = stream.release_state();
    body_kind_ = EXACT_HTTP_BODY_STREAM;
    has_stream_len_ = true;
    stream_len_ = length;
    has_body_ = false;
    return std::move(*this);
}

inline Request::~Request() noexcept {
    if (body_stream_) body_stream_->release();
}

namespace detail_net {
inline uint64_t start_stream(
    exact_runtime *rt, uint64_t call_id, Request &req, int response_kind,
    const char *save_path, StreamState *st
) {
    exact_http_req creq = exact_http_request(req.method_.c_str(), req.url_.c_str());
    for (const auto &hdr : req.headers_) {
        exact_http_header_str(
            &creq, exact::detail::to_exact_str(hdr.name), exact::detail::to_exact_str(hdr.value));
    }
    if (req.has_timeout_) {
        if (req.timeout_ms_ == 0) exact_http_no_timeout(&creq);
        else exact_http_timeout_ms(&creq, req.timeout_ms_);
    }
    exact_http_open_opts opts{};
    opts.body_kind = req.body_kind_;
    if (req.body_kind_ == EXACT_HTTP_BODY_BYTES && req.has_body_) {
        opts.body_data = req.body_.data();
        opts.body_len = req.body_.size();
    } else if (req.body_kind_ == EXACT_HTTP_BODY_STREAM) {
        opts.has_stream_len = req.has_stream_len_;
        opts.stream_len = req.stream_len_;
    } else if (req.body_kind_ == EXACT_HTTP_BODY_FILE) {
        opts.body_file_path = req.body_file_path_.c_str();
        opts.body_file_start = req.body_file_start_;
        opts.has_body_file_len = req.has_body_file_len_;
        opts.body_file_len = req.body_file_len_;
    }
    opts.response_kind = response_kind;
    opts.save_file_path = save_path;
    st->progress_cb = std::move(req.progress_cb_);
    opts.report_progress = static_cast<bool>(st->progress_cb);

    exact_http_stream_cbs cbs{};
    cbs.on_head = &StreamState::on_head;
    cbs.on_chunk = &StreamState::on_chunk;
    cbs.on_body_want = &StreamState::on_body_want;
    cbs.on_progress = st->progress_cb ? &StreamState::on_progress : nullptr;
    cbs.on_file_done = &StreamState::on_file_done;
    cbs.on_failed = &StreamState::on_failed;
    cbs.on_drop = &StreamState::on_drop;

    st->rt = rt;
    st->read_in_flight = (response_kind == EXACT_HTTP_RESPONSE_STREAM);
    uint64_t req_id = exact_http_open(rt, call_id, &creq, &opts, &cbs, st);
    st->req_id = req_id;
    exact_http_req_free(&creq);
    if (req.body_kind_ == EXACT_HTTP_BODY_STREAM && st->body_chan) {
        st->body_chan->attach(rt, req_id);
    }
    return req_id;
}
} /* namespace detail_net */

struct HttpAwaitable {
    struct WholeSlot {
        int refs = 2;
        bool active = true;
        bool unwrap_error = true;
        exact::detail::PromiseBase *parent = nullptr;
        std::coroutine_handle<> caller{};
        std::optional<Result<Reply>> *outcome = nullptr;
        void release() noexcept { if (--refs == 0) delete this; }
    };
    Request req;
    bool unwrap_error = true;
    WholeSlot *slot = nullptr;
    detail_net::StreamState *stream_st = nullptr;
    exact::detail::WaitNode wait;
    std::optional<Result<Reply>> outcome{};

    HttpAwaitable(Request r, bool unwrap) noexcept : req(std::move(r)), unwrap_error(unwrap) {}
    HttpAwaitable(const HttpAwaitable &) = delete;
    HttpAwaitable(HttpAwaitable &&o) noexcept
        : req(std::move(o.req)), unwrap_error(o.unwrap_error),
          slot(std::exchange(o.slot, nullptr)),
          stream_st(std::exchange(o.stream_st, nullptr)),
          wait(std::move(o.wait)), outcome(std::move(o.outcome)) {
        if (slot) slot->outcome = &outcome;
        if (stream_st) stream_st->reply_out = &outcome;
    }
    ~HttpAwaitable() noexcept {
        wait.unlink();
        if (slot) {
            slot->active = false;
            slot->release();
            slot = nullptr;
        }
        if (stream_st) {
            stream_st->reply_out = nullptr;
            if (!stream_st->finished && stream_st->rt && stream_st->req_id) {
                exact_http_cancel(stream_st->rt, stream_st->req_id);
            }
            stream_st->release();
        }
    }
    bool await_ready() const noexcept { return false; }
    std::coroutine_handle<> await_suspend(std::coroutine_handle<> h, exact::detail::PromiseBase *p) {
        if (req.build_err_) {
            outcome = Result<Reply>::err(*req.build_err_);
            if (unwrap_error) {
                p->error = req.build_err_;
                return p->complete_or_propagate();
            }
            return h;
        }
        if (req.body_kind_ == EXACT_HTTP_BODY_STREAM
            || req.body_kind_ == EXACT_HTTP_BODY_FILE
            || static_cast<bool>(req.progress_cb_)) {
            auto *st = new detail_net::StreamState();
            st->collect_whole = true;
            st->reply_out = &outcome;
            st->body_chan = std::exchange(req.body_stream_, nullptr);
            st->waiters.push(&wait, h, p, 0u, unwrap_error);
            stream_st = st;
            detail_net::start_stream(p->rt, p->call_id, req, EXACT_HTTP_RESPONSE_STREAM, nullptr, st);
            return std::noop_coroutine();
        }
        exact_http_req creq = exact_http_request(req.method_.c_str(), req.url_.c_str());
        for (const auto &hdr : req.headers_) {
            exact_http_header_str(
                &creq, exact::detail::to_exact_str(hdr.name), exact::detail::to_exact_str(hdr.value));
        }
        if (req.has_body_) exact_http_body(&creq, req.body_.data(), req.body_.size());
        if (req.has_timeout_) {
            if (req.timeout_ms_ == 0) exact_http_no_timeout(&creq);
            else exact_http_timeout_ms(&creq, req.timeout_ms_);
        }
        slot = new WholeSlot{ 2, true, unwrap_error, p, h, &outcome };
        exact_http_send_impl_(p->rt, p->call_id, &creq, &on_reply, &on_drop, slot);
        exact_http_req_free(&creq);
        return std::noop_coroutine();
    }
    static void on_reply(exact_call *, const exact_http_reply *r, void *ud) {
        auto *s = static_cast<WholeSlot *>(ud);
        if (!s->active) { s->release(); return; }
        s->active = false;
        auto *parent = s->parent;
        auto caller = s->caller;
        bool unwrap = s->unwrap_error;
        auto *out = s->outcome;
        s->release();
        if (!r->ok) {
            Error err = Error::network(
                exact_http_error_code(r->error_kind), static_cast<NetErrorKind>(r->error_kind),
                exact::detail::from_exact_str(r->error));
            if (unwrap) {
                parent->error = std::move(err);
                auto next = parent->complete_or_propagate();
                if (next && next != std::noop_coroutine()) next.resume();
                return;
            }
            *out = Result<Reply>::err(std::move(err));
            caller.resume();
            return;
        }
        Reply rep;
        rep.status = r->status;
        rep.headers = detail_net::copy_headers(r->headers, r->header_count);
        if (r->body.length > 0 && r->body.data) {
            rep.body = std::vector<uint8_t>(r->body.data, r->body.data + r->body.length);
        }
        *out = Result<Reply>::ok(std::move(rep));
        caller.resume();
    }
    static void on_drop(void *ud) {
        auto *s = static_cast<WholeSlot *>(ud);
        s->active = false;
        s->release();
    }
};

struct SendAwaiter : HttpAwaitable {
    explicit SendAwaiter(Request r) noexcept : HttpAwaitable(std::move(r), true) {}
    Reply await_resume() {
        if (slot) { slot->active = false; slot->release(); slot = nullptr; }
        return outcome->take_value();
    }
};
struct TrySendAwaiter : HttpAwaitable {
    explicit TrySendAwaiter(Request r) noexcept : HttpAwaitable(std::move(r), false) {}
    Result<Reply> await_resume() {
        if (slot) { slot->active = false; slot->release(); slot = nullptr; }
        if (wait.error) return Result<Reply>::err(std::move(*wait.error));
        return std::move(*outcome);
    }
};

struct OpenAwaiter {
    Request req;
    detail_net::StreamState *st = nullptr;
    exact::detail::WaitNode wait;

    explicit OpenAwaiter(Request r) noexcept : req(std::move(r)) {}
    OpenAwaiter(const OpenAwaiter &) = delete;
    OpenAwaiter(OpenAwaiter &&o) noexcept
        : req(std::move(o.req)), st(std::exchange(o.st, nullptr)), wait(std::move(o.wait)) {}
    ~OpenAwaiter() noexcept {
        wait.unlink();
        if (st) {
            if (!st->finished && st->rt && st->req_id) exact_http_cancel(st->rt, st->req_id);
            st->release();
        }
    }
    bool await_ready() const noexcept { return false; }
    std::coroutine_handle<> await_suspend(std::coroutine_handle<> h, exact::detail::PromiseBase *p) {
        if (req.build_err_) {
            p->error = req.build_err_;
            return p->complete_or_propagate();
        }
        st = new detail_net::StreamState();
        st->body_chan = std::exchange(req.body_stream_, nullptr);
        st->waiters.push(&wait, h, p, 0u, true);
        /* Use EXACT_SESSION so a returned StreamReply may outlive the opening call. */
        detail_net::start_stream(p->rt, EXACT_SESSION, req, EXACT_HTTP_RESPONSE_STREAM, nullptr, st);
        return std::noop_coroutine();
    }
    StreamReply await_resume() { return StreamReply(std::exchange(st, nullptr)); }
};

struct SaveToFileAwaiter {
    Request req;
    std::string path;
    detail_net::StreamState *st = nullptr;
    exact::detail::WaitNode wait;

    SaveToFileAwaiter(Request r, std::string p) noexcept : req(std::move(r)), path(std::move(p)) {}
    SaveToFileAwaiter(const SaveToFileAwaiter &) = delete;
    SaveToFileAwaiter(SaveToFileAwaiter &&o) noexcept
        : req(std::move(o.req)), path(std::move(o.path)),
          st(std::exchange(o.st, nullptr)), wait(std::move(o.wait)) {}
    ~SaveToFileAwaiter() noexcept {
        wait.unlink();
        if (st) {
            if (!st->finished && st->rt && st->req_id) exact_http_cancel(st->rt, st->req_id);
            st->release();
        }
    }
    bool await_ready() const noexcept { return false; }
    std::coroutine_handle<> await_suspend(std::coroutine_handle<> h, exact::detail::PromiseBase *p) {
        if (req.build_err_) {
            p->error = req.build_err_;
            return p->complete_or_propagate();
        }
        st = new detail_net::StreamState();
        st->save_file = true;
        st->body_chan = std::exchange(req.body_stream_, nullptr);
        st->waiters.push(&wait, h, p, 0u, true);
        detail_net::start_stream(p->rt, p->call_id, req, EXACT_HTTP_RESPONSE_FILE, path.c_str(), st);
        return std::noop_coroutine();
    }
    SavedFile await_resume() {
        auto *s = std::exchange(st, nullptr);
        SavedFile out{ s->status, std::move(s->headers), s->bytes_written };
        s->release();
        return out;
    }
};

inline SendAwaiter Request::send() && { return SendAwaiter(std::move(*this)); }
inline TrySendAwaiter Request::try_send() && { return TrySendAwaiter(std::move(*this)); }
inline OpenAwaiter Request::open() && { return OpenAwaiter(std::move(*this)); }
inline SaveToFileAwaiter Request::save_to_file(std::string_view path) && {
    return SaveToFileAwaiter(std::move(*this), std::string(path));
}

/* --- Background transfers (`exact::http::background_*` / `exact::transfers::*`) --- */
enum class TransferState { Queued, Running, Completed, Failed, Cancelled };

inline TransferState parse_transfer_state(std::string_view s) noexcept {
    if (s == "completed") return TransferState::Completed;
    if (s == "running") return TransferState::Running;
    if (s == "failed") return TransferState::Failed;
    if (s == "cancelled") return TransferState::Cancelled;
    return TransferState::Queued;
}

inline const char *transfer_state_name(TransferState s) noexcept {
    switch (s) {
        case TransferState::Completed: return "completed";
        case TransferState::Running: return "running";
        case TransferState::Failed: return "failed";
        case TransferState::Cancelled: return "cancelled";
        case TransferState::Queued: return "queued";
    }
    return "queued";
}

struct TransferInfo {
    std::string id;
    std::string direction;
    std::string url;
    std::string file_path;
    TransferState state = TransferState::Queued;
    uint64_t bytes_done = 0;
    std::optional<uint64_t> bytes_total;
    std::optional<uint16_t> status;
    std::optional<std::string> error;
    std::vector<Header> headers;
    std::optional<std::string> body_b64;

    std::optional<std::string_view> header(std::string_view name) const noexcept {
        return detail_net::find_header(headers, name);
    }
};

struct TransferEvent {
    enum class Kind { Progress, Completed, Failed, Cancelled };
    Kind kind = Kind::Progress;
    std::string id;
    uint64_t bytes_done = 0;
    std::optional<uint64_t> bytes_total;
    std::optional<uint16_t> status;
    std::string error;
    std::vector<Header> headers;
    std::optional<std::string> body_b64;

    std::optional<std::string_view> header(std::string_view name) const noexcept {
        return detail_net::find_header(headers, name);
    }
};

namespace detail_xfer {

inline TransferInfo from_c_info(const exact_transfer_info &c) {
    TransferInfo out;
    out.id = std::string(exact::detail::from_exact_str(c.id));
    out.direction = std::string(exact::detail::from_exact_str(c.direction));
    out.url = std::string(exact::detail::from_exact_str(c.url));
    out.file_path = std::string(exact::detail::from_exact_str(c.file_path));
    out.state = parse_transfer_state(exact::detail::from_exact_str(c.state));
    out.bytes_done = c.bytes_done;
    if (c.has_total) out.bytes_total = c.bytes_total;
    if (c.has_status) out.status = c.status;
    if (c.has_error) out.error = std::string(exact::detail::from_exact_str(c.error));
    out.headers = detail_net::copy_headers(c.headers, c.header_count);
    if (c.has_body_b64) out.body_b64 = std::string(exact::detail::from_exact_str(c.body_b64));
    return out;
}

struct XferSlot {
    int refs = 2;
    bool active = true;
    exact::detail::PromiseBase *parent = nullptr;
    std::coroutine_handle<> caller{};
    std::vector<uint8_t> *out = nullptr;
    void release() noexcept { if (--refs == 0) delete this; }
};

inline void xfer_on_reply_(exact_call *, const exact_transfer_reply *r, void *ud) {
    auto *s = static_cast<XferSlot *>(ud);
    if (!s->active) { s->release(); return; }
    s->active = false;
    auto *parent = s->parent;
    auto caller = s->caller;
    auto *out = s->out;
    s->release();
    if (!r->ok) {
        int kind = exact_transfer_error_kind(r->code);
        parent->error = Error::network(
            exact_transfer_error_code(r->code),
            static_cast<NetErrorKind>(kind),
            exact::detail::from_exact_str(r->message));
        auto next = parent->complete_or_propagate();
        if (next && next != std::noop_coroutine()) next.resume();
        return;
    }
    if (r->value.length > 0 && r->value.data) {
        *out = std::vector<uint8_t>(r->value.data, r->value.data + r->value.length);
    }
    caller.resume();
}

inline void xfer_on_drop_(void *ud) {
    auto *s = static_cast<XferSlot *>(ud);
    s->active = false;
    s->release();
}

template <class StartFn> struct XferAwaitable {
    StartFn start;
    XferSlot *slot = nullptr;
    std::vector<uint8_t> out;

    explicit XferAwaitable(StartFn s) : start(std::move(s)) {}
    XferAwaitable(const XferAwaitable &) = delete;
    XferAwaitable(XferAwaitable &&o) noexcept
        : start(std::move(o.start)), slot(std::exchange(o.slot, nullptr)), out(std::move(o.out)) {
        if (slot) slot->out = &out;
    }
    ~XferAwaitable() noexcept {
        if (slot) { slot->active = false; slot->release(); slot = nullptr; }
    }
    bool await_ready() const noexcept { return false; }
    std::coroutine_handle<> await_suspend(std::coroutine_handle<> h, exact::detail::PromiseBase *p) {
        slot = new XferSlot{ 2, true, p, h, &out };
        exact_call scratch{};
        exact_call *call = exact::detail::resolve_call(p->rt, p->call_id, &scratch);
        start(call, &xfer_on_reply_, &xfer_on_drop_, slot);
        return std::noop_coroutine();
    }
    std::vector<uint8_t> await_resume() {
        if (slot) { slot->active = false; slot->release(); slot = nullptr; }
        return std::move(out);
    }
};

template <class StartFn> XferAwaitable<StartFn> make_xfer_await(StartFn fn) {
    return XferAwaitable<StartFn>(std::move(fn));
}

struct EventSubState {
    exact_runtime *rt = nullptr;
    uint64_t sub_id = 0;
    size_t refs = 2;
    bool ended = false;
    exact::detail::Queue<TransferEvent> queue;
    exact::detail::WaitList waiters;

    void retain() noexcept { refs++; }
    void release() noexcept { if (--refs == 0) delete this; }
    static void on_event(exact_runtime *, const exact_transfer_event *ev, void *ud) {
        auto *st = static_cast<EventSubState *>(ud);
        TransferEvent out;
        out.id = std::string(exact::detail::from_exact_str(ev->id));
        out.bytes_done = ev->bytes_done;
        if (ev->has_total) out.bytes_total = ev->bytes_total;
        if (ev->has_status) out.status = ev->status;
        if (ev->has_error) out.error = std::string(exact::detail::from_exact_str(ev->error));
        out.headers = detail_net::copy_headers(ev->headers, ev->header_count);
        if (ev->has_body_b64) out.body_b64 = std::string(exact::detail::from_exact_str(ev->body_b64));
        if (ev->kind == EXACT_TRANSFER_EVENT_COMPLETED) out.kind = TransferEvent::Kind::Completed;
        else if (ev->kind == EXACT_TRANSFER_EVENT_FAILED) out.kind = TransferEvent::Kind::Failed;
        else if (ev->kind == EXACT_TRANSFER_EVENT_CANCELLED) out.kind = TransferEvent::Kind::Cancelled;
        else out.kind = TransferEvent::Kind::Progress;
        st->queue.push(std::move(out));
        st->retain();
        st->waiters.wake_one();
        st->release();
    }
    static void on_drop(void *ud) {
        auto *st = static_cast<EventSubState *>(ud);
        st->ended = true;
        st->retain();
        st->waiters.wake_all();
        st->release();
        st->release();
    }
};

} /* namespace detail_xfer */

class TransferEvents {
    detail_xfer::EventSubState *st_ = nullptr;
public:
    TransferEvents() noexcept = default;
    explicit TransferEvents(detail_xfer::EventSubState *st) noexcept : st_(st) {}
    TransferEvents(const TransferEvents &) = delete;
    TransferEvents &operator=(const TransferEvents &) = delete;
    TransferEvents(TransferEvents &&o) noexcept : st_(std::exchange(o.st_, nullptr)) {}
    TransferEvents &operator=(TransferEvents &&o) noexcept {
        if (this != &o) { close(); st_ = std::exchange(o.st_, nullptr); }
        return *this;
    }
    ~TransferEvents() noexcept { close(); }

    void close() noexcept {
        if (!st_) return;
        auto *st = std::exchange(st_, nullptr);
        if (!st->ended && st->rt && st->sub_id) exact_transfer_off_event(st->rt, st->sub_id);
        st->release();
    }

    struct NextAwaitable {
        detail_xfer::EventSubState *st;
        exact::detail::WaitNode wait;

        explicit NextAwaitable(detail_xfer::EventSubState *s) noexcept : st(s) {}
        bool await_ready() const noexcept { return !st || !st->queue.empty() || st->ended; }
        std::coroutine_handle<> await_suspend(
            std::coroutine_handle<> h, exact::detail::PromiseBase *p
        ) {
            if (!st->queue.empty() || st->ended) return h;
            st->waiters.push(&wait, h, p, 0u, false);
            return std::noop_coroutine();
        }
        std::optional<TransferEvent> await_resume() {
            if (!st || st->queue.empty()) return std::nullopt;
            return st->queue.pop();
        }
    };
    NextAwaitable next() noexcept { return NextAwaitable(st_); }
};

inline TransferEvents transfer_events() {
    exact_runtime *rt = exact::detail::active_rt_slot();
    auto *st = new detail_xfer::EventSubState();
    st->rt = rt;
    if (rt) {
        st->sub_id = exact_transfer_on_event(
            rt, &detail_xfer::EventSubState::on_event, &detail_xfer::EventSubState::on_drop, st);
    } else {
        st->ended = true;
        st->refs = 1;
    }
    return TransferEvents(st);
}

class TransferBuilder {
    bool is_upload_ = false;
    std::string id_;
    std::string method_;
    std::string url_;
    std::string file_path_;
    std::vector<Header> headers_;
    std::optional<std::string> notice_title_;
    std::optional<std::string> notice_body_;
public:
    TransferBuilder(bool upload, std::string url, std::string path)
        : is_upload_(upload), method_(upload ? "PUT" : "GET"),
          url_(std::move(url)), file_path_(std::move(path)) {}

    TransferBuilder &&id(std::string_view v) && { id_ = std::string(v); return std::move(*this); }
    TransferBuilder &&method(std::string_view v) && { method_ = std::string(v); return std::move(*this); }
    TransferBuilder &&header(std::string_view k, std::string_view v) && {
        headers_.push_back(Header{ std::string(k), std::string(v) });
        return std::move(*this);
    }

    /* Asks Android 14 and later for a user-initiated data transfer job with a progress
     * notification. Other systems ignore it. */
    TransferBuilder &&user_initiated(
        std::string_view title, std::optional<std::string_view> body = std::nullopt
    ) && {
        notice_title_ = std::string(title);
        notice_body_ = body ? std::optional<std::string>(std::string(*body)) : std::nullopt;
        return std::move(*this);
    }

    Task<TransferInfo> start() && {
        auto self = std::move(*this);
        auto raw = co_await detail_xfer::make_xfer_await(
            [self = std::move(self)](exact_call *c, exact_transfer_cb cb, exact_drop_cb dr, void *ud) {
                std::vector<exact_header> ch;
                ch.reserve(self.headers_.size());
                for (const auto &h : self.headers_) {
                    ch.push_back(exact_header{
                        exact::detail::to_exact_str(h.name),
                        exact::detail::to_exact_str(h.value),
                    });
                }
                exact_transfer_opts opts{};
                opts.upload = self.is_upload_;
                opts.id = self.id_.c_str();
                opts.method = self.method_.c_str();
                opts.url = self.url_.c_str();
                opts.headers = ch.data();
                opts.header_count = ch.size();
                opts.file_path = self.file_path_.c_str();
                opts.notice_title = self.notice_title_ ? self.notice_title_->c_str() : nullptr;
                opts.notice_body = self.notice_body_ ? self.notice_body_->c_str() : nullptr;
                exact_transfer_start(c, &opts, cb, dr, ud);
            });
        exact_val_r r{ raw.data(), raw.size(), 0u };
        exact_transfer_info cinfo{};
        if (!exact_transfer_decode_info(exact::detail::active_rt_slot(), &r, &cinfo)) {
            co_return Error::code("E_PROTOCOL", "invalid transfer info");
        }
        co_return detail_xfer::from_c_info(cinfo);
    }
};

inline TransferBuilder background_download(std::string_view url, std::string_view path) {
    return TransferBuilder(false, std::string(url), std::string(path));
}

inline TransferBuilder background_upload(std::string_view url, std::string_view path) {
    return TransferBuilder(true, std::string(url), std::string(path));
}

inline Task<std::optional<TransferInfo>> background_transfer(std::string_view id) {
    std::string tid(id);
    auto raw = co_await detail_xfer::make_xfer_await(
        [tid = std::move(tid)](exact_call *c, exact_transfer_cb cb, exact_drop_cb dr, void *ud) {
            exact_transfer_status(c, tid.c_str(), cb, dr, ud);
        });
    bool found = false;
    exact_transfer_info cinfo{};
    exact_bytes eb{ raw.empty() ? nullptr : raw.data(), raw.size() };
    if (!exact_transfer_decode_opt_info(exact::detail::active_rt_slot(), eb, &found, &cinfo)) {
        co_return Error::code("E_PROTOCOL", "invalid transfer status");
    }
    if (!found) co_return std::nullopt;
    co_return detail_xfer::from_c_info(cinfo);
}

inline Task<std::vector<TransferInfo>> background_transfers() {
    auto raw = co_await detail_xfer::make_xfer_await(
        [](exact_call *c, exact_transfer_cb cb, exact_drop_cb dr, void *ud) {
            exact_transfer_list(c, cb, dr, ud);
        });
    exact_val_r r{ raw.data(), raw.size(), 0u };
    uint32_t n = 0u;
    std::vector<TransferInfo> out;
    if (!exact_val_r_list(&r, &n)) co_return Error::code("E_PROTOCOL", "invalid transfer list");
    out.reserve(n);
    for (uint32_t i = 0u; i < n; i++) {
        exact_transfer_info cinfo{};
        if (!exact_transfer_decode_info(exact::detail::active_rt_slot(), &r, &cinfo)) {
            co_return Error::code("E_PROTOCOL", "invalid transfer entry");
        }
        out.push_back(detail_xfer::from_c_info(cinfo));
    }
    co_return out;
}

inline Task<bool> cancel_background_transfer(std::string_view id) {
    std::string tid(id);
    auto raw = co_await detail_xfer::make_xfer_await(
        [tid = std::move(tid)](exact_call *c, exact_transfer_cb cb, exact_drop_cb dr, void *ud) {
            exact_transfer_cancel(c, tid.c_str(), cb, dr, ud);
        });
    exact_val_r r{ raw.data(), raw.size(), 0u };
    bool ok = false;
    if (!exact_val_r_bool(&r, &ok)) co_return Error::code("E_PROTOCOL", "invalid cancel reply");
    co_return ok;
}

inline Task<bool> forget_background_transfer(std::string_view id) {
    std::string tid(id);
    auto raw = co_await detail_xfer::make_xfer_await(
        [tid = std::move(tid)](exact_call *c, exact_transfer_cb cb, exact_drop_cb dr, void *ud) {
            exact_transfer_forget_cb(c, tid.c_str(), cb, dr, ud);
        });
    exact_val_r r{ raw.data(), raw.size(), 0u };
    bool ok = false;
    if (!exact_val_r_bool(&r, &ok)) co_return Error::code("E_PROTOCOL", "invalid forget reply");
    co_return ok;
}

} /* namespace http */

namespace transfers {
using http::TransferEvent;
using http::TransferEvents;
using http::TransferInfo;
using http::TransferState;
using http::background_download;
using http::background_transfer;
using http::background_transfers;
using http::background_upload;
using http::cancel_background_transfer;
using http::forget_background_transfer;
using http::transfer_events;
} /* namespace transfers */

} /* namespace exact */

#endif /* EXACT_NET_HPP */
