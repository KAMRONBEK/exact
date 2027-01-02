//! Plan-selected questions and the transactional outbox carried by the core door.
#![cfg_attr(exact_core_no_std, no_std)]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(exact_core_no_std)]
pub(crate) use alloc::collections::BTreeMap as FastMap;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::{boxed::Box, format, string::String, vec, vec::Vec};
use exact_core::door::CapabilityRecord;
#[cfg(exact_live_reads)]
use exact_core::CoreVerdict;
use exact_core::SmallSort;
use exact_core::{CoreFault, Turn};
use exact_core_eval::{QuestionSite, ResourcePart, Scope, Step, Trap};
use exact_plan::{FetchesRow, Items, Plan, TypeKind, TypesId, Value};
#[cfg(not(exact_core_no_std))]
pub(crate) use std::collections::HashMap as FastMap;

#[cfg(not(exact_core_no_std))]
pub(crate) fn push_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
    out.extend_from_slice(bytes);
}

#[cfg(not(exact_core_no_std))]
pub(crate) fn push_opt_bytes(out: &mut Vec<u8>, bytes: Option<&[u8]>) {
    out.push(u8::from(bytes.is_some()));
    if let Some(bytes) = bytes {
        push_bytes(out, bytes);
    }
}

#[cfg(not(exact_core_no_std))]
pub(crate) fn push_ticket(ticket_map: &mut BTreeMap<u64, u64>, ticket: u64, out: &mut Vec<u8>) {
    let next = ticket_map.len() as u64;
    let mapped = *ticket_map.entry(ticket).or_insert(next);
    out.extend_from_slice(&mapped.to_le_bytes());
}

pub(crate) fn encode_list(args: &[Value]) -> Vec<u8> {
    let mut w = exact_plan::bytes::Writer::default();
    w.u8(6);
    w.u32(args.len() as u32);
    for v in args {
        v.encode(&mut w);
    }
    w.into_vec()
}

#[derive(Default)]
struct Retired(Vec<u64>);

impl Retired {
    fn reserve_for(&mut self, max_ticket: u64) -> Result<(), CoreFault> {
        let need = (usize::try_from(max_ticket).map_err(|_| CoreFault::OutOfBounds)? >> 6) + 1;
        Ok(self.0.try_reserve(need.saturating_sub(self.0.len()))?)
    }
    fn insert(&mut self, ticket: u64) {
        let (word, bit) = ((ticket as usize) >> 6, ticket & 63);
        if word >= self.0.len() {
            self.0.resize(word + 1, 0);
        }
        self.0[word] |= 1u64 << bit;
    }
    fn contains(&self, ticket: usize) -> bool {
        self.0
            .get(ticket >> 6)
            .is_some_and(|w| (w >> (ticket & 63)) & 1 != 0)
    }
    #[cfg(debug_assertions)]
    fn list(&self) -> Vec<usize> {
        let mut out = Vec::new();
        for (w, &(mut rem)) in self.0.iter().enumerate() {
            while rem != 0 {
                out.push((w << 6) + rem.trailing_zeros() as usize);
                rem &= rem - 1;
            }
        }
        out
    }
}

mod book;
#[cfg(exact_live_reads)]
pub mod feeds;
pub mod host_facts;
mod http;
pub mod kept;
mod link;
mod members;
mod mutations;
mod pages;
pub mod polls;
pub mod terminal_reload;
pub mod terminal_surface;
#[cfg(exact_timeouts)]
mod timeouts;
pub mod viewport;
pub use book::{Book, MutationEffects, ResourceRows};
pub use exact_core_eval::{same, Demand};
pub use http::*;
pub use link::{
    data_link, selected_link, DataLink, Lower, Members, Run, DYNAMIC, HTTP_SENDS, READS, SOURCES,
};
#[cfg(exact_shared_answers)]
pub use members::shared::Taken;
use mutations::MutationChanges;
pub use mutations::{Due, Send};
pub use pages::projection;

/// The failure value visible to Contract, with fields in declaration order. A `true` says that the
/// server refuses the answer to this person, so the resource shows its placeholder again.
#[derive(Clone, Debug)]
pub struct Failure(Cause, pub bool);

#[derive(Clone, Debug)]
enum Cause {
    Report(Value),
    PageLimit,
    Retired,
}

impl Failure {
    /// A withdrawn mutation releases its pending slot without running either handler.
    pub fn retired() -> Self {
        Self(Cause::Retired, false)
    }

    pub fn page_limit() -> Self {
        Self(Cause::PageLimit, false)
    }

    pub fn new(code: &str, message: &str, reason: &str) -> Self {
        let detail = Value::str(reason);
        let exposed = if reason.is_empty() {
            Value::str(code)
        } else {
            detail.clone()
        };
        let fields = [exposed, Value::str(message), detail];
        Self(Cause::Report(Value::Record(Items::from(fields))), false)
    }

    fn report(&self) -> Option<&Value> {
        match &self.0 {
            Cause::Report(value) => Some(value),
            Cause::Retired | Cause::PageLimit => None,
        }
    }

    pub fn unspecified() -> Self {
        Self::new("error", "it failed", "")
    }

