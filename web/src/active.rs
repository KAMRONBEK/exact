//! Only live bindings and admitted action bodies enter the activation closure.
#[path = "events.rs"]
pub(crate) mod events;
mod fields;
mod operations;
mod reach;
use crate::control_emission::choose;
use crate::diagnostic::reject_if;
use crate::events::Template;
use crate::lowering::{live, lower, Expr, Stage, REPEATS};
use crate::plan::Plan;
use crate::projection::props::{disposition, Disposition, Printer};
use exact_kernel_style::{NodeType, PropId, PropList};
use exact_plan::{
    bytecode::Instruction, ArmsId, BindingKind, Code, EventKind, HandlersId, NodesId, Opcode,
    RegionKind, RegionsId, Stdlib, TypeKind, TypesId,
};
pub(crate) use fields::{departing_field, focused_field, form};
use operations::live_operations;
pub(crate) use operations::{
    reads_host, reads_host_or_url, reads_mutation, reads_request_state, reads_resource,
    uses_resource,
};
pub(crate) use reach::{reached, reads_context, Reached};
use std::{
    collections::{btree_map::Entry, BTreeMap, BTreeSet},
    rc::Rc,
    sync::{Arc, Mutex},
};

type Writes = Vec<(u32, Expr)>;

struct Handler {
    event: EventKind,
    writes: Writes,
    checks: Vec<Rc<Expr>>,
    argument: Option<Argument>,
    staging: Vec<Stage>,
    temporaries: bool,
    derives: Vec<usize>,
}

struct Argument {
    value: Expr,
    staging: Vec<Stage>,
    name: Option<String>,
}

struct DeriveGuard {
    id: usize,
    value: Expr,
    staging: Vec<Stage>,
    reads: BTreeSet<u32>,
    numeric: bool,
}

impl Handler {
    fn dependencies(&self, guards: &[DeriveGuard], slots: &mut BTreeSet<u32>) {
        for (id, expr) in &self.writes {
            slots.insert(*id);
            expr.slots(slots);
        }
        if let Some(argument) = &self.argument {
            argument.value.slots(slots);
            for stage in &argument.staging {
                stage.dependencies(slots);
            }
        }
        for stage in &self.staging {
            stage.dependencies(slots);
        }
        for check in &self.checks {
            check.slots(slots);
        }
        for id in &self.derives {
            slots.extend(&guards[*id].reads);
        }
    }
}

#[derive(Default)]
pub(crate) struct Active {
    bindings: BTreeMap<(u32, PropId), Expr>,
    handlers: BTreeMap<(u32, u32), Handler>,
    slots: BTreeMap<u32, Expr>,
    empty_text: BTreeSet<u32>,
    symbol_labels: BTreeSet<u32>,
    derive_guards: Option<Vec<DeriveGuard>>,
    guards_by_slot: BTreeMap<u32, Vec<usize>>,
    /// Managed text inputs and their initial values when no live binding supplies one.
    controls: BTreeMap<u32, Option<String>>,
}

pub(crate) fn numeric(plan: &Plan, ty: TypesId) -> bool {
    let ty = plan.type_(ty);
    ty.kind == TypeKind::Number
        || ty.kind == TypeKind::Option
            && ty
                .elem
                .is_some_and(|elem| plan.type_(elem).kind == TypeKind::Number)
}

/// A page that would otherwise use direct assignments needs a turn when a binding has no direct
/// writer, a loop repeats an active site or an action exceeds the scalar emitter.
pub(crate) fn needs_turns(plan: &Plan) -> bool {
    *plan.facts.scalar_fallback.get_or_init(|| {
        if plan.handlers.is_empty()
            || crate::resource::independent_live(plan)
            || crate::height_drag::selected(plan).is_some()
        {
            return false;
        }
        let mut probe = Active::default();
        // Lowering checks each slot's type. Check its initializer only when emitting the script.
        probe
            .slots
            .extend((0..plan.slots.len() as u32).map(|id| (id, Expr::Unit)));
        if !plan.facts.local_actions {
            return crate::bindings::changing_props(plan)
                .any(|(node, b)| probe.binding(plan, &node, &b).is_err())
                || crate::regions::emitted_handlers(plan)
                    .any(|id| probe.handler(plan, id).is_err())
                || plan.view_nodes().any(|(_, node)| {
                    crate::regions::emitted_node(plan, &node)
                        && crate::admission::repeats_active(plan, &node)
                });
        }
        // A sibling can have a scalar action but a label only turns can update.
        let mut census = crate::census::Census::default();
        plan.view_nodes()
            .filter(|(_, node)| {
                node.node_type != NodeType::Head as u8 && crate::regions::emitted_node(plan, node)
            })
            .any(|(site, node)| {
                probe.node(plan, NodesId(site as u32), "", None, false, &mut census);
                !census.refusals.is_empty() || crate::admission::repeats_active(plan, &node)
            })
    })
}

/// Whether an action calls another. Only a turn keeps the writes of both together.
fn calls(plan: &Plan) -> bool {
    crate::regions::emitted_handlers(plan).any(|id| {
        let code = plan.code(plan.action(plan.handler(id).action).body);
        exact_plan::bytecode::instructions(code)
            .flatten()
            .any(|op| plan.direct_call(&op).is_some())
    })
}

/// Whether an action writes a slot after another write. The resource script takes both only
/// in a turn.
pub(crate) fn writes_again(plan: &Plan) -> bool {
    calls(plan)
        || crate::regions::emitted_handlers(plan).any(|id| {
            let code = plan.code(plan.action(plan.handler(id).action).body);
            let writes = exact_plan::bytecode::instructions(code)
                .flatten()
                .filter(|op| op.op == Opcode::StoreSlot);
            (writes.skip(1)).any(|op| plan.router.is_none_or(|r| op.args[0] != u64::from(r.0)))
        })
}

/// Whether an action refreshes after a write or another refresh. The resource script takes one
/// of them, so the page needs turns.
pub(crate) fn refreshes_after(plan: &Plan) -> bool {
    calls(plan)
        || crate::regions::emitted_handlers(plan).any(|id| {
            let code = plan.code(plan.action(plan.handler(id).action).body);
            exact_plan::bytecode::instructions(code)
                .flatten()
                .filter(|op| matches!(op.op, Opcode::StoreSlot | Opcode::Refresh))
                .skip(1)
                .any(|op| op.op == Opcode::Refresh)
        })
}

fn record_binding(plan: &Plan, node: u32, prop: PropId, census: &mut crate::census::Census) {
    for id in plan.node(NodesId(node)).bindings.iter() {
        let binding = plan.binding(id);
        if binding.kind == BindingKind::Prop && binding.id == prop as u16 {
            census.record(crate::census::binding_key(NodesId(node), id), "script");
        }
    }
}

