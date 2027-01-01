//! Only one page at a time awaits a first answer. Each answered page can
//! keep its own subscription until its cursor leaves the chain (LLP 1262).
use super::*;
use core::any::Any;
use core::cell::{OnceCell, RefCell};
use members::Parameters;

pub mod projection;
#[cfg(test)]
mod tests;

pub(super) fn cell(slots: usize, resources: usize, ordinal: usize, part: ResourcePart) -> usize {
    slots + resources * 4 + ordinal * PAGE_CELLS + (part as usize - 4)
}

impl Resource {
    pub(super) fn pages(&self) -> Option<&Pages> {
        self.family.as_deref()?.downcast_ref()
    }
}

pub(super) struct Pages {
    pub ordinal: usize,
    max: usize,
    cursor_ty: TypesId,
    query: Vec<Step>,
    next: Vec<Step>,
    state: State,
    chunks: Vec<Value>,
    pub(super) aggregate: OnceCell<Value>,
    // Charge release of an old materialized list to the next full read.
    previous: RefCell<Option<Value>>,
    pub projection: projection::Cache,
}

#[derive(Clone, Default)]
struct State {
    query: Option<Value>,
    generation: u64,
    committed: Option<Continuation>,
    pending: Option<Request>,
    /// A later page was asked for before or during the refresh in flight. Its request waits
    /// for the new first page.
    more: bool,
    // An ordinary chain has only one request that can fail.
    single_failure: Option<(bool, Failure)>,
    streams: Option<Box<Streams>>,
}

#[derive(Clone, Default)]
struct Streams {
    // One slot per requested page, including a page still waiting for its first answer.
    // A retry keeps the last cursor. A replacement clears it to reload the suffix.
    next: Vec<Option<Value>>,
    readers: BTreeMap<u64, Reader>,
    failures: BTreeMap<usize, (Request, Failure)>,
    // The suffix is still visible, but its next request follows a new cursor.
    follow: Option<Request>,
}

#[derive(Clone)]
struct Continuation {
    generation: u64,
    next: Value,
}

#[derive(Clone)]
struct Request {
    generation: u64,
    index: usize,
    cursor: Value,
}

#[derive(Clone)]
struct Reader {
    cap: Capability,
    request: Request,
    sequence: u64,
    lossless: bool,
}

/// An append carries only the new page. Replacing an earlier page needs
/// a new projection of the retained chunks, even when the lengths match.
#[derive(Clone)]
enum Delta {
    Keep,
    Clear,
    Replace {
        chunks: Vec<Value>,
        costs: projection::Costs,
    },
    Put {
        index: usize,
        page: Value,
        costs: projection::Costs,
    },
}

pub(super) struct Change {
    state: State,
    delta: Delta,
    has_more: bool,
    capped: bool,
    spent: Option<u64>,
    projections: RefCell<BTreeMap<usize, Value>>,
    aggregate: OnceCell<Value>,
    request: Option<Question>,
    replacement: Option<Vec<Value>>,
}

impl State {
    fn pending(&self, head: bool) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|r| (r.index == 0) == head)
            || !head && (self.more || self.following())
    }

    fn continuation(&self) -> Option<&Value> {
        let next = &self.committed.as_ref()?.next;
        matches!(next, Value::Option(Some(_))).then_some(next)
    }

    fn following(&self) -> bool {
        self.streams.as_ref().is_some_and(|s| s.follow.is_some())
    }

    fn failed(&self) -> bool {
        self.single_failure.is_some()
            || self
                .streams
                .as_ref()
                .is_some_and(|s| !s.failures.is_empty())
    }

    fn failure(&self, head: bool) -> Option<&Failure> {
        let Some(streams) = &self.streams else {
            let (at_head, cause) = self.single_failure.as_ref()?;
            return (*at_head == head).then_some(cause);
        };
        let (_, cause) = if head {
            streams.failures.get(&0)?
        } else {
            streams.failures.range(1..).next()?.1
        };
        Some(cause)
    }

    fn fail(&mut self, request: Request, mut cause: Failure) {
        self.more = false;
        let Some(streams) = &mut self.streams else {
            self.single_failure = Some((request.index == 0, cause));
            return;
        };
        if let Cause::Report(Value::Record(fields)) = &cause.0 {
            let mut report = fields.to_vec();
            let message = cause.message().unwrap_or_default();
            report[1] = Value::str(&format!("page {}: {message}", request.index + 1));
            cause.0 = Cause::Report(Value::record(report));
        }
        streams.failures.insert(request.index, (request, cause));
    }
}

