//! Evaluate an action against the committed snapshot and stage its intents together.
use super::*;

// Only the close guard reads a reduction. At dispatch the previous turn has
// installed its frames, including covered visits, and detached departing ones.
#[cfg(any(not(exact_core_product), exact_mac_reports))]
fn reports<const DATA: bool, const SELECT: u32>(
    plan: &Plan,
    state: &State,
) -> Result<BTreeMap<usize, Value>, ActionError> {
    let mut values = BTreeMap::new();
    let empty = BTreeMap::new();
    for (i, slot) in plan.slots.iter().enumerate() {
        let Some(name) = plan.str(slot.name).strip_prefix("@collect:") else {
            continue;
        };
        for (j, action) in plan.actions.iter().enumerate() {
            let Some(key) = plan.str(action.name).strip_prefix("@read:") else {
                continue;
            };
            if key.split('#').next() != Some(name) {
                continue;
            }
            let write = action
                .writes
                .iter()
                .next()
                .ok_or(ActionError::Trap(Trap::Malformed { pc: 0 }))?;
            let anchor = plan.write(write).slot;
            let fixed = plan.slot(anchor).owner.is_none().then(Context::default);
            let mounted = state.region.iter().flat_map(|r| r.live.owners(anchor.0));
            for context in fixed.into_iter().chain(mounted) {
                let mut scope = Image::<DATA, SELECT>::new(state, &empty);
                scope.context = context;
                scope.evaluate(plan, Call::new(plan, ActionsId(j as u32), &[])?)?;
                if matches!(scope.turn.writes.last(), Some((_, Value::Bool(true)))) {
                    values.insert(i, Value::Bool(true));
                    break;
                }
            }
            if values.contains_key(&i) {
                break;
            }
        }
    }
    Ok(values)
}

/// Contract MouseEvent fields in declaration order. A non-pointer press uses zeroes.
pub fn mouse_record(flags: u8, x: f64, y: f64, detail: f64, offset: [f64; 2]) -> Value {
    Value::record(vec![
        Value::Bool(flags & 1 != 0),
        Value::Bool(flags & 2 != 0),
        Value::Bool(flags & 4 != 0),
        Value::Bool(flags & 8 != 0),
        Value::Number(x),
        Value::Number(y),
        Value::Number(detail),
        Value::Number(offset[0]),
        Value::Number(offset[1]),
    ])
}

