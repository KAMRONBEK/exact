//! A packaged app's window: its name, size and first frame (LLP 1271.005 D1).
use super::{error, Port};
use crate::{Input, Targets};
use display::host::pointing::Cursor;
use std::{
    panic::UnwindSafe,
    sync::{atomic::Ordering, Arc, Mutex},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromRect, MonitorFromWindow, PtInRect, ScreenToClient, MONITORINFO,
        MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL,
    },
    UI::{
        Controls::WM_MOUSELEAVE,
        HiDpi::*,
        Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT},
        WindowsAndMessaging::*,
    },
};

mod overlay;
#[cfg(feature = "resident")]
pub(super) use overlay::cover;

#[derive(Clone, Copy)]
pub enum WindowKind {
    /// A frame that the person can move and resize, around content of a first and a
    /// smallest size in layout units.
    Framed {
        size: (f64, f64),
        minimum: (f64, f64),
    },
    /// No frame, above every other window and over all displays. The desktop shows where
    /// the page paints nothing.
    Overlay,
}

type Opened = Box<dyn FnOnce(Window) + Send + UnwindSafe>;

pub struct Shell {
    /// Shown until the page's head names a title.
    pub title: String,
    pub kind: WindowKind,
    /// Where the last place of a framed window is kept.
    pub place: Option<std::path::PathBuf>,
    /// Hide the window where another app's would close.
    #[cfg(feature = "resident")]
    pub keep: bool,
    /// How many milliseconds the pointer and the focus rest on a button before its hint opens.
    #[cfg(feature = "hints")]
    pub hints: [Option<u16>; 2],
    /// Runs on the engine thread after the first frame is on the display.
    pub opened: Option<Opened>,
}

#[cfg(any(feature = "tray", feature = "authored-tests"))]
impl<C: crate::Sources> super::App<C> {
    /// An overlay is the only window without a frame.
    pub(super) fn framed(&self) -> bool {
        let kind = self.shell.as_ref().map(|shell| shell.kind);
        !matches!(kind, Some(WindowKind::Overlay))
    }
}

/// Names the window from another thread. A closed window ignores each request.
#[derive(Clone)]
pub struct Window {
    handle: usize,
    #[cfg(feature = "app-windows")]
    windows: Option<crate::app_windows::AppWindows>,
}

impl Window {
    pub(super) fn new(handle: usize) -> Self {
        Self {
            handle,
            #[cfg(feature = "app-windows")]
            windows: None,
        }
    }

    /// Speak for every window of the app.
    #[cfg(feature = "app-windows")]
    pub(super) fn among(mut self, windows: Option<crate::app_windows::AppWindows>) -> Self {
        self.windows = windows;
        self
    }

    /// Ask as the close button does, so the page can decline. This also ends an app
    /// that keeps running: Windows leaves the first number of `WM_CLOSE` at zero.
    pub fn close(self) {
        #[cfg(feature = "app-windows")]
        if let Some(windows) = self.windows {
            return windows.close();
        }
        unsafe { PostMessageW(self.handle as HWND, WM_CLOSE, 1, 0) };
    }
}

/// Tell the person why a program without a console could not open its window.
pub fn alert(title: &str, text: &str) {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (title, text) = (wide(title), wide(text));
    let owner = std::ptr::null_mut();
    unsafe { MessageBoxW(owner, text.as_ptr(), title.as_ptr(), MB_ICONERROR) };
}

/// Open a checked web address with the person's own program for it. That
/// program can take a while to start, so the window does not wait.
#[cfg(feature = "outside")]
pub(super) fn browse(address: String) {
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
    let open = move || {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (verb, file) = (wide("open"), wide(&address));
        let mut request = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC,
            lpVerb: verb.as_ptr(),
            lpFile: file.as_ptr(),
            nShow: SW_SHOWNORMAL,
            ..Default::default()
        };
        // Some programs for a link are COM objects.
        let apartment = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        if unsafe { ShellExecuteExW(&mut request) } == 0 {
            eprintln!("{}", error("ShellExecuteExW"));
        }
        if apartment.is_ok() {
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    };
    let _ = std::thread::Builder::new()
        .name("exact-browse".into())
        .spawn(open);
}

