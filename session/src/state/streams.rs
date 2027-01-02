//! A fixture belongs to the test. Its cursor belongs to one live request.
use super::*;
use crate::test_faults::{local_stream, Table};
use contract_syntax::StreamEvent;
use exact_core_engine::StreamTurn;
use exact_engine_api::{Deadline, TestClock};
use exact_js_value::Shape;
use std::sync::Arc;

const MAX_STARTS: u32 = 1000;

#[derive(Clone)]
enum Provider {
    Http(contract::ResolvedStream),
    Module(Shape),
    App(Shape),
}

#[derive(Clone)]
pub(crate) struct Fixture {
    resource: String,
    provider: Provider,
    hinge: bool,
    events: Arc<[(u32, StreamEvent)]>,
    /// Whether the test gave these events, and whether a subscription has played them.
    given: bool,
    played: bool,
}

pub(crate) fn local_streams(
    plan: &exact_plan::Plan,
) -> impl Iterator<Item = &exact_plan::ResourcesRow> {
    plan.resources
        .iter()
        .filter(|row| local_stream(plan, plan.str(row.source)).is_some())
}

/// A compiled call opens its stream in its first reply. Only intercept calls
/// for the resources whose events this test supplies.
pub(crate) fn app_stream<'a>(
    plan: &'a exact_plan::Plan,
    name: &str,
) -> Option<(usize, &'a exact_plan::ResourcesRow)> {
    let (index, row) = plan
        .resources
        .iter()
        .enumerate()
        .find(|(_, row)| plan.str(row.name) == name)?;
    plan.app_sources()
        .any(|s| s.name == row.source)
        .then_some((index, row))
}

pub(crate) fn missing_stream(name: &str) -> String {
    format!("No stream resource named {name:?}. Use a resource declared in event_streams or backed by a compiled or local module stream, or the name of the stream that app.ts reads. In C, C++, Zig, Blood and Laser S the exported function itself must open the stream.")
}

impl Table {
    pub fn prepare_streams(
        &mut self,
        plan: &exact_plan::Plan,
        map: &contract::SourceMap,
    ) -> Result<(), String> {
        // A reload keeps the events of the test.
        if std::mem::replace(&mut self.streams_prepared, true) {
            return Ok(());
        }
        let mut add = |name: &str, provider, hinge| {
            let fixture = Fixture {
                resource: name.to_owned(),
                provider,
                hinge,
                events: Arc::default(),
                given: false,
                played: false,
            };
            self.streams.insert(name.to_owned(), fixture);
        };
        for (name, spec) in map.event_streams()? {
            add(name, Provider::Http(spec.resolve(plan, name)?), false);
        }
        let streams = if self.event_resources.is_empty() && !map.imports_module_stream() {
            Default::default()
        } else {
            map.compiled_streams(&exact_library_build::host_target())?
        };
        for name in &self.event_resources {
            if let Some((_, row)) =
                app_stream(plan, name).filter(|(_, row)| streams.contains(plan.str(row.source)))
            {
                add(name, Provider::App(Shape::from_plan(plan, row.ty)?), false);
            }
        }
        for row in local_streams(plan) {
            let shape = Shape::from_plan(plan, row.ty)?;
            add(
                plan.str(row.name),
                Provider::Module(shape),
                contract::is_hinge(plan, plan.str(row.source)),
            );
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            self.loops = crate::scripts::loops::fixtures(plan, &streams)?;
        }
        self.set_hinge(None);
        Ok(())
    }

    /// Fold changes replace the initial sample too, so a new reader sees the current angle.
    /// An explicit event schedule owns its stream for the whole test.
    pub fn set_hinge(&mut self, degrees: Option<f64>) -> bool {
        let mut changed = false;
        for fixture in self.streams.values_mut().filter(|f| f.hinge && !f.given) {
            let status = match degrees {
                None => "none",
                Some(0.) => "closed",
                Some(180.) => "fullyOpen",
                Some(_) => "partiallyOpen",
            };
            let value = serde_json::json!({"angle": degrees, "status": status});
            let events = [(0, StreamEvent::Value(value.to_string()))];
            if fixture.events.as_ref() != events {
                fixture.events = Arc::from(events);
                changed = true;
            }
        }
        changed
    }

