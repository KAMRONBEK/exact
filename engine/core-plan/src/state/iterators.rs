//! Resource iterators and the session boundary for actor calls.

use super::*;
use exact_core_data::Capability;

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    pub fn retry_actor_read(&mut self, index: usize) -> bool {
        self.settle_intents(super::turns::refresh_rows(&[index]))
            .is_ok()
    }

    pub fn open_stream_read(&mut self, cap: Capability, lossless: bool) -> bool {
        self.data_mut()
            .is_some_and(|d| d.open_stream_read(cap, lossless))
    }

    pub fn is_lossless_actor_read(&self, cap: Capability) -> bool {
        self.data().is_some_and(|d| d.is_lossless_actor_read(cap))
    }

    /// A nonempty iterator already committed its last value and its settled flags.
    pub fn finish_actor_read(&mut self, cap: Capability) -> Result<(), ActionError> {
        use exact_core::door::{CapabilityClass, Completion};
        if self.next_sample(cap).is_none_or(|n| n <= 1) {
            return Err(ActionError::MissingRouter);
        }
        let completion = Completion {
            class: CapabilityClass::Resource,
            seq: None,
        };
        self.core
            .deliver(cap.record(), completion, |_| Ok(()))
            .map_err(ActionError::Core)?;
        self.data_mut().unwrap().spent(cap, None, Ok(()));
        Ok(())
    }
}

#[cfg(any(exact_data_actor, not(exact_core_product)))]
impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    /// Queue heads receive tickets at dispatch, so use the original send number for writes.
    pub fn follows_reset(&self, cap: Capability) -> bool {
        let Some(state) = self.state.as_ref() else {
            return false;
        };
        let Some(&(ticket, sent)) = state.reset_at.as_deref() else {
            return true;
        };
        self.data()
            .and_then(|d| d.actor_send(cap))
            .map_or(cap.ticket() >= ticket, |id| id > sent)
    }

    pub fn old_actor_send(
        &self,
        row: &mut usize,
        actor: &dyn Fn(&str) -> bool,
    ) -> Option<(Capability, &str)> {
        let state = self.state.as_ref()?;
        let &(_, through) = state.reset_at.as_deref()?;
        let actor = |id| actor(self.plan.str(id));
        let (cap, source) = self.data()?.old_actor_send(row, through, &actor)?;
        Some((cap, self.plan.str(source)))
    }

    pub fn dispatch_actor(&mut self, cap: Capability) -> bool {
        self.data_mut().is_some_and(|d| d.dispatch_actor(cap))
    }
}
