//! The functions of `app.ts` that read a stream of the app's own module (LLP 1172.008.003). One
//! waits for the next event of the test while the script's thread runs other functions, as on a
//! device.
use super::{failed, Faults, Local, Reply};
use contract_syntax::StreamEvent;
use exact_engine_api::{Call, CallFailure, CallFailureKind};
use exact_js_ibex::carrier::{LocalCall, CLOSE, NEXT};
use exact_js_ibex::{actor::ActorOperation, IbexAppCarrier, LocalRequest};
use exact_js_value::Shape;
use exact_plan::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// Why a loop fails that reaches the `error at` of its stream.
const INTERRUPTED: &str = "Stream interrupted";

/// The source of each stream that `app.ts` can read, by its package and its name there.
pub(crate) type Streams = HashMap<(String, String), String>;

pub(crate) fn streams(plan: &exact_plan::Plan) -> Streams {
    crate::test_faults::module_streams(plan)
        .map(|m| {
            let key = (plan.str(m.package).into(), plan.str(m.declared).into());
            (key, plan.str(plan.source(m.source).name).into())
        })
        .collect()
}

/// What each loop over one stream gets.
#[derive(Clone)]
pub(crate) struct Fixture {
    pub events: Arc<[(u32, StreamEvent)]>,
    shape: Shape,
    pub library: Option<exact_plan::TypesId>,
}

/// The fixtures by the source of the stream.
pub(crate) fn fixtures(
    plan: &exact_plan::Plan,
    compiled: &std::collections::BTreeSet<String>,
) -> Result<HashMap<String, Fixture>, String> {
    crate::test_faults::module_streams(plan)
        .map(|m| plan.source(m.source))
        .chain(plan.sources.iter().filter(|s| {
            let name = plan.str(s.name);
            name.contains('/') && compiled.contains(name)
        }))
        .map(|source| {
            let shape = Shape::from_plan(plan, source.ty)?;
            let events = Arc::default();
            let name = plan.str(source.name);
            let library = compiled.contains(name).then_some(source.ty);
            Ok((
                name.into(),
                Fixture {
                    events,
                    shape,
                    library,
                },
            ))
        })
        .collect()
}

/// What a function that waits gets.
pub(super) enum Next {
    /// The reply to one of its requests.
    Reply(u64, Result<Vec<u8>, CallFailure>),
    Actor(ActorOperation, Result<Vec<u8>, CallFailure>),
    /// The page has the last value of its iterator.
    Pull,
    /// Nobody waits for it.
    End,
}

/// What a function asks of a stream. A stream has the number of the request that opened it.
pub(super) enum Ask {
    Open {
        request: u64,
        source: String,
        args: Vec<u8>,
    },
    Next {
        stream: u64,
        request: u64,
    },
    Close(u64),
}

impl Ask {
    pub(super) fn from_request(request: &LocalRequest, streams: &Streams) -> Option<Self> {
        let id = request.id;
        if matches!(&*request.operation, NEXT | CLOSE) {
            let Ok(Value::Number(stream)) = Value::from_bytes(&request.args) else {
                unreachable!("a stream has a number")
            };
            let stream = stream as u64;
            return Some(match &*request.operation {
                NEXT => Self::Next {
                    stream,
                    request: id,
                },
                _ => Self::Close(stream),
            });
        }
        let key = (request.package.clone(), request.operation.clone());
        Some(Self::Open {
            request: id,
            source: streams.get(&key)?.clone(),
            args: request.args.clone(),
        })
    }
}

/// How far a function came that has not answered.
pub(super) struct Pause {
    pub asks: Vec<Ask>,
    /// The value that its iterator has now.
    pub value: Option<Vec<u8>>,
}

/// The functions that wait, on the thread of the script.
#[derive(Default)]
pub(super) struct Waiting(BTreeMap<u64, LocalCall>);

impl Waiting {
    pub fn start(
        &mut self,
        app: &IbexAppCarrier,
        key: u64,
        (call, kind): (Call<()>, exact_engine_api::Kind),
        hosts: (&Streams, Option<&Local>),
    ) -> Result<Reply, Pause> {
        let call = app.start_local_answer(&call, kind);
        self.follow(key, call, hosts)
    }

