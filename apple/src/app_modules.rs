//! Session-owned Swift calls. Only a copy of a call's data crosses the main-actor boundary.
//! The engine retains sole authority to admit a reply (LLP 1172.008.003 D4).
use super::{let_or_return, return_if, CoreEngine, Session};
use exact_engine_api::{
    Call, CallFailure, CallFailureKind, CapabilityInfo, ContentOwnerId, Engine, Reply, Verdict,
};
use exact_js_value::Shape;
use exact_plan::{Plan, Value};
use std::collections::BTreeMap;
use std::ffi::c_void;

#[cfg(feature = "script-streams")]
pub(crate) const YIELD: &str = "@yield";

pub(crate) type ModuleResult = Result<Vec<u8>, CallFailure>;
type Finish = Box<dyn FnOnce(Option<ModuleResult>) + Send>;

#[cfg(feature = "ibex-carrier")]
pub(crate) struct Nested<C> {
    pub(crate) capability: C,
    pub(crate) request: exact_js_ibex::LocalRequest,
    pub(crate) complete: Completion,
}

enum LiveOwner<C> {
    Engine {
        capability: C,
        complete: Option<Completion>,
    },
    #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
    CompiledCall {
        alive: std::sync::Arc<std::sync::atomic::AtomicBool>,
        reply: Option<crate::library_services::CompiledCallReply>,
    },
    #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
    CompiledSub {
        alive: std::sync::Arc<std::sync::atomic::AtomicBool>,
        on_event: Option<crate::library_services::CompiledSubEvent>,
    },
}

#[cfg(feature = "script-streams")]
struct Reader {
    id: u64,
    // The provider can finish while the script is still handling a sample.
    end: Option<ModuleResult>,
    #[cfg(feature = "data-actor")]
    actor: Option<crate::mac_calls::actor::Owner>,
}

struct Live<C> {
    owner: LiveOwner<C>,
    shape: Shape,
    sequence: u64,
    #[cfg(feature = "script-streams")]
    reader: Option<Box<Reader>>,
    stream: bool,
}

impl<C> Drop for Live<C> {
    fn drop(&mut self) {
        match &mut self.owner {
            LiveOwner::Engine { complete, .. } => {
                if let Some(finish) = complete.take() {
                    (finish.send)(None);
                }
            }
            #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
            LiveOwner::CompiledCall { reply, .. } => {
                if let Some(reply) = reply.take() {
                    reply(Err(("E_CANCELLED".into(), "session closed".into())));
                }
            }
            #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
            LiveOwner::CompiledSub { on_event, .. } => {
                if let Some(on_event) = on_event.take() {
                    on_event(Err(None));
                }
            }
        }
    }
}

/// AppKit can post both input and change before it reports one activation.
/// Keep only the tickets issued by those inputs. A timer can run before either.
#[derive(Default)]
pub struct InputTickets {
    released: Vec<exact_engine_api::Ticket>,
    /// The prefix already authorized while the collection was opening.
    pressed: usize,
}

impl InputTickets {
    pub fn record(&mut self, engine: &CoreEngine) {
        use exact_engine_api::{Cause, Event};
        let Some(turn) = engine.latest_turn() else {
            return;
        };
        if turn.verdict == Verdict::Accepted
            && matches!(&turn.cause, Cause::Event(event) if !matches!(event, Event::Clock { .. }))
        {
            self.released.extend_from_slice(&turn.released);
        }
    }

    pub fn take(&mut self, activated: bool, opening: bool) -> Vec<exact_engine_api::Ticket> {
        if !activated {
            self.released.truncate(self.pressed);
        }
        if opening {
            self.pressed = self.released.len();
            return Vec::new();
        }
        self.pressed = 0;
        std::mem::take(&mut self.released)
    }
}

pub struct Pending<C> {
    next: u64,
    #[cfg(feature = "ibex-carrier")]
    pub(crate) inbox: Vec<Nested<C>>,
    #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
    pub(crate) compiled_inbox: Vec<crate::library_services::CompiledPackageRequest>,
    #[cfg(feature = "data-actor")]
    deferred: Box<[Notice]>,
    pub(crate) ordinary: Vec<Call<C>>,
    live: BTreeMap<u64, Live<C>>,
}

impl<C> Default for Pending<C> {
    fn default() -> Self {
        Self {
            next: 0,
            #[cfg(feature = "ibex-carrier")]
            inbox: Vec::new(),
            #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
            compiled_inbox: Vec::new(),
            #[cfg(feature = "data-actor")]
            deferred: Box::default(),
            ordinary: Vec::new(),
            live: BTreeMap::new(),
        }
    }
}

pub type Receive = unsafe extern "C" fn(
    *mut c_void,
    u64,
    u64,
    u64,
    u64,
    bool,
    u32,
    u32,
    *const u8,
    usize,
    *const u8,
    usize,
);
pub type Cancel = unsafe extern "C" fn(*mut c_void, u64);

pub fn wire(
    plan: &Plan,
    row: &exact_plan::ModulesRow,
    args: &[u8],
) -> Result<(Vec<u8>, Shape), String> {
    let source = &plan.sources[row.source.0 as usize];
    let Value::List(values) = Value::from_bytes(args).map_err(|e| e.to_string())? else {
        return Err("native arguments must form a list".into());
    };
    let body = match (values.len(), source.params.len) {
        (0, 0) => b"{}".to_vec(),
        (1, 1) => {
            let ty = plan.source_param(source.params.iter().next().unwrap()).ty;
            let shape = Shape::from_plan(plan, ty)?;
            serde_json::to_vec(&exact_js_value::to_json(&values[0], &shape)?)
                .map_err(|e| e.to_string())?
        }
        _ => return Err("native arguments must match the declared options".into()),
    };
    Ok((body, Shape::from_plan(plan, source.ty)?))
}

