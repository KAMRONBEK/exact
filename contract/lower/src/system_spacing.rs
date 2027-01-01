//! `-exact-system`, the distances of SwiftUI's own stacks and padding
//! (`exact_schema::spacing`): where an author can write it, and its padding as the number.
use super::{err, Attr, Expr, LowerError, Span};
use contract_syntax::TemplatePart;
use exact_kernel_style::spacing::{BETWEEN_BOXES, NAME, PADDING};

pub(crate) const DEFAULT_GAP: &str = "-exact-default-gap";

/// A layout wrapper keeps its own spacing while passing the default to its children.
pub(crate) const WRAPPER: &str = "ua:stack-wrapper";

pub(crate) fn wrapper(span: Span) -> Attr {
    Attr {
        name: WRAPPER.into(),
        value: Expr::Bool(true, span),
        span,
        written: crate::IMPLIED,
    }
}

pub(super) fn declaration(attrs: &[Attr]) -> Option<&Attr> {
    attrs.iter().rfind(|a| a.name == DEFAULT_GAP)
}

impl crate::Lowerer<'_> {
    pub(super) fn stack_default(
        &self,
        tag: &str,
        span: Span,
        wrapper: bool,
        attrs: &[Attr],
        carried: &mut Vec<Attr>,
    ) -> Result<Option<Vec<Attr>>, LowerError> {
        let mut rows = None;
        let own = declaration(attrs);
        if let Some(attr) = own {
            if tag == "hr"
                || !(crate::attrs::sizing::container(tag)
                    || matches!(tag, "button" | "link" | "summary"))
            {
                return err(
                    "lower-attr-value",
                    format!("Move `{DEFAULT_GAP}` from `{tag}` to a container such as `column` or `view`."),
                    attr.span,
                );
            }
            if !matches!(&attr.value, Expr::Str(word, _) if word.trim() == NAME)
                && !matches!(attr.value, Expr::Number(0., _))
            {
                return err(
                    "lower-attr-value",
                    format!(
                        r#"Use `{DEFAULT_GAP}="{NAME}"` for system spacing or `{DEFAULT_GAP}=0` to restore the usual stack defaults."#
                    ),
                    attr.span,
                );
            }
            carried.push(attr.clone());
            rows = Some(
                attrs
                    .iter()
                    .filter(|a| a.name != DEFAULT_GAP)
                    .cloned()
                    .collect::<Vec<_>>(),
            );
        }
        // A gap on a radio group can turn a segmented control into separate buttons.
        if matches!(tag, "row" | "column")
            && !wrapper
            && !attrs
                .iter()
                .any(|a| is_gap(&a.name) || a.name == "alertPart")
            && attrs.iter().rfind(|a| a.name == "role").is_none_or(|role| {
                only(
                    &role.value,
                    &|word| !matches!(word, "radiogroup" | "tablist"),
                    true,
                )
            })
        {
            let default = own.or_else(|| {
                self.inherited_styles
                    .iter()
                    .rev()
                    .find_map(|frame| declaration(frame))
            });
            if let Some(attr) = default {
                self.check_carried(std::slice::from_ref(attr), tag)?;
                if matches!(attr.value, Expr::Number(0., _)) {
                    return Ok(rows);
                }
                rows.get_or_insert_with(|| attrs.to_vec()).push(Attr {
                    name: "gap".into(),
                    written: crate::IMPLIED,
                    span,
                    value: Expr::Str(NAME.into(), span),
                });
            }
        }
        Ok(rows)
    }
}

fn is_gap(name: &str) -> bool {
    matches!(name, "gap" | "row-gap" | "column-gap")
}

/// An absent arm uses the element's default for this property.
fn only(value: &Expr, allowed: &impl Fn(&str) -> bool, default_ok: bool) -> bool {
    let accepts = |arm| only(arm, allowed, default_ok);
    match crate::values::style_input(value) {
        Expr::None(_) => default_ok,
        Expr::Str(text, _) => allowed(text.trim()),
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
                .map_or(default_ok, |a| {
                    only(&a.value, &|word| words.contains(&word), default_ok)
                })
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
