//! One hook thread per recording. The hook never calls the provider or waits for a reader.
use super::{EveryStream, GlobalPointerEvent};
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
    sync::{Arc, Mutex},
    thread::JoinHandle,
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, POINT, WPARAM},
    Graphics::Gdi::*,
    System::{
        LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount,
        Threading::GetCurrentThreadId,
    },
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Default)]
pub struct Provider {
    session: Arc<Mutex<Recording>>,
    worker: Option<JoinHandle<()>>,
}

#[derive(Default)]
pub(super) struct Recording {
    pub(super) armed: bool,
    pub(super) readers: Vec<EveryStream<GlobalPointerEvent>>,
    pub(super) wake: Option<Box<dyn Fn() + Send>>,
}

impl Recording {
    pub(super) fn stop(&mut self) {
        self.armed = false;
        if let Some(wake) = self.wake.take() {
            wake();
        }
    }

    pub(super) fn prune(&mut self) {
        if !self.readers.is_empty() {
            self.readers.retain(|reader| !reader.is_closed());
            if self.readers.is_empty() {
                self.stop();
            }
        }
    }

    pub(super) fn send(&mut self, event: GlobalPointerEvent) {
        if self.armed {
            self.readers
                .retain(|reader| reader.try_send(event.clone()).is_ok());
            self.armed = !self.readers.is_empty();
        }
    }

    fn end(&mut self) {
        self.armed = false;
        self.readers.clear();
    }
}

impl Provider {
    fn join(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }

    fn connect(&mut self, start: bool) -> Result<bool, String> {
        let mut session = self.session.lock().unwrap();
        session.prune();
        if !session.armed {
            drop(session);
            self.join();
            session = self.session.lock().unwrap();
            session.armed = start;
        }
        if session.armed && !session.readers.is_empty() && self.worker.is_none() {
            let shared = self.session.clone();
            let (ready, installed) = std::sync::mpsc::channel();
            let worker =
                std::thread::Builder::new().spawn(move || unsafe { listen(shared, ready) });
            match worker {
                Ok(worker) => {
                    self.worker = Some(worker);
                    drop(session);
                    return installed
                        .recv()
                        .map_err(|_| "Mouse monitor stopped.".into());
                }
                Err(error) => {
                    session.end();
                    return Err(error.to_string());
                }
            }
        }
        Ok(session.armed)
    }
}

impl Provider {
    pub fn start_listening(&mut self) -> Result<bool, String> {
        self.connect(true)
    }

    pub fn stop_listening(&mut self) -> Result<bool, String> {
        self.session.lock().unwrap().stop();
        self.join();
        Ok(true)
    }

    pub fn presses(&mut self, reader: EveryStream<GlobalPointerEvent>) -> Result<(), String> {
        let weak = Arc::downgrade(&self.session);
        {
            let mut session = self.session.lock().unwrap();
            session.prune();
            session.readers.push(reader.clone());
        }
        reader.on_close(move || {
            if let Some(session) = weak.upgrade() {
                // Dropping a reader during a broadcast also calls this hook.
                if let Ok(mut recording) = session.try_lock() {
                    recording.prune();
                }
            }
        });
        self.connect(false).map(|_| ())
    }
}

impl Drop for Provider {
    fn drop(&mut self) {
        self.session.lock().unwrap().stop();
        self.join();
    }
}

#[derive(Default)]
pub(super) struct Buttons(u8);

impl Buttons {
    // Attribute both halves of a drag to the app at the press.
    pub(super) fn edge(
        &mut self,
        message: u32,
        data: u32,
        outside: impl FnOnce() -> bool,
    ) -> Option<(bool, u8)> {
        let (down, button) = match message {
            WM_LBUTTONDOWN | WM_LBUTTONUP => (message == WM_LBUTTONDOWN, 0),
            WM_MBUTTONDOWN | WM_MBUTTONUP => (message == WM_MBUTTONDOWN, 1),
            WM_RBUTTONDOWN | WM_RBUTTONUP => (message == WM_RBUTTONDOWN, 2),
            WM_XBUTTONDOWN | WM_XBUTTONUP => (
                message == WM_XBUTTONDOWN,
                match data >> 16 {
                    1 => 3,
                    2 => 4,
                    _ => return None,
                },
            ),
            _ => return None,
        };
        let bit = 1 << button;
        let report = if down { outside() } else { self.0 & bit != 0 };
        self.0 &= !bit;
        if down && report {
            self.0 |= bit;
        }
        report.then_some((down, button))
    }
}

fn point(pixel: i32, origin: i32, dpi: u32) -> f64 {
    f64::from(origin) + (f64::from(pixel) - f64::from(origin)) * 96. / f64::from(dpi)
}

pub(super) struct Sample {
    pub(super) edge: (bool, u8),
    pub(super) at: POINT,
    pub(super) tick: u32,
    pub(super) keys: [bool; 4],
}

