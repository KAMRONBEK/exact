//! The HTTP requests of an app with a local collection. Its Swift carrier is the one of any
//! session; these entries reach the collection's view as `transport/carrier.rs` reaches a session.
use super::*;
use exact_apple_session::{running_ms, CarrierRequest, BODY_CEILING};
use exact_engine_api::{Reply, Work};
use exact_engine_origin::Capability;
use exact_loader::{faults::Faults, Exchange, Loader};

pub(super) struct Requests {
    loader: Loader<Capability>,
    /// What the loader started and aborted since the last poll.
    wire: Faults,
    /// Saved answers of `keep` resources, for the launch to open with.
    pub(super) kept: Vec<u8>,
    zero: f64,
}

impl Default for Requests {
    fn default() -> Self {
        Self {
            loader: Loader::new(BODY_CEILING),
            wire: Faults::default(),
            kept: Vec::new(),
            zero: running_ms(),
        }
    }
}

impl Requests {
    /// The cache of answers ages by this clock.
    fn now(&self) -> u64 {
        (running_ms() - self.zero) as u64
    }

    fn pump(&mut self, engine: &mut ViewEngine) -> Vec<(Exchange, Verdict)> {
        let now = self.now();
        self.loader.pump(engine, &mut self.wire, now)
    }

    fn deliver(&mut self, engine: &mut ViewEngine, exchange: &Exchange, reply: Reply) -> Verdict {
        self.pump(engine);
        let queued = self.loader.complete(exchange, reply, self.now());
        if queued != Verdict::Queued {
            return queued;
        }
        let ticket = exchange.info().ticket;
        let mut answered = self.pump(engine).into_iter();
        answered
            .find(|(x, _)| x.info().ticket == ticket)
            .map_or(Verdict::Ended, |(_, verdict)| verdict)
    }
}

impl Presentation {
    /// A reply or a cached answer can write rows, which the collection then owes its store.
    fn requested<T>(&mut self, run: impl FnOnce(&mut Requests, &mut ViewEngine) -> T) -> T {
        let result = run(&mut self.requests, &mut self.started.engine.0);
        self.post_released();
        self.prune();
        result
    }
}

type Start = extern "C" fn(*mut c_void, *mut c_void, u32);
type Abort = extern "C" fn(*mut c_void, u64);

// `start` takes ownership of each request; `abort` borrows a ticket.
entry!(exact_carrier_poll(s, context: *mut c_void, start: Start, abort: Abort) -> () {
    s.requested(|requests, engine| requests.pump(engine));
    for exchange in s.requests.wire.take_aborted() {
        abort(context, exchange.info().ticket);
    }
    for work in s.requests.wire.take_started() {
        let asker = s.requests.loader.asker(&work.capability);
        let (picture, limit) = match asker {
            Some(Capability::Engine(asker)) => (
                asker.picture.clone(),
                s.started.engine.0.engine().request_limit(asker),
            ),
            _ => (None, None),
        };
        let request = Box::new(CarrierRequest(picture, work));
        start(context, Box::into_raw(request).cast(), limit.unwrap_or(0));
    }
});

// `request` is live and `reply` transfers ownership.
entry!(exact_carrier_deliver(s, request: *const c_void, reply: *mut c_void, len: *mut usize) -> *const u8 {
    let request = &*request.cast::<CarrierRequest<Work<Exchange>>>();
    let reply = *Box::from_raw(reply.cast::<Reply>());
    let verdict = s.requested(|requests, engine| requests.deliver(engine, &request.1.capability, reply));
    s.output = format!("{verdict:?}").into_bytes();
    *len = s.output.len();
    s.output.as_ptr()
});

// A collection opens with its own clock and wall time. Keep the answers for that entry, and
// report that nothing is open yet.
entry!(exact_carrier_open_kept(s, _url: *const u8, _url_len: usize, kept: *const u8, kept_len: usize) -> bool {
    if !kept.is_null() {
        s.requests.kept = slice::from_raw_parts(kept, kept_len).to_vec();
    }
    false
});

// The host frees the bytes with `exact_carrier_free_bytes`.
entry!(exact_carrier_take_kept(s, len: *mut usize) -> *const u8 {
    let Some(bytes) = s.started.engine.0.take_kept() else {
        *len = 0;
        return ptr::null();
    };
    *len = bytes.len();
    Box::into_raw(bytes.into_boxed_slice()).cast()
});