impl Active {
    pub fn node(
        &mut self,
        plan: &Plan,
        site: NodesId,
        tag: &str,
        initial: Option<&PropList>,
        form: bool,
        census: &mut crate::census::Census,
    ) -> bool {
        let node = plan.node(site);
        let owner = format!("node:{}", site.0);
        let mut marked = false;
        for id in node.bindings.iter() {
            let binding = plan.binding(id);
            if crate::projection::props::fixed_markup(plan, &node, &binding)
                || plan.facts.local_actions && !depends_on_route(plan, binding.expr)
            {
                census.record(crate::census::binding_key(site, id), "markup");
                continue;
            }
            match self.binding(plan, &node, &binding) {
                Ok(Some((prop, value))) => {
                    if prop == PropId::Text && initial.and_then(|p| p.str(prop)) == Some("") {
                        self.empty_text.insert(site.0);
                    }
                    if tag == "svg" && prop == PropId::AccessibilityLabel {
                        self.symbol_labels.insert(site.0);
                    }
                    self.bindings.insert((site.0, prop), value);
                    marked = true;
                }
                Ok(None) => {}
                Err(why) => census.refuse(&owner, why),
            }
        }
        if crate::projection::nodes::managed_text(plan, &node) {
            let value = initial
                .filter(|_| !self.bindings.contains_key(&(site.0, PropId::Value)))
                .and_then(|p| p.str(PropId::Value));
            self.controls.insert(site.0, value.map(str::to_owned));
            marked = true;
        }
        let event_shape = if form {
            Ok(())
        } else {
            crate::census::Census::one_handler(node.handlers.len)
        };
        if let Err(why) = &event_shape {
            census.refuse(&owner, why);
        }
        for id in node.handlers.iter() {
            if crate::snapshot::navigation(plan, site, tag == "a") {
                census.record(format!("handler {}", id.0), "markup");
                continue;
            }
            match self.handler(plan, id) {
                Ok(handler) if event_shape.is_ok() => {
                    self.handlers.insert((site.0, id.0), handler);
                    marked = true;
                }
                Ok(_) => {}
                Err(why) => census.refuse(&owner, why),
            }
        }
        marked
    }

    pub(crate) fn bind_head(
        &mut self,
        plan: &Plan,
        site: NodesId,
        binding: &exact_plan::BindingsRow,
    ) -> Option<()> {
        let (prop, value) = self.binding(plan, &plan.node(site), binding).ok()??;
        // Direct bindings run after the slot writes. Escaping can still refuse the edit.
        let mut helpers = Default::default();
        value.helpers(&mut helpers);
        if helpers.has(crate::expr::Helper::EscapeHtml) {
            return None;
        }
        self.bindings.insert((site.0, prop), value);
        Some(())
    }

    pub(crate) fn bound(&self, site: NodesId, prop: u16) -> bool {
        PropId::from_wire(prop).is_some_and(|p| self.bindings.contains_key(&(site.0, p)))
    }

    fn binding(
        &mut self,
        plan: &Plan,
        node: &exact_plan::NodesRow,
        binding: &exact_plan::BindingsRow,
    ) -> Result<Option<(PropId, Expr)>, String> {
        // Each occurrence already shows the value that it keeps.
        if crate::bindings::settled(plan, binding.expr, node.arm) {
            return Ok(None);
        }
        // The runner can render fixed inputs even when scalar lowering cannot.
        let body = match lower(plan, binding.expr) {
            Ok(body) => body,
            Err(_) if !reads_changing_state(plan, binding.expr) => return Ok(None),
            Err(_) => live(plan, binding.expr, None)
                .map_err(|why| crate::lowering::refusals(plan, binding.expr, why))?,
        };
        let mut slots = BTreeSet::new();
        body.value.slots(&mut slots);
        reject_if(!body.writes.is_empty(), "a binding writes state")?;
        if slots.is_empty() {
            return Ok(None);
        }
        let prop = (binding.kind == BindingKind::Prop)
            .then(|| PropId::from_wire(binding.id))
            .flatten()
            .filter(|&id| crate::bindings::direct_prop(plan, node, id));
        if prop.is_none() && slots.iter().all(|&id| !changing_slot(plan, id)) {
            return Ok(None);
        }
        let prop = prop.ok_or("active binding needs the script with turns")?;
        reject_if(
            prop == PropId::ImageSource
                && crate::projection::props::artwork::drawn(plan, node, &body.value),
            "a changing symbol needs the script with turns",
        )?;
        self.keep(plan, &slots)?;
        Ok(Some((prop, body.value)))
    }

    fn handler(&mut self, plan: &Plan, id: HandlersId) -> Result<Handler, String> {
        use events::Carried::{Control, Key, Text};
        let handler = plan.handler(id);
        let event = events::admit(handler.event)?;
        let action = plan.action(handler.action);
        let single_param = || plan.param(action.params.iter().next().unwrap());
        let lower = |code, args: &[Expr], site: &str| {
            live(plan, code, Some(args))
                .map_err(|why| format!("{site}: {}", crate::lowering::refusals(plan, code, why)))
        };
        let mut checks = Vec::new();
        let mut argument = None;
        let mut parameter = |value: Expr, staging: Vec<Stage>, name: Option<String>| {
            let repeated = || {
                walk(plan, vec![action.body])
                    .iter()
                    .filter(|i| i.op == Opcode::LoadParam && i.args[0] == 0)
                    .nth(1)
                    .is_some()
            };
            if staging.is_empty() && name.is_none() && !repeated() {
                return vec![value];
            }
            let captured = Expr::Parameter(Rc::new(value.clone()), name.is_some());
            argument = Some(Argument {
                value,
                staging,
                name,
            });
            vec![captured]
        };
        let input = handler.event == EventKind::Input;
        let args = match (handler.args.len, action.params.len, input) {
            (0, 0, false) => vec![],
            (1, 1, false) => {
                let code = plan.arg(handler.args.iter().next().unwrap()).expr;
                let body = lower(code, &[], "an event handler argument")?;
                reject_if(
                    !body.writes.is_empty(),
                    "an event handler argument writes state",
                )?;
                checks.extend(body.checks);
                let param = single_param();
                let name = plan.str(param.name);
                let name = (!name.starts_with('@')
                    && numeric(plan, param.ty)
                    && body.value.arithmetic()
                    && !body.value.finite_by_construction())
                .then(|| name.to_owned());
                parameter(body.value, body.staging, name)
            }
            (0, 1, _)
                if matches!(event.carried, Text | Control | Key)
                    && plan.type_(single_param().ty).kind == TypeKind::String =>
            {
                parameter(Expr::Input, Vec::new(), None)
            }
            _ => return Err("an event handler beyond one scalar parameter".into()),
        };
        let body = lower(action.body, &args, "an event handler")?;
        if !matches!(body.value, Expr::Unit) || body.writes.is_empty() {
            return Err("an event handler needs state assignments".into());
        }
        checks.extend(body.checks);
        if self.derive_guards.is_none() {
            let guards = plan
                .derives
                .iter()
                .enumerate()
                .filter(|(id, _)| crate::derive::may_need_root_guard(plan, *id))
                .filter_map(|(id, d)| {
                    let body = match live(plan, d.body, Some(&[])) {
                        Ok(body) => body,
                        // The script with turns checks this derive.
                        Err(why) => return (why == REPEATS).then_some(Err(why)),
                    };
                    let numeric = numeric(plan, d.ty) && body.value.arithmetic();
                    if !numeric && !body.temporaries {
                        return None;
                    }
                    let mut reads = BTreeSet::new();
                    body.value.slots(&mut reads);
                    for stage in &body.staging {
                        stage.dependencies(&mut reads);
                    }
                    Some(Ok(DeriveGuard {
                        id,
                        value: body.value,
                        staging: body.staging,
                        reads,
                        numeric,
                    }))
                })
                .collect::<Result<Vec<_>, String>>()?;
            for (id, guard) in guards.iter().enumerate() {
                for slot in &guard.reads {
                    self.guards_by_slot.entry(*slot).or_default().push(id);
                }
            }
            self.derive_guards = Some(guards);
        }
        let guards = self.derive_guards.as_deref().unwrap_or_default();
        let derives: BTreeSet<_> = body
            .writes
            .iter()
            .filter_map(|(slot, _)| self.guards_by_slot.get(slot))
            .flatten()
            .copied()
            .collect();
        let handler = Handler {
            event: handler.event,
            writes: body.writes,
            checks,
            argument,
            staging: body.staging,
            temporaries: body.temporaries,
            derives: derives.into_iter().collect(),
        };
        let mut slots = BTreeSet::new();
        handler.dependencies(guards, &mut slots);
        self.keep(plan, &slots)?;
        Ok(handler)
    }

