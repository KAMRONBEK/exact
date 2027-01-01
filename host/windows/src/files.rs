//! One file dialog at a time. Only the engine thread commits a selection (LLP 1069.002).
#[cfg(feature = "drops")]
use super::drops::{Import, Opened};
use super::{tree::Id, Host, Sources};
use display::{
    folder::{self, Refused, MAX_FILES},
    host::choosing::{FileInput, Picker, TOO_MANY_FILES},
};
use std::{
    fs::File,
    io::{self, Read, Seek},
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
};

pub(crate) mod filter;

pub(crate) const MAX_BYTES: u64 = 512 << 20;

/// The most files of one selection or one drop.
pub(crate) const MAX_BATCH: usize = 64;

#[derive(Default)]
pub struct Files {
    pending: Slot,
    copies: Vec<Arc<File>>,
    count: usize,
    bytes: u64,
    /// Files of a drop are being copied. They share the limits of the window.
    #[cfg(feature = "drops")]
    dropped: std::sync::Weak<Import>,
}

type Slot = Arc<Mutex<Option<Pending>>>;

struct Pending {
    id: Id,
    authored_id: Option<String>,
    picker: Picker,
    answer: Option<Answer>,
}

struct Answer {
    press: Option<u64>,
    result: Result<Option<Batch>, Refused>,
}

#[derive(Debug)]
pub struct Busy;

pub struct Dialog {
    title: String,
    input: FileInput,
    remaining: (usize, u64),
    pending: Option<Slot>,
}

// A rejected post or a window that lost focus drops the dialog without showing it.
impl Drop for Dialog {
    fn drop(&mut self) {
        if let Some(pending) = self.pending.take() {
            *pending.lock().unwrap() = None;
        }
    }
}

pub(crate) struct Batch {
    copy: Arc<File>,
    entries: Vec<(String, Range<u64>)>,
    bytes: u64,
    pub wire: String,
    title: String,
}

impl Files {
    pub fn take<C: Sources>(&mut self, host: &mut Host<C>) -> Option<Result<Dialog, Busy>> {
        let (node, picker, input) = host.take_file()?;
        let id = Id::of(host, node)?;
        let mut pending = self.pending.lock().unwrap();
        if pending.is_some() || self.imports_drop() {
            return Some(Err(Busy));
        }
        *pending = Some(Pending {
            id,
            authored_id: host.companion().node(node).and_then(|m| m.id.clone()),
            picker,
            answer: None,
        });
        drop(pending);
        let title = host
            .snapshot()
            .name(node)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if input.folder {
                    "Choose folder"
                } else {
                    "Choose file"
                }
                .into()
            });
        let batch = if input.folder { MAX_FILES } else { MAX_BATCH };
        Some(Ok(Dialog {
            title,
            input,
            remaining: ((MAX_FILES - self.count).min(batch), MAX_BYTES - self.bytes),
            pending: Some(self.pending.clone()),
        }))
    }

    /// Returns a failed import that had no listener, for the window to report.
    pub fn finish<C: Sources>(&mut self, host: &mut Host<C>) -> Result<Option<Refused>, String> {
        self.finish_with_press(host, |_| true)
    }

    pub(crate) fn finish_with_press<C: Sources>(
        &mut self,
        host: &mut Host<C>,
        activate: impl FnOnce(u64) -> bool,
    ) -> Result<Option<Refused>, String> {
        let mut pending = self.pending.lock().unwrap();
        let Some(answer) = pending.as_mut().and_then(|job| job.answer.take()) else {
            return Ok(None);
        };
        let Pending {
            id,
            authored_id,
            picker,
            ..
        } = pending.take().unwrap();
        drop(pending);
        let node = id.node;
        let live = |host: &Host<C>| {
            Id::of(host, node) == Some(id)
                && host.companion().node(node).and_then(|m| m.id.as_ref()) == authored_id.as_ref()
                && host.file_picker(node).as_ref() == Some(&picker)
        };
        if !live(host) {
            return Ok(None);
        }
        let press = answer.press.is_some_and(activate);
        match answer.result {
            Err(why) => {
                let reason = match why {
                    Refused::TooMany => TOO_MANY_FILES,
                    Refused::Unreadable => "",
                };
                return Ok((!host.pick_files_from(node, Some(reason), press)?).then_some(why));
            }
            Ok(None) => {
                host.pick_files(node, None)?;
            }
            Ok(Some(batch)) => {
                // A change handler can send the bytes in this very turn.
                batch.register(host);
                if host.pick_files_from(node, Some(&batch.wire), press)? {
                    if live(host) {
                        host.show_draft(node, &batch.title);
                    }
                    self.keep(batch);
                }
            }
        }
        Ok(None)
    }

    fn imports_drop(&self) -> bool {
        #[cfg(feature = "drops")]
        return self.dropped.strong_count() > 0;
        #[cfg(not(feature = "drops"))]
        false
    }

    /// The bytes that the app holds of this window's files.
    #[cfg(feature = "drops")]
    pub(crate) fn held(&self) -> u64 {
        self.bytes
    }

    /// Hold the copies that the app has, until the window closes.
    pub(crate) fn keep(&mut self, batch: Batch) {
        self.count += batch.entries.len();
        self.bytes += batch.bytes;
        if !batch.entries.is_empty() {
            self.copies.push(batch.copy);
        }
    }

    /// Copy the files of a drop on a worker. `wake` runs when [`Import::take`] has the answer.
    #[cfg(feature = "drops")]
    pub(crate) fn import(
        &mut self,
        files: Opened,
        wake: impl FnOnce() + Send + 'static,
    ) -> Result<Arc<Import>, String> {
        if self.imports_drop() || self.pending.lock().unwrap().is_some() {
            return Err("Wait for the current import to finish.".into());
        }
        let import = Arc::new(Import::default());
        let window = Arc::downgrade(&import);
        let room = (MAX_FILES - self.count, MAX_BYTES - self.bytes);
        let work = move || {
            let files = files
                .recv()
                .unwrap_or_else(|_| Err("The drag ended.".into()));
            let copied = files.and_then(|files| {
                copy(files, Ok, false, room, &window).map_err(|why| why.to_string())
            });
            if let Some(import) = window.upgrade() {
                import.answer(copied);
            }
            wake();
        };
        let started = std::thread::Builder::new().spawn(work);
        started.map_err(|why| why.to_string())?;
        self.dropped = Arc::downgrade(&import);
        Ok(import)
    }
}

