//! An actor owns its outstanding exchanges. Only owned bytes leave its worker.
use super::{ActorInstance, IbexActorRuntime};
use crate::capsec::{
    carrier_error_js, http_headroom, http_options, http_response_js, js_str, wrap_frozen_binding,
};
use crate::download;
use crate::upload;
use crate::{carrier::InstallHttp, CapSecResolver, IbexEngine};
use exact_service_authority::CapSecSession;
use exact_service_http::download::Written;
use exact_service_http::upload::{Progress, RequestBody};
use exact_service_http::{
    reply_too_large, AdmittedResponse, CarrierError, ExactHttpCarrier, HttpCalls, HttpResponse,
    HttpTransport,
};
use ibex_bc::CapManifest;
use ibex_value::Value;
use ibex_vm::modules_rt::CapabilityResolver;
use ibex_vm::promise::{alloc_promise, settle_promise, PROMISE_FULFILLED, PROMISE_REJECTED};
use ibex_vm::Vm;
use std::collections::{BTreeMap, VecDeque};
use std::sync::{
    mpsc::{sync_channel, SyncSender},
    Arc, Mutex, Weak,
};
use std::time::{Duration, Instant};

/// The requests that one actor can have out.
const LIMIT: usize = 8;

/// The heap that the objects around a body need, and a little for the code that reads it.
const AROUND_A_BODY: usize = 16 * 1024;

type ResultBytes = Result<(HttpResponse, Option<Written>), CarrierError>;
type Owner = Arc<HttpCalls<()>>;
type SendRequest =
    Box<dyn FnOnce(Arc<dyn HttpTransport>, Option<Owner>, &mut dyn FnMut(Event)) + Send>;

enum Event {
    Complete(ResultBytes),
    Timeout(Weak<()>),
    Head(HttpResponse, SyncSender<u64>, Owner),
    Chunk(u64, Result<Vec<u8>, CarrierError>),
}

/// The numbers name the promise that the reply settles.
pub struct FetchReply(ActorInstance, usize, Event);

impl FetchReply {
    pub fn timed_out(&self) -> bool {
        matches!(self.2, Event::Timeout(_))
    }
}

struct Slot {
    number: u8,
    timed: bool,
}

pub struct Fetch(ActorInstance, Slot, SendRequest);

impl Fetch {
    pub fn has_deadline(&self) -> bool {
        self.1.timed
    }

    pub fn send(self, transport: Arc<dyn HttpTransport>) -> FetchReply {
        let mut reply = None;
        (self.2)(transport, None, &mut |event| reply = Some(event));
        FetchReply(self.0, self.1.number.into(), reply.unwrap())
    }

    /// Keep the transport on this thread. Only an explicit pull may start a body read.
    pub fn dispatch(
        self,
        transport: Arc<dyn HttpTransport>,
        owner: Owner,
        mut post: impl FnMut(FetchReply),
    ) {
        (self.2)(transport, Some(owner), &mut |event| {
            post(FetchReply(self.0.clone(), self.1.number.into(), event))
        });
    }
}

fn request_deadline(vm: &mut Vm, options: Value, stream: bool) -> Result<Option<Instant>, Value> {
    let atom = vm.roots.atoms.intern("exactTimeout");
    let value = ibex_vm::object::get_prop_result(vm, options, atom, None)?;
    if value.is_undefined() {
        return Ok(None);
    }
    if stream {
        return Err(vm.make_type_error("Use exact:http for exactTimeout"));
    }
    let Some(ms) = value
        .as_f64()
        .filter(|n| n.fract() == 0. && (1.0..=30_000.).contains(n))
    else {
        return Err(vm.make_type_error(
            "exactTimeout must be a whole number of milliseconds from 1 through 30000",
        ));
    };
    Ok(Some(Instant::now() + Duration::from_millis(ms as u64)))
}

