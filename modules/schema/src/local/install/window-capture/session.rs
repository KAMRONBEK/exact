use super::{Stream as Sender, WindowCaptureState};
use std::{
    sync::{Arc, Condvar, Mutex, Weak},
    time::Instant,
};
use windows::{
    core::{factory, Error, Interface, Result as WinResult, PCWSTR},
    Foundation::{TimeSpan, TypedEventHandler},
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::HWND,
        Graphics::{Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*, Dxgi::IDXGIDevice},
        System::{
            LibraryLoader::{
                GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
                GET_MODULE_HANDLE_EX_FLAG_PIN,
            },
            WinRT::{
                Direct3D11::CreateDirect3D11DeviceFromDXGIDevice,
                Graphics::Capture::IGraphicsCaptureItemInterop, RoInitialize, RoUninitialize,
                RO_INIT_MULTITHREADED,
            },
        },
        UI::WindowsAndMessaging::IsWindow,
    },
};

#[cfg(feature = "audio")]
mod audio;
#[cfg(feature = "hevc")]
mod encoder;
mod frame;
mod picker;
mod queue;
mod source;

use frame::{FrameProbe, Slots, WindowFrameConsumer};
use queue::{Next, Queue};

type State = Sender<WindowCaptureState>;

#[derive(Default)]
pub struct Provider {
    current: Weak<Inbox>,
}

impl Provider {
    pub fn window_capture(&mut self, owner: Option<isize>, sender: State) -> Result<(), String> {
        if self.current.upgrade().is_some_and(|s| !s.stopped()) {
            return report(&sender, "ended", "busy", 0);
        }
        let Some(owner) = owner else {
            return report(&sender, "ended", "unsupported", 0);
        };
        let inbox = Arc::new(Inbox::default());
        self.current = Arc::downgrade(&inbox);
        let close = self.current.clone();
        sender.on_close(move || {
            if let Some(inbox) = close.upgrade() {
                inbox.stop("stopped");
            }
        });
        std::thread::Builder::new()
            .spawn(move || {
                let result = run(HWND(owner as _), &sender, &inbox);
                inbox.stop(result.err().unwrap_or("stopped"));
                let queue = inbox.queue.lock().unwrap();
                let (reason, skipped) = (queue.ended().unwrap(), queue.skipped);
                drop(queue);
                let _ = report(&sender, "ended", reason, skipped);
            })
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

fn report(sender: &State, state: &str, reason: &str, skipped: u64) -> Result<(), String> {
    sender
        .push(WindowCaptureState {
            state: state.into(),
            reason: reason.into(),
            skipped: skipped as f64,
        })
        .map_err(|e| e.to_string())
}

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}

fn apartment() -> WinResult<Apartment> {
    // SAFETY: each new worker drops its capture objects before its apartment.
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }?;
    Ok(Apartment)
}

fn run(owner: HWND, sender: &State, inbox: &Arc<Inbox>) -> Result<(), &'static str> {
    let _apartment = apartment().map_err(|_| "unsupported")?;
    if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
        return Err("unsupported");
    }
    let interop =
        factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>().map_err(|_| "unsupported")?;
    report(sender, "choosing", "", 0).map_err(|_| "stopped")?;
    let window = picker::choose(owner, sender)?;
    if inbox.stopped() {
        return Err("stopped");
    }
    // Bind the selection once. Never look up a replacement by title or process.
    let item: GraphicsCaptureItem =
        unsafe { interop.CreateForWindow(window.hwnd) }.map_err(|_| "invalid-selection")?;
    let size = item.Size().map_err(|_| "invalid-selection")?;
    if size.Width <= 0 || size.Height <= 0 {
        return Err("invalid-selection");
    }
    capture(window, item, size, inbox, sender).map_err(|_| "failed")
}

struct Picture(Direct3D11CaptureFrame);

impl Drop for Picture {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}

#[derive(Default)]
struct Inbox {
    queue: Mutex<Queue<Picture>>,
    ready: Condvar,
}

impl Inbox {
    fn stopped(&self) -> bool {
        self.queue.lock().unwrap().ended().is_some()
    }

    fn stop(&self, reason: &'static str) {
        self.queue.lock().unwrap().stop(reason);
        self.ready.notify_one();
    }

    fn arrive(&self, pool: &Direct3D11CaptureFramePool) -> WinResult<()> {
        let mut queue = self.queue.lock().unwrap();
        if queue.ended().is_some() {
            return Ok(());
        }
        let frame = match pool.TryGetNextFrame() {
            Ok(frame) => Picture(frame),
            // A queued notification can outlive its frame across Recreate.
            Err(error) if error.code().is_ok() => return Ok(()),
            Err(error) => return Err(error),
        };
        let size = frame.0.ContentSize()?;
        queue.offer(frame, (size.Width, size.Height), Instant::now());
        self.ready.notify_one();
        Ok(())
    }

