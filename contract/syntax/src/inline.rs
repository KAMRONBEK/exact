//! Component inlining: uses become the used component's view, props become
//! the use's argument expressions, and names the child binds are renamed
//! apart so an argument expression from the parent can never be captured.
//!
//! Purely syntactic, so both type inference (which needs to see a handler's
//! real call site through a prop) and lowering run on the same expansion.
//!
//! Injects resolve at compile time, from the nearest provider or their own
//! default. Each `children` renders a fresh instance in the caller's scope,
//! plus the bindings the receiver lists under `slot`. The region around that
//! outlet owns the instance (LLP 1243.002 D4).

use crate::ast::{
    Action, Attr, Binding, Component, Expr, File, MutationDecl, Node, Param, ResourceDecl, Stmt,
    StmtMatchArm, TypeExpr,
};
use crate::notfound::{implicit_notfound, implicit_notfound_view, undrawn_notfound};
use crate::parser::SyntaxError;
use crate::scope::local_ids;
use crate::Nodes;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use use_node::Provided;

/// Resolve a prop in the current view scope, including component bindings.
pub fn visible_prop<'a>(c: &'a Component, name: &str, locals: &[&str]) -> Option<&'a Param> {
    if locals.contains(&name) || c.states.iter().chain(&c.derives).any(|b| b.name == name) {
        return None;
    }
    c.props.iter().find(|p| p.name == name)
}

mod ahead;
mod arms;
pub mod calls;
mod counts;
mod derives;
pub mod forget;
mod owned;
mod rename;
mod repeats;
#[cfg(test)]
mod repeats_tests;
pub mod routes;
#[cfg(test)]
mod routes_tests;
mod subst;
#[cfg(test)]
mod tests;
mod use_node;
pub mod visit_visible;
mod vnext;

pub use arms::settled;
use arms::{inline_when, Expansion, Places};
pub use derives::resolved_derives;
use owned::Gate;
pub use owned::{draws_window_rows, inlines_shared_calls, or_shared, Refusal, COPIES};
pub use rename::attribute_values;
pub(crate) use rename::map_attr_value;
use rename::map_positional;
pub(crate) use rename::rename_nodes;
pub(crate) use rename::renamed_values;
pub use subst::subst_values;
use subst::{renamed_locals, subst_expr, subst_stmts, Subst};
pub use vnext::{guard_name, is_popover};

fn err<T>(
    id: &'static str,
    message: impl Into<String>,
    span: crate::Span,
) -> Result<T, SyntaxError> {
    Err(SyntaxError {
        id,
        message: message.into(),
        span,
    })
}

/// A name use `n` gives a child's declaration. `#` cannot
/// appear in an authored identifier, so no author's name can collide with it.
pub fn lifted(name: &str, n: u32) -> String {
    format!("{name}#{n}")
}

/// The sources a child may read itself: the device's facts, which hold no
/// app data and open no request, the same for every instance.
pub const DEVICE_FACTS: &[&str] = &["exactViewport", "exactPage", "exactTime"];

/// Whether `r` reads a device fact, gated or not, as a child may declare.
pub fn device_fact(r: &ResourceDecl) -> bool {
    // A literal element id names the same mounted box in every use.
    let shared = (DEVICE_FACTS.contains(&r.source.as_str()) && r.args.is_empty())
        || match r.args.as_slice() {
            [Expr::Str(..)] => matches!(r.source.as_str(), "exactGeometry" | "exactNativeChain"),
            [Expr::Str(..), Expr::NamedArg(_, value, _)] => {
                r.source == "exactGeometry" && matches!(**value, Expr::Number(..))
            }
            _ => false,
        };
    shared && r.placeholder.is_none() && r.each.is_none() && r.pages.is_none()
}

/// Whether `r` reads an ungated device fact, which every instance shares.
/// A gated one is its instance's own: its gate reads the instance's props.
pub fn reads_device(r: &ResourceDecl) -> bool {
    device_fact(r) && r.gate.is_none()
}

/// The root's name for child `component`'s device-fact resource `name`:
/// one for every instance, as the answer is. `@` cannot appear in an
/// authored identifier.
pub fn hoisted(component: &str, name: &str) -> String {
    format!("{name}@{component}")
}

/// The root's view with every component use inlined.
pub fn inline(file: &File) -> Result<Vec<Node>, SyntaxError> {
    Ok(expand(file)?.root.view)
}

/// The expanded root (LLP 1017 P4c): its view inlined, plus the
/// `state`s and `action`s of every stateful child use, renamed apart with
/// the use's number, each owned by the instance it belongs to ([`Owner`]);
/// a child's `derive` is substituted at each read in this view. Lowering may
/// replace those reads with loads of one executable row per use.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Expanded {
    /// The root, with the children's declarations appended.
    pub root: Component,
    /// Keyed tasks with names substituted for analysis. Only their definitions emit timers.
    pub framed_tasks: Vec<crate::ast::Task>,
    /// Framed task callback invocations with their captured arguments and owner scope.
    pub framed_task_calls: Vec<(String, Vec<Expr>, Owner)>,
    /// Each route call's arm, instance and range in `framed_tasks`.
    pub visit_tasks: Vec<(Owner, u32, std::ops::Range<usize>)>,
    /// Inlined calls whose tasks must be retained on a definition before lowering.
    pub task_frames: BTreeMap<String, crate::Span>,
    /// The first call of `visitVisible()`.
    pub visit_visible: Option<crate::Span>,
    /// The first use of a component on an `outlet`'s page that runs its own tasks.
    pub page_task: Option<crate::Span>,
    /// Literal string arguments and the input types they read after substitution.
    pub string_inputs: BTreeMap<crate::Span, crate::Span>,
    /// At-read instance expressions available for sharing during lowering.
    pub thunks: Vec<Thunk>,
    /// For each of `root.states`, what owns it.
    pub owners: Vec<Owner>,
    /// Every component instantiation, in the order the inliner expanded
    /// them; entry 0 is the root (LLP 1035.005 D3). An element's
    /// `instance` and the two vectors below index it.
    pub instances: Vec<Instance>,
    /// Instance indices in a separately expanded shared body are local to that body.
    pub body_instances: BTreeMap<String, Vec<Instance>>,
    /// Enclosing instance index in `instances` for each retained `Node::Use` in `root.view`, in walk order.
    /// With [`Self::repeats`], the calls in nodes that places share are here once.
    pub use_parents: Vec<u32>,
    /// Same for retained `Node::Use`s inside each separately expanded shared body (indexes `body_instances[name]`).
    pub body_use_parents: BTreeMap<String, Vec<u32>>,
    /// For each of `root.states`, the instance whose component declared it
    /// (0 for the root's own; a lifted `name#N` names its child's).
    pub state_instances: Vec<u32>,
    /// For each of `root.actions`, the same.
    pub action_instances: Vec<u32>,
    /// Each curried argument a body call reads that is still, as substituted,
    /// at the span its calling use wrote (`Leaf(go=run("hello"))`), by the
    /// hidden capture parameter carrying it, with that use's owner.
    pub curried_args: BTreeMap<String, (Expr, Owner)>,
    /// Curried arguments omitted from at least one sibling's signature.
    /// A handler for that sibling can still supply their scope for inference.
    pub sibling_captures: BTreeMap<String, Expr>,
    /// Each region tag's declaring instance, for compile-time cost reports.
    pub region_instances: BTreeMap<u32, u32>,
    /// Each component-owned resource lifted into `root.resources` (LLP
    /// 1191 S4b), with the use that owns it.
    pub owned: Vec<OwnedRow>,
    /// Mutations with local pending and failure slots for each instance.
    pub instance_mutations: BTreeSet<String>,
    /// Each component-owned resource and mutation, by its root name: the
    /// region arm its use sits in (or none) and the instance that declares it.
    pub requests: BTreeMap<String, (Owner, u32)>,
    /// Resource and arm slot indices, with whether only initialization reads the slot.
    pub visit_inputs: Vec<(usize, usize, bool)>,
    /// Instance slots needed before boot settlement.
    pub early: BTreeSet<usize>,
    /// Components left unexpanded during frontend checking (`LLP 1243.002` D4 / Wave 4).
    /// The checks of the root still read each body once: one call of a component is
    /// expanded, or if it has a slot holds a copy of the body.
    /// Non-empty only when closed-interface components bypass full expansion to prevent
    /// $O(2^D)$ `slot` blowup or $O(U \cdot |C|)$ frontend work.
    pub unexpanded: BTreeSet<String>,
    /// The instance of each such copy, the last child of its call.
    pub bodies: BTreeSet<u32>,
    /// A literal argument rules out a nonempty arm that [`expand_pruned`] can omit.
    pub decided_arms: bool,
    /// An excluded arm can call a component directly or through a slot.
    pub excluded_calls: bool,
    /// A constant condition stands here whose taken arm [`expand_pruned`] can put in its place.
    pub folded_arms: bool,
    /// Every condition is kept and owns what its arms declare.
    pub owning_arms: bool,
    /// Whether it shares every retained call because inlining some makes it too large.
    /// Lowering then shares them too.
    pub too_large: bool,
    /// Whether the page passes the copy limit without the bodies that the checks add.
    pub certain: bool,
    /// Whether places share the nodes of a fill, with one set of names and instances. Lowering
    /// expands such a page again, because each place needs its own.
    pub repeats: bool,
    /// Whether the page has so many `thunks` that an expansion for the checks, which do not read
    /// them, has none.
    pub thunks_left_out: bool,
    /// For each instance, at how many places it stands. Those past its end stand at one.
    times: Vec<usize>,
}

