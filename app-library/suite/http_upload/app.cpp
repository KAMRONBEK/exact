/* Typed C++20 suite program for `http_upload` (LLP 1279 step 6d). */
#include "exact_types.hpp"

struct UploadApp {
    static exact::Task<void> feed_parts(exact::http::BodySender tx) {
        (void)co_await tx.send("{\"part\":\"A-");
        (void)co_await tx.send("B\"}");
        tx.close();
    }

    exact::Task<std::string> uploadOp(std::string op) {
        if (op == "stream") {
            auto [tx, body] = exact::http::body_channel();
            exact::spawn(feed_parts(std::move(tx)));
            auto reply = co_await exact::http::post("https://api.example.test/stream-up")
                             .body_stream(std::move(body))
                             .send();
            co_return std::to_string(reply.status) + ":" + std::string(reply.text());
        }
        if (op == "file") {
            co_await exact::files::private_files::write("up.txt", "{\"v\":123456}");
            auto reply = co_await exact::http::put("https://api.example.test/file-up")
                             .body_file("up.txt")
                             .send();
            co_return std::to_string(reply.status) + ":" + std::string(reply.text());
        }
        if (op == "range") {
            auto reply = co_await exact::http::put("https://api.example.test/range-up")
                             .body_file_range("up.txt", 5u, 6u)
                             .send();
            co_return std::to_string(reply.status) + ":" + std::string(reply.text());
        }
        if (op == "download") {
            auto saved = co_await exact::http::get("https://api.example.test/download")
                             .save_to_file("saved.txt");
            auto content = co_await exact::files::private_files::read_string("saved.txt");
            co_return std::to_string(saved.bytes_written) + ":" + (content ? *content : "");
        }
        co_return exact::Error::code("E_BAD_OP", op);
    }
};

EXACT_EXPORT(UploadApp, uploadOp);
