//! Each Swift call writes a UTF-8 result or returns the required capacity.
use std::ffi::{c_char, CString};

unsafe extern "C" {
    fn exact_canonical_language(
        tag: *const c_char,
        maximize: bool,
        out: *mut u8,
        capacity: usize,
    ) -> usize;
    #[cfg(system_locale)]
    fn exact_minimal_language(tag: *const c_char, out: *mut u8, capacity: usize) -> usize;
    #[cfg(system_display_names)]
    fn exact_display_locale(tag: *const c_char, out: *mut u8, capacity: usize) -> usize;
    #[cfg(system_display_names)]
    fn exact_display_name(
        tag: *const c_char,
        kind: *const c_char,
        code: *const c_char,
        out: *mut u8,
        capacity: usize,
    ) -> usize;
}

fn read(call: impl Fn(*mut u8, usize) -> usize) -> Option<String> {
    let mut buf = [0u8; 128];
    let n = call(buf.as_mut_ptr(), buf.len());
    if n == 0 {
        return None;
    }
    if n <= buf.len() {
        return Some(std::str::from_utf8(&buf[..n]).ok()?.to_owned());
    }
    let mut full = vec![0; n];
    let written = call(full.as_mut_ptr(), n);
    full.truncate(written);
    (written > 0 && written <= n).then_some(())?;
    String::from_utf8(full).ok()
}

// All pointers are borrowed for the duration of the call. Swift checks the
// capacity before copying, including when the name exceeds the stack buffer.
pub(super) fn language(tag: &str, op: u16) -> Option<String> {
    let tag = CString::new(tag).ok()?;
    read(|out, cap| unsafe {
        match op {
            #[cfg(system_locale)]
            super::MIN => exact_minimal_language(tag.as_ptr(), out, cap),
            _ => exact_canonical_language(tag.as_ptr(), op == super::MAX, out, cap),
        }
    })
}

#[cfg(system_display_names)]
pub(super) fn available(tag: &str) -> Result<Option<String>, ()> {
    let tag = CString::new(tag).map_err(|_| ())?;
    Ok(read(|out, cap| unsafe {
        exact_display_locale(tag.as_ptr(), out, cap)
    }))
}

#[cfg(system_display_names)]
pub(super) fn display(
    locale: &str,
    kind: &str,
    code: &str,
    _short: bool,
    _dialect: bool,
) -> Result<Option<String>, ()> {
    let tag = CString::new(locale).map_err(|_| ())?;
    let kind = CString::new(kind).map_err(|_| ())?;
    let code = CString::new(code).map_err(|_| ())?;
    Ok(read(|out, cap| unsafe {
        exact_display_name(tag.as_ptr(), kind.as_ptr(), code.as_ptr(), out, cap)
    }))
}