// One owner covers the entire redirect chain. Only this receiver can post a
// completion, even if the last hop races cancellation or ignores it.
fn timed_fetch(
    deadline: Instant,
    owner: Owner,
    post: &mut dyn FnMut(Event),
    fetch: impl FnOnce() -> ResultBytes + Send,
) {
    if Instant::now() >= deadline {
        return post(Event::Timeout(Weak::new()));
    }
    let running = Arc::new(());
    let cleanup = Arc::downgrade(&running);
    let (tx, rx) = sync_channel(1);
    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .name("exact.actor.deadline".into())
            .spawn_scoped(scope, move || {
                let _running = running;
                let result = fetch();
                let _ = tx.send((Instant::now(), result));
            });
        if let Err(error) = worker {
            return post(Event::Complete(Err(CarrierError::Transport(
                error.to_string(),
            ))));
        }
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok((finished, reply)) if finished < deadline => post(Event::Complete(reply)),
            _ => {
                owner.retain(|_| false);
                post(Event::Timeout(cleanup));
            }
        }
    });
}

fn serve(mut response: AdmittedResponse<'_>, owner: Owner, post: &mut dyn FnMut(Event)) {
    let (pull, requests) = sync_channel(1);
    post(Event::Head(response.head(), pull, owner));
    let mut bytes = [0; 64 * 1024];
    while let Ok(id) = requests.recv() {
        let read = response.read(&mut bytes);
        let done = !matches!(read, Ok(n) if n > 0);
        post(Event::Chunk(id, read.map(|n| bytes[..n].to_vec())));
        if done {
            break;
        }
    }
}

struct Reader {
    slot: usize,
    pull: SyncSender<u64>,
    // The transport holds a weak reference. Dropping the owner interrupts a blocked read.
    _owner: Owner,
    reading: bool,
}

#[derive(Default)]
pub(super) struct Exchanges {
    /// The first block roots the promises. The second holds the response objects that identify readers.
    roots: Option<usize>,
    /// What each request that is out uploads, by the number of its promise.
    out: BTreeMap<usize, Option<Arc<Progress>>>,
    // DNS can outlive a rejected promise. Count its worker until it exits.
    retiring: Vec<Weak<()>>,
    requests: VecDeque<(Slot, SendRequest)>,
    readers: BTreeMap<u64, Reader>,
    next_id: u64,
}

impl Exchanges {
    fn free_slot(&mut self) -> Option<usize> {
        self.retiring.retain(|worker| worker.strong_count() != 0);
        if self.out.len() + self.retiring.len() >= LIMIT {
            return None;
        }
        (0..LIMIT).find(|slot| !self.out.contains_key(slot))
    }

    pub(super) fn open(&mut self, vm: &mut Vm) {
        self.roots = Some(vm.push_root(Value::UNDEFINED));
        for _ in 1..2 * LIMIT {
            vm.push_root(Value::UNDEFINED);
        }
    }

    pub(super) fn pending(&self) -> bool {
        self.out.len() > self.readers.len() || self.readers.values().any(|r| r.reading)
    }

    fn close(&mut self, vm: &mut Vm, id: u64) {
        let reader = self.readers.remove(&id).unwrap();
        self.out.remove(&reader.slot);
        vm.roots.handles[self.roots.unwrap() + LIMIT + reader.slot] = Value::UNDEFINED;
        if reader.reading {
            self.resolve(vm, reader.slot, Ok(Value::UNDEFINED));
        }
    }

