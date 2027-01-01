//! The Windows application package and its admission (LLP 1271.000).
//!
//! Nothing here needs Windows. The CLI checks and builds an app with the same
//! function that the packaged runner calls on the bytes it loads.
mod admit;
mod art;
mod package;

#[cfg(feature = "video")]
pub use admit::video::Videos;
pub use admit::{admit, scrolling, Refusal, Runner};
pub use art::Art;
#[cfg(feature = "app-code")]
pub use exact_linux_api::app_code::AppCode;
#[cfg(feature = "script")]
pub use package::sends;
#[cfg(feature = "modules")]
pub use package::WINDOW_ONLY;
pub use package::{
    decode, describe, encode, is_package, keeps, keeps_state, writes, App, Window, WindowKind,
};

/// The standard runner handles the package's plain text command itself.
pub fn needs_modules(plan: &exact_plan::Plan) -> bool {
    !plan.views.is_empty()
        || plan
            .modules
            .iter()
            .any(|row| !exact_core_plan::clipboard_module(plan, &row))
}

fn check_modules(plan: &exact_plan::Plan, mut refuse: impl FnMut(String)) {
    #[cfg(feature = "modules")]
    for row in plan.modules.iter() {
        let package = plan.str(row.package);
        if !package.starts_with("local/") && !exact_core_plan::clipboard_module(plan, &row) {
            let message = format!("Windows does not have the native package `{package}` yet.");
            refuse(message);
        }
    }
    #[cfg(not(feature = "modules"))]
    if needs_modules(plan) {
        refuse("Windows apps cannot include native modules yet.".into());
    }
}

/// The compiled app-code DLL placed beside the Windows executable and `app.exact`.
#[cfg(feature = "app-code")]
pub const APP_CODE_FILE: &str = "exact_app_code.dll";

/// Names the runner that can read a package. The digest covers
/// the lists of what this crate accepts.
pub fn protocol(runner: Runner) -> String {
    package_protocol(runner, runner != Runner::Plain, true)
}

const EVENT_FACTS: &str = "/event-facts-v2";

// Leave the bytes of apps that read neither feature alone.
fn package_protocol(runner: Runner, decorations: bool, events: bool) -> String {
    let suffix = if events { EVENT_FACTS } else { "" };
    format!(
        "exact-windows/{}/{}/{}{suffix}",
        env!("CARGO_PKG_VERSION"),
        runner.name(),
        admit::protocol::digest(runner, decorations)
    )
}