    pub fn resume(
        &mut self,
        key: u64,
        next: Next,
        hosts: (&Streams, Option<&Local>),
    ) -> Result<Reply, Pause> {
        let mut call = self.0.remove(&key).expect("the session knows who waits");
        match next {
            Next::Reply(request, reply) => call
                .complete_reply(request, reply)
                .expect("the session answers each request once"),
            Next::Pull => call.pull(),
            Next::Actor(..) | Next::End => unreachable!("only a function resumes here"),
        }
        self.follow(key, call, hosts)
    }

    pub fn end(&mut self, key: u64) {
        self.0.remove(&key);
    }

    /// Answer what the function asks of other modules, until it ends or only a stream can go on.
    fn follow(
        &mut self,
        key: u64,
        mut call: LocalCall,
        (streams, local): (&Streams, Option<&Local>),
    ) -> Result<Reply, Pause> {
        let mut asks = Vec::new();
        loop {
            let requests = call.take_requests();
            if requests.is_empty() {
                break;
            }
            for request in requests {
                let id = request.id;
                if let Some(ask) = Ask::from_request(&request, streams) {
                    asks.push(ask);
                } else {
                    let answer = local.expect("the plan declares each operation")(request);
                    // The function can have ended without this reply.
                    let _ = call.complete_reply(id, answer);
                }
            }
        }
        if let Some(reply) = call.take_reply() {
            return Ok(reply);
        }
        let value = call.take_value().map(|(_, value)| value);
        self.0.insert(key, call);
        Err(Pause { asks, value })
    }
}

/// A stream that a function reads.
struct Reading {
    id: u64,
    source: String,
    fixture: Option<Fixture>,
    library: Option<Library>,
    start: f64,
    next: usize,
    /// The request that waits for an event.
    asked: Option<(u64, Option<ActorOperation>)>,
}

impl Reading {
    fn reply(&mut self, reply: Sample) -> Next {
        match self.asked.take().unwrap() {
            (_, Some(op)) => Next::Actor(op, reply),
            (request, None) => Next::Reply(request, reply),
        }
    }

    fn due(&self) -> Option<f64> {
        self.asked.as_ref()?;
        let (at, _) = self.fixture.as_ref()?.events.get(self.next)?;
        Some(self.start + f64::from(*at))
    }
}

/// The streams of one function, as the session's thread sees them.
#[derive(Default)]
pub(super) struct Loops {
    readings: Vec<Reading>,
    /// Whether the page knows that the function has more than one answer.
    pub shows: bool,
    interrupted: bool,
}

impl Loops {
    pub fn reads(&self, stream: u64) -> bool {
        self.readings.iter().any(|r| r.id == stream)
    }

    pub fn ask(
        &mut self,
        ask: Ask,
        actor: Option<ActorOperation>,
        now: f64,
        faults: Option<&Faults>,
    ) {
        match ask {
            Ask::Open {
                request,
                source,
                args,
            } => {
                let fixture = faults.and_then(|f| f.lock().loops.get(&source).cloned());
                let library = fixture.as_ref().and_then(|f| f.library).map(|ty| Library {
                    args: Some(args),
                    ty,
                    samples: Arc::default(),
                });
                self.readings.push(Reading {
                    library,
                    id: request,
                    source,
                    fixture,
                    start: now,
                    next: 0,
                    asked: Some((request, actor)),
                });
            }
            Ask::Next { stream, request } => {
                let reading = self.readings.iter_mut().find(|r| r.id == stream);
                reading.expect("the function has the stream").asked = Some((request, actor));
            }
            Ask::Close(stream) => self.readings.retain(|r| r.id != stream),
        }
    }

    pub fn due(&self) -> Option<f64> {
        self.readings
            .iter()
            .filter_map(Reading::due)
            .reduce(f64::min)
    }

