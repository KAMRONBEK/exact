//! Clipboard transfer for native Windows controls (LLP 1197 D2).
#[path = "clipboard_data.rs"]
pub(crate) mod data;
use windows::core::{Error, Owned, Result};
use windows::Win32::{
    Foundation::*,
    System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT},
};

#[cfg(any(feature = "text-drag", feature = "drops", feature = "field-drop"))]
pub(crate) const DRAG_BYTES: usize = 64 * 1024;

#[cfg(any(feature = "text-drag", feature = "drops", feature = "field-drop"))]
pub(crate) fn drag_format() -> windows::Win32::System::Com::FORMATETC {
    use windows::Win32::System::Com::*;
    FORMATETC {
        cfFormat: CF_UNICODETEXT.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}

const TEXT: u32 = CF_UNICODETEXT.0 as u32;
#[cfg(feature = "clipboard-paste")]
use data::MAX_UNITS;

struct Clipboard;
impl Clipboard {
    fn open(hwnd: HWND) -> Result<Self> {
        unsafe { OpenClipboard(Some(hwnd))? };
        Ok(Self)
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

pub(crate) unsafe fn locked<T>(
    block: HGLOBAL,
    use_data: impl FnOnce(*mut u16) -> Result<T>,
) -> Result<T> {
    let data = GlobalLock(block);
    if data.is_null() {
        return Err(Error::from_thread());
    }
    let result = use_data(data.cast());
    // Releasing the last lock returns zero with ERROR_SUCCESS.
    SetLastError(ERROR_SUCCESS);
    if GlobalUnlock(block).is_err() && GetLastError() != ERROR_SUCCESS {
        return Err(Error::from_thread());
    }
    result
}

/// Copy Unicode text, including the case where a chunk ends between CR and LF.
/// The caller owns the window and decides whether the input may write.
pub fn write<'a>(hwnd: HWND, chunks: impl Iterator<Item = &'a str> + Clone) -> Result<()> {
    publish(hwnd, [(TEXT, unicode(chunks)?)], || true)
}

fn publish(
    hwnd: HWND,
    blocks: impl IntoIterator<Item = (u32, Owned<HGLOBAL>)>,
    current: impl FnOnce() -> bool,
) -> Result<()> {
    unsafe {
        // Finish allocation and conversion before disturbing the clipboard.
        let _clipboard = Clipboard::open(hwnd)?;
        if !current() {
            return Err(ERROR_CANCELLED.to_hresult().into());
        }
        EmptyClipboard()?;
        for (format, block) in blocks {
            SetClipboardData(format, Some(HANDLE(block.0)))?;
            std::mem::forget(block);
        }
        Ok(())
    }
}

pub(crate) fn unicode<'a>(chunks: impl Iterator<Item = &'a str> + Clone) -> Result<Owned<HGLOBAL>> {
    let size = data::unicode_size(chunks.clone()).map_err(|_| E_INVALIDARG)?;
    unicode_block(chunks, size)
}

fn unicode_block<'a>(chunks: impl Iterator<Item = &'a str>, size: usize) -> Result<Owned<HGLOBAL>> {
    unsafe {
        let block = Owned::new(GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, size * 2)?);
        locked(*block, |data| {
            // Leave the final zero from GlobalAlloc as the terminator.
            let mut dest = std::slice::from_raw_parts_mut(data, size - 1).iter_mut();
            for unit in data::lf(chunks.flat_map(str::encode_utf16)) {
                if unit == 0 {
                    return Err(E_INVALIDARG.into());
                }
                if unit == 10 {
                    *dest.next().ok_or(E_INVALIDARG)? = 13;
                }
                *dest.next().ok_or(E_INVALIDARG)? = unit;
            }
            if dest.len() != 0 {
                return Err(E_INVALIDARG.into());
            }
            Ok(())
        })?;
        Ok(block)
    }
}

#[cfg(feature = "clipboard-paste")]
pub fn has_text() -> bool {
    unsafe { IsClipboardFormatAvailable(TEXT).is_ok() }
}

#[cfg(feature = "clipboard-paste")]
pub fn paste(hwnd: HWND, multiline: bool) -> Result<Option<String>> {
    let text = unsafe {
        let _clipboard = Clipboard::open(hwnd)?;
        if !has_text() {
            return Ok(None);
        }
        let block = HGLOBAL(GetClipboardData(TEXT)?.0);
        decode(block, multiline, MAX_UNITS)?
    };
    Ok((!text.is_empty()).then_some(text))
}

