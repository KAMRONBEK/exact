//! The app's icons in the notification area (LLP 1271.005 D7).
//!
//! The engine's thread draws them. A hidden window of their own answers the
//! taskbar, so that an open menu leaves the app's window where it is.
use super::*;
use crate::picture::fit;
use display::{
    host::status::{Face, Row, Status},
    Picture,
};
use std::{
    cell::{Cell, RefCell},
    sync::{
        atomic::{AtomicU32, AtomicUsize, Ordering},
        Mutex,
    },
};
use windows_sys::Win32::{
    Globalization::GetUserDefaultUILanguage, System::Registry::*, UI::Shell::*,
};

/// The engine has new icons.
const CHANGED: u32 = WM_APP + 48;
/// The person used an icon.
const USED: u32 = WM_APP + 49;
/// The taskbar is light. The rest of the number is an icon's side in pixels.
const LIGHT: u32 = 1 << 31;
/// The person chose an icon with a key.
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;
/// The menu's own row, after the app's.
const EXIT: usize = 0x8000;

#[derive(Clone)]
struct Icon {
    rows: crate::popover::Icons,
    status: Status,
    image: Option<Vec<u8>>,
}

/// What the engine's thread and the window's thread share.
#[derive(Default)]
pub(crate) struct Slot {
    window: AtomicUsize,
    look: AtomicU32,
    next: Mutex<Option<Vec<Icon>>>,
}

/// The engine's side: what the notification area shows now.
#[derive(Default)]
pub(super) struct Painter {
    look: u32,
    shown: Vec<Published>,
}

type Published = (Status, Option<Face>, crate::popover::Icons);

fn published(status: &Status, face: Option<Face>, rows: crate::popover::Icons) -> Published {
    (status.clone(), face, rows)
}

#[test]
fn a_changed_menu_symbol_refreshes_the_tray() {
    let button = Row {
        node: 1,
        generation: 1,
        name: "Tools".into(),
        enabled: true,
        checked: false,
    };
    let status = Status {
        menu: vec![Some(Row {
            node: 2,
            ..button.clone()
        })],
        button,
        tip: String::new(),
        acts: false,
    };
    let shown = |pixel| {
        let picture = Picture {
            width: 1,
            height: 1,
            pixels: vec![pixel],
        };
        published(&status, None, [(2, picture)].into())
    };
    assert_ne!(shown(0), shown(0xffffffff));
}

impl Painter {
    pub(super) fn publish<C: crate::Sources>(&mut self, host: &crate::Host<C>, slot: &Slot) {
        let look = slot.look.load(Ordering::Acquire);
        let (side, light) = (look & !LIGHT, look & LIGHT != 0);
        let ink = if light { 0x0000_00ff } else { 0xffff_ffff };
        let face = |s: &Status| {
            published(
                s,
                host.status_face(s, side, ink, !light),
                crate::popover::icons(host, side, &s.menu),
            )
        };
        let shown: Vec<_> = host.statuses().iter().map(face).collect();
        if self.look == look && self.shown == shown {
            return;
        }
        let icon = |(status, face, rows): &Published| Icon {
            rows: rows.clone(),
            status: status.clone(),
            image: face.as_ref().and_then(|face| match face {
                Face::Drawn(picture) => Some(resource(picture, side)),
                Face::Given(source) => {
                    let picture = host.picture(source)?;
                    let rgba = picture.pixels.iter().flat_map(|p| p.to_be_bytes());
                    let raster = exact_linux_api::Raster {
                        width: picture.width,
                        height: picture.height,
                        rgba: rgba.collect(),
                    };
                    Some(resource(&fit(raster, side as u16).ok()?, side))
                }
            }),
        };
        *slot.next.lock().unwrap() = Some(shown.iter().map(icon).collect());
        unsafe { PostMessageW(slot.window.load(Ordering::Acquire) as HWND, CHANGED, 0, 0) };
        (self.look, self.shown) = (look, shown);
    }
}

/// A picture in the middle of a square icon, as a program file holds one: a
/// bitmap header, the rows from the bottom up and an empty mask.
pub(super) fn resource(picture: &Picture, side: u32) -> Vec<u8> {
    let mut out = Vec::new();
    // The height counts the mask too. One plane of 32 bits follows.
    for word in [40, side, side * 2, 32 << 16 | 1, 0, 0, 0, 0, 0, 0] {
        out.extend(u32::to_le_bytes(word));
    }
    let (left, top) = ((side - picture.width) / 2, (side - picture.height) / 2);
    for y in (0..side).rev() {
        for x in 0..side {
            let (x, y) = (x.wrapping_sub(left), y.wrapping_sub(top));
            let inside = x < picture.width && y < picture.height;
            let at = inside.then(|| (y * picture.width + x) as usize);
            let [r, g, b, a] = at.map_or(0u32, |at| picture.pixels[at]).to_be_bytes();
            out.extend([b, g, r, a]);
        }
    }
    out.resize(out.len() + (side.div_ceil(32) * 4 * side) as usize, 0);
    out
}

