//! Sensitive controls and build-time value dependencies (LLP 1172.007.000 D5).
use crate::{
    address_check::{self, Sink},
    plan::Plan,
    projection::props,
};
use exact_kernel_style::{NodeType, PropId};
use exact_plan::bytecode::instructions;
use exact_plan::{ActionsId, Code, NodesRow, Opcode, RegionKind, Stdlib, StrId};
use std::{
    cell::OnceCell,
    collections::{BTreeMap, BTreeSet},
};

pub(crate) fn first_sensitive_field(plan: &Plan) -> Option<usize> {
    // Classification may lower expressions, but it must not select page helpers.
    let probe = OnceCell::new();
    plan.nodes
        .iter()
        .enumerate()
        .find_map(|(site, node)| field_matches::<true>(plan, &probe, site, &node).then_some(site))
}

fn field_matches<'p, const SENSITIVE: bool>(
    raw: &'p exact_plan::Plan,
    probe: &OnceCell<Plan<'p>>,
    site: usize,
    node: &NodesRow,
) -> bool {
    let plan = || probe.get_or_init(|| Plan::new(raw));
    let could_be_input = if !SENSITIVE || node.node_type == NodeType::TextInput as u8 {
        true
    } else {
        match crate::projection::nodes::plan_element(plan(), node) {
            Ok((tag, _)) if tag == "select" => false,
            Ok((tag, _)) if tag != "input" => return false,
            _ => true,
        }
    };
    let property = |id, test: fn(&str) -> bool| {
        let Some(binding) = props::binding(raw, site, id) else {
            return false;
        };
        let code = binding.expr;
        if let Some(value) = crate::routes::split::literal_value(raw, code) {
            return test(value);
        }
        let mut scope = crate::expr::Scope::at_arm(plan(), node.arm);
        scope.finite_items = true;
        if !SENSITIVE {
            return crate::expr::any_finite_alternative(plan(), code, &scope, test);
        }
        crate::expr::finite(plan(), code, &scope, &mut |value| match value.as_str() {
            Some(value) if !test(value) => Ok(String::new()),
            _ => Err("field can be sensitive".into()),
        })
        .is_err()
    };
    // HTML autofill processing step 8 falls back to the default for a token
    // list ending in off. Excluding it here also covers ambiguous lists.
    // Step 15 records webauthn as a credential type and keeps the preceding
    // autofill field, so username webauthn leaves the username text ordinary.
    could_be_input && property(PropId::Type, |value| value.eq_ignore_ascii_case("password"))
        || property(PropId::Autocomplete, |value| autofill(value, SENSITIVE))
}

fn autofill(value: &str, sensitive: bool) -> bool {
    value.split_ascii_whitespace().any(|token| {
        let token = token.to_ascii_lowercase();
        token.starts_with("cc-")
            || matches!(
                token.as_str(),
                "one-time-code" | "current-password" | "new-password"
            )
            || sensitive
                && matches!(
                    token.as_str(),
                    "off" | "transaction-currency" | "transaction-amount"
                )
    })
}

#[path = "address_payloads.rs"]
mod address_payloads;
#[path = "finite_writes.rs"]
pub(crate) mod finite_writes;
use finite_writes::Site;

pub(crate) fn addresses(raw: &exact_plan::Plan) -> Result<Vec<(usize, Sink)>, String> {
    if !address_payloads::has_credential_events(raw) {
        return Ok(Vec::new());
    }
    let probe = OnceCell::new();
    let sites: Vec<_> = raw
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(site, node)| {
            (address_payloads::control(&node) && field_matches::<false>(raw, &probe, site, &node))
                .then_some(site)
        })
        .collect();
    if sites.is_empty() {
        return Ok(Vec::new());
    }
    let plan = probe.get_or_init(|| Plan::new(raw));
    let mut index = Default::default();
    let mounts = exact_core_plan::Mounts::new(raw, &mut index);
    let fields = address_payloads::seeds(plan, &mounts, sites);
    if fields.is_empty() {
        return Ok(Vec::new());
    }
    let mut graph = Graph::new(plan)?;
    graph.follow_fills(plan);
    graph.walk(plan)?;
    address_payloads::attach(&mut graph, plan, &mounts)?;
    let mut leaks = BTreeSet::new();
    for (site, origins) in fields {
        let seeds: Vec<_> = origins
            .into_iter()
            .map(|(action, param)| graph.actions[action].params + param)
            .collect();
        let marked = graph.close(&seeds);
        leaks.extend(
            graph
                .sinks
                .iter()
                .filter_map(|&(sink, vertex)| marked[vertex].then_some((site, sink))),
        );
    }
    Ok(leaks.into_iter().collect())
}

