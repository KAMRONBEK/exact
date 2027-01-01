//! The functions of `exact.android.UniformNative`, which the host calls on one thread.
use crate::{
    bitmap::Bitmap,
    decode::Opened,
    first::{Ahead, First, Look, lent},
    looks::Looks,
    pace::Due,
    screen::Screen,
    surface::{hurry, is_needed},
    view::{Acts, Cards, Moved, View, log},
};
use exact_gpu_device::Size;
use exact_scene::{Array, Fill, Header, Placed, Revision};
use exact_uniform::{Card, LetterKey, Scheme};
use jni::objects::{JByteArray, JByteBuffer, JClass, JFloatArray, JIntArray, JObject, JString};
use jni::sys::{JNIEnv as RawEnv, jboolean, jfloat, jint, jintArray, jlong, jobject, jstring};
use jni::{Env, EnvUnowned, errors::LogErrorAndDefault};
use std::os::fd::{FromRawFd, OwnedFd};
use std::{
    cell::UnsafeCell,
    ffi::c_void,
    mem, ptr, slice,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::Receiver,
    },
    thread::{self, JoinHandle},
};

/// A revision, the engine's faces of Android's fonts when there are others than before, and the letters
/// in them that the revision brings, if [`First`] does not have those.
struct Given(Arc<Revision>, Option<Vec<String>>, Option<Vec<LetterKey>>);

/// What the host holds. The engine gives revisions on its own thread, and everything else is
/// called on the one that draws.
struct Open {
    given: Mutex<Vec<Given>>,
    /// A thread that reads the scene of this revision, which has all of it.
    first: Mutex<Option<(u64, JoinHandle<Option<First>>)>>,
    /// What that thread is to make besides, for the first scene.
    ahead: Mutex<Option<Ahead>>,
    /// Whether its device could not open, which the host did not wait for. Then nothing draws what is given.
    refused: Arc<AtomicBool>,
    view: UnsafeCell<View>,
}

/// A view that the host opened while its shaders were compiled, by its address, what tells that they are, and
/// [`Open::refused`].
type Compiles = (jlong, Receiver<()>, Arc<AtomicBool>);

static COMPILES: Mutex<Vec<Compiles>> = Mutex::new(vec![]);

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
        // SAFETY: `rows` gives this array of the revision, as `apply` says.
        let rows = unsafe { (self.rows)(self.revision, array as u32, &mut count) };
        if rows.is_null() || count == 0 {
            return vec![];
        }
        // SAFETY: The scene's table gives the layout of each array's rows, for C as for Rust.
        unsafe { slice::from_raw_parts(rows.cast::<T>(), count) }.to_vec()
    }
}

/// Takes a revision of the scene. The engine's library calls it by the address that
/// `UniformNative.apply` gives.
///
/// # Safety
/// `open` is open, `header` is the revision's, and `rows` gives the arrays of `revision`. `faces` is
/// null, or has the names of that many bytes, each with a line's end after it.
unsafe extern "C" fn apply(
    open: *const c_void,
    header: *const c_void,
    revision: *const c_void,
    rows: Rows,
    faces: *const u8,
    names: usize,
) {
    let (open, header) = unsafe { (&*open.cast::<Open>(), *header.cast::<Header>()) };
    if open.refused.load(Ordering::Relaxed) {
        return;
    }
    let revision = Revision::filled(header, &mut Lent { revision, rows });
    let faces = (!faces.is_null()).then(|| {
        let names = unsafe { slice::from_raw_parts(faces, names) };
        String::from_utf8_lossy(names)
            .lines()
            .map(String::from)
            .collect()
    });
    let revision = Arc::new(revision);
    let letters = (revision.header.whole == 0).then(|| lent(&revision));
    if letters.is_none() {
        let whole = revision.clone();
        let reads = thread::Builder::new().name("uniform scene".into());
        let ahead = open.ahead.lock().unwrap().take();
        let reads = reads.spawn(move || {
            hurry();
            First::read(&whole, ahead)
        });
        let reads = reads.ok();
        *open.first.lock().unwrap() = reads.map(|reads| (revision.header.revision, reads));
    }
    open.given
        .lock()
        .unwrap()
        .push(Given(revision, faces, letters));
}

