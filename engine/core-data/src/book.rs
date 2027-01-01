use super::*;
use alloc::rc::Weak;
use core::any::Any;
use exact_core::SmallSort;
use exact_plan::SlotsId;

// Only a plan with conditional mutations links the observer index.
// Reserve one entry per declaration before the first turn.
pub(super) struct Observers<const N: usize>(
    pub(super) [Vec<(usize, Weak<str>)>; N],
    pub(super) [Vec<(usize, Option<exact_plan::ActionsId>)>; N],
);

impl<const N: usize> Observers<N> {
    pub(super) fn remove(&mut self, index: usize) {
        self.0[0].retain(|(i, _)| *i != index);
    }

    pub(super) fn new(rows: impl Iterator + Clone) -> Self {
        Self(
            core::array::from_fn(|_| Vec::with_capacity(rows.clone().count())),
            core::array::from_fn(|_| Vec::new()),
        )
    }
}

impl<const N: usize> Default for Observers<N> {
    fn default() -> Self {
        Self::new(core::iter::empty::<()>())
    }
}

pub struct MutationEffects {
    pub flags: Vec<(usize, bool, Option<Failure>)>,
    pub value: Option<(SlotsId, Value)>,
    pub refresh: Vec<usize>,
    /// The keys of the sends of a keyed mutation that have not ended.
    #[cfg(exact_send_keys)]
    pub keys: Vec<(usize, Value)>,
    prepared: Box<dyn Any>,
}

impl MutationEffects {
    pub(crate) fn from_changes<const OWNERS: usize, const F: usize>(
        mut changes: MutationChanges<F>,
    ) -> Self {
        Self {
            flags: changes.flags::<OWNERS>().collect(),
            value: changes.value.take(),
            // Preparation needs every occurrence after demand combines equal targets.
            refresh: changes.refresh.clone(),
            #[cfg(exact_send_keys)]
            keys: Vec::new(),
            prepared: Box::new(changes),
        }
    }
}

type Project =
    fn(&[Resource], usize, usize, usize, Option<&BTreeMap<usize, Question>>) -> Option<Value>;

struct OwnerLinks {
    declaration: fn(&dyn Book, usize) -> usize,
    rows: fn(&dyn Book) -> usize,
    truncate: fn(&mut dyn Book, usize),
    entries: fn(&dyn Book) -> &[(usize, Weak<str>)],
    update: fn(&mut dyn Book, usize, Option<Weak<str>>, f64),
}

/// The borrowed view keeps optional operations out of the book's vtable.
pub struct ResourceRows<'a> {
    pub(crate) rows: &'a [Resource],
    owners: Option<&'static OwnerLinks>,
    project: Option<Project>,
    #[cfg(exact_shared_answers)]
    pub(crate) since: u64,
}

impl Asked {
    pub(super) fn is_current(&self, now: &[Value], context: usize) -> bool {
        !self.closed
            && self.answered.as_deref().is_some_and(|ans| {
                ans[..ans.len().saturating_sub(context)] == now[..now.len().saturating_sub(context)]
            })
    }
    pub(super) fn is_current_asked(&self, context: usize) -> bool {
        !self.closed
            && self
                .asked
                .as_ref()
                .zip(self.answered.as_ref())
                .is_some_and(|(a, b)| Items::ptr_eq(a, b) || self.is_current(a, context))
    }

    pub(super) fn reuse(&mut self, args: Items, _context: usize) {
        // Once owed, the read survives a change back to the original context.
        #[cfg(exact_rereads)]
        if _context != 0 {
            let start = args.len() - _context;
            self.reread |= self
                .asked
                .as_ref()
                .is_some_and(|old| old[start..] != args[start..]);
        }
        self.asked = Some(args);
    }

    pub(super) fn owes_read(&self) -> bool {
        #[cfg(exact_rereads)]
        return self.reread;
        #[cfg(not(exact_rereads))]
        false
    }
}

impl<'a> ResourceRows<'a> {
    pub fn active_ticket(&self, index: usize) -> Option<u64> {
        self.rows.get(index)?.held.active.map(|cap| cap.ticket())
    }

    /// Whether an iterator of the actor is open for this resource or for one of its members.
    pub fn is_actor_read(&self, index: usize) -> bool {
        let row = &self.rows[index];
        matches!(
            row.sample.get(),
            SampleKind::Actor(_) | SampleKind::LosslessActor(_)
        ) || row.family().is_some_and(|family| family.live.streams())
            || row.pages().is_some_and(pages::Pages::has_readers)
    }

    /// Whether the resource has members or pages, which hold its value.
    pub fn is_list(&self, index: usize) -> bool {
        self.rows[index].family.is_some()
    }

    #[cfg(exact_rereads)]
    pub fn follow_up(&self, index: usize) -> Option<Question> {
        let held = &self.rows[index].held;
        held.reread
            .then(|| Question::Reread(held.asked.clone().expect("pending read")))
    }

    pub fn stand_ins(&self) -> impl Iterator<Item = &'a Value> {
        self.rows.iter().map(|row| &row.placeholder)
    }
}

/// Borrow the partition without putting seal generation in every source book's vtable.
#[cfg(not(exact_core_no_std))]
pub struct AccountSlot<'a>(&'a mut Option<Box<AccountState>>);

impl dyn Book {
    #[cfg(not(exact_core_no_std))]
    pub fn enable_accounts(&mut self, activity: bool) -> &str {
        let slot = self.account_slot().0;
        // A partition keeps its cache. An activity reopens on every login change.
        let account = match slot {
            Some(account) => {
                if account.activity {
                    **account = AccountState::fresh(true);
                }
                account
            }
            None => slot.insert(Box::new(AccountState::fresh(activity))),
        };
        &account.seal
    }

    pub fn declaration(&self, index: usize) -> usize {
        self.resources()
            .owners
            .map_or(index, |links| (links.declaration)(self, index))
    }

    pub fn mutation_rows(&self) -> Option<usize> {
        Some((self.resources().owners?.rows)(self))
    }

    /// Remove the rows a refused turn added for new instances.
    pub fn truncate_mutations(&mut self, rows: usize) {
        (self.resources().owners.unwrap().truncate)(self, rows);
    }

    pub fn observers(&self) -> Option<&[(usize, Weak<str>)]> {
        Some((self.resources().owners?.entries)(self))
    }

    pub fn observe(&mut self, index: usize, address: Weak<str>) {
        (self.resources().owners.unwrap().update)(self, index, Some(address), 0.);
    }

