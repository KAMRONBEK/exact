//! The display's scale, for the distances of `-exact-system`.
use core::ffi::{c_char, c_void};
use core::mem::transmute;

type Object = *mut c_void;

unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Object;
    fn sel_registerName(name: *const c_char) -> *const c_void;
    fn objc_msgSend();
}

/// `UITraitCollection.current.displayScale`. UIKit answers on any thread, and before the app
/// has a window. The call is made from here because each kind of product passes its session
/// different links, and some pass none.
pub fn scale() -> f32 {
    let send = objc_msgSend as *const ();
    // SAFETY: Both methods take no arguments. They return an object and a `CGFloat`.
    unsafe {
        let current: unsafe extern "C" fn(Object, *const c_void) -> Object = transmute(send);
        let scale: unsafe extern "C" fn(Object, *const c_void) -> f64 = transmute(send);
        let traits = current(
            objc_getClass(c"UITraitCollection".as_ptr()),
            sel_registerName(c"currentTraitCollection".as_ptr()),
        );
        (scale(traits, sel_registerName(c"displayScale".as_ptr())) as f32).max(1.)
    }
}
