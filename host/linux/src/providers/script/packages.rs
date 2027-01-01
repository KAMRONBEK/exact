//! What app.ts asks of the linked packages, and how it hears of their answers.
use super::super::{arrays::Typed, stream::NO_VALUE, Gate, Line};
use super::refused;
use crate::{
    answer::{Mail, Mailbox},
    Answer,
};
use exact_engine_api::CallFailure;
use exact_js_ibex::carrier::{
    arrays::{framed, split},
    LocalRequest, CLOSE, NEXT,
};
use exact_module_schema::local::provider_interface;
use exact_plan::Value;
use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
};

/// The keys of the engine count up from zero. A package's answer to app.ts has one with this bit.
pub(super) const FROM_SCRIPT: u64 = 1 << 63;
/// The client of `dataActor` has keys of its own beside those of the other sources.
#[cfg(all(feature = "data-actor", feature = "services"))]
pub(crate) const FROM_ACTOR: u64 = 3 << 62;

/// The requests of one interpreter. `call` is whatever its owner names a call by.
pub(crate) struct Packages {
    gate: Arc<Gate>,
    replies: Arc<Mailbox>,
    keys: u64,
    requests: u64,
    /// What each package call answers.
    waiting: BTreeMap<u64, Waiting>,
    /// The streams that functions read.
    streams: BTreeMap<u64, Subscription>,
    /// The streams whose reader has asked for a value since the last turn.
    asked: Vec<u64>,
}

/// The reply to a request of a call.
pub(crate) struct Replied {
    pub call: u64,
    pub request: u64,
    pub result: Result<Vec<u8>, CallFailure>,
}

struct Waiting {
    call: u64,
    request: u64,
    /// The operation, if its arguments and its reply have arrays beside them.
    typed: Option<Typed>,
}

/// A stream that a function reads. It takes one value for each request, so the others wait in
/// the line as `module.contract` says.
struct Subscription {
    call: u64,
    /// The request that opened the stream, which names it for the script.
    opened: u64,
    /// The request that waits for a value.
    request: Option<u64>,
    line: Option<Arc<Line>>,
    ended: Option<Result<(), CallFailure>>,
    typed: Option<Typed>,
}

impl Subscription {
    /// The reply to the request that waits, and whether it is the last.
    fn next(&self) -> Option<(Result<Vec<u8>, CallFailure>, bool)> {
        if let Some(value) = self.line.as_ref().and_then(|line| line.pop()) {
            let value = value.and_then(|value| match &self.typed {
                Some(typed) => typed.sent(&value),
                None => Ok(Value::list(vec![value]).to_bytes()),
            });
            let last = value.is_err();
            return Some((value.map_err(refused), last));
        }
        let end = self.ended.clone()?;
        Some((end.map(|()| Value::list(Vec::new()).to_bytes()), true))
    }
}

impl Packages {
    /// `keys` sets the high bits of the keys here. `wake` says that [`Packages::replied`] has
    /// something to give.
    pub fn new(gate: Arc<Gate>, keys: u64, wake: Box<dyn Fn() + Send>) -> Self {
        let replies = Arc::<Mailbox>::default();
        replies.wake_with(wake);
        Self {
            gate,
            replies,
            keys,
            requests: 0,
            waiting: BTreeMap::new(),
            streams: BTreeMap::new(),
            asked: Vec::new(),
        }
    }

    pub fn replied(&mut self) -> Vec<Replied> {
        let mut replies = Vec::new();
        for mail in self.replies.take(true) {
            let (package, result) = match mail {
                Mail::Called(package, result) => (package, result),
                Mail::Sent(package, line) => {
                    if let Some(stream) = self.streams.get_mut(&package) {
                        stream.line = Some(line);
                        replies.extend(self.next(package));
                    }
                    continue;
                }
                _ => continue,
            };
            if let Some(stream) = self.streams.get_mut(&package) {
                stream.ended = Some(match result {
                    // The last value was in the line too.
                    Ok(_) => Ok(()),
                    Err(e) if e.message == NO_VALUE => Ok(()),
                    Err(e) => Err(e),
                });
                replies.extend(self.next(package));
                continue;
            }
            let Some(waiting) = self.waiting.remove(&package) else {
                continue;
            };
            let result = match waiting.typed {
                Some(typed) => result.and_then(|value| typed.reply(&value).map_err(refused)),
                None => result,
            };
            replies.push(Replied {
                call: waiting.call,
                request: waiting.request,
                result,
            });
        }
        for package in std::mem::take(&mut self.asked) {
            replies.extend(self.next(package));
        }
        replies
    }

    /// What the reader of a stream has asked for, if that is there.
    fn next(&mut self, package: u64) -> Option<Replied> {
        let stream = self.streams.get_mut(&package)?;
        let (result, last) = stream.request.and_then(|_| stream.next())?;
        let (call, request) = (stream.call, stream.request.take()?);
        if last {
            self.close(package);
        }
        Some(Replied {
            call,
            request,
            result,
        })
    }

