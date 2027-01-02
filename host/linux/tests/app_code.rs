//! Linux session test for compiled app code (`app.rs` and `app.c`, LLP 1279).
#![cfg(target_os = "linux")]

use exact_linux;

#[path = "app_code/process.rs"]
mod process;
#[path = "app_code/step5c.rs"]
mod step5c;
#[path = "app_code/suite.rs"]
mod suite;

#[test]
fn linux_session_runs_app_rs_and_app_c_end_to_end() {
    suite::run_desktop_session(exact_library_build::Host::Linux, "linux", |_, _| {});
}

#[test]
fn linux_session_runs_step5c_app_rs_and_app_c() {
    step5c::run_step5c_desktop_session(exact_library_build::Host::Linux, "linux");
}

#[test]
fn linux_app_rs_combines_with_rust_queries() {
    suite::run_queries_combine(exact_library_build::Host::Linux, "linux");
}

#[cfg(feature = "app-code-services")]
#[test]
fn linux_app_ts_and_package_compose_with_services() {
    step5c::run_app_ts_and_package_with_services(exact_library_build::Host::Linux, "linux");
}
