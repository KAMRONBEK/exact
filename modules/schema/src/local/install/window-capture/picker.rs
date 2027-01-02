//! The system picker also offers displays. This dialog offers windows only.
use super::{source::Window, Sender, WindowCaptureState};
use std::{mem::size_of_val, sync::Arc};
use windows::{
    core::BOOL,
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
        UI::WindowsAndMessaging::*,
    },
};

fn window(hwnd: HWND) -> Option<Window<HWND>> {
    let mut title = [0; 512];
    let mut process = 0;
    let mut cloaked = 0u32;
    // SAFETY: the window manager copies each result into a local buffer.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool()
            || hwnd == GetShellWindow()
            || hwnd == GetDesktopWindow()
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0
        {
            return None;
        }
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of_val(&cloaked) as _,
        );
        let thread = GetWindowThreadProcessId(hwnd, Some(&mut process));
        let len = GetWindowTextW(hwnd, &mut title) as usize;
        (thread != 0 && cloaked == 0).then(|| Window {
            hwnd,
            thread,
            process,
            title: title[..=len].to_vec(),
        })
    }
}

struct Choices<'a> {
    owner: HWND,
    windows: Vec<Window<HWND>>,
    sender: &'a Sender<WindowCaptureState>,
    open: Arc<()>,
}

pub(super) struct Selection {
    pub hwnd: HWND,
    #[cfg(feature = "audio")]
    pub thread: u32,
    #[cfg(feature = "audio")]
    pub process: u32,
}

pub(super) fn choose(
    owner: HWND,
    sender: &Sender<WindowCaptureState>,
) -> Result<Selection, &'static str> {
    let mut list = Choices {
        owner,
        windows: Vec::new(),
        sender,
        open: Arc::new(()),
    };
    // SAFETY: both calls are synchronous. Only enumeration mutates the list.
    let index = unsafe {
        EnumWindows(Some(add), LPARAM((&raw mut list) as isize)).map_err(|_| "failed")?;
        if sender.is_closed() {
            return Err("stopped");
        }
        DialogBoxIndirectParamW(
            None,
            template().as_ptr().cast(),
            Some(owner),
            Some(dialog),
            LPARAM((&raw const list) as isize),
        )
    };
    drop(list.open);
    match index {
        -1 => Err("failed"),
        0 => Err("cancelled"),
        _ => {
            let choice = &list.windows[index as usize - 1];
            // A window may have closed while the list was visible.
            if !window(choice.hwnd).is_some_and(|current| choice.matches(&current)) {
                return Err("invalid-selection");
            }
            Ok(Selection {
                hwnd: choice.hwnd,
                #[cfg(feature = "audio")]
                thread: choice.thread,
                #[cfg(feature = "audio")]
                process: choice.process,
            })
        }
    }
}

unsafe extern "system" fn add(hwnd: HWND, data: LPARAM) -> BOOL {
    let list = &mut *(data.0 as *mut Choices);
    if hwnd != list.owner {
        if let Some(choice) = window(hwnd).filter(|w| w.title.len() > 1) {
            list.windows.push(choice);
        }
    }
    BOOL(1)
}

const LIST: i32 = 100;
const CANCEL: u32 = WM_APP + 1;

unsafe extern "system" fn dialog(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> isize {
    match message {
        WM_INITDIALOG => {
            let list = &*(lp.0 as *const Choices);
            for choice in &list.windows {
                if SendDlgItemMessageW(
                    hwnd,
                    LIST,
                    LB_ADDSTRING,
                    WPARAM(0),
                    LPARAM(choice.title.as_ptr() as _),
                )
                .0 < 0
                {
                    let _ = EndDialog(hwnd, -1);
                    return 1;
                }
            }
            let open = Arc::downgrade(&list.open);
            let handle = hwnd.0 as isize;
            list.sender.on_close(move || {
                if open.upgrade().is_some() {
                    let _ = PostMessageW(Some(HWND(handle as _)), CANCEL, WPARAM(0), LPARAM(0));
                }
            });
        }
        WM_COMMAND
            if wp.0 as u16 == IDOK.0 as u16
                || (wp.0 as u16 == LIST as u16 && wp.0 >> 16 == LBN_DBLCLK as usize) =>
        {
            let row = SendDlgItemMessageW(hwnd, LIST, LB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
            if row >= 0 {
                let _ = EndDialog(hwnd, row + 1);
            }
        }
        WM_COMMAND if wp.0 as u16 == IDCANCEL.0 as u16 => {
            let _ = EndDialog(hwnd, 0);
        }
        WM_CLOSE | CANCEL => {
            let _ = EndDialog(hwnd, 0);
        }
        _ => return 0,
    }
    1
}

// A standard DLGTEMPLATE followed by DWORD-aligned controls, in dialog units.
fn template() -> Vec<u32> {
    let style =
        (WS_POPUP | WS_CAPTION | WS_SYSMENU).0 | (DS_SETFONT | DS_MODALFRAME | DS_CENTER) as u32;
    let mut words = vec![
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        4,
        0,
        0,
        260,
        173,
        0,
        0,
    ];
    words.extend("Choose a window to share\0".encode_utf16());
    words.push(9);
    words.extend("Segoe UI\0".encode_utf16());
    let mut control = |id, kind, flags, bounds: [u16; 4], label: &str| {
        if words.len() % 2 != 0 {
            words.push(0);
        }
        let style = (WS_CHILD | WS_VISIBLE).0 | flags;
        words.extend([style as u16, (style >> 16) as u16, 0, 0]);
        words.extend(bounds);
        words.extend([id, 0xffff, kind]);
        words.extend(label.encode_utf16());
        words.extend([0, 0]);
    };
    control(0xffff, 0x82, 0, [8, 6, 244, 10], "&Windows");
    control(
        LIST as u16,
        0x83,
        (WS_BORDER | WS_VSCROLL | WS_TABSTOP).0 | (LBS_NOINTEGRALHEIGHT | LBS_NOTIFY) as u32,
        [8, 18, 244, 123],
        "",
    );
    control(
        IDOK.0 as u16,
        0x80,
        WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32,
        [142, 149, 52, 16],
        "Share",
    );
    control(
        IDCANCEL.0 as u16,
        0x80,
        WS_TABSTOP.0,
        [200, 149, 52, 16],
        "Cancel",
    );
    words.push(0);
    words
        .chunks_exact(2)
        .map(|pair| pair[0] as u32 | (pair[1] as u32) << 16)
        .collect()
}
