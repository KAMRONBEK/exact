//! The refusals of a component use: a missing provider or prop, and recursion.
use super::*;

#[cold]
pub(super) fn refuse_missing_injects<'a>(
    c: &'a Component,
    span: crate::Span,
    ctx: &mut Ctx<'a>,
    missing: Vec<usize>,
) {
    let mut missing = missing;
    let asks = |&i: &usize| c.injects[i].name == visit_visible::VISIT_VISIBLE_INPUT;
    if let Some(i) = missing.iter().copied().find(asks) {
        let name = c.declared_name();
        ctx.refuse(
            "syntax-visit-visible",
            format!(
                "`visitVisible()` asks about a page that an `outlet` shows, and `{name}` is also used outside of one. Use `{name}` only on the page of a declared route, or pass the condition as a prop"
            ),
            c.injects[i].span,
        );
        missing.retain(|m| *m != i);
        if missing.is_empty() {
            return;
        }
    }
    let (at, absent) = ctx
        .missing_injects
        .entry((span, c.name.as_str()))
        .or_insert_with(|| {
            let at = ctx.errors.len();
            ctx.errors.push(SyntaxError {
                id: "syntax-missing-provide",
                message: String::new(),
                span,
            });
            (at, BTreeSet::new())
        });
    let previous = absent.len();
    absent.extend(missing);
    if previous == absent.len() {
        return;
    }
    let list = |suffix: &str| {
        absent
            .iter()
            .map(|&i| format!("`{}{suffix}`", c.injects[i].name))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let names = list("");
    let bindings = list(" = …");
    if previous > 0 {
        ctx.errors[*at].message = format!(
            "`{}` injects {names}. Each is missing on at least one path to this use. \
             Supply {bindings} in a `provide` section on every path.",
            c.name
        );
        return;
    }
    let them = if absent.len() == 1 { "it" } else { "them" };
    if std::ptr::eq(c, &ctx.file.components[0]) {
        ctx.errors[*at].message = format!(
            "`{0}` injects {names}, and no component is above the app's root: \
             write a default after the type, or use `{0}` in a component that provides {them}",
            c.name
        );
        return;
    }
    ctx.errors[*at].message = format!(
        "`{}` injects {names}, and no component above this use provides {them}: \
         in this component or one that uses it, write a `provide` section with \
         {bindings} indented under it",
        c.name,
    );
}

/// Refuse a use of `name`, which `ctx.path` holds at `at`.
#[cold]
pub(super) fn refuse_recursion(ctx: &mut Ctx<'_>, name: &str, at: usize, span: crate::Span) {
    let via = match &ctx.path[at + 1..] {
        [] => String::new(),
        names => format!(
            " (through {})",
            names
                .iter()
                .map(|n| format!("`{n}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    };
    ctx.refuse(
        "syntax-inline-depth",
        format!("component `{name}` uses itself{via}: a component cannot recurse; draw a tree's levels as rows of a `for` over its flattened list"),
        span,
    );
}

#[cold]
#[inline(never)]
pub(super) fn refuse_missing_props(
    c: &Component,
    args: &[Attr],
    span: crate::Span,
    ctx: &mut Ctx<'_>,
) {
    let mut effective = args.to_vec();
    fill_prop_defaults(ctx.file, c, &mut effective);
    ctx.refuse(
        "syntax-missing-prop",
        c.missing_props_message(&effective),
        span,
    );
}

/// Refuse a use where the nearest binding with the name of an injected store is not that store,
/// and return the names refused. A store further out with the name is another instance.
pub(super) fn refuse_stores<'a>(
    c: &'a Component,
    span: crate::Span,
    ctx: &mut Ctx<'a>,
) -> Vec<&'a str> {
    let mut refused = Vec::new();
    for injected in &c.stores.injected {
        let nearest = (ctx.provides.iter().rev()).find(|b| b.name == injected.alias);
        let found = nearest.map(|b| crate::stores::store_of(&b.value));
        if found == Some(Some(injected.store.as_str())) {
            continue;
        }
        let (alias, name) = (&injected.alias, c.declared_name());
        let store = ctx.file.store_name(&injected.store);
        let why = match found {
            None => format!("no component above this use provides one. Write `store {alias} = {store}(…)` and `provide: {alias}` in the component above it that should own it"),
            Some(None) => format!("the nearest `provide` of `{alias}` is a value, not a store. Rename one"),
            Some(Some(other)) => format!("the nearest `provide` of `{alias}` is a `{}`. Rename one of the two", ctx.file.store_name(other)),
        };
        let asks = match &injected.via {
            Some(via) => format!("owns the store `{via}`, which injects"),
            None => "injects".to_owned(),
        };
        let message = format!("`{name}` {asks} `{alias}: {store}`, and {why}");
        ctx.refuse("syntax-store-inject", message, span);
        refused.push(alias.as_str());
    }
    refused
}

/// Whether the inject `name` is a read of one of the stores `absent`.
pub(super) fn of_stores(c: &Component, absent: &[&str], name: &str) -> bool {
    let stores = || (c.stores.injected.iter()).filter(|i| absent.contains(&i.alias.as_str()));
    !absent.is_empty() && stores().any(|i| i.reads.iter().any(|read| read.name(&i.alias) == name))
}
