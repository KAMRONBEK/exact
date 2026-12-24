//! Opt-in caption for a Win32 window presenting CPU frames (LLP 1197 D1).
use crate::caption::{Caption, Change};
use std::{
    cell::Cell,
    mem::size_of,
    panic::{catch_unwind, AssertUnwindSafe},
    rc::Rc,
    sync::Arc,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    UI::{
        Controls::{MARGINS, STATE_SYSTEM_INVISIBLE, STATE_SYSTEM_OFFSCREEN},
        HiDpi::*,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

/// A right-hand system caption. Coordinates match the client bitmap.
pub struct TitleBar {
    band: Cell<Band>,
    resizing: Cell<bool>,
    cutout: Cutout,
    draggable: Box<dyn Fn(i32, i32) -> bool>,
}

/// The client area under the system buttons, shared with the thread that presents frames.
#[derive(Clone, Default)]
pub struct Cutout(Arc<Caption>);

impl Cutout {
    /// Clear the area and keep later drawing out of it. Zero pixels in the
    /// extended glass let Windows draw its own buttons.
    ///
    /// # Safety
    /// Pass a live device context for the window's client area.
    pub unsafe fn clear(&self, dc: HDC) {
        let mut clip = RECT::default();
        GetClipBox(dc, &mut clip);
        // A partial paint need not reach the right edge of the window.
        let mut client = RECT::default();
        let hwnd = WindowFromDC(dc);
        let right = if !hwnd.is_null() && GetClientRect(hwnd, &mut client) != 0 {
            client.right
        } else {
            clip.right
        };
        let (left, height) = self.0.bounds(right);
        let height = height.min(clip.bottom);
        if height <= clip.top || clip.right <= left {
            return;
        }
        PatBlt(dc, left, 0, clip.right - left, height, BLACKNESS);
        ExcludeClipRect(dc, left, 0, clip.right, height);
    }

    /// Continue the page's colour behind the system buttons. Before Windows 11 a window can
    /// only choose a dark or a light frame.
    ///
    /// # Safety
    /// Pass the window that shows `frame` at `width` pixels.
    pub unsafe fn tint(&self, hwnd: HWND, frame: &display::Frame, width: u32) {
        self.update(hwnd, Change::Page(self.0.tint(frame, width)));
    }

    /// Return the caption to the system until the next painted frame.
    ///
    /// # Safety
    /// Pass the window that owns this cutout.
    pub unsafe fn reset_tint(&self, hwnd: HWND) {
        self.update(hwnd, Change::Page(0));
    }

    /// Set the scheme Windows uses when the page leaves the caption transparent.
    ///
    /// # Safety
    /// Pass the window that owns this cutout.
    pub unsafe fn set_dark(&self, hwnd: HWND, dark: bool) {
        self.update(hwnd, Change::Dark(dark));
    }

    unsafe fn refresh_contrast(&self, hwnd: HWND) {
        self.update(hwnd, Change::Contrast(crate::win32::high_contrast()));
    }

    unsafe fn update(&self, hwnd: HWND, change: Change) {
        self.0.update(change, |color, dark| {
            for (attribute, value) in [
                (DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(dark)),
                (DWMWA_CAPTION_COLOR, color.unwrap_or(DWMWA_COLOR_DEFAULT)),
            ] {
                DwmSetWindowAttribute(hwnd, attribute as u32, (&value as *const u32).cast(), 4);
            }
        });
    }

    unsafe fn extend(&self, hwnd: HWND, request: Option<(i32, i32)>) -> bool {
        let caption = captioned(hwnd).then(|| {
            let dpi = GetDpiForWindow(hwnd);
            border(dpi) + GetSystemMetricsForDpi(SM_CYCAPTION, dpi)
        });
        self.0.extend(request, caption, |(left, top)| {
            let margins = MARGINS {
                cxLeftWidth: left,
                cyTopHeight: top,
                ..Default::default()
            };
            DwmExtendFrameIntoClientArea(hwnd, &margins) >= 0
        })
    }
}

#[derive(Clone, Copy, Default)]
struct Band {
    width: i32,
    height: i32,
    dpi: u32,
    zoomed: bool,
    edge: i32,
    buttons: [Option<(RECT, u32)>; 3],
}

impl Band {
    // The new client origin can arrive before the new screen rectangles.
    // A change of scale or frame can also change the buttons themselves.
    fn shift(&mut self, client: RECT, dpi: u32, zoomed: bool) -> bool {
        if dpi != self.dpi || zoomed != self.zoomed {
            return false;
        }
        let delta = client.right - self.width;
        self.width = client.right;
        self.height = client.bottom;
        for (rect, _) in self.buttons.iter_mut().flatten() {
            unsafe { OffsetRect(rect, delta, 0) };
        }
        true
    }
}

#[cfg(test)]
#[path = "../tests/window/band.rs"]
mod tests;

impl TitleBar {
    /// Install once before showing a left-to-right overlapped window.
    /// The window holds a reference until destruction. `draggable` answers
    /// from the layout this window last displayed and must decline hits on
    /// controls, including during reentrant window messages.
    ///
    /// # Safety
    /// Call on the window's owning thread with a live HWND.
    pub unsafe fn install(
        hwnd: HWND,
        cutout: Cutout,
        draggable: impl Fn(i32, i32) -> bool + 'static,
    ) -> Result<Rc<Self>, String> {
        if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_LAYOUTRTL != 0 {
            return Err("expected a right-hand caption".into());
        }
        if !cutout.extend(hwnd, None) {
            return Err("could not extend the title bar".into());
        }
        cutout.refresh_contrast(hwnd);
        let bar = Rc::new(Self {
            band: Cell::default(),
            resizing: Cell::default(),
            cutout,
            draggable: Box::new(draggable),
        });
        let data = Rc::into_raw(bar.clone());
        if SetWindowSubclass(hwnd, Some(message), 0, data as usize) == 0 {
            drop(Rc::from_raw(data));
            DwmExtendFrameIntoClientArea(hwnd, &MARGINS::default());
            return Err("could not install the title bar".into());
        }
        if SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        ) == 0
        {
            if RemoveWindowSubclass(hwnd, Some(message), 0) != 0 {
                drop(Rc::from_raw(data));
            }
            DwmExtendFrameIntoClientArea(hwnd, &MARGINS::default());
            return Err("could not resize the title bar".into());
        }
        bar.measure(hwnd, false);
        Ok(bar)
    }

    /// Extend the system backdrop behind a left panel and a toolbar. Pass
    /// client pixels. The top margin always includes the native buttons.
    ///
    /// # Safety
    /// Call on the owning thread with the window passed to `install`.
    pub unsafe fn set_margins(&self, hwnd: HWND, margins: (i32, i32)) -> bool {
        self.cutout.extend(hwnd, Some(margins))
    }

    /// Width reserved on the right and height of the title bar, in client pixels.
    pub fn inset(&self) -> (i32, i32) {
        let band = self.band.get();
        let (left, height) = self.cutout.0.bounds(band.width);
        (band.width - left, height.min(band.height))
    }

    unsafe fn measure(&self, hwnd: HWND, resizing: bool) {
        let mut client = RECT::default();
        if IsIconic(hwnd) != 0 || GetClientRect(hwnd, &mut client) == 0 {
            return;
        }
        if !captioned(hwnd) {
            self.band.set(Band::default());
            self.cutout.0.reserve(0, 0);
            return;
        }
        let dpi = GetDpiForWindow(hwnd);
        let zoomed = IsZoomed(hwnd) != 0;
        let mut band = self.band.get();
        if resizing && band.shift(client, dpi, zoomed) {
            self.band.set(band);
            return;
        }
        let mut origin = POINT::default();
        if ClientToScreen(hwnd, &mut origin) == 0 {
            return;
        }
        let resizes = GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_THICKFRAME != 0;
        let edge = if resizes && !zoomed { border(dpi) } else { 0 };
        // WM_GETTITLEBARINFOEX and ClientToScreen use the same DPI context.
        // DWM's group bounds can mix physical and logical pixels.
        let buttons = caption_buttons(hwnd, origin);
        let (left, bottom) = buttons
            .iter()
            .flatten()
            .map(|(r, _)| (r.left, r.bottom))
            .reduce(|(x, y), (left, bottom)| (x.min(left), y.max(bottom)))
            .unwrap_or_else(|| {
                (
                    client.right - 3 * GetSystemMetricsForDpi(SM_CXSIZE, dpi),
                    edge + GetSystemMetricsForDpi(SM_CYCAPTION, dpi),
                )
            });
        self.band.set(Band {
            buttons,
            width: client.right,
            height: client.bottom,
            dpi,
            zoomed,
            edge,
        });
        // A later drag can expose the rest of a button clipped by this client.
        self.cutout
            .0
            .reserve(client.right.saturating_sub(left), bottom);
    }

    unsafe fn hit(&self, hwnd: HWND, point: LPARAM) -> LRESULT {
        let mut p = POINT {
            x: point as i16 as i32,
            y: (point >> 16) as i16 as i32,
        };
        let b = self.band.get();
        if ScreenToClient(hwnd, &mut p) == 0 {
            return HTCLIENT as LRESULT;
        }
        if p.y < b.edge && b.edge > 0 {
            return if p.x < 0 {
                HTTOPLEFT
            } else if p.x >= b.width {
                HTTOPRIGHT
            } else {
                HTTOP
            } as LRESULT;
        }
        let (left, height) = self.cutout.0.bounds(b.width);
        let in_row = (0..height.min(b.height)).contains(&p.y);
        if in_row && (left..b.width).contains(&p.x) {
            for (rect, code) in b.buttons.iter().flatten() {
                if PtInRect(rect, p) != 0 {
                    return *code as LRESULT;
                }
            }
        }
        let native = DefSubclassProc(hwnd, WM_NCHITTEST, 0, point);
        if native == HTCLIENT as LRESULT
            && (0..left).contains(&p.x)
            && in_row
            // A build that unwinds must not unwind into Windows. Leave the point to the page.
            && catch_unwind(AssertUnwindSafe(|| (self.draggable)(p.x, p.y))).unwrap_or(false)
        {
            return HTCAPTION as LRESULT;
        }
        native
    }
}

unsafe fn caption_buttons(hwnd: HWND, origin: POINT) -> [Option<(RECT, u32)>; 3] {
    let mut info = TITLEBARINFOEX {
        cbSize: size_of::<TITLEBARINFOEX>() as u32,
        ..Default::default()
    };
    SendMessageW(
        hwnd,
        WM_GETTITLEBARINFOEX,
        0,
        (&mut info as *mut TITLEBARINFOEX) as LPARAM,
    );
    [(2, HTMINBUTTON), (3, HTMAXBUTTON), (5, HTCLOSE)].map(|(i, code)| {
        let mut rect = info.rgrect[i];
        // Windows still draws a disabled button, so it keeps its place.
        let hidden = STATE_SYSTEM_INVISIBLE | STATE_SYSTEM_OFFSCREEN;
        if info.rgstate[i] & hidden != 0 || IsRectEmpty(&rect) != 0 {
            return None;
        }
        OffsetRect(&mut rect, -origin.x, -origin.y);
        Some((rect, code))
    })
}

/// A full screen window has no caption, so the page keeps its whole client area.
unsafe fn captioned(hwnd: HWND) -> bool {
    GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION
}

unsafe fn border(dpi: u32) -> i32 {
    GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
}

unsafe extern "system" fn message(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    let ptr = data as *const TitleBar;
    if msg == WM_NCDESTROY {
        RemoveWindowSubclass(hwnd, Some(message), id);
        drop(Rc::from_raw(ptr));
        return DefSubclassProc(hwnd, msg, w, l);
    }
    // A nested close may release the window's reference during dispatch.
    Rc::increment_strong_count(ptr);
    let bar = Rc::from_raw(ptr);
    if msg == WM_NCCALCSIZE && w != 0 && captioned(hwnd) {
        let params = l as *mut NCCALCSIZE_PARAMS;
        let outer = (*params).rgrc[0];
        DefSubclassProc(hwnd, msg, w, l);
        // Keep the other three frame edges. A maximized window extends
        // above the work area by the thickness of its resize frame.
        let top = if IsZoomed(hwnd) != 0 {
            border(GetDpiForWindow(hwnd))
        } else {
            0
        };
        (*params).rgrc[0].top = outer.top + top;
        return 0;
    }
    match msg {
        WM_ENTERSIZEMOVE => bar.resizing.set(true),
        WM_SIZE
        | WM_EXITSIZEMOVE
        | WM_SHOWWINDOW
        | WM_STYLECHANGED
        | WM_ACTIVATE
        | WM_THEMECHANGED
        | WM_DPICHANGED
        | WM_DWMCOMPOSITIONCHANGED
        | WM_SYSCOLORCHANGE
        | WM_SETTINGCHANGE => {
            if msg == WM_EXITSIZEMOVE {
                bar.resizing.set(false);
            }
            if matches!(msg, WM_THEMECHANGED | WM_SYSCOLORCHANGE | WM_SETTINGCHANGE) {
                bar.cutout.refresh_contrast(hwnd);
            }
            if msg != WM_SIZE {
                bar.cutout.extend(hwnd, None);
            }
            bar.measure(hwnd, msg == WM_SIZE && bar.resizing.get());
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
        _ => {}
    }
    let mut result = 0;
    if DwmDefWindowProc(hwnd, msg, w, l, &mut result) != 0
        && (msg != WM_NCHITTEST || (result != 0 && result != HTCLIENT as LRESULT))
    {
        return result;
    }
    if msg == WM_NCHITTEST {
        return bar.hit(hwnd, l);
    }
    DefSubclassProc(hwnd, msg, w, l)
}
