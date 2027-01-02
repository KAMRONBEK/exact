//! Admission and selective site-retention fixpoint for compiled-once components
//! (`LLP 1191` S4a, `LLP 1243.002` D4).

use crate::components::{
    component_inputs, reads_outer, reads_own_resource, router_read, ContextKey, SiteContexts,
};
use crate::components_admit_sites::{
    attr_is_literal, attrs_of, holding, keeps, mostly_repeats, places_scroller,
    propagate_dimension_props, prune_elements, reads_rows, scrollers, RouteChoices, Selection,
    SiteFilter, UseContexts, ID_REFS,
};
use crate::components_costs::detail;
use crate::components_empty;
use crate::components_frames::{action_prop_params, plain_scroller, Signatures, SVG_INNER_TAGS};
use crate::components_inputs::{
    derive_depth, expanded_input_refusals, shared_inputs, text_menu_needs_caller,
};
use crate::components_slots::{holds_page, one_place, one_scroller, Scrolled};
use crate::labelled_by::untyped;
use contract_syntax::{inline::calls, Attr, Component, Expr, File, Node, Span};
use contract_types::Checked;
use std::collections::{BTreeMap, BTreeSet, HashSet};

#[path = "components_ids.rs"]
mod ids;
#[path = "components_sites.rs"]
mod sites;
pub(crate) use ids::names_elsewhere;
use ids::needs_expanded_ids;
use sites::{site_step, SiteStep};

/// Keep uses inline when lowering depends on an ancestor or a label needs the title text.
/// Note: `button` and `list` are checked per-element below (bare `button` with
/// `appearance="none"` and non-cell `list` with `listStyle="none"` do not taint
/// pure-display bodies; `LLP 1243.002` D4). A `canvas` or a bare `button` changes only the
/// look of a button ([`Lowerer::drawn_apart`](crate::Lowerer::drawn_apart)).
/// A `text` or a `p` has a context of its own ([`ContextKey::in_text`]).
const BAD_TAGS: &[&str] = &["dl", "g", "label", "option", "select", "svg", "time"];
/// The element tags a compiled body may hold. Their lowering reads `parent_tag` only for
/// a paragraph, which [`ContextKey::in_text`] tells, or for a `select`, table, row or SVG
/// parent, none of which is [`PLAIN`].
/// Self-contained `<svg>` subtrees manage `svg_depth` internally and are admitted when
/// rooted at `svg` (`LLP 1243.002` D4).
const BODY_TAGS: &[&str] = &[
    "view", "column", "row", "text", "image", "hr", "progress", "svg", "g", "path", "circle",
    "rect", "line", "polyline", "polygon",
];
/// A use can share a body under these parents. Section containers, `ul`, `ol`, `li` and
/// table cells lower to a `view` whose semantic tag leaves child lowering unchanged. A
/// `list` that [`reads_rows`] is excepted, and a `scroll` counts if it is a [`plain_scroller`].
const PLAIN: &[&str] = &[
    "view", "column", "row", "button", "link", "main", "header", "section", "nav", "article",
    "aside", "dialog", "footer", "fieldset", "legend", "list", "ul", "ol", "li", "td", "th",
];
/// What a body's root may be: its own lowering then reads `parent_tag` only to ask
/// whether it is a paragraph, which [`ContextKey::in_text`] tells.
const ROOTS: &[&str] = &["view", "column", "row", "text", "image", "svg", "progress"];
/// Attributes whose lowering reads an ancestor, a sibling or the document root.
const PLACED_ATTRS: &[&str] = &[
    "-exact-menu-keys",
    "-exact-menu-remove",
    "aria-actions",
    "aria-details",
    "contextTarget",
    "delete",
    "historyswipe",
    "listStyle",
    "navigate",
    "popover",
    crate::grouped::REQUIRES,
    "role",
    "surface",
    "swipeLeading",
    "swipeTrailing",
    "wrap-flow",
];
/// Nested unsettled derive reads a compiled body may add: the VM nests 64
/// (`runner/src/vm.rs`), and a caller's argument may already be
/// [`crate::sharing::MAX_SHARED_DEPTH`] deep.
const DERIVE_DEPTH: usize = 64 - crate::sharing::MAX_SHARED_DEPTH - 1;

/// Whether an attribute's lowering reads its place, or binds an event.
fn placed(a: &Attr) -> bool {
    crate::style_names::contains!(PLACED_ATTRS, a.name.as_str())
        || a.name.starts_with("navigation")
        || contract_analyze::is_handler(&a.name, &a.value)
}

/// Whether a declaration's own view can be lowered once, away from its uses. `classes`:
/// whether a `class` may appear, which holds when no style brings a [`placed`] row.
fn display_only(c: &Component, classes: bool) -> bool {
    let Some(root_tag) = c.view.first().and_then(|root| {
        (c.view.len() == 1)
            .then(|| match root {
                Node::Element { tag, .. } if ROOTS.contains(&tag.as_str()) => Some(tag.as_str()),
                _ => None,
            })
            .flatten()
    }) else {
        return false;
    };
    let in_svg = root_tag == "svg";
    Node::walk(&c.view).all(|n| match n {
        Node::Element { tag, attrs, .. } => {
            crate::style_names::contains!(BODY_TAGS, tag.as_str())
                && (in_svg || !SVG_INNER_TAGS.contains(&tag.as_str()))
                && (!in_svg || tag == "svg" || SVG_INNER_TAGS.contains(&tag.as_str()))
                && attrs.iter().all(|a| {
                    a.name != "a11y-merge"
                        && !placed(a)
                        && (classes || a.name != "class")
                        && !a.value.walk().any(|e| {
                            matches!(e, Expr::Ident(id, _) if id == contract_syntax::EXACT_RM_RESOURCE)
                        })
                })
        }
        // Build-time SVG vector baking (`exact-vector`) requires constant geometry and branch
        // selection; keep `<svg>` components with conditional children inlined so literal call
        // arguments fold before vector lowering.
        Node::When { .. } | Node::Match { .. } | Node::Each { .. } if in_svg => false,
        Node::Use { .. }
        | Node::Children { .. }
        | Node::WithStyle { .. }
        | Node::MatchArms { .. }
        | Node::Empty(_)
        | Node::Section { .. }
        | Node::Slot { .. }
        | Node::Hole(_) => false,
        _ => true,
    })
}

#[cfg(test)]
#[derive(Default, Debug, PartialEq, Eq)]
pub(crate) struct AdmissionWork {
    pub(crate) walks: usize,
    pub(crate) nodes: usize,
    /// Folds of the design admission made.
    pub(crate) foldings: usize,
    /// Expanded style values admission checked.
    pub(crate) style_checks: usize,
    /// Prior values in the buckets searched by admission.
    pub(crate) style_probes: usize,
}