    pub fn arm_stream(&mut self, name: &str, events: &[(u32, StreamEvent)]) {
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let looped = {
            let source = self.plan_name(name);
            self.loops.get_mut(&source).map(|fixture| {
                fixture.events = Arc::from(events);
                fixture.library = None;
            })
        };
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let looped = None;
        match self.streams.get_mut(name) {
            Some(fixture) => {
                fixture.events = Arc::from(events);
                (fixture.given, fixture.played) = (true, false);
            }
            None if looped.is_some() => {}
            None => self.error(missing_stream(name)),
        }
    }

    /// The events for a call that `readers` share. They follow from any one of the readers.
    fn shared_stream(&mut self, source: &str, readers: &[String]) -> Option<Fixture> {
        let given: Vec<_> = (readers.iter())
            .filter(|name| self.streams.get(*name).is_some_and(|f| f.given))
            .collect();
        let first = given.first().copied().or(readers.first())?;
        let fixture = self.streams.get(first)?.clone();
        if !fixture.given && matches!(fixture.provider, Provider::App(_)) {
            return None;
        }
        for name in given {
            let other = self.streams.get_mut(name).expect("a given fixture");
            other.played = true;
            if other.events != fixture.events {
                self.two_answers(source, first, name);
            }
        }
        Some(fixture)
    }

    fn two_answers(&mut self, source: &str, first: &str, second: &str) {
        self.error(format!(
            "{first:?} and {second:?} read one call of `{source}`, because they ask it the same question, so they get the same events. The test gives them different ones. Keep one `answer events` of the two, or give {second:?} other arguments."
        ));
    }
}

pub(super) struct Subscription {
    fixture: Fixture,
    /// The resources that share the call.
    readers: Vec<String>,
    start: f64,
    open: Option<exact_plan::ActionsId>,
    next: usize,
    /// The connection dropped, and the next one opens at `start`.
    lost: bool,
    /// Connections in a row that carried no event.
    tries: u32,
}

/// The wait before the next connection, as in `web/src/event_stream.js`. A connection that
/// lasted this long starts the count again.
const LONGEST_WAIT_MS: f64 = 30_000.;

fn wait_ms(tries: u32) -> f64 {
    (1000. * f64::from(tries).exp2()).min(LONGEST_WAIT_MS)
}

impl Subscription {
    fn take(&mut self, end: Option<exact_plan::ActionsId>) -> Result<StreamTurn, String> {
        if let Some(action) = self.open.take() {
            return Ok(StreamTurn::Open(action));
        }
        let (_, event) = &self.fixture.events[self.next];
        self.next += 1;
        Ok(match event {
            StreamEvent::Value(json) => match &self.fixture.provider {
                Provider::Http(spec) => StreamTurn::Event(json.clone(), spec.on_event),
                Provider::Module(shape) | Provider::App(shape) => {
                    StreamTurn::Sample(exact_js_value::from_json_text(json, shape)?)
                }
            },
            StreamEvent::Close => StreamTurn::End(None, end),
            StreamEvent::Error => {
                StreamTurn::End(Some(("error", "Stream interrupted".into())), end)
            }
        })
    }

    /// Name the format of an HTTP stream, as each host does.
    pub(super) fn ask(&self, headers: &mut Vec<(String, String)>) {
        if let Provider::Http(spec) = &self.fixture.provider {
            headers.retain(|(name, _)| !name.eq_ignore_ascii_case("accept"));
            headers.push(("Accept".into(), spec.media().into()));
        }
    }

    fn reconnects(&self) -> bool {
        matches!(&self.fixture.provider, Provider::Http(spec) if spec.reconnect)
    }

    fn lose(&mut self, now: f64) {
        if now - self.start >= LONGEST_WAIT_MS {
            self.tries = 0;
        }
        self.start = now + wait_ms(self.tries);
        self.tries += 1;
        self.lost = true;
    }

    /// Open the next connection, which plays the schedule that the test has now.
    fn reopen(&mut self, fixture: &Fixture, now: f64) {
        self.start = now;
        self.fixture = fixture.clone();
        self.lost = false;
        self.next = 0;
        if let Provider::Http(spec) = &self.fixture.provider {
            self.open = spec.on_open;
        }
    }