    fn keep(&mut self, plan: &Plan, ids: &BTreeSet<u32>) -> Result<(), String> {
        for &id in ids {
            if let Entry::Vacant(slot) = self.slots.entry(id) {
                slot.insert(Expr::initializer(plan, plan.slots[id as usize].init)?);
            }
        }
        Ok(())
    }

    pub fn script(
        &self,
        plan: &Plan,
        cold: crate::control::ColdControls,
        census: &mut crate::census::Census,
    ) -> Result<String, String> {
        if self.handlers.is_empty() && self.controls.is_empty() {
            return Ok(String::new());
        }
        let guards = self.derive_guards.as_deref().unwrap_or_default();
        let mut readers = BTreeMap::new();
        let mut reached = BTreeSet::new();
        let mut nodes: BTreeSet<_> = self.controls.keys().collect();
        for ((node, _), handler) in &self.handlers {
            nodes.insert(node);
            for (id, _) in &handler.writes {
                readers.entry(*id).or_insert_with(Vec::new);
            }
            handler.dependencies(guards, &mut reached);
        }
        let mut helpers = crate::expr::Helpers::default();
        let mut images = false;
        let mut image_sources = String::new();
        for (key @ (node, prop), value) in &self.bindings {
            let mut reads = BTreeSet::new();
            value.slots(&mut reads);
            let mut live = *prop == PropId::Value && self.controls.contains_key(node);
            for slot in &reads {
                if let Some(bindings) = readers.get_mut(slot) {
                    bindings.push((key, value));
                    live = true;
                }
            }
            if live {
                reached.extend(reads);
                if !matches!(disposition(*prop), Disposition::Metadata(_)) {
                    nodes.insert(node);
                }
                if *prop == PropId::ImageSource {
                    images = true;
                    if !plan.facts.asset_urls.is_empty() {
                        value.helpers(&mut helpers);
                        image_sources.push_str(&format!("n{node}._source={};", value.js()));
                    }
                }
            }
        }
        let root = crate::embed_build::script_root(census.fragment.as_deref());
        let mut js = format!("const r={root};");
        let mut buttons = self
            .handlers
            .iter()
            .filter(|(_, h)| h.event == EventKind::Press);
        let first = buttons.next().map(|((id, _), _)| *id);
        let multiple = buttons.next().is_some();
        // This script can update attributes but never replaces the page's buttons.
        if census.embed.is_none()
            && !census.split_regions
            && !census.tx_split
            && (multiple
                || first.is_some_and(|id| self.bindings.contains_key(&(id, PropId::Disabled))))
        {
            js.extend(crate::press_keys::held(plan, false));
        }
        let single = first
            .filter(|_| !multiple && cold.press && !cold.reader && !cold.submit && !cold.media);
        if single.is_none() {
            js.push_str(&cold.replay(plan));
        }
        let compact_form = form(plan);
        let control_hooks = (!self.controls.is_empty()).then(|| {
            let mut hooks =
                crate::control::Hooks::for_plan(plan, plan, false, census.fragment.is_some());
            // A standalone form dispatches submit and button presses outside the input writer.
            if compact_form {
                hooks.general_events = false;
            }
            hooks.presses = cold.ordered();
            hooks.picks = cold.picks.is_some();
            hooks.cold_ime = cold.reader;
            if hooks.input_text() && self.controls.len() == 1 {
                hooks.text_node = self.controls.keys().next().copied();
            }
            hooks
        });
        if let Some(hooks) = &control_hooks {
            js.push_str("const hidden=false;");
            js.push_str(&hooks.activation()?);
            js.push_str(&hooks.bootstrap(false, false)?);
        }
        if images {
            js.push_str(&crate::projection::props::image_runtime(plan));
        }
        for (id, init) in self.slots.iter().filter(|(id, _)| reached.contains(id)) {
            census.record(format!("slot {id}"), "script");
            js.push_str(&format!("let s{id}={};", init.js()));
        }
        for id in nodes {
            js.push_str(&format!(
                "const n{id}=r.querySelector('[data-{}=\"{id}\"]');",
                crate::projection::props::ACTIVE_SITE_WORD
            ));
            if self.empty_text.contains(id) {
                js.push_str(&format!("n{id}.append(document.createTextNode(''));"));
            }
        }
        if !image_sources.is_empty() {
            js.push_str(&image_sources);
            js.push_str(&crate::projection::props::image_writer(true));
        }
        // The control writer delivers a managed text input's own input and change.
        let written_control = |node: &u32, event: EventKind| {
            self.controls.contains_key(node)
                && matches!(event, EventKind::Input | EventKind::Change)
        };
        if compact_form {
            js.push_str(&events::direct_form_runtime());
        } else if self.handlers.iter().any(|((node, _), handler)| {
            !written_control(node, handler.event) && events::extended(handler.event)
        }) {
            js.push_str(&events::runtime_for_plan(
                plan,
                plan.multiple_handlers(),
                false,
                cold.sent() + crate::preview::attached(plan),
                crate::press_keys::selected(plan),
                !plan.disabled_fieldsets().is_empty(),
                plan.popover_toggles(),
                cold.inert,
                crate::projection::props::idref::field::mount(plan),
            ));
        }
        const TEXT_WRITER: &str = "function text(n,v){if(n.data!==v)n.data=v}";
        let mut attribute_writer = "";
        let mut text_writer = "";
        for ((node, id), handler) in &self.handlers {
            let input = handler.event == EventKind::Input;
            let writes = &handler.writes;
            let control_node = written_control(node, handler.event);
            let extended = !control_node && events::extended(handler.event);
            let key = format!("handler {id}");
            if census.drops(&key) {
                continue;
            }
            if control_node {
                let slot = choose(handler.event == EventKind::Change, "_change", "_input");
                js.push_str(&format!("n{node}.{slot}=e=>{{e.stopPropagation();"));
            } else if extended {
                let row = events::admit(handler.event).expect("admitted event");
                let callback = if row.carried == events::Carried::Key {
                    "raw=>{const e={target:{value:raw.key},stopPropagation:()=>raw.stopPropagation()};"
                } else {
                    "e=>{"
                };
                js.push_str(&format!(
                    "attachEvent(n{node},{{{},press:{callback}{}",
                    events::event_field(handler.event).trim_start_matches(','),
                    events::stop(handler.event)
                ));
            } else {
                let label = crate::press_keys::label(plan, &plan.node(exact_plan::NodesId(*node)));
                js.push_str(&format!("n{node}.onclick=e=>{{e.stopPropagation();{label}"));
            }
            let derives = || handler.derives.iter().map(|id| &guards[*id]);
            let proposed = writes.iter().map(|(id, _)| *id).collect();
            let temps: Vec<_> = writes
                .iter()
                .enumerate()
                .map(|(i, (id, _))| {
                    if writes[i + 1..].iter().any(|(next, _)| next == id) {
                        format!("v{id}_{i}")
                    } else {
                        format!("v{id}")
                    }
                })
                .collect();
            let finite_writes = writes.iter().zip(&temps).filter(|((id, value), _)| {
                matches!(self.slots[id], Expr::Number(_)) && value.arithmetic()
            });
            let guarded = finite_writes.clone().next().is_some() || !handler.derives.is_empty();
            let named_checks = finite_writes
                .clone()
                .any(|((_, value), _)| !value.finite_by_construction())
                || derives().any(|guard| {
                    !guard.staging.is_empty() || !guard.value.finite_by_construction()
                });
            let mut earlier = BTreeSet::new();
            let needs_snapshot = writes.iter().any(|(id, value)| {
                let mut reads = BTreeSet::new();
                value.slots(&mut reads);
                let depends = !reads.is_disjoint(&earlier);
                if !matches!(value, Expr::Slot(slot) if slot == id) {
                    earlier.insert(*id);
                }
                depends
            });
            let trapping = named_checks
                || handler.temporaries
                || handler
                    .argument
                    .as_ref()
                    .is_some_and(|arg| arg.name.is_some() || !arg.staging.is_empty());
            let updates: BTreeMap<_, _> = writes
                .iter()
                .flat_map(|(id, _)| readers[id].iter().copied())
                // A source can fail URL validation. Publish bound alternatives first.
                .map(|(key, value)| ((key.1 != PropId::AccessibilityLabel, key), value))
                .collect();
            let head_checks: Vec<_> = updates
                .iter()
                .filter(|((_, (_, prop)), _)| crate::head::field(*prop).is_some())
                .filter_map(|(_, value)| value.extent_check(Some(plan)))
                .collect();
            let staged = needs_snapshot || trapping || guarded || !head_checks.is_empty();
            for value in writes
                .iter()
                .map(|(_, value)| value)
                .chain(derives().map(|guard| &guard.value))
            {
                value.helpers(&mut helpers);
            }
            let refusal = || {
                let verdict = if census.development {
                    " r.exact.verdict='CommitRefused'"
                } else if control_node && !crate::control::admission::outside(plan) {
                    crate::control::admission::writer();
                    " 'CommitRefused'"
                } else {
                    ""
                };
                // A refused edit is settled by the control writer when its delivery ends.
                format!("return{verdict};")
            };
            for check in &handler.checks {
                check.helpers(&mut helpers);
                js.push_str(&format!("if(!{}){}", check.js(), refusal()));
            }
            js.push_if(trapping, "try{");
            let finite = |helpers: &mut crate::expr::Helpers, value: &str, name: &str| {
                *helpers = helpers.with(crate::expr::Helper::Finite);
                format!("finite({value},{});", crate::resource::quote(name))
            };
            if let Some(argument) = &handler.argument {
                for stage in &argument.staging {
                    stage.emit(&mut js, &mut helpers, &[], &[], &BTreeSet::new());
                }
                argument.value.helpers(&mut helpers);
                js.push_str(&format!("var p0={};", argument.value.js()));
                if let Some(name) = &argument.name {
                    js.push_str(&finite(&mut helpers, "p0", name));
                }
            }
            if trapping && !handler.staging.is_empty() {
                for stage in &handler.staging {
                    stage.emit(&mut js, &mut helpers, writes, &temps, &BTreeSet::new());
                }
            } else if staged {
                for ((_, value), temp) in writes.iter().zip(&temps) {
                    js.push_str(&format!("const {temp}={};", value.js()));
                }
            }
            if guarded && !trapping {
                let values = finite_writes
                    .map(|(_, temp)| temp.clone())
                    .chain(derives().map(|guard| guard.value.js_at(&proposed)))
                    .collect::<Vec<_>>();
                let check = if values.len() == 1 {
                    format!("isFinite({})", values[0])
                } else {
                    format!("[{}].every(isFinite)", values.join(","))
                };
                js.push_str(&format!("if(!{check}){}", refusal()));
            } else if trapping {
                for ((id, _), temp) in finite_writes {
                    js.push_str(&finite(
                        &mut helpers,
                        temp,
                        plan.str(plan.slots[*id as usize].name),
                    ));
                }
                for guard in derives() {
                    let id = guard.id;
                    if !guard.staging.is_empty() {
                        js.push_str(&format!("function d{id}(){{"));
                        for stage in &guard.staging {
                            stage.emit(&mut js, &mut helpers, &[], &[], &proposed);
                        }
                    }
                    if guard.numeric {
                        js.push_str(&finite(
                            &mut helpers,
                            &guard.value.js_at(&proposed),
                            plan.str(plan.derives[id].name),
                        ));
                    }
                    if !guard.staging.is_empty() {
                        js.push_str(&format!("}}d{id}();"));
                    }
                }
            }
            for check in head_checks {
                check.helpers(&mut helpers);
                js.push_str(&format!("if(!{}){}", check.js_at(&proposed), refusal()));
            }
            js.push_if(
                trapping && census.development,
                "r.exact.verdict='Accepted';",
            );
            for (id, value) in writes {
                js.push_str(&format!(
                    "s{id}={};",
                    if staged { format!("v{id}") } else { value.js() }
                ));
            }
            if trapping {
                js.push_str(&format!(
                    "}}catch(error){{if(error.message!=='StringTooLong'&&!error.message.startsWith('NonFiniteValue '))throw error;{}}}",
                    refusal()
                ));
            }
            let settling_text = control_node
                && control_hooks
                    .as_ref()
                    .is_some_and(|hooks| hooks.input_text() || hooks.ordinary_inputs_only());
            let delivery_node = node;
            for ((_, (node, prop)), value) in updates {
                value.helpers(&mut helpers);
                let value = value.js();
                let attribute = crate::projection::props::written(plan, *node as usize, *prop);
                if let Some(write) = crate::head::write_text(*prop, &value) {
                    js.push_str(&write);
                } else if *prop == PropId::Value && settling_text && node == delivery_node {
                    // The input door repairs its own element when this callback returns.
                    js.push_str(&format!("n{node}.model=String({value});"));
                } else if *prop == PropId::Value && self.controls.contains_key(node) {
                    js.push_str(&format!(
                            "{{const v=String({value});if(n{node}.model!==v)controlPublish(n{node},v,false);}}"
                        ));
                } else if let Some((name, Printer::Presence)) = attribute {
                    js.push_str(&format!("n{node}.toggleAttribute('{name}',{value});"));
                } else if *prop == PropId::ImageSource {
                    if plan.facts.asset_urls.is_empty() {
                        js.push_str(&format!(
                            "if(n{node}.getAttribute('src')!=={value})n{node}.setAttribute('src',$image({value}));"
                        ));
                    } else {
                        js.push_str(&format!("image(n{node},{value});"));
                    }
                } else if let Some((name, _)) = attribute {
                    let value = if *prop == PropId::AccessibilityExpanded {
                        format!("String({value})")
                    } else {
                        value
                    };
                    attribute_writer =
                        "function attr(n,k,v){if(n.getAttribute(k)!==v)n.setAttribute(k,v)}";
                    let label = *prop == PropId::AccessibilityLabel;
                    let symbol = label && self.symbol_labels.contains(node);
                    let file = label
                        && !symbol
                        && plan.node(NodesId(*node)).node_type == NodeType::Image as u8;
                    let name = if file { "alt" } else { name };
                    if symbol
                        && crate::projection::props::artwork::hide_when_empty(plan, *node as usize)
                    {
                        js.push_str(&format!("{{const v={value};attr(n{node},'{name}',v);attr(n{node},'aria-hidden',String(v===''))}}"));
                    } else {
                        js.push_str(&format!("attr(n{node},'{name}',{value});"));
                    }
                } else if compact_form || input && value.len() >= TEXT_WRITER.len() {
                    // One omitted copy of the expression pays for the writer.
                    text_writer = TEXT_WRITER;
                    js.push_str(&format!("text(n{node}.firstChild,{value});"));
                } else {
                    if input {
                        js.push_str(&format!("if(n{node}.firstChild.data!=={value})"));
                    }
                    js.push_str(&format!("n{node}.firstChild.data={value};"));
                }
                record_binding(plan, *node, *prop, census);
            }
            js.push_str(if extended { "}});" } else { "};" });
            if cold.press && single.is_none() && handler.event == EventKind::Press {
                js.push_str(&format!("acts.set(n{node},n{node}.onclick);"));
            }
            if cold.submit && handler.event == EventKind::Submit {
                js.push_str(&format!("acts.set(n{node},n{node}._submitRun);"));
            }
            if control_node && handler.event == EventKind::Change {
                js.push_str(&format!(
                    "n{node}.onchange=e=>controlRun(n{node},e,n{node}._change);"
                ));
            }
            census.record(key, "script");
        }
        js.push_str(attribute_writer);
        js.push_str(text_writer);
        if let Some(hooks) = &control_hooks {
            let early = hooks.activates_early();
            for (node, initial) in &self.controls {
                js.push_str(&format!("n{node}._control=2;"));
                if self.handlers.iter().any(|((site, _), handler)| {
                    site == node && written_control(site, handler.event)
                }) {
                    js.push_str(&format!("controlEditor(n{node});"));
                }
                let init = if let Some(value) = self.bindings.get(&(*node, PropId::Value)) {
                    record_binding(plan, *node, PropId::Value, census);
                    value.helpers(&mut helpers);
                    Some(format!("String({})", value.js()))
                } else {
                    initial.as_deref().map(crate::resource::quote)
                };
                if early {
                    let value = init.as_deref().unwrap_or("undefined");
                    if hooks.ordinary {
                        js.push_str(&format!("controlEarly.push([n{node},{value},false]);"));
                    } else {
                        crate::control::admission::writer();
                        if hooks.text_node.is_some() {
                            js.push_str(&format!("n{node}.model={value};"));
                        } else if hooks.input_text() {
                            js.push_str(&format!("controlAdopt(n{node},{value});"));
                        } else {
                            js.push_str(&format!("controlAdopt(n{node},{value},false);"));
                        }
                    }
                } else if let Some(value) = init {
                    js.push_str(&format!("controlPublish(n{node},{value},false);"));
                }
            }
            if let Some(node) = hooks.text_node {
                js.push_str(&format!("textSync(n{node},true);"));
            } else if early && !hooks.presses {
                js.push_str("controlActivate();");
            }
        }
        js.push_if(
            census.development && crate::resource::guarded(plan, None),
            "r.exact={verdict:'Accepted',deliveries:[],work:[],cancelled:[]};",
        );
        if let Some(node) = single {
            js.push_str(cold.retire_recorder());
            js.push_str(&crate::control::drain_button(
                &format!("n{node}"),
                &format!("n{node}.onclick"),
            ));
        } else if cold.actions() {
            js.push_str("drain();");
        } else if cold.picks.is_some() {
            js.push_str("deliverPicks();");
        }
        js.push_str("})();</script>");
        Ok(crate::expr::SCRIPT_START.to_string()
            + &helpers.definitions(plan, census.development, false)?
            + &js)
    }
}

