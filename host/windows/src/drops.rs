//! What another application drags over the window and drops on an element (LLP 1263.003).
//!
//! The window thread never waits for the engine. It leaves each offer and place here, and answers
//! Windows with the verdict of the engine's last turn. OLE asks again while the pointer rests.
use super::{
    files::{filter, Batch, Files, MAX_BATCH, MAX_BYTES},
    Display, Sources, Targets,
};
use exact_core_engine::drag::{DropReceiver, FileDrag};
mod promised;
pub use promised::{promised, Promised};
use std::{
    collections::HashMap,
    fs::File,
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
};

/// The files of a drop, opened before the other application hears that the drag ended.
pub type Opened = mpsc::Receiver<Result<Vec<(File, String)>, String>>;

/// What one drag carries. A text and a link are read only at the drop.
pub struct Offer {
    files: Mutex<Names>,
    text: bool,
    link: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Names {
    /// No files, or files that no target takes.
    None,
    Reading,
    Files(Vec<(PathBuf, String)>),
    /// Files without a path. Their source gives the bytes at the drop.
    Promised(Vec<Promised>),
}

impl Names {
    fn list(&self) -> Option<Vec<&str>> {
        match self {
            Names::None | Names::Reading => None,
            Names::Files(files) => Some(files.iter().map(|(_, name)| name.as_str()).collect()),
            Names::Promised(files) => Some(files.iter().map(|file| file.name.as_str()).collect()),
        }
    }
}

impl Offer {
    pub fn new(files: Names, text: bool, link: bool) -> Arc<Self> {
        let files = files.into();
        Arc::new(Self { files, text, link })
    }

    /// Whether [`Self::open`] has files to open.
    pub fn has_files(&self) -> bool {
        matches!(*self.files.lock().unwrap(), Names::Files(_))
    }

    /// Open the files that the person released. The worker of the window calls it.
    pub fn open(&self) -> Result<Vec<(File, String)>, String> {
        let Names::Files(files) = self.files.lock().unwrap().clone() else {
            return Err("The drag has no files.".into());
        };
        let open = |(path, name): (PathBuf, String)| match super::open_selection(&path) {
            Ok(file) => Ok((file, name)),
            Err(why) => Err(format!("“{name}”: {why}")),
        };
        files.into_iter().map(open).collect()
    }
}

/// The files that a drag names, or `Names::None` when one of them cannot be dropped: a folder, a
/// link of the file system, a name that is not Unicode, or more files than one drop holds. `follow`
/// gives what a shortcut of the shell points to, as the system's file dialog returns it.
pub fn names(paths: Vec<PathBuf>, follow: impl Fn(&Path) -> Option<PathBuf>) -> Names {
    if paths.is_empty() || paths.len() > MAX_BATCH {
        return Names::None;
    }
    let file = |mut path: PathBuf| {
        // A shortcut can lead to another shortcut, including itself.
        let mut remaining = 8u8;
        loop {
            if !std::fs::symlink_metadata(&path).ok()?.is_file() {
                return None;
            }
            if !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
            {
                let name = path.file_name()?.to_str()?.to_owned();
                return Some((path, name));
            }
            remaining = remaining.checked_sub(1)?;
            path = follow(&path)?;
        }
    };
    let files = paths.into_iter().map(file).collect::<Option<_>>();
    files.map_or(Names::None, Names::Files)
}

/// Everything of the offer that could be read at the drop. The element at the release can take
/// another part than the one that the last turn of the engine saw.
#[derive(Default)]
pub struct Data {
    pub files: Option<Opened>,
    pub text: Option<String>,
    pub link: Option<String>,
}

type Place = (i32, i32);

/// The names that the web gives to what a drag carries.
const FILES: &str = "Files";
const TEXT: &str = "text/plain";
const LINK: &str = "text/uri-list";

/// The last turn saw the drag on an element that takes its text. Files without a path are not copied
/// for that one.
const LATE: &str = "The files reached this place too late. Drag them here again.";

const UNREAD: &str = "The text or the link is empty, or larger than 64 KiB.";

#[derive(Default)]
pub(crate) struct Slot(Mutex<Pending>);

#[derive(Default)]
struct Pending {
    hover: Option<(Arc<Offer>, Place)>,
    landed: Vec<(Arc<Offer>, Place, Data)>,
    /// What the element under the pointer takes of an offer.
    taken: Option<(Arc<Offer>, &'static str)>,
    /// The window thread waits for the files of a drop, and can hear of another drag meanwhile.
    receiving: bool,
    /// The bytes of the files that the window held at the last turn.
    held: u64,
    /// The engine has not seen the last change.
    changed: bool,
    /// Why the last drop failed, for the window to say.
    #[cfg(windows)]
    failure: Option<String>,
}

impl Slot {
    /// Whether a turn has to find the element under a drag.
    pub(crate) fn aims(&self) -> bool {
        let pending = self.0.lock().unwrap();
        pending.hover.is_some() || !pending.landed.is_empty()
    }
}

impl Targets {
    fn pending_drop(&self) -> Option<std::sync::MutexGuard<'_, Pending>> {
        Some(self.tree.drops.as_ref()?.0.lock().unwrap())
    }

