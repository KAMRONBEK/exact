//! The thread that owns an open surface. It sleeps until the window, the app or a wake of the
//! surface asks for something.
#[path = "library.rs"]
mod library;
use library::{Again, Session, Text, Told};
pub use library::{Key, Point};
#[cfg(feature = "surface-models")]
#[path = "model.rs"]
mod model;
#[cfg(feature = "surface-models")]
pub use model::{Model, Reply};

use std::{
    collections::VecDeque,
    path::Path,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

pub enum Said {
    Message(Message),
    Record(String),
    Failed(String),
}

/// Both desktop hosts keep the previous record when the page refuses a replacement.
pub fn report_record(name: &str, verdict: exact_engine_api::Verdict, mut log: impl std::io::Write) {
    if verdict != exact_engine_api::Verdict::Accepted {
        let _ = writeln!(
            log,
            "exact: surface {name}: The record does not have the shape that exactSurface reads."
        );
    }
}

/// The adapter that draws a surface and, after its end, the step that failed and the reason.
/// These are names of the library and of [`draw`], never the text of an error.
#[cfg(feature = "test-receipts")]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub adapter: String,
    pub step: String,
    pub reason: String,
}
#[cfg(feature = "test-receipts")]
impl Report {
    pub fn failed(step: &str, reason: &str) -> Self {
        Self {
            step: step.into(),
            reason: reason.into(),
            ..Self::default()
        }
    }
    /// Reads the library's three lines. A surface that gave up after `file` did not open failed
    /// there, whatever its own error says.
    fn read(lines: &str, file: Option<&str>) -> Self {
        let mut lines = lines.split('\n').map(String::from);
        let mut next = || lines.next().unwrap_or_default();
        let (adapter, step, reason) = (next(), next(), next());
        match file {
            Some(file) if reason == "refused" || reason == "panic" => Self {
                adapter,
                ..Self::failed("fixture", file)
            },
            _ => Self {
                adapter,
                step,
                reason,
            },
        }
    }
}
#[cfg(all(test, feature = "test-receipts"))]
#[test]
fn a_file_that_did_not_open_explains_only_the_surfaces_own_error() {
    let read = |lines, file| {
        let Report {
            adapter,
            step,
            reason,
        } = Report::read(lines, file);
        [adapter, step, reason].join("/")
    };
    let refused = "GPU\nfirst-frame\nrefused";
    assert_eq!(read(refused, None), "GPU/first-frame/refused");
    assert_eq!(read(refused, Some("denied")), "GPU/fixture/denied");
    let fault = "GPU\nlater-frame\ngpu-fault";
    assert_eq!(read(fault, Some("denied")), "GPU/later-frame/gpu-fault");
    assert_eq!(read("GPU\n\n", Some("denied")), "GPU//");
}

pub trait Output {
    /// Called when the surface has opened, and again before its failure.
    #[cfg(feature = "test-receipts")]
    fn report(&self, _report: Report) {}
    fn name(&self) -> &str;
    /// Where a game keeps its save.
    fn folder(&self) -> Option<&Path> {
        None
    }
    fn say(&self, said: Said);
    fn picture(&self, width: u32, height: u32, rgba: &[u8]);
    fn describe(&self, text: String);
    /// The left edge, the top and the height of the text cursor in points.
    fn caret(&self, place: [f32; 3]);
}
/// The most messages that wait in either direction, and the bytes of those from the app.
const MESSAGES: usize = 64;
const MESSAGE_BYTES: usize = 65_536;
/// Beyond this many inputs a busy surface misses moves, but no press, key or message.
const INPUTS: usize = 1024;

pub const HOVER: u8 = 4;

#[derive(Debug)]
pub enum Input {
    Args(Vec<u8>),
    Message(String),
    Key(Key),
    /// The text that an input method has yet to commit.
    Draft(String),
    /// The input method selected one clause, in UTF-16 units.
    Marked(String, [u32; 2]),
    /// Ends the draft and inserts this text.
    Commit(String),
    Point(Point),
    #[cfg(feature = "surface-models")]
    Model(Model),
    Focus(bool),
    Show(bool),
}
impl Input {
    fn passing(&self) -> bool {
        matches!(self, Self::Point(p) if p.phase == 1 || p.phase == HOVER)
    }
}

/// The size in pixels, and the pixels of a point.
type Size = ([u32; 2], f32);