pub(crate) fn walk(plan: &Plan, pending: Vec<Code>) -> Vec<Instruction> {
    let mut result = vec![];
    visit(plan, pending, |ops, _| result.extend_from_slice(ops));
    result
}

#[derive(Default)]
pub(crate) struct Bodies {
    walk: u64,
    decoded: std::collections::HashMap<Code, (u64, Arc<Body>)>,
}

struct Body {
    ops: Box<[Instruction]>,
    inputs: Box<[Code]>,
}

#[derive(Default)]
pub(crate) struct Decoded(Mutex<std::collections::HashMap<Code, Arc<Body>>>);

impl Decoded {
    fn body(&self, plan: &Plan, code: Code) -> Arc<Body> {
        let mut shared = self.0.lock().unwrap();
        let body = shared.entry(code).or_insert_with(|| {
            let ops: Box<[_]> = exact_plan::bytecode::instructions(plan.code(code))
                .map(Result::unwrap)
                .collect();
            let mut inputs = vec![];
            for i in &ops {
                if i.op == Opcode::LoadDerive {
                    inputs.push(plan.derives[i.args[0] as usize].body);
                }
                inputs.extend(plan.direct_call(i).map(|id| plan.action(id).body));
                if uses_resource(i.op) {
                    inputs.extend(resource_inputs(plan, &plan.resources[i.args[0] as usize]));
                }
            }
            crate::route_results::codes(plan, code, &mut inputs);
            Arc::new(Body {
                ops,
                inputs: inputs.into_boxed_slice(),
            })
        });
        body.clone()
    }
}