    pub fn option(cause: Option<&Self>) -> Value {
        cause
            .and_then(Self::report)
            .cloned()
            .map_or(Value::NONE, Value::some)
    }

    /// The same failure with an empty message.
    #[cfg(not(exact_core_product))]
    pub fn without_message(self) -> Self {
        let Cause::Report(Value::Record(fields)) = &self.0 else {
            return self;
        };
        let mut fields = fields.to_vec();
        fields[1] = Value::str("");
        Self(Cause::Report(Value::record(fields)), self.1)
    }

    fn field(&self, index: usize) -> Option<&str> {
        match self.report()? {
            Value::Record(fields) => fields.get(index).and_then(Value::as_str),
            _ => None,
        }
    }

    pub fn code(&self) -> Option<&str> {
        self.field(0)
    }

    pub fn message(&self) -> Option<&str> {
        self.field(1)
    }
}

pub type Answer = Result<Value, Failure>;

/// A root binding's candidate reads and, for a computed derive, its cell and declaration.
pub struct RootReads<'a> {
    pub cells: &'a BTreeSet<usize>,
    pub derive: Option<(usize, usize)>,
    pub after_alias: bool,
}

/// Issued work's authority. Only the book issues one; its target is read from the
/// live issuing record, never from the bearer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capability {
    ticket: u64,
    record: CapabilityRecord,
}

impl Capability {
    pub fn ticket(&self) -> u64 {
        self.ticket
    }
    pub fn record(&self) -> CapabilityRecord {
        self.record
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Resource(usize),
    Member {
        family: usize,
        id: usize,
    },
    Mutation {
        index: usize,
        source: exact_plan::StrId,
        fetch: Option<usize>,
    },
}

#[derive(Clone)]
#[cfg_attr(debug_assertions, derive(Debug))]
pub struct Call {
    pub forced: bool,
    /// A `refresh` asked for it. `forced` also holds for a resource that opens again.
    pub refresh: bool,
    pub target: String,
    pub source: String,
    pub args: Vec<u8>,
}

pub struct Issued {
    pub capability: Capability,
    pub call: Call,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum SampleKind {
    #[default]
    None,
    Viewport,
    TerminalSurface,
    HostFact,
    Poll(usize),
    Account,
    Stream(u64),
    /// A call that returned an iterator or latest-value stream. Its next invocation can answer once.
    Actor(u64),
    /// A compiled every-value (lossless) stream whose samples drain immediate `change` tasks.
    LosslessActor(u64),
    /// The number of the WebSocket connection that opened last.
    #[cfg(any(not(exact_core_product), exact_socket_streams))]
    Socket(u64),
}

struct Resource {
    name: String,
    source: String,
    pub ty: TypesId,
    pub context: usize,
    pub placeholder: Value,
    baked: Option<Baked>,
    args: Box<[Box<[Step]>]>,
    gate: Option<Box<[Step]>>,
    /// A component-owned resource's second gate entry: whether its instance
    /// is mounted (LLP 1191 S4b). Read only while the gate is closed.
    mount: Option<Box<[Step]>>,
    held: Asked,
    // A keyed family or a sequential page chain, never both.
    family: Option<Box<dyn core::any::Any>>,
    pub binding: usize,
    sample: core::cell::Cell<SampleKind>,
    fetch: Option<(FetchesRow, FetchLink)>,
}
struct Baked {
    args: Items,
    bytes: exact_plan::Bytes,
    ready: core::cell::Cell<bool>,
}

#[derive(Clone, Default)]
struct Asked {
    asked: Option<Items>,
    answered: Option<Items>,
    #[cfg(not(exact_core_no_std))]
    failure: Option<Box<str>>,
    active: Option<Capability>,
    closed: bool,
    unmounted: bool,
    http: Http,
    #[cfg(exact_rereads)]
    reread: bool,
    // The ticket whose reply is `answered`.
    #[cfg(exact_shared_answers)]
    by: u64,
}

/// A session actor can answer any read with an iterator, also in a plan whose link has no calls.
const ACTORS: bool = cfg!(any(exact_data_actor, not(exact_core_product)));

impl Resource {
    fn stream<const CALLS: bool>(&self) -> Option<u64> {
        match self.sample.get() {
            SampleKind::Stream(n) if CALLS => Some(n),
            SampleKind::Actor(n) | SampleKind::LosslessActor(n) if CALLS || ACTORS => Some(n),
            _ => None,
        }
    }

    fn reset_stream(&self) {
        self.sample.set(match self.sample.get() {
            SampleKind::Actor(_) | SampleKind::LosslessActor(_) => SampleKind::None,
            SampleKind::Stream(_) => SampleKind::Stream(0),
            _ => return,
        });
    }

