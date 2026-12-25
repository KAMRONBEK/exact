//! Stills an app names by URL (LLP 1197 D1). Their workers are separate from the
//! data reads, so a page of pictures cannot fill the queue a source needs.
use crate::picture::{still, Codec};
use display::{reads::Reads, Picture, Pictures};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

/// Decoded bytes kept for sources that leave the display and can return.
const KEPT: usize = 32 << 20;
const RETRY: Duration = Duration::from_secs(10);

enum State {
    Loading,
    /// The picture as kept, and its natural size.
    Ready(
        Picture,
        #[cfg_attr(not(feature = "artwork"), expect(dead_code))] (f32, f32),
    ),
    Failed,
}

#[derive(Default)]
struct Kept(HashMap<String, (Instant, State)>);

impl Kept {
    /// Forget the oldest results above the budget. A request in flight stays.
    fn trim(&mut self) {
        let cost = |url: &str, state: &State| match state {
            State::Ready(picture, _) => 256 + url.len() + picture.pixels.len() * 4,
            _ => 256 + url.len(),
        };
        let mut total: usize = self.0.iter().map(|(url, (_, s))| cost(url, s)).sum();
        while total > KEPT {
            let settled = self
                .0
                .iter()
                .filter(|(_, (_, state))| !matches!(state, State::Loading));
            let Some(url) = settled
                .min_by_key(|(_, (at, _))| *at)
                .map(|(u, _)| u.clone())
            else {
                return;
            };
            let (_, state) = self.0.remove(&url).unwrap();
            total -= cost(&url, &state);
        }
    }
}

/// What became of each request.
#[derive(Clone, Default)]
pub(crate) struct Web(Arc<Mutex<Kept>>);

impl Web {
    /// A picture's natural size, or its failure. `None` while it loads.
    #[cfg(feature = "artwork")]
    pub(crate) fn outcome(&self, url: &str) -> Option<Result<(f32, f32), ()>> {
        match self.0.lock().unwrap().0.get(url)?.1 {
            State::Loading => None,
            State::Ready(_, size) => Some(Ok(size)),
            State::Failed => Some(Err(())),
        }
    }
}

pub(crate) fn open(
    codec: Codec,
    wake: Weak<impl Fn() + Send + Sync + 'static>,
) -> Result<(Pictures, Web), String> {
    let reads = Reads::open()?;
    let web = Web::default();
    let kept = web.0.clone();
    let ask = Box::new(move |url: &str| {
        let mut held = kept.lock().unwrap();
        match held.0.get_mut(url) {
            Some((_, State::Loading)) => return None,
            Some((at, State::Failed)) if at.elapsed() < RETRY => return None,
            Some((at, State::Ready(picture, _))) => {
                *at = Instant::now();
                return Some(picture.clone());
            }
            _ => (),
        }
        if !exact_linux_api::read_url(url) {
            held.0
                .insert(url.to_owned(), (Instant::now(), State::Failed));
            return None;
        }
        let again = matches!(held.0.get(url), Some((_, State::Failed)));
        let (kept, wake, key) = (kept.clone(), wake.clone(), url.to_owned());
        let codec = codec.clone();
        let done = Box::new(move |bytes: Option<Vec<u8>>| {
            let still = |b: Vec<u8>| still(&b, exact_linux_api::raster, &codec, 1024);
            let state = match bytes.map(still) {
                None => State::Failed,
                Some(Ok((picture, size))) => State::Ready(picture, size),
                Some(Err(error)) => {
                    if !again {
                        // What follows the address can be a secret.
                        let address = key.split(['?', '#']).next().unwrap_or_default();
                        eprintln!("Windows cannot show {address}: {error}");
                    }
                    State::Failed
                }
            };
            {
                let mut kept = kept.lock().unwrap();
                kept.0.insert(key, (Instant::now(), state));
                kept.trim();
            }
            if let Some(wake) = wake.upgrade() {
                wake();
            }
        });
        // A full queue leaves no record, so the next finished picture asks again.
        if reads.picture(url.to_owned(), done) {
            held.0
                .insert(url.to_owned(), (Instant::now(), State::Loading));
        }
        None
    });
    Ok((ask, web))
}
