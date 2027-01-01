//! What a packaged app keeps on this computer (LLP 1271.004 D1 and D3).
//!
//! Each value is one file, replaced whole. A reader sees the old value or the
//! new one. There is no promise across a power failure.
use exact_core_plan::RootSettings;
use exact_plan::{Plan, SlotsId, Value};
use exact_plan_observe::{restore_windows, windows_bytes, PERSIST_LIMIT as LARGEST};
use exact_windows::Record;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    thread::JoinHandle,
};

pub(crate) struct NoForms;
impl Record for NoForms {
    fn read(&self) -> Result<Option<Vec<u8>>, String> {
        Ok(None)
    }
    fn write(&mut self, _: Vec<u8>) -> Result<(), String> {
        Err("ordinary form storage is unavailable".into())
    }
}

/// An app's folder, which one process holds at a time.
pub struct Folder {
    pub(super) path: PathBuf,
    _lock: fs::File,
}

// A concurrent fork can keep a duplicate descriptor until exec. Closing
// our descriptor alone would leave the lock with the child in the meantime.
#[cfg(unix)]
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = self._lock.unlock();
    }
}

impl Folder {
    /// The result is empty while another process of this app has the folder.
    pub fn open(path: PathBuf) -> Result<Option<Self>, String> {
        let state = |e: std::io::Error| format!("{}: {e}", path.display());
        fs::create_dir_all(&path).map_err(state)?;
        let mut options = fs::OpenOptions::new();
        let lock = options.create(true).truncate(false).write(true);
        let lock = lock.open(path.join("lock")).map_err(state)?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(Self { path, _lock: lock })),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(e)) => Err(state(e)),
        }
    }

    pub fn entry(self: &Arc<Self>, name: &str) -> Entry {
        Entry(self.path.join(name), self.clone())
    }
}

