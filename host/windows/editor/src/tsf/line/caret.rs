use windows::Win32::{
    Foundation::*,
    UI::{Input::KeyboardAndMouse::GetFocus, WindowsAndMessaging::*},
};
use windows_core::Result;

pub(super) fn owned(hwnd: HWND) -> Result<Option<RECT>> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetGUIThreadInfo(GetWindowThreadProcessId(hwnd, None), &mut info)? };
    Ok((info.hwndCaret == hwnd).then_some(info.rcCaret))
}

pub fn clear(hwnd: HWND) -> Result<()> {
    if owned(hwnd)?.is_some() {
        unsafe { DestroyCaret()? };
    }
    Ok(())
}

// The caret inverts the destination. Hide it while copying and publish
// its new position only after the field has committed the pixels.
pub(super) unsafe fn paint(
    hwnd: HWND,
    next: Option<RECT>,
    copy: impl FnOnce() -> Result<()>,
) -> Result<()> {
    paint_mask(hwnd, next, None, copy)
}

unsafe fn paint_mask(
    hwnd: HWND,
    next: Option<RECT>,
    mask: Option<HBITMAP>,
    copy: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let Some(rect) = next.filter(|_| GetFocus() == hwnd) else {
        clear(hwnd)?;
        return copy();
    };
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    let previous = owned(hwnd)?;
    let reuse = previous.is_some_and(|r| r.right - r.left == width && r.bottom - r.top == height);
    if reuse {
        HideCaret(Some(hwnd))?;
    } else if previous.is_some() {
        DestroyCaret()?;
    }
    let result = copy();
    if result.is_err() || GetFocus() != hwnd {
        clear(hwnd)?;
        return result;
    }
    if !reuse {
        CreateCaret(hwnd, mask, width, height)?;
    }
    let moved = if previous == Some(rect) {
        Ok(())
    } else {
        SetCaretPos(rect.left, rect.top)
    };
    let shown = moved.and_then(|_| ShowCaret(Some(hwnd)));
    if shown.is_err() {
        clear(hwnd)?;
    }
    shown
}

// Windows XORs the caret bitmap with the field. Retain the mask until
// DestroyCaret, including while the window is between two paints.
use windows::Win32::Graphics::Gdi::{
    CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP,
};

pub(super) struct Tint {
    pub rgba: u32,
    mask: Option<(HWND, HBITMAP, i32, i32, u32)>,
}

impl Tint {
    #[cfg(test)]
    pub(super) fn bitmap(&self) -> HBITMAP {
        self.mask.unwrap().1
    }

    pub fn new(rgba: u32) -> Box<Self> {
        Box::new(Self { rgba, mask: None })
    }

    pub fn clear(&self) -> Result<()> {
        if let Some((hwnd, ..)) = self.mask {
            clear(hwnd)?;
        }
        Ok(())
    }

    pub unsafe fn paint(
        &mut self,
        hwnd: HWND,
        next: Option<RECT>,
        paper: u32,
        copy: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let Some(r) = next.filter(|_| GetFocus() == hwnd && self.rgba as u8 != 0) else {
            clear(hwnd)?;
            return copy();
        };
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if !self
            .mask
            .is_some_and(|(owner, _, x, y, p)| (owner, x, y, p) == (hwnd, w, h, paper))
        {
            self.clear()?;
            if let Some((_, bitmap, ..)) = self.mask.take() {
                DeleteObject(bitmap.into()).ok()?;
            }
            let [red, green, blue, a] = self.rgba.to_be_bytes();
            let [pr, pg, pb, _] = paper.to_le_bytes();
            let channel = |c: u8, b: u8| {
                b ^ ((c as u32 * a as u32 + b as u32 * (255 - a as u32) + 127) / 255) as u8
            };
            let pixel = [channel(blue, pb), channel(green, pg), channel(red, pr), 0];
            let mut info = BITMAPINFO::default();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), w as usize * h as usize)
                .fill(pixel);
            self.mask = Some((hwnd, bitmap, w, h, paper));
            clear(hwnd)?;
        }
        paint_mask(hwnd, next, Some(self.mask.unwrap().1), copy)
    }
}

impl Drop for Tint {
    fn drop(&mut self) {
        if self.clear().is_ok() {
            if let Some((_, bitmap, ..)) = self.mask {
                unsafe {
                    let _ = DeleteObject(bitmap.into());
                }
            }
        }
    }
}