/// The element beside which AppKit shows the result of a standard package's call.
#[cfg(exact_host_appkit)]
fn named_element(target: &str, args: &[u8]) -> Option<String> {
    return_if!(!target.starts_with("local/@exact/") => None);
    let args: serde_json::Value = serde_json::from_slice(args).ok()?;
    Some(args.get("element")?.as_str()?.to_owned())
}

pub fn decode_value(shape: &Shape, body: &[u8]) -> Result<Vec<u8>, (CallFailureKind, String)> {
    decode_sample(shape, body).map(|value| value.to_bytes())
}

fn decode_sample(shape: &Shape, body: &[u8]) -> Result<Value, (CallFailureKind, String)> {
    std::str::from_utf8(body)
        .map_err(|e| (CallFailureKind::BadArguments, e.to_string()))
        .and_then(|text| {
            exact_js_value::from_json_text(text, shape)
                .map_err(|e| (CallFailureKind::BadArguments, e))
        })
}

/// Only the integer check carries a public message. Provider errors carry at most a category.
pub fn provider_reply(success: bool, body: &[u8]) -> Result<&[u8], CallFailure> {
    return_if!(success => Ok(body));
    if let Some(message) = body
        .strip_prefix(b"unsafeInteger\0")
        .and_then(|text| std::str::from_utf8(text).ok())
        .filter(|text| !text.is_empty())
    {
        return Err(CallFailure::new(CallFailureKind::Unavailable, message));
    }
    let (kind, code) = match body {
        // A provider's custom code cannot contain NUL. Only the mount can report target loss.
        b"targetGone\0" => (CallFailureKind::Unavailable, Some("targetGone")),
        b"busy" => (CallFailureKind::Unavailable, Some("busy")),
        b"invalidArgument" => (CallFailureKind::BadArguments, Some("invalidArgument")),
        b"PermissionDenied"
        | b"OverflowError"
        | b"Cancelled"
        | b"MissingEntitlement"
        | b"AccountUnavailable"
        | b"NonceMismatch"
        | b"InvalidCredential"
        | b"SignInFailed" => (CallFailureKind::Unavailable, std::str::from_utf8(body).ok()),
        #[cfg(feature = "clipboard-html")]
        _ => (
            CallFailureKind::Unavailable,
            exact_pkg_clipboard::picture_write_error(body),
        ),
        #[cfg(not(feature = "clipboard-html"))]
        _ => (CallFailureKind::Unavailable, None),
    };
    Err(CallFailure::with_source_code(
        kind,
        "native provider declined the request",
        code.map(str::to_owned),
    ))
}

type Ticket = <CoreEngine as Engine>::Capability;

pub(crate) struct Completion {
    #[cfg(feature = "script-streams")]
    pub(crate) id: u64,
    #[cfg(feature = "data-actor")]
    pub(crate) actor: Option<crate::mac_calls::actor::Owner>,
    pub(crate) send: Finish,
}

fn live(engine: &CoreEngine, cap: &Ticket, _finish: Option<&Completion>, _stream: bool) -> bool {
    #[cfg(feature = "data-actor")]
    if let Some(owner) = _finish.and_then(|f| f.actor.as_ref()) {
        return owner.live(engine, _stream);
    }
    engine.accepts_reply(cap)
}

/// Owned call data for a synchronous Swift callback, or for the AppKit worker mailbox.
pub enum Notice {
    #[cfg(feature = "script-streams")]
    Pull(u64),
    Cancel(u64),
    Start {
        id: u64,
        stamp: CapabilityInfo,
        stream: bool,
        gesture: bool,
        origin: Option<ContentOwnerId>,
        target: String,
        args: Vec<u8>,
    },
}

impl Notice {
    /// Return true when the provider has yet to see the start and needs no cancellation.
    pub fn cancel_queued(notices: &mut Vec<Self>, id: u64) -> bool {
        let mut unclaimed = false;
        notices.retain(|notice| match notice {
            Self::Start { id: queued, .. } if *queued == id => {
                unclaimed = true;
                false
            }
            #[cfg(feature = "script-streams")]
            Self::Pull(reader) => *reader != id,
            _ => true,
        });
        unclaimed
    }

    /// # Safety
    /// The callbacks copy borrowed bytes synchronously and must not reenter the session.
    pub unsafe fn send(self, owner: *mut c_void, receive: Receive, cancel: Cancel) {
        match self {
            Self::Cancel(id) => cancel(owner, id),
            // An empty target is a pull on an existing ticket. A provider name is never empty.
            #[cfg(feature = "script-streams")]
            Self::Pull(id) => receive(
                owner,
                id,
                0,
                0,
                0,
                false,
                0,
                0,
                b"".as_ptr(),
                0,
                b"".as_ptr(),
                0,
            ),
            Self::Start {
                id,
                stamp,
                gesture,
                origin,
                target,
                args,
                ..
            } => receive(
                owner,
                id,
                stamp.session,
                stamp.generation,
                stamp.owner,
                gesture,
                origin.map_or(0, |id| id.node),
                origin.map_or(0, |id| id.generation),
                target.as_ptr(),
                target.len(),
                args.as_ptr(),
                args.len(),
            ),
        }
    }
}

impl Live<Ticket> {
    fn ended(&self) -> bool {
        #[cfg(feature = "script-streams")]
        if let Some(reader) = &self.reader {
            return reader.end.is_some();
        }
        false
    }

