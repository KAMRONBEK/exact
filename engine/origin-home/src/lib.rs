//! Several windows over one origin collection (LLP 1172.009.001).
//!
//! Each window has its own engine; the partition has one writer. A [`Home`] stands between
//! them. It is a [`Collection`] itself, so the start, the pump and the orderly close of
//! `exact-origin-start` serve it as they serve one engine.
#![forbid(unsafe_code)]

use exact_collection_api::origin::{OperationId, OriginHead, OriginRefusal, StoreWhy};
use exact_collection_door::{
    CollectionOp, CollectionReply, CollectionWork, EditDelivery, EditReply,
};
use exact_core_engine::ExactApp;
use exact_engine_api::Verdict;
use exact_origin_start::Collection;
use exact_plan::collection::{CollectionPlan, SERVED};
use exact_store_api::Epoch;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Bound::{Excluded, Unbounded};
use std::sync::Arc;

pub mod threads;

/// A window's engine.
pub trait Reader: Collection {
    /// Demand the window's rows again: another window's commit moved the store's head. An
    /// engine on another thread releases that read later.
    fn read_again(&mut self);
}

/// The capability of one window's work.
#[derive(Clone, Debug)]
pub struct Of<C> {
    window: u64,
    inner: C,
}

/// The engines of an app's windows, and the order in which their work reaches the writer.
///
/// An engine takes itself for the partition's only writer: it judges by the head which of
/// its edits a window of rows holds. Each engine is therefore told a head of its own, which
/// counts only its own commits, and the home stamps the partition's head and operation id
/// when it posts an edit.
///
/// A home stays on one thread. An engine on another thread has a [`threads::Remote`] there.
/// A window's wake runs in a call into the home, so it asks for a later pump.
pub struct Home<E: Reader> {
    app: Arc<ExactApp>,
    epoch: Epoch,
    windows: BTreeMap<u64, Window<E>>,
    /// The window whose engine was lent last, its admitted edits not queued yet.
    lent: Option<u64>,
    /// The window of each admitted edit not yet posted, in the order they were admitted.
    order: VecDeque<u64>,
    /// The partition's head, from its open on.
    head: Option<OriginHead>,
    /// Edits posted so far. The writer lives no longer than its home, so with its epoch
    /// each count names one operation.
    edits: u64,
    open: Option<u64>,
    edit: Option<Posted>,
    read: Option<u64>,
    /// The window whose read was posted last.
    turn: u64,
    /// The writer answered that it needs recovery: nothing more is posted to it.
    fenced: bool,
    ending: bool,
    /// Edits refused with no window to show it.
    unshown: usize,
    /// Windows an answer reached since the last wake.
    woken: BTreeSet<u64>,
    #[cfg(test)]
    seed: tests::Seed,
}

struct Posted {
    window: u64,
    /// The id the window's engine knows the edit by, and the partition's.
    own: OperationId,
    op: OperationId,
    expected: OriginHead,
}

struct Window<E: Reader> {
    engine: E,
    /// The head this window is told: the one it opened at, and one more for each commit of
    /// its own.
    head: Option<OriginHead>,
    /// A commit of another window that its rows do not hold yet.
    behind: Option<u64>,
    open: Option<CollectionWork<E::Capability>>,
    edit: Option<CollectionWork<E::Capability>>,
    read: Option<CollectionWork<E::Capability>>,
    /// Admitted edits without an outcome, as last counted.
    unsaved: usize,
    /// Its window closed; the engine stays until its edits have their outcomes.
    closed: bool,
}

impl<E: Reader> Window<E> {
    fn collect(&mut self) {
        for work in self.engine.take_collection_work() {
            let slot = match work.op {
                CollectionOp::Open { .. } => &mut self.open,
                CollectionOp::Edit(_) => &mut self.edit,
                // A newer demand supersedes an unposted read, whose answer nothing awaits.
                CollectionOp::Read { .. } => &mut self.read,
                CollectionOp::Replace { .. } | CollectionOp::CommitPage(_) => {
                    unreachable!("a home admits only an origin collection")
                }
            };
            *slot = Some(work);
        }
    }

