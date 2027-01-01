use super::*;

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
