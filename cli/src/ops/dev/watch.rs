//! App input closure fingerprinting for `exact dev` (LLP 1199 D4).
//! Walks the app directory skipping build artifacts, tracking file metadata and optional
//! top-level files. The build also reports explicit file lookups outside that walk.

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs,
    hash::{DefaultHasher, Hasher},
    io::{self, ErrorKind, Read},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

use exact_engine_carrier::contents;
use exact_module_schema::local::{linked, variant::selected};

#[cfg(target_os = "macos")]
mod fsevents;
mod unwalked;
pub(super) use unwalked::unwalked;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Input {
    Key(u8),
    Saved,
    Timeout,
    Closed,
}

impl Input {
    pub(super) fn for_app(
        self,
        app: &Path,
        missing: &mut Option<Instant>,
        now: Instant,
    ) -> Option<Self> {
        if matches!(self, Self::Closed | Self::Key(b'q' | 0x03)) {
            return Some(self);
        }
        if exact_session::folder_gone(app, missing, now) {
            eprintln!("exact dev: the app folder has been missing for a minute");
            return Some(Self::Closed);
        }
        missing.is_none().then_some(self)
    }

    pub(super) fn scan_due(self, last: Instant, interval: Duration) -> bool {
        self == Self::Saved || last.elapsed() >= interval
    }
}

// Keep the normal cadence on large trees. InputWatch finishes each
// rebuild with a clean scan, so compiler time never sets the interval.
pub(super) fn poll_interval(web: bool, native: bool, scan: Duration) -> Duration {
    if (web || native) && scan <= Duration::from_millis(1) {
        Duration::from_millis(100)
    } else {
        Duration::from_millis(300)
    }
}

pub fn idle(app: &Path) -> impl Fn(Duration) -> bool {
    let wait = input(app, false, None);
    move |delay| wait(delay) == Input::Saved
}

/// A save only wakes the next metadata scan. The timer still covers external
/// inputs, deletions, unavailable watches and dropped events.
pub(super) fn input(
    _app: &Path,
    interactive: bool,
    _data_dir: Option<&Path>,
) -> impl Fn(Duration) -> Input {
    #[cfg(target_os = "linux")]
    let (root, events, costs) = {
        use rustix::fs::inotify::{init, CreateFlags};
        let costs = contract::costs_path().map(CostWatch::new);
        let root = costs
            .as_ref()
            .and_then(|_| _app.canonicalize().ok())
            .unwrap_or_else(|| _app.to_owned());
        let events = init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK).and_then(|fd| {
            watch_folder(&fd, &root, costs.as_ref())?;
            Ok(fd)
        });
        (root, events.ok(), costs)
    };
    #[cfg(target_os = "macos")]
    let events = fsevents::Events::start(_app, _data_dir);
    move |delay: Duration| {
        #[cfg(target_os = "macos")]
        if let Some(events) = &events {
            if let Ok(input) = events.wait(delay, interactive) {
                return input;
            }
        }
        let delay = if interactive {
            let mut byte = [0];
            match io::stdin().read(&mut byte) {
                // Timeout from `stty min 0 time 1`, not EOF.
                Ok(0) => Duration::ZERO,
                Ok(_) => return Input::Key(byte[0]),
                Err(_) => return Input::Closed,
            }
        } else {
            delay
        };
        #[cfg(target_os = "linux")]
        if let Some(fd) = &events {
            if let Ok(saved) = wait_for_input(fd, &root, delay, costs.as_ref()) {
                return if saved { Input::Saved } else { Input::Timeout };
            }
        }
        std::thread::sleep(delay);
        Input::Timeout
    }
}

/// An inotify event gives the directory's watch number and the file name separately.
#[cfg(any(target_os = "linux", test))]
struct CostWatch {
    path: PathBuf,
    directory: std::cell::Cell<Option<i32>>,
}

#[cfg(any(target_os = "linux", test))]
impl CostWatch {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            directory: std::cell::Cell::new(None),
        }
    }

    fn watch(&self, folder: &Path, wd: i32) {
        if self.path.parent() == Some(folder) {
            self.directory.set(Some(wd));
        }
    }

    fn matches(&self, wd: i32, name: &str) -> bool {
        self.directory.get() == Some(wd) && self.path.file_name() == Some(OsStr::new(name))
    }
}

