//! Direct string tints on static SVG components (LLP 1243.002 D4).
//! Expanded style checks validate each color. Admission also needs a finite
//! set of strings so web factories can format every alternative at build time.

use contract_syntax::{Attr, Component, Expr, File, Node};
use contract_types::Ty;
use exact_kernel_style::StyleId;
use std::collections::{BTreeMap, BTreeSet};

/// The SVG viewport may resize, but the vector compiler bakes the shapes
/// and inherited paint metrics before it has access to caller arguments.
pub(crate) fn is_self_contained_svg_component(c: &Component) -> bool {
    let [Node::Element {
        tag,
        attrs,
        children,
        ..
    }] = c.view.as_slice()
    else {
        return false;
    };
    c.states.is_empty() && c.actions.is_empty() && tag == "svg" && is_fixed_drawing(attrs, children)
}

/// A browser draws each shape at the call, but cannot separate a drawing's IDs by row.
pub(crate) fn has_id(attrs: &[Attr], children: &[Node], ids: &BTreeSet<&str>) -> bool {
    attrs.iter().any(|a| a.name == "id")
        || Node::walk(children).any(|n| {
            crate::components_admit_sites::attrs_of(n).any(|a| a.name == "id")
                || matches!(n, Node::Use { name, .. } if ids.contains(name.as_str()))
        })
}

/// Whether an `<svg>` reads names only for its size and its colors.
pub(crate) fn is_fixed_drawing(attrs: &[Attr], children: &[Node]) -> bool {
    let fixed = |a: &Attr| {
        a.name == "color" || matches!(a.value, Expr::Str(..) | Expr::Number(..) | Expr::Bool(..))
    };
    attrs
        .iter()
        .all(|a| matches!(a.name.as_str(), "width" | "height") || fixed(a))
        && Node::walk(children).all(|node| match node {
            Node::Element { tag, attrs, .. } => {
                crate::components_frames::SVG_INNER_TAGS.contains(&tag.as_str())
                    && attrs.iter().all(fixed)
            }
            _ => false,
        })
}

/// Only a direct read preserves the caller's validated string unchanged.
pub(crate) fn direct_svg_tint_prop<'a>(
    node_tag: &str,
    a: &'a Attr,
    rows: &[StyleId],
    props: &BTreeMap<&str, &Ty>,
    derives: &BTreeMap<&str, &Expr>,
) -> Option<&'a str> {
    if a.name != "color" || rows != [StyleId::TextColor] {
        return None;
    }
    if !matches!(node_tag, "svg" | "path") {
        return None;
    }
    let Expr::Ident(prop_name, _) = strip_typed(&a.value) else {
        return None;
    };
    if derives.contains_key(prop_name.as_str()) {
        return None;
    }
    props
        .get(prop_name.as_str())
        .is_some_and(|ty| matches!(**ty, Ty::String))
        .then_some(prop_name.as_str())
}

/// Strip transparent `Expr::Typed` wrappers inserted by `ascribe_use_args`.
fn strip_typed(mut e: &Expr) -> &Expr {
    while let Expr::Typed(inner, ..) = e {
        e = inner;
    }
    e
}

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) enum StyleUse {
    Color,
    // A prop consumed by both rows must satisfy the stricter length rule.
    Length,
}
pub(crate) type StyleProps = BTreeMap<String, BTreeMap<String, StyleUse>>;

/// Whether a caller's tint argument expression is proved to evaluate exclusively to static
/// color string leaves (literal hex, design token, `light-dark(...)`, `currentColor`, role,
/// or conditional branches over them) with no unrewritten composite `var(...)` call.
fn proved_tint_expr(expr: &Expr) -> bool {
    proved_string_expr(
        expr,
        &BTreeMap::new(),
        StyleUse::Color,
        None,
        &[],
        &mut |_| false,
        0,
    )
}