    /// Give the function the first event that is due at `now`.
    pub fn deliver(&mut self, now: f64, faults: Option<&Faults>) -> Option<Next> {
        for reading in &mut self.readings {
            if let Some(library) = &reading.library {
                if reading.asked.is_some() {
                    let sample = library.samples.lock().unwrap().pop_front();
                    if let Some(reply) = sample {
                        return Some(reading.reply(reply));
                    }
                }
            }
        }
        let due = |r: &Reading| r.due().filter(|at| *at <= now);
        let mut waiting: Vec<_> = (self.readings.iter_mut())
            .filter_map(|r| Some((due(r)?, r)))
            .collect();
        waiting.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (_, reading) = waiting.into_iter().next()?;
        let fixture = reading.fixture.as_ref()?;
        let (_, event) = &fixture.events[reading.next];
        reading.next += 1;
        let failure = |why: &str| CallFailure::new(CallFailureKind::Unavailable, why.to_owned());
        let list = |values| Ok(Value::list(values).to_bytes());
        let reply = match event {
            StreamEvent::Value(json) => {
                match exact_js_value::from_json_text(json, &fixture.shape) {
                    Ok(value) => list(vec![value]),
                    Err(why) => {
                        if let Some(faults) = faults {
                            let source = &reading.source;
                            let why = format!("`answer events {source:?}` gives {json}: {why}");
                            faults.lock().error(why);
                        }
                        Err(failure("Invalid stream value"))
                    }
                }
            }
            StreamEvent::Close => list(Vec::new()),
            StreamEvent::Error => {
                self.interrupted = true;
                Err(failure(INTERRUPTED))
            }
        };
        Some(reading.reply(reply))
    }

    /// Whether the function failed because the test broke one of its streams.
    pub fn arranged(&self, reply: &Reply) -> bool {
        self.interrupted
            && matches!(reply, Reply::Called(Err(e)) if e.message.contains(INTERRUPTED))
    }
}

/// The failure of a function that goes on without end while the clock stands still.
pub(super) fn endless(source: &str, faults: Option<&Faults>) -> Reply {
    let why = "The function goes on without end while the clock stands still. Wait for an event before you yield another value or open the stream again.";
    if let Some(faults) = faults {
        faults.lock().error(format!("{source}: {why}"));
    }
    failed(source, why)
}

type Sample = Result<Vec<u8>, CallFailure>;
type Samples = std::sync::Mutex<std::collections::VecDeque<Sample>>;

struct Library {
    args: Option<Vec<u8>>,
    ty: exact_plan::TypesId,
    samples: Arc<Samples>,
}

/// The loop owns the subscription. Dropping it also retires the library call,
/// even when the enclosing function continues to run.
#[derive(Clone)]
pub(crate) struct Reader {
    ty: exact_plan::TypesId,
    samples: std::sync::Weak<Samples>,
}

impl Reader {
    pub fn live(&self) -> bool {
        self.samples.strong_count() != 0
    }

    pub fn send(&self, action: crate::libraries::StreamAction, plan: &exact_plan::Plan) {
        use crate::libraries::StreamAction;
        use base64::Engine as _;
        let Some(samples) = self.samples.upgrade() else {
            return;
        };
        let value = match action {
            StreamAction::Opened { .. } => return,
            StreamAction::Value { bytes, .. } => Value::from_bytes(&bytes)
                .map(Some)
                .map_err(|e| e.to_string()),
            StreamAction::Table { table, .. } => {
                exact_slab::decode_table(plan, self.ty, table.as_slice(), None)
            }
            StreamAction::RawBytes { bytes, .. } => Ok(Some(Value::str(
                &base64::engine::general_purpose::STANDARD.encode(bytes.as_slice()),
            ))),
            StreamAction::Failed(error) => {
                samples.lock().unwrap().push_back(Err(error));
                return;
            }
            StreamAction::Ended => Ok(None),
        };
        let reply = value
            .map(|v| Value::list(v.into_iter().collect()).to_bytes())
            .map_err(|why| CallFailure::new(CallFailureKind::Unavailable, why));
        samples.lock().unwrap().push_back(reply);
    }
}

impl super::Scripts {
    pub(crate) fn open_streams(
        &mut self,
        mut open: impl FnMut(super::Issued, String, Vec<u8>, Reader),
    ) {
        let shared = self
            .actor
            .streams
            .iter_mut()
            .filter_map(|(calls, loops)| Some((calls.first()?, loops)));
        let functions = self.loops.values_mut().map(|(call, loops)| (&*call, loops));
        for (call, streams) in functions.chain(shared) {
            for reading in &mut streams.readings {
                let Some(library) = &mut reading.library else {
                    continue;
                };
                if let Some(args) = library.args.take() {
                    let reader = Reader {
                        ty: library.ty,
                        samples: Arc::downgrade(&library.samples),
                    };
                    open(call.issued.clone(), reading.source.clone(), args, reader);
                }
            }
        }
    }
}