    fn live(&self, engine: &CoreEngine) -> bool {
        match &self.owner {
            LiveOwner::Engine {
                capability,
                complete,
            } => {
                #[cfg(all(feature = "script-streams", feature = "data-actor"))]
                // Between pulls there is no pending completion to carry the owner.
                if let Some(owner) = self.reader.as_ref().and_then(|r| r.actor.as_ref()) {
                    return owner.live(engine, true);
                }
                live(engine, capability, complete.as_ref(), self.stream)
            }
            #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
            LiveOwner::CompiledCall { alive, .. } | LiveOwner::CompiledSub { alive, .. } => {
                alive.load(std::sync::atomic::Ordering::Acquire)
            }
        }
    }
}

#[cfg(all(exact_app_library, any(test, exact_app_packages)))]
fn matches_package(plan_pkg: &str, req_pkg: &str) -> bool {
    plan_pkg == req_pkg || plan_pkg.strip_prefix("local/") == Some(req_pkg)
}

#[cfg(all(exact_app_library, any(test, exact_app_packages)))]
fn frame_sidecars(views: &[exact_library_session::Table], json: &[u8]) -> Vec<u8> {
    if views.is_empty() {
        return json.to_vec();
    }
    let mut out =
        Vec::with_capacity(5 + views.iter().map(|v| 4 + v.len()).sum::<usize>() + json.len());
    out.push(0xfe);
    out.extend_from_slice(&(views.len() as u32).to_le_bytes());
    for view in views {
        let slice = view.bytes();
        out.extend_from_slice(&(slice.len() as u32).to_le_bytes());
        out.extend_from_slice(slice);
    }
    out.extend_from_slice(json);
    out
}

#[cfg(all(exact_app_library, any(test, exact_app_packages)))]
fn split_sidecars(bytes: &[u8]) -> (Vec<Vec<u8>>, &[u8]) {
    if bytes.first().copied() != Some(0xfe) || bytes.len() < 5 {
        return (Vec::new(), bytes);
    }
    let count = u32::from_le_bytes(bytes[1..5].try_into().unwrap()) as usize;
    let mut at = 5usize;
    let mut views = Vec::with_capacity(count);
    for _ in 0..count {
        let Some(len_bytes) = bytes.get(at..at + 4) else {
            return (Vec::new(), bytes);
        };
        at += 4;
        let len = u32::from_le_bytes(len_bytes.try_into().unwrap()) as usize;
        let Some(slice) = bytes.get(at..at + len) else {
            return (Vec::new(), bytes);
        };
        at += len;
        views.push(slice.to_vec());
    }
    (views, &bytes[at..])
}

#[derive(Default)]
pub struct Inbox {
    #[cfg(feature = "ibex-carrier")]
    pub(crate) requests: Vec<Nested<Ticket>>,
    #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
    pub(crate) compiled: Vec<crate::library_services::CompiledPackageRequest>,
}

impl Pending<Ticket> {
    pub fn accepts(&self, engine: &CoreEngine, ticket: u64) -> bool {
        self.live
            .get(&ticket)
            .is_some_and(|request| !request.ended() && request.live(engine))
    }