    fn read(&mut self, vm: &mut Vm, args: &[Value]) -> Result<Value, Value> {
        // Only the holder of this response may pull or cancel it. The worker's id stays native.
        let cancel = args.get(1) == Some(&Value::TRUE);
        let reader = self
            .readers
            .iter_mut()
            .find(|(_, r)| args.first() == Some(&vm.root_at(self.roots.unwrap() + LIMIT + r.slot)));
        if cancel {
            if let Some((&id, _)) = reader {
                self.close(vm, id);
            }
            return Ok(Value::UNDEFINED);
        }
        let Some((&id, reader)) = reader else {
            return Err(vm.make_type_error("This response body is closed"));
        };
        let slot = reader.slot;
        if reader.reading {
            return Err(vm.make_type_error("Await the previous read"));
        }
        let promise = alloc_promise(vm).map_err(|_| vm.make_range_error("out of memory"))?;
        if reader.pull.try_send(id).is_err() {
            return Err(vm.make_type_error("HTTP response interrupted"));
        }
        reader.reading = true;
        let value = Value::from_object(promise);
        vm.roots.handles[self.roots.unwrap() + slot] = value;
        Ok(value)
    }

    fn settle(&mut self, vm: &mut Vm, number: usize, event: Event) {
        let result = match event {
            Event::Timeout(cleanup) => {
                self.retiring.push(cleanup);
                self.out.remove(&number);
                vm.alloc_str("Timeout")
                    .map_err(|_| vm.make_range_error("out of memory"))
                    .and_then(|kind| wrap_frozen_binding(vm, &[("kind", Value::from_string(kind))]))
                    .and_then(Err)
            }
            Event::Complete(reply) => {
                self.out.remove(&number);
                match reply.and_then(|(response, written)| Ok((fitting(vm, response)?, written))) {
                    Ok((response, written)) => http_response_js(vm, response, written),
                    Err(error) => Err(carrier_error_js(vm, error)),
                }
            }
            Event::Head(head, pull, owner) => {
                self.next_id += 1;
                let id = self.next_id;
                let result = fitting(vm, head)
                    .map_err(|e| carrier_error_js(vm, e))
                    .and_then(|head| http_response_js(vm, head, None));
                if let Ok(key) = result {
                    vm.roots.handles[self.roots.unwrap() + LIMIT + number] = key;
                    self.out.insert(number, None);
                    self.readers.insert(
                        id,
                        Reader {
                            slot: number,
                            pull,
                            _owner: owner,
                            reading: false,
                        },
                    );
                } else {
                    self.out.remove(&number);
                }
                result
            }
            Event::Chunk(id, chunk) => {
                // A cancelled reader's slot may already belong to another request.
                let Some(reader) = self.readers.get_mut(&id) else {
                    return;
                };
                reader.reading = false;
                let value = match chunk {
                    Ok(bytes) if bytes.is_empty() => Ok(Value::UNDEFINED),
                    Ok(bytes) => room(vm, bytes.len())
                        .map_err(|e| carrier_error_js(vm, e))
                        .and_then(|()| {
                            ibex_vm::typed_array::alloc_array_buffer_from_box(
                                vm,
                                bytes.into_boxed_slice(),
                            )
                            .map(Value::from_object)
                            .map_err(|_| vm.make_range_error("out of memory"))
                        }),
                    Err(error) => Err(carrier_error_js(vm, error)),
                };
                if !matches!(value, Ok(v) if v.is_object()) {
                    self.close(vm, id);
                }
                value
            }
        };
        self.resolve(vm, number, result);
    }

    fn resolve(&self, vm: &mut Vm, number: usize, result: Result<Value, Value>) {
        let root = self.roots.unwrap() + number;
        let (state, value) = match result {
            Ok(value) => (PROMISE_FULFILLED, value),
            Err(error) => (PROMISE_REJECTED, error),
        };
        let promise = vm.root_at(root).as_ptr().unwrap();
        let _ = settle_promise(vm, promise, state, value);
        vm.roots.handles[root] = Value::UNDEFINED;
    }
}

/// Several replies can each fit the memory that was free when their requests left, but not all
/// of them. Refuse one that no longer fits, because running out of memory ends the actor.
fn fitting(vm: &mut Vm, response: HttpResponse) -> Result<HttpResponse, CarrierError> {
    // A character can take two bytes, and a cookie is kept twice.
    let header = |(name, value): &(String, String)| 64 + name.len() + 4 * value.len();
    let headers: usize = response.headers.iter().map(header).sum();
    room(vm, headers + response.body.len())?;
    Ok(response)
}

