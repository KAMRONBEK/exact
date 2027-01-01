//! Prove IDs and native references from plan sites and their component calls.
use super::super::property_owner;
use super::{binding, literal, Printer};
use crate::{expr::Scope, plan::Plan, resource::quote};
use exact_core_engine::{DevStyleSnapshot, SsrInstanceStep, SsrViewId};
use exact_kernel_style::PropId;
use exact_plan::{bytecode::Instruction, ArmsId, Code, NodesId, Opcode, RegionKind, Value};
use std::collections::{BTreeMap, BTreeSet};

#[path = "field_ids.rs"]
pub(crate) mod field;

pub(crate) const ALERT_PREFIX: &str = "_exact_alert_";

pub(crate) fn opens_modal(plan: &Plan, site: usize) -> bool {
    super::has_prop(plan, site, PropId::Commandfor)
        && binding(plan, site, PropId::Command).is_some_and(|binding| {
            crate::plan::literal_string(plan, binding.expr)
                .is_none_or(|command| command.eq_ignore_ascii_case("show-modal"))
        })
}

/// A route can mount a reference absent from the first document.
pub(crate) fn mounted_rules(plan: &Plan) -> String {
    use super::Disposition::Attribute;
    let rules: BTreeMap<_, _> = plan
        .bindings
        .unique_iter()
        .filter(|b| b.kind == exact_plan::BindingKind::Prop)
        .filter_map(|b| PropId::from_wire(b.id))
        .filter_map(|id| match super::disposition(id) {
            Attribute(name, Printer::References, _) => {
                let partial = matches!(
                    id,
                    PropId::AccessibilityActions | PropId::AccessibilityDetails
                );
                Some((name, if partial { "partial" } else { "all" }))
            }
            Attribute(name, Printer::Reference, _) if id != PropId::List => Some((name, "single")),
            _ => None,
        })
        .collect();
    serde_json::to_string(&rules).unwrap()
}

pub(crate) fn reserved_alert_id(plan: &Plan, ids: &Scope, arm: Option<ArmsId>, code: Code) -> bool {
    if let Some(name) = crate::plan::literal_string(plan, code) {
        return name.starts_with(ALERT_PREFIX);
    }
    let mut scope = ids.clone().in_arms(plan, arm);
    match crate::expr::id_text(plan, code, &scope) {
        Some(IdText::Constant(name)) => return name.starts_with(ALERT_PREFIX),
        Some(IdText::Edges { prefix, .. }) if prefix.starts_with(ALERT_PREFIX) => return true,
        // A substitution can finish a partial prefix, but it cannot change a mismatched byte.
        Some(IdText::Edges { prefix, .. }) if !ALERT_PREFIX.starts_with(&prefix) => return false,
        // Join each possible substitution to the literal part before testing the name.
        Some(IdText::Edges { .. }) => scope.string_choices = true,
        None => {}
    }
    let mut reserved = false;
    scope.validate_only = true;
    let _ = crate::expr::finite(plan, code, &scope, &mut |value| {
        reserved |= value
            .as_str()
            .is_some_and(|name| name.starts_with(ALERT_PREFIX));
        Ok(String::new())
    });
    reserved
}

type MountedView = (exact_core_engine::SsrViewId, Vec<SsrInstanceStep>);

#[derive(Default)]
pub(crate) struct MountedIds {
    pub(super) references: Vec<(String, NodesId, PropId)>,
    names: BTreeMap<String, Declaration>,
    pub(super) first_alert: BTreeMap<usize, exact_core_engine::SsrViewId>,
    pub(crate) views: MountedViews,
}

#[derive(Default)]
pub(crate) struct MountedViews(std::cell::OnceCell<BTreeMap<usize, Vec<MountedView>>>);

impl MountedViews {
    /// The views of `target` in the rows of `path`. A branch in a row can hold the target alone.
    pub(crate) fn around(
        &self,
        runner: &exact_core_engine::DevStyleSnapshot,
        path: &[SsrInstanceStep],
        target: usize,
    ) -> Vec<exact_core_engine::SsrViewId> {
        let by_site = self.0.get_or_init(|| {
            let mut index = BTreeMap::<_, Vec<_>>::new();
            for (view, site, path) in runner.view_sites_all() {
                index.entry(site.0 as usize).or_default().push((view, path));
            }
            index
        });
        let views = by_site.get(&target).into_iter().flatten();
        views
            .filter_map(|(view, scope)| {
                let is_row = |step: &_| matches!(step, SsrInstanceStep::Row { .. });
                let rows = scope.iter().rposition(is_row).map_or(0, |last| last + 1);
                path.starts_with(&scope[..rows]).then_some(*view)
            })
            .collect()
    }

    /// The published id of the one of `targets`, elements of a drawing, in the row of `from`.
    pub(crate) fn row_copy(
        &self,
        plan: &Plan,
        runner: &exact_core_engine::DevStyleSnapshot,
        from: exact_core_engine::SsrViewId,
        targets: &[usize],
        name: &str,
    ) -> Option<String> {
        if targets.iter().any(|&target| plain_part(plan, target)) {
            return None;
        }
        let (_, path) = runner.view_site_path(from)?;
        let views = |&target: &usize| self.around(runner, &path, target);
        match targets.iter().flat_map(views).collect::<Vec<_>>()[..] {
            [view] => Some(format!("{name}@{view:?}")),
            _ => None,
        }
    }
}

#[path = "mounted_ids.rs"]
mod mounted;
use mounted::Declaration;

pub(crate) fn arms(plan: &Plan, site: usize) -> Vec<exact_plan::ArmsId> {
    let node = plan.node(NodesId(site as u32));
    let mut arms: Vec<_> = plan.arm_path(node.arm).map(|(id, _)| id).collect();
    arms.reverse();
    arms
}
pub(crate) fn repeated_site(plan: &crate::plan::Plan, site: usize) -> bool {
    let n = plan.node(exact_plan::NodesId(site as u32));
    plan.repeated(n.arm)
}
pub(crate) fn repeated_id(plan: &Plan, site: usize) -> Option<String> {
    plan.facts
        .dialog_row_ids
        .borrow()
        .get(&site)
        .cloned()
        .or_else(|| {
            repeated_site(plan, site)
                .then(|| literal(plan, site, PropId::Id))
                .flatten()
        })
}

