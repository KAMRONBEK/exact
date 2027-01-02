//! Compiled-once component lowering (LLP 1191 S4a, LLP 1243.002 D4).
//!
//! Admission and selective site retention live in [`crate::components_admit`]; this module
//! declares `component_defs`, lowers their bodies under component-local name tables, and
//! emits `component_uses` and `component_slots` rows.

use crate::components_slots;
use crate::scroll_bounds::Parents;
use crate::{err, fieldset, LowerError, Lowerer, Ref, Ty};
use contract_syntax::{Attr, Component, Expr, Node, Span};
use exact_plan::{
    ActionsId, ActionsRange, ArgsRange, ArmsId, ComponentDefsId, ComponentSlotsRow,
    ComponentUsesRow, DerivesId, DerivesRange, NodesId, RegionKind, ResourcesId, SlotsId,
    SlotsRange, TypesId, Value,
};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
pub(crate) use crate::components_admit::{prepare, AdmissionWork};
pub(crate) use crate::components_admit::{prepare_with_expanded_tier, Prepared};

pub(super) const DIRECTION: &str = "$shortcutDirection";

pub(super) fn directed_children<'a, 's>(
    node: &'a Node,
    style: &dyn Fn(&str) -> Option<&'s [Attr]>,
) -> Option<&'a [Node]> {
    let (Node::Element {
        attrs, children, ..
    }
    | Node::WithStyle {
        attrs,
        body: children,
        ..
    }) = node
    else {
        return None;
    };
    let direction = |a: &Attr| a.name == "direction";
    (attrs.iter().any(direction)
        || attrs.iter().any(|a| a.name == "class")
            && crate::class::rows(attrs, style, &[])
                .ok()
                .flatten()
                .is_some_and(|(_, rows)| rows.iter().any(direction)))
    .then_some(children)
}

/// A shared body needs the caller's direction only on paths from a
/// direction declaration to a directional shortcut or its label.
fn directional_calls<'a, 's>(
    components: &'a [Component],
    style: &dyn Fn(&str) -> Option<&'s [Attr]>,
) -> BTreeSet<&'a str> {
    let mut under = BTreeSet::new();
    let mut readers = BTreeSet::new();
    let mut edges = Vec::new();
    for c in components {
        let name = c.name.as_str();
        for node in Node::walk(&c.view) {
            if let Node::Use { name: child, .. } = node {
                edges.push((name, child.as_str()));
            }
            if let Some(children) = directed_children(node, style) {
                under.extend(Node::walk(children).filter_map(|n| match n {
                    Node::Use { name, .. } => Some(name.as_str()),
                    _ => None,
                }));
            }
            if let Node::Element { attrs, .. } = node {
                if attrs.iter().any(|a| {
                    a.name == "aria-keyshortcuts" && a.value.walk().any(directional_literal)
                }) {
                    readers.insert(name);
                }
            }
            if node.exprs().flat_map(Expr::walk).any(|e| matches!(e, Expr::Call(f, args, _) if f == "formatShortcut" && args.iter().any(directional_literal))) {
                readers.insert(name);
            }
        }
    }
    loop {
        let before = (under.len(), readers.len());
        for &(caller, child) in &edges {
            if under.contains(caller) {
                under.insert(child);
            }
            if readers.contains(child) {
                readers.insert(caller);
            }
        }
        if before == (under.len(), readers.len()) {
            break;
        }
    }
    under.retain(|name| readers.contains(name));
    under
}

fn directional_literal(expr: &Expr) -> bool {
    matches!(expr, Expr::Str(text, _) if text.split_whitespace().any(|key| crate::menus::opposite(key).is_some()))
}

/// Context key distinguishing compiled-once lowering variants of one component
/// (`LLP 1243.002` D4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub(crate) struct ContextKey {
    pub(crate) popover_child: bool,
    pub(crate) a11y_merged: bool,
    /// The `with style` rows around the call ([`crate::components_styles`]), 0 for none.
    pub(crate) style: u32,
    /// The call is among the runs of a paragraph.
    pub(crate) in_text: bool,
    pub(crate) sectioned: bool,
}

/// A helper can put the same call under a popover and an ordinary parent.
/// Admission requires both occurrences to agree on accessibility merging.
pub(crate) type SiteContexts = BTreeMap<(String, Span, bool), ContextKey>;

impl ContextKey {
    pub(crate) fn def_name(self, base: &str) -> String {
        let mut name = base.to_owned();
        for (set, suffix) in [
            (self.popover_child, "$pop"),
            (self.a11y_merged, "$a11y"),
            (self.in_text, "$text"),
            (self.sectioned, "$sections"),
        ] {
            if set {
                name += suffix;
            }
        }
        if self.style != 0 {
            name += &format!("$style{}", self.style);
        }
        name
    }
}

#[derive(Debug, Clone)]
pub(crate) struct CompiledDef<'a> {
    pub(crate) id: ComponentDefsId,
    pub(crate) ci: usize,
    pub(crate) arm: ArmsId,
    pub(crate) instance: u32,
    pub(crate) context: ContextKey,
    group: Option<DerivesId>,
    direction: Option<DerivesId>,
    props: Vec<Option<DerivesId>>,
    /// Action placeholders in the same order as the value inputs.
    action_props: Vec<Option<ActionsId>>,
    /// Local state slots owned by `arm`.
    slots: Vec<SlotsId>,
    /// Local actions declared by this component (followed by `action_props` in `action_names`).
    local_actions: Vec<ActionsId>,
    /// Whether this def emitted a `component_def_frames` row or uses Slice-B features.
    framed: bool,
    derives: Vec<usize>,
    pub(crate) component: &'a Component,
}

