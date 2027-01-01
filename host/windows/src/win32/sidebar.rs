//! Native Win32 / Windows 11 Mica sidebar chrome for `aside toolbarPlacement="sidebar"`:
//! - Windows 11 DWM Mica backdrop (`DWMWA_SYSTEMBACKDROP_TYPE = DWMSBT_MAINWINDOW`)
//!   extended behind the sidebar pane via `DwmExtendFrameIntoClientArea`
//! - Native `IDC_SIZEWE` draggable split divider (clamped `160..=320` DIPs)
use super::*;
use crate::divider;
use std::cell::Cell;
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMSBT_MAINWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
};

pub(crate) const DEFAULT_WIDTH: i32 = 220;
pub(super) const ACTIVE: u32 = WM_APP + 60;

pub(super) struct Sidebar {
    width: Cell<i32>,
    active: Cell<bool>,
    dragging: Cell<bool>,
    #[cfg(all(feature = "titlebar", not(feature = "warp")))]
    titlebar: Option<std::rc::Rc<crate::titlebar::TitleBar>>,
}

impl Sidebar {
    pub(super) unsafe fn new(
        hwnd: HWND,
        #[cfg(all(feature = "titlebar", not(feature = "warp")))] titlebar: Option<
            std::rc::Rc<crate::titlebar::TitleBar>,
        >,
    ) -> Self {
        // Older versions of Windows can decline the backdrop.
        let backdrop = DWMSBT_MAINWINDOW;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE as u32,
            std::ptr::from_ref(&backdrop).cast(),
            std::mem::size_of_val(&backdrop) as u32,
        );
        Self {
            width: Cell::new(DEFAULT_WIDTH),
            active: Cell::new(false),
            dragging: Cell::new(false),
            #[cfg(all(feature = "titlebar", not(feature = "warp")))]
            titlebar,
        }
    }

    unsafe fn extend(&self, port: &Port) {
        let hwnd = port.hwnd;
        #[cfg(all(feature = "titlebar", not(feature = "warp")))]
        let caption = self.titlebar.as_ref().map(|bar| bar.caption(hwnd));
        #[cfg(all(feature = "titlebar", feature = "warp"))]
        let caption = None;
        divider::extend(
            self.active.get().then(|| self.width.get()),
            port.targets.look.dpi(hwnd),
            #[cfg(feature = "titlebar")]
            caption,
            |margins| extend_frame(hwnd, margins),
        );
    }

    pub(super) unsafe fn handle(
        &self,
        port: &Port,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        match message {
            ACTIVE => {
                let next = wparam != 0;
                if self.active.replace(next) != next {
                    if !next && self.dragging.replace(false) && GetCapture() == port.hwnd {
                        ReleaseCapture();
                    }
                    self.extend(port);
                }
                Some(0)
            }
            WM_DPICHANGED | appearance::RESCALE | WM_ACTIVATE | WM_DWMCOMPOSITIONCHANGED => {
                self.extend(port);
                None
            }
            // The renderer's surface is over what GDI paints. The system shows its material where that is black
            // (https://learn.microsoft.com/windows/win32/dwm/customframe).
            WM_ERASEBKGND if cfg!(feature = "uniform") => {
                let mut area = RECT::default();
                GetClientRect(port.hwnd, &mut area);
                FillRect(wparam as HDC, &area, GetStockObject(BLACK_BRUSH));
                Some(1)
            }
            WM_SETCURSOR if (lparam & 0xffff) as u32 == HTCLIENT => {
                if self.dragging.get() || self.cursor_on_divider(port) {
                    SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE));
                    return Some(1);
                }
                None
            }
            WM_LBUTTONDOWN => {
                let x = lparam as i16 as i32;
                if self.point_on_divider(port, x) {
                    self.dragging.set(true);
                    SetCapture(port.hwnd);
                    SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE));
                    return Some(0);
                }
                None
            }
            WM_MOUSEMOVE if self.dragging.get() => {
                let x = lparam as i16 as i32;
                let clamped = divider::width(x, port.targets.look.dpi(port.hwnd));
                if clamped != self.width.get() {
                    self.width.set(clamped);
                    self.extend(port);
                    self.send_width(port, clamped as u32);
                }
                Some(0)
            }
            WM_LBUTTONUP if self.dragging.get() => {
                self.dragging.set(false);
                if GetCapture() == port.hwnd {
                    ReleaseCapture();
                }
                Some(0)
            }
            WM_CAPTURECHANGED | WM_CANCELMODE if self.dragging.get() => {
                self.dragging.set(false);
                None
            }
            _ => None,
        }
    }

    fn send_width(&self, port: &Port, width: u32) {
        let event = port.targets.capture(Input::SidebarWidth(width));
        if let Err(TrySendError::Full(_)) = port.tx.try_send(event) {
            unsafe { PostQuitMessage(2) };
        }
    }

    fn point_on_divider(&self, port: &Port, x: i32) -> bool {
        self.active.get() && divider::covers(x, self.width.get(), port.targets.look.dpi(port.hwnd))
    }

    unsafe fn cursor_on_divider(&self, port: &Port) -> bool {
        if !self.active.get() {
            return false;
        }
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt) == 0 || ScreenToClient(port.hwnd, &mut pt) == 0 {
            return false;
        }
        self.point_on_divider(port, pt.x)
    }
}
