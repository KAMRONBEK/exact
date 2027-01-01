//! The nodes, bindings and styles of a plan as UIKit reads them.
use super::*;

pub use exact_core_plan::ancestor_nodes;

pub const SCROLLING_MATERIAL: &str =
    "UIKit would scroll a box's own `backgroundMaterial` away with its content.";
pub const MATERIAL_HINT: &str =
    "Put the material on a box around the one that scrolls, or on one over it.";

/// A runtime choice of material or overflow can start scrolling the backdrop.
pub fn scrolling_material(plan: &Plan, node: &NodesRow) -> bool {
    use crate::popovers::all_closed_words;
    use exact_schema::{NodeType, PropId, MATERIALS};

    // The editor pins its material to its visible bounds as the text scrolls.
    if node.node_type == NodeType::TextInput as u8 {
        return false;
    }
    let material = node_bindings(plan, node).any(|b| {
        if !b.is_prop(PropId::BackgroundMaterial) {
            return false;
        }
        let mut active = false;
        let closed =
            exact_core_plan::closed_words(plan, &b, |word| active |= MATERIALS.contains(&word));
        active || !closed
    });
    material
        && (NodeType::from_wire(node.node_type).is_some_and(NodeType::scrolls_by_default)
            || node_bindings(plan, node).any(|b| {
                (b.is_style(StyleId::OverflowX) || b.is_style(StyleId::OverflowY))
                    && !all_closed_words(plan, &b, |word| {
                        matches!(word, "visible" | "hidden" | "clip")
                    })
            }))
}

/// All plan node indices that are SVG roots lowered by `exact_vector` or descendants of one,
/// crossing conditional arms, `component_uses`, and `component_slots`.
pub fn vector_sites(plan: &Plan) -> BTreeSet<u32> {
    let (records, _) = exact_vector::lower::lower_plan(plan, None);
    vector_descendants(plan, records.into_iter().map(|r| r.site).collect())
}

/// At admission every SVG subtree answers to the vector compiler, including a refused drawing.
pub fn authored_vector_sites(plan: &Plan) -> BTreeSet<u32> {
    let roots = plan.nodes.iter().enumerate().filter_map(|(i, node)| {
        (node.node_type == exact_schema::NodeType::Svg as u8).then_some(i as u32)
    });
    vector_descendants(plan, roots.collect())
}

fn vector_descendants(plan: &Plan, mut sites: BTreeSet<u32>) -> BTreeSet<u32> {
    if sites.is_empty() {
        return sites;
    }
    // Propagate in plan order. An arm can only enter a marked subtree
    // through a region, a component use or a slot rooted in that subtree.
    let mut ordered = true;
    for (i, node) in plan.nodes.iter().enumerate() {
        if let Some(parent) = node.parent {
            if parent.0 as usize >= i {
                ordered = false;
                break;
            }
            if sites.contains(&parent.0) {
                sites.insert(i as u32);
            }
        }
    }
    if ordered && !exact_core_plan::mount_parents(plan).any(|p| sites.contains(&p.0)) {
        return sites;
    }
    let mut index = ComponentCache::default();
    let mounts = Mounts::new(plan, &mut index);
    (0..plan.nodes.len() as u32)
        .filter(|id| {
            sites.contains(id)
                || mounts
                    .ancestors(&plan.node(NodesId(*id)))
                    .into_iter()
                    .any(|nid| sites.contains(&nid.0))
        })
        .collect()
}

pub fn node_props<'p>(plan: &'p Plan, node: &NodesRow) -> impl Iterator<Item = BindingsRow> + 'p {
    node_bindings(plan, node).filter(|b| b.kind == BindingKind::Prop)
}

pub fn node_styles<'p>(plan: &'p Plan, node: &NodesRow) -> impl Iterator<Item = BindingsRow> + 'p {
    node_bindings(plan, node).filter(|b| b.kind == BindingKind::Style)
}

pub fn style_binding(plan: &Plan, site: u32, name: &str) -> Option<BindingsId> {
    let style = StyleId::from_name(name)?;
    let ids = plan.node(NodesId(site)).bindings;
    ids.iter().find(|&id| plan.binding(id).is_style(style))
}

