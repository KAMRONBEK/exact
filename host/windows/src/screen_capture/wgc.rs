//! Windows.Graphics.Capture stills for targeted displays, regions, windows,
//! and cursor-inclusive captures (LLP 1178 D3).
#![cfg(any(windows, test))]

use exact_painted::screen_capture::{selection, Failure};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

#[cfg(windows)]
pub(crate) const WGC_FRAME_TIMEOUT: Duration = Duration::from_secs(2);
const WGC_WAIT_SLICE: Duration = Duration::from_millis(50);

// Win32 / COM HRESULT constants mapped to DOMException names.
pub(crate) const E_INVALIDARG_HR: i32 = 0x8007_0057u32 as i32;
pub(crate) const E_HANDLE_HR: i32 = 0x8007_0006u32 as i32;
pub(crate) const ERROR_INVALID_WINDOW_HANDLE_HR: i32 = 0x8007_0578u32 as i32;
pub(crate) const ERROR_INVALID_MONITOR_HANDLE_HR: i32 = 0x8007_05B5u32 as i32;
pub(crate) const E_NOINTERFACE_HR: i32 = 0x8000_4002u32 as i32;
pub(crate) const REGDB_E_CLASSNOTREG_HR: i32 = 0x8004_0154u32 as i32;

/// Map a `CreateForWindow` / `CreateForMonitor` HRESULT to the package's DOMException.
pub(crate) fn classify_create_error(hresult: i32, detail: &str) -> Failure {
    match hresult {
        E_INVALIDARG_HR
        | E_HANDLE_HR
        | ERROR_INVALID_WINDOW_HANDLE_HR
        | ERROR_INVALID_MONITOR_HANDLE_HR => selection::missing(),
        E_NOINTERFACE_HR | REGDB_E_CLASSNOTREG_HR => (
            "NotSupportedError",
            format!("Windows.Graphics.Capture unavailable: {detail}"),
        ),
        _ => ("EncodingError", detail.to_owned()),
    }
}

/// Maximum 2D texture dimension in D3D11 (`D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION`).
pub(crate) const D3D11_MAX_TEXTURE_DIM: u32 = 16384;

fn ext_inside_window(window_rect: [i32; 4], ext_bounds: [i32; 4]) -> bool {
    ext_bounds[0] >= window_rect[0]
        && ext_bounds[1] >= window_rect[1]
        && ext_bounds[2] <= window_rect[2]
        && ext_bounds[3] <= window_rect[3]
}

/// Frame-pool texture dimensions for capturing a live window from its Win32
/// `window_rect` (`GetWindowRect`) and `ext_bounds`
/// (`DWMWA_EXTENDED_FRAME_BOUNDS`).
///
/// `GraphicsCaptureItem::Size` is a creation-time snapshot that stays stale
/// after a window resizes or changes DPI; sizing the pool from live Win32
/// bounds keeps the texture large enough whether `frame.ContentSize()`
/// reports `ext_bounds` or `window_rect` (with invisible DWM shadow padding).
pub(crate) fn window_pool_size(
    window_rect: [i32; 4],
    ext_bounds: [i32; 4],
) -> Result<(u32, u32), Failure> {
    let ext = super::dimensions(ext_bounds)?;
    if let Ok(win) = super::dimensions(window_rect) {
        if ext_inside_window(window_rect, ext_bounds)
            && win.0 <= D3D11_MAX_TEXTURE_DIM
            && win.1 <= D3D11_MAX_TEXTURE_DIM
        {
            return Ok(win);
        }
    }
    Ok(ext)
}

/// Resolve the physical sub-rectangle `[x, y, width, height]` inside a WGC
/// window texture of `content` pixels that corresponds to `ext_bounds`
/// (`DWMWA_EXTENDED_FRAME_BOUNDS`). Handles both visual-frame surfaces
/// (`content == ext_bounds`) and surfaces padded by invisible DWM resize
/// borders (`content == window_rect`).
pub(crate) fn window_texture_crop(
    window_rect: [i32; 4],
    ext_bounds: [i32; 4],
    content: (u32, u32),
) -> Result<[u32; 4], Failure> {
    let ext = super::dimensions(ext_bounds)?;
    if content == ext {
        return Ok([0, 0, ext.0, ext.1]);
    }
    if let Ok(win) = super::dimensions(window_rect) {
        if content == win && ext_inside_window(window_rect, ext_bounds) {
            let dx = (ext_bounds[0] - window_rect[0]) as u32;
            let dy = (ext_bounds[1] - window_rect[1]) as u32;
            return Ok([dx, dy, ext.0, ext.1]);
        }
    }
    Err(("EncodingError", "window moved during capture".into()))
}

