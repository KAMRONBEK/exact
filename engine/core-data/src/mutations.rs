use super::*;
use alloc::collections::VecDeque;
use alloc::rc::Rc;
use exact_core::SmallSort;
use exact_plan::{MutationMode, SlotsId};

mod due;
pub(super) use due::Deadlines;

const OUTSTANDING: usize = 64;

// Sequences start at one. Once the mount retires only the transport
// capability and the refresh obligation matter.
const DETACHED: u64 = 0;

pub struct Send {
    pub pc: usize,
    pub index: usize,
    pub source: exact_plan::StrId,
    pub args: Vec<Value>,
    #[cfg(exact_kept_mutations)]
    pub kept_reply: bool,
    /// Names this send to the app. No request carries it.
    #[cfg(exact_send_keys)]
    pub key: Option<Value>,
}

impl Send {
    /// Validation follows execution of the whole body, before any request or write lands.
    pub fn check_arguments(&self) -> Result<(), Trap> {
        super::arguments(&self.args, Some(self.pc))?;
        #[cfg(exact_send_keys)]
        super::arguments(self.key.as_slice(), Some(self.pc))?;
        Ok(())
    }
}

/// A send belongs to this window's mutation row from acceptance through
/// delivery. Unmounting detaches its observer but cannot change its login.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SendId {
    seq: u64,
    #[cfg(any(exact_data_actor, not(exact_core_product)))]
    pub accepted: u64,
    #[cfg(any(exact_data_actor, not(exact_core_product)))]
    pub dispatched: bool,
}

impl SendId {
    fn new(seq: u64) -> Self {
        Self {
            seq,
            #[cfg(any(exact_data_actor, not(exact_core_product)))]
            accepted: seq,
            #[cfg(any(exact_data_actor, not(exact_core_product)))]
            dispatched: false,
        }
    }
}

/// A send waiting or starting: its fetch row, its request (none when it cannot be
/// assembled) and its number among all sends.
#[derive(Clone)]
#[cfg_attr(debug_assertions, derive(Debug))]
pub(crate) struct Pending {
    source: exact_plan::StrId,
    fetch: Option<usize>,
    work: Result<Work, Failure>,
    id: SendId,
}

/// Committed work due at the same clock runs by kind, then by index.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Due {
    Then(usize),
    Completion(usize, exact_plan::ActionsId),
    Queue(usize),
    Timer(usize),
    Poll(usize),
    /// The next ask of a resource over a `live` source.
    #[cfg(exact_live_reads)]
    Feed(usize),
    /// The end of the request with this ticket.
    #[cfg(exact_timeouts)]
    Timeout(u64),
    LiveTime,
}

impl Due {
    pub fn is_mutation(self) -> bool {
        matches!(self, Self::Then(_) | Self::Completion(..) | Self::Queue(_))
    }

    pub fn action(self, plan: &Plan) -> Option<exact_plan::ActionsId> {
        match self {
            Self::Then(i) => plan.mutations[i].then,
            Self::Completion(_, id) => Some(id),
            Self::Timer(i) => Some(plan.timers[i].action),
            _ => None,
        }
    }
}

/// Whether a send can change what a server answers. A call to a module or the device cannot.
#[cfg(exact_live_reads)]
fn reaches_server(target: Option<Target>) -> bool {
    matches!(target, Some(Target::Mutation { fetch: Some(_), .. }))
}

/// Only the host-send root includes the call encoder in a product.
#[inline(never)]
fn host_call(target: &str, source: &str, args: Vec<Value>) -> Work {
    Work::Call(Call {
        forced: false,
        refresh: false,
        target: target.into(),
        source: source.into(),
        args: encode_list(&args),
    })
}

// F is zero in a product whose handlers receive no outcome. Such a mutation keeps just
// the original answer bit, including in the staged copy of its row.
#[derive(Clone)]
#[cfg_attr(debug_assertions, derive(Debug))]
struct Completion {
    seq: u64,
    action: exact_plan::ActionsId,
    failed: bool,
    /// The failure, or the reply that the action takes.
    outcome: Option<Value>,
    #[cfg(exact_send_keys)]
    key: Option<Value>,
}

#[derive(Clone)]
#[cfg_attr(debug_assertions, derive(Debug))]
struct Completions<const F: usize>([VecDeque<Completion>; F]);