#[cfg(feature = "surface-snapshots")]
#[derive(Clone)]
pub struct Snapshot {
    pub size: [u32; 2],
    pub rgba: Arc<[u8]>,
}

#[cfg(feature = "surface-snapshots")]
#[derive(Default)]
struct Reads {
    latest: Option<Snapshot>,
    pending: VecDeque<std::sync::mpsc::Sender<Snapshot>>,
    drawing: usize,
}

#[derive(Default)]
struct State {
    #[cfg(feature = "surface-snapshots")]
    reads: Reads,
    inputs: VecDeque<(u64, Input)>,
    messages: (usize, usize),
    size: Option<Size>,
    period: u64,
    asked: bool,
    closed: bool,
    /// The window has yet to paint the last picture.
    unpainted: bool,
    /// When the surface draws again by itself. It is due while it has a turn.
    #[cfg(any(test, feature = "surface-rest"))]
    due: Option<u64>,
    /// Messages that the app has yet to hear.
    said: usize,
    /// Why the last file that the surface asked for did not open.
    #[cfg(feature = "test-receipts")]
    file: Option<&'static str>,
}

#[cfg(feature = "app-surfaces")]
pub enum FileError {
    Denied,
    Unavailable,
}
#[cfg(feature = "app-surfaces")]
pub type OpenFile = Arc<dyn Fn(&str) -> Result<std::fs::File, FileError> + Send + Sync>;

/// What the window and the surface's thread pass each other.
pub struct Inbox {
    #[cfg(feature = "app-surfaces")]
    pub open_file: Option<OpenFile>,
    origin: std::time::Instant,
    state: Mutex<State>,
    changed: Condvar,
}

/// The place of a message among those that the app has yet to hear.
struct Place(Arc<Inbox>);
impl Drop for Place {
    fn drop(&mut self) {
        self.0.change(|state| {
            // More can wait in the surface when no place was left.
            state.asked |= state.said == MESSAGES;
            state.said -= 1;
        });
    }
}

struct Turn {
    inputs: VecDeque<(u64, Input)>,
    /// Set when the surface can draw.
    draw: Option<(Size, u64)>,
}

impl Default for Inbox {
    fn default() -> Self {
        Self {
            #[cfg(feature = "app-surfaces")]
            open_file: None,
            origin: std::time::Instant::now(),
            state: Mutex::default(),
            changed: Condvar::new(),
        }
    }
}

impl Inbox {
    fn now(&self) -> u64 {
        self.origin.elapsed().as_nanos() as u64
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn change<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        let value = change(&mut self.state());
        self.changed.notify_one();
        value
    }
    pub fn message(self: &Arc<Self>, text: String) -> Message {
        self.state().said += 1;
        Message {
            text,
            _place: Place(self.clone()),
        }
    }

    /// Queue after sending the arguments. A suspended or ended surface disconnects the reader.
    #[cfg(feature = "surface-snapshots")]
    pub fn snapshot(&self) -> Option<std::sync::mpsc::Receiver<Snapshot>> {
        self.change(|state| {
            if state.closed || state.size.is_none() || state.reads.pending.len() >= MESSAGES {
                return None;
            }
            let (send, recv) = std::sync::mpsc::channel();
            state.reads.pending.push_back(send);
            state.asked = true;
            Some(recv)
        })
    }