/// Validate a monitor capture frame's `content` size against the snapshotted
/// monitor dimensions and requested `[x, y, width, height]` crop.
pub(crate) fn monitor_texture_crop(
    crop: [u32; 4],
    expected_monitor: (u32, u32),
    content: (u32, u32),
) -> Result<[u32; 4], Failure> {
    if content != expected_monitor {
        return Err(selection::missing());
    }
    let [x, y, w, h] = crop;
    let right = x.checked_add(w).ok_or_else(selection::missing)?;
    let bottom = y.checked_add(h).ok_or_else(selection::missing)?;
    if w == 0 || h == 0 || right > content.0 || bottom > content.1 {
        return Err(selection::missing());
    }
    Ok(crop)
}

/// Copy `width x height` top-down `BGRA8` rows with D3D11 stride `row_pitch`
/// into tightly packed `RGBA8` pixels. Monitor captures force opaque alpha;
/// window captures preserve premultiplied alpha (`preserve_alpha = true`).
pub(crate) fn bgra_rows_to_rgba(
    src: &[u8],
    row_pitch: usize,
    width: u32,
    height: u32,
    preserve_alpha: bool,
) -> Result<Vec<u8>, Failure> {
    let (w, h) = (width as usize, height as usize);
    let row_bytes = w
        .checked_mul(4)
        .filter(|&n| n > 0)
        .ok_or_else(|| ("EncodingError", "empty capture texture".into()))?;
    if h == 0 || row_pitch < row_bytes {
        return Err(("EncodingError", "invalid D3D11 staging row pitch".into()));
    }
    let needed = (h - 1)
        .checked_mul(row_pitch)
        .and_then(|n| n.checked_add(row_bytes))
        .ok_or_else(|| ("EncodingError", "capture texture size overflow".into()))?;
    if src.len() < needed {
        return Err((
            "EncodingError",
            "mapped D3D11 staging buffer too small".into(),
        ));
    }
    let mut out = vec![0u8; row_bytes * h];
    for row in 0..h {
        let s = row * row_pitch;
        let d = row * row_bytes;
        let dst = &mut out[d..d + row_bytes];
        dst.copy_from_slice(&src[s..s + row_bytes]);
        if preserve_alpha {
            super::rgba_premultiplied(dst);
        } else {
            super::rgba(dst);
        }
    }
    Ok(out)
}

struct SignalState<F> {
    frame: Option<F>,
    taken: bool,
    closed: bool,
    cancelled: bool,
}

/// Shared signal coordinating `GraphicsCaptureItem::Closed`,
/// `Direct3D11CaptureFramePool::FrameArrived`, and request cancellation.
pub(crate) struct WgcSignal<F> {
    state: Mutex<SignalState<F>>,
    wake: Condvar,
}

