//! Draws a scene as the uniform renderer does (LLP 1172.023.007) in the layers of an Apple app's
//! view. The host calls the C interface below, which `include/Uniform.h` declares, on one thread.
#![cfg(target_vendor = "apple")]
#![allow(clippy::missing_safety_doc)] // `include/Uniform.h` says what a caller keeps to.

mod courses;
pub mod display;
mod encoded;
mod fonts;
pub mod layers;
mod shared;
mod view;

use encoded::Encoded;
pub use encoded::Lease;
use exact_gpu_device::Size;
use exact_scene::{Array, Fill, Header, Revision};
use exact_uniform::{Face, Scheme, State};
use fonts::Lend;
use objc2::rc::Retained;
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{CGColorSpace, CGImage};
use objc2_quartz_core::CALayer;
use shared::{Held, Shared};
use std::{ffi::c_void, ptr::null, slice};
use view::{Again, RaisedPair, SystemColour, View, Views};

/// Gives an array of a revision, and writes its count.
type Rows = unsafe extern "C" fn(*const c_void, u32, *mut usize) -> *const c_void;

/// The revision of the library that the engine is in.
struct Lent {
    revision: *const c_void,
    rows: Rows,
}

impl Fill for Lent {
    fn fill<T: Clone>(&mut self, array: Array) -> Vec<T> {
        let mut count = 0;
        // SAFETY: The header says that `rows` gives this array of the revision.
        let rows = unsafe { (self.rows)(self.revision, array as u32, &mut count) };
        if rows.is_null() || count == 0 {
            return vec![];
        }
        // SAFETY: The scene's table gives the layout of each array's rows, for C as for Rust.
        unsafe { slice::from_raw_parts(rows.cast::<T>(), count) }.to_vec()
    }
}

unsafe fn bytes<'a>(at: *const u8, count: usize) -> &'a [u8] {
    if count == 0 {
        return &[];
    }
    // SAFETY: The header says that `count` bytes are readable there.
    unsafe { slice::from_raw_parts(at, count) }
}

unsafe fn given(layer: *mut c_void) -> Option<Retained<CALayer>> {
    // SAFETY: The header says that this is a CALayer or null.
    unsafe { Retained::retain(layer.cast::<CALayer>()) }
}

unsafe fn both(layer: *mut c_void, whole: *mut c_void) -> Option<[Retained<CALayer>; 2]> {
    unsafe { Some([given(layer)?, given(whole)?]) }
}

