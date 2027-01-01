//! Resolve plan admission failures to the declarations that supplied them.
use super::SourceMap;
use crate::{share::skips_share, CompileError, RelatedLocation};
use contract_syntax::Span;
use exact_core_link::has_tilt;
use exact_core_plan::AdmissionSite;
use exact_kernel_style::svg::{transform::TransformFn, TransformList};
use exact_kernel_style::{NodeType, PropId, StyleId};
use exact_motion::Keyframes;
use exact_plan::{
    bytecode::Instruction, ActionsId, BindingKind, BindingsId, EventKind, HandlersId, NodesId,
    Opcode, Plan, StrId,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Each message of `uses` once, with every place that it is about.
pub fn by_message(uses: Vec<(AdmissionSite, String)>) -> Vec<(BTreeSet<AdmissionSite>, String)> {
    let mut messages: Vec<(BTreeSet<_>, String)> = Vec::new();
    for (site, message) in uses {
        match messages.iter_mut().find(|(_, known)| *known == message) {
            Some((sites, _)) => _ = sites.insert(site),
            None => messages.push(([site].into(), message)),
        }
    }
    messages
}

#[path = "admission_sites/unheeded.rs"]
mod unheeded;
pub use unheeded::*;
#[path = "admission_sites/sites.rs"]
mod sites;

/// Expand shared declarations in plan order. A node-specific refusal stays
/// on its owner. An unattached binding still needs a plan-level diagnostic.
pub fn binding_declarations(
    plan: &Plan,
    mut sites: BTreeSet<AdmissionSite>,
) -> Vec<(Option<NodesId>, BindingsId)> {
    use AdmissionSite::{Binding, NodeBinding};
    let mut uses = Vec::new();
    if sites.is_empty() {
        return uses;
    }
    for (index, node) in plan.nodes.iter().enumerate() {
        let owner = NodesId(index as u32);
        for id in node.bindings.iter() {
            if sites.contains(&Binding(id)) || sites.contains(&NodeBinding(owner, id)) {
                uses.push((Some(owner), id));
            }
        }
    }
    for &(_, id) in &uses {
        sites.remove(&Binding(id));
    }
    uses.extend(sites.into_iter().filter_map(|s| match s {
        Binding(id) => Some((None, id)),
        _ => None,
    }));
    uses
}

#[path = "event_facts.rs"]
mod event_facts;
#[path = "press_detail.rs"]
mod press_detail;

#[path = "backdrops.rs"]
mod backdrops;

/// The first image that can request a cache-only read, including an inactive choice.
pub fn cache_only_image(plan: &Plan) -> Option<usize> {
    cache_only_images(plan).next()
}

fn cache_only_images(plan: &Plan) -> impl Iterator<Item = usize> + '_ {
    use exact_core_plan::{closed_string_words, node_bindings, BindingKey};
    plan.nodes.iter().enumerate().filter_map(|(index, node)| {
        let cached = node.node_type == NodeType::Image as u8
            && node_bindings(plan, &node).any(|b| {
                if !b.is_prop(PropId::Loading) {
                    return false;
                }
                let mut found = false;
                !closed_string_words(plan, &b, |v| {
                    found |= v.eq_ignore_ascii_case("only-if-cached")
                }) || found
            });
        cached.then_some(index)
    })
}

/// A cut in the middle needs one plain line, and a host that draws it.
fn middle_ellipsis_refusals(
    plan: &Plan,
    target: &str,
    map: Option<&SourceMap>,
) -> Vec<CompileError> {
    use exact_core_plan::{leaf_test, node_bindings, plain_line, Mounts};
    let draws = matches!(target, "ios" | "macos" | "android" | "linux");
    let leaf = leaf_test(plan);
    let cuts_middle = exact_core_plan::cuts_middle(plan);
    let mut cache = Default::default();
    let mounts: Mounts = Mounts::new(plan, &mut cache);
    let mut errors = Vec::new();
    for (index, node) in plan.nodes.iter().enumerate() {
        let asks = node_bindings(plan, &node).any(&cuts_middle);
        if !asks || draws && plain_line(&mounts, NodesId(index as u32), &leaf) {
            continue;
        }
        let message = if draws {
            "`text-overflow=\"-exact-middle\"` shortens one line of plain text. Put it on a `text` that has a literal `white-space=\"nowrap\"` and no elements inside it. Write `text-overflow=\"ellipsis\"` for any other text and for the title of a `button`.".into()
        } else {
            crate::terminal::no_middle_ellipsis(target)
        };
        let source = map.and_then(|m| {
            m.binding_source(index, BindingKind::Style, StyleId::TextOverflow as u16)
        });
        let span = source.map_or(Span::default(), |(_, span)| span);
        errors.push(
            contract_lower::LowerError {
                id: "lower-attr-value",
                span,
                message,
            }
            .into(),
        );
    }
    errors
}