    fn deadline(&self) -> Option<f64> {
        if self.lost || self.open.is_some() {
            return Some(self.start);
        }
        Some(self.start + f64::from(self.fixture.events.get(self.next)?.0))
    }
}

impl<E: Carries + crate::Resolved + crate::Provenance> State<E> {
    pub(super) fn test_matches(
        &self,
        path: &str,
        comparison: &api::TestComparison,
    ) -> Result<(), String> {
        let api::TestComparison::Sent(expected) = comparison else {
            return self.engine.test_matches(path, comparison);
        };
        let plan = self.engine.read_engine().plan();
        let mut parts = path.splitn(2, '.');
        let name = parts.next().unwrap_or_default();
        let source = crate::test_faults::source_named(plan, name);
        let Some(row) = local_stream(plan, source) else {
            return self.engine.test_matches(path, comparison);
        };
        let held = (self.books.held.iter())
            .filter(|(_, (_, w))| w.method == CALL && w.url == source)
            .map(|(ticket, (_, w))| (*ticket, &w.body));
        let read = (self.reads.iter())
            .filter(|(_, read, _)| read == source)
            .map(|(ticket, _, args)| (*ticket, args));
        let calls = held.chain(read);
        if let Some(argument) = parts.next() {
            // Tickets increase with each call, even if an earlier subscription outlives it.
            let (_, args) = calls
                .max_by_key(|(ticket, _)| *ticket)
                .ok_or_else(|| format!("no subscription to {name}"))?;
            return crate::test_value::stream_argument(plan, row, argument, args, expected);
        }
        let api::TestValue::Number(expected) = expected else {
            return Err(format!("use a number in `expect sent {name} times == N`"));
        };
        let count = calls.count();
        if count as f64 == *expected {
            Ok(())
        } else {
            Err(format!(
                "expected {expected} subscriptions to {name}, got {count}"
            ))
        }
    }

    /// Whether `ticket` belongs to a stream of the test. Two streams can close and open each
    /// other without end, so past a limit of starts at one time a stream neither opens nor has
    /// events.
    pub(super) fn subscribe(&mut self, ticket: Ticket, table: &mut Table) -> bool {
        let readers = self.stream_readers(ticket);
        let work = &self.books.held[&ticket].1;
        let Some(mut fixture) = table.shared_stream(&work.url, &readers) else {
            return false;
        };
        let (mut open, event) = match &fixture.provider {
            Provider::Http(spec) if work.method == "GET" => {
                (spec.on_open, Some(StreamTurn::Subscribe))
            }
            Provider::App(_) if work.method == CALL => (None, Some(StreamTurn::ActorRead)),
            Provider::Module(_) if work.method == CALL => (None, None),
            _ => return false,
        };
        let start = self.engine.read_engine().now_ms();
        if self.starts_without_end(&readers[0], table) {
            fixture.events = Arc::default();
            open = None;
        }
        self.streams.insert(
            ticket,
            Subscription {
                fixture,
                readers,
                start,
                open,
                next: 0,
                lost: false,
                tries: 0,
            },
        );
        if let Some(event) = event {
            let (cap, _) = &self.books.held[&ticket];
            self.engine.test_stream(cap, &event);
            self.absorb(Some((ticket, Entry::Stream(ticket, event))));
        }
        true
    }

    fn starts_without_end(&mut self, reader: &str, table: &mut Table) -> bool {
        let now = self.engine.read_engine().now_ms();
        if self.stream_starts.0 != now {
            self.stream_starts = (now, 0);
        }
        self.stream_starts.1 += 1;
        let endless = self.stream_starts.1 > MAX_STARTS;
        if endless {
            table.error(format!(
                "Streams started more than {MAX_STARTS} times without the clock moving, the last one for {reader:?}. A stream opens itself again, or two streams open each other."
            ));
        }
        endless
    }

    /// The resources that read the call `ticket`.
    fn stream_readers(&self, ticket: Ticket) -> Vec<String> {
        let shared = self.engine.read_engine().stream_readers(ticket);
        if shared.is_empty() {
            return vec![self.books.held[&ticket].1.target.clone()];
        }
        shared.into_iter().map(str::to_owned).collect()
    }

