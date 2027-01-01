//! ICU's stable C API. Windows exports the entry points without a version suffix.
use std::ffi::{c_char, c_void, CStr, CString};

#[cfg(windows)]
mod loader {
    use super::*;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetSystemDirectoryW(path: *mut u16, size: u32) -> u32;
        fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
        fn GetModuleHandleExW(flags: u32, name: *const u16, out: *mut *mut c_void) -> i32;
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
        fn FreeLibrary(module: *mut c_void) -> i32;
        fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
    }

    // Use the same absolute path for loading and lookup even if another
    // module in the process has the same file name.
    fn path() -> Option<[u16; 260]> {
        let mut path = [0; 260];
        let n = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), path.len() as u32) } as usize;
        let suffix = b"\\icu.dll\0";
        if n == 0 || n + suffix.len() > path.len() {
            return None;
        }
        for (unit, byte) in path[n..].iter_mut().zip(suffix) {
            *unit = u16::from(*byte);
        }
        Some(path)
    }

    pub fn load() -> bool {
        const SYSTEM32: u32 = 0x800;
        const PIN: u32 = 1;
        let Some(path) = path() else { return false };
        unsafe {
            let mut pinned = std::ptr::null_mut();
            if GetModuleHandleExW(PIN, path.as_ptr(), &mut pinned) != 0 {
                return true;
            }
            let module = LoadLibraryExW(path.as_ptr(), std::ptr::null_mut(), SYSTEM32);
            if module.is_null() {
                return false;
            }
            let ok = GetModuleHandleExW(PIN, path.as_ptr(), &mut pinned);
            FreeLibrary(module);
            ok != 0
        }
    }

    pub fn symbol(name: &CStr) -> *mut c_void {
        let Some(path) = path() else {
            return std::ptr::null_mut();
        };
        unsafe {
            let module = GetModuleHandleW(path.as_ptr());
            if module.is_null() {
                return std::ptr::null_mut();
            }
            GetProcAddress(module, name.as_ptr())
        }
    }
}

pub(super) use loader::load;

// The system ICU on macOS exports the same ABI for the binding tests.
#[cfg(target_os = "macos")]
mod loader {
    use super::*;
    pub fn load() -> bool {
        true
    }

    pub fn symbol(name: &CStr) -> *mut c_void {
        unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) }
    }
}

// Every call site pairs a literal symbol with its ICU header signature.
// The image stays loaded while any borrowed function or result is in use.
macro_rules! symbol {
    ($name:expr, $signature:ty) => {{
        let ptr = loader::symbol($name);
        if ptr.is_null() {
            return Err(());
        }
        unsafe { std::mem::transmute::<*mut c_void, $signature>(ptr) }
    }};
}

type Id = *const c_char;
type Transform = unsafe extern "C" fn(Id, *mut c_char, i32, *mut i32) -> i32;

fn language_tag(id: Id) -> Result<String, ()> {
    let convert = symbol!(
        c"uloc_toLanguageTag",
        unsafe extern "C" fn(Id, *mut c_char, i32, i8, *mut i32) -> i32
    );
    let mut out = [0u8; 256];
    let mut status = 0;
    let n = unsafe {
        convert(
            id,
            out.as_mut_ptr().cast(),
            out.len() as i32,
            0,
            &mut status,
        )
    };
    if status > 0 || n <= 0 {
        return Err(());
    }
    String::from_utf8(out[..n as usize].to_vec()).map_err(|_| ())
}

pub(super) fn language(tag: &str, op: u16) -> Option<String> {
    transform(tag, op).ok()
}

fn transform(tag: &str, op: u16) -> Result<String, ()> {
    let id = CString::new(tag.replace('-', "_")).map_err(|_| ())?;
    let name = match op {
        super::NEW => c"uloc_canonicalize",
        #[cfg(system_locale)]
        super::MIN => c"uloc_minimizeSubtags",
        _ => c"uloc_addLikelySubtags",
    };
    let transform = symbol!(name, Transform);
    // Only the language, script and region cross this boundary.
    let mut out = [0; 128];
    let mut status = 0;
    let n = unsafe { transform(id.as_ptr(), out.as_mut_ptr(), out.len() as i32, &mut status) };
    if status > 0 || n as usize >= out.len() {
        return Err(());
    }
    language_tag(out.as_ptr())
}

#[cfg(system_display_names)]
pub(super) fn available(tag: &str) -> Result<Option<String>, ()> {
    if tag.is_empty() {
        let default = symbol!(c"uloc_getDefault", unsafe extern "C" fn() -> Id);
        return language_tag(unsafe { default() }).map(Some);
    }
    let count = symbol!(c"uloc_countAvailable", unsafe extern "C" fn() -> i32);
    let get = symbol!(c"uloc_getAvailable", unsafe extern "C" fn(i32) -> Id);
    let id = tag.replace('-', "_");
    for i in 0..unsafe { count() } {
        let name = unsafe { CStr::from_ptr(get(i)) };
        if name.to_bytes().eq_ignore_ascii_case(id.as_bytes()) {
            return Ok(Some(tag.to_owned()));
        }
    }
    Ok(None)
}

