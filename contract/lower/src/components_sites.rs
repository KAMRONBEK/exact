//! Which calls of a component can share its body, when an expansion has shown their contexts.
use super::*;

#[derive(Debug, PartialEq)]
pub(super) enum SiteStep<'a> {
    Ready,
    Filter,
    Inline {
        names: BTreeSet<&'a str>,
        nested: bool,
    },
}

pub(super) fn site_step<'a>(
    contexts: &UseContexts<'a>,
    body_sites: Vec<(&str, Span, u32, Option<ContextKey>, &'a str)>,
    allowed: Option<&SiteFilter>,
    sites: &SiteFilter,
    mut detail: Option<&mut crate::components_costs::Detail>,
) -> SiteStep<'a> {
    let covered = |name: &str, span, chain: u32, ctx: Option<ContextKey>| {
        ctx.is_some_and(|c| sites.get(name, span, c.popover_child, chain) == Some(c))
    };
    // A nested call needs its caller's context. Reconsider the child after
    // expanding the parent, which may expose other shareable calls.
    let mut uncovered = BTreeSet::new();
    for (name, span, chain, ctx, owner) in body_sites {
        if !covered(name, span, chain, ctx) {
            if let Some(trace) = detail.as_deref_mut() {
                trace.uncovered(owner, name, span);
            }
            uncovered.insert(owner);
        }
    }
    if !uncovered.is_empty() {
        return SiteStep::Inline {
            names: uncovered,
            nested: true,
        };
    }
    for (&name, list) in contexts {
        if list
            .iter()
            .any(|site| !covered(name, site.span, site.chain, site.context))
        {
            if uncovered.is_empty() && allowed != Some(sites) {
                return SiteStep::Filter;
            }
            uncovered.insert(name);
        }
    }
    if uncovered.is_empty() {
        SiteStep::Ready
    } else {
        SiteStep::Inline {
            names: uncovered,
            nested: false,
        }
    }
}

#[test]
fn a_stalled_site_filter_inlines_only_the_uncovered_component() {
    let ctx = ContextKey::default();
    let span = Span::point(1, 1);
    let other = Span::point(2, 1);
    let call = |span, context| UseEntry {
        span,
        chain: 0,
        context,
        why: None,
        around: None,
    };
    let third = Span::point(3, 1);
    let mut contexts = UseContexts::from([
        ("Card", vec![call(span, Some(ctx))]),
        ("Label", vec![call(other, Some(ctx))]),
    ]);
    let chains = contract_syntax::inline::CallChainInterner::new();
    let mut retained = SiteFilter::new(None, chains, &contexts);
    retained.insert("Card".into(), span, false, 0, ctx);
    retained.insert("Label".into(), other, false, 0, ctx);
    assert_eq!(
        site_step(&contexts, vec![], None, &retained, None),
        SiteStep::Ready
    );
    // Model an expansion that left a tainted call in the tree even after filtering.
    contexts.get_mut("Card").unwrap().push(call(third, None));
    assert_eq!(
        site_step(&contexts, vec![], None, &retained, None),
        SiteStep::Filter
    );
    assert_eq!(
        site_step(&contexts, vec![], Some(&retained), &retained, None),
        SiteStep::Inline {
            names: ["Card"].into(),
            nested: false
        }
    );
}

pub(super) fn published_selection(
    previous: &mut Option<Prepared>,
    file: &File,
    keep: &BTreeSet<String>,
    empty_guard_props: &BTreeMap<String, BTreeSet<String>>,
    allowed_sites: Option<&SiteFilter>,
    nested: bool,
) -> Option<Selection> {
    // Recheck admission on the published tree. Only an identical set of
    // calls and site filter can use the earlier argument substitutions.
    let cached = if let Some(p) = previous.take_if(|p| {
        p.keep == *keep
            && p.empty_guard_props == *empty_guard_props
            && p.filter.as_ref() == allowed_sites
    }) {
        Some((p.expanded, p.called))
    } else {
        previous.as_mut().and_then(|p| {
            if allowed_sites.is_some() {
                return None;
            }
            if p.keep == *keep && p.empty_guard_props == *empty_guard_props {
                return p.unfiltered.take().map(|s| *s);
            }
            if !empty_guard_props.is_empty() || nested {
                return None;
            }
            p.initial.take_if(|s| s.0 == *keep).map(|s| s.1)
        })
    };
    cached.and_then(|selection| prune_elements(file, keep, selection))
}