/// Follow each binding out to its caller and evaluate its curried arguments there.
/// The resolved action runs in the final caller's context (LLP 1243.002 D2).
pub(super) fn resolve_action_prop<const DATA: bool, const SELECT: u32>(
    plan: &Plan,
    scope: &mut Image<'_, DATA, SELECT>,
    mut action: ActionsId,
    mut args: Vec<Value>,
) -> Result<(ActionsId, Vec<Value>), ActionError> {
    let argument = |trap| ActionError::Event(EventError::Argument(trap));
    let state = scope.state;
    let mut depth = 0usize;
    while let Some((def_id, prop_idx)) = plan.component_action_prop(action) {
        if depth >= 16 {
            return Err(argument(Trap::CallDepth { pc: 0 }));
        }
        depth += 1;
        let (use_id, caller_context) = scope
            .context
            .enclosing_component_use()
            .ok_or(ActionError::UnknownAction(action))?;
        scope.context = caller_context;
        let site = exact_plan::ComponentUsesId(use_id);
        if plan.component_use(site).def != def_id {
            continue;
        }
        let binding = plan
            .use_frame(site)
            .and_then(|frame| frame.action_args.iter().nth(prop_idx as usize))
            .ok_or(ActionError::UnknownAction(action))?;
        let ua = plan.component_use_action(binding);
        action = ua.target;
        if ua.curried.is_empty() {
            continue;
        }
        let mut combined = Vec::with_capacity(ua.curried.len as usize + args.len());
        for arg_id in ua.curried.iter() {
            let expr = plan.arg(arg_id).expr;
            let steps = state
                .bodies
                .resolve(plan, expr)
                .map_err(|_| argument(Trap::Malformed { pc: 0 }))?;
            combined.push(eval(state.run, &steps, plan, scope).map_err(argument)?);
        }
        combined.extend(args);
        args = combined;
    }
    Ok((action, args))
}

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    /// Whether dispatching this input can observe the last published layout.
    #[cfg(not(exact_core_no_std))]
    pub fn handler_reads_layout(&self, target: SlotId, kind: EventKind) -> bool {
        let Some(state) = self.state.as_ref() else {
            return false;
        };
        if state.action_hook.is_some() {
            return true;
        }
        if !state.layout_reads.any {
            return false;
        }
        #[cfg(exact_list_selection)]
        if const { SELECT & crate::WINDOWS != 0 }
            && kind == EventKind::Press
            && self
                .row_selection(target)
                .is_some_and(|row| row.handles_press())
        {
            return true;
        }
        // A large plan can have thousands of actions. Inspect only the
        // handlers that receive input and retain their answers for this mount.
        let node = (self.node_site(target)).and_then(|site| self.plan.nodes.get(site.0 as usize));
        // The payload of a message can select any of the node's message handlers.
        node.is_some_and(|node| {
            (node.handlers.iter().map(|id| self.plan.handler(id)))
                .filter(|handler| handler.event == kind)
                .any(|handler| {
                    *state.layout_actions[handler.action.0 as usize]
                        .get_or_init(|| LayoutReads::action(&self.plan, handler.action))
                })
        })
    }

    pub(super) fn press_invocation(
        &self,
        target: SlotId,
        mouse: impl FnOnce() -> Option<Value>,
    ) -> Result<(ActionsId, Vec<Value>, Context<Value>), ActionError> {
        let (action, mut args, context) = self.invocation(target, EventKind::Press, None)?;
        let params = self.plan.action(action).params;
        if args.len() < params.len as usize {
            let last = params.iter().last();
            let ranges = crate::TEXT_RANGES
                && last.is_some_and(|p| self.plan.is_text_range(self.plan.param(p).ty));
            args.push(if ranges {
                // Only the host of an editor has a range to give.
                (mouse().filter(|v| matches!(v, Value::Record(fields) if fields.len() == 3)))
                    .unwrap_or_else(|| {
                        let zero = || Value::Number(0.);
                        Value::record(vec![zero(), zero(), Value::str("")])
                    })
            } else {
                mouse().unwrap_or_else(|| self.keyboard_press(target))
            });
        }
        Ok((action, args, context))
    }

    /// A key or an assistive tool presses the original target without a pointer.
    pub fn keyboard_press(&self, target: SlotId) -> Value {
        let record = mouse_record(0, 0., 0., 0., [0.; 2]);
        if crate::EVENT_FACTS {
            with_facts(record, self.press_facts(|| Some(target), None))
        } else {
            record
        }
    }

    /// Resolve component bindings before allocating a mouse record.
    pub fn dispatch_press_at(
        &mut self,
        target: SlotId,
        now: Option<f64>,
        record: &dyn Fn(&Self) -> Value,
    ) -> Result<Vec<SlotsId>, ActionError> {
        self.dispatch_input(target, EventKind::Press, None, now, Some(record), false)
    }

    /// Only the resolved action can tell us whether to build a keyboard record.
    #[cfg(not(exact_core_no_std))]
    pub fn dispatch_terminal_key(
        &mut self,
        target: SlotId,
        event: EventKind,
        chord: &str,
        record: impl FnOnce() -> Value,
    ) -> Result<Vec<SlotsId>, ActionError> {
        let missing = ActionError::Event(EventError::UnknownTarget(target));
        self.sampled(None, missing, |s| {
            let (action, mut args, context) = s.invocation(target, event, None)?;
            args.push(Value::str(chord));
            if args.len() < s.plan.action(action).params.len as usize {
                args.push(record());
            }
            s.invoke_input(action, &args, context)
        })
    }

    pub fn action(&mut self, id: ActionsId, params: &[Value]) -> Result<(), ActionError> {
        self.invoke(id, params, Context::default(), |_, _| Ok(()))
            .map(drop)
    }

    #[cfg(feature = "app-modules")]
    pub fn root_activation(
        &mut self,
        id: ActionsId,
        args: &[Value],
        now: Option<f64>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        self.sampled(now, ActionError::UnknownAction(id), |s| {
            s.invoke_input(id, args, Context::default())
        })
    }

    pub fn action_at(
        &mut self,
        id: ActionsId,
        params: &[Value],
        now: Option<f64>,
    ) -> Result<(), ActionError> {
        self.sampled(now, ActionError::UnknownAction(id), |s| {
            s.action(id, params)
        })
    }

    /// Run the root's action for an event of a package, and return the slots it wrote.
    #[cfg(any(
        feature = "app-modules",
        not(any(exact_core_product, exact_core_no_std))
    ))]
    pub fn module_event_at(
        &mut self,
        id: ActionsId,
        params: &[Value],
        now: Option<f64>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        self.sampled(now, ActionError::UnknownAction(id), |s| {
            s.invoke(id, params, Context::default(), |_, _| Ok(()))
        })
    }

    /// Sample live time for a multi-argument event delivery (`LLP 1215.003` D3).
    pub fn dispatch_at_args(
        &mut self,
        target: SlotId,
        kind: EventKind,
        extra_args: &[Value],
        now: Option<f64>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        let missing = ActionError::Event(EventError::UnknownTarget(target));
        self.sampled(now, missing, |s| {
            let (action, mut args, context) = s.invocation(target, kind, None)?;
            let remaining = (s.plan.action(action).params.len as usize).saturating_sub(args.len());
            // The values after these are the ones that the action leaves out.
            args.extend(extra_args.iter().take(remaining).cloned());
            #[cfg(any(exact_host_appkit, exact_pointer_capture))]
            let before = s.commands().len();
            let changed = s.invoke_event(action, &args, context, kind)?;
            #[cfg(any(exact_host_appkit, exact_pointer_capture))]
            if cfg!(exact_pointer_capture) && kind == EventKind::Pointerdowncapture
                || cfg!(exact_host_appkit)
                    && (kind == EventKind::Wheel
                        || (crate::PARAGRAPH_MENUS && kind == EventKind::Contextmenu))
            {
                // A down has no native veto. AppKit has already applied a wheel or menu veto.
                s.state
                    .as_mut()
                    .unwrap()
                    .commands
                    .extract_if(before.., |(name, _)| name == "preventDefault")
                    .for_each(drop);
            }
            Ok(changed)
        })
    }
    pub(super) fn invoke(
        &mut self,
        id: ActionsId,
        params: &[Value],
        context: Context<Value>,
        before_settlement: impl FnOnce(&mut Turn<'_>, &State) -> Result<(), CoreFault>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        self.invoke_from(id, params, context, before_settlement, false, false)
    }

    pub(super) fn invoke_input(
        &mut self,
        id: ActionsId,
        params: &[Value],
        context: Context<Value>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        self.invoke_from(id, params, context, |_, _| Ok(()), true, false)
    }

    pub(super) fn invoke_event(
        &mut self,
        id: ActionsId,
        params: &[Value],
        context: Context<Value>,
        _kind: EventKind,
    ) -> Result<Vec<SlotsId>, ActionError> {
        #[cfg(any(not(exact_core_product), exact_mac_reports))]
        if _kind == EventKind::Beforeunload {
            return self.invoke_from(id, params, context, |_, _| Ok(()), true, true);
        }
        self.invoke_input(id, params, context)
    }

    fn invoke_from(
        &mut self,
        id: ActionsId,
        params: &[Value],
        context: Context<Value>,
        before_settlement: impl FnOnce(&mut Turn<'_>, &State) -> Result<(), CoreFault>,
        _user_move: bool,
        _collect: bool,
    ) -> Result<Vec<SlotsId>, ActionError> {
        let input = Call::new(&self.plan, id, params)?;
        let writes = |plan: &Plan, state: &State, _: &mut Turn<'_>| {
            let snapshot = BTreeMap::new();
            #[cfg(any(not(exact_core_product), exact_mac_reports))]
            let snapshot = if _collect {
                reports::<DATA, SELECT>(plan, state)?
            } else {
                snapshot
            };
            let mut scope = Image::<DATA, SELECT>::new(state, &snapshot);
            scope.context = context.clone();
            scope.evaluate(plan, input)?;
            #[cfg(exact_confirm_leave)]
            {
                scope.turn.user_move = _user_move;
            }
            scope.intents()
        };
        self.settle(&context, writes, before_settlement)
    }
}