/// Everything that a field's `paste` can report, read while no other app can copy.
#[cfg(feature = "forms")]
pub fn copied(hwnd: HWND, html: bool) -> Result<Option<crate::field::Copied>> {
    unsafe {
        let _clipboard = Clipboard::open(hwnd)?;
        if !has_text() {
            return Ok(None);
        }
        let text = decode(HGLOBAL(GetClipboardData(TEXT)?.0), true, MAX_UNITS)?;
        let html = if html { formatted() } else { None };
        Ok(Some(crate::field::Copied { text, html }))
    }
}

/// The clipboard must be open.
#[cfg(feature = "forms")]
unsafe fn formatted() -> Option<String> {
    let format = RegisterClipboardFormatW(windows::core::w!("HTML Format"));
    let block = HGLOBAL(GetClipboardData(format).ok()?.0);
    let size = GlobalSize(block);
    let fragment = locked(block, |data| {
        let bytes = std::slice::from_raw_parts(data.cast::<u8>(), size);
        Ok(data::html_fragment(bytes).map(str::to_owned))
    });
    fragment.ok().flatten()
}

#[cfg(feature = "clipboard-paste")]
unsafe fn decode(block: HGLOBAL, multiline: bool, units: usize) -> Result<String> {
    // GlobalSize includes any padding beyond the text terminator.
    let size = (GlobalSize(block) / 2).min(units);
    if size == 0 {
        return Err(E_INVALIDARG.into());
    }
    locked(block, |data| {
        let data = std::slice::from_raw_parts(data, size);
        data::decode(data, multiline, usize::MAX).map_err(|_| E_INVALIDARG.into())
    })
}

#[cfg(any(feature = "drops", feature = "field-drop"))]
pub(crate) unsafe fn dropped(block: HGLOBAL) -> Result<String> {
    // Each LF can arrive as a CRLF pair. Include the terminator.
    let text = decode(block, true, 2 * DRAG_BYTES + 1)?;
    if text.is_empty() || text.len() > DRAG_BYTES {
        return Err(E_INVALIDARG.into());
    }
    Ok(text)
}

#[cfg(feature = "fields")]
pub fn replacement(
    hwnd: HWND,
    store: &exact_windows_editor::tsf::Store,
    command: u32,
    multiline: bool,
) -> Result<Option<String>> {
    use windows::Win32::UI::WindowsAndMessaging::*;
    store.stop_group();
    if command == WM_PASTE {
        return paste(hwnd, multiline);
    }
    if store.selection().is_empty() {
        return Ok(None);
    }
    if command == WM_CLEAR {
        return Ok(Some(String::new()));
    }
    write(hwnd, store.selected_rope()?.chunks())?;
    Ok((command == WM_CUT).then(String::new))
}

#[cfg(any(
    feature = "clipboard-image",
    feature = "clipboard-read-image",
    feature = "clipboard-read-text",
    feature = "clipboard-rich",
    feature = "clipboard-rgba"
))]
const INTERVAL: windows_sys::core::PCWSTR = windows_sys::core::w!("ExactCopyInterval");

#[cfg(any(
    feature = "clipboard-image",
    feature = "clipboard-read-image",
    feature = "clipboard-read-text",
    feature = "clipboard-rich",
    feature = "clipboard-rgba"
))]
fn interval(window: HWND) -> usize {
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetPropW(window.0, INTERVAL) as usize }
}

/// Invalidate copies and pastes even when the same window regains focus during decoding.
#[cfg(any(
    feature = "clipboard-image",
    feature = "clipboard-read-image",
    feature = "clipboard-read-text",
    feature = "clipboard-rich",
    feature = "clipboard-rgba"
))]
pub fn lost_focus(window: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::SetPropW;
    let next = interval(window).wrapping_add(1);
    unsafe { SetPropW(window.0, INTERVAL, next as _) };
}

