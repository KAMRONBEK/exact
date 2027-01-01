//! Turns of a declared stream's request (LLP 1016.000 D2, D7, D8).
use super::actions::Call;
use super::data::Sample;
use super::*;
use exact_core::door::{CapabilityClass, Completion};
use exact_core_data::{Capability, Failure, Target, TicketState};
use exact_core_eval::ResourcePart;

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    /// Commit an opening, or an event with its callback's writes. The request stays live.
    pub fn stream_event(
        &mut self,
        cap: Capability,
        value: Option<Value>,
        callback: ActionsId,
    ) -> Result<Vec<SlotsId>, ActionError> {
        let index = self.stream_index(cap)?;
        let landed = value.is_some();
        let writes = self.stream_turn(
            index,
            value.map(|v| Sample::Value(cap.ticket(), v)),
            Some(callback),
        )?;
        if let Some(data) = self.data_mut().filter(|_| landed) {
            data.confirm_event(index, cap);
        }
        Ok(writes)
    }

    /// Start a subscription, which shows no event of the arguments before it. `None` when there
    /// is none to clear.
    pub fn clear_stream(&mut self, cap: Capability) -> Result<Option<Vec<SlotsId>>, ActionError> {
        let index = self.stream_index(cap)?;
        let data = self.data_mut().ok_or(ActionError::MissingRouter)?;
        data.subscribed(index);
        if data.is_current(index) || !data.has_answer(index) {
            return Ok(None);
        }
        let writes = self.stream_turn(index, Some(Sample::Clear), None)?;
        if let Some(data) = self.data_mut() {
            data.forget_answer(index);
        }
        Ok(Some(writes))
    }

    /// Send the messages of later actions to this connection of a WebSocket stream.
    #[cfg(any(not(exact_core_product), exact_socket_streams))]
    pub fn connect_stream(&mut self, cap: Capability, id: u64) -> Result<(), ActionError> {
        let index = self.stream_index(cap)?;
        let data = self.data_mut().ok_or(ActionError::MissingRouter)?;
        data.connected(index, id);
        Ok(())
    }

    /// Wait for the next connection of a stream that opens again by itself.
    pub fn lose_stream(&mut self, cap: Capability) -> Result<Vec<SlotsId>, ActionError> {
        let index = self.stream_index(cap)?;
        self.stream_turn(index, Some(Sample::Lost), None)
    }

    /// Commit the end with its callback's writes, then spend the request. If the callback
    /// refuses, the stream ends as failed without it. An end before any event leaves the
    /// placeholder, which is not `current`. Return the writes and what the callback refused.
    pub fn end_stream(
        &mut self,
        cap: Capability,
        mut failure: Option<Failure>,
        callback: Option<ActionsId>,
    ) -> Result<(Vec<SlotsId>, Option<ActionError>), ActionError> {
        #[cfg(any(exact_data_actor, not(exact_core_product)))]
        if let (Some(Target::Member { .. }), None) = (self.work_target(cap), &failure) {
            return self.finish_actor_read(cap).map(|()| (Vec::new(), None));
        }
        let index = self.stream_index(cap)?;
        let data = self.data().ok_or(ActionError::MissingRouter)?;
        let module = data.stream_sequence(index).is_some();
        let answered = data.is_current(index);
        // A failed module stream is never current, as in `Staging::reply`.
        let current = |failure: &Option<Failure>| answered && !(module && failure.is_some());
        let end = |failure: &Option<Failure>| Sample::End {
            failure: failure.clone(),
            current: current(failure),
        };
        let (writes, refused) = match self.stream_turn(index, Some(end(&failure)), callback) {
            Ok(writes) => (writes, None),
            Err(error) => {
                failure = Some(Failure::new("error", "Stream end action refused", ""));
                let writes = self.stream_turn(index, Some(end(&failure)), None);
                (writes.unwrap_or_default(), Some(error))
            }
        };
        // The callback can cancel the request by closing its gate or leaving its page.
        if matches!(self.work_state(cap), TicketState::Live) {
            let completion = Completion {
                class: CapabilityClass::Resource,
                seq: None,
            };
            (self.core.deliver(cap.record(), completion, |_| Ok(()))).map_err(ActionError::Core)?;
            let outcome = match &failure {
                Some(cause) => Err(cause.message()),
                None if current(&None) => Ok(()),
                None => Err(None),
            };
            if let Some(data) = self.data_mut() {
                data.spent(cap, None, outcome);
            }
        }
        Ok((writes, refused))
    }

    fn stream_index(&self, cap: Capability) -> Result<usize, ActionError> {
        match self.work_target(cap) {
            Some(Target::Resource(index)) => Ok(index),
            _ => Err(ActionError::MissingRouter),
        }
    }

    /// The callback sees the proposed sample. Its writes and the resource commit together.
    fn stream_turn(
        &mut self,
        index: usize,
        sample: Option<Sample>,
        callback: Option<ActionsId>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        let mut changes = BTreeMap::new();
        if let Some(sample) = &sample {
            let state = self.state.as_ref().ok_or(ActionError::MissingRouter)?;
            let book = self.data().ok_or(ActionError::MissingRouter)?;
            let cell = |part| book.cell(index, part);
            let settled = match sample {
                Sample::Value(_, value) => {
                    let value = state.resource_write(index, value.clone());
                    changes.insert(cell(ResourcePart::Value), value);
                    Some((None, true))
                }
                #[cfg(any(exact_data_actor, not(exact_core_product)))]
                Sample::Member(..) => None,
                Sample::Clear | Sample::Lost => None,
                Sample::End { failure, current } => Some((failure.as_ref(), *current)),
            };
            if let Some((failure, current)) = settled {
                changes.insert(cell(ResourcePart::Pending), Value::Bool(false));
                changes.insert(cell(ResourcePart::Failed), Value::Bool(failure.is_some()));
                changes.insert(cell(ResourcePart::Current), Value::Bool(current));
                if let Some(cell) = state.failure_cell(index) {
                    changes.insert(cell, Failure::option(failure));
                }
            }
        }
        self.settle_with_reply(
            &Context::default(),
            |plan, state, _| {
                // Resolve the event's dependent derives before the callback reads
                // them. Settlement publishes dependencies only if the turn commits.
                let Some(action) = callback else {
                    return Ok(ActionIntents::default());
                };
                let graph = &state.graph;
                let mut affected: BTreeSet<_> = changes
                    .keys()
                    .flat_map(|&i| graph.readers[i].iter())
                    .collect();
                let mut scratch = exact_core_eval::Scratch::default();
                while let Some(i) = affected.pop_first() {
                    let target = &graph.bindings[i].target;
                    let Destination::Derive(slot, ..) = target else {
                        continue;
                    };
                    let mut scope = Image::<true>::new(state, &changes);
                    let (value, _) = state
                        .eval_binding(plan, i, target, &mut scope, &mut scratch)
                        .map_err(ActionError::Trap)?;
                    let cell = slot.0 as usize;
                    let previous = changes.get(&cell).unwrap_or(&graph.slots[cell].value);
                    if !exact_core_eval::equivalent(previous, &value) {
                        changes.insert(cell, value);
                        affected.extend(graph.readers[cell].iter());
                    }
                }
                let mut scope = Image::<true, SELECT>::new(state, &changes);
                scope.evaluate(plan, Call::new(plan, action, &[])?)?;
                scope.intents()
            },
            |_, _| Ok(()),
            None,
            false,
            [],
            &mut sample.map(|sample| (index, sample)).into_iter(),
        )
    }
}
