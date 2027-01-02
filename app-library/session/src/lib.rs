//! Per-session compiled app libraries (LLP 1279). Shared by every native host so each routes
//! sources, cancels dropped calls, maps failures and checks grants identically (P11).
use exact_engine_api::{Call, CallFailure, CallFailureKind, Reply as EngineReply, SharedBytes};
pub use exact_library_carrier::{
    abi, refuse_unsupported_service, Answer, AnswerValue, BgReply, BgRequest, Carrier, ClockSample,
    Failure, FileChangeEvent, FileReply, FileRequest, HttpBodySpec, HttpOpenRequest,
    HttpResponseSpec, HttpStreamEvent, Library, LifeEvent, LifeTaskReply, MainClosure,
    PackageCallRequest, PackageEvent, PackageReply, PackageSubscribeRequest, Replies, Reply,
    ReplyFailure, Request, SecretOptionsWire, SecretReply, SecretRequest, ServiceError, ServiceOp,
    ServiceReply, Services, StreamEvent, StreamKind, StreamSample, Table, Timeout, Token,
    TransferEventWire, TransferReply, TransferRequest, WsConnectRequest, WsEventWire,
};
use std::{
    any::Any,
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex},
};

#[cfg(any(
    test,
    feature = "timers",
    feature = "life",
    feature = "secrets",
    feature = "files",
    feature = "background",
    feature = "packages",
    feature = "platform",
    feature = "streams",
    feature = "refresh"
))]
pub mod background;
#[cfg(feature = "host-load")]
pub mod bake;
#[cfg(feature = "http")]
pub mod network;
#[cfg(any(
    test,
    feature = "timers",
    feature = "life",
    feature = "secrets",
    feature = "files",
    feature = "background",
    feature = "packages",
    feature = "platform",
    feature = "streams",
    feature = "refresh",
    feature = "sockets"
))]
pub mod services;
#[cfg(feature = "sockets")]
pub mod sockets;
mod tables;

/// What the build links or packs for an app: each library's entry, `grants` from `app.json`, and
/// the newline-separated source names the build expects the libraries to export (empty when
/// unchecked).
#[repr(C)]
pub struct AppLibraries {
    entries: *const abi::Entry,
    count: usize,
    grants: abi::Bytes,
    sources: abi::Bytes,
}

impl AppLibraries {
    pub const fn linked(entries: &'static [abi::Entry], grants: &str) -> Self {
        Self::linked_with_sources(entries, grants, "")
    }

    pub const fn linked_with_sources(
        entries: &'static [abi::Entry],
        grants: &str,
        sources: &str,
    ) -> Self {
        Self {
            entries: entries.as_ptr(),
            count: entries.len(),
            grants: abi::Bytes {
                data: grants.as_ptr(),
                length: grants.len(),
            },
            sources: abi::Bytes {
                data: sources.as_ptr(),
                length: sources.len(),
            },
        }
    }

    /// # Safety
    /// `self` was created by the build's `entry.c` or [`Self::linked`].
    pub unsafe fn grants_str(&self) -> Result<&str, String> {
        let grants = match self.grants.length {
            0 => &[][..],
            length => std::slice::from_raw_parts(self.grants.data, length),
        };
        std::str::from_utf8(grants).map_err(|e| e.to_string())
    }

    /// # Safety
    /// `self` was created by the build's `entry.c` or [`Self::linked`].
    pub unsafe fn sources_str(&self) -> Result<&str, String> {
        let sources = match self.sources.length {
            0 => &[][..],
            length => std::slice::from_raw_parts(self.sources.data, length),
        };
        std::str::from_utf8(sources).map_err(|e| e.to_string())
    }

    /// Opens the library in `self` that exports `source`, returning it alongside the app's grants.
    ///
    /// # Safety
    /// `self` was created by the build's `entry.c` or [`Self::linked`].
    pub unsafe fn open_source(
        &self,
        platform: &abi::Platform,
        source: &str,
    ) -> Result<(Library, String), String> {
        if self.entries.is_null() || self.count == 0 {
            return Err("no compiled app libraries are linked".into());
        }
        let grants = self.grants_str()?.to_owned();
        let entries = std::slice::from_raw_parts(self.entries, self.count);
        for &entry in entries {
            let lib = Library::new(entry(platform))?;
            if lib.sources().any(|name| name == source) {
                return Ok((lib, grants));
            }
        }
        Err(format!(
            "background handler `{source}` is not exported by any compiled library"
        ))
    }
}

#[cfg(feature = "host-load")]
/// Handle to a dynamically loaded `exact_library_<lang>` entry point whose library image stays mapped
/// for the lifetime of the process so its static ABI table remains valid (LLP 1279 D2).
#[derive(Clone, Copy)]
pub struct DynamicEntry(abi::Entry);

#[cfg(feature = "host-load")]
impl DynamicEntry {
    /// Opens this dynamically loaded entry point into a [`Library`].
    pub fn open(self) -> Result<Library, String> {
        // SAFETY: `self.0` was loaded by `load_dynamic_entry_named` and stays mapped for process lifetime.
        unsafe { Library::new((self.0)(&abi::Platform::NONE)) }
    }
}

