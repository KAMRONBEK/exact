//! High-resolution per-session OS timer scheduler (LLP 1279 step 5, P12).
//!
//! Spawns no thread until the first timer is set. Uses native kernel timers without rounding or
//! a shared slow tick:
//! - Apple (`macos` / `ios` / `watchos`): `kqueue` with `EVFILT_TIMER`,
//!   `NOTE_NSECONDS | NOTE_CRITICAL`, and `EVFILT_USER` wake.
//! - Linux / Android: `timerfd_create(CLOCK_MONOTONIC)` + `eventfd` + `poll`.
//! - Windows: `CreateWaitableTimerExW(CREATE_WAITABLE_TIMER_HIGH_RESOLUTION)` + `CreateEventW`
//!   + `WaitForMultipleObjects`.
//! - Other platforms: `Condvar::wait_timeout` over a nanosecond `BTreeSet`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[derive(Default)]
struct State {
    closed: bool,
    by_id: BTreeMap<u64, Instant>,
    by_due: BTreeSet<(Instant, u64)>,
}

impl State {
    fn next_due(&self) -> Option<Instant> {
        self.by_due.first().map(|(at, _)| *at)
    }

    fn drain_due(&mut self, now: Instant) -> Vec<u64> {
        let mut fired = Vec::new();
        while let Some(&(at, id)) = self.by_due.first() {
            if at > now {
                break;
            }
            self.by_due.remove(&(at, id));
            self.by_id.remove(&id);
            fired.push(id);
        }
        fired
    }
}

/// Per-session high-resolution OS timer scheduler. Supports any number of concurrent timers.
pub struct OsTimerScheduler {
    state: Arc<Mutex<State>>,
    backend: Arc<WakeBackend>,
    on_fire: Arc<dyn Fn(u64) + Send + Sync>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl OsTimerScheduler {
    pub fn new(on_fire: impl Fn(u64) + Send + Sync + 'static) -> Self {
        Self {
            state: Arc::new(Mutex::new(State::default())),
            backend: Arc::new(WakeBackend::new()),
            on_fire: Arc::new(on_fire),
            thread: Mutex::new(None),
        }
    }

    fn ensure_thread(&self) {
        let mut slot = self.thread.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            return;
        }
        let state = self.state.clone();
        let backend = self.backend.clone();
        let on_fire = self.on_fire.clone();
        let handle = std::thread::Builder::new()
            .name("exact-timers".into())
            .spawn(move || backend.run(state, on_fire))
            .expect("spawn exact-timers thread");
        *slot = Some(handle);
    }

    /// Schedules timer `id` to fire after `delay` with nanosecond resolution.
    pub fn set(&self, id: u64, delay: Duration) {
        if delay.is_zero() {
            let closed = {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(due) = state.by_id.remove(&id) {
                    let was_first = state.next_due() == Some(due);
                    state.by_due.remove(&(due, id));
                    if was_first {
                        self.backend.sync_deadline(state.next_due());
                    }
                }
                state.closed
            };
            if !closed {
                (self.on_fire)(id);
            }
            return;
        }
        let due = Instant::now() + delay;
        {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.closed {
                return;
            }
            if let Some(prev) = state.by_id.insert(id, due) {
                state.by_due.remove(&(prev, id));
            }
            let earliest_before = state.next_due();
            state.by_due.insert((due, id));
            if earliest_before.is_none_or(|first| due <= first) {
                self.backend.sync_deadline(Some(due));
            }
        }
        self.ensure_thread();
    }

    /// Cancels timer `id`, returning whether it was pending.
    pub fn clear(&self, id: u64) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let removed = if let Some(due) = state.by_id.remove(&id) {
            let was_first = state.next_due() == Some(due);
            state.by_due.remove(&(due, id));
            if was_first {
                self.backend.sync_deadline(state.next_due());
            }
            true
        } else {
            false
        };
        removed
    }

    /// Cancels every timer whose id satisfies `predicate`.
    pub fn clear_where(&self, mut predicate: impl FnMut(u64) -> bool) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let first_before = state.next_due();
        let mut to_remove = Vec::new();
        for (&id, &due) in &state.by_id {
            if predicate(id) {
                to_remove.push((id, due));
            }
        }
        for (id, due) in &to_remove {
            state.by_id.remove(id);
            state.by_due.remove(&(*due, *id));
        }
        if !to_remove.is_empty() && state.next_due() != first_before {
            self.backend.sync_deadline(state.next_due());
        }
    }

    /// Whether the active OS backend uses kernel high-resolution timers rather than coarse fallback.
    pub fn is_high_resolution(&self) -> bool {
        #[cfg(windows)]
        {
            self.backend.is_high_resolution()
        }
        #[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
        {
            true
        }
        #[cfg(not(any(
            target_vendor = "apple",
            target_os = "linux",
            target_os = "android",
            windows
        )))]
        {
            false
        }
    }

    /// Cancels all pending timers without stopping the scheduler.
    pub fn clear_all(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.by_id.clear();
        state.by_due.clear();
        self.backend.sync_deadline(None);
    }
}