    fn family(&self) -> Option<&members::Family> {
        self.family.as_deref()?.downcast_ref()
    }
    fn family_mut(&mut self) -> Option<&mut members::Family> {
        self.family.as_deref_mut()?.downcast_mut()
    }
    /// Asking a question equal to the last one preserves its settled state.
    pub fn ask<const MEMBERS: bool, const PAGINATED: bool>(
        &self,
        plan: &Plan,
        run: Run,
        scope: &mut dyn Scope,
        demand: Demand,
        prior: Option<&Question>,
        sample: Option<Value>,
        seal: Option<&str>,
    ) -> Result<Option<Question>, Trap> {
        if PAGINATED {
            if let Some(pages) = self.pages() {
                return pages.ask(self, plan, run, scope, demand, prior, seal);
            }
        }
        let force = matches!(demand, Demand::Refresh | Demand::Restart);
        if let Some(family) = MEMBERS.then(|| self.family()).flatten() {
            let reply = match prior {
                Some(Question::Family(update)) => update.get::<members::Land>(),
                _ => None,
            };
            return family.ask(self, plan, run, scope, demand, reply, seal);
        }
        self.ask_one(&self.held, plan, run, scope, force, sample, seal)
    }
    fn ask_one(
        &self,
        held: &Asked,
        plan: &Plan,
        run: Run,
        scope: &mut dyn Scope,
        force: bool,
        sample: Option<Value>,
        seal: Option<&str>,
    ) -> Result<Option<Question>, Trap> {
        if let Some(gate) = self.gate.as_deref() {
            if run(gate, plan, scope).map_err(|t| t.asking(QuestionSite::Gate))?
                != Value::Bool(true)
            {
                let unmounted = self
                    .mount
                    .as_deref()
                    .map(|m| run(m, plan, scope).map_err(|t| t.asking(QuestionSite::Gate)))
                    .transpose()?
                    .is_some_and(|v| v != Value::Bool(true));
                return Ok(if unmounted || matches!(held.http, Http::Picture { .. }) {
                    (!held.unmounted).then(|| Question::Unmount(self.placeholder.clone()))
                } else {
                    (!held.closed).then_some(Question::Close)
                });
            }
        }
        let (mut stack, mut heap) = ([const { Value::Unit }; 4], Vec::new());
        let slice = self.eval_args(plan, run, scope, &mut stack, &mut heap)?;
        if let Some(value) = sample {
            return Ok((force || held.asked.is_none()).then_some(Question::Sample(value)));
        }
        if !force
            && held
                .asked
                .as_deref()
                .is_some_and(|asked| Self::unchanged(asked, slice))
        {
            return Ok(None);
        }
        let baked_hit = !force
            && held.asked.is_none()
            && self
                .baked
                .as_ref()
                .is_some_and(|b| b.args.as_slice() == slice);
        let args = take_items(self.args.len(), &mut stack, heap);
        if baked_hit {
            if let Some(value) = Value::from_bytes(plan.bytes(self.baked.as_ref().unwrap().bytes))
                .ok()
                .filter(|v| v.conforms(plan, self.ty))
            {
                return Ok(Some(Question::Baked { args, value }));
            }
        }
        Ok(Some(self.request(
            plan,
            args,
            held.http.pending(),
            force || held.closed,
            force,
            seal,
        )))
    }
    fn eval_args<'a>(
        &self,
        plan: &Plan,
        run: Run,
        scope: &mut dyn Scope,
        stack: &'a mut [Value; 4],
        heap: &'a mut Vec<Value>,
    ) -> Result<&'a [Value], Trap> {
        let dst: &mut [Value] = if self.args.len() <= 4 {
            &mut stack[..self.args.len()]
        } else {
            heap.resize(self.args.len(), Value::Unit);
            heap.as_mut_slice()
        };
        for (i, (arg, slot)) in self.args.iter().zip(dst.iter_mut()).enumerate() {
            *slot = run(arg, plan, scope).map_err(|t| t.asking(QuestionSite::Argument(i)))?;
        }
        Ok(dst)
    }
    fn unchanged(asked: &[Value], now: &[Value]) -> bool {
        // A failed read of NaN must settle, even inside a record or a list.
        asked.len() == now.len()
            && asked
                .iter()
                .zip(now)
                .all(|(a, b)| a == b || exact_core_eval::equivalent(a, b))
    }
    fn arguments(&self, plan: &Plan, run: Run, scope: &mut dyn Scope) -> Result<Items, Trap> {
        let (mut stack, mut heap) = ([const { Value::Unit }; 4], Vec::new());
        self.eval_args(plan, run, scope, &mut stack, &mut heap)?;
        Ok(take_items(self.args.len(), &mut stack, heap))
    }
    fn request(
        &self,
        plan: &Plan,
        args: Items,
        in_flight: Option<&HttpRequest>,
        forced: bool,
        refresh: bool,
        seal: Option<&str>,
    ) -> Question {
        if !args.iter().all(finite) {
            let source = exact_plan::authored_source(&self.source);
            let message = format!("{source}: source argument is not finite");
            return Question::Rejected {
                args,
                cause: Failure::new("error", &message, ""),
            };
        }
        let work = if let Some((row, fetch)) = &self.fetch {
            let request = match (fetch.request)(plan, row, &args, seal) {
                Ok(request) => request,
                Err(cause) => return Question::Rejected { args, cause },
            };
            if !forced && in_flight == Some(&request) {
                return Question::Reuse { args };
            }
            let cacheable = (request.method == "GET" && request.body.is_empty())
                || (request.method == "POST"
                    && match plan.str(row.body) {
                        "graphql" => exact_plan::launch_set::is_readonly_graphql_document(
                            plan.str(row.document),
                        ),
                        "json" => plan
                            .fetch_parts(row.params)
                            .position(|(name, _)| name == "query")
                            .and_then(|idx| args.get(idx))
                            .and_then(Value::as_str)
                            .is_some_and(exact_plan::launch_set::is_readonly_graphql_document),
                        _ => false,
                    });
            let picture = plan.answers_picture(row);
            Work::Http(HttpWork {
                target: self.name.clone(),
                request,
                forced,
                cacheable: cacheable && !picture,
                #[cfg(not(exact_picture_cache))]
                picture: picture.then(Default::default),
                #[cfg(exact_picture_cache)]
                picture: picture
                    .then(|| alloc::sync::Arc::new(http::PictureLease::new(&self.source, refresh))),
                #[cfg(exact_timeouts)]
                timeout: plan.request_timeout(row.source),
            })
        } else {
            Work::Call(Call {
                forced,
                refresh,
                target: self.name.clone(),
                source: self.source.clone(),
                args: encode_list(&args),
            })
        };
        Question::Ask {
            args,
            work,
            #[cfg(exact_shared_answers)]
            taken: None,
        }
    }

