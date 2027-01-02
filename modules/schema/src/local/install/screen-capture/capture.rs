// Takes a still of all displays at one moment, when the app asks for it.
use super::{Snapshot, Still};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    os::windows::fs::OpenOptionsExt,
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::{BOOL, GUID},
    Win32::{
        Foundation::{GENERIC_WRITE, LPARAM, POINT, RECT},
        Graphics::{
            Gdi::*,
            GdiPlus::{
                GdipCreateBitmapFromScan0, GdipDisposeImage, GdipSaveImageToStream,
                GdiplusShutdown, GdiplusStartup, GdiplusStartupInput,
            },
        },
        Storage::FileSystem::{
            DELETE, FILE_ATTRIBUTE_TEMPORARY, FILE_FLAG_DELETE_ON_CLOSE, FILE_SHARE_DELETE,
            FILE_SHARE_READ,
        },
        UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*},
    },
};

/// GDI+ names its PNG encoder by this.
const PNG: GUID = GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);

/// `PixelFormat32bppRGB`: blue, green, red and one unused byte.
const BGRX: i32 = 0x22009;

/// Windows deletes each still when its last handle closes.
#[derive(Default)]
pub struct Provider {
    files: Vec<File>,
    calls: u32,
}

impl Provider {
    pub fn release(&mut self) -> bool {
        let held = !self.files.is_empty();
        self.files.clear();
        held
    }

    pub fn capture(&mut self, folder: &Path) -> Result<Snapshot, String> {
        let displays = unsafe { displays() };
        let edges = |edge: fn(&Display) -> i32| displays.iter().map(edge);
        let all = RECT {
            left: edges(|d| d.area.left).min().unwrap_or(0),
            top: edges(|d| d.area.top).min().unwrap_or(0),
            right: edges(|d| d.area.right).max().unwrap_or(0),
            bottom: edges(|d| d.area.bottom).max().unwrap_or(0),
        };
        // The pixels come before anything slow.
        let taken = unsafe { take(all) };
        self.files.clear();
        let (pixels, pointer) = taken?;
        // Losing power leaves the files of the last call behind.
        let kept = fs::create_dir_all(folder).and_then(|()| fs::read_dir(folder));
        for file in kept.map_err(|e| e.to_string())?.flatten() {
            let _ = fs::remove_file(file.path());
        }
        self.calls += 1;
        let names: Vec<_> = (0..displays.len())
            .map(|n| format!("{}-{n}.png", self.calls))
            .collect();
        let saved = |(display, name): (&Display, &String)| unsafe {
            pixels.save(display.area, &folder.join(name))
        };
        // The threads share one session of GDI+.
        let session = unsafe { start() }?;
        let files = std::thread::scope(|scope| {
            let saving = displays.iter().zip(&names);
            let saving: Vec<_> = saving.map(|one| scope.spawn(move || saved(one))).collect();
            let saved = saving.into_iter().map(|one| one.join().unwrap());
            saved.collect::<Result<_, String>>()
        });
        unsafe { GdiplusShutdown(session) };
        self.files = files?;
        let still = |(d, name): (Display, String)| Still {
            image: format!("app:/data/modules/screen-capture/{name}"),
            left: d.area.left.into(),
            top: d.area.top.into(),
            width: (d.area.right - d.area.left).into(),
            height: (d.area.bottom - d.area.top).into(),
            scale: d.scale,
            primary: d.primary,
        };
        Ok(Snapshot {
            left: all.left.into(),
            top: all.top.into(),
            width: (all.right - all.left).into(),
            height: (all.bottom - all.top).into(),
            pointer_x: pointer.x.into(),
            pointer_y: pointer.y.into(),
            displays: displays.into_iter().zip(names).map(still).collect(),
        })
    }
}

/// Start GDI+. `GdiplusShutdown` takes the answer.
unsafe fn start() -> Result<usize, String> {
    let input = GdiplusStartupInput {
        GdiplusVersion: 1,
        ..std::mem::zeroed()
    };
    let mut session = 0;
    match GdiplusStartup(&mut session, &input, null_mut()) {
        0 => Ok(session),
        status => Err(format!("GDI+ did not start (status {status}).")),
    }
}

/// Four bytes for each pixel in memory, from the top left of `area`.
struct Pixels {
    area: RECT,
    dc: HDC,
    bitmap: HBITMAP,
    /// Points into `bitmap`.
    bits: *mut u8,
}

