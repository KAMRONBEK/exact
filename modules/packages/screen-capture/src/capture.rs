use super::{Rect, Snapshot, Still};
use exact_grants::{GrantSet, Operation};
use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread::{self, JoinHandle},
};
use windows::{
    core::{factory, w, Error, Result, BOOL},
    Graphics::Capture::{GraphicsCaptureItem, GraphicsCaptureSession},
    Win32::{
        Foundation::{E_ABORT, E_ACCESSDENIED, E_FAIL, HWND, LPARAM, POINT, RECT},
        Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR},
        System::WinRT::{
            Graphics::Capture::IGraphicsCaptureItemInterop, RoInitialize, RoUninitialize,
            RO_INIT_MULTITHREADED,
        },
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};

mod frame;

fn grant(grants: &GrantSet) -> Result<()> {
    if grants.permits(&Operation::NativeModule {
        module: "screen-capture".into(),
        op: "captureScreens".into(),
    }) {
        Ok(())
    } else {
        Err(Error::new(
            E_ACCESSDENIED,
            "Grant screen-capture.captureScreens before requesting a still",
        ))
    }
}

/// Whether the requesting session has ended the capture. Teardown and each step take the
/// same lock, so no step begins after the teardown returns.
#[derive(Clone, Default)]
struct Request(Arc<Mutex<bool>>);

impl Request {
    fn ended(&self) -> MutexGuard<'_, bool> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run a step that reads the desktop, unless the session has ended.
    fn step<T>(&self, step: impl FnOnce() -> Result<T>) -> Result<T> {
        let ended = self.ended();
        if *ended {
            return Err(Error::new(E_ABORT, "The capture request ended"));
        }
        step()
    }

    /// Give up a finished snapshot when the session ended meanwhile.
    fn run(&self, worker: impl FnOnce(&Self) -> Result<Snapshot>) -> Result<Snapshot> {
        let snapshot = worker(self)?;
        self.step(|| Ok(snapshot))
    }
}

/// A capture in progress. Keep it in the requesting session. Dropping it ends the request:
/// no display starts after the drop returns, and `join` gives no picture.
pub struct Capture<T = Snapshot> {
    request: Request,
    worker: Option<JoinHandle<Result<T>>>,
}

impl<T> Capture<T> {
    pub fn is_finished(&self) -> bool {
        self.worker.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Wait for the worker. Present the overlay only after this succeeds.
    /// After `capture_with` it succeeds once `deliver` returned, whatever the result was.
    pub fn join(mut self) -> Result<T> {
        let worker = self.worker.take().expect("a capture is joined once");
        worker
            .join()
            .unwrap_or_else(|_| Err(Error::new(E_FAIL, "The screen capture worker stopped")))
    }
}

impl<T> Drop for Capture<T> {
    fn drop(&mut self) {
        *self.request.ended() = true;
    }
}

/// Covers one capture. Keep in the requesting session until its next capture action or teardown.
pub struct Consent(());

impl Consent {
    /// Call on the thread of `owner`, the window that asks. The question stays in front of it.
    pub fn request(grants: &GrantSet, owner: Option<HWND>) -> Result<Self> {
        Self::authorize(grants, owner, |owner| unsafe {
            MessageBoxW(
                owner,
                w!("Allow this app to take one screenshot of every display and read the pointer position on your next capture action?"),
                w!("Capture all displays"),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
            )
        })
    }

    fn authorize(
        grants: &GrantSet,
        owner: Option<HWND>,
        ask: impl FnOnce(Option<HWND>) -> MESSAGEBOX_RESULT,
    ) -> Result<Self> {
        grant(grants)?;
        // A dialog that could not open answers 0.
        (ask(owner) == IDYES)
            .then_some(Self(()))
            .ok_or_else(|| Error::new(E_ACCESSDENIED, "Screen capture declined"))
    }

    /// Call on the capture action.
    pub fn capture(self, current: &GrantSet) -> Result<Capture> {
        self.start(current, desktop, std::convert::identity)
    }

    /// Deliver the result on the worker thread. Keep the handle until the call retires.
    /// `deliver` can be running when the handle drops, so let it hold its session weakly.
    pub fn capture_with(
        self,
        current: &GrantSet,
        deliver: impl FnOnce(Result<Snapshot>) + Send + 'static,
    ) -> Result<Capture<()>> {
        self.tell(current, desktop, deliver)
    }

