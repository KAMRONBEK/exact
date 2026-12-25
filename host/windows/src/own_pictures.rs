//! Pictures that a module of the app saved in the app's folder (LLP 1271.003 D1).
use crate::picture::{still, Codec};
use display::Picture;
use exact_fs::AppDirectories;
use exact_grants::GrantSet;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

const ROOT: &str = "app:/data/";
const MOST_BYTES: u64 = 32 << 20;
/// How long a failure stands, and a finished picture waits for a page that moved on.
const KEPT: Duration = Duration::from_secs(10);

/// Whether `source` names a file of the app itself.
pub(crate) fn owns(source: &str) -> bool {
    source.starts_with(ROOT)
}

enum State {
    Loading,
    Ready(Instant, Picture),
    /// The page holds the picture. One decoded still can be 64 MiB, so nothing else does.
    Taken((f32, f32)),
    Failed(Instant),
}

type Held = Arc<Mutex<HashMap<String, State>>>;
type Wake = Box<dyn Fn() + Send>;

/// What became of each picture.
#[derive(Clone, Default)]
pub(crate) struct Own(Held);

impl Own {
    /// A picture's natural size, or its failure. `None` while it loads.
    pub(crate) fn outcome(&self, source: &str) -> Option<Result<(f32, f32), ()>> {
        match self.0.lock().unwrap().get(source)? {
            State::Loading => None,
            State::Ready(_, picture) => Some(Ok(size(picture))),
            State::Taken(size) => Some(Ok(*size)),
            State::Failed(_) => Some(Err(())),
        }
    }
}

fn size(picture: &Picture) -> (f32, f32) {
    (picture.width as f32, picture.height as f32)
}

/// Asks for the pictures below `folder`. The first one starts the thread that reads them.
pub(crate) struct Files {
    own: Own,
    folder: PathBuf,
    codec: Codec,
    wake: Option<Wake>,
    /// Each file's source, and whether it failed before.
    work: Option<mpsc::Sender<(String, bool)>>,
}

impl Files {
    pub(crate) fn new(
        folder: PathBuf,
        codec: Codec,
        wake: Weak<impl Fn() + Send + Sync + 'static>,
    ) -> (Self, Own) {
        let own = Own::default();
        let wake = Box::new(move || {
            if let Some(wake) = wake.upgrade() {
                wake();
            }
        });
        let files = Self {
            own: own.clone(),
            folder,
            codec,
            wake: Some(wake),
            work: None,
        };
        (files, own)
    }

    /// The picture once it is ready. The page asks again only after it has dropped it.
    pub(crate) fn ask(&mut self, source: &str) -> Option<Picture> {
        let mut held = self.own.0.lock().unwrap();
        match held.get(source) {
            Some(State::Loading) => return None,
            Some(State::Failed(at)) if at.elapsed() < KEPT => return None,
            Some(State::Ready(_, picture)) => {
                let taken = State::Taken(size(picture));
                let Some(State::Ready(_, picture)) = held.insert(source.into(), taken) else {
                    unreachable!()
                };
                return Some(picture);
            }
            _ => (),
        }
        let before = held.insert(source.into(), State::Loading);
        let again = matches!(before, Some(State::Failed(_)));
        drop(held);
        if let Some(wake) = self.wake.take() {
            let (work, asked) = mpsc::channel::<(String, bool)>();
            let (own, folder) = (self.own.0.clone(), self.folder.clone());
            let codec = self.codec.clone();
            std::thread::spawn(move || loop {
                let next = if expire(&own) {
                    asked.recv_timeout(KEPT)
                } else {
                    asked.recv().map_err(Into::into)
                };
                match next {
                    Ok((source, again)) => {
                        let state = match read(&folder, &source, &codec) {
                            Ok(picture) => State::Ready(Instant::now(), picture),
                            Err(error) => {
                                if !again {
                                    eprintln!("Windows cannot show {source}: {error}");
                                }
                                State::Failed(Instant::now())
                            }
                        };
                        own.lock().unwrap().insert(source, state);
                        wake();
                    }
                    Err(RecvTimeoutError::Timeout) => (),
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            });
            self.work = Some(work);
        }
        let _ = self.work.as_ref()?.send((source.into(), again));
        None
    }
}

/// Drop the pictures that no page took in time. Whether others still wait.
fn expire(own: &Held) -> bool {
    let mut held = own.lock().unwrap();
    held.retain(|_, state| !matches!(state, State::Ready(at, _) if at.elapsed() >= KEPT));
    held.values().any(|state| matches!(state, State::Ready(..)))
}

fn read(folder: &Path, source: &str, codec: &Codec) -> Result<Picture, String> {
    let mut names = source.strip_prefix(ROOT).unwrap_or_default().split('/');
    if names.any(|name| matches!(name, "" | "." | "..") || name.contains(['\\', '%'])) {
        return Err(
            "name the file by its exact path below app:/data/, without `..`, `%` or `\\`.".into(),
        );
    }
    // The system can keep the app's folder behind a link. Below it, this opens each folder
    // from the one before it, and no link, device or stream.
    let folder = folder.canonicalize().map_err(|e| e.to_string())?;
    let folders = AppDirectories::snapshot(&folder, &folder, &folder);
    let folders = folders.map_err(|e| e.to_string())?;
    let grant = GrantSet::parse("fs.read app:/data").map_err(|e| e.to_string())?;
    let file = folders
        .open_file(&grant, source)
        .map_err(|e| e.to_string())?;
    let within = |length: u64| match length {
        0..=MOST_BYTES => Ok(()),
        _ => Err(format!(
            "it has {length} bytes. The limit is {MOST_BYTES} (32 MiB)."
        )),
    };
    let length = file.metadata().map_err(|e| e.to_string())?.len();
    within(length)?;
    let mut bytes = Vec::with_capacity(length as usize);
    let read = file.take(MOST_BYTES + 1).read_to_end(&mut bytes);
    read.map_err(|e| e.to_string())?;
    // The module can still be writing.
    within(bytes.len() as u64)?;
    let (picture, _) = still(&bytes, exact_linux_api::own_raster, codec, u16::MAX)?;
    Ok(picture)
}
