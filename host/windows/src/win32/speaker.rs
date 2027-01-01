//! The default loudspeaker of Windows, shared with every other app (LLP 1096 D13). See
//! [Rendering a stream](https://learn.microsoft.com/windows/win32/coreaudio/rendering-a-stream).
use crate::sound::{Output, Room, CHANNELS, RATE};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Instant,
};
use windows::{
    core::{implement, Error, Result, PCWSTR},
    Win32::{
        Foundation::{CloseHandle, HANDLE, PROPERTYKEY},
        Media::{Audio::*, Multimedia::WAVE_FORMAT_IEEE_FLOAT},
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
            },
            Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
            Threading::{CreateEventW, WaitForSingleObject},
        },
    },
};

/// How much sound the loudspeaker holds, in units of 100 ns. A person hears more as a delay after
/// a press.
const BUFFER: i64 = 400_000;
/// How long to wait for room, in milliseconds. The loudspeaker asks about every 10 ms.
const WAIT: u32 = 100;
const FRAME: usize = CHANNELS * size_of::<f32>();

/// Opens the default loudspeaker, for a session whose clock read zero at `origin`.
pub(crate) fn open(origin: Instant) -> std::result::Result<Box<dyn Output>, String> {
    let speaker = Speaker::open(origin).map_err(|e| e.message())?;
    Ok(Box::new(speaker))
}

struct Apartment;

impl Apartment {
    fn enter() -> Result<Self> {
        // SAFETY: each output stays on the thread that opened it, which leaves with the value.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

struct Event(HANDLE);

impl Drop for Event {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Learns that the person, or an unplugged device, chose another default.
#[implement(IMMNotificationClient)]
struct Watch(Arc<AtomicBool>);

impl IMMNotificationClient_Impl for Watch_Impl {
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eConsole {
            self.0.store(true, Ordering::Relaxed);
        }
        Ok(())
    }
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

/// A registration of [`Watch`].
struct Watching(IMMDeviceEnumerator, IMMNotificationClient);

impl Drop for Watching {
    fn drop(&mut self) {
        let _ = unsafe { self.0.UnregisterEndpointNotificationCallback(&self.1) };
    }
}

/// The fields drop in this order, and the apartment outlives every COM object.
struct Speaker {
    client: IAudioClient,
    render: IAudioRenderClient,
    clock: IAudioClock,
    _watching: Watching,
    asks: Event,
    _apartment: Apartment,
    changed: Arc<AtomicBool>,
    origin: Instant,
    /// From the performance counter to the session's clock, in milliseconds.
    shift: f64,
    /// Units of the clock's position in a second.
    units: f64,
    capacity: u32,
    /// The frames given so far, and those that the clock counted while it had none to play.
    written: f64,
}

impl Drop for Speaker {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}

impl Speaker {
    fn open(origin: Instant) -> Result<Self> {
        let apartment = Apartment::enter()?;
        // SAFETY: every pointer outlives its call, and the event outlives the client.
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let changed = Arc::new(AtomicBool::new(false));
            let watch: IMMNotificationClient = Watch(changed.clone()).into();
            // Before the default is read, so that no change is missed.
            devices.RegisterEndpointNotificationCallback(&watch)?;
            let watching = Watching(devices, watch);
            let device = watching.0.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
                nChannels: CHANNELS as u16,
                nSamplesPerSec: RATE,
                nAvgBytesPerSec: RATE * FRAME as u32,
                nBlockAlign: FRAME as u16,
                wBitsPerSample: 32,
                cbSize: 0,
            };
            // Windows converts to what the device takes.
            let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, BUFFER, 0, &format, None)?;
            let asks = Event(CreateEventW(None, false, false, PCWSTR::null())?);
            client.SetEventHandle(asks.0)?;
            let render: IAudioRenderClient = client.GetService()?;
            let clock: IAudioClock = client.GetService()?;
            let capacity = client.GetBufferSize()?;
            // The stream starts on silence, as the documentation asks for.
            render.GetBuffer(capacity)?;
            render.ReleaseBuffer(capacity, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
            client.Start()?;
            let (mut ticks, mut rate) = (0, 0);
            QueryPerformanceFrequency(&mut rate)?;
            QueryPerformanceCounter(&mut ticks)?;
            let now = origin.elapsed().as_secs_f64() * 1e3;
            Ok(Self {
                shift: now - ticks as f64 * 1e3 / rate as f64,
                units: clock.GetFrequency()? as f64,
                written: f64::from(capacity),
                client,
                render,
                clock,
                _watching: watching,
                asks,
                _apartment: apartment,
                changed,
                origin,
                capacity,
            })
        }
    }

    fn ready(&mut self) -> Result<Room> {
        let (mut position, mut at) = (0, 0);
        // SAFETY: the client and the event are open, and both pointers outlive the call.
        let padding = unsafe {
            WaitForSingleObject(self.asks.0, WAIT);
            self.clock.GetPosition(&mut position, Some(&mut at))?;
            self.client.GetCurrentPadding()?
        };
        let played = position as f64 / self.units * f64::from(RATE);
        // After it ran dry, the next frame plays at once.
        self.written = self.written.max(played);
        let left = (self.written - played) * 1e3 / f64::from(RATE);
        // `at` counts in units of 100 ns.
        let heard = at as f64 / 1e4 + self.shift + left;
        Ok(Room {
            frames: (self.capacity - padding) as usize,
            now: self.origin.elapsed().as_secs_f64() * 1e3,
            heard: (position > 0).then_some(heard),
        })
    }

    fn fill(&mut self, samples: &[f32]) -> Result<()> {
        let frames = samples.len() / CHANNELS;
        // SAFETY: the buffer holds `frames` frames of this format until its release.
        unsafe {
            let room = self.render.GetBuffer(frames as u32)?;
            std::ptr::copy_nonoverlapping(samples.as_ptr().cast(), room, frames * FRAME);
            self.render.ReleaseBuffer(frames as u32, 0)?;
        }
        self.written += frames as f64;
        Ok(())
    }
}

impl Output for Speaker {
    fn room(&mut self) -> std::result::Result<Room, String> {
        if self.changed.load(Ordering::Relaxed) {
            return Err("the default output changed".into());
        }
        self.ready().map_err(|e: Error| e.message())
    }

    fn write(&mut self, samples: &[f32]) -> std::result::Result<(), String> {
        self.fill(samples).map_err(|e| e.message())
    }
}
