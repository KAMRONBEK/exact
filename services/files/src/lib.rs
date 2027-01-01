//! Engine-free app folders, bundled assets, picked-file leases, OPFS-compatible private files,
//! and native OS file/folder watchers for compiled app code (LLP 1279 step 5).

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

#[cfg(feature = "watch")]
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(not(feature = "watch"))]
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn ferr(code: &'static str, msg: impl Into<String>) -> FileError {
    FileError::new(code, msg)
}

#[cfg(all(
    feature = "watch",
    any(target_os = "watchos", all(test, target_os = "macos"))
))]
mod watchos_kqueue;

/// The app's own directories on this host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppFolders {
    pub data: PathBuf,
    pub caches: PathBuf,
    pub temp: PathBuf,
    pub shared: Option<PathBuf>,
    pub assets: Option<PathBuf>,
}

/// Request to open the platform file/folder picker.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PickRequest {
    pub is_dir: bool,
    pub multiple: bool,
    pub writable: bool,
    pub persist: bool,
    pub types: Vec<String>,
}

/// One picked file or folder returned by the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickedItem {
    pub lease_id: u64,
    pub bookmark: String,
    pub name: String,
    pub is_dir: bool,
    pub path: Option<PathBuf>,
    pub fd: Option<i32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FileChangeKind {
    Created = 1,
    Modified = 2,
    Removed = 3,
    Renamed = 4,
    Rescan = 5,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    pub watch_id: u64,
    pub kind: FileChangeKind,
    pub path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileError {
    pub code: &'static str,
    pub message: String,
}

impl FileError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for FileError {}

pub trait AssetBackend: Send + Sync {
    fn read_asset(&self, rel_path: &str) -> Result<Vec<u8>, FileError>;
}

pub struct DirAssetBackend {
    root: Option<PathBuf>,
}

impl DirAssetBackend {
    pub fn new(root: Option<PathBuf>) -> Self {
        Self { root }
    }
}

impl AssetBackend for DirAssetBackend {
    fn read_asset(&self, rel_path: &str) -> Result<Vec<u8>, FileError> {
        let root = self.root.as_ref().ok_or_else(|| {
            FileError::new("E_UNAVAILABLE", "this app has no bundled assets directory")
        })?;
        fs::read(safe_join(root, rel_path)?).map_err(|e| {
            let code = if e.kind() == std::io::ErrorKind::NotFound {
                "E_NOT_FOUND"
            } else {
                "E_IO"
            };
            FileError::new(code, format!("read asset `{rel_path}`: {e}"))
        })
    }
}

pub trait PickedBackend: Send + Sync {
    fn pick(&self, request: &PickRequest) -> Result<Vec<PickedItem>, FileError>;
    fn pick_for(
        &self,
        _opening: u64,
        _request_id: u64,
        request: &PickRequest,
    ) -> Result<Vec<PickedItem>, FileError> {
        self.pick(request)
    }
    fn cancel_pick(&self, _opening: u64, _request_id: u64) {}
    fn cancel_opening(&self, _opening: u64) {}
    fn open_picked(&self, bookmark: &str, writable: bool) -> Result<PickedItem, FileError>;
    fn release_picked(&self, lease_id: u64);
}

pub struct UnsupportedPicker {
    reason: String,
}

impl UnsupportedPicker {
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl PickedBackend for UnsupportedPicker {
    fn pick(&self, _: &PickRequest) -> Result<Vec<PickedItem>, FileError> {
        Err(FileError::new("E_UNSUPPORTED", self.reason.clone()))
    }
    fn open_picked(&self, _: &str, _: bool) -> Result<PickedItem, FileError> {
        Err(FileError::new("E_UNSUPPORTED", self.reason.clone()))
    }
    fn release_picked(&self, _: u64) {}
}

/// Joins a relative path under `root`, refusing absolute paths, `..`, NULs, and backslashes.
pub fn safe_join(root: &Path, rel: &str) -> Result<PathBuf, FileError> {
    if rel.is_empty() || rel.contains('\0') || rel.contains('\\') {
        return Err(FileError::new(
            "E_INVALID",
            format!("invalid relative path `{rel}`"),
        ));
    }
    let (mut out, mut depth) = (root.to_path_buf(), 0usize);
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(part) => {
                out.push(part);
                depth += 1;
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(FileError::new(
                    "E_INVALID",
                    format!("path `{rel}` escapes its root"),
                ));
            }
        }
    }
    if depth == 0 {
        return Err(FileError::new("E_INVALID", "path must name an entry"));
    }
    Ok(out)
}

