//! The extension of the granted file decides what Windows may launch (LLP 1069.012).
use crate::file_name::invalid_name;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use tempfile::TempDir;

type Request = (u64, String, String);

pub(crate) struct Worker {
    send: Option<mpsc::SyncSender<Request>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Worker {
    pub(crate) fn start(run: impl FnOnce(mpsc::Receiver<Request>) + Send + 'static) -> Self {
        let (send, receive) = mpsc::sync_channel(4);
        Self {
            send: Some(send),
            thread: Some(std::thread::spawn(move || run(receive))),
        }
    }

    pub(crate) fn offer(&self, request: Request) -> bool {
        self.send.as_ref().unwrap().try_send(request).is_ok()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.send.take();
        if self.thread.take().unwrap().join().is_err() {
            eprintln!("showFile: preview worker failed");
        }
    }
}

/// Only the worker owns the root. A pending launch cannot keep it past window close.
pub(crate) fn serve(
    receive: mpsc::Receiver<Request>,
    (folder, grants): (PathBuf, String),
    post: impl Fn(u64, PathBuf, TempDir) -> Result<(), Box<dyn std::error::Error>>,
) {
    let mut root = None;
    for (token, path, title) in receive {
        let mut prepare = || -> Result<(), Box<dyn std::error::Error>> {
            if root.is_none() {
                root = Some(tempfile::tempdir()?);
            }
            let directory = tempfile::tempdir_in(root.as_ref().unwrap().path())?;
            let path = copy(&folder, &grants, &path, &title, directory.path())?;
            post(token, path, directory)
        };
        if let Err(e) = prepare() {
            eprintln!("showFile: {e}");
        }
    }
}

fn name(path: &str, title: &str) -> Result<String, String> {
    let leaf = path.rsplit('/').next().unwrap_or_default();
    let (_, ext) = leaf.rsplit_once('.').ok_or("missing file extension")?;
    if !matches!(
        ext.to_ascii_lowercase().as_str(),
        "pdf"
            | "txt"
            | "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "avif"
            | "bmp"
            | "mp3"
            | "wav"
            | "m4a"
            | "aac"
            | "flac"
            | "ogg"
            | "mp4"
            | "webm"
            | "mov"
            | "m4v"
    ) {
        return Err("choose a PDF, plain text, raster picture, audio or video file".into());
    }
    let mut candidate = if title.is_empty() {
        leaf.to_owned()
    } else {
        title.to_owned()
    };
    if !candidate
        .to_ascii_lowercase()
        .ends_with(&format!(".{}", ext.to_ascii_lowercase()))
    {
        candidate.push('.');
        candidate.push_str(ext);
    }
    // A file that shows only its extension has lost its name.
    let usable = |name: &str| !name.starts_with('.') && !invalid_name(name);
    if usable(&candidate) {
        Ok(candidate)
    } else if usable(leaf) {
        Ok(leaf.to_owned())
    } else {
        Err("choose a valid Windows file name".into())
    }
}

pub(crate) fn copy(
    folder: &Path,
    grants: &str,
    path: &str,
    title: &str,
    into: &Path,
) -> Result<std::path::PathBuf, String> {
    let target = into.join(name(path, title)?);
    snapshot((folder, grants), path, &target, LIMIT)?;
    Ok(target)
}

pub(crate) const LIMIT: u64 = 16 << 20;

/// Copy the content that a granted file has now, and return its length.
pub(crate) fn snapshot(
    (folder, grants): (&Path, &str),
    path: &str,
    target: &Path,
    limit: u64,
) -> Result<u64, String> {
    let file = exact_fs::open_granted_file(folder, grants, path).map_err(|e| e.to_string())?;
    let capture = || -> std::io::Result<u64> {
        let before = file.metadata()?;
        if before.len() > limit {
            return Err(std::io::Error::other("the files exceed 16 MiB"));
        }
        let mut out = std::fs::File::create_new(target)?;
        let bytes = std::io::copy(&mut (&file).take(limit + 1), &mut out)?;
        out.flush()?;
        let after = file.metadata()?;
        if bytes != before.len()
            || bytes != after.len()
            || before.modified()? != after.modified()?
        {
            return Err(std::io::Error::other("file changed during the copy"));
        }
        Ok(bytes)
    };
    capture().map_err(|e| e.to_string())
}

#[test]
fn the_viewer_gets_only_a_granted_passive_copy() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let saved = root.join("sent.pdf");
    std::fs::write(&saved, b"plan").unwrap();
    let show = |grant, title| copy(root, grant, "app:/data/sent.pdf", title, root);
    let grant = "fs.read app:/data";
    assert!(show("fs.read app:/data/other", "Plan").is_err());
    for bad in [
        "../plan",
        "C:plan",
        "NUL",
        "COM1",
        "plan/other",
        " .pdf",
        ".pdf",
        &"x".repeat(256),
    ] {
        assert_eq!(name("sent.pdf", bad).unwrap(), "sent.pdf");
    }
    assert!(name("NUL.pdf", "COM1").is_err());
    let shown = show(grant, "Plan.exe").unwrap();
    assert_eq!(shown.file_name().unwrap(), "Plan.exe.pdf");
    std::fs::write(&saved, b"new").unwrap();
    assert_eq!(std::fs::read(shown).unwrap(), b"plan");
    for bad in ["a.exe", "a.lnk", "a.html", "a.svg", "a.xml", "a.pdf.cmd"] {
        assert!(name(bad, "Plan.pdf").is_err());
    }
    assert_eq!(name("a.PDF", "").unwrap(), "a.PDF");
}

#[test]
fn closing_the_window_removes_launched_and_pending_copies() {
    let folder = tempfile::tempdir().unwrap();
    let saved = folder.path().join("sent.pdf");
    std::fs::write(&saved, b"plan").unwrap();
    let files = (folder.path().to_owned(), "fs.read app:/data".into());
    let (launch, viewer) = mpsc::channel();
    let window = Worker::start(move |requests| {
        serve(requests, files, |_, path, copy| {
            launch.send((path, copy))?;
            Ok(())
        })
    });
    let show = || {
        assert!(window.offer((1, "app:/data/sent.pdf".into(), "Plan".into())));
        viewer
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap()
    };
    let (shown, launched) = show();
    let _ = launched.keep();
    let (pending, _completion) = show();
    assert!(shown.exists() && pending.exists());
    let root = shown.parent().unwrap().parent().unwrap();
    drop(window);
    assert!(!root.exists() && !pending.exists());
    assert_eq!(std::fs::read(saved).unwrap(), b"plan");
}