#[unsafe(no_mangle)]
pub extern "C" fn exact_uniform_prepare() {
    View::prepare();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_open(layer: *mut c_void) -> *mut c_void {
    match View::open(unsafe { given(layer) }.expect("a layer to draw in")) {
        Ok(view) => Shared::open(view),
        Err(why) => {
            eprintln!("The uniform renderer cannot draw here: {why}");
            std::ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_close(view: *mut c_void) {
    if !view.is_null() {
        unsafe {
            Shared::of(view).close();
            Shared::release(view);
        }
    }
}

unsafe fn held<'a>(view: *mut c_void) -> Held<'a> {
    // SAFETY: The header says that the view is open.
    unsafe { Shared::of(view) }.hold()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_share(view: *mut c_void) -> *mut c_void {
    unsafe { Shared::again(view) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_release(view: *mut c_void) {
    unsafe { Shared::release(view) };
}

unsafe fn revision(header: Header, revision: *const c_void, rows: Rows) -> Revision {
    Revision::filled(header, &mut Lent { revision, rows })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_see(
    view: *mut c_void,
    header: *const c_void,
    of: *const c_void,
    rows: Rows,
) {
    // The engine's thread has no pool of its own.
    objc2::rc::autoreleasepool(|_| unsafe {
        Shared::of(view).see(&revision(*header.cast(), of, rows));
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_enter(
    view: *mut c_void,
    waits: bool,
    hurries: bool,
) -> bool {
    unsafe { Shared::of(view) }.enter(waits, hurries)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_leave(view: *mut c_void) {
    unsafe { Shared::of(view) }.leave();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_apply(
    view: *mut c_void,
    header: *const c_void,
    of: *const c_void,
    rows: Rows,
) -> bool {
    let header = unsafe { *header.cast::<Header>() };
    unsafe { Shared::of(view).apply(&header, || revision(header, of, rows)) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_drawings(
    view: *mut c_void,
    catalogue: *const u8,
    count: usize,
) {
    if let Err(why) = unsafe { held(view).drawings(bytes(catalogue, count)) } {
        eprintln!("The uniform renderer cannot read the app's drawings: {why}");
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_colours(view: *mut c_void, ask: SystemColour) {
    unsafe { held(view) }.colours(ask);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_contrast(
    view: *mut c_void,
    context: *mut c_void,
    pair: Option<RaisedPair>,
) {
    unsafe { held(view) }.contrast(pair.map(|pair| (context, pair)));
}

#[cfg(exact_platform_paint)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_platform_paint(
    view: *mut c_void,
    context: *mut c_void,
    pair: unsafe extern "C" fn(*mut c_void, u32, *const u8, usize, *mut [u32; 2]) -> bool,
    gradient: unsafe extern "C" fn(*mut c_void, u32, *mut exact_scene::LinearGradient),
) {
    unsafe { held(view) }.platform_paint(
        |node, name| {
            let mut both = [0; 2];
            unsafe { pair(context, node, name.as_ptr(), name.len(), &mut both) }.then_some(both)
        },
        |node, row| unsafe { gradient(context, node, row) },
    );
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_fonts(view: *mut c_void, context: *mut c_void, lend: Lend) {
    unsafe { held(view) }.fonts(context, lend);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_views(
    view: *mut c_void,
    context: *mut c_void,
    layer: unsafe extern "C" fn(*mut c_void, u32) -> *mut c_void,
) {
    unsafe { held(view) }.views(Views { context, layer });
}

#[unsafe(no_mangle)]
pub extern "C" fn exact_uniform_own_font(face: u32, size: u32) -> *const c_void {
    let font = fonts::own(face, f32::from_bits(size));
    font.map_or(null(), |font| {
        CFRetained::into_raw(font).as_ptr().cast_const().cast()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn exact_uniform_system_font(
    weight: u32,
    italic: bool,
    fixed: bool,
    size: u32,
) -> *const c_void {
    let face = Face::system(weight as u16, italic, fixed);
    face.map_or(null(), |face| exact_uniform_own_font(face.index(), size))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_picture(
    view: *mut c_void,
    source: *const u8,
    count: usize,
    image: *mut c_void,
) {
    let image = std::ptr::NonNull::new(image.cast::<CGImage>());
    let image = image.map(|image| unsafe { CFRetained::retain(image) });
    let source = std::str::from_utf8(unsafe { bytes(source, count) });
    if let (Ok(source), Some(image)) = (source, image.and_then(Encoded::new)) {
        unsafe { held(view) }.picture(source, image);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_forget(
    view: *mut c_void,
    context: *mut c_void,
    gone: unsafe extern "C" fn(*mut c_void, *const u8, usize),
) {
    let gone = |source: &str| unsafe { gone(context, source.as_ptr(), source.len()) };
    unsafe { held(view) }.forget(gone);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_arrives(view: *mut c_void, node: u32, seconds: f32) {
    unsafe { held(view) }.arrives(node, seconds);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_scroll(
    view: *mut c_void,
    node: u32,
    x: f32,
    y: f32,
) -> bool {
    unsafe { Shared::of(view) }.scroll(node, [x, y])
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_carry(
    view: *mut c_void,
    node: u32,
    layer: *mut c_void,
    whole: *mut c_void,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
) {
    let wider = [left, top, right, bottom];
    unsafe { held(view).carry(node, both(layer, whole), wider) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_part(
    view: *mut c_void,
    top: u32,
    layer: *mut c_void,
    whole: *mut c_void,
    moves: bool,
) {
    unsafe { held(view).part(top, both(layer, whole), moves) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_apart(view: *mut c_void, count: *mut usize) -> *const u32 {
    let (first, many) = unsafe { Shared::of(view) }.apart();
    // SAFETY: the header says that a number fits there.
    unsafe { count.write(many) };
    first
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_scrollers(
    view: *mut c_void,
    count: *mut usize,
) -> *const u32 {
    let (first, many) = unsafe { Shared::of(view) }.scroll_nodes();
    // SAFETY: the header says that a number fits there.
    unsafe { count.write(many) };
    first
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_place(view: *mut c_void, top: u32, x: f32, y: f32) {
    unsafe { held(view) }.place(top, [x, y]);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_state(
    view: *mut c_void,
    state: u32,
    node: u32,
    on: bool,
    moves: bool,
) -> bool {
    let state = match state {
        0 => State::Over,
        1 => State::Keyed,
        2 => State::Held,
        _ => State::Off,
    };
    unsafe { held(view) }.state(state, node, on, moves)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_tidy(view: *mut c_void) -> bool {
    unsafe { held(view) }.tidy()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_hide(view: *mut c_void) {
    unsafe { held(view) }.hide()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_idle(view: *mut c_void, top: u32, idle: bool) {
    unsafe { held(view) }.idle(top, idle);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_bordered(view: *mut c_void, bordered: bool) {
    unsafe { held(view) }.bordered(bordered);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_draw(view: *mut c_void) {
    unsafe { Shared::draw(view) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_still(
    view: *mut c_void,
    node: u32,
    width: u32,
    height: u32,
    scale: f32,
    dark: bool,
    whole: bool,
) -> *const CGImage {
    if width == 0 || height == 0 {
        return null();
    }
    let scheme = if dark { Scheme::Dark } else { Scheme::Light };
    let size = Size { width, height };
    let still = unsafe { held(view) }.still(node, size, scale, scheme, whole);
    let image = still.and_then(|still| encoded::image(&still, size));
    image.map_or(null(), |image| CFRetained::into_raw(image).as_ptr())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn exact_uniform_refresh(
    view: *mut c_void,
    part: u32,
    width: u32,
    height: u32,
    scale: f32,
    dark: bool,
    ground: u32,
    display: *const CGColorSpace,
) -> u32 {
    if width == 0 || height == 0 {
        return 0;
    }
    let scheme = if dark { Scheme::Dark } else { Scheme::Light };
    let [red, green, blue, alpha] = ground.to_be_bytes();
    let ground = (alpha == 255).then_some([red, green, blue]);
    // SAFETY: The host keeps the space during the call, or gives none.
    let display = unsafe { display.as_ref() };
    let srgb = display::srgb();
    let display = display.unwrap_or(&srgb);
    let size = Size { width, height };
    match unsafe { held(view) }.refresh(part, size, scale, scheme, ground, display) {
        Again::No => 0,
        Again::Next => 1,
        Again::Later => 2,
        Again::Moves => 3,
    }
}