// A vertex names a value. Sharing intermediate vertices keeps each operand,
// including each reference to a derive or a local, to one edge per use.
struct Graph {
    edges: Vec<Vec<usize>>,
    clean: usize,
    sinks: Vec<(Sink, usize)>,
    url_args: BTreeMap<StrId, Vec<usize>>,
    derives: usize,
    arms: usize,
    outer_arms: Vec<usize>,
    scopes: Vec<usize>,
    actions: Vec<Action>,
    // Each action parameter and the value prop vertices passed to it directly.
    forwarded: BTreeMap<usize, BTreeSet<usize>>,
    // Set to follow the results of arithmetic in place of text.
    numbers: Option<finite_writes::Numbers>,
}

struct Action {
    params: usize,
    captures: BTreeMap<usize, usize>,
}

struct Branch {
    arm_start: usize,
    end: usize,
    base: usize,
    callbacks: usize,
    locals: usize,
    last_local: Option<usize>,
    otherwise: Option<usize>,
    yes: Option<usize>,
    short_circuit: bool,
}

impl Graph {
    fn new(plan: &Plan) -> Result<Self, String> {
        let derives = plan.slots.len();
        let arms = derives + plan.derives.len();
        let clean = arms + plan.arms.len();
        let mut next = clean + 1;
        let actions = plan
            .actions
            .iter()
            .map(|action| {
                let params = next;
                next += action.params.len as usize;
                Action {
                    params,
                    captures: BTreeMap::new(),
                }
            })
            .collect();
        let mut graph = Self {
            edges: vec![Vec::new(); next],
            clean,
            sinks: Vec::new(),
            url_args: address_check::url_arguments(plan)?,
            derives,
            arms,
            outer_arms: Vec::new(),
            scopes: (arms..clean).collect(),
            actions,
            forwarded: BTreeMap::new(),
            numbers: None,
        };
        graph.outer_arms = plan
            .arms
            .iter()
            .map(|arm| {
                let owner = plan.region(arm.region);
                graph.scope(owner.arm)
            })
            .collect();
        Ok(graph)
    }

    fn bind_components(&mut self, plan: &Plan) -> Result<(), String> {
        let forwarded = std::mem::take(&mut self.forwarded);
        let mut inputs = BTreeMap::new();
        for (id, site) in plan.component_uses.iter().enumerate() {
            let def = plan.component_def(site.def);
            let scope = self.scope(plan.caller_arm(site));
            for (arg, prop) in site.args.iter().zip(def.props.iter()) {
                let value = self.code(plan, plan.arg(arg).expr, 0, scope, None)?;
                let prop = self.derives + prop.0 as usize;
                self.edge(value, prop);
                if !forwarded.is_empty() {
                    inputs.insert((id as u32, prop), value);
                }
            }
        }
        for frame in &plan.component_use_frames {
            let site = plan.component_use(frame.use_id);
            let Some(def) = plan.def_frame(site.def) else {
                continue;
            };
            let scope = self.scope(plan.caller_arm(site));
            for (id, prop) in frame.action_args.iter().zip(def.action_props.iter()) {
                let binding = plan.component_use_action(id);
                let total = plan.action(binding.target).params.len as usize;
                for (i, arg) in binding.curried.iter().enumerate().take(total) {
                    let code = plan.arg(arg).expr;
                    let value = self.code(plan, code, 0, scope, None)?;
                    self.argument(plan, (binding.target, i), Site::Argument(code), value);
                }
                let first = self.actions[prop.0 as usize].params;
                let passed = binding.curried.len as usize..total;
                for (value, i) in (first..).zip(passed.take(plan.action(prop).params.len as usize))
                {
                    let site = Site::Passed(id.0, i);
                    self.argument(plan, (binding.target, i), site, value);
                    for prop in forwarded.get(&value).into_iter().flatten() {
                        let input = inputs.get(&(frame.use_id.0, *prop)).unwrap_or(prop);
                        self.argument(plan, (binding.target, i), site, *input);
                    }
                }
            }
        }
        Ok(())
    }