/// # Safety
/// The host holds `open`, and the thread is the one that draws.
unsafe fn held<'a>(open: jlong) -> &'a mut View {
    let open = unsafe { &*(open as *const Open) };
    unsafe { &mut *open.view.get() }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_exact_android_UniformNative_apply(_: EnvUnowned, _: JClass) -> jlong {
    apply as *const () as jlong
}

/// Begins to open what [`Java_exact_android_UniformNative_open`] waits for, on any thread.
#[unsafe(no_mangle)]
pub extern "system" fn Java_exact_android_UniformNative_prepare(
    mut env: EnvUnowned,
    _: JClass,
    cache: JString,
) {
    let cache = env.with_env(|env| cache.try_to_string(env));
    View::prepare(cache.resolve::<LogErrorAndDefault>().into());
}

/// Waits until a view has its shaders, or says that it can never draw. Any thread but the one that draws calls it, once.
/// The view can be closed meanwhile.
#[unsafe(no_mangle)]
pub extern "system" fn Java_exact_android_UniformNative_compiled(
    _: EnvUnowned,
    _: JClass,
    view: jlong,
) -> jboolean {
    let mut all = COMPILES.lock().unwrap();
    let at = all.iter().position(|(of, ..)| *of == view);
    let compiles = at.map(|at| all.swap_remove(at));
    drop(all);
    // `open` has waited for any other.
    compiles.is_none_or(|(_, compiled, refused)| {
        let can = compiled.recv().is_ok();
        refused.store(!can, Ordering::Relaxed);
        can
    })
}

/// Opens a view that is expected to show its first scene at this scale and in these colours, and gives 0
/// if it cannot. The palette is the one that `colours` takes, or null.
#[unsafe(no_mangle)]
pub extern "system" fn Java_exact_android_UniformNative_open(
    mut env: EnvUnowned,
    _: JClass,
    cache: JString,
    scale: jfloat,
    dark: jboolean,
    palette: JIntArray,
) -> jlong {
    let cache = env.with_env(|env| cache.try_to_string(env));
    let palette = (!palette.is_null()).then(|| numbers(&mut env, &palette));
    let palette = palette.and_then(|palette| palette.try_into().ok());
    match View::open(cache.resolve::<LogErrorAndDefault>().into()) {
        Ok((mut view, compiled)) => {
            let look = Look {
                scheme: scheme(dark),
                scale,
                by: [0.; 2],
                fill: None,
                fields: false,
                face: false,
            };
            view.colours(palette);
            let tiles = view.tiles();
            let refused = Arc::<AtomicBool>::default();
            let open = Box::into_raw(Box::new(Open {
                given: Mutex::default(),
                first: Mutex::default(),
                ahead: Mutex::new(Some(Ahead {
                    look,
                    palette,
                    tiles,
                })),
                refused: refused.clone(),
                view: UnsafeCell::new(view),
            })) as jlong;
            let compiles = compiled.map(|compiled| (open, compiled, refused));
            COMPILES.lock().unwrap().extend(compiles);
            open
        }
        Err(why) => {
            log(&format!("The uniform renderer cannot draw here: {why}"));
            0
        }
    }
}

/// # Safety
/// The view is open, and is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_close(
    _: EnvUnowned,
    _: JClass,
    view: jlong,
) {
    drop(unsafe { Box::from_raw(view as *mut Open) });
}

/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_scroll(
    _: EnvUnowned,
    _: JClass,
    view: jlong,
    node: jint,
    x: jfloat,
    y: jfloat,
) {
    unsafe { held(view) }.scroll(node as u32, [x, y]);
}

