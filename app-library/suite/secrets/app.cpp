/* Typed C++20 suite program for `secrets` (LLP 1279 step 6d). */
#include "exact_types.hpp"

struct SecretsApp {
    exact::Task<std::string> secretOp(std::string op) {
        if (op == "read") {
            auto got = co_await exact::secrets::read_string("token");
            co_return got ? std::move(*got) : "missing";
        }
        if (op == "big") {
            std::vector<uint8_t> payload(72u * 1024u, static_cast<uint8_t>('K'));
            co_await exact::secrets::write("token", payload);
            auto got = co_await exact::secrets::read("token");
            co_return "big:" + std::to_string(got ? got->size() : 0u);
        }
        if (op == "denied") {
            auto res = co_await exact::try_(exact::secrets::read("ungranted"));
            if (res.is_err() && res.error().code_str() == "E_DENIED") co_return "denied";
            if (res.is_ok()) co_return exact::Error::code("E_BUG", "ungranted key succeeded");
            co_return res.take_error();
        }
        if (op == "save") {
            co_await exact::secrets::write("token", "after-reload");
            co_return "saved";
        }
        if (op == "delete") {
            co_await exact::secrets::del("token");
            co_return "deleted";
        }
        if (op == "keys") {
            exact::secrets::keys::KeyOptions opts;
            auto k1 = co_await exact::secrets::keys::make("hw_key", opts);
            auto k2 = co_await exact::secrets::keys::make("hw_peer", opts);
            auto sig = co_await exact::secrets::keys::sign("hw_key", "challenge", opts);
            auto s1 = co_await exact::secrets::keys::agree("hw_key", k2.public_key, opts);
            auto s2 = co_await exact::secrets::keys::agree("hw_peer", k1.public_key, opts);
            co_await exact::secrets::keys::del("hw_key", opts);
            auto gone = !(co_await exact::secrets::keys::public_key("hw_key")).has_value();
            bool same = s1.size() == 32u && s2.size() == 32u
                && memcmp(s1.data(), s2.data(), 32u) == 0;
            if (k1.public_key.size() == 65u && !sig.empty() && same && gone) {
                co_return "keys-ok";
            }
            co_return "keys-bad";
        }
        co_return exact::Error::code("E_BAD_OP", op);
    }
};

EXACT_EXPORT(SecretsApp, secretOp);
