//! A standard window that plays the declared sounds of its app.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    exact_windows_app::main(exact_windows_api::Runner::Sounds);
}