unsafe fn outer(hwnd: HWND, (w, h): (f64, f64)) -> Option<(i32, i32)> {
    let dpi = GetDpiForWindow(hwnd);
    let bar = i32::from(!GetMenu(hwnd).is_null());
    let physical = |n: f64| (n * f64::from(dpi) / f64::from(USER_DEFAULT_SCREEN_DPI)).round();
    let mut rect = RECT {
        right: physical(w) as i32,
        bottom: physical(h) as i32,
        ..Default::default()
    };
    (AdjustWindowRectExForDpi(&mut rect, WS_OVERLAPPEDWINDOW, bar, 0, dpi) != 0)
        .then_some((rect.right - rect.left, rect.bottom - rect.top))
}

/// Keep the whole window on its monitor, clear of the taskbar.
fn fit(at: (i32, i32), size: (i32, i32), work: &RECT) -> (i32, i32, i32, i32) {
    let w = size.0.min(work.right - work.left);
    let h = size.1.min(work.bottom - work.top);
    let x = at.0.clamp(work.left, work.right - w);
    let y = at.1.clamp(work.top, work.bottom - h);
    (x, y, w, h)
}

/// Restored bounds and whether the window was maximized, as one line of text.
fn placement(text: &str) -> Option<(RECT, bool)> {
    let all: Vec<i32> = text.split(' ').map_while(|n| n.parse().ok()).collect();
    let &[left, top, right, bottom, maximized] = &all[..] else {
        return None;
    };
    let bounds = RECT {
        left,
        top,
        right,
        bottom,
    };
    let sizes = [right.checked_sub(left)?, bottom.checked_sub(top)?];
    let usable = sizes.iter().all(|n| (1..=32767).contains(n));
    usable.then_some((bounds, maximized == 1))
}

/// Remember the place of a window that is about to close: `before` while it fills its monitor.
pub(super) unsafe fn leave(hwnd: HWND, file: &std::path::Path, before: Option<WINDOWPLACEMENT>) {
    let mut now = before.unwrap_or(WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    });
    if before.is_none() && GetWindowPlacement(hwnd, &mut now) == 0 {
        return;
    }
    let r = now.rcNormalPosition;
    let full = now.showCmd == SW_SHOWMAXIMIZED as u32 || now.flags & WPF_RESTORETOMAXIMIZED != 0;
    let line = format!(
        "{} {} {} {} {}",
        r.left, r.top, r.right, r.bottom, full as u8
    );
    // Losing this costs the person one move of the window.
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(file, line);
}

impl Shell {
    /// Prepare the engine's display for its first frame, and leave what the engine needs.
    pub(super) fn start<C: crate::Sources>(
        self,
        display: &mut crate::Display<C>,
    ) -> (String, Option<Opened>) {
        if matches!(self.kind, WindowKind::Overlay) {
            display.host.clear_ground();
        }
        #[cfg(feature = "hints")]
        display.delay_hints(self.hints);
        (self.title, self.opened)
    }

    /// Where to write the window's last place. Nobody moves an overlay.
    pub(super) fn kept(&self) -> Option<std::path::PathBuf> {
        let framed = matches!(self.kind, WindowKind::Framed { .. });
        self.place.clone().filter(|_| framed)
    }

    /// Put the window where the person left it, if a monitor still shows that.
    unsafe fn restore(&self, hwnd: HWND) -> Option<bool> {
        let text = std::fs::read_to_string(self.place.as_ref()?).ok()?;
        let (bounds, maximized) = placement(&text)?;
        if MonitorFromRect(&bounds, MONITOR_DEFAULTTONULL).is_null() {
            return None;
        }
        let place = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            // The caller shows the window when it is ready.
            showCmd: SW_HIDE as u32,
            rcNormalPosition: bounds,
            ..Default::default()
        };
        (SetWindowPlacement(hwnd, &place) != 0).then_some(maximized)
    }

    /// Apply the name and size, and say whether to maximize the window when shown.
    pub(super) unsafe fn open(&self, hwnd: HWND) -> Result<bool, String> {
        let title: Vec<u16> = self.title.encode_utf16().chain([0]).collect();
        if SetWindowTextW(hwnd, title.as_ptr()) == 0 {
            return Err(error("SetWindowTextW"));
        }
        let WindowKind::Framed { size, .. } = self.kind else {
            return overlay::open(hwnd).map(|()| false);
        };
        if let Some(maximized) = self.restore(hwnd) {
            return Ok(maximized);
        }
        let size = outer(hwnd, size).ok_or_else(|| error("window frame size"))?;
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut now = RECT::default();
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(monitor, &mut info) == 0 || GetWindowRect(hwnd, &mut now) == 0 {
            return Err(error("window monitor"));
        }
        let (x, y, w, h) = fit((now.left, now.top), size, &info.rcWork);
        if SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            x,
            y,
            w,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        ) == 0
        {
            return Err(error("SetWindowPos"));
        }
        Ok(false)
    }
}

