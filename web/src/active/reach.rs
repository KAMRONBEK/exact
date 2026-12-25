//! The code and slots that a page can reach, and what its router reads.
use super::*;

#[derive(Default)]
pub(crate) struct Reached {
    /// Every code body that the page can evaluate.
    pub(crate) codes: Vec<Code>,
    pub(crate) slots: Vec<u32>,
    pub(crate) top: bool,
    pub(crate) alias_top: bool,
    pub(crate) stack: bool,
    pub(crate) depth: bool,
    pub(crate) moves: bool,
    pub(crate) can_stack: bool,
    pub(crate) tab: bool,
    pub(crate) tabs: bool,
    pub(crate) record: bool,
}

pub(crate) fn reached<'a>(plan: &'a Plan) -> &'a Reached {
    plan.facts.reached.get_or_init(|| reach(plan))
}

impl Reached {
    fn router_reads(&mut self, plan: &Plan, router: exact_plan::SlotsId, ops: &[Instruction]) {
        use Opcode as O;
        let ty = plan.slot(router).ty;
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

fn reach(plan: &Plan) -> Reached {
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
    // Route selection itself can depend on reachability. Only inspect literal
    // guards here, without evaluating expressions or asking for route frames.
    let visible = |arm| {
        plan.router.is_none()
            || plan.arm_path(arm).all(|(id, region)| {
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
    };
    let mut codes = Vec::new();
    for (_, node) in plan.view_nodes().filter(|(_, n)| visible(n.arm)) {
        codes.extend(
            crate::plan::bindings(plan, &node)
                .filter(|b| !crate::projection::props::inert_binding(b))
                .map(|b| b.expr),
        );
        codes.extend(crate::drawing::codes(plan, &node));
        for id in node.handlers.iter() {
            let handler = plan.handler(id);
            if let Some(router) = plan.router {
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
    codes.extend(
        plan.regions
            .iter()
            .filter(|r| visible(r.arm))
            .flat_map(|r| [r.subject, r.key]),
    );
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
    // The walk follows LoadDerive. On routed pages only validators and
    // test hooks can evaluate a derive that has no readers.
    for (id, d) in plan.derives.iter().enumerate() {
        if d.owner.is_none()
            && (plan.router.is_none()
                || plan.facts.test_hooks
                || crate::derive::validates(plan, id as u32))
        {
            codes.push(d.body);
        }
    }
    extend_async_inputs(plan, &mut codes);
    codes.extend(plan.route_guards.iter().map(|g| g.predicate));
    // Follow initializers only for reached slots. A slot already seeded by a
    // write, mutation or component frame still needs its initializer visited.
    codes.extend(slots.iter().map(|&id| plan.slots[id as usize].init));
    visit_bodies(plan, codes, |ops, inputs, pending| {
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
                // Resource inputs are already roots of this walk.
                pending.extend(
                    live.iter()
                        .filter(|i| i.op == Opcode::LoadDerive)
                        .map(|i| plan.derives[i.args[0] as usize].body),
                );
                return;
            }
        }
        pending.extend_from_slice(inputs);
    });
    let bodies = plan.facts.bodies.take();
    let walked = (bodies.decoded.iter()).filter(|(_, body)| body.0 == bodies.walk);
    result.codes = walked.map(|(code, _)| *code).collect();
    plan.facts.bodies.set(bodies);
    result.stack |= result.alias_top;
    result.slots = slots
        .into_iter()
        .filter(|id| plan.router != Some(exact_plan::SlotsId(*id)))
        .collect();
    result
}