/// An icon beside the handle of its picture.
type Shown = (Icon, Option<Glyph>);

struct Glyph(HICON);

impl Drop for Glyph {
    fn drop(&mut self) {
        unsafe { DestroyIcon(self.0) };
    }
}

/// The window's side: the icons and the hidden window that owns them.
pub(super) struct Tray {
    hwnd: HWND,
    /// Explorer sends this when it has opened a new taskbar.
    created: u32,
    exit: bool,
    icons: RefCell<Vec<Shown>>,
    placed: Cell<bool>,
}

/// Whether each icon's menu ends with a row that ends the app, in a plan with an icon.
pub(crate) fn exits(plan: &Plan) -> Option<bool> {
    use exact_core_plan::{native_tables::plan_uses_menu_placement, vocab::PropId, BindingKey};
    let mut removed = plan
        .bindings
        .iter()
        .filter(|b| b.is_prop(PropId::MenuRemove))
        .filter_map(|b| b.direct_text(plan))
        .flat_map(str::split_whitespace);
    let exit = removed.all(|id| id != "status-quit");
    plan_uses_menu_placement(plan, "status").then_some(exit)
}

impl Tray {
    /// `exit` adds a row that ends the app to each icon's menu.
    pub(super) unsafe fn open(slot: &Slot, exit: bool) -> Result<Self, String> {
        let class = WNDCLASSW {
            hInstance: GetModuleHandleW(null()),
            lpszClassName: w!("ExactTray"),
            lpfnWndProc: Some(procedure),
            ..Default::default()
        };
        RegisterClassW(&class);
        // A message-only window would not hear about a new taskbar.
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.lpszClassName,
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            class.hInstance,
            null(),
        );
        if hwnd.is_null() {
            return Err(error("Opening the notification area"));
        }
        slot.window.store(hwnd as usize, Ordering::Release);
        slot.look.store(look(), Ordering::Release);
        Ok(Self {
            hwnd,
            created: RegisterWindowMessageW(w!("TaskbarCreated")),
            exit,
            icons: Default::default(),
            placed: Cell::new(false),
        })
    }

    /// Whether an icon can bring the window back.
    pub(super) fn placed(&self) -> bool {
        self.placed.get()
    }

    pub(super) unsafe fn listen(&self, port: &Port) {
        SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, port as *const Port as isize);
    }

    unsafe fn tell(&self, action: NOTIFY_ICON_MESSAGE, at: usize, icon: &Shown) -> bool {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: at as u32,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: USED,
            hIcon: match &icon.1 {
                Some(glyph) => glyph.0,
                None => LoadIconW(null_mut(), IDI_APPLICATION),
            },
            ..Default::default()
        };
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // The last place stays zero.
        let places = data.szTip.iter_mut().take(127);
        for (to, from) in places.zip(icon.0.status.tip.encode_utf16()) {
            *to = from;
        }
        Shell_NotifyIconW(action, &data) != 0
    }

    /// Show `next`, or the same icons again to a new taskbar.
    unsafe fn show(&self, side: u32, next: Option<Vec<Icon>>) {
        // The taskbar can call back while it takes an icon.
        let mut icons = self.icons.take();
        if let Some(next) = next {
            for (at, old) in icons.iter().enumerate().skip(next.len()) {
                self.tell(NIM_DELETE, at, old);
            }
            let glyph = |icon: Icon| {
                let image = icon.image.as_ref().map(|bytes| {
                    let (size, side) = (bytes.len() as u32, side as i32);
                    CreateIconFromResourceEx(bytes.as_ptr(), size, 1, 0x30000, side, side, 0)
                });
                (icon, image.filter(|h| !h.is_null()).map(Glyph))
            };
            icons = next.into_iter().map(glyph).collect();
        }
        self.placed.set(!icons.is_empty());
        for (at, icon) in icons.iter().enumerate() {
            // The taskbar may have taken an icon whose request it answered too late.
            if self.tell(NIM_MODIFY, at, icon) || self.tell(NIM_ADD, at, icon) {
                self.tell(NIM_SETVERSION, at, icon);
            }
        }
        self.icons.replace(icons);
    }

    /// Press a button of an icon or of its menu.
    fn press(&self, port: &Port, row: &Row) {
        let interval = port.targets.copies.lock().unwrap().press_outside();
        press(port, row, interval);
    }

    /// Open the menu of an icon, and press the row that the person picks.
    unsafe fn menu(&self, port: &Port, icon: &Icon, (x, y): (i32, i32)) -> Option<()> {
        let status = &icon.status;
        let rows = match status.button.enabled {
            true => &status.menu[..],
            false => &[],
        };
        let mut images = menu::Images::new(&icon.rows);
        let popup = menu::Popup::new()?;
        popup.fill(rows, &mut images)?;
        if rows.is_empty() && !self.exit {
            return None;
        }
        if self.exit {
            if !rows.is_empty() {
                popup.add(0, "", MF_SEPARATOR)?;
            }
            popup.add(EXIT, &exit(port.hwnd), 0)?;
        }
        // A press elsewhere closes the menu of the foreground window only.
        SetForegroundWindow(self.hwnd);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let picked = TrackPopupMenuEx(popup.0, flags, x, y, self.hwnd, null()) as usize;
        // Without another message the next menu closes at once (TrackPopupMenu, Remarks).
        PostMessageW(self.hwnd, WM_NULL, 0, 0);
        match picked {
            0 => (),
            EXIT => {
                let window = shell::Window::new(port.hwnd as usize);
                #[cfg(feature = "app-windows")]
                let window = window.among(port.windows.clone());
                window.close();
            }
            at => self.press(port, rows.get(at - 1)?.as_ref()?),
        }
        Some(())
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            self.show(0, Some(Vec::new()));
            DestroyWindow(self.hwnd);
        }
    }
}

