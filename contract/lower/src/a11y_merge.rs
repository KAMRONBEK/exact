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
//! - Leaves out a `dl` that `aria-details` on the merged element names (LLP 1114.008).
//! - Refuses `Node::Each` (`lower-a11y-merge-dynamic-list`) and textless subtrees (`lower-a11y-merge-empty`).

use crate::menu_rows::literal;
use crate::warnings::names::kind;
use crate::{err, LowerError};
use contract_syntax::ast::vnext::EnumMatchArm;
use contract_syntax::{Attr, BinOp, Component, Expr, Node, Span, TemplatePart, UnOp};
use std::collections::BTreeMap;

/// Fast check: does `nodes` contain any `a11y-merge` attribute at any depth?
pub(crate) fn needs_pass<'a>(mut nodes: impl Iterator<Item = &'a Node>) -> bool {
    nodes.any(|n| match n {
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
/// `router` is the page's router if `c` reads it. The label names it apart, since the component
/// that merges the text can give its name to another value.
pub(crate) fn component_template(
    file: &contract_syntax::File,
    c: &Component,
    router: Option<&str>,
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
    let extracted = extract_nodes(&mut view, c.span, &Extraction::merge(None))?;
    Ok(extracted.map(|expr| {
        let label = contract_syntax::inline::subst_values(&expr, &derive_map);
        let label = file.bind_data(label, Some(c));
        let Some(router) = router else {
            return label;
        };
        let page = Expr::Ident(contract_syntax::inline::page_router(router), c.span);
        contract_syntax::inline::subst_values(&label, &[(router.to_owned(), page)].into())
    }))
}

/// Mark passive text/accessible leaves inside a compiled-once component view as
/// `aria-hidden="true"` when lowering its `a11y_merged` variant (`LLP 1243.002` D4).
pub(crate) fn mark_merged_view(nodes: &mut [Node], span: Span) -> Result<(), LowerError> {
    let _ = extract_nodes(nodes, span, &Extraction::merge(None))?;
    Ok(())
}

/// Make an element one stop for a screen reader: a group named by the text of its `children`.
/// Hosts pass by a box without a role, so an element with another role stays as it is, and so
/// does one that its author named or that holds a control.
pub(crate) fn one_stop(attrs: &mut Vec<Attr>, children: &mut [Node], span: Span) {
    let operated = Node::walk(children).any(|n| {
        matches!(n, Node::Element { tag, attrs, .. }
            if kind(tag, attrs).is_some() || attrs.iter().any(|a| a.name == "press"))
    });
    let role = attrs.iter().rfind(|a| a.name == "role");
    let grouped = matches!(role.map(|a| &a.value), Some(Expr::Str(role, _)) if role == "group");
    let named = attrs
        .iter()
        .any(|a| matches!(a.name.as_str(), "aria-label" | "aria-labelledby"));
    if operated || named || role.is_some() && !grouped {
        return;
    }
    let Ok(Some(value)) = extract_nodes(children, span, &Extraction::merge(None)) else {
        return;
    };
    let mut imply = |name: &str, value| {
        attrs.push(Attr {
            name: name.into(),
            value,
            span,
            written: false,
        });
    };
    imply("aria-label", value);
    if !grouped {
        imply("role", Expr::Str("group".into(), span));
    }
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
                instance,
                ..
            } => {
                // First process nested elements bottom-up so inner merges resolve cleanly.
                if !children.would_copy() || needs_pass(Node::walk(children)) {
                    walk_nodes(children, templates, errors);
                }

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
                if let Some(names) = literal(attrs, "aria-details") {
                    mark_details(children, names, *instance);
                }
                match extract_nodes(children, *span, &Extraction::merge(templates)) {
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
                    if !list.would_copy() || needs_pass(Node::walk(list)) {
                        walk_nodes(list, templates, errors);
                    }
                }
            }
        }
    }
}

/// Marks a list of details inside the merged element that offers them.
const MERGED_DETAILS: &str = "-exact-merged-details";

fn mark_details(nodes: &mut [Node], names: &str, owner: u32) {
    for node in nodes {
        if let Node::Element {
            tag,
            attrs,
            span,
            instance,
            ..
        } = node
        {
            let named = literal(attrs, "id")
                .is_some_and(|id| names.split_ascii_whitespace().any(|name| name == id));
            if tag == "dl" && named && *instance == owner {
                attrs.push(Attr {
                    name: MERGED_DETAILS.into(),
                    value: Expr::Bool(true, *span),
                    span: *span,
                    written: false,
                });
            }
        }
        for (list, _) in node.scoped_child_lists_mut() {
            mark_details(list, names, owner);
        }
    }
}

/// A native host offers these details with the merged element, so a screen reader does not reach
/// the list as well. The mark is the last attribute, so it also wins over an authored
/// `aria-hidden`. A web reader follows `aria-details` to the list. `Some(None)` drops the mark.
pub(crate) fn details(attr: &Attr, native_scene: bool) -> Option<Option<Attr>> {
    (attr.name == MERGED_DETAILS).then(|| {
        native_scene.then(|| Attr {
            name: "aria-hidden".into(),
            ..attr.clone()
        })
    })
}

