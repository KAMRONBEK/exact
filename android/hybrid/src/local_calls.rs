//! Android carrier for app-owned operations (LLP 1172.008.003 D3–D4).
//! Only the owner thread sees engine capabilities. Kotlin gets one-use session tickets.
use crate::Session;
#[cfg(feature = "ibex-carrier")]
use exact_core_engine::ibex_carrier::LocalCall;
use exact_core_engine::Capability;
use exact_engine_api::{CallFailure, CallFailureKind, Engine, Reply, Verdict};
#[cfg(exact_event_streams)]
use std::collections::VecDeque;
use std::collections::{btree_map::Entry, BTreeMap};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Module,
    AccountRead,
    AccountChange,
    #[cfg(feature = "data-actor")]
    SignOut,
    #[cfg(feature = "ibex-carrier")]
    Reader(u64),
    #[cfg(feature = "ibex-carrier")]
    Pull(u64),
    Retired,
}

#[derive(Default)]
pub(crate) struct LocalCalls {
    serial: u64,
    activation: Activation,
    active: BTreeMap<u64, (Capability, Kind)>,
    sequences: BTreeMap<u64, u64>,
    /// What the streams brought while the account is being read.
    #[cfg(exact_event_streams)]
    pub(crate) heard: VecDeque<crate::streams::Heard>,
    /// The mount that each pressed call stays with, as a node and its generation.
    #[cfg(all(feature = "app-modules", not(exact_no_module_calls)))]
    mounts: BTreeMap<u64, (u32, u32)>,
    pending: Vec<(u64, Vec<u8>)>,
    #[cfg(feature = "ibex-carrier")]
    scripts: BTreeMap<u64, (Capability, LocalCall)>,
    #[cfg(feature = "ibex-carrier")]
    continuations: BTreeMap<u64, (u64, u64)>,
    #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
    compiled_calls: BTreeMap<
        u64,
        (
            std::sync::Arc<std::sync::atomic::AtomicBool>,
            crate::library_services::CompiledCallReply,
        ),
    >,
    #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
    compiled_subs: BTreeMap<
        u64,
        (
            std::sync::Arc<std::sync::atomic::AtomicBool>,
            crate::library_services::CompiledSubEvent,
        ),
    >,
}

#[cfg(all(exact_app_library, any(test, exact_app_packages)))]
fn frame_sidecars(views: &[exact_library_session::Table], value: &[u8]) -> Vec<u8> {
    // Always emit the 0xfe sidecar header for compiled calls so Kotlin's `Arguments.answer()`
    // enables beside-mode even when input has 0 byte views (avoiding base64 on byte returns).
    let mut out =
        Vec::with_capacity(5 + views.iter().map(|v| 4 + v.len()).sum::<usize>() + value.len());
    out.push(0xfe);
    out.extend_from_slice(&(views.len() as u32).to_le_bytes());
    for v in views {
        let slice = v.bytes();
        out.extend_from_slice(&(slice.len() as u32).to_le_bytes());
        out.extend_from_slice(slice);
    }
    out.extend_from_slice(value);
    out
}

#[cfg(all(exact_app_library, any(test, exact_app_packages)))]
fn split_sidecars(bytes: &[u8]) -> (Vec<Vec<u8>>, Vec<u8>) {
    if bytes.first().copied() != Some(0xfe) || bytes.len() < 5 {
        return (Vec::new(), bytes.to_vec());
    }
    let count = u32::from_le_bytes(bytes[1..5].try_into().unwrap()) as usize;
    let mut at = 5usize;
    let mut views = Vec::with_capacity(count);
    for _ in 0..count {
        let Some(len_bytes) = bytes.get(at..at + 4) else {
            return (Vec::new(), bytes.to_vec());
        };
        at += 4;
        let len = u32::from_le_bytes(len_bytes.try_into().unwrap()) as usize;
        let Some(slice) = bytes.get(at..at + len) else {
            return (Vec::new(), bytes.to_vec());
        };
        at += len;
        views.push(slice.to_vec());
    }
    (views, bytes[at..].to_vec())
}

#[cfg(all(exact_app_library, any(test, exact_app_packages)))]
fn matches_pkg(plan_pkg: &str, req_pkg: &str) -> bool {
    plan_pkg == req_pkg || plan_pkg.strip_prefix("local/") == Some(req_pkg)
}

#[derive(Default)]
struct Activation {
    serial: u64,
    // Direct control edits run input and change without posting an engine turn.
    turn: Option<u64>,
}

impl Activation {
    fn includes(&self, engine: &crate::core_engine::CoreEngine, ticket: u64) -> bool {
        // A timer due before a press can release a mutation in the same drain.
        self.serial != 0
            && self.turn.is_none_or(|index| {
                engine
                    .call_turns(index)
                    .next()
                    .is_some_and(|turn| turn.index == index && turn.released.contains(&ticket))
            })
    }
}