    pub fn issuer<'a>(&self, engine: &'a CoreEngine, ticket: u64) -> Option<&'a str> {
        match &self.live.get(&ticket)?.owner {
            LiveOwner::Engine { capability, .. } => engine.issuer(capability),
            #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
            LiveOwner::CompiledCall { .. } | LiveOwner::CompiledSub { .. } => None,
        }
    }

    #[cfg(not(exact_host_appkit))]
    pub fn retire(&mut self, engine: &mut CoreEngine, ticket: u64) -> bool {
        let_or_return!(Some(request) = self.live.remove(&ticket) => false);
        match &request.owner {
            LiveOwner::Engine { capability, .. } => {
                engine.retire_module_call(capability) == Verdict::Accepted
            }
            #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
            LiveOwner::CompiledCall { .. } | LiveOwner::CompiledSub { .. } => false,
        }
    }

    pub fn append(&mut self, _inbox: &mut Inbox) {
        #[cfg(feature = "ibex-carrier")]
        self.inbox.append(&mut _inbox.requests);
        #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
        self.compiled_inbox.append(&mut _inbox.compiled);
    }

    /// A reply or reset can issue calls after Swift has taken its notices.
    /// Keep new notices for Swift while dispatching worker calls immediately.
    #[cfg(feature = "data-actor")]
    pub fn worker_calls(&mut self, engine: &mut CoreEngine) -> Vec<Call<Ticket>> {
        self.deferred = self.collect(engine, false).into_boxed_slice();
        self.take_ordinary()
    }

    pub fn take_ordinary(&mut self) -> Vec<Call<Ticket>> {
        std::mem::take(&mut self.ordinary)
    }

    pub fn collect(&mut self, engine: &mut CoreEngine, activated: bool) -> Vec<Notice> {
        self.collect_matching(engine, activated, None)
    }

    /// A collection may hold its calls until its first read completes.
    #[cfg(exact_host_appkit)]
    pub fn collect_input(
        &mut self,
        engine: &mut CoreEngine,
        tickets: &[exact_engine_api::Ticket],
    ) -> Vec<Notice> {
        self.collect_matching(engine, false, Some(tickets))
    }

    fn collect_matching(
        &mut self,
        engine: &mut CoreEngine,
        activated: bool,
        tickets: Option<&[exact_engine_api::Ticket]>,
    ) -> Vec<Notice> {
        #[cfg(feature = "data-actor")]
        let mut changes = std::mem::take(&mut self.deferred).into_vec();
        #[cfg(not(feature = "data-actor"))]
        let mut changes = Vec::new();
        // Taking the calls can replace the call of a shared stream.
        let calls = engine.take_module_calls(activated);
        self.cancel_left(engine, &mut changes);
        let mut ready: Vec<(_, _, _, Option<Completion>, _, _)> = Vec::new();
        for (call, activated, origin) in calls {
            let plan = engine.plan();
            let Some(row) = plan
                .module_named(&call.source)
                .filter(|m| plan.str(m.package).starts_with("local/"))
            else {
                self.ordinary.push(call);
                continue;
            };
            let gesture = tickets.map_or(activated, |issued| {
                issued.contains(&CoreEngine::info(&call.capability).ticket)
            }) && plan
                .mutations
                .iter()
                .any(|m| plan.str(m.name) == call.target);
            ready.push((call.capability, row, call.args, None, gesture, origin));
        }
        #[cfg(feature = "script-streams")]
        let mut controls = Vec::new();
        #[cfg(feature = "ibex-carrier")]
        for nested in self.inbox.drain(..) {
            #[cfg(feature = "script-streams")]
            if nested.request.operation.starts_with('@') {
                controls.push(nested);
                continue;
            }
            let plan = engine.plan();
            let Some(row) = plan.modules.iter().find(|m| {
                plan.str(m.package) == nested.request.package
                    && plan.str(m.declared) == nested.request.operation
                    && nested.request.package.starts_with("local/")
            }) else {
                (nested.complete.send)(Some(Err(CallFailure::new(
                    CallFailureKind::UnknownSource,
                    "unlinked app operation",
                ))));
                continue;
            };
            ready.push((
                nested.capability,
                row,
                nested.request.args,
                Some(nested.complete),
                false,
                None,
            ));
        }
        #[cfg(feature = "ibex-carrier")]
        if self.inbox.capacity() > 32 {
            self.inbox.shrink_to(16);
        }
        let mut rejections = vec![];
        for (capability, row, bytes, complete, gesture, origin) in ready {
            if !live(engine, &capability, complete.as_ref(), row.live) {
                if let Some(finish) = complete {
                    (finish.send)(None);
                }
                continue;
            }
            let plan = engine.plan();
            let target = format!("{}.{}", plan.str(row.package), plan.str(row.declared));
            let (args, shape) = match wire(plan, row, &bytes) {
                Ok(result) => result,
                Err(message) => {
                    let failure = CallFailure::new(CallFailureKind::BadArguments, message);
                    if let Some(finish) = complete {
                        (finish.send)(Some(Err(failure)));
                    } else {
                        rejections.push((capability, failure));
                    }
                    continue;
                }
            };
            #[cfg(exact_host_appkit)]
            let origin =
                named_element(&target, &args).map_or(origin, |id| Some(engine.named_origin(&id)));
            let stamp = CoreEngine::info(&capability);
            self.next += 1;
            let id = self.next;
            #[cfg(feature = "script-streams")]
            let reader = complete.as_ref().filter(|_| row.live).map(|c| {
                Box::new(Reader {
                    id: c.id,
                    end: None,
                    #[cfg(feature = "data-actor")]
                    actor: c.actor.clone(),
                })
            });
            #[cfg(feature = "script-streams")]
            let pull = reader.is_some();
            self.live.insert(
                id,
                Live {
                    owner: LiveOwner::Engine {
                        capability,
                        complete,
                    },
                    shape,
                    sequence: 0,
                    #[cfg(feature = "script-streams")]
                    reader,
                    stream: row.live,
                },
            );
            changes.push(Notice::Start {
                id,
                stamp,
                stream: row.live,
                gesture,
                origin,
                target,
                args,
            });
            #[cfg(feature = "script-streams")]
            if pull {
                changes.push(Notice::Pull(id));
            }
        }
        #[cfg(feature = "script-streams")]
        for control in controls {
            self.control(engine, control, &mut changes);
        }
        #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
        {
            let plan = engine.plan();
            let missing = if cfg!(target_os = "watchos") {
                "E_UNSUPPORTED"
            } else {
                "E_UNAVAILABLE"
            };
            for req in self.compiled_inbox.drain(..) {
                match req {
                    crate::library_services::CompiledPackageRequest::Call {
                        package,
                        operation,
                        args_bytes,
                        views,
                        alive,
                        reply,
                    } => {
                        if !alive.load(std::sync::atomic::Ordering::Acquire) {
                            continue;
                        }
                        let Some(row) = plan.modules.iter().find(|m| {
                            matches_package(plan.str(m.package), &package)
                                && plan.str(m.declared) == operation
                        }) else {
                            reply(Err((
                                missing.into(),
                                format!("package {package}.{operation} is not linked in this app"),
                            )));
                            continue;
                        };
                        let (args, shape) = match wire(plan, row, &args_bytes) {
                            Ok(pair) => pair,
                            Err(msg) => {
                                reply(Err(("E_INVALID".into(), msg)));
                                continue;
                            }
                        };
                        let args = frame_sidecars(&views, &args);
                        let target =
                            format!("{}.{}", plan.str(row.package), plan.str(row.declared));
                        self.next += 1;
                        let id = self.next;
                        let stamp = CapabilityInfo {
                            ticket: id,
                            session: 1,
                            generation: 1,
                            owner: 1,
                            kind: exact_engine_api::Kind::OneShot,
                        };
                        self.live.insert(
                            id,
                            Live {
                                owner: LiveOwner::CompiledCall {
                                    alive,
                                    reply: Some(reply),
                                },
                                shape,
                                sequence: 0,
                                #[cfg(feature = "script-streams")]
                                reader: None,
                                stream: false,
                            },
                        );
                        changes.push(Notice::Start {
                            id,
                            stamp,
                            stream: false,
                            gesture: true,
                            origin: None,
                            target,
                            args,
                        });
                    }
                    crate::library_services::CompiledPackageRequest::Subscribe {
                        package,
                        event,
                        args_bytes,
                        views,
                        alive,
                        on_event,
                    } => {
                        if !alive.load(std::sync::atomic::Ordering::Acquire) {
                            continue;
                        }
                        let Some(row) = plan.modules.iter().find(|m| {
                            matches_package(plan.str(m.package), &package)
                                && plan.str(m.declared) == event
                        }) else {
                            on_event(Err(Some((
                                missing.into(),
                                format!(
                                    "package event {package}.{event} is not linked in this app"
                                ),
                            ))));
                            continue;
                        };
                        let (args, shape) = match wire(plan, row, &args_bytes) {
                            Ok(pair) => pair,
                            Err(msg) => {
                                on_event(Err(Some(("E_INVALID".into(), msg))));
                                continue;
                            }
                        };
                        let args = frame_sidecars(&views, &args);
                        let target =
                            format!("{}.{}", plan.str(row.package), plan.str(row.declared));
                        self.next += 1;
                        let id = self.next;
                        let stamp = CapabilityInfo {
                            ticket: id,
                            session: 1,
                            generation: 1,
                            owner: 1,
                            kind: exact_engine_api::Kind::OneShot,
                        };
                        self.live.insert(
                            id,
                            Live {
                                owner: LiveOwner::CompiledSub {
                                    alive,
                                    on_event: Some(on_event),
                                },
                                shape,
                                sequence: 0,
                                #[cfg(feature = "script-streams")]
                                reader: None,
                                stream: true,
                            },
                        );
                        changes.push(Notice::Start {
                            id,
                            stamp,
                            stream: true,
                            gesture: false,
                            origin: None,
                            target,
                            args,
                        });
                    }
                }
            }
        }
        for (capability, failure) in rejections {
            let _ = engine.deliver(&capability, Reply::Called(Err(failure)));
        }

        changes
    }

    /// End the work whose caller is gone.
    fn cancel_left(&mut self, engine: &CoreEngine, changes: &mut Vec<Notice>) {
        self.live.retain(|ticket, request| {
            let live = request.live(engine);
            if !live && !request.ended() {
                #[cfg(feature = "data-actor")]
                if Notice::cancel_queued(changes, *ticket) {
                    return false;
                }
                changes.push(Notice::Cancel(*ticket));
            }
            live
        });
    }

    #[cfg(feature = "script-streams")]
    fn control(
        &mut self,
        engine: &mut CoreEngine,
        nested: Nested<Ticket>,
        changes: &mut Vec<Notice>,
    ) {
        use exact_js_ibex::carrier::{CLOSE, NEXT};
        let Nested {
            capability,
            request,
            complete,
        } = nested;
        if !live(engine, &capability, Some(&complete), false) {
            return (complete.send)(None);
        }
        if request.operation == YIELD {
            let sequence = request.id;
            if sequence == 0 {
                engine.finish_actor_read(&capability);
                // The function can return before the provider ends.
                return self.cancel_left(engine, changes);
            }
            let accepted = (sequence != 1
                || engine.open_actor_read(&capability) == Verdict::Accepted)
                && Value::from_bytes(&request.args).is_ok_and(|value| {
                    engine.publish_module_value(&capability, sequence, value) == Verdict::Accepted
                });
            let pull = accepted && engine.accepts_reply(&capability);
            return (complete.send)(pull.then(|| Ok(Vec::new())));
        }
        #[cfg(feature = "data-actor")]
        let owner = complete.actor.as_ref().map(|owner| &owner.lease);
        let Ok(Value::Number(opened)) = Value::from_bytes(&request.args) else {
            return (complete.send)(None);
        };
        let Some((id, pending, reader)) =
            self.live
                .iter_mut()
                .find_map(|(&id, entry)| match &mut entry.owner {
                    LiveOwner::Engine {
                        capability: cap,
                        complete,
                    } => {
                        let reader = entry.reader.as_mut()?;
                        // An actor numbers the streams of all its calls. Any other call
                        // numbers its own, so two readers can both start at one.
                        let same = cap.ticket() == capability.ticket();
                        #[cfg(feature = "data-actor")]
                        let same = match (&reader.actor, owner) {
                            (Some(a), Some(b)) => a.lease.same(b),
                            (None, None) => same,
                            _ => false,
                        };
                        let found = same && reader.id == opened as u64;
                        found.then_some((id, complete, reader))
                    }
                    #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
                    LiveOwner::CompiledCall { .. } | LiveOwner::CompiledSub { .. } => None,
                })
        else {
            if request.operation != CLOSE {
                (complete.send)(None);
            }
            return;
        };
        match request.operation.as_str() {
            NEXT if pending.is_none() => {
                if let Some(end) = reader.end.take() {
                    self.live.remove(&id);
                    (complete.send)(Some(end));
                } else {
                    *pending = Some(complete);
                    changes.push(Notice::Pull(id));
                }
            }
            CLOSE => {
                pending.take();
                if reader.end.is_none() {
                    changes.push(Notice::Cancel(id));
                }
                self.live.remove(&id);
            }
            _ => (complete.send)(None),
        }
    }

    pub fn publish(&mut self, engine: &mut CoreEngine, ticket: u64, body: &[u8]) -> Verdict {
        let_or_return!(Some(request) = self.live.get_mut(&ticket) => Verdict::Dropped);
        #[cfg(feature = "script-streams")]
        return_if!(request.reader.is_some() && !request.live(engine) => Verdict::Dropped);
        match &mut request.owner {
            LiveOwner::Engine {
                capability,
                complete,
            } => {
                #[cfg(feature = "script-streams")]
                if request.reader.is_some() {
                    let_or_return!(Some(finish) = complete.take() => Verdict::Dropped);
                    let value = decode_sample(&request.shape, body)
                        .map(|value| Value::list(vec![value]).to_bytes())
                        .map_err(|(kind, message)| CallFailure::new(kind, message));
                    (finish.send)(Some(value));
                    return Verdict::Accepted;
                }
                return_if!(complete.is_some() => Verdict::Dropped);
                let_or_return!(Ok(text) = std::str::from_utf8(body) => Verdict::Dropped);
                let decoded = exact_js_value::from_json_text(text, &request.shape);
                let_or_return!(Ok(value) = decoded => Verdict::Dropped);
                let_or_return!(Some(sequence) = request.sequence.checked_add(1) => Verdict::Dropped);
                let verdict = engine.publish_module_value(capability, sequence, value);
                if verdict == Verdict::Accepted {
                    request.sequence = sequence;
                }
                verdict
            }
            #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
            LiveOwner::CompiledCall { .. } => Verdict::Dropped,
            #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
            LiveOwner::CompiledSub { alive, on_event } => {
                if !alive.load(std::sync::atomic::Ordering::Acquire) {
                    return Verdict::Dropped;
                }
                let (views, json_body) = split_sidecars(body);
                let Ok(bytes) = decode_value(&request.shape, json_body) else {
                    return Verdict::Dropped;
                };
                if let Some(cb) = on_event {
                    cb(Ok((bytes, views)));
                }
                Verdict::Accepted
            }
        }
    }

    pub fn complete(
        &mut self,
        engine: &mut CoreEngine,
        ticket: u64,
        result: Result<impl AsRef<[u8]>, CallFailure>,
    ) -> Verdict {
        use std::collections::btree_map::Entry;
        let_or_return!(Entry::Occupied(entry) = self.live.entry(ticket) => Verdict::Dropped);
        return_if!(entry.get().ended() => Verdict::Dropped);
        let mut request = entry.remove();
        return_if!(!request.live(engine) => Verdict::Dropped);
        match &mut request.owner {
            LiveOwner::Engine {
                capability,
                complete,
            } => {
                #[cfg(feature = "script-streams")]
                if let Some(reader) = &mut request.reader {
                    let end = result.map(|_| Value::list(vec![]).to_bytes());
                    if let Some(finish) = complete.take() {
                        (finish.send)(Some(end));
                    } else {
                        reader.end = Some(end);
                        self.live.insert(ticket, request);
                    }
                    return Verdict::Idle;
                }
                let value = result.and_then(|body| {
                    decode_value(&request.shape, body.as_ref())
                        .map_err(|(kind, message)| CallFailure::new(kind, message))
                });
                if let Some(finish) = complete.take() {
                    (finish.send)(Some(value));
                    return Verdict::Idle;
                }
                engine.deliver(capability, Reply::Called(value))
            }
            #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
            LiveOwner::CompiledCall { reply, .. } => {
                let value = result.and_then(|body| {
                    let (views, json_body) = split_sidecars(body.as_ref());
                    decode_value(&request.shape, json_body)
                        .map(|bytes| (bytes, views))
                        .map_err(|(kind, message)| CallFailure::new(kind, message))
                });
                if let Some(reply) = reply.take() {
                    match value {
                        Ok((bytes, views)) => reply(Ok((bytes, views))),
                        Err(err) => {
                            let code = err.failure_code().to_owned();
                            reply(Err((code, err.message)));
                        }
                    }
                }
                Verdict::Idle
            }
            #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
            LiveOwner::CompiledSub { on_event, .. } => {
                let value = result.and_then(|body| {
                    let (_views, json_body) = split_sidecars(body.as_ref());
                    decode_value(&request.shape, json_body)
                        .map_err(|(kind, message)| CallFailure::new(kind, message))
                });
                if let Some(on_event) = on_event.take() {
                    match value {
                        Ok(_) => on_event(Err(None)),
                        Err(err) => {
                            let code = err.failure_code().to_owned();
                            on_event(Err(Some((code, err.message))));
                        }
                    }
                }
                Verdict::Idle
            }
        }
    }
}

