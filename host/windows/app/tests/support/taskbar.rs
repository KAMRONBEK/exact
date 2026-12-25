//! A stand-in for the taskbar of a desktop that has none. `Shell_NotifyIconW` passes each
//! request in `WM_COPYDATA` to the window whose class is `Shell_TrayWnd`.
use std::{
    collections::BTreeMap,
    sync::{mpsc, Arc, Mutex},
};
use windows::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{DataExchange::COPYDATASTRUCT, StationsAndDesktops::*},
    UI::{Shell::*, WindowsAndMessaging::*},
};
use windows_core::{w, HSTRING, PCWSTR};

pub const CLICK: u32 = NIN_SELECT;
pub const MENU: u32 = WM_CONTEXTMENU;

type Icons = Arc<Mutex<BTreeMap<u32, Icon>>>;

#[derive(Clone)]
pub struct Icon {
    id: u32,
    owner: u32,
    callback: u32,
    picture: u32,
    pub tip: String,
    pub version: u32,
}

pub struct Taskbar {
    window: u32,
    icons: Icons,
    thread: Option<std::thread::JoinHandle<()>>,
}

fn handle(raw: u32) -> HWND {
    // Handles keep their low 32 bits in another process.
    HWND(raw as i32 as isize as _)
}

impl Icon {
    /// Tell the app what a person did, at a point of the screen.
    pub fn send(&self, event: u32) {
        let (at, what) = (
            WPARAM(40 << 16 | 40),
            LPARAM((self.id << 16 | event) as isize),
        );
        unsafe { PostMessageW(Some(handle(self.owner)), self.callback, at, what).unwrap() };
    }

    /// The picture's colours in its upper and lower half, `0xRRGGBBAA`.
    pub fn colours(&self) -> [u32; 2] {
        unsafe {
            let mut parts = ICONINFO::default();
            GetIconInfo(HICON(self.picture as i32 as isize as _), &mut parts).unwrap();
            let mut shape = BITMAP::default();
            let bytes = size_of::<BITMAP>() as i32;
            GetObjectW(parts.hbmColor.into(), bytes, Some((&raw mut shape).cast()));
            let (w, h) = (shape.bmWidth, shape.bmHeight);
            let mut info = BITMAPINFO::default();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            (info.bmiHeader.biWidth, info.bmiHeader.biHeight) = (w, -h);
            (info.bmiHeader.biPlanes, info.bmiHeader.biBitCount) = (1, 32);
            let mut pixels = vec![0u32; (w * h) as usize];
            let dc = GetDC(None);
            let into = Some(pixels.as_mut_ptr().cast());
            GetDIBits(
                dc,
                parts.hbmColor,
                0,
                h as u32,
                into,
                &mut info,
                DIB_RGB_COLORS,
            );
            ReleaseDC(None, dc);
            let _ = DeleteObject(parts.hbmColor.into());
            let _ = DeleteObject(parts.hbmMask.into());
            // Blue comes first in memory.
            [h / 4, h * 3 / 4].map(|y| pixels[(y * w + w / 2) as usize].rotate_left(8))
        }
    }
}

impl Taskbar {
    pub fn open(desktop: &HSTRING) -> Self {
        let icons = Icons::default();
        let (shared, name) = (icons.clone(), desktop.clone());
        let (ready, opened) = mpsc::channel();
        let thread = std::thread::spawn(move || unsafe {
            let access = DESKTOP_CREATEWINDOW.0 | DESKTOP_READOBJECTS.0 | DESKTOP_WRITEOBJECTS.0;
            let desktop = OpenDesktopW(&name, Default::default(), false, access).unwrap();
            SetThreadDesktop(desktop).unwrap();
            let class = WNDCLASSW {
                lpszClassName: w!("Shell_TrayWnd"),
                lpfnWndProc: Some(procedure),
                ..Default::default()
            };
            RegisterClassW(&class);
            let (name, none) = (class.lpszClassName, PCWSTR::null());
            let style = Default::default();
            let window = CreateWindowExW(
                style, name, none, WS_POPUP, 0, 0, 0, 0, None, None, None, None,
            )
            .unwrap();
            SetWindowLongPtrW(window, GWLP_USERDATA, &raw const *shared as isize);
            ready.send(window.0 as usize as u32).unwrap();
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                DispatchMessageW(&message);
            }
        });
        Self {
            window: opened.recv().unwrap(),
            icons,
            thread: Some(thread),
        }
    }

    pub fn icon(&self) -> Option<Icon> {
        let icons = self.icons.lock().unwrap();
        // The app sets the version after it has added the icon.
        icons.values().find(|icon| icon.version != 0).cloned()
    }

    /// Forget every icon, and announce a new taskbar as Explorer does.
    pub fn restart(&self) {
        self.icons.lock().unwrap().clear();
        unsafe extern "system" fn tell(window: HWND, message: LPARAM) -> windows_core::BOOL {
            let _ = PostMessageW(Some(window), message.0 as u32, WPARAM(0), LPARAM(0));
            true.into()
        }
        // `HWND_BROADCAST` could reach the person's own desktop.
        unsafe {
            let message = RegisterWindowMessageW(w!("TaskbarCreated"));
            EnumWindows(Some(tell), LPARAM(message as isize)).unwrap();
        }
    }
}