pub(crate) fn visit(
    plan: &Plan,
    pending: Vec<Code>,
    mut emit: impl FnMut(&[Instruction], &mut Vec<Code>),
) {
    visit_bodies(plan, pending, |_, ops, inputs, pending| {
        pending.extend_from_slice(inputs);
        emit(ops, pending);
    })
}

// Only the first visit in this projection locks the shared table. Nested
// walks take their own marks and can visit the same body again.
pub(crate) fn visit_bodies(
    plan: &Plan,
    mut pending: Vec<Code>,
    mut emit: impl FnMut(Code, &[Instruction], &[Code], &mut Vec<Code>),
) {
    let mut bodies = plan.facts.bodies.take();
    bodies.walk += 1;
    while let Some(code) = pending.pop() {
        let (seen, body) = bodies
            .decoded
            .entry(code)
            .or_insert_with(|| (0, plan.facts.view.analysis.decoded.body(plan, code)));
        if *seen == bodies.walk {
            continue;
        }
        *seen = bodies.walk;
        emit(code, &body.ops, &body.inputs, &mut pending);
    }
    plan.facts.bodies.set(bodies);
}

/// Whether the evaluation of `root` can run `code`.
pub(crate) fn walks_through(plan: &Plan, root: Code, code: Code) -> bool {
    let mut found = false;
    visit_bodies(plan, vec![root], |_, _, inputs, pending| {
        found |= inputs.contains(&code);
        pending.extend_from_slice(inputs);
    });
    found
}

