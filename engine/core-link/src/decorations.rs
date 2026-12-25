//! Compile the scoped declarations once. The editor never parses CSS.
use super::style;
use exact_core_plan::{handles, node_bindings, BindingKey};
use exact_kernel_style::{ColorValue, PropId, StyleId, StyleTable};
use exact_plan::{EventKind, Plan};
use std::{collections::BTreeSet, fmt::Write};

/// Report field errors even when shared admission prevents link generation.
pub fn check_uikit_decorations(plan: &Plan) -> Result<(), String> {
    if exact_core_plan::field_decorations(plan) {
        field(plan)?;
    }
    Ok(())
}

const COLOUR_REPAIR: &str = "Use a literal colour or a `light-dark` pair.";

/// The light and dark values of a colour that `owner` declares.
pub(super) fn pair(plan: &Plan, owner: &str, colour: ColorValue) -> Result<[u32; 2], String> {
    match colour {
        ColorValue::Profiled(id) => {
            let profile = exact_kernel_style::style::profiled::profiled(id)
                .ok_or("Unknown colour profile.")?;
            return Err(format!(
                "An Apple app cannot use the profile colour `{}` in `{owner}`. Use a literal sRGB colour or a `light-dark` pair.",
                profile.text
            ));
        }
        ColorValue::Role(id) => style::resolve_role_pair(plan, id),
        ColorValue::Wide(_) | ColorValue::Platform(_) => style::literal_pair(colour.fallback()),
        other => style::literal_pair(other),
    }
    .ok_or_else(|| format!("`{owner}` has a colour that an Apple app cannot resolve. {COLOUR_REPAIR}"))
}

/// The link's `decoration` field.
pub(super) fn field(plan: &Plan) -> Result<String, String> {
    let mut tables = BTreeSet::new();
    for node in plan.nodes.iter() {
        let prop = |id| node_bindings(plan, &node).find(|b| b.is_prop(id));
        if prop(PropId::Decorations).is_none() {
            continue;
        }
        if prop(PropId::Value).is_none() || !handles(plan, &node, EventKind::Input) {
            return Err(
                "Use `decorations` on a plain textarea with `value` and an `input` handler.".into(),
            );
        }
        tables.insert(
            prop(PropId::DecorationStyles)
                .and_then(|b| b.direct_text(plan))
                .ok_or("Recompile the field to include its decorations table.")?,
        );
    }
    let _profiles = style::bind_profiles(plan);
    let _theme = style::theme_batch::bind(plan);
    let mut rows = String::new();
    for table in tables {
        let styles = StyleTable::decode(table).map_err(|e| format!("decorations: {e}"))?;
        for name in styles.names() {
            let style = styles.get(name).unwrap();
            let owner = format!("decoration {name}");
            if style.text_shadow.shadow().is_some() {
                return Err(format!("iOS decorations cannot draw `text-shadow`. Remove it from `decoration {name}`."));
            }
            let mut paint = [0u32; 5];
            let foreground = style.mask.has(StyleId::TextColor);
            if foreground {
                paint[0] |= 1;
                paint[1..3].copy_from_slice(&pair(plan, &owner, style.text_color)?);
            }
            if style.mask.has(StyleId::BackgroundColor) {
                paint[0] |= 2;
                match style.background_color {
                    Some(bg) => paint[3..].copy_from_slice(&pair(plan, &owner, bg)?),
                    None if foreground => paint.copy_within(1..3, 3),
                    None => return Err(format!(
                        "`background-color=\"currentcolor\"` needs an explicit `color` on `decoration {name}`. {COLOUR_REPAIR}"
                    )),
                }
            }
            if style.mask.has(StyleId::TextDecorationLine) {
                paint[0] |= 4 | (style.text_decoration_line as u32) << 3;
            }
            writeln!(rows, "({table:?}, {name:?}) => Some({paint:?}),").unwrap();
        }
    }
    Ok(format!(
        "decoration: |table, name| match (table, name) {{ {rows} _ => None }}, "
    ))
}
