use crate::{
    batch::{self, Events, Work},
    net_ops::{HttpStreamEvent, NetWork},
    service_ops::{
        ServiceError, ServiceOp, ServiceReply, ServiceWork, StreamEvent, StreamKind, StreamSample,
    },
    Activity, AnswerValue, Asked, Failure, Library, Message, Reply, ReplyFailure, Request,
    Services, Table, Token, Waker,
};
use exact_library_abi::{pkg_event, Batch, Bytes};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::c_void,
    sync::{mpsc::Receiver, Arc},
};

struct Call {
    source: String,
    /// `None` once nobody waits for the call or once upgraded to an open stream.
    answer: Option<Box<dyn FnOnce(crate::Answer) + Send>>,
    /// Present when the caller can receive stream lifecycle/sample events.
    stream: Option<Box<dyn FnMut(StreamEvent) + Send>>,
    /// `Some` once the library emitted `EXACT_STREAM_OPEN` for this call.
    stream_kind: Option<StreamKind>,
    /// True once nobody waits for the call (`Message::Drop`).
    dropped: bool,
    wrote: bool,
}

struct Opening {
    app: *mut c_void,
    number: u64,
    calls: BTreeMap<u64, Call>,
    /// The call of each request whose reply has not come, and whether it uses `HTTP_OPEN` streaming.
    requests: BTreeMap<u64, (u64, bool)>,
    /// The call (or `SESSION`) that owns each active timer id.
    timers: BTreeMap<u64, u64>,
    /// The call (or `SESSION`) that owns each active package event/stream subscription id.
    pkg_subs: BTreeMap<u64, u64>,
    /// Open WebSocket ids owned by this library opening (outlive the call that opened them).
    sockets: BTreeSet<u64>,
    last_request: u64,
    last_socket: u64,
    last_handle: u64,
    kept: BTreeMap<u64, Table>,
    events: Events,
    dropped: BTreeSet<u64>,
    /// Whether to run a turn even without events.
    again: bool,
    after_failure: bool,
    answered: bool,
}

pub(crate) struct Worker<S> {
    library: Library,
    services: S,
    waker: &'static Waker,
    activity: Arc<Activity>,
    on_refresh: Option<Arc<dyn Fn(Vec<String>) + Send + Sync>>,
    openings: u64,
    opening: Option<Opening>,
    failed: bool,
    /// Why the library does not open again in this session.
    ended: Option<String>,
}

impl<S: Services> Worker<S> {
    pub fn new(
        library: Library,
        services: S,
        waker: &'static Waker,
        activity: Arc<Activity>,
        on_refresh: Option<Arc<dyn Fn(Vec<String>) + Send + Sync>>,
    ) -> Self {
        Self {
            library,
            services,
            waker,
            activity,
            on_refresh,
            openings: 0,
            opening: None,
            failed: false,
            ended: None,
        }
    }

    pub fn run(mut self, inbox: &Receiver<Message>) {
        let mut taken = 0usize;
        loop {
            let ready = |opening: &Opening| opening.again || !opening.events.is_empty();
            if !self.opening.as_ref().is_some_and(ready) {
                if taken > 0 {
                    self.activity.finish(taken);
                    taken = 0;
                }
                let Ok(message) = inbox.recv() else { break };
                taken += 1;
                if !self.take(message) {
                    break;
                }
            }
            // One message at least, so that a library with full batches still hears that it closes.
            while let Ok(message) = inbox.try_recv() {
                taken += 1;
                if !self.take(message) {
                    self.close("the session closed");
                    self.activity.clear();
                    return;
                }
                if (self.opening.as_ref()).is_some_and(|opening| opening.events.is_chunk_ready()) {
                    break;
                }
            }
            if self.opening.as_ref().is_some_and(ready) {
                self.turn();
                // Drain any replies that completed synchronously during the turn (e.g. fast
                // package/secret/file replies) without dropping back through `activity.finish`
                // and blocking `inbox.recv()`.
                while let Ok(message) = inbox.try_recv() {
                    taken += 1;
                    if !self.take(message) {
                        self.close("the session closed");
                        self.activity.clear();
                        return;
                    }
                    if (self.opening.as_ref())
                        .is_some_and(|opening| opening.events.is_chunk_ready())
                    {
                        break;
                    }
                }
            }
        }
        self.close("the session closed");
        self.activity.clear();
    }