impl Change {
    pub(super) fn cause(&self) -> Option<&Failure> {
        self.state.failure(true)
    }
    fn question(self) -> Question {
        Question::Pages(ListChange {
            pending: self.state.pending(true),
            failed: self.state.failure(true).is_some(),
            current: self.state.committed.is_some(),
            changed: !matches!(self.delta, Delta::Keep),
            payload: Box::new(self),
        })
    }
}

impl Question {
    fn page_change(&self) -> Option<&Change> {
        match self {
            Self::Pages(update) => update.get(),
            _ => None,
        }
    }

    /// Tail graph cells follow ResourcePart order.
    pub fn page_flags(&self) -> Option<[Value; PAGE_CELLS]> {
        let change = self.page_change()?;
        let state = &change.state;
        Some([
            Value::Bool(change.has_more),
            Value::Bool(change.capped),
            Value::Bool(state.pending(false)),
            Value::Bool(state.failure(false).is_some()),
            Failure::option(state.failure(false)),
        ])
    }

    /// A tail landing preserves every previous page and row. A new head
    /// replaces the list, so only a tail exposes an incremental projection.
    pub fn appended_page(&self) -> Option<(usize, &Value)> {
        match &self.page_change()?.delta {
            Delta::Put { index, page, .. } if *index > 0 => Some((*index, page)),
            _ => None,
        }
    }
}

impl Pages {
    pub(super) fn new(
        plan: &Plan,
        row: &exact_plan::ResourcePagesRow,
        lower: Lower,
        ordinal: usize,
        views: BTreeMap<usize, projection::View>,
    ) -> Result<Self, String> {
        Ok(Self {
            ordinal,
            max: row.max_pages as usize,
            cursor_ty: row.cursor_ty,
            query: lower(&plan.code_at(row.query_key_expr))?,
            next: lower(&plan.code_at(row.next_expr))?,
            state: State::default(),
            chunks: Vec::new(),
            aggregate: OnceCell::new(),
            previous: RefCell::new(None),
            projection: projection::Cache::new(views),
        })
    }

    pub(super) fn has_readers(&self) -> bool {
        self.state
            .streams
            .as_ref()
            .is_some_and(|s| !s.readers.is_empty())
    }

    pub(super) fn reader(&self, cap: Capability) -> Option<(u64, bool)> {
        let reader = self.state.streams.as_ref()?.readers.get(&cap.ticket)?;
        Some((reader.sequence, reader.lossless))
    }

    pub(super) fn open(&mut self, cap: Capability, lossless: bool) -> bool {
        let Some(request) = self.state.pending.clone() else {
            return false;
        };
        let streams = self.state.streams.get_or_insert_with(|| {
            Box::new(Streams {
                next: vec![None; request.index + 1],
                ..Streams::default()
            })
        });
        streams.readers.insert(
            cap.ticket,
            Reader {
                cap,
                request,
                sequence: 0,
                lossless,
            },
        );
        true
    }

    pub(super) fn finish(&mut self, cap: Capability) {
        if let Some(streams) = &mut self.state.streams {
            streams.readers.remove(&cap.ticket);
        }
    }

    pub(super) fn remaining(&self) -> (u64, usize) {
        let request = self.state.pending.as_ref().expect("live page request");
        if request.index < self.chunks.len() {
            return exact_core_eval::ValueSize::container().remaining();
        }
        self.projection.prefix_size(request.index).remaining()
    }

    pub(super) fn current(&self) -> bool {
        self.state.committed.is_some()
    }

    fn count(&self, delta: &Delta) -> usize {
        match delta {
            Delta::Keep => self.chunks.len(),
            Delta::Clear => 0,
            Delta::Replace { chunks, .. } => chunks.len(),
            Delta::Put { index, .. } => index + 1,
        }
    }

    fn stage(&self, mut state: State, delta: Delta, spent: Option<u64>) -> Change {
        let count = self.count(&delta);
        let more = state.continuation().is_some();
        state.more &= more && count < self.max;
        Change {
            has_more: more && count < self.max,
            capped: more && count == self.max,
            state,
            delta,
            spent,
            projections: RefCell::default(),
            aggregate: OnceCell::new(),
            request: None,
            replacement: None,
        }
    }

