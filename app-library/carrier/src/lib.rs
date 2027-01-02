//! Runs a library of an app's code on a thread of its own, in turns (LLP 1279 D1, LLP 1279.000 D3).
//!
//! The session asks calls and gives replies from any thread. The library's thread turns them into
//! batches of events, and starts the work that the library returns. No other thread enters the library.
mod batch;
mod net_ops;
mod opening;
mod picture;
pub use picture::{ImageDecoder, Picture};
mod service_ops;
mod table;

pub use exact_library_abi as abi;
use exact_plan::Value;
pub use net_ops::{
    is_write_http, HttpBodySpec, HttpOpenRequest, HttpResponseSpec, HttpStreamEvent,
    TransferEventWire, TransferReply, TransferRequest, WsConnectRequest, WsEventWire,
};
pub use service_ops::{
    refuse_unsupported_service, BgReply, BgRequest, ClockSample, FileChangeEvent, FileReply,
    FileRequest, LifeEvent, LifeTaskReply, MainClosure, PackageCallRequest, PackageEvent,
    PackageReply, PackageSubscribeRequest, SecretOptionsWire, SecretReply, SecretRequest,
    ServiceError, ServiceOp, ServiceReply, StreamEvent, StreamKind, StreamSample,
};
use std::{
    ffi::c_void,
    fmt,
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        mpsc::{channel, Sender},
        Arc,
    },
    thread::JoinHandle,
};
pub use table::Table;

/// A library that this carrier can run.
#[derive(Clone)]
pub struct Library {
    table: &'static abi::Library,
    exports: Vec<Export>,
}

/// A thing that a library offers. `digest` names its types.
#[derive(Clone, Debug, PartialEq)]
pub struct Export {
    pub function: bool,
    pub name: String,
    pub digest: String,
}

impl Library {
    /// # Safety
    /// `table` is what a library's `exact_library_<name>` returned.
    pub unsafe fn new(table: *const abi::Library) -> Result<Self, String> {
        if table.is_null() || !table.is_aligned() {
            return Err("the library gave no table".into());
        }
        // SAFETY: the caller's. Every version starts with these two fields.
        let (version, size) = unsafe { ((*table).version, (*table).size) };
        if (version, size as usize) != (abi::VERSION, size_of::<abi::Library>()) {
            return Err(format!(
                "the library has version {version} of the interface in {size} bytes, and this build of Exact has version {} in {} bytes",
                abi::VERSION,
                size_of::<abi::Library>(),
            ));
        }
        // SAFETY: the caller's; the version and the size are this crate's.
        let table = unsafe { &*table };
        let (data, length) = (table.exports.data, table.exports.length);
        if (length > 0 && data.is_null()) || length > isize::MAX as usize {
            return Err("the library gave no exports".into());
        }
        // SAFETY: the caller's.
        let exports = match length {
            0 => &[],
            _ => unsafe { std::slice::from_raw_parts(data, length) },
        };
        let exports = exports_of(exports).ok_or("the library's exports do not decode")?;
        let functions = exports.iter().filter(|export| export.function).count();
        let given = match table.functions.is_null() {
            true => 0,
            false => table.function_count,
        };
        if functions != given || !table.functions.is_aligned() {
            return Err(format!(
                "the library exports {functions} functions and gives {given}"
            ));
        }
        Ok(Self { table, exports })
    }

    pub fn sources(&self) -> impl Iterator<Item = &str> {
        let sources = self.exports.iter().filter(|export| !export.function);
        sources.map(|export| export.name.as_str())
    }

    /// All exports declared by this library (sources and direct functions, with type digests).
    pub fn exports(&self) -> &[Export] {
        &self.exports
    }

    /// Refuses a library that does not offer each of `taken` with the same types.
    pub fn offers(&self, taken: &[Export]) -> Result<(), String> {
        match taken.iter().find(|export| !self.exports.contains(export)) {
            Some(missing) => Err(format!("the library does not offer {missing:?}")),
            None => Ok(()),
        }
    }

    /// The address of a direct function, whose C type is the one that `digest` names.
    pub fn function(&self, name: &str, digest: &str) -> Option<*const c_void> {
        let mut functions = self.exports.iter().filter(|export| export.function);
        let at = functions.position(|export| export.name == name && export.digest == digest)?;
        // SAFETY: `new` checked that there is one address for each function in the exports.
        let address = unsafe { *self.table.functions.add(at) };
        (!address.is_null()).then_some(address)
    }

    /// Releases a nonzero work-view handle returned by this library.
    pub fn drop_view(&self) -> Option<unsafe extern "C" fn(u64)> {
        self.table.drop_view
    }
}

