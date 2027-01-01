//! Worker requests for exact_world_models.h (LLP 1183.007 L6).
use super::{with_utf8, ExactWorldHandle};
use exact_game_hosted::Models;
use std::ptr;

pub struct ExactWorldModel {
    models: Models,
    place: String,
    limit: usize,
    bytes: Option<Vec<u8>>,
}

live_world! {
    /// Take a worker handle without lending the worker the canvas.
    ///
    /// # Safety
    /// The canvas must be null or live and place readable for place_len bytes.
    unsafe fn exact_world_model_begin(&session, place: *const u8, place_len: usize, limit: usize) -> *mut ExactWorldModel {
        let Some(models) = session.models() else {
            return ptr::null_mut();
        };
        let Some(place) = (unsafe { with_utf8(place, place_len, str::to_owned) }) else {
            return ptr::null_mut();
        };
        Box::into_raw(Box::new(ExactWorldModel {
            models, place, limit, bytes: Some(Vec::new()),
        }))
    }
}

/// # Safety
/// The caller exclusively owns the live request. Nonempty input must be
/// readable for len bytes and disjoint from the request.
#[no_mangle]
pub unsafe extern "C" fn exact_world_model_append(
    request: *mut ExactWorldModel,
    input: *const u8,
    len: usize,
) -> bool {
    let request = unsafe { &mut *request };
    let Some(bytes) = &mut request.bytes else {
        return false;
    };
    if len > request.limit - bytes.len() {
        request.bytes = None;
        return false;
    }
    if len != 0 {
        bytes.extend_from_slice(unsafe { std::slice::from_raw_parts(input, len) });
    }
    true
}

/// # Safety
/// Consume a live request exactly once, here or in finish.
#[no_mangle]
pub unsafe extern "C" fn exact_world_model_cancel(request: *mut ExactWorldModel) {
    drop(unsafe { Box::from_raw(request) });
}

impl ExactWorldModel {
    fn submit(self, load: bool) -> Result<Option<Vec<(String, f64)>>, String> {
        let bytes = self.bytes.ok_or_else(|| {
            format!(
                "the model exceeds {} bytes; load a smaller bundle",
                self.limit
            )
        })?;
        let bundle = if load {
            #[cfg(feature = "glb")]
            let bytes = model_bundle(bytes)?;
            Some(bytes)
        } else {
            None
        };
        self.models
            .change_model(&self.place, bundle)
            .map_err(|why| why.0)?
            .recv()
            .map_err(|_| "the world closed before drawing the model".to_owned())?
    }
}

#[cfg(feature = "glb")]
fn model_bundle(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if !bytes.starts_with(b"glTF") {
        return Ok(bytes);
    }
    let model = exact_game_glb::convert_with_ktx2(&bytes, "model.glb", 60, &Default::default())
        .map_err(|why| format!("{} {}", why.message, why.fix))?;
    drop(bytes);
    model
        .bundle()
        .map_err(|why| format!("{}: {}", why.code(), why.fix()))
}

/// # Safety
/// Consume a live request exactly once on a worker. The callback must accept
/// context and borrow the error bytes only until it returns.
#[no_mangle]
pub unsafe extern "C" fn exact_world_model_finish(
    request: *mut ExactWorldModel,
    load: bool,
    context: usize,
    answer: extern "C" fn(usize, bool, *const u8, usize),
) {
    finish(
        *unsafe { Box::from_raw(request) },
        load,
        context,
        None,
        answer,
    );
}

type Clip = extern "C" fn(usize, *const u8, usize, f64);

/// # Safety
/// As for exact_world_model_finish. Each clip name is borrowed only during the call.
#[no_mangle]
pub unsafe extern "C" fn exact_world_model_finish_with_clips(
    request: *mut ExactWorldModel,
    load: bool,
    context: usize,
    clip: Clip,
    answer: extern "C" fn(usize, bool, *const u8, usize),
) {
    finish(
        *unsafe { Box::from_raw(request) },
        load,
        context,
        Some(clip),
        answer,
    );
}

fn finish(
    request: ExactWorldModel,
    load: bool,
    context: usize,
    clip: Option<Clip>,
    answer: extern "C" fn(usize, bool, *const u8, usize),
) {
    match request.submit(load) {
        Ok(clips) => {
            if let (Some(clip), Some(list)) = (clip, &clips) {
                for (name, seconds) in list {
                    clip(context, name.as_ptr(), name.len(), *seconds);
                }
            }
            answer(context, clips.is_some(), ptr::null(), 0);
        }
        Err(why) => answer(context, false, why.as_ptr(), why.len()),
    }
}
