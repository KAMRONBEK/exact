/* C++20 rules library answering all 12 rules of `app-library/fixtures/net_rules.rs` (LLP 1279 step 6d). */
#include "exact_app.hpp"
#include <algorithm>

namespace {

std::string text_of(const std::optional<exact::socket::Message> &m) {
    return (m && !m->is_binary) ? m->text : "none";
}

std::string text_of(const std::optional<std::vector<uint8_t>> &b) {
    if (!b) return "none";
    return std::string(reinterpret_cast<const char *>(b->data()), b->size());
}

void pkg_call_send(
    exact_call *call, const uint8_t *args, size_t args_len,
    const exact_bytes *views, size_t view_count,
    exact_pkg_cb on_reply, exact_drop_cb on_drop, void *ud
) {
    exact_package_call(call, "@test/bytes", "send", args, args_len, views, view_count, on_reply, on_drop, ud);
}

void pkg_call_go(
    exact_call *call, const uint8_t *args, size_t args_len,
    const exact_bytes *views, size_t view_count,
    exact_pkg_cb on_reply, exact_drop_cb on_drop, void *ud
) {
    exact_package_call(call, "@test/bytes", "go", args, args_len, views, view_count, on_reply, on_drop, ud);
}

uint64_t pkg_sub_news(
    exact_call *call, const uint8_t *args, size_t args_len,
    const exact_bytes *views, size_t view_count,
    exact_pkg_event_cb on_event, exact_drop_cb on_drop, void *ud
) {
    return exact_package_subscribe(
        call, "@test/bytes", "news", args, args_len, views, view_count, on_event, on_drop, ud);
}

struct RulesApp {
    std::optional<exact::socket::Socket> kept;

    static exact::Task<std::string> recv_one(const exact::socket::Socket *sock) {
        co_return text_of(co_await sock->recv());
    }

    static exact::Task<std::string> chunk_one(exact::http::StreamReply *reply) {
        co_return text_of(co_await reply->chunk());
    }

    static exact::Task<std::optional<std::vector<uint8_t>>> chunk_task(exact::http::StreamReply *reply) {
        co_return co_await reply->chunk();
    }

    static exact::Task<std::optional<std::string>> event_task(exact::packages::Subscription<std::string> *sub) {
        co_return co_await sub->next();
    }

    static exact::Task<std::string> send_code(const exact::http::BodySender *sender) {
        auto r = co_await sender->send("nobody reads this");
        if (r.is_ok()) co_return "sent";
        co_return r.error().code_str();
    }

    static exact::Task<std::string> open_and_drain_refused(
        exact::http::BodyStream body, const exact::http::BodySender *sender
    ) {
        auto reply = co_await exact::http::post("https://api.test/").body_stream(std::move(body)).open();
        while ((co_await reply.chunk()).has_value()) {}
        co_return std::to_string(reply.status) + " " + (co_await send_code(sender));
    }

    static exact::Task<std::string> open_and_close_upload(
        exact::http::BodyStream body, exact::http::BodySender *sender
    ) {
        auto reply = co_await exact::http::post("https://api.test/").body_stream(std::move(body)).open();
        sender->close();
        co_return std::to_string(reply.status);
    }