impl<const F: usize> Default for Completions<F> {
    fn default() -> Self {
        Self(core::array::from_fn(|_| VecDeque::new()))
    }
}

#[derive(Clone, Default)]
#[cfg_attr(debug_assertions, derive(Debug))]
pub(crate) struct Mutation<const F: usize> {
    pub(crate) active: Vec<(Capability, SendId)>,
    pub(crate) waiting: VecDeque<Rc<Pending>>,
    pub(crate) follow: bool,
    // A parameterless then has no Completion. An older parallel reply can
    // arm it without changing the newest result in concluded.
    #[cfg(any(not(exact_core_product), exact_push_wakes))]
    follow_seq: u64,
    completions: Completions<F>,
    pub(crate) armed: Option<(u64, Due)>,
    pub(crate) deferred: bool,
    /// The local key of each observed send that has not ended, in the order of acceptance.
    #[cfg(exact_send_keys)]
    keys: Vec<(u64, Value)>,
    concluded: u64,
    failure: Option<Failure>,
}

impl<const F: usize> Mutation<F> {
    #[cfg(any(not(exact_core_product), exact_push_wakes))]
    pub(super) fn reply_sequence(&self) -> u64 {
        self.front().map_or(self.follow_seq, |reply| reply.seq)
    }

    #[cfg(any(not(exact_core_product), exact_push_wakes))]
    pub(super) fn outstanding(&self) -> impl Iterator<Item = u64> + '_ {
        let replies = self.completions.0.iter().flatten().map(|reply| reply.seq);
        self.active
            .iter()
            .map(|&(_, id)| id.seq)
            .chain(self.waiting.iter().map(|send| send.id.seq))
            .chain(replies)
            .chain((self.follow && self.front().is_none()).then_some(self.follow_seq))
    }

    pub(super) fn detach(&mut self) {
        for (_, id) in &mut self.active {
            id.seq = DETACHED;
        }
        for pending in &mut self.waiting {
            Rc::make_mut(pending).id.seq = DETACHED;
        }
        #[cfg(exact_send_keys)]
        {
            self.keys = Vec::new();
        }
        self.failure = None;
        self.completions = Completions::default();
        self.follow = false;
    }

    // Detached sends form a prefix. A newest mutation has at most one
    // observed send, even when several earlier writes are still out.
    fn observed<const OWNERS: usize>(&self) -> bool {
        self.active
            .last()
            .is_some_and(|(_, id)| OWNERS == 0 || id.seq != DETACHED)
    }

    fn pending<const OWNERS: usize>(&self) -> bool {
        self.observed::<OWNERS>()
            || self
                .waiting
                .back()
                .is_some_and(|p| OWNERS == 0 || p.id.seq != DETACHED)
    }

    // A visible failure still needs its status cell reset on unmount.
    pub(super) fn needs_observer(&self) -> bool {
        self.pending::<1>() || self.follow || self.front().is_some() || self.failure.is_some()
    }

    fn withdraw<const OWNERS: usize>(&mut self) -> Option<Capability> {
        self.observed::<OWNERS>()
            .then(|| self.active.pop().unwrap().0)
    }

    fn compact_idle(&mut self) {
        if self.active.is_empty() && self.active.capacity() > 8 {
            self.active = Vec::new();
        }
        if self.waiting.is_empty() && self.waiting.capacity() > 8 {
            self.waiting = VecDeque::new();
        }
        if let Some(q) = self
            .completions
            .0
            .first_mut()
            .filter(|q| q.is_empty() && q.capacity() > 8)
        {
            *q = VecDeque::new();
        }
    }

    fn front(&self) -> Option<&Completion> {
        self.completions.0.first()?.front()
    }

    pub(super) fn next_outcome(&self) -> Option<&Value> {
        self.front()?.outcome.as_ref()
    }

    #[cfg(exact_send_keys)]
    pub(super) fn next_outcome_key(&self) -> Option<&Value> {
        self.front()?.key.as_ref()
    }

    /// End the send numbered `seq` and give back its local key.
    #[cfg(exact_send_keys)]
    fn take_key(&mut self, seq: u64) -> Option<Value> {
        let index = self.keys.iter().position(|(sent, _)| *sent == seq)?;
        Some(self.keys.remove(index).1)
    }

    pub(crate) fn take_sequence(&mut self, cap: Capability) -> Option<u64> {
        let index = self.active.iter().position(|(live, _)| *live == cap)?;
        Some(self.active.remove(index).1.seq)
    }

    // Each accepted failure, and each reply that `then` takes, gets its own action. In
    // parallel mode only the highest send number publishes its result to the shared status
    // cells.
    fn conclude<const OWNERS: usize>(
        &mut self,
        plan: &Plan,
        index: usize,
        seq: u64,
        answer: Result<&Value, Failure>,
    ) -> bool {
        #[cfg(exact_send_keys)]
        let key = self.take_key(seq);
        if (OWNERS != 0 && seq == DETACHED) || matches!(answer, Err(Failure(Cause::Retired, _))) {
            return false;
        }
        let row = &plan.mutations[index];
        if let Some(queue) = self.completions.0.first_mut() {
            let failed = plan.failure_action(index);
            let receives = plan.receives_replies(index);
            let (action, outcome) = match &answer {
                Ok(value) => (row.then, receives.then_some(*value)),
                Err(failure) => (failed, failure.report()),
            };
            if let Some(action) = action.filter(|_| receives || failed.is_some()) {
                queue.push_back(Completion {
                    seq,
                    action,
                    failed: answer.is_err(),
                    outcome: outcome.cloned(),
                    #[cfg(exact_send_keys)]
                    key,
                });
                self.follow = true;
            }
        }
        if answer.is_ok() && row.then.is_some() {
            self.follow = true;
            #[cfg(any(not(exact_core_product), exact_push_wakes))]
            {
                self.follow_seq = seq;
            }
        }
        let newest = row.mode != MutationMode::Parallel || seq >= self.concluded;
        if newest {
            self.concluded = seq;
            self.failure = answer.err();
        }
        newest
    }

    #[cfg(not(exact_core_no_std))]
    pub(crate) fn canonical_encode<const OWNERS: usize>(
        &self,
        ticket_map: &mut BTreeMap<u64, u64>,
        out: &mut Vec<u8>,
    ) {
        out.extend_from_slice(&(self.active.len() as u64).to_le_bytes());
        for (cap, id) in &self.active {
            if OWNERS != 0 {
                out.push(u8::from(id.seq == DETACHED));
            }
            push_ticket(ticket_map, cap.ticket(), out);
        }
        out.extend_from_slice(&(self.waiting.len() as u64).to_le_bytes());
        for pending in &self.waiting {
            out.extend_from_slice(&pending.source.0.to_le_bytes());
            if OWNERS != 0 {
                out.push(u8::from(pending.id.seq == DETACHED));
            }
            out.push(u8::from(pending.work.is_ok()));
        }
        if let Some(queue) = self.completions.0.first().filter(|q| !q.is_empty()) {
            out.push(2);
            out.extend_from_slice(&(queue.len() as u64).to_le_bytes());
            for completion in queue {
                let Completion { seq, outcome, .. } = completion;
                out.push(u8::from(*seq == self.concluded));
                out.extend_from_slice(&outcome.as_ref().unwrap_or(&Value::NONE).to_bytes());
                #[cfg(exact_send_keys)]
                if let Some(key) = &completion.key {
                    out.extend_from_slice(&key.to_bytes());
                }
            }
        } else {
            out.push(u8::from(self.follow));
        }
        #[cfg(exact_send_keys)]
        for (_, key) in &self.keys {
            out.extend_from_slice(&key.to_bytes());
        }
        out.push(u8::from(self.armed.is_some()));
        out.push(u8::from(self.deferred));
        push_opt_bytes(
            out,
            self.failure
                .as_ref()
                .and_then(Failure::report)
                .map(Value::to_bytes)
                .as_deref(),
        );
    }
}