fn unavailable() -> Reply {
    Reply::Called(Err(failed(None)))
}

/// The app reads `code` from the failure, or `error` without one. A reason can follow the code
/// after a space.
fn failed(failure: Option<&str>) -> CallFailure {
    let (code, reason) = match failure.map(|text| text.split_once(' ').unwrap_or((text, ""))) {
        Some((code, reason)) => (Some(code), reason),
        None => (None, ""),
    };
    let message = match code {
        _ if !reason.is_empty() => reason,
        Some("targetGone") => "View command target is gone",
        Some("TooLarge") => "The call is too large for Android to pass on",
        Some("PermissionDenied") => {
            "The app has no permission for this call. The person can allow it in Settings"
        }
        _ => "Android module operation failed",
    };
    CallFailure::with_source_code(
        CallFailureKind::Unavailable,
        message,
        code.map(str::to_owned),
    )
}

/// The text at the start of `bytes`, in the encoding of a `Value`, and what follows it.
#[cfg(any(exact_restoration_state, not(exact_core_product)))]
fn subject_first(bytes: &[u8]) -> Option<(String, Vec<u8>)> {
    let (length, rest) = bytes.strip_prefix(&[2])?.split_first_chunk()?;
    let (subject, answer) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
    Some((String::from_utf8(subject.to_vec()).ok()?, answer.to_vec()))
}

#[cfg(feature = "ibex-carrier")]
pub(crate) const READERS: bool = cfg!(all(
    feature = "app-modules",
    any(
        exact_script_streams,
        not(any(target_os = "android", exact_core_product))
    )
));

#[cfg(feature = "ibex-carrier")]
pub(crate) fn opens_stream(plan: &exact_plan::Plan, request: &exact_js_ibex::LocalRequest) -> bool {
    READERS
        && plan.modules.iter().any(|row| {
            row.live
                && plan.str(row.package) == request.package
                && plan.str(row.declared) == request.operation
        })
}

#[cfg(feature = "ibex-carrier")]
pub(crate) fn reader_number(request: &exact_js_ibex::LocalRequest) -> Option<u64> {
    use exact_js_ibex::carrier::arrays;
    let (_, args) = arrays::split(&request.args).ok()?;
    match exact_plan::Value::from_bytes(args).ok()? {
        exact_plan::Value::Number(open) => Some(open as u64),
        _ => None,
    }
}

#[cfg(feature = "ibex-carrier")]
pub(crate) fn sample_reply(bytes: &[u8]) -> Option<Vec<u8>> {
    use exact_js_ibex::carrier::arrays;
    use exact_plan::Value;
    let (_, payload) = arrays::split(bytes).ok()?;
    let mut reply = bytes[..bytes.len() - payload.len()].to_vec();
    reply.extend(Value::list(vec![Value::from_bytes(payload).ok()?]).to_bytes());
    Some(reply)
}

#[cfg(feature = "ibex-carrier")]
pub(crate) fn configure(carrier: exact_js_ibex::IbexAppCarrier) -> exact_js_ibex::IbexAppCarrier {
    let carrier = carrier.with_local_arrays();
    if READERS
        && (cfg!(exact_script_streams)
            || (carrier.plan().modules.iter().any(|m| m.live)
                && exact_js_ibex::IbexAppCarrier::reads_local_streams(carrier.bytecode())))
    {
        carrier.with_local_streams()
    } else {
        carrier
    }
}

#[cfg(feature = "ibex-carrier")]
enum ScriptStep {
    Waiting,
    #[cfg(feature = "app-modules")]
    Yielded,
    Reply(Reply),
}

impl LocalCalls {
    pub(super) fn activate(&mut self, turn: Option<u64>) {
        self.activation = Activation {
            serial: self.next(),
            turn,
        };
    }

    fn next(&mut self) -> u64 {
        self.serial = self
            .serial
            .checked_add(1)
            .filter(|s| *s <= i64::MAX as u64)
            .expect("call serial exhausted");
        self.serial
    }

    pub(crate) fn issue(
        &mut self,
        cap: Capability,
        package: &str,
        name: &str,
        args: &[u8],
        activation: u64,
    ) -> u64 {
        let id = self.queue(package, name, args, activation);
        let kind = match (package, name) {
            ("exact/account", "exactAccount") => Kind::AccountRead,
            #[cfg(feature = "data-actor")]
            ("exact/account", "exactSignOut") => Kind::SignOut,
            ("exact/account", _) => Kind::AccountChange,
            _ => Kind::Module,
        };
        self.active.insert(id, (cap, kind));
        id
    }