impl Drop for OsTimerScheduler {
    fn drop(&mut self) {
        {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.closed = true;
            state.by_id.clear();
            state.by_due.clear();
        }
        self.backend.wake();
        if let Some(handle) = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = handle.join();
        }
    }
}

// ---------------------------------------------------------------------------
// Apple backend: kqueue EVFILT_TIMER (NOTE_NSECONDS | NOTE_CRITICAL) + EVFILT_USER
// ---------------------------------------------------------------------------
#[cfg(target_vendor = "apple")]
mod platform {
    use super::*;
    use std::os::fd::RawFd;
    use std::ptr;

    const WAKE_IDENT: usize = 1;
    const TIMER_IDENT: usize = 2;

    pub(super) struct WakeBackend {
        kq: RawFd,
    }

    impl WakeBackend {
        pub(super) fn new() -> Self {
            // SAFETY: kqueue() and EVFILT_USER registration are standard Darwin syscalls.
            let kq = unsafe { libc::kqueue() };
            assert!(kq >= 0, "kqueue() failed");
            let flags = unsafe { libc::fcntl(kq, libc::F_GETFD) };
            if flags >= 0 {
                unsafe { libc::fcntl(kq, libc::F_SETFD, flags | libc::FD_CLOEXEC) };
            }
            let reg = libc::kevent {
                ident: WAKE_IDENT,
                filter: libc::EVFILT_USER,
                flags: libc::EV_ADD | libc::EV_CLEAR,
                fflags: 0,
                data: 0,
                udata: ptr::null_mut(),
            };
            unsafe { libc::kevent(kq, &reg, 1, ptr::null_mut(), 0, ptr::null()) };
            Self { kq }
        }

        pub(super) fn sync_deadline(&self, next_due: Option<Instant>) {
            let ev = match next_due {
                Some(due) => {
                    let ns = due
                        .saturating_duration_since(Instant::now())
                        .as_nanos()
                        .clamp(1, isize::MAX as u128) as isize;
                    libc::kevent {
                        ident: TIMER_IDENT,
                        filter: libc::EVFILT_TIMER,
                        flags: libc::EV_ADD | libc::EV_ONESHOT,
                        fflags: libc::NOTE_NSECONDS | libc::NOTE_CRITICAL,
                        data: ns,
                        udata: ptr::null_mut(),
                    }
                }
                None => libc::kevent {
                    ident: TIMER_IDENT,
                    filter: libc::EVFILT_TIMER,
                    flags: libc::EV_DELETE,
                    fflags: 0,
                    data: 0,
                    udata: ptr::null_mut(),
                },
            };
            // SAFETY: `kqueue` registration is thread-safe; `self.kq` stays open until `Drop`.
            unsafe { libc::kevent(self.kq, &ev, 1, ptr::null_mut(), 0, ptr::null()) };
        }

        pub(super) fn wake(&self) {
            let trig = libc::kevent {
                ident: WAKE_IDENT,
                filter: libc::EVFILT_USER,
                flags: 0,
                fflags: libc::NOTE_TRIGGER,
                data: 0,
                udata: ptr::null_mut(),
            };
            // SAFETY: `self.kq` stays open until `Drop` after the worker thread joins.
            unsafe { libc::kevent(self.kq, &trig, 1, ptr::null_mut(), 0, ptr::null()) };
        }

        pub(super) fn run(
            &self,
            state: Arc<Mutex<State>>,
            on_fire: Arc<dyn Fn(u64) + Send + Sync>,
        ) {
            loop {
                let (fired, closed) = {
                    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                    if s.closed {
                        (Vec::new(), true)
                    } else {
                        let fired = s.drain_due(Instant::now());
                        if let Some(next) = s.next_due() {
                            self.sync_deadline(Some(next));
                        }
                        (fired, false)
                    }
                };
                for id in fired {
                    on_fire(id);
                }
                if closed {
                    break;
                }
                let mut events = [libc::kevent {
                    ident: 0,
                    filter: 0,
                    flags: 0,
                    fflags: 0,
                    data: 0,
                    udata: ptr::null_mut(),
                }; 2];
                // SAFETY: valid buffer and live `self.kq`; deadlines are armed directly by `sync_deadline`.
                let _ = unsafe {
                    libc::kevent(
                        self.kq,
                        ptr::null(),
                        0,
                        events.as_mut_ptr(),
                        events.len() as i32,
                        ptr::null(),
                    )
                };
            }
        }
    }

    impl Drop for WakeBackend {
        fn drop(&mut self) {
            unsafe { libc::close(self.kq) };
        }
    }
}