/// Shows boxes of that revision where the host has them. `boxes` has ten numbers for each: its node, and as
/// the bits of floats its left and top in its parent, its width and height, the same four of what clips its
/// content, and the height of what scrolls in it.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_place(
    mut env: EnvUnowned,
    _: JClass,
    open: jlong,
    revision: jlong,
    boxes: JIntArray,
) {
    let boxes = numbers(&mut env, &boxes);
    let boxes = boxes
        .as_chunks::<10>()
        .0
        .iter()
        .map(|&[node, ref at @ ..]| {
            let [x, y, width, height, left, top, wide, high, content] =
                at.map(|bits| f32::from_bits(bits as u32));
            Placed {
                node: node as u32,
                frame: [x, y, width, height],
                clip: [left, top, wide, high],
                content,
            }
        });
    unsafe { up_to(open, revision) }.place(boxes);
}

/// Gives the palette of the platform's colours, as `ExactDynamicPalette` reads it.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_colours(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    palette: JIntArray,
) {
    let palette = numbers(&mut env, &palette).try_into().ok();
    unsafe { held(view) }.colours(palette);
}

/// Gives the app's vector drawings, as `bake-vectors` of `exact-android-tool` writes them.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_drawings(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    catalogue: JByteArray,
) {
    env.with_env(|env| -> jni::errors::Result<_> {
        let catalogue = env.convert_byte_array(&catalogue)?;
        unsafe { held(view) }.drawings(&catalogue);
        Ok(())
    })
    .resolve::<LogErrorAndDefault>()
}

/// Forgets the page for 0 or the dialog or sheet `top`, whose view is gone.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_end(
    _: EnvUnowned,
    _: JClass,
    view: jlong,
    top: jint,
) {
    unsafe { held(view) }.end(top as u32);
}

/// The name of a font that is in the app and that the scene of a revision uses, or null when the
/// renderer has them all. The host answers with [`Java_exact_android_UniformNative_font`].
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_face(
    env: EnvUnowned,
    _: JClass,
    open: jlong,
    revision: jlong,
) -> jstring {
    string(env, unsafe { up_to(open, revision) }.face())
}

/// Gives a font of the app by that name: its file, or null if the app has none, the number of the
/// font in the file, and its axes as the end of a name has them. With -1 for the number the host draws each
/// letter of it.
///
/// # Safety
/// The view is open, and the buffer is direct.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_font(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    face: JString,
    file: JByteBuffer,
    index: jint,
    axes: JString,
) {
    env.with_env(|env| -> jni::errors::Result<_> {
        let (face, axes) = (face.try_to_string(env)?, axes.try_to_string(env)?);
        let file = match file.is_null() {
            true => None,
            false => Some(unsafe { bytes(env, &file) }?.to_vec()),
        };
        unsafe { held(view) }.font(face, file, index.try_into().ok(), &axes);
        Ok(())
    })
    .resolve::<LogErrorAndDefault>()
}

/// Asks the host to draw a glyph: gives its number, its size and the name of its face with a space
/// between them, or null when there is none.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_wanted(
    env: EnvUnowned,
    _: JClass,
    view: jlong,
) -> jstring {
    string(env, unsafe { held(view) }.wanted().as_ref())
}

/// Gives a bitmap of the glyph that [`Java_exact_android_UniformNative_wanted`] gave last, like that of
/// a picture, and its left, top, right and bottom in CSS pixels from the pen.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_letter(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    bitmap: JObject,
    edges: JFloatArray,
) {
    env.with_env(|env| -> jni::errors::Result<_> {
        let mut at = [0.; 4];
        edges.get_region(env, 0, &mut at)?;
        if let Some(bitmap) = Bitmap::of(env, &bitmap)? {
            unsafe { held(view) }.draw(bitmap, at);
        }
        Ok(())
    })
    .resolve::<LogErrorAndDefault>()
}

/// Gives the edges of that glyph, as [`letters::form`] reads them, in the place of a bitmap.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_edges(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    edges: JFloatArray,
) {
    env.with_env(|env| -> jni::errors::Result<_> {
        let mut numbers = vec![0.; edges.len(env)?];
        edges.get_region(env, 0, &mut numbers)?;
        unsafe { held(view) }.edges(&numbers);
        Ok(())
    })
    .resolve::<LogErrorAndDefault>()
}