    /// Whether calls wait for Kotlin. Any pump can take them from a session actor, and only
    /// the host's drain passes them on.
    #[cfg(all(feature = "data-actor", not(exact_no_actor_modules)))]
    pub(crate) fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Frame a call for Kotlin under a new ticket. The caller keeps what waits for the ticket.
    pub(crate) fn queue(&mut self, package: &str, name: &str, args: &[u8], activation: u64) -> u64 {
        let id = self.next();
        let mut frame = Vec::with_capacity(24 + package.len() + name.len() + args.len());
        frame.extend_from_slice(&id.to_le_bytes());
        frame.extend_from_slice(&activation.to_le_bytes());
        for s in [package, name] {
            frame.extend_from_slice(&(s.len() as u32).to_le_bytes());
            frame.extend_from_slice(s.as_bytes());
        }
        frame.extend_from_slice(args);
        self.pending.push((id, frame));
        id
    }

    #[cfg(feature = "ibex-carrier")]
    pub(crate) fn pull_reader(&mut self, ticket: u64) {
        let mut frame = (-(ticket as i64)).to_le_bytes().to_vec();
        frame.extend_from_slice(&2u64.to_le_bytes());
        self.pending.push((ticket, frame));
    }

    /// A reader keeps one Kotlin lease across requests. Its opening number is local to
    /// the invocation, so two scripts may both be reading stream one. A call keeps the
    /// `activation` only if the script asked before it first waited.
    #[cfg(feature = "ibex-carrier")]
    pub(crate) fn request(
        &mut self,
        plan: &exact_plan::Plan,
        cap: &Capability,
        request: &exact_js_ibex::LocalRequest,
        activation: u64,
    ) -> Option<u64> {
        use exact_js_ibex::carrier::{CLOSE, NEXT};

        if READERS && matches!(request.operation.as_str(), NEXT | CLOSE) {
            let open = reader_number(request)?;
            let (&ticket, (_, kind)) = self.active.iter_mut().find(|(_, (owner, kind))| {
                *kind == Kind::Reader(open) && owner.ticket() == cap.ticket()
            })?;
            if request.operation == CLOSE {
                *kind = Kind::Retired;
                return None;
            }
            self.pull_reader(ticket);
            return Some(ticket);
        }
        let stream = opens_stream(plan, request);
        let ticket = self.issue(
            cap.clone(),
            &request.package,
            &request.operation,
            &request.args,
            match (stream, request.before_wait) {
                (true, _) => u64::MAX,
                (false, true) => activation,
                (false, false) => 0,
            },
        );
        if stream {
            self.active.get_mut(&ticket).unwrap().1 = Kind::Reader(request.id);
            self.sequences.insert(ticket, 0);
        }
        Some(ticket)
    }

    // Each Promise can issue several requests. A continuation belongs to that invocation,
    // even when another invocation is waiting on the same function and arguments.
    #[cfg(feature = "ibex-carrier")]
    fn advance(
        &mut self,
        engine: &mut crate::core_engine::CoreEngine,
        id: u64,
        cap: &Capability,
        mut call: LocalCall,
        activation: u64,
    ) -> ScriptStep {
        // Returning from a loop can close its iterator in the same turn as the reply.
        for request in call.take_requests() {
            if let Some(ticket) = self.request(engine.plan(), cap, &request, activation) {
                self.continuations.insert(ticket, (id, request.id));
            }
        }
        if let Some(reply) = call.take_reply() {
            return ScriptStep::Reply(reply);
        }
        #[cfg(feature = "app-modules")]
        if let Some((sequence, bytes)) = READERS.then(|| call.take_value()).flatten() {
            let Ok(value) = exact_plan::Value::from_bytes(&bytes) else {
                return ScriptStep::Reply(unavailable());
            };
            if sequence == 1 && engine.open_actor_read(cap) != Verdict::Accepted {
                return ScriptStep::Reply(unavailable());
            }
            if engine.publish_module_value(cap, sequence, value) != Verdict::Accepted {
                return ScriptStep::Reply(unavailable());
            }
            // Even a yield that changes no pixels needs another turn. Give each pull
            // a fresh ticket so a repeated acknowledgement cannot skip a value.
            let ticket = self.next();
            self.active.insert(ticket, (cap.clone(), Kind::Pull(id)));
            self.pending.push((ticket, ticket.to_le_bytes().to_vec()));
            self.scripts.insert(id, (cap.clone(), call));
            return ScriptStep::Yielded;
        }
        self.scripts.insert(id, (cap.clone(), call));
        ScriptStep::Waiting
    }
}

impl Session {
    pub(super) fn activate_input(&mut self, verdict: Verdict) {
        if verdict == Verdict::Accepted {
            if let Some(turn) = self.engine.latest_turn() {
                self.local_calls.activate(Some(turn.index));
            }
        }
    }

