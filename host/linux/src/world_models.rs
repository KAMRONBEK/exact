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
const PLACES: usize = 2;
/// A replaced download can hold its thread until its server sends or [`TIME`] ends.
const THREADS: usize = 8;

/// The name and the seconds of each animation of a loaded model, or `None` for an empty place.
pub type Shown = Option<Vec<(String, f64)>>;

/// The places that a mounted game reserves. An error ends the game.
pub trait Places {
    /// Called at most once before each frame. Without a bundle it empties the place.
    fn change(&mut self, id: u64, place: &str, bundle: Option<&[u8]>) -> Result<(), String>;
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
    /// Start what the page asked for, and give the game one request that is ready. Call it
    /// before each frame.
    pub fn before_frame(
        &mut self,
        host: &mut crate::Host,
        game: &mut impl Places,
    ) -> Result<(), String> {
        let engine = &mut host.engine;
        while let Some(send) = engine.pop_model_send() {
            self.start(engine, send);
        }
        for (id, result) in self.fetched.try_iter() {
            let Some(at) = self.active.iter().position(|r| r.id == id) else {
                continue;
            };
            match result {
                Ok(bundle) => self.active[at].stage = Stage::Ready(Some(bundle)),
                Err(why) => finish(engine, self.active.remove(at), Err(why)),
            }
        }
        let mut waiting = self.active.iter_mut();
        if let Some(request) = waiting.find(|r| matches!(r.stage, Stage::Ready(_))) {
            if let Stage::Ready(bundle) = std::mem::replace(&mut request.stage, Stage::Sent) {
                game.change(request.id, &request.send.place, bundle.as_deref())?;
            }
        }
        Ok(())
    }

    /// Answer the requests that the last frame finished. The caller settles the page afterwards,
    /// so the answer is shown together with that frame.
    pub fn after_frame(
        &mut self,
        host: &mut crate::Host,
        game: &mut impl Places,
    ) -> Result<(), String> {
        let engine = &mut host.engine;
        while let Some((id, answer)) = game.answer()? {
            if let Some(at) = self.active.iter().position(|r| r.id == id) {
                finish(engine, self.active.remove(at), answer);
            }
        }
        Ok(())
    }

    fn start<const D: bool, const E: bool, const R: bool, const S: u32>(
        &mut self,
        engine: &mut CoreEngine<D, E, R, S>,
        send: Box<ModelSend>,
    ) {
        let places = self.active.iter().map(|r| &r.send.place);
        let others: BTreeSet<_> = places.filter(|place| **place != send.place).collect();
        // The game can still show a request that it has, so only the game answers that one.
        let waits = |r: &Request| !matches!(r.stage, Stage::Sent) && r.send.place == send.place;
        let earlier = self.active.iter().position(waits);
        let refusal = if engine.model_target(&send).is_none() {
            Some("Show the game before changing a model.")
        } else if let Some(why) = send.url.as_deref().and_then(refused) {
            Some(why)
        } else if others.len() == PLACES {
            Some("Wait for a model request to finish before starting another place.")
        } else if send.url.is_some() && Arc::strong_count(&self.threads) > THREADS {
            Some("Wait for the earlier downloads to stop.")
        } else {
            None
        };
        if let Some(why) = refusal {
            engine.answer_model_with_clips(send, Err(why.into()));
            return;
        }
        if let Some(at) = earlier {
            let why = "Another request replaced this model.";
            finish(engine, self.active.remove(at), Err(why.into()));
        }
        self.last += 1;
        let stop = Arc::new(AtomicBool::new(false));
        let stage = match send.url.clone() {
            None => Stage::Ready(None),
            Some(url) => {
                let (id, fetch) = (self.last, self.fetch);
                let (tell, stop, held) =
                    (self.tell.clone(), stop.clone(), Arc::clone(&self.threads));
                std::thread::spawn(move || {
                    let result = fetch(&url, &stop);
                    drop(held);
                    let _ = tell.send((id, result));
                });
                Stage::Downloading
            }
        };
        self.active.push(Request {
            id: self.last,
            send,
            stage,
            _stop: Stop(stop),
        });
    }
}

fn finish<const D: bool, const E: bool, const R: bool, const S: u32>(
    engine: &mut CoreEngine<D, E, R, S>,
    request: Request,
    answer: Result<Shown, String>,
) {
    engine.answer_model_with_clips(request.send, answer);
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
