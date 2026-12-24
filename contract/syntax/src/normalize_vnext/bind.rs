//! `bind=` on controls, keyed lists and component calls (LLP 1259.003).

use crate::ast::{Attr, Component, Expr, Node, Stmt, TypeExpr};
use crate::parser::SyntaxError;
use std::collections::{BTreeMap, BTreeSet};

const LIST_PRESS: &str = "@__list_press";

/// Each component's value prop, setter prop and payload type.
pub(super) type ComponentPairs = BTreeMap<String, (String, String, TypeExpr)>;

/// Lower a binding in the component that owns the state, before expansion (LLP 1259.003).
pub(super) fn desugar_binds(c: &mut Component, pairs: &ComponentPairs) -> Result<(), SyntaxError> {
    let mut bindings = Bindings {
        pairs,
        states: c.states.iter().map(|s| s.name.as_str()).collect(),
        setters: BTreeMap::new(),
        list_press: None,
    };
    bindings.nodes(&mut c.view)?;
    c.actions.extend(bindings.setters.into_values());
    c.actions
        .extend(bindings.list_press.map(|span| crate::Action {
            name: LIST_PRESS.into(),
            params: vec![],
            requires: vec![],
            body: vec![],
            span,
        }));
    Ok(())
}

struct Bindings<'a> {
    pairs: &'a ComponentPairs,
    states: BTreeSet<&'a str>,
    setters: BTreeMap<(String, String), crate::Action>,
    list_press: Option<crate::Span>,
}

impl Bindings<'_> {
    fn expand(
        &mut self,
        attrs: &mut Vec<Attr>,
        pos: usize,
        prop: &str,
        event: &str,
        ty: &TypeExpr,
    ) -> Result<(), SyntaxError> {
        let bind = &mut attrs[pos];
        let span = bind.span;
        let (base, field) = match &bind.value {
            Expr::Member(base, field, _) => (base.as_ref(), Some(field)),
            value => (value, None),
        };
        let invalid = || {
            bind_error(
                span,
                "`bind=` needs a state of this component or a field of that state. \
                For other values, pass the value and an explicit setter",
            )
        };
        let Expr::Ident(slot, _) = base else {
            return Err(invalid());
        };
        if !self.states.contains(slot.as_str()) {
            return Err(invalid());
        }
        let path = field.map_or_else(|| slot.clone(), |name| format!("{slot}.{name}"));
        let next = self.setters.len();
        let setter = self
            .setters
            .entry((path.clone(), ty.to_string()))
            .or_insert_with(|| {
                // The update reads its base on dispatch. Its parameter must never hide that base.
                let param = if field.is_some() {
                    Expr::BIND_PARAM
                } else {
                    "v"
                };
                let value = Expr::Ident(param.into(), span);
                let expr = match field {
                    None => value,
                    Some(name) => Expr::RecordUpdate {
                        base: Box::new(base.clone()),
                        fields: vec![Expr::NamedArg(name.clone(), Box::new(value), span)],
                        span,
                    },
                };
                let name = match ty {
                    TypeExpr::Named(n, _) if matches!(n.as_str(), "string" | "number" | "bool") => {
                        format!("@__bind_{path}_{n}")
                    }
                    _ => format!("@__bind_{path}@{next}"),
                };
                crate::Action {
                    name,
                    params: vec![crate::Param {
                        name: param.into(),
                        ty: Some(ty.clone()),
                        span,
                    }],
                    requires: Vec::new(),
                    body: vec![Stmt::Assign {
                        target: slot.clone(),
                        expr,
                        span,
                    }],
                    span,
                }
            });
        bind.name = prop.into();
        attrs.insert(
            pos + 1,
            Attr {
                name: event.into(),
                value: Expr::Ident(setter.name.clone(), span),
                span,
                written: true,
            },
        );
        Ok(())
    }

    /// The lowering turns the list's `bind` into its `change` action. Here each row gets
    /// the attributes that expose its selection.
    fn list_row(&mut self, bind: &Attr, children: &mut [Node]) -> Result<(), SyntaxError> {
        let span = bind.span;
        if !matches!(&bind.value, Expr::Ident(name, _) if self.states.contains(name.as_str())) {
            return Err(bind_error(
                span,
                "List `bind` needs a state of this component. A field of that state cannot hold the selection",
            ));
        }
        let invalid = || {
            bind_error(
                span,
                "List `bind` needs one keyed loop with one row element.",
            )
        };
        let [Node::Each { body, .. }] = children else {
            return Err(invalid());
        };
        let [Node::Element { attrs: row, .. }] = body.as_mut_slice() else {
            return Err(invalid());
        };
        if let Some(attr) = row.iter().find(|a| a.name == "aria-selected") {
            return Err(bind_error(
                attr.span,
                "List `bind` supplies the row's `aria-selected`. Remove the explicit attribute.",
            ));
        }
        let attr = |name: &str, value| Attr {
            name: name.into(),
            value,
            span,
            written: true,
        };
        // Reserve the accessibility column. Core fills it from the ordered key index.
        row.push(attr("aria-selected", Expr::Bool(false, span)));
        if !row.iter().any(|a| a.name == "role") {
            row.push(attr("role", Expr::Str("option".into(), span)));
        }
        // A row without a navigation handler still needs a press target. Its empty
        // action is shared. The list intercepts the press while selection is active.
        if !row.iter().any(|a| a.name == "press") {
            self.list_press.get_or_insert(span);
            row.push(attr("press", Expr::Ident(LIST_PRESS.into(), span)));
        }
        Ok(())
    }

    fn scoped<'n>(
        &mut self,
        names: impl IntoIterator<Item = &'n String>,
        body: &mut [Node],
    ) -> Result<(), SyntaxError> {
        let hidden: Vec<_> = names
            .into_iter()
            .filter_map(|n| self.states.take(n.as_str()))
            .collect();
        self.nodes(body)?;
        self.states.extend(hidden);
        Ok(())
    }

    fn nodes(&mut self, nodes: &mut [Node]) -> Result<(), SyntaxError> {
        for node in nodes {
            match node {
                Node::Element {
                    tag,
                    attrs,
                    children,
                    ..
                } => {
                    if let Some(pos) = attrs.iter().position(|a| a.name == "bind") {
                        let span = attrs[pos].span;
                        refuse_explicit_pair(tag, attrs, span)?;
                        if tag == "list" {
                            self.list_row(&attrs[pos], children)?;
                        } else {
                            let (prop, event, ty) = control_pair(tag, attrs, span)?;
                            let ty = TypeExpr::Named(ty.into(), span);
                            self.expand(attrs, pos, prop, event, &ty)?;
                        }
                    }
                    self.nodes(children)?;
                }
                Node::Use {
                    name,
                    args,
                    children,
                    ..
                } => {
                    if let Some((prop, event, ty)) = self.pairs.get(name) {
                        if let Some(pos) = args.iter().position(|a| a.name == "bind") {
                            if let Some(second) = args[pos + 1..].iter().find(|a| a.name == "bind")
                            {
                                return Err(SyntaxError {
                                    id: "syntax-duplicate-attr",
                                    message: format!(
                                        "Remove the second `bind` argument to `{name}`"
                                    ),
                                    span: second.span,
                                });
                            }
                            if let Some(arg) =
                                args.iter().find(|a| a.name == *prop || a.name == *event)
                            {
                                return Err(bind_error(arg.span, format!(
                                    "`bind=` supplies both `{prop}` and `{event}`. Remove `{}` or pass both props explicitly", arg.name
                                )));
                            }
                            self.expand(args, pos, prop, event, ty)?;
                            args[pos].written = false;
                            args[pos + 1].written = false;
                        }
                    }
                    self.nodes(children)?;
                }
                Node::When {
                    then, otherwise, ..
                } => {
                    self.nodes(then)?;
                    self.nodes(otherwise)?;
                }
                Node::Each {
                    var, index, body, ..
                } => {
                    self.scoped(std::iter::once(&*var).chain(index.iter()), body)?;
                }
                Node::Let { name, body, .. } => self.scoped([&*name], body)?,
                Node::WithStyle { body, .. } | Node::Section { body, .. } => self.nodes(body)?,
                Node::Match { some, none, .. } => {
                    self.scoped([&some.0], &mut some.1)?;
                    self.nodes(none)?;
                }
                Node::MatchArms { arms, .. } => {
                    for arm in arms {
                        self.scoped(arm.pattern.bindings(), &mut arm.body)?;
                    }
                }
                Node::Children { .. } | Node::Empty(_) | Node::Hole(_) | Node::Slot { .. } => {}
            }
        }
        Ok(())
    }
}