impl Batch {
    pub(crate) fn register<C: Sources>(&self, _host: &Host<C>) {
        #[cfg(any(feature = "script-http", feature = "provider-images"))]
        for (path, span) in &self.entries {
            _host.register_file(path, &self.copy, span.clone());
        }
    }
}

impl Dialog {
    /// Present on the window thread. Walk and copy on a worker, including for a network drive.
    /// `choose` gets no filters for a folder.
    pub fn show(
        self,
        choose: impl FnOnce(&str, &[(&str, &str)], bool) -> io::Result<Vec<PathBuf>>,
        wake: impl FnOnce() + Send + Clone + 'static,
    ) {
        // A host without focus changes has a single interval.
        self.show_with_press(choose, || Some(0), wake);
    }

    pub(crate) fn show_with_press(
        mut self,
        choose: impl FnOnce(&str, &[(&str, &str)], bool) -> io::Result<Vec<PathBuf>>,
        capture: impl FnOnce() -> Option<u64>,
        wake: impl FnOnce() + Send + Clone + 'static,
    ) {
        let accept = std::mem::take(&mut self.input.accept);
        let (multiple, folder) = (self.input.multiple, self.input.folder);
        let selected = if folder {
            choose(&self.title, &[], false)
        } else {
            let pattern = filter::pattern(&accept);
            let filters = [("Matching files", pattern.as_str()), ("All files", "*.*")];
            let start = usize::from(pattern.is_empty());
            choose(&self.title, &filters[start..], multiple)
        };
        // Only a selection starts a press. Keep it with the result even if the copy fails.
        let press = match &selected {
            Ok(paths) if !paths.is_empty() => capture(),
            _ => None,
        };
        // The window drops its slot when it closes.
        let window = Arc::downgrade(&self.pending.take().unwrap());
        let slot = window.clone();
        let done = move |result| {
            if let Some(slot) = slot.upgrade() {
                slot.lock().unwrap().as_mut().unwrap().answer = Some(Answer { press, result });
            }
            wake();
        };
        let (count, bytes) = self.remaining;
        let fits = |chosen: usize| match folder {
            // What it holds counts, and only the walk knows that.
            true => chosen == 1,
            false => chosen <= count && (multiple || chosen == 1),
        };
        match selected {
            Ok(paths) if paths.is_empty() => done(Ok(None)),
            Ok(paths) if fits(paths.len()) => {
                let deliver = done.clone();
                let work = move || {
                    let batch = if folder {
                        copy_folder(&paths[0], &accept, count, bytes, &window)
                    } else {
                        named(paths)
                            .and_then(|files| copy(files, open, false, (count, bytes), &window))
                            .map_err(|_| Refused::Unreadable)
                    };
                    deliver(batch.map(Some));
                };
                if std::thread::Builder::new().spawn(work).is_err() {
                    done(Err(Refused::Unreadable));
                }
            }
            _ => done(Err(Refused::Unreadable)),
        }
    }
}

