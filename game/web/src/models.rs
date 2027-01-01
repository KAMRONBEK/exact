//! Models an app hands to a page while its world runs (LLP 1183.007 L6). Only a
//! game that expands [`export_models!`](crate::export_models) links them.

use crate::{GameSession, Refusal, Session, Uploads};

/// Exports a game's reserved model places. `$reserve` is a
/// `fn(&mut GameSession) -> Result<Uploads, Refusal>`, which runs once after
/// `make`: it adds the producer with [`GameSession::reserve`], or gives
/// [`Uploads::new`] one that the game's catalogue brought.
#[macro_export]
macro_rules! export_models {
    ($reserve:path) => {
        $crate::calls! {
            models_new(s) -> *mut $crate::Uploads = $crate::models::reserve(s, $reserve);
            models_load(s, uploads: &mut $crate::Uploads, place: u32) -> u32 = $crate::models::load(s, uploads, place);
            models_unload(s, uploads: &mut $crate::Uploads) -> u32 = $crate::models::unload(s, uploads);
            models_step(s, uploads: &mut $crate::Uploads) -> u32 = $crate::models::step(s, uploads);
            models_restore(s) -> u32 = $crate::models::restore(s);
        }
    };
}

/// The game's places, or null for a refusal.
pub fn reserve(
    s: &mut Session,
    reserve: fn(&mut GameSession) -> Result<Uploads, Refusal>,
) -> *mut Uploads {
    let mut places = std::ptr::null_mut();
    let done = reserve(s.shared()).map(|made| places = Box::into_raw(Box::new(made)));
    s.done(done);
    places
}

/// Reads the place's name, `len` bytes, and then the upload.
pub fn load(s: &mut Session, uploads: &mut Uploads, len: u32) -> u32 {
    // An upload can be large, so the session does not keep its bytes.
    let bytes = std::mem::take(&mut s.bytes);
    let (place, upload) = bytes.split_at(bytes.len().min(len as usize));
    let place = String::from_utf8_lossy(place);
    let done = s.shared().load_model(uploads, &place, upload);
    s.done(done)
}

/// Reads the place's name.
pub fn unload(s: &mut Session, uploads: &mut Uploads) -> u32 {
    let place = String::from_utf8_lossy(&s.bytes).into_owned();
    let done = s.shared().unload_model(uploads, &place);
    s.done(done)
}

/// Leaves one byte in the output: one once the oldest load is on the device. Each
/// of the model's animations follows it: the length in ticks, the bytes of the
/// name and the name. A refusal ends that load too.
pub fn step(s: &mut Session, uploads: &mut Uploads) -> u32 {
    let done = s.shared().step_model(uploads);
    let done = done.map(|shown| {
        s.output = vec![u8::from(shown.is_some())];
        for (name, ticks) in shown.into_iter().flatten() {
            let numbers = [ticks, name.len() as u32].map(u32::to_le_bytes);
            s.output.extend_from_slice(numbers.as_flattened());
            s.output.extend_from_slice(name.as_bytes());
        }
    });
    s.done(done)
}

/// Leaves the next frame a recovered device is owed in the output, or nothing.
pub fn restore(s: &mut Session) -> u32 {
    let done = s.shared().restore_models().map(|frame| match frame {
        Some(frame) => s.encode(frame, false),
        None => s.output.clear(),
    });
    s.done(done)
}
