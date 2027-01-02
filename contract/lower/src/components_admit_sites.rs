//! Per-occurrence call-chain site filter and prop-forwarding propagation helpers
//! for compiled-once component admission.

use crate::components::ContextKey;
use crate::routes::NavPlace;
use contract_syntax::{Attr, Component, Expr, File, Node, Span};
use std::collections::{BTreeMap, BTreeSet};

/// One call that an expansion retains, as [`crate::components_admit`] finds it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct UseEntry<'a> {
    pub(crate) span: Span,
    pub(crate) chain: u32,
    pub(crate) context: Option<ContextKey>,
    /// Why the call has no context.
    pub(crate) why: Option<&'static str>,
    /// What around the call refuses it or gives it a context of its own.
    pub(crate) around: Option<Cause<'a>>,
}

/// A node around a call, with those of its attributes that can matter to the call. A report names
/// the first that is set.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Cause<'a> {
    pub(crate) node: &'a Node,
    pub(crate) attrs: &'static [&'static str],
}

pub(crate) type UseContexts<'a> = BTreeMap<&'a str, Vec<UseEntry<'a>>>;

/// Which calls the next expansion retains, per occurrence.
/// Chains are interned as `(parent_id, call_span)` in `chains`, so every occurrence key is
/// `(component, span, popover_child, chain_id)` with zero `Vec<Span>` cloning.
#[derive(Debug, Clone)]
pub(crate) struct SiteFilter {
    chains: contract_syntax::inline::CallChainInterner,
    sites: BTreeMap<(String, Span, bool, u32), ContextKey>,
    /// Every call that a pass has examined. One inside a call that the last pass refused is new in
    /// the next expansion, and has to be retained there to be examined.
    examined: BTreeSet<(Span, u32)>,
}

impl SiteFilter {
    /// The filter of a pass over `contexts`, whose chains `chains` holds. It starts from those that
    /// the `previous` one numbered.
    pub(crate) fn new(
        previous: Option<&SiteFilter>,
        chains: contract_syntax::inline::CallChainInterner,
        contexts: &UseContexts<'_>,
    ) -> Self {
        let mut examined = previous.map_or_else(BTreeSet::new, |f| f.examined.clone());
        examined.extend(contexts.values().flatten().map(|u| (u.span, u.chain)));
        Self {
            chains,
            sites: BTreeMap::new(),
            examined,
        }
    }

    pub(crate) fn chains(&self) -> &contract_syntax::inline::CallChainInterner {
        &self.chains
    }

    pub(crate) fn insert(
        &mut self,
        name: String,
        span: Span,
        popover: bool,
        chain: u32,
        ctx: ContextKey,
    ) {
        self.sites.insert((name, span, popover, chain), ctx);
    }

    pub(crate) fn get(
        &self,
        name: &str,
        span: Span,
        popover: bool,
        chain: u32,
    ) -> Option<ContextKey> {
        self.sites
            .get(&(name.to_owned(), span, popover, chain))
            .copied()
    }

    /// Whether the next expansion retains this call: it can share, or no pass has examined it.
    /// Without a `parent`, whether that holds wherever the call stands.
    pub(crate) fn retains(
        &self,
        name: &str,
        span: Span,
        popover: bool,
        instances: &[contract_syntax::Instance],
        parent: Option<u32>,
    ) -> bool {
        let shares = |chain| self.get(name, span, popover, chain).is_some();
        let Some(parent) = parent else {
            let mut examined = self.examined.range((span, 0)..=(span, u32::MAX));
            return examined.all(|&(_, chain)| shares(chain));
        };
        self.chains
            .lookup_instance(instances, parent)
            .filter(|&chain| self.examined.contains(&(span, chain)))
            .is_none_or(shares)
    }
}

/// Two passes can intern the same chains in different orders.
impl PartialEq for SiteFilter {
    fn eq(&self, other: &Self) -> bool {
        let ids = self.chains.ids_of(&other.chains);
        self.sites.len() == other.sites.len()
            && self.examined.len() == other.examined.len()
            && other.examined.iter().all(|&(span, chain)| {
                ids[chain as usize].is_some_and(|id| self.examined.contains(&(span, id)))
            })
            && other
                .sites
                .iter()
                .all(|((name, span, popover, chain), ctx)| {
                    ids[*chain as usize]
                        .is_some_and(|id| self.get(name, *span, *popover, id) == Some(*ctx))
                })
    }
}

impl Eq for SiteFilter {}