pub(crate) fn access(plan: &Plan, code: Code, wanted: Opcode) -> BTreeSet<u32> {
    let mut key = (code.offset, code.len);
    let cache = &plan.facts.slot_reads;
    if wanted == Opcode::LoadSlot {
        if let Some(slots) = cache.borrow().get(&key) {
            return slots.clone();
        }
    }
    let mut ids = BTreeSet::new();
    let mut indirect = false;
    visit(plan, vec![code], |ops, work| {
        for i in ops.iter().filter(|i| i.op == wanted) {
            ids.insert(i.args[0] as u32);
        }
        // A reader of a single input with no slot reads of its own can
        // share its answer with every other reader of that input.
        if !indirect && wanted == Opcode::LoadSlot && ids.is_empty() && work.len() == 1 {
            key = (work[0].offset, work[0].len);
            if let Some(slots) = cache.borrow().get(&key) {
                ids = slots.clone();
                work.clear();
            }
        }
        indirect |= !work.is_empty();
    });
    if wanted == Opcode::LoadSlot && indirect {
        cache.borrow_mut().insert(key, ids.clone());
    }
    ids
}

fn list_source(plan: &Plan, id: RegionsId) -> Option<(Code, Option<ArmsId>)> {
    let row = plan.region(id);
    (row.kind == RegionKind::Each).then_some(())?;
    let (mut code, mut arm) = (row.subject, row.arm);
    for _ in 0..=plan.derives.len() {
        match crate::plan::direct(plan, code) {
            Some(op) if op.op == Opcode::LoadDerive => {
                let d = &plan.derives[op.args[0] as usize];
                (code, arm) = (d.body, d.owner);
            }
            _ => return Some((code, arm)),
        }
    }
    None
}

// Covering follows the source of the visits. A loop can give the stack a
// name or stringify its row key without changing which visit it draws.
fn visit_stack(plan: &Plan, id: RegionsId) -> bool {
    use crate::route_scroll::{router_projection, tab_source};
    let Some((subject, arm)) = list_source(plan, id) else {
        return false;
    };
    router_projection(plan, subject, Opcode::Call, Stdlib::Stack as u64)
        || tab_source(plan, subject, arm)
            .and_then(|(tabs, _)| list_source(plan, tabs))
            .is_some_and(|(code, _)| router_projection(plan, code, Opcode::Field, 1))
}

/// The loop whose rows are the visits of the stack, when the view has exactly one.
pub(crate) fn visit_loop(plan: &Plan) -> Option<RegionsId> {
    let ids = (0..plan.regions.len()).map(|id| RegionsId(id as u32));
    let mut loops = ids.filter(|&id| visit_stack(plan, id));
    loops.next().filter(|_| loops.next().is_none())
}

// A prop can name a visit from outside a route-name guard. Resolve each
// item in the arm that declares its expression, including in a derive.
pub(crate) fn visit_row(plan: &Plan, node: &exact_plan::NodesRow) -> Option<RegionsId> {
    let key = crate::plan::first_prop(plan, node, PropId::NavigationKey)?;
    let mut pending = vec![(key.expr, node.arm)];
    let mut seen = BTreeSet::new();
    while let Some((code, arm)) = pending.pop() {
        for op in exact_plan::bytecode::instructions(plan.code(code)).flatten() {
            let id = op.args[0] as usize;
            match op.op {
                Opcode::LoadDerive if seen.insert(id) => {
                    let derive = &plan.derives[id];
                    pending.push((derive.body, derive.owner));
                }
                Opcode::LoadItem => {
                    let (_, row) = plan.lexical_arm(arm, id)?;
                    if visit_stack(plan, row) {
                        return Some(row);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

// A loop over `[top(nav)]` draws one visit, which no other visit can cover. Its row key still
// has the visit's number, and Back can give the visit another one, so its state needs the frame.
pub(crate) fn single_visit(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    let row = plan.repeat_regions(node.arm).next();
    let Some((subject, _)) = row.and_then(|row| list_source(plan, row)) else {
        return false;
    };
    let arms = plan.lexical_arms(node.arm);
    let item = |op: &Instruction| {
        op.op == Opcode::LoadItem && arms.get(op.args[0] as usize).map(|arm| arm.1) == row
    };
    let top = |op: &Instruction| op.op == Opcode::Call && op.args[0] == Stdlib::Top as u64;
    crate::plan::first_prop(plan, node, PropId::NavigationKey)
        .is_some_and(|key| plan.any_instruction(vec![key.expr], item))
        && plan.any_instruction(vec![subject], top)
}

pub(crate) fn handler_codes<'a>(
    plan: &'a Plan,
    handler: &exact_plan::HandlersRow,
) -> impl Iterator<Item = Code> + 'a {
    std::iter::once(plan.action(handler.action).body)
        .chain(handler.args.iter().map(move |id| plan.arg(id).expr))
}
pub(crate) fn component_args<'a>(plan: &'a Plan) -> impl Iterator<Item = Code> + 'a {
    plan.component_uses
        .iter()
        .flat_map(|u| u.args.iter().map(|a| plan.arg(a).expr))
}

/// Inputs driven by requests, mutation replies and timers outside the view.
pub(crate) fn extend_async_inputs(plan: &Plan, codes: &mut Vec<Code>) {
    codes.extend(plan.all_resource_inputs());
    codes.extend(plan.eventless_actions().map(|id| plan.action(id).body));
    codes.extend(plan.all_timer_codes());
}

pub(crate) fn resource_inputs<'a>(
    plan: &'a Plan,
    r: &'a exact_plan::ResourcesRow,
) -> impl Iterator<Item = Code> + 'a {
    let pages = plan
        .resource_pages
        .iter()
        .find(|row| plan.resource(row.resource).name == r.name);
    r.args
        .iter()
        .chain(r.gate.iter())
        .chain(r.each.iter())
        .map(|id| plan.arg(id).expr)
        .chain(
            pages
                .into_iter()
                .flat_map(|row| [row.query_key_expr, row.next_expr]),
        )
}

