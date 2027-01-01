//! Admission of a binding whose value is a literal.
use super::selected::CheckedBinding;
use super::*;
use exact_core::style_ir::StylePropId as P;

/// Reads the value into `c`, and reports what the product does not link for it.
pub(super) fn inspect<const SELECT: u32>(
    p: &Plan,
    links: Links,
    b: exact_plan::BindingsRow,
    key: &str,
    rule: Lower,
    value: code::Value,
    c: &mut CheckedBinding,
    emit: &mut impl FnMut(&str),
) {
    let styled = SELECT & STYLE_MASK != 0;
    let styles = links.styles.filter(|_| styled);
    let named = styles.and_then(|s| s.named);
    // Admission needs only the presence of text. Mount reads its string from the plan.
    c.literal = match translate::binding::<SELECT>(p, &b, rule, value, links) {
        Some(translate::Binding::Text(_)) => Some(translate::Binding::NoLayout),
        literal => literal,
    };
    let word = match value {
        code::Value::Str(id) => Some(p.str(id)),
        _ => None,
    };
    use {translate::Binding::Linked, StyleValue::LengthRamp};
    let missing_name = match c.literal {
        Some(Linked(_, LengthRamp(id))) => named.is_none_or(|s| !s.has_length(id)),
        Some(Linked(_, v)) => named.is_none() && v.is_text_style(),
        // A named font size or its alias starts with '-'.
        None if named.is_none() && matches!(rule, Lower::Style(P::FONT_SIZE)) => {
            word.is_some_and(|s| s.trim_start().starts_with('-'))
        }
        _ => false,
    };
    if matches!(rule, Lower::Style(P::COLOR | P::FONT_FAMILY))
        && links.theme.is_none()
        && word.is_some_and(|s| theme::entry(p, s).is_some())
    {
        // The token takes its colour or family from the missing theme.
    } else if missing_name {
        emit("style.named-unlinked");
    } else if styled
        && links.product.is_some()
        && !b.written
        && c.literal.is_none()
        && matches!(rule, Lower::Style(_))
        && word.is_some_and(|name| name.starts_with("-exact-"))
    {
        emit("style.metric-unlinked");
    } else if matches!(rule, Lower::Style(_))
        && !matches!(c.literal, Some(translate::Binding::Style(..)))
        && !matches!(c.literal, Some(translate::Binding::Clear(_))
            if styled && baked::scalar_clear(p, word))
        && (SELECT & MOUNTED_STYLE == 0
            || (c.literal.is_some() || links.product.is_some())
                && styles.and_then(|s| s.baked).is_none())
    {
        emit("style-literal.unlinked");
    } else if (matches!(rule, Lower::Paint(_))
        && !matches!(c.literal, Some(translate::Binding::NoLayout))
        || matches!(rule, Lower::PlaceholderColour))
        && (SELECT & MOUNTED_STYLE == 0 || styles.and_then(|s| s.paint).is_none())
    {
        emit("paint.unlinked");
    } else if c.literal.is_none() {
        if theme::contextual(links)
            && matches!(rule, Lower::Paint(_))
            && word.is_some_and(|s| s.trim_start().starts_with("color("))
        {
            // Deferred to scene projection when mounted.
        } else if styled && links.product.is_some() && b.kind == BindingKind::Style {
            emit("style.value-unlinked");
        } else if cfg!(not(exact_core_no_std)) && key == "style.transition" {
            c.refused_transition = true;
        } else {
            emit(&format!("value.{key}"));
        }
    }
}
