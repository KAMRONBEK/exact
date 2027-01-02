//! Checks on attributes and the elements that take them.

use crate::{err, values, LowerError};
use contract_syntax::{Attr, Expr};

/// The bottom bar names a scroll target in every branch of its value.
pub(super) fn names_scroll_target(value: &Expr) -> bool {
    match value {
        Expr::Str(word, _) => exact_kernel_style::safe_area::bottom_bar(word).is_some(),
        Expr::Ternary(_, yes, no, _) => names_scroll_target(yes) && names_scroll_target(no),
        _ => false,
    }
}

pub(crate) fn check_owner_clearance(expanded: &[Attr]) -> Result<(), LowerError> {
    if let Some(a) = expanded
        .iter()
        .find(|a| a.name == "-exact-additional-safe-area")
    {
        if expanded.iter().any(|b| {
            matches!(
                b.name.as_str(),
                "navigationBack" | "-exact-safe-area" | "-exact-safe-area-padding"
            ) || (b.name == "role" && matches!(&b.value, Expr::Str(role, _) if role=="tabpanel"))
        }) {
            return err(
                "lower-attr-value",
                "Use additional safe area on a route or descendant without safe-area padding",
                a.span,
            );
        }
    }
    if let Some(a) = expanded
        .iter()
        .find(|a| a.name == "-exact-safe-area-padding")
    {
        if expanded.iter().any(|b| {
            matches!(
                b.name.as_str(),
                "navigationKey" | "navigationBack" | "-exact-safe-area" | "-exact-safe-area-ignore"
            ) || (b.name == "role" && matches!(&b.value, Expr::Str(role, _) if role=="tabpanel"))
        }) {
            return err(
                "lower-attr-value",
                "Reserve space on a descendant box and put the edge opt-out on its child",
                a.span,
            );
        }
    }
    if let Some(a) = expanded
        .iter()
        .find(|a| a.name == "-exact-directional-layout-margins")
    {
        if expanded.iter().any(|b| b.name == "-exact-layout-margins") {
            return err(
                "lower-attr-value",
                "Choose either physical or directional layout margins on a view",
                a.span,
            );
        }
    }
    if let Some(a) = expanded
        .iter()
        .find(|a| a.name == "-exact-safe-area-ignore")
    {
        let (_, aligned) = values::safe_area_ignore(&a.value)?;
        if (aligned && expanded.iter().any(|b| b.name == "navigationKey"))
            || expanded
                .iter()
                .any(|b| matches!(b.name.as_str(), "navigationBack" | "-exact-safe-area"))
        {
            return err(
                "lower-attr-value",
                "Use one safe-area property on a route or descendant. Only descendants can align",
                a.span,
            );
        }
    }
    // @ref LLP 1123 D4 — the opt-out is a content owner's: a route or a
    // tab panel, whose host clears its chrome. On any other box it would
    // turn nothing off.
    if let Some(a) = expanded.iter().find(|a| a.name == "-exact-safe-area") {
        let owner = expanded.iter().any(|b| {
            b.name == "navigationKey"
                || (b.name == "role" && matches!(&b.value, Expr::Str(r, _) if r == "tabpanel"))
        });
        if !owner {
            return err(
                    "lower-attr-value",
                    format!("`{}` turns off a content owner's clearance of its chrome, so it goes on a route (a box with `navigationKey`) or a `tabpanel`; elsewhere pad with `var(--exact-safe-area-inset-*)`", a.name),
                    a.span,
                );
        }
    }
    Ok(())
}

/// A gesture takes its element's own offset as a number of pixels, once per change of the app.
pub(crate) fn check_gesture_offset(attrs: &[Attr]) -> Result<(), LowerError> {
    use exact_kernel_style::style::offset::Offset;
    if !attrs.iter().any(|a| a.name == "gesture") {
        return Ok(());
    }
    for a in attrs.iter().filter(|a| a.name == "translate") {
        crate::svg::each_literal(&a.value, &mut |text, _| {
            if Offset::read(text).is_none() {
                return Ok(());
            }
            let why = "has a calculation or a viewport length, and a `gesture` moves the same element. Put `translate` on a box around it";
            err(
                "lower-attr-value",
                format!("`translate=\"{text}\"` {why}"),
                a.span,
            )
        })?;
    }
    Ok(())
}

/// A host can find a pan boundary on a layout box or pressable control.
pub(crate) fn check_layout_pan(attrs: &[Attr], boxed: bool) -> Result<(), LowerError> {
    let has = |name| attrs.iter().any(|a| a.name == name);
    if has("pan") && !has("gesture") {
        return Ok(());
    }
    for (name, id) in [
        ("pancancel", "lower-layout-pan-cancel"),
        (crate::dataset::PAN_START, "lower-layout-pan-start"),
    ] {
        if let Some(a) = attrs.iter().find(|a| a.name == name) {
            if name == crate::dataset::PAN_START && crate::dataset::bounds_outer_pan(&a.value) {
                if boxed && !has("gesture") {
                    continue;
                }
                return err(id, "`-exact-pan-start=\"none\"` goes on a layout box, button or link without a `gesture`. Put this element in a `box` with `-exact-pan-start=\"none\"`.", a.span);
            }
            return err(id, format!("`{name}` needs a layout `pan` handler on the same element. Keep a gesture program on a separate element."), a.span);
        }
    }
    Ok(())
}

pub(super) fn keyboard_context(tag: &str, a: &Attr) -> Result<(), LowerError> {
    if !matches!(tag, "input" | "textarea") {
        return err(
            "lower-attr-tag",
            "`-exact-keyboard-context` belongs on an `input` or `textarea`",
            a.span,
        );
    }
    if !matches!(&a.value, Expr::Str(value, _) if !value.trim().is_empty()) {
        return err(
            "lower-attr-value",
            r#"`-exact-keyboard-context` needs a nonempty literal role such as "word""#,
            a.span,
        );
    }
    Ok(())
}