    fn decode<const PAGINATED: bool>(
        &self,
        plan: &Plan,
        body: &[u8],
        held: Option<&Value>,
    ) -> Result<Option<Value>, Failure> {
        let (row, fetch) = self.fetch.as_ref().ok_or_else(Failure::unspecified)?;
        if PAGINATED {
            if let Some(pages) = self.pages() {
                let decode = fetch.page.ok_or_else(Failure::unspecified)?;
                return decode(plan, row, self.ty, body, pages.remaining()).map(Some);
            }
        }
        Ok((fetch.reply)(plan, row, self.ty, body, held))
    }
}

fn take_items(n: usize, stack: &mut [Value; 4], heap: Vec<Value>) -> Items {
    let mut take = |i| core::mem::take(&mut stack[i]);
    match n {
        0 => Items::default(),
        1 => Items::from([take(0)]),
        2 => Items::from([take(0), take(1)]),
        3 => Items::from([take(0), take(1), take(2)]),
        4 => Items::from([take(0), take(1), take(2), take(3)]),
        _ => Items::from(heap),
    }
}

fn arguments(args: &[Value], pc: Option<usize>) -> Result<(), Trap> {
    match args.iter().position(|arg| !finite(arg)) {
        Some(argument) => Err(Trap::NonFiniteSourceArgument { pc, argument }),
        None => Ok(()),
    }
}

/// Every executor must be able to carry an argument.
pub fn finite(value: &Value) -> bool {
    match value {
        Value::Number(n) => n.is_finite(),
        Value::Option(Some(value)) => finite(value),
        Value::List(items) | Value::Record(items) => items.iter().all(finite),
        _ => true,
    }
}

/// Sparse tail cells follow all four-cell resource rows.
pub const PAGE_CELLS: usize =
    ResourcePart::FailureMore as usize + 1 - ResourcePart::HasMore as usize;

#[inline]
pub fn cell(plan: &Plan, resource: usize, part: ResourcePart) -> usize {
    if part as usize >= 4 {
        let ordinal = plan
            .resource_pages
            .binary_search_by_key(&resource, |p| p.resource.0 as usize)
            .expect("tail predicate on a paginated resource");
        return pages::cell(plan.slots.len(), plan.resources.len(), ordinal, part);
    }
    plan.slots.len() + resource * 4 + part as usize
}

/// A scalar product reads only the status bits. Each selected list implementation
/// carries its own update across the settlement boundary.
pub struct ListChange {
    pending: bool,
    failed: bool,
    current: bool,
    changed: bool,
    payload: Box<dyn core::any::Any>,
}

impl ListChange {
    fn get<T: 'static>(&self) -> Option<&T> {
        self.payload.downcast_ref()
    }
}

/// What settlement does with a resource. `Unmount` closes it because the
/// instance that owns it is unmounted: its request is retired and its value
/// is the stand-in carried here.
pub enum Question {
    Sample(Value),
    Baked {
        args: Items,
        value: Value,
    },
    Family(ListChange),
    Pages(ListChange),
    Close,
    Unmount(Value),
    Reuse {
        args: Items,
    },
    #[cfg(exact_rereads)]
    Reread(Items),
    Rejected {
        args: Items,
        cause: Failure,
    },
    Ask {
        args: Items,
        work: Work,
        /// What the view shows until the reply: the answer of another resource.
        #[cfg(exact_shared_answers)]
        taken: Option<Taken>,
    },
}

#[derive(Clone)]
#[cfg_attr(debug_assertions, derive(Debug))]
pub enum Work {
    Call(Call),
    Http(HttpWork),
}

impl Question {
    #[inline]
    pub fn pending(&self) -> bool {
        match self {
            Self::Family(update) | Self::Pages(update) => update.pending,
            #[cfg(exact_rereads)]
            Self::Reread(_) => true,
            _ => matches!(self, Self::Ask { .. } | Self::Reuse { .. }),
        }
    }
    #[inline]
    pub fn failed(&self) -> bool {
        match self {
            Self::Family(update) | Self::Pages(update) => update.failed,
            _ => matches!(self, Self::Rejected { .. }),
        }
    }
    pub fn list_changed(&self) -> bool {
        match self {
            Self::Family(update) | Self::Pages(update) => update.changed,
            _ => false,
        }
    }
}