    // A single drain owns both carriers. Giving either carrier the whole queue would
    // consume the other carrier's replies in apps using both Kotlin and TypeScript.
    pub(crate) fn pump_with_local_calls(&mut self, now_ms: u64) {
        for _round in 0..16 {
            let fenced = self.engine.sync_auth_fence();
            #[cfg(feature = "data-actor")]
            if _round == 0 {
                if let Some(actor) = &mut self.data_actor {
                    actor.drain(&mut self.engine, &mut self.local_calls);
                }
            }
            #[cfg(exact_app_library)]
            self.sync_app_libraries_account(fenced);
            #[cfg(not(exact_app_library))]
            let _ = fenced;
            #[cfg(all(exact_app_http, feature = "ibex-carrier"))]
            let mut progressed = self.drain_app_http();
            #[cfg(not(all(exact_app_http, feature = "ibex-carrier")))]
            let mut progressed = false;
            #[cfg(exact_app_library)]
            {
                progressed |= self.drain_app_libraries(false);
            }
            let _ = self.loader.pump(
                crate::core_engine::core(&mut self.engine),
                &mut self.transport,
                now_ms,
            );
            #[cfg(feature = "app-modules")]
            let calls = self.engine.take_module_calls(false);
            #[cfg(not(feature = "app-modules"))]
            let calls = self
                .engine
                .released_calls()
                .into_iter()
                .map(|c| (c, false, None::<u32>));
            let activation = std::mem::take(&mut self.local_calls.activation);
            for (call, _, _origin) in calls {
                if self.engine.sync_auth_fence() {
                    progressed = true;
                    break;
                }
                if self.engine.check_reply_admitted(&call.capability).is_err() {
                    continue;
                }
                let plan = self.engine.plan();
                let activated = if activation.includes(&self.engine, call.capability.ticket())
                    && plan
                        .mutations
                        .iter()
                        .any(|m| plan.str(m.name) == call.target)
                {
                    activation.serial
                } else {
                    0
                };
                if exact_plan::is_account_source(&call.source) {
                    self.local_calls.issue(
                        call.capability,
                        "exact/account",
                        &call.source,
                        &call.args,
                        activated,
                    );
                    continue;
                }
                #[cfg(not(exact_no_module_calls))]
                if let Some(row) = plan.module_named(&call.source) {
                    let package = plan.str(row.package);
                    if package.starts_with("local/") {
                        let id = self.local_calls.issue(
                            call.capability,
                            package,
                            plan.str(row.declared),
                            &call.args,
                            activated,
                        );
                        #[cfg(feature = "app-modules")]
                        if let Some(mount) = _origin.and_then(|at| self.surviving_mount(at)) {
                            self.local_calls.mounts.insert(id, mount);
                        }
                        if row.live {
                            self.local_calls.sequences.insert(id, 0);
                        }
                        continue;
                    }
                }
                #[cfg(exact_app_library)]
                let Some(call) = self.route_app_library(call, activated) else {
                    continue;
                };
                #[cfg(exact_rust_sources)]
                if exact_core_plan::app_source_names(self.engine.plan())
                    .any(|name| name == call.source)
                {
                    self.source_calls.pending.push(call);
                    continue;
                }
                if !self.answer_by_script(call, activated) {
                    continue;
                }
                progressed = true;
            }
            #[cfg(feature = "data-actor")]
            if let Some(actor) = &mut self.data_actor {
                progressed |= actor.reconcile(&mut self.engine);
            }
            if !progressed {
                break;
            }
        }
    }

    /// A reply, a yield or a reset can release more work in this turn.
    pub(crate) fn answer_by_script(
        &mut self,
        call: exact_engine_api::Call<Capability>,
        activated: u64,
    ) -> bool {
        #[cfg(feature = "data-actor")]
        if let Some(actor) = self.data_actor.as_mut().filter(|a| a.owns(&call.source)) {
            if let Some(app) = &self.ibex {
                return actor.issue(&mut self.engine, app, call, activated);
            }
            let _ = self.engine.deliver(&call.capability, unavailable());
            return true;
        }
        #[cfg(all(exact_app_http, feature = "ibex-carrier"))]
        let Some(call) = self.send_app_http(call, activated) else {
            return false;
        };
        #[cfg(feature = "ibex-carrier")]
        let reply = if let Some(carrier) = self.ibex.as_mut() {
            if self.engine.plan().modules.is_empty() {
                carrier.answer(&call, call.capability.info().kind())
            } else {
                let script = carrier.start_local_answer(&call, call.capability.info().kind());
                let id = self.local_calls.next();
                match self.local_calls.advance(
                    &mut self.engine,
                    id,
                    &call.capability,
                    script,
                    activated,
                ) {
                    ScriptStep::Reply(reply) => reply,
                    ScriptStep::Waiting => return false,
                    #[cfg(feature = "app-modules")]
                    ScriptStep::Yielded => return true,
                }
            }
        } else {
            unavailable()
        };
        #[cfg(not(feature = "ibex-carrier"))]
        let reply = {
            let _ = activated;
            unavailable()
        };
        if !self.engine.sync_auth_fence() {
            let _ = self.engine.deliver(&call.capability, reply);
        }
        true
    }