/// Components that satisfy `direct`, or forward their own `children` into the `children` of a
/// component in the set.
pub(crate) fn holding_slot_wrappers<'a>(
    components: &'a [Component],
    direct: impl Fn(&Component) -> bool,
) -> BTreeSet<&'a str> {
    let mut held: BTreeSet<&str> = components
        .iter()
        .filter(|c| direct(c))
        .map(|c| c.name.as_str())
        .collect();
    loop {
        let before = held.len();
        for c in components {
            if held.contains(c.name.as_str()) {
                continue;
            }
            let forwards = Node::walk(&c.view).any(|n| {
                matches!(n, Node::Use { name, children, .. }
                    if held.contains(name.as_str())
                        && Node::walk(children).any(|k| matches!(k, Node::Children { .. })))
            });
            if forwards {
                held.insert(c.name.as_str());
            }
        }
        if held.len() == before {
            break;
        }
    }
    held
}

fn scoped_calls(c: &Component, mut visit: impl FnMut(&str, &[Attr], &[&str])) {
    let mut work: Vec<(&Node, Vec<&str>)> = c.view.iter().map(|n| (n, Vec::new())).collect();
    while let Some((node, shadowed)) = work.pop() {
        if let Node::Use { name, args, .. } = node {
            visit(name, args, &shadowed);
        }
        for (kids, binds) in node.scoped_child_lists() {
            let mut next = shadowed.clone();
            next.extend(binds.iter());
            for kid in kids {
                work.push((kid, next.clone()));
            }
        }
    }
}

/// Apply the same scope and result checks when collecting obligations and checking a call.
pub(crate) fn propagate_dimension_props(
    file: &contract_syntax::File,
    keep: &BTreeSet<String>,
    props: &mut crate::components_svg_tint::StyleProps,
    fns: &BTreeMap<&str, &contract_syntax::FnDecl>,
) {
    if props.is_empty() {
        return;
    }
    loop {
        let mut changed = false;
        for c in file
            .components
            .iter()
            .skip(1)
            .filter(|c| keep.contains(&c.name))
        {
            let mut forwarded = Vec::new();
            scoped_calls(c, |name, args, shadowed| {
                let Some(required) = props.get(name) else {
                    return;
                };
                for arg in args {
                    let Some(&kind) = required.get(&arg.name) else {
                        continue;
                    };
                    let mark = forwarded.len();
                    if !crate::components_svg_tint::proved_string_expr(
                        &arg.value,
                        fns,
                        kind,
                        Some(c),
                        shadowed,
                        &mut |prop| {
                            forwarded.push((prop.to_owned(), kind));
                            true
                        },
                        0,
                    ) {
                        forwarded.truncate(mark);
                    }
                }
            });
            for (prop, kind) in forwarded {
                let own = props.entry(c.name.clone()).or_default();
                if own.get(&prop).is_none_or(|&old| old < kind) {
                    own.insert(prop, kind);
                    changed = true;
                }
            }
        }
        if !changed {
            return;
        }
    }
}

pub(crate) type Selection = (contract_syntax::Expanded, Vec<Component>);

/// Whether at least half of the calls of the checked view are repeats. Only then are passes that
/// share nodes worth the expansion of every place that has to follow them.
pub(crate) fn mostly_repeats(ex: &contract_syntax::Expanded) -> bool {
    // The first instance is the page itself.
    let held = ex.instances.len() - 1;
    let places: usize = (1..=held).map(|at| ex.times(at)).sum();
    ex.repeats && places >= 2 * held
}

/// The largest selection, in nodes, that stays in memory beside another to save its expansion.
const KEPT_NODES: usize = 16_384;

/// Whether a selection is small enough to stay beside the next, and has the nodes of each place.
pub(crate) fn keeps(ex: &contract_syntax::Expanded) -> bool {
    !ex.repeats && Node::walk(&ex.root.view).nth(KEPT_NODES).is_none()
}

/// A removed element tree adds no calls, declarations or region tags. Keep the
/// expanded calls and their argument substitutions, then check their contexts again.
pub(crate) fn prune_elements(
    file: &contract_syntax::File,
    keep: &BTreeSet<String>,
    (mut ex, called): Selection,
) -> Option<Selection> {
    use contract_syntax::inline::settled;
    if ex.folded_arms || ex.too_large {
        return None;
    }
    // Shared bodies can fold conditions independently of the expanded root.
    if crate::components_admit::shared_constant(&called, keep) {
        return None;
    }
    let mut written = BTreeMap::new();
    for node in file.components.iter().flat_map(|c| Node::walk(&c.view)) {
        if let Node::When {
            span,
            cond,
            then,
            otherwise,
            ..
        } = node
        {
            if written.insert(*span, (cond, then, otherwise)).is_some() {
                return None;
            }
        }
    }
    let elements = |nodes: &[Node]| Node::walk(nodes).all(|n| matches!(n, Node::Element { .. }));
    let mut pending: Vec<_> = ex.root.view.iter_mut().collect();
    while let Some(node) = pending.pop() {
        if let Node::When {
            cond,
            then,
            otherwise,
            span,
            ..
        } = node
        {
            if let Some(on) = settled(cond) {
                let dead = if on { &mut *otherwise } else { &mut *then };
                if let Some((original, yes, no)) = written.get(span) {
                    if settled(original).is_none() {
                        if !elements(if on { no } else { yes }) || !elements(dead) {
                            return None;
                        }
                        dead.clear();
                    }
                } else if !dead.is_empty() {
                    return None;
                }
            }
        }
        if let Node::Element { children, .. } = node {
            pending.extend(children);
        } else {
            pending.extend(node.child_lists_mut().flatten());
        }
    }
    ex.decided_arms = false;
    ex.owning_arms = false;
    Some((ex, called))
}

