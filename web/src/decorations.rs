//! Paint the ranges that an app computes for the text of a field or label (LLP 1114.007).
//!
//! CSS declares each paint as a custom highlight, and the page's script moves the ranges.

use crate::control_emission::choose;
use crate::events::Template;
use crate::plan::Plan;
use crate::projection::{props, styles};
use crate::routes::select_template;
use exact_kernel_style::{style, NodeType, PropId, StyleId, StyleTable, TextDecorationLine};
use exact_plan_kernel_helpers::bridge;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub(crate) fn used(plan: &Plan) -> bool {
    crate::plan::has_prop(plan.view_bindings(), PropId::Decorations)
}

/// Whether a decoration of this `textarea` can change its letters. A highlight and a `textarea`
/// cannot, so the styled editor draws the field.
pub(crate) fn change_letters(plan: &Plan, site: usize) -> bool {
    let fonts = [StyleId::FontStyle, StyleId::FontWeight];
    let Some(table) = props::direct(plan, site, PropId::DecorationStyles) else {
        return false;
    };
    let table: BTreeMap<String, Vec<(u32, Value)>> =
        serde_json::from_str(table).unwrap_or_default();
    (table.values().flatten()).any(|(id, _)| fonts.iter().any(|&font| font as u32 == *id))
        && crate::projection::nodes::textarea(plan, &plan.node(exact_plan::NodesId(site as u32)))
}

/// The row's fields for the styles of `table`: the highlight of each layer that a name paints, and
/// the fonts of each name. The page gets the rule of each highlight.
pub(crate) fn paints(
    plan: &Plan,
    census: &mut crate::census::Census,
    site: usize,
    table: &str,
) -> Result<String, String> {
    let node = plan.node(exact_plan::NodesId(site as u32));
    if node.node_type != NodeType::Text as u8
        && (!props::has_prop(plan, site, PropId::Value)
            || !crate::events::handles(plan, &node, exact_plan::EventKind::Input))
    {
        return Err("Use `decorations` on a field with `value` and an `input` handler.".into());
    }
    let _profiles = style::profiled::declarations(
        (plan.profiles.iter()).map(|r| (plan.str(r.name), plan.str(r.src), plan.str(r.intent))),
    );
    let _theme = style::theme::bind(&bridge::theme_table(plan));
    let table = StyleTable::decode(table).map_err(|e| format!("decorations: {e}"))?;
    use styles::Printer::{Keyword, Number};
    let mut rules = plan.facts.part_rules.borrow_mut();
    let mut out = String::from(",paints:{");
    let mut fonts = String::new();
    for name in table.names() {
        let style = table.get(name).expect("a listed name");
        if style.mask.has(StyleId::BorderRadiusTopLeft) {
            return Err(format!("CSS highlights cannot round a background. Remove `border-radius` from `decoration {name}` or build for iOS or macOS."));
        }
        if style.text_shadow.shadow().is_some() {
            return Err(format!("A browser cannot draw the `text-shadow` of its `decorations`. Remove it from `decoration {name}`."));
        }
        let mut colour = |id| {
            census.sides |= styles::sides(style.get(id));
            styles::value(style, id, styles::Printer::Color, plan)
        };
        let mut layers = String::new();
        let mut layer = |key: char, declaration: String| {
            let digest = format!("{:x}", Sha256::digest(&declaration));
            let highlight = &digest[..8];
            rules.insert(format!("::highlight(exact-{highlight}){{{declaration}}}"));
            layers.push_str(&format!("{key}:'{highlight}',"));
        };
        let ink = style.mask.has(StyleId::TextColor);
        if ink {
            layer('c', format!("color:{}", colour(StyleId::TextColor)?));
        }
        if style.mask.has(StyleId::BackgroundColor) {
            let id = match style.background_color {
                Some(_) => StyleId::BackgroundColor,
                None if ink => StyleId::TextColor,
                None => return Err(format!("`background-color=\"currentcolor\"` needs an explicit `color` on `decoration {name}`. Use a literal colour or a `light-dark` pair.")),
            };
            layer('b', format!("background-color:{}", colour(id)?));
        }
        let line = style.text_decoration_line;
        let has = |one| line == one || line == TextDecorationLine::UnderlineLineThrough;
        for (key, one, value) in [
            ('u', TextDecorationLine::Underline, "underline"),
            ('s', TextDecorationLine::LineThrough, "line-through"),
        ] {
            if has(one) {
                layer(key, format!("text-decoration-line:{value}"));
            }
        }
        let name = crate::resource::quote(name);
        out.push_str(&format!("{name}:{{{layers}}},"));
        let mut font = String::new();
        for (key, property, id, printer) in [
            ('i', "font-style", StyleId::FontStyle, Keyword),
            ('w', "font-weight", StyleId::FontWeight, Number),
        ] {
            if style.mask.has(id) {
                let value = styles::value(style, id, printer, plan)?;
                let rule = crate::resource::quote(&format!("{property}:{value};"));
                font.push_str(&format!("{key}:{rule},"));
            }
        }
        fonts.push_if(!font.is_empty(), &format!("{name}:{{{font}}},"));
    }
    out.push('}');
    if change_letters(plan, site) {
        out.push_str(&format!(",fonts:{{{fonts}}}"));
    }
    Ok(out)
}

pub(crate) fn emit(plan: &Plan, js: &mut String) {
    if used(plan) {
        let script = select_template(
            include_str!("decorations.js"),
            "fonts",
            plan.facts.replies.fonts,
        );
        let labels = plan.view_nodes().any(|(site, node)| {
            node.node_type == NodeType::Text as u8
                && props::has_prop(plan, site, PropId::Decorations)
        });
        let script = script.replace("/*layers*/", include_str!("decoration_layers.js"));
        js.push_str(&select_template(&script, "labels", labels));
        if plan.facts.route_options.embedded {
            // The page around the app keeps its highlights after the mount has ended. WebKit can
            // return a fresh Range wrapper without `field`.
            let marks = choose(
                labels,
                "for(const [mark,[,highlight]] of paintedRanges)highlight.delete(mark);",
                "for(const [name,marks] of CSS.highlights??[])if(name.startsWith('exact-'))for(const mark of marks)if(r.contains(mark.field??mark.startContainer))marks.delete(mark);",
            );
            js.push_str(&format!(
                "r.addEventListener('exact-retire',()=>{{{marks}}});"
            ));
        }
    }
}
