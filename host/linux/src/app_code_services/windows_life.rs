//! Windows lifecycle backend for compiled app code (LLP 1279 step 5d, P12).
//!
//! Creates one per-session invisible `HWND_MESSAGE` window (never visible on any desktop;
//! LLP 1197.001) on a monitor thread for WTS session lock/unlock, suspend/resume, and
//! cooldown-throttled low-memory notifications, plus `PowerCreateRequest` background guards.

use super::{DesktopLifePusher, DesktopLifeTasks};
use exact_library_session::{
    abi, services::LifeBackend, LifeEvent, LifeTaskReply, Replies, ServiceReply, Token,
};
use std::{
    ffi::c_void,
    ptr,
    sync::{Arc, OnceLock},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    core::{w, PCWSTR, PWSTR},
    Win32::{
        Foundation::{
            CloseHandle, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WAIT_OBJECT_0, WAIT_TIMEOUT,
            WPARAM,
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            Memory::{CreateMemoryResourceNotification, LowMemoryResourceNotification},
            Power::{
                PowerClearRequest, PowerCreateRequest, PowerRegisterSuspendResumeNotification,
                PowerRequestExecutionRequired, PowerRequestSystemRequired, PowerSetRequest,
                PowerUnregisterSuspendResumeNotification, HPOWERNOTIFY, POWER_REQUEST_TYPE,
            },
            RemoteDesktop::{
                WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
                NOTIFY_FOR_THIS_SESSION,
            },
            Threading::{
                INFINITE, POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
            },
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetWindowLongPtrW,
            MsgWaitForMultipleObjects, PeekMessageW, PostMessageW, RegisterClassExW,
            SetWindowLongPtrW, TranslateMessage, DEVICE_NOTIFY_WINDOW_HANDLE, GWLP_USERDATA,
            HWND_MESSAGE, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND,
            PM_REMOVE, QS_ALLINPUT, WINDOW_EX_STYLE, WINDOW_STYLE, WM_POWERBROADCAST, WM_QUIT,
            WM_WTSSESSION_CHANGE, WNDCLASSEXW, WTS_CONSOLE_CONNECT, WTS_CONSOLE_DISCONNECT,
            WTS_REMOTE_CONNECT, WTS_REMOTE_DISCONNECT, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
        },
    },
};

const LOW_MEMORY_COOLDOWN: Duration = Duration::from_secs(5);
const CLASS_NAME: PCWSTR = w!("ExactWinLifeMessageWindow");
static MSG_CLASS_ATOM: OnceLock<u16> = OnceLock::new();

fn ensure_message_class(instance: HINSTANCE) {
    let _ = MSG_CLASS_ATOM.get_or_init(|| unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(life_wnd_proc),
            hInstance: instance,
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        RegisterClassExW(&wc)
    });
}

struct PowerRequestGuard {
    handle: HANDLE,
    kind: POWER_REQUEST_TYPE,
}
unsafe impl Send for PowerRequestGuard {}
unsafe impl Sync for PowerRequestGuard {}

impl PowerRequestGuard {
    fn acquire(reason: &str) -> Option<Self> {
        let mut wide: Vec<u16> = if reason.is_empty() {
            "Exact background work"
        } else {
            reason
        }
        .encode_utf16()
        .chain([0])
        .collect();
        let ctx = REASON_CONTEXT {
            Version: 0,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: PWSTR(wide.as_mut_ptr()),
            },
        };
        let handle = unsafe { PowerCreateRequest(&ctx) }.ok()?;
        for kind in [PowerRequestExecutionRequired, PowerRequestSystemRequired] {
            if unsafe { PowerSetRequest(handle, kind) }.is_ok() {
                return Some(Self { handle, kind });
            }
        }
        let _ = unsafe { CloseHandle(handle) };
        None
    }
}

impl Drop for PowerRequestGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = PowerClearRequest(self.handle, self.kind);
            let _ = CloseHandle(self.handle);
        }
    }
}