impl Sample {
    unsafe fn event(self) -> Option<GlobalPointerEvent> {
        let monitor = MonitorFromPoint(self.at, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (mut x, mut y) = (0, 0);
        if GetMonitorInfoW(monitor, &mut info) == 0
            || GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) != 0
            || x == 0
            || y == 0
        {
            return None;
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
        Some(self.record(
            info.rcMonitor.left,
            info.rcMonitor.top,
            x,
            y,
            GetTickCount(),
            now.as_secs_f64() * 1000.,
        ))
    }

    pub(super) fn record(
        self,
        left: i32,
        top: i32,
        x: u32,
        y: u32,
        tick: u32,
        now: f64,
    ) -> GlobalPointerEvent {
        let age = tick.wrapping_sub(self.tick);
        let [shift_key, ctrl_key, alt_key, meta_key] = self.keys;
        GlobalPointerEvent {
            kind: if self.edge.0 { "down" } else { "up" }.into(),
            button: self.edge.1.into(),
            screen_x: point(self.at.x, left, x),
            screen_y: point(self.at.y, top, y),
            shift_key,
            ctrl_key,
            alt_key,
            meta_key,
            time: now - f64::from(age),
        }
    }
}

pub(super) struct Inbox {
    buttons: Buttons,
    pub(super) pending: Vec<Sample>,
    pub(super) overflow: bool,
}

impl Inbox {
    pub(super) fn new() -> Self {
        Self {
            buttons: Buttons::default(),
            pending: Vec::with_capacity(64),
            overflow: false,
        }
    }

    // Wake the pump once per batch. Only a button event needs a hit test or modifier keys.
    pub(super) fn capture(
        &mut self,
        message: u32,
        mouse: &MSLLHOOKSTRUCT,
        outside: impl FnOnce() -> bool,
        held: impl Fn(u16) -> bool,
    ) -> bool {
        let Some(edge) = self.buttons.edge(message, mouse.mouseData, outside) else {
            return false;
        };
        if self.pending.len() == 64 {
            self.overflow = true;
            return false;
        }
        self.pending.push(Sample {
            edge,
            at: mouse.pt,
            tick: mouse.time,
            keys: [
                held(VK_SHIFT),
                held(VK_CONTROL),
                held(VK_MENU),
                held(VK_LWIN) || held(VK_RWIN),
            ],
        });
        self.pending.len() == 1
    }
}

// Windows calls the hook on the installing thread with no context argument.
// Its buffer lives only for that recording. Drain it outside the callback.
thread_local! {
    static INBOX: RefCell<Inbox> = RefCell::new(Inbox::new());
}

unsafe extern "system" fn hook(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let mouse = &*(data as *const MSLLHOOKSTRUCT);
        let outside = || {
            let mut pid = 0;
            GetWindowThreadProcessId(WindowFromPoint(mouse.pt), &mut pid);
            pid != 0 && pid != std::process::id()
        };
        let held = |key: u16| GetAsyncKeyState(key.into()) < 0;
        if INBOX.with_borrow_mut(|inbox| inbox.capture(message as u32, mouse, outside, held)) {
            PostThreadMessageW(GetCurrentThreadId(), WM_NULL, 0, 0);
        }
    }
    CallNextHookEx(null_mut(), code, message, data)
}

unsafe fn listen(shared: Arc<Mutex<Recording>>, ready: std::sync::mpsc::Sender<bool>) {
    let mut message = MSG::default();
    PeekMessageW(&mut message, null_mut(), WM_USER, WM_USER, PM_NOREMOVE);
    INBOX.with(|_| ());
    let mut session = shared.lock().unwrap();
    if !session.armed {
        let _ = ready.send(false);
        return;
    }
    let handle = SetWindowsHookExW(WH_MOUSE_LL, Some(hook), GetModuleHandleW(null()), 0);
    let _ = ready.send(!handle.is_null());
    if handle.is_null() {
        return session.end();
    }
    let thread = GetCurrentThreadId();
    session.wake = Some(Box::new(move || {
        PostThreadMessageW(thread, WM_NULL, 0, 0);
    }));
    let mut batch = Vec::with_capacity(64);
    while session.armed {
        drop(session);
        let received = GetMessageW(&mut message, null_mut(), 0, 0);
        let overflow = INBOX.with_borrow_mut(|inbox| {
            std::mem::swap(&mut batch, &mut inbox.pending);
            std::mem::take(&mut inbox.overflow)
        });
        session = shared.lock().unwrap();
        if !session.armed {
            break;
        }
        if received <= 0 {
            session.end();
            break;
        }
        for sample in batch.drain(..) {
            let Some(event) = sample.event() else {
                session.end();
                break;
            };
            session.send(event);
        }
        if overflow {
            session.end();
        }
    }
    session.wake = None;
    drop(session);
    UnhookWindowsHookEx(handle);
}