/// Where the pointer moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    at: (i32, i32),
    #[cfg(feature = "pointers")]
    held: crate::Held,
    #[cfg(feature = "pointers")]
    button: crate::Button,
}

impl From<Motion> for Input {
    fn from(motion: Motion) -> Self {
        let (x, y) = motion.at;
        #[cfg(feature = "pointers")]
        return Input::MouseMove(x, y, motion.held, motion.button);
        #[cfg(not(feature = "pointers"))]
        Input::Move(x, y)
    }
}

/// The newest motion that the engine has not read.
pub type Moved = Arc<Mutex<Option<Motion>>>;

/// The slot that a queued message shares with the moves after it.
#[derive(Default)]
pub(super) struct Moves {
    slot: std::cell::RefCell<Moved>,
    /// The flags of the last [`Input::Pointing`].
    #[cfg(feature = "surfaces")]
    pointing: std::cell::Cell<u8>,
    #[cfg(feature = "pointers")]
    press: std::cell::RefCell<Press>,
}

#[cfg(feature = "pointers")]
use crate::turns::Press;

impl Moves {
    /// Keep `motion`, and give the slot when no queued message has it yet.
    fn keep(&self, motion: Motion) -> Option<Moved> {
        let slot = self.slot.borrow();
        let first = slot.lock().unwrap().replace(motion).is_none();
        first.then(|| slot.clone())
    }

    /// Whether these flags of [`Input::Pointing`] are new, so that the window queues them. A later
    /// move then comes after them.
    #[cfg(feature = "surfaces")]
    pub(super) fn points(&self, flags: u8) -> bool {
        let new = self.pointing.replace(flags) != flags;
        if new {
            self.part();
        }
        new
    }

    /// The speed of the pointer at a release.
    #[cfg(feature = "pointers")]
    pub(super) fn speed(&self, at: (i32, i32), dpi: u32) -> [f32; 2] {
        self.press.borrow_mut().speed(at, dpi, sent())
    }

    /// Start a new slot, so that a later move cannot overtake the message queued next.
    fn part(&self) {
        self.slot.take();
    }
}

/// When the message that this thread reads was posted, in the milliseconds of the system.
#[cfg(feature = "pointers")]
fn sent() -> u32 {
    // SAFETY: It reads the state of this thread's queue.
    unsafe { GetMessageTime() as u32 }
}

const CURSOR: u32 = WM_APP + 41;

/// Read the pointer's place now, not when its message was sent.
pub(super) fn latest(message: &mut crate::Message) {
    if let Some(moved) = message.moved.take() {
        if let Some(motion) = moved.lock().unwrap().take() {
            message.input = motion.into();
        }
    }
}

/// Publish the cursor of the frame just shown.
pub(super) fn point(window: usize, targets: &Targets, cursor: Cursor) {
    if targets.cursor.swap(cursor as u8, Ordering::AcqRel) != cursor as u8 {
        unsafe { PostMessageW(window as HWND, CURSOR, 0, 0) };
    }
}

fn set_cursor(targets: &Targets) {
    unsafe { SetCursor(cursor_handle(targets.cursor.load(Ordering::Acquire))) };
}