    exact::Task<std::string> call(std::string source) {
        if (source == "rules open and keep") {
            kept = co_await exact::socket::connect("wss://chat.test/live");
            co_await exact::sleep_ms(3600000);
            co_return "";
        }
        if (source == "rules read kept") {
            if (!kept) co_return "none";
            co_return text_of(co_await kept->recv());
        }
        if (source == "rules two socket readers") {
            auto sock = co_await exact::socket::connect("wss://chat.test/live");
            auto [a, b] = co_await exact::join(recv_one(&sock), recv_one(&sock));
            if (b < a) std::swap(a, b);
            co_return a + " " + b;
        }
        if (source == "rules two reply readers") {
            auto reply = co_await exact::http::get("https://api.test/").open();
            auto reader_pair = [&]() -> exact::Task<std::string> {
                auto [a, b] = co_await exact::join(chunk_one(&reply), chunk_one(&reply));
                if (b < a) std::swap(a, b);
                co_return a + " " + b;
            };
            auto sleeper = []() -> exact::Task<int> {
                co_await exact::sleep_ms(1);
                co_return 0;
            };
            auto [pair_res, _] = co_await exact::join(reader_pair(), sleeper());
            co_return pair_res;
        }
        if (source == "rules stopped read") {
            auto reply = co_await exact::http::get("https://api.test/").open();
            (void)co_await exact::timeout(1, chunk_task(&reply));
            co_await exact::sleep_ms(1);
            co_return text_of(co_await reply.chunk());
        }
        if (source == "rules read in time") {
            auto reply = co_await exact::http::get("https://api.test/").open();
            auto first = co_await exact::timeout(1, chunk_task(&reply));
            if (first.is_ok() && first.value().has_value()) co_return text_of(first.value());
            co_return text_of(co_await reply.chunk());
        }
        if (source == "rules refused upload") {
            auto [sender, body] = exact::http::body_channel();
            auto [first_code, status_and_second] = co_await exact::join(
                send_code(&sender),
                open_and_drain_refused(std::move(body), &sender));
            auto sp = status_and_second.find(' ');
            std::string status = status_and_second.substr(0, sp);
            std::string second_code = status_and_second.substr(sp + 1);
            co_return status + " " + first_code + " " + second_code;
        }
        if (source == "rules closed upload") {
            auto [sender, body] = exact::http::body_channel();
            auto [first_code, status] = co_await exact::join(
                send_code(&sender),
                open_and_close_upload(std::move(body), &sender));
            co_return status + " " + first_code;
        }
        if (source == "rules package bytes") {
            exact_buf a;
            exact_buf_init(&a);
            exact_val_w_list(&a, 1u);
            exact_val_w_cstr(&a, "@0");
            std::vector<std::vector<uint8_t>> views;
            views.push_back(std::vector<uint8_t>{ 't', 'o' });
            auto rep = co_await exact::packages::detail::call_args_c(pkg_call_send, a, std::move(views));
            exact_val_r r{ rep.value.data(), rep.value.size(), 0u };
            std::vector<uint8_t> decoded;
            if (!exact::packages::detail::PkgCodec<std::vector<uint8_t>>::read(
                    exact::detail::active_rt_slot(), &r, rep.views, &decoded)) {
                co_return exact::Error::code("E_DECODE", "failed to decode package bytes");
            }
            co_return std::string(reinterpret_cast<const char *>(decoded.data()), decoded.size());
        }
        if (source == "rules package events") {
            exact_buf a;
            exact_buf_init(&a);
            exact_val_w_list(&a, 0u);
            auto events = exact::packages::detail::subscribe_c<std::string>(pkg_sub_news, a, {});
            (void)co_await exact::timeout(1, event_task(&events));
            exact_buf go_a;
            exact_buf_init(&go_a);
            exact_val_w_list(&go_a, 0u);
            (void)co_await exact::packages::detail::call_args_c(pkg_call_go, go_a, {});
            std::string joined;
            for (;;) {
                auto next = co_await exact::try_(event_task(&events));
                if (next.is_err()) {
                    if (!joined.empty()) joined.push_back(' ');
                    joined += next.error().code_str();
                    break;
                }
                if (!next.value().has_value()) break;
                if (!joined.empty()) joined.push_back(' ');
                joined += *next.value();
            }
            co_return joined;
        }
        if (source == "rules stopped event") {
            exact_buf a;
            exact_buf_init(&a);
            exact_val_w_list(&a, 0u);
            auto events = exact::packages::detail::subscribe_c<std::string>(pkg_sub_news, a, {});
            (void)co_await exact::timeout(1, event_task(&events));
            co_await exact::sleep_ms(1);
            auto ev = co_await events.next();
            co_return ev ? *ev : "none";
        }
        if (source == "rules http error") {
            auto open_task = []() -> exact::Task<exact::http::StreamReply> {
                co_return co_await exact::http::get("https://api.test/").open();
            };
            auto r = co_await exact::try_(open_task());
            if (r.is_ok()) co_return "ok";
            std::string k = r.error().kind() == exact::NetErrorKind::Unsent
                ? "unsent" : r.error().kind_name();
            co_return r.error().code_str() + " " + k;
        }
        if (source == "rules socket error") {
            auto r = co_await exact::socket::connect("wss://chat.test/live").try_connect();
            if (r.is_ok()) co_return "ok";
            std::string k = r.error().kind() == exact::NetErrorKind::HttpStatus
                ? "http status" : r.error().kind_name();
            std::string out = r.error().code_str() + " " + k + " "
                + std::to_string(r.error().status().value_or(0));
            if (auto hdr = r.error().header("x-reason")) {
                out.push_back(' ');
                out.append(hdr->data(), hdr->size());
            }
            co_return out;
        }
        if (source == "rules transfer error") {
            auto r = co_await exact::try_(exact::http::background_transfers());
            if (r.is_ok()) co_return "ok";
            std::string k = r.error().kind() == exact::NetErrorKind::RefusedByGrant
                ? "refused by grant" : r.error().kind_name();
            co_return r.error().code_str() + " " + k;
        }
        if (source == "rules transfer notice") {
            auto r = co_await exact::try_(
                exact::http::background_upload("https://api.test/photos", "photos.zip")
                    .id("photos")
                    .user_initiated("Sending photos", "42 pictures")
                    .start());
            co_return r.is_ok() ? std::string("ok") : r.error().code_str();
        }
        co_return exact::Error::code("E_ARGUMENTS", source);
    }
};

bool dispatch(
    void *raw_state, exact_call *call, exact_str source,
    exact_val_r *, const exact_view *, size_t
) {
    auto *st = static_cast<exact::detail::CppRtState *>(raw_state);
    auto *app = static_cast<RulesApp *>(st->user_app);
    std::string src(source.data ? source.data : "", source.len);
    exact::detail::run_call_task<std::string>(call, app->call(std::move(src)));
    return true;
}

const exact_source_export_ RULES_SRCS[] = {
    { "rules open and keep", "" },
    { "rules read kept", "" },
    { "rules two socket readers", "" },
    { "rules two reply readers", "" },
    { "rules stopped read", "" },
    { "rules read in time", "" },
    { "rules refused upload", "" },
    { "rules closed upload", "" },
    { "rules package bytes", "" },
    { "rules package events", "" },
    { "rules stopped event", "" },
    { "rules http error", "" },
    { "rules socket error", "" },
    { "rules transfer error", "" },
    { "rules transfer notice", "" },
};

void *rules_open(const exact_host *host) {
    exact_hooks_ h{};
    h.app_size = sizeof(exact::detail::CppRtState);
    h.app_open = &exact::detail::cpp_app_open<RulesApp>;
    h.app_close = &exact::detail::cpp_app_close;
    h.dispatch = &dispatch;
    return exact::detail::guarded_open(host, h);
}

} /* namespace */

EXACT_EMIT_LIBRARY_NAMED_(
    exact_library_rules_cpp,
    rules_open, exact::detail::guarded_turn,
    exact::detail::guarded_release, exact::detail::guarded_close,
    RULES_SRCS, sizeof(RULES_SRCS) / sizeof(RULES_SRCS[0]),
    nullptr, nullptr, nullptr, 0u
);