    fn walk(&mut self, plan: &Plan) -> Result<(), String> {
        for (id, slot) in plan.slots.iter().enumerate() {
            let value = self.code(plan, slot.init, 0, self.scope(slot.owner), None)?;
            // A page starts from finite numbers.
            if self.numbers.is_none() || slot.owner.is_some() {
                self.edge(value, id);
            }
        }
        for (id, action) in plan.actions.iter().enumerate() {
            let params = self.actions[id].params;
            self.code(plan, action.body, params, self.clean, Some(id))?;
        }
        for (id, derive) in plan.derives.iter().enumerate() {
            let value = self.code(plan, derive.body, 0, self.scope(derive.owner), None)?;
            if self.numbers.is_none() || !finite_writes::derive_checked(plan, &derive) {
                self.stop(plan, derive.ty, Site::Derive(id as u32), value);
                self.edge(value, self.derives + id);
            }
        }
        for row in plan.route_results.iter().filter(|row| row.args.len > 0) {
            let receivers = crate::route_results::receivers(plan, row.action);
            let action = row.action.0 as usize;
            for code in row.args.iter().map(|id| plan.arg(id).expr) {
                let params = self.actions[action].params;
                let value = self.code(plan, code, params, self.clean, Some(action))?;
                for &receiver in &receivers {
                    self.argument(plan, (receiver, 0), Site::Result(receiver.0), value);
                }
            }
        }
        for (id, resource) in plan.resources.iter().enumerate() {
            self.resource_address(plan, id, resource)?;
        }
        for region in &plan.regions {
            let outer = self.scope(region.arm);
            let bound = if region.kind != RegionKind::When {
                self.code(plan, region.subject, 0, outer, None)?
            } else {
                self.clean
            };
            if let Some(arm) = region.arms.iter().next() {
                self.edge(bound, self.scope(Some(arm)));
            }
        }
        for (site, node) in plan.nodes.iter().enumerate() {
            let scope = self.scope(node.arm);
            for handler in node.handlers.iter().map(|id| plan.handler(id)) {
                for (i, arg) in handler.args.iter().enumerate() {
                    let code = plan.arg(arg).expr;
                    let value = self.code(plan, code, 0, scope, None)?;
                    if !self.defer_prop(plan, handler.action, i, value) {
                        self.argument(plan, (handler.action, i), Site::Argument(code), value);
                    }
                }
                for (depth, target) in self.actions[handler.action.0 as usize].captures.clone() {
                    self.edge(self.frame_at(scope, depth), target);
                }
            }
            for property in address_check::PROPERTIES {
                if let Some(binding) = props::binding(plan, site, property) {
                    let value = self.code(plan, binding.expr, 0, scope, None)?;
                    self.sink(Sink::Property { site, property }, [value]);
                }
            }
        }
        self.bind_components(plan)
    }

    // A direct edge between the two placeholders would send every caller's
    // value to every caller's action. Defer this edge until we know the use.
    fn defer_prop(&mut self, plan: &Plan, action: ActionsId, index: usize, value: usize) -> bool {
        if self.numbers.is_some() || !(self.derives..self.arms).contains(&value) {
            return false;
        }
        let prop = plan.component_prop((value - self.derives) as u32);
        let target = plan.component_action_prop(action);
        if !matches!((prop, target), (Some((a, _)), Some((b, _))) if a == b) {
            return false;
        }
        let param = self.actions[action.0 as usize].params + index;
        self.forwarded.entry(param).or_default().insert(value);
        true
    }

    fn resource_address(
        &mut self,
        plan: &Plan,
        id: usize,
        resource: &exact_plan::ResourcesRow,
    ) -> Result<(), String> {
        let Some(arguments) = self.url_args.get(&resource.source).cloned() else {
            return Ok(());
        };
        let param = if let Some((list, _)) = plan.resource_each(resource) {
            self.code(plan, list, 0, self.clean, None)?
        } else {
            self.clean
        };
        let mut url = Vec::new();
        for (i, arg) in resource.args.iter().enumerate() {
            if arguments.contains(&i) {
                url.push(self.code(plan, plan.arg(arg).expr, param, self.clean, None)?);
            }
        }
        self.sink(Sink::Resource(id), url);
        Ok(())
    }