pub(crate) fn handler_roots(plan: &Plan, include: impl Fn(EventKind) -> bool) -> Vec<Code> {
    plan.view_handlers()
        .filter(|h| include(h.event))
        .map(|h| h.action)
        .chain(plan.component_use_actions.iter().map(|a| a.target))
        .map(|id| plan.action(id).body)
        .collect()
}

pub(crate) fn writable<'a>(plan: &'a Plan) -> &'a BTreeSet<u32> {
    plan.facts.writable.get_or_init(|| {
        let nodes = plan.view_nodes();
        written_by(plan, nodes.flat_map(|(_, node)| node.handlers.iter()))
    })
}

/// The slots that these handlers, or an action without a handler, can write.
pub(crate) fn written_by(plan: &Plan, handlers: impl Iterator<Item = HandlersId>) -> BTreeSet<u32> {
    let passed = plan.component_use_actions.iter().map(|a| a.target);
    written_through(plan, handlers, passed)
}

/// The slots that the page whose view is `plan` can write. An action that a component call passes
/// counts where that call shows.
pub(crate) fn written_on(plan: &Plan, handlers: impl Iterator<Item = HandlersId>) -> BTreeSet<u32> {
    let frames = plan.component_use_frames.iter().filter(|frame| {
        let call = plan.component_use(frame.use_id);
        crate::regions::included(plan, call.parent, call.arm)
    });
    let passed = frames
        .flat_map(|frame| frame.action_args.iter())
        .map(|id| plan.component_use_actions[id.0 as usize].target);
    written_through(plan, handlers, passed)
}

fn written_through(
    plan: &Plan,
    handlers: impl Iterator<Item = HandlersId>,
    passed: impl Iterator<Item = exact_plan::ActionsId>,
) -> BTreeSet<u32> {
    let actions = handlers
        .map(|id| plan.handler(id).action)
        .chain(passed)
        .chain(plan.facts.replies.actions())
        .chain(plan.timers.iter().map(|t| t.action))
        .chain(plan.eventless_actions());
    let bodies = actions.map(|id| plan.action(id).body).collect();
    stores(plan, bodies, false)
}

pub(crate) fn stores(plan: &Plan, bodies: Vec<Code>, mutations: bool) -> BTreeSet<u32> {
    let mut slots = BTreeSet::new();
    visit(plan, bodies, |ops, pending| {
        for i in ops {
            if i.op == Opcode::StoreSlot {
                slots.insert(i.args[0] as u32);
            } else if mutations && i.op == Opcode::Send {
                let row = &plan.mutations[i.args[0] as usize];
                slots.insert(row.slot.0);
                pending.extend(
                    plan.mutation_arms(i.args[0] as usize)
                        .map(|id| plan.action(id).body),
                );
            }
        }
    });
    slots
}

pub(crate) fn depends(plan: &Plan, code: Code) -> bool {
    reads_any(plan, code, writable(plan))
}

pub(crate) fn reads_any(plan: &Plan, code: Code, slots: &BTreeSet<u32>) -> bool {
    !access(plan, code, Opcode::LoadSlot).is_disjoint(slots)
}

pub(crate) fn depends_on_route(plan: &Plan, code: Code) -> bool {
    let writes = plan
        .facts
        .validation_writes
        .get_or_init(|| stores(plan, crate::regions::codes(plan), false));
    !access(plan, code, Opcode::LoadSlot).is_disjoint(writes)
}

pub(crate) fn changing_regions(plan: &Plan) -> bool {
    // A selection of timers can write fewer slots.
    if !plan.timers.is_whole() {
        return changes_regions(plan);
    }
    let known = &plan.facts.view.changing_regions;
    *known.get_or_init(|| changes_regions(plan))
}

fn changes_regions(plan: &Plan) -> bool {
    // The resource runtime already observes its gates and arguments. Only local
    // reads in the region itself or a derive require the transaction runtime.
    let roots = plan
        .regions
        .iter()
        .filter(|r| plan.baked_path(r.arm))
        .flat_map(|r| [r.subject, r.key].map(|code| (code, r.arm)))
        .filter(|&(code, arm)| !crate::bindings::settled(plan, code, arm))
        .map(|(code, _)| code)
        .collect();
    let mut changes = false;
    visit_bodies(plan, roots, |_, ops, _, pending| {
        changes = ops.iter().any(|op| {
            let id = op.args[0] as u32;
            if op.op == Opcode::LoadDerive {
                pending.push(plan.derives[id as usize].body);
            }
            op.op == Opcode::LoadSlot && changing_slot(plan, id)
        });
        if changes {
            pending.clear();
        }
    });
    changes
}
pub(crate) fn reads_state(plan: &Plan, code: Code) -> bool {
    access(plan, code, Opcode::LoadSlot)
        .into_iter()
        .any(|id| plan.router != Some(exact_plan::SlotsId(id)))
}

pub(crate) fn takes_focus(plan: &Plan) -> bool {
    any_focusable(plan, |_| true)
}

pub(crate) fn focusable(plan: &Plan, site: usize, node: &exact_plan::NodesRow) -> bool {
    use NodeType::*;
    matches!(
        NodeType::from_wire(node.node_type),
        Some(Pressable | TextInput | Control | Video | WebView | NativeView | Canvas)
    ) || crate::plan::bindings(plan, node).any(|b| {
        b.kind == BindingKind::Prop
            && match PropId::from_wire(b.id) {
                Some(PropId::Href | PropId::TabIndex | PropId::ReorderFor) => true,
                Some(PropId::Markup) => crate::markup::may_have_links(plan, site),
                _ => false,
            }
    }) || crate::projection::props::dialog(plan, node)
        || crate::press_keys::can_stop(plan, site)
}