    fn take(&mut self, message: Message) -> bool {
        match message {
            Message::Ask(asked) => self.ask(asked),
            Message::Drop(id) => {
                if let Some(opening) = &mut self.opening {
                    if let Some(call) = opening.calls.get_mut(&id) {
                        if !call.dropped {
                            call.dropped = true;
                            call.answer = None;
                            call.stream = None;
                            opening.events.dropped(id);
                            opening.dropped.insert(id);
                        }
                    }
                }
            }
            Message::Reply(token, reply) => self.reply(token, reply),
            Message::HttpStream(token, event) => {
                if let Some(opening) = &mut self.opening {
                    if opening.number == token.opening
                        && opening.requests.contains_key(&token.request)
                    {
                        if event.is_terminal() {
                            opening.requests.remove(&token.request);
                        }
                        opening
                            .events
                            .http_stream(token.request, event, &mut opening.last_handle);
                    }
                }
            }
            Message::TransferEvent(opening_opt, event) => {
                if let Some(opening) = &mut self.opening {
                    if opening_opt.is_none_or(|n| n == opening.number) {
                        opening.events.transfer_event(event);
                    }
                }
            }
            Message::WsEvent(opening_num, socket, event) => {
                if let Some(opening) = &mut self.opening {
                    if opening.number == opening_num && opening.sockets.contains(&socket) {
                        if event.is_terminal() {
                            opening.sockets.remove(&socket);
                        }
                        opening
                            .events
                            .ws_event(socket, event, &mut opening.last_handle);
                    }
                }
            }
            Message::TimerFired(opening_num, timer_id) => {
                if let Some(opening) = &mut self.opening {
                    if opening.number == opening_num && opening.timers.remove(&timer_id).is_some() {
                        opening.events.timer_fired(timer_id);
                    }
                }
            }
            Message::Life(opening_opt, event) => {
                if let Some(opening) = &mut self.opening {
                    if opening_opt.is_none_or(|n| n == opening.number) {
                        opening.events.life(event);
                    }
                }
            }
            Message::FileChanged(opening_num, event) => {
                if let Some(opening) = &mut self.opening {
                    if opening.number == opening_num {
                        opening.events.file_changed(event);
                    }
                }
            }
            Message::PackageEvent(opening_num, event) => {
                if let Some(opening) = &mut self.opening {
                    if opening.number == opening_num && opening.pkg_subs.contains_key(&event.sub_id)
                    {
                        if matches!(event.kind, pkg_event::END | pkg_event::ERROR) {
                            opening.pkg_subs.remove(&event.sub_id);
                        }
                        opening
                            .events
                            .package_event(event, &mut opening.last_handle);
                    }
                }
            }
            Message::StreamDemand(call_id, credits) => {
                if let Some(opening) = &mut self.opening {
                    if opening.calls.get(&call_id).is_some_and(|c| {
                        !c.dropped && matches!(c.stream_kind, Some(StreamKind::Every { .. }))
                    }) {
                        opening.events.stream_demand(call_id, credits);
                    }
                }
            }
            Message::ServiceReply(token, reply) => {
                if let Some(opening) = &mut self.opening {
                    if opening.number == token.opening
                        && opening.requests.remove(&token.request).is_some()
                    {
                        opening.events.service_reply(
                            token.request,
                            reply,
                            &mut opening.last_handle,
                        );
                    }
                }
            }
            Message::Wake(number) => {
                self.waker.heard();
                if let Some(opening) = &mut self.opening {
                    opening.again |= opening.number == number;
                }
            }
            Message::Reset(why) => {
                self.failed = false;
                self.ended = None;
                self.close(&why);
            }
            Message::Close => return false,
        }
        true
    }

    fn ask(&mut self, asked: Asked) {
        if self.opening.is_none() {
            if let Err(why) = self.open() {
                return (asked.answer)(Err(Failure::Unavailable(why)));
            }
        }
        let opening = self.opening.as_mut().expect("an open library");
        let tables = asked.tables.into_iter().map(|table| {
            opening.last_handle += 1;
            (opening.last_handle, table)
        });
        let tables = tables.collect();
        opening
            .events
            .call(asked.id, &asked.source, &asked.args, tables);
        opening.calls.insert(
            asked.id,
            Call {
                source: asked.source,
                answer: Some(asked.answer),
                stream: asked.stream,
                stream_kind: None,
                dropped: false,
                wrote: false,
            },
        );
    }

    fn open(&mut self) -> Result<(), String> {
        if let Some(why) = &self.ended {
            return Err(why.clone());
        }
        self.openings += 1;
        let host = self.waker.host(self.openings);
        // SAFETY: the table is a library's, and only this thread calls it.
        let app = unsafe { (self.library.table.open)(&host) };
        if app.is_null() {
            let why = "the library could not start".to_owned();
            if std::mem::replace(&mut self.failed, true) {
                self.ended = Some(why.clone());
            }
            return Err(why);
        }
        let mut events = Events::default();
        events.opened(self.failed);
        self.opening = Some(Opening {
            app,
            number: self.openings,
            calls: BTreeMap::new(),
            requests: BTreeMap::new(),
            timers: BTreeMap::new(),
            pkg_subs: BTreeMap::new(),
            sockets: BTreeSet::new(),
            last_request: 0,
            last_socket: 0,
            last_handle: 0,
            kept: BTreeMap::new(),
            events,
            dropped: BTreeSet::new(),
            again: false,
            after_failure: self.failed,
            answered: false,
        });
        Ok(())
    }