/// The values that a target has no way to draw. The engine gives a corner that follows the box
/// around its radius, but a browser has no such value, and a terminal draws no arc. The room between
/// the lines of a font is the paragraph's own setting on Apple's platforms and Android.
fn value_refusals(plan: &Plan, target: &str, map: Option<&SourceMap>) -> Vec<CompileError> {
    use exact_core_plan::{node_bindings, BindingKey};
    let follows_box = exact_core_plan::follows_box_test(plan);
    let gaps_lines = exact_core_plan::gaps_lines(plan);
    let requests_leading = exact_core_plan::requests_leading(plan);
    let scales_font = exact_core_plan::scales_font(plan);
    let intervals = matches!(target, "ios" | "macos" | "android");
    let corners = matches!(target, "web" | "terminal");
    let lines = !matches!(target, "ios" | "macos" | "android" | "windows" | "terminal");
    let compact = |parent: Option<NodesId>| {
        parent.is_some_and(|id| {
            exact_core_plan::literal_text(plan, &plan.node(id), PropId::ToolbarPlacement)
                == Some("menu")
        })
    };
    let refusal = |(index, node)| {
        let (value, message) = node_bindings(plan, &node).find_map(|b| {
            if matches!(target, "web" | "terminal") && b.is_prop(PropId::EstimatedItemWidth) {
                if let Some(value) = b.direct_text(plan) {
                    return Some((b, format!(r#"`{target}` cannot size a strip with `estimated-item-width="{value}"`. Give the item width and `estimated-item-width` the same number."#)));
                }
            }
            if target == "macos" && b.is_prop(PropId::ContextPopover) && compact(node.parent) {
                return Some((b, r#"A compact menu on macOS cannot open a button’s context menu. Remove `toolbarPlacement="menu"` to keep the button or move `contextPopover` to a separate button."#.into()));
            }
            if target == "macos" && b.is_prop(PropId::ImageSource)
                && compact(exact_core_plan::enclosing_row(plan, &node).and_then(|id| plan.node(id).parent))
                && exact_plan::bytecode::instructions_of(plan.read_code_at(b.expr).0)
                    .flatten()
                    .any(|op| op.op == Opcode::Str && plan.str(StrId(op.args[0] as u32)).starts_with(exact_kernel_style::BUTTON_SPINNER))
            {
                return Some((b, r#"A compact menu on macOS cannot show a button’s `progress` spinner. Remove `toolbarPlacement="menu"` or move the button outside the group."#.into()));
            }
            if !intervals && b.is_prop(PropId::Start) {
                return Some((b, crate::terminal::no_interval_progress(target)));
            }
            if !matches!(target, "ios" | "macos") && requests_leading(b) {
                return Some((b, crate::terminal::no_font_leading(target)));
            }
            if !matches!(target, "ios" | "macos") && scales_font(b) {
                return Some((b, crate::terminal::no_scaled_font(target)));
            }
            if corners && follows_box(&b) {
                return Some((b, crate::terminal::no_concentric_corner(target)));
            }
            (lines && gaps_lines(b)).then(|| (b, crate::terminal::no_line_gap(target)))
        })?;
        let source = map.and_then(|m| {
            m.binding_source(index, value.kind, value.id)
                .or_else(|| m.node(index).map(|(file, (span, _))| (file, span)))
        });
        let refusal = contract_lower::LowerError {
            id: "lower-attr-value",
            span: source.map_or(Span::default(), |(_, span)| span),
            message,
        };
        Some(refusal.into())
    };
    plan.nodes.iter().enumerate().filter_map(refusal).collect()
}

/// A button in the menu bar or the tray has no place in a window that these rows could change.
fn status_place_refusals(plan: &Plan, target: &str, map: Option<&SourceMap>) -> Vec<CompileError> {
    use exact_core_plan::{native_tables::binding_uses_menu_placement, node_bindings, BindingKey};
    const MOVES: [(StyleId, &str); 9] = [
        (StyleId::PositionType, "position"),
        (StyleId::Top, "top"),
        (StyleId::Right, "right"),
        (StyleId::Bottom, "bottom"),
        (StyleId::Left, "left"),
        (StyleId::InsetBlockStart, "inset-block-start"),
        (StyleId::InsetBlockEnd, "inset-block-end"),
        (StyleId::InsetInlineStart, "inset-inline-start"),
        (StyleId::InsetInlineEnd, "inset-inline-end"),
    ];
    let place = match target {
        "macos" => "the menu bar",
        "linux" | "windows" => "the tray",
        _ => return Vec::new(),
    };
    let mut errors = Vec::new();
    for (index, node) in plan.nodes.iter().enumerate() {
        let mut bindings = node_bindings(plan, &node);
        if !bindings.any(|b| binding_uses_menu_placement(plan, &b, "status")) {
            continue;
        }
        let mut places: Vec<(Option<Span>, &str)> = Vec::new();
        for (row, name) in MOVES {
            if !node_bindings(plan, &node).any(|b| b.is_style(row)) {
                continue;
            }
            let source = map.and_then(|m| m.binding_source(index, BindingKind::Style, row as u16));
            let span = source.map(|(_, span)| span);
            match places.last_mut() {
                // One `inset` sets all four sides.
                Some((at, said)) if span.is_some() && *at == span => *said = "inset",
                _ => places.push((span, name)),
            }
        }
        errors.extend(places.into_iter().map(|(span, name)| {
            CompileError::from(contract_lower::LowerError {
                id: "lower-attr-value",
                span: span.unwrap_or_default(),
                message: format!("`{target}` shows a button with `-exact-menu=\"status\"` in {place}, and it takes no room in a window. Remove `{name}`, or remove `-exact-menu` to place the button in the window."),
            })
        }));
    }
    errors
}

/// The iOS and web tools name these with their own keys.
fn drag_refusals(plan: &Plan, target: &str, map: Option<&SourceMap>) -> Vec<CompileError> {
    if !matches!(target, "android" | "linux") {
        return Vec::new();
    }
    let refusals = crate::drags::refusals(plan).into_iter();
    refusals
        .map(|r| {
            let site = map.and_then(|m| m.sites.nodes.get(r.node.0 as usize));
            CompileError::from(contract_lower::LowerError {
                id: "lower-attr-value",
                span: site.map_or(Span::default(), |site| site.span),
                message: format!("{}. {}", r.message, r.hint),
            })
        })
        .collect()
}

fn alert_checkbox_refusal(target: &str, span: Span) -> CompileError {
    let remedy = if target == "ios" {
        "Use a plain `dialog` without `role=\"alertdialog\"` and add `switch` to the checkbox."
    } else {
        "Keep the checkbox in a plain `dialog` by removing `role=\"alertdialog\"`."
    };
    contract_lower::LowerError {
        id: "lower-alertdialog",
        span,
        message: format!("`{target}` cannot show a checkbox in a native alert. {remedy}"),
    }
    .into()
}

/// The remedy shared by native target checks and strict preview admission.
pub const WRITING_MODE_REPAIR: &str =
    "Remove `writing-mode` for horizontal text or target the web, iOS or macOS.";

fn writing_mode_refusals(plan: &Plan, target: &str, map: Option<&SourceMap>) -> Vec<CompileError> {
    let rows = [StyleId::WritingMode];
    if target == "web"
        || !sets_style(plan, &rows)
        || crate::target_links(target, plan)
            .0
            .native
            .is_some_and(|n| n.vertical_text)
    {
        return Vec::new();
    }
    let message = format!("`{target}` does not support `writing-mode`. {WRITING_MODE_REPAIR}");
    style_refusals(plan, map, &rows, message, "This `text` uses the style.")
}

/// The core lays out no columns, so it has no use for the rules that break boxes across them.
fn column_refusals(plan: &Plan, target: &str, map: Option<&SourceMap>) -> Vec<CompileError> {
    use StyleId::*;
    if target == "web" {
        return Vec::new();
    }
    let columns = [
        ColumnCount,
        ColumnWidth,
        ColumnFill,
        ColumnRuleWidth,
        ColumnRuleStyle,
        ColumnRuleColor,
    ];
    let message = format!("`{target}` does not support multi-column layout. Use `display=\"grid\"` with `grid-template-columns` or a row of boxes, or target web.");
    let note = "This view uses the style.";
    let mut errors = style_refusals(plan, map, &columns, message, note);
    for row in [BreakBefore, BreakAfter, BreakInside, Orphans, Widows] {
        let name = row.name().replace('_', "-");
        let message = format!("`{target}` does not support `{name}`, because it has no multi-column layout. Remove `{name}` or target web.");
        errors.extend(style_refusals(plan, map, &[row], message, note));
    }
    errors
}

fn shared_press_refusal(
    plan: &Plan,
    target: &str,
    map: Option<&SourceMap>,
) -> Option<CompileError> {
    if matches!(target, "web" | "ios") {
        return None;
    }
    let look = plan.looks.iter().find(|look| look.follows_controls())?;
    let site = map.and_then(|m| m.sites.nodes.get(look.node.0 as usize));
    let span = site.and_then(|site| {
        let mut rows = site.looks.iter().flat_map(|(_, rows)| rows);
        rows.find_map(|(_, origin)| match origin {
            contract_lower::Origin::State {
                state: "has(:active)",
                span,
                ..
            } => Some(*span),
            _ => None,
        })
    });
    Some(contract_lower::LowerError {
        id: "lower-state-target",
        span: span.unwrap_or_default(),
        message: format!("`{target}` cannot paint a shared background with `:has(:active)`. Put `:active` on each button or target iOS or web."),
    }.into())
}

/// What a press gives a named child. macOS shows the resting style, as it does for the press of an
/// element itself.
fn pressed_child_refusal(
    plan: &Plan,
    target: &str,
    map: Option<&SourceMap>,
) -> Option<CompileError> {
    let some = matches!(target, "ios" | "android" | "macos" | "linux");
    let kept = |name: &str| {
        target == "web" || some && matches!(name, "background-color" | "opacity" | "scale")
    };
    let mut looks = plan
        .looks
        .iter()
        .filter(|look| look.held() == 3 && look.up() != 0);
    let refused = |id| {
        let row = StyleId::from_bit(plan.binding(id).id.into());
        row.is_some_and(|row| !kept(&row.name().replace('_', "-")))
    };
    if !looks.any(|look| look.bindings.iter().any(refused)) {
        return None;
    }
    let message = if some {
        format!("`{target}` accepts only `background-color`, `opacity` and `scale` for a child that `:active` names. Remove the other rows or target web.")
    } else {
        format!("`{target}` does not yet restyle a child that `:active` names. The web, iOS, Android and Linux do. Here, put the rows in the `:active` block of the element itself, or choose the child's style from state.")
    };
    let mut rows = map.iter().flat_map(|m| &m.sites.pressed_children);
    let refusal = contract_lower::LowerError {
        id: "lower-state-target",
        span: rows
            .find(|(_, name)| !kept(name))
            .map_or(Span::default(), |(span, _)| *span),
        message,
    };
    Some(refusal.into())
}

/// iOS, Android and Linux show one press on an element, and give a child one factor for both axes.
fn second_press_refusal(
    plan: &Plan,
    target: &str,
    map: Option<&SourceMap>,
) -> Option<CompileError> {
    use exact_core_plan::{literal_value, node_bindings, BindingKey as _};
    use StyleId::{PressBackgroundColor, PressOpacity, PressOpacityTo, PressScale};
    if !matches!(target, "ios" | "android" | "linux") {
        return None;
    }
    let of_press = |b: exact_plan::BindingsRow| {
        let row = b.style_id();
        matches!(
            row,
            Some(PressBackgroundColor | PressOpacity | PressOpacityTo | PressScale)
        )
    };
    let pairs = |b: &exact_plan::BindingsRow| {
        let number = literal_value(plan, b).and_then(|v| v.as_number());
        b.is_style(StyleId::Scale) && number.is_none_or(|factor| factor < 0.0)
    };
    let pressed = || {
        plan.looks
            .iter()
            .filter(|look| look.held() == 3 && (target == "ios" || !look.follows_controls()))
    };
    let (node, message) = pressed().find_map(|look| {
        let named = pressed().filter(|other| other.node == look.node).count();
        let message = if named > 1 || node_bindings(plan, &plan.node(look.node)).any(of_press) {
            if look.follows_controls() {
                format!("`{target}` shows one press on an element. Keep `:has(:active)` on this container and put `:active` on the buttons inside it.")
            } else {
                format!("`{target}` shows one press on an element: remove this one's own `:active` rows, or name it in the `:active` block of one element only.")
            }
        } else if look.bindings.iter().any(|id| pairs(&plan.binding(id))) {
            format!("`{target}` scales a child that `:active` names by one number from 0 up, such as `scale=0.9`.")
        } else {
            return None;
        };
        Some((look.node, message))
    })?;
    let site = map.and_then(|m| m.sites.nodes.get(node.0 as usize));
    let refusal = contract_lower::LowerError {
        id: "lower-state-target",
        span: site.map_or(Span::default(), |site| site.span),
        message,
    };
    Some(refusal.into())
}

fn sets_style(plan: &Plan, rows: &[StyleId]) -> bool {
    use exact_core_plan::BindingKey as _;
    plan.bindings
        .iter()
        .any(|b| rows.iter().any(|&row| b.is_style(row)))
}

/// One refusal for each declaration that sets one of `rows`. `note` marks the views that take it
/// from a class.
fn style_refusals(
    plan: &Plan,
    map: Option<&SourceMap>,
    rows: &[StyleId],
    message: String,
    note: &str,
) -> Vec<CompileError> {
    if !sets_style(plan, rows) {
        return Vec::new();
    }
    let mut uses = BTreeMap::<Span, BTreeSet<Span>>::new();
    if let Some(map) = map {
        let choices: BTreeMap<_, _> = map
            .sites
            .selections
            .iter()
            .map(|s| (((s.key >> 32) as usize, s.key as u32), &s.candidates))
            .collect();
        for (index, site) in map.sites.nodes.iter().enumerate() {
            for &row in rows {
                let Some(origin) = map.style_origin(index, row) else {
                    continue;
                };
                if let Some(spans) = choices.get(&(index, row as u32)) {
                    for &span in spans.iter() {
                        uses.entry(span).or_default().insert(site.span);
                    }
                } else {
                    let span = map.authored_style(origin).map_or(site.span, |w| w.span);
                    let related = uses.entry(span).or_default();
                    if matches!(origin, contract_lower::Origin::Class(..)) && span != site.span {
                        related.insert(site.span);
                    }
                }
            }
        }
    }
    if uses.is_empty() {
        uses.entry(Span::default()).or_default();
    }
    uses.into_iter()
        .map(|(span, nodes)| {
            let mut error = CompileError::from(contract_lower::LowerError {
                id: "lower-attr-tag",
                span,
                message: message.clone(),
            });
            error.related = nodes
                .into_iter()
                .map(|span| RelatedLocation {
                    span,
                    file: None,
                    note: note.into(),
                })
                .collect();
            error
        })
        .collect()
}

// Source and saved plans report reminders and route results at different positions.
// Keep the checks on either side in the same order in both callers.
fn check_layout_and_press(
    plan: &Plan,
    target: &str,
    map: Option<&SourceMap>,
    errors: &mut Vec<CompileError>,
) {
    errors.extend(writing_mode_refusals(plan, target, map));
    errors.extend(column_refusals(plan, target, map));
    errors.extend(shared_press_refusal(plan, target, map));
    errors.extend(pressed_child_refusal(plan, target, map));
    errors.extend(second_press_refusal(plan, target, map));
}

fn check_sidebar(
    plan: &Plan,
    target: &str,
    map: Option<&SourceMap>,
    errors: &mut Vec<CompileError>,
) {
    use exact_core_plan::{enclosing_row, node_bindings, BindingKey};
    for (index, node) in plan.nodes.iter().enumerate() {
        let prop =
            |node: &exact_plan::NodesRow, key| node_bindings(plan, node).find(|b| b.is_prop(key));
        if prop(&node, PropId::ListStyle).and_then(|b| b.direct_text(plan)) != Some("sidebar") {
            continue;
        }
        let message = if !matches!(target, "ios" | "macos") {
            format!(
                r#"`listStyle="sidebar"` needs an iOS or macOS split. Use `listStyle="inset-grouped"` on {target}."#
            )
        } else {
            let id = prop(&node, PropId::Id);
            let scroll = std::iter::successors(Some(node), |n| {
                enclosing_row(plan, n).map(|id| plan.node(id))
            })
            .find(|n| prop(n, PropId::NavigationKey).is_some())
            .and_then(|n| prop(&n, PropId::NavigationScroll));
            if let (Some(id), Some(scroll)) = (id, scroll) {
                // A computed name is compared as the page runs.
                if id
                    .direct_text(plan)
                    .zip(scroll.direct_text(plan))
                    .is_none_or(|(a, b)| a == b)
                {
                    continue;
                }
            }
            r#"Give the `listStyle="sidebar"` list an `id` and set its split primary’s `navigationScroll` to that id."#.into()
        };
        let at = map.and_then(|m| m.named_binding_source(index, "listStyle"));
        let mut error = CompileError::from(contract_lower::LowerError {
            id: "lower-attr-value",
            message,
            span: at.map_or_else(Span::default, |(_, span)| span),
        });
        error.file = at.map(|(file, _)| file.into());
        errors.push(error);
    }
}

fn check_window_placement(
    plan: &Plan,
    target: &str,
    map: Option<&SourceMap>,
    errors: &mut Vec<CompileError>,
) {
    if target != "macos" {
        use exact_core_plan::{native_tables::literal_string, node_bindings, BindingKey};
        for (index, node) in plan.nodes.iter().enumerate() {
            for b in node_bindings(plan, &node).filter(|b| b.is_prop(PropId::Target)) {
                let value = match literal_string(plan, b.expr) {
                    Some("_exact_tab") => "tab",
                    Some("_exact_separate") => "separate",
                    _ => continue,
                };
                let at = map.and_then(|m| m.named_binding_source(index, "target"));
                let mut error = CompileError::from(contract_lower::LowerError {
                    id: "type-link-window",
                    message: format!(
                        r#"`window="{value}"` needs macOS. Use `window="new"` on `{target}`."#
                    ),
                    span: at.map_or_else(Span::default, |(_, span)| span),
                });
                error.file = at.map(|(file, _)| file.into());
                errors.push(error);
            }
        }
    }
}

fn check_templates(
    plan: &Plan,
    target: &str,
    map: Option<&SourceMap>,
    errors: &mut Vec<CompileError>,
) {
    if !matches!(target, "ios" | "macos") {
        for (index, node) in plan.nodes.iter().enumerate() {
            if exact_core_plan::presentation::template_scale(plan, &node).is_none() {
                continue;
            }
            let site = map.and_then(|m| m.node(index));
            let mut error = CompileError::from(contract_lower::LowerError {
                id: "lower-attr-tag",
                span: site.map_or_else(Span::default, |(_, (span, _))| span),
                message: format!("A share `template` needs a standalone iOS or macOS app. On `{target}`, use a visible `column` and share text where pictures are unavailable."),
            });
            error.file = site.map(|(file, _)| file.into());
            errors.push(error);
        }
    }
}

fn check_node_features(
    plan: &Plan,
    target: &str,
    map: Option<&SourceMap>,
    errors: &mut Vec<CompileError>,
) {
    if !matches!(target, "ios" | "macos")
        && exact_core_plan::any_command(plan, |name, n| name == "setSelectionRange" && n == 5)
    {
        let sites = map.map(|map| {
            let actions = (0..plan.actions.len() as u32).map(ActionsId);
            map.call_sites(plan, actions, |op, id| {
                op.op == Opcode::Command && op.args[1] == 5 && plan.str(id) == "setSelectionRange"
            })
        });
        let mut sites = sites.into_iter().flatten();
        let site = sites.next();
        let mut error = CompileError::from(contract_lower::LowerError {
            id: "type-set-selection-range",
            span: site.map_or(Span::default(), |(_, span)| span),
            message: format!("Remove `affinity` from `setSelectionRange` on {target}. Only iOS and macOS can choose a line at a soft wrap."),
        });
        error.file = site.map(|(file, _)| file.into());
        error.related = sites
            .map(|(file, span)| RelatedLocation {
                span,
                file: Some(file.into()),
                note: "this call too".into(),
            })
            .collect();
        errors.push(error);
    }
    if !matches!(target, "ios" | "macos" | "windows")
        && exact_core_plan::native_tables::popover_range(plan)
    {
        let site = map.and_then(|map| {
            let actions = (0..plan.actions.len() as u32).map(ActionsId);
            map.call_sites(plan, actions, |op, id| {
                op.op == Opcode::Command && op.args[1] == 4 && plan.str(id) == "showPopover"
            })
            .into_iter()
            .next()
        });
        let mut error = CompileError::from(contract_lower::LowerError {
            id: "type-popover-command",
            span: site.map_or(Span::default(), |(_, span)| span),
            message: format!(
                r#"`showPopover` cannot use selectionStart and selectionEnd on {target}. Use `popovertarget="reading"` on a button or, on the web, Android, Windows and Linux, `showPopover("reading", source="sentence")`."#
            ),
        });
        error.file = site.map(|(file, _)| file.into());
        errors.push(error);
    }
    errors.extend(caret_refusal(plan, target, map));
    errors.extend(value_refusals(plan, target, map));
    errors.extend(reorder_refusals(plan, target, map));
    errors.extend(status_place_refusals(plan, target, map));
    errors.extend(drag_refusals(plan, target, map));
    errors.extend(crate::module_targets::native_bar_refusal(plan, target, map));
    if target != "macos" {
        for name in exact_core_plan::MAC_WINDOW_CONTROLS {
            if !exact_core_plan::calls_command(plan, name) {
                continue;
            }
            let call = plan.actions.iter().enumerate().find_map(|(id, action)| {
                let ops: Vec<_> = exact_plan::bytecode::instructions_of(plan.code_at(action.body))
                    .flatten()
                    .collect();
                ops.iter().enumerate().find_map(|(at, op)| {
                    (op.op == Opcode::Command
                        && plan.str(StrId(op.args[0] as u32)) == name
                        && !exact_plan_analysis::page::excluded_by_page(
                            plan, &ops, at, target, true,
                        ))
                    .then_some((ActionsId(id as u32), op.pc))
                })
            });
            let Some((id, pc)) = call else { continue };
            let site = map.and_then(|map| map.command(id, pc));
            let mut error = CompileError::from(contract_lower::LowerError {
                id: "contract-module-target-unsupported",
                message: format!("Remove `{name}` on {target} or use it in a macOS entry."),
                span: site.map_or_else(Span::default, |(_, span)| span),
            });
            error.file = site.map(|(path, _)| path.into());
            errors.push(error);
        }
    }
}

/// A popover of iOS and macOS points at letters, so a range without one would open nothing.
fn caret_refusal(plan: &Plan, target: &str, map: Option<&SourceMap>) -> Option<CompileError> {
    use exact_plan_analysis::arguments::{forward, stack_effect};
    if !matches!(target, "ios" | "macos") || !exact_core_plan::native_tables::popover_range(plan) {
        return None;
    }
    // The number of each value on the stack, where it is written as one.
    let join = |stack: &mut Vec<Option<f64>>, other: Vec<Option<f64>>| {
        let pairs = stack.iter_mut().zip(other);
        pairs.for_each(|(number, other)| *number = number.filter(|n| Some(*n) == other));
        Some(())
    };
    let (id, pc) = plan.actions.iter().enumerate().find_map(|(id, action)| {
        let code = exact_plan::bytecode::instructions_of(plan.code_at(action.body));
        let mut found = None;
        forward(code.map(Result::ok), join, |stack, op| {
            let (taken, left) = stack_effect(plan, op)?;
            let first = stack.len().checked_sub(taken)?;
            if op.op == Opcode::Command
                && plan.str(StrId(op.args[0] as u32)) == "showPopover"
                && matches!(stack[first..], [Some(start), Some(end), _, _] if start == end)
            {
                found.get_or_insert(op.pc);
            }
            stack.truncate(first);
            stack.extend(left.then(|| (op.op == Opcode::Number).then_some(op.number)));
            Some(())
        });
        Some((ActionsId(id as u32), found?))
    })?;
    let site = map.and_then(|map| map.command(id, pc));
    let mut error = CompileError::from(contract_lower::LowerError {
        id: "type-popover-command",
        span: site.map_or_else(Span::default, |(_, span)| span),
        message: format!(
            "On {target}, `showPopover` cannot point at the caret. Give it a `selectionStart` before its `selectionEnd`, or leave both out."
        ),
    });
    error.file = site.map(|(file, _)| file.into());
    Some(error)
}

pub(crate) fn check_saved_host_support(
    plan: &Plan,
    target: &str,
    input: &Path,
    target_result: Result<(), Vec<CompileError>>,
) -> Result<(), Vec<CompileError>> {
    use exact_core_plan::{node_bindings, BindingKey};
    let mut errors = image_refusals(plan, target, None);
    // Saved plans share TransferText between the url and text spellings.
    if !matches!(target, "ios" | "macos")
        && plan.nodes.iter().any(|node| {
            let has = |key| node_bindings(plan, &node).any(|b| b.is_prop(key));
            has(PropId::TransferFiles) && has(PropId::TransferText)
        })
    {
        errors.push(contract_lower::LowerError {
            id: "lower-attr-value",
            span: Span::default(),
            message: format!("`{target}` cannot drag `files` with `url` or `text`. Use this combination only in iOS and macOS entries."),
        }.into());
    }
    errors.extend(crate::dials::refusals(plan, target, None));
    check_layout_and_press(plan, target, None, &mut errors);
    errors.extend(middle_ellipsis_refusals(plan, target, None));
    errors.extend(crate::share::refusals(plan, target, None));
    errors.extend(crate::game_sends::refusals(plan, target, None));
    errors.extend(crate::frames::refusals(plan, target, None));
    errors.extend(crate::pictures::refusals(plan, target, None));
    errors.extend(crate::surface_colors::refusals(plan, target, None));
    errors.extend(route_result_refusal(plan, target, None));
    check_window_placement(plan, target, None, &mut errors);
    check_sidebar(plan, target, None, &mut errors);
    check_tilts(plan, target, None, &mut errors);
    check_templates(plan, target, None, &mut errors);
    check_node_features(plan, target, None, &mut errors);
    if exact_core_plan::lists::uses_section_reorder(plan) {
        errors.extend(section_reorder_error(target, Span::default()));
    }
    if !crate::collection::drags_tiles(target) && crate::has_mounted_reorder(plan) {
        errors.push(crate::collection::grid_refusal(target, Span::default()).into());
    }
    if !matches!(target, "macos" | "web") && exact_core_plan::alert_checkboxes(plan) {
        errors.push(alert_checkbox_refusal(target, Span::default()));
    }
    // A plan without its sources holds a padding as the number.
    if exact_core_plan::writes_system_spacing(plan) {
        errors.extend(system_spacing_error(target, Span::default()));
    }
    let rules = plan.keyframes.iter();
    let rules: Vec<_> = rules
        .filter_map(|rule| Keyframes::parse(plan.str(rule.css)).ok())
        .collect();
    if rules.iter().any(Keyframes::has_scale_pair) {
        errors.extend(scale_pair_error(target, Span::default()));
    }
    let animated = rules.iter().any(|rule| rule.transforms().next().is_some());
    if let Some(name) = saved_transform(plan, &rules, animated) {
        errors.extend(transform_list_error(target, name, Span::default()));
    }
    for (span, message) in backdrops::refusals(target, plan, &backdrops::saved(plan)) {
        errors.push(
            contract_lower::LowerError {
                id: "lower-attr-tag",
                message,
                span,
            }
            .into(),
        );
    }
    if exact_core_plan::page_motion::has_page_motion(plan) {
        errors.extend(page_motion_error(target, Span::default()));
    }
    if let Err(other) = target_result {
        errors.extend(other);
    }
    for error in &mut errors {
        error.file.get_or_insert_with(|| input.into());
    }
    errors.is_empty().then_some(()).ok_or(errors)
}

fn route_result_refusal(
    plan: &Plan,
    target: &str,
    sites: Option<&contract_lower::Sites>,
) -> Option<CompileError> {
    let row = plan.route_results.first()?;
    (!matches!(target, "ios" | "macos" | "android" | "linux" | "windows" | "web")).then(|| contract_lower::LowerError {
        id: "route-result-target",
        message: format!("`{target}` cannot deliver `result=` on push or back. Open a visit-local `dialog` and pass the action directly."),
        span: sites.and_then(|s| s.actions.get(row.action.0 as usize)).map_or(Span::default(), |a| a.span),
    }.into())
}

/// Only iOS and macOS move clips in a strip or lift selected rows together.
pub(crate) fn reorder_refusals(
    plan: &Plan,
    target: &str,
    map: Option<&SourceMap>,
) -> Vec<CompileError> {
    let refusal = |(index, node): (usize, exact_plan::NodesRow)| {
        let drops = |id: &_| plan.handler(*id).event == exact_plan::EventKind::Reorderdrop;
        let id = node.handlers.iter().find(drops)?;
        let list = NodesId(index as u32);
        let site = exact_core_plan::AdmissionSite::Handler(list, id);
        let source = map.and_then(|m| m.admission_source(plan, site));
        let span = source.map_or(Span::default(), |(_, span)| span);
        use exact_core_plan::{node_bindings, BindingKey};
        if exact_core_plan::lists::enabled(plan, list)
            && node_bindings(plan, &node)
                .any(|b| b.is_style(StyleId::Display) && b.direct_text(plan) == Some("flex"))
        {
            return Some(
                contract_lower::strip_reorder_refusal(&format!("`{target}`"), span).into(),
            );
        }
        if target == "preview" || !exact_core_plan::lists::drops_several(plan, &node) {
            return None;
        }
        let name = plan.str(plan.action(plan.handler(id).action).name);
        let refusal = contract_lower::LowerError {
            id: "lower-handler-type",
            span,
            message: format!("`{target}` moves one row at a time, so `reorderdrop={name}` cannot take `string[]`. Take the key of the row, `action {name}(key: string, before: string?)`, or target iOS or macOS."),
        };
        Some(refusal.into())
    };
    if matches!(target, "ios" | "macos") {
        return Vec::new();
    }
    plan.nodes.iter().enumerate().filter_map(refusal).collect()
}

fn check_tilts(plan: &Plan, target: &str, map: Option<&SourceMap>, errors: &mut Vec<CompileError>) {
    use exact_core_plan::{node_bindings, presentation, BindingKey};
    if matches!(target, "web" | "macos") {
        return;
    }
    let mut photos = None;
    for (index, node) in plan.nodes.iter().enumerate() {
        let Some(value) = node_bindings(plan, &node)
            .find(|b| b.is_style(StyleId::Transform) && has_tilt(plan, b))
        else {
            continue;
        };
        let message = if target == "ios" {
            let targets = photos.get_or_insert_with(|| {
                (0..plan.nodes.len() as u32)
                    .filter_map(|id| presentation::drag(plan, NodesId(id), true))
                    .map(|(target, _)| target)
                    .collect::<BTreeSet<_>>()
            });
            let owner = if presentation::may_have_gesture(plan, &node) {
                "gesture"
            } else if targets.contains(&NodesId(index as u32)) {
                "transformDragFor"
            } else {
                continue;
            };
            format!("On iOS, `{owner}` controls this box’s transform. Put `rotateX()` or `rotateY()` on a box inside it or use `pan` for the drag.")
        } else {
            format!("The web, iOS and macOS draw `rotateX()` and `rotateY()` with or without `perspective()` in `transform`. For `{target}`, omit the tilt and keep `translate` and `rotate`.")
        };
        let source = map.and_then(|m| {
            m.binding_source(index, value.kind, value.id)
                .or_else(|| m.node(index).map(|(file, (span, _))| (file, span)))
        });
        errors.push(
            contract_lower::LowerError {
                id: "lower-attr-value",
                span: source.map_or(Span::default(), |(_, span)| span),
                message,
            }
            .into(),
        );
    }
}

/// Whether the plan has a `transform` list, and the first function in one that has no property
/// of its own.
fn saved_transform(
    plan: &Plan,
    rules: &[Keyframes],
    animated: bool,
) -> Option<Option<&'static str>> {
    use exact_core_plan::{node_bindings, BindingKey};
    let odd = |list: &TransformList| {
        list.0.iter().find_map(|function| match function {
            TransformFn::Matrix(_) => Some("matrix"),
            TransformFn::Skew(..) => Some("skew"),
            TransformFn::SkewX(_) => Some("skewX"),
            TransformFn::SkewY(_) => Some("skewY"),
            _ => None,
        })
    };
    // The hosts draw a list on an SVG element.
    let boxes = plan.nodes.iter().filter(|node| {
        NodeType::from_wire(node.node_type).is_some_and(|ty| ty.svg_tag().is_none())
    });
    let bindings = boxes.flat_map(|node| node_bindings(plan, &node).collect::<Vec<_>>());
    let in_box = bindings
        .filter(|b| b.is_style(StyleId::Transform) && !has_tilt(plan, b))
        .map(|b| {
            let ops = exact_plan::bytecode::instructions_of(plan.read_code_at(b.expr).0);
            let texts = ops.flatten().filter(|op| op.op == Opcode::Str);
            // A condition can compare text that is no result.
            texts
                .map(|op| plan.str(StrId(op.args[0] as u32)))
                .filter(|text| exact_core_plan::result_has(plan, b.expr, |result| result == *text))
                .find_map(|text| odd(&TransformList::parse(text)?))
        });
    let mut lists = rules
        .iter()
        .flat_map(Keyframes::transforms)
        .map(odd)
        .chain(in_box.filter(|_| !animated))
        .peekable();
    lists.peek()?;
    Some(lists.flatten().next())
}

fn transform_list_error(target: &str, function: Option<&str>, span: Span) -> Option<CompileError> {
    let drawn = match function {
        Some(name) => format!("`{name}()` in `transform`"),
        None => "this `transform` list".into(),
    };
    (!matches!(target, "web" | "linux" | "ios" | "macos" | "android" | "windows")).then(|| contract_lower::LowerError {
        id: "lower-attr-tag",
        message: format!("{drawn} is not drawn on `{target}`, only on the web, iOS, macOS, Android, Linux and Windows. For `{target}`, use the `translate`, `rotate` and `scale` properties, which `transition` and `keyframes` take by name."),
        span,
    }.into())
}

fn scale_pair_error(target: &str, span: Span) -> Option<CompileError> {
    (!matches!(target, "web" | "android" | "ios" | "macos" | "linux" | "windows")).then(|| contract_lower::LowerError {
        id: "lower-keyframes",
        message: format!("`{target}` cannot play two-factor `scale` keyframes. Use one factor for both axes or target web, iOS, macOS, Android, Linux or Windows."),
        span,
    }.into())
}

fn page_motion_error(target: &str, span: Span) -> Option<CompileError> {
    (!matches!(target, "web" | "android" | "ios" | "macos" | "linux" | "windows")).then(|| contract_lower::LowerError {
        id: "lower-attr-tag",
        message: format!("`{target}` cannot play `::view-transition-new` and `::view-transition-old` yet. Without the blocks, a route moves there as the platform moves it. Leave them out there, as in `class=(page.platform == \"{target}\" ? none : Fades)` with `page` from `exactPage()`. iOS, Android and an app of one page on the web (`web_routes.client_shell`) play them, and macOS, Linux and Windows change pages at once."),
        span,
    }.into())
}

fn system_spacing_error(target: &str, span: Span) -> Option<CompileError> {
    let message = match target {
        "ios" | "macos" => return None,
        "web" | "android" | "linux" | "windows" => format!(
            "This plan needs pairwise `-exact-system` spacing. Rebuild from source for `{target}` to use fixed spacing."
        ),
        _ => format!(
            r#"`{target}` cannot measure `-exact-system` spacing. Write a number or a design token such as `gap="space.sm"` or `padding="space.md"`."#
        ),
    };
    Some(
        contract_lower::LowerError {
            id: "lower-attr-value",
            message,
            span,
        }
        .into(),
    )
}

fn section_reorder_error(target: &str, span: Span) -> Option<CompileError> {
    (!matches!(target, "ios" | "web")).then(|| contract_lower::LowerError {
        id: "lower-reorder-collection",
        message: format!("`{target}` cannot reorder a grouped section. Remove `reorderdrop` and `reorderFor` or target iOS or web."),
        span,
    }.into())
}

fn image_refusals(plan: &Plan, target: &str, map: Option<&SourceMap>) -> Vec<CompileError> {
    if matches!(target, "ios" | "macos") {
        return Vec::new();
    }
    cache_only_images(plan).map(|node| {
        let at = map.and_then(|m| m.named_binding_source(node, "loading"));
        let mut error = CompileError::from(contract_lower::LowerError {
            id: "lower-attr-value",
            message: format!(
                r#"`{target}` cannot read an image with `loading="only-if-cached"`. Target iOS or macOS, or omit `loading` to allow a download."#
            ),
            span: at.map_or_else(Span::default, |(_, span)| span),
        });
        error.file = at.map(|(file, _)| file.into());
        error
    }).collect()
}

fn style_id_by_key(name: &str) -> Option<StyleId> {
    let kebab = name.replace('_', "-");
    StyleId::ALL.iter().copied().find(|id| {
        let s = id.name();
        s == name || s == kebab || s.trim_start_matches('-') == kebab
    })
}

fn prop_id_by_key(name: &str) -> Option<u16> {
    PropId::ALL
        .iter()
        .find(|id| id.name().eq_ignore_ascii_case(name))
        .map(|&id| id as u16)
}
