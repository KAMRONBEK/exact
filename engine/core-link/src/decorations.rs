//! Compile the scoped declarations once. The host never parses CSS.
use super::style;
use exact_core_plan::{handles, node_bindings, AdmissionHost, BindingKey};
use exact_kernel_style::{
    style::theme, ColorValue, Dimension, NodeType, PropId, StyleId, StyleProps, StyleTable,
};
use exact_plan::{EventKind, NodesRow, Plan};
use std::{collections::BTreeSet, fmt::Write};

/// Report decoration errors even when shared admission prevents link generation.
pub fn check_decorations(plan: &Plan, host: AdmissionHost) -> Result<(), String> {
    if exact_core_plan::field_decorations(plan) {
        field(plan, host)?;
    }
    Ok(())
}

/// Report what is wrong with the `decorations` of one node and the styles that it can name.
pub fn check_node_decorations(
    plan: &Plan,
    node: &NodesRow,
    host: AdmissionHost,
) -> Result<(), String> {
    let Some(table) = table(plan, node, host)? else {
        return Ok(());
    };
    let _profiles = style::bind_profiles(plan);
    let _theme = style::theme_batch::bind(plan);
    rows(plan, host, table, &mut String::new())
}

/// Write what each style of a table paints.
fn rows(plan: &Plan, host: AdmissionHost, table: &str, rows: &mut String) -> Result<(), String> {
    let styles = decode(plan, "decoration", table)?;
    for name in styles.names() {
        let style = styles.get(name).unwrap();
        if style.mask.has(StyleId::BorderRadiusTopLeft)
            && !matches!(host, AdmissionHost::UIKit | AdmissionHost::AppKit)
        {
            return Err(format!("Only iOS and macOS draw rounded backgrounds in a `textarea`. Remove `border-radius` from `decoration {name}` or build for iOS or macOS."));
        }
        let paint = paint(plan, name, style)?;
        writeln!(rows, "({table:?}, {name:?}) => Some({paint:?}),").unwrap();
    }
    Ok(())
}

const COLOUR_REPAIR: &str = "Use a literal colour or a `light-dark` pair.";

fn follows_a_dial(token: &str, kind: &str) -> String {
    format!("`{token}` follows a dial that changes while the app runs, and a native `{kind}` keeps one colour. Use a token that reads no such dial.")
}

/// The light and dark values of a colour that `owner` declares.
pub(super) fn pair(plan: &Plan, owner: &str, colour: ColorValue) -> Result<[u32; 2], String> {
    match colour {
        ColorValue::Profiled(id) => {
            let profile = exact_kernel_style::style::profiled::profiled(id)
                .ok_or("Unknown colour profile.")?;
            return Err(format!(
                "A native app cannot use the profile colour `{}` in `{owner}`. Use a literal sRGB colour or a `light-dark` pair.",
                profile.text
            ));
        }
        ColorValue::Role(id) => {
            // A read of the accent is recorded only where it follows a dial.
            #[cfg(exact_dials)]
            if let [name, ..] = &*theme::recorded(|| style::resolve_role_pair(plan, id)).1 {
                let kind = owner.split(' ').next().unwrap_or(owner);
                return Err(follows_a_dial(name, kind));
            }
            style::resolve_role_pair(plan, id)
        }
        other => style::literal_pair(other),
    }
    .ok_or_else(|| format!("`{owner}` has a colour that a native app cannot resolve. {COLOUR_REPAIR}"))
}