    fn reply(&mut self, token: Token, reply: Result<Reply, ReplyFailure>) {
        let Some(opening) = &mut self.opening else {
            return;
        };
        if opening.number == token.opening {
            if let Some((_, streamed)) = opening.requests.remove(&token.request) {
                if streamed {
                    match reply {
                        Ok(Reply {
                            status,
                            headers,
                            body,
                        }) => {
                            opening.events.http_stream(
                                token.request,
                                HttpStreamEvent::Head { status, headers },
                                &mut opening.last_handle,
                            );
                            opening.events.http_stream(
                                token.request,
                                HttpStreamEvent::Chunk {
                                    bytes: (!body.is_empty()).then_some(body),
                                    done: true,
                                },
                                &mut opening.last_handle,
                            );
                        }
                        Err(ReplyFailure { kind, reason }) => {
                            opening.events.http_stream(
                                token.request,
                                HttpStreamEvent::Failed { kind, reason },
                                &mut opening.last_handle,
                            );
                        }
                    }
                } else {
                    opening.last_handle += 1;
                    let handle = opening.last_handle;
                    opening.events.reply(token.request, reply, handle);
                }
            }
        }
    }

    fn turn(&mut self) {
        let opening = self.opening.as_mut().expect("an open library");
        opening.again = false;
        let mut events = std::mem::take(&mut opening.events);
        if let Some(sample) = self.services.clock() {
            events.prepend_clock(sample);
        }
        let dropped = std::mem::take(&mut opening.dropped);
        match opening.run(&self.library, &events) {
            Ok(work) => {
                let reopen = work.iter().any(|work| matches!(work, Work::Reopen));
                for work in work {
                    // A library that closes starts nothing new.
                    if !reopen
                        || matches!(
                            work,
                            Work::Answer(..)
                                | Work::AnswerView(..)
                                | Work::AnswerHandle(..)
                                | Work::StreamEnd(..)
                                | Work::Fail(..)
                        )
                    {
                        opening.start(
                            work,
                            &events,
                            &mut self.services,
                            &self.library,
                            self.on_refresh.as_deref(),
                        );
                    }
                }
                if !dropped.is_empty() {
                    opening.calls.retain(|id, _| !dropped.contains(id));
                    let stopped = |_: &u64, (call, _): &mut (u64, bool)| dropped.contains(call);
                    for (request, (call, _)) in opening.requests.extract_if(.., stopped) {
                        let opening = opening.number;
                        self.services.stop(Token {
                            opening,
                            request,
                            call,
                        });
                    }
                    let stopped_timers = |_: &u64, call: &mut u64| dropped.contains(call);
                    for (timer_id, _) in opening.timers.extract_if(.., stopped_timers) {
                        self.services.service(ServiceOp::TimerClear {
                            opening: opening.number,
                            timer_id,
                        });
                    }
                    let stopped_subs = |_: &u64, call: &mut u64| dropped.contains(call);
                    for (sub_id, _) in opening.pkg_subs.extract_if(.., stopped_subs) {
                        self.services.service(ServiceOp::PackageUnsubscribe {
                            opening: opening.number,
                            sub_id,
                        });
                    }
                }
                if reopen {
                    self.failed = false;
                    self.close("the app closed its library");
                }
            }
            Err(why) => {
                if opening.after_failure && !opening.answered {
                    self.ended = Some(why.clone());
                }
                self.failed = true;
                self.close(&why);
            }
        }
    }

    fn close(&mut self, why: &str) {
        let Some(opening) = self.opening.take() else {
            return;
        };
        for (request, (call, _)) in opening.requests {
            let opening = opening.number;
            self.services.stop(Token {
                opening,
                request,
                call,
            });
        }
        for (sub_id, _) in opening.pkg_subs {
            self.services.service(ServiceOp::PackageUnsubscribe {
                opening: opening.number,
                sub_id,
            });
        }
        self.services.close_opening(opening.number);
        // SAFETY: `app` is open, and nothing uses it after this call. What the library kept is
        // freed after it, with `opening`.
        unsafe { (self.library.table.close)(opening.app) };
        for mut call in opening.calls.into_values() {
            let why = why.to_owned();
            let failure = match call.wrote {
                true => Failure::Unknown(why),
                false => Failure::Unavailable(why),
            };
            if call.stream_kind.is_some() {
                if let Some(mut stream) = call.stream.take() {
                    stream(StreamEvent::Failed(failure));
                }
            } else if let Some(answer) = call.answer.take() {
                answer(Err(failure));
            }
        }
    }
}