fn room(vm: &mut Vm, size: usize) -> Result<(), CarrierError> {
    let size = AROUND_A_BODY + size;
    if size > http_headroom(vm) {
        let _ = vm.collect_major();
    }
    let limit = http_headroom(vm);
    if size > limit {
        return Err(CarrierError::HeapBudgetExceeded(reply_too_large(limit)));
    }
    Ok(())
}

#[derive(Clone)]
struct Resolver {
    policy: CapSecResolver,
    session: CapSecSession,
    replies: Result<download::Read, &'static str>,
    exchanges: Arc<Mutex<Exchanges>>,
}

impl CapabilityResolver for Resolver {
    fn allows(&self, package: &str, cap: &str) -> bool {
        self.policy.allows(package, cap)
    }

    fn verify_module_load(
        &self,
        bytes: &[u8],
        manifest: Option<&CapManifest>,
    ) -> Result<(), String> {
        self.policy.verify_module_load(bytes, manifest)
    }

    fn resolve(&mut self, vm: &mut Vm, package: &str, cap: &str) -> Result<Value, Value> {
        if cap != "exact:http" || !self.allows(package, cap) {
            return self.policy.resolve(vm, package, cap);
        }
        let package = package.to_owned();
        let session = self.session.clone();
        let replies = self.replies;
        let exchanges = self.exchanges.clone();
        let (fetch, _) = vm
            .mint_host_cap(
                "exact:http.fetch",
                Box::new(move |vm, _, args| {
                    let Some(url) = args
                        .first()
                        .and_then(|v| js_str(vm, *v))
                        .map(|s| s.into_owned())
                    else {
                        return Err(vm.make_type_error("fetch requires a URL"));
                    };
                    let Some(options) = args.get(1).filter(|v| v.is_object()) else {
                        return Err(vm.make_type_error(
                            "Use await fetch(url, {method, headers, body}) in dataActor",
                        ));
                    };
                    let stream = args.get(2) == Some(&Value::TRUE);
                    // Getters may themselves call fetch. Read all fields before claiming a number.
                    let (deadline, options) = {
                        let mut scope = vm.root_scope();
                        let options = scope.root(*options);
                        let vm = scope.vm();
                        let deadline = request_deadline(vm, vm.root_at(options.index()), stream)?;
                        let replies = if stream {
                            Err("exact:fetch cannot write exactBodyTo. Use exact:http")
                        } else if deadline.is_some() {
                            Err("Omit exactTimeout when using exactBodyTo")
                        } else {
                            replies
                        };
                        let options = vm.root_at(options.index());
                        (deadline, http_options(vm, options, Ok(upload::read), replies, true)?)
                    };
                    let (method, headers, body, to) = options;
                    let mut exchanges = exchanges.lock().unwrap();
                    let Some(roots) = exchanges.roots else {
                        return Err(vm.make_type_error("Call fetch inside the actor source"));
                    };
                    let Some(number) = exchanges.free_slot() else {
                        return Err(vm.make_type_error(&format!(
                            "dataActor has {LIMIT} requests out. Await one before starting another"
                        )));
                    };
                    let promise =
                        alloc_promise(vm).map_err(|_| vm.make_range_error("out of memory"))?;
                    let promise = Value::from_object(promise);
                    vm.roots.handles[roots + number] = promise;
                    let upload = match &body {
                        RequestBody::File(upload) => Some(upload.progress.clone()),
                        RequestBody::Bytes(_) => None,
                    };
                    let limit = http_headroom(vm);
                    let session = session.clone();
                    let package = package.clone();
                    exchanges.out.insert(number, upload);
                    let send: SendRequest = Box::new(move |transport, owner, post| {
                        let http = ExactHttpCarrier::new(session, transport);
                        if !stream {
                            let fetch = move || {
                                http.fetch_to(&package, &url, &method, headers, body, limit, to)
                            };
                            // Scripted replies advance only when the test driver answers.
                            return match (deadline, owner) {
                                (Some(deadline), Some(owner)) => {
                                    timed_fetch(deadline, owner, post, fetch)
                                }
                                _ => post(Event::Complete(fetch())),
                            };
                        }
                        let Some(owner) = owner else {
                            let why = "Run exact:fetch in a Linux app, a standalone Android app or a standalone Apple development app";
                            return post(Event::Complete(Err(CarrierError::InvalidInput(
                                why.into(),
                            ))));
                        };
                        let response = match http
                            .fetch_stream(&package, &url, &method, headers, body, limit)
                        {
                            Ok(response) => response,
                            Err(e) => return post(Event::Complete(Err(e))),
                        };
                        serve(response, owner, post);
                    });
                    let slot = Slot {
                        number: number.try_into().unwrap(),
                        timed: deadline.is_some(),
                    };
                    exchanges.requests.push_back((slot, send));
                    Ok(promise)
                }),
            )
            .map_err(|_| vm.make_range_error("capability table exhausted"))?;
        let fetch = vm.push_root(fetch);
        let exchanges = self.exchanges.clone();
        let progress = vm.mint_host_cap(
            "exact:http.uploadProgress",
            Box::new(move |vm, _, _| {
                let sum = |a: (u64, u64), b: (u64, u64)| (a.0 + b.0, a.1 + b.1);
                let sent = (exchanges.lock().unwrap().out.values().flatten())
                    .filter_map(|upload| upload.read())
                    .reduce(sum);
                let Some((loaded, total)) = sent else {
                    return Ok(Value::UNDEFINED);
                };
                let number = |n: u64| Value::from_f64(n as f64);
                wrap_frozen_binding(vm, &[("loaded", number(loaded)), ("total", number(total))])
            }),
        );
        let progress = progress.map(|(value, _)| vm.push_root(value));
        let exchanges = self.exchanges.clone();
        let read = vm.mint_host_cap(
            "exact:http.readBody",
            Box::new(move |vm, _, args| exchanges.lock().unwrap().read(vm, args)),
        );
        let bindings = match (progress, read) {
            (Ok(progress), Ok((read, _))) => Ok([
                ("fetch", vm.root_at(fetch)),
                ("uploadProgress", vm.root_at(progress)),
                ("readBody", read),
            ]),
            _ => Err(vm.make_range_error("capability table exhausted")),
        };
        vm.pop_roots(fetch);
        wrap_frozen_binding(vm, &bindings?)
    }
}

pub(super) type Install =
    fn(&mut IbexEngine, &InstallHttp, CapSecResolver) -> Arc<Mutex<Exchanges>>;

impl IbexActorRuntime {
    /// Enable only on a worker that dispatches and cancels actor requests.
    pub fn enable_http(&mut self) {
        self.install_http = Some(|engine, http, policy| {
            engine.allow_fetch_profile();
            let exchanges = Arc::default();
            engine.install_resolver(Resolver {
                policy,
                session: http.session.clone(),
                replies: http.replies,
                exchanges: Arc::clone(&exchanges),
            });
            exchanges
        });
    }

    /// The oldest request that the host has not sent yet.
    pub fn take_fetch(&self) -> Option<Fetch> {
        let http = self.realm.as_ref()?.http.as_ref()?;
        let (slot, send) = http.lock().unwrap().requests.pop_front()?;
        Some(Fetch(self.instance(), slot, send))
    }

    pub fn complete_fetch(&mut self, reply: FetchReply) {
        let FetchReply(instance, number, reply) = reply;
        if instance == self.instance {
            self.run_local(super::Input::Fetched(Box::new(move |vm, exchanges| {
                exchanges.settle(vm, number, reply)
            })));
        }
    }
}