#[derive(Default)]
pub struct Events {
    pub released: Vec<u64>,
    pub cancelled: Vec<u64>,
}

struct Samples<T, P> {
    rows: Vec<usize>,
    sample: T,
    project: P,
}

impl<T, P> Samples<T, P> {
    fn register(slot: &mut Option<Box<Self>>, index: usize, sample: T, project: P) {
        slot.get_or_insert_with(|| {
            Box::new(Self {
                rows: Vec::new(),
                sample,
                project,
            })
        })
        .rows
        .push(index);
    }
}

#[derive(Default)]
struct Data<
    const SENDS: bool = true,
    const CALLS: bool = true,
    const MEMBERS: bool = true,
    const PAGINATED: bool = false,
    const F: usize = 0,
    const W: usize = 0,
    const OWNERS: usize = 0,
> {
    writes: members::Writes<W>,
    observers: book::Observers<OWNERS>,
    pub resources: Vec<Resource>,
    viewport: Option<Box<Samples<viewport::Sample, viewport::Project>>>,
    terminal_surface: Option<Box<Samples<terminal_surface::Sample, terminal_surface::Project>>>,
    host_facts: Option<Box<Samples<host_facts::HostFacts, host_facts::Project>>>,
    polls: Option<Box<polls::Samples>>,
    #[cfg(exact_live_reads)]
    feeds: feeds::Feeds,
    #[cfg(exact_timeouts)]
    limits: timeouts::Limits,
    local_slots: usize,
    failure_readers: Vec<usize>,
    mutation_by_slot: FastMap<exact_plan::SlotsId, usize>,
    next: u64,
    member_rows: usize,
    derive_cells: core::cell::OnceCell<BTreeMap<usize, (usize, usize)>>,
    issued: Vec<Issued>,
    http: Vec<IssuedHttp>,
    cancelled: Vec<u64>,
    // Terminal cancellations must still answer late deliveries by their original identity.
    retired: Retired,
    // Each live ticket's target, read at delivery from the issuing record.
    live: FastMap<u64, (Capability, Target)>,
    pending_failures: Vec<(Target, u64, Failure)>,
    events: Events,
    mutations: Vec<mutations::Mutation<F>>,
    due: mutations::Deadlines,
    // Sends are numbered when sent, so a concluded failure orders against replies.
    sent: u64,
    #[cfg(any(not(exact_core_product), exact_push_wakes))]
    reply_roots: Option<Box<BTreeMap<u64, u64>>>,
    refresh_writers: Vec<usize>,
    #[cfg(all(test, debug_assertions))]
    refresh_reads: core::cell::Cell<usize>,
    fetch_by_source: FastMap<u32, usize>,
    fetch_link: Option<FetchLink>,
    #[cfg(not(exact_core_no_std))]
    account: Option<Box<AccountState>>,
    // Answers to earlier tickets belong to an earlier login.
    #[cfg(exact_shared_answers)]
    since: u64,
    // Whether any request has ended with a reply or a failure.
    #[cfg(exact_shared_answers)]
    heard: bool,
}

#[cfg(not(exact_core_no_std))]
struct AccountState {
    seal: String,
    cached: Option<Value>,
    activity: bool,
}

#[cfg(not(exact_core_no_std))]
impl AccountState {
    fn fresh(activity: bool) -> Self {
        use std::hash::{BuildHasher, Hasher};
        let draw = || {
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_u8(1);
            hasher.finish()
        };
        Self {
            seal: format!("{:016x}{:016x}", draw(), draw()),
            cached: None,
            activity,
        }
    }
}

/// The current request or last outcome of a mounted visit's lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisitLookup {
    Pending(Capability),
    Ready,
    Failed,
}

pub enum TicketState {
    Live,
    Consumed,
    Cancelled,
    Unknown,
}

struct PreparedQuestion {
    #[cfg(all(exact_live_reads, exact_servers))]
    changed_server: bool,
    index: usize,
    question: Question,
    cap: Option<Capability>,
    http: Http,
    // Tickets released and cancelled in this turn before `cap`, for a target refreshed again.
    early: Vec<(Capability, Work)>,
}

#[derive(Default)]
struct Prepared<const F: usize> {
    lists: Vec<(usize, Box<dyn core::any::Any>)>,
    changes: Vec<PreparedQuestion>,
    sample_args: Option<Items>,
    cancelled: Vec<u64>,
    next: u64,
    member_rows: usize,
    sent: u64,
    sends: Vec<(Capability, Target, Work)>,
    mutations: BTreeMap<usize, mutations::Mutation<F>>,
    refresh_writers: BTreeMap<usize, usize>,
    #[cfg(exact_live_reads)]
    write_settled: Option<bool>,
}

impl<const F: usize> Prepared<F> {
    fn issue(&mut self, turn: &mut Turn<'_>) -> Result<Capability, CoreFault> {
        let cap = Capability {
            ticket: self.next,
            record: turn.issue_work()?,
        };
        self.next = self
            .next
            .checked_add(1)
            .ok_or(CoreFault::ResourceExhausted)?;
        Ok(cap)
    }

