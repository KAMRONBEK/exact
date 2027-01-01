//! `exact_game_mount::FrameHost<D>` implementation for Android standalone Vulkan
//! (LLP 1183.014 N4, N8, N9, N10; LLP 1183.026 A1, A2, A5).

use crate::pump::{FirstPicture, Pictured, Pictures};
use crate::save::{AtomicSaveWriter, SaveSeq};
use exact_android_shell::LaunchClock;
use exact_game_host::{Format, HostTime, Refusal, WallTime};
use exact_game_mount::{Closure, FrameExecutor, FrameHost, Output, Reading};
use exact_gpu_device::{Device, SubmissionId, SurfaceId};
use std::collections::VecDeque;

/// Mandatory Android surface format (`LLP 1183.014` N9, `LLP 1187.001` B1).
pub const ANDROID_FORMAT: Format = Format::Rgba8Unorm;

/// The two elapsed Android clocks (`LLP 1183.014` N8, `LLP 1187.001` B4/B5):
/// - `monotonic_ns()` -> `CLOCK_MONOTONIC` (excludes deep sleep; matches `AChoreographer`/`AMotionEvent`)
/// - `boottime_ns()` -> `CLOCK_BOOTTIME` (includes deep sleep for absence)
///
/// Wall time is never read here: the frame host adds the boottime to the
/// Activity's [`LaunchClock`], so a Unix clock step after launch moves the
/// frame's stamps no more than the Activity callbacks' stamps.
pub trait AndroidClocks {
    fn monotonic_ns(&self) -> u64;
    fn boottime_ns(&self) -> u64;
}

/// The platform's own clocks.
#[cfg(any(target_os = "android", target_os = "linux"))]
pub struct PlatformClocks;

#[cfg(any(target_os = "android", target_os = "linux"))]
impl AndroidClocks for PlatformClocks {
    fn monotonic_ns(&self) -> u64 {
        exact_android_shell::monotonic_ns()
    }

    fn boottime_ns(&self) -> u64 {
        exact_android_shell::boottime_ns()
    }
}

/// Pluggable Vulkan / test surface operations invoked strictly on the frame thread.
pub trait AndroidSurfaceOps<D: Device> {
    type Window: Send;
    fn attach(
        &mut self,
        d: &mut D,
        window: &Self::Window,
        pixels: [u32; 2],
    ) -> Result<SurfaceId, Refusal>;
    fn resize(&mut self, d: &mut D, pixels: [u32; 2]) -> Result<(), Refusal>;
    fn fits(&mut self, d: &mut D, pixels: [u32; 2]) -> bool;
    fn detach(&mut self, d: &mut D) -> Result<Closure, Refusal>;
    fn close_lost(&mut self, d: &mut D);
}

/// Where the frame thread's save envelopes go.
pub trait Envelopes {
    fn write_envelope(
        &mut self,
        seq: SaveSeq,
        bytes: &[u8],
        aside: Option<&Refusal>,
    ) -> Result<(), Refusal>;
}

impl Envelopes for AtomicSaveWriter {
    fn write_envelope(
        &mut self,
        seq: SaveSeq,
        bytes: &[u8],
        aside: Option<&Refusal>,
    ) -> Result<(), Refusal> {
        AtomicSaveWriter::write_envelope(self, seq, bytes, aside)
    }
}

/// An app's `Surface` has no save file (LLP 1009 D5).
impl Envelopes for () {
    fn write_envelope(&mut self, _: SaveSeq, _: &[u8], _: Option<&Refusal>) -> Result<(), Refusal> {
        Ok(())
    }
}

/// Frame-thread host adapter bridging `exact-game-mount` to Android's Vulkan
/// surface, dual clock domains, and atomic monotonic save writer.
pub struct AndroidFrameHost<
    D: Device,
    E: FrameExecutor<D>,
    S: AndroidSurfaceOps<D>,
    C: AndroidClocks,
    V = AtomicSaveWriter,
> {
    executor: E,
    surface: S,
    clocks: C,
    launch: LaunchClock,
    saves: V,
    mount_id: u64,
    next_seq: u64,
    outputs: VecDeque<Output>,
    dropped: u64,
    #[cfg(feature = "models")]
    models: exact_game_hosted::ModelPictures,
    first: FirstPicture,
    _device: std::marker::PhantomData<D>,
}

/// The outputs a frame host keeps for its reader, newest last. The mount emits
/// one a picture; past this count the oldest is dropped and counted, so a host
/// whose reader is late holds no more on its thousandth frame than its first.
pub const OUTPUTS: usize = 32;

impl<D: Device, E: FrameExecutor<D>, S: AndroidSurfaceOps<D>, C: AndroidClocks>
    AndroidFrameHost<D, E, S, C>
{
    /// `launch` is the Activity's own clock, `Boot::clock` on Android.
    pub fn new(
        executor: E,
        surface: S,
        clocks: C,
        launch: LaunchClock,
        saves: AtomicSaveWriter,
        mount_id: u64,
    ) -> Self {
        let next_seq = saves.last_written().seq.saturating_add(1);
        Self::with(executor, surface, clocks, launch, saves, mount_id, next_seq)
    }

    pub fn saves(&self) -> &AtomicSaveWriter {
        &self.saves
    }
}