impl Expanded {
    /// The size of the root for a record of [`crate::progress`].
    pub fn counts(&self) -> [(&'static str, usize); 3] {
        [
            ("nodes", Node::walk_once(&self.root.view).count()),
            ("instances", self.instances.len()),
            ("resources", self.root.resources.len()),
        ]
    }
}

/// A component-owned resource's row in the expanded root.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnedRow {
    /// Its root name (`got#3`).
    pub name: String,
    /// The component that declares it.
    pub component: String,
    /// The use that owns it.
    pub span: crate::Span,
    /// What shows that use, in the root's scope (the conjunction of the
    /// `if` arms around it); `None` outside every region.
    pub shown: Option<Expr>,
}

/// One instance expression. Source expansion keeps substitution; lowering
/// may replace its occurrences with a load of one executable row.
#[derive(Debug, Clone, PartialEq)]
pub struct Thunk {
    /// A name outside the authored namespace.
    pub name: String,
    /// The resolved expression in the use site's scope.
    pub expr: Expr,
    /// The instance frame in which the expression is evaluated.
    pub owner: Owner,
    /// The declaring component use in the source map.
    pub instance: u32,
    /// The declaration or argument's source span.
    pub span: crate::Span,
}

/// A child slot initializes once in the scope of its owner, after
/// settlement unless a resource needs it earlier (LLP 1191 S4b).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// The root's own `state`: initialized at boot, before settlement.
    Root,
    /// A root slot for a child outside every region or one with a task.
    /// The timer runs outside arm frames, so its state survives hiding.
    Instance,
    /// A child used inside a region: arm `arm` of the region tagged `tag`
    /// (a `for` row is arm 0; an `if`'s then/else and a `match`'s
    /// some/none are arms 0 and 1) owns it, one value per arm instance.
    Arm {
        /// The innermost enclosing region's tag.
        tag: u32,
        /// Which of its arms.
        arm: u8,
    },
}

/// One component instantiation the inliner expanded (LLP 1035.005 D3):
/// which component, which instantiation's view holds the use, and where the
/// use is written there. The development map walks `parent` to render a
/// node's chain (`Bubble ← Messages app.contract:459`); refusal diagnostics
/// also trace supplied actions through it. None of it reaches the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instance {
    /// The component instantiated.
    pub component: String,
    /// The instance whose view holds the use; `None` for the root.
    pub parent: Option<u32>,
    /// The call in the parent's view, which names the same use in two expansions of a file.
    pub call: crate::Span,
    /// The call, when caller locations are requested.
    pub span: Option<crate::Span>,
}

impl Expanded {
    /// Each expanded action name and the instance that declared it, including the root.
    pub fn component_actions(&self) -> impl Iterator<Item = (&Instance, &str)> {
        self.root
            .actions
            .iter()
            .zip(&self.action_instances)
            .map(|(action, &instance)| (&self.instances[instance as usize], action.name.as_str()))
    }
}

pub use vnext::CallChainInterner;

/// Expand the file's root: inline every use and lift every child's own
/// declarations into it, every action call expanded (LLP 1089).
pub fn expand(file: &File) -> Result<Expanded, SyntaxError> {
    first(expand_all(file, false))
}

/// Expand with development source provenance for the mapped compiler entry.
pub fn expand_mapped(file: &File) -> Result<Expanded, SyntaxError> {
    first(expand_all(file, true))
}

fn first((expanded, mut errors): (Expanded, Vec<SyntaxError>)) -> Result<Expanded, SyntaxError> {
    if errors.is_empty() {
        Ok(expanded)
    } else {
        Err(errors.swap_remove(0))
    }
}

/// Expand a verification program with its declaration identities and no caller locations.
pub fn expand_for_verification(file: &File) -> Result<Expanded, SyntaxError> {
    first(expand_hygienic(file, (false, Expansion::Full(Places::Own))))
}

/// Expand, recording every use that cannot be expanded and going on: a use
/// of an unknown component (or one nested too deeply) is left out, and a
/// prop, provider, or derive it lacks reads as `?`, so what depends on it is
/// a consequence the checker does not repeat. The expansion is complete only
/// when no error is returned; a file without a component returns an empty
/// expansion and a refusal. Instance ownership is preserved for lowering.
pub fn expand_all(file: &File, _mapped: bool) -> (Expanded, Vec<SyntaxError>) {
    expand_hygienic(file, (true, Expansion::Full(Places::Own)))
}

fn expand_hygienic(file: &File, flags: (bool, Expansion)) -> (Expanded, Vec<SyntaxError>) {
    let (mut expanded, errors) = expand_with_sites(file, flags, None);
    hygiene(&mut expanded, file);
    (expanded, errors)
}

