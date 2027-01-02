//! Outlined text and native button captions (LLP 1069.011.001 D4).
//! HTML centres the caption. A flex box puts it at the start and hides `text-align` from it.
use crate::{mode, plan::Plan};
use exact_kernel_style::{NodeType, StyleId};
use exact_plan::{NodesId, NodesRow};
use std::collections::BTreeSet;

enum Caption {
    /// One text. The browser's own layout of a button places it.
    Text,
    Row,
    Column,
    /// Its direction changes, so `text-align` has no one property to set.
    Turning,
}

pub(crate) fn stroke_order(
    plan: &Plan,
    node: &NodesRow,
    id: StyleId,
    css: &str,
) -> Option<&'static str> {
    (id == StyleId::TextStrokeWidth
        && node.node_type == NodeType::Text as u8
        && mode::style(plan, node, StyleId::PaintOrder).is_none())
    .then(|| {
        if css.ends_with(":0px;") || css.ends_with(":unset;") {
            "inherit"
        } else {
            "stroke fill"
        }
    })
}

/// Finish the same declaration for the initial page and the live view.
pub(crate) fn place(plan: &Plan, site: usize, id: StyleId, css: String) -> String {
    use StyleId::{Appearance, BoxSizing, Display, FlexDirection, TextAlign};
    let node = plan.node(NodesId(site as u32));
    // Keep the default order with the width so clearing it removes both.
    if let Some(order) = stroke_order(plan, &node, id, &css) {
        return if order == "inherit" {
            css
        } else {
            format!("{css}paint-order:{order};")
        };
    }
    if !matches!(
        id,
        Display | TextAlign | BoxSizing | Appearance | FlexDirection
    ) || node.node_type != NodeType::Control as u8
    {
        return css;
    }
    // A header action draws no browser button unless its author asks for one.
    if id == Appearance
        && mode::style(plan, &node, id).is_some_and(|b| !b.written)
        && crate::projection::props::bar_action(plan, site)
    {
        return String::new();
    }
    let Some(caption) = caption(plan, site, &node) else {
        return css;
    };
    let across = |side: &str, text: &str| match text {
        "left" if side == "align-items" => Some("start"),
        "right" if side == "align-items" => Some("end"),
        "start" => Some("start"),
        "end" => Some("end"),
        "left" => Some("left"),
        "right" => Some("right"),
        "center" => Some("center"),
        _ => None,
    };
    // The property that moves the content to a side.
    let side = match caption {
        Caption::Text => {
            // HTML's own button has these values. A flex box or a grid makes a block of it.
            let own = matches!(
                css.as_str(),
                "display:flex;" | "box-sizing:border-box;" | "appearance:auto;"
            );
            return if own
                && keyword(plan, &node, Display).as_deref() == Some("flex")
                && blocked(plan, &node)
            {
                String::new()
            } else if css == "display:flex;" {
                "display:block;".into()
            } else {
                css
            };
        }
        Caption::Row => "justify-content",
        Caption::Column => "align-items",
        Caption::Turning => {
            // Direction and alignment can change independently. Only direction owns the axes.
            return match id {
                FlexDirection => {
                    let (side, other, axis) = if css.starts_with("flex-direction:column") {
                        ("align-items", "justify-content", "column")
                    } else {
                        ("justify-content", "align-items", "row")
                    };
                    let value = match mode::style(plan, &node, TextAlign) {
                        None => "center".into(),
                        Some(style) => match mode::literal(plan, style.expr) {
                            Some(text) => across(side, &text).unwrap_or("center").to_owned(),
                            None => format!("var(--exact-caption-{axis},center)"),
                        },
                    };
                    format!("{css}{side}:{value};{other}:center;")
                }
                TextAlign if keyword(plan, &node, TextAlign).is_none() => {
                    let value = css.trim_start_matches("text-align:").trim_end_matches(';');
                    let row = across("justify-content", value).unwrap_or("center");
                    let column = across("align-items", value).unwrap_or("center");
                    format!("{css}--exact-caption-row:{row};--exact-caption-column:{column};")
                }
                _ => css,
            };
        }
    };
    match id {
        // A literal `text-align` names the side alone, for a `display` that changes would come
        // after it. A `text-align` that changes always comes after the display.
        Display => {
            let written =
                keyword(plan, &node, TextAlign).is_some_and(|text| across(side, &text).is_some());
            ["justify-content", "align-items"]
                .into_iter()
                .filter(|name| !written || *name != side)
                .fold(css, |css, name| css + name + ":center;")
        }
        TextAlign => {
            let value = css
                .strip_prefix("text-align:")
                .and_then(|text| across(side, text.trim_end_matches(';')));
            value.map_or(css.clone(), |value| format!("{css}{side}:{value};"))
        }
        _ => css,
    }
}

