//! A provider grants a read. Only the owning worker can publish the resulting copies.
use super::*;
// A window may hold as many files as one folder.
use crate::folder::{self, MAX_FILES};
use exact_core_engine::forms::{FileInput, Picker};
use gtk4::gio;
use std::{
    fs::File,
    io::{Read, Write},
    os::{fd::AsRawFd, unix::fs::FileExt as _},
    path::{Path, PathBuf},
    sync::Mutex,
};

#[cfg(test)]
#[path = "../../../tests/desktop/imports.rs"]
pub(in crate::desktop) mod tests;

const MIB: usize = 1024 * 1024;
const MAX_BYTES: usize = 512 * MIB;
pub(in crate::desktop) const MAX_BATCH: usize = 64;
const FULL: &str = "File limit reached. Choose fewer or smaller files or reopen the window.";
const UNREADABLE: &str = "Could not read the selection. Choose local files you can open.";
const TOO_MANY: &str = "The folder holds more than 10,000 files. Choose a smaller one.";
const NO_SPACE: &str = "Could not copy the selection. Check available disk space.";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Default)]
pub(in crate::desktop) struct Budget {
    storage: Mutex<Usage>,
    readers: Mutex<usize>,
}

// A cancelled read from a mounted provider can still block in the kernel.
pub(in crate::desktop) struct Reader {
    budget: Arc<Budget>,
    cancel: gio::Cancellable,
}

impl Reader {
    fn start(budget: &Arc<Budget>, cancel: &gio::Cancellable) -> Option<Arc<Self>> {
        let mut active = budget.readers.lock().unwrap();
        if *active >= 4 {
            return None;
        }
        *active += 1;
        Some(Arc::new(Self {
            budget: budget.clone(),
            cancel: cancel.clone(),
        }))
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        *self.budget.readers.lock().unwrap() -= 1;
    }
}

#[derive(Default, Clone, Copy)]
struct Usage {
    files: usize,
    bytes: usize,
}

pub(in crate::desktop) struct Reservation {
    group: Arc<Budget>,
    window: Usage,
    used: Usage,
}

impl Reservation {
    fn charge(&mut self, files: usize, bytes: usize) -> Result<()> {
        if files > MAX_FILES - self.window.files - self.used.files
            || bytes > MAX_BYTES - self.window.bytes - self.used.bytes
        {
            return Err(FULL);
        }
        let mut total = self.group.storage.lock().unwrap();
        if files > 2 * MAX_FILES - total.files || bytes > 2 * MAX_BYTES - total.bytes {
            return Err("Close another window with attachments or choose smaller files.");
        }
        total.files += files;
        total.bytes += bytes;
        self.used.files += files;
        self.used.bytes += bytes;
        Ok(())
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let mut total = self.group.storage.lock().unwrap();
        total.files -= self.used.files;
        total.bytes -= self.used.bytes;
    }
}

struct Copies {
    file: Arc<File>,
    _reservation: Reservation,
}

#[derive(Clone)]
pub(in crate::desktop) struct Preview {
    copies: Arc<Copies>,
    offset: u64,
    size: usize,
}

impl Preview {
    /// The bytes, with one more than the decoder takes when the file is too large.
    pub(in crate::desktop) fn read(&self) -> Option<Vec<u8>> {
        let mut bytes = vec![0; self.size.min(api::STILL_BYTES + 1)];
        self.copies
            .file
            .read_exact_at(&mut bytes, self.offset)
            .ok()?;
        Some(bytes)
    }

    /// The copies that hold this file, and where it is in them.
    #[cfg(feature = "script-http")]
    fn place(&self) -> (&Arc<File>, std::ops::Range<u64>) {
        let end = self.offset + self.size as u64;
        (&self.copies.file, self.offset..end)
    }
}

pub(in crate::desktop) struct Batch {
    entries: Vec<(String, Preview)>,
    pub wire: String,
    summary: String,
}

impl Batch {
    /// Lets `app.ts` send the files. The action that gets their names can do so already.
    #[cfg_attr(not(feature = "script-http"), allow(unused_variables))]
    pub(in crate::desktop) fn announce(&self, host: &impl backend::Backend) {
        #[cfg(feature = "script-http")]
        for (id, preview) in &self.entries {
            let (copy, bytes) = preview.place();
            host.picked(id, copy, bytes);
        }
    }
}

