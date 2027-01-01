//! Module calls keep the activation of their issuing input. Ordered samples use a live lease.
//! Resources that ask one `latest-value` stream the same question share one provider call. Each
//! keeps its own ticket and gate, and the last one to leave ends the call.
use super::*;
use exact_engine_api::{CallFailure, CallFailureKind};
use exact_plan::{SlotsId, Value};

/// A product whose plan has no such stream carries none of the sharing (P9).
pub(super) const SHARED: bool = !cfg!(exact_no_shared_streams);

/// A call, whether a person's input issued it, and the node that they used.
type IssuedCall = (
    Call<Capability>,
    bool,
    Option<exact_engine_api::ContentOwnerId>,
);

fn reads<const D: bool, const S: u32>(session: &Session<D, S>, reader: &Capability) -> bool {
    matches!(session.work_state(reader.record), TicketState::Live)
}

pub(crate) struct Shared {
    source: String,
    args: Vec<u8>,
    /// The call that the provider answers. It outlives the resource that opened it.
    pub(crate) call: Capability,
    /// The host has the call. A refresh before that needs no other call.
    taken: bool,
    sequence: u64,
    pub(crate) latest: Option<Value>,
    /// Each resource and its ticket. One that has left stays until the next take, so that a refresh
    /// that it asked for before it left still counts.
    pub(crate) readers: Vec<(usize, Capability)>,
    /// Readers that wait for `StreamTurn::Join` to give them the latest value.
    #[cfg(exact_engine_development)]
    pub(crate) joined: Vec<Capability>,
}

impl Shared {
    fn open<const D: bool, const S: u32>(&self, session: &Session<D, S>) -> bool {
        self.readers.iter().any(|(_, r)| reads(session, r))
    }
}

#[derive(Default)]
pub(crate) struct Streams {
    pub(crate) shared: Vec<Shared>,
    /// Provider calls that the host has yet to cancel.
    ended: Vec<Ticket>,
}

impl Streams {
    pub(crate) fn answered_by(&self, cap: &Capability) -> Option<usize> {
        let shared = SHARED.then_some(&self.shared)?;
        shared.iter().position(|s| s.call.ticket() == cap.ticket())
    }