    /// The pointer of a drag is at a client pixel. Like the functions below, it returns whether the
    /// engine needs a turn. One waiting turn sees every change.
    pub fn drag_over(&self, offer: &Arc<Offer>, at: Place) -> bool {
        let Some(mut pending) = self.pending_drop() else {
            return false;
        };
        if pending.receiving {
            return false;
        }
        let held = pending.hover.as_ref();
        let same = held.is_some_and(|(held, _)| Arc::ptr_eq(held, offer));
        if same && held.is_some_and(|(_, last)| *last == at) {
            return false;
        }
        if !same {
            pending.taken = None;
        }
        pending.hover = Some((offer.clone(), at));
        !std::mem::replace(&mut pending.changed, true)
    }

    /// The names of an offer that had `Names::Reading`.
    pub fn drag_named(&self, offer: &Offer, files: Names) -> bool {
        *offer.files.lock().unwrap() = files;
        let Some(mut pending) = self.pending_drop() else {
            return false;
        };
        !std::mem::replace(&mut pending.changed, true)
    }

    pub fn drag_left(&self) -> bool {
        let Some(mut pending) = self.pending_drop() else {
            return false;
        };
        if pending.receiving {
            return false;
        }
        pending.taken = None;
        pending.hover.take().is_some() && !std::mem::replace(&mut pending.changed, true)
    }

    /// What the element under the pointer takes: `Files`, or types of text separated by commas.
    pub fn takes_drop(&self, offer: &Arc<Offer>) -> Option<&'static str> {
        let pending = self.pending_drop()?;
        let (taken, kind) = pending.taken.as_ref()?;
        Arc::ptr_eq(taken, offer).then_some(kind)
    }

    /// Whether the window has to copy the files of `offer`, which have no path, before
    /// [`Self::dropped`], and how many bytes it has room for. Until then it follows no other drag.
    pub fn receives_drop(&self, offer: &Arc<Offer>) -> Option<u64> {
        if self.takes_drop(offer) != Some(FILES) || !offer.has_promises() {
            return None;
        }
        let mut pending = self.pending_drop()?;
        pending.receiving = true;
        Some(MAX_BYTES - pending.held)
    }

    /// The person released `offer`.
    pub fn dropped(&self, offer: &Arc<Offer>, at: Place, data: Data) -> bool {
        let Some(mut pending) = self.pending_drop() else {
            return false;
        };
        (pending.hover, pending.taken, pending.receiving) = (None, None, false);
        pending.landed.push((offer.clone(), at, data));
        !std::mem::replace(&mut pending.changed, true)
    }
}

#[cfg(windows)]
impl Targets {
    pub(crate) fn drop_failed(&self, why: String) {
        if let Some(mut pending) = self.pending_drop() {
            pending.failure = Some(why);
        }
    }

    pub(crate) fn drop_failure(&self) -> Option<String> {
        self.pending_drop()?.failure.take()
    }
}

/// Whether an element of the app takes what another application drags.
pub fn takes_drops(plan: &exact_plan::Plan) -> bool {
    (plan.handlers.iter()).any(|h| h.event == exact_plan::EventKind::Drop)
}

/// The answer of the worker that copies the files of a drop.
#[derive(Default)]
pub(crate) struct Import(Mutex<Option<Result<Batch, String>>>);

impl Import {
    pub(crate) fn answer(&self, copied: Result<Batch, String>) {
        *self.0.lock().unwrap() = Some(copied);
    }