    fn wants_rows(&self) -> bool {
        !self.closed && self.head.is_some() && (self.read.is_some() || self.behind.is_some())
    }
}

impl<E: Reader> Home<E> {
    /// A home for the windows of `app` over `plan`'s collection, with none yet, at the epoch
    /// of its writer. A collection that a source serves is refused: its engine stores whole
    /// replies, not edits.
    pub fn new(app: Arc<ExactApp>, plan: &CollectionPlan, epoch: Epoch) -> Result<Self, String> {
        let declaration = plan.declaration();
        if declaration.authority == SERVED {
            return Err(format!(
                "collection {:?}: one window can show a collection that a source serves",
                declaration.name
            ));
        }
        Ok(Self {
            app,
            epoch,
            windows: BTreeMap::new(),
            lent: None,
            order: VecDeque::new(),
            head: None,
            edits: 0,
            open: None,
            edit: None,
            read: None,
            turn: 0,
            fenced: false,
            ending: false,
            unshown: 0,
            woken: BTreeSet::new(),
            #[cfg(test)]
            seed: tests::Seed::None,
        })
    }

    /// The writer's epoch, which every window's engine opens at.
    pub fn epoch(&self) -> Epoch {
        self.epoch
    }

    /// Add the engine of window `id`, its session in the app, at [`Self::epoch`].
    pub fn attach(&mut self, id: u64, engine: E) {
        let window = Window {
            engine,
            head: None,
            behind: None,
            open: None,
            edit: None,
            read: None,
            unsaved: 0,
            closed: false,
        };
        let old = self.windows.insert(id, window);
        debug_assert!(old.is_none(), "a session id names one window");
    }

    /// The engine of an open window.
    pub fn window(&self, id: u64) -> Option<&E> {
        let window = self.windows.get(&id).filter(|window| !window.closed)?;
        Some(&window.engine)
    }

    /// The engine of an open window, to call into. The next call of the home queues the edits
    /// that it admitted, so they take their place after every edit admitted before, in any
    /// window. The host then posts what is released.
    pub fn engine(&mut self, id: u64) -> Option<&mut E> {
        self.returned();
        let window = self.windows.get_mut(&id).filter(|window| !window.closed)?;
        self.lent = Some(id);
        Some(&mut window.engine)
    }

    /// Whether the writer has answered all that window `id` asked to read, whatever the
    /// other windows wait for.
    pub fn read_landed(&self, id: u64) -> bool {
        self.read != Some(id)
            && (self.windows.get(&id))
                .is_some_and(|window| window.head.is_some() && window.read.is_none())
    }

    /// Call into each open window's engine in turn.
    pub fn each(&mut self, mut call: impl FnMut(&mut E)) {
        let ids: Vec<_> = self.windows.keys().copied().collect();
        for id in ids {
            self.engine(id).map(&mut call);
        }
    }

    /// Queue what the engine lent last admitted.
    fn returned(&mut self) {
        if let Some(id) = self.lent.take() {
            self.admitted(id);
        }
    }