    fn close(&mut self, package: u64) {
        if self.streams.remove(&package).is_some() {
            self.gate.cancel(package);
        }
    }

    /// `call` waits for nothing more.
    pub fn forget(&mut self, call: u64) {
        self.waiting.retain(|_, waiting| waiting.call != call);
        let open = self.streams.iter();
        let open = open.filter(|(_, stream)| stream.call == call);
        let open: Vec<_> = open.map(|(&package, _)| package).collect();
        open.into_iter().for_each(|package| self.close(package));
    }

    /// Whether `package` has yet to answer.
    #[cfg(all(feature = "data-actor", feature = "services"))]
    pub fn awaits(&self, package: u64) -> bool {
        self.waiting.contains_key(&package) || self.streams.contains_key(&package)
    }

    /// The reader of a stream of `call` asks for a value, or closes the stream.
    fn read(&mut self, call: u64, request: &LocalRequest) {
        let opened = split(&request.args).ok();
        let opened = opened.and_then(|(_, args)| Value::from_bytes(args).ok());
        let mut streams = self.streams.iter_mut();
        let found = streams.find(|(_, stream)| {
            let number = Value::Number(stream.opened as f64);
            stream.call == call && opened.as_ref() == Some(&number)
        });
        let Some((&package, stream)) = found else {
            return;
        };
        if request.operation == CLOSE {
            return self.close(package);
        }
        stream.request = Some(request.id);
        self.asked.push(package);
        self.replies.wake();
    }

    /// Send the requests of `call`, whose window has the mailbox `window`. `admit` gets the key of
    /// each. It says whether the call still waits, and if so gives the package the request before
    /// it returns. That way a cancellation on another thread finds the key, or comes first and
    /// stops the request. An `activated` call passes its press to what it asked before it first
    /// waited.
    pub fn ask(
        &mut self,
        call: u64,
        requests: Vec<LocalRequest>,
        activated: bool,
        window: &Weak<Mailbox>,
        admit: impl Fn(u64, &mut dyn FnMut()) -> bool,
    ) {
        #[cfg(not(feature = "reminder-clicks"))]
        let _ = window;
        #[cfg(feature = "reminders")]
        let mut reminders = Vec::new();
        for request in requests {
            if matches!(&*request.operation, NEXT | CLOSE) {
                self.read(call, &request);
                continue;
            }
            self.requests += 1;
            let package = self.keys | self.requests;
            let mut reply = Answer::to(package, self.replies.clone());
            reply.activated = activated && request.before_wait;
            let interface = provider_interface(&request.package);
            let export = self.gate.exports.values().find(|export| {
                export.package == interface && export.operation == request.operation
            });
            let typed = export
                .filter(|_| framed(&request.args))
                .and_then(|export| export.declared.clone())
                .map(|schema| Typed {
                    schema,
                    operation: request.operation,
                });
            let args = match &typed {
                Some(typed) => typed
                    .arguments(&request.args)
                    .map(|args| (Vec::new(), args)),
                None => split(&request.args).and_then(|(given, args)| {
                    let args = Value::from_bytes(args).map_err(|e| e.to_string())?;
                    Ok((given.into_iter().map(<[u8]>::to_vec).collect(), args))
                }),
            };
            if export.is_some_and(|export| export.stream.is_some()) {
                let stream = Subscription {
                    call,
                    opened: request.id,
                    request: Some(request.id),
                    line: None,
                    ended: None,
                    typed,
                };
                self.streams.insert(package, stream);
            } else {
                let waiting = Waiting {
                    call,
                    request: request.id,
                    typed,
                };
                self.waiting.insert(package, waiting);
            }
            let (given, args) = match args {
                Ok((given, Value::List(args))) => (given, args),
                Ok(_) => {
                    reply.give(Err("Expected a module argument list".into()));
                    continue;
                }
                Err(e) => {
                    reply.give(Err(e));
                    continue;
                }
            };
            let mut admitted = None;
            let mut reply = Some(reply);
            let mut args = Some((args, given));
            let waits = admit(package, &mut || {
                if let Some((reply, (args, given))) = reply.take().zip(args.take()) {
                    admitted = self.gate.admit(export, &args, given, reply);
                }
            });
            if !waits {
                reply.into_iter().for_each(Answer::discard);
                break;
            }
            #[cfg_attr(not(feature = "reminder-clicks"), allow(unused_mut))]
            if let Some((package, mut job)) = admitted {
                #[cfg(feature = "reminders")]
                if package == super::super::NOTIFICATIONS {
                    // Answers go to the script. A later click goes to the window that called it.
                    #[cfg(feature = "reminder-clicks")]
                    {
                        job.context.opener = Some(super::super::Opener(window.clone()));
                    }
                    super::super::reminders::queue(&mut reminders, job);
                    continue;
                }
                self.gate.dispatch(package, job);
            }
        }
        #[cfg(feature = "reminders")]
        for job in reminders {
            self.gate.dispatch(super::super::NOTIFICATIONS, job);
        }
    }
}
