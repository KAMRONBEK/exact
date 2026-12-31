//! A message-only window for capturing audio from this test process.
use std::sync::Mutex;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

pub(super) struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}

pub(super) fn apartment() -> windows::core::Result<Apartment> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }?;
    Ok(Apartment)
}

pub(super) mod picker {
    pub struct Selection {
        pub hwnd: windows::Win32::Foundation::HWND,
        pub process: u32,
        pub thread: u32,
    }
}

#[derive(Default)]
pub(super) struct Inbox(pub Mutex<Option<&'static str>>);

impl Inbox {
    pub fn stopped(&self) -> bool {
        self.0.lock().unwrap().is_some()
    }

    pub fn stop(&self, reason: &'static str) {
        self.0.lock().unwrap().get_or_insert(reason);
    }
}

use windows::{
    core::{w, Result},
    Win32::UI::WindowsAndMessaging::*,
};

use picker::Selection;

pub(super) struct Window(pub Selection);

impl Window {
    pub fn create() -> Result<Self> {
        unsafe {
            let hwnd = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!(""),
                Default::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )?;
            let mut process = 0;
            let thread = GetWindowThreadProcessId(hwnd, Some(&mut process));
            assert_eq!(process, std::process::id());
            Ok(Self(Selection {
                hwnd,
                thread,
                process,
            }))
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0.hwnd) }.unwrap();
    }
}