/// Refuse an invalid input before reserving a turn. Calls made within a turn use the same check.
pub(super) struct Call<'a>(ActionsId, &'a [Value]);

impl<'a> Call<'a> {
    pub(super) fn new(plan: &Plan, id: ActionsId, args: &'a [Value]) -> Result<Self, ActionError> {
        let Some(row) = plan.actions.get(id.0 as usize) else {
            return Err(ActionError::UnknownAction(id));
        };
        if args.len() != row.params.len as usize {
            return Err(ActionError::Arity {
                action: plan.str(row.name).into(),
                expected: row.params.len as usize,
                actual: args.len(),
            });
        }
        for (id, value) in row.params.iter().zip(args) {
            let param = plan.param(id);
            let name = plan.str(param.name);
            check_value(plan, param.ty, value, name.starts_with('@'))
                .map_err(|e| ActionError::argument(e, plan.str(row.name), name))?;
        }
        Ok(Self(id, args))
    }

    /// The decoder checked the action and the count of arguments.
    pub(super) fn within(id: ActionsId, args: &'a [Value]) -> Self {
        Self(id, args)
    }
}

impl<'a, const DATA: bool, const SELECT: u32> Image<'a, DATA, SELECT> {
    pub(super) fn evaluate(&mut self, plan: &'a Plan, input: Call<'a>) -> Result<(), ActionError> {
        let Call(id, params) = input;
        let state = self.state;
        let row = plan.action(id);
        let body = state
            .bodies
            .resolve(plan, row.body)
            .map_err(|_| ActionError::Trap(Trap::Malformed { pc: 0 }))?;
        self.params = params;
        self.allowed = Some((plan, row.writes));
        #[cfg(exact_core_no_std)]
        eval(state.run, &body, plan, self).map_err(ActionError::Trap)?;
        #[cfg(not(exact_core_no_std))]
        {
            let caller = state.running_action.replace(Some(id.0));
            if caller.is_none() && self.turn.writes.is_empty() {
                state.last_write_pcs.borrow_mut().clear();
            }
            let hooked = state
                .action_hook
                .as_ref()
                .filter(|h| h.borrow().markers(id).is_some());
            let result = if let Some(hook) = hooked {
                let mut slots: Vec<_> = state
                    .graph
                    .slots
                    .iter()
                    .take(plan.slots.len())
                    .map(|cell| cell.value.clone())
                    .collect();
                for (slot, value) in state.pending_direct_slots.iter().chain(&self.turn.writes) {
                    if let Some(cell) = slots.get_mut(slot.0 as usize) {
                        *cell = value.clone();
                    }
                }
                let mut writes = Vec::new();
                let mut journal = Vec::new();
                let result = hook.borrow_mut().eval_marked(
                    plan,
                    id,
                    &body,
                    self,
                    &slots,
                    &mut writes,
                    &mut journal,
                );
                if result.is_ok() {
                    self.turn.writes.extend(writes);
                    self.turn.journal.extend(journal);
                }
                result
            } else {
                eval(state.run, &body, plan, self).map(drop)
            };
            state.running_action.set(caller);
            result.map_err(ActionError::Trap)?;
        }
        #[cfg(exact_route_results)]
        if let Ok(index) = plan
            .route_results
            .binary_search_by_key(&id.0, |row| row.action.0)
        {
            let row = &plan.route_results[index];
            self.turn.result = Some(match row.receiver {
                Some(action) => results::Intent::Push(action),
                None => {
                    let arg = row.args.iter().next().ok_or(ActionError::RouterRefused)?;
                    let code = state
                        .bodies
                        .resolve(plan, plan.arg(arg).expr)
                        .map_err(|_| ActionError::RouterRefused)?;
                    results::Intent::Back(
                        eval(state.run, &code, plan, self).map_err(ActionError::Trap)?,
                    )
                }
            });
        }
        Ok(())
    }

