/* Typed C++20 suite program for `platform` (LLP 1279 step 6d). */
#include "exact_types.hpp"

struct PlatformApp {
    exact::Task<std::string> probePlatform() {
        auto [kind_label, val] = co_await exact::platform::main_thread(
            [](const exact::platform::Platform &p) {
                (void)p.ios_window();
                (void)p.android_activity();
                (void)p.macos_window();
                (void)p.windows_hwnd();
                (void)p.linux_gtk_window();
                const bool ready = p.kind() != exact::platform::PlatformKind::Watchos ||
                                   (p.watchos_application() && p.watchos_device());
                return std::pair<const char *, int64_t>{
                    exact::platform::kind_name(p.kind()), ready ? 42 : 0
                };
            });
        co_return std::string("platform:") + kind_label + ":" + std::to_string(val);
    }
};

EXACT_EXPORT(PlatformApp, probePlatform);