#[cfg(any(feature = "clipboard-image", feature = "clipboard-rgba"))]
fn bitmap(width: u32, height: u32, rgba: &[u8]) -> Result<Owned<HGLOBAL>> {
    use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
    let len = rgba.len();
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width as i32,
        biHeight: height as i32,
        biPlanes: 1,
        biBitCount: 32,
        biSizeImage: len as u32,
        ..Default::default()
    };
    unsafe {
        let block = Owned::new(GlobalAlloc(GMEM_MOVEABLE, size_of_val(&header) + len)?);
        locked(*block, |data| {
            let start = data.cast::<BITMAPINFOHEADER>();
            start.write(header);
            let pixels = std::slice::from_raw_parts_mut(start.add(1).cast::<u8>(), len);
            // Windows can fail to synthesize CF_BITMAP from a top-down DIB.
            let stride = width as usize * 4;
            for (out, row) in pixels
                .chunks_exact_mut(stride)
                .zip(rgba.rchunks_exact(stride))
            {
                for (dest, pixel) in out.chunks_exact_mut(4).zip(row.chunks_exact(4)) {
                    // BI_RGB has no alpha. Composite on the white page of a plain editor.
                    let white = |v: u8| 255 - ((255 - v as u16) * pixel[3] as u16 / 255) as u8;
                    dest.copy_from_slice(&[white(pixel[2]), white(pixel[1]), white(pixel[0]), 0]);
                }
            }
            Ok(())
        })?;
        Ok(block)
    }
}

#[cfg(feature = "clipboard-rgba")]
pub fn write_rgba(
    context: &crate::modules::Context,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> std::result::Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let window = crate::app_window().ok_or("No app window")?;
    copy_rgba(HWND(window), width, height, rgba, || {
        !context.cancelled() && unsafe { GetForegroundWindow() } == window
    })
}

#[cfg(feature = "clipboard-rgba")]
pub fn copy_rgba(
    window: HWND,
    width: u32,
    height: u32,
    rgba: &[u8],
    live: impl Fn() -> bool,
) -> std::result::Result<(), String> {
    use windows::Win32::System::Ole::CF_DIB;
    let count = u64::from(width) * u64::from(height);
    if !(1..=64_000_000).contains(&count) {
        return Err("RGBA dimensions must give 1 to 64000000 pixels".into());
    }
    if rgba.len() != count as usize * 4 {
        return Err(format!(
            "RGBA length must be {} bytes for {width} × {height}",
            count * 4
        ));
    }
    let focus = interval(window);
    let sequence = unsafe { GetClipboardSequenceNumber() };
    if !live() {
        return Err("write_rgba requires the active window".into());
    }
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    let copy = || -> Result<()> {
        let format = unsafe { RegisterClipboardFormatW(windows::core::w!("PNG")) };
        if format == 0 {
            return Err(Error::from_thread());
        }
        let png = unsafe {
            let block = Owned::new(GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len())?);
            locked(*block, |data| {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), data.cast(), bytes.len());
                Ok(())
            })?;
            block
        };
        drop(bytes);
        let dib = bitmap(width, height, rgba)?;
        publish(window, [(format, png), (CF_DIB.0.into(), dib)], || {
            live()
                && focus == interval(window)
                && sequence == unsafe { GetClipboardSequenceNumber() }
        })
    };
    copy().map_err(|e| e.to_string())
}

#[cfg(any(
    feature = "clipboard-image",
    feature = "clipboard-read-image",
    feature = "clipboard-read-text",
    feature = "clipboard-rich",
    feature = "clipboard-kinds"
))]
pub struct ClipboardService {
    #[cfg(any(feature = "clipboard-image", feature = "clipboard-read-image"))]
    art: std::sync::Arc<crate::Artwork>,
    #[cfg(any(feature = "clipboard-read-image", feature = "clipboard-read-text"))]
    reader: data::Reader,
}

#[cfg(any(
    feature = "clipboard-image",
    feature = "clipboard-read-image",
    feature = "clipboard-read-text",
    feature = "clipboard-rich",
    feature = "clipboard-kinds"
))]
impl ClipboardService {
    pub fn new(
        #[cfg(any(feature = "clipboard-image", feature = "clipboard-read-image"))]
        art: std::sync::Arc<crate::Artwork>,
    ) -> Self {
        Self {
            #[cfg(any(feature = "clipboard-image", feature = "clipboard-read-image"))]
            art,
            #[cfg(any(feature = "clipboard-read-image", feature = "clipboard-read-text"))]
            reader: Default::default(),
        }
    }
}