#[derive(Default)]
pub struct MutationChanges<const F: usize> {
    rows: BTreeMap<usize, Mutation<F>>,
    opens: Vec<(usize, Pending)>,
    opening: BTreeMap<usize, usize>,
    drops: Vec<Capability>,
    refresh_writers: BTreeMap<usize, usize>,
    sent: u64,
    /// A write was answered or could not leave.
    #[cfg(exact_live_reads)]
    ended: bool,
    pub value: Option<(SlotsId, Value)>,
    pub refresh: Vec<usize>,
}

impl<const F: usize> MutationChanges<F> {
    pub fn flags<const OWNERS: usize>(
        &self,
    ) -> impl Iterator<Item = (usize, bool, Option<Failure>)> + '_ {
        self.rows.iter().map(|(&i, row)| {
            (
                i,
                row.pending::<OWNERS>() || self.opening.contains_key(&i),
                row.failure.clone(),
            )
        })
    }

    /// The outstanding keys of each staged mutation that `plan` gives keys.
    #[cfg(exact_send_keys)]
    pub fn keys(&self, plan: &Plan, declaration: impl Fn(usize) -> usize) -> Vec<(usize, Value)> {
        self.rows
            .iter()
            .filter(|(&i, _)| {
                let id = exact_plan::MutationsId(declaration(i) as u32);
                plan.send_key_type(id).is_some()
            })
            .map(|(&i, row)| {
                let keys = row.keys.iter().map(|(_, key)| key.clone());
                (i, Value::List(keys.collect()))
            })
            .collect()
    }

    /// Each unsettled send is a writer of its declared refresh targets. A
    /// failure or a cancellation reconciles only targets whose last writer
    /// has gone.
    fn adjust_refreshes<
        const S: bool,
        const C: bool,
        const M: bool,
        const P: bool,
        const W: usize,
        const OWNERS: usize,
    >(
        &mut self,
        data: &Data<S, C, M, P, F, W, OWNERS>,
        plan: &Plan,
        index: usize,
        delta: isize,
        ended: Option<bool>,
    ) -> Result<(), CoreFault> {
        if delta != 0 {
            for id in plan.mutations[data.declaration(index)].refreshes.iter() {
                let resource = plan.mutation_refreshe(id).resource.0 as usize;
                let count = self
                    .refresh_writers
                    .entry(resource)
                    .or_insert_with(|| data.refresh_count(resource));
                *count = count
                    .checked_add_signed(delta)
                    .ok_or(CoreFault::InvalidPlan)?;
                if ended.is_some_and(|landed| landed || *count == 0) {
                    self.refresh.push(resource);
                }
            }
        }
        Ok(())
    }
}

