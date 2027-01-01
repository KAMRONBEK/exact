//! One FSEvents stream for the app tree. A batch leaves at most one scan pending.

use super::Input;
use std::{
    ffi::{c_char, c_void, CStr, CString, OsStr},
    io::{self, Write},
    os::unix::{ffi::OsStrExt, fs::MetadataExt, net::UnixStream},
    path::{Path, PathBuf},
    ptr,
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) struct Events {
    stream: Handle,
    pending: UnixStream,
}

struct Wake {
    app: PathBuf,
    sender: UnixStream,
    data_dir: Option<PathBuf>,
    stderr: Option<(u64, u64)>,
    costs: Option<PathBuf>,
}

impl Events {
    pub(super) fn start(app: &Path, data_dir: Option<&Path>) -> Option<Self> {
        // Include saves made while the service is registering the stream.
        Self::since(app, data_dir, unsafe { FSEventsGetCurrentEventId() })
    }

    fn since(app: &Path, data_dir: Option<&Path>, since: u64) -> Option<Self> {
        let app = app.canonicalize().ok()?;
        let path = CString::new(app.as_os_str().as_bytes()).ok()?;
        let (sender, pending) = UnixStream::pair().ok()?;
        sender.set_nonblocking(true).ok()?;
        pending.set_nonblocking(true).ok()?;
        // The stream retains its paths and context. A callback already queued at
        // shutdown can finish after the receiver has gone away.
        unsafe {
            let string = CFStringCreateWithFileSystemRepresentation(ptr::null(), path.as_ptr());
            if string.is_null() {
                return None;
            }
            let paths = CFArrayCreate(ptr::null(), &string, 1, &kCFTypeArrayCallBacks);
            CFRelease(string);
            if paths.is_null() {
                return None;
            }
            let wake = Arc::new(Wake {
                data_dir: data_dir
                    .filter(|dir| *dir != app && dir.starts_with(&app))
                    .map(Path::to_owned),
                stderr: super::stderr_id(),
                costs: contract::costs_path(),
                app,
                sender,
            });
            let context = Context {
                version: 0,
                info: Arc::into_raw(wake).cast(),
                retain,
                release,
                description: ptr::null(),
            };
            const NO_DEFER: u32 = 2;
            const WATCH_ROOT: u32 = 4;
            const FILE_EVENTS: u32 = 16;

            let stream = FSEventStreamCreate(
                ptr::null(),
                changed,
                &context,
                paths,
                since,
                0.01,
                NO_DEFER | WATCH_ROOT | FILE_EVENTS,
            );
            release(context.info);
            CFRelease(paths);
            if stream.is_null() {
                return None;
            }
            FSEventStreamSetDispatchQueue(stream, dispatch_get_global_queue(0, 0));
            if FSEventStreamStart(stream) == 0 {
                FSEventStreamInvalidate(stream);
                FSEventStreamRelease(stream);
                return None;
            }
            Some(Self { stream, pending })
        }
    }

    pub(super) fn wait(&self, delay: Duration, interactive: bool) -> io::Result<Input> {
        poll_input(&self.pending, &io::stdin(), interactive, delay)
    }
}

fn poll_input(
    pending: &UnixStream,
    stdin: &impl std::os::fd::AsFd,
    interactive: bool,
    delay: Duration,
) -> io::Result<Input> {
    use rustix::event::{poll, PollFd, PollFlags};
    use rustix::io::{read, retry_on_intr, Errno};
    let mut fds = [
        PollFd::new(pending, PollFlags::IN),
        PollFd::new(stdin, PollFlags::IN),
    ];
    let count = if interactive { 2 } else { 1 };
    let start = Instant::now();
    let ready = retry_on_intr(|| {
        let left = delay.saturating_sub(start.elapsed());
        poll(&mut fds[..count], Some(&left.try_into().unwrap()))
    })?;
    if ready == 0 {
        return Ok(Input::Timeout);
    }
    let keys = fds[1].revents();
    if keys.contains(PollFlags::IN) {
        // Read only the key that poll saw. A buffered read can hide the next one.
        let mut byte = [0];
        return Ok(match retry_on_intr(|| read(stdin, &mut byte)) {
            Ok(1) => Input::Key(byte[0]),
            _ => Input::Closed,
        });
    }
    if !keys.is_empty() {
        return Ok(Input::Closed);
    }
    // Saves during a build need only one more scan.
    let mut buffer = [0; 4096];
    loop {
        match retry_on_intr(|| read(pending, &mut buffer)) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(_) => {}
            Err(Errno::AGAIN) => return Ok(Input::Saved),
            Err(error) => return Err(error.into()),
        }
    }
}

