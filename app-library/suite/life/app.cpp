/* Typed C++20 suite program for `life` (LLP 1279 step 6d). */
#include "exact_types.hpp"

struct LifeApp {
    exact::Task<std::string> lifeStatus() {
        co_return exact::life::state() == exact::life::State::Background
            ? "background"
            : "foreground";
    }

    exact::Task<std::string> probeBgTask() {
        auto res = co_await exact::try_(exact::life::begin_background_task("flush"));
        if (res.is_ok()) {
            if (res.value().id() == 0u) {
                co_return exact::Error::code("E_BAD_TASK", "missing task id");
            }
            res.value().end();
            co_return "life-ok";
        }
        if (res.error().code_str() == "E_UNSUPPORTED") {
            co_return "life-ok";
        }
        co_return res.take_error();
    }
};

EXACT_EXPORT(LifeApp, lifeStatus, probeBgTask);
