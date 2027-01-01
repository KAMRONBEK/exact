//! Metal executor for baked device frames (LLP 1187).
#![cfg(target_vendor = "apple")]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
macro_rules! is_seeded {
    ($device:expr, $seed:ident) => {{
        #[cfg(all(test, any(target_os = "macos", target_env = "sim"), debug_assertions))]
        {
            $device.seed == crate::tests::Seed::$seed
        }
        #[cfg(not(all(test, any(target_os = "macos", target_env = "sim"), debug_assertions)))]
        {
            false
        }
    }};
}
mod archive;
mod atlas;
mod clear;
mod compute;
mod direct;
mod feedback;
mod ffi;
pub use ffi::{LayerMemory, raise_frame_thread};
mod frame_executor;
pub use frame_executor::{MetalFrameBinding, MetalFrameExecutor};
mod host;
pub use host::HostLayer;
mod indirect;
pub use indirect::CountedDrawPath;
mod pipeline_cache;
mod planner;
mod prepared;
mod shared;
pub use shared::{SharedFrame, SharedTarget};
mod submission;
pub use submission::MetalSubmission;
mod mesh;
mod tile;
pub use mesh::{MeshBuffer, MeshProgram};
pub use tile::{TileBuffer, TileProgram, TileSource};
#[cfg(debug_assertions)]
mod memory;
#[cfg(all(test, any(target_os = "macos", target_env = "sim"), debug_assertions))]
mod oldest_tests;
mod pacing;
#[cfg(all(test, any(target_os = "macos", target_env = "sim"), debug_assertions))]
mod pacing_fault_tests;
#[cfg(all(test, any(target_os = "macos", target_env = "sim"), debug_assertions))]
mod pacing_tests;
#[cfg(all(test, any(target_os = "macos", target_env = "sim")))]
#[path = "../tests/support/poll_fault.rs"]
mod poll_fault;
mod rate;
mod render;
mod resources;
mod surface;
#[cfg(all(test, any(target_os = "macos", target_env = "sim"), debug_assertions))]
mod tests;
mod timestamps;
mod transfer;
mod validate;
mod window;
#[cfg(all(test, any(target_os = "macos", target_env = "sim"), debug_assertions))]
mod window_change_tests;
#[cfg(all(test, any(target_os = "macos", target_env = "sim"), debug_assertions))]
mod window_tests;
use exact_gpu_device::*;
use exact_gpu_manifest::*;
#[cfg(debug_assertions)]
pub use memory::MetalMemory;
use objc2::{
    rc::{Retained, autoreleasepool},
    runtime::ProtocolObject,
};
use objc2_metal::*;
#[cfg(debug_assertions)]
pub use pacing::PacingProbe;
pub use pacing::{DisplayUpdate, Pacing, Presented};
use resources::*;
use std::{
    collections::{BTreeMap, VecDeque},
    panic::AssertUnwindSafe,
};
#[cfg(exact_world_snapshot)]
pub use surface::{CapturedFrame, SnapshotSink};
pub use surface::{MetalSurface, MetalSurfaceConfig};
use transfer::Transfers;
pub use window::{Session, ShownAs, UNSEEN_CAUSES, WINDOW_FORMAT, WindowLayer};

type Obj<T> = Retained<ProtocolObject<T>>;
type Encoder = ProtocolObject<dyn MTLRenderCommandEncoder>;
/// Each registered entry with one library for each of its stages, in the stages' order.
struct StageLibraries {
    compute: BTreeMap<usize, compute::Pipeline>,
    raw: Vec<Obj<dyn MTLLibrary>>,
    constants: PipelineConstants,
}
type Libraries = BTreeMap<(ShaderKey, [u8; 32]), (BakedMetalVariant, StageLibraries)>;
const SOURCE_SHADER_REFUSAL: &str =
    "WGSL shader refused on native executor; fix: run exact-gpu-bake";