#[cfg(all(
    feature = "watch",
    any(target_os = "linux", target_os = "android", test)
))]
#[derive(Clone, Debug)]
struct WatchEntry {
    path: PathBuf,
    canonical: PathBuf,
    recursive: bool,
}

#[cfg(all(
    feature = "watch",
    any(target_os = "linux", target_os = "android", test)
))]
impl WatchEntry {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn matches(&self, p: &Path) -> bool {
        if self.recursive {
            p.starts_with(&self.path) || p.starts_with(&self.canonical)
        } else {
            p == self.path
                || p == self.canonical
                || p.parent() == Some(self.path.as_path())
                || p.parent() == Some(self.canonical.as_path())
        }
    }
}

/// Tracks the union of overlapping watches on a single shared `notify` instance (Linux/Android, B.19).
#[cfg(all(
    feature = "watch",
    any(target_os = "linux", target_os = "android", test)
))]
#[derive(Default)]
struct SharedWatchPlanner {
    applied: BTreeMap<PathBuf, (PathBuf, bool)>,
}

#[cfg(all(
    feature = "watch",
    any(target_os = "linux", target_os = "android", test)
))]
impl SharedWatchPlanner {
    fn plan_add(
        &mut self,
        canonical: PathBuf,
        path: PathBuf,
        recursive: bool,
    ) -> Option<(PathBuf, bool)> {
        if self
            .applied
            .get(&canonical)
            .is_some_and(|(_, rec)| *rec || !recursive)
        {
            return None;
        }
        self.applied.insert(canonical, (path.clone(), recursive));
        Some((path, recursive))
    }

    fn rollback_add(&mut self, canonical: &Path, remaining: &BTreeMap<u64, WatchEntry>) {
        let need = remaining
            .values()
            .filter(|e| e.canonical == canonical)
            .fold(None, |acc, e| match acc {
                None => Some((e.path.clone(), e.recursive)),
                Some((p, r)) => Some((p, r || e.recursive)),
            });
        match need {
            Some(v) => {
                self.applied.insert(canonical.to_path_buf(), v);
            }
            None => {
                self.applied.remove(canonical);
            }
        }
    }

    fn plan_remove(
        &mut self,
        removed_canonical: &Path,
        remaining: &BTreeMap<u64, WatchEntry>,
    ) -> (Option<PathBuf>, Vec<(PathBuf, bool)>) {
        let mut desired: BTreeMap<PathBuf, (PathBuf, bool)> = BTreeMap::new();
        for e in remaining.values() {
            desired
                .entry(e.canonical.clone())
                .and_modify(|(_, r)| *r |= e.recursive)
                .or_insert_with(|| (e.path.clone(), e.recursive));
        }
        let Some((applied_path, was_rec)) = self.applied.get(removed_canonical).cloned() else {
            return (None, Vec::new());
        };
        if desired
            .get(removed_canonical)
            .is_some_and(|(_, need_rec)| *need_rec || !was_rec)
        {
            return (None, Vec::new());
        }
        self.applied.remove(removed_canonical);
        let mut rewatch = Vec::new();
        for (canon, (path, rec)) in desired {
            if canon == removed_canonical || (was_rec && canon.starts_with(removed_canonical)) {
                self.applied.insert(canon, (path.clone(), rec));
                rewatch.push((path, rec));
            }
        }
        (Some(applied_path), rewatch)
    }
}

