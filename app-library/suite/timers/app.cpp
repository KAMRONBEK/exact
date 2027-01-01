/* Typed C++20 suite program for `timers` (LLP 1279 step 6d). */
#include "exact_types.hpp"

struct TimersApp {
    exact::Task<std::string> waitFor(double ms) {
        uint64_t want = ms > 0.0 ? static_cast<uint64_t>(ms) : 0u;
        auto t0 = exact::Instant::now();
        co_await exact::sleep(want);
        if (t0.elapsed_ms() < want) {
            co_return exact::Error::code("E_EARLY", "timer fired before its deadline");
        }
        co_return "slept:" + std::to_string(want);
    }

    exact::Task<std::string> raceTimeout() {
        auto res = co_await exact::timeout(50u, exact::Task<void>(exact_sleep_5s_()));
        co_return res.is_err() ? "timed-out" : "finished";
    }

    exact::Task<std::string> checkClock() {
        uint64_t wall0 = exact::now_ms();
        auto t0 = exact::Instant::now();
        auto a = exact::random_bytes(16u);
        co_await exact::sleep(10u);
        auto b = exact::random_bytes(16u);
        bool diff = a.size() == 16u && b.size() == 16u && memcmp(a.data(), b.data(), 16u) != 0;
        if (wall0 > 1600000000000ULL && t0.elapsed_ms() >= 10u && diff) {
            co_return "clock-ok";
        }
        co_return "clock-bad";
    }

    static exact::Task<void> exact_sleep_5s_() { co_await exact::sleep(5000u); }
};

EXACT_EXPORT(TimersApp, waitFor, raceTimeout, checkClock);
