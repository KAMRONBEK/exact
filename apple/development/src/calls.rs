use super::{c_void, carries_press, json, slice, Engine, Session, Ticket, Verdict};
use crate::calls_wire::{
    AppCallExchange, AppCallInspection, AppCallRecord, AppCallRequest,
    AppCalls as AppCallRequestWire,
};
#[cfg(exact_apple_canvas)]
use exact_apple_session::canvas::Interim as CallEngine;
use exact_apple_session::CoreEngine;
use exact_engine_api::{Call, Calls as _, Node, Reply, Turn};
#[cfg(not(exact_apple_canvas))]
type CallEngine = CoreEngine;
type Capability = <CallEngine as Engine>::Capability;

fn calling(engine: &CallEngine) -> &CoreEngine {
    #[cfg(exact_apple_canvas)]
    return engine.calling();
    #[cfg(not(exact_apple_canvas))]
    engine
}
use std::collections::BTreeMap;

#[derive(Default)]
struct AppCalls {
    output: String,
    last: Option<(AppCallRequestWire, String)>,
    held: BTreeMap<Ticket, Held>,
    next_turn: u64,
    /// The first turn `released` has not examined.
    unseen_turn: u64,
    seed_scan: bool,
}

struct Held {
    capability: Capability,
    target: String,
    source: String,
    settled: Option<Settlement>,
}

enum Settlement {
    Accepted(String),
    Refused(Option<String>),
    Cancelled,
}

impl Settlement {
    fn message(&self) -> &str {
        match self {
            Self::Accepted(status) => status,
            Self::Refused(cause) => cause
                .as_deref()
                .unwrap_or("delivery refused; inspect the turn"),
            Self::Cancelled => "cancelled",
        }
    }
}

impl AppCalls {
    fn new() -> Self {
        let mut args = std::env::args();
        let seed_scan = args.find(|arg| arg == "--host-seed").is_some()
            && args.next().as_deref() == Some("app-calls-scan-history");
        Self {
            seed_scan,
            ..Self::default()
        }
    }

    fn exchange(
        &mut self,
        s: &mut Session,
        request: &AppCallRequest,
    ) -> Result<AppCallExchange<Turn>, String> {
        let engine = &mut s.engine()?.engine;
        let mut result = AppCallExchange::default();
        match request {
            AppCallRequest::Inspect => {
                result.inspection = Some(AppCallInspection {
                    calls: self.records(),
                    turns: engine.turns(0),
                });
                return Ok(result);
            }
            AppCallRequest::Take => {}
            AppCallRequest::Deliver { capability, reply } => {
                result.work.keys += 1;
                let held = self
                    .held
                    .get_mut(&capability.ticket)
                    .filter(|held| CallEngine::info(&held.capability) == *capability);
                let verdict = held.map_or(Verdict::UnknownCapability, |held| {
                    held.deliver(engine, reply.clone())
                });
                result.verdict = Some(verdict);
                if !verdict.delivered() {
                    return Ok(result);
                }
            }
        }
        let released = engine
            .take_calls()
            .into_iter()
            .map(
                |Call {
                     capability,
                     target,
                     source,
                     args,
                 }| {
                    let info = CallEngine::info(&capability);
                    self.held.insert(
                        info.ticket,
                        Held {
                            capability,
                            target: target.clone(),
                            source: source.clone(),
                            settled: None,
                        },
                    );
                    result.work.keys += 1;
                    Call {
                        capability: info,
                        target,
                        source,
                        args,
                    }
                },
            )
            .collect::<Vec<_>>();
        // The HTTP loader drains its own cancellations. App calls read the committed suffix.
        for turn in calling(engine).call_turns(self.next_turn) {
            self.next_turn = turn.index + 1;
            result.work.turns += 1;
            for &ticket in &turn.cancelled {
                result.work.keys += 1;
                if let Some(held) = self.held.get_mut(&ticket) {
                    held.settled = Some(Settlement::Cancelled);
                    result.cancelled.push(ticket);
                }
            }
        }
        result.work.keys += released.len();
        result.released = released
            .into_iter()
            .filter(|call| self.held[&call.capability.ticket].settled.is_none())
            .collect();
        result.work.ticket_visits = calling(engine).take_ticket_visits(self.seed_scan);
        Ok(result)
    }