/// A file in the folder. The process holds the folder while a request that is
/// still running can write its entry.
pub struct Entry(PathBuf, #[allow(dead_code)] Arc<Folder>);

impl Record for Entry {
    fn read(&self) -> Result<Option<Vec<u8>>, String> {
        read(&self.0)
    }

    fn write(&mut self, value: Vec<u8>) -> Result<(), String> {
        write(&self.0, &value)
    }
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let bytes = match fs::read(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        other => other.map_err(|e| format!("{}: {e}", path.display()))?,
    };
    match bytes.split_at_checked(32) {
        Some((digest, body)) if digest == &Sha256::digest(body)[..] => Ok(Some(body.into())),
        _ => Err(format!("{} is damaged", path.display())),
    }
}

fn write(path: &Path, value: &[u8]) -> Result<(), String> {
    replace(path, value).map_err(|e| format!("{}: {e}", path.display()))
}

/// The mutex guards everything that a panic could leave half changed.
impl std::panic::RefUnwindSafe for Settings {}

/// Finish a new file beside the old one, then take its place.
fn replace(path: &Path, value: &[u8]) -> std::io::Result<()> {
    let next = path.with_extension("new");
    let mut file = fs::File::create(&next)?;
    file.write_all(&Sha256::digest(value))?;
    file.write_all(value)?;
    file.sync_all()?;
    drop(file);
    fs::rename(next, path)
}

#[derive(Default)]
struct Pending {
    /// The newest value that fits each file.
    values: BTreeMap<PathBuf, Arc<Option<Vec<u8>>>>,
    /// A later edit can replace a value, but cannot take back the warning.
    oversized: bool,
    closed: bool,
}

/// The root's `persist` values. A worker writes them, so no action waits.
pub struct Settings {
    folder: PathBuf,
    queue: Arc<(Mutex<Pending>, Condvar)>,
    worker: Option<JoinHandle<()>>,
}

impl Settings {
    /// `report` hears about the first value that could not be kept.
    pub fn open(
        folder: &Folder,
        report: impl FnOnce(String) + Send + 'static,
    ) -> Result<Self, String> {
        Self::with_writer(folder, report, write)
    }

    fn with_writer(
        folder: &Folder,
        report: impl FnOnce(String) + Send + 'static,
        mut write: impl FnMut(&Path, &[u8]) -> Result<(), String> + Send + 'static,
    ) -> Result<Self, String> {
        let queue = Arc::new((Mutex::new(Pending::default()), Condvar::new()));
        let shared = queue.clone();
        let work = move || {
            let (pending, ready) = &*shared;
            let mut report = Some(report);
            let mut told: Option<JoinHandle<()>> = None;
            let mut state = pending.lock().unwrap();
            loop {
                let kept = if state.oversized && report.is_some() {
                    drop(state);
                    Err("the value is larger than 256 KiB".into())
                } else if let Some((path, value)) = state.values.first_key_value() {
                    // Readers need the pending choice or removal until the disk catches up.
                    let (path, value) = (path.clone(), value.clone());
                    drop(state);
                    let result = match value.as_ref() {
                        Some(bytes) => write(&path, bytes),
                        None => match fs::remove_file(&path) {
                            Ok(()) => Ok(()),
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                            Err(e) => Err(format!("{}: {e}", path.display())),
                        },
                    };
                    let mut pending = pending.lock().unwrap();
                    if pending
                        .values
                        .get(&path)
                        .is_some_and(|latest| Arc::ptr_eq(&value, latest))
                    {
                        pending.values.remove(&path);
                    }
                    result
                } else if state.closed {
                    break;
                } else {
                    state = ready.wait(state).unwrap();
                    continue;
                };
                if let Err(e) = kept {
                    if let Some(report) = report.take() {
                        // The person can leave the message open while more values wait.
                        told = Some(std::thread::spawn(move || report(e)));
                    }
                }
                state = pending.lock().unwrap();
            }
            drop(state);
            if let Some(told) = told {
                let _ = told.join();
            }
        };
        let worker = std::thread::Builder::new().name("exact-settings".into());
        Ok(Self {
            folder: folder.path.clone(),
            queue,
            worker: Some(worker.spawn(work).map_err(|e| e.to_string())?),
        })
    }

    /// A slot's name is Contract text. A hash of it is always a file name.
    fn path(&self, plan: &Plan, id: SlotsId) -> PathBuf {
        let digest = Sha256::digest(plan.str(plan.slot(id).name));
        let name: String = digest[..16].iter().map(|b| format!("{b:02x}")).collect();
        self.folder.join(format!("{name}.value"))
    }
}

impl RootSettings for Settings {
    fn load(&self, plan: &Plan, id: SlotsId) -> Option<Value> {
        let path = self.path(plan, id);
        let waiting = self.queue.0.lock().unwrap().values.get(&path).cloned();
        let disk;
        let bytes = match &waiting {
            Some(value) => value.as_ref().as_deref()?,
            None => {
                disk = read(&path).ok()??;
                &disk
            }
        };
        restore_windows(plan, plan.slot(id).ty, bytes)
    }

    fn forget(&self, plan: &Plan, id: SlotsId, _: &Value) {
        let path = self.path(plan, id);
        self.queue
            .0
            .lock()
            .unwrap()
            .values
            .insert(path, Arc::new(None));
        self.queue.1.notify_one();
    }

    fn save(&self, plan: &Plan, id: SlotsId, value: &Value) {
        let path = self.path(plan, id);
        let bytes = windows_bytes(plan, plan.slot(id).ty, value);
        let mut state = self.queue.0.lock().unwrap();
        if bytes.len() > LARGEST {
            state.oversized = true;
        } else {
            state.values.insert(path, Arc::new(Some(bytes)));
        }
        self.queue.1.notify_one();
    }
}

impl Drop for Settings {
    /// Finish every write before the process ends.
    fn drop(&mut self) {
        self.queue.0.lock().unwrap().closed = true;
        self.queue.1.notify_one();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests;