    pub fn wake(&self) {
        self.change(|state| state.asked = true);
    }
    pub fn close(&self) {
        self.change(|state| {
            state.closed = true;
            #[cfg(feature = "surface-snapshots")]
            {
                state.reads = Reads::default();
            }
            state.inputs.clear();
        });
    }
    #[cfg(all(feature = "app-surfaces", feature = "test-receipts"))]
    pub fn asked_file(&self, error: Option<&FileError>) {
        self.state().file = error.map(|error| match error {
            FileError::Denied => "denied",
            FileError::Unavailable => "unavailable",
        });
    }
    pub fn closed(&self) -> bool {
        self.state().closed
    }
    /// Whether the window shows what the surface draws for all that it was passed, and the
    /// surface asked for no picture within the next frame.
    #[cfg(any(test, feature = "surface-rest"))]
    pub fn resting(&self) -> bool {
        let state = self.state();
        // The period is zero until the window has painted a picture.
        let soon = self.now() + state.period.max(16_666_667);
        !(state.asked || state.unpainted)
            && state.inputs.is_empty()
            && state.due.is_none_or(|due| due > soon)
    }
    pub fn push(&self, input: Input) {
        self.change(|state| {
            if state.closed {
                return;
            }
            if let Input::Message(text) = &input {
                let (count, bytes) = (state.messages.0 + 1, state.messages.1 + text.len());
                if count > MESSAGES || bytes > MESSAGE_BYTES {
                    eprintln!("exact: The surface is busy and misses a message of postMessage.");
                    return;
                }
                state.messages = (count, bytes);
            }
            if state.inputs.len() < INPUTS || !input.passing() {
                state.inputs.push_back((self.now(), input));
            }
        });
    }
    pub fn suspend(&self) {
        if self.state().size.is_some() {
            self.change(|state| {
                state.size = None;
                #[cfg(feature = "surface-snapshots")]
                {
                    state.reads.pending.clear();
                    state.reads.drawing = 0;
                }
            });
        }
    }
    pub fn resize(&self, size: Size) {
        if self.state().size != Some(size) {
            self.change(|state| (state.size, state.asked) = (Some(size), true));
        }
    }
    /// The window has painted the last picture, or will not.
    pub fn painted(&self, period: u64) {
        self.change(|state| (state.unpainted, state.period) = (false, period));
    }

    /// Sleeps until there is something to do, or until `due` when the surface can draw then.
    fn wait(&self, due: Option<u64>) -> Option<Turn> {
        let mut state = self.state();
        #[cfg(any(test, feature = "surface-rest"))]
        {
            state.due = due;
        }
        loop {
            if state.closed {
                return None;
            }
            let can = state.size.filter(|_| !state.unpainted);
            let left = due.map(|due| due.saturating_sub(self.now()));
            let draws = can.is_some() && (state.asked || left == Some(0));
            if draws || !state.inputs.is_empty() {
                let inputs = std::mem::take(&mut state.inputs);
                state.messages = (0, 0);
                #[cfg(any(test, feature = "surface-rest"))]
                {
                    state.due = Some(0);
                }
                // Whatever came in can ask for a draw.
                state.asked = can.is_none();
                // A read queued during this draw belongs to a later turn.
                #[cfg(feature = "surface-snapshots")]
                if can.is_some() {
                    state.reads.drawing = state.reads.pending.len();
                }
                let draw = can.map(|size| (size, state.period));
                return Some(Turn { inputs, draw });
            }
            state = match left.filter(|_| can.is_some()) {
                Some(left) => {
                    let wait = Duration::from_nanos(left);
                    let woken = self.changed.wait_timeout(state, wait);
                    woken.unwrap_or_else(PoisonError::into_inner).0
                }
                None => {
                    let woken = self.changed.wait(state);
                    woken.unwrap_or_else(PoisonError::into_inner)
                }
            };
        }
    }
}

#[cfg(feature = "surface-snapshots")]
impl Inbox {
    fn complete(&self, size: [u32; 2], picture: Option<Arc<[u8]>>) {
        let fresh = picture.map(|rgba| Snapshot { size, rgba });
        let mut state = self.state();
        let reads = &mut state.reads;
        if fresh.is_some() || reads.latest.as_ref().is_some_and(|last| last.size != size) {
            reads.latest = fresh;
        }
        for send in reads.pending.drain(..std::mem::take(&mut reads.drawing)) {
            if let Some(last) = &reads.latest {
                let _ = send.send(last.clone());
            }
        }
    }
}

pub struct Message {
    pub text: String,
    _place: Place,
}
#[cfg(all(test, feature = "origin"))]
impl Message {
    pub fn new(text: &str) -> Self {
        Arc::<Inbox>::default().message(text.into())
    }
}

/// Drives the app's surface until it fails or the window closes it.
///
/// # Safety
/// A successful `sha` must identify `file` as the app's library built for this interface.
pub unsafe fn run(
    file: &Path,
    sha: impl FnOnce() -> Result<(), String>,
    inbox: Arc<Inbox>,
    out: impl Output,
) {
    let ended = draw(file, sha, &inbox, &out);
    inbox.close();
    if let Err(why) = ended {
        out.say(Said::Failed(why));
    }
}

