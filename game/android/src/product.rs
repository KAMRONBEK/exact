//! The shell's product over a library's games (LLP 1183.014 N1, N5, N11): it
//! chooses a registered game, opens its saves and the renderer, and on
//! the shell's frame thread carries each batch to the mount and turns it. The
//! library that registers it (`libexact_surface.so`) supplies the two native
//! calls it needs; this crate holds no unsafe code.

use crate::host::{AndroidFrameHost, PlatformClocks};
use crate::hosted::{chosen, Registered};
use crate::keys::android_keycode_to_physical;
use crate::pump::{Lease, Pump};
#[cfg(debug_assertions)]
use crate::readings::DevelopmentReadings;
use crate::save::AtomicSaveWriter;
use crate::vulkan::{select_capabilities, Owner, VulkanSurface, CAPABILITIES};
use crate::MobileAudioController;
use exact_android_shell::android::{Boot, NativeWindow, Product};
use exact_android_shell::{FrameHandle, OsTextCallbacks};
use exact_game_host::{AudioPull, MobileAudioStream, OsTextBridge, Refusal};
use exact_game_hosted::DeviceEvent;
use exact_game_mount::{channel, FrameExecutor, Launch, Mount};
use exact_gpu_vulkan::{AndroidWindow, SurfacePlatform, VulkanAdapter, VulkanFrameExecutor};
use std::ffi::CString;
use std::io::Read;
use std::marker::PhantomData;
use std::sync::{Arc, Mutex};

/// What a library registers: its games, the first when the intent names none,
/// and its native calls.
pub trait Library {
    #[cfg(feature = "gles-fallback")]
    /// Digest of the OpenGL ES bundle and the Android renderer log callback.
    const GLES: Option<(Option<&'static str>, fn(&str))> = None;
    #[cfg(feature = "models")]
    /// Only a single-game library can reserve model places.
    const PLACES: Option<crate::Places> = None;
    const GAMES: &'static [Registered];
    /// The view's window as the executor takes it: one more owned reference.
    fn window(owner: &Owner) -> AndroidWindow;
    /// The platform's API level, which chooses the memory trim mapping (N8).
    fn api_level() -> u32;
    /// Opens the platform low-latency audio output stream (`AAudio`, LLP 1227 D3).
    /// Returns `Ok(None)` when the host supplies no OS audio driver.
    fn open_audio(
        _pull: Arc<dyn AudioPull>,
        _wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Option<Box<dyn MobileAudioStream>>, Refusal> {
        Ok(None)
    }
}

struct ShellOsTextBridge(OsTextCallbacks);

impl OsTextBridge for ShellOsTextBridge {
    fn backend_name(&self) -> &'static str {
        "AndroidCanvas"
    }

    fn shape_line(&self, text: &str, size_px: f32, bold: bool) -> Option<Vec<u8>> {
        (self.0.shape_line)(text, size_px, bold)
    }

    fn rasterize_glyph(&self, face_index: u32, gid: u16, size_px: f32) -> Option<Vec<u8>> {
        (self.0.rasterize_glyph)(face_index, gid, size_px)
    }
}

/// The shell's product over a library's games.
pub struct Hosted<L>(PhantomData<L>);

impl<L: Library> Product for Hosted<L> {
    fn run(boot: Boot, frame: &mut FrameHandle<NativeWindow>) -> Result<(), String> {
        run::<L>(boot, frame).map_err(|Refusal(why)| why)
    }

