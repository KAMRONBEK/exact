//! The platform's own navigation, under a navigation root with no `navigate`
//! handler: the runner writes the router itself, as one commit, and the page
//! gets its batch. Back is LLP 1115 D5's; the browser's Forward and a link to
//! a declared route are LLP 1115.000 D4.3's.
use super::Host;
use exact_kernel::{CommitReceipt, ViewId};
use exact_route::Traversal;
use exact_runner::{DataSource, Event, RunnerError, Timed};

impl<D: DataSource> Host<D> {
    /// The platform's own Back from visit `id`, at `now_ms`, for the Back or
    /// Forward `delivery` when one delivers it (LLP 1038 D7).
    pub fn host_back(&mut self, id: u64, delivery: Option<u64>, now_ms: f64) -> String {
        self.own(now_ms, delivery, |host| host.runner.host_back(id))
    }

    /// The platform's own navigation to `location`, at `now_ms`, answering
    /// the Back or Forward `traversal` when one delivers it (LLP 1038 §3).
    pub fn host_go(
        &mut self,
        location: &str,
        traversal: Option<&Traversal>,
        now_ms: f64,
    ) -> String {
        let delivery = traversal.map(|t| t.delivery);
        self.own(now_ms, delivery, |host| {
            host.runner.host_go(location, traversal)
        })
    }

    /// An input that answers a Back or Forward of the session history, as
    /// [`Host::dispatch_at`] delivers one: its own action takes `traversal`.
    /// The batch that holds the input's commit, this one or a later one when
    /// the runner holds the input behind work due first, says it ran, with a
    /// `traversal` op after its `router` op (LLP 1038 D7).
    pub fn dispatch_traversal_at(
        &mut self,
        view: ViewId,
        event: Event,
        now_ms: f64,
        traversal: Traversal,
    ) -> String {
        self.now_ms = now_ms.max(self.now_ms);
        let (ran, delivery) = (self.traversed.clone(), traversal.delivery);
        let event = Event::Traversal(Box::new((event, traversal)));
        let a = (self.runner).dispatch_at_with_receipt(view, event, self.now_ms, move |_| {
            ran.lock().unwrap().push(delivery);
        });
        self.batch_for(&a.receipts, a.error.map(|e| format!("{e:?}")).as_deref())
    }

    /// One commit of the runner's own, after the work due by `now_ms`. For a
    /// Back or Forward `delivery`, its router change says so, and that work's
    /// changes go before it untagged: only the delivery's own result settles
    /// its traversal (LLP 1038 D7).
    fn own(
        &mut self,
        now_ms: f64,
        delivery: Option<u64>,
        commit: impl FnOnce(&mut Self) -> Result<Option<CommitReceipt>, RunnerError>,
    ) -> String {
        let mut a = self.runner.advance_timed(now_ms.max(self.now_ms));
        self.now_ms = a.now_ms.max(self.now_ms);
        let at_ms = self.now_ms;
        if delivery.is_some() {
            self.changes
                .extend(std::iter::from_fn(|| self.runner.take_router_change()));
        }
        match a.error.is_none().then(|| commit(self)) {
            Some(Ok(r)) => a.receipts.extend(r.map(|receipt| Timed { at_ms, receipt })),
            Some(Err(e)) => a.error = Some(e),
            None => {}
        }
        if let Some(delivery) = delivery {
            let mut own: Vec<_> = std::iter::from_fn(|| self.runner.take_router_change()).collect();
            for change in &mut own {
                change.delivery = Some(delivery);
            }
            self.changes.extend(own);
            self.traversed.lock().unwrap().push(delivery);
        }
        self.batch_for(&a.receipts, a.error.map(|e| format!("{e:?}")).as_deref())
    }

    /// The motion engine's clock, seconds (tests)
    #[cfg(test)]
    pub(crate) fn motion_now(&self) -> f64 {
        self.springs.now()
    }
}