    pub(super) fn intents(mut self) -> Result<ActionIntents, ActionError> {
        if DATA {
            for send in &mut self.turn.sends {
                if let Err(trap) = send.check_arguments() {
                    #[cfg(all(
                        not(exact_core_no_std),
                        any(not(exact_core_product), exact_activities)
                    ))]
                    if self.allowed.is_some_and(|(plan, _)| {
                        crate::queries::sends_activity(plan.str(send.source))
                    }) {
                        // An empty argument descriptor preserves the ticket for an ordered
                        // encoding refusal without putting a non-finite number on the wire.
                        send.args.clear();
                        send.args.push(Value::str(""));
                        send.check_arguments().map_err(ActionError::Trap)?;
                        continue;
                    }
                    return Err(ActionError::Trap(trap));
                }
            }
        }
        Ok(self.turn)
    }
}

#[cfg(exact_host_appkit)]
pub enum HistoryStep<'a> {
    Modal(&'a mut bool),
    Navigate(Value),
    Guard(SlotId),
    Route(Value),
}

#[cfg(exact_host_appkit)]
impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    /// Resolve both handlers against the displayed root. A router write by
    /// the swipe owns the step, including any refusal by router admission.
    pub fn dispatch_history(
        &mut self,
        root: SlotId,
        record: Value,
        step: HistoryStep<'_>,
        now: Option<f64>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        self.sampled(now, ActionError::MissingRouter, |s| {
            let router = s.plan.router.ok_or(ActionError::MissingRouter)?;
            let (report, mut args, context) = s.invocation(root, EventKind::Historyswipe, None)?;
            if args.len() < s.plan.action(report).params.len as usize {
                args.push(record);
            }
            let report = Call::new(&s.plan, report, &args)?;
            let next = match step {
                HistoryStep::Navigate(ref url) => {
                    Some(s.invocation(root, EventKind::Navigate, Some(url.clone()))?)
                }
                HistoryStep::Guard(id) => Some(s.press_invocation(id, || None)?),
                HistoryStep::Route(_) | HistoryStep::Modal(_) => None,
            };
            let owner = next.as_ref().map_or(&context, |n| &n.2);
            s.settle(
                owner,
                |plan, state, _| {
                    let changes = BTreeMap::new();
                    let mut scope = Image::<DATA, SELECT>::new(state, &changes);
                    scope.context = context.clone();
                    #[cfg(exact_confirm_leave)]
                    {
                        scope.turn.user_move = true;
                    }
                    scope.evaluate(plan, report)?;
                    if !scope.turn.writes.iter().any(|(slot, _)| *slot == router) {
                        if let Some((action, params, frame)) = &next {
                            let staged = scope
                                .turn
                                .writes
                                .iter()
                                .map(|(slot, value)| (slot.0 as usize, value.clone()))
                                .collect();
                            scope.changes = &staged;
                            scope.shared = Default::default();
                            scope.context = frame.clone();
                            scope.evaluate(plan, Call::new(plan, *action, params)?)?;
                            return scope.intents();
                        }
                        match step {
                            HistoryStep::Route(value) => scope.turn.writes.push((router, value)),
                            HistoryStep::Modal(open) => *open = true,
                            _ => {}
                        }
                    }
                    scope.intents()
                },
                |_, _| Ok(()),
            )
        })
    }
}
