pub const PACKAGE_ID: &str = "@exact/device";
pub const CORE: &str = "core";
pub const CHANGES: &str = "networkChanges";
pub const CALLS: &[&str] = &["getInfo", "getNetwork", CHANGES];
/// The core Swift provider builds on watchOS. Exit diagnostics need MetricKit.
pub const WATCHOS: (&str, &[&str]) = (PACKAGE_ID, CALLS);
/// How earlier processes ended. Its slice needs no permission and no network monitor.
pub const EXITS: &str = "exits";
pub const EXIT_REASONS: &str = "exitReasons";
/// The launcher's offer to add a widget of the app. Only Android has one.
pub const PIN: &str = "pin";
pub const REQUEST_PIN_WIDGET: &str = "requestPinWidget";

/// Why `target` cannot offer a widget, and what the app does instead.
pub fn pin_refusal(target: &str) -> String {
    let instead = match target {
        "ios" | "macos" => {
            "The system lets no app offer its widget: tell the person how to add it themselves."
        }
        _ => "An app has no widgets here.",
    };
    format!("requestPinWidget works on Android. {instead}")
}