/// Whether a link of the app names this part of a page in an outlet, as `/guide#install` does.
pub(crate) fn linked_part(plan: &Plan, site: usize) -> bool {
    use crate::route_scroll::{router_tabs, visits};
    repeated_id(plan, site).is_some_and(|name| {
        let mut loops = plan.repeat_regions(plan.node(NodesId(site as u32)).arm);
        let names = |text: &str| text.strip_suffix(&name).is_some_and(|s| s.ends_with('#'));
        loops.all(|id| visits(plan, id).is_some() || router_tabs(plan, id))
            && plan.strings.iter().any(names)
    })
}

/// Whether the opening document gives a linked part its authored id.
pub(crate) fn plain_part(plan: &Plan, site: usize) -> bool {
    linked_part(plan, site) && !crate::svg_refs::one_of_several(plan, site)
}

// Each call replaces 28 bytes. The shared encoder and stack cost about five calls.
pub(crate) fn shared_suffix(plan: &Plan) -> bool {
    declarations(plan).row_ids >= 5
}

pub(crate) fn instance_id(plan: &Plan, from: usize, site: usize, name: &str) -> String {
    let arm = plan.node(NodesId(site as u32)).arm;
    if !plan.repeated(arm) {
        let copied = plan.facts.dialog_row_ids.borrow().contains_key(&site);
        return quote(&if copied {
            format!("{name}@{site}:%5B%5D")
        } else {
            name.to_owned()
        });
    }
    let (prefix, key) = row_id(plan, from, site, name);
    format!("{}+{key}", quote(&prefix))
}

/// The id of `site` in the row of `from`: its text, and JavaScript for the key after it.
pub(crate) fn row_id(plan: &Plan, from: usize, site: usize, name: &str) -> (String, String) {
    let arm = plan.node(NodesId(site as u32)).arm;
    let keys = if arm == plan.node(NodesId(from as u32)).arm {
        "$ids".to_owned()
    } else {
        format!("$ids.slice(0,{})", plan.repeat_regions(arm).count())
    };
    let mut key = if shared_suffix(plan) {
        format!("$rowId({keys})")
    } else {
        format!("encodeURIComponent(JSON.stringify({keys}))")
    };
    // A browser decodes `%` in the fragment of a URL but not in an id.
    if crate::svg_refs::referred(plan, site) {
        key.push_str(".replaceAll('%',':')");
    }
    let site = crate::svg_refs::leader(plan, site);
    (format!("{name}@{site}:"), key)
}
fn route_owner(plan: &crate::plan::Plan, site: usize) -> Option<usize> {
    crate::mode::ancestry(plan, Some(NodesId(site as u32)))
        .map(|id| id.0 as usize)
        .find(|&id| literal(plan, id, PropId::NavigationKey).is_some())
}
fn id_scope(plan: &crate::plan::Plan, site: usize) -> crate::expr::Scope {
    let n = plan.node(exact_plan::NodesId(site as u32));
    Scope::at_arm(plan, n.arm)
}

type Template = (String, String);

// A key can be a whole expression, including a choice. Count jumps in
// instructions from their source so a prefix or an alias cannot move a target.
fn id_ops(plan: &Plan, arm: ArmsId, code: Code, limit: usize) -> Option<Vec<Instruction>> {
    let frame = |code| {
        let ops = exact_plan::bytecode::instructions_of(plan.code_at(code));
        (ops, BTreeMap::<usize, Vec<usize>>::new(), 0)
    };
    let mut stack = vec![frame(code)];
    let mut out = Vec::<Instruction>::new();
    while let Some((ops, jumps, callback_end)) = stack.last_mut() {
        let mut op = ops.next()?.ok()?;
        if let Some(sources) = jumps.remove(&op.pc) {
            for source in sources {
                out[source].args[0] = (out.len() - source) as u64;
            }
        }
        if op.op == Opcode::Return {
            if !jumps.is_empty() || ops.next().is_some() {
                return None;
            }
            stack.pop();
            continue;
        }
        // A callback and an outer row each have their own item at depth zero.
        if op.op == Opcode::LoadDerive && op.pc >= *callback_end {
            let alias = plan.derives.get(op.args[0] as usize)?;
            if alias.owner == Some(arm) {
                if stack.len() > plan.derives.len() {
                    return None;
                }
                stack.push(frame(alias.body));
                continue;
            }
        }
        if out.len() == limit {
            return None;
        }
        if crate::expr::fns::target(op.op) {
            let target = op.args[0] as usize;
            jumps.entry(target).or_default().push(out.len());
            if matches!(op.op, Opcode::Map | Opcode::Filter) {
                *callback_end = (*callback_end).max(target);
            }
        }
        op.pc = 0;
        out.push(op);
    }
    Some(out)
}

fn keyed_template(plan: &Plan, site: usize, code: Code) -> Option<Template> {
    use exact_plan::{Stdlib, StrId};
    let arm = plan.node(NodesId(site as u32)).arm?;
    let row = plan.region(plan.arm(arm).region);
    if row.kind != RegionKind::Each {
        return None;
    }
    // The key precedes the row's aliases. A template adds at most two
    // literal concatenations and a conversion to text. Stop there even
    // when each alias reads the previous one twice.
    let key = id_ops(plan, arm, row.key, row.key.len as usize)?;
    let value = id_ops(plan, arm, code, key.len() + 5)?;
    let matches_key = |ops: &[Instruction]| {
        ops == key
            || ops.split_last().is_some_and(|(call, inner)| {
                call.op == Opcode::Call && call.args[0] == Stdlib::ToString as u64 && inner == key
            })
    };
    let prefix = |ops: &[Instruction]| match ops {
        _ if matches_key(ops) => Some(String::new()),
        [text, inner @ .., end]
            if text.op == Opcode::Str && end.op == Opcode::Concat && matches_key(inner) =>
        {
            Some(plan.str(StrId(text.args[0] as u32)).to_owned())
        }
        _ => None,
    };
    if let Some(start) = prefix(&value) {
        return Some((start, String::new()));
    }
    match value.as_slice() {
        [inner @ .., text, end] if text.op == Opcode::Str && end.op == Opcode::Concat => Some((
            prefix(inner)?,
            plan.str(StrId(text.args[0] as u32)).to_owned(),
        )),
        _ => None,
    }
}

fn row_choices(plan: &Plan, site: usize) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    if let Some(binding) = binding(plan, site, PropId::Id) {
        let result = crate::expr::finite(plan, binding.expr, &id_scope(plan, site), &mut |v| {
            names.insert(v.text().to_owned());
            Ok(crate::resource::quote(v.text()))
        });
        if result.is_err() {
            names.clear();
        }
    }
    names
}