/// # Safety
/// The buffer is direct, and nothing writes it while the caller reads it.
unsafe fn bytes<'a>(env: &Env, buffer: &'a JByteBuffer) -> jni::errors::Result<&'a [u8]> {
    let at = env.get_direct_buffer_address(buffer)?;
    let room = env.get_direct_buffer_capacity(buffer)?;
    // SAFETY: The direct buffer has this many bytes.
    Ok(unsafe { slice::from_raw_parts(at, room) })
}

/// Gives a picture that the scene names by `source`: a bitmap that does not change, of four bytes for
/// each pixel, its colours multiplied by its alpha.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_picture(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    source: JString,
    bitmap: JObject,
) {
    env.with_env(|env| -> jni::errors::Result<_> {
        let source = source.try_to_string(env)?;
        if let Some(bitmap) = Bitmap::of(env, &bitmap)? {
            unsafe { held(view) }.picture(&source, bitmap);
        }
        Ok(())
    })
    .resolve::<LogErrorAndDefault>()
}

/// Opens the file of a picture, `bytes` or what `file` has, and gives what [`Opened`] says of it. 0 if only
/// Java's decoder can read it.
#[unsafe(no_mangle)]
pub extern "system" fn Java_exact_android_DecoderNative_open(
    mut env: EnvUnowned,
    _: JClass,
    bytes: JByteArray,
    file: jint,
    into: JIntArray,
) -> jlong {
    env.with_env(|env| -> jni::errors::Result<_> {
        let bytes = match bytes.is_null() {
            true => vec![],
            false => env.convert_byte_array(&bytes)?,
        };
        // SAFETY: The caller gives it away, or has none.
        let file = (file >= 0).then(|| unsafe { OwnedFd::from_raw_fd(file) });
        let Some((opened, info)) = Opened::new(bytes, file) else {
            return Ok(0);
        };
        into.set_region(env, 0, &info)?;
        Ok(Box::into_raw(opened) as jlong)
    })
    .resolve::<LogErrorAndDefault>()
}

/// # Safety
/// The file is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_DecoderNative_sampled(
    _: EnvUnowned,
    _: JClass,
    opened: jlong,
    sample: jint,
) -> jlong {
    let [width, height] = unsafe { &*(opened as *const Opened) }.sampled(sample);
    i64::from(width) << 32 | i64::from(height)
}

/// Writes it into a bitmap, or into none, and closes it.
///
/// # Safety
/// The file is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_DecoderNative_decode(
    mut env: EnvUnowned,
    _: JClass,
    opened: jlong,
    bitmap: JObject,
) -> jboolean {
    env.with_env(|env| -> jni::errors::Result<_> {
        let opened = unsafe { Box::from_raw(opened as *mut Opened) };
        Ok(!bitmap.is_null() && opened.decode(env, &bitmap))
    })
    .resolve::<LogErrorAndDefault>()
}

/// Says which elements a pointer is over and what they show for that, as [`Looks::read`] has it.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_looks(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    looks: JIntArray,
) {
    unsafe { held(view) }.set_looks(Looks::read(&numbers(&mut env, &looks)));
}

/// Names all text fields in scrollers, which whole frames show from pictures.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_fields(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    nodes: JIntArray,
) {
    let nodes: Vec<u32> = numbers(&mut env, &nodes)
        .iter()
        .map(|node| *node as u32)
        .collect();
    unsafe { held(view) }.set_fields(&nodes);
}

/// Whether there is no picture of one of them.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_lacks(
    _: EnvUnowned,
    _: JClass,
    view: jlong,
    node: jint,
) -> jboolean {
    unsafe { held(view) }.lacks_field(node as u32)
}

/// Gives a picture of one of them, or of a control, which has another for each frame while it `moves`.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_field(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    node: jint,
    bitmap: JObject,
    moves: jboolean,
) {
    env.with_env(|env| -> jni::errors::Result<_> {
        if let Some(bitmap) = Bitmap::of(env, &bitmap)? {
            unsafe { held(view) }.draw_field(node as u32, &bitmap, moves);
        }
        Ok(())
    })
    .resolve::<LogErrorAndDefault>()
}