#[cfg(feature = "host-load")]
/// Loads `symbol` (e.g. `exact_library_rust`, `exact_library_c`) from a freshly built host shared
/// library (`dylib`/`so`/`dll`).
pub fn load_dynamic_entry_named(
    path: &std::path::Path,
    symbol: &str,
) -> Result<DynamicEntry, String> {
    // SAFETY: `path` was built by `exact-library-build` for this host and exports `symbol`
    // matching `abi::Entry`. Forgetting `lib` keeps the image mapped until process exit so
    // `&'static abi::Library` remains sound.
    let mut name = Vec::with_capacity(symbol.len() + 1);
    name.extend_from_slice(symbol.as_bytes());
    name.push(0);
    unsafe {
        let lib =
            libloading::Library::new(path).map_err(|e| format!("load {}: {e}", path.display()))?;
        let sym = lib
            .get::<abi::Entry>(&name)
            .map_err(|e| format!("{symbol} in {}: {e}", path.display()))?;
        let entry = *sym;
        std::mem::forget(lib);
        Ok(DynamicEntry(entry))
    }
}

/// One session's open compiled libraries and in-flight calls.
pub struct Libraries<Cap> {
    open: Vec<(Library, Carrier)>,
    /// Precomputed flat-record list layouts for library-owned sources.
    layouts: BTreeMap<String, Vec<Option<exact_slab::RowLayout>>>,
    /// Contract mutation targets, which cannot receive a live stream.
    mutations: std::collections::BTreeSet<String>,
    plan_set: bool,
    /// Immediate argument failures queued for delivery through the same `answers()` loop.
    failed: Vec<(Cap, EngineReply)>,
    /// The calls that a library has, by ticket: which library, its number there, and the capability.
    asked: BTreeMap<u64, (usize, u64, Cap)>,
    answered: Arc<Answered>,
    /// When true, each installed carrier wakes `answered.wake` when its worker finishes a turn.
    notify_idle: bool,
    /// Ends the services of each library as the session closes, though a library's own thread can
    /// still be in a turn.
    _closes: Vec<Box<dyn Any + Send>>,
}

/// One sample payload delivered from a compiled stream to the host engine.
pub enum StreamSampleData {
    /// Plan-encoded value bytes.
    Bytes(Vec<u8>),
    /// IBSL v1 table handle borrowed from the library without copying.
    Table(SharedBytes),
    /// Raw opaque bytes handle borrowed from the library without copying.
    RawBytes(SharedBytes),
}

/// One stream lifecycle or sample transition yielded by [`Libraries::drain_streams`].
pub enum StreamNotice<'a, Cap> {
    Opened {
        cap: &'a Cap,
        lossless: bool,
    },
    Sample {
        cap: &'a Cap,
        sequence: u64,
        sample: StreamSampleData,
    },
    Ended {
        cap: Cap,
    },
    Failed {
        cap: Cap,
        failure: CallFailure,
    },
}

struct StreamTicketState {
    kind: StreamKind,
    opened_emitted: bool,
    sequence: u64,
    latest: Option<StreamSample>,
    every: VecDeque<StreamSample>,
    terminal: Option<Result<(), CallFailure>>,
}

#[derive(Default)]
struct StreamInbox {
    states: BTreeMap<u64, StreamTicketState>,
    /// Tickets with an immediate event (`Opened`, `Every` sample, `Ended`, or `Failed`).
    immediate: VecDeque<u64>,
    immediate_set: std::collections::BTreeSet<u64>,
    /// Tickets with a buffered `Latest` sample waiting for the next display frame.
    latest_dirty: std::collections::BTreeSet<u64>,
}

impl StreamInbox {
    fn mark_immediate(&mut self, ticket: u64) -> bool {
        if self.immediate_set.insert(ticket) {
            self.immediate.push_back(ticket);
            true
        } else {
            false
        }
    }

    fn has_pending_latest(&self) -> bool {
        !self.latest_dirty.is_empty()
    }

    fn has_immediate(&self) -> bool {
        !self.immediate.is_empty()
    }
}

struct Answered {
    /// The session has a wake for the first answer, and takes all of them at once.
    answers: Mutex<Vec<(u64, EngineReply)>>,
    /// Per-stream coalesced `latest` and ordered `every` updates.
    streams: Mutex<StreamInbox>,
    /// Coalesced source names requested via `EXACT_REFRESH`.
    refreshes: Mutex<Vec<String>>,
    wake: Box<dyn Fn() + Send + Sync>,
}

fn map_failure(why: Failure) -> CallFailure {
    let failure = |code: Option<&str>, message| {
        CallFailure::with_source_code(CallFailureKind::Unavailable, message, code.map(Into::into))
    };
    match why {
        Failure::App { code, message } => failure(Some(&code), message),
        Failure::Unavailable(message) => failure(None, message),
        Failure::Unknown(message) => failure(Some("E_UNKNOWN"), message),
    }
}

/// Windows sharing a library can have different display clocks.
#[derive(Clone, Copy, PartialEq)]
enum Receiver {
    Once,
    Session,
    Window,
}

impl Answered {
    fn give(&self, ticket: u64, answer: Answer) {
        let reply = match answer {
            Ok(AnswerValue::Bytes(bytes)) => EngineReply::Called(Ok(bytes)),
            Ok(AnswerValue::Table(table)) => EngineReply::CalledTable(SharedBytes::new(table)),
            Err(why) => EngineReply::Called(Err(map_failure(why))),
        };
        let mut answers = self.answers.lock().unwrap_or_else(|e| e.into_inner());
        answers.push((ticket, reply));
        let first = answers.len() == 1;
        drop(answers);
        if first {
            (self.wake)();
        }
    }

