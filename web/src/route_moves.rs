use crate::plan::Plan;
use exact_plan::bytecode::{instructions, Instruction};
use exact_plan::{Opcode, Stdlib};

fn shortens(f: Stdlib) -> bool {
    use Stdlib::{Back, Go, Open, Reset, Select};
    matches!(f, Back | Go | Open | Select | Reset)
}

pub(crate) fn moves_router(f: Stdlib) -> bool {
    matches!(f, Stdlib::Push | Stdlib::Replace | Stdlib::ReplaceCovered) || shortens(f)
}

pub(super) fn statement(op: Opcode) -> bool {
    use Opcode::*;
    matches!(
        op,
        StoreSlot | Command | CallActionProp | Send | Refresh | MoreResource | RetryResource
    )
}

#[derive(Default)]
pub(crate) struct Operations {
    pub(super) back: bool,
    pub(super) replace: bool,
    /// `replaceCovered` shares the code of `replace`.
    pub(crate) cover: bool,
    pub(super) select: bool,
    pub(crate) reset: bool,
    pub(super) shorten: bool,
    pub(super) native_pop: bool,
    pub(super) saved: bool,
    pub(super) store: bool,
    pub(crate) capture_on_write: bool,
}

// A running session supports the declared navigation verbs. Its activation
// and the fixed document's stack bindings depend on active::reached.
pub(crate) fn declared<'a>(plan: &'a Plan) -> &'a Operations {
    plan.facts.route_ops.get_or_init(|| {
        let mut ops = Operations::default();
        let router = plan.router.map(|id| u64::from(id.0));
        plan.each_code(&mut |code| {
            let body: Vec<_> = instructions(plan.code(code)).flatten().collect();
            let stores = |i: &Instruction| i.op == Opcode::StoreSlot && Some(i.args[0]) == router;
            // Both arms of a conditional can jump to the same router write.
            let written = |at: usize| {
                let mut rest = body[at + 1..].iter();
                let mut next = rest.next()?;
                while next.op == Opcode::Jump {
                    next = rest.find(|op| op.pc as u64 == next.args[0])?;
                }
                stores(next).then_some(())
            };
            let calls = body.iter().enumerate();
            for (i, op) in calls.filter(|(_, op)| op.op == Opcode::Call) {
                let Some(f) = Stdlib::from_wire(op.args[0] as u8) else {
                    continue;
                };
                ops.capture_on_write |= moves_router(f) && written(i).is_none();
                ops.back |= f == Stdlib::Back;
                ops.cover |= f == Stdlib::ReplaceCovered;
                ops.replace |= matches!(f, Stdlib::Replace | Stdlib::ReplaceCovered);
                ops.select |= f == Stdlib::Select;
                ops.reset |= f == Stdlib::Reset;
                ops.shorten |= shortens(f);
            }
            if let Some(router) = router.filter(|_| body.iter().any(stores)) {
                ops.store = true;
                ops.shorten |= !ops.shorten && stores_live(plan, &body, router, false).is_none();
                ops.saved |= !ops.saved && stores_live(plan, &body, router, true).is_none();
            }
        });
        ops.capture_on_write = !plan.facts.tx_split && (ops.capture_on_write || ops.saved);
        ops
    })
}

/// Whether a `navigate` handler can call `push` or `open`. In a client shell it also hears Back and
/// Forward.
pub(crate) fn moves_links(plan: &Plan) -> bool {
    let handlers = plan.handlers.iter();
    let roots = handlers
        .filter(|h| h.event == exact_plan::EventKind::Navigate)
        .map(|h| h.action)
        .collect();
    let bodies = plan.action_targets(roots).into_iter();
    let verbs = [Stdlib::Push, Stdlib::Open].map(|verb| u64::from(verb as u8));
    plan.any_instruction(bodies.map(|id| plan.action(id).body).collect(), |op| {
        op.op == Opcode::Call && verbs.contains(&op.args[0])
    })
}

pub(crate) fn back_or_select(plan: &Plan) -> bool {
    if plan.router.is_none() || !crate::active::reached(plan).moves {
        return false;
    }
    let calls = declared(plan);
    calls.back || calls.select || calls.reset
}

pub(crate) fn operations(plan: &Plan) -> Operations {
    let calls = declared(plan);
    // Development can invoke route operations without an authored call.
    let dev = plan.facts.development;
    let sheets = super::split::declared_sheets(plan);
    let shorten = calls.shorten || sheets || super::split::asks_modal(plan);
    let replace = dev || calls.replace || plan.route_hold_slot().is_some();
    Operations {
        back: dev || calls.back || sheets || super::split::has_route_modal(plan),
        shorten,
        // An embed can go back without an authored call.
        native_pop: shorten || dev || super::one_document(plan),
        replace: replace || crate::route_window::enabled(plan),
        select: dev || calls.select,
        reset: dev || calls.reset,
        ..*calls
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RouterOperand {
    Other,
    Live,
    Direct,
}

// Track only the origin of the router argument and statically join alternatives.
#[rustfmt::skip]
pub(super) fn stores_live(
    plan: &Plan,
    code: &[Instruction],
    router: u64,
    allow_shrinking: bool,
) -> Option<()> {
    use RouterOperand::*;
    use exact_plan::Opcode as O;
    // One arm can keep the live router while the other moves it.
    let direct = |value| value == Direct || allow_shrinking && value == Live;
    let join = |values: &mut Vec<RouterOperand>, incoming: Vec<RouterOperand>| {
        (values.len() == incoming.len()).then_some(())?;
        for (value, other) in values.iter_mut().zip(incoming) {
            if *value != other {
                *value = if direct(*value) && direct(other) { Direct } else { Other };
            }
        }
        Some(())
    };
    super::forward(code.iter().copied().map(Some), join, |values, inst| {
        let id = inst.args[0];
        let (pop, produces) = plan.stack_effect(inst)?;
        let first = values.len().checked_sub(pop)?;
        let push = match inst.op {
            O::Call => {
                let f = Stdlib::from_wire(id as u8)?;
                let moves_live = values.get(first) == Some(&Live)
                    && moves_router(f)
                    && (allow_shrinking || !shortens(f));
                Some(if moves_live { Direct } else { Other })
            }
            O::LoadSlot if id == router => Some(Live),
            O::StoreSlot if id == router && !direct(*values.last()?) => return None,
            _ => produces.then_some(Other),
        };
        values.truncate(first);
        values.extend(push);
        if statement(inst.op) {
            values.fill(Other);
        }
        Some(())
    })?;
    Some(())
}