    /// A resource that joins a call can bring its events. They answer a call that had none, and
    /// are refused beside others.
    pub(super) fn check_joined(&mut self, table: &mut Table) {
        let now = self.engine.read_engine().now_ms();
        let tickets: Vec<_> = self.streams.keys().copied().collect();
        for ticket in tickets {
            let readers = self.stream_readers(ticket);
            let stream = self.streams.get_mut(&ticket).expect("a listed stream");
            for name in readers.iter().filter(|name| !stream.readers.contains(name)) {
                let Some(brought) = (table.streams.get_mut(name)).filter(|f| f.given && !f.played)
                else {
                    continue;
                };
                brought.played = true;
                if !stream.fixture.given {
                    (stream.fixture, stream.start, stream.next) = (brought.clone(), now, 0);
                } else if brought.events != stream.fixture.events {
                    let source = &self.books.held[&ticket].1.url;
                    table.two_answers(source, &stream.fixture.resource, name);
                }
            }
            if stream.fixture.hinge && !stream.fixture.given && !stream.fixture.events.is_empty() {
                let events = &table.streams[&stream.fixture.resource].events;
                if !Arc::ptr_eq(events, &stream.fixture.events) {
                    stream.fixture.events = events.clone();
                    stream.next = 0;
                    stream.start = now;
                }
            }
            stream.readers = readers;
        }
    }