    pub fn detach(&mut self, index: usize, now: f64) {
        (self.resources().owners.unwrap().update)(self, index, None, now);
    }

    /// Newly committed compiled answers, in declaration order.
    pub fn take_baked(&self) -> impl Iterator<Item = (usize, &[Value])> {
        self.resources()
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                let baked = row.baked.as_ref()?;
                baked
                    .ready
                    .replace(false)
                    .then_some((i, baked.args.as_slice()))
            })
    }

    /// Keep a call open for more values. Only the answer tells whether a call is a stream. With
    /// `lossless`, `change` tasks run for each value.
    pub fn open_stream_read(&mut self, cap: Capability, lossless: bool) -> bool {
        let index = match self.target(cap) {
            Some(Target::Resource(index)) if self.resources().rows[index].pages().is_some() => {
                return self.open_page_read(index, cap, lossless);
            }
            Some(Target::Resource(index)) => index,
            Some(Target::Member { family, id }) => {
                return self.open_member_read(family, id, cap, lossless);
            }
            _ => return false,
        };
        let row = &self.resources().rows[index];
        if row.held.active != Some(cap)
            || row.family.is_some()
            || row.sample.get() != SampleKind::None
        {
            return false;
        }
        row.sample.set(if lossless {
            SampleKind::LosslessActor(0)
        } else {
            SampleKind::Actor(0)
        });
        true
    }

    /// Whether `cap` is currently an open every-value (lossless) stream.
    pub fn is_lossless_actor_read(&self, cap: Capability) -> bool {
        let rows = &self.resources().rows;
        match self.target(cap) {
            Some(Target::Resource(index)) => {
                matches!(rows[index].sample.get(), SampleKind::LosslessActor(_))
                    || rows[index]
                        .pages()
                        .and_then(|p| p.reader(cap))
                        .is_some_and(|(_, lossless)| lossless)
            }
            Some(Target::Member { family, id }) => {
                (rows[family].family()).is_some_and(|family| family.live.is_lossless(id, cap))
            }
            _ => false,
        }
    }

    /// Zero until the current lease has committed its first sample.
    pub fn stream_sequence(&self, index: usize) -> Option<u64> {
        self.resources().rows.get(index)?.stream::<true>()
    }

    /// [`Self::stream_sequence`] of the resource or the member that `cap` belongs to.
    pub fn sample_sequence(&self, cap: Capability) -> Option<u64> {
        match self.target(cap)? {
            Target::Resource(index) => self
                .stream_sequence(index)
                .or_else(|| Some(self.resources().rows[index].pages()?.reader(cap)?.0)),
            Target::Member { family, id } => {
                let family = self.resources().rows.get(family)?.family()?;
                family.live.stream(id, cap)
            }
            Target::Mutation { .. } => None,
        }
    }

    /// A sample can close its own gate or replace its own arguments during settlement.
    pub fn confirm_sample(&mut self, index: usize, cap: Capability, sequence: u64) {
        let row = &self.resources().rows[index];
        if row.held.active == Some(cap) {
            row.sample.set(match row.sample.get() {
                SampleKind::Actor(_) => SampleKind::Actor(sequence),
                SampleKind::LosslessActor(_) => SampleKind::LosslessActor(sequence),
                SampleKind::Stream(_) => SampleKind::Stream(sequence),
                _ => return,
            });
        }
    }

    pub fn stand_in(&self, index: usize) -> &Value {
        &self.resources().rows[index].placeholder
    }

    pub fn page_budget(&self, cap: Capability) -> Option<(u64, usize)> {
        let Target::Resource(index) = self.target(cap)? else {
            return None;
        };
        let pages = self.resources().rows[index].pages()?;
        if pages.reader(cap).is_some() {
            return Some(exact_core_eval::ValueSize::container().remaining());
        }
        Some(pages.remaining())
    }

    pub fn page_answer(
        &self,
        index: usize,
        plan: &Plan,
        run: Run,
        scope: &mut dyn Scope,
        answer: Answer,
    ) -> Result<Question, Trap> {
        self.page_reply(index, plan, run, scope, answer, 0, false)
    }

    pub fn page_reply(
        &self,
        index: usize,
        plan: &Plan,
        run: Run,
        scope: &mut dyn Scope,
        answer: Answer,
        ticket: u64,
        sample: bool,
    ) -> Result<Question, Trap> {
        self.resources()
            .rows
            .get(index)
            .and_then(Resource::pages)
            .ok_or(Trap::Malformed { pc: 0 })?
            .answer(plan, run, scope, answer, ticket, sample)
    }

    pub fn page_projections(&self, index: usize) -> Option<&projection::Cache> {
        Some(&self.resources().rows.get(index)?.pages()?.projection)
    }

    #[cfg(debug_assertions)]
    pub fn page_materialized(&self, index: usize) -> Option<bool> {
        let pages = self.resources().rows.get(index)?.pages()?;
        Some(pages.aggregate.get().is_some())
    }

    pub fn projected(
        &self,
        cell: usize,
        derive: usize,
        questions: Option<&BTreeMap<usize, Question>>,
    ) -> Option<Value> {
        let rows = self.resources();
        (rows.project?)(
            rows.rows,
            self.cell(0, ResourcePart::Value),
            cell,
            derive,
            questions,
        )
    }
}