    fn tell(
        self,
        current: &GrantSet,
        worker: impl FnOnce(&Request) -> Result<Snapshot> + Send + 'static,
        deliver: impl FnOnce(Result<Snapshot>) + Send + 'static,
    ) -> Result<Capture<()>> {
        self.start(current, worker, move |result| {
            deliver(result);
            Ok(())
        })
    }

    fn start<T: Send + 'static>(
        self,
        current: &GrantSet,
        worker: impl FnOnce(&Request) -> Result<Snapshot> + Send + 'static,
        deliver: impl FnOnce(Result<Snapshot>) -> Result<T> + Send + 'static,
    ) -> Result<Capture<T>> {
        grant(current)?;
        let request = Request::default();
        let running = request.clone();
        let worker = thread::Builder::new()
            .spawn(move || {
                let result = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.and_then(|()| {
                    let result = running.run(worker);
                    unsafe { RoUninitialize() };
                    result
                });
                deliver(result)
            })
            .map_err(|_| Error::new(E_FAIL, "Could not start the screen capture worker"))?;
        Ok(Capture {
            request,
            worker: Some(worker),
        })
    }
}

#[derive(PartialEq)]
struct Monitor {
    handle: HMONITOR,
    bounds: Rect,
    dpi: u32,
}

fn monitors() -> Result<Vec<Monitor>> {
    unsafe extern "system" fn visit(
        handle: HMONITOR,
        _: HDC,
        rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        // EnumDisplayMonitors calls synchronously with the vector borrowed below.
        let list = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
        let RECT {
            left,
            top,
            right,
            bottom,
        } = unsafe { *rect };
        let mut dpi = 0;
        let mut vertical = 0;
        if unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi, &mut vertical) }.is_err()
            || dpi == 0
            || left >= right
            || top >= bottom
        {
            return BOOL(0);
        }
        list.push(Monitor {
            handle,
            bounds: Rect {
                left,
                top,
                right,
                bottom,
            },
            dpi,
        });
        BOOL(1)
    }
    let mut list = Vec::<Monitor>::new();
    let whole = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(visit),
            LPARAM(&mut list as *mut _ as isize),
        )
    };
    listed(whole, list)
}

/// `visit` ends the list at a display that it cannot use, and Windows then has no error to give.
fn listed(whole: BOOL, list: Vec<Monitor>) -> Result<Vec<Monitor>> {
    if !whole.as_bool() {
        return Err(Error::new(
            E_FAIL,
            "Windows could not list the displays. Retry capture",
        ));
    }
    if list.is_empty() {
        return Err(Error::new(E_FAIL, "Connect a display and retry capture"));
    }
    Ok(list)
}

fn desktop(request: &Request) -> Result<Snapshot> {
    // This worker exits after one request. Never change the UI thread's DPI context.
    if unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
        .0
        .is_null()
        || !GraphicsCaptureSession::IsSupported()?
    {
        return Err(Error::new(
            E_FAIL,
            "Per-monitor Windows Graphics Capture unavailable",
        ));
    }
    let monitors_before = monitors()?;
    let mut cursor = POINT::default();
    request.step(|| unsafe { GetPhysicalCursorPos(&mut cursor) })?;
    let pointer = (cursor.x, cursor.y);
    let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    let device = frame::device()?;
    let displays = freeze(
        &monitors_before,
        |monitor| {
            let item = unsafe { interop.CreateForMonitor(monitor.handle)? };
            frame::Pending::start(&device, item, monitor.bounds, request)
        },
        frame::Pending::read,
    )?;
    validate_layout(&monitors_before, &monitors()?, pointer)?;
    Ok(Snapshot { pointer, displays })
}

fn validate_layout(before: &[Monitor], after: &[Monitor], pointer: (i32, i32)) -> Result<()> {
    if before != after
        || !after
            .iter()
            .any(|m| m.bounds.pixel(pointer.0, pointer.1).is_some())
    {
        return Err(Error::new(E_FAIL, "Display layout changed. Retry capture"));
    }
    Ok(())
}

fn freeze<T>(
    monitors: &[Monitor],
    start: impl FnMut(&Monitor) -> Result<T>,
    mut read: impl FnMut(T) -> Result<Vec<u8>>,
) -> Result<Vec<Still>> {
    let pending = monitors.iter().map(start).collect::<Result<Vec<_>>>()?;
    monitors
        .iter()
        .zip(pending)
        .map(|(monitor, frame)| {
            Ok(Still {
                bounds: monitor.bounds,
                dpi: monitor.dpi,
                bgra: read(frame)?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
