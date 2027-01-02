//! The places of a game that takes models from its page (LLP 1183.007 L6).
use exact_linux::world_models::{Canvas, ModelRequests, Places, Shown};
use exact_linux::Host;
use libloading::Library;
use std::{ffi::c_void, ptr::NonNull};

type Handle = *mut c_void;
type Send = unsafe extern "C" fn(Handle, u64, *const u8, usize, *const u8, usize) -> bool;
type Answer = unsafe extern "C" fn(Handle, *mut u64, *mut *const u8, *mut usize) -> u8;

pub struct Models {
    requests: ModelRequests,
    send: Send,
    answer: Answer,
}

impl Models {
    /// # Safety
    /// The library is the game of this runner, which names these entry points in its v1 ABI.
    pub unsafe fn open(library: &Library) -> Result<Self, String> {
        let reason = |e: libloading::Error| e.to_string();
        let send = b"exact_linux_model_v1";
        let answer = b"exact_linux_model_answer_v1";
        // SAFETY: The caller vouches for both signatures.
        let (send, answer) = unsafe {
            let send = *library.get::<Send>(send).map_err(reason)?;
            (send, *library.get::<Answer>(answer).map_err(reason)?)
        };
        Ok(Self {
            requests: ModelRequests::default(),
            send,
            answer,
        })
    }

    pub fn before_frame(&mut self, game: NonNull<c_void>, host: &mut Host) -> Result<(), String> {
        let mut places = self.places(game);
        self.requests.before_frame(host, &mut places)
    }

    pub fn after_frame(&mut self, game: NonNull<c_void>, host: &mut Host) -> Result<(), String> {
        let mut places = self.places(game);
        self.requests.after_frame(host, &mut places)
    }

    fn places(&self, game: NonNull<c_void>) -> Mounted {
        Mounted {
            game: game.as_ptr(),
            send: self.send,
            answer: self.answer,
        }
    }
}

/// The session that the worker owns, for the length of one call.
struct Mounted {
    game: Handle,
    send: Send,
    answer: Answer,
}

impl Places for Mounted {
    fn change(
        &mut self,
        id: u64,
        _: Canvas,
        place: &str,
        bundle: Option<Vec<u8>>,
    ) -> Result<(), String> {
        let bundle = bundle.as_deref();
        let (bytes, len) = bundle.map_or((std::ptr::null(), 0), |b| (b.as_ptr(), b.len()));
        // SAFETY: The worker owns the session, and both inputs live until return.
        unsafe { (self.send)(self.game, id, place.as_ptr(), place.len(), bytes, len) }
            .then_some(())
            .ok_or("world refused a model request".into())
    }

    fn answer(&mut self) -> Result<Option<(u64, Result<Shown, String>)>, String> {
        let (mut id, mut text, mut len) = (0, std::ptr::null(), 0);
        // SAFETY: The worker owns the session and the three slots.
        let code = unsafe { (self.answer)(self.game, &mut id, &mut text, &mut len) };
        let text = match code {
            0 => return Ok(None),
            // SAFETY: An answer lends its text until the next call on this session.
            1..=3 => unsafe { std::slice::from_raw_parts(text, len) },
            _ => return Err("world failed to answer a model request".into()),
        };
        let shown = match code {
            1 => Ok(Some(
                serde_json::from_slice(text).map_err(|e| e.to_string())?,
            )),
            2 => Ok(None),
            _ => Err(String::from_utf8_lossy(text).into_owned()),
        };
        Ok(Some((id, shown)))
    }
}
