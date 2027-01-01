//! Move a converted upload from a worker to a mounted world (LLP 1183.007 L6).
use super::{refusal, session_refusal, Frame, HostedWorld, Refusal, Session};
use exact_game_host::HostTime;
use exact_game_session::Uploads;
use exact_gpu_device::{NoticeWake, Presentation};
use std::collections::VecDeque;
use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Default)]
struct Status {
    pending: AtomicUsize,
    closed: AtomicBool,
}

const CLOSED: &str = "the world has closed; load the model into a mounted world";

struct MountedReader<'a, R> {
    closed: &'a AtomicBool,
    reader: R,
}

impl<R: Read> Read for MountedReader<'_, R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if self.closed.load(Ordering::Acquire) {
            return Err(io::Error::other(CLOSED));
        }
        self.reader.read(bytes)
    }
}

/// A successful load returns each animation's name and duration in seconds.
/// An empty list is a still model. Only an unload returns None.
pub type ModelReply = Receiver<ModelResult>;
type ModelClips = Vec<(String, f64)>;
type ModelResult = Result<Option<ModelClips>, String>;

enum Reply {
    Shown(Sender<Result<bool, String>>),
    Clips(Sender<ModelResult>),
}

// An answer follows the request from the inbox through every upload frame.
// Dropping it also covers a full inbox and a world that closes mid-upload.
struct Answer {
    reply: Reply,
    status: Arc<Status>,
}

impl Answer {
    fn finish(self, result: ModelResult) {
        match &self.reply {
            Reply::Shown(tx) => {
                let _ = tx.send(result.map(|clips| clips.is_some()));
            }
            Reply::Clips(tx) => {
                let _ = tx.send(result);
            }
        }
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        self.status.pending.fetch_sub(1, Ordering::SeqCst);
    }
}

struct Request {
    place: String,
    bundle: Option<Vec<u8>>,
    answer: Answer,
}

/// A worker's handle to the places of one mounted world. Dropping the world
/// disconnects every unanswered receiver.
#[derive(Clone)]
pub struct Models {
    send: SyncSender<Request>,
    wake: NoticeWake,
    status: Arc<Status>,
}

impl Models {
    /// After a silent display cancels a draw, ask again while a worker awaits a picture.
    pub fn retry_draw(&self) {
        if self.status.pending.load(Ordering::SeqCst) != 0 {
            self.wake.request_draw();
        }
    }

    /// Read a converted bundle on a worker, stopping one byte past the app's limit.
    /// Closing the world stops the stream before the next read. The caller must
    /// bound the time each read can block.
    /// A failed read leaves the current model and the frame inbox untouched.
    pub fn read_model(
        &self,
        place: &str,
        reader: impl Read,
        limit: usize,
    ) -> Result<Receiver<Result<bool, String>>, Refusal> {
        let mut bytes = Vec::new();
        MountedReader {
            closed: &self.status.closed,
            reader,
        }
        .take((limit as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|why| {
            Refusal(format!(
                "could not read the model: {why}; reopen the file or stream and retry"
            ))
        })?;
        if bytes.len() > limit {
            return Err(Refusal(format!(
                "the model exceeds {limit} bytes; load a smaller bundle"
            )));
        }
        self.load_model(place, bytes)
    }

    /// Move one converted bundle to the frame thread. The receiver gives true
    /// after encoding the picture, or the session's refusal in words.
    pub fn load_model(
        &self,
        place: &str,
        bundle: Vec<u8>,
    ) -> Result<Receiver<Result<bool, String>>, Refusal> {
        self.post(place, Some(bundle), Reply::Shown)
    }

    /// The receiver gives false after encoding the empty place.
    pub fn unload_model(&self, place: &str) -> Result<Receiver<Result<bool, String>>, Refusal> {
        self.post(place, None, Reply::Shown)
    }

    /// Load a bundle or clear the place with None. The list belongs to the
    /// picture that answers this request, even when presentation is delayed.
    pub fn change_model(
        &self,
        place: &str,
        bundle: Option<Vec<u8>>,
    ) -> Result<ModelReply, Refusal> {
        self.post(place, bundle, Reply::Clips)
    }

    fn post<T>(
        &self,
        place: &str,
        bundle: Option<Vec<u8>>,
        wrap: fn(Sender<Result<T, String>>) -> Reply,
    ) -> Result<Receiver<Result<T, String>>, Refusal> {
        let (reply, receive) = mpsc::channel();
        self.status.pending.fetch_add(1, Ordering::SeqCst);
        let answer = Answer {
            reply: wrap(reply),
            status: self.status.clone(),
        };
        let request = Request {
            place: place.into(),
            bundle,
            answer,
        };
        self.send.try_send(request).map_err(|why| match why {
            TrySendError::Full(_) => refusal(
                "a model request awaits the next frame; wait for its answer before sending another",
            ),
            TrySendError::Disconnected(_) => refusal(CLOSED),
        })?;
        self.wake.request_draw();
        Ok(receive)
    }
}

#[derive(Default)]
struct Drawn {
    loaded: Option<(Answer, ModelClips)>,
    emptied: Option<Answer>,
}

impl Drawn {
    fn finish(self) {
        if let Some((answer, clips)) = self.loaded {
            answer.finish(Ok(Some(clips)));
        }
        if let Some(answer) = self.emptied {
            answer.finish(Ok(None));
        }
    }
}

struct PendingPicture {
    began: HostTime,
    queued: u8,
    replies: Drawn,
}

/// The frame host and one world share the replies for the picture being drawn.
#[derive(Clone, Default)]
pub struct ModelPictures(Arc<Mutex<Option<PendingPicture>>>);

impl ModelPictures {
    fn pending(&self) -> MutexGuard<'_, Option<PendingPicture>> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// A skipped picture leaves its changes for the next picture the display takes.
    pub fn receipt(&self, began: HostTime, outcome: &Presentation) {
        let mut pending = self.pending();
        let Some(change) = pending.as_mut() else {
            return;
        };
        if began.0 < change.began.0 || *outcome == Presentation::PresentSkipped {
            return;
        }
        // Vulkan allows three submissions in flight (LLP 1187.001). Without display
        // times, the fourth accepted picture proves the first has left that queue.
        if *outcome == Presentation::NotReported && change.queued < 3 {
            change.queued += 1;
            return;
        }
        pending.take().unwrap().replies.finish();
    }
}

impl HostedWorld {
    /// Install the session's reserved places once, before mounting. Supply
    /// the same wake as the mount so a request can draw a resting world.
    pub fn models(&mut self, uploads: Uploads, wake: NoticeWake) -> Result<Models, Refusal> {
        self.reserve_models(|_| Ok(uploads), wake)
    }