impl<
        const SENDS: bool,
        const CALLS: bool,
        const MEMBERS: bool,
        const PAGINATED: bool,
        const F: usize,
        const W: usize,
        const OWNERS: usize,
    > Data<SENDS, CALLS, MEMBERS, PAGINATED, F, W, OWNERS>
{
    // Extra rows are allocated only when instances overlap. A row is reusable
    // once its observer and all its transport work have gone.
    pub(super) fn declaration(&self, index: usize) -> usize {
        self.extra(index).map_or(index, |(id, _)| id)
    }

    fn extra(&self, index: usize) -> Option<(usize, Option<exact_plan::ActionsId>)> {
        let extra = self.observers.1.first()?;
        let base = self.mutations.len() - extra.len();
        extra.get(index.checked_sub(base)?).copied()
    }

    pub(super) fn instance(
        &mut self,
        plan: &Plan,
        id: usize,
        address: &alloc::rc::Weak<str>,
    ) -> Result<usize, CoreFault> {
        let observers = &self.observers.0[0];
        if let Some((i, _)) = observers
            .iter()
            .find(|(i, a)| self.declaration(*i) == id && a.ptr_eq(address))
        {
            return Ok(*i);
        }
        let base = plan.mutations.len();
        for i in core::iter::once(id).chain(base..self.mutations.len()) {
            let row = &self.mutations[i];
            if self.declaration(i) == id
                && row.active.is_empty()
                && row.waiting.is_empty()
                && !observers.iter().any(|(index, _)| *index == i)
            {
                return Ok(i);
            }
        }
        let i = self.mutations.len();
        self.mutations.try_reserve(1)?;
        self.observers.1[0].try_reserve(1)?;
        let reserve = i + 1 - observers.len();
        self.observers.0[0].try_reserve(reserve)?;
        self.due.grow(i)?;
        self.mutations.push(Mutation::default());
        self.observers.1[0].push((id, plan.mutations[id].then));
        Ok(i)
    }

    fn staged<'r>(
        &self,
        rows: &'r mut BTreeMap<usize, Mutation<F>>,
        index: usize,
    ) -> &'r mut Mutation<F> {
        rows.entry(index)
            .or_insert_with(|| self.mutations[index].clone())
    }

    /// A message names the connection that is open when the action sends it. If that one ends
    /// while the message waits in a queue, the message must not reach the next one.
    #[cfg(any(not(exact_core_product), exact_socket_streams))]
    fn address(&self, mut request: HttpRequest) -> HttpRequest {
        if request.method == "socket" {
            let mut owners = self.resources.iter().filter(|r| r.source == request.url);
            if let Some(SampleKind::Socket(id)) = owners.next().map(|r| r.sample.get()) {
                request.url = alloc::string::ToString::to_string(&id);
            }
        }
        request
    }

    fn refresh_count(&self, resource: usize) -> usize {
        #[cfg(all(test, debug_assertions))]
        self.refresh_reads.set(self.refresh_reads.get() + 1);
        self.refresh_writers[resource]
    }

    #[cfg(any(not(exact_core_product), exact_push_wakes))]
    pub(super) fn wake_root(&self, seq: u64) -> u64 {
        self.reply_roots
            .as_ref()
            .and_then(|roots| roots.get(&seq))
            .copied()
            .unwrap_or(seq)
    }

    // A send can end without a handler. Drop its delivery when the reply lands,
    // and carry the original delivery across any sends the handler started.
    #[cfg(any(not(exact_core_product), exact_push_wakes))]
    pub(super) fn update_wakes(&mut self, handler: Option<(u64, u64)>) {
        let (root, before) = handler.unwrap_or((0, self.sent));
        if self.sent == before && self.reply_roots.is_none() {
            return;
        }
        let live = self.mutations.iter().flat_map(|row| row.outstanding());
        let roots: BTreeMap<_, _> = live
            .filter_map(|seq| {
                let origin = if seq > before {
                    root
                } else {
                    *self.reply_roots.as_ref()?.get(&seq)?
                };
                Some((seq, origin))
            })
            .collect();
        self.reply_roots = (!roots.is_empty()).then(|| Box::new(roots));
    }

    pub(crate) fn finish_follow(&mut self, index: usize, now: f64) {
        let row = &mut self.mutations[index];
        if let Some(queue) = row.completions.0.first_mut().filter(|q| !q.is_empty()) {
            queue.pop_front();
            let more = !queue.is_empty();
            row.compact_idle();
            self.set_follow(index, more, now);
        }
        if OWNERS != 0 && !self.mutations[index].needs_observer() {
            self.observers.remove(index);
        }
    }

    pub(crate) fn install_row(&mut self, index: usize, mut row: Mutation<F>, now: f64) {
        row.compact_idle();
        let desired = if row.follow {
            Some(match row.front() {
                Some(c) => Due::Completion(index, c.action),
                None => match self.extra(index) {
                    Some((_, Some(id))) => Due::Completion(index, id),
                    _ => Due::Then(index),
                },
            })
        } else if row.active.is_empty() && !row.waiting.is_empty() {
            Some(Due::Queue(index))
        } else {
            None
        };
        let old = row.armed;
        if old.map(|(_, work)| work) != desired {
            row.armed = desired.map(|work| (now.max(0.).to_bits(), work));
            if !row.deferred {
                self.due.set(index, row.armed);
            }
        }
        self.mutations[index] = row;
    }

    /// Remove every old writer before settlement can release a queue head. The normal
    /// failure path publishes status, keys and refreshes together on the next turn.
    #[cfg(exact_fenced_sends)]
    pub(super) fn withdraw_sends(
        &mut self,
        plan: &Plan,
        door: &mut exact_core::door::CompletionDoor,
    ) -> Vec<usize> {
        let mut handlers = Vec::new();
        let mut sends = Vec::new();
        for (index, row) in self.mutations.iter_mut().enumerate() {
            if row.follow {
                let count = row.completions.0.first().map_or(0, VecDeque::len);
                handlers.extend(core::iter::repeat_n(index, count.max(1)));
            }
            if row.active.is_empty() && row.waiting.is_empty() {
                continue;
            }
            for (cap, id) in row.active.drain(..) {
                let (_, target) = self.live.remove(&cap.ticket).expect("active send");
                let _ = door.cancel(cap.record);
                self.retired.insert(cap.ticket);
                self.cancelled.push(cap.ticket);
                self.events.cancelled.push(cap.ticket);
                let sent = !self.http.iter().any(|work| work.capability == cap);
                sends.push((id.seq, target, sent));
            }
            for pending in row.waiting.drain(..) {
                let target = Target::Mutation {
                    index,
                    source: pending.source,
                    fetch: pending.fetch,
                };
                sends.push((pending.id.seq, target, false));
            }
            if matches!(row.armed, Some((_, Due::Queue(_)))) {
                row.armed = None;
                self.due.set(index, None);
            }
            row.deferred = false;
        }
        self.http
            .retain(|w| self.live.contains_key(&w.capability.ticket));
        self.issued
            .retain(|w| self.live.contains_key(&w.capability.ticket));
        if sends.is_empty() {
            // Nothing can overtake the armed handlers. They keep their own turns.
            return Vec::new();
        }
        sends.sort_unstable_by_key(|s| s.0);
        for (seq, target, sent) in sends {
            let Target::Mutation {
                index,
                source,
                fetch,
            } = target
            else {
                unreachable!()
            };
            let failure = if plan.str(source) == exact_plan::SHARE_SEND {
                Failure::retired()
            } else {
                if seq != DETACHED && plan.failure_action(self.declaration(index)).is_some() {
                    handlers.push(index);
                }
                let code = match fetch {
                    None => "error",
                    Some(i) if plan.str(plan.fetches[i].method) == "socket" => "error",
                    Some(_) if sent => "unknown",
                    Some(_) => "offline",
                };
                Failure::new(code, "Login changed", "")
            };
            self.pending_failures.push((target, seq, failure));
        }
        handlers
    }

    pub fn mutations(
        &self,
        plan: &Plan,
        sends: Vec<Send>,
        assigned: Vec<usize>,
        writes: &mut Vec<(SlotsId, Value)>,
        head: Option<usize>,
        landed: Option<(Capability, Answer)>,
    ) -> Result<MutationChanges<F>, CoreFault> {
        let mut rows = BTreeMap::new();
        let mut result = MutationChanges {
            sent: self.sent,
            ..MutationChanges::default()
        };
        for &(target, seq, ref cause) in &self.pending_failures {
            let Target::Mutation { index, .. } = target else {
                continue;
            };
            result.adjust_refreshes(self, plan, index, -1, Some(false))?;
            let candidate = self.staged(&mut rows, index);
            candidate.conclude::<OWNERS>(plan, self.declaration(index), seq, Err(cause.clone()));
            #[cfg(exact_live_reads)]
            {
                result.ended |= reaches_server(Some(target));
            }
        }
        if let Some((cap, value)) = landed {
            let Some(Target::Mutation { index, .. }) = self.target(cap) else {
                return Err(CoreFault::InvalidPlan);
            };
            let row = &plan.mutations[self.declaration(index)];
            let candidate = self.staged(&mut rows, index);
            let seq = candidate.take_sequence(cap).ok_or(CoreFault::InvalidPlan)?;
            #[cfg(exact_live_reads)]
            {
                result.ended |= reaches_server(self.target(cap));
            }
            result.adjust_refreshes(self, plan, index, -1, Some(value.is_ok()))?;
            let answer = value.as_ref().map_err(Clone::clone);
            if candidate.conclude::<OWNERS>(plan, self.declaration(index), seq, answer) {
                result.value = value.ok().map(|value| (row.slot, Value::some(value)));
            }
        }
        if let Some(index) = head {
            let candidate = self.staged(&mut rows, index);
            let next = candidate
                .waiting
                .pop_front()
                .ok_or(CoreFault::InvalidPlan)?;
            let pending = Rc::unwrap_or_clone(next);
            result.start(self, plan, index, candidate, pending, false)?;
        }
        for Send {
            index,
            source,
            args,
            #[cfg(exact_kept_mutations)]
            kept_reply,
            #[cfg(exact_send_keys)]
            key,
            ..
        } in sends
        {
            let row = &plan.mutations[self.declaration(index)];
            let fetch = self.fetch_by_source.get(&source.0).copied();
            #[cfg(exact_kept_mutations)]
            let fetch = if kept_reply { None } else { fetch };
            #[cfg(exact_kept_mutations)]
            let synthetic = kept_reply;
            #[cfg(not(exact_kept_mutations))]
            let synthetic = false;
            let work = if let Some(fetch) = fetch {
                let link = self.fetch_link.ok_or(CoreFault::InvalidPlan)?;
                let decl = &plan.fetches[fetch];
                if args.len() != plan.sources[decl.source.0 as usize].params.len as usize {
                    return Err(CoreFault::InvalidPlan);
                }
                #[cfg(not(exact_core_no_std))]
                let seal = self.account_seal();
                #[cfg(exact_core_no_std)]
                let seal = None;
                #[cfg(any(not(exact_core_product), exact_socket_streams))]
                let address = |request| self.address(request);
                #[cfg(not(any(not(exact_core_product), exact_socket_streams)))]
                let address = |request| request;
                (link.request)(plan, decl, &args, seal)
                    .map(address)
                    .map(|request| {
                        Work::Http(HttpWork {
                            target: plan.str(row.name).into(),
                            request,
                            forced: false,
                            cacheable: false,
                            picture: None,
                            #[cfg(exact_timeouts)]
                            timeout: plan.request_timeout(decl.source),
                        })
                    })
            } else if CALLS || synthetic {
                Ok(host_call(plan.str(row.name), plan.str(source), args))
            } else {
                return Err(CoreFault::InvalidPlan);
            };
            let candidate = self.staged(&mut rows, index);
            let staged = result.opening.get(&index).copied().unwrap_or(0);
            let completed = candidate.completions.0.first().map_or(0, VecDeque::len);
            if OWNERS != 0 && plan.mutation_status(self.declaration(index)).is_some() {
                // A detached write continues to occupy its declaration's budget.
                let id = self.declaration(index);
                let other: usize = core::iter::once(id)
                    .chain(plan.mutations.len()..self.mutations.len())
                    .filter(|&i| i != index && self.declaration(i) == id)
                    .map(|i| self.mutations[i].active.len() + self.mutations[i].waiting.len())
                    .sum();
                let replace = row.mode == MutationMode::Newest
                    && (candidate.observed::<OWNERS>() || staged > 0);
                if !replace
                    && other + candidate.active.len() + candidate.waiting.len() + staged
                        >= OUTSTANDING
                {
                    return Err(CoreFault::SendsWaiting);
                }
            }
            if completed >= OUTSTANDING {
                return Err(CoreFault::SendsWaiting);
            }
            result.sent = result
                .sent
                .checked_add(1)
                .ok_or(CoreFault::ResourceExhausted)?;
            #[cfg(exact_send_keys)]
            candidate.keys.extend(key.map(|key| (result.sent, key)));
            let pending = Pending {
                source,
                fetch,
                work,
                id: SendId::new(result.sent),
            };
            let mut delta = 1;
            match row.mode {
                MutationMode::Queue
                    if candidate.follow
                        || staged > 0
                        || !candidate.active.is_empty()
                        || !candidate.waiting.is_empty() =>
                {
                    if candidate.waiting.len() >= OUTSTANDING {
                        return Err(CoreFault::SendsWaiting);
                    }
                    candidate.waiting.push_back(Rc::new(pending));
                    result.adjust_refreshes(self, plan, index, delta, None)?;
                    continue;
                }
                MutationMode::Parallel
                    if completed + candidate.active.len() + staged >= OUTSTANDING =>
                {
                    return Err(CoreFault::SendsWaiting);
                }
                MutationMode::Newest => {
                    let old = candidate.withdraw::<OWNERS>();
                    if old.is_some() || staged > 0 {
                        delta -= 1;
                    }
                    if OWNERS != 0 && candidate.active.len() >= OUTSTANDING {
                        return Err(CoreFault::SendsWaiting);
                    }
                    result.drops.extend(old);
                }
                _ => {}
            }
            result.adjust_refreshes(self, plan, index, delta, None)?;
            result.start(self, plan, index, candidate, pending, synthetic)?;
        }
        // The server may have taken a send that was in flight before this turn, so its
        // cancellation refreshes. A send of this turn never left and only stops counting.
        // Those stop first, so that the last cancellation finds no writer.
        let mut cancelled = Vec::new();
        for index in assigned {
            let row = self.staged(&mut rows, index);
            // The front stays reserved while its handler runs. Clearing it
            // acknowledges only that failure, even through a helper action.
            if let Some(c) = row.front().filter(|c| !row.follow && c.failed) {
                let slot = plan.mutations[self.declaration(index)].slot;
                let before = writes.len();
                writes.retain(|(id, value)| !(*id == slot && *value == Value::NONE));
                if writes.len() != before {
                    if c.seq == row.concluded {
                        row.failure = None;
                    }
                    continue;
                }
            }
            row.failure = None;
            if plan.mutations[self.declaration(index)].mode == MutationMode::Newest {
                let old = row.withdraw::<OWNERS>();
                if result.opening.remove(&index).is_some() || old.is_some() {
                    let refreshes = plan.mutations[self.declaration(index)].refreshes.len > 0;
                    if refreshes && self.mutations[index].observed::<OWNERS>() {
                        cancelled.push(index);
                    } else {
                        result.adjust_refreshes(self, plan, index, -1, None)?;
                    }
                }
                result.drops.extend(old);
            }
        }
        for index in cancelled {
            result.adjust_refreshes(self, plan, index, -1, Some(false))?;
        }
        result.rows = rows;
        Ok(result)
    }

    pub(crate) fn prepare_mutations(
        &mut self,
        plan: &Plan,
        turn: &mut Turn<'_>,
        mut changes: MutationChanges<F>,
        prepared: &mut Prepared<F>,
    ) -> Result<(), CoreFault> {
        prepared
            .cancelled
            .try_reserve(changes.drops.len() + changes.opens.len())?;
        prepared.sends.try_reserve(changes.opens.len())?;
        #[cfg(exact_live_reads)]
        {
            let sent = changes.opens.iter().any(|(_, p)| p.fetch.is_some());
            let withdrawn = |cap: &Capability| reaches_server(self.target(*cap));
            let settled = changes.ended || !sent && changes.drops.iter().any(withdrawn);
            prepared.write_settled = (sent || settled).then_some(settled);
        }
        for cap in changes.drops {
            prepared.retire(turn, cap)?;
        }
        for (index, pending) in changes.opens {
            let work = pending.work.map_err(|_| CoreFault::InvalidPlan)?;
            let candidate = changes.rows.get_mut(&index).ok_or(CoreFault::InvalidPlan)?;
            if plan.mutations[self.declaration(index)].mode == MutationMode::Newest {
                if let Some(old) = candidate.withdraw::<OWNERS>() {
                    prepared.retire(turn, old)?;
                }
            }
            let capability = prepared.issue(turn)?;
            // Assigning a newest slot withdraws its pending opens.
            if (OWNERS != 0 && pending.id.seq == DETACHED) || changes.opening.contains_key(&index) {
                candidate.active.push((capability, pending.id));
            } else {
                prepared.retire(turn, capability)?;
            }
            let target = Target::Mutation {
                source: pending.source,
                index,
                fetch: pending.fetch,
            };
            prepared.sends.push((capability, target, work));
        }
        prepared.cancelled.small_sort();
        prepared.mutations = changes.rows;
        prepared.refresh_writers = changes.refresh_writers;
        prepared.sent = changes.sent.max(prepared.sent);
        Ok(())
    }
}