/// Forgets a picture that the scene names no more.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_forget(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    source: JString,
) {
    env.with_env(|env| -> jni::errors::Result<_> {
        unsafe { held(view) }.forget(&source.try_to_string(env)?);
        Ok(())
    })
    .resolve::<LogErrorAndDefault>()
}

/// Drops the pixels of a picture that the host has no room for. Whether no thread reads them.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_drop(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    source: JString,
) -> bool {
    env.with_env(|env| -> jni::errors::Result<_> {
        Ok(unsafe { held(view) }.drop(&source.try_to_string(env)?))
    })
    .resolve::<LogErrorAndDefault>()
}

/// Lets go of what only the next scroll could use, once nothing was drawn for a while. Says whether a
/// whole frame is on the screen, so that the host's window shows nothing.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_rest(
    _: EnvUnowned,
    _: JClass,
    view: jlong,
) -> jboolean {
    unsafe { held(view) }.rest()
}

/// The source of a picture that the renderer has no more use for now, or null. The host can let go of its
/// bitmap too, if it can give it again. After null, pictures made since are for the next time.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_letGo(
    env: EnvUnowned,
    _: JClass,
    view: jlong,
) -> jstring {
    string(env, unsafe { held(view) }.let_go())
}

/// The source of a picture that the renderer let go of and that is to be given again, or null.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_missing(
    env: EnvUnowned,
    _: JClass,
    view: jlong,
) -> jstring {
    string(env, unsafe { held(view) }.missing())
}

fn string(mut env: EnvUnowned, text: Option<&String>) -> jstring {
    env.with_env(|env| -> jni::errors::Result<_> {
        text.map_or(Ok(ptr::null_mut()), |text| {
            Ok(env.new_string(text)?.into_raw())
        })
    })
    .resolve::<LogErrorAndDefault>()
}

/// Says what time it is, in milliseconds, before each refresh in an app whose drawings can have a
/// transition. With `still`, one that changes is at its end at once.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_course(
    _: EnvUnowned,
    _: JClass,
    view: jlong,
    now: jlong,
    still: jboolean,
) {
    unsafe { held(view) }.course(now as f64 / 1000., still);
}

/// Plans and draws what the page for 0, or the open dialog `top`, shows at a revision. Gives 1 if it is
/// to be called again for the next refresh, and with that 2 if [`Java_exact_android_UniformNative_missing`]
/// has a picture and 4 if [`Java_exact_android_UniformNative_gone`] has textures. `moves` has five numbers
/// for each box in it that the host moves: its node, how far right and down in device pixels, its
/// colour as 0xAARRGGBB, and how opaque it is, of 255.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_refresh(
    mut env: EnvUnowned,
    _: JClass,
    open: jlong,
    top: jint,
    revision: jlong,
    width: jint,
    height: jint,
    scale: jfloat,
    dark: jboolean,
    ground: jint,
    moves: JIntArray,
) -> jint {
    let moves = moved(&mut env, &moves);
    let Some(size) = size(width, height) else {
        return 0;
    };
    let view = unsafe { up_to(open, revision) };
    let more = view.refresh(top as u32, size, scale, scheme(dark), opaque(ground), moves);
    news(view, more)
}

/// Takes the `Surface` beneath the host's view, which shows whole frames, or null when that is gone.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_window(
    env: *mut RawEnv,
    _: JClass,
    view: jlong,
    surface: jobject,
) {
    let screen = match surface.is_null() {
        true => None,
        false => unsafe { Screen::open(env.cast(), surface.cast()) },
    };
    unsafe { held(view) }.window(screen);
}

