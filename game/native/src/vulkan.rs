//! Linux games presented by their baked Vulkan shaders (LLP 1187 D1, D3).
use crate::{Executor, Gpu, Options, Seed, VIEW};
use exact_game_core::Game;
use exact_gpu_device::{Capabilities, Size, SurfaceId};
#[cfg(feature = "wgpu")]
use exact_gpu_vulkan::DriverId;
use exact_gpu_vulkan::{SurfacePlatform, VulkanAdapter, VulkanDevice};
use std::marker::PhantomData;
use std::process::ExitCode;
use std::sync::Arc;
use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use winit::window::Window;

const SURFACE: SurfaceId = SurfaceId(VIEW.0);
type Layer = Arc<Window>;

mod screen;
pub use screen::VulkanScreen;

fn window_time(_: &Layer) -> std::time::Instant {
    std::time::Instant::now()
}

fn attach(
    device: &mut VulkanDevice,
    window: &Layer,
    size: Size,
    renewal: bool,
) -> Result<bool, String> {
    if renewal {
        device.reattach_window(SURFACE, size, window.clone())
    } else {
        device
            .attach_window(SURFACE, size, window.clone())
            .map(|()| true)
    }
}

/// Runs a game on the Vulkan screen alone, or reports the executor's refusal and a fix.
pub fn run<G: Game<Args: Send>>(options: Options<G>) -> ExitCode {
    crate::run_with::<Vulkan, G>(options)
}

/// Runs a game on the Vulkan screen with a main-thread UI overlay (e.g. Exact Contract UI).
pub fn run_with_overlay<G: Game<Args: Send>>(
    options: Options<G>,
    overlay: Box<dyn crate::Overlay>,
) -> ExitCode {
    crate::run_with_overlay::<Vulkan, G>(options, overlay)
}

/// The Vulkan executor selected by a game or a picture check.
pub struct Vulkan;

/// The Vulkan executor with an explicit manifest registration policy.
pub struct VulkanWith<M>(PhantomData<fn() -> M>);

/// Registers the shader manifest for a game's Vulkan build.
pub trait Manifest: 'static {
    fn register(device: &mut VulkanDevice, bytes: &[u8]) -> Result<(), String>;
}

/// Uses the executor's build pin, or the census when the build supplies none.
pub struct BuildManifest;

impl Manifest for BuildManifest {
    fn register(device: &mut VulkanDevice, bytes: &[u8]) -> Result<(), String> {
        device.register_manifest(bytes)
    }
}

/// The vendor, PCI device and physical device type of a measured adapter.
#[cfg(feature = "wgpu")]
pub(crate) type PopulationRow = (u32, u32, exact_gpu_vulkan::PhysicalDeviceType);

// No Linux GPU has passed LLP 1187 §3 yet.
#[cfg(feature = "wgpu")]
const MEASURED: &[(PopulationRow, DriverId)] = &[];

/// Physical adapter selection precedes logical device creation. Both steps and
/// the first attachment run on the thread that will submit the game's frames.
pub(crate) trait System: Clone + Send + Sync + 'static {
    type Adapter;
    type Device: 'static;
    type Layer: Send + 'static;
    type Screen: 'static;
    fn select(&self) -> Result<(Self::Adapter, String), String>;
    fn device(&self, adapter: Self::Adapter) -> Result<Self::Device, String>;
    #[cfg(feature = "wgpu")]
    fn identity(&self, adapter: &Self::Adapter) -> (PopulationRow, Option<DriverId>);
    #[cfg(feature = "wgpu")]
    fn population(&self) -> &[(PopulationRow, DriverId)] {
        MEASURED
    }
    #[allow(clippy::type_complexity)]
    fn screen(
        &self,
        device: Self::Device,
        window: Option<Self::Layer>,
        pixels: [u32; 2],
    ) -> Result<Self::Screen, (String, Option<Self::Layer>)>;
}

#[derive(Clone)]
enum Target {
    Offscreen,
    Window(Result<SurfacePlatform, String>),
}

pub(crate) struct Here<M = BuildManifest> {
    target: Target,
    pub(crate) timed: bool,
    manifest: PhantomData<fn() -> M>,
}

impl<M> Clone for Here<M> {
    fn clone(&self) -> Self {
        Self {
            target: self.target.clone(),
            ..Self::offscreen(self.timed)
        }
    }
}

#[cfg(feature = "wgpu")]
impl Default for Here {
    fn default() -> Self {
        Self::offscreen(false)
    }
}

impl<M> Here<M> {
    pub(crate) fn offscreen(timed: bool) -> Self {
        Self {
            target: Target::Offscreen,
            timed,
            manifest: PhantomData,
        }
    }

    pub(crate) fn window(window: &Window) -> Self {
        let platform = window
            .display_handle()
            .map_err(|e| e.to_string())
            .and_then(|d| match d.as_raw() {
                RawDisplayHandle::Xlib(_) => Ok(SurfacePlatform::Xlib),
                RawDisplayHandle::Wayland(_) => Ok(SurfacePlatform::Wayland),
                _ => Err("the Vulkan screen needs an Xlib or Wayland display".into()),
            });
        Self {
            target: Target::Window(platform),
            ..Self::offscreen(false)
        }
    }
}

