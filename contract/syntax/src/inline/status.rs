//! An input can carry both the answer and the identity of the request that produced it.
//! Keep the identity through forwarding. Only a component that asks for a status gets
//! a hidden input, supplied by the same read its caller would make.
use super::*;
use crate::Span;

const PREFIX: &str = "@status:";

/// The authored input whose status the hidden input `name` carries.
pub fn status_input(name: &str) -> Option<&str> {
    let (_, input) = name.strip_prefix(PREFIX)?.split_once(':')?;
    Some(input.split_once(':')?.0)
}

pub(crate) fn parameter(component: &str, input: &str, call: &str, span: Span) -> Param {
    let ty = if call == "failure" {
        TypeExpr::Option(Box::new(TypeExpr::Named("Failure".into(), span)), span)
    } else {
        TypeExpr::Named("bool".into(), span)
    };
    Param {
        // A shared caller and its child can give the same input name to different reads.
        name: format!("{PREFIX}{call}:{input}:{component}"),
        ty: Some(ty),
        span,
    }
}

#[derive(Clone)]
pub(super) enum Request {
    Read(String, Option<Expr>),
    Value(String, Span),
}

pub(super) type Inputs = BTreeMap<String, Request>;

pub(super) fn root(file: &File, source: &Component) -> subst::Resources {
    let mut resources = subst::Resources::default();
    if file.components.iter().any(|c| {
        c.injects.iter().any(|p| p.name.starts_with(PREFIX))
            || c.mutations
                .iter()
                .flat_map(|m| &m.refreshes)
                .any(|(target, _)| c.props.iter().chain(&c.injects).any(|p| &p.name == target))
    }) {
        resources.inputs = Some(Box::default());
        owned(&mut resources, source, true);
    }
    resources
}

pub(super) fn owned(resources: &mut subst::Resources, c: &Component, root: bool) {
    let Some(inputs) = &mut resources.inputs else {
        return;
    };
    for r in &c.resources {
        let target = if !root && reads_device(r) {
            hoisted(&c.name, &r.name)
        } else {
            resources.names.get(&r.name).unwrap_or(&r.name).clone()
        };
        let key = resources.visits.get(&r.name).cloned();
        let request = Request::Read(target, key);
        if let Some(name) = r.name.strip_suffix("@first") {
            inputs.insert(name.into(), request.clone());
        }
        // A reader of a store refreshes the first of two sources by its own name.
        inputs.insert(r.name.clone(), request);
    }
}

pub(super) fn request(subst: &Subst<'_, Expr>, value: &Expr) -> Option<Request> {
    let inputs = subst.resources?.inputs.as_ref()?;
    Some(match value {
        Expr::Ident(name, span) => inputs.get(name).cloned().unwrap_or_else(|| {
            Request::Value(format!("`{}`", name.split('#').next().unwrap()), *span)
        }),
        _ => Request::Value("an expression".into(), value.span()),
    })
}

pub(super) fn inputs(args: &[Attr], subst: &Subst<'_, Expr>) -> Option<Box<Inputs>> {
    subst.resources?.inputs.as_ref()?;
    let args = args
        .iter()
        .filter_map(|a| Some((a.name.clone(), request(subst, &a.value)?)));
    Some(Box::new(args.collect()))
}

pub(super) fn read(
    p: &Param,
    c: &Component,
    inputs: Option<&Inputs>,
    span: Span,
    ctx: &mut Ctx<'_>,
) -> Option<Expr> {
    let (call, input) = p.name.strip_prefix(PREFIX)?.split_once(':')?;
    let (input, _) = input.split_once(':')?;
    let request = inputs.and_then(|inputs| inputs.get(input));
    if let Some(Request::Read(name, key)) = request {
        return Some(status_call(call, name, key.as_ref(), p.span));
    }
    let (value, at) = match request {
        Some(Request::Value(value, at)) => (value.as_str(), *at),
        _ if ctx.file.prop_default(&c.name, input).is_some() => ("a default value", span),
        // The missing prop or provider has its own diagnostic.
        _ => return Some(absent(span)),
    };
    let component = c.declared_name();
    let id = match call {
        "pending" => "type-pending-argument",
        "failed" => "type-failed-argument",
        "current" => "type-current-argument",
        _ => "type-failure-argument",
    };
    ctx.refuse(
        id,
        format!("`{component}` reads `{call}({input})`, but `{input}` receives {value}. Pass a resource name directly, or declare the read with `resource`."),
        at,
    );
    Some(absent(span))
}

pub(super) fn status_call(call: &str, name: &str, key: Option<&Expr>, span: Span) -> Expr {
    let mut args = vec![Expr::Ident(name.into(), span)];
    if let Some(key) = key {
        args.push(Expr::Call(
            crate::ast::VISIT.into(),
            vec![key.clone()].into(),
            span,
        ));
    }
    Expr::Call(call.into(), args.into(), span)
}