/// The authored `aria-hidden` that [`mark_aria_hidden`] replaced. Lowering checks its type and
/// drops it.
const REPLACED_HIDDEN: &str = "-exact-replaced-hidden";

/// The value of the author's `aria-hidden` if `attr` keeps it.
pub(crate) fn replaced_hidden(attr: &Attr) -> Option<&Expr> {
    (attr.name == REPLACED_HIDDEN).then_some(&attr.value)
}

struct Extraction<'a> {
    templates: Option<&'a BTreeMap<String, Option<Expr>>>,
    separator: &'static str,
    hint: bool,
}

impl<'a> Extraction<'a> {
    fn merge(templates: Option<&'a BTreeMap<String, Option<Expr>>>) -> Self {
        Self {
            templates,
            separator: ", ",
            hint: false,
        }
    }
}

/// Separate hint paragraphs with a space and preserve spacing inside inline runs.
pub(super) fn hint_text(node: &Node) -> Result<Option<Expr>, LowerError> {
    extract_node(
        &mut node.clone(),
        &Extraction {
            templates: None,
            separator: " ",
            hint: true,
        },
    )
}

/// Return the visible text and mark passive leaves hidden once their parent names them.
fn extract_nodes(
    nodes: &mut [Node],
    span: Span,
    mode: &Extraction<'_>,
) -> Result<Option<Expr>, LowerError> {
    let mut parts: Vec<Expr> = Vec::new();
    for node in nodes {
        if let Some(part) = extract_node(node, mode)? {
            parts.push(part);
        }
    }
    Ok(join_parts(parts, span, mode))
}

/// Views nest hundreds of levels deep and each level is on the stack, so every arm that holds
/// expressions has a function of its own.
fn extract_node(node: &mut Node, mode: &Extraction<'_>) -> Result<Option<Expr>, LowerError> {
    match node {
        Node::Element { .. } => extract_element(node, mode),
        Node::When { .. } => extract_when(node, mode),
        Node::Match { .. } => extract_match(node, mode),
        Node::MatchArms { .. } => extract_match_arms(node, mode),
        Node::Let { .. } => extract_let(node, mode),
        Node::Use { .. } => extract_use(node, mode),
        Node::Each { .. } => refuse_each(node),
        Node::WithStyle { body, span, .. } | Node::Section { body, span, .. } => {
            extract_nodes(body, *span, mode)
        }
        Node::Children { .. } | Node::Empty(_) | Node::Hole(_) | Node::Slot { .. } => Ok(None),
    }
}

