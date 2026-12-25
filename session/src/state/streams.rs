//! A fixture belongs to the test. Its cursor belongs to one live request.
use super::*;
use crate::test_faults::{local_stream, Table};
use contract_syntax::StreamEvent;
use exact_core_engine::TestStream;
use exact_engine_api::{Deadline, TestClock};
use exact_js_value::Shape;
use std::sync::Arc;

#[derive(Clone)]
enum Provider {
    Http(contract::ResolvedStream),
    Module(Shape),
}

#[derive(Clone)]
pub(crate) struct Fixture {
    provider: Provider,
    events: Arc<[(u32, StreamEvent)]>,
}

pub(crate) fn local_streams(
    plan: &exact_plan::Plan,
) -> impl Iterator<Item = &exact_plan::ResourcesRow> {
    plan.resources
        .iter()
        .filter(|row| local_stream(plan, plan.str(row.source)))
}

impl Table {
    pub fn prepare_streams(
        &mut self,
        plan: &exact_plan::Plan,
        map: &contract::SourceMap,
    ) -> Result<(), String> {
        if !self.streams.is_empty() {
            return Ok(());
        }
        let mut add = |name: &str, provider| {
            let fixture = Fixture {
                provider,
                events: Arc::default(),
            };
            self.streams.insert(name.to_owned(), fixture);
        };
        for (name, spec) in map.event_streams()? {
            add(name, Provider::Http(spec.resolve(plan, name)?));
        }
        for row in local_streams(plan) {
            let shape = Shape::from_plan(plan, row.ty)?;
            add(plan.str(row.name), Provider::Module(shape));
        }
        Ok(())
    }

    pub fn arm_stream(&mut self, name: &str, events: &[(u32, StreamEvent)]) {
        match self.streams.get_mut(name) {
            Some(fixture) => fixture.events = Arc::from(events),
            None => self.error(format!("No stream resource named {name:?}. Use a resource declared in event_streams or backed by a local module stream.")),
        }
    }
}

pub(super) struct Subscription {
    fixture: Fixture,
    start: f64,
    open: Option<exact_plan::ActionsId>,
    next: usize,
}

impl Subscription {
    fn take(&mut self, end: Option<exact_plan::ActionsId>) -> Result<TestStream, String> {
        if let Some(action) = self.open.take() {
            return Ok(TestStream::Open(action));
        }
        let (_, event) = &self.fixture.events[self.next];
        self.next += 1;
        Ok(match event {
            StreamEvent::Value(json) => match &self.fixture.provider {
                Provider::Http(spec) => TestStream::Event(json.clone(), spec.on_event),
                Provider::Module(shape) => {
                    TestStream::Sample(exact_js_value::from_json_text(json, shape)?)
                }
            },
            StreamEvent::Close => TestStream::End(None, end),
            StreamEvent::Error => TestStream::End(Some("Stream interrupted"), end),
        })
    }

    fn deadline(&self) -> Option<f64> {
        if self.open.is_some() {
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
        let plan = self.engine.read_engine().plan();
        if let api::TestComparison::Sent(api::TestValue::Number(expected)) = comparison {
            if local_stream(plan, path) {
                let count = self
                    .books
                    .held
                    .values()
                    .filter(|(_, w)| w.method == CALL && w.url == path)
                    .count();
                return if count as f64 == *expected {
                    Ok(())
                } else {
                    Err(format!(
                        "expected {expected} subscriptions to {path}, got {count}"
                    ))
                };
            }
        }
        if let api::TestComparison::Sent(_) = comparison {
            if let Some((source, _)) = path.split_once('.').filter(|(s, _)| local_stream(plan, s)) {
                return Err(format!(
                    "The runner keeps no arguments for the local stream `{source}`. Count its subscriptions with `expect sent {source} times == N`."
                ));
            }
        }
        self.engine.test_matches(path, comparison)
    }

    pub(super) fn subscribe(&mut self, ticket: Ticket, table: &Table) -> bool {
        let work = &self.books.held[&ticket].1;
        let Some(fixture) = table.streams.get(&work.target) else {
            return false;
        };
        let open = match &fixture.provider {
            Provider::Http(spec) if work.method == "GET" => spec.on_open,
            Provider::Module(_) if work.method == CALL => None,
            _ => return false,
        };
        let start = self.engine.read_engine().now_ms();
        self.streams.insert(
            ticket,
            Subscription {
                fixture: fixture.clone(),
                start,
                open,
                next: 0,
            },
        );
        true
    }

    fn next_stream(&self) -> Option<(Ticket, f64)> {
        self.streams
            .iter()
            .filter_map(|(&ticket, stream)| Some((ticket, stream.deadline()?)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    pub(super) fn test_deadline(&self) -> Option<Deadline> {
        let engine = self.engine.read_engine();
        let timer = engine.deadline();
        match self.next_stream() {
            Some((_, at_ms)) if timer.is_none_or(|t| t.at_ms > at_ms) => Some(Deadline {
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
        let Some((_, at)) = self.next_stream().filter(|(_, at)| *at < until_ms) else {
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
        let stream = self.streams.get_mut(&ticket).unwrap();
        let end = match &stream.fixture.provider {
            Provider::Http(spec) => spec.on_end,
            Provider::Module(_) => None,
        };
        let next = stream.take(end);
        let mut invalid = next.is_err();
        let mut event = next.unwrap_or(TestStream::End(Some("Invalid stream value"), end));
        loop {
            let (cap, work) = &self.books.held[&ticket];
            let verdict = self.engine.test_stream(cap, &event);
            let ending = matches!(event, TestStream::End(..));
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
            self.absorb(Some((ticket, Entry::Stream(ticket, event))));
            if ended || !refused {
                break;
            }
            invalid |= verdict == Verdict::ReplyRefused;
            event = TestStream::End(Some("Invalid stream event"), end);
        }
        // A refused callback is reported by its own turn.
        if invalid {
            self.record_test_failure(ticket, Verdict::ReplyRefused);
        }
        true
    }
}

impl<C> Books<C> {
    pub(super) fn replay_stream(
        &mut self,
        engine: &mut impl Carries<Capability = C>,
        ticket: Ticket,
        event: &TestStream,
    ) -> Result<(), String> {
        let (cap, _) = self.held.get(&ticket).ok_or("stream was never released")?;
        let verdict = engine.test_stream(cap, event);
        // The refused turn is in the journal, so it refuses again.
        if !matches!(verdict, Verdict::Accepted | Verdict::CommitRefused) {
            return Err(format!("stream delivery replays as {verdict:?}"));
        }
        if matches!(event, TestStream::End(..)) {
            self.outstanding.remove(&ticket);
        }
        Ok(())
    }
}
