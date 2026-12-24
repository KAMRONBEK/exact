#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(windows)]
mod windows;

#[cfg(windows)]
fn main() -> Result<(), String> {
    exact_windows::run_desktop("Koma", windows::run)
}

#[cfg(not(windows))]
fn main() -> Result<(), String> {
    Err("Koma requires Windows Graphics Capture".into())
}
