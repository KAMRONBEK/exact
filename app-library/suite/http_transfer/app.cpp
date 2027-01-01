/* Typed C++20 suite program for `http_transfer` (LLP 1279 step 6d). */
#include "exact_types.hpp"

struct TransferApp {
    exact::Task<std::string> transferOp(std::string op) {
        if (op == "start") {
            auto events = exact::http::transfer_events();
            auto info = co_await exact::http::background_download(
                            "https://api.example.test/archive.bin", "archive.bin")
                            .id("bg-1")
                            .start();
            if (info.state == exact::http::TransferState::Completed) {
                co_return info.id + ":" + std::to_string(info.status.value_or(200u)) + ":"
                    + std::to_string(info.bytes_done);
            }
            while (auto ev = co_await events.next()) {
                if (ev->id != "bg-1") continue;
                if (ev->kind == exact::http::TransferEvent::Kind::Completed) {
                    co_return ev->id + ":" + std::to_string(ev->status.value_or(200u)) + ":"
                        + std::to_string(ev->bytes_done);
                }
                if (ev->kind == exact::http::TransferEvent::Kind::Failed) {
                    co_return exact::Error::code("E_TRANSFER", ev->error);
                }
            }
            co_return exact::Error::code("E_TRANSFER", "transfer stream ended");
        }
        if (op == "find") {
            auto found = co_await exact::http::background_transfer("bg-1");
            if (!found) co_return exact::Error::code("E_MISSING", "bg-1 missing after reload");
            auto list = co_await exact::http::background_transfers();
            bool in_list = false;
            for (const auto &t : list) {
                if (t.id == "bg-1") { in_list = true; break; }
            }
            if (!in_list) co_return exact::Error::code("E_MISSING", "bg-1 missing from list");
            const char *state = exact::http::transfer_state_name(found->state);
            auto body = co_await exact::files::private_files::read_string("archive.bin");
            co_return std::string("found:") + state + ":" + (body ? *body : "");
        }
        if (op == "cancel") {
            (void)co_await exact::http::background_download(
                "https://api.example.test/slow.bin", "slow.bin")
                .id("bg-2")
                .start();
            bool ok = co_await exact::http::cancel_background_transfer("bg-2");
            if (!ok) co_return exact::Error::code("E_CANCEL", "cancel returned false");
            auto found = co_await exact::http::background_transfer("bg-2");
            if (!found || found->state != exact::http::TransferState::Cancelled) {
                co_return exact::Error::code("E_CANCEL", "transfer not marked cancelled");
            }
            co_return "cancelled";
        }
        co_return exact::Error::code("E_BAD_OP", op);
    }
};

EXACT_EXPORT(TransferApp, transferOp);
