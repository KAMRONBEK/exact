//! The C interface between a window and an app's library. One thread opens a session, makes
//! every call on it and closes it. The window declares the same functions in
//! `host/linux/src/desktop/surface/library.rs`.
//!
//! A failure or a panic ends the surface and not the app: later calls do nothing, and the
//! reason waits at [`exact_linux_surface_take_v1`].
use super::{Again, Canvas, Make, Report};
use exact_gpu_surface::{
    Edit, Input, Key, Link, Modifiers, Phase, Pinch, Pointer, PointerKind, Wheel,
};
use exact_gpu_vulkan::VulkanDevice;
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

/// One surface or game of an app: its name in `app.json`, what draws it and its shaders.
pub struct Row {
    name: &'static str,
    pub(super) kind: Kind,
    pub(super) shaders: &'static [u8],
}
pub(super) enum Kind {
    Surface(Make),
    #[cfg(all(feature = "games", target_os = "linux"))]
    Game(crate::games::Game),
}
impl Row {
    /// # Safety
    /// `exact_gpu_bake::bake_surface` wrote `shaders` for `exact_gpu_bake::Spirv`, and nothing has
    /// changed them since. The driver trusts them.
    pub const unsafe fn new(name: &'static str, make: Make, shaders: &'static [u8]) -> Self {
        Self {
            name,
            kind: Kind::Surface(make),
            shaders,
        }
    }
    /// The shaders are empty for a game that draws with none.
    ///
    /// # Safety
    /// `exact-game-bake` wrote and verified `shaders` for Vulkan, and nothing has changed them
    /// since. The driver trusts them.
    #[cfg(all(feature = "games", target_os = "linux"))]
    pub const unsafe fn game(
        name: &'static str,
        game: crate::games::Game,
        shaders: &'static [u8],
    ) -> Self {
        Self {
            name,
            kind: Kind::Game(game),
            shaders,
        }
    }
    pub(super) fn name(&self) -> &'static str {
        self.name
    }
    /// Registers the manifest that the row's own bundle ends with.
    pub(super) fn register(&self, gpu: &mut VulkanDevice, manifest: &[u8]) -> Result<(), String> {
        if !self.shaders.ends_with(manifest) {
            return Err("The shaders are not those of this surface. Build the app again.".into());
        }
        let shaders = exact_gpu_manifest::decode_vulkan_manifest(manifest)?;
        // SAFETY: `new` and `game` promise that they are baked and validated.
        unsafe { gpu.register_shaders(shaders) }
    }
}

#[cfg(windows)]
#[path = "files.rs"]
mod files;

/// How a surface reaches the window that shows it.
#[repr(C)]
pub struct Host {
    pub context: *mut c_void,
    /// Asks for a frame, from any thread.
    pub signal: extern "C" fn(*mut c_void),
    /// Transfers one owned read handle, INVALID_HANDLE_VALUE for a missing grant, or null on other failures.
    #[cfg(windows)]
    pub open_file: extern "C" fn(*mut c_void, *const u8, usize) -> *mut c_void,
    /// Gives the context back once no thread of the app can call `signal`.
    pub release: extern "C" fn(*mut c_void),
}
// SAFETY: The window takes `signal` from any thread, and `release` once from the last one.
unsafe impl Send for Host {}
// SAFETY: As above.
unsafe impl Sync for Host {}
impl Drop for Host {
    fn drop(&mut self) {
        (self.release)(self.context);
    }
}

pub struct Session {
    canvas: Option<Canvas>,
    /// Holds what the surface sent, also after its end.
    link: Option<Link>,
    /// Why the surface ended, until the window takes it.
    error: Option<String>,
    /// What the surface was doing when it ended.
    ended: Option<Box<Report>>,
    /// The text that the last take gave.
    taken: String,
    /// The text cursor that the window has.
    cursor: Option<[f32; 3]>,
}
impl Session {
    fn run<T>(&mut self, call: impl FnOnce(&mut Canvas) -> Result<T, String>) -> Option<T> {
        let canvas = self.canvas.as_mut()?;
        let mut answered = false;
        let ran = guard(|| {
            let answer = call(canvas);
            answered = true;
            answer
        });
        match ran {
            Ok(value) => Some(value),
            Err(why) => {
                self.error = Some(why);
                self.ended = Some(ended(canvas.report.clone(), answered));
                // The surface's own code runs when it drops.
                let canvas = self.canvas.take();
                let _ = guard(|| {
                    drop(canvas);
                    Ok(())
                });
                None
            }
        }
    }
}