/// Draws until the window closes `inbox`, or answers why the surface ended before.
fn draw(
    file: &Path,
    sha: impl FnOnce() -> Result<(), String>,
    inbox: &Arc<Inbox>,
    out: &impl Output,
) -> Result<(), String> {
    let opened = sha().and_then(|()| Session::open(file, out.name(), inbox.clone()));
    #[cfg(feature = "test-receipts")]
    let opened = opened.inspect_err(|_| out.report(Report::failed("module", "load")));
    let mut session = opened?;
    if let Some(folder) = out.folder() {
        session.pass(0, Text::Folder, folder.as_os_str().as_encoded_bytes());
    }
    #[cfg(feature = "test-receipts")]
    out.report(Report {
        adapter: session.report(None).adapter,
        ..Report::default()
    });
    #[cfg(feature = "surface-models")]
    let mut models = model::Waiting::default();
    let mut due = Some(0);
    while let Some(turn) = inbox.wait(due) {
        for (at, input) in turn.inputs {
            match input {
                Input::Args(args) => session.pass(at, Text::Args, &args),
                Input::Message(text) => session.pass(at, Text::Message, text.as_bytes()),
                Input::Key(key) => session.key(at, key),
                Input::Draft(text) => session.pass(at, Text::Draft, text.as_bytes()),
                Input::Marked(text, [start, end]) => {
                    let mut bytes = Vec::with_capacity(8 + text.len());
                    bytes.extend(start.to_le_bytes());
                    bytes.extend(end.to_le_bytes());
                    bytes.extend(text.as_bytes());
                    session.pass(at, Text::Marked, &bytes);
                }
                Input::Commit(text) => session.pass(at, Text::Commit, text.as_bytes()),
                Input::Point(point) => session.point(at, point),
                #[cfg(feature = "surface-models")]
                Input::Model(model) => models.pass(&mut session, model),
                Input::Focus(focused) => session.focus(at, focused),
                Input::Show(shown) => session.show(at, shown),
            }
        }
        #[cfg(feature = "surface-snapshots")]
        let mut completed = None;
        if let Some((([w, h], scale), period)) = turn.draw {
            let began = inbox.now();
            let (picture, again) = session.frame([w, h], scale, began, period);
            #[cfg(feature = "surface-snapshots")]
            {
                completed = Some(([w, h], picture.map(Arc::<[u8]>::from)));
            }
            due = match again {
                Again::Rest => None,
                Again::At(at) => Some(at),
                // After a picture, the paint of it is the next update.
                Again::Frame if picture.is_some() => Some(0),
                Again::Frame => Some(began + period),
            };
            if let Some(rgba) = picture {
                inbox.state().unpainted = true;
                out.picture(w, h, rgba);
            }
        }
        tell(|kind| session.take(kind), out);
        #[cfg(feature = "surface-models")]
        models.hear(|kind| session.take(kind))?;
        let ended = messages(inbox, |kind| session.take(kind), |said| out.say(said));
        #[cfg(feature = "test-receipts")]
        if ended.is_err() {
            let file = inbox.state().file;
            out.report(session.report(file));
        }
        ended?;
        #[cfg(feature = "surface-snapshots")]
        if let Some((size, picture)) = completed {
            inbox.complete(size, picture);
        }
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn a_surface_rests_once_the_window_shows_its_last_arguments() {
    let inbox = Inbox::default();
    inbox.push(Input::Args(vec![40]));
    assert!(!inbox.resting());
    inbox.resize(([1, 1], 1.));
    assert!(inbox.wait(None).unwrap().draw.is_some());
    // The turn took the arguments and has yet to draw them.
    assert!(!inbox.resting());
    inbox.state().unpainted = true;
    inbox.state().due = None;
    assert!(!inbox.resting());
    inbox.painted(1);
    assert!(inbox.resting());
    inbox.push(Input::Args(vec![75]));
    assert!(!inbox.resting());
}

#[cfg(test)]
#[test]
fn a_surface_with_a_picture_due_within_a_frame_does_not_rest() {
    let rests = |due| {
        let inbox = Inbox::default();
        inbox.painted(16_666_667);
        // The surface's thread returns from its wait at once.
        inbox.close();
        assert!(inbox.wait(due).is_none());
        inbox.resting()
    };
    assert!(rests(None));
    assert!(rests(Some(u64::MAX)));
    for due in [0, 10_000_000] {
        assert!(!rests(Some(due)));
    }
    // One that has yet to show its first picture.
    let inbox = Inbox::default();
    inbox.close();
    assert!(inbox.wait(Some(inbox.now() + 10_000_000)).is_none());
    assert!(!inbox.resting());
}

impl Inbox {
    /// Take pending input when driving a canvas without a device.
    pub fn inputs(&self) -> Vec<Input> {
        let mut state = self.state();
        state.messages = (0, 0);
        state.inputs.drain(..).map(|(_, input)| input).collect()
    }
}

#[cfg(all(test, feature = "surface-snapshots"))]
#[test]
fn snapshot_waits_for_the_draw_after_arguments_even_with_a_picture_in_flight() {
    let inbox = Inbox::default();
    inbox.resize(([1, 1], 2.));
    assert!(inbox.wait(None).unwrap().draw.is_some());
    inbox.push(Input::Args(vec![75]));
    let read = inbox.snapshot().unwrap();
    inbox.state().unpainted = true;
    inbox.complete([1, 1], Some([40, 0, 0, 255].into()));
    assert!(matches!(
        read.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty)
    ));
    let blocked = inbox.wait(None).unwrap();
    assert!(matches!(blocked.inputs[0].1, Input::Args(_)));
    assert!(blocked.draw.is_none());
    inbox.painted(1);
    assert!(inbox.wait(None).unwrap().draw.is_some());
    inbox.complete([1, 1], Some([75, 0, 0, 255].into()));
    let fresh = read.try_recv().unwrap();
    assert_eq!(&*fresh.rgba, &[75, 0, 0, 255]);
    inbox.painted(1);
    let idle = inbox.snapshot().unwrap();
    assert!(inbox.wait(None).unwrap().draw.is_some());
    inbox.complete([1, 1], None);
    assert!(Arc::ptr_eq(&fresh.rgba, &idle.try_recv().unwrap().rgba));
    let hidden = inbox.snapshot().unwrap();
    inbox.suspend();
    assert!(inbox.snapshot().is_none());
    assert!(matches!(
        hidden.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected)
    ));
}

