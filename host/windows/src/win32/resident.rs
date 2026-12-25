//! An app that goes on while its window is hidden (LLP 1271.005 D6).
use super::{shell, Port};
use crate::Input;
use std::{
    ptr::null,
    sync::atomic::{AtomicU32, Ordering},
};
use windows_sys::{
    core::w,
    Win32::{Foundation::*, UI::WindowsAndMessaging::*},
};

const HIDE: u32 = WM_APP + 46;
const SHOW: u32 = WM_APP + 47;

/// How often the window was hidden or came back. The number is odd while it is hidden.
#[derive(Default)]
pub(crate) struct Kept(AtomicU32);

impl Kept {
    /// Whether the window is hidden, and how often it came back.
    pub(super) fn now(&self) -> (bool, u16) {
        let turns = self.0.load(Ordering::Acquire);
        (turns % 2 == 1, (turns / 2) as u16)
    }

    fn turn(&self) {
        self.0.fetch_add(1, Ordering::AcqRel);
    }
}

/// Pass on what the app asked for. The window's thread carries it out.
pub(super) fn ask(window: usize, show: bool) {
    let message = if show { SHOW } else { HIDE };
    unsafe { PostMessageW(window as HWND, message, 0, 0) };
}

/// Whether the app goes on without its window.
fn stays(port: &Port) -> bool {
    #[cfg(feature = "tray")]
    if port.tray.as_ref().is_some_and(|tray| tray.placed()) {
        return true;
    }
    port.keep
}

pub(super) unsafe fn handle(port: &Port, message: u32, w: usize) -> Option<isize> {
    let (hwnd, kept) = (port.hwnd, &port.targets.look.kept);
    let hidden = kept.now().0;
    match message {
        // `Window::close` sends another number and ends the app.
        HIDE | WM_CLOSE if w == 0 && stays(port) => {
            if !hidden {
                EndMenu();
                kept.turn();
                ShowWindow(hwnd, SW_HIDE);
            }
        }
        SHOW => {
            if hidden {
                kept.turn();
            }
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else if hidden {
                ShowWindow(hwnd, SW_SHOW);
            }
            if matches!(port.kind, Some(shell::WindowKind::Overlay)) {
                let _ = shell::cover(hwnd);
            }
            SetForegroundWindow(hwnd);
        }
        _ => return None,
    }
    // A full queue already has a turn waiting, which reads the new state.
    let _ = port.tx.try_send(port.targets.capture(Input::Tick));
    Some((message == SHOW).into())
}

/// Bring the window of another process forward, hidden or not. False when that
/// process has no window that answers: it is about to open or to finish.
pub fn raise(process: u32) -> bool {
    let mut hwnd = std::ptr::null_mut();
    unsafe {
        loop {
            hwnd = FindWindowExW(std::ptr::null_mut(), hwnd, w!("ExactWindow"), null());
            if hwnd.is_null() {
                return false;
            }
            let mut owner = 0;
            GetWindowThreadProcessId(hwnd, &mut owner);
            if owner == process {
                break;
            }
        }
        // The person started this program, so it may hand on the right to come to the front.
        AllowSetForegroundWindow(process);
        let mut shown = 0;
        SendMessageTimeoutW(hwnd, SHOW, 0, 0, SMTO_ABORTIFHUNG, 1000, &mut shown);
        shown == 1
    }
}