fn exports_of(bytes: &[u8]) -> Option<Vec<Export>> {
    let Value::List(exports) = Value::from_bytes(bytes).ok()? else {
        return None;
    };
    let one = |export: &Value| match export {
        Value::List(fields) => match &fields[..] {
            [Value::Number(kind), name, digest] => Some(Export {
                function: match *kind {
                    kind if kind == f64::from(abi::export::SOURCE) => false,
                    kind if kind == f64::from(abi::export::FUNCTION) => true,
                    _ => return None,
                },
                name: name.as_str()?.into(),
                digest: digest.as_str()?.into(),
            }),
            _ => None,
        },
        _ => None,
    };
    exports.iter().map(one).collect()
}

/// Why a call has no value.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// The app's own code said so.
    App { code: String, message: String },
    /// The library ended before it answered. The call sent no write.
    Unavailable(String),
    /// The library ended after the call had sent a write. The write may have happened, so
    /// nothing may repeat it.
    Unknown(String),
}

/// The value returned by a source call: either plan-encoded bytes or an IBSL v1 table shared
/// without a copy.
#[derive(Clone)]
pub enum AnswerValue {
    Bytes(Vec<u8>),
    Table(Table),
}

impl AnswerValue {
    pub fn bytes(&self) -> &[u8] {
        match self {
            Self::Bytes(bytes) => bytes,
            Self::Table(table) => table.bytes(),
        }
    }
}

/// The answer to a call: plan-encoded bytes, a shared IBSL v1 table, or a failure.
pub type Answer = Result<AnswerValue, Failure>;

/// The status, headers and body of an HTTP reply.
#[derive(Clone)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Table,
}

/// Why an HTTP request that wanted a whole reply got none.
#[derive(Clone, Debug)]
pub struct ReplyFailure {
    /// One of `abi::net_error_kind`.
    pub kind: u8,
    pub reason: String,
}

impl<T: Into<String>> From<T> for ReplyFailure {
    fn from(reason: T) -> Self {
        Self {
            kind: abi::net_error_kind::OTHER,
            reason: reason.into(),
        }
    }
}

/// How long Exact waits for one HTTP request.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Timeout {
    /// Ends only silence, not a long transfer.
    #[default]
    Idle,
    /// No time limit.
    None,
    /// Ends the request after this many milliseconds in all.
    LimitMs(u64),
}

#[derive(Clone)]
pub struct Request {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Table>,
    pub timeout: Timeout,
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.method, self.url)
    }
}

impl Request {
    fn writes(&self) -> bool {
        is_write_http(&self.method, &self.headers)
    }
}

/// Names a request of one opening of the library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Token {
    opening: u64,
    request: u64,
    call: u64,
}

impl Token {
    /// The carrier call id that issued this request.
    pub fn call_id(self) -> u64 {
        self.call
    }

    /// The per-opening request sequence number.
    pub fn request_id(self) -> u64 {
        self.request
    }

    pub fn opening(self) -> u64 {
        self.opening
    }
}

/// What the host does for the library. All run on the library's thread and return at once.
pub trait Services: Send {
    /// Start a request, and give its reply to [`Replies`].
    fn send(&mut self, token: Token, request: Request);
    /// Nobody reads the reply to this request any more.
    fn stop(&mut self, token: Token);
    /// This opening of the library has closed; release any per-opening client and connections.
    fn close_opening(&mut self, opening: u64);
    /// Snapshot of the host or test clock and per-turn entropy for `EXACT_CLOCK`, or `None` for
    /// minimal hosts that do not expose timers/clock.
    fn clock(&mut self) -> Option<ClockSample>;
    /// Handle one Step 5a service operation (timers, life task, secrets, files, background).
    fn service(&mut self, op: ServiceOp);
}

pub(crate) enum Message {
    Ask(Asked),
    Drop(u64),
    Reply(Token, Result<Reply, ReplyFailure>),
    HttpStream(Token, HttpStreamEvent),
    TransferEvent(Option<u64>, TransferEventWire),
    WsEvent(u64, u64, WsEventWire),
    TimerFired(u64, u64),
    Life(Option<u64>, LifeEvent),
    FileChanged(u64, FileChangeEvent),
    PackageEvent(u64, PackageEvent),
    StreamDemand(u64, u32),
    ServiceReply(Token, ServiceReply),
    Wake(u64),
    Reset(String),
    Close,
}

pub(crate) struct Asked {
    pub id: u64,
    pub source: String,
    pub args: Vec<u8>,
    pub tables: Vec<Table>,
    pub answer: Box<dyn FnOnce(Answer) + Send>,
    pub stream: Option<Box<dyn FnMut(StreamEvent) + Send>>,
}

