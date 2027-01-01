//! Current-time mutation continuations and waiting heads are selected by a send that needs them.
use super::data::Delivered;
use super::*;
use exact_core::SmallSort;
use exact_core_data::{Capability, Due};

// A live send has a positive sequence. Zero marks a test tool as the origin
// of its sends and of any sends their reply handlers make.
#[cfg(not(any(exact_core_product, exact_core_no_std)))]
const TOOL_ROOT: u64 = 0;

#[cfg(not(any(exact_core_product, exact_core_no_std)))]
impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    pub fn authored_tool_at(
        &mut self,
        id: ActionsId,
        params: &[Value],
        now: Option<f64>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        let before = self.send_count();
        let commands = self.commands().len();
        let result = self.module_event_at(id, params, now);
        self.skip_tool_commands(commands);
        if self.send_count() != before {
            book(self).inherit_wake(TOOL_ROOT, before);
        }
        result
    }

    fn skip_tool_commands(&mut self, before: usize) {
        if let Some(state) = self.state.as_mut() {
            state
                .commands
                .extract_if(before.., |(name, _)| {
                    exact_plan::TOOL_SKIPS.contains(&name.as_str())
                })
                .for_each(drop);
        }
    }
}

#[cfg(exact_fenced_sends)]
impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    pub fn fence_sends(&mut self) -> Vec<usize> {
        let Some(data) = self.state.as_mut().and_then(|s| s.data.as_mut()) else {
            return Vec::new();
        };
        data.fence_sends(&self.plan, self.core.door())
    }

    /// A route reset normally settles the failures. A window without a router
    /// or with a refused reset still owes that settlement.
    pub fn settle_fenced_sends(&mut self) -> Option<Result<Vec<SlotsId>, ActionError>> {
        if self.data()?.pending_failures().is_empty() {
            return None;
        }
        Some(self.settle(
            &Context::default(),
            |_, _, _| Ok(ActionIntents::default()),
            |_, _| Ok(()),
        ))
    }

    pub fn step_fenced_send(&mut self, row: usize) -> Option<Result<Vec<SlotsId>, ActionError>> {
        let due = self.data()?.armed_send(row)?;
        if matches!(due, Due::Queue(_)) {
            return None;
        }
        let now = self.now_ms;
        let result = step(self, now, due);
        // A door refusal normally leaves the action armed for another turn.
        // Here each handler has exactly one turn, including a refused one.
        if matches!(
            result,
            Err(ActionError::Core(
                CoreVerdict::ResourceExhausted | CoreVerdict::Door(_)
            ))
        ) {
            book(self).set_follow(row, false, now);
            book(self).finish_follow(row, now);
        }
        Some(result)
    }
}

fn book<const DATA: bool, const SELECT: u32>(
    session: &mut Session<DATA, SELECT>,
) -> &mut dyn exact_core_data::Book {
    session.data_mut().expect("armed mutation")
}