impl<M: Manifest> System for Here<M> {
    type Adapter = VulkanAdapter;
    type Device = VulkanDevice;
    type Layer = Layer;
    type Screen = VulkanScreen<M>;
    fn select(&self) -> Result<(VulkanAdapter, String), String> {
        let platform = match &self.target {
            Target::Offscreen => None,
            Target::Window(platform) => Some(platform.clone()?),
        };
        let adapter =
            crate::display::optional_timestamps(self.timed, Capabilities::BASE_INSTANCE, |caps| {
                VulkanAdapter::select(caps, platform)
            })?;
        let name = adapter.name();
        Ok((adapter, name))
    }
    fn device(&self, adapter: VulkanAdapter) -> Result<VulkanDevice, String> {
        adapter.open()
    }
    #[cfg(feature = "wgpu")]
    fn identity(&self, adapter: &VulkanAdapter) -> (PopulationRow, Option<DriverId>) {
        let properties = adapter.properties();
        let row = (
            properties.vendor_id,
            properties.device_id,
            properties.device_type,
        );
        (row, adapter.driver_id())
    }
    fn screen(
        &self,
        device: VulkanDevice,
        window: Option<Layer>,
        pixels: [u32; 2],
    ) -> Result<Self::Screen, (String, Option<Layer>)> {
        VulkanScreen::on(device, window, pixels)
    }
}

#[cfg(feature = "wgpu")]
pub(crate) fn admitted<S: System>(system: &S) -> Result<(S::Device, String), String> {
    let (adapter, name) = system.select().map_err(refusal)?;
    let (row, driver) = system.identity(&adapter);
    let measured = driver.is_some_and(|id| system.population().contains(&(row, id)));
    let driver = driver.map_or_else(|| "unreported".into(), |id| format!("{id:?}"));
    if !measured {
        let (vendor, id, kind) = row;
        return Err(format!(
            "the Vulkan adapter ({name}, vendor {vendor:#06x}, device {id:#06x}, {kind:?}, driver {driver}) is outside the measured Linux population"
        ));
    }
    Ok((
        system.device(adapter).map_err(refusal)?,
        format!("{name}, driver {driver}"),
    ))
}

fn refusal(cause: String) -> String {
    // Keep the driver's full diagnosis. The entry supplies the fix for its build.
    let cause = cause.replace("; fix: ", "; ");
    format!("the Vulkan executor refuses this system ({cause})")
}

#[allow(clippy::type_complexity)]
pub(crate) fn alone<S: System>(
    system: &S,
    window: Option<S::Layer>,
    pixels: [u32; 2],
) -> Result<S::Screen, (String, Option<S::Layer>)> {
    let device = system
        .select()
        .and_then(|(adapter, _)| system.device(adapter))
        .map_err(refusal);
    let made = match device {
        Ok(device) => system.screen(device, window, pixels),
        Err(cause) => Err((cause, window)),
    };
    made.map_err(|(cause, window)| {
        #[cfg(feature = "wgpu")]
        let fix = "start the game with exact_game_native::run";
        #[cfg(not(feature = "wgpu"))]
        let fix =
            "build the game with the host's wgpu screen and start it with exact_game_native::run";
        let refusal = if cause.contains("fix: ") {
            cause
        } else {
            format!("{cause}; fix: {fix}")
        };
        (refusal, window)
    })
}

fn extent([width, height]: [u32; 2]) -> Size {
    Size { width, height }
}

impl Executor for Vulkan {
    type Screen = VulkanScreen;
    type Windows = ();
    fn windows() {}
    fn surface(_: &(), window: Layer) -> Result<Layer, String> {
        Ok(window)
    }
    fn for_window(
        window: Layer,
        pixels: [u32; 2],
        seed: Option<Seed>,
    ) -> Result<Result<Self::Screen, (String, Layer)>, String> {
        VulkanWith::<BuildManifest>::for_window(window, pixels, seed)
    }
    fn offscreen(pixels: [u32; 2]) -> Result<Gpu<Self::Screen>, String> {
        VulkanWith::<BuildManifest>::offscreen(pixels)
    }
    fn timed_offscreen(pixels: [u32; 2]) -> Result<Gpu<Self::Screen>, String> {
        VulkanWith::<BuildManifest>::timed_offscreen(pixels)
    }
}

impl<M: Manifest> Executor for VulkanWith<M> {
    type Screen = VulkanScreen<M>;
    type Windows = ();
    fn windows() {}
    fn surface(_: &(), window: Layer) -> Result<Layer, String> {
        Ok(window)
    }
    fn for_window(
        window: Layer,
        pixels: [u32; 2],
        _: Option<Seed>,
    ) -> Result<Result<Self::Screen, (String, Layer)>, String> {
        Ok(alone(&Here::<M>::window(&window), Some(window), pixels)
            .map_err(|(why, window)| (why, window.expect("the window given"))))
    }
    fn offscreen(pixels: [u32; 2]) -> Result<Gpu<Self::Screen>, String> {
        let here = Here::<M>::offscreen(false);
        Ok(Gpu::on(alone(&here, None, pixels).map_err(|e| e.0)?, None))
    }
    fn timed_offscreen(pixels: [u32; 2]) -> Result<Gpu<Self::Screen>, String> {
        let here = Here::<M>::offscreen(true);
        Ok(Gpu::on(alone(&here, None, pixels).map_err(|e| e.0)?, None))
    }
}