/// The side of a small icon on the taskbar's display, and its colours.
unsafe fn look() -> u32 {
    let taskbar = FindWindowW(w!("Shell_TrayWnd"), null());
    let dpi = match GetDpiForWindow(taskbar) {
        0 => GetDpiForSystem(),
        dpi => dpi,
    };
    let side = GetSystemMetricsForDpi(SM_CXSMICON, dpi).clamp(16, 256) as u32;
    side | if light() { LIGHT } else { 0 }
}

pub(super) unsafe fn light() -> bool {
    let mut light = 0u32;
    if high_contrast() {
        // `COLORREF` keeps green in the middle.
        light = (GetSysColor(COLOR_WINDOW) >> 8 & 0xff > 0x7f).into();
    } else {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut light).cast(),
            &mut 4,
        );
    }
    light != 0
}

/// The word that ends an app. Windows has one in the person's language, which is
/// Close in the window's own menu.
unsafe fn exit(hwnd: HWND) -> String {
    let mut text = [0; 64];
    let menu = GetSystemMenu(hwnd, 0);
    let count = GetMenuStringW(menu, SC_CLOSE, text.as_mut_ptr(), 64, MF_BYCOMMAND);
    // The low ten bits name the language, and 9 is English.
    if count <= 0 || GetUserDefaultUILanguage() & 0x3ff == 9 {
        return "Exit".into();
    }
    display::host::bar::plain(&String::from_utf16_lossy(&text[..count as usize]))
}

/// Press the button of a system menu. `interval` is the focus that allows it to write.
pub(super) fn press(port: &Port, row: &Row, interval: u64) {
    let mut message = port.targets.capture(Input::Tick);
    message.status = Some((row.node, row.generation));
    message.press = Some(interval);
    // With a full queue the app is not answering, and the person presses again.
    let _ = port.tx.try_send(message);
}

unsafe fn handle(hwnd: HWND, message: u32, w: usize, l: isize) -> Option<()> {
    let port = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Port).as_ref()?;
    let tray = port.tray.as_ref()?;
    let slot = &port.targets.tray;
    match message {
        CHANGED => {
            let next = slot.next.lock().unwrap().take();
            tray.show(slot.look.load(Ordering::Acquire) & !LIGHT, next);
        }
        USED => {
            let at = (l >> 16) as u16 as usize;
            let icon = tray.icons.borrow().get(at)?.0.clone();
            let status = &icon.status;
            let point = (w as i16 as i32, (w >> 16) as i16 as i32);
            match l as u16 as u32 {
                NIN_SELECT | NIN_KEYSELECT if status.acts => tray.press(port, &status.button),
                NIN_SELECT | NIN_KEYSELECT | WM_CONTEXTMENU => tray.menu(port, &icon, point)?,
                _ => (),
            }
        }
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE => {
            let now = look();
            if slot.look.swap(now, Ordering::AcqRel) != now {
                let _ = port.tx.try_send(port.targets.capture(Input::Tick));
            }
            return None;
        }
        _ if message == tray.created => {
            PostMessageW(tray.hwnd, CHANGED, 0, 0);
        }
        _ => return None,
    }
    Some(())
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match std::panic::catch_unwind(|| handle(hwnd, message, w, l)) {
        Ok(Some(())) => 0,
        Ok(None) => DefWindowProcW(hwnd, message, w, l),
        Err(_) => {
            PostQuitMessage(1);
            0
        }
    }
}