impl<F> WgcSignal<F> {
    pub(crate) fn new() -> Self {
        Self {
            state: Mutex::new(SignalState {
                frame: None,
                taken: false,
                closed: false,
                cancelled: false,
            }),
            wake: Condvar::new(),
        }
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).closed
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .cancelled
    }

    pub(crate) fn mark_closed(&self) {
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        g.closed = true;
        self.wake.notify_all();
    }

    pub(crate) fn cancel(&self) {
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        g.cancelled = true;
        self.wake.notify_all();
    }

    /// Store the first arriving frame; returns `Some(frame)` back to the caller
    /// to close immediately if a frame was already accepted or the wait ended.
    pub(crate) fn deliver_frame(&self, frame: F) -> Option<F> {
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !g.taken && g.frame.is_none() && !g.closed && !g.cancelled {
            g.frame = Some(frame);
            self.wake.notify_all();
            None
        } else {
            Some(frame)
        }
    }

    /// Block until a frame arrives, the source closes, the request cancels, or
    /// `timeout` elapses.
    pub(crate) fn wait(&self, timeout: Duration) -> Result<F, Failure> {
        let deadline = Instant::now() + timeout;
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if g.closed {
                return Err(selection::missing());
            }
            if g.cancelled {
                return Err(("AbortError", "capture cancelled".into()));
            }
            if let Some(frame) = g.frame.take() {
                g.taken = true;
                return Ok(frame);
            }
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return Err((
                    "EncodingError",
                    "timed out waiting for capture frame".into(),
                ));
            };
            let slice = remaining.min(WGC_WAIT_SLICE);
            let (next, _) = self
                .wake
                .wait_timeout(g, slice)
                .unwrap_or_else(|e| e.into_inner());
            g = next;
        }
    }
}

/// Upper bound on concurrent capture signals observing one `GraphicsCaptureItem`.
pub(crate) const ITEM_WAITERS_MAX: usize = 64;

/// Shared `GraphicsCaptureItem::Closed` state decoupled from per-capture
/// `WgcSignal` instances so one retained `BoundItem` safely serves multiple
/// captures and wakes all active waiters immediately when its source closes.
pub(crate) struct ItemClosed<F> {
    state: Mutex<(bool, Vec<Weak<WgcSignal<F>>>)>,
}