/// # Safety
/// The pointer is a live, exclusive Core session. The callbacks copy borrowed
/// bytes synchronously and must not reenter the session.
#[no_mangle]
pub unsafe extern "C" fn exact_app_modules_take(
    raw: *mut c_void,
    owner: *mut c_void,
    activated: bool,
    receive: Receive,
    cancel: Cancel,
) {
    let Some(session) = raw.cast::<Session>().as_mut() else {
        return;
    };
    let settle = session.settler();
    let Some(loaded) = session.engine.as_mut() else {
        return;
    };

    let pending = session.modules.get_or_insert_with(Pending::default);
    let before = loaded.engine.next_turn_index();
    for notice in pending.collect(&mut loaded.engine, activated) {
        notice.send(owner, receive, cancel);
    }
    if before != loaded.engine.next_turn_index() {
        settle(loaded);
    }
}

/// # Safety
/// The pointer is an exclusively borrowed Core session.
#[no_mangle]
pub unsafe extern "C" fn exact_app_modules_live(raw: *mut c_void, ticket: u64) -> bool {
    let_or_return!(Some(session) = raw.cast::<Session>().as_ref() => false);
    let_or_return!(Some(pending) = session.modules.as_ref() => false);
    session
        .engine
        .as_ref()
        .is_some_and(|loaded| pending.accepts(&loaded.engine, ticket))
}