/// Each retained use site's context in an expanded view: `Some(ContextKey)` when its
/// nearest element is a [`PLAIN`] container or a paragraph with no tainting ancestor and the
/// caller supplies suitable SVG tints and action bindings.
#[allow(clippy::too_many_arguments)]
fn use_contexts<'a>(
    file: &contract_syntax::File,
    (caller, types): (&'a Component, &contract_types::ComponentTypes),
    instances: &[contract_syntax::Instance],
    use_parents: &[u32],
    chains: &mut contract_syntax::inline::CallChainInterner,
    task_frames: &BTreeMap<String, Span>,
    styles: &BTreeMap<&str, &[Attr]>,
    svg_tint_props: &BTreeMap<String, BTreeSet<String>>,
    dimension_props: &crate::components_svg_tint::StyleProps,
    caller_mode: Option<&dyn Fn(&str) -> bool>,
    optional_paint_props: &BTreeMap<
        String,
        BTreeMap<String, BTreeSet<exact_kernel_style::StyleId>>,
    >,
    empty_guard_props: &BTreeMap<String, BTreeSet<String>>,
    fns: &BTreeMap<&str, &contract_syntax::FnDecl>,
    untyped_actions: &BTreeMap<&str, Signatures<'_>>,
    boxed: &dyn Fn(&str) -> bool,
    around: &Around<'_>,
    strict: bool,
    root_plain: bool,
    scrollers: &BTreeSet<&str>,
) -> UseContexts<'a> {
    let mut out = UseContexts::new();
    // A press may supply a MouseEvent even with no explicit arguments.
    // Check each binding after expansion resolves injects and captures.
    let actions = std::cell::OnceCell::new();
    let fully_bound = |name: &str, args: &[Attr]| {
        let Some(props) = untyped_actions.get(name) else {
            return true;
        };
        let index = actions.get_or_init(|| {
            crate::root_names::first(caller.actions.iter().map(|a| a.name.as_str()))
        });
        let takes = |target: &str| {
            if let Some(&i) = index.get(target) {
                return Some(caller.actions[i].params.len());
            }
            // A shared body can pass on an action that it was given.
            let mut inputs = component_inputs(caller).zip(&types.props);
            let (_, ty) = inputs.find(|(p, _)| p.name == target)?;
            let found = untyped_actions.get(caller.name.as_str());
            let found = found.and_then(|found| found.get(target)).map(Vec::as_slice);
            Some(found.or(action_prop_params(ty))?.len())
        };
        props.iter().all(|(prop, params)| {
            args.iter()
                .find(|a| a.name == *prop)
                .and_then(|a| crate::components_frames::split_action_arg(&a.value))
                .is_some_and(|(target, bound)| takes(target) == Some(bound.len() + params.len()))
        })
    };
    let start = Place {
        plain: root_plain,
        // The body of a component can be mounted by several calls.
        repeated: root_plain,
        ..Place::default()
    };
    let mut stack: Vec<(&Node, Place, Vec<&str>)> = caller
        .view
        .iter()
        .rev()
        .map(|n| (n, start, Vec::new()))
        .collect();
    let mut use_idx = 0usize;
    while let Some((n, mut at, shadowed)) = stack.pop() {
        match n {
            Node::Use {
                name,
                args,
                children,
                span,
            } => {
                let children = Node::fill_of(children, *span);
                let chain = use_parents.get(use_idx).map_or(
                    contract_syntax::inline::CallChainInterner::ROOT,
                    |&parent| chains.intern_instance(instances, parent),
                );
                use_idx += 1;
                let tint_ok =
                    crate::components_svg_tint::use_tint_proved(file, name, args, svg_tint_props);
                let dim_ok = crate::components_svg_tint::use_dimension_proved(
                    file,
                    name,
                    args,
                    dimension_props,
                    caller,
                    &shadowed,
                    fns,
                );
                let opt_paint_ok = crate::components_svg_tint::use_optional_paint_proved(
                    file,
                    name,
                    args,
                    optional_paint_props,
                    caller,
                    &shadowed,
                    fns,
                );
                let guard_ok = empty_guard_props.get(name).is_none_or(|props| {
                    // Every call that keeps this caller's own body passes these empty.
                    let own = empty_guard_props.get(&caller.name);
                    components_empty::passes(file, name, args, props, |from| {
                        contract_syntax::inline::visible_prop(caller, from, &shadowed).is_some()
                            && own.is_some_and(|own| own.contains(from))
                    })
                });
                let reads_place = at.dialog && around.reads_dialog(file, name, args, children)
                    || at.header && around.readouts.contains(name.as_str())
                    || at.scroller && scrollers.contains(name.as_str())
                    || at.route && around.route_choices.has(name)
                    || at.windowed && around.scrolled.has_window(name)
                    || (at.in_text || at.windowed) && around.pictures.contains(name.as_str());
                let sized_scroll = strict
                    && around.scrolled.in_sized_box(name)
                    && around.children_may_scroll(children);
                let (context, bad_kind) = if !fully_bound(name, args) {
                    (None, Some("unproved_action"))
                } else if !tint_ok || !dim_ok || !opt_paint_ok {
                    (None, Some("unproved_tint"))
                } else if at.pinned && caller_mode.is_some_and(|reads| reads(name)) {
                    (None, Some("caller_mode"))
                } else if !guard_ok {
                    (None, Some("open-guard"))
                } else if holds_page(children) {
                    (None, Some("page_scroll"))
                } else if around.scrolled.reads_children(name, children, at.repeated) {
                    (None, Some("scroller_reads_children"))
                } else if sized_scroll {
                    (None, Some("sized_children_scroll"))
                } else if (at.plain || at.in_text)
                    && !at.bad
                    && !reads_place
                    && !(at.boxed && boxed(name))
                    && (!at.cell || task_frames.contains_key(name))
                {
                    (
                        Some(ContextKey {
                            popover_child: at.popover,
                            a11y_merged: at.merged,
                            style: 0,
                            in_text: at.in_text,
                            sectioned: around.scrolled.sectioned(name, children),
                        }),
                        None,
                    )
                } else {
                    (None, Some("tainted"))
                };
                out.entry(name.as_str())
                    .or_default()
                    .push((*span, chain, context, bad_kind));
                let window = around.scrolled.in_window(name);
                let sections = around.scrolled.in_sections(name);
                at.bad |= around.scrolled.in_list(name) || sections && !window;
                // A timed component keeps its frame, as in a windowed list without the call.
                at.cell |= sections && window;
                if window {
                    (at.plain, at.windowed) = (false, true);
                }
            }
            Node::WithStyle { .. } => at.bad |= strict,
            Node::Element { children, .. } if children.is_empty() => continue,
            Node::Element { tag, attrs, .. } => {
                let bad_button =
                    tag == "button" && !attr_is_literal(attrs, styles, "appearance", "none");
                let styled_list =
                    tag == "list" && !attr_is_literal(attrs, styles, "listStyle", "none");
                let windowed = crate::collection::is_virtual_list(tag, attrs);
                let virtual_cell = styled_list && windowed;
                let merges = attrs.iter().filter(|a| a.name == "a11y-merge");
                let bad_a11y_merge = merges.clone().any(|a| !matches!(a.value, Expr::Bool(..)));
                let dialog = tag == "dialog";
                at.plain = !bad_button
                    && !reads_rows(tag, attrs)
                    && (PLAIN.contains(&tag.as_str()) || tag == "scroll" && plain_scroller(attrs));
                at.popover = contract_syntax::inline::is_popover(attrs);
                at.merged |= merges
                    .clone()
                    .any(|a| matches!(a.value, Expr::Bool(true, _)));
                at.in_text = around.runs && crate::tags::paragraph(tag);
                at.bad |= strict
                    && crate::components_frames::sets_inherited_style(tag, attrs, styles)
                    || BAD_TAGS.contains(&tag.as_str())
                    || bad_button
                    || (styled_list && !virtual_cell)
                    || bad_a11y_merge
                    || attrs.iter().any(|a| {
                        a.name == "role"
                            && match &a.value {
                                Expr::Str(role, _) => role == "alertdialog",
                                _ => dialog,
                            }
                    });
                at.cell |= virtual_cell;
                at.windowed |= windowed;
                at.boxed |= crate::buttons::boxes_buttons(n);
                at.header |= tag == "header";
                at.dialog |= dialog;
                if caller_mode.is_some() && !at.pinned {
                    let pin = |a: &Attr| a.name == "-exact-mode";
                    at.pinned = attrs.iter().any(pin)
                        || attrs.iter().any(|a| a.name == "class")
                            && crate::class::classed(attrs, &file.styles).iter().any(pin);
                }
                at.route |= around.route_choices.read_by(n);
                at.scroller |= !around.scrollers.is_empty() && places_scroller(n, styles);
            }
            Node::Each { .. } => at.repeated = true,
            _ => {}
        }
        // This also visits the calls in the children of a call.
        for (kids, binds) in n.scoped_child_lists().into_iter().rev() {
            let next_shadowed = if binds.is_empty() {
                shadowed.clone()
            } else {
                let mut s = shadowed.clone();
                s.extend(binds.iter());
                s
            };
            stack.extend(kids.iter().rev().map(|c| (c, at, next_shadowed.clone())));
        }
    }
    out
}