impl<F> ItemClosed<F> {
    pub(crate) fn new() -> Self {
        Self {
            state: Mutex::new((false, Vec::new())),
        }
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).0
    }

    pub(crate) fn mark_closed(&self) {
        let waiters = {
            let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
            g.0 = true;
            std::mem::take(&mut g.1)
        };
        for weak in waiters {
            if let Some(sig) = weak.upgrade() {
                sig.mark_closed();
            }
        }
    }

    pub(crate) fn new_signal(&self) -> Result<Arc<WgcSignal<F>>, Failure> {
        let sig = Arc::new(WgcSignal::new());
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if g.0 {
            sig.mark_closed();
            return Ok(sig);
        }
        g.1.retain(|w| w.strong_count() != 0);
        if g.1.len() >= ITEM_WAITERS_MAX {
            return Err((
                "QuotaExceededError",
                "too many concurrent captures for one capture source".into(),
            ));
        }
        g.1.push(Arc::downgrade(&sig));
        debug_assert!(g.1.len() <= ITEM_WAITERS_MAX);
        Ok(sig)
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod native {
    use super::*;
    use windows::{
        Foundation::TypedEventHandler,
        Graphics::{
            Capture::{
                Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem,
                GraphicsCaptureSession,
            },
            DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
            SizeInt32,
        },
        Win32::{
            Foundation::{HMODULE, HWND},
            Graphics::{
                Direct3D::{
                    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_0,
                    D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
                },
                Direct3D11::{
                    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
                    D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION,
                    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
                },
                Dxgi::{Common::DXGI_FORMAT_B8G8R8A8_UNORM, IDXGIDevice},
                Gdi::HMONITOR,
            },
            System::WinRT::{
                Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
                Graphics::Capture::IGraphicsCaptureItemInterop,
            },
        },
    };
    use windows_core::{IInspectable, Interface};

    pub(crate) type CaptureSignal = WgcSignal<Direct3D11CaptureFrame>;

    /// A `GraphicsCaptureItem` bound to one monitor or window, observing
    /// `Closed` across its lifetime so reused OS handles cannot capture a
    /// replacement window.
    pub(crate) struct BoundItem {
        item: GraphicsCaptureItem,
        closed: Arc<ItemClosed<Direct3D11CaptureFrame>>,
        closed_token: i64,
    }

    impl BoundItem {
        fn check_supported() -> Result<(), Failure> {
            exact_painted::com::ensure_mta()
                .map_err(|hr| ("EncodingError", format!("CoIncrementMTAUsage: {hr}")))?;
            match GraphicsCaptureSession::IsSupported() {
                Ok(true) => Ok(()),
                Ok(false) => Err((
                    "NotSupportedError",
                    "Windows.Graphics.Capture is not supported on this system".into(),
                )),
                Err(err) => Err(classify_create_error(err.code().0, &err.to_string())),
            }
        }

        fn interop() -> Result<IGraphicsCaptureItemInterop, Failure> {
            Self::check_supported()?;
            windows_core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
                .map_err(|err| classify_create_error(err.code().0, &err.to_string()))
        }

        fn wrap(item: GraphicsCaptureItem) -> Result<Arc<Self>, Failure> {
            let sz = item
                .Size()
                .map_err(|err| classify_create_error(err.code().0, &err.to_string()))?;
            if sz.Width <= 0 || sz.Height <= 0 {
                return Err(selection::missing());
            }
            let closed = Arc::new(ItemClosed::new());
            let closed_cb = closed.clone();
            let handler =
                TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new(move |_, _| {
                    closed_cb.mark_closed();
                    Ok(())
                });
            let closed_token = item.Closed(&handler).map_err(|err| {
                (
                    "EncodingError",
                    format!("GraphicsCaptureItem.Closed: {err}"),
                )
            })?;
            Ok(Arc::new(Self {
                item,
                closed,
                closed_token,
            }))
        }

        pub(crate) fn for_monitor(hmonitor: isize) -> Result<Arc<Self>, Failure> {
            let _dpi = crate::screen_capture::os::Dpi::new();
            if hmonitor == 0 {
                return Err(selection::missing());
            }
            let interop = Self::interop()?;
            let item: GraphicsCaptureItem =
                unsafe { interop.CreateForMonitor(HMONITOR(hmonitor as *mut core::ffi::c_void)) }
                    .map_err(|err| classify_create_error(err.code().0, &err.to_string()))?;
            Self::wrap(item)
        }

        pub(crate) fn for_window(hwnd: isize) -> Result<Arc<Self>, Failure> {
            let _dpi = crate::screen_capture::os::Dpi::new();
            if hwnd == 0 {
                return Err(selection::missing());
            }
            let interop = Self::interop()?;
            let item: GraphicsCaptureItem =
                unsafe { interop.CreateForWindow(HWND(hwnd as *mut core::ffi::c_void)) }
                    .map_err(|err| classify_create_error(err.code().0, &err.to_string()))?;
            Self::wrap(item)
        }

        pub(crate) fn current_size(&self) -> Result<(u32, u32), Failure> {
            let _dpi = crate::screen_capture::os::Dpi::new();
            if self.closed.is_closed() {
                return Err(selection::missing());
            }
            let sz = self
                .item
                .Size()
                .map_err(|err| classify_create_error(err.code().0, &err.to_string()))?;
            if sz.Width <= 0 || sz.Height <= 0 {
                return Err(selection::missing());
            }
            Ok((sz.Width as u32, sz.Height as u32))
        }

        pub(crate) fn is_closed(&self) -> bool {
            self.closed.is_closed()
        }

        pub(crate) fn new_signal(&self) -> Result<Arc<CaptureSignal>, Failure> {
            self.closed.new_signal()
        }

        /// Capture one frame via `Direct3D11CaptureFramePool::CreateFreeThreaded`
        /// and copy only the sub-rectangle selected by `resolve_crop(content_size)`.
        pub(crate) fn capture_frame(
            &self,
            signal: &Arc<CaptureSignal>,
            pool_size: (u32, u32),
            resolve_crop: impl FnOnce((u32, u32)) -> Result<[u32; 4], Failure>,
            cursor: bool,
            preserve_alpha: bool,
        ) -> Result<Vec<u8>, Failure> {
            let _dpi = crate::screen_capture::os::Dpi::new();
            if self.closed.is_closed() || signal.is_closed() {
                return Err(selection::missing());
            }
            if signal.is_cancelled() {
                return Err(("AbortError", "capture cancelled".into()));
            }
            Self::check_supported()?;
            let (device, context, winrt_device) = create_d3d11_device()?;
            let pool_size = SizeInt32 {
                Width: i32::try_from(pool_size.0)
                    .map_err(|_| ("QuotaExceededError", "capture width exceeds limit".into()))?,
                Height: i32::try_from(pool_size.1)
                    .map_err(|_| ("QuotaExceededError", "capture height exceeds limit".into()))?,
            };
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &winrt_device,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                1,
                pool_size,
            )
            .map_err(|err| ("EncodingError", format!("CreateFreeThreaded: {err}")))?;
            let frame_sig = signal.clone();
            let arrived = TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(
                move |sender, _| {
                    if let Some(pool) = sender.as_ref() {
                        if let Ok(frame) = pool.TryGetNextFrame() {
                            if let Some(extra) = frame_sig.deliver_frame(frame) {
                                let _ = extra.Close();
                            }
                        }
                    }
                    Ok(())
                },
            );
            let frame_token = pool
                .FrameArrived(&arrived)
                .map_err(|err| ("EncodingError", format!("FrameArrived: {err}")))?;
            let session = match pool.CreateCaptureSession(&self.item) {
                Ok(session) => session,
                Err(err) => {
                    let _ = pool.RemoveFrameArrived(frame_token);
                    let _ = pool.Close();
                    return Err(classify_create_error(err.code().0, &err.to_string()));
                }
            };
            let _session_guard = SessionGuard {
                pool: &pool,
                session: &session,
                frame_token,
            };
            // WGC defaults to cursor visible; both true and false must take effect.
            if let Err(err) = session.SetIsCursorCaptureEnabled(cursor) {
                return Err(classify_create_error(
                    err.code().0,
                    &format!("SetIsCursorCaptureEnabled: {err}"),
                ));
            }
            // Best-effort border suppression on Windows 11 when policy permits.
            let _ = session.SetIsBorderRequired(false);
            session
                .StartCapture()
                .map_err(|err| classify_create_error(err.code().0, &err.to_string()))?;

            let frame = signal.wait(WGC_FRAME_TIMEOUT)?;
            let _frame_guard = FrameGuard(&frame);
            if self.closed.is_closed() || signal.is_closed() {
                return Err(selection::missing());
            }
            let content_sz = frame
                .ContentSize()
                .map_err(|err| ("EncodingError", format!("ContentSize: {err}")))?;
            if content_sz.Width <= 0 || content_sz.Height <= 0 {
                return Err(selection::missing());
            }
            let content = (content_sz.Width as u32, content_sz.Height as u32);
            let [cx, cy, cw, ch] = resolve_crop(content)?;

            let surface = frame
                .Surface()
                .map_err(|err| ("EncodingError", format!("frame.Surface: {err}")))?;
            let access: IDirect3DDxgiInterfaceAccess = surface.cast().map_err(|err| {
                (
                    "EncodingError",
                    format!("IDirect3DDxgiInterfaceAccess: {err}"),
                )
            })?;
            let texture: ID3D11Texture2D = unsafe { access.GetInterface() }.map_err(|err| {
                (
                    "EncodingError",
                    format!("GetInterface(ID3D11Texture2D): {err}"),
                )
            })?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            unsafe { texture.GetDesc(&mut desc) };
            let right = cx
                .checked_add(cw)
                .ok_or_else(|| ("EncodingError", "capture crop overflow".into()))?;
            let bottom = cy
                .checked_add(ch)
                .ok_or_else(|| ("EncodingError", "capture crop overflow".into()))?;
            if right > desc.Width || bottom > desc.Height {
                return Err(("EncodingError", "capture texture smaller than crop".into()));
            }
            if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
                return Err((
                    "EncodingError",
                    format!("unexpected WGC texture format {:?}", desc.Format),
                ));
            }

            let mut staging_desc = desc;
            staging_desc.Width = cw;
            staging_desc.Height = ch;
            staging_desc.MipLevels = 1;
            staging_desc.ArraySize = 1;
            staging_desc.Usage = D3D11_USAGE_STAGING;
            staging_desc.BindFlags = 0;
            staging_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            staging_desc.MiscFlags = 0;

            let mut staging = None;
            unsafe { device.CreateTexture2D(&staging_desc, None, Some(&mut staging)) }
                .map_err(|err| ("EncodingError", format!("CreateTexture2D(staging): {err}")))?;
            let staging =
                staging.ok_or_else(|| ("EncodingError", "CreateTexture2D returned null".into()))?;

            let region = D3D11_BOX {
                left: cx,
                top: cy,
                front: 0,
                right,
                bottom,
                back: 1,
            };
            unsafe {
                context.CopySubresourceRegion(&staging, 0, 0, 0, 0, &texture, 0, Some(&region));
            }
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            unsafe { context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)) }
                .map_err(|err| ("EncodingError", format!("Map(staging): {err}")))?;
            let _unmap = UnmapGuard {
                context: &context,
                staging: &staging,
            };
            if mapped.pData.is_null() {
                return Err(("EncodingError", "Map returned null pointer".into()));
            }
            let pitch = mapped.RowPitch as usize;
            let total = (ch as usize)
                .checked_sub(1)
                .and_then(|r| r.checked_mul(pitch))
                .and_then(|n| n.checked_add((cw as usize).checked_mul(4)?))
                .ok_or_else(|| ("EncodingError", "staging buffer length overflow".into()))?;
            // SAFETY: `mapped.pData` stays valid until `_unmap` drops; `total`
            // covers `ch` rows of `cw * 4` bytes at stride `mapped.RowPitch`.
            let slice = unsafe { std::slice::from_raw_parts(mapped.pData.cast::<u8>(), total) };
            bgra_rows_to_rgba(slice, pitch, cw, ch, preserve_alpha)
        }
    }

    impl Drop for BoundItem {
        fn drop(&mut self) {
            let _ = self.item.RemoveClosed(self.closed_token);
        }
    }

    struct SessionGuard<'a> {
        pool: &'a Direct3D11CaptureFramePool,
        session: &'a GraphicsCaptureSession,
        frame_token: i64,
    }
    impl Drop for SessionGuard<'_> {
        fn drop(&mut self) {
            let _ = self.pool.RemoveFrameArrived(self.frame_token);
            let _ = self.session.Close();
            let _ = self.pool.Close();
        }
    }

    struct FrameGuard<'a>(&'a Direct3D11CaptureFrame);
    impl Drop for FrameGuard<'_> {
        fn drop(&mut self) {
            let _ = self.0.Close();
        }
    }

    struct UnmapGuard<'a> {
        context: &'a ID3D11DeviceContext,
        staging: &'a ID3D11Texture2D,
    }
    impl Drop for UnmapGuard<'_> {
        fn drop(&mut self) {
            unsafe { self.context.Unmap(self.staging, 0) };
        }
    }

    fn create_d3d11_device() -> Result<(ID3D11Device, ID3D11DeviceContext, IDirect3DDevice), Failure>
    {
        let levels = [
            D3D_FEATURE_LEVEL_11_1,
            D3D_FEATURE_LEVEL_11_0,
            D3D_FEATURE_LEVEL_10_1,
            D3D_FEATURE_LEVEL_10_0,
        ];
        let mut last_err = None;
        for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
            let mut device = None;
            let mut context = None;
            let res = unsafe {
                D3D11CreateDevice(
                    None,
                    driver,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
            };
            match (res, device, context) {
                (Ok(()), Some(dev), Some(ctx)) => {
                    let dxgi: IDXGIDevice = dev
                        .cast()
                        .map_err(|e| ("EncodingError", format!("IDXGIDevice: {e}")))?;
                    let inspectable = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }
                        .map_err(|e| {
                            (
                                "EncodingError",
                                format!("CreateDirect3D11DeviceFromDXGIDevice: {e}"),
                            )
                        })?;
                    let winrt: IDirect3DDevice = inspectable
                        .cast()
                        .map_err(|e| ("EncodingError", format!("IDirect3DDevice: {e}")))?;
                    return Ok((dev, ctx, winrt));
                }
                (Err(err), _, _) => last_err = Some(err.to_string()),
                _ => last_err = Some("D3D11CreateDevice returned null device".into()),
            }
        }
        Err((
            "EncodingError",
            format!(
                "D3D11CreateDevice: {}",
                last_err.unwrap_or_else(|| "failed".into())
            ),
        ))
    }
}

#[cfg(windows)]
pub(crate) use native::{BoundItem, CaptureSignal};