impl Drop for Events {
    fn drop(&mut self) {
        unsafe {
            FSEventStreamStop(self.stream);
            FSEventStreamInvalidate(self.stream);
            FSEventStreamRelease(self.stream);
        }
    }
}

unsafe extern "C" fn retain(info: Handle) -> Handle {
    unsafe { Arc::increment_strong_count(info.cast::<Wake>()) };
    info
}

unsafe extern "C" fn release(info: Handle) {
    unsafe { Arc::decrement_strong_count(info.cast::<Wake>()) };
}

unsafe extern "C" fn changed(
    _: Handle,
    info: Handle,
    count: usize,
    paths: *const *const c_char,
    flags: *const u32,
    _: *const u64,
) {
    let wake = unsafe { &*info.cast::<Wake>() };
    // Without UseCFTypes each path is a C string valid for this callback.
    for i in 0..count {
        let path = unsafe { CStr::from_ptr(*paths.add(i)) };
        let path = Path::new(OsStr::from_bytes(path.to_bytes()));
        let flags = unsafe { *flags.add(i) };
        const MUST_SCAN_SUBDIRS: u32 = 1;
        const ITEM_IS_DIR: u32 = 0x20000;
        if flags & MUST_SCAN_SUBDIRS != 0 || wake.saved(path, flags & ITEM_IS_DIR != 0) {
            let _ = (&wake.sender).write(&[1]);
            break;
        }
    }
}

impl Wake {
    fn saved(&self, path: &Path, directory: bool) -> bool {
        let Ok(relative) = path.strip_prefix(&self.app) else {
            return false;
        };
        if self
            .data_dir
            .as_ref()
            .is_some_and(|dir| path.starts_with(dir))
            || self.costs.as_ref().is_some_and(|output| {
                output.file_name() == path.file_name() && contract::cost_path(output) == path
            })
            || relative.as_os_str().as_bytes().ends_with(b"~")
            || !relative
                .iter()
                .all(|name| name.to_str().is_some_and(super::listed))
        {
            return false;
        }
        // Editors can move the old file away before writing the new one.
        // A directory rename can report only the old path. Scan the tree for its new name.
        match path.symlink_metadata() {
            Ok(meta) => Some((meta.dev(), meta.ino())) != self.stderr,
            Err(e) => (directory || path == self.app) && e.kind() == io::ErrorKind::NotFound,
        }
    }
}

type Handle = *const c_void;
type Callback =
    unsafe extern "C" fn(Handle, Handle, usize, *const *const c_char, *const u32, *const u64);

#[repr(C)]
struct Context {
    version: isize,
    info: Handle,
    retain: unsafe extern "C" fn(Handle) -> Handle,
    release: unsafe extern "C" fn(Handle),
    description: Handle,
}