/// Tracks messages sent to the carrier worker whose turns have not yet settled (P12: per carrier).
pub(crate) struct Activity {
    pending: AtomicUsize,
    on_idle: std::sync::Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl Activity {
    pub(crate) fn new(on_idle: Option<Arc<dyn Fn() + Send + Sync>>) -> Arc<Self> {
        Arc::new(Self {
            pending: AtomicUsize::new(0),
            on_idle: std::sync::Mutex::new(on_idle),
        })
    }

    pub(crate) fn add(&self) {
        self.pending.fetch_add(1, Ordering::Release);
    }

    pub(crate) fn finish(&self, count: usize) {
        if count == 0 {
            return;
        }
        if self.pending.fetch_sub(count, Ordering::AcqRel) == count {
            let wake = self
                .on_idle
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            if let Some(wake) = wake {
                wake();
            }
        }
    }

    pub(crate) fn clear(&self) {
        let had = self.pending.swap(0, Ordering::AcqRel) > 0;
        let wake = self
            .on_idle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if had {
            if let Some(wake) = wake {
                wake();
            }
        }
    }

    pub(crate) fn is_busy(&self) -> bool {
        self.pending.load(Ordering::Acquire) > 0
    }
}

/// Gives the replies of requests to the library, from any thread.
#[derive(Clone)]
pub struct Replies {
    messages: Sender<Message>,
    activity: Arc<Activity>,
}

impl Replies {
    /// A reply that nobody waits for any more is dropped.
    pub fn give(&self, token: Token, reply: Result<Reply, ReplyFailure>) {
        self.send(Message::Reply(token, reply));
    }

    /// Delivers a fired timer to `opening` (ignored if already cancelled or closed).
    pub fn fire_timer(&self, opening: u64, timer_id: u64) {
        self.send(Message::TimerFired(opening, timer_id));
    }

    /// Delivers a lifecycle event to `opening` (or to the currently open library when `None`).
    pub fn push_life(&self, opening: Option<u64>, event: LifeEvent) {
        self.send(Message::Life(opening, event));
    }

    /// Delivers a file watcher change notification to `opening`.
    pub fn push_file_changed(&self, opening: u64, event: FileChangeEvent) {
        self.send(Message::FileChanged(opening, event));
    }

    /// Delivers a package event or stream sample to `opening`.
    pub fn push_package_event(&self, opening: u64, event: PackageEvent) {
        self.send(Message::PackageEvent(opening, event));
    }

    /// Delivers the reply to a service request (`LIFE_BEGIN_TASK`, `SECRET`, `FILE`, `BG`, `TRANSFER`, `PACKAGE`, `PLATFORM_MAIN`).
    pub fn give_service(&self, token: Token, reply: ServiceReply) {
        self.send(Message::ServiceReply(token, reply));
    }

    /// Delivers one incremental HTTP streaming or file-download event for `token`.
    pub fn push_http(&self, token: Token, event: HttpStreamEvent) {
        self.send(Message::HttpStream(token, event));
    }

    /// Delivers a background transfer progress or completion event to `opening` (or the current
    /// opening when `None`).
    pub fn push_transfer_event(&self, opening: Option<u64>, event: TransferEventWire) {
        self.send(Message::TransferEvent(opening, event));
    }

    /// Delivers a WebSocket event to `socket` in `opening`.
    pub fn push_ws(&self, opening: u64, socket: u64, event: WsEventWire) {
        self.send(Message::WsEvent(opening, socket, event));
    }

    fn send(&self, message: Message) {
        self.activity.add();
        if self.messages.send(message).is_err() {
            self.activity.finish(1);
        }
    }
}

/// One library in one session.
pub struct Carrier {
    messages: Sender<Message>,
    activity: Arc<Activity>,
    next: AtomicU64,
    thread: Option<JoinHandle<()>>,
}

impl Carrier {
    /// The library opens at the first call.
    pub fn start<S: Services + 'static>(
        library: Library,
        services: impl FnOnce(Replies) -> S,
    ) -> Self {
        Self::start_inner(library, services, None, None)
    }

