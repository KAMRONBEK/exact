//! One turn for persisted state from a sibling window or paired device.
use exact_core_plan::ActionError;
use exact_engine_api::{Cause, Verdict};
use exact_plan::{SlotsId, Value};

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    crate::CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Settle the `writes` that differ in one turn. A refused turn leaves every slot alone.
    #[cfg(any(
        not(exact_core_product),
        exact_shared_settings,
        exact_watch_state,
        exact_restoration_state
    ))]
    pub fn settle_root_state(&mut self, mut writes: Vec<(SlotsId, Value)>) -> Verdict {
        let Some(session) = self.session.as_ref() else {
            return Verdict::Dropped;
        };
        writes.retain(|(id, value)| session.slot(*id) != Some(value));
        if writes.is_empty() {
            return Verdict::Idle;
        }
        #[cfg(any(exact_native, exact_engine_development))]
        self.start_password_turn();
        let now = self.read_live_now();
        let session = self.session.as_mut().expect("open session");
        // A timer that this turn starts counts from the live time.
        if let Some(now) = now {
            crate::clock_arm::advance_to(session, now);
        }
        let settled = session.write_slots(writes, Vec::new());
        self.record_root_state(settled)
    }

    pub(crate) fn record_root_state(
        &mut self,
        settled: Result<Vec<SlotsId>, ActionError>,
    ) -> Verdict {
        let cause = Cause::Open(self.url.clone());
        match settled {
            Ok(changed) => {
                #[cfg(any(exact_native, exact_engine_development))]
                self.sample_passwords();
                let windows = self.project_changes(&changed, false);
                let session = self.session.as_ref().expect("committed session");
                let recorded = changed
                    .into_iter()
                    .filter_map(|id| Some(crate::journal::write(&self.plan, id, session.slot(id)?)))
                    .collect();
                #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
                if self.kept_mutations.busy {
                    if let Some(writes) = &mut self.kept_mutations.input_writes {
                        writes.extend(recorded);
                        self.apply_changes(windows);
                        return Verdict::Accepted;
                    }
                    self.kept_mutations.adopted = true;
                    if self.kept_mutations.projecting {
                        self.apply_changes(windows);
                        return Verdict::Accepted;
                    }
                }
                self.record(cause, Verdict::Accepted, recorded);
                self.apply_changes(windows);
                Verdict::Accepted
            }
            Err(error) => {
                let index = self.log.next_index();
                let (reason, verdict) = crate::refusal::Reason::delivery(None, error);
                self.log.refused.push((index, reason));
                #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
                if self.kept_mutations.input_writes.is_some() {
                    return verdict;
                }
                self.record(cause, verdict, Vec::new());
                verdict
            }
        }
    }
}
