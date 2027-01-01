//! Draws an app's own `Surface` into pixels, for a library that a Linux or Windows window loads
//! (LLP 1009, LLP 1231.000 D11).
#![deny(unsafe_code)]
#![cfg(any(target_os = "linux", windows))]

#[allow(unsafe_code)]
pub mod ffi;
#[cfg(target_os = "linux")]
mod text;
#[cfg(windows)]
#[allow(unsafe_code)]
#[path = "windows.rs"]
mod text;

use exact_game_host::{
    Event, Format, Frame, FrameClock, HostTime, Input, Made, Next, Refusal, ViewFacts, WallTime,
    World,
};
use exact_game_surface::HostEvent;
use exact_gpu_device::{
    Capabilities, Command, Device, NoticeWake, ReadbackId, ReplyBody, SubmissionId,
};
use exact_gpu_surface::{self as surface, Edit, Link, Phase, Pointer, Surface, Typed};
use exact_gpu_vulkan::{NoAdapter, VulkanAdapter, VulkanDevice};
use ffi::Row;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A press, a key or an edit, which keeps its place among the messages. The other steps pass by
/// the link.
pub enum DeviceEvent {
    Pointer(Pointer),
    Key(Typed),
    Edit(Edit),
}
impl HostEvent for DeviceEvent {
    fn input(&self) -> Option<surface::Input<'_>> {
        Some(match self {
            Self::Pointer(pointer) => surface::Input::Pointer(*pointer),
            Self::Key(key) => key.input(),
            Self::Edit(edit) => surface::Input::Edit(edit),
        })
    }
}

type Mounted = Result<Made<DeviceEvent>, Refusal>;
type Make = fn(&'static str, &'static [u8], NoticeWake, Link) -> Mounted;

pub fn make<S: Surface + 'static>(
    name: &'static str,
    shaders: &'static [u8],
    wake: NoticeWake,
    link: Link,
) -> Mounted {
    exact_game_surface::make::<S, _>(name, Some(shaders), wake, link, text::glyphs)
}

/// Writes the entry of the app's library, which opens the surfaces that the build found.
#[macro_export]
macro_rules! surface_table {
    ($($name:literal => $drawer:path => $shaders:expr),* $(,)?) => {
        /// # Safety
        /// As [`exact_linux_surface::ffi::open`].
        #[cfg_attr(windows, export_name = "exact_windows_surface_open_v2")]
        #[cfg_attr(not(windows), no_mangle)]
        pub unsafe extern "C" fn exact_linux_surface_open_v1(
            name: *const u8,
            len: usize,
            host: $crate::ffi::Host,
        ) -> *mut $crate::ffi::Session {
            // SAFETY: The build baked the shaders that it names here.
            const ROWS: &[$crate::ffi::Row] =
                &[$(unsafe { $crate::ffi::Row::new($name, $crate::make::<$drawer>, $shaders) }),*];
            // SAFETY: The caller's guarantees are passed on unchanged.
            unsafe { $crate::ffi::open(ROWS, name, len, host) }
        }
    };
}

/// When the host asks for the next frame if nothing else happens first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Again {
    Rest,
    /// On the display's next update.
    Frame,
    /// At this time on the clock that the host passed.
    At(u64),
}

/// What a canvas does now and on which adapter. It names a failure without the error's text,
/// which can hold paths and words of the app.
#[derive(Clone, Default)]
pub(crate) struct Report {
    pub adapter: String,
    pub step: &'static str,
    pub reason: &'static str,
}
impl Report {
    fn at(&mut self, step: &'static str, reason: &'static str) {
        (self.step, self.reason) = (step, reason);
    }
}