/// Only the generated context handler captures the keys of a held row.
pub(crate) fn list_menu(plan: &Plan, node: &NodesRow) -> bool {
    node.node_type == exact_schema::NodeType::List as u8
        && node.handlers.iter().any(|id| {
            let handler = plan.handler(id);
            handler.event == exact_plan::EventKind::Contextmenu
                && plan
                    .str(plan.action(handler.action).name)
                    .starts_with("@listMenu/")
        })
}

pub fn has_heading(plan: &Plan, node: &NodesRow) -> bool {
    node_props(plan, node).any(|b| u32::from(b.id) == exact_scene::UIKIT_HEADING_PROPERTY)
}

pub fn container_nodes(plan: &Plan) -> impl Iterator<Item = NodesId> + '_ {
    plan.nodes
        .iter()
        .filter_map(|node| node.parent)
        .chain(exact_core_plan::mount_parents(plan))
}

pub const NUMERIC_HINT: &str = "Put `-exact-content-transition` on a separate, nonselectable text beside the button, or omit it.";

/// Both hosts need a separate label to own the changing digits.
pub fn numeric_label(mounts: &Mounts, node: &NodesRow) -> bool {
    !exact_core_plan::has_press_action(mounts.plan(), node)
        && owns_paragraph(mounts, node, StyleId::ContentTransition)
}

// UIKit takes each run’s paragraph settings from the enclosing label.
// An article keeps the trimmed label and gives it its own selection interaction.
fn owns_paragraph(mounts: &Mounts, node: &NodesRow, style: StyleId) -> bool {
    use exact_schema::NodeType;
    let plan = mounts.plan();
    let selected = |id| exact_core_plan::selection_binding(plan, &plan.binding(id));
    mounts.ancestors(node).into_iter().all(|id| {
        let parent = plan.node(id);
        match NodeType::from_wire(parent.node_type) {
            Some(NodeType::Text | NodeType::Control | NodeType::TextInput) => false,
            _ if style == StyleId::TextBoxTrim => {
                !parent.bindings.iter().any(selected)
                    || exact_core_plan::literal_text(
                        plan,
                        &parent,
                        exact_schema::PropId::SemanticTag,
                    ) == Some("article")
            }
            _ if style == StyleId::ContentTransition => {
                !parent.bindings.iter().any(selected) && !exact_core_plan::button_box(plan, &parent)
            }
            _ if style == StyleId::OverflowWrap => true,
            _ => !exact_core_plan::button_box(plan, &parent),
        }
    })
}