#[test]
fn half_of_the_calls_being_repeats_is_enough() {
    for (others, shares) in [(0, true), (1, false)] {
        let others = "      Leaf()\n".repeat(others);
        let source = format!(
            "component App
  state n = 0
  view
    column
      Three(n=n)
        Leaf()
{others}component Three(n: number)
  slot
  view
    if n > 0
      if n == 1
        children
      else
        children
    else
      children
component Leaf
  view
    text \"leaf\"
"
        );
        let file = contract_syntax::parse(&source).unwrap();
        let none = BTreeSet::new();
        let (checked, errors) =
            contract_syntax::inline::expand_checked_selective(&file, true, &none, true);
        assert!(errors.is_empty() && checked.repeats, "{errors:?}");
        // Four calls with two repeats, then five.
        assert_eq!(mostly_repeats(&checked), shares);
    }
}

#[test]
fn reusing_a_route_bar_matches_fresh_expansion() {
    use contract_syntax::inline::{expand, expand_selective_sites};
    let source = r#"component App:
  view:
    main:
      Screen(back=true)
      Screen(back=false)
component Screen(back: bool):
  view:
    column navigationKey="home":
      header:
        if !back:
          text "Next"
        else:
          text "Back"
        if true:
          text "Always"
        else:
          text "Still checked"
component Title:
  view:
    text "Next"
"#;
    for (body, reusable) in [("text \"Next\"", true), ("Title()", false)] {
        let file = contract_syntax::parse(&source.replacen("text \"Next\"", body, 1)).unwrap();
        let mut checked = expand(&file).unwrap();
        assert!(checked.decided_arms);
        let keep = BTreeSet::new();
        let select = |ex: &contract_syntax::Expanded| {
            let (root, called, errors) = expand_selective_sites(&file, &keep, None, true, ex);
            assert!(errors.is_empty());
            (root, called)
        };
        let cached = prune_elements(&file, &keep, select(&checked));
        assert_eq!(cached.is_some(), reusable);
        if let Some(reused) = cached {
            checked.owning_arms = false;
            assert_eq!(reused, select(&checked));
        }
    }
}

/// Attributes that name another element by its `id`.
pub(crate) const ID_REFS: &[&str] = &[
    "aria-activedescendant",
    "aria-controls",
    "aria-describedby",
    "aria-details",
    "aria-labelledby",
    "commandfor",
    "popovertarget",
];

pub(crate) fn attrs_of(n: &Node) -> impl Iterator<Item = &Attr> {
    let attrs = match n {
        Node::Element { attrs, .. } => &attrs[..],
        _ => &[],
    };
    attrs.iter()
}

/// The components that `holds` accepts, and those that call one.
pub(crate) fn holding(
    components: &[Component],
    holds: impl Fn(&Component) -> bool,
) -> BTreeSet<&str> {
    let names = components.iter().filter(|c| holds(c));
    let mut found: BTreeSet<_> = names.map(|c| c.name.as_str()).collect();
    loop {
        let before = found.len();
        for c in components {
            let calls =
                |n: &Node| matches!(n, Node::Use { name, .. } if found.contains(name.as_str()));
            if Node::walk(&c.view).any(calls) {
                found.insert(c.name.as_str());
            }
        }
        if found.len() == before {
            return found;
        }
    }
}

/// The components that those which `holds` accepts call directly.
pub(crate) fn called_by(
    components: &[Component],
    holds: impl Fn(&Component) -> bool,
) -> BTreeSet<&str> {
    let callers = components.iter().filter(|c| holds(c));
    callers
        .flat_map(crate::components_frames::direct_use_targets)
        .collect()
}

fn scrolls(n: &Node) -> bool {
    matches!(n, Node::Element { tag, .. } if crate::components_frames::is_scroller(tag))
}

