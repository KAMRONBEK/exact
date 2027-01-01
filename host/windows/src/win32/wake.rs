//! The messages after which a kept mutation reads the clock at once.
use windows_sys::Win32::{Foundation::WPARAM, UI::WindowsAndMessaging::*};

/// Whether the window comes to the front or the computer resumes. With `appearance` the window
/// already reads the clock when it is activated.
pub(super) fn wakes(message: u32, wparam: WPARAM) -> bool {
    match message {
        WM_ACTIVATE => !cfg!(feature = "appearance") && wparam as u32 & 0xffff != WA_INACTIVE,
        WM_POWERBROADCAST => {
            matches!(wparam as u32, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND)
        }
        _ => false,
    }
}