#[link(name = "CoreFoundation", kind = "framework")]
#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    static kCFTypeArrayCallBacks: u8;
    fn CFStringCreateWithFileSystemRepresentation(allocator: Handle, path: *const c_char)
        -> Handle;
    fn CFArrayCreate(
        allocator: Handle,
        values: *const Handle,
        count: isize,
        callbacks: *const u8,
    ) -> Handle;
    fn CFRelease(value: Handle);
    fn dispatch_get_global_queue(priority: isize, flags: usize) -> Handle;
    fn FSEventsGetCurrentEventId() -> u64;
    fn FSEventStreamCreate(
        allocator: Handle,
        callback: Callback,
        context: *const Context,
        paths: Handle,
        since: u64,
        latency: f64,
        flags: u32,
    ) -> Handle;
    fn FSEventStreamSetDispatchQueue(stream: Handle, queue: Handle);
    fn FSEventStreamStart(stream: Handle) -> u8;
    fn FSEventStreamStop(stream: Handle);
    fn FSEventStreamInvalidate(stream: Handle);
    fn FSEventStreamRelease(stream: Handle);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn dev_watch_wakes_for_missing_events_during_registration() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        let observer = Events::start(app, None).unwrap();
        let since = unsafe { FSEventsGetCurrentEventId() };
        fs::write(app.join("item.ts"), "new").unwrap();
        let saved = |events: &Events| {
            assert_eq!(
                events.wait(Duration::from_secs(10), false).unwrap(),
                Input::Saved
            );
        };
        saved(&observer);
        saved(&Events::since(app, None, since).unwrap());
    }

    #[test]
    fn dev_watch_wakes_for_missing_directories_and_the_root() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        fs::create_dir(&app).unwrap();
        let events = Events::start(&app, None).unwrap();
        fs::rename(&app, dir.path().join("away")).unwrap();
        let wake = Wake {
            app: app.clone(),
            sender: UnixStream::pair().unwrap().0,
            data_dir: None,
            stderr: None,
            costs: None,
        };
        assert!(wake.saved(&app, false));
        assert!(wake.saved(&app.join("src"), true));
        assert!(!wake.saved(&app.join("file.ts"), false));
        assert_eq!(
            events.wait(Duration::from_secs(10), false).unwrap(),
            Input::Saved
        );
    }

    #[test]
    fn dev_watch_waits_for_keys_and_saves_together() {
        let (mut saves, pending) = UnixStream::pair().unwrap();
        pending.set_nonblocking(true).unwrap();
        let (mut keys, terminal) = UnixStream::pair().unwrap();
        let next = || poll_input(&pending, &terminal, true, Duration::ZERO).unwrap();
        assert_eq!(next(), Input::Timeout);
        keys.write_all(b"?r").unwrap();
        saves.write_all(&[1]).unwrap();
        assert_eq!(next(), Input::Key(b'?'));
        assert_eq!(next(), Input::Key(b'r'));
        assert_eq!(next(), Input::Saved);
        assert_eq!(next(), Input::Timeout);
        drop(keys);
        assert_eq!(next(), Input::Closed);
    }

    #[test]
    fn dev_watch_coalesces_saves_during_a_build() {
        let (mut saves, pending) = UnixStream::pair().unwrap();
        pending.set_nonblocking(true).unwrap();
        saves.set_nonblocking(true).unwrap();
        saves.write_all(&[1; 4097]).unwrap();
        let next = || poll_input(&pending, &io::stdin(), false, Duration::ZERO).unwrap();
        assert_eq!(next(), Input::Saved);
        assert_eq!(next(), Input::Timeout);
    }

    #[test]
    fn dev_watch_ignores_data_costs_and_redirected_errors() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().canonicalize().unwrap();
        let data = app.join("data");
        fs::create_dir(&data).unwrap();
        let db = data.join("words.sqlite-wal");
        let log = app.join("output");
        let costs = app.join("costs.jsonl");
        let staged = app.join(".pending");
        fs::write(&staged, "new").unwrap();
        fs::rename(&staged, &costs).unwrap();
        fs::create_dir(app.join("src")).unwrap();
        let source = app.join("src/costs.jsonl");
        for path in [&db, &log, &source] {
            fs::write(path, "new").unwrap();
        }
        let meta = log.metadata().unwrap();
        let wake = Wake {
            app: app.to_owned(),
            data_dir: Some(data),
            stderr: Some((meta.dev(), meta.ino())),
            costs: Some(costs.clone()),
            sender: UnixStream::pair().unwrap().0,
        };
        assert!(wake.saved(&source, false));
        assert!(!wake.saved(&db, false));
        assert!(!wake.saved(&log, false));
        assert!(!wake.saved(&costs, false));
    }
}