fn bind_error(span: crate::Span, message: impl Into<String>) -> SyntaxError {
    SyntaxError {
        id: "syntax-expected",
        message: message.into(),
        span,
    }
}

/// `bind=` supplies the value and its event, so neither may also be written.
fn refuse_explicit_pair(tag: &str, attrs: &[Attr], span: crate::Span) -> Result<(), SyntaxError> {
    if let Some(conflict) = attrs
        .iter()
        .find(|a| matches!(a.name.as_str(), "value" | "checked" | "input" | "change"))
    {
        return Err(bind_error(
            span,
            format!(
                "Remove `{}` from `{tag}` or replace `bind=` with the value and an explicit setter",
                conflict.name
            ),
        ));
    }
    Ok(())
}

fn control_pair(
    tag: &str,
    attrs: &[Attr],
    span: crate::Span,
) -> Result<(&'static str, &'static str, &'static str), SyntaxError> {
    Ok(match tag {
        "textarea" => ("value", "input", "string"),
        "select" => ("value", "change", "string"),
        "input" => {
            let kind = match attrs.iter().find(|a| a.name == "type").map(|a| &a.value) {
                None => "text",
                Some(Expr::Str(s, _)) => s,
                _ => {
                    return Err(bind_error(
                        span,
                        "`bind=` on `input` requires a literal `type` attribute",
                    ))
                }
            };
            match kind.to_ascii_lowercase().as_str() {
                "checkbox" => ("checked", "change", "bool"),
                "range" => ("value", "input", "number"),
                "date" | "time" | "datetime-local" => ("value", "change", "string"),
                "text" | "search" | "email" | "url" | "tel" | "password" => ("value", "input", "string"),
                _ => return Err(bind_error(span, format!("`bind=` does not support `input type=\"{kind}\"`. Use `value` or `checked` and an explicit setter"))),
            }
        }
        _ => {
            return Err(bind_error(
                span,
                format!("`bind=` on `{tag}` requires an `input`, `textarea`, `select` or virtualized `list`"),
            ))
        }
    })
}