/// Whether `expr` evaluates exclusively to static non-`var(` string literals, pure `fn`
/// calls over static string arms, unshadowed caller `derive`s resolving to the same, or
/// visible props accepted by the caller.
pub(crate) fn proved_string_expr(
    expr: &Expr,
    fns: &BTreeMap<&str, &contract_syntax::FnDecl>,
    kind: StyleUse,
    caller: Option<&Component>,
    shadowed: &[&str],
    accept: &mut dyn FnMut(&str) -> bool,
    depth: usize,
) -> bool {
    const MAX_FN_DEPTH: usize = 8;
    if depth > MAX_FN_DEPTH {
        return false;
    }
    let no_opt_nums = BTreeSet::new();
    for (leaf, bound) in crate::components_frames::scoped_style_results(expr, &no_opt_nums) {
        match leaf {
            Expr::Call(fn_name, args, _) if fns.contains_key(fn_name.as_str()) => {
                let decl = fns[fn_name.as_str()];
                if decl.params.len() != args.len() {
                    return false;
                }
                // Only trace pure fns whose result arms are closed static literals (no param returned).
                if !proved_string_expr(&decl.body, fns, kind, None, &[], accept, depth + 1) {
                    return false;
                }
            }
            Expr::Ident(name, _) => {
                // A view-level (`for`/`match`) or expression-level (`let`/`match`) local
                // binder hides any same-named caller prop or derive.
                if shadowed.contains(&name.as_str())
                    || bound.iter().any(|&(b, _)| b == name.as_str())
                {
                    return false;
                }
                let Some(caller) = caller else {
                    return false;
                };
                if contract_syntax::inline::visible_prop(caller, name, shadowed).is_some() {
                    if !accept(name) {
                        return false;
                    }
                    continue;
                }
                let Some(derive) = caller.derives.iter().find(|d| d.name == *name) else {
                    return false;
                };
                // Component-level derives resolve in component scope (outside view-level binders).
                if !proved_string_expr(
                    &derive.expr,
                    fns,
                    kind,
                    Some(caller),
                    &[],
                    accept,
                    depth + 1,
                ) {
                    return false;
                }
            }
            Expr::Str(text, _) => {
                // Unrewritten composite `var(--...)` (e.g. `light-dark(var(--brand), #fff)`)
                // relies on `var_tokens::carry` over expanded element attributes; keep that
                // call site inline so token rewriting and fallback warnings stay identical.
                if text
                    .as_bytes()
                    .windows(4)
                    .any(|w| w.eq_ignore_ascii_case(b"var("))
                {
                    return false;
                }
                // Reject multi-value side lists (e.g. `"#111 #222"` on `border-color`) and
                // negative length literals (e.g. `"-10px"`, which inline ignores at boot
                // while a framed body refuses) so framed and inline match identically.
                if !text.is_empty()
                    && ((kind == StyleUse::Length && text.trim_start().starts_with('-'))
                        || exact_kernel_style::style::sides::values(text).len() != 1)
                {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

/// Resolve `prop` on a `Node::Use` to its explicit argument expression, or to the
/// component's declared default (`file.prop_default(name, prop)`) when omitted.
/// Returns `(expr, is_explicit)` so callers never treat an omitted default as a
/// caller-scope prop forward.
pub(crate) fn resolved_use_arg<'a>(
    file: &'a contract_syntax::File,
    name: &str,
    args: &'a [Attr],
    prop: &str,
) -> Option<(&'a Expr, bool)> {
    if let Some(arg) = args.iter().find(|a| a.name == prop) {
        return Some((&arg.value, true));
    }
    file.prop_default(name, prop).map(|d| (d, false))
}

/// Whether all admitted SVG tint props of `name` have proved caller argument expressions in `args`.
pub(crate) fn use_tint_proved(
    file: &contract_syntax::File,
    name: &str,
    args: &[Attr],
    svg_tint_props: &BTreeMap<String, BTreeSet<String>>,
) -> bool {
    let Some(required) = svg_tint_props.get(name) else {
        return true;
    };
    required.iter().all(|prop| {
        resolved_use_arg(file, name, args, prop).is_some_and(|(expr, _)| proved_tint_expr(expr))
    })
}

/// Whether all admitted dimension string props of `name` have proved caller argument
/// expressions in `args`: either a static literal / branch over static literals, an
/// unshadowed caller `derive` resolving to the same, or a direct forward of a proved
/// dimension prop of `caller`.
pub(crate) fn use_dimension_proved(
    file: &contract_syntax::File,
    name: &str,
    args: &[Attr],
    dimension_props: &StyleProps,
    caller: &Component,
    shadowed: &[&str],
    fns: &BTreeMap<&str, &contract_syntax::FnDecl>,
) -> bool {
    let Some(required) = dimension_props.get(name) else {
        return true;
    };
    let caller_dims = dimension_props.get(&caller.name);
    required.iter().all(|(prop, &kind)| {
        resolved_use_arg(file, name, args, prop).is_some_and(|(expr, explicit)| {
            proved_string_expr(
                expr,
                fns,
                kind,
                explicit.then_some(caller),
                if explicit { shadowed } else { &[] },
                &mut |name| {
                    caller_dims
                        .and_then(|props| props.get(name))
                        .is_some_and(|&proof| proof >= kind)
                },
                0,
            )
        })
    })
}

/// Validate an optional SVG paint argument (`option<string>`) strictly against the exact
/// consumer `StyleId`s (`Fill`, `Stroke`), rejecting invalid defaults/literals and keeping
/// generic dimension validation untouched.
fn proved_optional_paint_expr(
    expr: &Expr,
    consumer_rows: &BTreeSet<StyleId>,
    fns: &BTreeMap<&str, &contract_syntax::FnDecl>,
    caller_proved: Option<&BTreeMap<String, BTreeSet<StyleId>>>,
    shadowed: &[&str],
    depth: usize,
) -> bool {
    const MAX_FN_DEPTH: usize = 8;
    if depth > MAX_FN_DEPTH {
        return false;
    }
    for (leaf, bound) in crate::components_frames::scoped_style_results(expr, &BTreeSet::new()) {
        match leaf {
            Expr::None(_) => {}
            Expr::Some(inner, _) => {
                if !proved_paint_string_expr(inner, consumer_rows, fns, depth + 1) {
                    return false;
                }
            }
            Expr::Ident(prop, _) => {
                let ok = !shadowed.contains(&prop.as_str())
                    && !bound.iter().any(|(name, _)| *name == prop)
                    && caller_proved
                        .and_then(|map| map.get(prop.as_str()))
                        .is_some_and(|parent_rows| consumer_rows.is_subset(parent_rows));
                if !ok {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

fn proved_paint_string_expr(
    expr: &Expr,
    consumer_rows: &BTreeSet<StyleId>,
    fns: &BTreeMap<&str, &contract_syntax::FnDecl>,
    depth: usize,
) -> bool {
    const MAX_FN_DEPTH: usize = 8;
    if depth > MAX_FN_DEPTH {
        return false;
    }
    for leaf in crate::components_frames::style_results(expr) {
        match leaf {
            Expr::Call(fn_name, args, _) if fns.contains_key(fn_name.as_str()) => {
                let decl = fns[fn_name.as_str()];
                if decl.params.len() != args.len() {
                    return false;
                }
                if !proved_paint_string_expr(&decl.body, consumer_rows, fns, depth + 1) {
                    return false;
                }
            }
            Expr::Str(text, _) => {
                if text
                    .as_bytes()
                    .windows(4)
                    .any(|w| w.eq_ignore_ascii_case(b"var("))
                {
                    return false;
                }
                let mut probe = exact_kernel_style::StyleProps::default();
                let val =
                    exact_kernel_style::StyleValue::Text(std::borrow::Cow::Borrowed(text.as_str()));
                for &row in consumer_rows {
                    if probe.set_dynamic(row, &val).is_err() {
                        return false;
                    }
                }
            }
            _ => return false,
        }
    }
    true
}

/// Whether all admitted optional paint props of `name` are proved against their exact consumer `StyleId`s.
pub(crate) fn use_optional_paint_proved(
    file: &contract_syntax::File,
    name: &str,
    args: &[Attr],
    optional_paint_props: &BTreeMap<String, BTreeMap<String, BTreeSet<StyleId>>>,
    caller: &Component,
    shadowed: &[&str],
    fns: &BTreeMap<&str, &contract_syntax::FnDecl>,
) -> bool {
    let Some(required) = optional_paint_props.get(name) else {
        return true;
    };
    let caller_paints = optional_paint_props.get(&caller.name);
    required.iter().all(|(prop, rows)| {
        resolved_use_arg(file, name, args, prop).is_some_and(|(expr, explicit)| {
            proved_optional_paint_expr(
                expr,
                rows,
                fns,
                explicit.then_some(caller_paints).flatten(),
                shadowed,
                0,
            )
        })
    })
}

/// Whether inlining a non-compiled self-contained `<svg>` child into a compiled parent body
/// would introduce a non-proved `color=<prop>` binding inside that parent. `args` are as
/// authored, so an omitted prop takes its declared default.
pub(crate) fn has_inline_unproved_svg_tint(file: &File, target: &Component, args: &[Attr]) -> bool {
    if !is_self_contained_svg_component(target) {
        return false;
    }
    let prop_names: BTreeSet<&str> = target.props.iter().map(|p| p.name.as_str()).collect();
    let proved = |prop: &str| {
        let supplied = args.iter().find(|a| a.name == prop).map(|a| &a.value);
        supplied
            .or_else(|| file.prop_default(&target.name, prop))
            .is_some_and(proved_tint_expr)
    };
    Node::walk(&target.view).any(|node| {
        let Node::Element { tag, attrs, .. } = node else {
            return false;
        };
        if !matches!(tag.as_str(), "svg" | "path") {
            return false;
        }
        attrs.iter().any(|a| {
            a.name == "color"
                && matches!(strip_typed(&a.value), Expr::Ident(p, _) if prop_names.contains(p.as_str())
                    && !proved(p))
        })
    })
}

#[test]
fn a_local_paint_does_not_inherit_the_proof_of_a_prop() {
    let span = Default::default();
    let rows = BTreeSet::from([StyleId::Fill]);
    let props = BTreeMap::from([("ink".to_owned(), rows.clone())]);
    let proved = |expr: &Expr| {
        proved_optional_paint_expr(expr, &rows, &BTreeMap::new(), Some(&props), &[], 0)
    };
    let ink = Expr::Ident("ink".into(), span);
    assert!(proved(&ink));
    let invalid = Expr::Some(Box::new(Expr::Str("bad-paint".into(), span)), span);
    assert!(!proved(&invalid));
    assert!(!proved(&Expr::Let {
        name: "ink".into(),
        value: Box::new(invalid),
        body: Box::new(ink),
        span,
    }));
}