/// Draws the page as one frame of that surface, and gives what
/// [`Java_exact_android_UniformNative_refresh`] does for it. Or it gives -1 and draws nothing, when the
/// page shows a box that only the host can draw. The host stretches the scroller `pulled`, or none for 0:
/// `x` and `y` are how much is added to the scale at its left and its top, or below 0 at its right and its
/// bottom. The frame shows from the first refresh of the screen that is not before `due`, if the window
/// system has it `by` then, and a refresh takes so long, all on `System.nanoTime`'s clock. For a `due` of 0
/// it shows at once, and the window system has it when this returns.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_whole(
    mut env: EnvUnowned,
    _: JClass,
    open: jlong,
    revision: jlong,
    width: jint,
    height: jint,
    scale: jfloat,
    dark: jboolean,
    ground: jint,
    moves: JIntArray,
    pulled: jint,
    x: jfloat,
    y: jfloat,
    due: jlong,
    by: jlong,
    refresh: jlong,
    preview: JIntArray,
) -> jint {
    let preview = cards(&numbers(&mut env, &preview));
    let moves = moved(&mut env, &moves);
    let (Some(size), Some(ground)) = (size(width, height), opaque(ground)) else {
        return -1;
    };
    let view = unsafe { up_to(open, revision) };
    let pulled = (pulled != 0).then_some((pulled as u32, [x, y]));
    match view.whole(
        size,
        scale,
        scheme(dark),
        ground,
        Acts {
            moves,
            pulled,
            preview,
        },
        Due {
            from: due,
            by,
            refresh,
        },
    ) {
        Some(more) => news(view, more),
        None => -1,
    }
}

fn numbers(env: &mut EnvUnowned, array: &JIntArray) -> Vec<jint> {
    let numbers = env.with_env(|env| -> jni::errors::Result<_> {
        let mut out = vec![0; array.len(env)?];
        array.get_region(env, 0, &mut out)?;
        Ok(out)
    });
    numbers.resolve::<LogErrorAndDefault>()
}

fn moved(env: &mut EnvUnowned, moves: &JIntArray) -> Vec<Moved> {
    let moves = numbers(env, moves);
    let moves = moves.as_chunks::<5>().0.iter();
    let moves = moves.map(|&[node, x, y, fill, shown]| Moved {
        node: node as u32,
        by: [x, y],
        fill: (fill as u32).rotate_left(8),
        shown: shown as u8,
    });
    moves.collect()
}

/// Thirteen numbers for each of two pages, or none. All but the first two are the bits of floats.
fn cards(numbers: &[jint]) -> Option<Cards> {
    let [below, above] = numbers.as_chunks::<13>().0 else {
        return None;
    };
    let card = |&[node, ground, ref rest @ ..]: &[jint; 13]| {
        let [scale, right, down, x, y, shown, radius, line @ .., dim] =
            rest.map(|number| f32::from_bits(number as u32));
        // Without a page there is no colour.
        let ground = opaque(ground).unwrap_or_default();
        let card = Card {
            scale,
            pivot: [right, down],
            by: [x, y],
            opaque: shown,
            radius,
            line,
            dim,
            ground: ground.map(|part| f32::from(part) / 255.),
        };
        (node as u32, card)
    };
    Some([card(below), card(above)])
}

fn size(width: jint, height: jint) -> Option<Size> {
    (width > 0 && height > 0).then_some(Size {
        width: width as u32,
        height: height as u32,
    })
}

fn scheme(dark: jboolean) -> Scheme {
    if dark { Scheme::Dark } else { Scheme::Light }
}

/// The red, green and blue of a colour that nothing shows through.
fn opaque(colour: jint) -> Option<[u8; 3]> {
    let [alpha, red, green, blue] = colour.to_be_bytes();
    (alpha == 255).then_some([red, green, blue])
}

fn news(view: &View, more: bool) -> jint {
    let [missing, gone, controls] = view.asks();
    let more = jint::from(more) | jint::from(missing) << 1;
    more | jint::from(gone) << 2 | jint::from(controls) << 3
}

/// Draws a box of the scene that the last refresh showed, for [`Java_exact_android_UniformNative_shown`],
/// before the host takes it away. Whether to call this again once the host has drawn the controls in it, which
/// [`Java_exact_android_UniformNative_controls`] gives.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_still(
    _: EnvUnowned,
    _: JClass,
    view: jlong,
    node: jint,
    width: jint,
    height: jint,
) -> jboolean {
    let size = Size {
        width: width as u32,
        height: height as u32,
    };
    unsafe { held(view) }.still(node as u32, size)
}

