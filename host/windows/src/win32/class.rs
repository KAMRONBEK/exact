//! A window class and a window of it.
use super::*;

pub(super) const CLASS: PCWSTR = w!("ExactWindow");

/// The registration of a window class, which its windows need until the last of them is gone.
pub(super) struct Class(WNDCLASSW);

impl Class {
    pub(super) unsafe fn register(proc: WNDPROC, name: PCWSTR) -> Result<Self, String> {
        let class = WNDCLASSW {
            hInstance: GetModuleHandleW(null()),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: name,
            lpfnWndProc: proc,
            ..Default::default()
        };
        match RegisterClassW(&class) {
            0 => Err(error("RegisterClassW")),
            _ => Ok(Self(class)),
        }
    }
}

impl Drop for Class {
    fn drop(&mut self) {
        unsafe { UnregisterClassW(self.0.lpszClassName, self.0.hInstance) };
    }
}

/// Run one window of a registered class, and destroy it after `pump`.
pub(super) unsafe fn create(
    class: PCWSTR,
    caption: PCWSTR,
    style: WINDOW_EX_STYLE,
    size: (i32, i32),
    pump: impl FnOnce(HWND) -> Result<(), String>,
) -> Result<(), String> {
    let hwnd = CreateWindowExW(
        style,
        class,
        caption,
        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        size.0,
        size.1,
        null_mut(),
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    );
    struct Window(HWND);
    impl Drop for Window {
        fn drop(&mut self) {
            unsafe {
                if IsWindow(self.0) != 0 {
                    DestroyWindow(self.0);
                }
            }
        }
    }
    let _window = Window(hwnd);
    if hwnd.is_null() {
        if GetLastError() == 0 {
            return Err("CreateWindowExW failed. Check WM_NCCREATE and WM_CREATE.".into());
        }
        return Err(error("CreateWindowExW"));
    }
    pump(hwnd)
}