/// Whether every Swift call has its answer. A subscription stays open, so it does not count.
///
/// # Safety
/// The pointer is an exclusively borrowed Core session.
#[no_mangle]
pub unsafe extern "C" fn exact_app_modules_settled(raw: *mut c_void) -> bool {
    let_or_return!(Some(session) = raw.cast::<Session>().as_ref() => false);
    session
        .modules
        .as_ref()
        .is_none_or(|pending| pending.live.values().all(|call| call.stream))
}

/// The action whose input issued a live call, or null for a timer, a task or a reply. Only a
/// development archive knows it.
///
/// # Safety
/// The caller exclusively owns this live session. The name stays readable until the next call.
#[no_mangle]
pub unsafe extern "C" fn exact_app_modules_issuer(
    raw: *mut c_void,
    ticket: u64,
    length: &mut usize,
) -> *const u8 {
    let name = raw.cast::<Session>().as_ref().and_then(|session| {
        session
            .modules
            .as_ref()?
            .issuer(&session.engine.as_ref()?.engine, ticket)
    });
    *length = name.map_or(0, str::len);
    name.map_or(std::ptr::null(), str::as_ptr)
}

unsafe fn update_modules(
    raw: *mut c_void,
    update: impl FnOnce(&mut Pending<Ticket>, &mut CoreEngine) -> bool,
) -> bool {
    let_or_return!(Some(session) = raw.cast::<Session>().as_mut() => false);
    let settle = session.settler();
    let_or_return!(Some(pending) = session.modules.as_mut() => false);
    let_or_return!(Some(loaded) = session.engine.as_mut() => false);
    return_if!(!update(pending, &mut loaded.engine) => false);
    settle(loaded);
    true
}