fn ended(mut report: Report, answered: bool) -> Box<Report> {
    if !answered {
        report.reason = "panic";
    }
    Box::new(report)
}

fn guard<T>(call: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(call)).unwrap_or_else(|panic| {
        let text = panic.downcast_ref::<String>().map(String::as_str);
        let text = text.or_else(|| panic.downcast_ref::<&str>().copied());
        Err(format!(
            "The surface panicked: {}",
            text.unwrap_or("unknown")
        ))
    })
}

/// # Safety
/// `ptr` is readable for `len` bytes until the caller of this function returns.
unsafe fn bytes<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if len == 0 {
        return &[];
    }
    // SAFETY: Passed on from the caller.
    unsafe { std::slice::from_raw_parts(ptr, len) }
}

fn utf8(bytes: &[u8]) -> Result<&str, String> {
    std::str::from_utf8(bytes).map_err(|e| e.to_string())
}

/// Opens the surface called `name`. The answer is never null.
///
/// # Safety
/// The name is readable during the call. `host` works from any thread until its release.
pub unsafe fn open(rows: &'static [Row], name: *const u8, len: usize, host: Host) -> *mut Session {
    // SAFETY: The caller keeps the name readable.
    let name = unsafe { bytes(name, len) };
    #[cfg(windows)]
    let host = Arc::new(host);
    #[cfg(windows)]
    let files = host.clone();
    let signal = Arc::new(move || {
        let host = &host;
        (host.signal)(host.context)
    });
    let link = Link::new(signal.clone());
    #[cfg(windows)]
    // SAFETY: The window transfers one owned read handle on success.
    unsafe {
        files::install(&link, move |name, len| {
            (files.open_file)(files.context, name, len)
        })
    };
    let (mut report, mut answered) = (Report::default(), false);
    let opened = guard(|| {
        let canvas = Canvas::open_link(rows, utf8(name)?, link, signal, &mut report);
        answered = true;
        canvas
    });
    let (canvas, error, ended) = match opened {
        Ok(canvas) => (Some(canvas), None, None),
        Err(why) => (None, Some(why), Some(ended(report, answered))),
    };
    Box::into_raw(Box::new(Session {
        link: canvas.as_ref().map(|canvas| canvas.link.clone()),
        canvas,
        error,
        ended,
        taken: String::new(),
        cursor: None,
    }))
}

/// Passes the `canvas`'s arguments (0), a message (1), or what an input method drafts (2) or
/// commits (3). A partial mark (4) prefixes the draft with two little-endian UTF-16 offsets. The
/// folder for the save of a game (5) comes before the first frame. With the `models` feature it also
/// names the place in a game (6) that the next call fills with a converted model (7) or empties (8).
/// `at` is then the number of the request.
///
/// # Safety
/// The session is open and this is its thread. The bytes are readable during the call.
#[no_mangle]
pub unsafe extern "C" fn exact_linux_surface_pass_v1(
    session: *mut Session,
    at: u64,
    kind: u8,
    ptr: *const u8,
    len: usize,
) {
    // SAFETY: The caller's guarantees.
    let (session, bytes) = unsafe { (&mut *session, bytes(ptr, len)) };
    session.run(|canvas| {
        if kind == 0 {
            canvas.args(bytes);
            return Ok(());
        }
        #[cfg(target_os = "linux")]
        if kind == 5 {
            use std::os::unix::ffi::OsStrExt;
            return canvas.folder(std::ffi::OsStr::from_bytes(bytes).as_ref());
        }
        #[cfg(all(feature = "models", target_os = "linux"))]
        if let 6..=8 = kind {
            return canvas.model(at, kind, bytes);
        }
        let edit = match kind {
            2 => {
                let text = utf8(bytes)?;
                Edit::Compose {
                    text: text.into(),
                    marked: [0, text.encode_utf16().count() as u32],
                }
            }
            3 => Edit::Commit(utf8(bytes)?.into()),
            4 => {
                let Some((range, text)) = bytes.split_first_chunk::<8>() else {
                    return Err("Missing marked range".into());
                };
                let start = u32::from_le_bytes(range[..4].try_into().unwrap());
                let end = u32::from_le_bytes(range[4..].try_into().unwrap());
                Edit::Compose {
                    text: utf8(text)?.into(),
                    marked: [start, end],
                }
            }
            _ => return canvas.post(at, utf8(bytes)?),
        };
        canvas.input(at, Input::Edit(&edit))
    });
}