#[cfg(all(feature = "watch", not(target_os = "watchos")))]
fn map_notify_kind(kind: notify::EventKind) -> Option<FileChangeKind> {
    use notify::EventKind;
    match kind {
        EventKind::Create(_) => Some(FileChangeKind::Created),
        EventKind::Modify(notify::event::ModifyKind::Name(_)) => Some(FileChangeKind::Renamed),
        EventKind::Modify(_) => Some(FileChangeKind::Modified),
        EventKind::Remove(_) => Some(FileChangeKind::Removed),
        EventKind::Other | EventKind::Any => Some(FileChangeKind::Rescan),
        EventKind::Access(_) => None,
    }
}

#[cfg(all(feature = "watch", not(target_os = "watchos")))]
fn recursive_mode(rec: bool) -> notify::RecursiveMode {
    if rec {
        notify::RecursiveMode::Recursive
    } else {
        notify::RecursiveMode::NonRecursive
    }
}

#[cfg(all(feature = "watch", any(target_os = "linux", target_os = "android")))]
struct SharedWatchHub {
    watcher: Option<notify::RecommendedWatcher>,
    entries: Arc<Mutex<BTreeMap<u64, WatchEntry>>>,
    planner: SharedWatchPlanner,
}

/// Per-session file service (P12: owns all watchers and releases them on drop).
pub struct HostFileService {
    folders: AppFolders,
    assets: Arc<dyn AssetBackend>,
    picker: Arc<dyn PickedBackend>,
    #[cfg(all(feature = "watch", not(target_os = "watchos")))]
    on_change: Arc<dyn Fn(FileChange) + Send + Sync>,
    #[cfg(all(feature = "watch", target_os = "watchos"))]
    watches: Mutex<watchos_kqueue::WatchosKqueueHub>,
    #[cfg(all(feature = "watch", any(target_os = "linux", target_os = "android")))]
    watches: Mutex<SharedWatchHub>,
    #[cfg(all(
        feature = "watch",
        not(any(target_os = "watchos", target_os = "linux", target_os = "android"))
    ))]
    watches: Mutex<BTreeMap<u64, notify::RecommendedWatcher>>,
    #[cfg(not(feature = "watch"))]
    watches: Mutex<BTreeMap<u64, ()>>,
    next_watch: Mutex<u64>,
    next_tmp: std::sync::atomic::AtomicU64,
}

