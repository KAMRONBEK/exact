//! Notices that an app on live time released a call. Its timers run with no record, so no
//! answer can carry the call to the session (LLP 1172.025).
use exact_session_host::HostWake;
use std::{
    fs,
    io::{self, ErrorKind},
    os::unix::net::UnixDatagram,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::JoinHandle,
    time::Duration,
};

/// Reads the notices that `AppCalls.swift` sends beside the listener's socket.
pub(super) struct Releases {
    path: PathBuf,
    ended: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
}

impl Releases {
    pub(super) fn watch(listener: &Path, notice: HostWake) -> io::Result<Self> {
        // As long as the listener's own path, which already fits a socket address.
        let path = listener.with_extension("wake");
        let socket = UnixDatagram::bind(&path)
            .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
        let ended = Arc::new(AtomicBool::new(false));
        let over = ended.clone();
        let mut watch = Self {
            path,
            ended,
            reader: None,
        };
        // A datagram normally reports the end. The timeout covers a path that was removed.
        socket.set_read_timeout(Some(Duration::from_secs(1)))?;
        let reader = std::thread::Builder::new().spawn(move || loop {
            let received = socket.recv(&mut [0]);
            if over.load(Ordering::Acquire) {
                break;
            }
            match received.map_err(|e| e.kind()) {
                Ok(_) => notice(),
                Err(ErrorKind::Interrupted | ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(_) => break,
            }
        })?;
        watch.reader = Some(reader);
        Ok(watch)
    }
}

impl Drop for Releases {
    fn drop(&mut self) {
        self.ended.store(true, Ordering::Release);
        let _ = UnixDatagram::unbound().and_then(|end| end.send_to(b"e", &self.path));
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
#[test]
fn each_notice_arrives_and_the_watch_ends_with_its_owner() {
    let listener = std::env::temp_dir().join(format!("ex3-releases-{}.sock", std::process::id()));
    for path_removed in [false, true] {
        let (tell, told) = std::sync::mpsc::channel();
        let watch = Releases::watch(&listener, Arc::new(move || tell.send(()).unwrap())).unwrap();
        let path = watch.path.clone();
        // A path in use is refused, and stays with the watch that holds it.
        let second = Releases::watch(&listener, Arc::new(|| {}));
        assert!(second.is_err_and(|e| e.to_string().contains("ex3-releases-")));
        let app = UnixDatagram::unbound().unwrap();
        for _ in 0..2 {
            app.send_to(b"r", &path).unwrap();
            told.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        if path_removed {
            fs::remove_file(&path).unwrap();
        }
        drop(watch);
        // The reader held the only sender, so its end closes the channel.
        assert!(told.recv().is_err());
        assert!(!path.exists());
    }
}