fn matches_edges(name: &str, prefix: &str, suffix: &str) -> bool {
    name.strip_prefix(prefix)
        .is_some_and(|rest| rest.ends_with(suffix))
}

fn possible_id(plan: &Plan, site: usize, name: &str) -> bool {
    if literal(plan, site, PropId::Id).as_deref() == Some(name) {
        return true;
    }
    let ids = declarations(plan);
    if let Some((prefix, suffix)) = ids.template(site) {
        return matches_edges(name, prefix, suffix);
    }
    let key = (site, plan.facts.derive_cache.get());
    plan.facts
        .id_lookups
        .choices
        .borrow_mut()
        .entry(key)
        .or_insert_with(|| row_choices(plan, site))
        .contains(name)
}

fn existing_target(
    plan: &crate::plan::Plan,
    from: Option<usize>,
    name: &str,
) -> Result<usize, String> {
    let ids = declarations(plan);
    // Candidate names depend on the declarations. Visibility depends on the caller.
    let mut cache = plan.facts.id_lookups.candidates.borrow_mut();
    let candidates = cache.entry(name.to_owned()).or_insert_with(|| {
        let mut sites = ids.constants.get(name).cloned().unwrap_or_default();
        // A row key used as its own ID looks unconstrained after lowering.
        // Check the template's literal ends while we still have them.
        sites.extend(
            ids.open
                .iter()
                .filter_map(|(site, text)| text.could_be(name).then_some(*site)),
        );
        sites.sort_unstable();
        sites.dedup();
        sites.retain(|&site| possible_id(plan, site, name));
        sites
    });
    let context = from.map(|i| arms(plan, i)).unwrap_or_default();
    let visible: Vec<_> = candidates
        .iter()
        .copied()
        .filter(|&i| {
            let target = arms(plan, i);
            (target.is_empty()
                || ids.template(i).is_some()
                || (from.is_some() && context.starts_with(&target)))
                && from.is_none_or(|source| {
                    route_owner(plan, i).is_none()
                        || route_owner(plan, i) == route_owner(plan, source)
                })
        })
        .collect();
    match visible.as_slice() {
        [only] => Ok(*only),
        [] if candidates.iter().any(|&site| conditional(plan, site)) => Err(conditional_target(name)),
        [] => Err(format!("id reference {name:?} from site {from:?} matches target sites {candidates:?}; give exactly one target in the same row or one unconditional target")),
        matches => Err(duplicate(plan, name, matches)),
    }
}

/// A constant expansion, or the literal edges of a text template. An
/// unproved expression may name any ID consistent with those edges.
#[derive(Clone)]
pub(crate) enum IdText {
    Constant(String),
    Edges { prefix: String, suffix: String },
}

impl IdText {
    pub(crate) fn concat(left: Option<Self>, right: Option<Self>) -> Self {
        if let (Some(Self::Constant(left)), Some(Self::Constant(right))) = (&left, &right) {
            return Self::Constant(format!("{left}{right}"));
        }
        let prefix = match left {
            Some(Self::Constant(prefix) | Self::Edges { prefix, .. }) => prefix,
            None => String::new(),
        };
        let suffix = match right {
            Some(Self::Constant(suffix) | Self::Edges { suffix, .. }) => suffix,
            None => String::new(),
        };
        Self::Edges { prefix, suffix }
    }

    fn could_be(&self, name: &str) -> bool {
        match self {
            Self::Constant(value) => value == name,
            Self::Edges { prefix, suffix } => matches_edges(name, prefix, suffix),
        }
    }

    // collect_ids rules out literal exN prefixes. A substitution can still
    // complete the mount prefix, as in `${key}-a-label` or `e${key}label`.
    fn could_be_prefixed(&self, name: &str) -> bool {
        let Self::Edges { prefix, suffix } = self else {
            return false;
        };
        let Some(rest) = "ex".strip_prefix(prefix) else {
            return false;
        };
        if name.ends_with(suffix) {
            return true;
        }
        let Some(start) = suffix.strip_suffix(name).and_then(|s| s.strip_suffix('-')) else {
            return false;
        };
        let letters = start.trim_end_matches(|c: char| c.is_ascii_digit());
        start.is_empty() || (letters != start && rest.ends_with(letters))
    }
}

