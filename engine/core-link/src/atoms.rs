//! Compile each `atom` declaration once: a product reads what its pills measure and paint
//! without a CSS parser (LLP 1045.000 D3, D4).
use super::{decorations::pair, style};
use exact_core_plan::{node_bindings, AtomLength, AtomPaint, AtomRoom, BindingKey};
use exact_kernel_style::{
    generated::PropId, ColorValue, Dimension, StyleId, StyleTable, TextDecorationLine,
};
use exact_plan::Plan;
use serde_json::Value;
use std::{collections::BTreeSet, fmt::Write};

/// Report field errors even when shared admission prevents link generation.
pub fn check_atoms(plan: &Plan) -> Result<(), String> {
    if exact_core_plan::atom_faces(plan) {
        field(plan)?;
    }
    Ok(())
}

/// What a row of the `atoms` table measures. The compiler wrote each length in px or em. No
/// Rust literal is infinite, so a longer length is the longest one.
fn room(row: &Value) -> AtomRoom {
    let length = |key: &str| -> Option<AtomLength> {
        let text = row.get(key)?.as_str()?;
        let read = |unit| Some(text.strip_suffix(unit)?.parse::<f32>().ok()?.min(f32::MAX));
        read("px")
            .map(|n| [n, 0.])
            .or_else(|| read("em").map(|n| [0., n]))
    };
    AtomRoom {
        padding: length("padding"),
        icon: length("iconSize"),
        gap: length("gap"),
        border: (row.get("border").and_then(Value::as_f64).unwrap_or(0.) as f32).min(f32::MAX),
    }
}

fn paint(plan: &Plan, name: &str, styles: &StyleTable) -> Result<AtomPaint, String> {
    let Some(style) = styles.get(name) else {
        return Ok(AtomPaint::default());
    };
    let owner = format!("atom {name}");
    if style.mask.has(StyleId::OutlineWidth) && style.rare.outline_width > 0. {
        return Err(format!(
            "A native text cannot draw an atom's `outline`. Use `border` in `{owner}`."
        ));
    }
    let colour = |id, value: ColorValue| {
        style
            .mask
            .has(id)
            .then(|| pair(plan, &owner, value))
            .transpose()
    };
    let ink = colour(StyleId::TextColor, style.text_color)?;
    Ok(AtomPaint {
        ink,
        fill: match style.background_color {
            Some(value) => colour(StyleId::BackgroundColor, value)?,
            None if style.mask.has(StyleId::BackgroundColor) => {
                return Err(format!(
                    "A pill filled with `currentcolor` hides its label. Use another `background-color` in `{owner}`."
                ));
            }
            None => None,
        },
        // A border without a colour of its own, as with `currentcolor`, takes the pill's ink.
        border: match style.border_color_top {
            Some(value) => colour(StyleId::BorderColorTop, value)?,
            None => None,
        },
        radius: match style.border_radius_top_left {
            Dimension::Points(n) if style.mask.has(StyleId::BorderRadiusTopLeft) => {
                Some(n.min(f32::MAX))
            }
            _ => None,
        },
        underline: style.text_decoration_line == TextDecorationLine::Underline,
    })
}

/// The same readings of whichever plan is open, for a development host.
#[cfg(any(test, all(exact_core_dynamic, exact_inline_atoms)))]
pub(super) const OPENED: exact_core_plan::AtomLink = exact_core_plan::AtomLink {
    room: |kinds, name| {
        let rows: Vec<Value> = serde_json::from_str(kinds).ok()?;
        rows.iter().find(|row| row["name"] == name).map(room)
    },
    paint: |plan, styles, name| {
        let _profiles = style::bind_profiles(plan);
        let _theme = style::theme_batch::bind(plan);
        paint(plan, name, &StyleTable::decode(styles).ok()?).ok()
    },
    colour: |plan, text| {
        style::theme_pairs(plan)
            .find(|(name, _)| *name == text)
            .map(|(_, pair)| pair)
            .or_else(|| exact_core_plan::colour_text(text))
    },
};

