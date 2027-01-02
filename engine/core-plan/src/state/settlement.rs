//! Prepare the graph, work and mounted scene in the same core turn.
use super::*;
use exact_core::SmallSort;
use exact_core_data::cell;
use exact_core_eval::ResourcePart;

mod bindings;
use bindings::{check_derive, region_fault};
pub(super) use bindings::{mode_pin, region_refusal};

impl data::Staging<'_> {
    pub(super) fn page<const SELECT: u32>(
        &mut self,
        turn: &mut Turn<'_>,
        resource: usize,
        ticket: u64,
        answer: exact_core_data::Answer,
        sample: bool,
        refuse: impl FnOnce(Trap) -> CoreFault,
    ) -> Result<(), CoreFault> {
        let data = self.state.data.as_ref().ok_or(CoreFault::InvalidPlan)?;
        let run = self.state.run.ok_or(CoreFault::InvalidPlan)?;
        let mut scope = Image::<true>::new(self.state, &self.candidate.changes);
        scope.questions = Some(&self.questions);
        let question = data
            .page_reply(resource, self.plan, run, &mut scope, answer, ticket, sample)
            .map_err(refuse)?;
        // A waiting demand or a changed cursor can ask again in this turn.
        if question
            .page_flags()
            .is_some_and(|f| f[2] == Value::Bool(true))
        {
            self.affected.insert(data.binding(resource));
        }
        self.question::<SELECT>(turn, resource, question)
    }
}

// One reply or clock sample can commit several actions before the two host drains.
#[cfg(any(exact_modal_blur, not(exact_core_product)))]
fn pair_modal_blurs(commands: &mut [(String, Vec<Value>)]) {
    let mut modal = None;
    for (name, args) in commands.iter_mut().rev() {
        match name.as_str() {
            "showModal" => modal = args.first(),
            "focus" | "selectText" | "setRangeText" | "format" if !args.is_empty() => modal = None,
            "blur" if args.is_empty() => {
                if let Some(target) = modal.take() {
                    *name = crate::BLUR_BEFORE_MODAL.to_owned();
                    args.push(target.clone());
                }
            }
            _ => {}
        }
    }
}