/// The name tables an expression of one declaration compiles against.
pub(crate) struct Mappings<'a> {
    root: &'a Component,
    slots: Vec<SlotsId>,
    derives: Vec<DerivesId>,
    actions: Vec<ActionsId>,
    resources: Vec<ResourcesId>,
    slot_names: std::collections::HashMap<&'a str, Result<usize, usize>>,
    action_names: std::collections::HashMap<&'a str, usize>,
    action_prop_types: BTreeMap<usize, usize>,
    active: (usize, Vec<Option<DerivesId>>, Option<u32>),
}

impl<'a> Mappings<'a> {
    fn new(root: &'a Component) -> Self {
        let active = (0, Vec::new(), None);
        Self {
            root,
            slots: Vec::new(),
            derives: Vec::new(),
            actions: Vec::new(),
            resources: Vec::new(),
            slot_names: std::collections::HashMap::new(),
            action_names: std::collections::HashMap::new(),
            action_prop_types: BTreeMap::new(),
            active,
        }
    }
}

#[derive(Default)]
pub(crate) struct Compiled<'a> {
    pub(crate) defs: BTreeMap<(String, ContextKey), CompiledDef<'a>>,
    pub(crate) site_contexts: SiteContexts,
    pub(crate) styled: crate::components_styles::Styled<'a>,
    /// Known answers of [`Lowerer::fill_parents`].
    pub(crate) fill_parents: BTreeMap<(String, Parents), Parents>,
    pub(crate) active_component: usize,
    /// Prop derives whose compiled representation is the tab name.
    tab_names: BTreeSet<u32>,
    pub(crate) active_props: Vec<Option<DerivesId>>,
    pub(crate) active_action_prop_types: BTreeMap<usize, usize>,
    pub(crate) active_instance: Option<u32>,
    /// The declaration being lowered, `None` for the root: a queued choice compiles in it.
    pub(crate) active_def: Option<ComponentDefsId>,
    pub(crate) sectioned_fill: bool,
    /// Each lowered declaration's name tables, for choices compiled after it.
    mappings: BTreeMap<u32, Mappings<'a>>,
}

impl<'a> Compiled<'a> {
    pub(crate) fn tab_name_prop(
        &self,
        obj: &Expr,
        scope: &contract_types::Scope,
    ) -> Option<DerivesId> {
        if self.tab_names.is_empty() {
            return None;
        }
        let Expr::Ident(name, _) = obj else {
            return None;
        };
        let (Ref::Prop(i), _) = scope.lookup(name)? else {
            return None;
        };
        let id = self.active_props.get(i as usize).copied().flatten()?;
        self.tab_names.contains(&id.0).then_some(id)
    }

    /// The view of the shared component `name`.
    pub(crate) fn view(&self, name: &str) -> Option<&'a [Node]> {
        let def = self.defs.iter().find(|((shared, _), _)| shared == name);
        def.map(|(_, def)| def.component.view.as_slice())
    }
}

fn expr_reads<'a>(value: &'a Expr, names: &mut BTreeSet<&'a str>, bound: &mut Vec<&'a str>) {
    if let Expr::Ident(name, _) = value {
        if !bound.contains(&name.as_str()) {
            names.insert(name);
        }
    }
    for (child, binds) in value.scoped_operands() {
        let start = bound.len();
        bound.extend(binds.iter());
        expr_reads(child, names, bound);
        bound.truncate(start);
    }
}

/// Whether the view or a derive of `c` reads `name` from outside `c`.
pub(crate) fn reads_outer(c: &Component, name: &str) -> bool {
    if c.declares(name) {
        return false;
    }
    let mut names = BTreeSet::new();
    view_reads(&c.view, true, &mut names, &mut Vec::new());
    for derive in &c.derives {
        expr_reads(&derive.expr, &mut names, &mut Vec::new());
    }
    names.contains(name)
}

/// Whether `expr` reads a resource of `c`, which its caller lacks.
pub(crate) fn reads_own_resource(c: &Component, expr: &Expr) -> bool {
    if c.resources.is_empty() {
        return false;
    }
    let mut names = BTreeSet::new();
    expr_reads(expr, &mut names, &mut Vec::new());
    c.resources.iter().any(|r| names.contains(r.name.as_str()))
}

/// Whether `name` is the root's for a device fact that another component reads.
fn is_hoisted(name: &str) -> bool {
    name.find('@').is_some_and(|at| at > 0)
}

/// The page's router by the name that no component can declare, and by its own if `plain`.
pub(crate) fn router_names(name: &str, at: Ref, plain: bool) -> Vec<(String, Ref, Ty)> {
    let page = contract_syntax::inline::page_router(name);
    let names = [Some(page), plain.then(|| name.to_owned())];
    let router = |name| (name, at, Ty::Record("Router".into()));
    names.into_iter().flatten().map(router).collect()
}