    /// The open windows.
    pub fn windows(&self) -> impl Iterator<Item = u64> + '_ {
        let open = self.windows.iter().filter(|(_, window)| !window.closed);
        open.map(|(id, _)| *id)
    }

    /// Window `id` closed. Its admitted edits are still saved.
    pub fn close(&mut self, id: u64) {
        self.returned();
        let Some(window) = self.windows.get_mut(&id).filter(|window| !window.closed) else {
            return;
        };
        window.closed = true;
        self.unshown += window.engine.rollbacks_owed();
        #[cfg(test)]
        if self.seed == tests::Seed::ClosesAtOnce {
            self.windows.remove(&id);
            self.order.retain(|window| *window != id);
        }
        self.woken.remove(&id);
        self.forget(id);
    }

    /// Queue the edits that window `id` admitted since it was last counted. Edits that left
    /// with their engine, which admitted them last, leave the order.
    fn admitted(&mut self, id: u64) {
        let Some(window) = self.windows.get_mut(&id) else {
            return;
        };
        let unsaved = window.engine.unsaved();
        let admitted = unsaved.saturating_sub(window.unsaved);
        let mut left = window.unsaved.saturating_sub(unsaved);
        window.unsaved = unsaved;
        while let Some(at) = (left > 0)
            .then(|| self.order.iter().rposition(|window| *window == id))
            .flatten()
        {
            self.order.remove(at);
            left -= 1;
        }
        self.order.extend(std::iter::repeat_n(id, admitted));
    }

    /// Drop a closed window once each of its edits has an outcome.
    fn forget(&mut self, id: u64) {
        if (self.windows.get(&id)).is_some_and(|window| window.closed && window.unsaved == 0) {
            self.windows.remove(&id);
        }
    }

    /// The window's own answer to the posted edit, or none when the edit is not its.
    fn settle(&mut self, id: u64, delivery: EditDelivery) -> Option<EditDelivery> {
        let posted = self.edit.take_if(|posted| posted.window == id)?;
        let window = self.windows.get_mut(&id)?;
        let own = window.head.as_mut()?;
        let follows = |head: &OriginHead| {
            posted.expected.seq.checked_add(1) == Some(head.seq) && head.last_op == Some(posted.op)
        };
        let answer = match delivery {
            EditDelivery::Answer(EditReply::Committed { op, head })
                if op == posted.op && follows(&head) =>
            {
                *own = OriginHead {
                    seq: own.seq + 1,
                    last_op: Some(posted.own),
                };
                let told = *own;
                self.head = Some(head);
                for (_, other) in self.windows.iter_mut().filter(|(other, _)| **other != id) {
                    other.behind = Some(head.seq);
                }
                EditReply::Committed {
                    op: posted.own,
                    head: told,
                }
            }
            EditDelivery::Answer(EditReply::Refused { op, why }) if op == posted.op => {
                EditReply::Refused {
                    op: posted.own,
                    why,
                }
            }
            // The outcome is unknown, or the answer is not this edit's: the head is unknown.
            _ => {
                self.fence(Some(id));
                return Some(EditDelivery::Reconcile { op: posted.own });
            }
        };
        self.windows.get_mut(&id)?.unsaved -= 1;
        Some(EditDelivery::Answer(answer))
    }

    /// Stop posting. Every window but `except` learns it from its next read.
    fn fence(&mut self, except: Option<u64>) {
        if !std::mem::replace(&mut self.fenced, true) {
            for (id, window) in &mut self.windows {
                window.behind = (Some(*id) != except).then_some(u64::MAX);
            }
        }
    }

    fn may_read(&self) -> bool {
        #[cfg(test)]
        if self.seed == tests::Seed::StraightReads {
            return true;
        }
        self.read.is_none()
    }

    /// Hand `reply` to the window's engine and queue what it admitted there.
    fn hand(&mut self, id: u64, capability: &E::Capability, reply: CollectionReply) -> Verdict {
        #[cfg(test)]
        let id = self.seed.receiver(id, &reply);
        let Some(window) = self.windows.get_mut(&id) else {
            return Verdict::OwnerGone;
        };
        let verdict = window.engine.deliver_collection(capability, reply);
        let wakes = !window.closed;
        #[cfg(test)]
        let wakes = wakes && self.seed != tests::Seed::Silent;
        if wakes {
            self.woken.insert(id);
        }
        self.admitted(id);
        self.forget(id);
        verdict
    }

    /// Answer every window's released work as a fenced writer does. An engine that waits for
    /// a lost commit releases no more edits: they stay unsaved in its window.
    fn refuse(&mut self) {
        self.order.clear();
        loop {
            self.windows.values_mut().for_each(Window::collect);
            let mut windows = self.windows.iter_mut();
            let Some((&id, window)) = windows.find(|(_, window)| {
                window.open.is_some() || window.edit.is_some() || window.wants_rows()
            }) else {
                return;
            };
            if window.behind.take().is_some() && !window.closed {
                window.engine.read_again();
                window.collect();
            }
            let why = OriginRefusal::RecoveryRequired;
            let closed = window.closed;
            if let Some(CollectionWork { capability, op }) = window.edit.take() {
                let CollectionOp::Edit(edit) = op else {
                    unreachable!("the edit's slot holds an edit")
                };
                window.unsaved -= 1;
                self.unshown += usize::from(closed || self.ending);
                let refused = EditReply::Refused { op: edit.op, why };
                let reply = CollectionReply::Edited(EditDelivery::Answer(refused));
                self.hand(id, &capability, reply);
            } else if let Some(work) = window.open.take() {
                self.hand(id, &work.capability, CollectionReply::Opened(Err(why)));
            } else if let Some(work) = window.read.take() {
                self.hand(id, &work.capability, CollectionReply::Read(Err(why)));
            }
        }
    }

    /// The next work for the writer, at most one of each kind until its answer.
    fn post(&mut self) -> Vec<CollectionWork<Of<E::Capability>>> {
        let mut posts = Vec::new();
        let mut post = |window, work: CollectionWork<E::Capability>| {
            let inner = work.capability;
            posts.push(CollectionWork {
                capability: Of { window, inner },
                op: work.op,
            })
        };
        if self.open.is_none() {
            let mut windows = self.windows.iter_mut();
            if let Some((id, work)) = windows.find_map(|(id, w)| Some((*id, w.open.take()?))) {
                self.open = Some(id);
                post(id, work);
            }
        }
        while let (None, Some(head)) = (&self.edit, self.head) {
            #[cfg(test)]
            self.seed.reorder(&mut self.order);
            let Some(&window) = self.order.front() else {
                break;
            };
            let released = (self.windows.get_mut(&window)).and_then(|w| w.edit.take());
            #[cfg(test)]
            self.seed.unreleased(released.is_none(), &mut self.order);
            // An engine on another thread releases its next edit after it heard the last
            // answer. The edit keeps its place until then, and the edits behind it wait.
            let Some(mut work) = released else {
                break;
            };
            self.order.pop_front();
            let CollectionOp::Edit(edit) = &mut work.op else {
                unreachable!("the edit's slot holds an edit")
            };
            // Wrapping would take 2^64 edits.
            self.edits += 1;
            let op = OperationId {
                epoch: self.epoch,
                counter: self.edits,
            };
            #[cfg(test)]
            let op = self.seed.op(op, edit.op);
            let own = std::mem::replace(&mut edit.op, op);
            edit.expected_head = head;
            self.edit = Some(Posted {
                window,
                own,
                op,
                expected: head,
            });
            post(window, work);
        }
        // The windows take turns, so one that reads often does not hold up the others.
        #[cfg(test)]
        if self.seed == tests::Seed::NoTurns {
            self.turn = 0;
        }
        while self.may_read() {
            let after = self.windows.range((Excluded(self.turn), Unbounded));
            let mut windows = after.chain(self.windows.range(..=self.turn));
            let Some((&id, _)) = windows.find(|(_, window)| window.wants_rows()) else {
                break;
            };
            let window = self.windows.get_mut(&id).expect("found");
            if window.read.is_none() {
                window.engine.read_again();
                window.collect();
            }
            match window.read.take() {
                Some(work) => {
                    #[cfg(test)]
                    if self.seed == tests::Seed::StraightReads {
                        window.behind = None;
                    }
                    (self.read, self.turn) = (Some(id), id);
                    post(id, work);
                }
                // Its engine reads no more, or releases the read later.
                None => window.behind = None,
            }
        }
        posts
    }
}