impl Drop for Taskbar {
    fn drop(&mut self) {
        let _ = unsafe { PostMessageW(Some(handle(self.window)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        let _ = self.thread.take().unwrap().join();
    }
}

/// The rows of an open menu. A line has no name. A star marks a checked row, and
/// `off` one that a person cannot pick.
pub fn rows(menu: HWND) -> Vec<String> {
    const MN_GETHMENU: u32 = 0x01e1;
    unsafe { listed(HMENU(SendMessageW(menu, MN_GETHMENU, None, None).0 as _)) }
}

pub unsafe fn listed(menu: HMENU) -> Vec<String> {
    unsafe {
        let row = |at| {
            let mut name = [0; 64];
            let length = GetMenuStringW(menu, at, Some(&mut name), MF_BYPOSITION);
            let name = String::from_utf16_lossy(&name[..length as usize]);
            let state = GetMenuState(menu, at, MF_BYPOSITION);
            let on = |flag: MENU_ITEM_FLAGS, text| if state & flag.0 != 0 { text } else { "" };
            let off = if name.is_empty() {
                ""
            } else {
                on(MF_GRAYED, " off")
            };
            format!("{}{name}{off}", on(MF_CHECKED, "* "))
        };
        (0..GetMenuItemCount(Some(menu)) as u32).map(row).collect()
    }
}

/// A request is a signature, an action and a `NOTIFYICONDATAW` with 32-bit handles.
unsafe fn request(icons: &Mutex<BTreeMap<u32, Icon>>, words: &[u32]) -> Option<bool> {
    let &[_, action, _, owner, id, _, callback, picture, ref rest @ ..] = words else {
        return None;
    };
    let mut icons = icons.lock().unwrap();
    let tip = rest[..64]
        .iter()
        .flat_map(|w| [*w as u16, (*w >> 16) as u16]);
    let tip: Vec<_> = tip.take_while(|c| *c != 0).collect();
    let version = icons.get(&id).map(|icon| icon.version);
    let known = version.is_some();
    match NOTIFY_ICON_MESSAGE(action) {
        NIM_ADD if known => return Some(false),
        NIM_ADD | NIM_MODIFY if known || action == NIM_ADD.0 => {
            let icon = Icon {
                id,
                owner,
                callback,
                picture,
                tip: String::from_utf16_lossy(&tip),
                version: version.unwrap_or(0),
            };
            icons.insert(id, icon);
        }
        NIM_DELETE => return Some(icons.remove(&id).is_some()),
        NIM_SETVERSION => icons.get_mut(&id)?.version = rest[194],
        _ => return Some(false),
    }
    Some(true)
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_COPYDATA => {
            let icons =
                GetWindowLongPtrW(window, GWLP_USERDATA) as *const Mutex<BTreeMap<u32, Icon>>;
            let data = &*(l.0 as *const COPYDATASTRUCT);
            let words = std::slice::from_raw_parts(data.lpData.cast(), data.cbData as usize / 4);
            let done = data.dwData == 1 && request(&*icons, words).unwrap_or(false);
            LRESULT(done.into())
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(window, message, w, l),
    }
}
