//! The voice table's operations as records for the Apple player (LLP 1096 D11).
use crate::Session;
use core::{ffi::c_void, ptr};
pub use exact_core_engine::sounds::{Op, Voices};

/// `at` is in milliseconds of device uptime. A change that leaves a value alone holds NaN.
/// `text` is the file to play, or the reason a hit was dropped.
#[repr(C)]
pub struct SoundRecord {
    pub id: u64,
    pub at: f64,
    pub gain: f64,
    pub rate: f64,
    pub pan: f64,
    pub ramp: f64,
    pub text: *const u8,
    pub text_len: usize,
    /// 0 plays, 1 changes, 2 ends and 3 reports a dropped hit.
    pub kind: u32,
}

/// A synchronous receiver. The record and its text belong to the call.
pub type SoundEmit = Option<extern "C" fn(*mut c_void, *const SoundRecord)>;

impl SoundRecord {
    /// `origin` is the uptime at which the session's clock read zero.
    pub fn new(op: &Op, origin: f64) -> Self {
        let mut record = Self {
            id: 0,
            at: origin,
            gain: f64::NAN,
            rate: f64::NAN,
            pan: f64::NAN,
            ramp: 0.,
            text: ptr::null(),
            text_len: 0,
            kind: 3,
        };
        let mut text = "";
        match op {
            Op::Play {
                id,
                src,
                at,
                gain,
                rate,
                pan,
            } => {
                (record.kind, record.id, text) = (0, *id, src);
                record.at += at;
                (record.gain, record.rate, record.pan) = (*gain, *rate, *pan);
            }
            Op::Set {
                id,
                gain,
                rate,
                pan,
                ramp,
            } => {
                (record.kind, record.id, record.ramp) = (1, *id, *ramp);
                let value = |v: &Option<f64>| v.unwrap_or(f64::NAN);
                (record.gain, record.rate, record.pan) = (value(gain), value(rate), value(pan));
            }
            Op::End { id, at } => {
                (record.kind, record.id) = (2, *id);
                record.at += at;
            }
            Op::Dropped(why) => text = why,
        }
        (record.text, record.text_len) = (text.as_ptr(), text.len());
        record
    }
}

/// # Safety
/// The session is live and exclusive. The callback may write to its supplied
/// context and must not reenter the session.
#[cfg(not(exact_apple_canvas))]
#[cfg_attr(not(feature = "captured-archive"), no_mangle)]
pub unsafe extern "C" fn exact_session_take_sounds(
    raw: *mut Session,
    context: *mut c_void,
    emit: SoundEmit,
) {
    let (Some(session), Some(emit)) = (raw.as_mut(), emit) else {
        return;
    };
    let origin = session.uptime_at_zero();
    if let Some(loaded) = session.engine.as_mut() {
        for op in loaded.engine.take_sounds(&mut session.sounds) {
            emit(context, &SoundRecord::new(&op, origin));
        }
    }
}

#[cfg(test)]
#[path = "sounds_tests.rs"]
mod tests;