// ---------------------------------------------------------------------------
// Linux / Android backend: timerfd + eventfd + poll
// ---------------------------------------------------------------------------
#[cfg(any(target_os = "linux", target_os = "android"))]
mod platform {
    use super::*;
    use std::os::fd::RawFd;

    pub(super) struct WakeBackend {
        tfd: RawFd,
        efd: RawFd,
    }

    impl WakeBackend {
        pub(super) fn new() -> Self {
            let tfd = unsafe {
                libc::timerfd_create(
                    libc::CLOCK_MONOTONIC,
                    libc::TFD_CLOEXEC | libc::TFD_NONBLOCK,
                )
            };
            assert!(tfd >= 0, "timerfd_create failed");
            let efd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
            assert!(efd >= 0, "eventfd failed");
            Self { tfd, efd }
        }

        pub(super) fn sync_deadline(&self, next_due: Option<Instant>) {
            let spec = match next_due {
                Some(due) => {
                    let rem = due.saturating_duration_since(Instant::now());
                    libc::itimerspec {
                        it_interval: libc::timespec {
                            tv_sec: 0,
                            tv_nsec: 0,
                        },
                        it_value: libc::timespec {
                            tv_sec: rem.as_secs() as libc::time_t,
                            tv_nsec: if rem.is_zero() {
                                1
                            } else {
                                rem.subsec_nanos() as libc::c_long
                            },
                        },
                    }
                }
                None => libc::itimerspec {
                    it_interval: libc::timespec {
                        tv_sec: 0,
                        tv_nsec: 0,
                    },
                    it_value: libc::timespec {
                        tv_sec: 0,
                        tv_nsec: 0,
                    },
                },
            };
            unsafe { libc::timerfd_settime(self.tfd, 0, &spec, std::ptr::null_mut()) };
        }

        pub(super) fn wake(&self) {
            let one: u64 = 1;
            unsafe {
                libc::write(
                    self.efd,
                    (&one as *const u64).cast::<libc::c_void>(),
                    std::mem::size_of::<u64>(),
                );
            }
        }

        pub(super) fn run(
            &self,
            state: Arc<Mutex<State>>,
            on_fire: Arc<dyn Fn(u64) + Send + Sync>,
        ) {
            // Request minimal hrtimer slack on the dedicated timerfd thread so kernel coalescing
            // does not add the default 50 us slack on top of the requested deadline.
            unsafe { libc::prctl(libc::PR_SET_TIMERSLACK, 1, 0, 0, 0) };
            let mut fds = [
                libc::pollfd {
                    fd: self.tfd,
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: self.efd,
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            loop {
                let (fired, closed) = {
                    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                    if s.closed {
                        (Vec::new(), true)
                    } else {
                        let fired = s.drain_due(Instant::now());
                        if let Some(next) = s.next_due() {
                            self.sync_deadline(Some(next));
                        }
                        (fired, false)
                    }
                };
                for id in fired {
                    on_fire(id);
                }
                if closed {
                    break;
                }
                unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) };
                let mut buf = 0u64;
                if (fds[0].revents & libc::POLLIN) != 0 {
                    unsafe {
                        libc::read(
                            self.tfd,
                            (&mut buf as *mut u64).cast::<libc::c_void>(),
                            std::mem::size_of::<u64>(),
                        );
                    }
                }
                if (fds[1].revents & libc::POLLIN) != 0 {
                    unsafe {
                        libc::read(
                            self.efd,
                            (&mut buf as *mut u64).cast::<libc::c_void>(),
                            std::mem::size_of::<u64>(),
                        );
                    }
                }
            }
        }
    }