/// # Safety
/// The caller exclusively owns this live session.
#[cfg(not(exact_host_appkit))]
#[no_mangle]
pub unsafe extern "C" fn exact_app_modules_retire(raw: *mut c_void, ticket: u64) -> bool {
    update_modules(raw, |pending, engine| pending.retire(engine, ticket))
}

/// # Safety
/// The caller exclusively owns this live session. The sample bytes remain
/// readable until return. The provider supplies a writable flag and does not reenter.
#[no_mangle]
pub unsafe extern "C" fn exact_app_modules_publish(
    raw: *mut c_void,
    ticket: u64,
    bytes: *const u8,
    length: usize,
    needs_take: &mut bool,
) -> bool {
    let mut accepted = false;
    *needs_take = update_modules(raw, |pending, engine| {
        // A sample can commit without a turn. A timer can record a turn and cancel the sample.
        let before = engine.next_turn_index();
        accepted = !bytes.is_null()
            && pending.publish(engine, ticket, std::slice::from_raw_parts(bytes, length))
                == Verdict::Accepted;
        accepted || before != engine.next_turn_index()
    });
    accepted
}

/// Gives every mounted element with this id.
///
/// # Safety
/// The pointer is an exclusively borrowed Core session, and `each` does not reenter it. The id
/// remains readable until return.
#[cfg(exact_audio_level)]
#[no_mangle]
pub unsafe extern "C" fn exact_app_modules_elements(
    raw: *mut c_void,
    id: *const u8,
    length: usize,
    context: *mut c_void,
    each: extern "C" fn(*mut c_void, u32),
) {
    let_or_return!(Some(session) = raw.cast::<Session>().as_ref() => ());
    let_or_return!(Some(loaded) = session.engine.as_ref() => ());
    return_if!(id.is_null() => ());
    if let Ok(id) = std::str::from_utf8(std::slice::from_raw_parts(id, length)) {
        loaded.engine.named_elements(id, |node| each(context, node));
    }
}

/// # Safety
/// The caller exclusively owns this live Core session. The byte range remains
/// readable until return. Each ticket may be redeemed at most once.
#[no_mangle]
pub unsafe extern "C" fn exact_app_modules_reply(
    raw: *mut c_void,
    ticket: u64,
    success: bool,
    bytes: *const u8,
    length: usize,
) -> bool {
    update_modules(raw, |pending, engine| {
        let body = (!bytes.is_null()).then(|| std::slice::from_raw_parts(bytes, length));
        let reply = provider_reply(success, body.unwrap_or_default());
        let before = engine.next_turn_index();
        let _ = pending.complete(engine, ticket, reply);
        before != engine.next_turn_index()
    })
}

/// # Safety
/// The caller exclusively owns the session. Non-null names are C strings.
/// A non-null body points to len readable bytes until the call returns.
#[no_mangle]
pub unsafe extern "C" fn exact_app_module_activation(
    raw: *mut c_void,
    package: *const std::ffi::c_char,
    name: *const std::ffi::c_char,
    body: *const u8,
    len: usize,
) -> bool {
    deliver_module(raw, package, name, body, len, true)
}

/// # Safety
/// The caller owns the session and supplies valid names and bytes as for exact_app_module_activation.
#[cfg(any(not(exact_core_product), exact_module_emissions))]
#[no_mangle]
pub unsafe extern "C" fn exact_app_module_emit(
    raw: *mut c_void,
    package: *const std::ffi::c_char,
    name: *const std::ffi::c_char,
    body: *const u8,
    len: usize,
) -> bool {
    deliver_module(raw, package, name, body, len, false)
}

/// # Safety
/// The caller owns the session and lends a JSON record and two send counts for this turn.
#[cfg(any(not(exact_core_product), exact_push_wakes))]
#[no_mangle]
pub unsafe extern "C" fn exact_push_wake(
    raw: *mut c_void,
    body: *const u8,
    len: usize,
    before: &mut u64,
    after: &mut u64,
) -> bool {
    let_or_return!(Some(session) = raw.cast::<Session>().as_mut() => false);
    let settle = session.settler();
    let_or_return!(Some(loaded) = session.engine.as_mut() => false);
    *before = loaded.engine.send_count();
    let result = loaded.engine.module_wake(
        exact_core_plan::NOTIFICATIONS_PACKAGE,
        "pushmessage",
        |plan, ty| event_value(plan, ty, body, len),
    );
    *after = loaded.engine.send_count();
    settle(loaded);
    result == Verdict::Accepted
}

/// # Safety
/// The bounds must come from exact_push_wake on this live session.
#[cfg(any(not(exact_core_product), exact_push_wakes))]
#[no_mangle]
pub unsafe extern "C" fn exact_push_pending(raw: *mut c_void, before: u64, after: u64) -> bool {
    let_or_return!(Some(session) = raw.cast::<Session>().as_ref() => false);
    session
        .engine
        .as_ref()
        .is_some_and(|loaded| loaded.engine.sends_pending(before, after))
}