impl Opening {
    /// Run one turn, and give its work once all of it is known to be allowed.
    fn run(&mut self, library: &Library, events: &Events) -> Result<Vec<Work>, String> {
        let mut out = Batch {
            records: Bytes {
                data: std::ptr::null(),
                length: 0,
            },
            views: std::ptr::null(),
            view_count: 0,
        };
        let table = library.table;
        // SAFETY: `app` is open, and the events are valid until the call returns.
        let code = events.with(|batch| unsafe { (table.turn)(self.app, batch, &mut out) });
        if code != 0 {
            return Err(format!("the library failed with code {code}"));
        }
        // SAFETY: the work of a turn that returned 0 is valid until `release`; nonzero handles
        // stay valid until `drop_view`.
        let copied = unsafe { batch::copied(&out, library.drop_view()) };
        unsafe { (table.release)(self.app) };
        let refused =
            |why: &dyn std::fmt::Display| format!("the library's work was refused: {why}");
        let (records, views) = copied.map_err(|why| refused(&why))?;
        let work = batch::work(&records, &views).map_err(|why| refused(&why))?;
        self.check(&work, events).map_err(|why| refused(&why))?;
        Ok(work)
    }

    fn check(&self, work: &[Work], events: &Events) -> Result<(), &'static str> {
        let mut answered = BTreeSet::new();
        let mut opened_streams = BTreeSet::new();
        let mut kept: Option<BTreeSet<u64>> = None;
        let mut timers: Option<BTreeSet<u64>> = None;
        let mut pkg_subs: Option<BTreeSet<u64>> = None;
        let mut last_request = self.last_request;
        let mut last_socket = self.last_socket;
        for work in work {
            let waits = |id: &u64, answered: &BTreeSet<u64>| {
                self.calls.contains_key(id) && !answered.contains(id)
            };
            let is_stream = |id: &u64, opened_streams: &BTreeSet<u64>| {
                opened_streams.contains(id)
                    || self
                        .calls
                        .get(id)
                        .is_some_and(|call| call.stream_kind.is_some())
            };
            match work {
                Work::Answer(id, _) | Work::AnswerView(id, _) => {
                    if !waits(id, &answered) || is_stream(id, &opened_streams) {
                        return Err("an answer to a call that does not wait");
                    }
                    answered.insert(*id);
                }
                Work::AnswerHandle(id, handle) => {
                    if !waits(id, &answered) || is_stream(id, &opened_streams) {
                        return Err("an answer to a call that does not wait");
                    }
                    let has_kept = kept
                        .as_ref()
                        .map_or_else(|| self.kept.contains_key(handle), |s| s.contains(handle));
                    if events.viewed(*handle).is_none() && !has_kept {
                        return Err("it answers with a handle that it does not hold");
                    }
                    answered.insert(*id);
                }
                Work::Fail(id, ..) => {
                    if !waits(id, &answered) {
                        return Err("an answer to a call that does not wait");
                    }
                    answered.insert(*id);
                }
                Work::StreamOpen { call, .. } => {
                    if !waits(call, &answered) || is_stream(call, &opened_streams) {
                        return Err("a stream open for a call that does not wait");
                    }
                    opened_streams.insert(*call);
                }
                Work::StreamEmit(call, _) | Work::StreamEmitView(call, _, _) => {
                    if !waits(call, &answered) || !is_stream(call, &opened_streams) {
                        return Err("a stream sample for a call that is not an open stream");
                    }
                }
                Work::StreamEmitHandle(call, handle, _) => {
                    if !waits(call, &answered) || !is_stream(call, &opened_streams) {
                        return Err("a stream sample for a call that is not an open stream");
                    }
                    let has_kept = kept
                        .as_ref()
                        .map_or_else(|| self.kept.contains_key(handle), |s| s.contains(handle));
                    if events.viewed(*handle).is_none() && !has_kept {
                        return Err("it streams a handle that it does not hold");
                    }
                }
                Work::StreamEnd(call) => {
                    if !waits(call, &answered) || !is_stream(call, &opened_streams) {
                        return Err("a stream end for a call that is not an open stream");
                    }
                    answered.insert(*call);
                }
                Work::Refresh(_) => {}
                Work::Send(id, request, _) => {
                    if *id != exact_library_abi::SESSION && !waits(id, &answered) {
                        return Err("a request for a call that does not wait");
                    }
                    if *request <= last_request {
                        return Err("the number of a request is used twice");
                    }
                    last_request = *request;
                }
                Work::Keep(handle) => {
                    let set = kept.get_or_insert_with(|| self.kept.keys().copied().collect());
                    if events.viewed(*handle).is_none() && !set.contains(handle) {
                        return Err("it keeps a handle that it was not given");
                    }
                    set.insert(*handle);
                }
                Work::Release(handle) => {
                    let set = kept.get_or_insert_with(|| self.kept.keys().copied().collect());
                    if !set.remove(handle) {
                        return Err("it releases a handle that it does not keep");
                    }
                }
                Work::Again | Work::Reopen => {}
                Work::Service(op) => match op {
                    ServiceWork::TimerSet { call, timer_id, .. } => {
                        if *call != exact_library_abi::SESSION && !waits(call, &answered) {
                            return Err("a timer for a call that does not wait");
                        }
                        let set =
                            timers.get_or_insert_with(|| self.timers.keys().copied().collect());
                        if !set.insert(*timer_id) {
                            return Err("the number of a timer is already active");
                        }
                    }
                    ServiceWork::TimerClear { timer_id } => {
                        let set =
                            timers.get_or_insert_with(|| self.timers.keys().copied().collect());
                        set.remove(timer_id);
                    }
                    ServiceWork::PackageSubscribe { call, sub_id, .. } => {
                        if *call != exact_library_abi::SESSION && !waits(call, &answered) {
                            return Err("a package subscription for a call that does not wait");
                        }
                        let set =
                            pkg_subs.get_or_insert_with(|| self.pkg_subs.keys().copied().collect());
                        if !set.insert(*sub_id) {
                            return Err("the number of a package subscription is already active");
                        }
                    }
                    ServiceWork::PackageUnsubscribe { sub_id } => {
                        let set =
                            pkg_subs.get_or_insert_with(|| self.pkg_subs.keys().copied().collect());
                        set.remove(sub_id);
                    }
                    ServiceWork::LifeBeginTask { call, request, .. }
                    | ServiceWork::Secret { call, request, .. }
                    | ServiceWork::File { call, request, .. }
                    | ServiceWork::Bg { call, request, .. }
                    | ServiceWork::PackageCall { call, request, .. }
                    | ServiceWork::PlatformMain { call, request, .. } => {
                        if *call != exact_library_abi::SESSION && !waits(call, &answered) {
                            return Err("a request for a call that does not wait");
                        }
                        if *request <= last_request {
                            return Err("the number of a request is used twice");
                        }
                        last_request = *request;
                    }
                    ServiceWork::LifeEndTask { .. } => {}
                },
                Work::Net(op) => match op {
                    NetWork::HttpOpen { call, request, .. }
                    | NetWork::Transfer { call, request, .. } => {
                        if *call != exact_library_abi::SESSION && !waits(call, &answered) {
                            return Err("a request for a call that does not wait");
                        }
                        if *request <= last_request {
                            return Err("the number of a request is used twice");
                        }
                        last_request = *request;
                    }
                    NetWork::WsConnect { call, socket, .. } => {
                        if *call != exact_library_abi::SESSION && !waits(call, &answered) {
                            return Err("a socket for a call that does not wait");
                        }
                        if *socket <= last_socket {
                            return Err("the number of a socket is used twice");
                        }
                        last_socket = *socket;
                    }
                    NetWork::HttpRead { .. }
                    | NetWork::HttpBodyChunk { .. }
                    | NetWork::HttpCancel { .. }
                    | NetWork::WsSend { .. }
                    | NetWork::WsRead { .. }
                    | NetWork::WsClose { .. } => {}
                },
            }
        }
        Ok(())
    }

    fn start(
        &mut self,
        work: Work,
        events: &Events,
        services: &mut impl Services,
        library: &Library,
        on_refresh: Option<&(dyn Fn(Vec<String>) + Send + Sync)>,
    ) {
        // A loss-tolerant sender has space again as soon as the session
        // took a sample, even when the screen has not read it yet.
        if let Work::StreamEmit(id, _)
        | Work::StreamEmitView(id, ..)
        | Work::StreamEmitHandle(id, ..) = &work
        {
            if self
                .calls
                .get(id)
                .is_some_and(|entry| matches!(entry.stream_kind, Some(StreamKind::Recent { .. })))
            {
                self.events.stream_demand(*id, 1);
            }
        }
        match work {
            Work::Answer(id, value) => self.answer(id, Ok(AnswerValue::Bytes(value))),
            Work::AnswerView(id, table) => self.answer(id, Ok(AnswerValue::Table(table))),
            Work::AnswerHandle(id, handle) => {
                let table = self
                    .kept
                    .get(&handle)
                    .or_else(|| events.viewed(handle))
                    .expect("a checked handle")
                    .clone();
                self.answer(id, Ok(AnswerValue::Table(table)));
            }
            Work::Fail(id, code, message) => self.fail_call(id, Failure::App { code, message }),
            Work::StreamOpen { call, kind } => {
                if let Some(entry) = self.calls.get_mut(&call) {
                    let kind = library
                        .exports()
                        .iter()
                        .find(|e| !e.function && e.name == entry.source)
                        .map_or(kind, |e| kind.declared(&e.digest));
                    entry.stream_kind = Some(kind);
                    if let Some(stream) = entry.stream.as_mut() {
                        entry.answer = None;
                        stream(StreamEvent::Opened { kind });
                    } else {
                        let source = entry.source.clone();
                        let answer = entry.answer.take();
                        entry.dropped = true;
                        self.events.dropped(call);
                        self.dropped.insert(call);
                        if let Some(answer) = answer {
                            answer(Err(Failure::Unavailable(format!(
                                "source `{source}` opened a stream, which this caller cannot receive"
                            ))));
                        }
                    }
                }
            }
            Work::StreamEmit(call, bytes) => {
                self.answered = true;
                if let Some(entry) = self.calls.get_mut(&call) {
                    if let Some(stream) = entry.stream.as_mut() {
                        stream(StreamEvent::Sample(StreamSample::Bytes(bytes)));
                    }
                }
            }
            Work::StreamEmitView(call, table, is_bytes) => {
                self.answered = true;
                if let Some(entry) = self.calls.get_mut(&call) {
                    if let Some(stream) = entry.stream.as_mut() {
                        let sample = if is_bytes {
                            StreamSample::RawBytes(table)
                        } else {
                            StreamSample::Table(table)
                        };
                        stream(StreamEvent::Sample(sample));
                    }
                }
            }
            Work::StreamEmitHandle(call, handle, is_bytes) => {
                self.answered = true;
                let table = self
                    .kept
                    .get(&handle)
                    .or_else(|| events.viewed(handle))
                    .expect("a checked handle")
                    .clone();
                if let Some(entry) = self.calls.get_mut(&call) {
                    if let Some(stream) = entry.stream.as_mut() {
                        let sample = if is_bytes {
                            StreamSample::RawBytes(table)
                        } else {
                            StreamSample::Table(table)
                        };
                        stream(StreamEvent::Sample(sample));
                    }
                }
            }
            Work::StreamEnd(call) => {
                self.answered = true;
                if let Some(mut entry) = self.calls.remove(&call) {
                    if let Some(mut stream) = entry.stream.take() {
                        stream(StreamEvent::Ended);
                    }
                }
            }
            Work::Refresh(names) => {
                if let Some(cb) = on_refresh {
                    let owned: Vec<String> = if names.is_empty() {
                        library.sources().map(str::to_owned).collect()
                    } else {
                        names
                            .into_iter()
                            .filter(|n| library.sources().any(|s| s == n))
                            .collect()
                    };
                    if !owned.is_empty() {
                        cb(owned);
                    }
                }
            }
            Work::Send(id, number, request) => self.send(id, number, request, services),
            Work::Keep(handle) => {
                if !self.kept.contains_key(&handle) {
                    if let Some(table) = events.viewed(handle) {
                        self.kept.insert(handle, table.clone());
                    }
                }
                self.events.kept(handle, true);
            }
            Work::Release(handle) => {
                self.kept.remove(&handle);
            }
            Work::Again => self.again = true,
            Work::Reopen => {}
            Work::Service(op) => self.start_service(op, services),
            Work::Net(op) => self.start_net(op, services),
        }
    }

    fn start_net(&mut self, op: NetWork, services: &mut impl Services) {
        let opening = self.number;
        match op {
            NetWork::HttpOpen { call, request, req } => {
                self.last_request = request;
                if call != exact_library_abi::SESSION {
                    let entry = self.calls.get_mut(&call).expect("a checked call");
                    if entry.dropped {
                        let reason = "nobody waits for this call any more".to_owned();
                        self.events.http_stream(
                            request,
                            HttpStreamEvent::Failed {
                                kind: exact_library_abi::net_error_kind::CANCELLED,
                                reason,
                            },
                            &mut self.last_handle,
                        );
                        return;
                    }
                    entry.wrote |= req.writes();
                }
                self.requests.insert(request, (call, true));
                services.service(ServiceOp::HttpOpen {
                    token: Token {
                        opening,
                        request,
                        call,
                    },
                    req,
                });
            }
            NetWork::HttpRead { request } => {
                if self.requests.contains_key(&request) {
                    services.service(ServiceOp::HttpRead { opening, request });
                }
            }
            NetWork::HttpBodyChunk {
                request,
                bytes,
                eof,
            } => {
                if self.requests.contains_key(&request) {
                    services.service(ServiceOp::HttpBodyChunk {
                        opening,
                        request,
                        bytes,
                        eof,
                    });
                }
            }
            NetWork::HttpCancel { request } => {
                if self.requests.remove(&request).is_some() {
                    services.service(ServiceOp::HttpCancel { opening, request });
                }
            }
            NetWork::Transfer { call, request, req } => {
                let is_write = matches!(
                    req.action,
                    exact_library_abi::transfer_action::START_UPLOAD
                        | exact_library_abi::transfer_action::CANCEL
                ) || (req.action
                    == exact_library_abi::transfer_action::START_DOWNLOAD
                    && transfer_extra_writes(&req.extra));
                if is_write && call != exact_library_abi::SESSION {
                    if let Some(entry) = self.calls.get_mut(&call) {
                        entry.wrote = true;
                    }
                }
                if let Some(token) = self
                    .admit_service_request(call, request, |err| ServiceReply::Transfer(Err(err)))
                {
                    services.service(ServiceOp::Transfer { token, req });
                }
            }
            NetWork::WsConnect { call, socket, req } => {
                self.last_socket = socket;
                if call != exact_library_abi::SESSION
                    && self.calls.get(&call).is_none_or(|entry| entry.dropped)
                {
                    self.events.ws_event(
                        socket,
                        crate::net_ops::WsEventWire::Failed {
                            kind: exact_library_abi::net_error_kind::CANCELLED,
                            reason: "nobody waits for this call any more".into(),
                            status: None,
                            headers: Vec::new(),
                        },
                        &mut self.last_handle,
                    );
                    return;
                }
                self.sockets.insert(socket);
                services.service(ServiceOp::WsConnect {
                    opening,
                    call,
                    socket,
                    req,
                });
            }
            NetWork::WsSend {
                socket,
                seq,
                kind,
                payload,
            } => {
                if self.sockets.contains(&socket) {
                    services.service(ServiceOp::WsSend {
                        opening,
                        socket,
                        seq,
                        kind,
                        payload,
                    });
                }
            }
            NetWork::WsRead { socket, credits } => {
                if self.sockets.contains(&socket) {
                    services.service(ServiceOp::WsRead {
                        opening,
                        socket,
                        credits,
                    });
                }
            }
            NetWork::WsClose {
                socket,
                code,
                reason,
            } => {
                if self.sockets.contains(&socket) {
                    services.service(ServiceOp::WsClose {
                        opening,
                        socket,
                        code,
                        reason,
                    });
                }
            }
        }
    }

    fn start_service(&mut self, op: ServiceWork, services: &mut impl Services) {
        let opening = self.number;
        match op {
            ServiceWork::TimerSet {
                call,
                timer_id,
                delay,
            } => {
                if call != exact_library_abi::SESSION
                    && self.calls.get(&call).is_none_or(|entry| entry.dropped)
                {
                    return;
                }
                self.timers.insert(timer_id, call);
                services.service(ServiceOp::TimerSet {
                    opening,
                    call,
                    timer_id,
                    delay,
                });
            }
            ServiceWork::TimerClear { timer_id } => {
                if self.timers.remove(&timer_id).is_some() {
                    services.service(ServiceOp::TimerClear { opening, timer_id });
                }
            }
            ServiceWork::LifeEndTask { task_id } => {
                services.service(ServiceOp::LifeEndTask { opening, task_id });
            }
            ServiceWork::LifeBeginTask {
                call,
                request,
                name,
            } => {
                if let Some(token) = self
                    .admit_service_request(call, request, |err| ServiceReply::LifeTask(Err(err)))
                {
                    services.service(ServiceOp::LifeBeginTask { token, name });
                }
            }
            ServiceWork::Secret { call, request, req } => {
                if let Some(token) =
                    self.admit_service_request(call, request, |err| ServiceReply::Secret(Err(err)))
                {
                    services.service(ServiceOp::Secret { token, req });
                }
            }
            ServiceWork::File { call, request, req } => {
                if let Some(token) =
                    self.admit_service_request(call, request, |err| ServiceReply::File(Err(err)))
                {
                    services.service(ServiceOp::File { token, req });
                }
            }
            ServiceWork::Bg { call, request, req } => {
                if let Some(token) =
                    self.admit_service_request(call, request, |err| ServiceReply::Bg(Err(err)))
                {
                    services.service(ServiceOp::Bg { token, req });
                }
            }
            ServiceWork::PackageCall { call, request, req } => {
                if let Some(token) =
                    self.admit_service_request(call, request, |err| ServiceReply::Package(Err(err)))
                {
                    services.service(ServiceOp::PackageCall { token, req });
                }
            }
            ServiceWork::PackageSubscribe { call, sub_id, req } => {
                if call != exact_library_abi::SESSION
                    && self.calls.get(&call).is_none_or(|entry| entry.dropped)
                {
                    return;
                }
                self.pkg_subs.insert(sub_id, call);
                services.service(ServiceOp::PackageSubscribe {
                    opening,
                    call,
                    sub_id,
                    req,
                });
            }
            ServiceWork::PackageUnsubscribe { sub_id } => {
                if self.pkg_subs.remove(&sub_id).is_some() {
                    services.service(ServiceOp::PackageUnsubscribe { opening, sub_id });
                }
            }
            ServiceWork::PlatformMain {
                call,
                request,
                closure,
            } => {
                if let Some(token) = self.admit_service_request(call, request, |err| {
                    ServiceReply::PlatformMain(Err(err))
                }) {
                    services.service(ServiceOp::PlatformMain { token, closure });
                }
                // If `admit_service_request` returned `None`, `closure` drops here running `drop_ctx`.
            }
        }
    }

    fn admit_service_request(
        &mut self,
        call: u64,
        request: u64,
        dropped_reply: impl FnOnce(ServiceError) -> ServiceReply,
    ) -> Option<Token> {
        self.last_request = request;
        if call != exact_library_abi::SESSION {
            let entry = self.calls.get(&call).expect("a checked call");
            if entry.dropped {
                let err = ServiceError::new("E_CANCELLED", "nobody waits for this call any more");
                self.events
                    .service_reply(request, dropped_reply(err), &mut self.last_handle);
                return None;
            }
        }
        self.requests.insert(request, (call, false));
        Some(Token {
            opening: self.number,
            request,
            call,
        })
    }

    fn answer(&mut self, id: u64, value: crate::Answer) {
        self.answered = true;
        let call = self.calls.remove(&id).expect("a checked call");
        if let Some(answer) = call.answer {
            answer(value);
        }
    }

    fn fail_call(&mut self, id: u64, failure: Failure) {
        self.answered = true;
        let mut call = self.calls.remove(&id).expect("a checked call");
        if call.stream_kind.is_some() {
            if let Some(mut stream) = call.stream.take() {
                stream(StreamEvent::Failed(failure));
            }
        } else if let Some(answer) = call.answer.take() {
            answer(Err(failure));
        }
    }

    fn send(&mut self, id: u64, number: u64, request: Request, services: &mut impl Services) {
        self.last_request = number;
        if id != exact_library_abi::SESSION {
            let call = self.calls.get_mut(&id).expect("a checked call");
            if call.dropped {
                let reason = "nobody waits for this call any more".to_owned();
                return self.events.reply(number, Err(reason.into()), 0);
            }
            call.wrote |= request.writes();
        }
        self.requests.insert(number, (id, false));
        let opening = self.number;
        services.send(
            Token {
                opening,
                request: number,
                call: id,
            },
            request,
        );
    }
}