/// [`expand_all`] before [`hygiene`]: what the type pass checks, so a
/// caller's own names are still the author's when a `let` is refused.
pub fn expand_checked(file: &File, _mapped: bool) -> (Expanded, Vec<SyntaxError>) {
    expand_with_sites(file, (true, Expansion::Full(Places::Own)), None)
}

/// [`expand_checked`] as the checks read it. With `repeats`, a fill that its component draws at
/// several places is expanded once ([`Expanded::repeats`]). Closed-interface components in
/// `unexpanded` stay uninlined so
/// frontend checking never pays $O(2^D)$ `slot` blowup or $O(U \cdot |C|)$ expansion cost
/// (`LLP 1243.002` D4 / Wave 4).
pub fn expand_checked_selective(
    file: &File,
    capture_callers: bool,
    unexpanded: &BTreeSet<String>,
    repeats: bool,
) -> (Expanded, Vec<SyntaxError>) {
    let compiled = (!unexpanded.is_empty()).then_some(unexpanded);
    let places = Places::checked(repeats);
    let checked = |bodies| (capture_callers, Expansion::Checked { bodies, places });
    let (mut expanded, mut errors) = expand_with_sites(file, checked(true), compiled);
    // The shown bodies can pass a limit that the page itself keeps.
    let limit = |e: &SyntaxError| e.id.starts_with("syntax-inline-");
    if compiled.is_some() && !expanded.certain && errors.iter().any(limit) {
        (expanded, errors) = expand_with_sites(file, checked(false), compiled);
    }
    expanded.unexpanded = unexpanded.clone();
    (expanded, errors)
}

/// Expand with ownership identities but without retaining component caller spans.
pub fn expand_checked_for_verification(file: &File) -> (Expanded, Vec<SyntaxError>) {
    expand_with_sites(file, (false, Expansion::Full(Places::Own)), None)
}

/// [`expand_all`] with every typed prop's and inject's argument ascribed
/// its declared type ([`Expr::Typed`]), so the expansion alone says what
/// each use was checked against: what `contract lean` embeds, for the
/// semantics' checker to judge. The plan compiler expands without it.
/// Its calls are renamed apart as the plan's are ([`hygiene`]).
pub fn expand_typed(file: &File) -> (Expanded, Vec<SyntaxError>) {
    expand_hygienic(file, (true, Expansion::Typed))
}

/// Expand for publication without the arms that constant conditions exclude, and keep the calls
/// that the `checked` expansion left unexpanded. With `repeats`, places can share the nodes of a
/// fill ([`Expanded::repeats`]).
pub fn expand_pruned(
    file: &File,
    capture_callers: bool,
    checked: &Expanded,
    repeats: bool,
) -> (Expanded, Vec<SyntaxError>) {
    let kept = &checked.unexpanded;
    let compiled = (!kept.is_empty()).then_some(kept);
    let (owning, places) = (false, Places::checked(repeats));
    let flags = (capture_callers, Expansion::Pruned { owning, places });
    let (mut expanded, errors) = expand_with_sites(file, flags, compiled);
    hygiene(&mut expanded, file);
    expanded.unexpanded = kept.clone();
    (expanded, errors)
}

/// Filter calls by name, span, whether the nearest element is a popover, and the enclosing
/// instance ancestry (`(instances, parent_instance)`). An inlined helper can put one call
/// in both clean and tainted contexts.
pub type KeepSite<'a> = dyn Fn(&str, crate::Span, bool, &[Instance], u32) -> bool + 'a;

/// Retain calls to `compiled` components that pass the site filter and inline
/// the rest (LLP 1243.002 D4). As in the `checked` expansion, keep the arms
/// [`expand_pruned`] omits in the root and in shared component bodies, and
/// share every retained call.
pub fn expand_selective_sites(
    file: &File,
    compiled: &BTreeSet<String>,
    sites: Option<&KeepSite<'_>>,
    capture_callers: bool,
    checked: &Expanded,
) -> (Expanded, Vec<Component>, Vec<SyntaxError>) {
    expand_selective_sites_with_guards(
        file,
        compiled,
        sites,
        capture_callers,
        checked,
        &BTreeMap::new(),
        false,
    )
}

/// [`expand_selective_sites`], where every retained call of a component in `dead_empty_guards`
/// passes `""` or `false` for the props named there. The arms that need more leave its body.
/// With `repeats`, places can share the nodes of a fill ([`Expanded::repeats`]), here also those in
/// a shared body.
pub fn expand_selective_sites_with_guards(
    file: &File,
    compiled: &BTreeSet<String>,
    sites: Option<&KeepSite<'_>>,
    capture_callers: bool,
    checked: &Expanded,
    dead_empty_guards: &BTreeMap<String, BTreeSet<String>>,
    repeats: bool,
) -> (Expanded, Vec<Component>, Vec<SyntaxError>) {
    let (called, mut errors) = calls::expand_file(file);
    let mut called = called.into_owned();
    if checked.too_large {
        called.names.vnext_mut().share_all_calls = true;
    }
    let places = if repeats { Places::Shared } else { Places::Own };
    let mode = match (checked.decided_arms, checked.owning_arms) {
        (true, true) => Expansion::Full(places),
        (_, owning) => Expansion::Pruned { owning, places },
    };
    let flags = (capture_callers, mode);
    // Inlining a prepared body would substitute caller actions into nested defaults.
    let (mut expanded, root_errors) =
        owned::expand_prepared(&called, flags, Some(compiled), sites, Root::App);
    if !dead_empty_guards.is_empty() {
        for c in called.components.iter_mut().skip(1) {
            if compiled.contains(&c.name) {
                if let Some(props) = dead_empty_guards.get(&c.name) {
                    let visible = props
                        .iter()
                        .filter(|p| visible_prop(c, p, &[]).is_some())
                        .cloned()
                        .collect();
                    vnext::prune_empty_guard_arms(&mut c.view, &visible);
                }
            }
        }
    }
    let (body_instances, body_use_parents, body_repeats, body_errors) =
        vnext::inline_non_compiled_body_uses(&mut called, compiled, sites, flags);
    expanded.repeats |= body_repeats;
    let records = record_constructors(&called);
    let declarations: BTreeMap<_, _> = file
        .components
        .iter()
        .skip(1)
        .filter(|c| compiled.contains(&c.name))
        .map(|c| (c.name.as_str(), c))
        .collect();
    let discarded = use_node::discarded_slots(file);
    let keyed = called.vnext().is_some_and(|v| v.keep_keyed_calls);
    for c in called.components.iter_mut().skip(1) {
        if compiled.contains(&c.name) {
            // A style can cross the frame of a keyed call. Rename the view's names apart, as in
            // the expanded root, so that it cannot read another value of the same name.
            if keyed && !body_instances.contains_key(&c.name) {
                c.view = rename_nodes(&c.view, &BTreeMap::new(), 0, &discarded);
            }
            calls::hygiene(&mut c.actions, &records);
            drop_undrawn_fills(&mut c.view, &discarded);
            ascribe_use_args(&mut c.view, file, &declarations);
        }
    }
    expanded.body_instances = body_instances;
    expanded.body_use_parents = body_use_parents;
    ascribe_use_args(&mut expanded.root.view, file, &declarations);
    calls::hygiene(&mut expanded.root.actions, &records);
    errors.extend(body_errors);
    errors.extend(root_errors);
    (expanded, called.components, errors)
}