    fn claims_key(code: i32) -> bool {
        android_keycode_to_physical(code).is_some()
    }
}

/// The game's baked shader bundle, an asset of the package (N11).
fn bundle(boot: &Boot, game: &str) -> Result<Vec<u8>, Refusal> {
    let name = format!("{game}.shaders");
    let path = CString::new(name.clone()).unwrap();
    let mut asset = boot.assets().open(&path).ok_or_else(|| {
        Refusal(format!(
            "the package has no asset {name}; fix: package the game's baked shaders"
        ))
    })?;
    let mut bytes = Vec::new();
    asset
        .read_to_end(&mut bytes)
        .map_err(|e| Refusal(format!("read the asset {name} failed: {e}")))?;
    Ok(bytes)
}

/// The game's optional baked multi-family asset bundle (`<game>.assets`, LLP 1226.001 D3).
fn asset_bundle(boot: &Boot, game: &str) -> Result<Option<Vec<u8>>, Refusal> {
    let name = format!("{game}.assets");
    let path = CString::new(name.clone()).unwrap();
    let Some(mut asset) = boot.assets().open(&path) else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    asset
        .read_to_end(&mut bytes)
        .map_err(|e| Refusal(format!("read the asset {name} failed: {e}")))?;
    Ok(Some(bytes))
}

fn run<L: Library>(boot: Boot, frame: &mut FrameHandle<NativeWindow>) -> Result<(), Refusal> {
    #[cfg(feature = "models")]
    crate::hosted::check_places(L::GAMES.len(), L::PLACES.is_some())?;
    let game = chosen(L::GAMES, boot.game.as_deref())?;
    #[cfg(not(feature = "gles-fallback"))]
    let shaders = bundle(&boot, game.name)?;
    let supported = VulkanAdapter::select(CAPABILITIES, Some(SurfacePlatform::Android))
        .map(|a| a.supported_capabilities())
        .unwrap_or(CAPABILITIES);
    let optional = select_capabilities(supported);
    let opened = exact_game_host::negotiate_capabilities(CAPABILITIES, optional, |caps| {
        let mut executor = VulkanFrameExecutor::android(caps, false);
        let device = executor.recover(None, 1)?;
        Ok((executor, device))
    });
    #[cfg(feature = "gles-fallback")]
    if let Some((pin, log)) = L::GLES {
        if let Some((executor, device)) = gles::fallback(&opened, log)? {
            let mut game = *game;
            game.bundle_sha256 = pin;
            let shaders = bundle(&boot, &format!("{}.gles", game.name))?;
            return drive::<L, _, _, _>(
                boot,
                frame,
                &game,
                shaders,
                (executor, device, GlesSurface::new(L::window), CAPABILITIES),
            );
        }
    }
    let ((executor, device), caps) = opened.map_err(Refusal)?;
    #[cfg(feature = "gles-fallback")]
    let shaders = bundle(&boot, game.name)?;
    drive::<L, _, _, _>(
        boot,
        frame,
        game,
        shaders,
        (executor, device, VulkanSurface::new(L::window), caps),
    )
}

fn drive<
    L: Library,
    D: exact_gpu_device::Device,
    E: FrameExecutor<D>,
    S: crate::AndroidSurfaceOps<D, Window = Lease<Owner>>,
>(
    boot: Boot,
    frame: &mut FrameHandle<NativeWindow>,
    game: &Registered,
    bundle: Vec<u8>,
    (executor, device, surface, granted_caps): (E, D, S, exact_gpu_device::Capabilities),
) -> Result<(), Refusal> {
    let assets = if game.hosted_with_assets.is_some() {
        asset_bundle(&boot, game.name)?
    } else {
        None
    };
    let (saves, mounted) = AtomicSaveWriter::open_mount(&boot.files_dir, game.name)?;
    let (mut handle, notices) = channel::<DeviceEvent, Lease<Owner>>();
    let mut pump = Pump::new(L::api_level());
    if mounted.kept.is_some() {
        pump = pump.restoring();
    }
    let wake = pump.shell_wake(notices.wake());
    frame.register_wake(wake.clone());
    boot.posts.set_wake(wake.clone());
    let audio_wake = wake;
    let Some((window, facts, at)) = pump.await_window(frame)? else {
        return Ok(());
    };
    let host = AndroidFrameHost::new(
        executor,
        surface,
        PlatformClocks,
        boot.clock,
        saves,
        mounted.mount_id,
    );
    // A development build reads each frame and the ticks the launch asked
    // for, and writes what it read when the loop returns (N14).
    let install_haptics =
        |world: &mut exact_game_hosted::HostedWorld,
         inbox: Option<exact_android_shell::HapticInbox>| {
            if let Some(inbox) = inbox {
                world.set_haptic_sink(move |cues| {
                    let mapped: Vec<exact_android_shell::HapticCue> = cues
                        .iter()
                        .map(|c| exact_android_shell::HapticCue {
                            kind: c.kind,
                            intensity: c.intensity,
                            sharpness: c.sharpness,
                        })
                        .collect();
                    inbox.push_batch(&mapped);
                });
            }
        };
    let haptics_inbox = boot.haptics.clone();
    let shake = Arc::clone(&boot.shake);
    let os_text_bridge: Option<Arc<dyn OsTextBridge>> = boot
        .os_text
        .clone()
        .map(|cb| Arc::new(ShellOsTextBridge(cb)) as Arc<dyn OsTextBridge>);
    let audio_slot: Arc<Mutex<Option<Arc<dyn AudioPull>>>> = Arc::default();
    let capture_audio = Arc::clone(&audio_slot);
    #[cfg(debug_assertions)]
    let readings = DevelopmentReadings::requested(&boot.files_dir, game.name)?;
    #[cfg(feature = "models")]
    let mut models = None;
    #[cfg(feature = "models")]
    let model_wake = notices.wake();
    #[cfg(feature = "models")]
    let pictures = host.model_pictures();
    #[cfg(debug_assertions)]
    let dev_prepare = readings.prepare();
    #[cfg(debug_assertions)]
    let frames = Some(readings.frames());
    #[cfg(not(debug_assertions))]
    let frames = None;
    let make = game.try_make_with_assets(
        Some(&bundle),
        assets.as_deref(),
        granted_caps,
        frames,
        |world| {
            #[cfg(feature = "models")]
            if let Some(places) = L::PLACES {
                models = Some(world.reserve_model_pictures(places, model_wake, Some(pictures))?);
            }
            #[cfg(debug_assertions)]
            dev_prepare(world);
            install_haptics(world, haptics_inbox);
            world.set_shake(move |wanted| shake(wanted));
            if let Some(bridge) = os_text_bridge {
                world.set_os_text_bridge(bridge);
            }
            if let Some(pull) = world.audio_output() {
                *capture_audio.lock().unwrap_or_else(|e| e.into_inner()) = Some(pull);
            }
            Ok(())
        },
    );
    let launch = Launch {
        make,
        args: "{}",
        at,
        kept: mounted.kept.as_deref(),
        window,
        facts,
    };
    let Some(mut mount) = Mount::open(host, device, notices, launch)? else {
        return Ok(());
    };
    #[cfg(feature = "models")]
    let retry = models.map(|worker| crate::publish_models(&boot.models, worker));
    // P9: silent worlds leave `audio_slot` as `None` and never open AAudio.
    let mut audio = audio_slot
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .map(|pull| {
            let wake = Arc::clone(&audio_wake);
            MobileAudioController::new(pull, move |p| L::open_audio(p, Arc::clone(&wake)))
        });
    let report = boot.report.clone();
    let ran = pump.drive_loop(
        &mut mount,
        frame,
        &mut handle,
        |_| report(Ok(())),
        &boot.posts,
        boot.record.as_deref(),
        audio.as_mut(),
        || {
            #[cfg(feature = "models")]
            if let Some(retry) = &retry {
                retry();
            }
        },
    );
    #[cfg(debug_assertions)]
    let ran = ran.and(readings.write(&boot.files_dir, game.name));
    ran
}

#[cfg(feature = "gles-fallback")]
pub use gles::GlesSurface;

#[cfg(feature = "gles-fallback")]
mod gles {
    use super::*;
    use crate::SURFACE;
    use exact_game_mount::Closure;
    use exact_gpu_device::SurfaceId;
    use exact_gpu_gles::{GlesDevice, GlesFrameExecutor};