#[cfg(any(
    feature = "clipboard-image",
    feature = "clipboard-read-image",
    feature = "clipboard-read-text",
    feature = "clipboard-rich",
    feature = "clipboard-kinds"
))]
impl crate::modules::Service for ClipboardService {
    fn invoke(
        &mut self,
        context: &crate::modules::Context,
        operation: &str,
        _args: &crate::modules::Fields,
    ) -> std::result::Result<crate::modules::Json, String> {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
        #[cfg(feature = "clipboard-kinds")]
        if operation == exact_core_plan::clipboard_identity::CHANGES {
            return kinds::follow(context.sender()?);
        }
        let Some(window) = crate::app_window() else {
            #[cfg(any(feature = "clipboard-read-image", feature = "clipboard-read-text"))]
            return Err(data::no_window(operation).into());
            #[cfg(not(any(feature = "clipboard-read-image", feature = "clipboard-read-text")))]
            return Err("No app window".into());
        };
        let _live = || !context.cancelled() && unsafe { GetForegroundWindow() } == window;
        match operation {
            #[cfg(feature = "clipboard-read-text")]
            exact_core_plan::clipboard_identity::READ_TEXT => self.read_text(HWND(window), _live),
            #[cfg(feature = "clipboard-rich")]
            exact_core_plan::clipboard_identity::WRITE_HTML
            | exact_core_plan::clipboard_identity::WRITE_URL => {
                self.rich(HWND(window), operation, _args, _live)
            }
            #[cfg(feature = "clipboard-read-image")]
            exact_core_plan::clipboard_identity::READ_IMAGE => self.read(HWND(window), _live),
            #[cfg(feature = "clipboard-image")]
            exact_core_plan::clipboard_identity::WRITE_IMAGE => {
                use crate::modules::Json;
                let source = _args
                    .get("source")
                    .and_then(Json::as_str)
                    .ok_or("UNREADABLE_SOURCE")?;
                self.copy(HWND(window), source, _live)?;
                Ok(Json::Null)
            }
            _ => Err(format!("Unknown clipboard operation {operation}")),
        }
    }
}

#[cfg(feature = "clipboard-image")]
impl ClipboardService {
    fn file(&self, source: &str, limit: u64) -> std::result::Result<Vec<u8>, &'static str> {
        use std::io::Read;
        #[cfg(feature = "clipboard-read-image")]
        if exact_linux_api::pasted::names(source) {
            return self
                .art
                .pasted
                .read(source, limit + 1)
                .ok_or("UNREADABLE_SOURCE");
        }
        let folder = self.art.folder.as_ref().ok_or("UNREADABLE_SOURCE")?;
        let input = exact_fs::open_data_file(folder, source).map_err(|_| "UNREADABLE_SOURCE")?;
        let mut file = Vec::new();
        input
            .take(limit + 1)
            .read_to_end(&mut file)
            .map_err(|_| "UNREADABLE_SOURCE")?;
        Ok(file)
    }

    pub fn copy(
        &self,
        window: HWND,
        source: &str,
        live: impl Fn() -> bool,
    ) -> std::result::Result<(), String> {
        use windows::Win32::System::Ole::CF_DIB;
        const LIMIT: u64 = 64 << 20;
        let focus = interval(window);
        let sequence = unsafe { GetClipboardSequenceNumber() };
        if !live() {
            return Err("writeImage requires the active window".into());
        }
        let file;
        let bytes = if let Some(picture) = self.art.pictures.get(source.trim_start_matches("./")) {
            picture
        } else {
            file = self.file(source, LIMIT)?;
            &file
        };
        if bytes.len() as u64 > LIMIT {
            return Err("PAYLOAD_TOO_LARGE".into());
        }
        let picture = exact_linux_api::copied_raster(bytes)?;
        let block =
            bitmap(picture.width, picture.height, &picture.rgba).map_err(|e| e.to_string())?;
        if !live() || focus != interval(window) {
            return Err("writeImage requires the active window".into());
        }
        publish(window, [(CF_DIB.0.into(), block)], || {
            live()
                && focus == interval(window)
                && sequence == unsafe { GetClipboardSequenceNumber() }
        })
        .map_err(|e| e.to_string())
    }
}