    pub(super) fn ask(
        &self,
        resource: &Resource,
        plan: &Plan,
        run: Run,
        scope: &mut dyn Scope,
        demand: Demand,
        prior: Option<&Question>,
        seal: Option<&str>,
    ) -> Result<Option<Question>, Trap> {
        let prior = prior.and_then(Question::page_change);
        let current = prior.map_or(&self.state, |change| &change.state);
        let spent = prior.and_then(|change| change.spent);
        let open = match &resource.gate {
            None => true,
            Some(gate) => match run(gate, plan, scope).map_err(|t| t.asking(QuestionSite::Gate))? {
                Value::Bool(open) => open,
                _ => return Err(Trap::Malformed { pc: 0 }.asking(QuestionSite::Gate)),
            },
        };
        let key = if open {
            let key = run(&self.query, plan, scope).map_err(|t| t.asking(QuestionSite::PageKey))?;
            if !matches!(key, Value::List(_)) {
                return Err(Trap::Malformed { pc: 0 }.asking(QuestionSite::PageKey));
            }
            Some(key)
        } else {
            None
        };
        // Record a closed gate on boot so reopening bypasses the HTTP cache.
        let reset = demand == Demand::Restart
            || current.generation == 0
            || match (&current.query, &key) {
                (Some(old), Some(new)) => !exact_core_eval::equivalent(old, new),
                (None, None) => false,
                _ => true,
            };
        let retry = matches!(demand, Demand::Retry | Demand::MoreOrRetry)
            && !reset
            && current.pending.is_none()
            && current.failed();
        let more = matches!(demand, Demand::More | Demand::MoreOrRetry)
            || current.more && current.pending.is_none();
        let head = reset
            || matches!(demand, Demand::Refresh)
            || retry && matches!(current.single_failure, Some((true, _)));
        let index = prior.map_or(self.chunks.len(), |change| self.count(&change.delta));
        if !head
            && (!current.following() || current.pending.is_some())
            && !retry
            && (!open
                || current.pending.is_some()
                || current.failed()
                || index >= self.max
                || !more
                || current.continuation().is_none())
        {
            if !(more && open && current.pending(true) && !current.more) {
                return Ok(None);
            }
            let mut state = current.clone();
            state.more = true;
            let draft = self.stage(state, Delta::Keep, spent);
            return Ok(draft.state.more.then(|| draft.question()));
        }
        let mut state = if reset {
            State {
                query: key,
                generation: current.generation,
                ..State::default()
            }
        } else {
            current.clone()
        };
        // A simultaneous reply is already visible to this turn's readers.
        // A reset must clear it, and a refresh must retain it.
        let delta = if reset && (!self.chunks.is_empty() || current.committed.is_some()) {
            Delta::Clear
        } else {
            prior.map_or(Delta::Keep, |change| change.delta.clone())
        };
        let request = if head {
            state.generation = state
                .generation
                .checked_add(1)
                .ok_or(Trap::Malformed { pc: 0 })?;
            if !open {
                return Ok(reset.then(|| self.stage(state, delta, spent).question()));
            }
            state.streams = None;
            state.single_failure = None;
            state.more = current.pending(false);
            Request {
                generation: state.generation,
                index: 0,
                cursor: Value::NONE,
            }
        } else if let Some(follow) = state.streams.as_mut().and_then(|s| s.follow.take()) {
            follow
        } else if let Some(streams) = state.streams.as_mut().filter(|_| retry) {
            let (_, (failed, _)) = streams.failures.pop_first().unwrap();
            failed
        } else {
            state.single_failure = None;
            if let Some(streams) = &mut state.streams {
                streams.next.push(None);
            }
            let cursor = state.continuation().cloned().unwrap();
            state.more = false;
            Request {
                generation: state.committed.as_ref().unwrap().generation,
                index,
                cursor,
            }
        };
        let args = resource.arguments(
            plan,
            run,
            &mut Parameters(scope, core::slice::from_ref(&request.cursor)),
        )?;
        let forced =
            resource.held.closed || retry || matches!(demand, Demand::Refresh | Demand::Restart);
        let mut draft = self.stage(state, delta, spent);
        // Even an identical HTTP request belongs to a new generation.
        let ask = resource.request(plan, args, None, forced, false, seal);
        if let Question::Rejected { cause, .. } = &ask {
            draft.state.pending = None;
            draft.state.fail(request, cause.clone());
        } else {
            draft.state.pending = Some(request);
        }
        draft.request = Some(ask);
        Ok(Some(draft.question()))
    }