/// What the elements around a node say about a call there.
#[derive(Clone, Copy, Default)]
struct Place {
    /// The nearest element is a [`PLAIN`] container.
    plain: bool,
    /// The nearest element is a popover.
    popover: bool,
    /// Inside `a11y-merge`.
    merged: bool,
    /// The nearest element is a paragraph that can hold a shared call among its runs.
    in_text: bool,
    /// Inside an element that every shared body would have to know.
    bad: bool,
    /// Inside a virtualized list with the platform's rows.
    cell: bool,
    windowed: bool,
    /// Where a button is a box.
    boxed: bool,
    dialog: bool,
    header: bool,
    pinned: bool,
    /// Where an element around it changes how a scroller lowers.
    scroller: bool,
    route: bool,
    /// Inside a `for` or a shared body.
    repeated: bool,
}

/// The components that read more of their place than the others, also through a component that
/// they call.
struct Around<'a> {
    /// Those with an `id` that an element elsewhere may name, or that name one. The web finds
    /// the element for a constant reference in the reference's own tree.
    tied: BTreeSet<&'a str>,
    /// Where the browser finds each `id` once the page is mounted, only a component that names an
    /// `id` elsewhere is tied to a dialog. Each has the props that end this when they are `""`.
    mounted: Option<BTreeMap<&'a str, Option<BTreeSet<String>>>>,
    /// Those with a `list` or a `scroll`.
    scrollers: BTreeSet<&'a str>,
    route_choices: RouteChoices<'a>,
    /// Those with an `id`.
    ids: BTreeSet<&'a str>,
    /// Whether a paragraph can hold a shared call. The Android source host takes only the runs
    /// that the plan has directly in their paragraph.
    runs: bool,
    /// Those with a `scroll` (directly or through a callee), for `sized-children` call checks.
    scroll_holders: BTreeSet<&'a str>,
    scrolled: Scrolled<'a>,
    /// The native header counts a status readout as a bar item.
    readouts: BTreeSet<&'a str>,
    /// Those that can put an `image` where their call stands. In a paragraph the plan takes only a
    /// `text` from a shared body. A host finds the pictures to fetch ahead of a windowed list only
    /// as nodes of the row itself.
    pictures: BTreeSet<&'a str>,
}

/// Supply the same bare callback signatures to preview stubs and compiled components.
pub fn preview_types(checked: Checked<'_>) -> contract_types::Types {
    let file = checked.file;
    let types = checked.types;
    let signatures = crate::components_frames::bare_signatures(
        file,
        &types,
        &checked.expanded,
        &Around::new(file, false, None).tied,
    );
    let known = signatures
        .into_iter()
        .filter_map(|(name, props)| Some((name, props?)))
        .collect();
    crate::components_frames::with_signatures(file, &types, None, &known).unwrap_or(types)
}

impl<'a> Around<'a> {
    fn new(file: &'a File, runs: bool, web: Option<bool>) -> Self {
        let components = &file.components;
        let naming: BTreeSet<_> = (components.iter())
            .filter(|c| !names_elsewhere(c).is_empty())
            .map(|c| c.name.as_str())
            .collect();
        let ids = |c: &Component| Node::walk(&c.view).any(|n| attrs_of(n).any(|a| a.name == "id"));
        let scrollers = scrollers(components);
        let has_scroll = |n: &Node| matches!(n, Node::Element { tag, .. } if tag == "scroll");
        Self {
            mounted: web.unwrap_or(false).then(|| {
                let naming = holding(components, |c| naming.contains(c.name.as_str()));
                components_empty::names_nothing(file, naming)
            }),
            tied: holding(components, |c| {
                naming.contains(c.name.as_str()) || !naming.is_empty() && ids(c)
            }),
            route_choices: RouteChoices::new(file),
            scrollers,
            scrolled: Scrolled::new(file, web.is_none()),
            readouts: holding(components, crate::components_frames::has_status),
            pictures: crate::components_frames::image_roots(components),
            ids: holding(components, ids),
            runs,
            scroll_holders: holding(components, |c| Node::walk(&c.view).any(has_scroll)),
        }
    }

    /// Whether a call's `children` can contain a `scroll` whose height bound depends on
    /// call-sized boxes inside the callee.
    fn children_may_scroll(&self, children: &[Node]) -> bool {
        Node::walk(children).any(|n| match n {
            Node::Element { tag, .. } => tag == "scroll",
            Node::Use { name, .. } => self.scroll_holders.contains(name.as_str()),
            _ => false,
        })
    }

    /// Whether the component `name`, or the `children` of its call, can name an element of the
    /// dialog around the call or have one that the dialog names.
    fn reads_dialog(&self, file: &File, name: &str, args: &[Attr], children: &[Node]) -> bool {
        let tied = |name: &str, args: &[Attr]| match &self.mounted {
            None => self.tied.contains(name),
            Some(naming) => naming.get(name).is_some_and(|props| {
                !(props.as_ref())
                    .is_some_and(|p| components_empty::passes(file, name, args, p, |_| false))
            }),
        };
        let places = |a: &Attr| match &self.mounted {
            None => a.name == "id" || ID_REFS.contains(&a.name.as_str()),
            Some(_) => {
                ID_REFS.contains(&a.name.as_str())
                    && !matches!(untyped(&a.value), Expr::Str(s, _) if s.is_empty())
            }
        };
        tied(name, args)
            || Node::walk(children).any(|n| {
                attrs_of(n).any(places)
                    || matches!(n, Node::Use { name, args, .. } if tied(name, args))
            })
    }
}

