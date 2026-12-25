//! Authorize, deliver and report a reply from its own turn.
use super::*;
use crate::test_faults::{fetch_word, Faults, Held, Hit, Release, Table};

#[derive(Default)]
pub(super) struct Deferred {
    pub(super) burst: bool,
    pub(super) collected: bool,
    replies: Vec<Pending>,
}

enum Pending {
    Carrier(CapabilityInfo, Reply),
    Fixture(CapabilityInfo, Reply),
}

impl<E: Carries + crate::Resolved + crate::Provenance> State<E> {
    pub(super) fn answer_report(
        &mut self,
        capability: CapabilityInfo,
        reply: Reply,
    ) -> api::DeliveryReport {
        let turn = self.turns();
        let ticket = capability.ticket;
        let verdict = self.answer(capability, reply);
        let refusal = if matches!(verdict, Verdict::CommitRefused | Verdict::ReplyRefused) {
            self.engine
                .turns(turn)
                .into_iter()
                .find(|turn| turn.cause == Cause::Deliver(ticket))
                .and_then(|turn| self.engine.detail(turn.index))
                .and_then(|detail| detail.refusal)
        } else {
            None
        };
        api::DeliveryReport { verdict, refusal }
    }

    pub(super) fn answer(&mut self, capability: CapabilityInfo, reply: Reply) -> Verdict {
        match self.authorize(&capability) {
            Ok(held) => self.land(capability.ticket, held.clone(), reply),
            Err(verdict) => {
                if verdict == Verdict::OwnerGone && capability.owner == 0 {
                    self.offer_current(&capability);
                }
                verdict
            }
        }
    }

    pub(super) fn land(&mut self, ticket: Ticket, held: E::Capability, reply: Reply) -> Verdict {
        if self.test_work.is_some() && self.test_live(ticket) {
            let work = &self.books.held[&ticket].1;
            if let Some(ready) = self.sends.replies(&work.target) {
                if ready.iter().any(|(cap, _)| cap.ticket == ticket) {
                    return Verdict::Consumed;
                }
                ready.push((work.capability.clone(), reply));
                return Verdict::Delayed;
            }
        }
        let mut saved = None;
        let landed = self
            .engine
            .deliver_recorded(&held, reply, |reply| saved = Some(reply.clone()));
        match landed {
            Err(refused) => {
                if self.engine.next_turn_index() > self.turns() {
                    self.absorb(None);
                }
                refused
            }
            Ok(verdict) => {
                self.books.outstanding.remove(&ticket);
                let reply = saved.expect("admitted reply has no journal record");
                self.absorb(Some((ticket, Entry::Deliver(ticket, Some(reply)))));
                self.record_test_failure(ticket, verdict);
                verdict
            }
        }
    }

    pub fn enable_test_work(&mut self, table: &Table) {
        self.deferred = table.before_data.then(Deferred::default);
        self.pending_failures = table.watch_failures.then(|| Ok(Vec::new()));
        self.test_work = Some(std::mem::take(&mut self.work));
    }

    /// Observe each release once, independently of when its reply lands.
    pub fn serve_fetches(&mut self, faults: &Faults) -> bool {
        faults.lock().held_fetches(self.fetches.take_met());
        let mut served = false;
        for mut work in std::mem::take(self.test_work.as_mut().expect("test session")) {
            let mut table = faults.lock();
            let ticket = work.capability.ticket;
            if work.headers.iter().any(|(_, v)| v.contains('\u{1}')) {
                let seal = self.engine.read_engine().account_seal().unwrap_or_default();
                match table.secrets.sign(&work.headers, seal) {
                    Ok(labels) => {
                        table.secret_headers.insert(ticket, labels);
                    }
                    Err(unsigned) => {
                        if unsigned.absent {
                            table.unsigned.insert(ticket);
                        }
                        if self.test_live(ticket) {
                            let reply = Reply::Failed {
                                kind: exact_engine_api::FailureKind::Refused,
                                message: unsigned.why,
                            };
                            if let Err(why) = self.test_delivery(ticket, reply, false) {
                                table.error(why);
                            }
                            served = true;
                        }
                        continue;
                    }
                }
            }
            let live = self.test_live(ticket);
            if live && !self.subscribe(ticket, &table) {
                served |= table.deliver(Release::Fetch(&work), |reply, fixture| {
                    self.test_delivery(ticket, reply, fixture)
                });
            } else {
                if live {
                    work.headers
                        .push(("Accept".into(), "text/event-stream".into()));
                }
                table.observe_fetch(&work);
            }
            self.work.push(work);
        }
        if self.asked.is_empty() && self.streams.is_empty() {
            return served;
        }
        let mut table = faults.lock();
        if !table.streams.is_empty() {
            for ticket in std::mem::take(&mut self.asked) {
                if self.test_live(ticket) && !self.subscribe(ticket, &table) {
                    self.asked.push(ticket);
                }
            }
            served |= self.serve_stream(&mut table);
        }
        served
    }