    pub(super) fn answer(
        &self,
        plan: &Plan,
        run: Run,
        scope: &mut dyn Scope,
        answer: Answer,
        ticket: u64,
        sample: bool,
    ) -> Result<Question, Trap> {
        let mut state = self.state.clone();
        let reader = state
            .streams
            .as_mut()
            .and_then(|s| s.readers.remove(&ticket));
        if sample && reader.is_none() {
            return Err(Trap::Malformed { pc: 0 });
        }
        let request = if let Some(r) = reader.as_ref().filter(|r| r.sequence > 0) {
            r.request.clone()
        } else {
            state.pending.take().ok_or(Trap::Malformed { pc: 0 })?
        };
        if request.generation != state.generation || request.index > self.chunks.len() {
            return Err(Trap::Malformed { pc: 0 });
        }
        let index = request.index;
        let replace = state
            .streams
            .as_ref()
            .is_some_and(|s| s.next[index].is_some() || index > 0 && index < self.chunks.len());
        let delta = match answer {
            Err(Failure(Cause::PageLimit, _)) => return Err(Trap::ValueTooLarge { pc: 0 }),
            Err(cause) => {
                state.fail(request, cause);
                Delta::Keep
            }
            Ok(page) => {
                let mut size = self.projection.prefix_size(if replace { 0 } else { index });
                if replace {
                    for retained in &self.chunks[..index] {
                        size.add_value(retained, 0)?;
                    }
                }
                size.add_value(&page, 0)?;
                let params = [page.clone(), request.cursor.clone()];
                let next = run(&self.next, plan, &mut Parameters(scope, &params))
                    .map_err(|t| t.asking(QuestionSite::Continuation))?;
                match &next {
                    Value::Option(None) => {}
                    Value::Option(Some(token))
                        if token.conforms(plan, self.cursor_ty) && finite(token) => {}
                    _ => return Err(Trap::Malformed { pc: 0 }),
                }
                if request.index != 0 && next == request.cursor {
                    state.fail(
                        request,
                        Failure::new("pagination", "non-advancing pagination cursor", ""),
                    );
                    Delta::Keep
                } else {
                    if let Some(streams) = &mut state.streams {
                        if let Some(mut reader) = reader.filter(|_| sample) {
                            reader.sequence += 1;
                            streams.readers.insert(ticket, reader);
                        }
                    }
                    if replace {
                        self.replace(&mut state, index, page, next)?
                    } else {
                        if let Some(streams) = &mut state.streams {
                            streams.next[index] = Some(next.clone());
                        }
                        let costs = self.projection.project(&page, index, size)?;
                        state.committed = Some(Continuation {
                            generation: request.generation,
                            next,
                        });
                        Delta::Put { index, page, costs }
                    }
                }
            }
        };
        Ok(self
            .stage(state, delta, (!sample).then_some(ticket))
            .question())
    }

    fn replace(
        &self,
        state: &mut State,
        index: usize,
        page: Value,
        next: Value,
    ) -> Result<Delta, Trap> {
        let streams = state.streams.as_mut().unwrap();
        let previous = streams.next[index].replace(next.clone());
        let mut chunks = self.chunks.clone();
        chunks[index] = page;
        if index + 1 < streams.next.len() && previous.as_ref() != Some(&next) {
            streams.readers.retain(|_, r| r.request.index <= index);
            streams.failures.retain(|i, _| *i <= index);
            if state.pending.as_ref().is_some_and(|p| p.index > index) {
                state.pending = None;
            }
            if next == Value::NONE {
                streams.follow = None;
                streams.next.truncate(index + 1);
                chunks.truncate(index + 1);
            } else {
                streams.next[index + 1..].fill(None);
                streams.follow = Some(Request {
                    generation: state.generation,
                    index: index + 1,
                    cursor: next.clone(),
                });
            }
        }
        if index + 1 == chunks.len() {
            state.committed = Some(Continuation {
                generation: state.generation,
                next,
            });
        }
        let costs = self.projection.rebuild(&chunks)?;
        Ok(Delta::Replace { chunks, costs })
    }

    pub(super) fn aggregate<'a>(&'a self, question: Option<&'a Question>) -> &'a Value {
        if let Some(change) = question.and_then(Question::page_change) {
            if !matches!(change.delta, Delta::Keep) {
                return change.aggregate.get_or_init(|| {
                    self.previous.borrow_mut().take();
                    match &change.delta {
                        Delta::Clear => Value::list(Vec::new()),
                        Delta::Replace { chunks, .. } => Value::list(chunks.clone()),
                        Delta::Put { index, page, .. } => {
                            let mut pages = Vec::with_capacity(*index + 1);
                            pages.extend_from_slice(&self.chunks[..*index]);
                            pages.push(page.clone());
                            Value::list(pages)
                        }
                        Delta::Keep => unreachable!(),
                    }
                });
            }
        }
        self.aggregate.get_or_init(|| {
            self.previous.borrow_mut().take();
            Value::list(self.chunks.clone())
        })
    }