fn cursor_handle(cursor: u8) -> HCURSOR {
    let shape = match cursor {
        n if n == Cursor::Link as u8 => IDC_HAND,
        n if n == Cursor::Text as u8 => IDC_IBEAM,
        #[cfg(feature = "pointers")]
        n if n == Cursor::Hidden as u8 => return std::ptr::null_mut(),
        #[cfg(feature = "pointers")]
        n => match n {
            n if n == Cursor::Crosshair as u8 => IDC_CROSS,
            n if n == Cursor::Move as u8 => IDC_SIZEALL,
            n if n == Cursor::NsResize as u8 => IDC_SIZENS,
            n if n == Cursor::EwResize as u8 => IDC_SIZEWE,
            n if n == Cursor::NwseResize as u8 => IDC_SIZENWSE,
            n if n == Cursor::NeswResize as u8 => IDC_SIZENESW,
            n if n == Cursor::Help as u8 => IDC_HELP,
            n if n == Cursor::Progress as u8 => IDC_APPSTARTING,
            n if n == Cursor::Wait as u8 => IDC_WAIT,
            n if n == Cursor::Forbidden as u8 => IDC_NO,
            _ => IDC_ARROW,
        },
        #[cfg(not(feature = "pointers"))]
        _ => IDC_ARROW,
    };
    unsafe { LoadCursorW(std::ptr::null_mut(), shape) }
}

/// Whether the pointer is over this window's client area.
unsafe fn within(hwnd: HWND) -> bool {
    let (mut point, mut client) = (POINT::default(), RECT::default());
    GetCursorPos(&mut point) != 0
        && WindowFromPoint(point) == hwnd
        && ScreenToClient(hwnd, &mut point) != 0
        && GetClientRect(hwnd, &mut client) != 0
        && PtInRect(&client, point) != 0
}

pub(super) unsafe fn handle(port: &Port, message: u32, w: usize, l: isize) -> Option<isize> {
    let kind = port.kind?;
    let hwnd = port.hwnd;
    let post = |input| {
        // A full queue drops a move or a turn. The next one carries on from there.
        port.tx.try_send(port.targets.capture(input)).is_ok()
    };
    let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
    #[cfg(feature = "resident")]
    if let Some(answer) = super::resident::handle(port, message, w) {
        return Some(answer);
    }
    #[cfg(feature = "resident")]
    if let Some(screen) = &port.screen {
        match message {
            // SAFETY: Windows lends this structure for the duration of the message.
            WM_WINDOWPOSCHANGING => screen.hold(port, &mut *(l as *mut WINDOWPOS)),
            WM_DISPLAYCHANGE => screen.follow(hwnd),
            _ => (),
        }
    }
    let minimum = match kind {
        WindowKind::Framed { minimum, .. } => Some(minimum),
        WindowKind::Overlay => {
            if let Some(answer) = overlay::handle(hwnd, message, w, l) {
                return Some(answer);
            }
            None
        }
    };
    match message {
        WM_GETMINMAXINFO => {
            let (w, h) = outer(hwnd, minimum?)?;
            // SAFETY: Windows lends this structure for the duration of the message.
            let info = &mut *(l as *mut MINMAXINFO);
            info.ptMinTrackSize = POINT { x: w, y: h };
        }
        #[cfg(feature = "modules")]
        WM_SIZING => return super::shape::sizing(hwnd, w, l, outer(hwnd, minimum?)?),
        #[cfg(feature = "modules")]
        WM_NCDESTROY => {
            super::hold_shape(hwnd, 0.);
            return None;
        }
        WM_MOUSEMOVE => {
            follow(port, (x, y), w);
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut track);
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_CAPTURECHANGED | WM_KILLFOCUS | WM_CANCELMODE => {
            port.moved.part();
            #[cfg(feature = "pointers")]
            match message {
                WM_LBUTTONDOWN => begin(port, (x, y)),
                WM_LBUTTONUP => lift(port, (x, y), w),
                _ => (),
            }
            return None;
        }
        WM_MOUSELEAVE => {
            port.moved.part();
            post(Input::Leave);
        }
        WM_MOUSEHWHEEL | WM_MOUSEWHEEL => {
            const MK_SHIFT: usize = 0x0004;
            if message == WM_MOUSEWHEEL && w & MK_SHIFT == 0 {
                return None;
            }
            let mut point = POINT { x, y };
            if ScreenToClient(hwnd, &mut point) != 0 {
                let turn = (w >> 16) as i16 as f32 * 48. / WHEEL_DELTA as f32;
                let by = if message == WM_MOUSEWHEEL {
                    -turn
                } else {
                    turn
                };
                post(Input::Pan(point.x, point.y, by));
            }
        }
        WM_SETCURSOR if w == hwnd as usize && l as u16 as u32 == HTCLIENT => {
            set_cursor(&port.targets);
            return Some(1);
        }
        CURSOR => {
            if within(hwnd) {
                set_cursor(&port.targets);
            }
        }
        _ => return None,
    }
    Some(0)
}