    pub fn test_live(&self, ticket: Ticket) -> bool {
        self.books.outstanding.contains(&ticket)
    }

    /// A second delivery can clear this failure before the driver reads the next step.
    pub(super) fn record_test_failure(&mut self, ticket: Ticket, verdict: Verdict) {
        let Some(Ok(events)) = &mut self.pending_failures else {
            return;
        };
        if !matches!(verdict, Verdict::Accepted | Verdict::ReplyRefused) {
            return;
        }
        match self.engine.test_failure(&self.books.held[&ticket].1) {
            Ok(Some(failure)) => events.push(failure),
            Ok(None) => {}
            Err(why) => self.pending_failures = Some(Err(why)),
        }
    }

    pub(super) fn test_failures(&mut self) -> Result<Vec<api::TestFailure>, String> {
        match &mut self.pending_failures {
            Some(Ok(events)) => Ok(std::mem::take(events)),
            Some(Err(why)) => Err(why.clone()),
            None => Err("reading failures requires an authored failure assertion".into()),
        }
    }

    /// Keep what a TypeScript call requested in the batch it was made in.
    pub fn sent(&mut self, requests: &mut Vec<Seen>) {
        self.work.append(requests);
    }

    /// Leave a call pending because its HTTP reply is withheld.
    pub fn withhold(&mut self, ticket: Ticket) {
        self.withheld.insert(ticket);
    }

    /// Withheld calls wait for HTTP, so a replay reads them as outstanding too.
    pub(super) fn outstanding(&self) -> Vec<Seen> {
        let calls = self.withheld.intersection(&self.books.outstanding);
        let calls = calls.map(|ticket| self.books.held[ticket].1.clone());
        self.books.outstanding().into_iter().chain(calls).collect()
    }

    pub fn hold_browser(&mut self, ticket: Ticket) -> bool {
        let target = &self.books.held[&ticket].1.target;
        let plan = self.engine.read_engine().plan();
        plan.mutations.iter().any(|m| plan.str(m.name) == target) && self.browsers.insert(ticket)
    }

    pub(super) fn test_schedule(&self) -> Result<api::TestSchedule, String> {
        self.require_test()?;
        Ok(api::TestSchedule {
            next: self.test_deadline(),
            held_sends: self.sends.counts(),
        })
    }

    pub(super) fn drop_cancelled_replies(&mut self) {
        let live = &self.books.outstanding;
        self.streams.retain(|ticket, _| live.contains(ticket));
        self.fetches.retain_live(live);
        self.sends.retain_live(live, |ticket, reply| {
            if self.books.is_call(&ticket) {
                self.saved_calls.insert(ticket, reply);
            }
        });
    }

    /// Defer or release the replies that a test step names.
    pub(super) fn hold_replies(&mut self, op: Op) -> Result<Answer, Refused> {
        if self.require_test().is_err() {
            return Ok(Answer::Verdict(Verdict::AppRefused));
        }
        match op {
            Op::TestSend { slot, defer } => self.test_send(slot, defer),
            Op::TestDeferFetch(selector) => self.fetches.defer(selector),
            Op::TestReleaseFetch { selector, times } => self.release_fetch(&selector, times),
            _ => unreachable!("only a deferral or a release holds replies"),
        }
        .map_err(|why| Refused::new(Code::Malformed, why))?;
        Ok(Answer::Verdict(Verdict::Accepted))
    }

    pub(super) fn test_send(&mut self, slot: String, defer: bool) -> Result<(), String> {
        let plan = self.engine.read_engine().plan();
        let declares = |name: &str| name.split('#').next() == Some(&slot);
        if !(plan.mutations.iter()).any(|m| declares(plan.str(m.name))) {
            return Err(format!(
                "No component has a mutation `{slot}`. In `send saved = save()`, the name is `saved`."
            ));
        }
        if defer {
            return self.sends.defer(slot);
        }
        let held = self.sends.release(&slot)?;
        self.land_held(held, &format!("send {slot}"))
    }

    /// A reply to a mutation whose send is also deferred waits for `release send`.
    fn release_fetch(
        &mut self,
        selector: &api::FetchSelector,
        times: Option<u32>,
    ) -> Result<(), String> {
        let held = self.fetches.release(selector, times)?;
        self.land_held(held, &fetch_word(selector))
    }