macro_rules! counters {
    ($($field:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct MetalCounters {
            $(#[cfg(debug_assertions)] pub $field: u64,)+
        }
        impl MetalCounters {
            #[cfg(debug_assertions)]
            fn since(self, before: Self) -> Self {
                Self { $($field: self.$field - before.$field,)+ }
            }
            $(fn $field(&mut self, _increment:u64) {
                #[cfg(debug_assertions)]
                { self.$field += _increment; }
            })+
        }
    };
}
counters!(
    command_buffers_created,
    command_buffers_committed,
    encoders_opened,
    draws,
    tile_dispatches,
    sparse_discard_tiles,
    bind_group_lookups,
    pipeline_sets,
    resource_binds,
    size_uploads,
    allocations,
    staging_allocations,
    upload_bytes_logical,
    pipelines_created,
    libraries_loaded,
    presents,
    presents_skipped,
    present_scan_commands,
    events_signaled,
    objects_retired,
);
/// Counts from the last submit. Retirement during a later poll stays in the device totals.
#[cfg(debug_assertions)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MetalFrameRecord {
    pub calls: MetalCounters,
    pub encoders_before_first_drawable: Option<u64>,
}
type CheckedFrame = (
    ResourceChanges,
    BTreeMap<u32, validate::BindingSizes>,
    BTreeMap<u32, validate::BindingSizes>,
    FrameScan,
);

#[derive(Clone, Debug, Default)]
struct FrameScan {
    has_create: bool,
    has_gpu_work: bool,
    has_pipeline: bool,
    has_destroy: bool,
    last_present: Option<usize>,
    passes: [u32; 8],
    pass_count: usize,
    extra_passes: Vec<u32>,
}

impl FrameScan {
    #[inline]
    fn push_pass(&mut self, pass: u32) {
        if self.pass_count < self.passes.len() {
            self.passes[self.pass_count] = pass;
            self.pass_count += 1;
        } else {
            self.extra_passes.push(pass);
        }
    }
}

const IN_FLIGHT_LIMIT: usize = 3;

struct InFlight {
    atlas: bool,
    serial: u64,
    submission: SubmissionId,
    cmd: Obj<dyn MTLCommandBuffer>,
    transfers: Transfers,
}
pub struct MetalDevice {
    raw: Obj<dyn MTLDevice>,
    adapter: AdapterIdentity,
    queue: Obj<dyn MTLCommandQueue>,
    async_compute: Option<planner::Selection>,
    rate_maps: BTreeMap<u32, rate::RateMap>,
    tile_programs: BTreeMap<Option<ShaderKey>, &'static [TileProgram]>,
    mesh_programs: mesh::Programs,
    completion: Option<fn(SubmissionId, u64)>,
    auxiliary_queue: Option<Obj<dyn MTLCommandQueue>>,
    event: Obj<dyn MTLSharedEvent>,
    zeros: Obj<dyn MTLBuffer>,
    /// What a pipeline without depth sets: compare always, no writes. An
    /// encoder takes no nil state (Metal's API validation refuses it).
    no_depth: Obj<dyn MTLDepthStencilState>,
    replay_state: ReplayState,
    table: ResourceTable,
    resources: Map,
    /// Memory for textures that a frame is yet to create, by their handles.
    layer_memory: BTreeMap<u32, LayerMemory>,
    shaders: Libraries,
    pipeline_cache: pipeline_cache::PipelineCache,
    archive: Option<archive::Archive>,
    /// What converts a presented RGBA8 picture into a BGRA8 window layer, made
    /// when a window is attached.
    conversion: Option<Retained<objc2_metal_performance_shaders::MPSImageConversion>>,
    scaler: Option<Retained<objc2_metal_performance_shaders::MPSImageBilinearScale>>,
    /// The submission being encoded, which a presented handler records.
    submitting: SubmissionId,
    measure_elapsed: bool,
    measurements: VecDeque<MetalSubmission>,
    feedback: feedback::Feedback,
    serial: u64,
    flight: VecDeque<InFlight>,
    // Drop all command buffers before posting the retains of detached layers to main.
    detached_layers: VecDeque<(u64, ffi::Layer)>,
    retired: VecDeque<(u64, Object)>,
    belt: transfer::Belt,
    transfers_pool: Vec<Transfers>,
    indirect: indirect::IndirectClamp,
    timestamps: Option<timestamps::Timestamps>,
    lost: bool,
    failed_encoding: Option<ffi::FailedEncoding>,
    // Drop command buffers and encoders before posting the surfaces' layer retains to main.
    layers: BTreeMap<SurfaceId, MetalSurface>,
    replies: Vec<Reply>,
    /// The host time by which the frame thread next polls work that announces
    /// nothing. An executor's first reading while work is pending makes it and
    /// a poll clears it, so a client that never reads it reads no clock for it.
    next_poll: std::cell::Cell<Option<u64>>,
    count: MetalCounters,
    /// Texture subresources `(texture_handle_index, mip_level)` whose contents a
    /// discarding store left undefined; each is zeroed before anything reads it,
    /// matching Vulkan `hazards.rs` and the reference executor.
    discarded: Vec<(u32, u32)>,
    discarded_scratch: Vec<(u32, u32)>,
    max_buffer: u64,
    max_dimension: u32,
    max_threads_per_threadgroup: [u32; 3],
    max_total_threads: u64,
    #[cfg(debug_assertions)]
    frame_record: MetalFrameRecord,
    #[cfg(debug_assertions)]
    hold: Option<u64>,
    #[cfg(debug_assertions)]
    fail_allocation: Option<usize>,
    /// A check's command buffer that is read as failed when it is reaped.
    #[cfg(debug_assertions)]
    fail_commit: bool,
    /// A check's command buffer that is read as background `NotPermitted` when reaped (M4).
    #[cfg(debug_assertions)]
    fail_background_commit: bool,
    #[cfg(debug_assertions)]
    staged_probe: Option<objc2::rc::Weak<ProtocolObject<dyn MTLBuffer>>>,
    #[cfg(debug_assertions)]
    seed_bypass_indirect_clamp: bool,
    #[cfg(all(test, any(target_os = "macos", target_env = "sim"), debug_assertions))]
    seed: tests::Seed,
    #[cfg(all(test, any(target_os = "macos", target_env = "sim"), debug_assertions))]
    pacing_seed: pacing_tests::PacingSeed,
    // Encoding and release belong to the session's GPU thread.
    thread: std::rc::Rc<host::DeviceThread>,
}
impl MetalDevice {
    pub fn supported_capabilities() -> Result<Capabilities, String> {
        ffi::native("probe capabilities", || {
            Ok(probe_capabilities(&*open_metal_device(None)?))
        })?
    }
    pub fn new(requested: Capabilities) -> Result<Self, String> {
        Self::make(requested, host::DeviceThread::claim(false)?, None)
    }
    fn make(
        requested: Capabilities,
        thread: std::rc::Rc<host::DeviceThread>,
        device: Option<Obj<dyn MTLDevice>>,
    ) -> Result<Self, String> {
        ffi::native("create device", || {
            // Every symbol the executor calls is in these releases but
            // CAMetalDisplayLink, which pacing checks for itself.
            let raw = open_metal_device(device)?;
            let base =
                raw.supportsFamily(MTLGPUFamily::Apple3) || raw.supportsFamily(MTLGPUFamily::Mac2);
            let supported = probe_capabilities(&raw);
            if !supported.contains(requested) {
                return Err(format!(
                    "unavailable Metal capabilities {:#x}; fix: lower requirements",
                    requested.0 & !supported.0
                ));
            }
            let timestamps = requested
                .contains(Capabilities::TIMESTAMP_QUERIES)
                .then(|| timestamps::Timestamps::new(&raw))
                .transpose()?;
            let queue = raw
                .newCommandQueue()
                .ok_or("Metal command queue unavailable")?;
            let event = raw
                .newSharedEvent()
                .ok_or("Metal shared event unavailable")?;
            let zeros = transfer::shared(&raw, 256 << 10)?;
            ffi::zero(&zeros)?;
            let no_depth = raw
                .newDepthStencilStateWithDescriptor(&*ffi::depth_descriptor()?)
                .ok_or("Metal depth state allocation failed")?;
            let max_buffer = raw.maxBufferLength() as u64;
            let max_dimension = if base { 16384 } else { 8192 };
            let max_threads_per_threadgroup = ffi::max_threads_per_threadgroup(&raw);
            let max_total_threads = u64::from(max_threads_per_threadgroup[0]);
            let adapter = identity(&raw);
            let table = ResourceTable::new(1, requested).with_adapter(adapter.clone());
            Ok(Self {
                auxiliary_queue: None,
                async_compute: None,
                rate_maps: BTreeMap::new(),
                tile_programs: BTreeMap::new(),
                mesh_programs: mesh::Programs::default(),
                completion: None,
                raw,
                adapter,
                queue,
                event,
                zeros,
                no_depth,
                replay_state: ReplayState::default(),
                table,
                max_buffer,
                max_dimension,
                max_threads_per_threadgroup,
                max_total_threads,
                resources: Map::default(),
                layer_memory: BTreeMap::new(),
                shaders: Libraries::new(),
                pipeline_cache: Default::default(),
                archive: None,
                layers: BTreeMap::new(),
                conversion: None,
                scaler: None,
                submitting: SubmissionId(0),
                measure_elapsed: false,
                measurements: VecDeque::new(),
                feedback: Default::default(),
                serial: 0,
                flight: VecDeque::new(),
                detached_layers: VecDeque::new(),
                retired: VecDeque::new(),
                belt: Default::default(),
                transfers_pool: Vec::new(),
                indirect: Default::default(),
                timestamps,
                lost: false,
                failed_encoding: None,
                replies: vec![],
                next_poll: std::cell::Cell::new(None),
                count: MetalCounters::default(),
                discarded: Vec::new(),
                discarded_scratch: Vec::new(),
                #[cfg(debug_assertions)]
                frame_record: Default::default(),
                #[cfg(debug_assertions)]
                hold: None,
                #[cfg(debug_assertions)]
                fail_allocation: None,
                #[cfg(debug_assertions)]
                fail_commit: false,
                #[cfg(debug_assertions)]
                fail_background_commit: false,
                #[cfg(debug_assertions)]
                staged_probe: None,
                #[cfg(debug_assertions)]
                seed_bypass_indirect_clamp: false,
                #[cfg(all(test, any(target_os = "macos", target_env = "sim"), debug_assertions))]
                seed: tests::Seed::None,
                #[cfg(all(test, any(target_os = "macos", target_env = "sim"), debug_assertions))]
                pacing_seed: Default::default(),
                thread,
            })
        })?
    }
    fn shader_reflection(&self, key: ShaderKey) -> Option<&ShaderReflection> {
        self.shaders
            .range((key, [0; 32])..=(key, [255; 32]))
            .next()
            .map(|(_, (variant, _))| &variant.reflection)
    }
    pub fn register_shaders(&mut self, variants: Vec<BakedMetalVariant>) -> Result<(), String> {
        self.install(variants, PipelineConstants::default())
    }

    /// Register another pipeline configuration of a validated native bake.
    /// Use constants.key(original_key) in the frame.
    pub fn register_specialized(
        &mut self,
        variants: Vec<BakedMetalVariant>,
        constants: PipelineConstants,
    ) -> Result<(), String> {
        let variants = variants
            .into_iter()
            .map(|v| v.specialized(&constants))
            .collect::<Result<_, _>>()?;
        self.install(variants, constants)
    }

    fn install(
        &mut self,
        variants: Vec<BakedMetalVariant>,
        constants: PipelineConstants,
    ) -> Result<(), String> {
        let registered = ffi::native("register shaders", || -> Result<_, String> {
            let mut reflections = BTreeMap::new();
            for v in &variants {
                v.verify(target(), BUFFER_LIMIT, TEXTURE_LIMIT, SAMPLER_LIMIT)?;
                if v.requires_compute_subgroups
                    && !self
                        .capabilities()
                        .contains(Capabilities::COMPUTE_SUBGROUPS)
                {
                    return Err("Metal shader requires ComputeSubgroups; request it or select a portable shader".into());
                }
                if v.stages.iter().any(|s| s.sizes_buffer_fields.len() > 1024) {
                    return Err("Metal stage sizes exceed inline bytes limit".into());
                }
                let previous = reflections
                    .entry(v.key)
                    .or_insert_with(|| self.shader_reflection(v.key).unwrap_or(&v.reflection));
                if **previous != v.reflection {
                    return Err("conflicting Metal shader reflection; fix: bake all layouts for the key from the same shader".into());
                }
            }
            let mut registered = Vec::with_capacity(variants.len());
            for v in variants {
                let libraries = v
                    .libraries
                    .iter()
                    .map(|bytes| {
                        self.count.libraries_loaded(1);
                        let data = dispatch2::DispatchData::from_bytes(bytes);
                        self.raw
                            .newLibraryWithData_error(&data)
                            .map_err(|e| ffi::error_text(Some(&e)))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                registered.push((
                    v,
                    StageLibraries {
                        raw: libraries,
                        compute: BTreeMap::new(),
                        constants: constants.clone(),
                    },
                ));
            }
            Ok(registered)
        })??;
        if !registered.is_empty() {
            self.replay_state.invalidate();
        }
        for (v, l) in registered {
            let seal = v.manifest_sha256;
            let previous = self
                .shaders
                .insert((v.key, v.vertex_layouts_hash), (v, l))
                .map(|(previous, _)| previous.manifest_sha256);
            if previous != Some(seal)
                && let Some(archive) = &mut self.archive
            {
                archive.registration_changed(previous);
            }
        }
        Ok(())
    }
    /// Unanswered presentations displaced by the pending receipt limit.
    pub fn presentation_evictions(&self) -> u64 {
        self.feedback.evicted()
    }
    /// Gives `memory` to the texture that a later frame creates as `texture`, which has its size,
    /// one level and one sample, and the format `Bgra8Unorm`, or `Rgba8Unorm` for
    /// [`LayerMemory::written`].
    pub fn draw_into(&mut self, texture: Handle<Texture>, memory: &LayerMemory) {
        self.layer_memory.insert(texture.index, memory.clone());
    }
    pub fn attach_surface(&mut self, surface: SurfaceId) {
        self.table.attach(surface);
    }
    pub fn detach_surface(&mut self, surface: SurfaceId) {
        if let Some(s) = self.layers.remove(&surface)
            && s.layer.hosted()
            && let Some(serial) = s.last_present
            && self
                .flight
                .front()
                .is_some_and(|first| first.serial <= serial)
        {
            // The current serial retires these retains in detach order, including across surfaces.
            self.detached_layers
                .push_back((self.serial, s.layer.clone()));
        }
        self.table.detach(surface);
    }
    /// Whether four or eight sampled array views can share a native argument buffer.
    pub fn supports_texture_heap(&self) -> bool {
        self.raw.argumentBuffersSupport() == MTLArgumentBuffersTier::Tier2
    }

    /// Nominate compute entries for overlap. The planner checks all pipelines
    /// in a pass and joins before the first conflicting use. None selects one queue.
    pub fn set_async_compute(&mut self, select: Option<fn(&str) -> bool>) {
        self.select_compute(select.map(planner::Selection::Entries));
    }

    /// Nominate pass IDs for overlap, replacing the previous selection.
    /// The planner still checks physical dependencies. An empty slice disables overlap.
    pub fn set_async_compute_passes(&mut self, passes: &[u32]) {
        self.select_compute(
            (!passes.is_empty())
                .then(|| planner::Selection::Passes(passes.iter().copied().collect())),
        );
    }

    fn select_compute(&mut self, selection: Option<planner::Selection>) {
        self.auxiliary_queue = selection.as_ref().and_then(|_| self.raw.newCommandQueue());
        self.async_compute = selection;
    }

    /// Wait for final timestamps at retirement and report each duration in nanoseconds.
    /// Use only for offline measurements.
    pub fn set_completion_observer(&mut self, observer: fn(SubmissionId, u64)) {
        self.completion = Some(observer);
    }

    /// Stop reporting durations, including for submissions still in flight.
    /// Independent collection via [Self::measure_gpu_elapsed] stays enabled if requested.
    pub fn clear_completion_observer(&mut self) {
        self.completion = None;
    }

    /// The two identity words preserve Metal’s complete 64-bit registry ID.
    pub fn adapter_identity(&self) -> AdapterIdentity {
        self.adapter.clone()
    }
    pub fn current_allocated_size(&self) -> Result<u64, String> {
        ffi::native("read allocated bytes", || {
            self.raw.currentAllocatedSize() as u64
        })
    }
    #[cfg(debug_assertions)]
    pub fn counters(&self) -> MetalCounters {
        self.count
    }
    pub fn texture_storage_mode_is_memoryless(
        &self,
        handle: Handle<Texture>,
    ) -> Result<Option<bool>, String> {
        if handle.generation != self.generation() {
            return Ok(None);
        }
        let Some(Object::Texture(t)) = self.resources.get(&(Kind::Texture as u32, handle.index))
        else {
            return Ok(None);
        };
        ffi::native("read texture storage mode", || {
            Some(t.raw.storageMode() == MTLStorageMode::Memoryless)
        })
    }
    #[cfg(debug_assertions)]
    pub fn frame_record(&self) -> MetalFrameRecord {
        self.frame_record
    }
    #[cfg(debug_assertions)]
    pub fn reset_counters(&mut self) {
        self.count = MetalCounters::default();
        self.frame_record = MetalFrameRecord::default();
    }
    #[cfg(debug_assertions)]
    pub fn hold_completion_at(&mut self, value: Option<u64>) {
        self.hold = value;
    }
    #[cfg(debug_assertions)]
    pub fn fail_nth_allocation(&mut self, n: usize) {
        assert!(n > 0);
        self.fail_allocation = Some(n);
    }
    /// Reads the oldest command buffer in flight as failed when it is next
    /// reaped, as Metal reports a command buffer the GPU could not run.
    #[cfg(debug_assertions)]
    pub fn fail_next_command_buffer(&mut self) {
        self.fail_commit = true;
    }
    /// Reads the oldest command buffer in flight as refused for background execution
    /// (`MTLCommandBufferError.notPermitted`, code 7) when next reaped (LLP 1187.000 §5 M4).
    #[cfg(debug_assertions)]
    pub fn fail_next_background_command_buffer(&mut self) {
        self.fail_background_commit = true;
    }
    /// Current host monotonic clock in nanoseconds (`CACurrentMediaTime`).
    pub fn host_time_ns() -> u64 {
        ffi::host_time_ns()
    }
    /// Whether this device has in-flight command buffers, pending retirements, queued replies,
    /// or unanswered presentation feedback that a future `poll()` can observe.
    pub fn has_pending_work(&self) -> bool {
        !self.flight.is_empty()
            || !self.retired.is_empty()
            || !self.replies.is_empty()
            || self.feedback.has_pending()
    }
    /// Command buffers committed and not yet reaped: at most the three of the
    /// ring, as a submission past them waits for the oldest.
    pub fn commands_in_flight(&self) -> usize {
        self.flight.len()
    }
    /// Monotonic serial of the last command buffer committed on this device, and the highest
    /// serial the GPU has signaled complete.
    pub fn completion_serial(&self) -> (u64, u64) {
        (self.serial, self.event.signaledValue())
    }
    /// The absolute host time by which pending work is polled: one cadence
    /// after the first reading while work is pending, and unmoved until the
    /// device is polled. Only an executor reads it.
    pub(crate) fn poll_deadline(&self, cadence_ns: u64) -> Option<u64> {
        if !self.has_pending_work() {
            self.next_poll.set(None);
            return None;
        }
        let due = self
            .next_poll
            .get()
            .unwrap_or_else(|| ffi::host_time_ns().saturating_add(cadence_ns));
        self.next_poll.set(Some(due));
        Some(due)
    }
    pub(crate) fn has_pending_presentation(&self, id: SubmissionId) -> bool {
        self.feedback.has_pending_submission(id)
    }
    pub(crate) fn set_initial_generation(&mut self, generation: u32) {
        self.replay_state.invalidate();
        self.table.reset(generation);
    }
    /// Bypasses the indexed-indirect bounds clamp compute pass (W1 seeded test hook).
    #[cfg(debug_assertions)]
    pub fn seed_bypass_indirect_clamp(&mut self, bypass: bool) {
        self.seed_bypass_indirect_clamp = bypass;
    }
    /// Observes the staged buffer from an injected allocation failure without retaining it.
    #[cfg(debug_assertions)]
    pub fn failed_buffer_released(&self) -> bool {
        self.staged_probe
            .as_ref()
            .is_some_and(|weak| weak.load().is_none())
    }
    fn reply(&mut self, submission: SubmissionId, body: ReplyBody) {
        self.replies.push(Reply {
            submission,
            generation: self.generation(),
            body,
        });
    }
    /// Lets go of the upload memory kept for the next submission, which then takes new.
    pub fn trim(&mut self) {
        self.belt = Default::default();
    }
    pub fn lose_device(&mut self) {
        if self.lost {
            return;
        }
        self.feedback.collect(&mut self.replies, true);
        self.lost = true;
        self.flight.clear();
        self.detached_layers.clear();
        for surface in std::mem::take(&mut self.layers).into_keys() {
            self.table.detach(surface);
        }
        self.resources.clear();
        self.pipeline_cache = Default::default();
        self.discarded.clear();
        self.discarded_scratch.clear();
        self.retired.clear();
        self.belt = Default::default();
        self.transfers_pool.clear();
        self.indirect.clear();
        if let Some(ts) = &mut self.timestamps {
            ts.clear();
        }
        self.table.reset(self.generation());
        self.reply(
            SubmissionId(0),
            ReplyBody::DeviceLost {
                generation: self.generation(),
            },
        );
    }
    pub fn recover_device(&mut self) -> Result<(), String> {
        ffi::native("recover device", || {
            if !self.lost {
                return Err("device is live; fix: recover after loss".into());
            }
            if let Some(encoding) = &mut self.failed_encoding {
                encoding.close()?;
            }
            let generation = self
                .generation()
                .checked_add(1)
                .ok_or("generation exhausted")?;
            let mut next = Self::make(
                self.capabilities(),
                self.thread.clone(),
                self.thread.host.then(|| self.raw.clone()),
            )?;
            next.select_compute(self.async_compute.clone());
            next.restore_rate_maps(self)?;
            next.restore_tile_programs(self)?;
            #[cfg(target_os = "macos")]
            next.restore_mesh_programs(self)?;
            next.completion = self.completion;
            next.measure_elapsed = self.measure_elapsed;
            for (v, libraries) in self.shaders.values() {
                next.install(vec![v.clone()], libraries.constants.clone())?;
            }
            self.table.reset(generation);
            let identity = next.adapter_identity();
            next.table = std::mem::replace(&mut self.table, next.table).with_adapter(identity);
            next.replies = std::mem::take(&mut self.replies);
            *self = next;
            Ok(())
        })?
    }
    fn submit_checked(
        &mut self,
        id: SubmissionId,
        frame: &Frame,
        checked: Result<CheckedFrame, Refusal>,
    ) {
        #[cfg(debug_assertions)]
        let before = self.count;
        #[cfg(debug_assertions)]
        {
            self.frame_record = MetalFrameRecord::default();
        }
        let cleanup = ffi::Cleanup::default();
        let mut inspection = None;
        let outcome = checked.and_then(|changes| {
            ffi::native("submit", || {
                self.run(id, frame, changes, &cleanup, &mut inspection)
            })
            .map_err(|reason| Refusal {
                command_index: 0,
                reason,
            })?
        });
        if let (Some(inspected), Err(refusal)) = (inspection, &outcome) {
            self.fault(inspected, refusal.reason.clone());
        }
        self.submit_outcome(id, cleanup.into_inner(), outcome);
        #[cfg(all(test, any(target_os = "macos", target_env = "sim"), debug_assertions))]
        if self.seed == tests::Seed::EagerPollDeadline && self.has_pending_work() {
            let _ = self.poll_deadline(frame_executor::MIN_POLL_NS);
        }
        #[cfg(debug_assertions)]
        {
            self.frame_record.calls = self.count.since(before);
        }
    }
    fn check(&self, frame: &Frame) -> Result<CheckedFrame, Refusal> {
        let scan = match self.preflight(frame) {
            Ok(scan) => scan,
            Err(error) => {
                // Source shader refusals take precedence over other native diagnostics.
                return Err(frame
                    .commands
                    .iter()
                    .position(|c| matches!(c, Command::CreateShaderModule(..)))
                    .map_or(error, |index| Refusal {
                        command_index: index as u32,
                        reason: SOURCE_SHADER_REFUSAL.into(),
                    }));
            }
        };
        if self.lost {
            return Err(Refusal {
                command_index: 0,
                reason: "device lost; fix: recover and rebuild resources".into(),
            });
        }
        let mut checks = self.checks(frame);
        let answer = validate_native(frame, &self.table, |command, view| {
            checks.command(command, view)
        })
        .map(|changes| (changes, checks.minimums, checks.compute_minimums));
        #[cfg(all(test, any(target_os = "macos", target_env = "sim")))]
        validate::held_to_the_whole_check(frame, &self.table, self.checks(frame), &answer);
        answer.map(|(changes, minimums, compute_minimums)| {
            (changes, minimums, compute_minimums, scan)
        })
    }
    /// This executor's check of a frame's commands, on state of its own.
    fn checks<'a>(
        &'a self,
        frame: &'a Frame,
    ) -> validate::Checks<'a, impl Fn(ShaderKey, Option<&[u8; 32]>) -> Option<&'a BakedMetalVariant>>
    {
        validate::Checks::new(frame, &self.resources, move |key, layouts| {
            match layouts {
                Some(layouts) => self.shaders.get(&(key, *layouts)),
                None => self
                    .shaders
                    .range((key, [0; 32])..=(key, [255; 32]))
                    .next()
                    .map(|(_, variant)| variant),
            }
            .map(|(variant, _)| variant)
        })
        .with_mesh_programs(&self.mesh_programs)
        .with_rate_maps(&self.rate_maps)
        .with_compute_limits(self.max_threads_per_threadgroup, self.max_total_threads)
    }
    fn preflight(&self, frame: &Frame) -> Result<FrameScan, Refusal> {
        let refuse = |i: usize, reason: &str| Refusal {
            command_index: i as u32,
            reason: reason.into(),
        };
        let mut presented_first = None;
        let mut presented_more = Vec::new();
        let mut textures = Vec::new();
        let capabilities = self.capabilities();
        let mut scan = FrameScan::default();
        for (i, c) in frame.commands.iter().enumerate() {
            if capabilities.contains(Capabilities::TRANSIENT_ATTACHMENTS) {
                let texture = match c {
                    Command::CreateTexture(_, d) => Some((d, 1)),
                    Command::CreateMipTexture(_, d, levels) => Some((d, *levels)),
                    _ => None,
                };
                if let Some((desc, levels)) = texture {
                    validate::texture_descriptor(desc, levels).map_err(|reason| Refusal {
                        command_index: i as u32,
                        reason,
                    })?;
                }
            }
            match c {
                Command::CreateBuffer(_, d) => {
                    if d.size > self.max_buffer {
                        return Err(refuse(i, "Metal buffer limit exceeded; fix: reduce size"));
                    }
                    scan.has_create = true;
                }
                Command::CreateBindGroupLayout(_, entries)
                | Command::CreateDynamicBindGroupLayout(_, entries, _)
                    if entries.iter().any(|b| b.kind.is_image_atomic()) =>
                {
                    return Err(refuse(i, "image atomics require Vulkan"));
                }
                Command::CreateTexture(h, d) | Command::CreateMipTexture(h, d, _) => {
                    if d.format.is_atomic_image() {
                        return Err(refuse(i, "R64Uint requires Vulkan"));
                    }
                    let limit = if d.shape() == TextureShape::Volume {
                        2048
                    } else {
                        self.max_dimension
                    };
                    if d.size.width.max(d.size.height) > limit || d.layers > 2048 {
                        return Err(refuse(
                            i,
                            "Metal texture limit exceeded; fix: reduce dimensions or layers",
                        ));
                    }
                    if !self.layers.is_empty() {
                        textures.push((h.index, d));
                    }
                    scan.has_create = true;
                    if !d.usage.contains(TextureUsage::TRANSIENT) {
                        scan.has_gpu_work = true;
                    }
                }
                Command::CreateTextureView(..)
                | Command::CreateTextureViewMip { .. }
                | Command::CreateComputePipeline(..)
                | Command::CreateDynamicBindGroupLayout(..)
                | Command::CreateSampler(..)
                | Command::CreateAnisotropicSampler(..)
                | Command::CreateBakedShaderModule(..) => {
                    scan.has_create = true;
                }
                Command::CreateBindGroup(_, _, entries) => {
                    if entries.iter().any(|e| {
                        matches!(
                            e.resource,
                            BindingResource::TextureHeap(_) | BindingResource::TextureHeap8(_)
                        )
                    }) && !self.supports_texture_heap()
                    {
                        return Err(refuse(
                            i,
                            "texture heaps require Metal Tier 2 argument buffers",
                        ));
                    }
                    if entries.iter().any(|entry| {
                        matches!(entry.resource, BindingResource::Buffer(_, offset, _) if offset % 256 != 0)
                    }) {
                        return Err(refuse(
                            i,
                            "Metal buffer binding offset alignment; fix: align offset to 256 bytes",
                        ));
                    }
                    scan.has_create = true;
                }
                Command::CreateRenderPipeline(_, d) => {
                    if d.targets.len() > 8 {
                        return Err(refuse(
                            i,
                            "Metal pipeline target limit exceeded; fix: use at most eight targets",
                        ));
                    }
                    scan.has_create = true;
                    scan.has_pipeline = true;
                }
                Command::CreateShaderModule(..) => {
                    return Err(refuse(i, SOURCE_SHADER_REFUSAL));
                }
                Command::Draw(_, s) | Command::DrawIndexed(_, _, s)
                    if s.start > 0 && !capabilities.contains(Capabilities::BASE_INSTANCE) =>
                {
                    return Err(refuse(
                        i,
                        "ungranted BaseInstance; fix: use first instance zero",
                    ));
                }
                Command::BeginRenderPass(p) => {
                    if p.colors.len() > 8 || (p.colors.is_empty() && p.depth.is_none()) {
                        return Err(refuse(
                            i,
                            "Metal pass attachment count; fix: attach depth or up to eight colors",
                        ));
                    }
                    scan.has_gpu_work = true;
                    scan.push_pass(p.pass);
                }
                Command::BeginComputePass(p) => {
                    scan.has_gpu_work = true;
                    if self.timestamps.is_some() {
                        scan.push_pass(p.pass);
                    }
                }
                Command::ReadBuffer { size, .. } => {
                    if *size > self.max_buffer {
                        return Err(refuse(
                            i,
                            "Metal readback buffer limit exceeded; fix: reduce readback size",
                        ));
                    }
                    scan.has_gpu_work = true;
                }
                Command::WriteBuffer { bytes, .. } => {
                    if bytes.length > 0 {
                        scan.has_gpu_work = true;
                    }
                }
                Command::WriteTexture(..)
                | Command::WriteTextureMip(..)
                | Command::ReadTexture { .. }
                | Command::CopyBlocks { .. }
                | Command::CopyBlockRegion { .. }
                | Command::CopyTexture { .. } => {
                    scan.has_gpu_work = true;
                }
                Command::Present { target } => {
                    if let PresentTarget::Surface { surface, texture } = target {
                        if presented_first == Some(*surface) || presented_more.contains(surface) {
                            return Err(refuse(
                                i,
                                "surface presented twice; fix: present once per frame",
                            ));
                        }
                        if presented_first.is_none() {
                            presented_first = Some(*surface);
                        } else {
                            presented_more.push(*surface);
                        }
                        self.check_present_texture(*surface, *texture, &textures)
                            .map_err(|reason| Refusal {
                                command_index: i as u32,
                                reason,
                            })?;
                    }
                    scan.has_gpu_work = true;
                    scan.last_present = Some(i);
                }
                Command::Destroy(..) => {
                    scan.has_destroy = true;
                }
                _ => {}
            }
        }
        Ok(scan)
    }
    fn run(
        &mut self,
        id: SubmissionId,
        frame: &Frame,
        (changes, minimums, compute_minimums, scan): (
            ResourceChanges,
            BTreeMap<u32, validate::BindingSizes>,
            BTreeMap<u32, validate::BindingSizes>,
            FrameScan,
        ),
        cleanup: &ffi::Cleanup,
        inspection: &mut Option<SubmissionId>,
    ) -> Result<(), Refusal> {
        let StagedResources {
            objects: staged,
            archive: descriptors,
            pipelines,
        } = if scan.has_create {
            self.stage(frame, minimums, compute_minimums)?
        } else {
            StagedResources::default()
        };
        self.submitting = id;
        let mut ticket = None;
        if scan.has_gpu_work {
            let fail = |reason: String| Refusal {
                command_index: 0,
                reason,
            };
            if self.flight.len() >= IN_FLIGHT_LIMIT {
                let oldest = &self.flight[0];
                *inspection = Some(oldest.submission);
                let limit = std::time::Instant::now() + std::time::Duration::from_secs(10);
                let spin_until = std::time::Instant::now() + std::time::Duration::from_micros(100);
                // A short fence probe avoids the scheduler hop on a nearly finished frame.
                let mut observed = false;
                for _ in 0..4096 {
                    if self.event.signaledValue() >= oldest.serial {
                        observed = true;
                        break;
                    }
                    if std::time::Instant::now() >= spin_until {
                        break;
                    }
                    std::hint::spin_loop();
                }
                while !observed
                    && !self
                        .event
                        .waitUntilSignaledValue_timeoutMS(oldest.serial, 20)
                {
                    if oldest.failed().is_some() {
                        break;
                    }
                    if std::time::Instant::now() >= limit {
                        self.fault(
                            oldest.submission,
                            "Metal completion timed out; fix: recover the device".into(),
                        );
                        self.lose_device();
                        break;
                    }
                }
            }
            // The completion event can precede the final command-buffer
            // timestamps. Do not refuse a fourth measured frame in that gap.
            if (self.measure_elapsed || self.completion.is_some())
                && self.flight.len() >= IN_FLIGHT_LIMIT
                && let Some(oldest) = self.flight.front()
                && self.event.signaledValue() >= oldest.serial
                && oldest.failed().is_none()
            {
                oldest.wait_for_timestamps();
            }
            self.reap(inspection).map_err(fail)?;
            if self.lost {
                return Err(fail("device lost; fix: recover and rebuild".into()));
            }
            if self.flight.len() >= IN_FLIGHT_LIMIT {
                return Err(fail(
                    "completion held at in-flight limit; fix: advance completion".into(),
                ));
            }
            let serial = self
                .serial
                .checked_add(1)
                .ok_or_else(|| fail("completion serial exhausted".into()))?;
            let cmd = self
                .queue
                .commandBuffer()
                .ok_or_else(|| fail("Metal command buffer allocation failed".into()))?;
            self.count.command_buffers_created(1);
            // Automatic hazard tracking does not cover sparse mapping changes. A frame
            // between this one and the change does not hold this one back either.
            if let Some(update) = self.flight.iter().rev().find(|f| f.atlas) {
                cmd.encodeWaitForEvent_value(ProtocolObject::from_ref(&*self.event), update.serial);
            }
            let mut transfers = self.transfers_pool.pop().unwrap_or_default();
            let pass_total = scan.pass_count + scan.extra_passes.len();
            if pass_total > 0
                && let Some(ts) = &mut self.timestamps
            {
                transfers.timestamps = Some(ts.begin(&self.raw, pass_total).map_err(fail)?);
            }
            transfers
                .encode(
                    self,
                    &staged,
                    &ffi::EncoderScope { cmd: &cmd, cleanup },
                    frame,
                )
                .map_err(fail)?;
            cmd.encodeSignalEvent_value(ProtocolObject::from_ref(&*self.event), serial);
            self.count.events_signaled(1);
            // No auxiliary submission can escape a failed frame encode.
            if let Some(auxiliary) = &transfers.auxiliary {
                auxiliary.commit();
                self.count.command_buffers_committed(1);
            }
            cmd.commit();
            ticket = transfers.ticket.take();
            self.count.command_buffers_committed(1);
            for (id, snapshot) in transfers.snapshots.drain(..) {
                self.layers.get_mut(&id).expect("attached surface").snapshot = Some(snapshot);
            }
            for (id, presented) in transfers.acquired.drain(..) {
                let surface = self.layers.get_mut(&id).expect("attached surface");
                if presented {
                    surface.last_present = Some(serial);
                }
                surface.submitted();
            }
            for surface in transfers.skipped.drain(..) {
                self.reply(id, ReplyBody::PresentSkipped { surface });
                self.count.presents_skipped(1);
            }
            self.serial = serial;
            self.belt.submitted(&mut transfers);
            self.flight.push_back(InFlight {
                atlas: false,
                serial,
                submission: id,
                cmd,
                transfers,
            });
        }
        #[cfg(all(test, any(target_os = "macos", target_env = "sim"), debug_assertions))]
        if self.seed == tests::Seed::ExtraBuffer {
            tests::extra_buffer(self);
        }
        if !staged.is_empty() {
            self.resources.extend(staged);
        }
        if !descriptors.is_empty()
            && let Some(archive::Archive::Collect(archive)) = &mut self.archive
        {
            archive.extend(descriptors);
        }
        if scan.has_pipeline {
            self.pipeline_cache.commit(pipelines);
            for c in &frame.commands {
                if let Command::CreateRenderPipeline(h, _) = c {
                    self.reply(id, ReplyBody::PipelineReady(*h));
                }
            }
        }
        if self.timestamps.is_none() {
            for pass in scan.passes[..scan.pass_count]
                .iter()
                .copied()
                .chain(scan.extra_passes)
            {
                self.reply(id, ReplyBody::PassTime { pass, nanos: None });
            }
        }
        if scan.has_destroy {
            self.replay_state.invalidate();
            for c in &frame.commands {
                if let Command::Destroy(k, h) = c
                    && let Some(obj) = self.resources.remove(&(*k as u32, h.index))
                {
                    if *k == Kind::Texture && !self.discarded.is_empty() {
                        self.discarded.retain(|&(tex, _)| tex != h.index);
                    }
                    self.retired.push_back((self.serial, obj));
                }
            }
        }
        let picture = scan
            .last_present
            .and_then(|idx| match &frame.commands[idx] {
                Command::Present { target } => Some(target),
                _ => None,
            });
        self.table.commit(changes);
        self.reply(id, ReplyBody::Committed);
        if let Some(ticket) = ticket {
            self.feedback
                .commit(id, self.generation(), ticket, &mut self.replies);
        } else if let Some(picture) = picture {
            self.feedback.collect(&mut self.replies, false);
            let answer = match picture {
                PresentTarget::Surface { surface, .. } if self.layers.contains_key(surface) => {
                    Presentation::PresentSkipped
                }
                _ => Presentation::NotReported,
            };
            self.reply(id, ReplyBody::Presentation(answer));
        }
        Ok(())
    }
    fn submit_outcome(
        &mut self,
        id: SubmissionId,
        failed: Option<ffi::FailedEncoding>,
        outcome: Result<(), Refusal>,
    ) {
        if let Some(encoder) = failed {
            self.failed_encoding = Some(encoder);
            self.fault(
                id,
                "Metal encoder could not close; fix: recover the device".into(),
            );
            self.lose_device();
        } else if let Err(r) = outcome {
            self.reply(id, ReplyBody::Refused(r));
        }
    }
    fn reap(&mut self, inspection: &mut Option<SubmissionId>) -> Result<(), String> {
        *inspection = None;
        if self.flight.is_empty() && self.retired.is_empty() {
            return Ok(());
        }
        *inspection = Some(
            self.flight
                .front()
                .map_or(SubmissionId(0), |f| f.submission),
        );
        let completed = self.event.signaledValue();
        #[cfg(debug_assertions)]
        let completed = completed.min(if is_seeded!(self, ReuseBeforeCompletion) {
            u64::MAX
        } else {
            self.hold.unwrap_or(u64::MAX)
        });
        while let Some(f) = self.flight.front() {
            let id = f.submission;
            *inspection = Some(id);
            #[cfg(debug_assertions)]
            let (forced_background, forced) = (
                std::mem::take(&mut self.fail_background_commit),
                std::mem::take(&mut self.fail_commit),
            );
            #[cfg(not(debug_assertions))]
            let (forced_background, forced) = (false, false);
            let failed = f.failed();
            if forced_background || forced || failed.is_some() {
                // A seeded background refusal is the error Metal gives, read by the same classifier.
                let failure = ffi::native("describe command buffer failure", || {
                    #[cfg(debug_assertions)]
                    if forced_background {
                        return ffi::command_buffer_error(Some(&ffi::background_refusal()));
                    }
                    ffi::command_buffer_error(failed.unwrap_or(&f.cmd).error().as_deref())
                });
                match failure {
                    Ok(ffi::CommandBufferFailure::BackgroundNotPermitted(detail)) => {
                        self.fault(
                            id,
                            format!(
                                "Metal command buffer refused in background (MTLCommandBufferError.notPermitted: {detail}); fix: suspend submission before background and recover on foreground"
                            ),
                        );
                    }
                    Ok(ffi::CommandBufferFailure::Other(reason)) | Err(reason) => {
                        self.fault(id, format!("Metal command buffer failed: {reason}"));
                    }
                }
                self.lose_device();
                break;
            }
            if f.serial > completed {
                break;
            }
            let measuring = self.measure_elapsed || self.completion.is_some();
            if measuring && !f.complete() {
                break;
            }
            let base = self.replies.len();
            let generation = self.table.generation;
            for read in &f.transfers.reads {
                match read.finish() {
                    Ok(body) => self.replies.push(Reply {
                        submission: id,
                        generation,
                        body,
                    }),
                    Err(err) => {
                        self.replies.truncate(base);
                        return Err(err);
                    }
                }
            }
            #[cfg(exact_world_snapshot)]
            for snap in &f.transfers.present_snapshots {
                snap.finish();
            }
            let mut flight = self.flight.pop_front().unwrap();
            if measuring && !flight.atlas {
                self.record(&flight);
            }
            if let (Some(ts), Some(sub)) =
                (&mut self.timestamps, flight.transfers.timestamps.take())
            {
                let drop_ts = is_seeded!(self, DropTimestamps);
                let generation = self.table.generation;
                let replies = &mut self.replies;
                ts.finish_into(&self.raw, sub, |pass, nanos| {
                    let nanos = nanos.filter(|_| !drop_ts);
                    replies.push(Reply {
                        submission: id,
                        generation,
                        body: ReplyBody::PassTime { pass, nanos },
                    });
                });
            }
            self.belt.recycle(&mut flight.transfers.chunks);
            self.indirect.retire_lists(&mut flight.transfers.counted);
            self.indirect
                .recycle(&mut flight.transfers.indirect_scratch);
            flight.transfers.reset();
            if self.transfers_pool.len() < IN_FLIGHT_LIMIT {
                self.transfers_pool.push(flight.transfers);
            }
        }
        *inspection = None;
        drain_retired(&mut self.detached_layers, completed);
        let retired = drain_retired(&mut self.retired, completed);
        self.count.objects_retired(retired);
        if self.resources.capacity() > 256 && self.resources.capacity() > self.resources.len() * 4 {
            self.resources
                .shrink_to(self.resources.len().saturating_mul(2).max(64));
        }
        Ok(())
    }
    fn fault(&mut self, id: SubmissionId, reason: String) {
        self.reply(
            id,
            ReplyBody::Fault {
                command_index: None,
                reason,
            },
        );
    }
}
impl Device for MetalDevice {
    fn capabilities(&self) -> Capabilities {
        self.table.capabilities
    }
    fn generation(&self) -> u32 {
        self.table.generation
    }
    fn compiles_source(&self) -> bool {
        false
    }
    fn submit(&mut self, id: SubmissionId, frame: &Frame) {
        self.submit_checked(id, frame, self.check(frame));
    }
    fn poll(&mut self) -> Vec<Reply> {
        let mut inspection = None;
        if let Err(reason) = ffi::native("poll", || self.reap(&mut inspection)).and_then(|r| r) {
            self.fault(inspection.unwrap_or(SubmissionId(0)), reason);
        }
        self.feedback.collect(&mut self.replies, false);
        self.next_poll.set(None);
        std::mem::take(&mut self.replies)
    }
}
fn drain_retired<T>(queue: &mut VecDeque<(u64, T)>, completed: u64) -> u64 {
    let mut n = 0;
    while queue.front().is_some_and(|(s, _)| *s <= completed) {
        queue.pop_front();
        n += 1;
    }
    if queue.is_empty() && queue.capacity() > 64 {
        queue.shrink_to(0);
    }
    n
}

fn open_metal_device(device: Option<Obj<dyn MTLDevice>>) -> Result<Obj<dyn MTLDevice>, String> {
    if !objc2::available!(macos = 13.0, ios = 16.0, tvos = 16.0, visionos = 1.0, ..) {
        return Err("Metal executor requires macOS 13, iOS 16 or tvOS 16".into());
    }
    let raw = device
        .or_else(|| MTLCreateSystemDefaultDevice())
        .ok_or("no default Metal device")?;
    if !raw.supportsTextureSampleCount(4) {
        return Err("Metal device lacks baseline four-sample textures".into());
    }
    Ok(raw)
}

fn probe_capabilities(raw: &ProtocolObject<dyn MTLDevice>) -> Capabilities {
    let apple = raw.supportsFamily(MTLGPUFamily::Apple1);
    let base = raw.supportsFamily(MTLGPUFamily::Apple3) || raw.supportsFamily(MTLGPUFamily::Mac2);
    let mut supported = Capabilities::default();
    if !cfg!(target_env = "sim")
        && (raw.supportsFamily(MTLGPUFamily::Apple7)
            || raw.supportsFamily(MTLGPUFamily::Mac2)
            || raw.supportsFamily(MTLGPUFamily::Metal3))
    {
        supported = supported | Capabilities::COMPUTE_SUBGROUPS;
    }
    for (caps, available) in [
        (
            Capabilities::MULTI_DRAW_INDIRECT_COUNT,
            // The GPU writes ordinary draws through a Tier 2 command-list ID.
            // Mesh commands and rendering barriers never enter this list.
            !cfg!(target_env = "sim")
                && raw.supportsFamily(MTLGPUFamily::Apple6)
                && raw.argumentBuffersSupport() == MTLArgumentBuffersTier::Tier2,
        ),
        (
            Capabilities::BASE_INSTANCE | Capabilities::INDIRECT_FIRST_INSTANCE,
            base,
        ),
        (
            Capabilities::TRANSIENT_ATTACHMENTS,
            apple && !cfg!(target_env = "sim"),
        ),
        (
            Capabilities::SAMPLE_COUNT_TWO,
            raw.supportsTextureSampleCount(2),
        ),
        (
            Capabilities::SHADER_F16,
            apple || raw.supportsFamily(MTLGPUFamily::Mac2),
        ),
        (
            Capabilities::TEXTURE_COMPRESSION_ASTC,
            raw.supportsFamily(MTLGPUFamily::Apple2),
        ),
        (
            Capabilities::TEXTURE_COMPRESSION_BC,
            raw.supportsBCTextureCompression(),
        ),
        (
            Capabilities::TIMESTAMP_QUERIES,
            ffi::timestamp_counter_set(raw).is_some(),
        ),
    ] {
        if available {
            supported = supported | caps;
        }
    }
    supported
}

fn identity(device: &ProtocolObject<dyn MTLDevice>) -> AdapterIdentity {
    let id = device.registryID();
    AdapterIdentity {
        backend: 2,
        vendor: (id >> 32) as u32,
        device: id as u32,
    }
}
/// The library target this build of the executor loads.
pub fn target() -> MetalTarget {
    if cfg!(target_env = "macabi") {
        return MetalTarget::MacOs;
    }
    match (std::env::consts::OS, cfg!(target_env = "sim")) {
        ("macos", _) => MetalTarget::MacOs,
        ("ios", false) => MetalTarget::Ios,
        ("ios", true) => MetalTarget::IosSimulator,
        ("tvos", false) => MetalTarget::Tvos,
        ("tvos", true) => MetalTarget::TvosSimulator,
        ("visionos", false) => MetalTarget::VisionOs,
        ("visionos", true) => MetalTarget::VisionOsSimulator,
        _ => unreachable!("supported Apple target"),
    }
}