fn transfer_extra_writes(extra: &[u8]) -> bool {
    let Ok(exact_plan::Value::List(items)) = exact_plan::Value::from_bytes(extra) else {
        return false;
    };
    let Some(method) = items.first().and_then(|v| v.as_str()) else {
        return false;
    };
    let headers: Vec<(String, String)> = match items.get(2) {
        Some(exact_plan::Value::List(pairs)) => pairs
            .iter()
            .filter_map(|p| match p {
                exact_plan::Value::List(f) if f.len() == 2 => {
                    Some((f[0].as_str()?.to_owned(), f[1].as_str()?.to_owned()))
                }
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    crate::net_ops::is_write_http(method, &headers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_library_fixtures::exact_library_notes_c;
    use exact_plan::Value;
    use std::sync::mpsc::channel;

    struct Nothing;

    impl Services for Nothing {
        fn send(&mut self, _: Token, _: Request) {}
        fn stop(&mut self, _: Token) {}
        fn close_opening(&mut self, _: u64) {}
        fn clock(&mut self) -> Option<crate::ClockSample> {
            None
        }
        fn service(&mut self, _: ServiceOp) {}
    }

    #[test]
    fn only_the_open_library_can_ask_for_a_turn() {
        // SAFETY: a library's own table.
        let library =
            unsafe { Library::new(exact_library_notes_c(&exact_library_abi::Platform::NONE)) }
                .unwrap();
        let activity = Activity::new(None);
        let mut worker = Worker::new(
            library,
            Nothing,
            Waker::new(channel().0, activity.clone()),
            activity,
            None,
        );
        let ask = |source: &str| {
            Message::Ask(Asked {
                id: 1,
                source: source.into(),
                args: Value::list(vec![]).to_bytes(),
                tables: Vec::new(),
                answer: Box::new(|_| ()),
                stream: None,
            })
        };
        worker.take(ask("crash"));
        worker.turn();
        worker.take(ask("count"));
        worker.turn();
        worker.take(Message::Wake(1));
        assert!(!worker.opening.as_ref().unwrap().again);
        worker.take(Message::Wake(2));
        assert!(worker.opening.as_ref().unwrap().again);
        worker.close("the test ended");
    }
}
