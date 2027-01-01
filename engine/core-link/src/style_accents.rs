//! The fixed colours of a theme and the pairs of the roles that follow its accent.
#[cfg(exact_dials)]
use super::dials;
use super::{accent_use, roles, set_binding_style, AccentUse, ColorValue};
use exact_kernel_style::{StyleId, StyleProps};
use exact_plan::{BindingsRow, Plan, Value};

/// The pairs of the roles that [`super::Roles::Accent`] keeps.
pub(crate) fn accent_pair(plan: &Plan, role: u8) -> Option<([u32; 2], AccentUse)> {
    let id = role.checked_sub(1)?;
    // No role follows the tint in two ways.
    let how = accent_use(id, false).or_else(|| accent_use(id, true))?;
    Some((resolve_role_pair(plan, id)?, how))
}

pub(crate) fn appkit_pair(plan: &Plan, role: u8) -> Option<([u32; 2], AccentUse)> {
    let id = role.checked_sub(1)?;
    let mut how = accent_use(id, true)?;
    if how == AccentUse::Accent && app_accent(plan).is_none() {
        how = AccentUse::SystemAccent;
    }
    Some((resolve_role_pair(plan, id)?, how))
}

/// A terminal draws only these in an accent that follows a dial. Its own colours show for the rest.
pub(super) fn terminal_accent(id: u8) -> bool {
    let role = roles::role_of(id).map(|role| role.name);
    matches!(role, Some("AccentColor" | "AccentColorText"))
}

/// [`accent_pair`] on a terminal.
pub(crate) fn terminal_pair(plan: &Plan, role: u8) -> Option<([u32; 2], AccentUse)> {
    accent_pair(plan, role).filter(|_| role.checked_sub(1).is_some_and(terminal_accent))
}

/// Resolve `ColorValue::Role(id)` under literal-colour Apple links ([`super::Roles::Accent`]),
/// checking fixed literal `plan.theme` role overrides first (e.g. `AccentColor` in `app.forma`,
/// `LLP 1258.003` D3) before falling back to `roles::role_pair(id, Column::Apple)`.
pub(crate) fn resolve_role_pair(plan: &Plan, role_id: u8) -> Option<[u32; 2]> {
    let info = roles::role_of(role_id)?;
    fixed_role_pair(plan, info.name).or_else(|| apple_pair(role_id))
}

/// Leave the window's system tint intact unless the app overrides the role.
pub fn app_accent(plan: &Plan) -> Option<[u32; 2]> {
    fixed_role_pair(plan, "AccentColor")
}

/// Whether the accent of the design changes while the app runs. [`app_accent`] is then its
/// colour at the default.
pub fn accent_follows_dial(plan: &Plan) -> bool {
    #[cfg(exact_dials)]
    return dials::accent(plan).is_some();
    #[cfg(not(exact_dials))]
    {
        let _ = plan;
        false
    }
}

pub(crate) fn fixed_role_pair(plan: &Plan, role: &str) -> Option<[u32; 2]> {
    #[cfg(exact_dials)]
    if role.eq_ignore_ascii_case("AccentColor") {
        if let Some(accent) = dials::accent(plan) {
            return colour_pair(plan, &accent);
        }
    }
    plan.theme
        .iter()
        .find(|r| r.slices.len == 0 && plan.str(r.role).eq_ignore_ascii_case(role))
        .and_then(|r| literal_role(plan, plan.str(r.name)))
}

/// Only a literal in the plan may supply a platform name. Keep its identity
/// through the cascade, even when two declarations have the same fallback.
pub(super) fn platform_paint(
    plan: &Plan,
    binding: &BindingsRow,
    css: &str,
    roles: super::Roles,
) -> Option<crate::Declaration> {
    use crate::{Declaration, StyleValue};
    use exact_core_plan::{paint::PaintOp, BindingKey};
    let key = u16::try_from(exact_core_plan::platform_paints(plan).position(|s| s == css)?).ok()?;
    let pair = colour_pair(plan, css)?;
    let text = !binding.is_style(StyleId::BackgroundColor);
    #[cfg(any(not(exact_core_product), exact_platform_paint))]
    if let super::Roles::Accent { macos } = roles {
        let host = if macos { "macos" } else { "ios" };
        if exact_core_plan::platform_name(css, host).is_some() {
            return Some(if text {
                Declaration::Set(StyleValue::PlatformColor(key, pair))
            } else {
                Declaration::Paint(PaintOp::platform_background(key, pair))
            });
        }
    }
    let _ = (roles, key);
    Some(if text {
        Declaration::Set(StyleValue::ColorPair(pair))
    } else {
        Declaration::Paint(PaintOp::background(pair))
    })
}