/// Passes the press or release of a key by its `code` and `key` in UTF-8. The bits of `flags` are
/// shift, control, alt and meta.
///
/// # Safety
/// The session is open and this is its thread. Both texts are readable during the call.
#[no_mangle]
pub unsafe extern "C" fn exact_linux_surface_key_v1(
    session: *mut Session,
    at: u64,
    down: bool,
    flags: u8,
    code: *const u8,
    code_len: usize,
    key: *const u8,
    key_len: usize,
) {
    // SAFETY: The caller's guarantees.
    let (session, code, key) =
        unsafe { (&mut *session, bytes(code, code_len), bytes(key, key_len)) };
    session.run(|canvas| {
        let key = Key {
            key: utf8(key)?,
            modifiers: modifiers(flags),
            ..Key::new(utf8(code)?, down)
        };
        canvas.input(at, Input::Key(key))
    });
}

fn modifiers(flags: u8) -> Modifiers {
    let held = |bit: u8| flags >> bit & 1 == 1;
    Modifiers {
        shift: held(0),
        control: held(1),
        alt: held(2),
        meta: held(3),
    }
}

/// Passes a pointer (0), a turn of the wheel (1) or a pinch (2) at `x` and `y` in points.
///
/// `phase` counts down, move, up, cancel, hover and leave from 0, and is 255 for a wheel with
/// steps. The low bits of `flags` are shift, control, alt and meta. The next one says whether a wheel
/// is precise. For a pointer the two above those four are 0 for the mouse, 1 for a finger and 2 for
/// a pen. `dx` and `dy` are the wheel's points, and `dx` is the pinch's scale.
///
/// # Safety
/// The session is open and this is its thread.
#[no_mangle]
pub unsafe extern "C" fn exact_linux_surface_point_v1(
    session: *mut Session,
    at: u64,
    kind: u8,
    phase: u8,
    contact: u8,
    button: u8,
    flags: u8,
    x: f32,
    y: f32,
    dx: f32,
    dy: f32,
) {
    // SAFETY: The caller's guarantees.
    let session = unsafe { &mut *session };
    let place = [x, y];
    let step = [
        Phase::Down,
        Phase::Move,
        Phase::Up,
        Phase::Cancel,
        Phase::Hover,
        Phase::Leave,
    ]
    .get(usize::from(phase))
    .copied();
    let modifiers = modifiers(flags);
    let input = match (kind, step) {
        (0, Some(phase)) => Input::Pointer(Pointer {
            phase,
            at: place,
            contact,
            button,
            modifiers,
            kind: match flags >> 4 {
                0 => PointerKind::Mouse,
                1 => PointerKind::Touch,
                _ => PointerKind::Pen,
            },
        }),
        (1, phase) => Input::Wheel(Wheel {
            at: place,
            delta: [dx, dy],
            precise: flags >> 4 & 1 == 1,
            phase,
            momentum: false,
            modifiers,
        }),
        (2, Some(phase)) => Input::Pinch(Pinch {
            at: place,
            scale: dx,
            phase,
        }),
        _ => return,
    };
    session.run(|canvas| canvas.input(at, input));
}

/// Tells that the window lost (0) or got (1) the focus, or that the canvas hid (2) or shows (3).
///
/// # Safety
/// The session is open and this is its thread.
#[no_mangle]
pub unsafe extern "C" fn exact_linux_surface_state_v1(session: *mut Session, at: u64, state: u8) {
    // SAFETY: The caller's guarantees.
    let session = unsafe { &mut *session };
    session.run(|canvas| match state {
        0 | 1 => canvas.input(at, Input::Focus(state == 1)),
        _ => canvas.show(state == 3),
    });
}