fn regular(path: &Path) -> Result<File> {
    use rustix::fs::{open, Mode, OFlags};
    // Inspect the pinned object before opening it for I/O. A FIFO must never
    // wait for a writer, and a renamed path must not switch the source.
    let flags = OFlags::PATH | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let pin = File::from(open(path, flags, Mode::empty()).map_err(|_| UNREADABLE)?);
    if !pin.metadata().is_ok_and(|m| m.is_file()) {
        return Err(UNREADABLE);
    }
    File::open(format!("/proc/self/fd/{}", pin.as_raw_fd())).map_err(|_| UNREADABLE)
}

pub(in crate::desktop) fn copy(
    paths: Vec<PathBuf>,
    held: Reservation,
    cancel: &gio::Cancellable,
) -> Result<Batch> {
    if paths.is_empty() || paths.len() > MAX_BATCH {
        return Err("Choose between one and 64 files.");
    }
    let named = paths.into_iter().map(|path| {
        let name = path.file_name().and_then(|s| s.to_str());
        let name = name.ok_or(UNREADABLE)?.to_owned();
        Ok((path, name))
    });
    copy_named(named.collect::<Result<_>>()?, false, held, cancel)
}

/// The entries of an `accept` list that name a kind of file. The others reach the log.
fn kinds(accept: &str) -> Vec<&str> {
    let tokens = accept.split(',').map(str::trim).filter(|t| !t.is_empty());
    tokens
        .filter(|token| {
            let read = exact_schema::control::file_filter(token);
            if !read {
                eprintln!("A file input ignores `{token}` in `accept`.");
            }
            read
        })
        .collect()
}

pub(in crate::desktop) fn accepts(kinds: &[&str], name: &str) -> bool {
    if kinds.is_empty() {
        return true;
    }
    let (content, _) = gio::content_type_guess(Some(name), None::<&[u8]>);
    kinds.iter().any(|kind| {
        if kind.starts_with('.') {
            return name.to_lowercase().ends_with(&kind.to_lowercase());
        }
        *kind == "*/*" || gio::content_type_is_mime_type(&content, &kind.to_lowercase())
    })
}

fn folder(root: &Path, accept: &str, cancel: &gio::Cancellable) -> Result<Vec<(PathBuf, String)>> {
    let kinds = kinds(accept);
    let files = folder::files(root, |name| accepts(&kinds, name), || cancel.is_cancelled());
    files.map_err(|why| match why {
        folder::Refused::TooMany => TOO_MANY,
        folder::Refused::Unreadable => UNREADABLE,
    })
}

fn copy_folder(
    root: &Path,
    accept: &str,
    held: Reservation,
    cancel: &gio::Cancellable,
) -> Result<Batch> {
    let batch = copy_named(folder(root, accept, cancel)?, true, held, cancel)?;
    let summary = match root.file_name().and_then(|n| n.to_str()) {
        Some(name) => name.to_owned(),
        None => batch.summary,
    };
    Ok(Batch { summary, ..batch })
}

/// Appends the file at `path` to the copies, and returns its MIME type.
fn append(
    copies: &mut File,
    (path, name): (&Path, &str),
    buf: &mut [u8],
    reservation: &mut Reservation,
    cancel: &gio::Cancellable,
) -> Result<String> {
    let mut source = regular(path)?;
    let mut mime = None;
    loop {
        if cancel.is_cancelled() {
            return Err(UNREADABLE);
        }
        let n = source.read(buf).map_err(|_| UNREADABLE)?;
        reservation.charge(0, n)?;
        mime.get_or_insert_with(|| {
            let (kind, _) = gio::content_type_guess(Some(name), &buf[..n]);
            gio::content_type_get_mime_type(&kind)
                .map(|s| s.to_string())
                .unwrap_or_else(|| "application/octet-stream".into())
        });
        if n == 0 {
            return Ok(mime.unwrap());
        }
        copies.write_all(&buf[..n]).map_err(|_| NO_SPACE)?;
    }
}