    fn retire(&mut self, turn: &mut Turn<'_>, cap: Capability) -> Result<(), CoreFault> {
        let _ = usize::try_from(cap.ticket).map_err(|_| CoreFault::OutOfBounds)?;
        self.cancelled.try_reserve(1)?;
        turn.cancel_work(cap.record)?;
        self.cancelled.push(cap.ticket);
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
    #[cfg(any(exact_rereads, exact_live_reads))]
    fn reread(&self, plan: &Plan, index: usize, args: Items) -> Option<(Items, Work)> {
        #[cfg(not(exact_core_no_std))]
        let seal = self.account_seal();
        #[cfg(exact_core_no_std)]
        let seal = None;
        match self.resources[index].request(plan, args, None, true, false, seal) {
            Question::Ask { args, work, .. } => Some((args, work)),
            _ => None,
        }
    }

    /// The target of a live capability, from its issuing record.
    pub fn target(&self, cap: Capability) -> Option<Target> {
        self.live
            .get(&cap.ticket)
            .filter(|(issued, _)| *issued == cap)
            .map(|&(_, target)| target)
    }

    pub fn prepare<'a>(
        &mut self,
        plan: &Plan,
        turn: &mut Turn<'_>,
        questions: BTreeMap<usize, Question>,
        mutations: MutationChanges<F>,
        reads: &dyn Fn(usize) -> Option<RootReads<'a>>,
    ) -> Result<Prepared<F>, CoreFault> {
        let mut changes = Vec::new();
        changes.try_reserve(questions.len())?;
        let mut prepared = Prepared {
            changes,
            next: self.next,
            member_rows: self.member_rows,
            sent: self.sent,
            ..Prepared::default()
        };
        // A target refreshed by two settlements of one turn is asked twice: the first
        // request is released and cancelled by the second.
        let mut repeats = BTreeMap::new();
        for &resource in &mutations.refresh {
            *repeats.entry(resource).or_insert(0usize) += 1;
        }
        let mut families = Vec::new();
        for (index, question) in questions {
            if let Question::Family(update) = question {
                if !MEMBERS {
                    return Err(CoreFault::InvalidPlan);
                }
                families.push((index, update.payload));
                continue;
            }
            let (question, answered) = match question {
                Question::Pages(update) => {
                    if !PAGINATED {
                        return Err(CoreFault::InvalidPlan);
                    }
                    let Some(ask) = pages::prepare(
                        index,
                        &mut self.resources[index],
                        update.payload,
                        &mut prepared,
                        turn,
                    )?
                    else {
                        continue;
                    };
                    ask
                }
                #[cfg(exact_rereads)]
                Question::Reread(args) => {
                    let (args, work) = self
                        .reread(plan, index, args)
                        .ok_or(CoreFault::InvalidPlan)?;
                    let ask = Question::Ask {
                        args,
                        work,
                        #[cfg(exact_shared_answers)]
                        taken: None,
                    };
                    (ask, true)
                }
                _ => (question, false),
            };
            if let Some(cap) = self.resources[index]
                .held
                .active
                .filter(|_| !answered && !matches!(&question, Question::Reuse { .. }))
            {
                prepared.retire(turn, cap)?;
            }
            if matches!(question, Question::Sample(_)) {
                prepared.sample_args.get_or_insert_with(|| {
                    self.resources[index]
                        .held
                        .asked
                        .as_ref()
                        .filter(|args| args.is_empty())
                        .cloned()
                        .unwrap_or_default()
                });
            }
            let mut early = Vec::new();
            if !repeats.is_empty() {
                if let Question::Ask { work, .. } = &question {
                    for _ in 1..repeats.get(&index).copied().unwrap_or(0) {
                        early.try_reserve(1)?;
                        let cap = prepared.issue(turn)?;
                        prepared.retire(turn, cap)?;
                        early.push((cap, work.clone()));
                    }
                }
            }
            let cap = matches!(&question, Question::Ask { .. })
                .then(|| prepared.issue(turn))
                .transpose()?;
            let http = match &question {
                Question::Ask {
                    work: Work::Http(w),
                    ..
                } => self.resources[index].held.http.ask(w),
                _ => Http::Idle,
            };
            prepared.changes.push(PreparedQuestion {
                #[cfg(all(exact_live_reads, exact_servers))]
                changed_server: feeds::changed_server(plan, &self.resources[index], &question),
                index,
                question,
                cap,
                http,
                early,
            });
        }
        if MEMBERS {
            members::Edit::prepare(self, plan, families, turn, &mut prepared, &repeats, reads)?;
        }
        if SENDS {
            self.prepare_mutations(plan, turn, mutations, &mut prepared)?;
        } else {
            prepared.cancelled.small_sort();
        }
        let (mut calls, mut http) = (0, 0);
        let mut count = |w: &Work, n| match w {
            Work::Call(_) => calls += n,
            Work::Http(_) => http += n,
        };
        for q in &prepared.changes {
            if let Question::Ask { work, .. } = &q.question {
                count(work, q.early.len() + 1);
            }
        }
        for (_, _, work) in &prepared.sends {
            count(work, 1);
        }
        self.issued.try_reserve(calls)?;
        self.http.try_reserve(http)?;
        self.events.released.try_reserve(calls + http)?;
        #[cfg(not(exact_core_no_std))]
        self.live.try_reserve(calls + http)?;
        self.cancelled.try_reserve(prepared.cancelled.len())?;
        self.events
            .cancelled
            .try_reserve(prepared.cancelled.len())?;
        if let Some(max_ticket) = prepared.cancelled.iter().copied().max() {
            self.retired.reserve_for(max_ticket)?;
        }
        Ok(prepared)
    }