fn tell(mut take: impl FnMut(Told) -> Option<String>, out: &impl Output) {
    if let Some(record) = take(Told::Record) {
        out.say(Said::Record(record));
    }
    if let Some(text) = take(Told::Description) {
        out.describe(text);
    }
    if let Some(text) = take(Told::Caret) {
        let mut numbers = text.split(' ').filter_map(|number| number.parse().ok());
        out.caret([(); 3].map(|()| numbers.next().unwrap_or_default()));
    }
}
#[cfg(test)]
#[test]
fn the_window_hears_where_the_text_cursor_is() {
    struct Window(std::cell::Cell<[f32; 3]>);
    impl Output for Window {
        fn name(&self) -> &str {
            "typed"
        }
        fn say(&self, _: Said) {}
        fn picture(&self, _: u32, _: u32, _: &[u8]) {}
        fn describe(&self, _: String) {}
        fn caret(&self, place: [f32; 3]) {
            self.0.set(place);
        }
    }
    let window = Window(Default::default());
    let mut told = Some("40 30.5 20".into());
    tell(
        |kind| told.take_if(|_| matches!(kind, Told::Caret)),
        &window,
    );
    assert_eq!(window.0.get(), [40., 30.5, 20.]);
}

fn messages(
    inbox: &Arc<Inbox>,
    mut take: impl FnMut(Told) -> Option<String>,
    mut say: impl FnMut(Said),
) -> Result<(), String> {
    while inbox.state().said < MESSAGES {
        let Some(text) = take(Told::Message) else {
            break;
        };
        say(Said::Message(inbox.message(text)));
    }
    take(Told::Error).map_or(Ok(()), Err)
}
#[cfg(all(test, feature = "surface-snapshots"))]
#[test]
fn failed_draw_with_full_queue_cannot_reuse_pixels() {
    let inbox = Arc::new(Inbox::default());
    inbox.resize(([1, 1], 1.));
    inbox.wait(None).unwrap();
    inbox.complete([1, 1], Some([1, 2, 3, 255].into()));
    let read = inbox.snapshot().unwrap();
    inbox.wait(None).unwrap();
    let _held: Vec<_> = (0..MESSAGES)
        .map(|_| inbox.message("queued".into()))
        .collect();
    let result = messages(
        &inbox,
        |kind| matches!(kind, Told::Error).then(|| "failed".into()),
        |_| panic!(),
    );
    if result.is_ok() {
        inbox.complete([1, 1], None);
    }
    inbox.close();
    assert!(read.try_recv().is_err());
    assert_eq!(result.unwrap_err(), "failed");
}