/// The router's name in `types`, if the component `c` reads the page's router by it.
pub(crate) fn router_read<'t>(types: &'t contract_types::Types, c: &Component) -> Option<&'t str> {
    let routed = types.shapes.reads_router(&c.name);
    let router = types.shapes.route_slot.as_deref().filter(|_| routed)?;
    (!c.declares(router)).then_some(router)
}

/// Match the prop indices assigned by `component_scope`.
pub(crate) fn component_inputs(c: &Component) -> impl Iterator<Item = &contract_syntax::Param> {
    c.props.iter().chain(&c.injects)
}

fn view_reads<'a>(
    nodes: &'a [Node],
    web_target: bool,
    names: &mut BTreeSet<&'a str>,
    bound: &mut Vec<&'a str>,
) {
    for node in nodes {
        if let Node::Each { list, key, .. } = node {
            expr_reads(list, names, bound);
            let start = bound.len();
            if let Some((_, binds)) = node.scoped_child_lists().next() {
                bound.extend(binds.iter());
            }
            expr_reads(key, names, bound);
            bound.truncate(start);
        } else if let Node::Element {
            tag,
            positional,
            attrs,
            ..
        } = node
        {
            for value in positional.iter().chain(
                attrs
                    .iter()
                    .filter(|a| web_target || !crate::dataset::custom(tag, &a.name))
                    .flat_map(contract_syntax::inline::attribute_values),
            ) {
                expr_reads(value, names, bound);
            }
        } else {
            for value in node.exprs() {
                expr_reads(value, names, bound);
            }
        }
        for (children, binds) in node.scoped_child_lists() {
            let start = bound.len();
            bound.extend(binds.iter());
            view_reads(children, web_target, names, bound);
            bound.truncate(start);
        }
    }
}

pub(crate) fn component_reads(
    component: &Component,
    web_target: bool,
) -> (BTreeSet<&str>, Vec<usize>) {
    if component.props.is_empty() && component.injects.is_empty() && component.derives.is_empty() {
        return Default::default();
    }
    let (mut names, mut bound) = (BTreeSet::new(), Vec::new());
    view_reads(&component.view, web_target, &mut names, &mut bound);
    crate::components_frames::extra_framed_reads(component, web_target, &mut names);
    let order = derive_order(component, &mut names);
    (names, order)
}

// A shared call otherwise captures the stack even when the body only names its tab.
// Treat a forwarded record or an unexamined source of reads as a whole-record use.
fn only_tab_name(c: &Component, prop: &str) -> bool {
    if !c.resources.is_empty() || !c.mutations.is_empty() || !c.tasks.is_empty() {
        return false;
    }
    let reads_name = |expr: &Expr| {
        let mut nodes = expr.walk();
        while let Some(node) = nodes.next() {
            match node {
                Expr::Member(base, field, _)
                    if field == "name"
                        && matches!(&**base, Expr::Ident(name, _) if name == prop) =>
                {
                    nodes.next();
                }
                Expr::Ident(name, _) if name == prop => return false,
                _ => {}
            }
        }
        true
    };
    let mut blocks: Vec<_> = c.actions.iter().map(|a| a.body.as_slice()).collect();
    while let Some(block) = blocks.pop() {
        for stmt in block {
            if !stmt.exprs().all(reads_name) {
                return false;
            }
            blocks.extend(stmt.blocks());
        }
    }
    c.bindings().all(|b| reads_name(&b.expr))
        && Node::walk(&c.view).flat_map(Node::exprs).all(reads_name)
}

fn derive_order<'a>(c: &'a Component, reads: &mut BTreeSet<&'a str>) -> Vec<usize> {
    let names: BTreeMap<_, _> = c
        .derives
        .iter()
        .enumerate()
        .map(|(i, d)| (d.name.as_str(), i))
        .collect();
    let (mut vis, mut order) = (
        vec![false; c.derives.len()],
        Vec::with_capacity(c.derives.len()),
    );
    fn visit<'a>(
        i: usize,
        c: &'a Component,
        names: &BTreeMap<&str, usize>,
        reads: &mut BTreeSet<&'a str>,
        vis: &mut [bool],
        out: &mut Vec<usize>,
    ) {
        if std::mem::replace(&mut vis[i], true) {
            return;
        }
        let mut dependencies = BTreeSet::new();
        expr_reads(&c.derives[i].expr, &mut dependencies, &mut Vec::new());
        for &name in &dependencies {
            if let Some(&dependency) = names.get(name) {
                visit(dependency, c, names, reads, vis, out);
            }
        }
        reads.extend(dependencies);
        out.push(i);
    }
    for (i, derive) in c.derives.iter().enumerate() {
        if reads.contains(derive.name.as_str()) {
            visit(i, c, &names, reads, &mut vis, &mut order);
        }
    }
    order
}