fn named(paths: Vec<PathBuf>) -> io::Result<Vec<(PathBuf, String)>> {
    let named = paths.into_iter().map(|path| {
        let name = path.file_name().and_then(|s| s.to_str());
        let name = name.ok_or(io::ErrorKind::InvalidInput)?.to_owned();
        Ok((path, name))
    });
    named.collect()
}

fn copy_folder(
    root: &Path,
    accept: &str,
    count: usize,
    bytes: u64,
    window: &Weak<Mutex<Option<Pending>>>,
) -> Result<Batch, Refused> {
    let files = folder::files(root, filter::matcher(accept), || window.strong_count() == 0)?;
    let mut batch =
        copy(files, open, true, (count, bytes), window).map_err(|_| Refused::Unreadable)?;
    if let Some(name) = root.file_name().and_then(|s| s.to_str()) {
        batch.title = name.into();
    }
    Ok(batch)
}

/// A file inside a folder that the person may not read, that another program has locked or that has
/// gone since the walk. A file whose download from the cloud fails is none of these.
fn left_out(error: &io::Error) -> bool {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    const ERROR_LOCK_VIOLATION: i32 = 33;
    matches!(
        error.kind(),
        io::ErrorKind::PermissionDenied | io::ErrorKind::NotFound
    ) || cfg!(windows)
        && matches!(
            error.raw_os_error(),
            Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
        )
}

fn open(path: PathBuf) -> io::Result<File> {
    super::open_selection(&path)
}

/// Append at most `room` bytes, or return `None`.
fn fill(from: impl Read, copy: &mut File, room: u64) -> io::Result<Option<u64>> {
    let size = io::copy(&mut from.take(room + 1), copy)?;
    Ok((size <= room).then_some(size))
}

/// Keep the bytes of a file that has no path, until [`copy`] has read them. The system deletes the
/// file when its handle closes.
#[cfg(feature = "drops")]
pub(crate) fn hold(from: impl Read, room: u64) -> io::Result<(File, u64)> {
    let mut file = tempfile::tempfile()?;
    let size = fill(from, &mut file, room)?.ok_or_else(|| too_large(room))?;
    file.rewind()?;
    Ok((file, size))
}

pub(crate) fn too_large(room: u64) -> io::Error {
    let why = format!(
        "It is larger than the {} MiB that this window can still hold of its {} MiB.",
        room >> 20,
        MAX_BYTES >> 20
    );
    io::Error::new(io::ErrorKind::FileTooLarge, why)
}

/// Append a file of at most `room` bytes.
fn append(file: File, copy: &mut File, room: u64) -> io::Result<u64> {
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        let why = "It is a folder or a link, and not a file.";
        return Err(io::Error::new(io::ErrorKind::InvalidInput, why));
    }
    if metadata.len() > room {
        return Err(too_large(room));
    }
    fill(file, copy, room)?.ok_or_else(|| too_large(room))
}