/// The vector record draws the contents of an SVG. Its root view still
/// owns rotation, the scale pivot and layout transitions.
pub fn uikit_style_nodes(
    plan: &Plan,
    vectors: BTreeSet<u32>,
) -> impl Iterator<Item = (usize, NodesRow, impl Iterator<Item = BindingsRow> + '_)> + '_ {
    plan.nodes.iter().enumerate().filter_map(move |(i, n)| {
        let vector = vectors.contains(&(i as u32));
        if vector && n.node_type != exact_schema::NodeType::Svg as u8 {
            return None;
        }
        let styles = node_styles(plan, &n).filter(move |b| {
            !vector
                || exact_core_plan::presentation::rotates(b)
                || b.id == StyleId::TransformOrigin as u16
                || b.id == StyleId::LayoutTransition as u16
        });
        Some((i, n, styles))
    })
}

/// Both UIKit preflights reuse a node’s rotation check for its angle and axis.
pub fn uikit_node_style<'p, 'plan>(
    site: NodesId,
    opt_outs: &'p StyleOptOuts<'plan, { u32::MAX }>,
    leaf: &'p dyn Fn(NodesId) -> bool,
    passive: &'p dyn Fn(NodesId) -> bool,
    projected: &'p dyn Fn(NodesId) -> bool,
    anchored: &'p dyn Fn(NodesId) -> bool,
) -> impl FnMut(&BindingsRow, bool) -> (&'static str, bool) + use<'p, 'plan> {
    use exact_core_plan::presentation;
    let mounts = &opt_outs.mounts;
    let plan = mounts.plan();
    let node = plan.node(site);
    let opt_out = opt_outs.for_node(node);
    let mut rotation = None;
    move |binding, glyph_conflict| {
        let id = binding.id.into();
        let (name, carried, heading_only, _) =
            exact_scene_images::uikit_style(id).expect("plan style row");
        let presented = if presentation::rotates(binding) {
            *rotation.get_or_insert_with(|| presentation::rotation_on_node::<true>(plan, &node))
        } else {
            (binding.id != StyleId::LayoutTransition as u16
                || !presentation::may_have_gesture(plan, &node))
                && uikit_carries(plan, &node, binding)
        };
        let carried = carried
            // Only an anchored panel can prefer a side. UIKit places menus itself.
            || (id == StyleId::PositionArea as u32 && anchored(site))
            || presented
            || (id == StyleId::Resize as u32 && exact_core_plan::editor_sizing(plan, &node, binding))
            || presentation::scale_origin(plan, &node, binding)
            || exact_scene::uikit_style(id).is_some_and(|r| r.1)
            || row_default(mounts, &node, binding, glyph_conflict)
            || ((id == StyleId::ContentTransition as u32 || id == StyleId::TextBoxTrim as u32)
                && !glyph_conflict
                && node.node_type == exact_schema::NodeType::Text as u8
                && !exact_core_plan::selectable_text::<{ u32::MAX }>(plan, site, AdmissionHost::UIKit)
                && leaf(site)
                && if id == StyleId::ContentTransition as u32 {
                    numeric_label(mounts, &node)
                } else {
                    owns_paragraph(mounts, &node, StyleId::TextBoxTrim)
                })
            || opt_out(binding) == Some(true)
            || exact_core_plan::selectable_group(plan, site, binding, leaf)
            || (exact_core_plan::selection_binding(plan, binding)
                && exact_core_plan::selectable_text::<{ u32::MAX }>(plan, site, AdmissionHost::UIKit))
            || (exact_core_plan::visibility::declaration(binding) && (passive(site) || projected(site)))
            || (heading_only && has_heading(plan, &node));
        (
            name,
            carried
                && exact_core_plan::visibility::apple_transition(plan, &node, binding, || {
                    projected(site)
                }),
        )
    }
}

pub fn uikit_style_refusals(plan: &Plan) -> Vec<(u32, &'static str)> {
    let mut index = ComponentCache::default();
    let opt_outs = StyleOptOuts::new(Mounts::new(plan, &mut index), AdmissionHost::UIKit);
    let leaf = exact_core_plan::leaf_test(plan);
    let passive = opt_outs.mounts.hidden_content(&leaf);
    let projected = opt_outs.mounts.apple_visibility(true);
    let anchored = crate::popovers::anchored(&opt_outs.mounts, |_, _| false);
    uikit_style_nodes(plan, authored_vector_sites(plan))
        .flat_map(|(i, _, styles)| {
            let mut style = uikit_node_style(
                NodesId(i as u32),
                &opt_outs,
                &leaf,
                &passive,
                &projected,
                &anchored,
            );
            styles.filter_map(move |b| {
                let (name, carried) = style(&b, false);
                (!carried).then_some((i as u32, name))
            })
        })
        .chain(exact_core_plan::presentation::invalid_handles(plan))
        .collect()
}

/// A label can request the same wrapping and hyphenation as a standard row.
fn row_default(mounts: &Mounts, node: &NodesRow, b: &BindingsRow, glyph_conflict: bool) -> bool {
    use exact_schema::{metrics, MetricValue, NodeType};
    let plan = mounts.plan();
    if b.kind != BindingKind::Style {
        return false;
    }
    let Some(value) = b.direct_text(plan) else {
        return false;
    };
    let label = || {
        node.node_type == NodeType::Text as u8
            && exact_core_plan::theme_fixed_literal(plan, value).is_none()
    };
    match (StyleId::from_bit(u32::from(b.id)), b.written) {
        (Some(StyleId::TextWrapStyle), _) => exact_core_plan::tier1_text_wrap(value),
        (Some(StyleId::OverflowWrap), written) => match value {
            // A run cannot restore the minimum width of a paragraph that breaks anywhere.
            "break-word" => {
                let anywhere = |b: BindingsRow| {
                    b.is_style(StyleId::OverflowWrap) && b.direct_text(plan) == Some("anywhere")
                };
                let above = mounts.ancestors(node);
                let within = |&id| node_styles(plan, &plan.node(id)).any(anywhere);
                !written || (label() && !above.iter().any(within))
            }
            // A label splits an overlong token by character, and its measurement
            // offers one character as the minimum width of the whole paragraph.
            "anywhere" => label() && owns_paragraph(mounts, node, StyleId::OverflowWrap),
            _ => false,
        },
        (Some(StyleId::Hyphens), written) if !glyph_conflict => match value {
            "auto" => !written || (label() && owns_paragraph(mounts, node, StyleId::Hyphens)),
            "none" => written && label(),
            _ => false,
        },
        (Some(StyleId::CornerShape), false) => metrics::named(value).is_some_and(|metric| {
            matches!(
                metrics::value(metric, metrics::Column::Web),
                MetricValue::Text("unset")
            )
        }),
        _ => false,
    }
}

pub(crate) fn other_action(plan: &Plan, node: &NodesRow) -> Option<exact_schema::PropId> {
    use exact_schema::PropId::*;
    let actions = [Commandfor, Command, ContextPopover, Popover, Href];
    node_props(plan, node).find_map(|b| actions.into_iter().find(|&key| key as u16 == b.id))
}

/// Point to the cause when a bad menu action also disqualifies its opener.
pub fn menu_button_error(plan: &Plan, refused: &[NodesId]) -> Option<(NodesId, String)> {
    use crate::popovers::{last_prop, single_constant_word};
    use exact_core_plan::native_tables::{is_popover_hide_action, is_popover_show_action};
    use exact_schema::PropId::*;
    let prop = |id, key| last_prop(plan, &plan.node(id), key);
    let word = |id, key| single_constant_word(plan, &prop(id, key)?);
    let is_menu = |id| word(id, AccessibilityRole).as_deref() == Some("menu");
    let targets_menu = |target: &str| {
        refused.iter().any(|&at| {
            word(at, Id).as_deref() == Some(target) && prop(at, Popover).is_some() && is_menu(at)
        })
    };
    for &id in refused {
        let node = plan.node(id);
        if prop(id, Popovertarget).is_none() {
            continue;
        }
        let action = word(id, Popovertargetaction);
        let parent = node.parent.and_then(|p| {
            if word(p, AccessibilityRole).as_deref() == Some("group") {
                plan.node(p).parent
            } else {
                Some(p)
            }
        });
        if let Some(menu) = parent.filter(|&p| is_menu(p)) {
            if let Some((_, target)) = word(menu, Id)
                .zip(word(id, Popovertarget))
                .filter(|(name, target)| name != target)
            {
                if node.handlers.len == 0
                    && prop(id, Popovertargetaction).is_none()
                    && targets_menu(&target)
                {
                    continue;
                }
                return Some((
                    id,
                    "Set `popovertarget` on this menu action to its menu's `id`.".into(),
                ));
            }
            if action.as_deref().is_some_and(is_popover_show_action) {
                return Some((id, r#"A menu action cannot show its own menu. Use `popovertargetaction="hide"` on the action and "show" on the button that opens the menu."#.into()));
            }
            if !action.as_deref().is_some_and(is_popover_hide_action) {
                return Some((
                    id,
                    r#"Set `popovertargetaction="hide"` on this menu action."#.into(),
                ));
            }
            if !node
                .handlers
                .iter()
                .any(|h| plan.handler(h).event == exact_plan::EventKind::Press)
            {
                return Some((id, "Give this menu action a `press` handler.".into()));
            }
        } else if word(id, Popovertarget).as_deref().is_some_and(targets_menu)
            && ancestor_nodes(plan, node.parent, node.arm)
                .into_iter()
                .any(|p| word(p, SemanticTag).as_deref() == Some("header"))
        {
            if prop(id, Popovertargetaction).is_some()
                && !action.as_deref().is_some_and(is_popover_show_action)
            {
                return Some((
                    id,
                    r#"Set `popovertargetaction` on the header button to "show"."#.into(),
                ));
            }
            if let Some(h) = node.handlers.iter().next() {
                let event = plan.handler(h).event.name();
                return Some((
                    id,
                    format!("Remove `{event}` from the header button so a tap opens its menu."),
                ));
            }
            if let Some(key) = other_action(plan, &node) {
                return Some((id, format!("Remove `{}` from the header button that opens the menu with `popovertarget`.", key.name())));
            }
        }
    }
    None
}
