/* Typed C++20 suite program for `packages` (LLP 1279 step 6d). */
#include "exact_types.hpp"
#include "exact_packages.hpp"

struct PackagesApp {
    exact::Task<std::string> probePackages() {
        auto [info, net] = co_await exact::join(
            exact::packages::device::get_info(),
            exact::packages::device::get_network());
        co_return info.os + ":" + std::to_string(static_cast<int64_t>(info.logical_cpus)) + ":"
            + std::string(exact::packages::device::as_str(net.connection)) + ":"
            + std::to_string(static_cast<int64_t>(net.revision));
    }

    exact::Task<std::string> probeRefusal() {
        auto res = co_await exact::try_(exact::packages::device::get_network());
        if (res.is_ok()) co_return "unexpected-ok";
        co_return "refused:" + res.error().code_str();
    }
};

EXACT_EXPORT(PackagesApp, probePackages, probeRefusal);