impl HostFileService {
    pub fn new(
        folders: AppFolders,
        assets: Arc<dyn AssetBackend>,
        picker: Arc<dyn PickedBackend>,
        on_change: impl Fn(FileChange) + Send + Sync + 'static,
    ) -> Self {
        let on_change: Arc<dyn Fn(FileChange) + Send + Sync> = Arc::new(on_change);
        #[cfg(not(feature = "watch"))]
        let _ = &on_change;
        Self {
            folders,
            assets,
            picker,
            #[cfg(all(feature = "watch", target_os = "watchos"))]
            watches: Mutex::new(watchos_kqueue::WatchosKqueueHub::new(on_change)),
            #[cfg(all(feature = "watch", not(target_os = "watchos")))]
            on_change,
            #[cfg(all(feature = "watch", any(target_os = "linux", target_os = "android")))]
            watches: Mutex::new(SharedWatchHub {
                watcher: None,
                entries: Arc::default(),
                planner: SharedWatchPlanner::default(),
            }),
            #[cfg(all(
                feature = "watch",
                not(any(target_os = "watchos", target_os = "linux", target_os = "android"))
            ))]
            watches: Mutex::default(),
            #[cfg(not(feature = "watch"))]
            watches: Mutex::default(),
            next_watch: Mutex::new(0),
            next_tmp: std::sync::atomic::AtomicU64::new(0),
        }
    }

    pub fn dirs(&self) -> Result<AppFolders, FileError> {
        for dir in [&self.folders.data, &self.folders.caches, &self.folders.temp]
            .into_iter()
            .chain(self.folders.shared.iter())
        {
            fs::create_dir_all(dir)
                .map_err(|e| FileError::new("E_IO", format!("create {}: {e}", dir.display())))?;
        }
        Ok(self.folders.clone())
    }

    pub fn read_asset(&self, rel_path: &str) -> Result<Vec<u8>, FileError> {
        self.assets.read_asset(rel_path)
    }
    pub fn pick(&self, request: &PickRequest) -> Result<Vec<PickedItem>, FileError> {
        self.picker.pick(request)
    }
    pub fn pick_for(
        &self,
        opening: u64,
        request_id: u64,
        request: &PickRequest,
    ) -> Result<Vec<PickedItem>, FileError> {
        self.picker.pick_for(opening, request_id, request)
    }
    pub fn cancel_pick(&self, opening: u64, request_id: u64) {
        self.picker.cancel_pick(opening, request_id);
    }
    pub fn cancel_opening(&self, opening: u64) {
        self.picker.cancel_opening(opening);
    }
    pub fn open_picked(&self, bookmark: &str, writable: bool) -> Result<PickedItem, FileError> {
        self.picker.open_picked(bookmark, writable)
    }
    pub fn release_picked(&self, lease_id: u64) {
        self.picker.release_picked(lease_id);
    }

    fn alloc_watch_id(&self) -> u64 {
        let mut next = lock(&self.next_watch);
        *next += 1;
        *next
    }

    pub fn watch(&self, path: &Path, recursive: bool) -> Result<u64, FileError> {
        #[cfg(all(feature = "watch", target_os = "watchos"))]
        {
            let id = self.alloc_watch_id();
            lock(&self.watches).watch(id, path, recursive)?;
            Ok(id)
        }
        #[cfg(all(feature = "watch", any(target_os = "linux", target_os = "android")))]
        {
            use notify::{Config, RecommendedWatcher, Watcher};
            let watch_id = self.alloc_watch_id();
            let raw_path = path.to_path_buf();
            let canonical = fs::canonicalize(path).unwrap_or_else(|_| raw_path.clone());
            let mut hub_guard = lock(&self.watches);
            let hub = &mut *hub_guard;
            if hub.watcher.is_none() {
                let (sink, entries_ref) = (self.on_change.clone(), hub.entries.clone());
                hub.watcher = Some(
                    RecommendedWatcher::new(
                        move |res: notify::Result<notify::Event>| {
                            let snap: Vec<_> = lock(&entries_ref)
                                .iter()
                                .map(|(&id, e)| (id, e.clone()))
                                .collect();
                            let emit_all = |kind| {
                                for (id, e) in &snap {
                                    sink(FileChange {
                                        watch_id: *id,
                                        kind,
                                        path: e.path.clone(),
                                    });
                                }
                            };
                            match res {
                                Ok(ev) => {
                                    let Some(kind) = map_notify_kind(ev.kind) else {
                                        return;
                                    };
                                    if ev.paths.is_empty() {
                                        emit_all(kind);
                                    } else {
                                        for p in ev.paths {
                                            for (id, e) in &snap {
                                                if e.matches(&p) {
                                                    sink(FileChange {
                                                        watch_id: *id,
                                                        kind,
                                                        path: p.clone(),
                                                    });
                                                }
                                            }
                                        }
                                    }
                                }
                                Err(_) => emit_all(FileChangeKind::Rescan),
                            }
                        },
                        Config::default(),
                    )
                    .map_err(|e| ferr("E_IO", format!("start watcher: {e}")))?,
                );
            }
            lock(&hub.entries).insert(
                watch_id,
                WatchEntry {
                    path: raw_path.clone(),
                    canonical: canonical.clone(),
                    recursive,
                },
            );
            if let Some((wp, rec)) = hub.planner.plan_add(canonical.clone(), raw_path, recursive) {
                if let Err(e) = hub
                    .watcher
                    .as_mut()
                    .unwrap()
                    .watch(&wp, recursive_mode(rec))
                {
                    let mut entries = lock(&hub.entries);
                    entries.remove(&watch_id);
                    hub.planner.rollback_add(&canonical, &entries);
                    return Err(ferr("E_IO", format!("watch {}: {e}", path.display())));
                }
            }
            Ok(watch_id)
        }
        #[cfg(all(
            feature = "watch",
            not(any(target_os = "watchos", target_os = "linux", target_os = "android"))
        ))]
        {
            use notify::{Config, RecommendedWatcher, Watcher};
            let (watch_id, sink, fallback) = (
                self.alloc_watch_id(),
                self.on_change.clone(),
                path.to_path_buf(),
            );
            let mut watcher = RecommendedWatcher::new(
                move |res: notify::Result<notify::Event>| match res {
                    Ok(ev) => {
                        let Some(kind) = map_notify_kind(ev.kind) else {
                            return;
                        };
                        if ev.paths.is_empty() {
                            sink(FileChange {
                                watch_id,
                                kind,
                                path: fallback.clone(),
                            });
                        } else {
                            for path in ev.paths {
                                sink(FileChange {
                                    watch_id,
                                    kind,
                                    path,
                                });
                            }
                        }
                    }
                    Err(_) => sink(FileChange {
                        watch_id,
                        kind: FileChangeKind::Rescan,
                        path: fallback.clone(),
                    }),
                },
                Config::default(),
            )
            .map_err(|e| ferr("E_IO", format!("start watcher: {e}")))?;
            watcher
                .watch(path, recursive_mode(recursive))
                .map_err(|e| ferr("E_IO", format!("watch {}: {e}", path.display())))?;
            lock(&self.watches).insert(watch_id, watcher);
            Ok(watch_id)
        }
        #[cfg(not(feature = "watch"))]
        {
            let _ = (path, recursive);
            Err(ferr(
                "E_UNSUPPORTED",
                "file watching is not linked in this build",
            ))
        }
    }

    pub fn unwatch(&self, watch_id: u64) {
        #[cfg(all(feature = "watch", target_os = "watchos"))]
        lock(&self.watches).unwatch(watch_id);
        #[cfg(all(feature = "watch", any(target_os = "linux", target_os = "android")))]
        {
            use notify::Watcher;
            let mut hub_guard = lock(&self.watches);
            let hub = &mut *hub_guard;
            let (is_empty, unwatch_path, rewatch) = {
                let mut entries = lock(&hub.entries);
                let removed = entries.remove(&watch_id);
                let empty = entries.is_empty();
                let (up, rw) = match removed {
                    Some(_) if empty => {
                        hub.planner.applied.clear();
                        (None, Vec::new())
                    }
                    Some(e) => hub.planner.plan_remove(&e.canonical, &entries),
                    None => (None, Vec::new()),
                };
                (empty, up, rw)
            };
            if is_empty {
                hub.watcher = None;
            } else if let Some(w) = hub.watcher.as_mut() {
                if let Some(p) = unwatch_path {
                    let _ = w.unwatch(&p);
                }
                for (p, rec) in rewatch {
                    let _ = w.watch(&p, recursive_mode(rec));
                }
            }
        }
        #[cfg(not(all(
            feature = "watch",
            any(target_os = "watchos", target_os = "linux", target_os = "android")
        )))]
        {
            lock(&self.watches).remove(&watch_id);
        }
    }

    pub fn unwatch_all(&self) {
        #[cfg(all(feature = "watch", target_os = "watchos"))]
        lock(&self.watches).unwatch_all();
        #[cfg(all(feature = "watch", any(target_os = "linux", target_os = "android")))]
        {
            let mut hub = lock(&self.watches);
            lock(&hub.entries).clear();
            hub.planner.applied.clear();
            hub.watcher = None;
        }
        #[cfg(not(all(
            feature = "watch",
            any(target_os = "watchos", target_os = "linux", target_os = "android")
        )))]
        lock(&self.watches).clear();
    }

    fn private_root(&self) -> Result<PathBuf, FileError> {
        let root = self.folders.data.join("private");
        fs::create_dir_all(&root)
            .map_err(|e| FileError::new("E_IO", format!("create private store: {e}")))?;
        Ok(root)
    }

    pub fn private_read(&self, rel_path: &str) -> Result<Option<Vec<u8>>, FileError> {
        match fs::read(safe_join(&self.private_root()?, rel_path)?) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(FileError::new("E_IO", format!("read `{rel_path}`: {e}"))),
        }
    }

    pub fn private_write(&self, rel_path: &str, data: &[u8]) -> Result<(), FileError> {
        let root = self.private_root()?;
        let path = safe_join(&root, rel_path)?;
        let parent = path.parent().unwrap_or(&root);
        fs::create_dir_all(parent)
            .map_err(|e| FileError::new("E_IO", format!("mkdir for `{rel_path}`: {e}")))?;
        let seq = self
            .next_tmp
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let inst = self as *const Self as usize;
        let tmp = parent.join(format!(".exact-tmp-{}-{inst:x}-{seq}", std::process::id()));
        if let Err(e) = fs::write(&tmp, data).and_then(|()| fs::rename(&tmp, &path)) {
            let _ = fs::remove_file(&tmp);
            return Err(FileError::new("E_IO", format!("write `{rel_path}`: {e}")));
        }
        Ok(())
    }

    pub fn private_remove(&self, rel_path: &str) -> Result<(), FileError> {
        match fs::remove_file(safe_join(&self.private_root()?, rel_path)?) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(FileError::new("E_IO", format!("remove `{rel_path}`: {e}"))),
        }
    }

    pub fn private_list(&self, rel_dir: &str) -> Result<Vec<String>, FileError> {
        let root = self.private_root()?;
        let dir = if rel_dir.is_empty() {
            root
        } else {
            safe_join(&root, rel_dir)?
        };
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(FileError::new("E_IO", format!("list `{rel_dir}`: {e}"))),
        };
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| FileError::new("E_IO", e.to_string()))?;
            if let Some(name) = entry
                .file_name()
                .to_str()
                .filter(|n| !n.starts_with(".exact-tmp-"))
            {
                names.push(name.to_owned());
            }
        }
        names.sort();
        Ok(names)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    fn test_folders(root: &Path, shared: bool, assets: Option<PathBuf>) -> AppFolders {
        AppFolders {
            data: root.join("data"),
            caches: root.join("caches"),
            temp: root.join("temp"),
            shared: shared.then(|| root.join("shared")),
            assets,
        }
    }

    /// How long a busy system may take to report a change.
    const REPORT: Duration = Duration::from_secs(30);

    fn wait_watch(rx: &mpsc::Receiver<FileChange>, id: u64, suffix: &str) -> bool {
        let dl = Instant::now() + REPORT;
        while Instant::now() < dl {
            if let Ok(ev) = rx.recv_timeout(Duration::from_millis(100)) {
                if ev.watch_id == id && ev.path.ends_with(suffix) {
                    return true;
                }
            }
        }
        false
    }

    #[test]
    fn folders_assets_private_files_and_native_watcher_work_end_to_end() {
        let tmp = tempfile::tempdir().unwrap();
        let assets = tmp.path().join("assets");
        fs::create_dir_all(&assets).unwrap();
        fs::write(assets.join("hello.txt"), b"bundled").unwrap();
        let (tx, rx) = mpsc::channel();
        let svc = HostFileService::new(
            test_folders(tmp.path(), true, Some(assets.clone())),
            Arc::new(DirAssetBackend::new(Some(assets))),
            Arc::new(UnsupportedPicker::new("no picker")),
            move |c| {
                let _ = tx.send(c);
            },
        );
        let dirs = svc.dirs().unwrap();
        assert!(
            dirs.data.is_dir()
                && dirs.caches.is_dir()
                && dirs.temp.is_dir()
                && dirs.shared.as_ref().unwrap().is_dir()
        );
        assert_eq!(svc.read_asset("hello.txt").unwrap(), b"bundled");
        assert_eq!(
            svc.read_asset("../escape.txt").unwrap_err().code,
            "E_INVALID"
        );

        svc.private_write("notes/a.txt", b"one").unwrap();
        assert_eq!(
            svc.private_read("notes/a.txt").unwrap().as_deref(),
            Some(&b"one"[..])
        );
        assert_eq!(svc.private_list("notes").unwrap(), vec!["a.txt"]);
        svc.private_remove("notes/a.txt").unwrap();
        assert_eq!(svc.private_read("notes/a.txt").unwrap(), None);

        let wid = svc.watch(&dirs.data, false).unwrap();
        fs::write(dirs.data.join("watched.txt"), b"changed").unwrap();
        assert_eq!(rx.recv_timeout(REPORT).unwrap().watch_id, wid);
        svc.unwatch(wid);
    }

    #[test]
    fn seeded_path_traversal_and_absolute_paths_are_refused() {
        let root = Path::new("/tmp/exact-seeded-root");
        assert!(
            safe_join(root, "../outside").is_err()
                && safe_join(root, "/etc/passwd").is_err()
                && safe_join(root, "nested/../../escape").is_err()
        );
        assert_eq!(
            safe_join(root, "notes/item.txt").unwrap(),
            root.join("notes/item.txt")
        );
    }

    #[test]
    fn private_write_is_atomic_under_concurrent_readers_and_writers() {
        let tmp = tempfile::tempdir().unwrap();
        let svc = Arc::new(HostFileService::new(
            test_folders(tmp.path(), false, None),
            Arc::new(DirAssetBackend::new(None)),
            Arc::new(UnsupportedPicker::new("none")),
            |_| {},
        ));
        let size = 65_536usize;
        svc.private_write("shared.bin", &vec![b'A'; size]).unwrap();
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let writers: Vec<_> = [b'A', b'B', b'C', b'D']
            .into_iter()
            .map(|fill| {
                let (s, payload) = (svc.clone(), vec![fill; size]);
                std::thread::spawn(move || {
                    for _ in 0..40 {
                        s.private_write("shared.bin", &payload).unwrap();
                    }
                })
            })
            .collect();
        let readers: Vec<_> = (0..2)
            .map(|_| {
                let (s, d) = (svc.clone(), done.clone());
                std::thread::spawn(move || {
                    let mut reads = 0usize;
                    while !d.load(std::sync::atomic::Ordering::Relaxed) || reads < 10 {
                        if let Some(b) = s.private_read("shared.bin").unwrap() {
                            reads += 1;
                            assert!(b.len() == size && b.iter().all(|&x| x == b[0]));
                        }
                    }
                })
            })
            .collect();
        for t in writers {
            t.join().unwrap();
        }
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        for r in readers {
            r.join().unwrap();
        }
        assert_eq!(svc.private_list("").unwrap(), vec!["shared.bin"]);
    }

    #[test]
    fn b19_overlapping_watches_preserve_recursion_and_child_watches_on_unwatch() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, sub) = (tmp.path().join("root"), tmp.path().join("root/sub"));
        let deep = sub.join("deep");
        fs::create_dir_all(&deep).unwrap();
        let (tx, rx) = mpsc::channel();
        let svc = HostFileService::new(
            test_folders(tmp.path(), false, None),
            Arc::new(DirAssetBackend::new(None)),
            Arc::new(UnsupportedPicker::new("none")),
            move |c| {
                let _ = tx.send(c);
            },
        );

        let (rec_id, nonrec_id) = (
            svc.watch(&root, true).unwrap(),
            svc.watch(&root, false).unwrap(),
        );
        std::thread::sleep(Duration::from_millis(80));
        while rx.try_recv().is_ok() {}
        fs::write(deep.join("nested.txt"), b"nested").unwrap();
        assert!(
            wait_watch(&rx, rec_id, "nested.txt"),
            "non-recursive watch downgraded recursive watch"
        );
        svc.unwatch(nonrec_id);

        let child_id = svc.watch(&sub, false).unwrap();
        svc.unwatch(rec_id);
        std::thread::sleep(Duration::from_millis(80));
        while rx.try_recv().is_ok() {}
        fs::write(sub.join("child.txt"), b"child").unwrap();
        assert!(
            wait_watch(&rx, child_id, "child.txt"),
            "unwatching parent broke surviving child watch"
        );
        svc.unwatch(child_id);
    }

    #[test]
    fn b19_shared_watch_planner_keeps_union_and_rewatches_children_on_unwatch() {
        let (mut planner, mut entries) = (SharedWatchPlanner::default(), BTreeMap::new());
        let (root, sub, other) = (
            PathBuf::from("/tmp/root"),
            PathBuf::from("/tmp/root/sub"),
            PathBuf::from("/tmp/other"),
        );
        let mk = |p: &Path, recursive| WatchEntry {
            path: p.to_path_buf(),
            canonical: p.to_path_buf(),
            recursive,
        };
        entries.insert(1, mk(&root, true));
        assert_eq!(
            planner.plan_add(root.clone(), root.clone(), true),
            Some((root.clone(), true))
        );
        entries.insert(2, mk(&root, false));
        assert_eq!(planner.plan_add(root.clone(), root.clone(), false), None);
        entries.insert(3, mk(&sub, false));
        assert_eq!(
            planner.plan_add(sub.clone(), sub.clone(), false),
            Some((sub.clone(), false))
        );
        entries.remove(&1);
        let (unwatch, rewatch) = planner.plan_remove(&root, &entries);
        assert_eq!(unwatch, Some(root.clone()));
        assert!(
            rewatch.contains(&(root.clone(), false)) && rewatch.contains(&(sub.clone(), false))
        );
        assert_eq!(
            planner.plan_add(other.clone(), other.clone(), true),
            Some((other.clone(), true))
        );
        planner.rollback_add(&other, &entries);
        assert!(!planner.applied.contains_key(&other));
    }

    #[test]
    fn private_write_across_distinct_service_instances_does_not_collide() {
        let tmp = tempfile::tempdir().unwrap();
        let folders = AppFolders {
            data: tmp.path().join("data"),
            caches: tmp.path().join("caches"),
            temp: tmp.path().join("temp"),
            shared: None,
            assets: None,
        };
        let barrier = Arc::new(std::sync::Barrier::new(6));
        let mut threads = Vec::new();
        for idx in 0..6u8 {
            let folders = folders.clone();
            let barrier = barrier.clone();
            threads.push(std::thread::spawn(move || {
                let svc = HostFileService::new(
                    folders,
                    Arc::new(DirAssetBackend::new(None)),
                    Arc::new(UnsupportedPicker::new("none")),
                    |_| {},
                );
                let name = format!("lang-{idx}.txt");
                let payload = vec![b'a' + idx; 4096];
                barrier.wait();
                for _ in 0..25 {
                    svc.private_write(&name, &payload).unwrap();
                    let got = svc.private_read(&name).unwrap().unwrap();
                    assert_eq!(got, payload, "lang-{idx} observed clobbered bytes");
                }
            }));
        }
        for t in threads {
            t.join().unwrap();
        }
    }
}