    /// Whether a turn since the last look released or cancelled work that no exchange has
    /// seen. HTTP work counts too, and costs one empty exchange.
    fn released(&mut self, engine: &CallEngine) -> bool {
        let from = self.next_turn.max(self.unseen_turn);
        let mut released = false;
        for turn in calling(engine).call_turns(from) {
            self.unseen_turn = turn.index + 1;
            released |= !turn.released.is_empty() || !turn.cancelled.is_empty();
        }
        released
    }

    fn records(&self) -> Vec<AppCallRecord> {
        self.held
            .iter()
            .map(|(&ticket, held)| AppCallRecord {
                ticket,
                target: held.target.clone(),
                source: held.source.clone(),
                settled: held
                    .settled
                    .as_ref()
                    .map(|settled| settled.message().into()),
            })
            .collect()
    }
}

impl Held {
    fn deliver(&mut self, engine: &mut CallEngine, reply: Reply) -> Verdict {
        if let Some(settled) = &self.settled {
            return match settled {
                Settlement::Cancelled => Verdict::Cancelled,
                Settlement::Accepted(_) | Settlement::Refused(_) => Verdict::Consumed,
            };
        }
        let status = match &reply {
            Reply::Called(Ok(_)) => "answered".into(),
            Reply::Called(Err(failure)) => failure.message.clone(),
            _ => "reply is not an app call".into(),
        };
        let verdict = engine.deliver(&self.capability, reply);
        match verdict {
            Verdict::Accepted => self.settled = Some(Settlement::Accepted(status)),
            Verdict::CommitRefused => self.settled = Some(Settlement::Refused(None)),
            Verdict::ReplyRefused => {
                let ticket = CallEngine::info(&self.capability).ticket;
                let cause = calling(engine).call_refusal(ticket).map(str::to_owned);
                self.settled = Some(Settlement::Refused(cause));
            }
            _ => {}
        }
        verdict
    }
}

/// The development listener owns one call state until it closes.
#[no_mangle]
extern "C" fn exact_app_calls_create() -> *mut c_void {
    Box::into_raw(Box::new(AppCalls::new())).cast()
}

/// # Safety
/// The state is an unfreed return from create.
#[no_mangle]
unsafe extern "C" fn exact_app_calls_free(raw: *mut c_void) {
    drop(Box::from_raw(raw.cast::<AppCalls>()));
}

/// # Safety
/// The state and session are exclusive on main.
#[no_mangle]
unsafe extern "C" fn exact_app_calls_released(raw: *mut c_void, session: *mut c_void) -> bool {
    let calls = &mut *raw.cast::<AppCalls>();
    let session = &mut *session.cast::<Session>();
    session
        .engine()
        .is_ok_and(|loaded| calls.released(&loaded.engine))
}

/// # Safety
/// The state and session are exclusive on main. Bytes are readable and count writable.
/// The result is borrowed until the next exchange or free.
#[no_mangle]
unsafe extern "C" fn exact_app_calls_exchange(
    raw: *mut c_void,
    session: *mut c_void,
    bytes: *const u8,
    len: usize,
    abort_delivery: bool,
    count: *mut usize,
) -> *const u8 {
    let calls = &mut *raw.cast::<AppCalls>();
    let request = serde_json::from_slice::<AppCallRequestWire>(slice::from_raw_parts(bytes, len))
        .map_err(|_| "an app-call exchange must be a separate listener request".to_string());
    let respond = || {
        let request = request?;
        if let Some((last, output)) = &calls.last {
            if request == *last {
                *count = output.len();
                return Ok(output.as_ptr());
            }
        }
        let next = calls.last.as_ref().map_or(1, |(last, _)| last.seq + 1);
        if request.seq != next {
            return Err(format!(
                "app-call exchange {} arrived where {next} was due",
                request.seq
            ));
        }
        if abort_delivery && matches!(request.app_calls, AppCallRequest::Deliver { .. }) {
            return Err("app-call delivery aborted before commit".into());
        }
        let batch = calls.exchange(&mut *session.cast::<Session>(), &request.app_calls)?;
        let output = json!({"seq": request.seq, "appCalls": batch}).to_string();
        *count = output.len();
        let bytes = output.as_ptr();
        calls.last = Some((request, output));
        Ok(bytes)
    };
    match respond() {
        Ok(bytes) => bytes,
        Err(error) => {
            calls.output = json!({"error": error}).to_string();
            *count = calls.output.len();
            calls.output.as_ptr()
        }
    }
}

