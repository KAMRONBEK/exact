/* Typed C++20 suite program for `background` (LLP 1279 step 6d). */
#include "exact_types.hpp"

struct BackgroundApp {
    exact::Task<std::string> scheduleWork() {
        auto avail = co_await exact::background::availability();
        auto spec = exact::background::TaskSpec::refresh("bgTick")
                        .earliest_ms(5000u)
                        .requires_network(true);
        co_await exact::background::register_task("sync", spec);
        co_return "scheduled:" + avail.lifetime;
    }

    exact::Task<std::string> readWork() {
        auto got = co_await exact::files::private_files::read_string("bg-status.txt");
        co_return got ? std::move(*got) : "pending";
    }

    exact::Task<std::string> cancelWork() {
        co_await exact::background::unregister("sync");
        co_return "cancelled";
    }

    exact::Task<std::string> bgTick() {
        co_await exact::files::private_files::write("bg-status.txt", "bg-done");
        co_return "done";
    }
};

EXACT_EXPORT(BackgroundApp, scheduleWork, readWork, cancelWork, bgTick);