pub struct Canvas {
    pub(crate) report: Report,
    world: Box<dyn World<DeviceEvent>>,
    gpu: VulkanDevice,
    /// Holds the messages and the description for the app.
    pub link: Link,
    serial: u64,
    /// The last frame submitted, whose storage the next is written in.
    frame: Frame,
    view: ([u32; 2], f32),
    record: Option<String>,
    pixels: Vec<u8>,
    /// The pictures copied out of the GPU so far.
    pub copies: u64,
}

fn why(refusal: Refusal) -> String {
    refusal.0
}

impl Canvas {
    /// `signal` tells the host, from any thread, to call [`Self::frame`] and [`Self::take`].
    pub fn open(
        rows: &'static [Row],
        name: &str,
        signal: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        let link = Link::new(signal.clone());
        Self::open_link(rows, name, link, signal, &mut Report::default())
    }

    fn open_link(
        rows: &'static [Row],
        name: &str,
        link: Link,
        signal: Arc<dyn Fn() + Send + Sync>,
        report: &mut Report,
    ) -> Result<Self, String> {
        report.at("module", "no-drawer");
        let row = rows.iter().find(|row| row.name() == name).ok_or_else(|| {
            format!("surface {name:?} has no drawer. Name its Rust type under \"surfaces\" in app.json.")
        })?;
        report.reason = "refused";
        let wake = NoticeWake::with_signal(move || signal());
        let made = row.make(wake, link.clone()).map_err(why)?;
        let (Made::Ready { mut world, .. }
        | Made::SetAside {
            fresh: mut world, ..
        }) = made;
        let adapter = VulkanAdapter::select(Capabilities::default(), None).inspect_err(|_| {
            let reason = match VulkanAdapter::absence() {
                NoAdapter::Loader => "no-loader",
                NoAdapter::Driver => "no-driver",
                NoAdapter::Unsuitable(names) => {
                    report.adapter = names.join(", ");
                    "unsuitable"
                }
            };
            report.at("adapter", reason);
        })?;
        report.adapter = adapter.name();
        report.at("device", "not-opened");
        let mut gpu = adapter.open()?;
        gpu.prefer_readback();
        report.reason = "shaders";
        world
            .shaders(Format::Rgba8Unorm, gpu.generation(), &mut |bytes| {
                row.register(&mut gpu, bytes)
            })
            .map_err(why)?;
        report.at("first-frame", "refused");
        Ok(Self {
            report: report.clone(),
            world,
            gpu,
            link,
            serial: 0,
            frame: Frame::default(),
            view: ([0; 2], 0.0),
            record: None,
            pixels: Vec::new(),
            copies: 0,
        })
    }

    /// Passes the arguments that the `canvas` has now.
    pub fn args(&mut self, args: &[u8]) {
        self.link.set_args(args);
    }

    pub fn post(&mut self, at: u64, text: &str) -> Result<(), String> {
        let at = HostTime(at);
        self.world.admit(Input::Post { at, text }).map_err(why)
    }

    /// Passes a press or a key at once, and joins the other steps until the next frame.
    pub fn input(&mut self, at: u64, input: surface::Input<'_>) -> Result<(), String> {
        let event = match input {
            surface::Input::Pointer(p) if !matches!(p.phase, Phase::Hover | Phase::Leave) => {
                DeviceEvent::Pointer(p)
            }
            surface::Input::Key(key) => DeviceEvent::Key(key.into()),
            surface::Input::Edit(edit) => DeviceEvent::Edit(edit.clone()),
            surface::Input::Focus(focused) => {
                let at = HostTime(at);
                return self.world.admit(Input::Focus { at, focused }).map_err(why);
            }
            step => {
                self.link.step(step);
                return Ok(());
            }
        };
        let at = HostTime(at);
        self.world.admit(Input::Device { at, event }).map_err(why)
    }

    pub fn show(&mut self, shown: bool) -> Result<(), String> {
        let event = if shown { Event::Show } else { Event::Hide };
        // A surface has no save file, so nothing reads the wall clock.
        self.world.state(event, WallTime(0)).map_err(why)
    }

