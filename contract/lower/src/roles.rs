//! Literal role results checked against the schema (LLP 1166.002 D3).
use crate::{err, spelling, LowerError};
use contract_syntax::{Attr, Expr, Span};
use contract_types::Ty;
use exact_kernel_style::{PropId, ARIA_ROLES};

/// Visit each result of a role or ID reference. A value unknown here is `None`.
pub(crate) fn literals<'a, E>(
    value: &'a Expr,
    visit: &mut impl FnMut(Option<&'a str>, Span) -> Result<(), E>,
) -> Result<(), E> {
    results(value).try_for_each(|arm| match arm {
        Expr::Str(text, span) => visit(Some(text), *span),
        _ => visit(None, arm.span()),
    })
}

fn results(value: &Expr) -> impl Iterator<Item = &Expr> {
    let mut pending = vec![value];
    std::iter::from_fn(move || {
        while let Some(arm) = pending.pop() {
            match arm {
                Expr::Ternary(_, yes, no, _)
                | Expr::Match {
                    some: yes,
                    none: no,
                    ..
                } => {
                    pending.push(no);
                    pending.push(yes);
                }
                Expr::EnumMatch { arms, .. } => {
                    pending.extend(arms.iter().rev().map(|arm| &arm.body))
                }
                Expr::Let { body, .. } | Expr::Some(body, _) | Expr::Typed(body, ..) => {
                    pending.push(body)
                }
                _ => return Some(arm),
            }
        }
        None
    })
}

/// The role that applies to a written `role` (WAI-ARIA 1.3 §5.4: the first
/// token that names a role, matched ASCII case-insensitively, as the web
/// host's `role_is` reads one), in ARIA's own spelling.
pub(crate) fn applied(written: &str) -> Option<&'static str> {
    written.split_ascii_whitespace().find_map(|token| {
        ARIA_ROLES
            .iter()
            .find(|role| role.eq_ignore_ascii_case(token))
            .copied()
    })
}

fn native_role(tag: &str, element: &crate::tags::Tag) -> Option<&'static str> {
    use PropId::{AccessibilityRole, SemanticTag};
    if let Some((_, role)) = element
        .fixed_props
        .iter()
        .find(|(id, _)| *id == AccessibilityRole)
    {
        return Some(role);
    }
    Some(match tag {
        "tr" => "row",
        "td" => "cell",
        "th" => "columnheader",
        "input" | "textarea" if element.node_type == exact_kernel_style::NodeType::TextInput => {
            "textbox"
        }
        "image" | "svg" => "img",
        "hr" => "separator",
        "nav" => "navigation",
        "aside" => "complementary",
        "header" => "banner",
        "footer" => "contentinfo",
        "section" => "region",
        "thead" | "tbody" | "tfoot" => "rowgroup",
        "em" => "emphasis",
        "dt" => "term",
        "dd" => "definition",
        _ => element.fixed_props.iter().find_map(|&(id, name)| {
            (id == SemanticTag && ARIA_ROLES.contains(&name)).then_some(name)
        })?,
    })
}

pub(crate) fn check_widgets(
    tag: &str,
    element: &crate::tags::Tag,
    attrs: &[Attr],
) -> Result<(), LowerError> {
    for attr in attrs {
        let allowed = match attr.name.as_str() {
            "aria-multiselectable" => "listbox tree grid treegrid tablist",
            "aria-readonly" if element.node_type == exact_kernel_style::NodeType::TextInput
                || matches!(contract_syntax::input_control(tag, attrs), Some("date" | "time" | "datetime-local")) => {
                return err("lower-attr-tag", format!("Use `readonly` on `{tag}` in place of `aria-readonly`."), attr.span);
            }
            "aria-readonly" => "checkbox columnheader combobox grid gridcell listbox radiogroup rowheader searchbox slider spinbutton switch textbox treegrid",
            "aria-posinset" | "aria-setsize" => "article comment listitem menuitem menuitemcheckbox menuitemradio option radio row tab treeitem",
            "aria-rowcount" | "aria-colcount" => "table grid treegrid",
            "aria-rowindex" | "aria-colindex" => "row cell gridcell columnheader rowheader",
            "aria-roledescription" => "",
            _ => continue,
        };
        let accepts =
            |role: &str| allowed.is_empty() || allowed.split_ascii_whitespace().any(|r| r == role);
        let native = native_role(tag, element);
        let valid = match attrs.iter().rev().find(|a| a.name == "role") {
            Some(a) => results(&a.value).any(|arm| match arm {
                Expr::Str(text, _) => applied(text).or(native).is_some_and(accepts),
                _ => true,
            }),
            None => native.is_some_and(accepts),
        };
        if !valid {
            let remedy = if allowed.is_empty() {
                r#"give the element a role, such as `role="group"`, or use an element with a native role"#.to_string()
            } else {
                format!("use one of the roles {}", allowed.replace(' ', ", "))
            };
            return err(
                "lower-attr-tag",
                format!("For `{}`, {remedy}.", attr.name),
                attr.span,
            );
        }
    }
    Ok(())
}

pub(crate) fn widget_value<'a>(
    prop: PropId,
    value: &Expr,
    ty: &'a Ty,
) -> Result<&'a Ty, LowerError> {
    let Some(attr) = prop.widget_aria() else {
        return Ok(ty);
    };
    for literal in results(value) {
        if let (Some(min), Some(n)) = (attr.min, crate::values::numeric_literal(literal)) {
            if !attr.accepts_number(n) {
                return err(
                    "lower-attr-value",
                    format!(
                        "`{}` takes a whole number from {min} to {}.",
                        attr.name,
                        i32::MAX
                    ),
                    literal.span(),
                );
            }
        }
        if prop == PropId::AccessibilityRoleDescription
            && matches!(literal, Expr::Str(s, _) if s.trim().is_empty())
        {
            return err(
                "lower-attr-value",
                "`aria-roledescription` takes a nonempty string.",
                literal.span(),
            );
        }
    }
    Ok(match ty {
        Ty::Option(inner) => inner,
        _ => ty,
    })
}

pub(crate) fn check(value: &Expr) -> Result<(), LowerError> {
    literals(value, &mut |text, span| {
        let Some(text) = text else { return Ok(()) };
        // An empty role is no role, as in HTML: one arm of a computed role.
        if text.trim().is_empty() || applied(text).is_some() {
            return Ok(());
        }
        const ABSTRACT: &[&str] = &[
            "command",
            "composite",
            "input",
            "landmark",
            "range",
            "roletype",
            "section",
            "sectionhead",
            "select",
            "structure",
            "widget",
            "window",
        ];
        if let Some(role) = text
            .split_ascii_whitespace()
            .find(|word| ABSTRACT.iter().any(|role| role.eq_ignore_ascii_case(word)))
        {
            return err("lower-unknown-role", format!("`role=\"{text}\"`: `{role}` is an abstract role; ARIA forbids authors to write an abstract role"), span);
        }
        let lower = text.to_ascii_lowercase();
        let hint = spelling::similar_in(lower.split_ascii_whitespace(), |word| {
            ARIA_ROLES.contains(&word)
        })
        .map(|role| format!("; did you mean `{role}`?"))
        .unwrap_or_default();
        err(
            "lower-unknown-role",
            format!("`role=\"{text}\"` has no concrete ARIA role{hint}"),
            span,
        )
    })
}