#[cfg(feature = "clipboard-read-image")]
fn offered(sequence: u32, format: u32) -> crate::paste::Offer {
    use crate::paste::{LARGE, UNAVAILABLE};
    let _clipboard = Clipboard::open(HWND::default()).map_err(|_| UNAVAILABLE)?;
    crate::paste::while_open(
        sequence,
        || unsafe { GetClipboardSequenceNumber() },
        || unsafe {
            let Ok(handle) = GetClipboardData(format) else {
                return Ok(None);
            };
            let block = HGLOBAL(handle.0);
            let size = GlobalSize(block);
            if size > exact_pkg_clipboard::MAX_CLIPBOARD_BYTES {
                return Err(LARGE);
            }
            let bytes = locked(block, |data| {
                Ok(std::slice::from_raw_parts(data.cast::<u8>(), size).to_vec())
            });
            Ok(bytes.ok())
        },
    )
}

#[cfg(feature = "clipboard-read-image")]
impl ClipboardService {
    pub fn read(
        &mut self,
        window: HWND,
        live: impl Fn() -> bool,
    ) -> std::result::Result<crate::modules::Json, String> {
        use std::time::Duration;
        use windows::core::w;
        use windows::Win32::System::Ole::{CF_DIB, CF_DIBV5};
        const WAIT: Duration = Duration::from_secs(5);
        let focus = interval(window);
        let active = || live() && interval(window) == focus;
        let sequence = unsafe { GetClipboardSequenceNumber() };
        let formats = [
            w!("PNG"),
            w!("image/png"),
            w!("JPEG"),
            w!("image/jpeg"),
            w!("WebP"),
            w!("image/webp"),
        ];
        let encoded = formats
            .into_iter()
            .map(|name| (unsafe { RegisterClipboardFormatW(name) }, false));
        let bitmaps = [CF_DIBV5, CF_DIB].map(|kind| (kind.0.into(), true));
        let available = encoded.chain(bitmaps).filter(|&(format, _)| {
            format != 0 && unsafe { IsClipboardFormatAvailable(format) }.is_ok()
        });
        crate::paste::read(
            &self.art,
            active,
            sequence,
            available,
            |sequence, format| self.reader.within(WAIT, move || offered(sequence, format)),
        )
        .map_err(String::from)
    }
}

#[cfg(feature = "clipboard-read-text")]
impl ClipboardService {
    pub fn read_text(
        &mut self,
        window: HWND,
        live: impl Fn() -> bool,
    ) -> std::result::Result<crate::modules::Json, String> {
        use data::UNAVAILABLE;
        use exact_core_plan::clipboard_identity::MAX_READ_BYTES;
        let focus = interval(window);
        let active = || live() && interval(window) == focus;
        let denied = "PermissionDenied: Paste needs the active window";
        if !active() {
            return Err(denied.into());
        }
        let sequence = unsafe { GetClipboardSequenceNumber() };
        let text = self
            .reader
            .within(std::time::Duration::from_secs(5), move || unsafe {
                let _clipboard = Clipboard::open(HWND::default()).map_err(|_| UNAVAILABLE)?;
                if sequence != GetClipboardSequenceNumber() {
                    return Err(UNAVAILABLE);
                }
                if !has_text() {
                    return Ok(None);
                }
                let block = HGLOBAL(GetClipboardData(TEXT).map_err(|_| UNAVAILABLE)?.0);
                let size = (GlobalSize(block) / 2).min(data::read_units(MAX_READ_BYTES));
                locked(block, |data| {
                    let units = std::slice::from_raw_parts(data, size);
                    Ok(data::decode(units, true, MAX_READ_BYTES))
                })
                .map_err(|_| UNAVAILABLE)?
                .map(|text| (!text.is_empty()).then_some(text))
            })?;
        if !active() {
            return Err(denied.into());
        }
        Ok(serde_json::json!({"text":text}))
    }
}

