//! Native Darwin `kqueue` (`EVFILT_VNODE`) file watcher for watchOS (LLP 1279 step 5d, P12).

use crate::{lock, FileChange, FileChangeKind, FileError};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::CString,
    os::{fd::RawFd, unix::ffi::OsStrExt},
    path::{Path, PathBuf},
    ptr,
    sync::{Arc, Mutex},
    thread::JoinHandle,
};

const WAKE_IDENT: usize = 0;

struct WatchedFd {
    watch_id: u64,
    path: PathBuf,
    recursive: bool,
    is_root: bool,
}

#[derive(Default)]
struct Shared {
    closed: bool,
    by_fd: BTreeMap<RawFd, WatchedFd>,
    by_watch: BTreeMap<u64, Vec<RawFd>>,
    paths_by_watch: BTreeMap<u64, BTreeSet<PathBuf>>,
}

pub(crate) struct WatchosKqueueHub {
    kq: RawFd,
    shared: Arc<Mutex<Shared>>,
    thread: Option<JoinHandle<()>>,
    sink: Arc<dyn Fn(FileChange) + Send + Sync>,
}

fn kevent_one(kq: RawFd, ident: usize, filter: i16, flags: u16, fflags: u32) {
    let ev = libc::kevent {
        ident,
        filter,
        flags,
        fflags,
        data: 0,
        udata: ptr::null_mut(),
    };
    unsafe { libc::kevent(kq, &ev, 1, ptr::null_mut(), 0, ptr::null()) };
}

fn kerr(code: &'static str, msg: impl Into<String>) -> FileError {
    FileError::new(code, msg)
}

fn open_evtonly(path: &Path) -> Result<RawFd, FileError> {
    let cpath = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| kerr("E_INVALID", "watch path contains NUL"))?;
    let fd = unsafe { libc::open(cpath.as_ptr(), libc::O_EVTONLY | libc::O_CLOEXEC) };
    if fd < 0 {
        return Err(kerr(
            "E_IO",
            format!(
                "watch {}: {}",
                path.display(),
                std::io::Error::last_os_error()
            ),
        ));
    }
    Ok(fd)
}

fn register_vnode(kq: RawFd, fd: RawFd) {
    let fflags = libc::NOTE_WRITE
        | libc::NOTE_DELETE
        | libc::NOTE_RENAME
        | libc::NOTE_EXTEND
        | libc::NOTE_ATTRIB
        | libc::NOTE_LINK
        | libc::NOTE_REVOKE;
    kevent_one(
        kq,
        fd as usize,
        libc::EVFILT_VNODE,
        libc::EV_ADD | libc::EV_ENABLE | libc::EV_CLEAR,
        fflags,
    );
}

impl WatchosKqueueHub {
    pub(crate) fn new(sink: Arc<dyn Fn(FileChange) + Send + Sync>) -> Self {
        Self {
            kq: -1,
            shared: Arc::default(),
            thread: None,
            sink,
        }
    }

    fn ensure_started(&mut self) -> Result<RawFd, FileError> {
        self.ensure_started_with(|work| {
            std::thread::Builder::new()
                .name("exact-watchos-files".into())
                .spawn(work)
        })
    }