/// A kept body can stay as written. A call in it to a component that draws no `children` needs no
/// fill, as in the expanded root: no host would mount the fill's nodes or its handlers.
fn drop_undrawn_fills(nodes: &mut [Node], discarded: &BTreeSet<String>) {
    Nodes::change_once(nodes, &mut |node| {
        if let Node::Use { name, children, .. } = node {
            if discarded.contains(name) {
                *children = Nodes::new();
            }
        }
    });
}

fn ascribe_use_args(nodes: &mut [Node], file: &File, declarations: &BTreeMap<&str, &Component>) {
    Nodes::change_once(nodes, &mut |node| {
        if let Node::Use { name, args, .. } = node {
            if let Some(c) = declarations.get(name.as_str()) {
                use_node::fill_prop_defaults(file, c, args);
                for arg in args {
                    let prop = c.props.iter().find(|p| p.name == arg.name);
                    let Some(ty) = prop.and_then(|p| p.ty.as_ref()) else {
                        continue;
                    };
                    let defaulted = file.prop_default(name, &arg.name).is_some();
                    if !is_action(ty)
                        && !matches!(arg.value, Expr::Typed(..))
                        && (defaulted || untyped_leaf(&arg.value) || ty.contains_enum())
                    {
                        let span = arg.value.span();
                        let v = std::mem::replace(&mut arg.value, Expr::None(span));
                        arg.value = ascribe_input(v, ty, defaulted);
                    }
                }
            }
        }
    });
}

/// Keep matching scalar literals visible to lowering.
fn ascribe_input(value: Expr, ty: &TypeExpr, defaulted: bool) -> Expr {
    if defaulted && value.all_results(&mut |e| e.is_literal_of(ty)) {
        return value;
    }
    let span = value.span();
    Expr::Typed(Box::new(value), ty.clone(), span)
}

/// Rename apart the parameters and binders of every action that calls
/// another ([`calls::hygiene`]): the last step of [`expand_all`].
pub fn hygiene(expanded: &mut Expanded, file: &File) {
    calls::hygiene(&mut expanded.root.actions, &record_constructors(file));
}

/// Shape names that can head a constructor (LLP 1035.005.000 D3).
fn record_constructors(file: &File) -> BTreeSet<String> {
    file.shapes
        .iter()
        .map(|shape| &shape.name)
        .filter(|name| !file.fns.iter().any(|f| &f.name == *name))
        .cloned()
        .collect()
}

/// Whether `e` holds a `none` or a `[]` outside an [`Expr::Typed`]: a leaf
/// whose element type only a declaration can say.
fn untyped_leaf(e: &Expr) -> bool {
    match e {
        Expr::None(_) => true,
        Expr::List(items, _) if items.is_empty() => true,
        Expr::Typed(..) | Expr::Arrow { .. } => false,
        _ => e.operands().any(untyped_leaf),
    }
}

/// `action`: a prop that names an action, never a value.
pub(crate) fn is_action(ty: &TypeExpr) -> bool {
    matches!(ty, TypeExpr::Action(..)) || matches!(ty, TypeExpr::Named(name, _) if name == "action")
}

/// Whether a prop of type `ty` takes an action: a file can name a shape `action`.
pub(crate) fn is_callback(ty: &TypeExpr, shapes: &[crate::ast::ShapeDecl]) -> bool {
    matches!(ty, TypeExpr::Action(Some(_), _))
        || is_action(ty) && !shapes.iter().any(|s| s.name == "action")
}

/// The stand-in for a value a refused use could not supply.
fn absent(span: crate::Span) -> Expr {
    Expr::Ident("?".into(), span)
}

fn expand_with_sites(
    file: &File,
    flags: (bool, Expansion),
    compiled: Option<&BTreeSet<String>>,
) -> (Expanded, Vec<SyntaxError>) {
    // Same-component calls first, each in its own component's scope (LLP
    // 1089 D7): lifting then substitutes caller and callee alike.
    let (called, mut called_errors) = calls::expand_file(file);
    let (expanded, mut errors) = owned::expand_prepared(&called, flags, compiled, None, Root::App);
    called_errors.append(&mut errors);
    (expanded, called_errors)
}

/// What an expansion starts from.
#[derive(Clone, Copy)]
enum Root<'a> {
    App,
    /// The body of a shared component, in a page with this router.
    Body(Option<&'a str>),
}

/// The name of the page's router in a shared body that gives `router` another meaning. No
/// component can declare it, and file data moved into another scope is named `{router}@`.
pub fn page_router(router: &str) -> String {
    format!("{router}@page")
}