    fn frame_at(&self, mut frame: usize, depth: usize) -> usize {
        for _ in 0..depth {
            if frame == self.clean {
                break;
            }
            frame = self.outer_arms[frame - self.arms];
        }
        frame
    }

    fn capture(&mut self, action: usize, depth: usize) -> usize {
        if let Some(&vertex) = self.actions[action].captures.get(&depth) {
            return vertex;
        }
        let vertex = self.value([]);
        self.actions[action].captures.insert(depth, vertex);
        vertex
    }

    fn sink(&mut self, sink: Sink, values: impl IntoIterator<Item = usize>) {
        let vertex = self.value(values);
        self.sinks.push((sink, vertex));
    }

    fn scope(&self, arm: Option<exact_plan::ArmsId>) -> usize {
        arm.map_or(self.clean, |id| self.scopes[id.0 as usize])
    }

    fn edge(&mut self, read: usize, write: usize) {
        if read != self.clean {
            self.edges[read].push(write);
        }
    }

    fn value(&mut self, inputs: impl IntoIterator<Item = usize>) -> usize {
        let vertex = self.edges.len();
        self.edges.push(Vec::new());
        for input in inputs {
            self.edge(input, vertex);
        }
        vertex
    }

    fn close(&self, seeds: &[usize]) -> Vec<bool> {
        let mut marked = vec![false; self.edges.len()];
        let mut pending = seeds.to_vec();
        while let Some(vertex) = pending.pop() {
            if !std::mem::replace(&mut marked[vertex], true) {
                pending.extend(&self.edges[vertex]);
            }
        }
        marked
    }