    /// Let the game reserve places on this world's session during mount preparation.
    pub fn reserve_models(
        &mut self,
        places: impl FnOnce(&mut Session) -> Result<Uploads, exact_game_session::Refusal>,
        wake: NoticeWake,
    ) -> Result<Models, Refusal> {
        self.reserve_model_pictures(places, wake, None)
    }

    /// With a receipt handle, hold successful replies until the display takes the picture.
    pub fn reserve_model_pictures(
        &mut self,
        places: impl FnOnce(&mut Session) -> Result<Uploads, exact_game_session::Refusal>,
        wake: NoticeWake,
        pictures: Option<ModelPictures>,
    ) -> Result<Models, Refusal> {
        let hooks = self.hooks.get_or_insert_with(Default::default);
        if hooks.models.is_some() {
            return Err(refusal("install model places only once per world"));
        }
        let uploads = places(&mut self.session).map_err(session_refusal)?;
        if uploads.loading() {
            return Err(refusal("install fresh model places before loading a model"));
        }
        let (send, requests) = mpsc::sync_channel(1);
        let status = Arc::default();
        hooks.models = Some(Box::new(Driver {
            pictures,
            status: Arc::clone(&status),
            uploads,
            requests,
            loads: VecDeque::new(),
            drawn: Drawn::default(),
            generation: 0,
        }));
        Ok(Models { send, wake, status })
    }
}

// Only a world that installs places links the session's upload code.
pub(super) trait ModelFrames {
    fn restore(&mut self, session: &mut Session, generation: u32)
        -> Result<Option<Frame>, Refusal>;
    fn step(&mut self, session: &mut Session, hz: u32) -> bool;
    fn drawn(&mut self, began: HostTime) -> bool;
}

struct Driver {
    pictures: Option<ModelPictures>,
    status: Arc<Status>,
    uploads: Uploads,
    requests: Receiver<Request>,
    loads: VecDeque<Answer>,
    drawn: Drawn,
    generation: u32,
}

impl Drop for Driver {
    fn drop(&mut self) {
        self.status.closed.store(true, Ordering::Release);
        if let Some(pictures) = &self.pictures {
            pictures.pending().take();
        }
    }
}

impl ModelFrames for Driver {
    fn restore(
        &mut self,
        session: &mut Session,
        generation: u32,
    ) -> Result<Option<Frame>, Refusal> {
        if self.generation != generation {
            if let Some(frame) = session.restore_models().map_err(session_refusal)? {
                return Ok(Some(frame));
            }
            self.generation = generation;
        }
        Ok(None)
    }

    fn step(&mut self, session: &mut Session, hz: u32) -> bool {
        if self.waiting_for_picture() {
            return true;
        }
        // Admit at most one bundle per frame. An unload gets its own picture
        // before another request can fill the place.
        if let Ok(Request {
            place,
            bundle,
            answer,
        }) = self.requests.try_recv()
        {
            let result = match &bundle {
                Some(bytes) => session.load_model(&mut self.uploads, &place, bytes),
                None => session.unload_model(&mut self.uploads, &place),
            };
            match result {
                Err(why) => {
                    answer.finish(Err(why.into()));
                }
                Ok(()) if bundle.is_some() => self.loads.push_back(answer),
                Ok(()) => self.drawn.emptied = Some(answer),
            }
        }
        if self.uploads.loading() {
            match session.step_model(&mut self.uploads) {
                Ok(None) => (),
                Ok(Some(clips)) => {
                    let answer = self.loads.pop_front().expect("one answer per load");
                    let clips = match answer.reply {
                        Reply::Shown(_) => Vec::new(),
                        Reply::Clips(_) => {
                            let hz = f64::from(hz);
                            clips
                                .into_iter()
                                .map(|(name, ticks)| (name, f64::from(ticks) / hz))
                                .collect()
                        }
                    };
                    self.drawn.loaded = Some((answer, clips));
                }
                Err(why) => {
                    let answer = self.loads.pop_front().expect("one answer per load");
                    answer.finish(Err(why.into()));
                }
            }
            return true;
        }
        self.drawn.emptied.is_some()
    }

    fn drawn(&mut self, began: HostTime) -> bool {
        let replies = std::mem::take(&mut self.drawn);
        if let Some(pictures) = &self.pictures {
            if replies.loaded.is_some() || replies.emptied.is_some() {
                *pictures.pending() = Some(PendingPicture {
                    began,
                    queued: 0,
                    replies,
                });
            }
        } else {
            replies.finish();
        }
        self.uploads.loading() || self.waiting_for_picture()
    }
}

impl Driver {
    fn waiting_for_picture(&self) -> bool {
        self.pictures
            .as_ref()
            .is_some_and(|pictures| pictures.pending().is_some())
    }
}
