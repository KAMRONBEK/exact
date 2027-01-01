//! What the instructions of an action, a derive or a binding read and write.
use super::*;

impl<const DATA: bool, const SELECT: u32> Scope for Image<'_, DATA, SELECT> {
    fn slot_changes(&self) -> Option<exact_core_eval::SlotChanges<'_>> {
        #[cfg(test)]
        if self.state.disable_selection {
            return None;
        }
        // A scroll can mount rows against a direct write before it settles.
        #[cfg(not(exact_core_no_std))]
        if !self.state.pending_direct_slots.is_empty() {
            return None;
        }
        self.selecting
            .then_some((&self.state.graph.slots, self.changes))
    }

    fn siblings(&mut self) -> Option<(&mut Siblings<Value>, &mut BTreeSet<usize>)> {
        Some((self.siblings.as_deref_mut()?, &mut self.reads))
    }
    fn note_route_reset(&mut self) {
        self.turn.did_reset = true;
    }
    #[cfg(not(exact_core_no_std))]
    fn geometry(
        &mut self,
        op: exact_plan::Stdlib,
        args: &[Value],
        pc: usize,
    ) -> Result<Value, Trap> {
        if let Some(parts) = &mut self.siblings {
            parts.invalidate();
        }
        match &self.state.action_geometry {
            Some(geometry) => geometry.read(op, args, pc),
            None => hooks::Geometry::default().read(op, args, pc),
        }
    }
    fn reads(&mut self) -> Option<&mut BTreeSet<usize>> {
        Some(&mut self.reads)
    }
    fn component_prop(
        &mut self,
        _plan: &Plan,
        derive: u32,
        _pc: usize,
        _depth: usize,
    ) -> Result<Option<Value>, Trap> {
        Ok(self.context.component_prop(derive).cloned())
    }
    fn mutation(&mut self, index: usize, failed: bool, pc: usize) -> Result<Value, Trap> {
        if !DATA {
            return Ok(Value::Bool(false));
        }
        if failed {
            return Ok(Value::Bool(matches!(
                self.mutation_failure(index, pc)?,
                Value::Option(Some(_))
            )));
        }
        let cell = data::mutation_cell(self.state.mutation_start, index, false);
        self.read_cell(cell, pc)
    }

    fn resource_failure(&mut self, index: usize, pc: usize) -> Result<Value, Trap> {
        if !DATA {
            return Err(Trap::Malformed { pc });
        }
        let cell = self
            .state
            .failure_cell(index)
            .ok_or(Trap::Malformed { pc })?;
        self.read_cell(cell, pc)
    }

    fn mutation_failure(&mut self, index: usize, pc: usize) -> Result<Value, Trap> {
        if !DATA {
            return Err(Trap::Malformed { pc });
        }
        let cell = data::mutation_cell(self.state.mutation_start, index, true);
        self.read_cell(cell, pc)
    }

    fn send(
        &mut self,
        index: usize,
        source: StrId,
        args: Vec<Value>,
        pc: usize,
    ) -> Result<(), Trap> {
        if !DATA
            || self.state.data.is_none()
            || !self.allowed.is_some_and(|(plan, writes)| {
                let slot = plan.mutations[index].slot;
                writes.iter().any(|id| plan.write(id).slot == slot)
            })
        {
            return Err(Trap::Malformed { pc });
        }
        #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
        if self.allowed.is_some_and(|(plan, _)| {
            plan.kept_mutations
                .iter()
                .any(|r| r.mutation.0 as usize == index)
        }) {
            self.turn.kept_order.push(kept_mutations::Intent::Send {
                index,
                source,
                args: args.clone(),
            });
        }
        self.turn.sends.push(exact_core_data::Send {
            pc,
            index,
            source,
            args,
            #[cfg(exact_kept_mutations)]
            kept_reply: false,
            #[cfg(exact_send_keys)]
            key: self.turn.send_key.take(),
        });
        Ok(())
    }
    #[cfg(exact_send_keys)]
    fn send_key(&mut self, key: Value, _pc: usize) -> Result<(), Trap> {
        self.turn.send_key = Some(key);
        Ok(())
    }
    fn call_action_prop(
        &mut self,
        prop: ActionsId,
        args: Vec<Value>,
        pc: usize,
    ) -> Result<(), Trap> {
        let (plan, _) = self.allowed.ok_or(Trap::Malformed { pc })?;
        let bound = plan.component_action_prop(prop).is_some();
        if const { SELECT & crate::COMPONENTS == 0 }
            && (!cfg!(any(
                exact_action_calls,
                exact_update_kinds,
                exact_core_dynamic
            )) || bound)
        {
            return Err(Trap::Malformed { pc });
        }
        if self.call_depth >= 16 {
            return Err(Trap::CallDepth { pc });
        }
        let mut callee = Image::<DATA, SELECT>::new(self.state, self.changes);
        callee.questions = self.questions;
        callee.context = self.context.clone();
        let trap = |error| match error {
            ActionError::Trap(t) | ActionError::Event(EventError::Argument(t)) => t,
            _ => Trap::Malformed { pc },
        };
        // Each resolved frame encloses this one. The same turn can settle
        // every local through the original caller’s frame chain.
        callee.turn = core::mem::take(&mut self.turn);
        callee.call_depth = self.call_depth + 1;
        let (action, args) = resolve_action_prop(plan, &mut callee, prop, args).map_err(trap)?;
        // A direct call is a block of its caller. Its arguments are locals, which can hold a
        // number that no state can.
        let call = if bound {
            actions::Call::new(plan, action, &args).map_err(trap)?
        } else {
            actions::Call::within(action, &args)
        };
        callee.evaluate(plan, call).map_err(trap)?;
        self.turn = callee.turn;
        Ok(())
    }
    fn command(
        &mut self,
        name: StrId,
        #[cfg_attr(not(feature = "clipboard-order"), expect(unused_mut))] mut args: Vec<Value>,
        pc: usize,
    ) -> Result<(), Trap> {
        let Some((plan, _)) = self.allowed else {
            return Err(Trap::Malformed { pc });
        };
        #[cfg(exact_locale_choice)]
        if plan.str(name) == "setLocale" {
            let device = self.state.locale.as_ref().ok_or(Trap::Malformed { pc })?;
            self.turn.locale_choice =
                Some(device.command(plan, &args, pc, &mut self.turn.writes)?);
            return Ok(());
        }
        #[cfg(all(not(exact_core_no_std), any(not(exact_core_product), exact_forget)))]
        if plan.str(name) == exact_plan::FORGET {
            let kept = args.first().and_then(Value::as_str);
            let written = self.turn.writes.iter().rev().find(|(id, _)| {
                let row = plan.slot(*id);
                row.owner.is_none() && Some(plan.str(row.name)) == kept
            });
            let written = written.ok_or(Trap::Malformed { pc })?.clone();
            self.turn.forgotten.push(written);
            return Ok(());
        }
        #[cfg(any(not(exact_core_product), exact_reveal_results))]
        if exact_plan::command_result(plan.str(name)).is_some() {
            self.turn.around.push(self.context.addresses().collect());
        }
        #[cfg(feature = "clipboard-order")]
        if crate::clipboard_command(plan, plan.str(name)) {
            let sends = self.turn.sends.iter().skip(self.turn.carried);
            let calls = sends.map(|s| {
                Value::record(vec![
                    Value::str(plan.str(s.source)),
                    Value::list(s.args.clone()),
                ])
            });
            args.push(Value::list(calls.collect()));
            self.turn.carried = self.turn.sends.len();
        }
        self.turn.commands.push((plan.str(name).to_owned(), args));
        Ok(())
    }
    fn demand(&mut self, index: usize, demand: Demand, pc: usize) -> Result<(), Trap> {
        if !DATA || self.allowed.is_none() {
            return Err(Trap::Malformed { pc });
        }
        // The action stored its row or visit key for this request only.
        #[cfg(exact_visit_status)]
        let demand = match self.turn.writes.last() {
            Some(&(slot, _))
                if demand == Demand::Refresh && self.state.asks_for_visit(slot, index) =>
            {
                let (_, key) = self.turn.writes.pop().unwrap();
                let data = self.state.data.as_ref().ok_or(Trap::Malformed { pc })?;
                data.resources().refresh_member(index, key, pc)?
            }
            _ => demand,
        };
        self.turn
            .demands
            .entry(index)
            .and_modify(|d| *d = d.merge(demand))
            .or_insert(demand);
        Ok(())
    }
    fn refuse(&mut self, intent: &str, message: &str) {
        if let Some(parts) = &mut self.siblings {
            parts.invalidate();
        }
        self.turn
            .journal
            .push(format!("router {intent} refused: {message}"));
    }
    fn param(&self, index: u16, pc: usize) -> Result<Value, Trap> {
        self.params
            .get(index as usize)
            .cloned()
            .ok_or(Trap::BadParam { pc, index })
    }
    fn store(&mut self, slot: SlotsId, value: Value, pc: usize) -> Result<(), Trap> {
        if !self
            .allowed
            .is_some_and(|(p, range)| range.iter().any(|id| p.write(id).slot == slot))
        {
            return Err(Trap::WriteNotDeclared { pc, slot: slot.0 });
        }
        if self.state.graph.slots[slot.0 as usize].cell.is_none()
            && self.context.owner_slot(slot.0).is_none()
        {
            return Err(Trap::BadScope { pc, depth: 0 });
        }
        #[cfg(not(exact_core_no_std))]
        if let Some(action) = self.state.running_action.get() {
            self.state
                .last_write_pcs
                .borrow_mut()
                .push((slot, (u64::from(action) << 32) | pc as u64));
        }
        #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
        if value == Value::NONE {
            if let Some((plan, _)) = self.allowed {
                for row in &plan.kept_mutations {
                    let index = row.mutation.0 as usize;
                    if plan.mutations[index].slot == slot {
                        self.turn
                            .kept_order
                            .push(kept_mutations::Intent::Forget(index));
                    }
                }
            }
        }
        self.turn.writes.push((slot, value));
        Ok(())
    }
    fn clock(&mut self) -> Option<f64> {
        self.reads.insert(self.state.graph.clock_source());
        Some(self.state.now_ms)
    }
    fn routes(&self) -> Option<&exact_core_eval::routes::Routes> {
        Some(self.state.routing()?.0)
    }
    fn slot(&mut self, id: SlotsId, pc: usize) -> Result<Value, Trap> {
        let graph = &self.state.graph;
        let index = id.0 as usize;
        if graph.slots.get(index).is_some_and(|s| s.cell.is_none()) {
            // The image holds a context for actions and their arguments.
            // Render scopes record their local reads before delegating here.
            return self
                .context
                .owner_slot(id.0)
                .map(|(_, v)| v.clone())
                .ok_or(Trap::BadScope { pc, depth: 0 });
        }
        let value = self.read_cell(index, pc)?;
        #[cfg(not(exact_core_no_std))]
        if !self.state.pending_direct_slots.is_empty() && !self.changes.contains_key(&index) {
            if let Some((_, direct)) = self
                .state
                .pending_direct_slots
                .iter()
                .find(|(slot, _)| *slot == id)
            {
                return Ok(direct.clone());
            }
        }
        Ok(value)
    }
    exact_core_eval::context_reads!();
    fn executable(&self, id: u32) -> Option<alloc::rc::Rc<[Step]>> {
        let plan = self.state.plan.as_deref()?;
        #[cfg(exact_functions)]
        if id & exact_core_eval::FUNCTION != 0 {
            let body = exact_core_eval::executable_code(plan, id)?;
            return self.state.bodies.resolve(plan, body).ok();
        }
        let row = plan.unsettled_body(id)?;
        #[cfg(test)]
        self.state.derive_runs.set(self.state.derive_runs.get() + 1);
        self.state.bodies.resolve(plan, row.body).ok()
    }
    #[cfg(exact_shared_derives)]
    fn shareable(&self) -> Option<&exact_core_eval::Shareable> {
        Some(&self.state.shareable)
    }
    #[cfg(exact_shared_derives)]
    fn values(&mut self, region: Option<u32>) -> Option<&mut exact_core_eval::Shared> {
        region.is_none().then_some(&mut self.shared)
    }
    fn derive(&mut self, i: u32, pc: usize) -> Result<Value, Trap> {
        let Some(Some(derived)) = self.state.derives.get(i as usize) else {
            return Err(Trap::Malformed { pc });
        };
        if i > self.deriving && derived.alias.is_some() {
            // The graph reserves a source per derive. An alias uses its original
            // slot, leaving the last reserved source free to record this wait.
            self.reads.insert(self.state.graph.clock_source() - 1);
        }
        if DATA && matches!(derived.alias, Some(Alias::Projection)) {
            let cell = derived.slot.0 as usize;
            if let Some(value) = self
                .state
                .data
                .as_ref()
                .and_then(|data| data.projected(cell, i as usize, self.questions))
            {
                self.reads.insert(cell);
                return Ok(value);
            }
        }
        self.slot(derived.slot, pc)
    }
    fn projected_derive(&mut self, id: u32, field: u16, pc: usize) -> Result<Value, Trap> {
        self.read_derived_projection(id, field, pc)
    }
    fn projected_resource(&mut self, id: u32, field: u16, pc: usize) -> Result<Value, Trap> {
        self.read_projection(id, field, pc)
    }
    fn resource(
        &mut self,
        i: u32,
        part: exact_core_eval::ResourcePart,
        pc: usize,
    ) -> Result<Value, Trap> {
        if !DATA {
            return Err(Trap::Malformed { pc });
        }
        let data = self.state.data.as_ref().ok_or(Trap::Malformed { pc })?;
        let i = i as usize;
        let cell = u32::try_from(data.cell(i, part)).map_err(|_| Trap::Malformed { pc })?;
        let value = self.slot(SlotsId(cell), pc)?;
        if matches!(part, exact_core_eval::ResourcePart::Value) {
            // A date is epochAtZero + performanceNow(). Move the origin at
            // the read so timers and actions still observe real elapsed time.
            #[cfg(exact_preview_clock)]
            if let Some(now) = data.host_facts().and_then(|facts| facts.preview_now) {
                let plan = self.state.plan.as_ref().ok_or(Trap::Malformed { pc })?;
                let row = &plan.resources[i];
                if plan.str(row.source) == "exactTime" {
                    let fields = plan.type_(row.ty).fields;
                    if let (Value::Record(values), Some(index)) = (
                        &value,
                        fields
                            .iter()
                            .position(|field| plan.str(plan.field(field).name) == "epochAtZero"),
                    ) {
                        self.reads.insert(self.state.graph.clock_source());
                        let mut values = values.to_vec();
                        values[index] = Value::Number(now - self.state.now_ms);
                        return Ok(Value::record(values));
                    }
                }
            }
            if let Some(items) = data.aggregate(i, self.questions.and_then(|q| q.get(&i))) {
                return Ok(items.clone());
            }
            if let Value::Unit = value {
                if let Some(baked) = self.state.baked.get(&i) {
                    return Ok(baked.read(self.state, i, true).clone());
                }
            }
        }
        Ok(value)
    }
}