    /// In an app with `restore` states the answer to `exactAccount` starts with the subject as a
    /// text (`native_views/account.rs` in the Android tool), whatever fields the app declares.
    #[cfg(any(exact_restoration_state, not(exact_core_product)))]
    fn name_window_account<'a>(
        &mut self,
        kind: Kind,
        bytes: Result<Vec<u8>, Option<&'a str>>,
    ) -> Result<Vec<u8>, Option<&'a str>> {
        let restores = self.engine.plan().has_restoration_state();
        if !restores || kind != Kind::AccountRead {
            return bytes;
        }
        let answer = bytes.and_then(|bytes| subject_first(&bytes).ok_or(None));
        // Without an answer nobody is known to be signed in.
        let subject = answer.as_ref().map_or("", |(subject, _)| subject);
        self.engine.set_window_account(subject);
        answer.map(|(_, answer)| answer)
    }

    /// Whether the app still shows the account from before a sign-in or a sign-out.
    #[cfg(exact_event_streams)]
    pub(crate) fn reads_account(&self) -> bool {
        self.local_calls.active.values().any(|(cap, kind)| {
            *kind == Kind::AccountRead && self.engine.check_reply_admitted(cap).is_ok()
        })
    }

    /// The nearest mount around a press that its own turn left in place. That turn can
    /// replace the button with a spinner.
    #[cfg(all(feature = "app-modules", not(exact_no_module_calls)))]
    fn surviving_mount(&self, at: exact_engine_api::ContentOwnerId) -> Option<(u32, u32)> {
        let around = |&(node, _): &(u32, u32)| {
            let parent = self.snapshot.parent(node)?;
            Some((parent, self.snapshot.item(parent)?.node.generation))
        };
        std::iter::successors(Some((at.node, at.generation)), around)
            .find(|&(node, generation)| self.engine.node_generation(node) == Some(generation))
    }

    // A navigation reset retries reads. Sign-out must not reopen them with the old subject.
    fn end_account_client(&mut self) {
        #[cfg(feature = "data-actor")]
        if let Some(actor) = &mut self.data_actor {
            actor.end(&mut self.engine, "[js:retired]");
        }
    }

    /// A refused refresh signs out without an exactSignOut mutation to settle.
    pub fn account_signed_out(&mut self, now_ms: u64) {
        self.end_account_client();
        self.engine.enable_accounts();
        let _ = self.engine.refresh_terminal_sources(&["exactAccount"]);
        self.pump_loader(now_ms);
    }

    /// Pending local work, omitting calls whose owner retired before dispatch.
    pub fn take_local_calls(&mut self) -> Vec<u8> {
        self.engine.sync_auth_fence();
        #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
        let compiled_reqs = self.take_compiled_package_requests();
        let plan = self.engine.plan();
        let calls = &mut self.local_calls;
        let mut bytes = Vec::new();
        #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
        {
            for req in compiled_reqs {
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
                            matches_pkg(plan.str(m.package), &package)
                                && plan.str(m.declared) == operation
                        }) else {
                            reply(Err((
                                "E_UNAVAILABLE".into(),
                                format!("package {package}.{operation} is not linked in this app"),
                            )));
                            continue;
                        };
                        let id = calls.next();
                        let activation = calls.next();
                        let framed = frame_sidecars(&views, &args_bytes);
                        let mut frame = id.to_le_bytes().to_vec();
                        frame.extend_from_slice(&activation.to_le_bytes());
                        let pkg = plan.str(row.package);
                        let op = plan.str(row.declared);
                        for s in [pkg, op] {
                            frame.extend_from_slice(&(s.len() as u32).to_le_bytes());
                            frame.extend_from_slice(s.as_bytes());
                        }
                        frame.extend_from_slice(&framed);
                        calls.compiled_calls.insert(id, (alive, reply));
                        bytes.extend_from_slice(&(frame.len() as u32).to_le_bytes());
                        bytes.extend_from_slice(&frame);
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
                            matches_pkg(plan.str(m.package), &package)
                                && plan.str(m.declared) == event
                        }) else {
                            on_event(Err(Some((
                                "E_UNAVAILABLE".into(),
                                format!(
                                    "package event {package}.{event} is not linked in this app"
                                ),
                            ))));
                            continue;
                        };
                        let id = calls.next();
                        let activation = calls.next();
                        let framed = frame_sidecars(&views, &args_bytes);
                        let mut frame = id.to_le_bytes().to_vec();
                        frame.extend_from_slice(&activation.to_le_bytes());
                        let pkg = plan.str(row.package);
                        let op = plan.str(row.declared);
                        for s in [pkg, op] {
                            frame.extend_from_slice(&(s.len() as u32).to_le_bytes());
                            frame.extend_from_slice(s.as_bytes());
                        }
                        frame.extend_from_slice(&framed);
                        calls.compiled_subs.insert(id, (alive, on_event));
                        bytes.extend_from_slice(&(frame.len() as u32).to_le_bytes());
                        bytes.extend_from_slice(&frame);
                    }
                }
            }
            calls.compiled_calls.retain(|&id, (alive, _)| {
                if alive.load(std::sync::atomic::Ordering::Acquire) {
                    return true;
                }
                bytes.extend_from_slice(&8u32.to_le_bytes());
                bytes.extend_from_slice(&(-(id as i64)).to_le_bytes());
                false
            });
            calls.compiled_subs.retain(|&id, (alive, _)| {
                if alive.load(std::sync::atomic::Ordering::Acquire) {
                    return true;
                }
                bytes.extend_from_slice(&8u32.to_le_bytes());
                bytes.extend_from_slice(&(-(id as i64)).to_le_bytes());
                false
            });
        }
        let _ = plan;
        calls.active.retain(|&id, (cap, kind)| {
            if *kind != Kind::Retired && self.engine.check_reply_admitted(cap).is_ok() {
                return true;
            }
            #[cfg(feature = "ibex-carrier")]
            if matches!(kind, Kind::Pull(_)) {
                return false;
            }
            // Negative tickets revoke an already dispatched Kotlin context.
            bytes.extend_from_slice(&8u32.to_le_bytes());
            bytes.extend_from_slice(&(-(id as i64)).to_le_bytes());
            false
        });
        calls
            .sequences
            .retain(|id, _| calls.active.contains_key(id));
        #[cfg(feature = "ibex-carrier")]
        {
            calls
                .scripts
                .retain(|_, (cap, _)| self.engine.check_reply_admitted(cap).is_ok());
            calls
                .continuations
                .retain(|ticket, _| calls.active.contains_key(ticket));
        }
        #[cfg(all(feature = "data-actor", not(exact_no_actor_modules)))]
        for id in self.data_actor.iter_mut().flat_map(|a| a.take_revoked()) {
            bytes.extend_from_slice(&8u32.to_le_bytes());
            bytes.extend_from_slice(&(-(id as i64)).to_le_bytes());
        }
        for (id, frame) in calls.pending.drain(..) {
            #[cfg(all(feature = "data-actor", not(exact_no_actor_modules)))]
            let actor = (self.data_actor.as_mut()).is_some_and(|a| a.dispatch(&self.engine, id));
            #[cfg(any(not(feature = "data-actor"), exact_no_actor_modules))]
            let actor = false;
            if actor || calls.active.contains_key(&id) {
                bytes.extend_from_slice(&(frame.len() as u32).to_le_bytes());
                bytes.extend_from_slice(&frame);
            }
        }
        // A second word says that the call lives but the screen that asked is gone.
        #[cfg(all(feature = "app-modules", not(exact_no_module_calls)))]
        calls.mounts.retain(|id, &mut (node, generation)| {
            let live = self.engine.node_generation(node) == Some(generation);
            if !live && calls.active.contains_key(id) {
                bytes.extend_from_slice(&16u32.to_le_bytes());
                bytes.extend_from_slice(&(-(*id as i64)).to_le_bytes());
                bytes.extend_from_slice(&1u64.to_le_bytes());
            }
            live && calls.active.contains_key(id)
        });
        bytes
    }

    /// Return a verdict to drain only when the sample committed or a due timer ran.
    /// A refused sample leaves the expected sequence unchanged.
    #[cfg(feature = "app-modules")]
    pub fn publish_local_sample(
        &mut self,
        id: u64,
        sequence: u64,
        bytes: &[u8],
        now_ms: u64,
    ) -> Option<Verdict> {
        self.engine.sync_auth_fence();
        #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
        if let Some((alive, on_event)) = self.local_calls.compiled_subs.get(&id) {
            if !alive.load(std::sync::atomic::Ordering::Acquire) {
                return None;
            }
            let (views, payload) = split_sidecars(bytes);
            on_event(Ok((payload, views)));
            return Some(Verdict::Accepted);
        }
        #[cfg(all(feature = "data-actor", not(exact_no_actor_modules)))]
        #[cfg(any(
            exact_script_streams,
            not(any(target_os = "android", exact_core_product))
        ))]
        {
            if let Some(actor) = &mut self.data_actor {
                if actor.awaits(&self.engine, id) {
                    return actor.sample(&mut self.engine, id, sequence, bytes);
                }
            }
        }
        let (cap, kind) = self.local_calls.active.get(&id)?;
        if *kind == Kind::Retired {
            return None;
        }
        let previous = self.local_calls.sequences.get_mut(&id)?;
        if previous.checked_add(1)? != sequence {
            return None;
        }
        #[cfg(feature = "ibex-carrier")]
        if let Kind::Reader(_) = kind {
            let reply = sample_reply(bytes)?;
            *previous = sequence;
            return self
                .resume_local_call(id, cap.clone(), *kind, Ok(reply), now_ms)
                .then_some(Verdict::Accepted);
        }
        let value = exact_plan::Value::from_bytes(bytes).ok()?;
        let before = self.engine.next_turn_index();
        let verdict = self.engine.publish_module_value(cap, sequence, value);
        if verdict == Verdict::Accepted {
            *previous = sequence;
        } else if self.engine.next_turn_index() == before {
            return None;
        }
        self.pump_loader(now_ms);
        Some(verdict)
    }

    /// Consume the ticket before delivering, including cancellation and decoding failures.
    /// When the presenting screen is gone, retire a direct call or reject the actor's promise.
    pub fn complete_local_call(&mut self, id: u64, bytes: Option<Vec<u8>>, now_ms: u64) -> bool {
        self.answer_local_call(id, bytes.ok_or(None), now_ms)
    }

    /// The error is the code of the failure, if the call has one, and can have a reason after a space.
    pub fn answer_local_call(
        &mut self,
        id: u64,
        bytes: Result<Vec<u8>, Option<&str>>,
        now_ms: u64,
    ) -> bool {
        #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
        if let Some((alive, reply)) = self.local_calls.compiled_calls.remove(&id) {
            if !alive.load(std::sync::atomic::Ordering::Acquire) {
                return false;
            }
            match bytes {
                Ok(raw) => {
                    let (views, payload) = split_sidecars(&raw);
                    reply(Ok((payload, views)));
                }
                Err(err) => {
                    let cf = failed(err);
                    reply(Err((cf.failure_code().to_owned(), cf.message)));
                }
            }
            return true;
        }
        #[cfg(all(exact_app_library, any(test, exact_app_packages)))]
        if let Some((alive, on_event)) = self.local_calls.compiled_subs.remove(&id) {
            if !alive.load(std::sync::atomic::Ordering::Acquire) {
                return false;
            }
            match bytes {
                Ok(_) => on_event(Err(None)),
                Err(err) => {
                    let cf = failed(err);
                    on_event(Err(Some((cf.failure_code().to_owned(), cf.message))));
                }
            }
            return true;
        }
        #[cfg(all(feature = "data-actor", not(exact_no_actor_modules)))]
        if let Some(actor) = &mut self.data_actor {
            self.engine.sync_auth_fence();
            if actor.awaits(&self.engine, id) {
                let result = match bytes {
                    #[cfg(any(
                        exact_script_streams,
                        not(any(target_os = "android", exact_core_product))
                    ))]
                    Ok(_) if actor.reading(id) => Ok(exact_plan::Value::list(vec![]).to_bytes()),
                    Ok(reply) if reply.is_empty() => {
                        Err(failed(Some("targetGone the screen that asked has gone")))
                    }
                    other => other.map_err(failed),
                };
                return actor.complete(&mut self.engine, id, result);
            }
        }
        let Entry::Occupied(entry) = self.local_calls.active.entry(id) else {
            return false;
        };
        if entry.get().1 == Kind::Retired {
            return false;
        }
        let (cap, kind) = entry.remove();
        self.local_calls.sequences.remove(&id);
        self.engine.sync_auth_fence();
        if self.engine.check_reply_admitted(&cap).is_err() {
            return false;
        }
        #[cfg(feature = "ibex-carrier")]
        if let Kind::Pull(script) = kind {
            let Some((_, mut call)) = self.local_calls.scripts.remove(&script) else {
                return false;
            };
            call.pull();
            if let ScriptStep::Reply(reply) =
                self.local_calls
                    .advance(&mut self.engine, script, &cap, call, 0)
            {
                let _ = self.engine.deliver(&cap, reply);
            }
            self.pump_loader(now_ms);
            return true;
        }
        #[cfg(feature = "ibex-carrier")]
        if let Kind::Reader(_) = kind {
            // The Kotlin stream answers with its last sample. The script already read it.
            let result = bytes
                .map(|_| exact_plan::Value::list(vec![]).to_bytes())
                .map_err(failed);
            return self.resume_local_call(id, cap, kind, result, now_ms);
        }
        #[cfg(feature = "app-modules")]
        if bytes.as_ref().is_ok_and(Vec::is_empty) {
            let verdict = self.engine.retire_module_call(&cap);
            self.pump_loader(now_ms);
            return verdict == Verdict::Accepted;
        }
        #[cfg(any(exact_restoration_state, not(exact_core_product)))]
        let bytes = self.name_window_account(kind, bytes);
        // The account provider prefixes the app's chosen record with its own success bit.
        #[cfg(feature = "data-actor")]
        let bytes = if kind == Kind::SignOut && self.data_actor.is_some() {
            bytes.and_then(|bytes| {
                let [1, ok @ 0..=1, answer @ ..] = bytes.as_slice() else {
                    return Err(None);
                };
                if *ok == 1 {
                    self.end_account_client();
                }
                Ok(answer.to_vec())
            })
        } else {
            bytes
        };
        self.resume_local_call(id, cap, kind, bytes.map_err(failed), now_ms)
    }

    fn resume_local_call(
        &mut self,
        id: u64,
        cap: Capability,
        kind: Kind,
        result: Result<Vec<u8>, CallFailure>,
        now_ms: u64,
    ) -> bool {
        #[cfg(not(feature = "ibex-carrier"))]
        let _ = id;
        #[cfg(all(exact_app_http, feature = "ibex-carrier"))]
        if self.complete_app_http(id, &result) {
            return true;
        }
        #[cfg(feature = "ibex-carrier")]
        let reply = if let Some((script, request)) = self.local_calls.continuations.remove(&id) {
            let Some((_, mut call)) = self.local_calls.scripts.remove(&script) else {
                return false;
            };
            if call.complete_reply(request, result).is_err() {
                unavailable()
            } else if let ScriptStep::Reply(reply) =
                self.local_calls
                    .advance(&mut self.engine, script, &cap, call, 0)
            {
                reply
            } else {
                // A yield can release dependent work before the page asks for another value.
                self.pump_loader(now_ms);
                return true;
            }
        } else {
            Reply::Called(result)
        };
        #[cfg(not(feature = "ibex-carrier"))]
        let reply = Reply::Called(result);
        // Each reply can start a request in its own `then` action, even when
        // another sign-in or sign-out is already waiting.
        let changed = kind == Kind::AccountChange;
        #[cfg(feature = "data-actor")]
        let changed = changed || kind == Kind::SignOut;
        if changed && self.engine.account_seal().is_some() {
            self.engine.enable_accounts();
        }
        let verdict = self.engine.deliver(&cap, reply);
        if changed {
            let _ = self.engine.refresh_terminal_sources(&["exactAccount"]);
            #[cfg(exact_app_library)]
            if matches!(verdict, Verdict::Queued | Verdict::Accepted) {
                self.sync_app_libraries_account(true);
            }
        }
        self.pump_loader(now_ms);
        matches!(verdict, Verdict::Queued | Verdict::Accepted)
    }
}

