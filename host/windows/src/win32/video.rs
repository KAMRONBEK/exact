//! The media worker owns both the decoder and the presentation resources.
//! The first frame wakes the window for `playing`. Only the worker copies frames.
#[path = "video_surface.rs"]
mod surface;

use super::{
    audio::{FrameRequest, Target},
    State,
};
use crate::win32::retained;
use display::Picture;
use std::sync::{mpsc, Arc, Mutex, Weak};
use windows::{
    core::{Error, IInspectable, Interface, Result},
    Foundation::TypedEventHandler,
    Graphics::DirectX::Direct3D11::IDirect3DSurface,
    Media::Playback::MediaPlayer,
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP},
            Direct3D11::*,
            Dxgi::{Common::*, IDXGISurface, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET},
        },
        System::WinRT::Direct3D11::CreateDirect3D11SurfaceFromDXGISurface,
    },
};

/// The most pixels of a video, and of a copy.
const PIXELS: u32 = 8_388_608;
const SIDE: u32 = 8192;

pub(super) fn attach(
    player: &MediaPlayer,
    load: u64,
    mailbox: Arc<Mutex<State>>,
    signal: Weak<mpsc::SyncSender<()>>,
    handle: usize,
    wake: Arc<impl Fn() + Send + Sync + 'static>,
) -> Result<Reader> {
    player.SetIsVideoFrameServerEnabled(true)?;
    player.SetIsMuted(true)?;
    player.VideoFrameAvailable(&TypedEventHandler::<MediaPlayer, IInspectable>::new(
        move |sender, _| {
            let mut state = mailbox.lock().unwrap();
            let playing = if state.load == load && state.awaiting_frame {
                drop(state);
                let position = sender
                    .as_ref()
                    .and_then(|p| p.PlaybackSession().ok()?.Position().ok());
                state = mailbox.lock().unwrap();
                position.is_some_and(|t| state.playing(load, t.Duration))
            } else {
                false
            };
            let paused = state.arrived(load);
            let copy = state.joined
                || state.target != Target::Hidden && (paused || state.wants_frame(load));
            drop(state);
            if playing {
                wake();
            }
            if copy {
                if let Some(tx) = signal.upgrade() {
                    let _ = tx.try_send(());
                }
            }
            Ok(())
        },
    ))?;
    Ok(Reader {
        handle,
        ..Reader::default()
    })
}

#[derive(Default)]
pub(super) struct Reader {
    handle: usize,
    surface: Option<surface::Surface>,
    readback: Option<Readback>,
    composition_failed: bool,
    /// Seek and decoder frame last copied by this worker.
    copied: Option<(u64, u64)>,
    #[cfg(test)]
    inspect: Option<Box<dyn FnMut(&surface::Surface) -> Result<()>>>,
}

impl Reader {
    pub(super) fn hold(&mut self, load: u64, shared: &Mutex<State>, wake: &dyn Fn()) -> Result<()> {
        let mut state = shared.lock().unwrap();
        if state.load != load {
            return Ok(());
        }
        state.begin_still(load);
        let target = state.target;
        let epoch = state.epoch();
        drop(state);
        if let Some(surface) = &mut self.surface {
            if let Target::Visual(area, grid) = target {
                return surface.show(area, grid, false);
            }
            // The decoder may already be blank. Keep the displayed buffer
            // for the painter when the visual is hidden or covered.
            let picture = surface.picture(1);
            self.surface = None;
            if picture.is_ok_and(|p| shared.lock().unwrap().still(load, epoch, p)) {
                wake();
            }
        }
        Ok(())
    }