    /// As [`Self::start`], also invoking `on_idle` whenever the worker finishes all pending turns.
    pub fn start_with_idle<S: Services + 'static>(
        library: Library,
        services: impl FnOnce(Replies) -> S,
        on_idle: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self::start_inner(library, services, Some(on_idle), None)
    }

    /// Starts the carrier with optional idle and resource-refresh hooks.
    pub fn start_with_hooks<S: Services + 'static>(
        library: Library,
        services: impl FnOnce(Replies) -> S,
        on_idle: Option<Arc<dyn Fn() + Send + Sync>>,
        on_refresh: Option<Arc<dyn Fn(Vec<String>) + Send + Sync>>,
    ) -> Self {
        Self::start_inner(library, services, on_idle, on_refresh)
    }

    fn start_inner<S: Services + 'static>(
        library: Library,
        services: impl FnOnce(Replies) -> S,
        on_idle: Option<Arc<dyn Fn() + Send + Sync>>,
        on_refresh: Option<Arc<dyn Fn(Vec<String>) + Send + Sync>>,
    ) -> Self {
        let (messages, inbox) = channel();
        let activity = Activity::new(on_idle);
        let services = services(Replies {
            messages: messages.clone(),
            activity: activity.clone(),
        });
        let waker = Waker::new(messages.clone(), activity.clone());
        let worker_activity = activity.clone();
        let thread = std::thread::Builder::new()
            .name("exact-library".into())
            .spawn(move || {
                opening::Worker::new(library, services, waker, worker_activity, on_refresh)
                    .run(&inbox)
            })
            .expect("a thread for the library");
        Self {
            messages,
            activity,
            next: AtomicU64::new(1),
            thread: Some(thread),
        }
    }

    fn send(&self, message: Message) {
        self.activity.add();
        if self.messages.send(message).is_err() {
            self.activity.finish(1);
        }
    }

    /// Whether the worker has queued messages or an active turn in progress.
    pub fn is_busy(&self) -> bool {
        self.activity.is_busy()
    }

    /// Asks a source, and gives its answer to `answer` on the library's thread. `args` is one list in
    /// the plan's value encoding. The number is for [`Self::drop_call`].
    pub fn ask(
        &self,
        source: &str,
        args: Vec<u8>,
        tables: Vec<Table>,
        answer: impl FnOnce(Answer) + Send + 'static,
    ) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.send(Message::Ask(Asked {
            id,
            source: source.into(),
            args,
            tables,
            answer: Box::new(answer),
            stream: None,
        }));
        id
    }

    /// Asks a source that may either answer once or open a live Contract stream (`EXACT_STREAM_OPEN`).
    pub fn ask_streaming(
        &self,
        source: &str,
        args: Vec<u8>,
        tables: Vec<Table>,
        answer: impl FnOnce(Answer) + Send + 'static,
        stream: impl FnMut(StreamEvent) + Send + 'static,
    ) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.send(Message::Ask(Asked {
            id,
            source: source.into(),
            args,
            tables,
            answer: Box::new(answer),
            stream: Some(Box::new(stream)),
        }));
        id
    }

    /// Grants `credits` additional items to an open every-value (`EXACT_STREAM_EVERY`) stream.
    pub fn grant_stream_demand(&self, call_id: u64, credits: u32) {
        if credits > 0 {
            self.send(Message::StreamDemand(call_id, credits));
        }
    }

    /// Nobody waits for this call any more. Its `answer` does not run.
    pub fn drop_call(&self, id: u64) {
        self.send(Message::Drop(id));
    }

    /// Pushes a host lifecycle event (foreground, background, memory warning, or expiring task)
    /// to the open library if one is currently open.
    pub fn push_life(&self, event: LifeEvent) {
        self.send(Message::Life(None, event));
    }

    /// Closes the current opening, stops its requests, fails any unanswered calls with `why`, and
    /// opens a fresh library on the next call (for account changes, navigation resets, or reloads).
    pub fn reset(&self, why: impl Into<String>) {
        self.send(Message::Reset(why.into()));
    }

    /// Closes the library and waits until its threads have ended.
    pub fn close(mut self) {
        let thread = self.thread.take();
        drop(self);
        if let Some(thread) = thread {
            thread.join().expect("the library's thread");
        }
    }
}

/// Closes the library and does not wait, because a turn can last for ever (LLP 1279 D3).
impl Drop for Carrier {
    fn drop(&mut self) {
        self.send(Message::Close);
    }
}

/// What a library gets to wake its session. It stays allocated until the process ends, so a thread
/// that outlives its library can still call [`Waker::wake`].
pub(crate) struct Waker {
    messages: Sender<Message>,
    activity: Arc<Activity>,
    /// The opening whose wake waits in the inbox, or 0.
    waiting: AtomicU64,
}

impl Waker {
    fn new(messages: Sender<Message>, activity: Arc<Activity>) -> &'static Self {
        Box::leak(Box::new(Self {
            messages,
            activity,
            waiting: AtomicU64::new(0),
        }))
    }

    pub fn host(&'static self, opening: u64) -> abi::Host {
        abi::Host {
            opening,
            context: std::ptr::from_ref(self).cast_mut().cast(),
            wake: Self::wake,
        }
    }

    /// The next turn sees all that a thread wrote before a `wake` that found one waiting. A plain
    /// store would not promise that.
    pub fn heard(&self) {
        self.waiting.swap(0, Ordering::AcqRel);
    }

    unsafe extern "C" fn wake(context: *mut c_void, opening: u64) {
        // SAFETY: `host` gave the library this context, which is never freed.
        let waker = unsafe { &*context.cast::<Self>() };
        if waker.waiting.swap(opening, Ordering::AcqRel) != opening {
            waker.activity.add();
            if waker.messages.send(Message::Wake(opening)).is_err() {
                waker.activity.finish(1);
            }
        }
    }
}