/// Copies each file under the name that the app gets for it. With `skips`, a file that cannot be
/// read is left out. Without, it ends the import.
fn copy_named(
    paths: Vec<(PathBuf, String)>,
    skips: bool,
    mut reservation: Reservation,
    cancel: &gio::Cancellable,
) -> Result<Batch> {
    reservation.charge(paths.len(), 0)?;
    let folder = glib::user_cache_dir();
    std::fs::create_dir_all(&folder).map_err(|_| NO_SPACE)?;
    let mut file = tempfile::tempfile_in(folder).map_err(|_| NO_SPACE)?;
    let key = glib::uuid_string_random();
    let mut records = Vec::new();
    let mut fields = Vec::new();
    let mut buf = vec![0; 64 * 1024];
    for (index, (path, name)) in paths.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(UNREADABLE);
        }
        // What was read of a file that is left out stays between the others, and no copy holds it.
        let offset = reservation.used.bytes;
        let source = (path.as_path(), name.as_str());
        let mime = match append(&mut file, source, &mut buf, &mut reservation, cancel) {
            Err(UNREADABLE) if skips && !cancel.is_cancelled() => {
                eprintln!("A file input leaves out `{name}`, which cannot be read.");
                continue;
            }
            mime => mime?,
        };
        let size = reservation.used.bytes - offset;
        let id = format!("app:/tmp/picked/{key}/{index}");
        fields.extend([id.clone(), name.clone(), mime, size.to_string()]);
        records.push((id, offset as u64, size));
    }
    let summary = if records.len() == 1 {
        fields[1].clone()
    } else {
        format!("{} files selected", records.len())
    };
    let copies = Arc::new(Copies {
        file: Arc::new(file),
        _reservation: reservation,
    });
    let entries = records
        .into_iter()
        .map(|(key, offset, size)| {
            (
                key,
                Preview {
                    copies: copies.clone(),
                    offset,
                    size,
                },
            )
        })
        .collect();
    Ok(Batch {
        entries,
        // A folder can hold nothing that the input takes. An empty list is a NUL alone.
        wire: match fields.as_slice() {
            [] => "\0".into(),
            fields => fields.join("\0"),
        },
        summary,
    })
}

enum Step {
    /// What the dialog answered.
    Read(Result<Vec<PathBuf>>),
    /// The folder that the person chose, and the input's `accept`.
    Folder(PathBuf, String),
    Done(Result<Batch>, Arc<Reader>),
    /// The person closed the dialog without a choice.
    Dismissed,
    /// The person stopped the import that began with this request's `cancel`.
    Stopped,
}

pub(in crate::desktop) struct Request {
    pub target: Target,
    pub field: Arc<Picker>,
    cancel: gio::Cancellable,
    step: Step,
    reply: Reply,
}

/// The caption for the new selection, or `None` to keep the earlier one.
type Reply = futures_channel::oneshot::Sender<Result<Option<String>>>;

/// The app's `error` action hears of a failed import. Without one the window shows `why`.
fn fail(
    host: &mut impl backend::Backend,
    target: Target,
    reply: Reply,
    why: &'static str,
) -> std::result::Result<bool, String> {
    let reason = if why == TOO_MANY {
        exact_core_engine::forms::TOO_MANY_FILES
    } else {
        ""
    };
    let heard = host.pick_files(target, Some(reason))?;
    let _ = reply.send(if heard { Ok(None) } else { Err(why) });
    Ok(heard)
}

#[derive(Default)]
pub(in crate::desktop) struct Store {
    pub previews: HashMap<String, Preview>,
    used: Usage,
    reading: std::sync::Weak<Reader>,
    private: Option<Arc<Budget>>,
}

impl Store {
    pub(in crate::desktop) fn revoke(&mut self, host: &impl backend::Backend) {
        host.revoke_files();
        // A blocked read or decode still owns its reservation across account changes.
        self.previews.clear();
        self.used = Usage::default();
        if let Some(reader) = self.reading.upgrade() {
            reader.cancel.cancel();
        }
    }

    /// Reserves the one import that a window runs at a time.
    pub(in crate::desktop) fn begin(
        &mut self,
        port: Option<&windows::Port>,
        cancel: &gio::Cancellable,
    ) -> Result<(Reservation, Arc<Reader>)> {
        if self.reading.upgrade().is_some() {
            return Err("Wait for the previous import to finish.");
        }
        let group = match port {
            Some(port) => port.files.clone(),
            None => self.private.get_or_insert_default().clone(),
        };
        let busy = Reader::start(&group, cancel)
            .ok_or("Wait for an import to finish in another window.")?;
        self.reading = Arc::downgrade(&busy);
        let reservation = Reservation {
            group,
            window: self.used,
            used: Usage::default(),
        };
        Ok((reservation, busy))
    }