// Mount and each commit checked the previous value against this type.
// In a list of records an insertion can shift a whole unchanged suffix.
fn reuses_check(plan: &Plan, ty: exact_plan::TypesId, held: &Value, value: &Value) -> bool {
    use exact_core_eval::same;
    let (Value::List(old), Value::List(new)) = (held, value) else {
        return matches!(value, Value::Record(_) | Value::Option(Some(_))) && same(held, value);
    };
    if exact_plan::Items::ptr_eq(old, new) {
        return true;
    }
    let Some(elem) = plan.type_(ty).elem else {
        return false;
    };
    if plan.type_(elem).kind != exact_plan::TypeKind::Record
        || plan.list_length_violation(ty, new.len()).is_some()
    {
        return false;
    }
    let prefix = old.iter().zip(new).take_while(|(a, b)| same(a, b)).count();
    let tail = &new[prefix..];
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(tail.iter().rev())
        .take_while(|(a, b)| same(a, b))
        .count();
    let changed = &tail[..tail.len() - suffix];
    // For larger edits, the bulk check shares field lookups across rows.
    changed.len() <= new.len() / 8 && changed.iter().all(|item| item.conforms(plan, elem))
}

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    /// Observe the selected visit without issuing work or waiting for covered visits.
    pub fn restoration_lookup(&self, resource: usize) -> Option<(u64, crate::VisitLookup)> {
        let (routes, value) = self.route()?;
        let visit = routes.top_visit(value)?;
        Some((
            visit,
            self.data()?.resources().visit_lookup(resource, visit)?,
        ))
    }

    pub(super) fn settle(
        &mut self,
        context: &Context<Value>,
        writes: impl FnOnce(&Plan, &State, &mut Turn<'_>) -> Result<ActionIntents, ActionError>,
        before_settlement: impl FnOnce(&mut Turn<'_>, &State) -> Result<(), CoreFault>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        self.settle_with_reply(
            context,
            writes,
            before_settlement,
            None,
            false,
            [],
            #[cfg(feature = "app-modules")]
            &mut core::iter::empty(),
        )
    }

    pub(super) fn settle_with_reply(
        &mut self,
        context: &Context<Value>,
        writes: impl FnOnce(&Plan, &State, &mut Turn<'_>) -> Result<ActionIntents, ActionError>,
        before_settlement: impl FnOnce(&mut Turn<'_>, &State) -> Result<(), CoreFault>,
        reply: Option<(exact_core_data::Capability, exact_core_data::Answer)>,
        landed: bool,
        overlays: impl IntoIterator<Item = (usize, Value)>,
        #[cfg(feature = "app-modules")] samples: &mut dyn Iterator<Item = (usize, data::Sample)>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        if SELECT & crate::STATEFUL == 0 {
            return Err(ActionError::MissingRouter);
        }
        let mut writes = Some(writes);
        let mut before_settlement = Some(before_settlement);
        self.settle_turn(
            context,
            &mut |plan, state, turn| {
                let writes = writes.take().ok_or(ActionError::MissingRouter)?;
                writes(plan, state, turn)
            },
            &mut |turn, state| {
                let before = before_settlement.take().ok_or(CoreFault::InvalidPlan)?;
                before(turn, state)
            },
            reply,
            landed,
            overlays.into_iter().collect(),
            #[cfg(feature = "app-modules")]
            samples,
        )
    }

    /// Generic parameters here would compile the whole settlement once for each caller.
    fn settle_turn(
        &mut self,
        context: &Context<Value>,
        writes: &mut dyn FnMut(&Plan, &State, &mut Turn<'_>) -> Result<ActionIntents, ActionError>,
        before_settlement: &mut dyn FnMut(&mut Turn<'_>, &State) -> Result<(), CoreFault>,
        reply: Option<(exact_core_data::Capability, exact_core_data::Answer)>,
        landed: bool,
        overlays: Vec<(usize, Value)>,
        #[cfg(feature = "app-modules")] samples: &mut dyn Iterator<Item = (usize, data::Sample)>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
        let mut kept_intents = Vec::new();
        #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
        let collecting_kept = self.kept_mutations.projected.is_none();
        #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
        let kept_owners: BTreeMap<_, _> = self
            .plan
            .kept_mutations
            .iter()
            .map(|r| (r.mutation.0 as usize, self.kept_owner(r.owner)))
            .collect();
        let (state, font) = self.state.parts_mut().ok_or(ActionError::MissingRouter)?;
        #[cfg(exact_locale_choice)]
        let mut previous_locale = None;
        #[cfg(exact_locale_choice)]
        let mut locale_choice = None;
        #[cfg(all(not(exact_core_no_std), any(not(exact_core_product), exact_forget)))]
        let mut forgotten = Vec::new();
        #[cfg(all(
            exact_restoration_state,
            not(exact_core_no_std),
            any(not(exact_core_product), exact_forget)
        ))]
        let mut assigned = Vec::new();
        let mut next_size = None;
        let paint_rows = self.styles.as_ref().and_then(|s| s.paint());
        let refused_style = crate::field::RefusedStyle::default();
        let mut refusal = None;
        #[cfg(exact_route_results)]
        let mut opening = None;
        let mut turn_did_reset = false;
        let mut turn_asked = Vec::new();
        let mut turn_restarted = BTreeSet::new();
        let mut pane_styles_before = None;
        let mut settled_view = state.settled.clone();
        let mut refuse = |error, fault| {
            refusal = Some(error);
            fault
        };
        let (cap, reply) = if DATA {
            (reply.as_ref().map(|(cap, _)| *cap), reply)
        } else {
            (None, None)
        };
        // The target comes from the live issuing record, and the value is checked
        // against it, before anything is reserved or staged.
        let target = match (cap, delivered::door(&reply, &self.core)) {
            (Some(cap), Some((_, value))) => {
                use exact_core::door::DoorVerdict;
                let data = state.data.as_mut().ok_or(ActionError::MissingRouter)?;
                let target = data.target(cap).ok_or(ActionError::Core(CoreVerdict::Door(
                    DoorVerdict::InvalidIdentity,
                )))?;
                let ty = data.reply_type(&self.plan, target);
                if value.as_ref().is_ok_and(|v| !v.conforms(&self.plan, ty)) {
                    return Err(ActionError::Core(CoreVerdict::Door(
                        DoorVerdict::WrongClass,
                    )));
                }
                data.reserve_failure()
                    .map_err(|_| ActionError::Core(CoreVerdict::ResourceExhausted))?;
                Some(target)
            }
            _ => None,
        };
        let receiver = match target {
            Some(crate::WorkTarget::Mutation { index, .. })
                if DATA && SELECT & crate::MUTATION_OWNERS != 0 =>
            {
                state.mutation_context::<SELECT>(index)
            }
            _ => None,
        };
        let context = receiver.as_ref().unwrap_or(context);
        let reply_outcome = match &reply {
            Some((_, Ok(_))) => Ok(()),
            Some((_, Err(_))) if landed => Ok(()),
            Some((_, Err(cause))) => Err(cause.message().map(str::to_owned)),
            None => Err(None),
        };
        #[cfg(not(exact_core_no_std))]
        let account_landed = match (target, &reply) {
            (Some(crate::WorkTarget::Resource(resource)), Some((_, Ok(value))))
                if DATA
                    && self.plan.str(self.plan.resources[resource].source) == "exactAccount" =>
            {
                Some((resource, value.clone()))
            }
            _ => None,
        };
        // An account answer can name another login than the replies before it. Without any, it
        // names the login of every request so far.
        #[cfg(exact_shared_answers)]
        let other_login = match (target, &reply, &state.data) {
            (Some(crate::WorkTarget::Resource(i)), Some((_, Ok(_))), Some(data)) => {
                self.plan.str(self.plan.resources[i].source) == "exactAccount" && data.heard()
            }
            _ => false,
        };
        #[cfg(not(exact_core_product))]
        let mut staged_sends = Vec::new();
        let mut observing = Vec::new();
        let mut retired = Vec::new();
        let mutation_rows = const { DATA && SELECT & crate::MUTATION_OWNERS != 0 }
            .then(|| state.data.as_ref()?.mutation_rows())
            .flatten();
        #[cfg(exact_confirm_leave)]
        let mut departing = None;
        let operation = |turn: &mut Turn<'_>| {
            let ActionIntents {
                #[cfg(exact_confirm_leave)]
                user_move,
                #[cfg(exact_list_selection)]
                boot_questions,
                #[cfg(exact_list_selection)]
                mut locals,
                #[cfg(exact_list_selection)]
                opened,
                #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
                kept_flags,
                #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
                kept_order,
                mut writes,
                #[cfg(all(not(exact_core_no_std), any(not(exact_core_product), exact_forget)))]
                    forgotten: removed,
                mut journal,
                mut demands,
                sends,
                #[cfg(exact_send_keys)]
                    send_key: _,
                mut commands,
                #[cfg(feature = "clipboard-order")]
                    carried: _,
                #[cfg(any(not(exact_core_product), exact_reveal_results))]
                around,
                head,
                #[cfg(exact_locale_choice)]
                    locale_choice: choice,
                #[cfg(exact_route_results)]
                result,
                did_reset: action_did_reset,
                fenced,
            } = writes(&self.plan, state, turn).map_err(|e| refuse(e, CoreFault::InvalidPlan))?;
            #[cfg(all(not(exact_core_no_std), any(not(exact_core_product), exact_forget)))]
            {
                forgotten = removed;
            }
            #[cfg(not(exact_core_no_std))]
            if !state.pending_direct_slots.is_empty() {
                let mut merged = state.pending_direct_slots.clone();
                merged.extend(writes);
                writes = merged;
            }
            let (reply, mutation_reply, member_reply) = match (reply, target) {
                (Some((cap, value)), Some(crate::WorkTarget::Mutation { .. })) => {
                    (None, Some((cap, value)), None)
                }
                (Some((_, value)), Some(crate::WorkTarget::Resource(resource))) => {
                    (Some((resource, value)), None, None)
                }
                (Some((_, value)), Some(crate::WorkTarget::Member { family, id })) => {
                    (None, None, Some((family, id, value)))
                }
                _ => (None, None, None),
            };
            // Transport consumes the typed arguments here. Publish them only after commit.
            #[cfg(not(exact_core_product))]
            if state.sent.is_some() {
                staged_sends.extend(sends.iter().map(|s| (s.source.0, s.args.clone())));
            }
            #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
            let sends = kept_mutations::collect(
                &self.plan,
                sends,
                &writes,
                collecting_kept,
                kept_order,
                &kept_owners,
                &mut kept_intents,
            );
            let mutation_changes = if DATA {
                state
                    .data
                    .as_mut()
                    .map(|data| {
                        data.mutations(
                            &self.plan,
                            context,
                            &mut observing,
                            sends,
                            &mut writes,
                            head,
                            mutation_reply,
                        )
                    })
                    .transpose()?
                    .flatten()
            } else {
                None
            };
            #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
            if let Some(projected) = &mut self.kept_mutations.projected {
                writes.append(projected);
            }
            if let (true, Some(mutations)) = (DATA, &mutation_changes) {
                writes.extend(mutations.value.clone());
                demands.extend(
                    mutations
                        .refresh
                        .iter()
                        .map(|&resource| (resource, Demand::Refresh)),
                );
            }
            for (id, value) in &writes {
                let row = self.plan.slot(*id);
                let held = &state.graph.slots[id.0 as usize].value;
                if row.owner.is_none() && reuses_check(&self.plan, row.ty, held, value) {
                    continue;
                }
                let name = self.plan.str(row.name);
                check_value(&self.plan, row.ty, value, false)
                    .map_err(|e| refuse(ActionError::write(e, name), CoreFault::TypeMismatch))?;
            }
            #[cfg(not(exact_list_selection))]
            let mut locals = LocalWrites::new();
            // Only the last assignment to the router reaches admission.
            let mut did_reset = false;
            if let Some(slot) = self.plan.router {
                if let Some((_, value)) = writes.iter().rev().find(|(id, _)| *id == slot) {
                    let (routes, link) = state
                        .routing()
                        .filter(|(routes, link)| link.admits(&self.plan, routes, value))
                        .ok_or_else(|| {
                            refuse(ActionError::RouterRefused, CoreFault::InvalidPlan)
                        })?;
                    #[cfg(exact_route_results)]
                    if let Some(intent) = result {
                        opening = intent
                            .stage::<DATA, SELECT>(
                                &self.plan,
                                state,
                                context,
                                value,
                                &mut locals,
                                &mut journal,
                            )
                            .map_err(|e| refuse(e, CoreFault::InvalidPlan))?;
                    }
                    did_reset = action_did_reset
                        && (link.operations.reset)(
                            routes,
                            &state.graph.slots[slot.0 as usize].value,
                            value,
                        );
                }
            }
            if const { SELECT & crate::ROOT_FONT != 0 } {
                if let Some(font) = font.as_deref() {
                    next_size = font.stage(turn, &mut commands, &mut journal)?;
                }
            }
            #[cfg(exact_theme_modes)]
            crate::modes::stage(&self.plan, turn, &mut commands, &mut journal)?;
            if let Some((routes, link)) = state.routing() {
                (link.operations.windows)(routes, &mut commands)
                    .map_err(|e| refuse(e, CoreFault::InvalidPlan))?;
            }
            #[cfg(exact_locale_choice)]
            if choice.is_some() {
                locale_choice = choice;
                if DATA {
                    previous_locale = locale::project(&self.plan, state, &writes, &mut demands);
                }
            }
            let clock = state.graph.clock_source();
            let clock_changed = state.now_ms != state.settled_ms;
            let mut staging = data::Staging {
                plan: &self.plan,
                state,
                candidate: Candidate::default(),
                restarted: BTreeSet::new(),
                affected: state.graph.clock_readers(clock_changed),
                #[cfg(exact_list_selection)]
                questions: boot_questions,
                #[cfg(exact_list_selection)]
                opened,
                #[cfg(not(exact_list_selection))]
                questions: BTreeMap::new(),
            };
            #[cfg(feature = "app-modules")]
            for (resource, sample) in samples {
                staging.sample::<SELECT>(turn, resource, sample, &mut settled_view)?;
            }
            if did_reset && !self.plan.route_guards.is_empty() {
                settled_view.clean = None;
                settled_view.end_answers(&self.plan);
            }
            if let (true, Some(mutations)) = (DATA, &mutation_changes) {
                staging.mutations::<SELECT>(turn, mutations, &observing, context, &mut locals)?;
            }
            #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
            for (index, pending) in kept_flags {
                staging.stage(
                    turn,
                    data::mutation_cell(state.mutation_start, index, false),
                    Value::Bool(pending),
                )?;
            }
            if DATA {
                if did_reset {
                    staging.reset::<SELECT>(turn, &mut demands, fenced, true)?;
                }
                staging.restart(turn, &demands)?;
            }
            if let (true, Some(data)) = (DATA, &state.data) {
                staging
                    .affected
                    .extend(demands.keys().map(|&resource| data.binding(resource)));
                let owed = data
                    .pending_failures()
                    .iter()
                    .filter_map(|(target, ticket, cause)| match *target {
                        crate::WorkTarget::Resource(resource) => {
                            Some((resource, Err(cause.clone()), false, *ticket))
                        }
                        _ => None,
                    });
                let live =
                    reply.map(|(resource, value)| (resource, value, true, cap.unwrap().ticket()));
                for (resource, answer, is_live, ticket) in owed.chain(live) {
                    if !state.route_guards.is_empty() && !state.guards_ask {
                        settled_view.resources.insert(resource);
                    }
                    if SELECT & crate::PAGINATED != 0
                        && self
                            .plan
                            .pagination(exact_plan::ResourcesId(resource as u32))
                            .is_some()
                    {
                        staging.page::<SELECT>(turn, resource, ticket, answer, false, |e| {
                            refuse(
                                ActionError::Trap(e.at(ReadSite::Resource(resource))),
                                CoreFault::InvalidPlan,
                            )
                        })?;
                    } else {
                        // Only the live reply can own the list retained by the decoder.
                        if is_live && SELECT & delivered::DELIVERED != 0 {
                            delivered::stage_reply(&mut staging, turn, resource, answer)?;
                        } else {
                            staging.reply(turn, resource, answer)?;
                        }
                    }
                }
                let owed = data
                    .pending_failures()
                    .iter()
                    .filter_map(|(target, _, cause)| match *target {
                        crate::WorkTarget::Member { family, id } => {
                            Some((family, id, Err(cause.clone())))
                        }
                        _ => None,
                    });
                for (family, id, answer) in owed.chain(member_reply) {
                    let question =
                        data.member_answer(family, id, answer, staging.questions.remove(&family));
                    staging.question::<SELECT>(turn, family, question)?;
                }
            }
            // An optimistic value changes readers without settling the outstanding load.
            for (index, value) in overlays {
                let row = self
                    .plan
                    .resources
                    .get(index)
                    .ok_or(CoreFault::InvalidPlan)?;
                if !value.conforms(&self.plan, row.ty) {
                    return Err(CoreFault::TypeMismatch);
                }
                staging.value(turn, index, value)?;
            }
            last_writes(&mut writes);
            // Staging drops equal values, but assigning the default is still a choice.
            #[cfg(all(
                exact_restoration_state,
                not(exact_core_no_std),
                any(not(exact_core_product), exact_forget)
            ))]
            if self.plan.has_restoration_state() {
                assigned.extend(writes.iter().map(|(id, _)| *id));
            }
            for (id, value) in writes {
                #[cfg(exact_localized)]
                if Some(id) == self.plan.locale && state.graph.slots[id.0 as usize].value != value {
                    let tag = value.as_str().ok_or(CoreFault::TypeMismatch)?;
                    locale::restyle(turn, &self.plan, &self.mounted, tag)?;
                }
                if self.plan.slot(id).owner.is_none() {
                    staging.stage(turn, id.0 as usize, value)?;
                } else {
                    context.stage(&mut locals, id.0, value, exact_core_eval::equivalent)?;
                }
            }
            #[cfg(exact_visit_visible)]
            if let Some((slot, value)) = state.covered_by(&self.plan, &staging.candidate.changes) {
                staging.stage(turn, slot.0 as usize, value)?;
            }
            let edited_visit = DATA && state.visit_inputs.is_some() && !locals.is_empty();
            if edited_visit {
                staging.ask_visits(|id| locals.values().any(|writes| writes.contains_key(&id)))?;
            }
            // A demand can wake other requests through a root resource's flags.
            let local_only = edited_visit
                && demands.is_empty()
                && staging.candidate.changes.is_empty()
                && !clock_changed;
            let mut names = self.mounted.names.clone();
            let mut runs = 0;
            let mut scratch = exact_core_eval::Scratch::default();
            let mut pool = BTreeSet::new();
            let finish = |cand: &mut Candidate<Value>,
                          i: usize,
                          mut reads: BTreeSet<usize>,
                          pool: &mut BTreeSet<usize>| {
                if reads != *cand.reads(&state.graph, i) {
                    cand.subscribe(&state.graph, i, reads);
                } else if reads.len() <= 11 {
                    while reads.pop_first().is_some() {}
                    *pool = reads;
                }
            };

            // Only independent derives run before guards admit the route (LLP 1212.001 D1).
            #[cfg(exact_list_selection)]
            let mut selection_passes = 0;
            let mut guarding = !self.plan.route_guards.is_empty();
            let router = self.plan.router.map(|s| s.0 as usize);
            let hold = self.plan.route_hold_slot().map(|s| s.0 as usize);
            let mut deferred = Vec::new();
            loop {
                let mut shared = exact_core_eval::Shared::default();
                while let Some(index) = staging.affected.pop_first() {
                    let binding = &state.graph.bindings[index];
                    if guarding
                        && (!matches!(binding.target, Destination::Derive(..))
                            || binding
                                .reads
                                .iter()
                                .any(|&r| Some(r) == router || Some(r) == hold))
                    {
                        deferred.push(index);
                        continue;
                    }
                    runs += 1;
                    let mut scope = Image::<DATA>::new(state, &staging.candidate.changes);
                    scope.reads = core::mem::take(&mut pool);
                    // A derive starts without values, since it notes the aliases it waits for.
                    // Its cell can change what a value read, so no value passes it.
                    let derive = matches!(binding.target, Destination::Derive(..));
                    if !derive {
                        scope.shared = core::mem::take(&mut shared);
                    }
                    scope.questions = Some(&staging.questions);
                    if let (true, Destination::Resource(resource)) = (DATA, &binding.target) {
                        let resource = *resource;
                        // Earlier requests can change a shared input during settlement.
                        let local_only = local_only
                            && !binding
                                .reads
                                .iter()
                                .any(|id| staging.candidate.changes.contains_key(id));
                        #[cfg(exact_list_selection)]
                        let local_only = local_only && staging.opened.is_empty();
                        let question = data::ask(
                            &self.plan,
                            state,
                            resource,
                            &mut scope,
                            demands.get(&resource).copied().unwrap_or(Demand::Observe),
                            staging.questions.get(&resource),
                            Some(visits::Edits {
                                state,
                                writes: &locals,
                                #[cfg(exact_list_selection)]
                                opened: &staging.opened,
                                only: local_only.then_some(context),
                            }),
                        )
                        .map_err(|e| {
                            refuse(
                                ActionError::Trap(e.at(ReadSite::Resource(resource))),
                                CoreFault::InvalidPlan,
                            )
                        })?;
                        let mut reads = scope.reads;
                        if local_only {
                            // A skipped sibling still owns its root subscriptions.
                            reads.extend(&binding.reads);
                        }
                        finish(&mut staging.candidate, index, reads, &mut pool);
                        if let Some(question) = question {
                            #[cfg(exact_shared_answers)]
                            let question = {
                                let mut question = question;
                                if !(did_reset
                                    || other_login
                                    || staging.restarted.contains(&resource))
                                {
                                    data::take_answers(&self.plan, state, resource, &mut question);
                                }
                                question
                            };
                            staging.question::<SELECT>(turn, resource, question)?;
                        }
                        continue;
                    }
                    let site = match binding.target {
                        Destination::Property(.., id) => ReadSite::Binding(id),
                        Destination::Style(ref style) => ReadSite::Binding(style.4),
                        Destination::Derive(.., id) => ReadSite::Derive(id),
                        Destination::Resource(i) => ReadSite::Resource(i),
                    };
                    if state.order_members {
                        if let Destination::Derive(_, _, id) = binding.target {
                            scope.deriving = id.0;
                        }
                    }
                    let outcome = state.eval_binding(
                        &self.plan,
                        index,
                        &binding.target,
                        &mut scope,
                        &mut scratch,
                    );
                    let (value, pc) = match outcome {
                        Err(e)
                            if e.refused()
                                && match &binding.target {
                                    Destination::Property(_, f, _) => f.unsets_on_refusal(),
                                    Destination::Style(style) => mode_pin(style.1),
                                    _ => false,
                                } =>
                        {
                            #[cfg(all(
                                not(exact_core_no_std),
                                any(not(exact_core_product), exact_core_dynamic)
                            ))]
                            if let Destination::Property(node, field, _) = binding.target {
                                let site = self
                                    .mounted
                                    .node(node)
                                    .map(|id| id.0)
                                    .or_else(|| turn.declaration(node))
                                    .unwrap_or(node.slot);
                                e.report_unset_href(&self.plan, field, site);
                            }
                            (None, 0)
                        }
                        other => {
                            let (v, pc) = other.map_err(|trap| {
                                refuse(ActionError::Trap(trap.at(site)), CoreFault::InvalidPlan)
                            })?;
                            (Some(v), pc)
                        }
                    };
                    journal.append(&mut scope.turn.journal);
                    // A resource left above, and took the values with it.
                    shared = if derive {
                        Default::default()
                    } else {
                        scope.shared
                    };
                    let reads = scope.reads;
                    finish(&mut staging.candidate, index, reads, &mut pool);
                    match binding.target {
                        Destination::Resource(_) => unreachable!("settled resource question"),
                        Destination::Property(node, field, _) => {
                            let value = match &state.theme {
                                Some(t) => value.map(|v| t.themed(&self.plan, field, v)),
                                None => value,
                            };
                            if let Err(err) = crate::field::publish::<SELECT>(
                                &self.plan,
                                state.columns::<SELECT>(),
                                field,
                                turn,
                                &mut names,
                                node,
                                value.as_ref(),
                                Some(&mut journal),
                            ) {
                                if !(SELECT & crate::CONTROLS != 0
                                    && matches!(err, CoreFault::MalformedStyle))
                                {
                                    return Err(err);
                                }
                            }
                        }
                        Destination::Style(..) if SELECT & crate::BOUND_STYLE == 0 => {
                            return Err(CoreFault::InvalidPlan);
                        }
                        Destination::Style(ref style) => {
                            style.publish(
                                &self.plan,
                                paint_rows,
                                turn,
                                value.as_ref(),
                                &mut journal,
                                &refused_style,
                            )?;
                            #[cfg(exact_localized)]
                            if matches!(
                                style.1,
                                Field::Style(exact_core::style_ir::StylePropId::DIRECTION, _)
                            ) {
                                locale::restore_direction(turn, style.0, &staging)?;
                            }
                        }
                        Destination::Derive(slot, ty, id) => {
                            let v = value.ok_or(CoreFault::TypeMismatch)?;
                            let held = &state.graph.slots[slot.0 as usize].value;
                            check_derive(&self.plan, ty, id, held, &v, pc)
                                .map_err(|cause| refuse(cause, CoreFault::TypeMismatch))?;
                            staging.stage(turn, slot.0 as usize, v)?;
                        }
                    }
                }
                if !guarding {
                    #[cfg(exact_list_selection)]
                    if SELECT & crate::WINDOWS != 0 {
                        // A collection can itself read the keys being ordered.
                        let reordered = staging
                            .reconcile_selection::<DATA, SELECT>(
                                turn,
                                &mut locals,
                                self.styles.as_deref(),
                                &refused_style,
                            )
                            .map_err(|e| region_fault(&self.plan, e, &mut refuse))?;
                        if reordered || !staging.affected.is_empty() {
                            selection_passes += 1;
                            if selection_passes == 16 {
                                return Err(CoreFault::CycleDetected);
                            }
                            continue;
                        }
                    }
                    break;
                }
                guarding = false;
                staging.affected.extend(deferred.drain(..));
                let (_, link) = state.routing().ok_or(CoreFault::InvalidPlan)?;
                let writes = (link.operations.guards)(
                    &self.plan,
                    state,
                    &staging.candidate.changes,
                    &mut settled_view,
                    false,
                )
                .ok_or_else(|| refuse(ActionError::RouterRefused, CoreFault::InvalidPlan))?;
                for (index, value) in writes.slots.into_iter().flatten() {
                    staging.stage(turn, index, value)?;
                }
                #[cfg(exact_visit_visible)]
                if let Some((slot, value)) =
                    state.covered_by(&self.plan, &staging.candidate.changes)
                {
                    staging.stage(turn, slot.0 as usize, value)?;
                }
                if writes.reset {
                    if DATA && !did_reset {
                        staging.reset::<SELECT>(turn, &mut demands, false, false)?;
                        staging.restart(turn, &demands)?;
                    }
                    did_reset = true;
                    settled_view.end_answers(&self.plan);
                }
            }
            #[cfg(exact_confirm_leave)]
            if user_move
                && !did_reset
                && state
                    .split_saved_styles
                    .requests
                    .as_ref()
                    .is_some_and(|r| r.departure.is_some())
            {
                let changes = &staging.candidate.changes;
                let visits = guards::departures(&self.plan, state, changes, turn);
                if !visits.is_empty() {
                    let slot = self.plan.router.unwrap().0 as usize;
                    departing = Some((visits, changes[&slot].clone()));
                    // Roll back the entire proposal, including writes made alongside navigation.
                    return Err(CoreFault::InvalidPlan);
                }
            }
            let data::Staging {
                mut candidate,
                questions,
                restarted,
                ..
            } = staging;
            turn_restarted = restarted;
            if did_reset && !self.plan.route_guards.is_empty() {
                commands.retain(|(cmd, _)| cmd != "openWindow");
            }
            turn_did_reset = did_reset;
            if did_reset {
                let asked = questions.iter().filter(|(_, q)| q.pending());
                turn_asked.extend(asked.map(|(&resource, _)| resource));
            }

            turn.table_work().count(|c| c.bindings_run += runs as u64);
            let mut region_reads = None;
            if let Some(region) = &state.region {
                use exact_core_regions::template::Sole;
                let mut changed = exact_core::small_set(candidate.changes.keys().copied());
                if clock_changed {
                    changed.insert(clock);
                }
                let windows = if const { SELECT & crate::WINDOWS != 0 } {
                    region.windows()
                } else {
                    None
                };
                if DATA && state.project_fields {
                    state.changed_fields(&self.plan, &candidate.changes, &mut changed, |id| {
                        let field = exact_core::small_set([id]);
                        region.reads_any(&field) || windows.is_some_and(|w| w.reads_changed(&field))
                    });
                }
                let reads_changed = region.reads_any(&changed);
                let inputs_changed =
                    reads_changed || windows.is_some_and(|w| w.reads_changed(&changed));
                if !inputs_changed && !locals.is_empty() && region.live.unread(&locals) {
                    region_reads = Some(RegionChange::Unread(locals));
                } else if inputs_changed || !locals.is_empty() {
                    let publish_row = crate::field::repeated::<SELECT>(
                        &self.plan,
                        state.columns::<SELECT>(),
                        self.styles.as_deref(),
                        state.theme.as_ref(),
                        region.descriptions,
                        state.no_grid,
                        &refused_style,
                    );
                    let mut image = Image::<DATA>::new(state, &candidate.changes);
                    image.project_fields = state.project_fields;
                    image.selecting = locals.is_empty()
                        && questions.is_empty()
                        && changed
                            .iter()
                            .all(|&id| self.plan.slots.get(id).is_some_and(|s| s.owner.is_none()));
                    image.questions = Some(&questions);
                    // A family aggregate and each page projection read the
                    // value cell of the resource whose draft they consult.
                    if DATA && region.has_sites() {
                        for &resource in questions.keys() {
                            changed.insert(cell(&self.plan, resource, ResourcePart::Value));
                        }
                    }
                    let base = region.kept_links.map(|links| {
                        let mut program = rows::Program::new::<SELECT>(
                            state,
                            links,
                            region.program::<SELECT>(),
                            region.positions,
                            &publish_row,
                        );
                        if DATA && !questions.is_empty() {
                            program.member_questions =
                                state.data.as_deref().map(|book| (book, &questions));
                            if const { SELECT & crate::PAGINATED != 0 }
                                && !self.plan.resource_pages.is_empty()
                            {
                                program.page_append = Some(append::appended);
                            }
                        }
                        program
                    });
                    let mut render = |sites: Option<&core::cell::RefCell<_>>,
                                      outer: &LocalWrites<Value>,
                                      turn: &mut Turn<'_>|
                     -> Result<bool, CoreFault> {
                        let program = base.map(|program| rows::Program {
                            hook: list::forest::row_hook::<SELECT>(sites),
                            ..program
                        });
                        if !reads_changed && outer.is_empty() {
                            return Ok(false);
                        }
                        if region.has_sites() {
                            let mut parts = region.reads.candidate(&changed, &locals);
                            if !region.positions && region.rows.is_none() {
                                parts.allow_row_shifts();
                            }
                            image.siblings = Some(parts);
                        }
                        let kept = match (&region.rows, &program) {
                            #[cfg(test)]
                            _ if state.force_whole => None,
                            (Some((k, rows)), Some(program)) => (k.fns.turn)(
                                rows.as_ref(),
                                program,
                                &self.plan,
                                turn,
                                region.position.parent,
                                &mut image,
                                &changed,
                                &region.live,
                                outer,
                            )
                            .map_err(|e| region_fault(&self.plan, e, &mut refuse))?
                            .map(|patch| (*k, patch)),
                            _ => None,
                        };
                        let whole = kept.is_none();
                        let change = match kept {
                            Some((_k, patch)) => {
                                #[cfg(test)]
                                {
                                    runs += (_k.fns.rendered)(patch.as_ref());
                                }
                                RegionChange::Rows(patch)
                            }
                            None => {
                                if let Some(sites) = sites {
                                    sites.borrow_mut().begin();
                                }
                                let (change, rendered) = region
                                    .render_whole::<DATA, SELECT>(
                                        &self.plan,
                                        program.as_ref(),
                                        &mut image,
                                        outer,
                                        turn,
                                        sites,
                                        &publish_row,
                                    )
                                    .map_err(|e| region_fault(&self.plan, e, &mut refuse))?;
                                if cfg!(test) {
                                    runs += rendered;
                                }
                                change
                            }
                        };
                        region_reads = Some(change);
                        Ok(whole)
                    };
                    // Keep the renderer and its rollback code behind the same window bit.
                    if let (true, Some(windows)) = (SELECT & crate::WINDOWS != 0, windows) {
                        let sites = core::cell::RefCell::new(windows.sites(
                            base.expect("window link"),
                            &changed,
                            &locals,
                            region.rows.as_ref().map(|(_, kept)| kept.as_ref()),
                        ));
                        let outer = sites.borrow_mut().prepare_turn(turn.table_work());
                        let whole = render(Some(&sites), &outer, turn)?;
                        let (change, rendered) = region
                            .finish_windows::<DATA, SELECT>(
                                &self.plan,
                                base.expect("window link"),
                                &mut image,
                                &outer,
                                turn,
                                sites,
                                &mut region_reads,
                                whole,
                            )
                            .map_err(|e| region_fault(&self.plan, e, &mut refuse))?;
                        if cfg!(test) {
                            runs += rendered;
                        }
                        if !change.is_empty() {
                            region_reads =
                                Some(RegionChange::WithWindows(Box::new((region_reads, change))));
                        }
                    } else {
                        render(None, &locals, turn)?;
                    }
                    journal.append(&mut image.turn.journal);
                }
            }
            if const { DATA && SELECT & crate::MUTATION_OWNERS != 0 } {
                if let (Some(change), Some(old)) = (
                    &region_reads,
                    state.data.as_ref().and_then(|d| d.observers()),
                ) {
                    if !old.is_empty() || !observing.is_empty() {
                        let lives = timers::instance_lives::<SELECT>(state, Some(change));
                        for (index, address) in old.iter().chain(&observing) {
                            if lives
                                .iter()
                                .any(|live| live.mounted_context(address).is_some())
                            {
                                continue;
                            }
                            retired.push(*index);
                            if *index >= self.plan.mutations.len()
                                || self.plan.mutation_status(*index).is_some()
                            {
                                continue;
                            }
                            // The arm and its readers are gone. Reset the two
                            // shared status cells before another mount can read them.
                            let base = data::mutation_cell(state.mutation_start, *index, false);
                            for (i, value) in [(base, Value::Bool(false)), (base + 1, Value::NONE)]
                            {
                                candidate.stage(
                                    &state.graph,
                                    turn,
                                    i,
                                    value,
                                    &mut BTreeSet::new(),
                                    exact_core_eval::equivalent,
                                )?;
                            }
                        }
                    }
                }
            }
            #[cfg(exact_dials)]
            if let Some(inks) = &state.dials {
                crate::dials::stage(&self.plan, turn, inks, paint_rows, |id| {
                    let slot = state.derives[id.0 as usize]?.slot.0 as usize;
                    let settled = || &state.graph.slots[slot].value;
                    let value = candidate.changes.get(&slot);
                    value.unwrap_or_else(settled).as_number()
                })?;
            }
            if let Some(columns) = state.columns::<SELECT>() {
                (columns.store.lines)(turn, &mut journal);
            }
            refused_style.report(&mut journal);
            let live_times = if let Some(lt) = state.live_times::<SELECT>() {
                let still = cfg!(exact_visibility_motion)
                    && commands.iter().any(|(name, _)| name == "motion");
                let (next, _) =
                    lt.stage_update(turn, &mut names, state.now_ms, &lt.context, still)?;
                Some(Box::new(next))
            } else {
                None
            };
            let lines = if journal.len() <= 1 {
                journal
            } else {
                once(journal)
            };
            self.journal
                .try_reserve(lines.len())
                .map_err(|_| CoreFault::AllocationRefused)?;
            // The host journal records a changed encoded value. A sign change
            // across zero still reaches demand readers.
            let written: Vec<_> = candidate
                .written(self.plan.slots.len())
                .filter(|&slot| {
                    state.graph.slots[slot as usize].value != candidate.changes[&(slot as usize)]
                })
                .map(SlotsId)
                .collect();
            // Each instance's gate, key and delay read the turn's candidate state, so a
            // refusal refuses the turn as a root timer's does.
            let instance_timers = (const { SELECT & crate::TIMERS != 0 }
                && !self.plan.component_def_timers.is_empty()
                && (!matches!(region_reads, None | Some(RegionChange::Unread(_)))
                    || self.plan.timers[state.timers.len()..]
                        .iter()
                        .any(|t| t.gated || t.keyed)))
            .then(|| {
                let lives = timers::instance_lives::<SELECT>(state, region_reads.as_ref());
                // Unread local writes reach the standing frames only at the commit.
                let unread = match &region_reads {
                    Some(RegionChange::Unread(writes)) => writes,
                    _ => &LocalWrites::new(),
                };
                timers::reconcile::<DATA>(
                    &self.plan,
                    state,
                    &lives,
                    &candidate.changes,
                    unread,
                    Some(&questions),
                    state.now_ms,
                )
            })
            .transpose()
            .map_err(|e| refuse(e, CoreFault::InvalidPlan))?;
            let timer_updates = if const { SELECT & crate::TIMERS != 0 } && !state.timers.is_empty()
            {
                timers::gate_step::<DATA>(
                    &self.plan,
                    state,
                    &candidate.changes,
                    Some(&questions),
                    state.now_ms,
                )
                .map_err(|e| refuse(e, CoreFault::InvalidPlan))?
            } else {
                Vec::new()
            };
            let work = if !DATA || (questions.is_empty() && mutation_changes.is_none()) {
                None
            } else {
                Some(state.data.as_mut().ok_or(CoreFault::InvalidPlan)?.prepare(
                    &self.plan,
                    turn,
                    questions,
                    mutation_changes,
                    &|i| data::root_reads(&state.graph, Some(&candidate), i),
                )?)
            };
            // Every write, reader, ticket, cancellation and writer count is staged here.
            before_settlement(turn, state)?;
            if state.dialog_host.is_some() {
                use exact_core::DialogTarget::{Anchor, Modal, Popover};
                let prop = crate::vocab::PropId::Popover as u16;
                let ok = |v: &Value, k| {
                    v.as_str()
                        .is_some_and(|id| turn.has_dialog_target(id, prop, k))
                };
                if !commands
                    .iter()
                    .all(|(name, args)| match (name.as_str(), args.as_slice()) {
                        ("close", []) => true,
                        ("close", [id, ..])
                            if state
                                .names_search
                                .zip(id.as_str())
                                .is_some_and(|(names, id)| names(&self.plan, id)) =>
                        {
                            true
                        }
                        // A dialog that goes away in this turn has closed.
                        ("close" | "hidePopover", [id, ..])
                            if id.as_str().is_some_and(|id| turn.unmounts(id)) =>
                        {
                            true
                        }
                        ("showModal" | "close", [id, ..]) => ok(id, Modal),
                        ("showPopover" | "togglePopover", [id, Value::Option(None)])
                        | ("hidePopover", [id]) => ok(id, Popover),
                        (
                            "showPopover" | "togglePopover",
                            [id, src]
                            | [Value::Record(_), id, src]
                            | [Value::Number(_), Value::Number(_), id, src],
                        ) => id != src && ok(id, Popover) && ok(src, Anchor),
                        ("showModal" | "showPopover" | "togglePopover" | "hidePopover", _) => false,
                        _ => true,
                    })
                {
                    return Err(CoreFault::InvalidPlan);
                }
                #[cfg(any(exact_modal_blur, not(exact_core_product)))]
                if state.dialog_host == Some(crate::AdmissionHost::UIKit) {
                    pair_modal_blurs(&mut commands);
                }
            }
            if let Some((_, link)) = state.routing() {
                (link.operations.stage_columns)(
                    &self.plan,
                    state,
                    &candidate.changes,
                    !demands.is_empty(),
                    turn,
                    &mut pane_styles_before,
                )?;
            }
            let effects = (!commands.is_empty()
                || !timer_updates.is_empty()
                || instance_timers.is_some()
                || live_times.is_some())
            .then(|| {
                Box::new(PreparedEffects {
                    commands,
                    #[cfg(any(not(exact_core_product), exact_reveal_results))]
                    around,
                    timer_updates,
                    instance_timers,
                    live_times,
                })
            });
            Ok((
                Prepared {
                    candidate,
                    region_reads,
                    names,
                    runs,
                    lines,
                    work,
                    effects,
                },
                written,
            ))
        };
        let baked = self.styles.as_ref().and_then(|s| s.values());
        let publish = |turn: &mut Turn<'_>| turn.with_baked_styles(baked, operation);
        let result = if let Some(cap) = cap {
            use exact_core::door::{CapabilityClass, Completion};
            self.core.deliver(
                cap.record(),
                Completion {
                    class: CapabilityClass::Resource,
                    seq: None,
                },
                publish,
            )
        } else {
            self.core.turn(publish)
        };
        if let Some(exact_plan::BindingsId(binding)) = refused_style.get() {
            refusal = Some(ActionError::MalformedStyle { binding });
        }
        if let (Some(cap), Some(data)) = (cap, state.data.as_mut()) {
            if matches!(result, Ok(_) | Err(CoreVerdict::Refused(_))) {
                let cause = result.as_ref().err().map(|verdict| {
                    let message = match refusal.as_ref() {
                        Some(
                            ActionError::NonFiniteDerive { name }
                            | ActionError::NonFiniteValue { name },
                        ) => format!("NonFiniteValue {{ name: {name:?} }}"),
                        Some(ActionError::Trap(trap)) => trap.request_message(&self.plan),
                        Some(ActionError::MalformedStyle { binding }) => {
                            crate::style_refusal(&self.plan, *binding)
                        }
                        Some(other) => format!("{other:?}"),
                        None => match verdict {
                            CoreVerdict::Refused(exact_core::RefusalCause::Fault(
                                CoreFault::LayoutRefused(key),
                            )) => host_reads::layout_refusal(&self.core, &self.mounted.names, *key),
                            _ => format!("{verdict:?}"),
                        },
                    };
                    exact_core_data::Failure::new("error", &message, "")
                });
                let outcome = match (&result, &reply_outcome) {
                    (Ok(_), Ok(())) => Ok(()),
                    (Ok(_), Err(msg)) => Err(msg.as_deref()),
                    _ => Err(None),
                };
                data.spent(cap, cause, outcome);
            }
        }
        if result.is_err() {
            if let (Some(rows), Some(data)) = (mutation_rows, state.data.as_mut()) {
                data.truncate_mutations(rows);
            }
            #[cfg(exact_locale_choice)]
            if let (Some(tag), Some(data)) = (previous_locale, state.data.as_mut()) {
                data.replace_resolved_locale(tag);
            }
            if let Some(prev) = pane_styles_before {
                state.split_saved_styles = prev;
            }
        }
        #[cfg(not(exact_core_no_std))]
        if let Some(hook) = &state.action_hook {
            hook.borrow_mut().commit_concluded(result.is_err());
        }
        #[cfg(exact_confirm_leave)]
        if let Some(check) = state
            .split_saved_styles
            .requests
            .as_mut()
            .and_then(|r| r.departure.as_mut())
        {
            check.withheld = departing.is_some();
            if let Some((visits, target)) = departing {
                // The question already on screen describes the first move.
                if check.target.is_none() {
                    check.ticket += 1;
                    check.visits = visits;
                    check.target = Some(target);
                }
                return Ok(Vec::new());
            }
            if let Ok((_, written)) = &result {
                if self.plan.router.is_some_and(|id| written.contains(&id)) {
                    check.visits.clear();
                    check.target = None;
                }
            }
        }
        let (prepared, written) = result.map_err(|v| refusal.unwrap_or(ActionError::Core(v)))?;
        if const { SELECT & crate::ROOT_FONT != 0 } {
            if let (Some(font), Some(size)) = (font, next_size) {
                font.size = size;
            }
        }
        // The turn's own requests take their tickets later, so their answers are kept.
        if turn_did_reset {
            state.end_kept();
            #[cfg(any(exact_data_actor, not(exact_core_product)))]
            if let Some(data) = &state.data {
                state.reset_at = Some(Box::new((state.kept_from, data.send_count())));
            }
        }
        if let Some(data) = state.data.as_mut().filter(|_| DATA) {
            // Installing the turn notes the answers that it brings.
            for resource in turn_restarted {
                data.forget_answer(resource);
            }
        }
        #[cfg(exact_shared_answers)]
        if let (true, Some(data)) = (turn_did_reset || other_login, state.data.as_mut()) {
            data.keep_answers_apart();
        }
        #[cfg(not(exact_core_no_std))]
        {
            state.pending_direct_slots.clear();
            if let (Some((resource, value)), Some(data)) = (account_landed, state.data.as_mut()) {
                data.note_account_answer(resource, &value);
            }
        }
        #[cfg(exact_locale_choice)]
        let kept_language = locale_choice.map(|choice| {
            if let Some(device) = &mut state.locale {
                device.chosen = choice.table;
            }
            choice.tag
        });
        state.last_turn_reset = turn_did_reset;
        state.settled = settled_view;
        let commit = || {
            #[cfg(exact_route_results)]
            let remounted = prepared.region_reads.is_some();
            install::<DATA, SELECT>(state, &mut self.mounted, &mut self.journal, prepared);
            #[cfg(exact_route_results)]
            if remounted || self.plan.router.is_some_and(|id| written.contains(&id)) {
                state.commit_results(&self.plan, opening);
            }
            if const { DATA && SELECT & crate::MUTATION_OWNERS != 0 } {
                if let Some(data) = &mut state.data {
                    for (index, address) in observing {
                        data.observe(index, address);
                    }
                    for index in retired {
                        data.detach(index, state.now_ms);
                    }
                }
            }
        };
        #[cfg(test)]
        work_tests::count_install(commit);
        #[cfg(not(test))]
        commit();
        #[cfg(not(exact_core_product))]
        if let Some(sent) = &mut state.sent {
            for (source, args) in staged_sends {
                let (count, last) = sent.entry(source).or_default();
                *count += 1;
                *last = args;
            }
        }
        #[cfg(all(not(exact_core_no_std), any(not(exact_core_product), exact_forget)))]
        forgotten.retain(|(id, initial)| state.graph.slots[id.0 as usize].value == *initial);
        #[cfg(all(
            exact_restoration_state,
            not(exact_core_no_std),
            any(not(exact_core_product), exact_forget)
        ))]
        state.record_window_choices(&self.plan, &assigned, &forgotten);
        #[cfg(not(exact_core_no_std))]
        if let Some(store) = &state.settings {
            #[cfg(exact_locale_choice)]
            if let Some((slot, tag)) = self.plan.locale.zip(kept_language) {
                if store.load(&self.plan, slot).as_ref() != Some(&tag) {
                    store.save(&self.plan, slot, &tag);
                }
            }
            #[cfg(any(not(exact_core_product), exact_forget))]
            for (id, initial) in &forgotten {
                if self.plan.slot(*id).persist {
                    store.forget(&self.plan, *id, initial);
                }
            }
            for &id in &written {
                let row = self.plan.slot(id);
                #[cfg(any(not(exact_core_product), exact_forget))]
                if forgotten.iter().any(|(forgotten, _)| *forgotten == id) {
                    continue;
                }
                if row.persist && row.owner.is_none() {
                    store.save(&self.plan, id, &state.graph.slots[id.0 as usize].value);
                }
            }
        }
        if turn_did_reset && !self.plan.route_guards.is_empty() {
            self.discard_launches();
        }
        #[cfg(exact_dials)]
        crate::dials::refill(&mut self.styles, &self.core);
        #[cfg(all(exact_kept_mutations, not(exact_core_no_std)))]
        self.kept_mutations.intents.extend(kept_intents);
        let written = self.rested(written);
        if DATA {
            self.ask_guards(turn_did_reset, &turn_asked);
        }
        #[cfg(exact_visit_visible)]
        if self.covers_anew(&written) {
            self.cover_visits();
        }
        Ok(written)
    }
}

/// Keep the final write of each slot, in slot order.
pub(super) fn last_writes(writes: &mut Vec<(SlotsId, Value)>) {
    // Stable sorting keeps the final write first within each slot.
    writes.reverse();
    writes.small_sort_by_key(|&(id, _)| id);
    writes.dedup_by_key(|(id, _)| *id);
}