/// The flags of a decoration, then its colour and its background in each scheme and the bits of its radius.
fn paint(plan: &Plan, name: &str, style: &StyleProps) -> Result<[u32; 6], String> {
    let owner = format!("decoration {name}");
    if style.text_shadow.shadow().is_some() {
        return Err(format!("A native app cannot draw the `text-shadow` of its `decorations`. Remove it from `decoration {name}`."));
    }
    let mut paint = [0u32; 6];
    // FieldSpan flags above the paint byte. Zero leaves that trait inherited.
    if style.mask.has(StyleId::FontStyle) {
        paint[0] |= (1 + style.font_style as u32) << 8;
    }
    if style.mask.has(StyleId::FontWeight) {
        paint[0] |= u32::from(style.font_weight) << 10;
    }
    let foreground = style.mask.has(StyleId::TextColor);
    if foreground {
        paint[0] |= 1;
        paint[1..3].copy_from_slice(&pair(plan, &owner, style.text_color)?);
    }
    if style.mask.has(StyleId::BackgroundColor) {
        paint[0] |= 2;
        match style.background_color {
            Some(bg) => paint[3..5].copy_from_slice(&pair(plan, &owner, bg)?),
            None if foreground => paint.copy_within(1..3, 3),
            None => return Err(format!(
                "`background-color=\"currentcolor\"` needs an explicit `color` on `decoration {name}`. {COLOUR_REPAIR}"
            )),
        }
    }
    if style.mask.has(StyleId::BorderRadiusTopLeft) {
        let Dimension::Points(radius) = style.border_radius_top_left else {
            return Err(format!(
                "Use a length in points for `border-radius` on `{owner}`."
            ));
        };
        paint[5] = radius.to_bits();
    }
    if style.mask.has(StyleId::TextDecorationLine) {
        paint[0] |= 4 | (style.text_decoration_line as u32) << 3;
    }
    Ok(paint)
}

/// The same reading of whichever plan is open, for a host built without the plan's own link.
#[cfg(any(
    test,
    all(
        any(not(exact_core_product), exact_core_dynamic),
        exact_field_decorations
    ),
    feature = "field-decorations"
))]
pub(super) fn opened(plan: &Plan, table: &str, name: &str) -> Option<[u32; 6]> {
    let _profiles = style::bind_profiles(plan);
    let _theme = style::theme_batch::bind(plan);
    paint(plan, name, StyleTable::decode(table).ok()?.get(name)?).ok()
}

/// The styles of a table whose readers keep one colour. They cannot follow a mode or a dial.
pub(super) fn decode(plan: &Plan, kind: &str, table: &str) -> Result<StyleTable, String> {
    let (styles, read) = theme::recorded(|| StyleTable::decode(table));
    for name in read {
        let Some(row) = (plan.theme.iter()).find(|row| plan.str(row.name) == &*name) else {
            continue;
        };
        let slices = row.slices.start as usize..(row.slices.start + row.slices.len) as usize;
        let texts = slices.map(|at| plan.theme_slices[at].value);
        let mut texts = texts.chain([row.value]);
        if texts.any(|text| exact_color::dial::follows(plan.str(text))) {
            return Err(follows_a_dial(&name, kind));
        }
        if row.slices.len != 0 {
            return Err(format!(
                "A mode changes `{name}`, and a native `{kind}` keeps one colour. Use a token without `when` lines."
            ));
        }
    }
    styles.map_err(|e| format!("{kind}s: {e}"))
}

/// The styles that the ranges of a node name. `None` when it has no ranges.
fn table<'a>(
    plan: &'a Plan,
    node: &NodesRow,
    host: AdmissionHost,
) -> Result<Option<&'a str>, String> {
    let prop = |id| node_bindings(plan, node).find(|b| b.is_prop(id));
    if prop(PropId::Decorations).is_none() {
        return Ok(None);
    }
    if node.node_type == NodeType::Text as u8 {
        let fields_only = match host {
            AdmissionHost::AndroidCanvas => Some("Android"),
            AdmissionHost::Gtk => Some("Linux"),
            _ => None,
        };
        if let Some(name) = fields_only {
            return Err(format!("{name} draws `decorations` only on fields. Remove `decorations` from `text` or build for iOS, macOS or the web."));
        }
        if node_bindings(plan, node).any(|b| {
            b.is_style(StyleId::WritingMode) && b.direct_text(plan) != Some("horizontal-tb")
        }) {
            return Err(
                "Vertical text cannot draw `decorations`. Remove `writing-mode` or `decorations`."
                    .into(),
            );
        }
    } else if prop(PropId::Value).is_none() || !handles(plan, node, EventKind::Input) {
        return Err("Use `decorations` on a field with `value` and an `input` handler.".into());
    }
    prop(PropId::DecorationStyles)
        .and_then(|b| b.direct_text(plan))
        .map(Some)
        .ok_or("Recompile the app to include its decorations table.".into())
}