pub(super) trait InputTurns {
    fn input_verdict(&self, press: Option<(Node, u64)>) -> Verdict;
}

impl InputTurns for exact_apple_session::SessionLoader<CallEngine> {
    fn input_verdict(&self, press: Option<(Node, u64)>) -> Verdict {
        let engine = calling(&self.engine);
        press
            .and_then(|(node, from)| {
                let mut turns = engine.call_turns(from);
                turns.find(|turn| carries_press(turn, node))
            })
            .or_else(|| engine.latest_turn())
            .map_or(Verdict::Idle, |turn| turn.verdict)
    }
}

#[cfg(all(test, not(exact_apple_canvas)))]
#[test]
fn resident_app_calls_use_core_engine() {
    let _: fn(&CallEngine) -> &CoreEngine = calling;
}

#[cfg(all(test, not(exact_apple_canvas)))]
#[test]
fn a_release_is_noticed_once_unless_an_exchange_took_it() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../session/ios/tests/call-fixture/app.contract");
    let engine = CallEngine::from_app(&fixture, 7).unwrap();
    let mut session = Session::prepared::<true>(engine).unwrap();
    let noticed = |calls: &mut AppCalls, session: &mut Session| unsafe {
        exact_app_calls_released(
            (calls as *mut AppCalls).cast(),
            (session as *mut Session).cast(),
        )
    };
    let mut watching = AppCalls::default();
    assert!(noticed(&mut watching, &mut session));
    assert!(!noticed(&mut watching, &mut session));

    let mut taking = AppCalls::default();
    let taken = taking.exchange(&mut session, &AppCallRequest::Take);
    assert_eq!(taken.unwrap().released.len(), 1);
    assert!(!noticed(&mut taking, &mut session));
}

#[cfg(all(test, not(exact_apple_canvas)))]
#[test]
fn a_mistyped_call_reply_keeps_its_cause_in_inspection() {
    use std::path::Path;

    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../session/ios/tests/call-fixture/app.contract");
    let engine = CallEngine::from_app(&fixture, 7).unwrap();
    let mut session = Session::prepared::<true>(engine).unwrap();
    let mut listener = AppCalls::default();
    let [call] = listener
        .exchange(&mut session, &AppCallRequest::Take)
        .unwrap()
        .released
        .try_into()
        .expect("one released call");
    let request = AppCallRequest::Deliver {
        capability: call.capability.clone(),
        reply: Reply::Called(Ok(exact_plan::Value::Number(1.).to_bytes())),
    };
    let encoded = serde_json::to_vec(&AppCallRequestWire {
        seq: 1,
        app_calls: request.clone(),
    })
    .unwrap();
    let mut count = 0;
    let aborted: serde_json::Value = unsafe {
        let bytes = exact_app_calls_exchange(
            (&mut listener as *mut AppCalls).cast(),
            (&mut session as *mut Session).cast(),
            encoded.as_ptr(),
            encoded.len(),
            true,
            &mut count,
        );
        serde_json::from_slice(slice::from_raw_parts(bytes, count)).unwrap()
    };
    assert_eq!(aborted["error"], "app-call delivery aborted before commit");
    let inspected = listener
        .exchange(&mut session, &AppCallRequest::Inspect)
        .unwrap()
        .inspection
        .unwrap();
    assert!(inspected.calls[0].settled.is_none());
    assert!(!inspected
        .turns
        .iter()
        .any(|turn| matches!(turn.cause, exact_engine_api::Cause::Deliver(_))));

    let delivered = listener.exchange(&mut session, &request).unwrap();
    assert_eq!(delivered.verdict, Some(Verdict::ReplyRefused));
    assert_eq!(
        listener.exchange(&mut session, &request).unwrap().verdict,
        Some(Verdict::Consumed)
    );
    let inspected = listener
        .exchange(&mut session, &AppCallRequest::Inspect)
        .unwrap();
    let wire = serde_json::to_vec(&inspected).unwrap();
    let wire: AppCallExchange = serde_json::from_slice(&wire).unwrap();
    let [record] = wire
        .inspection
        .unwrap()
        .calls
        .try_into()
        .expect("one inspected call");
    assert_eq!(record.ticket, call.capability.ticket);
    assert_eq!(
        record.settled.as_deref(),
        Some("greet answered a value that is not its declared type: 1")
    );
}