unsafe fn event_value(
    plan: &Plan,
    ty: exact_plan::TypesId,
    body: *const u8,
    len: usize,
) -> Option<Value> {
    let shape = Shape::from_plan(plan, ty).ok()?;
    if body.is_null() {
        return None;
    }
    let text = std::str::from_utf8(std::slice::from_raw_parts(body, len)).ok()?;
    exact_js_value::from_json_text(text, &shape).ok()
}

unsafe fn deliver_module(
    raw: *mut c_void,
    package: *const std::ffi::c_char,
    name: *const std::ffi::c_char,
    body: *const u8,
    len: usize,
    activation: bool,
) -> bool {
    use std::ffi::CStr;
    return_if!(package.is_null() || name.is_null() || (body.is_null() && len != 0) => false);
    let_or_return!(Some(session) = raw.cast::<Session>().as_mut() => false);
    let settle = session.settler();
    let_or_return!(Some(loaded) = session.engine.as_mut() => false);
    let_or_return!(Ok(package) = CStr::from_ptr(package).to_str() => false);
    let_or_return!(Ok(name) = CStr::from_ptr(name).to_str() => false);
    let result = loaded
        .engine
        .module_delivery(package, name, activation, |plan, ty| {
            event_value(plan, ty, body, len)
        });
    settle(loaded);
    result == Verdict::Accepted
}

#[cfg(feature = "script-streams")]
#[test]
fn cancelling_a_reader_withdraws_only_its_queued_pulls() {
    let start = Notice::Start {
        id: 1,
        stamp: CapabilityInfo {
            ticket: 1,
            session: 1,
            generation: 1,
            owner: 1,
            kind: exact_engine_api::Kind::Subscription,
        },
        stream: true,
        gesture: false,
        origin: None,
        target: "local/workspace.frames".into(),
        args: vec![],
    };
    let mut queue = vec![start, Notice::Pull(1), Notice::Pull(2)];
    assert!(Notice::cancel_queued(&mut queue, 1));
    assert!(matches!(queue.as_slice(), [Notice::Pull(2)]));
    assert!(!Notice::cancel_queued(&mut queue, 2));
    assert!(queue.is_empty());
}

#[test]
fn stream_overflow_has_a_public_code_but_no_provider_message() {
    for (body, code) in [
        (b"OverflowError".as_slice(), "OverflowError"),
        (b"OverflowError: private", "error"),
    ] {
        let error = provider_reply(false, body).unwrap_err();
        assert_eq!(error.failure_code(), code);
        assert!(!error.message.contains("private"));
    }
}

#[cfg(all(test, exact_app_library, exact_app_packages))]
#[test]
fn compiled_package_call_preserves_text_at_zero_alongside_bytes() {
    use exact_engine_api::Platform;
    use exact_plan::builder::PlanBuilder;
    use exact_plan::TypeKind;
    use exact_scene::Metrics;
    use std::sync::{atomic::AtomicBool, Arc};

    struct Fixed;
    impl Platform for Fixed {
        fn measure(&self, _: &str, size: f32, _: f32) -> Metrics {
            Metrics {
                width: size,
                height: size,
                baseline: size,
            }
        }
    }

    let mut b = PlanBuilder::from_plan(
        contract::compile("component App:\n  view:\n    text \"ok\"\n").unwrap(),
    );
    let str_ty = b.primitive(TypeKind::String);
    let unit_ty = b.primitive(TypeKind::Unit);
    // Record fields in canonical alphabetical order: `data` (bytes), `label` (string).
    let opts = b.record("UploadOptions", &[("data", str_ty), ("label", str_ty)]);
    let src = b.source("upload", &[opts], unit_ty);
    b.module(
        src,
        ("uploader", "local/uploader"),
        "upload",
        false,
        false,
        "",
        "",
        "",
    );
    let plan = b.finish().unwrap().encode();

    let mut pending = Pending::<Ticket>::default();
    let args_bytes = Value::list(vec![Value::record(vec![
        Value::str("@0"),
        Value::str("@0"),
    ])])
    .to_bytes();
    pending
        .compiled_inbox
        .push(crate::library_services::CompiledPackageRequest::Call {
            package: "local/uploader".into(),
            operation: "upload".into(),
            args_bytes,
            views: vec![exact_library_session::Table::from_vec(b"PNGDATA".to_vec())],
            alive: Arc::new(AtomicBool::new(true)),
            reply: Box::new(|_| {}),
        });

    let mut engine =
        crate::core_engine(&plan, 1, Box::new(Fixed), crate::DEFAULT_VIEWPORT).unwrap();
    let notices = pending.collect(&mut engine, false);
    let Notice::Start { args, gesture, .. } =
        notices.into_iter().next().expect("one Notice::Start")
    else {
        panic!("expected Notice::Start");
    };
    assert!(
        gesture,
        "native Apple compiled package call must pass gesture: true so activation: true ops run without a press"
    );
    let json_slice = if args.first() == Some(&0xfe) {
        // Skip 0xfe sidecar framing to inspect the JSON payload sent to Swift.
        let count = u32::from_le_bytes(args[1..5].try_into().unwrap()) as usize;
        let mut at = 5;
        for _ in 0..count {
            let len = u32::from_le_bytes(args[at..at + 4].try_into().unwrap()) as usize;
            at += 4 + len;
        }
        &args[at..]
    } else {
        &args[..]
    };
    let parsed: serde_json::Value = serde_json::from_slice(json_slice).unwrap();
    assert_eq!(
        parsed["label"], "@0",
        "text field literally containing @0 must NOT be replaced with bytes (got {parsed})"
    );
}