/// Watch `folder` and those below it that can hold sources. To watch one again changes nothing.
#[cfg(target_os = "linux")]
fn watch_folder(
    fd: &rustix::fd::OwnedFd,
    folder: &Path,
    costs: Option<&CostWatch>,
) -> rustix::io::Result<()> {
    use rustix::fs::inotify::{add_watch, WatchFlags};
    // An editor can move or delete the old file before it writes the new
    // one. A scan between the two would build without the source.
    let mask = WatchFlags::CLOSE_WRITE | WatchFlags::MOVED_TO | WatchFlags::CREATE;
    let wd = add_watch(fd, folder, mask)?;
    if let Some(output) = costs {
        output.watch(folder, wd);
    }
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let below = entry.file_type().is_ok_and(|ty| ty.is_dir());
        if below && entry.file_name().to_str().is_some_and(listed) {
            // The timer covers a folder over the system's limit of watches.
            let _ = watch_folder(fd, &entry.path(), costs);
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn wait_for_input(
    fd: &rustix::fd::OwnedFd,
    root: &Path,
    delay: Duration,
    costs: Option<&CostWatch>,
) -> rustix::io::Result<bool> {
    use rustix::event::{poll, PollFd, PollFlags};
    use rustix::fs::inotify::{ReadFlags, Reader};
    let start = std::time::Instant::now();
    let mut descriptors = [PollFd::new(fd, PollFlags::IN)];
    let mut buffer = [std::mem::MaybeUninit::uninit(); 4096];
    let mut events = Reader::new(fd, &mut buffer);
    let mut left = delay;
    loop {
        if poll(&mut descriptors, Some(&left.try_into().unwrap()))? == 0 {
            return Ok(false);
        }
        // A log, a save and a new folder can arrive in the same batch.
        let (mut wakes, mut folder) = (false, false);
        loop {
            let event = events.next()?;
            let saved = |name: &str| {
                listed(name)
                    && !name.ends_with('~')
                    && !costs.is_some_and(|output| output.matches(event.wd(), name))
            };
            let named = event
                .file_name()
                .is_none_or(|s| s.to_str().is_ok_and(saved));
            folder |= named && event.events().contains(ReadFlags::ISDIR);
            // The creation of a file precedes its contents.
            wakes |= named && !event.events().contains(ReadFlags::CREATE);
            if events.is_buffer_empty() {
                break;
            }
        }
        if folder {
            // Files can be in the new folder already.
            if let Some(output) = costs {
                output.directory.set(None);
            }
            watch_folder(fd, root, costs)?;
        }
        if wakes || folder {
            return Ok(true);
        }
        left = delay.saturating_sub(start.elapsed());
        if left.is_zero() {
            return Ok(false);
        }
    }
}

// A program can write to its log all the time. A log that the app reads is an import.
fn listed(name: &str) -> bool {
    !matches!(name, "target" | "node_modules") && !name.starts_with('.') && !name.ends_with(".log")
}

/// How long saves can hold back what was built, from the first build that they replaced.
pub(super) const HOLD: Duration = Duration::from_secs(2);

type Stamp = (u64, Option<SystemTime>, (u64, u64));

/// Leave room for filesystems that round timestamps to two seconds.
const TIME_STEP: Duration = Duration::from_secs(2);

/// The largest input whose contents are compared, in bytes. Every look reads them again.
const FRESH_SIZE: u64 = 1 << 20;

/// The same for an input that did not change lately, which is read once.
const SETTLED_SIZE: u64 = 1 << 16;

#[derive(Default, PartialEq, Eq)]
struct Snapshot {
    files: Vec<(PathBuf, Stamp)>,
    imports: Vec<(PathBuf, Option<Stamp>)>,
    has_locale_directory: bool,
    surface: Option<Stamp>,
}

pub enum SourceTarget {
    Web = 1,
    Macos = 2,
    Ios = 4,
    Android = 8,
    IosPreview = 16,
}

pub struct InputWatch {
    root: PathBuf,
    data_dir: Option<PathBuf>,
    app_dirs: Option<Vec<(u64, u64)>>,
    surface_path: PathBuf,
    /// Each path stays until the last target that reads it retires it.
    readers: BTreeMap<PathBuf, u8>,
    seen: Snapshot,
    scratch: Snapshot,
    watch_ios: bool,
    scripts: Option<Box<exact_js_ts_build::calls::WatchInputs>>,
    ts_imports: Option<Vec<(PathBuf, Option<Stamp>)>>,
    data: Option<Data>,
    /// The last capture began before the build read any inputs.
    captured: SystemTime,
    fresh: Fresh,
    /// Keep a digest after a file leaves the recent set, so an equal save stays a no-op.
    contents: BTreeMap<PathBuf, (Stamp, Option<u64>)>,
    changed: Option<BTreeSet<PathBuf>>,
    /// Whether something that the last build made was not shown, because of a newer save.
    skipped: bool,
    /// When the first of the builds in a row that were not shown ended.
    held: Option<SystemTime>,
}

/// The contents of the inputs up to [`FRESH_SIZE`] that changed shortly before a capture. A second
/// save of the same length in one step of the file system's clock keeps the stamp.
struct Fresh {
    since: SystemTime,
    files: Vec<(PathBuf, Option<u64>)>,
}

type Find = fn(&Path) -> Result<BTreeSet<PathBuf>, String>;

/// What decides the build of an app's data crate, which can be outside the app's folder.
struct Data {
    find: Find,
    /// The files and folders that `find` gave, and those that only the last build could tell.
    paths: [BTreeSet<PathBuf>; 2],
    seen: BTreeMap<PathBuf, Option<Stamp>>,
}

impl Data {
    fn read(&self) -> BTreeMap<PathBuf, Option<Stamp>> {
        let paths = self.paths.iter().flatten().flat_map(|path| contents(path));
        paths.map(|path| (path.clone(), probe(&path))).collect()
    }

    fn find(&mut self, root: &Path) -> BTreeMap<PathBuf, Option<Stamp>> {
        // Keep the old paths on failure so a repair to any of them wakes the watcher.
        if let Ok(paths) = (self.find)(root) {
            self.paths[0] = paths;
        }
        self.read()
    }
}

impl Snapshot {
    fn capture_into<'a>(
        &mut self,
        root: &Path,
        surface: &Path,
        imports: impl Iterator<Item = &'a PathBuf>,
        data_dir: Option<&Path>,
    ) {
        self.files.clear();
        walk_app(root, &mut self.files, data_dir);
        // The walk produces a single spelling of each path. Direct comparison
        // avoids parsing each path into components on every idle scan.
        self.files
            .sort_unstable_by(|(a, _), (b, _)| a.as_os_str().cmp(b.as_os_str()));
        self.imports.clear();
        self.imports.extend(imports.map(|p| (p.clone(), probe(p))));
        self.surface = probe(surface);
        self.has_locale_directory = root.join("strings").is_dir();
    }
}

impl InputWatch {
    pub fn new(app: &Path) -> Self {
        Self::excluding(app, None)
    }

    /// Skip the provider's data in the directory walk. Explicit imports stay watched.
    pub fn excluding(app: &Path, data_dir: Option<&Path>) -> Self {
        let root = app.canonicalize().unwrap_or_else(|_| app.to_owned());
        let surface_path = root.join(contract::SURFACE_ARGUMENTS_FILE);
        let captured = SystemTime::now();
        let mut seen = Snapshot::default();
        seen.capture_into(&root, &surface_path, std::iter::empty(), data_dir);
        let mut watch = Self {
            seen,
            scratch: Snapshot::default(),
            app_dirs: directory_ids(&root),
            root,
            data_dir: data_dir.map(Path::to_owned),
            surface_path,
            readers: BTreeMap::new(),
            watch_ios: false,
            scripts: None,
            ts_imports: None,
            data: None,
            captured,
            fresh: Fresh {
                since: captured,
                files: Vec::new(),
            },
            contents: BTreeMap::new(),
            changed: None,
            skipped: false,
            held: None,
        };
        watch.remember();
        watch
    }

    /// The directory walk stamps links themselves. Explicit lookups follow links
    /// and keep a place for a missing file so that its return wakes the watcher.
    fn inputs(
        &mut self,
    ) -> (
        &mut Vec<(PathBuf, Stamp)>,
        impl Iterator<Item = (&PathBuf, &mut Option<Stamp>)>,
    ) {
        let imports = self
            .seen
            .imports
            .iter_mut()
            .chain(self.ts_imports.iter_mut().flatten())
            .map(|(path, stamp)| (&*path, stamp));
        let data = self.data.iter_mut().flat_map(|data| &mut data.seen);
        let surface = (&self.surface_path, &mut self.seen.surface);
        (&mut self.seen.files, imports.chain(data).chain([surface]))
    }

    /// The inputs that the running build has to look at again, also those of the builds before it
    /// that were not shown. `None` means all of them, because a person asked for the build.
    pub fn changed(&self) -> Option<&BTreeSet<PathBuf>> {
        self.changed.as_ref()
    }

    /// Whether a save has replaced what the running build read. Ask just before showing what it
    /// made, and show nothing if so. The save stays pending, and [`Self::rebuild`] builds it next.
    /// A build that a person asked for is always shown, and so is one after [`HOLD`].
    pub fn superseded(&mut self) -> bool {
        let over = |since: SystemTime| since.elapsed().map_or(true, |held| held >= HOLD);
        if self.changed.is_none() || self.held.is_some_and(over) {
            return false;
        }
        // An input that this build found has no earlier stamp to compare.
        self.scratch.capture_into(
            &self.root,
            &self.surface_path,
            self.seen.imports.iter().map(|(path, _)| path),
            self.data_dir.as_deref(),
        );
        // A file that was written again with the same contents replaces nothing.
        let data = self.data.as_ref().map(Data::read);
        let newer = self.differing(data.as_ref()).iter().any(|path| {
            let known = self.contents.get(path).and_then(|(_, digest)| *digest);
            known.is_none() || path.is_symlink() || digest(path) != known
        });
        if newer {
            self.skipped = true;
            self.held.get_or_insert_with(SystemTime::now);
        }
        newer
    }

    #[cfg(all(test, target_os = "macos"))]
    pub(super) fn saving(app: &Path, path: &str) -> Self {
        let mut watch = Self::new(app);
        watch.changed = Some([app.join(path)].into());
        watch
    }

    /// The inputs that are not as the last build found them.
    fn differing(&self, data: Option<&BTreeMap<PathBuf, Option<Stamp>>>) -> BTreeSet<PathBuf> {
        fn between<T: PartialEq>(old: &[(PathBuf, T)], new: &[(PathBuf, T)]) -> Vec<PathBuf> {
            let [old, new] = [old, new].map(|all| {
                let all = all.iter().map(|(path, stamp)| (path, stamp));
                all.collect::<BTreeMap<_, _>>()
            });
            let paths = old.keys().chain(new.keys());
            let paths = paths.filter(|path| old.get(*path) != new.get(*path));
            paths.map(|path| path.to_path_buf()).collect()
        }
        let (old, new) = (&self.seen, &self.scratch);
        let mut paths: BTreeSet<_> = between(&old.files, &new.files).into_iter().collect();
        paths.extend(between(&old.imports, &new.imports));
        let typescript = self.ts_imports.iter().flatten();
        let typescript = typescript.filter(|(path, stamp)| probe(path) != *stamp);
        paths.extend(typescript.map(|(path, _)| path.clone()));
        if let (Some(data), Some(now)) = (&self.data, data) {
            let all = data.seen.keys().chain(now.keys());
            let all = all.filter(|path| data.seen.get(*path) != now.get(*path));
            paths.extend(all.cloned());
        }
        let fresh = self.fresh.files.iter();
        let fresh = fresh.filter(|(path, known)| digest(path) != *known);
        paths.extend(fresh.map(|(path, _)| path.clone()));
        if old.surface != new.surface {
            paths.insert(self.surface_path.clone());
        }
        if old.has_locale_directory != new.has_locale_directory {
            paths.insert(self.root.join("strings"));
        }
        paths
    }

    /// Keep the contents of the inputs. A later save could repeat the stamp of a recent one.
    fn remember(&mut self) {
        self.refresh_contents(None);
    }

    /// A save during dependency discovery can change a file the walk already passed.
    /// Include it in this build and ignore the later stamp for the same contents.
    fn refresh_contents(&mut self, mut edits: Option<&mut BTreeSet<PathBuf>>) {
        let since = self.captured;
        let mut files = Vec::new();
        let before = std::mem::take(&mut self.contents);
        let mut contents = BTreeMap::new();
        let mut refresh = |path: &PathBuf, captured: Option<Stamp>, follow: bool| {
            if let Some(&(now, _)) = contents.get(path) {
                return Some(now);
            }
            let entry = fs::symlink_metadata(path).ok();
            let link = entry.as_ref().is_some_and(fs::Metadata::is_symlink);
            let target = if link { fs::metadata(path).ok() } else { None };
            let file = if link {
                target.as_ref()
            } else {
                entry.as_ref()
            };
            let meta = if follow {
                file
            } else {
                entry.as_ref().filter(|m| m.is_file() || m.is_symlink())
            };
            let now = meta.map(|m| stamp(path, m.clone(), follow));
            // Size limits bound the reads. A changed stamp still counts without a digest.
            if captured != now {
                let Some(paths) = &mut edits else {
                    // A build can add a watch after reading this file. Leave the edit pending.
                    return captured;
                };
                paths.insert(path.clone());
            }
            let now = now?;
            let Some(meta) = file.filter(|m| m.is_file() && m.len() <= FRESH_SIZE) else {
                return Some(now);
            };
            let at = changed(meta).or_else(|| meta.modified().ok());
            let fresh = at.is_none_or(|at| at + TIME_STEP > since);
            // Even identical modules can resolve their imports differently through a link.
            if link || (!fresh && meta.len() > SETTLED_SIZE) {
                if fresh {
                    files.push((path.clone(), digest(path)));
                }
                return Some(now);
            }
            let previous = before.get(path);
            let check = fresh || edits.as_ref().is_some_and(|paths| paths.contains(path));
            let known = match previous {
                Some((then, known)) if !check && *then == now => *known,
                _ => digest(path),
            };
            let old = previous.and_then(|(_, digest)| *digest);
            if let (Some(paths), Some(old)) = (&mut edits, old) {
                if known == Some(old) {
                    paths.remove(path);
                } else {
                    paths.insert(path.clone());
                }
            }
            if fresh {
                files.push((path.clone(), known));
            }
            contents.insert(path.clone(), (now, known));
            Some(now)
        };
        let (walked, lookups) = self.inputs();
        walked.retain_mut(|(path, stamp)| {
            let Some(now) = refresh(path, Some(*stamp), false) else {
                return false;
            };
            *stamp = now;
            true
        });
        for (path, captured) in lookups {
            *captured = refresh(path, *captured, true);
        }
        self.fresh = Fresh { since, files };
        self.contents = contents;
    }

    fn capture(&mut self) {
        self.captured = SystemTime::now();
        self.scratch.capture_into(
            &self.root,
            &self.surface_path,
            self.readers.keys(),
            self.data_dir.as_deref(),
        );
    }

    /// Confirm a clean scan against the contents of recently written files.
    fn confirm_unchanged(&mut self) -> bool {
        if self.fresh.files.is_empty() {
            return true;
        }
        // The build can have retired some of them.
        let files = std::mem::take(&mut self.fresh.files);
        let (walked, lookups) = self.inputs();
        let inputs: BTreeSet<_> = walked
            .iter()
            .map(|(path, _)| path)
            .chain(lookups.filter_map(|(path, stamp)| stamp.is_some().then_some(path)))
            .collect();
        let kept = files
            .iter()
            .all(|(path, known)| !inputs.contains(path) || digest(path) == *known);
        self.fresh.files = files;
        if !kept {
            // A save between the walk and the contents check would give this build
            // the old stamp and the new contents, starting a second build for one save.
            self.capture();
        } else if self.captured > self.fresh.since + TIME_STEP {
            self.fresh.files.clear();
        }
        kept
    }

    /// Watch what `exact dev` builds for `host`. The web build reports the files that it read.
    pub fn opens(&mut self, host: Option<&str>) {
        if matches!(host, Some("macos" | "ios" | "android")) {
            self.watch_ios |= host == Some("ios");
            self.watch_typescript();
            self.remember();
        }
    }

    pub fn draws_ios_canvas(&mut self, enabled: bool) {
        if !enabled {
            self.data = None;
        } else if self.data.is_none() {
            self.watch_data(super::ios::drawing_inputs);
        }
    }

    pub fn watch_typescript(&mut self) {
        self.ts_imports = Some(self.typescript_inputs());
    }

    fn typescript_inputs(&mut self) -> Vec<(PathBuf, Option<Stamp>)> {
        let scripts = self.scripts.get_or_insert_with(Default::default);
        let paths = scripts.paths(&self.root, self.watch_ios);
        unwalked(&self.root, self.data_dir.as_deref(), paths)
            .into_iter()
            .map(|path| {
                let stamp = probe(&path);
                (path, stamp)
            })
            .collect()
    }

    pub fn watch_data(&mut self, find: Find) {
        self.captured = SystemTime::now();
        let (paths, seen) = Default::default();
        let mut data = Data { find, paths, seen };
        data.seen = data.find(&self.root);
        self.data = Some(data);
        self.remember();
    }

    /// Follow what the build that just ended `read` beside the inputs that were known before it.
    pub fn built(&mut self, read: BTreeSet<PathBuf>) {
        let Some(data) = &mut self.data else { return };
        data.paths[1] = read;
        let before = std::mem::take(&mut data.seen);
        data.seen = data.read();
        // A path that changed during the build stays unknown, so the next look builds again.
        data.seen.retain(|path, stamp| match before.get(path) {
            Some(known) => {
                *stamp = *known;
                true
            }
            None => unchanged(path, &self.root, self.captured - TIME_STEP),
        });
        // A listing does not name a file that was deleted during the build.
        let watched = |path: &Path| {
            let mut above = path.ancestors().skip(1);
            above.any(|folder| data.paths.iter().any(|paths| paths.contains(folder)))
        };
        let deleted = before.into_iter().filter(|(path, known)| {
            known.is_some() && watched(path) && fs::symlink_metadata(path).is_err()
        });
        data.seen.extend(deleted);
    }

    pub fn observe(&mut self, target: SourceTarget, paths: Vec<PathBuf>, complete: bool) {
        self.observe_since(target, paths, complete, self.captured);
    }

    #[cfg(test)]
    pub(super) fn scan_after_timestamp_margin(&mut self) {
        self.captured = SystemTime::now() + 2 * TIME_STEP;
    }

    pub(super) fn observe_preview(
        &mut self,
        paths: Vec<PathBuf>,
        complete: bool,
        started: SystemTime,
    ) {
        self.observe_since(SourceTarget::IosPreview, paths, complete, started);
    }

    fn observe_since(
        &mut self,
        target: SourceTarget,
        paths: Vec<PathBuf>,
        complete: bool,
        started: SystemTime,
    ) {
        let target = target as u8;
        if complete {
            self.readers.retain(|_, readers| {
                *readers &= !target;
                *readers != 0
            });
        }
        for path in unwalked(&self.root, self.data_dir.as_deref(), paths) {
            if path.is_absolute()
                && path != self.surface_path
                && (path.is_symlink()
                    || self
                        .seen
                        .files
                        .binary_search_by(|(k, _)| k.as_os_str().cmp(path.as_os_str()))
                        .is_err())
            {
                *self.readers.entry(path).or_default() |= target;
            }
        }
        // A retired edge cannot race the build that removed it.
        let imports = &mut self.seen.imports;
        imports.retain(|(p, _)| self.readers.contains_key(p));
        if self.app_dirs.is_none() || imports.len() == self.readers.len() {
            return;
        }
        // A new input has no pre-build stamp. Sample it before checking for changes
        // so the next poll can still detect a save during the check.
        let known = imports.len();
        for path in self.readers.keys() {
            if imports[..known]
                .binary_search_by(|(p, _)| p.cmp(path))
                .is_err()
            {
                let stamp = probe(path);
                if unchanged(path, &self.root, started - TIME_STEP) {
                    imports.push((path.clone(), stamp));
                }
            }
        }
        if imports.len() == known {
            return;
        }
        if directory_ids(&self.root) != self.app_dirs {
            imports.truncate(known);
            self.app_dirs = None;
        } else if known > 0 {
            imports.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
        }
    }

    /// Returns false when the selected variant has lost its declaration.
    pub fn rebuild(&mut self, manual: bool, build: impl FnMut(&mut Self)) -> bool {
        self.rebuild_variant(manual, contract::variant, build)
    }

    pub(super) fn rebuild_variant(
        &mut self,
        mut manual: bool,
        variant: impl Fn() -> Option<String>,
        mut build: impl FnMut(&mut Self),
    ) -> bool {
        loop {
            self.capture();
            if !manual
                && !self.skipped
                && self.scratch == self.seen
                && self
                    .ts_imports
                    .as_ref()
                    .is_none_or(|inputs| inputs.iter().all(|(path, stamp)| probe(path) == *stamp))
                && self
                    .data
                    .as_ref()
                    .is_none_or(|data| data.read() == data.seen)
                && self.confirm_unchanged()
            {
                return true;
            }
            // Check the old dependencies after discovery, before replacing their stamps.
            let scripts = self.ts_imports.is_some().then(|| self.typescript_inputs());
            let found = self.data.as_mut().map(|data| data.find(&self.root));
            let mut changed = (!manual).then(|| self.differing(found.as_ref()));
            self.ts_imports = scripts;
            if let (Some(data), Some(found)) = (&mut self.data, found) {
                data.seen = found;
            }
            if self.app_dirs.is_none() {
                self.app_dirs = directory_ids(&self.root);
            }
            std::mem::swap(&mut self.seen, &mut self.scratch);
            self.refresh_contents(changed.as_mut());
            if !std::mem::take(&mut self.skipped) {
                self.held = None;
                if changed.as_ref().is_some_and(BTreeSet::is_empty) {
                    return true;
                }
            } else if let (Some(changed), Some(skipped)) = (&mut changed, self.changed.take()) {
                changed.extend(skipped);
            }
            self.changed = changed;
            manual = false;
            // Do not replace a running variant or its published page while its declaration is missing.
            if let Some(why) = variant().and_then(|name| undeclared_variant(&self.root, &name)) {
                eprintln!("exact dev: {why}");
                return false;
            }
            build(self);
        }
    }
}

/// A build reports any other mistake in `app.json`.
fn undeclared_variant(root: &Path, name: &str) -> Option<String> {
    let json = match fs::read(root.join("app.json")) {
        Ok(raw) => serde_json::from_slice(&raw).ok()?,
        Err(_) => serde_json::Value::Null,
    };
    selected(&json["variants"], name).err()
}

pub(super) fn stamp(_path: &Path, meta: fs::Metadata, _follow: bool) -> Stamp {
    #[cfg(unix)]
    let id = {
        use std::os::unix::fs::MetadataExt;
        (meta.dev(), meta.ino())
    };
    #[cfg(not(any(unix, windows)))]
    let id = (0, 0);
    // A directory listing on Windows has no file index. Keep size and time
    // when a sharing restriction prevents opening the file for attributes.
    #[cfg(windows)]
    let (meta, id) =
        exact_filesystem::metadata_with_identity(_path, _follow).unwrap_or((meta, (0, 0)));
    if meta.is_dir() {
        // Only existence and replacement matter. Sibling dependencies change mtime.
        (0, None, id)
    } else {
        (meta.len(), meta.modified().ok(), id)
    }
}

fn probe(path: &Path) -> Option<Stamp> {
    Some(stamp(path, fs::metadata(path).ok()?, true))
}

fn digest(path: &Path) -> Option<u64> {
    let mut hash = DefaultHasher::new();
    hash.write(&fs::read(path).ok()?);
    Some(hash.finish())
}

// Creating the build cache or writing a sibling changes a shared directory's time.
// Check its identity instead, since replacing it can install an older package tree.
fn directory_ids(root: &Path) -> Option<Vec<(u64, u64)>> {
    if !cfg!(unix) {
        return None;
    }
    root.ancestors()
        .map(|path| {
            let meta = fs::symlink_metadata(path).ok()?;
            meta.is_dir().then(|| stamp(path, meta, false).2)
        })
        .collect()
}

/// Check each file, directory and link beyond the shared app directories.
/// A missing entry also requires a stable parent, even in a shared directory.
fn unchanged(path: &Path, root: &Path, time: SystemTime) -> bool {
    let older = |meta: &fs::Metadata| changed(meta).is_some_and(|at| at < time);
    let names = |path: &Path| path.iter().rev().map(OsStr::to_owned).collect::<Vec<_>>();
    // `at` holds no link, so `..` leads to the folder above it. `rest` ends with the next name.
    let (mut at, mut rest, mut links) = (PathBuf::new(), names(path), 0);
    while let Some(name) = rest.pop() {
        if name == ".." {
            at.pop();
            continue;
        }
        at.push(name);
        if root.starts_with(&at) {
            continue;
        }
        match fs::symlink_metadata(&at) {
            Ok(meta) if !older(&meta) => return false,
            Ok(meta) if meta.is_symlink() => {
                let target = fs::read_link(&at);
                at.pop();
                links += 1;
                match target {
                    Ok(target) if links <= 40 => rest.extend(names(&target)),
                    _ => return false,
                }
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {
                at.pop();
                return fs::symlink_metadata(&at).is_ok_and(|meta| older(&meta));
            }
            Err(_) => return false,
        }
    }
    true
}

/// Unix change time covers renames and copies that preserve the write time.
pub(super) fn changed(_meta: &fs::Metadata) -> Option<SystemTime> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let since = Duration::new(
            _meta.ctime().try_into().ok()?,
            _meta.ctime_nsec().try_into().ok()?,
        );
        SystemTime::UNIX_EPOCH.checked_add(since)
    }
    #[cfg(not(unix))]
    None
}