/// One unnamed file per selection. The page can name each slice only by its opaque path.
/// `room` is what the window can still hold, in files and in bytes.
/// `skips` leaves out each file that [`left_out`] names. Any other failure ends the import and names
/// its file.
fn copy<F, W>(
    files: Vec<(F, String)>,
    open: impl Fn(F) -> io::Result<File>,
    skips: bool,
    room: (usize, u64),
    window: &Weak<W>,
) -> io::Result<Batch> {
    let mut copy = tempfile::tempfile()?;
    let key = getrandom::u64().map_err(|_| io::ErrorKind::Other)?;
    let mut fields = Vec::new();
    let mut entries = Vec::new();
    let mut offset = 0;
    for (file, name) in files {
        if window.strong_count() == 0 {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let size = match open(file).and_then(|file| append(file, &mut copy, room.1 - offset)) {
            Err(why) if skips && left_out(&why) => {
                eprintln!("A file input leaves out `{name}`: {why}");
                // A lock can end the read after some bytes.
                copy.set_len(offset)?;
                copy.seek(io::SeekFrom::Start(offset))?;
                continue;
            }
            size => size.map_err(|why| io::Error::new(why.kind(), format!("“{name}”: {why}")))?,
        };
        if entries.len() == room.0 {
            let why = format!("A window holds {MAX_FILES} files at most.");
            return Err(io::Error::new(io::ErrorKind::QuotaExceeded, why));
        }
        let id = format!("app:/tmp/picked/{key:016x}/{}", entries.len());
        let mime = filter::mime(name.rsplit('/').next().unwrap());
        fields.extend([id.clone(), name, mime, size.to_string()]);
        entries.push((id, offset..offset + size));
        offset += size;
    }
    let title = if entries.len() == 1 {
        fields[1].clone()
    } else {
        format!("{} files selected", entries.len())
    };
    Ok(Batch {
        copy: Arc::new(copy),
        entries,
        bytes: offset,
        // A folder can hold nothing that the input takes. An empty list is a NUL alone.
        wire: if fields.is_empty() {
            "\0".into()
        } else {
            fields.join("\0")
        },
        title,
    })
}

#[test]
fn each_file_counts_towards_the_remaining_window_budget() {
    let slot = Slot::default();
    let window = Arc::downgrade(&slot);
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("part");
    std::fs::write(&file, b"abc").unwrap();
    let files = named(vec![file.clone(), file]).unwrap();
    assert!(copy(files.clone(), open, false, (2, 5), &window).is_err());
    let batch = copy(files.clone(), open, false, (2, 6), &window).unwrap();
    assert_eq!(batch.entries[1].1, 3..6);
    drop(slot);
    assert!(
        copy(files, open, false, (2, 6), &window).is_err(),
        "the window closed"
    );
}

#[test]
fn the_file_button_shows_its_selection_without_a_text_editor() {
    use crate::{Display, Input};
    let plan = contract::compile(
        "component App:\n  view:\n    input type=\"file\" aria-label=\"Open\" testId=\"pick\"\n",
    )
    .unwrap();
    let mut display = Display::with_calls(plan, (), (320, 200), 96, || {}).unwrap();
    display
        .dispatch(Input::Expose, |frame, _| Ok(frame))
        .unwrap();
    let node = display.host.find("pick").unwrap();
    display.host.press(node).unwrap();
    let mut files = Files::default();
    let dialog = files.take(&mut display.host).unwrap().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    files
        .finish_with_press(&mut display.host, |_| panic!("still waiting"))
        .unwrap();
    dialog.show_with_press(
        |_, _, _| {
            Ok(vec![
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")
            ])
        },
        || Some(17),
        move || tx.send(()).unwrap(),
    );
    rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    let mut press = None;
    files
        .finish_with_press(&mut display.host, |interval| {
            press = Some(interval);
            true
        })
        .unwrap();
    assert_eq!(display.host.field_text(node), "Cargo.toml");
    assert_eq!(press, Some(17));
}

#[cfg(feature = "copy-text")]
#[test]
fn a_choice_whose_press_expired_still_arrives_and_copies_nothing() {
    use crate::{Display, Input};
    struct Writer;
    impl display::Calls for Writer {
        fn call(&mut self, _: &str, _: &[exact_plan::Value], _: display::Answer) {
            panic!("no application calls")
        }
    }
    impl Sources for Writer {
        const NAMES: &'static [&'static str] = &[];
        fn output_manifest(&self) -> Option<&str> {
            Some(r#"{"grants":["clipboard.write"]}"#)
        }
    }
    let plan = contract::compile(
        "component App:\n  state log = \"\"\n  action picked(files: Picked[]):\n    log = log + \"picked \"\n    copyText(\"name\")\n  view:\n    column:\n      input type=\"file\" change=picked aria-label=\"Open\" testId=\"pick\"\n      text log\n",
    )
    .unwrap();
    let mut display = Display::with_calls(plan, Writer, (320, 200), 96, || {}).unwrap();
    let copied = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = copied.clone();
    display.host.on_copy(move |_| count.set(count.get() + 1));
    let mut files = Files::default();
    for (active, log, copies) in [(true, "picked ", 1), (false, "picked picked ", 1)] {
        display
            .dispatch(Input::Expose, |frame, _| Ok(frame))
            .unwrap();
        let node = display.host.find("pick").unwrap();
        display.host.press(node).unwrap();
        let dialog = files.take(&mut display.host).unwrap().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        dialog.show_with_press(
            |_, _, _| Ok(vec![path]),
            || Some(17),
            move || tx.send(()).unwrap(),
        );
        rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        files
            .finish_with_press(&mut display.host, |_| active)
            .unwrap();
        assert_eq!(display.host.root_string("log"), Some(log));
        assert_eq!(copied.get(), copies);
    }
}

#[test]
fn a_full_window_still_takes_a_folder_without_a_match() {
    use crate::{Display, Input};
    let plan = contract::compile(
        "component App:\n  view:\n    input type=\"file\" webkitdirectory=true accept=\".csv\" aria-label=\"Open\" testId=\"pick\"\n",
    )
    .unwrap();
    let mut display = Display::with_calls(plan, (), (320, 200), 96, || {}).unwrap();
    display
        .dispatch(Input::Expose, |frame, _| Ok(frame))
        .unwrap();
    let node = display.host.find("pick").unwrap();
    let root = tempfile::tempdir().unwrap();
    let mut files = Files {
        count: MAX_FILES,
        ..Files::default()
    };
    let mut choose = || {
        display.host.press(node).unwrap();
        let dialog = files.take(&mut display.host).unwrap().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let folder = root.path().to_owned();
        dialog.show(|_, _, _| Ok(vec![folder]), move || tx.send(()).unwrap());
        rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        files.finish(&mut display.host).unwrap()
    };
    assert_eq!(choose(), None);
    std::fs::write(root.path().join("a.csv"), "").unwrap();
    assert_eq!(choose(), Some(Refused::Unreadable));
}

#[cfg(unix)]
#[test]
fn a_file_that_a_folder_leaves_out_takes_no_place_in_the_window() {
    use std::{fs::Permissions, os::unix::fs::PermissionsExt};
    let slot = Slot::default();
    let window = Arc::downgrade(&slot);
    let root = tempfile::tempdir().unwrap();
    for name in ["a", "b", "c"] {
        std::fs::write(root.path().join(name), name).unwrap();
    }
    std::fs::set_permissions(root.path().join("b"), Permissions::from_mode(0)).unwrap();
    let batch = copy_folder(root.path(), "", 2, 9, &window).unwrap();
    assert_eq!(batch.entries.len(), 2);
    assert!(copy_folder(root.path(), "", 1, 9, &window).is_err());
}

/// Windows locks bytes, so another program's lock shows when the file is read.
#[cfg(windows)]
#[test]
fn a_folder_leaves_out_a_file_with_locked_bytes() {
    let slot = Slot::default();
    let root = tempfile::tempdir().unwrap();
    let paths = ["a", "b", "c"].map(|name| root.path().join(name));
    for path in &paths {
        std::fs::write(path, path.file_name().unwrap().as_encoded_bytes()).unwrap();
    }
    let locked = File::options().write(true).open(&paths[1]).unwrap();
    locked.lock().unwrap();
    let files = named(paths.into()).unwrap();
    let window = Arc::downgrade(&slot);
    assert!(copy(files.clone(), open, false, (3, 9), &window).is_err());
    let batch = copy(files, open, true, (3, 9), &window).unwrap();
    let spans: Vec<_> = batch.entries.iter().map(|(_, span)| span.clone()).collect();
    assert_eq!(spans, [0..1, 1..2]);
    assert_eq!(batch.copy.metadata().unwrap().len(), 2);
}

/// The attribute of a file in remote storage makes the host open it a second time.
#[cfg(windows)]
#[test]
fn a_file_marked_as_remote_is_read_and_a_link_is_not() {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_OFFLINE;
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("remote");
    let mut file = File::options()
        .write(true)
        .create_new(true)
        .attributes(FILE_ATTRIBUTE_OFFLINE.0)
        .open(&path)
        .unwrap();
    io::Write::write_all(&mut file, b"abc").unwrap();
    drop(file);
    let mut text = String::new();
    let mut file = super::open_selection(&path).unwrap();
    file.read_to_string(&mut text).unwrap();
    assert_eq!(text, "abc");
    // Only a developer or an administrator may create a symbolic link.
    let link = root.path().join("link");
    if std::os::windows::fs::symlink_file(&path, &link).is_ok() {
        let link = super::open_selection(&link).unwrap();
        assert!(!link.metadata().unwrap().is_file());
    }
}
