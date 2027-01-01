/* Typed C++20 suite program for `websocket` (LLP 1279 step 6d). */
#include "exact_types.hpp"

struct WsApp {
    std::optional<exact::socket::Socket> kept;

    exact::Task<std::string> wsOp(std::string op) {
        if (op == "open") {
            auto sock = co_await exact::socket::connect("wss://chat.example.test/live")
                            .protocol("chat.v1");
            std::string proto = sock.protocol();
            auto first = co_await sock.recv();
            if (!first || first->is_binary) {
                co_return exact::Error::code("E_MSG", "expected text frame");
            }
            std::string text = std::move(first->text);
            kept = std::move(sock);
            co_return proto + ":" + text;
        }
        if (op == "exchange") {
            if (!kept) co_return exact::Error::code("E_STATE", "no open socket");
            co_await kept->send_text("ping-from-app");
            auto second = co_await kept->recv();
            if (!second || second->is_binary) {
                co_return exact::Error::code("E_MSG", "expected text frame");
            }
            co_return std::move(second->text);
        }
        if (op == "close") {
            if (!kept) co_return exact::Error::code("E_STATE", "no open socket");
            auto sock = std::move(*kept);
            kept.reset();
            auto info = co_await sock.close(4001u, "done");
            co_return "closed:" + std::to_string(info.code) + ":" + info.reason;
        }
        if (op == "denied") {
            auto res = co_await exact::socket::connect("wss://evil.example.test/nope")
                           .try_connect();
            if (res.is_ok()) co_return exact::Error::code("E_UNEXPECTED", "denied socket succeeded");
            co_return "denied";
        }
        co_return exact::Error::code("E_BAD_OP", op);
    }
};

EXACT_EXPORT(WsApp, wsOp);