    pub(super) fn fallback<T>(
        vulkan: &Result<T, String>,
        log: impl Fn(&str),
    ) -> Result<Option<(GlesFrameExecutor, GlesDevice)>, Refusal> {
        let Err(why) = vulkan else {
            log("Vulkan");
            return Ok(None);
        };
        let mut executor = GlesFrameExecutor::default();
        let device = executor.recover(None, 1).map_err(|error| {
            let message = format!("Vulkan unavailable ({why}), OpenGL ES unavailable ({error})");
            log(&message);
            Refusal(message)
        })?;
        log(&format!(
            "OpenGL ES on {} (Vulkan unavailable: {why})",
            device.adapter()
        ));
        Ok(Some((executor, device)))
    }

    #[test]
    fn gles_only_opens_after_a_vulkan_refusal() {
        let messages = std::cell::RefCell::new(Vec::new());
        let log = |message: &str| messages.borrow_mut().push(message.to_owned());
        assert!(fallback(&Ok(()), log).unwrap().is_none());
        let refused = Err::<(), _>("missing Vulkan 1.1".to_owned());
        let (_, device) = fallback(&refused, log).unwrap().unwrap();
        assert_eq!(
            *messages.borrow(),
            [
                "Vulkan".to_owned(),
                format!(
                    "OpenGL ES on {} (Vulkan unavailable: missing Vulkan 1.1)",
                    device.adapter()
                ),
            ]
        );
    }