/// Whether `why` holds for the writer's handle, and so for every later post.
fn fences(why: &OriginRefusal) -> bool {
    use StoreWhy::{OpenAsCurrentWriter, ReopenStore, RestoreIntactStore};
    matches!(
        why,
        OriginRefusal::RecoveryRequired
            | OriginRefusal::Damaged
            | OriginRefusal::Store(OpenAsCurrentWriter | ReopenStore | RestoreIntactStore)
    )
}

impl<E: Reader> Collection for Home<E> {
    type Capability = Of<E::Capability>;

    fn opening(&mut self) -> Option<CollectionWork<Self::Capability>> {
        let (&window, first) = self.windows.iter_mut().next()?;
        let CollectionWork { capability, op } = first.engine.opening()?;
        let capability = Of {
            window,
            inner: capability,
        };
        Some(CollectionWork { capability, op })
    }

    fn take_collection_work(&mut self) -> Vec<CollectionWork<Self::Capability>> {
        self.returned();
        let fenced = self.fenced;
        #[cfg(test)]
        let fenced = fenced && self.seed != tests::Seed::PostsFenced;
        let posts = if fenced {
            self.refuse();
            Vec::new()
        } else {
            self.windows.values_mut().for_each(Window::collect);
            self.post()
        };
        for id in std::mem::take(&mut self.woken) {
            self.app.wake_window(id);
        }
        posts
    }

