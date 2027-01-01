//! Renames the names that an expanded body binds, and the values its attributes read.
use super::*;

pub(crate) fn renamed_values(attrs: &[Attr], map: &BTreeMap<String, String>) -> Vec<Attr> {
    attrs
        .iter()
        .map(|a| Attr {
            name: a.name.clone(),
            value: renamed_locals(&a.value, map),
            span: a.span,
            written: a.written,
        })
        .collect()
}

// View binders must differ from lifted declarations as well as parent names:
// a substituted derive or provider still reads its component's scope.
// Borrow renamed strings directly; subst_expr retains each reference's span.
pub(crate) fn rename_nodes(
    nodes: &[Node],
    map: &BTreeMap<String, String>,
    n: u32,
    discarded_slots: &BTreeSet<String>,
) -> Vec<Node> {
    let binder = |name: &str| vnext::view_binder(name, map, n);
    nodes
        .iter()
        .map(|node| match node {
            Node::Element {
                tag,
                positional,
                attrs,
                children,
                span,
                instance,
            } => Node::Element {
                tag: tag.clone(),
                positional: positional
                    .iter()
                    .map(|e| map_positional(tag, e, |e| renamed_locals(e, map)))
                    .collect(),
                attrs: attrs
                    .iter()
                    .map(|a| Attr {
                        name: a.name.clone(),
                        value: map_attr_value(a, |e| renamed_locals(e, map)),
                        span: a.span,
                        written: a.written,
                    })
                    .collect(),
                children: rename_nodes(children, map, n, discarded_slots).into(),
                span: *span,
                instance: *instance,
            },
            Node::Use {
                name,
                args,
                children,
                span,
            } => Node::Use {
                name: name.clone(),
                args: renamed_values(args, map),
                // A fill no one renders is not copied; one placeholder keeps the
                // span `syntax-no-slot` names for a slotless component.
                children: if discarded_slots.contains(name) {
                    children
                        .first()
                        .map(|c| Node::Children { span: c.span() })
                        .into_iter()
                        .collect()
                } else {
                    rename_nodes(children, map, n, discarded_slots).into()
                },
                span: *span,
            },
            Node::Children { span } => Node::Children { span: *span },
            Node::When {
                tag,
                cond,
                then,
                otherwise,
                span,
            } => Node::When {
                tag: *tag,
                cond: renamed_locals(cond, map),
                then: rename_nodes(then, map, n, discarded_slots).into(),
                otherwise: rename_nodes(otherwise, map, n, discarded_slots).into(),
                span: *span,
            },
            Node::Each {
                tag,
                var,
                index,
                list,
                key,
                body,
                span,
            } => {
                let mut inner = map.clone();
                let fresh = binder(var);
                inner.insert(var.clone(), fresh.clone());
                let index = index.as_ref().map(|i| {
                    let fresh = binder(i);
                    inner.insert(i.clone(), fresh.clone());
                    fresh
                });
                Node::Each {
                    tag: *tag,
                    var: fresh,
                    index,
                    list: renamed_locals(list, map),
                    key: renamed_locals(key, &inner),
                    body: rename_nodes(body, &inner, n, discarded_slots).into(),
                    span: *span,
                }
            }
            Node::Match {
                tag,
                subject,
                some,
                none,
                span,
            } => {
                let mut inner = map.clone();
                let fresh = binder(&some.0);
                inner.insert(some.0.clone(), fresh.clone());
                Node::Match {
                    tag: *tag,
                    subject: renamed_locals(subject, map),
                    some: (
                        fresh,
                        rename_nodes(&some.1, &inner, n, discarded_slots).into(),
                    ),
                    none: rename_nodes(none, map, n, discarded_slots).into(),
                    span: *span,
                }
            }
            Node::MatchArms {
                tag,
                subject,
                outcome,
                arms,
                span,
            } => vnext::rename_match_arms(
                *tag,
                subject,
                outcome.as_deref(),
                arms,
                *span,
                map,
                n,
                discarded_slots,
            ),
            Node::Empty(span) => Node::Empty(*span),
            Node::Hole(span) => Node::Hole(*span),
            Node::Slot { name, span } => Node::Slot {
                name: name.clone(),
                span: *span,
            },
            Node::Let {
                name,
                value,
                body,
                span,
            } => vnext::rename_let(name, value, body, *span, map, n, discarded_slots),
            Node::WithStyle { attrs, body, span } => {
                vnext::rename_with_style(attrs, body, *span, map, n, discarded_slots)
            }
            Node::Section {
                name,
                attrs,
                when,
                body,
                span,
            } => vnext::rename_section(
                name,
                attrs,
                when.as_ref(),
                body,
                *span,
                map,
                n,
                discarded_slots,
            ),
        })
        .collect()
}

// Class names, surface names and transfer constructors are syntax. Share only their values.
enum AttrValue<'a> {
    /// A `class=` choice tree; only its conditions are values (`crate::class`).
    ClassChoice(&'a Expr),
    AttributeCall(&'a str, &'a [Expr], crate::Span),
    Syntax,
    Value(&'a Expr),
}

fn attr_value(a: &Attr) -> AttrValue<'_> {
    match (a.name.as_str(), &a.value) {
        ("class", Expr::Ternary(..)) => AttrValue::ClassChoice(&a.value),
        ("surface" | "dataTransfer", Expr::Call(name, args, span)) => {
            AttrValue::AttributeCall(name, args, *span)
        }
        ("class" | "surface", _) => AttrValue::Syntax,
        (_, e) => AttrValue::Value(e),
    }
}

/// Expressions read by an attribute, excluding syntax such as class names.
pub fn attribute_values(a: &Attr) -> impl Iterator<Item = &Expr> {
    let mut conditions = Vec::new();
    let values: &[Expr] = match attr_value(a) {
        AttrValue::ClassChoice(tree) => {
            crate::class::for_each_cond(tree, &mut |cond| conditions.push(cond));
            &[]
        }
        AttrValue::Value(value) => std::slice::from_ref(value),
        AttrValue::AttributeCall(_, args, _) => args,
        AttrValue::Syntax => &[],
    };
    values.iter().chain(conditions)
}

pub(crate) fn map_attr_value(a: &Attr, mut f: impl FnMut(&Expr) -> Expr) -> Expr {
    match attr_value(a) {
        AttrValue::ClassChoice(tree) => crate::class::map_conds(tree, &mut f),
        AttrValue::AttributeCall(name, args, span) => {
            let fields = args.iter().map(|arg| match arg {
                Expr::NamedArg(key, value, at) if a.name == "dataTransfer" => {
                    Expr::NamedArg(key.clone(), Box::new(f(value)), *at)
                }
                _ => f(arg),
            });
            Expr::Call(name.into(), fields.collect(), span)
        }
        AttrValue::Syntax => a.value.clone(),
        AttrValue::Value(e) => f(e),
    }
}

pub(super) fn map_positional(tag: &str, e: &Expr, f: impl FnOnce(&Expr) -> Expr) -> Expr {
    if crate::ast::is_positional_keyword(tag, e) {
        e.clone()
    } else {
        f(e)
    }
}