/// One expansion, which also inlines the retained calls at `unshared`. Returns the calls
/// it retained that should be inlined ([`Ctx::check_fill`]), or `None` when it stopped at
/// [`owned::MAX_SITES`].
fn expand_once<'a>(
    file: &'a File,
    (capture_callers, mode): (bool, Expansion),
    compiled: Option<&'a BTreeSet<String>>,
    compiled_sites: Option<&'a KeepSite<'a>>,
    root_kind: Root<'a>,
    unshared: &'a BTreeSet<crate::Span>,
) -> (Expanded, Vec<SyntaxError>, Option<BTreeSet<crate::Span>>) {
    let Some(source) = file.components.first() else {
        return (
            Expanded::default(),
            vec![SyntaxError {
                id: "analyze-no-component",
                message: "a file needs a component".into(),
                span: crate::Span::point(1, 1),
            }],
            Some(BTreeSet::new()),
        );
    };
    // Expansion replaces the view; retain only the root declarations here.
    let mut root = Component {
        name: source.name.clone(),
        props: source.props.clone(),
        binding: source.binding.clone(),
        injects: source.injects.clone(),
        provides: source.provides.clone(),
        slot: source.slot,
        unnamed_slot: source.unnamed_slot,
        exposes: source.exposes.clone(),
        states: source.states.clone(),
        persist: source.persist.clone(),
        derives: source.derives.clone(),
        resources: source.resources.clone(),
        mutations: source.mutations.clone(),
        actions: source.actions.clone(),
        tasks: source.tasks.clone(),
        sequences: source.sequences.clone(),
        tools: source.tools.clone(),
        requires: source.requires.clone(),
        properties: source.properties.clone(),
        view: Vec::new(),
        params: source.params.clone(),
        anatomy: source.anatomy.clone(),
        members: Default::default(),
        span: source.span,
    };
    let app_root = matches!(root_kind, Root::App);
    let visit_visible = file.components.iter().find_map(visit_visible::asked);
    // Only the app owns the device facts shared by all instances.
    if app_root {
        for c in file.components.iter().skip(1) {
            for r in c.resources.iter().filter(|r| reads_device(r)) {
                root.resources.push(ResourceDecl {
                    name: hoisted(&c.name, &r.name),
                    ..r.clone()
                });
            }
        }
    }
    // The router precedes authored initializers. Type checking supplies its type,
    // and launch replaces the placeholder with the initial URL (LLP 1038 D3).
    if let Some(routes) = &file.routes {
        root.states.insert(
            0,
            Binding {
                name: routes.slot.clone(),
                expr: Expr::None(routes.span),
                span: routes.span,
            },
        );
        if routes::has_settled_route_guards(file) {
            root.states.insert(
                1,
                Binding {
                    name: routes::ROUTE_HOLD_SLOT.into(),
                    expr: Expr::Bool(false, routes.span),
                    span: routes.span,
                },
            );
        }
        if visit_visible.is_some() {
            root.states.push(visit_visible::state(routes.span));
        }
    }
    let mut counter = 0u32;
    let records = record_constructors(file);
    let discarded_slots = use_node::discarded_slots(file);
    let mut component_index: HashMap<&str, usize> = HashMap::with_capacity(file.components.len());
    for (idx, c) in file.components.iter().enumerate() {
        component_index.entry(c.name.as_str()).or_insert(idx);
    }
    // The implicit not-found screen wraps the expanded outlet (LLP 1116.009 D2).
    let outlet_view = routes::expand_outlets(file, &source.view);
    let view_after_outlet = outlet_view.as_deref().unwrap_or(&source.view);
    let screen = (implicit_notfound(file) || undrawn_notfound(file, view_after_outlet))
        .then(|| {
            let routes = file.routes.as_ref()?;
            implicit_notfound_view(routes, view_after_outlet)
        })
        .flatten();
    let source_view = screen.as_deref().unwrap_or(view_after_outlet);
    let renamed = rename_nodes(source_view, &BTreeMap::new(), 0, &discarded_slots);
    let mut ctx = Ctx {
        file,
        view: &renamed,
        certain: false,
        string_inputs: BTreeMap::new(),
        clock_readers: std::cell::OnceCell::new(),
        hidden_data: std::cell::OnceCell::new(),
        app_root,
        hidden_router: match root_kind {
            Root::Body(router) => router.filter(|name| source.declares(name)),
            Root::App => None,
        },
        component_index,
        resolved_derives_cache: HashMap::new(),
        placed_views: HashMap::new(),
        records: &records,
        discarded_slots: &discarded_slots,
        counter: &mut counter,
        depth: 0,
        path: vec![source.name.clone()],
        site_depth: 0,
        provides: Vec::new(),
        fill: None,
        arms: Vec::new(),
        gates: Vec::new(),
        slot_keys: Vec::new(),
        row: None,
        row_blocked: false,
        virtual_panel: false,
        binders: Vec::new(),
        lets: Vec::new(),
        first_root: true,
        declared_router: routes::declared_router(file).map(|r| r.slot.as_str()),
        tabs: false,
        next_tag: 1,
        region_instances: BTreeMap::new(),
        thunks: Vec::new(),
        extra_states: Vec::new(),
        extra_actions: Vec::new(),
        curried_args: BTreeMap::new(),
        sibling_captures: BTreeMap::new(),
        extra_resources: Vec::new(),
        extra_mutations: Vec::new(),
        extra_tasks: Vec::new(),
        framed_tasks: Vec::new(),
        framed_task_calls: Vec::new(),
        visit_tasks: Vec::new(),
        task_frames: BTreeMap::new(),
        owned: Vec::new(),
        instance_mutations: BTreeSet::new(),
        requests: BTreeMap::new(),
        visits: BTreeMap::new(),
        route_entry: None,
        visit_visible,
        page_task: None,
        instance: 0,
        use_parents: Vec::new(),
        capture_callers,
        mode,
        decided_arms: false,
        excluded_calls: false,
        folded_arms: false,
        compiled,
        compiled_sites,
        unshared,
        shown: BTreeSet::new(),
        copied: false,
        bodies: BTreeSet::new(),
        misplaced: BTreeSet::new(),
        parted_slots: std::cell::OnceCell::new(),
        sites: 0,
        count_at: usize::MAX,
        copies: owned::Copies::default(),
        drawing: Vec::new(),
        times: Vec::new(),
        repeated: 0,
        repeats: false,
        thunks_left_out: false,
        popover_child: false,
        in_element: false,
        reach: std::cell::OnceCell::new(),
        errors: routes::restoration_errors(file),
        missing_injects: HashMap::new(),
        instances: vec![Instance {
            component: source.name.clone(),
            parent: None,
            call: source.span,
            span: None,
        }],
    };
    ctx.begin_counts();
    let defaults = vnext::root_defaults(app_root, &mut root, &mut ctx);
    let default_names = defaults.keys().cloned().collect();
    let mut subst = Subst::new(&defaults, &records).with_value_only(&default_names);
    use_node::root_providers(&mut ctx, &mut subst, app_root);
    root.view = inline_nodes(&renamed, &mut subst, &mut ctx);
    ctx.end_counts();
    let misplaced = (!ctx.too_many_sites()).then(|| std::mem::take(&mut ctx.misplaced));
    let mut owners = vec![Owner::Root; root.states.len()];
    let mut state_instances = vec![0; root.states.len()];
    for (b, owner, instance) in ctx.extra_states {
        root.states.push(b);
        owners.push(owner);
        state_instances.push(instance);
    }
    let mut action_instances = vec![0; root.actions.len()];
    for (a, instance) in ctx.extra_actions {
        root.actions.push(a);
        action_instances.push(instance);
    }
    root.resources.extend(ctx.extra_resources);
    root.mutations.extend(ctx.extra_mutations);
    calls::resolve(
        &mut root.actions,
        &records,
        file,
        &mut ctx.curried_args,
        &mut ctx.errors,
    );
    root.tasks.extend(ctx.extra_tasks);
    owned::check_task_actions(&root, &owners, &ctx.requests, &mut ctx.errors);
    let early = owned::early_states(&root, &owners, &ctx.owned, &mut ctx.errors);
    for action in &root.actions {
        routes::shared_refreshes(&action.body, &root.resources, &ctx.visits, &mut ctx.errors);
    }
    let visit_inputs = routes::visit_inputs(&root, &owners, &ctx.visits, &mut ctx.errors);
    let errors = ctx.errors;
    let expanded = Expanded {
        root,
        framed_tasks: ctx.framed_tasks,
        framed_task_calls: ctx.framed_task_calls,
        visit_tasks: ctx.visit_tasks,
        task_frames: ctx.task_frames,
        visit_visible: ctx.visit_visible,
        page_task: ctx.page_task,
        string_inputs: ctx
            .string_inputs
            .into_iter()
            .map(|(literal, ty)| (literal, ty.span()))
            .collect(),
        thunks: ctx.thunks,
        owners,
        instances: ctx.instances,
        body_instances: BTreeMap::new(),
        use_parents: ctx.use_parents,
        body_use_parents: BTreeMap::new(),
        region_instances: ctx.region_instances,
        state_instances,
        action_instances,
        curried_args: ctx.curried_args,
        sibling_captures: ctx.sibling_captures,
        owned: ctx.owned,
        instance_mutations: ctx.instance_mutations,
        requests: ctx.requests,
        visit_inputs,
        early,
        unexpanded: BTreeSet::new(),
        bodies: ctx.bodies,
        decided_arms: ctx.decided_arms,
        excluded_calls: ctx.excluded_calls,
        folded_arms: ctx.folded_arms,
        owning_arms: mode.owning(),
        too_large: false,
        certain: ctx.certain,
        repeats: ctx.repeats,
        thunks_left_out: ctx.thunks_left_out,
        times: ctx.times,
    };
    (expanded, errors, misplaced)
}