/// The drawing has ended when `copy` returns. From then on the pixels are only read.
unsafe impl Sync for Pixels {}

impl Pixels {
    unsafe fn copy(from: HDC, area: RECT) -> Result<Self, String> {
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        (info.bmiHeader.biWidth, info.bmiHeader.biHeight) = (width, -height);
        (info.bmiHeader.biPlanes, info.bmiHeader.biBitCount) = (1, 32);
        let mut bits = null_mut();
        let dc = CreateCompatibleDC(from);
        let bitmap = CreateDIBSection(from, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let pixels = Self {
            area,
            dc,
            bitmap,
            bits: bits.cast(),
        };
        SelectObject(dc, bitmap);
        if bits.is_null()
            || BitBlt(
                dc,
                0,
                0,
                width,
                height,
                from,
                area.left,
                area.top,
                SRCCOPY | CAPTUREBLT,
            ) == 0
        {
            return Err("Windows gave no picture of the displays.".into());
        }
        GdiFlush();
        Ok(pixels)
    }

    /// Write one display to `path`. The file is deleted when the handle closes.
    unsafe fn save(&self, display: RECT, path: &Path) -> Result<File, String> {
        let row = (self.area.right - self.area.left) * 4;
        let (x, y) = (display.left - self.area.left, display.top - self.area.top);
        let first = self.bits.offset(y as isize * row as isize + x as isize * 4);
        let (width, height) = (display.right - display.left, display.bottom - display.top);
        let (mut image, mut size) = (null_mut(), 0);
        let mut stream = SHCreateMemStream(null(), 0);
        if stream.is_null() {
            return Err("Windows has no memory for a still.".into());
        }
        GdipCreateBitmapFromScan0(width, height, row, BGRX, first, &mut image);
        let status = GdipSaveImageToStream(image.cast(), stream, &PNG, null());
        GdipDisposeImage(image.cast());
        IStream_Size(stream, &mut size);
        IStream_Reset(stream);
        let mut png = vec![0; size as usize];
        let read = IStream_Read(stream, png.as_mut_ptr().cast(), size as u32);
        IUnknown_AtomicRelease(&mut stream);
        if status != 0 || read != 0 {
            return Err(format!(
                "Windows could not encode a still (GDI+ status {status})."
            ));
        }
        save_still(path, &png)
    }
}

fn save_still(path: &Path, png: &[u8]) -> Result<File, String> {
    let mut open = OpenOptions::new();
    open.create_new(true)
        .write(true)
        .access_mode(GENERIC_WRITE | DELETE)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
        .attributes(FILE_ATTRIBUTE_TEMPORARY)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE);
    let mut file = open.open(path).map_err(|e| e.to_string())?;
    file.write_all(png).map_err(|e| e.to_string())?;
    Ok(file)
}

impl Drop for Pixels {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            DeleteObject(self.bitmap);
        }
    }
}

struct Display {
    area: RECT,
    scale: f64,
    primary: bool,
}

/// The primary display first, and the others from left to right.
unsafe fn displays() -> Vec<Display> {
    unsafe extern "system" fn visit(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        let mut about: MONITORINFO = std::mem::zeroed();
        about.cbSize = size_of::<MONITORINFO>() as u32;
        let (mut dpi, mut same) = (96, 96);
        if GetMonitorInfoW(monitor, &mut about) != 0 {
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
            (*(list as *mut Vec<Display>)).push(Display {
                area: about.rcMonitor,
                scale: f64::from(dpi) / 96.,
                primary: about.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
        1
    }
    let mut list = Vec::<Display>::new();
    EnumDisplayMonitors(null_mut(), null(), Some(visit), &raw mut list as LPARAM);
    list.sort_by_key(|d| (!d.primary, d.area.left, d.area.top));
    list
}

/// Copy the rectangle around all displays, and read where the pointer is.
unsafe fn take(all: RECT) -> Result<(Pixels, POINT), String> {
    let mut pointer = std::mem::zeroed();
    if GetCursorPos(&mut pointer) == 0 {
        return Err("Windows did not say where the pointer is.".into());
    }
    let screen = GetDC(null_mut());
    let pixels = Pixels::copy(screen, all);
    ReleaseDC(null_mut(), screen);
    Ok((pixels?, pointer))
}