#[cfg(feature = "clipboard-rich")]
impl ClipboardService {
    pub fn rich(
        &self,
        window: HWND,
        operation: &str,
        args: &crate::modules::Fields,
        live: impl Fn() -> bool,
    ) -> std::result::Result<crate::modules::Json, String> {
        use crate::modules::Json;
        use windows::core::w;
        let focus = interval(window);
        let sequence = unsafe { GetClipboardSequenceNumber() };
        if !live() {
            return Err(format!("{operation} requires the active window"));
        }
        let field = |name| args.get(name).and_then(Json::as_str);
        let link = operation == exact_core_plan::clipboard_identity::WRITE_URL;
        let (html, text) = if link {
            let url = field("url").unwrap_or_default();
            (
                exact_pkg_clipboard::link_html(url, field("title"))?,
                url.to_owned(),
            )
        } else {
            let (html, text) =
                exact_pkg_clipboard::rich_html(field("html").unwrap_or_default(), field("text"))
                    .map_err(|e| e.code())?;
            (Some(html), text)
        };
        let chunks = std::iter::once(text.as_str());
        let size = data::unicode_size(chunks.clone())?;
        let formatted = html
            .as_deref()
            .map(|fragment| data::html_format(fragment, exact_pkg_clipboard::MAX_CLIPBOARD_BYTES))
            .transpose()?;
        let register = |name| {
            let format = unsafe { RegisterClipboardFormatW(name) };
            if format == 0 {
                Err(Error::from_thread())
            } else {
                Ok(format)
            }
        };
        let copy = || -> Result<()> {
            let mut blocks = Vec::new();
            if link {
                blocks.push((
                    register(w!("UniformResourceLocatorW"))?,
                    unicode_block(chunks.clone(), size)?,
                ));
            }
            if let Some(bytes) = formatted {
                let block = unsafe {
                    let block = Owned::new(GlobalAlloc(GMEM_MOVEABLE, bytes.len())?);
                    locked(*block, |data| {
                        std::ptr::copy_nonoverlapping(bytes.as_ptr(), data.cast(), bytes.len());
                        Ok(())
                    })?;
                    block
                };
                blocks.push((register(w!("HTML Format"))?, block));
            }
            blocks.push((TEXT, unicode_block(chunks, size)?));
            publish(window, blocks, || {
                live()
                    && focus == interval(window)
                    && sequence == unsafe { GetClipboardSequenceNumber() }
            })
        };
        copy().map_err(|e| {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                format!("{operation} cancelled because the active window or clipboard changed")
            } else {
                e.to_string()
            }
        })?;
        Ok(if link { Json::Null } else { html.into() })
    }
}

#[cfg(feature = "clipboard-kinds")]
#[path = "clipboard_listener.rs"]
mod listener;

#[cfg(feature = "clipboard-kinds")]
pub mod kinds {
    use crate::modules::{Json, Sender};
    use windows::core::w;
    use windows::Win32::{
        System::{
            DataExchange::*,
            Ole::{CF_BITMAP, CF_DIB, CF_DIBV5, CF_HDROP},
        },
        UI::WindowsAndMessaging::*,
    };

    pub fn snapshot() -> Json {
        let has = |format| format != 0 && unsafe { IsClipboardFormatAvailable(format) }.is_ok();
        let named = |name| has(unsafe { RegisterClipboardFormatW(name) });
        let image = [CF_DIB, CF_DIBV5, CF_BITMAP]
            .iter()
            .any(|f| has(u32::from(f.0)))
            || [
                w!("PNG"),
                w!("image/png"),
                w!("JPEG"),
                w!("image/jpeg"),
                w!("WebP"),
                w!("image/webp"),
            ]
            .into_iter()
            .any(named);
        serde_json::json!({
            "text": has(super::TEXT),
            "url": has(CF_HDROP.0.into()) || named(w!("UniformResourceLocatorW")) || named(w!("UniformResourceLocator")),
            "html": named(w!("HTML Format")),
            "image": image,
        })
    }

    pub(crate) use super::listener::activated;

    pub(super) fn follow(sender: Sender<Json>) -> Result<Json, String> {
        std::thread::Builder::new()
            .spawn(move || {
                if let Err(error) = unsafe { listen(&sender) } {
                    sender.fail(&error.to_string());
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Json::Null)
    }

    unsafe fn listen(sender: &Sender<Json>) -> windows::core::Result<()> {
        let mut last = None;
        super::listener::listen(
            |wake| sender.on_close(wake),
            || sender.closed(),
            |_| {
                let active = crate::app_window().is_some_and(|app| GetForegroundWindow().0 == app);
                super::data::changed(&mut last, active, snapshot)
                    .is_none_or(|value| sender.send(value.clone()).is_ok())
            },
        )
    }
}