/// What inlining carries down the tree besides the substitution.
struct Ctx<'a> {
    string_inputs: BTreeMap<crate::Span, &'a TypeExpr>,
    clock_readers: std::cell::OnceCell<BTreeSet<use_node::Reader<'a>>>,
    hidden_data: std::cell::OnceCell<Vec<&'a str>>,
    /// Whether this expands the app, whose providers are all known, or one shared body.
    app_root: bool,
    /// The router's name, when the shared body being expanded declares it.
    hidden_router: Option<&'a str>,
    file: &'a File,
    /// The view that this expands.
    view: &'a [Node],
    /// See [`Expanded::certain`].
    certain: bool,
    /// First-declared component index by name for O(1) lookups during inlining.
    component_index: HashMap<&'a str, usize>,
    /// Per-component cached resolved derives so repeated uses don't re-resolve them.
    placed_views: HashMap<usize, use_node::PlacedView<'a>>,
    resolved_derives_cache: HashMap<&'a str, Rc<Vec<(&'a Binding, Expr)>>>,
    /// The file's record constructors (`record_constructors`).
    records: &'a BTreeSet<String>,
    /// Slot components whose views cannot reach their supplied fill.
    discarded_slots: &'a BTreeSet<String>,
    counter: &'a mut u32,
    depth: u32,
    /// The components whose views are being inlined, outermost first: a use
    /// of one of them is recursion, which never terminates.
    path: Vec<String>,
    /// Emitted view/region sites above the node being expanded. A component
    /// use and a slot's `children` are replaced, so neither consumes a site.
    site_depth: usize,
    /// Provided bindings in force, outermost component first, each already
    /// substituted into the scope of the component that provides it.
    provides: Vec<Provided>,
    /// What fills `children` here: `Some` inside a slot view that can render
    /// the supplied nodes, `None` elsewhere.
    fill: Option<Rc<Fill>>,
    /// Keys of rows in slot receivers, in the receivers' substituted scopes.
    slot_keys: Vec<Expr>,
    /// The region arms enclosing the current site, outermost first.
    arms: Vec<Owner>,
    /// One gate per enclosing arm, in the same order as `arms`.
    gates: Vec<Gate>,
    /// A single enclosing loop can supply a keyed request's list and key.
    row: Option<Box<owned::Row>>,
    /// An enclosing list can omit a row while its key is still present.
    row_blocked: bool,
    /// A virtualized panel has no synthetic arm to mark its lifetime.
    virtual_panel: bool,
    /// Names bound by enclosing view arms and local declarations.
    binders: Vec<String>,
    /// The view `let`s around the current site, with their values.
    lets: Vec<(String, Expr)>,
    /// The first emitted element or region consumes the app's root position.
    first_root: bool,
    declared_router: Option<&'a str>,
    /// Whether the current site lies between a navigation root and its
    /// routes, where a `tabpanel` is a tab built when first selected.
    tabs: bool,
    /// The next region tag.
    next_tag: u32,
    region_instances: BTreeMap<u32, u32>,
    /// The children's `state`s lifted into the root, with their owners and
    /// the instance that declared them.
    extra_states: Vec<(Binding, Owner, u32)>,
    thunks: Vec<Thunk>,
    /// The children's `action`s lifted into the root, with their instance.
    extra_actions: Vec<(Action, u32)>,
    curried_args: BTreeMap<String, (Expr, Owner)>,
    sibling_captures: BTreeMap<String, Expr>,
    /// Visit-keyed route-component `resource`s, and the component-owned
    /// ones (`owned`), lifted into the root.
    extra_resources: Vec<ResourceDecl>,
    /// Component-owned `mutation`s lifted into the root (`owned`).
    extra_mutations: Vec<MutationDecl>,
    /// Component-owned `task`s lifted into the root (`owned::lift_tasks`).
    extra_tasks: Vec<crate::ast::Task>,
    framed_tasks: Vec<crate::ast::Task>,
    framed_task_calls: Vec<(String, Vec<Expr>, Owner)>,
    visit_tasks: Vec<(Owner, u32, std::ops::Range<usize>)>,
    task_frames: BTreeMap<String, crate::Span>,
    /// The component-owned resources among `extra_resources`.
    owned: Vec<OwnedRow>,
    /// `Expanded::requests`.
    instance_mutations: BTreeSet<String>,
    requests: BTreeMap<String, (Owner, u32)>,
    visits: BTreeMap<String, (Owner, String)>,
    route_entry: Option<RouteVisit>,
    /// The first call of `visitVisible()`.
    visit_visible: Option<crate::Span>,
    page_task: Option<crate::Span>,
    /// The instantiation whose view is being inlined: 0 at the root.
    instance: u32,
    /// Enclosing `ctx.instance` recorded in walk order for each retained `Node::Use`.
    use_parents: Vec<u32>,
    capture_callers: bool,
    mode: Expansion,
    decided_arms: bool,
    excluded_calls: bool,
    folded_arms: bool,
    /// Components kept as `Node::Use` for compiled-once lowering.
    compiled: Option<&'a BTreeSet<String>>,
    compiled_sites: Option<&'a KeepSite<'a>>,
    /// Calls to inline although their component is in `compiled`.
    unshared: &'a BTreeSet<crate::Span>,
    /// Components with a body here for [`Expansion::Checked`].
    shown: BTreeSet<&'a str>,
    /// Whether the next call is expanded for a copy of its body ([`Fill::unknown`]).
    copied: bool,
    /// See [`Expanded::bodies`].
    bodies: BTreeSet<u32>,
    /// Retained calls to inline ([`Ctx::check_fill`]).
    misplaced: BTreeSet<crate::Span>,
    parted_slots: std::cell::OnceCell<BTreeSet<&'a str>>,
    /// How many sites the expansion has so far.
    sites: usize,
    /// The number of sites at which the next [`Ctx::count`] is due.
    count_at: usize,
    copies: owned::Copies,
    /// The draws around the current site that a later one can repeat, outermost first.
    drawing: Vec<repeats::Drawing>,
    /// See [`Expanded::times`]. Instances past its end stand once.
    times: Vec<usize>,
    /// How many of `sites` hold the nodes of earlier ones.
    repeated: usize,
    /// See [`Expanded::repeats`].
    repeats: bool,
    /// See [`Expanded::thunks_left_out`].
    thunks_left_out: bool,
    popover_child: bool,
    /// Whether the current site is a child of an element of the same component and region arm.
    in_element: bool,
    reach: std::cell::OnceCell<arms::Reach<'a>>,
    /// Every instantiation so far, the root first (LLP 1035.005 D3).
    instances: Vec<Instance>,
    /// A shared call site can lack different providers on different visits.
    /// Keep the first error's position and the union of missing declaration indices.
    missing_injects: HashMap<(crate::Span, &'a str), (usize, BTreeSet<usize>)>,
    /// Uses that could not be expanded, in the order met.
    errors: Vec<SyntaxError>,
}

