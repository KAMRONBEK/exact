/* C++20 host behavioral test covering every Section D capability on a real Carrier. */
#include "exact_types.hpp"
#include <cstdint>
#include <string>
#include <thread>
#include <vector>

struct SecDApp {
    exact::Task<std::string> probeLife() {
        auto evs = exact::life::events();
        auto e1 = co_await evs.next();
        auto e2 = co_await evs.next();
        std::string s = "life:";
        s += (e1 && e1->kind == exact::life::EventKind::Background) ? "bg:" : "bad:";
        s += (e2 && e2->kind == exact::life::EventKind::MemoryWarning) ? "mem" : "bad";
        co_return s;
    }

    exact::Task<std::string> probeFiles() {
        std::string out = "files:";
        {
            auto w = co_await exact::files::watch("docs", true);
            auto ch = co_await w.next();
            out += (ch && ch->kind == exact::files::ChangeKind::Modified) ? "mod:" : "bad:";
            out += ch ? ch->path : "";
        }
        exact::files::PickOptions opts;
        opts.directory = false;
        opts.multiple = true;
        opts.writable = true;
        opts.types = { "image/png" };
        auto picked = co_await exact::files::pick(opts);
        out += ":" + picked[0].token + ":" + picked[0].name;
        {
            auto h = co_await exact::files::open_picked(picked[0].token, true);
            out += ":" + std::to_string(h.lease_id()) + ":" + h.path.value_or("")
                + ":" + std::to_string(h.fd.value_or(-1));
        }
        auto d = co_await exact::files::dirs();
        auto a = co_await exact::files::asset_string("hi.txt");
        out += ":" + d.data + ":" + a;
        co_return out;
    }

    exact::Task<std::string> probeProgress() {
        auto [tx, rx] = exact::http::body_channel();
        std::string prog = "none";
        auto req = exact::http::post("https://api.test/up")
            .body_stream(std::move(rx), 11u)
            .on_progress([&](exact::http::Progress p) {
                prog = std::string(p.upload ? "up:" : "dn:")
                    + std::to_string(p.bytes_done) + "/"
                    + std::to_string(p.bytes_total.value_or(0));
            });
        auto open_task = std::move(req).open();
        auto send_body = [](exact::http::BodySender s) -> exact::Task<void> {
            std::vector<uint8_t> raw = { 0x00, 0xff, 0xfe, 0x7f };
            (void)co_await s.send(raw);
            s.close();
        };
        exact::spawn(send_body(std::move(tx)));
        auto rep = co_await std::move(open_task);
        std::string body;
        while (auto chunk = co_await rep.chunk()) {
            body.append(reinterpret_cast<const char *>(chunk->data()), chunk->size());
        }
        co_return "prog:" + prog + ":" + std::to_string(rep.status) + ":" + body;
    }

    exact::Task<std::string> probeTransfer() {
        auto evs = exact::http::transfer_events();
        auto info = co_await exact::http::background_upload("https://api.test/bgup", "/tmp/in.bin")
            .id("up-1")
            .method("POST")
            .header("X-Up", "tok")
            .start();
        auto ev1 = co_await evs.next();
        auto ev2 = co_await evs.next();
        (void)co_await exact::http::forget_background_transfer("up-1");
        std::string nost = (ev1 && !ev1->status.has_value()) ? "nostatus=0" : "nostatus=BAD";
        std::string out = "xfer:" + info.id + ":" + info.direction + ":"
            + exact::http::transfer_state_name(info.state)
            + ":" + std::string(info.header("x-info").value_or(""))
            + ":" + nost
            + ":" + std::to_string(ev2 && ev2->status ? *ev2->status : 0u)
            + ":" + std::string(ev2 ? ev2->header("x-srv").value_or("") : "")
            + ":" + (ev2 && ev2->body_b64 ? *ev2->body_b64 : "")
            + ":forgot";
        co_return out;
    }

    exact::Task<std::string> probeWs() {
        auto sock = co_await exact::socket::connect("wss://chat.test/live")
            .header("X-Ws", "h1")
            .protocol("chat.v2")
            .protocol("chat.v1");
        std::vector<uint8_t> raw = { 0x00, 0xff, 0xfe, 0x7f };
        co_await sock.send_binary(raw);
        co_await sock.send_ping({ 'p', '1' });
        co_await sock.send_pong({ 'p', '2' });
        auto msg = co_await sock.recv();
        auto ci = sock.closed_info();
        std::string out = "ws:" + sock.protocol()
            + ":" + std::string(sock.header("x-server-tag").value_or(""))
            + ":" + (!msg && ci && ci->clean ? "clean" : "dirty");
        co_return out;
    }