/// The link's `decoration` field.
pub(super) fn field(plan: &Plan, host: AdmissionHost) -> Result<String, String> {
    if !matches!(
        host,
        AdmissionHost::UIKit
            | AdmissionHost::AppKit
            | AdmissionHost::AndroidCanvas
            | AdmissionHost::Gtk
    ) {
        return Err(
            "Omit `decorations` on this host or build for iOS, macOS, Android or Linux.".into(),
        );
    }
    let mut tables = BTreeSet::new();
    let mut labels = false;
    for node in plan.nodes.iter() {
        let Some(table) = table(plan, &node, host)? else {
            continue;
        };
        labels |= node.node_type == NodeType::Text as u8;
        tables.insert(table);
    }
    if labels && crate::plan_needs_tier2_text(plan) {
        return Err("Tier-2 text cannot draw `decorations`. Remove them from `text` or omit the styles that need Tier-2 text.".into());
    }
    let _profiles = style::bind_profiles(plan);
    let _theme = style::theme_batch::bind(plan);
    let mut arms = String::new();
    for table in tables {
        rows(plan, host, table, &mut arms)?;
    }
    Ok(format!(
        "decoration: |_, table, name| match (table, name) {{ {arms} _ => None }}, "
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host without the plan's own link reads the open plan as a build compiles it.
    #[test]
    fn an_opened_plan_reads_what_its_build_compiles() {
        let source = r##"theme:
  ink="light-dark(#112233, #ddeeff)"
decoration mention color="ink" background-color="currentcolor" text-decoration-line="underline"
decoration strike text-decoration-line="line-through"
component App:
  state note = "hi"
  action typed(value: string):
    note = value
  view:
    input value=note input=typed aria-label="Note" decorations=TextDecorations(value=note, spans=[])
"##;
        let plan = contract::compile(source).unwrap();
        let link = field(&plan, AdmissionHost::AndroidCanvas).unwrap();
        let bound =
            |node| node_bindings(&plan, &node).find(|b| b.is_prop(PropId::DecorationStyles));
        let binding = plan.nodes.iter().find_map(bound).unwrap();
        let table = binding.direct_text(&plan).unwrap();
        for name in ["mention", "strike"] {
            let paint = opened(&plan, table, name).unwrap();
            #[cfg(all(exact_core_dynamic, exact_field_decorations))]
            assert_eq!(
                (crate::DYNAMIC.columns.unwrap().decoration)(&plan, table, name),
                Some(paint)
            );
            let row = format!("{name:?}) => Some({paint:?})");
            assert!(link.contains(&row), "{row}\n{link}");
        }
        assert_eq!(opened(&plan, table, "gone"), None);
    }

    #[test]
    fn native_textareas_compile_font_traits_into_the_existing_flags() {
        for (font, bits) in [
            (r#"font-style="italic""#, 512),
            ("font-weight=700", 700 << 10),
            (r#"font-style="normal""#, 256),
        ] {
            let source = format!(
                r##"decoration comment color="#15803d" {font}
component App:
  state note = "hi"
  action typed(value: string):
    note = value
  view:
    textarea value=note input=typed aria-label="Note" decorations=TextDecorations(value=note, spans=[])
"##
            );
            let plan = contract::compile(&source).unwrap();
            for host in [
                AdmissionHost::AndroidCanvas,
                AdmissionHost::UIKit,
                AdmissionHost::AppKit,
            ] {
                let rows = field(&plan, host).unwrap();
                assert!(rows.contains(&format!("Some([{},", bits | 1)), "{rows}");
            }
        }
    }
}