/// The outlet arm and the component that contains it. A subsection at the
/// same region depth mounts once for the whole life of each matching visit.
struct RouteVisit {
    /// The routes that share the arm.
    routes: Vec<String>,
    entry: String,
    parent_instance: u32,
    depth: usize,
}

/// A slot fill expands at each yield in its caller's scope. Each copy
/// inherits the arm around that yield, including its state lifetime.
struct Fill {
    /// Whether `children` stays as written, in the copy of a body that a kept call holds.
    unknown: bool,
    local_ids: bool,
    /// What each slot drew first, when its component can draw it again.
    draws: Option<repeats::Draws>,
    nodes: Vec<Node>,
    named: BTreeMap<String, Vec<Node>>,
    subst: BTreeMap<String, Expr>,
    resources: subst::Resources,
    value_only: BTreeSet<String>,
    /// The caller's providers remain below the callee's on the stack.
    provider_depth: usize,
    exposes: Vec<Provided>,
    outer: Option<Rc<Fill>>,
    instance: u32,
    /// The use site's component path: a use in the fill is that site's.
    path: Vec<String>,
}

impl Ctx<'_> {
    fn retained(&self, name: &str, span: crate::Span, popover: bool) -> bool {
        self.compiled.is_some_and(|set| set.contains(name))
            && !self.unshared.contains(&span)
            && self
                .compiled_sites
                .is_none_or(|keep| keep(name, span, popover, &self.instances, self.instance))
    }

    /// Whether this call to a component with or without a `slot` shows its body.
    fn shows(&mut self, name: &str, slot: bool) -> bool {
        let component = (self.component_index.get(name)).map(|&i| &self.file.components[i]);
        matches!(self.mode, Expansion::Checked { bodies: true, .. })
            && component.is_some_and(|c| c.slot == slot && self.shown.insert(&c.name))
    }

    /// A fresh region tag.
    fn tag(&mut self) -> u32 {
        self.first_root = false;
        let tag = self.next_tag;
        self.region_instances.insert(tag, self.instance);
        self.next_tag += 1;
        tag
    }

    /// Inline under arm `arm` of the region tagged `tag`, which `gate`
    /// shows: what a child used there declares, that arm's instance owns.
    fn in_arm<T>(&mut self, tag: u32, arm: u8, gate: Gate, f: impl FnOnce(&mut Self) -> T) -> T {
        let in_element = self.enter_arm(tag, arm, gate);
        let out = f(self);
        self.leave_arm(in_element);
        out
    }

    /// Enter an arm as [`Self::in_arm`] does. [`Self::leave_arm`] takes the answer.
    fn enter_arm(&mut self, tag: u32, arm: u8, gate: Gate) -> bool {
        self.arms.push(Owner::Arm { tag, arm });
        self.gates.push(gate);
        std::mem::replace(&mut self.in_element, false)
    }

    fn leave_arm(&mut self, in_element: bool) {
        self.in_element = in_element;
        self.gates.pop();
        self.arms.pop();
    }

    #[inline(never)]
    fn refuse_depth(&mut self, span: crate::Span) {
        self.refuse(
            "syntax-inline-depth",
            "inlined views nest more than 256 sites deep",
            span,
        );
    }

    fn refuse(&mut self, id: &'static str, message: impl Into<String>, span: crate::Span) {
        // A fill inlined at two `children` nodes meets its errors twice.
        if self.errors.iter().any(|e| e.id == id && e.span == span) {
            return;
        }
        self.errors.push(SyntaxError {
            id,
            message: message.into(),
            span,
        });
    }
}

#[inline(never)]
fn inline_match(
    subject: &Expr,
    some: &(String, Nodes),
    none: &[Node],
    span: crate::Span,
    subst: &mut Subst<'_, Expr>,
    ctx: &mut Ctx<'_>,
    out: &mut Vec<Node>,
) {
    let tag = ctx.tag();
    let body = ctx.in_arm(tag, 0, Gate::Option, |ctx| {
        inline_nodes(&some.1, subst, ctx)
    });
    let none = ctx.in_arm(tag, 1, Gate::Option, |ctx| inline_nodes(none, subst, ctx));
    out.push(Node::Match {
        tag,
        subject: subst_expr(subject, subst),
        some: (some.0.clone(), body.into()),
        none: none.into(),
        span,
    });
}

/// Inline each of `nodes`. The stack holds this frame under every view site,
/// so what makes a node is in functions of its own.
fn inline_nodes(nodes: &[Node], subst: &mut Subst<'_, Expr>, ctx: &mut Ctx<'_>) -> Vec<Node> {
    let mut out = Vec::with_capacity(nodes.len());
    for n in nodes {
        let is_site = !matches!(
            n,
            Node::Use { .. } | Node::Children { .. } | Node::Slot { .. } | Node::Empty(_)
        );
        if is_site && ctx.site_depth >= 256 {
            ctx.refuse_depth(n.span());
            continue;
        }
        if ctx.too_many_sites() {
            break;
        }
        if is_site && ctx.sites == ahead::LOOK_AHEAD && ctx.look_ahead() {
            break;
        }
        ctx.site_depth += usize::from(is_site);
        ctx.sites += usize::from(is_site);
        if ctx.sites >= ctx.count_at {
            ctx.count();
        }
        match n {
            Node::Use {
                name,
                args,
                children,
                span,
            } if ctx.retained(name, *span, ctx.popover_child)
                && !(Node::has_local_id_calls(children) && ctx.parts_fill(name)) =>
            {
                let rows = ctx.window_rows(name, children);
                if ctx.lifts_state(children, rows) || ctx.shows(name, false) {
                    use_node::inline_use(n, subst, ctx, &mut out);
                } else {
                    let blocked = ctx.row_blocked;
                    ctx.row_blocked |= rows;
                    vnext::inline_compiled_use(name, args, children, *span, subst, ctx, &mut out);
                    ctx.row_blocked = blocked;
                }
            }
            Node::Use { .. } => use_node::inline_use(n, subst, ctx, &mut out),
            Node::Children { span } => vnext::inline_fill(None, *span, ctx, &mut out),
            Node::Slot { name, span } => vnext::inline_fill(name.as_deref(), *span, ctx, &mut out),
            Node::Empty(_) => {}
            Node::Hole(span) => inline_hole(*span, &mut out),
            Node::Let {
                name,
                value,
                body,
                span,
            } => vnext::inline_let(name, value, body, *span, subst, ctx, &mut out),
            Node::WithStyle { attrs, body, span } => {
                vnext::inline_with_style(attrs, body, *span, subst, ctx, &mut out)
            }
            Node::Section {
                name,
                attrs,
                when,
                body,
                span,
            } => vnext::inline_section(
                name,
                attrs,
                when.as_ref(),
                body,
                *span,
                subst,
                ctx,
                &mut out,
            ),
            Node::Element {
                tag,
                positional,
                attrs,
                children,
                span,
                ..
            } => vnext::inline_element(
                tag, positional, attrs, children, *span, subst, ctx, &mut out,
            ),
            Node::When {
                cond,
                then,
                otherwise,
                span,
                ..
            } => inline_when(cond, then, otherwise, *span, subst, ctx, &mut out),
            Node::Each { .. } => owned::inline_each(n, subst, ctx, &mut out),
            Node::Match {
                subject,
                some,
                none,
                span,
                ..
            } => inline_match(subject, some, none, *span, subst, ctx, &mut out),
            Node::MatchArms {
                subject,
                outcome,
                arms,
                span,
                ..
            } => vnext::inline_match_arms(
                subject,
                outcome.as_deref(),
                arms,
                *span,
                subst,
                ctx,
                &mut out,
            ),
        }
        ctx.site_depth -= usize::from(is_site);
    }
    out
}

