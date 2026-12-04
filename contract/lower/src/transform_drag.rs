//! Compile-time checks for `transformDragAxis`, `transformDragBounds`, and
//! optional `transformgeometry` on 1-axis confined drags (LLP 1057.001 §4, #2534).

use crate::{err, error, LowerError};
use contract_syntax::{Attr, Expr, Span};
use exact_kernel::{TransformDragAxis, TransformDragBounds};

pub(crate) const AXIS_WORDS: &[&str] = &["both", "x", "y"];
pub(crate) const AXIS_MSG: &str =
    "`transformDragAxis` takes \"both\" (default: free pan and pinch), \"x\", or \"y\"";
pub(crate) const BOUNDS_MSG: &str = "`transformDragBounds` takes two CSS length-percentages `\"<min> <max>\"` (e.g. `\"0px 320px\"` or `\"-100% 0\"`), with `min <= max` when units match";

pub(crate) fn check_bounds_literal(s: &str, span: Span) -> Result<(), LowerError> {
    if TransformDragBounds::parse(s).is_none() {
        return err("lower-attr-value", BOUNDS_MSG, span);
    }
    Ok(())
}

#[derive(Clone)]
struct AncestorInfo<'a> {
    id: Option<&'a str>,
    confined_or_dynamic: bool,
}

fn attr<'a>(attrs: &'a [Attr], name: &str) -> Option<&'a Attr> {
    attrs.iter().find(|a| a.name == name)
}

fn axis_confined_or_dynamic(attrs: &[Attr]) -> bool {
    match attr(attrs, "transformDragAxis").map(|a| &a.value) {
        None => false,
        Some(Expr::Str(s, _)) => {
            TransformDragAxis::parse(s).is_some_and(TransformDragAxis::is_confined)
        }
        // Dynamic expression: runtime `transform_drag_binding` validates.
        Some(_) => true,
    }
}

/// Validate cross-element `transformDragAxis` / `transformDragBounds` and
/// optional `transformgeometry` on 1-axis confined drags in the expanded view.
pub(crate) fn check_view(checked: &contract_types::Checked<'_>, refusals: &mut error::Refusals) {
    if refusals.at_limit() {
        return;
    }
    let checking = contract_checking::Checking::new(checked);
    let view = checking.expanded();
    if !view.walk().any(|node| {
        node.element().is_some_and(|(_, _, attrs)| {
            attrs.iter().any(|a| {
                matches!(
                    a.name.as_str(),
                    "transformDragBounds" | "transformrelease" | "transformDragAxis"
                )
            })
        })
    }) {
        return;
    }

    let walk = view.walk_with(Vec::<AncestorInfo<'_>>::new(), |visit, ancestors| {
        let Some((_, _, attrs)) = visit.element() else {
            return ancestors.clone();
        };
        let mut next = ancestors.clone();
        let id = match attr(attrs, "id").map(|a| &a.value) {
            Some(Expr::Str(s, _)) if !s.is_empty() => Some(s.as_str()),
            _ => None,
        };
        next.push(AncestorInfo {
            id,
            confined_or_dynamic: axis_confined_or_dynamic(attrs),
        });
        next
    });

    for (visit, ancestors) in walk {
        let Some((_, _, attrs)) = visit.element() else {
            continue;
        };
        if let Some(bounds) = attr(attrs, "transformDragBounds") {
            if !axis_confined_or_dynamic(attrs)
                && refusals.record(LowerError {
                    id: "lower-attr-value",
                    message: "`transformDragBounds` requires `transformDragAxis=\"x\"` or `transformDragAxis=\"y\"` on the same element".into(),
                    span: bounds.span,
                })
            {
                return;
            }
        }
        if let Some(release) = attr(attrs, "transformrelease") {
            if attr(attrs, "transformgeometry").is_none() {
                let allowed = match attr(attrs, "transformDragFor").map(|a| &a.value) {
                    Some(Expr::Str(name, _)) if !name.is_empty() => ancestors
                        .iter()
                        .rev()
                        .any(|a| a.id == Some(name.as_str()) && a.confined_or_dynamic),
                    Some(Expr::Str(_, _)) | None => false,
                    // Dynamic `transformDragFor`: allow if any ancestor is confined/dynamic.
                    Some(_) => ancestors.iter().any(|a| a.confined_or_dynamic),
                };
                if !allowed
                    && refusals.record(LowerError {
                        id: "lower-transform-drag-handlers",
                        message: "`transformrelease` without `transformgeometry`: a transform drag needs both (the page's geometry and the release), or set `transformDragAxis=\"x\"` / `\"y\"` on its target; add `transformgeometry=`".into(),
                        span: release.span,
                    })
                {
                    return;
                }
            }
        }
    }
}