/// Tell the page where the pointer moved to, in the window.
pub(super) unsafe fn follow(port: &Port, at: (i32, i32), flags: usize) {
    #[cfg(feature = "pointers")]
    let before = port.moved.press.borrow().dragged;
    #[cfg(feature = "pointers")]
    const MK_LBUTTON: usize = 0x0001;
    #[cfg(not(feature = "pointers"))]
    let _ = flags;
    let motion = Motion {
        at,
        #[cfg(feature = "pointers")]
        held: super::message_keys(),
        #[cfg(feature = "pointers")]
        button: if flags & MK_LBUTTON != 0 {
            let dpi = port.targets.look.dpi(port.hwnd);
            let mut press = port.moved.press.borrow_mut();
            press.travel(at, dpi, flags, sent())
        } else {
            crate::Button::Up.with_buttons(crate::turns::other_buttons(flags))
        },
    };
    if let Some(slot) = port.moved.keep(motion) {
        let mut event = port.targets.capture(Input::Tick);
        event.moved = Some(slot.clone());
        if port.tx.try_send(event).is_err() {
            slot.lock().unwrap().take();
        }
    }
    // The first move of a drag decides its direction, so no later one replaces it.
    #[cfg(feature = "pointers")]
    if port.moved.press.borrow().dragged != before {
        port.moved.part();
    }
}

/// Measure the drag of a press that begins here.
#[cfg(feature = "pointers")]
pub(super) unsafe fn begin(port: &Port, at: (i32, i32)) {
    port.moved.part();
    port.moved.press.replace(Press::new(at, sent()));
}