    fn take(&self) -> Option<Result<Batch, String>> {
        self.0.lock().unwrap().take()
    }
}

/// A drop on its way to the element that the person released it on.
struct Landing {
    drag: FileDrag,
    receiver: DropReceiver,
    point: [f64; 4],
}

/// The engine's half of the drags over one window.
#[derive(Default)]
pub struct Drops {
    hover: Option<Hover>,
    /// One copy runs at a time. Until it ends, no element takes another drag.
    import: Option<(Arc<Import>, Landing)>,
}

struct Hover {
    offer: Arc<Offer>,
    /// What each `dropAccept` under this drag takes of it.
    kinds: HashMap<String, Option<&'static str>>,
    drag: Option<(&'static str, FileDrag)>,
}

impl Hover {
    fn kind(&mut self, accepted: &str) -> Option<&'static str> {
        if let Some(&kind) = self.kinds.get(accepted) {
            return kind;
        }
        let names = self.offer.files.lock().unwrap();
        if matches!(*names, Names::Reading) {
            return None;
        }
        let kind = kind(&self.offer, &names, accepted);
        self.kinds.insert(accepted.into(), kind);
        kind
    }
}

/// What a target takes of an offer: all of its files, or else its text and its link.
fn kind(offer: &Offer, names: &Names, accepted: &str) -> Option<&'static str> {
    let tokens = || accepted.split(',').map(str::trim);
    if let Some(files) = names.list() {
        let any = |token: &&str| {
            let all = ["files", "*/*", "x-exact/file"];
            all.iter().any(|name| token.eq_ignore_ascii_case(name))
        };
        let filters: Vec<_> = tokens()
            .filter(|token| exact_core_plan::file_drop_filter(token))
            .collect();
        let fits = || {
            let matches = filter::matcher(&filters.join(","));
            files.iter().all(|name| matches(name))
        };
        if filters.iter().any(any) || !filters.is_empty() && fits() {
            return Some(FILES);
        }
    }
    let wants = |name: &str| tokens().any(|token| token.eq_ignore_ascii_case(name));
    texts(offer.text && wants(TEXT), offer.link && wants(LINK))
}

fn texts(text: bool, link: bool) -> Option<&'static str> {
    match (text, link) {
        (true, true) => Some("text/uri-list,text/plain"),
        (true, false) => Some(TEXT),
        (false, true) => Some(LINK),
        (false, false) => None,
    }
}

