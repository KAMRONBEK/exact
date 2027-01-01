/* Typed C++20 suite program for `refresh` (LLP 1279 step 6d). */
#include "exact_types.hpp"

struct RefreshApp {
    uint64_t n = 1;

    static exact::Task<void> delayed_refresh_all(exact::Refresher handle) {
        co_await exact::sleep(5u);
        handle.refresh_all();
    }

    exact::Task<std::string> readCounter() {
        co_return "count:" + std::to_string(n);
    }

    exact::Task<std::string> bumpOne() {
        n += 1u;
        exact::refresh("readCounter");
        co_return "bumped:" + std::to_string(n);
    }

    exact::Task<std::string> bumpAll() {
        n += 1u;
        exact::spawn(delayed_refresh_all(exact::refresher()));
        co_return "bumped-all:" + std::to_string(n);
    }
};

EXACT_EXPORT(RefreshApp, readCounter, bumpOne, bumpAll);