#[inline(never)]
pub(super) fn step<const DATA: bool, const SELECT: u32>(
    session: &mut Session<DATA, SELECT>,
    at: f64,
    due: Due,
) -> Result<Vec<SlotsId>, ActionError> {
    match due {
        Due::Then(index) | Due::Completion(index, _) => {
            let id = due.action(&session.plan).expect("armed continuation");
            let now = session.now_ms;
            let owned = const { DATA && SELECT & crate::MUTATION_OWNERS != 0 }
                && (index >= session.plan.mutations.len()
                    || session
                        .plan
                        .slot(session.plan.mutations[index].slot)
                        .owner
                        .is_some());
            let context = if owned {
                session
                    .state
                    .as_ref()
                    .and_then(|s| s.mutation_context::<SELECT>(index))
                    .ok_or(ActionError::Core(CoreVerdict::Refused(
                        exact_core::RefusalCause::Fault(CoreFault::StaleScope),
                    )))?
            } else {
                Context::default()
            };
            let data = book(session);
            let arg = match due {
                Due::Completion(..) => data.next_outcome(index).cloned(),
                _ => None,
            };
            #[cfg(exact_send_keys)]
            let key = data.next_outcome_key(index).cloned();
            #[cfg(any(not(exact_core_product), exact_push_wakes))]
            let (root, before) = (data.reply_root(index), data.send_count());
            data.set_follow(index, false, now);
            #[cfg(exact_send_keys)]
            let key = key.filter(|_| session.plan.action(id).params.len == 2);
            #[cfg(exact_send_keys)]
            let arg: Vec<_> = arg.into_iter().chain(key).collect();
            #[cfg(not(any(exact_core_product, exact_core_no_std)))]
            let commands = (root == TOOL_ROOT).then(|| session.commands().len());
            let result = session.invoke(id, arg.as_slice(), context, |_, _| Ok(()));
            #[cfg(not(any(exact_core_product, exact_core_no_std)))]
            if let Some(before) = commands {
                session.skip_tool_commands(before);
            }
            if matches!(
                result,
                Err(ActionError::Core(
                    CoreVerdict::ResourceExhausted | CoreVerdict::Door(_)
                ))
            ) {
                book(session).set_follow(index, true, at);
            } else if matches!(due, Due::Completion(..)) || owned {
                let now = session.now_ms;
                book(session).finish_follow(index, now);
            }
            #[cfg(any(not(exact_core_product), exact_push_wakes))]
            book(session).inherit_wake(root, before);
            result
        }
        crate::Due::Queue(index) => session.settle(
            &Context::default(),
            |_, _, _| {
                Ok(ActionIntents {
                    head: Some(index),
                    ..Default::default()
                })
            },
            |_, _| Ok(()),
        ),
        crate::Due::Timer(index) => timers::step(session, index, false, at),
        #[cfg(exact_live_reads)]
        crate::Due::Feed(index) => session.ask_feed(index),
        crate::Due::Poll(_) => Ok(Vec::new()),
        // The engine settles it as a failed reply.
        #[cfg(exact_timeouts)]
        crate::Due::Timeout(_) => Ok(Vec::new()),
        crate::Due::LiveTime => session.tick_live_times(),
    }
}

#[inline(never)]
pub(super) fn deliver<const DATA: bool, const SELECT: u32>(
    session: &mut Session<DATA, SELECT>,
    cap: Capability,
    value: exact_core_data::Answer,
    now: Option<f64>,
) -> Result<Delivered, ActionError> {
    let mut old = session.work_target(cap).and_then(|target| {
        let crate::WorkTarget::Mutation { index, .. } = target else {
            return None;
        };
        let data = session.state.as_ref()?.data.as_ref()?;
        let row = &session.plan.mutations[if SELECT & crate::MUTATION_OWNERS != 0 {
            data.declaration(index)
        } else {
            index
        }];
        // Settlement can disarm a timer that precedes a ready continuation.
        let through = session.now().max(now.unwrap_or_default());
        (row.then.is_some()
            || data.waiting(index) > 0
            || data.due().is_some_and(|(at, _)| at <= through))
        .then(|| (row.slot, session.slot(row.slot).cloned()))
    });
    let mut receipt = session.sampled(now, ActionError::MissingRouter, |s| {
        s.settle_reply(cap, value, |_, _| Ok(()))
    })?;
    let mut before = BTreeMap::new();
    let writes = &mut receipt.writes;
    session.visit_due(session.now(), |session, _, due| {
        if !due.is_mutation() {
            return false;
        }
        if let Some((slot, value)) = old.take() {
            before.insert(slot, value);
        }
        let action = due.action(&session.plan);
        if let Some(id) = action {
            for i in session.plan.action(id).writes.iter() {
                let slot = session.plan.write(i).slot;
                before
                    .entry(slot)
                    .or_insert_with(|| session.slot(slot).cloned());
            }
        }
        // The engine projects the reply, its continuation and the next queue head together.
        let reset = session.take_did_reset();
        let result = session.run_due();
        session.state.as_mut().unwrap().last_turn_reset |= reset;
        match result {
            Ok(more) if !more.is_empty() => {
                writes.extend(more);
                writes.small_sort();
                writes.dedup();
            }
            Ok(_) => (),
            Err(error) => {
                receipt.refused.get_or_insert((action, error));
                return false;
            }
        }
        true
    });
    if !before.is_empty() {
        writes.retain(|&id| {
            before
                .get(&id)
                .is_none_or(|old| session.slot(id) != old.as_ref())
        });
    }
    Ok(receipt)
}
