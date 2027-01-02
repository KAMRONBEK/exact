//! `loadModel` and `unloadModel` of a game's window (LLP 1183.007 L6).
use exact_core_engine::{CoreEngine, ModelSend};
use std::collections::BTreeSet;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

const LIMIT: usize = 96 << 20;
const TIME: Duration = Duration::from_secs(30);
/// Of each canvas.
const PLACES: usize = 2;
/// A replaced download can hold its thread until its server sends or [`TIME`] ends.
const THREADS: usize = 8;

const HIDDEN: &str = "Show the game before changing a model.";

/// The name and the seconds of each animation of a loaded model, or `None` for an empty place.
pub type Shown = Option<Vec<(String, f64)>>;

/// The node of a canvas and its generation.
pub type Canvas = (u32, u32);

/// The places that the mounted games reserve. An error ends the window.
pub trait Places {
    /// Whether the window has shown `canvas`, whose game exists from then on.
    fn shows(&self, _canvas: Canvas) -> bool {
        true
    }
    /// Fills a place of the game on `canvas`. Without a bundle it empties the place.
    fn change(
        &mut self,
        id: u64,
        canvas: Canvas,
        place: &str,
        bundle: Option<Vec<u8>>,
    ) -> Result<(), String>;
    /// The next answer of a frame that was drawn.
    fn answer(&mut self) -> Result<Option<(u64, Result<Shown, String>)>, String>;
}

enum Stage {
    Downloading,
    Ready(Option<Vec<u8>>),
    /// The game has the request.
    Sent,
}

struct Request {
    id: u64,
    canvas: Canvas,
    send: Box<ModelSend>,
    stage: Stage,
    _stop: Stop,
}

/// Tells the download thread to end when its request does.
struct Stop(Arc<AtomicBool>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

type Fetched = (u64, Result<Vec<u8>, String>);

/// The requests of one window. Each place has at most one that the game does not have yet.
/// Dropping it stops the downloads.
pub struct ModelRequests {
    last: u64,
    active: Vec<Request>,
    tell: Sender<Fetched>,
    fetched: Receiver<Fetched>,
    /// Each download thread holds a clone.
    threads: Arc<()>,
    /// Whether the page got an answer that its next turn shows.
    answered: bool,
    /// Called from a download's thread once its result waits here.
    wake: Arc<dyn Fn() + Send + Sync>,
    fetch: fn(&str, &AtomicBool) -> Result<Vec<u8>, String>,
}

impl Default for ModelRequests {
    fn default() -> Self {
        let (tell, fetched) = channel();
        Self {
            last: 0,
            active: Vec::new(),
            tell,
            fetched,
            threads: Arc::default(),
            answered: false,
            wake: Arc::new(|| ()),
            fetch: download,
        }
    }
}

const ADDRESS: &str = "Use an HTTPS address for the model.";
const ACCOUNT: &str = "Use an address without a user name or password for the model.";

/// Why a download does not ask for `url`. As in a browser, an address carries no credentials.
fn refused(url: &str) -> Option<&'static str> {
    let uri = url.parse::<ureq::http::Uri>().ok();
    let secure = uri.filter(|uri| uri.scheme_str() == Some("https"));
    match secure.as_ref().and_then(|uri| uri.authority()) {
        Some(server) if server.as_str().contains('@') => Some(ACCOUNT),
        Some(server) if !server.host().is_empty() => None,
        _ => Some(ADDRESS),
    }
}