    exact::Task<std::string> probeSecretsBg() {
        auto opts = exact::secrets::Options()
            .accessible(exact::secrets::Accessible::WhenUnlockedThisDeviceOnly)
            .unlock(exact::secrets::UnlockPolicy::UserPresence)
            .prompt("auth-now")
            .access_group("grp.shared");
        co_await exact::secrets::write_with("k1", "v1", opts);
        co_await exact::secrets::del_with("k1", opts);
        (void)co_await exact::secrets::keys::make("ek1", opts);
        std::vector<uint8_t> ct = { 1, 2, 3 };
        auto dec = co_await exact::secrets::keys::decrypt("ek1", ct, opts);
        std::string dec_s(reinterpret_cast<const char *>(dec.data()), dec.size());
        co_await exact::background::request(
            "sync-1", exact::background::TaskSpec::refresh("h").earliest_ms(500).requires_network(true));
        auto av = co_await exact::background::availability();
        co_return "secbg:" + dec_s + ":" + av.lifetime + ":" + av.reason;
    }

    exact::Task<void> probeStream(exact::EveryStream<exact::Bytes> out) {
        std::vector<uint8_t> raw = { 0x01, 0x00, 0xff };
        (void)co_await out.send(exact::Bytes{ std::move(raw) });
        out.close();
    }

    exact::Task<std::string> probeRefresh() {
        exact::refresh_many({ "probeLife", "probeFiles" });
        auto r = exact::refresher();
        bool woke = false;
        auto guard = exact::on_wake([&]() { woke = true; });
        std::thread th([r = std::move(r)]() {
            r.refresh_many({ "probeWs", "probePackage" });
            r.wake();
        });
        th.detach();
        while (!woke) {
            co_await exact::sleep_ms(1);
        }
        co_return "woken";
    }

    static exact::Task<int> throw_on_main() {
        co_return co_await exact::platform::main_thread([](exact::platform::Platform) -> int {
            return std::vector<int>().at(3);
        });
    }
    exact::Task<std::string> probeMainStop() {
        auto r = co_await exact::try_(throw_on_main());
        co_return r.is_err() && r.error().code_str() == "E_PANIC" ? "main:stopped" : "main:answered";
    }
    exact::Task<std::string> probeSendKind() {
        auto r = co_await exact::http::get("https://api.test/slow").try_send();
        if (r.is_ok()) co_return "ok";
        co_return "send:" + std::to_string(static_cast<int>(r.error().kind())) + ":"
            + std::string(r.error().message());
    }
    exact::Task<std::string> probeDropStop() {
        co_await exact::sleep_ms(3600000);
        co_return "";
    }

    exact::Task<std::string> probePlatform() {
        auto sum = co_await exact::platform::main_thread([](exact::platform::Platform p) -> uint64_t {
            return static_cast<uint64_t>(p.kind())
                + reinterpret_cast<uintptr_t>(p.android_application())
                + reinterpret_cast<uintptr_t>(p.android_activity())
                + reinterpret_cast<uintptr_t>(p.java_vm())
                + reinterpret_cast<uintptr_t>(p.class_loader())
                + reinterpret_cast<uintptr_t>(p.ios_window_scene())
                + reinterpret_cast<uintptr_t>(p.ios_window())
                + reinterpret_cast<uintptr_t>(p.ios_view_controller())
                + reinterpret_cast<uintptr_t>(p.macos_window())
                + reinterpret_cast<uintptr_t>(p.windows_hwnd())
                + reinterpret_cast<uintptr_t>(p.linux_gtk_window()) + reinterpret_cast<uintptr_t>(p.watchos_application()) + reinterpret_cast<uintptr_t>(p.watchos_device());
        });
        co_return "plat:" + std::to_string(sum);
    }

    exact::Task<std::string> probePackage() {
        exact_buf a;
        exact_buf_init(&a);
        exact_val_w_list(&a, 1u);
        exact_val_w_cstr(&a, "@0");
        std::vector<uint8_t> args(a.data, a.data + a.len);
        exact_buf_free(&a);
        std::vector<std::vector<uint8_t>> views = { { 'b', 'i', 'n', '-', 'i', 'n' } };
        auto rep = co_await exact::packages::call("@test/raw", "echo", args, views);
        exact_val_r r{ rep.value.data(), rep.value.size(), 0u };
        exact_str tok{};
        if (!exact_val_r_str(&r, &tok)) co_return exact::Error::code("E_BAD", "no tok");
        auto bytes = exact::packages::resolve_bytes(
            std::string_view(tok.data, tok.len), rep.views);
        if (!bytes) co_return exact::Error::code("E_BAD", "no bytes");
        co_return "pkg:" + std::string(reinterpret_cast<const char *>(bytes->data()), bytes->size());
    }
};

EXACT_EXPORT(
    SecDApp,
    probeLife, probeFiles, probeProgress, probeTransfer, probeWs,
    probeSecretsBg, probeStream, probeRefresh, probePlatform, probeMainStop, probeDropStop, probeSendKind, probePackage
);