#[inline(never)]
fn inline_hole(span: crate::Span, out: &mut Vec<Node>) {
    out.push(Node::Hole(span));
}

/// Whether a statement of `body`, in a called action's too, is `name(…)`.
pub fn commands(body: &[Stmt], name: &str) -> bool {
    any_command(body, &|n, _| n == name)
}

/// Whether `body` calls the action `name`, or names it for later with `then=`.
fn names_action(body: &[Stmt], name: &str) -> bool {
    let later = |a: &Expr| {
        matches!(a, Expr::NamedArg(option, value, _) if option == "then"
            && matches!(&**value, Expr::Ident(n, _) | Expr::Call(n, ..) if n == name))
    };
    any_command(body, &|n, args| n == name || args.iter().any(later))
}

/// Test each host command, including those in called actions.
pub fn any_command(body: &[Stmt], test: &impl Fn(&str, &[Expr]) -> bool) -> bool {
    let nested = |body: &[Stmt]| any_command(body, test);
    body.iter().any(|s| match s {
        Stmt::Command { name, args, .. } => test(name, args),
        Stmt::If {
            then, otherwise, ..
        } => nested(then) || nested(otherwise),
        Stmt::Match { some, none, .. } => nested(&some.1) || nested(none),
        Stmt::MatchArms { arms, .. } => arms.iter().any(|arm| nested(&arm.body)),
        Stmt::Call { body, .. } => nested(body),
        _ => false,
    })
}

/// Whether a command in `body` names an action for later with `then=`.
fn continues(body: &[Stmt]) -> bool {
    let then = |a: &Expr| matches!(a, Expr::NamedArg(name, ..) if name == "then");
    any_command(body, &|_, args| args.iter().any(then))
}

/// Pass each lifted callee's captures before its authored arguments and
/// bind them in the same order in its expanded body (LLP 1089 D9).
fn bind_captures(body: &mut [Stmt], captures: &BTreeMap<&str, Vec<&Param>>) {
    let ident = |p: &&Param| Expr::Ident(p.name.clone(), p.span);
    for stmt in body {
        match stmt {
            Stmt::If {
                then, otherwise, ..
            } => {
                bind_captures(then, captures);
                bind_captures(otherwise, captures);
            }
            Stmt::Match { some, none, .. } => {
                bind_captures(&mut some.1, captures);
                bind_captures(none, captures);
            }
            Stmt::MatchArms { arms, .. } => {
                for arm in arms {
                    bind_captures(&mut arm.body, captures);
                }
            }
            Stmt::Command { args, .. } => {
                for arg in args {
                    let Expr::NamedArg(_, callee, _) = arg else {
                        continue;
                    };
                    if let Expr::Call(action, held, _) = callee.as_mut() {
                        if let Some(own) = captures.get(action.as_str()) {
                            held.splice(..0, own.iter().map(ident));
                        }
                    }
                }
            }
            Stmt::Call {
                action,
                args,
                body,
                span,
                ..
            } => {
                bind_captures(body, captures);
                if let Some(own) = captures.get(action.as_str()) {
                    args.splice(..0, own.iter().map(ident));
                    body.splice(
                        ..0,
                        own.iter().map(|p| Stmt::Let {
                            name: p.name.clone(),
                            expr: ident(p),
                            span: *span,
                        }),
                    );
                }
            }
            _ => {}
        }
    }
}

/// An action prop or injected action that a command names with `then=`, as a call of the action
/// it stands for, its curried arguments first.
fn named_later(arg: Expr, called: &BTreeMap<String, (String, Vec<Expr>, crate::Span)>) -> Expr {
    let Expr::NamedArg(option, value, at) = arg else {
        return arg;
    };
    let (name, authored) = match &*value {
        Expr::Ident(name, _) => (name, [].as_slice()),
        Expr::Call(name, authored, _) => (name, authored.as_slice()),
        _ => return Expr::NamedArg(option, value, at),
    };
    let value = match called.get(name).filter(|_| option == "then") {
        Some((target, held, _)) => {
            let held = held.iter().chain(authored).cloned().collect();
            Expr::Call(target.clone(), held, value.span()).into()
        }
        None => value,
    };
    Expr::NamedArg(option, value, at)
}

/// A lifted body whose calls of an action prop or injected action, at
/// every position, are marked with the action it named, its curried
/// arguments first, for [`calls::resolve`].
fn call_marked(
    body: Vec<Stmt>,
    called: &BTreeMap<String, (String, Vec<Expr>, crate::Span)>,
) -> Vec<Stmt> {
    if called.is_empty() {
        return body;
    }
    body.into_iter()
        .map(|s| match s {
            Stmt::Command { name, args, span } => match called.get(name.as_str()) {
                Some((target, held, binding)) => {
                    let authored = args.len();
                    let mut all = held.clone();
                    all.extend(args);
                    Stmt::Call {
                        action: format!("{}{target}", calls::MARK),
                        args: all,
                        body: Vec::new(),
                        authored,
                        curried: 0,
                        binding: Some(*binding),
                        span,
                    }
                }
                None => Stmt::Command {
                    name,
                    args: args.into_iter().map(|a| named_later(a, called)).collect(),
                    span,
                },
            },
            Stmt::If {
                cond,
                then,
                otherwise,
                span,
            } => Stmt::If {
                cond,
                then: call_marked(then, called),
                otherwise: call_marked(otherwise, called),
                span,
            },
            Stmt::Match {
                subject,
                some,
                none,
                span,
            } => Stmt::Match {
                subject,
                some: (some.0, call_marked(some.1, called)),
                none: call_marked(none, called),
                span,
            },
            Stmt::MatchArms {
                subject,
                outcome,
                arms,
                span,
            } => Stmt::MatchArms {
                subject,
                outcome,
                arms: arms
                    .into_iter()
                    .map(|arm| StmtMatchArm {
                        pattern: arm.pattern,
                        body: call_marked(arm.body, called),
                        span: arm.span,
                    })
                    .collect(),
                span,
            },
            Stmt::Call {
                action,
                args,
                body,
                authored,
                curried,
                binding,
                span,
            } => Stmt::Call {
                action,
                args,
                body: call_marked(body, called),
                authored,
                curried,
                binding,
                span,
            },
            other => other,
        })
        .collect()
}
