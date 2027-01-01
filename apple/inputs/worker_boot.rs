//! Idle reclamation for AppKit workers (LLP 1252 §8).
use super::{Arc, Condvar, Mutex, PublishedMeta};
use std::ffi::c_void;
use std::sync::Weak;
use std::time::{Duration, Instant};

const QUIET: Duration = Duration::from_secs(3);
const QOS_CLASS_UTILITY: isize = 0x11;
type Session = (Mutex<PublishedMeta>, Condvar);

extern "C" {
    fn dispatch_get_global_queue(identifier: isize, flags: usize) -> *mut c_void;
    fn dispatch_time(when: u64, delta: i64) -> u64;
    fn dispatch_after_f(
        when: u64,
        queue: *mut c_void,
        context: *mut c_void,
        work: unsafe extern "C" fn(*mut c_void),
    );
}

#[path = "reclaim.rs"]
mod reclaim;
use reclaim::release_malloc_pages;

#[derive(Default)]
pub(super) struct IdleRelief {
    deadline: Option<Instant>,
    scrolling: usize,
}

impl IdleRelief {
    // A pending deadline owns exactly one callback. Input and receipts can
    // move it but only a burst or a scroll settlement starts a fresh one.
    pub(super) fn activity(&mut self, session: &Arc<Session>, burst: bool) {
        if self.scrolling != 0 || (!burst && self.deadline.is_none()) {
            return;
        }
        if self.deadline.replace(Instant::now() + QUIET).is_none() {
            schedule_after(session, QUIET);
        }
    }

    pub(super) fn scroll(&mut self, session: &Arc<Session>, active: bool) {
        if active {
            self.scrolling += 1;
        } else {
            self.scrolling = self.scrolling.saturating_sub(1);
            self.activity(session, true);
        }
    }

    fn remaining(&mut self, now: Instant) -> Option<Duration> {
        let due = self.deadline?;
        if now >= due || self.scrolling != 0 {
            self.deadline = None;
        }
        (self.scrolling == 0).then(|| due.saturating_duration_since(now))
    }
}

fn schedule_after(session: &Arc<Session>, delay: Duration) {
    let context = Weak::into_raw(Arc::downgrade(session)).cast_mut().cast();
    unsafe {
        let queue = dispatch_get_global_queue(QOS_CLASS_UTILITY, 0);
        let when = dispatch_time(0, delay.as_nanos() as i64);
        dispatch_after_f(when, queue, context, on_timer);
    }
}

unsafe extern "C" fn on_timer(context: *mut c_void) {
    // Dispatch consumes the weak reference once, even if the window has closed.
    let Some(session) = Weak::from_raw(context.cast::<Session>()).upgrade() else {
        return;
    };
    let Ok(mut meta) = session.0.lock() else {
        return;
    };
    if meta.closed {
        return;
    }
    let remaining = meta.idle_relief.remaining(Instant::now());
    drop(meta);
    match remaining {
        Some(Duration::ZERO) => release_malloc_pages(),
        Some(delay) => schedule_after(&session, delay),
        None => {}
    }
}

#[cfg(all(test, not(feature = "shown-archive"), not(exact_core_product)))]
#[path = "worker_boot_tests.rs"]
mod tests;

/// A gesture can outlast a report batch or produce no reports at all.
/// # Safety
/// Main owns a live worker session and pairs each start with one end.
#[no_mangle]
pub unsafe extern "C" fn exact_worker_scroll_active(raw: *mut c_void, active: bool) {
    if let Some(session) = raw.cast::<super::WorkerSession>().as_ref() {
        let meta = &session.meta;
        meta.0.lock().unwrap().idle_relief.scroll(meta, active);
    }
}