/// The files that a change to the app's directory can touch.
pub(super) fn files(app: &Path) -> BTreeSet<PathBuf> {
    let mut entries = Vec::new();
    walk_app(app, &mut entries, None);
    entries.into_iter().map(|(path, _)| path).collect()
}

fn walk_app(root: &Path, entries: &mut Vec<(PathBuf, Stamp)>, data_dir: Option<&Path>) {
    walk(root, entries, data_dir);
    // The walk reports a link and does not follow it, but `modules/<slug>` can be one to a shared
    // module.
    for entry in fs::read_dir(root.join("modules"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let (path, name) = (entry.path(), entry.file_name());
        let linked = || linked::module(root, name.to_str()?, None).ok();
        if path.is_symlink() && linked().is_some_and(|dir| dir.is_dir()) {
            walk(&path, entries, data_dir);
        }
    }
    if let Some(output) = contract::costs_path() {
        drop_output(entries, &output);
    }
    // Every build writes to stderr. To watch a file that receives it would build without end.
    #[cfg(unix)]
    if let Some(own) = stderr_id() {
        entries.retain(|(_, (_, _, id))| *id != own);
    }
}

/// Remove the file that each build writes. The walk can reach it through a linked module.
fn drop_output(entries: &mut Vec<(PathBuf, Stamp)>, output: &Path) {
    entries.retain(|(path, _)| {
        path.file_name() != output.file_name() || contract::cost_path(path) != output
    });
}

#[cfg(unix)]
fn stderr_id() -> Option<(u64, u64)> {
    use std::os::{fd::AsFd, unix::fs::MetadataExt};
    let fd = io::stderr().as_fd().try_clone_to_owned().ok()?;
    let meta = fs::File::from(fd).metadata().ok()?;
    Some((meta.dev(), meta.ino()))
}

fn walk(dir: &Path, entries: &mut Vec<(PathBuf, Stamp)>, data_dir: Option<&Path>) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        let name = entry.file_name();
        if !name.to_str().is_some_and(listed) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let path = entry.path();
        if meta.is_dir() {
            if data_dir != Some(path.as_path()) {
                walk(&path, entries, data_dir);
            }
        } else if meta.is_file() || meta.is_symlink() {
            let s = stamp(&path, meta, false);
            entries.push((path, s));
        }
    }
}

#[cfg(test)]
mod publisher_tests;
#[cfg(test)]
mod superseded_tests;
#[cfg(test)]
mod tests;