type SharedWinLife = DesktopLifeTasks<PowerRequestGuard>;

unsafe extern "system" fn life_wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if raw != 0 {
        let st = &*(raw as *const SharedWinLife);
        let code = wp.0 as u32;
        match (msg, code) {
            (WM_POWERBROADCAST, PBT_APMSUSPEND) => {
                st.emit_suspend();
                return LRESULT(1);
            }
            (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND) => {
                st.life_pusher.set_system_awake(true);
                return LRESULT(1);
            }
            (
                WM_WTSSESSION_CHANGE,
                WTS_SESSION_LOCK | WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT,
            ) => {
                st.life_pusher.set_session_unlocked(false);
                return LRESULT(0);
            }
            (
                WM_WTSSESSION_CHANGE,
                WTS_SESSION_UNLOCK | WTS_CONSOLE_CONNECT | WTS_REMOTE_CONNECT,
            ) => {
                st.life_pusher.set_session_unlocked(true);
                return LRESULT(0);
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

struct MonitorThread {
    hwnd: isize,
    handle: Option<JoinHandle<()>>,
}

impl Drop for MonitorThread {
    fn drop(&mut self) {
        if self.hwnd != 0 {
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(self.hwnd as *mut c_void)),
                    WM_QUIT,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

/// Removes `low_mem` from `MsgWaitForMultipleObjects` for `cooldown` after each report so a
/// continuously signalled low-memory handle never busy-spins the monitor thread (B.9).
unsafe fn run_life_wait_loop(
    low_mem: Option<HANDLE>,
    cooldown: Duration,
    mut on_low_mem: impl FnMut(),
) -> u64 {
    let (mut msg, mut resume_at, mut wait_calls) = (MSG::default(), None::<Instant>, 0u64);
    'outer: loop {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            if msg.message == WM_QUIT {
                break 'outer;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let now = Instant::now();
        let (wait_low, timeout_ms) = match (low_mem, resume_at) {
            (None, _) => (false, INFINITE),
            (Some(_), None) => (true, INFINITE),
            (Some(_), Some(at)) if now >= at => {
                resume_at = None;
                (true, INFINITE)
            }
            (Some(_), Some(at)) => (
                false,
                (at.saturating_duration_since(now)
                    .as_millis()
                    .min(u128::from(INFINITE - 1)) as u32)
                    .max(1),
            ),
        };
        wait_calls += 1;
        let handles = low_mem.filter(|_| wait_low).map(|h| [h]);
        let wait = MsgWaitForMultipleObjects(
            handles.as_ref().map(|a| a.as_slice()),
            false,
            timeout_ms,
            QS_ALLINPUT,
        );
        if wait_low && wait == WAIT_OBJECT_0 {
            resume_at = Some(Instant::now() + cooldown);
            on_low_mem();
        } else if wait == WAIT_TIMEOUT {
            resume_at = None;
        }
    }
    wait_calls
}

fn start_windows_life_monitor(shared: Arc<SharedWinLife>) -> Option<MonitorThread> {
    let (tx, rx) = std::sync::mpsc::channel::<isize>();
    let handle = thread::Builder::new()
        .name("exact-win-life".into())
        .spawn(move || unsafe {
            let inst = GetModuleHandleW(None)
                .map(HINSTANCE::from)
                .unwrap_or_default();
            ensure_message_class(inst);
            let Ok(hwnd) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                CLASS_NAME,
                w!("ExactLifeMonitor"),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(inst),
                None,
            ) else {
                let _ = tx.send(0);
                return;
            };
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Arc::as_ptr(&shared) as isize);
            let wts_ok = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION).is_ok();
            let mut power_reg = ptr::null_mut();
            let _ = PowerRegisterSuspendResumeNotification(
                DEVICE_NOTIFY_WINDOW_HANDLE,
                HANDLE(hwnd.0),
                &mut power_reg,
            );
            let low_mem = CreateMemoryResourceNotification(LowMemoryResourceNotification).ok();
            let _ = tx.send(hwnd.0 as isize);
            let _ = run_life_wait_loop(low_mem, LOW_MEMORY_COOLDOWN, || {
                shared.life_pusher.push_event(
                    None,
                    LifeEvent {
                        kind: abi::life_kind::MEMORY_WARNING,
                        task_id: 0,
                    },
                );
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if let Some(h) = low_mem {
                let _ = CloseHandle(h);
            }
            if !power_reg.is_null() {
                let _ = PowerUnregisterSuspendResumeNotification(HPOWERNOTIFY(power_reg as isize));
            }
            if wts_ok {
                let _ = WTSUnRegisterSessionNotification(hwnd);
            }
            let _ = DestroyWindow(hwnd);
        })
        .ok()?;
    let hwnd = rx.recv().ok().unwrap_or(0);
    if hwnd == 0 {
        let _ = handle.join();
        None
    } else {
        Some(MonitorThread {
            hwnd,
            handle: Some(handle),
        })
    }
}

/// Per-session Windows lifecycle backend (P12).
pub struct WindowsLifeBackend {
    app_id: String,
    shared: Arc<SharedWinLife>,
    next_id: u64,
    monitor: Option<MonitorThread>,
}

impl WindowsLifeBackend {
    pub fn new(app_id: String, replies: Replies, life_pusher: DesktopLifePusher) -> Self {
        let shared = DesktopLifeTasks::new(replies, life_pusher);
        let monitor = start_windows_life_monitor(shared.clone());
        Self {
            app_id,
            shared,
            next_id: 0,
            monitor,
        }
    }

    pub fn monitor_hwnd(&self) -> Option<isize> {
        self.monitor.as_ref().map(|m| m.hwnd)
    }
}

impl LifeBackend for WindowsLifeBackend {
    fn begin_task(&mut self, token: Token, name: String, replies: &Replies) {
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let task_id = self.next_id;
        let reason = if name.is_empty() {
            format!("{} background work", self.app_id)
        } else {
            format!("{}: {name}", self.app_id)
        };
        self.shared.insert(
            task_id,
            token.opening(),
            PowerRequestGuard::acquire(&reason),
        );
        replies.give_service(
            token,
            ServiceReply::LifeTask(Ok(LifeTaskReply {
                task_id,
                remaining_ms: None,
            })),
        );
    }

    fn end_task(&mut self, opening: u64, task_id: u64) {
        self.shared.end_task(opening, task_id);
    }

    fn close_opening(&mut self, opening: u64) {
        self.shared.close_opening(opening);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use windows::Win32::{
        System::Threading::{CreateEventW, GetCurrentThreadId},
        UI::WindowsAndMessaging::{PostThreadMessageW, PM_NOREMOVE},
    };

    #[test]
    fn b9_signalled_low_mem_event_does_not_busy_spin() {
        let ev = unsafe { CreateEventW(None, true, true, None) }.unwrap();
        let (ev_raw, emitted) = (ev.0 as usize, Arc::new(AtomicUsize::new(0)));
        let (ew, (tid_tx, tid_rx)) = (emitted.clone(), std::sync::mpsc::channel::<u32>());
        let handle = thread::spawn(move || unsafe {
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            let _ = tid_tx.send(GetCurrentThreadId());
            run_life_wait_loop(
                Some(HANDLE(ev_raw as *mut c_void)),
                Duration::from_millis(250),
                || {
                    ew.fetch_add(1, Ordering::SeqCst);
                },
            )
        });
        let tid = tid_rx.recv().unwrap();
        thread::sleep(Duration::from_millis(120));
        unsafe { PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)).unwrap() };
        let wait_calls = handle.join().unwrap();
        let _ = unsafe { CloseHandle(ev) };
        assert_eq!(emitted.load(Ordering::SeqCst), 1);
        assert!(
            wait_calls <= 4,
            "low-memory handle busy-spun ({wait_calls} wait calls in 120 ms)"
        );
    }
}