    fn give_stream(&self, ticket: u64, receiver: Receiver, event: StreamEvent) {
        let wake = {
            let mut inbox = self.streams.lock().unwrap_or_else(|e| e.into_inner());
            match event {
                StreamEvent::Opened { kind } => {
                    inbox.states.insert(
                        ticket,
                        StreamTicketState {
                            kind,
                            opened_emitted: false,
                            sequence: 0,
                            latest: None,
                            every: VecDeque::new(),
                            terminal: None,
                        },
                    );
                    inbox.mark_immediate(ticket)
                }
                StreamEvent::Sample(sample) => {
                    let Some(state) = inbox.states.get_mut(&ticket) else {
                        return;
                    };
                    match state.kind {
                        StreamKind::Latest => {
                            state.latest = Some(sample);
                            let wake =
                                receiver == Receiver::Window || inbox.latest_dirty.is_empty();
                            inbox.latest_dirty.insert(ticket) && wake
                        }
                        StreamKind::Every { .. } | StreamKind::Recent { .. } => {
                            let first = state.every.is_empty();
                            if let StreamKind::Recent { capacity } = state.kind {
                                if state.every.len() == capacity as usize {
                                    state.every.pop_front();
                                }
                            }
                            state.every.push_back(sample);
                            first && inbox.mark_immediate(ticket)
                        }
                    }
                }
                StreamEvent::Ended => {
                    let Some(state) = inbox.states.get_mut(&ticket) else {
                        return;
                    };
                    state.terminal = Some(Ok(()));
                    inbox.mark_immediate(ticket)
                }
                StreamEvent::Failed(why) => {
                    let Some(state) = inbox.states.get_mut(&ticket) else {
                        return;
                    };
                    state.terminal = Some(Err(map_failure(why)));
                    inbox.mark_immediate(ticket)
                }
            }
        };
        if wake {
            (self.wake)();
        }
    }

    fn push_refreshes(&self, names: Vec<String>) {
        if names.is_empty() {
            return;
        }
        let wake = {
            let mut list = self.refreshes.lock().unwrap_or_else(|e| e.into_inner());
            let was_empty = list.is_empty();
            for name in names {
                if !list.contains(&name) {
                    list.push(name);
                }
            }
            was_empty && !list.is_empty()
        };
        if wake {
            (self.wake)();
        }
    }
}