fn extract_element(node: &mut Node, mode: &Extraction<'_>) -> Result<Option<Expr>, LowerError> {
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
    let mut visibility = a11y_visibility(attrs);
    if mode.hint {
        if let Some(a) = attrs.iter().rfind(|a| a.name == "opacity") {
            let shown = match untyped(&a.value) {
                Expr::Number(n, _) if *n <= 0. => A11yVisibility::Hidden,
                Expr::Number(..) => A11yVisibility::Visible,
                value => A11yVisibility::Conditional(Expr::Binary(
                    BinOp::Gt,
                    Box::new(value.clone()),
                    Box::new(Expr::Number(0., a.span)),
                    a.span,
                )),
            };
            visibility = combine_visibility(visibility, shown, *span);
        }
    }
    let details = attrs.iter().any(|a| a.name == MERGED_DETAILS);
    if details || matches!(visibility, A11yVisibility::Hidden) {
        return Ok(None);
    }
    let interactive = tag == "label" || kind(tag, attrs).is_some();
    // Explicit child `aria-label` or `alt` takes precedence as this subtree's label.
    let is_text = matches!(tag.as_str(), "text" | "p" | "strong" | "em" | "time");
    if let Some(mut label) = own_label(attrs) {
        if is_text && mode.hint {
            if let Some(text) = positional.first() {
                label = crate::labelled_by::fallback(label, as_string_expr(text, *span));
            }
        }
        if !interactive {
            mark_aria_hidden(attrs, children, *span);
        }
        return Ok(Some(while_shown(label, visibility, *span)));
    }
    let mode = if mode.hint && is_text {
        &Extraction {
            templates: None,
            separator: "",
            hint: true,
        }
    } else {
        mode
    };
    let inner = if interactive && !is_text {
        // Interactive descendants stay accessible; read their text without hiding them.
        extract_nodes_readonly(children, *span, mode)?
    } else {
        extract_nodes(children, *span, mode)?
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
    let text = join_text(positional, inner, *span, mode);
    Ok(text.map(|text| while_shown(text, visibility, *span)))
}

fn own_label(attrs: &[Attr]) -> Option<Expr> {
    attrs
        .iter()
        .find(|a| a.name == "aria-label" || a.name == "alt")
        .map(|a| a.value.clone())
}

fn join_text(
    positional: &[Expr],
    inner: Option<Expr>,
    span: Span,
    mode: &Extraction<'_>,
) -> Option<Expr> {
    let own = positional.iter().map(|p| as_string_expr(p, span));
    join_parts(own.chain(inner).collect(), span, mode)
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

fn extract_when(node: &mut Node, mode: &Extraction<'_>) -> Result<Option<Expr>, LowerError> {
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
    let then = extract_nodes(then, *span, mode)?;
    let otherwise = extract_nodes(otherwise, *span, mode)?;
    if then.is_none() && otherwise.is_none() {
        return Ok(None);
    }
    Ok(Some(either(cond.clone(), then, otherwise, *span)))
}

fn extract_match(node: &mut Node, mode: &Extraction<'_>) -> Result<Option<Expr>, LowerError> {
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
    let s = extract_nodes(&mut some.1, *span, mode)?;
    let n = extract_nodes(none, *span, mode)?;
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

fn extract_match_arms(node: &mut Node, mode: &Extraction<'_>) -> Result<Option<Expr>, LowerError> {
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
        let extracted = extract_nodes(&mut arm.body, arm.span, mode)?;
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

fn extract_let(node: &mut Node, mode: &Extraction<'_>) -> Result<Option<Expr>, LowerError> {
    let Node::Let {
        name,
        value,
        body,
        span,
    } = node
    else {
        unreachable!("called for `let`");
    };
    let Some(inner) = extract_nodes(body, *span, mode)? else {
        return Ok(None);
    };
    Ok(Some(Expr::Let {
        name: name.clone(),
        value: Box::new(value.clone()),
        body: Box::new(inner),
        span: *span,
    }))
}

fn extract_use(node: &mut Node, mode: &Extraction<'_>) -> Result<Option<Expr>, LowerError> {
    let Node::Use {
        name,
        args,
        children,
        span,
    } = node
    else {
        unreachable!("called for a component");
    };
    if let Some(Some(tmpl)) = mode.templates.and_then(|map| map.get(name.as_str())) {
        let arg_map: BTreeMap<String, Expr> = args
            .iter()
            .map(|a| (a.name.clone(), a.value.clone()))
            .collect();
        let substituted = contract_syntax::inline::subst_values(tmpl, &arg_map);
        if let Some(child_expr) = extract_nodes(children, *span, mode)? {
            return Ok(join_parts(vec![substituted, child_expr], *span, mode));
        }
        return Ok(Some(substituted));
    }
    extract_nodes(children, *span, mode)
}

fn refuse_each(node: &Node) -> Result<Option<Expr>, LowerError> {
    let message = if node.is_keyed_use() {
        "To label a parent of a call with `key=`, replace `a11y-merge=true` with an explicit `aria-label=`."
    } else {
        "`a11y-merge=true` cannot merge across a `for` loop: provide an explicit `aria-label=` instead"
    };
    err("lower-a11y-merge-dynamic-list", message, node.span())
}

/// A control's caption joins its visible children with spaces. Leave their own names intact.
pub(super) fn caption(children: &[Node], span: Span) -> Option<Expr> {
    extract_nodes_readonly(
        children,
        span,
        &Extraction {
            templates: None,
            separator: " ",
            hint: false,
        },
    )
    .ok()?
}

/// Extract text inside an interactive descendant without hiding it from assistive tech.
fn extract_nodes_readonly(
    nodes: &[Node],
    span: Span,
    mode: &Extraction<'_>,
) -> Result<Option<Expr>, LowerError> {
    let mut cloned = nodes.to_vec();
    extract_nodes(&mut cloned, span, mode)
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
    for name in ["aria-hidden", "display"] {
        let Some(a) = attrs.iter().rev().find(|a| a.name == name) else {
            continue;
        };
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
            _ => {
                let replaced = Attr {
                    name: REPLACED_HIDDEN.into(),
                    value: std::mem::replace(&mut a.value, hidden),
                    ..a.clone()
                };
                attrs.push(replaced);
            }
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

fn join_parts(parts: Vec<Expr>, span: Span, mode: &Extraction<'_>) -> Option<Expr> {
    let mut iter = parts
        .into_iter()
        .filter(|e| !matches!(e, Expr::Str(s, _) if s.is_empty()));
    let mut acc = iter.next()?;
    for next in iter {
        acc = join_two(acc, next, mode.separator, span);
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
#[path = "a11y_merge_tests.rs"]
mod tests;

#[test]
fn last_visibility_value_wins_per_attribute() {
    let span = Span::default();
    let attr = |name: &str, value: &str| Attr {
        name: name.into(),
        value: Expr::Str(value.into(), span),
        span,
        written: true,
    };
    let hidden = attr("aria-hidden", "true");
    let shown = attr("aria-hidden", "false");
    let none = attr("display", "none");
    let flex = attr("display", "flex");
    assert!(matches!(
        a11y_visibility(&[hidden.clone(), none.clone(), shown.clone(), flex.clone()]),
        A11yVisibility::Visible
    ));
    assert!(matches!(
        a11y_visibility(&[hidden, flex]),
        A11yVisibility::Hidden
    ));
    assert!(matches!(
        a11y_visibility(&[none, shown]),
        A11yVisibility::Hidden
    ));
}