/// Draws if anything asks for it, and answers when to call again: 0 when only a signal or a
/// call asks for more, 1 on the display's next update, or else a time on the clock of `at`.
/// `rgba` becomes the new picture's rows of RGBA8, or null when the last one stays. It is
/// readable until the next call on this session.
///
/// # Safety
/// The session is open and this is its thread. `rgba` is writable.
#[no_mangle]
pub unsafe extern "C" fn exact_linux_surface_frame_v1(
    session: *mut Session,
    width: u32,
    height: u32,
    scale: f32,
    at: u64,
    period: u64,
    rgba: *mut *const u8,
) -> u64 {
    // SAFETY: The caller's guarantees.
    let session = unsafe { &mut *session };
    let drawn = session.run(|canvas| {
        let (picture, again) = canvas.frame([width, height], scale, at, period)?;
        let picture = picture.map_or(std::ptr::null(), <[u8]>::as_ptr);
        Ok((picture, again))
    });
    let (picture, again) = drawn.unwrap_or((std::ptr::null(), Again::Rest));
    // SAFETY: The caller lends a writable place.
    unsafe { *rgba = picture };
    match again {
        Again::Rest => 0,
        Again::Frame => 1,
        Again::At(at) => at.max(2),
    }
}

/// Takes the oldest message (0), the newest record (1), the newest description (2), the reason why
/// the surface ended (3), or the left edge, the top and the height of the text cursor (4), with a
/// space between two of them. A test also asks for the names (5) of the adapter and, after the end, of
/// the step that failed and the reason, each on a line. With the `models` feature it takes the oldest
/// answer to a request (6): its number, and `loaded` with the seconds, the bytes of the name and the
/// name of each animation, `emptied`, or `failed` with the reason. The text is readable until the next
/// take.
///
/// # Safety
/// The session is open and this is its thread. `ptr` and `len` are writable.
#[no_mangle]
pub unsafe extern "C" fn exact_linux_surface_take_v1(
    session: *mut Session,
    kind: u8,
    ptr: *mut *const u8,
    len: *mut usize,
) -> bool {
    // SAFETY: The caller's guarantees.
    let session = unsafe { &mut *session };
    let link = session.link.as_ref();
    let told = match kind {
        0 => link.and_then(Link::take_message),
        1 => session.canvas.as_mut().and_then(Canvas::take_record),
        2 => link.and_then(Link::take_description),
        4 => {
            let cursor = link.and_then(Link::text_cursor);
            let moved = cursor.filter(|_| session.cursor != cursor);
            session.cursor = cursor;
            moved.map(|[x, y, height]| format!("{x} {y} {height}"))
        }
        5 => Some(match (&session.ended, &session.canvas) {
            (Some(ended), _) => lines(&ended.adapter, ended.step, ended.reason),
            (None, canvas) => {
                let adapter = canvas.as_ref().map(|c| c.report.adapter.as_str());
                lines(adapter.unwrap_or_default(), "", "")
            }
        }),
        #[cfg(all(feature = "models", target_os = "linux"))]
        6 => session.canvas.as_mut().and_then(Canvas::take_model),
        _ => session.error.take(),
    };
    let Some(text) = told else {
        return false;
    };
    // SAFETY: The caller lends two writable places.
    unsafe { give(session, text, ptr, len) };
    true
}

fn lines(adapter: &str, step: &str, reason: &str) -> String {
    let adapter = adapter.replace(char::is_control, " ");
    format!("{adapter}\n{step}\n{reason}")
}

/// # Safety
/// `ptr` and `len` are writable.
unsafe fn give(session: &mut Session, text: String, ptr: *mut *const u8, len: *mut usize) {
    session.taken = text;
    // SAFETY: Passed on from the caller.
    unsafe {
        *ptr = session.taken.as_ptr();
        *len = session.taken.len();
    }
}

/// Ends the surface. A wake after this does nothing.
///
/// # Safety
/// The session is open, this is its thread, and no call follows.
#[no_mangle]
pub unsafe extern "C" fn exact_linux_surface_close_v1(session: *mut Session) {
    // SAFETY: `open` made it with `Box::into_raw`.
    let session = unsafe { Box::from_raw(session) };
    let _ = guard(|| {
        drop(session);
        Ok(())
    });
}
