//! Post-inlining control-flow-aware `a11y-merge=true` pass (`LLP 1223.001` D4).
//!
//! Runs on the expanded root view BEFORE `components::prepare` and `warnings::names::refusals`:
//! - Refuses explicit `aria-label=` alongside `a11y-merge=true` (`lower-a11y-merge-conflict`).
//! - Refuses non-bool literal `a11y-merge` (`lower-attr-value`).
//! - Walks expanded descendants (`text`, `p`, `strong`, `em`, `time`, child `aria-label`/`alt`,
//!   skipping what a literal `aria-hidden` or `display="none"` hides), synthesizing
//!   `Expr::Ternary` for `Node::When` and for an element hidden by an expression, `Expr::Match`
//!   for `Node::Match`, and `Expr::EnumMatch` for `Node::MatchArms` with empty-segment
//!   separator elision (never leaving a dangling `", "`).
//! - Marks merged passive text leaves `aria-hidden="true"` without turning native buttons bare.
//!   A control and a `label`, whose text names the control inside it, stay as written.
//! - Refuses `Node::Each` (`lower-a11y-merge-dynamic-list`) and textless subtrees (`lower-a11y-merge-empty`).

use crate::warnings::names::kind;
use crate::{err, LowerError};
use contract_syntax::ast::vnext::EnumMatchArm;
use contract_syntax::{Attr, BinOp, Component, Expr, Node, Span, TemplatePart, UnOp};
use std::collections::BTreeMap;

/// Fast check: does `nodes` contain any `a11y-merge` attribute at any depth?
pub(crate) fn needs_pass(nodes: &[Node]) -> bool {
    Node::walk(nodes).any(|n| match n {
        Node::Element { attrs, .. } => attrs.iter().any(|a| a.name == "a11y-merge"),
        _ => false,
    })
}

/// Transform all `a11y-merge` attributes in `nodes` in place (post-inlining).
pub(crate) fn lower_a11y_merge(nodes: &mut [Node]) -> Result<(), Vec<LowerError>> {
    lower_a11y_merge_with_templates(nodes, None)
}