    fn end_unread<const D: bool, const S: u32>(&mut self, session: Option<&Session<D, S>>) {
        let ended = &mut self.ended;
        self.shared.retain(|stream| {
            let open = session.is_some_and(|s| stream.open(s));
            if !open {
                ended.push(stream.call.ticket());
            }
            open
        });
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// UIKit can take the calls of several turns together, including due timers.
    /// AppKit and hosts without captured input supply their own activation.
    pub fn take_module_calls(&mut self, activated: bool) -> Vec<IssuedCall> {
        if !DATA {
            return Vec::new();
        }
        if !SHARED {
            return (self.issued_calls(activated).into_iter())
                .map(|(call, _)| call)
                .collect();
        }
        let mut out = Vec::new();
        // The value that a new reader takes can ask for more work. Readers that send each other
        // on without end continue at the next take.
        for round in 0..16 {
            // One entry for each stream, in the order in which their first readers asked.
            let mut landing = Vec::<(usize, Vec<_>, Value)>::new();
            for (call, refresh) in self.issued_calls(activated && round == 0) {
                match self.join_stream(&call.0, refresh) {
                    None => out.push(call),
                    Some(None) => {}
                    Some(Some((stream, latest))) => {
                        let reader = call.0.capability;
                        match landing.iter_mut().find(|(at, ..)| *at == stream) {
                            Some((_, readers, _)) => readers.push(reader),
                            None => landing.push((stream, vec![reader], latest)),
                        }
                    }
                }
            }
            // A later refresh in this take replaced the value. Its readers wait for the new call.
            landing.retain(|(at, ..)| self.calls.streams.shared[*at].latest.is_some());
            if landing.is_empty() {
                break;
            }
            for (_, readers, value) in landing {
                let landed = self.land_sample(&readers, &value, None);
                if landed == Verdict::CommitRefused {
                    for reader in &readers {
                        self.refuse_sample(reader, None);
                    }
                }
            }
        }
        self.forget_left_readers();
        out
    }

    /// The calls that a test answers. A resource that joins a stream with a value takes it from
    /// `StreamTurn::Join`, because the session replays each turn from a recorded event.
    #[cfg(exact_engine_development)]
    pub fn take_test_calls(&mut self) -> Vec<Call<Capability>> {
        let mut calls = self.issued_calls(false);
        calls.retain(
            |((call, ..), refresh)| match self.join_stream(call, *refresh) {
                None => true,
                Some(None) => false,
                Some(Some((stream, _))) => {
                    let stream = &mut self.calls.streams.shared[stream];
                    stream.joined.push(call.capability.clone());
                    false
                }
            },
        );
        self.forget_left_readers();
        calls.into_iter().map(|((call, ..), _)| call).collect()
    }

    fn forget_left_readers(&mut self) {
        let streams = &mut self.calls.streams;
        streams.end_unread(self.session.as_ref());
        if let Some(session) = &self.session {
            for stream in &mut streams.shared {
                stream.taken = true;
                stream.readers.retain(|(_, r)| reads(session, r));
                #[cfg(exact_engine_development)]
                stream.joined.retain(|r| reads(session, r));
            }
        }
    }

    /// Each call, and whether it is a `refresh`.
    fn issued_calls(&mut self, activated: bool) -> Vec<(IssuedCall, bool)> {
        self.map_calls(|engine, call, _, refresh| {
            let ticket = call.capability.ticket();
            let origin = engine.calls.activated.get(&ticket).copied();
            let gesture = if engine.receiver.captured && !cfg!(exact_host_appkit) {
                origin.is_some()
            } else {
                activated
            };
            ((call, gesture, origin), refresh)
        })
    }

    /// The action whose input issued this call. Only a development build records it.
    pub fn issuer(&self, _cap: &Capability) -> Option<&str> {
        #[cfg(exact_names_issuers)]
        return Some(self.plan.str(*self.calls.issuers.get(&_cap.ticket())?));
        #[cfg(not(exact_names_issuers))]
        None
    }

    /// `None` leaves the call to the provider. A resource that joins a running call can take the
    /// latest value of that stream.
    fn join_stream(
        &mut self,
        call: &Call<Capability>,
        refresh: bool,
    ) -> Option<Option<(usize, Value)>> {
        let plan = SHARED.then_some(&self.plan)?;
        (plan.module_named(&call.source)).filter(|m| exact_core_plan::shares_stream(plan, m))?;
        let session = self.session.as_ref()?;
        // Several turns can pass between two takes, so the resource may have left again.
        let left = !reads(session, &call.capability);
        let mut resources = plan.resources.iter();
        let resource = resources.position(|r| plan.str(r.name) == call.target)?;
        let reader = (resource, call.capability.clone());
        let streams = &mut self.calls.streams;
        let same = |s: &Shared| s.source == call.source && s.args == call.args;
        let Some(at) = streams.shared.iter().position(same) else {
            if left {
                return Some(None);
            }
            streams.shared.push(Shared {
                source: call.source.clone(),
                args: call.args.clone(),
                call: call.capability.clone(),
                taken: false,
                sequence: 0,
                latest: None,
                readers: vec![reader],
                #[cfg(exact_engine_development)]
                joined: Vec::new(),
            });
            return None;
        };
        let stream = &mut streams.shared[at];
        let open = stream.open(session);
        // A resource that refreshes its own stream refreshes it for every reader.
        let refreshes =
            refresh && stream.taken && stream.readers.iter().any(|(r, _)| *r == resource);
        // Also one that has left: its next call can be a refresh.
        stream.readers.push(reader);
        if left && !(open && refreshes) {
            return Some(None);
        }
        if open && !refreshes {
            return Some(stream.latest.clone().map(|latest| (at, latest)));
        }
        let old = core::mem::replace(&mut stream.call, call.capability.clone());
        streams.ended.push(old.ticket());
        (stream.taken, stream.sequence, stream.latest) = (false, 0, None);
        #[cfg(exact_engine_development)]
        stream.joined.clear();
        None
    }

    /// What a host may do with the ticket of a shared stream. Only the provider's call answers.
    pub(super) fn stream_state(&self, cap: &Capability) -> Option<TicketState> {
        let shared = SHARED.then_some(&self.calls.streams.shared)?;
        let (session, ticket) = (self.session.as_ref()?, cap.ticket());
        shared.iter().find_map(|stream| {
            let answers = stream.call.ticket() == ticket;
            (answers || stream.readers.iter().any(|(_, r)| r.ticket() == ticket)).then(|| {
                if answers && stream.open(session) {
                    TicketState::Live
                } else {
                    TicketState::Cancelled
                }
            })
        })
    }

    /// Report a provider's call when its last reader leaves, whoever opened it.
    pub(super) fn cancelled_streams(&mut self, mut cancelled: Vec<Ticket>) -> Vec<Ticket> {
        if !SHARED {
            return cancelled;
        }
        let streams = &mut self.calls.streams;
        streams.end_unread(self.session.as_ref());
        cancelled.retain(|t| streams.shared.iter().all(|s| s.call.ticket() != *t));
        for ticket in core::mem::take(&mut streams.ended) {
            if !cancelled.contains(&ticket) {
                cancelled.push(ticket);
            }
        }
        cancelled
    }

    /// Settle every reader with the provider's last answer. `None` is any other call.
    pub(super) fn end_stream(&mut self, cap: &Capability, reply: &Reply) -> Option<Verdict> {
        self.stream_state(cap)?;
        if let Err(verdict) = self.check_reply_admitted(cap) {
            return Some(verdict);
        }
        let at = self.calls.streams.answered_by(cap)?;
        let mut ended = Verdict::Cancelled;
        for (_, reader) in self.calls.streams.shared.remove(at).readers {
            let verdict = self.deliver_reply(&reader, reply.clone());
            if ended != Verdict::Accepted {
                ended = verdict;
            }
        }
        Some(ended)
    }

    /// A provider lost its presenting owner while the mutation itself was still live.
    pub fn retire_module_call(&mut self, cap: &Capability) -> Verdict {
        if !DATA {
            return Verdict::UnknownCapability;
        }
        self.record_reply(cap, None, None, false)
    }

    pub fn lossless_source(&self, source: &str) -> bool {
        self.plan
            .module_named(source)
            .is_some_and(|m| exact_core_plan::lossless_stream(&self.plan, m))
    }

    /// Each change has its own turn so replay can stop between two actions.
    pub fn stream_changes(&mut self, replay_one: bool) -> Verdict {
        for _ in 0..exact_core_plan::TIMER_FIRE_LIMIT {
            match self.stream_change() {
                None => return Verdict::Accepted,
                Some(Verdict::Accepted) if !replay_one => {}
                Some(verdict) => return verdict,
            }
        }
        if self
            .session
            .as_ref()
            .and_then(Session::immediate_change)
            .is_some()
        {
            return Verdict::CommitRefused;
        }
        Verdict::Accepted
    }

    /// A platform activation has no outstanding call. Only a bound root can receive it.
    pub fn module_activation(
        &mut self,
        package: &str,
        name: &str,
        decode: impl FnOnce(&exact_plan::Plan, exact_plan::TypesId) -> Option<exact_plan::Value>,
    ) -> Verdict {
        self.module_delivery(package, name, true, decode)
    }

    /// A queued send gets its sequence number at acceptance and its ticket only when it starts.
    #[cfg(any(not(exact_core_product), exact_push_wakes))]
    pub fn send_count(&self) -> u64 {
        self.session.as_ref().map_or(0, |s| s.send_count())
    }

    /// Whether any send accepted between two readings of send_count is still outstanding.
    #[cfg(any(not(exact_core_product), exact_push_wakes))]
    pub fn sends_pending(&self, after: u64, through: u64) -> bool {
        after < through
            && self
                .session
                .as_ref()
                .is_some_and(|s| s.sends_pending(after, through))
    }

    /// A host wake may run while hidden. It never grants user activation.
    pub fn module_wake(
        &mut self,
        package: &str,
        name: &str,
        decode: impl FnOnce(&exact_plan::Plan, exact_plan::TypesId) -> Option<Value>,
    ) -> Verdict {
        self.dispatch_module_event(package, name, "wake", decode)
    }

    /// A foreground delivery carries no user activation.
    pub fn module_delivery(
        &mut self,
        package: &str,
        name: &str,
        activation: bool,
        decode: impl FnOnce(&exact_plan::Plan, exact_plan::TypesId) -> Option<exact_plan::Value>,
    ) -> Verdict {
        let raised = if activation { "activation" } else { "emit" };
        self.dispatch_module_event(package, name, raised, decode)
    }

    fn dispatch_module_event(
        &mut self,
        package: &str,
        name: &str,
        raised: &str,
        decode: impl FnOnce(&exact_plan::Plan, exact_plan::TypesId) -> Option<Value>,
    ) -> Verdict {
        if raised == "emit" && self.window_page().hidden {
            return Verdict::Dropped;
        }
        let plan = &self.plan;
        let Some(event) = plan.module_events.iter().find(|e| {
            plan.str(e.package) == package
                && plan.str(e.declared) == name
                && plan.str(e.raised) == raised
        }) else {
            return Verdict::Dropped;
        };
        let action = event.action;
        let params = plan.action(action).params;
        let arg = match params.len {
            0 => None,
            1 => {
                let ty = plan.param(params.iter().next().unwrap()).ty;
                let Some(value) = decode(plan, ty) else {
                    return Verdict::AppRefused;
                };
                Some(value)
            }
            _ => return Verdict::AppRefused,
        };
        if self.session.is_none() {
            return Verdict::Dropped;
        }
        let now = self.prepare_input(None);
        #[cfg(exact_engine_development)]
        let before = self.dev_snapshot_slots();
        let mut windows = WindowCommit::default();
        let (verdict, writes) = self.fire_action(Some(action), &mut windows, |s| {
            if raised == "activation" {
                s.root_activation(action, arg.as_slice(), now)
            } else {
                s.module_event_at(action, arg.as_slice(), now)
            }
        });
        self.collect_host_commands(None);
        self.apply_changes(windows);
        let verdict = self.record(
            Cause::Event(Event::Clock { by_ms: Some(0.) }),
            verdict,
            writes,
        );
        #[cfg(exact_engine_development)]
        if let Some(old) = before {
            let handler = Some(self.plan.str(self.plan.action(action).name).to_owned());
            self.describe_last_turn(
                Detail {
                    handler,
                    ..Detail::default()
                },
                old,
                false,
            );
        }
        verdict
    }

    fn stream_change(&mut self) -> Option<Verdict> {
        let session = self.session.as_ref()?;
        let index = session.immediate_change()?;
        let due = Due::Timer(index);
        #[cfg(exact_engine_development)]
        let before = self.dev_snapshot_slots();
        let mut windows = WindowCommit::default();
        let (verdict, writes) = self.fire_action(self.due_action(due), &mut windows, |s| {
            s.run_stream_change(index)
        });
        let cause = Cause::Event(Event::Clock { by_ms: Some(0.) });
        let verdict = self.record_turn(cause, verdict, writes, None);
        #[cfg(exact_engine_development)]
        if let Some(old) = before {
            let handler = self
                .due_action(due)
                .map(|a| self.plan.str(self.plan.action(a).name).to_owned());
            self.describe_last_turn(
                Detail {
                    handler,
                    ..Detail::default()
                },
                old,
                false,
            );
        }
        self.apply_changes(windows);
        Some(verdict)
    }

    /// Sends and reads from the reset action itself belong to the new realm.
    #[cfg(any(exact_data_actor, not(exact_core_product)))]
    pub fn actor_epoch(&self, cap: &Capability) -> Option<u64> {
        self.session
            .as_ref()?
            .follows_reset(cap.record)
            .then(|| self.navigation_epoch())
    }

    /// A sibling login revokes the worker's reply authority. Only this window
    /// may issue the replacement failure. Settle its writes before continuing.
    #[cfg(any(exact_data_actor, not(exact_core_product)))]
    pub fn retire_actor_send(
        &mut self,
        row: &mut usize,
        actor: &dyn Fn(&str) -> bool,
    ) -> Result<bool, Verdict> {
        let Some((record, source)) = self
            .session
            .as_ref()
            .and_then(|s| s.old_actor_send(row, actor))
        else {
            return Ok(false);
        };
        let error = CallFailure::new(
            CallFailureKind::Unavailable,
            format!("{source}: [js:retired]"),
        );
        let cap = self.capability(record);
        let verdict = self.deliver_reply(&cap, Reply::Called(Err(error)));
        if self.accepts_reply(&cap) {
            return Err(verdict);
        }
        Ok(true)
    }

    /// Reads keep an iterator lease on the host. A mutation goes to the worker at most once.
    #[cfg(any(exact_data_actor, not(exact_core_product)))]
    pub fn dispatch_actor_mutation(&mut self, cap: &Capability) -> Option<bool> {
        let session = self.session.as_mut()?;
        matches!(
            session.work_target(cap.record),
            Some(WorkTarget::Mutation { .. })
        )
        .then(|| session.dispatch_actor(cap.record))
    }

    /// A reset can overtake the first call, before the host knows it opens a stream.
    /// Only retry an outstanding resource. A send may already have reached the server.
    pub fn retry_actor_read(&mut self, cap: &Capability) -> bool {
        if !self.accepts_reply(cap) {
            return false;
        }
        let Some(session) = self.session.as_mut() else {
            return false;
        };
        let Some(WorkTarget::Resource(index) | WorkTarget::Member { family: index, .. }) =
            session.work_target(cap.record)
        else {
            return false;
        };
        if session.call_page_budget(cap.record).is_some() || !session.retry_actor_read(index) {
            return false;
        }
        self.publish_turn(false);
        true
    }

    pub fn open_actor_read(&mut self, cap: &Capability) -> Verdict {
        self.open_stream_read(cap, false)
    }

    pub fn open_stream_read(&mut self, cap: &Capability, lossless: bool) -> Verdict {
        if let Err(verdict) = self.check_reply_admitted(cap) {
            return verdict;
        }
        if self
            .session
            .as_mut()
            .is_some_and(|s| s.open_stream_read(cap.record, lossless))
        {
            Verdict::Accepted
        } else {
            Verdict::AppRefused
        }
    }

    pub fn finish_actor_read(&mut self, cap: &Capability) -> Verdict {
        if let Err(verdict) = self.check_reply_admitted(cap) {
            return verdict;
        }
        if self
            .session
            .as_mut()
            .is_some_and(|s| s.finish_actor_read(cap.record).is_ok())
        {
            Verdict::Accepted
        } else {
            Verdict::AppRefused
        }
    }

    /// The first sample is numbered 1. A rejected proposal consumes no sequence.
    /// A new resource generation gets a fresh ticket, even for an identical source.
    /// A due timer advances the turn index and can cancel the stream before the sample lands.
    pub fn publish_module_value(
        &mut self,
        cap: &Capability,
        sequence: u64,
        value: exact_plan::Value,
    ) -> Verdict {
        if !DATA {
            return Verdict::AppRefused;
        }
        if let Err(verdict) = self.check_reply_admitted(cap) {
            return verdict;
        }
        let shared = self.calls.streams.answered_by(cap);
        let (next, readers, resource) = if let Some(at) = shared {
            let stream = &self.calls.streams.shared[at];
            let readers = stream.readers.iter().map(|(_, r)| r.clone()).collect();
            (stream.sequence.checked_add(1), readers, None)
        } else {
            let Some(session) = self.session.as_ref() else {
                return Verdict::OwnerGone;
            };
            let resource = match session.work_target(cap.record) {
                Some(WorkTarget::Resource(index)) => Some(index),
                Some(WorkTarget::Member { .. }) => None,
                _ => return Verdict::AppRefused,
            };
            (session.next_sample(cap.record), vec![cap.clone()], resource)
        };
        if next != Some(sequence) {
            return Verdict::Dropped;
        }
        let arrival = self.begin_arrival();
        let verdict = self.land_sample(&readers, &value, arrival);
        if verdict != Verdict::Accepted {
            return verdict;
        }
        if let Some(at) = shared {
            let stream = &mut self.calls.streams.shared[at];
            (stream.sequence, stream.latest) = (sequence, Some(value));
        } else if !cfg!(exact_no_lossless_changes)
            && (self
                .session
                .as_ref()
                .is_some_and(|s| s.is_lossless_actor_read(cap.record))
                || resource.is_some_and(|index| {
                    self.lossless_source(self.plan.str(self.plan.resources[index].source))
                }))
        {
            return self.stream_changes(false);
        }
        verdict
    }

    /// Publishes one plan-encoded sample of a compiled stream (LLP 1279 step 5c).
    #[cfg(all(
        not(exact_core_no_std),
        any(not(exact_core_product), exact_app_calls, exact_app_library)
    ))]
    pub fn publish_stream_value_bytes(
        &mut self,
        cap: &Capability,
        sequence: u64,
        bytes: &[u8],
    ) -> Verdict {
        if !DATA {
            return Verdict::AppRefused;
        }
        if let Err(verdict) = self.check_reply_admitted(cap) {
            return verdict;
        }
        match Value::from_bytes(bytes) {
            Ok(value) => self.publish_module_value(cap, sequence, value),
            Err(_) => {
                let arrival = self.begin_arrival();
                self.refuse_sample(cap, arrival);
                Verdict::Accepted
            }
        }
    }

    /// Publishes one IBSL v1 table sample directly from a borrowed [`SharedBytes`] handle without
    /// intermediate copies or plan-byte re-encoding (LLP 1279 step 5c).
    #[cfg(all(
        not(exact_core_no_std),
        any(not(exact_core_product), exact_app_calls, exact_app_library)
    ))]
    pub fn publish_stream_table(
        &mut self,
        cap: &Capability,
        sequence: u64,
        table: &SharedBytes,
    ) -> Verdict {
        if !DATA {
            return Verdict::AppRefused;
        }
        if let Err(verdict) = self.check_reply_admitted(cap) {
            return verdict;
        }
        let Some(session) = self.session.as_ref() else {
            return Verdict::OwnerGone;
        };
        if session.next_sample(cap.record) != Some(sequence) {
            return Verdict::Dropped;
        }
        let Some(ty) = session.call_type(cap.record) else {
            return Verdict::AppRefused;
        };
        match exact_slab::decode_table(&self.plan, ty, table, None) {
            Ok(Some(value)) => self.publish_module_value(cap, sequence, value),
            Ok(None) | Err(_) => {
                let arrival = self.begin_arrival();
                self.refuse_sample(cap, arrival);
                Verdict::Accepted
            }
        }
    }

    /// Publishes one raw `Bytes` sample from a borrowed [`SharedBytes`] handle (LLP 1279 step 5c).
    #[cfg(all(
        not(exact_core_no_std),
        any(not(exact_core_product), exact_app_calls, exact_app_library)
    ))]
    pub fn publish_stream_bytes(
        &mut self,
        cap: &Capability,
        sequence: u64,
        bytes: &SharedBytes,
    ) -> Verdict {
        if !DATA {
            return Verdict::AppRefused;
        }
        if let Err(verdict) = self.check_reply_admitted(cap) {
            return verdict;
        }
        let Some(session) = self.session.as_ref() else {
            return Verdict::OwnerGone;
        };
        if session.next_sample(cap.record) != Some(sequence) {
            return Verdict::Dropped;
        }
        let Some(ty) = session.call_type(cap.record) else {
            return Verdict::AppRefused;
        };
        let value = match self.plan.type_(ty).kind {
            exact_plan::TypeKind::String => {
                use base64::Engine as _;
                Value::str(&base64::engine::general_purpose::STANDARD.encode(bytes.as_slice()))
            }
            _ => {
                let arrival = self.begin_arrival();
                self.refuse_sample(cap, arrival);
                return Verdict::Accepted;
            }
        };
        self.publish_module_value(cap, sequence, value)
    }

    fn refuse_sample(&mut self, reader: &Capability, arrival: Option<Arrival>) {
        let failure = CallFailure::new(CallFailureKind::Unavailable, "the value was refused");
        self.record_reply(reader, Some(Reply::Called(Err(failure))), arrival, false);
    }

    fn land_sample(
        &mut self,
        readers: &[Capability],
        value: &Value,
        arrival: Option<Arrival>,
    ) -> Verdict {
        let live = arrival.is_some();
        let armed = (self.timing.arm.owner())
            .and(self.session.as_ref())
            .map(|session| session.due_for_clock(live));
        let now = arrival.map(Arrival::ms);
        let mut changed = Vec::new();
        let (verdict, refused) = self.take_sample(readers, value, now, &mut changed);
        if verdict != Verdict::Accepted {
            return verdict;
        }
        for (reader, _) in refused {
            self.refuse_sample(reader, arrival);
        }
        // Keep an unchanged host wake. A superseded wake must not consume its replacement.
        let session = self.session.as_ref().expect("admitted session");
        if armed.is_some_and(|old| old != session.due_for_clock(live)) {
            self.retire_clock_arm();
        }
        self.timing.arm.commit_arrival(arrival);
        let windows = self.project_changes(&changed, false);
        self.apply_changes(windows);
        verdict
    }

    /// Commit one value for every reader in one turn, so that nothing sees it at one of them and
    /// not yet at another. If that turn is refused, each reader takes it alone. When some accept
    /// it, one that cannot fails alone. `changed` gets the writes.
    pub(crate) fn take_sample<'r>(
        &mut self,
        readers: &'r [Capability],
        value: &Value,
        now: Option<f64>,
        changed: &mut Vec<SlotsId>,
    ) -> (Verdict, Vec<(&'r Capability, ActionError)>) {
        let (mut verdict, mut refused) = (Verdict::Cancelled, Vec::new());
        if SHARED && readers.len() > 1 {
            let admitted = readers.iter().filter(|r| self.admit(r, None).is_ok());
            let admitted: Vec<_> = admitted.map(|r| r.record).collect();
            let session = self.session.as_mut().filter(|_| !admitted.is_empty());
            let together =
                session.and_then(|s| s.publish_shared_value(&admitted, value.clone(), now).ok());
            if let Some(writes) = together {
                changed.extend(writes);
                return (Verdict::Accepted, refused);
            }
        }
        for reader in readers {
            // The turn of one reader can close the next.
            let landed = self.admit(reader, None).map(|()| {
                let session = self.session.as_mut().expect("admitted session");
                session.publish_module_value(reader.record, value.clone(), now)
            });
            let refusal = match landed {
                Ok(Ok(writes)) => {
                    changed.extend(writes);
                    verdict = Verdict::Accepted;
                    continue;
                }
                Ok(Err(error)) => {
                    if SHARED {
                        refused.push((reader, error));
                    }
                    Verdict::CommitRefused
                }
                Err(refusal) => refusal,
            };
            if verdict != Verdict::Accepted {
                verdict = refusal;
            }
        }
        (verdict, refused)
    }
}