    impl Drop for WakeBackend {
        fn drop(&mut self) {
            unsafe {
                libc::close(self.tfd);
                libc::close(self.efd);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Windows backend: high-resolution waitable timer + wake event
// ---------------------------------------------------------------------------
#[cfg(windows)]
mod platform {
    use super::*;
    use std::ffi::c_void;
    use std::ptr;

    type Handle = *mut c_void;

    const CREATE_WAITABLE_TIMER_HIGH_RESOLUTION: u32 = 0x0000_0002;
    const TIMER_ALL_ACCESS: u32 = 0x001F_0003;
    const INFINITE: u32 = 0xFFFF_FFFF;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateWaitableTimerExW(
            attrs: *const c_void,
            name: *const u16,
            flags: u32,
            desired_access: u32,
        ) -> Handle;
        fn SetWaitableTimer(
            timer: Handle,
            due_time: *const i64,
            period: i32,
            completion: *const c_void,
            arg: *const c_void,
            resume: i32,
        ) -> i32;
        fn CancelWaitableTimer(timer: Handle) -> i32;
        fn CreateEventW(
            attrs: *const c_void,
            manual_reset: i32,
            initial_state: i32,
            name: *const u16,
        ) -> Handle;
        fn SetEvent(event: Handle) -> i32;
        fn WaitForMultipleObjects(
            count: u32,
            handles: *const Handle,
            wait_all: i32,
            timeout_ms: u32,
        ) -> u32;
        fn CloseHandle(handle: Handle) -> i32;
    }

    pub(super) struct WakeBackend {
        timer: Handle,
        wake_event: Handle,
        high_resolution: bool,
    }

    // SAFETY: Win32 timer and event handles are kernel objects safe to signal/wait across threads.
    unsafe impl Send for WakeBackend {}
    unsafe impl Sync for WakeBackend {}

    impl WakeBackend {
        pub(super) fn new() -> Self {
            // SAFETY: Standard Win32 synchronization object creation with null name/security.
            let (timer, high_resolution) = unsafe {
                let hi = CreateWaitableTimerExW(
                    ptr::null(),
                    ptr::null(),
                    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                    TIMER_ALL_ACCESS,
                );
                if !hi.is_null() {
                    (hi, true)
                } else {
                    (
                        CreateWaitableTimerExW(ptr::null(), ptr::null(), 0, TIMER_ALL_ACCESS),
                        false,
                    )
                }
            };
            assert!(!timer.is_null(), "CreateWaitableTimerExW failed");
            let wake_event = unsafe { CreateEventW(ptr::null(), 0, 0, ptr::null()) };
            assert!(!wake_event.is_null(), "CreateEventW failed");
            Self {
                timer,
                wake_event,
                high_resolution,
            }
        }

        pub(super) fn is_high_resolution(&self) -> bool {
            self.high_resolution
        }

        pub(super) fn sync_deadline(&self, next_due: Option<Instant>) {
            match next_due {
                Some(due) => {
                    let rem = due.saturating_duration_since(Instant::now());
                    // Negative 100 ns intervals specify a relative waitable timer deadline.
                    let ticks_100ns = (rem.as_nanos() / 100).clamp(1, i64::MAX as u128) as i64;
                    let due_time = -ticks_100ns;
                    unsafe {
                        SetWaitableTimer(self.timer, &due_time, 0, ptr::null(), ptr::null(), 0);
                    }
                }
                None => {
                    unsafe { CancelWaitableTimer(self.timer) };
                }
            }
        }

        pub(super) fn wake(&self) {
            unsafe { SetEvent(self.wake_event) };
        }

        pub(super) fn run(
            &self,
            state: Arc<Mutex<State>>,
            on_fire: Arc<dyn Fn(u64) + Send + Sync>,
        ) {
            let handles = [self.timer, self.wake_event];
            loop {
                let (fired, closed) = {
                    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                    if s.closed {
                        (Vec::new(), true)
                    } else {
                        let fired = s.drain_due(Instant::now());
                        if let Some(next) = s.next_due() {
                            self.sync_deadline(Some(next));
                        }
                        (fired, false)
                    }
                };
                for id in fired {
                    on_fire(id);
                }
                if closed {
                    break;
                }
                // SAFETY: `handles` remain open until `Drop` after this thread joins.
                unsafe {
                    WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, INFINITE);
                }
            }
        }
    }

    impl Drop for WakeBackend {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.timer);
                CloseHandle(self.wake_event);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Fallback (other platforms): Condvar wait_timeout over BTreeSet
// ---------------------------------------------------------------------------
#[cfg(not(any(
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android",
    windows
)))]
mod platform {
    use super::*;
    use std::sync::Condvar;

    pub(super) struct WakeBackend {
        cv: Condvar,
    }

    impl WakeBackend {
        pub(super) fn new() -> Self {
            Self { cv: Condvar::new() }
        }

        pub(super) fn sync_deadline(&self, _: Option<Instant>) {
            self.cv.notify_one();
        }

        pub(super) fn wake(&self) {
            self.cv.notify_one();
        }

        pub(super) fn run(
            &self,
            state: Arc<Mutex<State>>,
            on_fire: Arc<dyn Fn(u64) + Send + Sync>,
        ) {
            let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if s.closed {
                    break;
                }
                let fired = s.drain_due(Instant::now());
                if !fired.is_empty() {
                    drop(s);
                    for id in fired {
                        on_fire(id);
                    }
                    s = state.lock().unwrap_or_else(|e| e.into_inner());
                    continue;
                }
                match s.next_due() {
                    Some(due) => {
                        let now = Instant::now();
                        if due <= now {
                            continue;
                        }
                        let (guard, _) = self
                            .cv
                            .wait_timeout(s, due.saturating_duration_since(now))
                            .unwrap_or_else(|e| e.into_inner());
                        s = guard;
                    }
                    None => {
                        s = self.cv.wait(s).unwrap_or_else(|e| e.into_inner());
                    }
                }
            }
        }
    }
}

use platform::WakeBackend;