/// `None` for a box that has no more room than its caption needs.
fn caption(plan: &Plan, site: usize, node: &NodesRow) -> Option<Caption> {
    if crate::projection::nodes::plan_element(plan, node).ok()?.0 != "button" {
        return None;
    }
    let children = plan.sole_children(Some(NodesId(site as u32)), node.arm);
    let texts = |ids: &[usize]| {
        ids.iter()
            .all(|id| plan.node(NodesId(*id as u32)).node_type == NodeType::Text as u8)
    };
    let direction = mode::style(plan, node, StyleId::FlexDirection)
        .map(|direction| mode::literal(plan, direction.expr));
    let column = direction
        .as_ref()
        .is_some_and(|direction| direction.as_deref() != Some("row"));
    let one = matches!(children, Some((ids @ [_], [])) if texts(ids));
    // Over or under a title a symbol has room in any button. A text fills its line.
    let symbol = !matches!(children, Some((ids, [])) if texts(ids));
    if !(column && symbol) && !roomy(plan, node) {
        return None;
    }
    Some(match direction {
        _ if one => Caption::Text,
        Some(None) => Caption::Turning,
        _ if column => Caption::Column,
        _ => Caption::Row,
    })
}

fn keyword(plan: &Plan, node: &NodesRow, id: StyleId) -> Option<String> {
    mode::literal(plan, mode::style(plan, node, id)?.expr)
}

/// Whether the button can be wider or higher than its caption.
fn roomy(plan: &Plan, node: &NodesRow) -> bool {
    use StyleId::*;
    let has = |id| mode::style(plan, node, id).is_some();
    let sized = [
        Width,
        MinWidth,
        Height,
        MinHeight,
        AspectRatio,
        FlexGrow,
        FlexBasis,
    ];
    sized.into_iter().any(has)
        || (has(Left) || has(InsetInlineStart)) && (has(Right) || has(InsetInlineEnd))
        || has(Top) && has(Bottom)
        || around(plan, node)
            .into_iter()
            .any(|id| id.is_none_or(|id| stretches(plan, id, node)))
}

/// Whether the box around the button makes a block of it, at every place that draws it.
fn blocked(plan: &Plan, node: &NodesRow) -> bool {
    around(plan, node).into_iter().all(|id| {
        id.and_then(|id| keyword(plan, &plan.node(NodesId(id)), StyleId::Display))
            .is_some_and(|display| display.ends_with("flex") || display.ends_with("grid"))
    })
}

/// The boxes around the button, one for each place that draws it. `None` is a place that the
/// button's own source does not show, such as a slot or the page.
fn around(plan: &Plan, node: &NodesRow) -> BTreeSet<Option<u32>> {
    let (mut boxes, mut seen) = (BTreeSet::new(), BTreeSet::new());
    let mut places = vec![(node.parent, node.arm)];
    while let Some((parent, arm)) = places.pop() {
        let Some(arm) = arm.filter(|_| parent.is_none()) else {
            boxes.insert(parent.map(|id| id.0));
            continue;
        };
        if !seen.insert(arm.0) {
            continue;
        }
        let region = plan.region(plan.arm(arm).region);
        if region.parent.is_some() || region.arm.is_some() {
            places.push((region.parent, region.arm));
            continue;
        }
        let known = places.len();
        places.extend(
            plan.component_uses
                .iter()
                .filter(|call| plan.component_defs[call.def.0 as usize].arm == arm)
                .map(|call| (call.parent, call.arm)),
        );
        if places.len() == known {
            boxes.insert(None);
        }
    }
    boxes
}

/// Whether a box stretches this button in it.
fn stretches(plan: &Plan, id: u32, button: &NodesRow) -> bool {
    use StyleId::*;
    let parent = plan.node(NodesId(id));
    // Whether the style has one of these values, or can have. `None` is an unwritten style.
    let is = |node: &NodesRow, id, expected: &[Option<&str>]| {
        let Some(style) = mode::style(plan, node, id) else {
            return expected.contains(&None);
        };
        mode::literal(plan, style.expr).is_none_or(|value| expected.contains(&Some(&value)))
    };
    let stretch = [None, Some("auto"), Some("normal"), Some("stretch")];
    // A row stretches its button to the height of a taller neighbour.
    let taller = |kind| ![NodeType::Text, NodeType::Control, NodeType::TextInput].contains(&kind);
    let has_taller = || {
        let children = plan.sole_children(Some(NodesId(id)), parent.arm);
        children.is_none_or(|(nodes, regions)| {
            !regions.is_empty()
                || nodes.iter().any(|id| {
                    let kind = plan.node(NodesId(*id as u32)).node_type;
                    NodeType::from_wire(kind).is_none_or(taller)
                })
        })
    };
    // Measured: a grid stretches a button in both directions, and an HTML block in none.
    is(&parent, Display, &[Some("grid"), Some("inline-grid")])
        || is(&parent, Display, &[Some("flex"), Some("inline-flex")])
            && (is(button, AlignSelf, &[Some("stretch")])
                || is(button, AlignSelf, &stretch) && is(&parent, AlignItems, &stretch))
            && (is(
                &parent,
                FlexDirection,
                &[Some("column"), Some("column-reverse")],
            ) || has_taller())
}