    fn deliver_collection(
        &mut self,
        capability: &Self::Capability,
        reply: CollectionReply,
    ) -> Verdict {
        self.returned();
        let Of { window: id, inner } = capability;
        let id = *id;
        let refused = match &reply {
            CollectionReply::Opened(Err(why))
            | CollectionReply::Read(Err(why))
            | CollectionReply::Edited(EditDelivery::Answer(EditReply::Refused { why, .. })) => {
                fences(why)
            }
            _ => false,
        };
        let closed = self.windows.get(&id).is_none_or(|window| window.closed);
        #[cfg(test)]
        let refused = refused && !(closed && self.seed == tests::Seed::DeafToClosed);
        if refused {
            self.fence(None);
        }
        let (reply, unsaved) = match reply {
            CollectionReply::Opened(opened) => {
                if self.open.take_if(|open| *open == id).is_none() {
                    return Verdict::Consumed;
                }
                if let Ok(head) = opened {
                    self.head = Some(head);
                    if let Some(window) = self.windows.get_mut(&id) {
                        window.head = Some(head);
                    }
                }
                (CollectionReply::Opened(opened), false)
            }
            CollectionReply::Edited(delivery) => {
                let Some(settled) = self.settle(id, delivery) else {
                    return Verdict::Consumed;
                };
                let refused = matches!(&settled, EditDelivery::Answer(EditReply::Refused { .. }));
                (CollectionReply::Edited(settled), refused)
            }
            CollectionReply::Read(rows) => {
                let taken = self.read.take_if(|read| *read == id).is_some();
                #[cfg(test)]
                let taken = taken || self.seed == tests::Seed::StraightReads;
                if !taken {
                    return Verdict::Consumed;
                }
                let Some(window) = self.windows.get_mut(&id).filter(|_| !closed) else {
                    return Verdict::OwnerGone;
                };
                #[cfg(test)]
                self.seed.before_rows(window);
                // An engine takes only the answer to its last read, and it reads again after
                // a commit of its own, so rows told this head hold each of its commits.
                let rows = match (rows, window.head) {
                    (Ok(mut rows), Some(told)) => {
                        window.behind = window.behind.filter(|head| *head > rows.head.seq);
                        rows.head = told;
                        #[cfg(test)]
                        self.seed.told(&mut rows.head, self.edit.as_ref(), id);
                        Ok(rows)
                    }
                    (rows, _) => {
                        window.behind = None;
                        rows
                    }
                };
                (CollectionReply::Read(rows), false)
            }
            CollectionReply::Replaced(_) | CollectionReply::Paged(_) => {
                return Verdict::ReplyRefused;
            }
        };
        let verdict = self.hand(id, inner, reply);
        if closed && unsaved {
            // Counted here, so the caller does not count it as a refusal a window can show.
            self.unshown += 1;
            return Verdict::OwnerGone;
        }
        verdict
    }

    fn close_served(&mut self) {
        self.ending = true;
    }

    fn unsaved(&self) -> usize {
        let unsaved = self.windows.values().map(|window| window.engine.unsaved());
        self.unshown + unsaved.sum::<usize>()
    }

    fn unconfirmed(&self) -> usize {
        let windows = self.windows.values();
        windows.map(|window| window.engine.unconfirmed()).sum()
    }

    fn rollbacks_owed(&self) -> usize {
        let open = self.windows.values().filter(|window| !window.closed);
        open.map(|window| window.engine.rollbacks_owed()).sum()
    }

    fn unstored_replies(&self) -> usize {
        0
    }

    fn unshown_refusals(&self) -> usize {
        0
    }
}

#[cfg(test)]
mod tests;