    pub struct GlesSurface {
        window: crate::WindowOf,
        pixels: Option<[u32; 2]>,
    }

    impl GlesSurface {
        pub fn new(window: crate::WindowOf) -> Self {
            Self {
                window,
                pixels: None,
            }
        }
    }

    fn window_end(detached: Option<Result<(), String>>, lost: bool) -> Result<Closure, Refusal> {
        // A failed resize can release the window and lose the context in the same call.
        match (lost, detached) {
            (true, _) => Ok(Closure::DeviceLost),
            (false, Some(Err(why))) => Err(Refusal(why)),
            (false, _) => Ok(Closure::Released),
        }
    }

    #[test]
    fn gles_window_end_reports_loss_even_if_resize_already_released_the_window() {
        assert_eq!(window_end(None, true).unwrap(), Closure::DeviceLost);
        let failure = || Some(Err("eglMakeCurrent".to_owned()));
        assert_eq!(window_end(failure(), true).unwrap(), Closure::DeviceLost);
        assert_eq!(
            window_end(failure(), false).unwrap_err().0,
            "eglMakeCurrent"
        );
    }

    impl crate::AndroidSurfaceOps<GlesDevice> for GlesSurface {
        type Window = Lease<Owner>;

        fn attach(
            &mut self,
            device: &mut GlesDevice,
            window: &Self::Window,
            pixels: [u32; 2],
        ) -> Result<SurfaceId, Refusal> {
            device
                .attach_window(SURFACE, (self.window)(window.owner()))
                .map_err(Refusal)?;
            self.pixels = Some(pixels);
            Ok(SURFACE)
        }

        fn resize(&mut self, device: &mut GlesDevice, pixels: [u32; 2]) -> Result<(), Refusal> {
            if device.is_lost() {
                self.close_lost(device);
                return Ok(());
            }
            if self.pixels == Some(pixels) || pixels.contains(&0) {
                return Ok(());
            }
            // Reconnecting releases the old window even if the new binding fails.
            self.pixels = None;
            match device.resize_window(SURFACE) {
                Ok(()) => self.pixels = Some(pixels),
                // The mount polls for DeviceLost after draining the notices.
                Err(_) if device.is_lost() => {}
                Err(why) => return Err(Refusal(why)),
            }
            Ok(())
        }

        fn fits(&mut self, device: &mut GlesDevice, _: [u32; 2]) -> bool {
            self.pixels.is_some() && !device.is_lost()
        }

        fn detach(&mut self, device: &mut GlesDevice) -> Result<Closure, Refusal> {
            let detached = self
                .pixels
                .take()
                .map(|_| device.detach_android_surface(SURFACE));
            window_end(detached, device.is_lost())
        }

        fn close_lost(&mut self, device: &mut GlesDevice) {
            if self.pixels.take().is_some() {
                // Detach releases the window even when the lost context cannot bind.
                let _ = device.detach_android_surface(SURFACE);
            }
        }
    }
}