    fn ensure_started_with(
        &mut self,
        spawn: impl FnOnce(Box<dyn FnOnce() + Send + 'static>) -> std::io::Result<JoinHandle<()>>,
    ) -> Result<RawFd, FileError> {
        if self.kq >= 0 {
            return Ok(self.kq);
        }
        let kq = unsafe { libc::kqueue() };
        if kq < 0 {
            return Err(kerr(
                "E_IO",
                format!("kqueue failed: {}", std::io::Error::last_os_error()),
            ));
        }
        let flags = unsafe { libc::fcntl(kq, libc::F_GETFD) };
        if flags >= 0 {
            unsafe { libc::fcntl(kq, libc::F_SETFD, flags | libc::FD_CLOEXEC) };
        }
        kevent_one(
            kq,
            WAKE_IDENT,
            libc::EVFILT_USER,
            libc::EV_ADD | libc::EV_CLEAR,
            0,
        );
        lock(&self.shared).closed = false;
        let (shared, sink) = (self.shared.clone(), self.sink.clone());
        match spawn(Box::new(move || run_loop(kq, shared, sink))) {
            Ok(handle) => {
                self.kq = kq;
                self.thread = Some(handle);
                Ok(kq)
            }
            Err(e) => {
                unsafe { libc::close(kq) };
                Err(kerr("E_IO", format!("spawn watchos file watcher: {e}")))
            }
        }
    }

    pub(crate) fn watch(
        &mut self,
        watch_id: u64,
        path: &Path,
        recursive: bool,
    ) -> Result<(), FileError> {
        let kq = self.ensure_started()?;
        let mut paths = vec![path.to_path_buf()];
        if recursive && path.is_dir() {
            collect_subdirs(path, &mut paths);
        }
        let mut fds = Vec::with_capacity(paths.len());
        for (idx, p) in paths.iter().enumerate() {
            match open_evtonly(p) {
                Ok(fd) => fds.push((fd, p.clone(), idx == 0)),
                Err(err) => {
                    for (open_fd, _, _) in fds {
                        unsafe { libc::close(open_fd) };
                    }
                    return Err(err);
                }
            }
        }
        {
            let mut g = lock(&self.shared);
            let (mut id_fds, mut id_paths) = (Vec::with_capacity(fds.len()), BTreeSet::new());
            for (fd, p, is_root) in &fds {
                g.by_fd.insert(
                    *fd,
                    WatchedFd {
                        watch_id,
                        path: p.clone(),
                        recursive,
                        is_root: *is_root,
                    },
                );
                id_fds.push(*fd);
                id_paths.insert(p.clone());
            }
            g.by_watch.insert(watch_id, id_fds);
            g.paths_by_watch.insert(watch_id, id_paths);
        }
        for (fd, _, _) in &fds {
            register_vnode(kq, *fd);
        }
        Ok(())
    }

    #[cfg_attr(not(target_os = "watchos"), allow(dead_code))]
    pub(crate) fn unwatch(&mut self, watch_id: u64) {
        let (fds, empty) = {
            let mut g = lock(&self.shared);
            g.paths_by_watch.remove(&watch_id);
            let fds = g.by_watch.remove(&watch_id).unwrap_or_default();
            for fd in &fds {
                g.by_fd.remove(fd);
            }
            (fds, g.by_watch.is_empty())
        };
        for fd in fds {
            unsafe { libc::close(fd) };
        }
        if empty {
            self.stop_thread();
        }
    }

    pub(crate) fn unwatch_all(&mut self) {
        let fds: Vec<RawFd> = {
            let mut g = lock(&self.shared);
            g.by_watch.clear();
            g.paths_by_watch.clear();
            std::mem::take(&mut g.by_fd).into_keys().collect()
        };
        for fd in fds {
            unsafe { libc::close(fd) };
        }
        self.stop_thread();
    }

    fn stop_thread(&mut self) {
        if self.kq < 0 {
            return;
        }
        lock(&self.shared).closed = true;
        kevent_one(
            self.kq,
            WAKE_IDENT,
            libc::EVFILT_USER,
            0,
            libc::NOTE_TRIGGER,
        );
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
        unsafe { libc::close(self.kq) };
        self.kq = -1;
    }
}

impl Drop for WatchosKqueueHub {
    fn drop(&mut self) {
        self.unwatch_all();
    }
}

fn collect_subdirs(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(root) else {
        return;
    };
    for p in rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
        out.push(p.clone());
        collect_subdirs(&p, out);
    }
}

fn watch_new_subdirs(
    kq: RawFd,
    shared: &Arc<Mutex<Shared>>,
    watch_id: u64,
    dir: &Path,
    batch: &mut Vec<FileChange>,
) {
    let mut found = Vec::new();
    collect_subdirs(dir, &mut found);
    let missing: Vec<PathBuf> = {
        let g = lock(shared);
        let Some(known) = (!g.closed)
            .then(|| g.paths_by_watch.get(&watch_id))
            .flatten()
        else {
            return;
        };
        found.into_iter().filter(|p| !known.contains(p)).collect()
    };
    for sub in missing {
        let Ok(fd) = open_evtonly(&sub) else { continue };
        let inserted = {
            let mut g = lock(shared);
            !g.closed
                && g.by_watch.contains_key(&watch_id)
                && g.paths_by_watch
                    .entry(watch_id)
                    .or_default()
                    .insert(sub.clone())
                && {
                    g.by_fd.insert(
                        fd,
                        WatchedFd {
                            watch_id,
                            path: sub.clone(),
                            recursive: true,
                            is_root: false,
                        },
                    );
                    g.by_watch.entry(watch_id).or_default().push(fd);
                    true
                }
        };
        if inserted {
            register_vnode(kq, fd);
            batch.push(FileChange {
                watch_id,
                kind: FileChangeKind::Created,
                path: sub,
            });
        } else {
            unsafe { libc::close(fd) };
        }
    }
}