/// Tell the page of a drag whose first message is its release.
#[cfg(feature = "pointers")]
pub(super) unsafe fn lift(port: &Port, (x, y): (i32, i32), flags: usize) {
    port.moved.part();
    let dpi = port.targets.look.dpi(port.hwnd);
    let mut press = port.moved.press.borrow_mut();
    let before = press.dragged;
    let button = press.travel((x, y), dpi, flags, sent());
    let begins = press.dragged && !before;
    drop(press);
    if begins {
        let moved = Input::MouseMove(x, y, super::message_keys(), button);
        let _ = port.tx.try_send(port.targets.capture(moved));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "pointers")]
    #[test]
    fn cursor_change_posts_without_mouse_input() {
        let targets = Targets::default();
        // A null window posts to this thread. No desktop window needs to take focus.
        unsafe {
            let mut message = MSG::default();
            let receive = |message: &mut MSG| {
                PeekMessageW(message, std::ptr::null_mut(), CURSOR, CURSOR, PM_REMOVE) != 0
            };
            assert!(!receive(&mut message));
            point(0, &targets, Cursor::Crosshair);
            assert!(receive(&mut message));
            let previous = GetCursor();
            set_cursor(&targets);
            let shown = SetCursor(previous);
            assert_eq!(shown, LoadCursorW(std::ptr::null_mut(), IDC_CROSS));
            point(0, &targets, Cursor::Crosshair);
            assert!(!receive(&mut message));
        }
    }

    #[cfg(feature = "pointers")]
    #[test]
    fn overlay_cursors_use_the_system_shapes() {
        assert!(cursor_handle(Cursor::Hidden as u8).is_null());
        for (cursor, shape) in [
            (Cursor::Crosshair, IDC_CROSS),
            (Cursor::Move, IDC_SIZEALL),
            (Cursor::Text, IDC_IBEAM),
            (Cursor::NsResize, IDC_SIZENS),
            (Cursor::EwResize, IDC_SIZEWE),
            (Cursor::NwseResize, IDC_SIZENWSE),
            (Cursor::NeswResize, IDC_SIZENESW),
            (Cursor::Arrow, IDC_ARROW),
            (Cursor::Link, IDC_HAND),
            (Cursor::Help, IDC_HELP),
            (Cursor::Progress, IDC_APPSTARTING),
            (Cursor::Wait, IDC_WAIT),
            (Cursor::Forbidden, IDC_NO),
        ] {
            let handle = cursor_handle(cursor as u8);
            assert!(!handle.is_null(), "{cursor:?}");
            assert_eq!(handle, unsafe { LoadCursorW(std::ptr::null_mut(), shape) });
        }
    }

    #[cfg(feature = "login-item")]
    #[test]
    fn restoring_a_maximized_window_at_login_keeps_it_hidden() {
        let dir = tempfile::tempdir().unwrap();
        let place = dir.path().join("window");
        std::fs::write(&place, "10 10 210 210 1").unwrap();
        let shell = Shell {
            title: String::new(),
            kind: WindowKind::Framed {
                size: (200., 200.),
                minimum: (100., 100.),
            },
            place: Some(place),
            keep: true,
            #[cfg(feature = "hints")]
            hints: [None; 2],
            opened: None,
        };
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                std::ptr::null(),
                WS_OVERLAPPEDWINDOW,
                10,
                10,
                200,
                200,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            let restored = shell.restore(hwnd);
            let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
            DestroyWindow(hwnd);
            assert_eq!(restored, Some(true));
            assert_eq!(style & WS_VISIBLE, 0);
        }
    }

    #[test]
    fn seeded_a_move_after_a_press_stays_behind_it() {
        let moves = Moves::default();
        let keep = |x| {
            moves.keep(Motion {
                at: (x, 0),
                #[cfg(feature = "pointers")]
                held: Default::default(),
                #[cfg(feature = "pointers")]
                button: crate::Button::Up,
            })
        };
        let read = |slot: &Moved| slot.lock().unwrap().take().map(|motion| motion.at.0);
        let before = keep(1).unwrap();
        assert!(keep(2).is_none());
        // The press goes into the queue here, while the engine has read neither move.
        moves.part();
        let after = keep(3).expect("a move after the press takes its own turn");
        assert_eq!((read(&before), read(&after)), (Some(2), Some(3)));
    }

    #[cfg(feature = "surfaces")]
    #[test]
    fn a_move_of_another_device_stays_behind_its_kind() {
        let moves = Moves::default();
        let keep = |x| {
            moves.keep(Motion {
                at: (x, 0),
                held: Default::default(),
                button: crate::Button::Up,
            })
        };
        let mouse = keep(1).unwrap();
        assert!(!moves.points(0) && keep(2).is_none());
        // The kind of a pen goes into the queue here.
        assert!(moves.points(2 << 4));
        let pen = keep(3).expect("the pen's first move takes its own turn");
        let read = |slot: &Moved| slot.lock().unwrap().take().map(|motion| motion.at.0);
        assert_eq!((read(&mouse), read(&pen)), (Some(2), Some(3)));
    }

    #[cfg(feature = "pointers")]
    #[test]
    fn seeded_a_press_that_became_a_drag_stays_one() {
        use crate::Button::{Down, Dragged};
        for (dpi, places) in [
            (
                96,
                [((64, 40), Down), ((63, 43), Dragged), ((60, 40), Dragged)],
            ),
            (
                192,
                [((68, 40), Down), ((68, 42), Dragged), ((60, 40), Dragged)],
            ),
        ] {
            let mut press = Press::new((60, 40), 0);
            for (place, button) in places {
                assert_eq!(press.travel(place, dpi, 0, 0), button, "{place:?} at {dpi}");
            }
        }
    }

    #[test]
    fn seeded_a_window_never_opens_off_its_monitor() {
        let work = RECT {
            left: -1920,
            top: 40,
            right: 0,
            bottom: 1080,
        };
        assert_eq!(fit((-10, 1000), (800, 600), &work), (-800, 480, 800, 600));
        assert_eq!(
            fit((-3000, 0), (4000, 3000), &work),
            (-1920, 40, 1920, 1040)
        );
    }
}
