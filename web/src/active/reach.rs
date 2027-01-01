//! The code and slots that a page can reach, and what its router reads.
use super::*;

#[derive(Default)]
pub(crate) struct Reached {
    /// Every code body that the page can evaluate.
    pub(crate) codes: Vec<Code>,
    pub(crate) slots: Vec<u32>,
    pub(crate) reports: BTreeMap<u32, (u32, exact_plan::ActionsId)>,
    pub(crate) top: bool,
    pub(crate) alias_top: bool,
    pub(crate) stack: bool,
    pub(crate) depth: bool,
    pub(crate) moves: bool,
    /// A `replace` whose address can be refused when it runs.
    pub(crate) unchecked_replace: bool,
    pub(crate) can_stack: bool,
    pub(crate) tab: bool,
    pub(crate) tabs: bool,
    pub(crate) record: bool,
    /// The tab of a visit, or the whole visit, which leads to it.
    pub(crate) visit_tab: bool,
    pub(crate) visit_id: bool,
}

/// Whether `codes` read more of the router than the destination of the top visit. The tab that
/// `_context` names in an address decides the rest, and the ID of the visit.
pub(crate) fn reads_context(plan: &Plan, codes: Vec<Code>) -> bool {
    let Some(router) = plan.router else {
        return false;
    };
    let mut reads = Reached::default();
    visit_bodies(plan, codes, |_, ops, inputs, pending| {
        let live = live_operations(plan, ops);
        reads.router_reads(plan, router, &live);
        // A state shows what it starts with, which can be a part of the router.
        let slots = live.iter().filter(|i| i.op == Opcode::LoadSlot);
        pending.extend(slots.map(|i| plan.slots[i.args[0] as usize].init));
        pending.extend_from_slice(inputs);
    });
    reads.shows_stack() || reads.visit_id
}

pub(crate) fn reached<'a>(plan: &'a Plan) -> &'a Reached {
    plan.facts.reached.get_or_init(|| {
        // On routed pages only validators, test hooks and the design's dials can evaluate a
        // derive that has no readers.
        let unread = plan.derives.iter().enumerate().filter(|(id, d)| {
            d.owner.is_none()
                && (plan.router.is_none()
                    || plan.facts.test_hooks
                    || crate::dial::evaluates(plan, *id)
                    || crate::derive::validates(plan, *id as u32))
        });
        let unread: Vec<_> = unread.map(|(_, d)| d.body).collect();
        // The rest reads the plan alone, so the routes share it. A page can leave its drawings or
        // timers out, and the slots that a test reads are known only to a projected page.
        let shared = plan.router.is_some()
            && !plan.facts.test_hooks
            && unread.is_empty()
            && !plan.facts.drawings.enabled()
            && plan.timers.is_whole();
        if shared {
            let reached = &plan.facts.view.reached;
            return reached.get_or_init(|| reach(plan, unread).into()).clone();
        }
        reach(plan, unread).into()
    })
}

impl Reached {
    /// Whether the page can show more of its router than the top visit's own values. The markup of a
    /// release page shows the stack that its path opens. A history entry or `_context` can name
    /// another.
    pub(crate) fn shows_stack(&self) -> bool {
        self.tab || self.tabs || self.stack || self.depth || self.record || self.visit_tab
    }