impl<Cap> Libraries<Cap> {
    /// `wake` runs on a library's thread after an answer is queued and must hold only a weak
    /// reference to the session's own wake target so closing a session releases it.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            open: Vec::new(),
            layouts: BTreeMap::new(),
            mutations: std::collections::BTreeSet::new(),
            plan_set: false,
            failed: Vec::new(),
            asked: BTreeMap::new(),
            answered: Arc::new(Answered {
                answers: Mutex::default(),
                streams: Mutex::default(),
                refreshes: Mutex::default(),
                wake: Box::new(wake),
            }),
            notify_idle: false,
            _closes: Vec::new(),
        }
    }

    /// Wakes the session whenever a carrier worker finishes all pending turns (used by hostless
    /// test settlement without adding idle wakes to production hosts).
    pub fn notify_on_idle(&mut self) {
        self.notify_idle = true;
    }

    /// Computes table layouts and non-streamable mutation targets from `plan`.
    pub fn set_plan(&mut self, plan: &exact_plan::Plan) {
        self.layouts =
            tables::source_layouts(plan, self.open.iter().flat_map(|(lib, _)| lib.sources()));
        self.mutations = plan
            .mutations
            .iter()
            .map(|m| plan.str(m.name).to_owned())
            .collect();
        self.plan_set = true;
    }

    pub fn has_plan(&self) -> bool {
        self.plan_set
    }

    /// Opens the libraries of `app` with `platform`, refusing duplicate source names. `services`
    /// gives what a library asks for, and a value whose drop ends that.
    ///
    /// # Safety
    /// `app` is what the build linked or packed for this app, and `platform` remains valid until
    /// the process ends.
    pub unsafe fn install<S, F, C>(
        &mut self,
        app: &AppLibraries,
        platform: &abi::Platform,
        mut services: impl FnMut(&str) -> Result<(F, C), String>,
    ) -> Result<(), String>
    where
        S: Services + 'static,
        F: FnOnce(Replies) -> S,
        C: Any + Send,
    {
        let grants = app.grants_str()?;
        let expected: Vec<&str> = app
            .sources_str()?
            .lines()
            .filter(|name| !name.is_empty())
            .collect();
        let mut loaded = Vec::with_capacity(app.count);
        for at in 0..app.count {
            let entry = *app.entries.add(at);
            let library = Library::new(entry(platform))?;
            if let Some(name) = library.sources().find(|name| {
                self.owner(name).is_some()
                    || loaded
                        .iter()
                        .any(|prev: &Library| prev.sources().any(|seen| seen == *name))
            }) {
                return Err(format!("two libraries offer the source `{name}`"));
            }
            loaded.push(library);
        }
        if !expected.is_empty() {
            for name in &expected {
                if !loaded
                    .iter()
                    .any(|library| library.sources().any(|offered| offered == *name))
                {
                    return Err(format!(
                        "the compiled library does not export expected source `{name}`"
                    ));
                }
            }
            for library in &loaded {
                for name in library.sources() {
                    if !expected.contains(&name) {
                        return Err(format!(
                            "the compiled library exports unexpected source `{name}`"
                        ));
                    }
                }
            }
        }
        for library in loaded {
            let (services, closes) = services(grants)?;
            self._closes.push(Box::new(closes));
            let on_idle = self.notify_idle.then(|| {
                let answered = self.answered.clone();
                Arc::new(move || (answered.wake)()) as Arc<dyn Fn() + Send + Sync>
            });
            let owned: Vec<String> = library.sources().map(str::to_owned).collect();
            let on_refresh = {
                let answered = self.answered.clone();
                Some(Arc::new(move |names: Vec<String>| {
                    let filtered = if names.is_empty() {
                        owned.clone()
                    } else {
                        names.into_iter().filter(|n| owned.contains(n)).collect()
                    };
                    answered.push_refreshes(filtered);
                }) as Arc<dyn Fn(Vec<String>) + Send + Sync>)
            };
            let carrier = Carrier::start_with_hooks(library.clone(), services, on_idle, on_refresh);
            self.open.push((library, carrier));
        }
        Ok(())
    }

    /// Opens dynamically loaded libraries returned by [`load_dynamic_entry_named`] with `grants`
    /// and `expected_sources` (newline-separated, empty when unchecked).
    #[cfg(feature = "host-load")]
    pub fn install_loaded_all<S, F, C>(
        &mut self,
        entries: &[DynamicEntry],
        grants: &str,
        expected_sources: &str,
        services: impl FnMut(&str) -> Result<(F, C), String>,
    ) -> Result<(), String>
    where
        S: Services + 'static,
        F: FnOnce(Replies) -> S,
        C: Any + Send,
    {
        let raw: Vec<abi::Entry> = entries.iter().map(|e| e.0).collect();
        let app = AppLibraries {
            entries: raw.as_ptr(),
            count: raw.len(),
            grants: abi::Bytes {
                data: grants.as_ptr(),
                length: grants.len(),
            },
            sources: abi::Bytes {
                data: expected_sources.as_ptr(),
                length: expected_sources.len(),
            },
        };
        // SAFETY: `entries` came from `load_dynamic_entry_named`, `raw`/`grants`/`expected_sources`
        // live across `install`, and `Platform::NONE` is valid on non-Android hosts.
        unsafe { self.install(&app, &abi::Platform::NONE, services) }
    }

    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    /// Clones of the currently open libraries (for sharing direct functions with `IbexAppCarrier`).
    pub fn libraries(&self) -> Vec<Library> {
        self.open.iter().map(|(lib, _)| lib.clone()).collect()
    }

    pub fn owner(&self, source: &str) -> Option<usize> {
        let offers = |(library, _): &(Library, _)| library.sources().any(|name| name == source);
        self.open.iter().position(offers)
    }

    /// Asks the owning library for `source` and returns `true`, or leaves it untouched and returns
    /// `false` when no library offers it.
    pub fn ask(&mut self, ticket: u64, cap: Cap, source: &str, args: Vec<u8>) -> bool {
        self.ask_tables(ticket, cap, source, args, Vec::new(), Receiver::Session)
    }

    /// Asks the owning library for one-shot `source` without accepting a stream (`Work::StreamOpen`
    /// fails immediately naming the source).
    pub fn ask_one_shot(&mut self, ticket: u64, cap: Cap, source: &str, args: Vec<u8>) -> bool {
        self.ask_tables(ticket, cap, source, args, Vec::new(), Receiver::Once)
    }

    fn ask_tables(
        &mut self,
        ticket: u64,
        cap: Cap,
        source: &str,
        args: Vec<u8>,
        tables: Vec<Table>,
        receiver: Receiver,
    ) -> bool {
        let Some(owner) = self.owner(source) else {
            return false;
        };
        let answered = self.answered.clone();
        let reply = move |answer| answered.give(ticket, answer);
        let carrier = &mut self.open[owner].1;
        // Each callback names its receiver, so that it captures nothing for it.
        let id = match receiver {
            Receiver::Once => carrier.ask(source, args, tables, reply),
            Receiver::Session => {
                let answered = self.answered.clone();
                carrier.ask_streaming(source, args, tables, reply, move |event| {
                    answered.give_stream(ticket, Receiver::Session, event)
                })
            }
            Receiver::Window => {
                let answered = self.answered.clone();
                carrier.ask_streaming(source, args, tables, reply, move |event| {
                    answered.give_stream(ticket, Receiver::Window, event)
                })
            }
        };
        self.asked.insert(ticket, (owner, id, cap));
        true
    }

    /// Asks the libraries for the calls that are theirs, and leaves the others in `calls`.
    /// Flat-record list arguments for library sources are encoded in one pass from plan bytes
    /// straight into IBSL table memory; `app.ts` calls are left untouched.
    pub fn take(&mut self, calls: &mut Vec<Call<Cap>>, ticket_of: impl Fn(&Cap) -> u64) {
        self.take_calls(calls, ticket_of, Receiver::Session);
    }

    /// Wake each window on its first buffered sample, even when another
    /// window is waiting for a frame. A build without a frame hook takes only replies.
    pub fn take_window_calls(
        &mut self,
        calls: &mut Vec<Call<Cap>>,
        ticket_of: impl Fn(&Cap) -> u64,
        streams: bool,
    ) {
        self.take_calls(
            calls,
            ticket_of,
            if streams {
                Receiver::Window
            } else {
                Receiver::Once
            },
        );
    }

    fn take_calls(
        &mut self,
        calls: &mut Vec<Call<Cap>>,
        ticket_of: impl Fn(&Cap) -> u64,
        receiver: Receiver,
    ) {
        if self.open.is_empty() {
            return;
        }
        let mut woke_failed = false;
        for call in std::mem::take(calls) {
            if self.owner(&call.source).is_none() {
                calls.push(call);
                continue;
            }
            let ticket = ticket_of(&call.capability);
            let receiver = if self.mutations.contains(&call.target) {
                Receiver::Once
            } else {
                receiver
            };
            if let Some(layouts) = self.layouts.get(&call.source) {
                match tables::split_call_args(&call.source, layouts, &call.args) {
                    Ok((args, tables)) => {
                        self.ask_tables(
                            ticket,
                            call.capability,
                            &call.source,
                            args,
                            tables,
                            receiver,
                        );
                    }
                    Err(why) => {
                        let first = self.failed.is_empty();
                        self.failed.push((
                            call.capability,
                            EngineReply::Called(Err(CallFailure::new(
                                CallFailureKind::BadArguments,
                                why,
                            ))),
                        ));
                        if first {
                            woke_failed = true;
                        }
                    }
                }
            } else {
                self.ask_tables(
                    ticket,
                    call.capability,
                    &call.source,
                    call.args,
                    Vec::new(),
                    receiver,
                );
            }
        }
        if woke_failed {
            (self.answered.wake)();
        }
    }

    /// The answers that came since the last time, without those that the session dropped.
    pub fn answers(&mut self) -> Vec<(Cap, EngineReply)> {
        let mut out = std::mem::take(&mut self.failed);
        let answers = std::mem::take(&mut *self.answered.answers.lock().unwrap());
        let asked = &mut self.asked;
        out.extend(
            answers.into_iter().filter_map(|(ticket, reply)| {
                asked.remove(&ticket).map(|(_, _, cap)| (cap, reply))
            }),
        );
        out
    }

    /// Drops the calls that `live` refuses, which also stops their requests.
    pub fn retain(&mut self, mut live: impl FnMut(&Cap) -> bool) {
        self.failed.retain(|(cap, _)| live(cap));
        let mut dropped_tickets = Vec::new();
        for (ticket, (owner, id, _)) in self.asked.extract_if(.., |_, (_, _, cap)| !live(cap)) {
            self.open[owner].1.drop_call(id);
            dropped_tickets.push(ticket);
        }
        if !dropped_tickets.is_empty() {
            let mut inbox = self
                .answered
                .streams
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            for ticket in dropped_tickets {
                inbox.states.remove(&ticket);
                inbox.immediate_set.remove(&ticket);
                inbox.latest_dirty.remove(&ticket);
            }
        }
    }

    /// Drains ready stream transitions (`Opened`, `Sample`, `Ended`, `Failed`) for all live
    /// streaming calls.
    ///
    /// Pass `flush_latest = true` on a display frame (or in hostless tests) to deliver the newest
    /// sample of each `latest-value` stream. Pass `flush_latest = false` on non-frame wakes so
    /// `every-value` streams and lifecycle events deliver immediately while `latest-value` samples
    /// coalesce until the next display frame.
    pub fn drain_streams(&mut self, flush_latest: bool, visit: impl FnMut(StreamNotice<'_, Cap>)) {
        self.drain_ready(flush_latest.then_some(|_: &Cap| true), true, visit);
    }

    /// One library can serve windows with independent display clocks. Leave a
    /// final buffered value and its end together until that window's frame.
    pub fn drain_window_streams(
        &mut self,
        frame: impl Fn(&Cap) -> bool,
        visit: impl FnMut(StreamNotice<'_, Cap>),
    ) {
        self.drain_ready(Some(frame), false, visit);
    }

    fn drain_ready(
        &mut self,
        frame: Option<impl Fn(&Cap) -> bool>,
        flush_on_end: bool,
        mut visit: impl FnMut(StreamNotice<'_, Cap>),
    ) {
        enum Pending {
            Opened {
                ticket: u64,
                lossless: bool,
            },
            Sample {
                ticket: u64,
                sequence: u64,
                sample: StreamSampleData,
            },
            Ended(u64),
            Failed(u64, CallFailure),
        }

        let mut events = Vec::new();
        let mut demand_grants: Vec<(u64, u32)> = Vec::new();

        {
            let mut inbox = self
                .answered
                .streams
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let mut tickets: Vec<u64> = std::mem::take(&mut inbox.immediate).into_iter().collect();
            inbox.immediate_set.clear();
            let on_frame = |ticket: &u64| {
                frame.as_ref().is_some_and(|select| {
                    self.asked
                        .get(ticket)
                        .is_some_and(|(_, _, cap)| select(cap))
                })
            };
            if frame.is_some() {
                for ticket in &inbox.latest_dirty {
                    if on_frame(ticket) && !tickets.contains(ticket) {
                        tickets.push(*ticket);
                    }
                }
            }

            for ticket in tickets {
                if !self.asked.contains_key(&ticket) {
                    inbox.states.remove(&ticket);
                    inbox.latest_dirty.remove(&ticket);
                    continue;
                }
                let Some(state) = inbox.states.get_mut(&ticket) else {
                    inbox.latest_dirty.remove(&ticket);
                    continue;
                };
                if !state.opened_emitted {
                    state.opened_emitted = true;
                    events.push(Pending::Opened {
                        ticket,
                        lossless: matches!(state.kind, StreamKind::Every { .. }),
                    });
                }
                let mut clear_latest = false;
                match state.kind {
                    StreamKind::Latest => {
                        if on_frame(&ticket) || flush_on_end && state.terminal.is_some() {
                            clear_latest = true;
                            if let Some(sample) = state.latest.take() {
                                state.sequence += 1;
                                events.push(Pending::Sample {
                                    ticket,
                                    sequence: state.sequence,
                                    sample: convert_sample(sample),
                                });
                            }
                        }
                    }
                    StreamKind::Every { .. } | StreamKind::Recent { .. } => {
                        let count = state.every.len();
                        while let Some(sample) = state.every.pop_front() {
                            state.sequence += 1;
                            events.push(Pending::Sample {
                                ticket,
                                sequence: state.sequence,
                                sample: convert_sample(sample),
                            });
                        }
                        if count > 0 && matches!(state.kind, StreamKind::Every { .. }) {
                            demand_grants.push((ticket, u32::try_from(count).unwrap_or(u32::MAX)));
                        }
                    }
                }
                if state.latest.is_some() {
                    continue;
                }
                let terminal = state.terminal.take();
                let answered = state.sequence > 0;
                if clear_latest {
                    inbox.latest_dirty.remove(&ticket);
                }
                if let Some(terminal) = terminal {
                    match terminal {
                        // As `app.ts`: nothing else would end the resource's wait.
                        Ok(()) if !answered => events.push(Pending::Failed(
                            ticket,
                            CallFailure::new(
                                CallFailureKind::Unavailable,
                                "Stream ended without a reply",
                            ),
                        )),
                        Ok(()) => events.push(Pending::Ended(ticket)),
                        Err(failure) => events.push(Pending::Failed(ticket, failure)),
                    }
                    inbox.states.remove(&ticket);
                    inbox.latest_dirty.remove(&ticket);
                }
            }
        }

        for (ticket, credits) in demand_grants {
            if let Some(&(owner, call_id, _)) = self.asked.get(&ticket) {
                self.open[owner].1.grant_stream_demand(call_id, credits);
            }
        }

        for ev in events {
            match ev {
                Pending::Opened { ticket, lossless } => {
                    if let Some((_, _, cap)) = self.asked.get(&ticket) {
                        visit(StreamNotice::Opened { cap, lossless });
                    }
                }
                Pending::Sample {
                    ticket,
                    sequence,
                    sample,
                } => {
                    if let Some((_, _, cap)) = self.asked.get(&ticket) {
                        visit(StreamNotice::Sample {
                            cap,
                            sequence,
                            sample,
                        });
                    }
                }
                Pending::Ended(ticket) => {
                    if let Some((_, _, cap)) = self.asked.remove(&ticket) {
                        visit(StreamNotice::Ended { cap });
                    }
                }
                Pending::Failed(ticket, failure) => {
                    if let Some((_, _, cap)) = self.asked.remove(&ticket) {
                        visit(StreamNotice::Failed { cap, failure });
                    }
                }
            }
        }
    }

    /// Whether any `latest-value` stream has an undelivered sample waiting for the next frame.
    pub fn has_pending_latest_streams(&self) -> bool {
        self.answered
            .streams
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .has_pending_latest()
    }

    pub fn has_pending_latest_for(&self, matches: impl Fn(&Cap) -> bool) -> bool {
        self.answered
            .streams
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .latest_dirty
            .iter()
            .any(|ticket| {
                self.asked
                    .get(ticket)
                    .is_some_and(|(_, _, cap)| matches(cap))
            })
    }

    /// Drains coalesced source names requested via `EXACT_REFRESH`.
    pub fn take_refreshes(&mut self) -> Vec<String> {
        std::mem::take(
            &mut *self
                .answered
                .refreshes
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        )
    }

    /// Closes every open library and stops its requests so the next call opens fresh. Waiting
    /// calls still in `asked` receive the closing failure unless dropped by [`Self::retain`].
    pub fn reset(&mut self, why: &str) {
        for (_, carrier) in &self.open {
            carrier.reset(why);
        }
    }

    /// Broadcasts a host lifecycle event (foreground, background, memory warning, or expiring task)
    /// to every installed compiled library in this session.
    pub fn push_life(&self, event: LifeEvent) {
        for (_, carrier) in &self.open {
            carrier.push_life(event);
        }
    }

    /// Looks up the capability of an active call by its owning library index and carrier call id.
    pub fn cap_for_call(&self, owner: usize, call_id: u64) -> Option<&Cap> {
        self.asked
            .values()
            .find_map(|(lib, id, cap)| (*lib == owner && *id == call_id).then_some(cap))
    }

    /// Active `(owner, call_id)` pairs across all opened libraries.
    pub fn iter_active_call_ids(&self) -> impl Iterator<Item = (usize, u64)> + '_ {
        self.asked.values().map(|(lib, id, _)| (*lib, *id))
    }

    pub fn idle(&self) -> bool {
        if !self.failed.is_empty() || self.asked.is_empty() {
            return self.failed.is_empty();
        }
        // The first sample answers a resource. Its subscription stays open.
        let streams = self
            .answered
            .streams
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        !streams.has_immediate()
            && !streams.has_pending_latest()
            && self
                .asked
                .keys()
                .all(|ticket| streams.states.get(ticket).is_some_and(|s| s.sequence > 0))
    }

    /// Whether any installed carrier worker currently has queued messages or an active turn.
    pub fn is_busy(&self) -> bool {
        self.open.iter().any(|(_, carrier)| carrier.is_busy())
    }

    /// Whether any active call is not yet parked (or a queued answer/stream/refresh has not been drained yet).
    pub fn has_unparked(&self, is_parked: impl Fn(&Cap) -> bool) -> bool {
        !self.failed.is_empty()
            || !self
                .answered
                .answers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty()
            || {
                let s = self
                    .answered
                    .streams
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                s.has_immediate() || s.has_pending_latest()
            }
            || !self
                .answered
                .refreshes
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty()
            || self.asked.values().any(|(_, _, cap)| !is_parked(cap))
    }
}

fn convert_sample(sample: StreamSample) -> StreamSampleData {
    match sample {
        StreamSample::Bytes(bytes) => StreamSampleData::Bytes(bytes),
        StreamSample::Table(table) => StreamSampleData::Table(SharedBytes::new(table)),
        StreamSample::RawBytes(bytes) => StreamSampleData::RawBytes(SharedBytes::new(bytes)),
    }
}

/// An app without a `net.fetch` line links no way to send a request.
pub struct NoNetwork(pub Replies);

impl Services for NoNetwork {
    fn send(&mut self, token: Token, _: Request) {
        let why = "Add a net.fetch line for this address to grants in app.json";
        let (kind, reason) = (abi::net_error_kind::REFUSED_BY_GRANT, why.to_owned());
        self.0.give(token, Err(ReplyFailure { kind, reason }));
    }

    fn stop(&mut self, _: Token) {}
    fn close_opening(&mut self, _: u64) {}
    fn clock(&mut self) -> Option<ClockSample> {
        None
    }
    fn service(&mut self, op: ServiceOp) {
        match op {
            ServiceOp::HttpOpen { .. } | ServiceOp::Transfer { .. } => {
                refuse_unsupported_service(
                    &self.0,
                    op,
                    "Add a net.fetch line for this address to grants in app.json",
                );
            }
            ServiceOp::WsConnect { .. } | ServiceOp::WsSend { .. } => {
                refuse_unsupported_service(
                    &self.0,
                    op,
                    "Add a net.websocket line for this address to grants in app.json",
                );
            }
            other => {
                refuse_unsupported_service(
                    &self.0,
                    other,
                    "this host has no service backend attached",
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::c_void;

    #[test]
    fn a_recent_subscription_evicts_the_oldest_queued_sample() {
        let mut libs = Libraries::<()>::new(|| {});
        libs.asked.insert(1, (0, 1, ()));
        let kind = StreamKind::Latest.declared("recent/2");
        libs.answered
            .give_stream(1, Receiver::Session, StreamEvent::Opened { kind });
        for n in 1..=4 {
            libs.answered.give_stream(
                1,
                Receiver::Session,
                StreamEvent::Sample(StreamSample::Bytes(vec![n])),
            );
        }
        let mut seen = Vec::new();
        libs.drain_streams(true, |event| {
            if let StreamNotice::Sample {
                sample: StreamSampleData::Bytes(b),
                ..
            } = event
            {
                seen.extend(b);
            }
        });
        assert_eq!(seen, [3, 4]);
    }

    #[test]
    fn each_window_wakes_once_and_keeps_its_last_value_until_its_frame() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

        let wakes = Arc::new(AtomicUsize::new(0));
        let count = wakes.clone();
        let mut libs = Libraries::new(move || {
            count.fetch_add(1, SeqCst);
        });
        for id in [1, 2] {
            libs.asked.insert(id, (0, id, id));
            libs.answered.give_stream(
                id,
                Receiver::Window,
                StreamEvent::Opened {
                    kind: StreamKind::Latest,
                },
            );
        }
        libs.drain_window_streams(
            |_| false,
            |event| assert!(matches!(event, StreamNotice::Opened { .. })),
        );
        wakes.store(0, SeqCst);
        for id in [1, 2] {
            for value in [0, 1] {
                libs.answered.give_stream(
                    id,
                    Receiver::Window,
                    StreamEvent::Sample(StreamSample::Bytes(vec![value])),
                );
            }
        }
        assert_eq!(wakes.load(SeqCst), 2);
        libs.answered
            .give_stream(2, Receiver::Window, StreamEvent::Ended);
        libs.drain_window_streams(|_| false, |_| panic!("a value escaped before a frame"));
        let mut sent = false;
        libs.drain_window_streams(
            |id| *id == 2,
            |event| match event {
                StreamNotice::Sample {
                    cap: &2,
                    sequence: 1,
                    sample: StreamSampleData::Bytes(bytes),
                } => {
                    assert_eq!(bytes, [1]);
                    assert!(!sent);
                    sent = true;
                }
                StreamNotice::Ended { cap: 2 } => assert!(sent),
                _ => panic!("unexpected delivery"),
            },
        );
        assert!(!libs.asked.contains_key(&2));
        assert!(libs.has_pending_latest_for(|id| *id == 1));
    }

    #[test]
    fn a_live_subscription_is_idle_between_deliveries() {
        let mut libs = Libraries::<()>::new(|| {});
        libs.asked.insert(1, (0, 1, ()));
        libs.answered.give_stream(
            1,
            Receiver::Session,
            StreamEvent::Opened {
                kind: StreamKind::Latest,
            },
        );
        libs.drain_streams(false, |_| {});
        assert!(!libs.idle());
        for _ in 0..2 {
            libs.answered.give_stream(
                1,
                Receiver::Session,
                StreamEvent::Sample(StreamSample::Bytes(vec![])),
            );
            assert!(!libs.idle());
            libs.drain_streams(true, |_| {});
            assert!(libs.idle());
        }
        libs.asked.insert(2, (0, 2, ()));
        assert!(!libs.idle(), "a pending action still needs its answer");
    }

    // Valid encoded export list containing one source: `notes` (`[[1, "notes", ""]]`).
    static EXPORTS: &[u8] = &[
        6, 1, 0, 0, 0, // List(1)
        6, 3, 0, 0, 0, // List(3)
        0, 0, 0, 0, 0, 0, 0, 240, 63, // Number(1.0) = source
        2, 5, 0, 0, 0, b'n', b'o', b't', b'e', b's', // Text("notes")
        2, 0, 0, 0, 0, // Text("")
    ];

    unsafe extern "C" fn stub_open(_: *const abi::Host) -> *mut c_void {
        1usize as *mut c_void
    }
    unsafe extern "C" fn stub_turn(
        _: *mut c_void,
        _: *const abi::Batch,
        work: *mut abi::Batch,
    ) -> i32 {
        (*work).records = abi::Bytes {
            data: std::ptr::null(),
            length: 0,
        };
        (*work).views = std::ptr::null();
        (*work).view_count = 0;
        0
    }
    unsafe extern "C" fn stub_noop(_: *mut c_void) {}

    static LIB: abi::Library = abi::Library {
        version: abi::VERSION,
        size: std::mem::size_of::<abi::Library>() as u32,
        exports: abi::Bytes {
            data: EXPORTS.as_ptr(),
            length: EXPORTS.len(),
        },
        functions: std::ptr::null(),
        function_count: 0,
        open: stub_open,
        turn: stub_turn,
        release: stub_noop,
        close: stub_noop,
        drop_view: None,
    };

    unsafe extern "C" fn entry(_: *const abi::Platform) -> *const abi::Library {
        &LIB
    }

    static ENTRIES: [abi::Entry; 1] = [entry];

    #[test]
    fn install_refuses_when_compiled_exports_differ_from_expected_sources() {
        // Exact match succeeds.
        let ok = AppLibraries::linked_with_sources(&ENTRIES, "", "notes");
        let mut libs: Libraries<u64> = Libraries::new(|| {});
        unsafe { libs.install(&ok, &abi::Platform::NONE, |_| Ok((NoNetwork, ()))) }.unwrap();

        // Missing expected source is refused naming the source.
        let missing = AppLibraries::linked_with_sources(&ENTRIES, "", "notes\naddNote");
        let mut libs: Libraries<u64> = Libraries::new(|| {});
        let err = unsafe { libs.install(&missing, &abi::Platform::NONE, |_| Ok((NoNetwork, ()))) }
            .unwrap_err();
        assert!(err.contains("addNote"), "{err}");

        // Unexpected exported source is refused naming the source.
        let extra = AppLibraries::linked_with_sources(&ENTRIES, "", "other");
        let mut libs: Libraries<u64> = Libraries::new(|| {});
        let err = unsafe { libs.install(&extra, &abi::Platform::NONE, |_| Ok((NoNetwork, ()))) }
            .unwrap_err();
        assert!(err.contains("other") || err.contains("notes"), "{err}");

        // Library exporting an extra source not in expected list is caught directly.
        static TWO_EXPORTS: &[u8] = &[
            6, 2, 0, 0, 0, // List(2)
            6, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 240, 63, 2, 5, 0, 0, 0, b'n', b'o', b't', b'e',
            b's', 2, 0, 0, 0, 0, // notes
            6, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 240, 63, 2, 5, 0, 0, 0, b'e', b'x', b't', b'r',
            b'a', 2, 0, 0, 0, 0, // extra
        ];
        static TWO_LIB: abi::Library = abi::Library {
            exports: abi::Bytes {
                data: TWO_EXPORTS.as_ptr(),
                length: TWO_EXPORTS.len(),
            },
            ..LIB
        };
        unsafe extern "C" fn two_entry(_: *const abi::Platform) -> *const abi::Library {
            &TWO_LIB
        }
        static TWO_ENTRIES: [abi::Entry; 1] = [two_entry];
        let subset = AppLibraries::linked_with_sources(&TWO_ENTRIES, "", "notes");
        let mut libs: Libraries<u64> = Libraries::new(|| {});
        let err = unsafe { libs.install(&subset, &abi::Platform::NONE, |_| Ok((NoNetwork, ()))) }
            .unwrap_err();
        assert!(err.contains("extra"), "{err}");
    }
}

#[cfg(all(
    test,
    feature = "packages",
    feature = "platform",
    feature = "streams",
    feature = "refresh"
))]
mod step5c_tests;