    pub(super) fn show(
        &mut self,
        player: &MediaPlayer,
        load: u64,
        shared: &Mutex<State>,
        wake: &dyn Fn(),
    ) -> Result<()> {
        let mut state = shared.lock().unwrap();
        if state.target == Target::Hidden {
            drop(state);
            self.surface = None;
            return Ok(());
        }
        let Some(request) = state.frame_request(load) else {
            return Ok(());
        };
        let frame = (request.epoch, state.frames);
        let fresh = self.copied != Some(frame);
        let still = state.begin_still(load).is_some();
        drop(state);

        if let (Target::Visual(area, grid), false) = (request.target, self.composition_failed) {
            let result = retained::submit(
                &mut self.surface,
                || surface::Surface::open(self.handle, dimensions(player)?),
                |surface| {
                    let copy = fresh || !surface.presented();
                    if copy {
                        if !shared.lock().unwrap().accepts(request) {
                            return Ok(());
                        }
                        surface.copy(player)?;
                        #[cfg(test)]
                        if let Some(inspect) = &mut self.inspect {
                            inspect(surface)?;
                        }
                    }
                    if !shared.lock().unwrap().accepts(request) {
                        return Ok(());
                    }
                    // The window needs the mailbox and must not wait for the display.
                    let first = !surface.presented();
                    surface.show(area, grid, copy)?;
                    self.copied = Some(frame);
                    if first {
                        self.readback = None;
                        // The painter can also hold a picture of the load before this one.
                        if shared.lock().unwrap().surfaced(load) {
                            wake();
                        }
                    }
                    Ok(())
                },
                lost,
            );
            if result.is_ok() {
                return Ok(());
            }
            // Keep the decoder running if this load cannot use composition.
            self.composition_failed = true;
        }

        if !fresh && !still && self.readback.is_some() {
            return Ok(());
        }
        // The surface covers the box until the painter has its picture.
        let result = self.read(player, request, frame, shared, wake);
        self.surface = None;
        result
    }

    /// The last frame of a finished clip, at the size of its box.
    pub(super) fn last(&mut self, player: &MediaPlayer, shared: &Mutex<State>) -> Option<Picture> {
        let room = Some(shared.lock().unwrap().room).filter(|r| r.0 != 0 && r.1 != 0);
        copy(&mut self.readback, player, room).ok()
    }

    fn read(
        &mut self,
        player: &MediaPlayer,
        request: FrameRequest,
        frame: (u64, u64),
        shared: &Mutex<State>,
        wake: &dyn Fn(),
    ) -> Result<()> {
        if !shared.lock().unwrap().accepts(request) {
            return Ok(());
        }
        let result = copy(&mut self.readback, player, request.paused);
        let mut state = shared.lock().unwrap();
        if !state.accepts(request) {
            return Ok(());
        }
        // Keep the previous still if the decoder cannot supply a new one.
        let ready = if request.paused.is_some() {
            result.is_ok_and(|picture| state.still(request.load, Some(request.epoch), picture))
        } else {
            state.frame(request.load, result?)
        };
        if ready {
            self.copied = Some(frame);
            drop(state);
            wake();
        }
        Ok(())
    }
}

fn lost(error: &Error) -> bool {
    matches!(
        error.code(),
        DXGI_ERROR_DEVICE_REMOVED | DXGI_ERROR_DEVICE_RESET
    )
}

fn device(driver: D3D_DRIVER_TYPE) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let mut device = None;
    let mut context = None;
    // SAFETY: request both interfaces on the default adapter. MediaPlayer
    // may also submit work to the immediate context during a copy.
    unsafe {
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let context = context.ok_or_else(Error::empty)?;
        let _ = context
            .cast::<ID3D11Multithread>()?
            .SetMultithreadProtected(true);
        Ok((device.ok_or_else(Error::empty)?, context))
    }
}

fn copy_frame(player: &MediaPlayer, surface: IDXGISurface) -> Result<()> {
    // SAFETY: the texture and its DXGI surface live through the copy.
    let target: IDirect3DSurface =
        unsafe { CreateDirect3D11SurfaceFromDXGISurface(&surface)? }.cast()?;
    player.CopyFrameToVideoSurface(&target)
}