    fn land_held(&mut self, held: Held, what: &str) -> Result<(), String> {
        // A continuation can cancel another reply or start a queued send.
        for (capability, reply) in held {
            if self.test_live(capability.ticket) {
                let verdict = self.answer(capability, reply);
                if !verdict.delivered() && verdict != Verdict::Delayed {
                    return Err(format!("Could not release {what} ({verdict:?})"));
                }
            }
        }
        Ok(())
    }

    pub(super) fn dismiss_browser(&mut self) -> Verdict {
        let mut live = self.browsers.intersection(&self.books.outstanding);
        let Some(&ticket) = live.next() else {
            return Verdict::Dropped;
        };
        if live.next().is_some() {
            return Verdict::AppRefused;
        }
        self.browsers.remove(&ticket);
        let value = exact_plan::Value::record(vec![exact_plan::Value::str("dismissed")]);
        self.answer(
            self.books.held[&ticket].1.capability.clone(),
            Reply::Called(Ok(value.to_bytes())),
        )
    }

    pub fn waiting_for_calls(&self) -> bool {
        self.deferred.is_none()
            && self.books.outstanding.iter().any(|t| {
                self.books.is_call(t)
                    && !self.streams.contains_key(t)
                    && !self.browsers.contains(t)
                    && !self.withheld.contains(t)
                    && !self.sends.holds(&self.books.held[t].1)
            })
    }

    /// Deliver only to the verified release the carrier was asked for.
    pub fn called(&mut self, epoch: u64, ticket: Ticket, reply: Reply) -> bool {
        let Some((capability, seen)) = self.books.held.get(&ticket) else {
            return false;
        };
        if seen.capability.generation != epoch
            || seen.method != CALL
            || !self.dispatched_calls.contains(&ticket)
        {
            return false;
        }
        let live = self.books.outstanding.contains(&ticket);
        #[cfg(test)]
        let live = live || self.seed == Some(crate::calls_tests::Seed::AppliesLate);
        if !live {
            if self.books.retired.contains(&ticket) {
                // This is the carrier's completed execution. Keep its outcome for a
                // rewind of that release. A retired answer has no delivery journal entry.
                self.saved_calls.entry(ticket).or_insert(reply);
            }
            return false;
        }
        if let Some(pending) = &mut self.deferred {
            pending
                .replies
                .push(Pending::Carrier(seen.capability.clone(), reply));
            return false;
        }
        self.land(ticket, capability.clone(), reply) != Verdict::Delayed
    }

    pub fn release_data(&mut self, until: &Until, faults: &Faults) {
        match until {
            Until::TestData => {}
            Until::TestState { .. } if self.deferred.is_some() && self.holds(until).is_err() => {}
            _ => return,
        }
        let Some(held) = self.deferred.take() else {
            return;
        };
        for pending in held.replies {
            match pending {
                Pending::Carrier(cap, reply) if self.books.is_call(&cap.ticket) => {
                    self.called(cap.generation, cap.ticket, reply);
                }
                // A request the case could not sign has a refusal and no fixture.
                Pending::Carrier(cap, reply) if self.test_live(cap.ticket) => {
                    if let Err(why) = self.inject(cap, reply) {
                        faults.lock().error(why);
                    }
                }
                Pending::Fixture(cap, reply) if self.test_live(cap.ticket) => {
                    let mut table = faults.lock();
                    match self.inject(cap, reply.clone()) {
                        Ok(work) => table.hits.push(Hit { work, reply }),
                        Err(why) => table.error(why),
                    }
                }
                Pending::Carrier(..) | Pending::Fixture(..) => {}
            }
        }
        if held.collected {
            self.collected();
        }
    }

    pub fn test_delivery(
        &mut self,
        ticket: Ticket,
        reply: Reply,
        fixture: bool,
    ) -> Result<Option<Seen>, String> {
        let capability = self.books.held[&ticket].1.capability.clone();
        // Only a burst holds explicit faults and synchronous module replies.
        if let Some(held) = self
            .deferred
            .as_mut()
            .filter(|d| d.burst || matches!(reply, Reply::Response { .. }))
        {
            held.replies.push(if fixture {
                Pending::Fixture(capability, reply)
            } else {
                Pending::Carrier(capability, reply)
            });
            return Ok(None);
        }
        self.inject(capability, reply).map(Some)
    }

    fn inject(&mut self, capability: CapabilityInfo, reply: Reply) -> Result<Seen, String> {
        let ticket = capability.ticket;
        if !self.books.is_call(&ticket) {
            let work = &self.books.held[&ticket].1;
            if let Some(held) = self.fetches.matching(work) {
                held.push((capability, reply));
                return Ok(work.clone());
            }
        }
        let verdict = self.answer(capability, reply);
        if verdict.delivered() || verdict == Verdict::Delayed {
            Ok(self.books.held[&ticket].1.clone())
        } else {
            Err(format!("the door refused the test reply: {verdict:?}"))
        }
    }
}