fn mount_prefix(name: &str) -> bool {
    name.strip_prefix("ex")
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

// The IDs of an unconditional fixed row. A light DOM mount keeps them apart
// from a label only if every one takes the mount prefix.
fn fixed_row(plan: &Plan, site: usize, template: &Template) -> Option<BTreeSet<String>> {
    let row = plan.region(plan.arm(plan.node(NodesId(site as u32)).arm?).region);
    if row.arm.is_some()
        || row.kind != RegionKind::Each
        || crate::plan::direct(plan, row.key)?.op != Opcode::LoadItem
    {
        return None;
    }
    let (prefix, suffix) = template;
    let Some(Value::List(keys)) = crate::expr::constant(plan, row.subject, &Scope::default())
    else {
        return None;
    };
    let ids = keys.iter().map(|key| {
        let id = match key {
            Value::Number(n) => format!("{prefix}{}{suffix}", exact_core_eval::format_number(*n)),
            _ => format!("{prefix}{}{suffix}", key.as_str()?),
        };
        (!mount_prefix(&id)).then_some(id)
    });
    ids.collect()
}

struct KeyedId {
    template: Template,
    fixed: std::cell::OnceCell<Option<BTreeSet<String>>>,
}

/// What the references of one page found. Finding it can select helpers for the page's script, so
/// each page looks for itself.
#[derive(Default)]
pub(crate) struct Lookups {
    choices: std::cell::RefCell<BTreeMap<(usize, bool), BTreeSet<String>>>,
    candidates: std::cell::RefCell<BTreeMap<String, Vec<usize>>>,
}

/// The ids that the plan declares. They read the plan alone, so its pages share them.
#[derive(Default)]
pub(crate) struct Declarations {
    keyed: BTreeMap<usize, KeyedId>,
    dynamic: Vec<usize>,
    row_ids: usize,
    constants: BTreeMap<String, Vec<usize>>,
    open: Vec<(usize, IdText)>,
    calls: std::cell::OnceCell<BTreeMap<usize, CallIds>>,
    fields: std::cell::OnceCell<field::Names>,
}

type CallIds = BTreeMap<String, usize>;

impl Declarations {
    fn template(&self, site: usize) -> Option<&Template> {
        Some(&self.keyed.get(&site)?.template)
    }

    fn row_target(&self, plan: &Plan, site: usize, template: &Template) -> Result<usize, String> {
        let arm = plan.node(NodesId(site as u32)).arm;
        let mut targets = self.keyed.iter().filter_map(|(&target, row)| {
            (&row.template == template && plan.node(NodesId(target as u32)).arm == arm)
                .then_some(target)
        });
        match (targets.next(), targets.next()) {
            (Some(target), None) => Ok(target),
            _ => Err(nonconstant()),
        }
    }

    // Only the same expression in the same body reads the same arguments on
    // every call. Leave the declaration open for all other lookups.
    fn label_ids(&self, plan: &Plan, site: usize, id: PropId) -> Option<(usize, &CallIds)> {
        if id != PropId::AccessibilityLabelledBy || plan.component_defs.is_empty() {
            return None;
        }
        let arm = plan.node(NodesId(site as u32)).arm?;
        let code = plan.code(binding(plan, site, id)?.expr);
        let &(target, _) = self.open.iter().find(|(target, _)| {
            plan.node(NodesId(*target as u32)).arm == Some(arm)
                && binding(plan, *target, PropId::Id).is_some_and(|b| plan.code(b.expr) == code)
        })?;
        Some((target, self.call_ids(plan).get(&target)?))
    }

    fn field_names(&self, plan: &Plan) -> &field::Names {
        self.fields.get_or_init(|| field::find(plan))
    }

    fn call_ids(&self, plan: &Plan) -> &BTreeMap<usize, CallIds> {
        self.calls
            .get_or_init(|| self.collect_ids(&plan.unselected()))
    }

    fn collect_ids(&self, plan: &Plan) -> BTreeMap<usize, CallIds> {
        let callers = Scope::id_calls(plan);
        let mut calls = BTreeMap::new();
        let mut scopes = BTreeMap::new();
        for &(site, _) in &self.open {
            let Some(arm) = plan.node(NodesId(site as u32)).arm else {
                continue;
            };
            let Some(copies) = scopes.entry(arm).or_insert_with(|| callers(arm)) else {
                continue;
            };
            let code = binding(plan, site, PropId::Id).unwrap().expr;
            if let Some(names) = call_texts(plan, copies, code) {
                calls.insert(site, names);
            }
        }
        // A light DOM mount skips its exN- prefix on names that already
        // carry it. Either side of a collision could be a call argument.
        let prefixes = self.open.iter().map(|(_, text)| match text {
            IdText::Constant(s) | IdText::Edges { prefix: s, .. } => s,
        });
        let mut names = calls
            .values()
            .flat_map(CallIds::keys)
            .chain(self.constants.keys())
            .chain(prefixes);
        if names.any(|s| mount_prefix(s)) {
            calls.clear();
        }
        calls
    }

    fn check_label(
        &self,
        plan: &Plan,
        target: usize,
        names: &CallIds,
        name: &str,
    ) -> Result<(), String> {
        if names.get(name) != Some(&1) {
            return Err(repeated_target(name));
        }
        if let Some(&other) = self.constants.get(name).and_then(|sites| sites.first()) {
            return Err(duplicate(plan, name, &[target, other]));
        }
        let calls = self.call_ids(plan);
        for (other, text) in &self.open {
            match calls.get(other) {
                Some(calls) if *other != target && calls.contains_key(name) => {
                    return Err(duplicate(plan, name, &[target, *other]));
                }
                None if text.could_be(name) || text.could_be_prefixed(name) => {
                    let row = self.keyed.get(other).ok_or_else(|| ambiguous(name))?;
                    let ids = row
                        .fixed
                        .get_or_init(|| fixed_row(&plan.unselected(), *other, &row.template));
                    let Some(ids) = ids else {
                        return Err(ambiguous(name));
                    };
                    // A virtual list prints only its first rows for MountedIds to check.
                    if ids.contains(name) {
                        return Err(duplicate(plan, name, &[target, *other]));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

fn call_texts(plan: &Plan, copies: &[Scope], code: Code) -> Option<CallIds> {
    let mut names = CallIds::new();
    for scope in copies {
        let IdText::Constant(text) = crate::expr::id_text(plan, code, scope)? else {
            return None;
        };
        // Host-generated IDs need not have an authored declaration.
        if text.is_empty()
            || text.starts_with("_exact_")
            || text == "exact-root"
            || text.bytes().any(|c| c == b'@' || c.is_ascii_whitespace())
        {
            return None;
        }
        *names.entry(text).or_default() += 1;
    }
    Some(names)
}

fn declarations<'a>(plan: &'a Plan) -> &'a Declarations {
    plan.facts.id_declarations.get_or_init(|| {
        let proof = plan.unselected();
        let ids = Scope::proof_scan();
        let mut declarations = Declarations::default();
        for (site, node) in plan.nodes.iter().enumerate() {
            let Some(id) = binding(plan, site, PropId::Id) else {
                continue;
            };
            let repeated = repeated_site(plan, site);
            let literal = crate::plan::literal_string(plan, id.expr).is_some();
            if repeated && literal && plan.baked_site(&node) {
                declarations.row_ids += 1;
            }
            if repeated || !literal {
                declarations.dynamic.push(site);
                if let Some(template) = keyed_template(plan, site, id.expr) {
                    declarations.keyed.insert(
                        site,
                        KeyedId {
                            template,
                            fixed: Default::default(),
                        },
                    );
                }
            }
            let scope = ids.clone().in_arms(&proof, node.arm);
            match crate::expr::id_text(&proof, id.expr, &scope) {
                Some(IdText::Constant(text)) => {
                    declarations.constants.entry(text).or_default().push(site);
                }
                proof => declarations.open.push((
                    site,
                    proof.unwrap_or(IdText::Edges {
                        prefix: String::new(),
                        suffix: String::new(),
                    }),
                )),
            }
        }
        declarations
    })
}

// Two unconditional walks of the router's tabs have the same unique names.
// Check the actual IDs against every other declaration, including open templates.
fn tab_panel_reference(plan: &Plan, site: usize, template: &Template) -> bool {
    let tab_row = |site| match arms(plan, site).as_slice() {
        [arm] => crate::route_scroll::router_tabs(plan, plan.arm(*arm).region),
        _ => false,
    };
    if !tab_row(site) || literal(plan, site, PropId::AccessibilityRole).as_deref() != Some("tab") {
        return false;
    }
    let ids = declarations(plan);
    let Some((target, _)) = ids.open.iter().find(|(target, _)| {
        tab_row(*target)
            && crate::output::is_tabpanel(plan, *target)
            && ids.template(*target) == Some(template)
    }) else {
        return false;
    };
    let (prefix, suffix) = template;
    let mut tabs = plan.routes.iter().filter(|route| route.tab).peekable();
    tabs.peek().is_some()
        && tabs.all(|route| {
            let name = format!("{prefix}{}{suffix}", plan.str(route.name));
            !name.bytes().any(|b| b.is_ascii_whitespace())
                && !ids.constants.contains_key(&name)
                && ids
                    .open
                    .iter()
                    .all(|(other, text)| other == target || !text.could_be(&name))
        })
}

fn conditional(plan: &Plan, site: usize) -> bool {
    plan.arm_path(plan.node(NodesId(site as u32)).arm)
        .any(|(_, id)| plan.region(id).kind != RegionKind::Each)
}

// `web_mounted_references` resolves the reference in the browser instead.
const MOUNTED_FIX: &str =
    "or set \"web_mounted_references\": true in app.json to resolve it after mount";

pub(super) fn nonconstant() -> String {
    format!("id reference is not constant; use a literal id or the matching id of a target in the same keyed row, {MOUNTED_FIX}")
}

fn conditional_target(name: &str) -> String {
    format!("id reference {name:?} target is conditional; place the target outside the conditional, {MOUNTED_FIX}")
}

const DUPLICATE_DIALOG_FIX: &str = "For alternate layouts, put the conditional inside one dialog. If the dialogs can appear together, give each a distinct id.";

fn has_tag(plan: &Plan, site: usize, tag: &str) -> bool {
    let node = plan.node(NodesId(site as u32));
    crate::projection::nodes::plan_element(plan, &node).is_ok_and(|(element, _)| element == tag)
}

fn duplicate(plan: &Plan, name: &str, sites: &[usize]) -> String {
    if let Some(map) = plan.idref_sources {
        if let Some(origin) = map.node(sites[0]) {
            if sites.iter().all(|&site| map.node(site) == Some(origin)) {
                return repeated_target(name);
            }
        }
    }
    let subject =
        format!("id reference {name:?} constant id is declared more than once at sites {sites:?}");
    if sites.iter().all(|&site| has_tag(plan, site, "dialog")) {
        return format!("{subject}. {DUPLICATE_DIALOG_FIX}");
    }
    format!("{subject}; give every target a distinct id")
}

fn repeated_target(name: &str) -> String {
    format!("id reference {name:?} target repeats with the same id in several copies; pass each copy a different constant prefix")
}

fn ambiguous(name: &str) -> String {
    format!("id reference {name:?} non-constant id could take the same value; use a constant id or distinct literal prefix or suffix")
}

fn unique_constant(plan: &Plan, name: &str) -> Result<usize, String> {
    let declarations = declarations(plan);
    let sites = declarations
        .constants
        .get(name)
        .map_or(&[][..], Vec::as_slice);
    let site = match sites {
        [site] => *site,
        [] => {
            return Err(format!(
            "id reference {name:?} has no constant target; declare a target with that constant id"
        ))
        }
        _ => return Err(duplicate(plan, name, sites)),
    };
    if declarations
        .open
        .iter()
        .any(|(_, text)| text.could_be(name))
    {
        return Err(ambiguous(name));
    }
    Ok(site)
}

fn ancestors<'a>(plan: &'a Plan, site: usize) -> impl Iterator<Item = usize> + 'a {
    let node = plan.node(NodesId(site as u32));
    crate::mode::ancestry(plan, crate::mode::parent(plan, &node)).map(|id| id.0 as usize)
}

fn dialog_copy(plan: &Plan, source: usize, target: usize) -> Option<Vec<exact_plan::ArmsId>> {
    let context = arms(plan, target);
    (context == arms(plan, source)).then_some(context)
}

fn native_dialog_command(
    plan: &Plan,
    source: usize,
    target: usize,
    name: &str,
) -> Result<(), String> {
    let context = dialog_copy(plan, source, target).ok_or_else(|| conditional_target(name))?;
    // A routed component can mount inside its visit's guard. Its own
    // declaration and button must be unconditional inside that visit.
    let rows: Vec<_> = context
        .iter()
        .filter_map(|&arm| {
            let region = plan.arm(arm).region;
            (plan.region(region).kind == RegionKind::Each).then_some(region)
        })
        .collect();
    let router_stack = match rows.as_slice() {
        [tabs, entries] => crate::route_scroll::entry_tabs(plan, *entries) == Some(Some(*tabs)),
        [_] | [] | [_, _, _, ..] => false,
    };
    let visit_root = router_stack
        && ancestors(plan, target).any(|site| {
            arms(plan, site) == context
                && crate::active::visit_row(plan, &plan.node(NodesId(site as u32))).is_some()
        });
    if !visit_root {
        if conditional(plan, target) {
            return Err(conditional_target(name));
        }
        if repeated_site(plan, target) {
            return Err(repeated_target(name));
        }
    }
    let owner = ancestors(plan, source).find(|&site| has_tag(plan, site, "dialog"));
    if owner != Some(target) {
        return Err(format!("id reference {name:?} is outside its dialog copy; put the command button inside the dialog whose id it names"));
    }
    Ok(())
}

fn text_constant(plan: &Plan, site: usize, code: Code) -> Option<String> {
    let proof = plan.unselected();
    match crate::expr::id_text(&proof, code, &id_scope(&proof, site))? {
        IdText::Constant(text) => Some(text),
        IdText::Edges { .. } => None,
    }
}

#[derive(PartialEq, serde::Deserialize)]
pub(crate) struct ComponentCopy {
    component: String,
    chain: Vec<serde_json::Value>,
}

/// What the source map tells about the copies of components.
pub(crate) struct ComponentCopies {
    nodes: Vec<ComponentCopy>,
    /// A node of the copy that wrote the dialog command at an offset of an action.
    commands: BTreeMap<(exact_plan::ActionsId, usize), usize>,
}

fn component_copies<'a>(plan: &'a Plan<'_>) -> Result<&'a std::sync::Arc<ComponentCopies>, String> {
    if let Some(copies) = plan.facts.dialog_copies.get() {
        return Ok(copies);
    }
    #[derive(serde::Deserialize)]
    struct Sites {
        nodes: Vec<ComponentCopy>,
    }
    let map = plan
        .idref_sources
        .ok_or("showModal needs mapped component copies")?;
    let copies: Sites = serde_json::from_str(&map.json(&plan.encode()))
        .map_err(|why| format!("showModal needs mapped component copies: {why}"))?;
    Ok(plan.facts.dialog_copies.get_or_init(|| {
        std::sync::Arc::new(ComponentCopies {
            nodes: copies.nodes,
            commands: map.dialog_commands(),
        })
    }))
}

pub(crate) fn share_dialog_copies(plan: &Plan, authored: &Plan) -> Result<(), String> {
    if authored.idref_sources.is_some() {
        let copies = component_copies(authored)?;
        plan.facts.dialog_copies.get_or_init(|| copies.clone());
    }
    Ok(())
}

/// The state that opens the dialog at `site` with `bind` (LLP 1259.003).
fn bound_slot(plan: &Plan, site: usize) -> Option<u64> {
    let node = plan.node(NodesId(site as u32));
    let close = (node.handlers.iter())
        .map(|id| plan.handler(id))
        .find(|handler| contract::closes_bound_dialog(plan, handler))?;
    // The close action clears the state first.
    exact_plan::bytecode::instructions(plan.code(plan.action(close.action).body))
        .flatten()
        .find(|i| i.op == Opcode::StoreSlot)
        .map(|i| i.args[0])
}

/// The dialogs with `bind` whose literal id is also the id of another element, as in two copies of
/// a component. With mounted references each gets an element id of its own.
pub(crate) fn copied_dialogs(plan: &Plan) -> BTreeMap<usize, String> {
    if !plan.facts.mounted_refs || !contract::binds_dialog(plan) {
        return BTreeMap::new();
    }
    let shared = |(_, sites): &(&String, &Vec<usize>)| sites.len() > 1;
    (declarations(plan).constants.iter().filter(shared))
        .flat_map(|(name, sites)| sites.iter().map(move |&site| (site, name.clone())))
        .filter(|&(site, _)| bound_slot(plan, site).is_some())
        .collect()
}

/// The dialog of `copied_dialogs` that `name` means in the component copy of the element `source`,
/// or in the action that next writes one of `slots`.
pub(crate) fn copied_dialog(
    plan: &Plan,
    source: Option<usize>,
    mut slots: impl Iterator<Item = u64>,
    name: &str,
) -> Option<usize> {
    let copied = plan.facts.dialog_row_ids.borrow();
    if !plan.facts.mounted_refs || copied.is_empty() {
        return None;
    }
    let named = || (copied.iter()).filter_map(|(&site, id)| (id == name).then_some(site));
    // A child can run the action that opens its parent's dialog, so the state decides first.
    slots
        .find_map(|slot| named().find(|&site| bound_slot(plan, site) == Some(slot)))
        .or_else(|| {
            let copies = &component_copies(plan).ok()?.nodes;
            let own = copies.get(source?)?;
            // A footer can name its card's dialog. The source map lists callers nearest first.
            let mut component = own.component.as_str();
            let mut chain = own.chain.as_slice();
            loop {
                let mut matches = named().filter(|&site| {
                    copies
                        .get(site)
                        .is_some_and(|copy| copy.component == component && copy.chain == chain)
                });
                if let Some(site) = matches.next() {
                    return matches.next().is_none().then_some(site);
                }
                let (caller, rest) = chain.split_first()?;
                component = caller["component"].as_str()?;
                chain = rest;
            }
        })
}

/// A node of the component copy that wrote the dialog command at `at` in `ops`. That component can
/// be a parent of the one whose button runs the command.
pub(crate) fn command_author(
    plan: &Plan,
    action: Option<exact_plan::ActionsId>,
    ops: &[exact_plan::bytecode::Instruction],
    at: usize,
) -> Option<usize> {
    let place = (action?, plan.authored_place(action?, ops[at].pc));
    component_copies(plan).ok()?.commands.get(&place).copied()
}

/// The command at `at` in `ops`, for a dialog that shares its id with other copies.
pub(crate) fn copied_command(
    plan: &Plan,
    (name, args): (&str, &[String]),
    source: Option<usize>,
    action: Option<exact_plan::ActionsId>,
    ops: &[exact_plan::bytecode::Instruction],
    at: usize,
) -> Option<String> {
    let [argument] = args else { return None };
    if !matches!(name, "showModal" | "close")
        || !plan.facts.mounted_refs
        || plan.facts.dialog_row_ids.borrow().is_empty()
    {
        return None;
    }
    let target = serde_json::from_str::<String>(argument).ok()?;
    let writes = (ops[at..].iter())
        .filter(|i| i.op == Opcode::StoreSlot)
        .map(|i| i.args[0]);
    let author = command_author(plan, action, ops, at);
    let copy = copied_dialog(plan, author.or(source), writes, &target)?;
    let key = crate::commands::row_key(source.is_some());
    Some(format!(
        "browserCommands.push([mountedDialog,['{name}',{argument},{copy}],{key}]);"
    ))
}

/// The names that `commandfor` of `source` can have, each with the dialog it means there, as JSON
/// pairs. `text` is the only name of a constant `commandfor`. Another one can change to any name.
pub(crate) fn invoked_copies(
    plan: &Plan,
    source: usize,
    id: PropId,
    text: Option<&str>,
) -> Option<String> {
    if id != PropId::Commandfor {
        return None;
    }
    let names: BTreeSet<_> = match text {
        Some(text) => BTreeSet::from([text.to_owned()]),
        None => (plan.facts.dialog_row_ids.borrow().values().cloned()).collect(),
    };
    let copies: Vec<_> = (names.into_iter())
        .filter_map(|name| {
            let copy = copied_dialog(plan, Some(source), std::iter::empty(), &name)?;
            Some((name, copy))
        })
        .collect();
    (!copies.is_empty()).then(|| serde_json::to_string(&copies).unwrap())
}

pub(crate) struct DialogTarget {
    pub site: usize,
    pub scoped: bool,
}

pub(crate) fn command_target(
    plan: &Plan,
    source: Option<usize>,
    author: Option<usize>,
    name: &str,
    tag: &str,
    command: &str,
) -> Result<DialogTarget, String> {
    let subject = format!("browser Command {command} target {name:?}");
    let matches_tag = |site| has_tag(plan, site, tag);
    let non_dialog = || format!("{subject} must name a dialog. Give that id to a dialog.");
    let outside = || {
        format!("{subject} is outside the handler's dialog copy. \
            Write the action in the dialog's component. \
            Put the button in the row and the conditional arm that hold the dialog. \
            You can pass the action down to the wrapper as a prop. \
            To resolve references app-wide after the turn commits, set \"web_mounted_references\": true in app.json.")
    };
    let Some(source) =
        source.filter(|_| plan.idref_sources.is_some() || plan.facts.dialog_copies.get().is_some())
    else {
        let target = target_site(plan, None, name)?;
        if !matches_tag(target) {
            return Err(non_dialog());
        }
        if !arms(plan, target).is_empty() {
            return Err(outside());
        }
        return Ok(DialogTarget {
            site: target,
            scoped: false,
        });
    };
    let copies = &component_copies(plan)?.nodes;
    let sites = declarations(plan)
        .constants
        .get(name)
        .map_or(&[][..], Vec::as_slice);
    let same = |site, other| copies.get(site).is_some() && copies.get(site) == copies.get(other);
    // The id means a dialog of the component that wrote the command, and otherwise of the button's.
    let owner = author
        .filter(|&author| (sites.iter()).any(|&site| same(site, author) && matches_tag(site)))
        .unwrap_or(source);
    let own = |site| same(site, owner);
    if let Ok(site) = existing_target(plan, None, name) {
        if own(site) && matches_tag(site) && arms(plan, site).is_empty() {
            if !sites.is_empty() {
                unique_constant(plan, name)?;
            }
            return Ok(DialogTarget {
                site,
                scoped: false,
            });
        }
    }
    let mut dialogs = sites
        .iter()
        .copied()
        .filter(|&site| own(site) && matches_tag(site));
    if let Some(site) = dialogs.next() {
        if dialogs.next().is_some() {
            return Err(format!(
                "{subject} is declared by more than one dialog in this copy. {DUPLICATE_DIALOG_FIX}"
            ));
        }
        if arms(plan, site).is_empty() {
            // Standalone ids share one DOM namespace, including across component copies.
            target_site(plan, None, name)?;
            return Ok(DialogTarget {
                site,
                scoped: false,
            });
        }
        // A button can be deeper than the dialog, as in the rows of a list beside it.
        if arms(plan, source).starts_with(&arms(plan, site)) {
            if !repeated_site(plan, site) {
                if sites.iter().filter(|&&site| matches_tag(site)).count() > 1 {
                    return Err(format!("{subject} is shared by more than one dialog copy. Give each copy a distinct id."));
                }
                unique_constant(plan, name)?;
            }
            return Ok(DialogTarget { site, scoped: true });
        }
        return Err(outside());
    }
    if sites.iter().any(|&site| matches_tag(site)) {
        return Err(outside());
    }
    if !sites.is_empty() {
        return Err(non_dialog());
    }
    Err(format!(
        "{subject} needs a matching dialog. Declare a dialog with that constant id."
    ))
}

pub(crate) fn target_site(plan: &Plan, from: Option<usize>, name: &str) -> Result<usize, String> {
    let existing = existing_target(plan, from, name);
    if existing.is_ok() || from.is_some() || !declarations(plan).constants.contains_key(name) {
        return existing;
    }
    let site = unique_constant(plan, name)?;
    if conditional(plan, site) {
        return Err(conditional_target(name));
    }
    Ok(site)
}

fn panel_control(plan: &Plan, site: usize, id: PropId) -> bool {
    id == PropId::Popovertarget
        || id == PropId::Commandfor
            && literal(plan, site, PropId::Command)
                .is_some_and(|cmd| exact_core_plan::native_tables::is_popover_command(&cmd))
}

pub(super) fn reference_target(
    plan: &Plan,
    site: usize,
    id: PropId,
    name: &str,
) -> Result<usize, String> {
    if id == PropId::Commandfor
        && !panel_control(plan, site, id)
        && literal(plan, site, id).is_none()
    {
        let binding = binding(plan, site, id).ok_or("reference binding is absent")?;
        if text_constant(plan, site, binding.expr).is_some() {
            let target = unique_constant(plan, name)?;
            native_dialog_command(plan, site, target, name)?;
            return Ok(target);
        }
    }
    // A keyed template can match the name without naming the label in this call.
    let ids = declarations(plan);
    if let Some((target, names)) = ids.label_ids(plan, site, id) {
        ids.check_label(plan, target, names, name)?;
        return Ok(target);
    }
    existing_target(plan, Some(site), name)
}

/// Refuse a value with a space that an element in the same body has as its id: the reference would
/// read each word as an id and find nothing (<https://html.spec.whatwg.org/multipage/dom.html#the-id-attribute>).
pub(super) fn check_spaces(
    plan: &Plan,
    site: usize,
    id: PropId,
    attribute: &str,
    value: &str,
) -> Result<(), String> {
    if !value.contains(|c: char| c.is_ascii_whitespace()) {
        return Ok(());
    }
    let arm = plan.node(NodesId(site as u32)).arm;
    let code = |site, id| binding(plan, site, id).map(|b| plan.code(b.expr));
    let reference = code(site, id);
    let taken = reference.is_some()
        && (plan.nodes.iter().enumerate())
            .any(|(target, node)| node.arm == arm && code(target, PropId::Id) == reference);
    if !taken {
        return Ok(());
    }
    let fixed = value.split_ascii_whitespace().collect::<Vec<_>>().join("-");
    Err(format!(
        "id {value:?} contains a space, so `{attribute}` reads each word as an id; write the id without spaces, such as {fixed:?}"
    ))
}

pub(super) fn alert_id(plan: &Plan, site: usize) -> Result<String, String> {
    if let Some(text) = literal(plan, site, PropId::Id) {
        return Ok(text);
    }
    let Some(id) = binding(plan, site, PropId::Id) else {
        return Ok(format!("{ALERT_PREFIX}{site}"));
    };
    let name = text_constant(plan, site, id.expr)
        .ok_or("alert title id is not constant; give the title a constant id")?;
    unique_constant(plan, &name)?;
    if repeated_site(plan, site) {
        return Err(repeated_target(&name));
    }
    Ok(name)
}

#[allow(
    clippy::too_many_arguments,
    reason = "Shares the property printer's inputs."
)]
pub(super) fn expression(
    plan: &Plan,
    site: usize,
    id: PropId,
    value: &str,
    name: &str,
    printer: Printer,
    scope: &Scope,
    retained: impl FnOnce() -> Result<String, String>,
) -> Result<String, String> {
    if let Some(binding) = binding(plan, site, id) {
        // The values come in no useful order, so look at all of them before resolving any.
        let mut spaces = Ok(());
        let _ = crate::expr::finite(plan, binding.expr, scope, &mut |value| {
            if spaces.is_ok() {
                spaces = check_spaces(plan, site, id, name, value.text());
            }
            Ok(String::new())
        });
        spaces?;
    }
    if plan.facts.mounted_refs {
        let text = serde_json::from_str::<String>(value).ok();
        let copies = invoked_copies(plan, site, id, text.as_deref());
        let copy = copies.map_or_else(String::new, |copies| {
            format!(",'data-exact-copy':{}", quote(&copies))
        });
        return Ok(format!("'data-exact-ref-{name}':{value}{copy}"));
    }
    let resolve = |text: &str| -> Result<String, String> {
        if printer == Printer::Reference && text.split_ascii_whitespace().count() > 1 {
            return Err(format!("property {} needs one id", id.name()));
        }
        let mut values = Vec::new();
        for name in text.split_ascii_whitespace() {
            let target = reference_target(plan, site, id, name)?;
            values.push(if repeated_id(plan, target).is_some() {
                instance_id(plan, site, target, name)
            } else {
                quote(&field::published(plan, target, name))
            });
        }
        Ok(if values.is_empty() {
            "\"\"".into()
        } else {
            values.join("+' '+")
        })
    };

    let lowered = if let Ok(text) = serde_json::from_str::<String>(value) {
        resolve(&text)?
    } else {
        let binding = binding(plan, site, id).ok_or("reference binding is absent")?;
        if let Some(text) = (id == PropId::Commandfor)
            .then(|| text_constant(plan, site, binding.expr))
            .flatten()
        {
            resolve(&text)?
        } else if let Some((target, names)) = declarations(plan).label_ids(plan, site, id) {
            for name in names.keys() {
                declarations(plan).check_label(plan, target, names, name)?;
            }
            field::live(plan, target, retained()?)
        } else {
            match crate::expr::finite(plan, binding.expr, scope, &mut |v| resolve(v.text())) {
                Ok((value, _)) => value,
                Err(why) if why.starts_with("id reference ") || why.starts_with("property ") => {
                    return Err(why);
                }
                Err(_) => {
                    if panel_control(plan, site, id) {
                        let proof = plan.unselected();
                        let calls = plan
                            .node(NodesId(site as u32))
                            .arm
                            .and_then(Scope::id_calls(&proof));
                        if let Some(names) =
                            calls.and_then(|calls| call_texts(&proof, &calls, binding.expr))
                        {
                            for name in names.keys() {
                                if resolve(name)? != quote(name) {
                                    return Err(nonconstant());
                                }
                            }
                            return Ok(super::script_attribute(name, &retained()?));
                        }
                    }
                    let template =
                        keyed_template(plan, site, binding.expr).ok_or_else(nonconstant)?;
                    if id == PropId::AccessibilityControls
                        && tab_panel_reference(plan, site, &template)
                    {
                        retained()?
                    } else {
                        let target = declarations(plan).row_target(plan, site, &template)?;
                        field::live(plan, target, retained()?)
                    }
                }
            }
        }
    };
    Ok(super::script_attribute(name, &lowered))
}

#[test]
fn computed_ids_keep_all_choices_or_none_for_each_derive_mode() {
    let compiled = contract::compile(
        r#"component App:
  state left = false
  state custom = "other"
  derive label = left ? "west" : "east"
  view:
    column:
      text "Choice" id=label
      text "Open" id=(left ? "partial" : custom)
      for i in range(2) key=i:
        text "Row" id=`row-${i}-label`
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let ids = declarations(&plan);
    let &[choice, open, row] = ids.dynamic.as_slice() else {
        panic!("expected three computed IDs")
    };
    for cached in [false, true] {
        plan.facts.derive_cache.set(cached);
        assert!(possible_id(&plan, choice, "west"));
        assert!(possible_id(&plan, choice, "east"));
        assert!(!possible_id(&plan, open, "partial"));
        assert!(possible_id(&plan, row, "row-0-label"));
        assert!(!possible_id(&plan, row, "row-0"));
        let choices = plan.facts.id_lookups.choices.borrow();
        assert_eq!(choices.len(), if cached { 4 } else { 2 });
    }
}

#[test]
fn row_key_templates_follow_the_owner_of_each_alias() {
    let compiled = contract::compile(
        r#"type Row = { n: string }
component App:
  view:
    column:
      for item in ["a", "b"] key=item:
        let local = item
        let copy = local
        let label = "panel-" + copy
        text item id=("panel-" + local)
        text item id=label
        for child in ["x","y"] key=child:
          text child id=("parent-" + copy)
      for i in range(2) key=i:
        text "Row" id=`row-${i}-label`
      for row in [Row(n="a"),Row(n="b")] key=row.n:
        let field = row.n
        let record = row
        text "Name" id=`field-${field}`
        text "Record" id=`record-${record.n}`
        text "Other" id=`repeat-${field}-${field}`
      for name in ["a", "b"] key=(name == "a" ? "a" : "b"):
        let alias = name
        text name id=("choice-" + (alias == "a" ? "a" : "b"))
      for letter in ["a", "b"] key=letter.toLowerCase():
        let alias = letter
        text letter id=("lower-" + alias.toLowerCase())
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let ids = declarations(&plan);
    let templates = ids
        .dynamic
        .iter()
        .map(|&site| ids.template(site).map(|(p, s)| (p.as_str(), s.as_str())))
        .collect::<Vec<_>>();
    assert_eq!(
        templates,
        [
            Some(("panel-", "")),
            Some(("panel-", "")),
            None,
            Some(("row-", "-label")),
            Some(("field-", "")),
            Some(("record-", "")),
            None,
            Some(("choice-", "")),
            Some(("lower-", "")),
        ]
    );
}

#[test]
fn a_row_reference_can_use_an_alias_but_still_needs_one_target() {
    let manifest = r#"{"app":{"id":"dev.exact.rows","name":"Rows"}}"#;
    let source = r#"component App:
  state items = ["a", "b"]
  action flip:
    items = ["b", "a"]
  view:
    column:
      for item in items key=item:
        let local = item
        button item aria-controls=("panel-" + local) press=flip
        text item id=("panel-" + item)
"#;
    for development in [false, true] {
        let (_, result) = crate::tests::build_app(manifest, source, development);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let duplicate = format!("{source}        text item id=(\"panel-\" + local)\n");
        let (_, result) = crate::tests::build_app(manifest, &duplicate, development);
        assert!(
            result
                .findings
                .iter()
                .any(|d| d.message.contains("id reference")),
            "{:?}",
            result.findings
        );
    }
}