impl ModelRequests {
    /// For a window that sleeps. `wake` asks it to call [`Self::ask`].
    pub fn waking(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            wake: Arc::new(wake),
            ..Self::default()
        }
    }

    /// Start what the page asked for, and give the game one request that is ready. Call it
    /// before each frame.
    pub fn before_frame(
        &mut self,
        host: &mut crate::Host,
        game: &mut impl Places,
    ) -> Result<(), String> {
        self.ask(&mut host.engine, game).map(drop)
    }

    /// Start what the page asked for, and say whether a game got a request that is ready.
    pub fn ask<const D: bool, const E: bool, const R: bool, const S: u32>(
        &mut self,
        engine: &mut CoreEngine<D, E, R, S>,
        game: &mut impl Places,
    ) -> Result<bool, String> {
        while let Some(send) = engine.pop_model_send() {
            self.start(engine, game, send);
        }
        while let Ok((id, result)) = self.fetched.try_recv() {
            let Some(at) = self.active.iter().position(|r| r.id == id) else {
                continue;
            };
            match result {
                Ok(bundle) => self.active[at].stage = Stage::Ready(Some(bundle)),
                Err(why) => self.finish(engine, at, Err(why)),
            }
        }
        // A later send of the same mutation takes the reply, and the place still gets the model.
        while let Some(at) = self.active.iter().position(|r| {
            let (node, generation) = r.canvas;
            !matches!(r.stage, Stage::Sent) && engine.surface_name(node, generation).is_none()
        }) {
            // The engine says that the canvas closed.
            self.finish(engine, at, Ok(None));
        }
        let mut waiting = self.active.iter_mut();
        let Some(request) = waiting.find(|r| matches!(r.stage, Stage::Ready(_))) else {
            return Ok(false);
        };
        if let Stage::Ready(bundle) = std::mem::replace(&mut request.stage, Stage::Sent) {
            game.change(request.id, request.canvas, &request.send.place, bundle)?;
        }
        Ok(true)
    }

    /// Whether the page got an answer since the last call. Settle it then.
    pub fn take_answered(&mut self) -> bool {
        std::mem::take(&mut self.answered)
    }

    /// Pass on what a game answered to the request `id`.
    pub fn answer<const D: bool, const E: bool, const R: bool, const S: u32>(
        &mut self,
        engine: &mut CoreEngine<D, E, R, S>,
        id: u64,
        answer: Result<Shown, String>,
    ) {
        if let Some(at) = self.active.iter().position(|r| r.id == id) {
            self.finish(engine, at, answer);
        }
    }

    /// Answer the requests that the last frame finished. The caller settles the page afterwards,
    /// so the answer is shown together with that frame.
    pub fn after_frame(
        &mut self,
        host: &mut crate::Host,
        game: &mut impl Places,
    ) -> Result<(), String> {
        while let Some((id, answer)) = game.answer()? {
            self.answer(&mut host.engine, id, answer);
        }
        Ok(())
    }

    fn start<const D: bool, const E: bool, const R: bool, const S: u32>(
        &mut self,
        engine: &mut CoreEngine<D, E, R, S>,
        game: &impl Places,
        send: Box<ModelSend>,
    ) {
        let target = engine.model_target(&send);
        let Some(canvas) = target.filter(|canvas| game.shows(*canvas)) else {
            self.answered = true;
            engine.answer_model_with_clips(send, Err(HIDDEN.into()));
            return;
        };
        let asked = (canvas, &send.place);
        let places = self.active.iter().filter(|r| r.canvas == canvas);
        let places = places.map(|r| &r.send.place);
        let others: BTreeSet<_> = places.filter(|place| **place != send.place).collect();
        // The game can still show a request that it has, so only the game answers that one.
        let waits =
            |r: &Request| !matches!(r.stage, Stage::Sent) && (r.canvas, &r.send.place) == asked;
        let earlier = self.active.iter().position(waits);
        let refusal = if let Some(why) = send.url.as_deref().and_then(refused) {
            Some(why)
        } else if others.len() == PLACES {
            Some("Wait for a model request to finish before starting another place.")
        } else if send.url.is_some() && Arc::strong_count(&self.threads) > THREADS {
            Some("Wait for the earlier downloads to stop.")
        } else {
            None
        };
        if let Some(why) = refusal {
            self.answered = true;
            engine.answer_model_with_clips(send, Err(why.into()));
            return;
        }
        if let Some(at) = earlier {
            let why = "Another request replaced this model.";
            self.finish(engine, at, Err(why.into()));
        }
        self.last += 1;
        let stop = Arc::new(AtomicBool::new(false));
        let stage = match send.url.clone() {
            None => Stage::Ready(None),
            Some(url) => {
                let (id, fetch) = (self.last, self.fetch);
                let (tell, stop, held) =
                    (self.tell.clone(), stop.clone(), Arc::clone(&self.threads));
                let wake = self.wake.clone();
                std::thread::spawn(move || {
                    let result = fetch(&url, &stop);
                    drop(held);
                    if tell.send((id, result)).is_ok() {
                        wake();
                    }
                });
                Stage::Downloading
            }
        };
        self.active.push(Request {
            id: self.last,
            canvas,
            send,
            stage,
            _stop: Stop(stop),
        });
    }

    fn finish<const D: bool, const E: bool, const R: bool, const S: u32>(
        &mut self,
        engine: &mut CoreEngine<D, E, R, S>,
        at: usize,
        answer: Result<Shown, String>,
    ) {
        let request = self.active.remove(at);
        engine.answer_model_with_clips(request.send, answer);
        self.answered = true;
    }
}

fn download(url: &str, stop: &AtomicBool) -> Result<Vec<u8>, String> {
    fetch(url, stop, LIMIT)
}

fn fetch(url: &str, stop: &AtomicBool, limit: usize) -> Result<Vec<u8>, String> {
    let failed = |why: &dyn std::fmt::Display| format!("The model did not arrive: {why}.");
    let too_large = || format!("The model exceeds {} MiB.", limit >> 20);
    let request = crate::http_agent::within(TIME).get(url);
    let reply = request
        .header("accept-encoding", "identity")
        .call()
        .map_err(|why| failed(&why))?;
    match reply.status().as_u16() {
        200 => {}
        status @ 300..=399 => {
            return Err(format!(
            "The server redirected the model request (HTTP {status}). Use a direct HTTPS address."
        ))
        }
        status => {
            return Err(format!(
                "The server did not return a model (HTTP {status})."
            ))
        }
    }
    let body = reply.into_body();
    if body
        .content_length()
        .is_some_and(|size| size > limit as u64)
    {
        return Err(too_large());
    }
    let mut body = body.into_reader();
    let mut bytes = Vec::new();
    let mut chunk = vec![0; 64 << 10];
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err("The request ended.".into());
        }
        let read = body.read(&mut chunk).map_err(|why| failed(&why))?;
        if read == 0 {
            return Ok(bytes);
        }
        if bytes.len() + read > limit {
            return Err(too_large());
        }
        bytes.extend_from_slice(&chunk[..read]);
    }
}

#[cfg(test)]
mod tests;