pub(crate) struct Prepared {
    keep: BTreeSet<String>,
    empty_guard_props: BTreeMap<String, BTreeSet<String>>,
    filter: Option<SiteFilter>,
    // Publication may first drop whole components, then filter individual calls.
    initial: Option<Box<(BTreeSet<String>, Selection)>>,
    unfiltered: Option<Box<Selection>>,
    pub(crate) types: Option<contract_types::Types>,
    pub(crate) expanded: contract_syntax::Expanded,
    pub(crate) called: Vec<Component>,
    pub(crate) defs: BTreeMap<(String, ContextKey), ()>,
    pub(crate) site_contexts: SiteContexts,
    pub(crate) a11y_templates: BTreeMap<String, Option<Expr>>,
    pub(crate) keyed: BTreeSet<String>,
}

fn has_constant_arm(c: &Component) -> bool {
    let settled = |n: &Node| matches!(n, Node::When { cond, .. } if contract_syntax::inline::settled(cond).is_some());
    let mut pending = vec![c.view.as_slice()];
    while let Some(nodes) = pending.pop() {
        for n in nodes {
            if settled(n) {
                return true;
            }
            match n {
                Node::Use { children, span, .. } => pending.push(Node::fill_of(children, *span)),
                _ => pending.extend(n.child_lists()),
            }
        }
    }
    false
}

pub(crate) fn shared_constant(called: &[Component], keep: &BTreeSet<String>) -> bool {
    called
        .iter()
        .skip(1)
        .any(|c| keep.contains(&c.name) && has_constant_arm(c))
}

impl Prepared {
    /// Whether the compile of the page without its constant arms can keep this ([`keeps`]).
    pub(crate) fn keeps(&self) -> bool {
        keeps(&self.expanded)
    }

    pub(crate) fn nodes(&self) -> usize {
        Node::walk(&self.expanded.root.view).count()
    }

    /// A shared body reads a parameter where the full expansion saw a literal.
    pub(crate) fn has_constant_condition(&self) -> bool {
        has_constant_arm(&self.expanded.root) || shared_constant(&self.called, &self.keep)
    }
}

/// Select pure display components with two or more uses reachable from the entry,
/// retaining every `(component, ContextKey)` variant with `>= 2` uses (capped at 2
/// variants per component) while selectively inlining singleton or tainted uses.
/// `None` keeps the whole file on inline expansion.
#[cfg(test)]
pub(crate) fn prepare(
    checked: &Checked<'_>,
    capture_callers: bool,
    work: &mut AdmissionWork,
) -> Option<Prepared> {
    prepare_with_expanded_tier(
        checked.file,
        &checked.types,
        &checked.expanded,
        capture_callers,
        false,
        None,
        &mut BTreeSet::new(),
        &Default::default(),
        None,
        work,
    )
}