    fn push_work(&mut self, capability: Capability, work: Work, _now: f64) {
        self.events.released.push(capability.ticket);
        #[cfg(exact_timeouts)]
        self.limits
            .start(capability.ticket, &work, _now, &self.live);
        match work {
            Work::Call(call) => self.issued.push(Issued { capability, call }),
            Work::Http(work) => self.http.push(IssuedHttp { capability, work }),
        }
    }

    pub fn install(&mut self, prepared: Prepared<F>, now: f64) {
        self.next = prepared.next;
        self.member_rows = prepared.member_rows;
        self.sent = prepared.sent;
        #[cfg(exact_live_reads)]
        if let Some(settled) = prepared.write_settled {
            let rows = &self.resources;
            self.feeds
                .wrote(settled, |i| rows[i].held.active.is_some(), now);
        }
        for q in prepared.changes {
            #[cfg(exact_live_reads)]
            self.feeds.settled(&q, now);
            let row = &mut self.resources[q.index];
            if let Question::Reuse { args } = q.question {
                row.held.reuse(args, row.context);
                continue;
            }
            #[cfg(exact_rereads)]
            {
                row.held.reread = false;
            }
            if row.stream::<CALLS>().is_some() {
                row.reset_stream();
                row.held.answered = None;
            }
            row.held.active = q.cap;
            row.held.http = q.http;
            row.held.closed = matches!(&q.question, Question::Close | Question::Unmount(_));
            row.held.unmounted = matches!(&q.question, Question::Unmount(_));
            if let Some(baked) = &row.baked {
                baked
                    .ready
                    .set(matches!(q.question, Question::Baked { .. }));
            }
            #[cfg(not(exact_core_no_std))]
            {
                row.held.failure = match &q.question {
                    Question::Rejected { cause, .. } => cause.message().map(Into::into),
                    _ => None,
                };
            }
            row.held.asked = match q.question {
                #[cfg(exact_rereads)]
                Question::Reread(_) => unreachable!("prepared follow-up"),
                Question::Family(_) | Question::Pages(_) | Question::Reuse { .. } => {
                    unreachable!("question handled during preparation")
                }
                Question::Sample(_) => {
                    row.held.answered = prepared.sample_args.clone();
                    prepared.sample_args.clone()
                }
                Question::Baked { args, .. } => {
                    row.held.answered = Some(args.clone());
                    Some(args)
                }
                Question::Close | Question::Unmount(_) => {
                    row.held.answered = None;
                    None
                }
                Question::Rejected { args, .. } => Some(args),
                Question::Ask {
                    args,
                    work,
                    #[cfg(exact_shared_answers)]
                    taken,
                } => {
                    for (capability, work) in q.early {
                        self.push_work(capability, work, now);
                    }
                    let capability = q.cap.expect("prepared work recorded a ticket");
                    self.live
                        .insert(capability.ticket, (capability, Target::Resource(q.index)));
                    self.push_work(capability, work, now);
                    let held = &mut self.resources[q.index].held;
                    held.asked = Some(args);
                    #[cfg(exact_shared_answers)]
                    if let Some(taken) = taken {
                        held.take(taken.by);
                    }
                    continue;
                }
            };
        }
        for (index, change) in prepared.lists {
            let resource = &mut self.resources[index];
            if PAGINATED && resource.pages().is_some() {
                pages::install(resource, change);
            } else if MEMBERS {
                let family = resource.family_mut().expect("prepared family");
                self.writes.install(index, &mut family.live, change);
            }
        }
        if !prepared.cancelled.is_empty() {
            // A host starts all the work it takes, so a read that ended in the queue must leave it.
            // A reset in another window mounts a screen before this window has the next person's
            // token, and that read still names the last one.
            let (cancelled, live) = (&prepared.cancelled, &self.live);
            let ended = |ticket: u64| {
                let read = Some(&ticket).filter(|t| cancelled.binary_search(t).is_ok());
                let target = read.and_then(|t| live.get(t)).map(|(_, target)| target);
                matches!(target, Some(Target::Resource(_) | Target::Member { .. }))
            };
            self.http.retain(|work| !ended(work.capability.ticket));
            self.issued.retain(|call| !ended(call.capability.ticket));
        }
        for ticket in prepared.cancelled {
            self.live.remove(&ticket);
            self.retired.insert(ticket);
            self.cancelled.push(ticket);
            self.events.cancelled.push(ticket);
        }
        if SENDS {
            #[cfg(any(not(exact_core_product), exact_push_wakes))]
            let changed = !prepared.mutations.is_empty();
            for (index, mutation) in prepared.mutations {
                if OWNERS != 0 && !mutation.needs_observer() {
                    self.observers.remove(index);
                }
                self.install_row(index, mutation, now);
            }
            #[cfg(any(not(exact_core_product), exact_push_wakes))]
            if changed {
                self.update_wakes(None);
            }
        }
        for (index, count) in prepared.refresh_writers {
            self.refresh_writers[index] = count;
        }
        for (capability, target, work) in prepared.sends {
            if !self.retired.contains(capability.ticket as usize) {
                self.live.insert(capability.ticket, (capability, target));
            }
            self.push_work(capability, work, now);
        }
        #[cfg(not(exact_core_no_std))]
        if self.live.capacity() > 32 && self.live.len().saturating_mul(4) < self.live.capacity() {
            self.live.shrink_to(self.live.len() * 2);
        }
        if self.pending_failures.is_empty() && self.pending_failures.capacity() > 16 {
            self.pending_failures = Vec::new();
        }
    }
}