    #[cfg(not(exact_core_no_std))]
    pub(super) fn canonical_encode(&self, omit_cached: bool, out: &mut Vec<u8>) {
        let state = &self.state;
        out.push(u8::from(state.pending(true)));
        out.push(u8::from(state.pending(false)));
        if !omit_cached {
            let next = state
                .committed
                .as_ref()
                .map_or(Value::NONE, |c| c.next.clone());
            for value in [
                state.query.clone().unwrap_or(Value::NONE),
                self.aggregate(None).clone(),
                next,
                Failure::option(state.failure(true)),
                Failure::option(state.failure(false)),
            ] {
                push_bytes(out, &value.to_bytes());
            }
        }
    }
}

pub(super) fn pages_mut(resource: &mut Resource) -> Option<&mut Pages> {
    resource.family.as_deref_mut()?.downcast_mut::<Pages>()
}

pub(super) fn prepare<const F: usize>(
    index: usize,
    resource: &mut Resource,
    update: Box<dyn Any>,
    prepared: &mut Prepared<F>,
    turn: &mut Turn<'_>,
) -> Result<Option<(Question, bool)>, CoreFault> {
    let mut change = update
        .downcast::<Change>()
        .map_err(|_| CoreFault::InvalidPlan)?;
    if let Delta::Put { index, .. } = change.delta {
        let chunks = &mut pages_mut(resource).ok_or(CoreFault::InvalidPlan)?.chunks;
        if index == 0 && chunks.capacity() > 8 {
            let mut replacement = Vec::new();
            replacement.try_reserve_exact(1)?;
            change.replacement = Some(replacement);
        } else if index == chunks.len() {
            chunks.try_reserve(1)?;
        }
    }
    let old = &resource.pages().ok_or(CoreFault::InvalidPlan)?.state;
    let mut answered = change.spent.is_some();
    if let Some(streams) = &old.streams {
        let kept = change.state.streams.as_ref();
        for (&ticket, reader) in &streams.readers {
            if change.spent == Some(ticket) {
                answered = false;
            } else if !kept.is_some_and(|s| s.readers.contains_key(&ticket)) {
                prepared.retire(turn, reader.cap)?;
            }
        }
    }
    // Reuse the ordinary resource outbox so mixed page and scalar requests
    // are released in declaration order. A landing consumes its own ticket.
    let close = change.state.query.is_none()
        || !answered && change.state.pending.is_none() && resource.held.active.is_some();
    let ask = change
        .request
        .take()
        .or_else(|| close.then_some(Question::Close))
        .map(|q| (q, answered));
    prepared.lists.try_reserve(1)?;
    prepared.lists.push((index, change));
    Ok(ask)
}

pub(super) fn install(resource: &mut Resource, update: Box<dyn Any>) {
    let change = *update.downcast::<Change>().expect("prepared page change");
    #[cfg(not(exact_core_no_std))]
    {
        let head = change.state.failure(true);
        resource.held.failure = head.and_then(Failure::message).map(Into::into);
    }
    let pages = pages_mut(resource).expect("prepared pages");
    pages.state = change.state;
    if matches!(change.delta, Delta::Keep) {
        return;
    }
    let appending = matches!(change.delta, Delta::Put { index: 1.., .. });
    pages.projection.invalidate(!appending);
    pages
        .projection
        .commit_reads(change.projections.into_inner());
    if !appending {
        pages.previous.get_mut().take();
    }
    match change.delta {
        Delta::Keep => unreachable!(),
        Delta::Clear => pages.chunks = Vec::new(),
        Delta::Replace { chunks, costs } => {
            pages.chunks = chunks;
            pages.projection.install(costs);
        }
        Delta::Put { index, page, costs } => {
            if let Some(replacement) = change.replacement {
                pages.chunks = replacement;
            }
            pages.chunks.truncate(index);
            pages.chunks.push(page);
            pages.projection.install(costs);
        }
    }
    let old = pages.aggregate.take();
    if let Some(value) = change.aggregate.into_inner() {
        let _ = pages.aggregate.set(value);
    } else if appending && old.is_some() {
        *pages.previous.get_mut() = old;
    }
}