#[cfg(all(test, exact_app_library, exact_app_packages))]
#[test]
fn android_frame_sidecars_always_enables_beside_mode_and_round_trips() {
    let empty_framed = frame_sidecars(&[], b"payload");
    assert_eq!(
        empty_framed.first().copied(),
        Some(0xfe),
        "compiled package calls with 0 input views must still pass 0xfe so Kotlin answers with raw sidecars"
    );
    let (views, body) = split_sidecars(&empty_framed);
    assert!(views.is_empty());
    assert_eq!(body, b"payload");

    let with_bytes = frame_sidecars(
        &[exact_library_session::Table::from_vec(vec![1, 2, 3])],
        b"body",
    );
    let (views, body) = split_sidecars(&with_bytes);
    assert_eq!(views, vec![vec![1, 2, 3]]);
    assert_eq!(body, b"body");
}

#[cfg(all(test, exact_app_library, exact_app_packages))]
#[test]
fn android_compiled_package_call_sets_monotonic_activation_serial() {
    use exact_plan::builder::PlanBuilder;
    use exact_plan::TypeKind;
    use std::sync::{atomic::AtomicBool, Arc};

    let mut b = PlanBuilder::from_plan(
        contract::compile("component App:\n  view:\n    text \"ok\"\n").unwrap(),
    );
    let unit_ty = b.primitive(TypeKind::Unit);
    let src = b.source("readText", &[], unit_ty);
    b.module(
        src,
        ("clipboard", "@exact/clipboard"),
        "readText",
        false,
        false,
        "",
        "",
        "",
    );
    let plan = b.finish().unwrap().encode();
    let mut session = Session::boot_with_kept_and_ibc(
        &plan,
        1,
        exact_engine_api::Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        },
        exact_engine_api::SafeAreaInsets::default(),
        crate::FixedMeasure,
        None,
        None,
    )
    .unwrap();
    let push = |s: &mut Session| {
        s.app_libraries.packages_mailbox.lock().unwrap().push(
            crate::library_services::CompiledPackageRequest::Call {
                package: "@exact/clipboard".into(),
                operation: "readText".into(),
                args_bytes: exact_plan::Value::list(vec![]).to_bytes(),
                views: Vec::new(),
                alive: Arc::new(AtomicBool::new(true)),
                reply: Box::new(|_| {}),
            },
        );
    };
    push(&mut session);
    push(&mut session);
    let bytes = session.take_local_calls();
    let mut at = 0usize;
    let mut activations = Vec::new();
    while at < bytes.len() {
        let size = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        at += 4;
        let _id = i64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
        let act = u64::from_le_bytes(bytes[at + 8..at + 16].try_into().unwrap());
        activations.push(act);
        at += size;
    }
    assert_eq!(activations.len(), 2);
    assert!(
        activations[0] > 0 && activations[1] > activations[0],
        "compiled native Android package calls must emit strictly increasing positive activation serials (got {activations:?})"
    );
}

#[cfg(all(test, exact_native, feature = "app-modules", feature = "ibex-carrier"))]
mod tests;