/// One call in a retained fill can stand for several places in the checked
/// view. Count them together only when they all belong to the same caller.
#[derive(Default)]
pub(super) struct Uses<'a> {
    pub total: usize,
    single: Option<&'a contract_syntax::Instance>,
}

pub(super) fn use_counts(expanded: &contract_syntax::Expanded) -> BTreeMap<&str, Uses<'_>> {
    let mut counts = BTreeMap::<&str, Uses>::new();
    for (at, site) in expanded.instances.iter().enumerate().skip(1) {
        let uses = counts.entry(&site.component).or_default();
        if uses.total == 0 {
            uses.single = Some(site);
        } else if let Some(first) = uses.single {
            if first.parent != site.parent || first.call != site.call {
                uses.single = None;
            }
        }
        uses.total += expanded.times(at);
    }
    counts
}

/// A retained call draws its fill once per live outlet. The checked
/// expansion also visits dead arms to report errors in them.
fn live<'a, 'b>(
    view: &'a [Node],
    draws: &'b BTreeMap<&'b str, usize>,
) -> impl Iterator<Item = (&'a Node, usize)> + use<'a, 'b> {
    let mut pending = vec![(view, 1usize)];
    std::iter::from_fn(move || loop {
        let (nodes, places) = pending.pop()?;
        let Some((node, rest)) = nodes.split_first() else {
            continue;
        };
        if !rest.is_empty() {
            pending.push((rest, places));
        }
        match node {
            Node::Use {
                name,
                children,
                span,
                ..
            } => {
                if !children.is_empty() {
                    let count = draws.get(name.as_str()).copied().unwrap_or(1);
                    pending.push((Node::fill_of(children, *span), places.saturating_mul(count)));
                }
            }
            Node::When {
                cond,
                then,
                otherwise,
                ..
            } => {
                let on = contract_syntax::inline::settled(cond);
                if on != Some(false) {
                    pending.push((then, places));
                }
                if on != Some(true) {
                    pending.push((otherwise, places));
                }
            }
            _ => pending.extend(node.child_lists().map(|kids| (kids, places))),
        }
        return Some((node, places));
    })
}

pub(super) fn fill_places<'a>(
    root: &'a Component,
    called: &[Component],
    repeats: &BTreeSet<&str>,
    keep: &BTreeSet<String>,
    uses: &BTreeMap<&str, Uses<'_>>,
) -> BTreeMap<&'a str, usize> {
    let mut places = BTreeMap::new();
    if !repeats.iter().any(|name| keep.contains(*name)) {
        return places;
    }
    let mut draws = BTreeMap::new();
    for c in called.iter().filter(|c| repeats.contains(c.name.as_str())) {
        let count = live(&c.view, &BTreeMap::new())
            .filter(|(n, _)| matches!(n, Node::Children { .. }))
            .count();
        draws.insert(c.name.as_str(), count);
    }
    for (node, count) in live(&root.view, &draws) {
        if let Node::Use { name, span, .. } = node {
            if let Some(u) = uses
                .get(name.as_str())
                .filter(|u| count > 1 && u.single.is_some_and(|s| s.call == *span))
            {
                places.insert(name.as_str(), count.min(u.total));
            }
        }
    }
    places
}

pub(super) fn root_counts<'a>(
    contexts: &UseContexts<'a>,
    a11y_templates: &BTreeMap<String, Option<Expr>>,
) -> BTreeMap<&'a str, usize> {
    let mut root_clean_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for (&name, list) in contexts {
        let has_a11y_tmpl = a11y_templates.contains_key(name);
        let count = list
            .iter()
            .filter(|site| {
                site.context
                    .is_some_and(|c| !c.a11y_merged || has_a11y_tmpl)
            })
            .count();
        root_clean_counts.insert(name, count);
    }
    root_clean_counts
}