/// Transform all `a11y-merge` attributes in `nodes` in place, resolving retained
/// `Node::Use` sites via precomputed derive-hygienic templates (`LLP 1243.002` D4).
pub(crate) fn lower_a11y_merge_with_templates(
    nodes: &mut [Node],
    templates: Option<&BTreeMap<String, Option<Expr>>>,
) -> Result<(), Vec<LowerError>> {
    let mut errors = Vec::new();
    walk_nodes(nodes, templates, &mut errors);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Compute the derive-substituted accessible-text expression template for a pure-display
/// component (`LLP 1243.002` D4): returns `Ok(Some(expr))` for text-bearing bodies,
/// `Ok(None)` for silent bodies (e.g. decorative `<svg>`), or `Err` when extraction
/// cannot be summarized cleanly (caller keeps `a11y-merge` uses of this component inline).
pub(crate) fn component_template(
    file: &contract_syntax::File,
    c: &Component,
) -> Result<Option<Expr>, LowerError> {
    let resolved = contract_syntax::inline::resolved_derives(c).map_err(|e| LowerError {
        id: e.id,
        message: e.message,
        span: e.span,
    })?;
    let derive_map: BTreeMap<String, Expr> = resolved
        .into_iter()
        .map(|(binding, expr)| (binding.name.clone(), expr))
        .collect();
    let mut view = c.view.clone();
    let extracted = extract_nodes(&mut view, c.span, None)?;
    Ok(extracted.map(|expr| {
        let label = contract_syntax::inline::subst_values(&expr, &derive_map);
        file.bind_data(label, Some(c))
    }))
}

/// Mark passive text/accessible leaves inside a compiled-once component view as
/// `aria-hidden="true"` when lowering its `a11y_merged` variant (`LLP 1243.002` D4).
pub(crate) fn mark_merged_view(nodes: &mut [Node], span: Span) -> Result<(), LowerError> {
    let _ = extract_nodes(nodes, span, None)?;
    Ok(())
}

fn walk_nodes(
    nodes: &mut [Node],
    templates: Option<&BTreeMap<String, Option<Expr>>>,
    errors: &mut Vec<LowerError>,
) {
    for node in nodes {
        match node {
            Node::Element {
                attrs,
                children,
                span,
                ..
            } => {
                // First process nested elements bottom-up so inner merges resolve cleanly.
                walk_nodes(children, templates, errors);

                let Some(pos) = attrs.iter().position(|a| a.name == "a11y-merge") else {
                    continue;
                };
                let merge_attr = attrs.remove(pos);
                let enabled = match &merge_attr.value {
                    Expr::Bool(b, _) => *b,
                    _ => {
                        errors.push(LowerError {
                            id: "lower-attr-value",
                            message: "`a11y-merge` expects a boolean literal (`true` or `false`)"
                                .into(),
                            span: merge_attr.span,
                        });
                        continue;
                    }
                };
                if !enabled {
                    continue;
                }
                if let Some(existing) = attrs.iter().find(|a| a.name == "aria-label") {
                    errors.push(LowerError {
                        id: "lower-a11y-merge-conflict",
                        message: "`a11y-merge=true` conflicts with an explicit `aria-label=` on the same element; remove one".into(),
                        span: existing.span,
                    });
                    continue;
                }
                match extract_nodes(children, *span, templates) {
                    Ok(Some(label_expr)) => {
                        attrs.push(Attr {
                            name: "aria-label".into(),
                            value: label_expr,
                            span: merge_attr.span,
                            written: false,
                        });
                    }
                    Ok(None) => {
                        errors.push(LowerError {
                            id: "lower-a11y-merge-empty",
                            message: "`a11y-merge=true` found no visible text or child `aria-label`/`alt` to merge".into(),
                            span: merge_attr.span,
                        });
                    }
                    Err(e) => errors.push(e),
                }
            }
            other => {
                for (list, _) in other.scoped_child_lists_mut() {
                    walk_nodes(list, templates, errors);
                }
            }
        }
    }
}

/// Extract a merged label expression from `nodes` (returning `Ok(None)` when subtree yields no text),
/// marking merged passive leaves `aria-hidden="true"`.
fn extract_nodes(
    nodes: &mut [Node],
    span: Span,
    templates: Option<&BTreeMap<String, Option<Expr>>>,
) -> Result<Option<Expr>, LowerError> {
    let mut parts: Vec<Expr> = Vec::new();
    for node in nodes {
        if let Some(part) = extract_node(node, templates)? {
            parts.push(part);
        }
    }
    Ok(join_parts(parts, span))
}

/// Views nest hundreds of levels deep and each level is on the stack, so every arm that holds
/// expressions has a function of its own.
fn extract_node(
    node: &mut Node,
    templates: Option<&BTreeMap<String, Option<Expr>>>,
) -> Result<Option<Expr>, LowerError> {
    match node {
        Node::Element { .. } => extract_element(node, templates),
        Node::When { .. } => extract_when(node, templates),
        Node::Match { .. } => extract_match(node, templates),
        Node::MatchArms { .. } => extract_match_arms(node, templates),
        Node::Let { .. } => extract_let(node, templates),
        Node::Use { .. } => extract_use(node, templates),
        Node::Each { .. } => refuse_each(node),
        Node::WithStyle { body, span, .. } | Node::Section { body, span, .. } => {
            extract_nodes(body, *span, templates)
        }
        Node::Children { .. } | Node::Empty(_) | Node::Hole(_) | Node::Slot { .. } => Ok(None),
    }
}

fn extract_element(
    node: &mut Node,
    templates: Option<&BTreeMap<String, Option<Expr>>>,
) -> Result<Option<Expr>, LowerError> {
    let Node::Element {
        tag,
        positional,
        attrs,
        children,
        span,
        ..
    } = node
    else {
        unreachable!("called for an element");
    };
    let visibility = a11y_visibility(attrs);
    if matches!(visibility, A11yVisibility::Hidden) {
        return Ok(None);
    }
    let interactive = tag == "label" || kind(tag, attrs).is_some();
    // Explicit child `aria-label` or `alt` takes precedence as this subtree's label.
    if let Some(label) = own_label(attrs) {
        if !interactive {
            mark_aria_hidden(attrs, children, *span);
        }
        return Ok(Some(while_shown(label, visibility, *span)));
    }
    let is_text = matches!(tag.as_str(), "text" | "p" | "strong" | "em" | "time");
    let inner = if interactive && !is_text {
        // Interactive descendants stay accessible; read their text without hiding them.
        extract_nodes_readonly(children, *span, templates)?
    } else {
        extract_nodes(children, *span, templates)?
    };
    if !is_text {
        return Ok(inner.map(|text| while_shown(text, visibility, *span)));
    }
    if positional.is_empty() && inner.is_none() {
        return Ok(None);
    }
    if !interactive {
        mark_aria_hidden(attrs, children, *span);
    }
    let text = join_text(positional, inner, *span);
    Ok(text.map(|text| while_shown(text, visibility, *span)))
}

fn own_label(attrs: &[Attr]) -> Option<Expr> {
    attrs
        .iter()
        .find(|a| a.name == "aria-label" || a.name == "alt")
        .map(|a| a.value.clone())
}

fn join_text(positional: &[Expr], inner: Option<Expr>, span: Span) -> Option<Expr> {
    let own = positional.iter().map(|p| as_string_expr(p, span));
    join_parts(own.chain(inner).collect(), span)
}

/// The text of an element, empty while an expression hides the element.
fn while_shown(text: Expr, visibility: A11yVisibility, span: Span) -> Expr {
    match visibility {
        A11yVisibility::Conditional(shown) => either(shown, Some(text), None, span),
        _ => text,
    }
}

/// `cond ? then : otherwise`, where a missing text is empty.
fn either(cond: Expr, then: Option<Expr>, otherwise: Option<Expr>, span: Span) -> Expr {
    let text = |t: Option<Expr>| Box::new(t.unwrap_or_else(|| Expr::Str(String::new(), span)));
    Expr::Ternary(Box::new(cond), text(then), text(otherwise), span)
}

fn extract_when(
    node: &mut Node,
    templates: Option<&BTreeMap<String, Option<Expr>>>,
) -> Result<Option<Expr>, LowerError> {
    let Node::When {
        cond,
        then,
        otherwise,
        span,
        ..
    } = node
    else {
        unreachable!("called for `if`");
    };
    let then = extract_nodes(then, *span, templates)?;
    let otherwise = extract_nodes(otherwise, *span, templates)?;
    if then.is_none() && otherwise.is_none() {
        return Ok(None);
    }
    Ok(Some(either(cond.clone(), then, otherwise, *span)))
}

fn extract_match(
    node: &mut Node,
    templates: Option<&BTreeMap<String, Option<Expr>>>,
) -> Result<Option<Expr>, LowerError> {
    let Node::Match {
        subject,
        some,
        none,
        span,
        ..
    } = node
    else {
        unreachable!("called for an optional match");
    };
    let s = extract_nodes(&mut some.1, *span, templates)?;
    let n = extract_nodes(none, *span, templates)?;
    match (s, n) {
        (None, None) => Ok(None),
        (s, n) => Ok(Some(Expr::Match {
            subject: Box::new(subject.clone()),
            var: some.0.clone(),
            some: Box::new(s.unwrap_or_else(|| Expr::Str(String::new(), *span))),
            none: Box::new(n.unwrap_or_else(|| Expr::Str(String::new(), *span))),
            span: *span,
        })),
    }
}

fn extract_match_arms(
    node: &mut Node,
    templates: Option<&BTreeMap<String, Option<Expr>>>,
) -> Result<Option<Expr>, LowerError> {
    let Node::MatchArms {
        subject,
        outcome,
        arms,
        span,
        ..
    } = node
    else {
        unreachable!("called for `match`");
    };
    let mut any = false;
    let mut expr_arms = Vec::with_capacity(arms.len());
    for arm in arms.iter_mut() {
        let extracted = extract_nodes(&mut arm.body, arm.span, templates)?;
        if extracted.is_some() {
            any = true;
        }
        expr_arms.push(EnumMatchArm {
            pattern: arm.pattern.clone(),
            body: extracted.unwrap_or_else(|| Expr::Str(String::new(), arm.span)),
            span: arm.span,
        });
    }
    if !any {
        return Ok(None);
    }
    Ok(Some(Expr::EnumMatch {
        subject: Box::new(subject.clone()),
        outcome: outcome.clone(),
        arms: expr_arms,
        span: *span,
    }))
}

fn extract_let(
    node: &mut Node,
    templates: Option<&BTreeMap<String, Option<Expr>>>,
) -> Result<Option<Expr>, LowerError> {
    let Node::Let {
        name,
        value,
        body,
        span,
    } = node
    else {
        unreachable!("called for `let`");
    };
    let Some(inner) = extract_nodes(body, *span, templates)? else {
        return Ok(None);
    };
    Ok(Some(Expr::Let {
        name: name.clone(),
        value: Box::new(value.clone()),
        body: Box::new(inner),
        span: *span,
    }))
}

fn extract_use(
    node: &mut Node,
    templates: Option<&BTreeMap<String, Option<Expr>>>,
) -> Result<Option<Expr>, LowerError> {
    let Node::Use {
        name,
        args,
        children,
        span,
    } = node
    else {
        unreachable!("called for a component");
    };
    if let Some(Some(tmpl)) = templates.and_then(|map| map.get(name.as_str())) {
        let arg_map: BTreeMap<String, Expr> = args
            .iter()
            .map(|a| (a.name.clone(), a.value.clone()))
            .collect();
        let substituted = contract_syntax::inline::subst_values(tmpl, &arg_map);
        if let Some(child_expr) = extract_nodes(children, *span, templates)? {
            return Ok(join_parts(vec![substituted, child_expr], *span));
        }
        return Ok(Some(substituted));
    }
    extract_nodes(children, *span, templates)
}

fn refuse_each(node: &Node) -> Result<Option<Expr>, LowerError> {
    let message = if node.is_keyed_use() {
        "To label a parent of a call with `key=`, replace `a11y-merge=true` with an explicit `aria-label=`."
    } else {
        "`a11y-merge=true` cannot merge across a `for` loop: provide an explicit `aria-label=` instead"
    };
    err("lower-a11y-merge-dynamic-list", message, node.span())
}

/// Extract text inside an interactive descendant without hiding it from assistive tech.
fn extract_nodes_readonly(
    nodes: &mut [Node],
    span: Span,
    templates: Option<&BTreeMap<String, Option<Expr>>>,
) -> Result<Option<Expr>, LowerError> {
    let mut cloned = nodes.to_vec();
    extract_nodes(&mut cloned, span, templates)
}

#[derive(Clone)]
pub(super) enum A11yVisibility {
    Visible,
    Hidden,
    Conditional(Expr),
}

/// Whether an element is exposed to assistive tech statically or under a `display` /
/// `aria-hidden` expression; conditional expressions are true when the element is visible.
pub(super) fn a11y_visibility(attrs: &[Attr]) -> A11yVisibility {
    let mut state = A11yVisibility::Visible;
    for a in attrs {
        let value = untyped(&a.value);
        let next = match a.name.as_str() {
            "aria-hidden" => match value {
                Expr::Bool(true, _) => A11yVisibility::Hidden,
                Expr::Bool(false, _) => A11yVisibility::Visible,
                Expr::Str(s, _) if s == "true" => A11yVisibility::Hidden,
                Expr::Str(_, _) => A11yVisibility::Visible,
                other => A11yVisibility::Conditional(Expr::Unary(
                    UnOp::Not,
                    Box::new(other.clone()),
                    a.span,
                )),
            },
            "display" => match value {
                Expr::Str(s, _) if s == "none" => A11yVisibility::Hidden,
                Expr::Str(_, _) => A11yVisibility::Visible,
                other => A11yVisibility::Conditional(Expr::Binary(
                    BinOp::Ne,
                    Box::new(other.clone()),
                    Box::new(Expr::Str("none".into(), a.span)),
                    a.span,
                )),
            },
            _ => continue,
        };
        state = combine_visibility(state, next, a.span);
    }
    state
}

/// A component's argument keeps its parameter's type around the value.
fn untyped(mut value: &Expr) -> &Expr {
    while let Expr::Typed(inner, ..) = value {
        value = inner;
    }
    value
}

fn combine_visibility(acc: A11yVisibility, next: A11yVisibility, span: Span) -> A11yVisibility {
    match (acc, next) {
        (A11yVisibility::Hidden, _) | (_, A11yVisibility::Hidden) => A11yVisibility::Hidden,
        (A11yVisibility::Visible, other) | (other, A11yVisibility::Visible) => other,
        (A11yVisibility::Conditional(a), A11yVisibility::Conditional(b)) => {
            A11yVisibility::Conditional(Expr::Binary(BinOp::And, Box::new(a), Box::new(b), span))
        }
    }
}

/// Hide an element whose text another element's label carries. An expression would show it
/// again, and a screen reader would read the text twice. The expression stays where it also
/// hides or shows something a person presses.
pub(super) fn mark_aria_hidden(attrs: &mut Vec<Attr>, children: &[Node], span: Span) {
    let hidden = Expr::Str("true".into(), span);
    let pressed = |attrs: &[Attr]| attrs.iter().any(|a| a.name == "press");
    let keeps = pressed(attrs)
        || Node::walk(children).any(|n| match n {
            Node::Element { tag, attrs, .. } => pressed(attrs) || kind(tag, attrs).is_some(),
            Node::Use { .. } => true,
            _ => false,
        });
    match attrs.iter_mut().find(|a| a.name == "aria-hidden") {
        Some(a) => match untyped(&a.value) {
            Expr::Bool(..) | Expr::Str(..) => {}
            _ if keeps => {}
            _ => a.value = hidden,
        },
        None => attrs.push(Attr {
            name: "aria-hidden".into(),
            value: hidden,
            span,
            written: false,
        }),
    }
}

pub(super) fn as_string_expr(e: &Expr, span: Span) -> Expr {
    match e {
        Expr::Str(..) | Expr::Template(..) => e.clone(),
        _ => Expr::Template(vec![TemplatePart::Expr(e.clone())], span),
    }
}

/// Join non-empty segments with `", "`, eliding separators around dynamically empty branches (`P1`).
fn join_parts(parts: Vec<Expr>, span: Span) -> Option<Expr> {
    let mut iter = parts
        .into_iter()
        .filter(|e| !matches!(e, Expr::Str(s, _) if s.is_empty()));
    let mut acc = iter.next()?;
    for next in iter {
        acc = join_two(acc, next, ", ", span);
    }
    Some(acc)
}

pub(super) fn join_two(left: Expr, right: Expr, separator: &str, span: Span) -> Expr {
    match (&left, &right) {
        (Expr::Str(a, _), _) if a.is_empty() => right,
        (_, Expr::Str(b, _)) if b.is_empty() => left,
        (Expr::Str(a, _), Expr::Str(b, _)) => Expr::Str(format!("{a}{separator}{b}"), span),
        (Expr::Str(a, _), _) => {
            // Left is statically non-empty; guard only right against `""`.
            let r_name = "__a11y_r".to_string();
            let r_ref = Expr::Ident(r_name.clone(), span);
            let is_empty = Expr::Binary(
                BinOp::Eq,
                Box::new(r_ref.clone()),
                Box::new(Expr::Str(String::new(), span)),
                span,
            );
            let joined = Expr::Template(
                vec![
                    TemplatePart::Text(format!("{a}{separator}")),
                    TemplatePart::Expr(r_ref),
                ],
                span,
            );
            Expr::Let {
                name: r_name,
                value: Box::new(right),
                body: Box::new(Expr::Ternary(
                    Box::new(is_empty),
                    Box::new(left),
                    Box::new(joined),
                    span,
                )),
                span,
            }
        }
        (_, Expr::Str(b, _)) => {
            // Right is statically non-empty; guard only left against `""`.
            let l_name = "__a11y_l".to_string();
            let l_ref = Expr::Ident(l_name.clone(), span);
            let is_empty = Expr::Binary(
                BinOp::Eq,
                Box::new(l_ref.clone()),
                Box::new(Expr::Str(String::new(), span)),
                span,
            );
            let joined = Expr::Template(
                vec![
                    TemplatePart::Expr(l_ref),
                    TemplatePart::Text(format!("{separator}{b}")),
                ],
                span,
            );
            Expr::Let {
                name: l_name,
                value: Box::new(left),
                body: Box::new(Expr::Ternary(
                    Box::new(is_empty),
                    Box::new(right),
                    Box::new(joined),
                    span,
                )),
                span,
            }
        }
        _ => {
            // Both may be dynamically empty: bind each once via `Expr::Let`.
            let l_name = "__a11y_l".to_string();
            let r_name = "__a11y_r".to_string();
            let l_ref = Expr::Ident(l_name.clone(), span);
            let r_ref = Expr::Ident(r_name.clone(), span);
            let l_empty = Expr::Binary(
                BinOp::Eq,
                Box::new(l_ref.clone()),
                Box::new(Expr::Str(String::new(), span)),
                span,
            );
            let r_empty = Expr::Binary(
                BinOp::Eq,
                Box::new(r_ref.clone()),
                Box::new(Expr::Str(String::new(), span)),
                span,
            );
            let joined = Expr::Template(
                vec![
                    TemplatePart::Expr(l_ref.clone()),
                    TemplatePart::Text(separator.into()),
                    TemplatePart::Expr(r_ref.clone()),
                ],
                span,
            );
            let inner = Expr::Ternary(
                Box::new(l_empty),
                Box::new(r_ref),
                Box::new(Expr::Ternary(
                    Box::new(r_empty),
                    Box::new(l_ref),
                    Box::new(joined),
                    span,
                )),
                span,
            );
            Expr::Let {
                name: l_name,
                value: Box::new(left),
                body: Box::new(Expr::Let {
                    name: r_name,
                    value: Box::new(right),
                    body: Box::new(inner),
                    span,
                }),
                span,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_expression_wraps_the_merged_label_in_a_visibility_ternary() {
        let src = "component App:\n  state shown = false\n  view:\n    column a11y-merge=true:\n      text \"Question\"\n      text \"Answer\" display=(shown ? \"flex\" : \"none\")\n";
        let mut file = contract_syntax::parse(src).unwrap();
        lower_a11y_merge(&mut file.components[0].view).unwrap();
        let label = Node::walk(&file.components[0].view)
            .find_map(|n| match n {
                Node::Element { attrs, .. } => attrs
                    .iter()
                    .find(|a| a.name == "aria-label")
                    .map(|a| &a.value),
                _ => None,
            })
            .expect("synthesized aria-label");
        let printed = format!("{label:?}");
        assert!(
            printed.contains("Ternary") && printed.contains("shown"),
            "expected a conditional label keyed on `shown`, got {printed}"
        );
    }
}