// The selected Data type and its object-safe interface share every signature and cfg.
macro_rules! book {
    (
        $(const $param:ident: $kind:ty,)*
        $(
            $(#[$attr:meta])*
            fn $name:ident $(<$lt:lifetime>)? ($($args:tt)*) $(-> $ret:ty)? $body:block
        )*
    ) => {
        /// The implementation is named only by a selected source link. Prepared
        /// work crosses back into the same book after the core seals the turn.
        pub trait Book: Any {
            $(
                $(#[$attr])*
                fn $name $(<$lt>)? ($($args)*) $(-> $ret)?;
            )*
        }

        impl<$(const $param: $kind),*> Book for Data<$($param),*> {
            $(
                $(#[$attr])*
                fn $name $(<$lt>)? ($($args)*) $(-> $ret)? $body
            )*
        }
    };
}

book! {
    const SENDS: bool,
    const CALLS: bool,
    const MEMBERS: bool,
    const PAGINATED: bool,
    const F: usize,
    const W: usize,
    const OWNERS: usize,

    #[cfg(debug_assertions)]
    fn retained_work(&self) -> String {
        format!(
            "tickets {} {:?} retired {:?} pending {:?} sent {} mutations {:?} due {:?} writers {:?}",
            self.next,
            self.live.iter().collect::<BTreeMap<_, _>>(),
            self.retired.list(),
            self.pending_failures,
            self.sent,
            self.mutations,
            self.due(),
            self.refresh_writers
        )
    }

    #[cfg(debug_assertions)]
    fn member_work(&self, family: usize) -> Option<(usize, usize)> {
        Some(self.resources.get(family)?.family()?.live.work())
    }

    fn resources(&self) -> ResourceRows<'_> {
        ResourceRows {
            rows: &self.resources,
            owners: if OWNERS == 0 {
                None
            } else {
                Some(&OwnerLinks {
                    declaration: |book, index| {
                        (book as &dyn Any).downcast_ref::<Self>().unwrap().declaration(index)
                    },
                    rows: |book| {
                        (book as &dyn Any).downcast_ref::<Self>().unwrap().mutations.len()
                    },
                    truncate: |book, rows| {
                        let data = (book as &mut dyn Any).downcast_mut::<Self>().unwrap();
                        let added = data.mutations.len() - rows;
                        let extra = &mut data.observers.1[0];
                        extra.truncate(extra.len() - added);
                        data.mutations.truncate(rows);
                    },
                    entries: |book| {
                        let data = (book as &dyn Any).downcast_ref::<Self>().unwrap();
                        &data.observers.0[0]
                    },
                    update: |book, index, address, now| {
                        let data = (book as &mut dyn Any).downcast_mut::<Self>().unwrap();
                        if let Some(address) = address {
                            let entries = &mut data.observers.0[0];
                            if data.mutations[index].needs_observer()
                                && !entries.iter().any(|(i, _)| *i == index)
                            {
                                entries.push((index, address));
                            }
                        } else {
                            data.observers.remove(index);
                            let mut row = core::mem::take(&mut data.mutations[index]);
                            row.detach();
                            data.install_row(index, row, now);
                            #[cfg(any(not(exact_core_product), exact_push_wakes))]
                            data.update_wakes(None);
                        }
                    },
                })
            },
            project: if PAGINATED {
                Some(projection::read)
            } else {
                None
            },
            #[cfg(exact_shared_answers)]
            since: self.since,
        }
    }

    fn sampled_rows(&self) -> &[usize] {
        self.viewport.as_ref().map_or(&[], |view| &view.rows)
    }

    fn viewport_sample_mut(&mut self) -> Option<&mut viewport::Sample> {
        Some(&mut self.viewport.as_mut()?.sample)
    }

    fn surface_rows(&self) -> &[usize] {
        self.terminal_surface
            .as_ref()
            .map_or(&[], |surf| &surf.rows)
    }

    fn replace_terminal_surface(
        &mut self,
        sample: terminal_surface::Sample,
    ) -> Option<terminal_surface::Sample> {
        let surf = self.terminal_surface.as_mut()?;
        (surf.sample != sample).then(|| core::mem::replace(&mut surf.sample, sample))
    }

    fn host_fact_rows(&self) -> &[usize] {
        self.host_facts.as_ref().map_or(&[], |h| &h.rows)
    }

    fn host_facts_mut(&mut self) -> Option<&mut host_facts::HostFacts> {
        Some(&mut self.host_facts.as_mut()?.sample)
    }

    fn host_facts(&self) -> Option<&host_facts::HostFacts> {
        self.host_facts.as_ref().map(|h| &h.sample)
    }

    /// Keep a stream's last event `current` through a refresh or a failure of the same arguments.
    #[cfg(any(not(exact_core_product), exact_event_streams))]
    fn confirm_event(&mut self, index: usize, cap: Capability) {
        let held = &mut self.resources[index].held;
        if held.active == Some(cap) {
            held.answered = held.asked.clone();
        }
    }

    /// A stream has no last byte, so any change to its arguments asks again, even when the
    /// request reads the same.
    #[cfg(any(not(exact_core_product), exact_event_streams))]
    fn subscribed(&mut self, index: usize) {
        let held = &mut self.resources[index].held;
        held.http = Http::Idle;
        #[cfg(exact_rereads)]
        {
            held.reread = false;
        }
    }

    /// Send the messages of later actions to connection `id` of this resource.
    #[cfg(any(not(exact_core_product), exact_socket_streams))]
    fn connected(&mut self, index: usize, id: u64) {
        self.resources[index].sample.set(SampleKind::Socket(id));
    }

    /// Whether the value on screen is an answer, perhaps to earlier arguments.
    #[cfg(any(not(exact_core_product), exact_event_streams))]
    fn has_answer(&self, index: usize) -> bool {
        self.resources[index].held.answered.is_some()
    }

    /// The value went back to its placeholder, so the arguments it answered are not `current`.
    fn forget_answer(&mut self, index: usize) {
        self.resources[index].held.answered = None;
    }

    #[cfg(any(not(exact_core_product), exact_localized))]
    fn replace_resolved_locale(&mut self, tag: String) -> Option<String> {
        let sample = &mut self.host_facts.as_mut()?.sample;
        Some(core::mem::replace(&mut sample.resolved_locale, tag))
    }

    fn replace_host_facts(
        &mut self,
        facts: host_facts::HostFacts,
    ) -> Option<host_facts::HostFacts> {
        let host = self.host_facts.as_mut()?;
        // The last accepted scene owns pane widths across unrelated host updates.
        #[cfg(exact_visible_visits)]
        let facts = host_facts::HostFacts { navigation: host.sample.navigation.clone(), ..facts };
        // Attaching the window counter leaves the other host resources unchanged.
        #[cfg(any(not(exact_core_product), exact_frame_counts))]
        if host.sample.frames != facts.frames {
            host.sample.frames.clone_from(&facts.frames);
        }
        // Preferences have already selected resolvedLocale. Keep the latest list
        // for the next host update without refreshing resources for it alone.
        #[cfg(any(not(exact_core_product), exact_localized))]
        if host.sample.preferred_languages != facts.preferred_languages {
            let mut next = facts;
            let before = core::mem::take(&mut host.sample.preferred_languages);
            let after = core::mem::take(&mut next.preferred_languages);
            let changed = host.sample != next;
            host.sample.preferred_languages = before;
            next.preferred_languages = after;
            let old = core::mem::replace(&mut host.sample, next);
            return changed.then_some(old);
        }
        (host.sample != facts).then(|| core::mem::replace(&mut host.sample, facts))
    }

    #[cfg(not(exact_core_no_std))]
    fn account_slot(&mut self) -> AccountSlot<'_> {
        AccountSlot(&mut self.account)
    }

    #[cfg(not(exact_core_no_std))]
    fn account_seal(&self) -> Option<&str> {
        self.account.as_deref().map(|a| a.seal.as_str())
    }

    #[cfg(not(exact_core_no_std))]
    fn note_account_answer(&mut self, resource: usize, value: &Value) {
        if let Some(acc) = self.account.as_deref_mut() {
            if !acc.activity
                && self.resources.get(resource).is_some_and(|r| r.sample.get() == SampleKind::Account)
            {
                acc.cached = Some(value.clone());
            }
        }
    }

    #[cfg(not(any(exact_core_product, exact_core_no_std)))]
    fn forget_account_answer(&mut self) {
        if let Some(acc) = self.account.as_deref_mut() {
            acc.cached = None;
        }
    }

    #[cfg(any(not(exact_core_product), exact_push_wakes, exact_data_actor))]
    fn send_count(&self) -> u64 {
        self.sent
    }

    #[cfg(any(not(exact_core_product), exact_push_wakes))]
    fn sends_pending(&self, after: u64, through: u64) -> bool {
        self.mutations.iter().flat_map(|row| row.outstanding()).any(|seq| {
            let root = self.wake_root(seq);
            after < root && root <= through
        })
    }

    #[cfg(any(not(exact_core_product), exact_push_wakes))]
    fn reply_root(&self, index: usize) -> u64 {
        self.wake_root(self.mutations[index].reply_sequence())
    }

    #[cfg(any(not(exact_core_product), exact_push_wakes))]
    fn inherit_wake(&mut self, root: u64, before: u64) {
        self.update_wakes(Some((root, before)));
    }

    #[cfg(any(exact_data_actor, not(exact_core_product)))]
    fn old_actor_send(
        &self,
        index: &mut usize,
        through: u64,
        actor: &dyn Fn(exact_plan::StrId) -> bool,
    ) -> Option<(Capability, exact_plan::StrId)> {
        // A failure can release the next send in this same queue. Leave the
        // cursor here until every earlier send in the row has ended.
        while let Some(row) = self.mutations.get(*index) {
            for &(cap, id) in &row.active {
                if id.accepted > through {
                    continue;
                }
                if let Some(Target::Mutation { source, fetch: None, .. }) = self.target(cap) {
                    if actor(source) {
                        return Some((cap, source));
                    }
                }
            }
            *index += 1;
        }
        None
    }

    #[cfg(exact_fenced_sends)]
    fn fence_sends(&mut self, plan: &Plan, door: &mut exact_core::door::CompletionDoor) -> Vec<usize> {
        self.withdraw_sends(plan, door)
    }

    #[cfg(exact_fenced_sends)]
    fn armed_send(&self, row: usize) -> Option<Due> {
        self.mutations.get(row)?.armed.map(|(_, due)| due)
    }

    #[cfg(any(exact_data_actor, not(exact_core_product)))]
    fn actor_send(&self, cap: Capability) -> Option<u64> {
        let Target::Mutation { index, .. } = self.target(cap)? else { return None };
        self.mutations[index].active.iter().find(|(c, _)| *c == cap).map(|(_, id)| id.accepted)
    }

    #[cfg(any(exact_data_actor, not(exact_core_product)))]
    fn dispatch_actor(&mut self, cap: Capability) -> bool {
        let Some(Target::Mutation { index, .. }) = self.target(cap) else { return false };
        self.mutations[index].active.iter_mut().find(|(c, _)| *c == cap)
            .is_some_and(|(_, id)| !core::mem::replace(&mut id.dispatched, true))
    }

    /// The ticket of the next request.
    fn next_ticket(&self) -> u64 {
        self.next
    }

    /// The login can have changed. No other resource takes an answer to an earlier request.
    #[cfg(exact_shared_answers)]
    fn keep_answers_apart(&mut self) {
        self.since = self.next;
    }

    #[cfg(exact_shared_answers)]
    fn heard(&self) -> bool {
        self.heard
    }

    fn due(&self) -> Option<(f64, Due)> {
        let mutation = SENDS
            .then(|| self.due.first().map(|(at, due)| (f64::from_bits(at), due)))
            .flatten();
        let poll = self.polls.as_ref().and_then(|p| p.due());
        #[cfg(exact_live_reads)]
        let feed = self.feeds.due();
        #[cfg(not(exact_live_reads))]
        let feed = None;
        #[cfg(exact_timeouts)]
        let limit = self.limits.due(|ticket| self.live.contains_key(&ticket));
        #[cfg(not(exact_timeouts))]
        let limit = None;
        [mutation, poll, feed, limit]
            .into_iter()
            .flatten()
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
    }

    fn step_poll(
        &mut self,
        index: usize,
        plan: &Plan,
        now_ms: f64,
        nominal: f64,
        live: bool,
        cutoff: f64,
    ) -> Option<usize> {
        self.polls
            .as_mut()?
            .step(index, plan, now_ms, nominal, live, cutoff)
    }

    fn reschedule_poll(&mut self, index: usize, nominal: f64, done: f64, cutoff: f64) {
        if let Some(polls) = self.polls.as_mut() {
            polls.reschedule_live(index, nominal, done, cutoff);
        }
    }

    /// The request that asks feed `index` again, with the arguments its answer has.
    #[cfg(exact_live_reads)]
    fn feed_work(&self, plan: &Plan, index: usize) -> Option<Work> {
        self.reread(plan, index, self.resources[index].held.asked.clone()?).map(|(_, work)| work)
    }

    /// Send `work` for feed `index` without touching what the screen shows. `turn` cancels
    /// the ask this one replaces, if any, and issues the new one. No work only cancels.
    #[cfg(exact_live_reads)]
    fn ask_feed(
        &mut self,
        plan: &Plan,
        index: usize,
        work: Option<Work>,
        now: f64,
        turn: &mut dyn FnMut(Option<CapabilityRecord>) -> Result<Option<CapabilityRecord>, CoreVerdict>,
    ) -> Result<(), CoreVerdict> {
        let next = self.next.checked_add(1).ok_or(CoreVerdict::ResourceExhausted)?;
        let old = self.resources[index].held.active;
        if let Some(old) = old {
            (self.retired.reserve_for(old.ticket)).map_err(|_| CoreVerdict::ResourceExhausted)?;
        }
        let record = turn(old.map(|cap| cap.record))?;
        if let Some(Capability { ticket, .. }) = old {
            self.http.retain(|ask| ask.capability.ticket != ticket);
            self.live.remove(&ticket);
            self.retired.insert(ticket);
            self.cancelled.push(ticket);
            self.events.cancelled.push(ticket);
        }
        let (mut work, mut held) = (work, false);
        if let Some(Work::Http(work)) = &mut work {
            let tag = self.feeds.tag(index, |i| feeds::same_server(plan, &self.resources, i, index));
            #[cfg(exact_timeouts)]
            let tag = tag.filter(|_| work.timeout.is_none_or(|limit| limit >= feeds::LIMIT_MS));
            if let Some(tag) = tag {
                held = true;
                let headers = [("If-None-Match", tag), ("Prefer", feeds::WAIT)];
                (work.request.headers).extend(headers.map(|(name, value)| (name.into(), value.into())));
            }
        }
        let cap = record.map(|record| Capability { ticket: self.next, record });
        self.resources[index].held.active = cap;
        let Some((cap, work)) = cap.zip(work) else {
            self.feeds.let_go(index, now);
            return Ok(());
        };
        self.next = next;
        self.live.insert(cap.ticket, (cap, Target::Resource(index)));
        self.push_work(cap, work, now);
        self.feeds.asked(index, held, now);
        Ok(())
    }

    #[cfg(exact_live_reads)]
    fn feed_hearing(&self, index: usize, answer: Option<feeds::Tagged<'_>>, same: bool) -> Option<feeds::Hearing> {
        self.feeds.hearing(index, answer, same)
    }

    #[cfg(exact_live_reads)]
    fn feed_held(&self) -> Option<usize> {
        self.feeds.held(|index| {
            let active = self.resources[index].held.active;
            self.http.iter().any(|ask| Some(ask.capability) == active)
        })
    }

    #[cfg(exact_live_reads)]
    fn feed_hides(&self, index: usize, same: bool) -> bool {
        self.feeds.hides(index, same)
    }

    #[cfg(exact_live_reads)]
    fn feed_heard(&mut self, plan: &Plan, index: usize, heard: feeds::Heard<'_>, shared: bool, now: f64) {
        if matches!(heard, feeds::Heard::Answer(..)) {
            let same = |i| feeds::same_server(plan, &self.resources, i, index);
            self.feeds.answered(index, same, now);
        }
        // Settling the reply can close the resource or ask it something else.
        let held = &self.resources[index].held;
        if held.asked.is_some() && held.active.is_none() {
            self.feeds.heard(index, heard, shared, now);
        }
    }

    #[cfg(exact_live_reads)]
    fn show_feeds(&mut self, hidden: bool, focused: bool, now: f64) -> bool {
        let active = |i: usize| self.resources[i].held.active.is_some();
        self.feeds.set_hidden(hidden, active, now) | self.feeds.set_focused(focused, now)
    }

    /// The request `ticket` has reached its limit. It is the host's to stop when it ends here.
    #[cfg(exact_timeouts)]
    fn time_out(&mut self, ticket: u64, now: f64, running: bool) -> Option<Capability> {
        let (cap, _) = *self.live.get(&ticket)?;
        let ends = self.limits.ends(ticket, now, running);
        ends.then(|| self.cancelled.push(ticket));
        ends.then_some(cap)
    }

    fn set_follow(&mut self, index: usize, armed: bool, now: f64) {
        if SENDS {
            let mut row = core::mem::take(&mut self.mutations[index]);
            row.follow = armed;
            self.install_row(index, row, now);
        }
    }

    fn next_outcome(&self, index: usize) -> Option<&Value> {
        self.mutations[index].next_outcome()
    }

    #[cfg(exact_send_keys)]
    fn next_outcome_key(&self, index: usize) -> Option<&Value> {
        self.mutations[index].next_outcome_key()
    }

    fn finish_follow(&mut self, index: usize, now: f64) {
        Data::finish_follow(self, index, now);
    }

    fn defer(&mut self, index: usize, deferred: bool) -> bool {
        if !SENDS {
            return false;
        }
        let row = &mut self.mutations[index];
        if row.deferred == deferred || (deferred && row.armed.is_none()) {
            return false;
        }
        row.deferred = deferred;
        self.due
            .set(index, (!deferred).then_some(row.armed).flatten());
        true
    }

    /// Whether a mutation runs or waits.
    fn sending(&self) -> bool {
        (self.mutations.iter()).any(|m| !m.active.is_empty() || !m.waiting.is_empty())
    }

    fn waiting(&self, index: usize) -> usize {
        if SENDS {
            self.mutations[index].waiting.len()
        } else {
            0
        }
    }

    fn binding(&self, index: usize) -> usize {
        self.resources[index].binding
    }

    fn bind(&mut self, index: usize, binding: usize) {
        self.resources[index].binding = binding;
    }

    fn cell(&self, index: usize, part: ResourcePart) -> usize {
        if PAGINATED && part as usize >= 4 {
            let ordinal = self.resources[index].pages().expect("page cell").ordinal;
            return pages::cell(self.local_slots, self.resources.len(), ordinal, part);
        }
        self.local_slots + index * 4 + part as usize
    }

    fn is_current(&self, index: usize) -> bool {
        let row = &self.resources[index];
        if PAGINATED {
            if let Some(pages) = row.pages() {
                return pages.current();
            }
        }
        if MEMBERS {
            if let Some(family) = row.family() {
                return family.live.current();
            }
        }
        if let Some(sequence) = row.stream::<CALLS>() {
            if row.held.active.is_some() {
                return sequence != 0;
            }
        }
        row.held.is_current_asked(row.context)
    }

    fn question_current(&self, index: usize, question: &Question) -> bool {
        let row = &self.resources[index];
        match question {
            Question::Sample(_) | Question::Baked { .. } => true,
            Question::Close | Question::Unmount(_) => false,
            Question::Ask { .. } if row.stream::<CALLS>().is_some() => false,
            Question::Family(update) | Question::Pages(update) => update.current,
            #[cfg(exact_shared_answers)]
            Question::Ask { taken: Some(_), .. } => true,
            #[cfg(exact_rereads)]
            Question::Reread(args) => row.held.is_current(args, row.context),
            Question::Reuse { args }
            | Question::Rejected { args, .. }
            | Question::Ask { args, .. } => row.held.is_current(args, row.context),
        }
    }

    /// Field updates and resource sweeps share the index of root derives.
    fn derive_binding<'a>(
        &self,
        cell: usize,
        roots: &dyn Fn(usize) -> Option<RootReads<'a>>,
    ) -> Option<(usize, usize)> {
        let derives = self.derive_cells.get_or_init(|| {
            exact_core::small_map((0..).map_while(roots).enumerate().filter_map(
                |(binding, root)| root.derive.map(|(cell, index)| (cell, (index, binding))),
            ))
        });
        derives.get(&cell).copied()
    }

    fn failure_readers(&self) -> &[usize] {
        &self.failure_readers
    }

    #[cfg(not(exact_core_no_std))]
    fn failure_message(&self, index: usize) -> Option<&str> {
        let row = self.resources.get(index)?;
        if let Some(family) = row.family() {
            return family.live.cause()?.message();
        }
        row.held.failure.as_deref()
    }

    fn cause<'a>(&'a self, resource: usize, question: &'a Question) -> Option<&'a Failure> {
        match question {
            Question::Rejected { cause, .. } => Some(cause),
            Question::Pages(update) if PAGINATED => update.get::<pages::Change>()?.cause(),
            Question::Family(update) if MEMBERS => {
                update.cause(&self.resources[resource].family()?.live)
            }
            _ => None,
        }
    }

    fn ask(
        &self,
        index: usize,
        plan: &Plan,
        run: Run,
        scope: &mut dyn Scope,
        demand: Demand,
        prior: Option<&Question>,
        layout: Option<Value>,
    ) -> Result<Option<Question>, Trap> {
        let res = &self.resources[index];
        let sample = layout.or_else(|| match res.sample.get() {
            SampleKind::None
            | SampleKind::Stream(_)
            | SampleKind::Actor(_)
            | SampleKind::LosslessActor(_) => None,
            #[cfg(any(not(exact_core_product), exact_socket_streams))]
            SampleKind::Socket(_) => None,
            SampleKind::Viewport => self
                .viewport
                .as_ref()
                .and_then(|v| (v.project)(plan, res.ty, &v.sample)),
            SampleKind::TerminalSurface => self
                .terminal_surface
                .as_ref()
                .and_then(|s| (s.project)(plan, res.ty, &s.sample)),
            SampleKind::HostFact => self
                .host_facts
                .as_ref()
                .and_then(|h| (h.project)(plan, &plan.resources[index], &h.sample)),
            SampleKind::Poll(entry) => self.polls.as_ref().map(|p| p.entries[entry].value.clone()),
            #[cfg(not(exact_core_no_std))]
            SampleKind::Account => self.account.as_deref().and_then(|a| a.cached.clone()),
            #[cfg(exact_core_no_std)]
            SampleKind::Account => None,
        });
        #[cfg(not(exact_core_no_std))]
        let seal = self.account.as_deref().map(|a| a.seal.as_str());
        #[cfg(exact_core_no_std)]
        let seal: Option<&str> = None;
        let question = res.ask::<MEMBERS, PAGINATED>(plan, run, scope, demand, prior, sample, seal)?;
        // A clock change can reevaluate the arguments while the old ticket is settling.
        #[cfg(exact_rereads)]
        if matches!(prior, Some(Question::Reread(_))) {
            if let Some(Question::Reuse { args }) = question {
                return Ok(Some(Question::Reread(args)));
            }
        }
        Ok(question)
    }

    fn state(&self, cap: Capability) -> TicketState {
        if self.target(cap).is_some() {
            TicketState::Live
        } else if usize::try_from(cap.ticket).is_ok_and(|ticket| self.retired.contains(ticket)) {
            TicketState::Cancelled
        } else if cap.ticket > 0 && cap.ticket < self.next {
            TicketState::Consumed
        } else {
            TicketState::Unknown
        }
    }

    /// The target of a live capability, from its issuing record.
    fn target(&self, cap: Capability) -> Option<Target> {
        Data::target(self, cap)
    }

    fn is_http(&self, target: Target) -> bool {
        match target {
            Target::Resource(index) | Target::Member { family: index, .. } => {
                self.resources[index].fetch.is_some()
            }
            Target::Mutation { fetch, .. } => fetch.is_some(),
        }
    }

    /// The canonical asked arguments currently held for root resource `index`, if any.
    fn resource_asked(&self, index: usize) -> Option<&[Value]> {
        self.resources.get(index)?.held.asked.as_deref()
    }

    /// The type a reply to this target settles: the resource's or the mutation's.
    fn reply_type(&self, plan: &Plan, target: Target) -> TypesId {
        match target {
            Target::Resource(index) | Target::Member { family: index, .. } => {
                self.resources[index].ty
            }
            Target::Mutation { index, .. } => plan.mutations[self.declaration(index)].ty,
        }
    }

    /// The reply to `target`, decoded against `held`, the value a resource holds.
    fn decode(&self, plan: &Plan, target: Target, body: &[u8], held: Option<&Value>) -> Answer {
        let value = match target {
            Target::Resource(index) | Target::Member { family: index, .. } => {
                self.resources[index].decode::<PAGINATED>(plan, body, held)?
            }
            Target::Mutation { index, fetch, .. } => {
                let fetch = fetch.ok_or_else(Failure::unspecified)?;
                self.fetch_link.and_then(|link| {
                    (link.reply)(
                        plan,
                        &plan.fetches[fetch],
                        plan.mutations[self.declaration(index)].ty,
                        body,
                        None,
                    )
                })
            }
        };
        value.ok_or_else(|| self.body_failure(plan, target, body))
    }

    fn open_page_read(&mut self, index: usize, cap: Capability, lossless: bool) -> bool {
        let row = &mut self.resources[index];
        if PAGINATED && row.held.active == Some(cap)
            && pages::pages_mut(row).is_some_and(|pages| pages.open(cap, lossless))
        {
            row.held.active = None;
            return true;
        }
        false
    }

    fn open_member_read(
        &mut self,
        family: usize,
        id: usize,
        cap: Capability,
        lossless: bool,
    ) -> bool {
        MEMBERS
            && self.resources[family]
                .family_mut()
                .is_some_and(|family| family.live.open_stream(id, cap, lossless))
    }

    fn member_answer(
        &self,
        family: usize,
        id: usize,
        answer: Answer,
        prior: Option<Question>,
    ) -> Question {
        assert!(MEMBERS, "selected member delivery");
        let f = self.resources[family].family().expect("live member");
        let mut land = match prior {
            Some(Question::Family(change)) => change
                .payload
                .downcast::<members::Land>()
                .expect("member reply"),
            None => Box::new(members::Land::new(&f.live)),
            _ => unreachable!("member answers precede reasks"),
        };
        land.add(&f.live, id, answer, self.resources[family].context);
        ListChange::reply(land)
    }

    fn indexed_changes(
        &self,
        plan: &Plan,
        region: u32,
        questions: &BTreeMap<usize, Question>,
    ) -> Option<BTreeMap<usize, Value>> {
        if !MEMBERS {
            return None;
        }
        let family = members::indexed_family(plan, region)?;
        let Question::Family(change) = questions.get(&family)? else {
            return None;
        };
        let live = &self.resources[family].family()?.live;
        Some(change.get::<members::Land>()?.positions(live))
    }

    fn aggregate<'a>(&'a self, family: usize, question: Option<&'a Question>) -> Option<&'a Value> {
        if PAGINATED {
            if let Some(pages) = self.resources[family].pages() {
                return Some(pages.aggregate(question));
            }
        }
        if !MEMBERS {
            return None;
        }
        let live = &self.resources[family].family()?.live;
        Some(match question {
            Some(Question::Family(change)) => change.aggregate(live),
            _ => live.aggregate(),
        })
    }

    fn member_call_write(&mut self, index: usize, out: &mut String) -> bool {
        W != 0
            && self.resources[index]
                .family()
                .is_some_and(|family| self.writes.call_write(index, &family.live, out))
    }

    fn member_value(&self, family: usize, id: usize) -> Option<&Value> {
        if !MEMBERS {
            return None;
        }
        let f = self.resources.get(family)?.family()?;
        Some(f.live.value(id))
    }

    fn body_failure(&self, plan: &Plan, target: Target, body: &[u8]) -> Failure {
        let Some(diagnostic) = self.fetch_link.and_then(|link| link.failure) else {
            return Failure::unspecified();
        };
        let row = match target {
            Target::Resource(i) | Target::Member { family: i, .. } => {
                self.resources[i].fetch.as_ref().map(|(r, _)| r)
            }
            Target::Mutation { fetch, .. } => fetch.and_then(|i| plan.fetches.get(i)),
        };
        row.map_or_else(Failure::unspecified, |r| {
            (diagnostic.decode)(plan, r, self.reply_type(plan, target), body)
        })
    }

    fn take_calls(&mut self) -> Vec<Issued> {
        core::mem::take(&mut self.issued)
    }

    fn take_calls_to(&mut self, source: &str) -> Vec<Issued> {
        (self.issued.extract_if(.., |issued| issued.call.source == source)).collect()
    }

    #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
    fn kept_transport(
        &mut self,
        target: Option<Target>,
        old: Option<Capability>,
        turn: &mut dyn FnMut(
            Option<CapabilityRecord>,
            bool,
        ) -> Result<Option<CapabilityRecord>, exact_core::CoreVerdict>,
    ) -> Result<Option<Capability>, exact_core::CoreVerdict> {
        let next = self
            .next
            .checked_add(1)
            .ok_or(exact_core::CoreVerdict::ResourceExhausted)?;
        self.live
            .try_reserve(1)
            .map_err(|_| exact_core::CoreVerdict::ResourceExhausted)?;
        if let Some(cap) = old {
            self.retired
                .reserve_for(cap.ticket)
                .map_err(|_| exact_core::CoreVerdict::ResourceExhausted)?;
        }
        let record = turn(old.map(|c| c.record), target.is_some())?;
        if let Some(cap) = old {
            self.live.remove(&cap.ticket);
            self.retired.insert(cap.ticket);
            self.cancelled.push(cap.ticket);
            self.events.cancelled.push(cap.ticket);
        }
        if let Some((record, target)) = record.zip(target) {
            let cap = Capability {
                ticket: self.next,
                record,
            };
            self.next = next;
            self.live.insert(cap.ticket, (cap, target));
            self.events.released.push(cap.ticket);
            Ok(Some(cap))
        } else {
            Ok(None)
        }
    }

    fn take_http(&mut self) -> Vec<IssuedHttp> {
        core::mem::take(&mut self.http)
    }

    fn take_cancelled(&mut self) -> Vec<u64> {
        core::mem::take(&mut self.cancelled)
    }

    fn take_events(&mut self) -> Events {
        core::mem::take(&mut self.events)
    }

    fn reserve_failure(&mut self) -> Result<(), CoreFault> {
        Ok(self.pending_failures.try_reserve(1)?)
    }

    fn pending_failures(&self) -> &[(Target, u64, Failure)] {
        &self.pending_failures
    }

    fn settled_failures(&mut self) {
        self.pending_failures.clear();
    }

    fn spent(
        &mut self,
        cap: Capability,
        refused: Option<Failure>,
        outcome: Result<(), Option<&str>>,
    ) {
        let Some((_, target)) = self.live.remove(&cap.ticket) else {
            return;
        };
        #[cfg(exact_shared_answers)]
        {
            self.heard = true;
        }
        match target {
            Target::Resource(index) => {
                self.resources[index].held.http.finish(refused.is_none() && outcome.is_ok());
                if let Some(cause) = refused {
                    self.pending_failures.push((target, cap.ticket, cause));
                } else if !PAGINATED || self.resources[index].pages().is_none() {
                    let held = &mut self.resources[index].held;
                    if outcome.is_ok() {
                        held.answered = held.asked.clone();
                        #[cfg(exact_shared_answers)]
                        {
                            held.by = cap.ticket;
                        }
                    }
                    #[cfg(not(exact_core_no_std))]
                    {
                        held.failure = outcome.err().flatten().map(Into::into);
                    }
                }
                let row = &mut self.resources[index];
                if PAGINATED && row.pages().is_some() {
                    if outcome.is_ok() {
                        pages::pages_mut(row).unwrap().finish(cap);
                    }
                    if row.held.active != Some(cap) {
                        return;
                    }
                }
                if CALLS || ACTORS { row.reset_stream(); }
                row.held.active = None;
            }
            Target::Member { family, id } => {
                if let Some(cause) = refused {
                    self.pending_failures.push((target, 0, cause));
                } else if outcome.is_ok() {
                    // A failed read ends its iterator as its reply lands.
                    if let Some(family) = self.resources[family].family_mut() {
                        family.live.end_stream(id, cap);
                    }
                }
            }
            Target::Mutation { index, .. } => {
                if let Some(cause) = refused {
                    let seq = self.mutations[index].take_sequence(cap).unwrap_or(0);
                    self.pending_failures.push((target, seq, cause));
                }
            }
        }
    }

    fn mutations(
        &mut self,
        plan: &Plan,
        context: &exact_core::keyed::instances::Context<Value>,
        observing: &mut Vec<(usize, Weak<str>)>,
        sends: Vec<Send>,
        writes: &mut Vec<(SlotsId, Value)>,
        head: Option<usize>,
        landed: Option<(Capability, Answer)>,
    ) -> Result<Option<MutationEffects>, CoreFault> {
        if !SENDS {
            return Ok(None);
        }
        let mut sends = sends;
        let mut assigned = Vec::new();
        if !self.mutation_by_slot.is_empty() {
            assigned.extend(
                writes
                    .iter()
                    .filter_map(|(id, _)| self.mutation_by_slot.get(id).copied()),
            );
            assigned.small_sort();
            assigned.dedup();
        }
        if assigned.is_empty()
            && head.is_none()
            && sends.is_empty()
            && landed.is_none()
            && !self
                .pending_failures
                .iter()
                .any(|(t, _, _)| matches!(t, Target::Mutation { .. }))
        {
            return Ok(None);
        }
        if OWNERS != 0 {
            for index in sends.iter_mut().map(|s| &mut s.index).chain(&mut assigned) {
                let slot = plan.mutations[*index].slot;
                if plan.slot(slot).owner.is_none() {
                    continue;
                }
                let address = context.owner_address(slot.0).ok_or(CoreFault::StaleScope)?;
                if let Some((i, _)) = observing.iter().find(|(i, _)| self.declaration(*i) == *index) {
                    *index = *i;
                    continue;
                }
                if plan.mutation_status(*index).is_some() {
                    *index = self.instance(plan, *index, &address)?;
                }
                observing.push((*index, address));
            }
        }
        let changes = Data::mutations(self, plan, sends, assigned, writes, head, landed)?;
        #[cfg(exact_send_keys)]
        let keys = changes.keys(plan, |i| self.declaration(i));
        let effects = MutationEffects::from_changes::<OWNERS, F>(changes);
        #[cfg(exact_send_keys)]
        let effects = MutationEffects { keys, ..effects };
        Ok(Some(effects))
    }

    fn prepare<'a>(
        &mut self,
        plan: &Plan,
        turn: &mut Turn<'_>,
        questions: BTreeMap<usize, Question>,
        mutations: Option<MutationEffects>,
        reads: &dyn Fn(usize) -> Option<RootReads<'a>>,
    ) -> Result<Box<dyn Any>, CoreFault> {
        let bits = match mutations {
            Some(m) => *m.prepared.downcast().map_err(|_| CoreFault::InvalidPlan)?,
            None => MutationChanges::default(),
        };
        Ok(Box::new(Data::prepare(
            self, plan, turn, questions, bits, reads,
        )?))
    }

    fn install(&mut self, prepared: Box<dyn Any>, now: f64) {
        Data::install(
            self,
            *prepared
                .downcast::<Prepared<F>>()
                .expect("same source work book"),
            now,
        );
    }

    #[cfg(not(exact_core_no_std))]
    fn canonical_encode(&self, omit_cached: bool, out: &mut Vec<u8>) -> BTreeMap<u64, u64> {
        let mut ticket_map = BTreeMap::new();
        out.extend_from_slice(&(self.resources.len() as u64).to_le_bytes());
        for row in &self.resources {
            out.push(u8::from(row.held.closed));
            out.push(u8::from(row.held.unmounted));
            #[cfg(exact_rereads)]
            out.push(u8::from(row.held.reread));
            if !omit_cached {
                for args in [&row.held.asked, &row.held.answered] {
                    push_opt_bytes(out, args.as_deref().map(encode_list).as_deref());
                }
            }
            out.push(u8::from(row.held.active.is_some()));
            if let Some(cap) = row.held.active {
                push_ticket(&mut ticket_map, cap.ticket(), out);
            }
            push_opt_bytes(out, row.held.failure.as_deref().map(str::as_bytes));
            if let Some(pages) = PAGINATED.then(|| row.pages()).flatten() {
                out.push(2);
                pages.canonical_encode(omit_cached, out);
            } else if let Some(set) = MEMBERS.then(|| row.family()).flatten() {
                out.push(1);
                set.live.canonical_encode(omit_cached, &mut ticket_map, out);
            } else if let Some(sequence) = row.stream::<CALLS>() {
                out.push(3);
                out.extend_from_slice(&sequence.to_le_bytes());
            } else {
                out.push(0);
            }
        }
        out.extend_from_slice(&(self.mutations.len() as u64).to_le_bytes());
        for mutation in &self.mutations {
            mutation.canonical_encode::<OWNERS>(&mut ticket_map, out);
        }
        for (declaration, _) in self.observers.1.iter().flatten() {
            out.extend_from_slice(&(*declaration as u64).to_le_bytes());
        }
        let mut live_keys: Vec<_> = self.live.keys().copied().collect();
        live_keys.small_sort();
        for ticket in live_keys {
            let next = ticket_map.len() as u64;
            ticket_map.entry(ticket).or_insert(next);
        }
        out.extend_from_slice(&(self.pending_failures.len() as u64).to_le_bytes());
        for (target, _, failure) in &self.pending_failures {
            let (tag, a, b) = match *target {
                Target::Resource(i) => (1u8, i as u64, None),
                Target::Member { family, id } => (2, family as u64, Some(id as u64)),
                Target::Mutation { index, .. } => (3, index as u64, None),
            };
            out.push(tag);
            out.extend_from_slice(&a.to_le_bytes());
            if let Some(b) = b {
                out.extend_from_slice(&b.to_le_bytes());
            }
            push_bytes(out, &failure.report().unwrap_or(&Value::NONE).to_bytes());
        }
        let due = self.due();
        out.push(u8::from(due.is_some()));
        if let Some((at, due)) = due {
            out.extend_from_slice(&at.to_bits().to_le_bytes());
            let (tag, idx) = match due {
                Due::Then(i) => (1u8, i as u64),
                Due::Completion(i, _) => (6, i as u64),
                Due::Queue(i) => (2, i as u64),
                Due::Timer(i) => (3, i as u64),
                Due::Poll(i) => (4, i as u64),
                Due::LiveTime => (5, 0),
                #[cfg(exact_live_reads)]
                Due::Feed(i) => (7, i as u64),
                #[cfg(exact_timeouts)]
                Due::Timeout(ticket) => (8, ticket),
            };
            out.push(tag);
            out.extend_from_slice(&idx.to_le_bytes());
        }
        ticket_map
    }
}
