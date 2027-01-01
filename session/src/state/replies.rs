//! Authorize, deliver and report a reply from its own turn.
use super::*;
use crate::test_faults::{Faults, Held, Hit, Ready, Release, Table};

#[derive(Default)]
pub(super) struct Deferred {
    pub(super) burst: bool,
    pub(super) collected: bool,
    replies: Vec<Pending>,
}

/// A request from `app.ts` that waits for `exact answer`.
pub(super) struct Asking {
    id: u64,
    work: Seen,
    /// Whether a command has reported it.
    reported: bool,
}

enum Pending {
    Carrier(CapabilityInfo, Reply),
    Fixture(CapabilityInfo, Reply),
    /// The reply to a numbered request from `app.ts`.
    Request(Seen, Reply, u64),
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl<E: Carries + crate::Resolved + crate::Provenance> crate::scripts::Door for State<E> {
    fn live(&self, ticket: Ticket) -> bool {
        self.test_live(ticket)
    }

    fn publish(&mut self, ticket: Ticket, read: exact_js_ibex::actor::ActorRead) -> bool {
        use exact_core_engine::StreamTurn;
        use exact_js_ibex::actor::ActorRead;
        let (cap, _) = &self.books.held[&ticket];
        let event = match read {
            ActorRead::Open => StreamTurn::ActorRead,
            ActorRead::Value(bytes) => {
                let Ok(value) = exact_plan::Value::from_bytes(&bytes) else {
                    return false;
                };
                StreamTurn::Sample(value)
            }
            ActorRead::End => StreamTurn::End(None, None),
        };
        let verdict = self.engine.test_stream(cap, &event);
        if matches!(event, StreamTurn::End(..)) && verdict == Verdict::Accepted {
            self.books.outstanding.remove(&ticket);
        }
        self.absorb(Some((ticket, Entry::Stream(ticket, event))));
        verdict == Verdict::Accepted
    }

    fn reads(&mut self, ticket: Ticket, source: String, args: Vec<u8>) {
        self.reads.push((ticket, source, args));
    }

    fn epoch(&self) -> ActorEpoch {
        self.actor_epoch()
    }

    fn awaiting_account(&self) -> bool {
        self.account_epoch != 0
            && self
                .books
                .outstanding
                .iter()
                .any(|ticket| self.books.held[ticket].1.url == "exactAccount")
    }

    fn now_ms(&self) -> f64 {
        self.engine.read_engine().now_ms()
    }

    fn request(&mut self, work: Seen, id: u64, faults: Option<&Faults>) -> Option<Reply> {
        let Some(faults) = faults else {
            self.asking = Some(Asking {
                id,
                work,
                reported: false,
            });
            return None;
        };
        let reply = faults.lock().send(&work);
        self.work.push(work.clone());
        let reply = match reply {
            Ok(reply) => reply,
            // The function fails as it would on a lost connection.
            Err(message) => {
                let kind = exact_engine_api::FailureKind::Network;
                return Some(Reply::Failed { kind, message });
            }
        };
        if let Some(held) = &mut self.deferred {
            held.replies.push(Pending::Request(work, reply, id));
            return None;
        }
        self.held_replies.hold(&work, reply, Some(id)).err()
    }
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
        if matches!(reply, Reply::Response { .. } | Reply::Failed { .. }) {
            let of_call = |asking: &mut Asking| asking.work.capability.ticket == ticket;
            if let Some(Asking { id, work, .. }) = self.asking.take_if(of_call) {
                self.released.push_back(Ready {
                    capability: work.capability,
                    reply,
                    request: Some(id),
                });
                return Verdict::Accepted;
            }
        }
        if self.test_work.is_some() && self.test_live(ticket) {
            let work = &self.books.held[&ticket].1;
            if let Some(ready) = self.sends.replies(&work.target) {
                if ready.iter().any(|r| r.capability.ticket == ticket) {
                    return Verdict::Consumed;
                }
                ready.push(Ready {
                    capability: work.capability.clone(),
                    reply,
                    request: None,
                });
                return Verdict::Delayed;
            }
        }
        let reply = match self.actor_calls.remove(&ticket) {
            Some((asked, source)) if asked != self.actor_epoch() => {
                let event = exact_core_engine::StreamTurn::RetryActorRead;
                if self.engine.test_stream(&held, &event) == Verdict::Accepted {
                    self.absorb(Some((ticket, Entry::Stream(ticket, event))));
                    return Verdict::Accepted;
                }
                crate::carried::retired(&source)
            }
            _ => reply,
        };
        self.name_window_account(ticket, &reply);
        let changes_account = self.test_work.is_some()
            && matches!(
                self.books.held[&ticket].1.url.as_str(),
                "exactSignIn" | "exactSignOut"
            );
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
                let answered = matches!(&reply, Reply::Called(Ok(_)));
                if changes_account {
                    let source = &self.books.held[&ticket].1.url;
                    let plan = self.engine.read_engine().plan();
                    let change = super::account_change(plan, source, &reply);
                    if change.is_some() {
                        self.account_epoch += 1;
                    }
                    self.account_change = change.or(self.account_change);
                }
                self.absorb(Some((ticket, Entry::Deliver(ticket, Some(reply)))));
                self.record_test_failure(ticket, verdict);
                if changes_account {
                    self.reread_account();
                }
                if answered {
                    self.post_reminder(ticket);
                }
                verdict
            }
        }
    }

    pub fn enable_test_work(&mut self, table: &Table) {
        self.deferred = table.before_data.then(Deferred::default);
        self.pending_failures = Some(Ok(Vec::new()));
        self.test_work = Some(std::mem::take(&mut self.work));
    }

    /// Give the test's credentials the sign-in or sign-out that landed since the last call.
    pub fn follow_account(&mut self, faults: &Faults) {
        faults.lock().follow_account(self.account_change.take());
    }

    /// Give `app.ts` the date that the test's clock has reached.
    pub fn tell_date(&self, faults: &Faults) {
        let engine = self.engine.read_engine();
        let (epoch, _) = engine.wall_time();
        if let Some(clock) = &faults.lock().clock {
            clock.set((epoch + engine.now_ms()) as i64);
        }
    }

    /// Tell the test which deferrals have held a reply.
    pub fn record_met(&mut self, faults: &Faults) {
        faults.lock().held_replies(self.held_replies.take_met());
    }

    /// Observe each release once, independently of when its reply lands.
    pub fn serve_fetches(&mut self, faults: &Faults) -> bool {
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
                            // A kept mutation hears that no server has it, and is sent again.
                            let kept = self.engine.read_engine().is_kept_request(ticket);
                            let reply = Reply::Failed {
                                kind: if kept {
                                    exact_engine_api::FailureKind::Unsent
                                } else {
                                    exact_engine_api::FailureKind::Refused
                                },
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
            if live && !self.subscribe(ticket, &mut table) {
                served |= table.deliver(Release::Fetch(&work), ticket, |reply, fixture| {
                    self.test_delivery(ticket, reply, fixture)
                });
            } else {
                if live {
                    self.streams[&ticket].ask(&mut work.headers);
                }
                table.observe_fetch(&work);
            }
            self.work.push(work);
        }
        self.subscribe_asked(faults);
        let mut table = faults.lock();
        served | self.serve_stream(&mut table) | self.show_reminder(&mut table) | self.end_motion()
    }

    /// Start the schedules of the streams that the engine asked for, and leave other calls. An
    /// event or a released reply can open another stream, and no carrier answers one.
    pub fn subscribe_asked(&mut self, faults: &Faults) {
        let mut table = faults.lock();
        if !table.streams.is_empty() {
            for ticket in std::mem::take(&mut self.asked) {
                if self.test_live(ticket) && !self.subscribe(ticket, &mut table) {
                    self.asked.push(ticket);
                }
            }
            self.check_joined(&mut table);
        }
    }

    pub fn test_live(&self, ticket: Ticket) -> bool {
        self.books.outstanding.contains(&ticket)
    }

    /// A second delivery can clear this failure before the driver reads the next step.
    pub(super) fn record_test_failure(&mut self, ticket: Ticket, verdict: Verdict) {
        if matches!(verdict, Verdict::Accepted | Verdict::ReplyRefused) {
            let target = self.books.held[&ticket].1.target.clone();
            self.record_stream_failure(ticket, target);
        }
    }

    /// Record the failure of `target`, one of the resources that read the call `ticket`.
    pub(super) fn record_stream_failure(&mut self, ticket: Ticket, target: String) {
        let Some(Ok(events)) = &mut self.pending_failures else {
            return;
        };
        let mut work = self.books.held[&ticket].1.clone();
        work.target = target;
        match self.engine.test_failure(&work) {
            Ok(Some(failure)) => events.push(failure),
            Ok(None) => {}
            Err(why) => self.pending_failures = Some(Err(why)),
        }
    }

    /// Record the requests that their time limit ended, of those cancelled since `first`.
    pub(super) fn record_timeouts(&mut self, first: usize) {
        let Some(Ok(events)) = &mut self.pending_failures else {
            return;
        };
        let engine = self.engine.read_engine();
        let ended = self.cancelled[first..].iter();
        for ticket in ended.filter(|&&ticket| engine.timed_out(ticket)) {
            let work = &self.books.held[ticket].1;
            events.push(api::TestFailure {
                ticket: *ticket,
                target: work.target.clone(),
                send: engine.sends(&work.target),
                message: "the request took too long".into(),
            });
        }
    }

    pub(super) fn test_failures(&mut self) -> Result<Vec<api::TestFailure>, String> {
        match &mut self.pending_failures {
            Some(Ok(events)) => Ok(std::mem::take(events)),
            Some(Err(why)) => Err(why.clone()),
            None => Err("reading failures requires an authored failure assertion".into()),
        }
    }

    /// Leave a call pending because its reply is withheld.
    pub fn withhold(&mut self, ticket: Ticket) {
        self.withheld.insert(ticket);
    }

    fn actor_epoch(&self) -> ActorEpoch {
        ActorEpoch {
            navigation: self.engine.read_engine().navigation_epoch(),
            account: self.account_epoch,
        }
    }

    /// Check the issuing actor again when a held reply lands.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub fn ask_actor(&mut self, ticket: Ticket, source: &str) {
        self.actor_calls
            .insert(ticket, (self.actor_epoch(), source.into()));
    }

    /// Leave the `calls` that `app.ts` has not answered pending, and forget all but the
    /// `requests` it waits for, with their held replies. Its next timer is due at `timer`.
    pub fn wait_for_scripts(
        &mut self,
        calls: BTreeSet<Ticket>,
        requests: BTreeSet<u64>,
        timer: Option<f64>,
    ) {
        self.script_timer = timer;
        let waits = |id| requests.contains(&id);
        let outstanding = &self.books.outstanding;
        (self.actor_calls).retain(|ticket, _| outstanding.contains(ticket));
        self.waited.extend(&calls);
        self.scripted = calls;
        self.asking.take_if(|asking| !waits(asking.id));
        self.held_replies.retain_requests(waits);
        self.requests = requests;
    }

    /// The request that `app.ts` waits for, if no command has reported it yet.
    pub(super) fn new_asking(&mut self) -> Option<Seen> {
        let asking = self.asking.as_mut().filter(|asking| !asking.reported)?;
        asking.reported = true;
        Some(asking.work.clone())
    }

    /// A replay reads withheld calls as outstanding too.
    pub(super) fn outstanding(&self) -> Vec<Seen> {
        let calls = self.withheld.intersection(&self.books.outstanding);
        let calls = calls.map(|ticket| self.books.held[ticket].1.clone());
        let work = self.books.outstanding().into_iter();
        let asking = self.asking.iter().map(|asking| asking.work.clone());
        work.chain(calls).chain(asking).collect()
    }

    /// Whether the person's input released this call. A reply, a timer and the launch do not.
    pub fn pressed(&self, ticket: Ticket) -> bool {
        let turns = self.engine.read_engine().turns(0);
        let released = turns.iter().rfind(|turn| turn.released.contains(&ticket));
        released.is_some_and(|turn| {
            matches!(&turn.cause, exact_engine_api::Cause::Event(event) if !matches!(
                event,
                Event::Clock { .. }
                    | Event::Scroll { .. }
                    | Event::Observed { .. }
                    | Event::KeyboardHeight { .. }
            ))
        })
    }

    /// Why the session cannot answer `source`, if a package answers it.
    pub fn lacks_host(&self, source: &str) -> Option<String> {
        let plan = self.engine.read_engine().plan();
        let row = plan.module_named(source)?;
        let (package, operation) = (plan.str(row.package), plan.str(row.declared));
        Some(crate::carried::no_host(package, operation))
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
        let mut retire = |ticket, reply| {
            if self.books.is_call(&ticket) {
                self.saved_calls.insert(ticket, reply);
            }
        };
        self.held_replies.retain_live(live, &mut retire);
        self.sends.retain_live(live, retire);
    }

    /// Defer or release the replies that a test step names.
    pub(super) fn hold_replies(&mut self, op: Op) -> Result<Answer, Refused> {
        if self.require_test().is_err() {
            return Ok(Answer::Verdict(Verdict::AppRefused));
        }
        match op {
            Op::TestSend { slot, defer } => self.test_send(slot, defer),
            Op::TestDefer(selector) => self.held_replies.defer(selector),
            // A reply to a mutation whose send is also deferred waits for `release send`.
            Op::TestRelease { selector, times } => self
                .held_replies
                .release(&selector, times)
                .map(|held| self.released.extend(held)),
            _ => unreachable!("only a deferral or a release holds replies"),
        }
        .map_err(|why| Refused::new(Code::Malformed, why))?;
        Ok(Answer::Verdict(Verdict::Accepted))
    }

    pub(super) fn test_send(&mut self, slot: String, defer: bool) -> Result<(), String> {
        crate::test_faults::sends(self.engine.read_engine().plan(), &slot)?;
        if defer {
            return self.sends.defer(slot);
        }
        let held = self.sends.release(&slot)?;
        self.land_held(held)
    }

    pub fn next_released(&mut self) -> Option<Ready> {
        self.released.pop_front()
    }

    pub fn land_released(&mut self, ready: Ready, faults: Option<&Faults>) {
        let landed = self.land_held(vec![ready]);
        if let Some(faults) = faults {
            self.follow_account(faults);
            if let Err(why) = landed {
                faults.lock().error(why);
            }
        }
    }

    fn land_held(&mut self, held: Held) -> Result<(), String> {
        // A continuation can cancel another reply or start a queued send.
        for ready in held {
            if self.test_live(ready.capability.ticket) {
                let target = ready.capability.ticket;
                let verdict = self.answer(ready.capability, ready.reply);
                if !verdict.delivered() && verdict != Verdict::Delayed {
                    return Err(format!(
                        "Could not release the reply to request {target} ({verdict:?})"
                    ));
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
        let reply = Reply::Called(Ok(value.to_bytes()));
        let work = &self.books.held[&ticket].1;
        match self.held_replies.hold(work, reply, None) {
            Ok(()) => Verdict::Delayed,
            Err(reply) => self.answer(work.capability.clone(), reply),
        }
    }

    pub fn waiting_for_calls(&self) -> bool {
        self.deferred.is_none()
            && self.books.outstanding.iter().any(|t| {
                self.books.is_call(t)
                    && !self.streams.contains_key(t)
                    && !self.browsers.contains(t)
                    && !self.withheld.contains(t)
                    && !self.scripted.contains(t)
                    && !self.sends.holds(&self.books.held[t].1)
                    && !self.held_replies.holds(t)
            })
    }

    /// Whether the session still waits for a call. The carrier does not finish one that it no
    /// longer waits for, so a reopen of a checkpoint that waits for it asks it again.
    pub fn awaits(&mut self, epoch: u64, ticket: Ticket) -> bool {
        let held = self.books.held.get(&ticket);
        if held.is_none_or(|(_, seen)| seen.capability.generation != epoch) {
            return false;
        }
        let live = self.books.outstanding.contains(&ticket);
        if !live {
            self.dispatched_calls.remove(&ticket);
        }
        live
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
        match self.held_replies.hold(seen, reply, None) {
            Ok(()) => false,
            Err(reply) => self.land(ticket, capability.clone(), reply) != Verdict::Delayed,
        }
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
                Pending::Request(work, reply, id) if self.requests.contains(&id) => {
                    if let Err(reply) = self.held_replies.hold(&work, reply, Some(id)) {
                        self.released.push_back(Ready {
                            capability: work.capability,
                            reply,
                            request: Some(id),
                        });
                    }
                }
                Pending::Carrier(..) | Pending::Fixture(..) | Pending::Request(..) => {}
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
        if let Some(held) = self.holding(&reply, fixture) {
            held.replies.push(if fixture {
                Pending::Fixture(capability, reply)
            } else {
                Pending::Carrier(capability, reply)
            });
            return Ok(None);
        }
        self.inject(capability, reply).map(Some)
    }

    /// `before data` holds what the test answers or fails, and a burst every reply.
    fn holding(&mut self, reply: &Reply, fixture: bool) -> Option<&mut Deferred> {
        let answer = match reply {
            Reply::Response { .. } => true,
            Reply::Called(_) | Reply::Failed { .. } => fixture,
            _ => false,
        };
        self.deferred.as_mut().filter(|d| d.burst || answer)
    }

    fn inject(&mut self, capability: CapabilityInfo, reply: Reply) -> Result<Seen, String> {
        let ticket = capability.ticket;
        let work = &self.books.held[&ticket].1;
        let reply = match self.held_replies.hold(work, reply, None) {
            Ok(()) => return Ok(work.clone()),
            Err(reply) => reply,
        };
        let verdict = self.answer(capability, reply);
        if verdict.delivered() || verdict == Verdict::Delayed {
            Ok(self.books.held[&ticket].1.clone())
        } else {
            Err(format!("the door refused the test reply: {verdict:?}"))
        }
    }
}