    /// A resource that joined a call takes its latest value now.
    fn next_stream(&self) -> Option<(Ticket, f64)> {
        let engine = self.engine.read_engine();
        let joined = engine.joined_stream().map(|t| (t, engine.now_ms()));
        self.streams
            .iter()
            .filter_map(|(&ticket, stream)| Some((ticket, stream.deadline()?)))
            .chain(joined.filter(|(ticket, _)| self.streams.contains_key(ticket)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// When a stream, a reminder, an awaited motion or a timer of `app.ts` is next due.
    fn next_event(&self) -> Option<f64> {
        let stream = self.next_stream().map(|(_, at)| at);
        let motion = self.engine.read_engine().next_motion_end();
        let events = stream.into_iter().chain(self.next_reminder()).chain(motion);
        events.chain(self.script_timer).reduce(f64::min)
    }

    pub(super) fn test_deadline(&self) -> Option<Deadline> {
        let engine = self.engine.read_engine();
        let timer = engine.deadline();
        match self.next_event() {
            Some(at_ms) if timer.is_none_or(|t| t.at_ms > at_ms) => Some(Deadline {
                at_ms,
                now_ms: engine.now_ms(),
                tolerance_ms: 0.,
            }),
            _ => timer,
        }
    }

    /// Stop at an intervening event. A timer at the same instant may retire it.
    pub(super) fn advance_test(&mut self, step: TestClock) -> Result<Option<TestClock>, String> {
        let now = self.engine.read_engine().now_ms();
        let (until_ms, fired) = match step {
            TestClock::Advance(ms) => (now + ms, 0),
            // Each slice already follows the wall clock, so an event lands at its end.
            TestClock::RealSlice(_) => return self.engine.test_clock(step),
            TestClock::Resume { until_ms, fired } => (until_ms, fired),
        };
        let Some(at) = self.next_event().filter(|at| *at < until_ms) else {
            return self.engine.test_clock(step);
        };
        let before = self.engine.next_turn_index();
        let resume = self.engine.test_clock(TestClock::Resume {
            until_ms: at.max(now),
            fired,
        })?;
        // Only a seek that did not pause for a release records a cutoff turn.
        let fired = match resume {
            Some(TestClock::Resume { fired, .. }) => fired,
            _ => {
                let turns = self.engine.turns(before);
                let cutoff = !turns.iter().any(|t| !t.released.is_empty());
                fired + turns.len().saturating_sub(usize::from(cutoff))
            }
        };
        Ok(Some(TestClock::Resume { until_ms, fired }))
    }

    /// Report the first awaited motion that has ended, in its own turn as a host does.
    pub(super) fn end_motion(&mut self) -> bool {
        let ended = self.engine.read_engine().ended_motion();
        let Some(ended) = ended.filter(|_| self.deferred.is_none()) else {
            return false;
        };
        if self.engine.post(ended) == Verdict::Queued {
            self.engine.run();
        }
        self.absorb(None);
        true
    }

    pub(super) fn serve_stream(&mut self, table: &mut Table) -> bool {
        let Some((ticket, _)) = self
            .next_stream()
            .filter(|(_, at)| *at <= self.engine.read_engine().now_ms())
        else {
            return false;
        };
        if self.deferred.is_some() {
            return false;
        }
        let now = self.engine.read_engine().now_ms();
        let readers = self.stream_readers(ticket);
        let joined = self.engine.read_engine().joined_stream() == Some(ticket);
        let stream = self.streams.get_mut(&ticket).unwrap();
        if stream.lost {
            let mut work = self.books.held[&ticket].1.clone();
            stream.reopen(&table.streams[&work.target], now);
            stream.ask(&mut work.headers);
            table.observe_fetch(&work);
            return true;
        }
        // A test supplies individual events in place of the compiled provider's
        // first reply. Run each change before delivering the next event.
        let app = matches!(stream.fixture.provider, Provider::App(_));
        let end = match &stream.fixture.provider {
            Provider::Http(spec) => spec.on_end,
            Provider::Module(_) | Provider::App(_) => None,
        };
        let next = if joined {
            Ok(StreamTurn::Join)
        } else {
            stream.take(end)
        };
        let next = match next {
            // A clean end reconnects too, because a server closes a connection to recycle it.
            Ok(StreamTurn::End(..)) if stream.reconnects() => {
                stream.lose(now);
                Ok(StreamTurn::Lost)
            }
            next => next,
        };
        if matches!(next, Ok(StreamTurn::Event(..))) {
            stream.tries = 0;
        }
        let mut invalid = next.is_err();
        let mut event = next.unwrap_or(StreamTurn::End(
            Some(("error", "Invalid stream value".into())),
            end,
        ));
        loop {
            let (cap, work) = &self.books.held[&ticket];
            let verdict = self.engine.test_stream(cap, &event);
            let ending = matches!(event, StreamTurn::End(..));
            let refused = matches!(verdict, Verdict::ReplyRefused | Verdict::CommitRefused);
            let rejected = !refused && verdict != Verdict::Accepted;
            if rejected {
                table.error(format!(
                    "Stream {} delivery was refused ({verdict:?})",
                    work.target
                ));
            }
            let ended = ending || rejected;
            if ended {
                self.books.outstanding.remove(&ticket);
                self.streams.remove(&ticket);
            }
            let changes = verdict == Verdict::Accepted
                && matches!(event, StreamTurn::Sample(_))
                && (app || self.engine.read_engine().lossless_source(&work.url));
            self.absorb(Some((ticket, Entry::Stream(ticket, event))));
            // Keep clock firings separate in the journal so replay can stop after the sample.
            if changes {
                let verdict = self.engine.stream_changes(false);
                if verdict != Verdict::Accepted {
                    table.error(format!("Stream change was refused ({verdict:?})"));
                }
                self.absorb(Some((ticket, Entry::StreamChange)));
            }
            if ended || !refused {
                break;
            }
            invalid |= verdict == Verdict::ReplyRefused;
            event = StreamTurn::End(Some(("error", "Invalid stream event".into())), end);
        }
        // A refused callback is reported by its own turn. A reader that could not take the value
        // has left the call, which goes on for the others.
        let reading = self.engine.read_engine().stream_readers(ticket);
        let failed = |name: &String| invalid || !reading.contains(&name.as_str());
        let failed: Vec<_> = readers.into_iter().filter(failed).collect();
        if invalid || !reading.is_empty() {
            for name in failed {
                self.record_stream_failure(ticket, name);
            }
        }
        true
    }
}

impl<C> Books<C> {
    pub(super) fn replay_stream(
        &mut self,
        engine: &mut impl Carries<Capability = C>,
        ticket: Ticket,
        event: &StreamTurn,
    ) -> Result<(), String> {
        let (cap, _) = self.held.get(&ticket).ok_or("stream was never released")?;
        let verdict = engine.test_stream(cap, event);
        // The refused turn is in the journal, so it refuses again.
        if !matches!(verdict, Verdict::Accepted | Verdict::CommitRefused) {
            return Err(format!("stream delivery replays as {verdict:?}"));
        }
        if matches!(event, StreamTurn::End(..)) {
            self.outstanding.remove(&ticket);
        }
        Ok(())
    }
}
