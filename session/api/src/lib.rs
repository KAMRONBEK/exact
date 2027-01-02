//! The records a client and a resident session exchange (LLP 1172.025 A2): one request,
//! one reply, each one line of JSON on a byte stream. Nothing here names the carrier. The
//! first is a Unix domain socket; a session on another machine is the same records over
//! another stream. Every reply carries the checkpoint the session stood at after it.
#![forbid(unsafe_code)]
mod handles;
pub use exact_session_host::selection;
pub use handles::*;
mod record;
use exact_engine_api::{
    Acknowledgement, Answered, CapabilityInfo, Event, Question, Reply as Completion, Revision,
    TestClock, Ticket, Turn, Verdict, Viewport, Work,
};
pub use record::*;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::io::{self, BufRead};

/// A request on one connection. `seq` is one more than the connection's last; any other is
/// refused unread, so a carrier that reorders or repeats is caught where it happens.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub seq: u64,
    pub op: Op,
}

/// One operation on the virtual MIDI ports of an authored test.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TestMidi {
    /// Set the named facts and keep the others.
    Prefer {
        state: Option<String>,
        inputs: Option<Vec<String>>,
        outputs: Option<Vec<String>>,
    },
    /// Messages from an input, in order. Each time is ms from now, from -50 to 0.
    Receive {
        input: String,
        packets: Vec<(f64, Vec<u8>)>,
    },
    /// Whether a message is queued for an output, at session ms `at` if given.
    Sent {
        output: String,
        data: Vec<u8>,
        at: Option<f64>,
    },
}
/// A scalar observation or an authored literal. A read reports only list
/// emptiness. A comparison sends its literal to the session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestValue {
    Number(f64),
    Text(String),
    Bool(bool),
    None,
    EmptyList,
    NonemptyList,
    Some(Box<TestValue>),
    List(Vec<TestValue>),
    /// The path is valid but its value is absent, for example an item in an empty list.
    Unavailable(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestComparison {
    Equal(TestValue),
    NotEqual(TestValue),
    SameAs(String),
    DifferentFrom(String),
    Sent(TestValue),
    In(Vec<TestValue>),
    AtLeast(f64),
    AtMost(f64),
}

/// One failed reply. Retries have distinct tickets even when the message repeats.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestFailure {
    pub ticket: Ticket,
    pub target: String,
    pub send: bool,
    pub message: String,
}

/// A drag assertion reads data or an export name. File bytes stay with the host.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DragFormat {
    Value(String, String),
    File(String, String),
}

/// How a test turns the device, counted in counterclockwise quarter turns.
/// A square viewport has no long axis, so its split turns with the safe edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestOrientation {
    Portrait = 0,
    #[default]
    LandscapeLeft = 1,
    PortraitUpsideDown = 2,
    LandscapeRight = 3,
}

impl TestOrientation {
    pub fn landscape(self) -> bool {
        matches!(self, Self::LandscapeLeft | Self::LandscapeRight)
    }

    pub fn columns(self, size: Viewport) -> bool {
        size.width > size.height || (size.width == size.height && self.landscape())
    }
}

