use super::*;

pub(super) fn initial_writes<const DATA: bool, const SELECT: u32>(
    plan: &Plan,
    session: &Session<DATA, SELECT>,
) -> Vec<Write> {
    // Fixed text admission excludes the slots table.
    if cfg!(exact_text_root) {
        return Vec::new();
    }
    plan.slots
        .iter()
        .enumerate()
        .filter(|(_, s)| s.owner.is_none())
        .map(|(index, _)| {
            let slot = SlotsId(index as u32);
            write(plan, slot, session.slot(slot).expect("settled root slot"))
        })
        .collect()
}

pub(super) fn write(plan: &Plan, slot: SlotsId, value: &Value) -> Write {
    let mut text = String::new();
    exact_core_plan::untyped(value, &mut text);
    Write {
        slot: plan.str(plan.slot(slot).name).into(),
        value: text,
        source: None,
    }
}

#[cfg(not(exact_core_no_std))]
pub(super) fn resource_write(plan: &Plan, index: usize, value: &Value) -> Write {
    let mut text = String::new();
    exact_core_plan::untyped(value, &mut text);
    Write {
        slot: plan.str(plan.resources[index].name).into(),
        value: text,
        source: None,
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Capture each write's source before the next handler replaces the write PCs.
    pub(super) fn append_writes(&mut self, slots: &[SlotsId], writes: &mut Vec<Write>) {
        let session = self.session.as_ref().expect("committed session");
        writes.extend(slots.iter().map(|&slot| {
            let row = write(
                &self.plan,
                slot,
                session.slot(slot).expect("committed slot"),
            );
            #[cfg(exact_engine_development)]
            let row = self.inspect.locate_write(row, session.last_write_pc(slot));
            row
        }));
        // The next handler can move or clear a password this one just set.
        #[cfg(any(exact_native, exact_engine_development))]
        self.sample_passwords();
    }

    /// Keep the values that the next recorded turn wrote, if nothing needs their text now:
    /// hiding a password searches it, and a development build shows it.
    #[cfg(not(exact_core_no_std))]
    pub(super) fn hold_writes(&mut self, slots: &[SlotsId]) -> bool {
        #[cfg(any(exact_native, exact_engine_development))]
        if cfg!(exact_engine_development) || self.log.passwords.is_some() {
            return false;
        }
        if slots.is_empty() {
            return true;
        }
        let session = self.session.as_ref().expect("committed session");
        let value = |slot| session.slot(slot).expect("committed slot").clone();
        let held = slots
            .iter()
            .map(|&slot| (state::HeldTarget::Slot(slot), value(slot)))
            .collect();
        let index = self.log.next_index();
        let frames = self.log.frames.get_or_insert_default();
        frames.held.push((index, held));
        true
    }

    /// Defers formatting a landed resource value into `Write.value` JSON text until `turns()` is
    /// actually read, avoiding multi-megabyte serialization on large resource lists when no
    /// reader inspects the turn log.
    #[cfg(not(exact_core_no_std))]
    pub(super) fn hold_resource_write(&mut self, resource: usize, value: &Value) -> bool {
        #[cfg(any(exact_native, exact_engine_development))]
        if cfg!(exact_engine_development) || self.log.passwords.is_some() {
            return false;
        }
        let index = self.log.next_index();
        let frames = self.log.frames.get_or_insert_default();
        frames.held.push((
            index,
            vec![(state::HeldTarget::Resource(resource), value.clone())],
        ));
        true
    }

    pub(super) fn record_with_arrival(
        &mut self,
        cause: Cause,
        verdict: Verdict,
        writes: Vec<Write>,
        arrival: Option<Arrival>,
    ) -> Verdict {
        #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
        let mut writes = writes;
        #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
        let clock_wake = matches!(cause, Cause::Event(Event::Clock { .. }));
        #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
        if DATA
            && !self.plan.kept_mutations.is_empty()
            && verdict == Verdict::Accepted
            && !self.kept_mutations.busy
        {
            if matches!(&cause, Cause::Event(Event::Press { .. })) {
                self.retry_kept_read();
            }
            self.kept_mutations.time |= clock_wake;
            self.kept_mutations.input_writes = Some(Vec::new());
            self.poll_kept();
            writes.extend(self.kept_mutations.input_writes.take().unwrap());
        }
        let verdict = self.record_turn(cause, verdict, writes, arrival);
        #[cfg(not(exact_core_no_std))]
        if matches!(verdict, Verdict::Accepted | Verdict::CommitRefused) {
            self.timing.arm.commit_arrival(arrival);
            self.retire_clock_arm();
        }
        verdict
    }

    pub(super) fn record_turn(
        &mut self,
        cause: Cause,
        verdict: Verdict,
        writes: Vec<Write>,
        arrival: Option<Arrival>,
    ) -> Verdict {
        #[cfg(any(
            exact_native,
            exact_engine_development,
            exact_swipe_toggles,
            not(exact_core_product)
        ))]
        let mut writes = writes;
        #[cfg(any(exact_native, exact_engine_development))]
        self.start_password_turn();
        #[cfg(exact_mac_focus)]
        let verdict = self.flush_removed_focus(verdict, &mut writes);
        #[cfg(any(not(exact_core_product), exact_swipe_toggles))]
        let verdict = self.close_gone_swipes(verdict, &mut writes);
        #[cfg(exact_dynamic_host)]
        if verdict == Verdict::Accepted {
            self.settle_closed_dialogs(&mut writes);
        }
        #[cfg(exact_engine_development)]
        let verdict = self.present_authored(verdict, &mut writes);
        #[cfg(exact_engine_development)]
        let verdict = self.record_sequence(verdict, &mut writes);
        #[cfg(any(exact_native, exact_engine_development))]
        self.mask_passwords(&mut writes);
        // Observe every committed interval, even if a later turn undoes it before the host reads.
        #[cfg(any(exact_orientationlock, feature = "development"))]
        if verdict == Verdict::Accepted {
            self.refresh_orientation();
        }
        let effects = self.work_events();
        let index = self.recorded();
        self.log.turns.push(Turn {
            index,
            cause,
            reads: Vec::new(),
            writes,
            verdict,
            released: effects.released,
            cancelled: effects.cancelled,
            url: self.url.clone(),
            arrival,
        });
        #[cfg(exact_engine_development)]
        self.record_dev_detail();
        verdict
    }
}