impl<'a> Lowerer<'a> {
    /// Pass 1: declare `component_defs` rows, synthetic arms, and value-prop derives.
    pub(crate) fn declare_component_defs(
        &mut self,
        called_comps: &'a [Component],
        defs: &BTreeMap<(String, ContextKey), ()>,
        site_contexts: &SiteContexts,
        body_instances: &BTreeMap<String, Vec<contract_syntax::Instance>>,
        owners: &[contract_syntax::Owner],
        keyed: &BTreeSet<String>,
    ) -> Result<(), LowerError> {
        let unit = self.b.constant(&Value::Unit);
        self.components.site_contexts = site_contexts.clone();
        let comp_by_name: BTreeMap<&str, (usize, &'a Component)> = called_comps
            .iter()
            .enumerate()
            .skip(1)
            .map(|(ci, c)| (c.name.as_str(), (ci, c)))
            .collect();
        let directional = if matches!(self.cx.shortcut_platform, Some("ios" | "macos")) {
            directional_calls(called_comps, &|name| {
                self.styles.get(name).map(Vec::as_slice)
            })
        } else {
            BTreeSet::new()
        };
        let grouped =
            crate::components_frames::grouped_calls(self.root, &comp_by_name, self.cx.native_scene);
        let styled = self.styled_defs(&comp_by_name, defs, owners, keyed)?;
        let defs = styled.as_ref().unwrap_or(defs);
        let mut roots = BTreeMap::new();
        for (name, context) in defs.keys() {
            let Some(&(ci, c)) = comp_by_name.get(name.as_str()) else {
                continue;
            };
            let ct = &self.types.components[ci];
            let arm = self
                .b
                .region(RegionKind::When, None, None, 0, unit, unit, 2)
                .1[0];
            let instance = self.sites.as_mut().map_or(0, |sites| {
                let root = *roots.entry(name).or_insert_with(|| {
                    sites.shared_body(c, body_instances.get(name).map(Vec::as_slice))
                });
                sites.region(0, c.span, Some(root));
                root
            });
            let start = self.b.plan().derives.len() as u32;
            let (read, derives) = component_reads(c, self.cx.web_target);
            let mut props = Vec::with_capacity(ct.props.len());
            let def_name = context.def_name(&c.name);
            for (pi, p) in component_inputs(c).enumerate() {
                let pty = &ct.props[pi];
                let id = if !matches!(pty, contract_types::Ty::Action(_))
                    && read.contains(p.name.as_str())
                {
                    let name_only = self.file.routes.is_some()
                        && matches!(pty, Ty::Record(t) if t == "Tab")
                        && only_tab_name(c, &p.name);
                    let ty = self.ty_id(if name_only { &Ty::String } else { pty })?;
                    let prop = format!("{def_name}::{}", p.name);
                    let id = self.b.derive(&prop, ty, unit);
                    if name_only {
                        self.components.tab_names.insert(id.0);
                    }
                    self.b.set_derive_unsettled(id, Some(arm));
                    self.derive_site(prop, p.span, instance);
                    Some(id)
                } else {
                    None
                };
                props.push(id);
            }
            let group = if grouped.contains(name.as_str()) {
                let ty = self.ty_id(&Ty::Bool)?;
                let group = format!("{def_name}::{}", fieldset::GROUP);
                let id = self.b.derive(&group, ty, unit);
                self.b.set_derive_unsettled(id, Some(arm));
                self.derive_site(group, c.span, instance);
                Some(id)
            } else {
                None
            };
            let direction = if directional.contains(name.as_str()) {
                let ty = self.ty_id(&Ty::String)?;
                let key = format!("{def_name}::{DIRECTION}");
                let id = self.b.derive(&key, ty, unit);
                self.b.set_derive_unsettled(id, Some(arm));
                self.derive_site(key, c.span, instance);
                Some(id)
            } else {
                None
            };
            let range = DerivesRange {
                start,
                len: self.b.plan().derives.len() as u32 - start,
            };
            let id = self.b.component_def(&def_name, arm, range);

            // Slice-B framed declarations: local slots (owned by `arm`), local actions, and
            // action-prop placeholders. Emits a `component_def_frames` row only when needed
            // so Slice-A pure-display plans remain on `COMPONENTS_FORMAT_DIGEST`.
            let has_action_props = ct
                .props
                .iter()
                .any(|t| matches!(t, contract_types::Ty::Action(_)));
            let has_slot = crate::components_frames::has_children_slot(c);
            let has_nested = !crate::components_frames::direct_use_targets(c).is_empty();
            let framed = !c.states.is_empty()
                || !c.actions.is_empty()
                || has_action_props
                || has_slot
                || has_nested;

            let slots_start = self.b.plan().slots.len() as u32;
            let mut slots = Vec::with_capacity(c.states.len());
            for (si, s) in c.states.iter().enumerate() {
                let ty = self.ty_id(&ct.slots[si])?;
                let slot_name = format!("{def_name}::{}", s.name);
                let sid = self.b.slot(&slot_name, ty, unit);
                self.b.set_slot_owner(sid, arm);
                if let Some(sites) = &mut self.sites {
                    sites.slots.push(crate::sites::Declared {
                        name: slot_name,
                        span: s.span,
                        instance,
                        component: None,
                    });
                }
                slots.push(sid);
            }
            let slots_range = SlotsRange {
                start: slots_start,
                len: self.b.plan().slots.len() as u32 - slots_start,
            };

            let mut local_actions = Vec::with_capacity(c.actions.len());
            for (ai, a) in c.actions.iter().enumerate() {
                let mut params: Vec<(String, TypesId)> = Vec::with_capacity(a.params.len());
                for (pi, p) in a.params.iter().enumerate() {
                    params.push((p.name.clone(), self.ty_id(&ct.actions[ai][pi])?));
                }
                let params_ref: Vec<(&str, TypesId)> =
                    params.iter().map(|(n, t)| (n.as_str(), *t)).collect();
                let mut writes: Vec<SlotsId> = a
                    .effects()
                    .iter()
                    .filter_map(|e| {
                        c.states
                            .iter()
                            .position(|s| s.name == e.target)
                            .map(|idx| slots[idx])
                    })
                    .collect();
                self.local_write(a, instance, &mut writes);
                self.pane_writes(&a.body, &mut writes)?;
                writes.sort_unstable_by_key(|s| s.0);
                writes.dedup();
                let action_name = format!("{def_name}::{}", a.name);
                let aid = self.b.action(&action_name, &params_ref, &writes, unit);
                if let Some(sites) = &mut self.sites {
                    sites.actions.push(crate::sites::Declared {
                        name: action_name,
                        span: a.span,
                        instance,
                        component: None,
                    });
                }
                local_actions.push(aid);
            }

            let action_props_start = self.b.plan().actions.len() as u32;
            let mut action_props = Vec::with_capacity(ct.props.len());
            for (pi, p) in component_inputs(c).enumerate() {
                let aid = if let Some(param_tys) =
                    crate::components_frames::action_prop_params(&ct.props[pi])
                {
                    let mut params: Vec<(String, TypesId)> = Vec::with_capacity(param_tys.len());
                    for (idx, ty) in param_tys.iter().enumerate() {
                        params.push((format!("arg{idx}"), self.ty_id(ty)?));
                    }
                    let params_ref: Vec<(&str, TypesId)> =
                        params.iter().map(|(n, t)| (n.as_str(), *t)).collect();
                    Some(self.b.action(
                        &format!("{def_name}::action::{}", p.name),
                        &params_ref,
                        &[],
                        unit,
                    ))
                } else {
                    None
                };
                action_props.push(aid);
            }
            let action_props_range = ActionsRange {
                start: action_props_start,
                len: self.b.plan().actions.len() as u32 - action_props_start,
            };

            if framed {
                self.b
                    .component_def_frame(id, slots_range, action_props_range);
            }

            self.components.defs.insert(
                (c.name.clone(), *context),
                CompiledDef {
                    id,
                    ci,
                    arm,
                    instance,
                    context: *context,
                    group,
                    direction,
                    props,
                    action_props,
                    slots,
                    local_actions,
                    framed,
                    derives,
                    component: c,
                },
            );
        }
        Ok(())
    }

    /// Record where the plan's newest derive is declared. Each derive of the plan has its row here.
    pub(crate) fn derive_site(&mut self, name: String, span: Span, instance: u32) {
        if let Some(sites) = &mut self.sites {
            sites.derives.push(crate::sites::Declared {
                name,
                span,
                instance,
                component: None,
            });
        }
    }

    /// Pass 2: lower each declared component's derives and view under its own name
    /// tables, then restore the root's.
    pub(crate) fn lower_component_bodies(&mut self) -> Result<(), LowerError> {
        let mut root = Mappings::new(self.root);
        self.swap_mappings(&mut root);
        let flags = (self.menu_parent, self.button_context);
        // Each call can put the body in a different element.
        let flex = self.parent_horizontal_flex.take();
        let labels = std::mem::take(&mut self.labels);
        let lowered = self.lower_bodies(&root.slots, &root.resources);
        (self.menu_parent, self.button_context) = flags;
        self.parent_horizontal_flex = flex;
        self.labels = labels;
        self.components.active_def = None;
        self.components.sectioned_fill = false;
        self.swap_mappings(&mut root);
        lowered
    }

    fn lower_bodies(
        &mut self,
        root_slots: &[SlotsId],
        root_resources: &[ResourcesId],
    ) -> Result<(), LowerError> {
        let unit = self.b.constant(&Value::Unit);
        let mut child_templates = None;
        let hoists = self.root.resources.iter().any(|r| is_hoisted(&r.name));
        for def in self.components.defs.values().cloned().collect::<Vec<_>>() {
            let (c, ct) = (def.component, &self.types.components[def.ci]);
            let scope = self.types.component_scope(c, ct);
            let mut tables = Mappings::new(c);
            tables.slots = def.slots.clone();
            tables.slot_names = crate::root_names::slots(c);
            // Local actions first (matching `c.actions` indices), followed by action-prop placeholders.
            let mut actions = def.local_actions.clone();
            let mut action_names =
                crate::root_names::first(c.actions.iter().map(|a| a.name.as_str()));
            let mut action_prop_types = BTreeMap::new();
            for (pi, (p, aid)) in component_inputs(c).zip(&def.action_props).enumerate() {
                if let Some(aid) = aid {
                    let idx = actions.len();
                    actions.push(*aid);
                    action_names.insert(p.name.as_str(), idx);
                    action_prop_types.insert(idx, pi);
                }
            }
            tables.actions = actions;
            tables.action_names = action_names;
            tables.action_prop_types = action_prop_types;
            tables.active = (def.ci, def.props, Some(def.instance));
            for r in &c.resources {
                let name = contract_syntax::inline::hoisted(&c.name, &r.name);
                let Some((contract_types::Ref::Resource(i), _)) =
                    self.sharing.root_scope.lookup(&name)
                else {
                    return err(
                        "lower-uninlined-use",
                        format!("missing hoisted device fact `{name}`"),
                        r.span,
                    );
                };
                tables.resources.push(root_resources[i as usize]);
            }
            let mut scope = scope;
            // Bind page states supplied to nested calls and device facts of copied children.
            if hoists || !self.file.components[0].provides.is_empty() {
                let mut names = BTreeSet::new();
                view_reads(&c.view, true, &mut names, &mut Vec::new());
                crate::components_frames::extra_framed_reads(c, true, &mut names);
                for name in names {
                    if let Some(state) = name.strip_prefix(crate::components_inputs::PAGE_STATE) {
                        if let Some((Ref::Slot(i), ty)) = self.sharing.root_scope.lookup(state) {
                            let bound = Ref::Slot(tables.slots.len() as u32);
                            scope.push(vec![(name.to_owned(), bound, ty.clone())]);
                            tables.slots.push(root_slots[i as usize]);
                        }
                    } else if is_hoisted(name) {
                        if let Some((Ref::Resource(i), ty)) = self.sharing.root_scope.lookup(name) {
                            let bound = Ref::Resource(tables.resources.len() as u32);
                            scope.push(vec![(name.to_owned(), bound, ty.clone())]);
                            tables.resources.push(root_resources[i as usize]);
                        }
                    }
                }
            }
            // Only the root owns the media-query viewport: `component_scope` gives every other
            // component an unbound `@exact_rm`, so bind the root's resource here.
            if let (
                Some((contract_types::Ref::Resource(u32::MAX), ty)),
                Some((contract_types::Ref::Resource(i), _)),
            ) = (
                scope.lookup(contract_syntax::EXACT_RM_RESOURCE),
                self.sharing
                    .root_scope
                    .lookup(contract_syntax::EXACT_RM_RESOURCE),
            ) {
                let bound = contract_types::Ref::Resource(tables.resources.len() as u32);
                let frame = vec![(
                    contract_syntax::EXACT_RM_RESOURCE.to_owned(),
                    bound,
                    ty.clone(),
                )];
                tables.resources.push(root_resources[i as usize]);
                scope.push(frame);
            }
            // The router is the root's too. A component that a route names can read it, and so
            // can a copy of one in this body, which reads it apart from a name of the body's own.
            if let (Some(name), Some(router)) =
                (&self.types.shapes.route_slot, self.b.plan().router)
            {
                let bound = contract_types::Ref::Slot(tables.slots.len() as u32);
                tables.slots.push(router);
                scope.push(router_names(name, bound, !c.declares(name)));
            }
            let around = self.rows_around(def.context);
            self.bind_page_states(&around, root_slots, &mut tables.slots, &mut scope);
            self.inherited_styles = vec![around];
            self.swap_mappings(&mut tables);
            self.derives = vec![DerivesId(0); c.derives.len()];
            for &di in &def.derives {
                let ty = self.ty_id(&ct.derives[di])?;
                let d = &c.derives[di];
                let id = self.b.derive(&d.name, ty, unit);
                self.b.set_derive_unsettled(id, Some(def.arm));
                self.derive_site(d.name.clone(), d.span, def.instance);
                self.derives[di] = id;
            }
            if let Some(group) = def.group {
                let i = self.derives.len() as u32;
                self.derives.push(group);
                scope.push(vec![(fieldset::GROUP.into(), Ref::Derive(i), Ty::Bool)]);
            }
            self.components.active_def = Some(def.id);
            self.components.sectioned_fill = def.context.sectioned;
            (self.menu_parent, self.button_context) = (
                def.context
                    .popover_child
                    .then_some(crate::menu_rows::Parent::Menu),
                None,
            );
            // Compile local state initializers (evaluated in the def's frame upon instance creation).
            for (si, s) in c.states.iter().enumerate() {
                let code = self.expr_code(&s.expr, &scope, 0)?;
                self.b.set_slot_init(def.slots[si], code);
            }
            // Compile def-local derives.
            for &di in &def.derives {
                let code = self.sharing_general(|l| l.expr_code(&c.derives[di].expr, &scope, 0))?;
                self.b.set_derive_body(self.derives[di], code);
            }
            // Compile def-local actions.
            for (ai, a) in c.actions.iter().enumerate() {
                let mut inner = scope.clone();
                let mut params = Vec::with_capacity(a.params.len());
                for (pi, p) in a.params.iter().enumerate() {
                    let at: u16 = crate::operand(pi, p.span, |most| {
                        format!(
                            "parameter `{}` is number {pi} of action `{}`, past {most}",
                            p.name, a.name
                        )
                    })?;
                    let ty = ct.actions[ai][pi].clone();
                    params.push((
                        p.name.clone(),
                        contract_types::Ref::Param(u32::from(at)),
                        ty,
                    ));
                }
                inner.push(params);
                self.action_body(def.local_actions[ai], &a.body, &inner)?;
            }
            if !c.tasks.is_empty() {
                self.def_timers(def.id, &c.tasks, &scope)
                    .map_err(|mut errors| errors.remove(0))?;
            }
            let mut view = std::borrow::Cow::Borrowed(c.view.as_slice());
            if def.context.a11y_merged {
                crate::a11y_merge::mark_merged_view(view.to_mut(), c.span)?;
            } else if crate::a11y_merge::needs_pass(Node::walk(&view)) {
                let templates = child_templates.get_or_insert_with(|| {
                    let mut templates = BTreeMap::new();
                    for ((name, _), child) in &self.components.defs {
                        if !child.framed && !templates.contains_key(name) {
                            if let Ok(template) = crate::a11y_merge::component_template(
                                self.file,
                                child.component,
                                router_read(self.types, child.component),
                            ) {
                                templates.insert(name.clone(), template);
                            }
                        }
                    }
                    templates
                });
                crate::a11y_merge::lower_a11y_merge_with_templates(view.to_mut(), Some(templates))
                    .map_err(|mut errs| errs.remove(0))?;
            }
            let outer_arm_owners = std::mem::take(&mut self.sharing.svg_arm_owners);
            let view = self.scene_view(&view);
            // A run lowers alike in a `text` and in a `p`.
            let parent_tag = def.context.in_text.then_some("text");
            let inherited = def.direction.map(|direction| {
                let i = self.derives.len() as u32;
                self.derives.push(direction);
                scope.push(vec![(DIRECTION.into(), Ref::Derive(i), Ty::String)]);
                std::rc::Rc::new((Expr::Ident(DIRECTION.into(), c.span), scope.clone()))
            });
            let outer = std::mem::replace(&mut self.shortcut_direction, inherited);
            let start = self.view_start();
            self.nodes(&view, None, Some(def.arm), &scope, 0, parent_tag);
            self.space_view(start, c.span);
            self.shortcut_direction = outer;
            self.sharing.svg_arm_owners = outer_arm_owners;
            self.swap_mappings(&mut tables);
            self.components.mappings.insert(def.id.0, tables);
        }
        Ok(())
    }

    fn swap_mappings(&mut self, m: &mut Mappings<'a>) {
        use std::mem::swap;
        swap(&mut self.root, &mut m.root);
        swap(&mut self.slots, &mut m.slots);
        swap(&mut self.derives, &mut m.derives);
        swap(&mut self.actions, &mut m.actions);
        swap(&mut self.resources, &mut m.resources);
        swap(&mut self.slot_names, &mut m.slot_names);
        swap(&mut self.action_names, &mut m.action_names);
        let c = &mut self.components;
        swap(&mut c.active_component, &mut m.active.0);
        swap(&mut c.active_props, &mut m.active.1);
        swap(&mut c.active_action_prop_types, &mut m.action_prop_types);
        swap(&mut c.active_instance, &mut m.active.2);
    }

    /// Run `f` under the name tables of the declaration `def` (the root's when `None`).
    pub(crate) fn in_declaration<T>(
        &mut self,
        def: Option<ComponentDefsId>,
        f: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let Some((id, mut tables)) = def.and_then(|d| self.components.mappings.remove_entry(&d.0))
        else {
            return f(self);
        };
        self.swap_mappings(&mut tables);
        let out = f(self);
        self.swap_mappings(&mut tables);
        self.components.mappings.insert(id, tables);
        out
    }

    /// Lower one `Node::Use` targeting a compiled `ComponentDef`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn lower_component_use(
        &mut self,
        name: &str,
        args: &[Attr],
        children: &[Node],
        span: Span,
        parent: Option<NodesId>,
        arm: Option<ArmsId>,
        order: u32,
        scope: &contract_types::Scope,
        locals: u16,
        parent_tag: Option<&str>,
    ) -> Result<(), LowerError> {
        let popover = self
            .menu_parent
            .is_some_and(crate::menu_rows::Parent::popover);
        let style = self.style_here();
        let Some(def) = self
            .components
            .site_contexts
            .get(&(name.to_owned(), span, popover))
            .map(|&context| ContextKey { style, ..context })
            .and_then(|context| self.components.defs.get(&(name.to_owned(), context)))
        else {
            return err(
                "lower-uninlined-use",
                format!("component `{name}` was not inlined"),
                span,
            );
        };
        let sectioned = def.context.sectioned;
        let grouped = def.group.is_some();
        let directional = def.direction.is_some();
        let (id, component, props, action_props) = (
            def.id,
            def.component,
            def.props.clone(),
            def.action_props.clone(),
        );
        self.check_style_inputs(name, crate::components_styles::named(args), scope)?;
        let mut codes = Vec::new();
        for (prop, row) in component_inputs(component)
            .zip(&props)
            .filter(|(_, row)| row.is_some())
        {
            let Some(arg) = args.iter().find(|a| a.name == prop.name) else {
                return err(
                    "lower-missing-prop",
                    format!("missing prop `{}` on `{name}`", prop.name),
                    span,
                );
            };
            let projected;
            let value = if row.is_some_and(|id| self.components.tab_names.contains(&id.0)) {
                projected =
                    Expr::Member(Box::new(arg.value.clone()), "name".into(), arg.value.span());
                &projected
            } else {
                &arg.value
            };
            codes.push(self.sharing_general(|l| l.expr_code(value, scope, locals))?);
        }
        if grouped {
            let group = fieldset::condition(scope, span).unwrap_or(Expr::Bool(false, span));
            codes.push(self.expr_code(&group, scope, locals)?);
        }
        if directional {
            let code = if let Some(dir) = self.shortcut_direction.take() {
                let outer = Self::direction_scope(&dir.1, scope);
                let code = self.expr_code(&dir.0, &outer, locals)?;
                self.shortcut_direction = Some(dir);
                code
            } else {
                self.b.constant(&Value::str(""))
            };
            codes.push(code);
        }
        let use_id = self.b.component_use(
            ComponentUsesRow {
                def: id,
                parent,
                arm,
                order,
                args: ArgsRange::default(),
            },
            &codes,
        );
        // Slice-B: emit `component_use_frames` when this def takes action props OR this use
        // supplies `children` for a `slot` / `Node::Children`.
        let mut action_bindings: Vec<(ActionsId, Vec<exact_plan::Code>)> = Vec::new();
        for (prop, aid) in component_inputs(component).zip(&action_props) {
            if aid.is_none() {
                continue;
            }
            let Some(arg) = args.iter().find(|a| a.name == prop.name) else {
                return err(
                    "lower-missing-prop",
                    format!("missing action prop `{}` on `{name}`", prop.name),
                    span,
                );
            };
            let Some((aname, curried_exprs)) =
                crate::components_frames::split_action_arg(&arg.value)
            else {
                return err(
                    "lower-action-prop",
                    format!(
                        "action prop `{}` on `{name}` must name an action or `action(args)`",
                        prop.name
                    ),
                    arg.span,
                );
            };
            let Some(&ai) = self.action_names.get(aname) else {
                return err(
                    "lower-unknown-action",
                    format!("`{aname}` is not an action in scope"),
                    arg.span,
                );
            };
            let target = self.actions[ai];
            let mut curried_codes = Vec::with_capacity(curried_exprs.len());
            for ce in curried_exprs {
                curried_codes.push(self.expr_code(ce, scope, locals)?);
            }
            action_bindings.push((target, curried_codes));
        }
        // Calls in the fill get later plan IDs. Keep source locations in that same order.
        if let Some(sites) = self.sites.as_mut().filter(|sites| sites.capture_uses) {
            sites.component_uses.push((span, use_id));
        }
        let slot_arm = if !children.is_empty() {
            let unit = self.b.constant(&Value::Unit);
            let fill_arm = self
                .b
                .region(RegionKind::When, None, None, 0, unit, unit, 2)
                .1[0];
            if let Some(sites) = &mut self.sites {
                sites.region(0, span, self.components.active_instance);
            }
            let host_instance = self.sites.as_ref().and_then(|sites| {
                sites.instances.iter().enumerate().find_map(|(idx, inst)| {
                    (inst.component == name && inst.span == Some(span)).then_some(idx as u32)
                })
            });
            if let Some(inst) = host_instance {
                self.site_slot_hosts.push(inst);
            }
            let parents = self.fill_parents(name, self.parents)?;
            let outer = std::mem::replace(&mut self.parents, parents);
            // The element around `children` in the body lays the fill out, not the caller's.
            let outer_flex = self.parent_horizontal_flex.take();
            let outer_radio = std::mem::take(&mut self.in_radio_row);
            let places = {
                let style = |name: &str| self.styles.get(name).map(Vec::as_slice);
                components_slots::places(component, &self.file.components, &style)
            };
            let sheet = components_slots::sheet(&places, self.cx.shortcut_platform);
            let sections = sheet
                .map(|list| self.sections_in(list, children))
                .transpose()?;
            let children = sections.as_deref().unwrap_or(children);
            if places.iter().any(|place| place.window) {
                self.check_window_rows(children, span)?;
                self.check_supplied_keys(children, scope)?;
            }
            let in_list = !sectioned && places.iter().any(|place| place.rows);
            let swiped = self.swiped_rows(children, in_list, || {
                !places.is_empty() && places.iter().all(|place| place.cards)
            });
            let depth = match sections {
                Some(_) => crate::nodes::GROUPED,
                None => u8::from(in_list),
            };
            let outer_rows = std::mem::replace(&mut self.row_depth, depth);
            self.fills.push((fill_arm, (parent, arm)));
            let rows = self.rows_of_children(name, args)?;
            self.inherited_styles.push(rows);
            self.nodes_ordered(
                swiped.as_deref().unwrap_or(children),
                None,
                Some(fill_arm),
                &mut 0,
                scope,
                locals,
                components_slots::parent(&places, parent_tag),
            );
            self.row_depth = outer_rows;
            self.inherited_styles.pop();
            self.fills.pop();
            self.parents = outer;
            self.parent_horizontal_flex = outer_flex;
            self.in_radio_row = outer_radio;
            if host_instance.is_some() {
                self.site_slot_hosts.pop();
            }
            Some(fill_arm)
        } else {
            None
        };
        if !action_bindings.is_empty() || slot_arm.is_some() {
            let action_refs: Vec<(ActionsId, &[exact_plan::Code])> = action_bindings
                .iter()
                .map(|(t, c)| (*t, c.as_slice()))
                .collect();
            self.b.component_use_frame(use_id, &action_refs, slot_arm);
        }
        Ok(())
    }

    /// Lower one `Node::Children` (`slot`) yield site inside a Slice-B compiled component def.
    pub(crate) fn lower_component_slot(
        &mut self,
        span: Span,
        parent: Option<NodesId>,
        arm: Option<ArmsId>,
        order: u32,
    ) -> Result<(), LowerError> {
        let Some(def) = self.components.active_def else {
            return err(
                "lower-uninlined-use",
                "`children` is inlined away before lowering",
                span,
            );
        };
        self.b.component_slot(ComponentSlotsRow {
            def,
            parent,
            arm,
            order,
        });
        Ok(())
    }
}

#[cfg(test)]
#[path = "components_tests.rs"]
mod admission_tests;