/// The fallback of a token that is a platform colour. The kernel's table has it too, except
/// that of `AccentColor`.
pub(crate) fn platform_token<'p>(plan: &'p Plan, name: &str) -> Option<&'p str> {
    let mut rows = plan.theme.iter().filter(|r| r.slices.len == 0);
    let row = rows.find(|r| plan.str(r.name) == name)?;
    exact_core_plan::platform_fallback(plan.str(row.value))
}

fn literal_role(plan: &Plan, name: &str) -> Option<[u32; 2]> {
    colour_pair(plan, theme_colour_value(plan, name)?)
}

fn colour_pair(plan: &Plan, lit: &str) -> Option<[u32; 2]> {
    let mut patch = StyleProps::default();
    let b = BindingsRow {
        kind: exact_plan::BindingKind::Style,
        id: StyleId::TextColor as u16,
        expr: exact_plan::Code { offset: 0, len: 0 },
        written: true,
    };
    set_binding_style(&mut patch, &b, &Value::str(lit), plan).ok()?;
    match patch.text_color {
        ColorValue::Role(role) => resolve_role_pair(plan, role),
        colour => literal_pair(colour),
    }
}

/// Each fixed colour of the theme, by its name.
pub(crate) fn theme_pairs(plan: &Plan) -> impl Iterator<Item = (&str, [u32; 2])> {
    plan.theme
        .iter()
        .filter(|r| r.kind == 0 && r.slices.len == 0)
        .map(|r| plan.str(r.name))
        .filter_map(|name| Some((name, literal_role(plan, name)?)))
}

pub(crate) fn literal_pair(colour: ColorValue) -> Option<[u32; 2]> {
    fixed_or_pair(colour, |c| [c; 2], core::convert::identity)
}

pub(crate) fn theme_colour_value<'p>(plan: &'p Plan, name: &str) -> Option<&'p str> {
    exact_core_plan::theme_colour_with(plan, name, own_colour)
}

/// Whether a token's text is a colour of its own, which no tint around it decides.
pub(crate) fn own_colour(css: &str) -> bool {
    #[cfg(exact_dials)]
    if exact_color::dial::follows(css) {
        return true;
    }
    exact_kernel_style::Color::parse(css).is_some()
        || matches!(
            ColorValue::parse_light_dark(css),
            Some(ColorValue::LightDark(..) | ColorValue::Wide(_) | ColorValue::Platform(_))
        )
        || roles::role(css).is_some_and(|role| !roles::tint(role))
}

pub(super) fn fixed_or_pair<T>(
    colour: ColorValue,
    fixed: fn(u32) -> T,
    pair: fn([u32; 2]) -> T,
) -> Option<T> {
    match colour {
        ColorValue::Fixed(c) => Some(fixed(c.0)),
        ColorValue::LightDark(l, d) => Some(pair([l.0, d.0])),
        ColorValue::Wide(_) | ColorValue::Platform(_) => {
            fixed_or_pair(colour.fallback(), fixed, pair)
        }
        _ => None,
    }
}

fn apple_pair(role_id: u8) -> Option<[u32; 2]> {
    literal_pair(roles::role_pair(role_id, roles::Column::Apple))
}

pub(super) fn palette_role(plan: &Plan, role: u8) -> Option<[u32; 3]> {
    let name = roles::role_of(role)?.name;
    let mut matches = plan
        .theme
        .iter()
        .filter(|r| plan.str(r.role).eq_ignore_ascii_case(name));
    if let Some(row) = matches.next() {
        if row.slices.len != 0 || matches.next().is_some() {
            return None;
        }
        let [light, dark] = literal_role(plan, plan.str(row.name))?;
        return Some([light, dark, 0]);
    }
    let [light, dark] = apple_pair(role)?;
    Some([light, dark, u32::from(role) + 1])
}