/// The engine's methods (LLP 1172.005), one each, then what the session adds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Selection {
        host: Option<String>,
        query: selection::Query,
    },
    StyleTrace {
        target: String,
        property: String,
    },
    Design,
    PublishedSite(String),
    Selected {
        expected: selection::PresentedNode,
        property: Option<String>,
    },
    Studio {
        op: exact_studio_api::Op,
        bounds: Option<exact_studio_api::Bounds>,
    },
    Post(Event),
    Run,
    Sync(Question),
    /// The committed values of these root state paths, in the persisted text form.
    State(exact_session_host::StateRead),
    /// Only available in an authored test session.
    TestValue(String),
    /// Keep replies pending through the next sequence of authored inputs.
    TestBurst,
    TestSend {
        slot: String,
        defer: bool,
    },
    /// Keep matching replies pending.
    TestDefer(ReplySelector),
    /// Deliver the oldest `times` replies the selector holds, or all and end its deferral.
    TestRelease {
        selector: ReplySelector,
        times: Option<u32>,
    },
    TestDismissBrowser,
    /// What a finger does that lands on this node and moves this far.
    TestPointerMount {
        node: u32,
        by: [f64; 2],
    },
    /// `Accepted` if a drag of this node moves a list row, `AppRefused` if it needs a host.
    TestGrip(u32),
    /// Whether a person can ask for the menu of this node there, before and after the test has
    /// `scrolled` to the node.
    TestMenu {
        node: u32,
        at: exact_engine_api::MenuAt,
        scrolled: bool,
    },
    /// The generation of a mounted view that listens for this event.
    TestViewMount {
        node: u32,
        event: String,
    },
    TestPreference {
        name: String,
        value: String,
    },
    /// Read the next deadline and any held replies without advancing the test clock.
    TestDeadline,
    /// Advance through the next release or the end of the authored interval.
    TestClock(TestClock),
    TestMidi(TestMidi),
    TestSound {
        src: String,
        at: Option<f64>,
        gain: Option<f64>,
        ends: Option<f64>,
        rate: Option<f64>,
        pan: Option<f64>,
        by: Option<String>,
    },
    /// Post a tool call, then check its derives once the driver has settled its replies.
    TestTool {
        name: String,
        arguments: String,
    },
    TestToolResult {
        name: String,
        failed: bool,
        returns: Option<String>,
    },
    /// Match one committed value without exporting its contents.
    TestMatches {
        path: String,
        comparison: TestComparison,
    },
    /// Take failed resource and send deliveries since the preceding authored assertion read.
    TestFailures,
    Screen,
    /// Mounted image nodes for a verifier replay. The core revision carries them as boxes.
    ImageNodes,
    /// Read the requested test IDs and dimensions from one settled hostless scene.
    Layout(Vec<(String, String)>),
    /// The controls with this accessible name that a person could press in the settled
    /// hostless scene, in reading order.
    Named(String),
    /// The actions that assistive technology offers on this node in the settled hostless scene.
    ElementActions(u32),
    TestName(String),
    TestFocus(String),
    DragOffer(String),
    Show(Option<String>),
    /// Deliver a completion through the capability it answers, as the work named it.
    Answer {
        capability: CapabilityInfo,
        reply: Completion,
    },
    /// Deliver a completion and return its commit refusal cause with the verdict.
    AnswerReport {
        capability: CapabilityInfo,
        reply: Completion,
    },
    TakeWork,
    TakeCancelled,
    TakeRevision,
    Resize(Viewport),
    /// Set the authored size and optional top, right, bottom and left insets.
    /// A fold may supply the hinge start and gap along the long axis.
    /// Older calls without orientation split square windows into columns.
    TestViewport(
        Viewport,
        Option<[f32; 4]>,
        #[serde(default)] bool,
        #[serde(default)] Option<[f32; 2]>,
        #[serde(default)] TestOrientation,
    ),
    Acknowledge(Acknowledgement),
    Refuse(Acknowledgement),
    Open(String),
    StartOpen {
        host: String,
        url: String,
    },
    /// A distinct request keeps an older session from ignoring a live clock flag.
    StartLiveOpen {
        host: String,
        url: String,
    },
    /// Hold an app that another process opened, until that client's connection ends.
    Attach(Attach),
    WaitHandle {
        handle: String,
        within_ms: u64,
    },
    Handles,
    /// Whether the session runs the program at `path`, and so walks as its caller would.
    VerifierExecutable {
        path: std::path::PathBuf,
    },
    /// Walk the session's app from launch with no host (LLP 1172.025 A8), to `depth` inputs
    /// after each open and `states` states (the walk's own bound where none), on a worker of
    /// its own: a handle at once, whose verdict is the receipt.
    StartVerify(VerifyRequest),
    Url,
    Turns(u64),
    /// Read the engine position without transferring turn records.
    Progress,
    /// [`Op::Progress`] of an engine that starts as this platform if none has started. The
    /// answer names the platform of an engine that already runs.
    RunAs(String),
    /// Report the effects of turns from this index. The delivery report already
    /// accounts for a refused commit on the named reply.
    Effects {
        from: u64,
        reply: Option<Ticket>,
    },
    /// Post one input and run it, before the session takes another request: the posted
    /// verdict when it is not `Queued`, else the turn's.
    Input(Event),
    /// Dispatch text to the current eligible field with this test id.
    Type {
        test_id: String,
        text: String,
    },
    /// Released work not yet answered or cancelled.
    Outstanding,
    /// Refused when `within_ms` is over [`LONGEST_WAIT_MS`]. With a host, evaluated over
    /// that host's answers instead of the engine.
    Wait {
        until: Until,
        within_ms: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host: Option<String>,
    },
    /// Replace the engine with a fresh one replayed to this checkpoint.
    Reopen(String),
    /// The value `property` resolves to on the first node with this test id, read from the
    /// engine's resolved scene without presenting it, so the read moves nothing.
    Style {
        test_id: String,
        property: String,
    },
    /// A typed edit on the session's own engine (LLP 1172.025 A2a): checked, written to the
    /// app's source, and taken by building the edited app and replaying the journal.
    SetStyle {
        test_id: String,
        property: String,
        value: exact_session_host::StyleChange,
    },
    /// A checked style edit with a receipt for its authored range.
    EditStyle {
        host: Option<String>,
        test_id: Option<String>,
        property: String,
        value: exact_session_host::StyleChange,
        expect: Option<String>,
    },
    EditToken {
        name: String,
        value: String,
    },
    /// A checked token edit with a receipt on a named carrier.
    EditHostToken {
        host: String,
        name: String,
        value: String,
        range: Option<exact_session_host::DialRange>,
    },
    /// Take back the next accepted source edit on this web host.
    UndoHost {
        host: String,
        expect: Option<String>,
    },
    /// One record for the host the session holds by this name, as `exact-session-host`
    /// writes it. That crate names this one's records, so this one carries its records as
    /// JSON; the session reads them back as that crate's types (LLP 1172.025 A2a). A close
    /// ends that host alone, and the session forgets it: the next record launches it again.
    Host {
        host: String,
        record: serde_json::Value,
    },
    /// List outstanding requests only if this host accepts the upcoming verb.
    /// The session checks the input again when it arrives.
    RequestsBefore {
        host: String,
        verb: String,
    },
    /// Relaunch the named host and replay its journal to this checkpoint.
    ReopenHost {
        host: String,
        checkpoint: String,
    },
    /// End the session: close every host it holds, then remove its socket and directory.
    Close,
    /// Read the record of these turns (LLP 1172.025 A3); moves no checkpoint.
    Record(Range),
    /// Answer for a request ticket (`<n>`, or `<session>/<n>`) or a state path, from the
    /// record; moves no checkpoint.
    Why(String),
    /// Every app call the engine released (LLP 1172.005 E20), and how each settled.
    Calls,
    /// Every node of the current scene these plan sites made; moves no checkpoint.
    Mounted(Vec<u64>),
    MountedAt(exact_session_host::SourcePosition),
    /// Resolve a source coordinate only in the named mounted publication.
    MountedAtRevision {
        place: exact_session_host::SourcePosition,
        source_revision: String,
    },
}
/// A running app that a client offers to the session as a host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attach {
    pub host: String,
    /// Where the app listens. `None` for a build that has no listener.
    pub socket: Option<std::path::PathBuf>,
    /// The process that opened the app. It alone can change what it attached.
    pub owner: u32,
    /// Whether the person lets clients act in the app.
    pub input: bool,
}
/// Why no command reaches the app of [`Attach`] without a socket, and what to use instead.
pub const NO_LISTENER: &str = "This build has no listener, because the app uses something that the prebuilt host of `exact dev` lacks. Use the app by hand and run `xcrun simctl io booted screenshot screen.png` for a picture of it. For commands that read and press, run `exact open web /`, then `exact show web` and `exact press web`.";
/// The longest bound a wait takes: a day.
pub const LONGEST_WAIT_MS: u64 = 86_400_000;
/// What a wait waits for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Until {
    /// A compiler-checked boolean expression, followed by comparison operands if any, and
    /// the root state paths they read: the host answers those, the session evaluates.
    State {
        expression: String,
        plan: Vec<u8>,
        names: Vec<String>,
        read: exact_session_host::StateRead,
    },
    /// Release startup replies and wait for all app calls without advancing time.
    TestData,
    /// Compare a committed leaf in an authored hostless test.
    TestState { path: String, expected: TestValue },
    /// The last produced revision at admission, or a named revision.
    Presented(Option<u64>),
    /// A text node or field under the first node with this test id shows exactly `text`.
    Shows { test_id: String, text: String },
    /// The work is answered or cancelled.
    Settled(Ticket),
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Reply {
    pub seq: u64,
    /// `<turns>.<digest>`: the journal's turns that moved the session (a refused input moves
    /// nothing), and their digest.
    pub checkpoint: String,
    pub result: Result<Answer, Refused>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DeliveryReport {
    pub verdict: Verdict,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Progress {
    /// Selections can advance a checkpoint without advancing this index.
    pub next_turn: u64,
    pub now_ms: f64,
    /// The clamped position if the last turn scrolled.
    pub position: Option<exact_engine_api::ScrollPosition>,
    /// The platform whose files the engine runs. An older session does not say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Effects {
    pub progress: Progress,
    pub url: String,
    pub released: Vec<Work<CapabilityInfo>>,
    pub cancelled: Vec<Ticket>,
}

/// Why an authored test has no measurement.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unmeasured {
    /// The app gives the box no such measurement now.
    Absent(String),
    /// The test ignores a construct that can change it, so only a host can answer.
    Unknown(String),
}

/// One answer per op; a sync's refusal and a posted verdict are both `Verdict`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    VerifierExecutable(bool),
    Selection(Result<selection::Selection, String>),
    Studio(Result<exact_studio_api::Said, exact_studio_api::Refused>),
    StyleTrace(Result<exact_style_api::StyleTrace, String>),
    Design(String),
    Selected(Result<exact_session_host::Answered, String>),
    PublishedSite(Result<(String, exact_engine_api::Site, String), String>),
    State(Result<Vec<String>, String>),
    TestValue(Result<TestValue, String>),
    TestDeadline(Result<TestSchedule, String>),
    TestClock(Result<Option<TestClock>, String>),
    TestMatches(Result<(), String>),
    TestSound(Result<bool, String>),
    TestMidi(Result<bool, String>),
    TestFailures(Result<Vec<TestFailure>, String>),
    Screen(Result<Vec<String>, String>),
    ImageNodes(Vec<u32>),
    Layout(Result<Vec<f64>, Unmeasured>),
    Named(Result<Vec<u32>, String>),
    /// Each action's name, the button that it presses and whether that button is disabled.
    ElementActions(Result<Vec<(String, u32, bool)>, String>),
    TestName(Result<String, String>),
    TestFocus(Result<bool, String>),
    TestPointerMount(Option<u32>),
    /// `false` if the input itself refuses the node, so that the test does not scroll to it.
    TestMenu(Result<bool, Unmeasured>),
    TestScrollBlocked {
        node: u32,
        role: String,
    },
    /// The finger moves an element with `pan`.
    TestPans,
    /// The finger scrolls the node this far, along the axes that the node scrolls.
    TestScrollPort {
        horizontal: bool,
        by: [f64; 2],
    },
    TestViewMount(Result<u32, String>),
    DragOffer(Result<Vec<DragFormat>, String>),
    Shown(Result<Option<(Vec<String>, selection::Selection)>, String>),
    Attached,
    Handle(WorkHandle),
    Handles(Vec<WorkHandle>),
    OpenDone(OpenVerdict),
    Verdict(Verdict),
    DeliveryReport(DeliveryReport),
    /// Whether the field that accepted text was secure, or no eligible field matched.
    Typed(Option<bool>),
    Answered(Answered),
    Work(Vec<Work<CapabilityInfo>>),
    Tickets(Vec<Ticket>),
    Revision(Result<Option<Box<Published>>, String>),
    Opened(Result<String, Unrouted>),
    Url(String),
    /// A scoped reopen reports whether it verified any recorded text at this checkpoint.
    ReopenedHost {
        url: String,
        text_verified: bool,
    },
    Turns(Vec<Turn>),
    Progress(Progress),
    Effects(Result<Effects, (u64, Verdict, Commit)>),
    /// What satisfied a wait: the texts shown, or how the work settled.
    Held(String),
    /// A host's answer to `Op::Host`, as `exact-session-host` writes it.
    Host(serde_json::Value),
    /// The changed lines and journal id of an edit a host took.
    Edited {
        diff: Vec<String>,
        design: String,
        host: serde_json::Value,
        edit: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<EditPlace>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undid: Option<String>,
    },
    /// The legacy `Op::SetStyle` answer, with the source's changed lines.
    StyleSet(Result<Vec<String>, EditRefused>),
    /// The authored edit receipt from `Op::EditStyle` on the session's own engine.
    StyleEdited(Result<EditedStyle, Box<exact_session_host::Diagnostic>>),
    TokenEdited {
        diff: Vec<String>,
        design: String,
        edit: String,
    },
    /// `#rrggbbaa` for a colour, or none where no node has the test id or it sets none; a
    /// property the session does not read is refused with the one it does.
    Style(Result<Option<String>, String>),
    /// Each host a close ended, by name, with its answer to the close as
    /// `exact-session-host` writes it.
    Closed(Vec<(String, serde_json::Value)>),
    /// A close that ended the session with edits the app took and its origin collection
    /// did not save, a served reply not known stored, or a store that refused its close:
    /// the hosts it ended, as [`Answer::Closed`] names them, and what the end left. A
    /// session sends it only when `ended.unsaved` or `ended.unstored_replies` is over 0, or
    /// `ended.store_close` is set.
    Unsaved {
        hosts: Vec<(String, serde_json::Value)>,
        ended: Ended,
    },
    Record(Vec<Recorded>),
    /// The answer, or why the record cannot give one, naming what `why` answers.
    Why(Result<Box<Why>, String>),
    Calls(Vec<Called>),
    Mounted(Vec<exact_engine_api::Mounted>),
    Located(Option<exact_session_host::Located>),
}

