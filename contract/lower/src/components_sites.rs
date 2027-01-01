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
            .any(|&(span, chain, ctx, _)| !covered(name, span, chain, ctx))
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
    let mut contexts = UseContexts::from([
        ("Card", vec![(span, 0, Some(ctx), None)]),
        ("Label", vec![(other, 0, Some(ctx), None)]),
    ]);
    let mut retained = SiteFilter::new(contract_syntax::inline::CallChainInterner::new());
    retained.insert("Card".into(), span, false, 0, ctx);
    retained.insert("Label".into(), other, false, 0, ctx);
    assert_eq!(
        site_step(&contexts, vec![], None, &retained, None),
        SiteStep::Ready
    );
    // Model an expansion that left a tainted call in the tree even after filtering.
    contexts
        .get_mut("Card")
        .unwrap()
        .push((Span::point(3, 1), 0, None, Some("tainted")));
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