fn run_loop(kq: RawFd, shared: Arc<Mutex<Shared>>, sink: Arc<dyn Fn(FileChange) + Send + Sync>) {
    let mut events = [libc::kevent {
        ident: 0,
        filter: 0,
        flags: 0,
        fflags: 0,
        data: 0,
        udata: ptr::null_mut(),
    }; 16];
    while !lock(&shared).closed {
        let n = unsafe {
            libc::kevent(
                kq,
                ptr::null(),
                0,
                events.as_mut_ptr(),
                events.len() as i32,
                ptr::null(),
            )
        };
        if n < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        if lock(&shared).closed {
            break;
        }
        let (mut batch, mut rescans, mut closed_fds) = (Vec::new(), Vec::new(), Vec::new());
        {
            let mut g = lock(&shared);
            for ev in &events[..n as usize] {
                if ev.filter != libc::EVFILT_VNODE {
                    continue;
                }
                let fd = ev.ident as RawFd;
                let Some((watch_id, path, recursive, is_root)) = g
                    .by_fd
                    .get(&fd)
                    .map(|i| (i.watch_id, i.path.clone(), i.recursive, i.is_root))
                else {
                    continue;
                };
                let kind = if ev.fflags & libc::NOTE_DELETE != 0 {
                    FileChangeKind::Removed
                } else if ev.fflags & libc::NOTE_RENAME != 0 {
                    FileChangeKind::Renamed
                } else {
                    FileChangeKind::Modified
                };
                if recursive
                    && (ev.fflags & (libc::NOTE_WRITE | libc::NOTE_EXTEND | libc::NOTE_LINK) != 0)
                {
                    rescans.push((watch_id, path.clone()));
                }
                if !is_root && (ev.fflags & libc::NOTE_DELETE != 0) {
                    g.by_fd.remove(&fd);
                    if let Some(list) = g.by_watch.get_mut(&watch_id) {
                        list.retain(|&f| f != fd);
                    }
                    if let Some(set) = g.paths_by_watch.get_mut(&watch_id) {
                        set.remove(&path);
                    }
                    closed_fds.push(fd);
                }
                batch.push(FileChange {
                    watch_id,
                    kind,
                    path,
                });
            }
        }
        for fd in closed_fds {
            unsafe { libc::close(fd) };
        }
        for (watch_id, dir) in rescans {
            watch_new_subdirs(kq, &shared, watch_id, &dir, &mut batch);
        }
        for change in batch {
            sink(change);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    #[test]
    fn b20_new_subdir_under_recursive_watch_is_watched() {
        let (dir, (tx, rx)) = (tempfile::tempdir().unwrap(), mpsc::channel());
        let mut hub = WatchosKqueueHub::new(Arc::new(move |ev| {
            let _ = tx.send(ev);
        }));
        hub.watch(1, dir.path(), true).unwrap();
        let sub = dir.path().join("newly_created_dir");
        std::fs::create_dir(&sub).unwrap();
        std::thread::sleep(Duration::from_millis(80));
        while rx.try_recv().is_ok() {}
        std::fs::write(sub.join("deep.txt"), b"hello").unwrap();
        let (dl, mut saw) = (Instant::now() + Duration::from_millis(500), false);
        while Instant::now() < dl {
            if let Ok(ev) = rx.recv_timeout(Duration::from_millis(50)) {
                if ev.path == sub || ev.path.starts_with(&sub) {
                    saw = true;
                    break;
                }
            }
        }
        hub.unwatch_all();
        assert!(saw, "new subdir under recursive watch must be watched");
    }

    #[test]
    fn b20_failed_thread_spawn_closes_kqueue_fd() {
        let mut hub = WatchosKqueueHub::new(Arc::new(|_| {}));
        let lowest_free = || {
            let fd = unsafe { libc::dup(0) };
            assert!(fd >= 0);
            unsafe { libc::close(fd) };
            fd
        };
        let before = lowest_free();
        // The other tests of this process hold a few descriptors at the same time.
        const STARTS: RawFd = 64;
        for _ in 0..STARTS {
            assert_eq!(
                hub.ensure_started_with(|_| Err(std::io::Error::other("injected")))
                    .unwrap_err()
                    .code,
                "E_IO"
            );
            assert_eq!(hub.kq, -1);
        }
        assert!(
            lowest_free() < before + STARTS / 2,
            "kqueue fd leaked on spawn failure"
        );
    }
}