    fn router_reads(&mut self, plan: &Plan, router: exact_plan::SlotsId, ops: &[Instruction]) {
        use Opcode as O;
        let ty = plan.slot(router).ty;
        let entry = |ty| plan.str(plan.type_(ty).name) == "Entry";
        for (at, op) in ops.iter().enumerate() {
            let id = op.args[0] as usize;
            let movement = crate::regions::changes_router(plan, op);
            self.moves |= movement;
            // Neither a bare store nor a move to the only literal URL adds a visit.
            self.can_stack |= movement
                && op.op == O::Call
                && (plan.routes.len() > 1
                    || !plan.route_params.is_empty()
                    || !plan.query_params.is_empty());
            // An inlined local can print as nav, so both forms need routeTop.
            // A derive, parameter or saved router reads its own stack.
            if op.op == O::Call {
                match Stdlib::from_wire(id as u8) {
                    Some(Stdlib::Replace) => {
                        let literal = ops[..at].last().filter(|v| v.op == O::Str);
                        let valid = literal.is_some_and(|v| {
                            let url = plan.str(exact_plan::StrId(v.args[0] as u32));
                            let url = url.split('#').next().unwrap_or(url);
                            crate::routes::address(plan, url).is_ok()
                        });
                        // A second arm can jump over the literal just before this call.
                        self.unchecked_replace |= !valid
                            || ops[..at]
                                .iter()
                                .any(|v| v.op == O::Jump && v.args[0] == op.pc as u64);
                    }
                    Some(Stdlib::Top) => {
                        self.top = true;
                        self.alias_top |= !ops[..at].last().is_some_and(|prev| {
                            prev.op == O::LoadSlot && prev.args[0] == u64::from(router.0)
                        });
                    }
                    Some(Stdlib::Stack | Stdlib::Params) => self.stack = true,
                    Some(Stdlib::Depth) => self.depth = true,
                    _ => {}
                }
            }
            // Field positions are local to their record type.
            let is_visit = match op.op {
                O::Call => Stdlib::from_wire(id as u8) == Some(Stdlib::Top),
                O::LoadDerive => entry(plan.derives[id].ty),
                _ => false,
            };
            let reads_field = |field| {
                is_visit
                    && ops.get(at + 1).is_some_and(|next| match next.op {
                        // A function that takes the visit is inlined, and reads it from a local.
                        O::BindLocal => {
                            let count = |op| ops[..at].iter().filter(|i| i.op == op).count() as u64;
                            let (bound, dropped) = (count(O::BindLocal), count(O::DropLocal));
                            ops[at + 2..].windows(2).any(|read| {
                                read[0].op == O::LoadLocal
                                    && read[0].args[0] + dropped == bound
                                    && (read[1].op != O::Field || read[1].args[0] == field)
                            })
                        }
                        O::Field => next.args[0] == field,
                        // A derive that answers the visit is followed where it is read.
                        op => op != O::Return,
                    })
            };
            self.visit_id |= reads_field(0);
            self.visit_tab |= reads_field(3);
            let is_router = match op.op {
                O::LoadSlot => plan.slots[id].ty == ty,
                O::LoadDerive => plan.derives[id].ty == ty,
                O::Call => movement,
                _ => false,
            };
            if !is_router {
                continue;
            }
            if let Some(next) = ops.get(at + 1) {
                self.tabs |= next.op == O::Field && next.args[0] == 1;
                match next.op {
                    O::Field if next.args[0] == 0 => self.tab = true,
                    O::Field | O::BindLocal | O::Jump | O::Some | O::List | O::Record => {
                        self.record = true
                    }
                    _ => {}
                }
            }
        }
    }
}

