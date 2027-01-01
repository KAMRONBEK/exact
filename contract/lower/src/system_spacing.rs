//! `-exact-system`, the distances of SwiftUI's own stacks and padding
//! (`exact_schema::spacing`): where an author can write it, and its padding as the number.
use super::{err, Attr, Expr, LowerError, Span};
use contract_syntax::TemplatePart;
use exact_kernel_style::spacing::{BETWEEN_BOXES, NAME, PADDING};

fn is_gap(name: &str) -> bool {
    matches!(name, "gap" | "row-gap" | "column-gap")
}

/// An absent arm uses the element's default for this property.
fn only(value: &Expr, words: &[&str], default_ok: bool) -> bool {
    let accepts = |arm| only(arm, words, default_ok);
    match crate::values::style_input(value) {
        Expr::None(_) => default_ok,
        Expr::Str(text, _) => words.contains(&text.trim()),
        Expr::Ternary(_, yes, no, _)
        | Expr::Match {
            some: yes,
            none: no,
            ..
        } => accepts(yes) && accepts(no),
        Expr::Let { body, .. } | Expr::Some(body, _) => accepts(body),
        Expr::EnumMatch { arms, .. } => arms.iter().all(|arm| accepts(&arm.body)),
        _ => false,
    }
}

/// Keep the flex checks even when the target uses a fixed gap, so a shared
/// style cannot pass on the web and fail on Apple for the same container.
pub(crate) fn lower(
    tag: &str,
    attrs: &[Attr],
    platform: Option<&str>,
    site: Option<&mut Option<Span>>,
) -> Result<Option<Vec<Attr>>, LowerError> {
    let fixed = matches!(platform, Some("web" | "android" | "linux" | "windows"));
    let mut settled = None;
    let (mut first, mut gap) = (None, None);
    for (at, attr) in attrs.iter().enumerate() {
        let padding = attr.name.starts_with("padding");
        if !(padding || is_gap(&attr.name)) {
            continue;
        }
        let mut value = attr.value.clone();
        if settle(&mut value, padding, fixed)? {
            settled.get_or_insert_with(|| attrs.to_vec())[at].value = value;
            first.get_or_insert(attr.span);
            gap = gap.or(Some(attr).filter(|_| !padding));
        }
    }
    if let (false, Some(site), Some(first)) = (fixed, site, first) {
        site.get_or_insert(first);
    }
    if let Some(gap) = gap {
        let allows = |name: &str, words: &[&str], default_ok| {
            attrs
                .iter()
                .rfind(|a| a.name == name)
                .map_or(default_ok, |a| only(&a.value, words, default_ok))
        };
        let flex = allows(
            "display",
            &["flex", "inline-flex", "none"],
            matches!(tag, "column" | "row"),
        );
        if !flex {
            return err(
                "lower-attr-value",
                format!(
                    r#"`{}="{NAME}"` needs a flex container. Set `display="flex"` or write a numeric gap."#,
                    gap.name
                ),
                gap.span,
            );
        }
        // A wrapping column has no single sequence of adjacent text edges.
        if !allows("flex-direction", &["row", "row-reverse"], tag != "column")
            && !allows("flex-wrap", &["nowrap"], true)
        {
            return err(
                "lower-attr-value",
                format!(
                    r#"`{}="{NAME}"` cannot space a wrapping column. Set `flex-wrap="nowrap"` or write a numeric gap."#,
                    gap.name
                ),
                gap.span,
            );
        }
    }
    Ok(settled)
}

/// Only a pairwise gap needs the word in the plan.
fn settle(value: &mut Expr, padding: bool, fixed: bool) -> Result<bool, LowerError> {
    let asks = |text: &str| text.split_ascii_whitespace().any(|word| word == NAME);
    Ok(match value {
        Expr::Str(text, span) if asks(text) => {
            let points = if padding {
                Some(PADDING)
            } else {
                fixed.then_some(f64::from(BETWEEN_BOXES))
            };
            if let Some(n) = points.filter(|_| text.trim() == NAME) {
                *value = Expr::Number(n, *span);
            } else {
                let sides = text
                    .split_ascii_whitespace()
                    .map(|word| match (word, points) {
                        (NAME, Some(n)) => format!("{n}px"),
                        _ => word.into(),
                    });
                *text = sides.collect::<Vec<_>>().join(" ");
            }
            true
        }
        Expr::Template(parts, span) => {
            let holds = |part: &TemplatePart| matches!(part, TemplatePart::Text(t) if asks(t));
            if parts.iter().any(holds) {
                let side = if padding { "padding-block" } else { "row-gap" };
                return err(
                    "lower-attr-value",
                    format!("`{NAME}` cannot stand in a template. Give it an attribute of its own: `{side}=\"{NAME}\"`"),
                    *span,
                );
            }
            false
        }
        Expr::Ternary(_, yes, no, _)
        | Expr::Match {
            some: yes,
            none: no,
            ..
        } => settle(yes, padding, fixed)? | settle(no, padding, fixed)?,
        Expr::EnumMatch { arms, .. } => {
            let mut any = false;
            for arm in arms {
                any |= settle(&mut arm.body, padding, fixed)?;
            }
            any
        }
        Expr::Let { body, .. } | Expr::Typed(body, _, _) => settle(body, padding, fixed)?,
        _ => false,
    })
}
