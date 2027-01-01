//! Streams that `event_streams` in `app.json` declares (LLP 1016.000 D1, D2, D7, D8, D10, D13). The host
//! owns the socket and the idle timer. Every turn uses the live request's capability.
use super::event_decoder::Decoder;
use super::*;
use exact_core_plan::WorkFailure;
use exact_plan::ActionsId;

#[cfg(any(test, exact_socket_streams))]
mod sockets;

/// A failure's code and message.
type Why = (&'static str, String);

#[derive(Clone, Debug)]
pub enum StreamTurn {
    /// The arguments may have changed since the last event.
    Subscribe,
    Open(ActionsId),
    Event(String, ActionsId),
    #[cfg(exact_engine_development)]
    ActorRead,
    #[cfg(exact_engine_development)]
    RetryActorRead,
    /// A test's value for every resource that reads the call.
    #[cfg(exact_engine_development)]
    Sample(exact_plan::Value),
    /// The latest value of a test's call, for the resources that joined it.
    #[cfg(exact_engine_development)]
    Join,
    /// The connection dropped and another one will open.
    Lost,
    End(Option<Why>, Option<ActionsId>),
}

/// What the host does with a connection. No two connections of an engine share an id.
#[derive(Debug, PartialEq, Eq)]
pub enum StreamCommand {
    /// Open after `wait_ms`, and report `Idle` when `idle_ms` passes without a byte.
    Start {
        id: u64,
        url: String,
        headers: Vec<(String, String)>,
        idle_ms: u32,
        wait_ms: u32,
    },
    /// The last bytes are read. Send the next ones.
    Read(u64),
    Stop(u64),
    /// Send a text message, and report `Sent` when it has left. They leave in this order.
    #[cfg(any(test, exact_socket_streams))]
    Send(u64, String),
}

pub enum StreamInput<'a> {
    /// The status, and the `Content-Type` as it arrived. An open WebSocket has status 101.
    Open(u16, &'a str),
    Bytes(&'a [u8]),
    Closed,
    Idle,
    Failed(&'a str),
    /// One text message of a WebSocket.
    #[cfg(any(test, exact_socket_streams))]
    Message(&'a str),
    /// The connection brought what no other one can repair.
    Refused(&'a str),
    /// Whether the first message still under way has left.
    #[cfg(any(test, exact_socket_streams))]
    Sent(bool),
}

#[derive(Clone, Copy)]
struct Spec {
    on_event: ActionsId,
    on_open: Option<ActionsId>,
    on_end: Option<ActionsId>,
    idle_ms: u32,
    reconnect: bool,
    ndjson: bool,
}

impl Spec {
    fn media(&self) -> &'static str {
        if self.ndjson {
            "application/x-ndjson"
        } else {
            "text/event-stream"
        }
    }
}

struct Connection {
    work: Work<Capability>,
    spec: Spec,
    decoder: Decoder,
    opened: Option<f64>,
    /// Connections in a row that carried no event.
    tries: u32,
    #[cfg(any(test, exact_socket_streams))]
    sends: sockets::Sends,
}

/// A connection that lasts this long starts the count of tries again.
const LONGEST_WAIT_MS: u32 = 30_000;

/// How reading stopped.
enum Stop {
    /// The app withdrew the request.
    Retired,
    /// Another connection can repair it.
    Dropped(Option<Why>),
    Failed(Why),
}

fn failed(message: &str) -> Stop {
    Stop::Failed(("error", message.into()))
}

#[derive(Default)]
pub(crate) struct Live {
    #[cfg(any(not(exact_event_streams), exact_packaged_streams))]
    declared: String,
    last: u64,
    issued: Vec<Connection>,
    open: BTreeMap<u64, Connection>,
    commands: Vec<StreamCommand>,
    /// Messages that no connection takes, each with its reason.
    #[cfg(any(test, exact_socket_streams))]
    refused: Vec<(Capability, &'static str)>,
}

impl Live {
    /// One row for each stream: its resource, `on_event`, `on_open`, `on_end`, `idle_ms`,
    /// `reconnect` and format (SSE, NDJSON or WebSocket), with `-` for an action it does not name.
    fn declared(&self) -> &str {
        #[cfg(all(exact_event_streams, not(exact_packaged_streams)))]
        return env!("EXACT_EVENT_STREAMS");
        #[cfg(any(not(exact_event_streams), exact_packaged_streams))]
        &self.declared
    }

    fn spec(&self, plan: &Plan, resource: &str) -> Option<Spec> {
        let mut row = (self.declared().lines().map(|row| row.split(' ')))
            .find_map(|mut row| (row.next() == Some(resource)).then_some(row))?;
        let mut action = || {
            let name = row.next()?;
            let at = plan.actions.iter().position(|a| plan.str(a.name) == name)?;
            Some(ActionsId(at as u32))
        };
        Some(Spec {
            on_event: action()?,
            on_open: action(),
            on_end: action(),
            idle_ms: row.next()?.parse().ok()?,
            reconnect: row.next() == Some("1"),
            ndjson: row.next() == Some("1"),
        })
    }

    fn start(&mut self, connection: Connection, wait_ms: u32) {
        self.last += 1;
        self.commands.push(StreamCommand::Start {
            id: self.last,
            url: connection.work.url.clone(),
            headers: connection.work.headers.clone(),
            idle_ms: connection.spec.idle_ms,
            wait_ms,
        });
        self.open.insert(self.last, connection);
    }

    fn cancel(&mut self, ticket: Ticket) {
        let owned = |c: &Connection| c.work.capability.ticket() == ticket;
        self.issued.retain(|c| !owned(c));
        if let Some((&id, _)) = self.open.iter().find(|(_, c)| owned(c)) {
            self.stop(id);
        }
    }

    fn stop(&mut self, id: u64) {
        let _ended = self.open.remove(&id);
        #[cfg(any(test, exact_socket_streams))]
        if let Some(mut connection) = _ended {
            self.refuse_sends(&mut connection);
        }
        self.commands.push(StreamCommand::Stop(id));
    }

    /// The host keeps its connections across an open, so ids go on from the last one.
    pub(crate) fn reset(&mut self) {
        // The host may still need stops from a previous turn.
        self.commands
            .retain(|command| matches!(command, StreamCommand::Stop(_)));
        self.issued.clear();
        #[cfg(any(test, exact_socket_streams))]
        self.refused.clear();
        for id in core::mem::take(&mut self.open).into_keys() {
            self.commands.push(StreamCommand::Stop(id));
        }
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Rows as [`Live::declared`] reads them. An Apple product has them from its build, and an
    /// Android host reads them from its package.
    #[cfg(any(not(exact_event_streams), exact_packaged_streams))]
    pub fn declare_event_streams(&mut self, rows: &str) {
        self.calls.live.declared = rows.into();
    }

    /// Keep the last request of `released` from the carrier, which reads one answer, when it
    /// opens a declared stream.
    pub(super) fn divert_stream(&mut self, released: &mut Vec<Work<Capability>>) {
        let live = &mut self.calls.live;
        let Some(mut work) = released.pop() else {
            return;
        };
        #[cfg(any(test, exact_socket_streams))]
        if work.method == "socket" && !live.declared().is_empty() {
            return live.message(work);
        }
        let spec = (work.method == "GET").then(|| live.spec(&self.plan, &work.target));
        let Some(spec) = spec.flatten() else {
            released.push(work);
            return;
        };
        let accept = |name: &str| name.eq_ignore_ascii_case("accept");
        work.headers.retain(|(name, _)| !accept(name));
        if (work.url.get(..2)).is_none_or(|scheme| !scheme.eq_ignore_ascii_case("ws")) {
            work.headers.push(("Accept".into(), spec.media().into()));
        }
        live.issued.push(Connection {
            work,
            spec,
            decoder: Decoder::new(spec.ndjson),
            opened: None,
            tries: 0,
            #[cfg(any(test, exact_socket_streams))]
            sends: Default::default(),
        });
    }

    pub(super) fn cancel_streams(&mut self, tickets: &[Ticket]) {
        for &ticket in tickets {
            self.calls.live.cancel(ticket);
        }
    }

    /// Call after the carrier takes the requests and cancellations of the same turn. A stream
    /// whose arguments changed loses its value here, in a turn.
    pub fn take_stream_commands(&mut self) -> Vec<StreamCommand> {
        #[cfg(any(test, exact_socket_streams))]
        self.answer_refused();
        for connection in core::mem::take(&mut self.calls.live.issued) {
            let cap = &connection.work.capability;
            if self.stream_turn(cap, &StreamTurn::Subscribe) == Verdict::Accepted {
                self.calls.live.start(connection, 0);
            }
        }
        core::mem::take(&mut self.calls.live.commands)
    }

    /// Run what one input of connection `id` causes. Input of a retired connection does nothing.
    /// `now` is any steady clock of the host, in milliseconds. It tells how long one lasted.
    pub fn stream_input(&mut self, id: u64, input: StreamInput<'_>, now: f64) -> Verdict {
        self.sync_auth_fence();
        #[cfg(any(test, exact_socket_streams))]
        if let StreamInput::Sent(sent) = input {
            return self.message_sent(id, sent);
        }
        let Some(mut connection) = self.calls.live.open.remove(&id) else {
            return Verdict::Cancelled;
        };
        let arrival = self.begin_arrival();
        if let (Some(at), Some(session)) = (arrival, self.session.as_mut()) {
            clock_arm::advance_to(session, at.ms());
        }
        let reads = matches!(input, StreamInput::Bytes(_));
        #[cfg(any(test, exact_socket_streams))]
        let reads = reads || matches!(input, StreamInput::Message(_));
        match self.read_stream(id, &mut connection, input, now) {
            Ok(()) => {
                let live = &mut self.calls.live;
                live.open.insert(id, connection);
                if reads {
                    live.commands.push(StreamCommand::Read(id));
                }
            }
            Err(stop) => {
                let live = &mut self.calls.live;
                #[cfg(any(test, exact_socket_streams))]
                live.refuse_sends(&mut connection);
                live.stop(id);
                self.stop_stream(connection, stop, now);
            }
        }
        if let Some(at) = arrival {
            self.fire_around_reply(at);
        }
        Verdict::Accepted
    }

    fn read_stream(
        &mut self,
        _id: u64,
        connection: &mut Connection,
        input: StreamInput<'_>,
        now: f64,
    ) -> Result<(), Stop> {
        let spec = connection.spec;
        match input {
            #[cfg(any(test, exact_socket_streams))]
            StreamInput::Open(101, _) => self.open_socket(_id, connection, now)?,
            StreamInput::Open(status, media) => {
                let media = media.split(';').next().unwrap_or_default().trim();
                if status != 200 || !media.eq_ignore_ascii_case(spec.media()) {
                    let why = ("error", format!("Expected HTTP 200 {}", spec.media()));
                    return Err(if status >= 500 || status == 429 {
                        Stop::Dropped(Some(why))
                    } else {
                        Stop::Failed(why)
                    });
                }
                connection.opened = Some(now);
                if let Some(action) = spec.on_open {
                    self.publish(connection, StreamTurn::Open(action))?;
                }
            }
            StreamInput::Bytes(mut bytes) => {
                while let Some((data, rest)) = connection.decoder.next(bytes).map_err(failed)? {
                    bytes = rest;
                    self.publish(connection, StreamTurn::Event(data, spec.on_event))?;
                    connection.tries = 0;
                }
            }
            StreamInput::Closed => {
                let cut = connection.decoder.unfinished();
                let why = cut.then(|| ("error", "The last line is not complete".into()));
                return Err(Stop::Dropped(why));
            }
            StreamInput::Idle => {
                return Err(Stop::Dropped(Some(("timeout", "Stream idle".into()))));
            }
            StreamInput::Failed(why) => return Err(Stop::Dropped(Some(("error", why.into())))),
            #[cfg(any(test, exact_socket_streams))]
            StreamInput::Message(text) => {
                self.publish(connection, StreamTurn::Event(text.into(), spec.on_event))?;
                connection.tries = 0;
            }
            StreamInput::Refused(why) => return Err(failed(why)),
            #[cfg(any(test, exact_socket_streams))]
            StreamInput::Sent(_) => {}
        }
        Ok(())
    }

    /// A callback can retire its own stream, so each turn checks the request again.
    fn publish(&mut self, connection: &Connection, turn: StreamTurn) -> Result<(), Stop> {
        match self.stream_turn(&connection.work.capability, &turn) {
            Verdict::Accepted => Ok(()),
            Verdict::ReplyRefused => Err(failed("Invalid stream event")),
            Verdict::CommitRefused | Verdict::Delayed => Err(failed("Stream turn refused")),
            _ => Err(Stop::Retired),
        }
    }

    fn stop_stream(&mut self, mut connection: Connection, mut stop: Stop, now: f64) {
        if connection.spec.reconnect && matches!(stop, Stop::Dropped(_)) {
            match self.publish(&connection, StreamTurn::Lost) {
                Ok(()) => {
                    let lasted = connection.opened.take().map_or(0., |at| now - at);
                    if lasted >= f64::from(LONGEST_WAIT_MS) {
                        connection.tries = 0;
                    }
                    let wait = 1000 << connection.tries.min(5);
                    connection.tries += 1;
                    connection.decoder = Decoder::new(connection.spec.ndjson);
                    return self.calls.live.start(connection, wait.min(LONGEST_WAIT_MS));
                }
                Err(refused) => stop = refused,
            }
        }
        let why = match stop {
            Stop::Retired => return,
            Stop::Dropped(why) => why,
            Stop::Failed(why) => Some(why),
        };
        let end = StreamTurn::End(why, connection.spec.on_end);
        self.stream_turn(&connection.work.capability, &end);
    }

    /// `ReplyRefused` leaves no turn. A refused callback leaves one, and a stream whose end
    /// callback refuses has still ended, as failed.
    pub fn stream_turn(&mut self, cap: &Capability, event: &StreamTurn) -> Verdict {
        if let Err(verdict) = self.check_reply_admitted(cap) {
            return verdict;
        }
        let session = self.session.as_mut().expect("admitted stream");
        let (action, result) = match event {
            #[cfg(exact_engine_development)]
            StreamTurn::ActorRead => return self.open_actor_read(cap),
            #[cfg(exact_engine_development)]
            StreamTurn::RetryActorRead => {
                return if self.retry_actor_read(cap) {
                    Verdict::Accepted
                } else {
                    Verdict::AppRefused
                }
            }
            StreamTurn::Subscribe => match session.clear_stream(cap.record) {
                Ok(None) => return Verdict::Accepted,
                turn => (
                    None,
                    turn.map(|changed| (changed.unwrap_or_default(), None)),
                ),
            },
            StreamTurn::Open(action) => {
                let turn = session.stream_event(cap.record, None, *action);
                (Some(*action), turn.map(|changed| (changed, None)))
            }
            #[cfg(exact_engine_development)]
            StreamTurn::Sample(value) => (None, self.sample_readers(cap, value)),
            #[cfg(exact_engine_development)]
            StreamTurn::Join => match self.sample_joined(cap) {
                Some(sampled) => (None, sampled),
                None => return Verdict::Dropped,
            },
            StreamTurn::Event(json, action) => {
                let Some(value) = session.decode_http(cap.record, json.as_bytes()) else {
                    return Verdict::ReplyRefused;
                };
                let turn = session.stream_event(cap.record, Some(value), *action);
                (Some(*action), turn.map(|changed| (changed, None)))
            }
            StreamTurn::Lost => {
                let turn = session.lose_stream(cap.record);
                (None, turn.map(|changed| (changed, None)))
            }
            StreamTurn::End(why, action) => {
                let failure = why
                    .as_ref()
                    .map(|(code, why)| WorkFailure::new(code, why, ""));
                #[cfg(exact_engine_development)]
                let ended = self.end_readers(cap, failure, *action);
                #[cfg(not(exact_engine_development))]
                let ended = session.end_stream(cap.record, failure, *action);
                (*action, ended)
            }
        };
        let (changed, refused) = result.unwrap_or_else(|error| (Vec::new(), Some(error)));
        let mut writes = Vec::new();
        self.append_writes(&changed, &mut writes);
        let windows = self.project_changes(&changed, false);
        self.apply_changes(windows);
        let verdict = refused.map_or(Verdict::Accepted, |error| {
            let (reason, verdict) = refusal::Reason::delivery(action, error);
            self.log.refused.push((self.recorded(), reason));
            verdict
        });
        self.record(Cause::Deliver(cap.ticket()), verdict, writes)
    }
}

#[cfg(test)]
#[path = "events_tests.rs"]
mod tests;