/// The components in `apart` expand. When only that can give the page's types, admission adds those
/// that draw `children` at more than one place and returns `None`.
pub(crate) fn prepare_with_expanded_tier(
    file: &contract_syntax::File,
    types: &contract_types::Types,
    expanded: &contract_syntax::Expanded,
    capture_callers: bool,
    allow_frames: bool,
    mut census: Option<&mut crate::FramingCensus>,
    apart: &mut BTreeSet<String>,
    options: &crate::LowerOptions,
    mut previous: Option<Prepared>,
    #[cfg(test)] work: &mut AdmissionWork,
) -> Option<Prepared> {
    // Without the checks that `keep_keyed_calls` leaves out, a shared body can lose a style or
    // a native look of its caller.
    let strict = !allow_frames || !file.vnext().is_some_and(|v| v.keep_keyed_calls);
    let anchored = |c: &Component| crate::tags::has_context_target(&c.view);
    if file.components.len() <= 1 || file.components.iter().any(anchored) {
        if let Some(cs) = census.as_deref_mut() {
            cs.reject_all_unset("has-context-target");
        }
        return None;
    }
    let mut use_counts = BTreeMap::<&str, usize>::new();
    for (at, instance) in expanded.instances.iter().enumerate().skip(1) {
        *use_counts.entry(&instance.component).or_default() += expanded.times(at);
    }
    let keyed = if allow_frames {
        let (counts, targets) = crate::components_frames::reachable_component_uses(file);
        for (name, count) in counts {
            let entry = use_counts.entry(name).or_default();
            *entry = (*entry).max(count);
        }
        targets
    } else {
        BTreeSet::new()
    };
    let single_use = |name: &str| {
        allow_frames
            && (keyed.contains(name)
                || expanded.task_frames.contains_key(name)
                || expanded.unexpanded.contains(name))
    };
    let keeps_task = |c: &Component| {
        let mut kept = expanded.framed_tasks.iter();
        kept.any(|task| c.tasks.iter().any(|t| t.span == task.span))
    };
    let mut inline_edits = HashSet::new();
    for (action, &instance) in expanded.root.actions.iter().zip(&expanded.action_instances) {
        let component = &expanded.instances[instance as usize].component;
        let large = || !single_use(component) && !calls::fits_once(action);
        if instance != 0 && (calls::joins_record_edits(action) || large()) {
            inline_edits.insert(component);
        }
    }
    let keep_ids = needs_expanded_ids(file, expanded);
    // The classes that give a button the native look, or `None` when some class is placed.
    let native = file
        .styles
        .iter()
        .filter(|s| strict && s.attrs.iter().any(crate::components_frames::native_look));
    let native: BTreeSet<&str> = native.map(|s| s.name.as_str()).collect();
    let classes = (!file.styles.iter().any(|s| s.attrs.iter().any(placed))).then_some(&native);
    let style_map: BTreeMap<&str, &[Attr]> = file
        .styles
        .iter()
        .map(|s| (s.name.as_str(), s.attrs.as_slice()))
        .collect();
    // Folded once, and only when a candidate's font or style rows need the design.
    let folded = std::cell::OnceCell::new();
    #[cfg(test)]
    let foldings = std::cell::Cell::new(0);
    let folding = || {
        folded
            .get_or_init(|| {
                #[cfg(test)]
                foldings.set(foldings.get() + 1);
                crate::theme::lint_folding(file)
            })
            .as_ref()
    };
    let families = std::cell::OnceCell::new();
    let family_tokens = || {
        families.get_or_init(|| {
            folding()
                .into_iter()
                .flat_map(|folding| &folding.tokens)
                .filter(|token| token.kind == exact_forma::Kind::Family)
                .map(|token| {
                    let stacks = token.values.iter().map(|value| value.css()).collect();
                    (token.name.clone(), stacks)
                })
                .collect()
        })
    };
    let placed_vars = crate::var_tokens::placed(file);
    let repeats = crate::components_frames::draw_children_twice(&file.components);
    let expands = |name: &str| repeats.contains(name) && apart.contains(name);
    let page_roots = contract_types::page_roots(file, types);
    let mut keep = BTreeSet::new();
    let mut no_label_template = BTreeSet::new();
    let mut candidates = BTreeMap::new();
    let mut images = BTreeMap::new();
    let web = options.web_target.then_some(options.web_mounted_references);
    let panels = std::cell::LazyCell::new(|| crate::components_frames::panel_parts(file));
    let around = std::cell::LazyCell::new(|| Around::new(file, !options.android_target, web));
    let signatures = std::cell::LazyCell::new(|| {
        crate::components_frames::bare_signatures(file, types, expanded, &around.tied)
    });
    let mut untyped_actions = BTreeMap::new();
    let mut svg_tint_props: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut mode_colors = BTreeSet::new();
    let mut dimension_props: crate::components_svg_tint::StyleProps = BTreeMap::new();
    let mut optional_paint_props: BTreeMap<
        String,
        BTreeMap<String, BTreeSet<exact_kernel_style::StyleId>>,
    > = BTreeMap::new();
    let fns: BTreeMap<&str, &contract_syntax::FnDecl> =
        file.fns.iter().map(|f| (f.name.as_str(), f)).collect();
    for (ci, c) in file.components.iter().enumerate().skip(1) {
        let min_count = if single_use(&c.name) {
            1
        } else {
            crate::components_frames::min_uses(c, false)
        };
        let count = use_counts.get(c.name.as_str()).copied().unwrap_or(0);
        if count < min_count || web == Some(false) && count == 2 && panels.contains(c.name.as_str())
        {
            if let Some(cs) = census.as_deref_mut() {
                cs.reject(
                    &c.name,
                    match count {
                        0 => "unused",
                        1 => "single-use",
                        _ => "insufficient-context-uses",
                    },
                );
            }
            continue;
        }
        let Some(ct) = types.components.get(ci) else {
            if let Some(cs) = census.as_deref_mut() {
                cs.reject(&c.name, "missing-types");
            }
            continue;
        };
        // Both tiers can read facts that expansion hoists to the root.
        let blocking = c.frame_blocker();
        let shareable = blocking.is_none();
        let stateless = c.states.is_empty() && c.actions.is_empty();
        let typed = (ct.props.iter())
            .all(|t| !matches!(t, contract_types::Ty::Action(_)) && t.is_complete())
            && ct.derives.iter().all(contract_types::Ty::is_complete);
        let candidate = if apart.contains(&c.name) {
            Err("apart")
        } else if placed_vars.contains(c.name.as_str()) {
            Err("scoped-property")
        } else if page_roots.contains(c.name.as_str()) && !single_use(&c.name) {
            Err("page-root")
        } else if !allow_frames && (!shareable || !stateless) {
            Err("has-state-action-or-host-decls")
        } else if !shareable {
            Err("has-host-or-ambient-decls")
        } else if !c.tasks.is_empty() && !c.supports_frame_tasks(keeps_task(c)) {
            Err("task-needs-inline-owner")
        } else if stateless && typed && display_only(c, classes.is_some()) {
            Ok((false, Signatures::new()))
        } else if inline_edits.contains(&c.name) {
            Err("shared-record-edit")
        } else if allow_frames {
            crate::components_frames::framed_candidate(
                c,
                (types, ct),
                &signatures,
                classes,
                &style_map,
                (
                    keyed.contains(c.name.as_str()),
                    strict,
                    one_scroller(c, &file.components, &style_map),
                    options.web_target || one_place(c, &file.components, &style_map),
                    around.scrolled.has_popover(&c.name),
                    file.routes.is_some(),
                ),
                (&around.tied, &around.ids),
                options,
                detail(&mut census),
            )
        } else if !typed {
            Err("incomplete-or-action-prop-types")
        } else {
            Err("non-display-view")
        };
        let admission = candidate.and_then(|(framed, untyped)| {
            if derive_depth(c) > DERIVE_DEPTH {
                return Err("derive-depth-exceeded");
            }
            // A negative size stops a shared page as it starts, and an expanded page ignores
            // it. Admission can refuse a constant one only if the prop is the number.
            let inputs = shared_inputs(
                c,
                (ct, types),
                file,
                &options.declared_views,
                &family_tokens,
                (keep_ids, strict, keyed.contains(c.name.as_str())),
                &style_map,
            )
            .and_then(|inputs| {
                let web = options.web_target.then_some(inputs.web_literal).flatten();
                match inputs.number_within.or(web) {
                    Some(a) => Err(Some(a)),
                    None => Ok(inputs),
                }
            })
            .map_err(|attr| {
                if let (Some(a), Some(trace)) = (attr, detail(&mut census)) {
                    trace.attribute(&c.name, a);
                }
                "literal-input"
            })?;
            Ok((framed, untyped, inputs))
        });
        match admission {
            Ok((framed, untyped, mut inputs)) => {
                if !untyped.is_empty() {
                    untyped_actions.insert(c.name.as_str(), untyped);
                }
                keep.insert(c.name.clone());
                if framed || inputs.hidden_prop {
                    no_label_template.insert(c.name.as_str());
                }
                if !inputs.tint_props.is_empty() {
                    svg_tint_props.insert(
                        c.name.clone(),
                        inputs.tint_props.into_iter().map(str::to_owned).collect(),
                    );
                }
                if options.web_target && inputs.caller_mode {
                    mode_colors.insert(c.name.as_str());
                }
                if !inputs.dimension_props.is_empty() {
                    dimension_props.insert(
                        c.name.clone(),
                        inputs
                            .dimension_props
                            .into_iter()
                            .map(|(name, kind)| (name.to_owned(), kind))
                            .collect(),
                    );
                }
                if !inputs.optional_paint_props.is_empty() {
                    optional_paint_props.insert(
                        c.name.clone(),
                        inputs
                            .optional_paint_props
                            .into_iter()
                            .map(|(k, v)| (k.to_owned(), v))
                            .collect(),
                    );
                }
                candidates.append(&mut inputs.styles);
                images.append(&mut inputs.images);
            }
            Err(reason) => {
                if let Some(trace) = detail(&mut census) {
                    trace.declaration(c, reason, blocking);
                }
                if let Some(cs) = census.as_deref_mut() {
                    cs.reject(&c.name, reason);
                }
            }
        }
    }
    propagate_dimension_props(file, &keep, &mut dimension_props, &fns);
    // A web factory has no argument for the mode pinned around a call.
    // A wrapper can pass a token to a child even when it takes no props.
    let colors = std::cell::LazyCell::new(|| {
        holding(&file.components, |c| mode_colors.contains(c.name.as_str()))
    });
    let reads_mode = |name: &str| colors.contains(name);
    let caller_mode = (!mode_colors.is_empty() && folding().is_some_and(|f| f.tuples > 1))
        .then_some(&reads_mode as &dyn Fn(&str) -> bool);
    // A shared body can hold a copy of a child that is not shared. The copy lowers without
    // the caller's values, so its inputs pass the same check.
    let mut copied = BTreeSet::new();
    let reads_router =
        |c: &Component| router_read(types, c).is_some_and(|name| reads_outer(c, name));
    if allow_frames && strict {
        let kept = file.components.iter().filter(|c| keep.contains(&c.name));
        let held: BTreeSet<&str> = kept
            .flat_map(crate::components_frames::direct_use_targets)
            .collect();
        for (c, ct) in file.components.iter().zip(&types.components).skip(1) {
            // Only the root owns the router, which a component that a route names can read.
            if !held.contains(c.name.as_str())
                || reads_router(c)
                || !crate::components_frames::copyable(c, classes, &style_map)
            {
                continue;
            }
            if let Ok(mut inputs) = shared_inputs(
                c,
                (ct, types),
                file,
                &options.declared_views,
                &family_tokens,
                (keep_ids, strict, false),
                &style_map,
            ) {
                // The body's label would include text that the caller's value hides.
                if !(options.web_target && inputs.computed_template)
                    && !inputs.hidden_prop
                    && inputs.dimension_props.is_empty()
                    && inputs.optional_paint_props.is_empty()
                {
                    copied.insert(c.name.as_str());
                    candidates.append(&mut inputs.styles);
                    images.append(&mut inputs.images);
                }
            }
        }
    }
    for refused in expanded_input_refusals(
        file,
        types,
        expanded,
        candidates,
        images,
        detail(&mut census),
        folding,
        #[cfg(test)]
        work,
    ) {
        copied.remove(refused);
        if keep.remove(refused) {
            if let Some(cs) = census.as_deref_mut() {
                cs.drop_candidate(refused, "expanded-input-refusal");
            }
        }
    }
    if !strict {
        // A wheel veto depends on the caller's action, even through a wrapper.
        let wheel = |a: &Attr| a.name == "wheel";
        let wheel = |n: &Node| matches!(n, Node::Element { attrs, .. } if attrs.iter().any(wheel));
        let plain = file.components.iter().zip(&types.components);
        let plain = plain.filter(|(c, ct)| {
            !Node::walk(&c.view).any(wheel) && !text_menu_needs_caller(c, ct, &style_map)
        });
        copied = plain.map(|(c, _)| c.name.as_str()).collect();
    }
    // A child copied into a shared wrapper also loses the caller's ancestors.
    copied.retain(|name| !placed_vars.contains(name) && !expands(name));
    for c in file.components.iter().filter(|c| !c.resources.is_empty()) {
        let calls = |n: &Node| matches!(n, Node::Use { name, .. } if *name == c.name);
        let tied = |by: &&Component| around.tied.contains(by.name.as_str());
        if (file.components.iter().skip(1).filter(tied)).any(|by| Node::walk(&by.view).any(calls)) {
            copied.remove(c.name.as_str());
        }
    }
    // Only the publication pass can omit a child. The full pass must
    // lower both arms to report errors at their original locations.
    let prune = |keep: &mut BTreeSet<String>, census: &mut Option<&mut crate::FramingCensus>| loop {
        let guards =
            crate::components_frames::prune_nested_dag(file, keep, &copied, detail(census));
        if !expanded.owning_arms || guards.is_empty() {
            return guards;
        }
        if let Some(trace) = detail(census) {
            trace.guards(file, &guards, keep);
        }
        keep.retain(|name| !guards.contains_key(name));
    };
    let mut empty_guard_props: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut nested_inputs = BTreeMap::new();
    if allow_frames {
        let before = census.is_some().then(|| keep.clone());
        nested_inputs = crate::components_inputs::nested_inputs(
            file,
            types,
            &expanded.root,
            &mut keep,
            detail(&mut census),
        );
        empty_guard_props = prune(&mut keep, &mut census);
        if let Some(before) = before {
            crate::components_census::record_pruned(
                census.as_deref_mut(),
                &before,
                &keep,
                &around.scrolled,
            );
        }
    }
    #[cfg(test)]
    {
        work.foldings += foldings.get();
    }
    if keep.is_empty() {
        return None;
    }
    // Precompute derive-hygienic a11y-merge templates for candidates so uses under
    // `a11y-merge=true` can compile once when extraction succeeds cleanly.
    let mut a11y_templates: BTreeMap<String, Option<Expr>> = BTreeMap::new();
    for c in file.components.iter().skip(1) {
        if !keep.contains(&c.name) || no_label_template.contains(c.name.as_str()) {
            continue;
        }
        if let Ok(tmpl) = crate::a11y_merge::component_template(file, c, router_read(types, c)) {
            // The caller that builds the merged label cannot see a resource of a child.
            if !tmpl.as_ref().is_some_and(|e| reads_own_resource(c, e)) {
                a11y_templates.insert(c.name.clone(), tmpl);
            }
        }
    }
    // Selective per-use-site retention (`LLP 1243.002` D4):
    // Retain every `(name, ContextKey)` variant with `>= min_uses` (capped at 2 variants per
    // component) while selectively inlining singleton, tainted, or unproved-tint sites.
    let icons: BTreeMap<&str, _> = (file.components.iter())
        .filter(|c| keep.contains(&c.name))
        .filter_map(|c| Some((c.name.as_str(), crate::components_drawings::drawings(c)?)))
        .collect();
    let boxed = |name: &str| options.in_box.contains(name);
    let mut allowed_sites: Option<SiteFilter> = None;
    let shares = mostly_repeats(expanded);
    let mut initial = None;
    let mut unfiltered = None;
    let over = |pass| {
        file.budget()
            .is_some_and(|b| b.select(pass, expanded.root.span))
    };
    let mut selection = contract_syntax::inline::Selection::new(file, capture_callers, expanded);
    let mut pass = 0;
    loop {
        pass += 1;
        if keep.is_empty() || over(pass) {
            return None;
        }
        let retain =
            |name: &str, span, popover, instances: &[contract_syntax::Instance], parent: u32| {
                allowed_sites.as_ref().is_none_or(|sites| {
                    sites.contains_instance(name, span, popover, instances, parent)
                })
            };
        let reused = sites::published_selection(
            &mut previous,
            file,
            &keep,
            &empty_guard_props,
            allowed_sites.as_ref(),
            !nested_inputs.is_empty(),
        );
        // A selection taken from publication has no record of the names its root read.
        if reused.is_some() {
            selection = contract_syntax::inline::Selection::new(file, capture_callers, expanded);
        }
        let unfiltered_root = reused.is_none() && allowed_sites.is_none();
        let guards = empty_guard_props.clone();
        let mut select = |repeats: bool| {
            #[cfg(test)]
            EXPANSIONS.set(EXPANSIONS.get() + 1);
            let phase = contract_syntax::progress::phase("select", || {
                let places = usize::from(!repeats);
                [
                    ("pass", pass),
                    ("retained", keep.len()),
                    ("places", places),
                    ("reused", usize::from(selection.has_root())),
                ]
            });
            let (ex, mut called, errors) = selection.expand(&keep, Some(&retain), &guards, repeats);
            crate::components_inputs::bind_nested_inputs(&mut called, &keep, &nested_inputs);
            phase.end(|| ex.counts());
            file.excess().is_none().then_some((ex, called, errors))
        };
        // A pass reads only the contexts of the calls, which places that share nodes have too.
        let (mut ex, mut called, mut errors) = match reused {
            Some((ex, called)) => (ex, called, Vec::new()),
            None => select(shares)?,
        };
        let mut chains = contract_syntax::inline::CallChainInterner::new();
        // An arm that left a body took its scrollers along.
        let pruned = (!empty_guard_props.is_empty()).then(|| scrollers(&called));
        let scrollers = pruned.as_ref().unwrap_or(&around.scrollers);
        // Collect use contexts from the expanded root AND from kept component bodies (for nested DAG uses).
        let mut contexts = use_contexts(
            file,
            (&ex.root, &types.components[0]),
            &ex.instances,
            &ex.use_parents,
            &mut chains,
            &expanded.task_frames,
            &style_map,
            &svg_tint_props,
            &dimension_props,
            caller_mode,
            &optional_paint_props,
            &empty_guard_props,
            &fns,
            &untyped_actions,
            &boxed,
            &around,
            strict,
            false,
            scrollers,
        );
        // A key on another call can keep the frame of a page's component. The page's own call still
        // expands, so that its root element carries the visit's key.
        if let Some(routes) = &file.routes {
            for (name, at) in crate::components_frames::page_calls(&ex.root.view, &routes.slot) {
                let sites = contexts.get_mut(name).filter(|_| page_roots.contains(name));
                for (span, _, context, why) in sites.into_iter().flatten() {
                    if *span == at {
                        (*context, *why) = (None, Some("page-root"));
                    }
                }
            }
        }
        let mut body_called: BTreeSet<&str> = BTreeSet::new();
        let mut body_sites = Vec::new();
        let mut body_site_owner: BTreeMap<(&str, Span, u32), &str> = BTreeMap::new();
        let mut root_clean_counts: BTreeMap<&str, usize> = BTreeMap::new();
        for (&name, list) in &contexts {
            let has_a11y_tmpl = a11y_templates.contains_key(name);
            let count = list
                .iter()
                .filter(|&&(_, _, ctx, _)| ctx.is_some_and(|c| !c.a11y_merged || has_a11y_tmpl))
                .count();
            root_clean_counts.insert(name, count);
        }
        if allow_frames {
            for caller in called.iter().zip(&types.components).skip(1) {
                let c = caller.0;
                if keep.contains(&c.name) {
                    let body_insts = ex
                        .body_instances
                        .get(&c.name)
                        .map_or(&[][..], Vec::as_slice);
                    let body_parents = ex
                        .body_use_parents
                        .get(&c.name)
                        .map_or(&[][..], Vec::as_slice);
                    let body_ctxs = use_contexts(
                        file,
                        caller,
                        body_insts,
                        body_parents,
                        &mut chains,
                        &expanded.task_frames,
                        &style_map,
                        &svg_tint_props,
                        &dimension_props,
                        caller_mode,
                        &optional_paint_props,
                        &empty_guard_props,
                        &fns,
                        &untyped_actions,
                        &boxed,
                        &around,
                        strict,
                        true,
                        scrollers,
                    );
                    for (name, list) in body_ctxs {
                        body_called.insert(name);
                        for &(sp, chain, ctx, _) in &list {
                            body_sites.push((name, sp, chain, ctx, c.name.as_str()));
                            body_site_owner.insert((name, sp, chain), c.name.as_str());
                        }
                        let own = contexts.entry(name).or_default();
                        own.extend(list);
                    }
                }
            }
        }
        // Each nested call runs once per use of its parent. Admission bounds
        // the depth of this graph at 16, so each pass settles one more level.
        let mut effective_uses = root_clean_counts.clone();
        if !body_sites.is_empty() {
            for _ in 0..keep.len().min(16) {
                let mut next = root_clean_counts.clone();
                for &(callee, _, _, context, owner) in &body_sites {
                    if context
                        .is_some_and(|c| !c.a11y_merged || a11y_templates.contains_key(callee))
                    {
                        let total = next.entry(callee).or_default();
                        *total =
                            total.saturating_add(effective_uses.get(owner).copied().unwrap_or(0));
                    }
                }
                if next == effective_uses {
                    break;
                }
                effective_uses = next;
            }
        }
        let site_weight = |name: &str, spans: &[(Span, u32)], min_uses: usize| -> usize {
            spans.iter().fold(0usize, |acc, &(sp, ch)| {
                let w = match body_site_owner.get(&(name, sp, ch)) {
                    Some(&owner) => {
                        let owner_uses = effective_uses.get(owner).copied().unwrap_or(0);
                        if owner_uses >= min_uses {
                            owner_uses
                        } else {
                            1
                        }
                    }
                    None => 1,
                };
                acc.saturating_add(w)
            })
        };
        let mut next_keep = BTreeSet::new();
        let mut defs = BTreeMap::new();
        let mut site_contexts = SiteContexts::new();
        let mut site_filter = SiteFilter::new(chains);
        for name in &keep {
            let all = contexts.get(name.as_str()).map_or(&[][..], Vec::as_slice);
            if allowed_sites.is_none() {
                if let Some(cs) = census.as_deref_mut() {
                    cs.set_contexts(name, all);
                }
            }
            let has_a11y_tmpl = a11y_templates.contains_key(name);
            let c = file.components.iter().find(|c| c.name == *name);
            // Without an enclosing element, the nested call inherits its
            // caller's placement. Its shared body assumes a plain parent.
            let forwards_root = c.is_some_and(|c| matches!(c.view.as_slice(), [Node::Use { .. }]));
            let mut by_ctx: BTreeMap<ContextKey, Vec<(Span, u32)>> = BTreeMap::new();
            for &(span, chain, ctx, why) in all {
                let reason = match ctx {
                    None => why.unwrap_or("placement"),
                    Some(key) if key.a11y_merged && !has_a11y_tmpl => "missing-a11y-template",
                    Some(key) if forwards_root && key != ContextKey::default() => {
                        "forwarded-root-placement"
                    }
                    Some(key) => {
                        by_ctx.entry(key).or_default().push((span, chain));
                        continue;
                    }
                };
                if let Some(trace) = detail(&mut census) {
                    trace.site(name, span, reason);
                }
            }
            let had_valid_ctx = !by_ctx.is_empty();
            let min_uses = if single_use(name) {
                1
            } else {
                let nested = body_called.contains(name.as_str());
                c.map_or(2, |c| crate::components_frames::min_uses(c, nested))
            };
            // A single readout in a shared body is already shared. When it owns no
            // state or actions, its caller can supply the only frame it needs.
            let embedded = all.len() == 1
                && body_called.contains(name.as_str())
                && !single_use(name)
                && copied.contains(name.as_str())
                && c.is_some_and(|c| {
                    c.states.is_empty()
                        && c.actions.is_empty()
                        && c.tasks.is_empty()
                        && crate::components_frames::has_status(c)
                });
            let mut groups: Vec<(ContextKey, Vec<(Span, u32)>)> = by_ctx
                .into_iter()
                .filter(|(_, spans)| {
                    let enough =
                        !embedded && site_weight(name.as_str(), spans, min_uses) >= min_uses;
                    if !enough {
                        if let Some(trace) = detail(&mut census) {
                            trace.insufficient(name, spans);
                        }
                    }
                    enough
                })
                .collect();
            groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
            groups.truncate(2);
            if groups.is_empty() {
                if let Some(cs) = census.as_deref_mut() {
                    cs.drop_candidate(
                        name,
                        if forwards_root
                            && !had_valid_ctx
                            && all.iter().any(|(_, _, ctx, _)| {
                                ctx.is_some_and(|key| key != ContextKey::default())
                            })
                        {
                            "forwarded-root-placement"
                        } else {
                            crate::components_census::site_drop_reason(all, had_valid_ctx, false)
                        },
                    );
                }
                continue;
            }
            // Key per-occurrence disambiguation by `(span, exact_interned_chain_id)` so a tainted
            // caller of an inlined helper only forces that caller's occurrence inline. Retained
            // occurrences sharing `(span, popover_child)` must agree on the rest of their context
            // because lowering looks up `site_contexts` by `(name, span, popover_child)`.
            let variant = |c: ContextKey| ContextKey {
                popover_child: false,
                ..c
            };
            let agree = |key| {
                move |prev: &mut Option<ContextKey>| {
                    if *prev != key {
                        *prev = None;
                    }
                }
            };
            let mut occ_ctx: BTreeMap<(Span, u32), Option<ContextKey>> = BTreeMap::new();
            for &(span, chain, ctx, _) in all {
                let key = ctx.map(variant);
                occ_ctx
                    .entry((span, chain))
                    .and_modify(agree(key))
                    .or_insert(key);
            }
            let mut span_pop_ctx: BTreeMap<(Span, bool), Option<ContextKey>> = BTreeMap::new();
            let retained_ctxs: BTreeSet<ContextKey> = groups.iter().map(|&(ctx, _)| ctx).collect();
            for &(span, chain, ctx, _) in all {
                let Some(c) = ctx else {
                    continue;
                };
                if !retained_ctxs.contains(&c) {
                    continue;
                }
                if occ_ctx.get(&(span, chain)).copied().flatten() != Some(variant(c)) {
                    continue;
                }
                let key = Some(variant(c));
                span_pop_ctx
                    .entry((span, c.popover_child))
                    .and_modify(agree(key))
                    .or_insert(key);
            }
            let mut kept_any = false;
            let mut dropped = crate::components_census::site_drop_reason(all, had_valid_ctx, true);
            for (ctx, spans) in groups {
                let clean: Vec<(Span, u32)> = spans
                    .into_iter()
                    .filter(|&(sp, ch)| {
                        occ_ctx.get(&(sp, ch)).copied().flatten() == Some(variant(ctx))
                            && span_pop_ctx
                                .get(&(sp, ctx.popover_child))
                                .copied()
                                .flatten()
                                == Some(variant(ctx))
                    })
                    .collect();
                if site_weight(name.as_str(), &clean, min_uses) < min_uses {
                    continue;
                }
                if let Some(drawings) = icons.get(name.as_str()) {
                    let clean_spans: Vec<Span> = clean.iter().map(|&(sp, _)| sp).collect();
                    let bodies = called.iter().skip(1).filter(|c| keep.contains(&c.name));
                    let nodes =
                        Node::walk(&ex.root.view).chain(bodies.flat_map(|c| Node::walk(&c.view)));
                    if !drawings.repay(name, &clean_spans, nodes, options.web_target) {
                        dropped = "conditional-svg";
                        continue;
                    }
                }
                kept_any = true;
                defs.insert((name.clone(), ctx), ());
                for (sp, ch) in clean {
                    site_contexts.insert((name.clone(), sp, ctx.popover_child), ctx);
                    site_filter.insert(name.clone(), sp, ctx.popover_child, ch, ctx);
                }
            }
            if kept_any {
                next_keep.insert(name.clone());
            } else if let Some(cs) = census.as_deref_mut() {
                cs.drop_candidate(name, dropped);
            }
        }
        if allow_frames {
            let before = census.is_some().then(|| next_keep.clone());
            empty_guard_props = prune(&mut next_keep, &mut census);
            if let Some(before) = before {
                crate::components_census::record_pruned(
                    census.as_deref_mut(),
                    &before,
                    &next_keep,
                    &around.scrolled,
                );
            }
        }
        if next_keep != keep {
            if unfiltered_root && errors.is_empty() && selection.unchanged(&next_keep) {
                selection.keep_root(ex);
            } else if initial.is_none()
                && expanded.decided_arms
                && expanded.owning_arms
                && allowed_sites.is_none()
                && nested_inputs.is_empty()
                && errors.is_empty()
                && keeps(&ex)
            {
                initial = Some(Box::new((keep, (ex, called))));
            }
            unfiltered = None;
            keep = next_keep;
            allowed_sites = None;
            continue;
        }
        match site_step(
            &contexts,
            body_sites,
            allowed_sites.as_ref(),
            &site_filter,
            detail(&mut census),
        ) {
            SiteStep::Ready => {}
            SiteStep::Filter => {
                if expanded.decided_arms
                    && allowed_sites.is_none()
                    && errors.is_empty()
                    && keeps(&ex)
                {
                    unfiltered = Some(Box::new((ex, called)));
                }
                allowed_sites = Some(site_filter);
                continue;
            }
            SiteStep::Inline { names, nested } => {
                next_keep.retain(|name| !names.contains(name.as_str()));
                if allow_frames {
                    empty_guard_props = prune(&mut next_keep, &mut census);
                }
                let dropped = keep.difference(&next_keep);
                if keep.len() == next_keep.len()
                    || dropped
                        .clone()
                        .any(|name| expanded.unexpanded.contains(name))
                {
                    if let Some(cs) = census.as_deref_mut() {
                        cs.reject_all_unset(if nested {
                            "uncovered-body-site-fallback"
                        } else {
                            "site-fixpoint-fallback"
                        });
                    }
                    return None;
                }
                if let Some(cs) = census.as_deref_mut() {
                    for name in dropped {
                        let why = if !names.contains(name.as_str()) {
                            "nested-dag-pruned"
                        } else if nested {
                            "nested-parent-uncovered-body-site"
                        } else {
                            "site-fixpoint-fallback"
                        };
                        cs.drop_candidate(name, why);
                    }
                }
                if unfiltered_root && errors.is_empty() && selection.unchanged(&next_keep) {
                    selection.keep_root(ex);
                }
                unfiltered = None;
                keep = next_keep;
                allowed_sites = None;
                continue;
            }
        }
        // Lowering gives each place its own nodes.
        if ex.repeats {
            drop((ex, called));
            (ex, called, errors) = select(false)?;
        }
        let same = errors.is_empty()
            && (allow_frames
                || (ex.root.states.len() == expanded.declarations(&expanded.state_instances)
                    && ex.root.actions.len() == expanded.declarations(&expanded.action_instances)));
        if !same || defs.is_empty() {
            if let Some(cs) = census.as_deref_mut() {
                cs.reject_all_unset("expansion-mismatch-fallback");
            }
            return None;
        }
        let Ok(projected) = crate::components_frames::project_types(expanded, types, &ex) else {
            if let Some(cs) = census.as_deref_mut() {
                cs.reject_all_unset("type-projection-fallback");
            }
            // A kept call holds its `children` once, however many places draw them.
            apart.extend(repeats.into_iter().map(str::to_owned));
            return None;
        };
        return Some(Prepared {
            keep,
            empty_guard_props,
            initial,
            unfiltered,
            filter: allowed_sites,
            types: crate::components_frames::with_signatures(
                file,
                types,
                projected,
                &untyped_actions,
            ),
            expanded: ex,
            called,
            defs,
            site_contexts,
            a11y_templates,
            keyed: keyed.into_iter().map(str::to_owned).collect(),
        });
    }
}

#[cfg(test)]
std::thread_local! {
    pub(crate) static EXPANSIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
