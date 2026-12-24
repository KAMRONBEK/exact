//! Module calls keep the activation of their issuing input. Ordered samples use a live lease.
use super::*;

impl<const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<true, EDITS, ROUTES, SELECT>
{
    /// UIKit can take the calls of several turns together, including due timers.
    /// AppKit and hosts without captured input supply their own activation.
    pub fn take_module_calls(
        &mut self,
        activated: bool,
    ) -> Vec<(
        Call<Capability>,
        bool,
        Option<exact_engine_api::ContentOwnerId>,
    )> {
        self.map_calls(|engine, call, _| {
            let ticket = call.capability.ticket();
            let origin = engine.calls.activated.get(&ticket).copied();
            let gesture = if engine.receiver.captured && !cfg!(exact_host_appkit) {
                origin.is_some()
            } else {
                activated
            };
            (call, gesture, origin)
        })
    }

    /// A provider lost its presenting owner while the mutation itself was still live.
    pub fn retire_module_call(&mut self, cap: &Capability) -> Verdict {
        self.record_reply(cap, None, None, false)
    }

    /// The first sample is numbered 1. A rejected proposal consumes no sequence.
    /// A new resource generation gets a fresh ticket, even for an identical source.
    /// A due timer advances the turn index and can cancel the stream before the sample lands.
    pub fn publish_module_value(
        &mut self,
        cap: &Capability,
        sequence: u64,
        value: exact_plan::Value,
    ) -> Verdict {
        if let Err(verdict) = self.check_reply_admitted(cap) {
            return verdict;
        }
        let target = (self.session.as_ref()).and_then(|s| s.work_target(cap.record));
        let Some(WorkTarget::Resource(index)) = target else {
            return Verdict::AppRefused;
        };
        let ticket = cap.record.ticket();
        let previous = match self.module_samples.get(&index) {
            Some(&(owner, last)) if owner == ticket => last,
            _ => 0,
        };
        if previous.checked_add(1) != Some(sequence) {
            return Verdict::Dropped;
        }
        let arrival = self.begin_arrival();
        let live = arrival.is_some();
        let session = self.session.as_mut().expect("admitted session");
        let armed = self.timing.arm.owner().map(|_| session.due_for_clock(live));
        let committed = session.publish_module_value(cap.record, value, arrival.map(Arrival::ms));
        if committed.is_err() {
            let refusal = self.check_reply_admitted(cap).err();
            return refusal.unwrap_or(Verdict::CommitRefused);
        }
        // Keep an unchanged host wake. A superseded wake must not consume its replacement.
        if armed.is_some_and(|old| old != session.due_for_clock(live)) {
            self.retire_clock_arm();
        }
        self.timing.arm.commit_arrival(arrival);
        self.module_samples.insert(index, (ticket, sequence));
        self.view.status.changed(false);
        Verdict::Accepted
    }
}

impl<const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<false, EDITS, ROUTES, SELECT>
{
    pub fn publish_module_value(
        &mut self,
        _: &Capability,
        _: u64,
        _: exact_plan::Value,
    ) -> Verdict {
        Verdict::AppRefused
    }
}