impl<C: Sources> Display<C> {
    /// Tell the page of the drags since the last turn, in the frame that this turn has shown.
    /// `wake` runs when a copy has ended. Returns why a drop failed, if the app does not hear it.
    pub fn follow_drag(
        &mut self,
        drops: &mut Drops,
        files: &mut Files,
        wake: &(impl Fn() + Clone + Send + 'static),
    ) -> Result<Option<String>, String> {
        let mut refusal = self.finish_drop(drops, files)?;
        let targets = self.view.targets.tree.clone();
        let Some(slot) = &targets.drops else {
            return Ok(refusal);
        };
        let (landed, hover) = {
            let mut pending = slot.0.lock().unwrap();
            pending.changed = false;
            pending.held = files.held();
            (std::mem::take(&mut pending.landed), pending.hover.clone())
        };
        for (offer, at, data) in landed {
            let (held, path) = self.aim_drag(drops, &offer, at)?;
            let why = self.land(drops, files, held, path, data, wake)?;
            refusal = why.or(refusal);
        }
        let Some((offer, at)) = hover else {
            return self.leave_drag(drops).map(|_| refusal);
        };
        let (held, _) = self.aim_drag(drops, &offer, at)?;
        let mut pending = slot.0.lock().unwrap();
        // The person can have left, released or brought another offer since.
        let current = pending.hover.as_ref();
        if current.is_some_and(|(now, _)| Arc::ptr_eq(now, &offer)) {
            pending.taken = held.drag.as_ref().map(|(kind, _)| (offer, *kind));
        }
        drops.hover = Some(held);
        Ok(refusal)
    }

    /// Show an offer at a client pixel to the elements there, the innermost first.
    fn aim_drag(
        &mut self,
        drops: &mut Drops,
        offer: &Arc<Offer>,
        (x, y): Place,
    ) -> Result<(Hover, Vec<(DropReceiver, [f64; 4])>), String> {
        if (drops.hover.as_ref()).is_some_and(|held| !Arc::ptr_eq(&held.offer, offer)) {
            self.leave_drag(drops)?;
        }
        let mut held = drops.hover.take().unwrap_or_else(|| Hover {
            offer: offer.clone(),
            kinds: HashMap::new(),
            drag: None,
        });
        let path = if drops.import.is_none() {
            let (hit, at) = super::pointer_positions(&self.host, Some(&self.view), x, y);
            self.host.drop_path(hit, at)
        } else {
            Vec::new()
        };
        let target = path.iter().find_map(|(receiver, _)| {
            let declared = receiver.declared();
            declared.then(|| receiver.list())
        });
        let kind = target.flatten().and_then(|accepted| held.kind(accepted));
        if let Some(kind) = kind {
            let drag = held.drag.take().map(|(_, drag)| drag);
            if let Some(mut drag) = drag.or_else(|| self.host.begin_drop(kind)) {
                drag.set_kind(kind);
                self.host
                    .preview_drop(&mut drag, &path, |list| held.kind(list))?;
                held.drag = Some((kind, drag));
            }
        } else if let Some((_, mut drag)) = held.drag.take() {
            self.host.preview_drop(&mut drag, &[], |_| None)?;
        }
        Ok((held, path))
    }

    fn leave_drag(&mut self, drops: &mut Drops) -> Result<(), String> {
        match drops.hover.take().and_then(|held| held.drag) {
            Some((_, mut drag)) => self.host.preview_drop(&mut drag, &[], |_| None),
            None => Ok(()),
        }
    }

    fn land(
        &mut self,
        drops: &mut Drops,
        files: &mut Files,
        held: Hover,
        path: Vec<(DropReceiver, [f64; 4])>,
        data: Data,
        wake: &(impl Fn() + Clone + Send + 'static),
    ) -> Result<Option<String>, String> {
        let target = path.into_iter().find(|(r, _)| r.declared());
        let Some(((kind, mut drag), (receiver, point))) = held.drag.zip(target) else {
            return Ok(None);
        };
        // The elements around the target hear the end now. It keeps its preview until it has the
        // files.
        let here = [(receiver.clone(), point)];
        self.host.preview_drop(&mut drag, &here, |_| Some(kind))?;
        let mut landing = Landing {
            drag,
            receiver,
            point,
        };
        if kind == FILES {
            let opened = data.files.ok_or_else(|| LATE.into());
            return match opened.and_then(|opened| files.import(opened, wake.clone())) {
                Ok(import) => {
                    drops.import = Some((import, landing));
                    Ok(None)
                }
                Err(why) => self.refuse_drop(landing, why),
            };
        }
        let text = data.text.filter(|_| kind.contains(TEXT));
        let link = data.link.filter(|_| kind.contains(LINK));
        let Some(read) = texts(text.is_some(), link.is_some()) else {
            return self.refuse_drop(landing, UNREAD.into());
        };
        landing.drag.set_kind(read);
        let data = [link, text].into_iter().flatten().collect::<Vec<_>>();
        let Landing { drag, receiver, .. } = landing;
        self.host
            .drop_on(drag, &receiver, point, Some(&data.join("\0")))?;
        Ok(None)
    }

    fn finish_drop(
        &mut self,
        drops: &mut Drops,
        files: &mut Files,
    ) -> Result<Option<String>, String> {
        let answer = drops.import.as_ref().and_then(|(import, _)| import.take());
        let Some(copied) = answer else {
            return Ok(None);
        };
        let (_, landing) = drops.import.take().expect("the copy that answered");
        let batch = match copied {
            Ok(batch) => batch,
            Err(why) => return self.refuse_drop(landing, why),
        };
        // The handler can send the bytes in this very turn.
        batch.register(&self.host);
        let Landing {
            drag,
            receiver,
            point,
        } = landing;
        if (self.host).drop_on(drag, &receiver, point, Some(&batch.wire))? {
            files.keep(batch);
        }
        Ok(None)
    }

    fn refuse_drop(&mut self, landing: Landing, why: String) -> Result<Option<String>, String> {
        let Landing {
            drag,
            receiver,
            point,
        } = landing;
        eprintln!("The window did not take what was dropped. {why}");
        let heard = self.host.hears_failed_drop(&receiver);
        self.host.drop_on(drag, &receiver, point, None)?;
        Ok((!heard).then_some(why))
    }
}