    /// Draws if anything asks for it. Without a new picture no pixel leaves the GPU.
    pub fn frame(
        &mut self,
        size: [u32; 2],
        scale: f32,
        began: u64,
        period: u64,
    ) -> Result<(Option<&[u8]>, Again), String> {
        if self.view != (size, scale) {
            let points = size.map(|side| side as f32 / scale);
            let safe = [0.0; 4];
            let facts = ViewFacts {
                points,
                scale,
                safe,
            };
            if self.world.view(facts).map_err(why)? != size {
                self.report.reason = "no-room";
                return Err("The window has no room for this canvas.".into());
            }
            self.view = (size, scale);
        }
        let mut frame = std::mem::take(&mut self.frame);
        frame.commands.clear();
        frame.bytes.clear();
        let clock = FrameClock {
            began: HostTime(began),
            target: HostTime(began.saturating_add(period)),
            period,
        };
        let answer = self.world.frame(clock, &mut frame);
        let answer = answer.map_err(|failed| why(failed.why))?;
        // The host has read the picture before this one.
        const READ: ReadbackId = ReadbackId::MAX;
        if let Some(texture) = answer.picture {
            self.gpu
                .return_readback(READ, std::mem::take(&mut self.pixels));
            let into = READ;
            frame.commands.push(Command::ReadTexture { texture, into });
        }
        if !frame.commands.is_empty() {
            let read = answer.picture.map(|_| READ);
            if let Some(pixels) = self.submit(&frame, read)? {
                self.pixels = pixels;
                self.copies += 1;
                self.report.step = "later-frame";
            }
        }
        self.frame = frame;
        let mut record = String::new();
        let told = self.world.record(&mut record).map_err(why)?;
        if told.sequence.is_some() {
            self.record = Some(record);
        }
        // An app edited since the build can pass other arguments. The surface keeps its own.
        for unfit in told.refused {
            eprintln!("exact: {}", why(unfit));
        }
        let again = match answer.next {
            Next::Rest => Again::Rest,
            Next::Sleep(at) => Again::At(at.0),
            Next::Frame => Again::Frame,
        };
        Ok((answer.picture.map(|_| self.pixels.as_slice()), again))
    }

    /// The newest record, if nobody took it.
    pub fn take_record(&mut self) -> Option<String> {
        self.record.take()
    }

    fn submit(
        &mut self,
        frame: &Frame,
        read: Option<ReadbackId>,
    ) -> Result<Option<Vec<u8>>, String> {
        // A cold driver can compile the pipelines during the first submission.
        let seconds = if self.serial == 0 { 30 } else { 5 };
        let deadline = Instant::now() + Duration::from_secs(seconds);
        self.serial += 1;
        let id = SubmissionId(self.serial);
        self.gpu.submit(id, frame);
        let mut committed = false;
        let mut pixels = None;
        while !committed || pixels.is_some() != read.is_some() {
            let replies = self.gpu.poll();
            self.world.replies(&replies);
            let idle = replies.is_empty();
            for reply in replies.into_iter().filter(|reply| reply.submission == id) {
                match reply.body {
                    ReplyBody::Committed => committed = true,
                    ReplyBody::Readback { id, bytes, .. } if Some(id) == read => {
                        pixels = Some(bytes);
                    }
                    ReplyBody::Refused(why) => {
                        self.report.reason = "gpu-refused";
                        return Err(format!("command {}: {}", why.command_index, why.reason));
                    }
                    ReplyBody::Fault { reason, .. } => {
                        self.report.reason = "gpu-fault";
                        return Err(reason);
                    }
                    _ => {}
                }
            }
            if Instant::now() >= deadline {
                self.report.reason = "gpu-timeout";
                return Err("The GPU did not finish a frame in time.".into());
            }
            if idle {
                std::thread::sleep(Duration::from_micros(100));
            }
        }
        Ok(pixels)
    }
}