impl<D: Device, E: FrameExecutor<D>, S: AndroidSurfaceOps<D>, C: AndroidClocks>
    AndroidFrameHost<D, E, S, C, ()>
{
    /// A host for a mount that keeps nothing.
    pub fn unsaved(executor: E, surface: S, clocks: C, launch: LaunchClock) -> Self {
        Self::with(executor, surface, clocks, launch, (), 0, 0)
    }
}

impl<D: Device, E: FrameExecutor<D>, S: AndroidSurfaceOps<D>, C: AndroidClocks, V>
    AndroidFrameHost<D, E, S, C, V>
{
    fn with(
        executor: E,
        surface: S,
        clocks: C,
        launch: LaunchClock,
        saves: V,
        mount_id: u64,
        next_seq: u64,
    ) -> Self {
        Self {
            executor,
            surface,
            clocks,
            launch,
            saves,
            mount_id,
            next_seq,
            outputs: VecDeque::with_capacity(OUTPUTS),
            dropped: 0,
            #[cfg(feature = "models")]
            models: Default::default(),
            first: None,
            _device: std::marker::PhantomData,
        }
    }

    /// Pass these receipts to the world when reserving its model places.
    #[cfg(feature = "models")]
    pub fn model_pictures(&self) -> exact_game_hosted::ModelPictures {
        self.models.clone()
    }

    /// Takes the kept outputs, oldest first.
    pub fn take_outputs(&mut self) -> Vec<Output> {
        self.outputs.drain(..).collect()
    }

    /// The kept outputs, oldest first, for a reader that holds the mount.
    pub fn outputs(&self) -> impl Iterator<Item = &Output> {
        self.outputs.iter()
    }

    /// Outputs dropped, oldest first, because no reader took them in time.
    pub fn dropped_outputs(&self) -> u64 {
        self.dropped
    }
}

impl<D: Device, E: FrameExecutor<D>, S: AndroidSurfaceOps<D>, C: AndroidClocks, V: Envelopes>
    FrameHost<D> for AndroidFrameHost<D, E, S, C, V>
{
    type Executor = E;
    type Window = S::Window;

    fn executor(&mut self) -> &mut Self::Executor {
        &mut self.executor
    }

    fn format(&self) -> Format {
        ANDROID_FORMAT
    }

    fn monotonic(&self) -> HostTime {
        HostTime(self.clocks.monotonic_ns())
    }

    fn wall(&self) -> WallTime {
        WallTime(self.launch.wall_at(self.clocks.boottime_ns()))
    }

    fn attach(
        &mut self,
        d: &mut D,
        window: &Self::Window,
        pixels: [u32; 2],
    ) -> Result<SurfaceId, Refusal> {
        self.surface.attach(d, window, pixels)
    }

    fn resize(&mut self, d: &mut D, pixels: [u32; 2]) -> Result<(), Refusal> {
        self.surface.resize(d, pixels)
    }

    fn fits(&mut self, d: &mut D, pixels: [u32; 2]) -> bool {
        self.surface.fits(d, pixels)
    }

    fn detach(&mut self, d: &mut D) -> Result<Closure, Refusal> {
        self.surface.detach(d)
    }

    fn close_lost(&mut self, device: &mut D) {
        self.surface.close_lost(device);
    }

    fn envelope(&mut self, bytes: &[u8], aside: Option<&Refusal>) -> Result<(), Refusal> {
        let seq = SaveSeq {
            mount_id: self.mount_id,
            seq: self.next_seq,
        };
        self.next_seq += 1;
        self.saves.write_envelope(seq, bytes, aside)
    }

    fn output(&mut self, value: Output) {
        if let Output::Reading(reading @ Reading::Picture { .. }) = &value {
            #[cfg(feature = "models")]
            if let Reading::Picture {
                update, outcome, ..
            } = reading
            {
                self.models.receipt(update.clock.began, outcome);
            }
            Pictured::latch(&mut self.first, reading);
        }
        if self.outputs.len() == OUTPUTS {
            self.outputs.pop_front();
            self.dropped += 1;
        }
        self.outputs.push_back(value);
    }
}

impl<D: Device, E: FrameExecutor<D>, S: AndroidSurfaceOps<D>, C: AndroidClocks, V> Pictures
    for AndroidFrameHost<D, E, S, C, V>
{
    /// Latched as each reading is output, so a reader that comes late, or
    /// after the kept outputs dropped it, still reads the first.
    fn first_picture(&self, unsettled: Option<SubmissionId>) -> Option<Pictured> {
        Pictured::settled(self.first, unsettled)
    }
}