#[cfg(system_display_names)]
fn currency(locale: Id, code: &str) -> Result<Option<String>, ()> {
    let get = symbol!(
        c"ucurr_getName",
        unsafe extern "C" fn(*const u16, Id, i32, *mut i8, *mut i32, *mut i32) -> *const u16
    );
    let mut iso = [0u16; 4];
    for (unit, byte) in iso.iter_mut().zip(code.bytes()) {
        *unit = byte.into();
    }
    let mut status = 0;
    let mut len = 0;
    let mut choice = 0;
    const LONG_NAME: i32 = 1;
    let ptr = unsafe {
        get(
            iso.as_ptr(),
            locale,
            LONG_NAME,
            &mut choice,
            &mut len,
            &mut status,
        )
    };
    if status > 0 || ptr.is_null() || len < 0 {
        return Err(());
    }
    let text = String::from_utf16(unsafe { std::slice::from_raw_parts(ptr, len as usize) })
        .map_err(|_| ())?;
    Ok((text != code).then_some(text))
}

#[cfg(system_display_names)]
pub(super) fn display(
    tag: &str,
    kind: &str,
    code: &str,
    short: bool,
    dialect: bool,
) -> Result<Option<String>, ()> {
    let locale = CString::new(tag.replace('-', "_")).map_err(|_| ())?;
    if kind == "currency" {
        return currency(locale.as_ptr(), code);
    }
    let name = match kind {
        "language" => c"uldn_localeDisplayName",
        "region" => c"uldn_regionDisplayName",
        "script" => c"uldn_scriptDisplayName",
        _ => return Err(()),
    };
    let code = CString::new(code.replace('-', "_")).map_err(|_| ())?;
    let open = symbol!(
        c"uldn_openForContext",
        unsafe extern "C" fn(Id, *mut i32, i32, *mut i32) -> *mut c_void
    );
    let close = symbol!(c"uldn_close", unsafe extern "C" fn(*mut c_void));
    let read = symbol!(
        name,
        unsafe extern "C" fn(*const c_void, Id, *mut u16, i32, *mut i32) -> i32
    );
    // UDisplayContext encodes the context type in the high byte.
    const LENGTH_FULL: i32 = 2 << 8;
    const NO_SUBSTITUTE: i32 = (3 << 8) + 1;
    let mut contexts = [dialect as i32, LENGTH_FULL + short as i32, NO_SUBSTITUTE];
    let mut status = 0;
    let names = unsafe { open(locale.as_ptr(), contexts.as_mut_ptr(), 3, &mut status) };
    if names.is_null() {
        return Err(());
    }
    let mut out = [0; 128];
    let mut full;
    let mut buffer = &mut out[..];
    let mut n = unsafe {
        read(
            names,
            code.as_ptr(),
            buffer.as_mut_ptr(),
            buffer.len() as i32,
            &mut status,
        )
    };
    const BUFFER_OVERFLOW: i32 = 15;
    if status == BUFFER_OVERFLOW && n > 0 {
        full = vec![0; n as usize];
        buffer = &mut full;
        status = 0;
        n = unsafe { read(names, code.as_ptr(), buffer.as_mut_ptr(), n, &mut status) };
    }
    unsafe { close(names) };
    // With NO_SUBSTITUTE, ICU reports a missing component as an
    // illegal argument. The caller already validated the code.
    const ILLEGAL_ARGUMENT: i32 = 1;
    const MISSING_RESOURCE: i32 = 2;
    match status {
        ILLEGAL_ARGUMENT | MISSING_RESOURCE => Ok(None),
        _ if status > 0 || n < 0 => Err(()),
        _ => String::from_utf16(&buffer[..n as usize])
            .map(Some)
            .map_err(|_| ()),
    }
}

#[cfg(all(test, system_locale, system_display_names))]
#[test]
fn locale_icu_distinguishes_missing_codes_width_and_dialect() {
    #[cfg(windows)]
    assert!(load());
    assert_eq!(language("en-GB", super::MAX).as_deref(), Some("en-Latn-GB"));
    assert_eq!(language("zh-Hant-TW", super::MIN).as_deref(), Some("zh-TW"));
    assert_eq!(language("iw", super::NEW).as_deref(), Some("he"));
    assert!(available("").unwrap().is_some());
    assert_eq!(available("de-AT").unwrap().as_deref(), Some("de-AT"));
    assert_eq!(available("qaa").unwrap(), None);
    for (kind, code) in [
        ("region", "QM"),
        ("language", "qaa"),
        ("script", "Qaaa"),
        ("currency", "QQQ"),
    ] {
        assert_eq!(display("en", kind, code, true, true), Ok(None), "{code}");
    }
    let standard = display("en", "language", "en-GB", false, false)
        .unwrap()
        .unwrap();
    assert!(standard.starts_with("English ("), "{standard}");
    for (kind, code, short, dialect, expected) in [
        // Windows can supply only the long, standard forms even when
        // the ICU context requests short or dialect names.
        #[cfg(target_os = "macos")]
        ("region", "US", true, true, "US"),
        ("region", "US", false, true, "United States"),
        #[cfg(target_os = "macos")]
        ("language", "en-GB", false, true, "British English"),
        ("currency", "JPY", true, true, "Japanese Yen"),
        ("script", "Latn", false, true, "Latin"),
    ] {
        assert_eq!(
            display("en", kind, code, short, dialect)
                .unwrap()
                .as_deref(),
            Some(expected)
        );
    }
}
