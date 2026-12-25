//! The refusals of a component use: a missing provider or prop, and recursion.
use super::*;

#[cold]
pub(super) fn refuse_missing_injects<'a>(
    c: &'a Component,
    span: crate::Span,
    ctx: &mut Ctx<'a>,
    missing: Vec<usize>,
) {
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