    fn code(
        &mut self,
        plan: &Plan,
        code: Code,
        params: usize,
        frame: usize,
        action: Option<usize>,
    ) -> Result<usize, String> {
        use Opcode as O;
        let mut stack = Vec::new();
        let mut locals = Vec::new();
        let mut branches: Vec<Branch> = Vec::new();
        let mut callbacks = Vec::new();
        let mut literal = None;
        let mut boolean = None;
        let shape = || "visit writes need a structured expression stack".to_string();
        let pop = |stack: &mut Vec<usize>| stack.pop().ok_or_else(shape);
        for (at, instruction) in instructions(plan.code(code)).enumerate() {
            let op = instruction
                .map_err(|error| format!("visit writes need valid plan code: {error:?}"))?;
            // Only a whole arm of `true` (||) or `false` (&&) decides the result.
            let previous = boolean;
            boolean = (op.op == O::Bool).then_some(op.args[0] != 0);
            let decides = |branch: &Branch, value| {
                branch.otherwise.is_none() && at == branch.arm_start + 1 && previous == Some(value)
            };
            loop {
                if let Some(branch) = branches
                    .pop_if(|branch| branch.end == op.pc && branch.callbacks == callbacks.len())
                {
                    if let Some(yes) = branch.yes {
                        let no = pop(&mut stack)?;
                        stack.push(if branch.short_circuit || decides(&branch, false) {
                            self.clean
                        } else {
                            self.value([yes, no])
                        });
                    }
                } else if let Some((_, list, kind)) = callbacks.pop_if(|(end, _, _)| *end == op.pc)
                {
                    let body = pop(&mut stack)?;
                    locals.truncate(locals.len().checked_sub(2).ok_or_else(shape)?);
                    stack.push(if kind == O::Filter { list } else { body });
                } else {
                    break;
                }
            }
            let id = op.args[0] as usize;
            let (arity, produces) = plan.stack_effect(&op).ok_or_else(shape)?;
            let start = stack.len().checked_sub(arity).ok_or_else(shape)?;
            let args = &stack[start..];
            let mut value = self.clean;
            let right = std::mem::take(&mut literal);
            literal = finite_writes::literal(&op, right);
            match op.op {
                O::LoadSlot => value = id,
                O::LoadDerive => value = self.derives + id,
                O::LoadParam => value = params + id,
                O::LoadItem | O::LoadBound => {
                    value = match action {
                        Some(action) => self.capture(action, id),
                        _ => self.frame_at(frame, id),
                    };
                }
                O::LoadLocal => value = *locals.get(id).ok_or_else(shape)?,
                O::BindLocal => locals.push(args[0]),
                O::DropLocal => {
                    pop(&mut locals)?;
                }
                O::CallActionProp => {
                    if arity != plan.actions[id].params.len as usize {
                        return Err(shape());
                    }
                    for (i, &arg) in args.iter().enumerate() {
                        if !self.defer_prop(plan, ActionsId(id as u32), i, arg) {
                            self.edge(arg, self.actions[id].params + i);
                        }
                    }
                }
                O::Command => {
                    let name = StrId(id as u32);
                    if let Some(action) = action {
                        let sink = Sink::Command {
                            action,
                            pc: op.pc,
                            name,
                        };
                        match plan.str(name) {
                            "openURL" | exact_plan::OPEN_HERE => {
                                self.sink(sink, [*args.first().ok_or_else(shape)?])
                            }
                            "share" => self.sink(sink, [*args.get(2).ok_or_else(shape)?]),
                            _ => {}
                        }
                    }
                }
                O::StoreSlot => {
                    if let Some(action) =
                        action.filter(|_| plan.router == Some(exact_plan::SlotsId(id as u32)))
                    {
                        self.sink(Sink::Route { action, pc: op.pc }, [args[0]]);
                    } else if self.numbers.is_some() {
                        let site = Site::Store(code, op.pc);
                        self.stop(plan, plan.slots[id].ty, site, args[0]);
                    } else {
                        self.edge(args[0], id);
                    }
                }
                O::Send => {
                    let source = StrId(op.args[1] as u32);
                    if let (Some(action), Some(indices)) = (action, self.url_args.get(&source)) {
                        let values = indices
                            .iter()
                            .map(|i| args.get(*i).copied().ok_or_else(shape))
                            .collect::<Result<Vec<_>, _>>()?;
                        let sink = Sink::Mutation {
                            action,
                            mutation: id,
                            source,
                        };
                        self.sink(sink, values);
                    }
                }
                O::JumpIfFalse | O::JumpIfNone => {
                    let tested = pop(&mut stack)?;
                    let otherwise = (op.op == O::JumpIfNone).then_some(tested);
                    branches.push(Branch {
                        arm_start: at + 1,
                        end: usize::MAX,
                        base: stack.len(),
                        callbacks: callbacks.len(),
                        locals: locals.len(),
                        last_local: locals.last().copied(),
                        otherwise,
                        yes: None,
                        short_circuit: false,
                    });
                    stack.extend(otherwise);
                    continue;
                }
                O::Jump => {
                    let branch = branches.last_mut().ok_or_else(shape)?;
                    branch.end = id;
                    match stack.len().checked_sub(branch.base) {
                        Some(0) => {}
                        Some(1) => branch.yes = Some(pop(&mut stack)?),
                        _ => return Err(shape()),
                    }
                    stack.extend(branch.otherwise);
                    branch.short_circuit = match branch.locals.checked_sub(locals.len()) {
                        Some(0) => decides(branch, true),
                        // Older plans drop the saved left operand in each arm.
                        Some(1) => {
                            locals.extend(branch.last_local);
                            true
                        }
                        _ => return Err(shape()),
                    };
                    branch.arm_start = at + 1;
                    continue;
                }
                O::Map | O::Filter => {
                    let list = pop(&mut stack)?;
                    callbacks.push((id, list, op.op));
                    locals.extend([list, self.clean]);
                    continue;
                }
                O::Not | O::Eq | O::Ne | O::Lt | O::Le | O::Gt | O::Ge => {}
                O::Neg if args[0] == self.clean => {}
                O::Call if !self.carries(Stdlib::from_wire(id as u8).ok_or_else(shape)?) => {}
                _ if produces && arity > 0 => value = self.result(&op, args, right),
                _ => {}
            }
            stack.truncate(start);
            if produces {
                stack.push(value);
            }
        }
        if !callbacks.is_empty() || !branches.is_empty() || stack.len() > 1 {
            return Err(shape());
        }
        Ok(stack.pop().unwrap_or(self.clean))
    }
}

#[cfg(test)]
#[path = "visit_writes_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/routes/sensitive_fields.rs"]
mod sensitive_fields;