    fn next(&self) -> (Next<Picture>, u64) {
        let mut queue = self.queue.lock().unwrap();
        loop {
            queue = match queue.next(Instant::now()) {
                Next::Wait(left) => self.ready.wait_timeout(queue, left).unwrap().0,
                next => return (next, queue.skipped),
            };
        }
    }
}

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
const BUFFERS: i32 = 3;

fn capture(
    window: picker::Selection,
    item: GraphicsCaptureItem,
    size: SizeInt32,
    inbox: &Arc<Inbox>,
    sender: &State,
) -> WinResult<()> {
    let (native, device) = device()?;
    let mut consumer = FrameProbe::default();
    // A lost device can stop notifications without closing the window.
    let handle = window.hwnd.0 as isize;
    let interruption = move || unsafe {
        source::interruption(
            IsWindow(Some(HWND(handle as _))).as_bool(),
            native.GetDeviceRemovedReason().is_ok(),
        )
    };
    inbox
        .queue
        .lock()
        .unwrap()
        .start((size.Width, size.Height), Instant::now());
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, FORMAT, BUFFERS, size)?;
    let session = pool.CreateCaptureSession(&item)?;
    // Windows can still be finishing an internal callback when RoUninitialize
    // unloads GraphicsCapture.dll. Keep its code mapped after the session closes.
    // SAFETY: FROM_ADDRESS takes an address in the module. The session owns
    // a live interface whose vtable belongs to the capture implementation.
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
            PCWSTR(std::ptr::from_ref(session.vtable()).cast()),
            &mut Default::default(),
        )?;
    }
    // A 16 ms minimum can miss a 60 Hz update on a 144 Hz display.
    // Older versions of Windows have no interval setting.
    let _ = session.SetMinUpdateInterval(TimeSpan { Duration: 10_000 });
    let closed = Arc::downgrade(inbox);
    let close_token = item.Closed(&TypedEventHandler::new(move |_, _| {
        if let Some(inbox) = closed.upgrade() {
            inbox.stop("window-closed");
        }
        Ok(())
    }))?;
    let pending = Arc::downgrade(inbox);
    let frame_error = interruption.clone();
    let frame_token = pool.FrameArrived(
        &TypedEventHandler::<Direct3D11CaptureFramePool, _>::new(move |pool, _| {
            if let Some(inbox) = pending.upgrade() {
                if pool.ok().and_then(|pool| inbox.arrive(pool)).is_err() {
                    inbox.stop(frame_error().unwrap_or("failed"));
                }
            }
            Ok(())
        }),
    )?;
    let result: Result<(), queue::Failure> = (|| {
        if inbox.stopped() {
            return Ok(());
        }
        session.StartCapture()?;
        #[cfg(feature = "audio")]
        let Ok(_audio) = audio::start(&window, inbox, audio::probe()) else {
            inbox.stop(audio::failure(window.hwnd));
            return Ok(());
        };
        let mut slots = Slots::default();
        let mut last = None;
        loop {
            let (next, skipped) = inbox.next();
            let phase = match &next {
                Next::Frame(_) => "running",
                Next::Pause => {
                    // Closed can be late or absent. Check the original handle
                    // even when the window was already paused.
                    if let Some(reason) = interruption() {
                        inbox.stop(reason);
                        break;
                    }
                    "paused"
                }
                Next::Resize((width, height)) => {
                    pool.Recreate(
                        &device,
                        FORMAT,
                        BUFFERS,
                        SizeInt32 {
                            Width: *width,
                            Height: *height,
                        },
                    )?;
                    continue;
                }
                Next::End => break,
                Next::Wait(_) => unreachable!(),
            };
            if last != Some((phase, skipped)) {
                if report(sender, phase, "", skipped).is_err() {
                    break;
                }
                last = Some((phase, skipped));
            }
            if let Next::Frame(frame) = next {
                if inbox.stopped() {
                    break;
                }
                slots.lend(&frame.0, &mut consumer)?;
            }
        }
        Ok(())
    })();
    queue::finish(
        result,
        interruption,
        |reason| inbox.stop(reason),
        || {
            let _ = pool.RemoveFrameArrived(frame_token);
            let _ = item.RemoveClosed(close_token);
            let _ = session.Close();
            let _ = pool.Close();
            consumer.finish()
        },
    )
}

fn device() -> WinResult<(ID3D11Device, IDirect3DDevice)> {
    let mut device = None;
    // SAFETY: Windows captures on its own thread while the consumer can
    // copy on ours. Serialize access to the shared immediate context.
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
        let device = device.ok_or_else(Error::empty)?;
        let threads: ID3D11Multithread = device.GetImmediateContext()?.cast()?;
        let _ = threads.SetMultithreadProtected(true);
        let dxgi: IDXGIDevice = device.cast()?;
        Ok((device, CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?))
    }
}
