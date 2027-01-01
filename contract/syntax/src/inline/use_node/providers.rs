use super::*;

#[cfg(test)]
mod tests;

#[derive(Clone)]
pub(in crate::inline) struct Provided {
    pub(in crate::inline) name: String,
    pub(in crate::inline) value: Expr,
    pub(in crate::inline) origin: Origin,
    request: Option<status::Request>,
}

#[derive(Clone, Copy, PartialEq)]
pub(in crate::inline) enum Origin {
    View,
    Slot(usize),
    Fallback,
}

impl Provided {
    /// Lets the components on a visit ask whether it is on screen.
    pub(in crate::inline) fn visit_visible(visit: &super::RouteVisit, span: crate::Span) -> Self {
        Self {
            name: visit_visible::VISIT_VISIBLE_INPUT.into(),
            value: visit_visible::provided(visit, span),
            origin: Origin::View,
            request: None,
        }
    }

    pub(super) fn new(b: &Binding, subst: &mut Subst<'_, Expr>, origin: Origin) -> Self {
        Self {
            name: b.name.clone(),
            value: subst_expr(&b.expr, subst),
            origin,
            request: status::request(subst, &b.expr),
        }
    }
}

/// Providers bypass view placement. Share repeated reads before substitution,
/// including a derive that gives an injected record a local name. An expression
/// past the placement budgets, such as a large static table, stays as written.
pub(super) fn place(
    bindings: &[Binding],
    origin: Origin,
    c: &Component,
    subst: &mut Subst<'_, Expr>,
    shared: &BTreeSet<String>,
    ctx: &Ctx<'_>,
) -> Vec<Provided> {
    let inputs = std::cell::OnceCell::new();
    let place = |b: &Binding| {
        if !matches!(&b.expr, Expr::Call(n, ..) if ctx.records.contains(n))
            && !matches!(&b.expr, Expr::RecordUpdate { .. })
        {
            return Provided::new(b, subst, origin);
        }
        let names = inputs.get_or_init(|| {
            let mut names = shared.clone();
            for d in &c.derives {
                if let Some(e) = subst.map().get(&d.name) {
                    if computed(e) && shared_reads::shareable(e, ctx) {
                        names.insert(d.name.clone());
                    }
                }
            }
            names
        });
        let Ok(expr) = derives::share_props(&b.expr, names, &c.name) else {
            return Provided::new(b, subst, origin);
        };
        Provided {
            name: b.name.clone(),
            value: subst_expr(&expr, subst),
            origin,
            request: status::request(subst, &b.expr),
        }
    };
    bindings.iter().map(place).collect()
}

pub(in crate::inline) fn root_providers(
    ctx: &mut Ctx<'_>,
    subst: &mut Subst<'_, Expr>,
    app_root: bool,
) {
    for b in &ctx.file.components[0].provides {
        let origin = if app_root && ctx.file.is_preview_fallback(b) {
            Origin::Fallback
        } else {
            Origin::View
        };
        ctx.provides.push(Provided::new(b, subst, origin));
    }
}

/// Inline uses substitute these values. Shared uses pass them as arguments.
pub(in crate::inline) fn bind_injects<'a>(
    c: &'a Component,
    span: crate::Span,
    ctx: &mut Ctx<'a>,
    typed: bool,
    mut inputs: Option<&mut status::Inputs>,
    mut bind: impl FnMut(String, Expr),
) {
    let mut missing = Vec::new();
    for (index, p) in c.injects.iter().enumerate() {
        if let Some(value) = status::read(p, c, inputs.as_deref(), span, ctx) {
            bind(p.name.clone(), value);
            continue;
        }
        let action = p.ty.as_ref().is_some_and(is_action);
        let provided = ctx
            .provides
            .iter()
            .rev()
            .find(|b| b.name == p.name && (action || b.origin != Origin::Fallback));
        if let (Some(inputs), Some(source)) = (
            inputs.as_deref_mut(),
            provided.and_then(|b| b.request.as_ref()),
        ) {
            inputs.insert(p.name.clone(), source.clone());
        }
        let supplied = provided.map(|b| b.value.clone());
        let value = input_value(ctx, c, p, supplied, typed).unwrap_or_else(|| {
            missing.push(index);
            absent(span)
        });
        bind(p.name.clone(), value);
    }
    if !missing.is_empty() {
        refuse_missing_injects(c, span, ctx, missing);
    }
}