/// Keeps a page that is about to leave the scene for the whole frames that name it among what moves. False if the last
/// one did not show it.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_keep(
    _: EnvUnowned,
    _: JClass,
    view: jlong,
    node: jint,
) -> jboolean {
    unsafe { held(view) }.keep(node as u32)
}

/// The nodes of the controls that show and that the host is to draw with
/// [`Java_exact_android_UniformNative_field`]. Then it calls again what drew them.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_controls(
    env: EnvUnowned,
    _: JClass,
    view: jlong,
) -> jintArray {
    let wanted = unsafe { held(view) }.wanted_controls();
    array(env, wanted.into_iter().map(|node| node as jint).collect())
}

fn array(mut env: EnvUnowned, numbers: Vec<jint>) -> jintArray {
    env.with_env(|env| -> jni::errors::Result<_> {
        let out = env.new_int_array(numbers.len())?;
        out.set_region(env, 0, &numbers)?;
        Ok(out.into_raw())
    })
    .resolve::<LogErrorAndDefault>()
}

/// Writes what the last refresh shows of the page for 0, of a dialog or of a box that moves, as
/// [`Surface::shown`](crate::surface::Surface::shown) does. Gives how many numbers that is, and writes none
/// where `into` has not as many.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_shown(
    mut env: EnvUnowned,
    _: JClass,
    view: jlong,
    node: jint,
    into: JIntArray,
) -> jint {
    let shown = unsafe { held(view) }.shown(node as u32);
    env.with_env(|env| -> jni::errors::Result<_> {
        if shown.len() <= into.len(env)? {
            into.set_region(env, 0, &shown)?;
        }
        Ok(shown.len() as jint)
    })
    .resolve::<LogErrorAndDefault>()
}

/// The textures that are gone since the last call.
///
/// # Safety
/// The view is open.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_gone(
    env: EnvUnowned,
    _: JClass,
    view: jlong,
) -> jintArray {
    array(env, unsafe { held(view) }.gone())
}

#[link(name = "android")]
unsafe extern "C" {
    fn AHardwareBuffer_toHardwareBuffer(env: *mut RawEnv, buffer: *mut c_void) -> jobject;
}

/// Gives the `HardwareBuffer` that a tile's texture was drawn into, once, or null.
///
/// # Safety
/// `view` is open, and the thread is the one that draws.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_exact_android_UniformNative_tile(
    env: EnvUnowned,
    _: JClass,
    view: jlong,
    texture: jint,
) -> jobject {
    match unsafe { held(view) }.tile(texture as u32) {
        // SAFETY: The buffer is live, and Java's object holds it from here on.
        Some(memory) => unsafe { AHardwareBuffer_toHardwareBuffer(env.as_raw(), memory.as_ptr()) },
        None => ptr::null_mut(),
    }
}

/// The view, with the scene of a revision.
///
/// # Safety
/// The view is open.
unsafe fn up_to<'a>(open: jlong, revision: jlong) -> &'a mut View {
    let view = unsafe { held(open) };
    // Those after it are for a scene that the host does not show yet.
    let open = unsafe { &*(open as *const Open) };
    let mut given = open.given.lock().unwrap();
    let later = given.partition_point(|Given(given, ..)| given.header.revision <= revision as u64);
    let later = given.split_off(later);
    let given = mem::replace(&mut *given, later);
    if !given.is_empty() {
        is_needed();
    }
    for Given(revision, faces, letters) in given {
        if let Some(faces) = faces {
            view.faces(faces);
        }
        let mut first = open.first.lock().unwrap();
        let first = first.take_if(|(of, _)| *of == revision.header.revision);
        // Without what the thread has read, the view reads the scene itself and says what is wrong.
        let mut first = first.and_then(|(_, reads)| reads.join().ok().flatten());
        let read = || first.as_mut().map(|first| mem::take(&mut first.letters));
        let letters = letters.or_else(read).unwrap_or_else(|| lent(&revision));
        view.apply(&revision, first, letters);
    }
    view
}