    /// Whether `busy` is still the import of this window.
    pub(in crate::desktop) fn reads(&self, busy: &Arc<Reader>) -> bool {
        self.reading.ptr_eq(&Arc::downgrade(busy))
    }

    /// Keeps what the app has received until the window closes.
    pub(in crate::desktop) fn keep(&mut self, batch: Batch) {
        self.used.files += batch.entries.len();
        for (id, preview) in batch.entries {
            self.used.bytes += preview.size;
            self.previews.insert(id, preview);
        }
    }

    pub(in crate::desktop) fn handle(
        &mut self,
        request: Request,
        tx: &Sender<Action>,
        port: Option<&windows::Port>,
        host: &mut impl backend::Backend,
    ) -> std::result::Result<bool, String> {
        let Request {
            target,
            field,
            cancel,
            step,
            reply,
        } = request;
        if cancel.is_cancelled() {
            return Ok(false);
        }
        match step {
            Step::Dismissed => return host.pick_files(target, None),
            Step::Stopped => {
                // An import that has ended has told the app its result.
                let reading = self.reading.upgrade();
                if !reading.is_some_and(|reader| reader.cancel == cancel) {
                    return Ok(false);
                }
                cancel.cancel();
                let _ = reply.send(Ok(None));
                return host.pick_files(target, None);
            }
            Step::Read(Err(why)) => return fail(host, target, reply, why),
            step @ (Step::Read(Ok(_)) | Step::Folder(..)) => {
                let (reservation, busy) = match self.begin(port, &cancel) {
                    Ok(begun) => begun,
                    Err(why) => {
                        let _ = reply.send(Err(why));
                        return Ok(false);
                    }
                };
                let tx = tx.clone();
                let _ = thread::Builder::new().spawn(move || {
                    let result = match step {
                        Step::Folder(root, accept) => {
                            copy_folder(&root, &accept, reservation, &cancel)
                        }
                        Step::Read(Ok(paths)) => copy(paths, reservation, &cancel),
                        _ => Err(UNREADABLE),
                    };
                    let step = Step::Done(result, busy);
                    let _ = tx.send(Action::Files(Box::new(Request {
                        target,
                        field,
                        cancel,
                        step,
                        reply,
                    })));
                });
            }
            Step::Done(result, busy) => {
                if !self.reads(&busy) {
                    return Ok(false);
                }
                let batch = match result {
                    Ok(batch) => batch,
                    Err(why) => return fail(host, target, reply, why),
                };
                batch.announce(host);
                if !host.pick_files(target, Some(&batch.wire))? {
                    let _ = reply.send(Err("This control cannot receive the selection."));
                    return Ok(false);
                }
                let summary = batch.summary.clone();
                self.keep(batch);
                let _ = reply.send(Ok(Some(summary)));
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// Where the request in `Chooser::active` is.
#[derive(Clone, Copy, Default, PartialEq)]
enum Phase {
    #[default]
    Choosing,
    Importing,
    /// The person asked the worker to stop the import.
    Stopping,
}

/// The dialog of one file input. An input that the page does not show has no button.
#[derive(Default)]
pub(super) struct Chooser {
    button: glib::WeakRef<Button>,
    parent: glib::WeakRef<Window>,
    name: RefCell<String>,
    options: RefCell<Option<FileInput>>,
    selected: RefCell<String>,
    active: RefCell<Option<gio::Cancellable>>,
    phase: Cell<Phase>,
}

impl Chooser {
    pub(super) fn new(button: &Button) -> Self {
        Self {
            button: button.downgrade(),
            ..Default::default()
        }
    }

    /// Whether its dialog is open or its import runs.
    pub(super) fn busy(&self) -> bool {
        self.active.borrow().is_some()
    }

    /// `options` count for the next dialog. An open one keeps its own.
    pub(super) fn update(&self, name: &str, options: &FileInput) {
        self.options.replace(Some(options.clone()));
        self.name.replace(match (name, options.folder) {
            ("", true) => "Choose folder".into(),
            ("", false) => "Choose file".into(),
            (name, _) => name.to_owned(),
        });
        self.caption();
    }

    fn caption(&self) {
        let Some(button) = self.button.upgrade() else {
            return;
        };
        let name = self.name.borrow();
        let selected = self.selected.borrow();
        let busy = self.busy();
        let caption = if busy {
            "Cancel selection"
        } else if selected.is_empty() {
            name.as_str()
        } else {
            selected.as_str()
        };
        if button.label().as_deref() != Some(caption) {
            button.set_label(caption);
            button.reset_relation(gtk4::AccessibleRelation::LabelledBy);
            if let Some(label) = button.child().and_downcast::<Label>() {
                label.set_ellipsize(pango::EllipsizeMode::Middle);
                label.set_single_line_mode(true);
            }
        }
        button.update_property(&[
            Property::Label(if busy { caption } else { &name }),
            Property::Description(&selected),
            Property::HasPopup(true),
        ]);
        button.update_state(&[gtk4::accessible::State::Busy(busy)]);
    }

    pub(super) fn cancel(&self) {
        let active = self.active.take();
        if let Some(cancel) = active {
            cancel.cancel();
            self.caption();
        }
    }

    fn finish(&self, cancel: &gio::Cancellable, result: Result<Option<String>>) {
        if self.active.borrow().as_ref() != Some(cancel) {
            return;
        }
        self.active.take();
        if let Ok(Some(name)) = result.as_ref() {
            self.selected.replace(name.clone());
        }
        self.caption();
        if let Err(message) = result {
            if let Some(window) = self.parent.upgrade() {
                gtk4::AlertDialog::builder()
                    .message(message)
                    .build()
                    .show(Some(&window));
            }
        }
    }

    /// Sends `step` to the session worker and shows its answer.
    fn ask(
        self: &Rc<Self>,
        tx: &Sender<Action>,
        target: Target,
        field: Arc<Picker>,
        cancel: gio::Cancellable,
        step: Step,
    ) {
        let (reply, answer) = futures_channel::oneshot::channel();
        let import = matches!(step, Step::Read(_) | Step::Folder(..));
        let job = Request {
            target,
            field,
            cancel: cancel.clone(),
            step,
            reply,
        };
        let _ = tx.send(Action::Files(Box::new(job)));
        let owner = self.clone();
        glib::spawn_future_local(async move {
            let result = match answer.await {
                Ok(result) => result,
                Err(_) if !import => return,
                Err(_) if owner.phase.get() == Phase::Stopping => Ok(None),
                Err(_) => Err("The selection is no longer available."),
            };
            owner.finish(&cancel, result);
        });
    }

    pub(super) fn open(
        self: &Rc<Self>,
        parent: &Window,
        field: Arc<Picker>,
        target: Target,
        tx: Sender<Action>,
    ) {
        let active = self.active.borrow().clone();
        if let Some(cancel) = active {
            match self.phase.get() {
                Phase::Choosing => {
                    self.cancel();
                    let done = gio::Cancellable::new();
                    self.ask(&tx, target, field, done, Step::Dismissed);
                }
                Phase::Importing => {
                    // The worker knows whether the app has the files already.
                    self.phase.set(Phase::Stopping);
                    self.ask(&tx, target, field, cancel, Step::Stopped);
                }
                Phase::Stopping => {}
            }
            return;
        }
        let Some(options) = self.options.borrow().clone() else {
            return;
        };
        self.parent.set(Some(parent));
        // GTK shows a folder's files whole, so the walk filters them.
        let accept = if options.folder { "" } else { &options.accept };
        let dialog = dialog(accept, &self.name.borrow());
        let cancel = gio::Cancellable::new();
        self.active.replace(Some(cancel.clone()));
        self.phase.set(Phase::Choosing);
        self.caption();
        let owner = self.clone();
        let token = cancel.clone();
        let selected = move |selection: std::result::Result<Step, glib::Error>| {
            if token.is_cancelled() {
                return;
            }
            let chosen = match selection {
                Err(e)
                    if e.matches(gtk4::DialogError::Dismissed)
                        || e.matches(gtk4::DialogError::Cancelled) =>
                {
                    owner.finish(&token, Ok(None));
                    owner.ask(&tx, target, field, token, Step::Dismissed);
                    return;
                }
                Err(_) => Step::Read(Err(UNREADABLE)),
                Ok(chosen) => chosen,
            };
            owner.phase.set(Phase::Importing);
            owner.ask(&tx, target, field, token, chosen);
        };
        let stop = gio::Cancellable::new();
        if options.folder {
            dialog.select_folder(Some(parent), Some(&stop), move |answer| {
                selected(answer.map(|folder| match folder.path() {
                    Some(path) => Step::Folder(path, options.accept),
                    None => Step::Read(Err(UNREADABLE)),
                }));
            });
        } else if options.multiple {
            dialog.open_multiple(Some(parent), Some(&stop), move |answer| {
                selected(answer.map(|files| {
                    if files.n_items() as usize > MAX_BATCH {
                        return Step::Read(Err("Choose at most 64 files."));
                    }
                    let paths = (0..files.n_items()).map(|i| {
                        files
                            .item(i)
                            .and_downcast::<gio::File>()
                            .and_then(|f| f.path())
                            .ok_or(UNREADABLE)
                    });
                    Step::Read(paths.collect())
                }));
            });
        } else {
            dialog.open(Some(parent), Some(&stop), move |answer| {
                let path = |f: gio::File| f.path().map(|p| vec![p]).ok_or(UNREADABLE);
                selected(answer.map(|f| Step::Read(path(f))));
            });
        }
        // GTK asks the display to name the parent, and when it handles the answer it uses the
        // parent and the dialog without a check that they are still there. So get the answer now,
        // and let nothing stop the dialog before GTK has handled it.
        WidgetExt::display(parent).sync();
        path_bar::keep();
        glib::idle_add_local_full(glib::Priority::LOW, move || {
            let stop = stop.clone();
            // The session worker can cancel too.
            cancel.connect_cancelled(move |_| stop.cancel());
            glib::ControlFlow::Break
        });
    }
}

/// A file input that the page does not show, once a `showPicker` has named it.
pub(in crate::desktop) struct Unshown {
    pub target: Target,
    pub field: Arc<Picker>,
    pub options: FileInput,
    pub name: String,
    /// An action asks for its dialog now.
    pub opens: bool,
}

/// The one dialog that a window opens for its unshown inputs.
#[derive(Default)]
pub(in crate::desktop) struct UnshownDialog(Option<Box<(Rc<Chooser>, Arc<Picker>)>>);

impl UnshownDialog {
    /// `inputs` are those that can still take files. The dialog of another one closes.
    pub(in crate::desktop) fn follow(
        &mut self,
        parent: &Window,
        inputs: Vec<Unshown>,
        tx: &Sender<Action>,
    ) {
        if let Some((chooser, field)) = self.0.as_deref() {
            if !inputs.iter().any(|input| Arc::ptr_eq(&input.field, field)) {
                chooser.cancel();
            }
        }
        let Some(input) = inputs.into_iter().find(|input| input.opens) else {
            return;
        };
        let (chooser, field) = &mut **self.0.get_or_insert_with(|| {
            let chooser = Rc::<Chooser>::default();
            let owner = Rc::downgrade(&chooser);
            parent.connect_unmap(move |_| {
                if let Some(chooser) = owner.upgrade() {
                    chooser.cancel();
                }
            });
            Box::new((chooser, input.field.clone()))
        });
        if chooser.busy() || !parent.is_mapped() {
            return;
        }
        *field = input.field.clone();
        chooser.update(&input.name, &input.options);
        chooser.open(parent, input.field, input.target, tx.clone());
    }
}

fn dialog(accept: &str, name: &str) -> gtk4::FileDialog {
    let dialog = gtk4::FileDialog::builder().modal(true).title(name).build();
    let kinds = kinds(accept);
    if !kinds.is_empty() {
        let preferred = gtk4::FileFilter::new();
        preferred.set_name(Some(accept));
        for token in kinds {
            if let Some(ext) = token.strip_prefix('.') {
                preferred.add_suffix(ext);
            } else if token == "*/*" {
                preferred.add_pattern("*");
            } else {
                preferred.add_mime_type(token);
            }
        }
        let any = gtk4::FileFilter::new();
        any.set_name(Some("All files"));
        any.add_pattern("*");
        let filters = gio::ListStore::new::<gtk4::FileFilter>();
        filters.append(&preferred);
        filters.append(&any);
        dialog.set_filters(Some(&filters));
        dialog.set_default_filter(Some(&preferred));
    }
    dialog
}
