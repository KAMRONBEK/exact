//! Runs the closures that app code sends to the window's thread.
use super::*;

pub(super) struct Win32MainQueue {
    inner: std::sync::Arc<
        std::sync::Mutex<Option<(isize, Vec<display::app_code::PendingMainClosure>)>>,
    >,
}

impl Win32MainQueue {
    pub(super) fn new(hwnd: HWND) -> Self {
        Self {
            inner: std::sync::Arc::new(std::sync::Mutex::new(Some((hwnd as isize, Vec::new())))),
        }
    }

    pub(super) fn hook(&self) -> display::app_code::DesktopPlatformMainHook {
        let inner = self.inner.clone();
        std::sync::Arc::new(move |closure, done| {
            let pending = display::app_code::PendingMainClosure::new(closure, done);
            let target = {
                let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                // One message drains the whole queue, so a burst cannot fill the window's own.
                guard.as_mut().and_then(|(hwnd, queue)| {
                    queue.push(pending);
                    (queue.len() == 1).then_some(*hwnd)
                })
            };
            if let Some(hwnd) = target {
                if unsafe { PostMessageW(hwnd as HWND, PLATFORM_MAIN, 0, 0) } == 0 {
                    // Window message queue is gone; cancel queued jobs if still present.
                    let leftover = {
                        let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                        guard.take().map(|(_, q)| q).unwrap_or_default()
                    };
                    for job in leftover {
                        job.cancel("Win32 window closed");
                    }
                }
            }
        })
    }

    pub(super) fn drain(&self, hwnd: HWND) {
        let jobs = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .as_mut()
                .map(|(_, q)| std::mem::take(q))
                .unwrap_or_default()
        };
        for job in jobs {
            job.run_windows(hwnd.cast());
        }
    }

    pub(super) fn close(&self) {
        let leftover = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.take().map(|(_, q)| q).unwrap_or_default()
        };
        for job in leftover {
            job.cancel("Win32 window closed");
        }
    }
}
