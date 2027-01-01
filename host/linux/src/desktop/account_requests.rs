//! The declared requests of an account's window, apart from pictures and streams
//! (LLP 1231.000 D24).
use super::*;
use exact_auth_door::DoorWork;
use exact_core_engine::{Capability, CoreEngine, HttpOwner};
use std::collections::VecDeque;

/// How many reads are on the wire at once. Writes go one at a time, in the order of the app.
const READS: usize = 4;

/// The write whose turn it is. The turn lasts from its first attempt to leave until the app has
/// its answer, through a 401, the renewal and the retry.
struct Turn {
    write: Capability,
    out: bool,
}

/// What one login has on the wire, and what waits for its turn with its token still sealed.
/// Work that waits when the person signs out is never sent.
#[derive(Default)]
pub(super) struct Lanes {
    generation: u64,
    reads: usize,
    turn: Option<Turn>,
    waiting: VecDeque<DoorWork>,
    /// The writes that have left, also those of an earlier login.
    writes: Vec<std::thread::JoinHandle<()>>,
    /// Hears when a closing window begins to wait for `writes`.
    #[cfg(test)]
    pub(super) finishes: Option<Sender<()>>,
}

impl Lanes {
    /// Begin again for a new login. What waited for the last one is never sent.
    pub(super) fn follow(&mut self, generation: u64) {
        if self.generation != generation {
            *self = Self {
                generation,
                writes: std::mem::take(&mut self.writes),
                ..Self::default()
            };
        }
    }

    /// Let each write that has left end before the app does.
    pub(super) fn finish(self) {
        #[cfg(test)]
        self.finishes.iter().for_each(|test| test.send(()).unwrap());
        for write in self.writes {
            let _ = write.join();
        }
    }

    pub(super) fn push(&mut self, work: DoorWork) {
        // The login can have changed since the door handed this out.
        if work.capability().generation() == self.generation {
            self.waiting.push_back(work);
        }
    }

    /// Whether `write` may leave: it has the turn, or the app has the answer to the one that had.
    fn may_write(&self, engine: &CoreEngine, write: &Capability) -> bool {
        self.turn.as_ref().is_none_or(|turn| {
            let same = turn.write.ticket() == write.ticket();
            !turn.out && (same || engine.http_owner(&turn.write).is_none())
        })
    }

    /// The reads and the writes of this login that are on the wire.
    #[cfg(test)]
    pub(super) fn out(&self) -> (usize, usize) {
        (self.reads, self.turn.iter().filter(|turn| turn.out).count())
    }

    #[cfg(test)]
    pub(super) fn waiting(&self) -> usize {
        self.waiting.len()
    }

    pub(super) fn landed(&mut self, capability: &DoorCapability, wrote: bool) {
        if capability.generation() != self.generation {
            return;
        }
        if wrote {
            self.turn.iter_mut().for_each(|turn| turn.out = false);
        } else {
            self.reads -= 1;
        }
    }
}

/// A request on its way to its thread.
struct Outbound {
    request: ureq::http::request::Builder,
    body: Vec<u8>,
    limit: Option<u32>,
}

impl Outbound {
    fn send(self, agent: &ureq::Agent) -> Result<Reply, ureq::Error> {
        let Self {
            request,
            body,
            limit,
        } = self;
        let reads = request.method_ref() == Some(&ureq::http::Method::GET);
        let sent = match reads {
            true => request
                .body(())
                .map(|request| agent.run(reads::allowed(agent, request, limit))),
            false => request
                .body(body)
                .map(|request| agent.run(reads::allowed(agent, request, limit))),
        };
        match sent {
            Ok(reply) => reply.and_then(reads::response),
            Err(_) => Ok(reads::unsent("the request cannot be sent")),
        }
    }
}

/// Why `work` may not leave. A parameter can have made another address than the declared one.
fn refusal(work: &DoorWork, issuer: &str) -> Option<&'static str> {
    if work.url().len() > 8192 || !api::read_url(work.url()) {
        return Some("a request needs its declared address");
    }
    if work.body().len() > 1024 * 1024 || work.method() == "GET" && !work.body().is_empty() {
        return Some("a request sends at most 1 MiB, and a GET sends no body");
    }
    may_sign(work, issuer)
}

/// Why the token may not go to the address of `work`.
pub(super) fn may_sign(work: &DoorWork, issuer: &str) -> Option<&'static str> {
    (work.sealed() && !api::account::at_issuer(issuer, work.url()))
        .then_some("auth.secret goes only to the declared issuer")
}

impl<B: LeasedBackend + 'static> Session<'_, B> {
    /// Hand over what has room. True means the door has more to hand out.
    pub(super) fn send_waiting(&mut self) -> bool {
        let mut again = false;
        let mut kept = VecDeque::new();
        while let Some(work) = self.lanes.waiting.pop_front() {
            let engine = self.door.engine_ref().map(|engine| engine.engine());
            let (Some(engine), Some(capability)) = (engine, work.engine_capability()) else {
                continue;
            };
            // The app has cancelled it, or its page has ended.
            let Some(owner) = engine.http_owner(capability) else {
                continue;
            };
            let wrote = matches!(owner, HttpOwner::Mutation(_));
            let room = match wrote {
                true => self.lanes.may_write(engine, capability),
                false => self.lanes.reads < READS,
            };
            if !room {
                kept.push_back(work);
                continue;
            }
            let limit = engine.request_limit(capability);
            let write = wrote.then(|| capability.clone());
            if let Some(why) = refusal(&work, &self.issuer) {
                // A busy store keeps the refusal from the app for now.
                if let Some(write) = write {
                    self.lanes.turn = Some(Turn { write, out: false });
                }
                self.door.deliver(work.capability(), reads::refused(why));
                again = true;
                continue;
            }
            let sent = self.door.dispatch(&work, |out| {
                let mut request = ureq::http::Request::builder()
                    .method(out.method)
                    .uri(out.url);
                for (name, value) in out.headers {
                    request = request.header(name, value);
                }
                Outbound {
                    request,
                    body: out.body.to_vec(),
                    limit,
                }
            });
            // The door hands out again what the store or a renewal holds up.
            use exact_engine_api::Verdict::{Delayed, Queued};
            if let (Some(write), Ok(_) | Err(Delayed | Queued)) = (write, &sent) {
                let out = sent.is_ok();
                self.lanes.turn = Some(Turn { write, out });
            }
            match sent {
                Err(Delayed) => {}
                Err(_) => again = true,
                Ok(outbound) => {
                    self.lanes.reads += usize::from(!wrote);
                    // A write makes one attempt on a connection of its own.
                    let agent = match wrote {
                        true => reads::agent(),
                        false => self.agent.clone(),
                    };
                    let task = self.task(move || {
                        let reply = outbound.send(&agent).unwrap_or_else(reads::failure);
                        Answer::Reply(work.capability().clone(), wrote, reply)
                    });
                    self.lanes.writes.retain(|write| !write.is_finished());
                    self.lanes.writes.extend(wrote.then_some(task));
                }
            }
        }
        self.lanes.waiting = kept;
        again
    }
}
