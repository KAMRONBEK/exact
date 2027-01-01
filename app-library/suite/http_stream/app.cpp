/* Typed C++20 suite program for `http_stream` (LLP 1279 step 6d). */
#include "exact_types.hpp"

struct StreamApp {
    std::optional<exact::http::StreamReply> kept;

    exact::Task<std::string> streamOp(std::string op) {
        if (op == "open") {
            auto reply = co_await exact::http::get("https://api.example.test/stream").open();
            std::string mode(reply.header("x-mode").value_or(""));
            auto first = co_await reply.chunk();
            std::string first_str;
            if (first && !first->empty()) {
                first_str.assign(reinterpret_cast<const char *>(first->data()), first->size());
            }
            uint16_t status = reply.status;
            kept = std::move(reply);
            co_return std::to_string(status) + ":" + mode + ":" + first_str;
        }
        if (op == "next") {
            if (!kept) co_return exact::Error::code("E_STATE", "no open stream");
            auto part = co_await kept->chunk();
            std::string text;
            if (part && !part->empty()) {
                text.assign(reinterpret_cast<const char *>(part->data()), part->size());
            }
            co_return text;
        }
        if (op == "rest") {
            if (!kept) co_return exact::Error::code("E_STATE", "no open stream");
            auto reply = std::move(*kept);
            kept.reset();
            std::string out;
            while (auto part = co_await reply.chunk()) {
                if (!part->empty()) {
                    out.append(reinterpret_cast<const char *>(part->data()), part->size());
                }
            }
            co_return out + ":eof";
        }
        if (op == "whole") {
            auto reply = co_await exact::http::get("https://api.example.test/stream").send();
            co_return std::to_string(reply.status) + ":" + std::string(reply.text());
        }
        co_return exact::Error::code("E_BAD_OP", op);
    }
};

EXACT_EXPORT(StreamApp, streamOp);