/// The size of the video's own frames.
pub(super) fn dimensions(player: &MediaPlayer) -> Result<(u32, u32)> {
    let session = player.PlaybackSession()?;
    let w = session.NaturalVideoWidth()?;
    let h = session.NaturalVideoHeight()?;
    checked_size(w, h)
}

pub(super) fn checked_size(w: u32, h: u32) -> Result<(u32, u32)> {
    if w == 0 || h == 0 || w > SIDE || h > SIDE || w * h > PIXELS {
        return Err(Error::empty());
    }
    Ok((w, h))
}

/// The largest size of the same shape that `room` holds, up to `most` times as large.
fn fit((w, h): (u32, u32), room: (u32, u32), most: f64) -> (u32, u32) {
    let scale = (f64::from(room.0) / f64::from(w))
        .min(f64::from(room.1) / f64::from(h))
        .min(most);
    let side = |n| ((f64::from(n) * scale).round() as u32).max(1);
    (side(w), side(h))
}

fn copy(
    slot: &mut Option<Readback>,
    player: &MediaPlayer,
    paused: Option<(u32, u32)>,
) -> Result<Picture> {
    let size = dimensions(player)?;
    let size = match paused {
        Some(room) => {
            let side = f64::from(SIDE) / f64::from(size.0.max(size.1));
            let most = (f64::from(PIXELS) / f64::from(size.0 * size.1)).sqrt();
            fit(size, room, most.min(side))
        }
        None => fit(size, (960, 540), 1.),
    };
    // The device stays when only the size changes, and goes with a copy that failed.
    let last = match slot.take() {
        Some(last) if (last.width, last.height) == size => last,
        Some(last) => Readback::open(last.context, size, None)?,
        None => Readback::open(context()?, size, None)?,
    };
    let picture = last.read(player)?;
    *slot = Some(last);
    Ok(picture)
}

fn context() -> Result<ID3D11DeviceContext> {
    device(D3D_DRIVER_TYPE_HARDWARE)
        .or_else(|_| device(D3D_DRIVER_TYPE_WARP))
        .map(|(_, context)| context)
}

struct Readback {
    context: ID3D11DeviceContext,
    target: ID3D11Texture2D,
    staging: ID3D11Texture2D,
    width: u32,
    height: u32,
}

impl Readback {
    fn open(
        context: ID3D11DeviceContext,
        (width, height): (u32, u32),
        buffer: Option<ID3D11Texture2D>,
    ) -> Result<Self> {
        // SAFETY: the context belongs to a live device.
        let device = unsafe { context.GetDevice()? };
        let texture = |desc: D3D11_TEXTURE2D_DESC| {
            let mut output = None;
            // SAFETY: the descriptor is complete and there is no initial data.
            unsafe {
                device.CreateTexture2D(&desc, None, Some(&mut output))?;
            }
            output.ok_or_else(Error::empty)
        };
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
            ..Default::default()
        };
        let target = match buffer {
            Some(buffer) => buffer,
            None => texture(desc)?,
        };
        let staging = texture(D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..desc
        })?;
        Ok(Self {
            context,
            target,
            staging,
            width,
            height,
        })
    }

    fn read(&self, player: &MediaPlayer) -> Result<Picture> {
        copy_frame(player, self.target.cast()?)?;
        self.pixels()
    }

    fn pixels(&self) -> Result<Picture> {
        let mut pixels = Vec::with_capacity((self.width * self.height) as usize);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: textures have the same dimensions and format. Map a single
        // readable subresource and consume each row before unmapping it.
        unsafe {
            self.context.CopyResource(&self.staging, &self.target);
            self.context
                .Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            for y in 0..self.height as usize {
                let ptr = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize);
                let row = std::slice::from_raw_parts(ptr.cast::<[u8; 4]>(), self.width as usize);
                pixels.extend(
                    row.iter()
                        .map(|&[b, g, r, _]| u32::from_be_bytes([r, g, b, 255])),
                );
            }
            self.context.Unmap(&self.staging, 0);
        }
        Ok(Picture {
            width: self.width,
            height: self.height,
            pixels,
        })
    }
}
