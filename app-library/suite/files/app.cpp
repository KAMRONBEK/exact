/* Typed C++20 suite program for `files` (LLP 1279 step 6d). */
#include "exact_types.hpp"

struct FilesApp {
    exact::Task<std::string> fileOp(std::string op) {
        if (op == "write") {
            co_await exact::files::private_files::write("notes/hello.txt", "from-files");
            co_return "wrote";
        }
        if (op == "read") {
            auto got = co_await exact::files::private_files::read_string("notes/hello.txt");
            co_return got ? std::move(*got) : "missing";
        }
        if (op == "list") {
            auto entries = co_await exact::files::private_files::list("notes");
            std::string out;
            for (size_t i = 0; i < entries.size(); i++) {
                if (i > 0) out.push_back(',');
                out += entries[i];
            }
            co_return out;
        }
        if (op == "remove") {
            co_await exact::files::private_files::remove("notes/hello.txt");
            co_return "removed";
        }
        co_return exact::Error::code("E_BAD_OP", op);
    }
};

EXACT_EXPORT(FilesApp, fileOp);