/// An app call the session's carrier was asked: its ticket, the resource or mutation it
/// answers, its source and arguments (as JSON), and how it settled: `outstanding`,
/// `answered`, `failed: <message>`, `refused: <cause>` or `cancelled`.
/// What a session's end left of the edits the app took: those it had taken when the end
/// began and its origin collection had not saved when it finished. An edit is taken when
/// the app admits it, whether or not it changed what the screen shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    /// Every such edit: `refused` and `unconfirmed` are parts of it, and the rest had no
    /// answer from the writer.
    pub unsaved: usize,
    /// Refused by the writer, or given back by it: during the end, or before it with a
    /// rollback no turn that stood had published when it began.
    pub refused: usize,
    /// Answered by a writer that could not confirm the outcome: they may be saved.
    pub unconfirmed: usize,
    /// How long the end waited for the writer, in milliseconds: 0 when it did not wait.
    pub within_ms: u64,
    /// Served replies not known stored when the end stopped: released and unanswered, or
    /// refused by the writer during the end. One whose commit finished while its answer was
    /// still on its way is counted too, as the end cannot tell it apart; the next launch
    /// shows what the store holds and asks the source again. A reply is not an edit the app
    /// took, so it is not part of `unsaved`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub unstored_replies: usize,
    /// The store's refusal of the writer's orderly close, when it refused: what the writer
    /// answered as saved stays saved, and the next launch recovers the store.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store_close: Option<String>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// The replies that a `defer fetch` or `defer call` in an authored test names.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ReplySelector {
    /// The URL prefix and optional method of an HTTP request.
    Fetch(String, Option<String>),
    /// The name of an app source or package operation.
    Call(String),
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TestSchedule {
    pub next: Option<exact_engine_api::Deadline>,
    pub held_sends: std::collections::BTreeMap<String, usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Called {
    pub ticket: Ticket,
    pub target: String,
    pub source: String,
    pub args: String,
    pub settled: String,
}

/// A typed edit refused before anything was written: `target` when no element writes the
/// test id or authors the property, else a value of the wrong type or an app that would not
/// compile.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditRefused {
    pub target: bool,
    pub message: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct EditedStyle {
    pub diff: Vec<String>,
    pub edit: String,
    pub place: EditPlace,
}

/// A range and spelling from before the source write, relative to the app directory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditPlace {
    pub file: String,
    pub start: usize,
    pub end: usize,
    pub was: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refused {
    pub code: Code,
    pub message: String,
}

impl Refused {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        let message = message.into();
        Self { code, message }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Code {
    /// The session has closed; nothing ran.
    Closed,
    OutOfOrder,
    /// The line is not a request, or a value in it is out of range.
    Malformed,
    UnknownCheckpoint,
    /// A replay differed from the journal; the engine was not replaced.
    NotReproduced,
    /// A wait's bound passed; the message names the last value seen.
    Missed,
    /// The session holds no host by that name, or its launcher failed; nothing ran.
    NoHost,
    /// A host is opening, or the handle does not belong to this session.
    Busy,
    /// The hostless engine could not start for this operation.
    Engine,
    /// A checked edit could not identify its declaration.
    EditRefused,
}

/// The id of a checkpoint: `turns` journal entries that moved the session, whose digest is
/// `digest`.
pub fn checkpoint(turns: u64, digest: u64) -> String {
    format!("{turns}.{digest:016x}")
}

pub fn parse_checkpoint(id: &str) -> Option<(u64, u64)> {
    let (turns, digest) = id.split_once('.')?;
    Some((turns.parse().ok()?, u64::from_str_radix(digest, 16).ok()?))
}

/// Write one record as one line.
pub fn send<T: Serialize>(to: &mut impl io::Write, record: &T) -> io::Result<()> {
    let mut line = serde_json::to_vec(record)?;
    line.push(b'\n');
    to.write_all(&line)?;
    to.flush()
}

/// Read one record; `Ok(None)` at the end of the stream.
pub fn receive<T: DeserializeOwned>(from: &mut impl BufRead) -> io::Result<Option<T>> {
    let mut line = Vec::new();
    if exact_session_host::read_reply(from, &mut line)? == 0 {
        return Ok(None);
    }
    Ok(Some(serde_json::from_slice(&line)?))
}

/// A published scene revision, as its records.
pub type Published = Revision;

pub use exact_session_host::Unrouted;