/// Whether an element that can hold focus also passes `test`.
fn any_focusable(plan: &Plan, test: impl Fn(&exact_plan::NodesRow) -> bool) -> bool {
    plan.nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| crate::regions::emitted_node(plan, n))
        .any(|(site, node)| focusable(plan, site, &node) && test(&node))
}

/// Whether an update can move an element that can hold focus. Placement compares siblings from
/// the first, so an element keeps its place while it and its ancestors come before every row.
/// A fragment has its style sheet before the root, so the first update moves the root.
fn can_move_focus(plan: &Plan, embedded: bool) -> bool {
    let moves = |node: &exact_plan::NodesRow| {
        node.arm.is_some() || plan.rows_before(node.parent, node.order)
    };
    // Navigation can give a pane, heading or fragment target a tab index.
    plan.router.is_some()
        || any_focusable(plan, |node| {
            embedded
                || moves(node)
                || exact_core_plan::ancestor_nodes(plan, node.parent, node.arm)
                    .into_iter()
                    .any(|id| moves(&plan.node(id)))
        })
        || crate::route_scroll::scrolls(plan)
}

/// Gives the patcher of a page whose lists change the walk that leaves a focused row in place.
pub(crate) fn keep_focused_row(
    plan: &Plan,
    embedded: bool,
    patch: &mut String,
) -> Result<(), String> {
    use crate::control_emission::{FOCUSED_CURSOR, FOCUSED_PLACEMENT, ROW_PLACEMENT};
    if focus_placement(plan, embedded) {
        patch.patch("let cursor=parent.firstElementChild;", FOCUSED_CURSOR)?;
        patch.after("let node=old.get(row.key);", "const fresh=!node;")?;
        patch.patch(ROW_PLACEMENT, FOCUSED_PLACEMENT)?;
    }
    Ok(())
}

/// A new key can replace a row even when the list itself is constant.
pub(crate) fn focus_placement(plan: &Plan, embedded: bool) -> bool {
    !plan.regions.is_empty()
        && can_move_focus(plan, embedded)
        && inputs_change(plan, placement(plan).collect())
}

/// Whether a turn or a reply can change what the inputs read.
pub(crate) fn inputs_change(plan: &Plan, inputs: Vec<Code>) -> bool {
    let mut changes = false;
    view_inputs(plan, inputs, false, |op, id| match op {
        Opcode::LoadSlot => changes |= !crate::bindings::fixed_slot(plan, id),
        op => changes |= reads_request_state(op),
    });
    changes
}

pub(crate) fn placement<'a>(plan: &'a Plan) -> impl Iterator<Item = Code> + 'a {
    plan.regions
        .iter()
        .filter(|r| crate::regions::included(plan, r.parent, r.arm))
        .flat_map(|r| [r.subject, r.key])
}

/// A shared component's prop reads the corresponding argument at each call.
fn prop_arguments<'a>(plan: &'a Plan) -> &'a BTreeMap<u32, Vec<Code>> {
    plan.facts.route_arms.arguments.get_or_init(|| {
        #[cfg(test)]
        crate::census::record_visit(&plan.facts.publication_work.argument_tables);
        let mut args = BTreeMap::<_, Vec<_>>::new();
        for site in &plan.component_uses {
            if crate::regions::included(plan, site.parent, site.arm) {
                let props = plan.component_def(site.def).props;
                for (prop, arg) in props.iter().zip(site.args.iter()) {
                    args.entry(prop.0).or_default().push(plan.arg(arg).expr);
                }
            }
        }
        args
    })
}

pub(crate) fn view_inputs(
    plan: &Plan,
    inputs: Vec<Code>,
    initializers: bool,
    mut read: impl FnMut(Opcode, u32),
) {
    if inputs.is_empty() {
        return;
    }
    let args = prop_arguments(plan);
    let mut entered = BTreeSet::new();
    visit(plan, inputs, |ops, pending| {
        for op in ops {
            let id = op.args[0] as u32;
            match op.op {
                Opcode::LoadDerive => {
                    if let Some(args) = args.get(&id).filter(|_| entered.insert(id)) {
                        pending.extend(args);
                    }
                }
                Opcode::LoadSlot if initializers => {
                    read(op.op, id);
                    pending.push(plan.slots[id as usize].init);
                }
                op => read(op, id),
            }
        }
    });
}

// A static document settles its own route. Live navigation has a separate runtime.
fn changing_slot(plan: &Plan, id: u32) -> bool {
    plan.router != Some(exact_plan::SlotsId(id)) && !crate::bindings::fixed_slot(plan, id)
}

pub(crate) fn reads_changing_state(plan: &Plan, code: Code) -> bool {
    access(plan, code, Opcode::LoadSlot)
        .into_iter()
        .any(|id| changing_slot(plan, id))
}

#[cfg(test)]
#[path = "../tests/support/standalone-generated.rs"]
mod generated;

#[test]
fn a_reader_shares_the_slots_of_its_only_input() {
    let raw = contract::compile(
        r#"component App:
  state price = 2
  state tax = 1
  derive cost = price + 1
  derive doubled = cost * 2
  derive total = doubled + tax
  derive rate = tax * 3
  derive both = cost + rate
  view:
    text `${total} ${both}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&raw);
    let [cost, doubled, total, both] = [0, 1, 2, 4].map(|i| plan.derives[i].body);
    let reads = |code| access(&plan, code, Opcode::LoadSlot);
    assert_eq!(reads(doubled), BTreeSet::from([0]));
    let key = (cost.offset, cost.len);
    assert!(plan.facts.slot_reads.borrow().contains_key(&key));
    assert_eq!(reads(doubled), BTreeSet::from([0]));
    // A slot of its own or a second input must not count for the first input.
    assert_eq!(reads(total), BTreeSet::from([0, 1]));
    assert_eq!(reads(both), BTreeSet::from([0, 1]));
    assert_eq!(reads(doubled), BTreeSet::from([0]));
    assert_eq!(reads(cost), BTreeSet::from([0]));
}

#[test]
fn a_runtime_property_skips_the_body_of_its_derive() {
    let raw = contract::compile(
        r#"component App:
  state query = "ready"
  derive label = `${query}a`
  view:
    text label id=`value-${label}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&raw);
    let site = (0..plan.nodes.len())
        .find(|&i| crate::projection::props::binding(&plan, i, PropId::Id).is_some())
        .unwrap();
    assert_eq!(
        crate::projection::props::constant(&plan, site, PropId::Id, false),
        None
    );
    assert!(!plan
        .facts
        .bodies
        .take()
        .decoded
        .contains_key(&plan.derives[0].body));
}