impl<const F: usize> MutationChanges<F> {
    /// A send starts: it is released, or, when its request cannot be assembled, it is a
    /// writer that ends failed in this turn, as a failed reply would end it.
    fn start<
        const S: bool,
        const C: bool,
        const M: bool,
        const P: bool,
        const W: usize,
        const OWNERS: usize,
    >(
        &mut self,
        data: &Data<S, C, M, P, F, W, OWNERS>,
        plan: &Plan,
        index: usize,
        candidate: &mut Mutation<F>,
        pending: Pending,
        kept_reply: bool,
    ) -> Result<(), CoreFault> {
        let cause = match &pending.work {
            Ok(_) => {
                if OWNERS == 0 || pending.id.seq != DETACHED {
                    // A kept send cleared its failure when it created the operation.
                    // Reserving its reply can come after a different write was refused.
                    if !kept_reply {
                        candidate.failure = None;
                    }
                    *self.opening.entry(index).or_default() += 1;
                }
                self.opens.push((index, pending));
                return Ok(());
            }
            Err(cause) => cause.clone(),
        };
        candidate.conclude::<OWNERS>(plan, data.declaration(index), pending.id.seq, Err(cause));
        self.adjust_refreshes(data, plan, index, -1, Some(false))
    }
}

#[cfg(all(test, debug_assertions))]
mod tests;