/// The link's `atoms` field, with a row for each kind of each table a text binds.
pub(super) fn field(plan: &Plan) -> Result<String, String> {
    let mut tables = BTreeSet::new();
    for node in plan.nodes.iter() {
        let prop = |id| node_bindings(plan, &node).find(|b| b.is_prop(id));
        if prop(PropId::AtomFaces).is_none() {
            continue;
        }
        let text = |id| {
            prop(id)
                .and_then(|b| b.direct_text(plan))
                .ok_or("Recompile the text to include its atoms table.")
        };
        tables.insert((text(PropId::Atoms)?, text(PropId::AtomStyles)?));
    }
    let _profiles = style::bind_profiles(plan);
    let _theme = style::theme_batch::bind(plan);
    let (mut rooms, mut paints) = (BTreeSet::new(), BTreeSet::new());
    for (kinds, styles) in tables {
        let rows: Vec<Value> = serde_json::from_str(kinds).map_err(|e| format!("atoms: {e}"))?;
        let table = StyleTable::decode(styles).map_err(|e| format!("atoms: {e}"))?;
        for row in &rows {
            let name = row["name"].as_str().ok_or("atoms: a kind has no name")?;
            let room = room(row);
            rooms.insert(format!(
                "({kinds:?}, {name:?}) => Some(exact_core_plan::{room:?}),\n"
            ));
            let paint = paint(plan, name, &table)?;
            paints.insert(format!(
                "({styles:?}, {name:?}) => Some(exact_core_plan::{paint:?}),\n"
            ));
        }
    }
    let mut colours = String::new();
    for (name, colour) in style::theme_pairs(plan) {
        writeln!(colours, "{name:?} => Some({colour:?}),").unwrap();
    }
    let body = |rows: BTreeSet<String>| rows.into_iter().collect::<String>();
    Ok(format!(
        "atoms: exact_core_plan::AtomLink {{ room: |table, name| match (table, name) {{ {} _ => None }}, paint: |_, table, name| match (table, name) {{ {} _ => None }}, colour: |_, text| match text {{ {colours} _ => exact_core_plan::colour_text(text) }} }}, ",
        body(rooms),
        body(paints),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A development host reads the open plan as a build compiles it.
    #[test]
    fn an_opened_plan_reads_what_its_build_compiles() {
        let source = r##"theme:
  ink="light-dark(#112233, #ddeeff)"
atom rank link="rank:" padding-inline="2px" -exact-icon-size="0.9em" gap="0" border="1px solid currentcolor"
atom who link="who:" color="ink" background-color="#ffffff" border-radius="4px" text-decoration-line="underline"
component App:
  view:
    text "[1](rank:key)" markup="markdown" atoms="rank who" atomFaces=[]
"##;
        let plan = contract::compile(source).unwrap();
        let link = field(&plan).unwrap();
        let text = |id| {
            let bound = |node| node_bindings(&plan, &node).find(|b| b.is_prop(id));
            let binding = plan.nodes.iter().find_map(bound).unwrap();
            binding.direct_text(&plan).unwrap().to_owned()
        };
        let (kinds, styles) = (text(PropId::Atoms), text(PropId::AtomStyles));
        for name in ["rank", "who"] {
            let room = (OPENED.room)(&kinds, name).unwrap();
            let paint = (OPENED.paint)(&plan, &styles, name).unwrap();
            for row in [format!("{room:?}"), format!("{paint:?}")] {
                assert!(link.contains(&row), "{row}\n{link}");
            }
        }
        let ink = (OPENED.colour)(&plan, "ink").unwrap();
        assert!(
            link.contains(&format!("\"ink\" => Some({ink:?})")),
            "{link}"
        );
        assert_eq!((OPENED.colour)(&plan, "#00ff00"), Some([0x00ff00ff; 2]));
    }
}