pub(crate) fn scrollers(components: &[Component]) -> BTreeSet<&str> {
    holding(components, |c| Node::walk(&c.view).any(scrolls))
}

/// Whether `n` is a scroller, or a box that an `overflow` of its own or of its class can scroll.
pub(crate) fn may_scroll<'s>(n: &Node, style: &dyn Fn(&str) -> Option<&'s [Attr]>) -> bool {
    let overflow = |a: &Attr| a.name == "style" || a.name.contains("overflow");
    let classed = |a: &Attr| {
        a.name == "class"
            && crate::class::rows(std::slice::from_ref(a), style, &[]).map_or(true, |class| {
                class.is_some_and(|(_, rows)| rows.iter().any(overflow))
            })
    };
    scrolls(n) || attrs_of(n).any(|a| overflow(a) || classed(a))
}

/// The components whose first scroller depends on the call. A copy can discard an arm after
/// substituting the caller's props, so such a call stays inline in a route with a grouped list,
/// which takes its background from the first scroller.
#[derive(Default)]
pub(crate) struct RouteChoices<'a> {
    names: BTreeSet<&'a str>,
    /// The components with a grouped list.
    grouped: BTreeSet<&'a str>,
}

impl<'a> RouteChoices<'a> {
    pub(crate) fn new(file: &'a File) -> Self {
        let components = &file.components;
        let grouped = holding(components, |c| Node::walk(&c.view).any(is_grouped_list));
        if file.routes.is_none() || grouped.is_empty() {
            return Self::default();
        }
        let style = |name: &str| {
            let found = file.styles.iter().find(|s| s.name == name)?;
            Some(&found.attrs[..])
        };
        let scrolling = holding(components, |c| {
            Node::walk(&c.view).any(|n| may_scroll(n, &style))
        });
        let names = holding(components, |c| {
            scrolling.contains(c.name.as_str()) && !NavPlace::stable_scroller(&c.view)
        });
        Self { names, grouped }
    }

    pub(crate) fn has(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    /// Whether `n` is a route that can take its background from a grouped list in it.
    pub(crate) fn read_by(&self, n: &Node) -> bool {
        let grouped = |n: &Node| match n {
            Node::Use { name, .. } => self.grouped.contains(name.as_str()),
            n => is_grouped_list(n),
        };
        !self.names.is_empty()
            && attrs_of(n).any(|a| a.name == "navigationKey")
            && Node::walk(std::slice::from_ref(n)).any(grouped)
    }
}

fn is_grouped_list(n: &Node) -> bool {
    matches!(n, Node::Element { tag, attrs, .. } if NavPlace::grouped_list(tag, attrs))
}

/// Whether a scroller inside `n` lowers by what `n` says: it covers the sides of a window, or
/// is the scroller of its route.
pub(crate) fn places_scroller(n: &Node, styles: &BTreeMap<&str, &[Attr]>) -> bool {
    let Node::Element { attrs, .. } = n else {
        return false;
    };
    let places = |a: &Attr| {
        a.name.starts_with("-exact-safe-area")
            || matches!(a.name.as_str(), "navigationScroll" | "viewport-fit")
    };
    attrs.iter().any(|a| {
        places(a)
            || a.name == "class"
                && (a.value.walk()).any(|e| {
                    matches!(e, Expr::Ident(style, _)
                        if styles.get(style.as_str()).is_some_and(|rows| rows.iter().any(places)))
                })
    })
}

/// Whether an element's `class=` or own attributes set `name` to literal `value`.
pub(crate) fn attr_is_literal(
    attrs: &[Attr],
    styles: &BTreeMap<&str, &[Attr]>,
    name: &str,
    expected: &str,
) -> bool {
    if let Some(a) = attrs.iter().rev().find(|a| a.name == name) {
        return matches!(&a.value, Expr::Str(s, _) if s == expected);
    }
    let Some(Expr::Ident(class_name, _)) =
        attrs.iter().find(|a| a.name == "class").map(|a| &a.value)
    else {
        return false;
    };
    styles
        .get(class_name.as_str())
        .and_then(|rows| rows.iter().rev().find(|a| a.name == name))
        .is_some_and(|a| matches!(&a.value, Expr::Str(s, _) if s == expected))
}

/// Whether a `list` lowers by the element at the root of its rows, which a call hides: a
/// virtualized list reads its size and margins, and `reorderdrop` the size of a tile.
pub(crate) fn reads_rows(tag: &str, attrs: &[Attr]) -> bool {
    tag == "list"
        && attrs.iter().any(|a| match a.name.as_str() {
            "virtualized" => !matches!(a.value, Expr::Bool(false, _)),
            "reorderdrop" => true,
            _ => false,
        })
}