/// Deepest nesting a settled type may have: its stand-in, projection and
/// conformance each recurse once per level.
pub const TYPE_DEPTH: u32 = 64;
/// Most values a stand-in may expand to.
pub const STAND_IN_VALUES: u64 = 4096;

/// Whether a type's nesting and its stand-in's expanded size are within the bounds,
/// computed without recursion and once per type.
pub fn stand_in_fits(plan: &Plan, ty: TypesId) -> bool {
    let mut measured = vec![None; plan.types.len()];
    stand_in_fits_cached(plan, ty, &mut measured, &mut Vec::new())
}

fn stand_in_fits_cached(
    plan: &Plan,
    ty: TypesId,
    measured: &mut [Option<(u32, u64)>],
    stack: &mut Vec<(TypesId, bool)>,
) -> bool {
    stack.clear();
    stack.push((ty, false));
    // Each type expands once in an acyclic graph; more expansions mean a cycle.
    let mut expansions = plan.types.len() + plan.fields.len() + 1;
    while let Some((at, ready)) = stack.pop() {
        let Some(row) = plan.types.get(at.0 as usize) else {
            return false;
        };
        if measured[at.0 as usize].is_some() {
            continue;
        }
        let children = row.fields.iter().map(|f| plan.field(f).ty).chain(row.elem);
        if !ready {
            let Some(left) = expansions.checked_sub(1) else {
                return false;
            };
            expansions = left;
            stack.push((at, true));
            for c in children {
                match measured.get(c.0 as usize) {
                    Some(None) => stack.push((c, false)),
                    Some(Some(_)) => {}
                    None => return false,
                }
            }
            continue;
        }
        let (mut depth, mut size) = (0, 1u64);
        for child in children {
            let Some((d, n)) = measured.get(child.0 as usize).copied().flatten() else {
                return false;
            };
            depth = depth.max(d);
            if row.kind == TypeKind::Record {
                size = size.saturating_add(n);
            }
        }
        measured[at.0 as usize] = Some((depth + 1, size));
    }
    measured
        .get(ty.0 as usize)
        .copied()
        .flatten()
        .is_some_and(|(depth, size)| depth <= TYPE_DEPTH && size <= STAND_IN_VALUES)
}

/// Whether a source of `source` answers a resource of `ty`. The compiler lets only a declared
/// stream read `T` as `T?` (LLP 1016.000 D7).
pub fn answers(plan: &Plan, source: TypesId, ty: TypesId) -> bool {
    #[cfg(any(not(exact_core_product), exact_event_streams))]
    if let (TypeKind::Option, Some(event)) = (plan.type_(ty).kind, plan.type_(ty).elem) {
        if same_type(plan, source, event) {
            return true;
        }
    }
    same_type(plan, source, ty)
}

pub fn same_type(plan: &Plan, a: TypesId, b: TypesId) -> bool {
    if a == b {
        return true;
    }
    let (ta, tb) = (plan.type_(a), plan.type_(b));
    ta.kind == tb.kind
        && ta.name == tb.name
        && ta.fields.len == tb.fields.len
        && match (ta.elem, tb.elem) {
            (Some(ea), Some(eb)) => same_type(plan, ea, eb),
            (None, None) => true,
            _ => false,
        }
        && ta.fields.iter().zip(tb.fields.iter()).all(|(fa, fb)| {
            let (fa, fb) = (plan.field(fa), plan.field(fb));
            fa.name == fb.name && same_type(plan, fa.ty, fb.ty)
        })
}

fn zero(plan: &Plan, ty: TypesId) -> Option<Value> {
    let row = plan.type_(ty);
    Some(match row.kind {
        TypeKind::Number => Value::Number(0.),
        TypeKind::String => Value::str(
            row.fields
                .iter()
                .next()
                .map_or("", |f| plan.str(plan.field(f).name)),
        ),
        TypeKind::Bool => Value::Bool(false),
        TypeKind::Unit => Value::Unit,
        TypeKind::Option => Value::NONE,
        TypeKind::List => Value::list(Vec::new()),
        TypeKind::Record => {
            viewport::collect_record::<16>(row.fields, |f| zero(plan, plan.field(f).ty))?
        }
    })
}