/// `unread` holds the bodies of the derives that run without a reader.
fn reach(plan: &Plan, unread: Vec<Code>) -> Reached {
    #[cfg(test)]
    crate::census::record_visit(&plan.facts.publication_work.reach_walks);
    let mut result = Reached::default();
    let mut slots = writable(plan).clone();
    if plan.facts.test_hooks {
        slots.extend(
            plan.slots
                .iter()
                .enumerate()
                .filter_map(|(id, slot)| slot.owner.is_none().then_some(id as u32)),
        );
    }
    slots.extend(plan.mutations.iter().map(|m| m.slot.0));
    // The store follows the account, which the view need not show.
    slots.extend(plan.facts.kept_pictures.iter().map(|kept| kept.account.0));
    // Route selection itself can depend on reachability. Only inspect literal
    // guards here, without evaluating expressions or asking for route frames.
    let shown = plan.router.map(|_| {
        plan.arms_where(|id, region| {
            let r = plan.region(region);
            if r.kind == exact_plan::RegionKind::When {
                if let Some(exact_plan::Value::Bool(test)) =
                    crate::plan::scalar_literal(plan, r.subject)
                {
                    return r.arms.iter().nth(usize::from(!test)) == Some(id);
                }
            }
            true
        })
    });
    let visible = |arm: Option<ArmsId>| match (&shown, arm) {
        (Some(shown), Some(arm)) => shown[arm.0 as usize],
        _ => true,
    };
    let mut codes = Vec::new();
    result.reports = crate::reports::readers(plan);
    codes.extend(
        result
            .reports
            .values()
            .map(|&(_, action)| plan.action(action).body),
    );
    codes.extend(plan.kept_mutations.iter().map(|row| row.owner));
    let mut hidden = Vec::new();
    for (_, node) in plan.view_nodes() {
        let shown = visible(node.arm);
        let codes = if shown { &mut codes } else { &mut hidden };
        codes.extend(
            crate::plan::bindings(plan, &node)
                .filter(|b| !crate::projection::props::inert_binding(b))
                .map(|b| b.expr),
        );
        codes.extend(crate::drawing::codes(plan, &node));
        for id in node.handlers.iter() {
            let handler = plan.handler(id);
            if let Some(router) = plan.router.filter(|_| shown) {
                // The argument crosses into another body as a complete Router.
                result.record |= plan
                    .action(handler.action)
                    .params
                    .iter()
                    .any(|id| plan.param(id).ty == plan.slot(router).ty);
            }
            codes.extend(handler_codes(plan, &handler));
        }
    }
    for region in &plan.regions {
        let codes = if visible(region.arm) {
            &mut codes
        } else {
            &mut hidden
        };
        codes.extend([region.subject, region.key]);
    }
    codes.extend(plan.facts.replies.actions().map(|id| plan.action(id).body));
    codes.extend(component_args(plan));
    codes.extend(plan.component_use_actions.iter().flat_map(|ua| {
        std::iter::once(plan.action(ua.target).body)
            .chain(ua.curried.iter().map(|a| plan.arg(a).expr))
    }));
    slots.extend(
        plan.component_def_frames
            .iter()
            .flat_map(|df| df.slots.iter().map(|s| s.0)),
    );
    // A tool reads its result and guards even when the view does not.
    for tool in &plan.tools {
        codes.extend(
            [tool.returns, tool.fails, tool.available]
                .into_iter()
                .flatten()
                .map(|id| plan.derive(id).body),
        );
    }
    // The walk follows LoadDerive.
    codes.extend(unread);
    extend_async_inputs(plan, &mut codes);
    codes.extend(plan.route_guards.iter().map(|g| g.predicate));
    // Follow initializers only for reached slots. A slot already seeded by a
    // write, mutation or component frame still needs its initializer visited.
    codes.extend(slots.iter().map(|&id| plan.slots[id as usize].init));
    visit_bodies(plan, codes, |_, ops, inputs, pending| {
        // Lowering still needs slot numbers in both arms. The route bindings
        // follow just the reads and moves the emitted turn can execute.
        for op in ops {
            let id = op.args[0] as u32;
            if matches!(op.op, Opcode::LoadSlot | Opcode::StoreSlot) && slots.insert(id) {
                pending.push(plan.slots[id as usize].init);
            }
        }
        if let Some(router) = plan.router {
            let live = live_operations(plan, ops);
            result.router_reads(plan, router, &live);
            if live.len() != ops.len() {
                // Lowering a skipped arm can still inline a row's `let`.
                hidden.extend_from_slice(inputs);
                // Resource inputs are already roots of this walk.
                pending.extend(live.iter().filter_map(|i| match i.op {
                    Opcode::LoadDerive => Some(plan.derives[i.args[0] as usize].body),
                    _ => plan.direct_call(i).map(|id| plan.action(id).body),
                }));
                return;
            }
        }
        pending.extend_from_slice(inputs);
    });
    let bodies = plan.facts.bodies.take();
    let walked = (bodies.decoded.iter()).filter(|(_, body)| body.0 == bodies.walk);
    result.codes = walked.map(|(code, _)| *code).collect();
    // The names and the order of shared code follow this list, so a page must not depend on the map.
    result
        .codes
        .sort_unstable_by_key(|code| (code.offset, code.len));
    plan.facts.bodies.set(bodies);
    // The view also prints the arm that a literal condition never shows. That arm needs its slots
    // and adds nothing to what the page reads or moves.
    visit_bodies(plan, hidden, |_, ops, inputs, pending| {
        for op in ops.iter().filter(|op| op.op == Opcode::LoadSlot) {
            let id = op.args[0] as u32;
            if slots.insert(id) {
                pending.push(plan.slots[id as usize].init);
            }
        }
        pending.extend_from_slice(inputs);
    });
    result.stack |= result.alias_top;
    // The script takes the visit that asks again from the store itself.
    let visits = plan.visit_status();
    let visits = visits.filter(|row| row.2 == exact_plan::VisitStatus::Asks);
    for slot in plan.router.into_iter().chain(visits.map(|row| row.0)) {
        slots.remove(&slot.0);
    }
    result.slots = slots.into_iter().collect();
    result
}
